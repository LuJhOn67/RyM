//! Closing the window as RyM's settings say: ask, keep playing by the clock, or quit.

use super::*;

#[derive(Debug, PartialEq, Clone, Copy)]
enum Close {
    Ask,
    Tray,
    Quit,
}

fn on_close(action: &str) -> Close {
    match action {
        "tray" => Close::Tray,
        "quit" => Close::Quit,
        _ => Close::Ask,
    }
}

/// The settings' button goes round: ask, background, close.
fn next_action(action: &str) -> &'static str {
    match on_close(action) {
        Close::Ask => "tray",
        Close::Tray => "quit",
        Close::Quit => "ask",
    }
}

#[derive(Default)]
pub(super) struct Tray {
    #[cfg(windows)]
    icon: Option<tray_icon::TrayIcon>,
    #[cfg(target_os = "linux")]
    icon: Option<super::linux::Handle>,
    /// The window is hidden; the music goes on.
    pub(super) hidden: bool,
    /// The close question is up, and whether its answer is kept.
    asking: bool,
    remember: bool,
}

/// The icon by the clock: a click brings the window back; its menu plays, skips or quits.
#[cfg(windows)]
fn build(wake: winit::event_loop::EventLoopProxy<UserEvent>, picture: &image::RgbaImage, ar: bool) -> Result<tray_icon::TrayIcon, String> {
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
    let menu = Menu::new();
    let item = |id: &str, arabic: &str, english: &str| menu.append(&MenuItem::with_id(id, if ar { arabic } else { english }, true, None)).map_err(|e| e.to_string());
    item("show", "افتح المشغل", "Show the player")?;
    item("toggle", "تشغيل / إيقاف", "Play / pause")?;
    item("next", "التالي", "Next")?;
    item("prev", "السابق", "Previous")?;
    menu.append(&PredefinedMenuItem::separator()).map_err(|e| e.to_string())?;
    item("quit", "سد البرنامج", "Quit")?;
    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("RyM Engine")
        .with_menu_on_left_click(false)
        .with_icon(small(picture)?)
        .build()
        .map_err(|e| e.to_string())?;
    let click = wake.clone();
    TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
        if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
            let _ = click.send_event(UserEvent::Tray("show".into()));
        }
    }));
    MenuEvent::set_event_handler(Some(move |e: MenuEvent| {
        let _ = wake.send_event(UserEvent::Tray(e.id.0));
    }));
    Ok(tray)
}

#[cfg(windows)]
fn small(picture: &image::RgbaImage) -> Result<tray_icon::Icon, String> {
    let small = image::imageops::resize(picture, 32, 32, image::imageops::FilterType::Triangle);
    tray_icon::Icon::from_rgba(small.into_raw(), 32, 32).map_err(|e| e.to_string())
}

impl App {
    /// Nobody sees the window: hidden by the clock, or minimized.
    pub(super) fn unseen(&self) -> bool {
        self.tray.hidden || self.gpu.as_ref().is_some_and(|g| g.window.is_minimized() == Some(true))
    }

    /// The X, wherever it is.
    pub(super) fn close_requested(&mut self) {
        // The desktop widget stays on the wallpaper, and the music with it, as in RyM.
        if self.floats.has_desk() {
            return self.hide_to_tray();
        }
        match on_close(&self.config.close_action) {
            Close::Quit => self.quit = true,
            Close::Tray => self.hide_to_tray(),
            Close::Ask => {
                // The question needs the whole window in view.
                if self.mini_mode {
                    self.toggle_mini_mode();
                }
                (self.tray.asking, self.tray.remember) = (true, false);
                if let Some(g) = &self.gpu {
                    g.window.set_minimized(false);
                    g.window.request_redraw();
                }
            }
        }
    }

    /// Hidden by the clock; without an icon there (it failed), minimized so it can be found.
    #[cfg(not(target_os = "linux"))]
    fn hide_to_tray(&mut self) {
        #[cfg(windows)]
        if self.tray.icon.is_none()
            && let Some(wake) = self.wake.clone()
        {
            match build(wake, &extras::icon_image(self.config.gui_icon.as_deref()), self.config.arabic) {
                Ok(icon) => self.tray.icon = Some(icon),
                Err(e) => eprintln!("tray icon: {e}"),
            }
        }
        #[cfg(windows)]
        let there = self.tray.icon.is_some();
        #[cfg(not(windows))]
        let there = false;
        let Some(g) = &self.gpu else { return };
        super::let_animate(&g.window);
        if !there {
            g.window.set_minimized(true);
            return;
        }
        g.window.set_visible(false);
        self.tray.hidden = true;
        self.due = None;
        self.sync_capture();
    }

