//! The framework's C owns the keybinds.ini and config.ini [KeyMap] formats
//! (runtime/src/psx_keybinds.c, runtime/src/host_keymap.c). build.rs compiles
//! them in; this module is the only caller. The C keeps global state, so all
//! calls happen on the UI thread (or, in the selftest, on the only thread).

use anyhow::{Context as _, Result, bail, ensure};
use std::ffi::{CStr, CString, c_char, c_int};
use std::path::Path;

unsafe extern "C" {
    fn psx_keybinds_init(exe_path: *const c_char);
    fn psx_keybinds_save() -> c_int;
    fn psx_keybinds_button_count() -> c_int;
    fn psx_keybinds_button_name(button: c_int) -> *const c_char;
    fn psx_keybinds_get_button(player: c_int, button: c_int) -> c_int;
    fn psx_keybinds_set_button(player: c_int, button: c_int, scancode: c_int);
    fn host_keymap_load(config_ini_path: *const c_char);
    fn host_keymap_save(config_ini_path: *const c_char) -> c_int;
    fn setlocale(category: c_int, locale: *const c_char) -> *mut c_char;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn MessageBoxW(hwnd: *mut std::ffi::c_void, text: *const u16, caption: *const u16, kind: u32) -> i32;
}

/// The C opens files with `fopen(char*)`, which the MSVC runtime reads in the
/// ANSI code page unless the locale's code page is UTF-8. Only LC_CTYPE: the C
/// also parses numbers, and a full pt-BR locale would make it expect "1,5".
pub fn use_utf8_paths() {
    const LC_CTYPE: c_int = 2; // MSVC's value
    // SAFETY: a static NUL-terminated string; called at startup, before the
    // UI and gamepad threads exist.
    unsafe { setlocale(LC_CTYPE, c".UTF8".as_ptr()) };
}

/// A plain Windows error box, for failures a player would otherwise never see.
pub fn error_box(caption: &str, text: &str) {
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    const MB_ICONERROR: u32 = 0x10;
    // SAFETY: both strings are NUL-terminated and outlive the call.
    unsafe { MessageBoxW(std::ptr::null_mut(), wide(text).as_ptr(), wide(caption).as_ptr(), MB_ICONERROR) };
}

fn c_path(path: &Path) -> Result<CString> {
    CString::new(path.to_str().context("path is not UTF-8")?).context("path has a NUL")
}

/// Loads `<dir>\keybinds.ini`. Refuses a missing file: the C would write
/// defaults there, and only an explicit save may create it.
pub fn keybinds_load(dir: &Path) -> Result<()> {
    let ini = dir.join("keybinds.ini");
    ensure!(ini.is_file(), "{} does not exist", ini.display());
    // The C derives the ini path from the exe path it is given.
    let exe = c_path(&dir.join("launcher.exe"))?;
    // SAFETY: NUL-terminated path; the C keeps no pointer to it (it copies).
    unsafe { psx_keybinds_init(exe.as_ptr()) };
    Ok(())
}

/// Like keybinds_load, but a missing file is written from what the C holds
/// (its defaults, and any change made since): the first save of the Controls window.
pub fn keybinds_load_or_create(dir: &Path) -> Result<()> {
    let ini = dir.join("keybinds.ini");
    let exe = c_path(&dir.join("launcher.exe"))?;
    // SAFETY: as in keybinds_load.
    unsafe { psx_keybinds_init(exe.as_ptr()) };
    ensure!(ini.is_file(), "could not write {}", ini.display());
    Ok(())
}

pub fn keybinds_save() -> Result<()> {
    // SAFETY: no arguments; runs after keybinds_load on the same thread.
    ensure!(unsafe { psx_keybinds_save() } != 0, "could not write keybinds.ini");
    Ok(())
}

pub fn keymap_load(config_ini: &Path) -> Result<()> {
    let p = c_path(config_ini)?;
    // SAFETY: NUL-terminated path, only read during the call.
    unsafe { host_keymap_load(p.as_ptr()) };
    Ok(())
}

