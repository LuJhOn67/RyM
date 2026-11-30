//! RyM AI: an AI model the user picks (with their own key) helps RaM points. It's asked little
//! and only when it helps, so a free tier lasts:
//!
//! - **Kinds:** artists RaM points knows nothing about (no telling words, never put in a kind) are
//!   sent with a few song titles; the model says songs, Husseini, Quran, nasheeds or talks. Kept
//!   in `ram-points.json`, each artist asked once; the user's own word still wins.
//! - **Up next:** the songs RaM points picked from the radio, put in the best order for what's
//!   playing (mood, language, no artist twice in a row, nothing played lately).
//! - **AI picks:** a shelf on the home page, songs for the listener's taste (kept 6 hours).
//!
//! Every provider here speaks the same "chat completions" API (OpenAI's shape): Gemini (a free
//! tier), Groq (free), OpenRouter (free models, DeepSeek's among them), DeepSeek (paid, cheap),
//! Ollama (on this computer, free), or any address that speaks it. What's sent: song titles and
//! artists (never the account, the cookie or anything else).

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow, bail};
use serde_json::{Value, json};

use crate::api::Track;
use crate::ram_points::Kind;

/// Where the AI is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    Off,
    Gemini,
    Groq,
    OpenRouter,
    DeepSeek,
    Ollama,
    Custom,
}

impl Provider {
    pub const ALL: [Provider; 7] = [Provider::Off, Provider::Gemini, Provider::Groq, Provider::OpenRouter, Provider::DeepSeek, Provider::Ollama, Provider::Custom];

    pub fn name(self) -> &'static str {
        match self {
            Provider::Off => "Off",
            Provider::Gemini => "Gemini",
            Provider::Groq => "Groq",
            Provider::OpenRouter => "OpenRouter",
            Provider::DeepSeek => "DeepSeek",
            Provider::Ollama => "Ollama",
            Provider::Custom => "Custom",
        }
    }

    pub fn from_name(name: &str) -> Provider {
        Provider::ALL.into_iter().find(|p| p.name().eq_ignore_ascii_case(name)).unwrap_or(Provider::Off)
    }

    /// The API's address (chat completions are at `<it>/chat/completions`).
    pub fn base(self) -> &'static str {
        match self {
            Provider::Gemini => "https://generativelanguage.googleapis.com/v1beta/openai",
            Provider::Groq => "https://api.groq.com/openai/v1",
            Provider::OpenRouter => "https://openrouter.ai/api/v1",
            Provider::DeepSeek => "https://api.deepseek.com/v1",
            Provider::Ollama => "http://localhost:11434/v1",
            Provider::Off | Provider::Custom => "",
        }
    }

    /// The model used when none is written in the settings.
    pub fn default_model(self) -> &'static str {
        match self {
            Provider::Gemini => "gemini-2.5-flash",
            Provider::Groq => "llama-3.3-70b-versatile",
            Provider::OpenRouter => "deepseek/deepseek-chat-v3-0324:free",
            Provider::DeepSeek => "deepseek-chat",
            Provider::Ollama => "llama3.2",
            Provider::Off | Provider::Custom => "",
        }
    }

    /// Where a key comes from, for the settings.
    pub fn key_from(self) -> &'static str {
        match self {
            Provider::Gemini => "Free key: aistudio.google.com/apikey",
            Provider::Groq => "Free key: console.groq.com/keys",
            Provider::OpenRouter => "Free key: openrouter.ai/keys (models ending in :free cost nothing)",
            Provider::DeepSeek => "Paid (cheap): platform.deepseek.com/api_keys; free through OpenRouter",
            Provider::Ollama => "No key: ollama.com, on this computer",
            Provider::Custom => "Any address that speaks the chat completions API",
            Provider::Off => "",
        }
    }

    pub fn needs_key(self) -> bool {
        !matches!(self, Provider::Off | Provider::Ollama | Provider::Custom)
    }
}

/// The name the API key is kept under (sealed, see [`crate::secret::write_named`]).
pub const KEY_NAME: &str = "ai-key";

/// What's needed to ask the AI.
#[derive(Debug, Clone)]
pub struct Settings {
    pub provider: Provider,
    pub base: String,
    pub model: String,
    pub key: Option<String>,
}

