//! The player's files the launcher reads and writes, edited in place: a line
//! the launcher does not change stays byte for byte (see ini.rs).
//!
//! - `<launcher_ini>`: the launcher's own settings; the game reads [paths] screenshots.
//! - retroachievements.ini: read by the game (key = value, `;`/`#` comments).
//! - settings.toml: the framework's; the launcher sets the disc, the memory
//!   card folder, HDR, the renderer and skip_launcher.
//! - disc.cfg: the disc path for games older than settings.toml's [disc].

pub mod ini;

use crate::game::GameConfig;
use ini::Ini;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const RA_INI: &str = "retroachievements.ini";
pub const SETTINGS_TOML: &str = "settings.toml";

/// Through a temporary file next to it: a failed write never leaves half a file.
pub fn write_file(path: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::io::Write as _;
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".new");
    let mut f = fs::File::create(&tmp)?;
    f.write_all(bytes)?;
    f.sync_all()?; // on disk before the rename: a power cut never leaves an empty file
    drop(f);
    fs::rename(&tmp, path).inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}

// ---- <launcher_ini> -------------------------------------------------------------

pub fn launcher_ini_load(dir: &Path, game: &GameConfig) -> io::Result<Ini> {
    Ini::load(&dir.join(&game.game.launcher_ini))
}

pub fn launcher_ini_save(dir: &Path, game: &GameConfig, ini: &mut Ini) -> io::Result<()> {
    // Save states and cheats belong to the game since 1.0: the old keys go.
    ini.remove_section("gameplay");
    let mut out = ini.bytes();
    if out.first() != Some(&b'#') {
        let head = format!(
            "# {} launcher ({}). The game reads\n\
             # [paths] screenshots; the rest belongs to the launcher. Keep it private: it\n\
             # holds your SteamGridDB key. RetroAchievements: {RA_INI}.\n\n",
            game.game.name,
            crate::userdata::launcher_name(game)
        );
        out.splice(0..0, head.into_bytes());
    }
    write_file(&dir.join(&game.game.launcher_ini), &out)
}

// ---- retroachievements.ini ---------------------------------------------------------

/// A missing file reads as the one the launcher would write: achievements off.
pub fn ra_load(dir: &Path, game: &GameConfig) -> io::Result<Ini> {
    match fs::read(dir.join(RA_INI)) {
        Ok(bytes) => Ok(Ini::from_bytes(&bytes)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Ini::parse(&format!(
            "; RetroAchievements for {} (a launcher may write this file).\n\
             ; Keep it private: the token signs in to your account. Never the password:\n\
             ; the launcher signs in once and fills user and token.\n\
             ;\n\
             ; enabled  = 1 turns achievements on (0: the game as always)\n\
             ; mode     = online (unlocks go to retroachievements.org) or local (nothing\n\
             ;            is sent; uses the set an online session saved in ra_cache)\n\
             ; hardcore = not used: Hardcore belongs to a playthrough (the New Game menu)\n\
             enabled = 0\nmode = online\nhardcore = 0\nuser = \ntoken = \n",
            game.game.name
        ))),
        Err(e) => Err(e),
    }
}

/// A value the way the game reads it: `;` or `#` starts a comment anywhere.
pub fn ra_get<'a>(ini: &'a Ini, key: &str) -> &'a str {
    ini.get("", key).map_or("", |v| v.split([';', '#']).next().unwrap_or("").trim())
}

pub fn ra_enabled(ini: &Ini) -> bool {
    ini::atoi(ra_get(ini, "enabled")) != 0
}

pub fn ra_set_enabled(ini: &mut Ini, on: bool) {
    ini.set("", "enabled", if on { "1" } else { "0" });
}

pub fn ra_save(dir: &Path, ini: &Ini) -> io::Result<()> {
    write_file(&dir.join(RA_INI), &ini.bytes())
}

// ---- settings.toml -------------------------------------------------------------------

fn toml_doc(dir: &Path) -> Option<toml_edit::DocumentMut> {
    String::from_utf8(fs::read(dir.join(SETTINGS_TOML)).ok()?).ok()?.parse().ok()
}

