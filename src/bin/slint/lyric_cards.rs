//! Lyric cards.

use super::*;

/// A lyric line picked or unpicked for a card (up to 3).
pub(super) fn lyric_pick(st: &Shared, i: usize) {
    let count = {
        let mut s = st.borrow_mut();
        let Some(mut row) = s.m.lyrics.row_data(i) else { return };
        if let Some(at) = s.picked.iter().position(|p| *p == i) {
            s.picked.remove(at);
            row.picked = false;
        } else if s.picked.len() >= 3 {
            drop(s);
            toast(st, tr("Up to 3 lines on a card"));
            return;
        } else {
            s.picked.push(i);
            row.picked = true;
        }
        s.m.lyrics.set_row_data(i, row);
        s.picked.len()
    };
    with_app(st, |a| a.set_lyrics_picked(count as i32));
}

pub(super) fn lyric_unpick(st: &Shared) {
    {
        let mut s = st.borrow_mut();
        for i in std::mem::take(&mut s.picked) {
            if let Some(mut row) = s.m.lyrics.row_data(i) {
                row.picked = false;
                s.m.lyrics.set_row_data(i, row);
            }
        }
    }
    with_app(st, |a| a.set_lyrics_picked(0));
}

/// The picked lines (in the song's order) on a card to save or copy.
pub(super) fn lyric_card(st: &Shared) {
    let lines = {
        let s = st.borrow();
        let mut at = s.picked.clone();
        at.sort_unstable();
        at.iter().filter_map(|i| s.m.lyrics.row_data(*i)).map(|r| r.text.to_string()).collect::<Vec<_>>().join("\n")
    };
    if lines.trim().is_empty() {
        return;
    }
    lyric_unpick(st);
    open_share_with(st, Some(lines));
}

/// Play all (the home page): every song on it, each once, listed and playing.
pub(super) fn home_play_all(st: &Shared) {
    let songs: Vec<Track> = {
        let s = st.borrow();
        let mut seen = HashSet::new();
        s.home
            .iter()
            .filter(|t| t.link.is_none() && !t.video_id.is_empty() && seen.insert(t.video_id.clone()))
            // The shelf's name is kept in `album` on the home page: not the song's album.
            .map(|t| Track { album: String::new(), ..t.clone() })
            .collect()
    };
    if songs.is_empty() {
        toast(st, tr("Home isn't loaded yet"));
        return;
    }
    play_list(st, songs.clone(), 0);
    open_list(st, tr("Home mix").into(), async move { Ok(songs) });
}

/// A song's link (YouTube Music, or SoundCloud) on the clipboard.
pub(super) fn copy_link(st: &Shared, t: &Track) {
    if rymplayer::local::is_local(&t.video_id) {
        log("copy link: a song on this computer");
        toast(st, tr("This song is already on your device"));
        return;
    }
    let link = rymplayer::queue::share_link(t);
    log(&format!("copy link: {link}"));
    match arboard::Clipboard::new().and_then(|mut c| c.set_text(link)) {
        Ok(()) => toast(st, tr("Link copied")),
        Err(e) => {
            log(&format!("copy link failed: {e}"));
            toast(st, &e.to_string())
        }
    }
}

pub(super) fn open_share(st: &Shared) {
    open_share_with(st, None);
}

/// The share window as a card of its own (RyM Wrapped): a title and lines over the playing song's cover.
pub(super) fn open_share_card(st: &Shared, title: String, lines: Vec<String>) {
    open_share_with(st, Some(lines.join("\n")));
    if let Some(w) = st.borrow().share.as_ref() {
        w.set_song(title.into());
        w.set_artist(SharedString::new());
    }
}

