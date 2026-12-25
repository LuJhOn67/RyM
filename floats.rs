//! RyM's two small windows: the sung line above the other windows, and the desktop widget on the
//! wallpaper. Each has its own surface and UI on the player's graphics device.

use super::*;
use winit::window::{WindowId, WindowLevel};

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Lyrics,
    Desk,
}

/// The window's size in logical pixels.
fn wanted_size(kind: Kind, cd_only: bool, cd: u32) -> [f32; 2] {
    match (kind, cd_only) {
        (Kind::Lyrics, _) => [760.0, 120.0],
        (Kind::Desk, true) => [cd.clamp(120, 480) as f32 + 92.0; 2],
        (Kind::Desk, false) => [530.0, 330.0],
    }
}

fn next_size(now: u32) -> u32 {
    const SIZES: [u32; 5] = [160, 220, 280, 340, 420];
    let at = SIZES.iter().position(|v| *v == now).unwrap_or(1);
    SIZES[(at + 1) % SIZES.len()]
}

/// Where a window starts, in screen pixels: `screen` is x, y, width, height.
fn spot(kind: Kind, side: &str, screen: [i32; 4], size: [i32; 2]) -> [i32; 2] {
    let [sx, sy, sw, sh] = screen;
    let [w, h] = size;
    match kind {
        Kind::Lyrics => [sx + (sw - w) / 2, sy + sh - h - 80],
        Kind::Desk => [if side == "left" { sx + 12 } else { sx + sw - w - 12 }, sy + (sh - h) / 2],
    }
}

/// What a small window last drew: it is drawn again only when this changes.
#[derive(Debug, Clone, PartialEq)]
struct Shown {
    ticket: u64,
    line: Option<usize>,
    playing: bool,
    up: Vec<String>,
    arabic: bool,
    tint: [u8; 3],
}

struct Small {
    kind: Kind,
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    ui: ui::Ui,
    mouse: [f32; 2],
    pressed: bool,
    down: bool,
    /// The size and side it was placed for: a change in Settings places it again.
    placed: ([f32; 2], String),
    shown: Option<Shown>,
    ak: Option<accesskit_winit::Adapter>,
}

/// What a click in a small window asked for.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Do {
    Close,
    Toggle,
    Next,
    Prev,
    Dim,
    Lock,
}

/// Every button, in the order of their screen reader ids (from `BUTTONS`).
const ASKS: [Do; 6] = [Do::Close, Do::Toggle, Do::Next, Do::Prev, Do::Dim, Do::Lock];
const BUTTONS: u64 = 10;

fn asked_of(id: accesskit::NodeId) -> Option<Do> {
    ASKS.get(id.0.checked_sub(BUTTONS)? as usize).copied()
}

/// What a screen reader finds in a small window: its text, then its buttons.
fn small_tree(says: &str, buttons: &[(Do, &str)]) -> accesskit::TreeUpdate {
    use accesskit::{Action, Node, NodeId, Role, TreeId, TreeInfo, TreeUpdate};
    let (root, text) = (NodeId(1), NodeId(2));
    let mut label = Node::new(Role::Label);
    label.set_label(says);
    let mut nodes = vec![(text, label)];
    for &(what, name) in buttons {
        let mut n = Node::new(Role::Button);
        n.set_label(name);
        n.add_action(Action::Click);
        nodes.push((NodeId(BUTTONS + ASKS.iter().position(|a| *a == what).unwrap_or(0) as u64), n));
    }
    let mut window = Node::new(Role::Window);
    window.set_label("RyM");
    window.set_children(nodes.iter().map(|n| n.0).collect::<Vec<_>>());
    nodes.insert(0, (root, window));
    TreeUpdate { nodes, tree: Some(TreeInfo::new(root)), tree_id: TreeId::ROOT, focus: root }
}

#[derive(Default)]
pub(super) struct Floats {
    windows: Vec<Small>,
    /// The widget was dragged: its place is saved when the pointer leaves it.
    moved: bool,
}

impl Floats {
    pub(super) fn has_desk(&self) -> bool {
        self.windows.iter().any(|w| w.kind == Kind::Desk)
    }
}

