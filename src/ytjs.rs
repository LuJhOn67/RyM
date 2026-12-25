//! YouTube's player script: the signature (`s`) and throttling (`n`) puzzles that the TV and web
//! clients' links need solved before they play, and the script's date (`signatureTimestamp`) that
//! those clients send with their request.
//!
//! The puzzles are solved by yt-dlp's own solver (github.com/yt-dlp/ejs, Unlicense; its bundled
//! parsers are ISC and MIT, see `assets/ejs/LICENSE`) run in QuickJS built into RyM, or in Node.js
//! when the setting says so (the same answers, a little quicker); each stands in when the other fails.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};

const LIB: &str = include_str!("../assets/ejs/lib.min.js");
const CORE: &str = include_str!("../assets/ejs/core.min.js");

/// The player script's id is looked up again after this long (YouTube changes it now and then).
const PLAYER_FOR: Duration = Duration::from_secs(6 * 3600);

fn http() -> &'static reqwest::Client {
    static C: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    C.get_or_init(|| reqwest::Client::builder().timeout(Duration::from_secs(20)).build().expect("http client"))
}

static NODE_FIRST: AtomicBool = AtomicBool::new(false);
/// The engine that last solved puzzles, and how long it took.
static LAST: Mutex<Option<(&str, Duration)>> = Mutex::new(None);
const BUILT_IN: &str = "Built-in";

/// The "JavaScript engine" setting: Node.js first instead of the built-in one. The settings hand
/// it over as they're read and saved.
pub fn prefer_node(on: bool) {
    NODE_FIRST.store(on, Ordering::Relaxed);
}

/// Which engine solved last ("Built-in" or "Node.js") and how long it took, for the settings.
pub fn last_run() -> Option<(&'static str, Duration)> {
    LAST.lock().ok().and_then(|l| *l)
}

/// Node.js, when it's installed (on the PATH or in its usual folder).
fn node() -> Option<PathBuf> {
    static NODE: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    NODE.get_or_init(|| {
        let name = if cfg!(windows) { "node.exe" } else { "node" };
        let on_path = std::env::var_os("PATH").and_then(|p| std::env::split_paths(&p).map(|d| d.join(name)).find(|f| f.is_file()));
        on_path.or_else(|| {
            let usual: &[&str] = if cfg!(windows) { &[r"C:\Program Files\nodejs\node.exe"] } else { &["/usr/bin/node", "/usr/local/bin/node"] };
            usual.iter().map(PathBuf::from).find(|f| f.is_file())
        })
    })
    .clone()
}

/// The player script now in use: its id, its text, its date, and what the solver made of it
/// (kept so the slow first reading happens once per script).
struct Player {
    id: String,
    looked: Instant,
    code: String,
    sts: u64,
    prepared: Option<String>,
}

fn state() -> &'static tokio::sync::Mutex<Option<Player>> {
    static P: std::sync::OnceLock<tokio::sync::Mutex<Option<Player>>> = std::sync::OnceLock::new();
    P.get_or_init(|| tokio::sync::Mutex::new(None))
}

fn cache_dir() -> PathBuf {
    crate::data_dir().join("cache").join("player")
}

/// The player script's id, from the page every embedded player loads.
async fn player_id() -> Result<String> {
    let page = http().get("https://www.youtube.com/iframe_api").send().await?.error_for_status()?.text().await?;
    let at = page.find("player\\/").map(|i| i + 8).or_else(|| page.find("player/").map(|i| i + 7)).ok_or_else(|| anyhow!("no player id"))?;
    let id: String = page[at..].chars().take_while(|c| c.is_ascii_hexdigit()).collect();
    if id.len() < 8 {
        bail!("no player id");
    }
    Ok(id)
}

