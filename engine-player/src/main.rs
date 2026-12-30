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
mod history;
mod settings;
mod welcome;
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
mod access;
mod advance;
mod behind;
mod events;
mod frame;
mod pages;
mod search;
#[cfg(test)]
use access::build_a11y_tree;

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
/// A song's length while it isn't known yet, in seconds.
const SONG_SECS: f32 = 200.0;
/// Back, play/pause, next.
const BUTTONS: usize = 3;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
mod wayland_glass;

struct Gpu {
    #[cfg(target_os = "linux")]
    kwin_glass: Option<wayland_glass::KwinGlass>,
    #[cfg(target_os = "linux")]
    hyprland_refraction: bool,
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
    pub const SETTING_BASE: u64 = 5000;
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
    /// The NieR theme: springs are quick and never pass their mark.
    static SNAP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

impl Spring {
    fn step(&mut self, target: f32, dt: f32) {
        if CALM.get() {
            (self.x, self.v) = (target, 0.0);
            return;
        }
        let (k, c) = if SNAP.get() { (600.0, 50.0) } else { (260.0, 22.0) };
        self.v += (k * (target - self.x) - c * self.v) * dt;
        self.x += self.v * dt;
    }
    /// Critically damped spring (zero overshoot, zero shake) for page, tab, and popover transitions.
    fn step_smooth(&mut self, target: f32, dt: f32) {
        if CALM.get() {
            (self.x, self.v) = (target, 0.0);
            return;
        }
        let (k, c, h) = if SNAP.get() { (600.0, 50.0, dt * 0.5) } else { (280.0, 34.0, dt * 0.5) };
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
    on && style == 0 && (amount > 0.0 || water)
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
    /// Seconds into the song, and which of `tracks` it is.
    at: f32,
    song: usize,
    fonts: Option<FontSystem>,
    last: Instant,
    /// When the last frame was due; the next one is one gap after it.
    slot: Instant,
    /// The open list: RyM's recently played songs at first (empty before anything was played).
    tracks: Vec<Track>,
    audio: Option<rymplayer::audio::Audio>,
    rt: tokio::runtime::Runtime,
    /// Songs and covers coming back from `rt`.
    tx: mpsc::Sender<Got>,
    rx: mpsc::Receiver<Got>,
    /// Waiting for the song to open.
    loading: bool,
    shelf: Shelf,
    /// The next list is the same one read again: the queue and the scroll stay.
    refreshing: bool,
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
    /// Bumped on every search, so a slow earlier one can't replace a later one's songs.
    searches: u64,
    page_requests: u64,
    page_origin: Option<SearchOrigin>,
    shelf_pending: bool,
    page_interrupted_shelf: bool,
    search_origin: Option<SearchOrigin>,
    /// This device's matches, on screen while their search's network answer is on its way.
    local_shown: Option<LocalShown>,
    /// The glass's look (see STYLES), and the cover's average colour for the last one.
    style: usize,
    tint: [u8; 3],
    /// The theme and accent of the frame being drawn.
    look: look::Look,
    /// The theme whose pattern the graphics card holds.
    pattern_of: Option<rymplayer::themes::Theme>,
    /// The moving wave and the turning record.
    motion: look::Motion,
    /// How much red and blue bend apart at the glass's edge.
    disp: f32,
    clear: f32,
    /// The glass numbers last handed to HyprGlass.
    #[cfg(target_os = "linux")]
    hypr_sent: Option<[f32; 3]>,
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
    thumbs_retry: std::collections::HashMap<String, Instant>,
    thumbs_failures: std::collections::HashMap<String, u8>,
    cover_task: Option<tokio::task::AbortHandle>,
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
    /// A new version is being downloaded, or waits for the next start.
    updating: bool,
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
    /// Which of the Settings page's tabs is open.
    settings_tab: usize,
    /// The tabs and rows the Settings page last drew, for screen readers: name, lit, what a click does.
    settings_spoken: Vec<(String, bool, settings::Press)>,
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
    perf: more::Perf,
    reset_asked: Option<(u8, Instant)>,
    /// Songs (rows of the list) to play next, in order: right-click adds one.
    queue: Vec<usize>,
    /// Context menu open at (x, y) for song row index.
    menu: Option<([f32; 2], usize)>,
    /// The song of a menu opened off the open list (its row is `usize::MAX`).
    loose: Option<Track>,
    /// The right button was pressed this frame, off the list: a card under it opens the menu.
    right_click: bool,
    /// The Home page's listening history, while it is open.
    history: Option<history::Open>,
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
/// The glass as it starts, and what "Reset glass" goes back to.
const BLUR0: f32 = 6.0;
const BEND0: f32 = 34.0;
const DISP0: f32 = 0.08;
/// How much of the desktop shows through the window's tint (Linux), 0 to `CLEAR_MAX`.
const CLEAR0: f32 = 0.38;
const CLEAR_MAX: f32 = 0.9;

/// HyprGlass's numbers for the app's blur (pixels), bend and dispersion: its blur unit is 12 px,
/// and the app's usual bend and dispersion land on its usual 0.6 and 0.5.
#[cfg(target_os = "linux")]
fn hyprglass_config([blur, bend, disp]: [f32; 3]) -> String {
    format!(
        "hl.plugin.hyprglass.config({{ blur_strength = {:.2}, refraction_strength = {:.2}, chromatic_aberration = {:.2} }})",
        blur / 12.0,
        bend / 60.0,
        (disp / 0.16).min(1.0)
    )
}
const SPEED_SLIDER: u64 = 13;
const RAIN_SLIDER: u64 = 15;
const RAIN_RATE: f32 = 60.0;
const REVERB_SLIDER: u64 = 14;
const CLEAR_SLIDER: u64 = 16;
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
        if style == EXPRESSIVE { &Self::WITH_HOME } else { &Self::WITH_PILLS }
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
const STYLES: [&str; 2] = ["liquid glass", "expressive"];

/// RyM's own icons (ui/icons), drawn by the UI layer.
mod icons {
    macro_rules! icon {
        ($name:ident, $file:literal) => {
            pub const $name: &str = include_str!(concat!("../../ui/icons/", $file));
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
    icon!(REFRESH, "refresh-linear.svg");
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
const EXPRESSIVE: usize = 1;

/// Whether the desktop shows through: the switch asks for it, but a chosen colour theme paints
/// liquid glass solid. Expressive only takes the theme's colour, so it stays see-through.
fn sees_desktop(switch: bool, style: usize, themed: bool) -> bool {
    switch && (style == EXPRESSIVE || !themed)
}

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
    /// None: couldn't check; Some(None): up to date; Some(Some(..)): that version is out, with the
    /// engine's file in it if it has one.
    Update(Option<Option<(String, Option<String>)>>),
    /// The new version that was put in place, or why it wasn't.
    Installed(Result<String, String>),
    Song(u64, anyhow::Result<rymplayer::stream::Playable>),
    /// A shelf's or a playlist's songs: they replace the list, the song playing stays.
    /// Tagged with the shelf that asked, so a late answer for another shelf is dropped.
    List(u64, Shelf, anyhow::Result<Vec<Track>>),
    /// An artist, album, playlist, or mix page opened by the user.
    Page(u64, String, anyhow::Result<Vec<Track>>),
    Playlists(u64, Shelf, anyhow::Result<Vec<rymplayer::api::Playlist>>),
    Cover(u64, image::RgbaImage, image::RgbaImage),
    /// A song's small cover for the list (`None`: it couldn't be had).
    Thumb(String, Option<Vec<u8>>),
    Lyrics(u64, Vec<(f32, String)>, Vec<String>),
    /// SponsorBlock non-music segments for the current song.
    Segments(u64, rymplayer::sponsorblock::Segments),
    /// A search's songs, and which search it was (see `searches`).
    Found(u64, anyhow::Result<Vec<Track>>),
    /// The library's matches for a search, sent before its `Found`.
    Local(u64, Vec<Track>),
    /// Smart radio tracks generated from a seed song.
    Radio(u64, String, bool, anyhow::Result<Vec<Track>>),
    Downloaded(String, anyhow::Result<std::path::PathBuf>),
    SignedIn(anyhow::Result<String>),
    /// The account's liked songs, from YouTube Music.
    Liked(anyhow::Result<Vec<Track>>),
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
    if !rymplayer::stream::media_cache_enabled() { return None; }
    let expected = (ui::THUMB * ui::THUMB * 4) as usize;
    let p = cover_cache_dir().join(format!("thumb_{}.rgba", cache_key(key)));
    std::fs::read(&p).ok().filter(|raw| raw.len() == expected)
}

/// Keeps at most `keep` newest files in `engine-cache/` so disk usage stays bounded.
fn prune_cover_cache(keep: usize) {
    if !rymplayer::stream::media_cache_enabled() { return; }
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
fn read_cover_image(path: &std::path::Path) -> Option<image::DynamicImage> {
    image::load_from_memory(&std::fs::read(path).ok()?).ok()
}

fn write_cover_cache(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = path.parent().ok_or_else(|| std::io::Error::other("missing cache directory"))?;
    std::fs::create_dir_all(dir)?;
    loop {
        let seq = NEXT.fetch_add(1, Ordering::Relaxed);
        let temp = dir.join(format!(".cover-{}-{seq}.tmp", std::process::id()));
        let mut file = match std::fs::OpenOptions::new().write(true).create_new(true).open(&temp) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        };
        let result = file.write_all(bytes).and_then(|_| { drop(file); std::fs::rename(&temp, path) });
        if result.is_err() { let _ = std::fs::remove_file(&temp); }
        return result;
    }
}

fn load_cached_cover(track: &Track) -> Option<image::RgbaImage> {
    if !rymplayer::stream::media_cache_enabled() { return None; }
    let p = cover_cache_dir().join(format!("cover_{}.jpg", cache_key(&thumb_key(track))));
    match read_cover_image(&p) {
        Some(i) => Some(i.to_rgba8()),
        None => {
            if p.exists() {
                let _ = std::fs::remove_file(&p);
            }
            None
        }
    }
}

/// Share connections between cover requests and reject unsuccessful responses.
async fn fetch_cover(url: &str) -> Option<Vec<u8>> {
    fetch_cover_limited(url, 12 * 1024 * 1024).await
}

/// Bound the encoded download even when the server doesn't report its size.
async fn fetch_cover_limited(url: &str, limit: usize) -> Option<Vec<u8>> {
    static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    let client = CLIENT.get_or_init(|| reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15)).build().unwrap_or_default());
    let mut response = client.get(url).send().await.ok()?.error_for_status().ok()?;
    if response.content_length().is_some_and(|size| size > limit as u64) { return None; }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if chunk.len() > limit.saturating_sub(bytes.len()) { return None; }
        bytes.extend_from_slice(&chunk);
    }
    Some(bytes)
}

/// Song `i`'s cover, cached atomically on disk so reopening the app shows it immediately.
async fn cover(t: &Track, size: (u32, u32)) -> Option<(image::RgbaImage, image::RgbaImage)> {
    let cache_p = cover_cache_dir().join(format!("cover_{}.jpg", cache_key(&thumb_key(t))));
    let img = if let Some(i) = rymplayer::stream::media_cache_enabled().then(|| read_cover_image(&cache_p)).flatten() {
        i
    } else {
        let url = rymplayer::api::thumb_sized(t.thumb.as_deref()?, 544);
        let bytes = fetch_cover(&url).await?;
        let img = image::load_from_memory(&bytes).ok()?;
        if rymplayer::stream::media_cache_enabled() {
            let _ = std::fs::create_dir_all(cover_cache_dir());
            let _ = write_cover_cache(&cache_p, &bytes);
        }
        img
    };
    // Cropped to the picture's shape, not squashed into it; and whole, square, for the UI.
    let wide = img.resize_to_fill(size.0, size.1, image::imageops::FilterType::Triangle).to_rgba8();
    Some((wide, img.resize_to_fill(COVER, COVER, image::imageops::FilterType::Triangle).to_rgba8()))
}

/// Song `t`'s small cover for the list: `ui::THUMB` square, RGBA, cached atomically on disk.
async fn small_cover(t: &Track) -> Option<Vec<u8>> {
    small_cover_keyed(&thumb_key(t), t).await
}

fn thumb_key(t: &Track) -> String {
    if t.video_id.is_empty() {
        format!("url:{}", t.thumb.as_deref().unwrap_or_default())
    } else {
        t.video_id.clone()
    }
}

fn insert_first_preserving_selection(tracks: &mut Vec<Track>, song: &mut usize, queue: &mut [usize], selected: &mut Option<usize>, track: Track) {
    if !tracks.is_empty() {
        *song += 1;
        for index in queue { *index += 1; }
        if let Some(index) = selected { *index += 1; }
    }
    tracks.insert(0, track);
}

fn expire_thumb_retries(
    retry: &mut std::collections::HashMap<String, Instant>,
    asked: &mut std::collections::HashSet<String>,
    now: Instant,
) -> bool {
    let mut expired = false;
    retry.retain(|id, at| {
        if *at <= now { asked.remove(id); expired = true; false } else { true }
    });
    expired
}

async fn small_cover_keyed(key: &str, t: &Track) -> Option<Vec<u8>> {
    if let Some(raw) = read_cached_thumb(key) {
        return Some(raw);
    }
    let cache_p = cover_cache_dir().join(format!("thumb_{}.rgba", cache_key(key)));
    let url = rymplayer::api::thumb_sized(t.thumb.as_deref()?, 120);
    let bytes = fetch_cover(&url).await?;
    let img = image::load_from_memory(&bytes).ok()?;
    let raw = img.resize_to_fill(ui::THUMB, ui::THUMB, image::imageops::FilterType::Triangle).to_rgba8().into_raw();
    if rymplayer::stream::media_cache_enabled() {
        let _ = std::fs::create_dir_all(cover_cache_dir());
        let _ = write_cover_cache(&cache_p, &raw);
    }
    Some(raw)
}

/// The square cover's side, in pixels (YouTube's thumbnails come 544 px).
const COVER: u32 = 544;

/// The bar's text for song `i`: its name, and under it the artist ("artist · name" in SONGS).
/// Always the same size, so a new song is written into the same texture.
fn now_playing(fonts: &mut FontSystem, (artist, title): &(String, String), scale: f32) -> (Vec<u8>, u32, u32) {
    let text = format!("{title}\n{}", if artist.is_empty() { "RyM" } else { artist });
    text_picture(fonts, &text, 420.0 * scale, 17.0 * scale, 23.0 * scale, Some((50.0 * scale) as u32), false)
}

impl App {
    /// "artist · title" per song.
    fn names(&self) -> Vec<String> {
        self.tracks.iter().map(|t| format!("{} · {}", t.artist, t.title)).collect()
    }

