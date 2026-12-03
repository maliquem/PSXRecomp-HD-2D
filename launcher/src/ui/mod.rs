//! The launcher window: one view that owns the screen state. Keyboard, mouse
//! and gamepad all end in `LauncherView::nav`, so every path moves the same
//! visible focus.

mod account;
mod art;
mod discpatch;
mod mods;
pub mod flow;
mod manual;
mod panels;
mod saves;
mod settings;
mod shortcut;
pub mod text;
pub mod theme;
mod title;
mod updating;

use crate::game::GameConfig;
use crate::pad::Nav;
use crate::player::Player;
use gpui_kit::component::input;
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::path::Path;
use std::sync::Arc;
use text::{Lang, Text};
use theme::Palette;

actions!(launcher, [Up, Down, Left, Right, Confirm, Back, TabPrev, TabNext, OpenManual, Start]);

const CONTEXT: &str = "Launcher";

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("up", Up, Some(CONTEXT)),
        KeyBinding::new("down", Down, Some(CONTEXT)),
        KeyBinding::new("left", Left, Some(CONTEXT)),
        KeyBinding::new("right", Right, Some(CONTEXT)),
        KeyBinding::new("enter", Confirm, Some(CONTEXT)),
        KeyBinding::new("space", Confirm, Some(CONTEXT)),
        KeyBinding::new("escape", Back, Some(CONTEXT)),
        KeyBinding::new("backspace", Back, Some(CONTEXT)),
        KeyBinding::new("pageup", TabPrev, Some(CONTEXT)),
        KeyBinding::new("pagedown", TabNext, Some(CONTEXT)),
        KeyBinding::new("q", TabPrev, Some(CONTEXT)),
        KeyBinding::new("e", TabNext, Some(CONTEXT)),
        KeyBinding::new("f1", OpenManual, Some(CONTEXT)),
        KeyBinding::new("f5", Start, Some(CONTEXT)),
        KeyBinding::new("shift-enter", Start, Some(CONTEXT)),
    ]);
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Screen {
    Title,
    Settings,
    Controls,
    Setup,
    More,
    Restamp,
    Manual,
    Achievements,
    Steam,
    Art,
    Mods,
    ModsReadme,
    Saves,
    SavesRestore,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MenuItem {
    Play,
    Install,
    Settings,
    Controls,
    LauncherArt,
    Manual,
    Restamp,
    Update,
    Mods,
    Achievements,
    Saves,
    More,
    Quit,
}

impl MenuItem {
    pub fn label(self, t: &Text) -> &'static str {
        match self {
            MenuItem::Play => t.play,
            MenuItem::Install => t.install,
            MenuItem::Settings => t.settings,
            MenuItem::Controls => t.controls,
            MenuItem::LauncherArt => t.launcher_art,
            MenuItem::Manual => t.manual,
            MenuItem::Restamp => t.restamp_menu,
            MenuItem::Update => t.update,
            MenuItem::Mods => t.mods,
            MenuItem::Achievements => t.achievements,
            MenuItem::Saves => t.saves,
            MenuItem::More => t.more,
            MenuItem::Quit => t.quit,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            MenuItem::Play => "menu-play",
            MenuItem::Install => "menu-install",
            MenuItem::Settings => "menu-settings",
            MenuItem::Controls => "menu-controls",
            MenuItem::LauncherArt => "menu-art",
            MenuItem::Manual => "menu-manual",
            MenuItem::Restamp => "menu-restamp",
            MenuItem::Update => "menu-update",
            MenuItem::Mods => "menu-mods",
            MenuItem::Achievements => "menu-achievements",
            MenuItem::Saves => "menu-saves",
            MenuItem::More => "menu-more",
            MenuItem::Quit => "menu-quit",
        }
    }
}

/// Launcher language as the player chose it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LangChoice {
    System,
    Fixed(Lang),
}

#[derive(Clone)]
pub struct Art {
    pub background: Option<Arc<RenderImage>>,
    /// Prescaled to whole device pixels, with its logical size.
    pub logo: Option<(Arc<RenderImage>, Size<Pixels>)>,
}

