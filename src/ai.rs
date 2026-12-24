//! RyM AI: an AI model the user picks (with their own key) helps RaM points. Built to cost as
//! few questions and words as possible, so a free tier lasts:
//!
//! - **Kinds:** artists nothing local can tell (no telling words, never put in a kind by the user,
//!   no clear kind learned from radios) wait in a queue and go in one question, 20 to 30 at a
//!   time (or after 10 minutes). The answers are kept for good in `ram-points.json`: an artist is
//!   asked once, ever; the user's own word still wins.
//! - **Up next:** the next 10 to 15 songs put in order in one question, after the playing song has
//!   played 25 seconds (not while skipping), and not again until that ordered batch is nearly used.
//! - **AI picks:** a home-page shelf, shown at once from what's kept and asked again (in the
//!   background, when the home page opens) once a day at most.
//! - **Small questions:** numbered lines only (no links, pictures or lengths), answers in one-letter
//!   codes (`{"1":"H"}`) and number lists (`[3,1,2]`), read defensively.
//! - **Limits:** one question every 20 seconds across everything; the light model (Flash-Lite and
//!   the like) for the routine questions; a busy (503) or out-of-limit (429) model gets one other
//!   model after a short wait, and if that fails too every background question stops for 12
//!   minutes (RaM points goes on by itself meanwhile).
//!
//! Every provider here speaks the same "chat completions" API (OpenAI's shape): Gemini (a free
//! tier), Groq (free), OpenRouter (free models), DeepSeek (paid, cheap), Ollama (on this
//! computer), or any address that speaks it. What's sent: song titles and artists only.

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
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
    /// No model picked in the settings: the fitting ones from the provider's own list (a light
    /// one for the routine questions), looked up again every few days and when one is gone.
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
    if !may_send(key.is_some(), &base) {
        return None;
    }
    let auto = c.ai_model.trim().is_empty();
    let model = if auto { auto_model(provider).unwrap_or_else(|| provider.default_model().to_string()) } else { c.ai_model.trim().to_string() };
    Some(Settings { provider, base, model, key, auto })
}

/// Whether asking `address` keeps the key, if there is one, private: https, or this computer itself.
fn may_send(key: bool, address: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(address) else { return !key };
    let host = url.host_str().unwrap_or_default().trim_start_matches('[').trim_end_matches(']');
    !key || url.scheme() == "https" || (url.scheme() == "http" && (host == "localhost" || host.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback())))
}

/// What to tell the user when [`settings`] gives nothing (English, for `i18n::tr`).
/// `can_remove`: this app's key field can also remove the saved key.
pub fn why_not(can_remove: bool) -> &'static str {
    let c = crate::config::Config::load();
    reason(Provider::from_name(&c.ai_provider), &c.ai_base, can_remove)
}

/// A custom server needs no key, so its http address is only held back because a saved key
/// (perhaps another provider's) would go with it.
fn reason(provider: Provider, base: &str, can_remove: bool) -> &'static str {
    match (provider, base.trim()) {
        (Provider::Custom, "") => "Type the server's address first",
        (Provider::Custom, b) if !may_send(true, b) && can_remove => "That http address isn't encrypted: the saved key isn't sent there. Use https, or empty the API key field and press Enter",
        (Provider::Custom, b) if !may_send(true, b) => "That http address isn't encrypted: the saved key isn't sent there. Use https",
        _ => "Pick an AI and paste its key first",
    }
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

// ---------------------------------------------------------------- the model

/// What a question needs: the light model for the routine sorting and ordering, the main one for
/// the picks (which need to know music).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    Light,
    Main,
}

/// The provider's models, kept 10 minutes (trying another model doesn't read the list again).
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

/// The text models of a list (not for pictures, speech, embeddings or moderation), and a picker:
/// the newest of those a test fits, stable ones before previews.
fn picker(ids: &[String]) -> impl Fn(&dyn Fn(&str) -> bool) -> Option<String> + '_ {
    const NOT_FOR_TEXT: [&str; 15] = ["embed", "image", "imagen", "tts", "audio", "live", "whisper", "guard", "vision", "veo", "learnlm", "aqa", "moderation", "transcribe", "speech"];
    move |want: &dyn Fn(&str) -> bool| {
        let fitting: Vec<&String> = ids.iter().filter(|id| {
            let low = id.to_lowercase();
            !NOT_FOR_TEXT.iter().any(|w| low.contains(w)) && want(&low)
        }).collect();
        let stable = |id: &&String| !["preview", "exp", "experimental"].iter().any(|w| id.to_lowercase().contains(w));
        let best = |list: Vec<&String>| list.into_iter().max_by(|a, b| version_of(a).partial_cmp(&version_of(b)).unwrap_or(std::cmp::Ordering::Equal).then_with(|| b.len().cmp(&a.len()))).cloned();
        best(fitting.iter().copied().filter(stable).collect()).or_else(|| best(fitting))
    }
}

/// The main model from the provider's list: a fast general one, the newest of those.
pub fn choose(provider: Provider, ids: &[String]) -> Option<String> {
    let pick = picker(ids);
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
        Provider::OpenRouter => ids.iter().find(|id| id.as_str() == "openrouter/free").cloned()
            .or_else(|| pick(&|id| id.contains("deepseek")))
            .or_else(|| pick(&|id| id.contains("llama") || id.contains("qwen") || id.contains("gemma")))
            .or_else(|| pick(&|_| true)),
        Provider::DeepSeek => ids.iter().find(|id| id.as_str() == "deepseek-flash").cloned()
            .or_else(|| pick(&|id| id.contains("flash")))
            .or_else(|| pick(&|id| id.contains("chat") || id.contains("v4") || id.contains("v3")))
            .or_else(|| pick(&|_| true)),
        Provider::Ollama | Provider::Custom => ids.first().cloned(),
        Provider::Off => None,
    }
}

/// The light model for the routine questions (sorting kinds, ordering Up next): the provider's
/// high-quota small one (Flash-Lite, gpt-oss-20b...), else the main one.
pub fn choose_light(provider: Provider, ids: &[String]) -> Option<String> {
    let pick = picker(ids);
    let light = match provider {
        Provider::Gemini => pick(&|id| id.contains("gemini") && id.contains("flash-lite")),
        Provider::Groq => pick(&|id| id.contains("gpt-oss-20b")).or_else(|| pick(&|id| id.contains("instant") || id.contains("8b"))),
        _ => None,
    };
    light.or_else(|| choose(provider, ids))
}

fn auto_path() -> std::path::PathBuf {
    crate::data_dir().join("ai-model.json")
}

/// Kept this long before the provider's list is read again.
const AUTO_FOR: u64 = 3 * 86_400;

