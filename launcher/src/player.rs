//! What the launcher knows about this player's game: the folders, the
//! launcher's ini, the discs, the game's program and a pending rebuild.
//! Read once at start and again when the game closes right away.

use crate::disc::{self, DiscCheck, Status};
use crate::discpatch::{self, Release};
use crate::files::{self, ini::Ini};
use crate::game::GameConfig;
use crate::kit::{self, Rebuild};
use crate::userdata;
use std::path::{Path, PathBuf};

pub struct Disc {
    pub cue: PathBuf,
    pub check: DiscCheck,
}

pub struct Player {
    pub game_dir: PathBuf,
    /// The player's folder (userdir.cfg); the game folder when there is none.
    pub udir: PathBuf,
    /// A release install (package_files.txt): the player's folder, Windows' entry.
    pub package: bool,
    pub dry_run: bool,
    pub ini: Ini,
    /// One per [[disc]], in order.
    pub discs: Vec<Disc>,
    pub rebuild: Option<Rebuild>,
    pub game_exe: Option<PathBuf>,
}

/// `[disc] cue`, `cue2`, ...
fn cue_key(slot: usize) -> String {
    if slot == 0 { "cue".into() } else { format!("cue{}", slot + 1) }
}

impl Player {
    pub fn open(game: &GameConfig, game_dir: &Path, dry_run: bool) -> Player {
        let package = game_dir.join("package_files.txt").is_file();
        let mut udir = userdata::read_cfg(game_dir);
        if udir.is_none() && package && !dry_run {
            // the first run of an installed game: Documents\My Games\<name>, with
            // what was next to the exe copied there
            if let Some(d) = userdata::default_dir(game).filter(|d| userdata::write_cfg(game_dir, Some(d))) {
                userdata::migrate(game, game_dir, &d);
                if files::memcard_dir_load(&d).is_none() {
                    let _ = files::memcard_dir_save(&d, &d.join("Saves"));
                }
                udir = Some(d);
            }
        }
        let udir = udir.unwrap_or_else(|| game_dir.to_path_buf());
        if !dry_run {
            let _ = std::fs::create_dir_all(&udir);
            // an image left half made when the launcher was closed while making it
            for p in game.disc.iter().filter_map(|d| d.patch.as_ref()) {
                let _ = std::fs::remove_file(discpatch::image_dir(game_dir).join(format!("{}.bin.part", p.image)));
            }
        }
        let mut p = Player {
            game_dir: game_dir.to_path_buf(),
            udir,
            package,
            dry_run,
            ini: Ini::parse(""),
            discs: Vec::new(),
            rebuild: None,
            game_exe: None,
        };
        p.load(game);
        p
    }

    /// The ini, the discs, the game's program and a pending rebuild, read again.
    pub fn load(&mut self, game: &GameConfig) {
        self.rebuild = kit::pending_rebuild(&self.game_dir);
        self.ini = files::launcher_ini_load(&self.udir, game).unwrap_or_else(|_| Ini::parse(""));
        self.discs.clear();
        let mut read_now = false;
        for slot in 0..game.disc.len() {
            let mut cue = PathBuf::from(self.ini.get("disc", &cue_key(slot)).unwrap_or(""));
            if slot == 0 && cue.as_os_str().is_empty() {
                // never the Mods copy the game was last given: that is no stock disc
                cue = files::disc_path_load(&self.udir).filter(|c| !crate::hacks::is_copy(c)).unwrap_or_default();
            }
            let known = self.known(slot);
            // an image not known yet is read after the window opens (startup)
            let (check, stamp) = check_slot(game, &cue, slot, &known, false);
            if !stamp.is_empty() && stamp != known {
                self.ini.set("disc", &known_key(slot), &stamp);
                read_now = true;
            }
            self.discs.push(Disc { check, cue });
        }
        // the image is read once, not at every start
        if read_now {
            self.save(game);
        }
        self.find_game_exe(game);
    }

    /// `[launcher] game_exe` when that file is there, else the game's exe.
    pub fn find_game_exe(&mut self, game: &GameConfig) {
        let named = self.ini.get("launcher", "game_exe").filter(|n| !n.is_empty()).map(|n| self.game_dir.join(n));
        self.game_exe = named.filter(|p| p.is_file()).or_else(|| Some(self.game_dir.join(&game.game.exe)).filter(|p| p.is_file()));
    }

    pub fn setup_done(&self) -> bool {
        self.ini.get_int("launcher", "setup_done", 0) != 0
    }

