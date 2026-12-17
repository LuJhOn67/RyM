//! Playback.

use super::*;

/// Plays `songs` from `i`. What was played stays above them, so Previous goes back to it.
pub(super) fn play_list(ui: &Shared, songs: &[Track], i: usize) {
    if songs.is_empty() {
        return;
    }
    song_page_on_play(ui);
    ui.borrow_mut().user_pick = true;
    let at = ui.borrow_mut().q.start(songs.to_vec(), i);
    play_at(ui, at);
}

/// One song, then YouTube Music's radio after it (Up next made for it); what was played stays above.
pub(super) fn play_with_radio(ui: &Shared, t: Track) {
    song_page_on_play(ui);
    ui.borrow_mut().user_pick = true;
    let at = ui.borrow_mut().q.start(vec![t], 0);
    play_at(ui, at);
    continue_with_radio(ui);
}

pub(super) fn play_next(ui: &Shared, t: Track) {
    let start = {
        let mut s = ui.borrow_mut();
        let idle = s.q.current.is_none();
        s.q.play_next(t);
        idle.then_some(s.q.current).flatten()
    };
    match start {
        Some(i) => play_at(ui, i),
        None => {
            toast(ui, tr("Plays next"));
            render_queue(ui);
        }
    }
}

/// Right after the playing song (after songs added before it), not at the end of the queue.
pub(super) fn add_to_queue(ui: &Shared, t: Track) {
    let start = {
        let mut s = ui.borrow_mut();
        s.q.add(t).then_some(s.q.current).flatten()
    };
    match start {
        Some(i) => play_at(ui, i),
        None => {
            toast(ui, tr("Added to the queue"));
            render_queue(ui);
        }
    }
}

pub(super) fn move_in_queue(ui: &Shared, from: usize, to: usize) {
    ui.borrow_mut().q.move_song(from, to);
    render_queue(ui);
}

/// Copies the song's link (with its name) and says so.
pub(super) fn share(ui: &Shared, t: &Track) {
    let text = format!("{} - {}\n{}", t.title, t.artist, rymplayer::queue::share_link(t));
    ui.borrow().w.window.clipboard().set_text(&text);
    toast(ui, tr("Link copied"));
}

/// The queue in the side panel: played songs dimmed, the playing one marked. A click plays a
/// song; holding a row for 2 s lifts it, and it can be dragged to another place.
/// Songs Up next lists after the playing one (a long queue costs hundreds of widgets otherwise).
pub(super) const QUEUE_SHOWN: usize = 40;

