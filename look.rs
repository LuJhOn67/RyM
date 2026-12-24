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
    /// The background to paint instead of the cover's glow.
    pub bg: Option<[u8; 3]>,
    /// The glass is shaded for a light background.
    pub light: bool,
    /// The colour the expressive layout's scheme grows from.
    pub seed: Option<[u8; 3]>,
}

/// The theme `config.palette` names, as the Slint app reads it: a built-in, "Custom", or none.
fn theme(c: &Config) -> Option<Theme> {
    match c.palette.as_str() {
        "" => None,
        "Custom" => c.custom_theme.clone(),
        name => themes::preset(name),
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
        accent: cover.map(|c| from_cover(c, !light)).or_else(|| theme.filter(|t| t.dark || !see_through).map(|t| unit(rgb(&t.accent)))),
        bg: painted.map(|t| rgb(&t.bg)),
        light,
        seed: cover.or_else(|| theme.map(|t| rgb(&t.accent))),
    }
}

/// The "Colors" button's next choice: the layout's own, each built-in theme, then "Custom" if there is one.
fn next_palette(current: &str, custom: bool) -> String {
    let mut names: Vec<String> = [String::new()].into_iter().chain(themes::presets().into_iter().map(|t| t.name)).collect();
    if custom {
        names.push("Custom".into());
    }
    let at = names.iter().position(|n| n == themes::current_name(current)).unwrap_or(names.len() - 1);
    names.swap_remove((at + 1) % names.len())
}

impl App {
    pub(super) fn look_now(&self) -> Look {
        let cover = (self.config.accent_from_cover && self.song_color).then_some(self.tint);
        let theme = theme(&self.config);
        let mut look = look(theme.as_ref(), cover, self.desktop_glass, self.is_light_bg());
        // The expressive layout has its own surfaces: a theme only gives it the seed colour.
        if self.style == EXPRESSIVE {
            look = Look { seed: look.seed, ..Look::default() };
        }
        look
    }

    pub(super) fn look_rows(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, x: f32, y: f32, k: f32) -> f32 {
        let ar = self.config.arabic;
        let name = match themes::current_name(&self.config.palette) {
            "" => self.tr("مال التصميم", "The layout's own"),
            name => name,
        };
        let colours = format!("{}: {name}", self.tr("الألوان", "Colors"));
        let cover = format!("{}: {}", self.tr("لون من غلاف الأغنية", "Accent from the cover"), match (ar, self.config.accent_from_cover) {
            (true, true) => "شغال",
            (true, false) => "طافي",
            (false, true) => "On",
            (false, false) => "Off",
        });
        let export = self.tr("تصدير الألوان", "Export colors");
        let import = self.tr("استيراد ألوان", "Import colors");
        match super::extras::button_row(ui, fonts, x, y, k, &[&colours, &cover]) {
            Some(0) => {
                self.config.palette = next_palette(&self.config.palette, self.config.custom_theme.is_some());
                self.save_config();
                if self.desktop_glass && !self.config.palette.is_empty() {
                    self.toast(self.tr("الشفافية شغالة: يتغير لون الأشرطة بس، والباقي من تطفيها", "See-through is on: only the accent changes until it is off"));
                }
            }
            Some(1) => {
                self.config.accent_from_cover = !self.config.accent_from_cover;
                self.save_config();
            }
            _ => {}
        }
        match super::extras::button_row(ui, fonts, x, y + 40.0 * k, k, &[export, import]) {
            Some(0) => self.export_colors(),
            Some(1) => self.import_colors(),
            _ => {}
        }
        y + 80.0 * k
    }

    fn export_colors(&self) {
        let title = self.tr("تصدير الألوان", "Export colors");
        let saved = self.tr("انحفظت بـ", "Saved to");
        let theme = theme(&self.config).unwrap_or_else(|| Theme { name: "RyM".into(), ..Theme::default() });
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

#[cfg(test)]
mod tests {
    use super::*;
    use rymplayer::themes;

    #[test]
    fn a_theme_paints_only_a_solid_window_and_the_cover_beats_its_accent() {
        let beige = themes::preset("Tactical Beige").unwrap();
        let solid = look(Some(&beige), None, false, false);
        assert_eq!(solid.bg, Some([0xda, 0xd4, 0xbb]));
        assert!(solid.light && solid.colors.is_some());
        // Through glass nothing is painted, and a light theme's dark accent would vanish on it.
        let glass = look(Some(&beige), None, true, false);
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
        let all = themes::presets();
        assert_eq!(next_palette("", false), all[0].name);
        assert_eq!(next_palette(&all[all.len() - 1].name, false), "");
        assert_eq!(next_palette(&all[all.len() - 1].name, true), "Custom");
        assert_eq!(next_palette("Custom", true), "");
        assert_eq!(next_palette("gone", false), "");
    }
}
