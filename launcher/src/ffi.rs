//! The framework's C owns the keybinds.ini and config.ini [KeyMap] formats
//! (runtime/src/psx_keybinds.c, runtime/src/host_keymap.c). build.rs compiles
//! them in; this module is the only caller. The C keeps global state, so all
//! calls happen on the UI thread.

use anyhow::{Context as _, Result, bail, ensure};
use std::ffi::{CStr, CString, c_char, c_int};
use std::path::Path;

unsafe extern "C" {
    fn psx_keybinds_init(exe_path: *const c_char);
    fn psx_keybinds_save();
    fn psx_keybinds_button_count() -> c_int;
    fn psx_keybinds_button_name(button: c_int) -> *const c_char;
    fn psx_keybinds_get_button(player: c_int, button: c_int) -> c_int;
    fn psx_keybinds_set_button(player: c_int, button: c_int, scancode: c_int);
    fn host_keymap_load(config_ini_path: *const c_char);
    fn host_keymap_save(config_ini_path: *const c_char) -> c_int;
}

fn c_path(path: &Path) -> Result<CString> {
    CString::new(path.to_str().context("path is not UTF-8")?).context("path has a NUL")
}

/// Loads `<dir>\keybinds.ini` (the C writes defaults when it is missing).
pub fn keybinds_load(dir: &Path) -> Result<()> {
    // The C derives the ini path from the exe path it is given.
    let exe = c_path(&dir.join("launcher.exe"))?;
    unsafe { psx_keybinds_init(exe.as_ptr()) };
    Ok(())
}

pub fn keybinds_save() {
    unsafe { psx_keybinds_save() };
}

pub fn keymap_load(config_ini: &Path) -> Result<()> {
    let p = c_path(config_ini)?;
    unsafe { host_keymap_load(p.as_ptr()) };
    Ok(())
}

pub fn keymap_save(config_ini: &Path) -> Result<()> {
    let p = c_path(config_ini)?;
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
        keybinds_save();
        let resaved = std::fs::read(&ini)?;
        if resaved != original {
            bail!("keybinds.ini changed on load+save:\n--- before\n{}\n--- after\n{}",
                String::from_utf8_lossy(&original), String::from_utf8_lossy(&resaved));
        }

        let count = unsafe { psx_keybinds_button_count() };
        ensure!(count > 0, "no buttons");
        let name = unsafe { CStr::from_ptr(psx_keybinds_button_name(0)) }.to_string_lossy().into_owned();
        let old = unsafe { psx_keybinds_get_button(1, 0) };
        // SDL_SCANCODE_F12 = 69: unlikely to be the current binding.
        let new = if old == 69 { 68 } else { 69 };
        unsafe { psx_keybinds_set_button(1, 0, new) };
        keybinds_save();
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
