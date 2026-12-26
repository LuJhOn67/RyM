//! RyM Slint: the window app drawn with Slint (ui/app.slint), on the shared core: the same
//! account, queue, Up next (RaM points), lyrics, likes, sound settings and session as the
//! other apps. The window holds what it shows; this side keeps the state, starts the work on a
//! tokio runtime, and puts the answers back on the window's thread (`post` -> `handle`).

#![cfg_attr(windows, windows_subsystem = "windows")]

slint::include_modules!();

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use rymplayer::api::{Account, Api, LIKED_ID, Link, More, Paged, Playlist, Suggestion, Track};
use rymplayer::audio::Audio;
use rymplayer::player_core as core;
use rymplayer::config::Config;
use rymplayer::i18n::{count, iso, tr, tr_any};
use rymplayer::likes::Likes;
use rymplayer::lyrics::Lyrics;
use rymplayer::queue::Queue;
use rymplayer::{feed, fmt_time, login, parse_duration, stream};
use slint::{ComponentHandle, Image, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, SharedString, VecModel};

mod covers;
mod screen;
mod settings;
mod browse;
mod lists;
mod playback;
mod preview_focus;
mod lyric_cards;
mod media;
mod answers;
mod layout_check;
#[cfg(windows)]
mod desktop;
use covers::*;
use screen::*;
use settings::*;
use browse::*;
use lists::*;
use playback::*;
use preview_focus::*;
use lyric_cards::*;
use media::*;
use answers::*;
use layout_check::*;

#[cfg_attr(not(windows), allow(dead_code))]
const MINI_TITLE: &str = "RyM mini player";
/// Covers asked for at these sizes (pixels): rows, cards, and the big one.
const ROW_PX: u32 = 120;
const CARD_PX: u32 = 200;
/// The playing song's big cover (drawn at 506 px; twice that stays sharp on 150-200% screens).
const ART_PX: u32 = 1200;
/// Covers kept in memory, at most (the oldest go first; each up to about 160 KB).
const COVERS_KEPT: usize = 250;
/// Covers kept with "Use less RAM".
const COVERS_KEPT_LOW: usize = 80;
/// Up next rows on the window, at most.
const QUEUE_SHOWN: usize = 60;

enum Ev {
    /// The folder picked in the system's folder window (None: closed without one).
    FolderPicked(Option<std::path::PathBuf>),
    /// Settings > App icon: the picture picked (None: closed without one).
    IconPicked(Option<std::path::PathBuf>),
    Auth(bool, anyhow::Result<Api>),
    Account(anyhow::Result<Account>),
    /// The account's RyM Link key (its private playlist).
    LinkKey(anyhow::Result<String>),
    Avatar(anyhow::Result<Vec<u8>>),
    Home(anyhow::Result<feed::Refreshed>),
    HomeMore(anyhow::Result<Paged>),
    Playlists(anyhow::Result<Vec<Playlist>>),
    Liked(anyhow::Result<Vec<Track>>),
    List(u64, anyhow::Result<Vec<Track>>),
    ListPaged(u64, anyhow::Result<Paged>),
    ListMore(u64, anyhow::Result<Paged>),
    Search(u64, anyhow::Result<Paged>),
    Suggestions(String, anyhow::Result<Vec<Suggestion>>),
    Cover(String, Option<(u32, u32, Vec<u8>)>),
    /// The playing song's big cover and its blurred copy.
    Art(String, Option<Art>),
    Fetched(u64, anyhow::Result<stream::Playable>),
    Lyrics(String, Option<Lyrics>),
    Translated(String, String, Vec<String>),
    Radio(anyhow::Result<Vec<Track>>),
    /// Three skips in a row: a new direction's seed and its radio (see `player_core::SkipStreak`).
    NewDirection(anyhow::Result<(Track, Vec<Track>)>),
    /// An album, playlist or mix's songs, to play (0), play next (1) or add to the queue (2).
    LinkSongs(u8, String, anyhow::Result<Vec<Track>>),
    /// "Play in RyM": a link handed over by another copy (see `open_incoming`).
    Incoming(String),
    /// The songs of a link from outside, to play now (picked by hand).
    Handed(anyhow::Result<Vec<Track>>),
    Similar(String, anyhow::Result<Vec<Track>>),
    SameArtist(String, anyhow::Result<Vec<Track>>),
    ArtistFound(String, anyhow::Result<Option<String>>),
    Rated(String, bool, anyhow::Result<()>),
    Downloaded(anyhow::Result<PathBuf>),
    Update(anyhow::Result<Option<rymplayer::updates::Release>>, bool),
    Installed(anyhow::Result<PathBuf>),
    MediaKey(souvlaki::MediaControlEvent),
    /// The plugin store's list.
    Store(anyhow::Result<Vec<rymplayer::plugins::Plugin>>),
    /// A video's picture and sound links (video plugin), and a song's direct link for VLC.
    VideoLinks(Track, anyhow::Result<(String, Option<String>)>),
    /// The sign-in renewed in the background: the same account with its fresh cookie.
    Renewed(Api),
    /// After a search's results: its match from all of YouTube, to go first (None: nothing).
    YouTubeHit(u64, Option<Track>),
    InVlc(u64, anyhow::Result<(String, Vec<(String, String)>)>),
    /// Up next saved as a playlist (what to say), a song added to one.
    SavedQueue(anyhow::Result<String>),
    AddedTo(String, anyhow::Result<()>),
    /// The account's history (Recently played, kept in step with the phone).
    History(anyhow::Result<Vec<Track>>),
    ResultsMore(u64, anyhow::Result<Paged>),
    /// The tray icon was clicked (show the window), or one of its menu's items picked.
    TrayShow,
    TrayMenu(String),
    /// Every source's lyrics for a song (the source pills).
    Sources(String, Vec<Lyrics>),
    /// Romaji for a song's lyrics (the lyrics' source, the lines).
    Romaji(String, String, Vec<String>),
    YtDlp(anyhow::Result<String>),
    /// "Update parsers" finished: what happened.
    Parsers(String),
    /// The PO Token helper's install finished: what happened.
    Bgutil(String),
    /// RyM AI: the test's answer; Up next in the AI's order (for the song it was asked for).
    AiTested(String),
    AiTaste(String),
    /// The provider's models, for the settings' list.
    AiModels(anyhow::Result<Vec<String>>),
    AiOrder(String, anyhow::Result<Vec<String>>),
    /// What ytmusicapi is (version, or why it isn't working).
    ParsersStatus(String),
    LastFmToken(anyhow::Result<(String, String)>),
    LastFmSession(anyhow::Result<(String, String)>),
    Batch(stream::Batch),
    /// A phone took the music (Seamless Music the other way): pause here.
    LinkPause,
    Peer(rymplayer::link::Announce, std::net::IpAddr),
    /// The phone's remote: an action and its value.
    Remote(String, f32),
    /// SponsorBlock's non-music parts of the song asked for (by its request id).
    Segments(String, rymplayer::sponsorblock::Segments),
    /// What yt-dlp, ejs and Node are (the settings' line).
    YtDlpStatus(String),
    TookOver(String, anyhow::Result<rymplayer::link::State>),
    /// Mix Tastes: the phone's top songs.
    Blended(anyhow::Result<Vec<Track>>),
    /// Preview Drop: the song's sound and where its best part starts.
    Preview(u64, String, anyhow::Result<stream::Playable>, f32),
    /// The focus timer's music (calm Lo-Fi).
    FocusSongs(anyhow::Result<Vec<Track>>),
    /// A RaM points file picked to add (None: closed without one).
    PointsFile(Option<std::path::PathBuf>),
    /// RyM huB: the member's key (linked) or why not.
    HubLinked(anyhow::Result<String>),
    /// A search that named an artist: the search, the artist's name and channel.
    ArtistSearch(u64, String, String),
    /// AutoEq: the headphones found and their 5 band gains.
    AutoEq(anyhow::Result<(String, [f32; 5])>),
    /// Road Radio with nothing learned yet: a road-trip song to start from.
    RoadSongs(anyhow::Result<Vec<Track>>),
    /// "Clear cache" finished: the bytes freed.
    CacheCleared(u64),
    Done,
}

type Pixels = (u32, u32, Vec<u8>);
type Art = (Pixels, Pixels);

/// The window's lists, kept so a row can change without building the list again.
struct Models {
    queue: Rc<VecModel<Song>>,
    similar: Rc<VecModel<Card>>,
    /// RyM Expressive's Home: the songs played lately, as pills.
    jump: Rc<VecModel<Card>>,
    same: Rc<VecModel<Card>>,
    home: Rc<VecModel<Shelf>>,
    home_cards: Vec<Rc<VecModel<Card>>>,
    list: Rc<VecModel<Song>>,
    /// The rows of `list` the window makes (from `list_first`).
    list_view: Rc<VecModel<Song>>,
    results: Rc<VecModel<Song>>,
    playlists: Rc<VecModel<Card>>,
    suggestions: Rc<VecModel<Suggest>>,
    lyrics: Rc<VecModel<LyricLine>>,
    settings: Rc<VecModel<Setting>>,
}

