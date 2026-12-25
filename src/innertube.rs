//! Audio links straight from YouTube's own player API (InnerTube), without yt-dlp.
//!
//! The app clients (visionOS, Quest, iPhone) get ready-to-use links. The TV client and YouTube
//! Music's own web player ask with your account (songs the app clients are refused, and 256 kbps
//! for Premium) and their links need the player script's puzzles solved (see `ytjs`, with Node.js).
//! The client that worked last goes first next time, and each song's link is kept until it expires.

use anyhow::{Result, anyhow, bail};
use serde_json::{Value, json};

const PLAYER: &str = "https://www.youtube.com/youtubei/v1/player?prettyPrint=false";

/// An app client InnerTube knows: its name in requests, its id and version, and its user agent.
struct Client {
    name: &'static str,
    id: &'static str,
    version: &'static str,
    user_agent: &'static str,
    extra: fn() -> Value,
}

const CLIENTS: &[Client] = &[
    Client {
        name: "ANDROID_VR",
        id: "28",
        version: "1.62.27",
        user_agent: "com.google.android.apps.youtube.vr.oculus/1.62.27 (Linux; U; Android 12L; eureka-user Build/SQ3A.220605.009.A1) gzip",
        extra: || json!({ "deviceMake": "Oculus", "deviceModel": "Quest 3", "androidSdkVersion": 32, "osName": "Android", "osVersion": "12L" }),
    },
    Client {
        name: "ANDROID_VR",
        id: "28",
        version: "1.65.10",
        user_agent: "com.google.android.apps.youtube.vr.oculus/1.65.10 (Linux; U; Android 12L; eureka-user Build/SQ3A.220605.009.A1) gzip",
        extra: || json!({ "deviceMake": "Oculus", "deviceModel": "Quest 3", "androidSdkVersion": 32, "osName": "Android", "osVersion": "12L" }),
    },
    Client {
        name: "IOS",
        id: "5",
        version: "20.10.4",
        user_agent: "com.google.ios.youtube/20.10.4 (iPhone16,2; U; CPU iOS 18_3_2 like Mac OS X;)",
        extra: || json!({ "deviceMake": "Apple", "deviceModel": "iPhone16,2", "osName": "iPhone", "osVersion": "18.3.2.22D82" }),
    },
];

/// The visionOS app (Apple Vision Pro). YouTube currently answers it with direct links without
/// the extra token the other app clients now need; NewPipe uses it for the same reason. Each song
/// gets a fresh visitor id: reusing one for several songs got "Sign in to confirm you're not a bot".
mod visionos {
    pub const NAME: &str = "VISIONOS";
    pub const VERSION: &str = "1.02";
    pub const USER_AGENT: &str = "com.google.visionos.youtube/1.02(RealityDevice14,1; U; CPU visionOS 25_6_0 like Mac OS X; US)";
    /// The phone version streams these links with a browser's user agent, which works.
    pub const STREAM_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:140.0) Gecko/20100101 Firefox/140.0";
}

fn visionos_context(visitor: Option<&str>) -> Value {
    let mut client = json!({
        "clientName": visionos::NAME,
        "clientVersion": visionos::VERSION,
        "clientScreen": "WATCH",
        "platform": "MOBILE",
        "deviceMake": "Apple",
        "deviceModel": "RealityDevice14,1",
        "osName": "visionOS",
        "osVersion": "25.6.0.23O471",
        "hl": "en",
        "gl": "US",
        "utcOffsetMinutes": 0
    });
    if let Some(v) = visitor {
        client["visitorData"] = json!(v);
    }
    json!({ "client": client, "request": { "internalExperimentFlags": [], "useSsl": true }, "user": { "lockedSafetyMode": false } })
}

async fn visionos_post(url: &str, body: &Value) -> Result<Value> {
    Ok(http()
        .post(url)
        .header("User-Agent", visionos::USER_AGENT)
        .header("X-Goog-Api-Format-Version", "2")
        .json(body)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?)
}

/// Random letters from YouTube's alphabet, for the playback nonce (`cpn`) and the `t` parameter.
fn nonce(len: usize) -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEED: AtomicU64 = AtomicU64::new(0);
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1);
    let mut x = now ^ SEED.fetch_add(0x9E37_79B9_7F4A_7C15, Ordering::Relaxed) | 1;
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            ALPHABET[(x % 64) as usize] as char
        })
        .collect()
}

async fn visionos_audio(video_id: &str) -> Result<Audio> {
    let visitor_answer = visionos_post("https://www.youtube.com/youtubei/v1/visitor_id?prettyPrint=false", &json!({ "context": visionos_context(None) })).await?;
    let visitor = visitor_answer["responseContext"]["visitorData"].as_str().ok_or_else(|| anyhow!("no visitor id"))?.to_string();
    let cpn = nonce(16);
    let body = json!({ "context": visionos_context(Some(&visitor)), "videoId": video_id, "cpn": cpn, "contentCheckOk": true, "racyCheckOk": true });
    let url = format!("https://youtubei.googleapis.com/youtubei/v1/player?prettyPrint=false&t={}&id={video_id}", nonce(12));
    let mut a = pick(&visionos_post(&url, &body).await?, visionos::STREAM_AGENT)?;
    a.url.push_str(&format!("&cpn={cpn}"));
    a.client = format!("{} {}", visionos::NAME, visionos::VERSION);
    Ok(a)
}