/// The script's date, which the TV and web clients send so the links match the script.
fn sts_of(code: &str) -> Option<u64> {
    ["signatureTimestamp", "sts"].iter().find_map(|key| {
        let mut rest = code;
        while let Some(i) = rest.find(key) {
            let after = rest[i + key.len()..].trim_start();
            if let Some(num) = after.strip_prefix(':') {
                let digits: String = num.trim_start().chars().take_while(char::is_ascii_digit).collect();
                if digits.len() == 5 {
                    return digits.parse().ok();
                }
            }
            rest = &rest[i + key.len()..];
        }
        None
    })
}

/// Makes sure the current player script is loaded (from the disk if it was fetched before).
async fn ready(p: &mut Option<Player>) -> Result<()> {
    if p.as_ref().is_some_and(|p| p.looked.elapsed() < PLAYER_FOR) {
        return Ok(());
    }
    let id = player_id().await?;
    if p.as_ref().is_some_and(|p| p.id == id) {
        if let Some(p) = p.as_mut() {
            p.looked = Instant::now();
        }
        return Ok(());
    }
    let dir = cache_dir();
    let file = dir.join(format!("{id}.js"));
    let code = match std::fs::read_to_string(&file) {
        Ok(c) => c,
        Err(_) => {
            let url = format!("https://www.youtube.com/s/player/{id}/player_ias.vflset/en_US/base.js");
            let c = http().get(url).send().await?.error_for_status()?.text().await?;
            let _ = std::fs::create_dir_all(&dir);
            // Older scripts go: one is enough.
            if let Ok(old) = std::fs::read_dir(&dir) {
                for e in old.flatten() {
                    let _ = std::fs::remove_file(e.path());
                }
            }
            let _ = std::fs::write(&file, &c);
            c
        }
    };
    let sts = sts_of(&code).ok_or_else(|| anyhow!("no signature date in the player script"))?;
    // "9": prepared by ejs 0.9; one from 0.8 is not read.
    let prepared = std::fs::read_to_string(dir.join(format!("{id}.prepared9.js"))).ok();
    *p = Some(Player { id, looked: Instant::now(), code, sts, prepared });
    Ok(())
}

/// The player script's date (`signatureTimestamp`).
pub async fn signature_timestamp() -> Result<u64> {
    let mut p = state().lock().await;
    ready(&mut p).await?;
    Ok(p.as_ref().map(|p| p.sts).unwrap_or_default())
}

/// Answers by (player script, 's' or 'n', puzzle).
type Answers = HashMap<(String, char, String), String>;

/// Answers already found: the same puzzles come back for every song of a session.
fn answers() -> &'static Mutex<Answers> {
    static A: std::sync::OnceLock<Mutex<Answers>> = std::sync::OnceLock::new();
    A.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Solves the signature puzzles `sig` and the throttling puzzles `n`; the answers come back in