pub(super) fn render_queue(ui: &Shared) {
    // The phones are told the queue (songs only this PC can play left out).
    {
        let s = ui.borrow();
        if let Ok(mut p) = s.link.lock() {
            let current = s.q.current.unwrap_or(0);
            let kept: Vec<(usize, &Track)> = s.q.songs.iter().enumerate().filter(|(_, t)| !rymplayer::local::is_local(&t.video_id)).collect();
            p.current = kept.iter().position(|(i, _)| *i >= current).unwrap_or(0);
            p.songs = kept.into_iter().map(|(_, t)| t.clone()).collect();
        }
    }
    // Not on screen (the song's page shut, or the lyrics tab showing): built when it shows.
    {
        let mut s = ui.borrow_mut();
        let visible = side_shown(&s.w) && s.w.side.visible_child_name().as_deref() == Some("queue");
        if !visible {
            s.queue_dirty = true;
            return;
        }
        s.queue_dirty = false;
    }
    let mut wants = Wants::new();
    let (songs, current, qb) = {
        let s = ui.borrow();
        (s.q.songs.clone(), s.q.current, s.w.queue_box.clone())
    };
    clear(&qb);
    let first = current.unwrap_or(0);
    let last = (first + QUEUE_SHOWN).min(songs.len().saturating_sub(1));
    if songs.is_empty() {
        qb.append(&note(tr("Nothing playing")));
        return;
    }
    for (i, t) in songs.iter().enumerate() {
        // Up next starts at the playing song (the ones before it aren't listed), 40 after it.
        if current.is_some_and(|c| i < c) {
            continue;
        }
        if i > last {
            qb.append(&note(&format!("+{}", count(songs.len() - i, "more songs"))));
            break;
        }
        let row = gtk::Box::new(Orientation::Horizontal, 10);
        row.add_css_class("qrow");
        if Some(i) == current {
            row.add_css_class("now");
        } else if current.is_some_and(|c| i < c) {
            row.add_css_class("past");
        }
        let art = cover(&ui.borrow(), t.thumb.as_ref(), ROW_PX, 36, "cover", &mut wants);
        if Some(i) == current {
            // The playing one: a speaker over its cover.
            let marked = gtk::Overlay::new();
            marked.set_child(Some(&art));
            let speaker = gtk::Image::from_icon_name("audio-volume-high-symbolic");
            speaker.add_css_class("now-icon");
            marked.add_overlay(&speaker);
            row.append(&marked);
        } else {
            row.append(&art);
        }
        let names = gtk::Box::new(Orientation::Vertical, 1);
        names.set_valign(Align::Center);
        names.set_hexpand(true);
        names.append(&label(&t.title, &["title"]));
        names.append(&label(&t.artist, &["dim", "small"]));
        row.append(&names);
        if !t.duration.is_empty() {
            let d = label(&t.duration, &["dim", "small"]);
            d.set_valign(Align::Center);
            row.append(&d);
        }
        if Some(i) != current {
            let x = icon_button("window-close-symbolic", tr("Remove from queue"), &["dim"]);
            x.set_valign(Align::Center);
            let ui = ui.clone();
            x.connect_clicked(move |_| {
                ui.borrow_mut().q.remove(i);
                render_queue(&ui);
            });
            row.append(&x);
        }
        // A click plays it (not when the press was a 2 s hold).
        let click = gtk::GestureClick::new();
        {
            let ui = ui.clone();
            click.connect_pressed(move |_, _, _, _| ui.borrow_mut().held = false);
        }
        {
            let ui = ui.clone();
            click.connect_released(move |_, _, _, _| {
                if !std::mem::take(&mut ui.borrow_mut().held) {
                    play_at(&ui, i);
                }
            });
        }
        row.add_controller(click);
        // Holding 2 s lifts the row ("pops out"); letting go puts it down ("pops in").
        // GTK allows at most twice the system's long press (about 1 s): the second one is waited
        // for here, while the row is still held.
        let hold = gtk::GestureLongPress::new();
        hold.set_delay_factor(2.0);
        {
            let (ui, row) = (ui.clone(), row.clone());
            hold.connect_pressed(move |g, _, _| {
                let (ui, row, g) = (ui.clone(), row.clone(), g.downgrade());
                glib::timeout_add_local_once(Duration::from_millis(1000), move || {
                    if !g.upgrade().is_some_and(|g| g.is_active()) {
                        return;
                    }
                    let mut s = ui.borrow_mut();
                    s.armed = Some(i);
                    s.held = true;
                    row.add_css_class("lifted");
                });
            });
        }
        {
            let row = row.clone();
            hold.connect_end(move |_, _| row.remove_css_class("lifted"));
        }
        row.add_controller(hold);
        let drag = gtk::DragSource::new();
        drag.set_actions(gdk::DragAction::MOVE);
        {
            let ui = ui.clone();
            drag.connect_prepare(move |_, _, _| {
                (ui.borrow().armed == Some(i)).then(|| gdk::ContentProvider::for_value(&(i as u32).to_value()))
            });
        }
        {
            let (ui, row) = (ui.clone(), row.clone());
            drag.connect_drag_begin(move |src, _| {
                src.set_icon(Some(&gtk::WidgetPaintable::new(Some(&row))), 20, 20);
                let _ = &ui;
            });
        }
        {
            let (ui, row) = (ui.clone(), row.clone());
            drag.connect_drag_end(move |_, _, _| {
                ui.borrow_mut().armed = None;
                row.remove_css_class("lifted");
            });
        }
        row.add_controller(drag);
        let drop = gtk::DropTarget::new(u32::static_type(), gdk::DragAction::MOVE);
        {
            let row = row.clone();
            drop.connect_enter(move |_, _, _| {
                row.add_css_class("drop-here");
                gdk::DragAction::MOVE
            });
        }
        {
            let row = row.clone();
            drop.connect_leave(move |_| row.remove_css_class("drop-here"));
        }
        {
            let (ui, row) = (ui.clone(), row.clone());
            drop.connect_drop(move |_, value, _, _| {
                row.remove_css_class("drop-here");
                if let Ok(from) = value.get::<u32>() {
                    let ui = ui.clone();
                    // After the drag has finished with the old rows.
                    glib::idle_add_local_once(move || move_in_queue(&ui, from as usize, i));
                }
                true
            });
        }
        row.add_controller(drop);
        qb.append(&row);
    }
    want_covers(ui, wants);
}

/// The source pills: one per provider, the one shown lit, the ones that had nothing dimmed once
/// every source was asked; LRCLIB, when it has several versions, says which one shows.
pub(super) fn fill_pills(ui: &Shared) {
    use rymplayer::lyric_sources::{LRCLIB, PROVIDERS, provider};
    let now = now_playing(ui);
    let (pills, list, shown, looking) = {
        let s = ui.borrow();
        let list = s.alt_lyrics.as_ref().filter(|(id, _)| now.as_ref().is_some_and(|t| t.video_id == *id)).map(|(_, l)| l.clone());
        (s.w.pills.clone(), list, s.lyrics.clone(), s.sources_for.is_some())
    };
    clear(&pills);
    let active = shown.as_ref().map(provider);
    for p in PROVIDERS {
        let versions: Vec<&Lyrics> = list.iter().flatten().filter(|l| provider(l) == p).collect();
        let mut text = p.to_string();
        if p == LRCLIB && versions.len() > 1 && let Some(i) = shown.as_ref().and_then(|sh| versions.iter().position(|v| rymplayer::lyrics::same(v, sh))) {
            text = format!("{p} {}/{}", i + 1, versions.len());
        }
        let b = Button::with_label(&text);
        b.add_css_class("src");
        if active == Some(p) {
            b.add_css_class("on");
        }
        if let Some(first) = versions.first() {
            b.set_tooltip_text(Some(if first.synced.is_empty() { tr("not synced") } else { tr("synced") }));
        }
        // Every source asked and this one had nothing.
        b.set_sensitive(now.is_some() && (list.is_none() || !versions.is_empty()));
        let ui = ui.clone();
        b.connect_clicked(move |_| pick_source(&ui, p));
        pills.append(&b);
    }
    if looking {
        let spin = gtk::Spinner::new();
        spin.start();
        pills.append(&spin);
    }
}

