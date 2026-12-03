//! Is this .cue one of the game's discs, and which? Reads the cue sheet, the
//! ISO 9660 file system of track 1 and SYSTEM.CNF; also makes the disc hash
//! RetroAchievements uses for PlayStation (MD5 of the boot file's name and data).
//! The serials come from launcher.toml's [[disc]] list, in disc order.

use md5::{Digest, Md5};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    None = 0,
    Missing = 1,
    BadImage = 2,
    WrongGame = 3,
    Ok = 4,
    /// Its serial, in the release its [[disc]] patch turns into the game's.
    NeedsPatch = 5,
    /// Its serial, in a release the game does not take.
    OtherRelease = 6,
    /// Its serial, of the size of the game's release, not read yet (read off the window's thread).
    Unread = 7,
}

#[derive(Clone, Debug)]
pub struct DiscCheck {
    pub status: Status,
    /// e.g. SLUS-01324
    pub serial: String,
    /// e.g. SLUS_013.24, or EXE\SCPS_100.89
    pub boot: String,
    /// What went wrong, in plain words.
    pub detail: String,
    /// 32 hex digits; empty if not made.
    pub ra_hash: String,
    pub tracks: usize,
    /// 1-based place of the serial in the [[disc]] list when Ok.
    pub disc: usize,
}

impl DiscCheck {
    fn new(status: Status, detail: &str) -> DiscCheck {
        DiscCheck { status, serial: String::new(), boot: String::new(), detail: detail.into(), ra_hash: String::new(), tracks: 0, disc: 0 }
    }

    /// The `--selftest disc` line.
    pub fn line(&self) -> String {
        format!("status={} serial={} boot={} tracks={} hash={} detail={}", self.status as i32, self.serial, self.boot, self.tracks, self.ra_hash, self.detail)
    }
}

pub struct CueTrack {
    /// Full path.
    pub file: PathBuf,
    /// MODE2/2352, MODE1/2352, AUDIO...
    pub mode: String,
}

fn is_absolute(name: &str) -> bool {
    let b = name.as_bytes();
    b.len() > 1 && (b[1] == b':' || b[0] == b'\\' || b[0] == b'/')
}

pub fn parse_cue(cue: &Path) -> Result<Vec<CueTrack>, &'static str> {
    // a .bin dropped on the disc field is not read whole to say so
    if std::fs::metadata(cue).is_ok_and(|m| m.len() > 64 * 1024) {
        return Err("This is not a .cue file.");
    }
    let bytes = std::fs::read(cue).map_err(|_| "The .cue file could not be opened.")?;
    let text = String::from_utf8_lossy(&bytes);
    let base = cue.parent().unwrap_or(Path::new(""));
    let mut tracks = Vec::new();
    let mut cur = PathBuf::new();
    for line in text.split('\n').map(str::trim) {
        let up = line.to_ascii_uppercase();
        if up.starts_with("FILE ") {
            let name = match line.split('"').nth(1).filter(|_| line.matches('"').count() >= 2) {
                Some(quoted) => quoted.to_owned(),
                None => line[5..].split(' ').next().unwrap_or("").trim().to_owned(),
            };
            // a name can be a full path (the hacked disc's .cue names the stock tracks so)
            cur = if is_absolute(&name) { PathBuf::from(name) } else { base.join(name) };
        } else if up.starts_with("TRACK ") {
            let rest = &line[6..];
            let mode = rest.split_once(' ').map(|(_, m)| m.trim().to_ascii_uppercase()).unwrap_or_default();
            tracks.push(CueTrack { file: cur.clone(), mode });
        }
    }
    if tracks.is_empty() {
        return Err("The .cue file lists no tracks.");
    }
    Ok(tracks)
}

/// The 2048-byte user data of track 1's sectors.
struct Track1 {
    file: File,
    offset: u64,
}

impl Track1 {
    fn read(&mut self, lba: u32) -> Option<[u8; 2048]> {
        let mut sec = [0u8; 2048];
        self.file.seek(SeekFrom::Start(lba as u64 * 2352 + self.offset)).ok()?;
        self.file.read_exact(&mut sec).ok()?;
        Some(sec)
    }

