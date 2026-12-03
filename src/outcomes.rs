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
        artist: t.artist.split([',', '&']).next().unwrap_or_default().trim().to_string(),
        source: source_of(&t.video_id).to_string(),
        listened,
        length,
        good: is_good(listened, length),
        hour,
        weekday,
        at_start: STARTED.lock().ok().and_then(|s| s.as_ref().and_then(|m| m.get(&t.video_id).copied())).unwrap_or_default(),
    };
    let Ok(line) = serde_json::to_string(&o) else { return };
    let _one = FILE.lock();
    let _ = std::fs::create_dir_all(crate::data_dir());
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path()) {
        let _ = writeln!(f, "{line}");
    }
    trim();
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
    let tmp = path().with_extension("jsonl.tmp");
    if std::fs::write(&tmp, kept).is_ok() {
        let _ = std::fs::rename(&tmp, path());
    }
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
static CACHE: Mutex<Option<(Instant, HashMap<String, f32>)>> = Mutex::new(None);

/// A source's weight (see [`weights_of`]).
pub fn source_weight(source: &str) -> f32 {
    let Ok(mut c) = CACHE.lock() else { return 1.0 };
    if c.as_ref().is_none_or(|(at, _)| at.elapsed() > Duration::from_secs(600)) {
        *c = Some((Instant::now(), weights_of(&load())));
    }
    c.as_ref().and_then(|(_, w)| w.get(source).copied()).unwrap_or(1.0)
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
    fn lines_round_trip() {
        let o = end(HOME, true);
        let text = serde_json::to_string(&o).unwrap() + "\nnot json\n";
        assert_eq!(parse(&text), vec![o]);
    }
}
