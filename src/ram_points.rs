//! RaM points: how RyM picks the songs it suggests, on the home page ("For you") and in Up next.
//!
//! - **Kinds never mix.** Every song has a kind: songs, Husseini (latmiyat, nawa'i, qasa'id),
//!   Quran, nasheeds, or talk (podcasts, lectures). The words in its title and artist tell; an
//!   artist's songs teach RyM the artist's kind (kept in `ram-points.json`), and a song nothing
//!   tells about takes the kind of the radio it came in. A Husseini song brings only Husseini, a
//!   song only songs.
//! - **Points.** Each song that may come gets points: its place in YouTube's radio, the same
//!   artist as the playing song (a lot), artists heard lately or liked, the same writing (Arabic,
//!   Latin, Japanese...), and new songs over ones played or shown lately. The best go first; the
//!   same artist never twice in a row, liked songs only now and then.
//! - **Song points.** Playing a song gives it points, hearing it to the end a few more, skipping
//!   it in its first seconds takes some away; 30% of every change goes to its artist too, so an
//!   artist's songs not heard yet come up when the artist is a favorite. A song just played counts
//!   a third for 6 hours (no same top songs every time), and points fade by 5% a day. A song
//!   picked by hand loses its minus points first (a skip by mistake doesn't keep it down).

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};

use crate::api::Track;
use crate::radio::{first_artist, same_song_key};

pub const NAME: &str = "RaM points";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Kind {
    Songs,
    Husseini,
    Quran,
    Nasheed,
    Talk,
}

impl Kind {
    pub const ALL: [Kind; 5] = [Kind::Songs, Kind::Husseini, Kind::Quran, Kind::Nasheed, Kind::Talk];

    /// Its name in the settings ("Husseini"...), and back.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Songs => "Songs",
            Kind::Husseini => "Husseini",
            Kind::Quran => "Quran",
            Kind::Nasheed => "Nasheeds",
            Kind::Talk => "Talks",
        }
    }

    pub fn from_name(name: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.name() == name)
    }

    /// The home page's own shelf for this kind, when it isn't the page's main one.
    pub fn shelf(self) -> &'static str {
        match self {
            Kind::Songs => "Songs for you",
            Kind::Husseini => "Husseini for you",
            Kind::Quran => "Quran for you",
            Kind::Nasheed => "Nasheeds for you",
            Kind::Talk => "Talks for you",
        }
    }
}

/// Every kind's shelf name (for the apps' shelf titles).
pub const SHELVES: [&str; 5] = ["Songs for you", "Husseini for you", "Quran for you", "Nasheeds for you", "Talks for you"];

// Words that tell a song's kind (written as usual: they're normalized before matching).
const HUSSEINI: &[&str] = &[
    "لطمية", "لطميات", "لطم", "نعي", "نعاوي", "عزاء", "رادود", "الرادود", "محرم", "عاشوراء", "كربلاء", "الطف", "الحسين",
    "حسيني", "حسينية", "حسينيات", "ياحسين", "يا حسين", "الزهراء", "يا زهراء", "يازهراء", "يا زينب", "السيدة زينب", "ام البنين",
    "ابا الفضل", "ابو الفضل", "يا عباس", "العباس", "السجاد", "علي الاكبر", "الامام", "الائمة", "اهل البيت", "يا مهدي",
    "صاحب الزمان", "الاربعين", "مشاية", "موكب", "مواكب", "مواليد", "الكربلائي", "latmiya", "latmiyat", "latmya", "latmia",
    "nauha", "nohay", "nohe", "majlis", "muharram", "ashura", "karbala", "karbalaei", "karbalai", "matam", "radood", "ya hussain", "ya hussein",
    "ya husayn", "imam hussain", "imam hussein", "ya abbas", "ya zahra", "مقتل", "قصيدة حسينية", "قصائد حسينية",
];
const QURAN: &[&str] = &["قرآن", "القرآن", "سورة", "تلاوة", "ترتيل", "مرتل", "مجود", "quran", "surah", "surat", "tilawat", "tilawah", "recitation"];
const NASHEED: &[&str] = &["نشيد", "اناشيد", "انشودة", "منشد", "المنشد", "nasheed", "nasheeds", "anasheed", "munshid"];
const TALK: &[&str] = &["بودكاست", "محاضرة", "خطبة", "podcast", "lecture", "sermon", "khutbah", "episode", "ted talk", "talk show"];
/// Words that lean to Quran ("the sheikh", "the reciter") but also come with lectures and
/// nasheeds: they count only when no other word tells.
const QURAN_WEAK: &[&str] = &["الشيخ", "القارئ", "قارئ", "sheikh", "shaykh", "qari"];
/// Arabic word beginnings ("and", "the", "with the"...) a word may carry.
const PREFIXES: [&str; 8] = ["وال", "بال", "فال", "لل", "ال", "و", "ب", "ف"];

/// Letters only, lower case, Arabic written one way (the search's [`folded`](crate::api::folded)).
fn normalize(s: &str) -> String {
    crate::api::folded(s).chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect()
}

/// Each kind's words and phrases, normalized once.
/// A kind, its single telling words, and its telling phrases.
type Telling = (Kind, HashSet<String>, Vec<String>);

fn telling_words() -> &'static [Telling] {
    static WORDS: OnceLock<Vec<Telling>> = OnceLock::new();
    WORDS.get_or_init(|| {
        // Quran first: a reciter's "imam" shouldn't make it Husseini.
        [(Kind::Quran, QURAN), (Kind::Husseini, HUSSEINI), (Kind::Nasheed, NASHEED), (Kind::Talk, TALK)]
            .into_iter()
            .map(|(kind, list)| {
                let mut single = HashSet::new();
                let mut phrases = Vec::new();
                for w in list {
                    let n = normalize(w).split_whitespace().collect::<Vec<_>>().join(" ");
                    if n.contains(' ') {
                        phrases.push(format!(" {n} "));
                    } else {
                        single.insert(n);
                    }
                }
                (kind, single, phrases)
            })
            .collect()
    })
}

/// The kind the song's own words tell (title, artist, album), if any.
pub fn word_kind(t: &Track) -> Option<Kind> {
    let text = normalize(&format!("{} {} {}", t.title, t.artist, t.album));
    let words: Vec<&str> = text.split_whitespace().collect();
    let spaced = format!(" {} ", words.join(" "));
    telling_words()
        .iter()
        .find_map(|(kind, single, phrases)| {
            let word_hit = words.iter().any(|w| single.contains(*w) || PREFIXES.iter().any(|p| w.strip_prefix(p).is_some_and(|rest| single.contains(rest))));
            (word_hit || phrases.iter().any(|p| spaced.contains(p.as_str()))).then_some(*kind)
        })
        .or_else(|| {
            let weak: Vec<String> = QURAN_WEAK.iter().map(|w| normalize(w).trim().to_string()).collect();
            words.iter().any(|w| weak.iter().any(|k| k == w)).then_some(Kind::Quran)
        })
}

/// The writing a song's title and artist are in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Script {
    Arabic,
    Latin,
    Japanese,
    Korean,
    Chinese,
    Cyrillic,
    Other,
}

/// The writing of the title (the artist's name only when the title has no letters): an
/// Arabic title by "Basim Al-Karbalaei" is Arabic.
pub fn script(t: &Track) -> Script {
    match script_of(&t.title) {
        Script::Other => script_of(&t.artist),
        s => s,
    }
}

fn script_of(text: &str) -> Script {
    let mut n = [0usize; 6];
    for c in text.chars() {
        match c as u32 {
            0x0600..=0x06FF | 0x0750..=0x077F | 0x08A0..=0x08FF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF => n[0] += 1,
            0x41..=0x5A | 0x61..=0x7A | 0xC0..=0x24F => n[1] += 1,
            0x3040..=0x30FF => n[2] += 1,
            0xAC00..=0xD7AF | 0x1100..=0x11FF => n[3] += 1,
            0x4E00..=0x9FFF => n[4] += 1,
            0x0400..=0x04FF => n[5] += 1,
            _ => {}
        }
    }
    if n[2] > 0 {
        return Script::Japanese;
    }
    let (best, count) = n.iter().enumerate().max_by_key(|(_, c)| **c).unwrap_or((0, &0));
    if *count == 0 {
        return Script::Other;
    }
    [Script::Arabic, Script::Latin, Script::Japanese, Script::Korean, Script::Chinese, Script::Cyrillic][best]
}

/// What RyM has learned about artists: how much each kind was seen with them.
#[derive(Default, Serialize, Deserialize)]
pub struct Notes {
    artists: HashMap<String, [u32; 5]>,
    /// Artists the user put in a kind by hand ("Not this kind" in a song's menu): it wins.
    #[serde(default)]
    fixed: HashMap<String, Kind>,
    /// Artists the AI put in a kind (RyM AI, see `ai`): below the user's word and the song's
    /// own words, above what radios taught.
    #[serde(default)]
    ai: HashMap<String, Kind>,
    /// Artists already asked about (the AI couldn't tell for some): not asked again.
    #[serde(default)]
    ai_asked: std::collections::HashSet<String>,
    /// "Recommend more" / "Don't recommend": points added to (or taken from) an artist.
    #[serde(default)]
    bias: HashMap<String, i32>,
    /// Songs never suggested again ("Don't recommend").
    #[serde(default)]
    hidden: std::collections::HashSet<String>,
    /// Each song's points (from playing, finishing and skipping it), by id.
    #[serde(default)]
    tracks: HashMap<String, Score>,
    /// Each artist's share of their songs' points.
    #[serde(default)]
    affinity: HashMap<String, f32>,
    /// Artists as they're written (the keys above are lowercase), for the settings.
    #[serde(default)]
    names: HashMap<String, String>,
    /// Songs of each kind played at each hour of the day (local time): what fits this hour.
    #[serde(default)]
    hours: [[u32; 24]; 5],
    /// Artists heard one after the other in the same session ("a|b", the pair in order), and
    /// how often: they go together.
    #[serde(default)]
    together: HashMap<String, u32>,
    /// The artist last heard (not skipped) and when, for [`together`](Self::together).
    #[serde(default)]
    last_heard: Option<(String, u64)>,
    /// Artists skipped right after another one in the same session ("a>b": b skipped after a),
    /// and how often: b doesn't follow a.
    #[serde(default)]
    apart: HashMap<String, u32>,
    /// How suggested songs ended, fading: new ones heard, new ones in all, known ones heard,
    /// known ones in all (for "Familiar or new" on Automatic).
    #[serde(default)]
    tried: [f32; 4],
    /// The song playing was suggested and new to you (its id), for [`tried`](Self::tried).
    #[serde(default)]
    fresh: Option<(String, bool)>,
    /// Heard at a very low volume (set for one change, not saved): it counts for less.
    #[serde(skip)]
    quiet: bool,
    /// When all points were last reset (unix seconds, 0: never). It goes with the points to the
    /// other device, which resets too; plays from before it don't come back.
    #[serde(default)]
    reset_at: u64,
}

impl Notes {
    /// Artist keys saved before [`crate::radio::normalize_artist_key`] ("adelevevo", "adele -
    /// topic") moved onto the normalized key, their counts and points added together, so no
    /// earlier points are lost. Songs stay keyed by their id.
    fn rekey(&mut self) {
        use crate::radio::normalize_artist_key as key;
        fn merge<V>(map: &mut HashMap<String, V>, add: impl Fn(&mut V, V)) {
            if map.keys().all(|k| key(k) == *k) {
                return;
            }
            for (k, v) in std::mem::take(map) {
                let k = key(&k);
                match map.get_mut(&k) {
                    Some(have) => add(have, v),
                    None => {
                        map.insert(k, v);
                    }
                }
            }
        }
        merge(&mut self.artists, |a, b| a.iter_mut().zip(b).for_each(|(x, y)| *x += y));
        merge(&mut self.fixed, |_, _| {});
        merge(&mut self.bias, |a, b| *a += b);
        merge(&mut self.affinity, |a, b| *a += b);
        merge(&mut self.names, |_, _| {});
    }
}

/// A song's points, when it last played (seconds since 1970), and its plays this week (since
/// `week` began), for the fatigue.
#[derive(Default, Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Score {
    pub points: f32,
    pub last: u64,
    #[serde(default)]
    pub plays: u32,
    #[serde(default)]
    pub week: u64,
    /// Plays by time of day (see [`bucket`]): morning, afternoon, evening, late night.
    #[serde(default)]
    pub buckets: [u16; 4],
}

/// The times of day songs are played in: morning (06-12), afternoon (12-18), evening (18-24) and
/// late night (00-06).
pub const BUCKETS: [&str; 4] = ["Morning", "Afternoon", "Evening", "Late night"];

/// The time of day an hour (0-23, local) falls in (an index into [`BUCKETS`]).
pub fn bucket(hour: usize) -> usize {
    match hour % 24 {
        6..=11 => 0,
        12..=17 => 1,
        18..=23 => 2,
        _ => 3,
    }
}

/// The local hour at `unix_secs`.
fn local_hour(unix_secs: u64) -> usize {
    use chrono::Timelike;
    chrono::DateTime::from_timestamp(unix_secs as i64, 0).map(|d| d.with_timezone(&chrono::Local).hour() as usize).unwrap_or(0)
}

/// How much more a song counts at the time of day it's usually played: up to 30% more, by its
/// share of plays in this time (after 3 plays).
const BUCKET_BOOST: f32 = 0.3;

/// A like's points (30% to its artist, as every change): the heart counts more than a download.
const LIKE: f32 = 15.0;

/// Up next: an artist of your liked songs, more for each liked song of theirs (up to 4).
fn liked_artist_points(liked_songs: usize) -> i32 {
    if liked_songs == 0 { 0 } else { 6 + 3 * (liked_songs.min(4) as i32 - 1) }
}

/// What shows a song is loved, beyond playing it: points for each (see [`loved`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Love {
    /// Back to its start by hand (Previous while it plays).
    BackToStart,
    /// Downloaded.
    Download,
    /// Put in a playlist.
    AddToPlaylist,
    /// Liked (the heart).
    Like,
    /// The like taken back: its points go again.
    Unlike,
}

impl Love {
    fn points(self) -> f32 {
        match self {
            Love::BackToStart => 4.0,
            Love::Download | Love::AddToPlaylist => 12.0,
            Love::Like => LIKE,
            Love::Unlike => -LIKE,
        }
    }
}

/// A song was loved (`how`): its points go up, and its artist's. Done off the UI thread.
pub fn loved(t: Track, how: Love) {
    if t.video_id.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        let _one = FILE.lock();
        let mut notes = Notes::load();
        notes.love(&t, how);
        notes.save();
    });
}

/// Points for how much of a song was heard before it ended or was left:
/// - skipped in its first 30 seconds (and before its half): [`SKIP`];
/// - left before 30% of it: up to [`EARLY`], the earlier the more;
/// - from 30% to 80%: from 0 up to [`FINISH`], little by little;
/// - 80% or more: [`FINISH`].
pub fn heard_points(listened: f32, length: f32) -> f32 {
    if listened < 30.0 && (length <= 0.0 || listened < length * 0.5) {
        return SKIP;
    }
    if length <= 0.0 {
        return 0.0;
    }
    let f = (listened / length).clamp(0.0, 1.0);
    if f < 0.3 {
        EARLY * (0.3 - f) / 0.3
    } else if f < 0.8 {
        FINISH * (f - 0.3) / 0.5
    } else {
        FINISH
    }
}

