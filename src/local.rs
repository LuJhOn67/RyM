//! Songs on this device: the Music folder (and any folders added in the settings), read with
//! their tags. A local song is a [`Track`] whose id is `file:` and its path, so the rest of the
//! player (queue, playback, lyrics) handles it like any other song.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use lofty::prelude::*;

use crate::api::Track;

pub const PREFIX: &str = "file:";

/// File types the player can decode.
const AUDIO: &[&str] = &["mp3", "flac", "m4a", "mp4", "aac", "ogg", "oga", "opus", "wav", "aiff", "aif", "webm", "mka"];

pub fn is_local(video_id: &str) -> bool {
    video_id.starts_with(PREFIX)
}

pub fn path_of(video_id: &str) -> Option<PathBuf> {
    video_id.strip_prefix(PREFIX).map(PathBuf::from)
}

/// Where songs are looked for: the user's Music folder, then the folders from the settings.
pub fn folders(extra: &[String]) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = directories::UserDirs::new().and_then(|u| u.audio_dir().map(Path::to_path_buf)).into_iter().collect();
    for f in extra {
        let p = PathBuf::from(f);
        if !out.contains(&p) {
            out.push(p);
        }
    }
    out
}

/// One file as a song (a file opened with RyM).
pub fn track(path: &Path) -> Track {
    read(path).1
}

/// A file's size and last change: while both stay, its tags aren't read again.
/// shortcut: an editor that keeps both hides its change until the index is deleted.
type Stamp = (u64, Option<SystemTime>);

/// Every song in `folders` (and their subfolders), sorted by artist, album and track number.
/// Reads new and changed files' tags, so the first time is slow: call it off the UI thread.
pub fn scan(folders: &[PathBuf]) -> Vec<Track> {
    scan_with(folders, &index_path())
}

/// What [`scan`] keeps. The number goes up when `read` changes what it takes from a file.
fn index_path() -> PathBuf {
    crate::data_dir().join("library-v1.json")
}

/// Songs in `folders` holding every word typed (title, artist or album), for showing while the
/// network answers. Read from the last scan's index: no folder is walked, no file is opened.
/// shortcut: a file added since the last scan isn't found until the Downloads list is opened.
pub fn matches(query: &str, folders: &[PathBuf], limit: usize) -> Vec<Track> {
    matches_in(query, folders, limit, &index_path())
}

fn matches_in(query: &str, folders: &[PathBuf], limit: usize, index: &Path) -> Vec<Track> {
    let query = crate::api::folded(query);
    let words: Vec<&str> = query.split_whitespace().collect();
    if words.is_empty() {
        return Vec::new();
    }
    let known: HashMap<String, (Stamp, u32, Track)> = std::fs::read(index).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let mut hits: Vec<Track> = known
        .into_iter()
        // A folder taken out of the settings stays in the index until the next scan.
        .filter(|(path, _)| folders.iter().any(|f| Path::new(path).starts_with(f)))
        .map(|(_, (_, _, t))| t)
        .filter(|t| {
            let text = crate::api::folded(&format!("{} {} {}", t.title, t.artist, t.album));
            words.iter().all(|w| text.contains(w))
        })
        .collect();
    // The index is a map: the order must not change from one search to the next.
    hits.sort_by_cached_key(|t| (!crate::api::folded(&t.title).starts_with(&query), crate::api::folded(&t.artist), crate::api::folded(&t.title), t.video_id.clone()));
    hits.into_iter().filter(|t| path_of(&t.video_id).is_some_and(|p| p.is_file())).take(limit).collect()
}

/// [`scan`], keeping what the tags said in `index`.
fn scan_with(folders: &[PathBuf], index: &Path) -> Vec<Track> {
    let mut files = Vec::new();
    for f in folders {
        walk(f, &mut files, 0);
    }
    files.sort();
    files.dedup_by(|a, b| a.0 == b.0);
    let mut old: HashMap<String, (Stamp, u32, Track)> = std::fs::read(index).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let mut kept = HashMap::with_capacity(files.len());
    let mut songs = Vec::with_capacity(files.len());
    let mut opened = false;
    for (path, stamp) in files {
        let name = path.to_str();
        let known = name.and_then(|n| old.remove(n)).filter(|k| k.0 == stamp && stamp.1.is_some());
        let fresh = known.is_none();
        let (stamp, number, track, readable) = match known {
            Some((stamp, number, track)) => (stamp, number, track, true),
            None => {
                let (number, track, readable) = read(&path);
                (stamp, number, track, readable)
            }
        };
        if readable && let Some(n) = name {
            opened |= fresh;
            kept.insert(n.to_string(), (stamp, number, track.clone()));
        }
        songs.push((number, track));
    }
    // `old` now holds the files that are gone.
    if (opened || !old.is_empty())
        && let Ok(json) = serde_json::to_vec(&kept)
    {
        let _ = crate::write_atomic(index, json);
    }
    songs.sort_by_cached_key(|(number, t)| (t.artist.to_lowercase(), t.album.to_lowercase(), *number));
    songs.into_iter().map(|(_, t)| t).collect()
}

