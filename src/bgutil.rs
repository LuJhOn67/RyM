//! Proof-of-origin tokens (PO Tokens). YouTube sometimes wants one before it gives an audio link
//! (more so without Premium). A separate program makes them, never built into RyM:
//!
//! - On Windows: rustypipe-botguard (codeberg.org/ThetaDev/rustypipe-botguard, MIT), one file in
//!   RyM's data folder, its published build pinned by SHA-256. No Node.js or git.
//! - Elsewhere (and where it's already installed): bgutil-ytdlp-pot-provider
//!   (github.com/Brainicism/bgutil-ytdlp-pot-provider, GPL-3.0), its script run with Node.js 22+,
//!   in bgutil's own default folder (`~/bgutil-ytdlp-pot-provider`).
//!
//! Installed from the settings, when you press it. RyM runs the program only when it needs a
//! token and keeps it for five hours, sealed on disk so the next run has it too. After four hours
//! the next one is made in the background. Nothing stays running.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Result, anyhow};

/// The bgutil release RyM installs.
const VERSION: &str = "2.0.2";
const REPO: &str = "https://github.com/Brainicism/bgutil-ytdlp-pot-provider.git";
/// How long a token is used before a new one is made (bgutil's own cache keeps them 6 h).
const KEEP: Duration = Duration::from_secs(5 * 60 * 60);
/// From this age on the next token is made while this one is still used.
const RENEW_AFTER: Duration = Duration::from_secs(4 * 60 * 60);
/// The name the last token is kept under (sealed, see [`crate::secret::write_named`]).
const SAVED: &str = "po-token";
/// A token that couldn't be made: no new try for this long (so a missing Node doesn't slow every song).
const RETRY_AFTER: Duration = Duration::from_secs(10 * 60);

fn home() -> PathBuf {
    let base = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).unwrap_or_default();
    base.join("bgutil-ytdlp-pot-provider")
}

fn script() -> PathBuf {
    home().join("server").join("build").join("generate_once.js")
}

/// rustypipe-botguard's version, its Windows build and that file's SHA-256.
const TOOL: &str = "0.1.2";
const TOOL_ZIP: &str = "https://codeberg.org/ThetaDev/rustypipe-botguard/releases/download/v0.1.2/rustypipe-botguard-v0.1.2-x86_64-pc-windows-msvc.zip";
const TOOL_SHA256: &str = "edb9e482ca77e3e4ecd4a2d3270f58c9169f03770db1568b3429cc8cf4c4b279";
/// Other systems keep bgutil until their builds are tried.
const HAS_TOOL: bool = cfg!(all(windows, target_arch = "x86_64"));
const TOOL_FILE: &str = "rustypipe-botguard.exe";

fn tool_dir() -> PathBuf {
    crate::data_dir().join("botguard").join(TOOL)
}

fn tool() -> PathBuf {
    tool_dir().join(TOOL_FILE)
}

/// A token maker is ready.
pub fn installed() -> bool {
    tool().is_file() || script().is_file()
}

fn command(program: &str) -> tokio::process::Command {
    // npm and npx are .cmd files on Windows.
    let program = if cfg!(windows) && (program == "npm" || program == "npx") { format!("{program}.cmd") } else { program.to_string() };
    hidden(program)
}

fn hidden(program: impl AsRef<std::ffi::OsStr>) -> tokio::process::Command {
    let mut cmd = tokio::process::Command::new(program);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    cmd
}

/// The last token made: what it's bound to (the account or the visitor) and when (Unix seconds).
#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Saved {
    binding: String,
    token: String,
    made: u64,
}

fn saved() -> &'static Mutex<Option<Saved>> {
    static S: std::sync::OnceLock<Mutex<Option<Saved>>> = std::sync::OnceLock::new();
    S.get_or_init(|| Mutex::new(crate::secret::read_named(SAVED).and_then(|t| serde_json::from_str(&t).ok())))
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// None: this token can't be used for `binding`. Otherwise: whether it's time for the next one.
fn usable(s: &Saved, binding: &str, now: u64) -> Option<bool> {
    let age = now.checked_sub(s.made)?;
    (s.binding == binding && age < KEEP.as_secs()).then_some(age >= RENEW_AFTER.as_secs())
}

