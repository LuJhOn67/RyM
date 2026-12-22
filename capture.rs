//! The screen behind the window, for the glass to bend (Windows only).
//!
//! WHY. Windows gives a program no pixels of what lies behind its window, so the glass could only
//! frost it (Acrylic). To bend it, the engine looks at the screen itself, without its own window.
//!
//! HOW. DXGI Desktop Duplication on a Direct3D 11 device on the SAME adapter as wgpu's Direct3D 12
//! device. Every new desktop picture is copied, on the GPU, into one of `RING` textures that are
//! shared by NT handle; wgpu opens the same textures (see `import`), so no pixel goes through the
//! CPU. Our own window is left out of the picture by `WDA_EXCLUDEFROMCAPTURE` (done by the
//! caller): otherwise the glass would bend its own picture. That flag hides the window from
//! screenshots, OBS and screen sharing too, which is why the whole thing is an opt-in setting.
//!
//! NO WAITING. The capture runs on its own thread. The drawing never waits for it: it reads the
//! index of the newest finished picture (`published`). A picture is published only after the GPU
//! has finished copying it (an event query), and the writer goes round `RING` textures, so a
//! texture is not written again until three newer pictures exist; the drawing reads the newest
//! one within a frame or two.
//!
//! IDLE. A picture is copied whenever the desktop changes (so the mirror is always whole), but the
//! window is woken only when a changed part touches the window (plus a margin for the bend), so a
//! static desktop, or a change elsewhere, costs no drawing.

#![allow(unsafe_op_in_unsafe_fn)] // the whole file is Windows COM calls, each one unsafe

use std::ffi::c_void;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicUsize, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use windows::Win32::Foundation::{HANDLE, HMODULE, LUID, RECT};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_QUERY_DESC, D3D11_QUERY_EVENT,
    D3D11_RESOURCE_MISC_SHARED, D3D11_RESOURCE_MISC_SHARED_NTHANDLE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11CreateDevice,
    ID3D11Device, ID3D11DeviceContext, ID3D11Query, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ERROR_ACCESS_LOST, DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO, DXGI_SHARED_RESOURCE_READ, IDXGIAdapter1, IDXGIFactory4,
    IDXGIOutput1, IDXGIOutput5, IDXGIOutputDuplication, IDXGIResource, IDXGIResource1,
};
use windows::core::Interface;

/// Textures in the ring: the one being drawn from, the newest, and the ones being written.
pub const RING: usize = 4;

/// The window's box in the captured monitor's pixels, and a margin around it that counts as "touching".
const MARGIN: i32 = 96;

/// What the capture thread tells the drawing when it has started.
struct Started {
    /// NT handles of the ring textures, as numbers (a handle is only a number inside this process).
    handles: [usize; RING],
    /// The monitor's size and place on the desktop, in pixels.
    size: [u32; 2],
    origin: [i32; 2],
}

// A message nobody takes (the start timed out) still owns its handles.
impl Drop for Started {
    fn drop(&mut self) {
        close(&self.handles);
    }
}

/// An open NT handle keeps its texture alive: without this each start leaks the whole ring.
fn close(handles: &[usize; RING]) {
    for &h in handles.iter().filter(|&&h| h != 0) {
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(HANDLE(h as *mut c_void));
        }
    }
}

pub struct Capture {
    stop: Arc<AtomicBool>,
    published: Arc<AtomicUsize>,
    /// Pictures published so far (for measuring).
    total: Arc<AtomicUsize>,
    /// Where the window is, in this monitor's pixels: x, y, width, height.
    window: Arc<[AtomicI32; 4]>,
    /// Set when the captured monitor handle stays invalid (unplugged / resolution changed).
    restart: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
    handles: [usize; RING],
    pub size: [u32; 2],
    pub origin: [i32; 2],
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
        close(&self.handles);
    }
}

