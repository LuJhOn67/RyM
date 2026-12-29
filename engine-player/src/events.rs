//! The window's events.
use super::*;

impl ApplicationHandler<UserEvent> for App {
    /// The Wayland connection closes with the event loop, so what draws on it goes first.
    fn exiting(&mut self, _: &ActiveEventLoop) {
        if cfg!(target_os = "linux") {
            self.gpu = None;
        }
    }

    fn user_event(&mut self, _: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::Wake => {
                if let Some(g) = &self.gpu {
                    g.window.request_redraw();
                }
            }
            UserEvent::Tray(id) => self.tray_pick(&id),
            UserEvent::Taskbar(btn) => match btn {
                0 => self.skip(-1),
                1 => self.toggle(),
                2 => self.next(),
                _ => {}
            },
            UserEvent::AccessKit(e) if self.is_small_window(e.window_id) => self.small_a11y(e),
            UserEvent::AccessKit(e) => match e.window_event {
                accesskit_winit::WindowEvent::InitialTreeRequested => {
                    if let Some(mut ak) = self.accesskit.take() {
                        ak.update_if_active(|| self.a11y_tree());
                        self.accesskit = Some(ak);
                    }
                }
                accesskit_winit::WindowEvent::ActionRequested(req) => {
                    self.handle_a11y_action(req);
                }
                accesskit_winit::WindowEvent::AccessibilityDeactivated => {}
            },
        }
    }

    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.gpu.is_some() {
            return;
        }
        let icon = extras::icon_image(self.config.gui_icon.as_deref());
        // Create initially hidden so AccessKit can attach before the window is shown.
        let attrs = Window::default_attributes()
            .with_title("RyM")
            .with_window_icon(extras::window_icon(&icon))
            .with_visible(false)
            // Our own title bar, on the glass (titlebar.rs).
            .with_decorations(false)
            // On Windows, DirectComposition (DxgiFromVisual) handles per-pixel alpha;
            // winit's with_transparent(true) calls legacy DwmEnableBlurBehindWindow which breaks Win11 Acrylic.
            .with_transparent(cfg!(not(windows)))
            .with_inner_size(winit::dpi::LogicalSize::new(self.window_size[0], self.window_size[1]));
        // The round glass corners have to be truly clear: no Windows surface behind our pixels, and no
        // 1px system frame cutting across them.
        // Without that surface only DirectComposition (DX12) shows, so a backend asked for by hand
        // (`WGPU_BACKEND=vulkan`) keeps it.
        #[cfg(windows)]
        let attrs = {
            use winit::platform::windows::WindowAttributesExtWindows as _;
            attrs.with_taskbar_icon(extras::window_icon(&icon)).with_no_redirection_bitmap(std::env::var_os("WGPU_BACKEND").is_none()).with_border_color(None)
        };
        // A name of its own (the Wayland app id, the X11 class), for a window manager's rules.
        #[cfg(target_os = "linux")]
        let attrs = winit::platform::wayland::WindowAttributesExtWayland::with_name(attrs, "rym-engine", "rym-engine");
        let window = Arc::new(el.create_window(attrs).unwrap());
        if let Some(proxy) = self.wake.clone() {
            self.accesskit = Some(accesskit_winit::Adapter::with_event_loop_proxy(el, &window, proxy));
        }
        window.set_visible(true);
        #[cfg(windows)]
        if let Some(h) = hwnd_of(&window) {
            capture::watch_system_commands(h);
        }
        let scale = look::scale(&window, &self.config);
        if self.bench.is_some() {
            window.set_maximized(true);
        }
        let size = window.inner_size();
        let gpu::Opened { surface, device, queue, config, adapter, instance, handle } = gpu::open(window.clone(), size.width, size.height);
        println!("RyM Engine on {:?} ({}) · alpha {:?}", adapter.backend, adapter.name, config.alpha_mode);
        if let Some(mhz) = window.current_monitor().and_then(|m| m.refresh_rate_millihertz()) {
            self.gap = std::time::Duration::from_secs(1000) / mhz.max(1);
        }

        let tex = |w, h, format, data: &[u8]| texture(&device, &queue, w, h, format, data);
        // Load full system fonts so Arabic, Latin, CJK, Korean, Emoji, and fancy Unicode
        // mathematical/symbol artist names never render as missing-glyph tofu boxes (□□□).
        let mut db = cosmic_text::fontdb::Database::new();
        db.load_system_fonts();
        let mut fonts = FontSystem::new_with_locale_and_db("ar".into(), db);
        let (pw, ph) = self.picture.dimensions();
        let (txt, tw, th) = text_picture(&mut fonts, PANEL, self.rect[2] - 56.0, 26.0 * scale, 38.0 * scale, None, true);
        let (now, nw, nh) = now_playing(&mut fonts, &self.now_parts(), scale);
        let pictures = [
            tex(pw, ph, wgpu::TextureFormat::Rgba8UnormSrgb, &self.picture),
            tex(tw, th, wgpu::TextureFormat::Rgba8Unorm, &txt),
            // The cover, square, for the UI layer (the glass shader doesn't read it).
            tex(COVER, COVER, wgpu::TextureFormat::Rgba8UnormSrgb, &image::imageops::resize(&self.picture, COVER, COVER, image::imageops::FilterType::Triangle)),
            tex(nw, nh, wgpu::TextureFormat::Rgba8Unorm, &now),
        ];
        self.fonts = Some(fonts);
        let glass = glass::Glass::new(&device, &queue, config.format, [config.width, config.height], pictures);
        let now_tex = glass.views[4].texture().clone();
        #[cfg(target_os = "linux")]
        let hyprland_refraction = {
            use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
            config.alpha_mode == wgpu::CompositeAlphaMode::PreMultiplied
                && std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some()
                && window.window_handle().is_ok_and(|handle| matches!(handle.as_raw(), RawWindowHandle::Wayland(_)))
                && linux::hyprglass_ready()
        };
        #[cfg(target_os = "linux")]
        let kwin_glass = (!hyprland_refraction && config.alpha_mode == wgpu::CompositeAlphaMode::PreMultiplied)
            .then(|| wayland_glass::KwinGlass::new(window.clone())).flatten();
        #[cfg(target_os = "linux")]
        trace(format_args!("Wayland glass: compositor blur available={}, Hyprland refraction enabled={}", kwin_glass.is_some(), hyprland_refraction));
        let mut g = Gpu {
            #[cfg(target_os = "linux")]
            kwin_glass,
            #[cfg(target_os = "linux")]
            hyprland_refraction,
            desired: [config.width, config.height],
            force_fit: true,
            window,
            surface,
            device,
            queue,
            config,
            glass,
            now: now_tex,
            bg_size: [pw as f32, ph as f32],
            instance,
            adapter: handle,
        };
        g.fit();
        let window = g.window.clone();
        self.ui = Some(ui::Ui::new(&g.device, g.config.format, &g.glass.views[2]));
        self.gpu = Some(g);
        if std::env::args_os().nth(1).is_none() && !self.playing
            && let Some(track) = self.tracks.get(self.song).cloned()
        {
            self.fetch_song_cover(track, false);
        }
        self.pattern_of = None;
        self.start_media(&window);
        self.title();
        self.check_points_reset();
    }

    fn window_event(&mut self, _: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        // The floating lyrics and the desktop widget handle their own.
        if self.small_window_event(id, &event) {
            return;
        }
        // Anything but the redraw itself (a drag of the window, a key, the pointer) wants the screen's own pace.
        if !matches!(event, WindowEvent::RedrawRequested) {
            self.rain_only = false;
        }
        if let (Some(ak), Some(g)) = (&mut self.accesskit, &self.gpu) {
            ak.process_event(&g.window, &event);
        }
        if let WindowEvent::KeyboardInput { event: key, .. } = &event
            && key.state == ElementState::Pressed
        {
            self.typed(key);
            return;
        }
        let Some(g) = &mut self.gpu else { return };
        match event {
            WindowEvent::CloseRequested => self.close_requested(),
            // Brought back by other means than the icon (its workspace was opened by hand).
            #[cfg(target_os = "linux")]
            WindowEvent::Focused(true) if self.tray.hidden => {
                self.tray.hidden = false;
                g.window.request_redraw();
            }
            WindowEvent::Resized(s) => {
                if s.width == 0 || s.height == 0 {
                    return;
                }
                let next = [s.width, s.height];
                if g.desired != next {
                    g.desired = next;
                    g.window.request_redraw();
                }
            }
            WindowEvent::Focused(false) => {
                if let Some(ui) = &mut self.ui {
                    ui.cancel_drag();
                }
                self.drag = None;
                g.window.request_redraw();
                if self.config_moved {
                    self.config_moved = false;
                    self.save_config();
                }
                if self.theme_moved {
                    self.theme_moved = false;
                    self.save_theme();
                }
            }
            WindowEvent::Moved(_) if self.desktop_capture => g.window.request_redraw(),
            WindowEvent::ModifiersChanged(m) => self.mods = m.state(),
            WindowEvent::CursorLeft { .. } => {
                self.cursor_in = false;
                g.window.request_redraw();
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor_in = true;
                self.mouse = [position.x as f32, position.y as f32];
                if let Some(ui) = &mut self.ui {
                    ui.mouse = self.mouse;
                }
                if let Some([dx, dy]) = self.drag {
                    self.rect[0] = self.mouse[0] - dx;
                    self.rect[1] = self.mouse[1] - dy;
                }
                let window = g.window.clone();
                window.request_redraw();
                self.resize_cursor(&window);
            }
            // Right-click on a song opens its context menu.
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Right, .. } => {
                let k = look::scale(&g.window, &self.config);
                let row = self.row_at(k);
                self.right_click = row.is_none();
                self.menu = row.map(|row| (self.mouse, row));
                if let Some(g) = &self.gpu {
                    g.window.request_redraw();
                }
            }
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => {
                let window = g.window.clone();
                if state == ElementState::Pressed && self.window_press(&window) {
                    window.request_redraw();
                    return;
                }
                let Some(g) = &mut self.gpu else { return };
                if let Some(ui) = &mut self.ui {
                    let down = state == ElementState::Pressed;
                    ui.down = down;
                    ui.pressed |= down;
                    if down && self.rain_on {
                        self.drops.splash = Some(self.mouse);
                    }
                    ui.released |= !down;
                    g.window.request_redraw();
                    // A press on a widget is the widget's, not the scene's.
                    if down && ui.covers(self.mouse) {
                        return;
                    }
                }
                let Some(g) = &self.gpu else { return };
                if state == ElementState::Pressed
                    && let Some(b) = self.button_at(g)
                {
                    match b {
                        0 => self.skip(-1),
                        2 => self.next(),
                        _ => self.toggle(),
                    }
                    return;
                }
                // Click on the glass player bar's progress line to seek.
                if state == ElementState::Pressed && self.style != EXPRESSIVE && !self.mini_mode && !self.pill_mode() {
                    let (bar, _, _) = self.bar(g);
                    let k = look::scale(&g.window, &self.config);
                    let side = bar[3] - 16.0 * k;
                    let x0 = bar[0] + 18.0 * k + side + 14.0 * k;
                    let x1 = bar[0] + bar[2] - bar[3] * 0.5;
                    let y0 = bar[1] + bar[3] - 18.0 * k;
                    let y1 = bar[1] + bar[3];
                    if self.mouse[0] >= x0 && self.mouse[0] <= x1 && self.mouse[1] >= y0 && self.mouse[1] <= y1 && x1 > x0 {
                        self.seek_to((self.mouse[0] - x0) / (x1 - x0));
                        return;
                    }
                }
                let [x, y, w, h] = self.rect;
                let [mx, my] = self.mouse;
                let inside = self.style != EXPRESSIVE && !self.pill_mode() && mx >= x && my >= y && mx <= x + w && my <= y + h;
                // A click on a song in the list plays it (or opens its album/playlist/mix link).
                let k = look::scale(&g.window, &self.config);
                let row = self.row_at(k);
                if state == ElementState::Pressed && let Some(row) = row {
                    if let Some(t) = self.tracks.get(row)
                        && t.link.is_none()
                        && let Some((rect, rad)) = self.song_cover_rect(row, k)
                    {
                        self.launch_cover_fly(t.video_id.clone(), rect, rad);
                    }
                    self.activate_row(row);
                    return;
                }
                // A drag ends: the panel's place is kept in the theme file.
                if state == ElementState::Released && self.drag.is_some() {
                    self.save_theme();
                }
                self.drag = (state == ElementState::Pressed && inside).then_some([mx - x, my - y]);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let step = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / 40.0,
                };
                if self.mods.alt_key() {
                    let vmax = self.vol_max();
                    if let Some(a) = &self.audio {
                        a.set_volume((a.volume() + step * 0.05 * vmax).clamp(0.0, vmax));
                    }
                } else if self.mods.shift_key() {
                    self.bend = (self.bend + step * 4.0).clamp(0.0, 120.0);
                } else if self.mods.control_key() {
                    self.blur = (self.blur + step * 2.0).clamp(0.0, 40.0);
                } else if self.style == 0 && !self.mini_mode && self.now_expanded && self.panel_lyrics {
                    self.panel_lyric_target -= step * 72.0;
                    self.panel_lyric_hand = Some(Instant::now());
                    g.window.request_redraw();
                } else if self.page == Page::Songs {
                    let k = look::scale(&g.window, &self.config);
                    let end = self.max_scroll(k);
                    self.scroll_to = (self.scroll_to - step * 72.0).clamp(0.0, end);
                } else if self.page == Page::Settings {
                    self.settings_scroll_to = (self.settings_scroll_to - step * 72.0).max(0.0);
                } else if self.page == Page::Home {
                    self.home_scroll_to = (self.home_scroll_to - step * 72.0).max(0.0);
                }
                if let Some(g) = &self.gpu {
                    g.window.request_redraw();
                }
                if self.mods.shift_key() || self.mods.control_key() {
                    self.save_theme();
                }
                self.title();
            }
            WindowEvent::RedrawRequested => {
                let t = Instant::now();
                self.draw();
                // A frame this long is a freeze the user feels: the trace names it.
                if t.elapsed().as_millis() >= 500 {
                    #[cfg(windows)]
                    trace(format_args!("slow frame: {:?}, capture {}, starting {}", t.elapsed(), self.capture.is_some(), self.capture_starting.is_some()));
                    #[cfg(not(windows))]
                    trace(format_args!("slow frame: {:?}", t.elapsed()));
                }
            }
            _ => {}
        }
    }

    // While a song plays, wake when the progress or the lyrics move (see `next_change`),
    // or when a debounced resize settles so the swapchain reconfigures at native resolution.
    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        if self.quit {
            self.quit = false;
            self.save_on_exit();
            el.exit();
            return;
        }
        let unseen = self.unseen();
        if unseen {
            // shortcut: the demo list's own clock stands still meanwhile (there is no sound to keep up with).
            self.advance();
            self.due = None;
        }
        // A song the pointer rests on gets its link now, so a click starts it sooner.
        let now = Instant::now();
        self.rest.over(self.under.as_deref(), now);
        if let Some(id) = self.rest.take(now) {
            self.look_ahead(vec![id]);
        }
        self.tell_phones();
        self.sync_small_windows(el);
        let alarm = self.check_alarm();
        let background = self.background();
        let saver = self.screen_saver();
        use winit::event_loop::ControlFlow;
        let tick = if self.loading {
            Some(Instant::now() + std::time::Duration::from_millis(100))
        } else {
            self.playing.then(|| Instant::now() + self.next_change())
        };
        let toast_end = self.status.as_ref().filter(|_| !unseen).map(|(_, t)| *t + std::time::Duration::from_millis(3600));
        let now = Instant::now();
        let expired = expire_thumb_retries(&mut self.thumbs_retry, &mut self.thumbs_asked, now);
        if expired && !unseen && let Some(g) = &self.gpu { g.window.request_redraw(); }
        self.draw_at = [self.due, tick, toast_end, self.sleep_until, self.thumbs_retry.values().copied().min(), self.capture_retry_at.filter(|t| *t > Instant::now()), #[cfg(windows)] self.capture_starting.as_ref().map(|(s, _)| s.deadline()).filter(|t| *t > Instant::now())].into_iter().flatten().min();
        let soonest = [self.draw_at, alarm, background, saver, self.rest.at()].into_iter().flatten().min();
        el.set_control_flow(match soonest {
            Some(t) => ControlFlow::WaitUntil(t),
            None => ControlFlow::Wait,
        });
    }

    fn new_events(&mut self, _: &ActiveEventLoop, cause: winit::event::StartCause) {
        if let winit::event::StartCause::ResumeTimeReached { requested_resume, .. } = cause
            // Not for the alarm's own look at the clock: nothing on screen moved.
            && self.draw_at.is_some_and(|t| t <= requested_resume)
            && let Some(g) = &self.gpu
        {
            g.window.request_redraw();
        }
    }
}