/// A quick skip (in the first 30 seconds, before the song's half).
pub fn is_skip(listened: f32, length: f32) -> bool {
    heard_points(listened, length) == SKIP
}

/// Left early (past the first 30 s, before 30% of the song), at most.
const EARLY: f32 = -6.0;
/// A song played.
const PLAY: f32 = 10.0;
/// Heard to the end (80% or more).
const FINISH: f32 = 6.0;
/// Skipped in its first 30 seconds (and before its half).
const SKIP: f32 = -15.0;
/// The share of a song's points its artist gets.
const TO_ARTIST: f32 = 0.3;
/// A song just played counts this much ...
const COOLDOWN: f32 = 0.35;
/// ... for this long.
const COOLDOWN_SECS: u64 = 6 * 60 * 60;
/// Points kept each day since the song last played.
const DECAY: f32 = 0.95;
/// Minus points fade faster (a skip on a bad day doesn't hide a song for long).
const DECAY_NEGATIVE: f32 = 0.85;
/// Two songs this close (seconds) are the same listening session.
const SESSION_GAP: u64 = 45 * 60;
/// Artist pairs kept (the most heard together).
const TOGETHER_KEPT: usize = 3000;
/// Played again by hand this soon after it last started: a replay, a sign it's loved.
const REPLAY_WITHIN: u64 = 15 * 60;
const REPLAY: f32 = 8.0;
/// Heard this many times this week: it ranks lower until the week is over (fatigue).
const FATIGUE_PLAYS: u32 = 5;
const FATIGUE: f32 = 0.6;
/// Songs kept, at most (the weakest go first).
const TRACKS_KEPT: usize = 5000;

/// The Hijri month (1 Muharram ... 9 Ramadan ... 12 Dhu al-Hijjah) of a day (seconds since
/// 1970), by the tabular Islamic calendar (within a day or so of the moon's sighting: enough
/// for a month's mood).
pub fn hijri_month(unix_secs: u64) -> u32 {
    let jd = (unix_secs / 86_400) as i64 + 2_440_588; // Julian day number
    let l = jd - 1_948_440 + 10_632;
    let n = (l - 1) / 10_631;
    let l = l - 10_631 * n + 354;
    let j = ((10_985 - l) / 5_316) * ((50 * l) / 17_719) + (l / 5_670) * ((43 * l) / 15_238);
    let l = l - ((30 - j) / 15) * ((17_719 * j) / 50) - (j / 16) * ((15_238 * j) / 43) + 29;
    ((24 * l) / 709) as u32
}

/// Each kind's weight now for the home page: the season (Muharram and Safar favor Husseini,
/// Ramadan Quran and nasheeds) and what's played at this hour (`hour`, local), as learned.
pub fn context_weights(notes: &Notes, unix_secs: u64, hour: usize) -> [f32; 5] {
    let mut w = [1.0f32; 5];
    match hijri_month(unix_secs) {
        1 | 2 => w[Kind::Husseini as usize] *= 1.6,
        9 => {
            w[Kind::Quran as usize] *= 1.6;
            w[Kind::Nasheed as usize] *= 1.4;
        }
        _ => {}
    }
    let at: Vec<u32> = (0..5).map(|k| notes.hours[k][hour % 24]).collect();
    let total: u32 = at.iter().sum();
    if total >= 5 {
        for k in 0..5 {
            w[k] *= 1.0 + 0.8 * at[k] as f32 / total as f32;
        }
    }
    w
}

/// Why each song (picked for Up next after `seed`) is there, in a few words ("" when it's
/// plain: the seed's own artist, or nothing special): in your likes, heard with the seed's
/// artist, an artist you play a lot, a song you like, or new for you.
pub fn reasons(songs: &[Track], seed: &Track, liked: impl Fn(&str) -> bool) -> Vec<String> {
    let notes = Notes::load();
    let now = crate::updates::now();
    let seed_artist = first_artist(&seed.artist);
    let seed_name = seed.artist.split([',', '&']).next().unwrap_or_default().trim().to_string();
    songs
        .iter()
        .map(|t| {
            let artist = first_artist(&t.artist);
            if artist.is_empty() || artist == seed_artist {
                return String::new();
            }
            let tr = crate::i18n::tr;
            if liked(&t.video_id) {
                tr("In your likes").into()
            } else if notes.together(&seed_artist, &artist) >= 2 {
                format!("{} {seed_name}", tr("Heard with"))
            } else if notes.track_points(&t.video_id, now) >= 15.0 {
                tr("A song you like").into()
            } else if notes.artist_points(&artist) >= 10.0 {
                tr("An artist you play a lot").into()
            } else if !notes.tracks.contains_key(&t.video_id) && notes.artist_points(&artist) == 0.0 {
                tr("New for you").into()
            } else {
                String::new()
            }
        })
        .collect()
}

/// Song points for the other device (RaM points sync over the Wi-Fi): a line a song with its
/// id, points, last play and the week's start (seconds since 1970) and plays this week.
pub fn export_scores() -> String {
    let _one = FILE.lock();
    let notes = Notes::load();
    notes.export()
}

/// Checks for points read from another device or a file (only numbers and names are read; nothing
/// in it is ever run): a real number (not NaN or infinite) in range, a song id of a known shape, a
/// time not far in the future, a name without control characters. Anything else is passed over.
mod incoming {
    /// A finite number, clamped to ±100; NaN and infinities are refused.
    pub fn points(s: &str) -> Option<f32> {
        s.trim().parse::<f32>().ok().filter(|p| p.is_finite()).map(|p| p.clamp(-100.0, 100.0))
    }

    /// A time (seconds since 1970) not more than a day ahead of this computer's clock.
    pub fn time(s: &str) -> Option<u64> {
        s.trim().parse::<u64>().ok().filter(|t| *t <= crate::updates::now() + 86_400)
    }

    /// A YouTube id (11 of A-Z a-z 0-9 - _), a SoundCloud one ("sc.<digits>") or a file on a
    /// device ("file:" / "local:" and a path without control characters).
    pub fn song_id(s: &str) -> bool {
        let yt = s.len() == 11 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
        let file = (s.starts_with("file:") || s.starts_with("local:")) && s.len() < 1024 && !s.chars().any(char::is_control);
        yt || crate::soundcloud::is_soundcloud(s) || file
    }

    /// An artist's key or name: trimmed, without control characters, at most 200 characters.
    pub fn name(s: &str) -> Option<String> {
        let clean: String = s.chars().filter(|c| !c.is_control()).take(200).collect();
        let clean = clean.trim().to_string();
        (!clean.is_empty()).then_some(clean)
    }
}

/// The other device's song points (as [`export_scores`] writes them): for each song, the
/// device that played it last wins. Returns how many songs changed.
pub fn merge_scores(text: &str) -> usize {
    merge(text, false)
}

/// A RaM points file the user picked (a backup, another device's): its songs and artists come
/// back even from before a reset here (this device's reset date stays, so the other devices
/// aren't reset by it).
pub fn merge_file(text: &str) -> usize {
    merge(text, true)
}

fn merge(text: &str, restore: bool) -> usize {
    let _one = FILE.lock();
    let mut notes = Notes::load();
    let changed = notes.merge(text, restore);
    if changed > 0 {
        notes.save();
    }
    changed
}

/// The favorite songs (with their points) and artists (by name, with theirs).
pub type Favorites = (Vec<(Track, f32)>, Vec<(String, f32)>);

/// A song's boost at time of day `now`: 1 plus up to 30% by its share of plays in it (none before
/// 3 plays).
pub fn bucket_boost(buckets: &[u16; 4], now: usize) -> f32 {
    let total: u32 = buckets.iter().map(|b| *b as u32).sum();
    if total < 3 {
        return 1.0;
    }
    1.0 + BUCKET_BOOST * buckets[now % 4] as f32 / total as f32
}

/// "RyM Rewind", this month in one card: the top artist by RaM points, the song played most late
/// at night, the listening time, and the time of day most listened in (the "mood").
#[derive(Debug, Clone, Default)]
pub struct Rewind {
    pub top_artist: Option<String>,
    pub late_night: Option<Track>,
    pub hours: f32,
    /// An index into [`BUCKETS`] (None before any plays this month).
    pub mood: Option<usize>,
}

/// This month's [`Rewind`]; songs are named from `known` (songs played on this device).
pub fn rewind(known: &[Track]) -> Rewind {
    let notes = Notes::load();
    let now = crate::updates::now();
    let mut r = notes.rewind(known, now);
    let recap = crate::stats::recap();
    r.hours = recap.hours_month;
    // The artist listened to most this month (by hours), like the rest of the card; the points'
    // favorite only before any this month.
    if let Some((a, _)) = recap.top_artists.first() {
        r.top_artist = Some(a.clone());
    }
    r
}

/// Smart playlists: made from RaM points, they fill and change by themselves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Smart {
    /// Songs with many points not played in a month.
    Forgotten,
    /// The songs played most these two weeks.
    OnRepeat,
    /// The songs played most after midnight.
    LateNight,
}

impl Smart {
    pub const ALL: [Smart; 3] = [Smart::Forgotten, Smart::OnRepeat, Smart::LateNight];

    pub fn name(self) -> &'static str {
        match self {
            Smart::Forgotten => "Forgotten favorites",
            Smart::OnRepeat => "On repeat",
            Smart::LateNight => "Late night",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Smart::Forgotten => "Songs you love that you haven't played in a month",
            Smart::OnRepeat => "What you've played most these two weeks",
            Smart::LateNight => "What you play after midnight",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Smart::Forgotten => "forgotten",
            Smart::OnRepeat => "repeat",
            Smart::LateNight => "late",
        }
    }

    pub fn from_key(key: &str) -> Option<Smart> {
        Smart::ALL.into_iter().find(|s| s.key() == key)
    }
}

/// A smart playlist's songs (named from `known`, songs played on this device), the first `n`.
pub fn smart_list(kind: Smart, known: &[Track], n: usize) -> Vec<Track> {
    Notes::load().smart(kind, known, crate::updates::now(), n)
}

/// The top songs by RaM points (played on this device), for "Mix Tastes".
pub fn top_tracks(n: usize) -> Vec<Track> {
    favorites(&crate::recent::tracks(), n).0.into_iter().map(|(t, _)| t).collect()
}

/// [`top_tracks`] as JSON (the link's `/top`).
pub fn top_json(n: usize) -> String {
    serde_json::to_string(&top_tracks(n)).unwrap_or_else(|_| "[]".into())
}

/// The Rewind as one line in the app's language ("RyM Rewind · Top artist: … · …").
pub fn rewind_text(r: &Rewind) -> String {
    use crate::i18n::tr;
    let dash = "—".to_string();
    format!(
        "RyM Rewind · {}: {} · {}: {} · {}: {:.1} {} · {}: {}",
        tr("Top artist"),
        r.top_artist.clone().unwrap_or_else(|| dash.clone()),
        tr("Late-night song"),
        r.late_night.as_ref().map_or_else(|| dash.clone(), |t| format!("{} - {}", t.title, t.artist)),
        tr("Listening time"),
        r.hours,
        tr("hours"),
        tr("Your mood"),
        r.mood.map_or(dash, |m| tr(BUCKETS[m]).to_string()),
    )
}

impl Notes {
    fn smart(&self, kind: Smart, known: &[Track], now: u64, n: usize) -> Vec<Track> {
        let by_id: HashMap<&str, &Track> = known.iter().map(|t| (t.video_id.as_str(), t)).collect();
        let month = 30 * 24 * 60 * 60;
        let mut rows: Vec<(&Track, f32)> = self
            .tracks
            .iter()
            .filter(|(id, _)| !self.hidden.contains(*id))
            .filter_map(|(id, s)| {
                let t = by_id.get(id.as_str())?;
                let ago = now.saturating_sub(s.last);
                let rank = match kind {
                    Smart::Forgotten => (s.points > 5.0 && ago > month).then_some(s.points),
                    Smart::OnRepeat => (ago < month / 2 && s.plays >= 2).then_some(s.plays as f32 + s.points / 1000.0),
                    Smart::LateNight => (s.buckets[3] > 0).then_some(s.buckets[3] as f32 + s.points / 1000.0),
                }?;
                Some((*t, rank))
            })
            .collect();
        rows.sort_by(|a, b| b.1.total_cmp(&a.1));
        rows.into_iter().take(n).map(|(t, _)| t.clone()).collect()
    }

    fn rewind(&self, known: &[Track], now: u64) -> Rewind {
        // This month: songs played in the last 30 days.
        let month = now.saturating_sub(30 * 24 * 60 * 60);
        let recent: Vec<(&String, &Score)> = self.tracks.iter().filter(|(_, s)| s.last >= month).collect();
        let mut by_time = [0u32; 4];
        for (_, s) in &recent {
            for (i, b) in s.buckets.iter().enumerate() {
                by_time[i] += *b as u32;
            }
        }
        let mood = (by_time.iter().sum::<u32>() > 0).then(|| (0..4).max_by_key(|i| by_time[*i]).unwrap_or(0));
        let by_id: HashMap<&str, &Track> = known.iter().map(|t| (t.video_id.as_str(), t)).collect();
        let late_night = recent
            .iter()
            .filter(|(_, s)| s.buckets[3] > 0)
            .filter_map(|(id, s)| by_id.get(id.as_str()).map(|t| ((*t).clone(), s.buckets[3])))
            .max_by_key(|(_, n)| *n)
            .map(|(t, _)| t);
        let top_artist = self
            .affinity
            .iter()
            .map(|(a, p)| (a, p + self.bias.get(a).copied().unwrap_or(0) as f32))
            .filter(|(_, p)| *p > 0.0)
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(a, _)| self.names.get(a).cloned().unwrap_or_else(|| a.clone()));
        Rewind { top_artist, late_night, hours: 0.0, mood }
    }
}

/// The favorites by RaM points, for the stats page: the songs with the most points now
/// (named from `known`, songs played on this device; others are left out) and the artists.
pub fn favorites(known: &[Track], n: usize) -> Favorites {
    let notes = Notes::load();
    let now = crate::updates::now();
    let by_id: HashMap<&str, &Track> = known.iter().map(|t| (t.video_id.as_str(), t)).collect();
    let mut songs: Vec<(Track, f32)> = notes
        .tracks
        .keys()
        .filter_map(|id| by_id.get(id.as_str()).map(|t| ((*t).clone(), notes.track_points(id, now))))
        .filter(|(_, p)| *p > 0.0)
        .collect();
    songs.sort_by(|a, b| b.1.total_cmp(&a.1));
    songs.truncate(n);
    let mut artists: Vec<(String, f32)> = notes
        .affinity
        .iter()
        .map(|(a, p)| (notes.names.get(a).cloned().unwrap_or_else(|| a.clone()), p + notes.bias.get(a).copied().unwrap_or(0) as f32))
        .filter(|(_, p)| *p > 0.0)
        .collect();
    artists.sort_by(|a, b| b.1.total_cmp(&a.1));
    artists.truncate(n);
    (songs, artists)
}

/// Up next from familiar songs (0) to new ones (4), 2 balanced, 5 automatic (the setting, set by
/// the app).
static DISCOVERY: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(2);

