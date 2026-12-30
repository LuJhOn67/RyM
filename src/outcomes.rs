//! What became of RaM points' suggestions: each song's end (heard or skipped) with where it was
//! suggested from (its radio, the liked songs, Home, the AI's order, or picked by hand), kept in
//! `outcomes.jsonl`. From it each source's success rate, so the sources that work for this
//! listener count for more in Up next (learned, not fixed numbers); and it is the record the
//! algorithm's lab replays.

use std::collections::HashMap;
use std::io::Write;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::api::Track;

/// Where a song was suggested from.
pub const RADIO: &str = "radio";
pub const LIKED: &str = "liked";
pub const HOME: &str = "home";
pub const AI: &str = "ai";
pub const MANUAL: &str = "manual";
pub const SOURCES: [&str; 5] = [RADIO, LIKED, HOME, AI, MANUAL];

/// One song's end.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Outcome {
    /// When it ended (seconds since 1970).
    pub at: u64,
    pub id: String,
    pub artist: String,
    pub source: String,
    /// Seconds heard, of `length`.
    pub listened: f32,
    pub length: f32,
    /// Heard enough to count as liked here (not skipped, at least half or 90 s).
    pub good: bool,
    /// The local hour (0-23) and weekday (0 Sunday ... 6 Saturday) it played at.
    pub hour: u8,
    pub weekday: u8,
    /// What RaM points knew when the song started (for the lab).
    #[serde(default)]
    pub at_start: Features,
}

/// What RaM points knew about a song when it started: its points and its artist's, how often it
/// played before, and how many hours ago it last did (-1: never).
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq)]
pub struct Features {
    pub song_points: f32,
    pub artist_points: f32,
    pub plays: u32,
    pub hours_since: f32,
}

/// Song id -> what was known when it started.
static STARTED: Mutex<Option<HashMap<String, Features>>> = Mutex::new(None);

/// A song started: what RaM points knew about it then, for its end's record.
pub fn started(id: &str, f: Features) {
    if let Ok(mut s) = STARTED.lock() {
        let map = s.get_or_insert_with(HashMap::new);
        if map.len() > 500 {
            map.clear();
        }
        map.insert(id.to_string(), f);
    }
}

/// Song id -> the source that last suggested it.
static SUGGESTED: Mutex<Option<HashMap<String, &'static str>>> = Mutex::new(None);

/// These songs were just suggested by `source` (Up next, Home, the AI's order...). A later
/// suggestion of the same song wins.
pub fn suggested<'a>(ids: impl IntoIterator<Item = &'a str>, source: &'static str) {
    if let Ok(mut s) = SUGGESTED.lock() {
        let map = s.get_or_insert_with(HashMap::new);
        if map.len() > 5000 {
            map.clear();
        }
        for id in ids {
            map.insert(id.to_string(), source);
        }
    }
}

/// Where this song came from (picked by hand when no suggestion is known).
pub fn source_of(id: &str) -> &'static str {
    SUGGESTED.lock().ok().and_then(|s| s.as_ref().and_then(|m| m.get(id).copied())).unwrap_or(MANUAL)
}

/// This listening session (ends until a 45-minute break): artists skipped, and the energies of
/// the songs skipped, so Up next steers away from them for now (their points stay as they are).
#[derive(Default)]
struct Session {
    last: u64,
    artist_skips: HashMap<String, u32>,
    skip_energies: Vec<f32>,
}

static SESSION: Mutex<Option<Session>> = Mutex::new(None);
const SESSION_GAP: u64 = 45 * 60;

fn session_saw(o: &Outcome) {
    let Ok(mut g) = SESSION.lock() else { return };
    let s = g.get_or_insert_with(Session::default);
    if o.at.saturating_sub(s.last) > SESSION_GAP {
        *s = Session::default();
    }
    s.last = o.at;
    if crate::ram_points::is_skip(o.listened, o.length) {
        *s.artist_skips.entry(crate::radio::first_artist(&o.artist)).or_default() += 1;
        if let Some(f) = crate::feel::get(&o.id) {
            s.skip_energies.push(f.energy);
            if s.skip_energies.len() > 6 {
                s.skip_energies.remove(0);
            }
        }
    }
}

