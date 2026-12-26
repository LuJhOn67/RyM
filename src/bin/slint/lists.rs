//! Lists.

use super::*;

pub(super) fn new_list(st: &Shared, title: String, paged: bool) -> u64 {
    let id = {
        let mut s = st.borrow_mut();
        s.list_id += 1;
        s.list.clear();
        s.list_more = None;
        s.m.list.set_vec(Vec::new());
        s.list_first = 0;
        list_window(&s);
        s.list_id
    };
    with_app(st, |a| {
        a.set_list_title(title.into());
        a.set_list_loading(true);
        a.set_list_more(paged);
        a.set_page(5);
    });
    id
}

pub(super) fn open_list(st: &Shared, title: String, load: impl Future<Output = anyhow::Result<Vec<Track>>> + Send + 'static) {
    let id = new_list(st, title, false);
    post(async move { Ev::List(id, load.await) });
}

pub(super) fn open_paged(st: &Shared, title: String, load: impl Future<Output = anyhow::Result<Paged>> + Send + 'static) {
    let id = new_list(st, title, true);
    post(async move { Ev::ListPaged(id, load.await) });
}

/// A song or a home item by its key in the window ("q:3", "h:12", "l:0"...).
pub(super) fn track_of(st: &Shared, key: &str) -> Option<Track> {
    let s = st.borrow();
    // The playing song (its cover's right-click menu).
    if key == "now" {
        return s.q.now().cloned();
    }
    let (kind, rest) = key.split_once(':')?;
    let i: usize = rest.parse().ok()?;
    match kind {
        "q" => s.q.songs.get(i).cloned(),
        "h" => s.home.get(i).cloned(),
        "l" => s.list.get(i).cloned(),
        "r" => s.results.get(i).cloned(),
        "s" => s.similar.get(i).cloned(),
        "a" => s.same.get(i).cloned(),
        "j" => s.jump.get(i).cloned(),
        _ => None,
    }
}

/// Looks up the links of songs likely to be pressed next, so pressing one doesn't wait for YouTube.
pub(super) fn look_ahead<'a>(st: &Shared, songs: impl IntoIterator<Item = &'a Track>) {
    let ids: Vec<String> = songs.into_iter().filter(|t| t.link.is_none()).take(4).map(|t| t.video_id.clone()).collect();
    // A resting pointer asks again and again: the same songs are asked for once.
    if ids.is_empty() || st.borrow().looked_ahead == ids {
        return;
    }
    st.borrow_mut().looked_ahead.clone_from(&ids);
    post(async move {
        stream::look_ahead(ids).await;
        Ev::Done
    });
}

pub(super) fn play_key(st: &Shared, key: &str) {
    st.borrow_mut().peers.played_here();
    st.borrow_mut().user_pick = true;
    let Some((kind, rest)) = key.split_once(':') else { return };
    let Ok(i) = rest.parse::<usize>() else { return };
    match kind {
        "q" => play_at(st, i),
        "l" => {
            let songs: Vec<Track> = st.borrow().list.clone();
            let at = songs.iter().take(i).filter(|t| t.link.is_none()).count();
            let songs: Vec<Track> = songs.into_iter().filter(|t| t.link.is_none()).collect();
            play_list(st, songs, at);
        }
        // A search result, a similar song or one of the artist's: it plays, then songs like it.
        // A playlist (from the search): it opens, like a Home card.
        _ => {
            if let Some(t) = track_of(st, key) {
                if t.link.is_some() {
                    open_link(st, &t);
                } else {
                    play_with_radio(st, t);
                }
            }
        }
    }
}

