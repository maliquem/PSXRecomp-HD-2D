//! The game's graphics options: c/launcher_options.h, implemented by the
//! game's adapter on top of its own options table (build.rs compiles both).
//! The C keeps one set of values, so every call is on the UI thread (or, in a
//! selftest, the only thread). English texts come from the C; Portuguese from
//! the game's options_pt.toml, embedded; whatever it lacks shows in English.

use crate::files;
use serde::Deserialize;
use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_int};
use std::path::Path;

mod sys {
    use std::ffi::{c_char, c_int};
    unsafe extern "C" {
        pub fn lo_tab_count() -> c_int;
        pub fn lo_tab_key(tab: c_int) -> *const c_char;
        pub fn lo_tab_name(tab: c_int) -> *const c_char;
        pub fn lo_tab_rows(tab: c_int, rows: *mut *const c_int) -> c_int;
        pub fn lo_option_count() -> c_int;
        pub fn lo_option_key(o: c_int) -> *const c_char;
        pub fn lo_option_name(o: c_int) -> *const c_char;
        pub fn lo_option_help(o: c_int) -> *const c_char;
        pub fn lo_option_values(o: c_int) -> c_int;
        pub fn lo_option_label(o: c_int, v: c_int) -> *const c_char;
        pub fn lo_option_weight(o: c_int) -> c_int;
        pub fn lo_option_flags(o: c_int) -> c_int;
        pub fn lo_option_why(o: c_int) -> c_int;
        pub fn lo_option_needs(o: c_int) -> c_int;
        pub fn lo_option_off_value(o: c_int) -> c_int;
        pub fn lo_get(o: c_int) -> c_int;
        pub fn lo_set(o: c_int, v: c_int);
        pub fn lo_load(ss: c_int, window_width: c_int) -> c_int;
        pub fn lo_save() -> c_int;
        pub fn lo_defaults(ss: c_int, window_width: c_int);
        pub fn lo_reset(o: c_int, ss: c_int, window_width: c_int);
        pub fn lo_profile_count() -> c_int;
        pub fn lo_profile_name(p: c_int) -> *const c_char;
        pub fn lo_profile_help(p: c_int) -> *const c_char;
        pub fn lo_profile_now() -> c_int;
        pub fn lo_profile_set(p: c_int);
        pub fn lo_profile_for_gpu() -> c_int;
        pub fn lo_look_now() -> c_int;
        pub fn lo_look_values(out: *mut c_char, size: c_int) -> c_int;
        pub fn lo_look_set(enhanced: c_int, saved: *const c_char);
    }
}

/// A tab row that is not one of the table's options.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Row {
    Option(i32),
    Profile,
    Look,
    Renderer,
    Hdr,
}

pub const SLIDER: i32 = 1;
pub const PROFILE: i32 = 2;
pub const HOST: i32 = 4;
pub const SOON: i32 = 8;
pub const UNDER_HDR: i32 = 16;
pub const VULKAN: i32 = 32;

/// Why an option does nothing now (LO_WHY_*).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Why {
    Fix3d,
    Crt,
    CrtLacks,
    Curve,
    Gi,
    Filter,
    Sun,
}

/// LO_WHY_* 1.. in order.
const WHYS: [Why; 7] = [Why::Fix3d, Why::Crt, Why::CrtLacks, Why::Curve, Why::Gi, Why::Filter, Why::Sun];

/// What lo_load found.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Loaded {
    File,
    NoFile,
    /// Written by a newer game: shown, never written.
    Newer,
}

