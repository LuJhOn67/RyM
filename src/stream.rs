//! Fetches a song's audio into the local cache. The link comes from YouTube's player API
//! ([`crate::innertube`]) or yt-dlp, and the audio downloads over several connections at once.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow};

/// A song's link, the headers its stream wants, its file type and length.
type Found = (String, Vec<(String, String)>, String, Option<f32>);

static MEDIA_CACHE: AtomicBool = AtomicBool::new(false);
pub fn set_media_cache(enabled: bool) { MEDIA_CACHE.store(enabled, Ordering::Release); }
pub fn media_cache_enabled() -> bool { MEDIA_CACHE.load(Ordering::Acquire) }

/// Links looked up before they're needed (the first songs of a page that just opened), so a tap
/// starts the download at once instead of asking YouTube first. Links last hours; kept for one.
const LINK_LIFE: Duration = Duration::from_secs(60 * 60);

fn ahead() -> &'static Mutex<HashMap<String, (Found, Instant)>> {
    static M: OnceLock<Mutex<HashMap<String, (Found, Instant)>>> = OnceLock::new();
    M.get_or_init(Default::default)
}

/// A link looked up ahead for this song, if it's still fresh (taken: each is used once).
fn take_ahead(video_id: &str) -> Option<Found> {
    let mut m = ahead().lock().ok()?;
    m.retain(|_, (_, at)| at.elapsed() < LINK_LIFE);
    m.remove(video_id).map(|(f, _)| f)
}

/// Looks up the links of songs about to be tapped (the first few of a page), two at a time.
/// Skipped with the yt-dlp source: each lookup is a whole yt-dlp run.
pub async fn look_ahead(video_ids: Vec<String>) {
    if SOURCE.load(Ordering::Relaxed) == 1 {
        return;
    }
    static LIMIT: OnceLock<tokio::sync::Semaphore> = OnceLock::new();
    let limit = LIMIT.get_or_init(|| tokio::sync::Semaphore::new(2));
    let wanted: Vec<String> = video_ids
        .into_iter()
        .filter(|id| crate::is_youtube(id) && !id.is_empty() && cached(id).is_none() && !ahead().lock().is_ok_and(|m| m.contains_key(id)))
        .take(4)
        .collect();
    let mut jobs = tokio::task::JoinSet::new();
    for id in wanted {
        jobs.spawn(async move {
            let Ok(_turn) = limit.acquire().await else { return };
            if let Ok(found) = innertube_link(&id).await
                && let Ok(mut m) = ahead().lock()
            {
                m.insert(id, (found, Instant::now()));
            }
        });
    }
    while jobs.join_next().await.is_some() {}
}

/// Connections a song downloads over at once, and the piece size in MB (0 = open: the song is
/// split evenly over the connections). Set from the settings.
static CONNECTIONS: AtomicU8 = AtomicU8::new(8);
static PIECE_MB: AtomicU8 = AtomicU8::new(0);

pub fn download_parallel(connections: u8, piece_mb: u8) {
    CONNECTIONS.store(connections.clamp(1, 16), Ordering::Relaxed);
    PIECE_MB.store(piece_mb, Ordering::Relaxed);
}

/// The first request is small: it tells the song's size so the rest can be split up.
const FIRST: u64 = 256 << 10;

/// Set from the "Audio source" setting (see [`crate::config::Source`]).
static SOURCE: AtomicU8 = AtomicU8::new(0);

/// Downloads in the best quality through yt-dlp (else the playback file); set from the settings.
static DOWNLOAD_BEST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// "Prefer lossless (FLAC)": the Internet Archive's FLAC first, when it has the song.
static LOSSLESS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn prefer_lossless(on: bool) {
    LOSSLESS.store(on, Ordering::Relaxed);
}

pub fn download_best(best: bool) {
    DOWNLOAD_BEST.store(best, Ordering::Relaxed);
    crate::innertube::prefer_best(best);
}

/// Which way songs are fetched; the apps call this with their setting.
pub fn use_source(source: crate::config::Source) {
    use crate::config::Source;
    // Without yt-dlp there is one way left to fetch a song.
    let source = if crate::python_off() { Source::InnerTube } else { source };
    SOURCE.store(match source { Source::Auto => 0, Source::YtDlp => 1, Source::InnerTube => 2 }, Ordering::Relaxed);
}

pub fn cache_dir() -> PathBuf {
    crate::data_dir().join("cache")
}

/// Keeps the downloaded songs under `limit_gb` (0: no limit): the ones played longest ago go
/// first, with their notes (.secs, .loud); `keep` (the playing song) stays. Returns the bytes freed.
pub fn trim_cache(limit_gb: u32, keep: &str) -> u64 {
    if !media_cache_enabled() || limit_gb == 0 {
        return 0;
    }
    trim_dir(&cache_dir(), limit_gb as u64 * 1024 * 1024 * 1024, keep)
}

/// "Clear cache": every played song kept on disk goes (with its notes), except `keep` (the
/// playing one); the bytes freed. Downloads (in Music) and the lyrics stay.
pub fn clear_cache(keep: &str) -> u64 {
    trim_dir(&cache_dir(), 0, keep)
}