/// The steps of [`set_discovery`], as the settings show them.
pub const DISCOVERY_NAMES: [&str; 6] = ["Familiar", "Mostly familiar", "Balanced", "Mostly new", "New", "Automatic"];

/// "Familiar or new" in the settings: 0 favors songs you like, 4 songs never heard, 5 follows
/// how the new songs it suggests end (see [`auto_discovery`]).
pub fn set_discovery(level: u8) {
    DISCOVERY.store(level.min(5), std::sync::atomic::Ordering::Relaxed);
}

/// "Automatic": new songs heard about as often as known ones (less 15%, as new ones always are
/// a little less) stay balanced; heard more, more new ones; skipped more, more familiar ones.
/// Balanced until 8 of each ended.
/// shortcut: the 15% and the slope are a guess, tune them from the lab's ends once there are many.
fn auto_discovery(tried: [f32; 4]) -> u8 {
    let [new_heard, new_all, known_heard, known_all] = tried;
    if new_all < 8.0 || known_all < 8.0 {
        return 2;
    }
    let gap = new_heard / new_all - known_heard / known_all;
    (2.0 + (gap + 0.15) * 6.0).round().clamp(0.0, 4.0) as u8
}

/// The level used now: the setting, or what Automatic worked out.
fn discovery_level(tried: [f32; 4]) -> u8 {
    match DISCOVERY.load(std::sync::atomic::Ordering::Relaxed) {
        5 => auto_discovery(tried),
        n => n,
    }
}

/// What "Automatic" was on when the points were last read (the settings draw it often).
static AUTO_NOW: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(2);

/// What "Automatic" is on now, for the settings ("Automatic (Mostly new)").
pub fn auto_discovery_now() -> u8 {
    AUTO_NOW.load(std::sync::atomic::Ordering::Relaxed)
}

/// "Familiar or new" as the settings show it, in the app's language.
pub fn discovery_label(level: u8) -> String {
    use crate::i18n::tr;
    match level.min(5) {
        5 => format!("{} ({})", tr("Automatic"), tr(DISCOVERY_NAMES[auto_discovery_now() as usize])),
        n => tr(DISCOVERY_NAMES[n as usize]).to_string(),
    }
}

/// Points for familiar or new, by the level: a song never heard gains toward "new", a song
/// you like gains toward "familiar".
fn discovery_points(level: u8, heard_before: bool, liked_points: f32) -> i32 {
    let lean = level as i32 - 2;
    if !heard_before {
        lean * 8
    } else if liked_points > 5.0 {
        -lean * 6
    } else {
        0
    }
}

/// One change to the points file at a time (playing and the settings can come together).
static FILE: Mutex<()> = Mutex::new(());

/// The player's volume (0 to 1, bits of an f32), set by the audio.
static VOLUME: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3f80_0000);

/// The volume changed (the audio calls it): below [`QUIET_BELOW`] plays and skips count less.
pub fn set_volume(v: f32) {
    VOLUME.store(v.to_bits(), std::sync::atomic::Ordering::Relaxed);
}

/// Below this volume a song is in the background, not really listened to.
const QUIET_BELOW: f32 = 0.15;
/// What a play, a finish or a skip counts in the background.
const QUIET_SHARE: f32 = 0.3;

/// One song gave way to another: the old one's listening time counts (`listened` of `length`
/// seconds), then the new one is played; `manual`: picked by hand. Done off the UI thread.
pub fn moved_on(left: Option<(Track, f32, f32)>, next: Track, manual: bool) {
    std::thread::spawn(move || {
        let _one = FILE.lock();
        let mut notes = Notes::load();
        notes.quiet = f32::from_bits(VOLUME.load(std::sync::atomic::Ordering::Relaxed)) < QUIET_BELOW;
        let now = crate::updates::now();
        if let Some((t, listened, length)) = left.filter(|(t, ..)| !t.video_id.is_empty()) {
            notes.left(&t, listened, length);
            // What became of the suggestion, for the sources' weights and the lab; the learned
            // ranker trains again once enough new ends came in.
            crate::outcomes::record(&t, listened, length);
            crate::ranker::retrain_if_due();
        }
        // What's known about the new song now, before its play counts (the lab compares it with
        // how the song ends).
        let artist = first_artist(&next.artist);
        let prior = notes.tracks.get(&next.video_id);
        crate::outcomes::started(
            &next.video_id,
            crate::outcomes::Features {
                song_points: notes.track_points(&next.video_id, now),
                artist_points: notes.artist_points(&artist),
                plays: prior.map_or(0, |s| s.plays),
                hours_since: prior.map_or(-1.0, |s| now.saturating_sub(s.last) as f32 / 3600.0),
            },
        );
        notes.played(&next, manual, now);
        notes.save();
    });
}

/// What the settings show: songs with points, and the artists with the most.
pub struct Summary {
    pub tracked: usize,
    pub top_artists: Vec<String>,
}

pub fn summary() -> Summary {
    let _one = FILE.lock();
    Notes::load().summary()
}

/// "Reset all points": every song's and artist's points back to 0 (kinds and hidden songs stay).
pub fn reset_all() {
    let _one = FILE.lock();
    let mut notes = Notes::load();
    notes.reset_all();
    notes.save();
}

/// A week, for the weekly reset.
const WEEK: u64 = 7 * 24 * 60 * 60;

/// A reset date as written in the settings ("2026-12-31", spaces around are fine); `None` when it
/// isn't a real date.
pub fn reset_date(text: &str) -> Option<String> {
    chrono::NaiveDate::parse_from_str(text.trim(), "%Y-%m-%d").ok().map(|d| d.format("%Y-%m-%d").to_string())
}

/// Today's date where the user is, as the settings write dates.
pub fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

/// Why the points reset by themselves now, if they do: the day the user picked has come, or a
/// week has passed since the last reset with the weekly reset on (it's off unless turned on).
#[derive(Debug, PartialEq, Eq)]
pub enum Due {
    Date,
    Week,
}

pub fn reset_due(date: &str, weekly: bool, last_reset: u64, now: u64, today: &str) -> Option<Due> {
    if !date.is_empty() && today >= date {
        return Some(Due::Date);
    }
    (weekly && now.saturating_sub(last_reset) >= WEEK).then_some(Due::Week)
}

/// "Reset negative points only": skipped songs and artists back to 0; favorites stay.
pub fn reset_negative() {
    let _one = FILE.lock();
    let mut notes = Notes::load();
    notes.reset_negative();
    notes.save();
}

/// "Recommend more" in a song's menu: its artist comes up more in Up next and For you.
pub fn recommend_more(t: &Track) {
    let _one = FILE.lock();
    let mut notes = Notes::load();
    notes.hidden.remove(&t.video_id);
    let artist = first_artist(&t.artist);
    if !artist.is_empty() {
        let b = notes.bias.entry(artist).or_default();
        *b = (*b + 25).min(50);
    }
    notes.save();
}

/// What RaM points learned, as plain lines for the AI to put in words ("Describe my taste").
/// Artists' names, kinds by time of day, and how new songs do: no song ids, no times.
pub fn taste_facts() -> String {
    let _one = FILE.lock();
    Notes::load().taste_facts()
}

/// "Correct it": the artists the AI read from the user's words get more (or fewer) suggestions,
/// as "Recommend more" / "Don't recommend" would. Only artists RaM points knows; returns them as
/// written.
pub fn apply_taste_fix(more: &[String], less: &[String]) -> (Vec<String>, Vec<String>) {
    let _one = FILE.lock();
    let mut notes = Notes::load();
    let done = notes.fix_taste(more, less);
    notes.save();
    done
}

/// "Don't recommend": the song is never suggested again, and its artist a little less.
pub fn dont_recommend(t: &Track) {
    let _one = FILE.lock();
    let mut notes = Notes::load();
    notes.hidden.insert(t.video_id.clone());
    let artist = first_artist(&t.artist);
    if !artist.is_empty() {
        let b = notes.bias.entry(artist).or_default();
        *b = (*b - 20).max(-60);
    }
    notes.save();
}

/// "Only this kind" (Settings): For you shows only it. None: every kind heard.
pub fn only_kind() -> Option<Kind> {
    Kind::from_name(&crate::config::Config::load().only_kind)
}

/// YouTube's home-page items kept to `kinds`. YouTube puts like with like on a shelf, so a shelf
/// mostly of another kind goes whole (its songs nothing tells about are of that kind too). With
/// "Only this kind" (`strict`), a song nothing tells about stays only on a shelf of the kind,
/// or when the kind is songs.
pub fn keep_kinds(notes: &Notes, items: Vec<Track>, kinds: &[Kind], strict: bool) -> Vec<Track> {
    let mut shelf_counts: HashMap<String, (usize, usize)> = HashMap::new();
    for t in &items {
        if let Some(k) = notes.kind_of(t) {
            let e = shelf_counts.entry(t.album.clone()).or_default();
            if kinds.contains(&k) { e.0 += 1 } else { e.1 += 1 }
        }
    }
    let other_shelf = |album: &str| shelf_counts.get(album).is_some_and(|(fit, other)| *other >= 2 && *other * 3 >= (*fit + *other));
    let fit_shelf = |album: &str| shelf_counts.get(album).is_some_and(|(fit, other)| *fit >= 2 && *fit * 3 >= 2 * (*fit + *other));
    items
        .into_iter()
        .filter(|t| match notes.kind_of(t) {
            Some(k) => kinds.contains(&k),
            None if other_shelf(&t.album) => false,
            None => !strict || kinds.contains(&Kind::Songs) || fit_shelf(&t.album),
        })
        .collect()
}

/// Artists of `tracks` to ask the AI about (at most `max`): never put in a kind by the user, the
/// AI or their songs' words, and not asked before; each with up to 3 of their titles.
pub fn unknown_for_ai(tracks: &[Track], max: usize) -> Vec<(String, Vec<String>)> {
    let notes = Notes::load();
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    let mut keys: Vec<String> = Vec::new();
    for t in tracks {
        let key = first_artist(&t.artist);
        if key.is_empty()
            || notes.fixed.contains_key(&key)
            || notes.ai.contains_key(&key)
            || notes.ai_asked.contains(&key)
            || word_kind(t).is_some()
            || notes.artist_kind(&key).is_some()
        {
            continue;
        }
        match keys.iter().position(|k| *k == key) {
            Some(i) => {
                if out[i].1.len() < 3 && !out[i].1.contains(&t.title) {
                    out[i].1.push(t.title.clone());
                }
            }
            None if out.len() < max => {
                keys.push(key);
                let shown = t.artist.split([',', '&', '·']).next().unwrap_or(&t.artist).trim().to_string();
                out.push((shown, vec![t.title.clone()]));
            }
            None => {}
        }
    }
    out
}

/// The AI's kinds for the artists in `asked` (as sent: [`unknown_for_ai`]'s names), kept; each
/// artist asked is marked, told or not.
pub fn learn_ai_kinds(asked: &[String], found: &HashMap<String, Kind>) {
    let _one = FILE.lock();
    let mut notes = Notes::load();
    for a in asked {
        let key = first_artist(a);
        if key.is_empty() {
            continue;
        }
        if let Some(k) = found.get(a) {
            notes.ai.insert(key.clone(), *k);
        }
        notes.ai_asked.insert(key);
    }
    notes.save();
    forget_whole();
}

/// How many artists the AI has put in a kind (for the settings).
pub fn ai_kind_count() -> usize {
    Notes::load().ai.len()
}

/// The kind of a song by its artist and words, with what's learned (for the menus).
pub fn kind_of_track(t: &Track) -> Kind {
    Notes::load().kind_of(t).unwrap_or(Kind::Songs)
}

/// Songs already looked at by [`plays_whole`] (the answer kept, so the player's tick doesn't read
/// the notes again and again).
static WHOLE: std::sync::LazyLock<std::sync::Mutex<HashMap<String, bool>>> = std::sync::LazyLock::new(Default::default);

/// After the new kinds are saved: cleared earlier, the player's tick could keep the old answer.
fn forget_whole() {
    if let Ok(mut m) = WHOLE.lock() {
        m.clear();
    }
}

/// Quran and talks play whole (backlog 47): no Smart Automix or crossfade into or out of them, so
/// a verse or a sentence isn't cut or mixed with music.
pub fn plays_whole(t: &Track) -> bool {
    if let Some(w) = WHOLE.lock().ok().and_then(|m| m.get(&t.video_id).copied()) {
        return w;
    }
    let w = matches!(kind_of_track(t), Kind::Quran | Kind::Talk);
    if let Ok(mut m) = WHOLE.lock() {
        if m.len() > 2000 {
            m.clear();
        }
        m.insert(t.video_id.clone(), w);
    }
    w
}

/// No blend between `now` and `next` when either plays whole.
pub fn blends(now: Option<&Track>, next: Option<&Track>) -> bool {
    !now.is_some_and(plays_whole) && !next.is_some_and(plays_whole)
}

/// The user says the song's artist is of `kind`: kept, and it wins over words and radios.
pub fn correct(t: &Track, kind: Kind) {
    let _one = FILE.lock();
    let mut notes = Notes::load();
    let artist = first_artist(&t.artist);
    if artist.is_empty() {
        return;
    }
    notes.fixed.insert(artist.clone(), kind);
    let mut seen = [0u32; 5];
    seen[kind as usize] = 12;
    notes.artists.insert(artist, seen);
    notes.save();
    forget_whole();
}

/// How much of each kind is in `tracks` (the songs played lately, for the stats page).
pub fn kind_counts(tracks: &[Track]) -> [usize; 5] {
    let notes = Notes::load();
    let mut out = [0usize; 5];
    for t in tracks {
        out[notes.kind_of(t).unwrap_or(Kind::Songs) as usize] += 1;
    }
    out
}

/// Artists kept, at most (the least seen go first).
const ARTISTS_KEPT: usize = 2000;

impl Notes {
    fn path() -> std::path::PathBuf {
        crate::data_dir().join("ram-points.json")
    }