/// The TV app: takes your account, needs no extra token; its links come with puzzles.
mod tv {
    pub const NAME: &str = "TVHTML5";
    pub const ID: &str = "7";
    pub const VERSION: &str = "7.20260707.07.00";
    pub const USER_AGENT: &str = "Mozilla/5.0 (ChromiumStylePlatform) Cobalt/25.lts.30.1034943-gold (unlike Gecko), Unknown_TV_Unknown_0/Unknown (Unknown, Unknown)";
}

/// YouTube Music's own web player: signed in with Premium it gives the 256 kbps Opus stream; for
/// other accounts YouTube wants a proof-of-origin token, asked from a local token server when one
/// runs (bgutil-ytdlp-pot-provider, port 4416).
mod music {
    pub const NAME: &str = "WEB_REMIX";
    pub const ID: &str = "67";
    pub const VERSION: &str = "1.20260707.12.00";
    pub const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:140.0) Gecko/20100101 Firefox/140.0";
}

/// A way of asking: one of the clients.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Way {
    VisionOs,
    App(usize),
    Tv,
    Music,
}

impl Way {
    fn name(self) -> String {
        match self {
            Way::VisionOs => format!("{} {}", visionos::NAME, visionos::VERSION),
            Way::App(i) => format!("{} {}", CLIENTS[i].name, CLIENTS[i].version),
            Way::Tv => format!("{} {}", tv::NAME, tv::VERSION),
            Way::Music => format!("{} {}", music::NAME, music::VERSION),
        }
    }
}

static BEST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// "Best download quality": YouTube Music's player (256 kbps with Premium) is asked first.
pub fn prefer_best(on: bool) {
    BEST.store(on, std::sync::atomic::Ordering::Relaxed);
}

fn premium_file() -> std::path::PathBuf {
    crate::data_dir().join("innertube-premium.txt")
}

/// The account got the 256 kbps stream (Premium) from YouTube Music's player: it's asked first
/// from then on, whatever the setting (kept between runs; signing out forgets it).
pub(crate) fn premium_seen() -> bool {
    premium_file().exists() && account("https://music.youtube.com").is_some()
}

/// Signing out (another account may not be Premium).
pub fn forget_account() {
    let _ = std::fs::remove_file(premium_file());
    if let Ok(mut l) = links().lock() {
        l.clear();
    }
}

fn note_premium(itag: u64) {
    if itag == 774 && !premium_file().exists() {
        let _ = std::fs::write(premium_file(), "774");
    }
}

fn remembered_file() -> std::path::PathBuf {
    crate::data_dir().join("innertube-client.txt")
}

/// The client that gave the last working link (kept between runs).
fn remembered() -> &'static std::sync::Mutex<Option<String>> {
    static R: std::sync::OnceLock<std::sync::Mutex<Option<String>>> = std::sync::OnceLock::new();
    R.get_or_init(|| std::sync::Mutex::new(std::fs::read_to_string(remembered_file()).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())))
}

fn remember(way: Way) {
    let name = way.name();
    if let Ok(mut r) = remembered().lock()
        && r.as_deref() != Some(name.as_str())
    {
        let _ = std::fs::write(remembered_file(), &name);
        *r = Some(name);
    }
}

/// How each client has done this run: links given, refusals, refusals in a row (and when the
/// last one was), and its average time.
#[derive(Debug, Clone, Copy, Default)]
struct Record {
    ok: u32,
    failed: u32,
    failed_in_row: u32,
    last_failed: Option<std::time::Instant>,
    ms: f32,
}

fn records() -> &'static std::sync::Mutex<std::collections::HashMap<String, Record>> {
    static R: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, Record>>> = std::sync::OnceLock::new();
    R.get_or_init(Default::default)
}

fn record(way: Way, ok: bool, took: std::time::Duration) {
    if let Ok(mut r) = records().lock() {
        let e = r.entry(way.name()).or_default();
        if ok {
            e.ok += 1;
            e.failed_in_row = 0;
            let ms = took.as_secs_f32() * 1000.0;
            e.ms = if e.ms == 0.0 { ms } else { e.ms * 0.7 + ms * 0.3 };
        } else {
            e.failed += 1;
            e.failed_in_row += 1;
            e.last_failed = Some(std::time::Instant::now());
        }
    }
}

/// Refused 3 times in a row within the last half hour: asked last for now.
fn resting(way: Way) -> bool {
    records().lock().ok().and_then(|r| r.get(&way.name()).copied()).is_some_and(|e| e.failed_in_row >= 3 && e.last_failed.is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(1800)))
}

/// How the clients have done, for the settings ("VISIONOS 12/12 0.4 s · …").
pub fn report() -> String {
    let r = records().lock().map(|r| r.clone()).unwrap_or_default();
    let mut lines: Vec<(u32, String)> = r
        .iter()
        .filter(|(_, e)| e.ok + e.failed > 0)
        .map(|(name, e)| {
            let short = name.split(' ').next().unwrap_or(name);
            let time = if e.ok > 0 { format!(" {:.1} s", e.ms / 1000.0) } else { String::new() };
            (e.ok, format!("{short} {}/{}{time}", e.ok, e.ok + e.failed))
        })
        .collect();
    lines.sort_by_key(|l| std::cmp::Reverse(l.0));
    lines.into_iter().map(|(_, l)| l).collect::<Vec<_>>().join(" · ")
}

