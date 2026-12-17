//! Media keys, mini player.

use super::*;

pub(super) fn start_media_controls(st: &Shared) {
    if st.borrow().media.is_some() {
        return;
    }
    #[cfg(windows)]
    let hwnd = main_window_handle();
    #[cfg(not(windows))]
    let hwnd = None;
    if cfg!(windows) && hwnd.is_none() {
        return;
    }
    let config = souvlaki::PlatformConfig { display_name: "RyM", dbus_name: "rym_player_slint", hwnd };
    let Ok(mut controls) = souvlaki::MediaControls::new(config) else {
        log("media controls: not available");
        return;
    };
    if controls.attach(|e| send(Ev::MediaKey(e))).is_err() {
        log("media controls: couldn't attach");
        return;
    }
    let mut s = st.borrow_mut();
    s.media = Some(controls);
    s.media_sent = None;
}

/// This app's main window (Windows): its visible top window that isn't the mini player.
#[cfg(windows)]
pub(super) fn main_window_handle() -> Option<*mut std::ffi::c_void> {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn EnumWindows(each: unsafe extern "system" fn(isize, isize) -> i32, lparam: isize) -> i32;
        fn GetWindowThreadProcessId(hwnd: isize, pid: *mut u32) -> u32;
        fn IsWindowVisible(hwnd: isize) -> i32;
        fn GetWindowTextW(hwnd: isize, text: *mut u16, max: i32) -> i32;
    }
    unsafe extern "system" fn each(hwnd: isize, found: isize) -> i32 {
        let mut pid = 0u32;
        // SAFETY: plain Win32 calls on a window handle Windows just gave; `found` is our isize.
        unsafe {
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid != std::process::id() || IsWindowVisible(hwnd) == 0 {
                return 1;
            }
            let mut buf = [0u16; 256];
            let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), 256).max(0) as usize;
            let title = String::from_utf16_lossy(&buf[..n]);
            if title.is_empty() || title == MINI_TITLE {
                return 1;
            }
            *(found as *mut isize) = hwnd;
        }
        0
    }
    let mut found: isize = 0;
    // SAFETY: the callback writes only to `found`, which outlives the call.
    unsafe { EnumWindows(each, &mut found as *mut isize as isize) };
    (found != 0).then_some(found as *mut std::ffi::c_void)
}

pub(super) fn media_key(st: &Shared, key: souvlaki::MediaControlEvent) {
    use souvlaki::MediaControlEvent as K;
    let playing = st.borrow().audio.as_ref().is_some_and(|a| a.is_playing());
    match key {
        K::Toggle => toggle_playback(st),
        K::Play if !playing => toggle_playback(st),
        K::Pause | K::Stop if playing => toggle_playback(st),
        K::Next => {
            log("next: media key");
            skip(st)
        }
        K::Previous => previous(st),
        K::SetPosition(souvlaki::MediaPosition(at)) => {
            if let Some(a) = &st.borrow().audio {
                a.seek(at.as_secs_f32());
            }
        }
        _ => {}
    }
}

pub(super) fn media_sync(st: &Shared) {
    let Ok(mut s) = st.try_borrow_mut() else { return };
    if s.media.is_none() {
        return;
    }
    let Some(t) = s.q.now().cloned() else { return };
    let playing = s.audio.as_ref().is_some_and(|a| a.is_playing());
    let key = (t.video_id.clone(), playing);
    if s.media_sent.as_ref() == Some(&key) {
        return;
    }
    let pos = s.audio.as_ref().map_or(0.0, |a| a.position());
    let dur = s.audio.as_ref().and_then(|a| a.duration()).or_else(|| parse_duration(&t.duration));
    let new_song = s.media_sent.as_ref().is_none_or(|(id, _)| *id != t.video_id);
    s.media_sent = Some(key);
    let cover = t.thumb.as_ref().map(|u| rymplayer::api::thumb_sized(u, 544));
    let Some(m) = s.media.as_mut() else { return };
    if new_song {
        let _ = m.set_metadata(souvlaki::MediaMetadata {
            title: Some(&t.title),
            artist: Some(&t.artist),
            album: (!t.album.is_empty()).then_some(t.album.as_str()),
            cover_url: cover.as_deref(),
            duration: dur.map(Duration::from_secs_f32),
        });
    }
    let progress = Some(souvlaki::MediaPosition(Duration::from_secs_f32(pos.max(0.0))));
    let _ = m.set_playback(if playing { souvlaki::MediaPlayback::Playing { progress } } else { souvlaki::MediaPlayback::Paused { progress } });
}

