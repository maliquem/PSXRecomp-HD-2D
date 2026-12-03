//! Save states across an update. A state (.pst) holds the hash of the code
//! that made it; a new package lists in update_manifest.txt its own hash and
//! the older ones whose states still load. Those get the new hash written in
//! place (4 bytes, the date kept); all are copied to backup_states first.

use std::fs;
use std::path::{Path, PathBuf};

pub const BACKUP: &str = "backup_states";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Manifest {
    /// 0: no manifest (a package before this, or none installed)
    pub hash: u32,
    pub from: Vec<u32>,
}

fn hex32(s: &str) -> Option<u32> {
    (s.len() == 8).then(|| u32::from_str_radix(s, 16).ok()).flatten()
}

/// update_manifest.txt (or update\restamp.txt); a missing file is hash 0.
pub fn manifest_read(path: &Path) -> Manifest {
    let mut m = Manifest::default();
    let Ok(bytes) = fs::read(path) else { return m };
    for line in String::from_utf8_lossy(&bytes).split('\n') {
        let l = line.trim_end_matches(['\r', ' ']);
        if let Some(h) = l.strip_prefix("codegen_hash=").and_then(hex32) {
            m.hash = h;
        } else if let Some(list) = l.strip_prefix("restamp_from=") {
            m.from.extend(list.split(',').filter_map(hex32));
        }
    }
    m
}

pub fn manifest_text(m: &Manifest) -> String {
    let from: Vec<String> = m.from.iter().map(|h| format!("{h:08X}")).collect();
    format!("codegen_hash={:08X}\nrestamp_from={}\n", m.hash, from.join(","))
}

/// Magic "BXSP" and the hash at 16 (boot_state.c's header); None: not a save state.
fn state_hash(path: &Path) -> Option<u32> {
    use std::io::Read as _;
    let mut h = [0u8; 20];
    fs::File::open(path).ok()?.read_exact(&mut h).ok()?;
    (&h[..4] == b"BXSP").then(|| u32::from_le_bytes([h[16], h[17], h[18], h[19]]))
}

fn is_pst(name: &str) -> bool {
    name.len() > 4 && name.to_ascii_lowercase().ends_with(".pst")
}

pub(crate) fn names(dir: &Path, dirs: bool) -> Vec<String> {
    let Ok(rd) = fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<String> = rd
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| if dirs { t.is_dir() } else { t.is_file() }))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    out.sort();
    out
}

#[derive(Debug, Default)]
pub struct Scan {
    /// paths relative to the saves folder
    pub restamp: Vec<String>,
    /// another hash, not in restamp_from: they will not load
    pub old: Vec<String>,
}

/// `<saves>\*.pst` and `<saves>\<bios>\*.pst` (the game keeps them per BIOS); skips the backup.
pub fn scan(saves: &Path, m: &Manifest) -> Scan {
    let mut s = Scan::default();
    if m.hash == 0 {
        return s;
    }
    let subs = std::iter::once(String::new()).chain(names(saves, true).into_iter().filter(|d| !d.eq_ignore_ascii_case(BACKUP)));
    for sub in subs {
        let dir = if sub.is_empty() { saves.to_path_buf() } else { saves.join(&sub) };
        for f in names(&dir, false) {
            let Some(h) = is_pst(&f).then(|| state_hash(&dir.join(&f))).flatten() else { continue };
            if h == m.hash {
                continue;
            }
            let rel = if sub.is_empty() { f } else { format!("{sub}\\{f}") };
            if m.from.contains(&h) { &mut s.restamp } else { &mut s.old }.push(rel);
        }
    }
    s
}

/// Why the copy before an update failed; nothing was changed then.
#[derive(Clone, Debug, PartialEq)]
pub enum BackupError {
    /// A state could not be copied into this folder.
    Copy(PathBuf),
    /// The finished copy could not take this folder's place.
    Place(PathBuf),
}

