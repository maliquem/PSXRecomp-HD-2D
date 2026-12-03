//! A disc the game takes in two releases ([[disc]] patch in launcher.toml):
//! the one it is made from, as it is, or the other one with a patch the
//! player has. The launcher makes the game's image from the second into
//! <game>\disc; the player's disc is only read.

use crate::game::DiscPatch;
use crate::hacks::Progress;
use crate::vcdiff;
use md5::{Digest, Md5};
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

/// Where the image is made.
pub fn image_dir(game_dir: &Path) -> PathBuf {
    game_dir.join("disc")
}

pub fn image_cue(game_dir: &Path, p: &DiscPatch) -> PathBuf {
    image_dir(game_dir).join(format!("{}.cue", p.image))
}

/// The one .bin the .cue's tracks are in; None for a disc in several files.
fn track_file(cue: &Path) -> Option<PathBuf> {
    let tracks = crate::disc::parse_cue(cue).ok()?;
    let first = tracks[0].file.clone();
    tracks.iter().all(|t| t.file == first).then_some(first)
}

/// Size, time and path: the .bin read and found right before.
fn stamp(bin: &Path) -> String {
    let m = std::fs::metadata(bin).ok();
    let mtime = m.as_ref().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
    format!("{} {mtime} {}", m.map_or(0, |m| m.len()), bin.display())
}