/// `[sec] key`; None when the file, the key or valid TOML is missing.
fn toml_get(dir: &Path, sec: &str, key: &str) -> Option<toml_edit::Value> {
    toml_doc(dir)?.get(sec)?.get(key)?.as_value().cloned()
}

/// Sets `[sec] key`, the rest of the file as it is. Nothing is written when
/// the value is already there, or when the file is not valid TOML (an error:
/// the framework would not read it either).
pub fn toml_set(dir: &Path, sec: &str, key: &str, value: toml_edit::Value) -> io::Result<()> {
    let path = dir.join(SETTINGS_TOML);
    let text = match fs::read(&path) {
        Ok(b) => String::from_utf8(b).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e),
    };
    let mut doc: toml_edit::DocumentMut =
        text.parse().map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("{}: {e}", path.display())))?;
    if !doc.contains_key(sec) {
        let mut t = toml_edit::Table::new();
        if !text.trim().is_empty() {
            t.decor_mut().set_prefix("\n");
        }
        doc.insert(sec, toml_edit::Item::Table(t));
    }
    let table = doc[sec]
        .as_table_like_mut()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, format!("{}: [{sec}] is not a table", path.display())))?;
    match table.get_mut(key).and_then(toml_edit::Item::as_value_mut) {
        Some(old) => {
            if same_value(old, &value) {
                return Ok(());
            }
            let decor = old.decor().clone();
            *old = value;
            *old.decor_mut() = decor;
        }
        None => {
            table.insert(key, toml_edit::Item::Value(value));
        }
    }
    // toml_edit writes '\n': a CRLF file (the C++ launcher's) stays CRLF
    let mut out = doc.to_string().replace("\r\n", "\n");
    if text.contains("\r\n") {
        out = out.replace('\n', "\r\n");
    }
    write_file(&path, out.as_bytes())
}

/// The same value however it is written ('x' and "x", 1_000 and 1000).
fn same_value(a: &toml_edit::Value, b: &toml_edit::Value) -> bool {
    use toml_edit::Value::*;
    match (a, b) {
        (String(x), String(y)) => x.value() == y.value(),
        (Integer(x), Integer(y)) => x.value() == y.value(),
        (Float(x), Float(y)) => x.value() == y.value(),
        (Boolean(x), Boolean(y)) => x.value() == y.value(),
        _ => {
            let (mut x, mut y) = (a.clone(), b.clone());
            x.decor_mut().clear();
            y.decor_mut().clear();
            x.to_string() == y.to_string()
        }
    }
}

/// Relative paths are inside `dir`; '/' becomes '\'.
fn absolute_in(dir: &Path, p: &str) -> PathBuf {
    let b = p.as_bytes();
    let abs = b.get(1) == Some(&b':') || b[0] == b'/' || b[0] == b'\\';
    let full = if abs { PathBuf::from(p) } else { dir.join(p) };
    PathBuf::from(full.to_string_lossy().replace('/', "\\"))
}

