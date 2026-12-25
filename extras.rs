//! The rows of RyM's Settings the engine didn't have: the points file, your taste, the app icon
//! and the community links.
use super::*;

/// RyM's own icons: the id RyM's settings keep, the name, the picture.
const APP_ICONS: [(&str, &str, &[u8]); 3] = [
    ("freak", "Freak", include_bytes!("../../RyM/assets/icons/rym-slint.png")),
    ("pear", "Pear", include_bytes!("../../RyM/assets/icons/rym-pear.png")),
    ("logo", "RyM logo", include_bytes!("../../RyM/assets/icons/rym-logo.png")),
];

/// The icon RyM's settings name: one of [`APP_ICONS`], or a picture's path.
fn picture(choice: &str) -> Option<image::DynamicImage> {
    match APP_ICONS.iter().find(|i| i.0 == choice) {
        Some(i) => image::load_from_memory(i.2).ok(),
        None => image::open(choice).ok(),
    }
}

fn square(img: &image::DynamicImage, side: u32) -> image::RgbaImage {
    img.resize_to_fill(side, side, image::imageops::FilterType::Lanczos3).to_rgba8()
}

/// The settings' icon; Freak when none is set or the picture can't be read.
pub(super) fn icon_image(choice: Option<&str>) -> image::RgbaImage {
    let img = choice.and_then(picture).or_else(|| picture(APP_ICONS[0].0)).expect("RyM's own icon");
    square(&img, 256)
}

/// YouTube Music's "m:ss" or "h:mm:ss", in seconds.
pub(super) fn listed_secs(duration: &str) -> Option<f32> {
    if !duration.contains(':') {
        return None;
    }
    duration.split(':').try_fold(0.0, |total, part| Some(total * 60.0 + part.trim().parse::<u32>().ok()? as f32))
}

/// The speed for a song of this `length`: long talks have their own.
pub(super) fn speed_for(speed: f32, talk_speed: f32, length: Option<f32>) -> f32 {
    if length.is_some_and(rymplayer::talk_place::is_long) { talk_speed } else { speed }
}

pub(super) fn window_icon(img: &image::RgbaImage) -> Option<winit::window::Icon> {
    winit::window::Icon::from_rgba(img.as_raw().clone(), img.width(), img.height()).ok()
}

/// The title bar's picture tile. The choice is in its id: the UI keeps a tile by id.
pub(super) fn icon_tile(choice: Option<&str>, img: &image::RgbaImage) -> (String, Vec<u8>) {
    let small = image::imageops::resize(img, ui::THUMB, ui::THUMB, image::imageops::FilterType::Lanczos3);
    (format!("app-icon|{}", choice.unwrap_or(APP_ICONS[0].0)), small.into_raw())
}

/// Whether `text` reads like a RaM points file (RyM's own check).
fn is_points_file(text: &str) -> bool {
    text.lines().any(|l| l.starts_with("#reset\t") || l.split('\t').count() >= 3)
}

/// `text` in lines no wider than `max`, broken between words.
pub(super) fn wrap(text: &str, max: f32, mut width: impl FnMut(&str) -> f32) -> Vec<String> {
    let mut lines = Vec::new();
    for part in text.lines() {
        // Each line is laid out on its own: one that starts with a Latin name in Arabic text
        // needs the right-to-left mark, or it comes out left to right.
        let rtl = part.chars().find(|c| c.is_alphabetic()).is_some_and(|c| ('\u{590}'..='\u{8FF}').contains(&c));
        let first = lines.len();
        let mut line = String::new();
        for word in part.split_whitespace() {
            let next = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            if !line.is_empty() && width(&next) > max {
                lines.push(std::mem::replace(&mut line, word.to_string()));
            } else {
                line = next;
            }
        }
        if !line.is_empty() {
            lines.push(line);
        }
        if rtl {
            lines[first..].iter_mut().for_each(|l| l.insert(0, '\u{200F}'));
        }
    }
    lines
}