impl Capture {
    /// Starts looking at the monitor that has the point `at` (desktop pixels), on the adapter with
    /// this `luid`. `wake` is called (from the capture thread) when the window should be drawn again.
    pub fn start(luid: (u32, i32), at: (i32, i32), wake: impl Fn() + Send + 'static) -> Result<Capture, String> {
        let stop = Arc::new(AtomicBool::new(false));
        let published = Arc::new(AtomicUsize::new(0));
        let window = Arc::new([AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0)]);
        let restart = Arc::new(AtomicBool::new(false));
        let (tx, rx) = std::sync::mpsc::channel::<Result<Started, String>>();
        let total = Arc::new(AtomicUsize::new(0));
        let (s, p, w, n, r) = (stop.clone(), published.clone(), window.clone(), total.clone(), restart.clone());
        let join = std::thread::Builder::new()
            .name("rym-capture".into())
            .spawn(move || unsafe {
                match Worker::new(luid, at) {
                    Ok(mut worker) => {
                        let _ = tx.send(Ok(Started { handles: worker.handles, size: worker.size, origin: worker.origin }));
                        worker.run(&s, &p, &n, &w, &r, &wake);
                    }
                    Err(e) => {
                        let _ = tx.send(Err(e));
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        match rx.recv_timeout(Duration::from_secs(5)) {
            // The handles move to the Capture; zeros are left behind for Started's drop.
            Ok(Ok(mut started)) => Ok(Capture { stop, published, total, window, restart, join: Some(join), handles: std::mem::take(&mut started.handles), size: started.size, origin: started.origin }),
            Ok(Err(e)) => {
                let _ = join.join();
                Err(e)
            }
            Err(_) => {
                stop.store(true, Ordering::Relaxed);
                Err("capture did not start in 5 s".into())
            }
        }
    }

    /// The window's box in desktop pixels (the capture turns it into the monitor's own).
    pub fn set_window(&self, x: i32, y: i32, w: i32, h: i32) {
        let o = self.origin;
        for (slot, v) in self.window.iter().zip([x - o[0], y - o[1], w, h]) {
            slot.store(v, Ordering::Relaxed);
        }
    }

    /// True if the monitor handle became stale (resolution change or disconnect) and should be reopened.
    pub fn needs_restart(&self) -> bool {
        self.restart.load(Ordering::Relaxed)
    }

    /// How many pictures have been published since the start.
    pub fn total(&self) -> usize {
        self.total.load(Ordering::Relaxed)
    }

    /// The ring texture with the newest finished picture.
    pub fn published(&self) -> usize {
        self.published.load(Ordering::Acquire)
    }

    /// Opens the ring textures on wgpu's Direct3D 12 device, so the shader reads them directly.
    pub fn import(&self, device: &wgpu::Device) -> Result<Vec<wgpu::Texture>, String> {
        unsafe {
            let hal = device.as_hal::<wgpu::hal::api::Dx12>().ok_or("the graphics device is not Direct3D 12")?;
            let d3d12 = hal.raw_device().clone();
            drop(hal);
            let size = wgpu::Extent3d { width: self.size[0], height: self.size[1], depth_or_array_layers: 1 };
            let desc = wgpu::TextureDescriptor {
                label: Some("desktop"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Bgra8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            };
            let mut out = Vec::new();
            for h in self.handles {
                let mut resource: Option<windows::Win32::Graphics::Direct3D12::ID3D12Resource> = None;
                d3d12.OpenSharedHandle(HANDLE(h as *mut c_void), &mut resource).map_err(|e| format!("OpenSharedHandle: {e}"))?;
                let resource = resource.ok_or("no resource")?;
                let raw = wgpu::hal::dx12::Device::texture_from_raw(resource, wgpu::TextureFormat::Bgra8Unorm, wgpu::TextureDimension::D2, size, 1, 1);
                out.push(device.create_texture_from_hal::<wgpu::hal::api::Dx12>(raw, &desc, wgpu::wgt::TextureUses::UNINITIALIZED));
            }
            Ok(out)
        }
    }
}

/// The adapter's id, to find the same graphics card on the Direct3D 11 side.
pub fn adapter_luid(device: &wgpu::Device) -> Option<(u32, i32)> {
    unsafe {
        let hal = device.as_hal::<wgpu::hal::api::Dx12>()?;
        let l = hal.raw_device().GetAdapterLuid();
        Some((l.LowPart, l.HighPart))
    }
}

struct Worker {
    device: ID3D11Device,
    ctx: ID3D11DeviceContext,
    output: IDXGIOutput1,
    dupl: IDXGIOutputDuplication,
    ring: Vec<ID3D11Texture2D>,
    query: ID3D11Query,
    handles: [usize; RING],
    size: [u32; 2],
    origin: [i32; 2],
}

unsafe fn rect_contains(r: &RECT, p: (i32, i32)) -> bool {
    p.0 >= r.left && p.0 < r.right && p.1 >= r.top && p.1 < r.bottom
}

impl Worker {
    unsafe fn new(luid: (u32, i32), at: (i32, i32)) -> Result<Worker, String> {
        let e = |what: &'static str| move |err: windows::core::Error| format!("{what}: {err}");
        let factory: IDXGIFactory4 = CreateDXGIFactory1().map_err(e("CreateDXGIFactory1"))?;
        let adapter: IDXGIAdapter1 = factory.EnumAdapterByLuid(LUID { LowPart: luid.0, HighPart: luid.1 }).map_err(e("EnumAdapterByLuid"))?;
        // The monitor that has the point, among the outputs of this adapter.
        let mut found: Option<(IDXGIOutput1, RECT)> = None;
        let mut i = 0;
        while let Ok(o) = adapter.EnumOutputs(i) {
            let desc = o.GetDesc().map_err(e("output desc"))?;
            if rect_contains(&desc.DesktopCoordinates, at) {
                found = Some((o.cast::<IDXGIOutput1>().map_err(e("IDXGIOutput1"))?, desc.DesktopCoordinates));
                break;
            }
            i += 1;
        }
        let (output, rc) = found.ok_or("no monitor on this graphics card")?;
        let size = [(rc.right - rc.left).max(1) as u32, (rc.bottom - rc.top).max(1) as u32];

        let mut device = None;
        let mut ctx = None;
        D3D11CreateDevice(&adapter, D3D_DRIVER_TYPE_UNKNOWN, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut ctx))
            .map_err(e("D3D11CreateDevice"))?;
        let (device, ctx) = (device.ok_or("no D3D11 device")?, ctx.ok_or("no D3D11 context")?);
        // First, because it is the one that fails while a full-screen game holds the screen, and a
        // failure after the handles below would leak the whole ring (they are only closed in Drop).
        let dupl = Self::duplicate(&output, &device)?;

        // The pictures the glass reads: one per ring place, shared by NT handle.
        let desc = D3D11_TEXTURE2D_DESC {
            Width: size[0],
            Height: size[1],
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
            CPUAccessFlags: 0,
            MiscFlags: (D3D11_RESOURCE_MISC_SHARED.0 | D3D11_RESOURCE_MISC_SHARED_NTHANDLE.0) as u32,
        };
        let mut ring = Vec::new();
        let mut handles = [0usize; RING];
        for slot in handles.iter_mut() {
            let mut t = None;
            device.CreateTexture2D(&desc, None, Some(&mut t)).map_err(e("CreateTexture2D"))?;
            let t = t.ok_or("no texture")?;
            let h = t.cast::<IDXGIResource1>().map_err(e("IDXGIResource1"))?.CreateSharedHandle(None, DXGI_SHARED_RESOURCE_READ.0, None).map_err(e("CreateSharedHandle"))?;
            *slot = h.0 as usize;
            ring.push(t);
        }
        let mut query = None;
        device.CreateQuery(&D3D11_QUERY_DESC { Query: D3D11_QUERY_EVENT, MiscFlags: 0 }, Some(&mut query)).map_err(e("CreateQuery"))?;
        let query = query.ok_or("no query")?;
        Ok(Worker { device, ctx, output, dupl, ring, query, handles, size, origin: [rc.left, rc.top] })
    }

    /// Asks for 8-bit pictures: on an HDR monitor Windows converts them for us.
    unsafe fn duplicate(output: &IDXGIOutput1, device: &ID3D11Device) -> Result<IDXGIOutputDuplication, String> {
        if let Ok(o5) = output.cast::<IDXGIOutput5>()
            && let Ok(d) = o5.DuplicateOutput1(device, 0, &[DXGI_FORMAT_B8G8R8A8_UNORM])
        {
            return Ok(d);
        }
        output.DuplicateOutput(device).map_err(|e| format!("DuplicateOutput: {e} (is another program already duplicating this screen?)"))
    }

    unsafe fn run(&mut self, stop: &AtomicBool, published: &AtomicUsize, total: &AtomicUsize, window: &[AtomicI32; 4], restart: &AtomicBool, wake: &(dyn Fn() + Send)) {
        let mut rects = vec![RECT::default(); 64];
        let mut lost = 0u32;
        // Never gives up on its own: after a long full-screen game the screen comes back, and so does the glass.
        while !stop.load(Ordering::Relaxed) {
            let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
            let mut res: Option<IDXGIResource> = None;
            match self.dupl.AcquireNextFrame(100, &mut info, &mut res) {
                Ok(()) => {
                    lost = 0;
                    // 0: only the pointer moved. The pointer is not in the picture anyway.
                    if info.LastPresentTime != 0
                        && let Some(frame) = res.as_ref().and_then(|r| r.cast::<ID3D11Texture2D>().ok())
                    {
                        let next = (published.load(Ordering::Relaxed) + 1) % RING;
                        self.ctx.CopyResource(&self.ring[next], &frame);
                        // Published only when the GPU has really finished the copy.
                        self.ctx.End(&self.query);
                        self.ctx.Flush();
                        // The query writes TRUE (4 bytes) when the GPU got there; the call itself says
                        // "success" either way, so the answer is in `done`.
                        let mut done = 0i32;
                        for spin in 0..2000u32 {
                            let _ = self.ctx.GetData(&self.query, Some(&mut done as *mut i32 as *mut c_void), 4, 0);
                            if done != 0 {
                                break;
                            }
                            // A copy takes well under a millisecond; if it takes longer, sleep, don't spin.
                            if spin < 8 {
                                std::thread::yield_now();
                            } else {
                                std::thread::sleep(Duration::from_micros(150));
                            }
                        }
                        published.store(next, Ordering::Release);
                        total.fetch_add(1, Ordering::Relaxed);
                        if self.touches_window(&mut rects, window) {
                            wake();
                        }
                    }
                    let _ = self.dupl.ReleaseFrame();
                }
                Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => {}
                Err(e) if e.code() == DXGI_ERROR_ACCESS_LOST => {
                    // A mode change, the lock screen, a full-screen game: look again in a moment.
                    std::thread::sleep(Duration::from_millis(250));
                    if let Ok(d) = Self::duplicate(&self.output, &self.device) {
                        self.dupl = d;
                        lost = 0;
                    } else {
                        lost += 1;
                        if lost >= 5 {
                            // Monitor may have disconnected or resized in place: ask sync_capture to reopen it.
                            restart.store(true, Ordering::Relaxed);
                            wake();
                        }
                        std::thread::sleep(Duration::from_millis(750));
                    }
                }
                Err(_) => std::thread::sleep(Duration::from_millis(100)),
            }
        }
    }

    /// Whether what changed in this picture is, or is near, the window.
    unsafe fn touches_window(&self, rects: &mut Vec<RECT>, window: &[AtomicI32; 4]) -> bool {
        let [wx, wy, ww, wh] = [0, 1, 2, 3].map(|i| window[i].load(Ordering::Relaxed));
        if ww <= 0 || wh <= 0 {
            return true;
        }
        let mut needed = 0u32;
        let bytes = (rects.len() * size_of::<RECT>()) as u32;
        if self.dupl.GetFrameDirtyRects(bytes, rects.as_mut_ptr(), &mut needed).is_err() {
            if needed as usize > rects.len() * size_of::<RECT>() {
                rects.resize(needed as usize / size_of::<RECT>() + 1, RECT::default());
                if self.dupl.GetFrameDirtyRects((rects.len() * size_of::<RECT>()) as u32, rects.as_mut_ptr(), &mut needed).is_err() {
                    return true;
                }
            } else {
                return true;
            }
        }
        let n = needed as usize / size_of::<RECT>();
        // Moved parts count too (a scrolled page): the whole picture is "touching" then.
        let (l, t, r, b) = (wx - MARGIN, wy - MARGIN, wx + ww + MARGIN, wy + wh + MARGIN);
        n == 0 || rects[..n].iter().any(|d| d.left < r && d.right > l && d.top < b && d.bottom > t)
    }
}

/// `RYM_ENGINE_CAPTURE_TEST=1`: looks at the screen for three seconds, opens the pictures on wgpu
/// and reads some pixels back, so the bridge between Direct3D 11 and 12 is proven without a window.
pub fn selftest() {
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
    desc.backends = wgpu::Backends::DX12;
    let instance = wgpu::Instance::new(desc);
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).expect("no adapter");
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).expect("no device");
    let luid = adapter_luid(&device).expect("not a Direct3D 12 device");
    println!("adapter {} luid {:?}", adapter.get_info().name, luid);
    let frames = Arc::new(AtomicUsize::new(0));
    let f = frames.clone();
    let t0 = std::time::Instant::now();
    let cap = match Capture::start(luid, (100, 100), move || {
        f.fetch_add(1, Ordering::Relaxed);
    }) {
        Ok(c) => c,
        Err(e) => {
            println!("capture failed: {e}");
            return;
        }
    };
    println!("started in {:?}: monitor {}x{} at {:?}", t0.elapsed(), cap.size[0], cap.size[1], cap.origin);
    let textures = match cap.import(&device) {
        Ok(t) => t,
        Err(e) => {
            println!("import failed: {e}");
            return;
        }
    };
    println!("imported {} textures into wgpu", textures.len());
    // Ask the capture to wake for changes anywhere (a zero window means "everything").
    cap.set_window(cap.origin[0], cap.origin[1], 0, 0);
    std::thread::sleep(Duration::from_secs(3));
    let idx = cap.published();
    let (w, h) = (cap.size[0], cap.size[1]);
    println!("{} pictures in 3 s ({:.1}/s); {} woke the window; newest in ring place {idx}", cap.total(), cap.total() as f32 / 3.0, frames.load(Ordering::Relaxed));
    // Read a 64x64 block from the middle of the newest picture back to the CPU.
    let (bx, by) = (w / 2 - 32, h / 2 - 32);
    let buf = device.create_buffer(&wgpu::BufferDescriptor { label: None, size: 256 * 64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
    let mut enc = device.create_command_encoder(&Default::default());
    enc.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo { texture: &textures[idx], mip_level: 0, origin: wgpu::Origin3d { x: bx, y: by, z: 0 }, aspect: wgpu::TextureAspect::All },
        wgpu::TexelCopyBufferInfo { buffer: &buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(256), rows_per_image: Some(64) } },
        wgpu::Extent3d { width: 64, height: 64, depth_or_array_layers: 1 },
    );
    queue.submit([enc.finish()]);
    buf.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let data = buf.slice(..).get_mapped_range().expect("mapped");
    let (mut sum, mut lit, mut distinct) = ([0u64; 3], 0u32, std::collections::HashSet::new());
    for y in 0..64usize {
        for x in 0..64usize {
            let o = y * 256 + x * 4;
            let (b, g, r) = (data[o] as u64, data[o + 1] as u64, data[o + 2] as u64);
            sum[0] += r;
            sum[1] += g;
            sum[2] += b;
            if r + g + b > 0 {
                lit += 1;
            }
            distinct.insert((data[o], data[o + 1], data[o + 2]));
        }
    }
    println!("middle 64x64: average rgb ({}, {}, {}), {lit}/4096 not black, {} different colours", sum[0] / 4096, sum[1] / 4096, sum[2] / 4096, distinct.len());
}

/// Hides the window from screenshots, recordings and screen sharing (and shows it again). The glass
/// looks at the screen WITHOUT the window; this is how it is left out of the picture. It is read
/// back, because if Windows says no the glass would see itself and wash out to white.
pub fn hide_from_capture(hwnd: isize, hide: bool) -> Result<(), String> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowDisplayAffinity, SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE};
    unsafe {
        let h = HWND(hwnd as *mut c_void);
        SetWindowDisplayAffinity(h, if hide { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE }).map_err(|e| format!("SetWindowDisplayAffinity: {e}"))?;
        let mut got = 0u32;
        GetWindowDisplayAffinity(h, &mut got).map_err(|e| format!("GetWindowDisplayAffinity: {e}"))?;
        if (got == WDA_EXCLUDEFROMCAPTURE.0) != hide {
            return Err(format!("the window's capture setting is {got} after setting it to {}", if hide { "exclude" } else { "none" }));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_start_nobody_waited_for_closes_its_handles() {
        use windows::Win32::System::Threading::{CreateEventW, OpenEventW, SYNCHRONIZATION_SYNCHRONIZE};
        use windows::core::HSTRING;
        // Named, so the check asks about the object: a closed handle's number is soon reused elsewhere.
        let names: [HSTRING; RING] = std::array::from_fn(|i| HSTRING::from(format!("rym-capture-test-{}-{i}", std::process::id())));
        let handles: [usize; RING] = std::array::from_fn(|i| unsafe { CreateEventW(None, false, false, &names[i]) }.unwrap().0 as usize);
        let (tx, rx) = std::sync::mpsc::channel();
        drop(rx);
        let _ = tx.send(Started { handles, size: [0; 2], origin: [0; 2] });
        for name in &names {
            assert!(unsafe { OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, false, name) }.is_err(), "{name} was left open");
        }
    }
}
