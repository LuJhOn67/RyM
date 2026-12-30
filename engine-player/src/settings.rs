//! The Settings page: tabs, each a short list of rows.
use super::*;

/// The tabs, in Arabic and English.
const TABS: [(&str, &str); 8] = [
    ("الحساب والربط", "Account & devices"),
    ("المظهر", "Look"),
    ("الصوت", "Sound"),
    ("التشغيل", "Playback"),
    ("التنزيل والأدوات", "Downloads & tools"),
    ("الكلمات", "Lyrics"),
    ("الذوق والذكاء", "Taste & AI"),
    ("البرنامج", "App"),
];
/// A row's height.
const ROW: f32 = 42.0;

/// One line: what it is, its value on a button (lit when on), and what a press does.
pub(super) struct Row {
    pub label: &'static str,
    pub value: String,
    pub on: bool,
    pub act: Act,
}

/// What a press does.
pub(super) type Act = fn(&mut App);

/// What a screen reader's click on a Settings item does.
#[derive(Clone, Copy)]
pub(super) enum Press {
    Tab(usize),
    Row(Act),
}

/// Where each of `widths` goes when laid out from `x`, `gap` apart, going to the next line (`line` lower) past `max_x`.
fn flow(widths: &[f32], x: f32, max_x: f32, gap: f32, line: f32) -> Vec<[f32; 2]> {
    let (mut at, mut y) = (x, 0.0);
    widths
        .iter()
        .map(|w| {
            if at > x && at + w > max_x {
                (at, y) = (x, y + line);
            }
            let place = [at, y];
            at += w + gap;
            place
        })
        .collect()
}

impl App {
    pub(super) fn switch(&self, ar: &'static str, en: &'static str, on: bool, act: fn(&mut App)) -> Row {
        Row { label: self.tr(ar, en), value: if on { self.tr("شغال", "On") } else { self.tr("طافي", "Off") }.into(), on, act }
    }

    /// A press goes to the next value.
    pub(super) fn choice(&self, ar: &'static str, en: &'static str, value: impl Into<String>, act: fn(&mut App)) -> Row {
        Row { label: self.tr(ar, en), value: value.into(), on: false, act }
    }

    /// The rows on one card, from `y`; returns where the next thing goes.
    pub(super) fn setting_rows(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, [x, y, max_x]: [f32; 3], k: f32, rows: &[Row]) -> f32 {
        let row_h = ROW * k;
        ui.rect([x - 14.0 * k, y, max_x - x + 28.0 * k, rows.len() as f32 * row_h + 10.0 * k], 16.0 * k, [1.0, 1.0, 1.0, 0.05]);
        let mut pressed = None;
        for (i, row) in rows.iter().enumerate() {
            let top = y + 5.0 * k + i as f32 * row_h;
            let w = (ui.measure(fonts, &row.value, 15.0)[0] + 28.0 * k).max(90.0 * k);
            let r = [max_x - w, top + 5.0 * k, w, 32.0 * k];
            ui.text(fonts, row.label, x, top + 11.0 * k, 15.0, [1.0, 1.0, 1.0, 0.85], (r[0] - x - 12.0 * k).max(40.0 * k));
            if row.on {
                ui.chosen(r, self.round(r[3]), self.picked(0.22));
            }
            if ui.button(fonts, r, &row.value) {
                pressed = Some(row.act);
            }
            self.settings_spoken.push((format!("{}: {}", row.label, row.value), row.on, Press::Row(row.act)));
        }
        if let Some(act) = pressed {
            act(self);
        }
        y + rows.len() as f32 * row_h + 26.0 * k
    }

    /// Buttons beside each other, on as many lines as they need, the ones `lit` marked.
    #[allow(clippy::too_many_arguments)]
    fn chips(&self, ui: &mut ui::Ui, fonts: &mut FontSystem, [x, y, max_x]: [f32; 3], k: f32, labels: &[&str], lit: impl Fn(usize) -> bool) -> (Option<usize>, f32) {
        let widths: Vec<f32> = labels.iter().map(|l| ui.measure(fonts, l, 15.0)[0] + 26.0 * k).collect();
        let places = flow(&widths, x, max_x, 8.0 * k, 40.0 * k);
        let mut pressed = None;
        for (i, ([px, py], w)) in places.iter().zip(&widths).enumerate() {
            let r = [*px, y + py, *w, 32.0 * k];
            if lit(i) {
                ui.chosen(r, self.round(r[3]), self.picked(0.26));
            }
            if ui.button(fonts, r, labels[i]) {
                pressed = Some(i);
            }
        }
        (pressed, y + places.last().map_or(0.0, |p| p[1]) + 48.0 * k)
    }

