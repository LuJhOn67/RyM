//! Background results.

use super::*;

/// The header's account: the picture (a menu with the name, the handle and Sign out) when
/// signed in; a "Sign in" button when not (`guest`); nothing while it isn't known yet.
pub(super) fn show_account(ui: &Shared, who: Option<&rymplayer::api::Account>, photo: Option<&gdk::Texture>, guest: bool) {
    let (account, sign_in) = {
        let s = ui.borrow();
        (s.w.account.clone(), s.w.sign_in.clone())
    };
    sign_in.set_visible(guest && who.is_none());
    let Some(a) = who else {
        account.set_visible(false);
        return;
    };
    let picture = |size: i32| -> gtk::Image {
        let img = match photo {
            Some(t) => gtk::Image::from_paintable(Some(t)),
            None => gtk::Image::from_icon_name("avatar-default-symbolic"),
        };
        img.set_pixel_size(size);
        img.add_css_class("avatar");
        img.set_overflow(gtk::Overflow::Hidden);
        img
    };
    account.set_child(Some(&picture(30)));
    account.set_tooltip_text(Some(&a.name));
    let col = gtk::Box::new(Orientation::Vertical, 6);
    col.set_margin_top(14);
    col.set_margin_bottom(12);
    col.set_margin_start(16);
    col.set_margin_end(16);
    let big = picture(72);
    big.set_halign(Align::Center);
    col.append(&big);
    let name = label(&a.name, &["title"]);
    name.set_halign(Align::Center);
    col.append(&name);
    if !a.handle.is_empty() {
        let handle = label(&a.handle, &["dim", "small"]);
        handle.set_halign(Align::Center);
        col.append(&handle);
    }
    let out = Button::with_label(tr("Sign out"));
    out.add_css_class("ghost");
    out.set_margin_top(8);
    let pop = gtk::Popover::new();
    {
        let (ui, pop) = (ui.clone(), pop.clone());
        out.connect_clicked(move |_| {
            pop.popdown();
            sign_in_or_out(&ui);
        });
    }
    col.append(&out);
    pop.set_child(Some(&col));
    account.set_popover(Some(&pop));
    account.set_visible(true);
}

pub(super) const MINI_TITLE: &str = "RyM mini player";

/// The mini player: a small window above the others with the cover, the song, and
/// previous / play / next (dragged by the cover or the names).
pub(super) fn show_mini(ui: &Shared, on: bool) {
    if !on {
        let old = ui.borrow_mut().mini.take();
        if let Some((w, ..)) = old {
            w.destroy();
        }
        return;
    }
    if ui.borrow().mini.is_some() {
        return;
    }
    let win = gtk::Window::new();
    win.set_title(Some(MINI_TITLE));
    win.set_decorated(false);
    win.set_default_size(380, 76);
    win.set_resizable(false);
    win.add_css_class("rym");
    win.add_css_class("mini-win");
    let row = gtk::Box::new(Orientation::Horizontal, 10);
    row.set_margin_top(8);
    row.set_margin_bottom(8);
    row.set_margin_start(8);
    row.set_margin_end(6);
    let art = picture(60, "cover");
    let names = gtk::Box::new(Orientation::Vertical, 2);
    names.set_hexpand(true);
    names.set_valign(Align::Center);
    let title = label(tr("Nothing playing"), &["title"]);
    let artist = label("", &["dim", "small"]);
    names.append(&title);
    names.append(&artist);
    let prev = icon_button("media-skip-backward-symbolic", tr("Previous"), &[]);
    let play = icon_button("media-playback-start-symbolic", tr("Play / pause"), &[]);
    let next = icon_button("media-skip-forward-symbolic", tr("Next"), &[]);
    let close = icon_button("window-close-symbolic", tr("Close"), &["dim"]);
    for b in [&prev, &play, &next, &close] {
        b.set_valign(Align::Center);
    }
    row.append(&art);
    row.append(&names);
    row.append(&prev);
    row.append(&play);
    row.append(&next);
    row.append(&close);
    win.set_child(Some(&row));
    // Dragged by the cover or the names (the buttons keep their clicks).
    for handle in [art.upcast_ref::<gtk::Widget>(), names.upcast_ref::<gtk::Widget>()] {
        let press = gtk::GestureClick::new();
        let w = win.clone();
        press.connect_pressed(move |g, _, x, y| {
            if let (Some(surface), Some(device)) = (w.surface(), g.device())
                && let Ok(top) = surface.downcast::<gdk::Toplevel>()
            {
                top.begin_move(&device, g.current_button() as i32, x, y, g.current_event_time());
            }
        });
        handle.add_controller(press);
    }
    {
        let ui = ui.clone();
        prev.connect_clicked(move |_| previous(&ui));
    }
    {
        let ui = ui.clone();
        play.connect_clicked(move |_| toggle_playback(&ui));
    }
    {
        let ui = ui.clone();
        next.connect_clicked(move |_| skip(&ui));
    }
    {
        let ui = ui.clone();
        close.connect_clicked(move |_| show_mini(&ui, false));
    }
    win.present();
    #[cfg(windows)]
    glib::timeout_add_local_once(Duration::from_millis(200), || window_on_top(MINI_TITLE, false));
    let mut s = ui.borrow_mut();
    s.mini = Some((win, art, title, artist, play));
    s.mini_for = None;
}

/// The mini player follows the song and play / pause (touched only when they change).
pub(super) fn mini_sync(ui: &Shared) {
    let mut wants = Wants::new();
    {
        let Ok(mut s) = ui.try_borrow_mut() else { return };
        let Some((_, art, title, artist, play)) = s.mini.clone() else { return };
        let Some(t) = s.q.now().cloned() else { return };
        let playing = s.audio.as_ref().is_some_and(|a| a.is_playing());
        let key = (t.video_id.clone(), playing);
        if s.mini_for.as_ref() == Some(&key) {
            return;
        }
        let new_song = s.mini_for.as_ref().is_none_or(|(id, _)| *id != t.video_id);
        s.mini_for = Some(key);
        play.set_icon_name(if playing { "media-playback-pause-symbolic" } else { "media-playback-start-symbolic" });
        if new_song {
            title.set_text(&t.title);
            artist.set_text(&t.artist);
            let pic = cover(&s, t.thumb.as_ref(), ROW_PX, 60, "cover", &mut wants);
            match pic.paintable() {
                Some(p) => art.set_paintable(Some(&p)),
                None => {
                    art.set_paintable(gdk::Paintable::NONE);
                    if let Some((url, px, _)) = wants.pop() {
                        wants.push((url, px, art.clone()));
                    }
                }
            }
        }
    }
    want_covers(ui, wants);
}