/// How much the played songs kept on disk take (bytes).
pub fn cache_size() -> u64 {
    let Ok(entries) = std::fs::read_dir(cache_dir()) else { return 0 };
    entries.flatten().filter(|e| e.path().is_file()).filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum()
}

/// Bytes as "1.4 GB" or "320 MB".
pub fn size_text(bytes: u64) -> String {
    let mb = bytes as f64 / (1024.0 * 1024.0);
    if mb >= 1024.0 { format!("{:.1} GB", mb / 1024.0) } else { format!("{mb:.0} MB") }
}

fn trim_dir(dir: &Path, limit: u64, keep: &str) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else { return 0 };
    let mut songs: Vec<(std::time::SystemTime, u64, PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            let ext = p.extension()?.to_str()?.to_string();
            if !["flac", "webm", "m4a", "opus", "mp4", "mp3"].contains(&ext.as_str()) {
                return None;
            }
            let m = e.metadata().ok()?;
            // Last played: the newer of written and read.
            let when = m.accessed().ok().max(m.modified().ok())?;
            Some((when, m.len(), p))
        })
        .collect();
    let mut total: u64 = songs.iter().map(|s| s.1).sum();
    if total <= limit {
        return 0;
    }
    songs.sort_by_key(|s| s.0);
    let mut freed = 0;
    for (_, size, path) in songs {
        if total <= limit {
            break;
        }
        let id = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_string();
        if id == keep {
            continue;
        }
        if std::fs::remove_file(&path).is_ok() {
            for side in ["secs", "loud"] {
                let _ = std::fs::remove_file(dir.join(format!("{id}.{side}")));
            }
            total -= size;
            freed += size;
        }
    }
    freed
}

/// Already-downloaded file for this video, if any (a song on this device is its own file).
pub fn cached(video_id: &str) -> Option<PathBuf> {
    if !media_cache_enabled() { return None; }
    if let Some(p) = crate::local::path_of(video_id) {
        return p.is_file().then_some(p);
    }
    let dir = cache_dir();
    ["flac", "webm", "m4a", "opus", "mp4", "mp3"]
        .iter()
        .map(|ext| dir.join(format!("{video_id}.{ext}")))
        .find(|p| p.exists())
}

/// Song length saved by an earlier download, in seconds.
pub fn cached_duration(video_id: &str) -> Option<f32> {
    if !media_cache_enabled() { return None; }
    std::fs::read_to_string(cache_dir().join(format!("{video_id}.secs"))).ok()?.trim().parse().ok()
}

/// A song ready to play: a file in the cache, or one still arriving that plays while it downloads.
#[derive(Debug, Clone)]
pub enum Playable {
    File(PathBuf),
    Temporary(Arc<TemporaryAudio>),
    Arriving(crate::arriving::Arriving),
}

#[derive(Debug)]
struct TemporaryDirectory(PathBuf);
impl Drop for TemporaryDirectory {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}
#[derive(Debug)]
pub struct TemporaryAudio { pub path: PathBuf, _directory: TemporaryDirectory }

