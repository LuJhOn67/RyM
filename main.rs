//! RyM Engine, first try: glass that bends and blurs whatever is under it (a picture and a
//! list of songs that scrolls), with Arabic and English text. A panel you drag and a player
//! bar flow into each other like drops when they come close; the bar's buttons are a second
//! layer of glass, so they bend the bar's glass under them. The buttons swell on a spring
//! under the pointer.
//!
//! Mouse: drag the panel, click play; the wheel scrolls the list, Ctrl + wheel changes the
//! blur, Shift + wheel the bend, Alt + wheel the volume. `rym-engine [picture]` (a Windows wallpaper by default).
//! DirectX 12 on Windows; `WGPU_BACKEND=vulkan` picks Vulkan.
// No console window beside the app in release builds; debug builds keep it for the logs.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod home;
mod pill;
mod alarm;
mod titlebar;
mod extras;
mod phone;
mod floats;
mod saver;
mod tray;
mod ahead;
mod points;
mod follow;
mod aiset;
mod more;
mod accounts;
mod keys;
mod look;

#[cfg(windows)]
use rym_engine::capture;
use rym_engine::glass::texture;
use rym_engine::{drops, glass, gpu, ui, win};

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
    /// The library's glass: its textures, passes and drops.
    glass: glass::Glass,
    // Latest window size; swapchain reconfigures on the very next frame (at most once per frame).
    desired: [u32; 2],
    force_fit: bool,
    /// The song on the bar (`glass.views[4]`), drawn again when the song changes.
    now: wgpu::Texture,
    bg_size: [f32; 2],
    /// For the small windows' surfaces.
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
}

/// Custom events sent to the winit event loop (background wakeups, AccessKit, Taskbar buttons).
#[derive(Debug)]
enum UserEvent {
    Wake,
    AccessKit(accesskit_winit::Event),
    Taskbar(u8),
    /// The icon by the clock: "show", or one of its menu's items.
    Tray(String),
}

impl From<accesskit_winit::Event> for UserEvent {
    fn from(e: accesskit_winit::Event) -> Self {
        UserEvent::AccessKit(e)
    }
}

/// AccessKit node IDs for the screen reader tree.
mod a11y {
    use accesskit::NodeId;
    pub const ROOT: NodeId = NodeId(1);
    pub const SEARCH: NodeId = NodeId(2);
    pub const PREV: NodeId = NodeId(3);
    pub const PLAY: NodeId = NodeId(4);
    pub const NEXT: NodeId = NodeId(5);
    pub const NOW: NodeId = NodeId(6);
    pub const MINIMIZE: NodeId = NodeId(7);
    pub const MAXIMIZE: NodeId = NodeId(8);
    pub const CLOSE: NodeId = NodeId(9);
    pub const PAGE_BASE: u64 = 100;
    pub const SHELF_BASE: u64 = 200;
    pub const SONG_BASE: u64 = 1000;
    pub const SLIDER_BASE: u64 = 2000;
    pub const STYLE_BASE: u64 = 2100;
    pub const QUEUE_BASE: u64 = 3000;
    pub const HOME_BASE: u64 = 4000;
}

impl Gpu {
    /// Reconfigures the swapchain at the settled size; the glass remakes its textures if it must.
    fn fit(&mut self) {
        self.force_fit = false;
        let t = Instant::now();
        self.surface.configure(&self.device, &self.config);
        trace(format_args!("configure {}x{} {:.1} ms", self.config.width, self.config.height, t.elapsed().as_secs_f64() * 1e3));
        self.glass.fit(&self.device, self.config.width, self.config.height);
    }
}

/// A value that follows its target like a spring: quick, a touch of overshoot, and it can be
/// turned around at any moment.
#[derive(Default, Clone, Copy)]
struct Spring {
    x: f32,
    v: f32,
}

thread_local! {
    /// RyM's "Less motion": springs arrive at once. The window's own thread holds it.
    static CALM: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

impl Spring {
    fn step(&mut self, target: f32, dt: f32) {
        if CALM.get() {
            (self.x, self.v) = (target, 0.0);
            return;
        }
        let (k, c) = (260.0, 22.0);
        self.v += (k * (target - self.x) - c * self.v) * dt;
        self.x += self.v * dt;
    }
    /// Critically damped spring (zero overshoot, zero shake) for page, tab, and popover transitions.
    fn step_smooth(&mut self, target: f32, dt: f32) {
        if CALM.get() {
            (self.x, self.v) = (target, 0.0);
            return;
        }
        let (k, c, h) = (280.0, 34.0, dt * 0.5);
        for _ in 0..2 {
            self.v += (k * (target - self.x) - c * self.v) * h;
            self.x += self.v * h;
        }
    }
    fn moving(&self, target: f32) -> bool {
        (self.x - target).abs() > 0.001 || self.v.abs() > 0.001
    }
}

/// A clicked song cover flying from its card/row along a soft arc into the bottom player bar.
struct CoverFly {
    thumb_id: String,
    from: [f32; 4],
    from_r: f32,
    t: Spring,
}

/// Evaluates the flying cover's screen rect, corner radius, and opacity at progress `t` (0..1).
fn eval_cover_fly(from: [f32; 4], to: [f32; 4], from_r: f32, to_r: f32, t: f32, k: f32) -> ([f32; 4], f32, f32) {
    let p = t.clamp(0.0, 1.0);
    let dist = (to[0] - from[0]).hypot(to[1] - from[1]);
    let arc = (dist * 0.14).clamp(16.0 * k, 64.0 * k) * 4.0 * p * (1.0 - p);
    let rect = [
        from[0] + (to[0] - from[0]) * p,
        from[1] + (to[1] - from[1]) * p - arc,
        from[2] + (to[2] - from[2]) * p,
        from[3] + (to[3] - from[3]) * p,
    ];
    let rad = from_r + (to_r - from_r) * p;
    let alpha = if p > 0.86 { ((1.0 - p) / 0.14).clamp(0.0, 1.0) } else { 1.0 };
    (rect, rad, alpha)
}

/// Whether the rain has anything to show: on, over a glass look, and water coming or still there.
fn rains(on: bool, style: usize, amount: f32, water: bool) -> bool {
    on && style <= 1 && (amount > 0.0 || water)
}

/// The least time between two frames. `limit` is the user's frames a second (0: auto), never
/// faster than the screen. On auto, when only the rain moves: a whole number of screen
/// refreshes, so the drops move evenly (every one up to 100 Hz, every second one above).
/// Rain behind another window gets 30 a second at most (a game keeps the card to itself).
fn frame_gap(screen: std::time::Duration, rain_only: bool, focused: bool, limit: u32) -> std::time::Duration {
    let second = std::time::Duration::from_secs(1);
    let chosen = (limit > 0).then(|| screen.max(second / limit));
    if rain_only && !focused {
        return chosen.unwrap_or(screen).max(second / 30);
    }
    chosen.unwrap_or(if rain_only && screen < second / 100 { screen * 2 } else { screen })
}

/// The frame limits Settings offers: auto (0), then the screen's rate over 2, 3... down to 30,
/// so each of them moves evenly.
fn fps_choices(hz: u32) -> Vec<f32> {
    let mut list: Vec<f32> = (2..).map(|n| (hz as f32 / n as f32).round()).take_while(|f| *f >= 30.0).collect();
    list.push(0.0);
    list.reverse();
    list
}

/// A frame limit from the theme file or a screen reader: 0 is auto; under 30 the springs would
/// run in slow motion.
fn fps_from(v: f32) -> u32 {
    if v < 1.0 { 0 } else { v.clamp(30.0, 500.0) as u32 }
}

/// A screen reader moved the limit: stepping down past the lowest goes back to auto.
fn fps_step(now: u32, v: f32) -> u32 {
    if v < 30.0 && v < now as f32 { 0 } else { fps_from(v) }
}

/// What the next frame counts from. A frame that wakes a little late counts from when it was
/// due, so the lateness doesn't add up; after a stall, or drawn early (a resize), from now.
fn pace(slot: Instant, now: Instant, gap: std::time::Duration) -> Instant {
    if now >= slot + gap && now < slot + gap * 2 { slot + gap } else { now }
}

/// The first artist of "A, B" or "A & B": how RyM's listening stats name them.
fn first_artist(artist: &str) -> &str {
    artist.split([',', '&']).next().unwrap_or_default().trim()
}

/// The user's own numbers for an artist: songs of theirs liked, and plays.
// shortcut: plays come from the play history, which keeps 300 songs; count them in RyM's stats if that falls short.
fn artist_numbers(name: &str, liked: &[rymplayer::api::Track], played: &[rymplayer::recent::Played]) -> (usize, u32) {
    let name = first_artist(name);
    let likes = liked.iter().filter(|t| first_artist(&t.artist) == name).count();
    let plays = played.iter().filter(|p| first_artist(&p.track.artist) == name).map(|p| p.plays).sum();
    (likes, plays)
}

/// How long a new list's entrance lasts, in seconds.
const ENTRANCE: f32 = 0.85;

/// How far the `n`th row on screen has come in, `t` seconds after a new list arrived: 0 to 1.
fn entrance(t: f32, n: usize) -> f32 {
    let x = ((t - n.min(14) as f32 * 0.035) / 0.3).clamp(0.0, 1.0);
    1.0 - (1.0 - x).powi(3)
}

/// Exponentially eases `cur` toward `target` (frame-rate independent, zero overshoot).
/// Snaps within `0.25` px and returns whether another frame is needed.
fn smooth_approach(cur: &mut f32, target: f32, speed: f32, dt: f32) -> bool {
    let diff = target - *cur;
    if diff.abs() < 0.25 || CALM.get() {
        *cur = target;
        return false;
    }
    *cur += diff * (1.0 - (-speed * dt.clamp(0.0, 0.05)).exp());
    true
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
    scroll_to: f32,
    mods: ModifiersState,
    hover: [Spring; BUTTONS],
    playing: bool,
    /// Seconds into the made-up song, and which of SONGS it is.
    at: f32,
    song: usize,
    fonts: Option<FontSystem>,
    last: Instant,
    /// When the last frame was due; the next one is one gap after it.
    slot: Instant,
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
    /// The next wake that has something to draw.
    draw_at: Option<Instant>,
    /// The song's synced lyrics (empty: none found yet), and the line the panel shows.
    lyrics: Vec<(f32, String)>,
    /// Romanized Japanese lyrics (same length as `lyrics` when Japanese is detected).
    romaji: Vec<String>,
    /// Per-song lyrics timing offset in seconds (loaded/saved via `rymplayer::lyrics_offset`).
    lyrics_offset: f32,
    line: Option<usize>,
    /// What is being typed for a search (empty: not searching).
    query: String,
    /// Bumped on every song change, so a late answer for an earlier song is dropped.
    ticket: u64,
    /// The glass's look (see STYLES), and the cover's average colour for the last one.
    style: usize,
    tint: [u8; 3],
    /// The theme and accent of the frame being drawn.
    look: look::Look,
    /// The moving wave and the turning record.
    motion: look::Motion,
    /// How much red and blue bend apart at the glass's edge.
    disp: f32,
    /// The theme text this app last wrote: the watcher sends it back, and it isn't applied
    /// again (it could be older than the values by then).
    saved: String,
    /// The page shown, and a spring that slides a new page in (1 just changed, 0 settled).
    page: Page,
    page_in: Spring,
    /// Seconds since a new list (an artist, an album, a playlist) arrived: its rows come in one by one.
    list_in: f32,
    /// A slider on the settings page moved: the theme is saved when it's let go.
    theme_moved: bool,
    /// A Speed or Reverb slider moved: RyM's config is saved when the mouse is let go, not every frame.
    config_moved: bool,
    /// Where the pages start: past the side list and inside the card when expressive.
    content_off: [f32; 2],
    /// The page's room in the window: the card when expressive, else the whole window.
    page_rect: [f32; 4],
    /// Songs whose small cover was asked for (once each).
    thumbs_asked: std::collections::HashSet<String>,
    /// The songs whose links were last looked up ahead (a hover asks on every frame).
    looked_ahead: Vec<String>,
    /// The song under the pointer (set while drawing), and how long it has been there.
    under: Option<String>,
    rest: ahead::Rest,
    /// When the song now opening was asked for (the ring around the play button).
    loading_since: Instant,
    /// The window's size when it was last closed (logical pixels).
    window_size: [f32; 2],
    /// Windows' media controls, and what they were last told (opening, playing).
    media: Option<souvlaki::MediaControls>,
    media_told: Option<(u64, bool)>,
    /// Wakes the event loop from other threads.
    wake: Option<winit::event_loop::EventLoopProxy<UserEvent>>,
    /// Screen reader / UI Automation adapter (Windows Narrator, NVDA, etc.).
    accesskit: Option<accesskit_winit::Adapter>,
    /// Windows Taskbar thumbnail buttons, progress bar, dark titlebar & desktop backdrop.
    taskbar: Option<win::Taskbar>,
    /// Translucent desktop glass backdrop (Acrylic on Windows).
    desktop_glass: bool,
    /// The glass bends the live screen behind the window (opt in, Windows: see capture.rs).
    desktop_capture: bool,
    /// The cover's colour glows in the window's background (off: plain black). Over the live
    /// desktop (Reflections) it is not used anyway, so the desktop shows clear.
    song_color: bool,
    /// Day / Light Mode: pure white background with dark charcoal UI ink when Song colour & Reflections are off.
    light_mode: bool,
    /// Rain on the glass (tier C), off until switched on: it keeps the window drawing all the time.
    rain_on: bool,
    /// How much of it (0 to 1; 1 is `RAIN_RATE` drops a second), and the drops themselves.
    rain_amount: f32,
    /// Frames a second at most (0: the screen's own rate).
    fps_limit: u32,
    drops: drops::Drops,
    /// The last frame asked for the next one because of the rain alone.
    rain_only: bool,
    /// The pointer is over the window: away from it, it is no umbrella.
    cursor_in: bool,
    /// Our title bar (see titlebar.rs): the icon's pixels, the edge the pointer shows, the last
    /// press on the bar, and whether its close button was pressed.
    app_icon: (String, Vec<u8>),
    edge_cursor: Option<winit::window::ResizeDirection>,
    bar_pressed: Option<Instant>,
    quit: bool,
    /// The expanded Now-Playing's side panel shows the lyrics instead of the suggestions.
    panel_lyrics: bool,
    /// How far the lyrics list in that panel is scrolled (px), and when it was last scrolled by hand.
    panel_lyric_scroll: f32,
    panel_lyric_target: f32,
    panel_lyric_hand: Option<Instant>,
    /// Switched on by `RYM_ENGINE_CAPTURE` for a test run: never written to the theme file.
    capture_forced: bool,
    #[cfg(windows)]
    capture: Option<capture::Capture>,
    /// A capture on its way, and whether it reopens one that was running.
    #[cfg(windows)]
    capture_starting: Option<(capture::Starting, bool)>,
    /// The capture did not start or fell over: not tried again until the switch is turned off and on.
    capture_failed: bool,
    /// A restart (the monitor changed, e.g. a game set another resolution) failed: try again then,
    /// instead of giving up, because the screen usually comes back.
    capture_retry_at: Option<Instant>,
    /// Captures the next rendered frame to Pictures + clipboard (works even under WDA_EXCLUDEFROMCAPTURE).
    take_screenshot: bool,
    /// Show song lists as horizontal square cards (Grid) instead of vertical rows (List).
    grid_view: bool,
    /// Expanded Now-Playing + Algorithm Suggestions split view (opened from bottom pill cover).
    now_expanded: bool,
    /// Automatically start a related radio when the list ends (with Repeat::Off).
    auto_radio: bool,
    /// SponsorBlock non-music segments for the current song.
    skip_segments: rymplayer::sponsorblock::Segments,
    /// Last.fm scrobble tracking for the current song: (started_unix_secs, already_scrobbled).
    scrobble_state: (u64, bool),
    /// When the listening time was last written to RyM's stats file, and last accounted tick.
    last_flush: Instant,
    listen_at: Instant,
    /// The song now chosen was already counted as a play (pause and resume while it loads must not count it again).
    counted: bool,
    /// Liquid glass's capsules, in pixels: the top one, the bottom one, the sliding tab.
    pills: [[f32; 4]; 3],
    /// Where the tab is, in pages (it springs to the shown page).
    tab_x: Spring,
    /// Spring bounce for the Like heart icon on the bottom pill.
    like_pop: Spring,
    /// Spring bounce for Play/Pause toggle on the bottom pill.
    play_pop: Spring,
    /// Smooth spring (0..1) for expanding/collapsing the Now-Playing split view.
    expand_anim: Spring,
    /// The volume slider above the bottom capsule was opened by a press, and its smooth glide spring.
    vol_open: bool,
    vol_anim: Spring,
    /// Flying album cover animation from a clicked card/row into the bottom player bar.
    cover_fly: Option<CoverFly>,
    /// Subtle tactile landing bounce on the player bar cover when a track lands or changes.
    cover_pop: Spring,
    /// Last drawn screen-space rect of the player bar's (or expanded) cover art — target for `cover_fly`.
    bar_cover_rect: [f32; 4],
    /// Floating search popover opened from the top capsule's 🔍 button (with search history & suggestions).
    search_open: bool,
    search_anim: Spring,
    search_suggestions: Vec<rymplayer::api::Suggestion>,
    search_history: Vec<String>,
    search_asked_for: Option<String>,
    /// The account search-history row whose ✕ was pressed once and now asks "Delete?".
    search_forget_armed: Option<String>,
    /// How wide the song's progress line is (for how often to wake), and the lyric line shown.
    pill_progress_w: f32,
    lyric_line: Option<usize>,
    /// Where the lyrics are scrolled to, in lines: a spring, so the next line glides in.
    lyric_pos: Spring,
    /// Other sources' lyrics for this song (the source button cycles them), and the one shown.
    lyric_alts: Vec<rymplayer::lyrics::Lyrics>,
    lyric_alt: usize,
    lyric_asked: bool,
    /// When the Home page's data was read last.
    home_at: Option<Instant>,
    /// "Up to date" or "new version", for Settings.
    update_note: String,
    /// The song that just ended finished by itself (not skipped).
    ended_naturally: bool,
    /// The auto radio was asked for at the end of the list and hasn't answered yet.
    radio_coming: bool,
    /// The song being left ended by itself (set by `leave`, taken by `open`).
    follow_on: bool,
    /// The ticket of a song that blends in, or waits, over the one still playing (0: none).
    follow_ticket: u64,
    /// Seconds to jump to once the restored song has loaded.
    resume_at: f32,
    /// A song was opened in this run: only then is the session written, so opening the window
    /// and closing it again can't replace the queue RyM saved with a shelf's list.
    played_any: bool,
    /// When the session (queue, position, volume) was saved last.
    session_at: Instant,
    /// What the Home page shows, once read.
    home: Option<home::HomeData>,
    for_you: Vec<Track>,
    for_you_at: Option<Instant>,
    /// Counts sign-ins and sign-outs: what was asked for another account is dropped.
    account: u32,
    accounts: accounts::Accounts,
    phone: phone::Phone,
    tray: tray::Tray,
    floats: floats::Floats,
    saver: saver::Saver,
    /// How far the Home page is scrolled, and how tall its content was last drawn.
    home_scroll: f32,
    home_scroll_to: f32,
    home_h: f32,
    /// The Home cards drawn last (row, card, what a screen reader says), for a screen reader's clicks.
    home_cards: Vec<(usize, usize, String)>,
    /// Compact always-on-top mini-player widget mode, and saved full window size.
    mini_mode: bool,
    saved_full_size: [f32; 2],
    /// Whether that window was maximized, or full screen, to go back to it.
    saved_screen: (bool, Option<winit::window::Fullscreen>),
    /// Sleep timer deadline: pauses playback when reached.
    sleep_until: Option<Instant>,
    /// Bytes of played songs kept on disk, as last measured.
    cache_bytes: u64,
    /// How tall the Settings page came out last frame, for its scrolling.
    settings_h: f32,
    /// What the AI said about your taste, the words typed to correct it, and whether it is being asked.
    taste_text: String,
    taste_fix: String,
    taste_busy: bool,
    ai: aiset::AiUi,
    /// A reset date being typed, and the button waiting for its second press.
    reset_date_text: String,
    autoeq_text: String,
    /// What the last tool update said.
    tools_note: String,
    /// The focus timer, and the rain as it was before it.
    focus: rymplayer::player_core::Focus,
    focus_rain: Option<bool>,
    /// The sound's device, when it was last looked at, and whether headphones just came.
    output: rymplayer::player_core::OutputWatch,
    looked: Instant,
    phones_ask: bool,
    /// The VLC this window started, and whether VLC is on this computer.
    vlc: Option<std::process::Child>,
    has_vlc: bool,
    /// The shortcut being set in Settings, and whether their list is open.
    binding: Option<&'static str>,
    show_keys: bool,
    /// The link typed to download from, and the performance monitor's numbers.
    link_text: String,
    perf: more::Perf,
    reset_asked: Option<(u8, Instant)>,
    /// Songs (rows of the list) to play next, in order: right-click adds one.
    queue: Vec<usize>,
    /// Context menu open at (x, y) for song row index.
    menu: Option<([f32; 2], usize)>,
    /// Keyboard-selected row on the songs page.
    kb_row: Option<usize>,
    /// Playback repeat mode and shuffle toggle.
    repeat: Repeat,
    shuffle: bool,
    /// Liked songs state synced with RyM's likes file + YouTube Music account.
    likes: rymplayer::likes::Likes,
    liked_tracks: Vec<Track>,
    /// Shared RyM audio config (speed, EQ preset, reverb) — applied live and saved.
    config: rymplayer::config::Config,
    /// What RyM's config.json held when this window last read or wrote it: the fields that differ
    /// from it are the ones this window changed.
    config_base: rymplayer::config::Config,
    /// Scroll offset for the settings page.
    settings_scroll: f32,
    settings_scroll_to: f32,
    /// Header title when viewing an artist, album, or playlist page inside Songs.
    view_title: Option<String>,
    /// Temporary status toast message and when it was set.
    status: Option<(String, Instant)>,
    /// Whether a sign-in flow is currently running.
    signing_in: bool,
    /// `RYM_ENGINE_BENCH=1`: start time and frames drawn.
    bench: Option<(Instant, u64)>,
    /// Buttons, sliders and text fields over the glass.
    ui: Option<ui::Ui>,
}

/// The list's first row starts this far down (logical pixels), under the toolbar.
const LIST_TOP: f32 = 108.0;

/// Session saves, newest last. RyM's write goes through one fixed `.tmp` file, so two saves at once
/// could leave `session.json` cut short; and a slow older save must not land after a newer one.
static SESSION_TICKET: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static SESSION_WRITE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn next_session_ticket() -> u64 {
    SESSION_TICKET.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1
}

/// Runs `write` (one at a time) only if no newer save has been asked for since `ticket`.
fn write_if_newest(ticket: u64, write: impl FnOnce()) -> bool {
    let _one = SESSION_WRITE.lock().unwrap_or_else(|e| e.into_inner());
    if SESSION_TICKET.load(std::sync::atomic::Ordering::SeqCst) != ticket {
        return false;
    }
    write();
    true
}

/// The song-time a lyric line is sung at, as a 0..1 position in the song (what `seek_to` takes).
fn lyric_frac(time: f32, offset: f32, length: f32) -> f32 {
    ((time - offset) / length.max(1.0)).clamp(0.0, 1.0)
}

/// Widget IDs (widgets that keep state across frames need one).
const SEARCH: u64 = 1;
const VOLUME: u64 = 2;
const SEEK_BAR: u64 = 3;
const SEARCH_POP: u64 = 4;
const TASTE_FIELD: u64 = 40;
const DATE_FIELD: u64 = 41;
const AUTOEQ_FIELD: u64 = 42;
const KEY_FIELD: u64 = 43;
const MODEL_FIELD: u64 = 44;
const BASE_FIELD: u64 = 45;
const LINK_FIELD: u64 = 46;
/// The glass as it starts, and what "Reset glass" goes back to.
const BLUR0: f32 = 6.0;
const BEND0: f32 = 34.0;
const DISP0: f32 = 0.08;
const SPEED_SLIDER: u64 = 13;
const RAIN_SLIDER: u64 = 15;
const RAIN_RATE: f32 = 60.0;
const REVERB_SLIDER: u64 = 14;
const EQ_SLIDER_BASE: u64 = 20;

/// Repeat mode for playback.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Repeat {
    Off,
    All,
    One,
}

impl Repeat {
    fn next(self) -> Self {
        match self {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        }
    }
    fn label(self, ar: bool) -> &'static str {
        match (self, ar) {
            (Repeat::Off, true) => "تكرار: طافي",
            (Repeat::All, true) => "تكرار: الكل",
            (Repeat::One, true) => "تكرار: وحدة",
            (Repeat::Off, false) => "Repeat: Off",
            (Repeat::All, false) => "Repeat: All",
            (Repeat::One, false) => "Repeat: One",
        }
    }
}

/// The pages, in the tabs' order.
#[derive(Clone, Copy, PartialEq)]
enum Page {
    Home,
    Songs,
    Playing,
    Queue,
    Settings,
}

impl Page {
    const ALL: [Page; 4] = [Page::Songs, Page::Playing, Page::Queue, Page::Settings];
    /// The tabs expressive shows: the Home page first.
    const WITH_HOME: [Page; 5] = [Page::Home, Page::Songs, Page::Playing, Page::Queue, Page::Settings];
    /// The capsule's tabs (liquid glass): suggestions, lyrics, the library, settings. The queue is
    /// reached from the player capsule.
    const WITH_PILLS: [Page; 4] = [Page::Home, Page::Playing, Page::Songs, Page::Settings];
    /// What a screen reader lists in liquid glass: the capsule's tabs and the queue, which the
    /// player capsule's button opens.
    const A11Y_PILLS: [Page; 5] = [Page::Home, Page::Playing, Page::Songs, Page::Queue, Page::Settings];
    /// The pages a screen reader can go to in style `style`.
    fn a11y_pages(style: usize) -> &'static [Page] {
        if style == 0 { &Self::A11Y_PILLS } else { Self::pages(style) }
    }
    /// The tabs for style `style`.
    fn pages(style: usize) -> &'static [Page] {
        match style {
            EXPRESSIVE => &Self::WITH_HOME,
            0 => &Self::WITH_PILLS,
            _ => &Self::ALL,
        }
    }
    fn label(self, ar: bool) -> &'static str {
        match (self, ar) {
            (Page::Home, true) => "الرئيسية",
            (Page::Home, false) => "Home",
            (Page::Songs, true) => "الأغاني",
            (Page::Playing, true) => "يشتغل هسه",
            (Page::Queue, true) => "الانتظار",
            (Page::Settings, true) => "الإعدادات",
            (Page::Songs, false) => "Songs",
            (Page::Playing, false) => "Now Playing",
            (Page::Queue, false) => "Queue",
            (Page::Settings, false) => "Settings",
        }
    }
}