    pub fn load() -> Notes {
        let mut notes: Notes = std::fs::read_to_string(Self::path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        notes.rekey();
        AUTO_NOW.store(auto_discovery(notes.tried), std::sync::atomic::Ordering::Relaxed);
        notes
    }

    pub fn save(&mut self) {
        self.names.retain(|a, _| self.affinity.contains_key(a));
        if self.tracks.len() > TRACKS_KEPT {
            let mut all: Vec<(String, f32)> = self.tracks.iter().map(|(id, s)| (id.clone(), s.points.abs())).collect();
            all.sort_by(|a, b| b.1.total_cmp(&a.1));
            let keep: HashSet<String> = all.into_iter().take(TRACKS_KEPT).map(|(id, _)| id).collect();
            self.tracks.retain(|id, _| keep.contains(id));
        }
        if self.artists.len() > ARTISTS_KEPT {
            let mut totals: Vec<(String, u32)> = self.artists.iter().map(|(a, c)| (a.clone(), c.iter().sum())).collect();
            totals.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
            let keep: HashSet<String> = totals.into_iter().take(ARTISTS_KEPT).map(|(a, _)| a).collect();
            self.artists.retain(|a, _| keep.contains(a));
        }
        if let Ok(json) = serde_json::to_string(self) {
            let _ = std::fs::create_dir_all(crate::data_dir());
            let _ = crate::write_atomic(&Self::path(), json);
        }
    }

    /// `delta` points to the song, and 30% of it to its artist.
    fn give(&mut self, t: &Track, delta: f32) {
        if t.video_id.is_empty() || delta == 0.0 {
            return;
        }
        let s = self.tracks.entry(t.video_id.clone()).or_default();
        s.points = (s.points + delta).clamp(-100.0, 100.0);
        let artist = first_artist(&t.artist);
        if !artist.is_empty() {
            let written = t.artist.split([',', '&']).next().unwrap_or_default().trim().to_string();
            self.names.entry(artist.clone()).or_insert(written);
            let a = self.affinity.entry(artist).or_default();
            *a = (*a + delta * TO_ARTIST).clamp(-60.0, 60.0);
        }
    }

    /// The song starts. Picked by hand, its minus points go first (back to 0).
    pub fn played(&mut self, t: &Track, manual: bool, now: u64) {
        if t.video_id.is_empty() {
            return;
        }
        // Played again by hand soon after (and not skipped before): a replay.
        let replay = manual && self.tracks.get(&t.video_id).is_some_and(|s| s.points >= 0.0 && s.last > 0 && now.saturating_sub(s.last) < REPLAY_WITHIN);
        if manual && let Some(below) = self.tracks.get(&t.video_id).map(|s| s.points).filter(|p| *p < 0.0) {
            self.give(t, -below);
        }
        // Suggested (not picked by hand): new to you or not, for "Familiar or new" on Automatic.
        self.fresh = (!manual).then(|| (t.video_id.clone(), !self.tracks.contains_key(&t.video_id)));
        self.give(t, (PLAY + if replay { REPLAY } else { 0.0 }) * self.share());
        let s = self.tracks.entry(t.video_id.clone()).or_default();
        s.last = now;
        if now.saturating_sub(s.week) >= WEEK {
            s.week = now;
            s.plays = 0;
        }
        s.plays += 1;
        // The time of day it was played in.
        let hour = local_hour(now);
        let b = &mut s.buckets[bucket(hour)];
        *b = b.saturating_add(1);
        self.heard_with(t, now);
        // What kind plays at this hour (local time).
        if let Some(k) = self.kind_of(t) {
            self.hours[k as usize][hour % 24] += 1;
        }
    }

    /// The other device's song points: the newer play of each song wins.
    /// The points as text for the other device or a file (see [`merge_scores`](Self::merge_scores)):
    /// a `#reset` line, a `#artist` line per artist, then a line per song.
    pub fn export(&self) -> String {
        let clean = |s: &str| s.replace(['\t', '\n'], " ");
        let mut out = vec![format!("#reset\t{}", self.reset_at)];
        out.extend(self.affinity.iter().map(|(a, p)| format!("#artist\t{}\t{p}\t{}", clean(a), clean(self.names.get(a).map_or("", String::as_str)))));
        out.extend(self.tracks.iter().map(|(id, s)| format!("{}\t{}\t{}\t{}\t{}", clean(id), s.points, s.last, s.plays, s.week)));
        out.join("\n")
    }

    pub fn merge_scores(&mut self, text: &str) -> usize {
        self.merge(text, false)
    }

    /// `restore`: a file the user picked: its points come back even from before a reset here.
    fn merge(&mut self, text: &str, restore: bool) -> usize {
        let mut changed = 0;
        // Their last reset, when newer than this device's: this one resets too (songs played here
        // since then stay).
        let theirs_reset = text.lines().find_map(|l| l.strip_prefix("#reset\t")).and_then(incoming::time).unwrap_or(0);
        if theirs_reset > self.reset_at && !restore {
            self.tracks.retain(|_, s| s.last >= theirs_reset);
            self.affinity.clear();
            self.bias.clear();
            self.names.clear();
            self.reset_at = theirs_reset;
            changed += 1;
        }
        // Artists' points come only from a device reset as lately (an older one's are from before the reset).
        let artists_ok = restore || theirs_reset >= self.reset_at;
        for line in text.lines() {
            let f: Vec<&str> = line.split('\t').collect();
            // An artist's points: taken when this device has none for them.
            if f.first() == Some(&"#artist") {
                if artists_ok
                    && let (Some(a), Some(p)) = (f.get(1).and_then(|a| incoming::name(a)), f.get(2).and_then(|p| incoming::points(p)))
                    && !self.affinity.contains_key(&a)
                {
                    if let Some(name) = f.get(3).and_then(|n| incoming::name(n)) {
                        self.names.insert(a.clone(), name);
                    }
                    self.affinity.insert(a, p);
                    changed += 1;
                }
                continue;
            }
            if f.len() < 3 || !incoming::song_id(f[0]) {
                continue;
            }
            let (Some(points), Some(last)) = (incoming::points(f[1]), incoming::time(f[2])) else { continue };
            // Played before the last reset: it stays reset (a file the user picked brings it back).
            if last < self.reset_at && !restore {
                continue;
            }
            // Times of day aren't sent: this device's own stay.
            let buckets = self.tracks.get(f[0]).map(|s| s.buckets).unwrap_or_default();
            let theirs = Score {
                points,
                last,
                plays: f.get(3).and_then(|p| p.trim().parse::<u32>().ok()).map_or(0, |p| p.min(100_000)),
                week: f.get(4).and_then(|w| incoming::time(w)).unwrap_or(0),
                buckets,
            };
            match self.tracks.get(f[0]) {
                Some(mine) if mine.last >= theirs.last => {}
                _ => {
                    self.tracks.insert(f[0].to_string(), theirs);
                    changed += 1;
                }
            }
        }
        changed
    }

    /// A sign the song is loved: its points go up (and 30% to its artist).
    pub fn love(&mut self, t: &Track, how: Love) {
        self.give(t, how.points());
    }

    /// The song stopped after `listened` of its `length` seconds: a quick skip loses points,
    /// hearing it to the end gives some.
    pub fn left(&mut self, t: &Track, listened: f32, length: f32) {
        let points = heard_points(listened, length) * self.share();
        if points != 0.0 {
            self.give(t, points);
        }
        let now = crate::updates::now();
        if let Some((id, new)) = self.fresh.take()
            && id == t.video_id
            && !self.quiet
        {
            self.tried.iter_mut().for_each(|n| *n *= 0.99);
            let at = if new { 0 } else { 2 };
            self.tried[at] += crate::outcomes::is_good(listened, length) as u8 as f32;
            self.tried[at + 1] += 1.0;
        }
        if !is_skip(listened, length) {
            self.last_heard = Some((first_artist(&t.artist), now));
        } else if !self.quiet {
            self.skipped_after(&first_artist(&t.artist), now);
        }
    }

    /// 1, or [`QUIET_SHARE`] for a song in the background.
    fn share(&self) -> f32 {
        if self.quiet { QUIET_SHARE } else { 1.0 }
    }

    /// `b` was skipped right after the artist last heard, in the same session.
    fn skipped_after(&mut self, b: &str, now: u64) {
        let Some((a, at)) = self.last_heard.clone() else { return };
        if b.is_empty() || a.is_empty() || a == b || now.saturating_sub(at) > SESSION_GAP {
            return;
        }
        *self.apart.entry(format!("{a}>{b}")).or_default() += 1;
        if self.apart.len() > TOGETHER_KEPT {
            let mut pairs: Vec<(String, u32)> = self.apart.drain().collect();
            pairs.sort_by_key(|p| std::cmp::Reverse(p.1));
            pairs.truncate(TOGETHER_KEPT * 3 / 4);
            self.apart = pairs.into_iter().collect();
        }
    }

    /// How often `b` was skipped right after `a` (less each time they were heard together since).
    pub fn apart(&self, a: &str, b: &str) -> u32 {
        self.apart.get(&format!("{a}>{b}")).copied().unwrap_or(0)
    }

    /// Two artists' place together: how often they were heard one after the other.
    pub fn together(&self, a: &str, b: &str) -> u32 {
        if a.is_empty() || b.is_empty() || a == b {
            return 0;
        }
        let key = if a < b { format!("{a}|{b}") } else { format!("{b}|{a}") };
        self.together.get(&key).copied().unwrap_or(0)
    }

    /// The song starting follows the artist last heard in the same session: they go together.
    fn heard_with(&mut self, t: &Track, now: u64) {
        let b = first_artist(&t.artist);
        let Some((a, at)) = self.last_heard.clone() else { return };
        if b.is_empty() || a.is_empty() || a == b || now.saturating_sub(at) > SESSION_GAP {
            return;
        }
        let key = if a < b { format!("{a}|{b}") } else { format!("{b}|{a}") };
        *self.together.entry(key).or_default() += 1;
        let apart = format!("{a}>{b}");
        if let Some(n) = self.apart.get_mut(&apart) {
            *n -= 1;
            if *n == 0 {
                self.apart.remove(&apart);
            }
        }
        if self.together.len() > TOGETHER_KEPT {
            let mut pairs: Vec<(String, u32)> = self.together.drain().collect();
            pairs.sort_by_key(|p| std::cmp::Reverse(p.1));
            pairs.truncate(TOGETHER_KEPT * 3 / 4);
            self.together = pairs.into_iter().collect();
        }
    }

    /// The song's points now: 5% less each day since it played (minus points 15%), a third for
    /// 6 hours after, and less while it was heard a lot this week (fatigue).
    pub fn track_points(&self, id: &str, now: u64) -> f32 {
        let Some(s) = self.tracks.get(id) else { return 0.0 };
        let ago = now.saturating_sub(s.last);
        let decay = if s.points < 0.0 { DECAY_NEGATIVE } else { DECAY };
        let mut p = s.points * decay.powf(ago as f32 / DAY as f32);
        if p > 0.0 && ago < COOLDOWN_SECS {
            p *= COOLDOWN;
        }
        if p > 0.0 && s.plays >= FATIGUE_PLAYS && now.saturating_sub(s.week) < WEEK {
            p *= FATIGUE;
        }
        p * bucket_boost(&s.buckets, bucket(local_hour(now)))
    }

    /// The artist's points: from their songs, and "Recommend more" / "Don't recommend".
    pub fn artist_points(&self, artist: &str) -> f32 {
        self.affinity.get(artist).copied().unwrap_or(0.0)
    }

    /// What songs and artists add to a song's place in a list.
    fn liking(&self, t: &Track, artist: &str, now: u64) -> i32 {
        self.track_points(&t.video_id, now).round().clamp(-40.0, 40.0) as i32 + self.artist_points(artist).round().clamp(-30.0, 30.0) as i32
    }

    pub fn summary(&self) -> Summary {
        let mut artists: Vec<(&String, f32)> = self.affinity.iter().map(|(a, n)| (a, n + self.bias.get(a).copied().unwrap_or(0) as f32)).filter(|(_, n)| *n > 0.0).collect();
        artists.sort_by(|a, b| b.1.total_cmp(&a.1));
        Summary { tracked: self.tracks.len(), top_artists: artists.into_iter().take(5).map(|(a, _)| self.names.get(a).unwrap_or(a).clone()).collect() }
    }

    /// See [`apply_taste_fix`]: each artist once (named twice, or in both lists, the first counts).
    fn fix_taste(&mut self, more: &[String], less: &[String]) -> (Vec<String>, Vec<String>) {
        let mut seen = HashSet::new();
        let mut done = (Vec::new(), Vec::new());
        for (names, step, out) in [(more, 25, &mut done.0), (less, -20, &mut done.1)] {
            for name in names {
                let key = first_artist(name);
                let Some(written) = self.names.get(&key).cloned() else { continue };
                if !seen.insert(key.clone()) {
                    continue;
                }
                let b = self.bias.entry(key).or_default();
                *b = (*b + step).clamp(-60, 50);
                out.push(written);
            }
        }
        done
    }

    fn taste_facts(&self) -> String {
        let name = |a: &String| self.names.get(a).unwrap_or(a).clone();
        let mut artists: Vec<(&String, f32)> = self.affinity.iter().map(|(a, n)| (a, n + self.bias.get(a).copied().unwrap_or(0) as f32)).collect();
        artists.sort_by(|a, b| b.1.total_cmp(&a.1));
        let liked: Vec<String> = artists.iter().filter(|(_, n)| *n > 3.0).take(15).map(|(a, _)| name(a)).collect();
        let skipped: Vec<String> = artists.iter().rev().filter(|(_, n)| *n < -3.0).take(8).map(|(a, _)| name(a)).collect();
        let mut out = vec![format!("Songs with points: {}", self.tracks.len()), format!("Artists liked most (most first): {}", liked.join(", ")), format!("Artists often skipped: {}", skipped.join(", "))];
        for (i, part) in BUCKETS.iter().enumerate() {
            let hours: Vec<usize> = (0..24).filter(|h| bucket(*h) == i).collect();
            let mut kinds: Vec<(Kind, u32)> = Kind::ALL.iter().map(|k| (*k, hours.iter().map(|h| self.hours[*k as usize][*h]).sum())).filter(|(_, n)| *n > 0).collect();
            kinds.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
            if !kinds.is_empty() {
                out.push(format!("{part}: {}", kinds.iter().map(|(k, n)| format!("{} {n}", k.name())).collect::<Vec<_>>().join(", ")));
            }
        }
        let [nh, na, kh, ka] = self.tried;
        if na >= 3.0 && ka >= 3.0 {
            out.push(format!("Suggested new songs heard through: {:.0}%, known ones: {:.0}%", nh / na * 100.0, kh / ka * 100.0));
        }
        let mut apart: Vec<(&String, &u32)> = self.apart.iter().filter(|(_, n)| **n >= 2).collect();
        apart.sort_by_key(|(_, n)| std::cmp::Reverse(**n));
        let apart: Vec<String> = apart.iter().take(5).filter_map(|(k, _)| k.split_once('>').map(|(a, b)| format!("{} then {}", name(&a.to_string()), name(&b.to_string())))).collect();
        if !apart.is_empty() {
            out.push(format!("Skipped when one came after the other: {}", apart.join("; ")));
        }
        out.join("
")
    }

    pub fn reset_all(&mut self) {
        self.tracks.clear();
        self.affinity.clear();
        self.bias.clear();
        self.names.clear();
        self.apart.clear();
        self.tried = [0.0; 4];
        self.reset_at = crate::updates::now();
    }

    pub fn reset_negative(&mut self) {
        self.tracks.retain(|_, s| s.points >= 0.0);
        self.affinity.retain(|_, n| *n >= 0.0);
        self.bias.retain(|_, n| *n >= 0);
        self.apart.clear();
    }

    fn add(&mut self, artist: &str, kind: Kind, weight: u32) {
        if artist.is_empty() {
            return;
        }
        let seen = self.artists.entry(artist.to_string()).or_default();
        seen[kind as usize] += weight;
        // Halved now and then, so what's seen lately counts most.
        if seen.iter().sum::<u32>() > 120 {
            seen.iter_mut().for_each(|n| *n /= 2);
        }
    }

    /// The artist's kind, once it's clear (seen enough, and mostly with one kind).
    fn artist_kind(&self, artist: &str) -> Option<Kind> {
        let seen = self.artists.get(artist)?;
        let total: u32 = seen.iter().sum();
        let (best, n) = seen.iter().enumerate().max_by_key(|(_, n)| **n)?;
        (total >= 3 && n * 10 >= total * 7).then_some(Kind::ALL[best])
    }

    /// The song's kind: the user's word for its artist, else its words, else its artist's;
    /// `None` when nothing tells.
    pub fn kind_of(&self, t: &Track) -> Option<Kind> {
        let artist = first_artist(&t.artist);
        self.fixed.get(&artist).copied().or_else(|| word_kind(t)).or_else(|| self.ai.get(&artist).copied()).or_else(|| self.artist_kind(&artist))
    }

    /// The kind of a radio's song: its own, else the kind known for most of its radio (a few
    /// that aren't songs are enough: a latmiya's radio is mostly latmiyat), else songs.
    pub fn seed_kind(&self, seed: &Track, radio: &[Track]) -> Kind {
        if let Some(k) = self.kind_of(seed) {
            return k;
        }
        let mut count = [0usize; 5];
        for t in radio {
            if let Some(k) = self.kind_of(t) {
                count[k as usize] += 1;
            }
        }
        let (best, n) = (1..5).map(|i| (i, count[i])).max_by_key(|(_, n)| *n).unwrap_or((0, 0));
        if n >= 2 && n * 4 >= radio.len() { Kind::ALL[best] } else { Kind::Songs }
    }

    /// What a radio teaches: an artist with telling words gets their kind (counts three), the
    /// others the radio's kind (counts one) when it doesn't go against what's known of them
    /// (and, for a radio that isn't songs, when they're in the seed's writing).
    pub fn learn(&mut self, kind: Kind, seed: &Track, radio: &[Track]) {
        let seed_script = script(seed);
        for t in std::iter::once(seed).chain(radio) {
            let artist = first_artist(&t.artist);
            if self.fixed.contains_key(&artist) {
                continue;
            }
            match word_kind(t) {
                Some(k) => self.add(&artist, k, 3),
                None if self.artist_kind(&artist).is_none_or(|k| k == kind) && (kind == Kind::Songs || script(t) == seed_script) => {
                    self.add(&artist, kind, 1)
                }
                None => {}
            }
        }
    }
}

/// xorshift: enough to stir equal points a little.
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: u32) -> i32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as i32
    }
}

