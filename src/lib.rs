//! RymPlayer's shared core: YouTube Music access, playback, lyrics, settings and sign-in.
//! Used by the terminal app (`RymPlayer`) and the window apps (`RyM-Legacy-Player`, `RymPlayer-GTK`).

pub mod ai;
pub mod automix;
pub mod api;
pub mod arriving;
pub mod audio;
pub mod colors;
pub mod config;
pub mod discord;
pub mod feed;
pub mod fonts;
pub mod autoeq;
pub mod fx;
pub mod i18n;
pub mod innertube;
pub mod ytjs;
pub mod sponsorblock;
pub mod likes;
pub mod local;
pub mod login;
pub mod lyric_sources;
pub mod material;
pub mod outcomes;
pub mod lab;
pub mod feel;
pub mod ranker;
pub mod link;
pub mod player_core;
pub mod links;
pub mod lossless;
pub mod lyrics;
pub mod memory;
pub mod page_cache;
pub mod plugins;
pub mod power;
pub mod queue;
pub mod radio;
pub mod romaji;
pub mod lastfm;
pub mod ytdlp;
pub mod ytmusicapi;
pub mod ram_points;
pub mod recent;
pub mod bgutil;
pub mod crash;
pub mod exe_icon;
pub mod secret;
pub mod session;
pub mod song_volume;
pub mod lyrics_offset;
pub mod talk_place;
pub mod shortcuts;
pub mod soundcloud;
pub mod spotify;
pub mod stats;
pub mod stream;
pub mod themes;
pub mod updates;
pub mod video;
pub mod vlc;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

static NO_PYTHON: AtomicBool = AtomicBool::new(false);

/// For an app that ships without Python tools: yt-dlp, the ytmusicapi bridge and pip are never run.
pub fn no_python() {
    NO_PYTHON.store(true, Ordering::Relaxed);
}

pub(crate) fn python_off() -> bool {
    NO_PYTHON.load(Ordering::Relaxed)
}

/// What every start of yt-dlp asks first.
pub(crate) fn yt_dlp_allowed() -> anyhow::Result<()> {
    anyhow::ensure!(!python_off(), "this app runs without Python tools, so yt-dlp is not used");
    Ok(())
}

/// The version shown in the apps ("6.7").
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn data_dir() -> PathBuf {
    directories::ProjectDirs::from("", "", "RymPlayer")
        .map(|d| d.data_local_dir().to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Writes `data` to `path` through `<path>.tmp` and a rename: a crash or a power cut in the middle
/// never leaves half a file (which would load as nothing and be saved over).
pub fn write_atomic(path: &std::path::Path, data: impl AsRef<[u8]>) -> std::io::Result<()> {
    // A first run has no data folder yet.
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    std::fs::write(&tmp, data)?;
    std::fs::rename(&tmp, path)
}

/// Reads the JSON at `path`, lets `change` edit it and writes it back, while holding a lock
/// against the other RyM programs doing the same. False: nothing was written.
pub(crate) fn update_json<T: serde::Serialize + serde::de::DeserializeOwned + Default>(path: &std::path::Path, change: impl FnOnce(&mut T)) -> bool {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    // Held until this returns. Best effort: where it can't be locked, the write still happens.
    let lock = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(path.with_extension("lock"));
    if let Ok(f) = &lock {
        let _ = f.lock();
    }
    let mut value = match std::fs::read_to_string(path) {
        Ok(text) => match serde_json::from_str(&text) {
            Ok(value) => value,
            // Broken: kept beside it (it can still be repaired by hand), and a new one is begun.
            Err(_) if std::fs::rename(path, path.with_extension("bad")).is_ok() => T::default(),
            Err(_) => return false,
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => T::default(),
        // There but unreadable right now: writing would wipe it.
        Err(_) => return false,
    };
    change(&mut value);
    serde_json::to_string(&value).is_ok_and(|json| write_atomic(path, json).is_ok())
}

/// A YouTube (Music) song: not a file on this device, not a SoundCloud song. Likes, radio,
/// artist pages and videos are for these.
pub fn is_youtube(id: &str) -> bool {
    !local::is_local(id) && !soundcloud::is_soundcloud(id)
}

pub fn cookie_path() -> PathBuf {
    data_dir().join("cookie.txt")
}

/// "3:45" or "1:02:03" to seconds.
pub fn parse_duration(d: &str) -> Option<f32> {
    let mut secs = 0.0;
    for part in d.split(':') {
        secs = secs * 60.0 + part.trim().parse::<f32>().ok()?;
    }
    Some(secs)
}

pub fn fmt_time(secs: f32) -> String {
    let t = secs.max(0.0) as u32;
    format!("{}:{:02}", t / 60, t % 60)
}

#[cfg(test)]
mod update_json_tests {
    use super::update_json;

    fn file(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("rym-update-json-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("list.json")
    }

    #[test]
    fn a_missing_file_starts_empty_and_is_written() {
        let p = file("missing");
        assert!(update_json(&p, |v: &mut Vec<u32>| v.push(1)));
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "[1]");
    }

    #[test]
    fn a_broken_file_is_set_aside_not_written_over() {
        let p = file("broken");
        std::fs::write(&p, "[1,2,").unwrap();
        assert!(update_json(&p, |v: &mut Vec<u32>| v.push(3)));
        assert_eq!(std::fs::read_to_string(p.with_extension("bad")).unwrap(), "[1,2,");
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "[3]");
    }

    #[test]
    fn a_file_that_cannot_be_read_is_left_alone() {
        let p = file("unreadable");
        std::fs::create_dir(&p).unwrap();
        assert!(!update_json(&p, |v: &mut Vec<u32>| v.push(1)));
        assert!(p.is_dir());
    }

    #[test]
    fn two_writers_at_once_lose_nothing() {
        let p = file("together");
        std::thread::scope(|s| {
            for _ in 0..2 {
                s.spawn(|| {
                    for _ in 0..100 {
                        assert!(update_json(&p, |n: &mut u32| *n += 1));
                    }
                });
            }
        });
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "200");
    }
}

#[cfg(test)]
mod write_tests {
    /// A first run has no data folder yet.
    #[test]
    fn write_atomic_makes_the_folder() {
        let dir = std::env::temp_dir().join(format!("rym-write-{}", std::process::id()));
        let file = dir.join("data").join("theme.toml");
        super::write_atomic(&file, "a = 1").unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "a = 1");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
