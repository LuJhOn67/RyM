//! RyM's keyboard shortcuts (`Config::shortcuts`) in the engine, and Settings' list of them.
use super::*;
use rymplayer::shortcuts::{self, ACTIONS};
use std::collections::HashMap;
use winit::keyboard::{Key, NamedKey};

/// Keys that already meant something in the engine before RyM's table: karaoke, the queue,
/// desktop glass, shuffle, the style and the lyrics' timing.
const OWN: [&str; 7] = ["k", "q", "g", "s", "tab", "[", "]"];
/// Keys that move along the songs list while it's on screen.
const LIST: [&str; 4] = ["up", "down", "pageup", "pagedown"];
/// RyM's actions the engine has nothing for yet.
const MISSING: [&str; 1] = ["undo"];

/// What a key press does: a binding the user set wins, then the engine's own keys (and the
/// list's, `on_list`), then RyM's defaults.
fn action(custom: &HashMap<String, String>, combo: &str, on_list: bool) -> Option<&'static str> {
    if let Some(a) = ACTIONS.iter().find(|a| custom.get(a.id).is_some_and(|c| c == combo)) {
        return Some(a.id);
    }
    if OWN.contains(&combo) || (on_list && LIST.contains(&combo)) {
        return None;
    }
    shortcuts::action_for(custom, combo)
}

/// A key as RyM's settings write it; `None` for Ctrl, Shift and the like on their own.
fn key_name(key: &Key) -> Option<String> {
    match key {
        Key::Character(c) => Some(c.to_string()),
        Key::Named(NamedKey::Shift | NamedKey::Control | NamedKey::Alt | NamedKey::AltGraph | NamedKey::Super | NamedKey::CapsLock) => None,
        Key::Named(n) => Some(format!("{n:?}").to_lowercase().trim_start_matches("arrow").to_string()),
        _ => None,
    }
}

impl App {
    /// The pressed key as RyM writes it, with its modifiers.
    fn combo(&self, key: &Key) -> Option<String> {
        let m = self.mods;
        key_name(key).map(|k| shortcuts::combo(m.control_key(), m.alt_key(), m.shift_key(), &k))
    }

    /// The key being set in Settings takes this press. True when it did.
    pub(super) fn binding_key(&mut self, key: &Key) -> bool {
        let Some(id) = self.binding else { return false };
        // Left the list: the next key is just a key again.
        if self.page != Page::Settings || !self.show_keys {
            self.binding = None;
            return false;
        }
        if matches!(key, Key::Named(NamedKey::Escape)) {
            self.binding = None;
        } else if let Some(combo) = self.combo(key) {
            shortcuts::rebind(&mut self.config.shortcuts, id, &combo);
            self.binding = None;
            self.save_config();
        }
        true
    }

    /// Does what RyM's table says this key does. `typing`: a text field has the keys, so only
    /// what can't be typed there acts. False: not one of RyM's, the engine handles it.
    pub(super) fn shortcut(&mut self, key: &Key, typing: bool) -> bool {
        let Some(combo) = self.combo(key) else { return false };
        let Some(id) = action(&self.config.shortcuts, &combo, self.page == Page::Songs) else { return false };
        if typing && !(matches!(id, "mini" | "quit" | "search") && !shortcuts::types(&combo)) {
            return false;
        }
        let home = if Page::pages(self.style).contains(&Page::Home) { Page::Home } else { Page::Songs };
        let step = self.config.seek_step.max(1) as f32;
        let vmax = self.vol_max();
        let volume = self.audio.as_ref().map_or(0.0, |a| a.volume());
        let new_volume = match id {
            "vol-up" => Some(volume + 0.05 * vmax),
            "vol-down" => Some(volume - 0.05 * vmax),
            "vol-max" => Some(vmax),
            "mute" => Some(if volume > 0.01 { 0.0 } else { 0.8 }),
            _ => None,
        };
        match id {
            "play" => self.toggle(),
            "zoom-in" => self.set_zoom(super::look::zoom_step(self.config.ui_zoom, 0.05)),
            "zoom-out" => self.set_zoom(super::look::zoom_step(self.config.ui_zoom, -0.05)),
            "zoom-reset" => self.set_zoom(rymplayer::config::Config::default().ui_zoom),
            "next" => self.next(),
            "previous" => self.skip(-1),
            "back" => self.seek_to((self.at - step) / self.length()),
            "forward" => self.seek_to((self.at + step) / self.length()),
            "vol-up" | "vol-down" | "vol-max" | "mute" => {
                if let (Some(a), Some(v)) = (&self.audio, new_volume) {
                    a.set_volume(v.clamp(0.0, vmax));
                }
            }
            "like" => {
                if let Some(t) = self.tracks.get(self.song).cloned() {
                    self.toggle_like(t);
                }
            }
            "repeat" => {
                self.repeat = self.repeat.next();
                let lbl = self.repeat.label(self.config.arabic);
                self.toast(lbl);
            }
            "lyrics" => self.set_page(Page::Playing),
            "stage" => {
                self.set_page(Page::Playing);
                self.toggle_fullscreen();
            }
            "now" if self.pill_mode() => self.now_expanded = !self.now_expanded,
            "now" => self.set_page(Page::Playing),
            // The week's numbers are on the Home page.
            "home" | "stats" => self.set_page(home),
            "library" => self.set_page(Page::Songs),
            "settings" => self.set_page(Page::Settings),
            "mini" => self.toggle_mini_mode(),
            "search" => self.focus_search(),
            "lyrics-sooner" => self.nudge_lyrics(0.25),
            "lyrics-later" => self.nudge_lyrics(-0.25),
            "theme" => self.next_style(),
            "quit" => self.quit = true,
            _ => return false,
        }
        if let Some(g) = &self.gpu {
            g.window.request_redraw();
        }
        true
    }

