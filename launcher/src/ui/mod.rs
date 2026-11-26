//! The launcher window: one view that owns the screen state. Keyboard, mouse
//! and gamepad all end in `LauncherView::nav`, so every path moves the same
//! visible focus.

mod settings;
pub mod text;
pub mod theme;
mod title;

use crate::game::GameConfig;
use crate::pad::Nav;
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::path::Path;
use std::sync::Arc;
use text::{Lang, Text};
use theme::Palette;

actions!(launcher, [Up, Down, Left, Right, Confirm, Back, TabPrev, TabNext]);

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
    ]);
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Screen {
    Title,
    Settings,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MenuItem {
    Play,
    Install,
    Settings,
    Controls,
    LauncherArt,
    Manual,
    Update,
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
            MenuItem::Update => t.update,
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
            MenuItem::Update => "menu-update",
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
    /// Short line under the menu ("not in the prototype yet").
    pub(crate) notice: Option<&'static str>,
}

impl LauncherView {
    pub fn new(game: GameConfig, game_dir: &Path, lang: Option<Lang>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut menu = vec![MenuItem::Play];
        if game.install.is_some() {
            menu.push(MenuItem::Install);
        }
        menu.extend([MenuItem::Settings, MenuItem::Controls, MenuItem::LauncherArt]);
        if game.manual.is_some() {
            menu.push(MenuItem::Manual);
        }
        if game.update.is_some() {
            menu.push(MenuItem::Update);
        }
        menu.push(MenuItem::Quit);
        let art = load_art(&game, game_dir, window.scale_factor());
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        LauncherView {
            settings: settings::SettingsState::new(&game),
            game,
            art,
            focus,
            screen: Screen::Title,
            menu,
            menu_focus: 0,
            lang_choice: lang.map_or(LangChoice::System, LangChoice::Fixed),
            system_lang: Lang::from_system(),
            notice: None,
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
        match self.screen {
            Screen::Title => self.title_nav(input, cx),
            Screen::Settings => self.settings_nav(input),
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

    pub(crate) fn activate(&mut self, item: MenuItem, cx: &mut Context<Self>) {
        match item {
            MenuItem::Settings => {
                self.screen = Screen::Settings;
                self.settings.enter();
            }
            MenuItem::Quit => cx.quit(),
            _ => self.notice = Some(self.text().not_in_prototype),
        }
    }
}

fn on<A: Action>(input: Nav) -> impl Fn(&mut LauncherView, &A, &mut Window, &mut Context<LauncherView>) {
    move |view, _, _, cx| view.nav(input, cx)
}

impl Render for LauncherView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = &cx.global::<Palette>().clone();
        let scale = window.scale_factor();
        let title = self.render_title(palette, window, cx);
        let settings = (self.screen == Screen::Settings).then(|| self.render_settings(palette, scale, cx));
        div()
            .id("launcher")
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(on::<Up>(Nav::Up)))
            .on_action(cx.listener(on::<Down>(Nav::Down)))
            .on_action(cx.listener(on::<Left>(Nav::Left)))
            .on_action(cx.listener(on::<Right>(Nav::Right)))
            .on_action(cx.listener(on::<Confirm>(Nav::Confirm)))
            .on_action(cx.listener(on::<Back>(Nav::Back)))
            .on_action(cx.listener(on::<TabPrev>(Nav::TabPrev)))
            .on_action(cx.listener(on::<TabNext>(Nav::TabNext)))
            .size_full()
            .relative()
            .overflow_hidden()
            .bg(palette.title_bg)
            .font_family(palette.body_family.clone())
            .text_size(theme::pixel_size(17.0, scale))
            .text_color(palette.title_fg)
            .child(title)
            .children(settings)
    }
}

/// Decodes the game's launcher art. A missing or broken file leaves the plain
/// background or the wordmark.
fn load_art(game: &GameConfig, game_dir: &Path, scale: f32) -> Art {
    let decode = |rel: &Option<String>| rel.as_ref().and_then(|r| image::open(game_dir.join(r)).ok()).map(|i| i.into_rgba8());
    let background = decode(&game.art.background).map(to_render_image);
    let logo = decode(&game.art.logo).map(|rgba| {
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
/// focus (SDL reads the pad in the background too).
pub fn listen_pad(mut rx: futures::channel::mpsc::UnboundedReceiver<Nav>, window: &Window, cx: &mut Context<LauncherView>) {
    use futures::StreamExt;
    cx.spawn_in(window, async move |this, cx| {
        while let Some(input) = rx.next().await {
            let alive = this.update_in(cx, |view, window, cx| {
                if window.is_window_active() {
                    view.nav(input, cx);
                }
            });
            if alive.is_err() {
                break;
            }
        }
    })
    .detach();
}
