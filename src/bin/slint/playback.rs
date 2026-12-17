//! Playback.

use super::*;

pub(super) fn play_list(st: &Shared, songs: Vec<Track>, i: usize) {
    if songs.is_empty() {
        return;
    }
    let at = st.borrow_mut().q.start(songs, i);
    play_at(st, at);
}

/// An album, playlist or mix's songs, fetched, then played (0), put next (1) or added (2).
pub(super) fn link_songs(st: &Shared, t: &Track, what: u8) {
    let Some(api) = st.borrow().api.clone() else { return };
    feed::opened(t);
    let title = t.title.clone();
    let load: std::pin::Pin<Box<dyn Future<Output = anyhow::Result<Vec<Track>>> + Send>> = match t.link.clone() {
        Some(Link::Album(id)) => Box::pin(api.album_tracks(id)),
        Some(Link::Playlist(id)) => Box::pin(api.playlist_all(id, 200)),
        Some(Link::Mix(id)) => Box::pin(api.mix_tracks(id)),
        None => return,
    };
    toast(st, &format!("{} \"{}\"…", tr("Loading"), title));
    post(async move { Ev::LinkSongs(what, title, load.await) });
}

pub(super) fn play_with_radio(st: &Shared, t: Track) {
    let at = st.borrow_mut().q.start(vec![t], 0);
    play_at(st, at);
    continue_with_radio(st);
}

pub(super) fn play_at(st: &Shared, i: usize) {
    if st.borrow().preview.is_some() {
        st.borrow_mut().preview_paused = false;
        stop_preview(st);
    }
    let unplayable = st.borrow().q.songs.get(i).is_some_and(|t| t.video_id.is_empty());
    if unplayable {
        let t = {
            let mut s = st.borrow_mut();
            let t = s.q.songs.remove(i);
            // The queue's places after it move up by one.
            match s.q.current {
                Some(c) if c == i => s.q.current = i.checked_sub(1),
                Some(c) if c > i => s.q.current = Some(c - 1),
                _ => {}
            }
            t
        };
        render_queue(st);
        if t.link.is_some() {
            link_songs(st, &t, 1);
        } else if i < st.borrow().q.songs.len() {
            play_at(st, i);
        }
        return;
    }
    let (track, id, api) = {
        let mut s = st.borrow_mut();
        let Some(track) = s.q.songs.get(i).cloned() else { return };
        // RaM points: the song that was playing gets its listening time, then this one its play.
        let left = s.q.now().cloned().map(|p| {
            let a = s.audio.as_ref().filter(|a| a.is_loaded());
            (p, a.map_or(0.0, Audio::position), a.and_then(Audio::duration).unwrap_or(0.0))
        });
        let manual = std::mem::take(&mut s.user_pick);
        // Three quick skips in a row: Up next turns to another artist.
        let liked = s.liked_tracks.clone();
        if let (Some(seed), Some(api)) = (s.streak.left(left.as_ref(), &liked), s.api.clone()) {
            post(async move { Ev::NewDirection(core::new_direction(api, seed).await) });
        }
        rymplayer::ram_points::moved_on(left, track.clone(), manual);
        s.request_id += 1;
        s.q.went_to(i);
        s.played.insert(track.video_id.clone());
        rymplayer::recent::played(&track);
        if s.resume_at.as_ref().is_some_and(|(id, _)| *id != track.video_id) {
            s.resume_at = None;
        }
        s.loading = true;
        s.lyrics = None;
        s.shown = (false, u32::MAX, u32::MAX, -2);
        if !s.crossfade_next
            && let Some(a) = &mut s.audio
        {
            a.stop();
        }
        s.m.lyrics.set_vec(Vec::new());
        s.picked.clear();
        s.alt_lyrics = None;
        s.sources_for.clear();
        (track, s.request_id, s.api.clone())
    };
    with_app(st, |a| {
        a.set_loading(true);
        a.set_position(0.0);
        a.set_duration(parse_duration(&track.duration).unwrap_or(0.0));
        a.set_pos_text("0:00".into());
        a.set_lyrics_note(tr("Looking for lyrics…").into());
        a.set_lyric_line(-1);
        a.set_lyrics_picked(0);
        a.set_sources(ModelRc::default());
        a.set_source_at(-1);
    });
    show_now(st);
    render_queue(st);
    mark_playing(st);
    save_session(st);
    log(&format!("play {} ({})", track.title, track.video_id));
    let vid = track.video_id.clone();
    let in_vlc = st.borrow().config.play_in_vlc && rymplayer::vlc::find().is_some();
    if in_vlc {
        post(async move { Ev::InVlc(id, stream::link(&vid).await) });
    } else {
        rymplayer::vlc::stop(&mut st.borrow_mut().vlc);
        // FLAC first when "Prefer lossless" is on and the Internet Archive has the song.
        let song = track.clone();
        post(async move { Ev::Fetched(id, stream::open_track(song).await) });
    }
    if let Some(api) = api.clone() {
        let vid = track.video_id.clone();
        post(async move {
            let _ = api.report_play(vid).await;
            Ev::Done
        });
    }
    {
        let (api, t) = (api.clone(), track.clone());
        post(async move { Ev::Lyrics(t.video_id.clone(), rymplayer::lyrics::for_track(api, t).await) });
    }
    similar_and_artist(st, &track);
}

/// Similar songs (the song's radio) and the artist's songs, once per song / artist.
pub(super) fn similar_and_artist(st: &Shared, t: &Track) {
    let Some(api) = st.borrow().api.clone() else { return };
    if rymplayer::is_youtube(&t.video_id) && st.borrow().similar_for != t.video_id {
        st.borrow_mut().similar_for = t.video_id.clone();
        let (api, vid) = (api.clone(), t.video_id.clone());
        post(async move {
            let r = api.radio(vid.clone()).await;
            Ev::Similar(vid, r)
        });
    }
    let artist = t.artist.split([',', '&']).next().unwrap_or_default().trim().to_string();
    if artist.is_empty() || st.borrow().same_for == artist {
        return;
    }
    st.borrow_mut().same_for = artist.clone();
    let id = t.artist_id.clone();
    post(async move {
        let r = async {
            let id = match id {
                Some(id) => Some(id),
                None => api.clone().artist_id_for(artist.clone()).await?,
            };
            match id {
                Some(id) => api.artist_songs(id).await,
                None => Ok(Vec::new()),
            }
        }
        .await;
        Ev::SameArtist(artist, r)
    });
}