/// Buttons side by side from `x`; the pressed one's place in `labels`.
pub(super) fn button_row(ui: &mut ui::Ui, fonts: &mut FontSystem, x: f32, y: f32, k: f32, labels: &[&str]) -> Option<usize> {
    let mut bx = x;
    let mut pressed = None;
    for (i, label) in labels.iter().enumerate() {
        let w = ui.measure(fonts, label, 14.0)[0] + 24.0 * k;
        if ui.button(fonts, [bx, y, w, 32.0 * k], label) {
            pressed = Some(i);
        }
        bx += w + 8.0 * k;
    }
    pressed
}

impl App {
    /// Puts the settings' icon on the window, the taskbar and the title bar.
    pub(super) fn apply_icon(&mut self, img: &image::RgbaImage) {
        self.app_icon = icon_tile(self.config.gui_icon.as_deref(), img);
        if let Some(g) = &self.gpu {
            g.window.set_window_icon(window_icon(img));
            #[cfg(windows)]
            {
                use winit::platform::windows::WindowExtWindows as _;
                g.window.set_taskbar_icon(window_icon(img));
            }
            g.window.request_redraw();
        }
        self.tray_icon_changed(img);
    }

    fn set_icon(&mut self, choice: String, img: &image::RgbaImage) {
        self.config.gui_icon = Some(choice);
        self.save_config();
        self.apply_icon(img);
        let msg = self.tr("تغيّرت أيقونة البرنامج", "App icon changed");
        self.toast(msg);
    }

    /// Runs `job` (a file dialog and what follows it) on a thread of its own: closing the app
    /// would wait for one on tokio's blocking pool. `None`: the dialog was cancelled.
    pub(super) fn on_thread(&self, job: impl FnOnce() -> Option<Got> + Send + 'static) {
        let (tx, wake) = (self.tx.clone(), self.wake.clone());
        std::thread::spawn(move || {
            if let Some(got) = job() {
                let _ = tx.send(got);
                if let Some(w) = wake {
                    let _ = w.send_event(UserEvent::Wake);
                }
            }
        });
    }

    fn save_points(&self) {
        let title = self.tr("حفظ النقاط بملف", "Save points to a file");
        let saved = self.tr("انحفظت النقاط بـ", "Points saved to");
        self.on_thread(move || {
            let name = format!("RyM RaM points {}.txt", rymplayer::ram_points::today());
            let file = rfd::FileDialog::new().set_title(title).set_file_name(name).add_filter("RaM points", &["txt"]).save_file()?;
            Some(Got::Said(match std::fs::write(&file, rymplayer::ram_points::export_scores()) {
                Ok(()) => format!("{saved} {}", file.display()),
                Err(e) => e.to_string(),
            }))
        });
    }

    fn add_points(&self) {
        let title = self.tr("إضافة نقاط من ملف", "Add points from a file");
        let added = self.tr("أغاني انضافت أو تحدّثت", "Songs added or updated");
        let not_one = self.tr("هذا مو ملف نقاط RaM", "Not a RaM points file");
        self.on_thread(move || {
            let file = rfd::FileDialog::new().set_title(title).add_filter("RaM points", &["txt"]).pick_file()?;
            Some(Got::Said(match std::fs::read_to_string(&file) {
                Ok(text) if is_points_file(&text) => format!("{added}: {}", rymplayer::ram_points::merge_file(&text)),
                Ok(_) => not_one.to_string(),
                Err(e) => e.to_string(),
            }))
        });
    }

    fn pick_icon(&self) {
        let title = self.tr("أيقونة البرنامج", "App icon");
        self.on_thread(move || {
            let file = rfd::FileDialog::new().set_title(title).add_filter("PNG, JPEG", &["png", "jpg", "jpeg"]).pick_file()?;
            let path = file.to_string_lossy().into_owned();
            let img = picture(&path).map(|i| square(&i, 256));
            Some(Got::Icon(path, img))
        });
    }

    /// What the thread of [`App::pick_icon`] found.
    pub(super) fn icon_picked(&mut self, path: String, img: Option<image::RgbaImage>) {
        match img {
            Some(img) => self.set_icon(path, &img),
            None => {
                let msg = self.tr("هاي الصورة ما تصير أيقونة", "That picture can't be an icon");
                self.toast(msg);
            }
        }
    }

