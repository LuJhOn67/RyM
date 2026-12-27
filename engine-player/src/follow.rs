//! The next song starting while this one still plays: Crossfade, Smart Automix and Gapless,
//! timed as RyM's window does it.
use super::*;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Follow {
    /// The two songs play over each other.
    Blend,
    /// The next one waits and starts on the very frame this one ends.
    Gapless,
}

/// Whether the next song should be opened now, at `pos` of a song `dur` long. `faded_out`: what
/// plays is already fading to silence (Smart Automix goes early then).
fn due(pos: f32, dur: f32, automix: bool, crossfade: u8, gapless: bool, faded_out: bool) -> Option<Follow> {
    let fade = if automix { rymplayer::automix::mix_secs(crossfade) } else { crossfade as f32 };
    if fade > 0.0 {
        let lead = if automix { rymplayer::automix::LOAD_LEAD } else { 0.0 };
        let early = automix && faded_out && pos >= dur - rymplayer::automix::WINDOW_SECS;
        (dur > fade + 10.0 && (pos >= dur - fade - lead || early)).then_some(Follow::Blend)
    } else {
        (gapless && dur > 10.0 && pos >= dur - 1.5).then_some(Follow::Gapless)
    }
}

impl App {
    /// The row that plays after this one ends, picked as `advance_on_end` picks it.
    fn next_in_line(&self) -> Option<usize> {
        if self.repeat == Repeat::One {
            return None;
        }
        self.queue.first().copied().or_else(|| pick_next_index(self.song, self.tracks.len(), self.shuffle, self.repeat, self.ticket.wrapping_add(17)))
    }

    /// Gapless only takes a song that is on disk already: the next one is downloaded now.
    pub(super) fn fetch_for_gapless(&self) {
        if !self.config.gapless || self.config.automix || self.config.crossfade > 0 {
            return;
        }
        let Some(next) = self.next_in_line().and_then(|n| self.tracks.get(n)) else { return };
        let id = next.video_id.clone();
        if rymplayer::is_youtube(&id) && rymplayer::stream::cached(&id).is_none() {
            self.rt.spawn(async move {
                if let Err(e) = rymplayer::stream::fetch(id).await {
                    eprintln!("gapless: {e}");
                }
            });
        }
    }

    /// Whether to go to the next song now, while this one still plays.
    pub(super) fn follow_due(&self, duration: Option<f32>, faded_out: bool) -> bool {
        // An unknown length is never cut short.
        let Some(dur) = duration else { return false };
        let Some(follow) = due(self.at, dur, self.config.automix, self.config.crossfade, self.config.gapless, faded_out) else { return false };
        let Some(next) = self.next_in_line().and_then(|n| self.tracks.get(n)) else { return false };
        // A long talk opens the usual way: it goes on from where it was left.
        if extras::listed_secs(&next.duration).is_some_and(rymplayer::talk_place::is_long) {
            return false;
        }
        match follow {
            // Some songs play whole: no blend into or out of them.
            Follow::Blend => rymplayer::ram_points::blends(self.tracks.get(self.song), Some(next)),
            Follow::Gapless => rymplayer::stream::cached(&next.video_id).is_some(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Follow, due};
    use rymplayer::automix::{LOAD_LEAD, WINDOW_SECS, mix_secs};

    #[test]
    fn nothing_starts_early_without_a_setting_asking() {
        assert_eq!(due(199.9, 200.0, false, 0, false, true), None);
    }

    #[test]
    fn a_crossfade_starts_that_long_before_the_end() {
        assert_eq!(due(193.9, 200.0, false, 6, false, false), None);
        assert_eq!(due(194.0, 200.0, false, 6, false, false), Some(Follow::Blend));
        // Too short to blend.
        assert_eq!(due(15.0, 15.0, false, 6, false, false), None);
        // A crossfade wins over Gapless.
        assert_eq!(due(194.0, 200.0, false, 6, true, false), Some(Follow::Blend));
    }

    #[test]
    fn gapless_opens_the_next_just_before_the_end() {
        assert_eq!(due(198.0, 200.0, false, 0, true, false), None);
        assert_eq!(due(198.5, 200.0, false, 0, true, false), Some(Follow::Gapless));
        assert_eq!(due(9.0, 10.0, false, 0, true, false), None);
    }

    #[test]
    fn automix_loads_ahead_and_goes_early_on_a_fade_out() {
        let start = 200.0 - mix_secs(0) - LOAD_LEAD;
        assert_eq!(due(start - 0.1, 200.0, true, 0, false, false), None);
        assert_eq!(due(start, 200.0, true, 0, false, false), Some(Follow::Blend));
        let window = 200.0 - WINDOW_SECS;
        assert_eq!(due(window, 200.0, true, 0, false, true), Some(Follow::Blend));
        assert_eq!(due(window - 0.1, 200.0, true, 0, false, true), None);
    }
}
