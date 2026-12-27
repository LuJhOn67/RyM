//! RaM points in the engine: the radio in their order, the resets, and "Familiar or new".
use super::*;
use rymplayer::api::Track;
use std::time::Duration;

/// `ranked`, `seed` first unless it just ended. Empty when nothing fits: a "radio" of the seed
/// alone would replace the list with it.
fn radio_list(seed: Track, mut list: Vec<Track>, ended: bool) -> Vec<Track> {
    list.retain(|t| t.video_id != seed.video_id);
    if !ended && !list.is_empty() {
        list.insert(0, seed);
    }
    list
}

/// The radio in RyM's order (its RaM points), for the list `q`. Reads and writes RyM's files.
pub(super) fn ranked_radio(q: rymplayer::queue::Queue, seed: Track, radio: Vec<Track>, ended: bool) -> Vec<Track> {
    let liked = rymplayer::likes::load().0;
    let rank = |q: &rymplayer::queue::Queue| rymplayer::player_core::fresh_up_next(q, &Default::default(), &liked, radio.clone(), &seed, true);
    let ranked = ranked_or_again(&q, rank);
    radio_list(seed, ranked, ended)
}

/// Ranked for `q`; when all are queued already, ranked again without it (the list is replaced
/// anyway). Never the raw radio: it mixes kinds and brings back "Don't recommend" songs.
fn ranked_or_again(q: &rymplayer::queue::Queue, rank: impl Fn(&rymplayer::queue::Queue) -> Vec<Track>) -> Vec<Track> {
    let ranked = rank(q);
    if ranked.is_empty() { rank(&Default::default()) } else { ranked }
}

/// Whether this press is the second on `what` within five seconds (for what can't be undone).
pub(super) fn pressed_twice(asked: &mut Option<(u8, Instant)>, what: u8) -> bool {
    let sure = asked.is_some_and(|(w, at)| w == what && at.elapsed() < Duration::from_secs(5));
    *asked = if sure { None } else { Some((what, Instant::now())) };
    sure
}

/// A reset date as typed, if it is a day after `today`: today or before would wipe at once.
fn future_date(text: &str, today: &str) -> Option<String> {
    rymplayer::ram_points::reset_date(text).filter(|d| d.as_str() > today)
}

const RESET_ALL: u8 = 1;
const WEEKLY: u8 = 2;

impl App {
    /// The reset set in the settings (a day, or every week), once it has come. Looked at on start
    /// and on each new song; the config is read afresh, RyM may have done it already.
    pub(super) fn check_points_reset(&mut self) {
        if self.config.ram_reset_date.is_empty() && !self.config.ram_weekly_reset {
            return;
        }
        let mut fresh = rymplayer::config::Config::load();
        let now = rymplayer::updates::now();
        let Some(due) = rymplayer::ram_points::reset_due(&fresh.ram_reset_date, fresh.ram_weekly_reset, fresh.ram_last_reset, now, &rymplayer::ram_points::today()) else { return };
        let by_date = due == rymplayer::ram_points::Due::Date;
        fresh.ram_last_reset = now;
        if by_date {
            fresh.ram_reset_date.clear();
        }
        // Saved first, so a reset that happened is never done twice.
        fresh.save();
        rymplayer::ram_points::reset_all();
        for c in [&mut self.config, &mut self.config_base] {
            (c.ram_last_reset, c.ram_reset_date, c.ram_weekly_reset) = (fresh.ram_last_reset, fresh.ram_reset_date.clone(), fresh.ram_weekly_reset);
        }
        let msg = if by_date {
            self.tr("انصفرت النقاط: إجا اليوم اللي اخترته", "Points reset: the day you picked came")
        } else {
            self.tr("انصفرت النقاط: مر أسبوع", "Points reset: a week passed")
        };
        self.toast(msg);
    }