pub struct LauncherView {
    pub(crate) game: GameConfig,
    pub(crate) art: Art,
    pub(crate) focus: FocusHandle,
    pub(crate) screen: Screen,
    pub(crate) menu: Vec<MenuItem>,
    pub(crate) menu_focus: usize,
    pub(crate) settings: settings::SettingsState,
    pub(crate) lang_choice: LangChoice,
    pub(crate) system_lang: Lang,
    /// Short line under the menu ("not in this version yet").
    pub(crate) notice: Option<&'static str>,
    pub(crate) flow: flow::Flow,
    pub(crate) upd: updating::Updater,
    pub(crate) manual: manual::ManualState,
    pub(crate) fields: account::Fields,
    pub(crate) ra: account::RaState,
    pub(crate) steam: shortcut::SteamState,
    pub(crate) lart: art::ArtState,
    pub(crate) mods: mods::ModsState,
    pub(crate) disc: discpatch::DiscState,
    pub(crate) saves: saves::SavesState,
}

impl LauncherView {
    /// `lang` is `--lang`; without it the player's saved choice.
    pub fn new(game: GameConfig, player: Player, lang: Option<Lang>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let scale = window.scale_factor();
        let original = load_art(&game, &player.game_dir, None, scale);
        let art = load_art(&game, &player.game_dir, Some(&player.udir), scale);
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let saved = match player.ini.get("launcher", "language") {
            Some("en") => LangChoice::Fixed(Lang::En),
            Some("pt") => LangChoice::Fixed(Lang::Pt),
            _ => LangChoice::System,
        };
        let install_step = player.needs_install(&game);
        let fields = account::Fields::new(window, cx);
        let mut view = LauncherView {
            fields,
            ra: Default::default(),
            steam: Default::default(),
            settings: settings::SettingsState::new(),
            game,
            art,
            focus,
            screen: Screen::Title,
            menu: Vec::new(),
            menu_focus: 0,
            lang_choice: lang.map_or(saved, LangChoice::Fixed),
            system_lang: Lang::from_system(),
            notice: None,
            flow: flow::Flow::new(player, hwnd(window), install_step),
            upd: Default::default(),
            manual: manual::ManualState::new(scale),
            lart: art::ArtState::new(scale, original),
            mods: Default::default(),
            disc: Default::default(),
            saves: Default::default(),
        };
        // closing in the middle of an update would leave a half-written game folder
        let this = cx.weak_entity();
        window.on_window_should_close(cx, move |_, cx| this.upgrade().is_none_or(|view| !view.read(cx).upd.applying()));
        view.build_menu();
        // the game's Icons choice, which the hints follow
        let udir = view.flow.player.udir.clone();
        view.settings.load_controls(&udir);
        view.ra_load();
        view
    }

    /// The menu entry whose window is open.
    pub(crate) fn opened_by(&self) -> Option<MenuItem> {
        match self.screen {
            Screen::Title => None,
            Screen::Settings => Some(MenuItem::Settings),
            Screen::Controls => Some(MenuItem::Controls),
            Screen::Setup => self.menu.first().copied(),
            Screen::More | Screen::Steam => Some(MenuItem::More),
            Screen::Restamp => Some(MenuItem::Restamp),
            Screen::Manual => Some(MenuItem::Manual),
            Screen::Achievements => Some(MenuItem::Achievements),
            Screen::Art => Some(MenuItem::LauncherArt),
            Screen::Mods | Screen::ModsReadme => Some(MenuItem::Mods),
            Screen::Saves | Screen::SavesRestore => Some(MenuItem::Saves),
        }
    }

    pub fn lang(&self) -> Lang {
        match self.lang_choice {
            LangChoice::System => self.system_lang,
            LangChoice::Fixed(l) => l,
        }
    }