struct State {
    ui: slint::Weak<AppWindow>,
    m: Models,
    api: Option<Api>,
    config: Config,
    account: Option<Account>,
    audio: Option<Audio>,
    q: Queue,
    /// Songs played this session (Up next leaves them out).
    played: HashSet<String>,
    request_id: u64,
    loading: bool,
    ended_for: u64,
    crossfade_next: bool,
    /// Gapless: the next song was loaded to start on the frame this one ends.
    gapless_next: bool,
    /// SponsorBlock, Last.fm and Seamless Music's rules (shared with GTK and the terminal).
    non_music: core::NonMusic,
    scrobbler: core::Scrobbler,
    peers: core::PeerWatch,
    streak: core::SkipStreak,
    device_eq: core::DeviceEq,
    /// Headphones or Bluetooth connected with nothing playing (asks what to play).
    output_watch: core::OutputWatch,
    /// The focus timer (Pomodoro).
    focus: core::Focus,
    /// Preview Drop: the song (its key), its own player, since when; the main music paused for it.
    preview: Option<(String, Audio, Instant)>,
    preview_req: u64,
    preview_paused: bool,
    /// Lyric cards: the lines picked (up to 3).
    picked: Vec<usize>,
    /// The song last shared in RyM huB.
    shared: String,
    /// The screen saver opened the lyrics stage (it closes it on the next key or mouse move).
    saver_on: bool,
    /// The liked songs: the whole list at the start and once a day, else the first page.
    likes_reading: rymplayer::likes::Reading,
    /// yt-dlp, ejs and Node as found (the settings).
    ytdlp_status: String,
    crossfade_for: u64,
    resume_at: Option<(String, f32)>,
    radio_pending: bool,
    /// The next song was picked by hand (RaM points: its minus points go).
    user_pick: bool,
    /// The songs whose links were last looked up ahead of a press.
    looked_ahead: Vec<String>,
    /// Liquid Aurora: the loudest bass lately (the pulse is against it).
    bass_peak: f32,
    /// The phone of this account heard last (its address, port and the account's key): Mix Tastes.
    last_phone: Option<(std::net::IpAddr, u16, String)>,
    /// "Reset all points" pressed once (a second press within 5 s resets).
    reset_asked: Option<Instant>,
    /// What the yes/no question is about ("ram-weekly").
    confirm_for: String,
    /// When the scheduled points reset was last looked at.
    reset_checked: Option<Instant>,
    /// The animations' clock: its timer (running only while something animates), its frame
    /// interval, when it started; frames counted and their average time (the badge).
    clock_timer: slint::Timer,
    clock_every: Option<Duration>,
    clock_start: Instant,
    frames: u32,
    frame_ms: f32,
    last_frame: Option<Instant>,
    perf_at: Instant,
    /// Battery saver or a low battery, looked at every 30 s.
    saving: bool,
    saving_at: Option<Instant>,
    /// Rain or ash: every particle as x, y, vx, vy, life (−1 a drop, > 0 a droplet's seconds
    /// left, 0 free), in one array made once; the window's size it was made for; the path text
    /// (kept, cleared and refilled each frame); the bass now.
    rain: Vec<f32>,
    rain_size: (f32, f32),
    rain_path: String,
    rain_time: f32,
    bass_now: f32,
    /// The pulse (Liquid Aurora, the heartbeat) and the needles: what the sound says now, and what
    /// the window shows, eased toward it on the animations' clock (a Slint animation on them
    /// redrew the whole window at the screen's own rate, past the frame rate chosen).
    energy_to: f32,
    energy: f32,
    vu_to: (f32, f32),
    vu: (f32, f32),
    repeat_one: bool,
    /// Repeat all: at the end of the list it starts over.
    repeat_all: bool,
    lyrics: Option<Lyrics>,
    liked: Likes,
    liked_tracks: Vec<Track>,
    playlists: Vec<Playlist>,
    /// Home: its items (songs, and playlists / albums / mixes to open), grouped into shelves.
    home: Vec<Track>,
    /// RyM Expressive's "Jump back in" pills: the songs played lately.
    jump: Vec<Track>,
    home_shelves: Vec<Vec<usize>>,
    home_more: Option<More>,
    home_loading: bool,
    loading_more: bool,
    /// The list page (a playlist, liked songs, an artist, history) and where it goes on.
    list: Vec<Track>,
    /// The list page's first row made (see `list_window`).
    list_first: usize,
    list_more: Option<More>,
    list_id: u64,
    results: Vec<Track>,
    search_id: u64,
    suggestions: Vec<Suggestion>,
    suggest_for: Option<String>,
    suggest_timer: slint::Timer,
    /// Similar songs and the artist's songs, and the song / artist they're for.
    similar: Vec<Track>,
    similar_for: String,
    same: Vec<Track>,
    same_for: String,
    covers: HashMap<String, Image>,
    cover_order: VecDeque<String>,
    requested: HashSet<String>,
    /// Covers came in and the rows get them on the next fill (one fill for a batch).
    fill_due: bool,
    art_for: String,
    toast_id: u64,
    /// Songs taken out of the queue, the last first out (Undo puts them back).
    removed: Vec<rymplayer::queue::Removed>,
    /// Settings > Shortcuts: the action whose new key the next key press is.
    key_for: Option<&'static str>,
    last_prev: Instant,
    listened_at: Instant,
    stats_written: Instant,
    session_key: Option<(String, u32, u32, usize)>,
    discord_sent: Option<(String, bool, f32, Instant)>,
    /// What the window shows now (playing, second, length, sung line): told only on a change.
    shown: (bool, u32, u32, i32),
    mini: Option<MiniWindow>,
    media: Option<souvlaki::MediaControls>,
    media_sent: Option<(String, bool)>,
    /// The floating lyrics, and what they show; the share picture's window.
    float: Option<FloatWindow>,
    /// The desktop widget, and the songs it shows (to set them only when they change).
    desk: Option<DeskWindow>,
    desk_shown: String,
    float_shown: (String, String),
    share: Option<ShareWindow>,
    /// Sleep timer: when the music stops (or at the end of the song).
    sleep: Option<Sleep>,
    /// Every source's lyrics for the playing song, once looked up (the source pills).
    alt_lyrics: Option<(String, Vec<Lyrics>)>,
    sources_for: String,
    /// Romaji by song.
    romaji: HashMap<String, Vec<String>>,
    /// Last.fm: the token while connecting.
    lastfm_token: Option<String>,
    /// What this computer plays, for the phones.
    link: std::sync::Arc<std::sync::Mutex<rymplayer::link::Playing>>,
    /// The visualizer: its loudest lately, and whether the window shows the moving wave.
    wave_peak: f32,
    wave_live: bool,
    /// What the last yt-dlp update and update check said (shown in the settings).
    ytdlp_text: String,
    /// "Update parsers": what it's doing or did, and what's installed (ytmusicapi).
    parsers_text: String,
    parsers_status: String,
    /// The PO Token helper's install: what it's doing or did.
    bgutil_text: String,
    /// RyM AI's last test, for the settings.
    ai_text: String,
    /// "Describe my taste": the AI's words, or what "Correct it" changed.
    taste_text: String,
    /// The provider's models (read the first time the list is stepped through).
    ai_models: Vec<String>,
    /// RyM AI: Up next wants putting in order (asked once the song has played 25 seconds), and
    /// the songs it already ordered (not asked again until few of them are left).
    ai_order_due: bool,
    ai_ordered: HashSet<String>,
    update_text: String,
    /// The plugin store's list once loaded.
    store: Vec<rymplayer::plugins::Plugin>,
    /// Where the search results go on.
    results_more: Option<More>,
    /// The search's rows shown (indices into `results`) under the chosen filter: all, songs, videos.
    results_shown: Vec<usize>,
    results_filter: i32,
    /// A link from outside that came before the sign-in was ready: opened once it is.
    pending_link: Option<String>,
    /// Seamless Music, asked first: the phone waiting for an answer (address, port, key, name).
    peer_pending: Option<(std::net::IpAddr, u16, String, String)>,
    /// What the text box question is for ("save-queue", "link").
    prompt_for: String,
    /// VLC playing a song or a video.
    vlc: Option<std::process::Child>,
    /// The title bar follows Windows' dark / light setting (what it was last set to).
    title_dark: Option<bool>,
    /// The icon next to the clock (while RyM runs in the background, its window hidden).
    tray: Option<TrayHandle>,
    /// Likes made on the phone come in every few minutes.
    likes_timer: slint::Timer,
}