/// Gets the player script and its solver ready when the app opens,
/// so the first song from the TV or Music player doesn't wait for them.
pub async fn warm_up() {
    // The connection to YouTube opened now (its TLS handshake done), so the first song's link
    // doesn't wait for it.
    let _ = http().head("https://www.youtube.com/generate_204").send().await;
    let _ = crate::ytjs::solve(&[], &["AAAAAAAAAAAAAAAAB".to_string()]).await;
    // A free account's token made (or renewed) before a song needs it.
    if crate::bgutil::installed()
        && !premium_file().exists()
        && let Some(id) = account_id().await
    {
        let _ = crate::bgutil::token(&id).await;
    }
}

/// The ways to try, in order: the one that worked last first; Music only signed in; clients
/// refused again and again go last.
///
/// Measured 2026-11-12: visionOS and YouTube Music's links play to the end; the Quest app's are
/// refused ("Sign in to confirm you're not a bot"), so they come last; the iPhone app's link is
/// quick but refused after its first piece (it now wants a PO Token), so the song stopped after
/// ~15 s and the next one started: it isn't asked at all.
fn order() -> Vec<Way> {
    let signed_in = account("https://music.youtube.com").is_some();
    let mut ways = vec![Way::VisionOs];
    if signed_in {
        if BEST.load(std::sync::atomic::Ordering::Relaxed) {
            ways.insert(0, Way::Music);
        } else {
            ways.push(Way::Music);
        }
    }
    ways.push(Way::Tv);
    ways.extend([Way::App(0), Way::App(1)]);
    let last = remembered().lock().ok().and_then(|r| r.clone());
    if let Some(i) = last.and_then(|l| ways.iter().position(|w| w.name() == l)) {
        let w = ways.remove(i);
        ways.insert(0, w);
    }
    // "Best quality" asked for, or the account is Premium: YouTube Music's player stays first,
    // before the one that worked last (that one gave 160 kbps and kept 256 from ever being asked).
    if (BEST.load(std::sync::atomic::Ordering::Relaxed) || premium_seen())
        && let Some(i) = ways.iter().position(|w| *w == Way::Music)
    {
        let w = ways.remove(i);
        ways.insert(0, w);
    }
    // Stable: the others keep their order.
    ways.sort_by_key(|w| resting(*w));
    ways
}

/// Links found, kept until shortly before they expire (YouTube gives about six hours).
fn links() -> &'static std::sync::Mutex<std::collections::HashMap<String, (Audio, u64)>> {
    static L: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, (Audio, u64)>>> = std::sync::OnceLock::new();
    L.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// When a link stops working (its `expire` value).
fn expires(url: &str) -> Option<u64> {
    url::Url::parse(url).ok()?.query_pairs().find(|(k, _)| k == "expire").and_then(|(_, v)| v.parse().ok())
}

fn kept(video_id: &str, skip: &[String]) -> Option<Audio> {
    let mut l = links().lock().ok()?;
    let (a, until) = l.get(video_id)?.clone();
    if skip.contains(&a.client) || until <= now_secs() + 600 {
        l.remove(video_id);
        return None;
    }
    Some(a)
}

fn keep(video_id: &str, a: &Audio) {
    let Some(until) = expires(&a.url) else { return };
    if let Ok(mut l) = links().lock() {
        if l.len() > 300 {
            let now = now_secs();
            l.retain(|_, (_, u)| *u > now + 600);
        }
        l.insert(video_id.to_string(), (a.clone(), until));
    }
}