/// A source pill: that provider's lyrics (its next version when it already shows); the sources
/// are looked up first when they aren't in yet.
/// Every source's lyrics for the playing song, asked as soon as its own lyrics are in, so the
/// source pills switch at once.
pub(super) fn prefetch_sources(ui: &Shared) {
    let Some(t) = now_playing(ui) else { return };
    {
        let mut s = ui.borrow_mut();
        let have = s.alt_lyrics.as_ref().is_some_and(|(id, _)| *id == t.video_id);
        if have || s.sources_for.as_deref() == Some(t.video_id.as_str()) {
            return;
        }
        s.sources_for = Some(t.video_id.clone());
    }
    let (api, shown) = (api_of(ui), ui.borrow().lyrics.clone());
    post(ui, async move {
        let list = rymplayer::lyrics::sources(api, t.clone(), shown).await;
        Ev::LyricsSources(t.video_id, list)
    });
    fill_pills(ui);
}

pub(super) fn pick_source(ui: &Shared, p: &'static str) {
    use rymplayer::lyric_sources::provider;
    let Some(t) = now_playing(ui) else { return };
    let list = ui.borrow().alt_lyrics.as_ref().filter(|(id, _)| *id == t.video_id).map(|(_, l)| l.clone());
    let Some(list) = list else {
        let ask = {
            let mut s = ui.borrow_mut();
            s.wanted_source = Some(p);
            let ask = s.sources_for.as_deref() != Some(t.video_id.as_str());
            s.sources_for = Some(t.video_id.clone());
            ask
        };
        if ask {
            let (api, shown) = (api_of(ui), ui.borrow().lyrics.clone());
            post(ui, async move {
                let list = rymplayer::lyrics::sources(api, t.clone(), shown).await;
                Ev::LyricsSources(t.video_id, list)
            });
        }
        fill_pills(ui);
        return;
    };
    let versions: Vec<Lyrics> = list.into_iter().filter(|l| provider(l) == p).collect();
    if versions.is_empty() {
        return;
    }
    let shown = ui.borrow().lyrics.clone();
    let at = shown.as_ref().and_then(|sh| versions.iter().position(|v| rymplayer::lyrics::same(v, sh)));
    let pick = versions[at.map_or(0, |i| (i + 1) % versions.len())].clone();
    let side = ui.borrow().w.side.clone();
    side.set_visible_child_name("lyrics");
    rymplayer::lyrics::choose(&t.video_id, &pick);
    show_lyrics(ui, Some(pick));
}

pub(super) fn download(ui: &Shared, t: Track) {
    rymplayer::ram_points::loved(t.clone(), rymplayer::ram_points::Love::Download);
    toast(ui, &format!("{} \"{}\"…", tr("Downloading"), iso(&t.title)));
    post(ui, async move { Ev::Downloaded(stream::save_to_music(&t.video_id, &t.artist, &t.title).await) });
}

pub(super) fn play_at(ui: &Shared, i: usize) {
    let mut wants = Wants::new();
    let (track, id, api, in_vlc) = {
        let mut s = ui.borrow_mut();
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
            spawn(&s, async move { Ev::NewDirection(core::new_direction(api, seed).await) });
        }
        rymplayer::ram_points::moved_on(left, track.clone(), manual);
        if manual {
            s.peers.played_here();
        }
        let sponsor = s.config.sponsorblock;
        if let Some(ask) = s.non_music.song(&track.video_id, sponsor) {
            spawn(&s, async move {
                let (v, parts) = ask.await;
                Ev::Segments(v, parts)
            });
        }
        s.request_id += 1;
        s.q.went_to(i);
        // The panel opens on the lyrics when a song starts (unless closed by hand).
        if !s.side_closed && !side_shown(&s.w) {
            s.w.side.set_visible_child_name("lyrics");
            show_side(&s.w, true);
        }
        s.played.insert(track.video_id.clone());
        rymplayer::recent::played(&track);
        s.wanted_source = None;
        // Another song than the one left off last time: that one's second no longer counts.
        if s.resume_at.as_ref().is_some_and(|(id, _)| *id != track.video_id) {
            s.resume_at = None;
        }
        s.loading = true;
        s.lyrics = None;
        s.lyric_line = None;
        // A crossfade keeps the old song playing while the new one loads.
        if !s.crossfade_next
            && let Some(a) = &mut s.audio
        {
            a.stop();
        }
        s.w.bar_title.set_text(&track.title);
        s.w.bar_artist.set_text(&track.artist);
        s.w.play.set_icon_name("content-loading-symbolic");
        s.shown_playing = None;
        s.shown_len = 0.0;
        s.shown_pos = None;
        s.shown_slider = -1.0;
        s.w.progress.set_value(0.0);
        s.w.pos.set_text("0:00");
        s.w.len.set_text(if track.duration.is_empty() { "0:00" } else { &track.duration });
        s.w.window.set_title(Some(&format!("{} · {} — RyM", track.title, track.artist)));
        show_cover(&s, &track, &mut wants);
        for (vid, b) in &s.rows {
            if let Some(b) = b.upgrade() {
                if *vid == track.video_id {
                    b.add_css_class("playing");
                } else {
                    b.remove_css_class("playing");
                }
            }
        }
        clear(&s.w.lyrics_box);
        s.w.lyrics_box.append(&label(tr("Looking for lyrics…"), &["lyrics-note"]));
        s.alt_lyrics = None;
        let in_vlc = s.config.play_in_vlc && vlc::find().is_some();
        if !in_vlc {
            vlc::stop(&mut s.vlc);
        }
        (track, s.request_id, s.api.clone(), in_vlc)
    };
    want_covers(ui, wants);
    refresh_hearts(ui);
    render_queue(ui);
    save_session(ui);
    let due = {
        let mut s = ui.borrow_mut();
        s.songs_since_cleanup += 1;
        s.songs_since_cleanup >= 5
    };
    if due {
        let ui = ui.clone();
        glib::idle_add_local_once(move || clean_up_memory(&ui, "5 songs"));
    }

    log(&format!("play {} ({}){}", track.title, track.video_id, if in_vlc { " in VLC" } else { "" }));
    {
        let (vid, thumb) = (track.video_id.clone(), track.thumb.clone());
        post(ui, async move { Ev::LyricsBg(vid, rymplayer::colors::for_cover(thumb).await) });
    }
    ui.borrow_mut().play_asked = Instant::now();
    let vid = track.video_id.clone();
    if in_vlc {
        post(ui, async move { Ev::InVlc(id, stream::link(&vid).await) });
    } else {
        // FLAC first when "Prefer lossless" is on and the Internet Archive has the song.
        let song = track.clone();
        post(ui, async move { Ev::Fetched(id, stream::open_track(song).await) });
    }
    if let Some(api) = api.clone() {
        // Tells YouTube Music it was played (history, recommendations); nothing waits for it.
        let vid = track.video_id.clone();
        post(ui, async move {
            let _ = api.report_play(vid).await;
            Ev::Done
        });
    }
    post(ui, async move {
        let vid = track.video_id.clone();
        Ev::Lyrics(vid, rymplayer::lyrics::for_track(api, track).await)
    });
}

