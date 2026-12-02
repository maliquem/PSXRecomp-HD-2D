//! The game's Controls window: c/launcher_controls.h, implemented by the
//! game's adapter on top of its own controls model (build.rs compiles both).
//! The framework's files (keybinds.ini, config.ini [KeyMap]) are loaded and
//! saved here through its own C; input.ini's face lines are read and written
//! here, as the runtime reads and writes them. English texts come from the C;
//! Portuguese from the game's controls_pt.toml, by the English text.

use crate::pad::Family;
use crate::{ffi, files};
use serde::Deserialize;
use std::collections::HashMap;
use std::ffi::{CStr, c_char, c_int};
use std::path::{Path, PathBuf};

mod sys {
    use std::ffi::{c_char, c_int};
    unsafe extern "C" {
        pub fn lc_tab_count() -> c_int;
        pub fn lc_tab_key(tab: c_int) -> *const c_char;
        pub fn lc_tab_name(tab: c_int) -> *const c_char;
        pub fn lc_row_count(tab: c_int) -> c_int;
        pub fn lc_row_kind(tab: c_int, r: c_int) -> c_int;
        pub fn lc_row_label(tab: c_int, r: c_int) -> *const c_char;
        pub fn lc_row_help(tab: c_int, r: c_int) -> *const c_char;
        pub fn lc_row_values(tab: c_int, r: c_int) -> c_int;
        pub fn lc_row_value(tab: c_int, r: c_int, v: c_int) -> *const c_char;
        pub fn lc_row_get(tab: c_int, r: c_int) -> c_int;
        pub fn lc_row_set(tab: c_int, r: c_int, v: c_int) -> c_int;
        pub fn lc_row_off(tab: c_int, r: c_int) -> *const c_char;
        pub fn lc_tab_note(tab: c_int) -> *const c_char;
        pub fn lc_key_get(tab: c_int, r: c_int, mods: *mut c_int) -> c_int;
        pub fn lc_key_set(tab: c_int, r: c_int, scancode: c_int, mods: c_int) -> c_int;
        pub fn lc_key_mods(tab: c_int, r: c_int) -> c_int;
        pub fn lc_key_takes(tab: c_int, r: c_int, other: c_int) -> c_int;
        pub fn lc_tab_defaults(tab: c_int) -> c_int;
        pub fn lc_icons() -> c_int;
        pub fn lc_icons_row(tab: c_int) -> c_int;
        pub fn lc_load() -> c_int;
        pub fn lc_save() -> c_int;
        pub fn lc_faces_from_sources(src: *const *const c_char);
        pub fn lc_face_place(f: c_int) -> *const c_char;
        pub fn lc_face_press(tab: c_int, r: c_int, button: *const c_char) -> c_int;
    }
}

/// What a change touched (LC_*).
pub const FACES: i32 = 1;
pub const KEYS: i32 = 2;
pub const OWN: i32 = 4;

/// SDL_KMOD_* bits, as the C takes them.
pub const MOD_SHIFT: i32 = 0x3;
pub const MOD_CTRL: i32 = 0xC0;
pub const MOD_ALT: i32 = 0x300;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Head,
    Choice,
    Fixed,
    Key,
    Face,
}

/// input.ini's names of the face buttons, in lc_faces_from_sources' order.
const FACE_KEYS: [&str; 4] = ["cross", "circle", "triangle", "square"];
/// The runtime's default sources of those (main.cpp set_default_controller_mapping).
const FACE_DEFAULTS: [&str; 4] = ["a", "b", "y", "x"];

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Pt {
    /// English text -> Portuguese.
    #[serde(default)]
    text: HashMap<String, String>,
    /// "Shortcuts: {} held +": the part in {} is translated on its own.
    #[serde(default)]
    templates: HashMap<String, String>,
    /// Texts that read the same in Portuguese (button names).
    #[serde(default)]
    same: Vec<String>,
}

fn text(p: *const c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    // SAFETY: the adapter returns NUL-terminated strings, valid until its next call.
    unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
}

