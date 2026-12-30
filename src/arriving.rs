//! A song that plays while it downloads. A background task fetches it in ranges into memory; the
//! decoder reads from what has arrived and waits for the rest. When the whole song is in, it's
//! saved to the cache so the next play opens the file.

use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use anyhow::{Result, anyhow};
use symphonia::core::io::MediaSource;

/// Playback starts once this much has arrived.
pub const START_AFTER: usize = 128 << 10;
/// The first request is small so sound starts sooner; later ones are bigger.
const FIRST_RANGE: u64 = 256 << 10;
const RANGE: u64 = 4 << 20;
/// A link that sends nothing for this long is given up on (the caller tries another way).
const FIRST_BYTES_WITHIN: Duration = Duration::from_secs(12);

static USE_RAM: AtomicBool = AtomicBool::new(true);
static TEMP_ID: AtomicU64 = AtomicU64::new(0);

/// Choose storage for subsequently opened streams. Existing streams keep their current storage.
pub fn use_ram(enabled: bool) {
    USE_RAM.store(enabled, Ordering::Relaxed);
}

enum Storage {
    Memory(Vec<u8>),
    Disk { file: Option<std::fs::File>, path: PathBuf, len: u64 },
}

impl Storage {
    fn new(in_ram: bool, save_to: &std::path::Path) -> io::Result<Self> {
        if in_ram { return Ok(Self::Memory(Vec::new())); }
        let dir = save_to.parent().ok_or_else(|| io::Error::other("no cache directory"))?;
        std::fs::create_dir_all(dir)?;
        loop {
            let n = TEMP_ID.fetch_add(1, Ordering::Relaxed);
            let path = dir.join(format!(".rym-stream-{}-{n}.tmp", std::process::id()));
            match std::fs::OpenOptions::new().read(true).write(true).create_new(true).open(&path) {
                Ok(file) => return Ok(Self::Disk { file: Some(file), path, len: 0 }),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
    }

    fn len(&self) -> u64 {
        match self { Self::Memory(data) => data.len() as u64, Self::Disk { len, .. } => *len }
    }

    fn reserve(&mut self, total: u64) {
        if let Self::Memory(data) = self
            && let Ok(total) = usize::try_from(total)
        {
            let need = total.saturating_sub(data.len());
            if data.capacity() - data.len() < need { data.reserve_exact(need); }
        }
    }

    fn append(&mut self, bytes: &[u8]) -> io::Result<()> {
        match self {
            Self::Memory(data) => data.extend_from_slice(bytes),
            Self::Disk { file, len, .. } => {
                let file = file.as_mut().ok_or_else(|| io::Error::other("stream file closed"))?;
                file.seek(SeekFrom::Start(*len))?;
                file.write_all(bytes)?;
                *len += bytes.len() as u64;
            }
        }
        Ok(())
    }

    fn read_at(&mut self, pos: u64, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Memory(data) => {
                let n = buf.len().min(data.len().saturating_sub(pos as usize));
                buf[..n].copy_from_slice(&data[pos as usize..pos as usize + n]);
                Ok(n)
            }
            Self::Disk { file, .. } => {
                let file = file.as_mut().ok_or_else(|| io::Error::other("stream file closed"))?;
                file.seek(SeekFrom::Start(pos))?;
                file.read(buf)
            }
        }
    }

}

impl Drop for Storage {
    fn drop(&mut self) {
        if let Self::Disk { file, path, .. } = self {
            drop(file.take());
            let _ = std::fs::remove_file(path);
        }
    }
}

struct Shared {
    data: Mutex<Storage>,
    arrived: Condvar,
    /// The song's size once the server said it (0 until then).
    total: AtomicU64,
    done: AtomicBool,
    failed: Mutex<Option<String>>,
}

fn save_cache(shared: &Shared, destination: &std::path::Path) -> io::Result<()> {
    let part = destination.with_extension(format!("{}-{}.part", std::process::id(), TEMP_ID.fetch_add(1, Ordering::Relaxed)));
    let disk = {
        let mut data = shared.data.lock().unwrap();
        match &mut *data {
            Storage::Disk { file, path, .. } => {
                file.as_mut().ok_or_else(|| io::Error::other("stream file closed"))?.flush()?;
                Some(path.clone())
            }
            Storage::Memory(_) => None,
        }
    };
    // The file-backed reader must not wait for a copy of the whole song.
    let written = if let Some(path) = disk {
        std::fs::copy(path, &part).map(|_| ())
    } else {
        let data = shared.data.lock().unwrap();
        match &*data {
            Storage::Memory(data) => std::fs::write(&part, data),
            Storage::Disk { .. } => unreachable!(),
        }
    };
    let result = written.and_then(|_| std::fs::rename(&part, destination));
    if result.is_err() { let _ = std::fs::remove_file(&part); }
    result
}

/// A song on its way. Cloning shares the same download.
#[derive(Clone)]
pub struct Arriving {
    shared: Arc<Shared>,
    /// File type for the decoder ("webm" or "m4a").
    pub ext: String,
    /// Length YouTube reported, for formats that don't carry one (WebM).
    pub seconds: Option<f32>,
    /// The song's id (its file's name in the cache).
    pub id: String,
}

impl std::fmt::Debug for Arriving {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Arriving({} of {} bytes)", self.shared.data.lock().map(|d| d.len()).unwrap_or(0), self.shared.total.load(Ordering::Relaxed))
    }
}