/// The AI as set in the settings; None when it's off (or has no key where one is needed).
pub fn settings() -> Option<Settings> {
    let c = crate::config::Config::load();
    let provider = Provider::from_name(&c.ai_provider);
    if provider == Provider::Off {
        return None;
    }
    let base = if provider == Provider::Custom { c.ai_base.trim().trim_end_matches('/').to_string() } else { provider.base().to_string() };
    if base.is_empty() {
        return None;
    }
    let key = crate::secret::read_named(KEY_NAME);
    if provider.needs_key() && key.is_none() {
        return None;
    }
    let model = if c.ai_model.trim().is_empty() { provider.default_model().to_string() } else { c.ai_model.trim().to_string() };
    if model.is_empty() {
        return None;
    }
    Some(Settings { provider, base, model, key })
}

/// Which helps are on (the settings), each on its own.
pub fn wants(what: &str) -> bool {
    let c = crate::config::Config::load();
    match what {
        "kinds" => c.ai_kinds,
        "up-next" => c.ai_up_next,
        "picks" => c.ai_picks,
        _ => false,
    }
}

// ---------------------------------------------------------------- asking

/// At most one question every few seconds, and so many a day (free tiers have both limits).
const GAP: Duration = Duration::from_secs(4);
const A_DAY: u32 = 150;

struct Budget {
    last: Option<Instant>,
    day: u64,
    used: u32,
}

static BUDGET: Mutex<Budget> = Mutex::new(Budget { last: None, day: 0, used: 0 });
static STATUS: Mutex<String> = Mutex::new(String::new());

/// How the last question went, for the settings.
pub fn status() -> String {
    STATUS.lock().map(|s| s.clone()).unwrap_or_default()
}

fn note(text: String) {
    if let Ok(mut s) = STATUS.lock() {
        *s = text;
    }
}

fn http() -> &'static reqwest::Client {
    static C: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    C.get_or_init(|| reqwest::Client::builder().timeout(Duration::from_secs(40)).build().unwrap_or_default())
}

/// One question: the model's answer as text.
pub async fn chat(s: &Settings, system: &str, user: &str) -> Result<String> {
    let wait = {
        let mut b = BUDGET.lock().map_err(|_| anyhow!("busy"))?;
        let today = crate::updates::now() / 86_400;
        if b.day != today {
            b.day = today;
            b.used = 0;
        }
        if b.used >= A_DAY {
            bail!("today's questions are used up ({A_DAY})");
        }
        b.used += 1;
        let wait = b.last.map_or(Duration::ZERO, |t| GAP.saturating_sub(t.elapsed()));
        b.last = Some(Instant::now() + wait);
        wait
    };
    if !wait.is_zero() {
        tokio::time::sleep(wait).await;
    }
    let body = json!({
        "model": s.model,
        "temperature": 0.3,
        "messages": [
            { "role": "system", "content": system },
            { "role": "user", "content": user },
        ],
    });
    let mut req = http().post(format!("{}/chat/completions", s.base)).json(&body);
    if let Some(k) = &s.key {
        req = req.bearer_auth(k);
    }
    if s.provider == Provider::OpenRouter {
        req = req.header("X-Title", "RyM");
    }
    let started = Instant::now();
    let resp = req.send().await.map_err(|e| {
        note(format!("{}: {e}", s.provider.name()));
        anyhow!("{}: {e}", s.provider.name())
    })?;
    let code = resp.status();
    let text = resp.text().await?;
    if !code.is_success() {
        let why = serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|v| v.pointer("/error/message").or_else(|| v.pointer("/0/error/message")).and_then(Value::as_str).map(str::to_string))
            .unwrap_or_else(|| text.chars().take(160).collect());
        note(format!("{} {}: {why}", s.provider.name(), code.as_u16()));
        bail!("{} {}: {why}", s.provider.name(), code.as_u16());
    }
    let v: Value = serde_json::from_str(&text)?;
    let answer = v.pointer("/choices/0/message/content").and_then(Value::as_str).ok_or_else(|| anyhow!("no answer in the reply"))?.to_string();
    note(format!("{} · {} · {:.1} s", s.provider.name(), s.model, started.elapsed().as_secs_f32()));
    Ok(answer)
}

/// The JSON in a model's answer (it may come in a ```json fence, or with words around it).
pub fn json_in(text: &str) -> Option<Value> {
    let t = text.trim();
    if let Ok(v) = serde_json::from_str::<Value>(t) {
        return Some(v);
    }
    for (open, close) in [('{', '}'), ('[', ']')] {
        if let (Some(a), Some(b)) = (t.find(open), t.rfind(close))
            && a < b
            && let Ok(v) = serde_json::from_str::<Value>(&t[a..=b])
        {
            return Some(v);
        }
    }
    None
}

