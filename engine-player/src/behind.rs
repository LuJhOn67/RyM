//! What is behind the window: screen capture and the Hyprland glass.
use super::*;

impl App {
    /// Starts, keeps and stops the look at the screen behind the window (see capture.rs): on only
    /// while it is wanted (the switch, desktop glass, the liquid glass style, a visible window).
    #[cfg(windows)]
    pub(super) fn sync_capture(&mut self) {
        let ar = self.config.arabic;
        let see_through = self.see_through();
        let Some(g) = &mut self.gpu else { return };
        let hwnd = hwnd_of(&g.window);
        if !self.desktop_capture {
            self.capture_failed = false;
            self.capture_retry_at = None;
        }
        let unseen = self.tray.hidden || g.window.is_minimized() == Some(true);
        let want = self.desktop_capture && see_through && !unseen && !self.capture_failed;
        let pos = g.window.inner_position().unwrap_or_default();
        let size = g.window.inner_size();
        let centre = (pos.x + size.width as i32 / 2, pos.y + size.height as i32 / 2);
        // On another monitor now (or monitor handle became stale after disconnect/resize): reopen.
        let moved_away = self.capture.as_ref().is_some_and(|c| {
            c.needs_restart()
                || !(centre.0 >= c.origin[0] && centre.0 < c.origin[0] + c.size[0] as i32 && centre.1 >= c.origin[1] && centre.1 < c.origin[1] + c.size[1] as i32)
        });
        let restarting = want && moved_away;
        if (!want || moved_away) && self.capture.is_some() {
            trace(format_args!("capture stop: want {want}, moved_away {moved_away}, switch {}, failed {}, minimized {:?}, style {}, desktop_glass {}", self.desktop_capture, self.capture_failed, g.window.is_minimized(), self.style, self.desktop_glass));
            self.capture = None;
            if let (Some(h), false) = (hwnd, want) {
                let _ = capture::hide_from_capture(h, false);
            }
            g.glass.desk_tex.clear();
            g.glass.set_desk(&g.device, None);
        }
        if !want {
            // Not while the window goes away: Windows would show the frosting as a grey box in its place.
            if !unseen && let Some(tb) = &self.taskbar {
                tb.set_acrylic(true);
            }
            // A start still on its way is given up (never waited for). One that reopens (another
            // monitor) left the window hidden from screenshots: show it again.
            if self.capture_starting.take().is_some() && let Some(h) = hwnd {
                let _ = capture::hide_from_capture(h, false);
            }
            return;
        }
        // Windows is animating the window: stay in its picture, and look again just after.
        if capture::held() {
            self.capture_retry_at = Some(Instant::now() + std::time::Duration::from_millis(500));
        }
        if self.capture_retry_at.is_some_and(|t| Instant::now() < t) {
            return;
        }
        if self.capture.is_none() {
            // Starting takes a moment, and can take seconds (a game holding the screen): the
            // capture thread is asked on later frames, never waited for.
            let answer = match &mut self.capture_starting {
                Some((starting, _)) => match starting.poll() {
                    Some(answer) => answer,
                    None => return,
                },
                None => {
                    let begun = capture::adapter_luid(&g.device)
                        .ok_or_else(|| "not a Direct3D 12 device".to_string())
                        .and_then(|luid| {
                            let wake = self.wake.clone();
                            capture::Capture::start(luid, centre, move || {
                                if let Some(w) = &wake {
                                    let _ = w.send_event(UserEvent::Wake);
                                }
                            })
                        });
                    match begun {
                        Ok(starting) => {
                            self.capture_starting = Some((starting, restarting));
                            return;
                        }
                        Err(e) => Err(e),
                    }
                }
            };
            // A reopen (other monitor) was asked for before the capture was dropped: remembered.
            let restarting = self.capture_starting.take().map_or(restarting, |(_, r)| r);
            let started = answer.and_then(|c| c.import(&g.device).map(|t| (c, t)));
            // Left out of its own picture (and of screenshots and recordings, see the toast); if
            // that fails the glass would see itself, so the capture is not used.
            let started = started.and_then(|(c, tex)| match hwnd.map_or(Err("no window handle".to_string()), |h| capture::hide_from_capture(h, true)) {
                Ok(()) => Ok((c, tex)),
                Err(e) => Err(e),
            });
            match started {
                Ok((c, tex)) => {
                    trace(format_args!("capture on: monitor {}x{} at {:?}", c.size[0], c.size[1], c.origin));
                    g.glass.desk_tex = tex;
                    self.capture = Some(c);
                    // The glass bends the real screen now: no Acrylic frosting under it.
                    if let Some(tb) = &self.taskbar {
                        tb.set_acrylic(false);
                    }
                    self.capture_retry_at = None;
                }
                Err(e) => {
                    trace(format_args!("capture failed: {e}"));
                    // A restart (other monitor) keeps the old hiding on; no capture, so show the window again.
                    if let Some(h) = hwnd {
                        let _ = capture::hide_from_capture(h, false);
                    }
                    if restarting || self.capture_retry_at.is_some() {
                        self.capture_retry_at = Some(Instant::now() + std::time::Duration::from_secs(2));
                        return;
                    }
                    self.capture_failed = true;
                    let msg = if ar { format!("ما اشتغل التقاط سطح المكتب: {e}") } else { format!("Desktop capture did not start: {e}") };
                    self.status = Some((msg, Instant::now()));
                    return;
                }
            }
        }
        if let Some(c) = &self.capture {
            c.set_window(hwnd.unwrap_or(0), pos.x, pos.y, size.width as i32, size.height as i32);
            if c.total() > 0 && g.glass.desk_idx != Some(c.published()) {
                g.glass.set_desk(&g.device, Some(c.published()));
            }
        }
    }

    #[cfg(target_os = "linux")]
    pub(super) fn sync_capture(&mut self) {
        if let Some(glass) = self.gpu.as_mut().and_then(|g| g.kwin_glass.as_mut()) {
            glass.refresh();
        }
        let enabled = self.see_through();
        if let Some(glass) = self.gpu.as_mut().and_then(|g| g.kwin_glass.as_mut()) {
            glass.set_enabled(enabled);
        }
        self.sync_hyprglass();
    }

    #[cfg(not(any(windows, target_os = "linux")))]
    pub(super) fn sync_capture(&mut self) {}

    /// The blur, bend and dispersion of the desktop behind are HyprGlass's to draw, so the sliders
    /// are handed to it (it only dresses this program's windows), as they move.
    /// shortcut: a Hyprland config reload resets them until a slider moves or RyM restarts.
    #[cfg(target_os = "linux")]
    pub(super) fn sync_hyprglass(&mut self) {
        if !self.gpu.as_ref().is_some_and(|g| g.hyprland_refraction) {
            return;
        }
        let now = [self.blur, self.bend, self.disp];
        if self.hypr_sent == Some(now) {
            return;
        }
        self.hypr_sent = Some(now);
        match linux::hyprland_request(&format!("/eval {}", hyprglass_config(now))) {
            Ok(reply) => trace(format_args!("HyprGlass: {reply}")),
            Err(e) => trace(format_args!("HyprGlass not told: {e}")),
        }
    }
}
