//! Home's listening history: what was played this week and in each month, for how long, and
//! what was repeated. RyM keeps the time listened (`stats.json`) but not which songs a week or
//! a month had, so the engine keeps that itself in `history/2026-12.json`.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;

use rymplayer::api::Track;
use rymplayer::recent::Played;
use rymplayer::stats::day_of;

use super::{App, FontSystem, Page, ui};

/// A month's file: video id -> the song, and how often it started on each day.
type Month = BTreeMap<String, (Track, BTreeMap<String, u32>)>;

/// What a week or a month held.
#[derive(Default)]
pub(super) struct Period {
    pub ms: u64,
    pub plays: u32,
    /// Most repeated first; 0: heard then, before its repeats were counted.
    pub songs: Vec<(Track, u32)>,
    /// Name and amount: milliseconds when `timed`, else plays.
    pub artists: Vec<(String, u64)>,
    pub timed: bool,
}

fn load(path: &Path) -> std::io::Result<Month> {
    match std::fs::read_to_string(path) {
        Ok(text) => match serde_json::from_str(&text) {
            Ok(month) => Ok(month),
            // Broken: kept beside it (it can still be repaired by hand), and a new one is begun.
            Err(_) => std::fs::rename(path, path.with_extension("bad")).map(|()| Month::new()),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Month::new()),
        // There but unreadable right now: writing would wipe it.
        Err(e) => Err(e),
    }
}

/// `t` started playing at `now` (seconds since 1970), written under `data`.
pub(super) fn played(data: &Path, t: &Track, now: u64) {
    if t.video_id.is_empty() || t.link.is_some() {
        return;
    }
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock();
    let day = day_of(now);
    let path = data.join("history").join(format!("{}.json", &day[..7]));
    let Ok(mut month) = load(&path) else { return };
    let song = month.entry(t.video_id.clone()).or_insert_with(|| (t.clone(), BTreeMap::new()));
    *song.1.entry(day).or_default() += 1;
    if let Ok(json) = serde_json::to_string(&month) {
        let _ = rymplayer::write_atomic(&path, json);
    }
}