    pub fn text(&self) -> &'static Text {
        self.lang().text()
    }

    pub fn nav(&mut self, input: Nav, cx: &mut Context<Self>) {
        if input == Nav::Start {
            // the old launchers' START: Play on the title, Next in the setup, nothing
            // with a dialog open (it would press Stop while the disc is made)
            let free = self.flow.modal.is_none() && !self.flow.launching;
            if free && self.screen == Screen::Title {
                self.activate(self.menu[0], cx);
            } else if free && self.screen == Screen::Setup && self.acts().contains(&flow::Act::Next) {
                self.act(flow::Act::Next, cx);
            }
            cx.notify();
            return;
        }
        if input == Nav::Manual {
            // not while the save states are restamped: that window does not let go until done
            let free = self.flow.modal.is_none() && !self.flow.launching && !self.capturing() && !self.upd.restamping();
            if free && self.game.manual.is_some() && self.screen != Screen::Manual {
                self.open_manual(cx);
            }
        } else if self.flow.modal.is_some() || self.flow.launching {
            self.flow_nav(input, cx);
        } else {
            match self.screen {
                Screen::Title => self.title_nav(input, cx),
                Screen::Settings | Screen::Controls => self.settings_nav(input, cx),
                Screen::Setup
                | Screen::More
                | Screen::Restamp
                | Screen::Manual
                | Screen::Achievements
                | Screen::Steam
                | Screen::Art
                | Screen::Mods
                | Screen::ModsReadme
                | Screen::Saves
                | Screen::SavesRestore => self.flow_nav(input, cx),
            }
        }
        cx.notify();
    }

    fn title_nav(&mut self, input: Nav, cx: &mut Context<Self>) {
        let n = self.menu.len();
        match input {
            Nav::Up => self.focus_menu((self.menu_focus + n - 1) % n),
            Nav::Down => self.focus_menu((self.menu_focus + 1) % n),
            Nav::Confirm => self.activate(self.menu[self.menu_focus], cx),
            _ => {}
        }
    }

    pub(crate) fn focus_menu(&mut self, index: usize) {
        if self.menu_focus != index {
            self.menu_focus = index;
            self.notice = None;
        }
    }

    /// --update-api's test server in place of GitHub.
    pub fn set_update_api(&mut self, api: Option<String>) {
        self.upd.api = api;
        self.build_menu();
    }

    /// A menu entry's words; two carry a number.
    pub(crate) fn menu_label(&self, item: MenuItem) -> SharedString {
        let t = self.text();
        match (item, &self.upd.release) {
            (MenuItem::Update, Some(r)) => format!("{} {}", t.update, crate::update::short_version(&r.version)).into(),
            (MenuItem::Restamp, _) => text::fill(t.restamp_menu, &[("n", &self.upd.installed.to_string())]).into(),
            _ => item.label(t).into(),
        }
    }

    pub(crate) fn activate(&mut self, item: MenuItem, cx: &mut Context<Self>) {
        match item {
            MenuItem::Settings => {
                self.screen = Screen::Settings;
                self.settings_enter();
            }
            MenuItem::Controls => {
                self.screen = Screen::Controls;
                self.settings_enter();
            }
            MenuItem::Play => self.launch(cx),
            MenuItem::Install => {
                let p = &self.flow.player;
                if self.flow.install.phase != flow::Phase::Ready || (p.setup_done() && p.disc_ok()) {
                    // running, failed or done: show it; or the disc is known, go straight to the install
                    self.flow.install_step = true;
                    self.open_setup(flow::Step::Install);
                } else {
                    self.open_setup(flow::Step::Disc);
                }
            }
            MenuItem::More => self.open_more(cx),
            MenuItem::Update => self.open_update(cx),
            MenuItem::Restamp => self.restamp_start(true, cx),
            MenuItem::Manual => self.open_manual(cx),
            MenuItem::Achievements => self.open_achievements(cx),
            MenuItem::LauncherArt => self.open_art(),
            MenuItem::Mods => self.open_mods(cx),
            MenuItem::Saves => self.open_saves(cx),
            MenuItem::Quit => cx.quit(),
        }
    }
}