/// A short question that shows the key and the model work.
pub async fn test(s: &Settings) -> Result<String> {
    let a = chat(s, "You answer in one short line.", "Say: RyM is connected.").await?;
    Ok(a.lines().next().unwrap_or_default().chars().take(80).collect())
}

// ---------------------------------------------------------------- kinds

const KINDS_SYSTEM: &str = "You sort music artists by the kind of audio they make. The kinds:\n\
songs: any music (pop, rock, rap, electronic, Arabic, Kurdish, Turkish or Persian songs, anime, classical...)\n\
husseini: Shia religious recitations (latmiyat, nawa'i, majalis, radood, Muharram and Ashura poems)\n\
quran: Quran recitation\n\
nasheed: Islamic nasheeds that aren't Husseini (often without instruments)\n\
talk: podcasts, lectures, sermons, audiobooks, interviews\n\
Use the artist's name and the song titles. Answer only JSON: {\"artist name\": \"kind\", ...}, every artist given, \
\"unknown\" when you can't tell.";

/// The kind word in an answer.
pub fn kind_of_word(w: &str) -> Option<Kind> {
    match w.trim().to_lowercase().as_str() {
        "songs" | "song" | "music" => Some(Kind::Songs),
        "husseini" | "hussaini" | "husaini" | "latmiya" | "latmiyat" => Some(Kind::Husseini),
        "quran" | "qur'an" | "koran" => Some(Kind::Quran),
        "nasheed" | "nasheeds" => Some(Kind::Nasheed),
        "talk" | "talks" | "podcast" => Some(Kind::Talk),
        _ => None,
    }
}

/// The model's kind for each artist (as written in `artists`); left out when it can't tell.
pub fn parse_kinds(answer: &str, artists: &[(String, Vec<String>)]) -> HashMap<String, Kind> {
    let mut out = HashMap::new();
    let Some(Value::Object(map)) = json_in(answer) else { return out };
    let given: HashMap<String, &String> = artists.iter().map(|(a, _)| (a.to_lowercase(), a)).collect();
    for (name, kind) in map {
        if let (Some(artist), Some(kind)) = (given.get(&name.trim().to_lowercase()), kind.as_str().and_then(kind_of_word)) {
            out.insert((*artist).clone(), kind);
        }
    }
    out
}

/// Asks the kind of up to 30 artists at once (each with a few of their titles).
pub async fn kinds(s: &Settings, artists: &[(String, Vec<String>)]) -> Result<HashMap<String, Kind>> {
    let list: Vec<Value> = artists.iter().take(30).map(|(a, titles)| json!({ "artist": a, "titles": titles })).collect();
    let answer = chat(s, KINDS_SYSTEM, &serde_json::to_string(&list)?).await?;
    Ok(parse_kinds(&answer, artists))
}

/// RaM points asks about the artists of `tracks` it knows nothing about (in the background), and
/// keeps the answers. Nothing when the AI is off or this help is off.
pub async fn learn_kinds(tracks: Vec<Track>) {
    if !wants("kinds") {
        return;
    }
    let Some(s) = settings() else { return };
    let unknown = tokio::task::spawn_blocking(move || crate::ram_points::unknown_for_ai(&tracks, 30)).await.unwrap_or_default();
    if unknown.is_empty() {
        return;
    }
    if let Ok(found) = kinds(&s, &unknown).await {
        let asked: Vec<String> = unknown.iter().map(|(a, _)| a.clone()).collect();
        let _ = tokio::task::spawn_blocking(move || crate::ram_points::learn_ai_kinds(&asked, &found)).await;
    }
}

// ---------------------------------------------------------------- up next

const ORDER_SYSTEM: &str = "You are a radio DJ. Put the candidate songs in the best order to play after the current one: \
the same mood and language first, a smooth flow, never the same artist twice in a row, nothing the listener played lately, \
no covers, karaoke or live copies of songs already in the list. Leave out songs that don't fit. \
Answer only JSON: {\"order\": [\"id\", ...]} with at most 20 ids from the candidates.";

fn line(t: &Track) -> String {
    format!("{} — {}", t.title, t.artist)
}

/// The ids in the model's order (only ids it was given, each once).
pub fn parse_order(answer: &str, candidates: &[Track]) -> Vec<String> {
    let given: std::collections::HashSet<&str> = candidates.iter().map(|t| t.video_id.as_str()).collect();
    let list = match json_in(answer) {
        Some(Value::Object(m)) => m.get("order").cloned().unwrap_or(Value::Null),
        Some(v @ Value::Array(_)) => v,
        _ => Value::Null,
    };
    let mut seen = std::collections::HashSet::new();
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|id| given.contains(id) && seen.insert(id.to_string()))
        .map(str::to_string)
        .collect()
}