impl Arriving {
    /// Starts downloading `url` and returns once enough has arrived to start playing (or the
    /// song is shorter than that). `save_to` gets the whole song when it's done.
    pub async fn start(
        url: String,
        headers: Vec<(String, String)>,
        ext: String,
        seconds: Option<f32>,
        save_to: PathBuf,
    ) -> Result<Arriving> {
        Self::start_with_mode(url, headers, ext, seconds, save_to, USE_RAM.load(Ordering::Relaxed), crate::stream::media_cache_enabled()).await
    }

    async fn start_with_mode(
        url: String, headers: Vec<(String, String)>, ext: String,
        seconds: Option<f32>, save_to: PathBuf, in_ram: bool, keep_cache: bool,
    ) -> Result<Arriving> {
        let shared = Arc::new(Shared {
            data: Mutex::new(Storage::new(in_ram, &save_to)?),
            arrived: Condvar::new(),
            total: AtomicU64::new(0),
            done: AtomicBool::new(false),
            failed: Mutex::new(None),
        });
        let id = save_to.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let id_for_fetch = id.clone();
        let worker = shared.clone();
        tokio::spawn(async move {
            let result = fetch(url, headers, &worker, &id_for_fetch).await;
            if let Err(e) = &result {
                *worker.failed.lock().unwrap() = Some(e.to_string());
            }
            worker.done.store(true, Ordering::Release);
            worker.arrived.notify_all();
            if result.is_ok() && keep_cache {
                // Keep the song for next time: written aside, then moved in, so the cache never
                // holds half a file. Written straight from the buffer (no second copy in memory).
                let _ = tokio::task::spawn_blocking(move || save_cache(&worker, &save_to)).await;
            }
        });
        // Wait for the start of the song (or the end, or a failure), up to FIRST_BYTES_WITHIN.
        let asked = std::time::Instant::now();
        loop {
            if asked.elapsed() > FIRST_BYTES_WITHIN && !shared.done.load(Ordering::Acquire) {
                return Err(anyhow!("no audio arrived in {} s", FIRST_BYTES_WITHIN.as_secs()));
            }
            let have = shared.data.lock().unwrap().len();
            if have >= START_AFTER as u64 || shared.done.load(Ordering::Acquire) {
                if have == 0 {
                    let why = shared.failed.lock().unwrap().clone().unwrap_or_else(|| "no audio arrived".into());
                    return Err(anyhow!(why));
                }
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        Ok(Arriving { shared, ext, seconds, id })
    }

    /// A reader for the decoder, from the start of the song.
    pub fn reader(&self) -> ArrivingReader {
        ArrivingReader { shared: self.shared.clone(), pos: 0 }
    }
}

/// After the network goes away mid-song, the download keeps trying this long before it gives up.
const GIVE_UP_AFTER: Duration = Duration::from_secs(120);

/// How one range went.
enum Step {
    /// The whole song is in.
    Done,
    /// This range is in; on to the next.
    More,
}

/// Why a range failed: worth another try (the network dropped, a server hiccup), or not (the
/// link was refused, the song was skipped).
enum Fail {
    Retry(anyhow::Error),
    Stop(anyhow::Error),
    /// The link was refused (403, 410...): a fresh one for the same file may go on.
    Refused(anyhow::Error),
}

fn retry(e: reqwest::Error) -> Fail {
    Fail::Retry(anyhow!("audio: {e}"))
}

/// Fetches the song in ranges, adding each piece as it arrives. When the network drops mid-song
/// it tries again from the byte where it stopped (waiting 1, 2, 4... up to 10 s between tries,
/// for up to two minutes), so the song goes on once the network is back. A song nobody plays any
/// more (skipped before it was all in) stops downloading and its memory is let go; it isn't
/// cached.
///
/// A link YouTube stops taking in the middle of the song (it cuts some after their first part,
/// or it expired) is swapped for a fresh one of the same file from another client (then from
/// yt-dlp), up to [`RENEWALS`] times, and the song goes on from the same byte. Without that the
/// decoder ran dry and the player went on to the next song 10 to 30 s in.
async fn fetch(mut url: String, mut headers: Vec<(String, String)>, shared: &Arc<Shared>, id: &str) -> Result<()> {
    let nobody_listens = || Arc::strong_count(shared) == 1;
    let mut pos = 0u64;
    let mut down_since: Option<std::time::Instant> = None;
    let mut tries = 0u32;
    let mut renewed = 0u32;
    let mut skip: Vec<String> = Vec::new();
    loop {
        match fetch_range(&url, &headers, shared, &mut pos).await {
            Ok(Step::Done) => return Ok(()),
            Ok(Step::More) => {
                down_since = None;
                tries = 0;
            }
            Err(Fail::Stop(e)) => return Err(e),
            Err(Fail::Refused(e)) => {
                if pos == 0 || renewed >= RENEWALS || nobody_listens() {
                    return Err(e);
                }
                renewed += 1;
                match renewed_link(id, shared.total.load(Ordering::Relaxed), &mut skip).await {
                    Some((u, h)) => {
                        url = u;
                        headers = h;
                    }
                    None => return Err(e),
                }
            }
            Err(Fail::Retry(e)) => {
                let since = *down_since.get_or_insert_with(std::time::Instant::now);
                if since.elapsed() > GIVE_UP_AFTER || nobody_listens() {
                    return Err(e);
                }
                tries += 1;
                let wait = Duration::from_secs(1u64 << tries.min(4)).min(Duration::from_secs(10));
                let until = std::time::Instant::now() + wait;
                while std::time::Instant::now() < until {
                    if nobody_listens() {
                        return Err(anyhow!("skipped"));
                    }
                    tokio::time::sleep(Duration::from_millis(250)).await;
                }
            }
        }
    }
}

/// One range from `pos` on; `pos` moves with every byte that arrives, so a retry goes on from there.
async fn fetch_range(url: &str, headers: &[(String, String)], shared: &Arc<Shared>, pos: &mut u64) -> std::result::Result<Step, Fail> {
    let nobody_listens = || Arc::strong_count(shared) == 1;
    let client = http();
    {
        let total = shared.total.load(Ordering::Relaxed);
        if total > 0 && *pos >= total {
            return Ok(Step::Done);
        }
        if nobody_listens() {
            return Err(Fail::Stop(anyhow!("skipped")));
        }
        let size = if *pos == 0 { FIRST_RANGE } else { RANGE };
        let end = if total > 0 { (*pos + size).min(total) } else { *pos + size } - 1;
        let mut req = client.get(url).header("Range", format!("bytes={}-{end}", *pos));
        for (k, v) in headers {
            req = req.header(k.as_str(), v.as_str());
        }
        let resp = req.send().await.map_err(retry)?;
        let status = resp.status();
        // A refused or gone link won't get better by asking again; a server hiccup might.
        if status.is_server_error() || status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            return Err(Fail::Retry(anyhow!("audio: HTTP {status}")));
        }
        if status.is_client_error() {
            return Err(Fail::Refused(anyhow!("audio: HTTP {status}")));
        }
        let mut resp = resp.error_for_status().map_err(|e| Fail::Stop(anyhow!("audio: {e}")))?;
        let whole = resp.status() == reqwest::StatusCode::OK;
        if let Some(t) = resp
            .headers()
            .get("content-range")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.rsplit('/').next())
            .and_then(|v| v.parse::<u64>().ok())
        {
            let had = shared.total.load(Ordering::Relaxed);
            if had > 0 && t != had {
                // A fresh link to another file (another format or quality): its bytes wouldn't
                // line up with what has arrived.
                return Err(Fail::Refused(anyhow!("audio: the new link is another file ({t} bytes, not {had})")));
            }
            shared.total.store(t, Ordering::Relaxed);
            // The whole size at once: a growing buffer would take up to twice the song.
            let mut data = shared.data.lock().unwrap();
            data.reserve(t);
        }
        if whole && *pos > 0 {
            // A whole-song answer to a request for the middle: what arrived would come twice.
            return Err(Fail::Stop(anyhow!("audio: the server can't go on from the middle")));
        }
        let before = *pos;
        while let Some(chunk) = resp.chunk().await.map_err(retry)? {
            shared.data.lock().unwrap().append(&chunk).map_err(|e| Fail::Stop(anyhow!("audio storage: {e}")))?;
            *pos += chunk.len() as u64;
            shared.arrived.notify_all();
            if nobody_listens() {
                return Err(Fail::Stop(anyhow!("skipped")));
            }
        }
        if whole {
            // The server sent the whole song at once.
            shared.total.store(*pos, Ordering::Relaxed);
            return Ok(Step::Done);
        }
        if *pos == before {
            return Err(Fail::Retry(anyhow!("audio stopped at {} bytes", *pos)));
        }
        Ok(Step::More)
    }
}