#[derive(Deserialize, Default)]
struct PtText {
    #[serde(default)]
    name: String,
    #[serde(default)]
    help: String,
    #[serde(default)]
    labels: Vec<String>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Pt {
    #[serde(default)]
    tabs: HashMap<String, String>,
    #[serde(default)]
    profiles: Vec<PtText>,
    #[serde(default)]
    options: HashMap<String, PtText>,
}

fn text(p: *const c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    // SAFETY: the adapter returns NUL-terminated static strings.
    unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
}

/// Runs `f` with `dir` as the current directory (the games' C opens their
/// file by name), then goes back. One at a time: the directory is the process's.
pub(crate) fn in_dir<T>(dir: &Path, f: impl FnOnce() -> T) -> std::io::Result<T> {
    static CWD: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _turn = CWD.lock().unwrap_or_else(|e| e.into_inner());
    let before = std::env::current_dir()?;
    std::env::set_current_dir(dir)?;
    let out = f();
    std::env::set_current_dir(before)?;
    Ok(out)
}

pub struct Options {
    pt: Pt,
    /// settings.toml's [video] supersampling and window_width (0: absent).
    ss: i32,
    window_width: i32,
}

impl Options {
    /// The texts; the values are the game's defaults until `load`.
    pub fn new() -> Options {
        let pt: Pt = toml::from_str(crate::game::OPTIONS_PT).unwrap_or_else(|e| panic!("options_pt.toml: {e}"));
        // SAFETY: no pointers; UI thread.
        unsafe { sys::lo_defaults(0, 0) };
        Options { pt, ss: 0, window_width: 0 }
    }

    pub fn tabs(&self) -> usize {
        // SAFETY: plain call.
        unsafe { sys::lo_tab_count() as usize }
    }

    pub fn tab_key(&self, t: usize) -> String {
        // SAFETY: static string.
        text(unsafe { sys::lo_tab_key(t as c_int) })
    }

    pub fn tab_name(&self, t: usize, pt: bool) -> String {
        let key = self.tab_key(t);
        match self.pt.tabs.get(&key) {
            Some(s) if pt && !s.is_empty() => s.clone(),
            // SAFETY: static string.
            _ => text(unsafe { sys::lo_tab_name(t as c_int) }),
        }
    }

    pub fn tab_rows(&self, t: usize) -> Vec<Row> {
        let mut rows: *const c_int = std::ptr::null();
        // SAFETY: the adapter points `rows` at a static array of the returned length.
        let n = unsafe { sys::lo_tab_rows(t as c_int, &mut rows) };
        if rows.is_null() || n <= 0 {
            return Vec::new();
        }
        // SAFETY: as above.
        let ids = unsafe { std::slice::from_raw_parts(rows, n as usize) };
        ids.iter()
            .map(|&r| match r {
                -1 => Row::Profile,
                -2 => Row::Look,
                -3 => Row::Renderer,
                -4 => Row::Hdr,
                o => Row::Option(o),
            })
            .collect()
    }

    pub fn count(&self) -> i32 {
        // SAFETY: plain call.
        unsafe { sys::lo_option_count() }
    }

    pub fn key(&self, o: i32) -> String {
        // SAFETY: static string.
        text(unsafe { sys::lo_option_key(o) })
    }

    fn pt_of(&self, o: i32, pt: bool) -> Option<&PtText> {
        pt.then(|| self.pt.options.get(&self.key(o))).flatten()
    }

    pub fn name(&self, o: i32, pt: bool) -> String {
        match self.pt_of(o, pt) {
            Some(t) if !t.name.is_empty() => t.name.clone(),
            // SAFETY: static string.
            _ => text(unsafe { sys::lo_option_name(o) }),
        }
    }

    /// One paragraph: the C's '\n' only fitted its own column.
    pub fn help(&self, o: i32, pt: bool) -> String {
        let s = match self.pt_of(o, pt) {
            Some(t) if !t.help.is_empty() => t.help.clone(),
            // SAFETY: static string.
            _ => text(unsafe { sys::lo_option_help(o) }),
        };
        s.replace('\n', " ")
    }

    pub fn values(&self, o: i32) -> i32 {
        // SAFETY: plain call.
        unsafe { sys::lo_option_values(o) }
    }

    /// The value's text: a slider's number, else its label.
    pub fn label(&self, o: i32, v: i32, pt: bool) -> String {
        if self.flags(o) & SLIDER != 0 {
            return v.to_string();
        }
        if let Some(t) = self.pt_of(o, pt).and_then(|t| t.labels.get(v as usize)).filter(|s| !s.is_empty()) {
            return t.clone();
        }
        // SAFETY: static string or NULL.
        text(unsafe { sys::lo_option_label(o, v) })
    }

    pub fn weight(&self, o: i32) -> u8 {
        // SAFETY: plain call.
        unsafe { sys::lo_option_weight(o) }.clamp(0, 3) as u8
    }