    pub(super) fn setting_head(&self, ui: &mut ui::Ui, fonts: &mut FontSystem, x: f32, y: f32, k: f32, text: &str) -> f32 {
        ui.text(fonts, text, x, y, 20.0, [1.0, 1.0, 1.0, 0.8], f32::MAX);
        y + 34.0 * k
    }

    #[allow(clippy::too_many_arguments)]
    fn setting_slider(&self, ui: &mut ui::Ui, fonts: &mut FontSystem, id: u64, [x, y]: [f32; 2], k: f32, label: &str, value: &mut f32) -> bool {
        ui.text(fonts, label, x, y, 15.0, [1.0, 1.0, 1.0, 0.85], f32::MAX);
        ui.slider(id, [x, y + 24.0 * k, 360.0 * k, 26.0 * k], value)
    }

    fn save_sound(&mut self) {
        rymplayer::fx::set(self.config.fx());
        self.save_config();
    }

    pub(super) fn settings_page(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, sw: f32, sh: f32, k: f32) {
        let x = 64.0 * k;
        let max_x = (sw - self.content_off[0] - 32.0 * k).min(720.0 * k).max(x + 240.0 * k);
        // Under the floating tab bar the page has no title of its own above it.
        let top = if self.pill_mode() { 16.0 * k } else { LIST_TOP * k + 8.0 * k };
        let max_s = (self.settings_h - (sh - top)).max(0.0);
        self.settings_scroll_to = self.settings_scroll_to.clamp(0.0, max_s);
        self.settings_scroll = self.settings_scroll.clamp(0.0, max_s);
        let mut y = top - self.settings_scroll;

        let ar = self.config.arabic;
        let names = TABS.map(|t| if ar { t.0 } else { t.1 });
        let tab = self.settings_tab;
        let (picked, below) = self.chips(ui, fonts, [x, y, max_x], k, &names, |i| i == tab);
        if let Some(i) = picked {
            self.open_settings_tab(i);
        }
        let open = self.settings_tab;
        self.settings_spoken = names.iter().enumerate().map(|(i, n)| (n.to_string(), i == open, Press::Tab(i))).collect();
        y = below + 12.0 * k;
        y = match tab {
            0 => self.account_tab(ui, fonts, x, y, max_x, k),
            1 => self.look_tab(ui, fonts, x, y, max_x, k),
            2 => self.sound_tab(ui, fonts, x, y, max_x, k),
            3 => self.playback_tab(ui, fonts, x, y, max_x, k),
            4 => self.download_tab(ui, fonts, x, y, max_x, k),
            5 => self.lyrics_tab(ui, fonts, x, y, max_x, k),
            6 => {
                let y = self.ai_section(ui, fonts, x, y, max_x, k) + 8.0 * k;
                self.taste_section(ui, fonts, x, y, max_x, k)
            }
            _ => self.app_tab(ui, fonts, x, y, max_x, k),
        };
        let version = if self.update_note.is_empty() { format!("RyM {}", rymplayer::VERSION) } else { format!("RyM {} · {}", rymplayer::VERSION, self.update_note) };
        ui.text(fonts, &version, x, y, 12.0, [1.0, 1.0, 1.0, 0.4], f32::MAX);
        self.settings_h = y + 40.0 * k + self.settings_scroll - top;
    }

    pub(super) fn open_settings_tab(&mut self, i: usize) {
        self.settings_tab = i;
        (self.settings_scroll, self.settings_scroll_to) = (0.0, 0.0);
    }

