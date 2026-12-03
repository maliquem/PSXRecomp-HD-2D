//! PSXRecomp launcher. Each game's build makes its own exe from this crate
//! (see build.rs); there is no game picker.
//!
//! The old launchers' command line, same switches and exit codes:
//!   [--play] [--game-dir DIR]     play at once / the game folder (default: the exe's)
//!   --uninstall                   Windows' Installed apps entry runs this
//!   --install CUE                 the first setup from this disc
//!   --steam-root DIR --update-api URL --cloud-home DIR   stand-ins for tests
//!   --shot OUT.png                draw one frame with the window hidden, save it, quit
//!   --state N                     before --keys: 0 title, 1 settings, 2 disc, 3 languages,
//!                                 4-7 install ready/running/failed/done, 8 More,
//!                                 9 the uninstall question, 10 the game starting,
//!                                 11 Controls, 12 a Controls key already in use,
//!                                 13 a face button waiting for a controller button,
//!                                 14 a new version, 15 its save states question,
//!                                 16 the title with one out, 17-18 re-stamping and done,
//!                                 19 the Manual, 20 Achievements signed out, 21 a made-up
//!                                 list, 22 the sign-in dialog, 23 the setup's Achievements step,
//!                                 24 Steam with made-up art, 25 Steam without a key,
//!                                 26 Steam at work, 27 the setup's Steam step,
//!                                 28 Launcher art, 29 with made-up SteamGridDB art picked,
//!                                 30 Mods (patches), 31 Mods (a made-up texture pack),
//!                                 32 the Uncensored question, 33 the patched disc being made,
//!                                 34 the patches' read-me, 35 the setup's Mods step,
//!                                 36 Saves & backup with made-up clouds, 37 the folders moving,
//!                                 38 the copies, 39 the Restore question, 40 the setup's Backup step,
//!                                 41-48 a [[disc]] patch: the game's release, the other one asking
//!                                 for its patch, a wrong patch, another release, the image being
//!                                 made, made, failed, the disc being read
//!   --updated                     what the update opens the launcher again with
//!   --keys a,b,c                  up down left right confirm back tabprev tabnext manual start
//!   --dry-run                     never write the player's files; --shot and --state
//!                                 imply it unless --allow-writes (a copy of the folder)
//!   --lang en|pt                  interface language instead of the system's
//!   --selftest NAME [ARG]         see selftest.rs; exits with its code
//! Unknown switches are ignored, as before.

#![windows_subsystem = "windows"]

mod controls;
mod disc;
mod discpatch;
mod ffi;
mod files;
mod game;
mod hacks;
mod kit;
mod mods;
mod options;
mod pad;
mod platform;
mod player;
mod saves;
mod ra;
mod steam;
mod selftest;
mod states;
mod ui;
mod update;
mod userdata;
mod vcdiff;

use anyhow::{Context as _, Result, bail};
use gpui_kit::*;
use pad::Nav;
use std::borrow::Cow;
use std::path::PathBuf;
use ui::text::Lang;
use ui::LauncherView;

#[derive(Default)]
struct Args {
    play: bool,
    install: Option<PathBuf>,
    uninstall: bool,
    shot: Option<PathBuf>,
    state: u32,
    keys: Vec<Nav>,
    lang: Option<Lang>,
    game_dir: Option<PathBuf>,
    dry_run: bool,
    steam_root: Option<PathBuf>,
    update_api: Option<String>,
    cloud_home: Option<PathBuf>,
}

fn parse_nav(name: &str) -> Result<Nav> {
    Ok(match name {
        "up" => Nav::Up,
        "down" => Nav::Down,
        "left" => Nav::Left,
        "right" => Nav::Right,
        "confirm" => Nav::Confirm,
        "back" => Nav::Back,
        "tabprev" => Nav::TabPrev,
        "tabnext" => Nav::TabNext,
        "manual" => Nav::Manual,
        "start" => Nav::Start,
        _ => bail!("unknown key {name:?}"),
    })
}

fn parse_args() -> Result<Args> {
    let mut args = Args::default();
    let mut allow_writes = false;
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        let mut value = || it.next().with_context(|| format!("{a} needs a value"));
        match a.as_str() {
            "--play" => args.play = true,
            "--install" => args.install = Some(value()?.into()),
            "--uninstall" => args.uninstall = true,
            "--dry-run" => args.dry_run = true,
            "--allow-writes" => allow_writes = true,
            "--steam-root" => args.steam_root = Some(value()?.into()),
            "--update-api" => args.update_api = Some(value()?),
            "--cloud-home" => args.cloud_home = Some(value()?.into()),
            "--shot" => args.shot = Some(value()?.into()),
            "--state" => {
                args.state = value()?.parse().context("--state")?;
                if args.state > 48 {
                    bail!("--state {}: use 0 to 48", args.state);
                }
            }
            "--keys" => args.keys = value()?.split(',').filter(|k| !k.is_empty()).map(parse_nav).collect::<Result<_>>()?,
            "--lang" => {
                args.lang = Some(match value()?.as_str() {
                    "en" => Lang::En,
                    "pt" => Lang::Pt,
                    other => bail!("--lang {other}: use en or pt"),
                })
            }
            "--game-dir" => args.game_dir = Some(value()?.into()),
            _ => {}
        }
    }
    // a test never writes the player's files (--allow-writes: a copy of the folder)
    if (args.shot.is_some() || args.state != 0) && !allow_writes {
        args.dry_run = true;
    }
    Ok(args)
}