async fn temporary_audio(video_id: &str) -> Result<Arc<TemporaryAudio>> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let directory = loop {
        let dir = std::env::temp_dir().join(format!("rym-audio-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        match std::fs::create_dir(&dir) {
            Ok(()) => break dir,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    };
    let guard = TemporaryDirectory(directory);
    let path = download(video_id, &guard.0, false).await?;
    Ok(Arc::new(TemporaryAudio { path, _directory: guard }))
}

/// Opens a song, as FLAC first when "Prefer lossless" is on and the Internet Archive has it (kept
/// in the cache like any song); YouTube otherwise.
pub async fn open_track(t: crate::api::Track) -> Result<Playable> {
    if LOSSLESS.load(Ordering::Relaxed) && crate::is_youtube(&t.video_id) {
        let path = cache_dir().join(format!("{}.flac", t.video_id));
        if media_cache_enabled() && path.is_file() {
            return Ok(Playable::File(path));
        }
        if let Ok(Some(f)) = tokio::time::timeout(std::time::Duration::from_secs(8), crate::lossless::find(&t)).await {
            let _ = tokio::fs::create_dir_all(cache_dir()).await;
            if let Ok(a) = crate::arriving::Arriving::start(f.url, Vec::new(), "flac".into(), f.secs, path).await {
                return Ok(Playable::Arriving(a));
            }
        }
    }
    open(t.video_id).await
}

/// The song plays lossless: a FLAC file (on this computer or cached) or a FLAC stream.
pub fn is_lossless(p: &Playable) -> bool {
    match p {
        Playable::File(path) => path.extension().is_some_and(|e| e.eq_ignore_ascii_case("flac")),
        Playable::Temporary(file) => file.path.extension().is_some_and(|e| e.eq_ignore_ascii_case("flac")),
        Playable::Arriving(a) => a.ext == "flac",
    }
}

/// Opens a song for playback: the cached file, or the stream, ready after its first 128 KB (the
/// rest keeps downloading and is cached when done). In the default mode a link YouTube refuses
/// from InnerTube is fetched again through yt-dlp.
pub async fn open(video_id: String) -> Result<Playable> {
    if let Some(p) = cached(&video_id) {
        return Ok(Playable::File(p));
    }
    // SoundCloud sends songs in pieces (HLS): they're joined, then the song plays.
    if crate::soundcloud::is_soundcloud(&video_id) {
        if !media_cache_enabled() { return Ok(Playable::Temporary(temporary_audio(&video_id).await?)); }
        return Ok(Playable::File(fetch(video_id).await?));
    }
    let dir = cache_dir();
    tokio::fs::create_dir_all(&dir).await?;
    let start = |(url, headers, ext, secs): Found| {
        let save_to = dir.join(format!("{video_id}.{ext}"));
        if media_cache_enabled() && let Some(secs) = secs {
            let _ = std::fs::write(dir.join(format!("{video_id}.secs")), secs.to_string());
        }
        crate::arriving::Arriving::start(url, headers, ext, secs, save_to)
    };
    // The link looked up ahead when there is one (a fresh lookup if it stopped working).
    let quick = async {
        if let Some(found) = take_ahead(&video_id)
            && let Ok(a) = start(found).await
        {
            return Ok(a);
        }
        // A kept link that no longer opens: forgotten, and another client asked.
        let a = crate::innertube::audio(&video_id).await?;
        match start(found_of(&a)).await {
            Ok(x) => Ok(x),
            Err(e) => {
                crate::innertube::forget(&video_id);
                let b = crate::innertube::audio_skipping(&video_id, std::slice::from_ref(&a.client)).await.map_err(|y| anyhow!("{}: {e}; {y}", a.client))?;
                start(found_of(&b)).await
            }
        }
    };
    let arriving = match SOURCE.load(Ordering::Relaxed) {
        1 => start(ytdlp_link(&video_id).await?).await?,
        2 => quick.await?,
        _ => {
            match quick.await {
                Ok(a) => a,
                Err(e) if is_live(&e) => return Err(e),
                Err(e) => start(ytdlp_link(&video_id).await.map_err(|y| anyhow!("InnerTube: {e}; yt-dlp: {y}"))?).await?,
            }
        }
    };
    Ok(Playable::Arriving(arriving))
}

/// A live broadcast: yt-dlp can't make a song of it either, so it isn't asked (that took 40 s).
fn is_live(e: &anyhow::Error) -> bool {
    e.chain().any(|c| c.to_string().contains(crate::innertube::LIVE))
}

/// The InnerTube link for a song with the header its stream wants, its file type and length.
async fn innertube_link(video_id: &str) -> Result<Found> {
    Ok(found_of(&crate::innertube::audio(video_id).await?))
}

/// YouTube's loudness for each song (`loudnessDb`), kept beside its file in the cache.
fn loudness_map() -> &'static Mutex<HashMap<String, f32>> {
    static M: OnceLock<Mutex<HashMap<String, f32>>> = OnceLock::new();
    M.get_or_init(Default::default)
}

fn keep_loudness(video_id: &str, db: Option<f32>) {
    let Some(db) = db else { return };
    if let Ok(mut m) = loudness_map().lock() {
        m.insert(video_id.to_string(), db);
    }
    if media_cache_enabled() { let _ = std::fs::write(cache_dir().join(format!("{video_id}.loud")), db.to_string()); }
}

/// The song's loudness from YouTube, when it's known (for "Even loudness").
pub fn loudness(video_id: &str) -> Option<f32> {
    if video_id.is_empty() {
        return None;
    }
    if let Some(db) = loudness_map().lock().ok().and_then(|m| m.get(video_id).copied()) {
        return Some(db);
    }
    if !media_cache_enabled() { return None; }
    std::fs::read_to_string(cache_dir().join(format!("{video_id}.loud"))).ok()?.trim().parse().ok()
}

fn found_of(a: &crate::innertube::Audio) -> Found {
    keep_loudness(&a.video_id, a.loudness_db);
    (a.url.clone(), vec![("User-Agent".to_string(), a.user_agent.to_string())], a.ext.to_string(), a.seconds)
}

/// A song's direct link and the headers to send with it, for an outside player (VLC).
pub async fn link(video_id: &str) -> Result<(String, Vec<(String, String)>)> {
    if crate::soundcloud::is_soundcloud(video_id) {
        return match crate::soundcloud::stream(video_id).await {
            Ok(s) => Ok((s.url, Vec::new())),
            Err(e) => ytdlp_link(video_id).await.map(|(url, headers, ..)| (url, headers)).map_err(|y| anyhow!("{e}; yt-dlp: {y}")),
        };
    }
    let (url, headers, ..) = match SOURCE.load(Ordering::Relaxed) {
        1 => ytdlp_link(video_id).await?,
        2 => innertube_link(video_id).await?,
        _ => match innertube_link(video_id).await {
            Ok(l) => l,
            Err(e) if is_live(&e) => return Err(e),
            Err(e) => ytdlp_link(video_id).await.map_err(|y| anyhow!("InnerTube: {e}; yt-dlp: {y}"))?,
        },
    };
    Ok((url, headers))
}

