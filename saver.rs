//! RyM's screen saver: after some idle minutes with music playing, the lyrics fill the screen.

use super::*;
use std::time::Duration;

/// Some(true): show it now. Some(false): put the window back.
fn turn(minutes: u32, can_show: bool, on: bool, idle: u64) -> Option<bool> {
    if on {
        (idle < 2).then_some(false)
    } else {
        (minutes > 0 && can_show && idle >= u64::from(minutes) * 60).then_some(true)
    }
}

fn next_minutes(now: u32) -> u32 {
    const STEPS: [u32; 5] = [0, 3, 5, 10, 15];
    let at = STEPS.iter().position(|m| *m == now).unwrap_or(0);
    STEPS[(at + 1) % STEPS.len()]
}

/// Seconds since a key or the mouse was touched, anywhere.
fn idle_secs() -> Option<u64> {
    #[cfg(windows)]
    {
        #[repr(C)]
        struct LastInput {
            size: u32,
            time: u32,
        }
        #[link(name = "user32")]
        unsafe extern "system" {
            fn GetLastInputInfo(info: *mut LastInput) -> i32;
        }
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetTickCount() -> u32;
        }
        let mut info = LastInput { size: std::mem::size_of::<LastInput>() as u32, time: 0 };
        // SAFETY: plain Win32 calls with a struct of the size they expect.
        let (ok, now) = unsafe { (GetLastInputInfo(&mut info), GetTickCount()) };
        (ok != 0).then(|| u64::from(now.wrapping_sub(info.time)) / 1000)
    }
    #[cfg(not(windows))]
    None
}

#[derive(Default)]
pub(super) struct Saver {
    /// Up: the page to go back to, and whether the window was already full screen.
    was: Option<(Page, bool)>,
    looked: Option<Instant>,
}

impl App {
    /// Looks at the idle time once a second while it matters; returns when to look again.
    pub(super) fn screen_saver(&mut self) -> Option<Instant> {
        let on = self.saver.was.is_some();
        let minutes = self.config.screen_saver_min;
        if !on && (minutes == 0 || !self.playing) {
            return None;
        }
        let now = Instant::now();
        let due = self.saver.looked.map_or(now, |t| t + Duration::from_secs(1));
        if now < due {
            return Some(due);
        }
        self.saver.looked = Some(now);
        let can_show = self.playing && !self.mini_mode && !self.unseen();
        if let Some(show) = idle_secs().and_then(|idle| turn(minutes, can_show, on, idle)) {
            self.saver_show(show);
        }
        Some(now + Duration::from_secs(1))
    }

    fn saver_show(&mut self, show: bool) {
        if show {
            let full = self.gpu.as_ref().is_some_and(|g| g.window.fullscreen().is_some());
            self.saver.was = Some((self.page, full));
            (self.now_expanded, self.search_open) = (false, false);
            self.set_page(Page::Playing);
            if !full {
                self.toggle_fullscreen();
            }
        } else if let Some((page, full)) = self.saver.was.take() {
            self.set_page(page);
            if !full && self.gpu.as_ref().is_some_and(|g| g.window.fullscreen().is_some()) {
                self.toggle_fullscreen();
            }
        }
        if let Some(g) = &self.gpu {
            g.window.request_redraw();
        }
    }

    pub(super) fn saver_rows(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, x: f32, y: f32, k: f32) -> f32 {
        let state = match self.config.screen_saver_min {
            0 => self.tr("طافية", "Off").to_string(),
            n => format!("{n} {}", self.tr("دقايق خمول", "min idle")),
        };
        let label = format!("{}: {state}", self.tr("شاشة التوقف (الكلمات بملء الشاشة)", "Screen saver (lyrics full screen)"));
        if super::extras::button_row(ui, fonts, x, y, k, &[&label]).is_some() {
            self.config.screen_saver_min = next_minutes(self.config.screen_saver_min);
            self.save_config();
        }
        y + 40.0 * k
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_screen_saver_waits_for_the_minutes_and_leaves_at_the_first_touch() {
        assert_eq!(turn(5, true, false, 300), Some(true));
        assert_eq!(turn(5, true, false, 299), None);
        assert_eq!(turn(5, false, false, 9000), None, "nothing plays, or the window can't be seen");
        assert_eq!(turn(0, true, false, 9000), None, "off");
        assert_eq!(turn(5, true, true, 1), Some(false));
        assert_eq!(turn(0, false, true, 0), Some(false), "turned off while up: still leaves");
        assert_eq!(turn(5, true, true, 400), None);
    }

    #[test]
    fn its_minutes_go_round_rym_own_steps() {
        assert_eq!([0, 3, 5, 10, 15, 7].map(next_minutes), [3, 5, 10, 15, 0, 3]);
    }
}