pub(super) fn open_card(st: &Shared, key: &str) {
    st.borrow_mut().peers.played_here();
    if key == "p:local" {
        open_local(st);
        return;
    }
    if let Some(kind) = key.strip_prefix("p:smart:").and_then(rymplayer::ram_points::Smart::from_key) {
        let songs = rymplayer::ram_points::smart_list(kind, &rymplayer::recent::tracks(), 100);
        if songs.is_empty() {
            toast(st, tr("Nothing here yet: play more and it fills itself"));
            return;
        }
        open_list(st, tr_any(kind.name()), async move { Ok(songs) });
        return;
    }
    if let Some(rest) = key.strip_prefix("p:") {
        let Some(api) = st.borrow().api.clone() else { return };
        match rest {
            "liked" => {
                let (liked, limit) = { let s = st.borrow(); (s.liked_tracks.clone(), s.config.liked_limit) };
                open_list(st, tr("Liked songs").into(), async move { if liked.is_empty() { api.playlist_all(LIKED_ID.into(), limit).await } else { Ok(liked) } });
            }
            "history" => open_list(st, tr("History").into(), api.history()),
            _ => {
                let p = rest.parse::<usize>().ok().and_then(|i| st.borrow().playlists.get(i).cloned());
                if let Some(p) = p {
                    open_paged(st, p.title.clone(), api.playlist_paged(p.id));
                }
            }
        }
        return;
    }
    let Some(t) = track_of(st, key) else { return };
    // A song from Home (its shelves or the "Jump back in" pills) counts as Home's suggestion.
    if key.starts_with("h:") || key.starts_with("j:") {
        rymplayer::outcomes::suggested([t.video_id.as_str()], rymplayer::outcomes::HOME);
    }
    if t.link.is_some() {
        open_link(st, &t);
    } else {
        st.borrow_mut().user_pick = true;
        feed::opened(&t);
        play_with_radio(st, t);
    }
}

/// The songs on this computer, read off the UI thread.
pub(super) fn open_local(st: &Shared) {
    let folders = rymplayer::local::folders(&st.borrow().config.local_folders);
    open_list(st, tr("On this device").into(), async move {
        let songs = tokio::task::spawn_blocking(move || rymplayer::local::scan(&folders)).await?;
        if songs.is_empty() {
            anyhow::bail!("{}", tr("No songs found in your Music folder"));
        }
        Ok(songs)
    });
}

/// A home playlist, album or mix opens as a list.
pub(super) fn open_link(st: &Shared, t: &Track) {
    let Some(api) = st.borrow().api.clone() else { return };
    feed::opened(t);
    match t.link.clone() {
        Some(Link::Playlist(id)) => open_paged(st, t.title.clone(), api.playlist_paged(id)),
        Some(Link::Album(id)) => open_list(st, t.title.clone(), api.album_tracks(id)),
        Some(Link::Mix(id)) => open_list(st, t.title.clone(), api.mix_tracks(id)),
        None => {}
    }
}

/// "Play in RyM": a link from outside (the command line, a `rym://` link, another copy of RyM).
/// A song plays now, as one picked by hand (RaM points: a song below zero comes back to zero),
/// with its radio after it; a playlist, an album, a mix or an artist opens.
pub(super) fn open_incoming(st: &Shared, link: String) {
    use rymplayer::links::Target;
    use rymplayer::plugins;
    let Some(target) = rymplayer::links::parse(&link) else {
        toast(st, tr("Not a YouTube Music link"));
        return;
    };
    let Some(api) = st.borrow().api.clone() else {
        st.borrow_mut().pending_link = Some(link);
        return;
    };
    let has = |p: &str| st.borrow().config.plugins.contains_key(p);
    match target {
        Target::Song(id) => {
            toast(st, &format!("{}…", tr("Loading")));
            post(async move { Ev::Handed(Ok(core::song_with_radio(api, id).await)) });
        }
        Target::Playlist(id) => open_paged(st, tr("Playlist").into(), api.playlist_paged(id)),
        Target::Album(id) => open_list(st, tr("Album").into(), api.album_tracks(id)),
        Target::Mix(id) => open_list(st, tr("Mix").into(), api.mix_tracks(id)),
        Target::Artist(id) => open_list(st, tr("Artist").into(), api.artist_page(id)),
        t @ Target::Spotify { one_song: true, .. } if has(plugins::SPOTIFY) => {
            toast(st, tr("Finding the Spotify songs on YouTube Music..."));
            post(async move { Ev::Handed(core::found_song(api, t).await) });
        }
        t @ Target::SoundCloud { one_song: true, .. } if has(plugins::SOUNDCLOUD) => post(async move { Ev::Handed(core::found_song(api, t).await) }),
        // A Spotify or SoundCloud list (or its plugin isn't there: the search says so).
        Target::Spotify { link, .. } | Target::SoundCloud { link, .. } => search(st, link),
    }
}

pub(super) fn go_artist(st: &Shared, t: &Track) {
    let Some(api) = st.borrow().api.clone() else { return };
    let name = t.artist.split([',', '&']).next().unwrap_or_default().trim().to_string();
    match t.artist_id.clone() {
        Some(id) => open_list(st, name, api.artist_page(id)),
        None => post(async move {
            let r = api.artist_id_for(name.clone()).await;
            Ev::ArtistFound(name, r)
        }),
    }
}

