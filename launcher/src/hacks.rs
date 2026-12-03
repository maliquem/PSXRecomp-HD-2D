//! BoF4's disc patches, shown to the player as Mods: where their files are,
//! which are on, and the disc image made with them. The image is made by
//! bof4_hackdisc.exe, a separate program under its own licence
//! (launcher/hackdisc/README.md in the game's repository): the two talk only
//! through files in the output folder, as the old launcher did.

use crate::disc::{Status, check_disc, parse_cue};
use crate::files::ini::{Ini, atoi};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::time::Duration;

pub const TOOL: &str = "bof4_hackdisc.exe";
/// The image's name, as bof4_hackdisc.exe writes it (its k_hacked_name).
pub const HACKED_NAME: &str = "Breath of Fire IV (mods)";
/// The name until 2026-12: a copy with it is made again under the new one.
const OLD_NAME: &str = "Breath of Fire IV (hacks)";
/// The Japanese disc gives Uncensored its 3rd scene.
pub const JP_SERIAL: &str = "SLPS-02728";

/// The four patches, in their order on screen; `key` is their [hacks] key.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hack {
    Descriptions,
    Subtitles,
    Dengeki,
    Uncensored,
}

pub const ALL: [Hack; 4] = [Hack::Descriptions, Hack::Subtitles, Hack::Dengeki, Hack::Uncensored];

impl Hack {
    pub fn key(self) -> &'static str {
        match self {
            Hack::Descriptions => "descriptions",
            Hack::Subtitles => "subtitles",
            Hack::Dengeki => "dengeki",
            Hack::Uncensored => "uncensored",
        }
    }

    /// Its page, where the player gets it.
    pub fn url(self) -> &'static str {
        match self {
            Hack::Descriptions => "https://romhack.ing/database/content/entry/cWoCEgNDQg2YEFfeWecVHQ/breath-of-fire-iv-better-descriptions",
            Hack::Subtitles => "https://www.romhacking.net/hacks/7221/",
            Hack::Dengeki => "https://www.romhacking.net/hacks/7410/",
            Hack::Uncensored => "https://www.romhacking.net/hacks/7192/",
        }
    }

    pub fn site(self) -> &'static str {
        if self == Hack::Descriptions { "romhack.ing" } else { "romhacking.net" }
    }

    /// Who made it, short, on its row.
    pub fn by(self) -> &'static str {
        match self {
            Hack::Descriptions => "Naro",
            Hack::Subtitles => "swosho",
            Hack::Dengeki | Hack::Uncensored => "navarchos",
        }
    }

    /// As their pages give them.
    pub fn credits(self) -> &'static str {
        match self {
            Hack::Descriptions => "Naro (with notes from ZC Liu / Slivers7 and Red Herring / Navarchos)",
            Hack::Subtitles => "swosho (FMV hardsub)",
            Hack::Dengeki => "navarchos (hacking, programming, script editing), Ratty (original translation), FlamePurge (script editing)",
            Hack::Uncensored => {
                "navarchos (hacking, programming, script editing), DarknessSavior (original translations), FlamePurge (translation editing)"
            }
        }
    }

    /// Once on, it stays on: saves made with it may not work without it.
    pub fn permanent(self) -> bool {
        self == Hack::Uncensored
    }
}

/// Where each patch's files are (None: not found).
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Files {
    pub descriptions_ppf: Option<PathBuf>,
    pub fmv_xdelta: Option<PathBuf>,
    /// The folder with AREAM027.EMI.xdelta ...
    pub uncensored_dir: Option<PathBuf>,
    /// The folder with AREAS052.EMI.xdelta ...
    pub dengeki_dir: Option<PathBuf>,
    /// The Japanese disc's .cue.
    pub jp_cue: Option<PathBuf>,
}

impl Files {
    pub fn found(&self, h: Hack) -> bool {
        match h {
            Hack::Descriptions => self.descriptions_ppf.is_some(),
            Hack::Subtitles => self.fmv_xdelta.is_some(),
            Hack::Dengeki => self.dengeki_dir.is_some(),
            Hack::Uncensored => self.uncensored_dir.is_some(),
        }
    }
}

