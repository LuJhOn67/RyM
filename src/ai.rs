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

    /// The model used when the provider's list can't be read (it is read: [`models`], [`choose`]).
    /// As of November 2026.
    pub fn default_model(self) -> &'static str {
        match self {
            Provider::Gemini => "gemini-3.8-flash",
            Provider::Groq => "openai/gpt-oss-120b",
            // OpenRouter's router to whichever free model is up.
            Provider::OpenRouter => "openrouter/free",
            Provider::DeepSeek => "deepseek-flash",
            Provider::Ollama | Provider::Off | Provider::Custom => "",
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
    /// No model picked in the settings: the newest fitting one from the provider's own list,
    /// looked up again every few days and when the provider says it's gone.
    pub auto: bool,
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
    let auto = c.ai_model.trim().is_empty();
    let model = if auto { auto_model(provider).unwrap_or_else(|| provider.default_model().to_string()) } else { c.ai_model.trim().to_string() };
    Some(Settings { provider, base, model, key, auto })
}

// ---------------------------------------------------------------- the model

/// The provider's models, kept 10 minutes (trying model after model doesn't read the list each time).
static LISTED: Mutex<Option<(String, Vec<String>, Instant)>> = Mutex::new(None);

async fn models_kept(s: &Settings) -> Result<Vec<String>> {
    if let Some((p, ids, at)) = LISTED.lock().ok().and_then(|g| g.clone())
        && p == s.provider.name()
        && at.elapsed() < Duration::from_secs(600)
    {
        return Ok(ids);
    }
    let ids = models(s).await?;
    if let Ok(mut g) = LISTED.lock() {
        *g = Some((s.provider.name().to_string(), ids.clone(), Instant::now()));
    }
    Ok(ids)
}

/// The provider's models (`GET <base>/models`), their ids as the chat wants them.
pub async fn models(s: &Settings) -> Result<Vec<String>> {
    let mut req = http().get(format!("{}/models", s.base));
    if let Some(k) = &s.key {
        req = req.bearer_auth(k);
    }
    let resp = req.send().await?;
    let code = resp.status();
    let v: Value = resp.json().await?;
    if !code.is_success() {
        bail!("{} {}: {}", s.provider.name(), code.as_u16(), v.pointer("/error/message").and_then(Value::as_str).unwrap_or("no list"));
    }
    Ok(model_ids(&v, s.provider))
}

/// The ids in a `/models` answer. Gemini writes them "models/<id>"; OpenRouter's free ones are
/// those priced 0 (or named ":free"), with its free router.
pub fn model_ids(v: &Value, provider: Provider) -> Vec<String> {
    let mut ids: Vec<String> = v["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| {
            provider != Provider::OpenRouter
                || m["id"].as_str().is_some_and(|id| id.ends_with(":free") || id == "openrouter/free")
                || (m.pointer("/pricing/prompt").and_then(Value::as_str) == Some("0") && m.pointer("/pricing/completion").and_then(Value::as_str) == Some("0"))
        })
        .filter_map(|m| m["id"].as_str())
        .map(|id| id.strip_prefix("models/").unwrap_or(id).to_string())
        .collect();
    ids.sort();
    ids.dedup();
    ids
}

/// The first number in a model's name ("gemini-3.8-flash": 3.8), for "the newest".
fn version_of(id: &str) -> f64 {
    let mut num = String::new();
    for ch in id.chars() {
        if ch.is_ascii_digit() || (ch == '.' && !num.is_empty() && !num.contains('.')) {
            num.push(ch);
        } else if !num.is_empty() {
            break;
        }
    }
    num.trim_end_matches('.').parse().unwrap_or(0.0)
}