/// The saved token for `binding` while it's good, with [`usable`]'s answer.
fn good(binding: &str) -> Option<(String, bool)> {
    let s = saved().lock().ok()?.clone()?;
    usable(&s, binding, now()).map(|renew| (s.token, renew))
}

/// Forgets the token (signing out: it's bound to the account).
pub fn forget() {
    if let Ok(mut s) = saved().lock() {
        *s = None;
    }
    let _ = crate::secret::write_named(SAVED, "");
}

static FAILED_AT: Mutex<Option<Instant>> = Mutex::new(None);

/// The token in the script's answer (its last line: `{"poToken": "...", ...}`).
fn read_token(out: &str) -> Option<String> {
    let line = out.lines().rev().find(|l| l.trim_start().starts_with('{'))?;
    let v: serde_json::Value = serde_json::from_str(line).ok()?;
    v["poToken"].as_str().filter(|t| !t.is_empty()).map(str::to_string)
}

/// The token in rustypipe-botguard's answer: the first word of `<token> valid_until=... ...`.
fn read_tool_token(out: &str) -> Option<String> {
    let line = out.lines().rev().find(|l| l.contains("valid_until="))?;
    line.split_whitespace().next().filter(|t| !t.starts_with("valid_until=")).map(str::to_string)
}

/// rustypipe-botguard asked for one token; its snapshot (which makes the next one quick) is kept
/// beside it.
fn ask_tool(exe: &Path, binding: &str) -> tokio::process::Command {
    let mut cmd = hidden(exe);
    cmd.arg("--snapshot-file").arg(exe.with_file_name("snapshot.bin")).arg("--").arg(binding);
    cmd
}

/// A PO Token bound to `binding`; None when no maker is installed or it couldn't make one.
pub async fn token(binding: &str) -> Option<String> {
    if !installed() || binding.is_empty() {
        return None;
    }
    if let Some((token, renew)) = good(binding) {
        if renew {
            tokio::spawn(make(binding.to_string()));
        }
        return Some(token);
    }
    // On its own task: a caller that stops waiting (another player answered first) doesn't stop it.
    tokio::spawn(make(binding.to_string())).await.ok()?
}

/// Runs the maker, one at a time, and keeps what it made.
async fn make(binding: String) -> Option<String> {
    static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _one = ONE.lock().await;
    // Made while this one waited its turn.
    if let Some((token, false)) = good(&binding) {
        return Some(token);
    }
    if FAILED_AT.lock().ok()?.is_some_and(|at| at.elapsed() < RETRY_AFTER) {
        return None;
    }
    let exe = tool();
    let mut cmd = if exe.is_file() {
        ask_tool(&exe, &binding)
    } else {
        let mut node = command("node");
        node.arg(script()).args(["-c", &binding]);
        node
    };
    let made = match tokio::time::timeout(Duration::from_secs(40), cmd.kill_on_drop(true).output()).await {
        Ok(Ok(out)) if out.status.success() => {
            let text = String::from_utf8_lossy(&out.stdout);
            read_tool_token(&text).or_else(|| read_token(&text))
        }
        _ => None,
    };
    match &made {
        Some(t) => {
            let new = Saved { binding, token: t.clone(), made: now() };
            // Signed out while it was being made: not kept.
            if crate::secret::has_cookie()
                && let Ok(text) = serde_json::to_string(&new)
            {
                let _ = crate::secret::write_named(SAVED, &text);
            }
            if let Ok(mut s) = saved().lock() {
                *s = Some(new);
            }
        }
        None => {
            if let Ok(mut f) = FAILED_AT.lock() {
                *f = Some(Instant::now());
            }
        }
    }
    made
}