type Shared = Rc<RefCell<State>>;

#[derive(Clone, Copy, PartialEq)]
enum Sleep {
    At(Instant),
    EndOfSong,
}

/// The layouts to pick from, with their number in the window (Theme.index) and the settings.
const THEMES: [(&str, usize); 6] = [("RyM Dusk", 0), ("RyM Noir", 3), ("RyM Flow", 4), ("RyM Top", 5), ("RyM Side", 6), ("RyM Expressive", 7)];

/// RyM Expressive: its Material colors made from `seed` (the playing cover's color).
fn expressive_colors<'a>(theme: &Theme<'a>, seed: slint::Color, light: bool) {
    let rgb = (seed.red() as u32) << 16 | (seed.green() as u32) << 8 | seed.blue() as u32;
    let r = rymplayer::material::scheme(rgb, !light);
    let c = |v: u32| slint::Color::from_rgb_u8((v >> 16) as u8, (v >> 8) as u8, v as u8);
    theme.set_m_dark(!light);
    theme.set_m_primary(c(r.primary));
    theme.set_m_on_primary(c(r.on_primary));
    theme.set_m_primary_container(c(r.primary_container));
    theme.set_m_on_primary_container(c(r.on_primary_container));
    theme.set_m_secondary_container(c(r.secondary_container));
    theme.set_m_on_secondary_container(c(r.on_secondary_container));
    theme.set_m_tertiary_container(c(r.tertiary_container));
    theme.set_m_on_tertiary_container(c(r.on_tertiary_container));
    theme.set_m_surface(c(r.surface));
    theme.set_m_on_surface(c(r.on_surface));
    theme.set_m_on_surface_variant(c(r.on_surface_variant));
    theme.set_m_surface_container(c(r.surface_container));
    theme.set_m_surface_container_high(c(r.surface_container_high));
    theme.set_m_surface_container_highest(c(r.surface_container_highest));
    theme.set_m_outline_variant(c(r.outline_variant));
}

/// A saved layout's place in [`THEMES`] (the light RyM Mist, gone, opens as Dusk; RyM Wide as Noir).
fn theme_slot(saved: usize) -> usize {
    // RyM Wide, gone, opens as RyM Noir (the same layout).
    let saved = if saved == 2 { 3 } else { saved };
    THEMES.iter().position(|t| t.1 == saved).unwrap_or(0)
}
const SLEEP_CHOICES: [u32; 7] = [0, 15, 30, 45, 60, 90, u32::MAX];

thread_local! {
    static STATE: RefCell<Option<Shared>> = const { RefCell::new(None) };
    /// The window is in front (focused) and shown (not minimized or covered), from winit.
    static WINDOW_UP: std::cell::Cell<(bool, bool)> = const { std::cell::Cell::new((true, false)) };
    /// The window is hidden in the tray (RyM plays on in the background).
    static IN_TRAY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Nobody sees the window: hidden in the tray, minimized, or covered. Then every effect stops and
/// the window isn't told the position, the lyrics or the levels (the sound and the small windows
/// go on); it's all brought up to date when the window comes back.
fn unseen(ui: Option<&AppWindow>) -> bool {
    WINDOW_UP.with(|w| w.get().1) || IN_TRAY.with(|t| t.get()) || ui.is_some_and(|ui| ui.window().is_minimized())
}

fn runtime() -> &'static tokio::runtime::Runtime {
    static RT: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RT.get_or_init(|| tokio::runtime::Builder::new_multi_thread().worker_threads(4).enable_all().build().expect("tokio"))
}

/// Starts `task` in the background; its answer is handled on the window's thread.
fn post(task: impl Future<Output = Ev> + Send + 'static) {
    runtime().spawn(async move {
        send(task.await);
    });
}

/// The answer's name, for the slow-step log (which answer held the window).
fn ev_name(ev: &Ev) -> &'static str {
    match ev {
        Ev::FolderPicked { .. } => "FolderPicked",
        Ev::IconPicked { .. } => "IconPicked",
        Ev::Auth { .. } => "Auth",
        Ev::Account { .. } => "Account",
        Ev::LinkKey { .. } => "LinkKey",
        Ev::Avatar { .. } => "Avatar",
        Ev::Home { .. } => "Home",
        Ev::HomeMore { .. } => "HomeMore",
        Ev::Playlists { .. } => "Playlists",
        Ev::Liked { .. } => "Liked",
        Ev::List { .. } => "List",
        Ev::ListPaged { .. } => "ListPaged",
        Ev::ListMore { .. } => "ListMore",
        Ev::Search { .. } => "Search",
        Ev::Suggestions { .. } => "Suggestions",
        Ev::Cover { .. } => "Cover",
        Ev::Art { .. } => "Art",
        Ev::Fetched { .. } => "Fetched",
        Ev::Lyrics { .. } => "Lyrics",
        Ev::Translated { .. } => "Translated",
        Ev::Radio { .. } => "Radio",
        Ev::NewDirection { .. } => "NewDirection",
        Ev::LinkSongs { .. } => "LinkSongs",
        Ev::Incoming { .. } => "Incoming",
        Ev::Handed { .. } => "Handed",
        Ev::Similar { .. } => "Similar",
        Ev::SameArtist { .. } => "SameArtist",
        Ev::ArtistFound { .. } => "ArtistFound",
        Ev::Rated { .. } => "Rated",
        Ev::Downloaded { .. } => "Downloaded",
        Ev::Update { .. } => "Update",
        Ev::Installed { .. } => "Installed",
        Ev::MediaKey { .. } => "MediaKey",
        Ev::Store { .. } => "Store",
        Ev::VideoLinks { .. } => "VideoLinks",
        Ev::Renewed { .. } => "Renewed",
        Ev::YouTubeHit { .. } => "YouTubeHit",
        Ev::InVlc { .. } => "InVlc",
        Ev::SavedQueue { .. } => "SavedQueue",
        Ev::AddedTo { .. } => "AddedTo",
        Ev::History { .. } => "History",
        Ev::ResultsMore { .. } => "ResultsMore",
        Ev::TrayShow => "TrayShow",
        Ev::TrayMenu { .. } => "TrayMenu",
        Ev::Sources { .. } => "Sources",
        Ev::Romaji { .. } => "Romaji",
        Ev::YtDlp { .. } => "YtDlp",
        Ev::Parsers { .. } => "Parsers",
        Ev::Bgutil { .. } => "Bgutil",
        Ev::AiTested { .. } => "AiTested",
        Ev::AiTaste { .. } => "AiTaste",
        Ev::AiModels { .. } => "AiModels",
        Ev::AiOrder { .. } => "AiOrder",
        Ev::ParsersStatus { .. } => "ParsersStatus",
        Ev::LastFmToken { .. } => "LastFmToken",
        Ev::LastFmSession { .. } => "LastFmSession",
        Ev::Batch { .. } => "Batch",
        Ev::LinkPause => "LinkPause",
        Ev::Peer { .. } => "Peer",
        Ev::Remote { .. } => "Remote",
        Ev::Segments { .. } => "Segments",
        Ev::YtDlpStatus { .. } => "YtDlpStatus",
        Ev::TookOver { .. } => "TookOver",
        Ev::Blended { .. } => "Blended",
        Ev::Preview { .. } => "Preview",
        Ev::FocusSongs { .. } => "FocusSongs",
        Ev::PointsFile { .. } => "PointsFile",
        Ev::HubLinked { .. } => "HubLinked",
        Ev::ArtistSearch { .. } => "ArtistSearch",
        Ev::AutoEq { .. } => "AutoEq",
        Ev::RoadSongs { .. } => "RoadSongs",
        Ev::CacheCleared { .. } => "CacheCleared",
        Ev::Done => "Done",
    }
}

/// Hands an answer from another thread to the window's thread.
fn send(ev: Ev) {
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(st) = STATE.with(|s| s.borrow().clone()) {
            let at = Instant::now();
            let name = ev_name(&ev);
            handle(&st, ev);
            slow(name, at);
        }
    });
}

fn log(line: &str) {
    use std::io::Write;
    let path = rymplayer::data_dir().join("rym-slint.log");
    let fresh = std::fs::metadata(&path).map(|m| m.len() > 200_000).unwrap_or(false);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(!fresh).write(true).truncate(fresh).open(&path) {
        let _ = writeln!(f, "{} {line}", rymplayer::updates::now());
    }
}