/// the same order.
pub async fn solve(sig: &[String], n: &[String]) -> Result<(Vec<String>, Vec<String>)> {
    let mut p = state().lock().await;
    ready(&mut p).await?;
    let player = p.as_mut().ok_or_else(|| anyhow!("no player script"))?;
    let known = |kind: char, c: &String| answers().lock().ok().and_then(|a| a.get(&(player.id.clone(), kind, c.clone())).cloned());
    let need_sig: Vec<String> = sig.iter().filter(|c| known('s', c).is_none()).cloned().collect();
    let need_n: Vec<String> = n.iter().filter(|c| known('n', c).is_none()).cloned().collect();
    if !need_sig.is_empty() || !need_n.is_empty() {
        let mut requests = Vec::new();
        if !need_sig.is_empty() {
            requests.push(json!({ "type": "sig", "challenges": need_sig }));
        }
        if !need_n.is_empty() {
            requests.push(json!({ "type": "n", "challenges": need_n }));
        }
        let input = match &player.prepared {
            Some(pre) => json!({ "type": "preprocessed", "preprocessed_player": pre, "requests": requests }),
            None => json!({ "type": "player", "player": player.code, "requests": requests, "output_preprocessed": true }),
        };
        let out = run_js(node(), NODE_FIRST.load(Ordering::Relaxed), solver_script(&input)).await?;
        let v: Value = serde_json::from_str(&out).context("the solver's answer")?;
        if v["type"] == "error" {
            bail!("solver: {}", v["error"].as_str().unwrap_or("failed"));
        }
        if let Some(pre) = v["preprocessed_player"].as_str() {
            let _ = std::fs::write(cache_dir().join(format!("{}.prepared9.js", player.id)), pre);
            let _ = std::fs::remove_file(cache_dir().join(format!("{}.prepared.js", player.id)));
            player.prepared = Some(pre.to_string());
        }
        let responses = v["responses"].as_array().cloned().unwrap_or_default();
        for (req, resp) in requests.iter().zip(responses) {
            if resp["type"] != "result" {
                bail!("solver: {}", resp["error"].as_str().unwrap_or("failed"));
            }
            let kind = if req["type"] == "sig" { 's' } else { 'n' };
            if let (Some(data), Ok(mut a)) = (resp["data"].as_object(), answers().lock()) {
                for (c, answer) in data {
                    if let Some(answer) = answer.as_str() {
                        a.insert((player.id.clone(), kind, c.clone()), answer.to_string());
                    }
                }
            }
        }
    }
    let get = |kind: char, list: &[String]| -> Result<Vec<String>> { list.iter().map(|c| known(kind, c).ok_or_else(|| anyhow!("unsolved {kind} puzzle"))).collect() };
    Ok((get('s', sig)?, get('n', n)?))
}

/// The solver as one script: its parsers, itself and the request; the answer is left in `answer`.
fn solver_script(input: &Value) -> String {
    // Since ejs 0.9.0 the solver `require`s its parsers (from the bundled `lib`) and is `jsc.default`.
    format!("{LIB}\nvar require = (name) => lib.lib[name];\n{CORE}\nvar answer = JSON.stringify(jsc.default({input}));\n")
}

/// Runs a [`solver_script`] and returns its `answer`: in the built-in QuickJS, or in Node.js first
/// when `node_first`; whichever comes second only runs if the first one fails.
async fn run_js(node: Option<PathBuf>, node_first: bool, script: String) -> Result<String> {
    let mut failed = Vec::new();
    for use_node in [node_first, !node_first] {
        let started = Instant::now();
        let (name, ran) = match (use_node, &node) {
            (true, Some(node)) => ("Node.js", run_node(node, format!("{script}console.log(answer);\n")).await.map(|o| o.trim().to_string())),
            (true, None) => continue,
            (false, _) => {
                let script = script.clone();
                (BUILT_IN, tokio::task::spawn_blocking(move || run_quickjs(&script, Duration::from_secs(30))).await?)
            }
        };
        match ran {
            Ok(out) => {
                if let Ok(mut last) = LAST.lock() {
                    *last = Some((name, started.elapsed()));
                }
                return Ok(out);
            }
            Err(e) => failed.push(format!("{e:#}")),
        }
    }
    Err(anyhow!("{}", failed.join("; ")))
}

/// The script in QuickJS, which can reach no file and no network. Its own thread: parsing the
/// player script goes deep, deeper than a worker's stack.
fn run_quickjs(script: &str, time: Duration) -> Result<String> {
    let run = || -> Result<String> {
        let rt = rquickjs::Runtime::new()?;
        rt.set_max_stack_size(8 << 20);
        rt.set_memory_limit(512 << 20);
        let end = Instant::now() + time;
        rt.set_interrupt_handler(Some(Box::new(move || Instant::now() > end)));
        rquickjs::Context::full(&rt)?.with(|ctx| {
            // Node has it, QuickJS hasn't: the solver's parser copies plain syntax nodes with it.
            ctx.eval::<(), _>("globalThis.structuredClone ??= (v) => JSON.parse(JSON.stringify(v));")
                .and_then(|()| ctx.eval::<(), _>(script))
                .and_then(|()| ctx.eval::<String, _>("answer"))
                .map_err(|e| {
                    let said = ctx.catch().as_exception().and_then(|x| x.message());
                    anyhow!("QuickJS: {}", said.unwrap_or_else(|| e.to_string()))
                })
        })
    };
    std::thread::scope(|s| {
        let thread = std::thread::Builder::new().name("quickjs".into()).stack_size(16 << 20);
        thread.spawn_scoped(s, run).context("starting QuickJS")?.join().map_err(|_| anyhow!("QuickJS stopped"))?
    })
}