fn is_jp(cue: &Path) -> bool {
    check_disc(cue, &[JP_SERIAL.to_owned()]).status == Status::Ok
}

fn scan(dir: &Path, depth: u32, f: &mut Files) {
    let Ok(read) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = read.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    let has = |name: &str| dir.join(name).is_file();
    let mut dirs = Vec::new();
    for e in entries {
        let full = e.path();
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            dirs.push(full);
            continue;
        }
        let l = e.file_name().to_string_lossy().to_lowercase();
        if l.ends_with(".ppf") && l.contains("better descriptions") && f.descriptions_ppf.is_none() {
            f.descriptions_ppf = Some(full.clone());
        }
        if l == "zbof4.xdelta" && f.fmv_xdelta.is_none() {
            f.fmv_xdelta = Some(full.clone());
        }
        if l == "slus_013.24.2.xdelta" && has("AREAM027.EMI.xdelta") && f.uncensored_dir.is_none() {
            f.uncensored_dir = Some(dir.to_path_buf());
        }
        if l == "areas052.emi.xdelta" && has("AREAD068_palette.xdelta") && f.dengeki_dir.is_none() {
            f.dengeki_dir = Some(dir.to_path_buf());
        }
        if l.ends_with(".cue") && f.jp_cue.is_none() && is_jp(&full) {
            f.jp_cue = Some(full);
        }
    }
    if depth < 4 {
        for d in dirs {
            scan(&d, depth + 1, f);
        }
    }
}

/// The patches folder: `[hacks] folder`, else mods\Patches in the game folder
/// (mods\Hacks, the old launchers' name, while only that one exists).
pub fn folder(ini: &Ini, game_dir: &Path) -> PathBuf {
    if let Some(f) = ini.get("hacks", "folder").filter(|f| !f.is_empty()) {
        return PathBuf::from(f);
    }
    let mods = game_dir.join("mods");
    let old = mods.join("Hacks");
    if old.is_dir() && !mods.join("Patches").is_dir() { old } else { mods.join("Patches") }
}

/// Looks through the patches folder and the folders in it; the Japanese disc
/// chosen by hand counts when it is still that disc.
pub fn find(ini: &Ini, game_dir: &Path) -> Files {
    let mut f = Files::default();
    let dir = folder(ini, game_dir);
    if dir.is_dir() {
        scan(&dir, 0, &mut f);
    }
    if let Some(jp) = ini.get("hacks", "japanese_disc").filter(|p| !p.is_empty()).map(PathBuf::from).filter(|p| is_jp(p)) {
        f.jp_cue = Some(jp);
    }
    f
}

pub fn is_on(ini: &Ini, h: Hack) -> bool {
    atoi(ini.get("hacks", h.key()).unwrap_or("0")) != 0
}

/// What goes into the image: the patches on whose files are there.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Choice {
    pub on: [bool; 4],
    /// Uncensored with the Japanese disc.
    pub third_scene: bool,
}

impl Choice {
    pub fn of(ini: &Ini, files: &Files) -> Choice {
        let on = ALL.map(|h| is_on(ini, h) && files.found(h));
        Choice { on, third_scene: on[3] && files.jp_cue.is_some() }
    }

    pub fn any(&self) -> bool {
        self.on.iter().any(|&o| o)
    }

    pub fn count(&self) -> usize {
        self.on.iter().filter(|&&o| o).count()
    }

    /// RetroAchievements knows the disc by its boot file: Dengeki changes it (an
    /// unknown disc), Uncensored's is known only with the 3rd scene.
    pub fn keeps_achievements(&self) -> bool {
        !self.on[2] && (!self.on[3] || self.third_scene)
    }

    /// As the old launcher wrote it (with Identify at level 3, when Scias joins).
    fn key(&self) -> String {
        let [d, f, k, u] = self.on.map(i32::from);
        format!("d{d} f{f} k{k} u{u} j{} s{}", i32::from(self.on[3] && self.third_scene), if self.on[3] { 3 } else { 0 })
    }
}

/// Where the image with the patches is made: mods\Disc in the game folder.
pub fn hacked_dir(game_dir: &Path) -> PathBuf {
    game_dir.join("mods").join("Disc")
}

