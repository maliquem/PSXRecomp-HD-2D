//! Mods: BoF4's disc patches (hacks.rs; the launcher makes a copy of the disc
//! with them before playing) and HD texture packs (mods.rs; the framework's
//! plugin, switched in the game's mods/state.toml). One window with a tab for
//! each the game has, the patches' Read me, the question before Uncensored,
//! the disc being made, and the setup's Mods step.

use super::flow::{Act, Modal, Step};
use super::panels::{Kind, progress_bar, window_frame};
use super::text::{fill, pack_reason, tool_reason};
use super::theme::{Palette, pixel_size};
use super::{LauncherView, Screen};
use crate::hacks::{self, Choice, Hack};
use crate::mods::{self, Check, HdTextures};
use crate::platform;
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Patches,
    Textures,
}

#[derive(Default)]
pub struct ModsState {
    tab: usize,
    files: hacks::Files,
    /// The patch whose page "Open its page" opens: the last one focused.
    last_hack: usize,
    /// Back goes to the setup's Mods step.
    from_setup: bool,
    /// Where Read me goes back to.
    readme_back: Option<Screen>,
    hd: HdTextures,
    /// None while the pack is being checked.
    check: Option<Check>,
    /// The disc being made, and Play after it.
    pub(super) building: Option<Arc<hacks::Progress>>,
    /// The rows of whichever Mods window is open (mods_scroll).
    scroll: ScrollHandle,
}

impl LauncherView {
    pub(super) fn has_patches(&self) -> bool {
        self.game.features.hacks
    }

    pub(super) fn has_textures(&self) -> bool {
        mods::has_hd_textures(&self.flow.player.game_dir)
    }

    pub(super) fn mods_tabs_count(&self) -> usize {
        self.mods_tabs().len()
    }

    fn mods_tabs(&self) -> Vec<Tab> {
        let mut tabs = Vec::new();
        if self.has_patches() {
            tabs.push(Tab::Patches);
        }
        if self.has_textures() {
            tabs.push(Tab::Textures);
        }
        tabs
    }

    fn mods_tab(&self) -> Tab {
        let tabs = self.mods_tabs();
        tabs.get(self.mods.tab.min(tabs.len().saturating_sub(1))).copied().unwrap_or(Tab::Textures)
    }

    /// The texture packs' game id: the game.toml one.
    fn game_id(&self) -> String {
        self.game.game.id.clone()
    }

    fn look_for_patches(&mut self) {
        let p = &self.flow.player;
        self.mods.files = hacks::find(&p.ini, &p.game_dir);
    }

    pub(super) fn mods_found(&self, i: usize) -> bool {
        self.mods.files.found(hacks::ALL[i])
    }

    pub(super) fn mods_choice(&self) -> Choice {
        Choice::of(&self.flow.player.ini, &self.mods.files)
    }

    /// What the patches on do to the achievements, and whether that is a warning.
    fn ach_state(&self, c: &Choice) -> (&'static str, bool) {
        let t = self.text();
        match () {
            _ if !c.any() => (t.mods_none, false),
            _ if c.keeps_achievements() => (t.mods_ach_kept, false),
            _ if c.on[2] => (t.mods_ach_dengeki, true),
            _ => (t.mods_ach_unc, true),
        }
    }