pub async fn fetch(video_id: String) -> Result<PathBuf> {
    if let Some(p) = cached(&video_id) {
        return Ok(p);
    }
    // Download into a private folder, then move into the cache: a prefetch and a play of the
    // same song can run at once, and the cache must never expose a half-written file.
    static SEQ: AtomicU32 = AtomicU32::new(0);
    let dir = cache_dir();
    let tmp = dir.join(format!(".dl-{}-{}", std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed)));
    tokio::fs::create_dir_all(&tmp).await?;
    let result = download(&video_id, &tmp, true).await.and_then(|p| {
        let name = p.file_name().ok_or_else(|| anyhow!("bad file name"))?;
        let dest = dir.join(name);
        if !dest.exists() {
            std::fs::rename(&p, &dest)?;
        }
        Ok(dest)
    });
    let _ = tokio::fs::remove_dir_all(&tmp).await;
    result
}

/// Saves a song as a file in the Music folder: `Music\RymPlayer\Artist - Title.ext`.
pub async fn save_to_music(video_id: &str, artist: &str, title: &str) -> Result<PathBuf> {
    save_to_music_as(video_id, artist, title, DOWNLOAD_BEST.load(Ordering::Relaxed)).await
}

/// Like [`save_to_music`], fast (`best` false: the file playback uses) or at the best quality, as
/// picked for this one download.
pub async fn save_to_music_as(video_id: &str, artist: &str, title: &str, best: bool) -> Result<PathBuf> {
    // Already a file here: copying it onto itself would empty it.
    if let Some(p) = crate::local::path_of(video_id) {
        return Ok(p);
    }
    let dir = music_dir();
    tokio::fs::create_dir_all(&dir).await?;
    let name = file_name(artist, title);
    if !best || crate::soundcloud::is_soundcloud(video_id) {
        // Fast: the same file playback uses (in seconds, about 160 kbps).
        let temporary = if media_cache_enabled() { None } else { Some(temporary_audio(video_id).await?) };
        let src = if let Some(t) = &temporary { t.path.clone() } else { fetch(video_id.to_string()).await? };
        let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("webm");
        let dest = dir.join(format!("{name}.{ext}"));
        tokio::fs::copy(&src, &dest).await?;
        return Ok(dest);
    }
    let (_, path) = from_youtube(video_id, &dir.join(&name), true).await?;
    Ok(path)
}

/// Where downloads go: Music/RymPlayer.
pub fn music_dir() -> PathBuf {
    directories::UserDirs::new().and_then(|d| d.audio_dir().map(PathBuf::from)).unwrap_or_else(|| PathBuf::from(".")).join("RymPlayer")
}

/// The song's file in Music/RymPlayer, when it was downloaded before.
pub fn downloaded(artist: &str, title: &str) -> Option<PathBuf> {
    let name = file_name(artist, title);
    ["webm", "m4a", "opus", "mka", "mp4", "mp3", "ogg"].iter().map(|e| music_dir().join(format!("{name}.{e}"))).find(|p| p.is_file())
}

/// How a batch download is going.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Batch {
    /// Songs handled so far (saved, already there, or failed) out of `total`.
    pub done: usize,
    pub total: usize,
    pub saved: usize,
    pub skipped: usize,
    pub failed: usize,
}

impl Batch {
    pub fn finished(&self) -> bool {
        self.done >= self.total
    }
}

/// Downloads songs to Music/RymPlayer one after another (each over several connections),
/// skipping ones already there; `progress` hears after every song.
pub async fn download_many(tracks: Vec<crate::api::Track>, mut progress: impl FnMut(Batch)) -> Batch {
    let mut b = Batch { total: tracks.len(), ..Batch::default() };
    progress(b);
    for t in tracks {
        if t.link.is_some() || crate::local::is_local(&t.video_id) || downloaded(&t.artist, &t.title).is_some() {
            b.skipped += 1;
        } else if save_to_music(&t.video_id, &t.artist, &t.title).await.is_ok() {
            b.saved += 1;
        } else {
            b.failed += 1;
        }
        b.done += 1;
        progress(b);
    }
    b
}

fn http() -> &'static reqwest::Client {
    static C: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    // No overall timeout: a range can take a while on a slow connection.
    C.get_or_init(|| reqwest::Client::builder().connect_timeout(Duration::from_secs(10)).build().expect("http client"))
}

