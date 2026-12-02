//! Steam: the Steam window (More…, "Steam shortcut…") and the setup's Steam
//! step. The art comes from SteamGridDB with the player's own key; steam.rs
//! puts the shortcut and the art into Steam, closing Steam first when it is
//! open and opening it again after. [steam] in the launcher's ini keeps
//! added, appid, starts_game and the key, as the old launchers did.

use super::account::Field;
use super::flow::{Act, Modal, Step};
use super::panels::{Kind, window_frame};
use super::text::{fill, steam_error_text};
use super::theme::{Palette, pixel_size};
use super::{LauncherView, Screen};
use crate::files::ini::atoi;
use crate::steam::{self, Art, Image, Picture};
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

/// Each art kind's box (cover, wide, background, logo, icon), Steam's shapes made small.
const TILES: [(f32, f32); 5] = [(64., 96.), (156., 72.), (156., 50.), (104., 36.), (36., 36.)];
const TILE_AREA: f32 = 96.;
const TILE_MIN_W: f32 = 84.;

pub(super) enum Thumb {
    Loading,
    Failed,
    Ready(Arc<RenderImage>),
}

#[derive(Default)]
pub struct SteamState {
    /// --steam-root: a stand-in folder; Steam itself is then never closed or opened.
    pub root: Option<PathBuf>,
    /// Steam's folder and account, looked up when the window or the step opens.
    found: Option<Result<steam::Steam, steam::Error>>,
    running: bool,
    /// The name and the key went into the fields once.
    filled: bool,
    art: Option<Art>,
    /// The key the art was last looked up with, also after a failure: a key is tried once.
    art_key: String,
    art_busy: bool,
    art_error: Option<String>,
    pick: [usize; 5],
    thumbs: HashMap<String, Thumb>,
    /// The work under way: 0 art, 1 closing Steam, 2 adding, 3 opening Steam.
    phase: Option<usize>,
    /// Whether Steam is open is looked at again every two seconds while the window is up.
    polling: bool,
}

impl LauncherView {
    pub(super) fn steam_added(&self) -> bool {
        self.flow.player.ini.get("steam", "added").is_some_and(|v| atoi(v) != 0)
    }

    pub(super) fn steam_starts_game(&self) -> bool {
        self.flow.player.ini.get("steam", "starts_game").is_some_and(|v| atoi(v) != 0)
    }

    /// Opening from Steam shows the launcher, or starts the game (--play).
    pub(super) fn set_steam_starts_game(&mut self, on: bool) {
        let p = &mut self.flow.player;
        p.ini.set("steam", "starts_game", if on { "1" } else { "0" });
        p.save(&self.game);
    }

    /// SteamGridDB knows the game by the original's name.
    fn sgdb_search(&self) -> String {
        self.game.steam.as_ref().map_or_else(|| self.game.game.name.clone(), |s| s.sgdb_search.clone())
    }

    fn steam_here(&self) -> bool {
        matches!(self.screen, Screen::Steam | Screen::Art) || (self.screen == Screen::Setup && self.step() == Step::Steam)
    }

    /// SteamGridDB's pictures of one kind (steam::ART_KINDS), none before the key.
    pub(super) fn steam_list(&self, k: usize) -> &[Image] {
        self.steam.art.as_ref().map_or(&[], |a| &a.lists[k])
    }

    pub(super) fn steam_thumb(&self, url: &str) -> Option<&Thumb> {
        self.steam.thumbs.get(url)
    }

    pub(super) fn steam_art_missing(&self) -> bool {
        self.steam.art.is_none()
    }

    /// Under the key outside the Steam window: looking, why not, or what the key gives.
    pub(super) fn steam_art_note(&self) -> SharedString {
        let t = self.text();
        match (&self.steam.art_error, self.steam.art_busy) {
            (_, true) => t.art_looking.into(),
            (Some(e), _) => e.clone().into(),
            _ => t.art_key_note.into(),
        }
    }

    fn steam_look(&mut self) {
        let root = self.steam.root.clone();
        self.steam.found = Some(steam::find(root.as_deref()));
        self.steam.running = root.is_none() && steam::running();
        if !self.steam.filled {
            self.steam.filled = true;
            self.fields.set(Field::SteamName, self.game.game.name.clone());
            self.fields.set(Field::SgdbKey, self.flow.player.ini.get("steam", "steamgriddb_key").unwrap_or_default().to_owned());
        }
    }

    pub(super) fn open_steam(&mut self) {
        self.screen = Screen::Steam;
        self.steam_look();
        self.flow.act_focus = 0;
        let saved = self.flow.player.ini.get("steam", "steamgriddb_key").is_some_and(|k| !k.trim().is_empty());
        self.focus_act(if saved { Act::SteamAdd } else { Act::Field(Field::SgdbKey) });
    }

