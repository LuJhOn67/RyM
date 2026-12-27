//! The Home page's data and the small rules it draws from. Nothing here touches the window.

use rymplayer::api::Track;

/// Each of the last days as a bar height in 0..=1: the busiest day is 1, a quiet one a short stub.
pub fn week_bars(days: &[(String, u64)]) -> Vec<f32> {
    let busiest = days.iter().map(|d| d.1).max().unwrap_or(0).max(1) as f32;
    days.iter().map(|d| (d.1 as f32 / busiest).max(0.08)).collect()
}

/// Whole hours and the minutes left over.
pub fn hours_minutes(ms: u64) -> (u64, u64) {
    (ms / 3_600_000, ms / 60_000 % 60)
}

/// "Good morning" from 5:00 to 11:59 local time, else "Good evening".
pub fn greeting(hour: u32, ar: bool) -> &'static str {
    match ((5..12).contains(&hour), ar) {
        (true, true) => "صباح الخير",
        (true, false) => "Good morning",
        (false, true) => "مساء الخير",
        (false, false) => "Good evening",
    }
}

/// The first letter or digit of an artist's name, `?` if it has none.
pub fn artist_initial(name: &str) -> char {
    name.chars().find(|c| c.is_alphanumeric()).unwrap_or('?')
}

/// How many cards of `card` width with `gap` between them fit in `width`, at least one.
pub fn cards_that_fit(width: f32, card: f32, gap: f32) -> usize {
    (((width + gap) / (card + gap)).floor() as usize).max(1)
}

/// Listening time to record for an interval of `real_secs`: nothing while paused, capped at 5 s
/// (frames come at most a second apart, so more than that is a stall or the computer asleep).
pub fn listened_ms(real_secs: f32, playing: bool) -> u64 {
    if playing { ((real_secs * 1000.0).round() as u64).min(5_000) } else { 0 }
}

/// What comes next, as positions in a list of `len` songs: the song playing, the queue in its
/// order, then the rest after it; 12 at most.
pub fn up_next_indices(queue: &[usize], len: usize, song: usize) -> Vec<usize> {
    let mut order: Vec<usize> = Vec::new();
    let mut add = |i: usize| {
        if i < len && !order.contains(&i) {
            order.push(i);
        }
    };
    add(song);
    queue.iter().for_each(|&i| add(i));
    (song + 1..len).for_each(add);
    order.truncate(12);
    order
}

/// The hour of the day on this computer's clock (not UTC), for the greeting.
pub fn local_hour() -> u32 {
    chrono::Timelike::hour(&chrono::Local::now())
}

/// What the page shows, read once when it opens.
#[derive(Clone, Default)]
pub struct HomeData {
    /// The last 7 days, oldest first: the day and the milliseconds listened.
    pub week: Vec<(String, u64)>,
    /// Different songs played in those days. RyM keeps 300 recent songs: that is the most seen.
    pub songs: usize,
    pub recap: rymplayer::stats::Recap,
    pub year: rymplayer::stats::Year,
    /// Recently played.
    pub again: Vec<Track>,
    /// The AI picks RyM kept last (no asking the AI here).
    pub picks: Vec<Track>,
}

/// The songs in `ai-picks.json`, which holds `(when, songs)`; none if it can't be read.
pub fn parse_picks(text: &str) -> Vec<Track> {
    serde_json::from_str::<(u64, Vec<Track>)>(text).map(|kept| kept.1).unwrap_or_default()
}

/// How many of the songs last played at these times fall on `first_day` or after it.
fn songs_since(first_day: &str, last_played: impl Iterator<Item = u64>) -> usize {
    last_played.filter(|&at| rymplayer::stats::day_of(at).as_str() >= first_day).count()
}

