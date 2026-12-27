//! The colours: RyM's themes and the accent from the cover, from the same settings the Slint app keeps.

use super::*;
use rymplayer::config::Config;
use rymplayer::themes::{self, Theme};

/// What the chosen theme and the cover do to a frame.
#[derive(Default)]
pub(super) struct Look {
    /// Inks for the drawing layer; `None`: white on dark, as the layout draws it.
    pub colors: Option<ui::Colors>,
    /// Bars' filled parts and the chosen tab; `None`: white.
    pub accent: Option<[f32; 3]>,
    /// The NieR look: chosen rows inverted, hard shadows, a fixed-width font, quick motion.
    pub nier: bool,
    /// How round the theme's corners are (1 as the layout's, 0 sharp); `None`: the layout's.
    pub round: Option<f32>,
    /// The background to paint instead of the cover's glow.
    pub bg: Option<[u8; 3]>,
    /// The glass is shaded for a light background.
    pub light: bool,
    /// The colour the expressive layout's scheme grows from.
    pub seed: Option<[u8; 3]>,
    /// The glass's extras for a painted theme (`glass::Uniforms::deco`), except that [2] is how
    /// fast its pattern falls, in pixels a millisecond.
    pub deco: [f32; 4],
    /// A halo round the big cover, borders in the song's colour, and faded covers.
    pub glow: bool,
    pub cover_border: bool,
    pub muted: bool,
}

pub(super) const NIER: &str = "NieR";

/// The engine's own theme, after NieR:Automata's menus: paper, ink, square.
fn nier(day: bool) -> Theme {
    // Ink on paper by day; by night the paper's colour is the ink, on near black.
    let [bg, raised, ink, dim, bar, border] = if day { ["#d1cdb7", "#dcd8c0", "#454138", "#514d43", "#b8b49e", "#454138"] } else { ["#141310", "#1f1e19", "#d1cdb7", "#a8a491", "#38362e", "#8a8574"] };
    let ink = String::from(ink);
    Theme {
        name: NIER.into(),
        dark: !day,
        bg: bg.into(),
        raised: raised.into(),
        text: ink.clone(),
        dim: dim.into(),
        icon: ink.clone(),
        accent: ink,
        accent2: "#8a8574".into(),
        bar: bar.into(),
        border: border.into(),
        round: 0.0,
        ..Theme::default()
    }
}

/// Library themes the engine does not offer: here they looked unfinished.
const DROPPED: [&str; 2] = ["Tactical Beige", "Manga Ink"];

/// The library's themes the engine offers.
fn presets() -> Vec<Theme> {
    themes::presets().into_iter().filter(|t| !DROPPED.contains(&t.name.as_str())).collect()
}

/// NieR's fixed-width font, if one of its names is installed; looked for once.
pub(super) fn nier_font(fonts: &FontSystem) -> &'static str {
    static FOUND: std::sync::OnceLock<&str> = std::sync::OnceLock::new();
    FOUND.get_or_init(|| {
        let has = |name: &&str| fonts.db().faces().any(|f| f.families.iter().any(|(n, _)| n == *name));
        ["JetBrainsMono Nerd Font", "JetBrains Mono", "Consolas", "DejaVu Sans Mono"].into_iter().find(has).unwrap_or("Segoe UI")
    })
}

/// A theme's sRGB numbers as the window's light, when its surface encodes them again (`srgb`).
pub(super) fn linear(c: [f32; 3], srgb: bool) -> [f32; 3] {
    if !srgb {
        return c;
    }
    c.map(|v| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) })
}

/// The theme `config.palette` names, as the Slint app reads it: a built-in, "Custom", or none.
/// `day` is the light switch: NieR has both a paper and a night look.
pub(super) fn theme(c: &Config, day: bool) -> Option<Theme> {
    match c.palette.as_str() {
        "" => None,
        "Custom" => c.custom_theme.clone(),
        NIER => Some(nier(day)),
        name => themes::preset(name).filter(|t| !DROPPED.contains(&t.name.as_str())),
    }
}

