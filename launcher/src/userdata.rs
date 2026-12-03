//! The player's folder (Documents\My Games\<user_dir>): where userdir.cfg
//! points the game, the first copy from next to the exe, moving it into a
//! cloud folder with a junction left behind, Windows' Installed apps entry and
//! the uninstall. Same behaviour as the old launchers' userdata.cpp.

use crate::game::GameConfig;
use crate::platform;
use std::fs;
use std::os::windows::fs::FileTypeExt as _;
use std::path::{Path, PathBuf};

pub const CFG: &str = "userdir.cfg";

fn lower(p: &Path) -> String {
    p.to_string_lossy().to_lowercase()
}

fn list(dir: &Path, dirs: bool) -> Vec<String> {
    let Ok(rd) = fs::read_dir(dir) else { return Vec::new() };
    rd.flatten()
        .filter(|e| e.file_type().is_ok_and(|t| if dirs { t.is_dir() || t.is_symlink_dir() } else { t.is_file() }))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect()
}

/// `<exe stem>_Launcher.exe`, the name every package gives the launcher.
pub fn launcher_name(game: &GameConfig) -> String {
    let exe = &game.game.exe;
    format!("{}_Launcher.exe", exe.strip_suffix(".exe").unwrap_or(exe))
}

pub fn default_dir(game: &GameConfig) -> Option<PathBuf> {
    use windows::Win32::UI::Shell::FOLDERID_Documents;
    Some(platform::known_folder(&FOLDERID_Documents)?.join("My Games").join(&game.game.user_dir))
}

/// The folder userdir.cfg names (relative: inside the game folder); None without one.
pub fn read_cfg(game_dir: &Path) -> Option<PathBuf> {
    let bytes = fs::read(game_dir.join(CFG)).ok()?;
    let first = bytes.split(|&b| b == b'\r' || b == b'\n').next().unwrap_or(&[]);
    let text = platform::acp_to_string(first);
    let line = text.trim_start_matches([' ', '\t']).trim_end_matches(['\r', '\n', ' ', '\t', '\\', '/']);
    if line.is_empty() {
        return None;
    }
    let b = line.as_bytes();
    let absolute = b[0] == b'\\' || b[0] == b'/' || b.get(1) == Some(&b':');
    Some(if absolute { PathBuf::from(line) } else { game_dir.join(line) })
}

/// None removes userdir.cfg (the game then keeps its files next to the exe).
/// The game opens the path in the system code page (see platform::c_path).
pub fn write_cfg(game_dir: &Path, user_dir: Option<&Path>) -> bool {
    let cfg = game_dir.join(CFG);
    let Some(user_dir) = user_dir else { return fs::remove_file(&cfg).is_ok() || !cfg.exists() };
    if fs::create_dir_all(user_dir).is_err() {
        return false;
    }
    let mut line = platform::c_path(user_dir);
    line.push(b'\n');
    crate::files::write_file(&cfg, &line).is_ok()
}

fn copy_new(from: &Path, to: &Path) -> bool {
    from.is_file() && !to.exists() && fs::copy(from, to).is_ok()
}