/// The model to use from the provider's list: a fast general one (not for pictures, speech,
/// embeddings or moderation), the newest of those; previews only when nothing else fits.
pub fn choose(provider: Provider, ids: &[String]) -> Option<String> {
    let not_for_text = ["embed", "image", "imagen", "tts", "audio", "live", "whisper", "guard", "vision", "veo", "learnlm", "aqa", "moderation", "transcribe", "speech", "omni-moderation"];
    let text: Vec<&String> = ids.iter().filter(|id| !not_for_text.iter().any(|w| id.to_lowercase().contains(w))).collect();
    let stable = |id: &&&String| !["preview", "exp", "experimental"].iter().any(|w| id.to_lowercase().contains(w));
    let pick = |want: &dyn Fn(&str) -> bool| -> Option<String> {
        let fitting: Vec<&&String> = text.iter().filter(|id| want(&id.to_lowercase())).collect();
        let best = |list: Vec<&&String>| list.into_iter().max_by(|a, b| version_of(a).partial_cmp(&version_of(b)).unwrap_or(std::cmp::Ordering::Equal).then_with(|| b.len().cmp(&a.len()))).map(|s| (*s).clone());
        best(fitting.iter().copied().filter(stable).collect()).or_else(|| best(fitting))
    };
    match provider {
        // Gemini 4 Hydrogen first when the key's list has it, then the newest Flash.
        Provider::Gemini => pick(&|id| id.contains("gemini") && id.contains("hydrogen"))
            .or_else(|| pick(&|id| id.contains("gemini") && id.contains("flash") && !id.contains("lite")))
            .or_else(|| pick(&|id| id.contains("gemini") && id.contains("flash")))
            .or_else(|| pick(&|id| id.contains("gemini"))),
        Provider::Groq => pick(&|id| id.contains("gpt-oss-120b"))
            .or_else(|| pick(&|id| id.contains("gpt-oss")))
            .or_else(|| pick(&|id| id.contains("llama") || id.contains("qwen") || id.contains("kimi")))
            .or_else(|| pick(&|_| true)),
        Provider::OpenRouter => text.iter().find(|id| id.as_str() == "openrouter/free").map(|s| (*s).clone())
            .or_else(|| pick(&|id| id.contains("deepseek")))
            .or_else(|| pick(&|id| id.contains("llama") || id.contains("qwen") || id.contains("gemma")))
            .or_else(|| pick(&|_| true)),
        Provider::DeepSeek => text.iter().find(|id| id.as_str() == "deepseek-flash").map(|s| (*s).clone())
            .or_else(|| pick(&|id| id.contains("flash")))
            .or_else(|| pick(&|id| id.contains("chat") || id.contains("v4") || id.contains("v3")))
            .or_else(|| pick(&|_| true)),
        Provider::Ollama | Provider::Custom => text.first().map(|s| (*s).clone()),
        Provider::Off => None,
    }
}

fn auto_path() -> std::path::PathBuf {
    crate::data_dir().join("ai-model.json")
}

/// Kept this long before the provider's list is read again.
const AUTO_FOR: u64 = 3 * 86_400;

/// The model picked last time for `provider`, while it's fresh.
pub fn auto_model(provider: Provider) -> Option<String> {
    let v: Value = serde_json::from_str(&std::fs::read_to_string(auto_path()).ok()?).ok()?;
    let fresh = crate::updates::now().saturating_sub(v["at"].as_u64().unwrap_or(0)) < AUTO_FOR;
    (fresh && v["provider"].as_str() == Some(provider.name())).then(|| v["model"].as_str().map(str::to_string)).flatten().filter(|m| !m.is_empty())
}

fn forget_auto() {
    let _ = std::fs::remove_file(auto_path());
}

/// The settings with the model to use: the one picked, or (automatic) the newest fitting one
/// from the provider's list (looked up when the kept one is old or gone), `avoid` left out.
async fn resolved(s: &Settings, avoid: Option<&str>) -> Result<Settings> {
    let busy = busy_now();
    if !s.auto || (avoid.is_none() && auto_model(s.provider).is_some_and(|m| !busy.contains(&m))) {
        return Ok(s.clone());
    }
    let mut out = s.clone();
    match models_kept(s).await {
        Ok(ids) => {
            let free: Vec<String> = ids.iter().filter(|id| Some(id.as_str()) != avoid && !busy.contains(id)).cloned().collect();
            if let Some(m) = choose(s.provider, &free) {
                // A model picked only because the usual one is busy isn't kept as the usual one.
                if busy.is_empty() {
                    let _ = std::fs::write(auto_path(), json!({ "provider": s.provider.name(), "model": m, "at": crate::updates::now() }).to_string());
                }
                out.model = m;
            }
        }
        Err(e) if out.model.is_empty() => return Err(e),
        Err(_) => {}
    }
    if out.model.is_empty() {
        bail!("{}: no model to use", s.provider.name());
    }
    Ok(out)
}