/// The mini player: a small window above the others.
pub(super) fn show_mini(st: &Shared, on: bool) {
    if !on {
        let old = st.borrow_mut().mini.take();
        if let Some(w) = old {
            let _ = w.hide();
        }
        return;
    }
    let Ok(w) = MiniWindow::new() else { return };
    windows_font(&w);
    {
        let st = st.clone();
        w.on_hide_mini(move || {
            let st = st.clone();
            // Not while the mini window's own callback runs.
            slint::Timer::single_shot(Duration::ZERO, move || show_mini(&st, false));
        });
    }
    {
        let weak = w.as_weak();
        w.on_drag(move |dx, dy| {
            if let Some(w) = weak.upgrade() {
                let p = w.window().position();
                let scale = w.window().scale_factor();
                w.window().set_position(slint::PhysicalPosition::new(p.x + (dx * scale) as i32, p.y + (dy * scale) as i32));
            }
        });
    }
    // Its buttons do what the main window's do.
    let app = w.global::<App>();
    app.on_tr(|s| tr_any(&s).into());
    {
        let st = st.clone();
        app.on_toggle_play(move || toggle_playback(&st));
    }
    {
        let st = st.clone();
        app.on_next(move || {
            log("next: mini player");
            skip(&st)
        });
    }
    {
        let st = st.clone();
        app.on_previous(move || previous(&st));
    }
    let _ = w.show();
    st.borrow_mut().mini = Some(w);
    mini_sync(st);
}

/// Each window has its own copy of the App global: the mini window's follows the main one.
pub(super) fn mini_sync(st: &Shared) {
    let Ok(s) = st.try_borrow() else { return };
    let (Some(mini), Some(ui)) = (&s.mini, s.ui.upgrade()) else { return };
    let from = ui.global::<App>();
    let to = mini.global::<App>();
    if to.get_title() != from.get_title() || to.get_has_song() != from.get_has_song() || empty(&to.get_cover()) != empty(&from.get_cover()) {
        to.set_title(from.get_title());
        to.set_artist(from.get_artist());
        to.set_has_song(from.get_has_song());
        to.set_cover(from.get_cover());
    }
    if to.get_playing() != from.get_playing() {
        to.set_playing(from.get_playing());
    }
    let theme = ui.global::<Theme>().get_index();
    if mini.global::<Theme>().get_index() != theme {
        mini.global::<Theme>().set_index(theme);
    }
    let (custom, pal) = (ui.global::<Theme>().get_custom(), ui.global::<Theme>().get_p());
    if mini.global::<Theme>().get_custom() != custom || mini.global::<Theme>().get_p() != pal {
        mini.global::<Theme>().set_custom(custom);
        mini.global::<Theme>().set_p(pal);
    }
}

pub(super) fn set_update_text(st: &Shared, text: impl Into<String>) {
    st.borrow_mut().update_text = text.into();
    fill_settings(st);
}

/// RyM huB's "now playing" (Settings > Discord, off unless turned on), once per song.
pub(super) fn hub_share(st: &Shared) {
    let (vid, name, key, share) = {
        let mut s = st.borrow_mut();
        let Some(t) = s.q.now().cloned() else { return };
        // Shared, or linked (listening XP): either sends the song.
        let (share, key) = (s.config.hub_share, s.config.hub_key.clone());
        if (!share && key.is_empty()) || !rymplayer::is_youtube(&t.video_id) || s.shared == t.video_id {
            return;
        }
        s.shared = t.video_id.clone();
        (t.video_id, s.config.hub_name.clone(), key, share)
    };
    post(async move {
        if let Err(e) = rymplayer::discord::share_now_playing(vid, name, key, share).await {
            log(&format!("RyM huB: {e}"));
        }
        Ev::Done
    });
}

/// Last.fm: the song is "now playing", and its listening starts counting.
pub(super) fn lastfm_start(st: &Shared) {
    let mut s = st.borrow_mut();
    let Some(t) = s.q.now().cloned() else { return };
    let dur = s.audio.as_ref().and_then(|a| a.duration()).unwrap_or(0.0);
    let cfg = s.config.clone();
    if let Some(send) = s.scrobbler.start(&t, dur, &cfg) {
        post(async move {
            send.await;
            Ev::Done
        });
    }
}

/// The window's X: close RyM, hide it in the tray (the music goes on), or ask which.
pub(super) fn close_requested(st: &Shared) -> slint::CloseRequestResponse {
    // The desktop widget is on: the window goes, RyM stays by the clock, so the widget (and the
    // music) stay on the desktop with the app closed.
    if st.borrow().config.desk_widget && st.borrow().desk.is_some() {
        return to_tray_close(st);
    }
    let action = st.borrow().config.close_action.clone();
    match action.as_str() {
        "quit" => {
            quit(st);
            slint::CloseRequestResponse::HideWindow
        }
        "tray" => to_tray_close(st),
        _ => {
            with_app(st, |a| a.set_close_ask(true));
            slint::CloseRequestResponse::KeepWindowShown
        }
    }
}