/// Writes `url` to `path`. A small first request tells the size; the rest is split into pieces
/// fetched over several connections at once, each written at its place in the file. The app sets
/// no speed limit: YouTube limits each connection, so more connections use more of the line.
async fn save(url: &str, headers: &[(String, String)], path: &Path) -> Result<()> {
    let file = Arc::new(std::fs::File::create(path)?);
    let Some(total) = piece(url, headers, 0, FIRST, &file).await? else {
        return Ok(()); // the server sent the whole song at once
    };
    file.set_len(total)?;
    if total <= FIRST {
        return Ok(());
    }
    let connections = CONNECTIONS.load(Ordering::Relaxed).max(1) as u64;
    let size = match PIECE_MB.load(Ordering::Relaxed) {
        0 => (total - FIRST).div_ceil(connections).max(FIRST),
        mb => (mb as u64) << 20,
    };
    let next = Arc::new(AtomicU64::new(FIRST));
    let workers: Vec<_> = (0..connections)
        .map(|_| {
            let (url, headers, file, next) = (url.to_string(), headers.to_vec(), file.clone(), next.clone());
            tokio::spawn(async move {
                loop {
                    let start = next.fetch_add(size, Ordering::Relaxed);
                    if start >= total {
                        return Ok::<(), anyhow::Error>(());
                    }
                    piece(&url, &headers, start, size.min(total - start), &file).await?;
                }
            })
        })
        .collect();
    for w in workers {
        w.await??;
    }
    Ok(())
}

/// Writes bytes `[start, start + len)` of `url` at their place in the file, asking again from
/// where an answer stopped early. Returns the file's size, or None when the server ignored the
/// range and sent the whole file (then it's all written).
async fn piece(url: &str, headers: &[(String, String)], start: u64, len: u64, file: &std::fs::File) -> Result<Option<u64>> {
    let end = start + len;
    let mut pos = start;
    let mut total = None;
    while pos < end {
        let mut req = http().get(url).header("Range", format!("bytes={pos}-{}", end - 1));
        for (k, v) in headers {
            req = req.header(k.as_str(), v.as_str());
        }
        let mut resp = req.send().await?.error_for_status().map_err(|e| anyhow!("audio download: {e}"))?;
        if resp.status() == reqwest::StatusCode::OK {
            let mut at = 0;
            while let Some(chunk) = resp.chunk().await? {
                write_at(file, &chunk, at)?;
                at += chunk.len() as u64;
            }
            return Ok(None);
        }
        total = resp
            .headers()
            .get("content-range")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.rsplit('/').next())
            .and_then(|v| v.parse().ok())
            .or(total);
        let before = pos;
        while let Some(chunk) = resp.chunk().await? {
            let take = chunk.len().min((end - pos) as usize);
            write_at(file, &chunk[..take], pos)?;
            pos += take as u64;
            if pos >= end {
                break;
            }
        }
        if pos == before {
            return Err(anyhow!("audio download stopped at {pos} bytes"));
        }
    }
    total.map(Some).ok_or_else(|| anyhow!("the server didn't say the song's size"))
}

/// Writes `buf` at `offset` without moving a shared position, so connections can write at once.
fn write_at(file: &std::fs::File, buf: &[u8], offset: u64) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::FileExt;
        let mut done = 0;
        while done < buf.len() {
            done += file.seek_write(&buf[done..], offset + done as u64)?;
        }
        Ok(())
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::FileExt;
        file.write_all_at(buf, offset)
    }
}

pub(crate) fn part_of(path: &Path) -> PathBuf {
    PathBuf::from(format!("{}.part", path.display()))
}

/// [`save`] through a ".part" file: a download that fails leaves no half song, and whatever was
/// there before.
async fn save_link(url: &str, headers: &[(String, String)], path: &Path) -> Result<()> {
    let part = part_of(path);
    let done = match save(url, headers, &part).await {
        Ok(()) => std::fs::rename(&part, path).map_err(anyhow::Error::from),
        Err(e) => Err(e),
    };
    if done.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    done
}