    fn account_tab(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, x: f32, mut y: f32, max_x: f32, k: f32) -> f32 {
        y = self.setting_head(ui, fonts, x, y, k, "YouTube Music");
        let signed_in = rymplayer::secret::has_cookie();
        let status = if self.signing_in {
            self.tr("جاي يسجّل دخول…", "Signing in…")
        } else if signed_in {
            self.tr("مسجّل دخول ✓ (الرئيسية وقوائمك والإعجابات شغالة)", "Signed in ✓ (Home, playlists and likes work)")
        } else {
            self.tr("ضيف: سجّل دخول حتى تطلع قوائمك وإعجاباتك", "Guest: sign in for your playlists and likes")
        };
        ui.text(fonts, status, x, y, 15.0, [1.0, 1.0, 1.0, 0.7], max_x - x);
        y += 30.0 * k;
        if signed_in {
            if ui.button(fonts, [x, y, 150.0 * k, 34.0 * k], self.tr("تسجيل الخروج", "Sign out")) {
                if super::points::pressed_twice(&mut self.reset_asked, super::accounts::SIGN_OUT) {
                    self.sign_out();
                    self.toast(self.tr("تم تسجيل الخروج", "Signed out"));
                } else {
                    self.toast(self.tr("اضغط مرة ثانية للتأكيد", "Press again to confirm"));
                }
            }
        } else if ui.button(fonts, [x, y, 230.0 * k, 34.0 * k], self.tr("تسجيل الدخول بيوتيوب ميوزك", "Sign in to YouTube Music")) {
            self.start_sign_in();
        }
        y += 52.0 * k;
        let discord = self.switch("اعرض الأغنية بـ Discord", "Show the song in Discord", self.config.discord, |a| {
            a.config.discord ^= true;
            a.save_config();
            if a.config.discord {
                a.media_told = None;
            } else {
                rymplayer::discord::show(&a.config.discord_app_id, rymplayer::discord::Show::Off);
            }
        });
        y = self.setting_rows(ui, fonts, [x, y, max_x], k, &[discord]);
        y = self.account_rows(ui, fonts, x, y, max_x, k);
        self.phone_rows(ui, fonts, x, y, k)
    }