pub(super) fn song_menu(st: &Shared, action: &str, key: &str) {
    log(&format!("menu {action} {key}"));
    if action == "similar-all" {
        let songs = st.borrow().similar.clone();
        open_list(st, tr("Similar songs").into(), async move { Ok(songs) });
        return;
    }
    if action == "save-queue" {
        ask_text(st, "save-queue", tr("Save Up next as a playlist"), tr("The playlist's name"));
        return;
    }
    if action == "download-all" {
        let songs: Vec<Track> = st.borrow().list.iter().filter(|t| t.link.is_none()).cloned().collect();
        if songs.is_empty() {
            return;
        }
        toast(st, &format!("{} {}…", tr("Downloading"), count(songs.len(), "songs")));
        post(async move {
            let done = stream::download_many(songs, |b| send(Ev::Batch(b))).await;
            Ev::Batch(done)
        });
        return;
    }
    let Some(t) = track_of(st, key) else {
        log(&format!("menu: no song for {key}"));
        return;
    };
    // A playlist, album or mix has no song of its own: only queueing its songs makes sense.
    if t.link.is_some() && !matches!(action, "next" | "add") {
        toast(st, tr("Open it to pick its songs"));
        return;
    }
    if let Some(name) = action.strip_prefix("kind:")
        && let Some(kind) = rymplayer::ram_points::Kind::from_name(name)
    {
        rymplayer::ram_points::correct(&t, kind);
        let artist = t.artist.split([',', '&']).next().unwrap_or_default().trim().to_string();
        toast(st, &format!("{}: {}", iso(&artist), tr_any(name)));
        return;
    }
    match action {
        "radio" => play_with_radio(st, t),
        "album" => {
            let api = st.borrow().api.clone();
            match (api, t.album_id.clone()) {
                (Some(api), Some(id)) => open_list(st, t.album.clone(), api.album_tracks(id)),
                _ => toast(st, tr("No album for this song")),
            }
        }
        "video" => {
            toast(st, tr("Opening the video..."));
            post(async move {
                let links = rymplayer::video::links(&t.video_id).await;
                Ev::VideoLinks(t, links)
            });
        }
        // A video, at the height picked (only that one file).
        "video-dl" | "video-dl-1080" | "video-dl-720" => {
            let url = rymplayer::video::watch_url(&t.video_id);
            let height = if action == "video-dl-720" { 720 } else { 1080 };
            toast(st, &format!("{} {} ({height}p)", tr("Downloading"), t.title));
            post(async move { Ev::Downloaded(rymplayer::video::download_at(&url, Some(height)).await) });
        }
        a if a.starts_with("save:") => {
            let (api, list) = {
                let s = st.borrow();
                (s.api.clone(), a[5..].parse::<usize>().ok().and_then(|i| s.playlists.get(i).cloned()))
            };
            if let (Some(api), Some(p)) = (api, list) {
                let (vid, title) = (t.video_id.clone(), p.title.clone());
                rymplayer::ram_points::loved(t.clone(), rymplayer::ram_points::Love::AddToPlaylist);
                post(async move { Ev::AddedTo(title, api.add_to_playlist(p.id, vid).await) });
            }
        }
        "more" => {
            rymplayer::ram_points::recommend_more(&t);
            toast(st, &format!("{}: {}", tr("More like this"), t.artist));
        }
        "why" => toast(st, &rymplayer::ram_points::why_text(&t)),
        "less" => {
            rymplayer::ram_points::dont_recommend(&t);
            // Out of Up next too, if it's waiting there.
            if let Some(i) = key.strip_prefix("q:").and_then(|i| i.parse::<usize>().ok()) {
                take_from_queue(st, i, "Won't be suggested");
            } else {
                toast(st, &format!("{}: {}", tr("Won't be suggested"), t.title));
            }
        }
        "next" | "add" if t.link.is_some() => link_songs(st, &t, if action == "next" { 1 } else { 2 }),
        "next" => {
            st.borrow_mut().q.play_next(t.clone());
            render_queue(st);
            toast(st, &format!("{}: {}", tr("Plays next"), t.title));
        }
        "add" => {
            st.borrow_mut().q.add(t.clone());
            render_queue(st);
            toast(st, &format!("{}: {}", tr("Added to queue"), t.title));
        }
        "like" => toggle_like(st, &t),
        "artist" => go_artist(st, &t),
        // The song, fast (the file playback uses) or at its best: only the one picked.
        "download" | "download-fast" | "download-best" => {
            rymplayer::ram_points::loved(t.clone(), rymplayer::ram_points::Love::Download);
            let best = match action {
                "download-best" => true,
                "download-fast" => false,
                _ => st.borrow().config.download_best,
            };
            toast(st, &format!("{} \"{}\"…", tr("Downloading"), t.title));
            log(&format!("download {} ({}) best={best}", t.title, t.video_id));
            post(async move { Ev::Downloaded(stream::save_to_music_as(&t.video_id, &t.artist, &t.title, best).await) });
        }
        "share" => copy_link(st, &t),
        "remove" => {
            if let Some(i) = key.strip_prefix("q:").and_then(|i| i.parse::<usize>().ok()) {
                take_from_queue(st, i, "Removed from the queue");
            }
        }
        _ => {}
    }
}

