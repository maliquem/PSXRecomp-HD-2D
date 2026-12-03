//! The Disc step's other release ([[disc]] patch, discpatch.rs): the disc
//! checked off the window's thread, the patch picked or dropped, the game's
//! image made with progress and Stop, and why it was not.

use super::LauncherView;
use super::flow::{Act, Modal};
use super::panels::{Kind, progress_bar};
use super::text::fill;
use super::theme::Palette;
use crate::disc::{DiscCheck, Status};
use crate::discpatch::{self, MountError};
use crate::game::DiscPatch;
use crate::hacks::Progress;
use crate::platform;
use crate::player;
use gpui_kit::*;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

#[derive(Default)]
pub struct DiscState {
    /// The slots whose disc is being read.
    pub checking: Vec<usize>,
    /// What the launcher does on opening waits for these reads (Play or not).
    pub resume: Option<bool>,
    /// The patch chosen for a slot, and whether it is the right file.
    pub patch: Option<(usize, PathBuf, bool)>,
    /// The image being made.
    pub mounting: Option<Arc<Progress>>,
}

impl LauncherView {
    pub(super) fn disc_patch(&self, slot: usize) -> Option<&DiscPatch> {
        self.game.disc.get(slot).and_then(|d| d.patch.as_ref())
    }

    /// A .cue picked or dropped for a slot: read off the window's thread (an
    /// image is read whole), then kept when it is right.
    pub(super) fn disc_chosen(&mut self, slot: usize, cue: PathBuf, cx: &mut Context<Self>) {
        if !self.disc.checking.contains(&slot) {
            self.disc.checking.push(slot);
        }
        self.disc.patch = None;
        let (game, known) = (self.game.clone(), self.flow.player.known(slot));
        let check = cx.background_spawn({
            let cue = cue.clone();
            async move { player::check_slot(&game, &cue, slot, &known, true) }
        });
        cx.spawn(async move |this, cx| {
            let (check, stamp) = check.await;
            let _ = this.update(cx, |view, cx| {
                view.disc.checking.retain(|&s| s != slot);
                let ok = check.status == Status::Ok;
                let needs_patch = check.status == Status::NeedsPatch;
                view.flow.player.set_checked(&view.game, slot, &cue, check, &stamp);
                if view.disc.checking.is_empty() {
                    if let Some(play) = view.disc.resume.take() {
                        view.start_with_discs(play, cx);
                        view.build_menu();
                        cx.notify();
                        return;
                    }
                }
                if ok {
                    let toast = fill(view.text().disc_toast, &[("label", &view.disc_label(slot))]);
                    view.show_toast(toast, cx);
                    view.focus_act(Act::Next);
                } else if needs_patch {
                    // Settings' disc row: the patch is chosen on the Disc step
                    if view.screen != super::Screen::Setup {
                        view.open_setup(super::flow::Step::Disc);
                    }
                    view.focus_act(Act::Patch(slot));
                }
                view.build_menu();
                cx.notify();
            });
        })
        .detach();
    }

    /// The discs Player::load left Unread (an image not known yet), read now;
    /// false when there are none.
    pub(super) fn read_unread_discs(&mut self, cx: &mut Context<Self>) -> bool {
        let unread: Vec<(usize, PathBuf)> =
            self.flow.player.discs.iter().enumerate().filter(|(_, d)| d.check.status == Status::Unread).map(|(s, d)| (s, d.cue.clone())).collect();
        for (slot, cue) in &unread {
            self.disc_chosen(*slot, cue.clone(), cx);
        }
        !unread.is_empty()
    }

