//! Windows-specific window integration:
//! - Dark title bar (`DWMWA_USE_IMMERSIVE_DARK_MODE`).
//! - Desktop glass / Acrylic backdrop (`DWMWA_SYSTEMBACKDROP_TYPE` + `DwmExtendFrameIntoClientArea`).
//! - Taskbar progress bar and thumbnail media buttons (Previous / Play-Pause / Next) via
//!   `ITaskbarList3` and `SetWindowSubclass`.

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use std::sync::OnceLock;

    type Hwnd = *mut c_void;
    type Hicon = *mut c_void;
    type Hresult = i32;

    const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
    const DWMWA_SYSTEMBACKDROP_TYPE: u32 = 38;
    const DWMSBT_NONE: u32 = 1;
    const DWMSBT_TRANSIENTWINDOW: u32 = 3; // Windows 11 Acrylic

    const TBPF_NOPROGRESS: u32 = 0x0;
    const TBPF_NORMAL: u32 = 0x2;
    const TBPF_PAUSED: u32 = 0x8;

    const THB_ICON: u32 = 0x2;
    const THB_TOOLTIP: u32 = 0x4;
    const THB_FLAGS: u32 = 0x8;
    const THBF_ENABLED: u32 = 0x0;

    const WM_ERASEBKGND: u32 = 0x0014;
    const WM_COMMAND: u32 = 0x0111;
    const BLACK_BRUSH: i32 = 4;
    const THBN_CLICKED: u16 = 0x1800;

    const BTN_PREV: u32 = 101;
    const BTN_PLAY: u32 = 102;
    const BTN_NEXT: u32 = 103;

    #[repr(C)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[repr(C)]
    struct Margins {
        left: i32,
        right: i32,
        top: i32,
        bottom: i32,
    }

    #[repr(C)]
    struct DwmBlurBehind {
        flags: u32,
        enable: i32,
        rgn: *mut c_void,
        transition_on_max: i32,
    }

    #[repr(C)]
    struct Guid {
        d1: u32,
        d2: u16,
        d3: u16,
        d4: [u8; 8],
    }

    const CLSID_TASKBAR_LIST: Guid = Guid {
        d1: 0x56fdf344,
        d2: 0xfd6d,
        d3: 0x11d0,
        d4: [0x95, 0x8a, 0x00, 0x60, 0x97, 0xc9, 0xa0, 0x90],
    };
    const IID_ITASKBAR_LIST3: Guid = Guid {
        d1: 0xea1afb91,
        d2: 0x9e28,
        d3: 0x4b86,
        d4: [0x90, 0xe9, 0x9e, 0x9f, 0x8a, 0x5e, 0xef, 0xaf],
    };

    #[repr(C)]
    struct ThumbButton {
        mask: u32,
        id: u32,
        bitmap: u32,
        icon: Hicon,
        tip: [u16; 260],
        flags: u32,
    }

    #[repr(C)]
    struct ITaskbarList3Vtbl {
        query_interface: usize,
        add_ref: usize,
        release: unsafe extern "system" fn(*mut ITaskbarList3) -> u32,
        hr_init: unsafe extern "system" fn(*mut ITaskbarList3) -> Hresult,
        add_tab: usize,
        delete_tab: usize,
        activate_tab: usize,
        set_active_alt: usize,
        mark_fullscreen: usize,
        set_progress_value: unsafe extern "system" fn(*mut ITaskbarList3, Hwnd, u64, u64) -> Hresult,
        set_progress_state: unsafe extern "system" fn(*mut ITaskbarList3, Hwnd, u32) -> Hresult,
        register_tab: usize,
        unregister_tab: usize,
        set_tab_order: usize,
        set_tab_active: usize,
        thumb_bar_add_buttons: unsafe extern "system" fn(*mut ITaskbarList3, Hwnd, u32, *const ThumbButton) -> Hresult,
        thumb_bar_update_buttons: unsafe extern "system" fn(*mut ITaskbarList3, Hwnd, u32, *const ThumbButton) -> Hresult,
    }

    #[repr(C)]
    struct ITaskbarList3 {
        vtbl: *const ITaskbarList3Vtbl,
    }

    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmSetWindowAttribute(hwnd: Hwnd, attr: u32, val: *const c_void, size: u32) -> Hresult;
        fn DwmExtendFrameIntoClientArea(hwnd: Hwnd, margins: *const Margins) -> Hresult;
        fn DwmEnableBlurBehindWindow(hwnd: Hwnd, bb: *const DwmBlurBehind) -> Hresult;
    }

    #[link(name = "ole32")]
    unsafe extern "system" {
        fn CoInitializeEx(reserved: *mut c_void, coinit: u32) -> Hresult;
        fn CoCreateInstance(clsid: *const Guid, outer: *mut c_void, ctx: u32, iid: *const Guid, out: *mut *mut c_void) -> Hresult;
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn CreateIcon(inst: *mut c_void, w: i32, h: i32, planes: u8, bpp: u8, and_bits: *const u8, xor_bits: *const u8) -> Hicon;
        fn DestroyIcon(icon: Hicon) -> i32;
        fn GetClientRect(hwnd: Hwnd, rc: *mut Rect) -> i32;
        fn FillRect(hdc: *mut c_void, rc: *const Rect, brush: *mut c_void) -> i32;
        fn InvalidateRect(hwnd: Hwnd, rc: *const Rect, erase: i32) -> i32;
        fn OpenClipboard(hwnd: Hwnd) -> i32;
        fn EmptyClipboard() -> i32;
        fn GetClipboardData(format: u32) -> *mut c_void;
        fn SetClipboardData(format: u32, mem: *mut c_void) -> *mut c_void;
        fn CloseClipboard() -> i32;
    }

    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn GetStockObject(i: i32) -> *mut c_void;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalAlloc(flags: u32, bytes: usize) -> *mut c_void;
        fn GlobalLock(mem: *mut c_void) -> *mut c_void;
        fn GlobalUnlock(mem: *mut c_void) -> i32;
        fn GlobalFree(mem: *mut c_void) -> *mut c_void;
        fn GlobalSize(mem: *mut c_void) -> usize;
    }

    type SubclassProc = unsafe extern "system" fn(Hwnd, u32, usize, isize, usize, usize) -> isize;

    #[link(name = "comctl32")]
    unsafe extern "system" {
        fn SetWindowSubclass(hwnd: Hwnd, pfn: SubclassProc, id: usize, ref_data: usize) -> i32;
        fn DefSubclassProc(hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> isize;
    }

    static CALLBACK: OnceLock<Box<dyn Fn(u8) + Send + Sync>> = OnceLock::new();

    unsafe extern "system" fn subclass_proc(hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize, _id: usize, _data: usize) -> isize {
        // Fill client GDI surface with BLACK_BRUSH (alpha 0 under DwmExtendFrameIntoClientArea)
        // so Windows 11 Acrylic shows through cleanly and the window never flashes or washes white.
        if msg == WM_ERASEBKGND {
            let mut rc = Rect { left: 0, top: 0, right: 0, bottom: 0 };
            unsafe {
                if GetClientRect(hwnd, &mut rc) != 0 {
                    FillRect(wparam as *mut c_void, &rc, GetStockObject(BLACK_BRUSH));
                    return 1;
                }
            }
        }
        if msg == WM_COMMAND {
            let hi = ((wparam >> 16) & 0xffff) as u16;
            let lo = (wparam & 0xffff) as u32;
            if hi == THBN_CLICKED
                && let Some(cb) = CALLBACK.get()
            {
                match lo {
                    BTN_PREV => cb(0),
                    BTN_PLAY => cb(1),
                    BTN_NEXT => cb(2),
                    _ => {}
                }
                return 0;
            }
        }
        unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
    }

    /// Creates a crisp 16x16 white HICON from a 16-row bitmask (bit 15 = left, bit 0 = right).
    fn make_icon(rows: [u16; 16]) -> Hicon {
        let mut and_bits = [0xffu8; 32];
        let mut xor_bits = [0x00u8; 32];
        for (y, &r) in rows.iter().enumerate() {
            let hi = (r >> 8) as u8;
            let lo = (r & 0xff) as u8;
            and_bits[y * 2] = !hi;
            and_bits[y * 2 + 1] = !lo;
            xor_bits[y * 2] = hi;
            xor_bits[y * 2 + 1] = lo;
        }
        unsafe { CreateIcon(std::ptr::null_mut(), 16, 16, 1, 1, and_bits.as_ptr(), xor_bits.as_ptr()) }
    }

    const ICON_PLAY: [u16; 16] = [
        0x0000, 0x0000, 0x1800, 0x1E00, 0x1F80, 0x1FE0, 0x1FF8, 0x1FFE,
        0x1FFE, 0x1FF8, 0x1FE0, 0x1F80, 0x1E00, 0x1800, 0x0000, 0x0000,
    ];
    const ICON_PAUSE: [u16; 16] = [
        0x0000, 0x0000, 0x3C3C, 0x3C3C, 0x3C3C, 0x3C3C, 0x3C3C, 0x3C3C,
        0x3C3C, 0x3C3C, 0x3C3C, 0x3C3C, 0x3C3C, 0x3C3C, 0x0000, 0x0000,
    ];
    const ICON_PREV: [u16; 16] = [
        0x0000, 0x0000, 0x300C, 0x303C, 0x30FC, 0x33FC, 0x3FFC, 0x3FFC,
        0x3FFC, 0x3FFC, 0x33FC, 0x30FC, 0x303C, 0x300C, 0x0000, 0x0000,
    ];
    const ICON_NEXT: [u16; 16] = [
        0x0000, 0x0000, 0x300C, 0x3C0C, 0x3F0C, 0x3FCC, 0x3FFC, 0x3FFC,
        0x3FFC, 0x3FFC, 0x3FCC, 0x3F0C, 0x3C0C, 0x300C, 0x0000, 0x0000,
    ];

    fn make_button(id: u32, icon: Hicon, tip_str: &str) -> ThumbButton {
        let mut tip = [0u16; 260];
        for (dst, ch) in tip.iter_mut().zip(tip_str.encode_utf16()) {
            *dst = ch;
        }
        ThumbButton {
            mask: THB_ICON | THB_TOOLTIP | THB_FLAGS,
            id,
            bitmap: 0,
            icon,
            tip,
            flags: THBF_ENABLED,
        }
    }

    pub struct Taskbar {
        hwnd: Hwnd,
        list: *mut ITaskbarList3,
        icons: [Hicon; 4], // prev, play, pause, next
        added: bool,
        last_playing: Option<bool>,
        /// What `set_backdrop` was last given, so `set_acrylic` can apply it again.
        glass: std::cell::Cell<bool>,
        /// Whether the desktop glass frosts what is behind (Acrylic). Off while the engine bends the live screen itself.
        acrylic: std::cell::Cell<bool>,
    }

    impl Taskbar {
        pub fn new(hwnd: Hwnd, on_click: impl Fn(u8) + Send + Sync + 'static) -> Option<Self> {
            let _ = CALLBACK.set(Box::new(on_click));
            unsafe {
                // Dark titlebar immediately.
                let dark: u32 = 1;
                let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const u32 as *const c_void, 4);

                let _ = CoInitializeEx(std::ptr::null_mut(), 0x2); // COINIT_APARTMENTTHREADED
                let mut ptr: *mut c_void = std::ptr::null_mut();
                let hr = CoCreateInstance(&CLSID_TASKBAR_LIST, std::ptr::null_mut(), 0x1, &IID_ITASKBAR_LIST3, &mut ptr);
                if hr < 0 || ptr.is_null() {
                    return None;
                }
                let list = ptr as *mut ITaskbarList3;
                if ((*(*list).vtbl).hr_init)(list) < 0 {
                    ((*(*list).vtbl).release)(list);
                    return None;
                }
                SetWindowSubclass(hwnd, subclass_proc, 1, 0);
                let icons = [make_icon(ICON_PREV), make_icon(ICON_PLAY), make_icon(ICON_PAUSE), make_icon(ICON_NEXT)];
                let btns = [
                    make_button(BTN_PREV, icons[0], "السابق"),
                    make_button(BTN_PLAY, icons[1], "تشغيل"),
                    make_button(BTN_NEXT, icons[3], "التالي"),
                ];
                let added = ((*(*list).vtbl).thumb_bar_add_buttons)(list, hwnd, 3, btns.as_ptr()) >= 0;
                Some(Taskbar { hwnd, list, icons, added, last_playing: None, glass: std::cell::Cell::new(false), acrylic: std::cell::Cell::new(true) })
            }
        }

        /// Enables or disables Windows 11 Acrylic backdrop (`DWMSBT_TRANSIENTWINDOW`) with
        /// dark immersive mode. Combined with our deep dark smoked-glass tint in `glass.wgsl`,
        /// whatever is behind the window shines through softly like RustyFiles without ever
        /// washing out white text.
        pub fn set_backdrop(&self, desktop_glass: bool) {
            self.glass.set(desktop_glass);
            self.apply_backdrop();
        }

        /// Acrylic frosts and darkens what is behind the window; off, the window is clear glass.
        pub fn set_acrylic(&self, on: bool) {
            self.acrylic.set(on);
            self.apply_backdrop();
        }

        fn apply_backdrop(&self) {
            let (desktop_glass, acrylic) = (self.glass.get(), self.acrylic.get());
            unsafe {
                // Turn off legacy Vista blur-behind so it never conflicts with Win11 Acrylic.
                let bb = DwmBlurBehind { flags: 1, enable: 0, rgn: std::ptr::null_mut(), transition_on_max: 0 };
                let _ = DwmEnableBlurBehindWindow(self.hwnd, &bb);
                let dark: u32 = 1;
                let _ = DwmSetWindowAttribute(self.hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const u32 as *const c_void, 4);
                // The glass frame covers the window only with Acrylic behind it; without, Windows would fill it white.
                let m = if desktop_glass && acrylic {
                    Margins { left: -1, right: -1, top: -1, bottom: -1 }
                } else {
                    Margins { left: 0, right: 0, top: 0, bottom: 0 }
                };
                let _ = DwmExtendFrameIntoClientArea(self.hwnd, &m);
                let backdrop: u32 = if desktop_glass && acrylic { DWMSBT_TRANSIENTWINDOW } else { DWMSBT_NONE };
                let _ = DwmSetWindowAttribute(self.hwnd, DWMWA_SYSTEMBACKDROP_TYPE, &backdrop as *const u32 as *const c_void, 4);
                let _ = InvalidateRect(self.hwnd, std::ptr::null(), 1);
            }
        }

        pub fn update(&mut self, playing: bool, frac: f32) {
            unsafe {
                if self.added && self.last_playing != Some(playing) {
                    self.last_playing = Some(playing);
                    let btn = make_button(BTN_PLAY, if playing { self.icons[2] } else { self.icons[1] }, if playing { "إيقاف مؤقت" } else { "تشغيل" });
                    let _ = ((*(*self.list).vtbl).thumb_bar_update_buttons)(self.list, self.hwnd, 1, &btn);
                }
                let state = if playing {
                    TBPF_NORMAL
                } else if frac > 0.0 {
                    TBPF_PAUSED
                } else {
                    TBPF_NOPROGRESS
                };
                let _ = ((*(*self.list).vtbl).set_progress_state)(self.list, self.hwnd, state);
                if state != TBPF_NOPROGRESS {
                    let v = (frac.clamp(0.0, 1.0) * 1000.0) as u64;
                    let _ = ((*(*self.list).vtbl).set_progress_value)(self.list, self.hwnd, v, 1000);
                }
            }
        }
    }

    impl Drop for Taskbar {
        fn drop(&mut self) {
            unsafe {
                for icon in self.icons {
                    if !icon.is_null() {
                        DestroyIcon(icon);
                    }
                }
                ((*(*self.list).vtbl).release)(self.list);
            }
        }
    }
    pub fn copy_text_to_clipboard(s: &str) {
        const CF_UNICODETEXT: u32 = 13;
        let bytes: Vec<u8> = s.encode_utf16().chain(std::iter::once(0)).flat_map(u16::to_le_bytes).collect();
        set_clipboard(CF_UNICODETEXT, &bytes);
    }

    pub fn paste_text_from_clipboard() -> Option<String> {
        const CF_UNICODETEXT: u32 = 13;
        unsafe {
            if OpenClipboard(std::ptr::null_mut()) == 0 {
                return None;
            }
            let mut out = None;
            let mem = GetClipboardData(CF_UNICODETEXT);
            if !mem.is_null() {
                let ptr = GlobalLock(mem) as *const u16;
                if !ptr.is_null() {
                    // Bounded by the block's size: a text without its closing zero must not read past it.
                    let max = GlobalSize(mem) / 2;
                    let mut len = 0;
                    while len < max && *ptr.add(len) != 0 {
                        len += 1;
                    }
                    out = Some(String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len)));
                    GlobalUnlock(mem);
                }
            }
            CloseClipboard();
            out
        }
    }

    pub fn copy_rgba_to_clipboard(rgba: &[u8], w: u32, h: u32) -> bool {
        const CF_DIB: u32 = 8;
        let dib = super::rgba_to_dib(rgba, w, h);
        !dib.is_empty() && set_clipboard(CF_DIB, &dib)
    }

    /// Puts `data` on the clipboard as `format`; Windows owns the memory once it is set.
    fn set_clipboard(format: u32, data: &[u8]) -> bool {
        const GMEM_MOVEABLE: u32 = 0x0002;
        unsafe {
            if OpenClipboard(std::ptr::null_mut()) == 0 {
                return false;
            }
            EmptyClipboard();
            let mem = GlobalAlloc(GMEM_MOVEABLE, data.len());
            let mut ok = false;
            if !mem.is_null() {
                let ptr = GlobalLock(mem) as *mut u8;
                if !ptr.is_null() {
                    std::ptr::copy_nonoverlapping(data.as_ptr(), ptr, data.len());
                    GlobalUnlock(mem);
                    ok = !SetClipboardData(format, mem).is_null();
                }
                if !ok {
                    GlobalFree(mem);
                }
            }
            CloseClipboard();
            ok
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use std::ffi::c_void;
    pub struct Taskbar;
    impl Taskbar {
        pub fn new(_hwnd: *mut c_void, _on_click: impl Fn(u8) + Send + Sync + 'static) -> Option<Self> {
            None
        }
        pub fn set_backdrop(&self, _desktop_glass: bool) {}
        pub fn set_acrylic(&self, _on: bool) {}
        pub fn update(&mut self, _playing: bool, _frac: f32) {}
    }
    pub fn copy_rgba_to_clipboard(_rgba: &[u8], _w: u32, _h: u32) -> bool {
        false
    }
    pub fn copy_text_to_clipboard(_s: &str) {}
    pub fn paste_text_from_clipboard() -> Option<String> {
        None
    }
}

/// Encodes opaque RGBA pixels into a 32-bpp bottom-up Windows DIB (`BITMAPINFOHEADER` + BGRX rows).
pub fn rgba_to_dib(rgba: &[u8], w: u32, h: u32) -> Vec<u8> {
    let expected = (w as usize).saturating_mul(h as usize).saturating_mul(4);
    if w == 0 || h == 0 || rgba.len() < expected {
        return Vec::new();
    }
    let img_bytes = expected as u32;
    let mut out = Vec::with_capacity(40 + expected);
    out.extend_from_slice(&40u32.to_le_bytes()); // biSize
    out.extend_from_slice(&(w as i32).to_le_bytes()); // biWidth
    out.extend_from_slice(&(h as i32).to_le_bytes()); // biHeight (positive = bottom-up)
    out.extend_from_slice(&1u16.to_le_bytes()); // biPlanes
    out.extend_from_slice(&32u16.to_le_bytes()); // biBitCount
    out.extend_from_slice(&0u32.to_le_bytes()); // biCompression = BI_RGB
    out.extend_from_slice(&img_bytes.to_le_bytes()); // biSizeImage
    out.extend_from_slice(&[0u8; 16]); // XPels, YPels, ClrUsed, ClrImportant
    let row = w as usize * 4;
    for y in (0..h as usize).rev() {
        let src = &rgba[y * row..(y + 1) * row];
        for px in src.as_chunks::<4>().0 {
            out.extend_from_slice(&[px[2], px[1], px[0], 255]);
        }
    }
    out
}

pub use imp::{Taskbar, copy_rgba_to_clipboard, copy_text_to_clipboard, paste_text_from_clipboard};

#[cfg(test)]
mod tests {
    use super::rgba_to_dib;

    #[test]
    fn rgba_to_dib_flips_rows_and_swaps_rb() {
        // 1x2 image: top row red, bottom row blue.
        let rgba = [255, 0, 0, 255, 0, 0, 255, 128];
        let dib = rgba_to_dib(&rgba, 1, 2);
        assert_eq!(dib.len(), 40 + 8);
        assert_eq!(u32::from_le_bytes(dib[0..4].try_into().unwrap()), 40);
        // Bottom row (blue) comes first in BGRA: [255, 0, 0, 255].
        assert_eq!(&dib[40..44], &[255, 0, 0, 255]);
        // Top row (red) comes second in BGRA: [0, 0, 255, 255].
        assert_eq!(&dib[44..48], &[0, 0, 255, 255]);
    }
}
