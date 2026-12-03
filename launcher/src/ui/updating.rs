//! The Update dialog (looking for a release, downloading it, putting it over
//! the game folder, opening again) and the save states' re-stamp window.

use super::flow::{Act, Modal};
use super::panels::{Kind, progress_bar, window_frame};
use super::text::{fill, size_text, update_error, backup_error};
use super::theme::{Palette, pixel_size};
use super::{LauncherView, Screen};
use crate::states::{self, BackupError, Manifest, Scan};
use crate::update::{self, Check, Progress, Release};
use futures::future::{Either, select};
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::time::Duration;

const POLL: Duration = Duration::from_millis(250);

#[derive(Default)]
pub struct Updater {
    /// --update-api: a test server in place of GitHub.
    pub api: Option<String>,
    checking: bool,
    /// The menu asked: the check that is out shows its answer.
    manual: bool,
    /// The dialog came up by itself once.
    asked: bool,
    pub release: Option<Release>,
    job: Job,
    /// Save states that still carry a mark the installed version can renew.
    pub installed: usize,
    restamp: Option<Restamp>,
}

#[derive(Default)]
enum Job {
    #[default]
    Idle,
    Download(Arc<Progress>),
    /// Downloaded; the player is told what happens to the save states.
    Confirm { manifest: Manifest, scan: Scan },
    Apply { total: usize, copied: Arc<AtomicUsize> },
    Failed(Fail),
}

enum Fail {
    Update(update::Error),
    Backup(BackupError),
}

#[derive(Default)]
struct Counts {
    done: AtomicUsize,
    ok: AtomicUsize,
    failed: AtomicUsize,
    cancel: AtomicBool,
}

#[derive(Clone, PartialEq)]
enum Phase {
    Run,
    Done,
    /// None: cancelled; else the copy could not be made.
    Stopped(Option<BackupError>),
}

struct Restamp {
    phase: Phase,
    counts: Arc<Counts>,
    total: usize,
    old: usize,
}

impl Updater {
    /// Between Update and the new files being in place.
    fn busy(&self) -> bool {
        matches!(self.job, Job::Download(_) | Job::Apply { .. })
    }

    /// The game folder is being written: the window stays open.
    pub fn applying(&self) -> bool {
        matches!(self.job, Job::Apply { .. })
    }

    pub fn restamping(&self) -> bool {
        self.restamp.as_ref().is_some_and(|r| r.phase == Phase::Run)
    }
}

/// Runs `job` off the window's thread, redrawing while it works.
fn watched<R: Send + Unpin + 'static>(
    cx: &mut Context<LauncherView>,
    job: impl FnOnce() -> R + Send + 'static,
    then: impl FnOnce(&mut LauncherView, R, &mut Context<LauncherView>) + 'static,
) {
    cx.spawn(async move |this, cx| {
        let mut task = cx.background_spawn(async move { job() });
        let result = loop {
            match select(task, cx.background_executor().timer(POLL)).await {
                Either::Left((result, _)) => break result,
                Either::Right((_, rest)) => task = rest,
            }
            if this.update(cx, |_, cx| cx.notify()).is_err() {
                return;
            }
        };
        let _ = this.update(cx, |view, cx| {
            then(view, result, cx);
            cx.notify();
        });
    })
    .detach();
}

fn counted(one: &str, many: &str, n: usize) -> String {
    if n == 1 { one.to_owned() } else { fill(many, &[("n", &n.to_string())]) }
}

impl LauncherView {
    /// A dev folder is never written over: the package, or a test.
    pub(super) fn offers_update(&self) -> bool {
        let p = &self.flow.player;
        self.game.update.is_some() && (p.package || p.dry_run || self.upd.api.is_some())
    }

