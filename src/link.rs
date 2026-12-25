//! RyM Link: the phone tells the PCs on its Wi-Fi what it plays, and a PC can take it over (the
//! song goes on here from the same second, with its queue, and the phone pauses).
//!
//! The phone sends a small JSON note by UDP broadcast every few seconds while RyM runs on it
//! ([`Announce`], port [`PORT`]); it answers `GET /state` (the queue and where it is) and
//! `POST /pause` on the TCP port the note gives. A computer sends the same notes, and also
//! answers `POST /control?do=…&value=…` (play, pause, toggle, next, prev, seek, volume) when
//! remote control is on: the phone's remote, and its "Play along" (the same song in step). Only devices signed in to the same Google
//! account take part. The key itself never goes on the Wi-Fi: the note carries its [`tag`], and each
//! request is [`signed`] with it (a hash of the key, the request and the time), checked by the
//! device asked ([`verified`]). A device that copies the tag into a note of its own learns nothing.
//! The same as the phone app's `playback/Link.kt`.

use std::net::{IpAddr, UdpSocket};
use std::time::Duration;

use anyhow::{Result, anyhow};
use serde::Deserialize;

use crate::api::Track;

/// The UDP port the notes go to.
pub const PORT: u16 = 47811;

/// A computer's TCP port for `/state`, `/note` and the rest, when it's free (else any): a phone on
/// another network (another router) reaches the PC at its address and this port, typed on the
/// phone, where the notes by broadcast don't get through.
pub const TCP_PORT: u16 = 47812;

/// A device's note: what it is and what it plays.
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Announce {
    /// Always 1 (the note's version).
    pub rym: u32,
    /// "phone" (or "pc").
    pub kind: String,
    /// The device's name ("Pixel 8").
    pub device: String,
    pub account: String,
    /// Its TCP port for `/state` and `/pause`.
    pub port: u16,
    pub playing: bool,
    #[serde(default)]
    pub video_id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub thumb: Option<String>,
    /// Seconds into the song when the note was sent.
    #[serde(default)]
    pub position: f32,
}

/// What the phone plays: its queue, the playing song in it, and the second.
#[derive(Debug, Clone, Deserialize)]
pub struct State {
    pub songs: Vec<LinkTrack>,
    pub current: usize,
    pub position: f32,
    pub playing: bool,
}

/// A song as the phone sends it.
#[derive(Debug, Clone, Deserialize)]
pub struct LinkTrack {
    pub video_id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub album: String,
    #[serde(default)]
    pub duration: String,
    #[serde(default)]
    pub thumb: Option<String>,
}

impl From<LinkTrack> for Track {
    fn from(t: LinkTrack) -> Track {
        Track { video_id: t.video_id, title: t.title, artist: t.artist, album: t.album, duration: t.duration, thumb: t.thumb, album_id: None, artist_id: None, link: None }
    }
}

/// The private playlist whose id makes the account's key. Only the account sees it, so a device on
/// the Wi-Fi can't work the key out (an account's name and @handle are public).
pub const KEY_PLAYLIST: &str = "RyM Link";

/// The account's key from its "RyM Link" playlists' ids: the smallest, so two devices that each
/// made one still agree. Devices with the same key belong together.
pub fn key_from_ids<'a>(ids: impl IntoIterator<Item = &'a str>) -> Option<String> {
    use sha2::Digest;
    let id = ids.into_iter().map(|i| i.strip_prefix("VL").unwrap_or(i)).filter(|i| !i.is_empty()).min()?;
    let hash = sha2::Sha256::digest(format!("rym-link|{id}").as_bytes());
    Some(hash.iter().take(8).map(|b| format!("{b:02x}")).collect())
}

/// The account's key: its private "RyM Link" playlist, made the first time. Kept per account
/// (`handle`) once known, so the playlist is looked for (or made) only once on each device.
// shortcut: only the library's first page is read, a continuation if a key ever goes missing there.
pub async fn secret_key(api: crate::api::Api, handle: &str) -> Result<String> {
    // An account without an @handle: not kept, two such accounts would share it.
    if handle.is_empty() {
        return Ok(look_up_key(api).await?.0);
    }
    // Kept like the other secrets: sealed on Windows, owner-only on Linux.
    let mut kept: std::collections::BTreeMap<String, String> = crate::secret::read_named("link-key").and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    if let Some(k) = kept.get(handle) {
        return Ok(k.clone());
    }
    let (key, made) = look_up_key(api).await?;
    // Made just now: another device may have made one at the same moment and not be listed yet,
    // so the list is read again next time instead of keeping this one for good.
    if !made {
        kept.insert(handle.to_string(), key.clone());
        let _ = crate::secret::write_named("link-key", &serde_json::to_string(&kept)?);
    }
    Ok(key)
}

/// The key, and whether this device made the playlist just now.
async fn look_up_key(api: crate::api::Api) -> Result<(String, bool)> {
    let find = |found: &[crate::api::Playlist]| key_from_ids(found.iter().filter(|p| p.title == KEY_PLAYLIST).map(|p| p.id.as_str()));
    if let Some(k) = find(&api.clone().library_playlists().await?) {
        return Ok((k, false));
    }
    let made = api.clone().create_playlist(KEY_PLAYLIST.into()).await?;
    let again = api.library_playlists().await.unwrap_or_default();
    let key = find(&again).or_else(|| key_from_ids([made.id.as_str()])).ok_or_else(|| anyhow!("no link key"))?;
    Ok((key, true))
}

