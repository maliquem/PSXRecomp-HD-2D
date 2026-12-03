//! `--selftest NAME [ARG] [--game-dir DIR]`: the old launchers' self tests,
//! same names, output lines and exit codes, so one script checks both.
//!
//!   disc CUE          the disc check; 0 only for a good disc
//!   files [CUE]       DIR: a copy of a game folder; load+save of the player's files
//!                     (and, with a Visual row, the look: Original and back)
//!   userdata          DIR: an empty test folder (stand-in home, game folder, Windows entry)
//!   controls [DIR]    keybinds.ini / config.ini through the framework C (DIR or --game-dir)
//!   restamp DIR       DIR: an empty test folder (save states made up there)
//!   restamp-dir SAVES a copy of a Saves folder; --game-dir holds update_manifest.txt
//!   update ZIP        a release zip with its .sig beside it; --game-dir: its VERSION
//!   login USER        signs in with PSX_LAUNCHER_TEST_PASS (BOF4_TEST_PASS); the token is never printed
//!   ra                DIR: a player folder signed in already; the list and the unlocks
//!   steam [ROOT]      Steam's account and the shortcut; art counts with PSX_LAUNCHER_TEST_SGDB_KEY
//!   texpack FOLDER    the Mods window's texture pack check (texture_pack_install.cpp)
//!   hacks [build]     DIR: a copy of a game folder; the disc patches found, and with
//!                     `build` the patched disc made by its bof4_hackdisc.exe and checked
//!   mount CUE PATCH   DIR: a test game folder; the [[disc]] patch applied to CUE into DIR\disc
//!                     and the image checked as the Disc step does

use crate::game::GameConfig;
use crate::options::{self, Loaded, Options};
use crate::{disc, files, states, update, userdata};
use std::fs;
use std::path::{Path, PathBuf};

fn show(p: Option<PathBuf>) -> String {
    p.map(|p| p.display().to_string()).unwrap_or_default()
}

fn size(p: &Path) -> i64 {
    fs::metadata(p).map_or(-1, |m| m.len() as i64)
}

fn write(p: &Path, bytes: impl AsRef<[u8]>) {
    if let Some(d) = p.parent() {
        let _ = fs::create_dir_all(d);
    }
    let _ = fs::write(p, bytes);
}

pub fn run(game: &GameConfig, what: &str, arg: Option<&str>, arg2: Option<&str>, dir: &Path) -> i32 {
    match what {
        "disc" => {
            let cue = Path::new(arg.unwrap_or(""));
            let serials: Vec<String> = game.disc.iter().map(|d| d.serial.clone()).collect();
            let mut d = disc::check_disc(cue, &serials);
            if d.status == disc::Status::Ok {
                // the release, for a disc with a [[disc]] patch
                d = crate::player::check_slot(game, cue, d.disc - 1, "", true).0;
            }
            println!("{}", d.line());
            (d.status != disc::Status::Ok) as i32
        }
        "files" => selftest_files(game, arg, dir),
        "userdata" => selftest_userdata(game, dir),
        // the old form `controls write --game-dir DIR` too: an ARG that is no folder is not the folder
        "controls" => match crate::ffi::selftest_controls(arg.map(Path::new).filter(|p| p.is_dir()).unwrap_or(dir)) {
            Ok(()) => 0,
            Err(e) => {
                println!("{e:#}");
                1
            }
        },
        "controls-ui" => selftest_controls_ui(arg.map(Path::new).unwrap_or(dir)),
        // never the current folder by default: it may be a game folder with the player's Saves
        "restamp" | "restamp-dir" if arg.is_none() => {
            println!("usage: --selftest {what} FOLDER (a test folder, or a copy of Saves)");
            2
        }
        "restamp" => selftest_restamp(Path::new(arg.unwrap_or_default())),
        "restamp-dir" => selftest_restamp_dir(Path::new(arg.unwrap_or_default()), dir),
        "update" => selftest_update(game, arg.unwrap_or_default(), &dir.to_string_lossy()),
        "login" => selftest_login(game, arg.unwrap_or_default()),
        "ra" => selftest_ra(game, dir),
        "steam" => selftest_steam(game, arg),
        "texpack" => selftest_texpack(game, arg),
        "hacks" => selftest_hacks(game, arg == Some("build"), dir),
        "mount" => selftest_mount(game, arg, arg2, dir),
        _ => {
            println!("unknown selftest {what}");
            2
        }
    }
}