    /// `manual`: asked from the menu, so every answer is shown.
    pub(super) fn check_start(&mut self, manual: bool, cx: &mut Context<Self>) {
        if self.upd.busy() || self.game.update.is_none() {
            return;
        }
        self.upd.manual |= manual;
        if self.upd.checking {
            return;
        }
        self.upd.checking = true;
        let (game, api) = (self.game.clone(), self.upd.api.clone());
        watched(
            cx,
            move || update::check(&game, super::flow::version(), api.as_deref()),
            |view, result, cx| view.checked(result, cx),
        );
    }

    fn checked(&mut self, result: Result<Check, update::Error>, cx: &mut Context<Self>) {
        self.upd.checking = false;
        let manual = std::mem::take(&mut self.upd.manual);
        if manual {
            // the answer takes the place of "Looking for a new version"
            self.flow.toast = None;
        }
        let free = self.flow.modal.is_none() && !self.flow.launching;
        match result {
            Ok(Check::Available(release)) => {
                self.upd.release = Some(release);
                self.build_menu();
                let unasked = !self.upd.asked && self.screen == Screen::Title && !self.game_running();
                if free && (manual || unasked) {
                    self.upd.asked = true;
                    self.show_update(if manual { Act::UpdateGo } else { Act::UpdateLater });
                }
            }
            Ok(Check::Latest) => {
                self.upd.release = None;
                self.build_menu();
                if manual {
                    self.show_toast(self.text().update_latest, cx);
                }
            }
            Err(e) => {
                if manual && free {
                    let text = update_error(&e, self.lang());
                    self.flow.modal = Some(Modal::Message { title: self.text().update_title, text: text.into() });
                    self.flow.act_focus = 0;
                }
            }
        }
    }

    fn show_update(&mut self, focus: Act) {
        self.flow.modal = Some(Modal::Update);
        self.focus_act(focus);
    }

    /// The menu's Update.
    pub(super) fn open_update(&mut self, cx: &mut Context<Self>) {
        if self.upd.release.is_some() {
            return self.show_update(Act::UpdateGo);
        }
        self.check_start(true, cx);
        self.show_toast(self.text().update_checking, cx);
    }

    pub(super) fn update_acts(&self) -> Vec<Act> {
        match self.upd.job {
            Job::Download(_) => vec![Act::UpdateLater],
            Job::Apply { .. } => vec![],
            _ => vec![Act::UpdateLater, Act::UpdateGo],
        }
    }

    /// Later, Not now, and the download's Cancel.
    pub(super) fn update_later(&mut self) {
        match &self.upd.job {
            // the dialog stays and says so once the download has stopped
            Job::Download(progress) => progress.cancel.store(true, Relaxed),
            Job::Apply { .. } => {}
            _ => {
                self.upd.job = Job::Idle;
                self.flow.modal = None;
            }
        }
    }

    /// Update, Try again, Update and re-stamp.
    pub(super) fn update_go(&mut self, cx: &mut Context<Self>) {
        let t = self.text();
        if self.upd.busy() {
            return;
        }
        if self.game_running() {
            return self.show_toast(t.close_game_first, cx);
        }
        // the install kit is reading and writing the same files
        if self.installing() {
            return self.show_toast(t.wait_install, cx);
        }
        if self.flow.player.dry_run {
            return self.show_toast(t.update_test, cx);
        }
        if matches!(self.upd.job, Job::Confirm { .. }) {
            return self.apply_start(cx);
        }
        let Some(release) = self.upd.release.clone() else { return };
        let progress = Arc::new(Progress::default());
        self.upd.job = Job::Download(progress.clone());
        self.flow.act_focus = 0;
        let (game, dir) = (self.game.clone(), self.flow.player.game_dir.clone());
        let theirs = progress.clone();
        watched(
            cx,
            move || update::fetch(&game, crate::game::UPDATE_KEY, super::flow::version(), &dir, &release, &theirs),
            move |view, result, cx| {
                // a Cancel that came while the package was being unpacked
                let result = if progress.cancel.load(Relaxed) { result.and(Err(update::Error::Cancelled)) } else { result };
                view.downloaded(result, cx);
            },
        );
    }