fn main() {
    // The tray takes muda's one menu-event handler (the first set wins), so Slint's native
    // right-click menus never got their picks: Slint draws those menus itself instead.
    // SAFETY: no other thread runs yet.
    unsafe { std::env::set_var("SLINT_NO_MUDA", "1") };
    std::panic::set_hook(Box::new(|info| {
        let at = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        let msg = info.payload().downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| info.payload().downcast_ref::<String>().cloned()).unwrap_or_default();
        let thread = std::thread::current();
        log(&format!("CRASH at {at} (thread {}): {msg}", thread.name().unwrap_or("unnamed")));
        rymplayer::crash::record("RyM Slint", &at, &msg);
    }));
    if std::env::args().any(|a| a == "--login") {
        login::run();
    }
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--render") {
        // A picture of the window with sample songs (no window opens): the layout's check.
        let out = args.get(i + 1).cloned().unwrap_or_else(|| "rym-slint.png".into());
        let page = args.get(i + 3).and_then(|p| p.parse().ok()).unwrap_or(0);
        let theme = args.get(i + 2).map_or(0, |t| match t.as_str() { "wide" => 2, "noir" => 3, "flow" => 4, "top" => 5, "side" => 6, "expressive" => 7, _ => 0 });
        render_sample(&out, page, theme);
        return;
    }
    // "Play in RyM": a link on the command line (a rym:// link from the browser too) goes to the
    // RyM already open, which plays it; this copy then quits.
    let incoming = args.iter().skip(1).find(|a| rymplayer::links::is_incoming(a)).cloned();
    if let Some(link) = &incoming
        && rymplayer::link::hand_over(link)
    {
        return;
    }
    rymplayer::updates::clean_old();
    rymplayer::login::clean_leftovers();
    // Linux: the Japanese and dot-digit fonts that come with RyM (beside it or in its AppImage).
    rymplayer::fonts::add_bundled();
    let config = Config::load();
    rymplayer::i18n::set_arabic(config.arabic);
    rymplayer::fx::set(config.fx());
    stream::use_source(config.source);
    rymplayer::ytmusicapi::use_engine(rymplayer::ytmusicapi::Engine::from_index(config.music_engine));
    rymplayer::ram_points::set_discovery(config.discovery);
    rymplayer::ytmusicapi::use_language(config.arabic);
    stream::prefer_lossless(config.prefer_lossless);
    stream::download_best(config.download_best);
    stream::download_parallel(config.download_connections, config.download_piece_mb);

    // Skia draws text sharper than the default renderer; the default stays if Skia can't start.
    // Linux: Skia on OpenGL (every driver has it, and Mesa draws it on the processor where there's
    // no graphics card, as in a virtual machine). Skia's own pick went to Vulkan first and printed
    // errors once per window where there's none. RYM_RENDERER picks another one by hand.
    // "Use less RAM": Skia on the processor (the same sharp text, no graphics driver memory).
    // Windows' glass (`--glass mica|acrylic` tries it for one run).
    let glass = match args.iter().position(|a| a == "--glass").and_then(|i| args.get(i + 1)).map(String::as_str) {
        Some("mica") => 1,
        Some("acrylic") => 2,
        _ => config.window_glass,
    };
    // "Use less RAM" draws on the processor, which Windows shows without its alpha (black).
    let glass = if cfg!(windows) && config.low_ram { 0 } else { glass };
    // Windows' glass shows only through a see-through window, which Slint makes only on macOS, and
    // only Skia's OpenGL surface keeps its alpha there (Direct3D through wgpu draws it opaque).
    // Full Liquid Glass puts Acrylic under the window by itself (see `apply_glass`).
    let see_through = cfg!(windows) && !config.low_ram && (glass > 0 || config.liquid_glass >= 2);
    let wanted = std::env::var("RYM_RENDERER").unwrap_or_else(|_| {
        if config.low_ram {
            "skia-software".into()
        } else if cfg!(target_os = "linux") || see_through {
            "skia-opengl".into()
        } else {
            "skia".into()
        }
    });
    let select = |name: String| {
        let b = slint::BackendSelector::new().renderer_name(name);
        if see_through { b.with_winit_window_attributes_hook(|a| a.with_transparent(true)) } else { b }.select()
    };
    if let Err(e) = select(wanted.clone()) {
        log(&format!("{wanted} renderer not available: {e}"));
        if wanted != "skia"
            && let Err(e) = select("skia".into())
        {
            log(&format!("skia renderer not available: {e}"));
        }
    }
    let ui = AppWindow::new().expect("window");
    {
        // Animations stop while the window isn't in front or is minimized / covered.
        use slint::winit_030::{EventResult, WinitWindowAccessor, winit::event::{ElementState, MouseButton, TouchPhase, WindowEvent}};
        let weak = ui.as_weak();
        ui.window().on_winit_window_event(move |w, ev| {
            // Liquid Glass's light follows the pointer, even over the buttons (they'd take Slint's own events).
            let to = |x: f64, y: f64| {
                let k = w.scale_factor() as f64;
                if let Some(ui) = weak.upgrade() {
                    ui.global::<App>().set_pointer_x((x / k) as f32);
                    ui.global::<App>().set_pointer_y((y / k) as f32);
                }
            };
            let press = |d: bool| {
                if let Some(ui) = weak.upgrade() {
                    ui.global::<App>().set_pointer_down(d);
                }
            };
            match ev {
                WindowEvent::CursorMoved { position, .. } => to(position.x, position.y),
                WindowEvent::CursorLeft { .. } => to(-9999.0, -9999.0),
                WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => press(*state == ElementState::Pressed),
                WindowEvent::Touch(t) => {
                    let on = matches!(t.phase, TouchPhase::Started | TouchPhase::Moved);
                    if on { to(t.location.x, t.location.y) } else { to(-9999.0, -9999.0) }
                    press(on);
                }
                WindowEvent::Focused(f) => WINDOW_UP.with(|w| w.set((*f, w.get().1))),
                WindowEvent::Occluded(o) => WINDOW_UP.with(|w| w.set((w.get().0, *o))),
                _ => {}
            }
            EventResult::Propagate
        });
    }
    let st = build(&ui, config);
    STATE.with(|s| *s.borrow_mut() = Some(st.clone()));
    // The likes kept from last time: the hearts show at once (the account is read when signed in).
    {
        let (tracks, pending) = rymplayer::likes::load();
        let mut s = st.borrow_mut();
        s.liked.restore(tracks.iter().map(|t| t.video_id.clone()), &pending);
        s.liked_tracks = tracks;
    }
    start(&st);
    // A check of the quit path: quits by itself after so many seconds.
    if let Some(secs) = args.iter().position(|a| a == "--quit-after").and_then(|i| args.get(i + 1)).and_then(|s| s.parse::<u64>().ok()) {
        let st = st.clone();
        slint::Timer::single_shot(Duration::from_secs(secs), move || quit(&st));
    }
    let files: Vec<Track> = args.iter().skip(1).map(std::path::PathBuf::from).filter(|p| p.is_file()).map(|p| rymplayer::local::track(&p)).collect();
    if !files.is_empty() {
        play_list(&st, files, 0);
    }
    rymplayer::link::take_handed_links(|link| send(Ev::Incoming(link)));
    std::thread::spawn(rymplayer::link::register_rym_links);
    if let Some(link) = incoming {
        open_incoming(&st, link);
    }
    let ticker = slint::Timer::default();
    {
        let st = st.clone();
        ticker.start(slint::TimerMode::Repeated, Duration::from_millis(100), move || tick(&st));
    }
    // The X: close, or hide to the tray and keep playing (see `close_requested`).
    {
        let st = st.clone();
        ui.window().on_close_requested(move || close_requested(&st));
    }
    // Linux: RyM's own title bar (the desktop's goes): it moves, minimizes, maximizes, closes
    // and resizes the window.
    ui.global::<App>().set_own_titlebar(cfg!(target_os = "linux") && st.borrow().config.own_titlebar);
    {
        use slint::winit_030::{WinitWindowAccessor, winit::window::ResizeDirection};
        let app = ui.global::<App>();
        let w = ui.as_weak();
        app.on_window_drag(move || {
            if let Some(ui) = w.upgrade() {
                ui.window().with_winit_window(|win| {
                    let _ = win.drag_window();
                });
            }
        });
        let w = ui.as_weak();
        app.on_window_minimize(move || {
            if let Some(ui) = w.upgrade() {
                ui.window().set_minimized(true);
            }
        });
        let w = ui.as_weak();
        app.on_window_maximize(move || {
            if let Some(ui) = w.upgrade() {
                ui.window().set_maximized(!ui.window().is_maximized());
            }
        });
        let (w, st2) = (ui.as_weak(), st.clone());
        app.on_window_close(move || {
            // The same as the desktop's X: ask, go to the tray or quit, as set.
            if matches!(close_requested(&st2), slint::CloseRequestResponse::HideWindow)
                && let Some(ui) = w.upgrade()
            {
                let _ = ui.hide();
            }
        });
        let w = ui.as_weak();
        app.on_window_resize(move |edge| {
            let dir = match edge {
                0 => ResizeDirection::North,
                1 => ResizeDirection::South,
                2 => ResizeDirection::West,
                3 => ResizeDirection::East,
                4 => ResizeDirection::NorthWest,
                5 => ResizeDirection::NorthEast,
                6 => ResizeDirection::SouthWest,
                _ => ResizeDirection::SouthEast,
            };
            if let Some(ui) = w.upgrade() {
                ui.window().with_winit_window(|win| {
                    let _ = win.drag_resize_window(dir);
                });
            }
        });
    }
    let _ = ui.show();
    // The icon picked in the settings (Freak when none): the window's, and the bars' logo. The
    // window itself is made once the event loop runs (before that the title bar's icon can't be
    // set, and it showed the .exe's own, Freak): set again a moment after it's up.
    let icon = st.borrow().config.gui_icon.clone();
    if !set_app_icon(&ui, icon.as_deref()) {
        set_app_icon(&ui, None);
    }
    {
        let st = st.clone();
        slint::Timer::single_shot(Duration::from_millis(300), move || apply_app_icon(&st));
    }
    {
        // A new month: last month's recap, once the window has settled.
        let st = st.clone();
        slint::Timer::single_shot(Duration::from_secs(4), move || month_recap(&st));
    }
    // The desktop shortcut follows the icon (when it's there; the program moved, say).
    desktop_icon(icon.as_deref(), false);
    windows_font(&ui);
    // The layouts' right panel: its width as last dragged.
    ui.global::<App>().set_panel_width(st.borrow().config.panel_width.clamp(240.0, 720.0));
    // RyM Side's library: icons only, as last time.
    ui.global::<App>().set_side_compact(st.borrow().config.side_compact);
    {
        let st = st.clone();
        ui.global::<App>().on_side_compact_changed(move |on| {
            let mut s = st.borrow_mut();
            s.config.side_compact = on;
            s.config.save();
        });
    }
    {
        let st = st.clone();
        ui.global::<App>().on_panel_resized(move |w| {
            let mut s = st.borrow_mut();
            s.config.panel_width = w.clamp(240.0, 720.0);
            s.config.save();
        });
    }
    // Where it was and how big, made to fit this screen (a 1080p laptop at 150% couldn't hold
    // the window's own size, so it looked like full screen).
    place_window(&ui, st.borrow().config.window);
    // Windows 11's glass, once the window exists (`--glass mica|acrylic` tries it for one run).
    {
        // Once the window exists (before the event loop runs, Windows' glass didn't take).
        let st = st.clone();
        slint::Timer::single_shot(Duration::from_millis(400), move || {
            if glass != st.borrow().config.window_glass {
                // `--glass` for one run.
                if let Some(ui) = st.borrow().ui.upgrade() {
                    window_glass(&ui, glass);
                }
                let (liquid, see) = (st.borrow().config.liquid_glass, st.borrow().config.see_amount.clamp(0.0, 1.0));
                if let Some(ui) = st.borrow().ui.upgrade() {
                    ui.global::<Theme>().set_liquid(liquid as i32);
                    ui.global::<Theme>().set_see_amount(see);
                }
            } else {
                apply_glass(&st);
            }
        });
    }
    start_tray(&st);
    // Runs on while the window is hidden in the tray; Quit ends it.
    let _ = slint::run_event_loop_until_quit();
    save_session(&st);
    rymplayer::stats::flush();
    shut_down(st);
}