fn rgb(hex: &str) -> [u8; 3] {
    themes::rgba(hex).map_or([128; 3], |(r, g, b, _)| [r, g, b])
}

fn unit(c: [u8; 3]) -> [f32; 3] {
    c.map(|v| v as f32 / 255.0)
}

/// A colour that may be see-through, laid over the background.
fn over(hex: &str, bg: [u8; 3]) -> [f32; 3] {
    let (r, g, b, a) = themes::rgba(hex).unwrap_or((128, 128, 128, 255));
    let (top, under, a) = (unit([r, g, b]), unit(bg), a as f32 / 255.0);
    std::array::from_fn(|i| under[i] + (top[i] - under[i]) * a)
}

/// The cover's colour made readable: bright on a dark background, deep on a light one.
fn from_cover([r, g, b]: [u8; 3], dark: bool) -> [f32; 3] {
    let c = rymplayer::material::scheme(u32::from_be_bytes([0, r, g, b]), dark).primary;
    unit([(c >> 16) as u8, (c >> 8) as u8, c as u8])
}

/// What a painted theme asks of the glass: square ones get solid panes with a line round them.
fn deco(t: &Theme) -> [f32; 4] {
    let bg = rgb(&t.bg);
    let packed = |hex: &str| glass::rgb(over(hex, bg).map(|v| (v * 255.0).round() as u8));
    let has = [(t.round == 0.0, glass::FLAT), (t.name == NIER, glass::HARD_SHADOW), (t.name == NIER, glass::HUD), (t.vignette, glass::VIGNETTE), (t.heartbeat, glass::HEARTBEAT)];
    let line = if t.heartbeat { &t.accent } else { &t.border };
    [packed(&t.raised), packed(line), t.fall(), has.iter().filter(|h| h.0).map(|h| h.1).sum()]
}

/// `cover` is set when the accent follows the song; `day` is the layout's own light mode. A
/// see-through window keeps its glass: only the accent applies, and not a light theme's dark one.
fn look(theme: Option<&Theme>, cover: Option<[u8; 3]>, see_through: bool, day: bool) -> Look {
    let painted = theme.filter(|_| !see_through);
    let light = painted.map_or(day, |t| !t.dark);
    Look {
        colors: painted.map(|t| {
            let bg = rgb(&t.bg);
            ui::Colors { text: over(&t.text, bg), dim: over(&t.dim, bg), raised: over(&t.raised, bg) }
        }),
        // NieR is ink on paper: the cover does not tint it.
        accent: cover.filter(|_| !painted.is_some_and(|t| t.name == NIER)).map(|c| from_cover(c, !light)).or_else(|| theme.filter(|t| t.dark || !see_through).map(|t| unit(rgb(&t.accent)))),
        bg: painted.map(|t| rgb(&t.bg)),
        round: painted.map(|t| t.round),
        nier: painted.is_some_and(|t| t.name == NIER),
        light,
        seed: cover.or_else(|| theme.map(|t| rgb(&t.accent))),
        deco: painted.map_or([0.0; 4], deco),
        glow: painted.is_some_and(|t| t.glow),
        cover_border: painted.is_some_and(|t| t.cover_border),
        muted: painted.is_some_and(|t| t.muted),
    }
}

/// The "Colors" button's next choice: the layout's own, each built-in theme, then "Custom" if there is one.
fn next_palette(current: &str, custom: bool) -> String {
    let mut names: Vec<String> = [String::new()].into_iter().chain(presets().into_iter().map(|t| t.name)).chain([NIER.into()]).collect();
    if custom {
        names.push("Custom".into());
    }
    let at = names.iter().position(|n| n == themes::current_name(current)).unwrap_or(names.len() - 1);
    names.swap_remove((at + 1) % names.len())
}

