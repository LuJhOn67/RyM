//! The window's own title bar, drawn on the glass so the whole window is see-through: the icon
//! and the name on the left, refresh, minimize, maximize and close on the right. Windows' bar is off, so
//! moving and resizing are asked of it from here.

use super::*;
use winit::window::{CursorIcon, ResizeDirection, Window};

/// The strip at the top, in logical pixels: what isn't a button there moves the window. The
/// liquid glass capsules start right under it.
const BAR_H: f32 = 26.0;
/// One of the four buttons.
const BTN_W: f32 = 44.0;
/// How close to a side of the window resizes it.
const EDGE: f32 = 6.0;
/// The glass window's round corner (`corner` in engine/src/glass.wgsl).
const CORNER: f32 = 22.0;

const MINIMIZE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M5 12h14" fill="none" stroke="#fff" stroke-width="2"/></svg>"##;
const MAXIMIZE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect x="5" y="5" width="14" height="14" rx="1" fill="none" stroke="#fff" stroke-width="2"/></svg>"##;
const RESTORE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M9 9V5h10v10h-4M5 9h10v10H5z" fill="none" stroke="#fff" stroke-width="2"/></svg>"##;
const CLOSE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M6 6l12 12M18 6L6 18" fill="none" stroke="#fff" stroke-width="2"/></svg>"##;

fn tiler() -> bool {
    cfg!(target_os = "linux") && std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some()
}

/// Which side or corner `p` would resize, in a window of `size` pixels.
pub(super) fn resize_edge(p: [f32; 2], size: [f32; 2], k: f32) -> Option<ResizeDirection> {
    let e = EDGE * k;
    let [w, h] = size;
    // A corner is easier to hit than a side: it reaches twice as far along each.
    let (left, right, top, bottom) = (p[0] < e, p[0] >= w - e, p[1] < e, p[1] >= h - e);
    let (near_l, near_r, near_t, near_b) = (p[0] < 2.0 * e, p[0] >= w - 2.0 * e, p[1] < 2.0 * e, p[1] >= h - 2.0 * e);
    // A round corner is seen well inside the square one: its rim has to resize as well.
    let c = CORNER * k;
    let (x, y) = (p[0].min(w - p[0]), p[1].min(h - p[1])); // from the nearest sides
    let arc = x < c && y < c && (c - x).hypot(c - y) > c - e;
    let (west, north) = (p[0] < w / 2.0, p[1] < h / 2.0);
    use ResizeDirection::*;
    if top && near_l || left && near_t || arc && west && north {
        Some(NorthWest)
    } else if top && near_r || right && near_t || arc && !west && north {
        Some(NorthEast)
    } else if bottom && near_l || left && near_b || arc && west {
        Some(SouthWest)
    } else if bottom && near_r || right && near_b || arc {
        Some(SouthEast)
    } else if left {
        Some(West)
    } else if right {
        Some(East)
    } else if top {
        Some(North)
    } else if bottom {
        Some(South)
    } else {
        None
    }
}

impl App {
    /// How much of the top the bar takes: none in full screen, in the mini player, or on Hyprland
    /// (its own keys move and close windows).
    pub(super) fn bar_height(&self, k: f32) -> f32 {
        let full = self.gpu.as_ref().is_some_and(|g| g.window.fullscreen().is_some());
        if full || self.mini_mode || tiler() { 0.0 } else { BAR_H * k }
    }

    fn edge_under_mouse(&self, window: &Window) -> Option<ResizeDirection> {
        if window.is_maximized() || window.fullscreen().is_some() {
            return None;
        }
        let size = window.inner_size();
        resize_edge(self.mouse, [size.width as f32, size.height as f32], window.scale_factor() as f32)
    }

    /// The pointer shows which way an edge would resize.
    pub(super) fn resize_cursor(&mut self, window: &Window) {
        let edge = self.edge_under_mouse(window);
        if edge != self.edge_cursor {
            self.edge_cursor = edge;
            window.set_cursor(edge.map_or(CursorIcon::Default, CursorIcon::from));
        }
    }

    /// A left press on an edge, or on an empty part of the bar (anywhere empty in the mini
    /// player): Windows resizes or moves the window from here. True when it was one of those.
    pub(super) fn window_press(&mut self, window: &Window) -> bool {
        if let Some(edge) = self.edge_under_mouse(window) {
            let _ = window.drag_resize_window(edge);
            return true;
        }
        let in_bar = self.mouse[1] < self.bar_height(super::look::scale(window, &self.config));
        if !(in_bar || self.mini_mode) || self.ui.as_ref().is_some_and(|ui| ui.covers(self.mouse)) {
            return false;
        }
        self.menu = None;
        // Twice on the bar maximizes, as Windows' own bar does.
        if !self.mini_mode && self.bar_pressed.is_some_and(|t| t.elapsed().as_millis() < 400) {
            self.bar_pressed = None;
            super::let_animate(window);
            window.set_maximized(!window.is_maximized());
        } else {
            self.bar_pressed = Some(Instant::now());
            let _ = window.drag_window();
        }
        true
    }