/// Closes the sound, the media keys, the tray icon and the small windows now, while their threads
/// still run. Left to the end of the process (the state lives in a thread-local), Windows has
/// already stopped those threads, and the sound player waiting for its own panicked ("threads
/// should not terminate unexpectedly") on every quit.
fn shut_down(st: Shared) {
    STATE.with(|s| s.borrow_mut().take());
    if let Ok(mut s) = st.try_borrow_mut() {
        if let Some(a) = s.audio.as_mut() {
            a.stop();
        }
        s.audio = None;
        s.media = None;
        s.tray = None;
        s.mini = None;
        s.float = None;
    }
    drop(st);
}

fn models() -> Models {
    Models {
        queue: Rc::new(VecModel::default()),
        similar: Rc::new(VecModel::default()),
        jump: Rc::new(VecModel::default()),
        same: Rc::new(VecModel::default()),
        home: Rc::new(VecModel::default()),
        home_cards: Vec::new(),
        list: Rc::new(VecModel::default()),
        list_view: Rc::new(VecModel::default()),
        results: Rc::new(VecModel::default()),
        playlists: Rc::new(VecModel::default()),
        suggestions: Rc::new(VecModel::default()),
        lyrics: Rc::new(VecModel::default()),
        settings: Rc::new(VecModel::default()),
    }
}

fn build(ui: &AppWindow, config: Config) -> Shared {
    let m = models();
    let app = ui.global::<App>();
    ui.global::<Theme>().set_index(THEMES[theme_slot(config.gui_theme)].1 as i32);
    ui.global::<Theme>().set_cover_accent(false);
    paint(&ui.global::<Theme>(), current_colors(&config).as_ref());
    ui.global::<Theme>().set_aurora(config.aurora);
    ui.global::<Theme>().set_pure_glass(config.pure_glass);
    ui.global::<Theme>().set_vinyl(config.vinyl);
    ui.global::<Ui>().set_calm(config.less_motion);
    ui.global::<Ui>().set_rtl(config.arabic);
    app.set_karaoke(config.karaoke);
    app.set_queue(ModelRc::from(m.queue.clone()));
    app.set_similar(ModelRc::from(m.similar.clone()));
    app.set_same_artist(ModelRc::from(m.same.clone()));
    app.set_home(ModelRc::from(m.home.clone()));
    app.set_jump(ModelRc::from(m.jump.clone()));
    app.set_list(ModelRc::from(m.list.clone()));
    app.set_list_view(ModelRc::from(m.list_view.clone()));
    app.set_results(ModelRc::from(m.results.clone()));
    app.set_playlists(ModelRc::from(m.playlists.clone()));
    app.set_suggestions(ModelRc::from(m.suggestions.clone()));
    app.set_lyrics(ModelRc::from(m.lyrics.clone()));
    app.set_settings(ModelRc::from(m.settings.clone()));
    app.set_version(rymplayer::updates::shown_version(rymplayer::VERSION).into());
    app.set_volume_max(config.volume_max.clamp(1.0, 3.0));
    app.set_lyrics_size(config.lyrics_font.clamp(14, 48) as i32);
    ui.global::<Ui>().set_zoom(config.ui_zoom.clamp(0.5, 1.5));
    ui.global::<Ui>().set_button(config.button_size.clamp(1.0, 1.4));
    app.set_wave(ModelRc::from(Rc::new(VecModel::from(wave_for("")))));
    app.on_tr(|s| tr_any(&s).into());

    let audio = Audio::new().map_err(|e| log(&format!("no audio device: {e}"))).ok();
    let session = rymplayer::session::load();
    let volume = session.as_ref().map_or(0.8, |s| s.volume).clamp(0.0, 1.0);
    if let Some(a) = &audio {
        a.set_volume(volume);
        a.set_speed(config.speed);
    }
    app.set_volume(volume);
    let st = Rc::new(RefCell::new(State {
        ui: ui.as_weak(),
        m,
        api: None,
        config,
        account: None,
        audio,
        q: Queue::default(),
        played: HashSet::new(),
        request_id: 0,
        loading: false,
        ended_for: 0,
        crossfade_next: false,
        gapless_next: false,
        non_music: Default::default(),
        scrobbler: Default::default(),
        peers: Default::default(),
        streak: Default::default(),
        device_eq: Default::default(),
        output_watch: Default::default(),
        focus: Default::default(),
        preview: None,
        preview_req: 0,
        preview_paused: false,
        picked: Vec::new(),
        shared: String::new(),
        saver_on: false,
        likes_reading: Default::default(),
        ytdlp_status: String::new(),
        crossfade_for: 0,
        resume_at: None,
        radio_pending: false,
        user_pick: false,
        looked_ahead: Vec::new(),
        bass_peak: 0.05,
        reset_asked: None,
        last_phone: None,
        confirm_for: String::new(),
        reset_checked: None,
        clock_timer: slint::Timer::default(),
        clock_every: None,
        clock_start: Instant::now(),
        frames: 0,
        frame_ms: 0.0,
        last_frame: None,
        perf_at: Instant::now(),
        saving: false,
        saving_at: None,
        rain: vec![0.0; RAIN_POOL * 5],
        rain_size: (0.0, 0.0),
        rain_path: String::with_capacity(RAIN_POOL * 32),
        rain_time: 0.0,
        bass_now: 0.0,
        energy_to: 0.0,
        energy: 0.0,
        vu_to: (0.0, 0.0),
        vu: (0.0, 0.0),
        repeat_one: false,
        repeat_all: false,
        lyrics: None,
        liked: Likes::default(),
        liked_tracks: Vec::new(),
        playlists: Vec::new(),
        home: Vec::new(),
        jump: Vec::new(),
        home_shelves: Vec::new(),
        home_more: None,
        home_loading: true,
        loading_more: false,
        list: Vec::new(),
        list_first: 0,
        list_more: None,
        list_id: 0,
        results: Vec::new(),
        search_id: 0,
        suggestions: Vec::new(),
        suggest_for: None,
        suggest_timer: slint::Timer::default(),
        similar: Vec::new(),
        similar_for: String::new(),
        same: Vec::new(),
        same_for: String::new(),
        covers: HashMap::new(),
        cover_order: VecDeque::new(),
        requested: HashSet::new(),
        fill_due: false,
        art_for: String::new(),
        toast_id: 0,
        removed: Vec::new(),
        key_for: None,
        last_prev: Instant::now() - Duration::from_secs(10),
        listened_at: Instant::now(),
        stats_written: Instant::now(),
        session_key: None,
        discord_sent: None,
        shown: (false, u32::MAX, u32::MAX, -2),
        mini: None,
        media: None,
        media_sent: None,
        likes_timer: slint::Timer::default(),
        tray: None,
        store: Vec::new(),
        results_more: None,
        results_shown: Vec::new(),
        results_filter: 0,
        pending_link: None,
        peer_pending: None,
        prompt_for: String::new(),
        vlc: None,
        title_dark: None,
        float: None,
        desk: None,
        desk_shown: String::new(),
        float_shown: (String::new(), String::new()),
        share: None,
        sleep: None,
        romaji: HashMap::new(),
        alt_lyrics: None,
        sources_for: String::new(),
        lastfm_token: None,
        link: Default::default(),
        wave_peak: 0.05,
        wave_live: false,
        ytdlp_text: String::new(),
        parsers_text: String::new(),
        parsers_status: String::new(),
        bgutil_text: String::new(),
        ai_text: String::new(),
        taste_text: String::new(),
        ai_models: Vec::new(),
        ai_order_due: false,
        ai_ordered: HashSet::new(),
        update_text: String::new(),
    }));
    if let Some(saved) = session {
        let mut s = st.borrow_mut();
        s.q = saved.queue();
        if let Some(t) = s.q.now() {
            s.resume_at = Some((t.video_id.clone(), saved.position));
        }
    }
    wire(ui, &st);
    fill_settings(&st);
    show_speed(&st);
    st
}