/// "Save Up next as a playlist": a name, then a new playlist in the account with the playing song
/// and every song after it.
pub(super) fn save_queue_dialog(ui: &Shared) {
    let songs: Vec<Track> = {
        let s = ui.borrow();
        let from = s.q.current.unwrap_or(0);
        s.q.songs.iter().skip(from).filter(|t| t.link.is_none() && rymplayer::is_youtube(&t.video_id)).cloned().collect()
    };
    if songs.is_empty() || !signed_in(ui) {
        toast(ui, tr(if songs.is_empty() { "Nothing to save" } else { "Sign in to save playlists" }));
        return;
    }
    let parent = ui.borrow().w.window.clone();
    let win = gtk::Window::builder().transient_for(&parent).modal(true).default_width(380).title(tr("Save Up next as a playlist")).build();
    win.add_css_class("rym");
    let col = gtk::Box::new(Orientation::Vertical, 10);
    col.set_margin_top(18);
    col.set_margin_bottom(18);
    col.set_margin_start(20);
    col.set_margin_end(20);
    col.append(&label(&count(songs.len(), "songs"), &["dim"]));
    let name = gtk::Entry::new();
    name.add_css_class("search");
    name.set_text(&format!("RyM · {}", songs[0].title));
    col.append(&name);
    let buttons = gtk::Box::new(Orientation::Horizontal, 10);
    buttons.set_halign(Align::End);
    let cancel = Button::with_label(tr("Cancel"));
    cancel.add_css_class("ghost");
    let save = Button::with_label(tr("Save"));
    save.add_css_class("pill");
    {
        let win = win.clone();
        cancel.connect_clicked(move |_| win.close());
    }
    {
        let (win, ui, name) = (win.clone(), ui.clone(), name.clone());
        save.connect_clicked(move |_| {
            let title = name.text().trim().to_string();
            if title.is_empty() {
                return;
            }
            win.close();
            let Some(api) = api_of(&ui) else { return };
            let songs = songs.clone();
            toast(&ui, tr("Saving the playlist..."));
            post(&ui, async move {
                let made = api.clone().create_playlist(title.clone()).await;
                let msg = match made {
                    Ok(p) => {
                        let mut added = 0;
                        for t in &songs {
                            if api.clone().add_to_playlist(p.id.clone(), t.video_id.clone()).await.is_ok() {
                                added += 1;
                            }
                        }
                        format!("{} \"{}\" ({})", tr("Saved"), iso(&title), count(added, "songs"))
                    }
                    Err(e) => format!("{}: {e}", tr("Couldn't save the playlist")),
                };
                Ev::Saved(msg, api.library_playlists().await)
            });
        });
    }
    buttons.append(&cancel);
    buttons.append(&save);
    col.append(&buttons);
    win.set_child(Some(&col));
    win.present();
}

/// The media keys and the system's media controls (Windows: the volume flyout with the song and
/// its cover; Linux: MPRIS), started once the window is up.
pub(super) fn start_media_controls(ui: &Shared) {
    if ui.borrow().media.is_some() {
        return;
    }
    #[cfg(windows)]
    let hwnd = main_window_handle();
    #[cfg(not(windows))]
    let hwnd = None;
    if cfg!(windows) && hwnd.is_none() {
        return;
    }
    let config = souvlaki::PlatformConfig { display_name: "RyM", dbus_name: "rym_player", hwnd };
    let Ok(mut controls) = souvlaki::MediaControls::new(config) else {
        log("media controls: not available");
        return;
    };
    let tx = ui.borrow().tx.clone();
    if controls.attach(move |e| {
        let _ = tx.send(Ev::MediaKey(e));
    }).is_err() {
        log("media controls: couldn't attach");
        return;
    }
    let mut s = ui.borrow_mut();
    s.media = Some(controls);
    s.media_sent = None;
}