async fn run_node(node: &PathBuf, script: String) -> Result<String> {
    use tokio::io::AsyncWriteExt;
    let mut cmd = tokio::process::Command::new(node);
    cmd.arg("-").stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let mut child = cmd.spawn().context("starting Node.js")?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(script.as_bytes()).await?;
    }
    let out = tokio::time::timeout(Duration::from_secs(30), child.wait_with_output()).await.map_err(|_| anyhow!("Node.js took too long"))??;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        // Node ends a crash with its own version ("Node.js v24..."): the error is the line naming it.
        // ("TypeError: ..."; not a source line Node echoes, which may hold "Error" anywhere).
        let named = |l: &&str| l.split(':').next().is_some_and(|h| h.ends_with("Error") && !h.contains(' '));
        let line = err.lines().find(named).or_else(|| err.lines().rfind(|l| !l.trim().is_empty() && !l.starts_with("Node.js v")));
        bail!("Node.js: {}", line.unwrap_or("failed").trim());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// A stream's final link: the signature put in (when the link came as a cipher) and the
/// throttling value replaced by its answer.
pub async fn unlock(format: &Value) -> Result<String> {
    let (mut url, sig) = match format["url"].as_str() {
        Some(u) => (u.to_string(), None),
        None => {
            let cipher = format["signatureCipher"].as_str().ok_or_else(|| anyhow!("no link"))?;
            let parts: HashMap<String, String> = url::form_urlencoded::parse(cipher.as_bytes()).into_owned().collect();
            let url = parts.get("url").cloned().ok_or_else(|| anyhow!("no link in the cipher"))?;
            let s = parts.get("s").cloned().ok_or_else(|| anyhow!("no signature in the cipher"))?;
            let sp = parts.get("sp").cloned().unwrap_or_else(|| "signature".into());
            (url, Some((s, sp)))
        }
    };
    let n = url::Url::parse(&url)?.query_pairs().find(|(k, _)| k == "n").map(|(_, v)| v.into_owned());
    let sigs: Vec<String> = sig.iter().map(|(s, _)| s.clone()).collect();
    let ns: Vec<String> = n.iter().cloned().collect();
    let (sig_answer, n_answer) = solve(&sigs, &ns).await?;
    let mut parsed = url::Url::parse(&url)?;
    let pairs: Vec<(String, String)> = parsed
        .query_pairs()
        .map(|(k, v)| if k == "n" { (k.into_owned(), n_answer.first().cloned().unwrap_or_else(|| v.into_owned())) } else { (k.into_owned(), v.into_owned()) })
        .collect();
    {
        let mut q = parsed.query_pairs_mut();
        q.clear();
        for (k, v) in &pairs {
            q.append_pair(k, v);
        }
        if let (Some((_, sp)), Some(answer)) = (&sig, sig_answer.first()) {
            q.append_pair(sp, answer);
        }
    }
    url = parsed.to_string();
    Ok(url)
}

#[cfg(test)]
mod tests {
    #[test]
    fn finds_the_scripts_date() {
        assert_eq!(super::sts_of("x={a:1,signatureTimestamp:20391,b:2}"), Some(20391));
        assert_eq!(super::sts_of("var c={sts:20123};"), Some(20123));
        assert_eq!(super::sts_of("sts:1"), None);
    }