fn selftest_texpack(game: &GameConfig, arg: Option<&str>) -> i32 {
    use crate::mods::Check;
    let Some(dir) = arg else {
        println!("usage: --selftest texpack FOLDER");
        return 2;
    };
    match crate::mods::check_pack(Path::new(dir), &game.game.id) {
        Check::Ok { root, images } => println!("status=ok images={images} root={}", root.display()),
        Check::Empty { root } => println!("status=empty root={}", root.display()),
        Check::Bad(why) => {
            println!("status=bad why={why}");
            return 1;
        }
    }
    0
}

/// `mount CUE PATCH`: what the Disc step does with the other release and its patch.
fn selftest_mount(game: &GameConfig, cue: Option<&str>, patch: Option<&str>, dir: &Path) -> i32 {
    let (Some(cue), Some(patch)) = (cue.map(Path::new), patch.map(Path::new)) else {
        println!("usage: --selftest mount CUE PATCH --game-dir TEST_FOLDER");
        return 2;
    };
    let Some(p) = game.disc.first().and_then(|d| d.patch.as_ref()) else {
        println!("this game has no [[disc]] patch");
        return 2;
    };
    let (check, _) = crate::player::check_slot(game, cue, 0, "", true);
    println!("source {}", check.line());
    if check.status != disc::Status::NeedsPatch {
        return 1;
    }
    println!("patch ok={}", crate::discpatch::patch_ok(patch, p) as i32);
    let started = std::time::Instant::now();
    match crate::discpatch::mount(cue, patch, dir, p, &crate::hacks::Progress::default()) {
        Ok((image, _)) => {
            let (d, stamp) = crate::player::check_slot(game, &image, 0, "", true);
            println!("image={} seconds={} {} read={}", image.display(), started.elapsed().as_secs(), d.line(), !stamp.is_empty() as i32);
            (d.status != disc::Status::Ok) as i32
        }
        Err(e) => {
            println!("mount failed: {e:?}");
            1
        }
    }
}

fn selftest_hacks(game: &GameConfig, build: bool, dir: &Path) -> i32 {
    use crate::hacks;
    let p = crate::player::Player::open(game, dir, true);
    let files = hacks::find(&p.ini, dir);
    for h in hacks::ALL {
        println!("{} found={} on={}", h.key(), files.found(h) as i32, hacks::is_on(&p.ini, h) as i32);
    }
    println!("jp={}", show(files.jp_cue.clone()));
    if !build {
        return 0;
    }
    let c = hacks::Choice::of(&p.ini, &files);
    match hacks::build(dir, &p.discs[0].cue, &files, &c, &hacks::Progress::default()) {
        Ok(cue) => {
            let serials: Vec<String> = game.disc.iter().map(|d| d.serial.clone()).collect();
            let d = disc::check_disc(&cue, &serials);
            println!("built={} {}", cue.display(), d.line());
            (d.status != disc::Status::Ok) as i32
        }
        Err(e) => {
            println!("build failed: {e:?}");
            1
        }
    }
}

/// A test variable by its neutral name, or the old launchers' BOF4_TEST_ one.
pub fn test_env(name: &str) -> Option<String> {
    std::env::var(format!("PSX_LAUNCHER_TEST_{name}")).or_else(|_| std::env::var(format!("BOF4_TEST_{name}"))).ok()
}

fn ra_error(e: &crate::ra::Error) -> String {
    crate::ui::text::ra_error_text(e, crate::ui::text::Lang::En.text())
}

/// Signs in as USER with PSX_LAUNCHER_TEST_PASS; the token it gets is never printed.
fn selftest_login(game: &GameConfig, user: &str) -> i32 {
    let pass = test_env("PASS").unwrap_or_default();
    match crate::ra::login(&update::agent_name(game, crate::ui::flow::version()), user, &pass) {
        Ok(r) => {
            println!("ok=1 user={} score={} softcore={} error=", r.user, r.score, r.softcore_score);
            0
        }
        Err(e) => {
            println!("ok=0 user= score=0 softcore=0 error={}", ra_error(&e));
            1
        }
    }
}