/// The share window; `lines`: a lyric card's picked lines in place of the sung one.
pub(super) fn open_share_with(st: &Shared, lines: Option<String>) {
    let Some(ui) = st.borrow().ui.upgrade() else { return };
    let app = ui.global::<App>();
    if !app.get_has_song() {
        return;
    }
    let Ok(w) = ShareWindow::new() else { return };
    windows_font(&w);
    w.global::<App>().on_tr(|s| tr_any(&s).into());
    w.set_cover(app.get_cover());
    w.set_backdrop(app.get_backdrop());
    w.set_song(app.get_title());
    w.set_artist(app.get_artist());
    w.set_accent(ui.global::<Theme>().get_accent());
    let line = {
        let s = st.borrow();
        let pos = s.audio.as_ref().map_or(0.0, |a| a.position());
        s.lyrics.as_ref().and_then(|l| {
            let at = rymplayer::lyrics::current_line(&l.synced, pos)?;
            l.synced.get(at).map(|x| x.1.clone())
        })
    };
    w.set_card(lines.is_some());
    w.set_line(lines.or(line).unwrap_or_default().into());
    let title = app.get_title().to_string();
    for copy in [false, true] {
        let weak = w.as_weak();
        let st2 = st.clone();
        let title = title.clone();
        let take = move || {
            let Some(w) = weak.upgrade() else { return };
            w.set_capturing(true);
            let weak = w.as_weak();
            let st3 = st2.clone();
            let title = title.clone();
            slint::Timer::single_shot(Duration::from_millis(150), move || {
                let Some(w) = weak.upgrade() else { return };
                let shot = w.window().take_snapshot();
                w.set_capturing(false);
                match shot {
                    Ok(px) => {
                        let (wd, ht) = (px.width(), px.height());
                        let bytes: Vec<u8> = px.as_bytes().to_vec();
                        if copy {
                            let ok = arboard::Clipboard::new().and_then(|mut c| c.set_image(arboard::ImageData { width: wd as usize, height: ht as usize, bytes: bytes.into() })).is_ok();
                            toast(&st3, if ok { tr("Picture copied") } else { tr("Couldn't copy the picture") });
                        } else {
                            let dir = directories::UserDirs::new().and_then(|d| d.picture_dir().map(PathBuf::from)).unwrap_or_else(|| PathBuf::from(".")).join("RyM");
                            let _ = std::fs::create_dir_all(&dir);
                            let name: String = title.chars().map(|c| if c.is_alphanumeric() || c == ' ' { c } else { '_' }).collect();
                            let path = dir.join(format!("{}.png", name.trim()));
                            match image::RgbaImage::from_raw(wd, ht, bytes).map(|img| img.save(&path)) {
                                Some(Ok(())) => toast(&st3, &format!("{} {}", tr("Saved to"), path.display())),
                                _ => toast(&st3, tr("Couldn't save the picture")),
                            }
                        }
                    }
                    Err(e) => toast(&st3, &format!("{}: {e}", tr("Couldn't save the picture"))),
                }
            });
        };
        if copy {
            w.on_copy(take);
        } else {
            w.on_save(take);
        }
    }
    let _ = w.show();
    st.borrow_mut().share = Some(w);
}

