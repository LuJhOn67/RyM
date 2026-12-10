//! Windows: the picked app icon written into RyM's own .exe, so Explorer, the desktop and a
//! taskbar pin all show it, with no extra shortcut. The running .exe can't be written, so a copy
//! gets the new icon and takes its place (the running one renamed aside, as updates do).

/// RT_GROUP_ICON: the list of pictures (side in pixels, PNG bytes) and the RT_ICON id of each.
pub fn group(pngs: &[(u32, Vec<u8>)], ids: &[u16]) -> Vec<u8> {
    let mut g = vec![0, 0, 1, 0];
    g.extend((pngs.len() as u16).to_le_bytes());
    for ((side, png), id) in pngs.iter().zip(ids) {
        let side = if *side >= 256 { 0 } else { *side as u8 };
        g.extend([side, side, 0, 0]);
        g.extend(1u16.to_le_bytes());
        g.extend(32u16.to_le_bytes());
        g.extend((png.len() as u32).to_le_bytes());
        g.extend(id.to_le_bytes());
    }
    g
}

/// The RT_ICON ids an RT_GROUP_ICON lists.
pub fn ids_in(group: &[u8]) -> Vec<u16> {
    let n = group.get(4..6).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]) as usize);
    (0..n).filter_map(|i| group.get(6 + i * 14 + 12..6 + i * 14 + 14).map(|b| u16::from_le_bytes([b[0], b[1]]))).collect()
}

#[cfg(windows)]
const RT_ICON: *const u16 = 3 as _;
#[cfg(windows)]
const RT_GROUP_ICON: *const u16 = 14 as _;

/// The icon group's language and its pictures' ids in the .exe at `wide` (a 0-ended path).
#[cfg(windows)]
unsafe fn current(wide: &[u16]) -> Option<(u16, Vec<u16>)> {
    use windows_sys::Win32::Foundation::*;
    use windows_sys::Win32::System::LibraryLoader::*;
    unsafe extern "system" fn first(_: HMODULE, _: *const u16, _: *const u16, lang: u16, out: isize) -> windows_sys::core::BOOL {
        unsafe { *(out as *mut u16) = lang };
        0
    }
    unsafe {
        let m = LoadLibraryExW(wide.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE);
        if m.is_null() {
            return None;
        }
        let mut lang = 0u16;
        EnumResourceLanguagesW(m, RT_GROUP_ICON, 1 as _, Some(first), &mut lang as *mut u16 as isize);
        let r = FindResourceExW(m, RT_GROUP_ICON, 1 as _, lang);
        let found = (!r.is_null())
            .then(|| (LockResource(LoadResource(m, r)) as *const u8, SizeofResource(m, r) as usize))
            .filter(|(p, _)| !p.is_null())
            .map(|(p, n)| (lang, ids_in(std::slice::from_raw_parts(p, n))));
        FreeLibrary(m);
        found
    }
}

/// Puts `pngs` (biggest first) into this program's .exe as its icon.
#[cfg(windows)]
pub fn apply(pngs: &[(u32, Vec<u8>)]) -> anyhow::Result<()> {
    let exe = std::env::current_exe()?;
    let tmp = exe.with_extension("rym-icon");
    std::fs::copy(&exe, &tmp)?;
    let bytes = write(&tmp, pngs).and_then(|()| Ok(std::fs::read(&tmp)?));
    let _ = std::fs::remove_file(&tmp);
    crate::updates::replace(&exe, &bytes?)?;
    // Explorer shows the new icon now, not its cached one.
    unsafe {
        windows_sys::Win32::UI::Shell::SHChangeNotify(
            windows_sys::Win32::UI::Shell::SHCNE_ASSOCCHANGED as i32,
            windows_sys::Win32::UI::Shell::SHCNF_IDLIST,
            std::ptr::null(),
            std::ptr::null(),
        )
    };
    Ok(())
}

#[cfg(not(windows))]
pub fn apply(_: &[(u32, Vec<u8>)]) -> anyhow::Result<()> {
    anyhow::bail!("only Windows keeps the icon in the program")
}

/// Writes `pngs` as the icon of the .exe at `path` (not running).
#[cfg(windows)]
fn write(path: &std::path::Path, pngs: &[(u32, Vec<u8>)]) -> anyhow::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::LibraryLoader::*;
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    unsafe {
        (|| {
            let (lang, old) = current(&wide).ok_or_else(|| anyhow::anyhow!("the .exe has no icon"))?;
            // The old pictures' ids reused, new ones after them; the old ones left over deleted.
            let mut ids = old.clone();
            let mut next = old.iter().max().copied().unwrap_or(0) + 1;
            while ids.len() < pngs.len() {
                ids.push(next);
                next += 1;
            }
            let h = BeginUpdateResourceW(wide.as_ptr(), 0);
            if h.is_null() {
                anyhow::bail!("can't write the .exe: {}", std::io::Error::last_os_error());
            }
            let mut ok = true;
            for (i, id) in ids.iter().enumerate() {
                let (p, n) = pngs.get(i).map_or((std::ptr::null(), 0), |(_, b)| (b.as_ptr(), b.len() as u32));
                ok &= UpdateResourceW(h, RT_ICON, *id as usize as _, lang, p as _, n) != 0;
            }
            let g = group(pngs, &ids);
            ok &= UpdateResourceW(h, RT_GROUP_ICON, 1 as _, lang, g.as_ptr() as _, g.len() as u32) != 0;
            if EndUpdateResourceW(h, !ok as _) == 0 || !ok {
                anyhow::bail!("can't write the .exe's icon: {}", std::io::Error::last_os_error());
            }
            Ok(())
        })()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_group_lists_each_picture_under_its_id() {
        let pngs = vec![(256, vec![1u8; 300]), (32, vec![2u8; 40])];
        let g = super::group(&pngs, &[7, 9]);
        assert_eq!(g.len(), 6 + 2 * 14);
        assert_eq!(super::ids_in(&g), vec![7, 9]);
        // 256 is written as 0; the size in bytes follows planes and bits.
        assert_eq!(&g[6..8], &[0, 0]);
        assert_eq!(&g[6 + 14..6 + 16], &[32, 32]);
        assert_eq!(u32::from_le_bytes(g[6 + 8..6 + 12].try_into().unwrap()), 300);
    }

    /// On a copy of a built RyM-Slint.exe: `cargo test --lib exe_gets -- --ignored`.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn exe_gets_the_new_icon() {
        use std::os::windows::ffi::OsStrExt;
        let built = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/release/RyM-Slint.exe");
        let copy = std::env::temp_dir().join("rym-icon-test.exe");
        std::fs::copy(&built, &copy).unwrap();
        let wide: Vec<u16> = copy.as_os_str().encode_wide().chain([0]).collect();
        let before = unsafe { super::current(&wide) }.unwrap();
        let pngs: Vec<(u32, Vec<u8>)> = [256u32, 48, 32, 16].iter().map(|n| (*n, vec![*n as u8; 100 + *n as usize])).collect();
        for _ in 0..2 {
            super::write(&copy, &pngs).unwrap();
        }
        let after = unsafe { super::current(&wide) }.unwrap();
        let _ = std::fs::remove_file(&copy);
        eprintln!("before {before:?} after {after:?}");
        assert_eq!(after.0, before.0);
        assert_eq!(after.1.len(), 4);
    }
}