struct Scored {
    t: Track,
    points: i32,
    artist: String,
    liked: bool,
}

/// The best first, `n` at most: the same artist as the last song loses 20 points (8 for the
/// one before), a liked song only after `liked_every` others, `per_artist` songs per artist.
fn order(mut cands: Vec<Scored>, n: usize, liked_every: usize, per_artist: Option<usize>) -> Vec<Track> {
    let mut out = Vec::new();
    let mut last: [String; 2] = Default::default();
    let mut last_album = String::new();
    let mut since_liked = 0usize;
    let mut per: HashMap<String, usize> = HashMap::new();
    while out.len() < n {
        let best = cands
            .iter()
            .enumerate()
            .filter(|(_, s)| !s.liked || since_liked >= liked_every)
            .filter(|(_, s)| s.artist.is_empty() || per_artist.is_none_or(|m| per.get(&s.artist).copied().unwrap_or(0) < m))
            .min_by_key(|(_, s)| {
                let repeat = if s.artist.is_empty() {
                    0
                } else if s.artist == last[0] {
                    20
                } else if s.artist == last[1] {
                    8
                } else {
                    0
                };
                // Variety: two songs of the same album back to back lose points too.
                let same_album = if !s.t.album.is_empty() && s.t.album == last_album { 12 } else { 0 };
                -(s.points - repeat - same_album)
            })
            .map(|(i, _)| i);
        let Some(i) = best else { break };
        let s = cands.remove(i);
        since_liked = if s.liked { 0 } else { since_liked + 1 };
        *per.entry(s.artist.clone()).or_default() += 1;
        last = [s.artist.clone(), std::mem::take(&mut last[0])];
        last_album = s.t.album.clone();
        out.push(s.t);
    }
    out
}

/// What was played lately: when each song last played (seconds since 1970), and now.
pub struct Lately {
    pub played_at: HashMap<String, u64>,
    pub now: u64,
}

impl Lately {
    /// From the songs played on this computer.
    pub fn load() -> Lately {
        Lately { played_at: crate::recent::load().into_iter().map(|p| (p.track.video_id, p.last)).collect(), now: crate::updates::now() }
    }

    fn played_ago(&self, id: &str) -> Option<u64> {
        self.played_at.get(id).map(|at| self.now.saturating_sub(*at))
    }
}

const HOUR: u64 = 60 * 60;
const DAY: u64 = 24 * HOUR;

/// Count liked artists and find radio matches in one pass, keeping liked songs in their order.
fn liked_for_radio<'a>(liked: &'a [Track], seed_artist: &str, radio_artists: &HashSet<String>) -> (HashMap<String, usize>, Vec<&'a Track>) {
    let mut counts = HashMap::new();
    let mut matches = Vec::new();
    for track in liked {
        let artist = first_artist(&track.artist);
        if !artist.is_empty() && (artist == seed_artist || radio_artists.contains(&artist)) {
            matches.push(track);
        }
        *counts.entry(artist).or_default() += 1;
    }
    (counts, matches)
}

#[cfg(test)]
mod liked_radio_checks {
    use super::*;

    fn old<'a>(liked: &'a [Track], seed: &str, radio: &HashSet<String>) -> (HashMap<String, usize>, Vec<&'a Track>) {
        let mut counts = HashMap::new();
        for track in liked {
            *counts.entry(first_artist(&track.artist)).or_default() += 1;
        }
        let matches = liked.iter().filter(|track| {
            let artist = first_artist(&track.artist);
            !artist.is_empty() && (artist == seed || radio.contains(&artist))
        }).collect();
        (counts, matches)
    }

    fn tracks(count: usize) -> Vec<Track> {
        (0..count).map(|i| Track {
            video_id: i.to_string(), title: format!("Song {i}"),
            artist: match i % 5 { 0 => "  Adele - Topic", 1 => "AdeleVEVO, Guest", 2 => "فنان عربي", 3 => "", _ => "Other & guest" }.into(),
            album: String::new(), duration: String::new(), thumb: None, album_id: None, artist_id: None, link: None,
        }).collect()
    }

    #[test]
    fn liked_radio_matches_previous_counts_and_order() {
        let liked = tracks(101);
        for (seed, radio) in [("adele", HashSet::from(["فنان عربي".into()])), ("", HashSet::new()), ("other", HashSet::from(["adele".into()]))] {
            let (a, b) = old(&liked, seed, &radio);
            let (c, d) = liked_for_radio(&liked, seed, &radio);
            assert_eq!(a, c);
            assert_eq!(b.iter().map(|t| &t.video_id).collect::<Vec<_>>(), d.iter().map(|t| &t.video_id).collect::<Vec<_>>());
        }
    }

    #[test]
    #[ignore = "manual performance measurement"]
    fn measure_liked_radio_preparation() {
        use std::{hint::black_box, time::Instant};
        let liked = tracks(10_000);
        let radio = HashSet::from(["فنان عربي".into()]);
        let mut before = Vec::new();
        let mut after = Vec::new();
        for _ in 0..11 {
            let start = Instant::now();
            let mut counts: HashMap<String, usize> = HashMap::new();
            for track in black_box(&liked) {
                *counts.entry(first_artist(&track.artist)).or_default() += 1;
            }
            let matches = liked.iter().filter(|track| {
                let artist = first_artist(&track.artist);
                !artist.is_empty() && (artist == "adele" || radio.contains(&artist))
            }).count();
            black_box((counts, matches));
            before.push(start.elapsed().as_secs_f64() * 1000.0);
            let start = Instant::now();
            black_box(liked_for_radio(black_box(&liked), "adele", &radio));
            after.push(start.elapsed().as_secs_f64() * 1000.0);
        }
        before.sort_by(f64::total_cmp);
        after.sort_by(f64::total_cmp);
        println!("10,000 liked songs median: before {:.3} ms, after {:.3} ms", before[5], after[5]);
    }
}

/// Up next for the playing song (`seed`) from its radio: only its kind, songs by its artist and
/// ones like it first, liked songs (same artist or an artist of the radio) one in four at
/// most, nothing in `skip` (played or queued), no song twice. `heard`: first artists heard this
/// session. Learns from the radio.
pub fn up_next(radio: Vec<Track>, seed: &Track, liked: &[Track], skip: &HashSet<String>, heard: &HashSet<String>, random: u64) -> Vec<Track> {
    // One writer at a time: moved_on's thread saves this file too (else one save loses the other's).
    let _one = FILE.lock();
    let mut notes = Notes::load();
    let out = rank_up_next(&mut notes, radio, seed, liked, skip, heard, &Lately::load(), random);
    notes.save();
    out
}

#[allow(clippy::too_many_arguments)]
fn rank_up_next(notes: &mut Notes, radio: Vec<Track>, seed: &Track, liked: &[Track], skip: &HashSet<String>, heard: &HashSet<String>, lately: &Lately, random: u64) -> Vec<Track> {
    let kind = notes.seed_kind(seed, &radio);
    notes.learn(kind, seed, &radio);
    let seed_artist = first_artist(&seed.artist);
    let seed_script = script(seed);
    let radio_artists: HashSet<String> = radio.iter().map(|t| first_artist(&t.artist)).collect();
    let (liked_artists, liked_ones) = liked_for_radio(liked, &seed_artist, &radio_artists);
    // The playing song's feel (tempo and energy), when it was measured.
    let seed_feel = crate::feel::get(&seed.video_id);
    let level = discovery_level(notes.tried);
    let mut rng = Rng(random | 1);
    let mut ids: HashSet<String> = HashSet::from([seed.video_id.clone()]);
    let mut keys: HashSet<String> = HashSet::from([same_song_key(seed)]);
    let len = radio.len().max(1) as i32;
    let from_radio = radio.into_iter().enumerate().map(|(i, t)| (t, 30 - 30 * i as i32 / len, false));
    let mut cands = Vec::new();
    for (t, base, is_liked) in from_radio.chain(liked_ones.into_iter().cloned().map(|t| (t, 0, true))) {
        if t.link.is_some() || t.video_id.is_empty() || skip.contains(&t.video_id) || notes.hidden.contains(&t.video_id) {
            continue;
        }
        // Only the seed's kind. A song nothing tells about may come with a radio (a little
        // lower when the seed isn't a song); a liked one must be known to fit.
        let fit = match notes.kind_of(&t) {
            Some(k) if k == kind => 0,
            Some(_) => continue,
            None if kind == Kind::Songs => 0,
            None if is_liked || script(&t) != seed_script => continue,
            None => -12,
        };
        if !ids.insert(t.video_id.clone()) || !keys.insert(same_song_key(&t)) {
            continue;
        }
        let artist = first_artist(&t.artist);
        // Each part of the points with its reason, for "Why this song?".
        let mut why: Vec<(&'static str, i32)> = Vec::new();
        let mut add = |reason: &'static str, p: i32| {
            if p != 0 {
                why.push((reason, p));
            }
            p
        };
        let mut points = add("YouTube's radio for this song", base) + fit + add("Your points for this song and artist", notes.bias.get(&artist).copied().unwrap_or(0) + notes.liking(&t, &artist, lately.now));
        if !artist.is_empty() && artist == seed_artist {
            points += add("Same artist as the song playing", 35);
        } else if heard.contains(&artist) {
            points += add("An artist heard this session", 10);
        }
        // Heard together with the seed's artist in earlier sessions.
        points += add("Often heard with this artist", notes.together(&seed_artist, &artist).min(6) as i32 * 2);
        // Skipped right after the seed's artist before: they don't go one after the other.
        points += add("Skipped after this artist before", -(notes.apart(&seed_artist, &artist).min(3) as i32) * 8);
        // Familiar or new (the setting).
        points += add("Familiar or new (your setting)", discovery_points(level, notes.tracks.contains_key(&t.video_id), notes.track_points(&t.video_id, lately.now)));
        points += add("An artist you like", liked_artist_points(liked_artists.get(&artist).copied().unwrap_or(0)));
        let s = script(&t);
        if s == seed_script {
            points += add("Same language as the song playing", 12);
        } else if s != Script::Other && seed_script != Script::Other {
            points -= 25;
        }
        match lately.played_ago(&t.video_id) {
            Some(ago) if ago < 12 * HOUR => points -= 50,
            Some(ago) if ago < 3 * DAY => points -= 30,
            _ => {}
        }
        if is_liked {
            points -= 4;
        }
        // A close feel to the playing song (a calm one after a calm one), when both are known.
        let feel = crate::feel::get(&t.video_id);
        if let (Some(a), Some(b)) = (seed_feel.as_ref(), feel.as_ref()) {
            points += add("Feels like the song playing", crate::feel::closeness(a, b));
        }
        // A song never heard: a chance drawn from how its artist's songs have done (Thompson
        // sampling), so new songs get tried, the promising more often, an unknown artist now and
        // then, a disliked one rarely.
        // (Not the playing song's own artist: those keep their place at the front.)
        if artist != seed_artist && !notes.tracks.contains_key(&t.video_id) {
            let (good, all) = crate::outcomes::artist_record(&artist);
            let draw = crate::outcomes::beta_draw(1 + good, 1 + all.saturating_sub(good), || rng.below(1_000_000) as f32 / 1_000_000.0);
            points += add("New to you, worth a try", ((draw - 0.5) * 16.0) as i32);
        }
        // This session's mood: artists and energies skipped lately are kept off for now.
        points += crate::outcomes::session_penalty(&artist, feel.map(|f| f.energy));
        // The artists heard more on this kind of day (the weekend or the others), and at this time of day.
        points += add("You play this artist more on this kind of day", crate::outcomes::day_boost(&artist));
        points += add("You play this artist more at this time of day", crate::outcomes::hour_boost(&artist));
        // How well this source's songs have done for this listener (learned: 0.6 to 1.5).
        let w = crate::outcomes::source_weight(if is_liked { crate::outcomes::LIKED } else { crate::outcomes::RADIO });
        points += add(if is_liked { "Your liked songs work well in Up next" } else { "The radio's picks work well for you" }, ((w - 1.0) * 20.0) as i32);
        // The learned ranker's say (-10 to 10), once it beat today's scoring on this listener's ends.
        let prior = notes.tracks.get(&t.video_id);
        let known = crate::outcomes::Features {
            song_points: notes.track_points(&t.video_id, lately.now),
            artist_points: notes.artist_points(&artist),
            plays: prior.map_or(0, |s| s.plays),
            hours_since: prior.map_or(-1.0, |s| lately.now.saturating_sub(s.last) as f32 / 3600.0),
        };
        points += add("Learned from what you finish and skip", crate::ranker::points(&known, w));
        points += rng.below(7);
        keep_why(&t.video_id, why, true);
        cands.push(Scored { t, points, artist, liked: is_liked });
    }
    let liked_ids: HashSet<String> = cands.iter().filter(|c| c.liked).map(|c| c.t.video_id.clone()).collect();
    let out = order(cands, usize::MAX, 3, None);
    crate::outcomes::suggested(out.iter().filter(|t| !liked_ids.contains(&t.video_id)).map(|t| t.video_id.as_str()), crate::outcomes::RADIO);
    crate::outcomes::suggested(out.iter().filter(|t| liked_ids.contains(&t.video_id)).map(|t| t.video_id.as_str()), crate::outcomes::LIKED);
    out
}