    fn look_tab(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, x: f32, mut y: f32, max_x: f32, k: f32) -> f32 {
        let at = |y: f32| [x, y, max_x];
        y = self.setting_head(ui, fonts, x, y, k, self.tr("الستايل والزجاج", "Style & glass"));
        let style = self.style;
        let (picked, below) = self.chips(ui, fonts, at(y), k, &STYLES, |i| i == style);
        if let Some(i) = picked {
            self.set_style(i);
        }
        y = below + 6.0 * k;
        let mut sliders = vec![
            (self.tr("البلر", "Blur"), 10, self.blur, 40.0),
            (self.tr("الانكسار", "Refraction"), 11, self.bend, 120.0),
            (self.tr("تشتيت الألوان", "Dispersion"), 12, self.disp, 0.5),
        ];
        // Windows frosts the desktop its own way: the tint is only the app's to set on Linux.
        if cfg!(target_os = "linux") && self.see_through() {
            sliders.push((self.tr("الشفافية", "Transparency"), super::CLEAR_SLIDER, self.clear, super::CLEAR_MAX));
        }
        for (label, id, value, max) in sliders {
            let shown = if id == super::CLEAR_SLIDER { format!("{label}  {:.0}%", value * 100.0) } else if max < 1.0 { format!("{label}  {value:.2}") } else { format!("{label}  {value:.0}") };
            let mut v = value / max;
            if self.setting_slider(ui, fonts, id, [x, y], k, &shown, &mut v) {
                match id {
                    10 => self.blur = v * max,
                    11 => self.bend = v * max,
                    super::CLEAR_SLIDER => self.clear = v * max,
                    _ => self.disp = v * max,
                }
                self.theme_moved = true;
                self.title();
            }
            y += 62.0 * k;
        }
        let (reset, below) = self.chips(ui, fonts, at(y), k, &[self.tr("رجّع الزجاج للافتراضي", "Reset glass")], |_| false);
        if reset.is_some() {
            (self.blur, self.bend, self.disp, self.clear) = (BLUR0, BEND0, DISP0, super::CLEAR0);
            self.save_theme();
            self.title();
        }
        y = below + 6.0 * k;

        let frames = match self.fps_limit {
            0 => self.tr("تلقائي", "Auto").to_string(),
            n => format!("{n}"),
        };
        let mut rows = vec![
            self.switch("لون الأغنية بالخلفية", "The song's colour behind the glass", self.song_color, |a| {
                a.song_color ^= true;
                a.save_theme();
            }),
            self.switch("وضع النهار", "Light mode", self.light_mode, |a| {
                a.light_mode ^= true;
                // NieR has its own paper look, so nothing has to be turned off for it.
                if a.light_mode && a.config.palette != super::look::NIER && (a.song_color || a.desktop_capture) {
                    a.toast(a.tr("وضع النهار يشتغل من تطفي لون الأغنية والريفلكشن", "Light Mode applies when Song colour & Reflections are off"));
                }
                a.save_theme();
            }),
            self.switch("أضواء متحركة (Aurora)", "Moving lights (Aurora)", self.config.aurora, |a| {
                a.config.aurora ^= true;
                a.save_config();
            }),
            self.switch("مطر على الزجاج", "Rain on the glass", self.rain_on, |a| {
                a.rain_on ^= true;
                a.save_theme();
            }),
        ];
        if self.desktop_glass_supported() {
            rows.insert(0, self.switch("زجاج يطلع سطح المكتب من وراه", "See the desktop through the glass", self.desktop_glass, |a| {
                a.desktop_glass ^= true;
                if let Some(tb) = &a.taskbar {
                    tb.set_backdrop(a.desktop_glass);
                }
                a.save_theme();
                a.say_glass();
            }));
        }
        if cfg!(windows) {
            rows.insert(1, self.switch("انكسار سطح المكتب", "Bend the desktop behind", self.desktop_capture, |a| {
                a.desktop_capture ^= true;
                if a.desktop_capture {
                    // The window has to be left out of the picture it looks at.
                    a.toast(a.tr("النافذة تختفي من تصوير ويندوز وهذا شغال — اضغط F12 للسكرين شوت 📸", "Hidden from OS capture while on — press F12 for screenshots 📸"));
                }
                a.save_theme();
            }));
        }
        y = self.setting_rows(ui, fonts, at(y), k, &rows);
        if self.rain_on {
            let drops = (self.rain_amount * RAIN_RATE).round();
            let shown = format!("{}  {drops}", self.tr("كمية المطر (قطرة بالثانية)", "Rain (drops a second)"));
            let mut v = self.rain_amount;
            if self.setting_slider(ui, fonts, RAIN_SLIDER, [x, y], k, &shown, &mut v) {
                self.rain_amount = v;
                self.theme_moved = true;
            }
            y += 66.0 * k;
        }

        y = self.setting_head(ui, fonts, x, y, k, self.tr("الألوان والحركة", "Colours & motion"));
        let rows = [
            self.choice("الألوان", "Colours", self.palette_name(), App::next_colours),
            self.switch("لون من غلاف الأغنية", "Accent from the cover", self.config.accent_from_cover, |a| {
                a.config.accent_from_cover ^= true;
                a.save_config();
            }),
            self.switch("أسطوانة فينيل", "Vinyl record", self.config.vinyl, |a| {
                a.config.vinyl ^= true;
                a.save_config();
            }),
            self.switch("الموجة المتحركة", "Moving wave", self.config.visualizer, |a| {
                a.config.visualizer ^= true;
                a.save_config();
            }),
            self.switch("تقليل الحركة", "Less motion", self.config.less_motion, |a| {
                a.config.less_motion ^= true;
                a.save_config();
            }),
            Row { on: self.fps_limit > 0, ..self.choice("الفريمات بالثانية", "Frames a second", frames, |a| {
                let hz = (1.0 / a.gap.as_secs_f32()).round() as u32;
                a.fps_limit = next_choice(a.fps_limit as f32, &fps_choices(hz)) as u32;
                a.save_theme();
            }) },
            self.switch("مراقب الأداء", "Performance monitor", self.config.perf_badge, |a| {
                a.config.perf_badge ^= true;
                a.save_config();
            }),
        ];
        y = self.setting_rows(ui, fonts, at(y), k, &rows);
        y = self.look_rows(ui, fonts, x, y, k) + 8.0 * k;
        self.icon_section(ui, fonts, x, y, k)
    }

