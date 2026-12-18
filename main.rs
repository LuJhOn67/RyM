//! RyM Engine, first try: glass that bends and blurs whatever is under it (a picture and a
//! list of songs that scrolls), with Arabic and English text. A panel you drag and a player
//! bar flow into each other like drops when they come close; the bar's buttons are a second
//! layer of glass, so they bend the bar's glass under them. The buttons swell on a spring
//! under the pointer.
//!
//! Mouse: drag the panel, click play; the wheel scrolls the list, Ctrl + wheel changes the
//! blur, Shift + wheel the bend, Alt + wheel the volume. `rym-engine [picture]` (a Windows wallpaper by default).
//! DirectX 12 on Windows; `WGPU_BACKEND=vulkan` picks Vulkan.

mod ui;

use cosmic_text::{Attrs, Buffer, Color, Family, FontSystem, Metrics, Shaping, SwashCache};
use rymplayer::api::Track;
use std::sync::{Arc, mpsc};
use std::time::Instant;
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::ModifiersState;
use winit::window::{Window, WindowId};

const PANEL: &str = "RyM Engine\nزجاج سائل حقيقي: انكسار وبلر\nقرّب اللوحة من الشريط وشوفهن يلتحمن";
const SONGS: &[&str] = &[
    "Never More", "Burn My Dread", "فيروز · نسم علينا الهوى", "Mass Destruction", "Wiping All Out",
    "كاظم الساهر · زيديني عشقاً", "Memories of You", "Aria of the Soul", "عبد الحليم · أهواك",
    "Iwatodai Dorm", "Want to Be Close", "أم كلثوم · ألف ليلة وليلة", "Reach Out to the Truth",
    "Your Affection", "ماجد المهندس · انسى", "The Way of Life", "Heartful Cry", "حسين الجسمي · بشرة خير",
    "Signs of Love", "Time to Make History", "إليسا · عبالي حبيبي", "Pursuing My True Self",
    "Kimi no Kioku", "محمد عبده · الأماكن", "Beauty of Destruction", "Living with Determination",
];
/// How long the made-up song lasts, in seconds.
const SONG_SECS: f32 = 200.0;
/// Back, play/pause, next.
const BUTTONS: usize = 3;

struct Gpu {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    uniforms: wgpu::Buffer,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    // The picture, the panel's text, the list, a 1x1 stand-in for "under" in the first pass,
    // and the song on the bar.
    views: [wgpu::TextureView; 5],
    // What each pass reads as "under": nothing, the scene, the scene with the first glass layer.
    binds: [wgpu::BindGroup; 3],
    // The scene, and the scene with the first glass layer; their size (at least the window's).
    targets: [wgpu::TextureView; 2],
    room: [u32; 2],
    // The window changed size since the last frame.
    resized: bool,
    scene: wgpu::RenderPipeline,
    copy: wgpu::RenderPipeline,
    glass: wgpu::RenderPipeline,
    text: wgpu::RenderPipeline,
    bar: wgpu::RenderPipeline,
    /// The song on the bar (views[4]), drawn again when the song changes.
    now: wgpu::Texture,
    bg_size: [f32; 2],
}

fn make_bind(g: (&wgpu::Device, &wgpu::BindGroupLayout, &wgpu::Buffer, &wgpu::Sampler, &[wgpu::TextureView; 5]), under: &wgpu::TextureView) -> wgpu::BindGroup {
    let (device, layout, uniforms, sampler, views) = g;
    let view = |binding, v| wgpu::BindGroupEntry { binding, resource: wgpu::BindingResource::TextureView(v) };
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: uniforms.as_entire_binding() },
            view(1, &views[0]),
            wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(sampler) },
            view(3, &views[1]),
            view(4, &views[2]),
            view(5, under),
            view(6, &views[4]),
        ],
    })
}

/// A picture as a texture the shader reads.
fn texture(device: &wgpu::Device, queue: &wgpu::Queue, w: u32, h: u32, format: wgpu::TextureFormat, data: &[u8]) -> wgpu::TextureView {
    let t = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo { texture: &t, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
        data,
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(h) },
        wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
    );
    t.create_view(&Default::default())
}

impl Gpu {
    /// Once a frame after the window changed size (dragging its edge sends dozens of sizes a
    /// second): the surface at the new size, and the in-between textures only when the window
    /// outgrows them or shrinks well below them. They are made in steps of 256 pixels, so most
    /// of a drag reuses them.
    fn fit(&mut self) {
        self.resized = false;
        let t = Instant::now();
        self.surface.configure(&self.device, &self.config);
        trace(format_args!("configure {}x{} {:.1} ms", self.config.width, self.config.height, t.elapsed().as_secs_f64() * 1e3));
        let (w, h) = (self.config.width, self.config.height);
        let [rw, rh] = self.room;
        if w <= rw && h <= rh && w * 2 > rw && h * 2 > rh {
            return;
        }
        self.room = [w.div_ceil(256) * 256, h.div_ceil(256) * 256];
        let target = || {
            self.device
                .create_texture(&wgpu::TextureDescriptor {
                    label: None,
                    size: wgpu::Extent3d { width: self.room[0], height: self.room[1], depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: self.config.format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        self.targets = [target(), target()];
        let parts = (&self.device, &self.layout, &self.uniforms, &self.sampler, &self.views);
        self.binds[1] = make_bind(parts, &self.targets[0]);
        self.binds[2] = make_bind(parts, &self.targets[1]);
    }
}

/// A value that follows its target like a spring: quick, a touch of overshoot, and it can be
/// turned around at any moment.
#[derive(Default, Clone, Copy)]
struct Spring {
    x: f32,
    v: f32,
}

impl Spring {
    fn step(&mut self, target: f32, dt: f32) {
        let (k, c) = (260.0, 22.0);
        self.v += (k * (target - self.x) - c * self.v) * dt;
        self.x += self.v * dt;
    }
    fn moving(&self, target: f32) -> bool {
        (self.x - target).abs() > 0.001 || self.v.abs() > 0.001
    }
}

struct App {
    gpu: Option<Gpu>,
    picture: image::RgbaImage,
    // The panel, in physical pixels.
    rect: [f32; 4],
    mouse: [f32; 2],
    drag: Option<[f32; 2]>,
    blur: f32,
    bend: f32,
    scroll: f32,
    mods: ModifiersState,
    hover: [Spring; BUTTONS],
    playing: bool,
    /// Seconds into the made-up song, and which of SONGS it is.
    at: f32,
    song: usize,
    fonts: Option<FontSystem>,
    last: Instant,
    /// RyM's recently played songs (empty: the made-up SONGS, silent).
    tracks: Vec<Track>,
    audio: Option<rymplayer::audio::Audio>,
    rt: tokio::runtime::Runtime,
    /// Songs and covers coming back from `rt`.
    tx: mpsc::Sender<Got>,
    rx: mpsc::Receiver<Got>,
    /// Waiting for the song to open.
    loading: bool,
    shelf: Shelf,
    /// "قوائمي" shows these until one is opened.
    playlists: Vec<rymplayer::api::Playlist>,
    /// One screen refresh: Mailbox doesn't wait for the screen, so draws are spaced by hand.
    gap: std::time::Duration,
    /// A draw put off until this time, to keep to `gap`.
    due: Option<Instant>,
    /// The song's synced lyrics (empty: none found yet), and the line the panel shows.
    lyrics: Vec<(f32, String)>,
    line: Option<usize>,
    /// What is being typed for a search (empty: not searching).
    query: String,
    /// Bumped on every song change, so a late answer for an earlier song is dropped.
    ticket: u64,
    /// The glass's look (see STYLES), and the cover's average colour for the last one.
    style: usize,
    tint: [u8; 3],
    /// How much red and blue bend apart at the glass's edge.
    disp: f32,
    /// The theme text this app last wrote: the watcher sends it back, and it isn't applied
    /// again (it could be older than the values by then).
    saved: String,
    /// The page shown, and a spring that slides a new page in (1 just changed, 0 settled).
    page: Page,
    page_in: Spring,
    /// A slider on the settings page moved: the theme is saved when it's let go.
    theme_moved: bool,
    /// Where the pages start: past the side list and inside the card when expressive.
    content_off: [f32; 2],
    /// The page's room in the window: the card when expressive, else the whole window.
    page_rect: [f32; 4],
    /// Songs whose small cover was asked for (once each).
    thumbs_asked: std::collections::HashSet<String>,
    /// The window's size when it was last closed (logical pixels).
    window_size: [f32; 2],
    /// Windows' media controls, and what they were last told (opening, playing).
    media: Option<souvlaki::MediaControls>,
    media_told: Option<(u64, bool)>,
    /// Wakes the event loop from other threads.
    wake: Option<winit::event_loop::EventLoopProxy<()>>,
    /// Songs (rows of the list) to play next, in order: right-click adds one.
    queue: Vec<usize>,
    /// Buttons, sliders and text fields over the glass.
    ui: Option<ui::Ui>,
}

/// The list's first row starts this far down (logical pixels), under the toolbar.
const LIST_TOP: f32 = 108.0;

/// The search field's id (widgets that keep state across frames need one).
const SEARCH: u64 = 1;
const VOLUME: u64 = 2;

/// The pages, in the tabs' order.
#[derive(Clone, Copy, PartialEq)]
enum Page {
    Songs,
    Playing,
    Queue,
    Settings,
}

impl Page {
    const ALL: [Page; 4] = [Page::Songs, Page::Playing, Page::Queue, Page::Settings];
    fn name(self) -> &'static str {
        match self {
            Page::Songs => "الأغاني",
            Page::Playing => "يشتغل هسه",
            Page::Queue => "الانتظار",
            Page::Settings => "الإعدادات",
        }
    }
}

/// Where the songs page's list comes from.
#[derive(Clone, Copy, PartialEq)]
enum Shelf {
    Recent,
    Liked,
    Home,
    Mine,
}

impl Shelf {
    const ALL: [Shelf; 4] = [Shelf::Recent, Shelf::Liked, Shelf::Home, Shelf::Mine];
    fn name(self) -> &'static str {
        match self {
            Shelf::Recent => "آخر ما سمعت",
            Shelf::Liked => "المعجبة",
            Shelf::Home => "الرئيسية",
            Shelf::Mine => "قوائمي",
        }
    }
}

/// The signed-in YouTube Music, from the cookie RyM saved when you signed in there.
async fn signed() -> anyhow::Result<rymplayer::api::Api> {
    let cookie = rymplayer::secret::read_cookie().ok_or_else(|| anyhow::anyhow!("سجّل دخول بـ RyM أول"))?;
    rymplayer::api::Api::with_cookie(cookie).await
}

/// Tab cycles through these.
const STYLES: [&str; 5] = ["liquid glass", "frosted", "solid", "cover colour", "expressive"];

/// RyM's own icons (ui/icons), drawn by the UI layer.
mod icons {
    macro_rules! icon {
        ($name:ident, $file:literal) => {
            pub const $name: &str = include_str!(concat!("../../RyM/ui/icons/", $file));
        };
    }
    icon!(PLAY, "play-bold.svg");
    icon!(PAUSE, "pause.svg");
    icon!(PREVIOUS, "previous.svg");
    icon!(NEXT, "next.svg");
    icon!(SONGS, "music-note-2-bold.svg");
    icon!(NOW, "nav-play.svg");
    icon!(QUEUE, "playlist.svg");
    icon!(SETTINGS, "settings-bold.svg");
    icon!(RECENT, "history-linear.svg");
    icon!(LIKED, "heart-bold.svg");
    icon!(HOME, "home-2-bold.svg");
    icon!(MINE, "playlist-minimalistic-3-bold.svg");
}

impl Page {
    fn icon(self) -> &'static str {
        match self {
            Page::Songs => icons::SONGS,
            Page::Playing => icons::NOW,
            Page::Queue => icons::QUEUE,
            Page::Settings => icons::SETTINGS,
        }
    }
}

impl Shelf {
    fn icon(self) -> &'static str {
        match self {
            Shelf::Recent => icons::RECENT,
            Shelf::Liked => icons::LIKED,
            Shelf::Home => icons::HOME,
            Shelf::Mine => icons::MINE,
        }
    }
}

