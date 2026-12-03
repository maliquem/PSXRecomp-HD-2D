//! What the Setup and More windows, the dialogs, the launch cover, the toast
//! and the state panel look like. Sizes are the approved mockup's, on its
//! 1280x800 canvas; every color is the game's (theme.rs).

use super::flow::{Act, Modal, Phase, Step};
use super::text::{fill, kit_text, size_text};
use super::theme::{Palette, pixel_size, with_alpha};
use super::{LauncherView, Screen};
use crate::disc::{DiscCheck, Status};
use gpui_kit::prelude::*;
use gpui_kit::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Normal,
    Primary,
    Danger,
    DangerPrimary,
}

/// The original launchers' frame around `content`: an outer border and an
/// inner bevel, each drawn as nested 1px rings so any width stays exact.
pub fn framed(p: &Palette, content: Div) -> Div {
    let mut el = content;
    for _ in 0..p.frame_bevel as usize {
        el = div().size_full().border_1().border_color(p.bevel).child(el);
    }
    for _ in 0..p.frame_border as usize {
        el = div().size_full().border_1().border_color(p.border).child(el);
    }
    el
}

/// The window every menu entry opens, right of the menu.
pub fn window_frame(p: &Palette, id: &'static str, content: Div) -> AnyElement {
    let corner = || div().absolute().w(px(18.)).h(px(18.)).border_color(p.primary);
    div()
        .id(id)
        .absolute()
        .left(px(432.))
        .top(px(44.))
        .w(px(800.))
        .h(px(684.))
        .shadow_lg()
        .child(framed(p, content))
        .when(p.frame_corners, |el| {
            el.child(corner().left(px(-2.)).top(px(-2.)).border_t_2().border_l_2())
                .child(corner().right(px(-2.)).bottom(px(-2.)).border_b_2().border_r_2())
        })
        .into_any_element()
}

/// `part`: 0 to 1.
pub fn progress_bar(p: &Palette, part: f32) -> Div {
    div().h(px(22.)).p(px(3.)).border_1().border_color(p.foreground).child(div().h_full().w(relative(part.clamp(0.0, 1.0))).bg(p.bar))
}

fn tone(check: &DiscCheck, p: &Palette) -> Hsla {
    match check.status {
        Status::Ok => p.success,
        Status::None | Status::Unread => p.muted,
        Status::WrongGame | Status::NeedsPatch | Status::OtherRelease => p.warning,
        _ => p.danger,
    }
}

impl LauncherView {
    /// The line under a disc: what the check found, in the player's words.
    pub(super) fn disc_line(&self, check: &DiscCheck, slot: usize) -> String {
        let t = self.text();
        if let Some(line) = self.disc_patch_line(check, slot) {
            return line;
        }
        match check.status {
            Status::NeedsPatch | Status::OtherRelease => fill(t.disc_other_release, &[("serial", &check.serial)]),
            Status::Unread => t.disc_checking.into(),
            Status::None => t.disc_waiting.into(),
            Status::Missing => t.disc_missing.into(),
            Status::BadImage => fill(t.disc_bad, &[("detail", &check.detail)]),
            Status::WrongGame if check.disc > 0 => {
                fill(t.disc_other_slot, &[("n", &check.disc.to_string()), ("m", &(slot + 1).to_string())])
            }
            Status::WrongGame if !check.serial.is_empty() => fill(t.disc_other_game, &[("serial", &check.serial)]),
            Status::WrongGame => t.disc_not_game.into(),
            Status::Ok => {
                let line = if check.tracks == 1 { t.disc_ok_one } else { t.disc_ok_many };
                fill(line, &[("n", &check.tracks.to_string()), ("serial", &check.serial)]).trim_end_matches(" · ").to_owned()
            }
        }
    }

