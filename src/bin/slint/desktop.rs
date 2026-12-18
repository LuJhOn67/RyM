//! Our own glass for "Clear, no blur" under 100% see-through: Windows' blur can only be on or
//! off, so what's behind the window is captured and blurred here, as lightly as asked.

use super::*;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};

/// The window being followed (0: none yet), and whether the capture runs.
static HWND: AtomicIsize = AtomicIsize::new(0);
static ON: AtomicBool = AtomicBool::new(false);

/// Starts or stops the capture, and sets the blur (0 with nothing captured).
pub(super) fn follow(ui: &AppWindow, on: bool, blur: f32) {
    use slint::winit_030::WinitWindowAccessor;
    use slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::UI::WindowsAndMessaging::{SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE};
    ui.window().with_winit_window(|w| {
        if let Ok(h) = w.window_handle()
            && let RawWindowHandle::Win32(h) = h.as_raw()
        {
            let hwnd = h.hwnd.get();
            // shortcut: while on, RyM is left out of every capture (screenshots, OBS, Discord
            // too), which is what keeps it out of its own; a Magnification API filter would not.
            // SAFETY: the window's own handle.
            unsafe { SetWindowDisplayAffinity(hwnd as _, if on { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE }) };
            if HWND.swap(hwnd, Ordering::Relaxed) == 0 {
                let weak = ui.as_weak();
                std::thread::spawn(move || capture_loop(weak));
            }
        }
    });
    ON.store(on, Ordering::Relaxed);
    ui.global::<App>().set_desktop_blur(if on { blur } else { 0.0 });
}

/// About 30 times a second while on: what's under the window's client area, at half size (it's
/// blurred anyway), handed to the window.
fn capture_loop(weak: slint::Weak<AppWindow>) {
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetClientRect, IsIconic};
    // The last picture sent: an unchanged desktop isn't sent again (each one redraws the window).
    let mut sent: Option<SharedPixelBuffer<Rgba8Pixel>> = None;
    loop {
        std::thread::sleep(Duration::from_millis(if ON.load(Ordering::Relaxed) { 33 } else { 250 }));
        let hwnd = HWND.load(Ordering::Relaxed) as _;
        if !ON.load(Ordering::Relaxed) || unsafe { IsIconic(hwnd) } != 0 {
            continue;
        }
        let (mut rect, mut at) = (RECT { left: 0, top: 0, right: 0, bottom: 0 }, POINT { x: 0, y: 0 });
        // SAFETY: the window's own handle and out-values that live through the calls.
        if unsafe { GetClientRect(hwnd, &mut rect) == 0 || ClientToScreen(hwnd, &mut at) == 0 } {
            continue;
        }
        let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
        let (sw, sh) = ((w / 2).max(1), (h / 2).max(1));
        if w <= 0 || h <= 0 {
            continue;
        }
        let mut info: BITMAPINFO = unsafe { std::mem::zeroed() };
        info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = sw;
        info.bmiHeader.biHeight = -sh; // top-down rows
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let mut buf = SharedPixelBuffer::<Rgba8Pixel>::new(sw as u32, sh as u32);
        // SAFETY: GDI objects made and freed here; the DIB's bits are read only while it lives,
        // and it holds sw * sh BGRA pixels, as many as `buf`.
        unsafe {
            let screen = GetDC(std::ptr::null_mut());
            let mem = CreateCompatibleDC(screen);
            let mut bits = std::ptr::null_mut();
            let dib = CreateDIBSection(mem, &info, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
            if !dib.is_null() && !bits.is_null() {
                let old = SelectObject(mem, dib);
                SetStretchBltMode(mem, HALFTONE);
                StretchBlt(mem, 0, 0, sw, sh, screen, at.x, at.y, w, h, SRCCOPY);
                GdiFlush();
                let src = std::slice::from_raw_parts(bits as *const u8, (sw * sh * 4) as usize);
                for (p, c) in buf.make_mut_slice().iter_mut().zip(src.as_chunks::<4>().0) {
                    *p = Rgba8Pixel { r: c[2], g: c[1], b: c[0], a: 255 };
                }
                SelectObject(mem, old);
                DeleteObject(dib);
            }
            DeleteDC(mem);
            ReleaseDC(std::ptr::null_mut(), screen);
        }
        if sent.as_ref().is_some_and(|s| s.width() == buf.width() && s.height() == buf.height() && s.as_bytes() == buf.as_bytes()) {
            continue;
        }
        sent = Some(buf.clone());
        let weak = weak.clone();
        if slint::invoke_from_event_loop(move || {
            if let Some(ui) = weak.upgrade() {
                ui.global::<App>().set_desktop(Image::from_rgba8(buf));
            }
        })
        .is_err()
        {
            return;
        }
    }
}