/// The signed-in account's headers for `origin`: its cookie and the SAPISIDHASH YouTube checks.
fn account(origin: &str) -> Option<Vec<(&'static str, String)>> {
    use sha1::{Digest, Sha1};
    let cookie = crate::secret::read_cookie_io().ok()?.trim().to_string();
    let sapisid = cookie.split(';').map(str::trim).find_map(|kv| kv.strip_prefix("SAPISID=").or_else(|| kv.strip_prefix("__Secure-3PAPISID=")))?.to_string();
    let ts = now_secs();
    let hash: String = Sha1::digest(format!("{ts} {sapisid} {origin}").as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    Some(vec![
        ("Cookie", cookie),
        ("Authorization", format!("SAPISIDHASH {ts}_{hash}")),
        ("X-Origin", origin.to_string()),
        ("Origin", origin.to_string()),
        ("X-Goog-AuthUser", "0".to_string()),
    ])
}

/// The account's id on YouTube Music's page (`"DATASYNC_ID":"<id>||..."`).
fn datasync_id(page: &str) -> Option<String> {
    let rest = page.split_once(r#""DATASYNC_ID":""#)?.1;
    let id = rest.split('"').next()?.split("||").next()?;
    Some(id.to_string()).filter(|id| !id.is_empty())
}

/// The account's id with the sign-in (cookie) it was read with.
static ACCOUNT_ID: std::sync::Mutex<Option<(String, String)>> = std::sync::Mutex::new(None);

/// The kept id, only for that same sign-in: another one never gets it, even when it signed in
/// while the page was still loading.
fn id_for(kept: &Option<(String, String)>, cookie: &str) -> Option<String> {
    kept.as_ref().filter(|(c, _)| c == cookie).map(|(_, id)| id.clone())
}

/// What a signed-in stream's token is bound to. The Music player's answer no longer says it, so
/// it's read off the page, once for each sign-in.
async fn account_id() -> Option<String> {
    let headers = account("https://music.youtube.com")?;
    let cookie = headers.iter().find(|h| h.0 == "Cookie")?.1.clone();
    if let Some(id) = id_for(&*ACCOUNT_ID.lock().ok()?, &cookie) {
        return Some(id);
    }
    let mut req = http().get("https://music.youtube.com/").header("User-Agent", music::USER_AGENT);
    for (k, v) in headers {
        req = req.header(k, v);
    }
    let id = datasync_id(&req.send().await.ok()?.text().await.ok()?)?;
    *ACCOUNT_ID.lock().ok()? = Some((cookie, id.clone()));
    Some(id)
}

/// A proof-of-origin token bound to `binding`: from bgutil's server when one runs (port 4416),
/// else from bgutil's script (see [`crate::bgutil`]); none when neither is there.
async fn po_token(binding: &str) -> Option<String> {
    // No server there: not asked again for a while, so each song doesn't wait for the refusal.
    static NO_SERVER: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
    let from_server = async {
        if NO_SERVER.lock().ok()?.is_some_and(|at| at.elapsed() < std::time::Duration::from_secs(600)) {
            return None;
        }
        let client = reqwest::Client::builder().connect_timeout(std::time::Duration::from_millis(300)).timeout(std::time::Duration::from_secs(20)).build().ok()?;
        let answer = client.post("http://127.0.0.1:4416/get_pot").json(&json!({ "content_binding": binding })).send().await;
        if answer.as_ref().is_err_and(|e| e.is_connect()) {
            *NO_SERVER.lock().ok()? = Some(std::time::Instant::now());
        }
        let v: Value = answer.ok()?.json().await.ok()?;
        v["poToken"].as_str().map(str::to_string)
    };
    match from_server.await {
        Some(t) => Some(t),
        None => crate::bgutil::token(binding).await,
    }
}

/// The TV app's visitor id and current version, read off its page (youtube.com/tv) once an hour.
async fn tv_page() -> Result<(String, String)> {
    static V: std::sync::Mutex<Option<(String, String, std::time::Instant)>> = std::sync::Mutex::new(None);
    if let Some((v, ver, at)) = V.lock().ok().and_then(|g| g.clone())
        && at.elapsed() < std::time::Duration::from_secs(3600)
    {
        return Ok((v, ver));
    }
    // Over HTTP/1.1: the page's headers are too big for the HTTP/2 client ("protocol error").
    static PAGE: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    let page_client = PAGE.get_or_init(|| reqwest::Client::builder().http1_only().timeout(std::time::Duration::from_secs(15)).build().expect("http client"));
    let page = page_client.get("https://www.youtube.com/tv").header("User-Agent", tv::USER_AGENT).send().await?.error_for_status()?.text().await?;
    let field = |key: &str| {
        let at = page.find(&format!("\"{key}\":\""))? + key.len() + 4;
        page[at..].split('"').next().map(str::to_string)
    };
    let visitor = field("visitorData").or_else(|| field("VISITOR_DATA")).ok_or_else(|| anyhow!("no visitor id on the TV page"))?;
    let visitor = url::form_urlencoded::parse(format!("v={visitor}").as_bytes()).next().map(|(_, v)| v.into_owned()).unwrap_or(visitor);
    let version = field("INNERTUBE_CLIENT_VERSION").filter(|v| v.starts_with("7.")).unwrap_or_else(|| tv::VERSION.to_string());
    if let Ok(mut g) = V.lock() {
        *g = Some((visitor.clone(), version.clone(), std::time::Instant::now()));
    }
    Ok((visitor, version))
}

/// The TV or Music player, signed in when there's an account; the link's puzzles solved.
async fn web_player(way: Way, video_id: &str) -> Result<Audio> {
    let (host, name, id, version, ua) = match way {
        Way::Tv => ("https://www.youtube.com", tv::NAME, tv::ID, tv::VERSION, tv::USER_AGENT),
        _ => ("https://music.youtube.com", music::NAME, music::ID, music::VERSION, music::USER_AGENT),
    };
    let sts = crate::ytjs::signature_timestamp().await?;
    // The TV app answers "The page needs to be reloaded" without the visitor id and version of
    // its own page.
    let (visitor, version) = if way == Way::Tv {
        let (v, ver) = tv_page().await?;
        (Some(v), ver)
    } else {
        (None, version.to_string())
    };
    let mut client = json!({ "clientName": name, "clientVersion": version, "hl": "en", "gl": "US" });
    if let Some(v) = &visitor {
        client["userAgent"] = json!(ua);
        client["visitorData"] = json!(v);
    }
    let body = json!({
        "context": { "client": client },
        "videoId": video_id,
        "playbackContext": { "contentPlaybackContext": { "signatureTimestamp": sts, "html5Preference": "HTML5_PREF_WANTS" } },
        "contentCheckOk": true,
        "racyCheckOk": true
    });
    // Not Premium: YouTube Music's stream links want a token bound to the session (made once,
    // then kept). With Premium they play to the end without one. The player request itself
    // needs none: a token bound to each song cost 3 to 7 s a song.
    let wants_pot = way == Way::Music && !premium_file().exists();
    let mut req = http()
        .post(format!("{host}/youtubei/v1/player?prettyPrint=false"))
        .header("User-Agent", ua)
        .header("X-YouTube-Client-Name", id)
        .header("X-YouTube-Client-Version", version.as_str());
    for (k, v) in account(host).unwrap_or_default() {
        req = req.header(k, v);
    }
    if let Some(v) = &visitor {
        req = req.header("X-Goog-Visitor-Id", v);
    }
    let v: Value = req.json(&body).send().await?.error_for_status()?.json().await?;
    check_playable(&v)?;
    let f = best_format(&v)?;
    let mut url = crate::ytjs::unlock(f).await?;
    // The stream's token is bound to the account's id.
    if wants_pot {
        // No id, no token: one bound to anything else is never used again.
        if let Some(b) = account_id().await
            && let Some(gvs) = po_token(&b).await
        {
            url.push_str(&format!("&pot={gvs}"));
        }
    }
    let mut a = audio_of(f, url, ua);
    if way == Way::Music {
        note_premium(a.itag);
    }
    a.client = way.name();
    a.loudness_db = loudness_of(&v, f);
    Ok(a)
}

/// One audio-only stream of a song.
#[derive(Debug, Clone)]
pub struct Audio {
    pub url: String,
    pub itag: u64,
    /// "webm" (Opus) or "m4a" (AAC).
    pub ext: &'static str,
    pub bitrate: u64,
    pub size: Option<u64>,
    pub seconds: Option<f32>,
    /// Sent with every request for the stream.
    pub user_agent: &'static str,
    /// Which client gave it ("NAME version"), to skip it if the link doesn't work.
    pub client: String,
    /// How loud the song is, from YouTube (dB above its reference), for "Even loudness".
    pub loudness_db: Option<f32>,
    pub video_id: String,
}

/// How far above YouTube's reference (-14 LUFS) the song is: the stream's own `loudnessDb`, or
/// the whole track's measure.
fn loudness_of(v: &Value, format: &Value) -> Option<f32> {
    let cfg = &v["playerConfig"]["audioConfig"];
    format["loudnessDb"]
        .as_f64()
        .or_else(|| cfg["loudnessDb"].as_f64())
        .or_else(|| Some(cfg["trackAbsoluteLoudnessLkfs"].as_f64()? - cfg["loudnessTargetLkfs"].as_f64().unwrap_or(-14.0)))
        .map(|d| d as f32)
}

fn http() -> &'static reqwest::Client {
    static C: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    C.get_or_init(|| reqwest::Client::builder().timeout(std::time::Duration::from_secs(15)).build().expect("http client"))
}

/// YouTube Music's player first for Premium or "Best quality" (256 kbps) is asked alone, so a
/// quicker 160 kbps answer doesn't win over it. A free account gets 160 either way, and Music's
/// link waits for a token.
fn alone(way: Way, at: usize, premium: bool, best: bool) -> bool {
    way == Way::Music && at == 0 && (premium || best)
}

/// The best audio stream: Opus first (itag 251, 160 kbps), then AAC.
pub async fn audio(video_id: &str) -> Result<Audio> {
    audio_skipping(video_id, &[]).await
}

/// The best stream there is, for a download. Signed in, only YouTube Music's player has Premium's
/// 256 kbps; signed out (or a free account) no client gives more than playback's.
pub async fn best_audio(video_id: &str) -> Result<Audio> {
    if account("https://music.youtube.com").is_some() {
        match web_player(Way::Music, video_id).await {
            Ok(mut a) => {
                a.video_id = video_id.to_string();
                return Ok(a);
            }
            // Premium: the others would give less, so the caller asks yt-dlp.
            Err(e) if premium_seen() => return Err(e),
            Err(_) => {}
        }
    }
    audio(video_id).await
}

/// Like [`audio`], without asking the clients in `skip` (their links didn't work).
pub async fn audio_skipping(video_id: &str, skip: &[String]) -> Result<Audio> {
    if let Some(a) = kept(video_id, skip) {
        return Ok(a);
    }
    let ways: Vec<Way> = order().into_iter().filter(|w| !skip.contains(&w.name())).collect();
    let mut why = Vec::new();
    let mut at = 0;
    while at < ways.len() {
        // Two ways asked at once, the first good answer taken: a refusal costs nothing then.
        let pair = if alone(ways[at], at, premium_seen(), BEST.load(std::sync::atomic::Ordering::Relaxed)) { 1 } else { 2 };
        let batch = &ways[at..(at + pair).min(ways.len())];
        at += batch.len();
        let mut set = tokio::task::JoinSet::new();
        for &way in batch {
            let id = video_id.to_string();
            set.spawn(async move {
                let started = std::time::Instant::now();
                let got = match way {
                    Way::VisionOs => visionos_audio(&id).await,
                    Way::App(i) => player(&CLIENTS[i], &id).await,
                    Way::Tv | Way::Music => web_player(way, &id).await,
                };
                (way, got, started.elapsed())
            });
        }
        while let Some(done) = set.join_next().await {
            let Ok((way, got, took)) = done else { continue };
            record(way, got.is_ok(), took);
            match got {
                Ok(mut a) => {
                    a.video_id = video_id.to_string();
                    remember(way);
                    keep(video_id, &a);
                    // The other one finishes on its own: Music's answer is what tells a Premium
                    // account apart, and its token is made on the way.
                    set.detach_all();
                    return Ok(a);
                }
                Err(e) => {
                    let name = way.name();
                    why.push(format!("{}: {e}", name.split(' ').next().unwrap_or(&name)));
                }
            }
        }
    }
    Err(anyhow!("YouTube gave no audio ({})", why.join("; ")))
}

/// "Update parsers": every saved link and the remembered client are forgotten, so the next song
/// asks YouTube afresh with the updated tools.
pub fn forget_cache() {
    if let Ok(mut l) = links().lock() {
        l.clear();
    }
    if let Ok(mut r) = remembered().lock() {
        *r = None;
    }
    let _ = std::fs::remove_file(remembered_file());
}

/// A song's link was refused partway through (YouTube took its first piece, then said no): the
/// client that gave it is counted as refused (three in a row and it's asked last for half an hour)
/// and isn't remembered as the one to ask first. Returns that client, to skip it for this song.
pub fn refused_midway(video_id: &str) -> Option<String> {
    let client = links().lock().ok()?.remove(video_id).map(|(a, _)| a.client)?;
    if let Ok(mut r) = records().lock() {
        let e = r.entry(client.clone()).or_default();
        e.failed += 1;
        e.failed_in_row += 1;
        e.last_failed = Some(std::time::Instant::now());
    }
    if let Ok(mut r) = remembered().lock()
        && r.as_deref() == Some(client.as_str())
    {
        *r = None;
        let _ = std::fs::remove_file(remembered_file());
    }
    Some(client)
}

/// A link the player couldn't open: it's asked again (from another client) next time.
pub fn forget(video_id: &str) {
    if let Ok(mut l) = links().lock() {
        l.remove(video_id);
    }
}

async fn player(c: &Client, video_id: &str) -> Result<Audio> {
    let mut client = json!({ "clientName": c.name, "clientVersion": c.version, "userAgent": c.user_agent, "hl": "en", "gl": "US" });
    if let (Some(obj), Value::Object(more)) = (client.as_object_mut(), (c.extra)()) {
        obj.extend(more);
    }
    let body = json!({ "context": { "client": client }, "videoId": video_id, "contentCheckOk": true, "racyCheckOk": true });
    let v: Value = http()
        .post(PLAYER)
        .header("User-Agent", c.user_agent)
        .header("X-YouTube-Client-Name", c.id)
        .header("X-YouTube-Client-Version", c.version)
        .json(&body)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let mut a = pick(&v, c.user_agent)?;
    a.client = format!("{} {}", c.name, c.version);
    Ok(a)
}

/// What a live broadcast is refused with: its pieces never end, so it isn't a song to play (and
/// yt-dlp can't give one either, so it isn't asked).
pub const LIVE: &str = "a live stream (RyM plays songs, not live broadcasts)";

fn check_playable(v: &Value) -> Result<()> {
    let status = v["playabilityStatus"]["status"].as_str().unwrap_or("");
    if status != "OK" {
        let reason = v["playabilityStatus"]["reason"].as_str().unwrap_or(status);
        bail!("{reason}");
    }
    if v["videoDetails"]["isLive"].as_bool() == Some(true) {
        bail!("{LIVE}");
    }
    Ok(())
}

fn num(f: &Value, k: &str) -> Option<u64> {
    f[k].as_u64().or_else(|| f[k].as_str()?.parse().ok())
}

/// The best audio format: 256 kbps Opus (Premium) first, then 160 kbps Opus, then AAC. With a
/// ready link or one still to unlock (`signatureCipher`).
fn best_format(v: &Value) -> Result<&Value> {
    let rank = |itag: u64| match itag {
        774 => 5,
        251 => 4,
        140 => 3,
        250 => 2,
        249 => 1,
        _ => 0,
    };
    v["streamingData"]["adaptiveFormats"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|f| f["mimeType"].as_str().is_some_and(|m| m.starts_with("audio/")) && (f["url"].is_string() || f["signatureCipher"].is_string()))
        .max_by_key(|f| (rank(num(f, "itag").unwrap_or(0)), num(f, "bitrate").unwrap_or(0)))
        .ok_or_else(|| anyhow!("no audio stream"))
}

fn audio_of(best: &Value, url: String, user_agent: &'static str) -> Audio {
    Audio {
        url,
        itag: num(best, "itag").unwrap_or(0),
        ext: if best["mimeType"].as_str().unwrap_or("").contains("webm") { "webm" } else { "m4a" },
        bitrate: num(best, "bitrate").unwrap_or(0),
        size: num(best, "contentLength"),
        seconds: num(best, "approxDurationMs").map(|ms| ms as f32 / 1000.0),
        user_agent,
        client: String::new(),
        loudness_db: None,
        video_id: String::new(),
    }
}

/// Chooses the stream from an app client's answer (ready links only).
fn pick(v: &Value, user_agent: &'static str) -> Result<Audio> {
    check_playable(v)?;
    let rank = |itag: u64| match itag {
        251 => 4,
        140 => 3,
        250 => 2,
        249 => 1,
        _ => 0,
    };
    let best = v["streamingData"]["adaptiveFormats"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|f| f["mimeType"].as_str().is_some_and(|m| m.starts_with("audio/")) && f["url"].is_string())
        .max_by_key(|f| (rank(num(f, "itag").unwrap_or(0)), num(f, "bitrate").unwrap_or(0)))
        .ok_or_else(|| anyhow!("no direct audio stream"))?;
    let itag = num(best, "itag").unwrap_or(0);
    Ok(Audio {
        url: best["url"].as_str().unwrap_or_default().to_string(),
        itag,
        ext: if best["mimeType"].as_str().unwrap_or("").contains("webm") { "webm" } else { "m4a" },
        bitrate: num(best, "bitrate").unwrap_or(0),
        size: num(best, "contentLength"),
        seconds: num(best, "approxDurationMs").map(|ms| ms as f32 / 1000.0),
        user_agent,
        client: String::new(),
        loudness_db: loudness_of(v, best),
        video_id: String::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_opus_over_aac() {
        let v = json!({
            "playabilityStatus": { "status": "OK" },
            "streamingData": { "adaptiveFormats": [
                { "itag": 137, "mimeType": "video/mp4", "url": "v", "bitrate": 4000000 },
                { "itag": 140, "mimeType": "audio/mp4; codecs=\"mp4a.40.2\"", "url": "a", "bitrate": 130000, "contentLength": "100" },
                { "itag": 251, "mimeType": "audio/webm; codecs=\"opus\"", "url": "o", "bitrate": 140000, "contentLength": "90", "approxDurationMs": "200500" }
            ]}
        });
        let a = pick(&v, "ua").unwrap();
        assert_eq!((a.itag, a.ext, a.size, a.seconds), (251, "webm", Some(90), Some(200.5)));
    }

    /// A real 24/7 broadcast (needs the internet).
    #[tokio::test]
    #[ignore]
    async fn a_real_live_stream_is_refused_quickly() {
        let started = std::time::Instant::now();
        let e = audio("ieOntTFuqyo").await.unwrap_err().to_string();
        println!("{e} in {:?}", started.elapsed());
        assert!(e.contains(LIVE), "{e}");
    }

    #[test]
    fn a_live_stream_is_refused() {
        let v = json!({ "playabilityStatus": { "status": "OK" }, "videoDetails": { "isLive": true, "isLiveContent": true } });
        assert_eq!(check_playable(&v).unwrap_err().to_string(), LIVE);
        // A past broadcast plays like any song.
        let v = json!({ "playabilityStatus": { "status": "OK" }, "videoDetails": { "isLive": false, "isLiveContent": true } });
        assert!(check_playable(&v).is_ok());
    }

    #[test]
    fn reports_why_a_song_cant_play() {
        let v = json!({ "playabilityStatus": { "status": "LOGIN_REQUIRED", "reason": "Sign in to confirm your age" } });
        assert_eq!(pick(&v, "ua").unwrap_err().to_string(), "Sign in to confirm your age");
    }

    /// Asks YouTube for a real song and reads its first bytes: `cargo test --lib innertube -- --ignored --nocapture`.
    #[tokio::test]
    #[ignore]
    async fn live_audio() {
        let t = std::time::Instant::now();
        let a = audio("lYBUbBu4W08").await.expect("audio");
        println!("link in {:?}", t.elapsed());
        println!("itag {} {} {} kbps, {:?} bytes, {:?} s, loudness {:?} dB from {}", a.itag, a.ext, a.bitrate / 1000, a.size, a.seconds, a.loudness_db, a.client);
        let r = http().get(&a.url).header("User-Agent", a.user_agent).header("Range", "bytes=0-65535").send().await.unwrap();
        println!("first range: HTTP {}, {} bytes", r.status(), r.bytes().await.unwrap().len());
        if let Some(size) = a.size {
            let r = http().get(&a.url).header("User-Agent", a.user_agent).header("Range", format!("bytes={}-", size.saturating_sub(65536))).send().await.unwrap();
            println!("last range: HTTP {}", r.status());
        }
    }
}

#[cfg(test)]
mod web_tests {
    use super::*;

    #[test]
    fn link_lifetime_from_the_url() {
        assert_eq!(expires("https://r1.googlevideo.com/videoplayback?expire=1794200000&ei=x"), Some(1_794_200_000));
        assert_eq!(expires("https://x/y"), None);
    }

    #[test]
    fn premium_opus_ranks_first() {
        let v = json!({ "streamingData": { "adaptiveFormats": [
            { "itag": 251, "mimeType": "audio/webm", "signatureCipher": "s=a&url=b", "bitrate": 140000 },
            { "itag": 774, "mimeType": "audio/webm", "signatureCipher": "s=c&url=d", "bitrate": 260000 }
        ]}});
        assert_eq!(num(best_format(&v).unwrap(), "itag"), Some(774));
    }

    /// The TV and Music players with the saved account, links unlocked and opened:
    /// `cargo test --lib web_tests -- --ignored --nocapture`.
    #[tokio::test]
    #[ignore]
    async fn live_web_players() {
        for way in [Way::Tv, Way::Music] {
            let t = std::time::Instant::now();
            match web_player(way, "lYBUbBu4W08").await {
                Ok(a) => {
                    let r = http().get(&a.url).header("User-Agent", a.user_agent).header("Range", "bytes=0-65535").send().await.unwrap();
                    println!("{}: itag {} {} kbps in {:?}, first range HTTP {}", a.client, a.itag, a.bitrate / 1000, t.elapsed(), r.status());
                    // The song's last bytes too: a link that stops mid-song fails here (403).
                    if let Some(size) = a.size {
                        let r = http().get(&a.url).header("User-Agent", a.user_agent).header("Range", format!("bytes={}-", size.saturating_sub(65536))).send().await.unwrap();
                        println!("{}: last range HTTP {}", a.client, r.status());
                    }
                }
                Err(e) => println!("{}: {e:#}", way.name()),
            }
        }
    }
}

#[cfg(test)]
mod visionos_tests {
    use super::*;

    #[test]
    fn nonces_use_youtubes_alphabet() {
        let (a, b) = (nonce(16), nonce(16));
        assert_eq!((a.len(), nonce(12).len()), (16, 12));
        assert_ne!(a, b, "two nonces in a row differ");
        assert!(a.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'), "{a}");
    }

    #[test]
    fn reads_the_accounts_id_from_the_music_page() {
        assert_eq!(datasync_id(r#"x,"DATASYNC_ID":"123||456","y":1"#).as_deref(), Some("123"));
        assert_eq!(datasync_id(r#""DATASYNC_ID":"123||""#).as_deref(), Some("123"));
        assert_eq!(datasync_id(r#""DATASYNC_ID":"""#), None);
        assert_eq!(datasync_id("signed out"), None);
    }

    #[test]
    fn an_account_id_is_only_for_the_sign_in_it_was_read_with() {
        let kept = Some(("SAPISID=a".to_string(), "1".to_string()));
        assert_eq!(id_for(&kept, "SAPISID=a").as_deref(), Some("1"));
        assert_eq!(id_for(&kept, "SAPISID=b"), None, "another account signed in meanwhile");
        assert_eq!(id_for(&None, "SAPISID=a"), None);
    }

    #[test]
    fn music_is_asked_alone_only_for_premium_or_best_quality() {
        assert!(!alone(Way::Music, 0, false, false), "a free account races it with another player");
        assert!(alone(Way::Music, 0, true, false));
        assert!(alone(Way::Music, 0, false, true));
        assert!(!alone(Way::Music, 2, true, true), "later in the list it pairs up");
        assert!(!alone(Way::VisionOs, 0, true, true));
    }

    #[test]
    fn context_carries_the_visitor_id() {
        let c = visionos_context(Some("VISITOR"));
        assert_eq!(c["client"]["clientName"], "VISIONOS");
        assert_eq!(c["client"]["visitorData"], "VISITOR");
        assert!(visionos_context(None)["client"].get("visitorData").is_none());
    }
}

#[cfg(test)]
mod whole_song_tests {
    use super::*;

    /// Each working client's link, downloaded to its end in 4 MB ranges (YouTube cuts some links
    /// after their first part): `cargo test --release --lib whole_song_tests -- --ignored --nocapture`.
    #[tokio::test]
    #[ignore]
    async fn links_in_order() {
        // As the app asks: two at once, the first good answer (cold, then the next songs).
        for id in ["fJ9rUzIMcZQ", "kJQP7kiw5Fk", "lYBUbBu4W08", "dQw4w9WgXcQ"] {
            let t = std::time::Instant::now();
            match audio(id).await {
                Ok(a) => println!("{id}: {} in {} ms (itag {})", a.client, t.elapsed().as_millis(), a.itag),
                Err(e) => println!("{id}: {e:#}"),
            }
        }
        println!("order: {:?}", order().iter().map(|w| w.name()).collect::<Vec<_>>());
    }

    #[tokio::test]
    #[ignore]
    async fn links_play_to_the_end() {
        for way in [Way::App(2), Way::VisionOs, Way::Music] {
            let id = "fJ9rUzIMcZQ";
            let t = std::time::Instant::now();
            let got = match way {
                Way::VisionOs => visionos_audio(id).await,
                Way::App(i) => player(&CLIENTS[i], id).await,
                _ => web_player(way, id).await,
            };
            let a = match got {
                Ok(a) => a,
                Err(e) => {
                    println!("{}: no link: {e:#}", way.name());
                    continue;
                }
            };
            let link_ms = t.elapsed().as_millis();
            let size = a.size.unwrap_or(0);
            let mut pos = 0u64;
            let mut refused = None;
            let t = std::time::Instant::now();
            while pos < size {
                let end = (pos + (4 << 20)).min(size) - 1;
                let r = http().get(&a.url).header("User-Agent", a.user_agent).header("Range", format!("bytes={pos}-{end}")).send().await.unwrap();
                if !r.status().is_success() {
                    refused = Some(r.status().as_u16());
                    break;
                }
                pos += r.bytes().await.unwrap().len() as u64;
            }
            println!("{:<28} link {link_ms} ms, {pos}/{size} bytes in {:?}{}", way.name(), t.elapsed(), refused.map(|c| format!(", refused HTTP {c}")).unwrap_or_default());
        }
    }
}
