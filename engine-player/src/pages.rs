//! Building each page of the UI.
use super::*;

impl App {
    /// The UI for this frame: the toolbar and page tabs over everything, and the page's
    /// content under the glass.
    pub(super) fn build_ui(&mut self, sw: f32, sh: f32, k: f32, dt: f32) {
        self.under = None;
        let (Some(mut ui), Some(mut font_system)) = (self.ui.take(), self.fonts.take()) else { return };
        ui.begin(k);
        if self.page != Page::Settings {
            self.leave_ai(&mut ui);
        }
        self.look = self.look_now();
        self.move_look(dt);
        // The painted theme's background pattern, sent to the card only when the theme changes.
        let painted = self.look.bg.and_then(|_| look::theme(&self.config, self.light_mode));
        if let Some(g) = self.gpu.as_mut().filter(|_| painted != self.pattern_of) {
            let tile = painted.as_ref().and_then(|t| t.tile());
            g.glass.set_pattern(&g.device, &g.queue, tile.as_ref().map(|(w, h, px)| (*w, *h, px.as_slice())));
            self.pattern_of = painted;
        }
        let srgb = self.gpu.as_ref().is_some_and(|g| g.config.format.is_srgb());
        let lit = |c: [f32; 3]| look::linear(c, srgb);
        ui.light = self.look.light;
        ui.colors = self.look.colors.map(|c| ui::Colors { text: lit(c.text), dim: lit(c.dim), raised: lit(c.raised) });
        // A theme's accent is a colour of its own too; without one it is the cover's, as before.
        ui.accent = if ui.colors.is_some() { self.look.accent.map(lit) } else { self.look.accent };
        ui.round = self.look.round.unwrap_or(1.0);
        ui.muted = self.look.muted;
        ui.frame = self.look.cover_border.then(|| lit(self.tint.map(|v| v as f32 / 255.0)));
        SNAP.set(self.look.nier);
        ui.invert = ui.colors.filter(|_| self.look.nier).map(|c| [c.text, c.raised]);
        ui.set_font(if self.look.nier { look::nier_font(&font_system) } else { "Segoe UI" });
        // A menu opened by this frame's click (the ••• button) must not be closed by that same click.
        let menu_before = self.menu.is_some();
        // The mini player draws no menu, so one left open must not freeze it.
        ui.modal = menu_before && !self.mini_mode;
        let fonts = &mut font_system;
        let top = self.bar_height(k);
        let (y, h, gap) = (top + 14.0 * k, 34.0 * k, 10.0 * k);
        let mut go = None;
        let entered;
        let (mut act, mut shelf) = (None, None);
        let (mut page_w, mut page_h) = (sw, sh);
        self.content_off = [0.0, 0.0];
        self.page_rect = [0.0, 0.0, sw, sh];
        if self.mini_mode {
            let mut expand = false;
            self.mini_player_ui(&mut ui, fonts, sw, sh, k, &mut act, &mut expand);
            let atlas_full = ui.atlas_full;
            ui.consumed();
            self.ui = Some(ui);
            self.fonts = Some(font_system);
            if expand {
                self.toggle_mini_mode();
            }
            match act {
                Some(0) => self.skip(-1),
                Some(1) => self.toggle(),
                Some(2) => self.next(),
                Some(3) => if let Some(t) = self.tracks.get(self.song).cloned() { self.toggle_like(t); },
                _ => {}
            }
            self.next_frame(atlas_full);
            return;
        }
        // Step expand & search springs BEFORE pill_shell so capsules and popovers stay in lockstep.
        let exp_target = if self.pill_mode() && self.now_expanded { 1.0 } else { 0.0 };
        self.expand_anim.step_smooth(exp_target, dt);
        let search_target = if self.pill_mode() && self.search_open { 1.0 } else { 0.0 };
        self.search_anim.step_smooth(search_target, dt);
        let search_was_open = self.search_open;
        if let Some(r) = self.roles() {
            let card = self.expressive_shell(&mut ui, fonts, &r, sw, sh, k, &mut go, &mut shelf, &mut act);
            entered = card.1;
            let c = card.0;
            // The page's card, under the page (and under the glass layer, which is off here).
            ui.layer = ui::CONTENT;
            ui.rect(c, 28.0 * k, rgba(r.surface_container, self.panel_alpha()));
            self.content_off = [c[0], c[1]];
            self.page_rect = c;
            (page_w, page_h) = (c[2], c[1] + c[3]);
            ui.layer = ui::OVER;
        } else if self.pill_mode() {
            let room = self.pill_shell(&mut ui, fonts, sw, sh, k, dt, &mut go, &mut act);
            entered = self.pill_search_popover(&mut ui, fonts, sw, k, !search_was_open && self.search_open, &mut go);
            // The pages sit in the middle, centred; lyrics, Home, Expanded Now-Playing, and Grid view use the whole width.
            let x = if self.now_expanded || matches!(self.page, Page::Playing | Page::Home) || (self.page == Page::Songs && self.grid_view && self.playlists.is_empty()) {
                0.0
            } else {
                ((sw - 680.0 * k) / 2.0).max(0.0)
            };
            self.content_off = [x, room[1]];
            self.page_rect = room;
            (page_w, page_h) = (room[2], room[1] + room[3]);
            ui.layer = ui::OVER;
        } else {
        // Page tabs, top left.
        let mut x = 16.0 * k;
        let ar = self.config.arabic;
        for page in Page::ALL {
            let lbl = page.label(ar);
            let w = ui.measure(fonts, lbl, 15.0)[0] + 28.0 * k;
            if self.page == page {
                ui.chosen([x, y, w, h], self.round(h), self.picked(0.16));
            }
            if ui.button(fonts, [x, y, w, h], lbl) && self.page != page {
                go = Some(page);
            }
            x += w + gap;
        }
        let tabs_end = x;
        self.content_off = [0.0, top];
        self.page_rect = [0.0, top, sw, sh - top];

        // Search and volume, top right.
        let mut x = sw - 16.0 * k - 140.0 * k;
        let vmax = self.vol_max();
        if let Some(a) = &self.audio {
            let mut v = a.volume() / vmax;
            if ui.slider(VOLUME, [x, y, 140.0 * k, h], &mut v) {
                a.set_volume(v * vmax);
                self.title();
            }
        }
        let field_w = (x - gap - tabs_end - gap).clamp(120.0 * k, 280.0 * k);
        x -= field_w + gap;
        let search_hint = if ar { "ابحث بيوتيوب ميوزك…" } else { "Search YouTube Music…" };
        entered = ui.field(fonts, SEARCH, [x, y, field_w, h], &mut self.query, search_hint);
        }

        // Smoothly glide all page scroll positions toward their wheel/keyboard targets.
        let scroll_moving = smooth_approach(&mut self.scroll, self.scroll_to, 18.0, dt)
            | smooth_approach(&mut self.home_scroll, self.home_scroll_to, 18.0, dt)
            | smooth_approach(&mut self.settings_scroll, self.settings_scroll_to, 18.0, dt);

        // Subtle, shake-free vertical page glide (critically damped: zero overshoot/wobble).
        self.page_in.step_smooth(0.0, dt);
        self.list_in = (self.list_in + dt.min(0.05)).min(ENTRANCE);
        ui.layer = ui::CONTENT;
        ui.shift = [self.content_off[0], self.content_off[1] + self.page_in.x * 12.0 * k];
        ui.fade = (1.0 - self.page_in.x * 0.6).clamp(0.0, 1.0);
        ui.clip = Some(self.page_rect);
        if self.roles().is_some() && !matches!(self.page, Page::Playing | Page::Home) {
            if self.page != Page::Songs || self.view_title.is_none() {
                ui.text(fonts, self.page.label(self.config.arabic), 48.0 * k, 26.0 * k, 40.0, [1.0; 4], page_w - 96.0 * k);
            }
            // Settings and the queue scroll under the title: cut them off below it.
            if matches!(self.page, Page::Settings | Page::Queue) {
                let [x, y, w, h] = self.page_rect;
                let below = self.content_off[1] + 80.0 * k;
                ui.clip = Some([x, below, w, y + h - below]);
            }
        }
        let show_expanded = self.pill_mode() && (self.now_expanded || self.expand_anim.x > 0.02);
        if show_expanded {
            ui.shift = [0.0, self.content_off[1] + (1.0 - self.expand_anim.x) * 32.0 * k];
            ui.fade = self.expand_anim.x.clamp(0.0, 1.0);
            self.pill_now_expanded(&mut ui, fonts, page_w, page_h - self.content_off[1], k, dt);
        } else {
            match self.page {
                Page::Home => self.home_page(&mut ui, fonts, k),
                Page::Songs => self.songs_page(&mut ui, fonts, page_h - self.content_off[1], k),
                Page::Playing if self.pill_mode() => self.pill_lyrics(&mut ui, fonts, page_w, page_h - self.content_off[1], k, dt),
                Page::Playing => self.playing_page(&mut ui, fonts, page_w, page_h - self.content_off[1], k),
                Page::Queue => self.queue_page(&mut ui, fonts, k),
                Page::Settings => self.settings_page(&mut ui, fonts, page_w, page_h - self.content_off[1], k),
            }
        }
        (ui.shift, ui.clip, ui.fade) = ([0.0, 0.0], None, 1.0);

        // Flying cover art overlay: glides from clicked song card/row straight into the bottom bar cover.
        let mut landed = false;
        if let Some(fly) = &mut self.cover_fly {
            fly.t.step_smooth(1.0, dt);
            let target = if self.bar_cover_rect[2] > 4.0 {
                self.bar_cover_rect
            } else {
                [(sw - 44.0 * k) / 2.0, sh - 80.0 * k, 44.0 * k, 44.0 * k]
            };
            let to_r = if self.now_expanded { 24.0 * k } else { 10.0 * k };
            let (rect, rad, alpha) = eval_cover_fly(fly.from, target, fly.from_r, to_r, fly.t.x, k);
            if alpha > 0.01 {
                let prev_layer = ui.layer;
                let prev_fade = ui.fade;
                ui.layer = ui::OVER;
                ui.fade = alpha;
                let lift = (1.0 - fly.t.x.clamp(0.0, 1.0)) * 8.0 * k;
                ui.rect([rect[0] - 2.0 * k, rect[1] + lift + 2.0 * k, rect[2] + 4.0 * k, rect[3] + 4.0 * k], rad + 2.0 * k, [0.0, 0.0, 0.0, 0.28 * (1.0 - 0.5 * fly.t.x.clamp(0.0, 1.0))]);
                if ui.has_thumb(&fly.thumb_id) {
                    ui.thumb(rect, rad, &fly.thumb_id);
                } else {
                    ui.picture(rect, rad, [COVER as f32; 2]);
                }
                ui.border(rect, rad, 1.5 * k, [1.0, 1.0, 1.0, 0.42]);
                ui.layer = prev_layer;
                ui.fade = prev_fade;
            }
            if fly.t.x >= 0.985 {
                landed = true;
            }
        }
        if landed {
            self.cover_fly = None;
            self.cover_pop = Spring { x: 1.0, v: 3.5 };
        }

        self.window_bar(&mut ui, fonts, sw, k);

        if self.config.perf_badge {
            ui.layer = ui::OVER;
            let [tw, th] = ui.measure(fonts, &self.perf.text, 12.0);
            let r = [8.0 * k, sh - th - 16.0 * k, tw + 16.0 * k, th + 8.0 * k];
            ui.rect(r, 6.0 * k, [0.0, 0.0, 0.0, 0.6]);
            ui.text(fonts, &self.perf.text, r[0] + 8.0 * k, r[1] + 4.0 * k, 12.0, [1.0; 4], f32::MAX);
        }

        // Brief status toast at top center.
        if let Some((msg, at)) = &self.status {
            if at.elapsed().as_secs_f32() < 3.5 {
                ui.layer = ui::OVER;
                let [tw, th] = ui.measure(fonts, msg, 15.0);
                let bw = tw + 28.0 * k;
                let bh = th + 16.0 * k;
                let bx = (sw - bw) / 2.0;
                let by = self.bar_height(k).max(8.0 * k) + 8.0 * k;
                ui.rect([bx, by, bw, bh], bh / 2.0, [0.08, 0.08, 0.11, 0.92]);
                ui.border([bx, by, bw, bh], bh / 2.0, 1.0 * k, [1.0, 1.0, 1.0, 0.2]);
                ui.text(fonts, msg, bx + 14.0 * k, by + 8.0 * k, 15.0, [1.0; 4], f32::MAX);
            } else {
                self.status = None;
            }
        }

        self.phones_card(&mut ui, fonts, sw, sh, k);
        self.peer_card(&mut ui, fonts, sw, sh, k);
        self.close_card(&mut ui, fonts, sw, sh, k);

        // Popup context menu on top of everything.
        let mut menu_act = None;
        if let Some((pos, row)) = self.menu {
            ui.layer = ui::OVER;
            let ar = self.config.arabic;
            let liked = self.tracks.get(row).or(self.loose.as_ref()).is_some_and(|t| self.likes.contains(&t.video_id));
            let like_label = match (liked, ar) {
                (true, true) => "إلغاء الإعجاب",
                (false, true) => "إعجاب ♥",
                (true, false) => "Unlike",
                (false, false) => "Like ♥",
            };
            let items = if ar {
                ["تشغيل الآن", "تشغيل تالي (انتظار)", "بدء راديو 📻", like_label, "مشاهدة الفيديو 🎬", "صفحة الفنان", "صفحة الألبوم", "تنزيل للأوفلاين", "نسخ الاسم", "نسخ رابط الأغنية", "اقترح أكثر 👍", "لا تقترح 👎"]
            } else {
                ["Play now", "Play next (Queue)", "Start Radio 📻", like_label, "Watch Video 🎬", "Artist page", "Album page", "Download offline", "Copy title", "Copy link", "Recommend more 👍", "Don't recommend 👎"]
            };
            let picked = ui.menu(fonts, pos, [sw, sh], &items, self.style == 0 && !self.mini_mode);
            if !menu_before {
                // Just opened: it stays until a later click or Escape.
            } else if let Some(choice) = picked {
                menu_act = Some((choice, row));
                self.menu = None;
            } else if ui.pressed {
                self.menu = None;
            }
        }
        let atlas_full = ui.atlas_full;
        ui.consumed();
        self.ui = Some(ui);
        self.fonts = Some(font_system);
        self.right_click = false;
        if let Some((choice, row)) = menu_act
            && let Some(row) = self.menu_row(row)
        {
            match choice {
                0 => self.activate_row(row),
                1 => {
                    self.queue.push(row);
                    self.title();
                }
                2 => {
                    if let Some(t) = self.tracks.get(row).cloned() {
                        self.start_radio(t, false);
                    }
                }
                3 => {
                    if let Some(t) = self.tracks.get(row).cloned() {
                        self.toggle_like(t);
                    }
                }
                4 => {
                    if let Some(t) = self.tracks.get(row).cloned() {
                        self.watch_video(t);
                    }
                }
                5 => {
                    if let Some(t) = self.tracks.get(row).cloned() {
                        self.set_page(Page::Songs);
                        self.open_artist(t.artist, t.artist_id);
                    }
                }
                6 => {
                    if let Some(t) = self.tracks.get(row).cloned() {
                        if let Some(aid) = t.album_id {
                            let label = if t.album.is_empty() { t.title } else { t.album };
                            self.set_page(Page::Songs);
                            self.open_album(label, aid);
                        } else {
                            self.toast(if self.config.arabic { "ماكو معرّف ألبوم لهالأغنية" } else { "This song has no album id" });
                        }
                    }
                }
                7 => {
                    if let Some(t) = self.tracks.get(row).cloned() {
                        self.download_track(t);
                    }
                }
                8 => {
                    let names = self.names();
                    if let Some(name) = names.get(row) {
                        ui::copy_text(name);
                        self.toast(if self.config.arabic { "اننسخ الاسم" } else { "Title copied" });
                    }
                }
                9 => {
                    if let Some(t) = self.tracks.get(row) {
                        let url = format!("https://music.youtube.com/watch?v={}", t.video_id);
                        ui::copy_text(&url);
                        self.toast(if self.config.arabic { "اننسخ رابط الأغنية 🔗" } else { "Link copied 🔗" });
                    }
                }
                10 | 11 => {
                    if let Some(t) = self.tracks.get(row).cloned() {
                        if choice == 10 {
                            self.rt.spawn_blocking(move || rymplayer::ram_points::recommend_more(&t));
                            let msg = self.tr("راح نقترح أكثر مثلها", "Will recommend more like it").to_string();
                            self.toast(msg);
                        } else {
                            self.rt.spawn_blocking(move || rymplayer::ram_points::dont_recommend(&t));
                            let msg = self.tr("ما راح نقترحها", "Won't recommend it").to_string();
                            self.toast(msg);
                        }
                    }
                }
                _ => {}
            }
        }
        match act {
            Some(0) => self.skip(-1),
            Some(1) => self.toggle(),
            Some(2) => self.next(),
            Some(3) => {
                if let Some(t) = self.tracks.get(self.song).cloned() {
                    self.toggle_like(t);
                }
            }
            Some(4) => {
                self.shuffle = !self.shuffle;
                let msg = if self.shuffle { self.tr("الخلط: شغال", "Shuffle: On") } else { self.tr("الخلط: طافي", "Shuffle: Off") }.to_string();
                self.toast(msg);
            }
            Some(5) => {
                self.repeat = self.repeat.next();
                let lbl = self.repeat.label(self.config.arabic);
                self.toast(lbl);
            }
            Some(6) => {
                if let Some(t) = self.tracks.get(self.song).cloned() {
                    self.download_track(t);
                }
            }
            Some(7) => self.toggle_karaoke(),
            _ => {}
        }
        if let Some(s) = shelf {
            self.open_shelf(s);
        }
        if let Some(page) = go {
            self.set_page(page);
        }
        if entered {
            self.page = Page::Songs;
            self.search();
        }
        if self.config_moved && !self.ui.as_ref().is_some_and(|u| u.down) {
            self.config_moved = false;
            self.save_config();
        }
        if self.theme_moved && !self.ui.as_ref().is_some_and(|u| u.down) {
            self.theme_moved = false;
            self.save_theme();
        }
        let vol_moving = self.vol_anim.v.abs() > 0.01 || (self.vol_anim.x > 0.002 && self.vol_anim.x < 0.998);
        let pill_anim = self.pill_mode()
            && (tab_moving(self.style, self.page, &self.tab_x)
                || self.expand_anim.moving(exp_target)
                || self.search_anim.moving(search_target)
                || vol_moving
                || self.play_pop.moving(0.0)
                || self.like_pop.moving(0.0)
                || self.cover_pop.moving(0.0)
                || self.hover.iter().any(|h| h.v.abs() > 0.01)
                || (self.now_expanded && self.panel_lyrics && (self.panel_lyric_target - self.panel_lyric_scroll).abs() > 0.25)
                || (self.page == Page::Playing && self.lyric_pos.moving(self.lyric_line.map_or(0.0, |l| l as f32))));
        self.next_frame(self.page_in.moving(0.0) || self.list_in < ENTRANCE || self.cover_fly.is_some() || scroll_moving || atlas_full || pill_anim || self.loading);
    }

