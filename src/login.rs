//! Google sign-in through a web view (WebView2 on Windows, WebKitGTK on Linux), run in its own
//! process (`--login`). Writes the YouTube cookie header to `cookie.txt` and exits.
//!
//! Builds without the "webview" feature (all the Linux apps, so they open without WebKitGTK; and
//! GTK 3, which WebKitGTK uses, can't share a process with GTK 4) open the window through the
//! `RyM-Login` program beside them.

#[cfg(feature = "webview")]
use std::cell::Cell;
#[cfg(feature = "webview")]
use std::rc::Rc;
#[cfg(feature = "webview")]
use std::time::{Duration, Instant};

#[cfg(feature = "webview")]
use tao::event::{Event, WindowEvent};
#[cfg(feature = "webview")]
use tao::event_loop::{ControlFlow, EventLoop};
#[cfg(feature = "webview")]
use tao::window::WindowBuilder;
#[cfg(all(feature = "webview", windows))]
use wry::WebViewBuilderExtWindows;
#[cfg(feature = "webview")]
use wry::{PageLoadEvent, WebContext, WebViewBuilder};

/// Google's sign-in page, back to YouTube Music after it (the window's and the browser's).
const SIGN_IN: &str = "https://accounts.google.com/ServiceLogin?service=youtube&passive=true\
&continue=https%3A%2F%2Fmusic.youtube.com%2F";
#[cfg(feature = "webview")]
const MUSIC: &str = "https://music.youtube.com/";

/// WebView2 normally takes part in Google's device-bound sessions: the cookies only live a few
/// minutes and only this window could renew them, so a copied session dies right after sign-in.
/// With the feature off, Google hands out a regular session, like it does for Firefox.
/// (The first three are wry's defaults, which this setting replaces.)
#[cfg(all(feature = "webview", windows))]
const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,EnableBoundSessionCredentials,DeviceBoundSessions";

/// After the page finishes loading, give its scripts time to set cookies.
#[cfg(feature = "webview")]
const SETTLE: Duration = Duration::from_secs(4);

/// Cookies YouTube Music needs to treat a request as signed in.
#[cfg(feature = "webview")]
fn signed_in(names: &[&str]) -> bool {
    names.contains(&"SAPISID") && names.contains(&"LOGIN_INFO")
}

#[cfg(not(feature = "webview"))]
pub fn run() -> ! {
    eprintln!("this build has no sign-in window; it uses RyM-Login's");
    std::process::exit(1)
}

#[cfg(feature = "webview")]
pub fn run() -> ! {
    let event_loop = EventLoop::new();
    let window = WindowBuilder::new()
        .with_title("Sign in to YouTube Music")
        .with_inner_size(tao::dpi::LogicalSize::new(520.0, 720.0))
        .build(&event_loop)
        .expect("login window");
    // Fresh profile: the old one holds device-bound session state.
    let mut ctx = WebContext::new(Some(crate::data_dir().join("webview-signin")));

    // Time the last music.youtube.com page finished loading.
    let loaded: Rc<Cell<Option<Instant>>> = Rc::new(Cell::new(None));
    let on_load = loaded.clone();
    let builder = WebViewBuilder::new_with_web_context(&mut ctx);
    #[cfg(windows)]
    let builder = builder.with_additional_browser_args(BROWSER_ARGS);
    let webview = builder
        .with_url(SIGN_IN)
        .with_on_page_load_handler(move |ev, url| {
            if matches!(ev, PageLoadEvent::Finished) && url.starts_with("https://music.youtube.com") {
                on_load.set(Some(Instant::now()));
            }
        })
        .build_for(&window)
        .expect("webview");

    event_loop.run(move |event, _, flow| {
        *flow = ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(500));
        match event {
            // Exit through the event loop (not process::exit) so WebView2 shuts down cleanly
            // and saves the signed-in profile to disk.
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => *flow = ControlFlow::ExitWithCode(1),
            Event::NewEvents(_) => {
                if !loaded.get().is_some_and(|t| t.elapsed() >= SETTLE) {
                    return;
                }
                let Ok(cookies) = webview.cookies_for_url(MUSIC) else { return };
                let names: Vec<&str> = cookies.iter().map(|c| c.name()).collect();
                if !signed_in(&names) {
                    return;
                }
                let header = cookies
                    .iter()
                    .map(|c| format!("{}={}", c.name(), c.value()))
                    .collect::<Vec<_>>()
                    .join("; ");
                let _ = std::fs::create_dir_all(crate::data_dir());
                let ok = crate::secret::write_cookie(&header).is_ok();
                *flow = ControlFlow::ExitWithCode(if ok { 0 } else { 1 });
            }
            _ => {}
        }
    })
}