/// Models left alone for a while, until when: busy (10 minutes), out of their free limit (until
/// it comes back, as the provider says), or gone.
static BUSY: Mutex<Vec<(String, Instant)>> = Mutex::new(Vec::new());
const BUSY_FOR: Duration = Duration::from_secs(10 * 60);

fn busy_now() -> Vec<String> {
    let Ok(mut b) = BUSY.lock() else { return Vec::new() };
    b.retain(|(_, until)| Instant::now() < *until);
    b.iter().map(|(m, _)| m.clone()).collect()
}

fn mark_busy(model: &str, for_: Duration) {
    if let Ok(mut b) = BUSY.lock() {
        b.retain(|(m, _)| m != model);
        b.push((model.to_string(), Instant::now() + for_));
    }
}

/// The answer says the free limit is used up (429, quota, rate limit).
fn model_limited(code: u16, why: &str) -> bool {
    let w = why.to_lowercase();
    code == 429 || ["quota", "rate limit", "rate_limit", "resource_exhausted", "resource exhausted", "too many requests"].iter().any(|x| w.contains(x))
}

/// How long until the limit comes back: the provider's own "retry in 43.2s", else a day's limit
/// 6 hours, a minute's 1 minute.
fn limit_wait(why: &str) -> Duration {
    let w = why.to_lowercase();
    for key in ["retry in ", "retrydelay\":\"", "retrydelay\": \"", "try again in "] {
        if let Some(at) = w.find(key) {
            let num: String = w[at + key.len()..].chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
            if let Ok(secs) = num.parse::<f64>() {
                let unit = w[at + key.len() + num.len()..].trim_start();
                let secs = if unit.starts_with('m') && !unit.starts_with("ms") { secs * 60.0 } else if unit.starts_with('h') { secs * 3600.0 } else { secs };
                return Duration::from_secs_f64(secs.clamp(1.0, 24.0 * 3600.0) + 1.0);
            }
        }
    }
    if ["per day", "perday", "daily", "per_day"].iter().any(|x| w.contains(x)) { Duration::from_secs(6 * 3600) } else { Duration::from_secs(60) }
}

/// The provider's answer says the model is busy for now (overloaded, high demand), not gone.
fn model_busy(code: u16, why: &str) -> bool {
    let w = why.to_lowercase();
    matches!(code, 503 | 529) || ["high demand", "overloaded", "unavailable", "try again later"].iter().any(|x| w.contains(x))
}

/// The model's name in an error says it's gone (retired, renamed, not on this tier).
fn model_gone(code: u16, why: &str) -> bool {
    let w = why.to_lowercase();
    code == 404 || (w.contains("model") && ["not found", "does not exist", "decommission", "deprecated", "no longer", "not supported", "unknown", "invalid"].iter().any(|x| w.contains(x)))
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
    C.get_or_init(|| reqwest::Client::builder().timeout(Duration::from_secs(60)).connect_timeout(Duration::from_secs(10)).build().unwrap_or_default())
}

/// One question: the model's answer as text. Automatic: a model that's gone, busy or out of its
/// free limit is left alone for a while and the next fitting one is asked (up to 4); each of a
/// provider's models has its own free limit, so they last longer together. A model picked by hand
/// is asked once more after a moment.
pub async fn chat(s: &Settings, system: &str, user: &str) -> Result<String> {
    let mut first_model = String::new();
    let mut last: Option<anyhow::Error> = None;
    let mut avoid: Option<String> = None;
    for attempt in 0..4 {
        let cur = match resolved(s, avoid.as_deref()).await {
            Ok(c) => c,
            Err(e) => return Err(last.unwrap_or(e)),
        };
        if attempt > 0 && cur.model == first_model {
            break;
        }
        if attempt == 0 {
            first_model = cur.model.clone();
        }
        let rest = match ask(&cur, system, user).await {
            Ok(answer) => {
                if attempt > 0 {
                    note(format!("{} · {first_model} {}", status(), crate::i18n::tr("was busy: another model answered")));
                }
                return Ok(answer);
            }
            Err(AskError::Other(e)) => return Err(e),
            Err(Gone(code, why)) => {
                if !s.auto {
                    return Err(anyhow!("{} {code}: {why}", s.provider.name()));
                }
                forget_auto();
                last = Some(anyhow!("{}: {why}", cur.model));
                Duration::from_secs(24 * 3600)
            }
            Err(AskError::Busy(code, why)) => {
                if !s.auto {
                    tokio::time::sleep(Duration::from_secs(3)).await;
                    return ask(&cur, system, user).await.map_err(|e| e.into());
                }
                last = Some(if code > 0 { anyhow!("{} {code}: {why}", cur.model) } else { anyhow!("{}: {why}", cur.model) });
                BUSY_FOR
            }
            Err(AskError::Limited(why)) => {
                let wait = limit_wait(&why);
                if !s.auto {
                    if wait <= Duration::from_secs(20) {
                        tokio::time::sleep(wait).await;
                        return ask(&cur, system, user).await.map_err(|e| e.into());
                    }
                    return Err(anyhow!("{} 429: {why}", s.provider.name()));
                }
                last = Some(anyhow!("{} 429: {why}", cur.model));
                wait
            }
        };
        mark_busy(&cur.model, rest);
        avoid = Some(cur.model.clone());
    }
    Err(last.unwrap_or_else(|| anyhow!("{}: no model to use", s.provider.name())))
}