/// A disc image made by the Mods (here or by the old launchers): never a stock disc.
pub fn is_copy(cue: &Path) -> bool {
    cue.file_stem().is_some_and(|s| [HACKED_NAME, OLD_NAME].iter().any(|n| s.to_string_lossy().eq_ignore_ascii_case(n)))
}

pub fn hacked_cue(game_dir: &Path) -> PathBuf {
    hacked_dir(game_dir).join(format!("{HACKED_NAME}.cue"))
}

/// What the image must have been made with: the patches and the stock disc.
pub fn stamp(c: &Choice, stock_cue: &Path) -> String {
    let bin = parse_cue(stock_cue).ok().and_then(|t| t.into_iter().next()).map(|t| t.file);
    let (size, mtime) = bin
        .and_then(|b| std::fs::metadata(b).ok())
        .map(|m| (m.len(), m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs())))
        .unwrap_or((0, 0));
    format!("{} | {size} {mtime} | {}", c.key(), stock_cue.display())
}

/// The image there was made with these patches from this disc and still reads.
pub fn ready(ini: &Ini, c: &Choice, stock_cue: &Path, game_dir: &Path, serials: &[String]) -> bool {
    let cue = hacked_cue(game_dir);
    ini.get("hacks", "built") == Some(stamp(c, stock_cue).as_str()) && cue.is_file() && check_disc(&cue, serials).status == Status::Ok
}

/// The image is not kept without patches (650 MB); nor the one the old
/// launchers made in the game folder's hacks folder.
pub fn remove_image(game_dir: &Path) {
    remove_named(game_dir, &[HACKED_NAME, OLD_NAME]);
}

fn remove_named(game_dir: &Path, names: &[&str]) {
    for dir in [hacked_dir(game_dir), game_dir.join("hacks")] {
        for name in names {
            for ext in ["bin", "cue"] {
                let _ = std::fs::remove_file(dir.join(format!("{name}.{ext}")));
            }
        }
    }
}

#[derive(Default)]
pub struct Progress {
    /// 0..1000
    pub permille: AtomicI32,
    /// 0 reading, 1 patching, 2 writing, 3 checking
    pub phase: AtomicI32,
    pub cancel: AtomicBool,
}

#[derive(Debug, PartialEq)]
pub enum BuildError {
    ToolMissing,
    NoFolder,
    CantWrite,
    CantStart,
    Stopped,
    Cancelled,
    /// The tool's own words.
    Tool(String),
}

const JOB: &str = "hackdisc_job.txt";
const STATUS: &str = "hackdisc_status.txt";
const RESULT: &str = "hackdisc_result.txt";
const CANCEL: &str = "hackdisc_cancel";