/// Points this session takes from a song: its artist skipped once (-8) or twice and more (-25),
/// and its energy close to two or more of the songs skipped (-10).
pub fn session_penalty(artist: &str, energy: Option<f32>) -> i32 {
    let Ok(g) = SESSION.lock() else { return 0 };
    let Some(s) = g.as_ref().filter(|s| crate::updates::now().saturating_sub(s.last) <= SESSION_GAP) else { return 0 };
    let mut p = match s.artist_skips.get(artist).copied().unwrap_or(0) {
        0 => 0,
        1 => -8,
        _ => -25,
    };
    if let Some(e) = energy
        && s.skip_energies.iter().filter(|x| (*x - e).abs() < 0.12).count() >= 2
    {
        p -= 10;
    }
    p
}

/// The weekend in Iraq and much of the Arab world: Friday and Saturday.
fn weekend(weekday: u8) -> bool {
    weekday == 5 || weekday == 6
}

/// Each artist's heard / all ends on weekend days and on the other days.
pub fn day_kinds_of(outcomes: &[Outcome]) -> HashMap<String, [u32; 4]> {
    let mut out: HashMap<String, [u32; 4]> = HashMap::new();
    for o in outcomes {
        // first_artist: ends written before 7.7 kept the name as shown.
        let e = out.entry(crate::radio::first_artist(&o.artist)).or_default();
        let at = if weekend(o.weekday) { 0 } else { 2 };
        e[at + 1] += 1;
        if o.good {
            e[at] += 1;
        }
    }
    out
}

/// Points for an artist on this kind of day: heard clearly more on it than on the other kind
/// (+6), or clearly less (-4); nothing until there are 4 ends of each kind.
pub fn day_boost_from(kinds: &HashMap<String, [u32; 4]>, artist: &str, weekday: u8) -> i32 {
    let Some(&[gw, aw, gd, ad]) = kinds.get(artist) else { return 0 };
    if aw < 4 || ad < 4 {
        return 0;
    }
    let (rate_we, rate_wd) = (gw as f32 / aw as f32, gd as f32 / ad as f32);
    let (mine, other) = if weekend(weekday) { (rate_we, rate_wd) } else { (rate_wd, rate_we) };
    if mine > other + 0.2 {
        6
    } else if mine + 0.2 < other {
        -4
    } else {
        0
    }
}

/// Heard enough to count as a good suggestion.
pub fn is_good(listened: f32, length: f32) -> bool {
    !crate::ram_points::is_skip(listened, length) && (listened >= 90.0 || (length > 0.0 && listened >= length * 0.5))
}

fn path() -> std::path::PathBuf {
    crate::data_dir().join("outcomes.jsonl")
}

/// The most ends kept (older ones are dropped when the file grows past a quarter more).
const KEPT: usize = 20_000;

static FILE: Mutex<()> = Mutex::new(());

/// A song ended after `listened` of `length` seconds: written down with its source.
pub fn record(t: &Track, listened: f32, length: f32) {
    if t.video_id.is_empty() || length <= 0.0 {
        return;
    }
    let now = crate::updates::now();
    let (hour, weekday) = local_hour_weekday(now);
    let o = Outcome {
        at: now,
        id: t.video_id.clone(),
        // The same key Up next looks artists up by.
        artist: crate::radio::first_artist(&t.artist),
        source: source_of(&t.video_id).to_string(),
        listened,
        length,
        good: is_good(listened, length),
        hour,
        weekday,
        at_start: STARTED.lock().ok().and_then(|s| s.as_ref().and_then(|m| m.get(&t.video_id).copied())).unwrap_or_default(),
    };
    session_saw(&o);
    let Ok(line) = serde_json::to_string(&o) else { return };
    let _one = FILE.lock();
    let _ = std::fs::create_dir_all(crate::data_dir());
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path()) {
        let _ = writeln!(f, "{line}");
    }
    // Reading the whole log to count it every song is waste: once at start, then every 500 ends.
    static WRITTEN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    if WRITTEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed).is_multiple_of(500) {
        trim();
    }
    if let Ok(mut c) = CACHE.lock() {
        *c = None;
    }
}

