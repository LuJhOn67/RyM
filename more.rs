//! More of RyM's settings: a download from a link, the lyrics' size, less motion and the
//! performance monitor.
use super::*;

/// The frames of the last second, for the performance monitor. An idle window draws none, so
/// the numbers are those of the last time something moved.
#[derive(Default)]
pub(super) struct Perf {
    since: Option<Instant>,
    last: Option<Instant>,
    frames: u32,
    cost: std::time::Duration,
    pub(super) text: String,
}

impl Perf {
    /// One more frame, `took` to make; true when a second's worth gave new numbers.
    pub(super) fn frame(&mut self, now: Instant, took: std::time::Duration) -> bool {
        // After a rest, the second starts over: the quiet time isn't part of the rate.
        if self.last.replace(now).is_some_and(|t| now.saturating_duration_since(t).as_secs() >= 1) {
            (self.since, self.frames, self.cost) = (None, 0, std::time::Duration::ZERO);
        }
        let since = *self.since.get_or_insert(now);
        self.frames += 1;
        self.cost += took;
        let span = now.saturating_duration_since(since).as_secs_f32();
        if span < 1.0 {
            return false;
        }
        let ms = self.cost.as_secs_f32() * 1e3 / self.frames as f32;
        self.text = format!("{:.0} fps · {ms:.1} ms", self.frames as f32 / span);
        (self.since, self.frames, self.cost) = (Some(now), 0, std::time::Duration::ZERO);
        true
    }
}

impl App {
    /// Saves a link's video, or only its sound, with yt-dlp, as RyM's Video plugin does.
    fn download_link(&mut self, video: bool) {
        let link = self.link_text.trim().to_string();
        if !(link.starts_with("http://") || link.starts_with("https://")) {
            let msg = self.tr("الصق رابط يبدي بـ https", "Paste a link that starts with https");
            self.toast(msg);
            return;
        }
        self.link_text.clear();
        let saved = self.tr("انحفظ بـ", "Saved to");
        let failed = self.tr("فشل التنزيل", "Download failed");
        let msg = self.tr("جاي أنزّل…", "Downloading…");
        self.toast(msg);
        self.ask(async move {
            Got::Said(match rymplayer::video::download(&link, video).await {
                Ok(file) => format!("{saved} {}", file.display()),
                Err(e) => format!("{failed}: {e}"),
            })
        });
    }

    /// The rows from `y` down; returns where they end.
    pub(super) fn more_rows(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, x: f32, mut y: f32, max_x: f32, k: f32) -> f32 {
        let on = |on: bool, ar: bool| match (ar, on) {
            (true, true) => "شغال",
            (true, false) => "طافي",
            (false, true) => "On",
            (false, false) => "Off",
        };
        let ar = self.config.arabic;
        let size = format!("{}: {}", self.tr("حجم الكلمات", "Lyrics size"), self.config.lyrics_font);
        let calm = format!("{}: {}", self.tr("تقليل الحركة", "Less motion"), on(self.config.less_motion, ar));
        let perf = format!("{}: {}", self.tr("مراقب الأداء", "Performance monitor"), on(self.config.perf_badge, ar));
        match super::extras::button_row(ui, fonts, x, y, k, &[&size, &calm, &perf]) {
            Some(0) => {
                self.config.lyrics_font = next_choice(self.config.lyrics_font as f32, &[18.0, 22.0, 25.0, 30.0, 36.0, 42.0]) as u8;
                self.save_config();
            }
            Some(1) => {
                self.config.less_motion = !self.config.less_motion;
                self.save_config();
            }
            Some(2) => {
                self.config.perf_badge = !self.config.perf_badge;
                self.save_config();
            }
            _ => {}
        }
        y += 44.0 * k;
        y = self.key_rows(ui, fonts, x, y, k);

        ui.text(fonts, self.tr("تنزيل من رابط (يوتيوب أو أي موقع)", "Download from a link (YouTube or any site)"), x, y, 13.0, [1.0, 1.0, 1.0, 0.6], f32::MAX);
        y += 22.0 * k;
        let bw = 110.0 * k;
        let field_w = (max_x - x - 2.0 * (bw + 8.0 * k)).max(160.0 * k);
        ui.field(fonts, LINK_FIELD, [x, y, field_w, 34.0 * k], &mut self.link_text, "https://…");
        if ui.button(fonts, [x + field_w + 8.0 * k, y, bw, 34.0 * k], self.tr("فيديو", "Video")) {
            self.download_link(true);
        }
        if ui.button(fonts, [x + field_w + bw + 16.0 * k, y, bw, 34.0 * k], self.tr("صوت بس", "Sound only")) {
            self.download_link(false);
        }
        y + 50.0 * k
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    #[test]
    fn a_seconds_frames_give_the_rate_and_their_cost() {
        let mut p = super::Perf::default();
        let t = Instant::now();
        let ms = Duration::from_millis;
        assert!(!p.frame(t, ms(2)));
        assert!(!p.frame(t + ms(500), ms(4)));
        assert!(p.frame(t + ms(1000), ms(6)));
        assert_eq!(p.text, "3 fps · 4.0 ms");
        assert!(!p.frame(t + ms(1100), ms(6)), "a new second starts");
        // A rest isn't counted: a frame after a quiet minute starts a new second, not "0 fps".
        assert!(!p.frame(t + ms(61_000), ms(6)));
        assert_eq!(p.text, "3 fps · 4.0 ms");
    }
}