/// yt-dlp wants a Netscape cookie file; this converts the browser's `Cookie:` header.
pub(crate) fn write_cookie_file(header: &str, path: &Path) -> Result<()> {
    let mut out = String::from("# Netscape HTTP Cookie File\n");
    for pair in header.split(';') {
        let Some((name, value)) = pair.trim().split_once('=') else { continue };
        out.push_str(&format!(".youtube.com\tTRUE\t/\tTRUE\t2147483647\t{name}\t{value}\n"));
    }
    std::fs::write(path, out)?;
    // Owner-only, like the saved sign-in itself (other users on Linux could read it).
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

/// "Artist - Title" with the characters Windows refuses in file names replaced.
fn file_name(artist: &str, title: &str) -> String {
    let clean: String = format!("{artist} - {title}")
        .chars()
        .map(|c| if "<>:\"/\\|?*".contains(c) || c.is_control() { '_' } else { c })
        .collect();
    clean.trim().trim_end_matches('.').to_string()
}

async fn download(video_id: &str, dir: &Path, keep_metadata: bool) -> Result<PathBuf> {
    let base = dir.join(video_id);
    let source = if crate::soundcloud::is_soundcloud(video_id) { 3 } else { SOURCE.load(Ordering::Relaxed) };
    let (secs, path) = if source == 3 {
        match crate::soundcloud::download(video_id, &base).await {
            Ok(found) => found,
            Err(e) => ytdlp(video_id, &PathBuf::from(format!("{}.%(ext)s", base.display()))).await.map_err(|y| anyhow!("{e}; yt-dlp: {y}"))?,
        }
    } else {
        from_youtube(video_id, &base, false).await?
    };
    // WebM files don't carry their length; keep the one YouTube reported next to the cache.
    if keep_metadata && media_cache_enabled() && let Some(secs) = secs {
        let _ = std::fs::write(cache_dir().join(format!("{video_id}.secs")), secs.to_string());
    }
    Ok(path)
}

/// A YouTube song into `base` plus its extension, the way the source setting says; returns its
/// length and the file. `best`: the Premium stream when the account has one.
async fn from_youtube(video_id: &str, base: &Path, best: bool) -> Result<(Option<f32>, PathBuf)> {
    match SOURCE.load(Ordering::Relaxed) {
        // yt-dlp with your account, when it's the chosen source (6-7 s per song to get the link).
        1 => ytdlp_parallel(video_id, base).await,
        2 => innertube(video_id, base, best).await,
        // InnerTube first (about half a second), yt-dlp when YouTube refuses it.
        _ => match innertube(video_id, base, best).await {
            Ok(found) => Ok(found),
            Err(e) if is_live(&e) => Err(e),
            Err(e) => ytdlp_parallel(video_id, base).await.map_err(|y| anyhow!("InnerTube: {e}; yt-dlp: {y}")),
        },
    }
}

/// YouTube's player API straight from the app; a client whose link is refused is skipped.
async fn innertube(video_id: &str, base: &Path, best: bool) -> Result<(Option<f32>, PathBuf)> {
    let mut skip = Vec::new();
    let mut why = Vec::new();
    loop {
        let asked = if best && skip.is_empty() {
            crate::innertube::best_audio(video_id).await
        } else {
            crate::innertube::audio_skipping(video_id, &skip).await
        };
        let audio = asked.map_err(|e| {
            why.push(e.to_string());
            anyhow!(why.join("; "))
        })?;
        let path = PathBuf::from(format!("{}.{}", base.display(), audio.ext));
        keep_loudness(video_id, audio.loudness_db);
        match save_link(&audio.url, &[("User-Agent".to_string(), audio.user_agent.to_string())], &path).await {
            Ok(()) => return Ok((audio.seconds, path)),
            Err(e) => {
                why.push(format!("{}: {e}", audio.client));
                // The other clients only have 160 kbps: a Premium account asks yt-dlp instead.
                if best && crate::innertube::premium_seen() {
                    return Err(anyhow!(why.join("; ")));
                }
                skip.push(audio.client.clone());
            }
        }
    }
}

/// yt-dlp finds the link (with the signed-in account), the song downloads over our parallel
/// connections into `base` plus its extension. If that fails, yt-dlp downloads it itself.
async fn ytdlp_parallel(video_id: &str, base: &Path) -> Result<(Option<f32>, PathBuf)> {
    if let Ok((url, headers, ext, secs)) = ytdlp_link(video_id).await {
        let path = PathBuf::from(format!("{}.{ext}", base.display()));
        if save_link(&url, &headers, &path).await.is_ok() {
            return Ok((secs, path));
        }
    }
    ytdlp(video_id, &PathBuf::from(format!("{}.%(ext)s", base.display()))).await
}

/// The page yt-dlp opens for a song.
fn page(video_id: &str) -> String {
    crate::soundcloud::url(video_id).unwrap_or_else(|| format!("https://music.youtube.com/watch?v={video_id}"))
}

/// Signed in, yt-dlp asks only YouTube Music's web player and skips the pages it doesn't need:
/// about 3.5 s a song instead of 6.5, same stream (it's tried the usual way when that fails).
const YTDLP_QUICK: &str = "youtube:player_client=web_music;player_skip=webpage,configs";

fn ytdlp_command(video_id: &str, quick: bool) -> Result<tokio::process::Command> {
    crate::yt_dlp_allowed()?;
    let mut cmd = tokio::process::Command::new("yt-dlp");
    cmd.args(["--js-runtimes", "node", "-f", "774/251/141/140/bestaudio", "--no-playlist"]);
    if let Ok(cookie) = crate::secret::read_cookie_io()
        && !cookie.trim().is_empty()
        && crate::is_youtube(video_id)
    {
        let file = crate::data_dir().join("cookies-ytdlp.txt");
        write_cookie_file(&cookie, &file)?;
        cmd.arg("--cookies").arg(file);
        if quick {
            cmd.args(["--extractor-args", YTDLP_QUICK]);
        }
    }
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let _ = video_id;
    Ok(cmd)
}

/// The chosen format's link, the headers yt-dlp would send with it, its file type and length.
/// Signed in to YouTube: the quick way can be tried.
fn signed_in_for(video_id: &str) -> bool {
    crate::is_youtube(video_id) && crate::secret::read_cookie_io().is_ok_and(|c| !c.trim().is_empty())
}

pub(crate) async fn ytdlp_link(video_id: &str) -> Result<(String, Vec<(String, String)>, String, Option<f32>)> {
    let run = |quick: bool| async move {
        let mut cmd = ytdlp_command(video_id, quick)?;
        cmd.arg("-j").arg(page(video_id));
        let output = cmd.output().await.map_err(|e| anyhow!("yt-dlp not found (pip install -U yt-dlp yt-dlp-ejs): {e}"))?;
        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr);
            return Err(anyhow!("{}", err.lines().rev().find(|l| l.contains("ERROR")).unwrap_or("yt-dlp failed")));
        }
        Ok(output.stdout)
    };
    let out = if signed_in_for(video_id) {
        match run(true).await {
            Ok(o) => o,
            Err(_) => run(false).await?,
        }
    } else {
        run(false).await?
    };
    let info: serde_json::Value = serde_json::from_slice(&out)?;
    let pick = info["requested_downloads"].get(0).unwrap_or(&info);
    let url = pick["url"].as_str().or_else(|| info["url"].as_str()).ok_or_else(|| anyhow!("yt-dlp gave no link"))?.to_string();
    let headers = pick["http_headers"]
        .as_object()
        .or_else(|| info["http_headers"].as_object())
        .map(|h| h.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect())
        .unwrap_or_default();
    let ext = pick["ext"].as_str().or_else(|| info["ext"].as_str()).unwrap_or("webm").to_string();
    Ok((url, headers, ext, info["duration"].as_f64().map(|d| d as f32)))
}