    /// The points' own rows: familiar or new, and the resets. Returns where they end.
    pub(super) fn points_rows(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, x: f32, mut y: f32, k: f32) -> f32 {
        let level = self.config.discovery;
        let discovery = format!("{}: {}", self.tr("مألوف لو جديد", "Familiar or new"), rymplayer::ram_points::discovery_label(level));
        let kind = match rymplayer::ram_points::Kind::ALL.iter().find(|kind| kind.name() == self.config.only_kind) {
            Some(kind) => rymplayer::i18n::tr(kind.name()),
            None => self.tr("كل الأنواع", "Every kind heard"),
        };
        let only = format!("{}: {kind}", self.tr("هذا النوع بس", "Only this kind"));
        match extras::button_row(ui, fonts, x, y, k, &[&discovery, &only]) {
            Some(0) => {
                self.config.discovery = (level + 1) % 6;
                self.save_config();
            }
            Some(1) => {
                let names: Vec<&str> = std::iter::once("").chain(rymplayer::ram_points::Kind::ALL.iter().map(|k| k.name())).collect();
                let at = names.iter().position(|n| *n == self.config.only_kind).unwrap_or(0);
                self.config.only_kind = names[(at + 1) % names.len()].to_string();
                self.save_config();
                // For you is made again for it, the next time it is opened.
                self.for_you_at = None;
                self.for_you.clear();
            }
            _ => {}
        }
        y += 40.0 * k;

        match extras::button_row(ui, fonts, x, y, k, &[self.tr("صفّر كل النقاط", "Reset all points"), self.tr("صفّر السالبة بس", "Reset negative only")]) {
            Some(0) => {
                if pressed_twice(&mut self.reset_asked, RESET_ALL) {
                    rymplayer::ram_points::reset_all();
                    let msg = self.tr("كل النقاط صارت صفر", "All points are back to 0");
                    self.toast(msg);
                } else {
                    let msg = self.tr("دوس مرة ثانية حتى تصفّر كل النقاط", "Press again to reset all points");
                    self.toast(msg);
                }
            }
            Some(1) => {
                rymplayer::ram_points::reset_negative();
                let msg = self.tr("النقاط السالبة صارت صفر", "Negative points are back to 0");
                self.toast(msg);
            }
            _ => {}
        }
        y += 40.0 * k;

        let on = self.config.ram_weekly_reset;
        let weekly = format!("{}: {}", self.tr("تصفير كل أسبوع", "Weekly reset"), if on { self.tr("شغال", "On") } else { self.tr("طافي", "Off") });
        if extras::button_row(ui, fonts, x, y, k, &[&weekly]).is_some() {
            if on {
                self.config.ram_weekly_reset = false;
                self.save_config();
            } else if pressed_twice(&mut self.reset_asked, WEEKLY) {
                self.config.ram_weekly_reset = true;
                // The week counts from now, not from a reset long ago.
                self.config.ram_last_reset = rymplayer::updates::now();
                self.save_config();
            } else {
                let msg = self.tr("كل 7 أيام ترجع كل النقاط صفر. دوس مرة ثانية للتشغيل", "Every 7 days all points go back to 0. Press again to turn it on");
                self.toast(msg);
            }
        }
        y += 40.0 * k;

        let date = self.config.ram_reset_date.clone();
        let label = if date.is_empty() {
            self.tr("تصفير بتاريخ (مثل 2026-12-31)", "Reset on a date (like 2026-12-31)").to_string()
        } else {
            format!("{}: {date}", self.tr("راح تنصفر بيوم", "Points reset on"))
        };
        ui.text(fonts, &label, x, y, 13.0, [1.0, 1.0, 1.0, 0.6], f32::MAX);
        y += 22.0 * k;
        let entered = ui.field(fonts, DATE_FIELD, [x, y, 160.0 * k, 34.0 * k], &mut self.reset_date_text, "YYYY-MM-DD");
        let set = ui.button(fonts, [x + 168.0 * k, y, 80.0 * k, 34.0 * k], self.tr("ثبّت", "Set"));
        let cancel = !date.is_empty() && ui.button(fonts, [x + 256.0 * k, y, 90.0 * k, 34.0 * k], self.tr("إلغاء", "Cancel"));
        if cancel {
            self.config.ram_reset_date.clear();
            self.save_config();
        } else if (entered || set) && !self.reset_date_text.trim().is_empty() {
            match future_date(&self.reset_date_text, &rymplayer::ram_points::today()) {
                Some(d) => {
                    self.config.ram_reset_date = d;
                    self.reset_date_text.clear();
                    self.save_config();
                }
                None => {
                    let msg = self.tr("اكتب تاريخ بعد اليوم، مثل 2026-12-31", "Write a date after today, like 2026-12-31");
                    self.toast(msg);
                }
            }
        }
        y + 48.0 * k
    }
}

#[cfg(test)]
mod tests {
    use super::{future_date, pressed_twice, radio_list, ranked_or_again};

    fn song(id: &str) -> rymplayer::api::Track {
        serde_json::from_value(serde_json::json!({ "video_id": id, "title": id, "artist": "a", "album": "", "duration": "" })).unwrap()
    }
    fn ids(l: &[rymplayer::api::Track]) -> Vec<&str> {
        l.iter().map(|t| t.video_id.as_str()).collect()
    }

    #[test]
    fn a_radio_starts_with_its_song_unless_that_song_just_ended() {
        let ranked = vec![song("seed"), song("c"), song("b")];
        assert_eq!(ids(&radio_list(song("seed"), ranked.clone(), false)), ["seed", "c", "b"]);
        assert_eq!(ids(&radio_list(song("seed"), ranked, true)), ["c", "b"]);
        // Nothing fits: no unranked songs come in, and the list stays as it is.
        assert!(radio_list(song("seed"), Vec::new(), true).is_empty());
        assert!(radio_list(song("seed"), vec![song("seed")], false).is_empty());
    }

    #[test]
    fn an_all_queued_radio_is_ranked_again_without_the_queue() {
        // Stands in for the ranking: never "no", and nothing already queued.
        let rank = |q: &rymplayer::queue::Queue| ["a", "no", "b"].into_iter().filter(|&id| id != "no" && !q.songs.iter().any(|s| s.video_id == id)).map(song).collect();
        let queue = |ids: &[&str]| rymplayer::queue::Queue { songs: ids.iter().map(|&i| song(i)).collect(), current: None, added: 0 };
        assert_eq!(ids(&ranked_or_again(&queue(&["a"]), rank)), ["b"]);
        assert_eq!(ids(&ranked_or_again(&queue(&["a", "b"]), rank)), ["a", "b"]);
    }

    #[test]
    fn only_the_second_press_on_the_same_thing_counts() {
        let mut asked = None;
        assert!(!pressed_twice(&mut asked, 1));
        assert!(!pressed_twice(&mut asked, 2), "another button starts over");
        assert!(pressed_twice(&mut asked, 2));
        assert!(!pressed_twice(&mut asked, 2));
    }

    #[test]
    fn a_reset_date_is_a_later_day() {
        assert_eq!(future_date("2026-12-31", "2026-12-24").as_deref(), Some("2026-12-31"));
        assert_eq!(future_date("2026-12-24", "2026-12-24"), None);
        assert_eq!(future_date("2020-01-01", "2026-12-24"), None);
        assert_eq!(future_date("soon", "2026-12-24"), None);
        // Typed without the zeros: the same days.
        assert_eq!(future_date("2026-12-5", "2026-12-24"), None);
        assert_eq!(future_date("2027-1-5", "2026-12-24").as_deref(), Some("2027-01-05"));
    }
}