/// How many fresh links one song may get after its link was refused partway.
const RENEWALS: u32 = 4;

/// A fresh link for a YouTube song's same file (the same size, so its bytes line up), when the
/// one in use was refused mid-song. The client that gave the refused link is skipped (and counted
/// as refused, so the next songs ask another first); when no other client has the same file,
/// yt-dlp's link is tried (its size is checked on the first answer, see [`fetch_range`]).
async fn renewed_link(id: &str, total: u64, skip: &mut Vec<String>) -> Option<(String, Vec<(String, String)>)> {
    // The tests' fresh links (a local server's), in order.
    #[cfg(test)]
    if let Some(u) = tests::RENEWALS_GIVEN.lock().unwrap().pop() {
        return Some((u, Vec::new()));
    }
    if total == 0 || !crate::is_youtube(id) {
        return None;
    }
    if let Some(c) = crate::innertube::refused_midway(id)
        && !skip.contains(&c)
    {
        skip.push(c);
    }
    const YTDLP: &str = "yt-dlp";
    if !skip.iter().any(|c| c == YTDLP) {
        // Other clients, one after another, until one has the same file.
        for _ in 0..4 {
            let Ok(a) = crate::innertube::audio_skipping(id, skip).await else { break };
            if a.size == Some(total) {
                return Some((a.url, vec![("User-Agent".to_string(), a.user_agent.to_string())]));
            }
            crate::innertube::forget(id);
            skip.push(a.client);
        }
        skip.push(YTDLP.into());
        if let Ok((url, headers, ..)) = crate::stream::ytdlp_link(id).await {
            return Some((url, headers));
        }
    }
    None
}