pub struct Controls {
    pt: Pt,
    /// The templates, longest pattern first (the most specific wins).
    templates: Vec<(String, String)>,
    dir: PathBuf,
    /// keybinds.ini was there at load: save rewrites it; otherwise the first
    /// save creates it from what the C holds.
    keybinds_file: bool,
    /// What lc_load's migration changed, saved with the next change.
    pending: i32,
}

impl Controls {
    pub fn new() -> Controls {
        let pt: Pt = toml::from_str(crate::game::CONTROLS_PT).unwrap_or_else(|e| panic!("controls_pt.toml: {e}"));
        let mut templates: Vec<(String, String)> = pt.templates.iter().map(|(a, b)| (a.clone(), b.clone())).collect();
        templates.sort_by_key(|(a, _)| std::cmp::Reverse(a.len()));
        Controls { pt, templates, dir: PathBuf::new(), keybinds_file: false, pending: 0 }
    }

    /// Reads the player's files again (the game may have changed them), in the
    /// order the adapter expects: the framework's, the faces, then the game's.
    pub fn load(&mut self, dir: &Path) {
        self.dir = dir.to_owned();
        // A missing keybinds.ini leaves the C's defaults (static) in place.
        self.keybinds_file = ffi::keybinds_load(dir).is_ok();
        let _ = ffi::keymap_load(&dir.join("config.ini"));
        let src = face_sources(&std::fs::read(dir.join("input.ini")).unwrap_or_default());
        let c: Vec<std::ffi::CString> = src.iter().map(|s| std::ffi::CString::new(s.as_str()).unwrap_or_default()).collect();
        let ptrs: Vec<*const c_char> = c.iter().map(|s| s.as_ptr()).collect();
        // SAFETY: four NUL-terminated strings that outlive the call.
        unsafe { sys::lc_faces_from_sources(ptrs.as_ptr()) };
        self.pending = crate::options::in_dir(dir, || unsafe { sys::lc_load() }).unwrap_or(0);
    }

    /// Saves what `mask` (and a pending migration) touched. Dry runs write nothing.
    pub fn save(&mut self, mask: i32, dry: bool) -> std::io::Result<()> {
        let mask = mask | self.pending;
        if dry || mask == 0 {
            return Ok(());
        }
        let dir = self.dir.clone();
        if mask & FACES != 0 {
            let path = dir.join("input.ini");
            let old = match std::fs::read(&path) {
                Ok(b) => Some(b),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                Err(e) => return Err(e),
            };
            let places: [String; 4] = std::array::from_fn(|f| text(unsafe { sys::lc_face_place(f as c_int) }));
            files::write_file(&path, &faces_write(old.as_deref(), &places))?;
        }
        if mask & KEYS != 0 {
            if self.keybinds_file {
                ffi::keybinds_save().map_err(std::io::Error::other)?;
            } else {
                // The C writes what it holds when the file is missing, and keeps the path.
                ffi::keybinds_load_or_create(&dir).map_err(std::io::Error::other)?;
                self.keybinds_file = true;
            }
            ffi::keymap_save(&dir.join("config.ini")).map_err(std::io::Error::other)?;
        }
        if mask & OWN != 0 && !crate::options::in_dir(&dir, || unsafe { sys::lc_save() } != 0)? {
            return Err(std::io::Error::other("the game's controls file"));
        }
        self.pending = 0;
        Ok(())
    }

    pub fn tabs(&self) -> usize {
        // SAFETY: plain calls into the adapter, all on the UI thread.
        unsafe { sys::lc_tab_count() }.max(0) as usize
    }

    pub fn tab_key(&self, t: usize) -> String {
        text(unsafe { sys::lc_tab_key(t as c_int) })
    }

    pub fn tab_name(&self, t: usize, pt: bool) -> String {
        self.tr(&text(unsafe { sys::lc_tab_name(t as c_int) }), pt)
    }

    pub fn rows(&self, t: usize) -> usize {
        unsafe { sys::lc_row_count(t as c_int) }.max(0) as usize
    }

    pub fn kind(&self, t: usize, r: usize) -> Kind {
        match unsafe { sys::lc_row_kind(t as c_int, r as c_int) } {
            0 => Kind::Head,
            1 => Kind::Choice,
            3 => Kind::Key,
            4 => Kind::Face,
            _ => Kind::Fixed,
        }
    }

