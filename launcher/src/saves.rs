//! Saves & backup: what is in the player's folders, the folders moved into a
//! cloud folder (Documents keeps a link to them, as in the old launchers), and
//! dated copies of the saves, restored on request.

use crate::platform;
use crate::states::{BACKUP as STATES_BACKUP, names as entries};
use crate::userdata;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The copies' folder, in the player's folder.
pub const BACKUPS: &str = "Backups";
/// Copies kept: past these, the oldest is removed (her decision, 2026-12-03).
pub const KEEP: usize = 10;

fn lower(p: &Path) -> String {
    p.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase()
}

pub fn same_dir(a: &Path, b: &Path) -> bool {
    lower(a) == lower(b)
}

fn ext_is(name: &str, exts: &[&str]) -> bool {
    name.rsplit_once('.').is_some_and(|(_, e)| exts.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// The saves in `saves`, relative: the memory cards, their options and which
/// disc each save was made on (the runtime's discos.ini), and the save states
/// there and in its per-BIOS folders.
pub fn save_files(saves: &Path) -> Vec<String> {
    let mut out: Vec<String> =
        entries(saves, false).into_iter().filter(|f| ext_is(f, &["mcd", "options", "pst"]) || f.eq_ignore_ascii_case("discos.ini")).collect();
    for d in entries(saves, true) {
        if d.eq_ignore_ascii_case(STATES_BACKUP) || d.eq_ignore_ascii_case(BACKUPS) {
            continue;
        }
        out.extend(entries(&saves.join(&d), false).into_iter().filter(|f| ext_is(f, &["pst"])).map(|f| format!("{d}\\{f}")));
    }
    out
}

#[derive(Clone, Debug, Default)]
pub struct Counts {
    pub cards: usize,
    /// The newest memory card's last change.
    pub cards_changed: Option<SystemTime>,
    pub states: usize,
    pub shots: usize,
    /// The settings files in the player's folder.
    pub settings: Vec<String>,
}

pub fn counts(saves: &Path, shots: &Path, udir: &Path) -> Counts {
    let mut c = Counts::default();
    for f in save_files(saves) {
        if ext_is(&f, &["mcd"]) {
            c.cards += 1;
            let t = fs::metadata(saves.join(&f)).and_then(|m| m.modified()).ok();
            c.cards_changed = c.cards_changed.max(t);
        } else if ext_is(&f, &["pst"]) {
            c.states += 1;
        }
    }
    let pictures = |d: &Path| entries(d, false).into_iter().filter(|f| ext_is(f, &["png", "jpg", "jpeg", "bmp"])).count();
    c.shots = pictures(shots) + entries(shots, true).iter().map(|d| pictures(&shots.join(d))).sum::<usize>();
    c.settings = entries(udir, false).into_iter().filter(|f| ext_is(f, &["ini", "toml", "cfg"])).collect();
    c
}

/// A dated copy of the saves.
#[derive(Clone, Debug, PartialEq)]
pub struct Copy {
    pub dir: PathBuf,
    /// "2026-12-02 20.15.30": its folder's name, when it was made.
    pub name: String,
    pub files: usize,
}

/// The copies in `backups`, newest first.
pub fn copies(backups: &Path) -> Vec<Copy> {
    let mut out: Vec<Copy> = entries(backups, true)
        .into_iter()
        .filter(|n| stamp_fields(n).is_some())
        .map(|name| {
            let dir = backups.join(&name);
            Copy { files: save_files(&dir).len(), dir, name }
        })
        .collect();
    out.reverse();
    out
}

/// "YYYY-MM-DD HH.MM.SS" (maybe " (2)" after it): year, month, day, hour, minute.
pub fn stamp_fields(name: &str) -> Option<[u32; 5]> {
    let b = name.as_bytes();
    if b.len() < 19 || !name.is_char_boundary(19) || (b.len() > 19 && b[19] != b' ') {
        return None;
    }
    let n = |r: std::ops::Range<usize>| name[r].parse::<u32>().ok();
    let seps = [(4, b'-'), (7, b'-'), (10, b' '), (13, b'.'), (16, b'.')];
    if seps.iter().any(|&(i, c)| b[i] != c) {
        return None;
    }
    let _seconds = n(17..19)?;
    Some([n(0..4)?, n(5..7)?, n(8..10)?, n(11..13)?, n(14..16)?])
}

fn now_stamp() -> String {
    // SAFETY: GetLocalTime only fills the struct it returns.
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{:04}-{:02}-{:02} {:02}.{:02}.{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

/// The local date of `t`: year, month, day.
pub fn local_day(t: SystemTime) -> Option<[u32; 3]> {
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    // FILETIME counts 100 ns from 1601
    let ticks = (t.duration_since(SystemTime::UNIX_EPOCH).ok()?.as_nanos() / 100) as u64 + 116_444_736_000_000_000;
    let ft = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    // SAFETY: both only fill the structs they are given.
    unsafe {
        FileTimeToSystemTime(&ft, &mut utc).ok()?;
        SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).ok()?;
    }
    Some([local.wYear.into(), local.wMonth.into(), local.wDay.into()])
}

#[derive(Clone, Debug, PartialEq)]
pub enum CopyError {
    /// No saves to copy.
    Nothing,
    /// This could not be written (a full disk, no permission).
    Write(PathBuf),
    /// Restoring stopped at this file; the saves from before are in `before`.
    Restore { file: PathBuf, before: Option<String> },
}

/// Copies the saves into `<backups>\<now>`, whole or not at all; the oldest
/// copies past KEEP go.
pub fn make_copy(saves: &Path, backups: &Path) -> Result<Copy, CopyError> {
    let c = make_copy_named(saves, backups, &now_stamp())?;
    prune(backups, None);
    Ok(c)
}

/// Removes the copies past the KEEP newest, never `spare` (the one just restored).
fn prune(backups: &Path, spare: Option<&Path>) {
    for c in copies(backups).into_iter().skip(KEEP) {
        if !spare.is_some_and(|s| same_dir(s, &c.dir)) {
            let _ = fs::remove_dir_all(&c.dir);
        }
    }
}

fn make_copy_named(saves: &Path, backups: &Path, stamp: &str) -> Result<Copy, CopyError> {
    let files = save_files(saves);
    if files.is_empty() {
        return Err(CopyError::Nothing);
    }
    let mut name = stamp.to_owned();
    let mut k = 2;
    while backups.join(&name).exists() {
        name = format!("{stamp} ({k})");
        k += 1;
    }
    let dir = backups.join(&name);
    let part = backups.join(format!("{name}.part"));
    let _ = fs::remove_dir_all(&part);
    for f in &files {
        let to = part.join(f);
        let ok = to.parent().is_some_and(|p| fs::create_dir_all(p).is_ok()) && fs::copy(saves.join(f), &to).is_ok();
        if !ok {
            let _ = fs::remove_dir_all(&part);
            return Err(CopyError::Write(to));
        }
    }
    fs::rename(&part, &dir).map_err(|_| {
        let _ = fs::remove_dir_all(&part);
        CopyError::Write(dir.clone())
    })?;
    Ok(Copy { dir, name, files: files.len() })
}

/// Puts the copy's saves in place of the ones in `saves`, after a copy of those
/// (returned: None when there were none).
pub fn restore(copy: &Copy, saves: &Path, backups: &Path) -> Result<Option<Copy>, CopyError> {
    let before = restore_with(copy, saves, backups, &now_stamp())?;
    prune(backups, Some(&copy.dir));
    Ok(before)
}

fn restore_with(copy: &Copy, saves: &Path, backups: &Path, stamp: &str) -> Result<Option<Copy>, CopyError> {
    let before = match make_copy_named(saves, backups, stamp) {
        Ok(c) => Some(c),
        Err(CopyError::Nothing) => None,
        Err(e) => return Err(e),
    };
    let fail = |file: PathBuf| CopyError::Restore { file, before: before.as_ref().map(|c| c.name.clone()) };
    for f in save_files(saves) {
        fs::remove_file(saves.join(&f)).map_err(|_| fail(saves.join(&f)))?;
    }
    for f in save_files(&copy.dir) {
        let to = saves.join(&f);
        let ok = to.parent().is_some_and(|p| fs::create_dir_all(p).is_ok()) && fs::copy(copy.dir.join(&f), &to).is_ok();
        if !ok {
            return Err(fail(to));
        }
    }
    Ok(before)
}

/// One folder to its new place (`home`: its place in the player's folder):
/// moved, then home gets a link to it, or loses the link when it comes back.
pub fn move_one(now: &Path, want: &Path, home: &Path) -> Result<(), String> {
    if same_dir(now, want) {
        return Ok(());
    }
    if same_dir(want, home) {
        platform::remove_junction(home); // coming back: the link goes first
    }
    userdata::move_dir(now, want)?;
    if !same_dir(want, home) {
        platform::remove_junction(home);
        if !home.exists() {
            platform::make_junction(home, want); // only a convenience: no error
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("psx-launcher-saves-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn stamps() {
        assert_eq!(stamp_fields("2026-12-02 20.15.30"), Some([2026, 12, 2, 20, 15]));
        assert_eq!(stamp_fields("2026-12-02 20.15.30 (2)"), Some([2026, 12, 2, 20, 15]));
        assert_eq!(stamp_fields("2026-12-02 20.15.30.part"), None);
        assert_eq!(stamp_fields("notes"), None);
        assert!(stamp_fields(&now_stamp()).is_some());
    }

    #[test]
    fn copy_and_restore() {
        let d = temp("copy");
        let (saves, backups) = (d.join("Saves"), d.join("Backups"));
        fs::create_dir_all(saves.join("SCPH1001")).unwrap();
        fs::create_dir_all(saves.join(STATES_BACKUP)).unwrap();
        fs::write(saves.join("card1.mcd"), b"one").unwrap();
        fs::write(saves.join("card1.options"), b"o").unwrap();
        fs::write(saves.join("discos.ini"), b"d").unwrap();
        fs::write(saves.join("SCPH1001").join("slot1.pst"), b"s1").unwrap();
        fs::write(saves.join(STATES_BACKUP).join("old.pst"), b"x").unwrap();
        fs::write(saves.join("notes.txt"), b"not a save").unwrap();
        assert_eq!(make_copy_named(&d.join("none"), &backups, "2026-01-01 00.00.00"), Err(CopyError::Nothing));
        let first = make_copy_named(&saves, &backups, "2026-01-01 10.00.00").unwrap();
        assert_eq!(first.files, 4);
        fs::write(d.join("config.ini"), b"").unwrap();
        let c = counts(&saves, &d.join("Screenshots"), &d);
        assert_eq!((c.cards, c.states, c.shots), (1, 1, 0));
        assert_eq!(c.settings, ["config.ini"]);
        // later: the card changed and a new state
        fs::write(saves.join("card1.mcd"), b"two").unwrap();
        fs::write(saves.join("slot2.pst"), b"s2").unwrap();
        let before = restore_with(&first, &saves, &backups, "2026-01-01 11.00.00").unwrap().unwrap();
        assert_eq!(fs::read(saves.join("card1.mcd")).unwrap(), b"one");
        assert!(!saves.join("slot2.pst").exists() && saves.join("SCPH1001").join("slot1.pst").exists());
        // what was there before is a copy of its own, and the rest stays
        assert_eq!(fs::read(before.dir.join("card1.mcd")).unwrap(), b"two");
        assert!(before.dir.join("slot2.pst").exists());
        assert!(saves.join("notes.txt").exists() && saves.join(STATES_BACKUP).join("old.pst").exists());
        let list = copies(&backups);
        assert_eq!(list.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["2026-01-01 11.00.00", "2026-01-01 10.00.00"]);
        // the same second twice
        let again = make_copy_named(&saves, &backups, "2026-01-01 10.00.00").unwrap();
        assert_eq!(again.name, "2026-01-01 10.00.00 (2)");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn only_the_newest_copies_stay() {
        let d = temp("keep");
        let (saves, backups) = (d.join("Saves"), d.join("Backups"));
        fs::create_dir_all(&saves).unwrap();
        fs::write(saves.join("card1.mcd"), b"one").unwrap();
        for h in 0..KEEP + 2 {
            make_copy_named(&saves, &backups, &format!("2026-01-01 {h:02}.00.00")).unwrap();
        }
        let oldest = copies(&backups).pop().unwrap();
        prune(&backups, Some(&oldest.dir));
        let names: Vec<_> = copies(&backups).into_iter().map(|c| c.name).collect();
        assert_eq!(names.len(), KEEP + 1);
        assert_eq!(names[KEEP - 1], format!("2026-01-01 {:02}.00.00", 2));
        assert_eq!(names[KEEP], oldest.name); // the one just restored stays
        prune(&backups, None);
        assert_eq!(copies(&backups).len(), KEEP);
        assert!(!oldest.dir.exists());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn move_to_a_cloud_and_back() {
        let d = temp("move");
        let (home, cloud) = (d.join("Saves"), d.join("OneDrive").join("Game").join("Saves"));
        fs::create_dir_all(&home).unwrap();
        fs::write(home.join("card1.mcd"), b"one").unwrap();
        move_one(&home, &cloud, &home).unwrap();
        assert!(platform::is_junction(&home) && cloud.join("card1.mcd").exists());
        // again through the link (a retry after a stop half way): nothing renamed
        move_one(&home, &cloud, &home).unwrap();
        assert_eq!(entries(&cloud, false), ["card1.mcd"]);
        move_one(&cloud, &home, &home).unwrap();
        assert!(!platform::is_junction(&home));
        assert_eq!(fs::read(home.join("card1.mcd")).unwrap(), b"one");
        let _ = fs::remove_dir_all(&d);
    }
}