fn http() -> &'static reqwest::Client {
    static C: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    // A download that stops sending for 20 s fails instead of waiting forever.
    C.get_or_init(|| {
        reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .read_timeout(Duration::from_secs(20))
            .build()
            .expect("http client")
    })
}

/// Reads what has arrived; waits when it's ahead of the download.
pub struct ArrivingReader {
    shared: Arc<Shared>,
    pos: u64,
}

impl Read for ArrivingReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() { return Ok(0); }
        let mut data = self.shared.data.lock().unwrap();
        loop {
            let have = data.len();
            if self.pos < have {
                let n = buf.len().min((have - self.pos) as usize);
                let read = data.read_at(self.pos, &mut buf[..n])?;
                self.pos += read as u64;
                return Ok(read);
            }
            if self.shared.done.load(Ordering::Acquire) {
                return match self.shared.failed.lock().unwrap().clone() {
                    Some(e) => Err(io::Error::other(e)),
                    None => Ok(0),
                };
            }
            data = self.shared.arrived.wait_timeout(data, Duration::from_millis(200)).unwrap().0;
        }
    }
}

impl Seek for ArrivingReader {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let total = self.shared.total.load(Ordering::Relaxed);
        let target = match to {
            SeekFrom::Start(p) => p as i64,
            SeekFrom::Current(d) => self.pos as i64 + d,
            SeekFrom::End(d) if total > 0 => total as i64 + d,
            SeekFrom::End(_) => return Err(io::Error::new(io::ErrorKind::Unsupported, "size not known yet")),
        };
        if target < 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "seek before start"));
        }
        // Past what has arrived is fine: reads wait until the download gets there.
        self.pos = target as u64;
        Ok(self.pos)
    }
}