/// Up next in the model's order: `candidates` (what RaM points picked), for `now` playing after
/// `recent` (the latest first).
pub async fn order(s: &Settings, now: &Track, recent: &[Track], candidates: &[Track]) -> Result<Vec<String>> {
    let user = json!({
        "playing": line(now),
        "played_lately": recent.iter().take(15).map(line).collect::<Vec<_>>(),
        "candidates": candidates.iter().take(40).map(|t| json!({ "id": t.video_id, "song": line(t) })).collect::<Vec<_>>(),
    });
    let answer = chat(s, ORDER_SYSTEM, &user.to_string()).await?;
    Ok(parse_order(&answer, candidates))
}

// ---------------------------------------------------------------- AI picks

const PICKS_SYSTEM: &str = "You recommend music. From what the listener plays, suggest 12 real songs they would love \
but haven't played: some lesser-known songs by artists they like, most by artists close to their taste. \
Keep their language mix and the kind of audio they listen to (if they listen to Husseini recitations or Quran, suggest those kinds too, \
in the share they're heard). Answer only JSON: {\"songs\": [{\"title\": \"...\", \"artist\": \"...\"}, ...]}.";

/// (title, artist) pairs from the model's answer.
pub fn parse_picks(answer: &str) -> Vec<(String, String)> {
    let list = match json_in(answer) {
        Some(Value::Object(m)) => m.get("songs").cloned().unwrap_or(Value::Null),
        Some(v @ Value::Array(_)) => v,
        _ => Value::Null,
    };
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| {
            let title = s.get("title")?.as_str()?.trim().to_string();
            let artist = s.get("artist")?.as_str()?.trim().to_string();
            (!title.is_empty() && title.len() < 200 && artist.len() < 120).then_some((title, artist))
        })
        .take(16)
        .collect()
}

fn picks_path() -> std::path::PathBuf {
    crate::data_dir().join("ai-picks.json")
}

/// How long a shelf of picks is kept before the model is asked again.
const PICKS_FOR: u64 = 6 * 3600;

/// The "AI picks" shelf: asked at most every 6 hours (kept in `ai-picks.json`), each suggestion
/// found on YouTube Music. Empty when the AI or this help is off, or it fails.
pub async fn picks(api: crate::api::Api) -> Vec<Track> {
    if !wants("picks") {
        return Vec::new();
    }
    let Some(s) = settings() else { return Vec::new() };
    let now = crate::updates::now();
    if let Some((at, kept)) = std::fs::read_to_string(picks_path()).ok().and_then(|t| serde_json::from_str::<(u64, Vec<Track>)>(&t).ok())
        && now.saturating_sub(at) < PICKS_FOR
        && !kept.is_empty()
    {
        return kept;
    }
    let recent = crate::recent::tracks();
    let favourites = crate::recent::favourites(25);
    let user = json!({
        "favourite_songs": favourites.iter().map(line).collect::<Vec<_>>(),
        "played_lately": recent.iter().take(25).map(line).collect::<Vec<_>>(),
    });
    let Ok(answer) = chat(&s, PICKS_SYSTEM, &user.to_string()).await else { return Vec::new() };
    let wanted = parse_picks(&answer);
    let played: std::collections::HashSet<String> = recent.iter().chain(favourites.iter()).map(|t| t.video_id.clone()).collect();
    // Each found on YouTube Music, a few at a time.
    let mut found: Vec<Track> = Vec::new();
    for chunk in wanted.chunks(4) {
        let mut asks = tokio::task::JoinSet::new();
        for (i, (title, artist)) in chunk.iter().enumerate() {
            let api = api.clone();
            let q = format!("{title} {artist}");
            asks.spawn(async move { (i, api.search(q).await.ok().and_then(|r| r.into_iter().find(|t| t.link.is_none() && crate::is_youtube(&t.video_id)))) });
        }
        // In the model's order.
        let mut got: Vec<(usize, Track)> = Vec::new();
        while let Some(r) = asks.join_next().await {
            if let Ok((i, Some(t))) = r {
                got.push((i, t));
            }
        }
        got.sort_by_key(|(i, _)| *i);
        for (_, t) in got {
            if !played.contains(&t.video_id) && !found.iter().any(|f| f.video_id == t.video_id) {
                found.push(t);
            }
        }
    }
    if !found.is_empty() {
        let _ = std::fs::write(picks_path(), serde_json::to_string(&(now, &found)).unwrap_or_default());
    }
    found
}