/// `--selftest NAME [ARG]`, looked for before anything else; `--game-dir`
/// anywhere on the line is its folder (default: the current one).
fn selftest_requested() -> Option<i32> {
    let argv: Vec<String> = std::env::args().collect();
    let i = argv.iter().position(|a| a == "--selftest")?;
    let what = argv.get(i + 1)?;
    let arg = argv.get(i + 2).filter(|a| !a.starts_with('-')).map(String::as_str);
    let arg2 = arg.and(argv.get(i + 3)).filter(|a| !a.starts_with('-')).map(String::as_str);
    let dir = argv.windows(2).filter(|w| w[0] == "--game-dir").last().map_or(".", |w| w[1].as_str());
    Some(selftest::run(&game::config(), what, arg, arg2, std::path::Path::new(dir)))
}

fn main() {
    ffi::use_utf8_paths();
    if let Some(code) = selftest_requested() {
        std::process::exit(code);
    }
    let args = parse_args();
    let quiet = args.as_ref().map_or(true, |a| a.shot.is_some());
    let result = args.and_then(run);
    if let Err(e) = result {
        // Test runs read stderr; a player who double-clicked gets a message box.
        eprintln!("{e:#}");
        if !quiet {
            ffi::error_box("Launcher", &format!("{e:#}"));
        }
        std::process::exit(1);
    }
}

fn run(args: Args) -> Result<()> {
    let game = game::config();
    let game_dir = match args.game_dir.clone() {
        Some(d) => d,
        None => std::env::current_exe()?.parent().context("exe has no folder")?.to_path_buf(),
    };
    let shot = args.shot.clone();
    let failure: Failure = Default::default();
    let failure_in_app = failure.clone();

    gpui_kit::application().run(move |cx| {
        gpui_kit::init(cx);
        if let Err(e) = start(cx, game, &game_dir, &args, failure_in_app.clone()) {
            *failure_in_app.borrow_mut() = Some(e);
            cx.quit();
        }
    });
    if let Some(e) = failure.borrow_mut().take() {
        return Err(e);
    }
    if let Some(path) = shot {
        if !path.exists() {
            bail!("the shot was not written to {}", path.display());
        }
    }
    Ok(())
}

type Failure = std::rc::Rc<std::cell::RefCell<Option<anyhow::Error>>>;

fn start(cx: &mut App, game: game::GameConfig, game_dir: &std::path::Path, args: &Args, failure: Failure) -> Result<()> {
    cx.text_system()
        .add_fonts(vec![Cow::Borrowed(game::FONT_DISPLAY), Cow::Borrowed(game::FONT_BODY)])?;
    cx.set_global(ui::theme::Palette::new(&game.theme));
    ui::bind_keys(cx);

    let hidden = args.shot.is_some();
    let size = size(px(1280.), px(800.));
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size, cx))),
        titlebar: Some(TitlebarOptions { title: Some(format!("{} Launcher", game.game.name).into()), ..Default::default() }),
        is_resizable: false,
        show: !hidden,
        focus: !hidden,
        ..Default::default()
    };
    let lang = args.lang;
    let update_api = args.update_api.clone();
    let steam_root = args.steam_root.clone();
    let cloud_home = args.cloud_home.clone();
    let player = player::Player::open(&game, game_dir, args.dry_run);
    let (window, view) = gpui_kit::open_window(options, cx, |window, cx| {
        cx.new(|cx| {
            let mut view = LauncherView::new(game, player, lang, window, cx);
            view.set_update_api(update_api);
            view.steam.root = steam_root;
            view.saves.cloud_home = cloud_home;
            if !hidden {
                ui::listen_pad(pad::start(), window, cx);
            }
            view
        })
    })?;

    let (state, keys) = (args.state, args.keys.clone());
    view.update(cx, |view, cx| {
        if state != 0 || args.shot.is_some() {
            view.show_state(state, cx);
        } else if let Some(cue) = &args.install {
            view.install_cli(cue, cx);
        } else if args.uninstall {
            view.uninstall_cli(cx);
        } else {
            view.startup(args.play, cx);
        }
        if args.shot.is_none() {
            for k in keys.iter().copied() {
                view.nav(k, cx);
            }
        }
    });
    let Some(path) = args.shot.clone() else { return Ok(()) };
    // A hidden window has no device-sized render target until it gets a real
    // size (Windows sends that on resize, not on create), so resize first and
    // draw once the resize has run.
    window.update(cx, |_, window, _| window.resize(size))?;
    cx.spawn(async move |cx| {
        cx.background_executor().timer(std::time::Duration::from_millis(100)).await;
        let saved = window.update(cx, |_, window, cx| -> Result<()> {
            // each key after a frame, as a player presses them: a list scrolls
            // to a row, and the Manual stops at its end, by what that frame measured
            window.draw(cx).clear(cx);
            for k in keys {
                view.update(cx, |view, cx| view.nav(k, cx));
                window.refresh();
                window.draw(cx).clear(cx);
            }
            // again: what is measured in a frame (a scroll bar) shows in the next
            window.refresh();
            window.draw(cx).clear(cx);
            let image = window.render_to_image()?;
            image.save(&path).with_context(|| format!("saving {}", path.display()))?;
            Ok(())
        });
        if let Err(e) = saved.map_err(anyhow::Error::from).and_then(|r| r) {
            *failure.borrow_mut() = Some(e);
        }
        cx.update(|cx| cx.quit());
    })
    .detach();
    Ok(())
}
