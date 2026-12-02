//! HD texture packs: the framework's psx.hd-textures plugin, switched in the
//! game's mods/state.toml as the game's own Mods page does, and a pack folder
//! checked by the framework's texture_pack_install.cpp (compiled in by
//! build.rs), so the launcher accepts exactly what the game loads.

use std::ffi::{CStr, CString, c_char};
use std::io;
use std::path::{Path, PathBuf};

pub const HD_PACKAGE: &str = "psx.enhancement.hd-textures";
const HD_FEATURE: &str = "hd-textures";

unsafe extern "C" {
    fn gpu_hd_textures_validate_install(
        input: *const c_char,
        game_id: *const c_char,
        resolved: *mut c_char,
        resolved_cap: usize,
        message: *mut c_char,
        cap: usize,
    ) -> i32;
}

/// The game ships the plugin (a title can decline the framework's builtins).
pub fn has_hd_textures(game_dir: &Path) -> bool {
    game_dir.join("mods").join("bundled").join(HD_PACKAGE).is_dir()
}

#[derive(Clone, Debug, PartialEq)]
pub struct HdTextures {
    pub enabled: bool,
    /// "Load replacements" (on by default, as in the plugin's manifest).
    pub replacements: bool,
    /// "Dump textures".
    pub dump: bool,
    /// The pack folder; None: the game makes mods/texture-packs/<game id>.
    pub pack: Option<PathBuf>,
}

impl Default for HdTextures {
    fn default() -> Self {
        HdTextures { enabled: false, replacements: true, dump: false, pack: None }
    }
}

fn state_path(game_dir: &Path) -> PathBuf {
    game_dir.join("mods").join("state.toml")
}

fn is_hd(t: &toml_edit::Table) -> bool {
    t.get("package_id").and_then(|v| v.as_str()) == Some(HD_PACKAGE) && t.get("id").and_then(|v| v.as_str()) == Some(HD_FEATURE)
}

/// A value the runtime reads as a string, a bool or an integer.
fn flag(t: &toml_edit::Table, key: &str, default: bool) -> bool {
    match t.get("values").and_then(|v| v.as_table_like()).and_then(|v| v.get(key)).and_then(|v| v.as_value()) {
        Some(toml_edit::Value::String(s)) => s.value() == "true",
        Some(toml_edit::Value::Boolean(b)) => *b.value(),
        Some(toml_edit::Value::Integer(i)) => *i.value() != 0,
        _ => default,
    }
}

pub fn load_hd(game_dir: &Path) -> HdTextures {
    let text = std::fs::read_to_string(state_path(game_dir)).unwrap_or_default();
    let doc: toml_edit::DocumentMut = text.parse().unwrap_or_default();
    let Some(t) = doc.get("feature").and_then(|f| f.as_array_of_tables()).and_then(|a| a.iter().find(|t| is_hd(t))) else {
        return HdTextures::default();
    };
    let pack = t.get("resources").and_then(|r| r.as_table_like()).and_then(|r| r.get("pack")).and_then(|p| p.as_str());
    HdTextures {
        enabled: t.get("enabled").and_then(|v| v.as_bool()).unwrap_or(false),
        replacements: flag(t, "replacements", true),
        dump: flag(t, "dump", false),
        pack: pack.filter(|p| !p.is_empty()).map(PathBuf::from),
    }
}

/// Writes the feature's entry and keeps every other line of state.toml.
pub fn save_hd(game_dir: &Path, hd: &HdTextures) -> io::Result<()> {
    let path = state_path(game_dir);
    let text = match std::fs::read(&path) {
        Ok(b) => String::from_utf8(b).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e),
    };
    let bad = |what: &str| io::Error::new(io::ErrorKind::InvalidData, format!("{}: {what}", path.display()));
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(|e| bad(&format!("{e}")))?;
    if !doc.contains_key("format_version") {
        doc.insert("format_version", toml_edit::value(2));
    }
    if !doc.contains_key("package") {
        doc.insert("package", toml_edit::Item::ArrayOfTables(toml_edit::ArrayOfTables::new()));
    }
    let packages = doc["package"].as_array_of_tables_mut().ok_or_else(|| bad("package is not a list"))?;
    if !packages.iter().any(|t| t.get("id").and_then(|v| v.as_str()) == Some(HD_PACKAGE)) {
        let mut t = toml_edit::Table::new();
        t.insert("id", toml_edit::value(HD_PACKAGE));
        packages.push(t);
    }
    if !doc.contains_key("feature") {
        doc.insert("feature", toml_edit::Item::ArrayOfTables(toml_edit::ArrayOfTables::new()));
    }
    let features = doc["feature"].as_array_of_tables_mut().ok_or_else(|| bad("feature is not a list"))?;
    if !features.iter().any(|t| is_hd(t)) {
        let mut t = toml_edit::Table::new();
        t.insert("package_id", toml_edit::value(HD_PACKAGE));
        t.insert("id", toml_edit::value(HD_FEATURE));
        features.push(t);
    }
    let t = features.iter_mut().find(|t| is_hd(t)).unwrap();
    t.insert("enabled", toml_edit::value(hd.enabled));
    // the runtime writes option values as strings
    let mut values = toml_edit::Table::new();
    values.insert("replacements", toml_edit::value(if hd.replacements { "true" } else { "false" }));
    values.insert("dump", toml_edit::value(if hd.dump { "true" } else { "false" }));
    t.insert("values", toml_edit::Item::Table(values));
    match &hd.pack {
        Some(p) => {
            let mut r = toml_edit::Table::new();
            r.insert("pack", toml_edit::value(p.to_string_lossy().into_owned()));
            t.insert("resources", toml_edit::Item::Table(r));
        }
        None => {
            t.remove("resources");
        }
    }
    std::fs::create_dir_all(path.parent().unwrap())?;
    crate::files::write_file(&path, doc.to_string().as_bytes())
}

