//! What's on screen.

use super::*;

/// The playing song's names, heart and cover.
pub(super) fn show_now(st: &Shared) {
    let (t, liked) = {
        let s = st.borrow();
        let t = s.q.now().cloned();
        let liked = t.as_ref().is_some_and(|t| s.liked.contains(&t.video_id));
        (t, liked)
    };
    with_app(st, |a| {
        a.set_has_song(t.is_some());
        a.set_title(t.as_ref().map_or(String::new(), |t| t.title.clone()).into());
        a.set_artist(t.as_ref().map_or(String::new(), |t| t.artist.clone()).into());
        a.set_liked(liked);
        if let Some(t) = &t {
            a.set_len_text(if t.duration.is_empty() { "0:00".into() } else { t.duration.clone().into() });
            a.set_wave(ModelRc::from(Rc::new(VecModel::from(wave_for(&t.video_id)))));
            a.set_artist_name(t.artist.split([',', '&']).next().unwrap_or_default().trim().into());
        }
    });
    let Some(t) = t else { return };
    if st.borrow().art_for == t.video_id {
        return;
    }
    st.borrow_mut().art_for = t.video_id.clone();
    with_app(st, |a| {
        a.set_cover(Image::default());
        a.set_backdrop(Image::default());
    });
    if let Some(url) = t.thumb.clone() {
        let vid = t.video_id.clone();
        let blur = st.borrow().config.glass_blur.clamp(2.0, 20.0);
        post(async move {
            let sized = rymplayer::api::thumb_sized(&url, ART_PX);
            let art = fetch(&sized).await.ok().and_then(|b| {
                let big = decode_square(&b, ART_PX)?;
                // The backdrop is made from the big cover's pixels where they are (no copy of them).
                let img = image::ImageBuffer::<image::Rgba<u8>, &[u8]>::from_raw(big.0, big.1, &big.2[..])?;
                let small = image::imageops::resize(&img, 96, 96, image::imageops::FilterType::Triangle);
                let soft = image::imageops::blur(&small, blur);
                Some((big, (soft.width(), soft.height(), soft.into_raw())))
            });
            Ev::Art(vid, art)
        });
    }
}

/// The wave's bars for a song: always the same for one song, different between songs.
pub(super) fn wave_for(video_id: &str) -> Vec<f32> {
    let mut seed: u64 = video_id.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3)) | 1;
    (0..51)
        .map(|i| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let r = (seed % 1000) as f32 / 1000.0;
            // Fuller in the middle, like a song.
            let middle = 1.0 - ((i as f32 - 25.0) / 25.0).powi(2) * 0.25;
            (0.42 + 0.58 * r) * middle
        })
        .collect()
}

/// Up next: the songs after the playing one.
pub(super) fn render_queue(st: &Shared) {
    let mut s = st.borrow_mut();
    if let Ok(mut p) = s.link.lock() {
        let current = s.q.current.unwrap_or(0);
        let kept: Vec<(usize, &Track)> = s.q.songs.iter().enumerate().filter(|(_, t)| !rymplayer::local::is_local(&t.video_id)).collect();
        p.current = kept.iter().position(|(i, _)| *i >= current).unwrap_or(0);
        p.songs = kept.into_iter().map(|(_, t)| t.clone()).collect();
    }
    let start = s.q.current.map_or(0, |c| c + 1);
    let rows: Vec<(usize, Track)> = s.q.songs.iter().enumerate().skip(start).take(QUEUE_SHOWN).map(|(i, t)| (i, t.clone())).collect();
    let mut items: Vec<Song> = rows.iter().map(|(i, t)| song_item(&mut s, format!("q:{i}"), t)).collect();
    // Why each song RyM picked is there (not the ones added by hand).
    if let Some(seed) = s.q.now().cloned() {
        let picked_from = start + s.q.added;
        let tracks: Vec<Track> = rows.iter().map(|(_, t)| t.clone()).collect();
        for ((i, _), (item, why)) in rows.iter().zip(items.iter_mut().zip(rymplayer::ram_points::reasons(&tracks, &seed, |id| s.liked.contains(id)))) {
            if *i >= picked_from {
                item.why = why.into();
            }
        }
    }
    s.m.queue.set_vec(items);
}

pub(super) fn show_cards(st: &Shared, which: char) {
    let mut s = st.borrow_mut();
    let tracks = if which == 's' { s.similar.clone() } else { s.same.clone() };
    let items: Vec<Card> = tracks.iter().enumerate().map(|(i, t)| card_item(&mut s, format!("{which}:{i}"), t)).collect();
    if which == 's' {
        s.m.similar.set_vec(items);
    } else {
        s.m.same.set_vec(items);
    }
}