/// Keeps the newest [`KEPT`] ends once the file holds a quarter more.
fn trim() {
    let Ok(text) = std::fs::read_to_string(path()) else { return };
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() <= KEPT + KEPT / 4 {
        return;
    }
    let kept = lines[lines.len() - KEPT..].join("\n") + "\n";
    let _ = crate::write_atomic(&path(), kept);
}

/// Every end kept, oldest first.
pub fn load() -> Vec<Outcome> {
    std::fs::read_to_string(path()).map(|t| parse(&t)).unwrap_or_default()
}

fn parse(text: &str) -> Vec<Outcome> {
    text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}

/// Each source's weight from its success rate next to all sources' (1 = average; 0.6 to 1.5).
/// A source with few ends stays near 1 (a prior of 4 ends at the average rate).
pub fn weights_of(outcomes: &[Outcome]) -> HashMap<String, f32> {
    let all = outcomes.len() as f32;
    let good_all = outcomes.iter().filter(|o| o.good).count() as f32;
    let rate_all = if all > 0.0 { (good_all + 2.0) / (all + 4.0) } else { 0.5 };
    let mut out = HashMap::new();
    for source in SOURCES {
        let mine: Vec<&Outcome> = outcomes.iter().filter(|o| o.source == source).collect();
        let good = mine.iter().filter(|o| o.good).count() as f32;
        let rate = (good + 4.0 * rate_all) / (mine.len() as f32 + 4.0);
        out.insert(source.to_string(), (rate / rate_all).clamp(0.6, 1.5));
    }
    out
}

/// The weights, worked out again at most every 10 minutes (and after each new end).
/// The sources' weights and the artists' day kinds, worked out again at most every 10 minutes.
/// What the ends taught, read again every 10 minutes.
struct Learned {
    at: Instant,
    weights: HashMap<String, f32>,
    days: HashMap<String, [u32; 4]>,
    hours: HashMap<String, [u32; 8]>,
}
static CACHE: Mutex<Option<Learned>> = Mutex::new(None);

fn learned<T>(f: impl FnOnce(&Learned) -> T) -> Option<T> {
    let mut c = CACHE.lock().ok()?;
    if c.as_ref().is_none_or(|l| l.at.elapsed() > Duration::from_secs(600)) {
        let all = load();
        *c = Some(Learned { at: Instant::now(), weights: weights_of(&all), days: day_kinds_of(&all), hours: hour_kinds_of(&all) });
    }
    c.as_ref().map(f)
}

/// A source's weight (see [`weights_of`]).
pub fn source_weight(source: &str) -> f32 {
    learned(|l| l.weights.get(source).copied().unwrap_or(1.0)).unwrap_or(1.0)
}

/// An artist's heard and all ends (every day).
pub fn artist_record(artist: &str) -> (u32, u32) {
    learned(|l| l.days.get(artist).map_or((0, 0), |k| (k[0] + k[2], k[1] + k[3]))).unwrap_or((0, 0))
}

/// A draw from Beta(`a`, `b`) for whole `a` and `b` (the `a`-th smallest of `a + b - 1` uniform
/// draws), with both scaled down to 30 at most; `uniform` gives draws in 0..1.
pub fn beta_draw(a: u32, b: u32, mut uniform: impl FnMut() -> f32) -> f32 {
    let (a, b) = (a.max(1), b.max(1));
    let k = (a + b).max(1) as f32 / 60.0;
    let (a, b) = if k > 1.0 { (((a as f32) / k).round().max(1.0) as u32, ((b as f32) / k).round().max(1.0) as u32) } else { (a, b) };
    let mut u: Vec<f32> = (0..a + b - 1).map(|_| uniform()).collect();
    if a as usize > u.len() { return 0.5; }
    let (_, selected, _) = u.select_nth_unstable_by(a as usize - 1, f32::total_cmp);
    *selected
}

/// An artist's points for today's kind of day (see [`day_boost_from`]).
pub fn day_boost(artist: &str) -> i32 {
    let (_, weekday) = local_hour_weekday(crate::updates::now());
    learned(|l| day_boost_from(&l.days, artist, weekday)).unwrap_or(0)
}

/// The parts of the day, by [`part_of_day`].
pub const PARTS: [&str; 4] = ["Night", "Morning", "Afternoon", "Evening"];