    #[tokio::test]
    async fn quickjs_stands_in_when_node_is_missing_or_broken() {
        let body = "var answer = JSON.stringify(structuredClone({ a: [1] }));";
        for node_first in [false, true] {
            assert_eq!(super::run_js(None, node_first, body.into()).await.unwrap(), r#"{"a":[1]}"#);
            let broken = Some(std::path::PathBuf::from("no-such-node"));
            assert_eq!(super::run_js(broken, node_first, body.into()).await.unwrap(), r#"{"a":[1]}"#);
        }
    }

    /// The built-in engine first unless the setting says Node.js, and each one stands in for the
    /// other. (Needs Node.js installed; without it there is no order to check.)
    #[tokio::test]
    async fn the_chosen_engine_runs_first_and_the_other_stands_in() {
        let Some(node) = super::node() else { return };
        let which = "var answer = typeof process === 'object' ? 'node' : 'built-in';";
        assert_eq!(super::run_js(Some(node.clone()), false, which.into()).await.unwrap(), "built-in");
        assert_eq!(super::run_js(Some(node.clone()), true, which.into()).await.unwrap(), "node");
        // Only Node.js has `process`: the built-in one fails here and Node.js takes over.
        let only_node = "var answer = process.release.name;";
        assert_eq!(super::run_js(Some(node), false, only_node.into()).await.unwrap(), "node");
    }

    #[test]
    fn quickjs_says_why_a_script_failed_and_stops_an_endless_one() {
        let said = super::run_quickjs("throw new TypeError('boom')", std::time::Duration::from_secs(5)).unwrap_err();
        assert!(said.to_string().contains("boom"), "{said}");
        assert!(super::run_quickjs("for (;;) {}", std::time::Duration::from_millis(200)).is_err());
    }

    /// The bundled solver itself loads and answers in QuickJS (an ejs update using something
    /// QuickJS hasn't got fails here).
    #[tokio::test]
    async fn quickjs_runs_the_bundled_solver() {
        let body = super::solver_script(&serde_json::json!({ "type": "preprocessed", "preprocessed_player": "", "requests": [] }));
        let out = super::run_js(None, false, body).await.unwrap();
        assert!(out.contains(r#""type":"result""#), "{out}");
    }

    /// Fetches the real player script and solves a made-up puzzle of each kind:
    /// `cargo test --lib ytjs -- --ignored --nocapture`.
    #[tokio::test]
    #[ignore]
    async fn live_solve() {
        println!("sts {}", super::signature_timestamp().await.unwrap());
        let t = std::time::Instant::now();
        let (s, n) = super::solve(&["0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789abcdefghijklmnopqrstuvwxyz".into()], &["Rrxi8ylaFdlr9lcwV".into()]).await.unwrap();
        println!("sig {} chars, n {:?}, {:?}", s[0].len(), n, t.elapsed());
        let t = std::time::Instant::now();
        let _ = super::solve(&[], &["AAAAAAAAAAAAAAAAB".into()]).await.unwrap();
        println!("second solve {:?}", t.elapsed());
        // The built-in engine on the real script gives what Node.js gives, byte for byte.
        let code = super::state().lock().await.as_ref().unwrap().code.clone();
        let requests = serde_json::json!([{ "type": "n", "challenges": ["Rrxi8ylaFdlr9lcwV"] }]);
        let body = super::solver_script(&serde_json::json!({ "type": "player", "player": code, "requests": requests, "output_preprocessed": true }));
        let t = std::time::Instant::now();
        let built_in = super::run_js(None, false, body.clone()).await.unwrap();
        println!("quickjs, first reading {:?}", t.elapsed());
        let t = std::time::Instant::now();
        assert_eq!(built_in, super::run_js(super::node(), true, body).await.unwrap());
        println!("node, first reading {:?} (node found: {})", t.elapsed(), super::node().is_some());
    }
}