pub(super) fn show_songs(st: &Shared, which: char) {
    let mut s = st.borrow_mut();
    if which == 'l' {
        let tracks = s.list.clone();
        let items: Vec<Song> = tracks.iter().enumerate().map(|(i, t)| song_row(&mut s, format!("l:{i}"), t, false)).collect();
        s.m.list.set_vec(items);
        list_covers(&mut s);
        list_window(&s);
        return;
    }
    // Search: all, the songs, the videos or the playlists (the keys keep each row's place in `results`).
    let tracks = s.results.clone();
    let videos = tracks.iter().filter(|t| rymplayer::api::found_as_video(&t.video_id)).count();
    let lists = tracks.iter().filter(|t| t.link.is_some()).count();
    let kinds = [tracks.len() - videos - lists, videos, lists].iter().filter(|&&n| n > 0).count();
    let mixed = kinds > 1;
    if !mixed {
        s.results_filter = 0;
    }
    let filter = s.results_filter;
    let shown: Vec<usize> = (0..tracks.len())
        .filter(|&i| match filter {
            1 => tracks[i].link.is_none() && !rymplayer::api::found_as_video(&tracks[i].video_id),
            2 => rymplayer::api::found_as_video(&tracks[i].video_id),
            3 => tracks[i].link.is_some(),
            _ => true,
        })
        .collect();
    let items: Vec<Song> = shown.iter().map(|&i| song_item(&mut s, format!("r:{i}"), &tracks[i])).collect();
    s.results_shown = shown;
    s.m.results.set_vec(items);
    if let Some(ui) = s.ui.upgrade() {
        ui.global::<App>().set_results_mixed(mixed);
        ui.global::<App>().set_results_filter(filter);
    }
}

/// Home: the items grouped by shelf, each a row of cards.
pub(super) fn show_home(st: &Shared, home: Vec<Track>) {
    let mut s = st.borrow_mut();
    s.home = home;
    let mut names: Vec<String> = Vec::new();
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for (i, t) in s.home.iter().enumerate() {
        match names.iter().position(|n| *n == t.album) {
            Some(g) => groups[g].push(i),
            None => {
                names.push(t.album.clone());
                groups.push(vec![i]);
            }
        }
    }
    let mut shelves = Vec::new();
    let mut card_models = Vec::new();
    for (name, rows) in names.iter().zip(&groups) {
        let cards: Vec<Card> = rows
            .iter()
            .map(|&i| {
                let t = s.home[i].clone();
                card_item(&mut s, format!("h:{i}"), &t)
            })
            .collect();
        let model = Rc::new(VecModel::from(cards));
        shelves.push(Shelf { title: shelf_name(name).into(), cards: ModelRc::from(model.clone()) });
        card_models.push(model);
    }
    s.home_shelves = groups;
    s.m.home_cards = card_models;
    s.m.home.set_vec(shelves);
    drop(s);
    show_jump(st);
}

/// RyM Expressive's Home top: "Jump back in" (the songs played lately, as pills) and the week's
/// listening (the time, the plays, the daily average, the top song and a bar for each day).
pub(super) fn show_jump(st: &Shared) {
    {
        let mut s = st.borrow_mut();
        s.jump = rymplayer::recent::tracks().into_iter().take(24).collect();
        let jump = s.jump.clone();
        let cards: Vec<Card> = jump.iter().enumerate().map(|(i, t)| card_item(&mut s, format!("j:{i}"), t)).collect();
        s.m.jump.set_vec(cards);
    }
    let (days, plays) = rymplayer::stats::week();
    let top = days.iter().map(|d| d.1).max().unwrap_or(0).max(1);
    let total: u64 = days.iter().map(|d| d.1).sum();
    // The day's letter, in this computer's time zone (Sunday = 0), as the bars' days.
    let now = rymplayer::updates::now();
    let letters = if rymplayer::i18n::is_arabic() { ["ح", "ن", "ث", "ر", "خ", "ج", "س"] } else { ["S", "M", "T", "W", "T", "F", "S"] };
    let names: Vec<SharedString> = (0..7u64).rev().map(|back| letters[rymplayer::outcomes::local_hour_weekday(now.saturating_sub(back * 86_400)).1 as usize % 7].into()).collect();
    let bars: Vec<f32> = days.iter().map(|d| d.1 as f32 / top as f32).collect();
    let time = |ms: u64| {
        let m = ms / 60_000;
        if m >= 60 { format!("{} {} {} {}", m / 60, tr("h"), m % 60, tr("min")) } else { format!("{m} {}", tr("min")) }
    };
    let recap = rymplayer::stats::recap();
    let (top_song, top_sub) = recap.top_songs.first().map_or((String::new(), String::new()), |(t, n)| (t.title.clone(), format!("{} · {}", t.artist, count(*n as usize, "plays"))));
    with_app(st, |a| {
        a.set_week_bars(ModelRc::from(Rc::new(VecModel::from(bars))));
        a.set_week_days(ModelRc::from(Rc::new(VecModel::from(names))));
        a.set_week_total(time(total).into());
        a.set_week_plays(plays.to_string().into());
        a.set_week_avg(time(total / 7).into());
        a.set_week_top(top_song.into());
        a.set_week_top_sub(top_sub.into());
    });
}