fn auto_kept(provider: Provider, tier: Tier) -> Option<String> {
    let v: Value = serde_json::from_str(&std::fs::read_to_string(auto_path()).ok()?).ok()?;
    // A pick the analysis tested holds for a month; one by name only, 3 days.
    let keep = if v["tested"].as_bool() == Some(true) { 30 * 86_400 } else { AUTO_FOR };
    let fresh = crate::updates::now().saturating_sub(v["at"].as_u64().unwrap_or(0)) < keep;
    let key = if tier == Tier::Light { "light" } else { "model" };
    (fresh && v["provider"].as_str() == Some(provider.name())).then(|| v[key].as_str().map(str::to_string)).flatten().filter(|m| !m.is_empty())
}

/// The main model picked last time for `provider`, while it's fresh (for the settings).
pub fn auto_model(provider: Provider) -> Option<String> {
    auto_kept(provider, Tier::Main)
}

fn forget_auto() {
    let _ = std::fs::remove_file(auto_path());
}

/// The models to try for a question, in order: the picked one (picked by hand: only it), or
/// (automatic) the fitting one for its tier, then the other tier's as the one fallback. Resting
/// models are left out.
async fn chain(s: &Settings, tier: Tier) -> Result<Vec<String>> {
    if !s.auto {
        return Ok(vec![s.model.clone()]);
    }
    let resting = resting_models();
    let kept = (auto_kept(s.provider, Tier::Main), auto_kept(s.provider, Tier::Light));
    let (main, light) = match kept {
        (Some(m), Some(l)) if !resting.contains(&m) && !resting.contains(&l) => (m, l),
        _ => match models_kept(s).await {
            Ok(ids) => {
                let free: Vec<String> = ids.into_iter().filter(|id| !resting.contains(id)).collect();
                let main = choose(s.provider, &free).unwrap_or_else(|| s.model.clone());
                let light = choose_light(s.provider, &free).unwrap_or_else(|| main.clone());
                if resting.is_empty() {
                    let _ = std::fs::write(auto_path(), json!({ "provider": s.provider.name(), "model": main, "light": light, "at": crate::updates::now() }).to_string());
                }
                (main, light)
            }
            Err(e) if s.model.is_empty() => return Err(e),
            Err(_) => (s.model.clone(), s.model.clone()),
        },
    };
    let mut out = if tier == Tier::Light { vec![light, main] } else { vec![main, light] };
    out.dedup();
    out.retain(|m| !m.is_empty());
    if out.is_empty() {
        bail!("{}: no model to use", s.provider.name());
    }
    Ok(out)
}

// ---------------------------------------------------------------- limits

/// Models left alone for a while, until when: busy (10 minutes), out of their free limit (until
/// it comes back, as the provider says), or gone (a day).
static RESTING: Mutex<Vec<(String, Instant)>> = Mutex::new(Vec::new());
const BUSY_FOR: Duration = Duration::from_secs(10 * 60);

fn resting_models() -> Vec<String> {
    let Ok(mut b) = RESTING.lock() else { return Vec::new() };
    b.retain(|(_, until)| Instant::now() < *until);
    b.iter().map(|(m, _)| m.clone()).collect()
}

fn rest(model: &str, for_: Duration) {
    if let Ok(mut b) = RESTING.lock() {
        b.retain(|(m, _)| m != model);
        b.push((model.to_string(), Instant::now() + for_));
    }
}

/// The circuit breaker: after a model and its fallback both failed with 503/429, every
/// background question stops until then (RaM points goes on without the AI).
static BREAKER: Mutex<Option<Instant>> = Mutex::new(None);
const BREAKER_FOR: Duration = Duration::from_secs(12 * 60);

/// How long the AI still rests (the circuit breaker), for the settings.
pub fn resting_for() -> Option<Duration> {
    let until = (*BREAKER.lock().ok()?)?;
    until.checked_duration_since(Instant::now()).filter(|d| !d.is_zero())
}