    fn sound_tab(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, x: f32, mut y: f32, max_x: f32, k: f32) -> f32 {
        let at = |y: f32| [x, y, max_x];
        y = self.setting_head(ui, fonts, x, y, k, self.tr("السرعة والصدى", "Speed & reverb"));
        let modes = rymplayer::fx::MODES;
        let (now_speed, now_reverb) = (self.config.speed, self.config.reverb);
        let lit = |i: usize| (now_speed - modes[i].1).abs() < 0.02 && (now_reverb - modes[i].3).abs() < 0.05;
        let (picked, below) = self.chips(ui, fonts, at(y), k, &modes.map(|m| m.0), lit);
        if let Some(i) = picked {
            (self.config.speed, self.config.pitch, self.config.reverb) = (modes[i].1, modes[i].2, modes[i].3);
            self.apply_speed();
            self.save_sound();
        }
        y = below;
        let speed = self.speed_now();
        let mut v = ((speed - 0.5) / 1.5).clamp(0.0, 1.0);
        if self.setting_slider(ui, fonts, SPEED_SLIDER, [x, y], k, &format!("{}  {speed:.2}x", self.tr("السرعة", "Speed")), &mut v) {
            self.set_speed_now(0.5 + v * 1.5);
            self.config_moved = true;
        }
        y += 62.0 * k;
        let mut v = self.config.reverb.clamp(0.0, 1.0);
        if self.setting_slider(ui, fonts, REVERB_SLIDER, [x, y], k, &format!("{}  {:.0}%", self.tr("الصدى", "Reverb"), v * 100.0), &mut v) {
            self.config.reverb = v;
            rymplayer::fx::set(self.config.fx());
            self.config_moved = true;
        }
        y += 70.0 * k;

        y = self.setting_head(ui, fonts, x, y, k, self.tr("المعادل (EQ)", "Equalizer (EQ)"));
        let presets: Vec<&str> = rymplayer::fx::PRESETS.iter().map(|p| p.0).collect();
        let preset = self.config.eq_preset;
        let (picked, below) = self.chips(ui, fonts, at(y), k, &presets, |i| i == preset);
        if let Some(i) = picked {
            self.config.eq_preset = i;
            self.save_sound();
        }
        y = below;
        if self.config.eq_preset == 5 {
            for (bi, &hz) in rymplayer::fx::BANDS.iter().enumerate() {
                let hz = if hz >= 1000.0 { format!("{:.1}kHz", hz / 1000.0) } else { format!("{hz:.0}Hz") };
                let db = self.config.eq_custom[bi];
                ui.text(fonts, &format!("{hz}  {db:+.1} dB"), x, y, 14.0, [1.0, 1.0, 1.0, 0.78], 180.0 * k);
                let mut v = ((db + 12.0) / 24.0).clamp(0.0, 1.0);
                if ui.slider(EQ_SLIDER_BASE + bi as u64, [x + 184.0 * k, y, 220.0 * k, 24.0 * k], &mut v) {
                    self.config.eq_custom[bi] = v * 24.0 - 12.0;
                    rymplayer::fx::set(self.config.fx());
                    self.config_moved = true;
                }
                y += 32.0 * k;
            }
            y += 10.0 * k;
        }
        y = self.autoeq_row(ui, fonts, x, y, k);

        y = self.setting_head(ui, fonts, x, y, k, self.tr("مستوى الصوت", "Loudness"));
        let mut rows = vec![
            self.switch("صوت متساوي بين الأغاني", "Even loudness", self.config.normalize, |a| {
                a.config.normalize ^= true;
                a.save_sound();
            }),
            Row { on: self.vol_max() > 1.0, ..self.choice("الصوت لحد", "Volume up to", format!("{:.0}%", self.vol_max() * 100.0), |a| {
                a.config.volume_max = next_choice(a.vol_max(), &[1.0, 1.5, 2.0, 3.0]);
                let vmax = a.vol_max();
                if let Some(audio) = &a.audio {
                    audio.set_volume(audio.volume().min(vmax));
                }
                a.save_sound();
            }) },
            self.switch("كاريوكي (بدون صوت المغني)", "Karaoke (vocals off)", self.config.vocals_off, App::toggle_karaoke),
            self.choice("سرعة السوالف الطويلة", "Long talks' speed", format!("{}×", self.config.talk_speed), |a| {
                a.config.talk_speed = next_choice(a.config.talk_speed, &rymplayer::talk_place::SPEEDS);
                a.save_config();
                a.apply_speed();
            }),
            self.switch("اسأل من أربط سماعات", "Ask when headphones connect", self.config.headphones_prompt, |a| {
                a.config.headphones_prompt ^= true;
                a.save_config();
            }),
        ];
        if self.has_vlc {
            rows.push(self.switch("شغل الأغاني بـ VLC", "Play songs in VLC", self.config.play_in_vlc, |a| {
                a.config.play_in_vlc ^= true;
                if !a.config.play_in_vlc {
                    rymplayer::vlc::stop(&mut a.vlc);
                }
                a.save_config();
            }));
        }
        self.setting_rows(ui, fonts, at(y), k, &rows)
    }