/// The "expressive" style: RyM's Expressive theme, Material 3 colours made from the cover.
const EXPRESSIVE: usize = 4;

/// 0xRRGGBB to a colour for the UI layer.
fn rgba(c: u32, a: f32) -> [f32; 4] {
    [((c >> 16) & 255) as f32 / 255.0, ((c >> 8) & 255) as f32 / 255.0, (c & 255) as f32 / 255.0, a]
}

/// A picture's average colour (every 16th pixel is plenty).
fn average(img: &image::RgbaImage) -> [u8; 3] {
    let (mut sum, mut n) = ([0u64; 3], 0u64);
    for p in img.pixels().step_by(16) {
        for c in 0..3 {
            sum[c] += p[c] as u64;
        }
        n += 1;
    }
    sum.map(|s| (s / n.max(1)) as u8)
}

/// `text` drawn once into an alpha picture `width` wide (cosmic-text shapes the Arabic and lays
/// out its right-to-left runs).
/// `wrap: false` keeps each line on one row (cut at the edge), so rows stay where clicks expect.
fn text_picture(fonts: &mut FontSystem, text: &str, width: f32, size: f32, line: f32, height: Option<u32>, wrap: bool) -> (Vec<u8>, u32, u32) {
    let mut cache = SwashCache::new();
    let mut buf = Buffer::new(fonts, Metrics::new(size, line));
    buf.set_size(Some(width), None);
    if !wrap {
        buf.set_wrap(cosmic_text::Wrap::None);
    }
    buf.set_text(text, &Attrs::new().family(Family::Name("Segoe UI")), Shaping::Advanced, None);
    buf.shape_until_scroll(fonts, false);
    let h = height.unwrap_or_else(|| buf.layout_runs().map(|r| r.line_top + r.line_height).fold(0.0f32, f32::max).ceil().max(1.0) as u32);
    let w = width.ceil() as u32;
    let mut px = vec![0u8; (w * h * 4) as usize];
    buf.draw(fonts, &mut cache, Color::rgb(255, 255, 255), |x, y, gw, gh, c| {
        for yy in y.max(0)..(y + gh as i32).min(h as i32) {
            for xx in x.max(0)..(x + gw as i32).min(w as i32) {
                let i = ((yy as u32 * w + xx as u32) * 4 + 3) as usize;
                px[i] = px[i].max(c.a());
            }
        }
    });
    (px, w, h)
}

/// Results from `rt`, each tagged with the `ticket` of the opening it belongs to.
enum Got {
    Song(u64, anyhow::Result<rymplayer::stream::Playable>),
    /// A shelf's or a playlist's songs: they replace the list, the song playing stays.
    /// Tagged with the shelf that asked, so a late answer for another shelf is dropped.
    List(Shelf, anyhow::Result<Vec<Track>>),
    Playlists(Shelf, anyhow::Result<Vec<rymplayer::api::Playlist>>),
    Cover(u64, image::RgbaImage, image::RgbaImage),
    /// A song's small cover for the list (`None`: it couldn't be had).
    Thumb(String, Option<Vec<u8>>),
    Lyrics(u64, Vec<(f32, String)>),
    Found(anyhow::Result<Vec<Track>>),
    /// The theme file changed: its text.
    Theme(String),
    /// A media key, or a button in Windows' media overlay.
    Media(souvlaki::MediaControlEvent),
}

/// Song `i`'s cover, as big as the scene's picture (the stream's thumbnail service sends 544 px).
async fn cover(t: &Track, size: (u32, u32)) -> Option<(image::RgbaImage, image::RgbaImage)> {
    let url = rymplayer::api::thumb_sized(t.thumb.as_deref()?, 544);
    let bytes = reqwest::get(url).await.ok()?.bytes().await.ok()?;
    let img = image::load_from_memory(&bytes).ok()?;
    // Cropped to the picture's shape, not squashed into it; and whole, square, for the UI.
    let wide = img.resize_to_fill(size.0, size.1, image::imageops::FilterType::Triangle).to_rgba8();
    Some((wide, img.resize_to_fill(COVER, COVER, image::imageops::FilterType::Triangle).to_rgba8()))
}

/// Song `t`'s small cover for the list: `ui::THUMB` square, RGBA. None if it can't be had.
async fn small_cover(t: &Track) -> Option<Vec<u8>> {
    let url = rymplayer::api::thumb_sized(t.thumb.as_deref()?, 120);
    let bytes = reqwest::get(url).await.ok()?.bytes().await.ok()?;
    let img = image::load_from_memory(&bytes).ok()?;
    Some(img.resize_to_fill(ui::THUMB, ui::THUMB, image::imageops::FilterType::Triangle).to_rgba8().into_raw())
}

/// The square cover's side, in pixels (YouTube's thumbnails come 544 px).
const COVER: u32 = 544;

/// The bar's text for song `i`: its name, and under it the artist ("artist · name" in SONGS).
/// Always the same size, so a new song is written into the same texture.
fn now_playing(fonts: &mut FontSystem, names: &[String], i: usize, scale: f32) -> (Vec<u8>, u32, u32) {
    let s = &names[i % names.len()];
    let text = match s.split_once(" · ") {
        Some((artist, name)) => format!("{name}\n{artist}"),
        None => format!("{s}\nRyM"),
    };
    text_picture(fonts, &text, 420.0 * scale, 17.0 * scale, 23.0 * scale, Some((50.0 * scale) as u32), false)
}

impl App {
    /// "artist · title" per song.
    fn names(&self) -> Vec<String> {
        if self.tracks.is_empty() {
            return SONGS.iter().map(|s| s.to_string()).collect();
        }
        self.tracks.iter().map(|t| format!("{} · {}", t.artist, t.title)).collect()
    }

    /// The song's length: from the player, else YouTube Music's "m:ss", else the made-up one.
    fn length(&self) -> f32 {
        let known = self.tracks.get(self.song).and_then(|t| {
            let (m, s) = t.duration.split_once(':')?;
            Some(m.parse::<f32>().ok()? * 60.0 + s.parse::<f32>().ok()?)
        });
        // Finite (YouTube's text could read "inf"): Durations are made from it.
        self.audio.as_ref().and_then(|a| a.duration()).or(known).filter(|v| v.is_finite()).unwrap_or(SONG_SECS).clamp(1.0, 86400.0)
    }