    pub fn flags(&self, o: i32) -> i32 {
        // SAFETY: plain call.
        unsafe { sys::lo_option_flags(o) }
    }

    pub fn why(&self, o: i32) -> Option<Why> {
        // SAFETY: plain call.
        let n = unsafe { sys::lo_option_why(o) };
        usize::try_from(n - 1).ok().and_then(|i| WHYS.get(i).copied())
    }

    /// What the option may wait for, whatever the values now.
    pub fn needs(&self, o: i32) -> Vec<Why> {
        // SAFETY: plain call.
        let bits = unsafe { sys::lo_option_needs(o) };
        WHYS.iter().enumerate().filter(|(i, _)| bits & (1 << (i + 1)) != 0).map(|(_, w)| *w).collect()
    }

    /// The value at which the option does nothing; None when the game does not say.
    pub fn off_value(&self, o: i32) -> Option<i32> {
        // SAFETY: plain call.
        Some(unsafe { sys::lo_option_off_value(o) }).filter(|&v| v >= 0)
    }

    /// The profile made for this PC's graphics card; None when there is none.
    pub fn profile_for_gpu(&self) -> Option<i32> {
        // SAFETY: plain call; the game asks the hardware once and keeps the answer.
        Some(unsafe { sys::lo_profile_for_gpu() }).filter(|&p| p > 0 && p < self.profiles())
    }

    pub fn get(&self, o: i32) -> i32 {
        // SAFETY: plain call.
        unsafe { sys::lo_get(o) }
    }

    pub fn set(&mut self, o: i32, v: i32) {
        // SAFETY: plain call; the adapter clamps.
        unsafe { sys::lo_set(o, v) }
    }

    /// Every option at the game's default, as with no settings file.
    pub fn defaults(&mut self) {
        // SAFETY: plain call.
        unsafe { sys::lo_defaults(self.ss, self.window_width) }
    }

    pub fn reset(&mut self, o: i32) {
        // SAFETY: plain call.
        unsafe { sys::lo_reset(o, self.ss, self.window_width) }
    }

    /// Reads the game's file in `dir` (the player's folder) and the window
    /// rows from its settings.toml.
    pub fn load(&mut self, dir: &Path) -> Loaded {
        self.ss = files::video_int(dir, "supersampling").unwrap_or(0).clamp(0, 64) as i32;
        self.window_width = files::video_int(dir, "window_width").unwrap_or(0).clamp(0, 1 << 16) as i32;
        let (ss, ww) = (self.ss, self.window_width);
        // SAFETY: plain call, inside the player's folder.
        let r = in_dir(dir, || unsafe { sys::lo_load(ss, ww) }).unwrap_or_else(|_| {
            // SAFETY: plain call.
            unsafe { sys::lo_defaults(ss, ww) };
            0
        });
        self.load_host(dir);
        match r {
            1 => Loaded::File,
            -1 => Loaded::Newer,
            _ => Loaded::NoFile,
        }
    }

    /// Writes the game's file into `dir`; false when it could not (or a
    /// newer game's file is there).
    pub fn save(&self, dir: &Path) -> bool {
        // SAFETY: plain call, inside the player's folder.
        in_dir(dir, || unsafe { sys::lo_save() } != 0).unwrap_or(false)
    }

    /// The window rows (HOST) are settings.toml's: mode is [video]
    /// fullscreen (0 window, 1 borderless; value 0 is Borderless), size is
    /// window_width (a 4:3 window, 240 lines times the value + 1), vsync.
    fn load_host(&mut self, dir: &Path) {
        for o in 0..self.count() {
            if self.flags(o) & HOST == 0 {
                continue;
            }
            let v = match self.key(o).as_str() {
                "mode" => files::video_int(dir, "fullscreen").map(|f| if f == 0 { 1 } else { 0 }),
                "size" => files::video_int(dir, "window_width").map(|w| size_of_width(w as i32)),
                "vsync" => files::vsync_load(dir).map(i32::from),
                _ => None,
            };
            if let Some(v) = v {
                self.set(o, v);
            }
        }
    }

