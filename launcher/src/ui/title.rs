//! The title screen: art, logo or wordmark, the main menu and the hint bar.
//! Positions are the approved mockup's, on its 1280x800 canvas.

use super::theme::{Palette, pixel_size, with_alpha};
use super::{LauncherView, Screen};
use gpui_kit::prelude::*;
use gpui_kit::*;

/// Ends left of the Settings window (x 432) so neither covers the other.
pub const BRAND_W: f32 = 360.0;
pub const BRAND_H: f32 = 150.0;
const LEFT: f32 = 64.0;
const MENU_TOP: f32 = 232.0;
const MENU_W: f32 = 330.0;
const ITEM_H: f32 = 46.0;
const HINTS_H: f32 = 56.0;

/// The largest size on the pixel grid, from `design` down, at which `text`
/// fits in `max_w` (long game names would run under the Settings window).
fn fit_size(window: &Window, text: &SharedString, family: &SharedString, design: f32, scale: f32, max_w: f32) -> Pixels {
    let step = px(16. / scale);
    let mut size = pixel_size(design, scale);
    loop {
        let run = TextRun {
            len: text.len(),
            font: font(family.clone()),
            color: Hsla::default(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let width = window.text_system().shape_line(text.clone(), size, &[run], None).width();
        if width <= px(max_w) || size <= step {
            return size;
        }
        size -= step;
    }
}

fn scrim_band(color: Hsla, x0: f32, x1: f32, a0: f32, a1: f32) -> Div {
    div().absolute().top_0().bottom_0().left(px(x0)).w(px(x1 - x0)).bg(linear_gradient(
        90.,
        linear_color_stop(with_alpha(color, a0), 0.),
        linear_color_stop(with_alpha(color, a1), 1.),
    ))
}

impl LauncherView {
    pub(super) fn render_title(&self, p: &Palette, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let t = self.text();
        let scale = window.scale_factor();
        let window_open = self.screen != Screen::Title;
        let background = self.art.background.clone().map(|image| {
            img(ImageSource::Render(image)).absolute().inset_0().size_full().object_fit(ObjectFit::Cover)
        });
        // The art fades into the menu side so text stays readable on any picture.
        let scrim = div()
            .absolute()
            .inset_0()
            .child(scrim_band(p.title_bg, 0., 400., 0.95, 0.88))
            .child(scrim_band(p.title_bg, 400., 680., 0.88, 0.2))
            .child(scrim_band(p.title_bg, 680., 1280., 0.2, 0.));

        let brand = div()
            .absolute()
            .left(px(LEFT))
            .top(px(44.))
            .w(px(BRAND_W))
            .h(px(BRAND_H))
            .flex()
            .flex_col()
            .map(|el| match &self.art.logo {
                Some((image, logo_size)) => {
                    el.child(img(ImageSource::Render(image.clone())).w(logo_size.width).h(logo_size.height))
                }
                None => el.font_family(p.display_family.clone()).whitespace_nowrap().children(
                    self.game.art.wordmark.iter().enumerate().map(|(i, line)| {
                        let short = line.chars().count() <= 3;
                        let design = if i == 0 { 48. } else if short { 96. } else { 20. };
                        let line = SharedString::from(line.clone());
                        div()
                            .text_size(fit_size(window, &line, &p.display_family, design, scale, BRAND_W))
                            .line_height(relative(1.0))
                            .text_color(if i == 0 { p.title_fg } else { p.title_accent })
                            .child(line)
                    }),
                ),
            });

        let menu = div()
            .absolute()
            .left(px(LEFT))
            .top(px(MENU_TOP))
            .w(px(MENU_W))
            .flex()
            .flex_col()
            .font_family(p.display_family.clone())
            .text_size(pixel_size(26., scale))
            .children(self.menu.iter().enumerate().map(|(i, &item)| {
                let focused = !window_open && i == self.menu_focus;
                let open_here = window_open && self.opened_by() == Some(item);
                div()
                    .id(item.id())
                    .relative()
                    .h(px(ITEM_H))
                    .pl(px(44.))
                    .flex()
                    .items_center()
                    .text_color(if focused || open_here { p.title_fg } else { p.title_muted })
                    .when(focused || open_here, |el| el.bg(p.title_focus))
                    .when(focused, |el| {
                        el.child(div().absolute().inset_0().border_1().border_color(p.title_accent))
                    })
                    .on_mouse_move(cx.listener(move |view, _: &MouseMoveEvent, _, cx| {
                        if view.screen == Screen::Title && view.menu_focus != i {
                            view.focus_menu(i);
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                        // With a window open a click on the menu leaves it first,
                        // so the mouse alone can always get back out.
                        if view.flow.modal.is_some() || view.flow.launching || view.upd.restamping() {
                            return;
                        }
                        view.screen = Screen::Title;
                        view.focus_menu(i);
                        view.activate(item, cx);
                        cx.notify();
                    }))
                    .child(self.menu_label(item))
            }))
            .children(self.notice.map(|n| {
                div()
                    .mt(px(14.))
                    .pl(px(44.))
                    .font_family(p.body_family.clone())
                    .text_size(pixel_size(17., scale))
                    .text_color(p.title_muted)
                    .child(n)
            }));

        let mut bar_bg = p.title_bg;
        bar_bg.l *= 0.88;
        let hint = |key: &'static str, label: &'static str| {
            div().flex().gap(px(8.)).child(div().text_color(p.title_fg).child(key)).child(label)
        };
        let k = self.hint_keys();
        let back = || {
            hint(k.back, t.hint_back)
                .id("hint-back")
                .cursor_pointer()
                .on_click(cx.listener(|view, _: &ClickEvent, _, cx| view.nav(crate::pad::Nav::Back, cx)))
        };
        let hints = div()
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .h(px(HINTS_H))
            .bg(bar_bg)
            .border_t_1()
            .border_color(p.title_border)
            .flex()
            .items_center()
            .gap(px(30.))
            .px(px(LEFT))
            .text_color(p.title_muted)
            .map(|el| match self.screen {
                Screen::Title => el
                    .child(hint("↑↓", t.hint_select))
                    .child(hint(k.confirm, t.hint_confirm))
                    .when(self.game.manual.is_some(), |el| el.child(hint(k.manual, t.manual))),
                Screen::Settings | Screen::Controls => el
                    .child(hint("↑↓", t.hint_select))
                    .child(hint("←→", t.hint_change))
                    .child(hint(k.tabs, t.hint_tabs))
                    .child(back()),
                Screen::Manual => el
                    .child(hint("↑↓", t.hint_select))
                    .child(hint(k.tabs, t.hint_chapters))
                    .child(hint("→", t.hint_read))
                    .child(back()),
                Screen::Mods if self.mods_tabs_count() > 1 => el
                    .child(hint("↑↓", t.hint_select))
                    .child(hint("←→", t.hint_change))
                    .child(hint(k.tabs, t.hint_tabs))
                    .child(back()),
                Screen::Achievements | Screen::Steam | Screen::Art | Screen::Mods | Screen::Saves => el
                    .child(hint("↑↓", t.hint_select))
                    .child(hint("←→", t.hint_change))
                    .child(hint(k.confirm, if matches!(self.focused_act(), Some(super::flow::Act::RaItem(_))) { t.ra_item_help } else { t.hint_confirm }))
                    .child(back()),
                Screen::Setup | Screen::More | Screen::Restamp | Screen::ModsReadme | Screen::SavesRestore => el
                    .child(hint("↑↓", t.hint_select))
                    .child(hint(k.confirm, t.hint_confirm))
                    .child(back()),
            })
            .child(div().flex_1())
            .child(format!("v{} · Recomp by Maliquem", super::flow::version()))
            .children(self.game.support.as_ref().map(|s| s.kofi.clone()).map(|url| {
                div()
                    .id("kofi")
                    .text_color(p.title_fg)
                    .cursor_pointer()
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.open_url(&url)))
                    .child(t.kofi)
            }));

        div()
            .absolute()
            .inset_0()
            .children(background)
            .child(scrim)
            .child(brand)
            .child(menu)
            .child(hints)
            .into_any_element()
    }
}