    /// Opens song `self.song` and its cover on `rt`; `draw` plays them when they come back.
    fn open(&mut self) {
        let Some(t) = self.tracks.get(self.song).cloned() else { return };
        self.ticket += 1;
        let (i, tx) = (self.ticket, self.tx.clone());
        let size = self.gpu.as_ref().map_or((544, 544), |g| (g.bg_size[0] as u32, g.bg_size[1] as u32));
        self.loading = true;
        if let Some(a) = &mut self.audio {
            a.stop();
        }
        // The cover comes in while the song still opens (a stream can take seconds).
        let cover_tx = tx.clone();
        let cover_t = t.clone();
        self.rt.spawn(async move {
            if let Some((c, square)) = cover(&cover_t, size).await {
                let _ = cover_tx.send(Got::Cover(i, c, square));
            }
        });
        self.lyrics.clear();
        self.show(PANEL);
        let lyrics_tx = tx.clone();
        let lyrics_t = t.clone();
        self.rt.spawn(async move {
            let l = rymplayer::lyrics::for_track(None, lyrics_t).await;
            let _ = lyrics_tx.send(Got::Lyrics(i, l.map(|l| l.synced).unwrap_or_default()));
        });
        self.rt.spawn(async move {
            let _ = tx.send(Got::Song(i, rymplayer::stream::open_track(t).await));
        });
    }

    /// The next song: the queue's first, else the one after this.
    fn next(&mut self) {
        match self.queue.first() {
            Some(&to) => {
                self.queue.remove(0);
                self.skip(to as isize - self.song as isize);
            }
            None => self.skip(1),
        }
    }