impl App {
    pub(super) fn look_now(&self) -> Look {
        let cover = (self.config.accent_from_cover && self.song_color).then_some(self.tint);
        let theme = theme(&self.config, self.light_mode);
        let mut look = look(theme.as_ref(), cover, self.see_through(), self.is_light_bg());
        // The expressive layout has its own surfaces: a theme only gives it the seed colour.
        if self.style == EXPRESSIVE {
            look = Look { seed: look.seed, ..Look::default() };
        }
        look
    }

    /// Before a frame: this moment's bars, and the record a little further round.
    pub(super) fn move_look(&mut self, dt: f32) {
        let live = self.playing && !self.config.less_motion;
        // A falling pattern needs frames of its own.
        self.motion.moved = live && self.look.deco[2] > 0.0;
        self.motion.wave = match &self.audio {
            Some(a) if live && self.config.visualizer => wave(&a.loudness(1.02), &mut self.motion.peak),
            _ => None,
        };
        if live && self.config.vinyl {
            // 33 turns a minute, faster with Nightcore and slower with Slowed.
            let turns = 33.3 / 60.0 * self.config.speed;
            self.motion.spin = (self.motion.spin + dt * turns * std::f32::consts::TAU) % std::f32::consts::TAU;
        }
    }

    /// The song's line, `done` of it played: the moving wave when there is one, else a plain bar.
    /// `fill` is the played colour; `None`: the accent.
    pub(super) fn progress(&mut self, ui: &mut ui::Ui, line: [f32; 4], done: f32, track: [f32; 4], fill: Option<[f32; 4]>) {
        let paint = |ui: &mut ui::Ui, r: [f32; 4], radius: f32| match fill {
            Some(c) => ui.rect(r, radius, c),
            None => ui.accent_rect(r, radius, 0.94),
        };
        let [x, y, w, h] = line;
        let Some(bars) = &self.motion.wave else {
            ui.rect(line, h / 2.0, track);
            return paint(ui, [x, y, w * done, h], h / 2.0);
        };
        let step = w / bars.len() as f32;
        for (i, level) in bars.iter().enumerate() {
            let tall = h + level * 3.0 * h;
            let bar = [x + i as f32 * step, y + h - tall, step * 0.6, tall];
            if (i as f32 + 0.5) / bars.len() as f32 <= done {
                paint(ui, bar, step * 0.3);
            } else {
                ui.rect(bar, step * 0.3, track);
            }
        }
        self.motion.moved = true;
    }

    /// A big cover: a turning record when that is on, else the picture with corners `radius`.
    pub(super) fn big_cover(&mut self, ui: &mut ui::Ui, r: [f32; 4], radius: f32) {
        if self.look.glow {
            // Soft rings of the accent, one over the other.
            let corner = if self.config.vinyl { r[2] / 2.0 } else { radius };
            for i in 1..=10 {
                let g = i as f32 * r[2] / 200.0;
                ui.accent_rect([r[0] - g, r[1] - g, r[2] + 2.0 * g, r[3] + 2.0 * g], corner + g, 0.022);
            }
        }
        if !self.config.vinyl {
            return ui.picture(r, radius, [COVER as f32; 2]);
        }
        ui.record(r, self.motion.spin);
        let hole = r[2] * 0.11;
        ui.rect([r[0] + (r[2] - hole) / 2.0, r[1] + (r[3] - hole) / 2.0, hole, hole], hole / 2.0, [0.0, 0.0, 0.0, 0.6]);
        self.motion.moved |= !self.config.less_motion;
    }

    /// "Smaller" and "bigger": kept for the next start, like the Slint app's.
    pub(super) fn set_zoom(&mut self, z: f32) {
        self.config.ui_zoom = z;
        self.save_config();
        // The panel's line is drawn once into a picture: draw it again at the new size.
        self.line = None;
        if let Some(g) = &self.gpu {
            if self.mini_mode {
                let z = zoom(&self.config);
                let _ = g.window.request_inner_size(winit::dpi::LogicalSize::new(420.0 * z, 136.0 * z));
            }
            g.window.request_redraw();
        }
    }