fn trip_breaker() {
    if let Ok(mut b) = BREAKER.lock() {
        *b = Some(Instant::now() + BREAKER_FOR);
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

/// One question every 20 seconds at most, across every help (the background ones wait their
/// turn; a question asked by hand, the test, doesn't), and so many a day.
const GAP: Duration = Duration::from_secs(20);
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

// ---------------------------------------------------------------- asking

/// A question: what it's for (its model tier), whether it was asked by hand (the test: it skips
/// the 20-second gate and the breaker), and how long its answer may be (tokens).
#[derive(Debug, Clone, Copy)]
pub struct Ask {
    pub tier: Tier,
    pub by_hand: bool,
    pub max_tokens: u32,
}

/// One question: the model's answer as text. A busy (503) or out-of-limit (429) model rests and
/// one other model is asked after a short wait; if that fails too, the breaker trips and every
/// background question stops for a while. A gone model gives way to another (no breaker).
pub async fn chat(s: &Settings, q: Ask, system: &str, user: &str) -> Result<String> {
    if !q.by_hand && let Some(left) = resting_for() {
        bail!("{} ({} min)", crate::i18n::tr("AI resting after errors"), left.as_secs() / 60 + 1);
    }
    let models = chain(s, q.tier).await?;
    let mut last: Option<anyhow::Error> = None;
    let mut overloaded = 0;
    for (i, model) in models.iter().take(2).enumerate() {
        if i > 0 {
            // A short wait before the fallback.
            tokio::time::sleep(Duration::from_millis(2500)).await;
        }
        let cur = Settings { model: model.clone(), ..s.clone() };
        let rest_for = match ask(&cur, q, system, user).await {
            Ok(answer) => {
                if i > 0 {
                    note(format!("{} · {} {}", status(), crate::i18n::iso(&models[0]), crate::i18n::tr("was busy: another model answered")));
                }
                return Ok(answer);
            }
            Err(AskError::Other(e)) => return Err(e),
            Err(AskError::Gone(code, why)) => {
                if !s.auto {
                    return Err(anyhow!("{} {code}: {why}", s.provider.name()));
                }
                forget_auto();
                last = Some(anyhow!("{model}: {why}"));
                Duration::from_secs(24 * 3600)
            }
            Err(AskError::Busy(code, why)) => {
                overloaded += 1;
                last = Some(if code > 0 { anyhow!("{model} {code}: {why}") } else { anyhow!("{model}: {why}") });
                BUSY_FOR
            }
            Err(AskError::Limited(why)) => {
                overloaded += 1;
                last = Some(anyhow!("{model} 429: {why}"));
                limit_wait(&why)
            }
        };
        rest(model, rest_for);
        // Picked by hand: the same model once more (it's the only one).
        if !s.auto && i == 0 {
            tokio::time::sleep(Duration::from_millis(2500)).await;
            return match ask(&cur, q, system, user).await {
                Ok(a) => Ok(a),
                Err(e) => {
                    if !q.by_hand {
                        trip_breaker();
                    }
                    Err(e.into())
                }
            };
        }
    }
    // Both failed busy or out of their limit: the background stops for a while.
    if overloaded >= models.len().min(2) && !q.by_hand {
        trip_breaker();
    }
    Err(last.unwrap_or_else(|| anyhow!("{}: no model to use", s.provider.name())))
}

/// An error from [`ask`].
enum AskError {
    Gone(u16, String),
    Busy(u16, String),
    /// Out of its free limit (the provider's words, with when it comes back).
    Limited(String),
    Other(anyhow::Error),
}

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

impl From<serde_json::Error> for AskError {
    fn from(e: serde_json::Error) -> Self {
        AskError::Other(e.into())
    }
}

/// Providers that refused the extras (thinking, length, JSON mode): asked without them.
static EXTRAS_OFF: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());

/// A 400 about one of the extras.
fn refuses_extras(why: &str) -> bool {
    let w = why.to_lowercase();
    ["reasoning", "response_format", "max_tokens", "json_object", "unknown name", "unrecognized", "not supported", "unsupported"].iter().any(|x| w.contains(x))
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

/// Waits for the 20-second gate (not for a question asked by hand) and counts the day's questions.
async fn gate(by_hand: bool) -> std::result::Result<(), AskError> {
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
        let wait = if by_hand { Duration::ZERO } else { b.last.map_or(Duration::ZERO, |t| GAP.saturating_sub(t.elapsed())) };
        b.last = Some(Instant::now() + wait);
        wait
    };
    if !wait.is_zero() {
        tokio::time::sleep(wait).await;
    }
    Ok(())
}

async fn ask(s: &Settings, q: Ask, system: &str, user: &str) -> std::result::Result<String, AskError> {
    gate(q.by_hand).await?;
    let mut extras = !EXTRAS_OFF.lock().map(|o| o.contains(&s.provider.name())).unwrap_or(false);
    loop {
        // Faster and lighter: little thinking (the questions are simple sorting), a short answer,
        // and JSON only when JSON is asked for. A provider that refuses one of these is asked
        // without them.
        let mut body = json!({
            "model": s.model,
            "temperature": 0.2,
            "messages": [
                { "role": "system", "content": system },
                { "role": "user", "content": user },
            ],
        });
        if extras {
            body["max_tokens"] = json!(q.max_tokens);
            if system.contains("JSON") && system.contains('{') {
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
                // The real reason (a timeout, the connection cut...), handled like a busy model.
                let why = cause_of(&e);
                note(format!("{}: {why}", s.provider.name()));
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
            if extras && code.as_u16() == 400 && refuses_extras(&why) {
                if let Ok(mut o) = EXTRAS_OFF.lock() {
                    o.push(s.provider.name());
                }
                extras = false;
                continue;
            }
            note(format!("{} {}: {why}", s.provider.name(), code.as_u16()));
            if model_limited(code.as_u16(), &why) {
                return Err(AskError::Limited(why));
            }
            if model_busy(code.as_u16(), &why) {
                return Err(AskError::Busy(code.as_u16(), why));
            }
            if model_gone(code.as_u16(), &why) {
                return Err(AskError::Gone(code.as_u16(), why));
            }
            return Err(anyhow!("{} {}: {why}", s.provider.name(), code.as_u16()).into());
        }
        let v: Value = serde_json::from_str(&text)?;
        let answer = v.pointer("/choices/0/message/content").and_then(Value::as_str).ok_or_else(|| AskError::Other(anyhow!("no answer in the reply")))?.to_string();
        note(format!("{} · {} · {:.1} s", s.provider.name(), crate::i18n::iso(&s.model), started.elapsed().as_secs_f32()));
        return Ok(answer);
    }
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

// ---------------------------------------------------------------- describing the taste

const TASTE_SYSTEM: &str = "You describe a music listener's taste to them from what their player learned. Write 3 to 5 short sentences in plain everyday words, speaking to them (you). Say what they like, when they listen to what, and what they skip. Use only the facts given; never invent artists or habits. No lists, no headings.";

const FIX_SYSTEM: &str = "A music player described a listener's taste, and the listener corrects it. From their words, pick the artists they want more of and fewer of, only from the list of known artists, written exactly as listed. Answer only JSON: {\"more\": [\"...\"], \"less\": [\"...\"]}. Empty lists when none fit.";

/// "Describe my taste": what RaM points learned, in a few sentences, in the app's language.
pub async fn describe_taste(s: &Settings) -> Result<String> {
    let lang = if crate::i18n::is_arabic() { "Write in simple Iraqi Arabic." } else { "Write in English." };
    let text = chat(s, Ask { tier: Tier::Main, by_hand: true, max_tokens: 350 }, &format!("{TASTE_SYSTEM} {lang}"), &crate::ram_points::taste_facts()).await?;
    Ok(text.trim().to_string())
}

/// The artists for more and fewer suggestions in `answer` (see [`FIX_SYSTEM`]).
pub fn parse_taste_fix(answer: &str) -> (Vec<String>, Vec<String>) {
    let v = json_in(answer).unwrap_or_default();
    let list = |k: &str| v[k].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).take(20).collect()).unwrap_or_default();
    (list("more"), list("less"))
}

/// "Correct it": the user's words about their taste, turned into more or fewer of known
/// artists (one question); returns what changed, in a line.
pub async fn fix_taste(s: &Settings, words: &str) -> Result<String> {
    let user = format!("{}

The listener says: {words}", crate::ram_points::taste_facts());
    let answer = chat(s, Ask { tier: Tier::Light, by_hand: true, max_tokens: 200 }, FIX_SYSTEM, &user).await?;
    let (more, less) = parse_taste_fix(&answer);
    let (more, less) = crate::ram_points::apply_taste_fix(&more, &less);
    use crate::i18n::tr;
    Ok(match (more.is_empty(), less.is_empty()) {
        (true, true) => tr("No known artist in that: try their names").to_string(),
        _ => [(tr("More of"), more), (tr("Less of"), less)].into_iter().filter(|(_, v)| !v.is_empty()).map(|(w, v)| format!("{w}: {}", v.join(", "))).collect::<Vec<_>>().join(" · "),
    })
}

// ---------------------------------------------------------------- finding the best model

/// How costly a model likely is, from its name (the providers don't list prices): 1 small and
/// cheap (Lite, Mini, 8B...), 2 the usual, 3 big (Pro, large, reasoning ones).
pub fn price_rank(id: &str) -> u8 {
    // "gemini" holds "mini": the provider's name doesn't count.
    let low = id.to_lowercase().replace("gemini", "");
    let has = |words: &[&str]| words.iter().any(|w| low.contains(w));
    if has(&["pro", "large", "opus", "405b", "235b", "reasoner", "-r1", "thinking", "ultra", "-max"]) {
        3
    } else if has(&["lite", "nano", "mini", "small", "haiku", "instant", "1b", "3b", "7b", "8b", "9b", "12b", "20b", "gemma"]) {
        1
    } else {
        2
    }
}

/// One model tried on RyM's own questions: did it order Up next right, how many of 4 artists'
/// kinds and 3 songs' singers it knew, and how long it took.
#[derive(Debug, Clone)]
pub struct Trial {
    pub model: String,
    pub rank: u8,
    pub orders: bool,
    pub kinds: usize,
    pub knows: usize,
    pub ms: u128,
    pub error: Option<String>,
}

impl Trial {
    /// Good for the routine questions (ordering Up next, sorting kinds).
    pub fn light_ok(&self) -> bool {
        self.error.is_none() && self.orders && self.kinds >= 3
    }
    /// Good for the picks too (they need to know music).
    pub fn main_ok(&self) -> bool {
        // 3 of 4 kinds: a nasheed singer with pop songs is fairly called either.
        self.error.is_none() && self.orders && self.kinds >= 3 && self.knows == 3
    }
}

/// The models to try: the text ones, cheapest first (newest first within a price), at most 6.
pub fn trial_order(ids: &[String]) -> Vec<String> {
    const NOT_FOR_TEXT: [&str; 18] = ["embed", "image", "imagen", "tts", "audio", "live", "whisper", "guard", "vision", "veo", "learnlm", "aqa", "moderation", "transcribe", "speech", "preview", "exp", "experimental"];
    let mut out: Vec<&String> = ids.iter().filter(|id| !NOT_FOR_TEXT.iter().any(|w| id.to_lowercase().contains(w))).collect();
    out.sort_by(|a, b| price_rank(a).cmp(&price_rank(b)).then(version_of(b).partial_cmp(&version_of(a)).unwrap_or(std::cmp::Ordering::Equal)));
    out.into_iter().take(6).cloned().collect()
}

/// The cheapest models that pass (then the fastest): (main, light).
pub fn best_of(trials: &[Trial]) -> (Option<String>, Option<String>) {
    let pick = |ok: &dyn Fn(&Trial) -> bool| trials.iter().filter(|t| ok(t)).min_by_key(|t| (t.rank, t.ms)).map(|t| t.model.clone());
    let light = pick(&Trial::light_ok);
    (pick(&Trial::main_ok).or_else(|| light.clone()), light)
}

fn trial_track(id: &str, title: &str, artist: &str) -> Track {
    Track { video_id: id.into(), title: title.into(), artist: artist.into(), album: String::new(), duration: String::new(), thumb: None, album_id: None, artist_id: None, link: None }
}

/// Up next for a slow Arabic song: the three Arabic love songs fit (2, 4, 6); the metal song
/// and the Quran recitation (1, 3) don't, and the same singer (5) mustn't come right after.
fn order_ok(answer: &str, candidates: &[Track]) -> bool {
    let ids = parse_order(answer, candidates);
    let fits = ["b", "d", "f"];
    ids.len() >= 3 && fits.contains(&ids[0].as_str()) && ids.iter().take(3).all(|id| id != "a" && id != "c")
}

/// Tries each model on RyM's own questions (by hand: about 3 questions a model, 6 models at
/// most) and keeps the cheapest that answer right for automatic use.
pub async fn analyze(s: &Settings) -> Result<Vec<Trial>> {
    let ids = models(s).await?;
    let now = trial_track("p", "Ana Wa Laila", "Kadim Al Sahir");
    let candidates = [
        trial_track("a", "Enter Sandman", "Metallica"),
        trial_track("b", "Kalimat", "Majida El Roumi"),
        trial_track("c", "Surah Al-Kahf", "Mishary Rashid Alafasy"),
        trial_track("d", "Ahwak", "Abdel Halim Hafez"),
        trial_track("e", "Zidini Ishqan", "Kadim Al Sahir"),
        trial_track("f", "Kifak Inta", "Fairuz"),
    ];
    let list: Vec<String> = candidates.iter().enumerate().map(|(i, t)| format!("{}: {}", i + 1, line(t))).collect();
    let order_q = format!("Playing: {}\nRecent: \nCandidates:\n{}", line(&now), list.join("\n"));
    let artists: Vec<(String, Vec<String>)> = [("Basim Karbalaei", "Ya Hussain"), ("Mishary Rashid Alafasy", "Surah Yasin"), ("Coldplay", "Yellow"), ("Maher Zain", "Insha Allah")]
        .iter().map(|(a, t)| (a.to_string(), vec![t.to_string()])).collect();
    let want = [Kind::Husseini, Kind::Quran, Kind::Songs, Kind::Nasheed];
    let mut trials = Vec::new();
    for model in trial_order(&ids) {
        let cur = Settings { model: model.clone(), ..s.clone() };
        let started = Instant::now();
        let q = |max_tokens| Ask { tier: Tier::Light, by_hand: true, max_tokens };
        let mut t = Trial { rank: price_rank(&model), model, orders: false, kinds: 0, knows: 0, ms: 0, error: None };
        match ask(&cur, q(80), ORDER_SYSTEM, &order_q).await {
            Ok(a) => t.orders = order_ok(&a, &candidates),
            Err(e) => t.error = Some(anyhow::Error::from(e).to_string()),
        }
        if t.error.is_none() {
            match ask(&cur, q(80), KINDS_SYSTEM, &kinds_lines(&artists)).await {
                Ok(a) => {
                    let got = parse_kinds(&a, &artists);
                    t.kinds = artists.iter().zip(want).filter(|((name, _), k)| got.get(name) == Some(k)).count();
                }
                Err(e) => t.error = Some(anyhow::Error::from(e).to_string()),
            }
        }
        if t.error.is_none() {
            match ask(&cur, q(60), "You answer in plain text, one line per song: number: singer.", "Who sings these songs?\n1: Ahwak\n2: Kifak Inta\n3: Yellow").await {
                Ok(a) => {
                    let low = a.to_lowercase();
                    t.knows = [["halim", "حليم"], ["fairuz", "فيروز"], ["coldplay", "كولدبلاي"]].iter().filter(|names| names.iter().any(|n| low.contains(n))).count();
                }
                Err(e) => t.error = Some(anyhow::Error::from(e).to_string()),
            }
        }
        t.ms = started.elapsed().as_millis();
        trials.push(t);
    }
    if let (Some(main), Some(light)) = best_of(&trials) {
        let _ = std::fs::write(auto_path(), json!({ "provider": s.provider.name(), "model": main, "light": light, "at": crate::updates::now(), "tested": true }).to_string());
    }
    Ok(trials)
}

/// The analysis in one line for the settings: what was picked, and how each model did.
pub fn analysis_text(trials: &[Trial]) -> String {
    let t = crate::i18n::tr;
    let (main, light) = best_of(trials);
    let head = match (&main, &light) {
        (Some(m), Some(l)) if m == l => format!("{}: {m}", t("Picked")),
        (Some(m), Some(l)) => format!("{}: {m} · {}: {l}", t("Picked"), t("light")),
        _ => t("No model answered right").to_string(),
    };
    let each: Vec<String> = trials.iter().map(|x| match &x.error {
        Some(e) => format!("{} ✗ {}", x.model, e.chars().take(40).collect::<String>()),
        None => format!("{} {}{}/4 {}/3 {:.1}s", x.model, if x.orders { "✓" } else { "✗" }, x.kinds, x.knows, x.ms as f64 / 1000.0),
    }).collect();
    format!("{head} — {}", each.join(" · "))
}

/// A short question that shows the key and the model work (asked by hand).
pub async fn test(s: &Settings) -> Result<String> {
    let a = chat(s, Ask { tier: Tier::Light, by_hand: true, max_tokens: 20 }, "You answer in one short line.", "Say: RyM is connected.").await?;
    Ok(a.lines().next().unwrap_or_default().chars().take(80).collect())
}

/// One question of each help at a time: a second one while it runs is dropped.
struct Running(&'static AtomicBool);

impl Running {
    fn start(flag: &'static AtomicBool) -> Option<Running> {
        flag.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire).is_ok().then_some(Running(flag))
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

// ---------------------------------------------------------------- kinds

const KINDS_SYSTEM: &str = "Classify each music artist by audio kind. Codes: S=songs/music (any genre or language), \
H=Husseini (Shia latmiyat, radood, Muharram/Ashura poems), Q=Quran recitation, N=Islamic nasheed (not Husseini), \
T=talk (podcast, lecture, sermon). Lines are \"n: artist | sample titles\". Reply in plain text only, one line \
per artist as number:code, e.g.\n1:H\n2:S\n? if unsure. No JSON, quotes or explanations.";

/// A kind from its one-letter code (or its word, for a model that writes it out).
pub fn kind_of_code(w: &str) -> Option<Kind> {
    match w.trim().to_lowercase().as_str() {
        "s" | "songs" | "song" | "music" => Some(Kind::Songs),
        "h" | "husseini" | "hussaini" | "husaini" | "latmiya" | "latmiyat" => Some(Kind::Husseini),
        "q" | "quran" | "qur'an" | "koran" => Some(Kind::Quran),
        "n" | "nasheed" | "nasheeds" => Some(Kind::Nasheed),
        "t" | "talk" | "talks" | "podcast" => Some(Kind::Talk),
        _ => None,
    }
}

/// The question's lines: "1: artist | title; title" (nothing else: no links, pictures, lengths).
pub fn kinds_lines(artists: &[(String, Vec<String>)]) -> String {
    artists
        .iter()
        .enumerate()
        .map(|(i, (a, titles))| {
            let t: Vec<String> = titles.iter().take(2).map(|t| t.chars().take(60).collect()).collect();
            if t.is_empty() { format!("{}: {a}", i + 1) } else { format!("{}: {a} | {}", i + 1, t.join("; ")) }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Every `number:word` pair in a text, in order ("1:H", "2: S", "\"3\":\"Q\"", "4 = talk"),
/// whatever is around them: other words, code fences, JSON's quotes and braces.
fn number_words(text: &str) -> Vec<(usize, String)> {
    let c: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < c.len() {
        // A number that starts here (not the end of a word or a longer number).
        if !c[i].is_ascii_digit() || (i > 0 && c[i - 1].is_alphanumeric()) {
            i += 1;
            continue;
        }
        let start = i;
        while i < c.len() && c[i].is_ascii_digit() {
            i += 1;
        }
        let n: usize = c[start..i].iter().collect::<String>().parse().unwrap_or(0);
        let mut j = i;
        while j < c.len() && matches!(c[j], ' ' | '"' | '\'') {
            j += 1;
        }
        if j >= c.len() || !matches!(c[j], ':' | '=' | '-' | ')' | '.') {
            continue;
        }
        j += 1;
        while j < c.len() && matches!(c[j], ' ' | '"' | '\'' | '*') {
            j += 1;
        }
        let word = j;
        while j < c.len() && (c[j].is_alphabetic() || c[j] == '\'' || c[j] == '?') {
            j += 1;
        }
        if j > word {
            out.push((n, c[word..j].iter().collect()));
            i = j;
        }
    }
    out
}

/// The model's kind for each artist (as written in `artists`), from its `1:H` lines; an artist
/// is left out when it can't tell, and anything else in the answer is passed over.
pub fn parse_kinds(answer: &str, artists: &[(String, Vec<String>)]) -> HashMap<String, Kind> {
    number_words(answer)
        .into_iter()
        .filter_map(|(n, code)| Some((artists.get(n.checked_sub(1)?)?.0.clone(), kind_of_code(&code)?)))
        .collect()
}

/// Asks the kind of up to 30 artists at once.
pub async fn kinds(s: &Settings, artists: &[(String, Vec<String>)]) -> Result<HashMap<String, Kind>> {
    let batch = &artists[..artists.len().min(30)];
    let answer = chat(s, Ask { tier: Tier::Light, by_hand: false, max_tokens: (batch.len() * 10 + 40) as u32 }, KINDS_SYSTEM, &kinds_lines(batch)).await?;
    Ok(parse_kinds(&answer, batch))
}

/// Artists waiting to be asked about (artist, titles), and since when the oldest waits.
/// An artist and a few of their titles.
type Artist = (String, Vec<String>);
static PENDING: Mutex<(Vec<Artist>, Option<Instant>)> = Mutex::new((Vec::new(), None));
static KINDS_RUNNING: AtomicBool = AtomicBool::new(false);
/// How many artists make a question, and how long a smaller queue waits before it goes anyway.
const KINDS_BATCH: usize = 20;
const KINDS_WINDOW: Duration = Duration::from_secs(10 * 60);

/// The artists of `tracks` nothing local can tell join the queue; it goes as one question when
/// 20 wait or the oldest has waited 10 minutes (in the background; nothing when the AI or this
/// help is off). The answers are kept for good.
pub async fn learn_kinds(tracks: Vec<Track>) {
    if !wants("kinds") {
        return;
    }
    let Some(s) = settings() else { return };
    let fresh = tokio::task::spawn_blocking(move || crate::ram_points::unknown_for_ai(&tracks, 60)).await.unwrap_or_default();
    let batch = {
        let Ok(mut p) = PENDING.lock() else { return };
        for (a, titles) in fresh {
            if !p.0.iter().any(|(b, _)| b.eq_ignore_ascii_case(&a)) && p.0.len() < 120 {
                p.0.push((a, titles));
            }
        }
        if p.0.is_empty() {
            return;
        }
        let since = *p.1.get_or_insert_with(Instant::now);
        if p.0.len() < KINDS_BATCH && since.elapsed() < KINDS_WINDOW {
            return;
        }
        let take = p.0.len().min(30);
        let batch: Vec<(String, Vec<String>)> = p.0.drain(..take).collect();
        p.1 = (!p.0.is_empty()).then(Instant::now);
        batch
    };
    let Some(_running) = Running::start(&KINDS_RUNNING) else {
        // One is on its way: these wait for the next.
        if let Ok(mut p) = PENDING.lock() {
            p.0.extend(batch);
        }
        return;
    };
    match kinds(&s, &batch).await {
        Ok(found) => {
            let asked: Vec<String> = batch.iter().map(|(a, _)| a.clone()).collect();
            let _ = tokio::task::spawn_blocking(move || crate::ram_points::learn_ai_kinds(&asked, &found)).await;
        }
        // Not answered (busy, resting): back in the queue for later.
        Err(_) => {
            if let Ok(mut p) = PENDING.lock() {
                p.0.extend(batch);
                p.1.get_or_insert_with(Instant::now);
            }
        }
    }
}

// ---------------------------------------------------------------- up next

const ORDER_SYSTEM: &str = "Order the candidate songs to follow the playing song: same mood and language first, \
smooth flow, never the same artist twice in a row, nothing played lately, leave out songs that don't fit. \
Reply in plain text only: one line of candidate numbers, best first, comma-separated, at most 15, e.g. \
3,1,5,2,4. No JSON or explanations.";

fn line(t: &Track) -> String {
    let title: String = t.title.chars().take(60).collect();
    let artist: String = t.artist.split([',', '&', '·']).next().unwrap_or(&t.artist).trim().chars().take(40).collect();
    format!("{title} — {artist}")
}

/// How many coming songs one question orders.
pub const ORDER_BATCH: usize = 15;

/// The ids in the model's order, from its line of candidate numbers ("3,1,5"): the line that
/// holds only numbers (commas, spaces, brackets around them are fine), else every number in the
/// answer. Only candidates given, each once.
pub fn parse_order(answer: &str, candidates: &[Track]) -> Vec<String> {
    let only_numbers = answer.lines().find(|l| l.chars().any(|c| c.is_ascii_digit()) && l.chars().all(|c| c.is_ascii_digit() || " ,;[]().\"".contains(c)));
    let mut seen = std::collections::HashSet::new();
    only_numbers
        .unwrap_or(answer)
        .split(|c: char| !c.is_ascii_digit())
        .filter_map(|w| w.parse::<usize>().ok())
        .filter_map(|n| candidates.get(n.checked_sub(1)?))
        .map(|t| t.video_id.clone())
        .filter(|id| seen.insert(id.clone()))
        .collect()
}

static ORDER_RUNNING: AtomicBool = AtomicBool::new(false);

/// The coming songs in the model's order: `candidates` (the next ones, at most 15), for `now`
/// playing after `recent` (the latest first). One at a time.
pub async fn order(s: &Settings, now: &Track, recent: &[Track], candidates: &[Track]) -> Result<Vec<String>> {
    let Some(_running) = Running::start(&ORDER_RUNNING) else { bail!("already asking") };
    let candidates = &candidates[..candidates.len().min(ORDER_BATCH)];
    let recent: Vec<String> = recent.iter().take(8).map(line).collect();
    let list: Vec<String> = candidates.iter().enumerate().map(|(i, t)| format!("{}: {}", i + 1, line(t))).collect();
    let user = format!("Playing: {}\nRecent: {}\nCandidates:\n{}", line(now), recent.join("; "), list.join("\n"));
    let answer = chat(s, Ask { tier: Tier::Light, by_hand: false, max_tokens: 80 }, ORDER_SYSTEM, &user).await?;
    let ids = parse_order(&answer, candidates);
    // Songs the AI put in order count as its suggestions (their ends tell how well it does).
    crate::outcomes::suggested(ids.iter().map(String::as_str), crate::outcomes::AI);
    Ok(ids)
}

// ---------------------------------------------------------------- AI picks

const PICKS_SYSTEM: &str = "Suggest 12 real songs this listener would love but hasn't played: some lesser-known songs \
by artists they like, most by close artists. Keep their language mix and the kinds they hear (Husseini or Quran too, \
in their share). Reply JSON only: [[\"title\",\"artist\"],...].";

/// (title, artist) pairs from the model's answer: `[["t","a"]]`, or `{"songs":[{"title","artist"}]}`.
pub fn parse_picks(answer: &str) -> Vec<(String, String)> {
    let list = match json_in(answer) {
        Some(Value::Object(m)) => m.get("songs").or_else(|| m.values().find(|v| v.is_array())).cloned().unwrap_or(Value::Null),
        Some(v @ Value::Array(_)) => v,
        _ => Value::Null,
    };
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| {
            let (title, artist) = match s {
                Value::Array(pair) => (pair.first()?.as_str()?, pair.get(1)?.as_str()?),
                Value::Object(_) => (s.get("title")?.as_str()?, s.get("artist")?.as_str()?),
                _ => return None,
            };
            let (title, artist) = (title.trim().to_string(), artist.trim().to_string());
            (!title.is_empty() && title.len() < 200 && artist.len() < 120).then_some((title, artist))
        })
        .take(16)
        .collect()
}

fn picks_path() -> std::path::PathBuf {
    crate::data_dir().join("ai-picks.json")
}

/// How long a shelf of picks is kept before the model is asked again (when the home page opens).
const PICKS_FOR: u64 = 24 * 3600;
static PICKS_RUNNING: AtomicBool = AtomicBool::new(false);

/// The "AI picks" shelf, shown at once from what's kept. When it's a day old (or missing) the
/// model is asked in the background (the home page is open: this is asked by its refresh) and
/// the new shelf shows the next time. Empty when the AI or this help is off.
pub async fn picks(api: crate::api::Api) -> Vec<Track> {
    if !wants("picks") {
        return Vec::new();
    }
    let Some(s) = settings() else { return Vec::new() };
    let kept = std::fs::read_to_string(picks_path()).ok().and_then(|t| serde_json::from_str::<(u64, Vec<Track>)>(&t).ok());
    let stale = kept.as_ref().is_none_or(|(at, list)| list.is_empty() || crate::updates::now().saturating_sub(*at) >= PICKS_FOR);
    if stale && resting_for().is_none() && let Some(running) = Running::start(&PICKS_RUNNING) {
        tokio::spawn(async move {
            let _running = running;
            refresh_picks(&s, api).await;
        });
    }
    kept.map(|(_, list)| list).unwrap_or_default()
}

async fn refresh_picks(s: &Settings, api: crate::api::Api) {
    let recent = crate::recent::tracks();
    let favourites = crate::recent::favourites(20);
    let user = format!(
        "Likes: {}\nRecent: {}",
        favourites.iter().map(line).collect::<Vec<_>>().join("; "),
        recent.iter().take(15).map(line).collect::<Vec<_>>().join("; ")
    );
    let Ok(answer) = chat(s, Ask { tier: Tier::Main, by_hand: false, max_tokens: 600 }, PICKS_SYSTEM, &user).await else { return };
    let wanted = parse_picks(&answer);
    let played: std::collections::HashSet<String> = recent.iter().chain(favourites.iter()).map(|t| t.video_id.clone()).collect();
    // Each found on YouTube Music (no AI), a few at a time, in the model's order.
    let mut found: Vec<Track> = Vec::new();
    for chunk in wanted.chunks(4) {
        let mut asks = tokio::task::JoinSet::new();
        for (i, (title, artist)) in chunk.iter().enumerate() {
            let api = api.clone();
            let q = format!("{title} {artist}");
            asks.spawn(async move { (i, api.search(q).await.ok().and_then(|r| r.into_iter().find(|t| t.link.is_none() && crate::is_youtube(&t.video_id)))) });
        }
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
        let _ = std::fs::write(picks_path(), serde_json::to_string(&(crate::updates::now(), &found)).unwrap_or_default());
    }
}

/// Forgets the kept picks (the next home page asks again).
pub fn forget_picks() {
    let _ = std::fs::remove_file(picks_path());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_only_travels_encrypted_or_stays_on_this_computer() {
        for safe in ["https://api.example.com/v1", "http://localhost:1234/v1", "http://127.0.0.1:11434", "http://[::1]:8080/v1"] {
            assert!(may_send(true, safe), "{safe}");
        }
        for open in ["http://192.168.1.5:1234/v1", "http://localhost.evil.com", "http://127.0.0.1.evil.com", "http://localhost:1@evil.com", "localhost:1234", "ftp://example.com", ""] {
            assert!(!may_send(true, open), "{open}");
        }
        assert!(may_send(false, "http://192.168.1.5:1234/v1"), "no key, nothing to give away");
    }

    #[test]
    fn the_reason_names_what_is_missing_and_what_this_app_can_do() {
        assert_eq!(reason(Provider::Custom, "  ", true), "Type the server's address first");
        assert!(reason(Provider::Custom, "http://192.168.1.5/v1", true).ends_with("press Enter"));
        assert!(reason(Provider::Custom, "http://192.168.1.5/v1", false).ends_with("Use https"));
        assert_eq!(reason(Provider::Custom, "https://a.com/v1", true), "Pick an AI and paste its key first");
        assert_eq!(reason(Provider::Gemini, "", true), "Pick an AI and paste its key first");
    }

    #[test]
    fn a_taste_fix_reads_the_artists_from_the_answer() {
        let (more, less) = parse_taste_fix("Sure: {\"more\": [\"Kadim Al Sahir\"], \"less\": [\"Metallica\", 3]}");
        assert_eq!(more, vec!["Kadim Al Sahir"]);
        assert_eq!(less, vec!["Metallica"]);
        assert_eq!(parse_taste_fix("no idea"), (vec![], vec![]));
    }

    #[test]
    fn the_cheapest_model_that_answers_right_is_picked() {
        let ids: Vec<String> = ["gemini-3-pro", "gemini-3-flash", "gemini-3-flash-lite", "text-embedding-4", "gemini-3-flash-preview"].iter().map(|s| s.to_string()).collect();
        assert_eq!(trial_order(&ids), vec!["gemini-3-flash-lite", "gemini-3-flash", "gemini-3-pro"]);
        let trial = |m: &str, orders, kinds, knows, ms| Trial { model: m.into(), rank: price_rank(m), orders, kinds, knows, ms, error: None };
        // Lite orders and sorts well but doesn't know the singers: light only; Flash knows: main.
        let trials = [trial("gemini-3-flash-lite", true, 3, 1, 900), trial("gemini-3-flash", true, 4, 3, 1500), trial("gemini-3-pro", true, 4, 3, 4000)];
        assert_eq!(best_of(&trials), (Some("gemini-3-flash".into()), Some("gemini-3-flash-lite".into())));
        // Nothing right: nothing picked.
        assert_eq!(best_of(&[trial("x-mini", false, 4, 3, 100)]), (None, None));
    }

    #[test]
    fn up_next_is_right_when_the_fitting_songs_lead() {
        let c: Vec<Track> = ["a", "b", "c", "d", "e", "f"].iter().map(|id| trial_track(id, id, id)).collect();
        assert!(order_ok("2,4,6,5", &c));
        assert!(!order_ok("1,2,4", &c));
        assert!(!order_ok("5,2,4", &c));
        assert!(!order_ok("2,3,4", &c));
    }

    fn t(id: &str, title: &str, artist: &str) -> Track {
        Track { video_id: id.into(), title: title.into(), artist: artist.into(), album: String::new(), duration: String::new(), thumb: None, album_id: None, artist_id: None, link: None }
    }

    fn ids(l: &[&str]) -> Vec<String> {
        l.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn json_is_found_in_any_answer() {
        assert_eq!(json_in("{\"a\":1}").unwrap()["a"], 1);
        assert_eq!(json_in("Sure!\n```json\n{\"a\": 2}\n```\nEnjoy.").unwrap()["a"], 2);
        assert!(json_in("[1,2]").unwrap().is_array());
        assert!(json_in("no json here").is_none());
    }

    #[test]
    fn kinds_go_as_numbered_lines_and_come_back_as_codes() {
        let asked = vec![("Basim Karbalaei".to_string(), vec!["Ya Hussain".to_string()]), ("TV Girl".to_string(), vec![]), ("Mishary".to_string(), vec![])];
        assert_eq!(kinds_lines(&asked), "1: Basim Karbalaei | Ya Hussain\n2: TV Girl\n3: Mishary");
        let got = parse_kinds("1:H\n2: S\n3:?\n9:Q", &asked);
        assert_eq!(got.get("Basim Karbalaei"), Some(&Kind::Husseini));
        assert_eq!(got.get("TV Girl"), Some(&Kind::Songs));
        assert_eq!(got.len(), 2, "unsure and out-of-range numbers are left out");
        // Stray words, fences, one line, JSON, or the words written out: the pairs are still read.
        let got = parse_kinds("Sure! Here you go:\n```\n1:H, 2:S\n3: quran\n```\nHope that helps.", &asked);
        assert_eq!(got.len(), 3);
        assert_eq!(got.get("Mishary"), Some(&Kind::Quran));
        assert_eq!(parse_kinds("{\"1\":\"H\",\"2\":\"S\"}", &asked).len(), 2);
        assert!(parse_kinds("I can't tell these 3 artists apart.", &asked).is_empty());
        assert!(parse_kinds("1: Basim Karbalaei | Ya Hussain", &asked).is_empty(), "the question echoed back is no answer");
    }

    #[test]
    fn the_order_comes_back_as_numbers() {
        let c = vec![t("aaaaaaaaaaa", "A", "x"), t("bbbbbbbbbbb", "B", "y"), t("ccccccccccc", "C", "z")];
        assert_eq!(parse_order("3,9,1,3", &c), ["ccccccccccc", "aaaaaaaaaaa"], "out of range and repeats left out");
        assert_eq!(parse_order("Here are the 3 best:\n2, 3, 1\nEnjoy!", &c), ["bbbbbbbbbbb", "ccccccccccc", "aaaaaaaaaaa"], "the line of numbers, not the words' numbers");
        assert_eq!(parse_order("```\n[2,1]\n```", &c), ["bbbbbbbbbbb", "aaaaaaaaaaa"]);
        assert_eq!(parse_order("Order: 3 then 2", &c), ["ccccccccccc", "bbbbbbbbbbb"]);
        assert!(parse_order("oops", &c).is_empty());
    }

    #[test]
    fn picks_are_read() {
        let got = parse_picks("[[\"Lovers Rock\",\"TV Girl\"],[\"\",\"x\"],[\"only one\"]]");
        assert_eq!(got, [("Lovers Rock".to_string(), "TV Girl".to_string())]);
        let old = parse_picks("{\"songs\": [{\"title\": \"Lovers Rock\", \"artist\": \"TV Girl\"}]}");
        assert_eq!(old.len(), 1);
    }

    #[test]
    fn the_light_and_main_models_are_chosen() {
        let gemini = ids(&["gemini-2.5-flash", "gemini-3.5-flash-lite", "gemini-3.8-flash", "gemini-3.9-flash-preview", "gemini-3.8-flash-image", "text-embedding-004", "gemini-3.8-pro"]);
        assert_eq!(choose(Provider::Gemini, &gemini).as_deref(), Some("gemini-3.8-flash"), "stable over preview, flash over pro, not for pictures");
        assert_eq!(choose_light(Provider::Gemini, &gemini).as_deref(), Some("gemini-3.5-flash-lite"));
        assert_eq!(choose(Provider::Gemini, &ids(&["gemini-3.8-flash", "gemini-4-hydrogen"])).as_deref(), Some("gemini-4-hydrogen"));
        let groq = ids(&["whisper-large-v3", "openai/gpt-oss-20b", "openai/gpt-oss-120b", "meta-llama/llama-prompt-guard-2-86m"]);
        assert_eq!(choose(Provider::Groq, &groq).as_deref(), Some("openai/gpt-oss-120b"));
        assert_eq!(choose_light(Provider::Groq, &groq).as_deref(), Some("openai/gpt-oss-20b"));
        assert_eq!(choose(Provider::OpenRouter, &ids(&["meta-llama/llama-3.3-8b:free", "openrouter/free"])).as_deref(), Some("openrouter/free"));
        assert_eq!(choose(Provider::DeepSeek, &ids(&["deepseek-v4-pro", "deepseek-flash"])).as_deref(), Some("deepseek-flash"));
        assert_eq!(choose_light(Provider::DeepSeek, &ids(&["deepseek-flash"])).as_deref(), Some("deepseek-flash"), "no light one: the main one");
        assert_eq!(choose(Provider::Ollama, &ids(&["qwen3:8b"])).as_deref(), Some("qwen3:8b"));
        assert_eq!(choose(Provider::Gemini, &[]), None);
    }

    #[test]
    fn model_lists_and_errors_are_read() {
        let gemini: Value = serde_json::from_str(r#"{"object":"list","data":[{"id":"models/gemini-3.8-flash"},{"id":"models/gemini-3.5-flash-lite"}]}"#).unwrap();
        assert_eq!(model_ids(&gemini, Provider::Gemini), ["gemini-3.5-flash-lite", "gemini-3.8-flash"]);
        let router: Value = serde_json::from_str(r#"{"data":[{"id":"x/paid","pricing":{"prompt":"0.000001","completion":"0.000002"}},{"id":"y/free-one","pricing":{"prompt":"0","completion":"0"}},{"id":"z/m:free"},{"id":"openrouter/free"}]}"#).unwrap();
        assert_eq!(model_ids(&router, Provider::OpenRouter), ["openrouter/free", "y/free-one", "z/m:free"]);
        assert!(model_gone(400, "The model `llama-3.3-70b-versatile` has been decommissioned"));
        assert!(model_busy(503, "This model is currently experiencing high demand. Please try again later."));
        assert!(!model_busy(400, "API key not valid"));
        assert!(model_limited(429, "Resource has been exhausted (e.g. check quota)."));
        assert_eq!(limit_wait("You exceeded your current quota. Please retry in 43.2s."), Duration::from_secs_f64(44.2));
        assert_eq!(limit_wait("Quota exceeded for metric: generate_content_free_tier_requests, limit: 250 per day"), Duration::from_secs(6 * 3600));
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

    #[test]
    fn one_question_of_a_kind_at_a_time() {
        static FLAG: AtomicBool = AtomicBool::new(false);
        let first = Running::start(&FLAG);
        assert!(first.is_some());
        assert!(Running::start(&FLAG).is_none(), "a second one is dropped while the first runs");
        drop(first);
        assert!(Running::start(&FLAG).is_some());
    }

    /// Against a chat-completions server at RYM_AI_BASE (a fake one on this computer will do).
    #[tokio::test]
    #[ignore]
    async fn through_a_server() {
        let Ok(base) = std::env::var("RYM_AI_BASE") else { return };
        let s = Settings { provider: Provider::Custom, base, model: "test-model".into(), key: Some("sk-test".into()), auto: false };
        assert_eq!(test(&s).await.unwrap(), "RyM is connected.");
    }
}