    /// Back or forward `by` songs: the bar shows it, from its start.
    fn skip(&mut self, by: isize) {
        let names = self.names();
        self.song = (self.song as isize + by).rem_euclid(names.len() as isize) as usize;
        self.title();
        self.ticket += 1;
        self.at = 0.0;
        if self.playing {
            self.open();
        } else {
            if let Some(a) = &mut self.audio {
                a.stop();
            }
            self.lyrics.clear();
            self.show(PANEL);
        }
        let (Some(g), Some(fonts)) = (&self.gpu, &mut self.fonts) else { return };
        let (px, w, h) = now_playing(fonts, &names, self.song, g.window.scale_factor() as f32);
        g.queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &g.now, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            &px,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(h) },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        g.window.request_redraw();
    }

    /// `text` on the panel, written into its texture (always the same size).
    fn show(&mut self, text: &str) {
        self.line = None;
        let (Some(g), Some(fonts)) = (&self.gpu, &mut self.fonts) else { return };
        let t = g.views[1].texture();
        let (px, w, h) = text_picture(fonts, text, t.width() as f32, 26.0 * g.window.scale_factor() as f32, 38.0 * g.window.scale_factor() as f32, Some(t.height()), true);
        g.queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: t, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            &px,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(h) },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
    }

    /// The lyrics line sung at `self.at` and the one after it, when that line changed.
    fn follow_lyrics(&mut self) {
        let Some(i) = self.lyrics.iter().rposition(|(t, _)| *t <= self.at) else { return };
        if self.line == Some(i) {
            return;
        }
        let next = self.lyrics.get(i + 1).map_or("", |l| l.1.as_str());
        let text = format!("{}\n{next}", self.lyrics[i].1);
        self.show(&text);
        self.line = Some(i);
    }

    /// Typing searches: letters add to the query, Backspace takes one off, Enter asks YouTube
    /// Music, Escape gives up.
    fn typed(&mut self, key: &winit::event::KeyEvent) {
        use winit::keyboard::{Key, NamedKey};
        let Some(ui) = &mut self.ui else { return };
        match &key.logical_key {
            Key::Named(NamedKey::Tab) => {
                self.style = (self.style + 1) % STYLES.len();
                self.save_theme();
                self.title();
            }
            Key::Named(NamedKey::Enter) => ui.enter = true,
            Key::Named(NamedKey::Escape) => ui.focus = None,
            Key::Named(NamedKey::Backspace) => ui.backspace = true,
            _ => match &key.text {
                // Typing with nothing focused goes to the search field.
                Some(t) if !t.chars().any(char::is_control) && !self.mods.control_key() => {
                    ui.focus.get_or_insert(SEARCH);
                    ui.typed.push_str(t);
                }
                _ => return,
            },
        }
        if let Some(g) = &self.gpu {
            g.window.request_redraw();
        }
    }

    /// Asks YouTube Music for `self.query`; the results come back as `Got::Found`.
    fn search(&mut self) {
        let q = self.query.trim().to_string();
        if q.is_empty() {
            return;
        }
        self.show(&format!("…\n{q}"));
        self.ask(async move { Got::Found(async { rymplayer::api::Api::guest().await?.search(q).await }.await) });
    }

    /// Runs `job` in the background; its answer comes back as a `Got` and wakes the window.
    fn ask(&self, job: impl std::future::Future<Output = Got> + Send + 'static) {
        let (tx, wake) = (self.tx.clone(), self.wake.clone());
        self.rt.spawn(async move {
            let _ = tx.send(job.await);
            if let Some(w) = wake {
                let _ = w.send_event(());
            }
        });
    }

    /// Fills the songs list from `shelf`.
    fn open_shelf(&mut self, shelf: Shelf) {
        self.shelf = shelf;
        self.playlists.clear();
        match shelf {
            Shelf::Recent => self.ask(async move { Got::List(shelf, Ok(rymplayer::recent::tracks())) }),
            Shelf::Liked => self.ask(async move { Got::List(shelf, Ok(rymplayer::likes::load().0)) }),
            Shelf::Home => self.ask(async move { Got::List(shelf, async { signed().await?.home().await }.await) }),
            Shelf::Mine => self.ask(async move { Got::Playlists(shelf, async { signed().await?.library_playlists().await }.await) }),
        }
    }

    /// The UI for this frame: the toolbar and page tabs over everything, and the page's
    /// content under the glass.
    fn build_ui(&mut self, sw: f32, sh: f32, k: f32, dt: f32) {
        let (Some(mut ui), Some(mut font_system)) = (self.ui.take(), self.fonts.take()) else { return };
        ui.begin(k);
        let fonts = &mut font_system;
        let (y, h, gap) = (14.0 * k, 34.0 * k, 10.0 * k);
        let mut go = None;
        let entered;
        let (mut act, mut shelf) = (None, None);
        let (mut page_w, mut page_h) = (sw, sh);
        self.content_off = [0.0, 0.0];
        self.page_rect = [0.0, 0.0, sw, sh];
        if let Some(r) = self.roles() {
            let card = self.expressive_shell(&mut ui, fonts, &r, sw, sh, k, &mut go, &mut shelf, &mut act);
            entered = card.1;
            let c = card.0;
            // The page's card, under the page (and under the glass layer, which is off here).
            ui.layer = ui::CONTENT;
            ui.rect(c, 28.0 * k, rgba(r.surface_container, 1.0));
            self.content_off = [c[0], c[1]];
            self.page_rect = c;
            (page_w, page_h) = (c[2], c[1] + c[3]);
            ui.layer = ui::OVER;
        } else {
        // Page tabs, top left.
        let mut x = 16.0 * k;
        for page in Page::ALL {
            let w = ui.measure(fonts, page.name(), 15.0)[0] + 28.0 * k;
            if self.page == page {
                ui.rect([x, y, w, h], self.round(h), self.picked(0.16));
            }
            if ui.button(fonts, [x, y, w, h], page.name()) && self.page != page {
                go = Some(page);
            }
            x += w + gap;
        }
        let tabs_end = x;

        // Search and volume, top right.
        let mut x = sw - 16.0 * k - 140.0 * k;
        if let Some(a) = &self.audio {
            let mut v = a.volume();
            if ui.slider(VOLUME, [x, y, 140.0 * k, h], &mut v) {
                a.set_volume(v);
                self.title();
            }
        }
        let field_w = (x - gap - tabs_end - gap).clamp(120.0 * k, 280.0 * k);
        x -= field_w + gap;
        entered = ui.field(fonts, SEARCH, [x, y, field_w, h], &mut self.query, "ابحث بيوتيوب ميوزك…");
        }

        // The page, sliding in from the right as it fades in.
        self.page_in.step(0.0, dt);
        ui.layer = ui::CONTENT;
        ui.shift = [self.content_off[0] + self.page_in.x * 80.0 * k, self.content_off[1]];
        ui.fade = (1.0 - self.page_in.x).clamp(0.0, 1.0);
        ui.clip = Some(self.page_rect);
        if self.roles().is_some() && self.page != Page::Playing {
            ui.text(fonts, self.page.name(), 48.0 * k, 26.0 * k, 40.0, [1.0; 4], page_w - 96.0 * k);
        }
        match self.page {
            Page::Songs => self.songs_page(&mut ui, fonts, page_h - self.content_off[1], k),
            Page::Playing => self.playing_page(&mut ui, fonts, page_w, page_h - self.content_off[1], k),
            Page::Queue => self.queue_page(&mut ui, fonts, k),
            Page::Settings => self.settings_page(&mut ui, fonts, k),
        }
        (ui.shift, ui.clip) = ([0.0, 0.0], None);
        ui.consumed();
        self.ui = Some(ui);
        self.fonts = Some(font_system);
        match act {
            Some(0) => self.skip(-1),
            Some(1) => self.toggle(),
            Some(_) => self.next(),
            None => {}
        }
        if let Some(s) = shelf {
            self.open_shelf(s);
        }
        if let Some(page) = go {
            self.page = page;
            self.page_in = Spring { x: 1.0, v: 0.0 };
        }
        if entered {
            self.page = Page::Songs;
            self.search();
        }
        if self.theme_moved && !self.ui.as_ref().is_some_and(|u| u.down) {
            self.theme_moved = false;
            self.save_theme();
        }
        if self.page_in.moving(0.0)
            && let Some(g) = &self.gpu
        {
            g.window.request_redraw();
        }
    }

    /// The songs, one row each: the one playing lit, the one under the pointer a little.
    fn songs_page(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, sh: f32, k: f32) {
        // The shelves, above the list (in the side list when expressive).
        let mut x = 48.0 * k;
        let shelves = if self.style == EXPRESSIVE { &[][..] } else { &Shelf::ALL[..] };
        for &shelf in shelves {
            let w = ui.measure(fonts, shelf.name(), 15.0)[0] + 24.0 * k;
            let r = [x, 62.0 * k, w, 32.0 * k];
            if self.shelf == shelf {
                ui.rect(r, self.round(r[3]), self.picked(0.16));
            }
            if ui.button(fonts, r, shelf.name()) {
                self.open_shelf(shelf);
            }
            x += w + 8.0 * k;
        }
        let row = 52.0 * k;
        // The rows scroll under the shelves and the card's edge, cut there, not popping out.
        let pr = self.page_rect;
        let top_y = pr[1] + (LIST_TOP - 6.0) * k;
        ui.clip = Some([pr[0], top_y, pr[2], pr[1] + pr[3] - top_y]);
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
                let r = [48.0 * k, top + 2.0 * k, 544.0 * k, row - 4.0 * k];
                ui.claim(r);
                if ui.hovered(r) {
                    ui.rect(r, 12.0 * k, [1.0, 1.0, 1.0, 0.07]);
                }
                let th = ui.measure(fonts, &p.title, 22.0)[1];
                ui.text(fonts, &p.title, 64.0 * k, top + (row - th) / 2.0, 22.0, [1.0; 4], 520.0 * k);
                if ui.hovered(r) && ui.pressed && ui.mouse[1] >= top_y {
                    open = Some(p.id.clone());
                }
            }
            if let Some(id) = open {
                self.playlists.clear();
                self.ask(async move { Got::List(Shelf::Mine, async { signed().await?.playlist_tracks(id).await }.await) });
            }
            return;
        }
        let names = self.names();
        let first = (self.scroll / row).floor().max(0.0) as usize;
        let hover = self.row_at(k);
        for i in first..names.len() {
            let top = LIST_TOP * k + i as f32 * row - self.scroll;
            if top + row < LIST_TOP * k {
                continue;
            }
            if top > sh {
                break;
            }
            let r = [48.0 * k, top + 2.0 * k, 544.0 * k, row - 4.0 * k];
            if i == self.song && !self.tracks.is_empty() {
                ui.rect(r, self.round(r[3]), self.picked(0.14));
            } else if hover == Some(i) {
                ui.rect(r, 12.0 * k, [1.0, 1.0, 1.0, 0.07]);
            }
            // The song's small cover at the row's start; asked for the first time it's seen.
            let mut tx = 64.0 * k;
            if let Some(t) = self.tracks.get(i) {
                if ui.has_thumb(&t.video_id) {
                    ui.thumb([60.0 * k, top + 6.0 * k, 40.0 * k, 40.0 * k], 8.0 * k, &t.video_id);
                } else if t.thumb.is_some() && self.thumbs_asked.insert(t.video_id.clone()) {
                    let t = t.clone();
                    self.ask(async move { Got::Thumb(t.video_id.clone(), small_cover(&t).await) });
                }
                tx = 112.0 * k;
            }
            let th = ui.measure(fonts, &names[i], 22.0)[1];
            ui.text(fonts, &names[i], tx, top + (row - th) / 2.0, 22.0, [1.0; 4], 520.0 * k - (tx - 64.0 * k));
            if let Some(n) = self.queue.iter().position(|&q| q == i) {
                let tag = format!("{}", n + 1);
                ui.rect([r[0] + r[2] - 40.0 * k, top + 14.0 * k, 28.0 * k, 24.0 * k], 12.0 * k, [1.0, 1.0, 1.0, 0.25]);
                let [tw, tth] = ui.measure(fonts, &tag, 14.0);
                ui.text(fonts, &tag, r[0] + r[2] - 26.0 * k - tw / 2.0, top + 26.0 * k - tth / 2.0, 14.0, [1.0; 4], f32::MAX);
            }
        }
    }

    /// The song's name big, and its lyrics around the line sung now.
    fn playing_page(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, sw: f32, sh: f32, k: f32) {
        let names = self.names();
        let (title, artist) = match names[self.song % names.len()].split_once(" · ") {
            Some((a, t)) => (t.to_string(), a.to_string()),
            None => (names[self.song % names.len()].clone(), String::new()),
        };
        let mut centred = |ui: &mut ui::Ui, text: &str, y: f32, size: f32, a: f32| {
            let w = ui.measure(fonts, text, size)[0];
            ui.text(fonts, text, ((sw - w) / 2.0).max(16.0 * k), y, size, [1.0, 1.0, 1.0, a], sw - 32.0 * k);
        };
        // Expressive: the cover big over the name, like RyM's now playing.
        let top = if self.style == EXPRESSIVE {
            let side = (sh * 0.36).clamp(120.0 * k, 300.0 * k);
            let pic = [COVER as f32; 2];
            ui.picture([(sw - side) / 2.0, 28.0 * k, side, side], 28.0 * k, pic);
            side + 20.0 * k
        } else {
            0.0
        };
        centred(ui, &title, 76.0 * k + top - if top > 0.0 { 48.0 * k } else { 0.0 }, 34.0, 1.0);
        centred(ui, &artist, 124.0 * k + top - if top > 0.0 { 48.0 * k } else { 0.0 }, 20.0, 0.7);
        if self.lyrics.is_empty() {
            centred(ui, "ماكو كلمات متزامنة لهالأغنية", (sh * 0.45).max(top + 120.0 * k), 22.0, 0.6);
            return;
        }
        let now = self.lyrics.iter().rposition(|(t, _)| *t <= self.at);
        let line = 48.0 * k;
        // The lyrics start under the name (and the cover, when it's shown).
        let first = 170.0 * k + (top - 48.0 * k).max(0.0);
        let middle = (sh * 0.5).max(first + 2.0 * line);
        for (i, (_, text)) in self.lyrics.iter().enumerate() {
            let off = i as f32 - now.map_or(-1.0, |n| n as f32);
            let y = middle + off * line;
            if y < first || y > sh - if top > 0.0 { 40.0 } else { 140.0 } * k {
                continue;
            }
            let lit = Some(i) == now;
            centred(ui, text, y, if lit { 30.0 } else { 24.0 }, if lit { 1.0 } else { 0.4 });
        }
    }

    /// The songs queued to play next; each can be taken out.
    fn queue_page(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, k: f32) {
        let names = self.names();
        if self.queue.is_empty() {
            ui.text(fonts, "قائمة الانتظار فاضية: كليك يمين على أغنية يضيفها", 64.0 * k, LIST_TOP * k + 16.0 * k, 20.0, [1.0, 1.0, 1.0, 0.6], f32::MAX);
            return;
        }
        let row = 52.0 * k;
        let mut out = None;
        for (j, &i) in self.queue.iter().enumerate() {
            let top = LIST_TOP * k + j as f32 * row;
            ui.rect([48.0 * k, top + 2.0 * k, 600.0 * k, row - 4.0 * k], 12.0 * k, [1.0, 1.0, 1.0, 0.07]);
            let name = format!("{}. {}", j + 1, names[i % names.len()]);
            let th = ui.measure(fonts, &name, 20.0)[1];
            ui.text(fonts, &name, 64.0 * k, top + (row - th) / 2.0, 20.0, [1.0; 4], 460.0 * k);
            if ui.button(fonts, [560.0 * k, top + 9.0 * k, 76.0 * k, 34.0 * k], "شيل") {
                out = Some(j);
            }
        }
        if let Some(j) = out {
            self.queue.remove(j);
            self.title();
        }
        let top = LIST_TOP * k + self.queue.len() as f32 * row + 12.0 * k;
        if ui.button(fonts, [48.0 * k, top, 120.0 * k, 36.0 * k], "فرّغ الكل") {
            self.queue.clear();
            self.title();
        }
    }

    /// RyM Expressive's layout: a side list (pages, library, search, volume), a floating
    /// player bar with tonal buttons, and the card the page goes in (returned, with whether
    /// a search was entered). Clicks are handed back through `go`, `shelf` and `act`
    /// (0 previous, 1 play or pause, 2 next) and done once the UI is put back.
    #[allow(clippy::too_many_arguments)]
    fn expressive_shell(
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

        // The side list.
        let side = [gap, gap, side_w - gap, sh - bar_h - 3.0 * gap];
        ui.rect(side, 28.0 * k, rgba(r.surface_container, 1.0));
        ui.claim(side);
        let (px, pw, ph) = (side[0] + 12.0 * k, side[2] - 24.0 * k, 44.0 * k);
        let mut y = side[1] + 20.0 * k;
        ui.text(fonts, "RyM", side[0] + 24.0 * k, y, 26.0, rgba(r.primary, 1.0), f32::MAX);
        y += 54.0 * k;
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
            ui.hovered(p) && ui.pressed
        };
        for page in Page::ALL {
            if pill(ui, fonts, y, page.icon(), page.name(), self.page == page) && self.page != page {
                *go = Some(page);
            }
            y += ph + 4.0 * k;
        }
        y += 16.0 * k;
        ui.text(fonts, "المكتبة", px + 20.0 * k, y, 14.0, rgba(r.on_surface_variant, 0.8), f32::MAX);
        y += 30.0 * k;
        for s in Shelf::ALL {
            if pill(ui, fonts, y, s.icon(), s.name(), self.page == Page::Songs && self.shelf == s) {
                *go = (self.page != Page::Songs).then_some(Page::Songs);
                *shelf = Some(s);
            }
            y += ph + 4.0 * k;
        }
        // Search and volume at the foot of the list.
        let foot = side[1] + side[3] - 16.0 * k;
        let entered = ui.field(fonts, SEARCH, [px, foot - 78.0 * k, pw, 34.0 * k], &mut self.query, "ابحث…");
        if let Some(a) = &self.audio {
            let mut v = a.volume();
            if ui.slider(VOLUME, [px, foot - 32.0 * k, pw, 28.0 * k], &mut v) {
                a.set_volume(v);
            }
        }

        // The player bar, floating.
        let bar = [gap, sh - bar_h - gap, sw - 2.0 * gap, bar_h];
        ui.rect(bar, 28.0 * k, rgba(r.surface_container_high, 1.0));
        ui.claim(bar);
        let names = self.names();
        let now = &names[self.song % names.len()];
        let (artist, title) = now.split_once(" · ").unwrap_or(("", now));
        let tw = bar[2] * 0.3;
        let pic = [COVER as f32; 2];
        ui.picture([bar[0] + 14.0 * k, bar[1] + 14.0 * k, 56.0 * k, 56.0 * k], 14.0 * k, pic);
        let tx = bar[0] + 84.0 * k;
        ui.text(fonts, title, tx, bar[1] + 20.0 * k, 16.0, rgba(r.on_surface, 1.0), tw - 70.0 * k);
        ui.text(fonts, artist, tx, bar[1] + 46.0 * k, 13.0, rgba(r.on_surface_variant, 1.0), tw - 70.0 * k);
        let (cx, cy) = (sw / 2.0, bar[1] + 36.0 * k);
        let buttons = [
            ([cx - 37.0 * k - 12.0 * k - 54.0 * k, cy - 21.0 * k, 54.0 * k, 42.0 * k], 16.0 * k, r.secondary_container, r.on_secondary_container, icons::PREVIOUS),
            ([cx - 37.0 * k, cy - 23.0 * k, 74.0 * k, 46.0 * k], if self.playing { 14.0 } else { 23.0 } * k, r.primary, r.on_primary, if self.playing { icons::PAUSE } else { icons::PLAY }),
            ([cx + 37.0 * k + 12.0 * k, cy - 21.0 * k, 54.0 * k, 42.0 * k], 16.0 * k, r.secondary_container, r.on_secondary_container, icons::NEXT),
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
        // The progress under the buttons.
        let lw = (560.0 * k).min(sw - 2.0 * tw - 4.0 * gap);
        let line = [cx - lw / 2.0, bar[1] + bar_h - 14.0 * k, lw, 4.0 * k];
        ui.rect(line, 2.0 * k, rgba(r.surface_container_highest, 1.0));
        let done = (self.at / self.length()).clamp(0.0, 1.0);
        ui.rect([line[0], line[1], line[2] * done, line[3]], 2.0 * k, rgba(r.primary, 1.0));

        ([side_w + gap, gap, sw - side_w - 2.0 * gap, sh - bar_h - 3.0 * gap], entered)
    }

    /// Material 3 colours from the cover, while the style is expressive.
    fn roles(&self) -> Option<rymplayer::material::Roles> {
        (self.style == EXPRESSIVE).then(|| rymplayer::material::scheme(u32::from_be_bytes([0, self.tint[0], self.tint[1], self.tint[2]]), true))
    }

    /// What marks the chosen tab or row: a pill in the cover's secondary colour when
    /// expressive, else white at `a`.
    fn picked(&self, a: f32) -> [f32; 4] {
        self.roles().map_or([1.0, 1.0, 1.0, a], |r| rgba(r.secondary_container, 1.0))
    }

    /// Corner radius for a highlight `h` tall: a full pill when expressive.
    fn round(&self, h: f32) -> f32 {
        if self.style == EXPRESSIVE { h / 2.0 } else { h * 0.3 }
    }

    /// The glass's look: the style, and sliders for blur, bend and dispersion.
    fn settings_page(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, k: f32) {
        let x = 64.0 * k;
        let mut y = LIST_TOP * k + 12.0 * k;
        ui.text(fonts, "الستايل", x, y, 20.0, [1.0, 1.0, 1.0, 0.7], f32::MAX);
        y += 36.0 * k;
        let mut bx = x;
        for (i, name) in STYLES.iter().enumerate() {
            let w = ui.measure(fonts, name, 15.0)[0] + 28.0 * k;
            if self.style == i {
                ui.rect([bx, y, w, 34.0 * k], self.round(34.0 * k), self.picked(0.2));
            }
            if ui.button(fonts, [bx, y, w, 34.0 * k], name) {
                self.style = i;
                self.save_theme();
                self.title();
            }
            bx += w + 10.0 * k;
        }
        y += 64.0 * k;
        let rows: [(&str, u64, f32, f32); 3] = [("البلر", 10, self.blur, 40.0), ("الانكسار", 11, self.bend, 120.0), ("تشتيت الألوان", 12, self.disp, 0.5)];
        for (label, id, value, max) in rows {
            let shown = if max < 1.0 { format!("{label}  {value:.2}") } else { format!("{label}  {value:.0}") };
            ui.text(fonts, &shown, x, y, 18.0, [1.0, 1.0, 1.0, 0.8], f32::MAX);
            let mut v = value / max;
            if ui.slider(id, [x, y + 30.0 * k, 360.0 * k, 28.0 * k], &mut v) {
                match id {
                    10 => self.blur = v * max,
                    11 => self.bend = v * max,
                    _ => self.disp = v * max,
                }
                self.theme_moved = true;
                self.title();
            }
            y += 80.0 * k;
        }
        ui.text(fonts, "كلشي هنا ينحفظ بملف الثيم engine-theme.toml", x, y, 15.0, [1.0, 1.0, 1.0, 0.5], f32::MAX);
    }

    /// Takes the theme file's values; unknown keys and bad numbers are left alone.
    fn apply_theme(&mut self, text: &str) {
        for (key, value) in theme_values(text) {
            let num = value.parse::<f32>().ok().filter(|v| v.is_finite());
            match (key, num) {
                ("style", _) => self.style = STYLES.iter().position(|s| *s == value).unwrap_or(self.style),
                ("blur", Some(v)) => self.blur = v.clamp(0.0, 40.0),
                ("bend", Some(v)) => self.bend = v.clamp(0.0, 120.0),
                ("dispersion", Some(v)) => self.disp = v.clamp(0.0, 0.5),
                ("panel_x", Some(v)) => self.rect[0] = v.clamp(-10000.0, 10000.0),
                ("panel_y", Some(v)) => self.rect[1] = v.clamp(-10000.0, 10000.0),
                ("window_width", Some(v)) => self.window_size[0] = v.clamp(400.0, 8000.0),
                ("window_height", Some(v)) => self.window_size[1] = v.clamp(300.0, 8000.0),
                _ => {}
            }
        }
        if let Some(g) = &self.gpu {
            g.window.request_redraw();
        }
    }

    fn save_theme(&mut self) {
        let text = format!(
            "# RyM Engine theme: edit and save, the window follows.\n# style: {}\nstyle = \"{}\"\nblur = {}\nbend = {}\ndispersion = {}\n# where the panel was left, in pixels\npanel_x = {}\npanel_y = {}\n# the window's size when it was last closed\nwindow_width = {}\nwindow_height = {}\n",
            STYLES.join(", "),
            STYLES[self.style],
            self.blur,
            self.bend,
            self.disp,
            self.rect[0],
            self.rect[1],
            self.window_size[0],
            self.window_size[1]
        );
        if let Err(e) = std::fs::write(theme_path(), &text) {
            eprintln!("theme not saved: {e}");
        }
        self.saved = text;
    }

    /// The song row under the pointer (rows as `songs_page` lays them out), not under the panel.
    fn row_at(&self, k: f32) -> Option<usize> {
        if self.page != Page::Songs || !self.playlists.is_empty() {
            return None;
        }
        let [x, y, w, h] = self.rect;
        let on_panel = self.style != EXPRESSIVE && self.mouse[0] >= x && self.mouse[1] >= y && self.mouse[0] <= x + w && self.mouse[1] <= y + h;
        let [mx, my] = [self.mouse[0] - self.content_off[0], self.mouse[1] - self.content_off[1]];
        let row = ((my - LIST_TOP * k + self.scroll) / (52.0 * k)).floor();
        (!on_panel && mx >= 60.0 && mx <= 60.0 + 520.0 * k && row >= 0.0 && (row as usize) < self.tracks.len()).then_some(row as usize)
    }

    /// Play or pause.
    fn toggle(&mut self) {
        self.playing = !self.playing;
        match &self.audio {
            Some(a) if a.is_loaded() => a.toggle(),
            _ if self.playing => self.open(),
            _ => {}
        }
        if let Some(g) = &self.gpu {
            g.window.request_redraw();
        }
    }

    /// Windows' media keys and overlay, tied to this window.
    fn start_media(&mut self, window: &Window) {
        use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let hwnd = match window.window_handle().map(|h| h.as_raw()) {
            Ok(RawWindowHandle::Win32(h)) => Some(h.hwnd.get() as *mut std::ffi::c_void),
            _ => None,
        };
        let config = souvlaki::PlatformConfig { display_name: "RyM Engine", dbus_name: "rym_engine", hwnd };
        let Ok(mut controls) = souvlaki::MediaControls::new(config) else { return };
        let (tx, wake) = (self.tx.clone(), self.wake.clone());
        let attached = controls.attach(move |e| {
            let _ = tx.send(Got::Media(e));
            if let Some(w) = &wake {
                let _ = w.send_event(());
            }
        });
        if attached.is_ok() {
            self.media = Some(controls);
        }
    }

    /// Tells Windows' media overlay the song and whether it plays, when either changed.
    fn tell_media(&mut self) {
        let now = (self.ticket, self.playing);
        if self.media_told == Some(now) {
            return;
        }
        self.media_told = Some(now);
        let t = self.tracks.get(self.song);
        let cover = t.and_then(|t| t.thumb.as_deref()).map(|u| rymplayer::api::thumb_sized(u, 544));
        let length = std::time::Duration::try_from_secs_f32(self.length()).ok();
        let Some(m) = &mut self.media else { return };
        let _ = m.set_metadata(souvlaki::MediaMetadata {
            title: t.map(|t| t.title.as_str()),
            artist: t.map(|t| t.artist.as_str()),
            album: None,
            cover_url: cover.as_deref(),
            duration: length,
        });
        let progress = std::time::Duration::try_from_secs_f32(self.at).ok().map(souvlaki::MediaPosition);
        let _ = m.set_playback(if self.playing { souvlaki::MediaPlayback::Playing { progress } } else { souvlaki::MediaPlayback::Paused { progress } });
    }

    fn title(&self) {
        if let Some(g) = &self.gpu {
            let volume = self.audio.as_ref().map_or(0.0, |a| a.volume() * 100.0);
            let queued = if self.queue.is_empty() { String::new() } else { format!(" · {} queued", self.queue.len()) };
            g.window.set_title(&format!("RyM Engine · {} (Tab) · blur {:.0}px · bend {:.0}px · volume {volume:.0}%{queued}", STYLES[self.style], self.blur, self.bend));
        }
    }

    /// The player bar and its buttons (centre and resting size), from the window's size.
    fn bar(&self, g: &Gpu) -> ([f32; 4], [[f32; 2]; BUTTONS], f32) {
        let (sw, sh) = (g.config.width as f32, g.config.height as f32);
        let k = g.window.scale_factor() as f32;
        let bar = [40.0 * k, sh - 112.0 * k, sw - 80.0 * k, 72.0 * k];
        let (cx, cy) = (sw / 2.0, bar[1] + bar[3] / 2.0);
        let gap = 92.0 * k;
        (bar, [[cx - gap, cy], [cx, cy], [cx + gap, cy]], 52.0 * k)
    }

    fn button_at(&self, g: &Gpu) -> Option<usize> {
        if self.style == EXPRESSIVE {
            return None;
        }
        let (_, centres, size) = self.bar(g);
        centres.iter().position(|c| (self.mouse[0] - c[0]).hypot(self.mouse[1] - c[1]) <= size / 2.0)
    }
}