    /// The artist and the title of the song now.
    fn now_parts(&self) -> (String, String) {
        match self.tracks.get(self.song) {
            Some(t) => (t.artist.clone(), t.title.clone()),
            None => (String::new(), self.tr("ماكو أغنية بعد", "No song yet").to_string()),
        }
    }

    /// The song's length: from the player, else YouTube Music's "m:ss", else a guess.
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

    fn fetch_song_cover(&mut self, track: Track, show_fallback: bool) {
        if let Some(task) = self.cover_task.take() { task.abort(); }
        let (ticket, tx, wake) = (self.ticket, self.tx.clone(), self.wake.clone());
        let size = self.gpu.as_ref().map_or((544, 544), |g| (g.bg_size[0] as u32, g.bg_size[1] as u32));
        let task = self.rt.spawn(async move {
            let send = |(wide, square)| {
                let _ = tx.send(Got::Cover(ticket, wide, square));
                if let Some(wake) = &wake { let _ = wake.send_event(UserEvent::Wake); }
            };
            if let Some(images) = cover(&track, size).await { send(images); return; }
            if show_fallback {
                let image = image::DynamicImage::ImageRgba8(plain_picture());
                send((image.resize_to_fill(size.0, size.1, image::imageops::FilterType::Triangle).to_rgba8(),
                      image.resize_to_fill(COVER, COVER, image::imageops::FilterType::Triangle).to_rgba8()));
            }
            if track.thumb.is_some() {
                tokio::time::sleep(std::time::Duration::from_secs(10)).await;
                if let Some(images) = cover(&track, size).await { send(images); }
            }
        });
        self.cover_task = Some(task.abort_handle());
    }

