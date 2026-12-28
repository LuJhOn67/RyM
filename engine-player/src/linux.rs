//! What Windows gives the player by itself and Linux doesn't: Hyprland's socket (refraction,
//! hiding the window), the seconds nothing was touched, and the icon by the clock.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::Instant;

use super::UserEvent;

/// One request on Hyprland's socket, as `hyprctl` sends it but without starting a program:
/// it runs once a frame while a slider is dragged.
pub(super) fn hyprland_request(request: &str) -> std::io::Result<String> {
    use std::io::{Read, Write};
    let var = |name| std::env::var(name).map_err(std::io::Error::other);
    let path = format!("{}/hypr/{}/.socket.sock", var("XDG_RUNTIME_DIR")?, var("HYPRLAND_INSTANCE_SIGNATURE")?);
    let mut socket = std::os::unix::net::UnixStream::connect(path)?;
    // A stuck compositor must not hang the window.
    socket.set_read_timeout(Some(std::time::Duration::from_secs(1)))?;
    socket.set_write_timeout(Some(std::time::Duration::from_secs(1)))?;
    socket.write_all(request.as_bytes())?;
    let mut reply = String::new();
    socket.read_to_string(&mut reply)?;
    Ok(reply)
}

fn glass_active(status: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(status).is_ok_and(|v| v["version"] == "1.3.0-rym" && v["active"] == true)
}

/// Whether RyM's HyprGlass is there to bend the desktop, loading it when it is installed.
/// `RYM_HYPRLAND_REFRACTION=0` leaves it alone.
pub(super) fn hyprglass_ready() -> bool {
    const PLUGIN: &str = "/usr/lib/hyprland/rym-hyprglass.so";
    if std::env::var_os("RYM_HYPRLAND_REFRACTION").is_some_and(|v| v == "0") {
        return false;
    }
    let active = || hyprland_request("j/hyprglass status").is_ok_and(|s| glass_active(&s));
    active() || (std::path::Path::new(PLUGIN).is_file() && hyprland_request(&format!("/plugin load {PLUGIN}")).is_ok() && active())
}

/// The address of process `pid`'s main window in `j/clients`' answer.
fn window_of(clients: &str, pid: u32) -> Option<String> {
    let all = serde_json::from_str::<serde_json::Value>(clients).ok()?;
    let own = all.as_array()?.iter().find(|c| c["pid"] == pid && c["class"] == "rym-engine")?;
    Some(format!("address:{}", own["address"].as_str()?))
}

fn own_window() -> Option<String> {
    window_of(&hyprland_request("j/clients").ok()?, std::process::id())
}