    fn downloaded(&mut self, result: Result<(), update::Error>, cx: &mut Context<Self>) {
        if let Err(e) = result {
            self.upd.job = Job::Failed(Fail::Update(e));
            return self.focus_act(Act::UpdateGo);
        }
        let p = &self.flow.player;
        let manifest = states::manifest_read(&update::unpacked(&self.game, &p.game_dir).join("update_manifest.txt"));
        let scan = states::scan(&p.saves_dir(), &manifest);
        let nothing_to_say = scan.restamp.is_empty() && scan.old.is_empty();
        self.upd.job = Job::Confirm { manifest, scan };
        if nothing_to_say {
            self.apply_start(cx);
        } else {
            self.focus_act(Act::UpdateGo);
        }
    }

    /// Copies the save states, puts the new files in place, opens again.
    fn apply_start(&mut self, cx: &mut Context<Self>) {
        let Job::Confirm { manifest, scan } = std::mem::take(&mut self.upd.job) else { return };
        // asked now: the update renames the running exe
        let me = std::env::current_exe().ok();
        let files: Vec<String> = scan.restamp.iter().chain(&scan.old).cloned().collect();
        let copied = Arc::new(AtomicUsize::new(0));
        self.upd.job = Job::Apply { total: files.len(), copied: copied.clone() };
        let (game, dir, saves) = (self.game.clone(), self.flow.player.game_dir.clone(), self.flow.player.saves_dir());
        let job = move || -> Result<(), Fail> {
            if !files.is_empty() {
                states::backup(&saves, &files, &copied).map_err(Fail::Backup)?;
            }
            update::apply(&game, &dir).map_err(Fail::Update)?;
            if !scan.restamp.is_empty() {
                // a failure leaves the menu's "Re-stamp states" to do it
                let _ = states::set_pending(&dir, &manifest);
            }
            Ok(())
        };
        watched(cx, job, move |view, result, cx| match result {
            Err(e) => {
                view.upd.job = Job::Failed(e);
                view.focus_act(Act::UpdateGo);
            }
            Ok(()) => {
                view.upd.job = Job::Idle;
                let opened = me.is_some_and(|me| {
                    let mut next = std::process::Command::new(me);
                    next.arg("--updated").arg("--game-dir").arg(&view.flow.player.game_dir);
                    if let Some(api) = &view.upd.api {
                        next.arg("--update-api").arg(api);
                    }
                    next.spawn().is_ok()
                });
                if opened {
                    cx.quit();
                } else {
                    // this launcher goes on over the new files: the menu builds before it plays
                    view.upd.release = None;
                    view.flow.player.load(&view.game);
                    view.read_unread_discs(cx);
                    view.flow.install_step = view.flow.player.needs_install(&view.game);
                    view.rescan_states();
                    view.flow.modal = Some(Modal::Message { title: view.text().update_title, text: view.text().update_reopen.into() });
                    view.flow.act_focus = 0;
                }
            }
        });
    }