    pub fn label(&self, t: usize, r: usize, pt: bool) -> String {
        self.tr(&text(unsafe { sys::lc_row_label(t as c_int, r as c_int) }), pt)
    }

    pub fn help(&self, t: usize, r: usize, pt: bool) -> String {
        self.tr(&text(unsafe { sys::lc_row_help(t as c_int, r as c_int) }).replace('\n', " "), pt)
    }

    /// The tab's note (lc_tab_note), a line each.
    pub fn note(&self, t: usize, pt: bool) -> Vec<String> {
        text(unsafe { sys::lc_tab_note(t as c_int) }).lines().map(|l| self.tr(l, pt)).collect()
    }

    pub fn values(&self, t: usize, r: usize) -> usize {
        unsafe { sys::lc_row_values(t as c_int, r as c_int) }.max(0) as usize
    }

    pub fn value(&self, t: usize, r: usize, v: usize, pt: bool) -> String {
        self.tr(&text(unsafe { sys::lc_row_value(t as c_int, r as c_int, v as c_int) }), pt)
    }

    pub fn get(&self, t: usize, r: usize) -> usize {
        unsafe { sys::lc_row_get(t as c_int, r as c_int) }.max(0) as usize
    }

    /// Returns what it touched (LC_*), to pass to `save`.
    pub fn set(&mut self, t: usize, r: usize, v: usize) -> i32 {
        unsafe { sys::lc_row_set(t as c_int, r as c_int, v as c_int) }
    }

    /// A controller button pressed for a face row (input.ini's name: "a" "b"
    /// "x" "y"); what it touched, 0 for any other button.
    pub fn face_press(&mut self, t: usize, r: usize, button: &str) -> i32 {
        let b = std::ffi::CString::new(button).unwrap_or_default();
        // SAFETY: NUL-terminated, only read during the call.
        unsafe { sys::lc_face_press(t as c_int, r as c_int, b.as_ptr()) }
    }

    pub fn off(&self, t: usize, r: usize, pt: bool) -> Option<String> {
        let p = unsafe { sys::lc_row_off(t as c_int, r as c_int) };
        (!p.is_null()).then(|| self.tr(&text(p).replace('\n', " "), pt))
    }

    /// The key (SDL scancode, 0 none) and its Ctrl/Alt/Shift.
    pub fn key(&self, t: usize, r: usize) -> (i32, i32) {
        let mut mods = 0;
        let sc = unsafe { sys::lc_key_get(t as c_int, r as c_int, &mut mods) };
        (sc, mods)
    }

    pub fn key_set(&mut self, t: usize, r: usize, sc: i32, mods: i32) -> i32 {
        unsafe { sys::lc_key_set(t as c_int, r as c_int, sc, mods) }
    }

    /// Ctrl/Alt/Shift held with the key count (a hotkey); otherwise a modifier is a key of its own.
    pub fn key_mods(&self, t: usize, r: usize) -> bool {
        (unsafe { sys::lc_key_mods(t as c_int, r as c_int) }) != 0
    }

    /// Another key row of the tab with this key and mods.
    pub fn key_user(&self, t: usize, r: usize, sc: i32, mods: i32) -> Option<usize> {
        if sc == 0 {
            return None;
        }
        (0..self.rows(t)).find(|&o| o != r && self.kind(t, o) == Kind::Key && self.key(t, o) == (sc, mods))
    }

    /// Setting r's key takes it off `other` by itself: Move, not Use for both.
    pub fn key_takes(&self, t: usize, r: usize, other: usize) -> bool {
        (unsafe { sys::lc_key_takes(t as c_int, r as c_int, other as c_int) }) != 0
    }

    /// A key clash answered (screens.cpp's conflict modal): `row` takes the key
    /// anyway (the other keeps it, or loses it when `key_takes`), and with
    /// `swap` the other takes row's old key, its modifiers only between two
    /// hotkey rows. What it touched (LC_*).
    pub fn resolve_clash(&mut self, t: usize, row: usize, other: usize, sc: i32, mods: i32, swap: bool) -> i32 {
        let (old_sc, old_mods) = self.key(t, row);
        let old_mods = if self.key_mods(t, row) && self.key_mods(t, other) { old_mods } else { 0 };
        let mut m = self.key_set(t, row, sc, mods);
        if swap {
            m |= self.key_set(t, other, old_sc, old_mods);
        }
        m
    }