fn on<A: Action>(input: Nav) -> impl Fn(&mut LauncherView, &A, &mut Window, &mut Context<LauncherView>) {
    move |view, _, _, cx| view.nav(input, cx)
}

/// A text field's action taken before the field sees it, as one of ours.
fn typing<A: Action>(input: Nav) -> impl Fn(&mut LauncherView, &A, &mut Window, &mut Context<LauncherView>) {
    move |view, _, _, cx| {
        if view.typing() {
            cx.stop_propagation();
            view.nav(input, cx);
        }
    }
}

impl Render for LauncherView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_fields(window, cx);
        if self.flow.follow_frames > 0 {
            self.flow.follow_frames -= 1;
            self.follow();
            window.request_animation_frame();
        }
        let palette = &cx.global::<Palette>().clone();
        let scale = window.scale_factor();
        let title = self.render_title(palette, window, cx);
        let open = match self.screen {
            Screen::Title => None,
            Screen::Settings | Screen::Controls => Some(self.render_settings(palette, scale, cx)),
            Screen::Setup => Some(self.render_setup(palette, scale, cx)),
            Screen::More => Some(self.render_more(palette, scale, cx)),
            Screen::Restamp => Some(self.render_restamp(palette, scale, cx)),
            Screen::Manual => Some(self.render_manual(palette, scale, cx)),
            Screen::Achievements => Some(self.render_achievements(palette, scale, cx)),
            Screen::Steam => Some(self.render_steam(palette, scale, cx)),
            Screen::Art => Some(self.render_art(palette, scale, cx)),
            Screen::Mods => Some(self.render_mods(palette, scale, cx)),
            Screen::ModsReadme => Some(self.render_readme(palette, scale, cx)),
            Screen::Saves => Some(self.render_saves(palette, scale, cx)),
            Screen::SavesRestore => Some(self.render_restore(palette, scale, cx)),
        };
        let state = self.render_state(palette);
        let toast = self.render_toast(palette);
        let launching = self.flow.launching.then(|| self.render_launching(palette, scale));
        let modal = self.render_modal(palette, scale, cx);
        div()
            .id("launcher")
            // While a Controls row waits for a key, no binding takes it; while a
            // field has the keyboard, its letters are text.
            .key_context(if self.capturing() {
                "LauncherCapture"
            } else if self.typing() {
                "LauncherTyping"
            } else {
                CONTEXT
            })
            // a field's own keys that move between controls instead
            .capture_action(cx.listener(typing::<input::MoveUp>(Nav::Up)))
            .capture_action(cx.listener(typing::<input::MoveDown>(Nav::Down)))
            .capture_action(cx.listener(typing::<input::IndentInline>(Nav::Down)))
            .capture_action(cx.listener(typing::<input::OutdentInline>(Nav::Up)))
            .capture_action(cx.listener(typing::<input::Enter>(Nav::Confirm)))
            .capture_action(cx.listener(typing::<input::Escape>(Nav::Back)))
            .on_key_down(cx.listener(|view, e: &KeyDownEvent, _, cx| {
                if view.capturing() && !e.is_held {
                    view.capture_key(&e.keystroke, cx);
                    cx.notify();
                }
            }))
            .on_modifiers_changed(cx.listener(|view, e: &ModifiersChangedEvent, _, cx| {
                if view.capturing() {
                    view.capture_modifiers(e.modifiers, cx);
                    cx.notify();
                }
            }))
            .track_focus(&self.focus)
            .on_action(cx.listener(on::<Up>(Nav::Up)))
            .on_action(cx.listener(on::<Down>(Nav::Down)))
            .on_action(cx.listener(on::<Left>(Nav::Left)))
            .on_action(cx.listener(on::<Right>(Nav::Right)))
            .on_action(cx.listener(on::<Confirm>(Nav::Confirm)))
            .on_action(cx.listener(on::<Back>(Nav::Back)))
            .on_action(cx.listener(on::<TabPrev>(Nav::TabPrev)))
            .on_action(cx.listener(on::<TabNext>(Nav::TabNext)))
            .on_action(cx.listener(on::<OpenManual>(Nav::Manual)))
            .on_action(cx.listener(on::<Start>(Nav::Start)))
            .size_full()
            .relative()
            .overflow_hidden()
            .bg(palette.title_bg)
            .font_family(palette.body_family.clone())
            // pixel fonts' fi ligature drew "Confirm" as "ConArm" (FM2/WA2 Pixelify Sans)
            .font_features(FontFeatures(Arc::new(vec![("liga".into(), 0), ("calt".into(), 0)])))
            .text_size(theme::pixel_size(17.0, scale))
            .text_color(palette.title_fg)
            .child(title)
            .children(state)
            .children(open)
            .children(toast)
            .children(launching)
            .children(modal)
    }
}

