//! A song's feel, measured once while it plays (from what Automix already hears): its tempo, how
//! loud and driving it is (energy), and how much of it is bass. Kept in `feel.json` by song id,
//! so Up next can put songs of a close feel after each other (a calm one after a calm one, a fast
//! one after a fast one) with no AI and no network.

use std::collections::HashMap;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Feel {
    /// Beats a minute (0: not found).
    pub bpm: f32,
    /// 0 (quiet, calm) to 1 (loud, driving).
    pub energy: f32,
    /// The bass's share of the sound, 0 to 1.
    pub bass: f32,
}

/// The feel from `loudness` (the song as played, 100 RMS values a second, some 30 s of it) and
/// its bass, left and right levels now. None when there's too little to tell.
pub fn measure(loudness: &[f32], bands: (f32, f32, f32)) -> Option<Feel> {
    if loudness.len() < 1000 {
        return None;
    }
    let dbs: Vec<f32> = loudness.iter().map(|r| crate::automix::db(*r)).filter(|d| d.is_finite() && *d > -70.0).collect();
    if dbs.len() < 500 {
        return None;
    }
    let mean = dbs.iter().sum::<f32>() / dbs.len() as f32;
    // How much it moves: busy, punchy songs swing more between blocks than calm pads.
    let swing = dbs.windows(2).map(|w| (w[1] - w[0]).abs()).sum::<f32>() / (dbs.len() - 1) as f32;
    let loud = ((mean + 40.0) / 32.0).clamp(0.0, 1.0);
    let punch = (swing / 3.0).clamp(0.0, 1.0);
    let bpm = crate::automix::beat(loudness).map_or(0.0, |b| b.bpm());
    let pace = if bpm > 0.0 { ((bpm - 70.0) / 110.0).clamp(0.0, 1.0) } else { 0.5 };
    let energy = (0.5 * loud + 0.3 * punch + 0.2 * pace).clamp(0.0, 1.0);
    let (b, l, r) = bands;
    let bass = if b + l + r > 1e-6 { (b / (b + (l + r) / 2.0)).clamp(0.0, 1.0) } else { 0.0 };
    Some(Feel { bpm, energy, bass })
}

/// Points for putting `b` after `a`: a close energy and tempo add, a big jump takes away.
pub fn closeness(a: &Feel, b: &Feel) -> i32 {
    let gap = (a.energy - b.energy).abs();
    let mut p = if gap < 0.1 {
        8
    } else if gap < 0.2 {
        3
    } else if gap > 0.4 {
        -12
    } else if gap > 0.3 {
        -5
    } else {
        0
    };
    if a.bpm > 0.0 && b.bpm > 0.0 {
        // Close tempos, counting double and half time.
        let near = [0.5f32, 1.0, 2.0].iter().any(|k| ((a.bpm - b.bpm * k) / a.bpm).abs() < 0.06);
        if near {
            p += 5;
        }
    }
    p
}

fn path() -> std::path::PathBuf {
    crate::data_dir().join("feel.json")
}

/// The most songs kept.
const KEPT: usize = 8000;

static FEELS: Mutex<Option<HashMap<String, Feel>>> = Mutex::new(None);

fn with<T>(f: impl FnOnce(&mut HashMap<String, Feel>) -> T) -> Option<T> {
    let mut g = FEELS.lock().ok()?;
    let map = g.get_or_insert_with(|| std::fs::read_to_string(path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default());
    Some(f(map))
}

/// The song's feel, when it was measured.
pub fn get(id: &str) -> Option<Feel> {
    with(|m| m.get(id).copied()).flatten()
}

/// Whether the song's feel is known.
pub fn known(id: &str) -> bool {
    get(id).is_some()
}

/// Keeps a song's feel (written to disk at once).
pub fn learn(id: &str, feel: Feel) {
    let json = with(|m| {
        if m.len() >= KEPT {
            // Room for new songs: a tenth of the old ones go.
            let drop: Vec<String> = m.keys().take(KEPT / 10).cloned().collect();
            for k in drop {
                m.remove(&k);
            }
        }
        m.insert(id.to_string(), feel);
        serde_json::to_string(m).ok()
    })
    .flatten();
    if let Some(json) = json {
        let _ = std::fs::create_dir_all(crate::data_dir());
        let tmp = path().with_extension("json.tmp");
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(&tmp, path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_feels_go_together_and_jumps_lose() {
        let calm = Feel { bpm: 80.0, energy: 0.25, bass: 0.3 };
        let calm2 = Feel { bpm: 160.0, energy: 0.3, bass: 0.4 };
        let loud = Feel { bpm: 128.0, energy: 0.85, bass: 0.6 };
        assert!(closeness(&calm, &calm2) >= 13, "close energy and double time");
        assert!(closeness(&calm, &loud) < 0, "a calm song then a loud one");
    }

    #[test]
    fn a_louder_busier_song_measures_higher() {
        let quiet: Vec<f32> = (0..3000).map(|i| 0.02 + 0.002 * ((i as f32) * 0.1).sin()).collect();
        let loud: Vec<f32> = (0..3000).map(|i| if i % 50 < 5 { 0.6 } else { 0.25 }).collect();
        let q = measure(&quiet, (0.1, 0.1, 0.1)).unwrap();
        let l = measure(&loud, (0.3, 0.1, 0.1)).unwrap();
        assert!(l.energy > q.energy + 0.2, "{q:?} {l:?}");
        assert!(l.bass > q.bass);
    }

    #[test]
    fn too_little_tells_nothing() {
        assert!(measure(&[0.1; 200], (0.1, 0.1, 0.1)).is_none());
    }
}