    pub fn disc_ok(&self) -> bool {
        self.discs.first().is_some_and(|d| d.check.status == Status::Ok)
    }

    pub fn needs_install(&self, game: &GameConfig) -> bool {
        (self.game_exe.is_none() || self.rebuild.is_some()) && kit::kit_dir(game, &self.game_dir).is_some_and(|k| k.is_dir())
    }

    /// The player's own folder, apart from the game's.
    pub fn files_own_dir(&self) -> bool {
        self.udir != self.game_dir
    }

    /// Where the game keeps the memory cards and the save states.
    pub fn saves_dir(&self) -> PathBuf {
        let default = || if self.files_own_dir() { self.udir.join("Saves") } else { self.game_dir.clone() };
        files::memcard_dir_load(&self.udir).unwrap_or_else(default)
    }

    /// Where the game writes the screenshots.
    pub fn shots_dir(&self) -> PathBuf {
        match self.ini.get("paths", "screenshots") {
            Some(s) if !s.is_empty() => PathBuf::from(s),
            _ if self.files_own_dir() => self.udir.join("Screenshots"),
            _ => self.game_dir.join("screenshot"),
        }
    }

    /// The stamp of the image last found right in this slot (check_slot).
    pub fn known(&self, slot: usize) -> String {
        self.ini.get("disc", &known_key(slot)).unwrap_or("").to_owned()
    }

    /// Checks `cue` for this slot and keeps it (set_checked).
    pub fn set_disc(&mut self, game: &GameConfig, slot: usize, cue: &Path) {
        let (check, stamp) = check_slot(game, cue, slot, &self.known(slot), true);
        self.set_checked(game, slot, cue, check, &stamp);
    }

    /// A disc check_slot checked; kept (and disc 1 handed to the game) only
    /// when it is the right disc.
    pub fn set_checked(&mut self, game: &GameConfig, slot: usize, cue: &Path, check: DiscCheck, stamp: &str) {
        let ok = check.status == Status::Ok;
        self.discs[slot] = Disc { cue: cue.to_path_buf(), check };
        if !ok || self.dry_run {
            return;
        }
        self.ini.set("disc", &cue_key(slot), &cue.to_string_lossy());
        if !stamp.is_empty() {
            self.ini.set("disc", &known_key(slot), stamp);
        }
        if slot == 0 {
            let _ = files::disc_path_save(&self.udir, cue);
        }
        self.save(game);
    }

    /// The game language the player picked, else the one that matches the
    /// launcher's (the first one when none does).
    pub fn game_language(&self, game: &GameConfig, launcher_pt: bool) -> usize {
        let Some(langs) = &game.game_language else { return 0 };
        let picked = self.ini.get("game", "language").and_then(|id| langs.values.iter().position(|v| v.id == id));
        picked.or_else(|| langs.values.iter().position(|v| v.id.starts_with(if launcher_pt { "pt" } else { "en" }))).unwrap_or(0)
    }

    pub fn save(&mut self, game: &GameConfig) {
        if !self.dry_run {
            let _ = files::launcher_ini_save(&self.udir, game, &mut self.ini);
        }
    }
}

/// `[disc] cue_ok`, `cue2_ok`, ...: the image found right in that slot before.
fn known_key(slot: usize) -> String {
    format!("{}_ok", cue_key(slot))
}

/// The disc in a slot: one of the game's discs with another number is the
/// wrong one here; with a [[disc]] patch, only the game's release is right
/// (`known`: the stamp of the image found right before, not read again;
/// without `read`, another image of its size is left Unread).
/// Returns the check and, for that image, its stamp.
pub fn check_slot(game: &GameConfig, cue: &Path, slot: usize, known: &str, read: bool) -> (DiscCheck, String) {
    let serials: Vec<String> = game.disc.iter().map(|d| d.serial.clone()).collect();
    let mut d = disc::check_disc(cue, &serials);
    if d.status == Status::Ok && d.disc != slot + 1 {
        d.status = Status::WrongGame;
    }
    let mut stamp = String::new();
    if let (Status::Ok, Some(p)) = (d.status, &game.disc[slot].patch) {
        match discpatch::release(cue, p, known, read) {
            Release::Image(s) => stamp = s,
            Release::Unread => d.status = Status::Unread,
            Release::Source => d.status = Status::NeedsPatch,
            Release::Other => d.status = Status::OtherRelease,
        }
    }
    (d, stamp)
}