/// Linux: WebKitGTK lives in a GTK box of the window (works on Wayland and X11).
#[cfg(feature = "webview")]
trait BuildFor {
    fn build_for(self, window: &tao::window::Window) -> wry::Result<wry::WebView>;
}

#[cfg(feature = "webview")]
impl BuildFor for WebViewBuilder<'_> {
    #[cfg(target_os = "linux")]
    fn build_for(self, window: &tao::window::Window) -> wry::Result<wry::WebView> {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        self.build_gtk(window.default_vbox().expect("window box"))
    }

    #[cfg(not(target_os = "linux"))]
    fn build_for(self, window: &tao::window::Window) -> wry::Result<wry::WebView> {
        self.build(window)
    }
}

/// The program that opens the sign-in window: this one, else `RyM-Login` beside it (the Linux
/// builds, without WebKitGTK), else `RyM` (older Linux copies, where it had the web view).
fn sign_in_program() -> anyhow::Result<std::path::PathBuf> {
    let exe = std::env::current_exe()?;
    if cfg!(feature = "webview") {
        return Ok(exe);
    }
    ["RyM-Login", "RyM"]
        .iter()
        .map(|name| exe.with_file_name(format!("{name}{}", std::env::consts::EXE_SUFFIX)))
        .find(|p| p.is_file())
        .ok_or_else(|| anyhow::anyhow!("signing in needs RyM-Login in the same folder, and WebKitGTK 4.1 installed"))
}

/// The default browser set in Windows' settings, when it's one built on Chromium (Brave, Chrome,
/// Edge, Vivaldi, Opera): they all take the switches used here. Firefox doesn't.
#[cfg(windows)]
fn default_chromium() -> Option<std::path::PathBuf> {
    use windows_sys::Win32::UI::Shell::{ASSOCF_IS_PROTOCOL, ASSOCSTR_EXECUTABLE, AssocQueryStringW};
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (https, open) = (wide("https"), wide("open"));
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    // SAFETY: NUL-ended strings and a buffer whose length is passed with it.
    let hr = unsafe { AssocQueryStringW(ASSOCF_IS_PROTOCOL, ASSOCSTR_EXECUTABLE, https.as_ptr(), open.as_ptr(), buf.as_mut_ptr(), &mut len) };
    if hr != 0 {
        return None;
    }
    let exe = std::path::PathBuf::from(String::from_utf16_lossy(&buf[..buf.iter().position(|c| *c == 0)?]));
    let name = exe.file_name()?.to_string_lossy().to_lowercase();
    (["chrome.exe", "msedge.exe", "brave.exe", "vivaldi.exe", "opera.exe", "chromium.exe"].contains(&name.as_str()) && exe.is_file()).then_some(exe)
}

/// The default browser when it's built on Chromium, else Chrome, else Edge (Google takes a real
/// browser more readily than a web view).
fn chromium() -> Option<std::path::PathBuf> {
    use std::path::PathBuf;
    #[cfg(windows)]
    {
        if let Some(exe) = default_chromium() {
            return Some(exe);
        }
        let dirs: Vec<PathBuf> = ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"].iter().filter_map(std::env::var_os).map(PathBuf::from).collect();
        [r"Google\Chrome\Application\chrome.exe", r"Microsoft\Edge\Application\msedge.exe"].iter().find_map(|exe| dirs.iter().map(|d| d.join(exe)).find(|p| p.is_file()))
    }
    #[cfg(target_os = "macos")]
    {
        ["/Applications/Google Chrome.app/Contents/MacOS/Google Chrome", "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge", "/Applications/Chromium.app/Contents/MacOS/Chromium"].iter().map(PathBuf::from).find(|p| p.is_file())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let path = std::env::var_os("PATH")?;
        ["google-chrome", "google-chrome-stable", "chromium", "chromium-browser", "microsoft-edge"].iter().find_map(|n| std::env::split_paths(&path).map(|d| d.join(n)).find(|f| f.is_file()))
    }
}

/// The cookie header YouTube Music takes, from the browser's cookies (DevTools' `Storage.getCookies`):
/// those sent to music.youtube.com, once the signed-in ones are there.
fn music_cookies(cookies: &[serde_json::Value]) -> Option<String> {
    let host = "music.youtube.com";
    let sent: Vec<(&str, &str)> = cookies
        .iter()
        .filter_map(|c| Some((c["name"].as_str()?, c["value"].as_str()?, c["domain"].as_str()?)))
        .filter(|(_, _, d)| *d == host || (d.starts_with('.') && (host.ends_with(*d) || host == &d[1..])))
        .map(|(n, v, _)| (n, v))
        .collect();
    let names: Vec<&str> = sent.iter().map(|(n, _)| *n).collect();
    (names.contains(&"SAPISID") && names.contains(&"LOGIN_INFO")).then(|| sent.iter().map(|(n, v)| format!("{n}={v}")).collect::<Vec<_>>().join("; "))
}

