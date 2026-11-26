//! The Settings window: tabs of rows whose value changes in place with
//! left/right. A row that does not apply stays visible, muted, with the reason,
//! and focus skips it. The prototype carries two sample tabs.

use super::text::{Lang, Text};
use super::theme::{Palette, pixel_size};
use super::{LangChoice, LauncherView, Screen};
use crate::game::GameConfig;
use crate::pad::Nav;
use gpui_kit::prelude::*;
use gpui_kit::*;

const RESOLUTIONS: [&str; 6] = ["1x", "2x", "3x", "4x", "6x", "8x"];
const ASPECTS: [&str; 2] = ["4:3", "16:9"];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum RowId {
    WindowMode,
    Resolution,
    Aspect,
    VSync,
    Widescreen,
    LauncherLang,
    GameText,
}

pub struct SettingsState {
    tab: usize,
    focus: usize,
    window_mode: usize,
    resolution: usize,
    aspect: usize,
    vsync: usize,
    widescreen: usize,
    game_text: usize,
    game_text_values: Vec<SharedString>,
}

struct Row {
    id: RowId,
    label: &'static str,
    value: SharedString,
    index: usize,
    count: usize,
    /// Why the row does not apply right now.
    off: Option<&'static str>,
}

impl SettingsState {
    pub fn new(game: &GameConfig) -> Self {
        SettingsState {
            tab: 0,
            focus: 0,
            window_mode: 0,
            resolution: 3,
            aspect: 0,
            vsync: 1,
            widescreen: 0,
            game_text: 0,
            game_text_values: game
                .game_language
                .iter()
                .flat_map(|l| l.values.iter().map(|v| SharedString::from(v.label.clone())))
                .collect(),
        }
    }

    pub fn enter(&mut self) {
        self.focus = 0;
    }
}

fn lang_index(choice: LangChoice) -> usize {
    match choice {
        LangChoice::System => 0,
        LangChoice::Fixed(Lang::En) => 1,
        LangChoice::Fixed(Lang::Pt) => 2,
    }
}

impl LauncherView {
    fn tabs(&self) -> [&'static str; 3] {
        let t = self.text();
        [t.tab_video, t.tab_game, t.tab_launcher]
    }

    fn rows(&self) -> Vec<Row> {
        let t: &Text = self.text();
        let s = &self.settings;
        let row = |id, label, options: Vec<SharedString>, index: usize| Row {
            id,
            label,
            value: options[index].clone(),
            index,
            count: options.len(),
            off: None,
        };
        let on_off = vec![t.off.into(), t.on.into()];
        match s.tab {
            0 => vec![
                row(RowId::WindowMode, t.window_mode, vec![t.windowed.into(), t.borderless.into(), t.fullscreen.into()], s.window_mode),
                row(RowId::Resolution, t.resolution, RESOLUTIONS.iter().map(|&r| r.into()).collect(), s.resolution),
                row(RowId::Aspect, t.aspect, ASPECTS.iter().map(|&a| a.into()).collect(), s.aspect),
                row(RowId::VSync, t.vsync, on_off.clone(), s.vsync),
                Row {
                    off: (s.aspect == 0).then_some(t.widescreen_why),
                    ..row(RowId::Widescreen, t.widescreen_hack, on_off, s.widescreen)
                },
            ],
            1 => match s.game_text_values.is_empty() {
                true => vec![],
                false => vec![row(RowId::GameText, t.game_text, s.game_text_values.clone(), s.game_text)],
            },
            _ => vec![row(
                RowId::LauncherLang,
                t.launcher_language,
                vec![t.system.into(), "English".into(), "Português".into()],
                lang_index(self.lang_choice),
            )],
        }
    }

    /// Moves focus by `step` rows, skipping rows that do not apply.
    fn move_focus(&mut self, step: isize) {
        let rows = self.rows();
        let n = rows.len() as isize;
        let mut i = self.settings.focus as isize;
        for _ in 0..n {
            i = (i + step).rem_euclid(n);
            if rows[i as usize].off.is_none() {
                self.settings.focus = i as usize;
                return;
            }
        }
    }

    fn first_focusable(&mut self) {
        self.settings.focus = self.rows().iter().position(|r| r.off.is_none()).unwrap_or(0);
    }

    fn change(&mut self, id: RowId, delta: isize, wrap: bool) {
        let Some(row) = self.rows().into_iter().find(|r| r.id == id) else { return };
        if row.off.is_some() {
            return;
        }
        let next = row.index as isize + delta;
        let next = if wrap { next.rem_euclid(row.count as isize) } else { next.clamp(0, row.count as isize - 1) } as usize;
        let s = &mut self.settings;
        match id {
            RowId::WindowMode => s.window_mode = next,
            RowId::Resolution => s.resolution = next,
            RowId::Aspect => s.aspect = next,
            RowId::VSync => s.vsync = next,
            RowId::Widescreen => s.widescreen = next,
            RowId::GameText => s.game_text = next,
            RowId::LauncherLang => {
                self.lang_choice = match next {
                    0 => LangChoice::System,
                    1 => LangChoice::Fixed(Lang::En),
                    _ => LangChoice::Fixed(Lang::Pt),
                };
                self.notice = None;
            }
        }
    }