    pub fn defaults(&mut self, t: usize) -> i32 {
        unsafe { sys::lc_tab_defaults(t as c_int) }
    }

    /// The game's button pictures: None for the controller in use (Auto),
    /// Some(None) for the keyboard's keys, or Some(family).
    pub fn icons(&self) -> Option<Option<Family>> {
        match unsafe { sys::lc_icons() } {
            1 => Some(Some(Family::PlayStation)),
            2 => Some(Some(Family::Xbox)),
            3 => Some(Some(Family::Nintendo)),
            4 => Some(None),
            _ => None,
        }
    }

    /// The Icons row of tab t.
    pub fn icons_row(&self, t: usize) -> Option<usize> {
        usize::try_from(unsafe { sys::lc_icons_row(t as c_int) }).ok()
    }

    /// The English text in Portuguese: by the whole text, then a template, then
    /// part by part around " + "; None when some part has no translation.
    fn lookup(&self, s: &str) -> Option<String> {
        if s.is_empty() || self.pt.same.iter().any(|x| x == s) {
            return Some(s.to_owned());
        }
        if let Some(t) = self.pt.text.get(s) {
            return Some(t.clone());
        }
        for (pat, out) in &self.templates {
            let Some((a, b)) = pat.split_once("{}") else { continue };
            if s.len() > a.len() + b.len() && s.starts_with(a) && s.ends_with(b) {
                if let Some(mid) = self.lookup(&s[a.len()..s.len() - b.len()]) {
                    return Some(out.replacen("{}", &mid, 1));
                }
            }
        }
        for sep in [" + ", ", "] {
            if s.contains(sep) {
                return s.split(sep).map(|p| self.lookup(p)).collect::<Option<Vec<_>>>().map(|v| v.join(sep));
            }
        }
        None
    }

    pub fn tr(&self, s: &str, pt: bool) -> String {
        if !pt {
            return s.to_owned();
        }
        self.lookup(s).unwrap_or_else(|| s.to_owned())
    }

    /// Every English text the window shows now that has no Portuguese
    /// (selftest and tests): labels and values follow the state, so this
    /// checks the state the C holds.
    pub fn pt_problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        let mut check = |s: String| {
            if self.lookup(&s).is_none() && !out.contains(&s) {
                out.push(s);
            }
        };
        for t in 0..self.tabs() {
            check(text(unsafe { sys::lc_tab_name(t as c_int) }));
            text(unsafe { sys::lc_tab_note(t as c_int) }).lines().for_each(|l| check(l.to_owned()));
            for r in 0..self.rows(t) {
                check(text(unsafe { sys::lc_row_label(t as c_int, r as c_int) }));
                check(text(unsafe { sys::lc_row_help(t as c_int, r as c_int) }).replace('\n', " "));
                let off = unsafe { sys::lc_row_off(t as c_int, r as c_int) };
                if !off.is_null() {
                    check(text(off).replace('\n', " "));
                }
                if matches!(self.kind(t, r), Kind::Choice | Kind::Face | Kind::Fixed) {
                    for v in 0..self.values(t, r).max(1) {
                        check(text(unsafe { sys::lc_row_value(t as c_int, r as c_int, v as c_int) }));
                    }
                }
            }
        }
        out
    }
}