/// Your accounts in the sign-in browser: the cookies of the profile you used last in that browser
/// are copied into RyM's fresh one (Google then only asks which account). Nothing when the browser
/// is open (it locks them) or unknown: the page then starts signed out, as before. The copy goes
/// with the rest of the sign-in profile when the sign-in ends. Returns the profile's folder name,
/// which the browser must then open.
#[cfg(windows)]
fn with_your_accounts(exe: &std::path::Path, dir: &std::path::Path) -> Option<String> {
    let name = exe.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    let home = match name.as_str() {
        "chrome.exe" => r"Google\Chrome\User Data",
        "msedge.exe" => r"Microsoft\Edge\User Data",
        "brave.exe" => r"BraveSoftware\Brave-Browser\User Data",
        "vivaldi.exe" => r"Vivaldi\User Data",
        _ => return None,
    };
    let local = std::env::var_os("LOCALAPPDATA")?;
    let from = std::path::Path::new(&local).join(home);
    // "Local State" holds the key the cookies are sealed with.
    let state = std::fs::read_to_string(from.join("Local State")).ok()?;
    let last = serde_json::from_str::<serde_json::Value>(&state).ok().and_then(|v| v["profile"]["last_used"].as_str().map(String::from)).unwrap_or_else(|| "Default".into());
    let to = dir.join(&last).join("Network");
    // The cookies first: without them the key alone would only bring the browser's profile picker.
    let copied = std::fs::create_dir_all(&to).and_then(|_| std::fs::copy(from.join(&last).join("Network").join("Cookies"), to.join("Cookies"))).and_then(|_| std::fs::write(dir.join("Local State"), &state));
    match copied {
        Ok(()) => Some(last),
        Err(e) => {
            eprintln!("sign-in: your browser's accounts weren't copied ({e}); a signed-out page");
            None
        }
    }
}

/// A sign-in browser profile left by a sign-in that never ended (RyM closed or crashed meanwhile):
/// it can hold a copy of your browser's cookies (see `with_your_accounts`).
pub fn clean_leftovers() {
    let _ = std::fs::remove_dir_all(crate::data_dir().join("browser-signin"));
}

/// The browser page is closed after this long without a sign-in.
const SIGN_IN_LIMIT: std::time::Duration = std::time::Duration::from_secs(15 * 60);

