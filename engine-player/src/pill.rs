//! The liquid glass layout: two floating capsules over a full-bleed canvas. The pages are on the
//! top one, the player is on the bottom one, and the page sits between them. The glass itself is
//! drawn by the shader (`self.pills` says where); this file lays out what is on it.

use super::*;

fn suggestion_key(track: &Track) -> String {
    match &track.link {
        Some(link) => format!("link:{link:?}"),
        None => format!("song:{}", track.video_id),
    }
}

/// The inline microphone (karaoke) icon: RyM's icon set has none.
const MIC: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="9" y="3" width="6" height="11" rx="3"/><path d="M5 11a7 7 0 0 0 14 0M12 18v3"/></svg>"##;

/// The icon and the name of a page's tab on the top capsule.
pub(super) fn tab(page: Page, ar: bool) -> (&'static str, &'static str) {
    match (page, ar) {
        (Page::Playing, true) => (icons::LYRICS, "الكلمات"),
        (Page::Playing, false) => (icons::LYRICS, "Lyrics"),
        (Page::Songs, true) => (icons::LIBRARY, "المكتبة"),
        (Page::Songs, false) => (icons::LIBRARY, "Browse"),
        (Page::Queue, true) => (icons::QUEUE, "الانتظار"),
        (Page::Queue, false) => (icons::QUEUE, "Queue"),
        (Page::Settings, true) => (icons::SETTINGS, "الإعدادات"),
        (Page::Settings, false) => (icons::SETTINGS, "Settings"),
        (Page::Home, true) => (icons::NOW, "مقترحات"),
        (Page::Home, false) => (icons::NOW, "Listen Now"),
    }
}

/// RyM's "Lyrics size" (pixels, 25 as it comes) as a factor on the engine's sizes.
pub(super) fn lyric_factor(px: u8) -> f32 {
    px.clamp(14, 48) as f32 / 25.0
}

/// The size the sung line is drawn at: 68 points times `f`, smaller when it is too wide for `max_w`.
pub(super) fn fit_size(width_at_68: f32, max_w: f32, f: f32) -> f32 {
    (68.0 * f).min(68.0 * max_w / width_at_68.max(1.0)).max(34.0 * f.min(1.0))
}

/// Right-to-left text (Arabic, Hebrew): its first letter says.
fn rtl(s: &str) -> bool {
    s.chars().find(|c| c.is_alphabetic()).is_some_and(|c| matches!(c, '\u{0590}'..='\u{08FF}' | '\u{FB1D}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFF}'))
}

/// `text` cut into rows no wider than `max_w`, between words; a run with no spaces to cut at
/// (Japanese, Chinese) is cut between letters.
fn wrap(text: &str, max_w: f32, space: f32, mut width: impl FnMut(&str) -> f32) -> Vec<String> {
    let mut rows = Vec::<String>::new();
    let mut used = 0.0;
    for word in text.split_whitespace() {
        let w = width(word);
        if let Some(row) = rows.last_mut() && used + space + w <= max_w {
            row.push(' ');
            row.push_str(word);
            used += space + w;
        } else if w <= max_w {
            rows.push(word.to_string());
            used = w;
        } else {
            rows.push(String::new());
            used = 0.0;
            for c in word.chars() {
                let w = width(c.encode_utf8(&mut [0; 4]));
                if used + w > max_w && used > 0.0 {
                    rows.push(String::new());
                    used = 0.0;
                }
                if let Some(row) = rows.last_mut() {
                    row.push(c);
                }
                used += w;
            }
        }
    }
    rows
}

/// Where each line of the lyrics sits, for one text size and width.
pub(super) struct LyricBlocks {
    rows: Vec<Vec<String>>,
    tops: Vec<f32>,
    heights: Vec<f32>,
    row_h: f32,
    pub(super) total: f32,
}

impl LyricBlocks {
    /// The top of line `pos`, between two lines while it glides (below 0: above the first one).
    pub(super) fn top(&self, pos: f32) -> f32 {
        let (Some(last), true) = (self.tops.len().checked_sub(1), pos >= 0.0) else { return pos * self.row_h };
        let i = (pos as usize).min(last);
        let next = self.tops[(i + 1).min(last)];
        self.tops[i] + (next - self.tops[i]) * (pos - i as f32).min(1.0)
    }
}

/// Shared geometry for the expanded Now-Playing view so the gliding glass capsule in `pill_shell`
/// locks pixel-perfectly between the seek bar and quick action pills at every window size.
struct ExpandedLayout {
    cover_x: f32,
    cover_w: f32,
    sug_x: f32,
    sug_w: f32,
    side: f32,
    pic_y: f32, // relative to room top `y0`
    bar: [f32; 4], // absolute window coords of the morphed glass capsule
}

fn expanded_layout(sw: f32, y0: f32, exp_h: f32, k: f32, ar: bool) -> ExpandedLayout {
    let pad = 40.0 * k;
    let gap = 36.0 * k;
    let max_w = (sw - 2.0 * pad).min(1120.0 * k).max(320.0 * k);
    let x0 = (sw - max_w) / 2.0;
    let left_w = (max_w - gap) * 0.48;
    let right_w = (max_w - gap) * 0.52;
    let (cover_x, cover_w, sug_x, sug_w) = if ar {
        (x0 + right_w + gap, left_w, x0, right_w)
    } else {
        (x0, left_w, x0 + left_w + gap, right_w)
    };
    let stack_extra = 232.0 * k;
    let side = ((exp_h - stack_extra) * 0.92).min(cover_w - 24.0 * k).clamp(130.0 * k, 320.0 * k);
    let stack_h = side + stack_extra;
    let pic_y = ((exp_h - stack_h) / 2.0).max(8.0 * k);
    let bar_w = cover_w.min(400.0 * k).max(324.0 * k).min(sw - 24.0 * k);
    let bar_h = 62.0 * k;
    let bar = [cover_x + (cover_w - bar_w) / 2.0, y0 + pic_y + side + 122.0 * k, bar_w, bar_h];
    ExpandedLayout { cover_x, cover_w, sug_x, sug_w, side, pic_y, bar }
}

fn lerp4(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t, a[3] + (b[3] - a[3]) * t]
}

impl App {
    /// The liquid glass style, laid out as two capsules.
    pub(super) fn pill_mode(&self) -> bool {
        self.style == 0 && !self.mini_mode
    }