/// A question with a text box; the answer goes to `prompt_done`.
pub(super) fn ask_text(st: &Shared, what: &str, title: &str, hint: &str) {
    st.borrow_mut().prompt_for = what.to_string();
    with_app(st, |a| {
        a.set_prompt_title(title.into());
        a.set_prompt_hint(hint.into());
        a.set_prompt_text(SharedString::new());
        a.set_prompt_open(true);
    });
}

pub(super) fn prompt_done(st: &Shared, ok: bool) {
    let text = st.borrow().ui.upgrade().map(|ui| ui.global::<App>().get_prompt_text().trim().to_string()).unwrap_or_default();
    with_app(st, |a| a.set_prompt_open(false));
    // The crash report: OK opens the filled-in issue; either way it isn't offered again.
    if st.borrow().prompt_for == "crash" {
        st.borrow_mut().prompt_for.clear();
        rymplayer::crash::dismiss();
        if ok && !text.is_empty() {
            // Copied too: without a GitHub account it can be pasted anywhere (WhatsApp, Telegram...).
            if let Ok(mut c) = arboard::Clipboard::new() {
                let _ = c.set_text(text.clone());
            }
            let _ = rymplayer::updates::open_link(&rymplayer::crash::issue_url(&text));
        }
        return;
    }
    if !ok || text.is_empty() {
        return;
    }
    let what = std::mem::take(&mut st.borrow_mut().prompt_for);
    match what.as_str() {
        // Up next as a new playlist: the playing song and every one after it.
        "save-queue" => {
            let (api, songs) = {
                let s = st.borrow();
                let from = s.q.current.unwrap_or(0);
                (s.api.clone().filter(Api::logged_in), s.q.songs.iter().skip(from).filter(|t| rymplayer::is_youtube(&t.video_id)).map(|t| t.video_id.clone()).collect::<Vec<_>>())
            };
            let Some(api) = api else { return };
            toast(st, tr("Saving…"));
            post(async move {
                let r = async {
                    let p = api.clone().create_playlist(text.clone()).await?;
                    let n = songs.len();
                    for vid in songs {
                        let _ = api.clone().add_to_playlist(p.id.clone(), vid).await;
                    }
                    Ok::<_, anyhow::Error>(format!("{}: {}", iso(&text), count(n, "songs")))
                }
                .await;
                Ev::SavedQueue(r)
            });
        }
        "theme" => import_colors(st, &text),
        // Video plugin: download from a link (YouTube or any site yt-dlp knows).
        "link" | "link-audio" => {
            let video = what == "link";
            toast(st, &format!("{} {text}", tr("Downloading")));
            post(async move { Ev::Downloaded(rymplayer::video::download(&text, video).await) });
        }
        _ => {}
    }
}

/// Likes, and Recently played from the account's history (the phone's plays come in there).
pub(super) fn sync_with_account(st: &Shared) {
    let api = st.borrow().api.clone().filter(Api::logged_in);
    if let Some(api) = api {
        let read = {
            let mut s = st.borrow_mut();
            let before = s.liked_tracks.clone();
            let limit = s.config.liked_limit;
            s.likes_reading.read(api.clone(), before, limit)
        };
        post(async move { Ev::Liked(read.await) });
        post(async move { Ev::History(api.history().await) });
    }
}