    /// Asks the AI set up in RyM to describe the taste, or with `words`, to correct it.
    fn ask_taste(&mut self, words: Option<String>) {
        if self.taste_busy {
            return;
        }
        let Some(s) = super::aiset::ai_settings() else {
            self.taste_text = self.why_not().into();
            return;
        };
        self.taste_busy = true;
        self.taste_text = self.tr("جاي أسأل…", "Asking…").into();
        let fixing = words.is_some();
        self.ask(async move {
            let answer = match words {
                Some(w) => rymplayer::ai::fix_taste(&s, &w).await,
                None => rymplayer::ai::describe_taste(&s).await,
            };
            Got::Taste(answer.map_err(|e| e.to_string()), fixing)
        });
    }

    pub(super) fn taste_answered(&mut self, answer: Result<String, String>, fixing: bool) {
        self.taste_busy = false;
        // The words typed stay until the AI took them.
        if fixing && answer.is_ok() {
            self.taste_fix.clear();
        }
        self.taste_text = answer.unwrap_or_else(|e| e);
    }

    /// Whether the song in the player is a long talk.
    fn talking(&self) -> bool {
        let listed = self.tracks.get(self.song).and_then(|t| listed_secs(&t.duration));
        self.player_secs().or(listed).is_some_and(rymplayer::talk_place::is_long)
    }

    pub(super) fn speed_now(&self) -> f32 {
        let length = if self.talking() { Some(f32::MAX) } else { None };
        speed_for(self.config.speed, self.config.talk_speed, length)
    }

    /// Gives the player the speed for what's playing.
    pub(super) fn apply_speed(&self) {
        if let Some(a) = &self.audio {
            a.set_speed(self.speed_now());
        }
    }

    /// The speed control: during a long talk it sets the talks' own speed, songs keep theirs.
    pub(super) fn set_speed_now(&mut self, speed: f32) {
        if self.talking() {
            self.config.talk_speed = speed;
        } else {
            self.config.speed = speed;
        }
        self.apply_speed();
    }

    /// The headphones typed, looked up in AutoEq; nothing typed only forgets the name.
    fn find_autoeq(&mut self) {
        let name = self.autoeq_text.trim().to_string();
        if name.is_empty() {
            self.config.autoeq_name.clear();
            self.save_config();
            return;
        }
        let none = self.tr("ماكو سماعة بهذا الاسم بـ AutoEq", "No headphones by that name in AutoEq");
        let msg = self.tr("جاي أدوّر بـ AutoEq…", "Looking in AutoEq…");
        self.toast(msg);
        self.ask(async move {
            Got::AutoEq(
                async {
                    let h = rymplayer::autoeq::search(&name, 1).await?.into_iter().next().ok_or_else(|| anyhow::anyhow!(none))?;
                    let gains = rymplayer::autoeq::bands(&h).await?;
                    anyhow::Ok((h.name, gains))
                }
                .await,
            )
        });
    }

    /// The headphones' correction becomes the custom equalizer.
    pub(super) fn autoeq_found(&mut self, found: anyhow::Result<(String, [f32; 5])>) {
        match found {
            Ok((name, gains)) => {
                self.config.eq_custom = gains;
                self.config.eq_preset = rymplayer::fx::PRESETS.len() - 1;
                self.toast(format!("AutoEq: {name}"));
                self.config.autoeq_name = name;
                self.autoeq_text.clear();
                // Saving also puts the effects on the sound.
                self.save_config();
            }
            Err(e) => self.toast(e.to_string()),
        }
    }