/// Reads everything from RyM's files: slow, run it off the window's thread.
pub fn load() -> HomeData {
    // (RyM's second number is every play ever counted, not the week's: not shown.)
    let (week, _) = rymplayer::stats::week();
    let songs = week.first().map_or(0, |(first, _)| songs_since(first, rymplayer::recent::load().iter().map(|p| p.last)));
    HomeData {
        week,
        songs,
        recap: rymplayer::stats::recap(),
        year: rymplayer::stats::wrapped(),
        again: rymplayer::recent::tracks(),
        picks: std::fs::read_to_string(rymplayer::data_dir().join("ai-picks.json")).map(|t| parse_picks(&t)).unwrap_or_default(),
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    /// The next songs: a card plays that song of the list already open.
    UpNext,
    Songs,
    Artists,
}

/// One card: a song (with its track) or an artist (without).
#[derive(Clone)]
pub struct Card {
    pub label: String,
    pub sub: String,
    pub track: Option<Track>,
}

#[derive(Clone)]
pub struct Row {
    pub title: String,
    pub kind: Kind,
    pub cards: Vec<Card>,
}

/// The rows to draw, in order; a row with nothing in it is left out.
pub fn rows(h: &HomeData, up_next: &[Track], ar: bool) -> Vec<Row> {
    let song = |t: &Track| Card { label: t.title.clone(), sub: t.artist.clone(), track: Some(t.clone()) };
    let songs = |list: &[Track]| list.iter().take(30).map(song).collect::<Vec<_>>();
    let top_songs = h
        .recap
        .top_songs
        .iter()
        .map(|(t, n)| Card { sub: if ar { format!("{n} تشغيلة") } else { format!("{n} plays") }, ..song(t) })
        .collect();
    let artists = h
        .recap
        .top_artists
        .iter()
        .map(|(name, hours)| Card { label: name.clone(), sub: if ar { format!("{hours:.1} س") } else { format!("{hours:.1} h") }, track: None })
        .collect();
    let t = |a: &'static str, e: &'static str| (if ar { a } else { e }).to_string();
    [
        (t("القادم", "Up next"), Kind::UpNext, songs(up_next)),
        (t("أكثر أغانيك هذا الشهر", "Your top songs this month"), Kind::Songs, top_songs),
        (t("أكثر فنانيك", "Your top artists"), Kind::Artists, artists),
        (t("ارجع استمع", "Listen again"), Kind::Songs, songs(&h.again)),
        (t("اختيارات الذكاء الاصطناعي", "AI picks"), Kind::Songs, songs(&h.picks)),
    ]
    .into_iter()
    .filter(|(_, _, cards)| !cards.is_empty())
    .map(|(title, kind, cards)| Row { title, kind, cards })
    .collect()
}

/// RyM's "For you" page (`rymplayer::feed`) as rows, a row per shelf in the page's order.
pub fn feed_rows(feed: &[Track], ar: bool) -> Vec<Row> {
    use rymplayer::feed::{AI_PICKS, FOR_YOU, MORE_FOR_YOU, RECENTLY_PLAYED};
    let mut rows: Vec<Row> = Vec::new();
    // shortcut: songs only; a shelf's playlists and albums need a card that opens them.
    for t in feed.iter().filter(|t| t.link.is_none() && !matches!(t.album.as_str(), "" | RECENTLY_PLAYED | AI_PICKS)) {
        let title = match t.album.as_str() {
            FOR_YOU if ar => "إلك",
            MORE_FOR_YOU if ar => "المزيد إلك",
            name => name,
        };
        let card = Card { label: t.title.clone(), sub: t.artist.clone(), track: Some(t.clone()) };
        match rows.iter_mut().find(|r| r.title == title) {
            Some(row) => row.cards.push(card),
            None => rows.push(Row { title: title.to_string(), kind: Kind::Songs, cards: vec![card] }),
        }
    }
    // Each row draws one screenful of cards; four shelves keep the page a page.
    rows.truncate(4);
    rows.iter_mut().for_each(|r| r.cards.truncate(30));
    rows
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_for_you_page_becomes_a_row_per_shelf() {
        let shelf = |id: &str, album: &str| Track { album: album.into(), ..track(id) };
        let mut list = shelf("p", "For you");
        list.link = Some(rymplayer::api::Link::Playlist("x".into()));
        let feed = vec![
            shelf("r", rymplayer::feed::RECENTLY_PLAYED),
            shelf("a", rymplayer::feed::FOR_YOU),
            list,
            shelf("ai", rymplayer::feed::AI_PICKS),
            shelf("q", "Quick picks"),
            shelf("b", rymplayer::feed::FOR_YOU),
        ];
        let got: Vec<(String, Vec<String>)> = super::feed_rows(&feed, true).into_iter().map(|r| (r.title, r.cards.into_iter().map(|c| c.track.unwrap().video_id).collect())).collect();
        // Songs only (a playlist can't be played from a card); "Recently played" and the AI's picks have rows already.
        assert_eq!(got, [("إلك".to_string(), vec!["a".to_string(), "b".to_string()]), ("Quick picks".to_string(), vec!["q".to_string()])]);
    }

    #[test]
    fn the_week_counts_only_songs_played_in_its_days() {
        let day = 86_400;
        let now = 1_800_000_000;
        let first = rymplayer::stats::day_of(now - 6 * day);
        assert_eq!(super::songs_since(&first, [now, now - 3 * day, now - 6 * day, now - 7 * day, now - 30 * day].into_iter()), 3);
        assert_eq!(super::songs_since(&first, std::iter::empty()), 0);
    }

    use super::*;

    fn track(id: &str) -> Track {
        Track {
            video_id: id.into(),
            title: format!("title {id}"),
            artist: String::new(),
            album: String::new(),
            duration: String::new(),
            thumb: None,
            album_id: None,
            artist_id: None,
            link: None,
        }
    }

    fn days(ms: &[u64]) -> Vec<(String, u64)> {
        ms.iter().enumerate().map(|(i, m)| (format!("d{i}"), *m)).collect()
    }

    #[test]
    fn week_bars_scales_to_the_busiest_day() {
        assert_eq!(week_bars(&days(&[0, 1_800_000, 3_600_000])), vec![0.08, 0.5, 1.0]);
    }

    #[test]
    fn week_bars_all_zero() {
        assert_eq!(week_bars(&days(&[0, 0, 0, 0, 0, 0, 0])), vec![0.08; 7]);
    }

    #[test]
    fn hours_minutes_splits() {
        assert_eq!(hours_minutes(7 * 3_600_000 + 20 * 60_000), (7, 20));
        assert_eq!(hours_minutes(0), (0, 0));
    }

    #[test]
    fn greeting_by_local_hour() {
        for h in [5, 11] {
            assert_eq!(greeting(h, true), "صباح الخير");
            assert_eq!(greeting(h, false), "Good morning");
        }
        for h in [12, 22, 3] {
            assert_eq!(greeting(h, true), "مساء الخير");
            assert_eq!(greeting(h, false), "Good evening");
        }
    }

    #[test]
    fn artist_initial_skips_symbols() {
        assert_eq!(artist_initial("(G)I-DLE"), 'G');
        assert_eq!(artist_initial("فيروز"), 'ف');
        assert_eq!(artist_initial(""), '?');
        assert_eq!(artist_initial("🎵🎵"), '?');
    }

    #[test]
    fn cards_that_fit_never_zero() {
        assert_eq!(cards_that_fit(0.0, 140.0, 12.0), 1);
        assert_eq!(cards_that_fit(100.0, 140.0, 12.0), 1);
        assert_eq!(cards_that_fit(5000.0, 140.0, 12.0), 32);
    }

    #[test]
    fn listened_ms_is_capped_and_paused_is_zero() {
        assert_eq!(listened_ms(0.016, true), 16);
        assert_eq!(listened_ms(5.0, true), 5000);
        assert_eq!(listened_ms(120.0, true), 5000);
        assert_eq!(listened_ms(0.5, false), 0);
    }

    fn full() -> (HomeData, Vec<Track>) {
        let mut h = HomeData::default();
        h.recap.top_songs = vec![(track("s1"), 12), (track("s2"), 3)];
        h.recap.top_artists = vec![("Fairuz".into(), 2.5)];
        h.again = vec![track("r1")];
        h.picks = vec![track("p1")];
        (h, vec![track("n1"), track("n2")])
    }

    #[test]
    fn parse_picks_reads_the_cached_file() {
        let text = serde_json::to_string(&(1_797_632_212u64, vec![track("a")])).unwrap();
        let got = parse_picks(&text);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].video_id, "a");
        assert!(parse_picks("not json").is_empty());
        assert!(parse_picks("").is_empty());
    }

    #[test]
    fn rows_order_and_titles() {
        let (h, next) = full();
        let r = rows(&h, &next, true);
        let titles: Vec<&str> = r.iter().map(|r| r.title.as_str()).collect();
        assert_eq!(titles, ["القادم", "أكثر أغانيك هذا الشهر", "أكثر فنانيك", "ارجع استمع", "اختيارات الذكاء الاصطناعي"]);
        assert_eq!(r[1].cards[0].sub, "12 تشغيلة");
        assert_eq!(r[2].kind, Kind::Artists);
        assert_eq!(r[2].cards[0].sub, "2.5 س");
        assert!(r[2].cards[0].track.is_none());
        assert_eq!(r[0].cards.len(), 2);
        assert_eq!(rows(&h, &next, false)[0].title, "Up next");
    }

    #[test]
    fn up_next_indices_are_the_shown_positions() {
        assert_eq!(up_next_indices(&[5, 2], 8, 0), [0, 5, 2, 1, 3, 4, 6, 7]);
        assert_eq!(up_next_indices(&[99, 3], 8, 0)[..3], [0, 3, 1]);
        assert!(up_next_indices(&[], 0, 0).is_empty());
        assert_eq!(up_next_indices(&[], 30, 2).len(), 12);
    }

    #[test]
    fn the_first_row_is_the_up_next_row() {
        let (h, next) = full();
        assert_eq!(rows(&h, &next, true)[0].kind, Kind::UpNext);
    }

    #[test]
    fn rows_skip_empty() {
        assert!(rows(&HomeData::default(), &[], true).is_empty());
    }
}