fn walk(dir: &Path, out: &mut Vec<(PathBuf, Stamp)>, depth: u32) {
    // Deep enough for Artist/Album/Disc folders; links can't loop forever.
    if depth > 8 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        match e.file_type() {
            Ok(t) if t.is_dir() => walk(&p, out, depth + 1),
            Ok(t) if p.extension().and_then(|x| x.to_str()).is_some_and(|x| AUDIO.contains(&x.to_ascii_lowercase().as_str())) => {
                // A link's own size and date don't change with the file it points to.
                let meta = if t.is_symlink() { std::fs::metadata(&p) } else { e.metadata() };
                let stamp = meta.map_or((0, None), |m| (m.len(), m.modified().ok()));
                out.push((p, stamp));
            }
            _ => {}
        }
    }
}

/// A song from its tags; files without tags take "Artist - Title" from their name. False when the
/// file couldn't be read just now (held by another program, a share that dropped): ask again.
fn read(path: &Path) -> (u32, Track, bool) {
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_string();
    let (name_artist, name_title) = match stem.split_once(" - ") {
        Some((a, t)) => (a.trim().to_string(), t.trim().to_string()),
        None => (String::new(), stem.clone()),
    };
    let tagged = lofty::read_from_path(path);
    // A format lofty doesn't know (WebM) is a fact about the file; a disk error isn't.
    let readable = !tagged.as_ref().is_err_and(|e| std::iter::successors(Some(e as &(dyn std::error::Error + 'static)), |e| e.source()).any(|e| e.is::<std::io::Error>()));
    let tagged = tagged.ok();
    let tag = tagged.as_ref().and_then(|t| t.primary_tag().or_else(|| t.first_tag()));
    let get = |f: fn(&lofty::tag::Tag) -> Option<std::borrow::Cow<'_, str>>| tag.and_then(f).map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let title = get(|t| t.title()).unwrap_or(name_title);
    let artist = get(|t| t.artist()).unwrap_or(if name_artist.is_empty() { "Unknown artist".into() } else { name_artist });
    let album = get(|t| t.album()).unwrap_or_default();
    let number = tag.and_then(|t| t.track()).unwrap_or(0);
    let secs = tagged.as_ref().map(|t| t.properties().duration().as_secs()).unwrap_or(0);
    let duration = if secs > 0 { crate::fmt_time(secs as f32) } else { String::new() };
    let track = Track {
        video_id: format!("{PREFIX}{}", path.display()),
        title,
        artist,
        album,
        duration,
        thumb: None,
        album_id: None,
        artist_id: None,
        link: None,
    };
    (number, track, readable)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_songs_in_subfolders_and_names_untagged_ones() {
        let dir = std::env::temp_dir().join(format!("rym-local-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("Band/Album")).unwrap();
        std::fs::write(dir.join("Band/Album/Some Band - First Song.mp3"), b"not really audio").unwrap();
        std::fs::write(dir.join("Another - Second.flac"), b"x").unwrap();
        std::fs::write(dir.join("cover.jpg"), b"x").unwrap();
        let songs = scan_with(std::slice::from_ref(&dir), &dir.join("index.json"));
        let _ = std::fs::remove_dir_all(&dir);
        let names: Vec<(&str, &str)> = songs.iter().map(|t| (t.artist.as_str(), t.title.as_str())).collect();
        assert_eq!(names, [("Another", "Second"), ("Some Band", "First Song")]);
        assert!(songs.iter().all(|t| is_local(&t.video_id) && path_of(&t.video_id).is_some()));
    }

    /// 0.1 s of silence (8 kHz, 8-bit, mono), with its tags.
    fn song_file(path: &Path, title: &str) {
        tagged_wav(path, |tag| tag.set_title(title.to_string()));
    }

    fn tagged_wav(path: &Path, fill: impl FnOnce(&mut lofty::tag::Tag)) {
        use lofty::config::WriteOptions;
        use lofty::tag::{Tag, TagType};
        let mut wav = b"RIFF\x44\x03\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x40\x1f\0\0\x01\0\x08\0data\x20\x03\0\0".to_vec();
        wav.resize(wav.len() + 800, 128);
        std::fs::write(path, wav).unwrap();
        let mut tag = Tag::new(TagType::Id3v2);
        fill(&mut tag);
        tag.save_to_path(path, WriteOptions::default()).unwrap();
    }

    // Windows can hold a file so no one else opens it, as antivirus and tag editors do.
    #[cfg(windows)]
    #[test]
    fn a_file_held_by_another_program_is_read_again_later() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = std::env::temp_dir().join(format!("rym-held-{}", std::process::id()));
        let music = dir.join("music");
        std::fs::create_dir_all(&music).unwrap();
        let index = dir.join("index.json");
        song_file(&music.join("A - name.wav"), "Tagged");
        let titles = || scan_with(std::slice::from_ref(&music), &index).into_iter().map(|t| t.title).collect::<Vec<_>>();
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(music.join("A - name.wav")).unwrap();
        assert_eq!(titles(), ["name"]);
        drop(held);
        assert_eq!(titles(), ["Tagged"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn matches_come_from_the_index_and_only_from_the_folders_asked() {
        let dir = std::env::temp_dir().join(format!("rym-match-{}", std::process::id()));
        let (music, other) = (dir.join("music"), dir.join("other"));
        std::fs::create_dir_all(&music).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        let index = dir.join("index.json");
        song_file(&music.join("فيروز - أغنية الحياة.wav"), "أغنية الحياة");
        song_file(&music.join("Band - Life Song.wav"), "Life Song");
        song_file(&music.join("Band - A Life.wav"), "A Life");
        song_file(&other.join("Band - Life Elsewhere.wav"), "Life Elsewhere");
        let find = |q: &str, limit| matches_in(q, std::slice::from_ref(&music), limit, &index).into_iter().map(|t| t.title).collect::<Vec<_>>();
        assert!(find("life", 5).is_empty(), "nothing scanned yet");
        scan_with(&[music.clone(), other.clone()], &index);
        // Titles that start with what was typed come first; the other folder isn't asked.
        assert_eq!(find("LIFE", 5), ["Life Song", "A Life"]);
        assert_eq!(find("life band", 1), ["A Life"]);
        assert_eq!(find("اغنيه فيروز", 5), ["أغنية الحياة"]);
        assert!(find("  ", 5).is_empty());
        std::fs::remove_file(music.join("Band - Life Song.wav")).unwrap();
        assert_eq!(find("life", 5), ["A Life"], "a file that's gone isn't offered");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_new_and_changed_files_are_read_again() {
        let dir = std::env::temp_dir().join(format!("rym-index-{}", std::process::id()));
        let music = dir.join("music");
        std::fs::create_dir_all(&music).unwrap();
        let index = dir.join("index.json");
        let titles = || scan_with(std::slice::from_ref(&music), &index).into_iter().map(|t| t.title).collect::<Vec<_>>();
        song_file(&music.join("A - one.wav"), "one");
        song_file(&music.join("B - two.wav"), "two");
        assert_eq!(titles(), ["one", "two"]);
        // What the index says stands for a file that didn't change: it isn't opened.
        let json = std::fs::read_to_string(&index).unwrap().replace("\"title\":\"one\"", "\"title\":\"kept\"");
        std::fs::write(&index, json).unwrap();
        assert_eq!(titles(), ["kept", "two"]);
        // Changed, added and gone files.
        song_file(&music.join("A - one.wav"), "one, edited");
        // A format lofty can't read is kept too, under its file's name.
        std::fs::write(music.join("C - three.webm"), b"x").unwrap();
        std::fs::remove_file(music.join("B - two.wav")).unwrap();
        assert_eq!(titles(), ["one, edited", "three"]);
        let json = std::fs::read_to_string(&index).unwrap();
        assert!(!json.contains("two") && json.contains("three.webm"));
        // A broken index is read over.
        std::fs::write(&index, b"{").unwrap();
        assert_eq!(titles(), ["one, edited", "three"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `cargo test --release --lib --no-default-features bench_scan -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn bench_scan() {
        const SONGS: u32 = 10_000;
        let dir = std::env::temp_dir().join(format!("rym-bench-{}", std::process::id()));
        let music = dir.join("music");
        for i in 0..SONGS {
            let album = music.join(format!("artist {}/album {}", i / 100, i / 10));
            std::fs::create_dir_all(&album).unwrap();
            let file = album.join(format!("{i}.wav"));
            tagged_wav(&file, |tag| {
                tag.set_title(format!("Song {i}"));
                tag.set_artist(format!("Artist {}", i / 100));
                tag.set_album(format!("Album {}", i / 10));
                tag.set_track(i % 10 + 1);
            });
        }
        let index = dir.join("index.json");
        for name in ["every file read (no index)", "from the index", "from the index again"] {
            let t = std::time::Instant::now();
            assert_eq!(scan_with(std::slice::from_ref(&music), &index).len(), SONGS as usize);
            println!("{name:<28} {:>8.1} ms", t.elapsed().as_secs_f64() * 1000.0);
        }
        println!("index: {} KB", std::fs::metadata(&index).unwrap().len() / 1024);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