/// The window's HWND: hidden while the game runs, owner of the file dialog.
fn hwnd(window: &Window) -> isize {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(h)) => h.hwnd.get(),
        _ => 0,
    }
}

/// Decodes the launcher art: the player's own (`udir`\launcher_custom) before
/// the game's. A missing or broken file leaves the plain background or the wordmark.
fn load_art(game: &GameConfig, game_dir: &Path, udir: Option<&Path>, scale: f32) -> Art {
    let decode = |k: usize, rel: &Option<String>| {
        udir.and_then(|u| art::read_picture(&art::custom_path(u, art::NAMES[k])))
            .or_else(|| rel.as_ref().and_then(|r| image::open(game_dir.join(r)).ok()))
            .map(|i| i.into_rgba8())
    };
    let background = decode(0, &game.art.background).map(to_render_image);
    let logo = decode(1, &game.art.logo).map(|rgba| {
        // GPUI samples images linearly; pixel art stays sharp only when it is
        // enlarged here by a whole factor to the exact device size.
        // shortcut: sized for the scale at startup; redo on scale change when monitors differ.
        let (bw, bh) = (title::BRAND_W * scale, title::BRAND_H * scale);
        let (w, h) = (rgba.width() as f32, rgba.height() as f32);
        let fit = (bw / w).min(bh / h);
        if fit < 1.0 {
            // Larger than the brand box: shrink to fit (no longer pixel-exact).
            return (to_render_image(rgba), size(px(w * fit / scale), px(h * fit / scale)));
        }
        let k = fit.floor();
        let (dw, dh) = ((w * k) as u32, (h * k) as u32);
        let scaled = image::imageops::resize(&rgba, dw, dh, image::imageops::FilterType::Nearest);
        (to_render_image(scaled), size(px(dw as f32 / scale), px(dh as f32 / scale)))
    });
    Art { background, logo }
}

fn to_render_image(mut rgba: image::RgbaImage) -> Arc<RenderImage> {
    for p in rgba.pixels_mut() {
        p.0.swap(0, 2); // GPUI wants BGRA
    }
    Arc::new(RenderImage::new(vec![image::Frame::new(rgba)]))
}

/// Feeds the gamepad thread's inputs to the view, only while the window has
/// focus (SDL reads the pad in the background too). While a face button row
/// waits for a press, the pad's buttons go to it instead.
pub fn listen_pad(mut rx: futures::channel::mpsc::UnboundedReceiver<crate::pad::PadInput>, window: &Window, cx: &mut Context<LauncherView>) {
    use futures::StreamExt;
    cx.spawn_in(window, async move |this, cx| {
        while let Some((input, button)) = rx.next().await {
            let alive = this.update_in(cx, |view, window, cx| {
                if !window.is_window_active() {
                } else if view.face_capturing() {
                    if let Some(button) = button {
                        view.pad_button(button, cx);
                    }
                } else if let Some(input) = input {
                    view.nav(input, cx);
                } else if button.is_none() {
                    cx.notify(); // a controller came or went
                }
            });
            if alive.is_err() {
                break;
            }
        }
    })
    .detach();
}