/// An error from [`ask`]: the model is gone (code, why), or anything else.
enum AskError {
    Gone(u16, String),
    Busy(u16, String),
    /// Out of its free limit (the provider's words, with when it comes back).
    Limited(String),
    Other(anyhow::Error),
}
use AskError::Gone;

impl From<AskError> for anyhow::Error {
    fn from(e: AskError) -> Self {
        match e {
            AskError::Gone(code, why) | AskError::Busy(code, why) if code > 0 => anyhow!("{code}: {why}"),
            AskError::Gone(_, why) | AskError::Busy(_, why) => anyhow!("{why}"),
            AskError::Limited(why) => anyhow!("429: {why}"),
            AskError::Other(e) => e,
        }
    }
}

impl From<anyhow::Error> for AskError {
    fn from(e: anyhow::Error) -> Self {
        AskError::Other(e)
    }
}

impl From<reqwest::Error> for AskError {
    fn from(e: reqwest::Error) -> Self {
        AskError::Other(e.into())
    }
}

impl From<serde_json::Error> for AskError {
    fn from(e: serde_json::Error) -> Self {
        AskError::Other(e.into())
    }
}

async fn ask(s: &Settings, system: &str, user: &str) -> std::result::Result<String, AskError> {
    let wait = {
        let mut b = BUDGET.lock().map_err(|_| AskError::Other(anyhow!("busy")))?;
        let today = crate::updates::now() / 86_400;
        if b.day != today {
            b.day = today;
            b.used = 0;
        }
        if b.used >= A_DAY {
            return Err(anyhow!("today's questions are used up ({A_DAY})").into());
        }
        b.used += 1;
        let wait = b.last.map_or(Duration::ZERO, |t| GAP.saturating_sub(t.elapsed()));
        b.last = Some(Instant::now() + wait);
        wait
    };
    if !wait.is_zero() {
        tokio::time::sleep(wait).await;
    }
    // Faster and lighter: little thinking (the questions are simple sorting), a short answer, and
    // JSON only when JSON is asked for. A provider that refuses one of these is asked without them.
    let extras = !EXTRAS_OFF.lock().map(|o| o.contains(&s.provider.name())).unwrap_or(false);
    let mut body = json!({
        "model": s.model,
        "temperature": 0.3,
        "messages": [
            { "role": "system", "content": system },
            { "role": "user", "content": user },
        ],
    });
    if extras {
        body["max_tokens"] = json!(2000);
        if system.contains("JSON") {
            body["response_format"] = json!({ "type": "json_object" });
        }
        if matches!(s.provider, Provider::Gemini | Provider::Groq) {
            body["reasoning_effort"] = json!("low");
        }
    }
    let mut req = http().post(format!("{}/chat/completions", s.base)).json(&body);
    if let Some(k) = &s.key {
        req = req.bearer_auth(k);
    }
    if s.provider == Provider::OpenRouter {
        req = req.header("X-Title", "RyM");
    }
    let started = Instant::now();
    let resp = match req.send().await {
        Ok(r) => r,
        Err(e) => {
            // The real reason (a timeout, the connection cut...), not just "error sending request".
            let why = cause_of(&e);
            note(format!("{}: {why}", s.provider.name()));
            // A timeout or a lost connection: like a busy model (the next one, or once more).
            return Err(if e.is_timeout() || e.is_connect() || e.is_request() { AskError::Busy(0, why) } else { AskError::Other(anyhow!("{}: {why}", s.provider.name())) });
        }
    };
    let code = resp.status();
    let text = resp.text().await.map_err(|e| AskError::Busy(0, cause_of(&e)))?;
    if !code.is_success() {
        let why = serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|v| v.pointer("/error/message").or_else(|| v.pointer("/0/error/message")).and_then(Value::as_str).map(str::to_string))
            .unwrap_or_else(|| text.chars().take(160).collect());
        // One of the extras refused: never sent to this provider again, and asked at once without.
        if extras && code.as_u16() == 400 && refuses_extras(&why) {
            if let Ok(mut o) = EXTRAS_OFF.lock() {
                o.push(s.provider.name());
            }
            return Box::pin(ask_again(s, system, user)).await;
        }
        note(format!("{} {}: {why}", s.provider.name(), code.as_u16()));
        if model_limited(code.as_u16(), &why) {
            return Err(AskError::Limited(why));
        }
        if model_busy(code.as_u16(), &why) {
            return Err(AskError::Busy(code.as_u16(), why));
        }
        if model_gone(code.as_u16(), &why) {
            return Err(Gone(code.as_u16(), why));
        }
        return Err(anyhow!("{} {}: {why}", s.provider.name(), code.as_u16()).into());
    }
    let v: Value = serde_json::from_str(&text)?;
    let answer = v.pointer("/choices/0/message/content").and_then(Value::as_str).ok_or_else(|| AskError::Other(anyhow!("no answer in the reply")))?.to_string();
    note(format!("{} · {} · {:.1} s", s.provider.name(), s.model, started.elapsed().as_secs_f32()));
    Ok(answer)
}