/// The theme file, next to RyM's own settings.
fn theme_path() -> std::path::PathBuf {
    rymplayer::data_dir().join("engine-theme.toml")
}

/// `key = value` lines (a small part of TOML); `#` starts a comment, quotes are dropped.
fn theme_values(text: &str) -> impl Iterator<Item = (&str, &str)> {
    // A BOM (Notepad, PowerShell) must not hide the first key.
    text.trim_start_matches('\u{feff}').lines().filter_map(|l| {
        let (k, v) = l.split('#').next()?.split_once('=')?;
        Some((k.trim(), v.trim().trim_matches('"')))
    })
}

/// Looks at the theme file once a second and sends its text when it changed (a file's date is
/// one quick look, so this costs nothing while idle).
fn watch_theme(tx: mpsc::Sender<Got>, wake: winit::event_loop::EventLoopProxy<()>) {
    std::thread::spawn(move || {
        let mut seen = None;
        loop {
            let at = std::fs::metadata(theme_path()).and_then(|m| m.modified()).ok();
            if at.is_some() && at != seen {
                seen = at;
                if let Ok(text) = std::fs::read_to_string(theme_path()) {
                    if tx.send(Got::Theme(text)).is_err() || wake.send_event(()).is_err() {
                        return;
                    }
                }
            }
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
    });
}

impl ApplicationHandler for App {
    // The theme watcher woke the app: `draw` takes the new theme.
    fn user_event(&mut self, _: &ActiveEventLoop, _: ()) {
        if let Some(g) = &self.gpu {
            g.window.request_redraw();
        }
    }

    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.gpu.is_some() {
            return;
        }
        let window = Arc::new(el.create_window(Window::default_attributes().with_title("RyM Engine").with_inner_size(winit::dpi::LogicalSize::new(self.window_size[0], self.window_size[1]))).unwrap());
        let scale = window.scale_factor() as f32;
        if bench().is_some() {
            window.set_maximized(true);
        }
        // DirectX 12 on Windows: about 70 MB less RAM than Vulkan on the same card.
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        if cfg!(windows) {
            desc.backends = wgpu::Backends::DX12;
        }
        let instance = wgpu::Instance::new(desc.with_env());
        let surface = instance.create_surface(window.clone()).unwrap();
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions { compatible_surface: Some(&surface), ..Default::default() })).expect("no graphics adapter");
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).expect("no graphics device");
        let size = window.inner_size();
        let mut config = surface.get_default_config(&adapter, size.width.max(1), size.height.max(1)).unwrap();
        // Mailbox: a resize swaps buffers without waiting on vsync, so dragging an edge
        // stalls about half as long as with Fifo (varies run to run).
        if surface.get_capabilities(&adapter).present_modes.contains(&wgpu::PresentMode::Mailbox) {
            config.present_mode = wgpu::PresentMode::Mailbox;
        }
        if let Some(mhz) = window.current_monitor().and_then(|m| m.refresh_rate_millihertz()) {
            self.gap = std::time::Duration::from_secs(1000) / mhz.max(1);
        }
        println!("RyM Engine on {:?} ({})", adapter.get_info().backend, adapter.get_info().name);

        let tex = |w, h, format, data: &[u8]| texture(&device, &queue, w, h, format, data);
        // One font (Segoe UI has Arabic), not every font on the PC.
        let mut db = cosmic_text::fontdb::Database::new();
        if db.load_font_file(r"C:\Windows\Fonts\segoeui.ttf").is_err() {
            db.load_system_fonts();
        }
        let mut fonts = FontSystem::new_with_locale_and_db("ar".into(), db);
        let (pw, ph) = self.picture.dimensions();
        let (txt, tw, th) = text_picture(&mut fonts, PANEL, self.rect[2] - 56.0, 26.0 * scale, 38.0 * scale, None, true);
        let names = self.names();
        let (now, nw, nh) = now_playing(&mut fonts, &names, self.song, scale);
        let views = [
            tex(pw, ph, wgpu::TextureFormat::Rgba8UnormSrgb, &self.picture),
            tex(tw, th, wgpu::TextureFormat::Rgba8Unorm, &txt),
            // The cover, square, for the UI layer (the glass shader's binding 4 doesn't read it).
            tex(COVER, COVER, wgpu::TextureFormat::Rgba8UnormSrgb, &image::imageops::resize(&self.picture, COVER, COVER, image::imageops::FilterType::Triangle)),
            tex(1, 1, wgpu::TextureFormat::Rgba8Unorm, &[0; 4]),
            tex(nw, nh, wgpu::TextureFormat::Rgba8Unorm, &now),
        ];
        self.fonts = Some(fonts);
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::MirrorRepeat,
            address_mode_v: wgpu::AddressMode::MirrorRepeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor { label: None, size: 320, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, ty, count: None };
        let texture = wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[
                entry(0, wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }),
                entry(1, texture),
                entry(2, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
                entry(3, texture),
                entry(4, texture),
                entry(5, texture),
                entry(6, texture),
            ],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: None, source: wgpu::ShaderSource::Wgsl(include_str!("glass.wgsl").into()) });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
        let pipeline = |fs: &str, blend: Option<wgpu::BlendState>| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: None,
                layout: Some(&pl),
                vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs"), buffers: &[], compilation_options: Default::default() },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs),
                    targets: &[Some(wgpu::ColorTargetState { format: config.format, blend, write_mask: wgpu::ColorWrites::ALL })],
                    compilation_options: Default::default(),
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let over = Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
        let (scene, copy, glass, text) = (pipeline("fs_scene", None), pipeline("fs_copy", None), pipeline("fs_glass", over), pipeline("fs_text", over));
        let bar = pipeline("fs_bar", over);
        // Until `resize` makes the in-between textures, every pass reads the stand-in.
        let stand_in = make_bind((&device, &layout, &uniforms, &sampler, &views), &views[3]);
        let now_tex = views[4].texture().clone();
        let mut g = Gpu {
            binds: [stand_in.clone(), stand_in.clone(), stand_in],
            targets: [views[3].clone(), views[3].clone()],
            room: [0, 0],
            resized: true,
            window,
            surface,
            device,
            queue,
            config,
            uniforms,
            layout,
            sampler,
            views,
            scene,
            copy,
            glass,
            text,
            bar,
            now: now_tex,
            bg_size: [pw as f32, ph as f32],
        };
        g.fit();
        let window = g.window.clone();
        self.ui = Some(ui::Ui::new(&g.device, g.config.format, &g.views[2]));
        self.gpu = Some(g);
        self.start_media(&window);
        self.title();
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        if let WindowEvent::KeyboardInput { event: key, .. } = &event
            && key.state == ElementState::Pressed
        {
            self.typed(key);
            return;
        }
        let Some(g) = &mut self.gpu else { return };
        match event {
            WindowEvent::CloseRequested => {
                // Its size is kept for next time (not maximized or minimized: those aren't the
                // user's size, and a minimized window reads 0 x 0).
                if !g.window.is_maximized() && g.window.is_minimized() != Some(true) {
                    let size = g.window.inner_size().to_logical::<f32>(g.window.scale_factor());
                    self.window_size = [size.width, size.height];
                }
                self.save_theme();
                el.exit();
            }
            WindowEvent::Resized(s) => {
                g.config.width = s.width.max(1);
                g.config.height = s.height.max(1);
                g.resized = true;
                g.window.request_redraw();
            }
            WindowEvent::ModifiersChanged(m) => self.mods = m.state(),
            WindowEvent::CursorMoved { position, .. } => {
                self.mouse = [position.x as f32, position.y as f32];
                if let Some(ui) = &mut self.ui {
                    ui.mouse = self.mouse;
                }
                if let Some([dx, dy]) = self.drag {
                    self.rect[0] = self.mouse[0] - dx;
                    self.rect[1] = self.mouse[1] - dy;
                }
                g.window.request_redraw();
            }
            // Right-click on a song: it plays next (after the ones queued before it).
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Right, .. } => {
                let k = g.window.scale_factor() as f32;
                if let Some(row) = self.row_at(k) {
                    self.queue.push(row);
                    self.title();
                }
            }
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => {
                if let Some(ui) = &mut self.ui {
                    let down = state == ElementState::Pressed;
                    ui.down = down;
                    ui.pressed |= down;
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
                let [x, y, w, h] = self.rect;
                let [mx, my] = self.mouse;
                let inside = self.style != EXPRESSIVE && mx >= x && my >= y && mx <= x + w && my <= y + h;
                // A click on a song in the list (rows as `resumed` lays them out) plays it.
                let k = g.window.scale_factor() as f32;
                let row = self.row_at(k);
                if state == ElementState::Pressed && let Some(row) = row {
                    self.playing = true;
                    self.skip(row as isize - self.song as isize);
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
                    if let Some(a) = &self.audio {
                        a.set_volume((a.volume() + step * 0.05).clamp(0.0, 1.0));
                    }
                } else if self.mods.shift_key() {
                    self.bend = (self.bend + step * 4.0).clamp(0.0, 120.0);
                } else if self.mods.control_key() {
                    self.blur = (self.blur + step * 2.0).clamp(0.0, 40.0);
                } else if self.page == Page::Songs {
                    let rows = if !self.playlists.is_empty() {
                        self.playlists.len()
                    } else if self.tracks.is_empty() {
                        SONGS.len()
                    } else {
                        self.tracks.len()
                    };
                    let end = (rows as f32 * 52.0 * g.window.scale_factor() as f32 - 400.0).max(0.0);
                    self.scroll = (self.scroll - step * 60.0).clamp(0.0, end);
                }
                g.window.request_redraw();
                if self.mods.shift_key() || self.mods.control_key() {
                    self.save_theme();
                }
                self.title();
            }
            WindowEvent::RedrawRequested => self.draw(),
            _ => {}
        }
    }

    // While a song plays, wake when the progress or the lyrics move (see `next_change`).
    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        use winit::event_loop::ControlFlow;
        let tick = if self.loading {
            Some(Instant::now() + std::time::Duration::from_millis(100))
        } else {
            self.playing.then(|| Instant::now() + self.next_change())
        };
        el.set_control_flow(match (self.due, tick) {
            (Some(a), Some(b)) => ControlFlow::WaitUntil(a.min(b)),
            (Some(t), None) | (None, Some(t)) => ControlFlow::WaitUntil(t),
            (None, None) => ControlFlow::Wait,
        });
    }

    fn new_events(&mut self, _: &ActiveEventLoop, cause: winit::event::StartCause) {
        if let (winit::event::StartCause::ResumeTimeReached { .. }, Some(g)) = (cause, &self.gpu) {
            g.window.request_redraw();
        }
    }
}