fn move_to(window: &str, workspace: &str) -> bool {
    let request = format!(r#"/dispatch hl.dsp.window.move({{ workspace = {workspace}, follow = false, window = "{window}" }})"#);
    hyprland_request(&request).is_ok_and(|r| r == "ok")
}

/// A window can't hide itself on Wayland: Hyprland puts it on a workspace of its own.
pub(super) fn hyprland_hide() -> bool {
    own_window().is_some_and(|w| move_to(&w, r#""special:rym""#))
}

/// Brings it back to the workspace in view.
pub(super) fn hyprland_show() {
    let Ok(now) = hyprland_request("j/activeworkspace") else { return };
    let Some(id) = serde_json::from_str::<serde_json::Value>(&now).ok().and_then(|v| v["id"].as_i64()) else { return };
    let Some(window) = own_window() else { return };
    move_to(&window, &id.to_string());
    let _ = hyprland_request(&format!(r#"/dispatch hl.dsp.focus({{ window = "{window}" }})"#));
}

/// Milliseconds after `started()` at which the input went quiet, plus one; 0 while in use.
static QUIET_SINCE: AtomicU64 = AtomicU64::new(0);

fn started() -> Instant {
    static START: OnceLock<Instant> = OnceLock::new();
    *START.get_or_init(Instant::now)
}

/// Seconds since a key or the mouse was touched, from the compositor (`ext-idle-notify`);
/// None where it has no such thing.
pub(super) fn idle_secs() -> Option<u64> {
    static WATCHING: OnceLock<bool> = OnceLock::new();
    if !*WATCHING.get_or_init(watch_idle) {
        return None;
    }
    Some(match QUIET_SINCE.load(Ordering::Relaxed) {
        0 => 0,
        since => (started().elapsed().as_millis() as u64).saturating_sub(since - 1) / 1000,
    })
}

struct Idle;

mod dispatch {
    use super::{Idle, Ordering, QUIET_SINCE, started};
    use wayland_client::globals::GlobalListContents;
    use wayland_client::protocol::{wl_registry, wl_seat::WlSeat};
    use wayland_client::{Connection, Dispatch, QueueHandle, delegate_noop};
    use wayland_protocols::ext::idle_notify::v1::client::{
        ext_idle_notification_v1::{Event, ExtIdleNotificationV1},
        ext_idle_notifier_v1::ExtIdleNotifierV1,
    };

    impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Idle {
        fn event(_: &mut Self, _: &wl_registry::WlRegistry, _: wl_registry::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
    }
    impl Dispatch<ExtIdleNotificationV1, ()> for Idle {
        fn event(_: &mut Self, _: &ExtIdleNotificationV1, event: Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
            match event {
                // It speaks up after one quiet second.
                Event::Idled => QUIET_SINCE.store((started().elapsed().as_millis() as u64).saturating_sub(1000).max(1), Ordering::Relaxed),
                Event::Resumed => QUIET_SINCE.store(0, Ordering::Relaxed),
                _ => {}
            }
        }
    }
    delegate_noop!(Idle: ignore WlSeat);
    delegate_noop!(Idle: ExtIdleNotifierV1);
}

/// A connection and a thread of its own: the events only say when the input stops and returns.
fn watch_idle() -> bool {
    use wayland_client::protocol::wl_seat::WlSeat;
    use wayland_protocols::ext::idle_notify::v1::client::ext_idle_notifier_v1::ExtIdleNotifierV1;
    started();
    let Ok(connection) = wayland_client::Connection::connect_to_env() else { return false };
    let Ok((globals, mut queue)) = wayland_client::globals::registry_queue_init::<Idle>(&connection) else { return false };
    let handle = queue.handle();
    let (Ok(seat), Ok(notifier)) = (globals.bind::<WlSeat, _, _>(&handle, 1..=1, ()), globals.bind::<ExtIdleNotifierV1, _, _>(&handle, 1..=1, ())) else {
        return false;
    };
    let _ = notifier.get_idle_notification(1000, &seat, &handle, ());
    std::thread::Builder::new().name("idle".into()).spawn(move || while queue.blocking_dispatch(&mut Idle).is_ok() {}).is_ok()
}

/// The icon by the clock (StatusNotifierItem): a click brings the window back; its menu plays,
/// skips or quits.
pub(super) struct Icon {
    wake: winit::event_loop::EventLoopProxy<UserEvent>,
    picture: ksni::Icon,
    arabic: bool,
}

impl Icon {
    fn pick(&self, id: &str) {
        let _ = self.wake.send_event(UserEvent::Tray(id.into()));
    }
}

impl ksni::Tray for Icon {
    fn id(&self) -> String {
        "rym-engine".into()
    }
    fn title(&self) -> String {
        "RyM Engine".into()
    }
    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        vec![self.picture.clone()]
    }
    fn activate(&mut self, _: i32, _: i32) {
        self.pick("show");
    }
    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        let item = |id: &'static str, arabic: &str, english: &str| -> ksni::MenuItem<Self> {
            let label = if self.arabic { arabic } else { english }.to_string();
            ksni::menu::StandardItem { label, activate: Box::new(move |icon: &mut Self| icon.pick(id)), ..Default::default() }.into()
        };
        vec![
            item("show", "افتح المشغل", "Show the player"),
            item("toggle", "تشغيل / إيقاف", "Play / pause"),
            item("next", "التالي", "Next"),
            item("prev", "السابق", "Previous"),
            ksni::MenuItem::Separator,
            item("quit", "سد البرنامج", "Quit"),
        ]
    }
}

/// The protocol's pixels: ARGB, one byte each.
fn pixmap(picture: &image::RgbaImage) -> ksni::Icon {
    let small = image::imageops::resize(picture, 32, 32, image::imageops::FilterType::Triangle);
    let data = small.pixels().flat_map(|p| [p[3], p[0], p[1], p[2]]).collect();
    ksni::Icon { width: 32, height: 32, data }
}

pub(super) type Handle = ksni::blocking::Handle<Icon>;

/// Fails where no panel takes such icons.
pub(super) fn tray(wake: winit::event_loop::EventLoopProxy<UserEvent>, picture: &image::RgbaImage, arabic: bool) -> Result<Handle, String> {
    use ksni::blocking::TrayMethods;
    Icon { wake, picture: pixmap(picture), arabic }.spawn().map_err(|e| e.to_string())
}

pub(super) fn set_picture(tray: &Handle, picture: &image::RgbaImage) {
    let picture = pixmap(picture);
    tray.update(|icon| icon.picture = picture);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_rym_own_active_glass_counts() {
        assert!(glass_active(r#"{"version":"1.3.0-rym","active":true}"#));
        assert!(!glass_active(r#"{"version":"1.3.0","active":true}"#));
        assert!(!glass_active(r#"{"version":"1.3.0-rym","active":false}"#));
        assert!(!glass_active("unknown request"));
    }

    #[test]
    fn hides_only_this_process_main_window() {
        let all = r#"[{"pid":1,"class":"rym-engine","address":"0xa"},{"pid":2,"class":"rym-engine-lyrics","address":"0xb"},{"pid":2,"class":"rym-engine","address":"0xc"}]"#;
        assert_eq!(window_of(all, 2).as_deref(), Some("address:0xc"));
        assert_eq!(window_of(all, 3), None);
    }

    #[test]
    fn the_icon_is_argb() {
        let red = image::RgbaImage::from_pixel(64, 64, image::Rgba([200, 10, 20, 255]));
        assert_eq!(&pixmap(&red).data[..4], [255, 200, 10, 20]);
    }

    #[test]
    #[ignore = "needs a Wayland session, and nothing touched for a few seconds"]
    fn the_compositor_counts_the_quiet_seconds() {
        assert_eq!(idle_secs(), Some(0));
        std::thread::sleep(std::time::Duration::from_secs(4));
        assert!(idle_secs().unwrap() >= 2);
    }
}