    /// Long talks' speed, the song finder, how many played songs to keep, Gapless and AutoEq.
    fn playback_rows(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, x: f32, mut y: f32, k: f32) -> f32 {
        let talk = format!("{}: {}×", self.tr("سرعة السوالف الطويلة", "Long talks' speed"), self.config.talk_speed);
        let engine = rymplayer::ytmusicapi::Engine::from_index(self.config.music_engine);
        let finder = format!("{}: {}", self.tr("محرك البحث", "Song finder"), rymplayer::i18n::tr(engine.label()));
        match button_row(ui, fonts, x, y, k, &[&talk, &finder]) {
            Some(0) => {
                self.config.talk_speed = next_choice(self.config.talk_speed, &rymplayer::talk_place::SPEEDS);
                self.save_config();
                self.apply_speed();
            }
            Some(1) => {
                self.config.music_engine = (self.config.music_engine + 1) % 3;
                self.save_config();
            }
            _ => {}
        }
        y += 40.0 * k;

        let limit = self.config.cache_limit_gb;
        let size = if limit == 0 { self.tr("بلا حد", "No limit").to_string() } else { format!("{limit} GB") };
        let keep = format!("{}: {size}", self.tr("أقصى حجم للأغاني المحفوظة", "Keep played songs up to"));
        let gapless = format!("{}: {}", self.tr("Gapless (من يكون Crossfade طافي)", "Gapless (with no crossfade)"), if self.config.gapless { self.tr("شغال", "On") } else { self.tr("طافي", "Off") });
        match button_row(ui, fonts, x, y, k, &[&keep, &gapless]) {
            Some(0) => {
                // Only saved here: the cache is trimmed when the next song opens, not on each press.
                self.config.cache_limit_gb = next_choice(limit as f32, &[0.0, 1.0, 2.0, 5.0, 10.0, 20.0, 50.0]) as u32;
                self.save_config();
            }
            Some(1) => {
                self.config.gapless = !self.config.gapless;
                self.save_config();
            }
            _ => {}
        }
        y += 40.0 * k;

        let mut label = self.tr("AutoEq: اسم سماعتك (مثل WH-1000XM4)، يبدّل المعادل المخصص", "AutoEq: your headphones (like WH-1000XM4); replaces the custom EQ").to_string();
        if !self.config.autoeq_name.is_empty() {
            label = format!("{label} · {}", self.config.autoeq_name);
        }
        ui.text(fonts, &label, x, y, 13.0, [1.0, 1.0, 1.0, 0.6], f32::MAX);
        y += 22.0 * k;
        let entered = ui.field(fonts, AUTOEQ_FIELD, [x, y, 240.0 * k, 34.0 * k], &mut self.autoeq_text, "WH-1000XM4");
        if ui.button(fonts, [x + 248.0 * k, y, 80.0 * k, 34.0 * k], self.tr("دوّر", "Find")) || entered {
            self.find_autoeq();
        }
        y + 56.0 * k
    }

    fn pick_folder(&self) {
        let title = self.tr("اختار مجلد أغاني", "Pick a music folder");
        self.on_thread(move || {
            let dir = rfd::FileDialog::new().set_title(title).pick_folder()?;
            Some(Got::Folder(dir.to_string_lossy().into_owned()))
        });
    }

    /// The folder picked joins RyM's list, once.
    pub(super) fn folder_picked(&mut self, dir: String) {
        if !self.config.local_folders.contains(&dir) {
            self.config.local_folders.push(dir);
        }
        self.folders_changed();
        let msg = self.tr("انضاف المجلد", "Folder added");
        self.toast(msg);
    }

    fn folders_changed(&mut self) {
        self.save_config();
        // The list on screen is made from them.
        if self.shelf == Shelf::Downloads {
            self.open_shelf(Shelf::Downloads);
        }
    }

    fn open_page(&mut self, url: &str) {
        if let Err(e) = rymplayer::updates::open_link(url) {
            self.toast(e.to_string());
        }
    }