    pub(super) fn update_dialog(&self, p: &Palette, cx: &mut Context<Self>) -> (SharedString, SharedString, Option<Stateful<Div>>, Vec<Stateful<Div>>) {
        let t = self.text();
        let release = self.upd.release.clone().unwrap_or_default();
        let version = update::short_version(&release.version).to_owned();
        let title = fill(t.update_head, &[("name", &self.game.game.name), ("v", &version)]);
        let info = fill(t.update_info, &[("v", update::short_version(super::flow::version())), ("size", &size_text(release.size, self.lang()))]);
        let line = |text: String| div().mb(px(6.)).child(text);
        let content = match &self.upd.job {
            Job::Download(progress) => {
                let permille = progress.permille.load(Relaxed);
                let label = if permille >= 1000 { t.update_placing } else { t.update_downloading };
                div().child(progress_bar(p, permille as f32 / 1000.)).child(div().mt(px(10.)).child(label))
            }
            Job::Apply { total, copied } => {
                let done = copied.load(Relaxed);
                let (label, part) = if done < *total { (t.update_copying, done as f32 / *total as f32) } else { (t.update_placing, 1.0) };
                div().child(progress_bar(p, part)).child(div().mt(px(10.)).child(label))
            }
            Job::Confirm { scan, .. } => {
                let (n, old) = (scan.restamp.len(), scan.old.len());
                div()
                    .child(div().mb(px(8.)).text_color(p.warning).child(t.update_code_changed))
                    .children((n > 0).then(|| line(counted(t.update_restamp_one, t.update_restamp_many, n))))
                    .children((old > 0).then(|| line(counted(t.update_old_one, t.update_old_many, old))))
                    .child(line(t.update_rebuild.into()))
                    .child(div().text_color(p.muted).child(t.update_memcard))
            }
            _ => {
                // shortcut: the notes' first nine lines without their markdown; a scrolling view if a release needs more
                let notes: Vec<String> = release
                    .notes
                    .lines()
                    .map(|l| l.replace(['#', '*', '\r'], "").trim().to_owned())
                    .filter(|l| !l.is_empty())
                    .take(9)
                    .collect();
                if notes.is_empty() {
                    div().text_color(p.muted).child(t.update_no_notes)
                } else {
                    div().children(notes.into_iter().map(|l| div().truncate().child(l)))
                }
            }
        };
        let after = match &self.upd.job {
            Job::Failed(Fail::Update(e)) => Some(div().text_color(p.danger).child(update_error(e, self.lang()))),
            Job::Failed(Fail::Backup(e)) => Some(div().text_color(p.danger).child(backup_error(e, self.lang()))),
            Job::Idle => Some(div().text_color(p.muted).child(t.update_after)),
            _ => None,
        };
        let extra = div()
            .id("update-box")
            .mt(px(18.))
            .child(div().p(px(14.)).bg(p.field).border_1().border_color(p.border).child(content))
            .children(after.map(|a| a.mt(px(14.))));

        let confirm = matches!(self.upd.job, Job::Confirm { .. });
        let go = match &self.upd.job {
            Job::Failed(_) => t.try_again,
            Job::Confirm { scan, .. } if !scan.restamp.is_empty() => t.update_and_restamp,
            _ => t.update,
        };
        let later = if confirm { t.update_not_now } else { t.update_later };
        let buttons = match self.upd.job {
            Job::Download(_) => vec![self.button(p, Act::UpdateLater, t.cancel, Kind::Normal, cx)],
            _ => {
                // while the files are put in place neither does anything
                let off = if self.upd.applying() { 0.4 } else { 1.0 };
                vec![
                    self.button(p, Act::UpdateLater, later, Kind::Normal, cx).opacity(off),
                    self.button(p, Act::UpdateGo, go, Kind::Primary, cx).opacity(off),
                ]
            }
        };
        (title.into(), info.into(), Some(extra), buttons)
    }

    // ---- save states ------------------------------------------------------------

    /// Counts the states the installed version can renew, for the menu.
    pub(super) fn rescan_states(&mut self) {
        let p = &self.flow.player;
        let m = states::manifest_read(&p.game_dir.join("update_manifest.txt"));
        self.upd.installed = states::scan(&p.saves_dir(), &m).restamp.len();
        self.build_menu();
    }