/// The page to show after the style changed: Home exists in expressive and liquid glass only.
/// Where `page`'s tab is among the style's tabs.
/// Whether the little capsule is still sliding to `page`'s tab. A page that is not a tab (the
/// queue, in liquid glass) leaves it where it is.
fn tab_moving(style: usize, page: Page, tab_x: &Spring) -> bool {
    Page::pages(style).iter().position(|p| *p == page).is_some_and(|i| tab_x.moving(i as f32))
}

fn page_for_style(page: Page, style: usize) -> Page {
    if page == Page::Home && style != EXPRESSIVE && style != 0 { Page::Songs } else { page }
}

/// The page behind Ctrl+`n` (1 is the first tab) for `style`, if there is one.
fn page_by_number(style: usize, n: usize) -> Option<Page> {
    Page::pages(style).get(n.wrapping_sub(1)).copied()
}

/// Where the songs page's list comes from.
#[derive(Clone, Copy, PartialEq)]
enum Shelf {
    Recent,
    Liked,
    Home,
    Mine,
    Downloads,
    AiPicks,
}

impl Shelf {
    const ALL: [Shelf; 6] = [Shelf::Recent, Shelf::Liked, Shelf::Home, Shelf::Mine, Shelf::Downloads, Shelf::AiPicks];
    fn label(self, ar: bool) -> &'static str {
        match (self, ar) {
            (Shelf::Recent, true) => "آخر ما سمعت",
            (Shelf::Liked, true) => "المعجبة",
            (Shelf::Home, true) => "من يوتيوب",
            (Shelf::Mine, true) => "قوائمي",
            (Shelf::Downloads, true) => "التنزيلات",
            (Shelf::AiPicks, true) => "اختيارات AI",
            (Shelf::Recent, false) => "Recent",
            (Shelf::Liked, false) => "Liked",
            (Shelf::Home, false) => "YouTube",
            (Shelf::Mine, false) => "Playlists",
            (Shelf::Downloads, false) => "Downloads",
            (Shelf::AiPicks, false) => "AI Picks",
        }
    }
}

/// The signed-in YouTube Music, from the cookie RyM saved when you signed in there.
/// The Api the search popover asks with, built once and kept: building one is a round trip to
/// YouTube, and the popover asks on every key. Rebuilt when signing in or out changes what it is.
async fn suggest_api() -> anyhow::Result<rymplayer::api::Api> {
    // Kept with the cookie it was built from: a cookie that no longer signs in leaves a guest Api, and
    // asking the Api itself "are you signed in" would rebuild it on every key.
    static KEPT: std::sync::Mutex<Option<(Option<String>, rymplayer::api::Api)>> = std::sync::Mutex::new(None);
    let cookie = rymplayer::secret::read_cookie();
    let kept = KEPT.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some((c, api)) = kept
        && c == cookie
    {
        return Ok(api);
    }
    let api = match signed().await {
        Ok(a) => a,
        Err(_) => rymplayer::api::Api::guest().await?,
    };
    *KEPT.lock().unwrap_or_else(|e| e.into_inner()) = Some((cookie, api.clone()));
    Ok(api)
}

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
    icon!(LIBRARY, "nav-library.svg");
    icon!(QUEUE, "playlist.svg");
    icon!(SETTINGS, "settings-bold.svg");
    icon!(RECENT, "history-linear.svg");
    icon!(LIKED, "heart-bold.svg");
    icon!(HEART_OUTLINE, "heart-linear.svg");
    icon!(HOME, "home-2-bold.svg");
    icon!(MINE, "playlist-minimalistic-3-bold.svg");
    icon!(DOWNLOAD, "download-minimalistic-linear.svg");
    icon!(SEARCH_ICON, "magnifer-linear.svg");
    icon!(AI_PICKS, "headphones-round-linear.svg");
    icon!(REPEAT, "repeat.svg");
    icon!(REPEAT_ONE, "repeat-one-linear.svg");
    icon!(SHUFFLE, "shuffle-linear.svg");
    icon!(LYRICS, "text-square-bold.svg");
    icon!(MORE, "menu-dots-bold.svg");
    icon!(USER, "user.svg");
    icon!(VOLUME, "volume-loud-bold.svg");
    icon!(MUTE, "volume-cross-bold.svg");
}

impl Page {
    fn icon(self) -> &'static str {
        match self {
            Page::Home => icons::HOME,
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
            Shelf::Downloads => icons::DOWNLOAD,
            Shelf::AiPicks => icons::AI_PICKS,
        }
    }
}

/// The "expressive" style: RyM's Expressive theme, Material 3 colours made from the cover.
const EXPRESSIVE: usize = 4;

/// 0xRRGGBB to a colour for the UI layer.
fn rgba(c: u32, a: f32) -> [f32; 4] {
    [((c >> 16) & 255) as f32 / 255.0, ((c >> 8) & 255) as f32 / 255.0, (c & 255) as f32 / 255.0, a]
}

/// A picture's vivid dominant colour (chroma-weighted so pink/green/blue covers glow vividly instead of turning muddy grey).
fn average(img: &image::RgbaImage) -> [u8; 3] {
    let (mut sum, mut wsum) = ([0u64; 3], 0u64);
    for p in img.pixels().step_by(16) {
        let hi = p[0].max(p[1]).max(p[2]) as u64;
        let lo = p[0].min(p[1]).min(p[2]) as u64;
        let w = 1 + (hi - lo) * 4;
        for c in 0..3 {
            sum[c] += p[c] as u64 * w;
        }
        wsum += w;
    }
    sum.map(|s| (s / wsum.max(1)) as u8)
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
    /// A phone's note on the Wi-Fi.
    Peer(rymplayer::link::Announce, std::net::IpAddr),
    /// The phone took the music from here.
    LinkPause,
    /// The phone's remote (or a like made on it): what, and its value.
    Remote(String, f32),
    LinkKey(anyhow::Result<String>),
    /// The phone's name, and what it was playing.
    TookOver(String, anyhow::Result<rymplayer::link::State>),
    /// The phone's top songs, for Mix Tastes.
    Blended(anyhow::Result<Vec<Track>>),
    /// Songs or playlists of the signed-in account, with the account's number when asked.
    Account(u32, Box<Got>),
    /// Bytes of played songs on disk, and the bytes just freed if they were cleared.
    Cache(u64, Option<u64>),
    /// A background job's own words, for the toast.
    Said(String),
    /// A colour file picked in the settings.
    Colors(Result<rymplayer::themes::Theme, String>),
    /// A picture picked for the app icon: its path, and the picture if it could be read.
    Icon(String, Option<image::RgbaImage>),
    /// A music folder picked in the settings.
    Folder(String),
    /// What updating a tool said.
    Tool(String),
    /// The calm music the focus timer asked for.
    FocusSongs(anyhow::Result<Vec<Track>>),
    /// The link VLC plays the song from.
    InVlc(u64, anyhow::Result<(String, Vec<(String, String)>)>),
    /// AutoEq's answer: the headphones' name and their correction.
    AutoEq(anyhow::Result<(String, [f32; 5])>),
    /// The server asked (provider, address), and its models for the model button (or why not).
    AiModels((String, String), Result<Vec<String>, String>),
    /// The server asked, and the words of a test or of the search for a model.
    AiText((String, String), String),
    /// The song Up next was ordered after, and the order (ids).
    Ordered(String, Result<Vec<String>, String>),
    /// The AI's answer about your taste (or why not), and whether it was asked to correct it.
    Taste(Result<String, String>, bool),
    Sources(u64, Vec<rymplayer::lyrics::Lyrics>),
    /// None: couldn't check; Some(None): up to date; Some(Some(v)): version v is out.
    Update(Option<Option<String>>),
    Song(u64, anyhow::Result<rymplayer::stream::Playable>),
    /// A shelf's or a playlist's songs: they replace the list, the song playing stays.
    /// Tagged with the shelf that asked, so a late answer for another shelf is dropped.
    List(Shelf, anyhow::Result<Vec<Track>>),
    /// An artist, album, playlist, or mix page opened by the user.
    Page(String, anyhow::Result<Vec<Track>>),
    Playlists(Shelf, anyhow::Result<Vec<rymplayer::api::Playlist>>),
    Cover(u64, image::RgbaImage, image::RgbaImage),
    /// A song's small cover for the list (`None`: it couldn't be had).
    Thumb(String, Option<Vec<u8>>),
    Lyrics(u64, Vec<(f32, String)>, Vec<String>),
    /// SponsorBlock non-music segments for the current song.
    Segments(u64, rymplayer::sponsorblock::Segments),
    Found(anyhow::Result<Vec<Track>>),
    /// Smart radio tracks generated from a seed song.
    Radio(String, bool, anyhow::Result<Vec<Track>>),
    Downloaded(String, anyhow::Result<std::path::PathBuf>),
    SignedIn(anyhow::Result<String>),
    /// RyM's `config.json` changed on disk: reload audio/EQ/speed live.
    ConfigChanged,
    /// YouTube Music search history & live suggestions for the search popover.
    SearchSuggestions(String, Vec<rymplayer::api::Suggestion>),
    /// Result of background PNG screenshot save (`Ok(filename)` / `Err(reason)`) + whether clipboard copy succeeded.
    Screenshot(Result<String, String>, bool),
    /// The theme file changed: its text.
    Theme(String),
    /// The Home page's numbers and lists, read from RyM's files.
    Home(home::HomeData),
    /// RyM's For you page.
    ForYou(u32, anyhow::Result<Vec<Track>>),
    /// Last.fm: the token and the page to allow, then the session and the user's name.
    LastFmToken(anyhow::Result<(String, String)>),
    LastFmSession(anyhow::Result<(String, String)>),
    /// RyM huB's key for the link code typed.
    HubLinked(anyhow::Result<String>),
    /// A media key, or a button in Windows' media overlay.
    Media(souvlaki::MediaControlEvent),
}

/// Disk cache folder for song thumbnails and full covers so reopening the app shows covers instantly.
fn cover_cache_dir() -> std::path::PathBuf {
    rymplayer::data_dir().join("engine-cache")
}