/// Copies the player's files from next to the exe into `user_dir`, never over
/// one already there. Returns how many were copied.
pub fn migrate(game: &GameConfig, game_dir: &Path, user_dir: &Path) -> usize {
    const COMMON: [&str; 10] = [
        "ra_local_progress.txt", "ra_hardcore_local.txt", "ra_hardcore_saves.txt", "ra_hardcore_extra.txt",
        "settings.toml", "config.ini", "input.ini", "keybinds.ini", "launcher-window.ini", "disc.cfg",
    ];
    const FOLDERS: [(&str, &str); 5] = [
        ("ra_cache", "ra_cache"),
        ("launcher_cache", "launcher_cache"),
        ("launcher_custom", "launcher_custom"),
        ("screenshot", "Screenshots"),
        ("achievements_screenshot", "Screenshots\\Achievements"),
    ];
    let mut n = 0;
    let _ = fs::create_dir_all(user_dir);
    let files = [game.game.launcher_ini.as_str(), crate::files::RA_INI]
        .into_iter()
        .chain(game.game.player_files.iter().map(String::as_str))
        .chain(COMMON);
    for f in files {
        n += copy_new(&game_dir.join(f), &user_dir.join(f)) as usize;
    }
    for (from, to) in FOLDERS {
        // copied, not moved: the folder next to the exe stays as it was
        let mut stack = vec![(game_dir.join(from), user_dir.join(to))];
        while let Some((src, dst)) = stack.pop() {
            if !src.is_dir() {
                continue;
            }
            let _ = fs::create_dir_all(&dst);
            stack.extend(list(&src, true).into_iter().map(|d| (src.join(&d), dst.join(&d))));
            for f in list(&src, false) {
                n += copy_new(&src.join(&f), &dst.join(&f)) as usize;
            }
        }
    }
    // the memory cards, when settings.toml names no folder for them
    for f in list(game_dir, false) {
        let low = f.to_lowercase();
        if low.ends_with(".mcd") || low.ends_with(".options") {
            let saves = user_dir.join("Saves");
            let _ = fs::create_dir_all(&saves);
            n += copy_new(&game_dir.join(&f), &saves.join(&f)) as usize;
        }
    }
    n
}

pub struct Cloud {
    pub name: &'static str,
    pub root: PathBuf,
}

fn add_cloud(out: &mut Vec<Cloud>, name: &'static str, root: Option<PathBuf>) {
    let Some(root) = root.filter(|r| !r.as_os_str().is_empty() && r.is_dir()) else { return };
    if out.iter().all(|c| lower(&c.root) != lower(&root)) {
        out.push(Cloud { name, root });
    }
}

fn dropbox(out: &mut Vec<Cloud>, info_json: &Path) {
    let Some(j) = fs::read(info_json).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()) else {
        return;
    };
    let path = |kind: &str| j[kind]["path"].as_str().map(PathBuf::from);
    add_cloud(out, "Dropbox", path("personal"));
    add_cloud(out, "Dropbox (work)", path("business"));
}

fn reg_string(key: &str, value: &str) -> Option<String> {
    windows_registry::CURRENT_USER.open(key).ok()?.get_string(value).ok()
}

/// Google Drive for desktop: a drive of its own ("Google Drive", G: unless the
/// player moved it) with My Drive (Meu Drive, ...) at its top.
fn google_drive_folder() -> Option<PathBuf> {
    let pref = reg_string("Software\\Google\\DriveFS", "PerAccountPreferences").unwrap_or_default();
    let mounts: Vec<char> = pref
        .match_indices("mount_point_path")
        .filter_map(|(at, _)| {
            let rest = &pref[at..];
            let rest = &rest[rest.find(':')? + 1..];
            let rest = &rest[rest.find('"')? + 1..];
            rest[..rest.find('"')?].chars().next()
        })
        .collect();
    let drives = platform::logical_drives();
    for d in 3..26u8 {
        if drives & (1 << d) == 0 {
            continue;
        }
        let letter = (b'A' + d) as char;
        let root = format!("{letter}:\\");
        let ours = platform::volume_label(&root).to_lowercase().contains("google drive")
            || mounts.iter().any(|m| m.to_ascii_uppercase() == letter);
        if !ours {
            continue;
        }
        let root = PathBuf::from(root);
        for top in ["My Drive", "Meu Drive", "Mi unidad", "Mon Drive", "Mein Ablagebereich", "Il mio Drive"] {
            if root.join(top).is_dir() {
                return Some(root.join(top));
            }
        }
        if let Some(sub) = list(&root, true).into_iter().find(|s| !s.starts_with(['.', '$'])) {
            return Some(root.join(sub));
        }
    }
    None
}