/// The folder the game makes on first use: mods/texture-packs/<game id>, the
/// id's characters other than letters, digits, '-' and '_' made '_'.
pub fn default_pack(game_dir: &Path, game_id: &str) -> PathBuf {
    let mut id: String = game_id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    if id.is_empty() {
        id = "game".into();
    }
    game_dir.join("mods").join("texture-packs").join(id)
}

/// A pack folder with its replacements and dumps, as the game makes it.
pub fn make_pack_dirs(pack: &Path) -> io::Result<()> {
    std::fs::create_dir_all(pack.join("replacements"))?;
    std::fs::create_dir_all(pack.join("dumps"))
}

#[derive(Debug, PartialEq)]
pub enum Check {
    /// The pack's own folder and the images checked.
    Ok { root: PathBuf, images: u64 },
    /// A folder for this game with no images yet (fine for dumping).
    Empty { root: PathBuf },
    /// Why not, in the framework's words.
    Bad(String),
}

/// texture_pack_install.cpp on `dir`: finds the pack folder (the one chosen, one
/// above it or its replacements), checks it is for `game_id`, opens every image.
pub fn check_pack(dir: &Path, game_id: &str) -> Check {
    let (Ok(input), Ok(game)) = (CString::new(dir.to_string_lossy().as_bytes()), CString::new(game_id)) else {
        return Check::Bad("Selected path is too long.".into());
    };
    let mut resolved = vec![0 as c_char; 32768];
    let mut message = vec![0 as c_char; 4096];
    // SAFETY: both buffers are writable for the lengths given; the C side
    // writes NUL-terminated text within them and keeps no pointer.
    let ok = unsafe {
        gpu_hd_textures_validate_install(input.as_ptr(), game.as_ptr(), resolved.as_mut_ptr(), resolved.len(), message.as_mut_ptr(), message.len())
    };
    // SAFETY: the C side always leaves both buffers NUL-terminated (it clears resolved first).
    let (resolved, message) = unsafe { (CStr::from_ptr(resolved.as_ptr()), CStr::from_ptr(message.as_ptr())) };
    let message = message.to_string_lossy().into_owned();
    if ok == 1 {
        // "Installed - N validated images; ..."
        let images = message.split_whitespace().find_map(|w| w.parse().ok()).unwrap_or(0);
        return Check::Ok { root: PathBuf::from(resolved.to_string_lossy().into_owned()), images };
    }
    if message == "No texture pack installed" {
        // the pack has no images yet: the folder the C side found for this game
        let root = resolved.to_string_lossy();
        return Check::Empty { root: if root.is_empty() { dir.to_path_buf() } else { PathBuf::from(root.into_owned()) } };
    }
    Check::Bad(message.strip_prefix("Not installed - ").or_else(|| message.strip_prefix("No texture pack installed - ")).unwrap_or(&message).to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("psx-launcher-mods-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn state_keeps_the_rest() {
        let d = temp("state");
        std::fs::create_dir_all(d.join("mods")).unwrap();
        let before = "format_version = 2\n\n[[package]]\nid = \"bof4.fps60\"\n\n[[feature]]\npackage_id = \"bof4.fps60\"\nid = \"fps60\"\nenabled = true\n";
        std::fs::write(d.join("mods/state.toml"), before).unwrap();
        assert_eq!(load_hd(&d), HdTextures::default());
        let hd = HdTextures { enabled: true, replacements: false, dump: true, pack: Some(d.join("pack")) };
        save_hd(&d, &hd).unwrap();
        assert_eq!(load_hd(&d), hd);
        let after = std::fs::read_to_string(d.join("mods/state.toml")).unwrap();
        assert!(after.contains("id = \"fps60\"\nenabled = true"));
        save_hd(&d, &HdTextures { pack: None, ..hd.clone() }).unwrap();
        assert_eq!(load_hd(&d).pack, None);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn pack_check() {
        let d = temp("pack");
        let pack = d.join("SLUS-01324");
        make_pack_dirs(&pack).unwrap();
        // empty: the folder is kept for dumping, also chosen by its replacements
        let root = std::path::absolute(&pack).unwrap();
        assert_eq!(check_pack(&pack, "SLUS-01324"), Check::Empty { root: root.clone() });
        assert_eq!(check_pack(&pack.join("replacements"), "SLUS-01324"), Check::Empty { root: root.clone() });
        // chosen from the folder above: the pack's own folder, not the one chosen
        assert_eq!(check_pack(&d, "SLUS-01324"), Check::Empty { root: root.clone() });
        // another game's folder
        assert!(matches!(check_pack(&pack, "SCUS-94236"), Check::Bad(m) if m.starts_with("Incompatible")));
        // a file that is not a replacement name
        std::fs::write(pack.join("replacements/nonsense.png"), b"x").unwrap();
        assert!(matches!(check_pack(&d, "SLUS-01324"), Check::Bad(_)));
        std::fs::remove_file(pack.join("replacements/nonsense.png")).unwrap();
        // one image at twice the size, found from the folder above
        let name = "texupload-C16-0123456789abcdef-16x16-0-0-16x16.png";
        image::RgbaImage::new(32, 32).save(pack.join("replacements").join(name)).unwrap();
        assert_eq!(check_pack(&d, "SLUS-01324"), Check::Ok { root: std::path::absolute(&pack).unwrap(), images: 1 });
        assert_eq!(default_pack(&d, "SLUS-01324"), d.join("mods").join("texture-packs").join("SLUS-01324"));
        let _ = std::fs::remove_dir_all(&d);
    }
}
