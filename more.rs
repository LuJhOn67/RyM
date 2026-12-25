//! More of RyM's settings: a download from a link, the lyrics' size, less motion, the
//! performance monitor, VLC, the focus timer, the question headphones bring, and the tools
//! and release checks.
use super::*;
use rymplayer::player_core::{self as core, FocusPart};
use std::time::Duration;

/// How often the sound's device is looked at, for the headphones question.
const LOOK: Duration = Duration::from_secs(3);

/// When to wake with nothing on screen moving: the next look at the sound's device (while asked
/// for), and the end of the focus timer's part.
fn next_wake(now: Instant, look: bool, looked: Instant, focus_left: Option<Duration>) -> Option<Instant> {
    let device = look.then(|| (looked + LOOK).max(now));
    let focus = focus_left.map(|l| now + l);
    [device, focus].into_iter().flatten().min()
}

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
    /// RyM's focus timer: 25 minutes of Lo-Fi with rain on the glass, then 5 softer ones.
    fn toggle_focus(&mut self) {
        let on = self.focus.toggle(Instant::now()).is_some();
        self.focus_level();
        if on {
            // The rain as it was, to put back when the timer stops.
            self.focus_rain = Some(self.rain_on);
            self.rain_on = true;
            let msg = self.tr("تركيز: 25 دقيقة موسيقى هادية، بعدها 5 دقايق راحة", "Focus: 25 minutes of calm music, then a 5-minute break");
            self.toast(msg);
            self.ask(async { Got::FocusSongs(async { rymplayer::api::Api::guest().await?.search(core::FOCUS_SEARCH.to_string()).await }.await) });
        } else {
            self.end_focus_look();
            let msg = self.tr("توقف مؤقت التركيز", "Focus timer stopped");
            self.toast(msg);
        }
    }

    pub(super) fn end_focus_look(&mut self) {
        if let Some(rain) = self.focus_rain.take() {
            self.rain_on = rain;
        }
    }

    fn focus_level(&self) {
        if let Some(a) = &self.audio {
            a.set_fade(self.focus.level());
        }
    }

    /// The focus timer's next part and the sound's device; returns when to look again.
    pub(super) fn background(&mut self) -> Option<Instant> {
        let now = Instant::now();
        if let Some(part) = self.focus.tick(now) {
            self.focus_level();
            let msg = match part {
                FocusPart::Work => self.tr("رجعنا للتركيز", "Back to focus"),
                FocusPart::Break => self.tr("راحة 5 دقايق", "A 5-minute break"),
            };
            self.toast(msg);
            self.redraw();
        }
        if self.config.headphones_prompt && now >= self.looked + LOOK {
            self.looked = now;
            let device = rymplayer::audio::output_name();
            if self.output.moved(device.as_deref(), self.playing, now) {
                self.phones_ask = true;
                self.redraw();
            }
        }
        next_wake(now, self.config.headphones_prompt, self.looked, self.focus.left(now).map(|l| l.1))
    }

    fn redraw(&self) {
        if let Some(g) = &self.gpu {
            g.window.request_redraw();
        }
    }

    /// Headphones connected with nothing playing: the last songs, or a Road Radio mix.
    pub(super) fn phones_card(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, sw: f32, sh: f32, k: f32) {
        if !self.phones_ask {
            return;
        }
        if self.playing {
            self.phones_ask = false;
            return;
        }
        ui.layer = ui::OVER;
        let text = self.tr("ربطت سماعات. تكمل أغانيك، لو راديو للطريق؟", "Headphones connected. Go on with your songs, or a Road Radio mix?");
        let labels = [self.tr("كمل أغانيي", "My songs"), "Road Radio", self.tr("لا", "No")];
        let buttons: f32 = labels.iter().map(|l| ui.measure(fonts, l, 14.0)[0] + 32.0 * k).sum();
        let w = (ui.measure(fonts, text, 15.0)[0] + 32.0 * k).max(buttons + 24.0 * k).min(sw - 16.0 * k);
        let r = [(sw - w) / 2.0, (sh - 190.0 * k).max(0.0), w, 92.0 * k];
        ui.claim(r);
        ui.rect(r, 16.0 * k, [0.08, 0.08, 0.11, 0.94]);
        ui.border(r, 16.0 * k, 1.0 * k, [1.0, 1.0, 1.0, 0.2]);
        ui.text(fonts, text, r[0] + 16.0 * k, r[1] + 14.0 * k, 15.0, [1.0; 4], w - 32.0 * k);
        match super::extras::button_row(ui, fonts, r[0] + 16.0 * k, r[1] + 46.0 * k, k, &labels) {
            Some(0) => {
                self.phones_ask = false;
                self.toggle();
            }
            Some(1) => {
                self.phones_ask = false;
                self.road_radio();
            }
            Some(_) => self.phones_ask = false,
            None => {}
        }
    }

    /// A radio from one of your top songs (RaM points); a road-trip song without any.
    fn road_radio(&mut self) {
        let top = rymplayer::ram_points::top_tracks(10);
        if top.is_empty() {
            self.ask(async { Got::Found(async { rymplayer::api::Api::guest().await?.search("road trip songs".to_string()).await }.await) });
        } else {
            let t = top[rymplayer::updates::now() as usize % top.len()].clone();
            self.start_radio(t, false);
        }
    }

    /// Hands the song to VLC in place of this player, as RyM's "Play songs in VLC" does.
    pub(super) fn vlc_ready(&mut self, link: anyhow::Result<(String, Vec<(String, String)>)>) {
        self.loading = false;
        self.playing = false;
        let Some(t) = self.tracks.get(self.song) else { return };
        let title = format!("{} - {}", t.artist, t.title);
        let msg = match (link, rymplayer::vlc::find()) {
            (Ok((url, headers)), Some(exe)) => {
                rymplayer::vlc::stop(&mut self.vlc);
                match rymplayer::vlc::play(&exe, &url, &headers, &title) {
                    Ok(child) => {
                        self.vlc = Some(child);
                        self.tr("تشتغل بـ VLC", "Playing in VLC").to_string()
                    }
                    Err(e) => format!("VLC: {e}"),
                }
            }
            (Err(e), _) => format!("VLC: {e}"),
            (_, None) => self.tr("VLC مو منصّب", "VLC isn't installed").to_string(),
        };
        self.toast(msg);
    }

    /// Is a newer RyM out? Asked in the background; Settings shows the answer quietly.
    pub(super) fn check_updates(&self) {
        let beta = self.config.beta_updates;
        self.ask(async move {
            Got::Update(match rymplayer::updates::check(beta).await {
                Ok(Some(r)) => Some(Some(r.version)),
                Ok(None) => Some(None),
                Err(_) => None,
            })
        });
    }

    /// RyM's "Update by itself": yt-dlp once a week, when the window opens.
    pub(super) fn weekly_ytdlp(&mut self) {
        let now = rymplayer::updates::now();
        if !self.config.ytdlp_auto_update || !rymplayer::ytdlp::update_due(self.config.ytdlp_updated_at, now) {
            return;
        }
        self.config.ytdlp_updated_at = now;
        self.save_config();
        let nightly = self.config.ytdlp_nightly;
        self.ask(async move { Got::Tool(format!("yt-dlp: {}", rymplayer::ytdlp::update(nightly).await.unwrap_or_else(|e| e.to_string()))) });
    }

    /// The tools RyM plays through, and the look for a new release.
    fn tool_rows(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, x: f32, mut y: f32, max_x: f32, k: f32) -> f32 {
        let ar = self.config.arabic;
        let on = |on: bool| match (ar, on) {
            (true, true) => "شغال",
            (true, false) => "طافي",
            (false, true) => "On",
            (false, false) => "Off",
        };
        ui.text(fonts, self.tr("الأدوات والتحديثات", "Tools & updates"), x, y, 20.0, [1.0, 1.0, 1.0, 0.8], f32::MAX);
        y += 34.0 * k;
        let bgutil = if rymplayer::bgutil::installed() { self.tr("حدّث مساعد التوكن", "Update token helper") } else { self.tr("نصّب مساعد التوكن", "Install token helper") };
        let labels = [self.tr("حدّث المحلّلات", "Update parsers"), self.tr("حدّث yt-dlp", "Update yt-dlp"), bgutil];
        let nightly = self.config.ytdlp_nightly;
        let pressed = super::extras::button_row(ui, fonts, x, y, k, &labels);
        if pressed.is_some() {
            let msg = self.tr("جاي يحدّث… (دقيقة أو دقيقتين)", "Updating… (a minute or two)").to_string();
            self.tools_note = msg;
        }
        match pressed {
            Some(0) => self.ask(async move { Got::Tool(rymplayer::ytmusicapi::update_parsers(nightly).await) }),
            Some(1) => self.ask(async move { Got::Tool(format!("yt-dlp: {}", rymplayer::ytdlp::update(nightly).await.unwrap_or_else(|e| e.to_string()))) }),
            Some(_) => self.ask(async { Got::Tool(rymplayer::bgutil::install().await.unwrap_or_else(|e| e.to_string())) }),
            None => {}
        }
        y += 40.0 * k;

        let weekly = format!("{}: {}", self.tr("yt-dlp يحدّث نفسه أسبوعياً", "yt-dlp updates weekly"), on(self.config.ytdlp_auto_update));
        let night = format!("{}: {}", self.tr("نسخ yt-dlp اليومية", "yt-dlp nightly builds"), on(nightly));
        match super::extras::button_row(ui, fonts, x, y, k, &[&weekly, &night]) {
            Some(0) => {
                self.config.ytdlp_auto_update = !self.config.ytdlp_auto_update;
                self.save_config();
            }
            Some(1) => {
                self.config.ytdlp_nightly = !self.config.ytdlp_nightly;
                self.save_config();
            }
            _ => {}
        }
        y += 40.0 * k;

        let auto = format!("{}: {}", self.tr("فحص الإصدارات من يفتح", "Check for releases on open"), on(self.config.auto_update_check));
        let beta = format!("{}: {}", self.tr("النسخ التجريبية", "Beta updates"), on(self.config.beta_updates));
        let labels = [auto.as_str(), beta.as_str(), self.tr("افحص هسه", "Check now"), self.tr("صفحة الإصدارات", "Releases page")];
        match super::extras::button_row(ui, fonts, x, y, k, &labels) {
            Some(0) => {
                self.config.auto_update_check = !self.config.auto_update_check;
                self.save_config();
            }
            Some(1) => {
                self.config.beta_updates = !self.config.beta_updates;
                self.save_config();
            }
            Some(2) => {
                self.update_note = self.tr("جاي يفحص…", "Checking…").to_string();
                self.check_updates();
            }
            // Only the page: an update here would put RyM's own window in this one's place.
            Some(_) => {
                if let Err(e) = rymplayer::updates::open_link(&format!("{}/releases", rymplayer::updates::GITHUB)) {
                    self.toast(e.to_string());
                }
            }
            None => {}
        }
        y += 40.0 * k;

        // What the last update said, what bgutil is, and how each way of asking YouTube did.
        let ways = rymplayer::innertube::report();
        let ways = if ways.is_empty() { ways } else { format!("{}: {ways}", self.tr("طرق يوتيوب", "YouTube's ways")) };
        for text in [self.tools_note.clone(), rymplayer::bgutil::status(), ways] {
            if !text.is_empty() {
                y = super::aiset::small_text(ui, fonts, &text, [1.0, 1.0, 1.0, 0.6], x, y, max_x, k);
                y += 6.0 * k;
            }
        }
        y + 16.0 * k
    }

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
        y = self.look_rows(ui, fonts, x, y + 40.0 * k, k);
        let focus = match self.focus.left(Instant::now()) {
            Some((_, left)) => format!("{}: {}", self.tr("مؤقت التركيز", "Focus timer"), core::mm_ss(left)),
            None => format!("{}: {}", self.tr("مؤقت التركيز", "Focus timer"), on(false, ar)),
        };
        let phones = format!("{}: {}", self.tr("اسأل من أربط سماعات", "Ask when headphones connect"), on(self.config.headphones_prompt, ar));
        let vlc = format!("{}: {}", self.tr("شغل الأغاني بـ VLC", "Play songs in VLC"), on(self.config.play_in_vlc, ar));
        let labels: &[&str] = if self.has_vlc { &[&focus, &phones, &vlc] } else { &[&focus, &phones] };
        match super::extras::button_row(ui, fonts, x, y, k, labels) {
            Some(0) => self.toggle_focus(),
            Some(1) => {
                self.config.headphones_prompt = !self.config.headphones_prompt;
                self.save_config();
            }
            Some(2) => {
                self.config.play_in_vlc = !self.config.play_in_vlc;
                if !self.config.play_in_vlc {
                    rymplayer::vlc::stop(&mut self.vlc);
                }
                self.save_config();
            }
            _ => {}
        }
        y += 44.0 * k;
        y = self.key_rows(ui, fonts, x, y, k);
        y = self.tool_rows(ui, fonts, x, y, max_x, k);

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
    fn waking_is_for_the_device_and_the_focus_part() {
        let t = Instant::now();
        let s = Duration::from_secs;
        assert_eq!(super::next_wake(t, false, t, None), None, "nothing asked for: sleep");
        assert_eq!(super::next_wake(t, true, t, None), Some(t + s(3)));
        assert_eq!(super::next_wake(t + s(10), true, t, None), Some(t + s(10)), "overdue: now");
        assert_eq!(super::next_wake(t, false, t, Some(s(60))), Some(t + s(60)));
        assert_eq!(super::next_wake(t, true, t, Some(s(60))), Some(t + s(3)));
    }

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
