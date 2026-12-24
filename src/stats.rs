//! Listening stats kept on this computer: time listened (in all, and per month per artist), and
//! with the play counts of `recent`, the "Your recap" page: top songs, top artists this month,
//! hours listened. Time is added up in memory and written once a minute (and when the app
//! closes), never on every tick. Saved as `stats.json` in the data folder.

use std::collections::BTreeMap;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::api::Track;

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
struct Month {
    ms: u64,
    /// Artist -> milliseconds listened.
    artists: BTreeMap<String, u64>,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
struct Stats {
    total_ms: u64,
    /// "2026-11" -> that month.
    months: BTreeMap<String, Month>,
    /// "2026-11-30" -> milliseconds that day (the week's bars), the last 14 days kept.
    #[serde(default)]
    days: BTreeMap<String, u64>,
}

/// Time listened since the last write: artist -> ms.
static PENDING: Mutex<BTreeMap<String, u64>> = Mutex::new(BTreeMap::new());

fn path() -> std::path::PathBuf {
    crate::data_dir().join("stats.json")
}

fn load() -> Stats {
    std::fs::read_to_string(path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// The same time moved by this computer's time zone, so days and months begin at local midnight
/// (in Baghdad, a song at 01:00 is today's, not yesterday's as in UTC).
fn local(secs: u64) -> u64 {
    let offset = chrono::DateTime::from_timestamp(secs as i64, 0).map_or(0, |d| d.with_timezone(&chrono::Local).offset().local_minus_utc());
    secs.saturating_add_signed(offset as i64)
}

/// "2026-11-30" for a time (seconds since 1970), the day in this computer's time zone.
pub fn day_of(secs: u64) -> String {
    let (y, m, d) = civil(local(secs));
    format!("{y}-{m:02}-{d:02}")
}

/// The year, month and day of a time (seconds since 1970, UTC).
fn civil(secs: u64) -> (i64, i64, i64) {
    // Days to a civil date (Howard Hinnant's algorithm).
    let z = (secs / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// The last 7 days' listening, oldest first: (day, milliseconds); and every play counted.
pub fn week() -> (Vec<(String, u64)>, u32) {
    flush();
    let s = load();
    let now = crate::updates::now();
    let days = (0..7u64).rev().map(|back| day_of(now.saturating_sub(back * 86_400))).map(|d| (d.clone(), s.days.get(&d).copied().unwrap_or(0))).collect();
    let plays = crate::recent::load().iter().map(|p| p.plays).sum();
    (days, plays)
}

/// "2026-11" for a time (seconds since 1970), the month in this computer's time zone.
pub fn month_of(secs: u64) -> String {
    let (y, m, _) = civil(local(secs));
    format!("{y}-{m:02}")
}

fn artist_of(t: &Track) -> String {
    t.artist.split([',', '&']).next().unwrap_or_default().trim().to_string()
}

/// `ms` of `t` were listened to (added up; written by [`flush`]).
pub fn listened(t: &Track, ms: u64) {
    if ms == 0 {
        return;
    }
    if let Ok(mut p) = PENDING.lock() {
        *p.entry(artist_of(t)).or_default() += ms;
    }
}

/// Writes the time added up since the last write.
pub fn flush() {
    let pending = match PENDING.lock() {
        Ok(mut p) if !p.is_empty() => std::mem::take(&mut *p),
        _ => return,
    };
    let now = crate::updates::now();
    let written = crate::update_json(&path(), |s: &mut Stats| add(s, &pending, now));
    // Not written (the file couldn't be read): kept for the next time.
    if !written && let Ok(mut p) = PENDING.lock() {
        for (artist, ms) in pending {
            *p.entry(artist).or_default() += ms;
        }
    }
}

/// `pending` (artist -> ms) added to `s`, on the day and month of `now`.
fn add(s: &mut Stats, pending: &BTreeMap<String, u64>, now: u64) {
    let today: u64 = pending.values().sum();
    *s.days.entry(day_of(now)).or_default() += today;
    let oldest = day_of(now.saturating_sub(14 * 86_400));
    s.days.retain(|d, _| *d >= oldest);
    let month = s.months.entry(month_of(now)).or_default();
    for (artist, &ms) in pending {
        s.total_ms += ms;
        month.ms += ms;
        if !artist.is_empty() {
            *month.artists.entry(artist.clone()).or_default() += ms;
        }
    }
}

/// The "Your recap" page.
#[derive(Debug, Clone, Default)]
pub struct Recap {
    pub hours_total: f32,
    pub hours_month: f32,
    /// Most played songs, with their plays.
    pub top_songs: Vec<(Track, u32)>,
    /// Artists listened to most this month, with hours.
    pub top_artists: Vec<(String, f32)>,
}

/// RyM Wrapped: this year in numbers (from the months kept).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Year {
    /// "2026".
    pub year: String,
    pub hours: f32,
    /// The year's artists, most listened first, with hours.
    pub top_artists: Vec<(String, f32)>,
    /// The month listened to most ("2026-08") and its hours.
    pub busiest_month: Option<(String, f32)>,
}

pub fn wrapped() -> Year {
    flush();
    let now = month_of(crate::updates::now());
    year_of(&load(), &now[..4])
}

fn year_of(s: &Stats, year: &str) -> Year {
    let prefix = format!("{year}-");
    let mut ms = 0u64;
    let mut artists: BTreeMap<String, u64> = BTreeMap::new();
    let mut busiest: Option<(String, u64)> = None;
    for (name, m) in s.months.iter().filter(|(k, _)| k.starts_with(&prefix)) {
        ms += m.ms;
        for (a, t) in &m.artists {
            *artists.entry(a.clone()).or_default() += t;
        }
        if busiest.as_ref().is_none_or(|b| m.ms > b.1) {
            busiest = Some((name.clone(), m.ms));
        }
    }
    let mut top: Vec<(String, u64)> = artists.into_iter().filter(|(a, _)| !a.is_empty()).collect();
    top.sort_by_key(|a| std::cmp::Reverse(a.1));
    let hours = |ms: u64| ms as f32 / 3_600_000.0;
    Year {
        year: year.to_string(),
        hours: hours(ms),
        top_artists: top.into_iter().take(10).map(|(a, t)| (a, hours(t))).collect(),
        busiest_month: busiest.filter(|b| b.1 > 0).map(|(n, t)| (n, hours(t))),
    }
}

pub fn recap() -> Recap {
    flush();
    let s = load();
    let month = s.months.get(&month_of(crate::updates::now())).cloned().unwrap_or_default();
    let mut artists: Vec<(String, u64)> = month.artists.into_iter().collect();
    artists.sort_by_key(|a| std::cmp::Reverse(a.1));
    let mut played = crate::recent::load();
    played.sort_by(|a, b| b.plays.cmp(&a.plays).then(b.last.cmp(&a.last)));
    Recap {
        hours_total: s.total_ms as f32 / 3_600_000.0,
        hours_month: month.ms as f32 / 3_600_000.0,
        top_songs: played.into_iter().take(10).map(|p| (p.track, p.plays)).collect(),
        top_artists: artists.into_iter().take(10).map(|(a, ms)| (a, ms as f32 / 3_600_000.0)).collect(),
    }
}

/// A month in numbers, for the recap shown once when the next month starts.
#[derive(Debug, Clone, PartialEq)]
pub struct MonthRecap {
    /// "2026-11".
    pub month: String,
    pub hours: f32,
    /// The month's artists, most listened first, with hours.
    pub top_artists: Vec<(String, f32)>,
}

/// Last month's recap; None when nothing was played then (a minute at least).
pub fn last_month() -> Option<MonthRecap> {
    flush();
    month_recap(&load(), &prev_month(&month_of(crate::updates::now())))
}

fn month_recap(s: &Stats, key: &str) -> Option<MonthRecap> {
    let m = s.months.get(key).filter(|m| m.ms >= 60_000)?;
    let mut artists: Vec<(String, u64)> = m.artists.clone().into_iter().collect();
    artists.sort_by_key(|a| std::cmp::Reverse(a.1));
    Some(MonthRecap {
        month: key.to_string(),
        hours: m.ms as f32 / 3_600_000.0,
        top_artists: artists.into_iter().take(5).map(|(a, ms)| (a, ms as f32 / 3_600_000.0)).collect(),
    })
}

/// "2026-11" -> "2026-10"; January goes back to December of the year before.
pub fn prev_month(m: &str) -> String {
    let (y, mo) = m.split_once('-').and_then(|(y, mo)| Some((y.parse::<i32>().ok()?, mo.parse::<u32>().ok()?))).unwrap_or((1970, 1));
    if mo <= 1 { format!("{}-12", y - 1) } else { format!("{y}-{:02}", mo - 1) }
}

#[cfg(test)]
mod tests {
    #[test]
    fn last_month_comes_before_this_one() {
        assert_eq!(super::prev_month("2026-12"), "2026-11");
        assert_eq!(super::prev_month("2027-01"), "2026-12");
        let mut s = super::Stats::default();
        let nov = s.months.entry("2026-11".into()).or_default();
        nov.ms = 7_200_000;
        nov.artists.insert("Adele".into(), 1_800_000);
        nov.artists.insert("Fairuz".into(), 5_400_000);
        let r = super::month_recap(&s, "2026-11").unwrap();
        assert_eq!(r.hours, 2.0);
        assert_eq!(r.top_artists[0].0, "Fairuz");
        assert!(super::month_recap(&s, "2026-10").is_none());
    }

    #[test]
    fn months() {
        assert_eq!(super::civil(0), (1970, 1, 1));
        assert_eq!(super::civil(1_793_000_000).1, 10);
        assert_eq!(super::civil(1_793_600_000).1, 11);
    }

    #[test]
    fn days_follow_the_local_clock() {
        use chrono::{Local, TimeZone};
        // 00:30 local time on 2026-12-03 is that day here, whatever the time zone.
        let t = Local.with_ymd_and_hms(2026, 12, 3, 0, 30, 0).single().unwrap().timestamp() as u64;
        assert_eq!(super::day_of(t), "2026-12-03");
        assert_eq!(super::month_of(t), "2026-12");
    }
}

#[cfg(test)]
mod wrapped_tests {
    use super::*;

    #[test]
    fn the_year_from_its_months() {
        let mut s = Stats::default();
        let month = |ms: u64, artists: &[(&str, u64)]| Month { ms, artists: artists.iter().map(|(a, t)| (a.to_string(), *t)).collect() };
        s.months.insert("2026-01".into(), month(3_600_000, &[("Daft Punk", 3_600_000)]));
        s.months.insert("2026-08".into(), month(9_000_000, &[("Daft Punk", 1_800_000), ("Linkin Park", 7_200_000)]));
        s.months.insert("2025-12".into(), month(36_000_000, &[("Old", 36_000_000)]));
        let y = year_of(&s, "2026");
        assert_eq!(y.hours, 3.5);
        assert_eq!(y.top_artists[0], ("Linkin Park".to_string(), 2.0));
        assert_eq!(y.top_artists[1], ("Daft Punk".to_string(), 1.5));
        assert_eq!(y.busiest_month, Some(("2026-08".to_string(), 2.5)));
        assert_eq!(year_of(&s, "2024"), Year { year: "2024".into(), ..Default::default() });
    }
}