    /// Both capsules, with what is on them. Returns the room left for the page.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn pill_shell(
        &mut self,
        ui: &mut ui::Ui,
        fonts: &mut FontSystem,
        sw: f32,
        sh: f32,
        k: f32,
        dt: f32,
        go: &mut Option<Page>,
        act: &mut Option<u8>,
    ) -> [f32; 4] {
        let ar = self.config.arabic;
        ui.layer = ui::OVER;

        // The top capsule: unified single glass pill with Search (🔍) first, then the 4 page tabs.
        let (tw, th) = ((644.0 * k).min(sw - 24.0 * k), 54.0 * k);
        let top = [(sw - tw) / 2.0, 26.0 * k, tw, th];
        ui.claim(top);
        let search_w = 46.0 * k;
        let search_btn = [top[0] + 6.0 * k, top[1] + 6.0 * k, search_w, th - 12.0 * k];
        let s_hot = ui.hovered(search_btn);
        if s_hot {
            ui.rect(search_btn, search_btn[3] / 2.0, [1.0, 1.0, 1.0, if ui.down { 0.24 } else { 0.14 }]);
        }
        let sic = 20.0 * k;
        ui.icon(icons::SEARCH_ICON, [search_btn[0] + (search_btn[2] - sic) / 2.0, search_btn[1] + (search_btn[3] - sic) / 2.0, sic, sic], [1.0, 1.0, 1.0, if s_hot { 1.0 } else { 0.72 }]);
        if s_hot && ui.pressed {
            self.search_open = !self.search_open;
            if self.search_open {
                ui.focus = Some(SEARCH_POP);
                ui.anchor = 0;
                ui.caret = self.query.len();
                self.request_search_suggestions(self.query.clone());
            } else if ui.focus == Some(SEARCH_POP) {
                ui.focus = None;
            }
        }
        let pages = Page::pages(self.style);
        let tabs_x = top[0] + 6.0 * k + search_w + 2.0 * k;
        let item = (tw - 14.0 * k - search_w) / pages.len() as f32;
        // The queue and expanded Now-Playing are not tabs: hide the sliding inner capsule while shown.
        let shown = (!self.now_expanded).then(|| pages.iter().position(|p| *p == self.page)).flatten();
        if let Some(i) = shown {
            self.tab_x.step_smooth(i as f32, dt);
        }
        let inner = [tabs_x + self.tab_x.x * item, top[1] + 6.0 * k, if shown.is_some() { item } else { 0.0 }, th - 12.0 * k];
        for (i, &page) in pages.iter().enumerate() {
            let r = [tabs_x + i as f32 * item, inner[1], item, inner[3]];
            let on = !self.now_expanded && self.page == page;
            let (icon, label) = tab(page, ar);
            let ink = [1.0, 1.0, 1.0, if on { 1.0 } else { 0.62 }];
            let [lw, lh] = ui.measure(fonts, label, 14.0);
            let ic = 20.0 * k;
            let x0 = r[0] + (r[2] - (ic + 8.0 * k + lw)).max(0.0) / 2.0;
            // The sliding tab is glass; a theme that inverts it marks it here too.
            if on && ui.invert.is_some() {
                ui.chosen(inner, inner[3] / 2.0, ink);
            }
            ui.icon(icon, [x0, r[1] + (r[3] - ic) / 2.0, ic, ic], ink);
            ui.text(fonts, label, x0 + ic + 8.0 * k, r[1] + (r[3] - lh) / 2.0, 14.0, ink, item - ic - 14.0 * k);
            if ui.hovered(r) && ui.pressed {
                self.now_expanded = false;
                self.search_open = false;
                if self.page != page {
                    *go = Some(page);
                }
            }
        }

        // The bottom capsule glides smoothly up under the song's cover & title when expanded.
        let y0 = top[1] + th + 14.0 * k;
        let exp_h = (sh - 24.0 * k - y0).max(200.0 * k);
        let e = self.expand_anim.x.clamp(0.0, 1.0);
        let (bw, bh) = ((800.0 * k).min(sw - 24.0 * k), 70.0 * k);
        let dock_bar = [(sw - bw) / 2.0, sh - 26.0 * k - bh, bw, bh];
        let exp = expanded_layout(sw, y0, exp_h, k, ar);
        let bar = lerp4(dock_bar, exp.bar, e);
        ui.claim(bar);
        let white = |a: f32| [1.0, 1.0, 1.0, a];
        let cy = bar[1] + bar[3] / 2.0;
        let (factor, left, right) = super::look::dock(bar, super::look::button(&self.config), k);
        // One button's own scale.
        let bk = k * factor;
        let button = |ui: &mut ui::Ui, cx: f32, size: f32, icon: &'static str, a: f32| {
            let b = [cx - 22.0 * bk, cy - 22.0 * bk, 44.0 * bk, 44.0 * bk];
            ui.claim(b);
            let hot = ui.hovered(b);
            if hot {
                ui.rect(b, 22.0 * bk, white(if ui.down { 0.22 } else { 0.12 }));
            }
            ui.icon(icon, [cx - size / 2.0, cy - size / 2.0, size, size], white(a));
            hot && ui.pressed
        };
        let play = if self.playing { icons::PAUSE } else { icons::PLAY };
        self.play_pop.step(0.0, dt);
        for (i, (cx, base_size, icon)) in [(left, 22.0, icons::PREVIOUS), (left + 48.0 * bk, 28.0, play), (left + 96.0 * bk, 22.0, icons::NEXT)].into_iter().enumerate() {
            let b = [cx - 22.0 * bk, cy - 22.0 * bk, 44.0 * bk, 44.0 * bk];
            let hot = ui.hovered(b);
            self.hover[i].step(if hot { 1.0 } else { 0.0 }, dt);
            let pop = if i == 1 { -0.22 * self.play_pop.x.clamp(-0.35, 1.0) } else { 0.0 };
            if i == 1 && self.play_pop.x.abs() > 0.02 {
                let ring_s = (40.0 + 18.0 * (1.0 - self.play_pop.x.clamp(0.0, 1.0))) * bk;
                let ring_a = 0.35 * self.play_pop.x.clamp(0.0, 1.0);
                ui.border([cx - ring_s / 2.0, cy - ring_s / 2.0, ring_s, ring_s], ring_s / 2.0, 1.5 * k, white(ring_a));
            }
            if i == 1 && self.loading {
                // The song is still opening: a ring breathes around the button.
                let a = 0.35 + 0.25 * (self.loading_since.elapsed().as_secs_f32() * 5.0).sin();
                ui.border([cx - 21.0 * bk, cy - 21.0 * bk, 42.0 * bk, 42.0 * bk], 21.0 * bk, 2.0 * k, white(a));
            }
            let scale = (1.0 + 0.16 * self.hover[i].x.max(0.0) + pop).max(0.7);
            if button(ui, cx, base_size * bk * scale, icon, 0.88 + 0.12 * self.hover[i].x.clamp(0.0, 1.0)) {
                *act = Some(i as u8);
            }
        }

        // Right: the microphone (karaoke), the queue, the volume.
        let (vol_x, queue_x, mic_x) = (right, right - 46.0 * bk, right - 92.0 * bk);
        // The microphone shows the lyrics, and a second press goes back to the suggestions.
        if button(ui, mic_x, 22.0 * bk, MIC, if !self.now_expanded && self.page == Page::Playing { 1.0 } else { 0.7 }) {
            self.now_expanded = false;
            *go = Some(if self.page == Page::Playing { Page::Home } else { Page::Playing });
        }
        if button(ui, queue_x, 22.0 * bk, icons::QUEUE, if !self.now_expanded && self.page == Page::Queue { 1.0 } else { 0.7 }) {
            self.now_expanded = false;
            *go = Some(if self.page == Page::Queue { Page::Home } else { Page::Queue });
        }
        let vmax = self.vol_max();
        let volume = self.audio.as_ref().map_or(0.0, |a| a.volume() / vmax);
        let vol_icon = if volume <= 0.001 { icons::MUTE } else { icons::VOLUME };
        if button(ui, vol_x, 22.0 * bk, vol_icon, 0.9) {
            self.vol_open = !self.vol_open;
        }
        // The volume slider glides smoothly above its icon while hovered, open, or dragging.
        let base_pop = [(vol_x - 140.0 * k).clamp(12.0 * k, (sw - 180.0 * k).max(12.0 * k)), bar[1] - 54.0 * k, 168.0 * k, 42.0 * k];
        let zone = [base_pop[0] - 8.0 * k, base_pop[1] - 6.0 * k, base_pop[2] + 16.0 * k, bar[1] + 24.0 * k - base_pop[1]];
        // Only the icon opens it: the zone above lies over the seek bar when the player is expanded.
        let vol_icon_zone = [vol_x - 22.0 * bk, cy - 22.0 * bk, 44.0 * bk, 44.0 * bk];
        let hot = ui.hovered(if self.vol_anim.x > 0.5 { zone } else { vol_icon_zone });
        let want_vol = self.vol_open || hot || ui.is_active(VOLUME);
        self.vol_anim.step_smooth(if want_vol { 1.0 } else { 0.0 }, dt);
        let va = self.vol_anim.x.clamp(0.0, 1.0);
        if va > 0.02 {
            let pop = [base_pop[0], base_pop[1] + (1.0 - va) * 10.0 * k, base_pop[2], base_pop[3]];
            let prev_fade = ui.fade;
            ui.fade = va;
            ui.claim(pop);
            ui.shield |= ui.hovered(pop);
            ui.rect(pop, pop[3] / 2.0, [0.05, 0.055, 0.07, 0.82]);
            ui.border(pop, pop[3] / 2.0, 1.0 * k, white(0.16));
            let mut v = volume;
            if let Some(a) = &self.audio
                && va > 0.35
                && ui.slider(VOLUME, [pop[0] + 16.0 * k, pop[1] + 8.0 * k, pop[2] - 32.0 * k, 26.0 * k], &mut v)
            {
                a.set_volume(v * vmax);
                self.title();
            }
            ui.fade = prev_fade;
            // A press outside both closes it.
            if self.vol_open && ui.pressed && !ui.is_active(VOLUME) && !ui.hovered(pop) && !ui.hovered(vol_icon_zone) {
                self.vol_open = false;
            }
        }

        if e > 0.45 {
            // Subtle center divider between transport buttons and extra buttons in the compact glided pill.
            ui.rect([bar[0] + bar[2] / 2.0 - 0.5 * k, cy - 11.0 * k, 1.0 * k, 22.0 * k], 0.5 * k, white(0.16 * ((e - 0.45) / 0.55).clamp(0.0, 1.0)));
        }
        // Centre: the recessed song card smoothly fades away as the bar morphs into compact expanded controls.
        let card_a = (1.0 - e * 2.4).clamp(0.0, 1.0);
        let card_x = left + 96.0 * bk + 22.0 * bk + 12.0 * k;
        let card = [card_x, bar[1] + 8.0 * k, mic_x - 22.0 * bk - 12.0 * k - card_x, bar[3] - 16.0 * k];
        if card_a > 0.02 && card[2] > 160.0 * k {
            let prev_fade = ui.fade;
            ui.fade = card_a;
            ui.rect(card, 14.0 * k, [0.0, 0.0, 0.0, 0.32]);
            ui.border(card, 14.0 * k, 1.0 * k, white(0.09));
            let (artist, title) = &self.now_parts();
            self.cover_pop.step(0.0, dt);
            let base_cov = [card[0] + 6.0 * k, card[1] + (card[3] - 44.0 * k) / 2.0 - 2.0 * k, 44.0 * k, 44.0 * k];
            self.bar_cover_rect = base_cov;
            let c_scale = (1.0 + 0.14 * self.cover_pop.x.clamp(-0.2, 1.2)).max(0.85);
            let cs = 44.0 * k * c_scale;
            let cov = [base_cov[0] + (44.0 * k - cs) / 2.0, base_cov[1] + (44.0 * k - cs) / 2.0, cs, cs];
            ui.picture(cov, 10.0 * k * c_scale, [COVER as f32; 2]);
            let more = [card[0] + card[2] - 36.0 * k, cy - 14.0 * k - 2.0 * k, 28.0 * k, 28.0 * k];
            let who = [more[0] - 30.0 * k, more[1], 28.0 * k, 28.0 * k];
            let heart = [who[0] - 30.0 * k, more[1], 28.0 * k, 28.0 * k];
            self.like_pop.step(0.0, dt);
            let time = rymplayer::fmt_time(self.at);
            let time_w = ui.measure(fonts, &time, 12.0)[0];
            let text_x = card[0] + 60.0 * k;
            let text_w = (heart[0] - time_w - 14.0 * k - text_x).max(40.0 * k);
            ui.text(fonts, title, text_x, card[1] + 8.0 * k, 14.0, white(1.0), text_w);
            ui.text(fonts, artist, text_x, card[1] + 28.0 * k, 12.0, white(0.6), text_w);
            ui.text(fonts, &time, heart[0] - time_w - 8.0 * k, cy - 9.0 * k - 2.0 * k, 12.0, white(0.7), time_w + 4.0 * k);
            if card_a > 0.5 {
                // Clicking the cover or title/artist area (strictly above the seek bar) toggles Expanded Now-Playing.
                let expand_hit = [card[0], card[1], (heart[0] - card[0] - 4.0 * k).max(52.0 * k), card[3] - 18.0 * k];
                if ui.hovered(expand_hit) && ui.pressed {
                    self.now_expanded = !self.now_expanded;
                }
            }
            // Heart (Like) button with spring pop animation, beside Person (Artist) and ••• (More).
            ui.claim(heart);
            let h_hot = card_a > 0.5 && ui.hovered(heart);
            if h_hot {
                ui.rect(heart, 14.0 * k, white(0.14));
            }
            let liked = self.tracks.get(self.song).is_some_and(|t| self.likes.contains(&t.video_id));
            let h_scale = 1.0 + 0.35 * self.like_pop.x.max(0.0) + if h_hot { 0.1 } else { 0.0 };
            let hs = 18.0 * k * h_scale;
            let h_col = if liked { [1.0, 0.34, 0.46, 1.0] } else { white(if h_hot { 1.0 } else { 0.7 }) };
            ui.icon(if liked { icons::LIKED } else { icons::HEART_OUTLINE }, [heart[0] + (heart[2] - hs) / 2.0, heart[1] + (heart[3] - hs) / 2.0, hs, hs], h_col);
            if h_hot && ui.pressed {
                self.like_pop = Spring { x: 1.0, v: 6.0 };
                *act = Some(3);
            }
            for (i, (b, icon)) in [(who, icons::USER), (more, icons::MORE)].into_iter().enumerate() {
                ui.claim(b);
                let hot = card_a > 0.5 && ui.hovered(b);
                if hot {
                    ui.rect(b, 14.0 * k, white(0.14));
                }
                ui.icon(icon, [b[0] + 5.0 * k, b[1] + 5.0 * k, 18.0 * k, 18.0 * k], white(if hot { 1.0 } else { 0.7 }));
                if hot && ui.pressed {
                    if i == 0 {
                        self.now_expanded = false;
                        if let Some(t) = self.tracks.get(self.song).cloned() {
                            self.open_artist(t.artist, t.artist_id);
                            *go = Some(Page::Songs);
                        }
                    } else {
                        self.menu = Some(([more[0], bar[1] - 360.0 * k], self.song));
                    }
                }
            }
            // The progress, along the card's bottom edge: a click or a drag seeks smoothly.
            let line = [card[0] + 14.0 * k, card[1] + card[3] - 7.0 * k, card[2] - 28.0 * k, 3.0 * k];
            let hit = [line[0] - 6.0 * k, line[1] - 8.0 * k, line[2] + 12.0 * k, 18.0 * k];
            let mut done = (self.at / self.length()).clamp(0.0, 1.0);
            if card_a > 0.5 && ui.drag_bar(SEEK_BAR, hit, line[0], line[2], &mut done) {
                self.seek_to(done);
            }
            self.progress(ui, line, done, white(0.2), None);
            self.pill_progress_w = line[2];
            ui.fade = prev_fade;
        }
        self.pills = [top, bar, inner];

        // The page's room opens all the way to the bottom edge as the bar glides up into expanded mode.
        let y1 = (dock_bar[1] - 14.0 * k) + ((sh - 24.0 * k) - (dock_bar[1] - 14.0 * k)) * e;
        [0.0, y0, sw, (y1 - y0).max(0.0)]
    }

    /// Small floating search menu that pops out beneath the top capsule when clicking 🔍,
    /// showing the search box, YouTube Music account search history, and live suggestions.
    pub(super) fn pill_search_popover(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, sw: f32, k: f32, just_opened: bool, go: &mut Option<Page>) -> bool {
        let a = self.search_anim.x.clamp(0.0, 1.0);
        if !self.search_open && a <= 0.02 {
            self.search_forget_armed = None;
            return false;
        }
        let ar = self.config.arabic;
        let top = self.pills[0];
        let search_btn = [top[0] + 6.0 * k, top[1] + 6.0 * k, 46.0 * k, top[3] - 12.0 * k];
        let items = merge_search_items(&self.search_suggestions, &self.search_history, &self.query);
        let shown_n = items.len().min(8);
        let row_h = 36.0 * k;
        let pop_w = (460.0 * k).min(sw - 32.0 * k);
        let pop_x = (top[0] + 4.0 * k).min((sw - pop_w) / 2.0).max(16.0 * k);
        let pop_y = top[1] + top[3] + 10.0 * k - (1.0 - a) * 14.0 * k;
        let hdr_h = if shown_n > 0 { 26.0 * k } else { 34.0 * k };
        let pop_h = 56.0 * k + hdr_h + shown_n as f32 * row_h + 10.0 * k;
        let pop = [pop_x, pop_y, pop_w, pop_h];

        let prev_layer = ui.layer;
        let prev_fade = ui.fade;
        ui.layer = ui::OVER;
        ui.fade = a;
        ui.claim(pop);
        ui.shield |= ui.hovered(pop);
        ui.rect(pop, 20.0 * k, [0.06, 0.065, 0.085, 0.99]);
        ui.border(pop, 20.0 * k, 1.0 * k, [1.0, 1.0, 1.0, 0.16]);

        let clear_w = if self.query.is_empty() { 0.0 } else { 32.0 * k };
        let field_r = [pop_x + 12.0 * k, pop_y + 12.0 * k, pop_w - 24.0 * k - clear_w, 34.0 * k];
        let hint = if ar { "ابحث بيوتيوب ميوزك…" } else { "Search YouTube Music…" };
        let prev_q = self.query.clone();
        let mut entered = ui.field(fonts, SEARCH_POP, field_r, &mut self.query, hint);
        if just_opened {
            ui.focus = Some(SEARCH_POP);
            ui.anchor = 0;
            ui.caret = self.query.len();
        }
        if !self.query.is_empty() {
            let clr = [field_r[0] + field_r[2] + 4.0 * k, field_r[1] + 3.0 * k, 28.0 * k, 28.0 * k];
            if ui.button(fonts, clr, "✕") {
                self.query.clear();
                ui.caret = 0;
                ui.anchor = 0;
            }
        }
        if self.search_open && (self.query != prev_q || self.search_asked_for.as_deref() != Some(self.query.as_str())) {
            self.request_search_suggestions(self.query.clone());
        }

        let mut y = pop_y + 54.0 * k;
        let hdr = if self.query.trim().is_empty() {
            if ar { "سجل البحث" } else { "Search history" }
        } else if ar {
            "مقترحات البحث"
        } else {
            "Suggestions"
        };
        ui.text(fonts, hdr, pop_x + 16.0 * k, y + 4.0 * k, 12.0, [1.0, 1.0, 1.0, 0.48], pop_w - 32.0 * k);
        y += 24.0 * k;

        if shown_n == 0 {
            let empty = if ar { "اكتب للبحث في يوتيوب ميوزك" } else { "Type to search YouTube Music" };
            ui.text(fonts, empty, pop_x + 16.0 * k, y + 4.0 * k, 13.0, [1.0, 1.0, 1.0, 0.38], pop_w - 32.0 * k);
        } else {
            let mut picked: Option<String> = None;
            let mut forget: Option<(String, Option<String>)> = None;
            for (text, is_hist, token) in items.into_iter().take(shown_n) {
                let row = [pop_x + 8.0 * k, y, pop_w - 16.0 * k, row_h - 2.0 * k];
                let in_account = token.as_deref().is_some_and(|t| !t.is_empty());
                let armed = is_hist && in_account && self.search_forget_armed.as_deref() == Some(text.to_lowercase().as_str());
                let del_w = if armed { 70.0 * k } else { 24.0 * k };
                let del_r = [row[0] + row[2] - 6.0 * k - del_w, row[1] + (row[3] - 24.0 * k) / 2.0, del_w, 24.0 * k];
                let del_hot = is_hist && self.search_open && ui.hovered(del_r);
                let row_hot = self.search_open && !del_hot && ui.hovered(row);
                if row_hot {
                    ui.rect(row, 10.0 * k, [1.0, 1.0, 1.0, 0.12]);
                }
                let prefix = if is_hist { "↺" } else { "⌕" };
                ui.text(fonts, prefix, row[0] + 10.0 * k, row[1] + 8.0 * k, 14.0, [1.0, 1.0, 1.0, 0.55], 20.0 * k);
                let text_w = row[2] - 36.0 * k - if is_hist { del_w + 8.0 * k } else { 8.0 * k };
                ui.text(fonts, &text, row[0] + 32.0 * k, row[1] + 8.0 * k, 14.0, [1.0, 1.0, 1.0, if row_hot { 1.0 } else { 0.86 }], text_w);
                if is_hist {
                    ui.claim(del_r);
                    if armed {
                        ui.rect(del_r, 12.0 * k, [0.9, 0.25, 0.3, if del_hot { 0.62 } else { 0.42 }]);
                        let label = if ar { "حذف؟" } else { "Delete?" };
                        let lw = ui.measure(fonts, label, 12.0)[0];
                        ui.text(fonts, label, del_r[0] + (del_r[2] - lw) / 2.0, del_r[1] + 4.0 * k, 12.0, [1.0; 4], del_w);
                    } else {
                        if del_hot {
                            ui.rect(del_r, 12.0 * k, [1.0, 1.0, 1.0, 0.16]);
                        }
                        ui.text(fonts, "✕", del_r[0] + 7.0 * k, del_r[1] + 4.0 * k, 12.0, [1.0, 1.0, 1.0, if del_hot { 1.0 } else { 0.45 }], 18.0 * k);
                    }
                    if del_hot && ui.pressed && confirm_forget(&mut self.search_forget_armed, &text, in_account) {
                        forget = Some((text.clone(), token));
                    }
                }
                if row_hot && ui.pressed {
                    picked = Some(text);
                }
                y += row_h;
            }
            if let Some((text, token)) = forget {
                drop_search(&mut self.search_history, &text);
                self.search_suggestions.retain(|s| !s.text.eq_ignore_ascii_case(&text));
                if let Some(tok) = token.filter(|t| !t.is_empty()) {
                    self.rt.spawn(async move {
                        if let Ok(api) = signed().await {
                            let _ = api.forget_search(tok).await;
                        }
                    });
                }
            }
            if let Some(q) = picked {
                self.query = q;
                entered = true;
            }
        }

        if entered {
            self.search_open = false;
            self.now_expanded = false;
            ui.focus = None;
            ui.pressed = false;
            *go = Some(Page::Songs);
        } else if self.search_open && ui.pressed && ui.hovered(pop) {
            // Swallow clicks inside the popover so cards/buttons behind it never trigger.
            ui.pressed = false;
        } else if self.search_open && ui.pressed && !ui.hovered(pop) && !ui.hovered(search_btn) {
            self.search_open = false;
            if ui.focus == Some(SEARCH_POP) {
                ui.focus = None;
            }
        }

        ui.layer = prev_layer;
        ui.fade = prev_fade;
        entered
    }

    /// Expanded Now-Playing split view opened by clicking the bottom pill's song card:
    /// Big square cover + song info + seek bar + glided glass capsule + quick actions on one side,
    /// Algorithm Suggestions on the other (Right in English, Left in Arabic).
    pub(super) fn pill_now_expanded(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, sw: f32, ah: f32, k: f32, dt: f32) {
        let ar = self.config.arabic;
        let lay = expanded_layout(sw, self.content_off[1], ah, k, ar);
        let (cover_x, cover_w, sug_x, sug_w) = (lay.cover_x, lay.cover_w, lay.sug_x, lay.sug_w);

        // 1. Big Album Cover + Song Info + Seek Bar + space for the glided glass capsule + Quick Controls.
        self.cover_pop.step(0.0, dt);
        let pop_s = 1.0 + 0.04 * self.cover_pop.x.clamp(-0.2, 1.2);
        let zoom = (0.86 + 0.14 * self.expand_anim.x.clamp(0.0, 1.05)) * pop_s;
        let side = lay.side * zoom;
        let pic_x = cover_x + (cover_w - side) / 2.0;
        let pic_y = lay.pic_y + (lay.side - side) * 0.5;
        let cover_rect = [pic_x, pic_y, side, side];
        self.bar_cover_rect = [pic_x + ui.shift[0], pic_y + ui.shift[1], side, side];
        self.big_cover(ui, cover_rect, 24.0 * k);
        let corner = if self.config.vinyl { side / 2.0 } else { 24.0 * k };
        ui.border(cover_rect, corner, 1.0 * k, [1.0, 1.0, 1.0, 0.18]);
        // Clicking the big cover smoothly collapses back to the normal view.
        ui.claim(cover_rect);
        if ui.hovered(cover_rect) && ui.pressed {
            self.now_expanded = false;
        }

        let (artist, title) = &self.now_parts();
        let base_y = lay.pic_y + lay.side;
        let tw = ui.measure(fonts, title, 26.0)[0].min(cover_w);
        ui.text(fonts, title, cover_x + (cover_w - tw) / 2.0, base_y + 16.0 * k, 26.0, [1.0; 4], cover_w);
        if !artist.is_empty() {
            let aw = ui.measure(fonts, artist, 16.0)[0].min(cover_w);
            ui.text(fonts, artist, cover_x + (cover_w - aw) / 2.0, base_y + 50.0 * k, 16.0, [1.0, 1.0, 1.0, 0.7], cover_w);
        }

        // Smooth song progress/seek bar with elapsed & total time right under title/artist.
        let seek_w = lay.bar[2].min(cover_w - 20.0 * k);
        let seek_x = cover_x + (cover_w - seek_w) / 2.0;
        let seek_y = base_y + 88.0 * k;
        let track = [seek_x, seek_y, seek_w, 4.0 * k];
        let hit = [seek_x - 8.0 * k, seek_y - 10.0 * k, seek_w + 16.0 * k, 24.0 * k];
        let mut done = (self.at / self.length()).clamp(0.0, 1.0);
        if self.expand_anim.x > 0.5 && ui.drag_bar(SEEK_BAR, hit, seek_x, seek_w, &mut done) {
            self.seek_to(done);
        }
        self.progress(ui, track, done, [1.0, 1.0, 1.0, 0.22], None);
        let knob = 12.0 * k * if ui.is_active(SEEK_BAR) { 1.2 } else { 1.0 };
        ui.rect([seek_x + seek_w * done - knob / 2.0, seek_y + 2.0 * k - knob / 2.0, knob, knob], knob / 2.0, [1.0; 4]);
        let elapsed_s = rymplayer::fmt_time(self.at);
        let total_s = rymplayer::fmt_time(self.length());
        let total_w = ui.measure(fonts, &total_s, 12.0)[0];
        ui.text(fonts, &elapsed_s, seek_x, seek_y + 9.0 * k, 12.0, [1.0, 1.0, 1.0, 0.65], 64.0 * k);
        ui.text(fonts, &total_s, seek_x + seek_w - total_w, seek_y + 9.0 * k, 12.0, [1.0, 1.0, 1.0, 0.65], 64.0 * k);
        self.pill_progress_w = seek_w;

        // Quick action pills sit neatly below the glided glass controls capsule (which occupies base_y + 122..184*k).
        let cur = self.tracks.get(self.song).cloned();
        let liked = cur.as_ref().is_some_and(|t| self.likes.contains(&t.video_id));
        let pills = [
            (if liked { if ar { "معجبة ♥" } else { "Liked ♥" } } else if ar { "إعجاب ♡" } else { "Like ♡" }, liked, 0u8),
            (if self.shuffle { if ar { "خلط: شغال" } else { "Shuffle" } } else if ar { "خلط" } else { "Shuffle" }, self.shuffle, 1u8),
            (self.repeat.label(ar), self.repeat != Repeat::Off, 2u8),
            (if ar { "راديو 📻" } else { "Radio 📻" }, false, 3u8),
        ];
        let widths: Vec<f32> = pills.iter().map(|(l, _, _)| ui.measure(fonts, l, 13.0)[0] + 20.0 * k).collect();
        let row_w: f32 = widths.iter().sum::<f32>() + (pills.len() - 1) as f32 * 8.0 * k;
        let mut bx = cover_x + (cover_w - row_w) / 2.0;
        let by = base_y + 198.0 * k;
        let mut act_code = None;
        for ((lbl, on, code), w) in pills.into_iter().zip(widths) {
            let r = [bx, by, w, 30.0 * k];
            if on {
                ui.rect(r, 15.0 * k, [1.0, 1.0, 1.0, 0.24]);
            }
            if ui.button(fonts, r, lbl) {
                act_code = Some(code);
            }
            bx += w + 8.0 * k;
        }
        if let Some(code) = act_code {
            match code {
                0 => if let Some(t) = cur.clone() { self.toggle_like(t); },
                1 => { self.shuffle = !self.shuffle; let m = if self.shuffle { self.tr("الخلط: شغال", "Shuffle: On") } else { self.tr("الخلط: طافي", "Shuffle: Off") }.to_string(); self.toast(m); }
                2 => { self.repeat = self.repeat.next(); let l = self.repeat.label(ar); self.toast(l); }
                3 => if let Some(t) = cur.clone() { self.start_radio(t, false); },
                _ => {}
            }
        }

        // 2. Algorithm Suggestions panel (Right in English, Left in Arabic).
        let panel_y = 14.0 * k;
        let panel_h = (ah - 28.0 * k).max(160.0 * k);
        ui.rect([sug_x, panel_y, sug_w, panel_h], 22.0 * k, [1.0, 1.0, 1.0, 0.06]);
        ui.border([sug_x, panel_y, sug_w, panel_h], 22.0 * k, 1.0 * k, [1.0, 1.0, 1.0, 0.12]);
        let tabs = [(if ar { "مقترحات" } else { "For you" }, false), (if ar { "الكلمات" } else { "Lyrics" }, true)];
        let mut tx0 = sug_x + 16.0 * k;
        for (lbl, lyr) in tabs {
            let [lw, lh] = ui.measure(fonts, lbl, 15.0);
            let tw = lw + 26.0 * k;
            let r = [tx0, panel_y + 12.0 * k, tw, 30.0 * k];
            ui.claim(r);
            let hot = ui.hovered(r);
            let active = self.panel_lyrics == lyr;
            let fill = if active { 0.24 } else if hot { 0.14 } else { 0.06 };
            ui.rect(r, 15.0 * k, [1.0, 1.0, 1.0, fill]);
            ui.border(r, 15.0 * k, 1.0 * k, [1.0, 1.0, 1.0, if active { 0.28 } else { 0.12 }]);
            ui.text(fonts, lbl, r[0] + (r[2] - lw) / 2.0, r[1] + (r[3] - lh) / 2.0, 15.0, [1.0, 1.0, 1.0, if active || hot { 1.0 } else { 0.72 }], tw);
            if hot && ui.pressed {
                self.panel_lyrics = lyr;
            }
            tx0 += tw + 8.0 * k;
        }
        if ui.button(fonts, [sug_x + sug_w - 44.0 * k, panel_y + 12.0 * k, 32.0 * k, 28.0 * k], "✕") {
            self.now_expanded = false;
        }
        if self.panel_lyrics {
            self.panel_lyric_list(ui, fonts, [sug_x + 12.0 * k, panel_y + 54.0 * k, sug_w - 24.0 * k, (panel_h - 66.0 * k).max(40.0 * k)], k, dt);
            return;
        }

        let list_y = panel_y + 54.0 * k;
        let list_h = (panel_h - 66.0 * k).max(40.0 * k);
        let row_h = 56.0 * k;
        let max_rows = (list_h / row_h).floor().max(1.0) as usize;
        // Gather only the rows that can be shown, keeping Home's order first.
        let mut picks: Vec<Track> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        if let Some(cur_t) = &cur {
            seen.insert(suggestion_key(cur_t));
        }
        'home: for row in self.home_rows().0 {
            for c in row.cards {
                if picks.len() >= max_rows { break 'home; }
                if let Some(t) = c.track
                    && seen.insert(suggestion_key(&t))
                {
                    picks.push(t);
                }
            }
        }
        for t in &self.tracks {
            if picks.len() >= max_rows { break; }
            if seen.insert(suggestion_key(t)) {
                picks.push(t.clone());
            }
        }

        let mut picked_track: Option<(Track, [f32; 4])> = None;
        for (i, t) in picks.iter().take(max_rows).enumerate() {
            let ry = list_y + i as f32 * row_h;
            let rr = [sug_x + 12.0 * k, ry, sug_w - 24.0 * k, row_h - 4.0 * k];
            ui.claim(rr);
            let hot = ui.hovered(rr);
            if hot {
                ui.rect(rr, 12.0 * k, [1.0, 1.0, 1.0, 0.12]);
                if t.link.is_none() { self.look_ahead(vec![t.video_id.clone()]); }
            }
            let art = [rr[0] + 6.0 * k, ry + 6.0 * k, 40.0 * k, 40.0 * k];
            let key = super::thumb_key(&t);
            if ui.has_thumb(&key) {
                ui.thumb(art, 8.0 * k, &key);
            } else {
                ui.rect(art, 8.0 * k, [1.0, 1.0, 1.0, 0.08]);
                if t.thumb.is_some() && self.thumbs_asked.insert(key.clone()) {
                    let tc = t.clone();
                    self.ask(async move { Got::Thumb(key, small_cover(&tc).await) });
                }
            }
            let tx = art[0] + 50.0 * k;
            let tw2 = (rr[0] + rr[2] - tx - 10.0 * k).max(40.0 * k);
            ui.text(fonts, &t.title, tx, ry + 8.0 * k, 14.0, [1.0; 4], tw2);
            ui.text(fonts, &t.artist, tx, ry + 28.0 * k, 12.0, [1.0, 1.0, 1.0, 0.62], tw2);
            if hot && ui.pressed {
                picked_track = Some((t.clone(), [art[0] + ui.shift[0], art[1] + ui.shift[1], art[2], art[3]]));
            }
        }
        if let Some((t, from)) = picked_track {
            if let Some(link) = t.link.clone() {
                self.now_expanded = false;
                self.open_link(t.title, link);
                return;
            }
            self.launch_cover_fly(super::thumb_key(&t), from, 8.0 * k);
            if let Some(idx) = self.tracks.iter().position(|x| x.video_id == t.video_id) {
                self.playing = true;
                self.skip(idx as isize - self.song as isize);
            } else {
                super::insert_first_preserving_selection(&mut self.tracks, &mut self.song, &mut self.queue, &mut self.kb_row, t);
                self.playing = true;
                self.skip(-(self.song as isize));
            }
        }
    }

    /// The side panel's lyrics: every line, the one being sung bright. It follows the song smoothly
    /// until the wheel moves it by hand (3 seconds of peace), and a click on a line seeks to it.
    fn panel_lyric_list(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, area: [f32; 4], k: f32, dt: f32) {
        let ar = self.config.arabic;
        if self.lyrics.is_empty() {
            let msg = if ar { "ماكو كلمات متزامنة لهالأغنية" } else { "No synced lyrics for this song" };
            ui.text(fonts, msg, area[0] + 8.0 * k, area[1] + 8.0 * k, 15.0, [1.0, 1.0, 1.0, 0.45], area[2] - 16.0 * k);
            return;
        }
        let size = 20.0 * lyric_factor(self.config.lyrics_font);
        let inner = [area[0] + 12.0 * k, area[1], area[2] - 24.0 * k, area[3]];
        let now = self.lyrics.iter().rposition(|(t, _)| *t <= self.at + self.lyrics_offset);
        let blocks = self.lyric_blocks(ui, fonts, inner[2], size, k);
        let max_scroll = (blocks.total - area[3]).max(0.0);
        if self.panel_lyric_hand.is_some_and(|t| t.elapsed().as_secs_f32() > 3.0) {
            self.panel_lyric_hand = None;
        }
        if self.panel_lyric_hand.is_none() {
            // Following the song: the line being sung sits near the top.
            self.panel_lyric_target = now.map_or(0.0, |i| blocks.top(i as f32) - area[3] / 5.0);
        }
        self.panel_lyric_target = self.panel_lyric_target.clamp(0.0, max_scroll);
        let speed = if self.panel_lyric_hand.is_some() { 18.0 } else { 10.0 };
        super::smooth_approach(&mut self.panel_lyric_scroll, self.panel_lyric_target, speed, dt);
        self.panel_lyric_scroll = self.panel_lyric_scroll.clamp(0.0, max_scroll);
        let pos = now.map_or(-1.0, |i| i as f32);
        if let Some(j) = self.draw_lyrics(ui, fonts, inner, &blocks, self.panel_lyric_scroll, pos, size, k) {
            let f = lyric_frac(self.lyrics[j].0, self.lyrics_offset, self.length());
            self.seek_to(f);
            self.panel_lyric_hand = None;
        }
    }

    /// The lyrics laid out for `width` at `size`: each line's rows and where it sits.
    pub(super) fn lyric_blocks(&self, ui: &mut ui::Ui, fonts: &mut FontSystem, width: f32, size: f32, k: f32) -> LyricBlocks {
        let roman = self.config.romaji && self.romaji.len() == self.lyrics.len();
        ui.bold = true;
        let space = ui.measure(fonts, "a a", size)[0] - ui.measure(fonts, "aa", size)[0];
        let row_h = ui.measure(fonts, "Ag", size)[1];
        let mut blocks = LyricBlocks { rows: Vec::new(), tops: Vec::new(), heights: Vec::new(), row_h, total: 0.0 };
        for (j, (_, text)) in self.lyrics.iter().enumerate() {
            let text = if text.trim() == "♪" { "" } else { text.as_str() };
            let rows = wrap(text, width, space, |w| ui.measure(fonts, w, size)[0]);
            let mut h = rows.len().max(1) as f32 * row_h;
            if roman && !self.romaji[j].is_empty() {
                h += row_h * 0.6;
            }
            blocks.tops.push(blocks.total);
            blocks.heights.push(h);
            blocks.total += h + 18.0 * k;
            blocks.rows.push(rows);
        }
        ui.bold = false;
        blocks
    }

    /// The lyrics as Apple Music draws them: big bold lines from the start side; the one at `pos`
    /// (between two while gliding) is white, the others fade with their distance. A part with no
    /// words shows three dots. Returns the line clicked.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_lyrics(&self, ui: &mut ui::Ui, fonts: &mut FontSystem, area: [f32; 4], blocks: &LyricBlocks, scroll: f32, pos: f32, size: f32, k: f32) -> Option<usize> {
        let roman = self.config.romaji && self.romaji.len() == self.lyrics.len();
        let right = self.lyrics.iter().any(|(_, t)| rtl(t));
        let [ax, ay, aw, ah] = area;
        let mut clicked = None;
        // The clip is in window pixels (not shifted like the drawing), and the page's own comes back after.
        let page_clip = ui.clip.replace([ax + ui.shift[0], ay + ui.shift[1], aw, ah]);
        ui.bold = true;
        for (j, rows) in blocks.rows.iter().enumerate() {
            let (y, h) = (ay + blocks.tops[j] - scroll, blocks.heights[j]);
            if y + h < ay || y > ay + ah {
                continue;
            }
            let top = y.max(ay);
            let hit = [ax, top, aw, (y + h).min(ay + ah) - top];
            ui.claim(hit);
            let hot = ui.hovered(hit);
            if hot {
                ui.rect([ax - 10.0 * k, y - 6.0 * k, aw + 20.0 * k, h + 12.0 * k], 12.0 * k, [1.0, 1.0, 1.0, 0.08]);
                if ui.pressed {
                    clicked = Some(j);
                }
            }
            let d = (j as f32 - pos).abs();
            let lit = (1.0 - d).clamp(0.0, 1.0);
            let faded = (0.42 - d * 0.07).max(0.14);
            let a = (faded + (1.0 - faded) * lit).max(if hot { 0.8 } else { 0.0 });
            if rows.is_empty() {
                let r = blocks.row_h * 0.13;
                for n in 0..3 {
                    // They breathe one after the other while the song is in this part.
                    let breath = if lit > 0.5 { 0.3 + 0.7 * (self.at * 2.2 - n as f32 * 0.6).sin().abs() } else { 1.0 };
                    let dx = n as f32 * r * 3.5;
                    let x = if right { ax + aw - 2.0 * r - dx } else { ax + dx };
                    ui.rect([x, y + blocks.row_h / 2.0 - r, 2.0 * r, 2.0 * r], r, [1.0, 1.0, 1.0, a * breath]);
                }
            }
            for (n, row) in rows.iter().enumerate() {
                let x = if rtl(row) { ax + aw - ui.measure(fonts, row, size)[0] } else { ax };
                ui.text(fonts, row, x, y + n as f32 * blocks.row_h, size, [1.0, 1.0, 1.0, a], aw);
            }
            if roman && !self.romaji[j].is_empty() {
                ui.bold = false;
                ui.text(fonts, &self.romaji[j], ax, y + rows.len().max(1) as f32 * blocks.row_h, size * 0.5, [1.0, 1.0, 1.0, a * 0.65], aw);
                ui.bold = true;
            }
        }
        ui.bold = false;
        ui.clip = page_clip;
        clicked
    }

    /// The lyrics page: the lines glide up on a spring, the sung one near the top; with no
    /// lyrics, the song's name. A small button below switches the lyrics source.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn pill_lyrics(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, sw: f32, ah: f32, k: f32, dt: f32) {
        let ar = self.config.arabic;
        let (artist, title) = &self.now_parts();
        let pos = self.at + self.lyrics_offset;
        let now = self.lyrics.iter().rposition(|(t, _)| *t <= pos);
        let target = now.map_or(0.0, |l| l as f32);
        // A step to the next line glides; a jump (a seek, a new song, the first line) snaps.
        if self.lyric_line != now {
            if now.zip(self.lyric_line).is_none_or(|(a, b)| a.abs_diff(b) > 2) {
                self.lyric_pos = Spring { x: target, v: 0.0 };
            }
            self.lyric_line = now;
        }
        self.lyric_pos.step_smooth(target, dt);
        let max_w = sw - 140.0 * k;
        let mid = ah * 0.46;
        if !self.lyrics.is_empty() {
            let size = 36.0 * lyric_factor(self.config.lyrics_font);
            let width = (sw - 96.0 * k).min(900.0 * k);
            let area = [(sw - width) / 2.0, 24.0 * k, width, ah - 84.0 * k];
            let blocks = self.lyric_blocks(ui, fonts, width, size, k);
            let p = if now.is_some() { self.lyric_pos.x } else { -1.0 };
            let scroll = blocks.top(p) - area[3] * 0.24;
            if let Some(j) = self.draw_lyrics(ui, fonts, area, &blocks, scroll, p, size, k) {
                let f = lyric_frac(self.lyrics[j].0, self.lyrics_offset, self.length());
                self.seek_to(f);
            }
        } else {
            // No lyrics: the song's name, big, with a soft shadow.
            let size = fit_size(ui.measure(fonts, title, 68.0)[0], max_w, 1.0).min(56.0);
            let [w, h] = ui.measure(fonts, title, size);
            glow(ui, fonts, title, (sw - w) / 2.0, mid - h, size, 1.0, k, 1.0, 1.0, max_w);
            let mut centred = |text: &str, y: f32, size: f32, a: f32| {
                let [w, _] = ui.measure(fonts, text, size);
                ui.text(fonts, text, ((sw - w) / 2.0).max(16.0 * k), y, size, [1.0, 1.0, 1.0, a], sw - 32.0 * k);
            };
            centred(artist, mid + 8.0 * k, 22.0, 0.6);
            centred(if ar { "ماكو كلمات متزامنة لهالأغنية" } else { "No synced lyrics for this song" }, mid + 56.0 * k, 16.0, 0.4);
        }
        // The source button: asks every source the first time, then shows the next one each press.
        let name = match self.lyric_alts.get(self.lyric_alt) {
            Some(l) => l.source.clone(),
            None if self.lyric_asked => (if ar { "جاي يدوّر…" } else { "searching…" }).to_string(),
            None => (if ar { "غيّر المصدر" } else { "Switch source" }).to_string(),
        };
        let label = if self.lyric_alts.is_empty() { name } else { format!("{} {name} ▸", if ar { "المصدر:" } else { "Source:" }) };
        let bw = ui.measure(fonts, &label, 13.0)[0] + 28.0 * k;
        let btn = [(sw - bw) / 2.0, ah - 46.0 * k, bw, 30.0 * k];
        ui.claim(btn);
        let hot = ui.hovered(btn);
        ui.rect(btn, 15.0 * k, [1.0, 1.0, 1.0, if hot { 0.18 } else { 0.09 }]);
        let [lw, lh] = ui.measure(fonts, &label, 13.0);
        ui.text(fonts, &label, btn[0] + (bw - lw) / 2.0, btn[1] + (btn[3] - lh) / 2.0, 13.0, [1.0, 1.0, 1.0, if hot { 0.95 } else { 0.7 }], bw);
        if hot && ui.pressed {
            self.cycle_lyric_source();
        }
    }
}

