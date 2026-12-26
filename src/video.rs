//! The video plugin on the PC: watch a song's music video, and download videos or audio from
//! YouTube or any site yt-dlp knows ("universal downloader"). Videos play in VLC (picture and
//! sound streamed separately and played together); without VLC, on YouTube in the browser.

use std::path::PathBuf;
use std::process::Child;

use anyhow::{Result, anyhow};

/// The video's picture and sound links (one link when the site has them together).
pub async fn links(video_id: &str) -> Result<(String, Option<String>)> {
    let mut cmd = ytdlp()?;
    cmd.args(["-f", "bv*[height<=1080]+ba/b", "-g", "--no-playlist"]).arg(watch_url(video_id));
    let out = run(cmd).await?;
    let mut lines = out.lines().map(str::trim).filter(|l| l.starts_with("http"));
    let video = lines.next().ok_or_else(|| anyhow!("yt-dlp gave no video link"))?.to_string();
    Ok((video, lines.next().map(String::from)))
}

pub fn watch_url(video_id: &str) -> String {
    format!("https://www.youtube.com/watch?v={video_id}")
}

/// Plays the video in VLC: the picture link, with the sound link alongside when they're apart.
pub fn watch_in_vlc(exe: &std::path::Path, video: &str, audio: Option<&str>, title: &str) -> Result<Child> {
    let mut cmd = std::process::Command::new(exe);
    cmd.arg(format!("--meta-title={title}")).arg("--play-and-exit").arg(video);
    if let Some(a) = audio {
        cmd.arg(format!(":input-slave={a}"));
    }
    Ok(cmd.spawn()?)
}

/// Where downloaded videos go: Videos/RymPlayer (audio goes to Music/RymPlayer).
pub fn videos_dir() -> PathBuf {
    directories::UserDirs::new().and_then(|d| d.video_dir().map(PathBuf::from)).unwrap_or_else(|| PathBuf::from(".")).join("RymPlayer")
}

/// Downloads a link from YouTube or any site yt-dlp knows: the video (best up to 1080p, MP4 when
/// it can) or just the sound. Returns the saved file.
pub async fn download(url: &str, video: bool) -> Result<PathBuf> {
    download_at(url, video.then_some(1080)).await
}

/// A video at most `height` pixels tall (merged into one .mp4), or the sound only with None.
pub async fn download_at(url: &str, height: Option<u32>) -> Result<PathBuf> {
    let video = height.is_some();
    let url = url.trim();
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err(anyhow!("not a link: {url}"));
    }
    let dir = if video { videos_dir() } else { crate::stream::music_dir() };
    tokio::fs::create_dir_all(&dir).await?;
    let mut cmd = ytdlp()?;
    if video {
        let h = height.unwrap_or(1080);
        cmd.args(["-f", &format!("bv*[height<={h}]+ba/b[height<={h}]/b"), "--merge-output-format", "mp4"]);
    } else {
        // `-x` (pull the sound out) needs ffmpeg. Without it only a bare sound stream will do
        // (.webm or .m4a): a site that has none fails here, rather than saving a whole video.
        if has_ffmpeg() {
            cmd.args(["-f", "ba/b", "-x"]);
        } else {
            cmd.args(["-f", "ba"]);
        }
    }
    cmd.args(["--no-playlist", "--restrict-filenames", "-P"])
        .arg(&dir)
        .args(["-o", "%(title).120B [%(id)s].%(ext)s", "--print", "after_move:filepath"])
        .arg(url);
    let out = run(cmd).await?;
    out.lines().map(str::trim).rfind(|l| !l.is_empty()).map(PathBuf::from).ok_or_else(|| anyhow!("yt-dlp saved nothing"))
}

/// ffmpeg on the PATH, which yt-dlp wants to extract or merge.
fn has_ffmpeg() -> bool {
    let name = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(name).is_file()))
}

/// YouTube's own search (any upload, not only YouTube Music's), the first 5: for a song
/// YouTube Music doesn't have.
pub async fn search_youtube(query: &str) -> Result<Vec<crate::api::Track>> {
    let mut cmd = ytdlp()?;
    cmd.args(["--flat-playlist", "-J"]).arg(format!("ytsearch5:{query}"));
    let found: serde_json::Value = serde_json::from_str(&run(cmd).await?)?;
    Ok(youtube_rows(&found))
}

