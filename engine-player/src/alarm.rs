//! RyM's alarm: at its time, once a day, the music starts. Only while the app is open.
use super::*;
use chrono::{NaiveDateTime, NaiveTime, Timelike};
use std::time::Duration;

/// How long until the alarm should ring, zero while its minute is on and it hasn't rung today.
/// `None` for a time RyM's own check would never match ("7:30" for "07:30").
fn until_alarm(now: NaiveDateTime, time: &str, rang: &str) -> Option<Duration> {
    let at = NaiveTime::parse_from_str(time, "%H:%M").ok()?;
    if at.format("%H:%M").to_string() != time {
        return None;
    }
    let done = rang == now.format("%Y-%m-%d").to_string();
    let mut next = now.date().and_time(at);
    if !done && (now.hour(), now.minute()) == (at.hour(), at.minute()) {
        return Some(Duration::ZERO);
    }
    if done || next <= now {
        next += chrono::TimeDelta::days(1);
    }
    (next - now).to_std().ok()
}

/// `time` moved by `minutes`, around the clock.
pub(super) fn shift_time(time: &str, minutes: i32) -> String {
    let at = NaiveTime::parse_from_str(time, "%H:%M").ok().and_then(|t| {
        let all = (t.hour() * 60 + t.minute()) as i32 + minutes;
        let all = all.rem_euclid(24 * 60) as u32;
        NaiveTime::from_hms_opt(all / 60, all % 60, 0)
    });
    // A time that can't be read starts over at RyM's own first one.
    at.map_or_else(|| "07:30".to_string(), |t| t.format("%H:%M").to_string())
}

/// The "rang on" day to keep after the alarm is set by hand.
pub(super) fn rang_when_set(now: NaiveDateTime, time: &str) -> String {
    // Today if that is this very minute: stepping past it shouldn't start the music.
    if now.format("%H:%M").to_string() == time { now.format("%Y-%m-%d").to_string() } else { String::new() }
}

impl App {
    /// Rings if it is time, and says when to look again. Called from the event loop rather than
    /// the drawing, so a minimized window rings too.
    pub(super) fn check_alarm(&mut self) -> Option<Instant> {
        if !self.config.alarm_on {
            return None;
        }
        let wait = until_alarm(chrono::Local::now().naive_local(), &self.config.alarm_time, &self.config.alarm_rang)?;
        if wait.is_zero() {
            self.ring_alarm();
        }
        // Looked at twice a minute at least: a PC that slept or a changed clock moves the time.
        Some(Instant::now() + wait.clamp(Duration::from_secs(1), Duration::from_secs(30)))
    }

    /// What RyM does when it rings: the music goes on, or the liked songs start in a new order.
    fn ring_alarm(&mut self) {
        // A fresh read: `alarm_rings` saves the whole config, which RyM may have changed since ours.
        let mut fresh = rymplayer::config::Config::load();
        let rings = rymplayer::player_core::alarm_rings(&mut fresh);
        for c in [&mut self.config, &mut self.config_base] {
            (c.alarm_on, c.alarm_time, c.alarm_rang) = (fresh.alarm_on, fresh.alarm_time.clone(), fresh.alarm_rang.clone());
        }
        if !rings {
            return;
        }
        self.toast(if self.config.arabic { "المنبّه ⏰" } else { "Alarm ⏰" });
        if let Some(g) = &self.gpu {
            g.window.request_redraw();
        }
        if self.playing {
            return;
        }
        if self.tracks.get(self.song).is_some() {
            self.toggle();
        } else {
            self.play_from(rymplayer::player_core::shuffled(rymplayer::likes::load().0), 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{rang_when_set, shift_time, until_alarm};
    use std::time::Duration;

    #[test]
    fn the_alarm_waits_for_its_minute_and_rings_once_a_day() {
        let at = |h, m, s| chrono::NaiveDate::from_ymd_opt(2026, 12, 23).unwrap().and_hms_opt(h, m, s).unwrap();
        let secs = |n| Some(Duration::from_secs(n));
        assert_eq!(until_alarm(at(7, 0, 0), "07:30", ""), secs(30 * 60));
        assert_eq!(until_alarm(at(7, 30, 12), "07:30", ""), secs(0));
        assert_eq!(until_alarm(at(7, 30, 12), "07:30", "2026-12-23"), secs(24 * 3600 - 12));
        assert_eq!(until_alarm(at(8, 30, 0), "07:30", ""), secs(23 * 3600));
        assert_eq!(until_alarm(at(7, 0, 0), "07:30", "2026-12-23"), secs(24 * 3600 + 30 * 60), "rung already today");
        assert_eq!(until_alarm(at(7, 0, 0), "7:30", ""), None);
        assert_eq!(until_alarm(at(7, 0, 0), "soon", ""), None);
        // Stepping the time onto this very minute must not set it off.
        assert_eq!(rang_when_set(at(7, 30, 12), "07:30"), "2026-12-23");
        assert_eq!(rang_when_set(at(7, 30, 12), "08:30"), "");
        assert_eq!(shift_time("23:58", 5), "00:03");
        assert_eq!(shift_time("00:00", -60), "23:00");
        assert_eq!(shift_time("soon", 0), "07:30");
    }
}