/// Crisp white text with a subtle drop shadow (no ghosted multi-ring copies).
#[allow(clippy::too_many_arguments)]
fn glow(ui: &mut ui::Ui, fonts: &mut FontSystem, text: &str, x: f32, y: f32, size: f32, scale: f32, k: f32, a: f32, halo: f32, max_w: f32) {
    if halo > 0.05 {
        ui.text_scaled(fonts, text, x, y + 2.0 * k, size, scale, [0.0, 0.0, 0.0, 0.28 * halo * a], max_w);
    }
    ui.text_scaled(fonts, text, x, y, size, scale, [1.0, 1.0, 1.0, a], max_w);
}

/// The ✕ on a search-history row. A row that exists in the YouTube account is deleted from it for
/// good, so the first press only arms it ("Delete?") and the second one deletes; a row kept only on
/// this computer goes at once. Pressing another row's ✕ moves the arm there. True: delete now.
fn confirm_forget(armed: &mut Option<String>, text: &str, in_account: bool) -> bool {
    if !in_account {
        return true;
    }
    let key = text.to_lowercase();
    if armed.as_deref() == Some(key.as_str()) {
        *armed = None;
        return true;
    }
    *armed = Some(key);
    false
}

/// Takes `text` out of the past searches, in any spelling of it.
pub(super) fn drop_search(list: &mut Vec<String>, text: &str) {
    let gone = rymplayer::api::folded(text.trim());
    list.retain(|s| rymplayer::api::folded(s.trim()) != gone);
}