pub(super) fn shelf_name(name: &str) -> String {
    match name {
        feed::RECENTLY_PLAYED | feed::FOR_YOU | feed::MORE_FOR_YOU => tr_any(name),
        other if rymplayer::ram_points::SHELVES.contains(&other) => tr_any(other),
        other => other.to_string(),
    }
}

pub(super) fn show_playlists(st: &Shared) {
    let names: Vec<SharedString> = st.borrow().playlists.iter().map(|p| SharedString::from(p.title.as_str())).collect();
    with_app(st, |a| a.set_playlist_names(ModelRc::from(Rc::new(VecModel::from(names)))));
    let mut s = st.borrow_mut();
    // Songs on this computer (the Music folder and the folders from the settings): no account needed.
    let mut cards = vec![Card { key: "p:local".into(), title: tr("On this device").into(), sub: SharedString::new(), cover: Image::default() }];
    if s.api.as_ref().is_some_and(Api::logged_in) {
        // The liked songs' tile shows the newest liked song's cover.
        let liked_cover = match s.liked_tracks.first().cloned() {
            Some(t) => cover(&mut s, t.thumb.as_ref(), CARD_PX),
            None => Image::default(),
        };
        cards.push(Card { key: "p:liked".into(), title: tr("Liked songs").into(), sub: count(s.liked_tracks.len(), "songs").into(), cover: liked_cover });
        cards.push(Card { key: "p:history".into(), title: tr("History").into(), sub: SharedString::new(), cover: Image::default() });
    }
    // Smart playlists (RaM points): no account needed.
    for kind in rymplayer::ram_points::Smart::ALL {
        cards.push(Card { key: format!("p:smart:{}", kind.key()).into(), title: tr_any(kind.name()).into(), sub: tr_any(kind.about()).into(), cover: Image::default() });
    }
    let lists = s.playlists.clone();
    for (i, p) in lists.iter().enumerate() {
        let img = cover(&mut s, p.thumb.as_ref(), CARD_PX);
        cards.push(Card { key: format!("p:{i}").into(), title: p.title.clone().into(), sub: SharedString::new(), cover: img });
    }
    s.m.playlists.set_vec(cards);
}

/// The list rows the window makes: 80 from `list_first`, copied from the whole list. Rows that
/// stay the same aren't touched, so a cover or heart coming in changes only its own row.
pub(super) const LIST_WINDOW: usize = 80;

pub(super) fn list_window(s: &State) {
    let total = s.m.list.row_count();
    let first = s.list_first.min(total);
    let end = (first + LIST_WINDOW).min(total);
    let rows: Vec<Song> = (first..end).filter_map(|i| s.m.list.row_data(i)).collect();
    let view = &s.m.list_view;
    if view.row_count() == rows.len() {
        for (i, row) in rows.into_iter().enumerate() {
            if view.row_data(i).as_ref() != Some(&row) {
                view.set_row_data(i, row);
            }
        }
    } else {
        view.set_vec(rows);
    }
    if let Some(ui) = s.ui.upgrade() {
        ui.global::<App>().set_list_first(first as i32);
    }
}

/// Hearts in every list follow the likes.
pub(super) fn refresh_hearts(st: &Shared) {
    let s = st.borrow();
    let liked_now = s.q.now().is_some_and(|t| s.liked.contains(&t.video_id));
    let start = s.q.current.map_or(0, |c| c + 1);
    let queue: Vec<&Track> = s.q.songs.iter().skip(start).take(QUEUE_SHOWN).collect();
    let list: Vec<&Track> = s.list.iter().collect();
    let results = shown_results(&s);
    for (model, tracks) in [(&s.m.queue, queue), (&s.m.list, list), (&s.m.results, results)] {
        for (i, t) in tracks.iter().enumerate() {
            if let Some(mut row) = model.row_data(i) {
                let liked = s.liked.contains(&t.video_id);
                if row.liked != liked {
                    row.liked = liked;
                    model.set_row_data(i, row);
                }
            }
        }
    }
    list_window(&s);
    if let Some(ui) = s.ui.upgrade() {
        ui.global::<App>().set_liked(liked_now);
    }
}

/// Rows mark the playing song.
pub(super) fn mark_playing(st: &Shared) {
    let s = st.borrow();
    let now = s.q.now().map(|t| t.video_id.clone()).unwrap_or_default();
    let list: Vec<&Track> = s.list.iter().collect();
    for (model, tracks) in [(&s.m.list, list), (&s.m.results, shown_results(&s))] {
        for (i, t) in tracks.iter().enumerate() {
            if let Some(mut row) = model.row_data(i) {
                let playing = t.link.is_none() && t.video_id == now;
                if row.playing != playing {
                    row.playing = playing;
                    model.set_row_data(i, row);
                }
            }
        }
    }
    list_window(&s);
}