/// The next song (and its lyrics) download while this one plays.
pub(super) fn prefetch_next(ui: &Shared) {
    let (next, api) = {
        let s = ui.borrow();
        (s.q.current.and_then(|i| s.q.songs.get(i + 1)).cloned(), s.api.clone())
    };
    if let Some(t) = next.clone() {
        post(ui, async move {
            rymplayer::lyrics::prefetch(api, t).await;
            Ev::Done
        });
    }
    if let Some(id) = next.map(|t| t.video_id).filter(|id| stream::cached(id).is_none()) {
        post(ui, async move {
            let _ = stream::fetch(id).await;
            Ev::Done
        });
    }
}

/// The playing song's id, from the state already borrowed.
pub(super) fn now_playing_of(s: &Ui) -> String {
    s.q.now().map(|t| t.video_id.clone()).unwrap_or_default()
}

/// The alarm rings: what was playing goes on, else the liked songs (shuffled).
pub(super) fn ring_alarm(ui: &Shared) {
    toast(ui, tr("Alarm"));
    let (loaded, playing, current) = {
        let s = ui.borrow();
        (s.audio.as_ref().is_some_and(Audio::is_loaded), s.audio.as_ref().is_some_and(Audio::is_playing), s.q.current)
    };
    if playing {
        return;
    }
    if loaded || current.is_some() {
        toggle_playback(ui);
        return;
    }
    let songs = core::shuffled(ui.borrow().liked_tracks.clone());
    if !songs.is_empty() {
        play_list(ui, &songs, 0);
    }
}

pub(super) fn toggle_playback(ui: &Shared) {
    let (loaded, current) = {
        let s = ui.borrow();
        (s.audio.as_ref().is_some_and(Audio::is_loaded), s.q.current)
    };
    if loaded {
        if let Some(a) = &ui.borrow().audio {
            a.toggle();
        }
    } else if let Some(i) = current {
        play_at(ui, i);
    } else {
        let songs: Vec<Track> = {
            let s = ui.borrow();
            let list = if s.page == Page::Home { &s.home } else { &s.tracks };
            list.iter().filter(|t| t.link.is_none()).cloned().collect()
        };
        play_list(ui, &songs, 0);
    }
}

pub(super) fn skip(ui: &Shared) {
    let (current, len) = {
        let s = ui.borrow();
        (s.q.current, s.q.songs.len())
    };
    match current {
        Some(i) if i + 1 < len => play_at(ui, i + 1),
        Some(_) => continue_with_radio(ui),
        None => {}
    }
}

/// Previous: back to the start of the song after its first 3 seconds; before that (or pressed
/// twice in a row), the song before it.
pub(super) fn previous(ui: &Shared) {
    let (current, pos, again) = {
        let mut s = ui.borrow_mut();
        let again = s.last_prev.elapsed() < Duration::from_millis(1500);
        s.last_prev = Instant::now();
        (s.q.current, s.audio.as_ref().filter(|a| a.is_loaded()).map_or(0.0, Audio::position), again)
    };
    match current {
        Some(i) if (pos < 3.0 || again) && i > 0 => play_at(ui, i - 1),
        Some(_) => {
            if let Some(a) = &ui.borrow().audio {
                a.seek(0.0);
            }
            // Back to its start by hand: a sign it's loved (RaM points).
            let now = ui.borrow().q.now().cloned();
            if let Some(t) = now.filter(|_| pos >= 3.0) {
                rymplayer::ram_points::loved(t, rymplayer::ram_points::Love::BackToStart);
            }
        }
        None => {}
    }
}

/// The queue ran out (or a single song plays): YouTube Music's radio keeps it going.
pub(super) fn continue_with_radio(ui: &Shared) {
    let (Some(api), Some(t)) = (api_of(ui), now_playing(ui)) else { return };
    if rymplayer::local::is_local(&t.video_id) {
        return;
    }
    {
        let mut s = ui.borrow_mut();
        if s.radio_pending {
            return;
        }
        s.radio_pending = true;
    }
    post(ui, async move { Ev::Radio(rymplayer::radio::with_artist(api, t).await) });
}