/// The cloud folders on this PC; `fake_home` (tests) looks for the same ones under it.
pub fn find_clouds(fake_home: Option<&Path>) -> Vec<Cloud> {
    let mut out = Vec::new();
    if let Some(home) = fake_home {
        add_cloud(&mut out, "OneDrive", Some(home.join("OneDrive")));
        dropbox(&mut out, &home.join("AppData\\Local\\Dropbox\\info.json"));
        add_cloud(&mut out, "Google Drive", Some(home.join("GoogleDrive\\My Drive")));
        add_cloud(&mut out, "iCloud Drive", Some(home.join("iCloudDrive")));
        add_cloud(&mut out, "Box", Some(home.join("Box")));
        return out;
    }
    let env = |name: &str| std::env::var_os(name).map(PathBuf::from);
    let onedrive = |account: &str| reg_string(&format!("Software\\Microsoft\\OneDrive\\Accounts\\{account}"), "UserFolder").map(PathBuf::from);
    // OneDrive: its own variables, then the accounts it lists
    add_cloud(&mut out, "OneDrive", env("OneDriveConsumer"));
    add_cloud(&mut out, "OneDrive", onedrive("Personal"));
    add_cloud(&mut out, "OneDrive (work)", env("OneDriveCommercial"));
    add_cloud(&mut out, "OneDrive (work)", onedrive("Business1"));
    add_cloud(&mut out, "OneDrive", env("OneDrive"));
    // Dropbox documents info.json (help.dropbox.com, "locate the Dropbox folder")
    for base in ["LOCALAPPDATA", "APPDATA"].into_iter().filter_map(env) {
        dropbox(&mut out, &base.join("Dropbox\\info.json"));
    }
    add_cloud(&mut out, "Google Drive", google_drive_folder());
    if let Some(home) = env("USERPROFILE") {
        add_cloud(&mut out, "iCloud Drive", Some(home.join("iCloudDrive")));
        add_cloud(&mut out, "Box", Some(home.join("Box")));
    }
    out
}

pub fn cloud_holding<'a>(list: &'a [Cloud], path: &Path) -> Option<&'a Cloud> {
    let p = lower(path) + "\\";
    list.iter().find(|c| p.starts_with(&(lower(&c.root) + "\\")))
}

/// Moves every file from `from` into `to` (a name already there keeps both:
/// "x (moved).ext"), copying and checking the size before the original goes.
/// A link (junction, directory symlink) inside is only removed. On failure `Err` says what and where
/// the files still are.
pub fn move_dir(from: &Path, to: &Path) -> Result<(), String> {
    if !from.is_dir() {
        return fs::create_dir_all(to).map_err(|_| format!("Could not make the folder {}.", to.display()));
    }
    // the same folder by another way (a junction to it): moving would rename every file
    if lower(from) == lower(to) || fs::canonicalize(to).is_ok_and(|t| fs::canonicalize(from).is_ok_and(|f| f == t)) {
        return Ok(());
    }
    fs::create_dir_all(to).map_err(|_| format!("Could not make the folder {}.", to.display()))?;
    for d in list(from, true) {
        // a link to a cloud folder is only removed: its files stay where they are
        if is_link(&from.join(&d)) {
            let _ = fs::remove_dir(from.join(&d));
            continue;
        }
        move_dir(&from.join(&d), &to.join(&d))?;
    }
    for f in list(from, false) {
        let src = from.join(&f);
        let mut dst = to.join(&f);
        if dst.exists() {
            let (base, ext) = match f.rfind('.') {
                Some(dot) => f.split_at(dot),
                None => (f.as_str(), ""),
            };
            let mut i = 1;
            while dst.exists() {
                let tag = if i == 1 { " (moved)".to_owned() } else { format!(" (moved {i})") };
                dst = to.join(format!("{base}{tag}{ext}"));
                i += 1;
            }
        }
        let size = fs::metadata(&src).map(|m| m.len()).ok();
        let copied = fs::copy(&src, &dst).is_ok() && fs::metadata(&dst).map(|m| m.len()).ok() == size;
        if !copied {
            let _ = fs::remove_file(&dst);
            return Err(format!("Could not copy {f}. Nothing was lost: it is still in {}.", from.display()));
        }
        let _ = fs::remove_file(&src);
    }
    let _ = fs::remove_dir(from); // only when left empty
    Ok(())
}