    /// The rows from `y` down; returns where they end.
    pub(super) fn extras_section(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, x: f32, mut y: f32, max_x: f32, k: f32) -> f32 {
        let head = |ui: &mut ui::Ui, fonts: &mut FontSystem, text: &str, y: f32| ui.text(fonts, text, x, y, 20.0, [1.0, 1.0, 1.0, 0.8], f32::MAX);
        let row = |ui: &mut ui::Ui, fonts: &mut FontSystem, y: f32, labels: &[&str]| button_row(ui, fonts, x, y, k, labels);

        head(ui, fonts, self.tr("الاقتراحات (نقاط RaM)", "Suggestions (RaM points)"), y);
        y += 34.0 * k;
        match row(ui, fonts, y, &[self.tr("احفظ النقاط بملف", "Save points to a file"), self.tr("ضيف نقاط من ملف", "Add points from a file")]) {
            Some(0) => self.save_points(),
            Some(1) => self.add_points(),
            _ => {}
        }
        y += 40.0 * k;
        y = self.points_rows(ui, fonts, x, y, k);
        if row(ui, fonts, y, &[self.tr("اوصف ذوقي", "Describe my taste")]).is_some() {
            self.ask_taste(None);
        }
        y += 40.0 * k;
        let about = if self.taste_text.is_empty() {
            self.tr("شنو تعلّم RaM عنك بكم جملة (سؤال واحد للذكاء الاصطناعي، وتنرسل بس أسماء الفنانين)", "What RaM points learned about you, in a few sentences (one question; artists' names only are sent)").to_string()
        } else {
            self.taste_text.clone()
        };
        y = super::aiset::small_text(ui, fonts, &about, [1.0, 1.0, 1.0, 0.6], x, y, max_x, k);
        y += 8.0 * k;
        let hint = self.tr("صحّحه: مثلاً أقل Metallica وأكثر كاظم", "Correct it: less Metallica, more Kadim");
        let send_w = 90.0 * k;
        let field_w = (max_x - x - send_w - 8.0 * k).max(160.0 * k);
        let entered = ui.field(fonts, TASTE_FIELD, [x, y, field_w, 34.0 * k], &mut self.taste_fix, hint);
        let pressed = ui.button(fonts, [x + field_w + 8.0 * k, y, send_w, 34.0 * k], self.tr("صحّح", "Correct"));
        let words = self.taste_fix.trim().to_string();
        if (entered || pressed) && !words.is_empty() {
            self.ask_taste(Some(words));
        }
        y += 56.0 * k;

        head(ui, fonts, self.tr("التشغيل والبحث", "Playback & search"), y);
        y += 34.0 * k;
        y = self.playback_rows(ui, fonts, x, y, k);
        y = self.more_rows(ui, fonts, x, y, max_x, k);
        y = self.account_rows(ui, fonts, x, y, max_x, k);
        y = self.phone_rows(ui, fonts, x, y, k);
        y = self.float_rows(ui, fonts, x, y, k);
        y = self.saver_rows(ui, fonts, x, y, k);
        y = self.close_rows(ui, fonts, x, y, k);

        head(ui, fonts, self.tr("مصدر الصوت ومجلدات الأغاني", "Audio source & music folders"), y);
        y += 34.0 * k;
        let source = format!("{}: {}", self.tr("المصدر", "Source"), rymplayer::i18n::tr(self.config.source.label()));
        match row(ui, fonts, y, &[&source, self.tr("ضيف مجلد أغاني…", "Add a music folder…")]) {
            Some(0) => {
                self.config.source = self.config.source.next();
                self.save_config();
            }
            Some(1) => self.pick_folder(),
            _ => {}
        }
        y += 40.0 * k;
        // Besides the Music folder. Removing only takes it off RyM's list.
        let mut remove = None;
        for (i, folder) in self.config.local_folders.iter().enumerate() {
            let w = 60.0 * k;
            if ui.button(fonts, [x, y, w, 28.0 * k], self.tr("شيل", "Remove")) {
                remove = Some(i);
            }
            ui.text(fonts, folder, x + w + 10.0 * k, y + 5.0 * k, 13.0, [1.0, 1.0, 1.0, 0.7], (max_x - x - w - 10.0 * k).max(0.0));
            y += 34.0 * k;
        }
        if let Some(i) = remove {
            self.config.local_folders.remove(i);
            self.folders_changed();
        }
        y += 16.0 * k;

        head(ui, fonts, self.tr("أيقونة البرنامج", "App icon"), y);
        y += 34.0 * k;
        let choice = self.config.gui_icon.clone();
        let slot = APP_ICONS.iter().position(|i| i.0 == choice.as_deref().unwrap_or(APP_ICONS[0].0));
        let name = match slot {
            Some(i) => APP_ICONS[i].1.to_string(),
            None => choice.as_deref().and_then(|p| std::path::Path::new(p).file_name()).map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
        };
        match row(ui, fonts, y, &[&name, self.tr("صورة من عندك…", "Your own picture…")]) {
            // The next of RyM's own; from a picture of yours, back to the first.
            Some(0) => {
                let next = APP_ICONS[slot.map_or(0, |i| (i + 1) % APP_ICONS.len())].0;
                self.set_icon(next.to_string(), &icon_image(Some(next)));
            }
            Some(1) => self.pick_icon(),
            _ => {}
        }
        y += 56.0 * k;

        head(ui, fonts, self.tr("المجتمع", "Community"), y);
        y += 34.0 * k;
        match row(ui, fonts, y, &[self.tr("انضم للديسكورد", "Join the Discord"), self.tr("RyM على GitHub", "RyM on GitHub")]) {
            Some(0) => self.open_page(rymplayer::updates::DISCORD),
            Some(1) => self.open_page(rymplayer::updates::GITHUB),
            _ => {}
        }
        y + 56.0 * k
    }
}