impl MediaSource for ArrivingReader {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.shared.total.load(Ordering::Relaxed)).filter(|t| *t > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    /// Fresh links [`renewed_link`] hands out in the tests (the last first).
    pub(super) static RENEWALS_GIVEN: Mutex<Vec<String>> = Mutex::new(Vec::new());

    /// Like [`serve`], but every range after the first is refused (HTTP 403), as YouTube does to
    /// some links partway through a song.
    fn serve_refusing(data: Arc<Vec<u8>>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for conn in listener.incoming() {
                let Ok(mut conn) = conn else { continue };
                let data = data.clone();
                std::thread::spawn(move || {
                    let mut reader = BufReader::new(conn.try_clone().unwrap());
                    let mut range = None;
                    loop {
                        let mut line = String::new();
                        if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                            break;
                        }
                        if let Some(r) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
                            let (a, b) = r.trim().split_once('-').unwrap();
                            range = Some((a.parse::<usize>().unwrap(), b.parse::<usize>().unwrap()));
                        }
                    }
                    let (a, b) = range.unwrap_or((0, data.len() - 1));
                    if a > 0 {
                        let _ = conn.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                        return;
                    }
                    let b = b.min(data.len() - 1);
                    let head = format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {a}-{b}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        data.len(),
                        b - a + 1
                    );
                    let _ = conn.write_all(head.as_bytes());
                    let _ = conn.write_all(&data[a..=b]);
                });
            }
        });
        format!("http://{addr}/audio")
    }

    /// The link is refused partway: the first fresh link is to another file (another size) and is
    /// passed over, the next one is right, and the whole song arrives, byte for byte.
    #[tokio::test]
    async fn a_link_refused_partway_is_replaced() {
        let data: Arc<Vec<u8>> = Arc::new((0..(10 << 20) + 321).map(|i| (i * 13 % 247) as u8).collect());
        let other: Arc<Vec<u8>> = Arc::new(vec![1u8; (7 << 20) + 5]);
        let refusing = serve_refusing(data.clone());
        let wrong_file = serve(other);
        let right = serve(data.clone());
        // Handed out last first: the wrong file, then the right one.
        *RENEWALS_GIVEN.lock().unwrap() = vec![right, wrong_file];
        let dir = std::env::temp_dir().join(format!("rym-arriving-refused-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let a = Arriving::start(refusing, Vec::new(), "webm".into(), None, dir.join("song.webm")).await.unwrap();
        let all = tokio::task::spawn_blocking(move || {
            let mut r = a.reader();
            let mut all = Vec::new();
            r.read_to_end(&mut all).unwrap();
            all
        })
        .await
        .unwrap();
        assert!(all == *data, "{} of {} bytes after the link was refused", all.len(), data.len());
        assert!(RENEWALS_GIVEN.lock().unwrap().is_empty(), "both fresh links were asked for");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A local server answering `Range` requests slowly, a piece at a time. No internet involved.
    fn serve(data: Arc<Vec<u8>>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for conn in listener.incoming() {
                let Ok(mut conn) = conn else { continue };
                let data = data.clone();
                std::thread::spawn(move || {
                    let mut reader = BufReader::new(conn.try_clone().unwrap());
                    let mut range = None;
                    loop {
                        let mut line = String::new();
                        if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                            break;
                        }
                        if let Some(r) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
                            let (a, b) = r.trim().split_once('-').unwrap();
                            range = Some((a.parse::<usize>().unwrap(), b.parse::<usize>().unwrap()));
                        }
                    }
                    let (a, b) = range.unwrap_or((0, data.len() - 1));
                    let b = b.min(data.len() - 1);
                    let head = format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {a}-{b}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        data.len(),
                        b - a + 1
                    );
                    let _ = conn.write_all(head.as_bytes());
                    for piece in data[a..=b].chunks(64 << 10) {
                        let _ = conn.write_all(piece);
                        std::thread::sleep(Duration::from_millis(5));
                    }
                });
            }
        });
        format!("http://{addr}/audio")
    }

    /// Like [`serve`], but the first `cuts` answers stop halfway through (the network dropping).
    fn serve_dropping(data: Arc<Vec<u8>>, cuts: usize) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let left = Arc::new(std::sync::atomic::AtomicUsize::new(cuts));
        std::thread::spawn(move || {
            for conn in listener.incoming() {
                let Ok(mut conn) = conn else { continue };
                let (data, left) = (data.clone(), left.clone());
                std::thread::spawn(move || {
                    let mut reader = BufReader::new(conn.try_clone().unwrap());
                    let mut range = None;
                    loop {
                        let mut line = String::new();
                        if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                            break;
                        }
                        if let Some(r) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
                            let (a, b) = r.trim().split_once('-').unwrap();
                            range = Some((a.parse::<usize>().unwrap(), b.parse::<usize>().unwrap()));
                        }
                    }
                    let (a, b) = range.unwrap_or((0, data.len() - 1));
                    let b = b.min(data.len() - 1);
                    let head = format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {a}-{b}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        data.len(),
                        b - a + 1
                    );
                    let _ = conn.write_all(head.as_bytes());
                    let cut = a > 0 && left.try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1)).is_ok();
                    let send = if cut { &data[a..a + (b - a + 1) / 2] } else { &data[a..=b] };
                    let _ = conn.write_all(send);
                    // A cut answer just closes: fewer bytes than it promised.
                });
            }
        });
        format!("http://{addr}/audio")
    }

    #[tokio::test]
    async fn goes_on_after_the_network_drops() {
        let data: Arc<Vec<u8>> = Arc::new((0..(9 << 20) + 123).map(|i| (i * 7 % 253) as u8).collect());
        let url = serve_dropping(data.clone(), 2);
        let dir = std::env::temp_dir().join(format!("rym-arriving-drop-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let a = Arriving::start(url, Vec::new(), "webm".into(), None, dir.join("song.webm")).await.unwrap();
        let all = tokio::task::spawn_blocking(move || {
            let mut r = a.reader();
            let mut all = Vec::new();
            r.read_to_end(&mut all).unwrap();
            all
        })
        .await
        .unwrap();
        assert!(all == *data, "{} of {} bytes after two drops", all.len(), data.len());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn disabled_cache_does_not_keep_streamed_song() {
        let data: Arc<Vec<u8>> = Arc::new((0..(1 << 20)).map(|i| (i % 251) as u8).collect());
        let dir = std::env::temp_dir().join(format!("rym-no-cache-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let cache = dir.join("song.webm");
        let stream = Arriving::start_with_mode(serve(data.clone()), Vec::new(), "webm".into(), None, cache.clone(), false, false).await.unwrap();
        let mut reader = stream.reader();
        let got = tokio::task::spawn_blocking(move || { let mut out = Vec::new(); reader.read_to_end(&mut out).unwrap(); out }).await.unwrap();
        assert_eq!(got, *data);
        drop(stream);
        for _ in 0..200 {
            if std::fs::read_dir(&dir).unwrap().next().is_none() { break; }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(!cache.exists());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn disk_stream_reads_seeks_and_cleans_its_temporary_file() {
        let data: Arc<Vec<u8>> = Arc::new((0..(2 << 20) + 777).map(|i| (i * 11 % 251) as u8).collect());
        let dir = std::env::temp_dir().join(format!("rym-disk-stream-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let cache = dir.join("song.webm");
        let stream = Arriving::start_with_mode(serve(data.clone()), Vec::new(), "webm".into(), None, cache.clone(), false, true).await.unwrap();
        let temp = match &*stream.shared.data.lock().unwrap() {
            Storage::Disk { path, .. } => path.clone(),
            Storage::Memory(_) => panic!("disk mode used RAM"),
        };
        let mut reader = stream.reader();
        let (bytes, slice) = tokio::task::spawn_blocking(move || {
            reader.seek(SeekFrom::Start(1 << 20)).unwrap();
            let mut slice = [0; 32];
            reader.read_exact(&mut slice).unwrap();
            reader.seek(SeekFrom::Start(0)).unwrap();
            let mut bytes = Vec::new();
            reader.read_to_end(&mut bytes).unwrap();
            (bytes, slice)
        }).await.unwrap();
        assert_eq!(bytes, *data);
        assert_eq!(&slice, &data[1 << 20..(1 << 20) + 32]);
        for _ in 0..200 {
            if cache.exists() { break; }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(std::fs::read(&cache).unwrap(), *data);
        drop(stream);
        for _ in 0..200 {
            if !temp.exists() { break; }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(!temp.exists(), "temporary stream was not removed");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn plays_while_it_arrives_then_keeps_the_file() {
        let data: Arc<Vec<u8>> = Arc::new((0..(6 << 20) + 777).map(|i| (i * 11 % 251) as u8).collect());
        let url = serve(data.clone());
        let dir = std::env::temp_dir().join(format!("rym-arriving-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("song.webm");
        let started = std::time::Instant::now();
        let a = Arriving::start_with_mode(url, Vec::new(), "webm".into(), None, file.clone(), true, true).await.unwrap();
        // Ready to play long before the whole song is in.
        assert!(!a.shared.done.load(Ordering::Acquire), "returned only after the whole song: {:?}", started.elapsed());
        // The reader gives the whole song, waiting where it's ahead, and can jump around.
        let (all, jumped) = tokio::task::spawn_blocking(move || {
            let mut r = a.reader();
            let mut all = Vec::new();
            r.read_to_end(&mut all).unwrap();
            r.seek(SeekFrom::Start(3 << 20)).unwrap();
            let mut ten = [0u8; 10];
            r.read_exact(&mut ten).unwrap();
            (all, ten)
        })
        .await
        .unwrap();
        assert!(all == *data, "{} of {} bytes", all.len(), data.len());
        assert_eq!(jumped[..], data[3 << 20..(3 << 20) + 10]);
        // Saved for next time.
        for _ in 0..100 {
            if file.exists() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(std::fs::read(&file).unwrap().len(), data.len());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
