//! The liquid glass layout: two floating capsules over a full-bleed canvas. The pages are on the
//! top one, the player is on the bottom one, and the page sits between them. The glass itself is
//! drawn by the shader (`self.pills` says where); this file lays out what is on it.

use super::*;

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

/// The size a lyrics line is drawn at: 68 points, smaller when it is too wide for `max_w`.
pub(super) fn fit_size(width_at_68: f32, max_w: f32) -> f32 {
    (68.0 * (max_w / width_at_68.max(1.0)).min(1.0)).max(34.0)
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
            self.now_expanded = false;
            *go = Some(Page::Songs);
            ui.focus = Some(SEARCH);
            ui.anchor = 0;
            ui.caret = self.query.len();
        }
        let pages = Page::pages(self.style);
        let tabs_x = top[0] + 6.0 * k + search_w + 2.0 * k;
        let item = (tw - 14.0 * k - search_w) / pages.len() as f32;
        // The queue and expanded Now-Playing are not tabs: hide the sliding inner capsule while shown.
        let shown = (!self.now_expanded).then(|| pages.iter().position(|p| *p == self.page)).flatten();
        if let Some(i) = shown {
            self.tab_x.step(i as f32, dt);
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
            ui.icon(icon, [x0, r[1] + (r[3] - ic) / 2.0, ic, ic], ink);
            ui.text(fonts, label, x0 + ic + 8.0 * k, r[1] + (r[3] - lh) / 2.0, 14.0, ink, item - ic - 14.0 * k);
            if ui.hovered(r) && ui.pressed {
                self.now_expanded = false;
                if self.page != page {
                    *go = Some(page);
                }
            }
        }

        // The bottom capsule: the buttons, the song in a darker card, then the extras.
        let (bw, bh) = ((800.0 * k).min(sw - 24.0 * k), 70.0 * k);
        let bar = [(sw - bw) / 2.0, sh - 26.0 * k - bh, bw, bh];
        ui.claim(bar);
        let white = |a: f32| [1.0, 1.0, 1.0, a];
        let cy = bar[1] + bh / 2.0;
        let button = |ui: &mut ui::Ui, cx: f32, size: f32, icon: &'static str, a: f32| {
            let b = [cx - 22.0 * k, cy - 22.0 * k, 44.0 * k, 44.0 * k];
            ui.claim(b);
            let hot = ui.hovered(b);
            if hot {
                ui.rect(b, 22.0 * k, white(if ui.down { 0.22 } else { 0.12 }));
            }
            ui.icon(icon, [cx - size / 2.0, cy - size / 2.0, size, size], white(a));
            hot && ui.pressed
        };
        let left = bar[0] + 44.0 * k;
        let play = if self.playing { icons::PAUSE } else { icons::PLAY };
        self.play_pop.step(0.0, dt);
        for (i, (cx, base_size, icon)) in [(left, 22.0, icons::PREVIOUS), (left + 52.0 * k, 28.0, play), (left + 104.0 * k, 22.0, icons::NEXT)].into_iter().enumerate() {
            let b = [cx - 22.0 * k, cy - 22.0 * k, 44.0 * k, 44.0 * k];
            let hot = ui.hovered(b);
            self.hover[i].step(if hot { 1.0 } else { 0.0 }, dt);
            let pop = if i == 1 { -0.22 * self.play_pop.x.clamp(-0.35, 1.0) } else { 0.0 };
            if i == 1 && self.play_pop.x.abs() > 0.02 {
                let ring_s = (40.0 + 18.0 * (1.0 - self.play_pop.x.clamp(0.0, 1.0))) * k;
                let ring_a = 0.35 * self.play_pop.x.clamp(0.0, 1.0);
                ui.border([cx - ring_s / 2.0, cy - ring_s / 2.0, ring_s, ring_s], ring_s / 2.0, 1.5 * k, white(ring_a));
            }
            let scale = (1.0 + 0.16 * self.hover[i].x.max(0.0) + pop).max(0.7);
            if button(ui, cx, base_size * k * scale, icon, 0.88 + 0.12 * self.hover[i].x.clamp(0.0, 1.0)) {
                *act = Some(i as u8);
            }
        }

        // Right: the microphone (karaoke), the queue, the volume.
        let right = bar[0] + bar[2] - 44.0 * k;
        let (vol_x, queue_x, mic_x) = (right, right - 50.0 * k, right - 100.0 * k);
        // The microphone shows the lyrics, and a second press goes back to the suggestions.
        if button(ui, mic_x, 22.0 * k, MIC, if self.page == Page::Playing { 1.0 } else { 0.7 }) {
            *go = Some(if self.page == Page::Playing { Page::Home } else { Page::Playing });
        }
        if button(ui, queue_x, 22.0 * k, icons::QUEUE, if self.page == Page::Queue { 1.0 } else { 0.7 }) {
            *go = Some(if self.page == Page::Queue { Page::Home } else { Page::Queue });
        }
        let vmax = self.vol_max();
        let volume = self.audio.as_ref().map_or(0.0, |a| a.volume() / vmax);
        let vol_icon = if volume <= 0.001 { icons::MUTE } else { icons::VOLUME };
        if button(ui, vol_x, 22.0 * k, vol_icon, 0.9) {
            self.vol_open = !self.vol_open;
        }
        // The volume slider floats above its icon while the pointer is on either or dragging.
        let pop = [vol_x - 140.0 * k, bar[1] - 54.0 * k, 168.0 * k, 42.0 * k];
        let zone = [pop[0] - 8.0 * k, pop[1] - 6.0 * k, pop[2] + 16.0 * k, bar[1] + 24.0 * k - pop[1]];
        if self.vol_open || ui.hovered(zone) || ui.is_active(VOLUME) {
            ui.claim(pop);
            ui.rect(pop, pop[3] / 2.0, [0.05, 0.055, 0.07, 0.82]);
            ui.border(pop, pop[3] / 2.0, 1.0 * k, white(0.16));
            let mut v = volume;
            if let Some(a) = &self.audio
                && ui.slider(VOLUME, [pop[0] + 16.0 * k, pop[1] + 8.0 * k, pop[2] - 32.0 * k, 26.0 * k], &mut v)
            {
                a.set_volume(v * vmax);
                self.title();
            }
            // A press outside both closes it.
            if self.vol_open && ui.pressed && !ui.is_active(VOLUME) && !ui.hovered(pop) && !ui.hovered([vol_x - 22.0 * k, cy - 22.0 * k, 44.0 * k, 44.0 * k]) {
                self.vol_open = false;
            }
        }

        // Centre: the song, in a recessed darker card.
        let card = [left + 104.0 * k + 34.0 * k, bar[1] + 8.0 * k, mic_x - 34.0 * k - (left + 104.0 * k + 34.0 * k), bh - 16.0 * k];
        if card[2] > 160.0 * k {
            ui.rect(card, 14.0 * k, [0.0, 0.0, 0.0, 0.32]);
            ui.border(card, 14.0 * k, 1.0 * k, white(0.09));
            let names = self.names();
            let now = &names[self.song % names.len()];
            let (artist, title) = now.split_once(" · ").unwrap_or(("", now));
            ui.picture([card[0] + 6.0 * k, card[1] + (card[3] - 44.0 * k) / 2.0 - 2.0 * k, 44.0 * k, 44.0 * k], 10.0 * k, [COVER as f32; 2]);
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
            // Clicking the cover or title/artist area (strictly above the seek bar) toggles Expanded Now-Playing.
            let expand_hit = [card[0], card[1], (heart[0] - card[0] - 4.0 * k).max(52.0 * k), card[3] - 18.0 * k];
            if ui.hovered(expand_hit) && ui.pressed {
                self.now_expanded = !self.now_expanded;
            }
            // Heart (Like) button with spring pop animation, beside Person (Artist) and ••• (More).
            ui.claim(heart);
            let h_hot = ui.hovered(heart);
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
                let hot = ui.hovered(b);
                if hot {
                    ui.rect(b, 14.0 * k, white(0.14));
                }
                ui.icon(icon, [b[0] + 5.0 * k, b[1] + 5.0 * k, 18.0 * k, 18.0 * k], white(if hot { 1.0 } else { 0.7 }));
                if hot && ui.pressed {
                    if i == 0 {
                        self.now_expanded = false;
                        if let Some(t) = self.tracks.get(self.song).cloned() {
                            self.open_artist(t);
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
            if ui.drag_bar(SEEK_BAR, hit, line[0], line[2], &mut done) {
                self.seek_to(done);
            }
            ui.rect(line, 1.5 * k, white(0.2));
            ui.rect([line[0], line[1], line[2] * done, line[3]], 1.5 * k, white(0.92));
            self.pill_progress_w = line[2];
        }
        self.pills = [top, bar, inner];

        // The page's room, between the capsules, with air round it.
        let y0 = top[1] + th + 14.0 * k;
        [0.0, y0, sw, (bar[1] - 14.0 * k - y0).max(0.0)]
    }

    /// Expanded Now-Playing split view opened by clicking the bottom pill's song card:
    /// Big square cover + song info & controls on one side, Algorithm Suggestions on the other
    /// (Right in English, Left in Arabic).
    pub(super) fn pill_now_expanded(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, sw: f32, ah: f32, k: f32) {
        let ar = self.config.arabic;
        let pad = 40.0 * k;
        let gap = 36.0 * k;
        let max_w = (sw - 2.0 * pad).min(1120.0 * k);
        let x0 = (sw - max_w) / 2.0;
        let left_w = (max_w - gap) * 0.48;
        let right_w = (max_w - gap) * 0.52;
        let (cover_x, cover_w, sug_x, sug_w) = if ar {
            (x0 + right_w + gap, left_w, x0, right_w)
        } else {
            (x0, left_w, x0 + left_w + gap, right_w)
        };

        // 1. Big Album Cover + Song Info + Quick Controls (cover smoothly scales with expand_anim).
        let zoom = 0.82 + 0.18 * self.expand_anim.x.clamp(0.0, 1.08);
        let side = ((ah * 0.62).min(cover_w - 16.0 * k).clamp(160.0 * k, 360.0 * k)) * zoom;
        let pic_x = cover_x + (cover_w - side) / 2.0;
        let pic_y = ((ah - side - 120.0 * k) / 2.0).max(16.0 * k);
        ui.picture([pic_x, pic_y, side, side], 24.0 * k, [COVER as f32; 2]);
        ui.border([pic_x, pic_y, side, side], 24.0 * k, 1.0 * k, [1.0, 1.0, 1.0, 0.18]);

        let names = self.names();
        let now = &names[self.song % names.len()];
        let (artist, title) = now.split_once(" · ").unwrap_or(("", now));
        let tw = ui.measure(fonts, title, 26.0)[0].min(cover_w);
        ui.text(fonts, title, cover_x + (cover_w - tw) / 2.0, pic_y + side + 18.0 * k, 26.0, [1.0; 4], cover_w);
        if !artist.is_empty() {
            let aw = ui.measure(fonts, artist, 16.0)[0].min(cover_w);
            ui.text(fonts, artist, cover_x + (cover_w - aw) / 2.0, pic_y + side + 54.0 * k, 16.0, [1.0, 1.0, 1.0, 0.7], cover_w);
        }

        // Quick action pills below the title.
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
        let by = pic_y + side + 86.0 * k;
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
                3 => if let Some(t) = cur.clone() { self.start_radio(t); },
                _ => {}
            }
        }

        // 2. Algorithm Suggestions panel (Right in English, Left in Arabic).
        let panel_y = 14.0 * k;
        let panel_h = (ah - 28.0 * k).max(160.0 * k);
        ui.rect([sug_x, panel_y, sug_w, panel_h], 22.0 * k, [1.0, 1.0, 1.0, 0.06]);
        ui.border([sug_x, panel_y, sug_w, panel_h], 22.0 * k, 1.0 * k, [1.0, 1.0, 1.0, 0.12]);
        let hdr = if ar { "مقترحات الخوارزمية" } else { "Recommended for you" };
        ui.text(fonts, hdr, sug_x + 20.0 * k, panel_y + 16.0 * k, 19.0, [1.0; 4], sug_w - 76.0 * k);
        if ui.button(fonts, [sug_x + sug_w - 44.0 * k, panel_y + 12.0 * k, 32.0 * k, 28.0 * k], "✕") {
            self.now_expanded = false;
        }

        // Gather suggested tracks from Home algorithm rows (RaM points / AI Picks / Up Next) + current list.
        let mut picks: Vec<Track> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        if let Some(cur_t) = &cur {
            seen.insert(cur_t.video_id.clone());
        }
        for row in self.home_rows().0 {
            for c in row.cards {
                if let Some(t) = c.track
                    && seen.insert(t.video_id.clone())
                {
                    picks.push(t);
                }
            }
        }
        for t in &self.tracks {
            if seen.insert(t.video_id.clone()) {
                picks.push(t.clone());
            }
        }

        let list_y = panel_y + 54.0 * k;
        let list_h = (panel_h - 66.0 * k).max(40.0 * k);
        let row_h = 56.0 * k;
        let max_rows = (list_h / row_h).floor().max(1.0) as usize;
        let mut picked_track: Option<Track> = None;
        for (i, t) in picks.iter().take(max_rows).enumerate() {
            let ry = list_y + i as f32 * row_h;
            let rr = [sug_x + 12.0 * k, ry, sug_w - 24.0 * k, row_h - 4.0 * k];
            ui.claim(rr);
            let hot = ui.hovered(rr);
            if hot {
                ui.rect(rr, 12.0 * k, [1.0, 1.0, 1.0, 0.12]);
            }
            let art = [rr[0] + 6.0 * k, ry + 6.0 * k, 40.0 * k, 40.0 * k];
            if ui.has_thumb(&t.video_id) {
                ui.thumb(art, 8.0 * k, &t.video_id);
            } else {
                ui.rect(art, 8.0 * k, [1.0, 1.0, 1.0, 0.08]);
                if t.thumb.is_some() && self.thumbs_asked.insert(t.video_id.clone()) {
                    let tc = t.clone();
                    self.ask(async move { Got::Thumb(tc.video_id.clone(), small_cover(&tc).await) });
                }
            }
            let tx = art[0] + 50.0 * k;
            let tw2 = (rr[0] + rr[2] - tx - 10.0 * k).max(40.0 * k);
            ui.text(fonts, &t.title, tx, ry + 8.0 * k, 14.0, [1.0; 4], tw2);
            ui.text(fonts, &t.artist, tx, ry + 28.0 * k, 12.0, [1.0, 1.0, 1.0, 0.62], tw2);
            if hot && ui.pressed {
                picked_track = Some(t.clone());
            }
        }
        if let Some(t) = picked_track {
            if let Some(idx) = self.tracks.iter().position(|x| x.video_id == t.video_id) {
                self.playing = true;
                self.skip(idx as isize - self.song as isize);
            } else {
                self.tracks.insert(0, t);
                self.playing = true;
                self.skip(-(self.song as isize));
            }
        }
    }

    /// The lyrics page: the lines scroll on a spring, so the next one glides to the middle while
    /// the one before it shrinks and fades. The line in the middle is big and glows; with no
    /// lyrics, the song's name. A small button below switches the lyrics source.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn pill_lyrics(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, sw: f32, ah: f32, k: f32, dt: f32) {
        let ar = self.config.arabic;
        let names = self.names();
        let now_name = &names[self.song % names.len()];
        let (artist, title) = now_name.split_once(" · ").unwrap_or(("", now_name));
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
        self.lyric_pos.step(target, dt);
        let max_w = sw - 140.0 * k;
        let mid = ah * 0.46;
        let centred = |ui: &mut ui::Ui, fonts: &mut FontSystem, text: &str, y: f32, size: f32, a: f32| -> f32 {
            let [w, h] = ui.measure(fonts, text, size);
            ui.text(fonts, text, ((sw - w) / 2.0).max(16.0 * k), y, size, [1.0, 1.0, 1.0, a], sw - 32.0 * k);
            h
        };
        if let Some(i) = now {
            let first = i.saturating_sub(2);
            let last = (i + 2).min(self.lyrics.len() - 1);
            for j in first..=last {
                let d = j as f32 - self.lyric_pos.x;
                if d.abs() > 2.2 {
                    continue;
                }
                // 1 on the line being sung, 0 a line away: size, brightness and glow follow it.
                let w = (1.0 - d.abs()).clamp(0.0, 1.0);
                let text = self.lyrics[j].1.clone();
                let big = fit_size(ui.measure(fonts, &text, 68.0)[0], max_w);
                // The size moves in steps of two points, so the glyph atlas isn't filled by every frame.
                let size = ((26.0 + (big - 26.0) * w) / 2.0).round() * 2.0;
                let [tw, th] = ui.measure(fonts, &text, size);
                let y = mid + d * 92.0 * k - th / 2.0;
                let x = ((sw - tw) / 2.0).max(16.0 * k);
                let a = (0.2 + 0.8 * w) * (2.2 - d.abs()).clamp(0.0, 1.0);
                if w > 0.2 {
                    glow(ui, fonts, &text, x, y, size, k, a, w * w, max_w);
                } else {
                    ui.text(fonts, &text, x, y, size, [1.0, 1.0, 1.0, a], max_w);
                }
                if j == i && w > 0.5 && self.config.romaji && self.romaji.len() == self.lyrics.len() && !self.romaji[i].is_empty() {
                    let rom = self.romaji[i].clone();
                    centred(ui, fonts, &rom, y + th + 10.0 * k, 22.0, 0.6 * w);
                }
            }
        } else {
            // No line yet (or no lyrics): the song's name, big, with the same glow.
            let size = fit_size(ui.measure(fonts, title, 68.0)[0], max_w).min(56.0);
            let [w, h] = ui.measure(fonts, title, size);
            glow(ui, fonts, title, (sw - w) / 2.0, mid - h, size, k, 1.0, 1.0, max_w);
            centred(ui, fonts, artist, mid + 8.0 * k, 22.0, 0.6);
            if self.lyrics.is_empty() {
                centred(ui, fonts, if ar { "ماكو كلمات متزامنة لهالأغنية" } else { "No synced lyrics for this song" }, mid + 56.0 * k, 16.0, 0.4);
            }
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

/// White text with a soft halo: the same line drawn faintly round it (as strong as `halo`, 0 to
/// 1), then once crisp at alpha `a`.
#[allow(clippy::too_many_arguments)]
fn glow(ui: &mut ui::Ui, fonts: &mut FontSystem, text: &str, x: f32, y: f32, size: f32, k: f32, a: f32, halo: f32, max_w: f32) {
    for (ring, radius, alpha) in [(8, 3.0, 0.07), (8, 7.0, 0.045), (8, 12.0, 0.025)] {
        for i in 0..ring {
            let t = i as f32 / ring as f32 * std::f32::consts::TAU;
            ui.text(fonts, text, x + t.cos() * radius * k, y + t.sin() * radius * k, size, [1.0, 1.0, 1.0, alpha * halo * a], max_w);
        }
    }
    ui.text(fonts, text, x, y, size, [1.0, 1.0, 1.0, a], max_w);
}

#[cfg(test)]
mod tests {
    use super::fit_size;

    #[test]
    fn lyrics_fit_the_room() {
        assert_eq!(fit_size(400.0, 1000.0), 68.0, "a short line is full size");
        assert_eq!(fit_size(2000.0, 1000.0), 34.0, "twice too wide: half size, which is the floor");
        assert!((fit_size(1360.0, 1000.0) - 50.0).abs() < 0.01);
        assert_eq!(fit_size(0.0, 1000.0), 68.0, "an empty line doesn't divide by zero");
        assert_eq!(fit_size(5000.0, 1000.0), 34.0, "never under the floor");
    }
}