impl App {
    /// Opens, closes, sizes and redraws the small windows to match the settings and the song.
    pub(super) fn sync_small_windows(&mut self, el: &ActiveEventLoop) {
        for (kind, wanted) in [(Kind::Lyrics, self.config.lyrics_overlay), (Kind::Desk, self.config.desk_widget)] {
            let at = self.floats.windows.iter().position(|w| w.kind == kind);
            match (wanted, at) {
                (true, None) if self.gpu.is_some() => match self.open_small(el, kind) {
                    Ok(w) => self.floats.windows.push(w),
                    Err(e) => {
                        // Off until turned on again, so it isn't retried every moment.
                        self.set_small(kind, false);
                        self.toast(e);
                    }
                },
                (false, Some(i)) => {
                    self.keep_desk_place();
                    self.floats.windows.remove(i);
                }
                _ => {}
            }
        }
        if self.floats.windows.is_empty() {
            return;
        }
        let at = self.at + self.lyrics_offset;
        let now = Shown { ticket: self.ticket, line: self.lyrics.iter().rposition(|(t, _)| *t <= at), playing: self.playing, up: self.tracks.iter().skip(self.song + 1).take(4).map(|t| t.title.clone()).collect(), arabic: self.config.arabic, tint: self.tint };
        let (cd_only, cd, side) = (self.config.desk_cd_only, self.config.desk_size, self.config.desk_side.clone());
        let mut changed = Vec::new();
        for (i, w) in self.floats.windows.iter_mut().enumerate() {
            let size = wanted_size(w.kind, cd_only, cd);
            if w.placed != (size, side.clone()) {
                w.placed = (size, side.clone());
                let _ = w.window.request_inner_size(winit::dpi::LogicalSize::new(size[0], size[1]));
                if w.kind == Kind::Desk {
                    dock(&w.window, w.kind, &side, size);
                }
                w.shown = None;
            }
            if w.shown.as_ref() != Some(&now) {
                w.shown = Some(now.clone());
                w.window.request_redraw();
                changed.push(i);
            }
        }
        for i in changed {
            self.read_out(i);
        }
    }

    /// Hands a small window's text and buttons to the screen reader, if one is listening.
    fn read_out(&mut self, i: usize) {
        let (says, buttons) = self.small_reading(self.floats.windows[i].kind);
        if let Some(ak) = &mut self.floats.windows[i].ak {
            ak.update_if_active(|| small_tree(&says, &buttons));
        }
    }

