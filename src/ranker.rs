//! RaM points' learned ranker: a small model (logistic regression) trained on this computer from
//! the songs' ends (`outcomes.jsonl`): from what was known when a song started (its points, its
//! artist's, how often and how long ago it played, its source) the chance it will be heard
//! through. It only counts in Up next when it told heard songs from skipped ones better than
//! today's scoring on the newest ends it never saw (the lab's AUC), and it trains again as ends
//! come in. Nothing leaves the device.

use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::outcomes::{Features, Outcome, weights_of};

/// How many inputs the model reads (see [`inputs`]).
const N: usize = 8;

/// The model: a weight per input and a bias, and how it did when it was trained.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Model {
    pub weights: Vec<f32>,
    pub bias: f32,
    /// The ends it was trained on, and its AUC and today's scoring's on the held-out newest ends.
    pub trained_on: usize,
    pub auc: f32,
    pub auc_now: f32,
}

impl Model {
    /// It beat today's scoring clearly, on enough ends: it may count in Up next.
    pub fn trusted(&self) -> bool {
        self.trained_on >= 200 && self.auc >= self.auc_now + 0.02
    }

    /// The chance a song with these inputs is heard through (0 to 1).
    pub fn chance(&self, x: &[f32; N]) -> f32 {
        if self.weights.len() != N {
            return 0.5;
        }
        let z: f32 = self.bias + self.weights.iter().zip(x).map(|(w, v)| w * v).sum::<f32>();
        1.0 / (1.0 + (-z).exp())
    }
}

/// The model's inputs from what was known at a song's start and its source's weight, each scaled
/// to about -1..1.
pub fn inputs(f: &Features, source_weight: f32) -> [f32; N] {
    let recent = (0.0..12.0).contains(&f.hours_since);
    let lately = (12.0..72.0).contains(&f.hours_since);
    [
        (f.song_points / 40.0).clamp(-1.0, 1.0),
        (f.artist_points / 30.0).clamp(-1.0, 1.0),
        (f.plays.min(20) as f32) / 20.0,
        if f.plays == 0 { 1.0 } else { 0.0 },
        if recent { 1.0 } else { 0.0 },
        if lately { 1.0 } else { 0.0 },
        source_weight - 1.0,
        (f.song_points / 40.0).clamp(-1.0, 1.0) * (f.artist_points / 30.0).clamp(-1.0, 1.0),
    ]
}

/// Trains on `ends` (oldest first): logistic regression by gradient descent, with a little L2
/// so few ends can't push a weight far.
pub fn train(ends: &[(Vec<f32>, bool)]) -> (Vec<f32>, f32) {
    let mut w = vec![0f32; N];
    let mut b = 0f32;
    if ends.is_empty() {
        return (w, b);
    }
    let n = ends.len() as f32;
    let (rate, l2) = (0.5f32, 0.01f32);
    for _ in 0..300 {
        let mut gw = [0f32; N];
        let mut gb = 0f32;
        for (x, y) in ends {
            let z: f32 = b + w.iter().zip(x).map(|(wi, xi)| wi * xi).sum::<f32>();
            let p = 1.0 / (1.0 + (-z).exp());
            let err = p - if *y { 1.0 } else { 0.0 };
            for i in 0..N {
                gw[i] += err * x[i];
            }
            gb += err;
        }
        for i in 0..N {
            w[i] -= rate * (gw[i] / n + l2 * w[i]);
        }
        b -= rate * gb / n;
    }
    (w, b)
}

/// Trains on all but the newest fifth of `outcomes`, measures it and today's scoring on that
/// fifth, then trains the kept model on all of them.
pub fn fit(outcomes: &[Outcome]) -> Model {
    let usable: Vec<&Outcome> = outcomes.iter().filter(|o| o.at_start != Features::default()).collect();
    let w = weights_of(outcomes);
    let rows: Vec<(Vec<f32>, bool)> = usable.iter().map(|o| (inputs(&o.at_start, w.get(&o.source).copied().unwrap_or(1.0)).to_vec(), o.good)).collect();
    if rows.len() < 50 {
        return Model { trained_on: rows.len(), ..Model::default() };
    }
    let cut = rows.len() * 4 / 5;
    let (wt, bt) = train(&rows[..cut]);
    let test = Model { weights: wt, bias: bt, ..Model::default() };
    let held: Vec<&Outcome> = usable[cut..].to_vec();
    let good: Vec<bool> = held.iter().map(|o| o.good).collect();
    let learned: Vec<f32> = rows[cut..].iter().map(|(x, _)| test.chance(&x.as_slice().try_into().unwrap_or([0.0; N]))).collect();
    let now_variant = &crate::lab::variants()[0];
    let today: Vec<f32> = held.iter().map(|o| (now_variant.score)(o, &w)).collect();
    let (weights, bias) = train(&rows);
    Model { weights, bias, trained_on: rows.len(), auc: crate::lab::auc(&learned, &good), auc_now: crate::lab::auc(&today, &good) }
}