    /// A file in one directory: its first sector and size.
    fn find_in_dir(&mut self, dir_lba: u32, dir_size: u32, want: &str) -> Option<(u32, u32)> {
        for s in 0..dir_size.div_ceil(2048).min(64) {
            let sec = self.read(dir_lba + s)?;
            let mut off = 0;
            while off < 2048 {
                let len = sec[off] as usize;
                if len == 0 || off + len > 2048 || len < 33 {
                    break;
                }
                let nl = (sec[off + 32] as usize).min(len - 33);
                let raw = &sec[off + 33..off + 33 + nl];
                let name = raw.split(|&c| c == b';').next().unwrap_or(raw);
                if name.eq_ignore_ascii_case(want.as_bytes()) {
                    return Some((le32(&sec[off + 2..]), le32(&sec[off + 10..])));
                }
                off += len;
            }
        }
        None
    }

    /// A path from the root, folders split by '\' (WA2 boots from EXE\SCPS_100.89).
    fn find(&mut self, pvd: &[u8; 2048], path: &str) -> Option<(u32, u32)> {
        let mut at = (le32(&pvd[158..]), le32(&pvd[166..]));
        for part in path.split('\\') {
            at = self.find_in_dir(at.0, at.1, part)?;
        }
        Some(at)
    }
}

fn le32(p: &[u8]) -> u32 {
    u32::from_le_bytes([p[0], p[1], p[2], p[3]])
}

/// SYSTEM.CNF's BOOT file: after "cdrom:" and any '\', up to a space or ';'.
fn boot_of(cnf: &[u8]) -> String {
    let cnf = String::from_utf8_lossy(cnf);
    let Some(b) = cnf.to_ascii_uppercase().find("BOOT") else { return String::new() };
    let Some(eq) = cnf[b..].find('=') else { return String::new() };
    let mut rest = cnf[b + eq + 1..].trim_start();
    if rest.get(..6).is_some_and(|p| p.eq_ignore_ascii_case("cdrom:")) {
        rest = &rest[6..];
    }
    let rest = rest.trim_start_matches('\\');
    let end = rest.find(|c: char| c.is_ascii_whitespace() || c == ';').unwrap_or(rest.len());
    rest[..end].to_owned()
}

pub fn check_disc(cue: &Path, serials: &[String]) -> DiscCheck {
    if cue.as_os_str().is_empty() {
        return DiscCheck::new(Status::None, "No disc selected.");
    }
    if !cue.is_file() {
        return DiscCheck::new(Status::Missing, "The .cue file is not there any more.");
    }
    let tracks = match parse_cue(cue) {
        Ok(t) => t,
        Err(e) => return DiscCheck::new(Status::BadImage, e),
    };
    let mut r = DiscCheck::new(Status::BadImage, "");
    r.tracks = tracks.len();
    for t in &tracks {
        let name = t.file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        match std::fs::metadata(&t.file) {
            Ok(m) if m.is_file() && m.len() % 2352 == 0 => {}
            Ok(m) if m.is_file() => return DiscCheck { detail: format!("A track file is damaged: {name}"), ..r },
            _ => return DiscCheck { detail: format!("A track file is missing: {name}"), ..r },
        }
    }
    let offset = if tracks[0].mode.starts_with("MODE1") { 16 } else { 24 };
    let mut t = match File::open(&tracks[0].file) {
        Ok(file) => Track1 { file, offset },
        Err(_) => return DiscCheck { detail: "This is not a PlayStation disc image.".into(), ..r },
    };
    let Some(pvd) = t.read(16).filter(|p| p[0] == 1 && &p[1..6] == b"CD001") else {
        return DiscCheck { detail: "This is not a PlayStation disc image.".into(), ..r };
    };
    let cnf = t.find(&pvd, "SYSTEM.CNF").and_then(|(lba, size)| Some((t.read(lba)?, size)));
    let Some((cnf, cnf_size)) = cnf else {
        return DiscCheck { status: Status::WrongGame, detail: "This is not a PlayStation game disc.".into(), ..r };
    };
    r.boot = boot_of(&cnf[..(cnf_size as usize).min(2048)]);
    let file = r.boot.rsplit('\\').next().unwrap_or("");
    r.serial = file.chars().filter(|&c| c != '.').map(|c| if c == '_' { '-' } else { c.to_ascii_uppercase() }).collect();
    r.ra_hash = ra_hash(&mut t, &pvd, &r.boot).unwrap_or_default();
    match serials.iter().position(|s| !s.is_empty() && *s == r.serial) {
        Some(i) => DiscCheck { status: Status::Ok, disc: i + 1, ..r },
        None => {
            let detail = if r.serial.is_empty() { "This disc has no game serial.".into() } else { format!("This is another game ({}).", r.serial) };
            DiscCheck { status: Status::WrongGame, detail, ..r }
        }
    }
}