impl App {
    /// While a song plays, the next time the window looks different: the progress line moves
    /// a pixel, or the next lyrics line starts. Between a 20th of a second and one second, so
    /// a laptop isn't woken ten times a second for nothing.
    fn next_change(&self) -> std::time::Duration {
        let width = self.gpu.as_ref().map_or(1000.0, |g| self.bar(g).0[2]).max(1.0);
        let pixel = self.length() / width;
        let line = self.lyrics.iter().find(|(t, _)| *t > self.at).map_or(f32::MAX, |(t, _)| t - self.at);
        std::time::Duration::try_from_secs_f32(pixel.min(line).clamp(0.05, 1.0)).unwrap_or(std::time::Duration::from_secs(1))
    }

    fn draw(&mut self) {
        let t0 = Instant::now();
        // At most one draw per screen refresh, but never hold back a resize.
        let resizing = self.gpu.as_ref().is_some_and(|g| g.resized);
        if !resizing && bench().is_none() && t0 < self.last + self.gap {
            self.due = Some(self.last + self.gap);
            return;
        }
        self.due = None;
        // Real time for the song; at most a 30th of a second per step for the springs.
        let real = self.last.elapsed().as_secs_f32().min(1.0);
        let dt = real.min(1.0 / 30.0);
        self.last = Instant::now();
        while let Ok(got) = self.rx.try_recv() {
            match got {
                Got::Song(t, song) if t == self.ticket => {
                    let i = self.song;
                    self.loading = false;
                    let known = Some(self.length()).filter(|_| self.tracks[i].duration.contains(':'));
                    match (song, &mut self.audio) {
                        (Ok(p), Some(a)) => {
                            if let Err(e) = a.play(&p, known) {
                                eprintln!("{}: {e}", self.tracks[i].title);
                            }
                            if !self.playing {
                                a.pause();
                            }
                        }
                        (Err(e), _) => {
                            eprintln!("{}: {e}", self.tracks[i].title);
                            self.playing = false;
                        }
                        _ => {}
                    }
                }
                Got::Cover(t, img, square) if t == self.ticket => {
                    self.tint = average(&img);
                    if let Some(g) = &self.gpu {
                        for (view, img) in [(&g.views[0], &img), (&g.views[2], &square)] {
                            let (w, h) = img.dimensions();
                            g.queue.write_texture(
                                wgpu::TexelCopyTextureInfo { texture: view.texture(), mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                                img,
                                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(h) },
                                wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                            );
                        }
                    }
                }
                Got::Lyrics(t, l) if t == self.ticket => self.lyrics = l,
                Got::Thumb(id, Some(px)) => {
                    if let (Some(ui), Some(g)) = (&mut self.ui, &self.gpu) {
                        // A cover pushed out can be asked for again when its row shows.
                        if let Some(gone) = ui.put_thumb(&g.queue, id, &px) {
                            self.thumbs_asked.remove(&gone);
                        }
                    }
                }
                Got::Media(key) => {
                    use souvlaki::MediaControlEvent as K;
                    match key {
                        K::Toggle => self.toggle(),
                        K::Play if !self.playing => self.toggle(),
                        K::Pause | K::Stop if self.playing => self.toggle(),
                        K::Next => self.next(),
                        K::Previous => self.skip(-1),
                        K::SetPosition(souvlaki::MediaPosition(at)) => {
                            if let Some(a) = &self.audio {
                                a.seek(at.as_secs_f32());
                            }
                        }
                        _ => {}
                    }
                }
                Got::Theme(text) if text != self.saved => {
                    self.apply_theme(&text);
                    self.title();
                }
                Got::Found(Ok(found)) if !found.is_empty() => {
                    self.queue.clear();
                    self.tracks = found;
                    self.scroll = 0.0;

                    // The first result plays, its name on the bar.
                    self.playing = true;
                    self.skip(-(self.song as isize));
                }
                Got::List(shelf, _) | Got::Playlists(shelf, _) if shelf != self.shelf => {}
                Got::List(_, Ok(list)) if !list.is_empty() => {
                    // The song playing keeps playing, and stays in the list.
                    let now = self.tracks.get(self.song).cloned();
                    self.queue.clear();
                    self.tracks = list;
                    self.scroll = 0.0;
                    self.song = match now {
                        Some(t) => match self.tracks.iter().position(|x| x.video_id == t.video_id) {
                            Some(i) => i,
                            None => {
                                self.tracks.insert(0, t);
                                0
                            }
                        },
                        None => 0,
                    };
                }
                Got::Playlists(_, Ok(p)) if !p.is_empty() => {
                    self.playlists = p;
                    self.scroll = 0.0;
                }
                Got::List(_, r) => self.show(&format!("{}\n{PANEL}", r.err().map_or("فاضية".to_string(), |e| e.to_string()))),
                Got::Playlists(_, r) => self.show(&format!("{}\n{PANEL}", r.err().map_or("ماكو قوائم".to_string(), |e| e.to_string()))),
                Got::Found(r) => {
                    let why = r.err().map_or("ماكو نتائج".to_string(), |e| e.to_string());
                    self.show(&format!("{why}\n{PANEL}"));
                }
                _ => {}
            }
        }
        match &mut self.audio {
            // A real song: its own clock, and the next one when it ends.
            Some(a) if a.is_loaded() => {
                a.tick();
                self.at = a.position();
                if a.finished() {
                    self.next();
                }
            }
            _ if self.playing && self.tracks.is_empty() => {
                self.at += real;
                if self.at >= SONG_SECS {
                    self.next();
                }
            }
            _ => {}
        }
        self.follow_lyrics();
        self.tell_media();
        if let Some(g) = &mut self.gpu
            && g.resized
        {
            g.fit();
        }
        let Some(g) = &self.gpu else { return };
        let (bar, centres, size) = self.bar(g);
        let over = self.button_at(g);
        for (i, s) in self.hover.iter_mut().enumerate() {
            s.step(if over == Some(i) { 1.0 } else { 0.0 }, dt);
        }
        let k = g.window.scale_factor() as f32;
        let (sw, sh) = (g.config.width as f32, g.config.height as f32);
        self.build_ui(sw, sh, k, dt);
        let Some(g) = &self.gpu else { return };
        // A place saved for a bigger window: at least 40 px of the panel stays in sight.
        self.rect[0] = self.rect[0].clamp(40.0 - self.rect[2], (sw - 40.0).max(0.0));
        self.rect[1] = self.rect[1].clamp(40.0 - self.rect[3], (sh - 40.0).max(0.0));
        let mut u = vec![sw, sh, g.bg_size[0], g.bg_size[1], self.mouse[0], self.mouse[1], self.blur, self.bend, self.disp, 34.0 * k, 0.0, 40.0 * k, (self.at / self.length()).min(1.0), k, self.style as f32, u32::from_be_bytes([0, self.tint[0], self.tint[1], self.tint[2]]) as f32];
        // Expressive: the window is the scheme's surface, the panels its container.
        if let Some(r) = self.roles() {
            u[10] = r.surface as f32;
            u[15] = r.surface_container as f32;
        }
        // Frosted: the blur without the bend.
        if self.style == 1 {
            u[7] = 0.0;
        }
        // Shapes: the panel and the bar (layer 0), the buttons (layer 1), the rest unused.
        let mut rects = vec![self.rect, bar];
        let mut info = vec![[if self.style == EXPRESSIVE { 28.0 } else { 36.0 } * k, 0.0, 0.0, 0.0], [bar[3] / 2.0, 0.0, 0.0, 0.0]];
        for (i, c) in centres.iter().enumerate() {
            let s = size * (1.0 + 0.2 * self.hover[i].x);
            rects.push([c[0] - s / 2.0, c[1] - s / 2.0, s, s]);
            let icon = [1.0, if self.playing { 3.0 } else { 2.0 }, 4.0][i];
            info.push([s / 2.0, 1.0, icon, self.hover[i].x.clamp(0.0, 1.0)]);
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
        let (glass0, glass1, on_bar, on_panel, whole) = (around(&rects[..2], 120.0), around(&rects[2..], 120.0), around(&[bar], 0.0), around(&[self.rect], 0.0), [0.0, 0.0, sw, sh]);
        rects.resize(8, [0.0; 4]);
        info.resize(8, [0.0, -1.0, 0.0, 0.0]);
        u.extend(rects.into_iter().flatten());
        u.extend(info.into_iter().flatten());
        g.queue.write_buffer(&g.uniforms, 0, bytemuck::cast_slice(&u));

        let frame = match g.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f) | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            // The surface must be set up again: once, then draw.
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                if let Some(g) = &mut self.gpu {
                    g.resized = true;
                    g.window.request_redraw();
                }
                return;
            }
            // Minimized or busy: nothing to draw now; Windows sends a redraw when it shows again.
            _ => return,
        };
        let view = frame.texture.create_view(&Default::default());
        let mut enc = g.device.create_command_encoder(&Default::default());
        let pass = |enc: &mut wgpu::CommandEncoder, target: &wgpu::TextureView, bind: &wgpu::BindGroup, draws: &[(&wgpu::RenderPipeline, u32, [f32; 4])]| {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                ..Default::default()
            });
            pass.set_bind_group(0, bind, &[]);
            for (p, layer, [x0, y0, x1, y1]) in draws {
                let (x0, y0) = (x0.max(0.0) as u32, y0.max(0.0) as u32);
                let (x1, y1) = (x1.min(sw).ceil() as u32, y1.min(sh).ceil() as u32);
                if x1 <= x0 || y1 <= y0 {
                    continue;
                }
                pass.set_scissor_rect(x0, y0, x1 - x0, y1 - y0);
                pass.set_pipeline(p);
                pass.draw(0..3, *layer..*layer + 1);
            }
        };
        let room = [g.room[0] as f32, g.room[1] as f32];
        pass(&mut enc, &g.targets[0], &g.binds[0], &[(&g.scene, 0, whole)]);
        // The pages' content goes into the scene, so the glass bends it.
        if let Some(ui) = &mut self.ui {
            ui.render(&g.device, &g.queue, &mut enc, &g.targets[0], room, ui::CONTENT);
        }
        // Expressive draws its panels and bar with the UI layer: no glass.
        let flat = self.style == EXPRESSIVE;
        let none = [0.0; 4];
        let (glass0, on_bar, glass1, on_panel) = if flat { (none, none, none, none) } else { (glass0, on_bar, glass1, on_panel) };
        pass(&mut enc, &g.targets[1], &g.binds[1], &[(&g.copy, 0, whole), (&g.glass, 0, glass0), (&g.bar, 0, on_bar)]);
        pass(&mut enc, &view, &g.binds[2], &[(&g.copy, 0, whole), (&g.glass, 1, glass1), (&g.text, 0, on_panel)]);
        if let Some(ui) = &mut self.ui {
            ui.render(&g.device, &g.queue, &mut enc, &view, [sw, sh], ui::OVER);
            ui.end();
        }
        g.queue.submit([enc.finish()]);
        let t1 = Instant::now();
        g.queue.present(frame);
        trace(format_args!("frame {:.1} ms, present {:.1} ms", t1.duration_since(t0).as_secs_f64() * 1e3, t1.elapsed().as_secs_f64() * 1e3));
        if let Some((start, frames)) = bench() {
            *frames += 1;
            if start.elapsed().as_secs() >= 5 {
                println!("bench: {:.0} frames/s at {}x{}", *frames as f64 / start.elapsed().as_secs_f64(), g.config.width, g.config.height);
                std::process::exit(0);
            }
            g.window.request_redraw();
        }
        // Keep drawing while a spring is still moving.
        if self.hover.iter().enumerate().any(|(i, s)| s.moving(if over == Some(i) { 1.0 } else { 0.0 })) {
            g.window.request_redraw();
        }
    }
}