    fn size_rows(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, x: f32, y: f32, k: f32) -> f32 {
        let size = format!("{}: {}%", self.tr("حجم التطبيق", "App size"), (self.config.ui_zoom * 100.0).round());
        let buttons = format!("{}: {}", self.tr("حجم الأزرار", "Button size"), match (self.config.button_size * 10.0).round() as i32 {
            14 => self.tr("الأكبر", "Biggest"),
            12 => self.tr("أكبر", "Bigger"),
            _ => self.tr("عادي", "Normal"),
        });
        match super::extras::button_row(ui, fonts, x, y, k, &[&size, "−", "+", &buttons]) {
            Some(1) => self.set_zoom(zoom_step(self.config.ui_zoom, -0.05)),
            Some(2) => self.set_zoom(zoom_step(self.config.ui_zoom, 0.05)),
            Some(3) => {
                self.config.button_size = match (self.config.button_size * 10.0).round() as i32 {
                    10 => 1.2,
                    12 => 1.4,
                    _ => 1.0,
                };
                self.save_config();
            }
            _ => {}
        }
        y + 40.0 * k
    }

    /// The chosen colours' name.
    pub(super) fn palette_name(&self) -> &str {
        match themes::current_name(&self.config.palette) {
            "" => self.tr("مال التصميم", "The layout's own"),
            name => name,
        }
    }

    pub(super) fn next_colours(&mut self) {
        self.config.palette = next_palette(&self.config.palette, self.config.custom_theme.is_some());
        self.save_config();
    }

    pub(super) fn look_rows(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, x: f32, y: f32, k: f32) -> f32 {
        match super::extras::button_row(ui, fonts, x, y, k, &[self.tr("تصدير الألوان", "Export colors"), self.tr("استيراد ألوان", "Import colors")]) {
            Some(0) => self.export_colors(),
            Some(1) => self.import_colors(),
            _ => {}
        }
        self.size_rows(ui, fonts, x, y + 40.0 * k, k)
    }

    fn export_colors(&self) {
        let title = self.tr("تصدير الألوان", "Export colors");
        let saved = self.tr("انحفظت بـ", "Saved to");
        let theme = theme(&self.config, self.light_mode).unwrap_or_else(|| Theme { name: "RyM".into(), ..Theme::default() });
        self.on_thread(move || {
            let name = format!("RyM theme - {}.json", theme.name.replace(['/', '\\', ':'], "-"));
            let file = rfd::FileDialog::new().set_title(title).set_file_name(name).add_filter("JSON", &["json"]).save_file()?;
            Some(Got::Said(match std::fs::write(&file, theme.to_json()) {
                Ok(()) => format!("{saved} {}", file.display()),
                Err(e) => e.to_string(),
            }))
        });
    }

    fn import_colors(&self) {
        let title = self.tr("استيراد ألوان", "Import colors");
        self.on_thread(move || {
            let file = rfd::FileDialog::new().set_title(title).add_filter("JSON", &["json"]).pick_file()?;
            Some(Got::Colors(std::fs::read_to_string(&file).map_err(|e| e.to_string()).and_then(|t| Theme::from_json(&t))))
        });
    }

    /// What [`App::import_colors`] read: a good file becomes "Custom" and is shown, a bad one changes nothing.
    pub(super) fn colors_read(&mut self, theme: Result<Theme, String>) {
        match theme {
            Ok(t) => {
                self.config.custom_theme = Some(t);
                self.config.palette = "Custom".into();
                self.save_config();
            }
            Err(e) => self.toast(format!("{}: {e}", self.tr("استيراد ألوان", "Import colors"))),
        }
    }
}

/// `Config::default().ui_zoom`: what RyM calls normal is this layout as drawn.
const NORMAL_ZOOM: f32 = 0.85;

/// RyM's "App size" (`ui_zoom`) as this layout's scale.
pub(super) fn zoom(c: &Config) -> f32 {
    c.ui_zoom.clamp(0.5, 1.5) / NORMAL_ZOOM
}