/// Windows: the title bar dark or light as Windows is set (apps' mode), on every RyM window.
pub(super) fn title_bar(st: &Shared) {
    #[cfg(windows)]
    {
        #[link(name = "advapi32")]
        unsafe extern "system" {
            fn RegGetValueW(key: isize, sub: *const u16, value: *const u16, flags: u32, kind: *mut u32, data: *mut u8, len: *mut u32) -> i32;
        }
        #[link(name = "dwmapi")]
        unsafe extern "system" {
            fn DwmSetWindowAttribute(hwnd: isize, attr: u32, value: *const i32, size: u32) -> i32;
        }
        #[link(name = "user32")]
        unsafe extern "system" {
            fn EnumWindows(each: unsafe extern "system" fn(isize, isize) -> i32, lparam: isize) -> i32;
            fn GetWindowThreadProcessId(hwnd: isize, pid: *mut u32) -> u32;
        }
        let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
        let (sub, name) = (wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"), wide("AppsUseLightTheme"));
        let mut value: u32 = 1;
        let mut len: u32 = 4;
        // HKEY_CURRENT_USER, REG_DWORD only.
        // SAFETY: the buffers outlive the call and `len` is their size.
        let found = unsafe { RegGetValueW(0x8000_0001u32 as i32 as isize, sub.as_ptr(), name.as_ptr(), 0x10, std::ptr::null_mut(), &mut value as *mut u32 as *mut u8, &mut len) } == 0;
        let dark = found && value == 0;
        if st.borrow().title_dark == Some(dark) {
            return;
        }
        st.borrow_mut().title_dark = Some(dark);
        unsafe extern "system" fn each(hwnd: isize, dark: isize) -> i32 {
            let mut pid = 0u32;
            // SAFETY: plain Win32 calls on a handle Windows just gave.
            unsafe {
                GetWindowThreadProcessId(hwnd, &mut pid);
                if pid == std::process::id() {
                    let on: i32 = dark as i32;
                    // DWMWA_USE_IMMERSIVE_DARK_MODE
                    DwmSetWindowAttribute(hwnd, 20, &on, 4);
                }
            }
            1
        }
        // SAFETY: the callback only touches the handles it's given.
        unsafe { EnumWindows(each, dark as isize) };
    }
    #[cfg(not(windows))]
    let _ = st;
}

pub(super) fn toggle_like(st: &Shared, t: &Track) {
    if !rymplayer::is_youtube(&t.video_id) {
        toast(st, tr("Likes are for YouTube Music songs"));
        return;
    }
    let Some(api) = st.borrow().api.clone().filter(Api::logged_in) else {
        toast(st, tr("Sign in to like songs"));
        return;
    };
    let vid = t.video_id.clone();
    let like = {
        let mut s = st.borrow_mut();
        let like = !s.liked.contains(&vid);
        s.liked.set(&vid, like);
        if like {
            if !s.liked_tracks.iter().any(|x| x.video_id == vid) {
                s.liked_tracks.insert(0, t.clone());
            }
        } else {
            s.liked_tracks.retain(|x| x.video_id != vid);
        }
        // Kept at once: a like made just before closing isn't lost.
        rymplayer::likes::save(&s.liked_tracks, &s.liked);
        like
    };
    refresh_hearts(st);
    // RaM points: a like counts toward the suggestions (an unlike takes it back).
    rymplayer::ram_points::loved(t.clone(), if like { rymplayer::ram_points::Love::Like } else { rymplayer::ram_points::Love::Unlike });
    // The phone of the same account (heard lately): its heart follows at once.
    let phone = st.borrow().last_phone.clone();
    if let Some((ip, port, key)) = phone {
        let v = vid.clone();
        post(async move {
            let _ = rymplayer::link::send_like(ip, port, &key, &v, like).await;
            Ev::Done
        });
    }
    post(async move { Ev::Rated(vid.clone(), like, api.rate(vid, like).await) });
}

/// A like made on the phone (it told the account): the heart here follows at once, and the liked
/// songs are read again a moment later (with the song in them).
pub(super) fn liked_elsewhere(st: &Shared, vid: &str, on: bool) {
    {
        let mut s = st.borrow_mut();
        s.liked.set(vid, on);
        if !on {
            s.liked_tracks.retain(|x| x.video_id != vid);
        }
    }
    refresh_hearts(st);
    let st2 = st.clone();
    slint::Timer::single_shot(Duration::from_secs(5), move || sync_with_account(&st2));
}