fn cache_key(id: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in id.as_bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

fn read_cached_thumb(key: &str) -> Option<Vec<u8>> {
    let expected = (ui::THUMB * ui::THUMB * 4) as usize;
    let p = cover_cache_dir().join(format!("thumb_{}.rgba", cache_key(key)));
    std::fs::read(&p).ok().filter(|raw| raw.len() == expected)
}

/// Keeps at most `keep` newest files in `engine-cache/` so disk usage stays bounded.
fn prune_cover_cache(keep: usize) {
    let Ok(entries) = std::fs::read_dir(cover_cache_dir()) else { return };
    let mut files: Vec<_> = entries
        .flatten()
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    if files.len() <= keep {
        return;
    }
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    for (_, p) in files.into_iter().skip(keep) {
        let _ = std::fs::remove_file(p);
    }
}

/// Loads a cached full cover from disk (if downloaded previously).
fn load_cached_cover(video_id: &str) -> Option<image::RgbaImage> {
    let p = cover_cache_dir().join(format!("cover_{}.jpg", cache_key(video_id)));
    match image::open(&p) {
        Ok(i) => Some(i.to_rgba8()),
        Err(_) => {
            if p.exists() {
                let _ = std::fs::remove_file(&p);
            }
            None
        }
    }
}

/// Song `i`'s cover, cached atomically on disk so reopening the app shows it immediately.
async fn cover(t: &Track, size: (u32, u32)) -> Option<(image::RgbaImage, image::RgbaImage)> {
    let cache_p = cover_cache_dir().join(format!("cover_{}.jpg", cache_key(&t.video_id)));
    let img = if let Ok(i) = image::open(&cache_p) {
        i
    } else {
        let url = rymplayer::api::thumb_sized(t.thumb.as_deref()?, 544);
        let bytes = reqwest::get(url).await.ok()?.bytes().await.ok()?;
        let _ = std::fs::create_dir_all(cover_cache_dir());
        let _ = rymplayer::write_atomic(&cache_p, &bytes);
        image::load_from_memory(&bytes).ok()?
    };
    // Cropped to the picture's shape, not squashed into it; and whole, square, for the UI.
    let wide = img.resize_to_fill(size.0, size.1, image::imageops::FilterType::Triangle).to_rgba8();
    Some((wide, img.resize_to_fill(COVER, COVER, image::imageops::FilterType::Triangle).to_rgba8()))
}

/// Song `t`'s small cover for the list: `ui::THUMB` square, RGBA, cached atomically on disk.
async fn small_cover(t: &Track) -> Option<Vec<u8>> {
    small_cover_keyed(&t.video_id, t).await
}

async fn small_cover_keyed(key: &str, t: &Track) -> Option<Vec<u8>> {
    if let Some(raw) = read_cached_thumb(key) {
        return Some(raw);
    }
    let cache_p = cover_cache_dir().join(format!("thumb_{}.rgba", cache_key(key)));
    let url = rymplayer::api::thumb_sized(t.thumb.as_deref()?, 120);
    let bytes = reqwest::get(url).await.ok()?.bytes().await.ok()?;
    let img = image::load_from_memory(&bytes).ok()?;
    let raw = img.resize_to_fill(ui::THUMB, ui::THUMB, image::imageops::FilterType::Triangle).to_rgba8().into_raw();
    let _ = std::fs::create_dir_all(cover_cache_dir());
    let _ = rymplayer::write_atomic(&cache_p, &raw);
    Some(raw)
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
        let known = self.tracks.get(self.song).and_then(|t| extras::listed_secs(&t.duration));
        // Finite (YouTube's text could read "inf"): Durations are made from it.
        self.player_secs().or(known).filter(|v| v.is_finite()).unwrap_or(SONG_SECS).clamp(1.0, 86400.0)
    }

    /// The length the player reports, for the current song only: while the next one opens it may
    /// still hold the one before.
    fn player_secs(&self) -> Option<f32> {
        self.audio.as_ref().filter(|_| !self.loading).and_then(|a| a.duration())
    }

    /// Opens song `self.song` and its cover on `rt`; `draw` plays them when they come back.
    fn open(&mut self) {
        let Some(t) = self.tracks.get(self.song).cloned() else { return };
        self.played_any = true;
        // RyM's "listen again" and play counts: the same call RyM makes when a song starts.
        if !self.counted {
            self.counted = true;
            let started = t.clone();
            self.rt.spawn_blocking(move || rymplayer::recent::played(&started));
        }
        self.ticket += 1;
        let (i, tx) = (self.ticket, self.tx.clone());
        let size = self.gpu.as_ref().map_or((544, 544), |g| (g.bg_size[0] as u32, g.bg_size[1] as u32));
        self.loading = true;
        self.loading_since = Instant::now();
        let in_vlc = self.config.play_in_vlc && self.has_vlc && !rymplayer::local::is_local(&t.video_id);
        if !in_vlc {
            rymplayer::vlc::stop(&mut self.vlc);
        }
        let follow = std::mem::take(&mut self.follow_on) && !in_vlc && (self.config.automix || self.config.crossfade > 0 || self.config.gapless);
        self.follow_ticket = if follow { i } else { 0 };
        if !follow && let Some(a) = &mut self.audio {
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
        self.romaji.clear();
        self.lyric_alts.clear();
        self.lyric_asked = false;
        self.panel_lyric_scroll = 0.0;
        self.panel_lyric_target = 0.0;
        self.panel_lyric_hand = None;
        self.skip_segments = Default::default();
        self.lyrics_offset = rymplayer::lyrics_offset::get(&t.video_id);
        // Apply per-song saved volume override if present, and restore Talk Place for long tracks.
        // Not when it follows on: that would change the volume of the song still playing.
        if !follow
            && let Some(sv) = rymplayer::song_volume::get(&t.video_id)
            && let Some(a) = &self.audio
        {
            a.set_volume(sv.min(self.vol_max()));
        }
        if self.resume_at <= 0.0 {
            let dur = rymplayer::parse_duration(&t.duration).unwrap_or(0.0);
            if let Some(pos) = rymplayer::talk_place::place(&t.video_id, dur) {
                self.resume_at = pos;
            }
        }
        if self.config.sponsorblock && rymplayer::is_youtube(&t.video_id) {
            let sb_tx = tx.clone();
            let sb_vid = t.video_id.clone();
            self.rt.spawn(async move {
                let segs = rymplayer::sponsorblock::segments(&sb_vid).await;
                let _ = sb_tx.send(Got::Segments(i, segs));
            });
        }
        self.show(PANEL);
        let lyrics_tx = tx.clone();
        let lyrics_t = t.clone();
        let want_romaji = self.config.romaji;
        self.rt.spawn(async move {
            let l = rymplayer::lyrics::for_track(None, lyrics_t).await;
            let synced = l.map(|l| l.synced).unwrap_or_default();
            let rom = if want_romaji && synced.iter().any(|(_, s)| rymplayer::romaji::has_kana(s)) {
                let lines: Vec<String> = synced.iter().map(|(_, s)| s.clone()).collect();
                rymplayer::romaji::romanize(&lines).await
            } else {
                Vec::new()
            };
            let _ = lyrics_tx.send(Got::Lyrics(i, synced, rom));
        });
        self.rt.spawn(async move {
            let _ = tx.send(if in_vlc {
                Got::InVlc(i, rymplayer::stream::link(&t.video_id).await)
            } else {
                Got::Song(i, rymplayer::stream::open_track(t).await)
            });
        });
    }

    /// Looks up the links of songs likely to play next, so pressing one doesn't wait for YouTube.
    fn look_ahead(&mut self, ids: Vec<String>) {
        if ids.is_empty() || self.looked_ahead == ids {
            return;
        }
        self.looked_ahead.clone_from(&ids);
        self.rt.spawn(rymplayer::stream::look_ahead(ids));
    }

    /// Picks Arabic or English string based on `self.config.arabic`.
    fn tr<'a>(&self, ar: &'a str, en: &'a str) -> &'a str {
        if self.config.arabic { ar } else { en }
    }

    /// Toggles Arabic / English UI language and persists it in RyM's `config.json`.
    fn toggle_language(&mut self) {
        self.config.arabic = !self.config.arabic;
        self.save_config();
        let msg = self.tr("اللغة: عربي", "Language: English").to_string();
        self.toast(msg);
    }

    /// Shows a brief status message toast.
    fn toast(&mut self, msg: impl Into<String>) {
        self.status = Some((msg.into(), Instant::now()));
        if let Some(g) = &self.gpu {
            g.window.request_redraw();
        }
    }

    /// Seeks to `frac` (0..=1) of the current song's duration.
    fn seek_to(&mut self, frac: f32) {
        let pos = (frac.clamp(0.0, 1.0) * self.length()).clamp(0.0, self.length());
        self.at = pos;
        // While the next song opens the player holds the one before: it isn't moved.
        if !self.loading
            && let Some(a) = &self.audio
        {
            a.seek(pos);
        }
        self.line = None;
        if let Some(g) = &self.gpu {
            g.window.request_redraw();
        }
    }

    /// Toggles like on `track`, saves locally, and syncs to YouTube Music if signed in.
    fn toggle_like(&mut self, track: Track) {
        let liked = !self.likes.contains(&track.video_id);
        self.likes.set(&track.video_id, liked);
        if liked {
            if !self.liked_tracks.iter().any(|t| t.video_id == track.video_id) {
                self.liked_tracks.insert(0, track.clone());
            }
        } else {
            self.liked_tracks.retain(|t| t.video_id != track.video_id);
        }
        rymplayer::likes::save(&self.liked_tracks, &self.likes);
        self.tell_like(&track.video_id, liked);
        self.toast(match (liked, self.config.arabic) { (true, true) => format!("انضاف للمعجبة ♥ {}", track.title), (false, true) => format!("انشال من المعجبة: {}", track.title), (true, false) => format!("Added to liked ♥ {}", track.title), (false, false) => format!("Removed from liked: {}", track.title) });
        if rymplayer::is_youtube(&track.video_id) && rymplayer::secret::has_cookie() {
            let vid = track.video_id;
            self.rt.spawn(async move {
                if let Ok(api) = signed().await {
                    let _ = api.rate(vid, liked).await;
                }
            });
        }
    }

    /// Downloads `track` to `Music/RymPlayer` for offline playback.
    fn download_track(&mut self, track: Track) {
        let title = track.title.clone();
        self.toast(if self.config.arabic { format!("جاي ينزّل: {title}…") } else { format!("Downloading: {title}…") });
        self.ask(async move {
            let res = rymplayer::stream::save_to_music(&track.video_id, &track.artist, &track.title).await;
            Got::Downloaded(title, res)
        });
    }

    /// Opens an artist's full catalogue page (falls back to searching their tracks if they
    /// don't have a dedicated YouTube Music artist channel).
    /// An artist's songs, under their name and the user's own numbers for them.
    fn open_artist(&mut self, name: String, id: Option<String>) {
        let liked = self.liked_tracks.clone();
        let ar = self.config.arabic;
        self.now_expanded = false;
        self.page = Page::Songs;
        self.view_title = Some(if ar { format!("الفنان: {name}…") } else { format!("Artist: {name}…") });
        self.toast(if ar { format!("جاي يفتح صفحة الفنان: {name}…") } else { format!("Opening artist: {name}…") });
        let header = if ar { format!("الفنان: {name}") } else { format!("Artist: {name}") };
        self.ask_account(async move {
            let played = rymplayer::recent::load();
            let (likes, plays) = artist_numbers(&name, &liked, &played);
            let numbers = if ar { format!("إعجاباتك: {likes} · تشغيلاتك: {plays}") } else { format!("Your likes: {likes} · Your plays: {plays}") };
            // Failing an id, the one on a song of theirs played before: a name cut at "&" still finds the right page.
            let id = id.filter(|c| !c.is_empty()).or_else(|| played.iter().filter(|p| first_artist(&p.track.artist) == first_artist(&name)).find_map(|p| p.track.artist_id.clone()));
            let res = async {
                let api = match signed().await {
                    Ok(a) => a,
                    Err(_) => rymplayer::api::Api::guest().await?,
                };
                let cid = match id {
                    Some(c) => Some(c),
                    None => api.clone().artist_id_for(name.clone()).await.ok().flatten(),
                };
                if let Some(c) = cid
                    && let Ok(list) = api.clone().artist_page(c).await
                    && !list.is_empty()
                {
                    return Ok(list);
                }
                // Fallback for channels without a YT Music artist page: search their songs.
                let found = api.search(name).await?;
                if found.is_empty() {
                    anyhow::bail!("No songs found for this artist");
                }
                Ok(found)
            }
            .await;
            Got::Page(format!("{header}\n{numbers}"), res)
        });
    }

    /// Opens an album's tracks page.
    fn open_album(&mut self, title: String, album_id: String) {
        let ar = self.config.arabic;
        self.page = Page::Songs;
        self.toast(if ar { format!("جاي يفتح الألبوم: {title}…") } else { format!("Opening album: {title}…") });
        let header = if ar { format!("الألبوم: {title}") } else { format!("Album: {title}") };
        self.ask_account(async move {
            let res = async {
                let api = match signed().await {
                    Ok(a) => a,
                    Err(_) => rymplayer::api::Api::guest().await?,
                };
                api.album_tracks(album_id).await
            }
            .await;
            Got::Page(header, res)
        });
    }

    /// Opens a playlist or mix link from a row (Home feed / Artist albums / Playlists).
    fn open_link(&mut self, title: String, link: rymplayer::api::Link) {
        use rymplayer::api::Link;
        let ar = self.config.arabic;
        match link {
            Link::Album(id) => self.open_album(title, id),
            Link::Playlist(id) => {
                self.page = Page::Songs;
                self.toast(if ar { format!("جاي يفتح القائمة: {title}…") } else { format!("Opening playlist: {title}…") });
                let header = if ar { format!("القائمة: {title}") } else { format!("Playlist: {title}") };
                self.ask_account(async move {
                    let res = async {
                        let api = match signed().await {
                            Ok(a) => a,
                            Err(_) => rymplayer::api::Api::guest().await?,
                        };
                        api.playlist_tracks(id).await
                    }
                    .await;
                    Got::Page(header, res)
                });
            }
            Link::Mix(id) => {
                self.page = Page::Songs;
                self.toast(if ar { format!("جاي يفتح المكس: {title}…") } else { format!("Opening mix: {title}…") });
                let header = if ar { format!("مكس: {title}") } else { format!("Mix: {title}") };
                self.ask_account(async move {
                    let res = async {
                        let api = match signed().await {
                            Ok(a) => a,
                            Err(_) => rymplayer::api::Api::guest().await?,
                        };
                        api.mix_tracks(id).await
                    }
                    .await;
                    Got::Page(header, res)
                });
            }
        }
    }

    /// Starts watching `track`'s music video in VLC (if installed) or the default browser.
    fn watch_video(&mut self, track: Track) {
        if !has_video(&track) {
            let msg = self.tr("هاي الأغنية ما بيها فيديو", "This song has no video").to_string();
            self.toast(msg);
            return;
        }
        if self.playing {
            self.toggle();
        }
        let title = track.title.clone();
        let vid = track.video_id.clone();
        self.toast(if self.config.arabic { format!("جاي يفتح الفيديو: {title}…") } else { format!("Opening video: {title}…") });
        self.rt.spawn(async move {
            let url = rymplayer::video::watch_url(&vid);
            if let Some(vlc) = rymplayer::vlc::find()
                && let Ok((v_url, a_url)) = rymplayer::video::links(&vid).await
                && rymplayer::video::watch_in_vlc(&vlc, &v_url, a_url.as_deref(), &title).is_ok()
            {
                return;
            }
            // RyM's own opener: `cmd /C start` reads a `&` as the end of the command.
            let _ = rymplayer::updates::open_link(&url);
        });
    }

    /// Downloads `track` as a video file to `Videos/RymPlayer`.
    fn download_video(&mut self, track: Track) {
        if !has_video(&track) {
            let msg = self.tr("هاي الأغنية ما بيها فيديو", "This song has no video").to_string();
            self.toast(msg);
            return;
        }
        let ar = self.config.arabic;
        let title = track.title.clone();
        let url = rymplayer::video::watch_url(&track.video_id);
        self.toast(if ar { format!("جاي ينزّل الفيديو: {title}…") } else { format!("Downloading video: {title}…") });
        let label = if ar { format!("فيديو: {title}") } else { format!("Video: {title}") };
        self.ask(async move {
            let res = rymplayer::video::download(&url, true).await;
            Got::Downloaded(label, res)
        });
    }

    /// Toggles vocal-removal karaoke mode live on the audio DSP chain.
    fn toggle_karaoke(&mut self) {
        self.config.vocals_off = !self.config.vocals_off;
        rymplayer::fx::set(self.config.fx());
        self.save_config();
        self.toast(match (self.config.vocals_off, self.config.arabic) { (true, true) => "كاريوكي (إزالة الصوت): شغال 🎤", (false, true) => "كاريوكي: طافي", (true, false) => "Karaoke (vocal removal): on 🎤", (false, false) => "Karaoke: off" });
    }

    /// Toggles compact always-on-top mini-player widget mode (`Ctrl+M`).
    fn toggle_mini_mode(&mut self) {
        self.mini_mode = !self.mini_mode;
        if let Some(g) = &self.gpu {
            if self.mini_mode {
                // Restored first: the size to come back to, and to keep, is the one under it.
                self.saved_screen = (g.window.is_maximized(), g.window.fullscreen());
                g.window.set_fullscreen(None);
                g.window.set_maximized(false);
                let sz = g.window.inner_size().to_logical::<f32>(g.window.scale_factor());
                self.saved_full_size = [sz.width.max(400.0), sz.height.max(300.0)];
                g.window.set_window_level(winit::window::WindowLevel::AlwaysOnTop);
                let _ = g.window.request_inner_size(winit::dpi::LogicalSize::new(420.0 * look::zoom(&self.config), 136.0 * look::zoom(&self.config)));
            } else {
                g.window.set_window_level(winit::window::WindowLevel::Normal);
                // Leaving full screen restores the size it was entered from, so that goes first.
                g.window.set_fullscreen(None);
                let _ = g.window.request_inner_size(winit::dpi::LogicalSize::new(self.saved_full_size[0], self.saved_full_size[1]));
                g.window.set_maximized(self.saved_screen.0);
                g.window.set_fullscreen(self.saved_screen.1.clone());
            }
            g.window.request_redraw();
        }
    }

    /// Toggles borderless fullscreen (`F11`).
    fn toggle_fullscreen(&mut self) {
        if let Some(g) = &self.gpu {
            let next = if g.window.fullscreen().is_some() {
                None
            } else {
                Some(winit::window::Fullscreen::Borderless(None))
            };
            g.window.set_fullscreen(next);
            g.window.request_redraw();
        }
    }

    /// Nudges lyrics timing offset for the current song by `by` seconds and persists it.
    fn nudge_lyrics(&mut self, by: f32) {
        if let Some(t) = self.tracks.get(self.song) {
            self.lyrics_offset = rymplayer::lyrics_offset::shift(&t.video_id, by);
            self.line = None;
            self.toast(if self.config.arabic { format!("توقيت الكلمات: {:+.1} ثانية", self.lyrics_offset) } else { format!("Lyrics timing: {:+.1} s", self.lyrics_offset) });
        }
    }

    /// Starts a smart radio of related songs seeded from `track`.
    /// `ended`: the song just finished by itself, so it isn't played again.
    fn start_radio(&mut self, track: Track, ended: bool) {
        let title = track.title.clone();
        self.toast(if self.config.arabic { format!("جاي يجهّز راديو من: {title}…") } else { format!("Starting radio from: {title}…") });
        let q = rymplayer::queue::Queue { songs: self.tracks.clone(), current: Some(self.song), added: 0 };
        self.ask_account(async move {
            let res = async {
                let api = match signed().await {
                    Ok(a) => a,
                    Err(_) => rymplayer::api::Api::guest().await?,
                };
                let radio = rymplayer::radio::for_track(api, track.clone()).await?;
                Ok(tokio::task::spawn_blocking(move || points::ranked_radio(q, track, radio, ended)).await?)
            }
            .await;
            Got::Radio(title, ended, res)
        });
    }

    /// Starts YouTube Music sign-in from inside the engine.
    fn start_sign_in(&mut self) {
        if self.signing_in {
            return;
        }
        self.signing_in = true;
        self.toast(if self.config.arabic { "انفتحت نافذة تسجيل الدخول…" } else { "The sign-in window opened…" });
        self.ask(async move { Got::SignedIn(rymplayer::login::sign_in().await) });
    }

    /// Plays row `row`, or opens its album/playlist/mix link if it's a container row.
    fn activate_row(&mut self, row: usize) {
        if let Some(t) = self.tracks.get(row).cloned()
            && let Some(link) = t.link
        {
            self.open_link(t.title, link);
            return;
        }
        self.playing = true;
        self.skip(row as isize - self.song as isize);
    }

    /// The next song (manual skip): the queue's first, else shuffle, else the one after this.
    fn next(&mut self) {
        if let Some(&to) = self.queue.first() {
            self.queue.remove(0);
            self.skip(to as isize - self.song as isize);
            return;
        }
        let len = self.names().len();
        if let Some(to) = pick_next_index(self.song, len, self.shuffle, Repeat::All, self.ticket.wrapping_add(self.at.to_bits() as u64)) {
            self.skip(to as isize - self.song as isize);
        }
    }

    /// Called when the current song finishes naturally: respects Repeat::One / Off / All & Shuffle.
    fn advance_on_end(&mut self) {
        self.ended_naturally = true;
        if self.repeat == Repeat::One {
            self.skip(0);
            return;
        }
        if let Some(&to) = self.queue.first() {
            self.queue.remove(0);
            self.skip(to as isize - self.song as isize);
            return;
        }
        let len = self.names().len();
        match pick_next_index(self.song, len, self.shuffle, self.repeat, self.ticket.wrapping_add(17)) {
            Some(to) => self.skip(to as isize - self.song as isize),
            None => {
                if self.auto_radio
                    && let Some(t) = self.tracks.get(self.song).cloned()
                {
                    // The player stays "finished" until a new song opens: ask once, not every frame.
                    if !std::mem::replace(&mut self.radio_coming, true) {
                        self.start_radio(t, true);
                    }
                    return;
                }
                self.ended_naturally = false;
                self.playing = false;
                if let Some(a) = &mut self.audio {
                    a.stop();
                }
            }
        }
    }

    /// Back or forward `by` songs: the bar shows it, from its start.
    fn skip(&mut self, by: isize) {
        let from = self.tracks.get(self.song).cloned();
        let length = self.length();
        self.leave(from, length, by);
    }

    /// [`App::skip`] with `from` as the song being left: its place and points are its own, also
    /// when the list has just been replaced.
    fn leave(&mut self, from: Option<Track>, length: f32, by: isize) {
        self.radio_coming = false;
        // Before the song being left is counted, so a due reset doesn't wipe it.
        self.check_points_reset();
        if let Some(t) = &from
            && self.at > 5.0
        {
            rymplayer::talk_place::note(&t.video_id, self.at, length);
        }
        let names = self.names();
        // The song being left: how much of it was heard (all of it when it ended by itself).
        let left = if self.counted { from } else { None };
        let left = left.map(|t| (t, if self.ended_naturally { length } else { self.at }, length));
        let manual = !std::mem::take(&mut self.ended_naturally);
        self.follow_on = !manual;
        if manual && self.playing {
            self.phone.played_here();
        }
        self.song = (self.song as isize + by).rem_euclid(names.len() as isize) as usize;
        self.counted = false;
        self.ticket += 1;
        self.at = 0.0;
        self.resume_at = 0.0;
        if self.playing
            && let Some(next) = self.tracks.get(self.song).cloned()
        {
            // RyM's points: the song left counts as heard or skipped, the new one as played.
            rymplayer::ram_points::moved_on(left, next, manual);
        }
        self.title();
        self.save_session();
        let now_unix = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        self.scrobble_state = (now_unix, false);
        if self.playing {
            self.open();
        } else {
            if let Some(a) = &mut self.audio {
                a.stop();
            }
            self.loading = false;
            self.lyrics.clear();
            self.panel_lyric_scroll = 0.0;
            self.panel_lyric_hand = None;
            self.show(PANEL);
        }
        let (Some(g), Some(fonts)) = (&self.gpu, &mut self.fonts) else { return };
        let (px, w, h) = now_playing(fonts, &names, self.song, g.now.width() as f32 / 420.0);
        // shortcut: the classic bar's name keeps the size the window started with, until restart
        // (its picture can't grow; more would be a validation panic, as after moving to a sharper screen).
        g.queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &g.now, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            &px,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(h) },
            wgpu::Extent3d { width: w.min(g.now.width()), height: h.min(g.now.height()), depth_or_array_layers: 1 },
        );
        g.window.request_redraw();
    }

    /// `text` on the panel, written into its texture (always the same size).
    fn show(&mut self, text: &str) {
        self.line = None;
        let (Some(g), Some(fonts)) = (&self.gpu, &mut self.fonts) else { return };
        let t = g.glass.views[1].texture();
        let (px, w, h) = text_picture(fonts, text, t.width() as f32, 26.0 * look::scale(&g.window, &self.config), 38.0 * look::scale(&g.window, &self.config), Some(t.height()), true);
        g.queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: t, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            &px,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(h) },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
    }

    /// The lyrics line sung at `self.at` (adjusted by `lyrics_offset`) and the one after it.
    fn follow_lyrics(&mut self) {
        let pos = self.at + self.lyrics_offset;
        let Some(i) = self.lyrics.iter().rposition(|(t, _)| *t <= pos) else { return };
        if self.line == Some(i) {
            return;
        }
        if self.style != EXPRESSIVE {
            let next = self.lyrics.get(i + 1).map_or("", |l| l.1.as_str());
            let text = format!("{}\n{next}", self.lyrics[i].1);
            self.show(&text);
        }
        self.line = Some(i);
    }

    /// Number of rows currently shown on the songs page.
    fn list_len(&self) -> usize {
        if !self.playlists.is_empty() {
            self.playlists.len()
        } else if self.tracks.is_empty() {
            SONGS.len()
        } else {
            self.tracks.len()
        }
    }

    /// Maximum scroll offset for the songs list or grid based on the visible page height.
    fn max_scroll(&self, k: f32) -> f32 {
        let visible = (self.page_rect[3] - LIST_TOP * k).max(52.0 * k);
        let total = if self.grid_view && self.playlists.is_empty() {
            let (cols, _, cell_h, gap, _) = grid_metrics(self.page_rect[2], k);
            let rows = self.list_len().div_ceil(cols);
            rows as f32 * (cell_h + gap) + 84.0 * k
        } else {
            self.list_len() as f32 * 52.0 * k + 84.0 * k
        };
        (total - visible).max(0.0)
    }

    /// Scrolls the songs list or grid just enough to keep `row` inside the visible area.
    fn scroll_to_row(&mut self, row: usize, k: f32) {
        let (top, row_h) = if self.grid_view && self.playlists.is_empty() {
            let (cols, _, cell_h, gap, _) = grid_metrics(self.page_rect[2], k);
            ((row / cols) as f32 * (cell_h + gap), cell_h + gap)
        } else {
            (row as f32 * 52.0 * k, 52.0 * k)
        };
        let visible = (self.page_rect[3] - LIST_TOP * k).max(row_h);
        let bot = top + row_h;
        if top < self.scroll_to {
            self.scroll_to = top;
        } else if bot > self.scroll_to + visible {
            self.scroll_to = (bot - visible).min(self.max_scroll(k));
        }
    }

    fn reset_scroll(&mut self) {
        self.scroll = 0.0;
        self.scroll_to = 0.0;
    }

    /// Launches the cover-art flight animation from `from` (screen coords) into the bottom player bar.
    pub(crate) fn launch_cover_fly(&mut self, thumb_id: String, from: [f32; 4], from_r: f32) {
        if from[2] > 4.0 && from[3] > 4.0 {
            self.cover_fly = Some(CoverFly { thumb_id, from, from_r, t: Spring { x: 0.0, v: 0.9 } });
        }
    }

    /// Screen-space cover rect & corner radius of `row` on the Songs page (grid or list).
    fn song_cover_rect(&self, row: usize, k: f32) -> Option<([f32; 4], f32)> {
        if self.page != Page::Songs || !self.playlists.is_empty() || row >= self.list_len() {
            return None;
        }
        if self.grid_view {
            let (cols, card_w, cell_h, gap, x0) = grid_metrics(self.page_rect[2], k);
            let r_idx = row / cols;
            let c_idx = row % cols;
            let top = LIST_TOP * k + r_idx as f32 * (cell_h + gap) - self.scroll;
            let cx = x0 + c_idx as f32 * (card_w + gap);
            Some(([self.content_off[0] + cx, self.content_off[1] + top, card_w, card_w], 14.0 * k))
        } else {
            let top = LIST_TOP * k + row as f32 * 52.0 * k - self.scroll;
            Some(([self.content_off[0] + 60.0 * k, self.content_off[1] + top + 6.0 * k, 40.0 * k, 40.0 * k], 8.0 * k))
        }
    }

    /// Puts the keys in the search field (the capsule's popover in liquid glass).
    fn focus_search(&mut self) {
        let pill = self.pill_mode();
        if pill {
            self.search_open = true;
            self.request_search_suggestions(self.query.clone());
        }
        if let Some(ui) = &mut self.ui {
            ui.focus = Some(if pill { SEARCH_POP } else { SEARCH });
            ui.anchor = 0;
            ui.caret = self.query.len();
        }
        if let Some(g) = &self.gpu {
            g.window.request_redraw();
        }
    }

    fn next_style(&mut self) {
        let was_expressive = self.style == EXPRESSIVE;
        self.style = (self.style + 1) % STYLES.len();
        if was_expressive && self.style != EXPRESSIVE {
            self.line = None;
        }
        self.save_theme();
        self.title();
    }

    /// Keyboard handling: text editing & clipboard when a field is focused, otherwise
    /// list navigation, page shortcuts, play/pause, and style switching.
    fn typed(&mut self, key: &winit::event::KeyEvent) {
        use winit::keyboard::{Key, NamedKey};
        let ctrl = self.mods.control_key();
        let shift = self.mods.shift_key();
        let k = self.gpu.as_ref().map_or(1.0, |g| look::scale(&g.window, &self.config));

        if self.binding_key(&key.logical_key) {
            if let Some(g) = &self.gpu {
                g.window.request_redraw();
            }
            return;
        }
        // Global shortcuts (F11 fullscreen, F12 / Ctrl+Shift+S screenshot, Ctrl+M mini-player, Ctrl+F search, Ctrl+1..4 pages).
        if matches!(&key.logical_key, Key::Named(NamedKey::F11)) {
            self.toggle_fullscreen();
            return;
        }
        let is_shot = matches!(&key.logical_key, Key::Named(NamedKey::F12))
            || (ctrl && shift && matches!(&key.logical_key, Key::Character(c) if c.eq_ignore_ascii_case("s")));
        if is_shot {
            self.take_screenshot = true;
            if let Some(g) = &self.gpu {
                g.window.request_redraw();
            }
            return;
        }
        if ctrl
            && let Key::Character(c) = &key.logical_key {
                match c.to_ascii_lowercase().as_str() {
                    "f" => {
                        self.focus_search();
                        return;
                    }
                    "1" | "2" | "3" | "4" | "5" => {
                        if let Some(target) = page_by_number(self.style, (c.as_bytes()[0] - b'0') as usize)
                            && self.page != target
                        {
                            self.set_page(target);
                        }
                        if let Some(g) = &self.gpu {
                            g.window.request_redraw();
                        }
                        return;
                    }
                    _ => {}
                }
            }

        let focused = self.ui.as_ref().is_some_and(|u| u.focus.is_some());
        if self.shortcut(&key.logical_key, focused) {
            return;
        }
        if focused {
            let Some(ui) = &mut self.ui else { return };
            ui.shift_key = shift;
            if ctrl {
                if let Key::Character(c) = &key.logical_key {
                    match c.to_ascii_lowercase().as_str() {
                        "a" => ui.select_all = true,
                        "c" => ui.copy = true,
                        "x" => ui.cut = true,
                        "v" => ui.paste = true,
                        _ => return,
                    }
                } else {
                    return;
                }
            } else {
                match &key.logical_key {
                    // Do not cycle style on Tab while a text field is focused.
                    Key::Named(NamedKey::Tab) => return,
                    Key::Named(NamedKey::Enter) => ui.enter = true,
                    Key::Named(NamedKey::Escape) => {
                        ui.focus = None;
                        self.search_open = false;
                    }
                    Key::Named(NamedKey::Backspace) => ui.backspace = true,
                    Key::Named(NamedKey::Delete) => ui.delete = true,
                    Key::Named(NamedKey::ArrowLeft) => ui.key_left = true,
                    Key::Named(NamedKey::ArrowRight) => ui.key_right = true,
                    Key::Named(NamedKey::Home) => ui.key_home = true,
                    Key::Named(NamedKey::End) => ui.key_end = true,
                    _ => match &key.text {
                        Some(t) if !t.chars().any(char::is_control) => ui.typed.push_str(t),
                        _ => return,
                    },
                }
            }
            if let Some(g) = &self.gpu {
                g.window.request_redraw();
            }
            return;
        }

        // Unfocused keyboard navigation & shortcuts.
        match &key.logical_key {
            Key::Named(NamedKey::Escape) => {
                if self.search_open {
                    self.search_open = false;
                } else if self.now_expanded {
                    self.now_expanded = false;
                } else if self.menu.take().is_none() {
                    self.kb_row = None;
                }
            }
            Key::Named(NamedKey::Tab) if self.menu.is_none() => self.next_style(),
            Key::Character(c) if c.eq_ignore_ascii_case("s") && !ctrl => {
                self.shuffle = !self.shuffle;
                let msg = if self.shuffle { self.tr("الخلط: شغال", "Shuffle: On") } else { self.tr("الخلط: طافي", "Shuffle: Off") }.to_string();
                self.toast(msg);
            }
            Key::Character(c) if c.eq_ignore_ascii_case("k") && !ctrl => self.toggle_karaoke(),
            // The queue is not a tab in liquid glass: Q opens it, and Q again goes back.
            Key::Character(c) if c.eq_ignore_ascii_case("q") && !ctrl => {
                let back = if self.pill_mode() { Page::Home } else { Page::Songs };
                self.set_page(if self.page == Page::Queue { back } else { Page::Queue });
            }
            Key::Character(c) if c.eq_ignore_ascii_case("g") && !ctrl => {
                self.desktop_glass = !self.desktop_glass;
                if let Some(tb) = &self.taskbar {
                    tb.set_backdrop(self.desktop_glass);
                }
                self.save_theme();
                let msg = if self.desktop_glass {
                    self.tr("زجاج على سطح المكتب: شغال ✨", "Desktop Glass: On ✨")
                } else {
                    self.tr("زجاج على سطح المكتب: طافي", "Desktop Glass: Off")
                }
                .to_string();
                self.toast(msg);
            }
            Key::Character(c) if c == "[" && !ctrl => self.nudge_lyrics(-0.5),
            Key::Character(c) if c == "]" && !ctrl => self.nudge_lyrics(0.5),
            Key::Named(NamedKey::ArrowDown) if self.page == Page::Songs => {
                let len = self.list_len();
                if len > 0 {
                    let next = self.kb_row.map_or(0, |r| (r + 1).min(len - 1));
                    self.kb_row = Some(next);
                    self.scroll_to_row(next, k);
                }
            }
            Key::Named(NamedKey::ArrowUp) if self.page == Page::Songs => {
                let len = self.list_len();
                if len > 0 {
                    let prev = self.kb_row.map_or(0, |r| r.saturating_sub(1));
                    self.kb_row = Some(prev);
                    self.scroll_to_row(prev, k);
                }
            }
            Key::Named(NamedKey::PageDown) if self.page == Page::Songs => {
                let len = self.list_len();
                if len > 0 {
                    let step = ((self.page_rect[3] - LIST_TOP * k) / (52.0 * k)).floor().max(1.0) as usize;
                    let next = self.kb_row.map_or(0, |r| (r + step).min(len - 1));
                    self.kb_row = Some(next);
                    self.scroll_to_row(next, k);
                }
            }
            Key::Named(NamedKey::PageUp) if self.page == Page::Songs => {
                let len = self.list_len();
                if len > 0 {
                    let step = ((self.page_rect[3] - LIST_TOP * k) / (52.0 * k)).floor().max(1.0) as usize;
                    let prev = self.kb_row.map_or(0, |r| r.saturating_sub(step));
                    self.kb_row = Some(prev);
                    self.scroll_to_row(prev, k);
                }
            }
            Key::Named(NamedKey::Enter) if self.page == Page::Songs => {
                if let Some(row) = self.kb_row {
                    if !self.playlists.is_empty() {
                        if let Some(p) = self.playlists.get(row) {
                            let id = p.id.clone();
                            self.playlists.clear();
                            self.kb_row = None;
                            self.ask_account(async move { Got::List(Shelf::Mine, async { signed().await?.playlist_tracks(id).await }.await) });
                        }
                    } else if row < self.list_len() {
                        self.activate_row(row);
                    }
                }
            }
            _ => match &key.text {
                // Typing with nothing focused goes to the search field.
                Some(t) if !t.chars().any(char::is_control) && !ctrl => {
                    if self.pill_mode() && self.page != Page::Songs {
                        self.set_page(Page::Songs);
                    }
                    if let Some(ui) = &mut self.ui {
                        ui.focus = Some(SEARCH);
                        ui.caret = self.query.len();
                        ui.anchor = self.query.len();
                        ui.typed.push_str(t);
                    }
                }
                _ => return,
            },
        }
        if let Some(g) = &self.gpu {
            g.window.request_redraw();
        }
    }

    /// Fetches YouTube Music account search history & live suggestions for `input`.
    fn request_search_suggestions(&mut self, input: String) {
        self.search_asked_for = Some(input.clone());
        self.ask_account(async move {
            let Ok(api) = suggest_api().await else { return Got::SearchSuggestions(input, Vec::new()) };
            let list = api.search_suggestions(input.clone()).await.unwrap_or_default();
            Got::SearchSuggestions(input, list)
        });
    }

    /// Searches YouTube Music — or opens Spotify, SoundCloud, YouTube song/album/playlist/artist links directly.
    fn search(&mut self) {
        let q = self.query.trim().to_string();
        if q.is_empty() {
            return;
        }
        // Keep recent searches locally so newly searched terms show immediately in the search popover.
        self.search_history.retain(|s| !s.eq_ignore_ascii_case(&q));
        self.search_history.insert(0, q.clone());
        self.search_history.truncate(12);
        self.search_open = false;
        if let Some(target) = rymplayer::links::parse(&q) {
            use rymplayer::links::Target;
            match target {
                Target::Album(id) => {
                    self.open_album("Album".into(), id);
                    return;
                }
                Target::Playlist(id) => {
                    self.open_link("Playlist".into(), rymplayer::api::Link::Playlist(id));
                    return;
                }
                Target::Mix(id) => {
                    self.open_link("Mix".into(), rymplayer::api::Link::Mix(id));
                    return;
                }
                Target::Artist(cid) => {
                    let ar = self.config.arabic;
                    self.page = Page::Songs;
                    self.toast(if ar { "جاي يفتح صفحة الفنان…" } else { "Opening artist…" });
                    self.ask_account(async move {
                        let res = async {
                            let api = match signed().await {
                                Ok(a) => a,
                                Err(_) => rymplayer::api::Api::guest().await?,
                            };
                            api.artist_page(cid).await
                        }
                        .await;
                        Got::Page(if ar { "الفنان".into() } else { "Artist".into() }, res)
                    });
                    return;
                }
                Target::Spotify { link, .. } => {
                    self.toast(if self.config.arabic { "جاي يستورد رابط سبوتيفاي…" } else { "Importing Spotify link…" });
                    self.ask_account(async move {
                        let res = async {
                            let api = match signed().await {
                                Ok(a) => a,
                                Err(_) => rymplayer::api::Api::guest().await?,
                            };
                            rymplayer::spotify::import(api, link).await
                        }
                        .await;
                        Got::Found(res)
                    });
                    return;
                }
                Target::SoundCloud { link, .. } => {
                    self.toast(if self.config.arabic { "جاي يفتح رابط ساوندكلاود…" } else { "Opening SoundCloud link…" });
                    self.ask(async move { Got::Found(rymplayer::soundcloud::open_link(link).await) });
                    return;
                }
                Target::Song(vid) => {
                    self.toast(if self.config.arabic { "جاي يفتح رابط الأغنية…" } else { "Opening song link…" });
                    self.ask(async move {
                        Got::Found(async { rymplayer::api::Api::guest().await?.search(vid).await }.await)
                    });
                    return;
                }
            }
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
                let _ = w.send_event(UserEvent::Wake);
            }
        });
    }

    /// [`App::ask`] for the account's own lists: see [`accounts::current`].
    fn ask_account(&self, job: impl std::future::Future<Output = Got> + Send + 'static) {
        let account = self.account;
        self.ask(async move { Got::Account(account, Box::new(job.await)) });
    }

    /// Shows `page`; the Home page's numbers are read again each time it opens.
    fn set_page(&mut self, page: Page) {
        self.page = page;
        self.page_in = Spring { x: 1.0, v: 0.0 };
        // Measured when Settings opens: it reads a folder of thousands of files.
        if page == Page::Settings {
            self.ask(async { Got::Cache(tokio::task::spawn_blocking(rymplayer::stream::cache_size).await.unwrap_or(0), None) });
        }
        if page == Page::Home {
            self.home_scroll = 0.0;
            self.home_scroll_to = 0.0;
            // Back and forth between the lyrics and Home shouldn't read the files each time.
            if self.home_at.is_none_or(|t| t.elapsed().as_secs() > 30) {
                self.request_home();
            }
            self.request_feed();
        }
    }

    /// RyM's "For you" from YouTube, kept for half an hour.
    fn request_feed(&mut self) {
        if self.for_you_at.is_some_and(|t| t.elapsed().as_secs() < 1800) {
            return;
        }
        // A library without its own guard would send a saved AI key in the open from inside the feed.
        if rymplayer::ai::settings().is_some() && aiset::ai_settings().is_none() {
            return;
        }
        self.for_you_at = Some(Instant::now());
        let account = self.account;
        self.ask_account(async move {
            let api = match signed().await {
                Ok(a) => Ok(a),
                Err(_) => rymplayer::api::Api::guest().await,
            };
            Got::ForYou(account, match api {
                Ok(api) => rymplayer::feed::refresh(api).await.map(|f| f.home),
                Err(e) => Err(e),
            })
        });
    }

    /// Keeps the played songs under RyM's cache limit, the ones heard longest ago going first.
    fn trim_cache(&self) {
        let limit = self.config.cache_limit_gb;
        let keep = self.tracks.get(self.song).map(|t| t.video_id.clone()).unwrap_or_default();
        self.rt.spawn_blocking(move || rymplayer::stream::trim_cache(limit, &keep));
    }

    /// Reads the Home page's data off the window's thread.
    fn request_home(&mut self) {
        self.ask(async { Got::Home(tokio::task::spawn_blocking(home::load).await.unwrap_or_default()) });
    }

    /// Fills the songs list from `shelf`.
    fn open_shelf(&mut self, shelf: Shelf) {
        self.shelf = shelf;
        self.view_title = None;
        self.playlists.clear();
        match shelf {
            Shelf::Recent => self.ask_account(async move { Got::List(shelf, Ok(rymplayer::recent::tracks())) }),
            Shelf::Liked => self.ask_account(async move { Got::List(shelf, Ok(rymplayer::likes::load().0)) }),
            Shelf::Home => self.ask_account(async move { Got::List(shelf, async { signed().await?.home().await }.await) }),
            Shelf::Mine => self.ask_account(async move { Got::Playlists(shelf, async { signed().await?.library_playlists().await }.await) }),
            Shelf::Downloads => {
                // RyM's folders: Music, the ones from the settings, and where RyM saves.
                let mut dirs = rymplayer::local::folders(&self.config.local_folders);
                let saved = rymplayer::stream::music_dir();
                if !dirs.contains(&saved) {
                    dirs.push(saved);
                }
                self.ask(async move {
                    let list = tokio::task::spawn_blocking(move || rymplayer::local::scan(&dirs)).await.unwrap_or_default();
                    Got::List(shelf, Ok(list))
                })
            }
            Shelf::AiPicks => {
                let ar = self.config.arabic;
                self.toast(if ar { "جاي يجيب اختيارات الذكاء الاصطناعي…" } else { "Getting AI picks…" });
                let empty_msg = if ar {
                    "ماكو اختيارات AI بعد (فعّل RyM AI من الإعدادات أو اسمع كم أغنية)"
                } else {
                    "No AI picks yet (enable RyM AI in Settings or play a few songs)"
                };
                self.ask_account(async move {
                    let res = async {
                        let api = match signed().await {
                            Ok(a) => a,
                            Err(_) => rymplayer::api::Api::guest().await?,
                        };
                        let picks = if aiset::ai_settings().is_some() { rymplayer::ai::picks(api).await } else { Vec::new() };
                        if picks.is_empty() {
                            anyhow::bail!("{empty_msg}")
                        }
                        Ok(picks)
                    }
                    .await;
                    Got::List(shelf, res)
                });
            }
        }
    }

    /// The UI for this frame: the toolbar and page tabs over everything, and the page's
    /// content under the glass.
    fn build_ui(&mut self, sw: f32, sh: f32, k: f32, dt: f32) {
        self.under = None;
        // Home exists in expressive and liquid glass only: leaving it (Tab, the theme file, Settings) lands on Songs.
        self.page = page_for_style(self.page, self.style);
        let (Some(mut ui), Some(mut font_system)) = (self.ui.take(), self.fonts.take()) else { return };
        ui.begin(k);
        if self.page != Page::Settings {
            self.leave_ai(&mut ui);
        }
        self.look = self.look_now();
        self.move_look(dt);
        (ui.light, ui.colors, ui.accent) = (self.look.light, self.look.colors, self.look.accent);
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
            ui.rect(c, 28.0 * k, rgba(r.surface_container, 1.0));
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
                ui.rect([x, y, w, h], self.round(h), self.picked(0.16));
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
            ui.text(fonts, self.page.label(self.config.arabic), 48.0 * k, 26.0 * k, 40.0, [1.0; 4], page_w - 96.0 * k);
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
            let liked = self.tracks.get(row).is_some_and(|t| self.likes.contains(&t.video_id));
            let like_label = match (liked, ar) {
                (true, true) => "إلغاء الإعجاب",
                (false, true) => "إعجاب ♥",
                (true, false) => "Unlike",
                (false, false) => "Like ♥",
            };
            let items = if ar {
                ["تشغيل الآن", "تشغيل تالي (انتظار)", "بدء راديو 📻", like_label, "مشاهدة الفيديو 🎬", "تنزيل فيديو 🎬", "صفحة الفنان", "صفحة الألبوم", "تنزيل للأوفلاين", "نسخ الاسم", "نسخ رابط الأغنية", "اقترح أكثر 👍", "لا تقترح 👎"]
            } else {
                ["Play now", "Play next (Queue)", "Start Radio 📻", like_label, "Watch Video 🎬", "Download Video 🎬", "Artist page", "Album page", "Download offline", "Copy title", "Copy link", "Recommend more 👍", "Don't recommend 👎"]
            };
            let picked = ui.menu(fonts, pos, [sw, sh], &items, self.style <= 1 && !self.mini_mode);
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
        if let Some((choice, row)) = menu_act {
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
                        self.download_video(t);
                    }
                }
                6 => {
                    if let Some(t) = self.tracks.get(row).cloned() {
                        self.open_artist(t.artist, t.artist_id);
                    }
                }
                7 => {
                    if let Some(t) = self.tracks.get(row).cloned() {
                        if let Some(aid) = t.album_id {
                            let label = if t.album.is_empty() { t.title } else { t.album };
                            self.open_album(label, aid);
                        } else {
                            self.toast(if self.config.arabic { "ماكو معرّف ألبوم لهالأغنية" } else { "This song has no album id" });
                        }
                    }
                }
                8 => {
                    if let Some(t) = self.tracks.get(row).cloned() {
                        self.download_track(t);
                    }
                }
                9 => {
                    if let Some(t) = self.tracks.get(self.song)
            && self.at > 5.0
        {
            rymplayer::talk_place::note(&t.video_id, self.at, self.length());
        }
        let names = self.names();
                    if let Some(name) = names.get(row) {
                        ui::copy_text(name);
                        self.toast(if self.config.arabic { "اننسخ الاسم" } else { "Title copied" });
                    }
                }
                10 => {
                    if let Some(t) = self.tracks.get(row) {
                        let url = format!("https://music.youtube.com/watch?v={}", t.video_id);
                        ui::copy_text(&url);
                        self.toast(if self.config.arabic { "اننسخ رابط الأغنية 🔗" } else { "Link copied 🔗" });
                    }
                }
                11 | 12 => {
                    if let Some(t) = self.tracks.get(row).cloned() {
                        if choice == 11 {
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
    fn next_frame(&mut self, moving: bool) {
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
    fn mini_player_ui(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, sw: f32, sh: f32, k: f32, act: &mut Option<u8>, expand: &mut bool) {
        ui.layer = ui::OVER;
        let pad = 10.0 * k;
        let card = [pad, pad, sw - 2.0 * pad, sh - 2.0 * pad];
        ui.rect(card, 18.0 * k, [0.09, 0.09, 0.12, 0.88]);
        ui.border(card, 18.0 * k, 1.0 * k, [1.0, 1.0, 1.0, 0.16]);
        let pic_s = (card[3] - 28.0 * k).clamp(48.0 * k, 88.0 * k);
        ui.picture([card[0] + 10.0 * k, card[1] + 10.0 * k, pic_s, pic_s], 12.0 * k, [COVER as f32; 2]);
        let tx = card[0] + pic_s + 22.0 * k;
        let tw = (card[0] + card[2] - tx - 78.0 * k).max(60.0 * k);
        if let Some(t) = self.tracks.get(self.song)
            && self.at > 5.0
        {
            rymplayer::talk_place::note(&t.video_id, self.at, self.length());
        }
        let names = self.names();
        let now = &names[self.song % names.len()];
        let (artist, title) = now.split_once(" · ").unwrap_or(("", now));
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
    fn play_from(&mut self, row: Vec<Track>, i: usize) {
        if i >= row.len() {
            return;
        }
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
    fn home_page(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, k: f32) {
        // Expressive uses the cover's Material colours; liquid glass draws white on clear glass.
        let glass = self.style != EXPRESSIVE;
        let mut r = self.roles().unwrap_or_else(|| rymplayer::material::scheme(u32::from_be_bytes([0, self.tint[0], self.tint[1], self.tint[2]]), true));
        if glass {
            (r.on_surface, r.on_surface_variant, r.primary, r.on_secondary_container) = (0xFFFFFF, 0xB9BDC6, 0xFFFFFF, 0xFFFFFF);
            (r.surface_container_high, r.secondary_container) = (0xFFFFFF, 0xFFFFFF);
        }
        let (wa, ya, ba) = if glass { (0.10, 0.16, 0.26) } else { (1.0, 1.0, 1.0) };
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
                let area = [wcard[0] + 230.0 * k, wcard[1] + 24.0 * k, (wcard_w - 254.0 * k).max(70.0 * k), 112.0 * k];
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
                    Some(t) => t.video_id.clone(),
                    None => format!("artist:{}", c.label),
                };
                let radius = if c.track.is_some() { 16.0 * k } else { card / 2.0 };
                if ui.has_thumb(&thumb_key) {
                    ui.thumb(pic, radius, &thumb_key);
                    if hot {
                        ui.border(pic, radius, 1.5 * k, [1.0, 1.0, 1.0, 0.34]);
                    }
                } else {
                    let hash = c.label.bytes().fold(0u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
                    let (bg, fg) = match hash % 3 {
                        0 => (r.primary_container, r.on_primary_container),
                        1 => (r.secondary_container, r.on_secondary_container),
                        _ => (r.tertiary_container, r.on_tertiary_container),
                    };
                    ui.rect(pic, radius, rgba(bg, 1.0));
                    let letter = home::artist_initial(&c.label).to_uppercase().to_string();
                    let [tw, th] = ui.measure(fonts, &letter, 44.0);
                    ui.text(fonts, &letter, x + (card - tw) / 2.0, y + (card - th) / 2.0, 44.0, rgba(fg, 1.0), f32::MAX);
                    if self.thumbs_asked.insert(thumb_key.clone()) {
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
                                .find(|t| t.thumb.is_some() && t.artist.to_lowercase().contains(&artist_name.to_lowercase()))
                                .cloned();
                            self.ask(async move {
                                let px = if let Some(raw) = read_cached_thumb(&thumb_key) {
                                    Some(raw)
                                } else if let Some(t) = known {
                                    small_cover_keyed(&thumb_key, &t).await
                                } else {
                                    async {
                                        let api = rymplayer::api::Api::guest().await.ok()?;
                                        let found = api.search(artist_name).await.ok()?;
                                        let first = found.into_iter().find(|t| t.thumb.is_some())?;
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
                if hot && ui.pressed {
                    let screen_pic = [pic[0] + ui.shift[0], pic[1] + ui.shift[1], pic[2], pic[3]];
                    hit = Some((ri, ci, c.track.as_ref().map(|t| (t.video_id.clone(), screen_pic, radius))));
                }
            }
            y += cell_h + 28.0 * k;
        }
        self.home_h = y + self.home_scroll + 40.0 * k;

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
    fn home_rows(&self) -> (Vec<home::Row>, Vec<usize>) {
        let shown = home::up_next_indices(&self.queue, self.tracks.len(), self.song);
        let up: Vec<Track> = shown.iter().map(|&i| self.tracks[i].clone()).collect();
        // shortcut: the rows are rebuilt each frame (about a hundred small clones); cache them if this page gets heavy.
        let mut rows = self.home.as_ref().map(|h| home::rows(h, &up, self.config.arabic)).unwrap_or_default();
        // For you comes right after what is coming next.
        let at = usize::from(rows.first().is_some_and(|r| r.kind == home::Kind::UpNext));
        rows.splice(at..at, home::feed_rows(&self.for_you, self.config.arabic));
        (rows, shown)
    }

    /// Card `ci` of row `ri` was pressed (by the mouse or by a screen reader).
    fn home_click(&mut self, ri: usize, ci: usize) {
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

    fn songs_page(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, sh: f32, k: f32) {
        // The shelves, above the list (in the side list when expressive), or a back header
        // when viewing an artist/album/playlist page.
        let grid = self.grid_view && self.playlists.is_empty();
        let (_, _, _, _, gx0) = grid_metrics(self.page_rect[2], k);
        let base_x = if grid { gx0 } else { 48.0 * k };
        let mut x = base_x;
        let ar = self.config.arabic;
        let search_w = if grid { (self.page_rect[2] - 2.0 * gx0).min(544.0 * k) } else { 544.0 * k };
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
                    ui.rect(r, self.round(r[3]), self.picked(0.16));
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
            let tr = [x, 62.0 * k, tw, 32.0 * k];
            ui.rect(tr, self.round(tr[3]), self.picked(0.14));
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
                self.ask_account(async move { Got::List(Shelf::Mine, async { signed().await?.playlist_tracks(id).await }.await) });
            }
            return;
        }
        if let Some(t) = self.tracks.get(self.song)
            && self.at > 5.0
        {
            rymplayer::talk_place::note(&t.video_id, self.at, self.length());
        }
        let names = self.names();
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
            for (i, name) in names.iter().enumerate().skip(first) {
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
                    if ui.has_thumb(&t.video_id) {
                        ui.thumb(art, 14.0 * k, &t.video_id);
                    } else {
                        ui.rect(art, 14.0 * k, [1.0, 1.0, 1.0, 0.08]);
                        let ic = 28.0 * k;
                        ui.icon(icons::SONGS, [art[0] + (art_s - ic) / 2.0, art[1] + (art_s - ic) / 2.0, ic, ic], [1.0, 1.0, 1.0, 0.35]);
                        if t.thumb.is_some() && self.thumbs_asked.insert(t.video_id.clone()) {
                            let t = t.clone();
                            self.ask(async move { Got::Thumb(t.video_id.clone(), small_cover(&t).await) });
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
                let (artist, title) = name.split_once(" · ").unwrap_or(("", name.as_str()));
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
        for (i, name) in names.iter().enumerate().skip(first) {
            let top = LIST_TOP * k + i as f32 * row - self.scroll;
            if top + row < LIST_TOP * k {
                continue;
            }
            if top > draw_bottom {
                break;
            }
            let e = entrance(self.list_in, i - first);
            (ui.shift[1], ui.fade) = (base_y + (1.0 - e) * 26.0 * k, base_fade * e);
            let r = [48.0 * k, top + 2.0 * k, 544.0 * k, row - 4.0 * k];
            if i == self.song && !self.tracks.is_empty() {
                ui.rect(r, self.round(r[3]), self.picked(0.14));
            } else if hover == Some(i) {
                ui.rect(r, 12.0 * k, [1.0, 1.0, 1.0, 0.07]);
            }
            if self.kb_row == Some(i) {
                ui.border(r, self.round(r[3]), 1.5 * k, [1.0, 1.0, 1.0, 0.55]);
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
            let th = ui.measure(fonts, name, 22.0)[1];
            ui.text(fonts, name, tx, top + (row - th) / 2.0, 22.0, [1.0; 4], 520.0 * k - (tx - 64.0 * k));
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
    fn playing_page(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, sw: f32, sh: f32, k: f32) {
        if let Some(t) = self.tracks.get(self.song)
            && self.at > 5.0
        {
            rymplayer::talk_place::note(&t.video_id, self.at, self.length());
        }
        let names = self.names();
        let (title, artist) = match names[self.song % names.len()].split_once(" · ") {
            Some((a, t)) => (t.to_string(), a.to_string()),
            None => (names[self.song % names.len()].clone(), String::new()),
        };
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
            btns.push((if ar { "تنزيل ⬇" } else { "Download ⬇" }, false, 3));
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
                ui.rect(r, self.round(r[3]), self.picked(0.24));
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
        let has_rom = self.romaji.len() == self.lyrics.len() && self.config.romaji;
        let f = pill::lyric_factor(self.config.lyrics_font);
        let line = f * if has_rom { 62.0 * k } else { 48.0 * k };
        // The lyrics start under the controls and seek bar.
        let first = seek_y + 38.0 * k;
        let middle = (sh * 0.62).max(first + 2.0 * line);
        for (i, (_, text)) in self.lyrics.iter().enumerate() {
            let off = i as f32 - now.map_or(-1.0, |n| n as f32);
            let y = middle + off * line;
            if y < first || y > sh - if top > 0.0 { 40.0 } else { 140.0 } * k {
                continue;
            }
            let lit = Some(i) == now;
            if lit {
                let start_t = self.lyrics[i].0;
                let end_t = self.lyrics.get(i + 1).map_or(self.length(), |(t, _)| *t);
                let fill = ((pos - start_t) / (end_t - start_t).max(0.2)).clamp(0.0, 1.0);
                let [tw, th] = ui.measure(fonts, text, 30.0 * f);
                let bw = (tw + 28.0 * k).min(sw - 32.0 * k);
                let bx = (sw - bw) / 2.0;
                let bh = th + 8.0 * k;
                ui.rect([bx, y - 4.0 * k, bw, bh], bh / 2.0, [1.0, 1.0, 1.0, 0.08]);
                ui.rect([bx, y - 4.0 * k, bw * fill, bh], bh / 2.0, self.picked(0.22));
            }
            centred(ui, fonts, text, y, f * if lit { 30.0 } else { 24.0 }, if lit { 1.0 } else { 0.4 });
            if has_rom && let Some(rom) = self.romaji.get(i) && !rom.is_empty() {
                centred(ui, fonts, rom, y + f * if lit { 34.0 } else { 28.0 } * k, 15.0, if lit { 0.72 } else { 0.28 });
            }
        }
    }

    /// The songs queued to play next; each can be taken out.
    fn queue_page(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, k: f32) {
        if let Some(t) = self.tracks.get(self.song)
            && self.at > 5.0
        {
            rymplayer::talk_place::note(&t.video_id, self.at, self.length());
        }
        let names = self.names();
        let ar = self.config.arabic;
        if self.queue.is_empty() {
            let msg = if ar { "قائمة الانتظار فاضية: كليك يمين على أغنية يضيفها" } else { "Queue is empty: right-click any song to add it" };
            ui.text(fonts, msg, 64.0 * k, LIST_TOP * k + 16.0 * k, 20.0, [1.0, 1.0, 1.0, 0.6], f32::MAX);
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

        // The side list, under the title bar.
        let top = self.bar_height(k);
        let side = [gap, gap + top, side_w - gap, sh - bar_h - 3.0 * gap - top];
        ui.rect(side, 28.0 * k, rgba(r.surface_container, 1.0));
        ui.claim(side);
        let (px, pw, ph) = (side[0] + 12.0 * k, side[2] - 24.0 * k, 44.0 * k);
        let mut y = side[1] + 20.0 * k;
        // The title bar says RyM already, except in full screen.
        if top == 0.0 {
            ui.text(fonts, "RyM", side[0] + 24.0 * k, y, 26.0, rgba(r.primary, 1.0), f32::MAX);
            y += 54.0 * k;
        }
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
        let ar = self.config.arabic;
        for &page in Page::pages(self.style) {
            if pill(ui, fonts, y, page.icon(), page.label(ar), self.page == page) && self.page != page {
                *go = Some(page);
            }
            y += ph + 4.0 * k;
        }
        y += 16.0 * k;
        ui.text(fonts, if ar { "المكتبة" } else { "Library" }, px + 20.0 * k, y, 14.0, rgba(r.on_surface_variant, 0.8), f32::MAX);
        y += 30.0 * k;
        for s in Shelf::ALL {
            if pill(ui, fonts, y, s.icon(), s.label(ar), self.page == Page::Songs && self.shelf == s) {
                *go = (self.page != Page::Songs).then_some(Page::Songs);
                *shelf = Some(s);
            }
            y += ph + 4.0 * k;
        }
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
        ui.rect(bar, 28.0 * k, rgba(r.surface_container_high, 1.0));
        ui.claim(bar);
        if let Some(t) = self.tracks.get(self.song)
            && self.at > 5.0
        {
            rymplayer::talk_place::note(&t.video_id, self.at, self.length());
        }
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
        let mut done = (self.at / self.length()).clamp(0.0, 1.0);
        if ui.drag_bar(SEEK_BAR, hit, line[0], line[2], &mut done) {
            self.seek_to(done);
        }
        self.progress(ui, line, done, rgba(r.surface_container_highest, 1.0), Some(rgba(r.primary, 1.0)));

        ([side_w + gap, gap + top, sw - side_w - 2.0 * gap, sh - bar_h - 3.0 * gap - top], entered)
    }

    /// Material 3 colours from the cover, while the style is expressive.
    /// The loudest the volume goes (1 = 100%), RyM's "Volume up to".
    fn vol_max(&self) -> f32 {
        self.config.volume_max.clamp(1.0, 3.0)
    }

    fn roles(&self) -> Option<rymplayer::material::Roles> {
        let [r, g, b] = self.look.seed.unwrap_or(self.tint);
        (self.style == EXPRESSIVE).then(|| rymplayer::material::scheme(u32::from_be_bytes([0, r, g, b]), true))
    }

    /// What marks the chosen tab or row: a pill in the cover's secondary colour when
    /// expressive, else white at `a`.
    fn picked(&self, a: f32) -> [f32; 4] {
        let [red, green, blue] = self.look.accent.unwrap_or([1.0; 3]);
        self.roles().map_or([red, green, blue, a], |r| rgba(r.secondary_container, 1.0))
    }

    /// Corner radius for a highlight `h` tall: a full pill when expressive.
    fn round(&self, h: f32) -> f32 {
        if self.style == EXPRESSIVE { h / 2.0 } else { h * 0.3 }
    }

    /// True when the window uses a pure white day background (Light Mode on, Song colour & Reflections off).
    fn is_light_bg(&self) -> bool {
        let cap_live = {
            #[cfg(windows)]
            {
                self.capture.as_ref().is_some_and(|c| c.total() > 0) && self.gpu.as_ref().is_some_and(|g| g.glass.desk_idx.is_some())
            }
            #[cfg(not(windows))]
            {
                false
            }
        };
        self.light_mode && !self.song_color && !cap_live && self.style == 0
    }

    /// Full settings: account sign-in, audio speed/EQ/reverb, and glass/style look.
    fn settings_page(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, sw: f32, sh: f32, k: f32) {
        let x = 64.0 * k;
        let max_x = (sw - self.content_off[0] - 32.0 * k).min(680.0 * k).max(x + 240.0 * k);
        let ar = self.config.arabic;
        let max_s = (self.settings_h - (sh - LIST_TOP * k)).max(0.0);
        self.settings_scroll_to = self.settings_scroll_to.clamp(0.0, max_s);
        self.settings_scroll = self.settings_scroll.clamp(0.0, max_s);
        let mut y = LIST_TOP * k + 8.0 * k - self.settings_scroll;

        // 0. Language toggle (Arabic / English, synced with RyM Config).
        let lang_lbl = if ar { "اللغة: العربية (اضغط للإنكليزية)" } else { "Language: English (click for Arabic)" };
        let lw = ui.measure(fonts, lang_lbl, 15.0)[0] + 28.0 * k;
        ui.rect([x, y, lw, 34.0 * k], self.round(34.0 * k), self.picked(0.18));
        if ui.button(fonts, [x, y, lw, 34.0 * k], lang_lbl) {
            self.toggle_language();
        }
        y += 48.0 * k;

        // 1. Account / Sign-in section.
        ui.text(fonts, if ar { "الحساب (YouTube Music)" } else { "Account (YouTube Music)" }, x, y, 20.0, [1.0, 1.0, 1.0, 0.8], f32::MAX);
        y += 34.0 * k;
        let signed_in = rymplayer::secret::has_cookie();
        let status_txt = if self.signing_in {
            if ar { "جاي يسجّل دخول…" } else { "Signing in…" }
        } else if signed_in {
            if ar { "مسجّل دخول ✓ (الرئيسية وقوائمي والإعجابات شغالة)" } else { "Signed in ✓ (Home, Playlists & Likes active)" }
        } else {
            if ar { "وضع الضيف (سجّل دخول حتى تفتح الرئيسية وقوائمك)" } else { "Guest mode (sign in for Home & Playlists)" }
        };
        ui.text(fonts, status_txt, x, y, 15.0, [1.0, 1.0, 1.0, 0.7], f32::MAX);
        y += 30.0 * k;
        if signed_in {
            if ui.button(fonts, [x, y, 150.0 * k, 34.0 * k], if ar { "تسجيل الخروج" } else { "Sign out" }) {
                rymplayer::secret::forget_cookie();
                let msg = self.tr("تم تسجيل الخروج", "Signed out").to_string();
                self.toast(msg);
            }
        } else if ui.button(fonts, [x, y, 230.0 * k, 34.0 * k], if ar { "تسجيل الدخول بيوتيوب ميوزك" } else { "Sign in to YouTube Music" }) {
            self.start_sign_in();
        }
        // Discord RPC, Auto-Radio, Desktop Glass toggles + Last.fm status.
        y += 46.0 * k;
        let mut tx = x;
        let fps_lbl = match (self.fps_limit, ar) {
            (0, true) => "الفريمات: تلقائي".to_string(),
            (0, false) => "Frames: Auto".to_string(),
            (n, true) => format!("الفريمات: {n} بالثانية"),
            (n, false) => format!("Frames: {n} fps"),
        };
        let toggles = [
            (if self.config.discord { if ar { "Discord RPC: شغال" } else { "Discord RPC: On" } } else if ar { "Discord RPC: طافي" } else { "Discord RPC: Off" }, self.config.discord, 0u8),
            (if self.auto_radio { if ar { "راديو تلقائي: شغال" } else { "Auto-Radio: On" } } else if ar { "راديو تلقائي: طافي" } else { "Auto-Radio: Off" }, self.auto_radio, 1u8),
            (if self.desktop_glass { if ar { "زجاج على سطح المكتب: شغال" } else { "Desktop Glass: On" } } else if ar { "زجاج على سطح المكتب: طافي" } else { "Desktop Glass: Off" }, self.desktop_glass, 2u8),
            (if self.song_color { if ar { "لون الأغنية بالخلفية: شغال" } else { "Song colour: On" } } else if ar { "لون الأغنية بالخلفية: طافي" } else { "Song colour: Off" }, self.song_color, 4u8),
            (if self.light_mode { if ar { "وضع النهار: شغال" } else { "Light Mode: On" } } else if ar { "وضع النهار: طافي" } else { "Light Mode: Off" }, self.light_mode, 5u8),
            (if self.rain_on { if ar { "مطر على الزجاج: شغال" } else { "Rain on glass: On" } } else if ar { "مطر على الزجاج: طافي" } else { "Rain on glass: Off" }, self.rain_on, 6u8),
            (if self.desktop_capture { if ar { "انكسار سطح المكتب: شغال" } else { "Desktop Refraction: On" } } else if ar { "انكسار سطح المكتب: طافي" } else { "Desktop Refraction: Off" }, self.desktop_capture, 3u8),
            (&fps_lbl, self.fps_limit > 0, 7u8),
        ];
        for (lbl, on, code) in toggles {
            let w = ui.measure(fonts, lbl, 14.0)[0] + 24.0 * k;
            if tx > x && tx + w > max_x {
                tx = x;
                y += 40.0 * k;
            }
            let r = [tx, y, w, 32.0 * k];
            if on {
                ui.rect(r, self.round(r[3]), self.picked(0.22));
            }
            if ui.button(fonts, r, lbl) {
                match code {
                    0 => {
                        self.config.discord = !self.config.discord;
                        self.save_config();
                        if !self.config.discord {
                            rymplayer::discord::show(&self.config.discord_app_id, rymplayer::discord::Show::Off);
                        } else {
                            self.media_told = None;
                        }
                    }
                    1 => self.auto_radio = !self.auto_radio,
                    2 => {
                        self.desktop_glass = !self.desktop_glass;
                        if let Some(tb) = &self.taskbar {
                            tb.set_backdrop(self.desktop_glass);
                        }
                        self.save_theme();
                    }
                    3 => {
                        self.desktop_capture = !self.desktop_capture;
                        if self.desktop_capture {
                            // The window has to be left out of the picture it looks at.
                            let msg = if ar { "النافذة تختفي من تصوير ويندوز وهذا شغال — اضغط F12 للسكرين شوت 📸" } else { "Hidden from OS capture while on — press F12 for screenshot 📸" };
                            self.status = Some((msg.to_string(), Instant::now()));
                        }
                        self.save_theme();
                    }
                    4 => {
                        self.song_color = !self.song_color;
                        self.save_theme();
                    }
                    5 => {
                        self.light_mode = !self.light_mode;
                        if self.light_mode && (self.song_color || self.desktop_capture) {
                            let msg = if ar { "وضع النهار يشتغل من تطفي لون الأغنية والريفلكشن" } else { "Light Mode applies when Song colour & Reflections are off" };
                            self.status = Some((msg.to_string(), Instant::now()));
                        }
                        self.save_theme();
                    }
                    6 => {
                        self.rain_on = !self.rain_on;
                        self.save_theme();
                    }
                    7 => {
                        let hz = (1.0 / self.gap.as_secs_f32()).round() as u32;
                        self.fps_limit = next_choice(self.fps_limit as f32, &fps_choices(hz)) as u32;
                        self.save_theme();
                    }
                    _ => {}
                }
            }
            tx += w + 8.0 * k;
        }
        // Row 2 of toggles: Romaji lyrics, Mini-Player widget, and Sleep Timer.
        y += 42.0 * k;
        let mut rx = x;
        let rom_lbl = if self.config.romaji { if ar { "روماجي للياباني: شغال" } else { "Romaji: On" } } else if ar { "روماجي للياباني: طافي" } else { "Romaji: Off" };
        let rw = ui.measure(fonts, rom_lbl, 14.0)[0] + 24.0 * k;
        if self.config.romaji {
            ui.rect([rx, y, rw, 32.0 * k], self.round(32.0 * k), self.picked(0.22));
        }
        if ui.button(fonts, [rx, y, rw, 32.0 * k], rom_lbl) {
            self.config.romaji = !self.config.romaji;
            self.save_config();
        }
        rx += rw + 8.0 * k;
        let mini_lbl = if ar { "وضع الودجت المصغّر (Ctrl+M)" } else { "Mini-Player (Ctrl+M)" };
        let mw = ui.measure(fonts, mini_lbl, 14.0)[0] + 24.0 * k;
        if ui.button(fonts, [rx, y, mw, 32.0 * k], mini_lbl) {
            self.toggle_mini_mode();
        }
        rx += mw + 8.0 * k;
        let kar_lbl = if self.config.vocals_off { if ar { "كاريوكي (إزالة الصوت): شغال 🎤" } else { "Karaoke (Vocals Off): On 🎤" } } else if ar { "كاريوكي (إزالة الصوت): طافي" } else { "Karaoke: Off" };
        let kw = ui.measure(fonts, kar_lbl, 14.0)[0] + 24.0 * k;
        if self.config.vocals_off {
            ui.rect([rx, y, kw, 32.0 * k], self.round(32.0 * k), self.picked(0.22));
        }
        if ui.button(fonts, [rx, y, kw, 32.0 * k], kar_lbl) {
            self.toggle_karaoke();
        }
        y = self.ai_section(ui, fonts, x, y + 48.0 * k, max_x, k);
        let sleep_lbl = match self.sleep_until {
            Some(until) => {
                let rem = until.saturating_duration_since(Instant::now()).as_secs();
                if ar { format!("مؤقت النوم: باقي {}:{:02}", rem / 60, rem % 60) } else { format!("Sleep Timer: {}:{:02} left", rem / 60, rem % 60) }
            }
            None => if ar { "مؤقت النوم: طافي".to_string() } else { "Sleep Timer: Off".to_string() },
        };
        ui.text(fonts, &sleep_lbl, x, y + 6.0 * k, 15.0, [1.0, 1.0, 1.0, 0.8], f32::MAX);
        let mut sx = x + 190.0 * k;
        for (lbl, mins) in [(if ar { "طافي" } else { "Off" }, 0u64), (if ar { "15د" } else { "15m" }, 15), (if ar { "30د" } else { "30m" }, 30), (if ar { "60د" } else { "60m" }, 60)] {
            let w = ui.measure(fonts, lbl, 14.0)[0] + 20.0 * k;
            if ui.button(fonts, [sx, y, w, 30.0 * k], lbl) {
                self.sleep_until = (mins > 0).then(|| Instant::now() + std::time::Duration::from_secs(mins * 60));
                let msg = if mins > 0 {
                    if ar { format!("مؤقت النوم: {mins} دقيقة") } else { format!("Sleep timer: {mins} min") }
                } else if ar { "انطفى مؤقت النوم".into() } else { "Sleep timer off".into() };
                self.toast(msg);
            }
            sx += w + 8.0 * k;
        }
        if !self.config.lastfm_session.is_empty() {
            y += 40.0 * k;
            let lfm = if ar { format!("Last.fm متصل ✓ (@{})", self.config.lastfm_user) } else { format!("Last.fm connected ✓ (@{})", self.config.lastfm_user) };
            ui.text(fonts, &lfm, x, y, 14.0, [1.0, 1.0, 1.0, 0.7], f32::MAX);
        }
        y += 48.0 * k;

        // 2. Audio settings: Speed, Modes, EQ presets, Reverb (synced live with RyM Config).
        ui.text(fonts, if ar { "الصوت والمعادل (EQ)" } else { "Audio & Equalizer (EQ)" }, x, y, 20.0, [1.0, 1.0, 1.0, 0.8], f32::MAX);
        y += 34.0 * k;
        let mut mx = x;
        for (name, spd, pitch, rev) in rymplayer::fx::MODES {
            let w = ui.measure(fonts, name, 14.0)[0] + 24.0 * k;
            let active = (self.config.speed - spd).abs() < 0.02 && (self.config.reverb - rev).abs() < 0.05;
            if active {
                ui.rect([mx, y, w, 32.0 * k], self.round(32.0 * k), self.picked(0.2));
            }
            if ui.button(fonts, [mx, y, w, 32.0 * k], name) {
                self.config.speed = spd;
                self.config.pitch = pitch;
                self.config.reverb = rev;
                self.apply_speed();
                rymplayer::fx::set(self.config.fx());
                self.save_config();
            }
            mx += w + 8.0 * k;
        }
        y += 44.0 * k;
        let speed = self.speed_now();
        let speed_lbl = if ar { format!("السرعة  {speed:.2}x") } else { format!("Speed  {speed:.2}x") };
        ui.text(fonts, &speed_lbl, x, y, 16.0, [1.0, 1.0, 1.0, 0.8], f32::MAX);
        let mut sv = ((speed - 0.5) / 1.5).clamp(0.0, 1.0);
        if ui.slider(SPEED_SLIDER, [x, y + 26.0 * k, 360.0 * k, 26.0 * k], &mut sv) {
            self.set_speed_now(0.5 + sv * 1.5);
            self.config_moved = true;
        }
        y += 64.0 * k;

        let mut ex = x;
        for (i, (name, _)) in rymplayer::fx::PRESETS.iter().enumerate() {
            let w = ui.measure(fonts, name, 14.0)[0] + 24.0 * k;
            if self.config.eq_preset == i {
                ui.rect([ex, y, w, 32.0 * k], self.round(32.0 * k), self.picked(0.2));
            }
            if ui.button(fonts, [ex, y, w, 32.0 * k], name) {
                self.config.eq_preset = i;
                rymplayer::fx::set(self.config.fx());
                self.save_config();
            }
            ex += w + 8.0 * k;
        }
        y += 44.0 * k;
        if self.config.eq_preset == 5 {
            for (bi, &hz) in rymplayer::fx::BANDS.iter().enumerate() {
                let hz_lbl = if hz >= 1000.0 { format!("{:.1}kHz", hz / 1000.0) } else { format!("{hz:.0}Hz") };
                let db = self.config.eq_custom[bi];
                let lbl = format!("EQ {hz_lbl}  {db:+.1} dB");
                ui.text(fonts, &lbl, x, y, 14.0, [1.0, 1.0, 1.0, 0.78], 180.0 * k);
                let mut v = ((db + 12.0) / 24.0).clamp(0.0, 1.0);
                if ui.slider(EQ_SLIDER_BASE + bi as u64, [x + 184.0 * k, y, 220.0 * k, 24.0 * k], &mut v) {
                    self.config.eq_custom[bi] = v * 24.0 - 12.0;
                    rymplayer::fx::set(self.config.fx());
                    self.config_moved = true;
                }
                y += 32.0 * k;
            }
            y += 10.0 * k;
        }
        let rev_lbl = if ar { format!("الصدى (Reverb)  {:.0}%", self.config.reverb * 100.0) } else { format!("Reverb  {:.0}%", self.config.reverb * 100.0) };
        ui.text(fonts, &rev_lbl, x, y, 16.0, [1.0, 1.0, 1.0, 0.8], f32::MAX);
        let mut rv = self.config.reverb.clamp(0.0, 1.0);
        if ui.slider(REVERB_SLIDER, [x, y + 26.0 * k, 360.0 * k, 26.0 * k], &mut rv) {
            self.config.reverb = rv;
            rymplayer::fx::set(self.config.fx());
            self.config_moved = true;
        }
        y += 68.0 * k;

        // 3. Playback and downloads: the switches of RyM's Settings that the engine honours.
        ui.text(fonts, if ar { "التشغيل والتنزيل" } else { "Playback & downloads" }, x, y, 20.0, [1.0, 1.0, 1.0, 0.8], f32::MAX);
        y += 36.0 * k;
        let on_off = |on: bool| match (ar, on) {
            (true, true) => "شغال",
            (true, false) => "طافي",
            (false, true) => "On",
            (false, false) => "Off",
        };
        let rows = [
            (if ar { "صوت متساوي (Even loudness)" } else { "Even loudness" }, on_off(self.config.normalize).to_string(), self.config.normalize),
            (if ar { "تخطي الصمت" } else { "Skip silence" }, on_off(self.config.skip_silence).to_string(), self.config.skip_silence),
            (if ar { "تفضيل FLAC (lossless)" } else { "Prefer lossless (FLAC)" }, on_off(self.config.prefer_lossless).to_string(), self.config.prefer_lossless),
            (if ar { "تنزيل بأفضل جودة" } else { "Best download quality" }, on_off(self.config.download_best).to_string(), self.config.download_best),
            (if ar { "الأسهم تقفز" } else { "Arrow keys skip" }, format!("{} {}", self.config.seek_step, if ar { "ث" } else { "s" }), false),
            (if ar { "الصوت لحد" } else { "Volume up to" }, format!("{}%", (self.vol_max() * 100.0).round()), self.vol_max() > 1.0),
            (if ar { "اتصالات التنزيل" } else { "Download connections" }, self.config.download_connections.to_string(), false),
            (if ar { "الأغاني المحفوظة للتشغيل" } else { "Played songs kept on this PC" }, format!("{} ({})", if ar { "امسحها" } else { "Clear" }, rymplayer::stream::size_text(self.cache_bytes)), false),
            (if ar { "محرك JavaScript" } else { "JavaScript engine" }, js_engine(ar, self.config.js_node, rymplayer::ytjs::last_run()), self.config.js_node),
        ];
        for (i, (label, value, on)) in rows.iter().enumerate() {
            ui.text(fonts, label, x, y + 6.0 * k, 15.0, [1.0, 1.0, 1.0, 0.8], f32::MAX);
            let r = [x + 320.0 * k, y, (ui.measure(fonts, value, 14.0)[0] + 28.0 * k).max(90.0 * k), 32.0 * k];
            if *on {
                ui.rect(r, self.round(r[3]), self.picked(0.22));
            }
            if ui.button(fonts, r, value) {
                self.change_playback_setting(i);
            }
            y += 42.0 * k;
        }
        // The alarm: on or off, then its time by hours and by fives of minutes.
        ui.text(fonts, if ar { "المنبّه (والبرنامج مفتوح)" } else { "Alarm (while open)" }, x, y + 6.0 * k, 15.0, [1.0, 1.0, 1.0, 0.8], f32::MAX);
        let on = self.config.alarm_on;
        let mut lx = x + 320.0 * k;
        let r = [lx, y, 90.0 * k, 32.0 * k];
        if on {
            ui.rect(r, self.round(r[3]), self.picked(0.22));
        }
        if ui.button(fonts, r, on_off(on)) {
            self.config.alarm_on = !on;
            self.config.alarm_rang = alarm::rang_when_set(chrono::Local::now().naive_local(), &self.config.alarm_time);
            self.save_config();
        }
        lx += 98.0 * k;
        ui.text(fonts, &self.config.alarm_time.clone(), lx, y + 6.0 * k, 16.0, [1.0; 4], f32::MAX);
        lx += 58.0 * k;
        let steps = [(if ar { "−س" } else { "−h" }, -60), (if ar { "+س" } else { "+h" }, 60), (if ar { "−د" } else { "−m" }, -5), (if ar { "+د" } else { "+m" }, 5)];
        for (label, by) in steps {
            if ui.button(fonts, [lx, y, 40.0 * k, 32.0 * k], label) {
                self.config.alarm_time = alarm::shift_time(&self.config.alarm_time, by);
                self.config.alarm_rang = alarm::rang_when_set(chrono::Local::now().naive_local(), &self.config.alarm_time);
                self.save_config();
            }
            lx += 46.0 * k;
        }
        y += 66.0 * k;

        // Extra core RyM toggles: Smart Automix, Crossfade, SponsorBlock, Liquid Aurora.
        let mut ax = x;
        let cf_lbl = if self.config.crossfade == 0 {
            if ar { "Crossfade: طافي".to_string() } else { "Crossfade: Off".to_string() }
        } else {
            format!("Crossfade: {}s", self.config.crossfade)
        };
        let extra_toggles: [(&str, bool, u8); 4] = [
            (if self.config.automix { if ar { "Automix DJ: شغال" } else { "Automix DJ: On" } } else if ar { "Automix DJ: طافي" } else { "Automix DJ: Off" }, self.config.automix, 0),
            (&cf_lbl, self.config.crossfade > 0, 1),
            (if self.config.sponsorblock { if ar { "SponsorBlock: شغال" } else { "SponsorBlock: On" } } else if ar { "SponsorBlock: طافي" } else { "SponsorBlock: Off" }, self.config.sponsorblock, 2),
            (if self.config.aurora { if ar { "Liquid Aurora: شغال ✨" } else { "Liquid Aurora: On ✨" } } else if ar { "Liquid Aurora: طافي" } else { "Liquid Aurora: Off" }, self.config.aurora, 3),
        ];
        for (lbl, on, code) in extra_toggles {
            let w = ui.measure(fonts, lbl, 14.0)[0] + 22.0 * k;
            let r = [ax, y, w, 32.0 * k];
            if on {
                ui.rect(r, self.round(r[3]), self.picked(0.22));
            }
            if ui.button(fonts, r, lbl) {
                match code {
                    0 => self.config.automix = !self.config.automix,
                    1 => self.config.crossfade = next_choice(self.config.crossfade as f32, &[0.0, 3.0, 6.0, 9.0]) as u8,
                    2 => self.config.sponsorblock = !self.config.sponsorblock,
                    3 => self.config.aurora = !self.config.aurora,
                    _ => {}
                }
                self.save_config();
            }
            ax += w + 8.0 * k;
        }
        y += 46.0 * k;

        // 4. Visual style & glass settings.
        ui.text(fonts, if ar { "الستايل والزجاج" } else { "Style & Glass" }, x, y, 20.0, [1.0, 1.0, 1.0, 0.8], f32::MAX);
        y += 36.0 * k;
        let mut bx = x;
        for (i, name) in STYLES.iter().enumerate() {
            let w = ui.measure(fonts, name, 15.0)[0] + 28.0 * k;
            if self.style == i {
                ui.rect([bx, y, w, 34.0 * k], self.round(34.0 * k), self.picked(0.2));
            }
            if ui.button(fonts, [bx, y, w, 34.0 * k], name) {
                self.set_style(i);
            }
            bx += w + 10.0 * k;
        }
        y += 56.0 * k;
        let rows: [(&str, u64, f32, f32); 3] = [
            (if ar { "البلر" } else { "Blur" }, 10, self.blur, 40.0),
            (if ar { "الانكسار" } else { "Refraction" }, 11, self.bend, 120.0),
            (if ar { "تشتيت الألوان" } else { "Dispersion" }, 12, self.disp, 0.5),
        ];
        for (label, id, value, max) in rows {
            let shown = if max < 1.0 { format!("{label}  {value:.2}") } else { format!("{label}  {value:.0}") };
            ui.text(fonts, &shown, x, y, 16.0, [1.0, 1.0, 1.0, 0.8], f32::MAX);
            let mut v = value / max;
            if ui.slider(id, [x, y + 26.0 * k, 360.0 * k, 26.0 * k], &mut v) {
                match id {
                    10 => self.blur = v * max,
                    11 => self.bend = v * max,
                    _ => self.disp = v * max,
                }
                self.theme_moved = true;
                self.title();
            }
            y += 66.0 * k;
        }
        if self.rain_on {
            let drops = (self.rain_amount * RAIN_RATE).round();
            let shown = if ar { format!("كمية المطر  {drops} قطرة بالثانية") } else { format!("Rain  {drops} drops a second") };
            ui.text(fonts, &shown, x, y, 16.0, [1.0, 1.0, 1.0, 0.8], f32::MAX);
            if ui.slider(RAIN_SLIDER, [x, y + 26.0 * k, 360.0 * k, 26.0 * k], &mut self.rain_amount) {
                self.theme_moved = true;
            }
            y += 66.0 * k;
        }
        let reset_lbl = if ar { "رجّع الزجاج للافتراضي" } else { "Reset glass" };
        let rw = ui.measure(fonts, reset_lbl, 14.0)[0] + 24.0 * k;
        if ui.button(fonts, [x, y, rw, 32.0 * k], reset_lbl) {
            (self.blur, self.bend, self.disp) = (BLUR0, BEND0, DISP0);
            self.save_theme();
            self.title();
        }
        y += 44.0 * k;
        y = self.extras_section(ui, fonts, x, y, max_x, k);
        let foot_note = if ar { "إعدادات الصوت تنحفظ بـ RyM، والزجاج بملف engine-theme.toml" } else { "Audio saves to RyM config; glass saves to engine-theme.toml" };
        ui.text(fonts, foot_note, x, y, 14.0, [1.0, 1.0, 1.0, 0.5], f32::MAX);
        y += 26.0 * k;
        let version = if self.update_note.is_empty() { format!("RyM {}", rymplayer::VERSION) } else { format!("RyM {} · {}", rymplayer::VERSION, self.update_note) };
        ui.text(fonts, &version, x, y, 12.0, [1.0, 1.0, 1.0, 0.32], f32::MAX);
        self.settings_h = y + 40.0 * k + self.settings_scroll - LIST_TOP * k;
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
                ("desktop_glass", _) => {
                    self.desktop_glass = value == "true";
                    if let Some(tb) = &self.taskbar {
                        tb.set_backdrop(self.desktop_glass);
                    }
                }
                ("desktop_capture", _) if !self.capture_forced => self.desktop_capture = value == "true",
                ("song_color", _) => self.song_color = value != "false",
                ("light_mode", _) => self.light_mode = value == "true",
                ("rain", _) => self.rain_on = value == "true",
                ("rain_amount", _) => self.rain_amount = value.parse().map_or(self.rain_amount, |v: f32| v.clamp(0.0, 1.0)),
                ("grid_view", _) => self.grid_view = value == "true",
                ("fps_limit", Some(v)) => self.fps_limit = fps_from(v),
                _ => {}
            }
        }
        if let Some(g) = &self.gpu {
            g.window.request_redraw();
        }
    }

    /// Saves RyM's config with only the fields this window changed, laid over what is on disk
    /// now: RyM may have saved something else since this window last read it.
    /// Row `i` of the "Playback & downloads" list was pressed: a switch flips, a choice goes to the next value.
    fn change_playback_setting(&mut self, i: usize) {
        match i {
            0 => self.config.normalize = !self.config.normalize,
            1 => self.config.skip_silence = !self.config.skip_silence,
            2 => self.config.prefer_lossless = !self.config.prefer_lossless,
            3 => self.config.download_best = !self.config.download_best,
            8 => self.config.js_node ^= true,
            4 => self.config.seek_step = next_choice(self.config.seek_step as f32, &[5.0, 10.0, 15.0, 30.0]) as u32,
            6 => self.config.download_connections = next_choice(self.config.download_connections as f32, &[1.0, 2.0, 4.0, 8.0, 16.0]) as u8,
            7 => {
                let keep = self.tracks.get(self.song).map(|t| t.video_id.clone()).unwrap_or_default();
                self.ask(async move {
                    let done = tokio::task::spawn_blocking(move || (rymplayer::stream::clear_cache(&keep), rymplayer::stream::cache_size()));
                    let (freed, left) = done.await.unwrap_or_default();
                    Got::Cache(left, Some(freed))
                });
                return;
            }
            _ => {
                self.config.volume_max = next_choice(self.vol_max(), &[1.0, 1.5, 2.0, 3.0]);
                let vmax = self.vol_max();
                if let Some(a) = &self.audio {
                    a.set_volume(a.volume().min(vmax));
                }
            }
        }
        rymplayer::fx::set(self.config.fx());
        self.save_config();
    }

    fn save_config(&mut self) {
        use rymplayer::config::Config;
        let json = |c: &Config| serde_json::to_value(c).unwrap_or_default();
        let merged = merge_config(&json(&self.config_base), &json(&self.config), json(&Config::load()));
        let saved = serde_json::from_value::<Config>(merged).unwrap_or_else(|_| self.config.clone());
        saved.save();
        self.config_base = saved.clone();
        self.config = saved;
        apply_settings(&self.config);
    }

    fn set_style(&mut self, i: usize) {
        let was_expressive = self.style == EXPRESSIVE;
        self.style = i;
        if let Some(tb) = &self.taskbar {
            tb.set_backdrop(self.desktop_glass);
        }
        if was_expressive && self.style != EXPRESSIVE {
            self.line = None;
        }
        self.save_theme();
        self.title();
    }

    fn save_theme(&mut self) {
        let text = format!(
            "# RyM Engine theme: edit and save, the window follows.\n# style: {}\nstyle = \"{}\"\nblur = {}\nbend = {}\ndispersion = {}\ndesktop_glass = {}\ndesktop_capture = {}\nsong_color = {}\nlight_mode = {}\nrain = {}\nrain_amount = {}\ngrid_view = {}\nfps_limit = {}\n# where the panel was left, in pixels\npanel_x = {}\npanel_y = {}\n# the window's size when it was last closed\nwindow_width = {}\nwindow_height = {}\n",
            STYLES.join(", "),
            STYLES[self.style],
            self.blur,
            self.bend,
            self.disp,
            self.desktop_glass,
            self.desktop_capture && !self.capture_forced,
            self.song_color,
            self.light_mode,
            self.rain_on,
            self.rain_amount,
            self.grid_view,
            self.fps_limit,
            self.rect[0],
            self.rect[1],
            self.window_size[0],
            self.window_size[1]
        );
        if let Err(e) = rymplayer::write_atomic(&theme_path(), &text) {
            eprintln!("theme not saved: {e}");
        }
        self.saved = text;
    }

    /// The song row or grid card under the pointer (matching `songs_page`), not under the panel.
    fn row_at(&self, k: f32) -> Option<usize> {
        if self.now_expanded || self.page != Page::Songs || !self.playlists.is_empty() {
            return None;
        }
        let [x, y, w, h] = self.rect;
        let on_panel = self.style != EXPRESSIVE && !self.pill_mode() && self.mouse[0] >= x && self.mouse[1] >= y && self.mouse[0] <= x + w && self.mouse[1] <= y + h;
        let [mx, my] = [self.mouse[0] - self.content_off[0], self.mouse[1] - self.content_off[1]];
        let in_clip = my >= (LIST_TOP - 6.0) * k && self.mouse[1] <= self.page_rect[1] + self.page_rect[3];
        if on_panel || !in_clip {
            return None;
        }
        let count = self.list_len();
        if self.grid_view {
            let (cols, card_w, cell_h, gap, x0) = grid_metrics(self.page_rect[2], k);
            let rel_x = mx - x0;
            let rel_y = my - LIST_TOP * k + self.scroll;
            if rel_x < 0.0 || rel_y < 0.0 {
                return None;
            }
            let step_x = card_w + gap;
            let step_y = cell_h + gap;
            let col = (rel_x / step_x).floor() as usize;
            let row = (rel_y / step_y).floor() as usize;
            if col >= cols || (rel_x - col as f32 * step_x) > card_w || (rel_y - row as f32 * step_y) > cell_h {
                return None;
            }
            let idx = row * cols + col;
            return (idx < count).then_some(idx);
        }
        let row = ((my - LIST_TOP * k + self.scroll) / (52.0 * k)).floor();
        (mx >= 48.0 * k && mx <= (48.0 + 544.0) * k && row >= 0.0 && (row as usize) < count).then_some(row as usize)
    }

    /// The queue, the song and where it was, as RyM keeps them (its Session): picked up next time.
    fn session_now(&self) -> Option<rymplayer::session::Session> {
        if self.tracks.is_empty() || !self.played_any {
            return None;
        }
        let queue = rymplayer::queue::Queue { songs: self.tracks.clone(), current: Some(self.song), added: 0 };
        let volume = self.audio.as_ref().map_or(0.8, |a| a.volume());
        Some(rymplayer::session::Session::new(&queue, self.at, volume))
    }

    /// Saved off the window's thread; the close saves its own, in place.
    fn save_session(&mut self) {
        self.session_at = Instant::now();
        if let Some(s) = self.session_now() {
            let ticket = next_session_ticket();
            self.rt.spawn_blocking(move || write_if_newest(ticket, || rymplayer::session::save(&s)));
        }
    }

    /// The lyrics source button: the first press asks every source, then each press shows the next.
    fn cycle_lyric_source(&mut self) {
        let Some(t) = self.tracks.get(self.song).cloned() else { return };
        if self.lyric_alts.is_empty() {
            if !std::mem::replace(&mut self.lyric_asked, true) {
                let (i, tx) = (self.ticket, self.tx.clone());
                self.rt.spawn(async move {
                    let all = rymplayer::lyrics::sources(None, t, None).await;
                    let _ = tx.send(Got::Sources(i, all));
                });
            }
            return;
        }
        self.lyric_alt = (self.lyric_alt + 1) % self.lyric_alts.len();
        self.apply_lyric_alt();
    }

    /// Shows the lyrics of `lyric_alts[lyric_alt]`, and remembers the choice for this song.
    fn apply_lyric_alt(&mut self) {
        let Some(l) = self.lyric_alts.get(self.lyric_alt).cloned() else { return };
        self.lyrics = l.synced.clone();
        self.romaji.clear();
        if let Some(t) = self.tracks.get(self.song) {
            rymplayer::lyrics::choose(&t.video_id, &l);
        }
        let msg = format!("{}: {}", self.tr("مصدر الكلمات", "Lyrics source"), l.source);
        self.toast(msg);
    }

    /// Play or pause.
    fn toggle(&mut self) {
        self.tick_listened();
        self.playing = !self.playing;
        self.listen_at = Instant::now();
        self.play_pop = Spring { x: 1.0, v: 5.0 };
        self.title();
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
        if let Some(h) = hwnd {
            let wake = self.wake.clone();
            // SAFETY: `h` is this thread's own window, which lives as long as the app.
            self.taskbar = unsafe {
                win::Taskbar::new(h, move |btn| {
                    if let Some(w) = &wake {
                        let _ = w.send_event(UserEvent::Taskbar(btn));
                    }
                })
            };
            if let Some(tb) = &self.taskbar {
                tb.set_backdrop(self.desktop_glass);
            }
        }
        let Ok(mut controls) = souvlaki::MediaControls::new(config) else { return };
        let (tx, wake) = (self.tx.clone(), self.wake.clone());
        let attached = controls.attach(move |e| {
            let _ = tx.send(Got::Media(e));
            if let Some(w) = &wake {
                let _ = w.send_event(UserEvent::Wake);
            }
        });
        if attached.is_ok() {
            self.media = Some(controls);
        }
    }

    /// Tells Windows' media overlay, Discord Rich Presence, Last.fm, and Taskbar about playback.
    fn tell_media(&mut self) {
        let len = self.length();
        if let Some(tb) = &mut self.taskbar {
            tb.update(self.playing, (self.at / len).clamp(0.0, 1.0));
        }
        // Last.fm scrobble once the track has played long enough.
        if self.playing
            && !self.scrobble_state.1
            && !self.config.lastfm_session.is_empty()
            && rymplayer::lastfm::counts(self.at, len)
            && let Some(t) = self.tracks.get(self.song).cloned()
        {
            self.scrobble_state.1 = true;
            let (key, secret, session) = (self.config.lastfm_key.clone(), self.config.lastfm_secret.clone(), self.config.lastfm_session.clone());
            let s = rymplayer::lastfm::Scrobble { artist: t.artist, title: t.title, album: t.album, duration: len as u32, started: self.scrobble_state.0 };
            self.rt.spawn(async move {
                let _ = rymplayer::lastfm::scrobble(s, key, secret, session).await;
            });
        }
        let now = (self.ticket, self.playing);
        if self.media_told == Some(now) {
            return;
        }
        self.media_told = Some(now);
        self.hub_share();
        let t = self.tracks.get(self.song).cloned();
        let cover = t.as_ref().and_then(|t| t.thumb.as_deref()).map(|u| rymplayer::api::thumb_sized(u, 544));
        // Discord Rich Presence.
        if self.config.discord {
            let show = match &t {
                Some(tr) => rymplayer::discord::Show::Song {
                    video_id: tr.video_id.clone(),
                    title: tr.title.clone(),
                    artist: tr.artist.clone(),
                    cover: cover.clone(),
                    at: self.at,
                    length: len,
                    paused: !self.playing,
                },
                None => rymplayer::discord::Show::Nothing,
            };
            rymplayer::discord::show(&self.config.discord_app_id, show);
        }
        // Last.fm Now Playing.
        if self.playing
            && !self.config.lastfm_session.is_empty()
            && let Some(tr) = t.clone()
        {
            let (key, secret, session) = (self.config.lastfm_key.clone(), self.config.lastfm_secret.clone(), self.config.lastfm_session.clone());
            let s = rymplayer::lastfm::Scrobble { artist: tr.artist, title: tr.title, album: tr.album, duration: len as u32, started: self.scrobble_state.0 };
            self.rt.spawn(async move {
                let _ = rymplayer::lastfm::now_playing(s, key, secret, session).await;
            });
        }
        let length = std::time::Duration::try_from_secs_f32(len).ok();
        let Some(m) = &mut self.media else { return };
        let _ = m.set_metadata(souvlaki::MediaMetadata {
            title: t.as_ref().map(|t| t.title.as_str()),
            artist: t.as_ref().map(|t| t.artist.as_str()),
            album: None,
            cover_url: cover.as_deref(),
            duration: length,
        });
        let progress = std::time::Duration::try_from_secs_f32(self.at).ok().map(souvlaki::MediaPosition);
        let _ = m.set_playback(if self.playing { souvlaki::MediaPlayback::Playing { progress } } else { souvlaki::MediaPlayback::Paused { progress } });
    }

    /// What is kept for next time: the window's size, the theme, the stats and the session.
    fn save_on_exit(&mut self) {
        // The focus timer's rain isn't the user's choice: not saved.
        self.end_focus_look();
        self.keep_desk_place();
        // Not maximized, full screen or minimized: those aren't the user's size, and a minimized window reads 0 x 0.
        // Closed from the mini player, it is the size from before it that counts.
        if self.mini_mode {
            self.window_size = self.saved_full_size;
        } else if let Some(g) = &self.gpu
            && !g.window.is_maximized()
            && g.window.fullscreen().is_none()
            && g.window.is_minimized() != Some(true)
        {
            let size = g.window.inner_size().to_logical::<f32>(g.window.scale_factor());
            self.window_size = [size.width, size.height];
        }
        self.save_theme();
        rymplayer::stats::flush();
        if let Some(s) = self.session_now() {
            write_if_newest(next_session_ticket(), || rymplayer::session::save(&s));
        }
    }

    fn title(&self) {
        let Some(g) = &self.gpu else { return };
        if std::env::var_os("RYM_ENGINE_TRACE").is_some_and(|v| v == "1") {
            let volume = self.audio.as_ref().map_or(0.0, |a| a.volume() * 100.0);
            let queued = if self.queue.is_empty() { String::new() } else { format!(" · {} queued", self.queue.len()) };
            g.window.set_title(&format!("RyM Engine · {} (Tab) · blur {:.0}px · bend {:.0}px · volume {volume:.0}%{queued}", STYLES[self.style], self.blur, self.bend));
            return;
        }
        g.window.set_title(&self.title_text());
    }

    /// The window's name: the song while one plays.
    fn title_text(&self) -> String {
        match self.tracks.get(self.song) {
            Some(t) if self.playing => format!("{} — {} · RyM", t.title, t.artist),
            _ => "RyM".to_string(),
        }
    }

    /// The player bar and its buttons (centre and resting size), from the window's size.
    fn bar(&self, g: &Gpu) -> ([f32; 4], [[f32; 2]; BUTTONS], f32) {
        let (sw, sh) = (g.config.width as f32, g.config.height as f32);
        let k = look::scale(&g.window, &self.config);
        let bar = [40.0 * k, sh - 112.0 * k, sw - 80.0 * k, 72.0 * k];
        let (cx, cy) = (sw / 2.0, bar[1] + bar[3] / 2.0);
        let gap = 92.0 * k;
        (bar, [[cx - gap, cy], [cx, cy], [cx + gap, cy]], 52.0 * k)
    }

    /// Width of the active progress bar, in physical pixels.
    fn progress_width(&self, g: &Gpu) -> f32 {
        if self.style == EXPRESSIVE {
            let (sw, k) = (g.config.width as f32, look::scale(&g.window, &self.config));
            let gap = 12.0 * k;
            let tw = (sw - 2.0 * gap) * 0.3;
            (560.0 * k).min(sw - 2.0 * tw - 4.0 * gap).max(1.0)
        } else if self.pill_mode() {
            self.pill_progress_w.max(1.0)
        } else {
            self.bar(g).0[2].max(1.0)
        }
    }

    /// Builds the AccessKit accessibility tree for screen readers (called only when active).
    fn a11y_tree(&self) -> accesskit::TreeUpdate {
        if let Some(t) = self.tracks.get(self.song)
            && self.at > 5.0
        {
            rymplayer::talk_place::note(&t.video_id, self.at, self.length());
        }
        let names = self.names();
        let now_song = names.get(self.song % names.len().max(1)).map_or("", String::as_str);
        let lyric = self.line.and_then(|i| self.lyrics.get(i)).map_or("", |(_, l)| l.as_str());
        let now_label = if lyric.is_empty() { now_song.to_string() } else { format!("{now_song} — {lyric}") };
        let search_focused = self.ui.as_ref().is_some_and(|u| u.focus == Some(SEARCH));
        let queue: Vec<String> = if names.is_empty() { Vec::new() } else { self.queue.iter().map(|&i| names[i % names.len()].clone()).collect() };
        let cards: Vec<String> = self.home_cards.iter().map(|c| c.2.clone()).collect();
        build_a11y_tree(self.page, self.shelf, self.playing, &self.query, &now_label, &names, search_focused, self.kb_row, &queue, &self.a11y_sliders(), &cards, self.style, self.config.arabic)
    }

    /// The Settings sliders a screen reader can set: label, value, smallest, biggest.
    fn a11y_sliders(&self) -> Vec<(String, f64, f64, f64)> {
        let l = |ar: &str, en: &str| if self.config.arabic { ar } else { en }.to_string();
        vec![
            (l("البلر", "Blur"), self.blur as f64, 0.0, 40.0),
            (l("الانكسار", "Refraction"), self.bend as f64, 0.0, 120.0),
            (l("تشتيت الألوان", "Dispersion"), self.disp as f64, 0.0, 0.5),
            (l("السرعة", "Speed"), self.speed_now() as f64, 0.5, 2.0),
            (l("الصدى", "Reverb"), self.config.reverb as f64, 0.0, 1.0),
            (l("كمية المطر", "Rain amount"), self.rain_amount as f64, 0.0, 1.0),
            (l("حد الفريمات (0 تلقائي)", "Frame limit (0 is auto)"), self.fps_limit as f64, 0.0, 500.0),
        ]
    }

    fn set_slider(&mut self, i: usize, v: f64) {
        let v = v as f32;
        match i {
            0 => self.blur = v.clamp(0.0, 40.0),
            1 => self.bend = v.clamp(0.0, 120.0),
            2 => self.disp = v.clamp(0.0, 0.5),
            3 => {
                self.set_speed_now(v.clamp(0.5, 2.0));
                self.save_config();
            }
            4 => {
                self.config.reverb = v.clamp(0.0, 1.0);
                rymplayer::fx::set(self.config.fx());
                self.save_config();
            }
            5 => self.rain_amount = v.clamp(0.0, 1.0),
            6 => self.fps_limit = fps_step(self.fps_limit, v),
            _ => return,
        }
        if matches!(i, 0..=2 | 5 | 6) {
            self.save_theme();
        }
        self.title();
    }

    /// Handles an accessibility action requested by a screen reader.
    fn handle_a11y_action(&mut self, req: accesskit::ActionRequest) {
        use accesskit::Action;
        let id = req.target_node;
        match req.action {
            Action::Click => {
                if id == a11y::MINIMIZE || id == a11y::MAXIMIZE {
                    if let Some(g) = &self.gpu {
                        if id == a11y::MINIMIZE {
                            g.window.set_minimized(true);
                        } else {
                            g.window.set_maximized(!g.window.is_maximized());
                        }
                    }
                } else if id == a11y::CLOSE {
                    self.close_requested();
                } else if id == a11y::PREV {
                    self.skip(-1);
                } else if id == a11y::PLAY {
                    self.toggle();
                } else if id == a11y::NEXT {
                    self.next();
                } else if id == a11y::SEARCH {
                    if let Some(ui) = &mut self.ui {
                        ui.focus = Some(SEARCH);
                        ui.caret = self.query.len();
                        ui.anchor = self.query.len();
                    }
                } else if id.0 >= a11y::PAGE_BASE && id.0 < a11y::PAGE_BASE + Page::a11y_pages(self.style).len() as u64 {
                    let target = Page::a11y_pages(self.style)[(id.0 - a11y::PAGE_BASE) as usize];
                    if self.page != target {
                        self.set_page(target);
                    }
                } else if id.0 >= a11y::SHELF_BASE && id.0 < a11y::SHELF_BASE + Shelf::ALL.len() as u64 {
                    let s = Shelf::ALL[(id.0 - a11y::SHELF_BASE) as usize];
                    self.page = Page::Songs;
                    self.open_shelf(s);
                } else if id.0 >= a11y::HOME_BASE {
                    if self.page == Page::Home
                        && let Some(&(ri, ci, _)) = self.home_cards.get((id.0 - a11y::HOME_BASE) as usize)
                    {
                        self.home_click(ri, ci);
                    }
                } else if id.0 >= a11y::QUEUE_BASE {
                    let row = (id.0 - a11y::QUEUE_BASE) as usize;
                    if row < self.queue.len() {
                        self.queue.remove(row);
                        self.title();
                    }
                } else if id.0 >= a11y::STYLE_BASE && id.0 < a11y::STYLE_BASE + STYLES.len() as u64 {
                    self.set_style((id.0 - a11y::STYLE_BASE) as usize);
                } else if id.0 >= a11y::SONG_BASE && id.0 < a11y::SLIDER_BASE {
                    let row = (id.0 - a11y::SONG_BASE) as usize;
                    if row < self.list_len() {
                        self.playing = true;
                        self.skip(row as isize - self.song as isize);
                    }
                }
            }
            Action::Focus => {
                if id == a11y::SEARCH {
                    if let Some(ui) = &mut self.ui {
                        ui.focus = Some(SEARCH);
                        ui.caret = self.query.len();
                        ui.anchor = self.query.len();
                    }
                } else if id.0 >= a11y::SONG_BASE && id.0 < a11y::SLIDER_BASE {
                    let row = (id.0 - a11y::SONG_BASE) as usize;
                    if row < self.list_len() {
                        self.kb_row = Some(row);
                    }
                }
            }
            Action::Increment | Action::Decrement if id.0 >= a11y::SLIDER_BASE && id.0 < a11y::STYLE_BASE => {
                let i = (id.0 - a11y::SLIDER_BASE) as usize;
                if let Some((_, value, min, max)) = self.a11y_sliders().get(i).cloned() {
                    let step = (max - min) / 20.0;
                    self.set_slider(i, if req.action == Action::Increment { value + step } else { value - step });
                }
            }
            Action::SetValue if id.0 >= a11y::SLIDER_BASE && id.0 < a11y::STYLE_BASE => {
                if let Some(accesskit::ActionData::NumericValue(v)) = req.data {
                    self.set_slider((id.0 - a11y::SLIDER_BASE) as usize, v);
                }
            }
            Action::SetValue => {
                if id == a11y::SEARCH
                    && let Some(accesskit::ActionData::Value(val)) = req.data
                {
                    self.query = val.into();
                    if let Some(ui) = &mut self.ui {
                        ui.caret = self.query.len();
                        ui.anchor = self.query.len();
                    }
                }
            }
            _ => {}
        }
        if let Some(g) = &self.gpu {
            g.window.request_redraw();
        }
    }

    fn button_at(&self, g: &Gpu) -> Option<usize> {
        if self.style == EXPRESSIVE || self.pill_mode() {
            return None;
        }
        let (_, centres, size) = self.bar(g);
        centres.iter().position(|c| (self.mouse[0] - c[0]).hypot(self.mouse[1] - c[1]) <= size / 2.0)
    }
}

/// Only a YouTube song has a video: a file on this device (its id is `file:` and its path) or a
/// SoundCloud song has none, and its id must never be put in a link.
fn has_video(t: &Track) -> bool {
    rymplayer::is_youtube(&t.video_id)
}

/// `disk` with every top-level field that `mine` changed from `base`.
/// The value after `now` in `list` (which goes up), or the first when `now` is the last or past it.
/// Hands the library the settings it keeps for itself, as RyM's own window does.
fn apply_settings(c: &rymplayer::config::Config) {
    CALM.set(c.less_motion);
    rymplayer::i18n::set_arabic(c.arabic);
    rymplayer::fx::set(c.fx());
    rymplayer::stream::use_source(c.source);
    rymplayer::ytmusicapi::use_engine(rymplayer::ytmusicapi::Engine::from_index(c.music_engine));
    rymplayer::ram_points::set_discovery(c.discovery);
    rymplayer::ytmusicapi::use_language(c.arabic);
    rymplayer::stream::prefer_lossless(c.prefer_lossless);
    rymplayer::stream::download_best(c.download_best);
    rymplayer::stream::download_parallel(c.download_connections, c.download_piece_mb);
}

/// The "JavaScript engine" row: the one chosen, then which one solved last and how long it took.
fn js_engine(ar: bool, node: bool, last: Option<(&str, std::time::Duration)>) -> String {
    let name = |n: &str| match n {
        "Node.js" => "Node.js",
        _ if ar => "المدمج",
        _ => "Built-in",
    };
    let chosen = name(if node { "Node.js" } else { "" });
    match last {
        Some((n, took)) if ar => format!("{chosen}  ·  آخر مرة {} {:.2} ث", name(n), took.as_secs_f32()),
        Some((n, took)) => format!("{chosen}  ·  last: {} {:.2} s", name(n), took.as_secs_f32()),
        None => chosen.into(),
    }
}

fn next_choice(now: f32, list: &[f32]) -> f32 {
    list.iter().copied().find(|v| *v > now + 0.001).unwrap_or(list[0])
}

fn merge_config(base: &serde_json::Value, mine: &serde_json::Value, mut disk: serde_json::Value) -> serde_json::Value {
    if let (Some(base), Some(mine), Some(out)) = (base.as_object(), mine.as_object(), disk.as_object_mut()) {
        for (key, value) in mine {
            if base.get(key) != Some(value) {
                out.insert(key.clone(), value.clone());
            }
        }
    }
    disk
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

/// Builds an AccessKit tree update from the current UI state (pure & testable).
#[allow(clippy::too_many_arguments)]
fn build_a11y_tree(
    page: Page,
    shelf: Shelf,
    playing: bool,
    query: &str,
    now_label: &str,
    songs: &[String],
    search_focused: bool,
    kb_row: Option<usize>,
    queue: &[String],
    sliders: &[(String, f64, f64, f64)],
    home_cards: &[String],
    style: usize,
    ar: bool,
) -> accesskit::TreeUpdate {
    use accesskit::{Action, Node, NodeId, Role, TreeId, TreeInfo, TreeUpdate};
    let mut nodes = Vec::new();
    let mut root_children = Vec::new();

    // The title bar's buttons.
    for (id, label) in [
        (a11y::MINIMIZE, if ar { "تصغير" } else { "Minimize" }),
        (a11y::MAXIMIZE, if ar { "تكبير أو استرجاع" } else { "Maximize or restore" }),
        (a11y::CLOSE, if ar { "إغلاق" } else { "Close" }),
    ] {
        let mut n = Node::new(Role::Button);
        n.set_label(label);
        n.add_action(Action::Click);
        nodes.push((id, n));
        root_children.push(id);
    }

    // Page tabs.
    for (i, p) in Page::a11y_pages(style).iter().enumerate() {
        let id = NodeId(a11y::PAGE_BASE + i as u64);
        let mut n = Node::new(Role::Tab);
        // The name drawn on the tab, so "click Lyrics" finds it.
        n.set_label(if style == 0 { pill::tab(*p, ar).1 } else { p.label(ar) });
        n.set_selected(page == *p);
        n.add_action(Action::Click);
        nodes.push((id, n));
        root_children.push(id);
    }

    // Library shelves.
    for (i, s) in Shelf::ALL.iter().enumerate() {
        let id = NodeId(a11y::SHELF_BASE + i as u64);
        let mut n = Node::new(Role::Button);
        n.set_label(s.label(ar));
        n.set_selected(page == Page::Songs && shelf == *s);
        n.add_action(Action::Click);
        nodes.push((id, n));
        root_children.push(id);
    }

    // Search box.
    let mut search = Node::new(Role::TextInput);
    search.set_label(if ar { "ابحث بيوتيوب ميوزك" } else { "Search YouTube Music" });
    search.set_value(query);
    search.add_action(Action::Focus);
    search.add_action(Action::Click);
    search.add_action(Action::SetValue);
    nodes.push((a11y::SEARCH, search));
    root_children.push(a11y::SEARCH);

    // Playback controls + now playing status.
    let mut now = Node::new(Role::Label);
    now.set_label(now_label);
    nodes.push((a11y::NOW, now));
    root_children.push(a11y::NOW);

    for (id, label) in [
        (a11y::PREV, if ar { "السابق" } else { "Previous" }),
        (a11y::PLAY, match (playing, ar) { (true, true) => "إيقاف مؤقت", (false, true) => "تشغيل", (true, false) => "Pause", (false, false) => "Play" }),
        (a11y::NEXT, if ar { "التالي" } else { "Next" }),
    ] {
        let mut btn = Node::new(Role::Button);
        btn.set_label(label);
        btn.add_action(Action::Click);
        nodes.push((id, btn));
        root_children.push(id);
    }

    // Song rows (capped at 100 to keep updates fast).
    if page == Page::Songs {
        for (i, name) in songs.iter().take(100).enumerate() {
            let id = NodeId(a11y::SONG_BASE + i as u64);
            let mut item = Node::new(Role::ListItem);
            item.set_label(name.as_str());
            item.add_action(Action::Click);
            item.add_action(Action::Focus);
            nodes.push((id, item));
            root_children.push(id);
        }
    }

    // The Home page: its cards, in the order they're drawn (a click plays or opens one).
    if page == Page::Home {
        for (i, name) in home_cards.iter().enumerate() {
            let id = NodeId(a11y::HOME_BASE + i as u64);
            let mut card = Node::new(Role::Button);
            card.set_label(name.as_str());
            card.add_action(Action::Click);
            nodes.push((id, card));
            root_children.push(id);
        }
    }

    // The Queue page: its rows (a click takes one out).
    if page == Page::Queue {
        for (j, name) in queue.iter().take(100).enumerate() {
            let id = NodeId(a11y::QUEUE_BASE + j as u64);
            let mut item = Node::new(Role::ListItem);
            item.set_label(name.as_str());
            item.set_description(if ar { "اضغط حتى تشيلها من الانتظار" } else { "Click to remove from queue" });
            item.add_action(Action::Click);
            nodes.push((id, item));
            root_children.push(id);
        }
    }

    // The Settings page: the styles and the sliders.
    if page == Page::Settings {
        for (i, name) in STYLES.iter().enumerate() {
            let id = NodeId(a11y::STYLE_BASE + i as u64);
            let mut btn = Node::new(Role::Button);
            btn.set_label(*name);
            btn.set_selected(style == i);
            btn.add_action(Action::Click);
            nodes.push((id, btn));
            root_children.push(id);
        }
        for (i, (label, value, min, max)) in sliders.iter().enumerate() {
            let id = NodeId(a11y::SLIDER_BASE + i as u64);
            let mut s = Node::new(Role::Slider);
            s.set_label(label.as_str());
            s.set_numeric_value(*value);
            s.set_min_numeric_value(*min);
            s.set_max_numeric_value(*max);
            s.set_numeric_value_step((max - min) / 20.0);
            s.add_action(Action::SetValue);
            s.add_action(Action::Increment);
            s.add_action(Action::Decrement);
            nodes.push((id, s));
            root_children.push(id);
        }
    }

    let mut root = Node::new(Role::Window);
    root.set_label("RyM Engine");
    root.set_children(root_children);
    nodes.push((a11y::ROOT, root));

    let focus = if search_focused {
        a11y::SEARCH
    } else if page == Page::Songs
        && let Some(row) = kb_row
        && row < songs.len().min(100)
    {
        NodeId(a11y::SONG_BASE + row as u64)
    } else {
        a11y::ROOT
    };

    TreeUpdate {
        nodes,
        tree: Some(TreeInfo::new(a11y::ROOT)),
        tree_id: TreeId::ROOT,
        focus,
    }
}

/// Watches `engine-theme.toml` and RyM's `config.json` once a second and sends updates
/// when either changes on disk (one metadata stat per second = 0% CPU while idle).
fn watch_theme(tx: mpsc::Sender<Got>, wake: winit::event_loop::EventLoopProxy<UserEvent>) {
    std::thread::spawn(move || {
        let mut seen = None;
        let cfg_path = rymplayer::data_dir().join("config.json");
        let mut seen_cfg = std::fs::metadata(&cfg_path).and_then(|m| m.modified()).ok();
        loop {
            let at = std::fs::metadata(theme_path()).and_then(|m| m.modified()).ok();
            if at.is_some() && at != seen {
                seen = at;
                if let Ok(text) = std::fs::read_to_string(theme_path())
                    && (tx.send(Got::Theme(text)).is_err() || wake.send_event(UserEvent::Wake).is_err()) {
                        return;
                    }
            }
            let cat = std::fs::metadata(&cfg_path).and_then(|m| m.modified()).ok();
            if cat.is_some() && cat != seen_cfg {
                seen_cfg = cat;
                if tx.send(Got::ConfigChanged).is_err() || wake.send_event(UserEvent::Wake).is_err() {
                    return;
                }
            }
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
    });
}

impl ApplicationHandler<UserEvent> for App {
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
        let window = Arc::new(el.create_window(attrs).unwrap());
        if let Some(proxy) = self.wake.clone() {
            self.accesskit = Some(accesskit_winit::Adapter::with_event_loop_proxy(el, &window, proxy));
        }
        window.set_visible(true);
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
        if let Some(t) = self.tracks.get(self.song)
            && self.at > 5.0
        {
            rymplayer::talk_place::note(&t.video_id, self.at, self.length());
        }
        let names = self.names();
        let (now, nw, nh) = now_playing(&mut fonts, &names, self.song, scale);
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
        let mut g = Gpu {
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
                self.menu = self.row_at(k).map(|row| (self.mouse, row));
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
            self.advance(0.0);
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
        self.draw_at = [self.due, tick, toast_end, self.sleep_until, self.capture_retry_at.filter(|t| *t > Instant::now()), #[cfg(windows)] self.capture_starting.as_ref().map(|(s, _)| s.deadline()).filter(|t| *t > Instant::now())].into_iter().flatten().min();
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

impl App {
    /// Adds the time heard since the last call to RyM's stats; nothing while paused or loading.
    fn tick_listened(&mut self) {
        let elapsed = self.listen_at.elapsed().as_secs_f32();
        self.listen_at = Instant::now();
        if self.playing
            && !self.loading
            && self.audio.as_ref().is_some_and(|a| a.is_loaded())
            && let Some(t) = self.tracks.get(self.song)
        {
            rymplayer::stats::listened(t, home::listened_ms(elapsed, true));
        }
        self.order_up_next();
    }

    /// While a song plays, the next time the window looks different: the progress line moves
    /// a pixel, or the next lyrics line starts. Between a 20th of a second and one second, so
    /// a laptop isn't woken ten times a second for nothing.
    fn next_change(&self) -> std::time::Duration {
        let hidden = self.unseen();
        if let Some(every) = look::frame_every(self.motion.moved, self.playing, hidden) {
            return every;
        }
        // A blend's volumes move in steps: they need to be small.
        if self.audio.as_ref().is_some_and(|a| a.crossfading()) {
            return std::time::Duration::from_millis(50);
        }
        let width = self.gpu.as_ref().map_or(1000.0, |g| self.progress_width(g)).max(1.0);
        let pixel = self.length() / width;
        let line = self.lyrics.iter().find(|(t, _)| *t > self.at).map_or(f32::MAX, |(t, _)| t - self.at);
        std::time::Duration::try_from_secs_f32(pixel.min(line).clamp(0.05, 1.0)).unwrap_or(std::time::Duration::from_secs(1))
    }

    /// Starts, keeps and stops the look at the screen behind the window (see capture.rs): on only
    /// while it is wanted (the switch, desktop glass, the liquid glass style, a visible window).
    #[cfg(windows)]
    fn sync_capture(&mut self) {
        use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let ar = self.config.arabic;
        let Some(g) = &mut self.gpu else { return };
        let hwnd = match g.window.window_handle().map(|h| h.as_raw()) {
            Ok(RawWindowHandle::Win32(h)) => Some(h.hwnd.get()),
            _ => None,
        };
        if !self.desktop_capture {
            self.capture_failed = false;
            self.capture_retry_at = None;
        }
        let unseen = self.tray.hidden || g.window.is_minimized() == Some(true);
        let want = self.desktop_capture && self.desktop_glass && self.style == 0 && !unseen && !self.capture_failed;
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

    #[cfg(not(windows))]
    fn sync_capture(&mut self) {}

    /// Answers from the background, the playing song and what follows it: everything that must
    /// go on whether or not the window is drawn. `real` is the time since the last frame.
    fn advance(&mut self, real: f32) {
        while let Ok(got) = self.rx.try_recv() {
            let Some(got) = accounts::current(got, self.account) else { continue };
            match got {
                Got::Song(t, song) if t == self.ticket => {
                    let i = self.song;
                    self.loading = false;
                    self.trim_cache();
                    // The next two songs' links, now that this one has its own (shuffle picks later).
                    if !self.shuffle || !self.queue.is_empty() {
                        let next = home::up_next_indices(&self.queue, self.tracks.len(), self.song);
                        self.look_ahead(next.iter().skip(1).take(2).map(|&n| self.tracks[n].video_id.clone()).collect());
                    }
                    self.fetch_for_gapless();
                    // Its own listed length: the player may still hold the song before.
                    let known = extras::listed_secs(&self.tracks[i].duration);
                    let secs = if self.config.automix { rymplayer::automix::mix_secs(self.config.crossfade) } else { self.config.crossfade as f32 };
                    match (song, &mut self.audio) {
                        (Ok(p), Some(a)) => {
                            let res = if self.follow_ticket == t && a.is_loaded() {
                                if self.config.automix && secs > 0.0 {
                                    a.automix_to(&p, known, secs)
                                } else if secs > 0.0 {
                                    a.crossfade_to(&p, known, secs)
                                } else if self.config.gapless {
                                    a.gapless_to(&p, known)
                                } else {
                                    a.play(&p, known)
                                }
                            } else {
                                a.play(&p, known)
                            };
                            if let Err(e) = res {
                                eprintln!("{}: {e}", self.tracks[i].title);
                                // Else the song before would go on under this one's name.
                                a.stop();
                            }
                            // Set on every song: the one after a long talk goes back to the songs' speed.
                            let length = a.duration().or_else(|| extras::listed_secs(&self.tracks[i].duration));
                            a.set_speed(extras::speed_for(self.config.speed, self.config.talk_speed, length));
                            if self.resume_at > 1.0 {
                                a.seek(self.resume_at);
                                self.at = self.resume_at;
                                self.resume_at = 0.0;
                            }
                            if !self.playing {
                                a.pause();
                            }
                        }
                        (Err(e), audio) => {
                            eprintln!("{}: {e}", self.tracks[i].title);
                            self.playing = false;
                            if let Some(a) = audio {
                                a.stop();
                            }
                        }
                        _ => {}
                    }
                }
                Got::Cover(t, img, square) if t == self.ticket => {
                    self.tint = average(&img);
                    if let Some(g) = &self.gpu {
                        for (view, img) in [(&g.glass.views[0], &img), (&g.glass.views[2], &square)] {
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
                Got::Lyrics(t, l, rom) if t == self.ticket => {
                    self.lyrics = l;
                    self.romaji = rom;
                }
                Got::Segments(t, segs) if t == self.ticket => {
                    self.skip_segments = segs;
                }
                Got::Said(msg) => self.toast(msg),
                Got::Colors(theme) => self.colors_read(theme),
                Got::Icon(path, img) => self.icon_picked(path, img),
                Got::Folder(dir) => self.folder_picked(dir),
                Got::Tool(said) => {
                    self.tools_note = said.clone();
                    self.toast(said);
                }
                Got::FocusSongs(Ok(list)) if self.focus.on() && !list.is_empty() => self.play_from(list, 0),
                Got::FocusSongs(_) => {}
                Got::InVlc(t, link) if t == self.ticket => self.vlc_ready(link),
                Got::AutoEq(found) => self.autoeq_found(found),
                Got::Taste(answer, fixing) => self.taste_answered(answer, fixing),
                Got::AiModels(server, models) => self.ai_models_arrived(server, models),
                Got::AiText(server, text) => self.ai_said(server, text),
                Got::Ordered(seed, order) => self.ordered(seed, order),
                Got::Cache(left, freed) => {
                    self.cache_bytes = left;
                    if let Some(freed) = freed {
                        // Songs fetched ahead may be gone with the rest.
                        self.looked_ahead.clear();
                        let size = rymplayer::stream::size_text(freed);
                        self.toast(if self.config.arabic { format!("انمسح {size} من الأغاني المحفوظة") } else { format!("Cleared {size} of saved songs") });
                    }
                }
                Got::ConfigChanged => {
                    self.ai_changed();
                    let fresh = rymplayer::config::Config::load();
                    apply_settings(&fresh);
                    let new_icon = fresh.gui_icon != self.config.gui_icon;
                    self.config_base = fresh.clone();
                    self.config = fresh;
                    self.apply_speed();
                    if new_icon {
                        self.apply_icon(&extras::icon_image(self.config.gui_icon.as_deref()));
                    }
                }
                Got::Thumb(id, Some(px)) => {
                    if let (Some(ui), Some(g)) = (&mut self.ui, &self.gpu) {
                        // A cover pushed out can be asked for again when its row shows.
                        if let Some(gone) = ui.put_thumb(&g.queue, id, &px) {
                            self.thumbs_asked.remove(&gone);
                        }
                    }
                }
                Got::Home(data) => {
                    self.home = Some(data);
                    self.home_at = Some(Instant::now());
                }
                Got::ForYou(account, _) if account != self.account => {}
                Got::ForYou(_, Ok(feed)) => self.for_you = feed,
                Got::LastFmToken(a) => self.lastfm_token(a),
                Got::LastFmSession(a) => self.lastfm_session(a),
                Got::HubLinked(a) => self.hub_linked(a),
                // Offline or signed out of date: the page keeps its own rows; try again on the next visit.
                Got::ForYou(_, Err(_)) => self.for_you_at = None,
                Got::Sources(t, all) if t == self.ticket => {
                    self.lyric_alts = all.into_iter().filter(|l| !l.synced.is_empty()).collect();
                    self.lyric_alt = 0;
                    if self.lyric_alts.is_empty() {
                        let msg = self.tr("ماكو مصدر ثاني للكلمات", "No other lyrics source").to_string();
                        self.toast(msg);
                    } else {
                        self.apply_lyric_alt();
                    }
                }
                Got::Update(found) => {
                    self.update_note = match found {
                        None => String::new(),
                        Some(None) => self.tr("محدّث", "up to date").to_string(),
                        Some(Some(v)) => format!("{} {v}", self.tr("إصدار جديد:", "new version:")),
                    };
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
                            if !self.loading
                                && let Some(a) = &self.audio
                            {
                                a.seek(at.as_secs_f32());
                            }
                        }
                        _ => {}
                    }
                }
                Got::SearchSuggestions(input, list) if input == self.query => {
                    self.search_suggestions = list;
                }
                Got::Screenshot(res, copied) => {
                    let ar = self.config.arabic;
                    let msg = match (res, copied) {
                        (Ok(name), true) => if ar { format!("تم حفظ ونسخ السكرين شوت (Ctrl+V): {name} 📸") } else { format!("Screenshot saved & copied (Ctrl+V): {name} 📸") },
                        (Ok(name), false) => if ar { format!("تم حفظ السكرين شوت: {name} 📸") } else { format!("Screenshot saved: {name} 📸") },
                        (Err(_), true) => if ar { "تم نسخ السكرين شوت للحافظة (Ctrl+V) لكن فشل الحفظ 📸".into() } else { "Copied to clipboard (Ctrl+V), but saving PNG failed 📸".into() },
                        (Err(e), false) => if ar { format!("تعذّر حفظ السكرين شوت: {e}") } else { format!("Screenshot failed: {e}") },
                    };
                    self.toast(msg);
                }
                Got::Theme(text) if text != self.saved => {
                    self.apply_theme(&text);
                    self.title();
                }
                // The first result plays, its name on the bar.
                Got::Found(Ok(found)) if !found.is_empty() => self.play_from(found, 0),
                Got::List(shelf, _) | Got::Playlists(shelf, _) if shelf != self.shelf => {}
                Got::List(shelf, Ok(list)) if !list.is_empty() => {
                    if shelf == Shelf::Home {
                        self.learn_kinds(&list);
                    }
                    // The song playing keeps playing, and stays in the list.
                    self.queue.clear();
                    self.reset_scroll();
                    self.kb_row = None;
                    self.look_ahead(list.iter().take(4).map(|t| t.video_id.clone()).collect());
                    self.song = keep_playing(&mut self.tracks, self.song, list);
                    self.list_in = 0.0;
                }
                Got::Page(title, Ok(list)) if !list.is_empty() => {
                    self.view_title = Some(title);
                    self.playlists.clear();
                    self.queue.clear();
                    self.reset_scroll();
                    self.kb_row = None;
                    self.look_ahead(list.iter().take(4).map(|t| t.video_id.clone()).collect());
                    self.song = keep_playing(&mut self.tracks, self.song, list);
                    self.list_in = 0.0;
                }
                Got::Page(_, r) => {
                    let why = r.err().map_or((if self.config.arabic { "فاضية" } else { "Empty" }).to_string(), |e| e.to_string());
                    self.toast(why);
                }
                // Another song was picked while the auto radio was on its way.
                Got::Radio(_, true, _) if !self.radio_coming => {}
                Got::Radio(title, _, Ok(list)) if !list.is_empty() => {
                    self.kb_row = None;
                    self.play_from(list, 0);
                    self.radio_started();
                    self.view_title = Some(if self.config.arabic { format!("راديو: {title}") } else { format!("Radio: {title}") });
                    self.toast(if self.config.arabic { format!("اشتغل الراديو 📻 ({} أغنية)", self.tracks.len()) } else { format!("Radio started 📻 ({} songs)", self.tracks.len()) });
                }
                Got::Radio(_, ended, r) => {
                    let fallback = if self.config.arabic { "ما لقينا أغاني مشابهة" } else { "No similar songs found" };
                    let why = r.err().map_or(fallback.to_string(), |e| e.to_string());
                    self.toast(why);
                    // Nothing follows the song that ended: stop there, without asking again.
                    if ended {
                        self.radio_coming = false;
                        (self.playing, self.ended_naturally) = (false, false);
                        if let Some(a) = &mut self.audio {
                            a.stop();
                        }
                    }
                }
                Got::Downloaded(title, Ok(_)) => self.toast(if self.config.arabic { format!("انحفظت بالأوفلاين ✓ {title}") } else { format!("Saved offline ✓ {title}") }),
                Got::Downloaded(title, Err(e)) => self.toast(if self.config.arabic { format!("فشل تنزيل {title}: {e}") } else { format!("Download failed {title}: {e}") }),
                Got::Peer(note, ip) => self.heard_peer(note, ip),
                Got::LinkPause => self.phone_took_music(),
                Got::Remote(what, value) => self.remote(&what, value),
                Got::LinkKey(key) => self.link_key(key),
                Got::TookOver(device, state) => self.took_over(device, state),
                Got::Blended(theirs) => self.blended(theirs),
                Got::SignedIn(Ok(_)) => {
                    self.signing_in = false;
                    self.forget_feed();
                    // Maybe another account than before: its own key is asked for.
                    self.phone.forget();
                    self.phone_key();
                    self.toast(if self.config.arabic { "تم تسجيل الدخول ✓" } else { "Signed in ✓" });
                }
                Got::SignedIn(Err(e)) => {
                    self.signing_in = false;
                    self.toast(if self.config.arabic { format!("ما كمل تسجيل الدخول: {e}") } else { format!("Sign-in didn't finish: {e}") });
                }
                Got::Playlists(_, Ok(p)) if !p.is_empty() => {
                    self.playlists = p;
                    self.reset_scroll();
                }
                Got::List(_, r) => self.show(&format!("{}\n{PANEL}", r.err().map_or((if self.config.arabic { "فاضية" } else { "Empty" }).to_string(), |e| e.to_string()))),
                Got::Playlists(_, r) => self.show(&format!("{}\n{PANEL}", r.err().map_or((if self.config.arabic { "ماكو قوائم" } else { "No playlists" }).to_string(), |e| e.to_string()))),
                Got::Found(r) => {
                    let fallback = if self.config.arabic { "ماكو نتائج" } else { "No results" };
                    let why = r.err().map_or(fallback.to_string(), |e| e.to_string());
                    self.show(&format!("{why}\n{PANEL}"));
                }
                _ => {}
            }
        }
        // Before the match: a finished song gives way to the next one there.
        self.tick_listened();
        match &mut self.audio {
            // A real song: its own clock, and the next one when it ends.
            Some(a) if a.is_loaded() && !self.loading => {
                a.tick();
                self.at = a.position();
                if self.playing
                    && self.config.sponsorblock
                    && let Some(to) = rymplayer::sponsorblock::skip_to(&self.skip_segments, self.at)
                {
                    a.seek(to);
                    self.at = to;
                    self.line = None;
                    let msg = if self.config.arabic { "تخطّى مقطع غير موسيقي (SponsorBlock)" } else { "Skipped non-music segment (SponsorBlock)" };
                    self.status = Some((msg.to_string(), Instant::now()));
                }
                let (finished, duration) = (a.finished(), a.duration());
                // Looked for only near the end: it reads back seconds of what played.
                let near = duration.is_some_and(|d| self.at >= d - rymplayer::automix::WINDOW_SECS);
                let faded = self.config.automix && near && a.faded_out();
                if finished || (self.playing && self.follow_due(duration, faded)) {
                    self.advance_on_end();
                } else if self.playing && self.session_at.elapsed().as_secs() >= 20 {
                    self.save_session();
                }
            }
            _ if self.playing && self.tracks.is_empty() => {
                self.at += real;
                if self.at >= SONG_SECS {
                    self.advance_on_end();
                }
            }
            // While the next song opens the player still holds the one before: only its fade moves.
            Some(a) => a.tick(),
            _ => {}
        }
        if self.last_flush.elapsed().as_secs() >= 30 {
            self.last_flush = Instant::now();
            self.rt.spawn_blocking(rymplayer::stats::flush);
        }
        if let Some(until) = self.sleep_until
            && Instant::now() >= until
        {
            self.sleep_until = None;
            if self.playing {
                self.toggle();
            }
            self.toast(if self.config.arabic { "انتهى مؤقت النوم — تم الإيقاف" } else { "Sleep timer ended — stopped" });
        }
        self.follow_lyrics();
        self.tell_media();
    }

    fn draw(&mut self) {
        // Hidden by the clock: `about_to_wait` keeps the songs going.
        if self.tray.hidden {
            return;
        }
        let t0 = Instant::now();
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
        self.advance(real);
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
        let style_val = self.style as f32 + if self.desktop_glass { 10.0 } else { 0.0 };
        let aurora_bass = if self.style == 0 && self.config.aurora && !self.config.less_motion {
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
            ..Default::default()
        };
        // Expressive: the window is the scheme's surface, the panels its container.
        if let Some(r) = self.roles() {
            u.surface = r.surface as f32;
            u.tint = r.surface_container as f32;
        }
        // Frosted: the blur without the bend.
        if self.style == 1 {
            u.bend = 0.0;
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
        // The screen behind the window: its corner in the monitor's pixels, and whether a picture is in.
        // A maximized or full-screen window has no edges to bend at.
        let edged = !g.window.is_maximized() && g.window.fullscreen().is_none();
        let flags = glass::flags(g.config.format.is_srgb(), self.song_color, self.look.light) + if edged { glass::EDGES } else { 0.0 } + if self.look.bg.is_some() { glass::THEMED } else { 0.0 };
        #[cfg(windows)]
        let cap = match &self.capture {
            Some(c) if c.total() > 0 && g.glass.desk_idx.is_some() => {
                let p = g.window.inner_position().unwrap_or_default();
                [(p.x - c.origin[0]) as f32, (p.y - c.origin[1]) as f32, 1.0, flags]
            }
            _ => [0.0, 0.0, 0.0, flags],
        };
        #[cfg(not(windows))]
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
        let (Some(g), Some(ui)) = (&self.gpu, &mut self.ui) else { return };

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
        g.glass.behind(&g.device, &g.queue, &mut enc, ui, &areas);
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
        let exp_target = if self.pill_mode() && self.now_expanded { 1.0 } else { 0.0 };
        let search_target = if self.pill_mode() && self.search_open { 1.0 } else { 0.0 };
        let pill_springs = self.pill_mode()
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

/// Computes responsive square-card grid metrics `(cols, card_w, cell_h, gap, x0)` for `width`.
fn grid_metrics(width: f32, k: f32) -> (usize, f32, f32, f32, f32) {
    let margin = 48.0 * k;
    let gap = 16.0 * k;
    let avail = (width - 2.0 * margin).clamp(180.0 * k, 1180.0 * k);
    let cols = ((avail + gap) / (168.0 * k + gap)).floor().clamp(2.0, 6.0) as usize;
    let card_w = ((avail - gap * (cols.saturating_sub(1) as f32)) / cols as f32).max(120.0 * k);
    let cell_h = card_w + 46.0 * k;
    let total_w = cols as f32 * card_w + (cols.saturating_sub(1) as f32) * gap;
    let x0 = ((width - total_w) / 2.0).max(margin);
    (cols, card_w, cell_h, gap, x0)
}

/// Picks the next song index given `song`, list `len`, `shuffle`, `repeat`, and a `seed`.
fn pick_next_index(song: usize, len: usize, shuffle: bool, repeat: Repeat, seed: u64) -> Option<usize> {
    if len == 0 {
        return None;
    }
    if repeat == Repeat::One {
        return Some(song % len);
    }
    if shuffle && len > 1 {
        let mut h = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        h ^= h >> 33;
        let mut pick = (h as usize) % len;
        if pick == song % len {
            pick = (pick + 1) % len;
        }
        return Some(pick);
    }
    if song + 1 < len {
        Some(song + 1)
    } else if repeat == Repeat::All {
        Some(0)
    } else {
        None
    }
}

/// Replaces `tracks` with `list`, keeping the currently playing track (if any) in `tracks`
/// and returning its index.
fn keep_playing(tracks: &mut Vec<Track>, song: usize, list: Vec<Track>) -> usize {
    let now = tracks.get(song).cloned();
    *tracks = list;
    match now {
        Some(t) => match tracks.iter().position(|x| x.video_id == t.video_id) {
            Some(i) => i,
            None => {
                tracks.insert(0, t);
                0
            }
        },
        None => 0,
    }
}

/// `RYM_ENGINE_TRACE=1`: timings on stderr.
fn trace(s: std::fmt::Arguments) {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *ON.get_or_init(|| std::env::var_os("RYM_ENGINE_TRACE").is_some()) {
        eprintln!("{s}");
    }
}

fn main() {
    #[cfg(windows)]
    if std::env::var_os("RYM_ENGINE_CAPTURE_TEST").is_some() {
        capture::selftest();
        return;
    }
    // A crash leaves a readable report (RyM's own crash log) instead of vanishing.
    std::panic::set_hook(Box::new(|info| {
        let at = info.location().map_or_else(String::new, |l| format!("{}:{}", l.file(), l.line()));
        let what = info.payload().downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| info.payload().downcast_ref::<String>().cloned()).unwrap_or_default();
        rymplayer::crash::record("RyM Engine", &at, &what);
        eprintln!("RyM Engine crashed at {at}: {what}");
    }));
    // Where the last session ended: its queue, song and position; else RyM's recent songs.
    let session = rymplayer::session::load().filter(|s| !s.songs.is_empty());
    let (tracks, song0, at0) = match session {
        Some(s) => {
            let q = s.queue();
            let song = q.current.unwrap_or(0).min(q.songs.len().saturating_sub(1));
            (q.songs, song, s.position)
        }
        None => (rymplayer::recent::tracks(), 0, 0.0),
    };
    let cli_pic = std::env::args().nth(1);
    let picture = if let Some(path) = cli_pic {
        image::open(&path).map(|i| i.to_rgba8()).unwrap_or_else(|e| {
            eprintln!("{path}: {e}; a made-up picture in its place");
            image::RgbaImage::from_fn(1280, 800, |x, y| image::Rgba([(x / 5) as u8, (y / 4) as u8, ((x ^ y) % 256) as u8, 255]))
        })
    } else if let Some(cached) = tracks.get(song0).and_then(|t| load_cached_cover(&t.video_id)) {
        cached
    } else {
        let path = r"C:\Windows\Web\Wallpaper\ThemeA\img20.jpg";
        image::open(path).map(|i| i.to_rgba8()).unwrap_or_else(|_| {
            image::RgbaImage::from_fn(1280, 800, |x, y| image::Rgba([(x / 5) as u8, (y / 4) as u8, ((x ^ y) % 256) as u8, 255]))
        })
    };
    let audio = rymplayer::audio::Audio::new().map_err(|e| eprintln!("no sound: {e}")).ok();
    // RyM's own sound: its last volume, speed and EQ.
    let config = rymplayer::config::Config::load();
    apply_settings(&config);
    if let Some(a) = &audio {
        a.set_volume(rymplayer::session::load().map_or(0.8, |s| s.volume).clamp(0.0, config.volume_max.clamp(1.0, 3.0)));
        a.set_speed(config.speed);
    }
    let (liked_tracks, pending_likes) = rymplayer::likes::load();
    let mut likes = rymplayer::likes::Likes::default();
    likes.restore(liked_tracks.iter().map(|t| t.video_id.clone()), &pending_likes);
    let (tx, rx) = mpsc::channel();
    let el = EventLoop::<UserEvent>::with_user_event().build().unwrap();
    let mut app = App {
        tint: average(&picture),
        look: Default::default(),
        motion: Default::default(),
        tracks,
        audio,
        rt: tokio::runtime::Runtime::new().unwrap(),
        tx,
        rx,
        loading: false,
        looked_ahead: Vec::new(),
        under: None,
        rest: ahead::Rest::default(),
        loading_since: Instant::now(),
        shelf: Shelf::Recent,
        playlists: Vec::new(),
        gpu: None,
        picture,
        rect: [420.0, 140.0, 640.0, 220.0],
        mouse: [0.0; 2],
        drag: None,
        blur: BLUR0,
        bend: BEND0,
        scroll: 0.0,
        scroll_to: 0.0,
        mods: ModifiersState::empty(),
        hover: [Spring::default(); BUTTONS],
        playing: false,
        at: at0,
        song: song0,
        fonts: None,
        last: Instant::now(),
        slot: Instant::now(),
        gap: std::time::Duration::from_secs(1) / 60,
        due: None,
        draw_at: None,
        lyrics: Vec::new(),
        romaji: Vec::new(),
        lyrics_offset: 0.0,
        line: None,
        query: String::new(),
        ticket: 0,
        style: 0,
        disp: DISP0,
        saved: String::new(),
        page: Page::Songs,
        page_in: Spring::default(),
        list_in: ENTRANCE,
        theme_moved: false,
        config_moved: false,
        content_off: [0.0, 0.0],
        page_rect: [0.0; 4],
        thumbs_asked: Default::default(),
        window_size: [1100.0, 720.0],
        media: None,
        media_told: None,
        wake: None,
        accesskit: None,
        taskbar: None,
        desktop_glass: true,
        // `RYM_ENGINE_CAPTURE=1` turns it on for a run without touching the theme file (for testing).
        desktop_capture: std::env::var_os("RYM_ENGINE_CAPTURE").is_some(),
        song_color: true,
        light_mode: false,
        rain_on: false,
        rain_amount: 0.5,
        fps_limit: 0,
        drops: Default::default(),
        rain_only: false,
        cursor_in: false,
        app_icon: extras::icon_tile(config.gui_icon.as_deref(), &extras::icon_image(config.gui_icon.as_deref())),
        edge_cursor: None,
        bar_pressed: None,
        quit: false,
        panel_lyrics: false,
        panel_lyric_scroll: 0.0,
        panel_lyric_target: 0.0,
        panel_lyric_hand: None,
        capture_forced: std::env::var_os("RYM_ENGINE_CAPTURE").is_some(),
        #[cfg(windows)]
        capture: None,
        #[cfg(windows)]
        capture_starting: None,
        capture_failed: false,
        capture_retry_at: None,
        take_screenshot: false,
        grid_view: true,
        now_expanded: false,
        auto_radio: true,
        skip_segments: Default::default(),
        scrobble_state: (0, false),
        last_flush: Instant::now(),
        listen_at: Instant::now(),
        counted: false,
        pills: [[0.0; 4]; 3],
        tab_x: Spring::default(),
        like_pop: Spring::default(),
        play_pop: Spring::default(),
        expand_anim: Spring::default(),
        vol_open: false,
        vol_anim: Spring::default(),
        cover_fly: None,
        cover_pop: Spring::default(),
        bar_cover_rect: [0.0; 4],
        search_open: false,
        search_anim: Spring::default(),
        search_suggestions: Vec::new(),
        search_history: Vec::new(),
        search_asked_for: None,
        search_forget_armed: None,
        pill_progress_w: 0.0,
        lyric_line: None,
        lyric_pos: Spring::default(),
        lyric_alts: Vec::new(),
        lyric_alt: 0,
        lyric_asked: false,
        home_at: None,
        for_you: Vec::new(),
        for_you_at: None,
        account: 0,
        accounts: Default::default(),
        phone: Default::default(),
        tray: Default::default(),
        floats: Default::default(),
        saver: Default::default(),
        update_note: String::new(),
        ended_naturally: false,
        radio_coming: false,
        follow_on: false,
        follow_ticket: 0,
        resume_at: at0,
        played_any: false,
        session_at: Instant::now(),
        home: None,
        home_scroll: 0.0,
        home_scroll_to: 0.0,
        home_h: 0.0,
        home_cards: Vec::new(),
        mini_mode: false,
        saved_full_size: [1100.0, 720.0],
        saved_screen: (false, None),
        sleep_until: None,
        cache_bytes: 0,
        settings_h: 0.0,
        taste_text: String::new(),
        taste_fix: String::new(),
        taste_busy: false,
        ai: Default::default(),
        reset_date_text: String::new(),
        autoeq_text: String::new(),
        tools_note: String::new(),
        focus: Default::default(),
        focus_rain: None,
        output: Default::default(),
        looked: Instant::now(),
        phones_ask: false,
        vlc: None,
        has_vlc: rymplayer::vlc::find().is_some(),
        binding: None,
        show_keys: false,
        link_text: String::new(),
        perf: more::Perf::default(),
        reset_asked: None,
        queue: Vec::new(),
        menu: None,
        kb_row: None,
        repeat: Repeat::All,
        shuffle: false,
        likes,
        liked_tracks,
        config_base: config.clone(),
        config,
        settings_scroll: 0.0,
        settings_scroll_to: 0.0,
        view_title: None,
        status: None,
        signing_in: false,
        bench: std::env::var_os("RYM_ENGINE_BENCH").map(|_| (Instant::now(), 0)),
        ui: None,
    };
    match std::fs::read_to_string(theme_path()) {
        Ok(text) => app.apply_theme(&text),
        Err(_) => app.save_theme(),
    }
    app.rt.spawn_blocking(|| prune_cover_cache(500));
    // The connection to YouTube opened now, so the first song doesn't wait for it.
    app.rt.spawn(rymplayer::innertube::warm_up());
    app.wake = Some(el.create_proxy());
    // A crash report from last time is waiting: say so once, the report itself is kept.
    if rymplayer::crash::pending().is_some() {
        let msg = app.tr("RyM Engine سكّر فجأة آخر مرة، انحفظ تقرير بالمجلد", "RyM Engine closed unexpectedly last time; a report was saved").to_string();
        app.toast(msg);
    }
    // shortcut: looks on every open; RyM's 12-hour mark isn't written, or RyM would skip its own look.
    if app.config.auto_update_check {
        app.check_updates();
    }
    app.weekly_ytdlp();
    app.start_phone();
    if app.style == EXPRESSIVE || app.style == 0 {
        app.set_page(Page::Home);
    }
    watch_theme(app.tx.clone(), el.create_proxy());
    el.run_app(&mut app).unwrap();
}

#[cfg(test)]
mod tests {
    #[test]
    fn less_motion_makes_springs_jump() {
        super::CALM.set(true);
        let mut s = super::Spring::default();
        s.step(1.0, 0.016);
        assert!(s.x == 1.0 && !s.moving(1.0), "still at {}", s.x);
        s.step_smooth(3.0, 0.016);
        assert!(s.x == 3.0 && !s.moving(3.0), "still at {}", s.x);
        super::CALM.set(false);
    }

    use super::lyric_frac;
    use rymplayer::api::Track;

    #[test]
    fn lyric_line_time_becomes_a_clamped_seek_position() {
        assert_eq!(lyric_frac(30.0, 0.0, 120.0), 0.25);
        // A shifted lyric (offset +2 s) is sung 2 s later than its stamp, so seeking subtracts it.
        assert_eq!(lyric_frac(32.0, 2.0, 120.0), 0.25);
        assert_eq!(lyric_frac(500.0, 0.0, 120.0), 1.0);
        assert_eq!(lyric_frac(1.0, 5.0, 120.0), 0.0);
        // An unknown length (0) must not divide by zero.
        assert!(lyric_frac(10.0, 0.0, 0.0).is_finite());
    }

    #[test]
    fn cover_fly_arcs_upward_and_lands_on_target() {
        let from = [100.0, 120.0, 160.0, 160.0];
        let to = [420.0, 640.0, 44.0, 44.0];
        let (r0, rad0, a0) = super::eval_cover_fly(from, to, 16.0, 10.0, 0.0, 1.0);
        assert_eq!(r0, from);
        assert_eq!(rad0, 16.0);
        assert_eq!(a0, 1.0);
        // Mid-flight lifts slightly above the straight line between `from` and `to`.
        let (rm, _, am) = super::eval_cover_fly(from, to, 16.0, 10.0, 0.5, 1.0);
        assert!(rm[1] < (from[1] + to[1]) * 0.5 - 10.0);
        assert_eq!(am, 1.0);
        // At completion, reaches exact target geometry and fades cleanly to 0.
        let (r1, rad1, a1) = super::eval_cover_fly(from, to, 16.0, 10.0, 1.0, 1.0);
        assert_eq!(r1, to);
        assert_eq!(rad1, 10.0);
        assert_eq!(a1, 0.0);
    }

    #[test]
    fn the_window_keeps_drawing_only_while_there_is_rain_to_see() {
        use super::rains;
        assert!(rains(true, 0, 0.5, false) && rains(true, 1, 0.5, false));
        assert!(!rains(false, 0, 0.5, true), "switched off");
        assert!(!rains(true, 2, 0.5, true), "a solid look shows no drops");
        assert!(!rains(true, 0, 0.0, false), "no rain coming, none left");
        assert!(rains(true, 0, 0.0, true), "the last drops still have to dry");
    }

    #[test]
    fn rain_on_its_own_draws_no_faster_than_it_needs() {
        use super::frame_gap;
        use std::time::Duration;
        let (fast, slow) = (Duration::from_secs(1) / 240, Duration::from_secs(1) / 30);
        assert_eq!(frame_gap(fast, false, true, 0), fast, "anything else moving keeps the screen's own rate");
        assert_eq!(frame_gap(fast, false, false, 0), fast);
        // A whole number of refreshes, so the drops move evenly.
        for (hz, fps) in [(60, 60), (75, 75), (90, 90), (120, 60), (144, 72), (180, 90), (240, 120)] {
            let screen = Duration::from_secs(1) / hz;
            let gap = frame_gap(screen, true, true, 0);
            assert_eq!(gap, screen * (hz / fps), "{hz} Hz");
        }
        assert_eq!(frame_gap(fast, true, false, 0), Duration::from_secs(1) / 30, "another window is in front");
        assert_eq!(frame_gap(slow, true, true, 0), slow, "never faster than the screen");
    }

    #[test]
    fn an_artists_numbers_are_the_users_own() {
        use super::artist_numbers;
        use rymplayer::{api::Track, recent::Played};
        let t = |artist: &str| Track { video_id: artist.into(), title: String::new(), artist: artist.into(), album: String::new(), duration: String::new(), thumb: None, album_id: None, artist_id: None, link: None };
        let liked = [t("Fairuz"), t("Fairuz, Ziad Rahbani"), t("Amr Diab")];
        let played = [Played { track: t("Fairuz & Ziad"), plays: 3, last: 0 }, Played { track: t("Amr Diab"), plays: 5, last: 0 }];
        // Named as RyM's stats name them: the first of "A, B" and of "A & B".
        assert_eq!(artist_numbers("Fairuz", &liked, &played), (2, 3));
        assert_eq!(artist_numbers("Fairuz, Ziad Rahbani", &liked, &played), (2, 3));
        assert_eq!(artist_numbers("Nobody", &liked, &played), (0, 0));
    }

    #[test]
    fn a_chosen_frame_limit_is_kept() {
        use super::{fps_choices, fps_step, frame_gap};
        assert_eq!((fps_step(30, 5.0), fps_step(0, 25.0), fps_step(60, 35.0)), (0, 30, 35), "down past 30 is auto again");
        use std::time::Duration;
        let at = |hz: u32| Duration::from_secs(1) / hz;
        assert_eq!(frame_gap(at(240), false, true, 60), at(60));
        assert_eq!(frame_gap(at(240), true, true, 120), at(120), "a chosen number wins over the rain's own halving");
        assert_eq!(frame_gap(at(60), false, true, 144), at(60), "never faster than the screen");
        assert_eq!(frame_gap(at(180), true, false, 90), at(30), "rain behind another window stays at 30");
        // What Settings offers: auto, then the screen's rate over 2, 3... down to 30, so each moves evenly.
        assert_eq!(fps_choices(180), [0.0, 30.0, 36.0, 45.0, 60.0, 90.0]);
        assert_eq!(fps_choices(60), [0.0, 30.0]);
        assert_eq!(fps_choices(144), [0.0, 36.0, 48.0, 72.0]);
    }

    #[test]
    fn late_wake_ups_do_not_add_up() {
        use super::pace;
        use std::time::{Duration, Instant};
        let (gap, late) = (Duration::from_micros(11_111), Duration::from_micros(500));
        let start = Instant::now();
        let mut slot = start;
        for _ in 0..100 {
            slot = pace(slot, slot + gap + late, gap);
        }
        assert_eq!(slot - start, gap * 100, "a frame counts from when it was due, not from when it woke");
        // After a stall the next frame counts from now: no burst to catch up.
        assert_eq!(pace(slot, slot + gap * 30, gap), slot + gap * 30);
        // Drawn early (a resize): from now too, or the count would run ahead of the clock.
        assert_eq!(pace(slot, slot + gap / 4, gap), slot + gap / 4);
    }

    #[test]
    fn a_new_list_comes_in_one_row_after_another() {
        use super::entrance;
        assert_eq!(entrance(0.0, 0), 0.0);
        assert!(entrance(0.1, 0) > entrance(0.1, 3), "the later row must lag");
        assert_eq!(entrance(0.3, 0), 1.0);
        // Over for every row once the window stops redrawing for it, however long the list.
        assert_eq!(entrance(super::ENTRANCE, 500), 1.0);
    }

    #[test]
    fn smooth_approach_settles_without_overshoot() {
        let mut x = 0.0;
        for _ in 0..90 {
            super::smooth_approach(&mut x, 120.0, 18.0, 1.0 / 60.0);
            assert!(x <= 120.0, "overshot target: {x}");
        }
        assert_eq!(x, 120.0);
        assert!(!super::smooth_approach(&mut x, 120.0, 18.0, 1.0 / 60.0));
    }

    #[test]
    fn smooth_spring_never_overshoots_target() {
        for dt in [1.0 / 60.0, 1.0 / 30.0] {
            let mut s = super::Spring { x: 1.0, v: 0.0 };
            for _ in 0..120 {
                s.step_smooth(0.0, dt);
                assert!(s.x >= -0.001, "overshot target to {} at dt={dt}", s.x);
            }
            assert!(s.x.abs() < 0.01, "did not settle: {}", s.x);
        }
    }

    #[test]
    fn average_favours_vivid_cover_colour_over_dark_borders() {
        let mut img = image::RgbaImage::new(16, 16);
        for (x, _, p) in img.enumerate_pixels_mut() {
            *p = if x < 8 { image::Rgba([240, 60, 160, 255]) } else { image::Rgba([10, 10, 10, 255]) };
        }
        let c = super::average(&img);
        // Vivid pink should dominate over the black half.
        assert!(c[0] > 200 && c[2] > 130 && c[1] < 80, "got {c:?}");
    }

    #[test]
    fn an_older_session_save_never_writes_over_a_newer_one() {
        let old = super::next_session_ticket();
        let new = super::next_session_ticket();
        let mut wrote = Vec::new();
        // The newer save runs first (threads can do that); the older one must then be dropped.
        assert!(super::write_if_newest(new, || wrote.push("new")));
        assert!(!super::write_if_newest(old, || wrote.push("old")));
        assert_eq!(wrote, ["new"]);
    }

    fn track(id: &str) -> Track {
        Track {
            video_id: id.into(),
            title: id.into(),
            artist: "a".into(),
            album: String::new(),
            duration: "3:00".into(),
            thumb: None,
            album_id: None,
            artist_id: None,
            link: None,
        }
    }

    #[test]
    fn reads_theme_lines() {
        let got: Vec<_> = super::theme_values("\u{feff}style = \"solid\"\n# a comment\nstyle = \"frosted\" # after\nblur=12\nwindow_width = 1280\nwindow_height = 800\nlight_mode = true\nrain_on = true\nnonsense\n").collect();
        assert_eq!(got, [("style", "solid"), ("style", "frosted"), ("blur", "12"), ("window_width", "1280"), ("window_height", "800"), ("light_mode", "true"), ("rain_on", "true")]);
    }

    #[test]
    fn cache_key_distinguishes_non_ascii_artists() {
        let a = super::cache_key("artist:فيروز");
        let b = super::cache_key("artist:أصالة");
        assert_ne!(a, b);
        assert_eq!(a.len(), 16);
    }

    #[test]
    fn grid_metrics_stay_valid_across_widths() {
        let (cols_narrow, cw_narrow, ch_narrow, _, _) = super::grid_metrics(300.0, 1.0);
        assert!(cols_narrow >= 2 && cw_narrow >= 120.0 && ch_narrow > cw_narrow);
        let (cols_wide, cw_wide, _, _, x0) = super::grid_metrics(1600.0, 1.0);
        assert_eq!(cols_wide, 6);
        assert!(cw_wide >= 120.0 && x0 >= 48.0);
    }

    #[test]
    fn keep_playing_preserves_current_track() {
        let mut tracks = vec![track("a"), track("b")];
        // Current track "b" is already in the new list at index 1.
        let idx = super::keep_playing(&mut tracks, 1, vec![track("c"), track("b"), track("d")]);
        assert_eq!(idx, 1);
        assert_eq!(tracks.len(), 3);

        // Current track "b" is missing from the new list: prepended at index 0.
        let idx = super::keep_playing(&mut tracks, 1, vec![track("x"), track("y")]);
        assert_eq!(idx, 0);
        assert_eq!(tracks[0].video_id, "b");
        assert_eq!(tracks.len(), 3);

        // Empty old list: starts at 0.
        let mut empty = Vec::new();
        let idx = super::keep_playing(&mut empty, 0, vec![track("z")]);
        assert_eq!(idx, 0);
        assert_eq!(empty[0].video_id, "z");
    }

    #[test]
    fn a11y_tree_builds_valid_nodes() {
        let songs = vec!["فيروز · نسم علينا الهوى".to_string(), "كاظم الساهر · زيديني عشقاً".to_string()];
        let tree = super::build_a11y_tree(super::Page::Songs, super::Shelf::Recent, true, "فيروز", "فيروز · نسم علينا الهوى", &songs, false, Some(1), &[], &[], &[], 0, true);
        assert_eq!(tree.focus, accesskit::NodeId(super::a11y::SONG_BASE + 1));
        assert!(tree.nodes.iter().any(|(id, n)| *id == super::a11y::ROOT && n.label() == Some("RyM Engine")));
        assert!(tree.nodes.iter().any(|(id, n)| *id == super::a11y::PLAY && n.label() == Some("إيقاف مؤقت")));
        assert!(tree.nodes.iter().any(|(id, n)| *id == super::a11y::SEARCH && n.value() == Some("فيروز")));

        let en = super::build_a11y_tree(super::Page::Songs, super::Shelf::Recent, false, "", "", &songs, false, None, &[], &[], &[], 0, false);
        assert!(en.nodes.iter().any(|(id, n)| *id == super::a11y::PLAY && n.label() == Some("Play")));
        assert!(en.nodes.iter().any(|(id, n)| *id == super::a11y::SEARCH && n.label() == Some("Search YouTube Music")));
    }

    #[test]
    fn a11y_tree_has_the_queue_and_the_settings() {
        let songs = vec!["a".to_string(), "b".to_string()];
        let queue = vec!["b".to_string()];
        let sliders = vec![("Blur".to_string(), 6.0, 0.0, 40.0)];
        let build = |page| super::build_a11y_tree(page, super::Shelf::Recent, false, "", "", &songs, false, None, &queue, &sliders, &[], 1, true);
        let has = |t: &accesskit::TreeUpdate, id: u64| t.nodes.iter().any(|(n, _)| *n == accesskit::NodeId(id));

        let q = build(super::Page::Queue);
        assert!(has(&q, super::a11y::QUEUE_BASE) && !has(&q, super::a11y::SONG_BASE) && !has(&q, super::a11y::SLIDER_BASE));

        let s = build(super::Page::Settings);
        let blur = s.nodes.iter().find(|(n, _)| *n == accesskit::NodeId(super::a11y::SLIDER_BASE)).map(|(_, n)| n).unwrap();
        assert_eq!((blur.numeric_value(), blur.max_numeric_value()), (Some(6.0), Some(40.0)));
        assert!(has(&s, super::a11y::STYLE_BASE + 4) && !has(&s, super::a11y::QUEUE_BASE) && !has(&s, super::a11y::SONG_BASE));

        let songs_page = build(super::Page::Songs);
        assert!(has(&songs_page, super::a11y::SONG_BASE + 1) && !has(&songs_page, super::a11y::SLIDER_BASE));
    }

    #[test]
    fn the_javascript_row_says_what_was_chosen_and_what_ran() {
        let took = std::time::Duration::from_millis(220);
        assert_eq!(super::js_engine(false, false, None), "Built-in");
        assert_eq!(super::js_engine(false, true, Some(("Built-in", took))), "Node.js  ·  last: Built-in 0.22 s");
        assert_eq!(super::js_engine(true, false, Some(("Node.js", took))), "المدمج  ·  آخر مرة Node.js 0.22 ث");
    }

    #[test]
    fn next_choice_cycles() {
        let list = [5.0, 10.0, 15.0, 30.0];
        assert_eq!(super::next_choice(5.0, &list), 10.0);
        assert_eq!(super::next_choice(30.0, &list), 5.0);
        assert_eq!(super::next_choice(7.0, &list), 10.0, "a value RyM's own app set (not in the list) goes to the next one up");
        assert_eq!(super::next_choice(99.0, &list), 5.0);
    }

    #[test]
    fn pages_per_style() {
        assert_eq!(super::Page::pages(super::EXPRESSIVE).len(), 5);
        assert!(super::Page::pages(super::EXPRESSIVE)[0] == super::Page::Home);
        assert_eq!(super::Page::pages(0).len(), 4);
        assert!(super::Page::pages(0)[0] == super::Page::Home);
        assert!(!super::Page::pages(0).contains(&super::Page::Queue));
        assert!(!super::Page::pages(1).contains(&super::Page::Home));
    }

    #[test]
    fn the_queue_does_not_keep_the_tab_animating() {
        use super::{Page, Spring, tab_moving};
        // On the queue (not a tab) after the library tab: the capsule stays put, nothing to draw.
        let resting = Spring { x: 2.0, v: 0.0 };
        assert!(!tab_moving(0, Page::Queue, &resting));
        // Going to the home tab from there: it does slide.
        assert!(tab_moving(0, Page::Home, &resting));
        assert!(!tab_moving(0, Page::Songs, &resting));
    }

    #[test]
    fn page_for_style_falls_back() {
        use super::{EXPRESSIVE, Page, page_for_style};
        assert!(page_for_style(Page::Home, 0) == Page::Home);
        assert!(page_for_style(Page::Home, 1) == Page::Songs);
        assert!(page_for_style(Page::Home, EXPRESSIVE) == Page::Home);
        assert!(page_for_style(Page::Queue, 0) == Page::Queue);
    }

    #[test]
    fn page_by_number_is_safe() {
        use super::{EXPRESSIVE, Page, page_by_number};
        assert!(page_by_number(EXPRESSIVE, 1) == Some(Page::Home));
        assert!(page_by_number(EXPRESSIVE, 5) == Some(Page::Settings));
        assert!(page_by_number(0, 5).is_none());
        assert!(page_by_number(0, 1) == Some(Page::Home));
        assert!(page_by_number(0, 3) == Some(Page::Songs));
        assert!(page_by_number(1, 1) == Some(Page::Songs));
        assert!(page_by_number(EXPRESSIVE, 0).is_none());
    }

    #[test]
    fn home_cards_are_clickable_nodes() {
        use super::{EXPRESSIVE, Page, Shelf, a11y::HOME_BASE, build_a11y_tree};
        let cards = vec!["أغنية 1".to_string(), "فيروز".to_string()];
        let on_home = build_a11y_tree(Page::Home, Shelf::Recent, false, "", "", &[], false, None, &[], &[], &cards, EXPRESSIVE, true);
        for (i, name) in cards.iter().enumerate() {
            let node = on_home.nodes.iter().find(|(id, _)| id.0 == HOME_BASE + i as u64).map(|(_, n)| n).expect("a node per card");
            assert_eq!(node.label(), Some(name.as_str()));
            assert!(node.supports_action(accesskit::Action::Click));
        }
        let on_songs = build_a11y_tree(Page::Songs, Shelf::Recent, false, "", "", &[], false, None, &[], &[], &cards, EXPRESSIVE, true);
        assert!(!on_songs.nodes.iter().any(|(id, _)| id.0 >= HOME_BASE), "the cards belong to the Home page only");
    }

    #[test]
    fn names_are_unique_in_the_tree() {
        let t = super::build_a11y_tree(super::Page::Home, super::Shelf::Recent, false, "", "", &[], false, None, &[], &[], &[], super::EXPRESSIVE, true);
        assert_eq!(t.nodes.iter().filter(|(_, n)| n.role() == accesskit::Role::Tab).count(), 5);
        let (pages, shelves) = (super::a11y::PAGE_BASE..super::a11y::PAGE_BASE + 5, super::a11y::SHELF_BASE..super::a11y::SHELF_BASE + 6);
        let mut names: Vec<String> = t.nodes.iter().filter(|(id, _)| pages.contains(&id.0) || shelves.contains(&id.0)).filter_map(|(_, n)| n.label().map(str::to_string)).collect();
        let all = names.len();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), all, "two tabs or shelves share a name");
    }

    #[test]
    fn saving_the_config_keeps_what_the_other_app_changed() {
        let j = |s: &str| serde_json::from_str::<serde_json::Value>(s).unwrap();
        // This window changed `b`; RyM changed `a` and `c` since it was read.
        let merged = super::merge_config(&j(r#"{"a":1,"b":2,"c":3}"#), &j(r#"{"a":1,"b":9,"c":3}"#), j(r#"{"a":7,"b":2,"c":8}"#));
        assert_eq!(merged, j(r#"{"a":7,"b":9,"c":8}"#));
    }

    #[test]
    fn local_songs_have_no_video() {
        // A file name with `&` must never reach a command line as a video link.
        let song = |id: &str| rymplayer::api::Track { video_id: id.into(), title: String::new(), artist: String::new(), album: String::new(), duration: String::new(), thumb: None, album_id: None, artist_id: None, link: None };
        assert!(!super::has_video(&song("file:C:\\Music\\x&calc&.mp3")));
        assert!(super::has_video(&song("lYBUbBu4W08")));
    }

    #[test]
    fn pick_next_respects_repeat_and_shuffle() {
        use super::{Repeat, pick_next_index};
        assert_eq!(pick_next_index(2, 3, false, Repeat::Off, 0), None);
        assert_eq!(pick_next_index(2, 3, false, Repeat::All, 0), Some(0));
        assert_eq!(pick_next_index(1, 3, false, Repeat::One, 0), Some(1));
        let shuf = pick_next_index(1, 5, true, Repeat::All, 42).unwrap();
        assert_ne!(shuf, 1);
        assert!(shuf < 5);
    }
}