    /// Wayland lets no window hide itself: Hyprland is asked to; elsewhere it is minimized (and
    /// brought back from the taskbar), the icon still playing and quitting.
    #[cfg(target_os = "linux")]
    fn hide_to_tray(&mut self) {
        if self.tray.icon.is_none()
            && let Some(wake) = self.wake.clone()
        {
            match super::linux::tray(wake, &extras::icon_image(self.config.gui_icon.as_deref()), self.config.arabic) {
                Ok(icon) => self.tray.icon = Some(icon),
                Err(e) => eprintln!("tray icon: {e}"),
            }
        }
        if self.tray.icon.is_some() && super::linux::hyprland_hide() {
            self.tray.hidden = true;
            self.due = None;
        } else if let Some(g) = &self.gpu {
            g.window.set_minimized(true);
        }
    }

    fn show_window(&mut self) {
        self.tray.hidden = false;
        #[cfg(target_os = "linux")]
        super::linux::hyprland_show();
        if let Some(g) = &self.gpu {
            super::let_animate(&g.window);
            g.window.set_visible(true);
            g.window.set_minimized(false);
            g.window.focus_window();
            g.window.request_redraw();
        }
    }

    /// The icon's click or one of its menu's items.
    pub(super) fn tray_pick(&mut self, id: &str) {
        match id {
            "show" => self.show_window(),
            "toggle" => self.toggle(),
            "next" => self.next(),
            "prev" => self.skip(-1),
            "quit" => self.quit = true,
            _ => {}
        }
    }

    /// The icon by the clock follows the one picked in Settings.
    pub(super) fn tray_icon_changed(&self, picture: &image::RgbaImage) {
        #[cfg(windows)]
        if let Some(tray) = &self.tray.icon
            && let Ok(icon) = small(picture)
            && let Err(e) = tray.set_icon(Some(icon))
        {
            eprintln!("tray icon: {e}");
        }
        #[cfg(target_os = "linux")]
        if let Some(tray) = &self.tray.icon {
            super::linux::set_picture(tray, picture);
        }
        #[cfg(not(any(windows, target_os = "linux")))]
        let _ = picture;
    }

    /// "Keep playing in the background, or close?"
    pub(super) fn close_card(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, sw: f32, sh: f32, k: f32) {
        if !self.tray.asking {
            return;
        }
        ui.layer = ui::OVER;
        let text = self.tr("تسد البرنامج لو يبقى يشتغل بالخلفية؟", "Close RyM Engine, or keep it playing in the background?");
        let remember = if self.tray.remember { self.tr("✓ تذكّر اختياري", "✓ Remember") } else { self.tr("تذكّر اختياري", "Remember") };
        let labels = [self.tr("بالخلفية", "Background"), self.tr("سدّه", "Close"), self.tr("إلغاء", "Cancel"), remember];
        let buttons: f32 = labels.iter().map(|l| ui.measure(fonts, l, 14.0)[0] + 32.0 * k).sum();
        let w = (ui.measure(fonts, text, 15.0)[0] + 32.0 * k).max(buttons + 24.0 * k).min(sw - 16.0 * k);
        let r = [(sw - w) / 2.0, ((sh - 92.0 * k) / 2.0).max(0.0), w, 92.0 * k];
        ui.claim(r);
        ui.rect(r, 16.0 * k, [0.08, 0.08, 0.11, 0.96]);
        ui.border(r, 16.0 * k, 1.0 * k, [1.0, 1.0, 1.0, 0.2]);
        ui.text(fonts, text, r[0] + 16.0 * k, r[1] + 14.0 * k, 15.0, [1.0; 4], w - 32.0 * k);
        let picked = super::extras::button_row(ui, fonts, r[0] + 16.0 * k, r[1] + 46.0 * k, k, &labels);
        match picked {
            Some(choice @ (0 | 1)) => {
                self.tray.asking = false;
                if self.tray.remember {
                    self.config.close_action = if choice == 0 { "tray" } else { "quit" }.into();
                    self.save_config();
                }
                if choice == 0 {
                    self.hide_to_tray();
                } else {
                    self.quit = true;
                }
            }
            Some(2) => self.tray.asking = false,
            Some(_) => self.tray.remember = !self.tray.remember,
            None => {}
        }
    }

    pub(super) fn close_label(&self) -> &'static str {
        match on_close(&self.config.close_action) {
            Close::Ask => self.tr("اسألني", "Ask"),
            Close::Tray => self.tr("يبقى بالخلفية", "Keep in background"),
            Close::Quit => self.tr("يسد", "Close"),
        }
    }

    pub(super) fn next_close(&mut self) {
        self.config.close_action = next_action(&self.config.close_action).to_string();
        self.save_config();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_x_does_what_the_setting_says_and_asks_when_unsure() {
        assert_eq!(on_close("tray"), Close::Tray);
        assert_eq!(on_close("quit"), Close::Quit);
        assert_eq!(on_close("ask"), Close::Ask);
        assert_eq!(on_close("something new"), Close::Ask);
    }

    #[test]
    fn the_setting_goes_round_ask_background_close() {
        assert_eq!(next_action("ask"), "tray");
        assert_eq!(next_action("tray"), "quit");
        assert_eq!(next_action("quit"), "ask");
    }
}