/// As rcheevos makes it: the boot file's name, then its data (size from the
/// PS-X EXE header plus the 2048-byte header itself).
fn ra_hash(t: &mut Track1, pvd: &[u8; 2048], boot: &str) -> Option<String> {
    if boot.is_empty() {
        return None;
    }
    let (lba, mut size) = t.find(pvd, boot)?;
    let first = t.read(lba)?;
    if &first[..7] == b"PS-X EX" {
        size = le32(&first[28..]).wrapping_add(2048);
    }
    if size > 16 * 1024 * 1024 {
        return None;
    }
    let mut m = Md5::new();
    m.update(boot.as_bytes());
    let mut done = 0u32;
    let mut s = 0;
    while done < size {
        let sec = t.read(lba + s)?;
        let n = (size - done).min(2048);
        m.update(&sec[..n as usize]);
        done += n;
        s += 1;
    }
    Some(m.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A one-track MODE2 image with SYSTEM.CNF and the boot exe in EXE\.
    fn image(dir: &Path, cnf: &str) -> PathBuf {
        let mut sectors = vec![[0u8; 2048]; 24];
        let mut rec = |sector: usize, off: usize, name: &[u8], lba: u32, size: u32| {
            let s = &mut sectors[sector];
            let len = 33 + name.len() + (name.len() + 1) % 2;
            s[off] = len as u8;
            s[off + 2..off + 6].copy_from_slice(&lba.to_le_bytes());
            s[off + 10..off + 14].copy_from_slice(&size.to_le_bytes());
            s[off + 32] = name.len() as u8;
            s[off + 33..off + 33 + name.len()].copy_from_slice(name);
            off + len
        };
        let o = rec(18, 0, b"SYSTEM.CNF;1", 19, cnf.len() as u32);
        rec(18, o, b"EXE", 20, 2048);
        rec(20, 0, b"SCPS_100.89;1", 21, 99);
        sectors[16][0] = 1;
        sectors[16][1..6].copy_from_slice(b"CD001");
        sectors[16][158..162].copy_from_slice(&18u32.to_le_bytes());
        sectors[16][166..170].copy_from_slice(&2048u32.to_le_bytes());
        sectors[19][..cnf.len()].copy_from_slice(cnf.as_bytes());
        sectors[21][..8].copy_from_slice(b"PS-X EXE");
        sectors[21][28..32].copy_from_slice(&100u32.to_le_bytes()); // 2148 bytes: two sectors
        sectors[22][..4].copy_from_slice(b"data");
        let mut bin = Vec::new();
        for s in &sectors {
            bin.extend_from_slice(&[0u8; 24]);
            bin.extend_from_slice(s);
            bin.extend_from_slice(&[0u8; 280]);
        }
        std::fs::write(dir.join("t.bin"), bin).unwrap();
        let cue = dir.join("t.cue");
        std::fs::write(&cue, "FILE \"t.bin\" BINARY\r\n  TRACK 01 MODE2/2352\r\n    INDEX 01 00:00:00\r\n").unwrap();
        cue
    }

    #[test]
    fn finds_the_serial_the_disc_number_and_the_hash() {
        let dir = std::env::temp_dir().join(format!("psx-launcher-disc-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let cue = image(&dir, "BOOT = cdrom:\\EXE\\SCPS_100.89;1\r\nTCB = 4\r\n");
        let serials = ["SCPS-10089".to_owned(), "SCPS-10090".to_owned()];
        let d = check_disc(&cue, &serials);
        assert_eq!((d.status, d.disc, d.serial.as_str(), d.boot.as_str(), d.tracks), (Status::Ok, 1, "SCPS-10089", "EXE\\SCPS_100.89", 1));
        let mut m = Md5::new();
        m.update(b"EXE\\SCPS_100.89");
        let mut data = vec![0u8; 2148];
        data[..8].copy_from_slice(b"PS-X EXE");
        data[28..32].copy_from_slice(&100u32.to_le_bytes());
        data[2048..2052].copy_from_slice(b"data");
        m.update(&data);
        assert_eq!(d.ra_hash, m.finalize().iter().map(|b| format!("{b:02x}")).collect::<String>());
        let other = check_disc(&cue, &["SLUS-01324".to_owned()]);
        assert_eq!((other.status, other.detail.as_str()), (Status::WrongGame, "This is another game (SCPS-10089)."));
        assert_eq!(check_disc(Path::new(""), &serials).line(), "status=0 serial= boot= tracks=0 hash= detail=No disc selected.");
        std::fs::write(dir.join("t.bin"), [0u8; 100]).unwrap();
        assert_eq!(check_disc(&cue, &serials).detail, "A track file is damaged: t.bin");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