/// The reasons behind the latest Up next picks, by song (see [`why`]).
static WHY: std::sync::Mutex<std::collections::BTreeMap<String, Vec<(&'static str, i32)>>> = std::sync::Mutex::new(std::collections::BTreeMap::new());

fn keep_why(id: &str, mut reasons: Vec<(&'static str, i32)>, replace: bool) {
    let Ok(mut m) = WHY.lock() else { return };
    // About 100 Up next lists (50 songs each, a few reasons a song: well under 1 MB); at 500 the
    // songs still waiting lost their reasons after some 10 refills.
    if m.len() > 5000 {
        m.clear();
    }
    if !replace && m.contains_key(id) {
        return;
    }
    reasons.sort_by_key(|(_, p)| -p);
    m.insert(id.to_string(), reasons);
}

/// "Why this song?": the biggest reasons (in English, for `i18n::tr`) RaM points put a song in
/// Up next, at most 3; empty when it didn't pick it (you or YouTube did).
pub fn why(id: &str) -> Vec<&'static str> {
    WHY.lock().ok().and_then(|m| m.get(id).map(|r| r.iter().filter(|(_, p)| *p >= 3).take(3).map(|(w, _)| *w).collect())).unwrap_or_default()
}

/// "Why this song?" as one line in the app's language: the reasons, then the song's tags.
pub fn why_text(t: &Track) -> String {
    use crate::i18n::tr;
    let why: Vec<&str> = why(&t.video_id).into_iter().map(tr).collect();
    let mut text = if why.is_empty() { tr("Not picked by RaM points: you or YouTube chose it").to_string() } else { why.join(" · ") };
    let tags: Vec<&str> = tags(t).into_iter().map(tr).collect();
    if !tags.is_empty() {
        text = format!("{text} ({})", tags.join(", "));
    }
    text
}

/// A song's tags (in English, for `i18n::tr`): its language from the title's writing, its mood
/// from its measured feel, and the time of day you play its artist most, each when known.
pub fn tags(t: &Track) -> Vec<&'static str> {
    let mut out = Vec::new();
    match script(t) {
        Script::Arabic => out.push("Arabic"),
        Script::Japanese => out.push("Japanese"),
        Script::Korean => out.push("Korean"),
        Script::Chinese => out.push("Chinese"),
        Script::Cyrillic => out.push("Russian"),
        Script::Latin | Script::Other => {}
    }
    if let Some(f) = crate::feel::get(&t.video_id) {
        if f.energy < 0.35 {
            out.push("Calm");
        } else if f.energy > 0.65 {
            out.push("Upbeat");
        }
        if f.bpm >= 125.0 {
            out.push("Fast");
        }
    }
    if let Some(p) = crate::outcomes::best_part(&first_artist(&t.artist)) {
        out.push(crate::outcomes::PARTS[p]);
    }
    out
}

/// A song that may go on the home page: the points its source gives, the kind of the radio it
/// came in (`None`: not from a radio), and whether it's a liked one.
pub struct Candidate {
    pub track: Track,
    pub base: i32,
    pub radio_kind: Option<Kind>,
    pub liked: bool,
}

impl Candidate {
    /// The songs of a seed's radio, YouTube's first ones worth the most (`bonus` on top).
    pub fn from_radio(radio: &[Track], kind: Kind, bonus: i32) -> Vec<Candidate> {
        let len = radio.len().max(1) as i32;
        radio.iter().enumerate().map(|(i, t)| Candidate { track: t.clone(), base: bonus + 20 - 20 * i as i32 / len, radio_kind: Some(kind), liked: false }).collect()
    }
}

/// The kinds the home page shows, from how much each was heard lately (`(kind, weight)`): the
/// main one, and a second one when it's at least a quarter. Songs when nothing was heard.
pub fn page_kinds(heard: &[(Kind, f32)]) -> Vec<Kind> {
    page_kinds_with(heard, [1.0; 5])
}

/// [`page_kinds`] with each kind's weight multiplied by `context` (see [`context_weights`]).
pub fn page_kinds_with(heard: &[(Kind, f32)], context: [f32; 5]) -> Vec<Kind> {
    let mut sum = [0f32; 5];
    for (k, w) in heard {
        sum[*k as usize] += w * context[*k as usize];
    }
    let total: f32 = sum.iter().sum();
    if total <= 0.0 {
        return vec![Kind::Songs];
    }
    let mut kinds: Vec<usize> = (0..5).filter(|i| sum[*i] > 0.0).collect();
    kinds.sort_by(|a, b| sum[*b].total_cmp(&sum[*a]));
    kinds.into_iter().enumerate().filter(|(place, i)| *place == 0 || (*place == 1 && sum[*i] >= total * 0.25)).map(|(_, i)| Kind::ALL[i]).collect()
}

/// What the home page knows of each song: the songs the user knows (liked or played), the
/// artists they play most, and when and how often a song was shown on it.
pub struct Feed<'a> {
    pub known: &'a HashSet<String>,
    pub top_artists: &'a HashSet<String>,
    pub shown: &'a dyn Fn(&str) -> Option<(u32, u64)>,
    pub lately: &'a Lately,
}

/// `n` songs of one `kind` for the home page, by points: new songs first, nothing played or
/// shown lately (shown in the last day: only if nothing else is left), at most three by one
/// artist, a liked song after five others at most; nothing in `skip`.
pub fn for_you(notes: &Notes, cands: &[Candidate], kind: Kind, n: usize, skip: &HashSet<String>, feed: &Feed, random: u64) -> Vec<Track> {
    let mut rng = Rng(random | 1);
    let mut ids: HashSet<String> = HashSet::new();
    let mut keys: HashSet<String> = HashSet::new();
    let mut scored = Vec::new();
    for c in cands {
        let t = &c.track;
        if t.link.is_some() || t.video_id.is_empty() || skip.contains(&t.video_id) || notes.hidden.contains(&t.video_id) {
            continue;
        }
        let k = notes.kind_of(t).or(c.radio_kind).unwrap_or(Kind::Songs);
        if k != kind || !ids.insert(t.video_id.clone()) || !keys.insert(same_song_key(t)) {
            continue;
        }
        let artist = first_artist(&t.artist);
        let mut why: Vec<(&'static str, i32)> = Vec::new();
        let mut add = |reason: &'static str, p: i32| {
            if p != 0 {
                why.push((reason, p));
            }
            p
        };
        let source = match (c.liked, c.radio_kind) {
            (true, _) => "One of your liked songs",
            (_, Some(_)) => "From the radio of a song you play",
            _ => "On YouTube Music's home page for you",
        };
        let mut points = add(source, c.base) + add("Your points for this song and artist", notes.bias.get(&artist).copied().unwrap_or(0) + notes.liking(t, &artist, feed.lately.now));
        if !feed.known.contains(&t.video_id) {
            points += add("New to you, worth a try", 18);
        }
        match feed.lately.played_ago(&t.video_id) {
            Some(ago) if ago < 3 * DAY => points -= 40,
            Some(ago) if ago < 14 * DAY => points -= 10,
            _ => {}
        }
        if let Some((times, last)) = (feed.shown)(&t.video_id) {
            let ago = feed.lately.now.saturating_sub(last);
            points -= if ago < DAY {
                60
            } else if ago < 3 * DAY {
                25
            } else {
                0
            };
            if times >= 3 {
                points -= 10;
            }
        }
        if feed.top_artists.contains(&artist) {
            points += add("One of the artists you play most", 6);
        }
        points += rng.below(9);
        // Up next's reasons win: a song waiting there keeps why it's there.
        keep_why(&t.video_id, why, false);
        scored.push(Scored { t: t.clone(), points, artist, liked: c.liked });
    }
    order(scored, n, 5, Some(3))
}

#[cfg(test)]
mod keep_kinds_tests {
    use super::*;

    fn t(id: &str, title: &str, artist: &str, shelf: &str) -> Track {
        Track { video_id: id.into(), title: title.into(), artist: artist.into(), album: shelf.into(), duration: String::new(), thumb: None, album_id: None, artist_id: None, link: None }
    }

    #[test]
    fn the_ais_kind_counts_after_the_users_and_the_words() {
        let mut notes = Notes::default();
        let reciter = t("r", "سلام عليك", "Unknown reciter", "");
        assert_eq!(notes.kind_of(&reciter), None);
        notes.ai.insert(first_artist("Unknown reciter"), Kind::Husseini);
        assert_eq!(notes.kind_of(&reciter), Some(Kind::Husseini));
        // The song's own words win over the AI, and the user's word over both.
        notes.ai.insert(first_artist("TV Girl"), Kind::Talk);
        assert_eq!(notes.kind_of(&t("s", "لطمية", "TV Girl", "")), Some(Kind::Husseini));
        notes.fixed.insert(first_artist("Unknown reciter"), Kind::Songs);
        assert_eq!(notes.kind_of(&reciter), Some(Kind::Songs));
    }