pub(super) fn prefetch_next(st: &Shared) {
    let (next, api) = {
        let s = st.borrow();
        (s.q.current.and_then(|i| s.q.songs.get(i + 1)).cloned(), s.api.clone())
    };
    if let Some(t) = next.clone() {
        post(async move {
            rymplayer::lyrics::prefetch(api, t).await;
            Ev::Done
        });
    }
    if let Some(id) = next.map(|t| t.video_id).filter(|id| stream::cached(id).is_none()) {
        post(async move {
            let _ = stream::fetch(id).await;
            Ev::Done
        });
    }
}

pub(super) fn toggle_playback(st: &Shared) {
    let (loaded, current) = {
        let s = st.borrow();
        (s.audio.as_ref().is_some_and(Audio::is_loaded), s.q.current)
    };
    if loaded {
        if let Some(a) = &st.borrow().audio {
            a.toggle();
        }
    } else if let Some(i) = current {
        play_at(st, i);
    }
}

/// The text's font. Arabic: the first of [`rymplayer::i18n::ARABIC_FONTS`] the computer has, so
/// its letters join cleanly. Otherwise on Windows its own Segoe UI (made for screens), sharper
/// than the bundled Roboto at small sizes; elsewhere Roboto stays.
pub(super) fn windows_font<C: slint::ComponentHandle>(ui: &C)
where
    for<'a> Ui<'a>: slint::Global<'a, C>,
{
    if rymplayer::i18n::is_arabic()
        && let Some(f) = rymplayer::i18n::arabic_font()
    {
        ui.global::<Ui>().set_font(f.into());
        return;
    }
    if cfg!(windows) && std::path::Path::new(&std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into())).join("Fonts").join("segoeui.ttf").exists() {
        ui.global::<Ui>().set_font("Segoe UI".into());
    }
}

/// RyM AI: Up next got songs; it's put in order once the playing song has played 25 seconds
/// (not while skipping through), unless enough of the coming songs were ordered already.
pub(super) fn want_ai_order(st: &Shared) {
    if rymplayer::ai::wants("up-next") && rymplayer::ai::settings().is_some() {
        st.borrow_mut().ai_order_due = true;
    }
}

/// How long the playing song plays before Up next is put in order.
pub(super) const AI_ORDER_AFTER: f32 = 25.0;

/// The next 10 to 15 coming songs in the AI's order, in one question (from the tick, when the
/// song has played 25 seconds). Not asked while 3 or more of the coming songs were ordered before.
pub(super) fn ask_ai_order(st: &Shared) {
    let (settings, now, recent, coming) = {
        let mut s = st.borrow_mut();
        s.ai_order_due = false;
        let Some(settings) = rymplayer::ai::settings() else { return };
        let Some(current) = s.q.current else { return };
        let Some(now) = s.q.now().cloned() else { return };
        // After the next song (it may be loading already): that's what can be moved.
        let start = (current + 2).min(s.q.songs.len());
        let ordered_left = s.q.songs[start..].iter().filter(|t| s.ai_ordered.contains(&t.video_id)).count();
        if ordered_left >= 3 {
            return;
        }
        let coming: Vec<Track> = s.q.songs[start..].iter().take(rymplayer::ai::ORDER_BATCH).cloned().collect();
        if coming.len() < 3 {
            return;
        }
        let recent: Vec<Track> = s.q.songs[..current.min(s.q.songs.len())].iter().rev().take(8).cloned().collect();
        (settings, now, recent, coming)
    };
    post(async move {
        let seed = now.video_id.clone();
        Ev::AiOrder(seed, rymplayer::ai::order(&settings, &now, &recent, &coming).await)
    });
}