/// `RYM_ENGINE_BENCH=1`: maximized, draws without pause for 5 seconds, prints frames per second, quits.
fn bench() -> Option<&'static mut (Instant, u64)> {
    static mut B: Option<(Instant, u64)> = None;
    if std::env::var_os("RYM_ENGINE_BENCH").is_none() {
        return None;
    }
    // Only the event loop's thread draws.
    #[allow(static_mut_refs)]
    unsafe { Some(B.get_or_insert_with(|| (Instant::now(), 0))) }
}

/// `RYM_ENGINE_TRACE=1`: timings on stderr.
fn trace(s: std::fmt::Arguments) {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *ON.get_or_init(|| std::env::var_os("RYM_ENGINE_TRACE").is_some()) {
        eprintln!("{s}");
    }
}

fn main() {
    let path = std::env::args().nth(1).unwrap_or_else(|| r"C:\Windows\Web\Wallpaper\ThemeA\img20.jpg".into());
    let picture = image::open(&path).map(|i| i.to_rgba8()).unwrap_or_else(|e| {
        eprintln!("{path}: {e}; a made-up picture in its place");
        image::RgbaImage::from_fn(1280, 800, |x, y| image::Rgba([(x / 5) as u8, (y / 4) as u8, ((x ^ y) % 256) as u8, 255]))
    });
    let tracks = rymplayer::recent::tracks();
    let audio = rymplayer::audio::Audio::new().map_err(|e| eprintln!("no sound: {e}")).ok();
    // RyM's own sound: its last volume, speed and EQ.
    let config = rymplayer::config::Config::load();
    rymplayer::fx::set(config.fx());
    if let Some(a) = &audio {
        a.set_volume(rymplayer::session::load().map_or(0.8, |s| s.volume).clamp(0.0, 1.0));
        a.set_speed(config.speed);
    }
    let (tx, rx) = mpsc::channel();
    let el = EventLoop::new().unwrap();
    let mut app = App {
        tint: average(&picture),
        tracks,
        audio,
        rt: tokio::runtime::Runtime::new().unwrap(),
        tx,
        rx,
        loading: false,
        shelf: Shelf::Recent,
        playlists: Vec::new(),
        gpu: None,
        picture,
        rect: [420.0, 140.0, 640.0, 220.0],
        mouse: [0.0; 2],
        drag: None,
        blur: 6.0,
        bend: 34.0,
        scroll: 0.0,
        mods: ModifiersState::empty(),
        hover: [Spring::default(); BUTTONS],
        playing: false,
        at: 0.0,
        song: 0,
        fonts: None,
        last: Instant::now(),
        gap: std::time::Duration::from_secs(1) / 60,
        due: None,
        lyrics: Vec::new(),
        line: None,
        query: String::new(),
        ticket: 0,
        style: 0,
        disp: 0.08,
        saved: String::new(),
        page: Page::Songs,
        page_in: Spring::default(),
        theme_moved: false,
        content_off: [0.0, 0.0],
        page_rect: [0.0; 4],
        thumbs_asked: Default::default(),
        window_size: [1100.0, 720.0],
        media: None,
        media_told: None,
        wake: None,
        queue: Vec::new(),
        ui: None,
    };
    match std::fs::read_to_string(theme_path()) {
        Ok(text) => app.apply_theme(&text),
        Err(_) => app.save_theme(),
    }
    app.wake = Some(el.create_proxy());
    watch_theme(app.tx.clone(), el.create_proxy());
    el.run_app(&mut app).unwrap();
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_theme_lines() {
        let got: Vec<_> = super::theme_values("\u{feff}style = \"solid\"\n# a comment\nstyle = \"frosted\" # after\nblur=12\nnonsense\n").collect();
        assert_eq!(got, [("style", "solid"), ("style", "frosted"), ("blur", "12")]);
    }
}
