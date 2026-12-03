//! Saves & backup: the player's folders (each opens in Explorer), moving them
//! into a cloud folder as the old launchers did (saves.rs), dated copies of the
//! saves and restoring one; and the setup's Backup step.

use super::flow::{Act, Modal, Step};
use super::panels::{Kind, window_frame};
use super::text::{Lang, fill, move_reason};
use super::theme::{Palette, pixel_size};
use super::{LauncherView, Screen};
use crate::saves::{self, BACKUPS, Copy, CopyError, Counts};
use crate::userdata::{self, Cloud};
use crate::platform;
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

#[derive(Default)]
pub struct SavesState {
    /// --cloud-home: a stand-in home for the cloud folders (tests).
    pub(crate) cloud_home: Option<PathBuf>,
    clouds: Vec<Cloud>,
    /// 0 this PC, 1..=clouds, then another folder.
    choice: usize,
    other: Option<PathBuf>,
    /// 0 saves and screenshots, 1 saves, 2 screenshots.
    what: usize,
    /// The folders being moved.
    moving: bool,
    /// A copy being made or restored.
    copying: bool,
    counts: Counts,
    copies: Vec<Copy>,
    /// The copy the Restore question is about.
    asked: usize,
    scroll: ScrollHandle,
}

/// Where the folders go: the saves', the screenshots' and the cloud's name for the ini.
struct Plan {
    saves: PathBuf,
    shots: PathBuf,
    cloud: String,
}

impl LauncherView {
    fn backups_dir(&self) -> PathBuf {
        self.flow.player.udir.join(BACKUPS)
    }

    fn def_saves(&self) -> PathBuf {
        self.flow.player.udir.join("Saves")
    }

    fn def_shots(&self) -> PathBuf {
        self.flow.player.udir.join("Screenshots")
    }

    fn choices(&self) -> usize {
        self.saves.clouds.len() + 2
    }

    fn choice_name(&self, k: usize) -> String {
        let t = self.text();
        match k {
            0 => t.backup_this_pc.into(),
            k if k <= self.saves.clouds.len() => self.saves.clouds[k - 1].name.into(),
            _ => self.saves.other.as_ref().and_then(|o| o.file_name()).map_or_else(|| t.backup_other.into(), |n| n.to_string_lossy().into_owned()),
        }
    }

    /// `<cloud>\<user_dir>`: where the folders go for choice `k` (None: this PC, or no folder picked).
    fn choice_base(&self, k: usize) -> Option<PathBuf> {
        let root = match k {
            0 => return None,
            k if k <= self.saves.clouds.len() => self.saves.clouds[k - 1].root.clone(),
            _ => self.saves.other.clone()?,
        };
        Some(root.join(&self.game.game.user_dir))
    }

    /// The rows show what is now: the cloud named in the ini, and which folders are away.
    fn saves_sync(&mut self) {
        self.saves.clouds = userdata::find_clouds(self.saves.cloud_home.as_deref());
        let p = &self.flow.player;
        let named = p.ini.get("paths", "cloud").unwrap_or("").to_owned();
        self.saves.choice = 0;
        if !named.is_empty() {
            self.saves.choice = match self.saves.clouds.iter().position(|c| c.name == named) {
                Some(i) => i + 1,
                // a cloud no longer found is no folder to move into
                None => {
                    self.saves.other = Some(PathBuf::from(&named)).filter(|o| o.is_absolute());
                    self.saves.clouds.len() + 1
                }
            };
        }
        let own = p.files_own_dir();
        let saves_away = own && !saves::same_dir(&p.saves_dir(), &self.def_saves());
        let shots_away = own && !saves::same_dir(&p.shots_dir(), &self.def_shots());
        self.saves.what = if saves_away && !shots_away { 1 } else if shots_away && !saves_away { 2 } else { 0 };
    }