/// A junction or a directory symlink: removing it never touches what it points at.
fn is_link(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink_dir())
}

/// Removes a folder and what is in it, never following a link.
pub fn remove_folder(dir: &Path) {
    if is_link(dir) {
        let _ = fs::remove_dir(dir);
        return;
    }
    for d in list(dir, true) {
        remove_folder(&dir.join(d));
    }
    for f in list(dir, false) {
        let _ = fs::remove_file(dir.join(f));
    }
    let _ = fs::remove_dir(dir);
}

// ---- Windows: Installed apps and the Start menu ----------------------------------

/// Where the entry lives: HKCU\<key>. `key` None: the real Uninstall key.
fn uninstall_key(game: &GameConfig, key: Option<&str>) -> String {
    key.map_or_else(
        || format!("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\{}", game.game.registry_key),
        str::to_owned,
    )
}

fn shortcut(game: &GameConfig, start_menu: Option<&Path>) -> Option<PathBuf> {
    use windows::Win32::UI::Shell::FOLDERID_Programs;
    let dir = start_menu.map(Path::to_path_buf).or_else(|| platform::known_folder(&FOLDERID_Programs))?;
    Some(dir.join(format!("{}.lnk", game.game.name)))
}

/// What the files under `dir` take, links not followed.
pub fn folder_bytes(dir: &Path) -> u64 {
    let files: u64 = list(dir, false).iter().filter_map(|f| fs::metadata(dir.join(f)).ok()).map(|m| m.len()).sum();
    files + list(dir, true).iter().map(|d| dir.join(d)).filter(|d| !is_link(d)).map(|d| folder_bytes(&d)).sum::<u64>()
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RegisterError {
    Shortcut,
    Entry,
}

/// The entry in Windows' Installed apps and the Start menu shortcut. `key`
/// and `start_menu` stand in for the real ones in tests.
pub fn register_app(
    game: &GameConfig,
    game_dir: &Path,
    version: &str,
    key: Option<&str>,
    start_menu: Option<&Path>,
) -> Result<(), RegisterError> {
    let launcher = game_dir.join(launcher_name(game));
    let entry = (|| -> windows::core::Result<()> {
        let k = windows_registry::CURRENT_USER.create(uninstall_key(game, key))?;
        k.set_string("DisplayName", &game.game.name)?;
        k.set_string("DisplayVersion", version)?;
        k.set_string("Publisher", "Maliquem")?;
        k.set_string("DisplayIcon", &format!("\"{}\",0", launcher.display()))?;
        k.set_string("InstallLocation", &game_dir.display().to_string())?;
        k.set_string("UninstallString", &format!("\"{}\" --uninstall", launcher.display()))?;
        if !game.game.repo.is_empty() {
            k.set_string("URLInfoAbout", &format!("https://github.com/{}", game.game.repo))?;
        }
        k.set_u32("NoModify", 1)?;
        k.set_u32("NoRepair", 1)?;
        k.set_u32("EstimatedSize", (folder_bytes(game_dir) / 1024).min(u32::MAX as u64) as u32)
    })();
    // The Start menu shortcut: what Windows search finds.
    if let Some(lnk) = shortcut(game, start_menu) {
        if let Some(dir) = lnk.parent() {
            let _ = fs::create_dir_all(dir);
        }
        if platform::make_shortcut(&lnk, &launcher, game_dir, &game.game.description).is_err() {
            return Err(RegisterError::Shortcut);
        }
    }
    entry.map_err(|_| RegisterError::Entry)
}

pub fn unregister_app(game: &GameConfig, key: Option<&str>, start_menu: Option<&Path>) -> bool {
    let removed = match windows_registry::CURRENT_USER.remove_tree(uninstall_key(game, key)) {
        Ok(()) => true,
        Err(e) => e.code() == windows::core::HRESULT::from_win32(2), // ERROR_FILE_NOT_FOUND
    };
    if let Some(lnk) = shortcut(game, start_menu) {
        let _ = fs::remove_file(lnk);
    }
    removed
}

/// Removes `file` (the running launcher) and then the folders in
/// `empty_dirs` that are left empty, two seconds after this process ends.
pub fn remove_after_exit(file: &Path, empty_dirs: &[PathBuf]) -> bool {
    use std::os::windows::process::CommandExt as _;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
    let sys = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from).join("System32");
    // cmd waits (ping), then deletes; rmdir without /s never removes a folder with files in it
    let mut line = format!("/d /c ping -n 3 127.0.0.1 >nul & del /f /q \"{}\"", file.display());
    for d in empty_dirs {
        line.push_str(&format!(" & rmdir \"{}\"", d.display()));
    }
    let run = |flags: u32| {
        std::process::Command::new(sys.join("cmd.exe"))
            .raw_arg(&line)
            .current_dir(&sys)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .creation_flags(flags)
            .spawn()
            .is_ok()
    };
    // out of the launcher's job when it is in one, so it outlives it
    run(CREATE_NO_WINDOW | CREATE_BREAKAWAY_FROM_JOB) || run(CREATE_NO_WINDOW)
}