/// Physical pixels per layout pixel: the screen's scale and the app size. The window's own size
/// and its resize edges stay in the screen's scale alone.
pub(super) fn scale(window: &Window, c: &Config) -> f32 {
    window.scale_factor() as f32 * zoom(c)
}

/// One press of "smaller" or "bigger", in RyM's steps of 5%.
pub(super) fn zoom_step(z: f32, step: f32) -> f32 {
    (((z + step) * 20.0).round() / 20.0).clamp(0.5, 1.5)
}

/// RyM's "Button size", as the Slint app applies it: under the normal app size the buttons keep theirs.
pub(super) fn button(c: &Config) -> f32 {
    c.button_size.clamp(1.0, 1.4) * (NORMAL_ZOOM / c.ui_zoom.clamp(0.5, 1.5)).max(1.0)
}

/// Where the two button groups of the player capsule go: the factor that fits `bar`, then the
/// middle of the first button on the left and of the last on the right.
pub(super) fn dock([x, _, w, _]: [f32; 4], want: f32, k: f32) -> (f32, f32, f32) {
    // The two groups, apart, are 36 px and then 276 px for each step of the factor.
    let b = want.min((w / k - 36.0) / 276.0).max(1.0);
    let edge = 40.0 * k + 22.0 * k * (b - 1.0);
    (b, x + edge, x + w - edge)
}

/// RyM's moving wave: the last second's loudness (a value per 10 ms) as 51 bars, against the
/// loudest lately. `None` until a second has played.
fn wave(loud: &[f32], peak: &mut f32) -> Option<Vec<f32>> {
    if loud.len() < 102 {
        return None;
    }
    let bars: Vec<f32> = loud.chunks(2).take(51).map(|c| (c[0] + c.get(1).copied().unwrap_or(c[0])) / 2.0).collect();
    let top = bars.iter().copied().fold(0.0f32, f32::max);
    *peak = (*peak * 0.97).max(top).max(0.02);
    Some(bars.iter().map(|b| (b / *peak).sqrt().clamp(0.08, 1.0)).collect())
}

/// How soon to draw again for the wave and the record: `moved` is that the last frame showed one.
pub(super) fn frame_every(moved: bool, playing: bool, hidden: bool) -> Option<std::time::Duration> {
    (moved && playing && !hidden).then_some(std::time::Duration::from_millis(33))
}

/// The wave and the record, between frames.
#[derive(Default)]
pub(super) struct Motion {
    wave: Option<Vec<f32>>,
    peak: f32,
    /// How far the record has turned, in radians.
    spin: f32,
    /// The last frame showed one of the two moving: keep drawing.
    pub moved: bool,
}

#[cfg(test)]
mod tests {
    /// A theme brings its corners with its colours; a see-through window keeps the layout's own.
    #[test]
    fn a_painted_theme_brings_its_corners() {
        let beige = rymplayer::themes::preset("Tactical Beige").unwrap();
        let round = |theme, see_through| super::look(theme, None, see_through, false).round;
        assert_eq!(round(Some(&beige), false), Some(0.0));
        assert_eq!(round(Some(&beige), true), None);
        assert_eq!(round(None, false), None);
    }

    use super::*;
    use rymplayer::themes;

    /// The window blends in light: a theme's sRGB numbers are turned into it, or ink comes out grey.
    #[test]
    fn theme_inks_are_turned_into_light_for_an_srgb_window() {
        let ink = linear([0.0, 69.0 / 255.0, 1.0], true);
        assert_eq!((ink[0], ink[2]), (0.0, 1.0));
        assert!((ink[1] - 0.0595).abs() < 0.001, "{}", ink[1]);
        assert_eq!(linear([0.5; 3], false), [0.5; 3]);
    }

