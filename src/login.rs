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

/// A sign-in browser profile left by a sign-in that never ended (RyM closed or crashed meanwhile):
/// it holds the Google session signed in there.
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

/// The browser's DevTools over two pipes only it and RyM hold (one JSON message, then a zero byte).
struct DevTools {
    to: std::io::PipeWriter,
    from: std::sync::mpsc::Receiver<serde_json::Value>,
    id: u64,
}

impl DevTools {
    fn new(to: std::io::PipeWriter, from: std::io::PipeReader) -> DevTools {
        let (send, got) = std::sync::mpsc::channel();
        // A thread of its own, so a browser that never answers can be given up on.
        std::thread::spawn(move || {
            use std::io::BufRead;
            for message in std::io::BufReader::new(from).split(0) {
                let Ok(message) = message else { break };
                if let Ok(v) = serde_json::from_slice(&message)
                    && send.send(v).is_err()
                {
                    break;
                }
            }
        });
        DevTools { to, from: got, id: 0 }
    }

    fn call(&mut self, method: &str) -> Result<serde_json::Value, String> {
        use std::io::Write;
        self.id += 1;
        write!(self.to, "{}\0", serde_json::json!({ "id": self.id, "method": method })).map_err(|e| e.to_string())?;
        loop {
            let v = self.from.recv_timeout(std::time::Duration::from_secs(20)).map_err(|_| "the browser didn't answer".to_string())?;
            if v["id"] == self.id {
                return Ok(v);
            }
        }
    }
}

/// The browser on a profile of its own at `dir`.
fn browser_command(exe: &std::path::Path, dir: &std::path::Path, args: &[&str]) -> std::process::Command {
    let mut command = std::process::Command::new(exe);
    command
        .arg(format!("--user-data-dir={}", dir.display()))
        // Device-bound sessions off, as in the window (a copied session would die in minutes).
        .args(["--no-first-run", "--no-default-browser-check", "--disable-features=EnableBoundSessionCredentials,DeviceBoundSessions"])
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    command
}

/// Starts the browser; the second value connects to its DevTools.
#[cfg(windows)]
fn start_browser(exe: &std::path::Path, dir: &std::path::Path, args: &[&str]) -> std::io::Result<(std::process::Child, impl FnOnce() -> Result<DevTools, String>)> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::{HANDLE_FLAG_INHERIT, SetHandleInformation};
    let (their_in, our_out) = std::io::pipe()?;
    let (our_in, their_out) = std::io::pipe()?;
    let theirs = [their_in.as_raw_handle(), their_out.as_raw_handle()];
    for handle in theirs {
        if unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) } == 0 {
            return Err(std::io::Error::last_os_error());
        }
    }
    let child = browser_command(exe, dir, args)
        .arg("--remote-debugging-pipe")
        // What it reads from, then what it writes to.
        .arg(format!("--remote-debugging-io-pipes={},{}", theirs[0] as usize, theirs[1] as usize))
        .spawn()?;
    // The browser holds its own copies now; ours would keep the pipe open after it closed.
    drop((their_in, their_out));
    Ok((child, move || {
        let mut tools = DevTools::new(our_out, our_in);
        tools.call("Browser.getVersion")?;
        Ok(tools)
    }))
}

