//! What Home shows before any song was played: where to begin.
use super::*;

impl App {
    /// Nothing is open and Home has nothing to show.
    pub(super) fn first_run(&self) -> bool {
        self.tracks.is_empty() && self.home.is_some() && self.home_rows().0.is_empty()
    }

    /// The page's buttons, in order: the name and what a press does.
    fn welcome_buttons(&self) -> Vec<(&'static str, settings::Act)> {
        let mut all: Vec<(&'static str, settings::Act)> = vec![(self.tr("دوّر على أغنية", "Search for a song"), |a| a.set_page(Page::Songs))];
        if !rymplayer::secret::has_cookie() {
            all.push((self.tr("سجّل دخول بيوتيوب ميوزك", "Sign in to YouTube Music"), App::start_sign_in));
        }
        all.push((if self.config.arabic { "English" } else { "العربية" }, App::toggle_language));
        all
    }

    /// Button `i` was pressed (by the mouse or by a screen reader).
    pub(super) fn welcome_pick(&mut self, i: usize) {
        if let Some((_, act)) = self.welcome_buttons().get(i) {
            act(self);
        }
    }

    pub(super) fn welcome_page(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, k: f32) {
        let [_, _, w, h] = self.page_rect;
        let mut y = (h * 0.24).max(24.0 * k);
        let lines = [
            (self.tr("هلا بيك بـ RyM", "Welcome to RyM"), 44.0, 1.0, 68.0),
            (self.tr("دوّر على أي أغنية من يوتيوب ميوزك وتشتغل هسه، بدون حساب.", "Find any song on YouTube Music and it plays right away, no account needed."), 17.0, 0.75, 28.0),
            (self.tr("وإذا سجّلت دخول تطلع قوائمك والأغاني الي تعجبك.", "Sign in to bring your playlists and the songs you like."), 17.0, 0.75, 56.0),
        ];
        for (text, size, a, step) in lines {
            let tw = ui.measure(fonts, text, size)[0].min(w - 32.0 * k);
            ui.text(fonts, text, (w - tw) / 2.0, y, size, [1.0, 1.0, 1.0, a], w - 32.0 * k);
            y += step * k;
        }
        let buttons = self.welcome_buttons();
        self.home_cards = buttons.iter().enumerate().map(|(i, b)| (0, i, b.0.to_string())).collect();
        self.home_h = 0.0;
        let bw = (320.0 * k).min(w - 32.0 * k);
        for (i, (label, _)) in buttons.iter().enumerate() {
            if ui.button(fonts, [(w - bw) / 2.0, y, bw, 46.0 * k], label) {
                self.welcome_pick(i);
                if self.page == Page::Songs {
                    ui.focus = Some(SEARCH);
                }
            }
            y += 56.0 * k;
        }
    }
}
