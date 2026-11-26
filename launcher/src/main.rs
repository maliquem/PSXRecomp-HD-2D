//! PSXRecomp launcher. Each game's build makes its own exe from this crate
//! (see build.rs); there is no game picker.
//!
//! Test switches:
//!   --shot OUT.png      draw one frame with the window hidden, save it, quit
//!   --state N           0 = title, 1 = settings (before --keys)
//!   --keys a,b,c        up down left right confirm back tabprev tabnext
//!   --lang en|pt        interface language instead of the system's
//!   --game-dir DIR      game folder (art paths are relative to it); default: the exe's folder
//!   --selftest controls DIR   keybinds.ini / config.ini round trip through the framework C

#![windows_subsystem = "windows"]

mod ffi;
mod game;
mod pad;
mod ui;

use anyhow::{Context as _, Result, bail};
use gpui_kit::*;
use pad::Nav;
use std::borrow::Cow;
use std::path::PathBuf;
use ui::text::Lang;
use ui::{LauncherView, Screen};

#[derive(Default)]
struct Args {
    shot: Option<PathBuf>,
    state: u32,
    keys: Vec<Nav>,
    lang: Option<Lang>,
    game_dir: Option<PathBuf>,
    selftest_controls: Option<PathBuf>,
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
        _ => bail!("unknown key {name:?}"),
    })
}

fn parse_args() -> Result<Args> {
    let mut args = Args::default();
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        let mut value = || it.next().with_context(|| format!("{a} needs a value"));
        match a.as_str() {
            "--shot" => args.shot = Some(value()?.into()),
            "--state" => args.state = value()?.parse().context("--state")?,
            "--keys" => args.keys = value()?.split(',').filter(|k| !k.is_empty()).map(parse_nav).collect::<Result<_>>()?,
            "--lang" => {
                args.lang = Some(match value()?.as_str() {
                    "en" => Lang::En,
                    "pt" => Lang::Pt,
                    other => bail!("--lang {other}: use en or pt"),
                })
            }
            "--game-dir" => args.game_dir = Some(value()?.into()),
            "--selftest" => {
                let what = value()?;
                if what != "controls" {
                    bail!("--selftest {what}: only 'controls' exists");
                }
                args.selftest_controls = Some(value()?.into());
            }
            other => bail!("unknown argument {other}"),
        }
    }
    Ok(args)
}

fn main() {
    let result = parse_args().and_then(|args| match &args.selftest_controls {
        Some(dir) => ffi::selftest_controls(dir),
        None => run(args),
    });
    if let Err(e) = result {
        // Shown when run from a console or with stderr redirected (test runs).
        eprintln!("{e:#}");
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
    let (window, view) = gpui_kit::open_window(options, cx, |window, cx| {
        cx.new(|cx| {
            let view = LauncherView::new(game, game_dir, lang, window, cx);
            if !hidden {
                ui::listen_pad(pad::start(), window, cx);
            }
            view
        })
    })?;

    let Some(path) = args.shot.clone() else { return Ok(()) };
    let (state, keys) = (args.state, args.keys.clone());
    view.update(cx, |view, cx| {
        if state == 1 {
            view.screen = Screen::Settings;
        }
        for k in keys {
            view.nav(k, cx);
        }
    });
    // A hidden window has no device-sized render target until it gets a real
    // size (Windows sends that on resize, not on create), so resize first and
    // draw once the resize has run.
    window.update(cx, |_, window, _| window.resize(size))?;
    cx.spawn(async move |cx| {
        cx.background_executor().timer(std::time::Duration::from_millis(100)).await;
        let saved = window.update(cx, |_, window, cx| -> Result<()> {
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
