//! Answers.

use super::*;

pub(super) fn handle(st: &Shared, ev: Ev) {
    match ev {
        Ev::Auth(new_login, Ok(api)) => {
            let user = api.logged_in();
            st.borrow_mut().api = Some(api.clone());
            with_app(st, |a| a.set_signed_in(user));
            if user {
                // The likes now, not at the first 2-minute tick (the hearts were empty till then).
                sync_with_account(st);
                let a2 = api.clone();
                post(async move { Ev::Account(a2.account().await) });
                let a3 = api.clone();
                post(async move { Ev::Playlists(a3.library_playlists().await) });
            }
            if new_login {
                toast(st, tr("Signed in"));
            }
            refresh_home(st);
            let waiting = st.borrow_mut().pending_link.take();
            if let Some(link) = waiting {
                open_incoming(st, link);
            }
            let now = st.borrow().q.now().cloned();
            if let Some(t) = now {
                similar_and_artist(st, &t);
            }
        }
        Ev::Auth(new_login, Err(e)) => {
            if new_login {
                toast(st, &format!("{}: {e}", tr("Sign-in failed")));
            } else if st.borrow().api.is_none() {
                if rymplayer::secret::has_cookie() {
                    toast(st, tr("Your saved sign-in ended: continuing as a guest"));
                    rymplayer::secret::forget_cookie();
                    post(async { Ev::Auth(false, Api::guest().await) });
                } else {
                    with_app(st, |a| a.set_home_loading(false));
                    toast(st, &format!("{}: {e}", tr("Can't reach YouTube Music")));
                }
            }
        }
        Ev::Account(Ok(a)) => {
            with_app(st, |app| {
                app.set_account_name(a.name.clone().into());
                app.set_account_handle(a.handle.clone().into());
            });
            if let Some(url) = a.photo.clone() {
                post(async move { Ev::Avatar(fetch(&url).await) });
            }
            {
                let mut s = st.borrow_mut();
                if let Some(api) = s.api.clone() {
                    let handle = a.handle.clone();
                    post(async move { Ev::LinkKey(rymplayer::link::secret_key(api, &handle).await) });
                }
                s.account = Some(a);
            }
        }
        Ev::Renewed(api) => {
            let mut s = st.borrow_mut();
            if s.api.as_ref().is_some_and(Api::logged_in) {
                s.api = Some(api);
            }
        }
        // Signed out meanwhile: the key is dropped.
        Ev::LinkKey(Ok(key)) => {
            let s = st.borrow();
            if s.account.is_some()
                && let Ok(mut p) = s.link.lock()
            {
                p.account = Some(key);
            }
        }
        Ev::LinkKey(Err(e)) => log(&format!("link key: {e}")),
        Ev::Account(Err(e)) => {
            log(&format!("account: {e}"));
            // The saved session ended at Google's end (nothing works with it, renewing included):
            // signed out, so every place offers "Sign in" instead of a "Signed in" that does nothing.
            if e.to_string().contains("no account") {
                sign_out(st);
                fill_settings(st);
                toast(st, tr("Your YouTube sign-in ended: sign in again in Settings"));
            } else {
                with_app(st, |app| app.set_account_name(tr("Signed in").into()));
            }
        }
        Ev::Avatar(Ok(bytes)) => {
            if let Some(px) = decode_square(&bytes, 128) {
                let img = to_image(px);
                with_app(st, |a| {
                    a.set_avatar(img);
                    a.set_has_avatar(true);
                });
            }
        }
        Ev::Avatar(Err(e)) => log(&format!("account picture: {e}")),
        Ev::Home(result) => {
            st.borrow_mut().home_loading = false;
            with_app(st, |a| a.set_home_loading(false));
            match result {
                Ok(fresh) => {
                    // RyM AI: the page's artists RaM points doesn't know get their kind (in the background).
                    let for_kinds = fresh.home.clone();
                    post(async move {
                        rymplayer::ai::learn_kinds(for_kinds).await;
                        Ev::Done
                    });
                    if let Some(liked) = fresh.liked {
                        {
                            let mut s = st.borrow_mut();
                            s.liked.sync(liked.iter().map(|t| t.video_id.clone()));
                            s.liked_tracks = liked;
                        }
                        refresh_hearts(st);
                    }
                    rymplayer::page_cache::save_home(&fresh.home);
                    look_ahead(st, &fresh.home);
                    st.borrow_mut().home_more = fresh.more;
                    show_home(st, fresh.home);
                }
                Err(e) => toast(st, &format!("{}: {e}", tr("Couldn't load the home page"))),
            }
        }
        Ev::HomeMore(result) => {
            st.borrow_mut().loading_more = false;
            if let Ok(part) = result {
                let mut home = st.borrow().home.clone();
                home.extend(part.tracks);
                st.borrow_mut().home_more = part.more;
                show_home(st, home);
            }
        }
        Ev::Playlists(Ok(lists)) => {
            st.borrow_mut().playlists = lists;
            show_playlists(st);
        }
        Ev::Playlists(Err(e)) => log(&format!("playlists: {e}")),
        Ev::Liked(Ok(liked)) => {
            {
                let mut s = st.borrow_mut();
                s.liked.sync(liked.iter().map(|t| t.video_id.clone()));
                let shown = s.liked.shown(liked, &s.liked_tracks);
                s.liked_tracks = shown;
                rymplayer::likes::save(&s.liked_tracks, &s.liked);
            }
            refresh_hearts(st);
            show_playlists(st);
        }
        Ev::Liked(Err(e)) => {
            log(&format!("liked songs: {e}"));
            st.borrow_mut().likes_reading.again();
        }
        Ev::FolderPicked(Some(dir)) => {
            {
                let mut s = st.borrow_mut();
                let dir = dir.to_string_lossy().to_string();
                if !s.config.local_folders.contains(&dir) {
                    s.config.local_folders.push(dir);
                    s.config.save();
                }
            }
            toast(st, tr("Folder added"));
            fill_settings(st);
        }
        Ev::FolderPicked(None) => {}
        Ev::IconPicked(Some(path)) => {
            let ok = st.borrow().ui.upgrade().is_some_and(|ui| set_app_icon(&ui, path.to_str()));
            if ok {
                desktop_icon(path.to_str(), true);
            }
            if ok {
                st.borrow_mut().config.gui_icon = Some(path.to_string_lossy().into_owned());
                st.borrow().config.save();
                toast(st, tr("App icon changed"));
            } else {
                toast(st, tr("That picture can't be an icon"));
            }
            fill_settings(st);
        }
        Ev::IconPicked(None) => {}
        Ev::List(id, result) => {
            if st.borrow().list_id != id {
                return;
            }
            with_app(st, |a| a.set_list_loading(false));
            match result {
                Ok(tracks) => {
                    look_ahead(st, &tracks);
                    st.borrow_mut().list = tracks;
                    show_songs(st, 'l');
                    mark_playing(st);
                }
                Err(e) => toast(st, &e.to_string()),
            }
        }
        Ev::ListPaged(id, result) => {
            if st.borrow().list_id != id {
                return;
            }
            with_app(st, |a| a.set_list_loading(false));
            match result {
                Ok(p) => {
                    let more = p.more.is_some();
                    look_ahead(st, &p.tracks);
                    {
                        let mut s = st.borrow_mut();
                        s.list = p.tracks;
                        s.list_more = p.more;
                    }
                    with_app(st, |a| a.set_list_more(more));
                    show_songs(st, 'l');
                    mark_playing(st);
                }
                Err(e) => toast(st, &e.to_string()),
            }
        }
        Ev::ListMore(id, result) => {
            st.borrow_mut().loading_more = false;
            if st.borrow().list_id != id {
                return;
            }
            if let Ok(p) = result {
                let more = p.more.is_some();
                {
                    let mut s = st.borrow_mut();
                    s.list.extend(p.tracks);
                    s.list_more = p.more;
                }
                with_app(st, |a| a.set_list_more(more));
                show_songs(st, 'l');
                mark_playing(st);
            }
        }
        Ev::Search(id, result) => {
            if st.borrow().search_id != id {
                return;
            }
            with_app(st, |a| a.set_searching(false));
            match result {
                Ok(p) => {
                    look_ahead(st, &p.tracks);
                    {
                        let mut s = st.borrow_mut();
                        s.results = p.tracks.into_iter().filter(|t| matches!(t.link, None | Some(Link::Playlist(_)))).collect();
                        s.results_more = p.more;
                        s.results_filter = 0;
                    }
                    show_songs(st, 'r');
                    mark_playing(st);
                }
                Err(e) => toast(st, &format!("{}: {e}", tr("Search failed"))),
            }
        }
        Ev::YouTubeHit(id, Some(t)) => {
            {
                let mut s = st.borrow_mut();
                if s.search_id != id {
                    return;
                }
                s.results.retain(|r| r.video_id != t.video_id);
                s.results.insert(0, t);
            }
            show_songs(st, 'r');
            mark_playing(st);
        }
        Ev::YouTubeHit(_, None) => {}
        Ev::Suggestions(asked, Ok(list)) => {
            if st.borrow().suggest_for.as_deref() != Some(asked.as_str()) {
                return;
            }
            let list: Vec<Suggestion> = list.into_iter().take(8).collect();
            let rows: Vec<Suggest> = list.iter().map(|g| Suggest { text: g.text.clone().into(), history: g.from_history() }).collect();
            let mut s = st.borrow_mut();
            s.suggestions = list;
            s.m.suggestions.set_vec(rows);
        }
        Ev::Suggestions(..) => {}
        Ev::Cover(url, px) => {
            if let Some(px) = px {
                let img = to_image(px);
                {
                    let mut s = st.borrow_mut();
                    s.covers.insert(url.clone(), img);
                    s.cover_order.push_back(url);
                    let kept = if s.config.low_ram { COVERS_KEPT_LOW } else { COVERS_KEPT };
                    while s.cover_order.len() > kept {
                        if let Some(old) = s.cover_order.pop_front() {
                            s.covers.remove(&old);
                            s.requested.remove(&old);
                        }
                    }
                }
                fill_soon(st);
            } else {
                // Failed: asked again the next time a row shows it.
                st.borrow_mut().requested.remove(&url);
            }
        }
        Ev::Art(vid, art) => {
            let current = st.borrow().q.now().is_some_and(|t| t.video_id == vid);
            if current && let Some((mut big, mut soft)) = art {
                // Remorse: the cover loses its color.
                if current_colors(&st.borrow().config).is_some_and(|t| t.muted) {
                    rymplayer::themes::mute(&mut big.2);
                    rymplayer::themes::mute(&mut soft.2);
                }
                let from_cover = cover_color(&big);
                let accent = st.borrow().config.accent_from_cover.then_some(from_cover).flatten();
                let lights = rymplayer::themes::cover_colors(&big.2, 4);
                let (big, soft) = (to_image(big), to_image(soft));
                with_app(st, |a| {
                    a.set_cover(big);
                    a.set_backdrop(soft);
                });
                if let Some(ui) = st.borrow().ui.upgrade() {
                    let theme = ui.global::<Theme>();
                    theme.set_cover_accent(accent.is_some());
                    if let Some(c) = from_cover {
                        theme.set_cover_color(c);
                        expressive_colors(&theme, c, st.borrow().config.expressive_light);
                    }
                    let color = |c: (u8, u8, u8)| slint::Color::from_rgb_u8(c.0, c.1, c.2);
                    if let [a, b, c, d] = lights[..] {
                        theme.set_a1(color(a));
                        theme.set_a2(color(b));
                        theme.set_a3(color(c));
                        theme.set_a4(color(d));
                    }
                }
            }
        }
        Ev::Fetched(id, result) => {
            let mut s = st.borrow_mut();
            if id != s.request_id {
                return;
            }
            s.loading = false;
            // The gold badge: lossless (FLAC from the Archive, or a FLAC file on this computer).
            let flac = result.as_ref().is_ok_and(stream::is_lossless);
            if let Some(ui) = s.ui.upgrade() {
                ui.global::<App>().set_lossless(flac);
            }
            let Some(t) = s.q.now().cloned() else { return };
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
                    // The volume this song had last time (changed while it played).
                    if let Some(v) = rymplayer::song_volume::get(&t.video_id) {
                        a.set_volume(v);
                    }
                    if let Some(at) = resume {
                        a.seek(at);
                    }
                    a.set_speed(speed);
                }),
                (Ok(_), None) => Err("no audio device".into()),
                (Err(e), _) => Err(e.to_string()),
            };
            drop(s);
            with_app(st, |a| a.set_loading(false));
            match started {
                Ok(()) => {
                    FAILED_IN_ROW.with(|c| c.set(0));
                    if long && let Some(at) = resume {
                        toast(st, &format!("{} {}", tr("Going on from"), rymplayer::fmt_time(at)));
                    }
                    // The slider shows this song's own volume when it has one.
                    if let Some(v) = rymplayer::song_volume::get(&t.video_id) {
                        with_app(st, |a| a.set_volume(v));
                    }
                    prefetch_next(st);
                    lastfm_start(st);
                    hub_share(st);
                    let (ask, limit) = {
                        let mut s = st.borrow_mut();
                        let sponsor = s.config.sponsorblock;
                        (s.non_music.song(&t.video_id, sponsor), s.config.cache_limit_gb)
                    };
                    if let Some(ask) = ask {
                        post(async move {
                            let (vid, parts) = ask.await;
                            Ev::Segments(vid, parts)
                        });
                    }
                    trim_cache(limit, t.video_id.clone());
                }
                Err(e) => {
                    log(&format!("can't play {}: {e}", t.video_id));
                    toast(st, &format!("{} \"{}\": {e}", tr("Can't play"), t.title));
                    // On to the next one (a live stream, a removed video...), not stuck on this one;
                    // after three in a row (no internet), it waits.
                    let row = FAILED_IN_ROW.with(|c| {
                        c.set(c.get() + 1);
                        c.get()
                    });
                    if row <= 3 {
                        let st = st.clone();
                        let vid = t.video_id.clone();
                        slint::Timer::single_shot(Duration::from_secs(2), move || {
                            let still = st.borrow().q.now().is_some_and(|n| n.video_id == vid);
                            if still {
                                skip(&st);
                            }
                        });
                    }
                }
            }
        }
        Ev::Lyrics(vid, found) => {
            let current = st.borrow().q.now().is_some_and(|t| t.video_id == vid);
            if current {
                show_lyrics(st, found);
            }
        }
        Ev::Translated(vid, source, lines) => {
            let current = {
                let s = st.borrow();
                s.lyrics.clone().filter(|l| l.source == source && s.q.now().is_some_and(|t| t.video_id == vid))
            };
            if let Some(mut l) = current
                && !lines.is_empty()
            {
                l.translation = lines;
                rymplayer::lyrics::remember(&vid, &l);
                show_lyrics(st, Some(l));
            }
        }
        Ev::Incoming(link) => {
            show_window(st);
            if let Some(ui) = st.borrow().ui.upgrade() {
                use slint::winit_030::WinitWindowAccessor;
                ui.window().with_winit_window(|w| w.focus_window());
            }
            open_incoming(st, link);
        }
        Ev::Handed(result) => {
            {
                let mut s = st.borrow_mut();
                s.user_pick = true;
                s.peers.played_here();
            }
            handle(st, Ev::LinkSongs(0, "RyM".into(), result));
        }
        Ev::LinkSongs(what, title, result) => match result {
            Ok(songs) => {
                let songs: Vec<Track> = songs.into_iter().filter(|t| !t.video_id.is_empty() && t.link.is_none()).collect();
                if songs.is_empty() {
                    toast(st, &format!("{}: {}", tr("No songs in"), iso(&title)));
                    return;
                }
                match what {
                    0 => play_list(st, songs, 0),
                    // Nothing in the queue yet: they just play.
                    1 if st.borrow().q.current.is_none() => play_list(st, songs, 0),
                    1 => {
                        {
                            let mut s = st.borrow_mut();
                            for t in songs.into_iter().rev() {
                                s.q.play_next(t);
                            }
                        }
                        render_queue(st);
                        toast(st, &format!("{}: {}", tr("Plays next"), iso(&title)));
                    }
                    _ => {
                        let mut start = false;
                        {
                            let mut s = st.borrow_mut();
                            for t in songs {
                                start |= s.q.add(t);
                            }
                        }
                        render_queue(st);
                        if start && let Some(c) = st.borrow().q.current {
                            play_at(st, c);
                        }
                        toast(st, &format!("{}: {}", tr("Added to queue"), iso(&title)));
                    }
                }
            }
            Err(e) => toast(st, &format!("{}: {e}", iso(&title))),
        },
        Ev::Radio(result) => {
            st.borrow_mut().radio_pending = false;
            let Ok(tracks) = result else { return };
            // RyM AI: the radio's artists RaM points doesn't know get their kind (in the background).
            let for_kinds = tracks.clone();
            post(async move {
                rymplayer::ai::learn_kinds(for_kinds).await;
                Ev::Done
            });
            let (fresh, at_end) = {
                let s = st.borrow();
                let Some(seed) = s.q.now().cloned() else { return };
                let fresh = rymplayer::player_core::fresh_up_next(&s.q, &s.played, &s.liked_tracks, tracks, &seed, false);
                let at_end = s.q.current.is_some_and(|i| i + 1 >= s.q.songs.len()) && !s.loading && s.audio.as_ref().is_some_and(|a| !a.is_loaded());
                (fresh, at_end)
            };
            let next = st.borrow().q.songs.len();
            st.borrow_mut().q.songs.extend(fresh);
            want_ai_order(st);
            let grew = next < st.borrow().q.songs.len();
            if at_end && grew {
                play_at(st, next);
            } else {
                prefetch_next(st);
                render_queue(st);
            }
        }
        Ev::NewDirection(Ok((seed, radio))) => {
            let fresh = {
                let s = st.borrow();
                rymplayer::player_core::fresh_up_next(&s.q, &s.played, &s.liked_tracks, radio, &seed, true)
            };
            if fresh.is_empty() {
                return;
            }
            {
                let mut s = st.borrow_mut();
                s.q.drop_coming();
                s.q.songs.extend(fresh);
            }
            prefetch_next(st);
            render_queue(st);
            toast(st, &format!("{} {}", tr("New direction:"), seed.artist));
        }
        Ev::NewDirection(Err(_)) => {}
        Ev::Similar(vid, Ok(tracks)) => {
            if st.borrow().similar_for != vid {
                return;
            }
            let picked: Vec<Track> = {
                let s = st.borrow();
                let queued: HashSet<&str> = s.q.songs.iter().map(|t| t.video_id.as_str()).collect();
                tracks.into_iter().filter(|t| t.video_id != vid && !queued.contains(t.video_id.as_str())).take(20).collect()
            };
            st.borrow_mut().similar = picked;
            show_cards(st, 's');
        }
        Ev::Similar(..) => {}
        Ev::SameArtist(artist, Ok(tracks)) => {
            if st.borrow().same_for != artist {
                return;
            }
            let now = st.borrow().q.now().map(|t| t.video_id.clone()).unwrap_or_default();
            st.borrow_mut().same = tracks.into_iter().filter(|t| t.video_id != now).take(20).collect();
            show_cards(st, 'a');
        }
        Ev::SameArtist(..) => {}
        Ev::ArtistFound(name, Ok(Some(id))) => {
            let api = st.borrow().api.clone();
            if let Some(api) = api {
                open_list(st, name, api.artist_page(id));
            }
        }
        Ev::ArtistFound(..) => toast(st, tr("Artist not found")),
        Ev::Rated(vid, like, Err(e)) => {
            log(&format!("like {vid}: {e}"));
            st.borrow_mut().liked.set(&vid, !like);
            refresh_hearts(st);
            toast(st, &format!("{}: {e}", tr("Like failed")));
        }
        Ev::Rated(..) => {}
        Ev::Downloaded(Ok(p)) => {
            log(&format!("download saved: {}", p.display()));
            toast(st, &format!("{} {}", tr("Saved to"), p.display()))
        }
        Ev::Downloaded(Err(e)) => {
            log(&format!("download failed: {e:#}"));
            toast(st, &format!("{}: {e}", tr("Download failed")))
        }
        Ev::Update(result, asked) => match result {
            Ok(Some(r)) => {
                // The release's file for this system: the .exe on Windows, the AppImage on Linux
                // (or the .deb / .rpm / Arch package that installed RyM: it opens in the browser).
                let url = r.download_for(if cfg!(windows) { "RyM-Slint.exe" } else { rymplayer::updates::linux_file("RyM-Slint-x86_64.AppImage") });
                set_update_text(st, format!("RyM {} — {}", r.version, tr("downloading…")));
                toast(st, &format!("RyM {} — {}", r.version, tr("downloading…")));
                if url.ends_with(".exe") || url.ends_with(".AppImage") {
                    post(async move { Ev::Installed(rymplayer::updates::install(&url, |_| {}).await) });
                } else {
                    let _ = rymplayer::updates::open_link(&url);
                }
            }
            Ok(None) if asked => set_update_text(st, tr("You have the latest version")),
            Err(e) if asked => set_update_text(st, format!("{}: {e}", tr("Couldn't check for updates"))),
            _ => {}
        },
        Ev::Installed(Ok(path)) => {
            set_update_text(st, tr("Updated: RyM opens again"));
            save_session(st);
            rymplayer::stats::flush();
            if std::process::Command::new(&path).spawn().is_ok() {
                // This copy goes for good, not to the tray (the small windows and the tray icon
                // too), so the old version doesn't stay open beside the new one.
                if let Some(ui) = st.borrow().ui.upgrade() {
                    let _ = ui.hide();
                }
                quit(st);
                // Whatever still holds it (the sound or the media keys' threads) can't keep it open.
                std::thread::spawn(|| {
                    std::thread::sleep(Duration::from_secs(3));
                    std::process::exit(0);
                });
            }
        }
        Ev::Installed(Err(e)) => set_update_text(st, format!("{}: {e}", tr("Update failed"))),
        Ev::MediaKey(k) => media_key(st, k),
        Ev::Store(Ok(list)) => {
            st.borrow_mut().store = list.into_iter().filter(|p| p.for_this_pc()).collect();
            plugin_flags(st);
            fill_settings(st);
        }
        Ev::Store(Err(e)) => log(&format!("plugin store: {e}")),
        Ev::VideoLinks(t, result) => {
            let msg = match (result, rymplayer::vlc::find()) {
                (Ok((video, audio)), Some(exe)) => {
                    // The song pauses while the video plays.
                    let playing = st.borrow().audio.as_ref().is_some_and(Audio::is_playing);
                    if playing {
                        toggle_playback(st);
                    }
                    match rymplayer::video::watch_in_vlc(&exe, &video, audio.as_deref(), &format!("{} - {}", t.artist, t.title)) {
                        Ok(child) => {
                            st.borrow_mut().vlc = Some(child);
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
                toast(st, &m);
            }
        }
        Ev::InVlc(id, result) => {
            let mut s = st.borrow_mut();
            if id != s.request_id {
                return;
            }
            s.loading = false;
            let Some(t) = s.q.now().cloned() else { return };
            let msg = match (result, rymplayer::vlc::find()) {
                (Ok((url, headers)), Some(exe)) => {
                    rymplayer::vlc::stop(&mut s.vlc);
                    match rymplayer::vlc::play(&exe, &url, &headers, &format!("{} - {}", t.artist, t.title)) {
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
            with_app(st, |a| a.set_loading(false));
            toast(st, &msg);
        }
        Ev::SavedQueue(Ok(text)) => {
            toast(st, &format!("{} {text}", tr("Saved:")));
            let api = st.borrow().api.clone();
            if let Some(api) = api {
                post(async move { Ev::Playlists(api.library_playlists().await) });
            }
        }
        Ev::SavedQueue(Err(e)) => toast(st, &format!("{}: {e}", tr("Couldn't save"))),
        Ev::AddedTo(title, Ok(())) => toast(st, &format!("{} {}", tr("Added to"), iso(&title))),
        Ev::AddedTo(_, Err(e)) => toast(st, &format!("{}: {e}", tr("Couldn't add"))),
        Ev::History(Ok(history)) => {
            // Recently played on top of Home follows the account's history (plays from the phone too).
            let mut home = st.borrow().home.clone();
            if home.iter().any(|t| t.album == feed::RECENTLY_PLAYED) {
                let mut seen = HashSet::new();
                let row: Vec<Track> = history
                    .into_iter()
                    .chain(rymplayer::recent::tracks())
                    .filter(|t| t.link.is_none() && seen.insert(t.video_id.clone()))
                    .take(20)
                    .map(|t| Track { album: feed::RECENTLY_PLAYED.into(), ..t })
                    .collect();
                let changed = {
                    let old: Vec<&str> = home.iter().filter(|t| t.album == feed::RECENTLY_PLAYED).map(|t| t.video_id.as_str()).collect();
                    old != row.iter().map(|t| t.video_id.as_str()).collect::<Vec<_>>()
                };
                if changed {
                    home.retain(|t| t.album != feed::RECENTLY_PLAYED);
                    let rest = std::mem::take(&mut home);
                    home = row.into_iter().chain(rest).collect();
                    show_home(st, home);
                }
            }
        }
        Ev::History(Err(_)) => {}
        Ev::ResultsMore(id, result) => {
            st.borrow_mut().loading_more = false;
            if st.borrow().search_id != id {
                return;
            }
            if let Ok(p) = result {
                {
                    let mut s = st.borrow_mut();
                    // More songs go before the playlists, which stay last.
                    let at = s.results.iter().position(|t| t.link.is_some()).unwrap_or(s.results.len());
                    s.results.splice(at..at, p.tracks.into_iter().filter(|t| t.link.is_none()));
                    s.results_more = p.more;
                }
                show_songs(st, 'r');
                mark_playing(st);
            }
        }
        Ev::TrayShow => show_window(st),
        Ev::TrayMenu(id) => match id.as_str() {
            "show" => show_window(st),
            "play" => toggle_playback(st),
            "next" => {
                log("next: tray");
                skip(st)
            }
            "quit" => quit(st),
            _ => {}
        },
        Ev::Sources(vid, list) => {
            let (current, shown) = {
                let s = st.borrow();
                (s.q.now().is_some_and(|t| t.video_id == vid), s.lyrics.clone())
            };
            if current {
                st.borrow_mut().alt_lyrics = Some((vid.clone(), list));
                if let Some(l) = shown {
                    show_sources(st, &l, &vid);
                }
            }
        }
        Ev::Romaji(vid, source, lines) => {
            st.borrow_mut().romaji.insert(format!("{vid}|{source}"), lines);
            let current = {
                let s = st.borrow();
                s.lyrics.clone().filter(|l| l.source == source && s.q.now().is_some_and(|t| t.video_id == vid))
            };
            if current.is_some() {
                show_lyrics(st, current);
            }
        }
        Ev::YtDlp(result) => {
            let text = match result {
                Ok(t) => t,
                Err(e) => e.to_string(),
            };
            toast(st, &format!("yt-dlp: {text}"));
            st.borrow_mut().ytdlp_text = text;
            fill_settings(st);
            post(async { Ev::YtDlpStatus(rymplayer::ytdlp::status().await) });
        }
        Ev::LastFmToken(Ok((token, page))) => {
            st.borrow_mut().lastfm_token = Some(token);
            let _ = rymplayer::updates::open_link(&page);
            fill_settings(st);
        }
        Ev::LastFmSession(Ok((session, user))) => {
            {
                let mut s = st.borrow_mut();
                s.lastfm_token = None;
                s.config.lastfm_session = session;
                s.config.lastfm_user = user.clone();
                s.config.save();
            }
            toast(st, &format!("Last.fm: {user}"));
            fill_settings(st);
        }
        Ev::LastFmToken(Err(e)) | Ev::LastFmSession(Err(e)) => toast(st, &e.to_string()),
        Ev::Batch(b) => {
            if b.finished() {
                log(&format!("download batch: saved {} skipped {} failed {}", b.saved, b.skipped, b.failed));
                toast(st, &format!("{}: {} · {}: {} · {}: {}", tr("Saved"), b.saved, tr("Already there"), b.skipped, tr("Failed"), b.failed));
            } else if b.done > 0 {
                toast(st, &format!("{} {}/{}", tr("Downloading"), b.done, b.total));
            }
        }
        Ev::LinkPause => {
            // No taking it back from the phone for a while (until something is played here).
            st.borrow_mut().peers.phone_took();
            let playing = st.borrow().audio.as_ref().is_some_and(Audio::is_playing);
            if playing {
                toggle_playback(st);
                toast(st, tr("Your phone took the music"));
            }
        }
        Ev::Peer(note, ip) => heard_peer(st, note, ip),
        Ev::Remote(what, value) => match what.strip_prefix("like:") {
            Some(vid) => liked_elsewhere(st, vid, value > 0.5),
            None => remote(st, &what, value),
        },
        Ev::Segments(vid, segments) => st.borrow_mut().non_music.got(&vid, segments),
        Ev::YtDlpStatus(text) => {
            st.borrow_mut().ytdlp_status = text;
            fill_settings(st);
        }
        Ev::Parsers(text) => {
            toast(st, &format!("{}: {text}", tr("Parsers")));
            {
                let mut s = st.borrow_mut();
                s.parsers_text = format!("{} · {text}", tr("Up to date"));
            }
            fill_settings(st);
            post(async { Ev::YtDlpStatus(rymplayer::ytdlp::status().await) });
        }
        Ev::AiModels(Ok(list)) => {
            let n = list.len();
            {
                let mut s = st.borrow_mut();
                s.ai_models = list;
                s.ai_text = format!("{}: {n}", tr("Models"));
                // The first step: from automatic to the first model.
                if let Some(first) = s.ai_models.first().cloned() {
                    s.config.ai_model = first;
                    s.config.save();
                }
            }
            fill_settings(st);
        }
        Ev::AiModels(Err(e)) => {
            st.borrow_mut().ai_text = e.to_string();
            fill_settings(st);
        }
        Ev::AiTested(text) => {
            st.borrow_mut().ai_text = text;
            fill_settings(st);
        }
        Ev::AiTaste(text) => {
            st.borrow_mut().taste_text = text;
            fill_settings(st);
        }
        Ev::AiOrder(seed, Ok(order)) => {
            let moved = {
                let mut s = st.borrow_mut();
                let still = s.q.now().is_some_and(|t| t.video_id == seed);
                let current = s.q.current;
                s.ai_ordered.extend(order.iter().cloned());
                if s.ai_ordered.len() > 500 {
                    s.ai_ordered.clear();
                }
                still && rymplayer::queue::reorder_coming(&mut s.q.songs, current, &order)
            };
            if moved {
                render_queue(st);
            }
        }
        Ev::AiOrder(_, Err(e)) => log(&format!("AI order: {e}")),
        Ev::Bgutil(text) => {
            toast(st, &text);
            st.borrow_mut().bgutil_text = text;
            fill_settings(st);
        }
        Ev::ParsersStatus(text) => {
            st.borrow_mut().parsers_status = text;
            fill_settings(st);
        }
        Ev::TookOver(device, Ok(state)) => {
            let current = state.current;
            let songs: Vec<Track> = state.songs.into_iter().map(Track::from).collect();
            {
                let mut s = st.borrow_mut();
                let vid = songs.get(current).map(|t| t.video_id.clone()).unwrap_or_default();
                s.q = Queue { songs, current: Some(current), added: 0 };
                s.resume_at = Some((vid, state.position));
            }
            play_at(st, current);
            toast(st, &format!("{} {device}", tr("Playing here, moved from")));
        }
        Ev::TookOver(_, Err(e)) => log(&format!("seamless music: {e}")),
        Ev::Blended(Ok(theirs)) => {
            let mixed = rymplayer::link::blend(rymplayer::ram_points::top_tracks(25), theirs);
            if mixed.is_empty() {
                toast(st, tr("No top songs yet on either device"));
            } else {
                toast(st, &format!("{}: {}", tr("Mix Tastes"), mixed.len()));
                play_list(st, mixed, 0);
            }
        }
        Ev::Blended(Err(e)) => toast(st, &format!("{}: {e}", tr("Mix Tastes"))),
        Ev::Preview(id, key, song, at) => preview_ready(st, id, key, song, at),
        Ev::AutoEq(Ok((name, gains))) => {
            {
                let mut s = st.borrow_mut();
                let s = &mut *s;
                s.config.eq_custom = gains;
                s.config.eq_preset = rymplayer::fx::PRESETS.len() - 1;
                s.config.autoeq_name = name.clone();
                rymplayer::fx::set(s.config.fx());
                // This output device's EQ from now on.
                s.device_eq.changed(&mut s.config);
                s.config.save();
            }
            toast(st, &format!("AutoEq: {}", iso(&name)));
            fill_settings(st);
        }
        Ev::AutoEq(Err(e)) => toast(st, &e.to_string()),
        Ev::PointsFile(None) => {}
        Ev::PointsFile(Some(path)) => match std::fs::read_to_string(&path) {
            Ok(text) if text.lines().any(|l| l.starts_with("#reset\t") || l.split('\t').count() >= 3) => {
                let n = rymplayer::ram_points::merge_file(&text);
                toast(st, &format!("{}: {n}", tr("Songs added or updated")));
                fill_settings(st);
            }
            Ok(_) => toast(st, tr("Not a RaM points file")),
            Err(e) => toast(st, &e.to_string()),
        },
        Ev::HubLinked(Ok(key)) => {
            {
                let mut s = st.borrow_mut();
                s.config.hub_key = key;
                s.config.save();
            }
            toast(st, tr("Linked to RyM huB"));
            fill_settings(st);
        }
        Ev::HubLinked(Err(e)) => toast(st, &format!("{} ({e})", tr("That code didn't work (codes last 15 minutes)"))),
        Ev::ArtistSearch(id, name, channel) => {
            if id != st.borrow().search_id {
                return;
            }
            with_app(st, |a| a.set_searching(false));
            let Some(api) = st.borrow().api.clone() else { return };
            open_list(st, name, api.artist_page(channel));
        }
        Ev::FocusSongs(found) => {
            let songs: Vec<Track> = found.unwrap_or_default().into_iter().filter(|t| t.link.is_none() && !t.video_id.is_empty()).collect();
            if st.borrow().focus.on() && !songs.is_empty() {
                play_list(st, songs, 0);
            }
        }
        Ev::RoadSongs(found) => match found.ok().and_then(|r| r.into_iter().find(|t| t.link.is_none() && !t.video_id.is_empty())) {
            Some(t) => play_with_radio(st, t),
            None => toast(st, tr("Couldn't start Road Radio")),
        },
        Ev::CacheCleared(freed) => {
            log(&format!("cache cleared: {} freed", stream::size_text(freed)));
            toast(st, &format!("{}: {}", tr("Cache cleared"), stream::size_text(freed)));
            fill_settings(st);
        }
        Ev::Done => {}
    }
}