/// How a browser sign-in went.
enum Browser {
    /// Signed in: the cookie header.
    Done(String),
    /// No Chrome or Edge, or it didn't start or answer: the sign-in window is used instead.
    Unavailable(String),
    /// The browser was closed before signing in, or the time for it ran out.
    Closed(&'static str),
}

/// Signs in on a Chrome or Edge page of its own: a fresh profile (any account can sign in, nothing
/// of the user's browser is touched), its DevTools on a local port RyM reads the cookies from.
/// shortcut: while that browser is open any program on this PC could reach the port too; it lives
/// only until the sign-in ends or [`SIGN_IN_LIMIT`] (a pipe in place of the port would close that).
fn browser_sign_in() -> Browser {
    use std::time::{Duration, Instant};
    let Some(exe) = chromium() else { return Browser::Unavailable("no Chrome or Edge".into()) };
    let dir = crate::data_dir().join("browser-signin");
    clean_leftovers();
    if let Err(e) = std::fs::create_dir_all(&dir) {
        return Browser::Unavailable(e.to_string());
    }
    #[cfg(windows)]
    let profile = with_your_accounts(&exe, &dir);
    #[cfg(not(windows))]
    let profile: Option<String> = None;
    let child = std::process::Command::new(&exe)
        .arg(format!("--user-data-dir={}", dir.display()))
        .args(profile.map(|p| format!("--profile-directory={p}")))
        // Port 0: the browser picks one and writes it to DevToolsActivePort. Device-bound sessions
        // off, as in the window (a copied session would die in minutes).
        .args(["--remote-debugging-port=0", "--no-first-run", "--no-default-browser-check", "--disable-features=EnableBoundSessionCredentials,DeviceBoundSessions", SIGN_IN])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    let mut child = match child {
        Ok(c) => c,
        Err(e) => return Browser::Unavailable(format!("{}: {e}", exe.display())),
    };
    let result = (|| {
        let started = Instant::now();
        let url = loop {
            if let Ok(t) = std::fs::read_to_string(dir.join("DevToolsActivePort"))
                && let [port, path, ..] = t.lines().collect::<Vec<_>>()[..]
            {
                break format!("ws://127.0.0.1:{}{}", port.trim(), path.trim());
            }
            if started.elapsed() > Duration::from_secs(20) {
                return Browser::Unavailable("the browser didn't open its DevTools port".into());
            }
            std::thread::sleep(Duration::from_millis(250));
        };
        let Ok((mut ws, _)) = tungstenite::connect(url.as_str()) else { return Browser::Unavailable("DevTools didn't answer".into()) };
        let mut id = 0u64;
        let mut call = |method: &str| -> Result<serde_json::Value, tungstenite::Error> {
            id += 1;
            ws.send(tungstenite::Message::text(serde_json::json!({ "id": id, "method": method }).to_string()))?;
            loop {
                if let tungstenite::Message::Text(t) = ws.read()?
                    && let Ok(v) = serde_json::from_str::<serde_json::Value>(&t)
                    && v["id"] == id
                {
                    return Ok(v);
                }
            }
        };
        // Signed in: a few seconds more for the page's scripts to set the rest, then read again.
        let mut seen: Option<(Instant, String)> = None;
        loop {
            let cookies = match call("Storage.getCookies") {
                Ok(v) => v["result"]["cookies"].as_array().cloned().unwrap_or_default(),
                // The connection ends when the browser is closed (right after signing in: what was read).
                Err(_) => return seen.map_or(Browser::Closed("the browser was closed before signing in"), |(_, header)| Browser::Done(header)),
            };
            if let Some(header) = music_cookies(&cookies) {
                if seen.as_ref().is_some_and(|(t, _)| t.elapsed() >= Duration::from_secs(4)) {
                    let _ = call("Browser.close");
                    return Browser::Done(header);
                }
                let since = seen.map_or_else(Instant::now, |(t, _)| t);
                seen = Some((since, header));
            }
            // The DevTools port stays open no longer than a sign-in takes.
            if started.elapsed() > SIGN_IN_LIMIT {
                let _ = call("Browser.close");
                return Browser::Closed("signing in took over 15 minutes; try again");
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    })();
    // Closed by DevTools, else ended here; then its profile (it holds the Google session) goes.
    for _ in 0..20 {
        if child.try_wait().ok().flatten().is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    let _ = child.kill();
    let _ = child.wait();
    // The browser's helper processes may hold its files a moment longer.
    for _ in 0..10 {
        if std::fs::remove_dir_all(&dir).is_ok() || !dir.exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    result
}

/// Signs in on a browser page (Chrome or Edge); without one, or when it doesn't start, in RyM's own
/// sign-in window. Returns the cookie header on success.
pub async fn sign_in() -> anyhow::Result<String> {
    match tokio::task::spawn_blocking(browser_sign_in).await? {
        Browser::Done(header) => {
            crate::secret::write_cookie(&header)?;
            Ok(header)
        }
        Browser::Closed(why) => anyhow::bail!(why),
        // The window then; if it fails too, the error says why the browser wasn't used.
        Browser::Unavailable(why) => sign_in_window().await.map_err(|e| e.context(format!("no browser page ({why})"))),
    }
}

/// Opens the sign-in window and waits; returns the cookie header on success.
async fn sign_in_window() -> anyhow::Result<String> {
    let exe = sign_in_program()?;
    // A fresh window each time: the Google session kept from last time (maybe ended, maybe
    // another account) signed straight back in with it and closed the window.
    let _ = std::fs::remove_dir_all(crate::data_dir().join("webview-signin"));
    let status = tokio::process::Command::new(exe)
        .arg("--login")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .await?;
    if !status.success() {
        anyhow::bail!("sign-in window was closed");
    }
    Ok(crate::secret::read_cookie_io()?)
}

#[cfg(test)]
mod tests {
    use super::music_cookies;
    use serde_json::json;

    #[test]
    fn only_music_cookies_once_signed_in() {
        let c = |n: &str, d: &str| json!({ "name": n, "value": format!("v{n}"), "domain": d });
        // Not signed in yet: nothing.
        assert_eq!(music_cookies(&[c("SAPISID", ".youtube.com")]), None);
        let all = [c("SAPISID", ".youtube.com"), c("LOGIN_INFO", ".youtube.com"), c("PREF", "music.youtube.com"), c("SID", ".google.com"), c("X", "www.youtube.com"), c("Y", "youtube.com")];
        // Google's own, www's and youtube.com's host-only cookies aren't sent to music.youtube.com.
        assert_eq!(music_cookies(&all).as_deref(), Some("SAPISID=vSAPISID; LOGIN_INFO=vLOGIN_INFO; PREF=vPREF"));
    }
}