    fn saves_plan(&self) -> Option<Plan> {
        let base = self.choice_base(self.saves.choice);
        if self.saves.choice > 0 && base.is_none() {
            return None;
        }
        let away = |not: usize| base.as_ref().filter(|_| self.saves.what != not);
        let cloud = match self.saves.choice {
            0 => String::new(),
            k if k <= self.saves.clouds.len() => self.saves.clouds[k - 1].name.into(),
            _ => self.saves.other.as_ref().map(|o| o.to_string_lossy().into_owned()).unwrap_or_default(),
        };
        Some(Plan {
            saves: away(2).map_or_else(|| self.def_saves(), |b| b.join("Saves")),
            shots: away(1).map_or_else(|| self.def_shots(), |b| b.join("Screenshots")),
            cloud,
        })
    }

    fn saves_changed(&self) -> bool {
        let p = &self.flow.player;
        p.files_own_dir() && self.saves_plan().is_some_and(|plan| !saves::same_dir(&plan.saves, &p.saves_dir()) || !saves::same_dir(&plan.shots, &p.shots_dir()))
    }

    pub(super) fn open_saves(&mut self, cx: &mut Context<Self>) {
        self.screen = Screen::Saves;
        self.flow.act_focus = 0;
        self.saves.scroll.scroll_to_item(0);
        self.saves_sync();
        self.saves_count(cx);
    }

    /// The setup's Backup step opens.
    pub(super) fn backup_enter(&mut self) {
        self.saves_sync();
    }