/// What the notes carry in place of the key: a hash of it. Anyone on the Wi-Fi hears the notes; with
/// the key itself they could pause or control the music, with this they can't.
pub fn tag(key: &str) -> String {
    use sha2::Digest;
    let hash = sha2::Sha256::digest(format!("rym-tag|{key}").as_bytes());
    hash.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

/// A note's `account` is this account's (`key`).
pub fn same_account(note_account: &str, key: &str) -> bool {
    !key.is_empty() && note_account == tag(key)
}

/// How long a signed request is good for, either way (the two clocks may differ a little).
const SIGNED_FOR: u64 = 120;

/// The request's proof: a hash of the key and the request (cut to 8 bytes, so it can't be
/// extended into another request's).
fn proof(key: &str, part: &str) -> String {
    use sha2::Digest;
    let hash = sha2::Sha256::digest(format!("rym-req|{key}|{part}").as_bytes());
    hash.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

/// `path` with `query` (`a=1&b=2` or empty), the time, a number never used twice and the proof:
/// what a request asks for.
pub fn signed(key: &str, path: &str, query: &str) -> String {
    static COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let t = crate::updates::now();
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
    let n = nanos.wrapping_add(COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
    let part = if query.is_empty() { format!("{path}?t={t}&n={n}") } else { format!("{path}?t={t}&n={n}&{query}") };
    let sig = proof(key, &part);
    format!("{part}&account={sig}")
}

/// The request (`target`, as in its first line) was [`signed`] with `key` in the last two minutes
/// (whether it came before is [`first_time`]'s).
pub fn verified(key: &str, target: &str, now: u64) -> bool {
    let Some((part, sig)) = target.rsplit_once("&account=") else { return false };
    let t = part.split_once('?').map_or("", |(_, q)| q).split('&').find_map(|kv| kv.strip_prefix("t=")).and_then(|v| v.parse::<u64>().ok());
    let want = proof(key, part);
    // Compared in full, not stopping at the first wrong byte.
    let same = sig.len() == want.len() && sig.bytes().zip(want.bytes()).fold(0u8, |d, (a, b)| d | (a ^ b)) == 0;
    !key.is_empty() && same && t.is_some_and(|t| t.abs_diff(now) <= SIGNED_FOR)
}

/// Reads a note (anything else is ignored).
pub fn parse(bytes: &[u8]) -> Option<Announce> {
    let mut note = serde_json::from_slice::<Announce>(bytes).ok().filter(|a| a.rym == 1)?;
    note.thumb = note.thumb.filter(|url| picture_is_safe(url));
    Some(note)
}

/// A note or a queue from another device is only a claim: covers are fetched from the music sites
/// and nowhere else (a faked one could point RyM at anything on the network).
pub fn picture_is_safe(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else { return false };
    // Lowercased: names don't care about case, so the checks below mustn't either.
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default().to_ascii_lowercase();
    host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
        // Google Cloud's rented machines are named under googleusercontent.com too.
        && !host.ends_with(".bc.googleusercontent.com")
        && ["ytimg.com", "googleusercontent.com", "ggpht.com", "sndcdn.com"]
            .iter()
            .any(|site| host.strip_suffix(site).is_some_and(|sub| sub.is_empty() || sub.ends_with('.')))
}

/// The most another device's answer may weigh (a full queue or every song's points is far less).
const ANSWER_MAX: usize = 8 << 20;

/// What another device answered, as long as it stays under [`ANSWER_MAX`].
async fn answered(url: String) -> Result<String> {
    let mut response = http().get(url).send().await?.error_for_status()?;
    // `error_for_status` lets a 3xx through.
    if !response.status().is_success() {
        return Err(anyhow!("the device answered {}", response.status()));
    }
    let mut body = Vec::new();
    while let Some(piece) = response.chunk().await? {
        if body.len() + piece.len() > ANSWER_MAX {
            return Err(anyhow!("the device's answer is too big"));
        }
        body.extend_from_slice(&piece);
    }
    Ok(String::from_utf8(body)?)
}

/// Tries `bind` again for a while (half a second apart): right after an update the old copy of
/// RyM still holds the port for a moment.
fn bind_soon<T>(bind: impl Fn() -> std::io::Result<T>) -> Option<T> {
    for _ in 0..30 {
        if let Ok(s) = bind() {
            return Some(s);
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    None
}

/// Listens for notes on the Wi-Fi (on its own thread) and hands each one, with the sender's
/// address, to `got`. False when the port is taken now (another RyM listens already); it's
/// tried again for 15 seconds then, in case that one is closing (an update).
pub fn listen(got: impl Fn(Announce, IpAddr) + Send + 'static) -> bool {
    let bind = || UdpSocket::bind(("0.0.0.0", PORT));
    let first = bind().ok();
    let now = first.is_some();
    let _ = std::thread::Builder::new()
        .name("rym-link".into())
        .spawn(move || {
            let Some(socket) = first.or_else(|| bind_soon(bind)) else { return };
            let mut buf = [0u8; 4096];
            while let Ok((n, from)) = socket.recv_from(&mut buf) {
                if let Some(a) = parse(&buf[..n]) {
                    got(a, from.ip());
                }
            }
        });
    now
}

fn http() -> &'static reqwest::Client {
    static C: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    // Devices never redirect; a faked one would, to have this computer fetch another address.
    C.get_or_init(|| reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).timeout(Duration::from_secs(5)).build().expect("http client"))
}

/// Takes the phone's music over: its queue and second, then it's told to pause.
pub async fn take_over(ip: IpAddr, port: u16, account: &str) -> Result<State> {
    let base = format!("http://{ip}:{port}");
    let mut state: State = serde_json::from_str(&answered(format!("{base}{}", signed(account, "/state", ""))).await?)?;
    // Only songs by id; the one playing must be one.
    if !state.songs.get(state.current).is_some_and(|t| id_from_afar(&t.video_id)) {
        return Err(anyhow!("nothing playing on the phone"));
    }
    state.current = state.songs[..state.current].iter().filter(|t| id_from_afar(&t.video_id)).count();
    state.songs.retain(|t| id_from_afar(&t.video_id));
    for t in &mut state.songs {
        t.thumb = t.thumb.take().filter(|url| picture_is_safe(url));
    }
    if state.songs.get(state.current).is_none() {
        return Err(anyhow!("nothing playing on the phone"));
    }
    http().post(format!("{base}{}", signed(account, "/pause", ""))).send().await?.error_for_status()?;
    Ok(state)
}

/// What this computer plays, told to the phones (Seamless Music the other way): a phone of
/// the same account that's idle takes it over. Kept up to date by the app.
#[derive(Debug, Clone, Default)]
pub struct Playing {
    /// The account's key; None: signed out (nothing is sent then).
    pub account: Option<String>,
    /// The setting is on.
    pub enabled: bool,
    pub songs: Vec<Track>,
    pub current: usize,
    /// Seconds into the song at `since`, and whether it moves on.
    pub position: f32,
    pub since: Option<std::time::Instant>,
    pub playing: bool,
    /// The song's length and the volume (0 to 1), for the phone's remote.
    pub duration: f32,
    pub volume: f32,
    /// The phone may control this computer's music.
    pub remote: bool,
}

impl Playing {
    fn position_now(&self) -> f32 {
        self.position + if self.playing { self.since.map_or(0.0, |s| s.elapsed().as_secs_f32()) } else { 0.0 }
    }

    fn track_json(t: &Track) -> serde_json::Value {
        serde_json::json!({ "video_id": t.video_id, "title": t.title, "artist": t.artist, "album": t.album, "duration": t.duration, "thumb": t.thumb })
    }

    /// The note sent every 3 seconds.
    pub fn note(&self, device: &str, port: u16) -> Option<String> {
        let key = self.account.as_ref().filter(|_| self.enabled)?;
        let t = self.songs.get(self.current);
        let mut n = serde_json::json!({ "rym": 1, "kind": "pc", "device": device, "account": tag(key), "port": port, "playing": self.playing && t.is_some(), "remote": self.remote, "volume": self.volume, "duration": self.duration });
        if let Some(t) = t {
            n["video_id"] = t.video_id.clone().into();
            n["title"] = t.title.clone().into();
            n["artist"] = t.artist.clone().into();
            n["thumb"] = t.thumb.clone().into();
            n["position"] = self.position_now().into();
        }
        Some(n.to_string())
    }

    /// `GET /state`: the queue around the song (100 before, 400 after) and where it is.
    pub fn state(&self) -> Option<String> {
        self.songs.get(self.current)?;
        let from = self.current.saturating_sub(100);
        let to = (self.current + 401).min(self.songs.len());
        let songs: Vec<serde_json::Value> = self.songs[from..to].iter().map(Self::track_json).collect();
        Some(serde_json::json!({ "songs": songs, "current": self.current - from, "position": self.position_now(), "playing": self.playing, "duration": self.duration, "volume": self.volume, "remote": self.remote }).to_string())
    }
}

/// What the phone's remote asked: the action and its value (seconds for `seek`, 0 to 1 for `volume`).
pub fn control_of(query: &str) -> Option<(String, f32)> {
    let mut what = None;
    let mut value = 0.0;
    for kv in query.split('&') {
        match kv.split_once('=') {
            Some(("do", v)) if ["play", "pause", "toggle", "next", "prev", "seek", "volume"].contains(&v) => what = Some(v.to_string()),
            Some(("value", v)) => value = v.parse::<f32>().ok().filter(|x| x.is_finite()).unwrap_or(0.0),
            _ => {}
        }
    }
    what.map(|w| (w, value))
}

/// This computer's address on its network: the one its internet goes through (nothing is sent:
/// a UDP "connect" only picks the way). A note sent from a socket on it leaves by that network,
/// not by another one Windows may pick for 255.255.255.255 (VirtualBox's or Hyper-V's adapter,
/// a Wi-Fi that isn't connected), where the phone would never hear it.
pub fn lan_ipv4() -> Option<std::net::Ipv4Addr> {
    let s = UdpSocket::bind(("0.0.0.0", 0)).ok()?;
    s.connect(("192.0.2.1", 9)).ok()?;
    match s.local_addr().ok()?.ip() {
        IpAddr::V4(ip) if !ip.is_unspecified() && !ip.is_loopback() => Some(ip),
        _ => None,
    }
}

/// A like (or unlike) made here, told to the phone of the same account so its heart follows at
/// once (the account's own list catches up later).
pub async fn send_like(ip: IpAddr, port: u16, account: &str, video_id: &str, on: bool) -> Result<()> {
    let url = format!("http://{}{}", std::net::SocketAddr::new(ip, port), signed(account, "/like", &format!("video={video_id}&on={}", on as u8)));
    http().post(url).send().await?.error_for_status()?;
    Ok(())
}

/// RaM points sync: the phone's song points, fetched and merged (the newer play of each song
/// wins). At most once in half an hour; how many songs changed.
pub async fn sync_points(ip: IpAddr, port: u16, account: &str) -> Result<usize> {
    static LAST: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
    {
        let mut last = LAST.lock().map_err(|_| anyhow!("busy"))?;
        if last.is_some_and(|t| t.elapsed() < Duration::from_secs(30 * 60)) {
            return Ok(0);
        }
        *last = Some(std::time::Instant::now());
    }
    let text = answered(format!("http://{ip}:{port}{}", signed(account, "/points", ""))).await?;
    Ok(tokio::task::spawn_blocking(move || crate::ram_points::merge_scores(&text)).await?)
}

/// Long talks' places from the phone of the same account, merged (the newer wins): a talk stopped
/// there goes on here from the same second. At most once a minute; how many changed. A phone
/// without it (an older RyM) answers 404, which changes nothing.
pub async fn sync_talks(ip: IpAddr, port: u16, account: &str) -> Result<usize> {
    static LAST: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
    {
        let mut last = LAST.lock().map_err(|_| anyhow!("busy"))?;
        if last.is_some_and(|t| t.elapsed() < Duration::from_secs(60)) {
            return Ok(0);
        }
        *last = Some(std::time::Instant::now());
    }
    let text = answered(format!("http://{ip}:{port}{}", signed(account, "/talks", ""))).await?;
    Ok(tokio::task::spawn_blocking(move || crate::talk_place::merge(&text)).await?)
}

/// A verified request not seen before: one copied off the Wi-Fi and sent again is refused. Each
/// proof is kept as long as its request could still pass (its time two minutes either way).
fn first_time(target: &str, now: u64) -> bool {
    static SEEN: std::sync::Mutex<std::collections::BTreeMap<String, u64>> = std::sync::Mutex::new(std::collections::BTreeMap::new());
    let Some((_, sig)) = target.rsplit_once("&account=") else { return false };
    let Ok(mut seen) = SEEN.lock() else { return false };
    seen.retain(|_, at| now.saturating_sub(*at) <= 2 * SIGNED_FOR);
    seen.insert(sig.to_string(), now).is_none()
}

/// The answer to one request from a phone (`method`, `target` as in its first line): 403 unless
/// [`verified`] with this account's key, or for `/control` with the remote off; 400 for what isn't understood.
fn answer(method: &str, target: &str, p: &Playing, name: &str, port: u16, pause: &dyn Fn(), control: &dyn Fn(String, f32)) -> (u16, String) {
    let now = crate::updates::now();
    let ok = p.enabled && p.account.as_deref().is_some_and(|k| verified(k, target, now)) && first_time(target, now);
    match (ok, method) {
        (false, _) => (403, "{}".to_string()),
        (true, "GET") if target.starts_with("/state") => p.state().map_or((404, "{}".to_string()), |s| (200, s)),
        // The note, asked for: a phone on another network (the address typed on it).
        (true, "GET") if target.starts_with("/note") => p.note(name, port).map_or((404, "{}".to_string()), |s| (200, s)),
        // RaM points sync: this computer's song points.
        (true, "GET") if target.starts_with("/points") => (200, crate::ram_points::export_scores()),
        // Long talks: where each was stopped, to go on there on the phone.
        (true, "GET") if target.starts_with("/talks") => (200, crate::talk_place::export()),
        // Mix Tastes: this computer's top songs by RaM points.
        (true, "GET") if target.starts_with("/top") => (200, crate::ram_points::top_json(25)),
        // A like made on the phone: the heart here follows at once (the phone told the account).
        (true, "POST") if target.starts_with("/like") => {
            let q = target.split_once('?').map_or("", |(_, q)| q);
            let get = |k: &str| q.split('&').find_map(|kv| kv.strip_prefix(k)).unwrap_or_default();
            let vid = get("video=");
            if vid.is_empty() || !vid.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
                (400, "{}".to_string())
            } else {
                control(format!("like:{vid}"), if get("on=") == "1" { 1.0 } else { 0.0 });
                (200, "{}".to_string())
            }
        }
        (true, "POST") if target.starts_with("/pause") => {
            pause();
            (200, "{}".to_string())
        }
        (true, "POST") if target.starts_with("/control") => match (p.remote, control_of(target.split_once('?').map_or("", |(_, q)| q))) {
            (false, _) => (403, "{}".to_string()),
            (true, Some((what, value))) => {
                control(what, value);
                (200, "{}".to_string())
            }
            (true, None) => (400, "{}".to_string()),
        },
        _ => (404, "{}".to_string()),
    }
}

/// A request's first line: all of it within `wait`, and no longer than 4 KB (a signed request is
/// a small part of that). The caller has proved nothing yet, so it gets no more of either.
fn request_line(mut client: &std::net::TcpStream, wait: Duration) -> Option<String> {
    use std::io::Read;
    let end = std::time::Instant::now() + wait;
    let mut line = [0u8; 4096];
    let mut have = 0;
    while have < line.len() {
        let left = end.checked_duration_since(std::time::Instant::now()).filter(|d| !d.is_zero())?;
        client.set_read_timeout(Some(left)).ok()?;
        let n = client.read(&mut line[have..]).ok().filter(|n| *n > 0)?;
        have += n;
        if let Some(at) = line[..have].iter().position(|b| *b == b'\n') {
            return String::from_utf8(line[..at].to_vec()).ok();
        }
    }
    None
}

/// Tells the phones what this computer plays (a note every 3 seconds; every second while it
/// plays, so "Play along" keeps in step) and answers their `/state`, `/pause` and `/control`
/// (with the account's key); `pause` runs when a phone took the music, `control` for the remote.
pub fn announce(device: String, playing: std::sync::Arc<std::sync::Mutex<Playing>>, pause: impl Fn() + Send + Sync + 'static, control: impl Fn(String, f32) + Send + Sync + 'static) -> bool {
    use std::io::Write;
    let Some(server) = std::net::TcpListener::bind(("0.0.0.0", TCP_PORT)).or_else(|_| std::net::TcpListener::bind(("0.0.0.0", 0))).ok() else { return false };
    let Ok(port) = server.local_addr().map(|a| a.port()) else { return false };
    let answers = playing.clone();
    let name = device.clone();
    let spawned = std::thread::Builder::new().name("rym-link-server".into()).spawn(move || {
        for client in server.incoming().flatten() {
            let _ = client.set_write_timeout(Some(Duration::from_secs(3)));
            let Some(line) = request_line(&client, Duration::from_secs(3)) else { continue };
            let mut parts = line.split_whitespace();
            let (method, target) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
            let p = answers.lock().map(|p| p.clone()).unwrap_or_default();
            let (code, body) = answer(method, target, &p, &name, port, &pause, &control);
            let mut c = &client;
            let _ = write!(c, "HTTP/1.1 {code} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        }
    });
    if spawned.is_err() {
        return false;
    }
    std::thread::Builder::new()
        .name("rym-link-notes".into())
        .spawn(move || {
            let Ok(socket) = UdpSocket::bind(("0.0.0.0", 0)) else { return };
            let _ = socket.set_broadcast(true);
            // A socket on the network's own address too (see [`lan_ipv4`]), made again when it changes.
            let mut lan: Option<(std::net::Ipv4Addr, UdpSocket)> = None;
            loop {
                let (note, often) = playing.lock().ok().map(|p| (p.note(&device, port), p.playing)).unwrap_or((None, false));
                if let Some(n) = note {
                    let _ = socket.send_to(n.as_bytes(), ("255.255.255.255", PORT));
                    let ip = lan_ipv4();
                    if lan.as_ref().map(|(a, _)| *a) != ip {
                        lan = ip.and_then(|ip| UdpSocket::bind((ip, 0)).ok().filter(|s| s.set_broadcast(true).is_ok()).map(|s| (ip, s)));
                    }
                    if let Some((_, s)) = &lan {
                        let _ = s.send_to(n.as_bytes(), ("255.255.255.255", PORT));
                    }
                }
                std::thread::sleep(Duration::from_secs(if often { 1 } else { 3 }));
            }
        })
        .is_ok()
}

// ---------------------------------------------------------------- one RyM: links handed over

/// The port on this computer (127.0.0.1 only) where the running RyM takes links from another
/// copy started with one ("Play in RyM": a `rym://` link, a link on the command line).
pub const OPEN_PORT: u16 = 47819;
const OPEN_HELLO: &str = "RYM-OPEN ";

/// Hands `link` to the RyM already running here; true when it took it (this copy can quit).
pub fn hand_over(link: &str) -> bool {
    use std::io::{BufRead, BufReader, Write};
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], OPEN_PORT));
    let Ok(mut c) = std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(400)) else { return false };
    let _ = c.set_read_timeout(Some(Duration::from_secs(2)));
    let one_line: String = link.chars().filter(|c| !c.is_control()).take(4000).collect();
    if writeln!(c, "{OPEN_HELLO}{one_line}").is_err() {
        return false;
    }
    let mut answer = String::new();
    BufReader::new(&c).read_line(&mut answer).is_ok() && answer.trim() == "OK"
}