pub(super) fn show_lyrics(ui: &Shared, lyrics: Option<Lyrics>) {
    let mut s = ui.borrow_mut();
    // Translations off: none shown, none looked for.
    let translate = s.config.lyrics_translation;
    let lyrics = lyrics.map(|mut l| {
        if !translate {
            l.translation.clear();
        }
        l
    });
    clear(&s.w.lyrics_box);
    s.lyric_line = None;
    let Some(lyrics) = lyrics else {
        s.w.lyrics_box.append(&label(tr("No lyrics for this song"), &["lyrics-note"]));
        s.lyrics = None;
        drop(s);
        fill_pills(ui);
        return;
    };
    let lines: Vec<String> = if lyrics.synced.is_empty() {
        lyrics.plain.clone()
    } else {
        lyrics.synced.iter().map(|(_, l)| if l.is_empty() { "♪".to_string() } else { l.clone() }).collect()
    };
    // Romaji (the setting): kana by the table at once, then the reading with kanji.
    let romaji_key = format!("{}|{}", s.q.now().map(|t| t.video_id.clone()).unwrap_or_default(), lyrics.source);
    let mut ask_romaji = None;
    let romaji: Vec<String> = if s.config.romaji && lines.iter().any(|l| rymplayer::romaji::has_kana(l)) {
        if s.romaji.0 == romaji_key {
            s.romaji.1.clone()
        } else {
            ask_romaji = Some(lines.clone());
            lines.iter().map(|l| if rymplayer::romaji::has_kana(l) { rymplayer::romaji::kana(l) } else { String::new() }).collect()
        }
    } else {
        Vec::new()
    };
    if lyrics.synced.is_empty() {
        let note = label(tr("These lyrics aren't synced to the song"), &["lyrics-note"]);
        note.set_margin_bottom(10);
        s.w.lyrics_box.append(&note);
    }
    for (i, line) in lines.into_iter().enumerate() {
        let text = Label::new(Some(&line));
        text.set_xalign(0.0);
        text.set_wrap(true);
        // A Japanese song's English, small under the line (one widget a line: the sung line is
        // found by its place).
        let ro = romaji.get(i).filter(|t| !t.is_empty());
        let en = lyrics.translation.get(i).filter(|t| !t.is_empty());
        let l: gtk::Widget = if ro.is_some() || en.is_some() {
            let b = gtk::Box::new(Orientation::Vertical, 2);
            b.append(&text);
            for small in [ro, en].into_iter().flatten() {
                let small = label(small, &["lyric-tr"]);
                small.set_wrap(true);
                small.set_ellipsize(gtk::pango::EllipsizeMode::None);
                b.append(&small);
            }
            b.upcast()
        } else {
            text.upcast()
        };
        if lyrics.synced.is_empty() {
            l.add_css_class("now");
        }
        l.add_css_class("lyric");
        // Synced lines seek there when clicked.
        if let Some(&(at, _)) = lyrics.synced.get(i) {
            let click = gtk::GestureClick::new();
            let weak = Rc::downgrade(ui);
            click.connect_released(move |_, _, _, _| {
                if let Some(ui) = weak.upgrade()
                    && let Some(a) = &ui.borrow().audio
                {
                    a.seek(at);
                }
            });
            l.add_controller(click);
        }
        s.w.lyrics_box.append(&l);
    }
    let src = label(&format!("{} {}", tr("Lyrics from"), lyrics.source), &["lyrics-note", "small"]);
    src.set_margin_top(18);
    s.w.lyrics_box.append(&src);
    // Japanese without English yet: it's looked for, and added when it comes.
    let wants = translate && lyrics.translation.is_empty() && rymplayer::lyrics::wants_translation(&lyrics);
    let source = lyrics.source.clone();
    s.lyrics = Some(lyrics.clone());
    if let Some(lines) = ask_romaji {
        s.romaji = (romaji_key.clone(), romaji.clone());
        let (vid, src) = (now_playing_of(&s), source.clone());
        spawn(&s, async move { Ev::Romaji(vid, src, rymplayer::romaji::romanize(&lines).await) });
    }
    drop(s);
    fill_pills(ui);
    if wants && let Some(t) = now_playing(ui) {
        post(ui, async move {
            let tr = rymplayer::lyrics::translate(&t, &lyrics).await;
            Ev::Translated(t.video_id, source, tr)
        });
    }
}

/// Scrolls to `target` over a third of a second, easing out, in step with the screen's frames.
pub(super) fn glide(scroll: &gtk::ScrolledWindow, target: f64) {
    let adj = scroll.vadjustment();
    let from = adj.value();
    let started = Rc::new(std::cell::Cell::new(None::<i64>));
    scroll.add_tick_callback(move |_, clock| {
        let now = clock.frame_time();
        let t0 = *started.get().get_or_insert(now);
        started.set(Some(t0));
        let t = ((now - t0) as f64 / 330_000.0).min(1.0);
        let k = 1.0 - (1.0 - t).powi(3);
        adj.set_value(from + (target - from) * k);
        if t >= 1.0 { glib::ControlFlow::Break } else { glib::ControlFlow::Continue }
    });
}