    /// The bar itself: no fill, so the glass behind shows through.
    pub(super) fn window_bar(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, sw: f32, k: f32) {
        let h = self.bar_height(k);
        let Some(window) = self.gpu.as_ref().map(|g| g.window.clone()) else { return };
        if h == 0.0 {
            return;
        }
        ui.layer = ui::OVER;
        let (icon, px) = &self.app_icon;
        if !ui.has_thumb(icon)
            && let Some(g) = &self.gpu
            && let Some(gone) = ui.put_thumb(&g.queue, icon.clone(), px)
        {
            self.thumbs_asked.remove(&gone);
        }
        let side = 16.0 * k;
        ui.thumb([12.0 * k, (h - side) / 2.0, side, side], 4.0 * k, icon);
        let title = self.title_text();
        let th = ui.measure(fonts, &title, 13.0)[1];
        ui.text(fonts, &title, 36.0 * k, (h - th) / 2.0, 13.0, [1.0, 1.0, 1.0, 0.85], (sw - 4.0 * BTN_W * k - 58.0 * k).max(0.0));
        let maximized = window.is_maximized();
        for (i, icon) in [icons::REFRESH, MINIMIZE, if maximized { RESTORE } else { MAXIMIZE }, CLOSE].into_iter().enumerate() {
            // In from the right: the window's corner is round.
            let r = [sw - 10.0 * k - (4 - i) as f32 * BTN_W * k, 0.0, BTN_W * k, h];
            ui.claim(r);
            // The last position stays after the pointer leaves, and close would stay red.
            let hot = self.cursor_in && ui.hovered(r);
            if hot {
                ui.rect([r[0], 3.0 * k, r[2], h - 6.0 * k], 6.0 * k, if i == 3 { [0.86, 0.15, 0.18, 0.95] } else { [1.0, 1.0, 1.0, 0.14] });
            }
            let s = 14.0 * k;
            ui.icon(icon, [r[0] + (r[2] - s) / 2.0, r[1] + (r[3] - s) / 2.0, s, s], [1.0, 1.0, 1.0, if hot { 1.0 } else { 0.82 }]);
            // On the press, like the rest of the app: a resize ends with a release that could land here.
            if hot && ui.pressed {
                if i > 0 {
                    super::let_animate(&window);
                }
                match i {
                    0 => self.refresh(),
                    1 => window.set_minimized(true),
                    2 => window.set_maximized(!maximized),
                    _ => self.close_requested(),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ResizeDirection as D, resize_edge};

    #[test]
    fn sides_and_corners_resize_and_the_inside_does_not() {
        let at = |x, y| resize_edge([x, y], [800.0, 600.0], 1.0);
        assert_eq!(at(400.0, 300.0), None);
        assert_eq!(at(6.0, 300.0), None, "just inside the edge");
        for (p, want) in [
            ((2.0, 300.0), D::West),
            ((798.0, 300.0), D::East),
            ((400.0, 2.0), D::North),
            ((400.0, 598.0), D::South),
            ((2.0, 2.0), D::NorthWest),
            ((798.0, 2.0), D::NorthEast),
            ((2.0, 598.0), D::SouthWest),
            ((798.0, 598.0), D::SouthEast),
            // A corner reaches twice as far along each side.
            ((10.0, 2.0), D::NorthWest),
            ((798.0, 590.0), D::SouthEast),
        ] {
            assert_eq!(at(p.0, p.1), Some(want), "{p:?}");
        }
        // The glass corner is round: its visible edge, well inside the square one, resizes too.
        for (p, want) in [((7.0, 7.0), D::NorthWest), ((793.0, 7.0), D::NorthEast), ((7.0, 593.0), D::SouthWest), ((793.0, 593.0), D::SouthEast)] {
            assert_eq!(at(p.0, p.1), Some(want), "{p:?}");
        }
        assert_eq!(at(800.0 - 32.0, 13.0), None, "the close icon");
        assert_eq!(at(14.0, 14.0), None, "inside the round corner");
        assert_eq!(resize_edge([10.0, 300.0], [800.0, 600.0], 2.0), Some(D::West), "the edge grows with the screen's scale");
    }
}