    fn playback_tab(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, x: f32, mut y: f32, max_x: f32, k: f32) -> f32 {
        let at = |y: f32| [x, y, max_x];
        y = self.setting_head(ui, fonts, x, y, k, self.tr("بين أغنية وأغنية", "From song to song"));
        let fade = match self.config.crossfade {
            0 => self.tr("طافي", "Off").to_string(),
            n => format!("{n} {}", self.tr("ث", "s")),
        };
        let rows = [
            self.switch("كمّل براديو من تخلص القائمة", "Radio when the list ends", self.auto_radio, |a| {
                a.auto_radio ^= true;
                a.save_theme();
            }),
            self.switch("مزج تلقائي (Automix)", "Automix DJ", self.config.automix, |a| {
                a.config.automix ^= true;
                a.save_config();
            }),
            Row { on: self.config.crossfade > 0, ..self.choice("تداخل الأغاني (Crossfade)", "Crossfade", fade, |a| {
                a.config.crossfade = next_choice(a.config.crossfade as f32, &[0.0, 3.0, 6.0, 9.0]) as u8;
                a.save_config();
            }) },
            self.switch("بدون فاصل (من يكون التداخل طافي)", "Gapless (with no crossfade)", self.config.gapless, |a| {
                a.config.gapless ^= true;
                a.save_config();
            }),
            self.switch("تخزين الأغنية بالرام (إذا طافي يستخدم القرص)", "Buffer song in RAM (off uses disk)", self.config.buffer_song_in_ram, |a| {
                a.config.buffer_song_in_ram ^= true;
                a.save_config();
                a.toast(a.tr("التغيير يشتغل من الأغنية الجاية", "The change applies to the next song").to_string());
            }),
            self.switch("كاش الأغاني والأغلفة", "Cache songs and covers", self.config.media_cache, |a| {
                a.config.media_cache ^= true;
                a.save_config();
                let title = a.tr("كاش الأغاني والأغلفة", "Song and cover cache").to_string();
                let text = a.tr("تشغيل الكاش يوفر النت ويسرّع إعادة الفتح لكنه يستخدم مساحة. إطفاؤه يوفر مساحة لكنه يحتاج نت أكثر. التغيير للأغاني الجديدة؛ الكاش القديم ما ينحذف تلقائياً.", "Cache saves data and speeds up repeat playback but uses disk space. Turning it off saves space but uses more data. It applies to new songs; existing cache is not deleted.").to_string();
                a.rt.spawn_blocking(move || { rfd::MessageDialog::new().set_title(title).set_description(text).show(); });
            }),
            self.switch("تخطي الصمت", "Skip silence", self.config.skip_silence, |a| {
                a.config.skip_silence ^= true;
                a.save_sound();
            }),
            self.switch("تخطي المقاطع غير الموسيقية (SponsorBlock)", "Skip non-music parts (SponsorBlock)", self.config.sponsorblock, |a| {
                a.config.sponsorblock ^= true;
                a.save_config();
            }),
            self.choice("الأسهم تقفز", "Arrow keys skip", format!("{} {}", self.config.seek_step, self.tr("ث", "s")), |a| {
                a.config.seek_step = next_choice(a.config.seek_step as f32, &[5.0, 10.0, 15.0, 30.0]) as u32;
                a.save_config();
            }),
        ];
        y = self.setting_rows(ui, fonts, at(y), k, &rows);

        y = self.setting_head(ui, fonts, x, y, k, self.tr("منين تجي الأغاني", "Where songs come from"));
        let rows = [
            self.switch("فضّل FLAC (lossless)", "Prefer lossless (FLAC)", self.config.prefer_lossless, |a| {
                a.config.prefer_lossless ^= true;
                a.save_config();
            }),
            Row { on: self.config.js_node, ..self.choice("محرك JavaScript", "JavaScript engine", js_engine(self.config.arabic, self.config.js_node, rymplayer::ytjs::last_run()), |a| {
                a.config.js_node ^= true;
                a.save_config();
            }) },
        ];
        y = self.setting_rows(ui, fonts, at(y), k, &rows);
        self.folder_section(ui, fonts, x, y, max_x, k)
    }

