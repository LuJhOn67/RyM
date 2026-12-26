//! SoundCloud plugin: SoundCloud's songs searched, played and downloaded through its website's
//! API, with yt-dlp as the stand-in (a search, or a SoundCloud link: a song, a set or an artist's page). A SoundCloud song is a [`Track`]
//! whose id is `sc.` and SoundCloud's number for it, so the queue, playback, downloads and
//! lyrics handle it like any other song.

use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Result, anyhow};
use serde_json::Value;

use crate::api::Track;

pub const PREFIX: &str = "sc.";

/// Songs a link or a search gives at most.
const MOST: usize = 100;

pub fn is_soundcloud(id: &str) -> bool {
    id.strip_prefix(PREFIX).is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// The link yt-dlp opens for a SoundCloud song.
pub fn url(id: &str) -> Option<String> {
    is_soundcloud(id).then(|| format!("https://api.soundcloud.com/tracks/{}", &id[PREFIX.len()..]))
}

/// A link anyone can open: SoundCloud's player with the song.
pub fn share_link(id: &str) -> Option<String> {
    is_soundcloud(id).then(|| format!("https://w.soundcloud.com/player/?url=https%3A//api.soundcloud.com/tracks/{}", &id[PREFIX.len()..]))
}

/// A SoundCloud page: a song, a set, an artist.
pub fn is_link(text: &str) -> bool {
    let t = text.trim().trim_start_matches("https://").trim_start_matches("http://");
    ["soundcloud.com/", "m.soundcloud.com/", "on.soundcloud.com/", "www.soundcloud.com/"].iter().any(|p| t.starts_with(p))
}

/// Songs on SoundCloud for a search.
pub async fn search(query: String) -> Result<Vec<Track>> {
    or_ytdlp(api_search(&query).await, &format!("scsearch40:{query}")).await
}

/// The songs behind a SoundCloud link (the first 100 of a set or an artist's page).
pub async fn open_link(link: String) -> Result<Vec<Track>> {
    or_ytdlp(api_open(&link).await, link.trim()).await
}

/// yt-dlp when our own answer fails or is empty; its own failure doesn't hide ours.
async fn or_ytdlp(ours: Result<Vec<Track>>, what: &str) -> Result<Vec<Track>> {
    match ours {
        Ok(v) if !v.is_empty() => Ok(v),
        ours => match list(what).await {
            Ok(v) if !v.is_empty() => Ok(v),
            _ => ours,
        },
    }
}

async fn list(what: &str) -> Result<Vec<Track>> {
    crate::yt_dlp_allowed()?;
    let mut cmd = tokio::process::Command::new("yt-dlp");
    cmd.args(["--flat-playlist", "-J", "--no-warnings", "--playlist-end", "100"]).arg(what);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let out = cmd.output().await.map_err(|e| anyhow!("yt-dlp not found (pip install -U yt-dlp): {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(anyhow!("{}", err.lines().rev().find(|l| l.contains("ERROR")).unwrap_or("yt-dlp failed")));
    }
    Ok(tracks(&serde_json::from_slice(&out.stdout)?))
}

/// yt-dlp's answer as songs: a list's entries, or the one song a song link gives.
fn tracks(info: &Value) -> Vec<Track> {
    let page_owner = info["uploader"].as_str().unwrap_or_default();
    match info["entries"].as_array() {
        Some(entries) => entries.iter().filter_map(|e| track(e, page_owner)).take(MOST).collect(),
        None => track(info, "").into_iter().collect(),
    }
}

/// One song. SoundCloud Go+ songs (only a 30-second preview here) and sets are left out.
fn track(e: &Value, page_owner: &str) -> Option<Track> {
    let url = e["url"].as_str().or(e["webpage_url"].as_str()).unwrap_or_default();
    if url.contains("/sets/") {
        return None;
    }
    let id = match &e["id"] {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    let secs = e["duration"].as_f64();
    if secs.is_some_and(|s| s <= 30.5) {
        return None;
    }
    let artist = e["artists"][0].as_str().or(e["uploader"].as_str()).unwrap_or(page_owner).to_string();
    // The biggest picture is the original upload; 500 px is plenty.
    let thumb = e["thumbnails"].as_array().and_then(|t| t.last()).and_then(|t| t["url"].as_str()).map(|u| u.replace("-original.", "-t500x500."));
    let track = Track {
        video_id: format!("{PREFIX}{id}"),
        title: e["title"].as_str()?.to_string(),
        artist,
        album: "SoundCloud".into(),
        duration: secs.map(|s| crate::fmt_time(s as f32)).unwrap_or_default(),
        thumb,
        album_id: None,
        artist_id: None,
        link: None,
    };
    is_soundcloud(&track.video_id).then_some(track)
}

const API: &str = "https://api-v2.soundcloud.com";

fn http() -> &'static reqwest::Client {
    static C: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    C.get_or_init(|| reqwest::Client::builder().user_agent("Mozilla/5.0").timeout(std::time::Duration::from_secs(20)).build().expect("http client"))
}

async fn text(url: &str) -> Result<String> {
    Ok(http().get(url).send().await?.error_for_status()?.text().await?)
}

/// The id SoundCloud's own website gives every visitor, out of its page or one of its scripts.
fn client_id_in(text: &str) -> Option<String> {
    [r#""hydratable":"apiClient","data":{"id":""#, r#"client_id:""#].iter().find_map(|mark| {
        let id = text.split(mark).nth(1)?.split('"').next()?;
        (id.len() == 32 && id.bytes().all(|b| b.is_ascii_alphanumeric())).then(|| id.to_string())
    })
}

/// Kept for the run; `fresh`: SoundCloud refused the kept one.
async fn client_id(fresh: bool) -> Result<String> {
    static ID: tokio::sync::Mutex<Option<String>> = tokio::sync::Mutex::const_new(None);
    let mut kept = ID.lock().await;
    if let Some(id) = kept.as_ref().filter(|_| !fresh) {
        return Ok(id.clone());
    }
    let page = text("https://soundcloud.com/").await?;
    let mut found = client_id_in(&page);
    let scripts = page.split("src=\"").skip(1).filter_map(|s| s.split('"').next()).filter(|s| s.starts_with("https://a-v2.sndcdn.com/assets/"));
    for script in scripts.collect::<Vec<_>>().into_iter().rev() {
        if found.is_some() {
            break;
        }
        found = client_id_in(&text(script).await?);
    }
    let id = found.ok_or_else(|| anyhow!("SoundCloud's page has no client id"))?;
    *kept = Some(id.clone());
    Ok(id)
}

/// An answer from SoundCloud's API (a refused client id is read again once).
async fn get(url: &str) -> Result<Value> {
    let ask = |id: String| http().get(format!("{url}{}client_id={id}", if url.contains('?') { '&' } else { '?' })).send();
    let mut answer = ask(client_id(false).await?).await?;
    if matches!(answer.status().as_u16(), 401 | 403) {
        answer = ask(client_id(true).await?).await?;
    }
    // The address (long, with its ids) is left out of the message.
    Ok(answer.error_for_status().map_err(reqwest::Error::without_url)?.json().await?)
}

fn enc(text: &str) -> String {
    url::form_urlencoded::byte_serialize(text.as_bytes()).collect()
}

/// One song from the API. Go+ previews and blocked songs are left out.
fn api_track(t: &Value) -> Option<Track> {
    if matches!(t["policy"].as_str(), Some("SNIP" | "BLOCK")) {
        return None;
    }
    let secs = t["full_duration"].as_f64().or(t["duration"].as_f64()).map(|ms| ms / 1000.0);
    if secs.is_some_and(|s| s <= 30.5) {
        return None;
    }
    let filled = |v: &Value| v.as_str().filter(|s| !s.is_empty()).map(str::to_string);
    Some(Track {
        video_id: format!("{PREFIX}{}", t["id"].as_u64()?),
        title: t["title"].as_str()?.to_string(),
        artist: filled(&t["publisher_metadata"]["artist"]).or_else(|| filled(&t["user"]["username"])).unwrap_or_default(),
        album: "SoundCloud".into(),
        duration: secs.map(|s| crate::fmt_time(s as f32)).unwrap_or_default(),
        thumb: filled(&t["artwork_url"]).or_else(|| filled(&t["user"]["avatar_url"])).map(|u| u.replace("-large.", "-t500x500.")),
        album_id: None,
        artist_id: None,
        link: None,
    })
}

async fn api_search(query: &str) -> Result<Vec<Track>> {
    let found = get(&format!("{API}/search/tracks?limit=40&q={}", enc(query))).await?;
    Ok(found["collection"].as_array().into_iter().flatten().filter_map(api_track).collect())
}

/// A set names only its first songs in full; the rest are asked by id, 50 at a time.
async fn filled_in(songs: Vec<Value>) -> Result<Vec<Value>> {
    let missing: Vec<String> = songs.iter().filter(|t| t["title"].is_null()).filter_map(|t| t["id"].as_u64()).map(|id| id.to_string()).collect();
    let mut found = std::collections::HashMap::new();
    for ids in missing.chunks(50) {
        let answer = get(&format!("{API}/tracks?ids={}", ids.join(","))).await?;
        found.extend(answer.as_array().into_iter().flatten().filter_map(|t| Some((t["id"].as_u64()?, t.clone()))));
    }
    Ok(songs.into_iter().map(|t| t["id"].as_u64().and_then(|id| found.remove(&id)).unwrap_or(t)).collect())
}

async fn api_open(link: &str) -> Result<Vec<Track>> {
    let link = link.trim();
    let link = if link.starts_with("http") { link.to_string() } else { format!("https://{link}") };
    let mut page = url::Url::parse(&link)?;
    // A short link from the phone app: where it leads.
    if page.host_str() == Some("on.soundcloud.com") {
        page = http().get(page).send().await?.url().clone();
    }
    if !matches!(page.host_str(), Some("soundcloud.com" | "www.soundcloud.com" | "m.soundcloud.com")) {
        return Err(anyhow!("not a SoundCloud link"));
    }
    page.set_host(Some("soundcloud.com"))?;
    page.set_query(None);
    let found = get(&format!("{API}/resolve?url={}", enc(page.as_str()))).await?;
    let songs = match found["kind"].as_str() {
        Some("track") => vec![found],
        Some("playlist") => filled_in(found["tracks"].as_array().into_iter().flatten().take(MOST).cloned().collect()).await?,
        Some("user") => {
            let id = found["id"].as_u64().ok_or_else(|| anyhow!("SoundCloud: an artist without an id"))?;
            get(&format!("{API}/users/{id}/tracks?limit={MOST}&linked_partitioning=1")).await?["collection"].as_array().cloned().unwrap_or_default()
        }
        _ => return Err(anyhow!("SoundCloud: not a song, a set or an artist")),
    };
    Ok(songs.iter().filter_map(api_track).take(MOST).collect())
}

/// The best stream that isn't encrypted or cut short: its link-giving address, whether it comes
/// in pieces (HLS), and the file type.
fn choose(t: &Value) -> Option<(String, bool, &'static str)> {
    t["media"]["transcodings"]
        .as_array()?
        .iter()
        .filter(|x| x["snipped"] != true)
        .filter_map(|x| {
            let (preset, protocol) = (x["preset"].as_str()?, x["format"]["protocol"].as_str()?);
            let rank = match protocol {
                "hls" if preset.starts_with("aac_160") => 4,
                "progressive" => 3,
                "hls" if preset.starts_with("aac") => 2,
                "hls" if preset.starts_with("mp3") => 1,
                _ => return None,
            };
            let ext = if x["format"]["mime_type"].as_str()?.contains("mp4") { "m4a" } else { "mp3" };
            Some((rank, x["url"].as_str()?.to_string(), protocol == "hls", ext))
        })
        .max_by_key(|x| x.0)
        .map(|(_, url, hls, ext)| (url, hls, ext))
}

/// An HLS playlist's pieces in order (the start piece first). Encrypted ones are refused.
fn pieces(playlist: &str, base: &str) -> Result<Vec<String>> {
    let base = url::Url::parse(base)?;
    let mut out = Vec::new();
    for line in playlist.lines().map(str::trim) {
        if line.strip_prefix("#EXT-X-KEY:").is_some_and(|k| !k.starts_with("METHOD=NONE")) {
            return Err(anyhow!("SoundCloud: this song is encrypted"));
        }
        let piece = match line.strip_prefix("#EXT-X-MAP:URI=\"") {
            Some(start) => start.split('"').next(),
            None => (!line.is_empty() && !line.starts_with('#')).then_some(line),
        };
        if let Some(p) = piece {
            out.push(base.join(p)?.to_string());
        }
    }
    if out.is_empty() {
        return Err(anyhow!("SoundCloud: an empty playlist"));
    }
    Ok(out)
}

/// A song's audio: a whole file, or (`hls`) the playlist of its pieces.
pub struct Stream {
    pub url: String,
    pub hls: bool,
    pub ext: &'static str,
    pub seconds: Option<f32>,
}

pub async fn stream(id: &str) -> Result<Stream> {
    if !is_soundcloud(id) {
        return Err(anyhow!("not a SoundCloud song: {id}"));
    }
    let song = get(&format!("{API}/tracks/{}", &id[PREFIX.len()..])).await?;
    let (link, hls, ext) = choose(&song).ok_or_else(|| anyhow!("SoundCloud: no full stream for this song"))?;
    let answer = get(&format!("{link}?track_authorization={}", song["track_authorization"].as_str().unwrap_or_default())).await?;
    let url = answer["url"].as_str().ok_or_else(|| anyhow!("SoundCloud gave no link"))?.to_string();
    let seconds = song["full_duration"].as_f64().or(song["duration"].as_f64()).map(|ms| (ms / 1000.0) as f32);
    Ok(Stream { url, hls, ext, seconds })
}

/// Downloads `parts` eight at a time and joins them in order into `path`.
async fn join(parts: &[String], path: &Path) -> Result<()> {
    let mut file = std::fs::File::create(path)?;
    for some in parts.chunks(8) {
        let asked: Vec<_> = some.iter().map(|url| tokio::spawn(http().get(url).send())).collect();
        for one in asked {
            file.write_all(&one.await??.error_for_status().map_err(reqwest::Error::without_url)?.bytes().await?)?;
        }
    }
    Ok(())
}

/// The song into `base` plus its extension; returns its length and the file.
pub async fn download(id: &str, base: &Path) -> Result<(Option<f32>, PathBuf)> {
    let s = stream(id).await?;
    let path = PathBuf::from(format!("{}.{}", base.display(), s.ext));
    let parts = if s.hls { pieces(&text(&s.url).await?, &s.url)? } else { vec![s.url.clone()] };
    let part = crate::stream::part_of(&path);
    let done = match join(&parts, &part).await {
        Ok(()) => std::fs::rename(&part, &path).map_err(anyhow::Error::from),
        Err(e) => Err(e),
    };
    if done.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    done.map(|()| (s.seconds, path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_public_client_id_is_read_from_the_page() {
        let id = "aB3".repeat(11)[..32].to_string();
        let page = format!(r#"<script>window.__sc_hydration = [{{"hydratable":"apiClient","data":{{"id":"{id}","isExpiring":false}}}}];</script>"#);
        assert_eq!(client_id_in(&page).as_deref(), Some(id.as_str()));
        assert_eq!(client_id_in(&format!(r#"a={{client_id:"{id}",x:1}}"#)).as_deref(), Some(id.as_str()));
        assert_eq!(client_id_in(r#"client_id:"short""#), None);
    }

    #[test]
    fn api_songs_leave_out_go_plus_previews() {
        let song = serde_json::json!({"kind": "track", "id": 42, "title": "Song", "full_duration": 200500, "duration": 200500,
            "policy": "ALLOW", "artwork_url": "https://i1.sndcdn.com/a-large.jpg", "user": {"username": "Uploader"},
            "publisher_metadata": {"artist": "Band"}});
        let t = api_track(&song).unwrap();
        assert_eq!((t.video_id.as_str(), t.artist.as_str(), t.duration.as_str()), ("sc.42", "Band", "3:20"));
        assert_eq!(t.thumb.as_deref(), Some("https://i1.sndcdn.com/a-t500x500.jpg"));
        for policy in ["SNIP", "BLOCK"] {
            let mut no = song.clone();
            no["policy"] = policy.into();
            assert!(api_track(&no).is_none(), "{policy}");
        }
        let mut plain = song.clone();
        plain["publisher_metadata"] = Value::Null;
        assert_eq!(api_track(&plain).unwrap().artist, "Uploader");
    }

    #[test]
    fn the_best_plain_stream_is_chosen_never_an_encrypted_or_cut_one() {
        let way = |preset: &str, protocol: &str, mime: &str| serde_json::json!({"preset": preset, "url": format!("u/{preset}/{protocol}"), "snipped": false, "format": {"protocol": protocol, "mime_type": mime}});
        let mp4 = "audio/mp4; codecs=\"mp4a.40.2\"";
        let song = serde_json::json!({"media": {"transcodings": [
            way("aac_256k", "ctr-encrypted-hls", mp4), way("abr_sq", "hls", mp4), way("opus_0_0", "hls", "audio/ogg"),
            way("aac_96k", "hls", mp4), way("aac_160k", "hls", mp4), way("mp3_1_0", "progressive", "audio/mpeg")]}});
        assert_eq!(choose(&song), Some(("u/aac_160k/hls".into(), true, "m4a")));
        let old = serde_json::json!({"media": {"transcodings": [way("mp3_1_0", "hls", "audio/mpeg"), way("mp3_1_0", "progressive", "audio/mpeg")]}});
        assert_eq!(choose(&old), Some(("u/mp3_1_0/progressive".into(), false, "mp3")));
        let mut cut = way("aac_160k", "hls", mp4);
        cut["snipped"] = true.into();
        assert_eq!(choose(&serde_json::json!({"media": {"transcodings": [cut]}})), None);
    }

    #[test]
    fn playlist_pieces_in_order_and_encryption_refused() {
        let list = "#EXTM3U\n#EXT-X-MAP:URI=\"init.mp4\"\n#EXTINF:10,\nhttps://m.example/1.m4s\n#EXTINF:10,\n2.m4s\n#EXT-X-ENDLIST\n";
        assert_eq!(pieces(list, "https://m.example/a/list.m3u8").unwrap(), ["https://m.example/a/init.mp4", "https://m.example/1.m4s", "https://m.example/a/2.m4s"]);
        let locked = "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"k\"\n#EXTINF:10,\n1.ts\n";
        assert!(pieces(locked, "https://m.example/l.m3u8").is_err());
        assert!(pieces("#EXTM3U\n#EXT-X-ENDLIST\n", "https://m.example/l.m3u8").is_err(), "no pieces");
    }

    #[test]
    fn ids_links_and_answers() {
        assert!(is_soundcloud("sc.1886998806"));
        assert!(!is_soundcloud("dQw4w9WgXcQ") && !is_soundcloud("sc.") && !is_soundcloud("sc.12a"));
        assert_eq!(url("sc.42").as_deref(), Some("https://api.soundcloud.com/tracks/42"));
        assert!(is_link("https://soundcloud.com/levity_music/tameflip") && is_link("on.soundcloud.com/x"));
        assert!(!is_link("https://music.youtube.com/watch?v=x"));
        let answer = serde_json::json!({
            "uploader": "Page",
            "entries": [
                {"id": "1", "title": "Full song", "uploader": "Someone", "artists": ["Band"], "duration": 200.5,
                 "url": "https://api.soundcloud.com/tracks/1", "thumbnails": [{"url": "https://i1.sndcdn.com/a-original.jpg"}]},
                {"id": "2", "title": "Go+ preview", "duration": 30.0, "url": "https://api.soundcloud.com/tracks/2"},
                {"id": "3", "title": "A set", "url": "https://soundcloud.com/x/sets/y"},
                {"id": "4", "title": "From a page", "url": "https://soundcloud.com/x/z"}
            ]
        });
        let got = tracks(&answer);
        assert_eq!(got.iter().map(|t| t.video_id.as_str()).collect::<Vec<_>>(), ["sc.1", "sc.4"]);
        assert_eq!((got[0].artist.as_str(), got[0].duration.as_str()), ("Band", "3:20"));
        assert_eq!(got[0].thumb.as_deref(), Some("https://i1.sndcdn.com/a-t500x500.jpg"));
        assert_eq!(got[1].artist, "Page");
    }

    /// Search, then the first song through the player's own path (into the cache) and decoded.
    #[tokio::test]
    #[ignore]
    async fn search_fetch_and_decode() {
        let found = search("tame impala less i know flip".into()).await.unwrap();
        println!("{} songs, first: {} - {} ({})", found.len(), found[0].artist, found[0].title, found[0].video_id);
        let path = crate::stream::fetch(found[0].video_id.clone()).await.unwrap();
        let secs = crate::audio::decode_seconds(&path).unwrap();
        println!("{} decoded {secs:.1} s", path.display());
        assert!(secs > 60.0);
    }

    /// A downloaded SoundCloud song (HLS AAC joined by yt-dlp) decodes: RYM_SC_FILE=<path>.
    #[test]
    #[ignore]
    fn soundcloud_file_decodes() {
        let path = std::env::var("RYM_SC_FILE").expect("RYM_SC_FILE");
        let secs = crate::audio::decode_seconds(std::path::Path::new(&path)).unwrap();
        println!("decoded {secs:.1} s");
        assert!(secs > 60.0);
    }
}