/// The window's buttons, to what they do.
fn wire(ui: &AppWindow, st: &Shared) {
    let app = ui.global::<App>();
    let w = |f: fn(&Shared)| {
        let st = st.clone();
        move || f(&st)
    };
    app.on_toggle_play(w(toggle_playback));
    app.on_next(w(|st| {
        log("next: button");
        skip(st)
    }));
    app.on_previous(w(previous));
    app.on_like_now(w(|st| {
        let t = st.borrow().q.now().cloned();
        if let Some(t) = t {
            toggle_like(st, &t);
        }
    }));
    app.on_repeat(w(|st| {
        let on = {
            let mut s = st.borrow_mut();
            // Off, then repeat all (for good), then this song (for good), then off.
            let (one, all) = match (s.repeat_one, s.repeat_all) {
                (false, false) => (false, true),
                (false, true) => (true, false),
                _ => (false, false),
            };
            s.repeat_one = one;
            s.repeat_all = all;
            (one, all)
        };
        with_app(st, |a| {
            a.set_repeat_one(on.0);
            a.set_repeat_all(on.1);
        });
        toast(st, if on.0 { tr("Repeat this song") } else if on.1 { tr("Repeat all") } else { tr("Repeat off") });
    }));
    app.on_refresh_home(w(refresh_home));
    app.on_more(w(load_more));
    {
        let st = st.clone();
        // Right after: it can come while the page is being made, with the state in use.
        app.on_list_scrolled(move |first| {
            let st = st.clone();
            slint::Timer::single_shot(Duration::ZERO, move || {
                let mut s = st.borrow_mut();
                let first = first.max(0) as usize;
                if s.list_first != first {
                    s.list_first = first;
                    list_covers(&mut s);
                    list_window(&s);
                }
            });
        });
    }
    app.on_play_all(w(|st| {
        let songs: Vec<Track> = st.borrow().list.iter().filter(|t| t.link.is_none()).cloned().collect();
        play_list(st, songs, 0);
    }));
    app.on_sign_in(w(sign_in));
    app.on_sign_out(w(sign_out));
    app.on_float_lyrics(w(|st| {
        let on = !st.borrow().config.lyrics_overlay;
        set_toggle(st, "float", on);
    }));
    app.on_share(w(open_share));
    app.on_share_wrapped(w(|st| {
        let recap = rymplayer::stats::recap();
        let (title, lines) = wrapped_card(&recap);
        if !title.is_empty() {
            open_share_card(st, title, lines);
        }
    }));
    app.on_preview({
        let st = st.clone();
        move |key| preview(&st, &key)
    });
    app.on_lyric_pick({
        let st = st.clone();
        move |i| lyric_pick(&st, i as usize)
    });
    app.on_lyric_unpick({
        let st = st.clone();
        move || lyric_unpick(&st)
    });
    app.on_lyric_card({
        let st = st.clone();
        move || lyric_card(&st)
    });
    app.on_phones_choice({
        let st = st.clone();
        move |what| {
            with_app(&st, |a| a.set_phones_ask(false));
            match what {
                1 => toggle_playback(&st),
                2 => road_radio(&st),
                _ => {}
            }
        }
    });
    app.on_copy_link(w(|st| {
        let now = st.borrow().q.now().cloned();
        if let Some(t) = now {
            copy_link(st, &t);
        }
    }));
    {
        let st = st.clone();
        app.on_confirm_done(move |yes| confirm_done(&st, yes));
    }
    {
        let st = st.clone();
        app.on_prompt_done(move |ok| prompt_done(&st, ok));
    }
    {
        let st = st.clone();
        app.on_peer_choice(move |yes| {
            with_app(&st, |a| a.set_peer_ask(false));
            let pending = st.borrow_mut().peer_pending.take();
            if yes && let Some((ip, port, key, device)) = pending {
                post(async move { Ev::TookOver(device, rymplayer::link::take_over(ip, port, &key).await) });
            }
        });
    }
    {
        let st = st.clone();
        app.on_close_choice(move |tray, remember| {
            with_app(&st, |a| a.set_close_ask(false));
            if remember {
                let mut s = st.borrow_mut();
                s.config.close_action = if tray { "tray" } else { "quit" }.into();
                s.config.save();
            }
            if tray {
                to_tray(&st);
            } else {
                quit(&st);
            }
        });
    }
    {
        let st = st.clone();
        app.on_set_speed(move |id| set_speed(&st, &id));
    }
    // The lyrics stage fills the screen (and gives it back when it closes).
    {
        let st = st.clone();
        app.on_fullscreen(move |on| {
            if let Some(ui) = st.borrow().ui.upgrade() {
                ui.window().set_fullscreen(on);
            }
        });
    }
    // The lyrics' timing for this song: , earlier, . later (a quarter second each).
    {
        let st = st.clone();
        app.on_lyrics_shift(move |by| {
            let Some(t) = st.borrow().q.now().cloned() else { return };
            let now = rymplayer::lyrics_offset::shift(&t.video_id, by);
            toast(&st, &format!("{}: {now:+.2} s", tr("Lyrics timing")));
        });
    }
    {
        let st = st.clone();
        app.on_undo_remove(move || undo_remove(&st));
    }
    {
        let st = st.clone();
        app.on_key(move |text, ctrl, alt, shift| on_key(&st, &text, ctrl, alt, shift));
    }
    app.on_next_theme(w(|st| {
        let next = (theme_slot(st.borrow().config.gui_theme) + 1) % THEMES.len();
        set_theme(st, next);
    }));
    app.on_open_artist(w(|st| {
        let t = st.borrow().q.now().cloned();
        if let Some(t) = t {
            go_artist(st, &t);
        }
    }));
    app.on_mini(w(|st| {
        let open = st.borrow().mini.is_some();
        show_mini(st, !open);
    }));
    {
        let st = st.clone();
        app.on_seek(move |secs| {
            if let Some(a) = &st.borrow().audio {
                a.seek(secs.max(0.0));
            }
            // Shown at once: a held arrow key steps again before the next tick.
            with_app(&st, |app| app.set_position(secs.max(0.0)));
        });
    }
    {
        // ← →: the step from the settings, back or forward, within the song.
        let st = st.clone();
        app.on_skip_by(move |dir| {
            let s = st.borrow();
            if let Some(a) = s.audio.as_ref().filter(|a| a.is_loaded()) {
                let step = s.config.seek_step as f32 * dir.signum() as f32;
                let end = a.duration().unwrap_or(f32::MAX);
                a.seek((a.position() + step).clamp(0.0, (end - 1.0).max(0.0)));
            }
        });
    }
    {
        let st = st.clone();
        app.on_set_volume(move |v| {
            let v = v.clamp(0.0, st.borrow().config.volume_max.clamp(1.0, 3.0));
            if let Some(a) = &st.borrow().audio {
                a.set_volume(v);
            }
            // This song's own volume, for next time.
            if let Some(t) = st.borrow().q.now() {
                rymplayer::song_volume::set(&t.video_id, v);
            }
            with_app(&st, |a| a.set_volume(v));
        });
    }
    {
        let st = st.clone();
        app.on_go(move |page| go(&st, page));
    }
    {
        let st = st.clone();
        app.on_play(move |key| play_key(&st, &key));
    }
    // Only on Windows: the app it sends people to has no Linux build yet.
    app.set_sunset_open(cfg!(windows));
    app.on_sunset_download(|| {
        let _ = rymplayer::updates::open_link("https://github.com/LuJhOn67/RyM/releases/latest");
    });
    {
        let st = st.clone();
        app.on_rest(move |key| {
            if let Some(t) = track_of(&st, &key) {
                look_ahead(&st, [&t]);
            }
        });
    }
    {
        let st = st.clone();
        app.on_open_card(move |key| open_card(&st, &key));
    }
    {
        let st = st.clone();
        app.on_menu(move |action, key| song_menu(&st, &action, &key));
    }
    {
        let st = st.clone();
        app.on_search(move |q| search(&st, q.to_string()));
    }
    {
        let st = st.clone();
        app.on_typed(move |q| typed(&st, q.to_string()));
    }
    {
        let st = st.clone();
        let st2 = st.clone();
        app.on_set_results_filter(move |f| {
            st2.borrow_mut().results_filter = f;
            show_songs(&st2, 'r');
            mark_playing(&st2);
        });
        app.on_pick_suggestion(move |i| {
            let text = st.borrow().suggestions.get(i as usize).map(|s| s.text.clone());
            if let Some(text) = text {
                with_app(&st, |a| a.set_query(text.clone().into()));
                search(&st, text);
            }
        });
    }
    {
        let st = st.clone();
        app.on_forget_suggestion(move |i| {
            let (token, api) = {
                let mut s = st.borrow_mut();
                let i = i as usize;
                if i >= s.suggestions.len() {
                    return;
                }
                let g = s.suggestions.remove(i);
                s.m.suggestions.remove(i);
                (g.forget, s.api.clone())
            };
            if let (Some(token), Some(api)) = (token, api) {
                post(async move {
                    let _ = api.forget_search(token).await;
                    Ev::Done
                });
            }
        });
    }
    {
        let st = st.clone();
        app.on_lyric_clicked(move |i| {
            let s = st.borrow();
            if let (Some(l), Some(a)) = (&s.lyrics, &s.audio)
                && let Some((at, _)) = l.synced.get(i as usize)
            {
                a.seek(*at);
            }
        });
    }
    {
        let st = st.clone();
        app.on_set_toggle(move |id, on| set_toggle(&st, &id, on));
    }
    {
        // The Translation button over the lyrics: the same switch as in Settings.
        let st = st.clone();
        app.on_toggle_translate(move || {
            let l = {
                let mut s = st.borrow_mut();
                s.config.lyrics_translation = !s.config.lyrics_translation;
                s.config.save();
                s.lyrics.clone()
            };
            show_lyrics(&st, l);
        });
    }
    {
        let st = st.clone();
        app.on_pick_source(move |i| {
            let picked = {
                let s = st.borrow();
                let vid = s.q.now().map(|t| t.video_id.clone()).unwrap_or_default();
                s.alt_lyrics.as_ref().filter(|(id, _)| *id == vid).and_then(|(_, list)| list.get(i as usize).cloned()).map(|l| (vid, l))
            };
            if let Some((vid, l)) = picked {
                // Kept for the song, so it comes back next time.
                rymplayer::lyrics::choose(&vid, &l);
                show_lyrics(&st, Some(l));
            }
        });
    }
    {
        let st = st.clone();
        app.on_choose(move |id, step| choose(&st, &id, step));
    }
    {
        let st = st.clone();
        app.on_set_text(move |id, text| set_text(&st, &id, &text));
    }
    {
        let st = st.clone();
        app.on_press(move |id| press(&st, &id));
    }
    {
        let st = st.clone();
        app.on_move_queue(move |key, by| {
            let Some(from) = key.strip_prefix("q:").and_then(|i| i.parse::<usize>().ok()) else { return };
            {
                let mut s = st.borrow_mut();
                let first = s.q.current.map_or(0, |c| c + 1);
                let to = (from as i64 + by as i64).clamp(first as i64, s.q.songs.len().saturating_sub(1) as i64) as usize;
                if to != from {
                    s.q.move_song(from, to);
                }
            }
            render_queue(&st);
        });
    }
    {
        let st = st.clone();
        app.on_zoom(move |z| set_zoom(&st, z));
    }
}