/// Forgets the kept picks (the next home page asks again).
pub fn forget_picks() {
    let _ = std::fs::remove_file(picks_path());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(id: &str, title: &str, artist: &str) -> Track {
        Track { video_id: id.into(), title: title.into(), artist: artist.into(), album: String::new(), duration: String::new(), thumb: None, album_id: None, artist_id: None, link: None }
    }

    #[test]
    fn json_is_found_in_any_answer() {
        assert_eq!(json_in("{\"a\":1}").unwrap()["a"], 1);
        assert_eq!(json_in("Sure!\n```json\n{\"a\": 2}\n```\nEnjoy.").unwrap()["a"], 2);
        assert!(json_in("[1,2]").unwrap().is_array());
        assert!(json_in("no json here").is_none());
    }

    #[test]
    fn kinds_are_read_back_to_the_names_given() {
        let asked = vec![("Basim Karbalaei".to_string(), vec!["Ya Hussain".to_string()]), ("TV Girl".to_string(), vec![])];
        let got = parse_kinds("```json\n{\"basim karbalaei\": \"Husseini\", \"TV Girl\": \"songs\", \"Someone else\": \"quran\"}\n```", &asked);
        assert_eq!(got.get("Basim Karbalaei"), Some(&Kind::Husseini));
        assert_eq!(got.get("TV Girl"), Some(&Kind::Songs));
        assert_eq!(got.len(), 2, "names not asked about are left out");
        assert!(parse_kinds("{\"TV Girl\": \"unknown\"}", &asked).is_empty());
    }

    #[test]
    fn the_order_keeps_only_given_ids_once() {
        let c = vec![t("aaaaaaaaaaa", "A", "x"), t("bbbbbbbbbbb", "B", "y"), t("ccccccccccc", "C", "z")];
        let got = parse_order("{\"order\": [\"ccccccccccc\", \"zzzzzzzzzzz\", \"aaaaaaaaaaa\", \"ccccccccccc\"]}", &c);
        assert_eq!(got, ["ccccccccccc", "aaaaaaaaaaa"]);
        assert_eq!(parse_order("[\"bbbbbbbbbbb\"]", &c), ["bbbbbbbbbbb"]);
    }

    #[test]
    fn picks_are_read() {
        let got = parse_picks("{\"songs\": [{\"title\": \"Lovers Rock\", \"artist\": \"TV Girl\"}, {\"title\": \"\", \"artist\": \"x\"}, {\"artist\": \"no title\"}]}");
        assert_eq!(got, [("Lovers Rock".to_string(), "TV Girl".to_string())]);
    }

    #[test]
    fn providers_by_name() {
        assert_eq!(Provider::from_name("gemini"), Provider::Gemini);
        assert_eq!(Provider::from_name("nothing"), Provider::Off);
        assert!(Provider::Gemini.needs_key() && !Provider::Ollama.needs_key());
        for p in Provider::ALL {
            assert_eq!(Provider::from_name(p.name()), p);
        }
    }

    /// Against a chat-completions server at RYM_AI_BASE (a fake one on this computer will do): the
    /// request goes out with the key, the answer comes back and is read.
    #[tokio::test]
    #[ignore]
    async fn through_a_server() {
        let Ok(base) = std::env::var("RYM_AI_BASE") else { return };
        let s = Settings { provider: Provider::Custom, base, model: "test-model".into(), key: Some("sk-test".into()) };
        assert_eq!(test(&s).await.unwrap(), "RyM is connected.");
        let got = kinds(&s, &[("باسم الكربلائي".into(), vec!["يا حسين".into()]), ("TV Girl".into(), vec!["Lovers Rock".into()])]).await.unwrap();
        assert_eq!(got.get("باسم الكربلائي"), Some(&Kind::Husseini));
        assert_eq!(got.get("TV Girl"), Some(&Kind::Songs));
    }

    /// Live (needs RYM_AI_KEY and the internet): Gemini sorts two artists.
    #[tokio::test]
    #[ignore]
    async fn live_kinds() {
        let Ok(key) = std::env::var("RYM_AI_KEY") else { return };
        let s = Settings { provider: Provider::Gemini, base: Provider::Gemini.base().into(), model: Provider::Gemini.default_model().into(), key: Some(key) };
        let got = kinds(&s, &[("باسم الكربلائي".into(), vec!["يا حسين".into()]), ("TV Girl".into(), vec!["Lovers Rock".into()])]).await.unwrap();
        println!("{got:?}");
    }
}