    /// A window row's value into settings.toml; other rows have nothing there.
    pub fn save_host(&self, dir: &Path, o: i32) -> std::io::Result<()> {
        if self.flags(o) & HOST == 0 {
            return Ok(());
        }
        let v = self.get(o);
        match self.key(o).as_str() {
            "mode" => files::video_int_save(dir, "fullscreen", if v == 0 { 1 } else { 0 }),
            "size" => files::video_int_save(dir, "window_width", 320 * (i64::from(v) + 1)),
            "vsync" => files::vsync_save(dir, v != 0),
            _ => Ok(()),
        }
    }

    pub fn profiles(&self) -> i32 {
        // SAFETY: plain call.
        unsafe { sys::lo_profile_count() }
    }

    pub fn profile_name(&self, p: i32, pt: bool) -> String {
        match self.pt.profiles.get(p as usize) {
            Some(t) if pt && !t.name.is_empty() => t.name.clone(),
            // SAFETY: static string.
            _ => text(unsafe { sys::lo_profile_name(p) }),
        }
    }

    pub fn profile_help(&self, p: i32, pt: bool) -> String {
        let s = match self.pt.profiles.get(p as usize) {
            Some(t) if pt && !t.help.is_empty() => t.help.clone(),
            // SAFETY: static string.
            _ => text(unsafe { sys::lo_profile_help(p) }),
        };
        s.replace('\n', " ")
    }

    /// 0: Custom (no profile matches).
    pub fn profile_now(&self) -> i32 {
        // SAFETY: plain call.
        unsafe { sys::lo_profile_now() }
    }

    pub fn profile_set(&mut self, p: i32) {
        // SAFETY: plain call.
        unsafe { sys::lo_profile_set(p) }
    }

    /// Visual: Original (false) or Enhanced (true).
    pub fn look_enhanced(&self) -> bool {
        // SAFETY: plain call.
        unsafe { sys::lo_look_now() != 0 }
    }

    /// The look's rows as text, for the launcher's ini.
    pub fn look_values(&self) -> String {
        let mut buf = vec![0u8; 512];
        // SAFETY: the adapter writes at most `size` bytes, NUL included.
        let n = unsafe { sys::lo_look_values(buf.as_mut_ptr().cast(), buf.len() as c_int) };
        buf.truncate(n.max(0) as usize);
        String::from_utf8_lossy(&buf).into_owned()
    }

    /// Enhanced brings `saved` (look_values' text) back, or the game's Enhanced.
    pub fn look_set(&mut self, enhanced: bool, saved: &str) {
        let saved = CString::new(saved).unwrap_or_default();
        // SAFETY: NUL-terminated, read during the call only.
        unsafe { sys::lo_look_set(c_int::from(enhanced), saved.as_ptr()) }
    }

    #[cfg(test)]
    /// Option keys the Portuguese file names that the table lacks, and
    /// labels whose count differs from the option's values.
    pub fn pt_problems(&self) -> Vec<String> {
        let keys: Vec<String> = (0..self.count()).map(|o| self.key(o)).collect();
        let mut out: Vec<String> = self.pt.options.keys().filter(|k| !keys.contains(k)).map(|k| format!("unknown option {k}")).collect();
        for (o, k) in keys.iter().enumerate() {
            let o = o as i32;
            let Some(t) = self.pt.options.get(k) else { continue };
            if self.flags(o) & SLIDER == 0 && !t.labels.is_empty() && t.labels.len() as i32 != self.values(o) {
                out.push(format!("{k}: {} labels for {} values", t.labels.len(), self.values(o)));
            }
        }
        out.sort();
        out
    }
}

/// window_width → Size: the window is 4:3, its height 240 lines × (Size + 1).
pub fn size_of_width(w: i32) -> i32 {
    let m = (w * 3 / 4 + 120) / 240;
    if m <= 1 { 0 } else if m > 8 { 7 } else { m - 1 }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// options_pt.toml names only the table's options, with one label per value.
    #[test]
    fn pt_texts_fit_the_table() {
        assert_eq!(Options::new().pt_problems(), Vec::<String>::new());
    }

    #[test]
    fn size_round_trips() {
        for v in 0..8 {
            assert_eq!(size_of_width(320 * (v + 1)), v);
        }
        assert_eq!(size_of_width(960), 2);
        assert_eq!(size_of_width(0), 0);
        assert_eq!(size_of_width(100_000), 7);
    }
}