/// The most colorful strong color of a cover (its accent).
pub(super) fn cover_color(px: &Pixels) -> Option<slint::Color> {
    let (_, _, data) = px;
    let mut bins = [(0f32, 0f32, 0f32, 0f32); 12];
    for p in data.as_chunks::<4>().0.iter().step_by(11) {
        let (r, g, b) = (p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0);
        let (max, min) = (r.max(g).max(b), r.min(g).min(b));
        let sat = if max > 0.0 { (max - min) / max } else { 0.0 };
        if sat < 0.25 || max < 0.25 {
            continue;
        }
        let hue = if max == r { ((g - b) / (max - min)).rem_euclid(6.0) } else if max == g { (b - r) / (max - min) + 2.0 } else { (r - g) / (max - min) + 4.0 };
        let bin = ((hue / 6.0 * 12.0) as usize).min(11);
        let w = sat * max;
        bins[bin].0 += w;
        bins[bin].1 += r * w;
        bins[bin].2 += g * w;
        bins[bin].3 += b * w;
    }
    let best = bins.iter().max_by(|a, b| a.0.total_cmp(&b.0))?;
    if best.0 <= 0.0 {
        return None;
    }
    let (mut r, mut g, mut b) = (best.1 / best.0, best.2 / best.0, best.3 / best.0);
    // Bright enough to read on the dark themes.
    let max = r.max(g).max(b);
    if max < 0.75 {
        let k = 0.75 / max.max(0.01);
        r = (r * k).min(1.0);
        g = (g * k).min(1.0);
        b = (b * k).min(1.0);
    }
    Some(slint::Color::from_rgb_u8((r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8))
}

/// The stats page: hours, the kinds heard (RaM points), top artists and songs.
pub(super) fn fill_stats(st: &Shared) {
    let recap = rymplayer::stats::recap();
    let kinds = rymplayer::ram_points::kind_counts(&rymplayer::recent::tracks());
    let total: usize = kinds.iter().sum();
    let kind_bars: Vec<Bar> = rymplayer::ram_points::Kind::ALL
        .iter()
        .zip(kinds)
        .filter(|(_, n)| *n > 0)
        .map(|(k, n)| Bar { label: tr_any(k.name()).into(), value: n as f32 / total.max(1) as f32, text: format!("{}%", n * 100 / total.max(1)).into() })
        .collect();
    let top_hours = recap.top_artists.first().map_or(1.0, |a| a.1).max(0.01);
    let artists: Vec<Bar> = recap.top_artists.iter().map(|(a, h)| Bar { label: a.clone().into(), value: h / top_hours, text: format!("{:.1} h", h).into() }).collect();
    let top_plays = recap.top_songs.first().map_or(1, |s| s.1).max(1) as f32;
    let songs: Vec<Bar> = recap.top_songs.iter().map(|(t, n)| Bar { label: format!("{} — {}", t.title, t.artist).into(), value: *n as f32 / top_plays, text: format!("{n}\u{00d7}").into() }).collect();
    let rewind = rymplayer::ram_points::rewind_text(&rymplayer::ram_points::rewind(&rymplayer::recent::tracks()));
    let text = format!("{:.1} {} · {:.1} {}
{rewind}", recap.hours_month, tr("hours this month"), recap.hours_total, tr("hours in all"));
    // RaM points' own favorites.
    let (fav_songs, fav_artists) = rymplayer::ram_points::favorites(&rymplayer::recent::tracks(), 8);
    let bars = |rows: Vec<(String, f32)>| -> Vec<Bar> {
        let top = rows.first().map_or(1.0, |r| r.1).max(0.01);
        rows.into_iter().map(|(label, p)| Bar { label: label.into(), value: p / top, text: format!("{p:.0}").into() }).collect()
    };
    let fav_songs = bars(fav_songs.into_iter().map(|(t, p)| (format!("{} — {}", t.title, t.artist), p)).collect());
    let fav_artists = bars(fav_artists);
    // RyM Wrapped: the year so far.
    let (wrapped_title, wrapped_lines) = wrapped_card(&recap);
    let year = rymplayer::stats::wrapped();
    let year_top = year.top_artists.first().map_or(1.0, |a| a.1).max(0.01);
    let year_artists: Vec<Bar> = year.top_artists.iter().map(|(a, h)| Bar { label: a.clone().into(), value: h / year_top, text: format!("{:.1} h", h).into() }).collect();
    with_app(st, |a| {
        a.set_wrapped_title(wrapped_title.into());
        a.set_wrapped_text(wrapped_lines.join("\n").into());
        a.set_year_artists(ModelRc::from(Rc::new(VecModel::from(year_artists))));
        a.set_fav_songs(ModelRc::from(Rc::new(VecModel::from(fav_songs))));
        a.set_fav_artists(ModelRc::from(Rc::new(VecModel::from(fav_artists))));
        a.set_kinds(ModelRc::from(Rc::new(VecModel::from(kind_bars))));
        a.set_top_artists(ModelRc::from(Rc::new(VecModel::from(artists))));
        a.set_top_songs(ModelRc::from(Rc::new(VecModel::from(songs))));
        a.set_stats_text(text.into());
    });
}

/// RyM Wrapped's title ("RyM Wrapped 2026 · 120 h") and its facts (top artist, most played song,
/// busiest month); no title before any listening this year.
pub(super) fn wrapped_card(recap: &rymplayer::stats::Recap) -> (String, Vec<String>) {
    let y = rymplayer::stats::wrapped();
    if y.hours <= 0.0 {
        return (String::new(), Vec::new());
    }
    let mut lines = Vec::new();
    if let Some((a, h)) = y.top_artists.first() {
        lines.push(format!("{}: {a} ({h:.1} h)", tr("Top artist of the year")));
    }
    if let Some((t, n)) = recap.top_songs.first() {
        lines.push(format!("{}: {} · {} ({n}\u{00d7})", tr("Most played song"), t.title, t.artist));
    }
    if let Some((m, h)) = &y.busiest_month {
        lines.push(format!("{}: {m} ({h:.1} h)", tr("Busiest month")));
    }
    (format!("RyM Wrapped {} · {:.0} {}", y.year, y.hours, tr("hours this year")), lines)
}

/// The source pills over the lyrics; every source is looked up once per song.
pub(super) fn show_sources(st: &Shared, shown: &Lyrics, vid: &str) {
    let (alt, asked, api, track) = {
        let s = st.borrow();
        (s.alt_lyrics.clone().filter(|(id, _)| id == vid), s.sources_for == vid, s.api.clone(), s.q.now().cloned())
    };
    match alt {
        Some((_, list)) => {
            let names: Vec<SharedString> = list.iter().map(|l| SharedString::from(l.source.as_str())).collect();
            let at = list.iter().position(|l| rymplayer::lyrics::same(l, shown)).map_or(-1, |i| i as i32);
            with_app(st, |a| {
                a.set_sources(ModelRc::from(Rc::new(VecModel::from(names))));
                a.set_source_at(at);
            });
        }
        None if !asked => {
            let Some(t) = track else { return };
            st.borrow_mut().sources_for = vid.to_string();
            let shown = shown.clone();
            post(async move {
                let vid = t.video_id.clone();
                Ev::Sources(vid, rymplayer::lyrics::sources(api, t, Some(shown)).await)
            });
        }
        None => {}
    }
}

pub(super) fn show_lyrics(st: &Shared, lyrics: Option<Lyrics>) {
    let translate = st.borrow().config.lyrics_translation;
    // The Translation button shows when these lyrics have a translation or would get one.
    let translatable = lyrics.as_ref().is_some_and(|l| !l.translation.is_empty() || rymplayer::lyrics::wants_translation(l));
    with_app(st, |a| {
        a.set_lyrics_translatable(translatable);
        a.set_translate_on(translate);
    });
    let lyrics = lyrics.map(|mut l| {
        if !translate {
            l.translation.clear();
        }
        l
    });
    let Some(l) = lyrics else {
        {
            let mut s = st.borrow_mut();
            s.lyrics = None;
            s.m.lyrics.set_vec(Vec::new());
        }
        with_app(st, |a| a.set_lyrics_note(tr("No lyrics for this song").into()));
        return;
    };
    let lines: Vec<String> = if l.synced.is_empty() { l.plain.clone() } else { l.synced.iter().map(|(_, x)| if x.is_empty() { "♪".to_string() } else { x.clone() }).collect() };
    // Romaji under Japanese lines: looked up once per song (kana by table meanwhile).
    let (romaji_on, vid) = {
        let s = st.borrow();
        (s.config.romaji, s.q.now().map(|t| t.video_id.clone()).unwrap_or_default())
    };
    let japanese = rymplayer::lyrics::is_japanese(&l);
    let known = st.borrow().romaji.get(&format!("{vid}|{}", l.source)).cloned();
    let ro: Vec<String> = match (romaji_on && japanese, known) {
        (false, _) => Vec::new(),
        (true, Some(r)) => r,
        (true, None) => {
            let (lines2, source, vid2) = (lines.clone(), l.source.clone(), vid.clone());
            post(async move { Ev::Romaji(vid2, source, rymplayer::romaji::romanize(&lines2).await) });
            lines.iter().map(|x| if rymplayer::romaji::has_kana(x) { rymplayer::romaji::kana(x) } else { String::new() }).collect()
        }
    };
    let rows: Vec<LyricLine> = lines
        .into_iter()
        .enumerate()
        .map(|(i, text)| LyricLine { rtl: rymplayer::i18n::is_rtl(&text), text: text.into(), tr: l.translation.get(i).cloned().unwrap_or_default().into(), ro: ro.get(i).cloned().unwrap_or_default().into(), state: if l.synced.is_empty() { 1 } else { 0 }, ..Default::default() })
        .collect();
    let note = if l.synced.is_empty() { format!("{} · {} {}", tr("These lyrics aren't synced to the song"), tr("Lyrics from"), l.source) } else { format!("{} {}", tr("Lyrics from"), l.source) };
    let note = format!("{note} · {}", tr("right-click up to 3 lines for a card"));
    let wants = translate && l.translation.is_empty() && rymplayer::lyrics::wants_translation(&l);
    {
        let mut s = st.borrow_mut();
        s.m.lyrics.set_vec(rows);
        s.picked.clear();
        s.lyrics = Some(l.clone());
        s.shown.3 = -2;
    }
    with_app(st, |a| {
        a.set_lyrics_note(note.into());
        a.set_lyrics_picked(0);
    });
    show_sources(st, &l, &vid);
    let now = st.borrow().q.now().cloned();
    if wants && let Some(t) = now {
        let source = l.source.clone();
        post(async move {
            let tr = rymplayer::lyrics::translate(&t, &l).await;
            Ev::Translated(t.video_id, source, tr)
        });
    }
}