/// input.ini's sources of the four face buttons, as the runtime reads them
/// (main.cpp load_input_config): `;`/`#` start a comment, names are lowercase,
/// "none"/"disabled" are no source, `[controller] enabled = false` clears all.
fn face_sources(bytes: &[u8]) -> [String; 4] {
    let mut src = FACE_DEFAULTS.map(str::to_owned);
    let mut enabled = true;
    let mut section = String::new();
    for raw in bytes_text(bytes).lines() {
        let line = raw.split([';', '#']).next().unwrap_or("").trim();
        if line.starts_with('[') && line.ends_with(']') {
            section = line[1..line.len() - 1].trim().to_ascii_lowercase();
            continue;
        }
        let Some((k, v)) = line.split_once('=') else { continue };
        let key = k.trim().to_ascii_lowercase();
        if section == "controller" && key == "enabled" {
            match v.trim().to_ascii_lowercase().as_str() {
                "1" | "true" | "yes" | "on" => enabled = true,
                "0" | "false" | "no" | "off" => enabled = false,
                _ => {}
            }
        } else if section == "mapping" {
            if let Some(f) = FACE_KEYS.iter().position(|&n| n == key) {
                // shortcut: names kept as written (lowercased); the runtime also maps aliases, which no shipped input.ini uses
                src[f] = v
                    .split(',')
                    .map(|s| s.trim().to_ascii_lowercase())
                    .filter(|s| !s.is_empty() && s != "none" && s != "disabled")
                    .collect::<Vec<_>>()
                    .join(",");
            }
        }
    }
    if !enabled {
        src = Default::default();
    }
    src
}

/// input.ini with the face lines set to `places`, as the runtime's
/// psx_input_map_save writes them: every [mapping] and [mapping.<guid>] face
/// line replaced, a face missing from [mapping] added at its end, [mapping]
/// added when there is none; every other line kept as it was.
fn faces_write(old: Option<&[u8]>, places: &[String; 4]) -> Vec<u8> {
    let text = old.map(bytes_text).unwrap_or_default();
    let crlf = text.contains("\r\n");
    let mut out: Vec<String> = Vec::new();
    let mut section = String::new();
    let mut seen = [false; 4];
    let mut had_mapping = false;
    let flush = |section: &str, seen: &mut [bool; 4], out: &mut Vec<String>| {
        if section != "mapping" {
            return;
        }
        // after the section's last non-blank line, as the runtime's reader does not care
        let at = out.iter().rposition(|l| !l.trim().is_empty()).map_or(out.len(), |i| i + 1);
        let missing: Vec<String> = (0..4).filter(|&f| !seen[f]).map(|f| format!("{} = {}", FACE_KEYS[f], places[f])).collect();
        out.splice(at..at, missing);
        *seen = [true; 4];
    };
    for raw in text.lines() {
        let t = raw.trim();
        if t.starts_with('[') && t.ends_with(']') {
            flush(&section, &mut seen, &mut out);
            section = t[1..t.len() - 1].trim().to_ascii_lowercase();
            had_mapping |= section == "mapping";
            out.push(raw.to_owned());
            continue;
        }
        let face = (section == "mapping" || section.starts_with("mapping."))
            .then(|| t.split_once('='))
            .flatten()
            .filter(|_| !t.starts_with([';', '#']))
            .and_then(|(k, _)| FACE_KEYS.iter().position(|&n| n == k.trim().to_ascii_lowercase()));
        match face {
            Some(f) => {
                out.push(format!("{} = {}", FACE_KEYS[f], places[f]));
                if section == "mapping" {
                    seen[f] = true;
                }
            }
            None => out.push(raw.to_owned()),
        }
    }
    flush(&section, &mut seen, &mut out);
    if !had_mapping {
        if old.is_none() {
            out.push("; Controller mapping, written by the launcher; the game adds the rest.".into());
        } else {
            out.push(String::new());
        }
        out.push("[mapping]".into());
        out.extend((0..4).map(|f| format!("{} = {}", FACE_KEYS[f], places[f])));
    }
    let nl = if crlf { "\r\n" } else { "\n" };
    let mut s = out.join(nl);
    s.push_str(nl);
    s.chars().map(|c| c as u8).collect()
}

/// Each byte as one char (Latin-1), so any bytes, ANSI or UTF-8, go back out
/// unchanged; the face lines themselves are ASCII.
fn bytes_text(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| b as char).collect()
}