/// Takes the links other copies hand over (see [`hand_over`]), on its own thread; `got` gets
/// each one. False when another RyM takes them now (tried again for 15 seconds, like [`listen`]).
pub fn take_handed_links(got: impl Fn(String) + Send + 'static) -> bool {
    use std::io::{BufRead, BufReader, Read, Write};
    let bind = || std::net::TcpListener::bind(("127.0.0.1", OPEN_PORT));
    let first = bind().ok();
    let now = first.is_some();
    let _ = std::thread::Builder::new()
        .name("rym-open".into())
        .spawn(move || {
            let Some(server) = first.or_else(|| bind_soon(bind)) else { return };
            for client in server.incoming().flatten() {
                let _ = client.set_read_timeout(Some(Duration::from_secs(2)));
                let mut line = String::new();
                if BufReader::new((&client).take(4200)).read_line(&mut line).is_err() {
                    continue;
                }
                let Some(link) = line.trim_end().strip_prefix(OPEN_HELLO).map(str::to_string) else { continue };
                let mut c = &client;
                let _ = c.write_all(b"OK\n");
                if !link.is_empty() {
                    got(link);
                }
            }
        });
    now
}

/// Windows: `rym://` links open this RyM (HKEY_CURRENT_USER\Software\Classes\rym, which Windows
/// shows as HKEY_CLASSES_ROOT\rym for this user; no administrator needed). Written only when it
/// points elsewhere; not for a build in a `target` folder.
#[cfg(windows)]
pub fn register_rym_links() {
    use std::os::windows::process::CommandExt;
    let Ok(exe) = std::env::current_exe() else { return };
    let exe = exe.to_string_lossy().to_string();
    if exe.to_ascii_lowercase().contains(r"\target\") {
        return;
    }
    let key = r"HKCU\Software\Classes\rym";
    let command = format!("\"{exe}\" \"%1\"");
    let reg = |args: &[&str]| std::process::Command::new("reg").args(args).creation_flags(0x0800_0000).output();
    let now = reg(&["query", &format!(r"{key}\shell\open\command"), "/ve"]).map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
    if now.contains(&command) {
        return;
    }
    let icon = format!("\"{exe}\",0");
    let _ = reg(&["add", key, "/ve", "/d", "URL:RyM", "/f"]);
    let _ = reg(&["add", key, "/v", "URL Protocol", "/d", "", "/f"]);
    let _ = reg(&["add", &format!(r"{key}\DefaultIcon"), "/ve", "/d", &icon, "/f"]);
    let _ = reg(&["add", &format!(r"{key}\shell\open\command"), "/ve", "/d", &command, "/f"]);
}