    #[test]
    fn nier_is_a_square_paper_theme_in_the_colours_list() {
        let c = Config { palette: "NieR".into(), ..Config::default() };
        let t = theme(&c, true).expect("the engine's own theme");
        let l = look(Some(&t), Some([200, 40, 60]), false, false);
        assert_eq!((l.bg, l.round, l.nier), (Some([0xd1, 0xcd, 0xb7]), Some(0.0), true));
        assert_eq!(l.accent, look(Some(&t), None, false, false).accent, "ink, not the cover's colour");
        let all = presets();
        assert_eq!(next_palette(&all[all.len() - 1].name, false), "NieR");
        assert_eq!(next_palette("NieR", false), "");
    }

    #[test]
    fn niers_quiet_ink_can_be_read_by_day_and_by_night() {
        let light = |hex: &str| {
            let c = linear(unit(rgb(hex)), true);
            0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
        };
        let contrast = |a: &str, b: &str| (light(a).max(light(b)) + 0.05) / (light(a).min(light(b)) + 0.05);
        for day in [true, false] {
            let t = nier(day);
            assert!(contrast(&t.dim, &t.bg) > 4.5, "day {day}: {}", contrast(&t.dim, &t.bg));
            assert!(contrast(&t.dim, &t.bar) > 3.5, "day {day}: {}", contrast(&t.dim, &t.bar));
        }
    }

    #[test]
    fn the_light_switch_turns_nier_from_black_to_paper() {
        let c = Config { palette: "NieR".into(), ..Config::default() };
        let of = |day| look(theme(&c, day).as_ref(), None, false, day);
        assert!(of(true).light && !of(false).light);
        assert_eq!(of(true).bg, Some([0xd1, 0xcd, 0xb7]));
        assert!(of(false).bg.unwrap().iter().all(|&v| v < 40), "black: {:?}", of(false).bg);
        assert!(of(false).nier, "the same theme, the other way round");
    }

    #[test]
    fn the_engine_offers_neither_beige_nor_manga_ink() {
        let mut at = String::new();
        for _ in 0..20 {
            at = next_palette(&at, true);
            assert!(at != "Tactical Beige" && at != "Manga Ink", "{at}");
        }
        for gone in ["Tactical Beige", "Manga Ink"] {
            assert!(theme(&Config { palette: gone.into(), ..Config::default() }, true).is_none(), "{gone}");
        }
    }

    #[test]
    fn a_painted_theme_says_how_it_shows_covers() {
        let of = |name: &str, see_through| {
            let l = look(theme(&Config { palette: name.into(), ..Config::default() }, true).as_ref(), None, see_through, false);
            (l.glow, l.cover_border, l.muted)
        };
        assert_eq!(of("OLED Black", false), (true, true, false));
        assert_eq!(of("Stellar Neon", false), (true, false, false));
        assert_eq!(of("Ashen Remorse", false), (false, false, true));
        assert_eq!(of("OLED Black", true), (false, false, false));
    }

    #[test]
    fn a_painted_theme_says_what_its_glass_does() {
        let of = |name: &str, see_through| look(theme(&Config { palette: name.into(), ..Config::default() }, true).as_ref(), None, see_through, false).deco;
        assert_eq!(of("NieR", false)[3], glass::FLAT + glass::HARD_SHADOW + glass::HUD);
        assert_eq!(of("Ashen Remorse", false)[3], glass::VIGNETTE + glass::HEARTBEAT);
        assert_eq!(of("Stellar Neon", false)[3], 0.0);
        assert!(of("Lo-Fi Rain", false)[2] > 0.0, "the rain falls");
        assert_eq!(of("Ashen Remorse", true), [0.0; 4], "through glass nothing is painted");
    }