#[cfg(test)]
mod tests {
    use super::{icon_image, is_points_file, listed_secs, speed_for, wrap};

    #[test]
    fn a_listed_length_is_read_with_or_without_hours() {
        assert_eq!(listed_secs("3:05"), Some(185.0));
        assert_eq!(listed_secs("1:02:33"), Some(3753.0));
        assert_eq!(listed_secs(""), None);
        assert_eq!(listed_secs("live"), None);
        assert_eq!(listed_secs("185"), None);
    }

    #[test]
    fn long_talks_have_their_own_speed() {
        assert_eq!(speed_for(1.0, 1.5, Some(200.0)), 1.0);
        assert_eq!(speed_for(1.0, 1.5, Some(3600.0)), 1.5);
        assert_eq!(speed_for(1.25, 1.5, None), 1.25);
    }

    #[test]
    fn only_a_points_file_is_merged() {
        assert!(is_points_file("#reset\t2026-12-01"));
        assert!(is_points_file("abc\t3\t1700000000"));
        assert!(!is_points_file("a shopping list\nmilk"));
        assert!(!is_points_file(""));
    }

    #[test]
    fn long_answers_break_between_words() {
        let chars = |s: &str| s.chars().count() as f32;
        assert_eq!(wrap("aa bb cc", 5.0, chars), ["aa bb", "cc"]);
        assert_eq!(wrap("toolongword a\n\nb", 5.0, chars), ["toolongword", "a", "b"]);
    }

    #[test]
    fn a_wrapped_arabic_answer_keeps_its_direction() {
        let chars = |s: &str| s.chars().count() as f32;
        // The second line starts with a Latin name: alone, it would be laid out left to right.
        let lines = wrap("تسمع هواي Metallica وكاظم", 10.0, chars);
        assert!(lines.len() > 1 && lines.iter().all(|l| l.starts_with('\u{200F}')), "{lines:?}");
        assert_eq!(wrap("Metallica وكاظم", 50.0, chars), ["Metallica وكاظم"]);
        let mut fonts = cosmic_text::FontSystem::new();
        let mut buf = cosmic_text::Buffer::new(&mut fonts, cosmic_text::Metrics::new(13.0, 17.0));
        buf.set_size(None, None);
        buf.set_text("\u{200F}Metallica وكاظم", &cosmic_text::Attrs::new(), cosmic_text::Shaping::Advanced, None);
        buf.shape_until_scroll(&mut fonts, false);
        assert!(buf.layout_runs().all(|r| r.rtl), "the mark must set the line's direction");
    }

    #[test]
    fn the_icon_falls_back_to_freak() {
        let freak = icon_image(None);
        assert_eq!(freak.dimensions(), (256, 256));
        assert_eq!(icon_image(Some("freak")), freak);
        assert_eq!(icon_image(Some("Z:/no/such/picture.png")), freak);
        assert_ne!(icon_image(Some("pear")), freak);
    }
}