pub fn is_registered(game: &GameConfig, key: Option<&str>) -> bool {
    windows_registry::CURRENT_USER.open(uninstall_key(game, key)).is_ok()
}

/// A package's file list (package_files.txt): its lines, never one that leaves
/// the folder. A missing file is an empty list.
pub fn package_list(file: &Path) -> Vec<String> {
    let text = fs::read(file).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    text.split('\n')
        .map(|l| l.trim().replace('/', "\\"))
        .filter(|l| !l.is_empty() && !l.contains("..") && !l.starts_with('\\') && !l.contains(':'))
        .collect()
}

/// What the package and the install put in the game folder: package_files.txt's
/// lines and the files made there.
pub fn installed_files(game: &GameConfig, game_dir: &Path) -> Vec<String> {
    let mut out = package_list(&game_dir.join("package_files.txt"));
    let launcher = launcher_name(game);
    let old = format!("{}.old", launcher.strip_suffix(".exe").unwrap_or(&launcher));
    out.extend([game.game.exe.clone(), CFG.into(), "package_files.txt".into(), old]);
    out
}

/// Removes the installed files except `keep` (the running launcher) and the
/// install's folders; the player's files stay. Returns how many entries are left
/// in the game folder, not counting `keep`.
pub fn remove_installed(game: &GameConfig, game_dir: &Path, keep: &Path) -> usize {
    let me = lower(keep);
    let top = lower(game_dir).len();
    for rel in installed_files(game, game_dir) {
        let path = game_dir.join(&rel);
        if lower(&path) == me {
            continue;
        }
        let _ = fs::remove_file(&path);
        // the folders the file was in, while they are empty
        let mut d = path.parent();
        while let Some(dir) = d.filter(|d| lower(d).len() > top) {
            if fs::remove_dir(dir).is_err() {
                break;
            }
            d = dir.parent();
        }
    }
    for made in ["build", "cache", "update"] {
        remove_folder(&game_dir.join(made));
    }
    // the images made from a [[disc]] patch; the folder only when nothing else is in it
    let images = crate::discpatch::image_dir(game_dir);
    for p in game.disc.iter().filter_map(|d| d.patch.as_ref()) {
        for ext in ["bin", "cue", "bin.part"] {
            let _ = fs::remove_file(images.join(format!("{}.{ext}", p.image)));
        }
    }
    let _ = fs::remove_dir(&images);
    let files = list(game_dir, false).into_iter().filter(|f| lower(&game_dir.join(f)) != me).count();
    files + list(game_dir, true).len()
}
