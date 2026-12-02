//! RetroAchievements in the launcher: the Achievements window (the list and
//! its filter, achievements on or off, the game's page, signing out), the
//! sign-in dialog and the setup's Achievements step. The account lives in
//! retroachievements.ini, which the game reads; the points in the launcher's
//! ini [account], as the old launchers kept them. Also the text fields those
//! use (and Steam's name and key): a field takes the keyboard while it has focus.

use super::flow::{Act, Modal};
use super::panels::{Kind, progress_bar, window_frame};
use super::text::{Lang, fill, ra_error_text};
use super::theme::{Palette, pixel_size};
use super::{LauncherView, Screen};
use crate::files;
use crate::ra::{self, Achievement};
use gpui_kit::base::input::{Input, InputState};
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Field {
    RaUser,
    RaPass,
    SteamName,
    SgdbKey,
}

pub struct Fields {
    ra_user: Entity<InputState>,
    ra_pass: Entity<InputState>,
    steam_name: Entity<InputState>,
    sgdb_key: Entity<InputState>,
    /// Changes that need the window, done at the next frame.
    pending: Vec<(Field, String)>,
}

impl Fields {
    pub fn new(window: &mut Window, cx: &mut Context<LauncherView>) -> Fields {
        Fields {
            ra_user: cx.new(|cx| InputState::new(window, cx)),
            ra_pass: cx.new(|cx| InputState::new(window, cx).masked(true)),
            steam_name: cx.new(|cx| InputState::new(window, cx)),
            sgdb_key: cx.new(|cx| InputState::new(window, cx)),
            pending: Vec::new(),
        }
    }

    pub fn get(&self, f: Field) -> &Entity<InputState> {
        match f {
            Field::RaUser => &self.ra_user,
            Field::RaPass => &self.ra_pass,
            Field::SteamName => &self.steam_name,
            Field::SgdbKey => &self.sgdb_key,
        }
    }

    pub fn value(&self, f: Field, cx: &App) -> String {
        self.get(f).read(cx).value().trim().to_owned()
    }

    pub fn set(&mut self, f: Field, value: impl Into<String>) {
        self.pending.push((f, value.into()));
    }
}

#[derive(Default)]
pub struct RaState {
    pub user: String,
    token: String,
    pub enabled: bool,
    score: i64,
    pub set: Option<ra::Set>,
    pub loading: bool,
    pub error: Option<String>,
    pub filter: usize,
    /// None: still coming, or the site had none.
    badges: HashMap<String, Option<Arc<RenderImage>>>,
    pub login_busy: bool,
    pub login_error: Option<String>,
    scroll: ScrollHandle,
}

impl RaState {
    pub fn signed_in(&self) -> bool {
        !self.token.is_empty()
    }
}

/// The filter's tests: all, unlocked, locked, missable (and still locked).
fn passes(a: &Achievement, filter: usize) -> bool {
    match filter {
        1 => a.unlocked,
        2 => !a.unlocked,
        3 => a.kind == ra::Kind::Missable && !a.unlocked,
        _ => true,
    }
}

impl LauncherView {
    pub(super) fn ra_game(&self) -> Option<u32> {
        self.game.achievements.as_ref().map(|a| a.ra_game_id).filter(|&id| id != 0)
    }

    pub(super) fn agent_name(&self) -> String {
        crate::update::agent_name(&self.game, super::flow::version())
    }

    fn ra_cache(&self) -> std::path::PathBuf {
        self.flow.player.udir.join("launcher_cache")
    }

    /// The account from retroachievements.ini (the game may have changed it).
    pub(super) fn ra_load(&mut self) {
        let p = &self.flow.player;
        let ini = files::ra_load(&p.udir, &self.game).unwrap_or_else(|_| files::ini::Ini::parse(""));
        let r = &mut self.ra;
        r.user = files::ra_get(&ini, "user").to_owned();
        let token = files::ra_get(&ini, "token").to_owned();
        if token != r.token {
            r.set = None;
            r.error = None;
        }
        r.token = token;
        r.enabled = files::ra_enabled(&ini);
        r.score = p.ini.get("account", "score").map_or(0, files::ini::atoi) + p.ini.get("account", "softcore_score").map_or(0, files::ini::atoi);
    }

