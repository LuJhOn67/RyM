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
    pub(super) fn toggle_focus(&mut self) {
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
        self.page_origin = None;
        self.page_requests += 1;
        self.shelf_pending = false;
        self.page_interrupted_shelf = false;
        let top = rymplayer::ram_points::top_tracks(10);
        if top.is_empty() {
            self.searches += 1;
            let n = self.searches;
            self.ask(async move { Got::Found(n, async { rymplayer::api::Api::guest().await?.search("road trip songs".to_string()).await }.await) });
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
                Ok(Some(r)) => Some(Some((r.version, engine_file(&r.files)))),
                Ok(None) => Some(None),
                Err(_) => None,
            })
        });
    }

    /// The tools RyM plays through, and the look for a new release.
    pub(super) fn tool_rows(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, x: f32, mut y: f32, max_x: f32, k: f32) -> f32 {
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
        let pressed = super::extras::button_row(ui, fonts, x, y, k, &[bgutil]);
        if pressed.is_some() {
            let msg = self.tr("جاي يحدّث… (دقيقة أو دقيقتين)", "Updating… (a minute or two)").to_string();
            self.tools_note = msg;
        }
        if pressed.is_some() {
            self.ask(async { Got::Tool(rymplayer::bgutil::install().await.unwrap_or_else(|e| e.to_string())) });
        }
        y += 40.0 * k;

        let auto = format!("{}: {}", self.tr("تحديث تلقائي", "Update by itself"), on(self.config.auto_update_check));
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
                // A download under way keeps its own note.
                if !self.updating {
                    self.update_note = self.tr("جاي يفحص…", "Checking…").to_string();
                    self.check_updates();
                }
            }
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

}

/// The engine's own file in a release: installing any other would put that app in this one's
/// place.
fn engine_file(files: &[(String, String)]) -> Option<String> {
    files.iter().find(|(name, _)| name.starts_with("RyM-Engine") && name.ends_with(".exe")).map(|(_, url)| url.clone())
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    #[test]
    fn the_update_is_the_engines_own_file() {
        let files = |names: &[&str]| names.iter().map(|n| (n.to_string(), format!("u/{n}"))).collect::<Vec<_>>();
        assert_eq!(super::engine_file(&files(&["RyM-Slint.exe", "RyM-Engine-REV3.exe"])).as_deref(), Some("u/RyM-Engine-REV3.exe"));
        assert_eq!(super::engine_file(&files(&["RyM-Slint.exe", "RyM.exe"])), None, "never another app in this one's place");
    }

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