/// Starts the browser; the second value connects to its DevTools. Chromium takes them on its
/// descriptors 3 (what it reads) and 4 (what it writes).
#[cfg(unix)]
fn start_browser(exe: &std::path::Path, dir: &std::path::Path, args: &[&str]) -> std::io::Result<(std::process::Child, impl FnOnce() -> Result<DevTools, String>)> {
    use std::os::fd::AsRawFd;
    use std::os::unix::process::CommandExt;
    let (their_in, our_out) = std::io::pipe()?;
    let (our_in, their_out) = std::io::pipe()?;
    let theirs = [their_in.as_raw_fd(), their_out.as_raw_fd()];
    let mut command = browser_command(exe, dir, args);
    command.arg("--remote-debugging-pipe");
    // SAFETY: only fcntl and dup2 run between fork and exec, both safe there.
    unsafe {
        command.pre_exec(move || {
            // Out of the way first: an end may itself sit on 3 or 4.
            let high = theirs.map(|fd| libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 10));
            // dup2's copies stay open across exec; everything else here closes.
            if high.contains(&-1) || libc::dup2(high[0], 3) == -1 || libc::dup2(high[1], 4) == -1 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let child = command.spawn()?;
    // The browser holds its own copies now; ours would keep the pipe open after it closed.
    drop((their_in, their_out));
    Ok((child, move || {
        let mut tools = DevTools::new(our_out, our_in);
        tools.call("Browser.getVersion")?;
        Ok(tools)
    }))
}

/// Closes the sign-in browser (waiting a moment for it to leave by itself) and removes its
/// profile, which holds the Google session.
fn end_browser(mut child: std::process::Child, dir: &std::path::Path) {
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
        if std::fs::remove_dir_all(dir).is_ok() || !dir.exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
}

/// The signed-in cookie header from a Firefox profile. Firefox keeps cookies unencrypted in
/// SQLite; a copy (made in `scratch`) is read, as a running browser holds the file locked.
#[cfg(all(unix, not(target_os = "macos")))]
fn firefox_cookies(profile: &std::path::Path, scratch: &std::path::Path) -> Option<String> {
    let copy = scratch.join("peek.sqlite");
    // The write-ahead log holds what was set last.
    let forget = || ["", "-wal", "-shm"].iter().for_each(|end| _ = std::fs::remove_file(scratch.join(format!("peek.sqlite{end}"))));
    forget();
    std::fs::copy(profile.join("cookies.sqlite"), &copy).ok()?;
    let _ = std::fs::copy(profile.join("cookies.sqlite-wal"), scratch.join("peek.sqlite-wal"));
    // YouTube's only, outside containers and private windows.
    let query = "select name, value, host as domain from moz_cookies where host like '%youtube.com' and originAttributes = ''";
    let out = std::process::Command::new("sqlite3").arg("-json").arg(&copy).arg(query).output();
    // It holds every site's cookies: gone before anything else happens.
    forget();
    let out = out.ok()?;
    music_cookies(&serde_json::from_slice::<Vec<serde_json::Value>>(&out.stdout).ok()?)
}

/// The user's own Firefox profile: the one whose cookies changed last.
/// shortcut: with several profiles in use this may pick another one; ask then.
#[cfg(all(unix, not(target_os = "macos")))]
fn firefox_profile() -> Option<std::path::PathBuf> {
    let home = std::path::PathBuf::from(std::env::var_os("HOME")?);
    let changed = |dir: &std::path::Path| {
        ["cookies.sqlite", "cookies.sqlite-wal"].iter().filter_map(|f| std::fs::metadata(dir.join(f)).and_then(|m| m.modified()).ok()).max()
    };
    [".config/mozilla/firefox", ".mozilla/firefox"]
        .iter()
        .filter_map(|root| std::fs::read_dir(home.join(root)).ok())
        .flatten()
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|dir| dir.join("cookies.sqlite").is_file())
        .max_by_key(|dir| changed(dir))
}

/// Without Chrome or Edge: the sign-in page in the user's own Firefox, with the accounts it has.
/// Already signed in there, the cookies are taken at once; else once the sign-in is done.
#[cfg(all(unix, not(target_os = "macos")))]
fn firefox_sign_in() -> Browser {
    use std::os::unix::fs::DirBuilderExt;
    use std::process::Stdio;
    use std::time::{Duration, Instant};
    if std::process::Command::new("sqlite3").arg("-version").output().is_err() {
        return Browser::Unavailable("Firefox sign-in needs sqlite3 installed".into());
    }
    let spawned = std::process::Command::new("firefox").arg(SIGN_IN).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    match spawned {
        // It is the user's browser: left open, only reaped when it ends.
        Ok(mut child) => _ = std::thread::spawn(move || child.wait()),
        Err(e) => return Browser::Unavailable(format!("no Chrome, Edge or Firefox: {e}")),
    }
    let scratch = crate::data_dir().join("browser-signin");
    clean_leftovers();
    if let Err(e) = std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&scratch) {
        return Browser::Unavailable(e.to_string());
    }
    let started = Instant::now();
    // shortcut: closing the page isn't noticed; RyM waits out the time limit then.
    let result = loop {
        // Time for the page to load and Google to refresh the session.
        std::thread::sleep(Duration::from_secs(5));
        if let Some(header) = firefox_profile().and_then(|profile| firefox_cookies(&profile, &scratch)) {
            break Browser::Done(header);
        }
        // Shorter than a browser of RyM's own: a closed page can't be seen from here.
        if started.elapsed() > Duration::from_secs(5 * 60) {
            break Browser::Closed("not signed in to YouTube Music in Firefox after 5 minutes; try again");
        }
    };
    let _ = std::fs::remove_dir_all(&scratch);
    result
}