/// Providers that refused the extras (thinking, length, JSON mode): asked without them.
static EXTRAS_OFF: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());

/// A 400 about one of the extras.
fn refuses_extras(why: &str) -> bool {
    let w = why.to_lowercase();
    ["reasoning", "response_format", "max_tokens", "json_object", "unknown name", "unrecognized", "not supported", "unsupported"].iter().any(|x| w.contains(x))
}

/// [`ask`] once more (after the extras were turned off), without the gap or the day's count.
async fn ask_again(s: &Settings, system: &str, user: &str) -> std::result::Result<String, AskError> {
    if let Ok(mut b) = BUDGET.lock() {
        b.used = b.used.saturating_sub(1);
        b.last = None;
    }
    ask(s, system, user).await
}

/// An error and the errors under it ("error sending request: operation timed out").
fn cause_of(e: &(dyn std::error::Error + 'static)) -> String {
    let mut parts = vec![e.to_string()];
    let mut at = e.source();
    while let Some(inner) = at {
        let t = inner.to_string();
        if !parts.iter().any(|p| p.contains(&t)) {
            parts.push(t);
        }
        at = inner.source();
    }
    parts.join(": ")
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
    let list: Vec<Value> = artists.iter().take(50).map(|(a, titles)| json!({ "artist": a, "titles": titles })).collect();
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
    let unknown = tokio::task::spawn_blocking(move || crate::ram_points::unknown_for_ai(&tracks, 50)).await.unwrap_or_default();
    // Fewer questions: when 8 or more are waiting, or 6 hours after the last time.
    static LAST_KINDS: Mutex<Option<Instant>> = Mutex::new(None);
    let long_ago = LAST_KINDS.lock().map(|l| l.is_none_or(|t| t.elapsed() > Duration::from_secs(6 * 3600))).unwrap_or(true);
    if unknown.is_empty() || (unknown.len() < 8 && !long_ago) {
        return;
    }
    if let Ok(mut l) = LAST_KINDS.lock() {
        *l = Some(Instant::now());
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

/// Up next may be put in order now: at most once every 20 minutes (each time songs are added
/// would use a free limit up fast). True marks this time.
pub fn may_order() -> bool {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    let Ok(mut l) = LAST.lock() else { return false };
    if l.is_some_and(|t| t.elapsed() < Duration::from_secs(20 * 60)) {
        return false;
    }
    *l = Some(Instant::now());
    true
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
const PICKS_FOR: u64 = 12 * 3600;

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
    fn the_newest_fitting_model_is_chosen() {
        let ids = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let gemini = ids(&["gemini-2.5-flash", "gemini-3.5-flash-lite", "gemini-3.8-flash", "gemini-3.9-flash-preview", "gemini-3.8-flash-image", "text-embedding-004", "gemini-3.8-pro"]);
        assert_eq!(choose(Provider::Gemini, &gemini).as_deref(), Some("gemini-3.8-flash"), "stable over preview, flash over pro, not for pictures");
        let with_hydrogen = ids(&["gemini-3.8-flash", "gemini-4-hydrogen", "gemini-4-carbon"]);
        assert_eq!(choose(Provider::Gemini, &with_hydrogen).as_deref(), Some("gemini-4-hydrogen"));
        let groq = ids(&["whisper-large-v3", "openai/gpt-oss-20b", "openai/gpt-oss-120b", "meta-llama/llama-prompt-guard-2-86m"]);
        assert_eq!(choose(Provider::Groq, &groq).as_deref(), Some("openai/gpt-oss-120b"));
        assert_eq!(choose(Provider::OpenRouter, &ids(&["meta-llama/llama-3.3-8b:free", "openrouter/free"])).as_deref(), Some("openrouter/free"));
        assert_eq!(choose(Provider::DeepSeek, &ids(&["deepseek-v4-pro", "deepseek-flash", "deepseek-v4-flash"])).as_deref(), Some("deepseek-flash"));
        assert_eq!(choose(Provider::Ollama, &ids(&["qwen3:8b"])).as_deref(), Some("qwen3:8b"));
        assert_eq!(choose(Provider::Gemini, &[]), None);
    }

    #[test]
    fn model_lists_are_read() {
        let gemini: Value = serde_json::from_str(r#"{"object":"list","data":[{"id":"models/gemini-3.8-flash"},{"id":"models/gemini-3.5-flash-lite"}]}"#).unwrap();
        assert_eq!(model_ids(&gemini, Provider::Gemini), ["gemini-3.5-flash-lite", "gemini-3.8-flash"]);
        let router: Value = serde_json::from_str(r#"{"data":[{"id":"x/paid","pricing":{"prompt":"0.000001","completion":"0.000002"}},{"id":"y/free-one","pricing":{"prompt":"0","completion":"0"}},{"id":"z/m:free"},{"id":"openrouter/free"}]}"#).unwrap();
        assert_eq!(model_ids(&router, Provider::OpenRouter), ["openrouter/free", "y/free-one", "z/m:free"]);
        assert!(model_gone(404, "Not found"));
        assert!(model_gone(400, "The model `llama-3.3-70b-versatile` has been decommissioned"));
        assert!(!model_gone(429, "Rate limit reached"));
        assert!(model_busy(503, "This model is currently experiencing high demand. Spikes in demand are usually temporary. Please try again later."));
        assert!(!model_busy(400, "API key not valid"));
        assert!(model_limited(429, "Resource has been exhausted (e.g. check quota)."));
        assert_eq!(limit_wait("You exceeded your current quota. Please retry in 43.2s."), Duration::from_secs_f64(44.2));
        assert_eq!(limit_wait("Quota exceeded for metric: generate_content_free_tier_requests, limit: 250 per day"), Duration::from_secs(6 * 3600));
        assert_eq!(limit_wait("Rate limit reached. Please try again in 2m30s."), Duration::from_secs(121));
        assert!(refuses_extras("Invalid JSON payload received. Unknown name \"reasoning_effort\": Cannot find field."));
        assert!(!refuses_extras("API key not valid. Please pass a valid API key."));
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
        let s = Settings { provider: Provider::Custom, base, model: "test-model".into(), key: Some("sk-test".into()), auto: false };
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
        let s = Settings { provider: Provider::Gemini, base: Provider::Gemini.base().into(), model: String::new(), key: Some(key), auto: true };
        let got = kinds(&s, &[("باسم الكربلائي".into(), vec!["يا حسين".into()]), ("TV Girl".into(), vec!["Lovers Rock".into()])]).await.unwrap();
        println!("{got:?}");
    }
}