/// Combines YouTube Music suggestions/history with local recent searches, deduped case-insensitively.
/// Returns `(text, is_history, forget_token)` with history entries first.
fn merge_search_items(suggestions: &[rymplayer::api::Suggestion], local: &[String], query: &str) -> Vec<(String, bool, Option<String>)> {
    let q = rymplayer::api::folded(query.trim());
    let mut out: Vec<(String, bool, Option<String>)> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    let mut push = |text: String, hist: bool, tok: Option<String>| {
        let key = rymplayer::api::folded(text.trim());
        if key.is_empty() || seen.iter().any(|s| s == &key) {
            return;
        }
        seen.push(key);
        out.push((text, hist, tok));
    };
    for s in local {
        if q.is_empty() || rymplayer::api::folded(s).contains(&q) {
            let same = rymplayer::api::folded(s.trim());
            let tok = suggestions.iter().find(|r| rymplayer::api::folded(r.text.trim()) == same).and_then(|r| r.forget.clone());
            push(s.clone(), true, tok);
        }
    }
    for s in suggestions {
        push(s.text.clone(), s.from_history(), s.forget.clone());
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn suggestion_links_keep_distinct_identities() {
        let item = |id: &str| super::Track {
            video_id: String::new(), title: String::new(), artist: String::new(),
            album: String::new(), duration: String::new(), thumb: None,
            album_id: None, artist_id: None, link: Some(rymplayer::api::Link::Album(id.into())),
        };
        assert_ne!(super::suggestion_key(&item("one")), super::suggestion_key(&item("two")));
        assert_eq!(super::suggestion_key(&item("one")), super::suggestion_key(&item("one")));
    }
    use super::{confirm_forget, drop_search, expanded_layout, merge_search_items};

    #[test]
    fn the_lyrics_size_setting_scales_both_lines() {
        use super::{fit_size, lyric_factor};
        assert_eq!(lyric_factor(25), 1.0, "RyM's default is the size the engine already drew");
        assert_eq!((lyric_factor(5), lyric_factor(255)), (14.0 / 25.0, 48.0 / 25.0), "Slint's limits");
        assert_eq!(fit_size(200.0, 1000.0, 1.5), 102.0);
        // A bigger setting never pushes the sung line past the room, nor under the resting one.
        assert_eq!(fit_size(1360.0, 1000.0, 1.5), 50.0);
    }

    #[test]
    fn deleting_a_search_takes_both_its_spellings() {
        let mut past = vec!["اغاني".to_string(), "Adele".to_string(), "أغاني".to_string()];
        drop_search(&mut past, "اغاني ");
        assert_eq!(past, ["Adele"]);
    }

    #[test]
    fn a_past_search_is_found_without_its_hamza() {
        assert_eq!(merge_search_items(&[], &["أغاني".to_string()], "اغا").len(), 1);
        // The two spellings are one search.
        assert_eq!(merge_search_items(&[], &["أغاني".to_string(), "اغاني".to_string()], "").len(), 1);
    }

    #[test]
    fn deleting_an_account_search_needs_a_second_press() {
        let mut armed = None;
        // A row that lives only on this computer goes at once.
        assert!(confirm_forget(&mut armed, "clairo", false));
        // An account row: the first press only arms it, the second deletes.
        assert!(!confirm_forget(&mut armed, "Arctic Monkeys", true));
        assert!(confirm_forget(&mut armed, "arctic monkeys", true));
        assert_eq!(armed, None);
        // Arming one row, then pressing another, deletes neither: it moves the arm.
        assert!(!confirm_forget(&mut armed, "a", true));
        assert!(!confirm_forget(&mut armed, "b", true));
        assert!(confirm_forget(&mut armed, "b", true));
    }

    #[test]
    fn merge_search_items_dedupes_history_and_suggestions() {
        let remote = vec![
            rymplayer::api::Suggestion { text: "Arctic Monkeys".into(), forget: Some("tok1".into()) },
            rymplayer::api::Suggestion { text: "arctic monkeys 505".into(), forget: None },
        ];
        let local = vec!["arctic monkeys".into(), "Clairo".into()];
        let items = merge_search_items(&remote, &local, "");
        assert_eq!(items.len(), 3);
        // Local history merges forget token from remote without duplicating.
        assert_eq!(items[0], ("arctic monkeys".into(), true, Some("tok1".into())));
        assert_eq!(items[1], ("Clairo".into(), true, None));
        assert_eq!(items[2], ("arctic monkeys 505".into(), false, None));
    }

    #[test]
    fn expanded_layout_fits_without_overlap_across_sizes() {
        for (sw, sh) in [(800.0, 500.0), (1100.0, 720.0), (1920.0, 1080.0), (2560.0, 1440.0)] {
            for ar in [false, true] {
                let y0 = 94.0;
                let exp_h = sh - 24.0 - y0;
                let lay = expanded_layout(sw, y0, exp_h, 1.0, ar);
                let seek_y = y0 + lay.pic_y + lay.side + 88.0;
                // Glided bar sits cleanly below the seek bar and above the quick action pills.
                assert!(lay.bar[1] > seek_y + 20.0, "bar overlaps seek on {sw}x{sh}");
                assert!(lay.bar[1] + lay.bar[3] <= sh - 20.0, "bar overflows bottom on {sw}x{sh}");
                assert!(lay.bar[0] >= 0.0 && lay.bar[0] + lay.bar[2] <= sw, "bar overflows width on {sw}x{sh}");
                assert!(lay.bar[2] >= 324.0, "bar too narrow for 6 controls on {sw}x{sh}");
            }
        }
    }

    #[test]
    fn lyrics_fit_the_room() {
        let fit_size = |w: f32, max: f32| super::fit_size(w, max, 1.0);
        assert_eq!(fit_size(400.0, 1000.0), 68.0, "a short line is full size");
        assert_eq!(fit_size(2000.0, 1000.0), 34.0, "twice too wide: half size, which is the floor");
        assert!((fit_size(1360.0, 1000.0) - 50.0).abs() < 0.01);
        assert_eq!(fit_size(0.0, 1000.0), 68.0, "an empty line doesn't divide by zero");
        assert_eq!(fit_size(5000.0, 1000.0), 34.0, "never under the floor");
    }

    #[test]
    fn lyric_lines_wrap_between_words_and_long_runs_between_letters() {
        // Every letter 10 wide, the space 5.
        let wrap = |t: &str| super::wrap(t, 100.0, 5.0, |w| w.chars().count() as f32 * 10.0);
        assert_eq!(wrap("chew you up and spit"), ["chew you up", "and spit"]);
        assert_eq!(wrap("あいうえおかきくけこさし"), ["あいうえおかきくけこ", "さし"]);
        assert!(wrap("  ").is_empty());
    }

    #[test]
    fn arabic_lines_start_from_the_right() {
        assert!(super::rtl("يا حبيبي"));
        assert!(super::rtl("♪ 2 مرات"));
        assert!(!super::rtl("Spoken for"));
        assert!(!super::rtl("..."));
    }
}