    /// The Achievements window's warning, when the patches on turn them off
    /// (the patch files looked up when that window opens).
    pub(super) fn mods_ach_note(&self) -> Option<&'static str> {
        if !self.has_patches() {
            return None;
        }
        let (text, warn) = self.ach_state(&self.mods_choice());
        warn.then_some(text)
    }

    pub(super) fn mods_look(&mut self) {
        if self.has_patches() {
            self.look_for_patches();
        }
    }

    pub(super) fn open_mods(&mut self, cx: &mut Context<Self>) {
        self.screen = Screen::Mods;
        self.mods.from_setup = false;
        self.mods_enter(cx);
    }

    fn mods_enter(&mut self, cx: &mut Context<Self>) {
        self.look_for_patches();
        self.mods.hd = mods::load_hd(&self.flow.player.game_dir);
        self.flow.act_focus = 0;
        self.mods.scroll.scroll_to_item(0);
        self.mods_check(cx);
    }

    /// The pack folder in use: the one chosen, else the game's own.
    fn pack_dir(&self) -> PathBuf {
        self.mods.hd.pack.clone().unwrap_or_else(|| mods::default_pack(&self.flow.player.game_dir, &self.game_id()))
    }

    /// The pack checked again, off the window's thread.
    fn mods_check(&mut self, cx: &mut Context<Self>) {
        if !self.has_textures() {
            return;
        }
        let (dir, id) = (self.pack_dir(), self.game_id());
        if !dir.is_dir() {
            self.mods.check = Some(Check::Empty { root: dir });
            return;
        }
        self.mods.check = None;
        cx.spawn(async move |this, cx| {
            let asked = dir.clone();
            let got = cx.background_spawn(async move { mods::check_pack(&dir, &id) }).await;
            let _ = this.update(cx, |view, cx| {
                // a check of a folder no longer in use (Change folder meanwhile) is dropped
                if view.pack_dir() == asked {
                    view.mods.check = Some(got);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn hd_save(&mut self, cx: &mut Context<Self>) {
        if self.flow.player.dry_run {
            return;
        }
        if mods::save_hd(&self.flow.player.game_dir, &self.mods.hd).is_err() {
            let t = self.text();
            self.show_toast(fill(t.err_write, &[("file", "mods\\state.toml")]), cx);
        }
    }

    pub(super) fn mods_acts(&self) -> Vec<Act> {
        match self.mods_tab() {
            Tab::Patches => {
                let mut acts: Vec<Act> = (0..4).map(Act::Hack).collect();
                acts.extend([Act::JpDisc, Act::ModsReadme, Act::ModsPage, Act::ModsFolder]);
                acts
            }
            Tab::Textures => vec![Act::HdOn, Act::HdReplacements, Act::HdDump, Act::HdOpen, Act::HdChange],
        }
    }

    pub(super) fn readme_acts(&self) -> Vec<Act> {
        let mut acts = vec![Act::ReadmeFolder];
        acts.extend((0..4).map(Act::ReadmeHack));
        acts.extend([Act::JpDisc, Act::ReadmeAgain, Act::ReadmeBack]);
        acts
    }

    pub(super) fn setup_mods_acts(&self) -> Vec<Act> {
        let mut acts: Vec<Act> = (0..4).map(Act::SetupHack).collect();
        acts.extend([Act::ModsChoose, Act::ModsReadme, Act::Back, Act::Next]);
        acts
    }

    /// Q/E, LB/RB: the other tab.
    pub(super) fn mods_tab_step(&mut self, step: isize) {
        let n = self.mods_tabs().len();
        if n > 1 {
            self.mods.tab = (self.mods.tab as isize + step).rem_euclid(n as isize) as usize;
            self.flow.act_focus = 0;
            self.mods.scroll.scroll_to_item(0);
        }
    }

    /// Back from Mods: the setup's step when it came from there.
    pub(super) fn mods_back(&mut self) {
        if self.screen == Screen::ModsReadme {
            return self.readme_leave();
        }
        if self.mods.from_setup {
            self.open_setup(Step::Mods);
            self.focus_act(Act::ModsChoose);
        } else {
            self.screen = Screen::Title;
        }
    }

    fn readme_leave(&mut self) {
        self.look_for_patches();
        self.mods.scroll.scroll_to_item(0);
        match self.mods.readme_back {
            Some(Screen::Mods) => {
                self.screen = Screen::Mods;
                self.focus_act(Act::ModsReadme);
            }
            _ => {
                self.open_setup(Step::Mods);
                self.focus_act(Act::ModsReadme);
            }
        }
    }

    /// Left and Right on the window's rows.
    pub(super) fn mods_change(&mut self, act: Act, cx: &mut Context<Self>) {
        match act {
            Act::Hack(i) => self.hack_flip(hacks::ALL[i], cx),
            Act::HdOn => {
                self.mods.hd.enabled = !self.mods.hd.enabled;
                self.hd_save(cx);
            }
            Act::HdReplacements => {
                self.mods.hd.replacements = !self.mods.hd.replacements;
                self.hd_save(cx);
            }
            Act::HdDump => {
                self.mods.hd.dump = !self.mods.hd.dump;
                self.hd_save(cx);
            }
            _ => {}
        }
    }

    fn hack_flip(&mut self, h: Hack, cx: &mut Context<Self>) {
        let t = self.text();
        if !self.mods.files.found(h) {
            return cx.open_url(h.url());
        }
        let on = hacks::is_on(&self.flow.player.ini, h);
        if h.permanent() {
            if on {
                return self.show_toast(t.unc_stays, cx);
            }
            self.flow.modal = Some(Modal::Uncensored);
            return self.focus_act(Act::UncCancel);
        }
        self.set_hack(h, !on);
    }

    fn set_hack(&mut self, h: Hack, on: bool) {
        let p = &mut self.flow.player;
        p.ini.set("hacks", h.key(), if on { "1" } else { "0" });
        p.save(&self.game);
    }

    pub(super) fn mods_act(&mut self, act: Act, cx: &mut Context<Self>) {
        let t = self.text();
        if let Act::Hack(i) = act {
            self.mods.last_hack = i;
        }
        match act {
            Act::Hack(_) | Act::HdOn | Act::HdReplacements | Act::HdDump => self.mods_change(act, cx),
            Act::JpDisc => self.pick_jp_disc(cx),
            Act::ModsReadme => {
                self.mods.readme_back = Some(self.screen);
                self.screen = Screen::ModsReadme;
                self.look_for_patches();
                self.flow.act_focus = 0;
                self.mods.scroll.scroll_to_item(0);
            }
            Act::ModsPage => cx.open_url(hacks::ALL[self.mods.last_hack].url()),
            Act::ModsFolder | Act::ReadmeFolder => {
                let p = &self.flow.player;
                let dir = hacks::folder(&p.ini, &p.game_dir);
                if p.dry_run {
                    return self.show_toast(t.test_picker, cx);
                }
                let _ = std::fs::create_dir_all(&dir);
                cx.open_with_system(&dir);
            }
            Act::ReadmeHack(i) | Act::SetupHack(i) => cx.open_url(hacks::ALL[i].url()),
            Act::ReadmeAgain => {
                self.look_for_patches();
                self.show_toast(t.readme_looked, cx);
            }
            Act::ReadmeBack => self.readme_leave(),
            Act::ModsChoose => {
                self.screen = Screen::Mods;
                self.mods.from_setup = true;
                self.mods_enter(cx);
            }
            Act::UncCancel => {
                self.flow.modal = None;
                self.focus_act(Act::Hack(3));
            }
            Act::UncGo => {
                self.flow.modal = None;
                self.set_hack(Hack::Uncensored, true);
                self.focus_act(Act::Hack(3));
                self.show_toast(t.unc_on, cx);
            }
            Act::BuildStop => {
                if let Some(prog) = &self.mods.building {
                    prog.cancel.store(true, Ordering::Relaxed);
                }
            }
            Act::HdOpen => {
                let dir = self.pack_dir();
                if self.flow.player.dry_run {
                    return self.show_toast(t.test_picker, cx);
                }
                let _ = mods::make_pack_dirs(&dir);
                cx.open_with_system(&dir);
                self.mods_check(cx);
            }
            Act::HdChange => self.pick_pack(cx),
            _ => {}
        }
    }

    fn pick_jp_disc(&mut self, cx: &mut Context<Self>) {
        let t = self.text();
        if self.flow.player.dry_run {
            return self.show_toast(t.test_picker, cx);
        }
        let p = &self.flow.player;
        let start = self.mods.files.jp_cue.as_ref().and_then(|c| c.parent()).map(PathBuf::from).unwrap_or_else(|| hacks::folder(&p.ini, &p.game_dir));
        let (title, filter, hwnd) = (t.jp_pick_title, t.pick_filter, self.flow.hwnd);
        let (tx, rx) = futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            let _ = tx.send(platform::pick_file(hwnd, title, filter, "*.cue", Some(&start)));
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Some(cue)) = rx.await {
                let _ = this.update(cx, |view, cx| {
                    let t = view.text();
                    let ok = crate::disc::check_disc(&cue, &[hacks::JP_SERIAL.to_owned()]).status == crate::disc::Status::Ok;
                    if !ok {
                        return view.show_toast(t.jp_wrong, cx);
                    }
                    let p = &mut view.flow.player;
                    p.ini.set("hacks", "japanese_disc", &cue.to_string_lossy());
                    p.save(&view.game);
                    view.look_for_patches();
                    view.show_toast(t.jp_found_toast, cx);
                });
            }
        })
        .detach();
    }

    fn pick_pack(&mut self, cx: &mut Context<Self>) {
        let t = self.text();
        if self.flow.player.dry_run {
            return self.show_toast(t.test_picker, cx);
        }
        let start = self.pack_dir();
        let start = if start.is_dir() { start } else { self.flow.player.game_dir.clone() };
        let (title, hwnd, id, lang) = (t.hd_pick_title, self.flow.hwnd, self.game_id(), self.lang());
        let (tx, rx) = futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            let picked = platform::pick_folder(hwnd, title, Some(&start));
            let _ = tx.send(picked.map(|dir| mods::check_pack(&dir, &id)));
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Some(check)) = rx.await {
                let _ = this.update(cx, |view, cx| {
                    let t = view.text();
                    let root = match &check {
                        Check::Ok { root, .. } | Check::Empty { root } => root.clone(),
                        Check::Bad(why) => return view.show_toast(fill(t.hd_refused, &[("why", &pack_reason(why, lang))]), cx),
                    };
                    let _ = mods::make_pack_dirs(&root);
                    view.mods.hd.pack = Some(root);
                    view.mods.check = Some(check);
                    view.hd_save(cx);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Play with patches on: the disc image they need, made first when it is
    /// not there; false when Play waits for it.
    pub(super) fn mods_ready_to_play(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.has_patches() {
            return true;
        }
        self.look_for_patches();
        let c = self.mods_choice();
        let p = &mut self.flow.player;
        let stock = p.discs[0].cue.clone();
        if !c.any() {
            // the image is not kept without patches (650 MB)
            if hacks::hacked_cue(&p.game_dir).is_file() {
                hacks::remove_image(&p.game_dir);
                p.ini.set("hacks", "built", "");
            }
            return true;
        }
        let serials: Vec<String> = self.game.disc.iter().map(|d| d.serial.clone()).collect();
        if hacks::ready(&p.ini, &c, &stock, &p.game_dir, &serials) {
            return true;
        }
        self.mods_build(c, cx);
        false
    }

    fn mods_build(&mut self, c: Choice, cx: &mut Context<Self>) {
        let prog = Arc::new(hacks::Progress::default());
        self.mods.building = Some(prog.clone());
        self.flow.modal = Some(Modal::Building);
        self.flow.act_focus = 0;
        let p = &self.flow.player;
        let (game_dir, stock, files) = (p.game_dir.clone(), p.discs[0].cue.clone(), self.mods.files.clone());
        let work = cx.background_spawn(async move { hacks::build(&game_dir, &stock, &files, &c, &prog) });
        cx.spawn(async move |this, cx| {
            // the bar moves while the tool works
            let mut work = std::pin::pin!(work);
            let result = loop {
                let tick = cx.background_executor().timer(Duration::from_millis(100));
                match futures::future::select(work, tick).await {
                    futures::future::Either::Left((r, _)) => break r,
                    futures::future::Either::Right((_, w)) => work = w,
                }
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    return;
                }
            };
            let _ = this.update(cx, |view, cx| view.mods_built(c, result, cx));
        })
        .detach();
    }

    fn mods_built(&mut self, c: Choice, result: Result<PathBuf, hacks::BuildError>, cx: &mut Context<Self>) {
        let t = self.text();
        self.mods.building = None;
        self.flow.modal = None;
        let p = &self.flow.player;
        let tool = hacks::TOOL;
        let dir = hacks::hacked_dir(&p.game_dir).display().to_string();
        let why = match result {
            Ok(_) => {
                let p = &mut self.flow.player;
                let stamp = hacks::stamp(&c, &p.discs[0].cue);
                p.ini.set("hacks", "built", &stamp);
                p.save(&self.game);
                return self.launch(cx);
            }
            Err(hacks::BuildError::Cancelled) => return self.show_toast(t.build_stopped, cx),
            Err(hacks::BuildError::ToolMissing) => fill(t.build_tool_missing, &[("tool", tool)]),
            Err(hacks::BuildError::NoFolder) => fill(t.build_no_folder, &[("dir", &dir)]),
            Err(hacks::BuildError::CantWrite) => fill(t.build_cant_write, &[("dir", &dir)]),
            Err(hacks::BuildError::CantStart) => fill(t.build_cant_start, &[("tool", tool)]),
            Err(hacks::BuildError::Stopped) => fill(t.build_ended, &[("tool", tool)]),
            Err(hacks::BuildError::Tool(why)) => tool_reason(&why, self.lang()),
        };
        self.flow.modal = Some(Modal::Message { title: t.mods, text: fill(t.build_failed, &[("why", &why)]).into() });
    }

    /// The Building dialog: what the tool does now, and its bar.
    pub(super) fn building_body(&self, p: &Palette) -> (SharedString, Option<Stateful<Div>>) {
        let t = self.text();
        let (phase, part) = self.mods.building.as_ref().map_or((0, 0.), |prog| {
            (prog.phase.load(Ordering::Relaxed).clamp(0, 3) as usize, prog.permille.load(Ordering::Relaxed) as f32 / 1000.)
        });
        let extra = div().id("building").mt(px(18.)).child(progress_bar(p, part)).child(div().mt(px(10.)).text_color(p.muted).child(t.build_note));
        (t.build_phase[phase].into(), Some(extra))
    }

    /// The Uncensored question's text.
    pub(super) fn uncensored_text(&self) -> SharedString {
        let t = self.text();
        if self.mods.files.jp_cue.is_some() { t.unc_text.into() } else { format!("{}\n\n{}", t.unc_text, t.unc_no_jp).into() }
    }

    /// A row with a name, a line under it and a value; `arrows` when Left and
    /// Right change it.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn mod_row(&self, p: &Palette, scale: f32, act: Act, name: SharedString, sub: Option<(String, bool)>, value: SharedString, arrows: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let focused = self.focused_act() == Some(act);
        let ink = if focused { p.selection_ink } else { p.foreground };
        let arrow = |glyph: &'static str| div().px(px(6.)).opacity(if focused { 1.0 } else { 0.45 }).child(glyph);
        let value = if arrows {
            div().min_w(px(200.)).flex().items_center().justify_between().child(arrow("<")).child(div().flex_1().flex().justify_center().child(value)).child(arrow(">"))
        } else {
            div().min_w(px(200.)).flex().justify_end().child(value)
        };
        div()
            .id(act.id())
            .relative()
            .min_h(px(44.))
            .py(px(2.))
            .pl(px(44.))
            .pr(px(14.))
            .flex()
            .items_center()
            .gap(px(16.))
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
                div().flex_1().min_w_0().flex().flex_col().child(name).children(sub.map(|(s, warn)| {
                    div().text_size(pixel_size(15., scale)).text_color(if focused { ink } else if warn { p.warning } else { p.muted }).child(s)
                })),
            )
            .child(value)
    }

    fn hack_row(&self, p: &Palette, scale: f32, i: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = self.text();
        let h = hacks::ALL[i];
        let found = self.mods.files.found(h);
        let on = hacks::is_on(&self.flow.player.ini, h);
        let keeps = match h {
            Hack::Dengeki => false,
            Hack::Uncensored => self.mods.files.jp_cue.is_some(),
            _ => true,
        };
        let by = fill(t.mod_by, &[("by", h.by())]);
        let sub = match (found, keeps) {
            (false, _) => (format!("{by} · {}", t.mod_not_found), true),
            (true, true) => (format!("{by} · {}", t.mod_ach_ok), false),
            (true, false) => (format!("{by} · {}", t.mod_ach_off), true),
        };
        let (value, arrows) = match () {
            _ if !found => (format!("{} ›", t.mod_get), false),
            _ if h.permanent() && on => (t.mod_always_on.to_owned(), false),
            _ => ((if on { t.on } else { t.off }).to_owned(), true),
        };
        self.mod_row(p, scale, Act::Hack(i), t.mod_name[i].into(), Some(sub), value.into(), arrows, cx)
    }

    /// The focused row's longer text, under the rows.
    fn mods_info(&self) -> String {
        let t = self.text();
        match self.focused_act() {
            Some(Act::Hack(i) | Act::SetupHack(i) | Act::ReadmeHack(i)) => {
                let h = hacks::ALL[i];
                if !self.mods.files.found(h) {
                    return format!("{} {}", t.mod_about[i], t.mod_note_missing);
                }
                let note = match h {
                    Hack::Dengeki => t.mod_note_dengeki,
                    Hack::Uncensored if self.mods.files.jp_cue.is_some() => t.mod_note_unc,
                    Hack::Uncensored => t.mod_note_unc_nojp,
                    _ => t.mod_note_free,
                };
                format!("{} {note}\n{}", t.mod_about[i], fill(t.mod_credits, &[("who", h.credits())]))
            }
            Some(Act::JpDisc) => (if self.mods.files.jp_cue.is_some() { t.jp_info_found } else { t.jp_info_missing }).into(),
            Some(Act::HdOn) => t.hd_help_on.into(),
            Some(Act::HdReplacements) => t.hd_help_replacements.into(),
            Some(Act::HdDump) => t.hd_help_dump.into(),
            Some(Act::HdOpen | Act::HdChange) => t.hd_help_folder.into(),
            _ => String::new(),
        }
    }

    fn jp_row(&self, p: &Palette, scale: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = self.text();
        let jp = self.mods.files.jp_cue.as_ref();
        let sub = jp.and_then(|c| c.file_name()).map_or_else(|| t.jp_for.to_owned(), |n| n.to_string_lossy().into_owned());
        let value = if jp.is_some() { t.jp_found.to_owned() } else { format!("{} ›", t.jp_choose) };
        self.mod_row(p, scale, Act::JpDisc, t.jp_disc.into(), Some((sub, false)), value.into(), false, cx)
    }

    fn ach_line(&self, p: &Palette, c: &Choice) -> Div {
        let (text, warn) = self.ach_state(c);
        div().pl(px(44.)).text_color(if warn { p.warning } else { p.foreground }).child(text)
    }

    fn mods_scroll(&self, p: &Palette, scale: f32, rows: Vec<AnyElement>, info: String) -> Div {
        self.scroll_rows(p, scale, "mods-rows", &self.mods.scroll, rows, info)
    }

    /// The rows, scrolling when they do not fit (mods_follow, saves_follow keep
    /// the focused one in view), and the focused row's help fixed right under them.
    pub(super) fn scroll_rows(&self, p: &Palette, scale: f32, id: &'static str, scroll: &ScrollHandle, rows: Vec<AnyElement>, info: String) -> Div {
        let list = div().id(id).flex_initial().min_h_0().overflow_y_scroll().track_scroll(scroll).pr(px(18.)).flex().flex_col().children(rows.into_iter().map(|r| div().flex_none().child(r)));
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(div().relative().flex_initial().min_h_0().flex().flex_col().child(list).child(super::panels::scrollbar(scroll, p)))
            .when(!info.is_empty(), |el| el.child(div().flex_none().mt(px(8.)).text_size(pixel_size(15., scale)).text_color(p.muted).child(info)))
    }

    /// Keeps the focused row in view: its place among mods_scroll's rows.
    pub(super) fn mods_follow(&self) {
        let k = match (self.screen, self.focused_act()) {
            (_, Some(Act::Hack(i) | Act::SetupHack(i))) => i + 1,
            (_, Some(Act::ReadmeHack(i))) => i + 2,
            (Screen::ModsReadme, Some(Act::ReadmeFolder)) => 1,
            (Screen::ModsReadme, Some(Act::JpDisc)) => 6,
            (_, Some(Act::JpDisc)) => 5,
            (Screen::Setup, Some(Act::ModsChoose | Act::ModsReadme)) => 5,
            (_, Some(Act::HdOn)) => 1,
            (_, Some(Act::HdReplacements)) => 2,
            (_, Some(Act::HdDump)) => 3,
            _ => return,
        };
        self.mods.scroll.scroll_to_item(k);
    }

    fn tab_bar(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let t = self.text();
        let here = self.mods_tab();
        div().mb(px(14.)).flex().gap(px(4.)).border_b_1().border_color(p.border).children(self.mods_tabs().into_iter().enumerate().map(|(i, tab)| {
            let active = tab == here;
            div()
                .id(("mods-tab", i))
                .relative()
                .px(px(9.))
                .pt(px(6.))
                .pb(px(8.))
                .text_color(if active { p.tab_ink } else { p.muted })
                .cursor_pointer()
                .when(active, |el| el.bg(p.tab).child(div().absolute().left_0().right_0().bottom(px(-1.)).h(px(2.)).bg(p.selection_line)))
                .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                    view.mods.tab = i;
                    view.flow.act_focus = 0;
                    cx.notify();
                }))
                .child(if tab == Tab::Patches { t.mods_tab_patches } else { t.mods_tab_textures })
        }))
    }

    pub(super) fn render_mods(&self, p: &Palette, scale: f32, cx: &mut Context<Self>) -> AnyElement {
        let t = self.text();
        let tabs = (self.mods_tabs().len() > 1).then(|| self.tab_bar(p, cx));
        let (body, buttons) = match self.mods_tab() {
            Tab::Patches => {
                let c = self.mods_choice();
                let mut rows = vec![div().mb(px(6.)).text_size(pixel_size(15., scale)).child(t.mods_lead).into_any_element()];
                rows.extend((0..4).map(|i| self.hack_row(p, scale, i, cx).into_any_element()));
                rows.push(self.jp_row(p, scale, cx).into_any_element());
                rows.push(div().mt(px(6.)).child(self.ach_line(p, &c)).into_any_element());
                let body = div().size_full().flex().flex_col().children(tabs).child(self.mods_scroll(p, scale, rows, self.mods_info()));
                let buttons = vec![
                    self.button(p, Act::ModsReadme, t.mods_readme, Kind::Normal, cx),
                    self.button(p, Act::ModsPage, t.mods_page, Kind::Normal, cx),
                    self.button(p, Act::ModsFolder, t.mods_open_folder, Kind::Normal, cx),
                ];
                (body, buttons)
            }
            Tab::Textures => {
                let hd = &self.mods.hd;
                let onoff = |b: bool| SharedString::from(if b { t.on } else { t.off });
                let dir = self.pack_dir();
                let shown = dir.display().to_string();
                let folder = if dir.is_dir() { shown } else { fill(t.hd_folder_new, &[("path", &shown)]) };
                let (status, tone) = match &self.mods.check {
                    None => (t.hd_checking.to_owned(), p.muted),
                    Some(Check::Ok { images, .. }) => (fill(t.hd_ok, &[("n", &images.to_string())]), p.success),
                    Some(Check::Empty { .. }) => (t.hd_empty.to_owned(), p.muted),
                    Some(Check::Bad(why)) => (fill(t.hd_bad, &[("why", &pack_reason(why, self.lang()))]), p.danger),
                };
                let rows = vec![
                    div().mb(px(10.)).text_size(pixel_size(15., scale)).child(t.hd_lead).into_any_element(),
                    self.choice_row(p, Act::HdOn, t.hd_on, onoff(hd.enabled), cx).into_any_element(),
                    self.choice_row(p, Act::HdReplacements, t.hd_replacements, onoff(hd.replacements), cx).into_any_element(),
                    self.choice_row(p, Act::HdDump, t.hd_dump, onoff(hd.dump), cx).into_any_element(),
                    div()
                            .mt(px(12.))
                            .pl(px(44.))
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .child(t.hd_folder)
                            .child(div().text_size(pixel_size(15., scale)).text_color(p.muted).child(folder))
                            .child(div().text_size(pixel_size(15., scale)).text_color(tone).child(status))
                        .into_any_element(),
                ];
                let body = div().size_full().flex().flex_col().children(tabs).child(self.mods_scroll(p, scale, rows, self.mods_info()));
                let buttons = vec![self.button(p, Act::HdOpen, t.hd_open, Kind::Normal, cx), self.button(p, Act::HdChange, t.hd_change, Kind::Normal, cx)];
                (body, buttons)
            }
        };
        window_frame(p, "mods-window", self.window_content(p, scale, t.mods.into(), None, body, buttons))
    }

    pub(super) fn render_readme(&self, p: &Palette, scale: f32, cx: &mut Context<Self>) -> AnyElement {
        let t = self.text();
        let steps = div().flex().flex_col().gap(px(4.)).text_size(pixel_size(15., scale)).children(
            t.readme_steps.iter().enumerate().map(|(i, s)| div().flex().gap(px(8.)).child(div().w(px(18.)).flex_none().child(format!("{}.", i + 1))).child(div().flex_1().min_w_0().child(*s))),
        );
        let pl = &self.flow.player;
        let folder = hacks::folder(&pl.ini, &pl.game_dir).display().to_string();
        let found = |ok: bool| SharedString::from(if ok { t.jp_found.to_owned() } else { t.readme_missing.to_owned() });
        let rows: Vec<_> = (0..4)
            .map(|i| {
                let h = hacks::ALL[i];
                let name = format!("{} · {} · {}", t.mod_name[i], h.by(), h.site());
                self.mod_row(p, scale, Act::ReadmeHack(i), name.into(), Some((t.mod_files[i].into(), false)), found(self.mods.files.found(h)), false, cx)
            })
            .collect();
        let jp = self.mods.files.jp_cue.as_ref();
        let jp_sub = jp.and_then(|c| c.file_name()).map_or_else(|| t.readme_jp_files.to_owned(), |n| n.to_string_lossy().into_owned());
        let jp_value = if jp.is_some() { t.jp_found.to_owned() } else { format!("{} ›", t.jp_choose) };
        let mut list = vec![
            steps.into_any_element(),
            div().mt(px(10.)).child(self.mod_row(p, scale, Act::ReadmeFolder, t.readme_folder.into(), Some((folder, false)), format!("{} ›", t.readme_open).into(), false, cx)).into_any_element(),
        ];
        list.extend(rows.into_iter().map(IntoElement::into_any_element));
        list.push(self.mod_row(p, scale, Act::JpDisc, t.readme_jp.into(), Some((jp_sub, false)), jp_value.into(), false, cx).into_any_element());
        let body = div().size_full().flex().flex_col().child(self.mods_scroll(p, scale, list, String::new()));
        let buttons = vec![self.button(p, Act::ReadmeAgain, t.readme_again, Kind::Normal, cx), self.button(p, Act::ReadmeBack, t.back, Kind::Primary, cx)];
        window_frame(p, "readme-window", self.window_content(p, scale, t.mods_readme.into(), None, body, buttons))
    }

    /// The setup's Mods step: each patch with its page, the Mods window, Read me.
    pub(super) fn setup_mods_body(&self, p: &Palette, scale: f32, cx: &mut Context<Self>) -> Div {
        let t = self.text();
        let c = self.mods_choice();
        let rows = (0..4).map(|i| {
            let h = hacks::ALL[i];
            let found = self.mods.files.found(h);
            let sub = (format!("{} · {}", fill(t.mod_by, &[("by", h.by())]), if found { t.mod_files_found } else { t.mod_not_found }), !found);
            self.mod_row(p, scale, Act::SetupHack(i), t.mod_name[i].into(), Some(sub), format!("{} ›", t.mods_page).into(), false, cx)
        });
        let count = if c.any() { fill(t.mods_count, &[("n", &c.count().to_string())]) } else { t.mods_count_none.to_owned() };
        let mut list = vec![div().mb(px(6.)).text_size(pixel_size(15., scale)).child(t.setup_mods_lead).into_any_element()];
        list.extend(rows.map(IntoElement::into_any_element));
        list.push(
                div()
                    .mt(px(8.))
                    .pl(px(44.))
                    .flex()
                    .items_center()
                    .gap(px(16.))
                    .child(self.button(p, Act::ModsChoose, t.setup_mods_choose, Kind::Normal, cx))
                    .child(self.button(p, Act::ModsReadme, t.mods_readme, Kind::Normal, cx))
                    .child(div().child(count))
                    .when(c.any() && !c.keeps_achievements(), |el| el.child(div().text_color(p.warning).child(t.mod_ach_off)))
                    .into_any_element(),
        );
        self.mods_scroll(p, scale, list, self.mods_info())
    }

    /// The setup's step looks the patches up when it opens.
    pub(super) fn setup_mods_enter(&mut self) {
        self.look_for_patches();
        self.mods.scroll.scroll_to_item(0);
    }

    /// `--state` 30 to 35 for the photos: Mods with made-up patch files, the
    /// textures tab, the Uncensored question, the disc being made, Read me and
    /// the setup's step.
    pub(super) fn show_mods_state(&mut self, n: u32, cx: &mut Context<Self>) {
        let fake = |view: &mut Self| {
            let d = view.flow.player.game_dir.join("mods").join("Patches");
            view.mods.files = hacks::Files {
                descriptions_ppf: Some(d.join("Better Descriptions (PS1 Version).ppf")),
                fmv_xdelta: None,
                uncensored_dir: Some(d.join("Uncensored")),
                dengeki_dir: Some(d.join("dengeki store")),
                jp_cue: None,
            };
        };
        match n {
            35 => {
                self.open_setup(Step::Mods);
                fake(self);
            }
            34 => {
                self.open_mods(cx);
                fake(self);
                self.mods_act(Act::ModsReadme, cx);
                fake(self);
            }
            _ => {
                self.open_mods(cx);
                fake(self);
                self.flow.player.ini.set("hacks", "descriptions", "1");
                if n == 31 {
                    self.mods.tab = 1;
                    self.mods.check = Some(Check::Ok { root: self.pack_dir(), images: 1284 });
                } else if n == 32 {
                    self.focus_act(Act::Hack(3));
                    self.flow.modal = Some(Modal::Uncensored);
                    self.focus_act(Act::UncCancel);
                } else if n == 33 {
                    let prog = Arc::new(hacks::Progress::default());
                    prog.phase.store(1, Ordering::Relaxed);
                    prog.permille.store(420, Ordering::Relaxed);
                    self.mods.building = Some(prog);
                    self.flow.modal = Some(Modal::Building);
                    self.flow.act_focus = 0;
                } else {
                    self.focus_act(Act::Hack(2));
                }
            }
        }
    }
}