    #[test]
    fn a_theme_paints_only_a_solid_window_and_the_cover_beats_its_accent() {
        let paper = nier(true);
        let solid = look(Some(&paper), None, false, false);
        assert_eq!(solid.bg, Some([0xd1, 0xcd, 0xb7]));
        assert!(solid.light && solid.colors.is_some());
        // Through glass nothing is painted, and a light theme's dark accent would vanish on it.
        let glass = look(Some(&paper), None, true, false);
        assert_eq!((glass.bg, glass.colors, glass.accent, glass.light), (None, None, None, false));
        let neon = themes::preset("Stellar Neon").unwrap();
        assert_eq!(look(Some(&neon), None, true, false).accent, Some([0.0, 225.0 / 255.0, 1.0]));
        let covered = look(Some(&neon), Some([200, 40, 60]), false, false).accent.unwrap();
        assert!(covered[0] > covered[2], "the cover's red, not the theme's cyan: {covered:?}");
        // No theme: as before, with the song's day or night.
        let none = look(None, None, false, true);
        assert_eq!((none.bg, none.colors, none.accent, none.light), (None, None, None, true));
    }

    #[test]
    fn colors_step_through_the_layouts_own_the_presets_and_custom() {
        let all = presets();
        assert_eq!(next_palette("", false), all[0].name);
        assert_eq!(next_palette("NieR", false), "");
        assert_eq!(next_palette("NieR", true), "Custom");
        assert_eq!(next_palette("Custom", true), "");
        assert_eq!(next_palette("gone", false), "");
    }

    #[test]
    fn app_size_and_button_size_follow_ryms_rules() {
        let mut c = Config::default();
        assert_eq!(c.ui_zoom, NORMAL_ZOOM, "RyM's normal size is this layout as drawn");
        assert_eq!((zoom(&c), button(&c)), (1.0, 1.0));
        c.ui_zoom = 9.0;
        assert_eq!(zoom(&c), 1.5 / NORMAL_ZOOM);
        assert_eq!((zoom_step(0.85, 0.05), zoom_step(1.5, 0.05), zoom_step(0.5, -0.05)), (0.9, 1.5, 0.5));
        // Below normal size the buttons don't shrink with the rest.
        (c.ui_zoom, c.button_size) = (0.5, 1.4);
        assert!((zoom(&c) * button(&c) - 1.4).abs() < 1e-6);
    }

    #[test]
    fn the_two_button_groups_never_meet_in_the_capsule() {
        for width in [324.0, 360.0, 414.0, 500.0, 800.0] {
            for want in [1.0, 1.2, 1.4, 2.4] {
                let (b, left, right) = dock([100.0, 0.0, width, 62.0], want, 1.0);
                assert!(left - 22.0 * b >= 100.0 && right + 22.0 * b <= 100.0 + width, "{width} {want}: inside");
                assert!(left + (96.0 + 22.0) * b <= right - (92.0 + 22.0) * b, "{width} {want}: apart");
            }
        }
        assert_eq!(dock([0.0, 0.0, 800.0, 70.0], 1.4, 1.0).0, 1.4);
        assert_eq!(dock([0.0, 0.0, 800.0, 70.0], 1.0, 1.0), (1.0, 40.0, 760.0));
    }

    #[test]
    fn the_wave_is_rym_s_bars_and_only_a_visible_moving_one_wakes_the_window() {
        let mut peak = 0.0;
        assert_eq!(wave(&[0.5; 101], &mut peak), None, "not a second of sound yet");
        let bars = wave(&[0.5; 102], &mut peak).unwrap();
        assert_eq!((bars.len(), bars[0], peak), (51, 1.0, 0.5));
        // Quieter now: measured against the loudest lately, which fades slowly.
        let soft = wave(&[0.125; 102], &mut peak).unwrap();
        assert!((soft[0] - (0.125f32 / 0.485).sqrt()).abs() < 1e-3, "{}", soft[0]);
        assert_eq!(wave(&[0.0; 102], &mut peak).unwrap()[0], 0.08);
        // Wake-ups: only for something that moved in the last frame, while playing, on a window in sight.
        assert!(frame_every(true, true, false).is_some());
        assert_eq!((frame_every(false, true, false), frame_every(true, false, false), frame_every(true, true, true)), (None, None, None));
    }
}