/// Writes the image into hacked_dir with bof4_hackdisc.exe from the game folder
/// and returns its .cue. Blocks: call it off the window's thread.
pub fn build(game_dir: &Path, stock_cue: &Path, files: &Files, c: &Choice, prog: &Progress) -> Result<PathBuf, BuildError> {
    let tool = game_dir.join(TOOL);
    if !tool.is_file() {
        return Err(BuildError::ToolMissing);
    }
    let out = hacked_dir(game_dir);
    std::fs::create_dir_all(&out).map_err(|_| BuildError::NoFolder)?;
    remove_named(game_dir, &[OLD_NAME]);   // 650 MB the new image replaces
    let [job, status, result, cancel] = [JOB, STATUS, RESULT, CANCEL].map(|n| out.join(n));
    for f in [&status, &result, &cancel] {
        let _ = std::fs::remove_file(f);
    }
    let path = |p: &Option<PathBuf>| p.as_ref().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let flag = |b: bool| if b { "1" } else { "0" };
    let lines = [
        ("stock_cue", stock_cue.to_string_lossy().into_owned()),
        ("out_dir", out.to_string_lossy().into_owned()),
        ("ppf", path(&files.descriptions_ppf)),
        ("fmv", path(&files.fmv_xdelta)),
        ("uncensored", path(&files.uncensored_dir)),
        ("dengeki", path(&files.dengeki_dir)),
        ("jp", path(&files.jp_cue)),
        ("descriptions_on", flag(c.on[0]).into()),
        ("fmv_on", flag(c.on[1]).into()),
        ("dengeki_on", flag(c.on[2]).into()),
        ("uncensored_on", flag(c.on[3]).into()),
        ("third_scene_on", flag(c.third_scene).into()),
        ("scias_level", "3".into()),
    ];
    let text: String = lines.iter().map(|(k, v)| format!("{k}={v}\n")).collect();
    crate::files::write_file(&job, text.as_bytes()).map_err(|_| BuildError::CantWrite)?;
    prog.phase.store(0, Ordering::Relaxed);
    prog.permille.store(0, Ordering::Relaxed);
    let process = crate::platform::HiddenProcess::start(&tool, &format!("\"{}\"", job.display()), &out).map_err(|_| BuildError::CantStart)?;
    let mut cancel_sent = false;
    while process.exit_code().is_none() {
        if let Some((p, ph)) = std::fs::read_to_string(&status).ok().and_then(|s| {
            let mut w = s.split_whitespace().map(|n| n.parse::<i32>());
            Some((w.next()?.ok()?, w.next()?.ok()?))
        }) {
            prog.permille.store(p, Ordering::Relaxed);
            prog.phase.store(ph, Ordering::Relaxed);
        }
        if prog.cancel.load(Ordering::Relaxed) && !cancel_sent {
            cancel_sent = crate::files::write_file(&cancel, b"1").is_ok();
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let r = std::fs::read_to_string(&result);
    for f in [&job, &status, &result, &cancel] {
        let _ = std::fs::remove_file(f);
    }
    let r = r.map_err(|_| BuildError::Stopped)?;
    match r.strip_prefix("ok\n") {
        Some(cue) => {
            prog.permille.store(1000, Ordering::Relaxed);
            Ok(PathBuf::from(cue.trim_end()))
        }
        None if r.trim() == "cancelled" => Err(BuildError::Cancelled),
        None => Err(BuildError::Tool(r.trim().to_owned())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A copy under the old name is still a copy, and goes with the image.
    #[test]
    fn the_old_name_is_a_copy_and_is_removed() {
        let g = std::env::temp_dir().join(format!("psx-launcher-oldname-{}", std::process::id()));
        let old = hacked_dir(&g).join(format!("{OLD_NAME}.cue"));
        std::fs::create_dir_all(hacked_dir(&g)).unwrap();
        std::fs::write(&old, b"x").unwrap();
        assert!(is_copy(&old) && is_copy(&hacked_cue(&g)) && !is_copy(&g.join("Breath of Fire IV.cue")));
        remove_image(&g);
        let gone = !old.exists();
        let _ = std::fs::remove_dir_all(&g);
        assert!(gone);
    }

    #[test]
    fn finds_the_files() {
        let d = std::env::temp_dir().join(format!("psx-launcher-hacks-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let unc = d.join("Uncensored").join("resources");
        std::fs::create_dir_all(&unc).unwrap();
        std::fs::write(d.join("Better Descriptions (PS1 Version).ppf"), b"x").unwrap();
        std::fs::write(unc.join("SLUS_013.24.2.xdelta"), b"x").unwrap();
        std::fs::write(unc.join("AREAM027.EMI.xdelta"), b"x").unwrap();
        let mut ini = Ini::parse("");
        ini.set("hacks", "folder", &d.to_string_lossy());
        let f = find(&ini, Path::new("."));
        assert!(f.found(Hack::Descriptions) && f.found(Hack::Uncensored));
        assert!(!f.found(Hack::Subtitles) && !f.found(Hack::Dengeki));
        assert_eq!(f.uncensored_dir.as_deref(), Some(unc.as_path()));
        // on, but only with its files; Uncensored without the Japanese disc loses achievements
        ini.set("hacks", "uncensored", "1");
        ini.set("hacks", "subtitles", "1");
        let c = Choice::of(&ini, &f);
        assert_eq!((c.count(), c.third_scene, c.keeps_achievements()), (1, false, false));
        assert_eq!(c.key(), "d0 f0 k0 u1 j0 s3");
        let _ = std::fs::remove_dir_all(&d);
    }
}