    pub(super) fn button(&self, p: &Palette, act: Act, label: impl Into<SharedString>, kind: Kind, cx: &mut Context<Self>) -> Stateful<Div> {
        let focused = self.focused_act() == Some(act);
        let (bg, ink, line) = match kind {
            Kind::Normal => (p.surface, p.foreground, p.border),
            Kind::Primary => (p.primary, p.on_primary, p.primary),
            Kind::Danger => (p.surface, p.danger, p.danger),
            Kind::DangerPrimary => (p.danger, p.on_primary, p.danger),
        };
        div()
            .id(act.id())
            .relative()
            .h(px(44.))
            .min_w(px(120.))
            .px(px(22.))
            .flex()
            .items_center()
            .justify_center()
            .bg(bg)
            .text_color(ink)
            .border_1()
            .border_color(line)
            .cursor_pointer()
            .when(focused, |el| {
                el.child(div().absolute().top(px(-4.)).left(px(-4.)).right(px(-4.)).bottom(px(-4.)).border_2().border_color(p.foreground))
            })
            .on_mouse_move(cx.listener(move |view, _: &MouseMoveEvent, _, cx| {
                if view.focused_act() != Some(act) {
                    view.focus_act(act);
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                view.act(act, cx);
                cx.notify();
            }))
            .child(label.into())
    }

    /// A row whose value changes in place, as in Settings.
    pub(super) fn choice_row(&self, p: &Palette, act: Act, label: &'static str, value: SharedString, cx: &mut Context<Self>) -> Stateful<Div> {
        let focused = self.focused_act() == Some(act);
        let ink = if focused { p.selection_ink } else { p.foreground };
        let arrow = |glyph: &'static str| div().px(px(6.)).opacity(if focused { 1.0 } else { 0.45 }).child(glyph);
        div()
            .id(act.id())
            .relative()
            .min_h(px(44.))
            .pl(px(44.))
            .pr(px(14.))
            .flex()
            .items_center()
            .gap(px(16.))
            .text_color(ink)
            .when(focused, |el| el.bg(p.selection).child(div().absolute().inset_0().border_1().border_color(p.selection_line)))
            .on_mouse_move(cx.listener(move |view, _: &MouseMoveEvent, _, cx| {
                if view.focused_act() != Some(act) {
                    view.focus_act(act);
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                view.act(act, cx);
                cx.notify();
            }))
            .child(div().flex_1().child(label))
            .child(
                div()
                    .min_w(px(260.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(arrow("<"))
                    .child(div().flex_1().flex().justify_center().child(value))
                    .child(arrow(">")),
            )
    }

    /// Window title, an optional line beside it, the body and the buttons.
    pub(super) fn window_content(&self, p: &Palette, scale: f32, title: SharedString, side: Option<SharedString>, body: Div, buttons: Vec<Stateful<Div>>) -> Div {
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(p.surface)
            .text_color(p.foreground)
            .text_size(pixel_size(17., scale))
            .child(
                div()
                    .pt(px(26.))
                    .px(px(40.))
                    .flex()
                    .items_baseline()
                    .justify_between()
                    .child(div().font_family(p.display_family.clone()).text_size(pixel_size(32., scale)).child(title))
                    .children(side.map(|s| div().text_color(p.muted).child(s))),
            )
            .child(div().flex_1().min_h_0().overflow_hidden().pt(px(22.)).px(px(40.)).pb(px(20.)).child(body))
            .child(div().px(px(40.)).pb(px(26.)).flex().justify_end().gap(px(16.)).children(buttons))
    }

    pub(super) fn h2(&self, p: &Palette, scale: f32, text: impl Into<SharedString>) -> Div {
        div().font_family(p.display_family.clone()).text_size(pixel_size(20., scale)).mb(px(10.)).child(text.into())
    }

    pub(super) fn render_setup(&self, p: &Palette, scale: f32, cx: &mut Context<Self>) -> AnyElement {
        let t = self.text();
        let steps = self.steps();
        let here = self.flow.step.min(steps.len() - 1);
        let disc_count = self.flow.player.discs.len();
        let name = |s: Step| match s {
            Step::Disc if disc_count > 1 => t.step_discs,
            Step::Disc => t.step_disc,
            Step::Language => t.step_language,
            Step::Achievements => t.achievements,
            Step::Steam => "Steam",
            Step::Mods => t.mods,
            Step::Backup => t.step_backup,
            Step::Install => t.install,
        };
        let bar = div().flex().gap(px(8.)).mb(px(26.)).children(steps.iter().enumerate().map(|(i, &s)| {
            let (bg, ink) = if i == here { (p.primary, p.on_primary) } else if i < here { (p.surface, p.foreground) } else { (p.surface, p.muted) };
            div().px(px(14.)).py(px(4.)).border_1().border_color(p.border).bg(bg).text_color(ink).child(name(s))
        }));
        let side = fill(t.step_of, &[("n", &(here + 1).to_string()), ("m", &steps.len().to_string())]);
        let back_label = if here == 0 { t.cancel } else { t.back };

        let (body, buttons) = match steps[here] {
            Step::Disc => {
                let discs = self.flow.player.discs.iter().enumerate().map(|(slot, d)| {
                    let path = Some(d.cue.display().to_string()).filter(|s| !s.is_empty());
                    let row = self.file_row(p, Act::Disc(slot), self.disc_label(slot), path, t.no_disc, move |view, f, cx| view.disc_chosen(slot, f, cx), cx);
                    let tone = if self.disc.checking.contains(&slot) { p.muted } else { tone(&d.check, p) };
                    let patch = (d.check.status == Status::NeedsPatch && !self.disc.checking.contains(&slot)).then(|| {
                        let chosen = self.disc.patch.as_ref().filter(|c| c.0 == slot);
                        let path = chosen.map(|c| c.1.display().to_string());
                        let file = self.disc_patch(slot).map_or(String::new(), |p| p.file.clone());
                        let (line, ink) = match chosen {
                            Some((_, _, false)) => (fill(t.patch_wrong, &[("file", &file)]), p.danger),
                            _ => (t.patch_lead.to_owned(), p.muted),
                        };
                        div()
                            .mt(px(14.))
                            .child(self.file_row(p, Act::Patch(slot), t.patch_label.into(), path, t.no_patch, move |view, f, cx| view.patch_chosen(slot, f, cx), cx))
                            .child(div().mt(px(8.)).ml(px(104.)).text_color(ink).child(line))
                    });
                    div().mb(px(18.)).child(row).child(div().mt(px(8.)).ml(px(104.)).text_color(tone).child(self.disc_line(&d.check, slot))).children(patch)
                });
                let body = div()
                    .child(bar)
                    .child(self.h2(p, scale, t.disc_h2))
                    .child(div().mb(px(22.)).child(t.disc_lead))
                    .children(discs)
                    .when(disc_count > 1, |el| el.child(div().text_color(p.muted).child(t.disc_later)))
                    .child(div().mt(px(6.)).text_color(p.muted).child(t.disc_change_later));
                let mut buttons = vec![self.button(p, Act::Back, back_label, Kind::Normal, cx)];
                if self.flow.player.disc_ok() {
                    buttons.push(self.button(p, Act::Next, t.continue_, Kind::Primary, cx));
                } else {
                    buttons.push(
                        div()
                            .id("next-off")
                            .h(px(44.))
                            .min_w(px(120.))
                            .px(px(22.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(p.primary)
                            .text_color(p.on_primary)
                            .opacity(0.4)
                            .child(t.continue_),
                    );
                }
                (body, buttons)
            }
            Step::Language => {
                let game_lang = self.game.game_language.as_ref().map(|l| {
                    let value = SharedString::from(l.values[self.game_language()].label.clone());
                    self.choice_row(p, Act::GameLang, t.game_language, value, cx)
                });
                let launcher_value: SharedString = match self.lang_choice {
                    super::LangChoice::System => t.system.into(),
                    super::LangChoice::Fixed(super::text::Lang::En) => "English".into(),
                    super::LangChoice::Fixed(super::text::Lang::Pt) => "Português".into(),
                };
                let body = div()
                    .child(bar)
                    .child(self.h2(p, scale, t.language_h2))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .children(game_lang)
                            .child(self.choice_row(p, Act::LauncherLang, t.launcher_language, launcher_value, cx)),
                    )
                    .child(div().mt(px(14.)).ml(px(44.)).text_color(p.muted).child(t.language_later));
                (body, vec![self.button(p, Act::Back, back_label, Kind::Normal, cx), self.button(p, Act::Next, t.continue_, Kind::Primary, cx)])
            }
            Step::Achievements => {
                let body = div().child(bar).child(self.h2(p, scale, "RetroAchievements")).child(self.achievements_step(p, cx));
                let next = if self.ra.signed_in() { t.continue_ } else { t.skip };
                (body, vec![self.button(p, Act::Back, back_label, Kind::Normal, cx), self.button(p, Act::Next, next, Kind::Primary, cx)])
            }
            Step::Mods => {
                let body = div().size_full().flex().flex_col().child(bar).child(self.h2(p, scale, t.mods)).child(self.setup_mods_body(p, scale, cx));
                let buttons = vec![self.button(p, Act::Back, back_label, Kind::Normal, cx), self.button(p, Act::Next, t.continue_, Kind::Primary, cx)];
                (body, buttons)
            }
            Step::Backup => {
                let body = div().size_full().flex().flex_col().child(bar).child(self.h2(p, scale, t.setup_backup_h)).child(self.setup_backup_body(p, scale, cx));
                let buttons = vec![self.button(p, Act::Back, back_label, Kind::Normal, cx), self.button(p, Act::Next, t.continue_, Kind::Primary, cx)];
                (body, buttons)
            }
            Step::Steam => {
                let body = div()
                    .child(bar)
                    .child(self.h2(p, scale, t.steam_add))
                    .child(div().mb(px(12.)).child(fill(t.steam_step_lead, &[("name", &self.game.game.name)])))
                    .child(self.steam_body(p, scale, true, cx));
                let next = if self.steam_added() { t.continue_ } else { t.skip };
                let buttons = vec![
                    self.button(p, Act::Back, back_label, Kind::Normal, cx),
                    self.button(p, Act::SteamAdd, self.steam_add_label(), Kind::Normal, cx),
                    self.button(p, Act::Next, next, Kind::Primary, cx),
                ];
                (body, buttons)
            }
            Step::Install => {
                let i = &self.flow.install;
                let body = div().child(bar);
                match &i.phase {
                    Phase::Ready => (
                        body.child(self.h2(p, scale, t.install)).child(t.install_lead),
                        vec![self.button(p, Act::Back, back_label, Kind::Normal, cx), self.button(p, Act::Install, t.install, Kind::Primary, cx)],
                    ),
                    Phase::Run => {
                        let progress = progress_bar(p, i.percent / 100.);
                        let status = div()
                            .mt(px(10.))
                            .flex()
                            .justify_between()
                            .gap(px(16.))
                            .child(div().flex_1().min_w_0().truncate().child(kit_text(&i.status, self.lang())))
                            .child(format!("{:.0}%", i.percent));
                        let log = i.details.then(|| {
                            div()
                                .mt(px(16.))
                                .p(px(10.))
                                .bg(p.field)
                                .border_1()
                                .border_color(p.border)
                                .overflow_hidden()
                                .flex()
                                .flex_col()
                                .justify_end()
                                .text_color(p.muted)
                                // the box grows with its lines; ten fit under the bar at any of the fonts
                                .children(i.log.iter().rev().take(10).rev().map(|l| div().whitespace_nowrap().child(l.clone())))
                        });
                        let details = if i.details { t.hide_details } else { t.show_details };
                        (
                            body.child(self.h2(p, scale, t.install_run_h2)).child(progress).child(status).children(log),
                            vec![self.button(p, Act::Details, details, Kind::Normal, cx), self.button(p, Act::CancelInstall, t.cancel, Kind::Normal, cx)],
                        )
                    }
                    Phase::Fail(why) => (
                        body.child(self.h2(p, scale, t.install_fail_h2))
                            .child(div().text_color(p.danger).child(kit_text(why, self.lang())))
                            .child(div().mt(px(10.)).child(t.install_untouched)),
                        vec![self.button(p, Act::OpenLog, t.open_log, Kind::Normal, cx), self.button(p, Act::Retry, t.try_again, Kind::Primary, cx)],
                    ),
                    Phase::Done(minutes) => (
                        body.child(self.h2(p, scale, t.install_done_h2)).child(fill(t.install_done_lead, &[("n", &minutes.to_string())])),
                        vec![self.button(p, Act::Finish, t.continue_, Kind::Primary, cx)],
                    ),
                }
            }
        };
        window_frame(p, "setup-window", self.window_content(p, scale, t.install.into(), Some(side.into()), body, buttons))
    }

    pub(super) fn render_more(&self, p: &Palette, scale: f32, cx: &mut Context<Self>) -> AnyElement {
        let t = self.text();
        let size = self.flow.installed_size.map_or_else(|| "…".to_string(), |b| size_text(b, self.lang()));
        let uninstall = self.can_uninstall().then(|| {
            div()
                .mb(px(34.))
                .flex()
                .items_center()
                .gap(px(20.))
                .child(self.button(p, Act::Uninstall, t.uninstall_button, Kind::Danger, cx))
                .child(div().flex_1().text_color(p.muted).child(fill(t.uninstall_note, &[("size", &size)])))
        });
        let about = fill(t.about_line, &[("name", &self.game.game.name), ("ver", super::flow::version())]);
        let in_steam = if self.steam_added() { fill(t.steam_more_in, &[("name", &self.game.game.name)]) } else { t.steam_more_out.to_owned() };
        let steam = div()
            .mb(px(34.))
            .flex()
            .items_center()
            .gap(px(20.))
            .child(self.button(p, Act::SteamOpen, t.steam_menu, Kind::Normal, cx))
            .child(div().flex_1().text_color(p.muted).child(in_steam));
        let body = div().child(steam).children(uninstall).child(self.h2(p, scale, t.about)).child(about);
        let title = t.more.trim_end_matches('…').to_owned();
        window_frame(p, "more-window", self.window_content(p, scale, title.into(), None, body, vec![]))
    }

    /// The open dialog over a dark veil that keeps the mouse off what is below.
    pub(super) fn render_modal(&self, p: &Palette, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let t = self.text();
        let modal = self.flow.modal.as_ref()?;
        // the release notes need more room
        let width = if matches!(modal, Modal::Update) { 640. } else { 560. };
        let (title, text, extra, buttons): (SharedString, SharedString, Option<Stateful<Div>>, Vec<Stateful<Div>>) = match modal {
            Modal::Update => self.update_dialog(p, cx),
            Modal::Message { title, text } => ((*title).into(), text.clone(), None, vec![self.button(p, Act::MessageOk, t.ok, Kind::Primary, cx)]),
            Modal::Login => (t.login_title.into(), t.login_lead.into(), Some(self.login_body(p, cx)), self.login_buttons(p, cx)),
            Modal::Uncensored => (
                t.unc_title.into(),
                self.uncensored_text(),
                None,
                vec![self.button(p, Act::UncCancel, t.cancel, Kind::Normal, cx), self.button(p, Act::UncGo, t.unc_go, Kind::Primary, cx)],
            ),
            Modal::Restore => (
                t.restore_ask_title.into(),
                self.restore_text(),
                None,
                vec![self.button(p, Act::RestoreCancel, t.cancel, Kind::Normal, cx), self.button(p, Act::RestoreGo, t.restore_go, Kind::Primary, cx)],
            ),
            Modal::Building => {
                let (text, extra) = self.building_body(p);
                (t.build_title.into(), text, extra, vec![self.button(p, Act::BuildStop, t.build_stop, Kind::Normal, cx)])
            }
            Modal::Mounting => {
                let (text, extra) = self.mounting_body(p);
                (t.mount_title.into(), text, extra, vec![self.button(p, Act::MountStop, t.build_stop, Kind::Normal, cx)])
            }
            &Modal::KeyClash { tab, other, sc, mods, takes, .. } => {
                let row = self.settings_control_label(tab, other);
                let text = fill(t.key_clash_text, &[("key", &self.key_text(sc, mods)), ("row", &row)]);
                (
                    t.key_clash_title.into(),
                    text.into(),
                    None,
                    vec![
                        self.button(p, Act::ClashCancel, t.cancel, Kind::Normal, cx),
                        self.button(p, Act::ClashBoth, if takes { t.key_move } else { t.key_both }, Kind::Normal, cx),
                        self.button(p, Act::ClashSwap, t.key_swap, Kind::Primary, cx),
                    ],
                )
            }
            Modal::Uninstall { delete_all } => {
                let pl = &self.flow.player;
                let size = self.flow.installed_size.map_or_else(|| "…".to_string(), |b| size_text(b, self.lang()));
                let text = if pl.files_own_dir() {
                    fill(t.uninstall_text, &[("size", &size), ("dir", &pl.udir.display().to_string())])
                } else {
                    fill(t.uninstall_text_here, &[("size", &size)])
                };
                let own = pl.files_own_dir();
                let focused = self.focused_act() == Some(Act::DeleteAll);
                let check = div()
                    .id(Act::DeleteAll.id())
                    .relative()
                    .mt(px(18.))
                    .min_h(px(44.))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .when(!own, |el| el.opacity(0.4))
                    .when(focused, |el| el.bg(p.selection).text_color(p.selection_ink).child(div().absolute().inset_0().border_1().border_color(p.selection_line)))
                    .child(
                        div()
                            .size(px(18.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .border_1()
                            .border_color(p.foreground)
                            .bg(p.field)
                            .when(*delete_all, |el| el.child(div().size(px(10.)).bg(p.primary))),
                    )
                    .child(t.delete_all)
                    .when(own, |el| {
                        el.cursor_pointer()
                            .on_mouse_move(cx.listener(|view, _: &MouseMoveEvent, _, cx| {
                                if view.focused_act() != Some(Act::DeleteAll) {
                                    view.focus_act(Act::DeleteAll);
                                    cx.notify();
                                }
                            }))
                            .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
                                view.act(Act::DeleteAll, cx);
                                cx.notify();
                            }))
                    });
                let title = fill(t.uninstall_title, &[("name", &self.game.game.name)]);
                let go = if *delete_all { Kind::DangerPrimary } else { Kind::Danger };
                (
                    title.into(),
                    text.into(),
                    Some(check),
                    vec![self.button(p, Act::UninstallCancel, t.cancel, Kind::Normal, cx), self.button(p, Act::UninstallGo, t.uninstall, go, cx)],
                )
            }
        };
        let dialog = div()
            .flex()
            .flex_col()
            .bg(p.surface)
            .text_color(p.foreground)
            .text_size(pixel_size(17., scale))
            .pt(px(28.))
            .px(px(36.))
            .pb(px(30.))
            .child(div().font_family(p.display_family.clone()).text_size(pixel_size(26., scale)).mb(px(14.)).child(title))
            .child(text)
            .children(extra)
            .child(div().mt(px(26.)).flex().justify_end().gap(px(16.)).children(buttons));
        Some(
            div()
                .id("veil")
                .absolute()
                .inset_0()
                .occlude()
                .bg(with_alpha(black(), 0.6))
                .flex()
                .items_center()
                .justify_center()
                .child(div().w(px(width)).shadow_lg().child(framed(p, dialog)))
                .into_any_element(),
        )
    }

    /// Covers everything while the game starts.
    pub(super) fn render_launching(&self, p: &Palette, scale: f32) -> AnyElement {
        let t = self.text();
        div()
            .id("launching")
            .absolute()
            .inset_0()
            .occlude()
            .bg(with_alpha(p.title_bg, 0.94))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(14.))
            .child(
                div()
                    .font_family(p.display_family.clone())
                    .text_size(pixel_size(32., scale))
                    .text_color(p.title_fg)
                    .child(fill(t.opening, &[("name", &self.game.game.name)])),
            )
            .child(div().text_color(p.title_muted).child(t.opening_note))
            .into_any_element()
    }

    pub(super) fn render_toast(&self, p: &Palette) -> Option<AnyElement> {
        let text = self.flow.toast.clone()?;
        // with a window open (x 432..1232 down to y 728), under the menu on its
        // left, clear of the window's buttons
        let windowed = self.screen != Screen::Title;
        Some(
            div()
                .absolute()
                .bottom(px(76.))
                .map(|el| if windowed { el.left(px(64.)).max_w(px(340.)) } else { el.right(px(48.)).max_w(px(560.)) })
                .px(px(18.))
                .py(px(12.))
                .bg(p.surface)
                .text_color(p.foreground)
                .border_t_2()
                .border_color(p.primary)
                .shadow_lg()
                .child(text)
                .into_any_element(),
        )
    }

    /// Bottom right of the title screen: installed or not, and the disc.
    pub(super) fn render_state(&self, p: &Palette) -> Option<AnyElement> {
        if self.screen != Screen::Title {
            return None;
        }
        let t = self.text();
        let pl = &self.flow.player;
        let line = |text: String, hi: bool| div().text_color(if hi { p.title_fg } else { p.title_muted }).child(text);
        let mut lines = if !pl.setup_done() || pl.needs_install(&self.game) {
            vec![line(t.not_installed.into(), true), line(t.needs_disc.into(), false), line(t.takes_minutes.into(), false)]
        } else {
            let serials: Vec<&str> = pl.discs.iter().filter(|d| d.check.status == Status::Ok).map(|d| d.check.serial.as_str()).filter(|s| !s.is_empty()).collect();
            let disc = if !pl.disc_ok() {
                t.disc_not_found.into()
            } else if serials.is_empty() {
                t.disc_checked_plain.into()
            } else {
                let and = if self.lang() == super::text::Lang::Pt { " e " } else { " and " };
                fill(t.disc_checked, &[("serial", &serials.join(and))])
            };
            vec![line(fill(t.installed_version, &[("v", super::flow::version())]), true), line(disc, false)]
        };
        if let Some(r) = &self.upd.release {
            lines.push(line(fill(t.update_out, &[("v", crate::update::short_version(&r.version))]), true));
        }
        Some(
            div()
                .absolute()
                .right(px(48.))
                .bottom(px(92.))
                .w(px(380.))
                .px(px(20.))
                .py(px(16.))
                .bg(with_alpha(p.title_bg, 0.9))
                .border_t_2()
                .border_color(p.title_accent)
                .flex()
                .flex_col()
                .gap(px(4.))
                .children(lines)
                .into_any_element(),
        )
    }
}

/// Where a scrolling box is, when its content is longer than it: drawn at paint
/// time, after the content's layout, so it always matches what is on screen.
/// Laid over the box (absolute), in its right 12 px, clear of a focus line.
pub(super) fn scrollbar(s: &ScrollHandle, p: &Palette) -> impl IntoElement {
    let s = s.clone();
    let (track, thumb) = (p.border, p.muted);
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let (max, view) = (s.max_offset().y, s.bounds().size.height);
            if max <= px(1.) || view <= px(0.) {
                return;
            }
            let x = bounds.right() - px(12.);
            let h = bounds.size.height - px(12.);
            let thumb_h = (h * (view / (view + max))).max(px(30.));
            let top = (h - thumb_h) * (-s.offset().y / max).clamp(0., 1.);
            let y = bounds.top() + px(6.);
            window.paint_quad(gpui_kit::fill(Bounds::new(point(x, y), size(px(4.), h)), track));
            window.paint_quad(gpui_kit::fill(Bounds::new(point(x, y + top), size(px(4.), thumb_h)), thumb));
        },
    )
    .absolute()
    .inset_0()
}
