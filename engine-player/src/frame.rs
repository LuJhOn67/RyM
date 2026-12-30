//! Drawing one frame.
use super::*;

impl App {
    pub(super) fn draw(&mut self) {
        // Hidden by the clock: `about_to_wait` keeps the songs going.
        if self.tray.hidden {
            return;
        }
        let t0 = Instant::now();
        // Wayland names the window's monitor only once the window is on it, so not when it opens.
        #[cfg(target_os = "linux")]
        if let Some(mhz) = self.gpu.as_ref().and_then(|g| g.window.current_monitor()?.refresh_rate_millihertz()) {
            let gap = std::time::Duration::from_secs(1000) / mhz.max(1);
            if gap != self.gap {
                trace(format_args!("screen: {} Hz", mhz / 1000));
                self.gap = gap;
            }
        }
        // At most one draw per screen refresh, but never hold back a resize.
        let resizing = self.gpu.as_ref().is_some_and(|g| g.force_fit || [g.config.width, g.config.height] != g.desired);
        let focused = self.gpu.as_ref().is_some_and(|g| g.window.has_focus());
        let gap = frame_gap(self.gap, self.rain_only, focused, self.fps_limit);
        if !resizing && self.bench.is_none() && t0 < self.slot + gap {
            self.due = Some(self.slot + gap);
            return;
        }
        self.due = None;
        // Real time for the song; at most a 30th of a second per step for the springs.
        let real = self.last.elapsed().as_secs_f32().min(1.0);
        let dt = real.min(1.0 / 30.0);
        self.last = Instant::now();
        self.slot = pace(self.slot, t0, gap);
        self.advance();
        if let Some(g) = &mut self.gpu
            && (g.force_fit || [g.config.width, g.config.height] != g.desired)
        {
            g.config.width = g.desired[0];
            g.config.height = g.desired[1];
            g.fit();
        }
        let Some(g) = &self.gpu else { return };
        let (bar, centres, size) = self.bar(g);
        let over = self.button_at(g);
        for (i, s) in self.hover.iter_mut().enumerate() {
            s.step(if over == Some(i) { 1.0 } else { 0.0 }, dt);
        }
        let k = look::scale(&g.window, &self.config);
        let (sw, sh) = (g.config.width as f32, g.config.height as f32);
        self.build_ui(sw, sh, k, dt);
        if let Some(mut ak) = self.accesskit.take() {
            ak.update_if_active(|| self.a11y_tree());
            self.accesskit = Some(ak);
        }
        self.sync_capture();
        let Some(g) = &self.gpu else { return };
        // A place saved for a bigger window: at least 40 px of the panel stays in sight.
        self.rect[0] = self.rect[0].clamp(40.0 - self.rect[2], (sw - 40.0).max(0.0));
        self.rect[1] = self.rect[1].clamp(40.0 - self.rect[3], (sh - 40.0).max(0.0));
        // The shader's numbers: 0 liquid glass, 4 expressive, +10 over the desktop.
        let style_val = if self.style == EXPRESSIVE { 4.0 } else { 0.0 } + if self.see_through() { 10.0 } else { 0.0 };
        // HEARTBEAT is the highest effect bit: a theme that beats takes the bass too.
        let beats = self.config.aurora || self.look.deco[3] >= glass::HEARTBEAT;
        let aurora_bass = if self.style == 0 && beats && !self.config.less_motion {
            let b = self.audio.as_ref().map_or(0.0, |a| a.bands().0);
            b.max(0.08)
        } else {
            0.0
        };
        let mut u = glass::Uniforms {
            screen: [sw, sh],
            bg: g.bg_size,
            mouse: self.mouse,
            blur: self.blur,
            bend: self.bend,
            disp: self.disp,
            band: 34.0 * k,
            surface: aurora_bass,
            merge: 40.0 * k,
            progress: (self.at / self.length()).min(1.0),
            k,
            style: style_val,
            tint: glass::rgb(self.look.bg.unwrap_or(self.tint)),
            deco: self.look.deco,
            ..Default::default()
        };
        u.deco[2] = if self.config.less_motion { 0.0 } else { self.at * 1000.0 * self.look.deco[2] };
        // Expressive: the window is the scheme's surface, the panels its container.
        if let Some(r) = self.roles() {
            u.surface = r.surface as f32;
            u.tint = r.surface_container as f32;
        }
        // Shapes: the panel and the bar (layer 0), the buttons (layer 1), the rest unused.
        let pills = self.pill_mode();
        let mut rects = vec![self.rect, bar];
        let mut info = vec![[if self.style == EXPRESSIVE { 28.0 } else { 36.0 } * k, 0.0, 0.0, 0.0], [bar[3] / 2.0, 0.0, 0.0, 0.0]];
        if pills {
            // Liquid glass: the two capsules (layer 0) and the sliding tab inside the top one (layer 1).
            let [top, low, tab] = self.pills;
            rects = vec![top, low, tab];
            info = vec![[top[3] / 2.0, 0.0, 0.0, 0.0], [low[3] / 2.0, 0.0, 0.0, 0.0], [tab[3] / 2.0, if tab[2] > 0.0 { 1.0 } else { -1.0 }, 0.0, 0.0]];
        } else {
            for (i, c) in centres.iter().enumerate() {
                let s = size * (1.0 + 0.2 * self.hover[i].x);
                rects.push([c[0] - s / 2.0, c[1] - s / 2.0, s, s]);
                let icon = [1.0, if self.playing { 3.0 } else { 2.0 }, 4.0][i];
                info.push([s / 2.0, 1.0, icon, self.hover[i].x.clamp(0.0, 1.0)]);
            }
        }
        // Where each draw can change a pixel: the glass with its shadow (gone 110 px out), the
        // bar, the panel's text, the whole window. Scissored to that, the rest isn't shaded.
        let around = |rs: &[[f32; 4]], m: f32| {
            let x0 = rs.iter().map(|r| r[0]).fold(f32::MAX, f32::min) - m;
            let y0 = rs.iter().map(|r| r[1]).fold(f32::MAX, f32::min) - m;
            let x1 = rs.iter().map(|r| r[0] + r[2]).fold(f32::MIN, f32::max) + m;
            let y1 = rs.iter().map(|r| r[1] + r[3]).fold(f32::MIN, f32::max) + m;
            [x0, y0, x1, y1]
        };
        let layer = |n: f32| -> Vec<[f32; 4]> { rects.iter().zip(&info).filter(|(_, i)| i[1] == n).map(|(r, _)| *r).collect() };
        let (l0, l1) = (layer(0.0), layer(1.0));
        let (glass0, glass1, mut on_bar, mut on_panel) = (if l0.is_empty() { [0.0; 4] } else { around(&l0, 120.0) }, if l1.is_empty() { [0.0; 4] } else { around(&l1, 120.0) }, around(&[bar], 0.0), around(&[self.rect], 0.0));
        if pills {
            // The song and the progress are drawn by the UI layer; the old panel's text isn't shown.
            (on_bar, on_panel) = ([0.0; 4], [0.0; 4]);
        }
        rects.resize(8, [0.0; 4]);
        info.resize(8, [0.0, -1.0, 0.0, 0.0]);
        // The context menu's pane: the last shape, on a layer only its own shader reads.
        let menu = self.ui.as_ref().and_then(|u| u.menu_card);
        if let Some(card) = menu {
            rects[7] = card;
            info[7] = [18.0 * k, 2.0, 0.0, 0.0];
        }
        // The theme's corners on the glass too (a shape's first number is its radius).
        let round = self.look.round.unwrap_or(1.0);
        info.iter_mut().for_each(|i| i[0] *= round);
        // The screen behind the window: its corner in the monitor's pixels, and whether a picture is in.
        // A maximized or full-screen window has no edges to bend at.
        let edged = !g.window.is_maximized() && g.window.fullscreen().is_none();
        #[cfg(target_os = "linux")]
        let hypr_flag = if g.hyprland_refraction { glass::HYPRLAND_GLASS } else { 0.0 };
        #[cfg(not(target_os = "linux"))]
        let hypr_flag = 0.0;
        let flags = glass::flags(g.config.format.is_srgb(), self.song_color, self.look.light) + if edged { glass::EDGES } else { 0.0 } + if self.look.bg.is_some() { glass::THEMED } else { 0.0 } + hypr_flag;
        #[cfg(windows)]
        let cap = match &self.capture {
            Some(c) if c.total() > 0 && g.glass.desk_idx.is_some() => {
                let p = g.window.inner_position().unwrap_or_default();
                [(p.x - c.origin[0]) as f32, (p.y - c.origin[1]) as f32, 1.0, flags]
            }
            _ => [0.0, 0.0, 0.0, flags],
        };
        #[cfg(target_os = "linux")]
        let cap = if self.see_through() { [1.0 - self.clear, 0.0, 0.0, flags + glass::COMPOSITOR_DESKTOP] } else { [0.0, 0.0, 0.0, flags] };
        #[cfg(not(any(windows, target_os = "linux")))]
        let cap = [0.0, 0.0, 0.0, flags];
        // The drops fall on the glass shapes and on what the UI drew this frame (covers, buttons).
        if rains(self.rain_on, self.style, self.rain_amount, self.drops.wet()) {
            let mut shapes: Vec<drops::Shape> = rects.iter().zip(&info).filter(|(r, i)| (0.0..2.0).contains(&i[1]) && r[2] > 0.0).map(|(r, i)| (*r, i[0].min(r[3] / 2.0))).collect();
            if let Some(ui) = &self.ui {
                shapes.extend(ui.obstacles.iter().filter(|(r, _)| r[2] * r[3] < sw * sh * 0.6));
            }
            let pointer = if self.cursor_in { self.mouse } else { [-9999.0; 2] };
            self.drops.update(real, self.rain_amount * RAIN_RATE, [sw, sh], k, &shapes, pointer);
        } else {
            self.drops = Default::default();
        }
        let drops = self.drops.instances(k);
        u.cap = cap;
        u.rect.copy_from_slice(&rects);
        u.info.copy_from_slice(&info);
        if let Some(g) = &mut self.gpu {
            g.glass.write(&g.queue, &u, &drops);
        }
        let (Some(g), Some(ui)) = (&mut self.gpu, &mut self.ui) else { return };

        let frame = match g.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f) | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            // The surface must be set up again: once, then draw.
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                if let Some(g) = &mut self.gpu {
                    g.force_fit = true;
                    g.window.request_redraw();
                }
                return;
            }
            // Minimized or busy: nothing to draw now; Windows sends a redraw when it shows again.
            _ => return,
        };
        let view = frame.texture.create_view(&Default::default());
        let mut enc = g.device.create_command_encoder(&Default::default());
        // Expressive and mini-player draw their own panels/bars with the UI layer: no glass.
        let flat = self.style == EXPRESSIVE || self.mini_mode;
        let areas = if flat { glass::Areas::default() } else { glass::Areas { glass0, bar: on_bar, glass1, text: on_panel } };
        // The pages' content goes into the scene, so the glass bends it.
        #[cfg(windows)]
        let serial = self.capture.as_ref().map_or(0, |c| c.total());
        #[cfg(not(windows))]
        let serial = 0;
        g.glass.behind_cached(&g.device, &g.queue, &mut enc, ui, &areas, serial);
        let shot_readback = if self.take_screenshot {
            self.take_screenshot = false;
            let is_8bit = matches!(
                g.config.format,
                wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb | wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Rgba8UnormSrgb
            );
            if !is_8bit {
                let msg = if self.config.arabic { "صيغة الشاشة غير مدعومة للسكرين شوت" } else { "Unsupported surface format for screenshot" };
                self.status = Some((msg.to_string(), Instant::now()));
                None
            } else {
                let (tw, th) = (g.config.width.max(1), g.config.height.max(1));
                let shot_tex = g.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("screenshot"),
                    size: wgpu::Extent3d { width: tw, height: th, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: g.config.format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                });
                let shot_view = shot_tex.create_view(&Default::default());
                g.glass.onto(&g.device, &g.queue, &mut enc, ui, &areas, &shot_view);
                let bpr = (tw * 4).div_ceil(256) * 256;
                let buf = g.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("screenshot-buf"),
                    size: (bpr as u64) * (th as u64),
                    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                    mapped_at_creation: false,
                });
                enc.copy_texture_to_buffer(
                    wgpu::TexelCopyTextureInfo { texture: &shot_tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                    wgpu::TexelCopyBufferInfo { buffer: &buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(bpr), rows_per_image: Some(th) } },
                    wgpu::Extent3d { width: tw, height: th, depth_or_array_layers: 1 },
                );
                Some((buf, tw, th, bpr, matches!(g.config.format, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb)))
            }
        } else {
            None
        };
        g.glass.onto(&g.device, &g.queue, &mut enc, ui, &areas, &view);
        ui.end();
        g.queue.submit([enc.finish()]);
        let t1 = Instant::now();
        g.queue.present(frame);
        if self.config.perf_badge && self.perf.frame(Instant::now(), t0.elapsed()) {
            self.perf.text += &format!(" · {} MB", win::working_set() >> 20);
        }
        if let Some((buf, tw, th, bpr, is_bgra)) = shot_readback {
            buf.slice(..).map_async(wgpu::MapMode::Read, |_| {});
            let _ = g.device.poll(wgpu::PollType::wait_indefinitely());
            if let Ok(mapped) = buf.slice(..).get_mapped_range() {
                let mut rgba = Vec::with_capacity((tw * th * 4) as usize);
                for y in 0..th as usize {
                    let row = &mapped[y * bpr as usize..y * bpr as usize + (tw * 4) as usize];
                    for px in row.as_chunks::<4>().0 {
                        if is_bgra {
                            rgba.extend_from_slice(&[px[2], px[1], px[0], 255]);
                        } else {
                            rgba.extend_from_slice(&[px[0], px[1], px[2], 255]);
                        }
                    }
                }
                drop(mapped);
                buf.unmap();
                let copied = win::copy_rgba_to_clipboard(&rgba, tw, th);
                let dir = std::env::var_os("USERPROFILE")
                    .or_else(|| std::env::var_os("HOME"))
                    .map(|h| std::path::PathBuf::from(h).join("Pictures"))
                    .unwrap_or_else(|| std::path::PathBuf::from("."));
                let name = format!("RyM-{}.png", chrono::Local::now().format("%Y%m%d-%H%M%S-%3f"));
                let path = dir.join(&name);
                let (tx, wake) = (self.tx.clone(), self.wake.clone());
                // Encode PNG on a background worker and report the real result back to the toast.
                self.rt.spawn_blocking(move || {
                    let res = std::fs::create_dir_all(&dir)
                        .map_err(|e| e.to_string())
                        .and_then(|()| image::save_buffer(&path, &rgba, tw, th, image::ColorType::Rgba8).map_err(|e| e.to_string()))
                        .map(|()| name);
                    let _ = tx.send(Got::Screenshot(res, copied));
                    if let Some(w) = wake {
                        let _ = w.send_event(UserEvent::Wake);
                    }
                });
            }
        }
        trace(format_args!("frame {:.1} ms, present {:.1} ms", t1.duration_since(t0).as_secs_f64() * 1e3, t1.elapsed().as_secs_f64() * 1e3));
        if let Some((start, frames)) = &mut self.bench {
            *frames += 1;
            if start.elapsed().as_secs() >= 5 {
                println!("bench: {:.0} frames/s at {}x{}", *frames as f64 / start.elapsed().as_secs_f64(), g.config.width, g.config.height);
                std::process::exit(0);
            }
            g.window.request_redraw();
        }
        // Keep drawing while any spring is still moving.
        let exp_target = if pills && self.now_expanded { 1.0 } else { 0.0 };
        let search_target = if pills && self.search_open { 1.0 } else { 0.0 };
        let pill_springs = pills
            && (self.like_pop.moving(0.0)
                || self.play_pop.moving(0.0)
                || self.expand_anim.moving(exp_target)
                || self.search_anim.moving(search_target)
                || self.hover.iter().any(|s| s.v.abs() > 0.002));
        if pill_springs || self.hover.iter().enumerate().any(|(i, s)| s.moving(if over == Some(i) { 1.0 } else { 0.0 })) {
            g.window.request_redraw();
        }
    }
}