fn with_app(st: &Shared, f: impl FnOnce(App<'_>)) {
    let ui = st.borrow().ui.upgrade();
    if let Some(ui) = ui {
        f(ui.global::<App>());
    }
}

/// A value read from the window (None when it's gone).
fn with_app_get<T>(st: &Shared, f: impl FnOnce(App<'_>) -> T) -> Option<T> {
    let ui = st.borrow().ui.upgrade();
    ui.map(|ui| f(ui.global::<App>()))
}

fn toast(st: &Shared, text: &str) {
    let id = {
        let mut s = st.borrow_mut();
        s.toast_id += 1;
        s.toast_id
    };
    with_app(st, |a| {
        a.set_toast(text.into());
        a.set_toast_action(SharedString::new());
    });
    let st = st.clone();
    slint::Timer::single_shot(Duration::from_millis(3200), move || {
        if st.borrow().toast_id == id {
            with_app(&st, |a| {
                a.set_toast(SharedString::new());
                a.set_toast_action(SharedString::new());
            });
        }
    });
}

/// Takes song `i` out of the queue, with "Undo" on the notice (and Ctrl+Z).
fn take_from_queue(st: &Shared, i: usize, note: &'static str) {
    let taken = st.borrow_mut().q.take(i);
    let Some(r) = taken else { return };
    let title = r.song.title.clone();
    {
        let mut s = st.borrow_mut();
        s.removed.push(r);
        let n = s.removed.len();
        if n > 30 {
            s.removed.drain(..n - 30);
        }
    }
    render_queue(st);
    toast(st, &format!("{}: {}", tr(note), iso(&title)));
    with_app(st, |a| a.set_toast_action(tr("Undo").into()));
}

/// The name of a key that has no character of its own (arrows, Enter...), or None.
fn key_name(text: &str) -> Option<&'static str> {
    use slint::platform::Key;
    let c = text.chars().next()?;
    let is = |k: Key| char::from(k) == c;
    Some(if is(Key::LeftArrow) {
        "left"
    } else if is(Key::RightArrow) {
        "right"
    } else if is(Key::UpArrow) {
        "up"
    } else if is(Key::DownArrow) {
        "down"
    } else if is(Key::Return) {
        "enter"
    } else if is(Key::Tab) {
        "tab"
    } else if is(Key::Backspace) {
        "backspace"
    } else if is(Key::Delete) {
        "delete"
    } else if is(Key::Home) {
        "home"
    } else if is(Key::End) {
        "end"
    } else if is(Key::PageUp) {
        "pageup"
    } else if is(Key::PageDown) {
        "pagedown"
    } else if is(Key::Escape) {
        "escape"
    } else if is(Key::F1) {
        "f1"
    } else if is(Key::F2) {
        "f2"
    } else if is(Key::F3) {
        "f3"
    } else if is(Key::F4) {
        "f4"
    } else if is(Key::F5) {
        "f5"
    } else if is(Key::F6) {
        "f6"
    } else if is(Key::F7) {
        "f7"
    } else if is(Key::F8) {
        "f8"
    } else if is(Key::F9) {
        "f9"
    } else if is(Key::F10) {
        "f10"
    } else if is(Key::F11) {
        "f11"
    } else if is(Key::F12) {
        "f12"
    } else if [Key::Shift, Key::ShiftR, Key::Control, Key::ControlR, Key::Alt, Key::AltGr, Key::Meta, Key::MetaR].into_iter().any(is) {
        // A modifier alone: not a key yet.
        "modifier"
    } else if (c as u32) >= 0xF700 && (c as u32) <= 0xF8FF {
        "other"
    } else {
        return None;
    })
}

/// A key press: a new key being set (Settings > Shortcuts), or the shortcut it is.
fn on_key(st: &Shared, text: &str, ctrl: bool, alt: bool, shift: bool) -> bool {
    if text.is_empty() {
        return false;
    }
    let name = key_name(text);
    if matches!(name, Some("modifier")) {
        return st.borrow().key_for.is_some();
    }
    let combo = rymplayer::shortcuts::combo(ctrl, alt, shift, name.unwrap_or(text));
    // Setting a key: this press is it (Esc leaves it as it was).
    let setting = st.borrow_mut().key_for.take();
    if let Some(id) = setting {
        if name == Some("escape") {
            toast(st, tr("Shortcut unchanged"));
        } else if name == Some("other") {
            st.borrow_mut().key_for = Some(id);
            return true;
        } else {
            {
                let mut s = st.borrow_mut();
                rymplayer::shortcuts::rebind(&mut s.config.shortcuts, id, &combo);
                s.config.save();
            }
            let action = rymplayer::shortcuts::ACTIONS.iter().find(|a| a.id == id).map_or(id, |a| a.name);
            toast(st, &format!("{}: {}", tr_any(action), rymplayer::shortcuts::label(&combo)));
        }
        fill_settings(st);
        return true;
    }
    let (action, page) = {
        let s = st.borrow();
        let page = s.ui.upgrade().map_or(0, |ui| ui.global::<App>().get_page());
        (rymplayer::shortcuts::action_for(&s.config.shortcuts, &combo), page)
    };
    let Some(action) = action else {
        // F5 reads the home page and the liked songs again, unless it was bound to something.
        if combo != "f5" {
            return false;
        }
        refresh_home(st);
        go(st, 3);
        return true;
    };
    // A plain key types in the search page's box.
    if page == 1 && rymplayer::shortcuts::types(&combo) {
        return false;
    }
    let Some(ui) = st.borrow().ui.upgrade() else { return false };
    let app = ui.global::<App>();
    let zoom = ui.global::<Ui>().get_zoom();
    match action {
        "play" => app.invoke_toggle_play(),
        "next" => app.invoke_next(),
        "previous" => app.invoke_previous(),
        "back" => app.invoke_skip_by(-1),
        "forward" => app.invoke_skip_by(1),
        "vol-up" => app.invoke_set_volume((app.get_volume() + 0.05).min(app.get_volume_max())),
        "vol-down" => app.invoke_set_volume((app.get_volume() - 0.05).max(0.0)),
        "mute" => app.invoke_set_volume(if app.get_volume() > 0.01 { 0.0 } else { 0.8 }),
        "vol-max" => app.invoke_set_volume(app.get_volume_max()),
        "mini" => app.invoke_mini(),
        "search" => app.invoke_go(1),
        "home" => app.invoke_go(3),
        "now" => app.invoke_go(0),
        "library" => app.invoke_go(2),
        "stats" => app.invoke_go(6),
        "settings" => app.invoke_go(4),
        "quit" => {
            drop(ui);
            quit(st);
        }
        "like" => app.invoke_like_now(),
        "repeat" => app.invoke_repeat(),
        "lyrics" => app.set_show_lyrics(!app.get_show_lyrics()),
        "stage" => app.set_stage(!app.get_stage()),
        "lyrics-sooner" => app.invoke_lyrics_shift(0.25),
        "lyrics-later" => app.invoke_lyrics_shift(-0.25),
        "undo" => app.invoke_undo_remove(),
        "zoom-in" => app.invoke_zoom(zoom + 0.05),
        "zoom-out" => app.invoke_zoom(zoom - 0.05),
        "zoom-reset" => app.invoke_zoom(0.85),
        "theme" => app.invoke_next_theme(),
        _ => return false,
    }
    true
}

/// Undo: the last song taken out of the queue goes back to its place.
fn undo_remove(st: &Shared) {
    let last = st.borrow_mut().removed.pop();
    let Some(r) = last else { return };
    let title = r.song.title.clone();
    st.borrow_mut().q.put_back(r);
    render_queue(st);
    toast(st, &format!("{}: {}", tr("Back in the queue"), iso(&title)));
}

/// Start: sign in with the saved session (or as a guest), the last home feed at once, media
/// keys, and Seamless Music listening on the Wi-Fi.
fn start(st: &Shared) {
    match rymplayer::secret::read_cookie_io().ok().filter(|c| !c.trim().is_empty()) {
        Some(cookie) => {
            let home = rymplayer::page_cache::load_home();
            if !home.is_empty() {
                show_home(st, home);
            }
            post(async move {
                // Renewed first, so a session that sat while RyM was closed is fresh again.
                let cookie = match rymplayer::secret::renew_cookie().await {
                    Ok(true) => rymplayer::secret::read_cookie().unwrap_or(cookie),
                    _ => cookie,
                };
                Ev::Auth(false, Api::with_cookie(cookie).await)
            });
            // Then every 20 minutes, like a browser keeps it alive.
            runtime().spawn(async {
                loop {
                    tokio::time::sleep(Duration::from_secs(20 * 60)).await;
                    match rymplayer::secret::renew_cookie().await {
                        Ok(true) => {
                            if let Some(cookie) = rymplayer::secret::read_cookie()
                                && let Ok(api) = Api::with_cookie(cookie).await
                            {
                                send(Ev::Renewed(api));
                            }
                        }
                        Ok(false) => {}
                        Err(e) => log(&format!("sign-in renewal: {e}")),
                    }
                }
            });
        }
        None => post(async { Ev::Auth(false, Api::guest().await) }),
    }
    with_app(st, |a| a.set_home_loading(true));
    show_now(st);
    render_queue(st);
    rymplayer::link::listen(|note, ip| send(Ev::Peer(note, ip)));
    {
        let s = st.borrow();
        if let Ok(mut p) = s.link.lock() {
            p.enabled = s.config.link_announce;
        }
        let device = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "PC".into());
        rymplayer::link::announce(device, s.link.clone(), || send(Ev::LinkPause), |what, value| send(Ev::Remote(what, value)));
    }
    background_upkeep(st);
    if st.borrow().config.lyrics_overlay {
        let st2 = st.clone();
        slint::Timer::single_shot(Duration::from_millis(800), move || show_float(&st2, true));
    }
    if st.borrow().config.desk_widget {
        let st2 = st.clone();
        slint::Timer::single_shot(Duration::from_millis(900), move || show_desk(&st2, true));
    }
    // The window needs to be on screen before Windows' media controls can take its handle.
    let st2 = st.clone();
    slint::Timer::single_shot(Duration::from_millis(1500), move || start_media_controls(&st2));
    {
        let st4 = st.clone();
        // Likes and the account's history (songs played on the phone) every 2 minutes; the
        // title bar follows Windows' dark / light setting.
        st.borrow().likes_timer.start(slint::TimerMode::Repeated, Duration::from_secs(120), move || {
            sync_with_account(&st4);
        });
    }
    post(async { Ev::Store(rymplayer::plugins::store().await) });
    {
        let st5 = st.clone();
        slint::Timer::single_shot(Duration::from_millis(400), move || title_bar(&st5));
        let st6 = st.clone();
        let t = slint::Timer::default();
        t.start(slint::TimerMode::Repeated, Duration::from_secs(3), move || {
            let at = Instant::now();
            title_bar(&st6);
            slow("title bar", at);
        });
        std::mem::forget(t);
    }
    let st3 = st.clone();
    slint::Timer::single_shot(Duration::from_secs(8), move || {
        let (auto, last) = {
            let s = st3.borrow();
            (s.config.auto_update_check, s.config.last_update_check)
        };
        if rymplayer::updates::due(auto, last) {
            check_updates(&st3, false);
        }
    });
}

fn go(st: &Shared, page: i32) {
    with_app(st, |a| a.set_page(page));
    if page == 6 {
        fill_stats(st);
    }
    let (empty_home, loading) = {
        let s = st.borrow();
        (s.home.is_empty(), s.home_loading)
    };
    match page {
        3 if empty_home && !loading => refresh_home(st),
        2 => show_playlists(st),
        _ => {}
    }
}