    /// `copy_first`: from the menu, with the installed version's mark; else the
    /// re-stamp an update left to do, its copy already made.
    pub(super) fn restamp_start(&mut self, copy_first: bool, cx: &mut Context<Self>) {
        if self.upd.restamping() {
            return;
        }
        if self.installing() {
            return self.show_toast(self.text().wait_install, cx);
        }
        let dir = self.flow.player.game_dir.clone();
        let pending = states::pending(&dir);
        let m = if copy_first { states::manifest_read(&dir.join("update_manifest.txt")) } else { pending.clone() };
        if m.hash == 0 {
            return;
        }
        if self.flow.player.dry_run {
            return self.show_toast(self.text().test_no_write, cx);
        }
        // an interrupted run has its copy: a new one would hold only what is left
        let copy = copy_first && pending.hash != m.hash;
        let saves = self.flow.player.saves_dir();
        let scan = states::scan(&saves, &m);
        let counts = Arc::new(Counts::default());
        self.upd.restamp = Some(Restamp { phase: Phase::Run, counts: counts.clone(), total: scan.restamp.len(), old: scan.old.len() });
        self.screen = Screen::Restamp;
        self.flow.act_focus = 0;
        let job = move || -> Result<bool, BackupError> {
            if copy {
                let files: Vec<String> = scan.restamp.iter().chain(&scan.old).cloned().collect();
                states::backup(&saves, &files, &AtomicUsize::new(0))?;
            }
            let _ = states::set_pending(&dir, &m);
            for rel in &scan.restamp {
                if counts.cancel.load(Relaxed) {
                    return Ok(false);
                }
                match states::restamp(&saves.join(rel), &m) {
                    1 => counts.ok.fetch_add(1, Relaxed),
                    -1 => counts.failed.fetch_add(1, Relaxed),
                    _ => 0,
                };
                counts.done.fetch_add(1, Relaxed);
            }
            states::clear_pending(&dir);
            Ok(true)
        };
        watched(cx, job, |view, result, _| {
            if let Some(r) = &mut view.upd.restamp {
                r.phase = match result {
                    Ok(true) => Phase::Done,
                    Ok(false) => Phase::Stopped(None),
                    Err(e) => Phase::Stopped(Some(e)),
                };
            }
            view.flow.act_focus = usize::MAX; // the last button
            view.rescan_states();
        });
    }

    pub(super) fn restamp_acts(&self) -> Vec<Act> {
        match self.upd.restamp.as_ref().map(|r| &r.phase) {
            Some(Phase::Run) => vec![Act::RestampCancel],
            Some(Phase::Done) => vec![Act::OpenCopy, Act::PutBack, Act::RestampContinue],
            Some(Phase::Stopped(_)) => vec![Act::RestampBack, Act::RestampRetry],
            None => vec![],
        }
    }

    pub(super) fn restamp_act(&mut self, act: Act, cx: &mut Context<Self>) {
        let t = self.text();
        match act {
            Act::RestampCancel => {
                if let Some(r) = &self.upd.restamp {
                    r.counts.cancel.store(true, Relaxed);
                }
            }
            Act::RestampRetry => {
                let copy = matches!(self.upd.restamp.as_ref().map(|r| &r.phase), Some(Phase::Stopped(Some(_))));
                self.restamp_start(copy, cx);
            }
            Act::OpenCopy => {
                let copy = self.flow.player.saves_dir().join(states::BACKUP);
                if copy.is_dir() {
                    cx.open_with_system(&copy);
                } else {
                    self.show_toast(t.no_copy, cx);
                }
            }
            Act::PutBack => {
                if self.flow.player.dry_run {
                    return self.show_toast(t.test_no_write, cx);
                }
                // shortcut: copied on the window's thread; a second at most for a few dozen states
                match states::restore(&self.flow.player.saves_dir()) {
                    n if n < 0 => self.show_toast(t.no_copy, cx),
                    n => self.show_toast(counted(t.put_back_one, t.put_back_many, n as usize), cx),
                }
                self.rescan_states();
            }
            _ => self.restamp_leave(),
        }
    }

    /// Back to the title, but not while states are being written.
    pub(super) fn restamp_leave(&mut self) {
        if !self.upd.restamping() {
            self.upd.restamp = None;
            self.screen = Screen::Title;
        }
    }

