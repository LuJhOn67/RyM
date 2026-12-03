//! RaM points' lab: replays the songs' ends kept in `outcomes.jsonl` against different ways of
//! scoring a song (with what was known when each one started) and measures how well each way
//! told the songs that were heard apart from the ones skipped: the AUC, the chance a heard song
//! scored above a skipped one (0.5 is a coin, 1 is perfect). A change to the scoring is tried here
//! before it ships. `RyM --lab` prints the report.

use std::collections::HashMap;

use crate::outcomes::{Outcome, weights_of};

/// One way of scoring a song: its name, and the score from what was known when it started and
/// the sources' weights.
pub struct Variant {
    pub name: &'static str,
    pub score: fn(&Outcome, &HashMap<String, f32>) -> f32,
}

fn liking(o: &Outcome) -> f32 {
    o.at_start.song_points.clamp(-40.0, 40.0) + o.at_start.artist_points.clamp(-30.0, 30.0)
}

fn source(o: &Outcome, w: &HashMap<String, f32>) -> f32 {
    (w.get(&o.source).copied().unwrap_or(1.0) - 1.0) * 20.0
}

fn recent_penalty(o: &Outcome) -> f32 {
    match o.at_start.hours_since {
        h if (0.0..12.0).contains(&h) => -50.0,
        h if (12.0..72.0).contains(&h) => -30.0,
        _ => 0.0,
    }
}

/// The ways compared: today's, its parts alone, and changes worth trying.
pub fn variants() -> Vec<Variant> {
    vec![
        Variant { name: "RaM points now (song + artist + source + recent)", score: |o, w| liking(o) + source(o, w) + recent_penalty(o) },
        Variant { name: "Song points alone", score: |o, _| o.at_start.song_points },
        Variant { name: "Artist points alone", score: |o, _| o.at_start.artist_points },
        Variant { name: "Source alone", score: |o, w| source(o, w) },
        Variant { name: "Without the recent-play penalty", score: |o, w| liking(o) + source(o, w) },
        Variant { name: "Artist counts double", score: |o, w| o.at_start.song_points.clamp(-40.0, 40.0) + 2.0 * o.at_start.artist_points.clamp(-30.0, 30.0) + source(o, w) + recent_penalty(o) },
        Variant { name: "Familiar first (plays count)", score: |o, w| liking(o) + source(o, w) + (o.at_start.plays.min(10) as f32) * 3.0 },
        Variant { name: "New first (unheard songs +15)", score: |o, w| liking(o) + source(o, w) + if o.at_start.plays == 0 { 15.0 } else { 0.0 } },
    ]
}

/// The AUC of `scores` for `good` (ties count half). Without both heard and skipped songs: 0.5.
pub fn auc(scores: &[f32], good: &[bool]) -> f32 {
    let mut idx: Vec<usize> = (0..scores.len()).collect();
    idx.sort_by(|&a, &b| scores[a].total_cmp(&scores[b]));
    // Ranks with ties averaged.
    let mut ranks = vec![0f64; scores.len()];
    let mut i = 0;
    while i < idx.len() {
        let mut j = i;
        while j + 1 < idx.len() && scores[idx[j + 1]] == scores[idx[i]] {
            j += 1;
        }
        let rank = (i + j) as f64 / 2.0 + 1.0;
        for k in i..=j {
            ranks[idx[k]] = rank;
        }
        i = j + 1;
    }
    let pos = good.iter().filter(|g| **g).count() as f64;
    let neg = good.len() as f64 - pos;
    if pos == 0.0 || neg == 0.0 {
        return 0.5;
    }
    let sum: f64 = ranks.iter().zip(good).filter(|(_, g)| **g).map(|(r, _)| *r).sum();
    ((sum - pos * (pos + 1.0) / 2.0) / (pos * neg)) as f32
}

/// Each way's AUC on these ends, best first.
pub fn compare(outcomes: &[Outcome]) -> Vec<(&'static str, f32)> {
    let w = weights_of(outcomes);
    let good: Vec<bool> = outcomes.iter().map(|o| o.good).collect();
    let mut out: Vec<(&'static str, f32)> = variants()
        .iter()
        .map(|v| {
            let scores: Vec<f32> = outcomes.iter().map(|o| (v.score)(o, &w)).collect();
            (v.name, auc(&scores, &good))
        })
        .collect();
    out.sort_by(|a, b| b.1.total_cmp(&a.1));
    out
}

/// The lab's report, for `RyM --lab`.
pub fn report() -> String {
    let all = crate::outcomes::load();
    // Only ends recorded with what was known at their start can be replayed.
    let usable: Vec<Outcome> = all.iter().filter(|o| o.at_start != Default::default()).cloned().collect();
    let good = usable.iter().filter(|o| o.good).count();
    let mut s = format!("RaM points lab: {} song ends kept, {} with what was known at their start ({} heard, {} skipped)\n\n", all.len(), usable.len(), good, usable.len() - good);
    if usable.len() < 30 {
        s += "Too few yet: play some more (at least 30 ends).\n";
        return s;
    }
    s += "How well each way told heard songs from skipped ones (AUC: 0.5 = a coin, 1 = perfect):\n";
    for (name, a) in compare(&usable) {
        s += &format!("  {a:.3}  {name}\n");
    }
    let m = crate::ranker::fit(&all);
    s += &format!(
        "\nLearned ranker (on this computer, tested on the newest fifth it never saw): AUC {:.3} vs today's {:.3} -> {}\n",
        m.auc,
        m.auc_now,
        if m.trusted() { "it counts in Up next" } else { "not trusted yet" }
    );
    s += "\nEach source's weight in Up next:\n";
    let mut w: Vec<(String, f32)> = weights_of(&all).into_iter().collect();
    w.sort_by(|a, b| a.0.cmp(&b.0));
    for (source, weight) in w {
        let n = all.iter().filter(|o| o.source == source).count();
        s += &format!("  {source:8} {weight:.2}  ({n} ends)\n");
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outcomes::Features;

    fn end(song_points: f32, good: bool) -> Outcome {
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
            at_start: Features { song_points, artist_points: 0.0, plays: 1, hours_since: 100.0 },
        }
    }

    #[test]
    fn auc_is_one_for_a_perfect_split_and_half_for_a_coin() {
        assert!((auc(&[1.0, 2.0, 3.0, 4.0], &[false, false, true, true]) - 1.0).abs() < 1e-6);
        assert!((auc(&[4.0, 3.0, 2.0, 1.0], &[false, false, true, true])).abs() < 1e-6);
        assert!((auc(&[1.0, 1.0, 1.0, 1.0], &[false, true, false, true]) - 0.5).abs() < 1e-6);
        assert!((auc(&[1.0, 2.0], &[true, true]) - 0.5).abs() < 1e-6, "no skipped songs: no answer");
    }

    #[test]
    fn the_way_that_follows_the_ends_wins() {
        // Songs with points were heard, the others skipped: "song points alone" tells them apart.
        let o: Vec<Outcome> = (0..40).map(|i| end(if i % 2 == 0 { 30.0 } else { -10.0 }, i % 2 == 0)).collect();
        let r = compare(&o);
        let song = r.iter().find(|(n, _)| *n == "Song points alone").unwrap().1;
        assert!(song > 0.99, "{r:?}");
        let source = r.iter().find(|(n, _)| *n == "Source alone").unwrap().1;
        assert!((source - 0.5).abs() < 1e-6, "one source tells nothing: {r:?}");
    }
}