fn forward(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

/// settings.toml [disc] path, else disc.cfg's first line.
pub fn disc_path_load(dir: &Path) -> Option<PathBuf> {
    if let Some(p) = toml_get(dir, "disc", "path").and_then(|v| v.as_str().map(str::to_owned)).filter(|p| !p.is_empty()) {
        return Some(absolute_in(dir, &p));
    }
    let text = String::from_utf8_lossy(&fs::read(dir.join("disc.cfg")).ok()?).into_owned();
    let first = text.split('\n').next()?.trim();
    (!first.is_empty()).then(|| absolute_in(dir, first))
}

pub fn disc_path_save(dir: &Path, cue: &Path) -> io::Result<()> {
    let fwd = forward(cue);
    let cfg = write_file(&dir.join("disc.cfg"), format!("{fwd}\n").as_bytes());
    toml_set(dir, "disc", "path", fwd.into())?;
    cfg
}

/// The game reads this disc (a mounted copy) without disc.cfg changing.
pub fn disc_path_set_mounted(dir: &Path, cue: &Path) -> io::Result<()> {
    toml_set(dir, "disc", "path", forward(cue).into())
}

pub fn memcard_dir_load(dir: &Path) -> Option<PathBuf> {
    toml_get(dir, "memcard", "dir")?.as_str().filter(|p| !p.is_empty()).map(|p| absolute_in(dir, p))
}

pub fn memcard_dir_save(dir: &Path, saves: &Path) -> io::Result<()> {
    let fwd = forward(saves);
    toml_set(dir, "memcard", "dir", fwd.as_str().into())?;
    toml_set(dir, "memcard", "card1", format!("{fwd}/card1.mcd").into())?;
    toml_set(dir, "memcard", "card2", format!("{fwd}/card2.mcd").into())
}

pub fn hdr_load(dir: &Path) -> bool {
    toml_get(dir, "video", "hdr").is_some_and(|v| v.as_bool() == Some(true) || v.as_integer() == Some(1))
}

pub fn hdr_save(dir: &Path, on: bool) -> io::Result<()> {
    toml_set(dir, "video", "hdr", on.into())
}

/// [video] renderer: "sdl_gpu" (Vulkan, the default) or "opengl".
pub fn renderer_vulkan_load(dir: &Path) -> bool {
    toml_get(dir, "video", "renderer").is_none_or(|v| v.as_str() != Some("opengl"))
}

pub fn renderer_vulkan_save(dir: &Path, vulkan: bool) -> io::Result<()> {
    toml_set(dir, "video", "renderer", if vulkan { "sdl_gpu" } else { "opengl" }.into())
}

/// `[video] key` as a whole number (supersampling, window_width, fullscreen).
pub fn video_int(dir: &Path, key: &str) -> Option<i64> {
    toml_get(dir, "video", key)?.as_integer()
}

pub fn video_int_save(dir: &Path, key: &str, v: i64) -> io::Result<()> {
    toml_set(dir, "video", key, v.into())
}

/// `[video] vsync`: "off" and "immediate" are off; "on", "vsync", "adaptive"
/// and "vrr" wait for the screen.
pub fn vsync_load(dir: &Path) -> Option<bool> {
    toml_get(dir, "video", "vsync")?.as_str().map(|s| !matches!(s, "off" | "immediate"))
}

pub fn vsync_save(dir: &Path, on: bool) -> io::Result<()> {
    toml_set(dir, "video", "vsync", if on { "on" } else { "off" }.into())
}

/// The framework's own launcher stays closed: this one runs the game.
pub fn framework_launcher_off(dir: &Path) -> io::Result<()> {
    toml_set(dir, "launcher", "skip_launcher", true.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("psx-launcher-files-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn settings_toml_changes_only_the_line_it_sets() {
        let d = temp("toml");
        let text = "# the framework's\n[video]\nhdr = false   # HDR output\nrenderer = \"sdl_gpu\"\n\n[disc]\npath = 'C:/x/old.cue'\n";
        fs::write(d.join(SETTINGS_TOML), text).unwrap();
        hdr_save(&d, false).unwrap();
        renderer_vulkan_save(&d, true).unwrap();
        assert_eq!(fs::read_to_string(d.join(SETTINGS_TOML)).unwrap(), text, "same values: no change");
        hdr_save(&d, true).unwrap();
        let after = fs::read_to_string(d.join(SETTINGS_TOML)).unwrap();
        assert_eq!(after, text.replace("hdr = false ", "hdr = true "));
        assert!(hdr_load(&d) && renderer_vulkan_load(&d));
        disc_path_set_mounted(&d, Path::new("C:/x/old.cue")).unwrap();
        assert_eq!(fs::read_to_string(d.join(SETTINGS_TOML)).unwrap(), after, "the same path in single quotes: no change");
        assert_eq!(disc_path_load(&d), Some(PathBuf::from("C:\\x\\old.cue")));
        disc_path_save(&d, Path::new("D:\\games\\disc 1.cue")).unwrap();
        framework_launcher_off(&d).unwrap();
        let after = fs::read_to_string(d.join(SETTINGS_TOML)).unwrap();
        assert!(after.contains("path = \"D:/games/disc 1.cue\"\n") && after.ends_with("\n[launcher]\nskip_launcher = true\n"), "{after}");
        assert_eq!(fs::read_to_string(d.join("disc.cfg")).unwrap(), "D:/games/disc 1.cue\n");
        memcard_dir_save(&d, Path::new("C:\\Users\\me\\Saves")).unwrap();
        assert_eq!(memcard_dir_load(&d), Some(PathBuf::from("C:\\Users\\me\\Saves")));
        fs::write(d.join(SETTINGS_TOML), "[video\nbroken").unwrap();
        assert!(hdr_save(&d, true).is_err());
        assert_eq!(fs::read_to_string(d.join(SETTINGS_TOML)).unwrap(), "[video\nbroken", "invalid TOML is left alone");
        let _ = fs::remove_dir_all(&d);
    }

    /// The lines of `after` that differ from `before` (same line count expected).
    fn changed(before: &[u8], after: &[u8]) -> Vec<String> {
        let (b, a) = (String::from_utf8_lossy(before), String::from_utf8_lossy(after));
        assert_eq!(b.split('\n').count(), a.split('\n').count(), "line count changed:\n{a}");
        b.split('\n').zip(a.split('\n')).filter(|(x, y)| x != y).map(|(_, y)| y.to_owned()).collect()
    }

    /// Plan section 4: files the C++ launcher wrote (tests/fixtures, secrets
    /// replaced) come back byte for byte, and one change touches one line.
    #[test]
    fn golden_files_from_the_cpp_launcher() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        for (name, toml) in [("bof4", include_str!("../../proto/bof4/launcher.toml")), ("wa2", include_str!("../../proto/wa2/launcher.toml"))] {
            let game: GameConfig = toml::from_str(toml).unwrap();
            let d = temp(&format!("golden-{name}"));
            let files = [game.game.launcher_ini.as_str(), RA_INI, SETTINGS_TOML, "disc.cfg"];
            for f in files {
                fs::copy(root.join(name).join(f), d.join(f)).unwrap();
            }
            let read = |f: &str| fs::read(d.join(f)).unwrap();
            let original: Vec<Vec<u8>> = files.iter().map(|f| read(f)).collect();

            // load + save: the same bytes
            let mut ini = launcher_ini_load(&d, &game).unwrap();
            launcher_ini_save(&d, &game, &mut ini).unwrap();
            let ra = ra_load(&d, &game).unwrap();
            ra_save(&d, &ra).unwrap();
            framework_launcher_off(&d).unwrap();
            assert!(disc_path_load(&d).is_some(), "{name}");
            for (f, bytes) in files.iter().zip(&original) {
                assert!(read(f) == *bytes, "{name}/{f} changed on load + save:\n{}", String::from_utf8_lossy(&read(f)));
            }

            // one change, one line
            ini.set("steam", "appid", "4242");
            launcher_ini_save(&d, &game, &mut ini).unwrap();
            assert_eq!(changed(&original[0], &read(files[0])), ["appid = 4242"], "{name}");
            let mut ra = ra_load(&d, &game).unwrap();
            let on = ra_enabled(&ra);
            ra_set_enabled(&mut ra, !on);
            ra_save(&d, &ra).unwrap();
            assert_eq!(changed(&original[1], &read(RA_INI)), [if on { "enabled = 0" } else { "enabled = 1" }], "{name}");
            toml_set(&d, "launcher", "skip_launcher", false.into()).unwrap();
            let lines = changed(&original[2], &read(SETTINGS_TOML));
            assert_eq!(lines.iter().map(|l| l.trim_end_matches('\r')).collect::<Vec<_>>(), ["skip_launcher = false"], "{name}");
            let _ = fs::remove_dir_all(&d);
        }
    }

    #[test]
    fn disc_cfg_alone_and_relative_paths() {
        let d = temp("disccfg");
        fs::write(d.join("disc.cfg"), "  disc/game.cue \r\nignored\n").unwrap();
        assert_eq!(disc_path_load(&d), Some(d.join("disc\\game.cue")));
        let _ = fs::remove_dir_all(&d);
    }
}
