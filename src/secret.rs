//! The Google sign-in, kept so that only you can read it.
//! - Windows: encrypted with DPAPI, tied to your Windows account (`cookie.bin`); another account
//!   or another PC can't open it.
//! - Linux: a file only your user can read (`cookie.txt`, mode 0600).
//!
//! An old plain `cookie.txt` on Windows is encrypted the first time it's read, then deleted.

use std::path::PathBuf;

fn sealed_path() -> PathBuf {
    crate::data_dir().join("cookie.bin")
}

/// The saved cookie header, if signed in.
pub fn read_cookie() -> Option<String> {
    #[cfg(windows)]
    {
        if let Some(text) = std::fs::read(sealed_path()).ok().and_then(|b| dpapi::unprotect(&b)).and_then(|b| String::from_utf8(b).ok()) {
            return Some(text).filter(|t| !t.trim().is_empty());
        }
        // An old plain file: sealed now, the plain one goes.
        let plain = std::fs::read_to_string(crate::cookie_path()).ok().filter(|t| !t.trim().is_empty())?;
        if write_cookie(&plain).is_ok() {
            let _ = std::fs::remove_file(crate::cookie_path());
        }
        Some(plain)
    }
    #[cfg(not(windows))]
    std::fs::read_to_string(crate::cookie_path()).ok().filter(|t| !t.trim().is_empty())
}

/// Saves the cookie header (sealed on Windows, owner-only on Linux).
pub fn write_cookie(text: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(crate::data_dir())?;
    #[cfg(windows)]
    {
        let sealed = dpapi::protect(text.as_bytes()).ok_or_else(|| std::io::Error::other("DPAPI couldn't encrypt the sign-in"))?;
        crate::write_atomic(&sealed_path(), sealed)?;
        let _ = std::fs::remove_file(crate::cookie_path());
        Ok(())
    }
    #[cfg(not(windows))]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(crate::cookie_path())?;
        f.write_all(text.as_bytes())?;
        // An older file made before this keeps its old mode: set it again.
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(crate::cookie_path(), std::fs::Permissions::from_mode(0o600))
    }
}

/// Another secret (the AI's API key): sealed with DPAPI on Windows (`<name>.bin`), owner-only on
/// Linux (`<name>.txt`). Empty text removes it.
pub fn write_named(name: &str, text: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(crate::data_dir())?;
    let sealed = crate::data_dir().join(format!("{name}.bin"));
    let plain = crate::data_dir().join(format!("{name}.txt"));
    if text.trim().is_empty() {
        let _ = std::fs::remove_file(&sealed);
        let _ = std::fs::remove_file(&plain);
        return Ok(());
    }
    #[cfg(windows)]
    {
        let bytes = dpapi::protect(text.trim().as_bytes()).ok_or_else(|| std::io::Error::other("DPAPI couldn't encrypt it"))?;
        crate::write_atomic(&sealed, bytes)
    }
    #[cfg(not(windows))]
    {
        use std::io::Write;
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let _ = sealed;
        let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&plain)?;
        f.write_all(text.trim().as_bytes())?;
        std::fs::set_permissions(&plain, std::fs::Permissions::from_mode(0o600))
    }
}

/// A secret saved by [`write_named`], if there is one.
pub fn read_named(name: &str) -> Option<String> {
    #[cfg(windows)]
    let text = std::fs::read(crate::data_dir().join(format!("{name}.bin"))).ok().and_then(|b| dpapi::unprotect(&b)).and_then(|b| String::from_utf8(b).ok());
    #[cfg(not(windows))]
    let text = std::fs::read_to_string(crate::data_dir().join(format!("{name}.txt"))).ok();
    text.map(|t| t.trim().to_string()).filter(|t| !t.is_empty())
}

/// Signs out: the saved sign-in is gone (both the sealed and any plain file).
pub fn forget_cookie() {
    let _ = std::fs::remove_file(sealed_path());
    let _ = std::fs::remove_file(crate::cookie_path());
    // The plain copy yt-dlp reads, and the sign-in window's profile: both hold the session too.
    let _ = std::fs::remove_file(crate::data_dir().join("cookies-ytdlp.txt"));
    let _ = std::fs::remove_dir_all(crate::data_dir().join("webview-signin"));
    // After the sign-in is gone, so a token being made now isn't saved again.
    crate::bgutil::forget();
    // Another account may not be Premium.
    crate::innertube::forget_account();
}

/// [`read_cookie`] shaped like `fs::read_to_string` (NotFound when signed out).
pub fn read_cookie_io() -> std::io::Result<String> {
    read_cookie().ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "not signed in"))
}

pub fn has_cookie() -> bool {
    read_cookie().is_some()
}