    fn download_tab(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, x: f32, mut y: f32, max_x: f32, k: f32) -> f32 {
        y = self.setting_head(ui, fonts, x, y, k, self.tr("التنزيل والأغاني المحفوظة", "Downloads & kept songs"));
        let size = match self.config.cache_limit_gb {
            0 => self.tr("بلا حد", "No limit").to_string(),
            n => format!("{n} GB"),
        };
        let clear = format!("{} ({})", self.tr("امسحها", "Clear"), rymplayer::stream::size_text(self.cache_bytes));
        let rows = [
            self.switch("تنزيل بأفضل جودة", "Best download quality", self.config.download_best, |a| {
                a.config.download_best ^= true;
                a.save_config();
            }),
            self.choice("اتصالات التنزيل", "Download connections", self.config.download_connections.to_string(), |a| {
                a.config.download_connections = next_choice(a.config.download_connections as f32, &[1.0, 2.0, 4.0, 8.0, 16.0]) as u8;
                a.save_config();
            }),
            self.choice("أقصى حجم للأغاني المحفوظة", "Keep played songs up to", size, |a| {
                // Only saved here: the cache is trimmed when the next song opens, not on each press.
                a.config.cache_limit_gb = next_choice(a.config.cache_limit_gb as f32, &[0.0, 1.0, 2.0, 5.0, 10.0, 20.0, 50.0]) as u32;
                a.save_config();
            }),
            self.choice("الأغاني المحفوظة للتشغيل", "Played songs kept on this PC", clear, |a| {
                let keep = a.tracks.get(a.song).map(|t| t.video_id.clone()).unwrap_or_default();
                a.ask(async move {
                    let done = tokio::task::spawn_blocking(move || (rymplayer::stream::clear_cache(&keep), rymplayer::stream::cache_size()));
                    let (freed, left) = done.await.unwrap_or_default();
                    Got::Cache(left, Some(freed))
                });
            }),
        ];
        y = self.setting_rows(ui, fonts, [x, y, max_x], k, &rows);
        self.tool_rows(ui, fonts, x, y, max_x, k)
    }

    fn lyrics_tab(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, x: f32, mut y: f32, max_x: f32, k: f32) -> f32 {
        let idle = match self.config.screen_saver_min {
            0 => self.tr("طافية", "Off").to_string(),
            n => format!("{n} {}", self.tr("دقايق خمول", "min idle")),
        };
        let rows = [
            self.choice("حجم الكلمات", "Lyrics size", self.config.lyrics_font.to_string(), |a| {
                a.config.lyrics_font = next_choice(a.config.lyrics_font as f32, &[18.0, 22.0, 25.0, 30.0, 36.0, 42.0]) as u8;
                a.save_config();
            }),
            self.switch("الياباني بحروف إنكليزية (روماجي)", "Japanese in Latin letters (romaji)", self.config.romaji, |a| {
                a.config.romaji ^= true;
                a.save_config();
            }),
            self.switch("كلمات عائمة فوق البرامج", "Floating lyrics", self.config.lyrics_overlay, |a| {
                a.config.lyrics_overlay ^= true;
                a.save_config();
            }),
            Row { on: self.config.screen_saver_min > 0, ..self.choice("شاشة توقف بالكلمات", "Screen saver with the lyrics", idle, App::next_saver) },
        ];
        y = self.setting_head(ui, fonts, x, y, k, self.tr("الكلمات", "Lyrics"));
        self.setting_rows(ui, fonts, [x, y, max_x], k, &rows)
    }