    /// Settings' list of shortcuts: press one, then the new key. Returns where it ends.
    pub(super) fn key_rows(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, x: f32, mut y: f32, k: f32) -> f32 {
        let toggle = if self.show_keys { self.tr("اخفي الاختصارات", "Hide shortcuts") } else { self.tr("اعرض الاختصارات", "Show shortcuts") };
        let reset = self.tr("الاختصارات الافتراضية", "Default shortcuts");
        match super::extras::button_row(ui, fonts, x, y, k, &[toggle, reset]) {
            Some(0) => {
                self.show_keys = !self.show_keys;
                self.binding = None;
            }
            Some(1) => {
                self.config.shortcuts.clear();
                self.binding = None;
                self.save_config();
            }
            _ => {}
        }
        y += 42.0 * k;
        if !self.show_keys {
            return y + 8.0 * k;
        }
        for a in ACTIONS.iter().filter(|a| !MISSING.contains(&a.id)) {
            ui.text(fonts, rymplayer::i18n::tr(a.name), x, y + 5.0 * k, 14.0, [1.0, 1.0, 1.0, 0.8], 300.0 * k);
            let key = if self.binding == Some(a.id) {
                self.tr("اضغط المفتاح… (Esc يلغي)", "Press a key… (Esc cancels)").to_string()
            } else {
                shortcuts::label(&shortcuts::key_of(&self.config.shortcuts, a.id))
            };
            let w = (ui.measure(fonts, &key, 13.0)[0] + 24.0 * k).max(90.0 * k);
            if ui.button(fonts, [x + 320.0 * k, y, w, 28.0 * k], &key) {
                self.binding = Some(a.id);
            }
            y += 34.0 * k;
        }
        y + 8.0 * k
    }
}

#[cfg(test)]
mod tests {
    use super::action;
    use std::collections::HashMap;

    #[test]
    fn a_users_binding_wins_then_the_engines_own_keys_then_ryms() {
        let mut custom = HashMap::new();
        assert_eq!(action(&custom, "space", false), Some("play"));
        assert_eq!(action(&custom, "shift+n", false), Some("next"), "RyM's other keys for an action work too");
        assert_eq!(action(&custom, "up", false), Some("vol-up"));
        assert_eq!(action(&custom, "up", true), None, "on the songs list the arrows move along it");
        // k, q, g, s, Tab and the brackets already mean something here (k: karaoke).
        for own in ["k", "q", "g", "s", "tab", "[", "]"] {
            assert_eq!(action(&custom, own, false), None, "{own}");
        }
        custom.insert("play".to_string(), "k".to_string());
        assert_eq!(action(&custom, "k", false), Some("play"), "set by the user: it wins");
        assert_eq!(action(&custom, "space", false), None, "moved away from its default");
    }

    #[test]
    fn winit_keys_are_named_as_rym_names_them() {
        use winit::keyboard::{Key, NamedKey};
        let name = |k| super::key_name(&Key::Named(k));
        assert_eq!(name(NamedKey::ArrowLeft).as_deref(), Some("left"));
        assert_eq!(name(NamedKey::Space).as_deref(), Some("space"));
        assert_eq!(name(NamedKey::F4).as_deref(), Some("f4"));
        assert_eq!(name(NamedKey::Shift), None);
    }
}