/// Renews the saved Google session the way a browser keeps it alive: Google's RotateCookies
/// gives a new `__Secure-1PSIDTS` (and friends), which go into the saved cookie. Without it the
/// session ends after a while and YouTube answers "You must be signed in". Ok(true): renewed.
pub async fn renew_cookie() -> anyhow::Result<bool> {
    let Some(cookie) = read_cookie() else { return Ok(false) };
    let answer = reqwest::Client::new()
        .post("https://accounts.google.com/RotateCookies")
        .header("Cookie", &cookie)
        .header("Content-Type", "application/json")
        .header("Origin", "https://accounts.google.com")
        .body(r#"[000,"-0000000000000000000"]"#)
        .send()
        .await?;
    if !answer.status().is_success() {
        anyhow::bail!("Google said {} to renewing the sign-in", answer.status());
    }
    let set: Vec<String> = answer.headers().get_all(reqwest::header::SET_COOKIE).iter().filter_map(|v| v.to_str().ok().map(String::from)).collect();
    let renewed = merge_set_cookies(&cookie, &set);
    if renewed == cookie {
        return Ok(false);
    }
    write_cookie(&renewed)?;
    Ok(true)
}

/// The cookie header with the new values of the `Set-Cookie` answers it already has.
fn merge_set_cookies(header: &str, set: &[String]) -> String {
    let fresh: Vec<(&str, &str)> = set.iter().filter_map(|c| c.split(';').next()?.trim().split_once('=')).collect();
    header
        .split(';')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(|pair| match pair.split_once('=') {
            Some((name, _)) => fresh.iter().find(|(n, _)| *n == name).map_or(pair.to_string(), |(n, v)| format!("{n}={v}")),
            None => pair.to_string(),
        })
        .collect::<Vec<_>>()
        .join("; ")
}

#[cfg(test)]
mod renew_tests {
    #[test]
    fn new_values_replace_old_ones() {
        let set = vec!["__Secure-1PSIDTS=new1; Domain=.google.com; Path=/; Secure".to_string(), "OTHER=x; Path=/".to_string()];
        assert_eq!(super::merge_set_cookies("SID=a; __Secure-1PSIDTS=old; SAPISID=b", &set), "SID=a; __Secure-1PSIDTS=new1; SAPISID=b");
    }
}

#[cfg(windows)]
mod dpapi {
    #[repr(C)]
    struct Blob {
        len: u32,
        data: *mut u8,
    }

    #[link(name = "crypt32")]
    unsafe extern "system" {
        fn CryptProtectData(input: *const Blob, description: *const u16, entropy: *const Blob, reserved: *const u8, prompt: *const u8, flags: u32, output: *mut Blob) -> i32;
        fn CryptUnprotectData(input: *const Blob, description: *mut *mut u16, entropy: *const Blob, reserved: *const u8, prompt: *const u8, flags: u32, output: *mut Blob) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LocalFree(mem: *mut u8) -> *mut u8;
    }

    /// No UI may ever appear (the apps call this at start).
    const UI_FORBIDDEN: u32 = 0x1;

    /// Extra entropy: RyM's own, so another program running as you can't open it by asking
    /// DPAPI alone without knowing it.
    const ENTROPY: &[u8] = b"RyM sign-in v1";

    fn call(input: &[u8], seal: bool) -> Option<Vec<u8>> {
        let inp = Blob { len: input.len() as u32, data: input.as_ptr() as *mut u8 };
        let ent = Blob { len: ENTROPY.len() as u32, data: ENTROPY.as_ptr() as *mut u8 };
        let mut out = Blob { len: 0, data: std::ptr::null_mut() };
        // SAFETY: the blobs point at live slices for the call; DPAPI allocates `out` with
        // LocalAlloc, which is copied and freed below.
        unsafe {
            let ok = if seal {
                CryptProtectData(&inp, std::ptr::null(), &ent, std::ptr::null(), std::ptr::null(), UI_FORBIDDEN, &mut out)
            } else {
                CryptUnprotectData(&inp, std::ptr::null_mut(), &ent, std::ptr::null(), std::ptr::null(), UI_FORBIDDEN, &mut out)
            };
            if ok == 0 || out.data.is_null() {
                return None;
            }
            let bytes = std::slice::from_raw_parts(out.data, out.len as usize).to_vec();
            LocalFree(out.data);
            Some(bytes)
        }
    }

    pub fn protect(plain: &[u8]) -> Option<Vec<u8>> {
        call(plain, true)
    }

    pub fn unprotect(sealed: &[u8]) -> Option<Vec<u8>> {
        call(sealed, false)
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn seals_and_opens() {
            let text = b"SAPISID=abc; __Secure-3PSID=xyz";
            let sealed = super::protect(text).expect("sealed");
            assert!(!sealed.windows(6).any(|w| w == b"SAPISI"), "plain text must not show in the sealed bytes");
            assert_eq!(super::unprotect(&sealed).as_deref(), Some(&text[..]));
            // Tampered bytes don't open.
            let mut bad = sealed.clone();
            let last = bad.len() - 1;
            bad[last] ^= 0xff;
            assert!(super::unprotect(&bad).is_none());
        }
    }
}

#[cfg(test)]
mod renew_live {
    /// Renews the real saved sign-in, then asks for the account: `cargo test --lib renew_live -- --ignored --nocapture`.
    #[tokio::test]
    #[ignore]
    async fn renew_then_account() {
        println!("renew: {:?}", super::renew_cookie().await);
        let api = crate::api::Api::with_cookie(super::read_cookie().unwrap()).await.unwrap();
        println!("account: {:?}", api.account().await.map(|a| a.name.len()));
    }
}