    #[test]
    fn a_husseini_shelf_goes_whole_for_songs() {
        let notes = Notes::default();
        let items = vec![
            t("a", "لطمية يا حسين", "باسم الكربلائي", "Mixed for you"),
            t("b", "نعي", "رادود", "Mixed for you"),
            // Nothing tells about this one, but its shelf is Husseini.
            t("c", "سلام عليك", "Unknown reciter", "Mixed for you"),
            t("d", "Blue Hair", "TV Girl", "Quick picks"),
            t("e", "بشرة خير", "حسين الجسمي", "Quick picks"),
        ];
        let kept: Vec<String> = keep_kinds(&notes, items.clone(), &[Kind::Songs], true).into_iter().map(|t| t.video_id).collect();
        assert_eq!(kept, ["d", "e"]);
        let kept: Vec<String> = keep_kinds(&notes, items, &[Kind::Husseini], true).into_iter().map(|t| t.video_id).collect();
        assert_eq!(kept, ["a", "b", "c"]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(id: &str, title: &str, artist: &str) -> Track {
        Track {
            video_id: id.into(),
            title: title.into(),
            artist: artist.into(),
            album: String::new(),
            duration: String::new(),
            thumb: None,
            album_id: None,
            artist_id: None,
            link: None,
        }
    }

    fn quiet() -> Lately {
        Lately { played_at: HashMap::new(), now: 100 * DAY }
    }

    #[test]
    fn words_tell_the_kind() {
        assert_eq!(word_kind(&t("a", "لطمية يا حسين", "باسم الكربلائي")), Some(Kind::Husseini));
        assert_eq!(word_kind(&t("a", "قصيدة جديدة | محرم ١٤٤٧", "مسلم الوائلي")), Some(Kind::Husseini));
        assert_eq!(word_kind(&t("a", "وين", "الرادود علي")), Some(Kind::Husseini));
        assert_eq!(word_kind(&t("a", "سورة الكهف", "مشاري العفاسي")), Some(Kind::Quran));
        assert_eq!(word_kind(&t("a", "Ya Hussain (Latmiya)", "Ali")), Some(Kind::Husseini));
        assert_eq!(word_kind(&t("a", "سورة البقرة", "الشيخ عبد الباسط")), Some(Kind::Quran));
        assert_eq!(word_kind(&t("a", "الحلقة الاولى", "الشيخ احمد")), Some(Kind::Quran), "the sheikh alone leans to Quran");
        assert_eq!(word_kind(&t("a", "محاضرة عن الصبر", "الشيخ احمد")), Some(Kind::Talk), "a stronger word wins over the sheikh");
        assert_eq!(word_kind(&t("a", "Episode 12", "My Podcast")), Some(Kind::Talk));
        // Written with the Persian yeh or keheh, still a latmiya.
        assert_eq!(word_kind(&t("a", "لطمیة", "x")), Some(Kind::Husseini));
        assert_eq!(word_kind(&t("a", "کربلاء", "x")), Some(Kind::Husseini));
        // A singer named Hussein, a child (الطفل), a love song: songs.
        assert_eq!(word_kind(&t("a", "بشرة خير", "حسين الجسمي")), None);
        assert_eq!(word_kind(&t("a", "الطفل", "Someone")), None);
        assert_eq!(word_kind(&t("a", "The Less I Know The Better", "Tame Impala")), None);
        assert_eq!(script(&t("a", "夜に駆ける", "YOASOBI")), Script::Japanese);
        assert_eq!(script(&t("a", "بشرة خير", "حسين الجسمي")), Script::Arabic);
    }

    #[test]
    fn a_husseini_song_brings_only_husseini() {
        let mut notes = Notes::default();
        let seed = t("s", "لطمية يا حسين", "باسم الكربلائي");
        let radio = vec![
            t("a", "نعي الزهراء", "مسلم الوائلي"),
            t("pop", "بشرة خير", "حسين الجسمي"),
            t("b", "ونين", "باسم الكربلائي"),
            t("en", "Blinding Lights", "The Weeknd"),
            t("c", "قصيدة محرم", "محمد الحلفي"),
        ];
        // The pop singer is known from songs' radios.
        for _ in 0..3 {
            notes.learn(Kind::Songs, &t("x", "x", "حسين الجسمي"), &[]);
        }
        let liked = vec![t("l1", "Song", "باسم الكربلائي"), t("l2", "عزاء", "باسم الكربلائي")];
        let out = rank_up_next(&mut notes, radio, &seed, &liked, &HashSet::new(), &HashSet::new(), &quiet(), 7);
        let ids: Vec<&str> = out.iter().map(|t| t.video_id.as_str()).collect();
        assert!(!ids.contains(&"pop") && !ids.contains(&"en"), "{ids:?}");
        // The same artist first; one liked song by the radood joins after three others (the one
        // with no telling words fits because the artist is now known as Husseini).
        assert_eq!(ids[0], "b", "{ids:?}");
        assert!(ids.contains(&"a") && ids.contains(&"c"), "{ids:?}");
        assert_eq!(ids.iter().filter(|i| i.starts_with('l')).count(), 1, "{ids:?}");
        // What it learned: the radood is Husseini.
        assert_eq!(notes.artist_kind("باسم الكربلائي"), Some(Kind::Husseini));
    }

    #[test]
    fn a_song_brings_only_songs_same_artist_up_and_no_repeats() {
        let mut notes = Notes::default();
        let seed = t("s", "Let It Happen", "Tame Impala");
        let radio = vec![
            t("a", "Alpha", "Other"),
            t("lat", "لطمية يا حسين", "باسم الكربلائي"),
            t("b", "Borderline", "Tame Impala"),
            t("b2", "Borderline (Official Video)", "Tame Impala"),
            t("c", "Gamma", "Someone"),
            t("d", "Feels Like We Only Go Backwards", "Tame Impala"),
            t("p", "Played", "X"),
        ];
        let skip: HashSet<String> = ["p".to_string()].into();
        let out = rank_up_next(&mut notes, radio, &seed, &[], &skip, &HashSet::new(), &quiet(), 7);
        let ids: Vec<&str> = out.iter().map(|t| t.video_id.as_str()).collect();
        assert!(!ids.contains(&"lat") && !ids.contains(&"p") && !ids.contains(&"b2"), "{ids:?}");
        // Same artist first, never twice in a row while others are left.
        assert_eq!(ids[0], "b", "{ids:?}");
        assert_ne!(ids[1], "d", "{ids:?}");
        assert_eq!(ids.len(), 4);
    }

    #[test]
    fn why_names_the_biggest_reasons() {
        let mut notes = Notes::default();
        let seed = t("why-seed", "Seed", "Z");
        let radio = vec![t("why-same", "Same", "Z"), t("why-other", "Other", "Q")];
        rank_up_next(&mut notes, radio, &seed, &[], &HashSet::new(), &HashSet::new(), &quiet(), 7);
        let why = why("why-same");
        assert_eq!(why.first(), Some(&"Same artist as the song playing"), "{why:?}");
        assert!(why.len() <= 3);
        assert!(super::why("never-suggested").is_empty());
    }

    #[test]
    fn recommend_more_and_dont_recommend() {
        let mut notes = Notes::default();
        notes.bias.insert("b".into(), 50);
        notes.hidden.insert("gone".into());
        let seed = t("s", "Seed", "Z");
        let radio = vec![t("a", "A", "A"), t("gone", "Gone", "C"), t("bb", "B", "B")];
        let out = rank_up_next(&mut notes, radio, &seed, &[], &HashSet::new(), &HashSet::new(), &quiet(), 7);
        let ids: Vec<&str> = out.iter().map(|t| t.video_id.as_str()).collect();
        assert_eq!(ids, ["bb", "a"]);
    }

    #[test]
    fn song_points_go_to_the_artist_and_bring_their_new_songs_up() {
        let mut notes = Notes::default();
        let fav = t("f1", "Old favorite", "Fav");
        for _ in 0..5 {
            notes.played(&fav, false, 0);
            notes.left(&fav, 200.0, 210.0);
        }
        // 5 × (10 + 6) = 80 points to the song, 30% of them to its artist.
        assert_eq!(notes.tracks["f1"].points, 80.0);
        assert!((notes.artist_points("fav") - 24.0).abs() < 0.01);
        let seed = t("s", "Seed", "Z");
        let radio = vec![t("a", "A", "Other"), t("f2", "Not heard yet", "Fav")];
        let mut lately = quiet();
        lately.now = 10 * DAY;
        let out = rank_up_next(&mut notes, radio, &seed, &[], &HashSet::new(), &HashSet::new(), &lately, 7);
        assert_eq!(out[0].video_id, "f2");
    }

    #[test]
    fn a_song_just_played_cools_down_and_points_fade_by_day() {
        let mut notes = Notes::default();
        let song = t("x", "X", "A");
        notes.played(&song, false, 1000);
        assert!((notes.track_points("x", 1000 + HOUR) - 3.5).abs() < 0.01);
        assert!((notes.track_points("x", 1000 + DAY) - 9.5).abs() < 0.01);
        assert!((notes.track_points("x", 1000 + 10 * DAY) - 10.0 * 0.95f32.powi(10)).abs() < 0.01);
    }

    #[test]
    fn a_quick_skip_takes_points_and_a_pick_by_hand_clears_them() {
        let mut notes = Notes::default();
        let song = t("x", "X", "A");
        notes.played(&song, false, 0);
        notes.left(&song, 5.0, 200.0);
        notes.left(&song, 5.0, 200.0);
        assert_eq!(notes.tracks["x"].points, -20.0);
        notes.played(&song, false, 10);
        assert_eq!(notes.tracks["x"].points, -10.0);
        notes.played(&song, true, 20);
        assert_eq!(notes.tracks["x"].points, 10.0);
        assert!((notes.artist_points("a") - 3.0).abs() < 0.01);
    }

    #[test]
    fn resets_wipe_everything_or_only_the_minus_points() {
        let mut notes = Notes::default();
        let good = t("g", "G", "Good");
        let bad = t("b", "B", "Bad");
        notes.played(&good, false, 0);
        notes.left(&bad, 1.0, 100.0);
        notes.bias.insert("bad".into(), -20);
        notes.bias.insert("good".into(), 25);
        assert_eq!(notes.summary().top_artists, ["Good"]);
        notes.reset_negative();
        assert!(notes.tracks.contains_key("g") && !notes.tracks.contains_key("b"));
        assert_eq!(notes.artist_points("bad"), 0.0);
        assert_eq!(notes.bias.get("bad"), None);
        assert_eq!(notes.bias["good"], 25);
        notes.reset_all();
        assert_eq!(notes.summary().tracked, 0);
        assert!(notes.bias.is_empty() && notes.affinity.is_empty());
    }

    #[test]
    fn resets_come_on_the_picked_day_or_every_week_only_when_asked() {
        let day = 24 * 60 * 60;
        // No date, weekly off: never by itself.
        assert_eq!(reset_due("", false, 0, 365 * day, "2027-01-01"), None);
        // The picked day: not before, on it and after.
        assert_eq!(reset_due("2026-12-31", false, 0, 0, "2026-12-30"), None);
        assert_eq!(reset_due("2026-12-31", false, 0, 0, "2026-12-31"), Some(Due::Date));
        assert_eq!(reset_due("2026-12-31", false, 0, 0, "2027-01-02"), Some(Due::Date));
        // Weekly: seven days after the last reset.
        assert_eq!(reset_due("", true, 10 * day, 16 * day, "2027-01-01"), None);
        assert_eq!(reset_due("", true, 10 * day, 17 * day, "2027-01-01"), Some(Due::Week));
        // Dates as written in the settings.
        assert_eq!(reset_date(" 2026-12-31 ").as_deref(), Some("2026-12-31"));
        assert_eq!(reset_date("2026-2-3").as_deref(), Some("2026-02-03"));
        assert_eq!(reset_date("2026-02-30"), None);
        assert_eq!(reset_date("tomorrow"), None);
    }

    #[test]
    fn songs_played_lately_go_down() {
        let mut notes = Notes::default();
        let seed = t("s", "Seed", "Band");
        let radio = vec![t("old", "Old", "A"), t("new", "New", "B")];
        let mut lately = quiet();
        lately.played_at.insert("old".into(), lately.now - HOUR);
        let out = rank_up_next(&mut notes, radio, &seed, &[], &HashSet::new(), &HashSet::new(), &lately, 7);
        assert_eq!(out[0].video_id, "new");
    }

    #[test]
    fn for_you_keeps_one_kind_new_songs_first_and_rests_shown_ones() {
        let notes = Notes::default();
        let husseini = vec![t("h1", "لطمية", "رادود"), t("h2", "نعي", "رادود2")];
        let songs: Vec<Track> = (0..8).map(|i| t(&format!("s{i}"), &format!("Song {i}"), &format!("Artist {i}"))).collect();
        let mut cands = Candidate::from_radio(&songs, Kind::Songs, 10);
        cands.extend(Candidate::from_radio(&husseini, Kind::Husseini, 10));
        let known: HashSet<String> = ["s0".to_string()].into();
        let lately = quiet();
        let now = lately.now;
        let shown = move |id: &str| (id == "s1").then_some((1u32, now - HOUR));
        let feed = Feed { known: &known, top_artists: &HashSet::new(), shown: &shown, lately: &lately };
        let got = for_you(&notes, &cands, Kind::Songs, 8, &HashSet::new(), &feed, 3);
        let ids: Vec<&str> = got.iter().map(|t| t.video_id.as_str()).collect();
        assert!(ids.iter().all(|id| id.starts_with('s')), "{ids:?}");
        // Shown an hour ago: last; known: after the new ones.
        assert_eq!(*ids.last().unwrap(), "s1", "{ids:?}");
        assert!(ids.iter().position(|i| *i == "s0").unwrap() >= 2, "{ids:?}");
        let h = for_you(&notes, &cands, Kind::Husseini, 8, &HashSet::new(), &feed, 3);
        assert_eq!(h.len(), 2);
    }

    /// Live: Up next for a latmiya and for a song, with what RaM points makes of each
    /// (`cargo test --lib live_up_next_kinds -- --ignored --nocapture`).
    #[tokio::test]
    #[ignore]
    async fn live_up_next_kinds() {
        let api = crate::api::Api::guest().await.unwrap();
        for query in ["لطمية باسم الكربلائي", "Tame Impala Let It Happen"] {
            let seed = api.clone().search(query.into()).await.unwrap().into_iter().next().unwrap();
            let radio = crate::radio::with_artist(api.clone(), seed.clone()).await.unwrap();
            let mut notes = Notes::load();
            let kind = notes.seed_kind(&seed, &radio);
            let out = rank_up_next(&mut notes, radio.clone(), &seed, &[], &HashSet::new(), &HashSet::new(), &Lately::load(), 7);
            println!("== {} - {} -> {kind:?}: radio {}, up next {}", seed.title, seed.artist, radio.len(), out.len());
            for t in out.iter().take(12) {
                println!("   {:?} | {} - {}", notes.kind_of(t), t.title, t.artist);
            }
            let left: Vec<String> = radio.iter().filter(|r| !out.iter().any(|o| o.video_id == r.video_id)).map(|t| format!("{} - {}", t.title, t.artist)).collect();
            println!("   left out: {left:?}");
        }
    }

    #[test]
    fn page_kinds_follow_what_was_heard() {
        assert_eq!(page_kinds(&[]), vec![Kind::Songs]);
        assert_eq!(page_kinds(&[(Kind::Husseini, 2.0), (Kind::Songs, 0.3)]), vec![Kind::Husseini]);
        assert_eq!(page_kinds(&[(Kind::Husseini, 2.0), (Kind::Songs, 1.0)]), vec![Kind::Husseini, Kind::Songs]);
    }

    #[test]
    fn liked_songs_come_now_and_then_at_most_three_per_artist() {
        let mk = |id: &str, a: &str, liked: bool, points: i32| Scored { t: t(id, id, a), points, artist: a.into(), liked };
        let cands = vec![mk("l1", "x", true, 100), mk("l2", "y", true, 99), mk("a", "a", false, 10), mk("b", "b", false, 9), mk("c", "c", false, 8), mk("d", "d", false, 7)];
        let ids: Vec<String> = order(cands, 10, 3, None).into_iter().map(|t| t.video_id).collect();
        assert_eq!(ids, ["a", "b", "c", "l1", "d"]);
        let same: Vec<Scored> = (0..6).map(|i| mk(&format!("s{i}"), "one", false, 10)).collect();
        assert_eq!(order(same, 10, 3, Some(3)).len(), 3);
    }

    #[test]
    fn artist_keys_merge_without_losing_points() {
        use crate::radio::normalize_artist_key as key;
        assert_eq!(key("Adele"), "adele");
        assert_eq!(key("AdeleVEVO"), "adele");
        assert_eq!(key("Adele - Topic"), "adele");
        assert_eq!(key("  Tame   Impala Official "), "tame impala");
        assert_eq!(key("VEVO"), "vevo", "a name that is only the ending stays");
        assert_eq!(crate::radio::first_artist("Bruno Mars, Lady Gaga"), "bruno mars");
        let mut notes = Notes::default();
        notes.affinity.insert("adelevevo".into(), 4.0);
        notes.affinity.insert("adele".into(), 2.0);
        notes.bias.insert("adele - topic".into(), 3);
        notes.artists.insert("adelevevo".into(), [1, 0, 0, 0, 0]);
        notes.artists.insert("adele".into(), [2, 0, 0, 0, 1]);
        notes.rekey();
        assert_eq!(notes.affinity.get("adele"), Some(&6.0));
        assert_eq!(notes.affinity.len(), 1);
        assert_eq!(notes.bias.get("adele"), Some(&3));
        assert_eq!(notes.artists.get("adele"), Some(&[3, 0, 0, 0, 1]));
    }


    #[test]
    fn points_follow_how_much_was_heard() {
        use super::heard_points as p;
        assert_eq!(p(10.0, 240.0), super::SKIP, "a skip in the first seconds");
        assert!(p(36.0, 240.0) < 0.0 && p(36.0, 240.0) > super::EARLY, "left at 15%: a little minus");
        assert!((p(72.0, 240.0) - 0.0).abs() < 1e-4, "left at 30%: nothing");
        assert!((p(132.0, 240.0) - 3.0).abs() < 1e-3, "left at 55%: halfway to finishing");
        assert_eq!(p(200.0, 240.0), super::FINISH, "80% and more: finished");
        assert_eq!(p(240.0, 240.0), super::FINISH);
        assert_eq!(p(45.0, 0.0), 0.0, "length unknown, past the skip: nothing");
        // More heard is never worth less.
        let mut last = f32::MIN;
        for s in (30..=240).step_by(5) {
            let now = p(s as f32, 240.0);
            assert!(now >= last, "at {s} s");
            last = now;
        }
    }


    #[test]
    fn love_replays_fading_and_fatigue() {
        let t = |id: &str| Track { video_id: id.into(), title: id.into(), artist: "Singer".into(), album: String::new(), duration: String::new(), thumb: None, album_id: None, artist_id: None, link: None };
        let day = 24 * 60 * 60;
        let mut n = super::Notes::default();
        // A replay by hand within 15 minutes is worth more than the first play.
        n.played(&t("a"), true, 1_000_000);
        let first = n.tracks["a"].points;
        n.played(&t("a"), true, 1_000_000 + 600);
        assert!(n.tracks["a"].points - first > super::PLAY, "the replay gave extra");
        // Loving a song (downloaded) adds points.
        let before = n.tracks["a"].points;
        n.love(&t("a"), super::Love::Download);
        assert!(n.tracks["a"].points > before);
        // Minus points fade faster than plus points.
        let mut m = super::Notes::default();
        m.give(&t("up"), 20.0);
        m.give(&t("down"), -20.0);
        m.tracks.get_mut("up").unwrap().last = 0;
        m.tracks.get_mut("down").unwrap().last = 0;
        let (up, down) = (m.track_points("up", 10 * day), m.track_points("down", 10 * day));
        assert!(down.abs() < up, "after 10 days: {down} vs {up}");
        // Five plays this week: it ranks lower until the week is over.
        let mut f = super::Notes::default();
        for k in 0..5 {
            f.played(&t("b"), false, 2_000_000 + k * day / 2);
        }
        let tired = f.track_points("b", 2_000_000 + 3 * day);
        f.tracks.get_mut("b").unwrap().plays = 1;
        let fresh = f.track_points("b", 2_000_000 + 3 * day);
        assert!(tired < fresh, "{tired} vs {fresh}");
    }


    #[test]
    fn hijri_months_and_their_weights() {
        // 2026-06-16 is 1 Muharram 1448; 2027-02-08 is in Ramadan 1448; 2026-11-13 in Jumada al-Akhirah.
        assert_eq!(super::hijri_month(1_781_568_000 + 86_400), 1);
        assert_eq!(super::hijri_month(1_802_390_400), 9);
        assert_eq!(super::hijri_month(1_794_528_000), 6);
        let n = Notes::default();
        let muharram = super::context_weights(&n, 1_781_568_000 + 86_400, 12);
        assert!(muharram[Kind::Husseini as usize] > 1.0 && muharram[Kind::Songs as usize] == 1.0);
        // Husseini and songs heard alike: in Muharram Husseini comes first.
        let heard = [(Kind::Songs, 1.0), (Kind::Husseini, 0.9)];
        assert_eq!(super::page_kinds(&heard)[0], Kind::Songs);
        assert_eq!(super::page_kinds_with(&heard, muharram)[0], Kind::Husseini);
    }


    #[test]
    fn artists_heard_together() {
        let t = |id: &str, a: &str| Track { video_id: id.into(), title: id.into(), artist: a.into(), album: String::new(), duration: String::new(), thumb: None, album_id: None, artist_id: None, link: None };
        let mut n = Notes::default();
        let now = crate::updates::now();
        n.played(&t("a", "Fairuz"), true, now);
        n.left(&t("a", "Fairuz"), 200.0, 210.0);
        n.played(&t("b", "Ziad Rahbani"), false, now + 10);
        assert_eq!(n.together("fairuz", "ziad rahbani"), 1);
        assert_eq!(n.together("ziad rahbani", "fairuz"), 1, "either order");
        // A skip doesn't count as heard.
        n.left(&t("b", "Ziad Rahbani"), 5.0, 200.0);
        n.played(&t("c", "Other"), false, now + 20);
        assert_eq!(n.together("ziad rahbani", "other"), 0);
    }


    #[test]
    fn familiar_or_new() {
        assert!(super::discovery_points(4, false, 0.0) > 0, "new songs gain toward new");
        assert!(super::discovery_points(4, true, 20.0) < 0);
        assert!(super::discovery_points(0, false, 0.0) < 0);
        assert!(super::discovery_points(0, true, 20.0) > 0, "liked songs gain toward familiar");
        assert_eq!(super::discovery_points(2, false, 0.0), 0);
    }

    #[test]
    fn automatic_follows_how_new_songs_end() {
        let auto = super::auto_discovery;
        assert_eq!(auto([1.0, 3.0, 9.0, 10.0]), 2, "too few ends: balanced");
        assert_eq!(auto([7.0, 10.0, 8.5, 10.0]), 2, "new heard a little less than known: balanced");
        assert!(auto([9.0, 10.0, 8.0, 10.0]) >= 3, "new heard more: more new");
        assert!(auto([2.0, 10.0, 9.0, 10.0]) <= 1, "new skipped: more familiar");
        // Ends of suggested songs fill it; picked by hand ones don't.
        let t = |id: &str| Track { video_id: id.into(), title: id.into(), artist: "A".into(), album: String::new(), duration: String::new(), thumb: None, album_id: None, artist_id: None, link: None };
        let mut n = Notes::default();
        n.played(&t("new"), false, 1);
        n.left(&t("new"), 200.0, 200.0);
        n.played(&t("new"), false, 2);
        n.left(&t("new"), 5.0, 200.0);
        n.played(&t("mine"), true, 3);
        n.left(&t("mine"), 200.0, 200.0);
        assert_eq!(n.tried.map(|x| x.round() as u32), [1, 1, 0, 1], "{:?}", n.tried);
    }

    #[test]
    fn an_artist_skipped_after_another_stops_following_it() {
        let t = |id: &str, a: &str| Track { video_id: id.into(), title: id.into(), artist: a.into(), album: String::new(), duration: String::new(), thumb: None, album_id: None, artist_id: None, link: None };
        let mut n = Notes::default();
        let now = crate::updates::now();
        n.played(&t("a", "Fairuz"), true, now);
        n.left(&t("a", "Fairuz"), 200.0, 210.0);
        n.played(&t("b", "Metallica"), false, now + 10);
        n.left(&t("b", "Metallica"), 5.0, 200.0);
        assert_eq!(n.apart("fairuz", "metallica"), 1);
        assert_eq!(n.apart("metallica", "fairuz"), 0, "one way only");
        let lately = Lately { played_at: HashMap::new(), now };
        rank_up_next(&mut n, vec![t("apart-m", "Metallica"), t("apart-z", "Ziad Rahbani")], &t("s", "Fairuz"), &[], &HashSet::new(), &HashSet::new(), &lately, 1);
        let why = super::WHY.lock().unwrap();
        assert!(why["apart-m"].contains(&("Skipped after this artist before", -8)), "{:?}", why["apart-m"]);
        assert!(!why["apart-z"].iter().any(|(w, _)| w.starts_with("Skipped")));
        drop(why);
        // Heard together later: the skip is taken back.
        n.played(&t("a", "Fairuz"), true, now + 20);
        n.left(&t("a", "Fairuz"), 200.0, 210.0);
        n.played(&t("c", "Metallica"), false, now + 30);
        assert_eq!(n.apart("fairuz", "metallica"), 0);
    }

    #[test]
    fn a_taste_fix_counts_each_known_artist_once() {
        let mut n = Notes::default();
        n.names.insert(first_artist("Metallica"), "Metallica".into());
        n.names.insert(first_artist("Kadim"), "Kadim".into());
        let (more, less) = n.fix_taste(&["Kadim".into(), "Metallica".into()], &["Metallica".into(), "metallica".into(), "Nobody".into()]);
        assert_eq!((more, less), (vec!["Kadim".to_string(), "Metallica".to_string()], vec![]));
        assert_eq!(n.bias[&first_artist("Metallica")], 25, "named in both: the first counts, once");
    }

    #[test]
    fn a_song_in_the_background_counts_less() {
        let t = Track { video_id: "q".into(), title: "q".into(), artist: "A".into(), album: String::new(), duration: String::new(), thumb: None, album_id: None, artist_id: None, link: None };
        let mut loud = Notes::default();
        loud.left(&t, 5.0, 200.0);
        let mut quiet = Notes { quiet: true, ..Notes::default() };
        quiet.left(&t, 5.0, 200.0);
        assert!(quiet.tracks["q"].points > loud.tracks["q"].points && quiet.tracks["q"].points < 0.0);
    }

    #[test]
    fn points_merge_by_the_newer_play() {
        let mut n = Notes::default();
        n.tracks.insert("songAAAAAAA".into(), super::Score { points: 10.0, last: 100, plays: 1, week: 0, buckets: [0; 4] });
        n.tracks.insert("songBBBBBBB".into(), super::Score { points: 10.0, last: 500, plays: 1, week: 0, buckets: [0; 4] });
        // a: theirs is newer (wins); b: mine is newer (stays); c: only theirs (comes); junk is skipped.
        let changed = n.merge_scores("songAAAAAAA\t-20\t200\t2\t0\nsongBBBBBBB\t50\t300\nsongCCCCCCC\t5\t50\nnot a line");
        assert_eq!(changed, 2);
        assert_eq!(n.tracks["songAAAAAAA"].points, -20.0);
        assert_eq!(n.tracks["songBBBBBBB"].points, 10.0);
        assert_eq!(n.tracks["songCCCCCCC"].last, 50);
    }

}

#[cfg(test)]
mod plays_whole_tests {
    use crate::api::Track;

    fn track(id: &str, title: &str, artist: &str) -> Track {
        Track { video_id: id.into(), title: title.into(), artist: artist.into(), album: String::new(), duration: String::new(), thumb: None, album_id: None, artist_id: None, link: None }
    }

    #[test]
    fn quran_and_talks_play_whole() {
        let quran = track("whole-test-q", "سورة الكهف كاملة", "قارئ");
        let song = track("whole-test-s", "Golden Hour", "Nora Vale");
        assert!(super::plays_whole(&quran));
        assert!(!super::plays_whole(&song));
        assert!(super::blends(Some(&song), Some(&song)));
        assert!(!super::blends(Some(&song), Some(&quran)), "no blend into the Quran");
        assert!(!super::blends(Some(&quran), Some(&song)), "nor out of it");
        assert!(super::blends(Some(&song), None));
    }
}

#[cfg(test)]
mod bucket_tests {
    use super::*;

    #[test]
    fn times_of_day_and_their_boost() {
        assert_eq!([bucket(5), bucket(6), bucket(11), bucket(12), bucket(17), bucket(18), bucket(23), bucket(0)], [3, 0, 0, 1, 1, 2, 2, 3]);
        assert_eq!(bucket_boost(&[2, 0, 0, 0], 0), 1.0, "under 3 plays: no boost");
        assert!((bucket_boost(&[4, 0, 0, 0], 0) - 1.3).abs() < 1e-6, "all in this time: +30%");
        assert!((bucket_boost(&[2, 0, 0, 2], 3) - 1.15).abs() < 1e-6);
        assert_eq!(bucket_boost(&[0, 5, 0, 0], 3), 1.0, "never at this time: no boost");
        // Old saves without buckets still load.
        let s: Score = serde_json::from_str(r#"{"points":3.0,"last":10}"#).unwrap();
        assert_eq!(s.buckets, [0; 4]);
    }

    #[test]
    fn rewind_picks_the_late_night_song_and_the_mood() {
        let now = 2_000_000_000;
        let mut notes = Notes::default();
        let t = |id: &str| Track { video_id: id.into(), title: id.into(), artist: "A".into(), album: String::new(), duration: String::new(), thumb: None, album_id: None, artist_id: None, link: None };
        notes.tracks.insert("late".into(), Score { points: 5.0, last: now, plays: 3, week: now, buckets: [0, 0, 1, 3] });
        notes.tracks.insert("day".into(), Score { points: 9.0, last: now, plays: 6, week: now, buckets: [6, 0, 0, 0] });
        notes.tracks.insert("old".into(), Score { points: 9.0, last: now - 90 * 86_400, plays: 9, week: 0, buckets: [0, 0, 0, 9] });
        notes.affinity.insert("adele".into(), 12.0);
        notes.affinity.insert("x".into(), 3.0);
        let r = notes.rewind(&[t("late"), t("day"), t("old")], now);
        assert_eq!(r.late_night.map(|t| t.video_id), Some("late".into()), "the old song is outside this month");
        assert_eq!(r.mood, Some(0), "morning: 6 plays against 3 late at night");
        assert_eq!(r.top_artist.as_deref(), Some("adele"));
    }
}

#[cfg(test)]
mod like_tests {
    use super::*;

    #[test]
    fn a_like_counts_and_an_unlike_takes_it_back() {
        assert_eq!(Love::Like.points(), 15.0);
        assert_eq!(Love::Unlike.points(), -15.0);
        assert!(Love::Like.points() > Love::Download.points());
        assert_eq!(liked_artist_points(0), 0);
        assert_eq!(liked_artist_points(1), 6);
        assert_eq!(liked_artist_points(3), 12);
        assert_eq!(liked_artist_points(9), 15);
    }
}

#[cfg(test)]
mod smart_tests {
    use super::*;

    #[test]
    fn smart_playlists() {
        let now = 100 * 24 * 60 * 60;
        let day = 24 * 60 * 60;
        let t = |id: &str| Track { video_id: id.into(), album_id: None, artist_id: None, title: id.into(), artist: String::new(), album: String::new(), duration: String::new(), link: None, thumb: None };
        let known = vec![t("old"), t("hot"), t("night"), t("meh")];
        let mut notes = Notes::default();
        notes.tracks.insert("old".into(), Score { points: 40.0, last: now - 45 * day, plays: 9, week: 0, buckets: [0; 4] });
        notes.tracks.insert("hot".into(), Score { points: 10.0, last: now - day, plays: 6, week: 0, buckets: [0, 6, 0, 0] });
        notes.tracks.insert("night".into(), Score { points: 3.0, last: now - 2 * day, plays: 3, week: 0, buckets: [0, 0, 0, 3] });
        notes.tracks.insert("meh".into(), Score { points: 1.0, last: now - 40 * day, plays: 1, week: 0, buckets: [1, 0, 0, 0] });
        let ids = |v: Vec<Track>| v.into_iter().map(|t| t.video_id).collect::<Vec<_>>();
        assert_eq!(ids(notes.smart(Smart::Forgotten, &known, now, 10)), ["old"]);
        assert_eq!(ids(notes.smart(Smart::OnRepeat, &known, now, 10)), ["hot", "night"]);
        assert_eq!(ids(notes.smart(Smart::LateNight, &known, now, 10)), ["night"]);
        assert_eq!(Smart::from_key("late"), Some(Smart::LateNight));
    }
}

#[cfg(test)]
mod reset_sync_tests {
    use super::*;

    fn score(points: f32, last: u64) -> Score {
        Score { points, last, plays: 1, week: 0, buckets: [0; 4] }
    }

    #[test]
    fn a_reset_reaches_the_other_device() {
        // The phone has old points; the PC was reset at 1000 and played "newNewNew01" since.
        let mut phone = Notes::default();
        phone.tracks.insert("oldOldOld01".into(), score(30.0, 500));
        phone.tracks.insert("laterLater1".into(), score(5.0, 1200));
        phone.affinity.insert("someone".into(), 9.0);
        let mut pc = Notes::default();
        pc.reset_at = 1000;
        pc.tracks.insert("newNewNew01".into(), score(4.0, 1100));
        // The phone's points reach the PC: nothing played before the reset comes back.
        assert!(pc.merge_scores(&phone.export()) >= 1);
        assert!(!pc.tracks.contains_key("oldOldOld01"));
        assert!(pc.tracks.contains_key("laterLater1") && pc.tracks.contains_key("newNewNew01"));
        // The PC's reach the phone: it resets too, keeping what it played since.
        phone.merge_scores(&pc.export());
        assert_eq!(phone.reset_at, 1000);
        assert!(!phone.tracks.contains_key("oldOldOld01"));
        assert!(phone.tracks.contains_key("laterLater1") && phone.tracks.contains_key("newNewNew01"));
        assert!(phone.affinity.is_empty());
    }

    #[test]
    fn a_file_brings_artists_too() {
        let mut a = Notes::default();
        a.affinity.insert("adele".into(), 12.0);
        a.names.insert("adele".into(), "Adele".into());
        a.tracks.insert("songXXXXXXX".into(), score(8.0, 50));
        let mut b = Notes::default();
        assert_eq!(b.merge_scores(&a.export()), 2);
        assert_eq!(b.affinity.get("adele"), Some(&12.0));
        assert_eq!(b.names.get("adele").map(String::as_str), Some("Adele"));
        // A backup file brings its points back even after a reset here, which stays.
        let mut d = Notes::default();
        d.reset_at = 1000;
        assert_eq!(d.merge(&a.export(), true), 2);
        assert_eq!(d.reset_at, 1000);
        assert!(d.tracks.contains_key("songXXXXXXX"));
        // Old devices' lines (no #reset, no #artist) still merge.
        let mut c = Notes::default();
        assert_eq!(c.merge_scores("songYYYYYYY\t3\t60\t1\t0"), 1);
    }
}

#[cfg(test)]
mod import_checks {
    /// Only real numbers, known song ids, sane times and clean names come in.
    #[test]
    fn bad_lines_are_passed_over() {
        let mut n = super::Notes::default();
        let now = crate::updates::now();
        let ahead = now + 10 * 86_400;
        let text = format!(
            "#artist\tqueen\tNaN\tQueen\n#artist\tdaft punk\t12\tDaft\u{7}Punk\nfJ9rUzIMcZQ\tNaN\t{now}\t3\t0\nkJQP7kiw5Fk\tinf\t{now}\nlYBUbBu4W08\t40\t{ahead}\t1\t0\n../../etc\t50\t{now}\ndQw4w9WgXcQ\t25\t{now}\t99999999\t0\nnot a line\n"
        );
        n.merge(&text, true);
        assert!(n.tracks.values().all(|s| s.points.is_finite()), "no NaN");
        assert!(!n.tracks.contains_key("fJ9rUzIMcZQ"), "NaN points refused");
        assert!(!n.tracks.contains_key("kJQP7kiw5Fk"), "infinity refused");
        assert!(!n.tracks.contains_key("lYBUbBu4W08"), "ten days ahead refused");
        assert!(!n.tracks.contains_key("../../etc"), "not a song id");
        assert_eq!(n.tracks.get("dQw4w9WgXcQ").map(|s| (s.points, s.plays)), Some((25.0, 100_000)));
        assert!(!n.affinity.contains_key("queen"), "NaN artist points refused");
        assert_eq!(n.names.get("daft punk").map(String::as_str), Some("DaftPunk"), "control characters taken out");
    }
}