/// Runs yt-dlp for one song with the signed-in account; returns its length and the file.
async fn ytdlp(video_id: &str, out: &Path) -> Result<(Option<f32>, PathBuf)> {
    if signed_in_for(video_id)
        && let Ok(found) = ytdlp_once(video_id, out, true).await
    {
        return Ok(found);
    }
    ytdlp_once(video_id, out, false).await
}

async fn ytdlp_once(video_id: &str, out: &Path, quick: bool) -> Result<(Option<f32>, PathBuf)> {
    crate::yt_dlp_allowed()?;
    let mut cmd = tokio::process::Command::new("yt-dlp");
    cmd.args(["--js-runtimes", "node", "-f", "774/251/141/140/bestaudio", "--no-playlist", "--no-progress", "--no-part"])
        .args(["--print", "after_move:%(duration)s\t%(filepath)s", "-o"])
        .arg(out);
    if crate::soundcloud::is_soundcloud(video_id) {
        // Joined by yt-dlp itself (no ffmpeg needed), eight pieces at a time.
        cmd.args(["--downloader", "m3u8:native", "-N", "8"]);
    }
    if let Ok(cookie) = crate::secret::read_cookie_io()
        && !cookie.trim().is_empty()
        && crate::is_youtube(video_id)
    {
        let file = crate::data_dir().join("cookies-ytdlp.txt");
        write_cookie_file(&cookie, &file)?;
        cmd.arg("--cookies").arg(file);
        if quick {
            cmd.args(["--extractor-args", YTDLP_QUICK]);
        }
    }
    cmd.arg(page(video_id));
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let output = cmd.output().await.map_err(|e| anyhow!("yt-dlp not found (pip install -U yt-dlp yt-dlp-ejs): {e}"))?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        let last = err.lines().rev().find(|l| l.contains("ERROR")).unwrap_or("yt-dlp failed");
        return Err(anyhow!("{last}"));
    }
    let printed = String::from_utf8_lossy(&output.stdout);
    let (secs, path) = printed.lines().last().and_then(|l| l.trim().split_once('\t')).unzip();
    let path = path.map(PathBuf::from).filter(|p| p.exists()).ok_or_else(|| anyhow!("download finished but the file is missing"))?;
    Ok((secs.and_then(|s| s.parse().ok()), path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};

    #[test]
    fn temporary_audio_is_removed_only_after_last_owner() {
        let dir = std::env::temp_dir().join(format!("rym-guard-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("track.webm");
        std::fs::write(&path, b"test").unwrap();
        let audio = Arc::new(TemporaryAudio { path: path.clone(), _directory: TemporaryDirectory(dir.clone()) });
        let player = audio.clone();
        drop(audio);
        assert!(path.exists());
        drop(player);
        assert!(!dir.exists());
    }

    /// A download that fails must not leave a half file behind: in Music it would pass for the song.
    #[tokio::test]
    async fn a_failed_download_leaves_no_file() {
        let path = std::env::temp_dir().join(format!("rym-half-{}.webm", std::process::id()));
        // Nothing listens on port 9: the request fails after the file was made.
        assert!(save_link("http://127.0.0.1:9/x", &[], &path).await.is_err());
        assert!(!path.exists() && !part_of(&path).exists());
        // Downloading again over a song that's there: a failure keeps the old one.
        std::fs::write(&path, b"old song").unwrap();
        assert!(save_link("http://127.0.0.1:9/x", &[], &path).await.is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"old song");
        let new = std::sync::Arc::new(vec![7u8; 600_000]);
        save_link(&serve(new.clone()), &[], &path).await.unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), *new);
        assert!(!part_of(&path).exists());
        std::fs::remove_file(&path).unwrap();
    }
    use std::net::TcpListener;

    /// A local server answering `Range` requests, cutting every third answer short like a real
    /// one sometimes does. No internet involved.
    fn serve(data: std::sync::Arc<Vec<u8>>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for (n, conn) in listener.incoming().enumerate() {
                let Ok(mut conn) = conn else { continue };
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
                let b = if n % 3 == 2 && b - a > 2000 { b - 1000 } else { b };
                let body = &data[a..=b];
                let head = format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {a}-{b}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    data.len(),
                    body.len()
                );
                let _ = conn.write_all(head.as_bytes());
                let _ = conn.write_all(body);
            }
        });
        format!("http://{addr}/audio")
    }

    #[tokio::test]
    async fn saves_in_ranges() {
        let data: std::sync::Arc<Vec<u8>> = std::sync::Arc::new((0..((8usize << 20) + 12345)).map(|i| (i * 7 % 251) as u8).collect());
        let url = serve(data.clone());
        let dir = std::env::temp_dir().join(format!("rym-range-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("song.webm");
        save(&url, &[("User-Agent".to_string(), "test".to_string())], &path).await.unwrap();
        let written = std::fs::read(&path).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(written == *data, "file matches ({} of {} bytes)", written.len(), data.len());
    }

    /// A link looked up ahead is used as is: the song opens without asking YouTube (local server only).
    #[tokio::test]
    async fn opens_with_a_link_looked_up_ahead() {
        let data: std::sync::Arc<Vec<u8>> = std::sync::Arc::new((0..(1usize << 20)).map(|i| (i * 13 % 251) as u8).collect());
        let url = serve(data.clone());
        let id = format!("rym-ahead-test-{}", std::process::id());
        ahead().lock().unwrap().insert(id.clone(), ((url, Vec::new(), "webm".into(), Some(1.0)), Instant::now()));
        let opened = open(id.clone()).await.expect("opens from the link looked up ahead");
        assert!(matches!(opened, Playable::Arriving(_)));
        // Used once: gone from the looked-up links.
        assert!(take_ahead(&id).is_none());
        for _ in 0..100 {
            if cached(&id).is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let file = cached(&id).expect("kept in the cache");
        assert_eq!(std::fs::read(&file).unwrap().len(), data.len());
        let _ = std::fs::remove_file(file);
        let _ = std::fs::remove_file(cache_dir().join(format!("{id}.secs")));
    }


    #[test]
    fn cookie_file_for_ytdlp() {
        let path = std::env::temp_dir().join(format!("rym-cookie-test-{}.txt", std::process::id()));
        write_cookie_file("SAPISID=abc; HSID=x=y", &path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert!(text.starts_with("# Netscape HTTP Cookie File
"));
        assert!(text.contains("	SAPISID	abc
") && text.contains("	HSID	x=y
"), "{text}");
    }

    #[test]
    fn safe_file_names() {
        assert_eq!(file_name("AC/DC", "What? <Live>"), "AC_DC - What_ _Live_");
        assert_eq!(file_name("A", "Song..."), "A - Song");
    }

}

#[cfg(test)]
mod trim_tests {
    #[test]
    fn oldest_songs_go_first_and_the_playing_one_stays() {
        let dir = std::env::temp_dir().join(format!("rym-trim-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (i, id) in ["old", "playing", "new"].iter().enumerate() {
            std::fs::write(dir.join(format!("{id}.webm")), vec![0u8; 1000]).unwrap();
            std::fs::write(dir.join(format!("{id}.secs")), "200").unwrap();
            let when = std::time::SystemTime::now() - std::time::Duration::from_secs(3600 * (3 - i as u64));
            // Both times: on Linux the file's access time is "now" when it's written, and the newer
            // of the two counts (all three looked new there, and the order was the folder's).
            let times = std::fs::FileTimes::new().set_accessed(when).set_modified(when);
            std::fs::File::options().write(true).open(dir.join(format!("{id}.webm"))).unwrap().set_times(times).unwrap();
        }
        // Room for two songs: "old" goes; "playing" is older than "new" but stays anyway.
        let freed = super::trim_dir(&dir, 2000, "playing");
        assert_eq!(freed, 1000);
        assert!(!dir.join("old.webm").exists() && !dir.join("old.secs").exists());
        assert!(dir.join("playing.webm").exists() && dir.join("new.webm").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod clear_cache_tests {
    #[test]
    fn clearing_keeps_the_playing_song() {
        let dir = std::env::temp_dir().join(format!("rym-clear-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("player")).unwrap();
        for (name, size) in [("a.webm", 1000), ("a.secs", 4), ("a.loud", 4), ("b.m4a", 2000), ("b.secs", 4), ("now.webm", 3000), ("now.secs", 4)] {
            std::fs::write(dir.join(name), vec![0u8; size]).unwrap();
        }
        std::fs::write(dir.join("player").join("x.js"), "js").unwrap();
        let freed = super::trim_dir(&dir, 0, "now");
        assert_eq!(freed, 3000, "the two songs, not the playing one");
        let left: std::collections::BTreeSet<String> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(left.into_iter().collect::<Vec<_>>(), ["now.secs", "now.webm", "player"], "notes go with their songs; the player script stays");
        assert_eq!(super::size_text(3 * 1024 * 1024), "3 MB");
        assert_eq!(super::size_text(1536 * 1024 * 1024), "1.5 GB");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