/// MD5 of a file as 32 hex digits; with `prog`, permille moves and cancel stops it (None).
fn md5_file(path: &Path, prog: Option<&Progress>) -> Option<String> {
    let mut f = File::open(path).ok()?;
    let size = f.metadata().ok()?.len().max(1);
    let mut m = Md5::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut done = 0u64;
    loop {
        let n = f.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        m.update(&buf[..n]);
        done += n as u64;
        if let Some(p) = prog {
            p.permille.store((done * 1000 / size) as i32, Ordering::Relaxed);
            if p.cancel.load(Ordering::Relaxed) {
                return None;
            }
        }
    }
    Some(m.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

#[derive(Debug, PartialEq)]
pub enum Release {
    /// The game's own; its stamp, to skip reading it again.
    Image(String),
    /// Of the image's size but not read (asked not to read it).
    Unread,
    /// The one the patch applies to (by size: its MD5 is read when the patch is).
    Source,
    Other,
}

/// Which release this disc of the right serial is; `known` is the stamp of the
/// image found right before. Without `read`, an image not known is Unread.
pub fn release(cue: &Path, p: &DiscPatch, known: &str, read: bool) -> Release {
    let Some(bin) = track_file(cue) else { return Release::Other };
    let size = std::fs::metadata(&bin).map_or(0, |m| m.len());
    if size == p.source_size {
        return Release::Source;
    }
    if size != p.image_size {
        return Release::Other;
    }
    let st = stamp(&bin);
    if st == known {
        Release::Image(st)
    } else if !read {
        Release::Unread
    } else if md5_file(&bin, None).as_deref() == Some(p.image_md5.as_str()) {
        Release::Image(st)
    } else {
        Release::Other
    }
}

/// The patch file is the one the game asks for.
pub fn patch_ok(path: &Path, p: &DiscPatch) -> bool {
    md5_file(path, None).as_deref() == Some(p.md5.as_str())
}

#[derive(Debug, PartialEq)]
pub enum MountError {
    /// The disc is not the release the patch is for.
    NotSource,
    /// The patch does not apply (damaged, or for another disc).
    BadPatch,
    /// What came out is not the game's image.
    BadImage,
    Read,
    /// The image could not be written in this folder (full disk, no rights).
    Write(PathBuf),
    Cancelled,
}

/// Makes the image from `source_cue` and `patch` in image_dir: 0 reads the
/// disc, 1 applies the patch, 2 reads what came out. Returns the image's .cue
/// and its stamp. Blocks: call it off the window's thread.
pub fn mount(source_cue: &Path, patch: &Path, game_dir: &Path, p: &DiscPatch, prog: &Progress) -> Result<(PathBuf, String), MountError> {
    let src = track_file(source_cue).ok_or(MountError::NotSource)?;
    let phase = |n| {
        prog.phase.store(n, Ordering::Relaxed);
        prog.permille.store(0, Ordering::Relaxed);
    };
    let stopped = || prog.cancel.load(Ordering::Relaxed);
    phase(0);
    match md5_file(&src, Some(prog)) {
        None if stopped() => return Err(MountError::Cancelled),
        None => return Err(MountError::Read),
        Some(h) if h != p.source_md5 => return Err(MountError::NotSource),
        Some(_) => {}
    }
    let dir = image_dir(game_dir);
    let write_err = || MountError::Write(dir.clone());
    std::fs::create_dir_all(&dir).map_err(|_| write_err())?;
    let (bin, part) = (dir.join(format!("{}.bin", p.image)), dir.join(format!("{}.bin.part", p.image)));
    let made = (|| {
        phase(1);
        let mut patch_in = BufReader::new(File::open(patch).map_err(|_| MountError::Read)?);
        let mut source = File::open(&src).map_err(|_| MountError::Read)?;
        let mut out = File::options().read(true).write(true).create(true).truncate(true).open(&part).map_err(|_| write_err())?;
        let size = p.image_size.max(1);
        let mut tick = |done: u64| {
            prog.permille.store((done.min(size) * 1000 / size) as i32, Ordering::Relaxed);
            !stopped()
        };
        match vcdiff::apply(&mut patch_in, &mut source, &mut out, &mut tick) {
            Ok(_) => {}
            Err(vcdiff::Error::Cancelled) => return Err(MountError::Cancelled),
            Err(vcdiff::Error::Write) => return Err(write_err()),
            Err(vcdiff::Error::Io) => return Err(MountError::Read),
            Err(_) => return Err(MountError::BadPatch),
        }
        out.sync_all().map_err(|_| write_err())?;
        drop(out);
        phase(2);
        match md5_file(&part, Some(prog)) {
            None if stopped() => Err(MountError::Cancelled),
            None => Err(MountError::Read),
            Some(h) if h != p.image_md5 => Err(MountError::BadImage),
            Some(_) => Ok(()),
        }
    })();
    if let Err(e) = made {
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }
    // replaces the old image only once the new one is whole
    std::fs::rename(&part, &bin).map_err(|_| write_err())?;
    // the disc's own .cue, naming the new .bin
    let cue_text = std::fs::read_to_string(source_cue).map_err(|_| MountError::Read)?;
    let lines: Vec<String> = cue_text
        .lines()
        .map(|l| if l.trim_start().to_ascii_uppercase().starts_with("FILE ") { format!("FILE \"{}.bin\" BINARY", p.image) } else { l.to_owned() })
        .collect();
    let cue = image_cue(game_dir, p);
    crate::files::write_file(&cue, (lines.join("\r\n") + "\r\n").as_bytes()).map_err(|_| write_err())?;
    prog.permille.store(1000, Ordering::Relaxed);
    Ok((cue, stamp(&bin)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn md5_hex(b: &[u8]) -> String {
        Md5::digest(b).iter().map(|b| format!("{b:02x}")).collect()
    }

    /// A made-up two-sector "disc" and a patch that turns it into a three-sector
    /// one: the step tells them apart, refuses the wrong patch, and makes the image.
    #[test]
    fn makes_the_image_from_the_other_release() {
        let dir = std::env::temp_dir().join(format!("psx-launcher-discpatch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let source: Vec<u8> = (0..2 * 2352).map(|i| (i % 251) as u8).collect();
        let image: Vec<u8> = [&source[..], &[7u8; 2352][..]].concat();
        std::fs::write(dir.join("jp.bin"), &source).unwrap();
        let src_cue = dir.join("jp.cue");
        std::fs::write(&src_cue, "FILE \"jp.bin\" BINARY\r\n  TRACK 01 MODE2/2352\r\n    INDEX 01 00:00:00\r\n").unwrap();
        // VCDIFF: COPY the whole source, then RUN 2352 sevens
        let mut patch = vec![0xd6, 0xc3, 0xc4, 0, 0];
        let int = crate::vcdiff::tests::int;
        let (inst, addr) = ([&[19u8][..], &int(4704), &[0], &int(2352)].concat(), [0u8]);
        let mut body = int(image.len() as u64);
        body.push(0);
        body.extend([int(1), int(inst.len() as u64), int(1)].concat());
        body.extend([&[7u8][..], &inst, &addr].concat());
        patch.push(1);
        patch.extend([int(4704), int(0), int(body.len() as u64)].concat());
        patch.extend(body);
        std::fs::write(dir.join("p.xdelta"), &patch).unwrap();
        let p = DiscPatch {
            label: crate::game::Localized { en: String::new(), pt: String::new() },
            source_size: 4704,
            source_md5: md5_hex(&source),
            file: "p.xdelta".into(),
            md5: md5_hex(&patch),
            image: "Game (patched)".into(),
            image_size: 7056,
            image_md5: md5_hex(&image),
        };
        assert_eq!(release(&src_cue, &p, "", true), Release::Source);
        assert!(patch_ok(&dir.join("p.xdelta"), &p) && !patch_ok(&src_cue, &p));
        let game = dir.join("game");
        let (cue, st) = mount(&src_cue, &dir.join("p.xdelta"), &game, &p, &Progress::default()).unwrap();
        assert_eq!(cue, image_cue(&game, &p));
        assert_eq!(std::fs::read(image_dir(&game).join("Game (patched).bin")).unwrap(), image);
        assert!(std::fs::read_to_string(&cue).unwrap().starts_with("FILE \"Game (patched).bin\" BINARY\r\n  TRACK 01 MODE2/2352"));
        assert_eq!(release(&cue, &p, "", false), Release::Unread);
        assert_eq!(release(&cue, &p, "", true), Release::Image(st.clone()));
        assert_eq!(release(&cue, &p, &st, false), Release::Image(st));
        // another disc of the source's size is refused while reading it, and leaves nothing
        let mut q = p.clone();
        q.source_md5 = md5_hex(b"other");
        assert_eq!(mount(&src_cue, &dir.join("p.xdelta"), &dir.join("g2"), &q, &Progress::default()), Err(MountError::NotSource));
        // an image of the right size with other data is another release
        std::fs::write(image_dir(&game).join("Game (patched).bin"), vec![0u8; 7056]).unwrap();
        assert_eq!(release(&cue, &p, "", true), Release::Other);
        let stop = Progress::default();
        stop.cancel.store(true, Ordering::Relaxed);
        assert_eq!(mount(&src_cue, &dir.join("p.xdelta"), &game, &p, &stop), Err(MountError::Cancelled));
        assert!(!image_dir(&game).join("Game (patched).bin.part").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