/// A key's name as the games show it (bof4_controls.c key_name): SDL's,
/// shortened, punctuation by name; "None" for no key.
pub fn key_name(sc: i32, mods: i32) -> String {
    const SHORT: [(&str, &str); 32] = [
        ("Return", "Enter"), ("Escape", "Esc"), ("Backspace", "Bksp"), ("Left Shift", "LShift"),
        ("Right Shift", "RShift"), ("Left Ctrl", "LCtrl"), ("Right Ctrl", "RCtrl"),
        ("Left Alt", "LAlt"), ("Right Alt", "RAlt"), ("Left GUI", "LWin"), ("Right GUI", "RWin"),
        ("PageUp", "PgUp"), ("PageDown", "PgDn"), ("CapsLock", "Caps"), ("Delete", "Del"),
        ("Insert", "Ins"), ("`", "Grave"), ("-", "Minus"), ("=", "Equal"), ("[", "LBrk"),
        ("]", "RBrk"), ("\\", "Bslash"), (";", "Semi"), ("'", "Apos"), (",", "Comma"),
        (".", "Dot"), ("/", "Slash"), ("Keypad +", "Num+"), ("Keypad -", "Num-"),
        ("Keypad *", "Num*"), ("Keypad /", "Num/"), ("Keypad Enter", "NumEnter"),
    ];
    if sc <= 0 {
        return "None".into();
    }
    if (513..=517).contains(&sc) {
        return format!("Mouse{}", sc - 512);
    }
    let mut out = String::new();
    for (bit, name) in [(MOD_CTRL, "Ctrl+"), (MOD_ALT, "Alt+"), (MOD_SHIFT, "Shift+")] {
        if mods & bit != 0 {
            out.push_str(name);
        }
    }
    // SAFETY: SDL's static name table; needs no SDL_Init.
    let name = text(unsafe { sdl3_sys::keyboard::SDL_GetScancodeName(sdl3_sys::scancode::SDL_Scancode(sc)) });
    let name = if name.is_empty() { "?".to_owned() } else { name };
    let name = SHORT.iter().find(|(s, _)| *s == name).map_or(name.as_str(), |(_, o)| o);
    match name.strip_prefix("Keypad ") {
        Some(rest) => out.push_str(&format!("Num{rest}")),
        None => out.push_str(name),
    }
    out
}

/// GPUI's key name (Keystroke::key) as an SDL scancode; 0 for a key the
/// launcher cannot tell (the games still take it in their own window).
pub fn scancode_of(key: &str) -> i32 {
    // shortcut: GPUI does not tell the numeric keypad or the right-hand modifiers apart; their rows take the main keys
    let b = key.as_bytes();
    if b.len() == 1 {
        let c = b[0].to_ascii_lowercase();
        return match c {
            b'a'..=b'z' => 4 + i32::from(c - b'a'),
            b'1'..=b'9' => 30 + i32::from(c - b'1'),
            b'0' => 39,
            b'-' => 45,
            b'=' => 46,
            b'[' => 47,
            b']' => 48,
            b'\\' => 49,
            b';' => 51,
            b'\'' => 52,
            b'`' => 53,
            b',' => 54,
            b'.' => 55,
            b'/' => 56,
            b' ' => 44,
            _ => 0,
        };
    }
    if let Some(n) = key.strip_prefix('f').and_then(|n| n.parse::<i32>().ok()) {
        return match n {
            1..=12 => 57 + n,
            13..=24 => 104 + n - 13,
            _ => 0,
        };
    }
    match key {
        "enter" => 40,
        "escape" => 41,
        "backspace" => 42,
        "tab" => 43,
        "space" => 44,
        "capslock" => 57,
        "printscreen" => 70,
        "scrolllock" => 71,
        "pause" => 72,
        "insert" => 73,
        "home" => 74,
        "pageup" => 75,
        "delete" => 76,
        "end" => 77,
        "pagedown" => 78,
        "right" => 79,
        "left" => 80,
        "down" => 81,
        "up" => 82,
        "numlock" => 83,
        "control" => 224,
        "shift" => 225,
        "alt" => 226,
        "platform" => 227,
        _ => 0,
    }
}