    fn small_reading(&self, kind: Kind) -> (String, Vec<(Do, &'static str)>) {
        let close = (Do::Close, self.tr("إغلاق", "Close"));
        let (title, artist) = self.tracks.get(self.song).map_or(("♪", ""), |t| (t.title.as_str(), t.artist.as_str()));
        match kind {
            Kind::Lyrics => {
                let at = self.at + self.lyrics_offset;
                let line = self.lyrics.iter().rfind(|(t, _)| *t <= at).map_or(title, |l| l.1.as_str());
                (line.to_string(), vec![close])
            }
            Kind::Desk => {
                let play = if self.playing { self.tr("إيقاف مؤقت", "Pause") } else { self.tr("تشغيل", "Play") };
                let lock = if self.config.desk_locked { self.tr("فك", "Unlock") } else { self.tr("ثبّت", "Lock") };
                let buttons = vec![
                    (Do::Prev, self.tr("السابقة", "Previous")),
                    (Do::Toggle, play),
                    (Do::Next, self.tr("التالية", "Next")),
                    (Do::Dim, self.tr("السطوع", "Brightness")),
                    (Do::Lock, lock),
                    close,
                ];
                (format!("{title} - {artist}"), buttons)
            }
        }
    }

    pub(super) fn is_small_window(&self, id: WindowId) -> bool {
        self.floats.windows.iter().any(|w| w.window.id() == id)
    }

    pub(super) fn small_a11y(&mut self, e: accesskit_winit::Event) {
        let Some(i) = self.floats.windows.iter().position(|w| w.window.id() == e.window_id) else { return };
        match e.window_event {
            accesskit_winit::WindowEvent::InitialTreeRequested => self.read_out(i),
            accesskit_winit::WindowEvent::ActionRequested(req) if req.action == accesskit::Action::Click => {
                if let Some(asked) = asked_of(req.target_node) {
                    self.small_do(self.floats.windows[i].kind, asked);
                }
            }
            _ => {}
        }
    }

    fn set_small(&mut self, kind: Kind, on: bool) {
        match kind {
            Kind::Lyrics => self.config.lyrics_overlay = on,
            Kind::Desk => self.config.desk_widget = on,
        }
    }

    fn open_small(&mut self, el: &ActiveEventLoop, kind: Kind) -> Result<Small, String> {
        let size = wanted_size(kind, self.config.desk_cd_only, self.config.desk_size);
        let attrs = Window::default_attributes()
            .with_title(if kind == Kind::Lyrics { "RyM floating lyrics" } else { "RyM widget" })
            .with_decorations(false)
            .with_resizable(false)
            .with_active(false)
            .with_window_level(if kind == Kind::Lyrics { WindowLevel::AlwaysOnTop } else { WindowLevel::AlwaysOnBottom })
            // As the main window: see-through through DirectComposition on Windows.
            .with_transparent(cfg!(not(windows)))
            .with_visible(false)
            .with_inner_size(winit::dpi::LogicalSize::new(size[0], size[1]));
        #[cfg(windows)]
        let attrs = {
            use winit::platform::windows::WindowAttributesExtWindows as _;
            attrs.with_skip_taskbar(true).with_no_redirection_bitmap(std::env::var_os("WGPU_BACKEND").is_none()).with_border_color(None)
        };
        let window = Arc::new(el.create_window(attrs).map_err(|e| e.to_string())?);
        // The screen reader's adapter has to be there before the window first shows.
        let ak = self.wake.clone().map(|proxy| accesskit_winit::Adapter::with_event_loop_proxy(el, &window, proxy));
        let Some(g) = &self.gpu else { return Err("no graphics yet".into()) };
        let surface = g.instance.create_surface(window.clone()).map_err(|e| e.to_string())?;
        let pixels = window.inner_size();
        let mut config = surface.get_default_config(&g.adapter, pixels.width.max(1), pixels.height.max(1)).ok_or("this window can't be drawn")?;
        let modes = surface.get_capabilities(&g.adapter).alpha_modes;
        if let Some(mode) = [wgpu::CompositeAlphaMode::PreMultiplied, wgpu::CompositeAlphaMode::PostMultiplied].into_iter().find(|m| modes.contains(m)) {
            config.alpha_mode = mode;
        }
        surface.configure(&g.device, &config);
        let ui = ui::Ui::new(&g.device, config.format, &g.glass.views[2]);
        let side = self.config.desk_side.clone();
        match self.config.desk_place.filter(|_| kind == Kind::Desk) {
            // A saved place, if it is still on a screen.
            Some((x, y)) if el.available_monitors().any(|m| x >= m.position().x - 40 && y >= m.position().y - 40 && x < m.position().x + m.size().width as i32 - 40 && y < m.position().y + m.size().height as i32 - 40) => {
                window.set_outer_position(winit::dpi::PhysicalPosition::new(x, y));
            }
            _ => dock(&window, kind, &side, size),
        }
        window.set_visible(true);
        window.request_redraw();
        Ok(Small { kind, window, surface, config, ui, mouse: [-1.0; 2], pressed: false, down: false, placed: (size, side), shown: None, ak })
    }

    /// Saves where the widget was dragged to.
    pub(super) fn keep_desk_place(&mut self) {
        if std::mem::take(&mut self.floats.moved) {
            self.save_config();
        }
    }

    /// An event of one of the small windows; false: it is the main window's.
    pub(super) fn small_window_event(&mut self, id: WindowId, event: &WindowEvent) -> bool {
        let Some(i) = self.floats.windows.iter().position(|w| w.window.id() == id) else { return false };
        let w = &mut self.floats.windows[i];
        if let Some(ak) = &mut w.ak {
            ak.process_event(&w.window, event);
        }
        match event {
            WindowEvent::CursorMoved { position, .. } => {
                w.mouse = [position.x as f32, position.y as f32];
                w.window.request_redraw();
            }
            WindowEvent::CursorLeft { .. } => {
                (w.mouse, w.down) = ([-1.0; 2], false);
                w.window.request_redraw();
                self.keep_desk_place();
            }
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => {
                w.down = *state == ElementState::Pressed;
                // Kept until drawn: a quick tap is down and up again before the next frame.
                w.pressed |= w.down;
                w.window.request_redraw();
            }
            WindowEvent::Moved(p) if w.kind == Kind::Desk && w.shown.is_some() => {
                self.config.desk_place = Some((p.x, p.y));
                self.floats.moved = true;
            }
            WindowEvent::Resized(s) if s.width > 0 && s.height > 0 => {
                (w.config.width, w.config.height) = (s.width, s.height);
                if let Some(g) = &self.gpu {
                    w.surface.configure(&g.device, &w.config);
                }
                w.window.request_redraw();
            }
            WindowEvent::CloseRequested => {
                let kind = w.kind;
                self.set_small(kind, false);
                self.save_config();
            }
            WindowEvent::RedrawRequested => self.draw_small(i),
            _ => {}
        }
        true
    }

    fn draw_small(&mut self, i: usize) {
        let Some(mut fonts) = self.fonts.take() else { return };
        let mut w = self.floats.windows.remove(i);
        let asked = self.paint_small(&mut w, &mut fonts);
        self.fonts = Some(fonts);
        // Anywhere that isn't a button drags the window.
        // Not after the button is up again: the window would stick to the pointer.
        if w.pressed && w.down && asked.is_none() && !w.ui.covers(w.mouse) && !(w.kind == Kind::Desk && self.config.desk_locked) {
            let _ = w.window.drag_window();
            w.down = false;
        }
        w.pressed = false;
        let kind = w.kind;
        self.floats.windows.insert(i, w);
        if let Some(asked) = asked {
            self.small_do(kind, asked);
        }
    }

    fn small_do(&mut self, kind: Kind, asked: Do) {
        match asked {
            Do::Close => {
                self.set_small(kind, false);
                self.save_config();
            }
            Do::Toggle => self.toggle(),
            Do::Next => self.next(),
            Do::Prev => self.skip(-1),
            Do::Dim => {
                self.config.desk_dim = (self.config.desk_dim + 1) % 3;
                self.save_config();
            }
            Do::Lock => {
                self.config.desk_locked = !self.config.desk_locked;
                self.save_config();
            }
        }
        for w in &mut self.floats.windows {
            w.shown = None;
        }
    }

    fn paint_small(&mut self, w: &mut Small, fonts: &mut FontSystem) -> Option<Do> {
        let k = w.window.scale_factor() as f32;
        let size = [w.config.width as f32, w.config.height as f32];
        (w.ui.mouse, w.ui.pressed, w.ui.down) = (w.mouse, w.pressed, w.down);
        w.ui.begin(k);
        let asked = match w.kind {
            Kind::Lyrics => self.lyrics_window(&mut w.ui, fonts, size, k),
            Kind::Desk => self.desk_window(&mut w.ui, fonts, size, k),
        };
        w.ui.end();
        if let Some(g) = &self.gpu {
            match w.surface.get_current_texture() {
                wgpu::CurrentSurfaceTexture::Success(frame) | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => {
                    let view = frame.texture.create_view(&Default::default());
                    let mut enc = g.device.create_command_encoder(&Default::default());
                    // Cleared to nothing: only what is drawn shows over the desktop.
                    enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("small window"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &view,
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
                        })],
                        ..Default::default()
                    });
                    for layer in 0..3 {
                        w.ui.render(&g.device, &g.queue, &mut enc, &view, size, layer);
                    }
                    g.queue.submit([enc.finish()]);
                    g.queue.present(frame);
                }
                // The surface must be set up again (the driver restarted, the screen changed).
                wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                    w.surface.configure(&g.device, &w.config);
                    w.window.request_redraw();
                }
                _ => {}
            }
        }
        w.ui.consumed();
        asked
    }

    fn lyrics_window(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, [sw, sh]: [f32; 2], k: f32) -> Option<Do> {
        ui.rect([0.0, 0.0, sw, sh], 18.0 * k, [0.055, 0.055, 0.078, 0.8]);
        let at = self.at + self.lyrics_offset;
        let line = self.lyrics.iter().rposition(|(t, _)| *t <= at);
        let song = self.tracks.get(self.song);
        let now = line.map(|i| self.lyrics[i].1.as_str()).unwrap_or_else(|| song.map_or("♪", |t| t.title.as_str()));
        let next = match line {
            Some(i) => self.lyrics.get(i + 1).map_or("", |l| l.1.as_str()),
            None => song.map_or("", |t| t.artist.as_str()),
        };
        centred(ui, fonts, now, [sw, 26.0 * k, 30.0], [1.0; 4], k);
        centred(ui, fonts, next, [sw, 76.0 * k, 19.0], [1.0, 1.0, 1.0, 0.55], k);
        ui.button(fonts, [sw - 34.0 * k, 6.0 * k, 28.0 * k, 24.0 * k], "×").then_some(Do::Close)
    }

    fn desk_window(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, [sw, sh]: [f32; 2], k: f32) -> Option<Do> {
        ui.fade = [1.0, 0.7, 0.45][usize::from(self.config.desk_dim % 3)];
        let cd_only = self.config.desk_cd_only;
        let (title, artist) = self.tracks.get(self.song).map_or(("♪", ""), |t| (t.title.as_str(), t.artist.as_str()));
        let play = if self.playing { "⏸" } else { "▶" };
        let lock = if self.config.desk_locked { self.tr("فك", "Unlock") } else { self.tr("ثبّت", "Lock") };
        let mut asked = None;
        let d = if cd_only { sw - 92.0 * k } else { 190.0 * k };
        let disc = if cd_only { [(sw - d) / 2.0, (sh - d) / 2.0, d, d] } else { [10.0 * k, (sh - d) / 2.0, d, d] };
        if !cd_only {
            ui.rect([0.0, 0.0, sw, sh], 22.0 * k, [0.055, 0.055, 0.078, 0.7]);
        }
        // shortcut: the disc stands still; turning it would redraw the desktop all the time.
        ui.record(disc, 0.0);
        let hole = d * 0.09;
        ui.rect([disc[0] + (d - hole) / 2.0, disc[1] + (d - hole) / 2.0, hole, hole], hole / 2.0, [0.04, 0.04, 0.06, 1.0]);
        let buttons = |ui: &mut ui::Ui, fonts: &mut FontSystem, x: f32, y: f32| {
            let mut pressed = None;
            for (n, (label, what)) in [("⏮", Do::Prev), (play, Do::Toggle), ("⏭", Do::Next)].into_iter().enumerate() {
                if ui.button(fonts, [x + n as f32 * 46.0 * k, y, 40.0 * k, 32.0 * k], label) {
                    pressed = Some(what);
                }
            }
            pressed
        };
        if cd_only {
            centred(ui, fonts, title, [sw, 14.0 * k, 14.0], [1.0; 4], k);
            asked = buttons(ui, fonts, (sw - 132.0 * k) / 2.0, sh - 40.0 * k).or(asked);
        } else {
            let (x, wide) = (214.0 * k, sw - 230.0 * k);
            ui.text(fonts, self.tr("يشتغل هسه", "NOW PLAYING"), x, 44.0 * k, 11.0, [1.0, 1.0, 1.0, 0.6], wide);
            ui.text(fonts, title, x, 62.0 * k, 18.0, [1.0; 4], wide);
            ui.text(fonts, artist, x, 90.0 * k, 13.0, [1.0, 1.0, 1.0, 0.7], wide);
            asked = buttons(ui, fonts, x, 118.0 * k).or(asked);
            ui.text(fonts, self.tr("بعدها", "UP NEXT"), x, 172.0 * k, 11.0, [1.0, 1.0, 1.0, 0.6], wide);
            for (n, t) in self.tracks.iter().skip(self.song + 1).take(4).enumerate() {
                ui.text(fonts, &format!("{} · {}", t.title, t.artist), x, (192.0 + n as f32 * 24.0) * k, 13.0, [1.0, 1.0, 1.0, 0.85], wide);
            }
        }
        // Lock, brightness and close, in the corner, only while the pointer is on the widget.
        if ui.mouse[0] >= 0.0 {
            let w = ui.measure(fonts, lock, 14.0)[0] + 18.0 * k;
            if ui.button(fonts, [sw - 66.0 * k - w, 44.0 * k, w, 26.0 * k], lock) {
                asked = Some(Do::Lock);
            }
            if ui.button(fonts, [sw - 62.0 * k, 44.0 * k, 28.0 * k, 26.0 * k], "☀") {
                asked = Some(Do::Dim);
            }
            if ui.button(fonts, [sw - 30.0 * k, 44.0 * k, 26.0 * k, 26.0 * k], "×") {
                asked = Some(Do::Close);
            }
        }
        asked
    }

    pub(super) fn float_rows(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, x: f32, mut y: f32, k: f32) -> f32 {
        let on = |app: &Self, v: bool| if v { app.tr("شغالة", "On") } else { app.tr("طافية", "Off") };
        let lyrics = format!("{}: {}", self.tr("الكلمات العائمة", "Floating lyrics"), on(self, self.config.lyrics_overlay));
        if super::extras::button_row(ui, fonts, x, y, k, &[&lyrics]).is_some() {
            self.config.lyrics_overlay = !self.config.lyrics_overlay;
            self.save_config();
        }
        y += 40.0 * k;
        let desk = format!("{}: {}", self.tr("ودجت سطح المكتب", "Desktop widget"), on(self, self.config.desk_widget));
        let look = if self.config.desk_cd_only { self.tr("بس القرص", "CD only") } else { self.tr("القرص والقائمة", "CD and list") };
        let size = format!("{} px", self.config.desk_size.clamp(120, 480));
        let side = if self.config.desk_side == "left" { self.tr("يسار", "Left") } else { self.tr("يمين", "Right") };
        let labels: &[&str] = if self.config.desk_widget { &[&desk, look, &size, side] } else { &[&desk] };
        if let Some(picked) = super::extras::button_row(ui, fonts, x, y, k, labels) {
            let c = &mut self.config;
            match picked {
                0 => c.desk_widget = !c.desk_widget,
                1 => c.desk_cd_only = !c.desk_cd_only,
                2 => c.desk_size = next_size(c.desk_size),
                _ => c.desk_side = if c.desk_side == "left" { "right".into() } else { "left".into() },
            }
            // A new side or size puts it back at its edge.
            if picked > 0 {
                c.desk_place = None;
            }
            self.save_config();
        }
        y + 40.0 * k
    }
}