/// DIR: a player folder signed in already; reads the list and the unlocks only.
fn selftest_ra(game: &GameConfig, dir: &Path) -> i32 {
    let ini = files::ra_load(dir, game).unwrap_or_else(|_| files::ini::Ini::parse(""));
    let (user, token) = (files::ra_get(&ini, "user"), files::ra_get(&ini, "token"));
    let game_id = game.achievements.as_ref().map_or(0, |a| a.ra_game_id);
    if token.is_empty() || game_id == 0 {
        println!("not signed in");
        return 1;
    }
    match crate::ra::fetch(&update::agent_name(game, crate::ui::flow::version()), game_id, user, token, &dir.join("launcher_cache")) {
        Ok(set) => {
            let missable = set.list.iter().filter(|a| a.kind == crate::ra::Kind::Missable).count();
            let why = set.offline.as_ref().map(ra_error).unwrap_or_default();
            println!(
                "ok=1 cache={} error={why} game={game_id} title={} achievements={} points={} unlocked={} missable={missable}",
                set.offline.is_some() as i32,
                set.title,
                set.list.len(),
                set.points().1,
                set.unlocked()
            );
            0
        }
        Err(e) => {
            println!("ok=0 cache=0 error={} game={game_id} title= achievements=0 points=0 unlocked=0 missable=0", ra_error(&e));
            1
        }
    }
}

/// ROOT: a Steam folder (default: this PC's). Its account and whether the game
/// is in its list; with PSX_LAUNCHER_TEST_SGDB_KEY, how much art SteamGridDB has.
fn selftest_steam(game: &GameConfig, root: Option<&str>) -> i32 {
    let t = crate::ui::text::Lang::En.text();
    let s = match crate::steam::find(root.map(Path::new)) {
        Ok(s) => s,
        Err(e) => {
            println!("found=0 error={}", crate::ui::text::steam_error_text(&e, t));
            return 1;
        }
    };
    let exe = std::env::current_exe().unwrap_or_default();
    let added = crate::steam::has_shortcut(&s, &game.game.name, &exe);
    println!("found=1 account={} config={} added={}", s.account, s.config.display(), added as i32);
    let Some(key) = test_env("SGDB_KEY") else { return 0 };
    let search = game.steam.as_ref().map_or(game.game.name.as_str(), |s| s.sgdb_search.as_str());
    match crate::steam::sgdb_fetch(&update::agent_name(game, crate::ui::flow::version()), &key, search) {
        Ok(a) => {
            let n = |k: usize| a.lists[k].len();
            println!("art=1 game={} cover={} wide={} hero={} logo={} icon={} error=", a.game, n(0), n(1), n(2), n(3), n(4));
            0
        }
        Err(e) => {
            println!("art=0 game= cover=0 wide=0 hero=0 logo=0 icon=0 error={}", crate::ui::text::steam_error_text(&e, t));
            1
        }
    }
}

/// The release signature against the key built in, and the version order.
fn selftest_update(game: &GameConfig, zip: &str, version: &str) -> i32 {
    let hex = update::sha256_file(Path::new(zip)).unwrap_or_default();
    let sig = fs::read(format!("{zip}.sig")).unwrap_or_default();
    println!(
        "sha256={hex} signed={} newer(1.1.0>1.0.0)={} newer(v1.0.0>1.0.0)={}",
        update::signed(crate::game::UPDATE_KEY, &game.game.name, version, &hex, &sig) as i32,
        update::newer("1.1.0", "1.0.0") as i32,
        update::newer("v1.0.0", "1.0.0") as i32,
    );
    0
}