/// Puts the window where it was (fitted to the screen it's on), maximized if it was.
pub(super) fn place_window(ui: &AppWindow, saved: Option<rymplayer::config::WindowPlace>) {
    use slint::winit_030::WinitWindowAccessor;
    let screen = ui.window().with_winit_window(|w| {
        let m = w.current_monitor().or_else(|| w.primary_monitor())?;
        let (p, s) = (m.position(), m.size());
        Some((p.x, p.y, s.width, s.height))
    });
    let Some(Some(screen)) = screen else { return };
    let now = ui.window().size();
    let p = rymplayer::config::fit_window(saved, (now.width, now.height), screen);
    ui.window().set_size(slint::PhysicalSize::new(p.w, p.h));
    ui.window().set_position(slint::PhysicalPosition::new(p.x, p.y));
    if p.maximized {
        ui.window().set_maximized(true);
    }
}

/// Keeps the window's place for next time (its size before maximizing, and whether it was).
pub(super) fn save_window(st: &Shared) {
    let Some(ui) = st.borrow().ui.upgrade() else { return };
    let w = ui.window();
    if !w.is_visible() || w.is_minimized() {
        return;
    }
    let maximized = w.is_maximized();
    let mut s = st.borrow_mut();
    let mut place = s.config.window.unwrap_or(rymplayer::config::WindowPlace { x: 0, y: 0, w: 0, h: 0, maximized });
    place.maximized = maximized;
    if !maximized {
        let (pos, size) = (w.position(), w.size());
        place = rymplayer::config::WindowPlace { x: pos.x, y: pos.y, w: size.width, h: size.height, maximized: false };
    }
    if place.w >= 200 && place.h >= 150 && s.config.window != Some(place) {
        s.config.window = Some(place);
        s.config.save();
    }
}

/// Closing to the tray: hidden by the clock, or (no tray) kept, minimized.
pub(super) fn to_tray_close(st: &Shared) -> slint::CloseRequestResponse {
    to_tray(st);
    if st.borrow().tray.is_some() { slint::CloseRequestResponse::HideWindow } else { slint::CloseRequestResponse::KeepWindowShown }
}

pub(super) fn to_tray(st: &Shared) {
    save_window(st);
    start_tray(st);
    // No tray (Linux without appindicator): minimized instead, so RyM can still be found.
    if st.borrow().tray.is_none() {
        if let Some(ui) = st.borrow().ui.upgrade() {
            ui.window().set_minimized(true);
        }
        return;
    }
    IN_TRAY.with(|t| t.set(true));
    let window = st.borrow().ui.upgrade();
    if let Some(ui) = window {
        let _ = ui.hide();
    }
    // The effects stop now, not at the next tick.
    animations(st);
}

pub(super) fn show_window(st: &Shared) {
    IN_TRAY.with(|t| t.set(false));
    let window = st.borrow().ui.upgrade();
    if let Some(ui) = window {
        let _ = ui.show();
        ui.window().set_minimized(false);
    }
    apply_app_icon(st);
    animations(st);
}

/// The picked icon on the window's title bar (and the layouts' logo), now that the window is up.
pub(super) fn apply_app_icon(st: &Shared) {
    let icon = st.borrow().config.gui_icon.clone();
    if let Some(ui) = st.borrow().ui.upgrade()
        && !set_app_icon(&ui, icon.as_deref())
    {
        set_app_icon(&ui, None);
    }
}

pub(super) fn quit(st: &Shared) {
    save_window(st);
    save_session(st);
    rymplayer::stats::flush();
    let (mini, float) = {
        let mut s = st.borrow_mut();
        (s.mini.take(), s.float.take())
    };
    if let Some(w) = mini {
        let _ = w.hide();
    }
    if let Some(w) = float {
        let _ = w.hide();
    }
    st.borrow_mut().tray = None;
    let _ = slint::quit_event_loop();
}

/// The tray icon while it's shown. On Linux it lives on its own GTK thread (GTK runs the tray's
/// menu there), so only this mark is kept here.
#[cfg(not(target_os = "linux"))]
pub(super) type TrayHandle = tray_icon::TrayIcon;
#[cfg(target_os = "linux")]
pub(super) struct TrayHandle;