/// Signs in on a Chrome or Edge page of its own: a fresh profile (any account can sign in, nothing
/// of the user's browser is touched), whose cookies RyM reads through its DevTools.
fn browser_sign_in() -> Browser {
    use std::time::{Duration, Instant};
    let Some(exe) = chromium() else {
        #[cfg(all(unix, not(target_os = "macos")))]
        return firefox_sign_in();
        #[cfg(not(all(unix, not(target_os = "macos"))))]
        return Browser::Unavailable("no Chrome or Edge".into());
    };
    let dir = crate::data_dir().join("browser-signin");
    clean_leftovers();
    if let Err(e) = std::fs::create_dir_all(&dir) {
        return Browser::Unavailable(e.to_string());
    }
    let (child, connect) = match start_browser(&exe, &dir, &[SIGN_IN]) {
        Ok(started) => started,
        Err(e) => return Browser::Unavailable(format!("{}: {e}", exe.display())),
    };
    let result = (|| {
        let started = Instant::now();
        let mut devtools = match connect() {
            Ok(tools) => tools,
            Err(why) => return Browser::Unavailable(why),
        };
        let mut call = |method: &str| devtools.call(method);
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
            // The browser stays open for RyM no longer than a sign-in takes.
            if started.elapsed() > SIGN_IN_LIMIT {
                let _ = call("Browser.close");
                return Browser::Closed("signing in took over 15 minutes; try again");
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    })();
    // Closed by DevTools, else ended here.
    end_browser(child, &dir);
    result
}

/// Signs in on a browser page (Chrome or Edge, or Firefox on Linux); without one, or when it doesn't start, in RyM's own
/// sign-in window. Returns the cookie header on success.
pub async fn sign_in() -> anyhow::Result<String> {
    // A thread of its own: a runtime waits for its blocking tasks when the app quits.
    let (send, got) = tokio::sync::oneshot::channel();
    std::thread::spawn(move || _ = send.send(browser_sign_in()));
    match got.await? {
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

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn reads_a_firefox_profile_once_signed_in() {
        let dir = std::env::temp_dir().join(format!("rym-firefox-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let sql = |q: &str| assert!(std::process::Command::new("sqlite3").arg(dir.join("cookies.sqlite")).arg(q).status().unwrap().success());
        sql("create table moz_cookies (name text, value text, host text, originAttributes text); insert into moz_cookies values ('SAPISID', 'a', '.youtube.com', ''), ('other', 'x', '.google.com', '')");
        assert_eq!(super::firefox_cookies(&dir, &dir), None);
        sql("insert into moz_cookies values ('LOGIN_INFO', 'b', '.youtube.com', '')");
        assert_eq!(super::firefox_cookies(&dir, &dir).as_deref(), Some("SAPISID=a; LOGIN_INFO=b"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
    use serde_json::json;

    #[test]
    fn devtools_over_pipes_takes_its_own_answer() {
        use std::io::{BufRead, Write};
        let (their_in, our_out) = std::io::pipe().unwrap();
        let (our_in, mut their_out) = std::io::pipe().unwrap();
        let browser = std::thread::spawn(move || {
            let mut asked = Vec::new();
            std::io::BufReader::new(their_in).read_until(0, &mut asked).unwrap();
            assert_eq!(asked.pop(), Some(0), "a message ends with a zero byte");
            let asked: serde_json::Value = serde_json::from_slice(&asked).unwrap();
            assert_eq!(asked["method"], "Storage.getCookies");
            // An event and another call's answer come first.
            write!(their_out, "{{\"method\":\"x\"}}\0{{\"id\":99}}\0{{\"id\":1,\"result\":7}}\0").unwrap();
        });
        let mut tools = super::DevTools::new(our_out, our_in);
        assert_eq!(tools.call("Storage.getCookies").unwrap()["result"], 7);
        browser.join().unwrap();
        assert!(tools.call("Storage.getCookies").is_err(), "a closed browser is an error, not a wait");
    }

    #[cfg(unix)]
    #[test]
    fn a_browser_is_handed_the_pipes_as_3_and_4() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("rym-pipes-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("browser");
        // Stands in for Chromium: one request read from 3, its answer written to 4.
        std::fs::write(&exe, "#!/bin/bash\nread -r -d '' _ <&3\nprintf '{\"id\":1}\\0' >&4\n").unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o700)).unwrap();
        let (mut child, connect) = super::start_browser(&exe, &dir, &[]).unwrap();
        let answered = connect().map(|_| ());
        let _ = child.wait();
        let _ = std::fs::remove_dir_all(&dir);
        answered.unwrap();
    }

    #[test]
    #[ignore = "starts a real browser"]
    fn a_real_browser_answers_over_the_pipes() {
        let exe = super::chromium().expect("Chrome or Edge");
        let dir = std::env::temp_dir().join(format!("rym-devtools-test-{}", std::process::id()));
        let (mut child, connect) = super::start_browser(&exe, &dir, &["--headless=new", "about:blank"]).unwrap();
        let answer = connect().and_then(|mut t| {
            let cookies = t.call("Storage.getCookies")?;
            let _ = t.call("Browser.close");
            Ok(cookies)
        });
        let _ = child.kill();
        let _ = child.wait();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(answer.expect("no answer")["result"]["cookies"].is_array());
    }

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