    /// Asks for the next frame while something is `moving` or it rains; rain alone sets a slower pace.
    /// Schedules `self.due` instead of posting an immediate redundant `WM_PAINT` before `last + gap`.
    pub(super) fn next_frame(&mut self, moving: bool) {
        let Some(g) = &self.gpu else { return };
        let raining = rains(self.rain_on, self.style, self.rain_amount, self.drops.wet()) && g.window.is_minimized() != Some(true);
        // A held button (a drag) counts as movement too.
        self.rain_only = raining && !moving && !self.ui.as_ref().is_some_and(|u| u.down);
        if moving || raining {
            let gap = frame_gap(self.gap, self.rain_only, g.window.has_focus(), self.fps_limit);
            let target = self.slot + gap;
            if self.bench.is_some() || Instant::now() >= target {
                g.window.request_redraw();
            } else {
                self.due = Some(target);
            }
        }
    }

    /// Compact always-on-top mini-player widget UI (`Ctrl+M`).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn mini_player_ui(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, sw: f32, sh: f32, k: f32, act: &mut Option<u8>, expand: &mut bool) {
        ui.layer = ui::OVER;
        let pad = 10.0 * k;
        let card = [pad, pad, sw - 2.0 * pad, sh - 2.0 * pad];
        ui.rect(card, 18.0 * k, [0.09, 0.09, 0.12, 0.88]);
        ui.border(card, 18.0 * k, 1.0 * k, [1.0, 1.0, 1.0, 0.16]);
        let pic_s = (card[3] - 28.0 * k).clamp(48.0 * k, 88.0 * k);
        ui.picture([card[0] + 10.0 * k, card[1] + 10.0 * k, pic_s, pic_s], 12.0 * k, [COVER as f32; 2]);
        let tx = card[0] + pic_s + 22.0 * k;
        let tw = (card[0] + card[2] - tx - 78.0 * k).max(60.0 * k);
        let (artist, title) = &self.now_parts();
        ui.text(fonts, title, tx, card[1] + 12.0 * k, 16.0, [1.0; 4], tw);
        ui.text(fonts, artist, tx, card[1] + 36.0 * k, 13.0, [1.0, 1.0, 1.0, 0.68], tw);
        if ui.button(fonts, [card[0] + card[2] - 38.0 * k, card[1] + 8.0 * k, 30.0 * k, 28.0 * k], "↗") {
            *expand = true;
        }
        if ui.button(fonts, [card[0] + card[2] - 72.0 * k, card[1] + 8.0 * k, 30.0 * k, 28.0 * k], "×") {
            self.close_requested();
        }
        // Compact controls: Prev, Play/Pause, Next, Like.
        let liked = self.tracks.get(self.song).is_some_and(|t| self.likes.contains(&t.video_id));
        let by = card[1] + 62.0 * k;
        let items = [
            (0u8, icons::PREVIOUS),
            (1u8, if self.playing { icons::PAUSE } else { icons::PLAY }),
            (2u8, icons::NEXT),
            (3u8, if liked { icons::LIKED } else { icons::HEART_OUTLINE }),
        ];
        for (idx, (code, icon)) in items.into_iter().enumerate() {
            let b = [tx + idx as f32 * 40.0 * k, by, 34.0 * k, 30.0 * k];
            ui.claim(b);
            if ui.hovered(b) {
                ui.rect(b, 10.0 * k, [1.0, 1.0, 1.0, 0.16]);
            }
            ui.icon(icon, [b[0] + 8.0 * k, b[1] + 6.0 * k, 18.0 * k, 18.0 * k], [1.0; 4]);
            if ui.hovered(b) && ui.pressed {
                *act = Some(code);
            }
        }
        // Seek bar along bottom edge.
        let bar = [card[0] + 12.0 * k, card[1] + card[3] - 12.0 * k, card[2] - 24.0 * k, 4.0 * k];
        let hit = [bar[0] - 6.0 * k, bar[1] - 8.0 * k, bar[2] + 12.0 * k, 18.0 * k];
        let mut done = (self.at / self.length()).clamp(0.0, 1.0);
        if ui.drag_bar(SEEK_BAR, hit, bar[0], bar[2], &mut done) {
            self.seek_to(done);
        }
        self.progress(ui, bar, done, [1.0, 1.0, 1.0, 0.2], None);
    }

    /// The songs, one row each: the one playing lit, the one under the pointer a little.
    /// Plays song `i` of `row`, which becomes the list: the page's other cards are what comes next.
    pub(super) fn play_from(&mut self, row: Vec<Track>, i: usize) {
        if i >= row.len() {
            return;
        }
        self.page_origin = None;
        self.page_interrupted_shelf = false;
        self.shelf_pending = false;
        self.page_requests += 1;
        let from = self.tracks.get(self.song).cloned();
        let length = self.length();
        self.tracks = row;
        self.queue.clear();
        self.view_title = None;
        self.playlists.clear();
        self.reset_scroll();
        self.song = i;
        self.playing = true;
        self.leave(from, length, 0);
    }

    /// The Home page (expressive): the week's listening, then rows of cards, as RyM keeps them.
    pub(super) fn home_page(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, k: f32) {
        if self.first_run() {
            return self.welcome_page(ui, fonts, k);
        }
        if self.history.is_some() {
            return self.history_page(ui, fonts, k);
        }
        // Expressive uses the cover's Material colours; liquid glass draws white on clear glass.
        let glass = self.style != EXPRESSIVE;
        let mut r = self.roles().unwrap_or_else(|| rymplayer::material::scheme(u32::from_be_bytes([0, self.tint[0], self.tint[1], self.tint[2]]), true));
        // A cover's stand-in keeps the three real pairs: glass whitens some of them below.
        let tiles = [(r.primary_container, r.on_primary_container), (r.secondary_container, r.on_secondary_container), (r.tertiary_container, r.on_tertiary_container)];
        if glass {
            (r.on_surface, r.on_surface_variant, r.primary, r.on_secondary_container) = (0xFFFFFF, 0xB9BDC6, 0xFFFFFF, 0xFFFFFF);
            (r.surface_container_high, r.secondary_container) = (0xFFFFFF, 0xFFFFFF);
        }
        let pa = self.panel_alpha();
        let (wa, ya, ba) = if glass { (0.10, 0.16, 0.26) } else { (pa, pa, pa) };
        let ar = self.config.arabic;
        let pr = self.page_rect;
        let (m, gap, card) = (48.0 * k, 12.0 * k, 140.0 * k);
        let cw = (pr[2] - 2.0 * m).max(card);
        let max_home = (self.home_h - pr[3]).max(0.0);
        self.home_scroll_to = self.home_scroll_to.clamp(0.0, max_home);
        self.home_scroll = self.home_scroll.clamp(0.0, max_home);
        let (ink, dim) = (rgba(r.on_surface, 1.0), rgba(r.on_surface_variant, 1.0));
        let mut y = 26.0 * k - self.home_scroll;
        ui.text(fonts, home::greeting(home::local_hour(), ar), m, y, 40.0, ink, cw);
        y += 76.0 * k;

        let rows = self.home_rows().0;
        let (week, songs, year) = self.home.as_ref().map(|h| (h.week.clone(), h.songs, h.year.clone())).unwrap_or_default();

        // This week, and this year.
        let (wcard_w, card_h) = (((cw - gap) * 0.68).floor(), 160.0 * k);
        let wcard = [m, y, wcard_w, card_h];
        let ycard = [m + wcard_w + gap, y, cw - wcard_w - gap, card_h];
        ui.rect(wcard, 28.0 * k, rgba(r.surface_container_high, wa));
        ui.rect(ycard, 28.0 * k, rgba(r.secondary_container, ya));
        if self.home.is_some() {
            let (px, py) = (wcard[0] + 24.0 * k, wcard[1] + 18.0 * k);
            ui.text(fonts, if ar { "هذا الأسبوع" } else { "This week" }, px, py, 14.0, dim, 200.0 * k);
            let week_ms: u64 = week.iter().map(|d| d.1).sum();
            if week_ms == 0 {
                ui.text(fonts, if ar { "ابدي استمع وتبين هنا" } else { "Start listening and it shows here" }, px, py + 40.0 * k, 20.0, ink, wcard_w - 48.0 * k);
            } else {
                let (hh, mm) = home::hours_minutes(week_ms);
                let big = if ar { format!("{hh} س {mm} د") } else { format!("{hh}h {mm}m") };
                ui.text(fonts, &big, px, py + 26.0 * k, 32.0, rgba(r.primary, 1.0), 200.0 * k);
                let total = if ar { format!("أغانيك هذا الأسبوع: {songs}") } else { format!("Songs this week: {songs}") };
                ui.text(fonts, &total, px, py + 76.0 * k, 14.0, dim, 200.0 * k);
                // The seven days as slim vertical bars, the last one (today) in the main colour.
                let bars = home::week_bars(&week);
                let area = [wcard[0] + 230.0 * k, wcard[1] + 20.0 * k, (wcard_w - 254.0 * k).max(70.0 * k), 100.0 * k];
                let bw = ((area[2] / 7.0) - 10.0 * k).clamp(6.0 * k, 20.0 * k);
                let step = (bw + 14.0 * k).min(area[2] / 7.0);
                let chart_w = step * 6.0 + bw;
                let bx0 = area[0] + (area[2] - chart_w).max(0.0);
                for (i, b) in bars.iter().enumerate() {
                    let bx = bx0 + i as f32 * step;
                    // Subtle full-height track behind each day's bar.
                    ui.rect([bx, area[1], bw, area[3]], bw / 2.0, rgba(r.on_surface, 0.08));
                    let bh = (area[3] * b).clamp(8.0 * k, area[3]);
                    let (col, a) = if i + 1 == bars.len() { (r.primary, 1.0) } else { (r.secondary_container, ba) };
                    ui.rect([bx, area[1] + area[3] - bh, bw, bh], bw / 2.0, rgba(col, a));
                    let day = history::day_name(&week[i].0, ar);
                    let w = ui.measure(fonts, day, 10.5)[0];
                    ui.text(fonts, day, bx + (bw - w) / 2.0, area[1] + area[3] + 6.0 * k, 10.5, rgba(r.on_surface_variant, 1.0), step);
                }
            }
            let on = r.on_secondary_container;
            let (qx, qy) = (ycard[0] + 22.0 * k, ycard[1] + 18.0 * k);
            ui.text(fonts, if ar { "هذي السنة" } else { "This year" }, qx, qy, 14.0, rgba(on, 0.8), ycard[2] - 40.0 * k);
            let hours = if ar { format!("{:.0} س", year.hours) } else { format!("{:.0}h", year.hours) };
            ui.text(fonts, &hours, qx, qy + 26.0 * k, 32.0, rgba(on, 1.0), ycard[2] - 40.0 * k);
            if let Some((month, h)) = &year.busiest_month {
                let best = if ar { format!("أكثر شهر: {month} · {h:.0} س") } else { format!("Busiest: {month} · {h:.0}h") };
                ui.text(fonts, &best, qx, qy + 76.0 * k, 14.0, rgba(on, 0.8), ycard[2] - 40.0 * k);
            }
        }
        y += card_h + 32.0 * k;

        // The rows of cards, as many as fit across.
        let fits = home::cards_that_fit(cw, card, gap);
        let in_page = self.mouse[1] >= pr[1] && self.mouse[1] <= pr[1] + pr[3];
        let mut hit = None;
        self.home_cards.clear();
        for (ri, row) in rows.iter().enumerate() {
            ui.text(fonts, &row.title, m, y, 22.0, ink, cw);
            y += 42.0 * k;
            let cell_h = card + 62.0 * k;
            for (ci, c) in row.cards.iter().take(fits).enumerate() {
                let x = m + ci as f32 * (card + gap);
                self.home_cards.push((ri, ci, if c.sub.is_empty() { c.label.clone() } else { format!("{} · {}", c.label, c.sub) }));
                if y + cell_h < 0.0 || y > pr[3] {
                    continue;
                }
                let cell = [x, y, card, cell_h];
                ui.claim(cell);
                let hot = in_page && ui.hovered(cell);
                if hot && let Some(t) = &c.track {
                    self.under = Some(t.video_id.clone());
                }
                let lift = if hot { -3.0 * k } else { 0.0 };
                if hot {
                    ui.rect([x - 6.0 * k, y - 6.0 * k, card + 12.0 * k, cell_h + 12.0 * k], 20.0 * k, rgba(r.on_surface, 0.09));
                }
                let pic = [x, y + lift, card, card];
                // A song's own cover or an artist's real photo when loaded; else a tinted tile with initial.
                let thumb_key = match &c.track {
                    Some(t) => thumb_key(t),
                    None => format!("artist2:{}", c.label),
                };
                let radius = if c.track.is_some() { 16.0 * k } else { card / 2.0 };
                if ui.has_thumb(&thumb_key) {
                    ui.thumb(pic, radius, &thumb_key);
                    if hot {
                        ui.border(pic, radius, 1.5 * k, [1.0, 1.0, 1.0, 0.34]);
                    }
                } else {
                    let hash = c.label.bytes().fold(0u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
                    let (bg, fg) = tiles[hash as usize % 3];
                    let letter = home::artist_initial(&c.label).to_uppercase().to_string();
                    let [tw, th] = ui.measure(fonts, &letter, 44.0);
                    // The pair reads as it is; a theme would turn both to its one ink.
                    ui.as_is(|ui| {
                        ui.rect(pic, radius, rgba(bg, 1.0));
                        ui.text(fonts, &letter, x + (card - tw) / 2.0, y + (card - th) / 2.0, 44.0, rgba(fg, 1.0), f32::MAX);
                    });
                    if c.track.as_ref().is_none_or(|t| t.thumb.is_some()) && self.thumbs_asked.insert(thumb_key.clone()) {
                        if let Some(t) = &c.track {
                            if t.thumb.is_some() {
                                let t = t.clone();
                                self.ask(async move { Got::Thumb(thumb_key, small_cover(&t).await) });
                            }
                        } else {
                            // Artist card: use a cached track cover by this artist first, else look up on YouTube Music.
                            let artist_name = c.label.clone();
                            let known = self
                                .tracks
                                .iter()
                                .find(|t| t.thumb.is_some() && first_artist(&t.artist).to_lowercase() == artist_name.to_lowercase())
                                .cloned();
                            self.ask(async move {
                                let px = if let Some(raw) = read_cached_thumb(&thumb_key) {
                                    Some(raw)
                                } else if let Some(t) = known {
                                    small_cover_keyed(&thumb_key, &t).await
                                } else {
                                    async {
                                        let api = rymplayer::api::Api::guest().await.ok()?;
                                        let found = api.search(artist_name.clone()).await.ok()?;
                                        let first = found.into_iter().find(|t| t.thumb.is_some() && first_artist(&t.artist).to_lowercase() == artist_name.to_lowercase())?;
                                        small_cover_keyed(&thumb_key, &first).await
                                    }
                                    .await
                                };
                                Got::Thumb(thumb_key, px)
                            });
                        }
                    }
                }
                if c.track.is_none() {
                    let lw = ui.measure(fonts, &c.label, 15.0)[0].min(card);
                    ui.text(fonts, &c.label, x + (card - lw) / 2.0, y + card + 10.0 * k, 15.0, ink, card);
                    if !c.sub.is_empty() {
                        let sw2 = ui.measure(fonts, &c.sub, 13.0)[0].min(card);
                        ui.text(fonts, &c.sub, x + (card - sw2) / 2.0, y + card + 32.0 * k, 13.0, dim, card);
                    }
                } else {
                    ui.text(fonts, &c.label, x, y + card + 8.0 * k, 15.0, ink, card);
                    ui.text(fonts, &c.sub, x, y + card + 32.0 * k, 13.0, dim, card);
                }
                if hot && self.right_click
                    && let Some(t) = &c.track
                {
                    self.song_menu(t.clone());
                }
                if hot && ui.pressed {
                    let screen_pic = [pic[0] + ui.shift[0], pic[1] + ui.shift[1], pic[2], pic[3]];
                    hit = Some((ri, ci, c.track.as_ref().map(|t| (self::thumb_key(t), screen_pic, radius))));
                }
            }
            y += cell_h + 28.0 * k;
        }
        self.home_h = y + self.home_scroll + 40.0 * k;
        // The two number cards open the history.
        let mut open = None;
        if self.home.is_some() {
            for (card, code, name) in [(wcard, history::WEEK_CARD, if ar { "هذا الأسبوع: السجل" } else { "This week: open the history" }), (ycard, history::YEAR_CARD, if ar { "هذي السنة: السجل" } else { "This year: open the history" })] {
                ui.claim(card);
                if ui.hovered(card) {
                    ui.rect(card, 28.0 * k, [1.0, 1.0, 1.0, 0.08]);
                    if ui.pressed {
                        open = Some(code);
                    }
                }
                self.home_cards.push((usize::MAX, code, name.to_string()));
            }
        }
        if let Some(code) = open {
            self.history_act(code);
        }

        if let Some((ri, ci, fly)) = hit {
            if let Some((tid, rect, rad)) = fly
                && !(ri == 0 && ci == 0)
            {
                self.launch_cover_fly(tid, rect, rad);
            }
            self.home_click(ri, ci);
        }
    }

    /// The Home page's rows, and which positions of the open list its up-next row shows.
    pub(super) fn home_rows(&self) -> (Vec<home::Row>, Vec<usize>) {
        let shown = home::up_next_indices(&self.queue, self.tracks.len(), self.song);
        let up: Vec<Track> = shown.iter().map(|&i| self.tracks[i].clone()).collect();
        // shortcut: the rows are rebuilt each frame (about a hundred small clones); cache them if this page gets heavy.
        let mut rows = self.home.as_ref().map(|h| home::rows(h, &up, self.config.arabic)).unwrap_or_default();
        // For you comes right after what is coming next.
        let at = usize::from(rows.first().is_some_and(|r| r.kind == home::Kind::UpNext));
        rows.splice(at..at, home::feed_rows(&self.for_you, self.config.arabic));
        (rows, shown)
    }

    /// What the glass switch did: on can still show nothing, under a painted colour theme.
    pub(super) fn say_glass(&mut self) {
        let msg = if !self.desktop_glass {
            self.tr("زجاج على سطح المكتب: طافي", "Desktop Glass: Off")
        } else if self.see_through() {
            self.tr("زجاج على سطح المكتب: شغال ✨", "Desktop Glass: On ✨")
        } else {
            self.tr("الزجاج شغال، بس ثيم الألوان مغطيه بهذا الشكل", "Glass is on, but the colour theme covers it in this layout")
        }
        .to_string();
        self.toast(msg);
    }

    /// The right button's menu for a song that is not a row of the open list.
    pub(super) fn song_menu(&mut self, t: Track) {
        self.menu = Some((self.mouse, usize::MAX));
        self.loose = Some(t);
    }

    /// The row a menu's action works on; a song from elsewhere joins the end of the list.
    pub(super) fn menu_row(&mut self, row: usize) -> Option<usize> {
        if row != usize::MAX {
            return Some(row);
        }
        self.loose.take().map(|t| row_of(&mut self.tracks, t))
    }

    /// Card `ci` of row `ri` was pressed (by the mouse or by a screen reader).
    pub(super) fn home_click(&mut self, ri: usize, ci: usize) {
        // The history's own buttons and rows.
        if ri == usize::MAX {
            return self.history_act(ci);
        }
        if self.first_run() {
            return self.welcome_pick(ci);
        }
        let (rows, shown) = self.home_rows();
        let Some(row) = rows.get(ri) else { return };
        match row.kind {
            // The first card is the song playing: it pauses or resumes; the others play from the open list.
            home::Kind::UpNext if ci == 0 => self.toggle(),
            home::Kind::UpNext => {
                if let Some(&i) = shown.get(ci) {
                    self.queue.retain(|&q| q != i);
                    self.activate_row(i);
                }
            }
            home::Kind::Songs => {
                // RyM's feed rests what was shown and not opened.
                if let Some(t) = row.cards.get(ci).and_then(|c| c.track.as_ref()) {
                    rymplayer::feed::opened(t);
                }
                self.play_from(row.cards.iter().filter_map(|c| c.track.clone()).collect(), ci)
            }
            home::Kind::Artists => {
                if let Some(c) = row.cards.get(ci) {
                    self.set_page(Page::Songs);
                    self.open_artist(c.label.clone(), None);
                }
            }
        }
    }

    pub(super) fn songs_page(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, sh: f32, k: f32) {
        // The shelves, above the list (in the side list when expressive), or a back header
        // when viewing an artist/album/playlist page.
        let grid = self.grid_view && self.playlists.is_empty();
        let (_, _, _, _, gx0) = grid_metrics(self.page_rect[2], k);
        let base_x = if grid { gx0 } else { 48.0 * k };
        let mut x = base_x;
        let ar = self.config.arabic;
        let search_w = if grid { (self.page_rect[2] - 2.0 * gx0).min(544.0 * k) } else { list_width(self.style == EXPRESSIVE, self.page_rect[2], k) };
        if self.pill_mode() && ui.field(fonts, SEARCH, [x, 12.0 * k, search_w, 34.0 * k], &mut self.query, if ar { "ابحث بيوتيوب ميوزك…" } else { "Search YouTube Music…" }) {
            self.page = Page::Songs;
            self.search();
        }
        if let Some(title) = self.view_title.clone() {
            let back_r = [x, 62.0 * k, 96.0 * k, 32.0 * k];
            if ui.button(fonts, back_r, if ar { "← رجوع" } else { "← Back" }) {
                self.open_shelf(self.shelf);
            }
            match title.split_once('\n') {
                Some((name, numbers)) => {
                    ui.text(fonts, name, x + 110.0 * k, 59.0 * k, 17.0, [1.0, 1.0, 1.0, 0.9], 420.0 * k);
                    ui.text(fonts, numbers, x + 110.0 * k, 83.0 * k, 12.0, [1.0, 1.0, 1.0, 0.55], 420.0 * k);
                }
                None => ui.text(fonts, &title, x + 110.0 * k, 66.0 * k, 18.0, [1.0, 1.0, 1.0, 0.9], 420.0 * k),
            }
            x += 540.0 * k;
        } else {
            let shelves = if self.style == EXPRESSIVE { &[][..] } else { &Shelf::ALL[..] };
            for &shelf in shelves {
                let lbl = shelf.label(ar);
                let w = ui.measure(fonts, lbl, 15.0)[0] + 24.0 * k;
                let r = [x, 62.0 * k, w, 32.0 * k];
                if self.shelf == shelf {
                    ui.chosen(r, self.round(r[3]), self.picked(0.16));
                }
                if ui.button(fonts, r, lbl) {
                    self.open_shelf(shelf);
                }
                x += w + 8.0 * k;
            }
        }
        // Grid / List view toggle button (persisted in engine-theme.toml).
        if self.playlists.is_empty() {
            let toggle_lbl = if self.grid_view {
                if ar { "قائمة ☰" } else { "List ☰" }
            } else if ar {
                "مربعات ⊞"
            } else {
                "Grid ⊞"
            };
            let tw = ui.measure(fonts, toggle_lbl, 14.0)[0] + 22.0 * k;
            let tr = if self.style == EXPRESSIVE && self.view_title.is_none() {
                [self.page_rect[2] - 48.0 * k - tw, 34.0 * k, tw, 32.0 * k]
            } else {
                [x, 62.0 * k, tw, 32.0 * k]
            };
            ui.chosen(tr, self.round(tr[3]), self.picked(0.14));
            if ui.button(fonts, tr, toggle_lbl) {
                self.grid_view = !self.grid_view;
                self.reset_scroll();
                self.save_theme();
            }
        }
        let row = 52.0 * k;
        // In liquid glass pill mode, let content extend behind the bottom pill so the glass
        // visibly bends and refracts the scrolling song cards!
        let pr = self.page_rect;
        let top_y = pr[1] + (LIST_TOP - 6.0) * k;
        let clip_h = if self.pill_mode() { pr[1] + pr[3] + 120.0 * k - top_y } else { pr[1] + pr[3] - top_y };
        ui.clip = Some([pr[0], top_y, pr[2], clip_h]);
        if !self.playlists.is_empty() {
            let mut open = None;
            for (i, p) in self.playlists.iter().enumerate() {
                let top = LIST_TOP * k + i as f32 * row - self.scroll;
                if top + row < LIST_TOP * k {
                    continue;
                }
                if top > sh {
                    break;
                }
                let r = [48.0 * k, top + 2.0 * k, list_width(self.style == EXPRESSIVE, self.page_rect[2], k), row - 4.0 * k];
                ui.claim(r);
                if ui.hovered(r) {
                    ui.rect(r, 12.0 * k, [1.0, 1.0, 1.0, 0.07]);
                }
                let th = ui.measure(fonts, &p.title, 22.0)[1];
                ui.text(fonts, &p.title, 64.0 * k, top + (row - th) / 2.0, 22.0, [1.0; 4], r[2] - 24.0 * k);
                if ui.hovered(r) && ui.pressed && ui.mouse[1] >= top_y {
                    open = Some(p.id.clone());
                }
            }
            if let Some(id) = open {
                self.playlists.clear();
                self.page_requests += 1;
                let request = self.page_requests;
                self.page_origin = None;
                self.shelf_pending = true;
                self.page_interrupted_shelf = false;
                self.ask_account(async move { Got::List(request, Shelf::Mine, async { signed().await?.playlist_tracks(id).await }.await) });
            }
            return;
        }
        if self.tracks.is_empty() {
            let hint = self.tr("ماكو أغاني هنا بعد. اكتب اسم أغنية أو فنان فوك واضغط Enter.", "No songs here yet. Type a song or an artist above and press Enter.");
            ui.text(fonts, hint, base_x + 16.0 * k, LIST_TOP * k + 16.0 * k, 18.0, [1.0, 1.0, 1.0, 0.65], self.page_rect[2] - base_x - 32.0 * k);
            return;
        }
        let hover = self.row_at(k);
        if let Some(t) = hover.and_then(|i| self.tracks.get(i)) {
            self.under = Some(t.video_id.clone());
        }
        // Where rows are drawn once they are in; a new list's rows rise to it one after another.
        let (base_y, base_fade) = (ui.shift[1], ui.fade);
        if self.grid_view {
            let (cols, card_w, cell_h, gap, x0) = grid_metrics(self.page_rect[2], k);
            let step_y = cell_h + gap;
            let first_row = (self.scroll / step_y).floor().max(0.0) as usize;
            let first = first_row * cols;
            let draw_bottom = if self.pill_mode() { sh + 120.0 * k } else { sh };
            for i in first..self.tracks.len() {
                let r_idx = i / cols;
                let c_idx = i % cols;
                let top = LIST_TOP * k + r_idx as f32 * step_y - self.scroll;
                if top + cell_h < LIST_TOP * k - 12.0 * k {
                    continue;
                }
                if top > draw_bottom {
                    break;
                }
                let e = entrance(self.list_in, i - first);
                (ui.shift[1], ui.fade) = (base_y + (1.0 - e) * 26.0 * k, base_fade * e);
                let cx = x0 + c_idx as f32 * (card_w + gap);
                let playing_here = i == self.song && !self.tracks.is_empty();
                let is_hot = hover == Some(i);
                let lift = if is_hot { -3.0 * k } else { 0.0 };
                if is_hot {
                    ui.rect([cx - 6.0 * k, top - 6.0 * k, card_w + 12.0 * k, cell_h + 12.0 * k], 18.0 * k, [1.0, 1.0, 1.0, 0.10]);
                }
                let art_s = card_w;
                let art = [cx, top + lift, art_s, art_s];
                if let Some(t) = self.tracks.get(i) {
                    let key = thumb_key(t);
                    if ui.has_thumb(&key) {
                        ui.thumb(art, 14.0 * k, &key);
                    } else {
                        ui.rect(art, 14.0 * k, [1.0, 1.0, 1.0, 0.08]);
                        let ic = 28.0 * k;
                        ui.icon(icons::SONGS, [art[0] + (art_s - ic) / 2.0, art[1] + (art_s - ic) / 2.0, ic, ic], [1.0, 1.0, 1.0, 0.35]);
                        if t.thumb.is_some() && self.thumbs_asked.insert(key.clone()) {
                            let t = t.clone();
                            self.ask(async move { Got::Thumb(key, small_cover(&t).await) });
                        }
                    }
                } else {
                    ui.rect(art, 14.0 * k, [1.0, 1.0, 1.0, 0.08]);
                    let ic = 28.0 * k;
                    ui.icon(icons::SONGS, [art[0] + (art_s - ic) / 2.0, art[1] + (art_s - ic) / 2.0, ic, ic], [1.0, 1.0, 1.0, 0.35]);
                }
                if playing_here || self.kb_row == Some(i) || is_hot {
                    ui.border(art, 14.0 * k, if playing_here { 2.0 * k } else { 1.5 * k }, [1.0, 1.0, 1.0, if playing_here { 0.85 } else if self.kb_row == Some(i) { 0.5 } else { 0.28 }]);
                }
                let (artist, title) = (self.tracks[i].artist.as_str(), self.tracks[i].title.as_str());
                let ty = art[1] + art_s + 8.0 * k;
                ui.text(fonts, title, cx, ty, 14.0, [1.0; 4], art_s);
                if !artist.is_empty() {
                    ui.text(fonts, artist, cx, ty + 20.0 * k, 12.0, [1.0, 1.0, 1.0, 0.65], art_s);
                }
                if let Some(n) = self.queue.iter().position(|&q| q == i) {
                    let tag = format!("{}", n + 1);
                    let badge = [art[0] + art_s - 28.0 * k, art[1] + 6.0 * k, 22.0 * k, 22.0 * k];
                    ui.rect(badge, 11.0 * k, [0.0, 0.0, 0.0, 0.72]);
                    let [tw, tth] = ui.measure(fonts, &tag, 12.0);
                    ui.text(fonts, &tag, badge[0] + (badge[2] - tw) / 2.0, badge[1] + (badge[3] - tth) / 2.0, 12.0, [1.0; 4], f32::MAX);
                }
            }
            (ui.shift[1], ui.fade) = (base_y, base_fade);
            return;
        }
        let first = (self.scroll / row).floor().max(0.0) as usize;
        let draw_bottom = if self.pill_mode() { sh + 120.0 * k } else { sh };
        for i in first..self.tracks.len() {
            let top = LIST_TOP * k + i as f32 * row - self.scroll;
            if top + row < LIST_TOP * k {
                continue;
            }
            if top > draw_bottom {
                break;
            }
            let e = entrance(self.list_in, i - first);
            (ui.shift[1], ui.fade) = (base_y + (1.0 - e) * 26.0 * k, base_fade * e);
            let r = [48.0 * k, top + 2.0 * k, list_width(self.style == EXPRESSIVE, self.page_rect[2], k), row - 4.0 * k];
            if i == self.song && !self.tracks.is_empty() {
                ui.chosen(r, self.round(r[3]), self.picked(0.14));
            } else if hover == Some(i) {
                ui.rect(r, 12.0 * k, [1.0, 1.0, 1.0, 0.07]);
            }
            if self.kb_row == Some(i) {
                ui.border(r, self.round(r[3]), 1.5 * k, [1.0, 1.0, 1.0, 0.55]);
            }
            // The song's small cover at the row's start; asked for the first time it's seen.
            let mut tx = 64.0 * k;
            if let Some(t) = self.tracks.get(i) {
                let key = thumb_key(t);
                if ui.has_thumb(&key) {
                    ui.thumb([60.0 * k, top + 6.0 * k, 40.0 * k, 40.0 * k], 8.0 * k, &key);
                } else if t.thumb.is_some() && self.thumbs_asked.insert(key.clone()) {
                    let t = t.clone();
                    self.ask(async move { Got::Thumb(key, small_cover(&t).await) });
                }
                tx = 112.0 * k;
            }
            let name = format!("{} · {}", self.tracks[i].artist, self.tracks[i].title);
            let th = ui.measure(fonts, &name, 22.0)[1];
            ui.text(fonts, &name,tx, top + (row - th) / 2.0, 22.0, [1.0; 4], r[0] + r[2] - 8.0 * k - tx);
            if let Some(n) = self.queue.iter().position(|&q| q == i) {
                let tag = format!("{}", n + 1);
                ui.rect([r[0] + r[2] - 40.0 * k, top + 14.0 * k, 28.0 * k, 24.0 * k], 12.0 * k, [1.0, 1.0, 1.0, 0.25]);
                let [tw, tth] = ui.measure(fonts, &tag, 14.0);
                ui.text(fonts, &tag, r[0] + r[2] - 26.0 * k - tw / 2.0, top + 26.0 * k - tth / 2.0, 14.0, [1.0; 4], f32::MAX);
            }
        }
        (ui.shift[1], ui.fade) = (base_y, base_fade);
    }

    /// The song's name big, and its lyrics around the line sung now.
    pub(super) fn playing_page(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, sw: f32, sh: f32, k: f32) {
        let (artist, title) = self.now_parts();
        let centred = |ui: &mut ui::Ui, fonts: &mut FontSystem, text: &str, y: f32, size: f32, a: f32| {
            let w = ui.measure(fonts, text, size)[0];
            ui.text(fonts, text, ((sw - w) / 2.0).max(16.0 * k), y, size, [1.0, 1.0, 1.0, a], sw - 32.0 * k);
        };
        // Expressive: the cover big over the name, like RyM's now playing.
        let top = if self.style == EXPRESSIVE {
            let side = (sh * 0.36).clamp(120.0 * k, 300.0 * k);
            self.big_cover(ui, [(sw - side) / 2.0, 28.0 * k, side, side], 28.0 * k);
            side + 20.0 * k
        } else {
            0.0
        };
        centred(ui, fonts, &title, 76.0 * k + top - if top > 0.0 { 48.0 * k } else { 0.0 }, 34.0, 1.0);
        centred(ui, fonts, &artist, 124.0 * k + top - if top > 0.0 { 48.0 * k } else { 0.0 }, 20.0, 0.7);
        // Quick action pills on Now Playing: Like, Shuffle, Repeat, Download, Artist, Album.
        let ar = self.config.arabic;
        let ctrl_y = 158.0 * k + (top - 48.0 * k).max(0.0);
        let cur_track = self.tracks.get(self.song).cloned();
        let is_liked = cur_track.as_ref().is_some_and(|t| self.likes.contains(&t.video_id));
        let mut btns: Vec<(&str, bool, u8)> = vec![
            (if is_liked { if ar { "معجبة ♥" } else { "Liked ♥" } } else if ar { "إعجاب ♡" } else { "Like ♡" }, is_liked, 0),
            (if self.shuffle { if ar { "خلط: شغال" } else { "Shuffle: On" } } else if ar { "خلط" } else { "Shuffle" }, self.shuffle, 1),
            (self.repeat.label(ar), self.repeat != Repeat::Off, 2),
            (if self.config.vocals_off { if ar { "كاريوكي 🎤" } else { "Karaoke 🎤" } } else if ar { "كاريوكي" } else { "Karaoke" }, self.config.vocals_off, 7),
        ];
        if cur_track.is_some() {
            btns.push((if ar { "راديو 📻" } else { "Radio 📻" }, false, 6));
            if cur_track.as_ref().is_some_and(has_video) {
                btns.push((if ar { "فيديو 🎬" } else { "Video 🎬" }, false, 8));
            }
            btns.push((if ar { "تنزيل ↓" } else { "Download ↓" }, false, 3));
            btns.push((if ar { "الفنان" } else { "Artist" }, false, 4));
            if cur_track.as_ref().and_then(|t| t.album_id.as_ref()).is_some() {
                btns.push((if ar { "الألبوم" } else { "Album" }, false, 5));
            }
        }
        let widths: Vec<f32> = btns.iter().map(|(l, _, _)| ui.measure(fonts, l, 14.0)[0] + 22.0 * k).collect();
        let total_w: f32 = widths.iter().sum::<f32>() + (btns.len().saturating_sub(1) as f32) * 8.0 * k;
        let mut bx = ((sw - total_w) / 2.0).max(16.0 * k);
        let mut clicked_act = None;
        for ((label, on, code), w) in btns.into_iter().zip(widths) {
            let r = [bx, ctrl_y, w, 30.0 * k];
            if on {
                ui.chosen(r, self.round(r[3]), self.picked(0.24));
            }
            if ui.button(fonts, r, label) {
                clicked_act = Some(code);
            }
            bx += w + 8.0 * k;
        }
        if let Some(code) = clicked_act {
            match code {
                0 => if let Some(t) = cur_track.clone() { self.toggle_like(t); },
                1 => { self.shuffle = !self.shuffle; let msg = if self.shuffle { self.tr("الخلط: شغال", "Shuffle: On") } else { self.tr("الخلط: طافي", "Shuffle: Off") }.to_string(); self.toast(msg); }
                2 => { self.repeat = self.repeat.next(); let lbl = self.repeat.label(self.config.arabic); self.toast(lbl); }
                3 => if let Some(t) = cur_track.clone() { self.download_track(t); },
                4 => if let Some(t) = cur_track.clone() { self.open_artist(t.artist, t.artist_id); },
                5 => if let Some(t) = cur_track.clone() && let Some(aid) = t.album_id {
                    let lbl = if t.album.is_empty() { t.title } else { t.album };
                    self.open_album(lbl, aid);
                },
                6 => if let Some(t) = cur_track.clone() { self.start_radio(t, false); },
                7 => self.toggle_karaoke(),
                8 => if let Some(t) = cur_track.clone() { self.watch_video(t); },
                _ => {}
            }
        }
        // Interactive seek bar + timestamps.
        let seek_y = ctrl_y + 40.0 * k;
        let seek_w = (sw - 180.0 * k).clamp(180.0 * k, 520.0 * k);
        let seek_x = (sw - seek_w) / 2.0;
        let mut frac = (self.at / self.length()).clamp(0.0, 1.0);
        if ui.slider(SEEK_BAR, [seek_x, seek_y, seek_w, 24.0 * k], &mut frac) {
            self.seek_to(frac);
        }
        let elapsed_s = rymplayer::fmt_time(self.at);
        let total_s = rymplayer::fmt_time(self.length());
        ui.text(fonts, &elapsed_s, seek_x - 48.0 * k, seek_y + 3.0 * k, 13.0, [1.0, 1.0, 1.0, 0.7], 44.0 * k);
        ui.text(fonts, &total_s, seek_x + seek_w + 10.0 * k, seek_y + 3.0 * k, 13.0, [1.0, 1.0, 1.0, 0.7], 54.0 * k);

        if self.lyrics.is_empty() {
            let empty_msg = if ar { "ماكو كلمات متزامنة لهالأغنية" } else { "No synced lyrics for this song" };
            centred(ui, fonts, empty_msg, (sh * 0.56).max(seek_y + 44.0 * k), 22.0, 0.6);
            return;
        }
        let pos = self.at + self.lyrics_offset;
        let now = self.lyrics.iter().rposition(|(t, _)| *t <= pos);
        let size = 28.0 * pill::lyric_factor(self.config.lyrics_font);
        // The lyrics start under the controls and seek bar.
        let first = seek_y + 38.0 * k;
        let bottom = sh - if top > 0.0 { 40.0 } else { 140.0 } * k;
        let width = (sw - 64.0 * k).min(720.0 * k);
        let area = [(sw - width) / 2.0, first, width, (bottom - first).max(0.0)];
        let blocks = self.lyric_blocks(ui, fonts, width, size, k);
        let p = now.map_or(-1.0, |n| n as f32);
        if let Some(j) = self.draw_lyrics(ui, fonts, area, &blocks, blocks.top(p) - area[3] * 0.24, p, size, k) {
            let f = lyric_frac(self.lyrics[j].0, self.lyrics_offset, self.length());
            self.seek_to(f);
        }
    }

    /// The songs queued to play next; each can be taken out.
    pub(super) fn queue_page(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, k: f32) {
        let ar = self.config.arabic;
        if self.queue.is_empty() {
            let msg = if ar { "قائمة الانتظار فاضية: كليك يمين على أغنية يضيفها" } else { "Queue is empty: right-click any song to add it" };
            ui.text(fonts, msg, 64.0 * k, LIST_TOP * k + 16.0 * k, 20.0, [1.0, 1.0, 1.0, 0.6], f32::MAX);
            return;
        }
        let row = 52.0 * k;
        let mut out = None;
        for (j, &i) in self.queue.iter().enumerate() {
            let Some(track) = self.tracks.get(i) else { continue };
            let top = LIST_TOP * k + j as f32 * row;
            ui.rect([48.0 * k, top + 2.0 * k, 600.0 * k, row - 4.0 * k], 12.0 * k, [1.0, 1.0, 1.0, 0.07]);
            let name = format!("{}. {} · {}", j + 1, track.artist, track.title);
            let th = ui.measure(fonts, &name, 20.0)[1];
            ui.text(fonts, &name, 64.0 * k, top + (row - th) / 2.0, 20.0, [1.0; 4], 460.0 * k);
            if ui.button(fonts, [560.0 * k, top + 9.0 * k, 76.0 * k, 34.0 * k], if ar { "شيل" } else { "Remove" }) {
                out = Some(j);
            }
        }
        if let Some(j) = out {
            self.queue.remove(j);
            self.title();
        }
        let top = LIST_TOP * k + self.queue.len() as f32 * row + 12.0 * k;
        if ui.button(fonts, [48.0 * k, top, 120.0 * k, 36.0 * k], if ar { "فرّغ الكل" } else { "Clear all" }) {
            self.queue.clear();
            self.title();
        }
    }

    /// RyM Expressive's layout: a side list (pages, library, search, volume), a floating
    /// player bar with tonal buttons, and the card the page goes in (returned, with whether
    /// a search was entered). Clicks are handed back through `go`, `shelf` and `act`
    /// (0 previous, 1 play or pause, 2 next) and done once the UI is put back.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn expressive_shell(
        &mut self,
        ui: &mut ui::Ui,
        fonts: &mut FontSystem,
        r: &rymplayer::material::Roles,
        sw: f32,
        sh: f32,
        k: f32,
        go: &mut Option<Page>,
        shelf: &mut Option<Shelf>,
        act: &mut Option<u8>,
    ) -> ([f32; 4], bool) {
        let (gap, side_w, bar_h) = (12.0 * k, 280.0 * k, 84.0 * k);
        ui.layer = ui::OVER;

        // The side list, under the title bar.
        let top = self.bar_height(k);
        let side = [gap, gap + top, side_w - gap, sh - bar_h - 3.0 * gap - top];
        ui.rect(side, 28.0 * k, rgba(r.surface_container, self.panel_alpha()));
        ui.claim(side);
        let (px, pw) = (side[0] + 12.0 * k, side[2] - 24.0 * k);
        let mut y = side[1] + 20.0 * k;
        // The title bar says RyM already, except in full screen.
        if top == 0.0 {
            ui.text(fonts, "RyM", side[0] + 24.0 * k, y, 26.0, rgba(r.primary, 1.0), f32::MAX);
            y += 54.0 * k;
        }
        // The rows end above the search box, whatever the window's height.
        let list_end = side[1] + side[3] - 102.0 * k;
        let rows = Page::pages(self.style).len() + Shelf::ALL.len();
        let step = side_step(list_end - y - 40.0 * k, rows, k);
        let ph = step - 4.0 * k;
        ui.clip = Some([side[0], side[1], side[2], list_end - side[1]]);
        let pill = |ui: &mut ui::Ui, fonts: &mut FontSystem, y: f32, icon: &'static str, label: &str, on: bool| {
            let p = [px, y, pw, ph];
            if on {
                ui.rect(p, ph / 2.0, rgba(r.secondary_container, 1.0));
            } else if ui.hovered(p) {
                ui.rect(p, ph / 2.0, rgba(r.on_surface, 0.08));
            }
            let th = ui.measure(fonts, label, 16.0)[1];
            let ink = rgba(if on { r.on_secondary_container } else { r.on_surface_variant }, 1.0);
            ui.icon(icon, [px + 16.0 * k, y + (ph - 22.0 * k) / 2.0, 22.0 * k, 22.0 * k], ink);
            ui.text(fonts, label, px + 52.0 * k, y + (ph - th) / 2.0, 16.0, ink, pw - 72.0 * k);
            ui.claim(p);
            ui.hovered(p) && ui.pressed
        };
        let ar = self.config.arabic;
        for &page in Page::pages(self.style) {
            if pill(ui, fonts, y, page.icon(), page.label(ar), self.page == page) && self.page != page {
                *go = Some(page);
            }
            y += step;
        }
        y += 10.0 * k;
        ui.text(fonts, if ar { "المكتبة" } else { "Library" }, px + 20.0 * k, y, 14.0, rgba(r.on_surface_variant, 0.8), f32::MAX);
        y += 26.0 * k;
        for s in Shelf::ALL {
            if pill(ui, fonts, y, s.icon(), s.label(ar), self.page == Page::Songs && self.shelf == s) {
                *go = (self.page != Page::Songs).then_some(Page::Songs);
                *shelf = Some(s);
            }
            y += step;
        }
        ui.clip = None;
        // Search and volume at the foot of the list.
        let foot = side[1] + side[3] - 16.0 * k;
        let entered = ui.field(fonts, SEARCH, [px, foot - 78.0 * k, pw, 34.0 * k], &mut self.query, if ar { "ابحث…" } else { "Search…" });
        let vmax = self.vol_max();
        if let Some(a) = &self.audio {
            let mut v = a.volume() / vmax;
            if ui.slider(VOLUME, [px, foot - 32.0 * k, pw, 28.0 * k], &mut v) {
                a.set_volume(v * vmax);
            }
        }

        // The player bar, floating.
        let bar = [gap, sh - bar_h - gap, sw - 2.0 * gap, bar_h];
        ui.rect(bar, 28.0 * k, rgba(r.surface_container_high, self.panel_alpha()));
        ui.claim(bar);
        let (artist, title) = &self.now_parts();
        let tw = bar[2] * 0.3;
        let pic = [COVER as f32; 2];
        ui.picture([bar[0] + 14.0 * k, bar[1] + 14.0 * k, 56.0 * k, 56.0 * k], 14.0 * k, pic);
        let tx = bar[0] + 84.0 * k;
        ui.text(fonts, title, tx, bar[1] + 20.0 * k, 16.0, rgba(r.on_surface, 1.0), tw - 70.0 * k);
        ui.text(fonts, artist, tx, bar[1] + 46.0 * k, 13.0, rgba(r.on_surface_variant, 1.0), tw - 70.0 * k);
        let (cx, cy) = (sw / 2.0, bar[1] + 36.0 * k);
        let bk = k * look::button(&self.config).min(1.5);
        let buttons = [
            ([cx - 37.0 * bk - 12.0 * bk - 54.0 * bk, cy - 21.0 * bk, 54.0 * bk, 42.0 * bk], 16.0 * bk, r.secondary_container, r.on_secondary_container, icons::PREVIOUS),
            ([cx - 37.0 * bk, cy - 23.0 * bk, 74.0 * bk, 46.0 * bk], if self.playing { 14.0 } else { 23.0 } * bk, r.primary, r.on_primary, if self.playing { icons::PAUSE } else { icons::PLAY }),
            ([cx + 37.0 * bk + 12.0 * bk, cy - 21.0 * bk, 54.0 * bk, 42.0 * bk], 16.0 * bk, r.secondary_container, r.on_secondary_container, icons::NEXT),
        ];
        for (i, (b, radius, bg, fg, label)) in buttons.into_iter().enumerate() {
            ui.claim(b);
            let lift = if ui.hovered(b) { 0.08 } else { 0.0 };
            let mut c = rgba(bg, 1.0);
            for ch in c.iter_mut().take(3) {
                *ch += (1.0 - *ch) * lift;
            }
            ui.rect(b, radius, c);
            let s = 22.0 * k;
            ui.icon(label, [b[0] + (b[2] - s) / 2.0, b[1] + (b[3] - s) / 2.0, s, s], rgba(fg, 1.0));
            if ui.hovered(b) && ui.pressed {
                *act = Some(i as u8);
            }
        }
        // Extra transport buttons on the right of Expressive bar: Shuffle, Repeat, Like, Download.
        let liked_now = self.tracks.get(self.song).is_some_and(|t| self.likes.contains(&t.video_id));
        let repeat_icon = if self.repeat == Repeat::One { icons::REPEAT_ONE } else { icons::REPEAT };
        let extras = [
            (4u8, icons::SHUFFLE, self.shuffle),
            (5u8, repeat_icon, self.repeat != Repeat::Off),
            (3u8, if liked_now { icons::LIKED } else { icons::HEART_OUTLINE }, liked_now),
            (6u8, icons::DOWNLOAD, false),
        ];
        let mut ex = bar[0] + bar[2] - 18.0 * k - (extras.len() as f32 * 44.0 * k);
        for (code, icon, active) in extras {
            let eb = [ex, cy - 18.0 * k, 36.0 * k, 36.0 * k];
            ui.claim(eb);
            if active {
                ui.rect(eb, 18.0 * k, rgba(r.secondary_container, 1.0));
            } else if ui.hovered(eb) {
                ui.rect(eb, 18.0 * k, rgba(r.on_surface, 0.1));
            }
            let ic = rgba(if active { r.primary } else { r.on_surface_variant }, 1.0);
            ui.icon(icon, [eb[0] + 8.0 * k, eb[1] + 8.0 * k, 20.0 * k, 20.0 * k], ic);
            if ui.hovered(eb) && ui.pressed {
                *act = Some(code);
            }
            ex += 44.0 * k;
        }
        // Interactive progress bar under the buttons (click or drag to seek).
        let lw = (560.0 * k).min(sw - 2.0 * tw - 4.0 * gap);
        let line = [cx - lw / 2.0, bar[1] + bar_h - 14.0 * k, lw, 4.0 * k];
        let hit = [line[0] - 6.0 * k, line[1] - 8.0 * k, line[2] + 12.0 * k, 20.0 * k];
        let dim = rgba(r.on_surface_variant, 1.0);
        let elapsed = rymplayer::fmt_time(self.at);
        let w = ui.measure(fonts, &elapsed, 11.0)[0];
        ui.text(fonts, &elapsed, line[0] - w - 10.0 * k, line[1] - 6.0 * k, 11.0, dim, w + 2.0 * k);
        ui.text(fonts, &rymplayer::fmt_time(self.length()), line[0] + line[2] + 10.0 * k, line[1] - 6.0 * k, 11.0, dim, 60.0 * k);
        let mut done = (self.at / self.length()).clamp(0.0, 1.0);
        if ui.drag_bar(SEEK_BAR, hit, line[0], line[2], &mut done) {
            self.seek_to(done);
        }
        self.progress(ui, line, done, rgba(r.surface_container_highest, 1.0), Some(rgba(r.primary, 1.0)));

        ([side_w + gap, gap + top, sw - side_w - 2.0 * gap, sh - bar_h - 3.0 * gap - top], entered)
    }
}