/// The icon next to the clock: a click brings the window back; its menu shows it, plays or
/// pauses, skips, or quits.
pub(super) fn start_tray(st: &Shared) {
    if st.borrow().tray.is_some() {
        return;
    }
    #[cfg(not(target_os = "linux"))]
    match build_tray() {
        Ok(tray) => st.borrow_mut().tray = Some(tray),
        Err(e) => log(&format!("tray icon: {e}")),
    }
    #[cfg(target_os = "linux")]
    {
        // Without appindicator the tray crate stops the whole program: no tray then.
        // SAFETY: only opened to see that it's there, and closed at once.
        let found = ["libayatana-appindicator3.so.1", "libappindicator3.so.1", "libayatana-appindicator3.so", "libappindicator3.so"]
            .iter()
            .any(|name| unsafe { libloading::Library::new(name) }.is_ok());
        if !found {
            log("tray icon: no appindicator library (libayatana-appindicator3), so no tray");
            return;
        }
        // GTK on a thread of its own, the tray made and kept there; told back whether it worked.
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = std::thread::Builder::new().name("tray".into()).spawn(move || {
            if let Err(e) = gtk3::init() {
                let _ = tx.send(Err(format!("GTK: {e}")));
                return;
            }
            match build_tray() {
                Ok(tray) => {
                    let _ = tx.send(Ok(()));
                    let _keep = tray;
                    gtk3::main();
                }
                Err(e) => {
                    let _ = tx.send(Err(e));
                }
            }
        });
        match rx.recv_timeout(Duration::from_secs(3)) {
            Ok(Ok(())) => st.borrow_mut().tray = Some(TrayHandle),
            Ok(Err(e)) => log(&format!("tray icon: {e}")),
            Err(_) => log("tray icon: no answer from GTK"),
        }
    }
}

/// The tray icon with its menu; clicks and the menu's items come back as events.
pub(super) fn build_tray() -> Result<tray_icon::TrayIcon, String> {
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
    let menu = Menu::new();
    let _ = menu.append(&MenuItem::with_id("show", tr("Show RyM"), true, None));
    let _ = menu.append(&MenuItem::with_id("play", tr("Play / pause"), true, None));
    let _ = menu.append(&MenuItem::with_id("next", tr("Next"), true, None));
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&MenuItem::with_id("quit", tr("Quit RyM"), true, None));
    let icon = image::load_from_memory(include_bytes!("../../../assets/icons/rym-slint.png"))
        .ok()
        .map(|i| i.resize_exact(32, 32, image::imageops::FilterType::Triangle).to_rgba8())
        .and_then(|i| tray_icon::Icon::from_rgba(i.into_raw(), 32, 32).ok());
    let mut builder = TrayIconBuilder::new().with_menu(Box::new(menu)).with_tooltip("RyM").with_menu_on_left_click(false);
    if let Some(icon) = icon {
        builder = builder.with_icon(icon);
    }
    let tray = builder.build().map_err(|e| e.to_string())?;
    TrayIconEvent::set_event_handler(Some(|e: TrayIconEvent| {
        if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
            send(Ev::TrayShow);
        }
    }));
    MenuEvent::set_event_handler(Some(|e: MenuEvent| send(Ev::TrayMenu(e.id.0.clone()))));
    Ok(tray)
}

pub(super) fn check_updates(st: &Shared, asked: bool) {
    let beta = {
        let mut s = st.borrow_mut();
        s.config.last_update_check = rymplayer::updates::now();
        s.config.save();
        s.config.beta_updates
    };
    if asked {
        st.borrow_mut().update_text = tr("Checking…").into();
        fill_settings(st);
    }
    post(async move { Ev::Update(rymplayer::updates::check(beta).await, asked) });
}

/// Seamless Music: a phone of the same account plays while this app is idle: the music moves here.
pub(super) fn heard_peer(st: &Shared, note: rymplayer::link::Announce, ip: std::net::IpAddr) {
    // RaM points sync with the phone of the same account (at most every half hour).
    let mine = st.borrow().link.lock().ok().and_then(|p| p.account.clone());
    if let Some(key) = mine.filter(|k| note.kind == "phone" && rymplayer::link::same_account(&note.account, k)) {
        let port = note.port;
        // The phone heard last, for Mix Tastes.
        st.borrow_mut().last_phone = Some((ip, port, key.clone()));
        post(async move {
            let _ = rymplayer::link::sync_points(ip, port, &key).await;
            let _ = rymplayer::link::sync_talks(ip, port, &key).await;
            Ev::Done
        });
    }
    let key = {
        let mut s = st.borrow_mut();
        let key = s.link.lock().ok().and_then(|p| p.account.clone());
        let idle = !s.loading && !s.audio.as_ref().is_some_and(|a| a.is_playing());
        let on = s.config.cross_ears;
        if !s.peers.wants(&note, key.as_deref(), idle, on) {
            return;
        }
        key
    };
    let Some(key) = key else { return };
    let (device, port) = (note.device.clone(), note.port);
    // "Take over from the phone" off: asked first.
    if !st.borrow().config.link_auto {
        st.borrow_mut().peer_pending = Some((ip, port, key, device.clone()));
        let text = format!("{} {}:\n{} — {}", tr("Playing on"), device, note.title, note.artist);
        with_app(st, |a| {
            a.set_peer_text(text.into());
            a.set_peer_ask(true);
        });
        return;
    }
    post(async move { Ev::TookOver(device, rymplayer::link::take_over(ip, port, &key).await) });
}