/// The Controls window as the launcher shows it, in both languages, then any
/// text the Portuguese table lacks (exit 1 when there is one).
fn selftest_controls_ui(dir: &Path) -> i32 {
    let mut c = crate::controls::Controls::new();
    c.load(dir);
    for pt in [false, true] {
        for t in 0..c.tabs() {
            println!("[{}] {}", c.tab_key(t), c.tab_name(t, pt));
            for r in 0..c.rows(t) {
                let value = match c.kind(t, r) {
                    crate::controls::Kind::Head => String::new(),
                    crate::controls::Kind::Key => {
                        let (sc, mods) = c.key(t, r);
                        crate::controls::key_name(sc, mods)
                    }
                    _ => c.value(t, r, c.get(t, r), pt),
                };
                let off = c.off(t, r, pt).map(|o| format!(" (off: {o})")).unwrap_or_default();
                println!("  {:?} {} = {value}{off} | {}", c.kind(t, r), c.label(t, r, pt), c.help(t, r, pt));
            }
        }
    }
    let missing = c.pt_problems();
    for m in &missing {
        println!("no pt: {m}");
    }
    (!missing.is_empty()) as i32
}

/// The game's look, Original then back to Enhanced, as the C++ printed it.
fn look_lines(dir: &Path) -> Option<String> {
    let mut opts = Options::new();
    if !(0..opts.tabs()).any(|t| opts.tab_rows(t).contains(&options::Row::Look)) {
        return None;
    }
    let look = |o: &Options| format!("look={} values={}", if o.look_enhanced() { "enhanced" } else { "original" }, o.look_values());
    if opts.load(dir) == Loaded::Newer {
        println!("graphics: newer layout, left alone");
    }
    println!("{}", look(&opts));
    let enhanced = opts.look_values();
    opts.look_set(false, "");
    opts.save(dir);
    opts.load(dir);
    println!("after original: {}", look(&opts));
    opts.look_set(true, &enhanced);
    opts.save(dir);
    opts.load(dir);
    println!("after enhanced: {}", look(&opts));
    Some(enhanced)
}

fn selftest_files(game: &GameConfig, arg: Option<&str>, dir: &Path) -> i32 {
    let look = look_lines(dir);
    let saved = (|| -> std::io::Result<()> {
        let mut ra = files::ra_load(dir, game)?;
        files::ra_set_enabled(&mut ra, true);
        let mut ini = files::launcher_ini_load(dir, game)?;
        if let Some(values) = &look {
            ini.set("visual", "enhanced_look", values);
        }
        files::launcher_ini_save(dir, game, &mut ini)?;
        files::ra_save(dir, &ra)
    })();
    if let Err(e) = saved {
        println!("save failed: {e}");
        return 1;
    }
    println!("disc before={}", show(files::disc_path_load(dir)));
    if let Some(cue) = arg {
        if let Err(e) = files::disc_path_save(dir, Path::new(cue)) {
            println!("disc save failed: {e}");
        }
    }
    println!("disc after={}", show(files::disc_path_load(dir)));
    println!("framework launcher off={}", files::framework_launcher_off(dir).is_ok() as i32);
    0
}