    pub(super) fn pick_patch(&mut self, slot: usize, cx: &mut Context<Self>) {
        let t = self.text();
        let Some(p) = self.disc_patch(slot) else { return };
        if self.flow.player.dry_run {
            return self.show_toast(t.test_picker, cx);
        }
        let ext = p.file.rsplit_once('.').map_or("*".to_owned(), |(_, e)| format!("*.{e}"));
        let title = fill(t.patch_pick_title, &[("file", &p.file)]);
        let filter = fill(t.patch_filter, &[("ext", &ext)]);
        let start = self.flow.player.discs[slot].cue.parent().map(PathBuf::from);
        let hwnd = self.flow.hwnd;
        let (tx, rx) = futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            let _ = tx.send(platform::pick_file(hwnd, &title, &filter, &ext, start.as_deref()));
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Some(path)) = rx.await {
                let _ = this.update(cx, |view, cx| view.patch_chosen(slot, path, cx));
            }
        })
        .detach();
    }

    /// The patch picked or dropped: checked, then the image made from it.
    pub(super) fn patch_chosen(&mut self, slot: usize, path: PathBuf, cx: &mut Context<Self>) {
        let Some(p) = self.disc_patch(slot).cloned() else { return };
        if self.flow.player.discs[slot].check.status != Status::NeedsPatch || self.disc.mounting.is_some() {
            return;
        }
        if self.flow.player.dry_run {
            return self.show_toast(self.text().test_picker, cx);
        }
        let ok = cx.background_spawn({
            let path = path.clone();
            async move { discpatch::patch_ok(&path, &p) }
        });
        cx.spawn(async move |this, cx| {
            let ok = ok.await;
            let _ = this.update(cx, |view, cx| {
                view.disc.patch = Some((slot, path.clone(), ok));
                if ok {
                    view.mount_start(slot, path, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn mount_start(&mut self, slot: usize, patch: PathBuf, cx: &mut Context<Self>) {
        let Some(p) = self.disc_patch(slot).cloned() else { return };
        // two patches dropped one after the other: one image at a time
        if self.disc.mounting.is_some() {
            return;
        }
        let prog = Arc::new(Progress::default());
        self.disc.mounting = Some(prog.clone());
        self.flow.modal = Some(Modal::Mounting);
        self.flow.act_focus = 0;
        let (cue, game_dir) = (self.flow.player.discs[slot].cue.clone(), self.flow.player.game_dir.clone());
        let work = cx.background_spawn(async move { discpatch::mount(&cue, &patch, &game_dir, &p, &prog) });
        cx.spawn(async move |this, cx| {
            // the bar moves while the image is made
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
            let _ = this.update(cx, |view, cx| view.mount_done(slot, result, cx));
        })
        .detach();
    }

    fn mount_done(&mut self, slot: usize, result: Result<(PathBuf, String), MountError>, cx: &mut Context<Self>) {
        let t = self.text();
        self.disc.mounting = None;
        self.flow.modal = None;
        let why = match result {
            Ok((cue, stamp)) => {
                self.disc.patch = None;
                let (check, _) = player::check_slot(&self.game, &cue, slot, &stamp, true);
                self.flow.player.set_checked(&self.game, slot, &cue, check, &stamp);
                self.show_toast(t.mount_done, cx);
                self.focus_act(Act::Next);
                self.build_menu();
                return;
            }
            Err(MountError::Cancelled) => return self.show_toast(t.mount_stopped, cx),
            Err(e) => self.mount_reason(&e, slot),
        };
        self.flow.modal = Some(Modal::Message { title: t.mount_title, text: fill(t.mount_failed, &[("why", &why)]).into() });
    }

    pub(super) fn mount_reason(&self, e: &MountError, slot: usize) -> String {
        let t = self.text();
        let file = self.disc_patch(slot).map_or("", |p| p.file.as_str());
        match e {
            MountError::NotSource => fill(t.mount_not_source, &[("file", file)]),
            MountError::BadPatch => fill(t.mount_bad_patch, &[("file", file)]),
            MountError::BadImage => t.mount_bad_image.into(),
            MountError::Read => t.mount_read.into(),
            MountError::Write(dir) => {
                let size = self.disc_patch(slot).map_or(String::new(), |p| super::text::size_text(p.image_size, self.lang()));
                fill(t.mount_write, &[("dir", &dir.display().to_string()), ("size", &size)])
            }
            MountError::Cancelled => t.mount_stopped.into(),
        }
    }

    pub(super) fn mount_stop(&mut self) {
        if let Some(prog) = &self.disc.mounting {
            prog.cancel.store(true, Ordering::Relaxed);
        }
    }

    /// The dialog while the image is made: what it does now, and its bar.
    pub(super) fn mounting_body(&self, p: &Palette) -> (SharedString, Option<Stateful<Div>>) {
        let t = self.text();
        let (phase, part) = self.disc.mounting.as_ref().map_or((0, 0.), |prog| {
            (prog.phase.load(Ordering::Relaxed).clamp(0, 2) as usize, prog.permille.load(Ordering::Relaxed) as f32 / 1000.)
        });
        let dir = discpatch::image_dir(&self.flow.player.game_dir).display().to_string();
        let note = fill(t.mount_note, &[("dir", &dir)]);
        let extra = div().id("mounting").mt(px(18.)).child(progress_bar(p, part)).child(div().mt(px(10.)).text_color(p.muted).child(note));
        (t.mount_phase[phase].into(), Some(extra))
    }

    /// The disc's line when the patch is about: being read, or what is missing.
    pub(super) fn disc_patch_line(&self, check: &DiscCheck, slot: usize) -> Option<String> {
        let t = self.text();
        if self.disc.checking.contains(&slot) {
            return Some(t.disc_checking.into());
        }
        let p = self.disc_patch(slot)?;
        let label = if self.lang() == super::text::Lang::Pt { &p.label.pt } else { &p.label.en };
        match check.status {
            Status::NeedsPatch => Some(fill(t.disc_needs_patch, &[("label", label), ("file", &p.file)])),
            Status::OtherRelease => Some(fill(t.disc_other_release, &[("serial", &check.serial)])),
            _ => None,
        }
    }

    /// One labelled file field with Browse; a file dropped on it is chosen too.
    pub(super) fn file_row(
        &self,
        p: &Palette,
        act: Act,
        label: String,
        path: Option<String>,
        empty: &'static str,
        on_drop: impl Fn(&mut Self, PathBuf, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> Div {
        let id: ElementId = match act {
            Act::Patch(slot) => ("patch-field", slot).into(),
            Act::Disc(slot) => ("disc-field", slot).into(),
            _ => "file-field".into(),
        };
        let t = self.text();
        let text: SharedString = path.clone().unwrap_or_else(|| empty.into()).into();
        let line = p.primary;
        div()
            .flex()
            .items_center()
            .gap(px(14.))
            .child(div().w(px(90.)).child(label))
            .child(
                div()
                    .id(id)
                    .flex_1()
                    .min_w_0()
                    .h(px(44.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .bg(p.field)
                    .border_1()
                    .border_color(p.border)
                    .text_color(if path.is_none() { p.muted } else { p.foreground })
                    .drag_over::<ExternalPaths>(move |s, _, _, _| s.border_color(line))
                    .on_drop(cx.listener(move |view, paths: &ExternalPaths, _, cx| {
                        if let Some(f) = paths.paths().first() {
                            on_drop(view, f.clone(), cx);
                            cx.notify();
                        }
                    }))
                    .child(div().w_full().whitespace_nowrap().overflow_hidden().text_ellipsis_middle().child(text)),
            )
            .child(self.button(p, act, t.browse, Kind::Normal, cx))
    }

    /// `--state` 41 to 48 for the photos, on a game with a [[disc]] patch: the
    /// translated disc, the other release asking for its patch, a wrong patch,
    /// another release, the image being made, made, failed, the disc being read.
    pub(super) fn show_disc_state(&mut self, n: u32) {
        let t = self.text();
        self.open_setup(super::flow::Step::Disc);
        let Some(p) = self.disc_patch(0).cloned() else { return };
        let game_dir = self.flow.player.game_dir.clone();
        let check = |status| DiscCheck { status, serial: self.game.disc[0].serial.clone(), boot: String::new(), detail: String::new(), ra_hash: String::new(), tracks: 1, disc: 1 };
        let other = PathBuf::from(r"D:\PS1\Vanguard Sortie II (Japan) (v1.1)\Vanguard Sortie II (Japan) (v1.1).cue");
        let (cue, status) = match n {
            41 => (PathBuf::from(r"D:\PS1\Vanguard Sortie II (English Extended).cue"), Status::Ok),
            44 => (PathBuf::from(r"D:\PS1\Vanguard Sortie II (Europe).cue"), Status::OtherRelease),
            46 => (discpatch::image_cue(&game_dir, &p), Status::Ok),
            _ => (other, Status::NeedsPatch),
        };
        self.flow.player.discs[0] = player::Disc { cue, check: check(status) };
        let patch = self.flow.player.discs[0].cue.with_file_name(&p.file);
        match n {
            42 => self.focus_act(Act::Patch(0)),
            43 => {
                self.disc.patch = Some((0, patch.with_file_name("FM2_ENG_v1.0.xdelta"), false));
                self.focus_act(Act::Patch(0));
            }
            45 => {
                self.disc.patch = Some((0, patch, true));
                let prog = Arc::new(Progress::default());
                prog.phase.store(1, Ordering::Relaxed);
                prog.permille.store(420, Ordering::Relaxed);
                self.disc.mounting = Some(prog);
                self.flow.modal = Some(Modal::Mounting);
                self.flow.act_focus = 0;
            }
            46 => {
                self.flow.toast = Some(t.mount_done.into());
                self.focus_act(Act::Next);
            }
            47 => {
                self.disc.patch = Some((0, patch, true));
                let why = self.mount_reason(&MountError::NotSource, 0);
                self.flow.modal = Some(Modal::Message { title: t.mount_title, text: fill(t.mount_failed, &[("why", &why)]).into() });
            }
            48 => self.disc.checking = vec![0],
            _ => {}
        }
    }
}