/// RyM's `stats.json`, read as it is: its own types are private.
fn stats(data: &Path) -> serde_json::Value {
    std::fs::read_to_string(data.join("stats.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// The months there is anything to show for, newest first.
pub(super) fn months(data: &Path) -> Vec<String> {
    let mut all: std::collections::BTreeSet<String> = stats(data)["months"].as_object().map(|m| m.keys().cloned().collect()).unwrap_or_default();
    let files = std::fs::read_dir(data.join("history")).into_iter().flatten().flatten().map(|e| e.path());
    all.extend(files.filter(|p| p.extension().is_some_and(|x| x == "json")).filter_map(|p| p.file_stem()?.to_str().map(String::from)));
    all.into_iter().rev().collect()
}

/// `list` (name, amount) added up by name, the largest first.
fn ranked(list: impl Iterator<Item = (String, u64)>) -> Vec<(String, u64)> {
    let mut sum: BTreeMap<String, u64> = BTreeMap::new();
    for (name, n) in list.filter(|(name, _)| !name.is_empty()) {
        *sum.entry(name).or_default() += n;
    }
    let mut out: Vec<_> = sum.into_iter().collect();
    out.sort_by_key(|a| std::cmp::Reverse(a.1));
    out
}

/// `month` ("2026-12"), or with None the seven days ending at `now`.
pub(super) fn period(data: &Path, month: Option<&str>, now: u64, recent: &[Played]) -> Period {
    let (first, last) = match month {
        Some(m) => (format!("{m}-01"), format!("{m}-31")),
        None => (day_of(now.saturating_sub(6 * 86_400)), day_of(now)),
    };
    let within = |day: &str| day >= first.as_str() && day <= last.as_str();
    let mut counts: BTreeMap<String, (Track, u32)> = BTreeMap::new();
    for name in months(data).into_iter().filter(|m| m.as_str() >= &first[..7] && m.as_str() <= &last[..7]) {
        for (id, (track, days)) in load(&data.join("history").join(format!("{name}.json"))).unwrap_or_default() {
            let n: u32 = days.iter().filter(|(d, _)| within(d)).map(|(_, n)| n).sum();
            if n > 0 {
                counts.entry(id).or_insert((track, 0)).1 += n;
            }
        }
    }
    let plays = counts.values().map(|c| c.1).sum();
    // Heard then by RyM's own list, before this file began counting.
    let older: Vec<(Track, u32)> = recent.iter().filter(|p| !counts.contains_key(&p.track.video_id) && within(&day_of(p.last))).map(|p| (p.track.clone(), 0)).collect();
    let mut songs: Vec<(Track, u32)> = counts.into_values().chain(older).collect();
    songs.sort_by_key(|s| std::cmp::Reverse(s.1));

    let stats = stats(data);
    let ms = match month {
        Some(m) => stats["months"][m]["ms"].as_u64().unwrap_or(0),
        None => stats["days"].as_object().map_or(0, |d| d.iter().filter(|(day, _)| within(day)).filter_map(|(_, ms)| ms.as_u64()).sum()),
    };
    let from_stats = month.and_then(|m| stats["months"][m]["artists"].as_object());
    let timed = from_stats.is_some();
    let artists = match from_stats {
        Some(a) => ranked(a.iter().map(|(name, ms)| (name.clone(), ms.as_u64().unwrap_or(0)))),
        // A week keeps no time per artist: counted by plays.
        None => ranked(songs.iter().filter(|s| s.1 > 0).map(|(t, n)| (t.artist.split([',', '&']).next().unwrap_or_default().trim().to_string(), u64::from(*n)))),
    };
    Period { ms, plays, songs, artists, timed }
}

/// The history open on the Home page.
pub(super) struct Open {
    months: Vec<String>,
    /// 0: this week; else `months[at - 1]`.
    at: usize,
    period: Period,
}

// What a press on the page asks for; the screen reader sends the same numbers.
const BACK: usize = 0;
pub(super) const WEEK_CARD: usize = 1;
pub(super) const YEAR_CARD: usize = 2;
const PERIOD: usize = 100;
const SONG: usize = 1000;
const ARTIST: usize = 2000;

/// Time as the page says it: "3h 05m".
fn span(ms: u64, ar: bool) -> String {
    let (h, m) = super::home::hours_minutes(ms);
    if ar { format!("{h} س {m} د") } else { format!("{h}h {m}m") }
}

impl App {
    fn show_history(&mut self, at: usize) {
        let data = rymplayer::data_dir();
        // The minute not yet written counts too.
        rymplayer::stats::flush();
        let months = months(&data);
        let at = at.min(months.len());
        let period = period(&data, at.checked_sub(1).map(|i| months[i].as_str()), rymplayer::updates::now(), &rymplayer::recent::load());
        self.history = Some(Open { months, at, period });
        (self.home_scroll, self.home_scroll_to) = (0.0, 0.0);
    }

    pub(super) fn history_act(&mut self, act: usize) {
        match act {
            BACK => {
                self.history = None;
                (self.home_scroll, self.home_scroll_to) = (0.0, 0.0);
            }
            WEEK_CARD => self.show_history(0),
            YEAR_CARD => self.show_history(1),
            PERIOD..SONG => self.show_history(act - PERIOD),
            SONG..ARTIST => {
                if let Some(h) = &self.history {
                    let songs = h.period.songs.iter().map(|s| s.0.clone()).collect();
                    self.play_from(songs, act - SONG);
                }
            }
            _ => {
                if let Some(name) = self.history.as_ref().and_then(|h| h.period.artists.get(act - ARTIST)).map(|a| a.0.clone()) {
                    self.set_page(Page::Songs);
                    self.open_artist(name, None);
                }
            }
        }
    }

    pub(super) fn history_page(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, k: f32) {
        let Some(h) = self.history.take() else { return };
        let ar = self.config.arabic;
        let pr = self.page_rect;
        let m = 48.0 * k;
        let cw = (pr[2] - 2.0 * m).max(240.0 * k);
        let max = (self.home_h - pr[3]).max(0.0);
        self.home_scroll_to = self.home_scroll_to.clamp(0.0, max);
        self.home_scroll = self.home_scroll.clamp(0.0, max);
        let (ink, dim) = ([1.0, 1.0, 1.0, 0.95], [1.0, 1.0, 1.0, 0.6]);
        let mut y = 20.0 * k - self.home_scroll;
        let mut act = None;
        self.home_cards.clear();

        let back = if ar { "← رجوع" } else { "← Back" };
        if ui.button(fonts, [m, y, 96.0 * k, 32.0 * k], back) {
            act = Some(BACK);
        }
        self.home_cards.push((usize::MAX, BACK, back.to_string()));
        ui.text(fonts, if ar { "سجل الاستماع" } else { "Listening history" }, m + 112.0 * k, y + 2.0 * k, 24.0, ink, cw - 112.0 * k);
        y += 48.0 * k;

        // This week, then the months, wrapping.
        let mut x = m;
        let week = if ar { "هذا الأسبوع" } else { "This week" };
        for (i, label) in std::iter::once(week).chain(h.months.iter().map(String::as_str)).enumerate() {
            let w = ui.measure(fonts, label, 14.0)[0] + 24.0 * k;
            if x > m && x + w > m + cw {
                (x, y) = (m, y + 38.0 * k);
            }
            let r = [x, y, w, 30.0 * k];
            if i == h.at {
                ui.chosen(r, self.round(r[3]), self.picked(0.2));
            }
            if ui.button(fonts, r, label) {
                act = Some(PERIOD + i);
            }
            self.home_cards.push((usize::MAX, PERIOD + i, label.to_string()));
            x += w + 8.0 * k;
        }
        y += 50.0 * k;

        ui.text(fonts, &span(h.period.ms, ar), m, y, 34.0, ink, cw);
        y += 46.0 * k;
        let (n, plays) = (h.period.songs.len(), h.period.plays);
        let numbers = if ar { format!("أغاني: {n} · مرات التشغيل: {plays}") } else { format!("Songs: {n} · Plays: {plays}") };
        ui.text(fonts, &numbers, m, y, 14.0, dim, cw);
        y += 22.0 * k;
        if h.period.songs.iter().any(|s| s.1 == 0) {
            let note = if ar { "عدّ الإعادات يبدي من هالنسخة، فالأغاني الأقدم بدون رقم" } else { "Repeats are counted from this version on: older songs have no number" };
            ui.text(fonts, note, m, y, 12.0, dim, cw);
            y += 20.0 * k;
        }
        y += 14.0 * k;

        let wide = cw > 640.0 * k;
        let left = if wide { (cw * 0.64).floor() } else { cw };
        let row = 46.0 * k;
        let top = y;
        ui.text(fonts, if ar { "الأكثر تكراراً" } else { "Most repeated" }, m, y, 18.0, ink, left);
        y += 32.0 * k;
        if h.period.songs.is_empty() {
            ui.text(fonts, if ar { "ماكو شي محفوظ لهالفترة" } else { "Nothing is kept for this time" }, m, y, 14.0, dim, left);
        }
        for (i, (t, n)) in h.period.songs.iter().take(50).enumerate() {
            let r = [m, y, left, row - 4.0 * k];
            ui.claim(r);
            let hot = ui.hovered(r);
            if hot {
                ui.rect(r, 8.0 * k, [1.0, 1.0, 1.0, 0.12]);
            }
            ui.text(fonts, &t.title, m + 12.0 * k, y + 2.0 * k, 15.0, ink, left - 96.0 * k);
            ui.text(fonts, &t.artist, m + 12.0 * k, y + 23.0 * k, 12.0, dim, left - 96.0 * k);
            if *n > 0 {
                let count = format!("×{n}");
                let w = ui.measure(fonts, &count, 15.0)[0];
                ui.text(fonts, &count, m + left - w - 12.0 * k, y + 11.0 * k, 15.0, ink, w + 2.0 * k);
            }
            if hot && ui.pressed {
                act = Some(SONG + i);
            }
            if hot && self.right_click {
                self.song_menu(t.clone());
            }
            self.home_cards.push((usize::MAX, SONG + i, format!("{} · {}", t.title, t.artist)));
            y += row;
        }
        let songs_end = y;
        let (ax, aw) = if wide {
            y = top;
            (m + left + 24.0 * k, cw - left - 24.0 * k)
        } else {
            y += 16.0 * k;
            (m, cw)
        };
        ui.text(fonts, if ar { "أكثر الفنانين" } else { "Top artists" }, ax, y, 18.0, ink, aw);
        y += 32.0 * k;
        for (i, (name, amount)) in h.period.artists.iter().take(10).enumerate() {
            let r = [ax, y, aw, 34.0 * k];
            ui.claim(r);
            let hot = ui.hovered(r);
            if hot {
                ui.rect(r, 8.0 * k, [1.0, 1.0, 1.0, 0.12]);
            }
            let amount = if h.period.timed { span(*amount, ar) } else { format!("×{amount}") };
            let w = ui.measure(fonts, &amount, 13.0)[0];
            ui.text(fonts, name, ax + 10.0 * k, y + 7.0 * k, 14.0, ink, aw - w - 30.0 * k);
            ui.text(fonts, &amount, ax + aw - w - 10.0 * k, y + 8.0 * k, 13.0, dim, w + 2.0 * k);
            if hot && ui.pressed {
                act = Some(ARTIST + i);
            }
            self.home_cards.push((usize::MAX, ARTIST + i, format!("{name} · {amount}")));
            y += 38.0 * k;
        }
        // Room to scroll the last row above the player bar.
        self.home_h = songs_end.max(y) + self.home_scroll + 120.0 * k;
        self.history = Some(h);
        if let Some(a) = act {
            self.history_act(a);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: u64 = 86_400;
    /// Noon on 2026-12-15, so a day either side is the same date in any time zone.
    const NOW: u64 = 1_797_336_000;

    fn song(id: &str, artist: &str) -> Track {
        serde_json::from_value(serde_json::json!({"video_id": id, "title": format!("title {id}"), "artist": artist, "album": "", "duration": "3:00", "thumb": null, "album_id": null, "artist_id": null, "link": null})).unwrap()
    }

    fn folder(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("rym-history-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_week_counts_its_repeats_and_a_month_holds_its_own() {
        let dir = folder("week");
        for at in [NOW, NOW, NOW - DAY] {
            played(&dir, &song("often", "Fairuz, Ziad"), at);
        }
        played(&dir, &song("once", "Adele"), NOW - 2 * DAY);
        played(&dir, &song("november", "Adele"), NOW - 30 * DAY);
        let week = period(&dir, None, NOW, &[]);
        let got: Vec<(&str, u32)> = week.songs.iter().map(|(t, n)| (t.video_id.as_str(), *n)).collect();
        assert_eq!(got, [("often", 3), ("once", 1)]);
        assert_eq!((week.plays, week.timed), (4, false));
        assert_eq!(week.artists, [("Fairuz".to_string(), 3), ("Adele".to_string(), 1)]);
        let november = period(&dir, Some("2026-11"), NOW, &[]);
        assert_eq!(november.songs.len(), 1);
        assert_eq!(months(&dir), ["2026-12", "2026-11"]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_time_listened_comes_from_ryms_stats() {
        let dir = folder("stats");
        std::fs::write(dir.join("stats.json"), r#"{"total_ms":9000,"months":{"2026-11":{"ms":7000,"artists":{"Adele":2000,"Fairuz":5000}}},"days":{"2026-12-15":1500,"2026-12-10":500,"2026-12-01":900}}"#).unwrap();
        let november = period(&dir, Some("2026-11"), NOW, &[]);
        assert_eq!((november.ms, november.timed), (7000, true));
        assert_eq!(november.artists, [("Fairuz".to_string(), 5000), ("Adele".to_string(), 2000)]);
        assert_eq!(period(&dir, None, NOW, &[]).ms, 2000, "only the last seven days");
        assert_eq!(months(&dir), ["2026-11"]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn songs_from_before_the_counting_are_still_listed_without_a_count() {
        let dir = folder("before");
        let recent = [Played { track: song("old", "A"), plays: 9, last: NOW - DAY }, Played { track: song("counted", "A"), plays: 2, last: NOW }, Played { track: song("long ago", "A"), plays: 4, last: NOW - 60 * DAY }];
        played(&dir, &song("counted", "A"), NOW);
        let got = period(&dir, None, NOW, &recent);
        let got: Vec<(&str, u32)> = got.songs.iter().map(|(t, n)| (t.video_id.as_str(), *n)).collect();
        assert_eq!(got, [("counted", 1), ("old", 0)]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_broken_month_is_kept_aside_and_a_new_one_begun() {
        let dir = folder("broken");
        std::fs::create_dir_all(dir.join("history")).unwrap();
        std::fs::write(dir.join("history/2026-12.json"), "{half").unwrap();
        played(&dir, &song("a", "A"), NOW);
        assert_eq!(period(&dir, Some("2026-12"), NOW, &[]).songs.len(), 1);
        assert_eq!(std::fs::read_to_string(dir.join("history/2026-12.bad")).unwrap(), "{half");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