/// Copies `files` into `<saves>\backup_states`, replacing the last update's
/// copy only once every file is in. `done` counts the files copied.
pub fn backup(saves: &Path, files: &[String], done: &std::sync::atomic::AtomicUsize) -> Result<(), BackupError> {
    let dst = saves.join(BACKUP);
    let tmp = saves.join(format!("{BACKUP}.new"));
    let _ = fs::remove_dir_all(&tmp);
    for rel in files {
        let to = tmp.join(rel);
        let copied = to.parent().is_some_and(|p| fs::create_dir_all(p).is_ok()) && fs::copy(saves.join(rel), &to).is_ok();
        if !copied {
            let _ = fs::remove_dir_all(&tmp);
            return Err(BackupError::Copy(dst));
        }
        done.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    // the copy of the last update gives way to this one, and comes back if this one cannot go in
    let old = saves.join(format!("{BACKUP}.old"));
    let _ = fs::remove_dir_all(&old);
    let had_old = dst.exists() && fs::rename(&dst, &old).is_ok();
    if dst.exists() || fs::rename(&tmp, &dst).is_err() {
        if had_old {
            let _ = fs::rename(&old, &dst);
        }
        let _ = fs::remove_dir_all(&tmp);
        return Err(BackupError::Place(dst));
    }
    let _ = fs::remove_dir_all(&old);
    Ok(())
}

/// 1: re-stamped, 0: not one to re-stamp, -1: failed.
pub fn restamp(path: &Path, m: &Manifest) -> i32 {
    use std::io::{Seek as _, SeekFrom, Write as _};
    use std::os::windows::fs::FileTimesExt as _;
    let Some(h) = state_hash(path) else { return 0 };
    if !m.from.contains(&h) {
        return 0;
    }
    let Ok(mut f) = fs::OpenOptions::new().read(true).write(true).open(path) else { return -1 };
    let times = f.metadata().ok().and_then(|md| {
        Some(fs::FileTimes::new().set_created(md.created().ok()?).set_accessed(md.accessed().ok()?).set_modified(md.modified().ok()?))
    });
    // the 4 bytes in place: the rest of the file is never rewritten
    let ok = f.seek(SeekFrom::Start(16)).is_ok() && f.write_all(&m.hash.to_le_bytes()).is_ok();
    if let Some(t) = times {
        let _ = f.set_times(t); // the game's menu shows the file's date
    }
    if ok { 1 } else { -1 }
}

/// Puts the backup back; a state saved again since (another date) stays.
/// Returns how many came back, -1 without a backup.
pub fn restore(saves: &Path) -> i32 {
    let src = saves.join(BACKUP);
    if !src.is_dir() {
        return -1;
    }
    let mtime = |p: &Path| fs::metadata(p).and_then(|m| m.modified()).ok();
    let mut n = 0;
    for sub in std::iter::once(String::new()).chain(names(&src, true)) {
        let dir = if sub.is_empty() { src.clone() } else { src.join(&sub) };
        for f in names(&dir, false).into_iter().filter(|f| is_pst(f)) {
            let rel: PathBuf = if sub.is_empty() { f.into() } else { Path::new(&sub).join(f) };
            let now = saves.join(&rel);
            if now.exists() && mtime(&now) != mtime(&src.join(&rel)) {
                continue;
            }
            let _ = fs::create_dir_all(now.parent().unwrap_or(saves));
            n += fs::copy(src.join(&rel), &now).is_ok() as i32;
        }
    }
    n
}

fn restamp_file(game_dir: &Path) -> PathBuf {
    game_dir.join("update").join("restamp.txt")
}

/// An update that has to re-stamp after the launcher restarts.
pub fn set_pending(game_dir: &Path, m: &Manifest) -> std::io::Result<()> {
    fs::create_dir_all(game_dir.join("update"))?;
    crate::files::write_file(&restamp_file(game_dir), manifest_text(m).as_bytes())
}

pub fn pending(game_dir: &Path) -> Manifest {
    manifest_read(&restamp_file(game_dir))
}

pub fn clear_pending(game_dir: &Path) {
    let _ = fs::remove_file(restamp_file(game_dir));
}