thread_local! {
    /// Windows took its glass backdrop (DWM said yes).
    pub(super) static SEE_THROUGH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// "Only this kind" clicks: For you is made again after the last one.
    pub(super) static KIND_CLICK: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    /// Songs that couldn't be played one after another (skipped on their own up to three).
    pub(super) static FAILED_IN_ROW: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

pub(super) fn skip(st: &Shared) {
    let (current, len, all) = {
        let s = st.borrow();
        (s.q.current, s.q.songs.len(), s.repeat_all)
    };
    match current {
        Some(i) if i + 1 < len => play_at(st, i + 1),
        // Repeat all: from the top again.
        Some(_) if all && len > 0 => play_at(st, 0),
        Some(_) => continue_with_radio(st),
        None => {}
    }
}

/// Previous: back to the start after the first 3 seconds; before that (or twice in a row), the
/// song before.
pub(super) fn previous(st: &Shared) {
    let (current, pos, again) = {
        let mut s = st.borrow_mut();
        let again = s.last_prev.elapsed() < Duration::from_millis(1500);
        s.last_prev = Instant::now();
        (s.q.current, s.audio.as_ref().filter(|a| a.is_loaded()).map_or(0.0, Audio::position), again)
    };
    match current {
        Some(i) if (pos < 3.0 || again) && i > 0 => play_at(st, i - 1),
        Some(_) => {
            if let Some(a) = &st.borrow().audio {
                a.seek(0.0);
            }
            // Back to its start by hand: a sign it's loved (RaM points).
            let now = st.borrow().q.now().cloned();
            if let Some(t) = now.filter(|_| pos >= 3.0) {
                rymplayer::ram_points::loved(t, rymplayer::ram_points::Love::BackToStart);
            }
        }
        None => {}
    }
}

pub(super) fn continue_with_radio(st: &Shared) {
    let (api, t) = {
        let s = st.borrow();
        (s.api.clone(), s.q.now().cloned())
    };
    let (Some(api), Some(t)) = (api, t) else { return };
    if rymplayer::local::is_local(&t.video_id) {
        return;
    }
    {
        let mut s = st.borrow_mut();
        if s.radio_pending {
            return;
        }
        s.radio_pending = true;
    }
    post(async move { Ev::Radio(rymplayer::radio::with_artist(api, t).await) });
}

pub(super) fn save_session(st: &Shared) {
    let Ok(mut s) = st.try_borrow_mut() else { return };
    let pos = match s.audio.as_ref().filter(|a| a.is_loaded()) {
        Some(a) => a.position(),
        None => s.resume_at.as_ref().map_or(0.0, |r| r.1),
    };
    let volume = s.ui.upgrade().map_or(0.8, |ui| ui.global::<App>().get_volume());
    let key = (s.q.now().map(|t| t.video_id.clone()).unwrap_or_default(), pos as u32, (volume * 100.0) as u32, s.q.songs.len());
    if s.session_key.as_ref() == Some(&key) {
        return;
    }
    s.session_key = Some(key);
    rymplayer::session::save(&rymplayer::session::Session::new(&s.q, pos, volume));
}

pub(super) fn tick(st: &Shared) {
    let started = Instant::now();
    // The sound moved to another output device: its own EQ comes back.
    let moved = {
        let mut s = st.borrow_mut();
        let s = &mut *s;
        let moved = s.device_eq.check(&mut s.config);
        if moved {
            rymplayer::fx::set(s.config.fx());
            s.config.save();
        }
        moved
    };
    if moved {
        fill_settings(st);
    }
    slow("device eq", started);
    type Step = (&'static str, fn(&Shared));
    let steps: [Step; 11] = [
        ("watch output", watch_output),
        ("screen saver", screen_saver),
        ("focus", focus_tick),
        ("preview", preview_tick),
        ("media", media_sync),
        ("mini", mini_sync),
        ("desk", desk_sync),
        ("extras", extras),
        ("reset", scheduled_reset),
        ("animations", animations),
        ("feel", feel_tick),
    ];
    for (what, step) in steps {
        let at = Instant::now();
        step(st);
        slow(what, at);
    }
    let rest = Instant::now();
    tick_rest(st);
    slow("tick", rest);
}

/// The playing song's feel (tempo, energy, bass), measured once some 40 s in from what Automix
/// hears, and kept for Up next's order.
pub(super) fn feel_tick(st: &Shared) {
    let s = st.borrow();
    let Some(t) = s.q.now() else { return };
    let Some(a) = s.audio.as_ref() else { return };
    if !a.is_playing() || a.position() < 40.0 || rymplayer::feel::known(&t.video_id) {
        return;
    }
    if let Some(f) = rymplayer::feel::measure(&a.loudness(30.0), a.bands()) {
        rymplayer::feel::learn(&t.video_id, f);
    }
}

pub(super) fn tick_rest(st: &Shared) {
    let mut s = st.borrow_mut();
    let Some((pos, dur, loaded, playing, finished)) = s.audio.as_ref().map(|a| (a.position(), a.duration().unwrap_or(0.0), a.is_loaded(), a.is_playing(), a.finished())) else { return };
    // The lyrics' place: the song's second plus this song's own shift (see `lyrics_offset`).
    let lpos = pos + s.q.now().map_or(0.0, |t| rymplayer::lyrics_offset::get(&t.video_id));
    if let Some(a) = &mut s.audio {
        a.tick();
    }
    // A long talk keeps where it is (every 10 s).
    if loaded && let Some(t) = s.q.now() {
        rymplayer::talk_place::note(&t.video_id, pos, dur);
    }
    let since = s.listened_at.elapsed();
    s.listened_at = Instant::now();
    if playing && let Some(t) = s.q.now() {
        rymplayer::stats::listened(t, since.as_millis().min(1000) as u64);
    }
    if s.stats_written.elapsed() > Duration::from_secs(60) {
        s.stats_written = Instant::now();
        rymplayer::stats::flush();
        drop(s);
        save_session(st);
        s = st.borrow_mut();
    }
    if s.loading {
        return;
    }
    if s.ai_order_due && playing && pos >= AI_ORDER_AFTER {
        drop(s);
        ask_ai_order(st);
        s = st.borrow_mut();
    }
    // Discord: told when the song, play/pause or the position (a seek) changes.
    if s.config.discord && !s.config.discord_app_id.is_empty() && let Some(t) = s.q.now().cloned() {
        let expected = s.discord_sent.as_ref().map(|(_, was, at, when)| at + if *was { when.elapsed().as_secs_f32() } else { 0.0 });
        let changed = s.discord_sent.as_ref().is_none_or(|(id, was, ..)| *id != t.video_id || *was != playing) || expected.is_some_and(|e| (e - pos).abs() > 3.0);
        if changed && loaded {
            s.discord_sent = Some((t.video_id.clone(), playing, pos, Instant::now()));
            let cover = t.thumb.as_ref().map(|u| rymplayer::api::thumb_sized(u, 512));
            rymplayer::discord::show(&s.config.discord_app_id, rymplayer::discord::Show::Song { video_id: t.video_id.clone(), title: t.title.clone(), artist: t.artist.clone(), cover, at: pos, length: dur, paused: !playing });
        }
    }
    // Crossfade, or Smart Automix: the next song starts before this one ends.
    let automix = s.config.automix;
    let fade_secs = if automix { rymplayer::automix::mix_secs(s.config.crossfade) } else { s.config.crossfade as f32 };
    let next_index = s.q.current.map(|c| c + 1).filter(|n| *n < s.q.songs.len());
    let lead = if automix { rymplayer::automix::LOAD_LEAD } else { 0.0 };
    let due = pos >= dur - fade_secs - lead || (automix && pos >= dur - rymplayer::automix::WINDOW_SECS && s.audio.as_ref().is_some_and(|a| a.faded_out()));
    if fade_secs > 0.0
        && playing
        && !s.repeat_one
        && dur > fade_secs + 10.0
        && due
        && s.crossfade_for != s.request_id
        && let Some(n) = next_index
        && rymplayer::ram_points::blends(s.q.now(), s.q.songs.get(n))
    {
        s.crossfade_for = s.request_id;
        s.crossfade_next = true;
        drop(s);
        log(&format!("mix into the next at {pos:.1} of {dur:.1}"));
        play_at(st, n);
        return;
    }
    // Gapless (no crossfade): the next song, already downloaded, waits to start on the very frame
    // this one ends.
    if fade_secs == 0.0
        && s.config.gapless
        && playing
        && !s.repeat_one
        && dur > 10.0
        && pos >= dur - 1.5
        && s.crossfade_for != s.request_id
        && let Some(n) = next_index
        && s.q.songs.get(n).is_some_and(|t| stream::cached(&t.video_id).is_some())
    {
        s.crossfade_for = s.request_id;
        s.gapless_next = true;
        drop(s);
        play_at(st, n);
        return;
    }
    // SponsorBlock: a non-music part (an intro, a talk) is jumped over.
    let now_id = s.q.now().map(|t| t.video_id.clone()).unwrap_or_default();
    let sponsor = s.config.sponsorblock;
    if playing && let Some(to) = s.non_music.jump(&now_id, pos, sponsor) {
        if let Some(a) = &s.audio {
            a.seek(to);
        }
        drop(s);
        toast(st, tr("Skipped a part that isn't music (SponsorBlock)"));
        return;
    }
    // Nobody sees the window: only the end of the song is looked at below; what it showed is
    // forgotten, so all of it is told again when it comes back.
    if unseen(s.ui.upgrade().as_ref()) {
        s.shown = (!playing, u32::MAX, u32::MAX, -2);
    } else {
    // The window is told only what changed.
    let sec = pos as u32;
    let line = s.lyrics.as_ref().and_then(|l| rymplayer::lyrics::current_line(&l.synced, lpos)).map_or(-1, |l| l as i32);
    let old = s.shown;
    s.shown = (playing, sec, dur as u32, line);
    let synced = s.lyrics.as_ref().is_some_and(|l| !l.synced.is_empty());
    if line != old.3 && synced {
        for i in 0..s.m.lyrics.row_count() {
            if let Some(mut row) = s.m.lyrics.row_data(i) {
                let state = match (i as i32).cmp(&line) {
                    std::cmp::Ordering::Less => 2,
                    std::cmp::Ordering::Equal => 1,
                    std::cmp::Ordering::Greater => 0,
                };
                if row.state != state {
                    row.state = state;
                    s.m.lyrics.set_row_data(i, row);
                }
            }
        }
    }
    // Word by word: the sung line's sung part and what's left (sources with word times).
    if synced && line >= 0 {
        let i = line as usize;
        let split = s.lyrics.as_ref().and_then(|l| {
            let words = l.words.get(i).filter(|w| !w.is_empty())?;
            let end = l.synced.get(i + 1).map_or(words.last().map_or(lpos, |w| w.0) + 3.0, |n| n.0);
            Some(rymplayer::lyrics::sung_split(words, end, lpos))
        });
        if let Some((sung, left)) = split
            && let Some(mut row) = s.m.lyrics.row_data(i)
            && (row.sung.as_str() != sung || row.left.as_str() != left)
        {
            row.sung = sung.into();
            row.left = left.into();
            s.m.lyrics.set_row_data(i, row);
        }
    }
    if let Some(ui) = s.ui.upgrade() {
        let a = ui.global::<App>();
        a.set_position(pos);
        if old.0 != playing {
            a.set_playing(playing);
        }
        if old.1 != sec {
            a.set_pos_text(fmt_time(pos).into());
        }
        if loaded && dur > 0.0 && old.2 != dur as u32 {
            a.set_duration(dur);
            a.set_len_text(fmt_time(dur).into());
        }
        if line != old.3 {
            a.set_lyric_line(line);
        }
    }
    }
    if loaded && finished && s.q.current.is_some() && s.ended_for != s.request_id {
        s.ended_for = s.request_id;
        let again = s.repeat_one;
        if let Some(a) = &mut s.audio {
            a.stop();
        }
        let current = s.q.current;
        drop(s);
        log(&format!("ended at {pos:.1} of {dur:.1}"));
        match (again, current) {
            (true, Some(i)) => play_at(st, i),
            _ => skip(st),
        }
    }
}

/// Each tick: the sleep timer, the alarm, the moving wave, the karaoke, the floating lyrics,
/// Last.fm, and what the phones are told.
pub(super) fn extras(st: &Shared) {
    let Ok(mut s) = st.try_borrow_mut() else { return };
    let Some((pos, dur, playing, loaded)) = s.audio.as_ref().map(|a| (a.position(), a.duration().unwrap_or(0.0), a.is_playing(), a.is_loaded())) else { return };
    let lpos = pos + s.q.now().map_or(0.0, |t| rymplayer::lyrics_offset::get(&t.video_id));
    let ui = s.ui.upgrade();
    // Sleep timer: the last 10 seconds fade out, then the music stops.
    if let Some(sleep) = s.sleep {
        let left = match sleep {
            Sleep::At(when) => when.saturating_duration_since(Instant::now()).as_secs_f32(),
            Sleep::EndOfSong if dur > 0.0 => dur - pos,
            Sleep::EndOfSong => f32::MAX,
        };
        if playing && left < 10.0
            && let Some(a) = &s.audio
        {
            a.set_fade((left / 10.0).clamp(0.0, 1.0));
            if left <= 0.25 {
                a.pause();
                a.set_fade(1.0);
                s.sleep = None;
            }
        }
        let text = match s.sleep {
            None => String::new(),
            Some(Sleep::EndOfSong) => tr("Stops at the end of this song").into(),
            Some(Sleep::At(_)) => format!("{} {}", tr("Stops in"), fmt_time(left)),
        };
        if let Some(ui) = &ui {
            ui.global::<App>().set_sleep_text(text.into());
        }
    } else if let Some(ui) = &ui
        && !ui.global::<App>().get_sleep_text().is_empty()
    {
        ui.global::<App>().set_sleep_text(SharedString::new());
    }
    // The alarm: once a day at its time.
    if core::alarm_rings(&mut s.config) {
        drop(s);
        ring_alarm(st);
        return;
    }
    // The moving wave: the last second's loudness, one bar per 20 ms.
    let id = s.q.now().map(|t| t.video_id.clone()).unwrap_or_default();
    let away = unseen(ui.as_ref());
    if away {
        // Nothing of the window moves.
    } else if s.config.visualizer && playing {
        let loud = s.audio.as_ref().map(|a| a.loudness(1.02)).unwrap_or_default();
        if loud.len() >= 102 {
            let bars: Vec<f32> = loud.chunks(2).map(|c| (c[0] + c.get(1).copied().unwrap_or(c[0])) / 2.0).collect();
            let top = bars.iter().copied().fold(0.0f32, f32::max);
            s.wave_peak = (s.wave_peak * 0.97).max(top).max(0.02);
            let peak = s.wave_peak;
            let wave: Vec<f32> = bars.iter().take(51).map(|b| (b / peak).sqrt().clamp(0.08, 1.0)).collect();
            if let Some(ui) = &ui {
                // The same bars changed in place (a new list each tick made them all again).
                let model = ui.global::<App>().get_wave();
                if s.wave_live && model.row_count() == wave.len() {
                    for (i, h) in wave.into_iter().enumerate() {
                        model.set_row_data(i, h);
                    }
                } else {
                    ui.global::<App>().set_wave(ModelRc::from(Rc::new(VecModel::from(wave))));
                }
            }
            s.wave_live = true;
        }
    } else if s.wave_live {
        s.wave_live = false;
        if let Some(ui) = &ui {
            ui.global::<App>().set_wave(ModelRc::from(Rc::new(VecModel::from(wave_for(&id)))));
        }
    }
    // Liquid Aurora pulses with the bass; the needle meters follow left and right.
    if let Some(ui) = ui.as_ref().filter(|_| !away) {
        let theme = ui.global::<Theme>();
        let clock = s.clock_every.is_some();
        // The heartbeat (Remorse) beats with the bass like Liquid Aurora.
        let (aurora, vu) = (theme.get_aurora() || theme.get_heartbeat() || theme.get_falling(), theme.get_vu());
        if (aurora || vu) && !s.config.less_motion {
            let (bass, left, right) = if playing { s.audio.as_ref().map(Audio::bands).unwrap_or_default() } else { (0.0, 0.0, 0.0) };
            if aurora {
                s.bass_peak = (s.bass_peak * 0.995).max(bass).max(0.01);
                s.energy_to = (bass / s.bass_peak).powf(1.5).clamp(0.0, 1.0);
            }
            s.bass_now = (bass / s.bass_peak.max(0.01)).clamp(0.0, 1.0);
            if vu {
                let level = |x: f32| ((20.0 * x.max(1e-5).log10() + 30.0) / 30.0).clamp(0.0, 1.0);
                s.vu_to = (level(left), level(right));
            }
            // No clock (paused, battery saver): straight there, once.
            if !clock {
                if aurora && s.energy != s.energy_to {
                    s.energy = s.energy_to;
                    theme.set_energy(s.energy);
                }
                if vu && s.vu != s.vu_to {
                    s.vu = s.vu_to;
                    theme.set_vu_l(s.vu.0);
                    theme.set_vu_r(s.vu.1);
                }
            }
        }
    }
    // The karaoke and the floating lyrics: the sung line, how far into it, and the next one.
    if let Some(l) = s.lyrics.as_ref().filter(|l| !l.synced.is_empty()) {
        let line = rymplayer::lyrics::current_line(&l.synced, lpos);
        if let (Some(i), Some(ui), false) = (line, &ui, away) {
            let start = l.synced[i].0;
            let end = l.synced.get(i + 1).map_or(start + 5.0, |n| n.0);
            ui.global::<App>().set_line_progress(((lpos - start) / (end - start).max(0.3)).clamp(0.0, 1.0));
        }
        let now_line = line.and_then(|i| l.synced.get(i)).map_or("♪".to_string(), |x| if x.1.is_empty() { "♪".into() } else { x.1.clone() });
        let next_line = l.synced.get(line.map_or(0, |i| i + 1)).map(|x| x.1.clone()).unwrap_or_default();
        let shown = (now_line, next_line);
        if s.float_shown != shown {
            if let Some(f) = &s.float {
                f.set_now(shown.0.clone().into());
                f.set_next(shown.1.clone().into());
            }
            s.float_shown = shown;
        }
    }
    // Last.fm: once half the song (or 4 minutes) played.
    let now = s.q.now().cloned();
    if playing && let Some(send) = { let cfg = s.config.clone(); s.scrobbler.heard(now.as_ref(), 0.1, dur, &cfg) } {
        post(async move {
            send.await;
            Ev::Done
        });
    }
    // What the phones are told.
    let volume = s.audio.as_ref().map_or(0.8, Audio::volume);
    if let Ok(mut p) = s.link.lock() {
        p.playing = playing && loaded;
        p.position = pos;
        p.since = Some(Instant::now());
        p.duration = dur;
        p.volume = volume;
        p.remote = s.config.remote_control;
    }
}

/// When the app opens: the player script and its solver made ready, yt-dlp's versions looked at
/// (and yt-dlp updated if a week went by), and the downloaded songs kept under their limit.
pub(super) fn background_upkeep(st: &Shared) {
    post(async {
        rymplayer::innertube::warm_up().await;
        Ev::Done
    });
    let (auto, last, nightly, limit) = {
        let s = st.borrow();
        (s.config.ytdlp_auto_update, s.config.ytdlp_updated_at, s.config.ytdlp_nightly, s.config.cache_limit_gb)
    };
    let now = rymplayer::updates::now();
    if auto && rymplayer::ytdlp::update_due(last, now) {
        {
            let mut s = st.borrow_mut();
            s.config.ytdlp_updated_at = now;
            s.config.save();
        }
        post(async move {
            let r = rymplayer::ytdlp::update(nightly).await;
            log(&format!("yt-dlp weekly update: {}", r.as_ref().map_or_else(|e| e.to_string(), |t| t.clone())));
            Ev::YtDlpStatus(rymplayer::ytdlp::status().await)
        });
    } else {
        post(async { Ev::YtDlpStatus(rymplayer::ytdlp::status().await) });
    }
    // ytmusicapi: started (and installed with pip the first time) now, so the first search is quick.
    if rymplayer::ytmusicapi::engine() != rymplayer::ytmusicapi::Engine::Builtin {
        post(async { Ev::ParsersStatus(rymplayer::ytmusicapi::status().await) });
    }
    trim_cache(limit, String::new());
    // The last run crashed: the report is offered (the box shows what would be sent).
    if let Some(report) = rymplayer::crash::pending() {
        ask_text(st, "crash", tr("RyM closed unexpectedly last time"), tr("OK opens a GitHub issue with this report filled in, and you send it yourself. It's also copied: no GitHub account? Paste it to us anywhere. Nothing is sent otherwise."));
        with_app(st, |a| a.set_prompt_text(report.into()));
    }
}

/// Downloaded songs over the limit go (off the window's thread).
pub(super) fn trim_cache(limit_gb: u32, keep: String) {
    if limit_gb == 0 {
        return;
    }
    post(async move {
        let freed = tokio::task::spawn_blocking(move || stream::trim_cache(limit_gb, &keep)).await.unwrap_or(0);
        if freed > 0 {
            log(&format!("cache: {} MB freed", freed / (1024 * 1024)));
        }
        Ev::Done
    });
}

/// The phone's remote.
pub(super) fn remote(st: &Shared, what: &str, value: f32) {
    if !st.borrow().config.remote_control {
        return;
    }
    let playing = st.borrow().audio.as_ref().is_some_and(Audio::is_playing);
    match what {
        "toggle" => toggle_playback(st),
        "play" if !playing => toggle_playback(st),
        "pause" if playing => toggle_playback(st),
        "next" => {
            log("next: remote control");
            skip(st)
        }
        "prev" => previous(st),
        "seek" => {
            if let Some(a) = &st.borrow().audio {
                a.seek(value.max(0.0));
            }
        }
        "volume" => {
            let v = value.clamp(0.0, 1.0);
            if let Some(a) = &st.borrow().audio {
                a.set_volume(v);
            }
            with_app(st, |a| a.set_volume(v));
        }
        _ => {}
    }
}

/// The alarm rings: what was playing goes on, else the liked songs (shuffled), else home's songs.
pub(super) fn ring_alarm(st: &Shared) {
    toast(st, tr("Alarm"));
    let (loaded, playing, current) = {
        let s = st.borrow();
        (s.audio.as_ref().is_some_and(Audio::is_loaded), s.audio.as_ref().is_some_and(Audio::is_playing), s.q.current)
    };
    if playing {
        return;
    }
    if loaded || current.is_some() {
        toggle_playback(st);
        return;
    }
    let mut songs: Vec<Track> = st.borrow().liked_tracks.clone();
    if songs.is_empty() {
        songs = st.borrow().home.iter().filter(|t| t.link.is_none()).cloned().collect();
    }
    play_list(st, core::shuffled(songs), 0);
}

/// The floating lyrics window, on or off.
pub(super) fn show_float(st: &Shared, on: bool) {
    if !on {
        let old = st.borrow_mut().float.take();
        if let Some(w) = old {
            let _ = w.hide();
        }
        return;
    }
    if st.borrow().float.is_some() {
        return;
    }
    let Ok(w) = FloatWindow::new() else { return };
    windows_font(&w);
    {
        let st = st.clone();
        w.on_hide_float(move || {
            let st = st.clone();
            slint::Timer::single_shot(Duration::ZERO, move || set_toggle(&st, "float", false));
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
    let accent = st.borrow().ui.upgrade().map(|ui| ui.global::<Theme>().get_accent());
    if let Some(c) = accent {
        w.set_accent(c);
    }
    w.set_now("♪".into());
    let _ = w.show();
    let mut s = st.borrow_mut();
    s.float_shown = (String::new(), String::new());
    s.float = Some(w);
}

/// The icons that come with RyM (Settings > App icon): their name in the settings and picture.
pub(super) const APP_ICONS: [(&str, &str, &[u8]); 3] = [
    ("freak", "Freak", include_bytes!("../../../assets/icons/rym-slint.png")),
    ("pear", "Pear", include_bytes!("../../../assets/icons/rym-pear.png")),
    ("logo", "RyM logo", include_bytes!("../../../assets/icons/rym-logo.png")),
];

/// The icon saved in the settings: one of [`APP_ICONS`] by its id, or a picture's path (None:
/// the first, Freak).
pub(super) fn icon_slot(saved: Option<&str>) -> Option<usize> {
    match saved {
        None => Some(0),
        Some(s) => APP_ICONS.iter().position(|i| i.0 == s),
    }
}

/// The window's icon (the taskbar shows it too): one of RyM's ([`APP_ICONS`] by id; None: Freak)
/// or a picture's path. False when the picture can't be read.
pub(super) fn set_app_icon(ui: &AppWindow, choice: Option<&str>) -> bool {
    use slint::winit_030::WinitWindowAccessor;
    let img = match icon_slot(choice) {
        Some(i) => image::load_from_memory(APP_ICONS[i].2).ok(),
        None => image::open(choice.unwrap_or_default()).ok(),
    };
    let Some(img) = img else { return false };
    let img = img.resize_to_fill(256, 256, image::imageops::FilterType::Lanczos3).to_rgba8();
    let (w, h) = img.dimensions();
    // The same picture as the logo in the layouts' bars.
    ui.global::<App>().set_app_icon(slint::Image::from_rgba8(slint::SharedPixelBuffer::clone_from_slice(img.as_raw(), w, h)));
    let Ok(icon) = slint::winit_030::winit::window::Icon::from_rgba(img.into_raw(), w, h) else { return false };
    ui.window().with_winit_window(|win| win.set_window_icon(Some(icon)));
    true
}

/// Windows: the icon picked goes into RyM's own .exe, so the program itself shows it everywhere
/// (no new shortcut). `picked`: just chosen; otherwise at start, it's written again only when the
/// .exe changed (an update brings the default icon back). A "RyM" shortcut on the desktop from
/// before follows it too.
pub(super) fn desktop_icon(choice: Option<&str>, picked: bool) {
    if !cfg!(windows) {
        return;
    }
    let choice = choice.map(str::to_string);
    std::thread::spawn(move || {
        let img = match icon_slot(choice.as_deref()) {
            Some(i) => image::load_from_memory(APP_ICONS[i].2).ok(),
            None => image::open(choice.as_deref().unwrap_or_default()).ok(),
        };
        let (Some(img), Some(dirs), Ok(exe)) = (img, directories::UserDirs::new(), std::env::current_exe()) else { return };
        let Some(desktop) = dirs.desktop_dir() else { return };
        // Which icon is in which .exe (path and size), so starting again doesn't rewrite it.
        let mark = rymplayer::data_dir().join("exe-icon");
        let key = |len: u64| format!("{}|{}|{len}", choice.as_deref().unwrap_or(APP_ICONS[0].0), exe.display());
        let had = std::fs::read_to_string(&mark).ok();
        let len = std::fs::metadata(&exe).map_or(0, |m| m.len());
        if picked || had.as_ref().is_some_and(|h| *h != key(len)) || (had.is_none() && choice.is_some()) {
            let pngs: Vec<(u32, Vec<u8>)> = [256u32, 64, 48, 32, 24, 16]
                .iter()
                .filter_map(|&n| {
                    let mut out = Vec::new();
                    let small = img.resize_to_fill(n, n, image::imageops::FilterType::Lanczos3);
                    small.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).ok()?;
                    Some((n, out))
                })
                .collect();
            match rymplayer::exe_icon::apply(&pngs) {
                Ok(()) => {
                    let len = std::fs::metadata(&exe).map_or(0, |m| m.len());
                    let _ = std::fs::write(&mark, key(len));
                }
                Err(e) => log(&format!("exe icon: {e}")),
            }
        }
        let link = desktop.join("RyM.lnk");
        if !link.exists() {
            return;
        }
        let img = img.resize_to_fill(256, 256, image::imageops::FilterType::Lanczos3);
        let dir = rymplayer::data_dir().join("icons");
        let _ = std::fs::create_dir_all(&dir);
        // Named after the picture itself: a new icon (or a cleaner drawing of the same one) is a
        // new file, so Explorer doesn't keep showing the old one from its cache.
        let name = format!("{:x}", img.as_bytes().iter().step_by(7).fold(0u64, |h, b| h.wrapping_mul(131).wrapping_add(*b as u64)));
        let ico = dir.join(format!("app-{name}.ico"));
        if img.save_with_format(&ico, image::ImageFormat::Ico).is_err() {
            return;
        }
        let q = |p: &std::path::Path| p.display().to_string().replace('\'', "''");
        let script = format!(
            "$s = (New-Object -ComObject WScript.Shell).CreateShortcut('{}'); $s.TargetPath = '{}'; $s.WorkingDirectory = '{}'; $s.IconLocation = '{},0'; $s.Description = 'RyM'; $s.Save()",
            q(&link),
            q(&exe),
            q(exe.parent().unwrap_or(std::path::Path::new("."))),
            q(&ico)
        );
        let mut cmd = std::process::Command::new("powershell");
        cmd.args(["-NoProfile", "-NonInteractive", "-Command", &script]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        match cmd.output() {
            Ok(o) if o.status.success() => {}
            Ok(o) => log(&format!("desktop icon: {}", String::from_utf8_lossy(&o.stderr).trim())),
            Err(e) => log(&format!("desktop icon: {e}")),
        }
    });
}

/// The desktop widget: Now playing and the songs after it, on the wallpaper (under every window,
/// out of the taskbar). Dragged anywhere (unless locked), where it was next time.
pub(super) fn show_desk(st: &Shared, on: bool) {
    if !on {
        let old = st.borrow_mut().desk.take();
        if let Some(w) = old {
            let p = w.window().position();
            st.borrow_mut().config.desk_place = Some((p.x, p.y));
            st.borrow().config.save();
            let _ = w.hide();
        }
        return;
    }
    if st.borrow().desk.is_some() {
        return;
    }
    let Ok(w) = DeskWindow::new() else { return };
    windows_font(&w);
    let (place, dim, locked) = {
        let c = &st.borrow().config;
        (c.desk_place, c.desk_dim, c.desk_locked)
    };
    w.set_dim(dim as i32);
    w.set_locked(locked);
    desk_look(&w, &st.borrow().config);
    {
        let st = st.clone();
        w.on_previous(move || with_app(&st, |a| a.invoke_previous()));
    }
    {
        let st = st.clone();
        w.on_next_song(move || with_app(&st, |a| a.invoke_next()));
    }
    {
        let weak = w.as_weak();
        let st = st.clone();
        w.on_drag(move |dx, dy| {
            if let Some(w) = weak.upgrade() {
                let p = w.window().position();
                let scale = w.window().scale_factor();
                let to = slint::PhysicalPosition::new(p.x + (dx * scale) as i32, p.y + (dy * scale) as i32);
                w.window().set_position(to);
                st.borrow_mut().config.desk_place = Some((to.x, to.y));
            }
        });
    }
    {
        let st = st.clone();
        w.on_close_widget(move || {
            let st = st.clone();
            slint::Timer::single_shot(Duration::ZERO, move || set_toggle(&st, "desk-widget", false));
        });
    }
    {
        let (st, weak) = (st.clone(), w.as_weak());
        w.on_brightness(move || {
            let dim = {
                let mut s = st.borrow_mut();
                s.config.desk_dim = (s.config.desk_dim + 1) % 3;
                s.config.save();
                s.config.desk_dim
            };
            if let Some(w) = weak.upgrade() {
                w.set_dim(dim as i32);
            }
        });
    }
    {
        let (st, weak) = (st.clone(), w.as_weak());
        w.on_lock(move || {
            let locked = {
                let mut s = st.borrow_mut();
                s.config.desk_locked = !s.config.desk_locked;
                s.config.save();
                s.config.desk_locked
            };
            if let Some(w) = weak.upgrade() {
                w.set_locked(locked);
            }
            toast(&st, tr(if locked { "Widget locked in place" } else { "Widget can be moved" }));
        });
    }
    {
        let st = st.clone();
        w.on_refresh(move || {
            // A new Up next from the playing song.
            let (seed, api) = {
                let s = st.borrow();
                (s.q.now().cloned(), s.api.clone())
            };
            if let (Some(seed), Some(api)) = (seed, api) {
                post(async move { Ev::NewDirection(core::new_direction(api, seed).await) });
            }
        });
    }
    {
        let st = st.clone();
        w.on_play_pause(move || with_app(&st, |a| a.invoke_toggle_play()));
    }
    let _ = w.show();
    {
        use slint::winit_030::WinitWindowAccessor;
        w.window().with_winit_window(|win| {
            // Under the other windows, like a part of the wallpaper, and not in the taskbar.
            win.set_window_level(slint::winit_030::winit::window::WindowLevel::AlwaysOnBottom);
            #[cfg(windows)]
            {
                use slint::winit_030::winit::platform::windows::WindowExtWindows;
                win.set_skip_taskbar(true);
            }
        });
    }
    match place {
        Some((x, y)) => w.window().set_position(slint::PhysicalPosition::new(x, y)),
        None => dock_desk(&w, &st.borrow().config.desk_side),
    }
    let mut s = st.borrow_mut();
    s.desk_shown.clear();
    s.desk = Some(w);
}

/// The widget's look from the settings: CD only or with the list, the CD's size, its side.
pub(super) fn desk_look(w: &DeskWindow, c: &rymplayer::config::Config) {
    w.set_cd_only(c.desk_cd_only);
    w.set_cd_size(c.desk_size.clamp(120, 480) as f32);
    w.set_on_left(c.desk_side == "left");
}

/// Puts the widget at the middle of the screen's right (or left) edge, whatever the screen's size.
pub(super) fn dock_desk(w: &DeskWindow, side: &str) {
    use slint::winit_030::WinitWindowAccessor;
    let screen = w.window().with_winit_window(|win| win.current_monitor().or_else(|| win.primary_monitor()).map(|m| (m.position().x, m.position().y, m.size().width as i32, m.size().height as i32)));
    let Some(Some((sx, sy, sw, sh))) = screen else { return };
    let size = w.window().size();
    let (ww, wh) = (size.width as i32, size.height as i32);
    let x = if side == "left" { sx + 12 } else { sx + sw - ww - 12 };
    w.window().set_position(slint::PhysicalPosition::new(x, sy + (sh - wh) / 2));
}

/// A widget setting changed: the new look, and back to its edge of the screen (after the window
/// takes its new size).
pub(super) fn desk_changed(st: &Shared) {
    let w = st.borrow().desk.as_ref().map(|w| w.as_weak());
    let Some(w) = w.and_then(|w| w.upgrade()) else { return };
    {
        let mut s = st.borrow_mut();
        s.config.desk_place = None;
        s.config.save();
    }
    desk_look(&w, &st.borrow().config);
    let side = st.borrow().config.desk_side.clone();
    let weak = w.as_weak();
    slint::Timer::single_shot(Duration::from_millis(120), move || {
        if let Some(w) = weak.upgrade() {
            dock_desk(&w, &side);
        }
    });
}

/// The widget shows the playing song and the next four (set only when they change).
pub(super) fn desk_sync(st: &Shared) {
    let Ok(mut s) = st.try_borrow_mut() else { return };
    let (Some(desk), Some(ui)) = (&s.desk, s.ui.upgrade()) else { return };
    let app = ui.global::<App>();
    if desk.get_playing() != app.get_playing() {
        desk.set_playing(app.get_playing());
    }
    let queue = app.get_queue();
    let next: Vec<Song> = (0..queue.row_count().min(4)).filter_map(|i| queue.row_data(i)).collect();
    let sign = format!("{}|{}|{}|{}", app.get_title(), empty(&app.get_cover()), next.iter().map(|n| n.title.as_str()).collect::<Vec<_>>().join("|"), next.iter().filter(|n| !empty(&n.cover)).count());
    if s.desk_shown == sign {
        return;
    }
    desk.set_song(if app.get_has_song() { app.get_title() } else { tr("Nothing playing").into() });
    desk.set_artist(app.get_artist());
    desk.set_cover(app.get_cover());
    desk.set_next(ModelRc::from(Rc::new(VecModel::from(next))));
    s.desk_shown = sign;
}