/// This app's main window (Windows): its visible top window that isn't the floating lyrics.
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
            if title.is_empty() || title == OVERLAY_TITLE {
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

/// A media key pressed (or the system's controls used).
pub(super) fn media_key(ui: &Shared, key: souvlaki::MediaControlEvent) {
    use souvlaki::MediaControlEvent as K;
    let playing = ui.borrow().audio.as_ref().is_some_and(|a| a.is_playing());
    match key {
        K::Toggle => toggle_playback(ui),
        K::Play if !playing => toggle_playback(ui),
        K::Pause | K::Stop if playing => toggle_playback(ui),
        K::Next => skip(ui),
        K::Previous => previous(ui),
        K::SetPosition(souvlaki::MediaPosition(at)) => {
            if let Some(a) = &ui.borrow().audio {
                a.seek(at.as_secs_f32());
            }
        }
        _ => {}
    }
}

/// The system's media controls follow the song and play/pause (told only when those change).
pub(super) fn media_sync(ui: &Shared) {
    let Ok(mut s) = ui.try_borrow_mut() else { return };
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

/// Seamless Music (RyM Link): a phone of the same account plays while this app is idle: the music moves here
/// (or, with "ask" chosen, a question first). Once per song and phone.
pub(super) fn heard_peer(ui: &Shared, note: rymplayer::link::Announce, ip: std::net::IpAddr) {
    // RaM points sync with the phone of the same account (at most every half hour).
    let mine = ui.borrow().link.lock().ok().and_then(|p| p.account.clone());
    if let Some(key) = mine.filter(|k| note.kind == "phone" && rymplayer::link::same_account(&note.account, k)) {
        let port = note.port;
        ui.borrow_mut().last_phone = Some((ip, port, key.clone()));
        post(ui, async move {
            let _ = rymplayer::link::sync_points(ip, port, &key).await;
            let _ = rymplayer::link::sync_talks(ip, port, &key).await;
            Ev::Done
        });
    }
    let (mine, auto) = {
        let mut s = ui.borrow_mut();
        let mine = s.link.lock().ok().and_then(|p| p.account.clone());
        let idle = !s.loading && !s.audio.as_ref().is_some_and(|a| a.is_playing());
        // Seamless Music off: the phones are ignored.
        let on = s.config.cross_ears;
        if !s.peers.wants(&note, mine.as_deref(), idle, on) {
            return;
        }
        (mine, s.config.link_auto)
    };
    let Some(key) = mine else { return };
    let take = {
        let ui = ui.clone();
        let (device, port, key) = (note.device.clone(), note.port, key.clone());
        move || {
            let device = device.clone();
            let key = key.clone();
            post(&ui, async move { Ev::TookOver(device, rymplayer::link::take_over(ip, port, &key).await) });
        }
    };
    if auto {
        take();
        return;
    }
    // Asked first: what plays on the phone, and "Play here".
    let parent = ui.borrow().w.window.clone();
    let win = gtk::Window::builder().transient_for(&parent).modal(true).default_width(420).title("RyM").build();
    win.add_css_class("rym");
    let col = gtk::Box::new(Orientation::Vertical, 10);
    col.set_margin_top(18);
    col.set_margin_bottom(18);
    col.set_margin_start(20);
    col.set_margin_end(20);
    col.append(&label(&format!("{} {}", tr("Playing on"), note.device), &["dim"]));
    col.append(&label(&note.title, &["heading"]));
    col.append(&label(&note.artist, &["dim"]));
    let buttons = gtk::Box::new(Orientation::Horizontal, 10);
    buttons.set_halign(Align::End);
    let no = Button::with_label(tr("Not now"));
    no.add_css_class("ghost");
    let yes = Button::with_label(tr("Play here"));
    yes.add_css_class("pill");
    {
        let win = win.clone();
        no.connect_clicked(move |_| win.close());
    }
    {
        let win = win.clone();
        yes.connect_clicked(move |_| {
            take();
            win.close();
        });
    }
    buttons.append(&no);
    buttons.append(&yes);
    col.append(&buttons);
    win.set_child(Some(&col));
    win.present();
}

/// Asks for suggestions for the search box's text after `wait_ms` (each keystroke starts the
/// wait again, so only the last one asks).
pub(super) fn ask_suggestions(ui: &Shared, wait_ms: u64) {
    // Called from focus changes, which can happen inside other calls: if the state is in use,
    // a moment later.
    if ui.try_borrow_mut().is_err() {
        let ui = ui.clone();
        glib::idle_add_local_once(move || ask_suggestions(&ui, wait_ms));
        return;
    }
    let waiting = ui.borrow_mut().suggest_wait.take();
    if let Some(id) = waiting {
        id.remove();
    }
    let ui2 = ui.clone();
    let id = glib::timeout_add_local_once(Duration::from_millis(wait_ms), move || {
        ui2.borrow_mut().suggest_wait = None;
        let Some(api) = api_of(&ui2) else { return };
        let text = ui2.borrow().w.search.text().trim().to_string();
        ui2.borrow_mut().suggest_for = Some(text.clone());
        post(&ui2, async move { Ev::Suggestions(text.clone(), api.search_suggestions(text).await) });
    });
    ui.borrow_mut().suggest_wait = Some(id);
}

/// The suggestions under the search box: a click searches it; a past search can be taken off the
/// account's history (✕).
pub(super) fn show_suggestions(ui: &Shared, list: Vec<rymplayer::api::Suggestion>) {
    let (pop, rows, entry) = {
        let s = ui.borrow();
        (s.w.suggest.clone(), s.w.suggest_box.clone(), s.w.search.clone())
    };
    clear(&rows);
    if list.is_empty() || !entry.has_focus() && !entry.first_child().is_some_and(|c| c.has_focus()) {
        pop.popdown();
        return;
    }
    rows.set_size_request(entry.width().max(320), -1);
    for sug in list.into_iter().take(10) {
        let row = gtk::Box::new(Orientation::Horizontal, 10);
        let pick = Button::new();
        pick.add_css_class("flat-row");
        pick.set_hexpand(true);
        let inner = gtk::Box::new(Orientation::Horizontal, 10);
        inner.append(&gtk::Image::from_icon_name(if sug.from_history() { "document-open-recent-symbolic" } else { "system-search-symbolic" }));
        let l = label(&sug.text, &[]);
        l.set_hexpand(true);
        inner.append(&l);
        pick.set_child(Some(&inner));
        {
            let (ui, text, pop, entry) = (ui.clone(), sug.text.clone(), pop.clone(), entry.clone());
            pick.connect_clicked(move |_| {
                entry.set_text(&text);
                pop.popdown();
                search_songs(&ui, text.clone());
            });
        }
        row.append(&pick);
        if let Some(token) = sug.forget.clone().filter(|t| !t.is_empty()) {
            let x = icon_button("window-close-symbolic", tr("Remove from search history"), &["dim"]);
            let (ui, row2, rows2) = (ui.clone(), row.clone(), rows.clone());
            x.connect_clicked(move |_| {
                rows2.remove(&row2);
                if let Some(api) = api_of(&ui) {
                    let token = token.clone();
                    post(&ui, async move {
                        let _ = api.forget_search(token).await;
                        Ev::Done
                    });
                }
            });
            row.append(&x);
        }
        rows.append(&row);
    }
    pop.popup();
}

/// Opens or closes the playing song's page: it rises over the pages, its cover zooming in, with
/// the lyrics and Up next beside it.
pub(super) fn show_side(w: &Widgets, open: bool) {
    if open == side_shown(w) {
        return;
    }
    w.stack.set_transition_type(if open { gtk::StackTransitionType::OverUp } else { gtk::StackTransitionType::UnderDown });
    w.stack.set_visible_child_name(if open { "now" } else { "page" });
    if open {
        // The zoom runs again each time (the class is put back once it was off).
        w.np_art.remove_css_class("zoom");
        let art = w.np_art.clone();
        glib::idle_add_local_once(move || art.add_css_class("zoom"));
    }
}

pub(super) fn side_shown(w: &Widgets) -> bool {
    w.stack.visible_child_name().as_deref() == Some("now")
}

/// Going to a page leaves the song's page (and songs starting on their own don't bring it back;
/// playing one from a list does).
pub(super) fn to_page(ui: &Shared) {
    let mut s = ui.borrow_mut();
    s.side_closed = true;
    show_side(&s.w, false);
}

/// A song played from a list or a card opens its page.
pub(super) fn song_page_on_play(ui: &Shared) {
    ui.borrow_mut().side_closed = false;
}

/// RyM YTM: the library's playlists in the side menu; each opens.
pub(super) fn fill_nav_lists(ui: &Shared) {
    let (lists, playlists) = {
        let s = ui.borrow();
        if !s.w.ytm {
            return;
        }
        (s.w.nav_lists.clone(), s.playlists.clone())
    };
    clear(&lists);
    for p in playlists {
        let b = Button::new();
        b.add_css_class("pl");
        b.set_child(Some(&label(&p.title, &["title", "small"])));
        let ui = ui.clone();
        b.connect_clicked(move |_| {
            if let Some(api) = api_of(&ui) {
                open_songs(&ui, p.title.clone(), api.playlist_tracks(p.id.clone()));
            }
        });
        lists.append(&b);
    }
}

/// The playing song's cover on the bar, and the big one on its page.
pub(super) fn show_cover(s: &Ui, t: &Track, wants: &mut Wants) {
    for (px, size, target) in [(ROW_PX, 52, s.w.bar_cover.clone()), (BIG_PX, 480, s.w.np_art.clone())] {
        let pic = cover(s, t.thumb.as_ref(), px, size, "cover", wants);
        match pic.paintable() {
            Some(p) => target.set_paintable(Some(&p)),
            None => {
                target.set_paintable(gdk::Paintable::NONE);
                if let Some((url, px, _)) = wants.pop() {
                    wants.push((url, px, target));
                }
            }
        }
    }
}

pub(super) fn sign_in_or_out(ui: &Shared) {
    if signed_in(ui) {
        rymplayer::secret::forget_cookie();
        page_cache::clear();
        {
            let mut s = ui.borrow_mut();
            if let Some(a) = &mut s.audio {
                a.stop();
            }
            s.liked.clear();
            s.liked_tracks.clear();
            s.playlists.clear();
            s.home.clear();
            s.home_loading = true;
            s.account = None;
            // Signed out: RyM Link stops answering for that account.
            if let Ok(mut p) = s.link.lock() {
                p.account = None;
            }
            s.last_phone = None;
        }
        show_account(ui, None, None, true);
        post(ui, async { Ev::Auth(AuthMode::Guest, Api::guest().await) });
        go(ui, Page::Home);
        return;
    }
    toast(ui, tr("Finish signing in in the Google window"));
    post(ui, async {
        let r = async {
            let cookie = login::sign_in().await?;
            Api::with_cookie(cookie).await
        }
        .await;
        Ev::Auth(AuthMode::NewLogin, r)
    });
}

pub(super) fn poll_events(ui: &Shared) {
    loop {
        let ev = ui.borrow().rx.try_recv();
        let Ok(ev) = ev else { break };
        match ev {
            Ev::Auth(mode, Ok(api)) => {
                let user = api.logged_in();
                ui.borrow_mut().api = Some(api.clone());
                show_account(ui, None, None, !user);
                if user {
                    let api2 = api.clone();
                    post(ui, async move { Ev::Account(api2.account().await) });
                    post(ui, async move { Ev::Playlists(api.library_playlists().await) });
                }
                if matches!(mode, AuthMode::NewLogin) {
                    toast(ui, tr("Signed in"));
                }
                ui.borrow_mut().home_loading = false;
                refresh_home(ui);
                if ui.borrow().page == Page::Settings {
                    render(ui);
                }
                let waiting = ui.borrow_mut().pending_link.take();
                if let Some(link) = waiting {
                    open_incoming(ui, link);
                }
            }
            Ev::Incoming(link) => {
                let window = ui.borrow().w.window.clone();
                window.present();
                open_incoming(ui, link);
            }
            Ev::Handed(Ok(songs)) => {
                let songs: Vec<Track> = songs.into_iter().filter(|t| !t.video_id.is_empty() && t.link.is_none()).collect();
                if songs.is_empty() {
                    toast(ui, tr("No songs in"));
                } else {
                    play_list(ui, &songs, 0);
                }
            }
            Ev::Handed(Err(e)) => toast(ui, &e.to_string()),
            Ev::Auth(mode, Err(e)) => match mode {
                AuthMode::Saved => {
                    toast(ui, tr("Your saved sign-in ended: continuing as a guest"));
                    post(ui, async { Ev::Auth(AuthMode::Guest, Api::guest().await) });
                }
                AuthMode::NewLogin => toast(ui, &format!("{}: {e}", tr("Sign-in failed"))),
                AuthMode::Guest => {
                    ui.borrow_mut().home_loading = false;
                    toast(ui, &format!("{}: {e}", tr("Can't reach YouTube Music")));
                    render(ui);
                }
            },
            Ev::Account(Ok(a)) => {
                show_account(ui, Some(&a), None, false);
                if let Some(url) = a.photo.clone() {
                    post(ui, async move {
                        let bytes = async { Ok::<_, anyhow::Error>(reqwest::get(&url).await?.error_for_status()?.bytes().await?.to_vec()) }.await;
                        Ev::Avatar(url, bytes)
                    });
                }
                if let Some(api) = ui.borrow().api.clone() {
                    let handle = a.handle.clone();
                    post(ui, async move { Ev::LinkKey(rymplayer::link::secret_key(api, &handle).await) });
                }
                ui.borrow_mut().account = Some(a);
            }
            // Signed out meanwhile: the key is dropped.
            Ev::LinkKey(Ok(key)) => {
                let s = ui.borrow();
                if s.account.is_some()
                    && let Ok(mut p) = s.link.lock()
                {
                    p.account = Some(key);
                }
            }
            Ev::LinkKey(Err(e)) => {
                eprintln!("link key: {e}");
            }
            // Signed in, but the account menu didn't answer: the picture's place shows a plain icon.
            Ev::Account(Err(e)) => {
                log(&format!("account: {e}"));
                let a = rymplayer::api::Account { name: tr("Signed in").into(), handle: String::new(), photo: None };
                show_account(ui, Some(&a), None, false);
            }
            Ev::Avatar(url, Ok(bytes)) => {
                let a = ui.borrow().account.clone().filter(|a| a.photo.as_deref() == Some(url.as_str()));
                if let (Some(a), Ok(t)) = (a, gdk::Texture::from_bytes(&glib::Bytes::from(&bytes))) {
                    show_account(ui, Some(&a), Some(&t), false);
                }
            }
            Ev::Avatar(_, Err(e)) => log(&format!("account picture: {e}")),
            Ev::Home(result) => {
                ui.borrow_mut().home_loading = false;
                match result {
                    Ok(fresh) => {
                        if let Some(liked) = fresh.liked {
                            sync_liked(ui, liked);
                        }
                        page_cache::save_home(&fresh.home);
                        let ids: Vec<String> = fresh.home.iter().filter(|t| t.link.is_none()).map(|t| t.video_id.clone()).collect();
                        let mut s = ui.borrow_mut();
                        s.home = fresh.home;
                        s.home_more = fresh.more;
                        drop(s);
                        // The first songs' links are looked up now, so a click starts at once.
                        post(ui, async move {
                            stream::look_ahead(ids).await;
                            Ev::Done
                        });
                    }
                    Err(e) => toast(ui, &format!("{}: {e}", tr("Home"))),
                }
                if ui.borrow().page == Page::Home {
                    render(ui);
                }
            }
            Ev::Paged(id, result) => {
                if id != ui.borrow().page_id {
                    continue;
                }
                let tracks = result.map(|p| {
                    ui.borrow_mut().list_more = p.more;
                    p.tracks
                });
                ui.borrow().tx.send(Ev::Tracks(id, tracks)).ok();
            }
            Ev::More(id, result) => {
                let current = id == ui.borrow().page_id;
                {
                    let mut s = ui.borrow_mut();
                    s.loading_more = false;
                    if let Some(spin) = s.more_spinner.as_ref().and_then(glib::WeakRef::upgrade) {
                        spin.stop();
                        spin.set_visible(false);
                    }
                }
                match result {
                    Ok(part) if current => add_more(ui, part),
                    Ok(_) => {}
                    Err(e) => log(&format!("more: {e}")),
                }
            }
            Ev::Tracks(id, result) => {
                if id != ui.borrow().page_id {
                    continue;
                }
                ui.borrow_mut().tracks_loading = false;
                match result {
                    Ok(tracks) => {
                        if ui.borrow().page == Page::Liked {
                            sync_liked(ui, tracks.clone());
                        }
                        let ids: Vec<String> = tracks.iter().filter(|t| t.link.is_none()).map(|t| t.video_id.clone()).collect();
                        ui.borrow_mut().tracks = tracks;
                        post(ui, async move {
                            stream::look_ahead(ids).await;
                            Ev::Done
                        });
                    }
                    Err(e) => toast(ui, &e.to_string()),
                }
                render(ui);
            }
            Ev::Playlists(Ok(p)) => {
                ui.borrow_mut().playlists = p;
                fill_nav_lists(ui);
                if ui.borrow().page == Page::Library {
                    render(ui);
                }
            }
            Ev::Playlists(Err(e)) => toast(ui, &format!("{}: {e}", tr("Playlists"))),
            Ev::Liked(Ok(t)) => sync_liked(ui, t),
            Ev::Liked(Err(_)) => ui.borrow_mut().likes_reading.again(),
            Ev::Cover(url, pixels) => {
                let texture = pixels.map(|(w, h, data)| -> gdk::Texture {
                    gdk::MemoryTexture::new(w as i32, h as i32, gdk::MemoryFormat::R8g8b8a8, &glib::Bytes::from_owned(data), w as usize * 4)
                        .upcast()
                });
                let mut s = ui.borrow_mut();
                let waiting = s.waiting.remove(&url).unwrap_or_default();
                match texture {
                    Some(t) => {
                        for p in waiting.iter().filter_map(glib::WeakRef::upgrade) {
                            p.set_paintable(Some(&t));
                        }
                        if s.covers.insert(url.clone(), t).is_none() {
                            s.cover_order.push_back(url);
                        }
                        while s.cover_order.len() > 250 {
                            if let Some(old) = s.cover_order.pop_front() {
                                s.covers.remove(&old);
                                // Asked again if a page wants it later.
                                s.requested.remove(&old);
                            }
                        }
                    }
                    // Let a later page ask again.
                    None => {
                        s.requested.remove(&url);
                    }
                }
            }
            Ev::Fetched(id, result) => {
                let mut s = ui.borrow_mut();
                if id != s.request_id {
                    continue;
                }
                s.loading = false;
                let Some(t) = s.q.current.and_then(|i| s.q.songs.get(i).cloned()) else { continue };
                let known = parse_duration(&t.duration).or_else(|| stream::cached_duration(&t.video_id));
                let resume = s.resume_at.take().filter(|(id, at)| *id == t.video_id && *at > 1.0).map(|(_, at)| at);
                // A long talk: where it was stopped, and its own speed (songs keep theirs).
                let long = known.is_some_and(rymplayer::talk_place::is_long);
                let resume = resume.or_else(|| known.and_then(|k| rymplayer::talk_place::place(&t.video_id, k)));
                let speed = if long { s.config.talk_speed } else { s.config.speed };
                let crossfade = std::mem::take(&mut s.crossfade_next);
                let gapless = std::mem::take(&mut s.gapless_next);
                let automix = s.config.automix;
                let secs = if automix { rymplayer::automix::mix_secs(s.config.crossfade) } else { s.config.crossfade as f32 };
                let started = match (result, &mut s.audio) {
                    (Ok(song), Some(a)) if gapless => a.gapless_to(&song, known).map_err(|e| e.to_string()),
                    (Ok(song), Some(a)) if crossfade && automix => a.automix_to(&song, known, secs).map_err(|e| e.to_string()),
                    (Ok(song), Some(a)) if crossfade => a.crossfade_to(&song, known, secs).map_err(|e| e.to_string()),
                    (Ok(song), Some(a)) => a.play(&song, known).map_err(|e| e.to_string()).map(|()| {
                        if let Some(at) = resume {
                            a.seek(at);
                        }
                        a.set_speed(speed);
                    }),
                    (Ok(_), None) => Err("no audio device".into()),
                    (Err(e), _) => Err(e.to_string()),
                };
                let ms = s.play_asked.elapsed().as_millis();
                drop(s);
                match &started {
                    Ok(()) => log(&format!("  playing after {ms} ms")),
                    Err(e) => log(&format!("  can't play after {ms} ms: {e}")),
                }
                match started {
                    Ok(()) => {
                        prefetch_next(ui);
                        // The volume this song had last time (changed while it played).
                        if let Some(v) = rymplayer::song_volume::get(&t.video_id) {
                            let slider = ui.borrow().w.volume.clone();
                            slider.set_value(v as f64);
                        }
                        hub_share(ui);
                        // Last.fm: "now playing", and its listening counts from now.
                        let mut s = ui.borrow_mut();
                        let dur = s.audio.as_ref().and_then(Audio::duration).unwrap_or(0.0);
                        let cfg = s.config.clone();
                        if let Some(send) = s.scrobbler.start(&t, dur, &cfg) {
                            spawn(&s, async move {
                                send.await;
                                Ev::Done
                            });
                        }
                    }
                    Err(e) => {
                        ui.borrow().w.play.set_icon_name("media-playback-start-symbolic");
                        toast(ui, &format!("{} \"{}\": {e}", tr("Can't play"), iso(&t.title)));
                    }
                }
            }
            Ev::InVlc(id, result) => {
                let mut s = ui.borrow_mut();
                if id != s.request_id {
                    continue;
                }
                s.loading = false;
                let Some(t) = s.q.current.and_then(|i| s.q.songs.get(i).cloned()) else { continue };
                let msg = match (result, vlc::find()) {
                    (Ok((url, headers)), Some(exe)) => {
                        vlc::stop(&mut s.vlc);
                        match vlc::play(&exe, &url, &headers, &format!("{} - {}", t.artist, t.title)) {
                            Ok(child) => {
                                s.vlc = Some(child);
                                tr("Playing in VLC").to_string()
                            }
                            Err(e) => format!("VLC: {e}"),
                        }
                    }
                    (Err(e), _) => format!("{}: {e}", tr("Can't play")),
                    (_, None) => tr("VLC isn't installed").into(),
                };
                drop(s);
                toast(ui, &msg);
            }
            Ev::LyricsBg(vid, bg) => {
                if now_playing(ui).is_some_and(|t| t.video_id == vid) {
                    let s = ui.borrow();
                    s.w.lyrics_provider.load_from_string(&lyrics_css(bg, s.w.ytm));
                }
            }
            Ev::Suggestions(asked, Ok(list)) => {
                if ui.borrow().suggest_for.as_deref() == Some(asked.as_str()) {
                    show_suggestions(ui, list);
                }
            }
            Ev::Suggestions(..) => {}
            Ev::Romaji(vid, source, lines) => {
                let current = ui.borrow().lyrics.clone().filter(|l| l.source == source && now_playing(ui).is_some_and(|t| t.video_id == vid));
                if let Some(l) = current.filter(|_| lines.iter().any(|x| !x.is_empty())) {
                    ui.borrow_mut().romaji = (format!("{vid}|{source}"), lines);
                    let line = ui.borrow().lyric_line;
                    show_lyrics(ui, Some(l));
                    ui.borrow_mut().lyric_line = line.map(|_| usize::MAX);
                }
            }
            Ev::Segments(vid, parts) => ui.borrow_mut().non_music.got(&vid, parts),
            Ev::Translated(vid, source, tr) => {
                let current = ui.borrow().lyrics.clone().filter(|l| l.source == source && now_playing(ui).is_some_and(|t| t.video_id == vid));
                if let Some(mut l) = current.filter(|_| !tr.is_empty()) {
                    l.translation = tr;
                    rymplayer::lyrics::remember(&vid, &l);
                    let line = ui.borrow().lyric_line;
                    show_lyrics(ui, Some(l));
                    // The sung line is marked again on the next tick.
                    ui.borrow_mut().lyric_line = line.map(|_| usize::MAX);
                }
            }
            Ev::Installed(Ok(exe)) => {
                // The new version opens where this one leaves off.
                save_session(ui);
                rymplayer::stats::flush();
                if std::process::Command::new(&exe).spawn().is_ok() {
                    // Closing runs the close handler, which uses the app's state: not held here.
                    let window = ui.borrow().w.window.clone();
                    window.close();
                    // It goes for good (closing may only hide it to the tray), so the old
                    // version doesn't stay open beside the new one.
                    std::thread::spawn(|| {
                        std::thread::sleep(Duration::from_secs(3));
                        std::process::exit(0);
                    });
                } else {
                    toast(ui, tr("Updated: open RyM again to use the new version"));
                }
            }
            Ev::Installed(Err(e)) => toast(ui, &format!("{}: {e}", tr("Couldn't update"))),
            Ev::Peer(note, ip) => heard_peer(ui, note, ip),
            Ev::MediaKey(key) => media_key(ui, key),
            Ev::Saved(msg, lists) => {
                toast(ui, &msg);
                if let Ok(p) = lists {
                    ui.borrow_mut().playlists = p;
                    fill_nav_lists(ui);
                }
            }
            Ev::TookOver(device, Ok(state)) => {
                let current = state.current;
                let songs: Vec<Track> = state.songs.into_iter().map(Track::from).collect();
                {
                    let mut s = ui.borrow_mut();
                    let vid = songs.get(current).map(|t| t.video_id.clone()).unwrap_or_default();
                    s.q = rymplayer::queue::Queue { songs, current: Some(current), added: 0 };
                    // The song goes on from the phone's second.
                    s.resume_at = Some((vid, state.position));
                    s.side_closed = false;
                }
                play_at(ui, current);
                toast(ui, &format!("{} {device}", tr("Playing here, moved from")));
            }
            Ev::TookOver(_, Err(e)) => toast(ui, &format!("{}: {e}", tr("Couldn't move the music from the phone"))),
            Ev::LyricsSources(vid, list) => {
                let wanted = {
                    let mut s = ui.borrow_mut();
                    if s.sources_for.as_deref() == Some(vid.as_str()) {
                        s.sources_for = None;
                    }
                    s.alt_lyrics = Some((vid.clone(), list));
                    s.wanted_source.take()
                };
                match wanted {
                    Some(p) if now_playing(ui).is_some_and(|t| t.video_id == vid) => pick_source(ui, p),
                    _ => fill_pills(ui),
                }
            }
            Ev::Lyrics(vid, found) => {
                log(&format!("  lyrics for {vid}: {}", found.as_ref().map_or("none".to_string(), |l| format!("{} synced lines, from {}", l.synced.len(), l.source))));
                if now_playing(ui).is_some_and(|t| t.video_id == vid) {
                    show_lyrics(ui, found);
                    prefetch_sources(ui);
                }
            }
            Ev::Rated(vid, like, Err(e)) => {
                // Take back the heart that was shown right away.
                ui.borrow_mut().liked.set(&vid, !like);
                refresh_hearts(ui);
                toast(ui, &format!("{}: {e}", tr("Like failed")));
            }
            Ev::Rated(..) => {}
            Ev::NewDirection(Ok((seed, radio))) => {
                let fresh = {
                    let s = ui.borrow();
                    rymplayer::player_core::fresh_up_next(&s.q, &s.played, &s.liked_tracks, radio, &seed, true)
                };
                if !fresh.is_empty() {
                    {
                        let mut s = ui.borrow_mut();
                        s.q.drop_coming();
                        s.q.songs.extend(fresh);
                    }
                    prefetch_next(ui);
                    render_queue(ui);
                    toast(ui, &format!("{} {}", tr("New direction:"), seed.artist));
                }
            }
            Ev::NewDirection(Err(_)) => {}
            Ev::Radio(result) => {
                ui.borrow_mut().radio_pending = false;
                if let Ok(tracks) = result {
                    // RyM AI: the radio's artists RaM points doesn't know get their kind; Up next
                    // is put in order once the song played a while.
                    let for_kinds = tracks.clone();
                    post(ui, async move {
                        rymplayer::ai::learn_kinds(for_kinds).await;
                        Ev::Done
                    });
                    if rymplayer::ai::wants("up-next") && rymplayer::ai::settings().is_some() {
                        ui.borrow_mut().ai_order_due = true;
                    }
                    let mut s = ui.borrow_mut();
                    let fresh: Vec<Track> = match s.q.now().cloned() {
                        Some(seed) => rymplayer::player_core::fresh_up_next(&s.q, &s.played, &s.liked_tracks, tracks, &seed, false),
                        None => tracks,
                    };
                    let at_end = s.q.current.is_some_and(|i| i + 1 >= s.q.songs.len()) && !s.loading && s.audio.as_ref().is_some_and(|a| !a.is_loaded());
                    let next = s.q.songs.len();
                    s.q.songs.extend(fresh);
                    drop(s);
                    if at_end && next < ui.borrow().q.songs.len() {
                        play_at(ui, next);
                    } else {
                        prefetch_next(ui);
                        render_queue(ui);
                    }
                }
            }
            Ev::Downloaded(Ok(p)) => toast(ui, &format!("{} {}", tr("Saved to"), p.display())),
            Ev::Downloaded(Err(e)) => toast(ui, &format!("{}: {e}", tr("Download failed"))),
            Ev::ArtistFound(name, Ok(Some(id))) => {
                if let Some(api) = api_of(ui) {
                    open_songs(ui, name, api.artist_page(id));
                }
            }
            Ev::ArtistFound(..) => toast(ui, tr("Artist not found")),
            Ev::Update(result, asked) => match result {
                Ok(Some(r)) => show_update(ui, &r),
                Ok(None) if asked => toast(ui, tr("You have the latest version")),
                Err(e) if asked => toast(ui, &format!("{}: {e}", tr("Couldn't check for updates"))),
                _ => {}
            },
            Ev::Store(result) => {
                match result {
                    Ok(list) => {
                        let news: Vec<String> = {
                            let s = ui.borrow();
                            rymplayer::plugins::updates(&s.config.plugins, &list).iter().map(|p| p.name().to_string()).collect()
                        };
                        if !news.is_empty() {
                            toast(ui, &format!("{}: {}", tr("Plugin updates"), news.join(", ")));
                        }
                        ui.borrow_mut().store = Some(list);
                    }
                    Err(e) => toast(ui, &e.to_string()),
                }
                if ui.borrow().page == Page::Plugins {
                    render(ui);
                }
            }
            Ev::VideoLinks(t, result) => {
                let msg = match (result, vlc::find()) {
                    (Ok((video, audio)), Some(exe)) => {
                        // The song pauses while the video plays.
                        if let Some(a) = &ui.borrow().audio
                            && a.is_playing()
                        {
                            a.toggle();
                        }
                        match rymplayer::video::watch_in_vlc(&exe, &video, audio.as_deref(), &format!("{} - {}", t.artist, t.title)) {
                            Ok(child) => {
                                ui.borrow_mut().vlc = Some(child);
                                None
                            }
                            Err(e) => Some(format!("{}: {e}", tr("Can't open the video"))),
                        }
                    }
                    (_, None) => {
                        let _ = rymplayer::updates::open_link(&rymplayer::video::watch_url(&t.video_id));
                        Some(tr("VLC isn't installed: opening YouTube in the browser").to_string())
                    }
                    (Err(e), _) => Some(format!("{}: {e}", tr("Can't open the video"))),
                };
                if let Some(m) = msg {
                    toast(ui, &m);
                }
            }
            Ev::Batch(b) => {
                ui.borrow_mut().batch = Some(b);
                update_batch(ui);
            }
            Ev::Done => {}
            Ev::LinkPause => {
                // No taking it back from the phone for a while (until something is played here).
                ui.borrow_mut().peers.phone_took();
                if ui.borrow().audio.as_ref().is_some_and(Audio::is_playing) {
                    toggle_playback(ui);
                    toast(ui, tr("Your phone took the music"));
                }
            }
            Ev::Remote(what, value) => match what.strip_prefix("like:") {
                // A like made on the phone (it told the account): the heart here follows.
                Some(vid) => {
                    {
                        let mut s = ui.borrow_mut();
                        s.liked.set(vid, value > 0.5);
                        if value <= 0.5 {
                            s.liked_tracks.retain(|x| x.video_id != vid);
                        }
                    }
                    refresh_hearts(ui);
                }
                None if ui.borrow().config.remote_control => {
                    let playing = ui.borrow().audio.as_ref().is_some_and(Audio::is_playing);
                    match what.as_str() {
                        "toggle" => toggle_playback(ui),
                        "play" if !playing => toggle_playback(ui),
                        "pause" if playing => toggle_playback(ui),
                        "next" => skip(ui),
                        "prev" => previous(ui),
                        "seek" => {
                            if let Some(a) = &ui.borrow().audio {
                                a.seek(value.max(0.0));
                            }
                        }
                        "volume" => {
                            let slider = ui.borrow().w.volume.clone();
                            slider.set_value(value.clamp(0.0, 1.0) as f64);
                        }
                        _ => {}
                    }
                }
                None => {}
            },
            Ev::AiOrder(seed, Ok(order)) => {
                let moved = {
                    let mut s = ui.borrow_mut();
                    let still = s.q.now().is_some_and(|t| t.video_id == seed);
                    let current = s.q.current;
                    s.ai_ordered.extend(order.iter().cloned());
                    if s.ai_ordered.len() > 500 {
                        s.ai_ordered.clear();
                    }
                    still && rymplayer::queue::reorder_coming(&mut s.q.songs, current, &order)
                };
                if moved {
                    render_queue(ui);
                }
            }
            Ev::AiOrder(_, Err(e)) => log(&format!("AI order: {e}")),
            Ev::LastFmToken(Ok((token, page))) => {
                ui.borrow_mut().lastfm_token = Some(token);
                let _ = rymplayer::updates::open_link(&page);
            }
            Ev::LastFmSession(Ok((session, user))) => {
                {
                    let mut s = ui.borrow_mut();
                    s.lastfm_token = None;
                    s.config.lastfm_session = session;
                    s.config.lastfm_user = user.clone();
                    s.config.save();
                }
                toast(ui, &format!("Last.fm: {user}"));
                SETTING_TEXT.with(|t| {
                    if let Some(l) = t.borrow().iter().find(|(k, _)| *k == "lastfm").and_then(|(_, w)| w.upgrade()) {
                        l.set_text(&format!("{} {user}", tr("Connected as")));
                    }
                });
            }
            Ev::LastFmToken(Err(e)) | Ev::LastFmSession(Err(e)) => toast(ui, &e.to_string()),
            Ev::HubLinked(Ok(key)) => {
                {
                    let mut s = ui.borrow_mut();
                    s.config.hub_key = key;
                    s.config.save();
                }
                toast(ui, tr("Linked to RyM huB"));
            }
            Ev::HubLinked(Err(e)) => toast(ui, &format!("{} ({e})", tr("That code didn't work (codes last 15 minutes)"))),
            Ev::Blended(Ok(theirs)) => {
                let mixed = rymplayer::link::blend(rymplayer::ram_points::top_tracks(25), theirs);
                if mixed.is_empty() {
                    toast(ui, tr("No top songs yet on either device"));
                } else {
                    toast(ui, &format!("{}: {}", tr("Mix Tastes"), mixed.len()));
                    play_list(ui, &mixed, 0);
                }
            }
            Ev::Blended(Err(e)) => toast(ui, &format!("{}: {e}", tr("Mix Tastes"))),
            Ev::FocusSongs(found) => {
                let songs: Vec<Track> = found.unwrap_or_default().into_iter().filter(|t| t.link.is_none() && !t.video_id.is_empty()).collect();
                if ui.borrow().focus.on() && !songs.is_empty() {
                    play_list(ui, &songs, 0);
                }
            }
            Ev::SettingText(key, text) => SETTING_TEXT.with(|t| {
                if let Some(l) = t.borrow().iter().find(|(k, _)| *k == key).and_then(|(_, w)| w.upgrade()) {
                    l.set_text(&text);
                }
            }),
            Ev::Parsers(text) => {
                toast(ui, &format!("{}: {text}", tr("Parsers")));
                PARSERS_LABEL.with(|l| {
                    if let Some(label) = l.borrow().as_ref().and_then(|w| w.upgrade()) {
                        label.set_text(&format!("{} · {text}", tr("Up to date")));
                    }
                });
            }
        }
    }
    let due = {
        let s = ui.borrow();
        s.api.as_ref().is_some_and(Api::logged_in) && s.likes_synced.elapsed() > SYNC_EVERY
    };
    if due {
        // Likes made on the phone show here too.
        sync_likes(ui);
    }
    tick(ui);
    media_sync(ui);
    mini_sync(ui);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every theme's style, and the cover colors over it, is CSS GTK takes without an error.
    #[test]
    fn styles_parse() {
        if gtk::init().is_err() {
            eprintln!("no display: skipped");
            return;
        }
        let errors = Rc::new(std::cell::Cell::new(0));
        for theme in 0..THEMES.len() {
            for style in [css(theme), lyrics_css((180, 60, 90), ytm_layout(theme)), lyrics_css(rymplayer::colors::PLAIN, ytm_layout(theme))] {
                let provider = CssProvider::new();
                let e = errors.clone();
                provider.connect_parsing_error(move |_, section, err| {
                    eprintln!("theme {theme}: {section}: {err}");
                    e.set(e.get() + 1);
                });
                provider.load_from_string(&style);
            }
        }
        assert_eq!(errors.get(), 0);
    }
}