    /// Opens song `self.song` and its cover on `rt`; `draw` plays them when they come back.
    fn open(&mut self) {
        let Some(t) = self.tracks.get(self.song).cloned() else { return };
        self.played_any = true;
        // RyM's "listen again" and play counts: the same call RyM makes when a song starts.
        if !self.counted {
            self.counted = true;
            let started = t.clone();
            self.rt.spawn_blocking(move || {
                rymplayer::recent::played(&started);
                history::played(&rymplayer::data_dir(), &started, rymplayer::updates::now());
            });
        }
        self.ticket += 1;
        let (i, tx) = (self.ticket, self.tx.clone());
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
        self.fetch_song_cover(t.clone(), true);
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
        self.toast(if ar { format!("جاي يفتح صفحة الفنان: {name}…") } else { format!("Opening artist: {name}…") });
        let header = if ar { format!("الفنان: {name}") } else { format!("Artist: {name}") };
        let request = self.begin_page_request();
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
            Got::Page(request, format!("{header}\n{numbers}"), res)
        });
    }

    /// Opens an album's tracks page.
    fn open_album(&mut self, title: String, album_id: String) {
        let ar = self.config.arabic;
        self.page = Page::Songs;
        self.toast(if ar { format!("جاي يفتح الألبوم: {title}…") } else { format!("Opening album: {title}…") });
        let header = if ar { format!("الألبوم: {title}") } else { format!("Album: {title}") };
        let request = self.begin_page_request();
        self.ask_account(async move {
            let res = async {
                let api = match signed().await {
                    Ok(a) => a,
                    Err(_) => rymplayer::api::Api::guest().await?,
                };
                api.album_tracks(album_id).await
            }
            .await;
            Got::Page(request, header, res)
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
                let request = self.begin_page_request();
                self.ask_account(async move {
                    let res = async {
                        let api = match signed().await {
                            Ok(a) => a,
                            Err(_) => rymplayer::api::Api::guest().await?,
                        };
                        api.playlist_tracks(id).await
                    }
                    .await;
                    Got::Page(request, header, res)
                });
            }
            Link::Mix(id) => {
                self.page = Page::Songs;
                self.toast(if ar { format!("جاي يفتح المكس: {title}…") } else { format!("Opening mix: {title}…") });
                let header = if ar { format!("مكس: {title}") } else { format!("Mix: {title}") };
                let request = self.begin_page_request();
                self.ask_account(async move {
                    let res = async {
                        let api = match signed().await {
                            Ok(a) => a,
                            Err(_) => rymplayer::api::Api::guest().await?,
                        };
                        api.mix_tracks(id).await
                    }
                    .await;
                    Got::Page(request, header, res)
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
        let title = &track.title;
        self.toast(if self.config.arabic { format!("جاي يفتح الفيديو: {title}…") } else { format!("Opening video: {title}…") });
        // RyM's own opener: `cmd /C start` reads a `&` as the end of the command.
        if let Err(e) = rymplayer::updates::open_link(&rymplayer::video::watch_url(&track.video_id)) {
            self.toast(e.to_string());
        }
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
        if !ended {
            self.radio_coming = false;
            self.searches += 1;
            self.search_origin = None;
            self.local_shown = None;
            self.page_origin = None;
            self.page_interrupted_shelf = false;
            self.shelf_pending = false;
            self.page_requests += 1;
        }
        let request = self.page_requests;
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
            Got::Radio(request, title, ended, res)
        });
    }

    /// Starts YouTube Music sign-in from inside the engine.
    fn start_sign_in(&mut self) {
        if self.signing_in {
            return;
        }
        self.signing_in = true;
        let note = if cfg!(target_os = "linux") {
            ("تسجيل الدخول: بدون Chrome ناخذ جلسة YouTube من Firefox مالتك…", "Signing in: without Chrome, your Firefox's YouTube session is used…")
        } else {
            ("انفتحت نافذة تسجيل الدخول…", "The sign-in window opened…")
        };
        self.toast(self.tr(note.0, note.1));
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
        let len = self.tracks.len();
        if let Some(to) = pick_next_index(self.song, len, self.shuffle, Repeat::All, self.ticket.wrapping_add(self.at.to_bits() as u64)) {
            self.skip(to as isize - self.song as isize);
        }
    }

    /// The last song ended and nothing follows it.
    fn stop_after_end(&mut self) {
        self.radio_coming = false;
        (self.playing, self.ended_naturally) = (false, false);
        if let Some(a) = &mut self.audio {
            a.stop();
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
        let len = self.tracks.len();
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
        let Some(next_song) = song_after(self.song, by, self.tracks.len()) else { return };
        // The song being left: how much of it was heard (all of it when it ended by itself).
        let left = if self.counted { from } else { None };
        let left = left.map(|t| (t, if self.ended_naturally { length } else { self.at }, length));
        let manual = !std::mem::take(&mut self.ended_naturally);
        self.follow_on = !manual;
        if manual && self.playing {
            self.phone.played_here();
        }
        self.song = next_song;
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
            if let Some(track) = self.tracks.get(self.song).cloned() {
                self.fetch_song_cover(track, true);
            }
            if let Some(a) = &mut self.audio {
                a.stop();
            }
            self.loading = false;
            self.lyrics.clear();
            self.panel_lyric_scroll = 0.0;
            self.panel_lyric_hand = None;
            self.show(PANEL);
        }
        let now = self.now_parts();
        let (Some(g), Some(fonts)) = (&mut self.gpu, &mut self.fonts) else { return };
        g.glass.invalidate_layers();
        let (px, w, h) = now_playing(fonts, &now, g.now.width() as f32 / 420.0);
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
        let (Some(g), Some(fonts)) = (&mut self.gpu, &mut self.fonts) else { return };
        g.glass.invalidate_layers();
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
        // F5, unless the user gave it to something else.
        if matches!(&key.logical_key, Key::Named(NamedKey::F5)) && !self.config.shortcuts.values().any(|c| c == "f5") {
            self.refresh();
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
                } else if self.menu.take().is_none() && self.history.take().is_none() {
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
            Key::Character(c) if self.desktop_glass_supported() && c.eq_ignore_ascii_case("g") && !ctrl => {
                self.desktop_glass = !self.desktop_glass;
                if let Some(tb) = &self.taskbar {
                    tb.set_backdrop(self.desktop_glass);
                }
                self.save_theme();
                self.say_glass();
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
                            self.page_requests += 1;
                            let request = self.page_requests;
                            self.page_origin = None;
                            self.shelf_pending = true;
                            self.page_interrupted_shelf = false;
                            self.ask_account(async move { Got::List(request, Shelf::Mine, async { signed().await?.playlist_tracks(id).await }.await) });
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
        if page != self.page {
            if self.page_origin.is_some() && self.page_interrupted_shelf && self.view_title.is_none() {
                self.open_shelf(self.shelf);
            }
            self.page_origin = None;
            self.page_interrupted_shelf = false;
        }
        self.page = page;
        self.page_in = Spring { x: 1.0, v: 0.0 };
        // Measured when Settings opens: it reads a folder of thousands of files.
        if page == Page::Settings {
            self.ask(async { Got::Cache(tokio::task::spawn_blocking(rymplayer::stream::cache_size).await.unwrap_or(0), None) });
        }
        if page == Page::Home {
            self.history = None;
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

    /// F5 and the title bar's button: what comes from outside is read again.
    fn refresh(&mut self) {
        self.for_you_at = None;
        self.request_home();
        self.request_feed();
        // An artist's, a radio's or a playlist's page stays: reading the shelf would leave it.
        if self.view_title.is_none() && self.page_origin.is_none() {
            self.open_shelf(self.shelf);
            self.refreshing = true;
        }
        self.toast(self.tr("جاي يحدّث…", "Refreshing…").to_string());
    }

    /// Fills the songs list from `shelf`.
    fn open_shelf(&mut self, shelf: Shelf) {
        self.page_origin = None;
        self.page_interrupted_shelf = false;
        self.shelf_pending = true;
        self.page_requests += 1;
        let request = self.page_requests;
        self.refreshing = false;
        self.shelf = shelf;
        self.view_title = None;
        self.playlists.clear();
        match shelf {
            Shelf::Recent => self.ask_account(async move { Got::List(request, shelf, Ok(rymplayer::recent::tracks())) }),
            Shelf::Liked => self.ask_account(async move { Got::List(request, shelf, Ok(rymplayer::likes::load().0)) }),
            Shelf::Home => self.ask_account(async move { Got::List(request, shelf, async { signed().await?.home().await }.await) }),
            Shelf::Mine => self.ask_account(async move { Got::Playlists(request, shelf, async { signed().await?.library_playlists().await }.await) }),
            Shelf::Downloads => {
                let dirs = self.local_dirs();
                self.ask(async move {
                    let list = tokio::task::spawn_blocking(move || rymplayer::local::scan(&dirs)).await.unwrap_or_default();
                    Got::List(request, shelf, Ok(list))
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
                    Got::List(request, shelf, res)
                });
            }
        }
    }

    /// Material 3 colours from the cover, while the style is expressive.
    /// The loudest the volume goes (1 = 100%), RyM's "Volume up to".
    fn vol_max(&self) -> f32 {
        self.config.volume_max.clamp(1.0, 3.0)
    }

    fn desktop_glass_supported(&self) -> bool {
        #[cfg(target_os = "linux")]
        return self.gpu.as_ref().is_some_and(|g| g.hyprland_refraction || g.kwin_glass.as_ref().is_some_and(wayland_glass::KwinGlass::supported));
        #[cfg(not(target_os = "linux"))]
        cfg!(windows)
    }

    fn see_through(&self) -> bool {
        sees_desktop(self.desktop_glass && self.desktop_glass_supported(), self.style, look::theme(&self.config, self.light_mode).is_some())
    }

    /// How solid Expressive's panels are: over the desktop it shows a little through them.
    fn panel_alpha(&self) -> f32 {
        if self.see_through() { 0.72 } else { 1.0 }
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

    /// Takes the theme file's values; unknown keys and bad numbers are left alone.
    fn apply_theme(&mut self, text: &str) {
        for (key, value) in theme_values(text) {
            let num = value.parse::<f32>().ok().filter(|v| v.is_finite());
            match (key, num) {
                ("style", _) => self.style = STYLES.iter().position(|s| *s == value).unwrap_or(self.style),
                ("blur", Some(v)) => self.blur = v.clamp(0.0, 40.0),
                ("bend", Some(v)) => self.bend = v.clamp(0.0, 120.0),
                ("dispersion", Some(v)) => self.disp = v.clamp(0.0, 0.5),
                ("transparency", Some(v)) => self.clear = v.clamp(0.0, CLEAR_MAX),
                ("panel_x", Some(v)) => self.rect[0] = v.clamp(-10000.0, 10000.0),
                ("panel_y", Some(v)) => self.rect[1] = v.clamp(-10000.0, 10000.0),
                ("window_width", Some(v)) => self.window_size[0] = v.clamp(400.0, 8000.0),
                ("window_height", Some(v)) => self.window_size[1] = v.clamp(300.0, 8000.0),
                ("desktop_glass", _) => {
                    // A file saved elsewhere or by an older build may say true.
                    self.desktop_glass = cfg!(any(windows, target_os = "linux")) && value == "true";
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
                ("auto_radio", _) => self.auto_radio = value != "false",
                _ => {}
            }
        }
        if let Some(g) = &self.gpu {
            g.window.request_redraw();
        }
    }

    /// Saves RyM's config with only the fields this window changed, laid over what is on disk
    /// now: RyM may have saved something else since this window last read it.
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
            "# RyM Engine theme: edit and save, the window follows.\n# style: {}\nstyle = \"{}\"\nblur = {}\nbend = {}\ndispersion = {}\ntransparency = {}\ndesktop_glass = {}\ndesktop_capture = {}\nsong_color = {}\nlight_mode = {}\nrain = {}\nrain_amount = {}\ngrid_view = {}\nfps_limit = {}\nauto_radio = {}\n# where the panel was left, in pixels\npanel_x = {}\npanel_y = {}\n# the window's size when it was last closed\nwindow_width = {}\nwindow_height = {}\n",
            STYLES.join(", "),
            STYLES[self.style],
            self.blur,
            self.bend,
            self.disp,
            self.clear,
            self.desktop_glass,
            self.desktop_capture && !self.capture_forced,
            self.song_color,
            self.light_mode,
            self.rain_on,
            self.rain_amount,
            self.grid_view,
            self.fps_limit,
            self.auto_radio,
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
        let right = 48.0 * k + list_width(self.style == EXPRESSIVE, self.page_rect[2], k);
        (mx >= 48.0 * k && mx <= right && row >= 0.0 && (row as usize) < count).then_some(row as usize)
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
        if self.tracks.is_empty() {
            self.toast(self.tr("دوّر على أغنية أول", "Find a song first"));
            return;
        }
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
            Some(t) if self.playing => format!("{} — {} · RyM Engine REV2", t.title, t.artist),
            _ => "RyM Engine REV2".to_string(),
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
    rymplayer::arriving::use_ram(c.buffer_song_in_ram);
    rymplayer::stream::set_media_cache(c.media_cache);
    rymplayer::i18n::set_arabic(c.arabic);
    rymplayer::fx::set(c.fx());
    rymplayer::stream::use_source(c.source);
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

/// The song `by` places from `song` in a list of `len`, round its ends; none in an empty list.
fn song_after(song: usize, by: isize, len: usize) -> Option<usize> {
    (len > 0).then(|| (song as isize + by).rem_euclid(len as isize) as usize)
}

/// What is behind the glass while no song has a cover: a quiet night sky.
fn plain_picture() -> image::RgbaImage {
    image::RgbaImage::from_fn(640, 400, |x, y| {
        let t = (x + y) as f32 / 1040.0;
        let mix = |a: f32, b: f32| (a + (b - a) * t) as u8;
        image::Rgba([mix(46.0, 14.0), mix(36.0, 58.0), mix(92.0, 88.0), 255])
    })
}

/// Replaces `tracks` with `list`, keeping the currently playing track (if any) in `tracks`
/// and returning its index.
/// How wide a row of the song list is: Expressive's page is one panel, so its rows fill it.
fn list_width(expressive: bool, page_w: f32, k: f32) -> f32 {
    if expressive { (page_w - 96.0 * k).max(280.0 * k) } else { 544.0 * k }
}

/// The height of one row of Expressive's side list: `rows` of them share `room`.
fn side_step(room: f32, rows: usize, k: f32) -> f32 {
    (room / rows.max(1) as f32).clamp(30.0 * k, 48.0 * k)
}

fn hwnd_of(window: &Window) -> Option<isize> {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match window.window_handle().map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(h)) => Some(h.hwnd.get()),
        _ => None,
    }
}

/// Before the window is minimized, maximized, hidden or shown again: see `capture::let_animate`.
fn let_animate(window: &Window) {
    #[cfg(windows)]
    if let Some(h) = hwnd_of(window) {
        capture::let_animate(h);
    }
    #[cfg(not(windows))]
    let _ = window;
}

/// Where `t` is in `tracks`; added at the end when it isn't there.
fn row_of(tracks: &mut Vec<Track>, t: Track) -> usize {
    tracks.iter().position(|x| x.video_id == t.video_id).unwrap_or_else(|| {
        tracks.push(t);
        tracks.len() - 1
    })
}

/// Library matches listed for a search, at most: the network's own stay in sight under them.
const LOCAL_HITS: usize = 5;

/// Reject the network reply too, even if the user returns to the original view.
fn cancel_search(current: &mut u64, rejected: u64) -> bool {
    if *current != rejected {
        return false;
    }
    *current += 1;
    true
}

/// Before local results arrive, a text search still owns the original view and selection.
#[derive(PartialEq)]
struct SearchOrigin {
    search: u64,
    page: Page,
    shelf: Shelf,
    title: Option<String>,
    playlists: usize,
    ticket: u64,
    kb_row: Option<usize>,
    queue: Vec<usize>,
}

fn page_reply_matches(origin: Option<&SearchOrigin>, current: &SearchOrigin) -> bool {
    origin.is_some_and(|origin| origin.search == current.search && origin.page == current.page
        && origin.shelf == current.shelf && origin.title == current.title
        && origin.playlists == current.playlists)
}

/// What a waiting search saved, after the player went on by itself: brought up to date, unless the
/// user had changed something before that.
fn carried(saved: SearchOrigin, before: &SearchOrigin, after: SearchOrigin) -> SearchOrigin {
    if saved == *before { after } else { saved }
}

/// The list as a search's library matches left it, to check the network's answer against.
struct LocalShown {
    search: u64,
    page: Page,
    shelf: Shelf,
    title: String,
    ids: Vec<String>,
    /// How many of them are matches and the playing song; the queue's own rows come after.
    rows: usize,
    ticket: u64,
    queue: Vec<usize>,
}

impl LocalShown {
    /// The list on screen is still this one.
    fn listed(&self, tracks: &[Track], title: Option<&str>) -> bool {
        title == Some(self.title.as_str()) && tracks.iter().take(self.ids.len()).map(|t| &t.video_id).eq(&self.ids)
    }

    /// The user chose something since: a song, a highlighted row, or the queue.
    fn picked(&self, ticket: u64, kb_row: Option<usize>, queue: &[usize]) -> bool {
        ticket != self.ticket || kb_row.is_some() || queue != self.queue.as_slice()
    }
}

/// Puts the network's songs under the listed ones, so no row moves. Returns the row to play: the
/// first of them, unless the user has picked something meanwhile. Then the queue stays; otherwise it
/// goes, as `play_from` drops it, and its rows (past `listed`) with it.
fn add_online(tracks: &mut Vec<Track>, listed: usize, found: Vec<Track>, picked: bool) -> Option<usize> {
    if !picked {
        tracks.truncate(listed);
    }
    let rows: Vec<usize> = found.into_iter().map(|t| row_of(tracks, t)).collect();
    rows.first().copied().filter(|_| !picked)
}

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

/// Where the queued songs are in a list that was read again; one that left it goes to its end.
fn keep_queue(tracks: &mut Vec<Track>, queued: Vec<Track>) -> Vec<usize> {
    queued
        .into_iter()
        .map(|t| {
            tracks.iter().position(|x| x.video_id == t.video_id).unwrap_or_else(|| {
                tracks.push(t);
                tracks.len() - 1
            })
        })
        .collect()
}

/// `RYM_ENGINE_TRACE=1`: timings on stderr.
fn trace(s: std::fmt::Arguments) {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *ON.get_or_init(|| std::env::var_os("RYM_ENGINE_TRACE").is_some()) {
        eprintln!("{s}");
    }
}

fn main() {
    // The engine ships without Python tools: nothing here runs yt-dlp, ytmusicapi or pip.
    rymplayer::no_python();
    // What the last update put aside.
    rymplayer::updates::clean_old();
    // A sign-in that never ended (the computer went off meanwhile) leaves its Google session on disk.
    rymplayer::login::clean_leftovers();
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
    let config = rymplayer::config::Config::load();
    apply_settings(&config);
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
            eprintln!("{path}: {e}; RyM's plain background in its place");
            plain_picture()
        })
    } else if let Some(cached) = tracks.get(song0).and_then(load_cached_cover) {
        cached
    } else {
        let path = r"C:\Windows\Web\Wallpaper\ThemeA\img20.jpg";
        image::open(path).map(|i| i.to_rgba8()).unwrap_or_else(|_| plain_picture())
    };
    let audio = rymplayer::audio::Audio::new().map_err(|e| eprintln!("no sound: {e}")).ok();
    // RyM's own sound: its last volume, speed and EQ.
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
        refreshing: false,
        gpu: None,
        pattern_of: None,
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
        searches: 0,
        page_requests: 0,
        page_origin: None,
        shelf_pending: false,
        page_interrupted_shelf: false,
        search_origin: None,
        local_shown: None,
        style: 0,
        disp: DISP0,
        clear: CLEAR0,
        #[cfg(target_os = "linux")]
        hypr_sent: None,
        saved: String::new(),
        page: Page::Songs,
        page_in: Spring::default(),
        list_in: ENTRANCE,
        theme_moved: false,
        config_moved: false,
        content_off: [0.0, 0.0],
        page_rect: [0.0; 4],
        thumbs_asked: Default::default(),
        thumbs_retry: Default::default(),
        thumbs_failures: Default::default(),
        cover_task: None,
        window_size: [1100.0, 720.0],
        media: None,
        media_told: None,
        wake: None,
        accesskit: None,
        taskbar: None,
        // Only Windows can blur what is behind a window: elsewhere the desktop would show raw.
        desktop_glass: cfg!(any(windows, target_os = "linux")),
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
        updating: false,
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
        settings_tab: 0,
        settings_spoken: Vec::new(),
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
        perf: more::Perf::default(),
        reset_asked: None,
        queue: Vec::new(),
        menu: None,
        loose: None,
        right_click: false,
        history: None,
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
    // Signed in but nothing kept (signed out and in before this was read): ask the account.
    if app.liked_tracks.is_empty() {
        app.fetch_likes();
    }
    // A crash report from last time is waiting: say so once, the report itself is kept.
    if rymplayer::crash::pending().is_some() {
        let msg = app.tr("RyM Engine سكّر فجأة آخر مرة، انحفظ تقرير بالمجلد", "RyM Engine closed unexpectedly last time; a report was saved").to_string();
        app.toast(msg);
    }
    // shortcut: looks on every open; RyM's 12-hour mark isn't written, or RyM would skip its own look.
    if app.config.auto_update_check {
        app.check_updates();
    }
    app.start_phone();
    app.set_page(Page::Home);
    watch_theme(app.tx.clone(), el.create_proxy());
    el.run_app(&mut app).unwrap();
}

#[cfg(test)]
mod tests;