/// The part of the day an hour is in: 0 night (0-5), 1 morning, 2 afternoon, 3 evening.
pub fn part_of_day(hour: u8) -> usize {
    (hour as usize / 6).min(3)
}

/// Each artist's heard / all ends in each part of the day.
pub fn hour_kinds_of(outcomes: &[Outcome]) -> HashMap<String, [u32; 8]> {
    let mut out: HashMap<String, [u32; 8]> = HashMap::new();
    for o in outcomes {
        // first_artist: ends written before 7.7 kept the name as shown.
        let e = out.entry(crate::radio::first_artist(&o.artist)).or_default();
        let at = part_of_day(o.hour) * 2;
        e[at + 1] += 1;
        if o.good {
            e[at] += 1;
        }
    }
    out
}

/// Points for an artist in this part of the day: heard clearly more in it than at other times
/// (+6), or clearly less (-4); nothing until there are 4 ends in it and 4 at other times.
pub fn hour_boost_from(kinds: &HashMap<String, [u32; 8]>, artist: &str, hour: u8) -> i32 {
    let Some(k) = kinds.get(artist) else { return 0 };
    let p = part_of_day(hour);
    let (good, all) = (k[p * 2], k[p * 2 + 1]);
    let (good_rest, all_rest) = (0..4).filter(|&q| q != p).fold((0, 0), |(g, a), q| (g + k[q * 2], a + k[q * 2 + 1]));
    if all < 4 || all_rest < 4 {
        return 0;
    }
    let (here, rest) = (good as f32 / all as f32, good_rest as f32 / all_rest as f32);
    if here > rest + 0.2 {
        6
    } else if here + 0.2 < rest {
        -4
    } else {
        0
    }
}

/// An artist's points for this part of the day (see [`hour_boost_from`]).
pub fn hour_boost(artist: &str) -> i32 {
    let (hour, _) = local_hour_weekday(crate::updates::now());
    learned(|l| hour_boost_from(&l.hours, artist, hour)).unwrap_or(0)
}

/// The part of the day an artist is heard best in, when one stands out (for its tags).
pub fn best_part(artist: &str) -> Option<usize> {
    learned(|l| (0..4).find(|&p| hour_boost_from(&l.hours, artist, p as u8 * 6) > 0)).flatten()
}