    fn app_tab(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, x: f32, mut y: f32, max_x: f32, k: f32) -> f32 {
        let at = |y: f32| [x, y, max_x];
        y = self.setting_head(ui, fonts, x, y, k, self.tr("البرنامج والنوافذ", "The app & its windows"));
        let rows = [
            self.choice("اللغة", "Language", if self.config.arabic { "العربية" } else { "English" }, App::toggle_language),
            self.choice("من أسد النافذة", "When closing the window", self.close_label(), App::next_close),
            self.choice("المشغل المصغّر", "Mini player", "Ctrl+M", App::toggle_mini_mode),
        ];
        y = self.setting_rows(ui, fonts, at(y), k, &rows);
        y = self.float_rows(ui, fonts, x, y, k) + 8.0 * k;

        y = self.setting_head(ui, fonts, x, y, k, self.tr("المؤقتات", "Timers"));
        let (on, focus) = match self.focus.left(Instant::now()) {
            Some((_, left)) => (true, rymplayer::player_core::mm_ss(left)),
            None => (false, self.tr("طافي", "Off").to_string()),
        };
        let sleep = match self.sleep_until {
            Some(until) => {
                let left = until.saturating_duration_since(Instant::now()).as_secs();
                format!("{}:{:02}", left / 60, left % 60)
            }
            None => self.tr("طافي", "Off").to_string(),
        };
        let rows = [
            Row { on: self.sleep_until.is_some(), ..self.choice("مؤقت النوم (15، 30، 60 دقيقة)", "Sleep timer (15, 30, 60 min)", sleep, |a| {
                let left = a.sleep_until.map_or(0, |u| u.saturating_duration_since(Instant::now()).as_secs().div_ceil(60));
                let mins = next_sleep(left);
                a.sleep_until = (mins > 0).then(|| Instant::now() + std::time::Duration::from_secs(mins * 60));
            }) },
            Row { on, ..self.choice("مؤقت التركيز", "Focus timer", focus, App::toggle_focus) },
            self.switch("المنبّه (والبرنامج مفتوح)", "Alarm (while open)", self.config.alarm_on, |a| {
                a.config.alarm_on ^= true;
                a.set_alarm(0);
            }),
        ];
        y = self.setting_rows(ui, fonts, at(y), k, &rows);
        ui.text(fonts, &format!("{}  {}", self.tr("وقت المنبّه", "Alarm time"), self.config.alarm_time), x, y + 6.0 * k, 15.0, [1.0, 1.0, 1.0, 0.85], f32::MAX);
        let steps = [(self.tr("−س", "−h"), -60), (self.tr("+س", "+h"), 60), (self.tr("−د", "−m"), -5), (self.tr("+د", "+m"), 5)];
        for (i, (label, by)) in steps.into_iter().enumerate() {
            if ui.button(fonts, [max_x - (4 - i) as f32 * 46.0 * k + 6.0 * k, y, 40.0 * k, 32.0 * k], label) {
                self.set_alarm(by);
            }
        }
        y += 60.0 * k;

        y = self.setting_head(ui, fonts, x, y, k, self.tr("اختصارات الكيبورد", "Keyboard shortcuts"));
        y = self.key_rows(ui, fonts, x, y, k) + 8.0 * k;
        self.community_section(ui, fonts, x, y, k)
    }

    /// Moves the alarm's time by `mins`.
    fn set_alarm(&mut self, mins: i32) {
        self.config.alarm_time = alarm::shift_time(&self.config.alarm_time, mins);
        self.config.alarm_rang = alarm::rang_when_set(chrono::Local::now().naive_local(), &self.config.alarm_time);
        self.save_config();
    }
}

/// The sleep timer's next length in minutes (0 is off), with `left` minutes still to go.
fn next_sleep(left: u64) -> u64 {
    match left {
        0 => 15,
        1..=15 => 30,
        16..=30 => 60,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::{TABS, flow, next_sleep};

    #[test]
    fn buttons_go_to_the_next_line_when_the_first_is_full() {
        assert_eq!(flow(&[40.0, 40.0, 40.0], 10.0, 100.0, 5.0, 30.0), [[10.0, 0.0], [55.0, 0.0], [10.0, 30.0]]);
        // One wider than the page stays on its line instead of leaving an empty one.
        assert_eq!(flow(&[200.0, 40.0], 10.0, 100.0, 5.0, 30.0), [[10.0, 0.0], [10.0, 30.0]]);
        assert!(flow(&[], 10.0, 100.0, 5.0, 30.0).is_empty());
    }

    #[test]
    fn the_sleep_timer_goes_round() {
        assert_eq!([0, 15, 14, 30, 60].map(next_sleep), [15, 30, 30, 60, 0]);
    }

    #[test]
    fn every_tab_has_its_own_name() {
        for pick in [|t: &(&'static str, &'static str)| t.0, |t: &(&'static str, &'static str)| t.1] {
            let mut names: Vec<&str> = TABS.iter().map(pick).collect();
            names.sort();
            names.dedup();
            assert_eq!(names.len(), TABS.len());
        }
    }
}