fn path() -> std::path::PathBuf {
    crate::data_dir().join("ranker.json")
}

static MODEL: Mutex<Option<Model>> = Mutex::new(None);

/// The kept model (from disk the first time).
pub fn model() -> Model {
    let Ok(mut m) = MODEL.lock() else { return Model::default() };
    m.get_or_insert_with(|| std::fs::read_to_string(path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()).clone()
}

/// Due to train again: 100 or more ends came in since, or the log was trimmed to fewer ends than
/// the model saw (else, once the log is full, it would never be due again).
fn due(usable: usize, trained_on: usize) -> bool {
    usable < trained_on || usable >= trained_on + 100
}

/// Trains again when it's [`due`] (off the UI thread). The log is read on the first end and then
/// every 25th, not on each one.
pub fn retrain_if_due() {
    static ENDS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    if !ENDS.fetch_add(1, std::sync::atomic::Ordering::Relaxed).is_multiple_of(25) {
        return;
    }
    std::thread::spawn(|| {
        let outcomes = crate::outcomes::load();
        let usable = outcomes.iter().filter(|o| o.at_start != Features::default()).count();
        if !due(usable, model().trained_on) {
            return;
        }
        let m = fit(&outcomes);
        if let Ok(json) = serde_json::to_string(&m) {
            let _ = std::fs::write(path(), json);
        }
        if let Ok(mut g) = MODEL.lock() {
            *g = Some(m);
        }
    });
}

/// The model's points for a song in Up next (-10 to 10), when it is trusted; 0 otherwise.
pub fn points(f: &Features, source_weight: f32) -> i32 {
    let m = model();
    if !m.trusted() {
        return 0;
    }
    ((m.chance(&inputs(f, source_weight)) - 0.5) * 20.0).round() as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn end(song_points: f32, plays: u32, good: bool) -> Outcome {
        Outcome {
            at: 0,
            id: "x".into(),
            artist: "a".into(),
            source: "radio".into(),
            listened: 0.0,
            length: 200.0,
            good,
            hour: 12,
            weekday: 1,
            at_start: Features { song_points, artist_points: 1.0, plays, hours_since: 100.0 },
        }
    }

    #[test]
    fn it_learns_what_the_ends_say() {
        // Heard: songs with points. Skipped: the new ones (plays 0), whatever their points.
        let o: Vec<Outcome> = (0..300).map(|i| if i % 3 == 0 { end(5.0, 0, false) } else { end(20.0, 4, true) }).collect();
        let m = fit(&o);
        assert!(m.auc > 0.95, "{m:?}");
        let new = inputs(&Features { song_points: 5.0, artist_points: 1.0, plays: 0, hours_since: -1.0 }, 1.0);
        let known = inputs(&Features { song_points: 20.0, artist_points: 1.0, plays: 4, hours_since: 100.0 }, 1.0);
        assert!(m.chance(&known) > m.chance(&new) + 0.3, "{m:?}");
    }

    #[test]
    fn due_every_100_and_after_the_log_was_trimmed() {
        assert!(!due(0, 0));
        assert!(due(100, 0));
        assert!(!due(24_999, 24_950));
        // The log full (25,000) was cut to 20,000: train again, or never again.
        assert!(due(20_000, 24_950));
    }

    #[test]
    fn few_ends_are_never_trusted() {
        let o: Vec<Outcome> = (0..40).map(|i| end(20.0, 4, i % 2 == 0)).collect();
        assert!(!fit(&o).trusted());
        assert_eq!(Model::default().chance(&[0.0; N]), 0.5);
    }
}