    pub(super) fn render_restamp(&self, p: &Palette, scale: f32, cx: &mut Context<Self>) -> AnyElement {
        let t = self.text();
        let mut body = div();
        let mut buttons = Vec::new();
        if let Some(r) = &self.upd.restamp {
            let n = |a: &AtomicUsize| a.load(Relaxed);
            match &r.phase {
                Phase::Run => {
                    let done = n(&r.counts.done);
                    let of = fill(t.restamp_progress, &[("x", &done.to_string()), ("y", &r.total.to_string())]);
                    body = body
                        .child(self.h2(p, scale, t.restamp_h2))
                        .child(div().mb(px(22.)).child(t.restamp_lead))
                        .child(progress_bar(p, done as f32 / r.total.max(1) as f32))
                        .child(div().mt(px(10.)).child(of));
                    buttons.push(self.button(p, Act::RestampCancel, t.cancel, Kind::Normal, cx));
                }
                Phase::Done => {
                    let mut parts = vec![counted(t.restamped_one, t.restamped_many, n(&r.counts.ok))];
                    if r.old > 0 {
                        parts.push(fill(t.restamped_old, &[("n", &r.old.to_string())]));
                    }
                    if n(&r.counts.failed) > 0 {
                        parts.push(fill(t.restamped_failed, &[("n", &n(&r.counts.failed).to_string())]));
                    }
                    let mut row = |act, label, note| {
                        div()
                            .mt(px(18.))
                            .flex()
                            .items_center()
                            .gap(px(20.))
                            .child(self.button(p, act, label, Kind::Normal, cx).min_w(px(280.)).flex_shrink_0())
                            .child(div().flex_1().min_w_0().text_color(p.muted).child(note))
                    };
                    body = body
                        .child(self.h2(p, scale, t.install_done_h2))
                        .child(t.restamp_done_lead)
                        .child(div().mt(px(18.)).mb(px(10.)).text_size(pixel_size(20., scale)).child(format!("{}.", parts.join("; "))))
                        .child(row(Act::OpenCopy, t.open_copy, t.open_copy_note))
                        .child(row(Act::PutBack, t.put_back, t.put_back_note));
                    buttons.push(self.button(p, Act::RestampContinue, t.continue_, Kind::Primary, cx));
                }
                Phase::Stopped(why) => {
                    let why = why.as_ref().map_or_else(|| t.restamp_stopped.to_owned(), |e| backup_error(e, self.lang()));
                    body = body.child(self.h2(p, scale, t.restamp_h2)).child(div().text_color(p.danger).child(why));
                    buttons.push(self.button(p, Act::RestampBack, t.back, Kind::Normal, cx));
                    buttons.push(self.button(p, Act::RestampRetry, t.try_again, Kind::Primary, cx));
                }
            }
        }
        let title: SharedString = t.update_title.into();
        window_frame(p, "restamp-window", self.window_content(p, scale, title, None, body, buttons))
    }

    /// `--state 14..=18`: the Update screens, nothing fetched or written.
    pub(super) fn show_update_state(&mut self, n: u32) {
        let notes = "## What is new\n- Saves can be backed up in a cloud folder.\n- The launcher updates itself.";
        let version = if n == 15 { "1.2.0" } else { "1.1.0" };
        if n <= 16 {
            self.upd.release = Some(Release { version: version.into(), notes: notes.into(), size: 23 << 20, ..Default::default() });
        }
        match n {
            14 => self.show_update(Act::UpdateGo),
            15 => {
                let scan = Scan { restamp: vec![String::new(); 37], old: vec![String::new(); 3] };
                self.upd.job = Job::Confirm { manifest: Manifest::default(), scan };
                self.show_update(Act::UpdateGo);
            }
            16 => self.upd.installed = 5,
            17 | 18 => {
                let counts = Counts::default();
                let done = if n == 17 { 12 } else { 37 };
                counts.done.store(done, Relaxed);
                counts.ok.store(done, Relaxed);
                let phase = if n == 17 { Phase::Run } else { Phase::Done };
                self.upd.restamp = Some(Restamp { phase, counts: Arc::new(counts), total: 37, old: 3 });
                self.screen = Screen::Restamp;
                self.flow.act_focus = usize::MAX;
            }
            _ => {}
        }
        self.build_menu();
    }
}