fn selftest_userdata(game: &GameConfig, dir: &Path) -> i32 {
    let g = &game.game;
    let (home, gdir) = (dir.join("home"), dir.join("game"));
    let _ = fs::create_dir_all(home.join("OneDrive"));
    let _ = fs::create_dir_all(home.join("Dropbox here"));
    let dropbox = home.join("Dropbox here").display().to_string().replace('\\', "\\\\");
    write(&home.join("AppData\\Local\\Dropbox\\info.json"), format!("{{\"personal\": {{\"path\": \"{dropbox}\"}}}}"));
    for c in userdata::find_clouds(Some(&home)) {
        println!("cloud {} = {}", c.name, c.root.display());
    }
    // the player's folder, filled from next to the exe
    write(&gdir.join(&g.launcher_ini), "[ra]\n");
    write(&gdir.join("card1.mcd"), vec![b'x'; 131072]);
    write(&gdir.join("screenshot\\a.png"), "png");
    let user = dir.join("Documents\\My Games").join(&g.user_dir);
    let cfg = userdata::write_cfg(&gdir, Some(&user));
    println!("write_cfg={} read_cfg={}", cfg as i32, show(userdata::read_cfg(&gdir)));
    println!("migrated {} files", userdata::migrate(game, &gdir, &user));
    // a folder into a cloud and a link back where it was
    let saves = user.join("Saves");
    let cloud = home.join("OneDrive").join(&g.user_dir).join("Saves");
    let moved = userdata::move_dir(&saves, &cloud);
    let linked = crate::platform::make_junction(&saves, &cloud);
    println!(
        "move={} {} junction={} is_junction={} card through link={}",
        moved.is_ok() as i32,
        moved.err().unwrap_or_default(),
        linked as i32,
        crate::platform::is_junction(&saves) as i32,
        size(&saves.join("card1.mcd"))
    );
    println!("cloud folder is junction={}", crate::platform::is_junction(&home.join("OneDrive")) as i32);
    // back: the link goes, the files come home
    crate::platform::remove_junction(&saves);
    let back = userdata::move_dir(&cloud, &saves);
    println!("back={} card={} cloud left={}", back.is_ok() as i32, size(&saves.join("card1.mcd")), cloud.is_dir() as i32);
    // removing a folder never follows a link into a cloud
    crate::platform::make_junction(&user.join("link"), &home.join("OneDrive"));
    write(&home.join("OneDrive\\keep.txt"), "x");
    userdata::remove_folder(&user.join("link"));
    println!("cloud file kept={}", home.join("OneDrive\\keep.txt").is_file() as i32);
    // Windows' entry, under a test key
    let key = format!("Software\\{}_SelfTest", g.registry_key);
    let menu = dir.join("Start Menu");
    let lnk = menu.join(format!("{}.lnk", g.name));
    let reg = userdata::register_app(game, &gdir, "1.0.0", Some(&key), Some(&menu));
    println!(
        "register={} {} registered={}",
        reg.is_ok() as i32,
        reg.err().map(|e| format!("{e:?}")).unwrap_or_default(),
        userdata::is_registered(game, Some(&key)) as i32
    );
    println!("shortcut={}", lnk.is_file() as i32);
    let unreg = userdata::unregister_app(game, Some(&key), Some(&menu));
    println!(
        "unregister={} registered={} shortcut={}",
        unreg as i32,
        userdata::is_registered(game, Some(&key)) as i32,
        lnk.is_file() as i32
    );
    // the uninstall: the package's files and the install's folders, nothing else
    let launcher = userdata::launcher_name(game);
    write(&gdir.join("package_files.txt"), format!("{launcher}\nlauncher/a.png\n"));
    write(&gdir.join(&launcher), "x");
    write(&gdir.join("launcher\\a.png"), "x");
    write(&gdir.join("build\\objects\\x.obj"), "x");
    write(&gdir.join(&g.exe), "x");
    write(&gdir.join("mine.txt"), "x");
    let left = userdata::remove_installed(game, &gdir, &gdir.join(&launcher));
    println!(
        "left={left} (mine.txt, {}, card1.mcd, screenshot, the launcher) mine={} launcher={} build={}",
        g.launcher_ini,
        gdir.join("mine.txt").is_file() as i32,
        gdir.join(&launcher).is_file() as i32,
        gdir.join("build").is_dir() as i32
    );
    0
}

fn selftest_restamp_dir(saves: &Path, dir: &Path) -> i32 {
    let m = states::manifest_read(&dir.join("update_manifest.txt"));
    let s = states::scan(saves, &m);
    let all: Vec<String> = s.restamp.iter().chain(&s.old).cloned().collect();
    let copied = std::sync::atomic::AtomicUsize::new(0);
    let e = if all.is_empty() { Ok(()) } else { states::backup(saves, &all, &copied) };
    let (mut ok, mut failed) = (0, 0);
    for rel in &s.restamp {
        match states::restamp(&saves.join(rel), &m) {
            1 => ok += 1,
            -1 => failed += 1,
            _ => {}
        }
    }
    println!(
        "hash={:08X} to_restamp={} old={} copied={} backup_error={} restamped={ok} failed={failed}",
        m.hash,
        s.restamp.len(),
        s.old.len(),
        copied.into_inner(),
        e.as_ref().err().map(|e| crate::ui::text::backup_error(e, crate::ui::text::Lang::En)).unwrap_or_default()
    );
    (failed > 0 || e.is_err()) as i32
}