/// yt-dlp's search entries as rows: title, channel, length and picture.
fn youtube_rows(found: &serde_json::Value) -> Vec<crate::api::Track> {
    let entries = found["entries"].as_array().map(Vec::as_slice).unwrap_or_default();
    entries
        .iter()
        .filter_map(|e| {
            let id = e["id"].as_str().filter(|id| id.len() == 11)?;
            let secs = e["duration"].as_f64().unwrap_or(0.0) as u64;
            Some(crate::api::Track {
                video_id: id.into(),
                title: e["title"].as_str().unwrap_or_default().into(),
                artist: e["channel"].as_str().or(e["uploader"].as_str()).unwrap_or_default().into(),
                album: String::new(),
                duration: if secs >= 3600 { format!("{}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60) } else if secs > 0 { format!("{}:{:02}", secs / 60, secs % 60) } else { String::new() },
                thumb: e["thumbnails"].as_array().and_then(|t| t.last()).and_then(|t| t["url"].as_str()).map(String::from),
                album_id: None,
                artist_id: None,
                link: None,
            })
        })
        .collect()
}

/// yt-dlp with the signed-in account (YouTube) and Node.js for YouTube's player code.
fn ytdlp() -> Result<tokio::process::Command> {
    crate::yt_dlp_allowed()?;
    let mut cmd = tokio::process::Command::new("yt-dlp");
    cmd.args(["--js-runtimes", "node"]);
    if let Ok(cookie) = crate::secret::read_cookie_io()
        && !cookie.trim().is_empty()
    {
        let file = crate::data_dir().join("cookies-ytdlp.txt");
        crate::stream::write_cookie_file(&cookie, &file)?;
        cmd.arg("--cookies").arg(file);
    }
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    Ok(cmd)
}

async fn run(mut cmd: tokio::process::Command) -> Result<String> {
    let out = cmd.output().await.map_err(|e| anyhow!("yt-dlp not found (pip install -U yt-dlp): {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(anyhow!("{}", err.lines().rev().find(|l| l.contains("ERROR")).unwrap_or("yt-dlp failed").trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    #[test]
    fn youtube_rows() {
        let found = serde_json::json!({"entries": [
            {"id": "dQw4w9WgXcQ", "title": "A video", "channel": "Someone", "duration": 3725.0, "thumbnails": [{"url": "a"}, {"url": "b"}]},
            {"id": "UCchannel-not-a-video", "title": "A channel"},
        ]});
        let rows = super::youtube_rows(&found);
        assert_eq!(rows.len(), 1);
        assert_eq!((rows[0].artist.as_str(), rows[0].duration.as_str(), rows[0].thumb.as_deref()), ("Someone", "1:02:05", Some("b")));
    }
}

#[cfg(test)]
mod live {
    /// The video plugin for real: a song's picture and sound links, and a short video downloaded
    /// (then deleted). Prints what came back.
    #[tokio::test]
    #[ignore]
    async fn links_and_download() {
        let (video, audio) = super::links("jNQXAC9IVRw").await.unwrap();
        println!("links: video {}, audio {}", video.starts_with("http"), audio.as_deref().is_some_and(|a| a.starts_with("http")));
        let file = super::download("https://www.youtube.com/watch?v=jNQXAC9IVRw", true).await.unwrap();
        let size = std::fs::metadata(&file).map(|m| m.len()).unwrap_or(0);
        println!("download: {} ({} KB)", file.extension().and_then(|e| e.to_str()).unwrap_or("?"), size / 1024);
        std::fs::remove_file(&file).unwrap();
        assert!(size > 50_000);
    }

    /// The store's list as this version sees it.
    #[tokio::test]
    #[ignore]
    async fn store_lists_every_plugin() {
        let list = crate::plugins::store().await.unwrap();
        println!("store: {:?}", list.iter().map(|p| format!("{} {}", p.id, p.version)).collect::<Vec<_>>());
        assert!(["video", "spotify", "soundcloud"].iter().all(|id| list.iter().any(|p| p.id == *id)));
    }
}