fn centred(ui: &mut ui::Ui, fonts: &mut FontSystem, text: &str, [width, y, size]: [f32; 3], color: [f32; 4], k: f32) {
    let max = width - 48.0 * k;
    let w = ui.measure(fonts, text, size)[0].min(max);
    ui.text(fonts, text, (width - w) / 2.0, y, size, color, max);
}

fn dock(window: &Window, kind: Kind, side: &str, size: [f32; 2]) {
    let Some(m) = window.current_monitor().or_else(|| window.primary_monitor()) else { return };
    let (p, s, k) = (m.position(), m.size(), window.scale_factor() as f32);
    let [x, y] = spot(kind, side, [p.x, p.y, s.width as i32, s.height as i32], [(size[0] * k) as i32, (size[1] * k) as i32]);
    window.set_outer_position(winit::dpi::PhysicalPosition::new(x, y));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_screen_reader_finds_the_small_windows_text_and_buttons() {
        let tree = small_tree("song - artist", &[(Do::Toggle, "Play"), (Do::Close, "Close")]);
        let labels: Vec<_> = tree.nodes.iter().filter_map(|(_, n)| n.label()).collect();
        assert_eq!(labels, ["RyM", "song - artist", "Play", "Close"]);
        let ids: Vec<_> = tree.nodes.iter().filter(|(_, n)| n.role() == accesskit::Role::Button).map(|(id, _)| asked_of(*id)).collect();
        assert_eq!(ids, [Some(Do::Toggle), Some(Do::Close)]);
        assert_eq!(asked_of(accesskit::NodeId(1)), None);
    }

    #[test]
    fn the_widget_takes_its_size_from_the_setting() {
        assert_eq!(wanted_size(Kind::Lyrics, true, 220), [760.0, 120.0]);
        assert_eq!(wanted_size(Kind::Desk, true, 220), [312.0, 312.0]);
        assert_eq!(wanted_size(Kind::Desk, true, 9999), [572.0, 572.0]);
        assert_eq!(wanted_size(Kind::Desk, false, 220), [530.0, 330.0]);
        assert_eq!([160, 220, 420, 777].map(next_size), [220, 280, 160, 280]);
    }

    #[test]
    fn the_widget_sits_at_the_middle_of_its_side_and_the_lyrics_at_the_bottom() {
        let screen = [0, 0, 1920, 1080];
        assert_eq!(spot(Kind::Desk, "left", screen, [312, 312]), [12, 384]);
        assert_eq!(spot(Kind::Desk, "right", screen, [312, 312]), [1596, 384]);
        assert_eq!(spot(Kind::Lyrics, "right", screen, [760, 120]), [580, 880]);
        assert_eq!(spot(Kind::Desk, "right", [1920, 0, 1280, 720], [312, 312]), [2876, 204]);
    }
}