/// Headphones or Bluetooth just connected with nothing playing: go on with the last songs, or a
/// Road Radio mix (from a top song by RaM points).
pub(super) fn watch_output(ui: &Shared) {
    let (ask, last, window) = {
        let mut s = ui.borrow_mut();
        let s = &mut *s;
        let playing = s.audio.as_ref().is_some_and(Audio::is_playing);
        let device = s.device_eq.device().map(str::to_string);
        let ask = s.output_watch.moved(device.as_deref(), playing, Instant::now()) && s.config.headphones_prompt;
        (ask, s.q.now().map(|t| format!("{} · {}", t.title, t.artist)), s.w.window.clone())
    };
    if !ask {
        return;
    }
    let text = match last {
        Some(song) => format!("{} ({song}), {}", tr("Go on with your last songs"), tr("or a Road Radio mix?")),
        None => tr("Go on with your last songs, or a Road Radio mix?").to_string(),
    };
    let dialog = gtk::AlertDialog::builder().modal(true).message(text).buttons([tr("Not now"), tr("Road Radio"), tr("Go on")]).cancel_button(0).default_button(2).build();
    let ui = ui.clone();
    dialog.choose(Some(&window), None::<&gtk::gio::Cancellable>, move |answer| match answer {
        Ok(2) => toggle_playback(&ui),
        Ok(1) => {
            let top = rymplayer::ram_points::top_tracks(10);
            match top.get(rymplayer::updates::now() as usize % top.len().max(1)) {
                Some(t) => {
                    toast(&ui, &format!("{}: {}", tr("Road Radio"), t.title));
                    play_with_radio(&ui, t.clone());
                }
                None => toggle_playback(&ui),
            }
        }
        _ => {}
    });
}

/// The focus timer's line in Settings: the part and the time left, or what it does.
pub(super) fn focus_text(ui: &Shared) -> String {
    match ui.borrow().focus.left(Instant::now()) {
        Some((p, left)) => format!("{} · {} {}", tr(if p == core::FocusPart::Work { "Focus" } else { "Break" }), core::mm_ss(left), tr("left")),
        None => tr("25 minutes of calm music, then a 5-minute break with the music softer").to_string(),
    }
}

/// The focus timer on or off: on, calm Lo-Fi plays in place of the queue.
pub(super) fn toggle_focus(ui: &Shared) {
    let part = ui.borrow_mut().focus.toggle(Instant::now());
    focus_level(ui);
    if part.is_some() {
        toast(ui, tr("Focus: 25 minutes of calm music, then a 5-minute break"));
        focus_music(ui);
    } else {
        toast(ui, tr("Focus timer stopped"));
    }
    let text = focus_text(ui);
    post(ui, async move { Ev::SettingText("focus", text) });
}

pub(super) fn focus_music(ui: &Shared) {
    let Some(api) = ui.borrow().api.clone() else { return };
    post(ui, async move { Ev::FocusSongs(api.search(core::FOCUS_SEARCH.to_string()).await) });
}

/// The music's volume for the focus part (softer on a break); the sleep timer's fade comes first.
pub(super) fn focus_level(ui: &Shared) {
    let s = ui.borrow();
    if s.sleep.is_none()
        && let Some(a) = &s.audio
    {
        a.set_fade(s.focus.level());
    }
}

pub(super) fn focus_tick(ui: &Shared) {
    if !ui.borrow().focus.on() {
        return;
    }
    let moved = ui.borrow_mut().focus.tick(Instant::now());
    if let Some(part) = moved {
        focus_level(ui);
        let idle = !ui.borrow().audio.as_ref().is_some_and(|a| a.is_playing());
        match part {
            core::FocusPart::Break => toast(ui, tr("Break: 5 minutes, the music softer")),
            core::FocusPart::Work => {
                toast(ui, tr("Back to focus: 25 minutes"));
                if idle {
                    focus_music(ui);
                }
            }
        }
    }
    let text = focus_text(ui);
    SETTING_TEXT.with(|t| {
        if let Some(l) = t.borrow().iter().find(|(k, _)| *k == "focus").and_then(|(_, w)| w.upgrade())
            && l.text() != text
        {
            l.set_text(&text);
        }
    });
}