/// The adapter's and the keybinds' state is one static C state: tests that change it take turns.
#[cfg(test)]
pub(crate) fn adapter() -> std::sync::MutexGuard<'static, ()> {
    static ADAPTER: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ADAPTER.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two key rows of one tab with keys, the first a pad key if `pad`.
    fn two_keys(c: &Controls) -> Option<(usize, usize, usize)> {
        (0..c.tabs()).find_map(|t| {
            let keys: Vec<usize> = (0..c.rows(t)).filter(|&r| c.kind(t, r) == Kind::Key).collect();
            let hot: Vec<usize> = keys.iter().copied().filter(|&r| c.key_mods(t, r)).collect();
            match (&keys[..], &hot[..]) {
                (_, [a, b, ..]) => Some((t, *a, *b)),
                _ => None,
            }
        })
    }

    #[test]
    fn swap_trades_keys_and_mods_only_between_hotkeys() {
        let _g = adapter();
        let mut c = Controls::new();
        let Some((t, a, b)) = two_keys(&c) else { return };
        c.key_set(t, a, 58, MOD_CTRL); // F1 + Ctrl
        c.key_set(t, b, 59, MOD_ALT); // F2 + Alt
        c.resolve_clash(t, a, b, 59, MOD_ALT, true);
        assert_eq!(c.key(t, a), (59, MOD_ALT));
        assert_eq!(c.key(t, b), (58, MOD_CTRL));
        // a hotkey's mods do not go to a pad key row
        let pad = (0..c.rows(t)).find(|&r| c.kind(t, r) == Kind::Key && !c.key_mods(t, r));
        if let Some(p) = pad {
            c.key_set(t, p, 60, 0);
            c.resolve_clash(t, a, p, 60, 0, true);
            assert_eq!(c.key(t, p), (59, 0));
        }
        // without swap the other row keeps its key (not a pair of pad keys)
        c.key_set(t, a, 61, 0);
        c.key_set(t, b, 62, 0);
        c.resolve_clash(t, a, b, 62, 0, false);
        assert_eq!((c.key(t, a).0, c.key(t, b).0), (62, 62));
    }

    #[test]
    fn bof4_pad_defaults_keep_auto_battle_and_icons() {
        if crate::game::config().game.name != "Wyrmbreath IV" {
            return;
        }
        let _g = adapter();
        let mut c = Controls::new();
        let pad = (0..c.tabs()).find(|&t| c.tab_key(t) == "pad").unwrap();
        let kept: Vec<usize> = (0..c.rows(pad))
            .filter(|&r| { let l = c.label(pad, r, false); l == "Icons" || l == "Auto stop" || (l.contains("L3") && l.contains("R3")) })
            .filter(|&r| c.kind(pad, r) == Kind::Choice)
            .collect();
        assert!(!kept.is_empty(), "no Icons / auto-battle rows found");
        let face = (0..c.rows(pad)).find(|&r| c.kind(pad, r) == Kind::Face).unwrap();
        for &r in &kept {
            let v = (c.get(pad, r) + 1) % c.values(pad, r);
            c.set(pad, r, v);
        }
        let set: Vec<usize> = kept.iter().map(|&r| c.get(pad, r)).collect();
        c.set(pad, face, (c.get(pad, face) + 1) % c.values(pad, face));
        let before_face = c.get(pad, face);
        c.defaults(pad);
        assert_eq!(kept.iter().map(|&r| c.get(pad, r)).collect::<Vec<_>>(), set);
        assert_ne!(c.get(pad, face), before_face, "the face buttons go back");
    }

    #[test]
    fn bof4_a_pressed_button_swaps_jobs() {
        if crate::game::config().game.name != "Wyrmbreath IV" {
            return;
        }
        let _g = adapter();
        let mut c = Controls::new();
        let pad = (0..c.tabs()).find(|&t| c.tab_key(t) == "pad").unwrap();
        let faces: Vec<usize> = (0..c.rows(pad)).filter(|&r| c.kind(pad, r) == Kind::Face).collect();
        c.defaults(pad);
        let (cross, circle) = (faces[0], faces[1]);
        let (j0, j1) = (c.get(pad, cross), c.get(pad, circle));
        assert_eq!(c.face_press(pad, cross, "b"), FACES);
        assert_eq!((c.get(pad, cross), c.get(pad, circle)), (j1, j0));
        assert_eq!(c.face_press(pad, cross, "back"), 0);
        assert_eq!(c.face_press(pad, cross, "leftshoulder"), 0);
    }

    #[test]
    fn faces_read_like_the_runtime() {
        let ini = b"[controller]\nenabled = true ; on\n[MAPPING]\nCross = A, LeftShoulder\ncircle = none\n# square = b\n";
        assert_eq!(face_sources(ini), ["a,leftshoulder".to_owned(), String::new(), "y".into(), "x".into()]);
        assert_eq!(face_sources(b"[controller]\nenabled = off\n"), [String::new(), String::new(), String::new(), String::new()]);
        assert_eq!(face_sources(b""), FACE_DEFAULTS.map(str::to_owned));
    }

    #[test]
    fn input_ini_bytes_come_back_as_they_were() {
        let ini = b"; bot\xe3o (ANSI)\r\n[mapping]\r\ncross = a\r\n";
        let out = faces_write(Some(ini), &["b".into(), "a".into(), "y".into(), "x".into()]);
        assert!(out.starts_with(b"; bot\xe3o (ANSI)\r\n[mapping]\r\ncross = b\r\n"), "{:?}", String::from_utf8_lossy(&out));
    }

    #[test]
    fn faces_written_like_the_runtime() {
        let places = ["b", "a", "y", "x"].map(str::to_owned);
        let old = b"; head\n[controller]\nenabled = true\n\n[mapping]\ncross = a\nstart = start\n\n[mapping.03ab]\ncircle = b\n";
        let out = String::from_utf8(faces_write(Some(old), &places)).unwrap();
        assert_eq!(
            out,
            "; head\n[controller]\nenabled = true\n\n[mapping]\ncross = b\nstart = start\ncircle = a\ntriangle = y\nsquare = x\n\n[mapping.03ab]\ncircle = a\n"
        );
        // no [mapping]: added; CRLF kept
        let out = String::from_utf8(faces_write(Some(b"[controller]\r\nenabled = 1\r\n"), &places)).unwrap();
        assert_eq!(out, "[controller]\r\nenabled = 1\r\n\r\n[mapping]\r\ncross = b\r\ncircle = a\r\ntriangle = y\r\nsquare = x\r\n");
        assert!(String::from_utf8(faces_write(None, &places)).unwrap().contains("[mapping]\ncross = b\n"));
    }

    #[test]
    fn key_names_and_scancodes() {
        assert_eq!(key_name(0, 0), "None");
        assert_eq!(key_name(40, 0), "Enter");
        assert_eq!(key_name(60, MOD_SHIFT | MOD_CTRL), "Ctrl+Shift+F3");
        assert_eq!(key_name(89, 0), "Num1");
        assert_eq!(key_name(45, 0), "Minus");
        assert_eq!((scancode_of("a"), scancode_of("0"), scancode_of("f12"), scancode_of("enter"), scancode_of("shift")), (4, 39, 69, 40, 225));
    }

    #[test]
    fn translation_by_text_template_and_parts() {
        let mut c = Controls::new();
        c.pt = toml::from_str(
            "same = [\"L2\"]\n[text]\n\"Up\" = \"Cima\"\n\"Turbo\" = \"Turbo\"\n[templates]\n\"Shortcuts: {} held +\" = \"Atalhos: {} segurado +\"\n",
        )
        .unwrap();
        c.templates = c.pt.templates.iter().map(|(a, b)| (a.clone(), b.clone())).collect();
        assert_eq!(c.tr("L2 + Up", true), "L2 + Cima");
        assert_eq!(c.tr("Shortcuts: L2 held +", true), "Atalhos: L2 segurado +");
        assert_eq!(c.lookup("Nothing"), None);
        assert_eq!(c.tr("Nothing", true), "Nothing");
    }

    #[test]
    fn every_text_has_portuguese() {
        let _g = adapter();
        let dir = std::env::temp_dir().join(format!("psx-launcher-controls-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut c = Controls::new();
        c.load(&dir);
        let missing = c.pt_problems();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(missing, Vec::<String>::new());
    }
}