    /// Each frame, where the window is: Steam looked up on the step, and the
    /// art looked up once the key field is left with a new key.
    pub(super) fn steam_watch(&mut self, cx: &mut Context<Self>) {
        if !self.steam_here() {
            return;
        }
        if self.steam.found.is_none() {
            self.steam_look();
        }
        self.steam_poll(cx);
        let key = self.fields.value(Field::SgdbKey, cx);
        let typing_key = self.focused_act() == Some(Act::Field(Field::SgdbKey));
        if !typing_key && !key.is_empty() && key != self.steam.art_key && !self.steam.art_busy && !self.flow.player.dry_run {
            self.steam_fetch(cx);
        }
    }

    /// The "close Steam" warning follows Steam while the window is up.
    fn steam_poll(&mut self, cx: &mut Context<Self>) {
        if self.steam.polling || self.steam.root.is_some() {
            return;
        }
        self.steam.polling = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(2)).await;
                let now = cx.background_spawn(async { steam::running() }).await;
                let go = this.update(cx, |view, cx| {
                    if !view.steam_here() {
                        view.steam.polling = false;
                        return false;
                    }
                    if view.steam.phase.is_none() && view.steam.running != now {
                        view.steam.running = now;
                        cx.notify();
                    }
                    true
                });
                if !matches!(go, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    fn steam_fetch(&mut self, cx: &mut Context<Self>) {
        let key = self.fields.value(Field::SgdbKey, cx);
        if key.is_empty() || self.steam.art_busy {
            return;
        }
        self.steam.art_key = key.clone();
        self.steam.art_busy = true;
        self.steam.art_error = None;
        let (agent, search) = (self.agent_name(), self.sgdb_search());
        cx.spawn(async move |this, cx| {
            let k = key.clone();
            let got = cx.background_spawn(async move { steam::sgdb_fetch(&agent, &k, &search) }).await;
            let _ = this.update(cx, |view, cx| {
                // the controls change under the focus: it stays on the same one
                let focused = view.focused_act();
                view.steam.art_busy = false;
                match got {
                    Ok(art) => {
                        view.steam.art = Some(art);
                        view.steam.pick = [0; 5];
                        // the key is kept only once it works
                        let p = &mut view.flow.player;
                        p.ini.set("steam", "steamgriddb_key", &key);
                        p.save(&view.game);
                        view.steam_thumbs(cx);
                    }
                    Err(e) => {
                        view.steam.art = None;
                        view.steam.art_error = Some(steam_error_text(&e, view.text()));
                    }
                }
                if let Some(a) = focused {
                    // the Art window's key field goes once the art is in: Background next
                    let gone = !view.acts().contains(&a);
                    view.focus_act(if gone && view.screen == Screen::Art { Act::ArtRow(0) } else { a });
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn picked(&self, k: usize) -> Option<&Image> {
        self.steam.art.as_ref().and_then(|a| a.lists[k].get(self.steam.pick[k]))
    }

    /// The pictures picked, small.
    fn steam_thumbs(&mut self, cx: &mut Context<Self>) {
        let urls = (0..5).filter_map(|k| self.picked(k).map(|i| i.thumb.clone())).collect();
        self.fetch_thumbs(urls, cx);
    }

    /// Small pictures by their address, one by one, each once.
    pub(super) fn fetch_thumbs(&mut self, urls: Vec<String>, cx: &mut Context<Self>) {
        let mut todo: Vec<String> = urls.into_iter().filter(|u| !self.steam.thumbs.contains_key(u)).collect();
        todo.dedup();
        if todo.is_empty() {
            return;
        }
        for u in &todo {
            self.steam.thumbs.insert(u.clone(), Thumb::Loading);
        }
        let agent = self.agent_name();
        cx.spawn(async move |this, cx| {
            for url in todo {
                let (a, u) = (agent.clone(), url.clone());
                let image = cx
                    .background_spawn(async move { image::load_from_memory(&steam::download(&a, &u)?).ok().map(|i| super::to_render_image(i.into_rgba8())) })
                    .await;
                let alive = this.update(cx, |view, cx| {
                    view.steam.thumbs.insert(url, image.map_or(Thumb::Failed, Thumb::Ready));
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn steam_acts(&self, setup: bool) -> Vec<Act> {
        if self.steam.phase.is_some() {
            return vec![];
        }
        let mut acts = if setup { vec![] } else { vec![Act::Field(Field::SteamName)] };
        acts.push(Act::Field(Field::SgdbKey));
        if let Some(a) = &self.steam.art {
            acts.extend((0..5).filter(|&k| !a.lists[k].is_empty()).map(Act::SteamArt));
        }
        acts.push(Act::SteamStarts);
        if setup {
            acts.extend([Act::Back, Act::SteamAdd, Act::Next]);
        } else {
            acts.push(Act::SteamAdd);
        }
        acts
    }

    /// Left and Right on the art and on Opening from Steam.
    pub(super) fn steam_change(&mut self, act: Act, step: isize, cx: &mut Context<Self>) {
        match act {
            Act::SteamArt(k) => {
                let n = self.steam.art.as_ref().map_or(0, |a| a.lists[k].len());
                if n > 0 {
                    self.steam.pick[k] = (self.steam.pick[k] as isize + step).rem_euclid(n as isize) as usize;
                    self.steam_thumbs(cx);
                }
            }
            Act::SteamStarts => self.set_steam_starts_game(!self.steam_starts_game()),
            _ => {}
        }
    }

    pub(super) fn steam_act(&mut self, act: Act, cx: &mut Context<Self>) {
        match act {
            Act::SteamOpen => self.open_steam(),
            Act::SteamArt(_) | Act::SteamStarts => self.steam_change(act, 1, cx),
            Act::SteamAdd => self.steam_add(cx),
            _ => {}
        }
    }

    fn steam_message(&mut self, text: String) {
        self.flow.modal = Some(Modal::Message { title: "Steam", text: text.into() });
    }

    /// The art first (Steam stays open as long as it can), then Steam closes,
    /// the shortcut goes in, and Steam opens again if it was open.
    fn steam_add(&mut self, cx: &mut Context<Self>) {
        let t = self.text();
        if self.steam.phase.is_some() || self.steam.art_busy {
            return;
        }
        self.steam_look();
        let s = match self.steam.found.clone() {
            Some(Ok(s)) => s,
            Some(Err(e)) => return self.steam_message(steam_error_text(&e, t)),
            None => return,
        };
        if self.flow.player.dry_run {
            return self.show_toast(t.steam_test, cx);
        }
        let key = self.fields.value(Field::SgdbKey, cx);
        if !key.is_empty() && key != self.steam.art_key {
            self.steam_fetch(cx);
            return self.show_toast(t.art_first, cx);
        }
        let Ok(exe) = std::env::current_exe() else { return };
        let name = Some(self.fields.value(Field::SteamName, cx)).filter(|n| !n.is_empty()).unwrap_or_else(|| self.game.game.name.clone());
        let start_dir = exe.parent().map(|d| d.to_path_buf()).unwrap_or_default();
        let urls: Vec<Option<(String, bool)>> = (0..5).map(|k| self.picked(k).map(|i| (i.url.clone(), i.png))).collect();
        let launch_options = if self.steam_starts_game() { "--play" } else { "" }.to_owned();
        let touch = self.steam.root.is_none();
        let agent = self.agent_name();
        self.steam.phase = Some(0);
        cx.spawn(async move |this, cx| {
            let set_phase = |n, cx: &mut AsyncApp| {
                this.update(cx, |view, cx| {
                    view.steam.phase = Some(n);
                    cx.notify();
                })
            };
            let art = cx
                .background_spawn(async move {
                    let mut art: [Option<Picture>; 5] = Default::default();
                    for (k, u) in urls.into_iter().enumerate() {
                        art[k] = u.and_then(|(url, png)| steam::download(&agent, &url).map(|b| (b, png)));
                    }
                    art
                })
                .await;
            let _ = set_phase(1, cx);
            let s2 = s.clone();
            let closed = cx
                .background_spawn(async move {
                    let was_open = touch && steam::running();
                    if was_open && !steam::shutdown(&s2, Duration::from_secs(30)) { Err(steam::Error::DidNotClose) } else { Ok(was_open) }
                })
                .await;
            let result = match closed {
                Err(e) => Err(e),
                Ok(was_open) => {
                    let _ = set_phase(2, cx);
                    let sc = steam::Shortcut { name: name.clone(), exe, start_dir, launch_options, art };
                    let s3 = s.clone();
                    let added = cx.background_spawn(async move { steam::add(&s3, &sc) }).await;
                    if was_open {
                        let _ = set_phase(3, cx);
                        cx.background_spawn(async move { steam::start(&s) }).await;
                    }
                    added
                }
            };
            let _ = this.update(cx, |view, cx| {
                view.steam_done(result, &name, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn steam_done(&mut self, result: Result<u32, steam::Error>, name: &str, cx: &mut Context<Self>) {
        let t = self.text();
        self.steam.phase = None;
        self.steam.found = None;
        match result {
            Ok(appid) => {
                let p = &mut self.flow.player;
                p.ini.set("steam", "added", "1");
                p.ini.set("steam", "appid", &appid.to_string());
                p.save(&self.game);
                if self.screen == Screen::Setup {
                    self.show_toast(fill(t.steam_done_toast, &[("name", name)]), cx);
                    self.focus_act(Act::Next);
                } else {
                    self.flow.modal = Some(Modal::Message { title: t.steam_done_title, text: fill(t.steam_done_text, &[("name", name)]).into() });
                }
            }
            Err(e) => self.steam_message(steam_error_text(&e, t)),
        }
    }

    fn art_tile(&self, p: &Palette, scale: f32, k: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = self.text();
        let act = Act::SteamArt(k);
        let focused = self.focused_act() == Some(act);
        let ink = if focused { p.selection_ink } else { p.foreground };
        let (w, h) = TILES[k];
        let n = self.steam.art.as_ref().map_or(0, |a| a.lists[k].len());
        let inside = match self.picked(k).and_then(|i| self.steam.thumbs.get(&i.thumb)) {
            Some(Thumb::Ready(image)) => img(ImageSource::Render(image.clone())).size_full().object_fit(ObjectFit::Contain).into_any_element(),
            Some(Thumb::Loading) => div().text_color(p.muted).child("…").into_any_element(),
            Some(Thumb::Failed) => div().text_color(p.muted).child("×").into_any_element(),
            None => div().text_color(p.muted).child(if self.steam.art_busy { "…" } else { "–" }).into_any_element(),
        };
        let arrow = |glyph: &'static str, step: isize| {
            div()
                .id((if step < 0 { "art-prev" } else { "art-next" }, k))
                .px(px(6.))
                .opacity(if focused { 1.0 } else { 0.45 })
                .child(glyph)
                .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    view.focus_act(act);
                    view.steam_change(act, step, cx);
                    cx.notify();
                }))
        };
        let count = if self.steam.art.is_none() {
            div()
        } else if n == 0 {
            div().child(t.art_none)
        } else {
            div()
                .flex()
                .items_center()
                .child(arrow("<", -1))
                .child(fill(t.art_count, &[("n", &(self.steam.pick[k] + 1).to_string()), ("m", &n.to_string())]))
                .child(arrow(">", 1))
        };
        let names = [t.art_cover, t.art_wide, t.art_hero, t.art_logo, t.art_icon];
        div()
            .id(act.id())
            .relative()
            .min_w(px(w.max(TILE_MIN_W)))
            .px(px(4.))
            .py(px(4.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(2.))
            .text_color(ink)
            .when(focused, |el| el.bg(p.selection).child(div().absolute().inset_0().border_1().border_color(p.selection_line)))
            .when(n > 0, |el| {
                el.cursor_pointer()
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
            })
            .child(
                div().h(px(TILE_AREA)).flex().items_center().child(
                    div().w(px(w)).h(px(h)).flex().items_center().justify_center().overflow_hidden().border_1().border_color(p.border).bg(p.field).child(inside),
                ),
            )
            .child(names[k])
            .child(div().h(px(20.)).text_size(pixel_size(15., scale)).text_color(if focused { ink } else { p.muted }).child(count))
    }

    /// The window's and the step's body: the fields, the art, Opening from
    /// Steam and where Steam stands.
    pub(super) fn steam_body(&self, p: &Palette, scale: f32, setup: bool, cx: &mut Context<Self>) -> Div {
        let t = self.text();
        let s = &self.steam;
        let small = |text: SharedString, color| div().text_size(pixel_size(15., scale)).text_color(color).child(text);
        let note: (SharedString, Hsla) = if s.art_busy {
            (t.art_looking.into(), p.muted)
        } else if let Some(e) = &s.art_error {
            (e.clone().into(), p.danger)
        } else if s.art.is_some() {
            (t.art_pick.into(), p.muted)
        } else {
            (t.art_paste.into(), p.muted)
        };
        let starts = if self.steam_starts_game() { t.steam_start_game } else { t.steam_show_launcher };
        let mut status: Vec<Div> = Vec::new();
        if let Some(n) = s.phase {
            status.push(div().child(t.steam_phases[n.min(3)]));
        } else {
            match &s.found {
                Some(Err(e)) => status.push(div().text_color(p.danger).child(steam_error_text(e, t))),
                Some(Ok(found)) => {
                    if self.steam_added() {
                        status.push(div().text_color(p.success).child(t.steam_in_library));
                    }
                    status.push(if s.running {
                        div().text_color(p.warning).child(t.steam_open_warn)
                    } else if found.account.is_empty() {
                        div().text_color(p.success).child(t.steam_closed)
                    } else {
                        div().text_color(p.success).child(fill(t.steam_closed_account, &[("account", &found.account)]))
                    });
                }
                None => {}
            }
        }
        // the labels above the fields, so the window keeps room for the art
        let field = |view: &Self, f: Field, label: &'static str, cx: &mut Context<Self>| {
            div().flex_1().min_w_0().flex().flex_col().gap(px(4.)).child(label).child(view.text_field(p, f, "", 0., cx))
        };
        let fields = div().flex().gap(px(20.)).child(field(self, Field::SteamName, t.steam_name, cx));
        let mut body = div().flex().flex_col();
        if !setup {
            body = body.child(div().mb(px(10.)).child(fill(t.steam_lead, &[("name", &self.game.game.name)])));
        }
        // the step has one field: its label beside it, to keep the window's height
        let fields = if setup { div().child(self.text_field(p, Field::SgdbKey, t.sgdb_key, 180., cx)) } else { fields.child(field(self, Field::SgdbKey, t.sgdb_key, cx)) };
        body.child(fields)
            .child(div().mt(px(4.)).child(small(t.sgdb_note.into(), p.muted)))
            .child(div().mt(px(8.)).flex().justify_between().children((0..5).map(|k| self.art_tile(p, scale, k, cx))))
            .child(div().child(small(note.0, note.1)))
            .child(div().mt(px(4.)).child(self.choice_row(p, Act::SteamStarts, t.steam_starts, starts.into(), cx)))
            .child(div().mt(px(6.)).flex().flex_col().children(status))
    }

    pub(super) fn steam_add_label(&self) -> &'static str {
        let t = self.text();
        if self.steam.phase.is_some() {
            t.steam_working
        } else if self.steam_added() {
            t.steam_update
        } else {
            t.steam_add
        }
    }

    pub(super) fn render_steam(&self, p: &Palette, scale: f32, cx: &mut Context<Self>) -> AnyElement {
        let buttons = vec![self.button(p, Act::SteamAdd, self.steam_add_label(), Kind::Primary, cx)];
        let body = self.steam_body(p, scale, false, cx);
        window_frame(p, "steam-window", self.window_content(p, scale, "Steam".into(), None, body, buttons))
    }

    /// `--state` 24 to 27 for the photos, nothing sent: the window with
    /// made-up art (the game's own background as every picture), without a
    /// key, at work, and the setup step.
    pub(super) fn show_steam_state(&mut self, n: u32) {
        if n == 27 {
            self.open_setup(Step::Steam);
            return self.steam_look();
        }
        self.open_steam();
        if n == 25 {
            self.fields.set(Field::SgdbKey, "");
            self.steam.art_key.clear();
            return self.focus_act(Act::Field(Field::SgdbKey));
        }
        self.steam_fake_art();
        if n == 26 {
            self.steam.phase = Some(1);
            self.flow.act_focus = 0;
        } else {
            self.focus_act(Act::SteamArt(0));
        }
    }

    /// Made-up SteamGridDB art for the photos: the game's own background (or
    /// logo, or a gradient) as every picture, and no icons.
    pub(super) fn steam_fake_art(&mut self) {
        let fake = |i: usize| Image { url: format!("https://example.invalid/{i}.png"), thumb: format!("https://example.invalid/t{i}.png"), png: true };
        let mut art = Art { game: self.sgdb_search(), ..Default::default() };
        for (k, list) in art.lists.iter_mut().enumerate() {
            // the icon list stays empty, as a game without icons
            *list = if k == 4 { vec![] } else { (0..[12, 5, 3, 7][k]).map(|i| fake(k * 100 + i)).collect() };
        }
        // a game with neither: a made-up gradient
        let gradient = || super::to_render_image(image::RgbaImage::from_fn(192, 108, |x, y| image::Rgba([(x + 40) as u8, (y * 2) as u8, 140, 255])));
        let bg = self.art.background.clone().or_else(|| self.art.logo.as_ref().map(|l| l.0.clone())).unwrap_or_else(gradient);
        for list in &art.lists {
            for i in list {
                self.steam.thumbs.insert(i.thumb.clone(), Thumb::Ready(bg.clone()));
            }
        }
        self.steam.art_key = "test".into();
        self.fields.set(Field::SgdbKey, "test");
        self.steam.art = Some(art);
        self.steam.pick = [2, 0, 1, 0, 0];
    }
}