pub(super) fn tick(ui: &Shared) {
    scheduled_reset(ui);
    focus_tick(ui);
    // The sound moved to another output device: its own EQ comes back.
    {
        let mut s = ui.borrow_mut();
        let s = &mut *s;
        if s.device_eq.check(&mut s.config) {
            rymplayer::fx::set(s.config.fx());
            s.config.save();
        }
    }
    watch_output(ui);
    let mut s = ui.borrow_mut();
    let Some((pos, dur, loaded, playing, finished)) =
        s.audio.as_ref().map(|a| (a.position(), a.duration().unwrap_or(0.0), a.is_loaded(), a.is_playing(), a.finished()))
    else {
        return;
    };
    if let Some(a) = &mut s.audio {
        a.tick();
    }
    // A long talk keeps where it is (every 10 s).
    if loaded && let Some(t) = s.q.now() {
        rymplayer::talk_place::note(&t.video_id, pos, dur);
    }
    // What the phones are told.
    {
        let volume = s.audio.as_ref().map_or(0.8, Audio::volume);
        let (announce, remote) = (s.config.link_announce, s.config.remote_control);
        if let Ok(mut p) = s.link.lock() {
            p.enabled = announce;
            p.playing = playing && loaded;
            p.position = pos;
            p.since = Some(Instant::now());
            p.duration = dur;
            p.volume = volume;
            p.remote = remote;
        }
    }
    // RyM AI: Up next in order once the song played 25 seconds (not while skipping through).
    if s.ai_order_due && playing && pos >= 25.0 && !s.loading {
        drop(s);
        ask_ai_order(ui);
        s = ui.borrow_mut();
    }
    // Theme extras: the record turns, Liquid Aurora pulses with the bass, the needles follow.
    {
        let key = (s.config.vinyl, s.config.aurora, s.config.palette.clone());
        if s.extras_key.as_ref() != Some(&key) {
            s.extras_key = Some(key);
            apply_extras(&s);
        }
        let (bass, left, right) = if playing { s.audio.as_ref().map(Audio::bands).unwrap_or_default() } else { (0.0, 0.0, 0.0) };
        s.bass_peak = (s.bass_peak * 0.995).max(bass).max(0.01);
        let live = s.w.live.clone();
        live.playing.set(playing);
        live.spin_rate.set(200.0 * s.config.speed as f64);
        live.energy.set((bass / s.bass_peak).powf(1.5).clamp(0.0, 1.0) as f64);
        let level = |x: f32| ((20.0 * x.max(1e-5).log10() + 30.0) / 30.0).clamp(0.0, 1.0) as f64;
        live.vu.set((level(left), level(right)));
        // The animations move only with the window in front and shown, and no battery saver.
        if s.saving_at.is_none_or(|at| at.elapsed() > Duration::from_secs(30)) {
            s.saving_at = Some(Instant::now());
            s.saving = rymplayer::power::saving();
        }
        // Minimized or hidden stops it; another window having the focus doesn't.
        let shown = !s.w.window.is_suspended() && s.w.window.is_visible();
        fx_view::set_eco(shown && !s.saving, s.config.fps_cap);
    }
    // Listening stats: time while playing, written once a minute.
    let since = s.listened_at.elapsed();
    s.listened_at = Instant::now();
    if playing && let Some(t) = s.q.now() {
        rymplayer::stats::listened(t, since.as_millis().min(1000) as u64);
    }
    if s.stats_written.elapsed() > Duration::from_secs(60) {
        s.stats_written = Instant::now();
        rymplayer::stats::flush();
    }
    // Last.fm: sent once half the song (or 4 minutes) played.
    let now = s.q.now().cloned();
    let cfg = s.config.clone();
    if playing && let Some(send) = s.scrobbler.heard(now.as_ref(), since.as_secs_f32().min(1.0), dur, &cfg) {
        spawn(&s, async move {
            send.await;
            Ev::Done
        });
    }
    // The alarm: once a day at its time (RyM open).
    if core::alarm_rings(&mut s.config) {
        drop(s);
        ring_alarm(ui);
        return;
    }
    if s.loading {
        return;
    }
    // SponsorBlock: a music video's non-music parts are jumped over (each once).
    let now_id = now.map(|t| t.video_id).unwrap_or_default();
    let sponsor = s.config.sponsorblock;
    if playing && let Some(to) = s.non_music.jump(&now_id, pos, sponsor) {
        if let Some(a) = &s.audio {
            a.seek(to);
        }
        drop(s);
        toast(ui, tr("Skipped a part that isn't music (SponsorBlock)"));
        return;
    }
    // Sleep timer: the last 10 seconds fade out, then the music stops.
    if let Some(sleep) = s.sleep {
        let left = match sleep {
            Sleep::At(when) => when.saturating_duration_since(Instant::now()).as_secs_f32(),
            Sleep::EndOfSong if dur > 0.0 => dur - pos,
            Sleep::EndOfSong => f32::MAX,
        };
        if playing && left < 10.0 {
            let fade = (left / 10.0).clamp(0.0, 1.0);
            if let Some(a) = &mut s.audio {
                a.set_fade(fade);
                if left <= 0.25 {
                    a.pause();
                    a.set_fade(1.0);
                }
            }
            if left <= 0.25 {
                s.sleep = None;
                drop(s);
                toast(ui, tr("Sleep timer: music stopped"));
                return;
            }
        }
    }
    // Discord: told when the song, play/pause, or the position (a seek) changes.
    if s.config.discord && !s.config.discord_app_id.is_empty() && let Some(t) = s.q.now().cloned() {
        let expected = s.discord_sent.as_ref().map(|(_, was_playing, at, when)| at + if *was_playing { when.elapsed().as_secs_f32() } else { 0.0 });
        let changed = s.discord_sent.as_ref().is_none_or(|(id, was_playing, ..)| *id != t.video_id || *was_playing != playing)
            || expected.is_some_and(|e| (e - pos).abs() > 3.0);
        if changed && loaded {
            s.discord_sent = Some((t.video_id.clone(), playing, pos, Instant::now()));
            let cover = t.thumb.as_ref().map(|u| rymplayer::api::thumb_sized(u, 512));
            rymplayer::discord::show(&s.config.discord_app_id, rymplayer::discord::Show::Song { video_id: t.video_id.clone(), title: t.title.clone(), artist: t.artist.clone(), cover, at: pos, length: dur, paused: !playing });
        }
    }
    // Crossfade: the next song starts that many seconds before this one ends. Smart automix:
    // also as soon as it has faded out in its last 15 seconds.
    let automix = s.config.automix;
    let fade_secs = if automix { rymplayer::automix::mix_secs(s.config.crossfade) } else { s.config.crossfade as f32 };
    let next_index = s.q.current.map(|c| c + 1).filter(|n| *n < s.q.songs.len());
    let lead = if automix { rymplayer::automix::LOAD_LEAD } else { 0.0 };
    let due = pos >= dur - fade_secs - lead
        || (automix && pos >= dur - rymplayer::automix::WINDOW_SECS && s.audio.as_ref().is_some_and(|a| a.faded_out()));
    if fade_secs > 0.0
        && playing
        && dur > fade_secs + 10.0
        && due
        && s.crossfade_for != s.request_id
        && s.sleep != Some(Sleep::EndOfSong)
        && let Some(n) = next_index
        && rymplayer::ram_points::blends(s.q.now(), s.q.songs.get(n))
    {
        s.crossfade_for = s.request_id;
        s.crossfade_next = true;
        drop(s);
        play_at(ui, n);
        return;
    }
    // Gapless (no crossfade): the next song, already downloaded, starts on the very frame this
    // one ends.
    if fade_secs == 0.0
        && s.config.gapless
        && playing
        && dur > 10.0
        && pos >= dur - 1.5
        && s.crossfade_for != s.request_id
        && let Some(n) = next_index
        && s.q.songs.get(n).is_some_and(|t| stream::cached(&t.video_id).is_some())
    {
        s.crossfade_for = s.request_id;
        s.gapless_next = true;
        drop(s);
        play_at(ui, n);
        return;
    }
    // Widgets are touched only when what they show changed: each change makes GTK lay out again.
    if s.shown_playing != Some(playing) {
        s.shown_playing = Some(playing);
        s.w.play.set_icon_name(if playing { "media-playback-pause-symbolic" } else { "media-playback-start-symbolic" });
    }
    if loaded && dur > 0.0 {
        if s.shown_len != dur {
            s.shown_len = dur;
            s.w.progress.set_range(0.0, dur as f64);
            s.w.len.set_text(&fmt_time(dur));
        }
        // The slider moves only when it would move by a whole pixel.
        let px_per_sec = s.w.progress.width().max(1) as f32 / dur;
        if (pos - s.shown_slider).abs() * px_per_sec >= 1.0 {
            s.shown_slider = pos;
            s.w.progress.set_value(pos.min(dur) as f64);
        }
        let sec = pos as u32;
        if s.shown_pos != Some(sec) {
            s.shown_pos = Some(sec);
            s.w.pos.set_text(&fmt_time(pos));
        }
    }
    // The lyrics' place: the song's second plus this song's own shift (see `lyrics_offset`).
    let lpos = pos + s.q.now().map_or(0.0, |t| rymplayer::lyrics_offset::get(&t.video_id));
    let line = s.lyrics.as_ref().and_then(|l| rymplayer::lyrics::current_line(&l.synced, lpos));
    // Word by word: the sung line fills as it's sung (sources with word times): the sung part in
    // the line's color, the rest faded; the line before goes back to plain text.
    {
        let fill = line.and_then(|i| {
            let l = s.lyrics.as_ref()?;
            let words = l.words.get(i).filter(|w| !w.is_empty())?;
            let end = l.synced.get(i + 1).map_or(words.last().map_or(pos, |w| w.0) + 3.0, |n| n.0);
            Some((i, rymplayer::lyrics::sung_split(words, end, pos)))
        });
        let key = fill.as_ref().map(|(i, (a, b))| (*i, a.len(), b.len()));
        if key != s.word_fill {
            if let Some((old, _, _)) = s.word_fill
                && Some(old) != line
                && let (Some(label), Some(text)) = (lyric_label(&s.w.lyrics_box, old), s.lyrics.as_ref().and_then(|l| l.synced.get(old)).map(|x| x.1.clone()))
            {
                label.set_text(&text);
            }
            if let Some((i, (sung, left))) = &fill
                && let Some(label) = lyric_label(&s.w.lyrics_box, *i)
            {
                label.set_markup(&format!("{}<span alpha=\"35%\">{}</span>", glib::markup_escape_text(sung), glib::markup_escape_text(left)));
            }
            s.word_fill = key;
        }
    }
    if line != s.lyric_line {
        let mut child = s.w.lyrics_box.first_child();
        let mut i = 0;
        let mut target = None;
        while let Some(c) = child {
            // Sung lines soft white, the sung one white, the rest dark (colors in lyrics_css).
            match line {
                Some(n) if i < n => {
                    c.add_css_class("sung");
                    c.remove_css_class("now");
                }
                Some(n) if i == n => {
                    c.remove_css_class("sung");
                    c.add_css_class("now");
                    target = Some(c.clone());
                }
                _ => {
                    c.remove_css_class("sung");
                    c.remove_css_class("now");
                }
            }
            child = c.next_sibling();
            i += 1;
        }
        // Keep the sung line about a third of the way down.
        if let Some(c) = target {
            let adj = s.w.lyrics_scroll.vadjustment();
            if let Some(p) = c.compute_point(&s.w.lyrics_box, &gtk::graphene::Point::new(0.0, 0.0)) {
                let y = p.y() as f64 - adj.page_size() / 3.0;
                glide(&s.w.lyrics_scroll, y.clamp(adj.lower(), (adj.upper() - adj.page_size()).max(adj.lower())));
            }
        }
        s.lyric_line = line;
        if let Some((_, now, next)) = &s.overlay
            && let Some(l) = &s.lyrics
            && !l.synced.is_empty()
        {
            now.set_text(line.and_then(|i| l.synced.get(i)).map_or("♪", |x| if x.1.is_empty() { "♪" } else { x.1.as_str() }));
            next.set_text(line.map_or(0, |i| i + 1).min(l.synced.len()).checked_sub(0).and_then(|i| l.synced.get(i)).map_or("", |x| x.1.as_str()));
        }
    }
    if loaded && finished && s.q.current.is_some() && s.ended_for != s.request_id {
        s.ended_for = s.request_id;
        if let Some(a) = &mut s.audio {
            a.stop();
        }
        drop(s);
        skip(ui);
    }
}