async fn run(cmd: &mut tokio::process::Command, what: &str) -> Result<()> {
    let out = cmd.output().await.map_err(|e| anyhow!("{what}: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    let text = format!("{}\n{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    Err(anyhow!("{what}: {}", why(&text)))
}

/// The line that says what went wrong: an "Error: ..." line, not npm's "a complete log of this
/// run can be found in ..." at the end.
fn why(text: &str) -> &str {
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let useful = |l: &&&str| !l.to_lowercase().contains("complete log") && !l.to_lowercase().contains("verbose");
    lines
        .iter()
        .filter(useful)
        .rfind(|l| l.contains("Error:") || l.contains("ERR!") || l.starts_with("npm error") && !l.ends_with("error"))
        .or_else(|| lines.iter().rfind(useful))
        .copied()
        .unwrap_or("failed")
}

/// The downloaded file is the published one.
fn checked(data: &[u8], sha256: &str) -> Result<()> {
    use sha2::Digest;
    let got: String = sha2::Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect();
    if got != sha256 {
        return Err(anyhow!("the download isn't the published file (SHA-256), so it wasn't installed"));
    }
    Ok(())
}

/// Downloads rustypipe-botguard into `dir`; returns the program's path.
async fn fetch_tool(dir: &Path) -> Result<PathBuf> {
    let web = reqwest::Client::builder().user_agent("RymPlayer").timeout(Duration::from_secs(300)).build()?;
    let data = web.get(TOOL_ZIP).send().await?.error_for_status()?.bytes().await?;
    checked(&data, TOOL_SHA256)?;
    // Unpacked aside and moved in, so a half-unpacked program is never run.
    let new = dir.join("new");
    std::fs::create_dir_all(&new)?;
    let zip = new.join("tool.zip");
    std::fs::write(&zip, &data)?;
    // Windows' own tar opens zips; by its full path, so another `tar` on PATH isn't run.
    let system = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    let mut tar = hidden(PathBuf::from(system).join("System32").join("tar.exe"));
    run(tar.arg("-xf").arg(&zip).arg("-C").arg(&new), "unpacking").await?;
    let exe = dir.join(TOOL_FILE);
    std::fs::rename(new.join(TOOL_FILE), &exe)?;
    let _ = std::fs::remove_dir_all(&new);
    Ok(exe)
}

/// Installs the token maker (or brings it to RyM's version); what happened, to show.
pub async fn install() -> Result<String> {
    if !HAS_TOOL {
        return install_bgutil().await;
    }
    if !tool().is_file() {
        fetch_tool(&tool_dir()).await?;
    }
    if let Ok(mut f) = FAILED_AT.lock() {
        *f = None;
    }
    Ok(format!("rustypipe-botguard {TOOL} installed (no Node.js needed)"))
}

/// bgutil's script, built with Node.js, and its yt-dlp plugin.
async fn install_bgutil() -> Result<String> {
    let dir = home();
    if dir.join(".git").is_dir() {
        run(command("git").current_dir(&dir).args(["fetch", "--depth", "1", "origin", "tag", VERSION]), "git fetch").await?;
        run(command("git").current_dir(&dir).args(["checkout", "-q", VERSION]), "git checkout").await?;
    } else {
        run(command("git").args(["clone", "-q", "--depth", "1", "--branch", VERSION, REPO]).arg(&dir), "git clone").await?;
    }
    let server = dir.join("server");
    // A clean start: a half-done earlier install (a library without its own helpers) made the
    // next `npm ci` fail. If it fails anyway, `npm install` works the lock file out again.
    let _ = std::fs::remove_dir_all(server.join("node_modules"));
    if let Err(first) = run(command("npm").current_dir(&server).args(["ci", "--no-audit", "--no-fund"]), "npm ci").await {
        let _ = std::fs::remove_dir_all(server.join("node_modules"));
        run(command("npm").current_dir(&server).args(["install", "--no-audit", "--no-fund"]), "npm install").await.map_err(|e| anyhow!("{first}; {e}"))?;
    }
    run(command("npx").current_dir(&server).arg("tsc"), "npx tsc").await?;
    // The plugin lets yt-dlp use it too (it looks in the same folder).
    let mut plugin = Err(anyhow!("Python wasn't found"));
    let pythons: &[&str] = match (crate::python_off(), cfg!(windows)) {
        (true, _) => &[],
        (false, true) => &["python", "py", "python3"],
        (false, false) => &["python3", "python", "py"],
    };
    for &python in pythons {
        if command(python).arg("--version").output().await.is_ok_and(|o| o.status.success()) {
            plugin = run(command(python).args(["-m", "pip", "install", "-U", "bgutil-ytdlp-pot-provider"]), "pip").await;
            break;
        }
    }
    if let Ok(mut f) = FAILED_AT.lock() {
        *f = None;
    }
    Ok(match plugin {
        _ if crate::python_off() => format!("bgutil {VERSION} installed"),
        Ok(()) => format!("bgutil {VERSION} installed, with yt-dlp's plugin"),
        Err(e) => format!("bgutil {VERSION} installed (yt-dlp's plugin: {e})"),
    })
}

/// What's there, for the settings.
pub fn status() -> String {
    if tool().is_file() {
        format!("rustypipe-botguard {TOOL} (used when YouTube asks for a token)")
    } else if script().is_file() {
        format!("bgutil {VERSION} (script; used when YouTube asks for a token)")
    } else if HAS_TOOL {
        "Not installed".into()
    } else {
        "Not installed (needs Node.js 22+ and git)".into()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn says_what_went_wrong() {
        let npm = "npm error code 1\nnpm error path C:\\x\\node_modules\\canvas\nnpm error Error: Cannot find module 'prebuild-install\\bin.js'\nnpm error A complete log of this run can be found in: C:\\logs\\debug-0.log\n";
        assert_eq!(super::why(npm), "npm error Error: Cannot find module 'prebuild-install\\bin.js'");
        assert_eq!(super::why("one\ntwo\n"), "two");
        assert_eq!(super::why(""), "failed");
    }

    /// Installs bgutil like the settings button does, then makes a token:
    /// `cargo test --lib bgutil -- --ignored --nocapture`.
    #[tokio::test]
    #[ignore]
    async fn live_install() {
        println!("{}", super::install().await.expect("install"));
        let t = super::token("lYBUbBu4W08").await.expect("a token");
        println!("token of {} characters", t.len());
    }

    #[test]
    fn a_saved_token_is_used_until_five_hours_and_renewed_after_four() {
        let s = super::Saved { binding: "me".into(), token: "t".into(), made: 1000 };
        let hour = 3600;
        assert_eq!(super::usable(&s, "me", 1000 + hour), Some(false), "good, nothing to do");
        assert_eq!(super::usable(&s, "me", 1000 + 4 * hour), Some(true), "good, make the next one");
        assert_eq!(super::usable(&s, "me", 1000 + 5 * hour), None, "too old");
        assert_eq!(super::usable(&s, "someone else", 1000 + hour), None);
        assert_eq!(super::usable(&s, "me", 999), None, "the clock went back");
    }

    /// The published build for real, into a temporary folder: downloaded, checked, unpacked and
    /// asked for a token: `cargo test --lib live_tool -- --ignored --nocapture`.
    #[cfg(windows)]
    #[tokio::test]
    #[ignore]
    async fn live_tool() {
        let dir = std::env::temp_dir().join(format!("rym-botguard-{}", std::process::id()));
        let exe = super::fetch_tool(&dir).await.expect("fetch");
        for _ in 0..2 {
            let t = std::time::Instant::now();
            let out = super::ask_tool(&exe, "lYBUbBu4W08").output().await.expect("run");
            let token = super::read_tool_token(&String::from_utf8_lossy(&out.stdout)).expect("a token");
            println!("token of {} characters in {:?}", token.len(), t.elapsed());
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn reads_the_tools_answer() {
        let out = "MlOClAt8_-x== valid_until=1738715307 from_snapshot=false\n";
        assert_eq!(super::read_tool_token(out).as_deref(), Some("MlOClAt8_-x=="), "base64 padding stays");
        assert_eq!(super::read_tool_token(" valid_until=1738715307 from_snapshot=true\n"), None, "no token");
        assert_eq!(super::read_tool_token("error: something\n"), None);
    }

    #[test]
    fn a_download_that_isnt_the_published_file_is_refused() {
        // SHA-256 of "abc".
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(super::checked(b"abc", abc).is_ok());
        assert!(super::checked(b"abd", abc).is_err());
    }

    #[test]
    fn reads_the_scripts_answer() {
        let out = "Generating POT for abc\n{\"poToken\":\"MnQ_tok\",\"contentBinding\":\"abc\",\"expiresAt\":\"2026-11-12T03:00:00.000Z\"}\n";
        assert_eq!(super::read_token(out).as_deref(), Some("MnQ_tok"));
        assert_eq!(super::read_token("{}\n"), None, "a failed run prints {{}}");
        assert_eq!(super::read_token("nothing"), None);
    }
}
