//! The song under the pointer gets its link looked up once the pointer rests on it, so a click
//! starts it without waiting for YouTube.

use std::time::{Duration, Instant};

/// How long the pointer stays on a song before it counts: sweeping over a list asks nothing.
pub const REST: Duration = Duration::from_millis(200);

#[derive(Default)]
pub struct Rest {
    id: String,
    since: Option<Instant>,
}

impl Rest {
    /// The song under the pointer now (None: none).
    pub fn over(&mut self, id: Option<&str>, now: Instant) {
        let id = id.unwrap_or_default();
        if id != self.id {
            self.id = id.to_string();
            self.since = (!id.is_empty()).then_some(now);
        }
    }

    /// When to come back for it (None: nothing is waiting).
    pub fn at(&self) -> Option<Instant> {
        self.since.map(|s| s + REST)
    }

    /// The song, once, when the pointer has rested on it.
    pub fn take(&mut self, now: Instant) -> Option<String> {
        self.at().filter(|t| *t <= now)?;
        self.since = None;
        Some(self.id.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_song_is_asked_for_once_after_the_pointer_rests() {
        let (mut rest, start) = (Rest::default(), Instant::now());
        rest.over(Some("a"), start);
        assert_eq!(rest.at(), Some(start + REST));
        assert_eq!(rest.take(start), None);
        rest.over(Some("a"), start + REST / 2);
        assert_eq!(rest.take(start + REST), Some("a".into()), "moving inside the song doesn't restart the wait");
        rest.over(Some("a"), start + REST);
        assert_eq!((rest.at(), rest.take(start + REST * 9)), (None, None), "asked once");
    }

    #[test]
    fn sweeping_over_songs_or_leaving_asks_nothing() {
        let (mut rest, start) = (Rest::default(), Instant::now());
        rest.over(Some("a"), start);
        rest.over(Some("b"), start + REST / 2);
        assert_eq!(rest.take(start + REST), None);
        rest.over(None, start + REST);
        assert_eq!((rest.at(), rest.take(start + REST * 9)), (None, None));
    }
}