fn selftest_restamp(dir: &Path) -> i32 {
    let mut bad = 0;
    let mut check = |ok: bool, what: &str| {
        println!("{} {what}", if ok { "ok  " } else { "FAIL" });
        bad += !ok as i32;
    };
    let pst = |path: &Path, hash: u32, magic: &[u8; 4]| {
        let mut b = vec![0x5Au8; 64];
        b[..4].copy_from_slice(magic);
        b[16..20].copy_from_slice(&hash.to_le_bytes());
        write(path, b);
    };
    let hash_of = |path: &Path| {
        let b = fs::read(path).unwrap_or_default();
        if b.len() >= 20 { u32::from_le_bytes([b[16], b[17], b[18], b[19]]) } else { 0 }
    };
    let mtime = |p: &Path| fs::metadata(p).and_then(|m| m.modified()).ok();
    let (saves, game) = (dir.join("Saves"), dir.join("game"));
    write(&dir.join("update_manifest.txt"), "codegen_hash=BDD1117E\r\nrestamp_from=F6E8251E,11111111\r\n");
    let m = states::manifest_read(&dir.join("update_manifest.txt"));
    check(m.hash == 0xBDD1117E && m.from.len() == 2 && m.from[0] == 0xF6E8251E, "manifest read");
    check(states::manifest_read(&dir.join("none.txt")).hash == 0, "no manifest: hash 0");
    let (a, b, c) = (saves.join("bios1\\a.pst"), saves.join("bios1\\b.pst"), saves.join("c.pst"));
    pst(&a, 0xF6E8251E, b"BXSP");
    pst(&b, 0x22222222, b"BXSP"); // another version: kept
    pst(&c, 0x11111111, b"BXSP");
    pst(&saves.join("d.pst"), 0xBDD1117E, b"BXSP"); // already this version
    pst(&saves.join("junk.pst"), 0xF6E8251E, b"XXXX");
    pst(&saves.join("backup_states\\z.pst"), 0xF6E8251E, b"BXSP");
    let s = states::scan(&saves, &m);
    check(s.restamp.len() == 2 && s.old.len() == 1 && s.old[0] == "bios1\\b.pst", "scan: 2 to re-stamp, 1 old");
    check(states::scan(&saves, &states::Manifest::default()).restamp.is_empty(), "scan without a manifest: nothing");
    let mut all = s.restamp.clone();
    all.push(s.old[0].clone());
    let copied = std::sync::atomic::AtomicUsize::new(0);
    check(states::backup(&saves, &all, &copied).is_ok() && copied.into_inner() == 3, "backup made");
    check(!saves.join("backup_states\\z.pst").exists(), "backup replaced the last one");
    let date = mtime(&a);
    check(states::restamp(&a, &m) == 1 && states::restamp(&c, &m) == 1, "re-stamped");
    check(
        states::restamp(&b, &m) == 0 && states::restamp(&saves.join("junk.pst"), &m) == 0 && states::restamp(&saves.join("d.pst"), &m) == 0,
        "others left alone",
    );
    check(hash_of(&a) == 0xBDD1117E && hash_of(&b) == 0x22222222, "hashes after");
    check(mtime(&a) == date, "date kept");
    let before = fs::read(saves.join("backup_states\\bios1\\a.pst")).unwrap_or_default();
    let after = fs::read(&a).unwrap_or_default();
    check(before.len() == after.len() && before.len() >= 20 && before[..16] == after[..16] && before[20..] == after[20..], "only bytes 16..19 changed");
    check(states::scan(&saves, &m).restamp.is_empty(), "scan after: nothing to re-stamp");
    pst(&c, 0xBDD1117E, b"BXSP"); // saved again after the update: a newer date
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
    let _ = fs::OpenOptions::new().write(true).open(&c).and_then(|f| f.set_modified(later));
    check(states::restore(&saves) == 2, "restore: 2 back (a, b), the newer c kept");
    check(hash_of(&a) == 0xF6E8251E && hash_of(&c) == 0xBDD1117E, "hashes after restore");
    let _ = states::set_pending(&game, &m);
    let p = states::pending(&game);
    check(p == m, "pending restamp kept");
    states::clear_pending(&game);
    check(states::pending(&game).hash == 0, "pending restamp cleared");
    println!("{}", if bad > 0 { "FAILED" } else { "all ok" });
    (bad > 0) as i32
}