pub fn keymap_save(config_ini: &Path) -> Result<()> {
    let p = c_path(config_ini)?;
    // SAFETY: as in keymap_load.
    ensure!(unsafe { host_keymap_save(p.as_ptr()) } != 0, "host_keymap_save failed for {}", config_ini.display());
    Ok(())
}

/// `--selftest controls DIR`: on a private copy of DIR's keybinds.ini (and
/// config.ini when present), checks that loading and saving changes no byte,
/// and that changing one button changes exactly one line. Never touches DIR.
pub fn selftest_controls(dir: &Path) -> Result<()> {
    let src = dir.join("keybinds.ini");
    let original = std::fs::read(&src).with_context(|| format!("reading {}", src.display()))?;
    let work = std::env::temp_dir().join(format!("psx-launcher-selftest-{}", std::process::id()));
    std::fs::create_dir_all(&work)?;
    let result = (|| {
        let ini = work.join("keybinds.ini");
        std::fs::write(&ini, &original)?;
        keybinds_load(&work)?;
        keybinds_save()?;
        let resaved = std::fs::read(&ini)?;
        if resaved != original {
            bail!("keybinds.ini changed on load+save:\n--- before\n{}\n--- after\n{}",
                String::from_utf8_lossy(&original), String::from_utf8_lossy(&resaved));
        }

        // SAFETY: plain getters/setters on the C's state loaded above; the
        // name pointer is a static string.
        let name = unsafe {
            let count = psx_keybinds_button_count();
            ensure!(count > 0, "no buttons");
            let name = CStr::from_ptr(psx_keybinds_button_name(0)).to_string_lossy().into_owned();
            // A key no player uses (F1..F12, Print Screen, Scroll Lock, Pause):
            // setting a used one would also clear it elsewhere.
            let used = |key| (1..=5).any(|player| (0..count).any(|b| psx_keybinds_get_button(player, b) == key));
            let Some(new) = (58..=72).rev().find(|&key| !used(key)) else { bail!("every candidate key is bound") };
            psx_keybinds_set_button(1, 0, new);
            name
        };
        keybinds_save()?;
        let changed = std::fs::read_to_string(&ini)?;
        let before = String::from_utf8_lossy(&original);
        let diff: Vec<_> = before.lines().zip(changed.lines()).filter(|(a, b)| a != b).collect();
        ensure!(before.lines().count() == changed.lines().count(), "line count changed");
        ensure!(diff.len() == 1, "expected one changed line for {name}, got {}", diff.len());
        ensure!(diff[0].1.trim_start().to_ascii_lowercase().starts_with(&name), "changed line is not {name}: {}", diff[0].1);

        let cfg_src = dir.join("config.ini");
        if cfg_src.exists() {
            let cfg_original = std::fs::read(&cfg_src)?;
            let cfg = work.join("config.ini");
            std::fs::write(&cfg, &cfg_original)?;
            // The C rewrites [KeyMap] in its own layout at the end of the file,
            // so the first save may move it; after that it must be stable.
            keymap_load(&cfg)?;
            keymap_save(&cfg)?;
            let normalized = std::fs::read(&cfg)?;
            keymap_load(&cfg)?;
            keymap_save(&cfg)?;
            ensure!(std::fs::read(&cfg)? == normalized, "config.ini [KeyMap] is not stable across load+save");
        }
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&work);
    result
}

#[cfg(test)]
mod tests {
    #[test]
    fn fixtures_round_trip_through_the_c() {
        let _c = crate::controls::adapter();
        super::use_utf8_paths();
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        super::selftest_controls(&dir).unwrap();
    }

    /// The game's runtime binds Rewind to F8 by default (host_keymap.c, with
    /// the framework's rewind); the launcher must show and save the same.
    #[test]
    fn rewind_defaults_to_f8() {
        let _c = crate::controls::adapter();
        let dir = std::env::temp_dir().join(format!("psx-launcher-rewind-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ini = dir.join("config.ini");
        super::keymap_load(&ini).unwrap();
        super::keymap_save(&ini).unwrap();
        let saved = std::fs::read_to_string(&ini).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(saved.lines().any(|l| l.replace(' ', "") == "Rewind=F8"), "{saved}");
    }
}