    /// user, token and enabled into retroachievements.ini; the rest of it stays.
    fn ra_save(&mut self, cx: &mut Context<Self>) {
        if self.flow.player.dry_run {
            return;
        }
        let dir = self.flow.player.udir.clone();
        // a file that cannot be read is never written over
        let Ok(mut ini) = files::ra_load(&dir, &self.game) else {
            return self.show_toast(self.text().save_failed, cx);
        };
        ini.set("", "user", &self.ra.user);
        ini.set("", "token", &self.ra.token);
        files::ra_set_enabled(&mut ini, self.ra.enabled);
        if files::ra_save(&dir, &ini).is_err() {
            self.show_toast(self.text().save_failed, cx);
        }
    }

    pub(super) fn open_achievements(&mut self, cx: &mut Context<Self>) {
        self.screen = Screen::Achievements;
        self.flow.act_focus = 0;
        self.ra_load();
        self.mods_look();
        if self.ra.signed_in() && self.ra.set.is_none() {
            self.ra_refresh(cx);
        }
    }

    pub(super) fn ra_refresh(&mut self, cx: &mut Context<Self>) {
        let Some(game_id) = self.ra_game() else { return };
        if self.ra.loading || !self.ra.signed_in() || self.flow.player.dry_run {
            return;
        }
        self.ra.loading = true;
        self.ra.error = None;
        let (agent, user, token, cache) = (self.agent_name(), self.ra.user.clone(), self.ra.token.clone(), self.ra_cache());
        cx.spawn(async move |this, cx| {
            let got = cx.background_spawn(async move { ra::fetch(&agent, game_id, &user, &token, &cache) }).await;
            let _ = this.update(cx, |view, cx| {
                view.ra.loading = false;
                match got {
                    Ok(set) => {
                        view.ra.set = Some(set);
                        view.ra_badges(cx);
                    }
                    Err(e) => view.ra.error = Some(ra_error_text(&e, view.text())),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The badges one by one, from the cache or the site: the list is there before them.
    fn ra_badges(&mut self, cx: &mut Context<Self>) {
        let Some(set) = &self.ra.set else { return };
        let todo: Vec<String> = set.list.iter().map(Achievement::badge_file).filter(|f| !self.ra.badges.contains_key(f)).collect();
        for f in &todo {
            self.ra.badges.insert(f.clone(), None);
        }
        let (agent, cache) = (self.agent_name(), self.ra_cache());
        cx.spawn(async move |this, cx| {
            for file in todo {
                let (agent, cache, name) = (agent.clone(), cache.clone(), file.clone());
                let image = cx
                    .background_spawn(async move { image::load_from_memory(&ra::badge(&agent, &name, &cache)?).ok().map(|i| super::to_render_image(i.into_rgba8())) })
                    .await;
                let alive = this.update(cx, |view, cx| {
                    view.ra.badges.insert(file, image);
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// The list under the filter, as indexes into the set.
    fn ra_shown(&self) -> Vec<usize> {
        let Some(set) = &self.ra.set else { return Vec::new() };
        set.list.iter().enumerate().filter(|(_, a)| passes(a, self.ra.filter)).map(|(i, _)| i).collect()
    }

    pub(super) fn achievements_acts(&self) -> Vec<Act> {
        if !self.ra.signed_in() {
            // on or off also before signing in, as in the old launcher
            return vec![Act::RaOn, Act::RaSignIn, Act::RaGamePage];
        }
        let mut acts = vec![Act::RaOn];
        if self.ra.set.is_some() {
            acts.push(Act::RaFilter);
            acts.extend(self.ra_shown().into_iter().map(Act::RaItem));
        } else if self.ra.error.is_some() {
            acts.push(Act::RaRetry);
        }
        acts.extend([Act::RaGamePage, Act::RaSignOut]);
        acts
    }

    pub(super) fn login_acts(&self) -> Vec<Act> {
        vec![Act::Field(Field::RaUser), Act::Field(Field::RaPass), Act::CreateAccount, Act::LoginCancel, Act::LoginGo]
    }

    /// Left and Right on the window's rows.
    pub(super) fn achievements_change(&mut self, act: Act, step: isize, cx: &mut Context<Self>) {
        match act {
            Act::RaOn => {
                self.ra.enabled = !self.ra.enabled;
                self.ra_save(cx);
            }
            Act::RaFilter => {
                self.ra.filter = (self.ra.filter as isize + step).rem_euclid(4) as usize;
                self.ra.scroll.set_offset(point(px(0.), px(0.)));
            }
            _ => {}
        }
    }

    pub(super) fn achievements_act(&mut self, act: Act, cx: &mut Context<Self>) {
        let game_id = self.ra_game().unwrap_or(0);
        match act {
            Act::RaSignIn => self.open_login(),
            Act::RaOn | Act::RaFilter => self.achievements_change(act, 1, cx),
            Act::RaItem(i) => {
                if let Some(a) = self.ra.set.as_ref().and_then(|s| s.list.get(i)) {
                    cx.open_url(&ra::achievement_page(a.id));
                }
            }
            Act::RaRetry => self.ra_refresh(cx),
            Act::RaGamePage => cx.open_url(&ra::game_page(game_id)),
            Act::RaSignOut => {
                self.ra.token.clear();
                self.ra.score = 0;
                self.ra.set = None;
                self.ra.error = None;
                self.ra_save(cx);
                let p = &mut self.flow.player;
                p.ini.set("account", "score", "0");
                p.ini.set("account", "softcore_score", "0");
                p.save(&self.game);
                self.flow.act_focus = 0;
                self.show_toast(self.text().ra_signed_out, cx);
            }
            Act::CreateAccount => cx.open_url(ra::CREATE_ACCOUNT),
            Act::LoginCancel => {
                self.flow.modal = None;
                self.fields.set(Field::RaPass, "");
                self.focus_act(Act::RaSignIn);
            }
            Act::LoginGo => self.login_go(cx),
            _ => {}
        }
    }

    fn open_login(&mut self) {
        self.ra.login_error = None;
        self.fields.set(Field::RaUser, self.ra.user.clone());
        self.flow.modal = Some(Modal::Login);
        self.focus_act(Act::Field(if self.ra.user.is_empty() { Field::RaUser } else { Field::RaPass }));
    }

    /// The password goes to the site once; only the user and the token stay.
    pub(super) fn login_go(&mut self, cx: &mut Context<Self>) {
        let t = self.text();
        if self.ra.login_busy {
            return;
        }
        let (user, pass) = (self.fields.value(Field::RaUser, cx), self.fields.get(Field::RaPass).read(cx).value().to_string());
        if user.is_empty() || pass.is_empty() {
            self.ra.login_error = Some(t.login_type_both.into());
            return;
        }
        if self.flow.player.dry_run {
            self.ra.login_error = Some(t.login_test.into());
            return;
        }
        self.ra.login_busy = true;
        self.ra.login_error = None;
        let agent = self.agent_name();
        cx.spawn(async move |this, cx| {
            let got = cx.background_spawn(async move { ra::login(&agent, &user, &pass) }).await;
            let _ = this.update(cx, |view, cx| {
                view.ra.login_busy = false;
                match got {
                    Ok(login) => view.signed_in(login, cx),
                    Err(e) => view.ra.login_error = Some(ra_error_text(&e, view.text())),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn signed_in(&mut self, login: ra::Login, cx: &mut Context<Self>) {
        self.fields.set(Field::RaPass, "");
        let r = &mut self.ra;
        r.user = login.user;
        r.token = login.token;
        r.enabled = true;
        r.score = login.score + login.softcore_score;
        r.set = None;
        r.error = None;
        self.ra_save(cx);
        let p = &mut self.flow.player;
        p.ini.set("account", "score", &login.score.to_string());
        p.ini.set("account", "softcore_score", &login.softcore_score.to_string());
        p.save(&self.game);
        let toast = fill(self.text().ra_signed_in, &[("user", &self.ra.user)]);
        self.show_toast(toast, cx);
        if matches!(self.flow.modal, Some(Modal::Login)) {
            self.flow.modal = None;
        }
        self.flow.act_focus = 0;
        if self.screen == Screen::Setup {
            self.focus_act(Act::Next);
        } else if self.screen == Screen::Achievements {
            self.ra_refresh(cx);
        }
    }

    /// The keyboard follows the focus: a field takes it while focused, the
    /// window has it back after. Done while drawing, where the window is.
    pub(super) fn sync_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for (f, value) in std::mem::take(&mut self.fields.pending) {
            self.fields.get(f).update(cx, |s, cx| s.set_value(value, window, cx));
        }
        match self.focused_act() {
            Some(Act::Field(f)) => {
                let input = self.fields.get(f).clone();
                if !input.read(cx).focus_handle(cx).is_focused(window) {
                    input.update(cx, |s, cx| s.focus(window, cx));
                }
            }
            _ if !self.focus.is_focused(window) && !self.capturing() => window.focus(&self.focus, cx),
            _ => {}
        }
        self.steam_watch(cx);
    }

    /// A field is taking the keyboard.
    pub(super) fn typing(&self) -> bool {
        matches!(self.focused_act(), Some(Act::Field(_)))
    }

    pub(super) fn text_field(&self, p: &Palette, f: Field, label: &'static str, label_w: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let act = Act::Field(f);
        let focused = self.focused_act() == Some(act);
        div()
            .id(act.id())
            .h(px(44.))
            .flex()
            .items_center()
            .gap(px(14.))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |view, _: &MouseDownEvent, _, cx| {
                    view.focus_act(act);
                    cx.notify();
                }),
            )
            .when(!label.is_empty(), |el| el.child(div().w(px(label_w)).flex_none().child(label)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .bg(p.field)
                    .relative()
                    .border_1()
                    .border_color(if focused { p.selection_line } else { p.border })
                    .text_color(p.foreground)
                    .cursor_text()
                    .child(div().w_full().child(Input::new(self.fields.get(f))))
                    // the buttons' focus ring
                    .when(focused, |el| {
                        el.child(div().absolute().top(px(-4.)).left(px(-4.)).right(px(-4.)).bottom(px(-4.)).border_2().border_color(p.foreground))
                    }),
            )
    }

    /// The link-like row under the sign-in fields.
    fn link_row(&self, p: &Palette, act: Act, label: &'static str, cx: &mut Context<Self>) -> Stateful<Div> {
        let focused = self.focused_act() == Some(act);
        div()
            .id(act.id())
            .relative()
            .mt(px(6.))
            .min_h(px(36.))
            .px(px(10.))
            .flex()
            .items_center()
            .text_color(if focused { p.selection_ink } else { p.primary })
            .underline()
            .cursor_pointer()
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
            .child(label)
    }

    /// The sign-in dialog's body: the two fields, the note, the link, the error.
    pub(super) fn login_body(&self, p: &Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = self.text();
        let w = if self.lang() == Lang::Pt { 80. } else { 100. };
        div()
            .id("login-body")
            .flex()
            .flex_col()
            .gap(px(10.))
            .mt(px(14.))
            .child(self.text_field(p, Field::RaUser, t.user_label, w, cx))
            .child(self.text_field(p, Field::RaPass, t.pass_label, w, cx))
            .child(div().mt(px(4.)).text_color(p.muted).child(t.login_note))
            .child(self.link_row(p, Act::CreateAccount, t.create_account, cx))
            .children(self.ra.login_error.clone().map(|e| div().text_color(p.danger).child(e)))
    }

    pub(super) fn login_buttons(&self, p: &Palette, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let t = self.text();
        let go = if self.ra.login_busy { t.signing_in } else { t.sign_in };
        vec![self.button(p, Act::LoginCancel, t.cancel, Kind::Normal, cx), self.button(p, Act::LoginGo, go, Kind::Primary, cx)]
    }

    fn ra_item(&self, p: &Palette, scale: f32, i: usize, a: &Achievement, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = self.text();
        let act = Act::RaItem(i);
        let focused = self.focused_act() == Some(act);
        let ink = if focused { p.selection_ink } else { p.foreground };
        let badge = self.ra.badges.get(&a.badge_file()).cloned().flatten();
        let tag = match a.kind {
            ra::Kind::Missable => Some((t.ra_missable, p.danger)),
            ra::Kind::Story => Some((t.ra_story, p.muted)),
            ra::Kind::Ending => Some((t.ra_ending, p.warning)),
            ra::Kind::Plain => None,
        };
        let (state, state_ink) = match (a.unlocked, a.hardcore) {
            (true, true) => (t.ra_unlocked_hc, p.success),
            (true, false) => (t.ra_unlocked, p.success),
            _ => (t.ra_locked, p.muted),
        };
        div()
            .id(act.id())
            .relative()
            .min_h(px(64.))
            .pl(px(8.))
            .pr(px(14.))
            .py(px(6.))
            .flex()
            .items_center()
            .gap(px(14.))
            .text_color(ink)
            .cursor_pointer()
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
            .child(
                div()
                    .size(px(48.))
                    .flex_none()
                    .border_1()
                    .border_color(p.border)
                    .bg(p.field)
                    .children(badge.map(|b| img(ImageSource::Render(b)).size_full())),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(div().truncate().child(a.title.clone()))
                    .child(div().text_size(pixel_size(15., scale)).text_color(if focused { ink } else { p.muted }).truncate().child(a.description.clone())),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .items_end()
                    .child(
                        div()
                            .flex()
                            .gap(px(8.))
                            .items_center()
                            .children(tag.map(|(label, c)| div().px(px(6.)).text_size(pixel_size(14., scale)).border_1().border_color(c).text_color(c).child(label)))
                            .child(fill(t.ra_pts, &[("n", &a.points.to_string())])),
                    )
                    .child(div().text_size(pixel_size(15., scale)).text_color(state_ink).child(state)),
            )
    }

    pub(super) fn render_achievements(&self, p: &Palette, scale: f32, cx: &mut Context<Self>) -> AnyElement {
        let t = self.text();
        let r = &self.ra;
        let mut side = None;
        let mut buttons = Vec::new();
        let on = self.choice_row(p, Act::RaOn, t.ra_on_row, if r.enabled { t.ra_on } else { t.ra_off }.into(), cx);
        let body = if !r.signed_in() {
            buttons.push(self.button(p, Act::RaGamePage, t.ra_game_page, Kind::Normal, cx));
            div()
                .child(div().mb(px(18.)).child(t.ra_lead_out))
                .child(div().mb(px(18.)).child(on))
                .child(div().flex().child(self.button(p, Act::RaSignIn, t.ra_sign_in_more, Kind::Primary, cx)))
                .child(div().mt(px(22.)).text_color(p.muted).child(t.ra_hardcore_note))
        } else {
            buttons.push(self.button(p, Act::RaGamePage, t.ra_game_page, Kind::Normal, cx));
            buttons.push(self.button(p, Act::RaSignOut, t.ra_sign_out, Kind::Normal, cx));
            let account = fill(t.ra_account, &[("user", &r.user), ("points", &r.score.to_string())]);
            let head = div().flex().flex_col().gap(px(2.)).child(on);
            match &r.set {
                None if r.loading || r.error.is_none() => div().child(div().mb(px(12.)).text_color(p.muted).child(account)).child(head).child(div().mt(px(18.)).ml(px(44.)).child(t.ra_loading)),
                None => {
                    let why = fill(t.ra_failed, &[("why", r.error.as_deref().unwrap_or_default())]);
                    div()
                        .child(div().mb(px(12.)).text_color(p.muted).child(account))
                        .child(head)
                        .child(div().mt(px(18.)).ml(px(44.)).text_color(p.danger).child(why))
                        .child(div().mt(px(14.)).ml(px(44.)).flex().child(self.button(p, Act::RaRetry, t.try_again, Kind::Normal, cx)))
                }
                Some(set) => {
                    let (got, all) = (set.unlocked(), set.list.len());
                    side = Some(SharedString::from(fill(t.ra_count, &[("n", &got.to_string()), ("m", &all.to_string())])));
                    let (pts, pts_all) = set.points();
                    let count = |f: usize| set.list.iter().filter(|a| passes(a, f)).count().to_string();
                    let names = [t.ra_all, t.ra_got, t.ra_left, t.ra_missables];
                    let filter = fill(names[r.filter], &[("n", &count(r.filter))]);
                    let meter = div()
                        .mb(px(12.))
                        .flex()
                        .items_center()
                        .gap(px(16.))
                        .child(div().w(px(220.)).flex_none().child(progress_bar(p, if all == 0 { 0. } else { got as f32 / all as f32 })))
                        .child(div().flex_1().min_w_0().truncate().text_color(p.muted).child(format!(
                            "{} · {}",
                            fill(t.ra_points, &[("n", &pts.to_string()), ("m", &pts_all.to_string())]),
                            account
                        )));
                    let shown = self.ra_shown();
                    let list = div()
                        .id("ra-list")
                        .size_full()
                        .overflow_y_scroll()
                        .track_scroll(&r.scroll)
                        .pr(px(18.))
                        .flex()
                        .flex_col()
                        .when(shown.is_empty(), |el| el.child(div().pl(px(44.)).pt(px(10.)).text_color(p.muted).child(t.ra_none)))
                        .children(shown.iter().map(|&i| self.ra_item(p, scale, i, &set.list[i], cx)));
                    div()
                        .size_full()
                        .flex()
                        .flex_col()
                        .child(meter)
                        .child(head.child(self.choice_row(p, Act::RaFilter, t.ra_show, filter.into(), cx)))
                        .when(set.offline.is_some(), |el| el.child(div().mt(px(6.)).ml(px(44.)).text_color(p.warning).child(t.ra_offline)))
                        .when(!r.enabled, |el| el.child(div().mt(px(6.)).ml(px(44.)).text_color(p.muted).child(t.ra_off_note)))
                        .child(div().mt(px(10.)).flex_1().min_h_0().relative().child(list).child(super::panels::scrollbar(&r.scroll, p)))
                        .child(div().mt(px(10.)).text_color(p.muted).child(t.ra_hardcore_note))
                }
            }
        };
        let body = match self.mods_ach_note() {
            // disc patches that make a disc RetroAchievements does not know
            Some(note) => div().size_full().flex().flex_col().child(div().mb(px(12.)).text_color(p.warning).child(note)).child(body.flex_1().min_h_0()),
            None => body.size_full(),
        };
        let content = self.window_content(p, scale, "RetroAchievements".into(), side, body, buttons);
        window_frame(p, "achievements-window", content)
    }

    /// Keeps the focused achievement in view as the focus moves.
    pub(super) fn ra_follow(&self) {
        if let Some(Act::RaItem(i)) = self.focused_act() {
            if let Some(k) = self.ra_shown().iter().position(|&x| x == i) {
                self.ra.scroll.scroll_to_item(k);
            }
        }
    }

    /// `--state` 20 to 23 for the photos, nothing sent: signed out, a made-up
    /// list, the sign-in dialog, the setup step.
    pub(super) fn show_achievements_state(&mut self, n: u32, cx: &mut Context<Self>) {
        if n == 23 {
            return self.open_setup(super::flow::Step::Achievements);
        }
        self.open_achievements(cx);
        if n == 21 {
            self.ra.user = "player".into();
            self.ra.token = "test".into();
            self.ra.enabled = true;
            self.ra.score = 1234;
            let a = |id, title: &str, description: &str, kind, points, unlocked, hardcore| Achievement {
                id,
                title: title.into(),
                description: description.into(),
                badge: String::new(),
                kind,
                points,
                unlocked,
                hardcore,
            };
            let list = vec![
                a(1, "First Steps", "Leave the first town.", ra::Kind::Story, 5, true, false),
                a(2, "Treasure Hunter", "Open every chest in the desert, including the one behind the waterfall that is easy to miss on the way.", ra::Kind::Missable, 10, false, false),
                a(3, "Dragon's Breath", "Learn a dragon form.", ra::Kind::Plain, 10, true, true),
                a(4, "Master Fisher", "Catch the legendary fish.", ra::Kind::Plain, 25, false, false),
                a(5, "The End", "See the ending.", ra::Kind::Ending, 50, false, false),
                a(6, "Long Way Home", "Walk back to the first town.", ra::Kind::Plain, 5, false, false),
                a(7, "Shopper", "Buy something in every shop.", ra::Kind::Missable, 10, true, false),
            ];
            self.ra.set = Some(ra::Set { title: "Test".into(), list, offline: None });
        } else if n == 22 {
            self.open_login();
        }
    }

    /// The setup's Achievements step: signing in right there, or later.
    pub(super) fn achievements_step(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let t = self.text();
        let body = div().child(div().mb(px(16.)).child(t.ach_step_lead));
        let body = if self.ra.signed_in() {
            body.child(div().ml(px(44.)).text_color(p.success).child(fill(t.ach_step_ok, &[("user", &self.ra.user)])))
        } else {
            let w = if self.lang() == Lang::Pt { 80. } else { 100. };
            body.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(self.text_field(p, Field::RaUser, t.user_label, w, cx))
                    .child(self.text_field(p, Field::RaPass, t.pass_label, w, cx))
                    .child(div().flex().child(self.button(p, Act::LoginGo, if self.ra.login_busy { t.signing_in } else { t.sign_in }, Kind::Normal, cx)))
                    .children(self.ra.login_error.clone().map(|e| div().text_color(p.danger).child(e))),
            )
        };
        body.child(div().mt(px(14.)).text_color(p.muted).child(t.ach_step_note))
    }
}