/// The local hour and weekday (0 Sunday) of a time, in the system's time zone.
pub fn local_hour_weekday(unix_secs: u64) -> (u8, u8) {
    use chrono::{Datelike, Timelike};
    chrono::DateTime::from_timestamp(unix_secs as i64, 0)
        .map(|d| d.with_timezone(&chrono::Local))
        .map_or((0, 0), |d| (d.hour() as u8, d.weekday().num_days_from_sunday() as u8))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn end(source: &str, good: bool) -> Outcome {
        Outcome { at: 0, id: "x".into(), artist: "a".into(), source: source.into(), listened: if good { 200.0 } else { 5.0 }, length: 200.0, good, hour: 12, weekday: 1, at_start: Features::default() }
    }

    #[test]
    fn an_artist_heard_at_night_comes_up_at_night() {
        let at = |hour: u8, good: bool| Outcome { hour, ..end("radio", good) };
        let mut o: Vec<Outcome> = (0..5).map(|_| at(23, true)).collect();
        o.extend((0..5).map(|_| at(1, true)));
        o.extend((0..6).map(|_| at(9, false)));
        let k = hour_kinds_of(&o);
        assert_eq!(part_of_day(23), 3);
        assert_eq!(hour_boost_from(&k, "a", 2), 6, "night: all heard");
        assert_eq!(hour_boost_from(&k, "a", 10), -4, "morning: all skipped");
        assert_eq!(hour_boost_from(&k, "b", 2), 0, "nothing known");
        // Too few ends in the afternoon: nothing yet.
        assert_eq!(hour_boost_from(&k, "a", 14), 0);
        // Kept by the key Up next looks up (the name as shown, in older logs, too).
        let shown = Outcome { artist: "Adele, Someone".into(), ..end("radio", true) };
        assert!(hour_kinds_of(&[shown.clone()]).contains_key(&crate::radio::first_artist("Adele")));
        assert!(day_kinds_of(&[shown]).contains_key(&crate::radio::first_artist("Adele")));
    }

    #[test]
    fn a_source_that_works_counts_for_more() {
        let mut o = Vec::new();
        for i in 0..40 {
            o.push(end(RADIO, i % 4 != 0)); // 75% good
            o.push(end(LIKED, i % 4 == 0)); // 25% good
        }
        let w = weights_of(&o);
        assert!(w[RADIO] > 1.2, "{w:?}");
        assert!(w[LIKED] < 0.8, "{w:?}");
        assert!((w[HOME] - 1.0).abs() < 0.01, "a source with no ends stays even: {w:?}");
    }

    #[test]
    fn few_ends_move_little() {
        let o = vec![end(AI, false), end(RADIO, true), end(RADIO, true)];
        let w = weights_of(&o);
        assert!(w[AI] > 0.7 && w[AI] < 1.0, "{w:?}");
    }

    #[test]
    fn good_means_heard_enough() {
        assert!(is_good(100.0, 200.0));
        assert!(!is_good(10.0, 200.0));
        assert!(is_good(95.0, 400.0), "90 s is enough for a long one");
    }

    #[test]
    fn suggested_songs_remember_their_source() {
        suggested(["s1", "s2"], RADIO);
        suggested(["s2"], AI);
        assert_eq!(source_of("s1"), RADIO);
        assert_eq!(source_of("s2"), AI);
        assert_eq!(source_of("never"), MANUAL);
    }

    #[test]
    fn an_artist_heard_more_on_weekends_is_lifted_then() {
        let mut o = Vec::new();
        for i in 0..8 {
            let mut we = end(RADIO, true);
            we.artist = "A".into();
            we.weekday = 5;
            o.push(we);
            let mut wd = end(RADIO, i % 4 == 0);
            wd.artist = "A".into();
            wd.weekday = 2;
            o.push(wd);
        }
        let d = day_kinds_of(&o);
        // Looked up as Up next does: by the artist's key.
        assert_eq!(day_boost_from(&d, "a", 5), 6, "Friday");
        assert_eq!(day_boost_from(&d, "a", 2), -4, "Tuesday");
        assert_eq!(day_boost_from(&d, "nobody", 5), 0);
    }

    #[test]
    fn beta_draws_follow_the_record() {
        let mut seed = 12345u64;
        let mut uniform = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 40) as f32 / (1u64 << 24) as f32
        };
        let good: f32 = (0..400).map(|_| beta_draw(20, 3, &mut uniform)).sum::<f32>() / 400.0;
        let bad: f32 = (0..400).map(|_| beta_draw(3, 20, &mut uniform)).sum::<f32>() / 400.0;
        let unknown: Vec<f32> = (0..400).map(|_| beta_draw(1, 1, &mut uniform)).collect();
        assert!(good > 0.8 && bad < 0.2, "{good} {bad}");
        let spread = unknown.iter().cloned().fold(0f32, f32::max) - unknown.iter().cloned().fold(1f32, f32::min);
        assert!(spread > 0.9, "an unknown artist's draws spread wide: {spread}");
    }

    #[test]
    fn beta_selection_matches_sorting_and_uses_the_same_random_draws() {
        for &(a, b) in &[(0, 0), (1, 1), (2, 8), (20, 3), (29, 31), (1, 100_000), (500, 900)] {
            for seed in 1..=50u64 {
                let mut state = seed;
                let mut draws = Vec::new();
                let selected = beta_draw(a, b, || {
                    state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                    let value = (state >> 40) as f32 / (1u64 << 24) as f32;
                    draws.push(value);
                    value
                });
                let (a, b) = (a.max(1), b.max(1));
                let scale = (a + b).max(1) as f32 / 60.0;
                let (a, b) = if scale > 1.0 { (((a as f32) / scale).round().max(1.0) as u32, ((b as f32) / scale).round().max(1.0) as u32) } else { (a, b) };
                assert_eq!(draws.len(), (a + b - 1) as usize);
                draws.sort_by(f32::total_cmp);
                assert_eq!(selected, draws[a as usize - 1]);
            }
        }
    }

    #[test]
    fn lines_round_trip() {
        let o = end(HOME, true);
        let text = serde_json::to_string(&o).unwrap() + "\nnot json\n";
        assert_eq!(parse(&text), vec![o]);
    }
}
