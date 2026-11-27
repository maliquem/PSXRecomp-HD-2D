//! The install: the game is built on the player's PC from their own disc by
//! the kit ([install] in launcher.toml). The kit leaves two files in build\:
//! progress.txt ("percent<TAB>what is happening", "!<TAB>message" on a
//! failure) and log.txt. After an update, update\rebuild.txt asks for the
//! build again: "link" (same code generator: link only) or anything else (all).

use crate::game::GameConfig;
use crate::platform::HiddenProcess;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Rebuild {
    Link,
    Build,
}

/// Written by the update: build again at the next start.
pub fn rebuild_file(game_dir: &Path) -> PathBuf {
    game_dir.join("update").join("rebuild.txt")
}

pub fn pending_rebuild(game_dir: &Path) -> Option<Rebuild> {
    let text = fs::read(rebuild_file(game_dir)).ok()?;
    Some(if text.starts_with(b"link") { Rebuild::Link } else { Rebuild::Build })
}

pub fn clear_rebuild(game_dir: &Path) {
    let _ = fs::remove_file(rebuild_file(game_dir));
}

/// The kit's folder in the game folder, when the game has an install.
pub fn kit_dir(game: &GameConfig, game_dir: &Path) -> Option<PathBuf> {
    let kit = &game.install.as_ref()?.kit;
    Some(game_dir.join(Path::new(kit).parent()?))
}

/// Starts the kit for this disc. The error is what the player reads.
pub fn start(game: &GameConfig, game_dir: &Path, cue: &Path, rebuild: Option<Rebuild>) -> Result<HiddenProcess, ()> {
    let install = game.install.as_ref().ok_or(())?;
    let build = game_dir.join("build");
    let _ = fs::create_dir_all(&build);
    let _ = fs::remove_file(build.join("progress.txt"));
    let mut args = format!(
        "\"{}\" --cue \"{}\" --game-dir \"{}\"",
        game_dir.join(&install.kit).display(),
        cue.display(),
        game_dir.display()
    );
    match rebuild {
        Some(Rebuild::Link) => args.push_str(" --keep-objects --no-areas"),
        // the old areas would be kept otherwise
        Some(Rebuild::Build) => crate::userdata::remove_folder(&game_dir.join("cache")),
        None => {}
    }
    let python = game_dir.join(&install.python);
    if !python.is_file() {
        return Err(());
    }
    HiddenProcess::start(&python, &args, game_dir).map_err(|_| ())
}

#[derive(Clone, Debug, PartialEq)]
pub enum Progress {
    Percent(f32, String),
    Error(String),
}

/// progress.txt's text; None while it has no tab yet.
pub fn read_progress(text: &str) -> Option<Progress> {
    let (head, what) = text.split_once('\t')?;
    let what = what.trim_end_matches(['\r', '\n']).to_owned();
    Some(if text.starts_with('!') {
        Progress::Error(what)
    } else {
        // atof: the number at the start, 0 when there is none
        let num: String = head.trim_start().chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
        Progress::Percent(num.parse().unwrap_or(0.0), what)
    })
}

/// The last ~4000 bytes of log.txt, from a line start, as lines.
pub fn log_tail(text: &[u8]) -> Vec<String> {
    let start = if text.len() > 4000 {
        let from = text.len() - 4000;
        text[from..].iter().position(|&b| b == b'\n').map_or(text.len(), |i| from + i + 1)
    } else {
        0
    };
    let tail = String::from_utf8_lossy(&text[start..]);
    let tail = tail.strip_suffix('\n').unwrap_or(&tail);
    if tail.is_empty() { Vec::new() } else { tail.split('\n').map(|l| l.trim_end_matches('\r').to_owned()).collect() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_lines() {
        assert_eq!(read_progress("42.5\tBuilding areas\r\n"), Some(Progress::Percent(42.5, "Building areas".into())));
        assert_eq!(read_progress("!\tThe disc could not be read\n"), Some(Progress::Error("The disc could not be read".into())));
        assert_eq!(read_progress("x\tStarting"), Some(Progress::Percent(0.0, "Starting".into())));
        assert_eq!(read_progress("12"), None);
    }

    #[test]
    fn log_tail_starts_at_a_line() {
        assert_eq!(log_tail(b"a\r\nb\n"), ["a", "b"]);
        assert!(log_tail(b"").is_empty());
        let mut big = vec![b'x'; 5000];
        big.extend(b"\nlast\n");
        assert_eq!(log_tail(&big), ["last"]);
    }

    #[test]
    fn rebuild_file() {
        let dir = std::env::temp_dir().join(format!("psx-launcher-kit-{}", std::process::id()));
        fs::create_dir_all(dir.join("update")).unwrap();
        assert_eq!(pending_rebuild(&dir), None);
        fs::write(dir.join("update").join("rebuild.txt"), "link\n").unwrap();
        assert_eq!(pending_rebuild(&dir), Some(Rebuild::Link));
        fs::write(dir.join("update").join("rebuild.txt"), "build\n").unwrap();
        assert_eq!(pending_rebuild(&dir), Some(Rebuild::Build));
        clear_rebuild(&dir);
        assert_eq!(pending_rebuild(&dir), None);
        let _ = fs::remove_dir_all(&dir);
    }
}