/// Elsewhere the `.desktop` file says it (`MimeType=x-scheme-handler/rym;`).
#[cfg(not(windows))]
pub fn register_rym_links() {}


/// Mix Tastes: the other device's top songs by RaM points (its `/top`).
pub async fn fetch_top(ip: std::net::IpAddr, port: u16, account: &str) -> anyhow::Result<Vec<crate::api::Track>> {
    let text = answered(format!("http://{ip}:{port}{}", signed(account, "/top", ""))).await?;
    let mut songs: Vec<crate::api::Track> = serde_json::from_str(&text)?;
    songs.retain(from_afar);
    for t in &mut songs {
        t.thumb = t.thumb.take().filter(|url| picture_is_safe(url));
    }
    Ok(songs)
}

/// A song another device may hand over: a YouTube or SoundCloud id, never a file or a link (a
/// device on the Wi-Fi faking the note could otherwise point RyM at a path).
fn from_afar(t: &crate::api::Track) -> bool {
    t.link.is_none() && id_from_afar(&t.video_id)
}

fn id_from_afar(id: &str) -> bool {
    !crate::local::is_local(id) && (crate::soundcloud::is_soundcloud(id) || (!id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')))
}

/// Mix Tastes: two devices' top songs taken in turn (one of mine, one of theirs), each song once
/// (another upload of the same song counts as the same).
pub fn blend(mine: Vec<crate::api::Track>, theirs: Vec<crate::api::Track>) -> Vec<crate::api::Track> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    let (mut a, mut b) = (mine.into_iter(), theirs.into_iter());
    loop {
        let (x, y) = (a.next(), b.next());
        if x.is_none() && y.is_none() {
            break;
        }
        for t in [x, y].into_iter().flatten() {
            if seen.insert(t.video_id.clone()) & seen.insert(crate::radio::same_song_key(&t)) {
                out.push(t);
            }
        }
    }
    out
}

#[cfg(test)]
mod pc_tests {
    use super::*;

    #[test]
    fn the_networks_own_address() {
        // A PC with a network has one; it's never 0.0.0.0 or 127.x.
        if let Some(ip) = lan_ipv4() {
            println!("lan {ip}");
            assert!(!ip.is_loopback() && !ip.is_unspecified());
            assert!(UdpSocket::bind((ip, 0)).is_ok());
        }
    }

    #[test]
    fn a_link_is_handed_over() {
        let (tx, rx) = std::sync::mpsc::channel();
        if !take_handed_links(move |l| tx.send(l).unwrap()) {
            println!("port {OPEN_PORT} taken (RyM open?): not checked");
            return;
        }
        assert!(hand_over("rym://play?v=dQw4w9WgXcQ\nsecond line"));
        assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), "rym://play?v=dQw4w9WgXcQsecond line");
    }

    #[test]
    fn remote_requests() {
        assert_eq!(control_of("account=k&do=seek&value=42.5"), Some(("seek".into(), 42.5)));
        assert_eq!(control_of("do=next&account=k"), Some(("next".into(), 0.0)));
        assert_eq!(control_of("do=format-disk"), None);
        assert_eq!(control_of("do=volume&value=NaN"), Some(("volume".into(), 0.0)));
    }

    #[test]
    fn the_pc_note_and_state() {
        let t = |id: &str| Track { video_id: id.into(), title: id.into(), artist: "A".into(), album: String::new(), duration: "3:00".into(), thumb: None, album_id: None, artist_id: None, link: None };
        let mut p = Playing { account: Some("k".into()), enabled: true, songs: vec![t("a"), t("b")], current: 1, position: 10.0, since: None, playing: true, duration: 200.0, volume: 0.5, remote: true };
        let note: Announce = parse(p.note("PC", 5000).unwrap().as_bytes()).unwrap();
        assert_eq!((note.kind.as_str(), note.video_id.as_str(), note.port), ("pc", "b", 5000));
        let state: State = serde_json::from_str(&p.state().unwrap()).unwrap();
        assert_eq!((state.current, state.songs.len()), (1, 2));
        p.enabled = false;
        assert!(p.note("PC", 5000).is_none());
    }

    #[test]
    fn the_note_carries_the_tag_never_the_key() {
        let p = Playing { account: Some("k".into()), enabled: true, ..Default::default() };
        let note: Announce = parse(p.note("PC", 5000).unwrap().as_bytes()).unwrap();
        assert_ne!(note.account, "k");
        assert!(same_account(&note.account, "k"));
        assert!(!same_account("k", "k"), "the bare key is never taken");
        assert!(!same_account(&note.account, "other"));
        assert!(!same_account("", ""));
    }

    #[test]
    fn signed_requests_expire() {
        let now = crate::updates::now();
        let s = signed("k", "/state", "");
        assert!(verified("k", &s, now));
        assert!(!verified("k", &s, now + SIGNED_FOR + 5), "too old");
        assert!(!verified("", &s, now));
        // The phone's LinkTest checks the same proof for this request.
        assert!(verified("k", "/state?t=1000&account=950aa0d5647b3d22", 1000));
    }

    #[test]
    fn requests_need_the_key_and_the_remote() {
        let calls = std::cell::RefCell::new(Vec::new());
        let control = |w: String, v: f32| calls.borrow_mut().push((w, v));
        let mut p = Playing { account: Some("k".into()), enabled: true, remote: true, ..Default::default() };
        let ask = |p: &Playing, m: &str, t: &str| answer(m, t, p, "PC", 1, &|| {}, &control).0;
        assert_eq!(ask(&p, "POST", "/control?do=pause"), 403, "not signed");
        assert_eq!(ask(&p, "POST", "/control?account=k&do=pause"), 403, "the bare key");
        assert_eq!(ask(&p, "POST", &signed("other", "/control", "do=pause")), 403, "another account");
        let once = signed("k", "/control", "do=pause");
        assert_eq!(ask(&p, "POST", &once), 200);
        assert_eq!(ask(&p, "POST", &once), 403, "the same request sent again");
        assert_eq!(ask(&p, "POST", &signed("k", "/control", "do=pause").replace("do=pause", "do=next")), 403, "changed after signing");
        assert_eq!(ask(&p, "POST", &signed("k", "/control", "do=format")), 400);
        assert_eq!(ask(&p, "POST", &signed("k", "/like", "video=../x")), 400);
        assert_eq!(ask(&p, "POST", &signed("k", "/like", "video=dQw4w9WgXcQ&on=1")), 200);
        p.remote = false;
        assert_eq!(ask(&p, "POST", &signed("k", "/control", "do=pause")), 403, "remote control off");
        p.enabled = false;
        assert_eq!(ask(&p, "POST", &signed("k", "/pause", "")), 403, "Link off");
        assert_eq!(*calls.borrow(), vec![("pause".to_string(), 0.0), ("like:dQw4w9WgXcQ".to_string(), 1.0)]);
    }
}