    /// What is in the folders, counted off the window's thread.
    fn saves_count(&mut self, cx: &mut Context<Self>) {
        let p = &self.flow.player;
        let (saves, shots, udir) = (p.saves_dir(), p.shots_dir(), p.udir.clone());
        cx.spawn(async move |this, cx| {
            let c = cx.background_spawn(async move { saves::counts(&saves, &shots, &udir) }).await;
            let _ = this.update(cx, |view, cx| {
                view.saves.counts = c;
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn saves_acts(&self) -> Vec<Act> {
        let mut acts: Vec<Act> = (0..4).map(Act::SavesOpen).collect();
        acts.extend(self.backup_rows());
        acts.extend([Act::SavesCopy, Act::SavesRestore]);
        if self.saves.moving || self.saves_changed() {
            acts.push(Act::SavesApply);
        }
        acts
    }

    /// The Back up to and What rows, when the files can move.
    fn backup_rows(&self) -> Vec<Act> {
        match () {
            _ if !self.flow.player.files_own_dir() || self.saves.moving => vec![],
            _ if self.saves.choice > 0 => vec![Act::SavesWhere, Act::SavesWhat],
            _ => vec![Act::SavesWhere],
        }
    }

    pub(super) fn setup_backup_acts(&self) -> Vec<Act> {
        let mut acts = self.backup_rows();
        acts.extend([Act::Back, Act::Next]);
        acts
    }

    pub(super) fn restore_acts(&self) -> Vec<Act> {
        let mut acts: Vec<Act> = (0..self.saves.copies.len()).map(Act::RestoreItem).collect();
        acts.extend([Act::RestoreFolder, Act::RestoreBack]);
        acts
    }

    /// ←→ on Back up to and What.
    pub(super) fn saves_change(&mut self, act: Act, delta: isize) {
        let n = self.choices() as isize;
        match act {
            Act::SavesWhere => self.saves.choice = (self.saves.choice as isize + delta).rem_euclid(n) as usize,
            Act::SavesWhat => self.saves.what = (self.saves.what as isize + delta).rem_euclid(3) as usize,
            _ => {}
        }
    }

    pub(super) fn saves_act(&mut self, act: Act, cx: &mut Context<Self>) {
        let t = self.text();
        match act {
            Act::SavesOpen(i) => {
                let p = &self.flow.player;
                let dir = match i {
                    0 | 1 => p.saves_dir(),
                    2 => p.shots_dir(),
                    _ => p.udir.clone(),
                };
                if p.dry_run {
                    return self.show_toast(t.test_picker, cx);
                }
                let _ = std::fs::create_dir_all(&dir);
                cx.open_with_system(&dir);
            }
            // Confirm on Another folder… picks it
            Act::SavesWhere if self.saves.choice == self.choices() - 1 => self.pick_backup_folder(cx),
            Act::SavesWhere => self.saves_change(act, 1),
            Act::SavesWhat => self.saves_change(act, 1),
            Act::SavesApply => self.saves_apply(cx),
            Act::SavesCopy => self.saves_copy(cx),
            Act::SavesRestore => {
                self.saves.copies = saves::copies(&self.backups_dir());
                self.screen = Screen::SavesRestore;
                self.flow.act_focus = 0;
                self.saves.scroll.scroll_to_item(0);
            }
            Act::RestoreItem(_) if self.saves_busy() => {}
            Act::RestoreItem(i) => {
                if self.game_running() {
                    return self.show_toast(t.close_game_first, cx);
                }
                self.saves.asked = i;
                self.flow.modal = Some(Modal::Restore);
                self.focus_act(Act::RestoreCancel);
            }
            Act::RestoreCancel => {
                self.flow.modal = None;
                self.focus_act(Act::RestoreItem(self.saves.asked));
            }
            Act::RestoreGo => {
                self.flow.modal = None;
                self.saves_restore(cx);
            }
            Act::RestoreFolder => {
                if self.flow.player.dry_run {
                    return self.show_toast(t.test_picker, cx);
                }
                let dir = self.backups_dir();
                let _ = std::fs::create_dir_all(&dir);
                cx.open_with_system(&dir);
            }
            Act::RestoreBack => self.restore_leave(),
            _ => {}
        }
    }

    /// A move, a copy or a restore at work: one at a time.
    fn saves_busy(&self) -> bool {
        self.saves.moving || self.saves.copying
    }

    pub(super) fn restore_leave(&mut self) {
        self.screen = Screen::Saves;
        self.saves.scroll.scroll_to_item(0);
        self.focus_act(Act::SavesRestore);
    }

    /// Another folder…: Windows' folder dialog; kept only when one is chosen.
    fn pick_backup_folder(&mut self, cx: &mut Context<Self>) {
        let t = self.text();
        if self.flow.player.dry_run {
            return self.show_toast(t.test_picker, cx);
        }
        let (title, hwnd, start) = (t.pick_backup_title, self.flow.hwnd, self.saves.other.clone());
        let (tx, rx) = futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            let _ = tx.send(platform::pick_folder(hwnd, title, start.as_deref()));
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Some(dir)) = rx.await {
                let _ = this.update(cx, |view, cx| {
                    view.saves.other = Some(dir);
                    view.saves.choice = view.choices() - 1;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Moves the folders as the rows say (the setup's Next too); the game must be closed.
    pub(super) fn saves_apply(&mut self, cx: &mut Context<Self>) {
        let t = self.text();
        if self.saves_busy() || !self.saves_changed() {
            return;
        }
        if self.game_running() {
            return self.show_toast(t.close_game_first, cx);
        }
        if self.flow.player.dry_run {
            return self.show_toast(t.test_moves, cx);
        }
        let Some(plan) = self.saves_plan() else { return };
        let p = &self.flow.player;
        let (saves_now, shots_now, home_saves, home_shots) = (p.saves_dir(), p.shots_dir(), self.def_saves(), self.def_shots());
        let (to_saves, to_shots) = (plan.saves.clone(), plan.shots.clone());
        self.saves.moving = true;
        // whether the saves moved, and how the rest went
        let work = cx.background_spawn(async move {
            match saves::move_one(&saves_now, &to_saves, &home_saves) {
                Ok(()) => (true, saves::move_one(&shots_now, &to_shots, &home_shots)),
                Err(e) => (false, Err(e)),
            }
        });
        cx.spawn(async move |this, cx| {
            let (saves_moved, result) = work.await;
            let _ = this.update(cx, |view, cx| view.saves_moved(plan, saves_moved, result, cx));
        })
        .detach();
    }

    /// The settings follow the folders that moved, all or only the saves; a stop
    /// half way leaves each file in one place or the other, never lost.
    fn saves_moved(&mut self, plan: Plan, saves_moved: bool, result: Result<(), String>, cx: &mut Context<Self>) {
        let t = self.text();
        self.saves.moving = false;
        if saves_moved {
            let (def_saves, def_shots) = (self.def_saves(), self.def_shots());
            let p = &mut self.flow.player;
            let _ = crate::files::memcard_dir_save(&p.udir, &plan.saves);
            if result.is_ok() {
                let shots = if saves::same_dir(&plan.shots, &def_shots) { String::new() } else { plan.shots.to_string_lossy().into_owned() };
                p.ini.set("paths", "screenshots", &shots);
            }
            let home = saves::same_dir(&p.saves_dir(), &def_saves) && saves::same_dir(&p.shots_dir(), &def_shots);
            p.ini.set("paths", "cloud", if home { "" } else { &plan.cloud });
            p.save(&self.game);
            if result.is_ok() {
                let name = self.choice_name(self.saves.choice);
                self.show_toast(if home { t.files_on_pc.to_owned() } else { fill(t.backed_up_in, &[("cloud", &name)]) }, cx);
            }
        }
        if let Err(why) = result {
            self.flow.modal = Some(Modal::Message { title: t.saves, text: move_reason(&why, self.lang()).into() });
        }
        self.saves_sync();
        self.saves_count(cx);
    }

    fn saves_copy(&mut self, cx: &mut Context<Self>) {
        let t = self.text();
        if self.saves_busy() {
            return;
        }
        if self.flow.player.dry_run {
            return self.show_toast(t.test_moves, cx);
        }
        let (saves, backups) = (self.flow.player.saves_dir(), self.backups_dir());
        self.saves.copying = true;
        cx.spawn(async move |this, cx| {
            let r = cx.background_spawn(async move { saves::make_copy(&saves, &backups) }).await;
            let _ = this.update(cx, |view, cx| {
                view.saves.copying = false;
                let t = view.text();
                let lang = view.lang();
                match r {
                    Ok(c) => view.show_toast(fill(t.copy_done, &[("name", &copy_date(&c.name, lang))]), cx),
                    Err(CopyError::Nothing) => view.show_toast(t.copy_nothing, cx),
                    Err(e) => view.flow.modal = Some(Modal::Message { title: t.saves, text: copy_error(&e, lang).into() }),
                }
            });
        })
        .detach();
    }

    fn saves_restore(&mut self, cx: &mut Context<Self>) {
        let t = self.text();
        if self.flow.player.dry_run {
            return self.show_toast(t.test_moves, cx);
        }
        let Some(copy) = self.saves.copies.get(self.saves.asked).cloned() else { return };
        let (saves, backups) = (self.flow.player.saves_dir(), self.backups_dir());
        self.saves.copying = true;
        cx.spawn(async move |this, cx| {
            let name = copy.name.clone();
            let r = cx.background_spawn(async move { saves::restore(&copy, &saves, &backups) }).await;
            let _ = this.update(cx, |view, cx| {
                view.saves.copying = false;
                let t = view.text();
                let lang = view.lang();
                view.saves.copies = saves::copies(&view.backups_dir());
                match r {
                    Ok(_) => view.show_toast(fill(t.restored, &[("date", &copy_date(&name, lang))]), cx),
                    Err(e) => view.flow.modal = Some(Modal::Message { title: t.saves, text: copy_error(&e, lang).into() }),
                }
                view.saves_count(cx);
            });
        })
        .detach();
    }

    /// The focused row's help, under the rows.
    fn saves_help(&self) -> &'static str {
        let t = self.text();
        match self.focused_act() {
            Some(Act::SavesOpen(_) | Act::RestoreFolder) => t.help_open,
            Some(Act::SavesWhere) if self.saves.clouds.is_empty() => t.help_where_none,
            Some(Act::SavesWhere) => t.help_where_clouds,
            Some(Act::SavesWhat) => t.help_what,
            Some(Act::SavesCopy) => t.help_copy,
            Some(Act::SavesRestore | Act::RestoreItem(_)) => t.help_restore,
            Some(Act::SavesApply) => t.help_apply,
            _ => "",
        }
    }

    /// Under the Backup rows: the files moving, or where they are kept.
    fn backup_note(&self) -> Option<(String, bool)> {
        let t = self.text();
        let p = &self.flow.player;
        if !p.files_own_dir() {
            return Some((t.help_not_own.into(), false));
        }
        if self.saves.moving {
            return Some((t.note_moving.into(), true));
        }
        let docs = userdata::cloud_holding(&self.saves.clouds, &p.udir);
        match (docs, self.saves.choice) {
            (Some(c), 0) => Some((fill(t.note_docs_cloud, &[("cloud", c.name)]), false)),
            (_, k) if k > 0 => Some((t.note_cloud.into(), false)),
            _ => None,
        }
    }

    fn backup_row_elements(&self, p: &Palette, scale: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = self.text();
        let mut rows = Vec::new();
        for act in self.backup_rows() {
            let row = match act {
                Act::SavesWhere => {
                    let sub = match self.choice_base(self.saves.choice) {
                        Some(b) => b.display().to_string(),
                        None if self.saves.clouds.is_empty() => t.backup_only_pc.into(),
                        None => fill(t.backup_found, &[("list", &self.saves.clouds.iter().map(|c| c.name).collect::<Vec<_>>().join(", "))]),
                    };
                    self.mod_row(p, scale, act, t.backup_where.into(), Some((sub, false)), self.choice_name(self.saves.choice).into(), true, cx)
                }
                _ => self.mod_row(p, scale, act, t.backup_what.into(), None, t.backup_whats[self.saves.what].into(), true, cx),
            };
            rows.push(row.into_any_element());
        }
        if let Some((note, warn)) = self.backup_note() {
            // under the rows' labels; alone (no rows: a game not installed), under the title
            let pl = if rows.is_empty() { 0. } else { 44. };
            rows.push(div().mt(px(6.)).pl(px(pl)).text_size(pixel_size(15., scale)).text_color(if warn { p.warning } else { p.muted }).child(note).into_any_element());
        }
        rows
    }

    fn count_line(&self, i: usize) -> String {
        let t = self.text();
        let c = &self.saves.counts;
        let when = c.cards_changed.map(|w| changed_when(w, self.lang())).unwrap_or_default();
        let (k, one, many) = match i {
            0 => (c.cards, t.saves_one_card, t.saves_cards),
            1 => (c.states, t.saves_one_state, t.saves_states),
            2 => (c.shots, t.saves_one_shot, t.saves_shots),
            _ if c.settings.is_empty() => return t.saves_none.into(),
            // the mockup's line: the files by name
            _ => return c.settings.join(", "),
        };
        match k {
            0 => t.saves_none.into(),
            1 => fill(one, &[("when", &when)]),
            _ => fill(many, &[("n", &k.to_string()), ("when", &when)]),
        }
    }

    pub(super) fn render_saves(&self, p: &Palette, scale: f32, cx: &mut Context<Self>) -> AnyElement {
        let t = self.text();
        let pl = &self.flow.player;
        let lead = if pl.files_own_dir() { t.saves_lead } else { t.saves_lead_here };
        let mut rows = vec![div().mb(px(6.)).text_size(pixel_size(15., scale)).text_color(p.muted).child(fill(lead, &[("path", &pl.udir.display().to_string())])).into_any_element()];
        for i in 0..4 {
            let value = format!("{} ›", t.saves_open);
            rows.push(self.mod_row(p, scale, Act::SavesOpen(i), t.saves_rows[i].into(), Some((self.count_line(i), false)), value.into(), false, cx).into_any_element());
        }
        rows.push(self.h2(p, scale, t.step_backup).mt(px(16.)).into_any_element());
        rows.extend(self.backup_row_elements(p, scale, cx));
        let body = div().size_full().flex().flex_col().child(self.scroll_rows(p, scale, "saves-rows", &self.saves.scroll, rows, self.saves_help().into()));
        let mut buttons = vec![self.button(p, Act::SavesCopy, t.copy_now, Kind::Normal, cx), self.button(p, Act::SavesRestore, t.restore_copy, Kind::Normal, cx)];
        if self.saves.moving || self.saves_changed() {
            buttons.push(self.button(p, Act::SavesApply, if self.saves.moving { t.saves_moving } else { t.saves_apply }, Kind::Primary, cx));
        }
        window_frame(p, "saves-window", self.window_content(p, scale, t.saves.into(), None, body, buttons))
    }

    pub(super) fn render_restore(&self, p: &Palette, scale: f32, cx: &mut Context<Self>) -> AnyElement {
        let t = self.text();
        let lang = self.lang();
        let dir = self.backups_dir().display().to_string();
        let mut rows = vec![div().mb(px(6.)).text_size(pixel_size(15., scale)).text_color(p.muted).child(fill(t.restore_lead, &[("path", &dir)])).into_any_element()];
        if self.saves.copies.is_empty() {
            rows.push(div().pl(px(44.)).pt(px(10.)).text_color(p.muted).child(t.restore_none).into_any_element());
        }
        for (i, c) in self.saves.copies.iter().enumerate() {
            let files = if c.files == 1 { t.restore_one_file.to_owned() } else { fill(t.restore_files, &[("n", &c.files.to_string())]) };
            let value = format!("{} ›", t.restore_go);
            rows.push(self.mod_row(p, scale, Act::RestoreItem(i), copy_date(&c.name, lang).into(), Some((files, false)), value.into(), false, cx).into_any_element());
        }
        let body = div().size_full().flex().flex_col().child(self.scroll_rows(p, scale, "restore-rows", &self.saves.scroll, rows, self.saves_help().into()));
        let buttons = vec![self.button(p, Act::RestoreFolder, t.saves_open, Kind::Normal, cx), self.button(p, Act::RestoreBack, t.back, Kind::Primary, cx)];
        window_frame(p, "restore-window", self.window_content(p, scale, t.restore_title.into(), None, body, buttons))
    }

    /// The Restore question's text.
    pub(super) fn restore_text(&self) -> SharedString {
        let t = self.text();
        let date = self.saves.copies.get(self.saves.asked).map(|c| copy_date(&c.name, self.lang())).unwrap_or_default();
        fill(t.restore_ask, &[("date", &date)]).into()
    }

    /// Keeps the focused row in view: its place among the scrolling rows.
    pub(super) fn saves_follow(&self) {
        let setup = self.screen == Screen::Setup;
        let k = match self.focused_act() {
            Some(Act::SavesOpen(i) | Act::RestoreItem(i)) => i + 1,
            Some(Act::SavesWhere) if setup => 2,
            Some(Act::SavesWhat) if setup => 3,
            Some(Act::SavesWhere) => 6,
            Some(Act::SavesWhat) => 7,
            _ => return,
        };
        self.saves.scroll.scroll_to_item(k);
    }

    /// The setup's Backup step: where the files are, and the same two rows.
    pub(super) fn setup_backup_body(&self, p: &Palette, scale: f32, cx: &mut Context<Self>) -> Div {
        let t = self.text();
        let path = self.flow.player.udir.display().to_string();
        let mut rows = vec![
            div().child(t.setup_backup_lead).into_any_element(),
            div().mt(px(10.)).mb(px(10.)).px(px(12.)).py(px(8.)).border_1().border_color(p.border).text_size(pixel_size(15., scale)).child(path).into_any_element(),
        ];
        rows.extend(self.backup_row_elements(p, scale, cx));
        rows.push(div().mt(px(10.)).pl(px(44.)).text_size(pixel_size(15., scale)).text_color(p.muted).child(t.setup_backup_note).into_any_element());
        self.scroll_rows(p, scale, "backup-rows", &self.saves.scroll, rows, self.saves_help().into())
    }

    /// `--state` 36 to 40 for the photos, nothing written: Saves with made-up
    /// clouds and counts, the files moving, the copies, the Restore question,
    /// the setup's Backup step.
    pub(super) fn show_saves_state(&mut self, n: u32) {
        let fake = |view: &mut Self| {
            let home = view.flow.player.udir.clone();
            view.saves.clouds = vec![
                Cloud { name: "OneDrive", root: home.join("OneDrive") },
                Cloud { name: "Dropbox", root: home.join("Dropbox") },
            ];
            view.saves.counts = Counts { cards: 2, cards_changed: Some(SystemTime::now() - Duration::from_secs(86_400)), states: 12, shots: 48, settings: ["config.ini", "input.ini", "keybinds.ini", "launcher.ini", "settings.toml"].map(String::from).to_vec() };
            view.saves.copies = ["2026-12-02 20.15.30", "2026-11-28 09.02.11", "2026-11-20 22.47.05"]
                .iter()
                .enumerate()
                .map(|(i, name)| Copy { dir: home.join(BACKUPS).join(name), name: (*name).into(), files: 14 - i })
                .collect();
        };
        if n == 40 {
            self.open_setup(Step::Backup);
            fake(self);
            self.saves.choice = 1;
            return;
        }
        self.screen = Screen::Saves;
        self.flow.act_focus = 0;
        fake(self);
        self.saves.choice = 1;
        match n {
            37 => {
                self.saves.moving = true;
                self.focus_act(Act::SavesCopy);
            }
            38 | 39 => {
                self.screen = Screen::SavesRestore;
                if n == 39 {
                    self.saves.asked = 1;
                    self.flow.modal = Some(Modal::Restore);
                    self.focus_act(Act::RestoreCancel);
                }
            }
            _ => self.focus_act(Act::SavesWhere),
        }
        self.saves_follow();
        self.flow.follow_frames = 2;
    }
}

/// A copy's name as a date: 02/12/2026 20:15, or 2026-12-02 20:15.
pub fn copy_date(name: &str, lang: Lang) -> String {
    let Some([y, m, d, h, mi]) = saves::stamp_fields(name) else { return name.into() };
    match lang {
        Lang::Pt => format!("{d:02}/{m:02}/{y} {h:02}:{mi:02}"),
        Lang::En => format!("{y}-{m:02}-{d:02} {h:02}:{mi:02}"),
    }
}

/// When a memory card changed: today, yesterday, or its date.
fn changed_when(when: SystemTime, lang: Lang) -> String {
    let t = lang.text();
    let day = |s: SystemTime| saves::local_day(s);
    let now = SystemTime::now();
    match day(when) {
        Some(d) if Some(d) == day(now) => t.saves_today.into(),
        Some(d) if Some(d) == day(now - Duration::from_secs(86_400)) => t.saves_yesterday.into(),
        Some([y, m, dd]) => {
            let date = if lang == Lang::Pt { format!("{dd:02}/{m:02}/{y}") } else { format!("{y}-{m:02}-{dd:02}") };
            fill(t.saves_on, &[("date", &date)])
        }
        None => String::new(),
    }
}

fn copy_error(e: &CopyError, lang: Lang) -> String {
    let t = lang.text();
    match e {
        CopyError::Nothing => t.copy_nothing.into(),
        CopyError::Write(path) => fill(t.copy_failed, &[("path", &path.display().to_string())]),
        CopyError::Restore { file, before: None } => fill(t.restore_failed, &[("file", &file.display().to_string())]),
        CopyError::Restore { file, before: Some(b) } => {
            fill(t.restore_failed_before, &[("file", &file.display().to_string()), ("before", &copy_date(b, lang))])
        }
    }
}