    pub(super) fn settings_nav(&mut self, input: Nav) {
        let focused = self.rows().get(self.settings.focus).map(|r| r.id);
        match input {
            Nav::Up => self.move_focus(-1),
            Nav::Down => self.move_focus(1),
            Nav::Left | Nav::Right | Nav::Confirm => {
                if let Some(id) = focused {
                    let delta = if input == Nav::Left { -1 } else { 1 };
                    self.change(id, delta, input == Nav::Confirm);
                }
            }
            Nav::TabPrev | Nav::TabNext => {
                let n = self.tabs().len();
                let step = if input == Nav::TabPrev { n - 1 } else { 1 };
                self.settings.tab = (self.settings.tab + step) % n;
                self.first_focusable();
            }
            Nav::Back => self.screen = Screen::Title,
        }
    }

    pub(super) fn render_settings(&self, p: &Palette, scale: f32, cx: &mut Context<Self>) -> AnyElement {
        let t = self.text();
        let body = pixel_size(17., scale);

        let header = div()
            .pt(px(26.))
            .px(px(40.))
            .font_family(p.display_family.clone())
            .text_size(pixel_size(32., scale))
            .text_color(p.foreground)
            .child(t.settings);

        let tabs = div()
            .mt(px(18.))
            .mx(px(40.))
            .flex()
            .gap(px(6.))
            .border_b_1()
            .border_color(p.border)
            .children(self.tabs().into_iter().enumerate().map(|(i, name)| {
                let active = i == self.settings.tab;
                div()
                    .id(("tab", i))
                    .relative()
                    .px(px(10.))
                    .pt(px(6.))
                    .pb(px(8.))
                    .text_color(if active { p.tab_ink } else { p.muted })
                    .when(active, |el| {
                        el.bg(p.tab).child(div().absolute().left_0().right_0().bottom(px(-1.)).h(px(2.)).bg(p.selection_line))
                    })
                    .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                        view.settings.tab = i;
                        view.first_focusable();
                        cx.notify();
                    }))
                    .child(name)
            }));

        let rows = div()
            .pt(px(22.))
            .px(px(40.))
            .flex()
            .flex_col()
            .gap(px(2.))
            .children(self.rows().into_iter().enumerate().map(|(i, row)| {
                let focused = i == self.settings.focus && row.off.is_none();
                let ink = if focused { p.selection_ink } else if row.off.is_some() { p.muted } else { p.foreground };
                let id = row.id;
                let arrow = |glyph: &'static str, delta: isize, at_end: bool| {
                    let opacity = if at_end { 0.15 } else if focused { 1.0 } else { 0.45 };
                    div()
                        .id((if delta < 0 { "less" } else { "more" }, i))
                        .px(px(6.))
                        .opacity(opacity)
                        .when(row.off.is_none(), |el| {
                            el.on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                                // The arrow steps its own way; the row's click must not add +1.
                                cx.stop_propagation();
                                view.settings.focus = i;
                                view.change(id, delta, false);
                                cx.notify();
                            }))
                        })
                        .child(glyph)
                };
                let value = match row.off {
                    Some(why) => div().flex_1().flex().justify_end().text_color(p.muted).child(why),
                    None => div()
                        .min_w(px(210.))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.))
                        .child(arrow("<", -1, row.index == 0))
                        .child(div().flex_1().flex().justify_center().child(row.value.clone()))
                        .child(arrow(">", 1, row.index + 1 == row.count)),
                };
                div()
                    .id(("row", i))
                    .relative()
                    .min_h(px(44.))
                    .pl(px(44.))
                    .pr(px(14.))
                    .flex()
                    .items_center()
                    .gap(px(16.))
                    .text_color(ink)
                    .when(focused, |el| {
                        el.bg(p.selection).child(div().absolute().inset_0().border_1().border_color(p.selection_line))
                    })
                    .when(row.off.is_none(), |el| {
                        el.on_mouse_move(cx.listener(move |view, _: &MouseMoveEvent, _, cx| {
                            if view.settings.focus != i {
                                view.settings.focus = i;
                                cx.notify();
                            }
                        }))
                        .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                            view.settings.focus = i;
                            view.change(id, 1, true);
                            cx.notify();
                        }))
                    })
                    .child(div().flex_1().child(row.label))
                    .child(value)
            }));

        let content = div()
            .size_full()
            .flex()
            .flex_col()
            .bg(p.surface)
            .text_size(body)
            .child(header)
            .child(tabs)
            .child(rows);

        // The original launchers' frames: an outer border and an inner bevel,
        // each drawn as nested 1px rings so any width stays exact.
        let mut framed = content;
        for _ in 0..p.frame_bevel as usize {
            framed = div().size_full().border_1().border_color(p.bevel).child(framed);
        }
        for _ in 0..p.frame_border as usize {
            framed = div().size_full().border_1().border_color(p.border).child(framed);
        }
        let corner = || div().absolute().w(px(18.)).h(px(18.)).border_color(p.primary);
        div()
            .id("settings-window")
            .absolute()
            .left(px(432.))
            .top(px(44.))
            .w(px(800.))
            .h(px(684.))
            .shadow_lg()
            .child(framed)
            .when(p.frame_corners, |el| {
                el.child(corner().left(px(-2.)).top(px(-2.)).border_t_2().border_l_2())
                    .child(corner().right(px(-2.)).bottom(px(-2.)).border_b_2().border_r_2())
            })
            .into_any_element()
    }
}