#[cfg(test)]
mod tests {
    /// A caller that proved nothing yet gets neither memory nor time beyond one short line.
    #[test]
    fn an_unknown_caller_cannot_hold_the_server() {
        use std::io::Write;
        use std::net::{TcpListener, TcpStream};
        use std::time::{Duration, Instant};
        let server = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let addr = server.local_addr().unwrap();
        let pair = || (TcpStream::connect(addr).unwrap(), server.accept().unwrap().0);

        let (mut phone, got) = pair();
        phone.write_all(b"GET /state?t=1 HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
        assert_eq!(super::request_line(&got, Duration::from_secs(2)).as_deref(), Some("GET /state?t=1 HTTP/1.1\r"));

        let (mut flood, got) = pair();
        flood.write_all(&[b'a'; 6000]).unwrap();
        let t = Instant::now();
        assert_eq!(super::request_line(&got, Duration::from_secs(2)), None);
        assert!(t.elapsed() < Duration::from_secs(1), "waited {:?} for more of a line already too long", t.elapsed());

        let (mut drip, got) = pair();
        let feeding = std::thread::spawn(move || {
            for _ in 0..30 {
                if drip.write_all(b"a").is_err() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        });
        let t = Instant::now();
        assert_eq!(super::request_line(&got, Duration::from_millis(300)), None);
        assert!(t.elapsed() < Duration::from_secs(1), "a slow caller held it {:?}", t.elapsed());
        drop(got);
        feeding.join().unwrap();
    }

    use super::*;

    #[test]
    fn songs_from_afar_are_only_ids() {
        let song = |id: &str| crate::api::Track { video_id: id.into(), title: String::new(), artist: String::new(), album: String::new(), duration: String::new(), thumb: None, album_id: None, artist_id: None, link: None };
        assert!(from_afar(&song("dQw4w9WgXcQ")));
        assert!(!from_afar(&song("")));
        assert!(!from_afar(&song("../../etc/passwd")));
        assert!(!from_afar(&song(r"\\host\share\x.mp3")));
        assert!(!from_afar(&crate::api::Track { link: Some(crate::api::Link::Playlist("PL1".into())), ..song("dQw4w9WgXcQ") }));
    }

    #[test]
    fn notes_and_keys() {
        let note = br#"{"rym":1,"kind":"phone","device":"Pixel","account":"ab12","port":47812,"playing":true,"video_id":"dQw4w9WgXcQ","title":"Song","artist":"Artist","position":61.5}"#;
        let a = parse(note).unwrap();
        assert_eq!((a.kind.as_str(), a.port, a.playing, a.position), ("phone", 47812, true, 61.5));
        assert!(parse(b"hello").is_none());
        assert!(parse(br#"{"rym":2,"kind":"phone","device":"","account":"","port":1,"playing":false}"#).is_none());
        // The same on the phone (Link.kt's test checks this value too).
        // The phone and the PC agree whichever way the id is written, and on the smallest of two.
        assert_eq!(key_from_ids(["VLPLb", "PLa"]), key_from_ids(["PLa"]));
        assert_ne!(key_from_ids(["PLa"]), key_from_ids(["PLb"]));
        // The phone's LinkTest checks the same value.
        assert_eq!(key_from_ids(["PLa"]).as_deref(), Some("ba0f8c7fff7d9e08"));
        assert_eq!(key_from_ids(Vec::<&str>::new()), None);
        assert_eq!(key_from_ids(["VL"]), None);
        // The phone's LinkTest gives the same tag for this key.
        assert_eq!(tag("b3827702b3d0f98e"), "7db69811bf06c5c0");
        let state: State = serde_json::from_str(r#"{"songs":[{"video_id":"a","title":"A"},{"video_id":"b"}],"current":1,"position":12.0,"playing":true}"#).unwrap();
        let t: Track = state.songs[1].clone().into();
        assert_eq!((t.video_id.as_str(), state.current), ("b", 1));
    }
}

#[cfg(test)]
mod network_tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    /// What another device sends is only a claim: covers from the music sites alone, and an
    /// answer of a sane size.
    #[tokio::test]
    async fn another_device_is_not_trusted() {
        for good in ["https://i.ytimg.com/vi/x/hq.jpg", "https://lh3.googleusercontent.com/a=w544"] {
            assert!(picture_is_safe(good), "{good}");
        }
        for bad in ["http://i.ytimg.com/x", "https://192.168.1.1/admin", "https://ytimg.com.evil.example/x", "https://evilytimg.com/x", "file:///C:/x.png", "https://i.ytimg.com@192.168.1.1/x", "https://4.3.2.1.bc.googleusercontent.com/x", "https://4.3.2.1.BC.googleusercontent.com/x", "https://192.168.1.1\\@i.ytimg.com/x"] {
            assert!(!picture_is_safe(bad), "{bad}");
        }
        let note = br#"{"rym":1,"kind":"phone","device":"D","account":"a","port":1,"playing":true,"thumb":"https://192.168.1.1/x"}"#;
        assert_eq!(parse(note).unwrap().thumb, None);

        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for conn in server.incoming().flatten() {
                let mut line = String::new();
                BufReader::new(conn.try_clone().unwrap()).read_line(&mut line).unwrap();
                let mut c = conn;
                // A redirect would send this computer wherever the faker likes.
                if line.starts_with("GET /talks") {
                    let _ = write!(c, "HTTP/1.1 302 Found\r\nLocation: /elsewhere\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                    continue;
                }
                let body = if line.starts_with("GET /top") {
                    format!("[{}]", " ".repeat(ANSWER_MAX))
                } else {
                    r#"{"songs":[{"video_id":"aaaaaaaaaaa","thumb":"https://192.168.1.1/x"},{"video_id":"bbbbbbbbbbb","thumb":"https://i.ytimg.com/b"}],"current":0,"position":0.0,"playing":true}"#.to_string()
                };
                let _ = write!(c, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            }
        });
        let ip: IpAddr = "127.0.0.1".parse().unwrap();
        let state = take_over(ip, port, "k").await.unwrap();
        assert_eq!(state.songs.iter().map(|t| t.thumb.as_deref()).collect::<Vec<_>>(), [None, Some("https://i.ytimg.com/b")]);
        let err = fetch_top(ip, port, "k").await.unwrap_err().to_string();
        assert!(err.contains("too big"), "{err}");
        let err = answered(format!("http://{ip}:{port}/talks")).await.unwrap_err().to_string();
        assert!(err.contains("302"), "{err}");
    }

    /// A fake phone on this PC: the listener hears its note, and taking over reads its state and
    /// tells it to pause (a wrong account key is refused).
    #[tokio::test]
    async fn hears_a_phone_and_takes_over() {
        let heard = Arc::new(Mutex::new(Vec::new()));
        let h = heard.clone();
        let listening = listen(move |a, ip| h.lock().unwrap().push((a, ip)));
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        let paused = Arc::new(Mutex::new(false));
        let p = paused.clone();
        std::thread::spawn(move || {
            for conn in server.incoming().flatten() {
                let mut line = String::new();
                BufReader::new(conn.try_clone().unwrap()).read_line(&mut line).unwrap();
                let target = line.split_whitespace().nth(1).unwrap_or_default();
                let ok = verified("k1", target, crate::updates::now());
                let body = if !ok {
                    "{}".to_string()
                } else if line.starts_with("GET /state") {
                    r#"{"songs":[{"video_id":"aaaaaaaaaaa","title":"A"},{"video_id":"bbbbbbbbbbb","title":"B"}],"current":1,"position":42.5,"playing":true}"#.to_string()
                } else {
                    *p.lock().unwrap() = true;
                    "{}".to_string()
                };
                let code = if ok { "200 OK" } else { "403 Forbidden" };
                let mut c = conn;
                let _ = write!(c, "HTTP/1.1 {code}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            }
        });
        if listening {
            let note = format!(r#"{{"rym":1,"kind":"phone","device":"Fake","account":"{}","port":{port},"playing":true,"video_id":"bbbbbbbbbbb","title":"B","artist":"Y","position":40.0}}"#, tag("k1"));
            UdpSocket::bind("127.0.0.1:0").unwrap().send_to(note.as_bytes(), ("127.0.0.1", PORT)).unwrap();
            for _ in 0..50 {
                if !heard.lock().unwrap().is_empty() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            let got = heard.lock().unwrap().clone();
            assert_eq!(got.first().map(|(a, _)| (a.device.as_str(), a.port)), Some(("Fake", port)), "the note wasn't heard");
        } else {
            println!("port {PORT} taken (RyM open?): listening not checked");
        }
        let ip: IpAddr = "127.0.0.1".parse().unwrap();
        assert!(take_over(ip, port, "wrong").await.is_err(), "a wrong account key must be refused");
        assert!(!*paused.lock().unwrap());
        let state = take_over(ip, port, "k1").await.unwrap();
        assert_eq!((state.current, state.position, state.songs[1].video_id.as_str()), (1, 42.5, "bbbbbbbbbbb"));
        assert!(*paused.lock().unwrap(), "the phone wasn't told to pause");
    }

    /// The signed-in account's key (to check the phone against): `cargo test --lib live_account_key -- --ignored --nocapture`.
    #[tokio::test]
    #[ignore]
    async fn live_account_key() {
        let cookie = crate::secret::read_cookie_io().expect("signed in");
        let api = crate::api::Api::with_cookie(cookie).await.unwrap();
        println!("key {}", secret_key(api, "live-test").await.unwrap());
    }

    #[test]
    fn blend_takes_turns_and_skips_repeats() {
        let t = |id: &str, title: &str| crate::api::Track { video_id: id.into(), title: title.into(), artist: "A".into(), album: String::new(), duration: String::new(), thumb: None, album_id: None, artist_id: None, link: None };
        let mixed = super::blend(vec![t("a1", "One"), t("a2", "Two"), t("a3", "Three")], vec![t("b1", "Four"), t("a2", "Two"), t("b9", "One")]);
        let ids: Vec<&str> = mixed.iter().map(|t| t.video_id.as_str()).collect();
        assert_eq!(ids, ["a1", "b1", "a2", "a3"], "in turns; the same id and another upload of One are left out");
    }
}
