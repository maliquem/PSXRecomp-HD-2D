//! What the launcher does, behind the Setup and More windows and the menu's
//! Play: the disc, the languages, the kit's install, starting the game and
//! uninstalling. Each control on those windows is an `Act`; keyboard, pad and
//! mouse all move one focus through the list `acts()` gives.

use super::account::Field;
use super::text::{Lang, fill};
use super::{LangChoice, LauncherView, MenuItem, Screen};
use crate::disc::Status;
use crate::files;
use crate::kit::{self, Progress};
use crate::pad::Nav;
use crate::platform::{self, HiddenProcess};
use crate::player::Player;
use crate::userdata;
use gpui_kit::*;
use std::path::PathBuf;
use std::process::Child;
use std::time::{Duration, Instant};

const POLL: Duration = Duration::from_millis(250);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Act {
    Disc(usize),
    /// The patch for a disc in the release its [[disc]] patch turns into the game's.
    Patch(usize),
    MountStop,
    GameLang,
    LauncherLang,
    Back,
    Next,
    Install,
    Details,
    CancelInstall,
    OpenLog,
    Retry,
    Finish,
    Uninstall,
    DeleteAll,
    UninstallCancel,
    UninstallGo,
    MessageOk,
    ClashCancel,
    ClashBoth,
    ClashSwap,
    UpdateLater,
    UpdateGo,
    RestampCancel,
    RestampContinue,
    RestampBack,
    RestampRetry,
    OpenCopy,
    PutBack,
    ManualLang,
    Chapter(usize),
    /// The manual's text, scrolled by Up and Down.
    ManualText,
    RaSignIn,
    RaOn,
    RaFilter,
    /// An achievement, by its place in the set.
    RaItem(usize),
    RaRetry,
    RaGamePage,
    RaSignOut,
    CreateAccount,
    LoginCancel,
    LoginGo,
    /// A text field: it takes the keyboard while focused.
    Field(Field),
    /// More's way into the Steam window.
    SteamOpen,
    /// One of the five art kinds (steam::ART_KINDS).
    SteamArt(usize),
    SteamStarts,
    SteamAdd,
    /// Launcher art: 0 background, 1 logo.
    ArtRow(usize),
    ArtFile(usize),
    ArtReset,
    ArtApply,
    /// A disc patch's row (hacks::ALL).
    Hack(usize),
    JpDisc,
    ModsReadme,
    ModsPage,
    ModsFolder,
    ReadmeFolder,
    ReadmeHack(usize),
    ReadmeAgain,
    ReadmeBack,
    /// The setup's Mods step: a patch's page.
    SetupHack(usize),
    ModsChoose,
    UncCancel,
    UncGo,
    BuildStop,
    HdOn,
    HdReplacements,
    HdDump,
    HdOpen,
    HdChange,
    /// Saves & backup: a folder's row (0 memory cards, 1 save states, 2 screenshots, 3 settings).
    SavesOpen(usize),
    SavesWhere,
    SavesWhat,
    SavesCopy,
    SavesRestore,
    SavesApply,
    /// A copy in the Restore list.
    RestoreItem(usize),
    RestoreFolder,
    RestoreBack,
    RestoreCancel,
    RestoreGo,
}

impl Act {
    pub fn id(self) -> ElementId {
        match self {
            Act::Disc(slot) => ("disc", slot).into(),
            Act::Patch(slot) => ("patch", slot).into(),
            Act::RaItem(i) => ("ra-item", i).into(),
            Act::SteamArt(k) => ("steam-art", k).into(),
            Act::ArtRow(k) => ("art-row", k).into(),
            Act::ArtFile(k) => ("art-file", k).into(),
            Act::Hack(k) => ("hack", k).into(),
            Act::ReadmeHack(k) => ("readme-hack", k).into(),
            Act::SetupHack(k) => ("setup-hack", k).into(),
            Act::SavesOpen(k) => ("saves-open", k).into(),
            Act::RestoreItem(k) => ("restore-item", k).into(),
            other => format!("{other:?}").into(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    Disc,
    Language,
    Mods,
    Achievements,
    Backup,
    Steam,
    Install,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Phase {
    Ready,
    Run,
    Fail(SharedString),
    /// Minutes it took.
    Done(u64),
}

pub struct Install {
    pub phase: Phase,
    process: Option<HiddenProcess>,
    pub percent: f32,
    pub status: SharedString,
    error: Option<String>,
    pub log: Vec<SharedString>,
    pub details: bool,
    started: Instant,
    _poll: Option<Task<()>>,
}

impl Install {
    fn new(phase: Phase) -> Install {
        Install {
            phase,
            process: None,
            percent: 0.0,
            status: SharedString::default(),
            error: None,
            log: Vec::new(),
            details: false,
            started: Instant::now(),
            _poll: None,
        }
    }
}

pub enum Modal {
    Uninstall { delete_all: bool },
    Message { title: &'static str, text: SharedString },
    /// A Controls key that another row of the tab already has.
    KeyClash { tab: usize, row: usize, other: usize, sc: i32, mods: i32, takes: bool },
    /// The new release (updating.rs).
    Update,
    /// Signing in to RetroAchievements (account.rs).
    Login,
    /// Before Uncensored goes on for good (mods.rs).
    Uncensored,
    /// The disc with the patches being made (mods.rs).
    Building,
    /// The game's image being made from the other release (discpatch.rs).
    Mounting,
    /// Before a copy of the saves is restored (saves.rs).
    Restore,
}

struct Running {
    child: Child,
    started: Instant,
    hidden: bool,
    _poll: Task<()>,
}

pub struct Flow {
    pub player: Player,
    pub(super) hwnd: isize,
    pub step: usize,
    pub act_focus: usize,
    pub modal: Option<Modal>,
    pub install: Install,
    /// The Install step is on the list (the game needs it, or a test shows it).
    pub install_step: bool,
    pub launching: bool,
    game_run: Option<Running>,
    pub toast: Option<SharedString>,
    toast_count: u64,
    /// `--install CUE`: say how it went and quit.
    pub quit_after_install: bool,
    /// `--uninstall`: Cancel quits too.
    pub uninstall_cli: bool,
    /// None while it is being counted.
    pub installed_size: Option<u64>,
    /// Frames left in which the focused row is scrolled into view again (follow).
    pub follow_frames: u8,
}

impl Flow {
    pub fn new(player: Player, hwnd: isize, install_step: bool) -> Flow {
        Flow {
            player,
            hwnd,
            step: 0,
            act_focus: 0,
            modal: None,
            install: Install::new(Phase::Ready),
            install_step,
            launching: false,
            game_run: None,
            toast: None,
            toast_count: 0,
            quit_after_install: false,
            uninstall_cli: false,
            installed_size: None,
            follow_frames: 0,
        }
    }
}

/// This launcher's version, as Installed apps and the About line show it.
pub fn version() -> &'static str {
    option_env!("PSX_LAUNCHER_VERSION").filter(|v| !v.is_empty()).unwrap_or(env!("CARGO_PKG_VERSION"))
}

impl LauncherView {
    pub fn steps(&self) -> Vec<Step> {
        let mut steps = vec![Step::Disc];
        if self.game.game_language.is_some() {
            steps.push(Step::Language);
        }
        if self.has_patches() {
            steps.push(Step::Mods);
        }
        if self.ra_game().is_some() {
            steps.push(Step::Achievements);
        }
        steps.push(Step::Backup);
        steps.push(Step::Steam);
        if self.flow.install_step {
            steps.push(Step::Install);
        }
        steps
    }

    pub fn step(&self) -> Step {
        let steps = self.steps();
        steps[self.flow.step.min(steps.len() - 1)]
    }

    /// The controls that take focus, in order.
    pub fn acts(&self) -> Vec<Act> {
        if let Some(modal) = &self.flow.modal {
            return match modal {
                Modal::Uninstall { .. } => {
                    let mut acts = if self.flow.player.files_own_dir() { vec![Act::DeleteAll] } else { vec![] };
                    acts.extend([Act::UninstallCancel, Act::UninstallGo]);
                    acts
                }
                Modal::Message { .. } => vec![Act::MessageOk],
                Modal::KeyClash { .. } => vec![Act::ClashCancel, Act::ClashBoth, Act::ClashSwap],
                Modal::Update => self.update_acts(),
                Modal::Login => self.login_acts(),
                Modal::Uncensored => vec![Act::UncCancel, Act::UncGo],
                Modal::Building => vec![Act::BuildStop],
                Modal::Mounting => vec![Act::MountStop],
                Modal::Restore => vec![Act::RestoreCancel, Act::RestoreGo],
            };
        }
        if self.flow.launching {
            return vec![];
        }
        match self.screen {
            Screen::More => [Act::SteamOpen, Act::Uninstall].into_iter().filter(|&a| a != Act::Uninstall || self.can_uninstall()).collect(),
            Screen::Steam => self.steam_acts(false),
            Screen::Art => self.art_acts(),
            Screen::Mods => self.mods_acts(),
            Screen::ModsReadme => self.readme_acts(),
            Screen::Saves => self.saves_acts(),
            Screen::SavesRestore => self.restore_acts(),
            Screen::Setup => match self.step() {
                Step::Disc => {
                    let mut acts = Vec::new();
                    for (slot, d) in self.flow.player.discs.iter().enumerate() {
                        acts.push(Act::Disc(slot));
                        if d.check.status == Status::NeedsPatch {
                            acts.push(Act::Patch(slot));
                        }
                    }
                    acts.push(Act::Back);
                    if self.flow.player.disc_ok() {
                        acts.push(Act::Next);
                    }
                    acts
                }
                Step::Language => {
                    let mut acts = if self.game.game_language.is_some() { vec![Act::GameLang] } else { vec![] };
                    acts.extend([Act::LauncherLang, Act::Back, Act::Next]);
                    acts
                }
                Step::Achievements if self.ra.signed_in() => vec![Act::Back, Act::Next],
                Step::Achievements => vec![Act::Field(Field::RaUser), Act::Field(Field::RaPass), Act::LoginGo, Act::Back, Act::Next],
                Step::Steam => self.steam_acts(true),
                Step::Mods => self.setup_mods_acts(),
                Step::Backup => self.setup_backup_acts(),
                Step::Install => match self.flow.install.phase {
                    Phase::Ready => vec![Act::Back, Act::Install],
                    Phase::Run => vec![Act::Details, Act::CancelInstall],
                    Phase::Fail(_) => vec![Act::OpenLog, Act::Retry],
                    Phase::Done(_) => vec![Act::Finish],
                },
            },
            Screen::Restamp => self.restamp_acts(),
            Screen::Manual => self.manual_acts(),
            Screen::Achievements => self.achievements_acts(),
            _ => vec![],
        }
    }

    pub fn focused_act(&self) -> Option<Act> {
        let acts = self.acts();
        acts.get(self.flow.act_focus.min(acts.len().saturating_sub(1))).copied()
    }

    pub(super) fn focus_act(&mut self, act: Act) {
        if let Some(i) = self.acts().iter().position(|&a| a == act) {
            self.flow.act_focus = i;
        }
    }

    /// Uninstalling is offered on an installed game only (a dev folder's
    /// files are not the package's), and in test runs, where nothing is removed.
    pub fn can_uninstall(&self) -> bool {
        self.flow.player.package || self.flow.player.dry_run
    }

    pub(super) fn flow_nav(&mut self, input: Nav, cx: &mut Context<Self>) {
        let windowed = self.flow.modal.is_none() && !self.flow.launching;
        if windowed && self.screen == Screen::Manual && self.manual_nav(input, cx) {
            return;
        }
        let n = self.acts().len();
        let focused = self.focused_act();
        match input {
            Nav::Left | Nav::Right if matches!(focused, Some(Act::GameLang | Act::LauncherLang)) => {
                self.change_lang(focused.unwrap(), if input == Nav::Left { -1 } else { 1 });
            }
            Nav::Left | Nav::Right if matches!(focused, Some(Act::RaOn | Act::RaFilter)) => {
                self.achievements_change(focused.unwrap(), if input == Nav::Left { -1 } else { 1 }, cx);
            }
            Nav::Left | Nav::Right if matches!(focused, Some(Act::ArtRow(_))) => {
                if let Some(Act::ArtRow(k)) = focused {
                    self.art_change(k, if input == Nav::Left { -1 } else { 1 }, cx);
                }
            }
            Nav::Left | Nav::Right if matches!(focused, Some(Act::Hack(_) | Act::HdOn | Act::HdReplacements | Act::HdDump)) => {
                // a patch whose files are not there opens its page on Confirm only
                let missing = matches!(focused, Some(Act::Hack(i)) if !self.mods_found(i));
                if !missing {
                    self.mods_change(focused.unwrap(), cx);
                }
            }
            Nav::Left | Nav::Right if matches!(focused, Some(Act::SavesWhere | Act::SavesWhat)) => {
                self.saves_change(focused.unwrap(), if input == Nav::Left { -1 } else { 1 });
            }
            Nav::TabPrev | Nav::TabNext if windowed && self.screen == Screen::Mods => {
                self.mods_tab_step(if input == Nav::TabPrev { -1 } else { 1 });
            }
            Nav::Left | Nav::Right if matches!(focused, Some(Act::SteamArt(_) | Act::SteamStarts)) => {
                self.steam_change(focused.unwrap(), if input == Nav::Left { -1 } else { 1 }, cx);
            }
            Nav::Up | Nav::Left if n > 0 => self.flow.act_focus = (self.flow.act_focus.min(n - 1) + n - 1) % n,
            Nav::Down | Nav::Right if n > 0 => self.flow.act_focus = (self.flow.act_focus.min(n - 1) + 1) % n,
            Nav::Confirm => {
                if let Some(act) = focused {
                    self.act(act, cx);
                }
            }
            Nav::Back => self.flow_back(cx),
            _ => {}
        }
        if windowed {
            self.follow();
            // the help under the rows changes with the focus, and a scroll goes by
            // what the last frame measured: again in the next two frames
            self.flow.follow_frames = 2;
        }
    }

    /// Keeps the focused row of the open window in view.
    pub(super) fn follow(&self) {
        match self.screen {
            Screen::Achievements => self.ra_follow(),
            Screen::Mods | Screen::ModsReadme => self.mods_follow(),
            Screen::Saves | Screen::SavesRestore => self.saves_follow(),
            Screen::Setup => {
                self.mods_follow();
                self.saves_follow();
            }
            _ => {}
        }
    }

    fn flow_back(&mut self, cx: &mut Context<Self>) {
        if self.flow.modal.is_some() {
            let cancel = match self.flow.modal {
                Some(Modal::Message { .. }) => Act::MessageOk,
                Some(Modal::KeyClash { .. }) => Act::ClashCancel,
                Some(Modal::Update) => Act::UpdateLater,
                Some(Modal::Login) => Act::LoginCancel,
                Some(Modal::Uncensored) => Act::UncCancel,
                Some(Modal::Building) => Act::BuildStop,
                Some(Modal::Mounting) => Act::MountStop,
                Some(Modal::Restore) => Act::RestoreCancel,
                _ => Act::UninstallCancel,
            };
            return self.act(cancel, cx);
        }
        if self.flow.launching {
            return;
        }
        match (self.screen, self.step(), self.flow.install.phase.clone()) {
            (Screen::Setup, Step::Install, Phase::Run) => {}
            (Screen::Setup, Step::Install, Phase::Done(_)) => self.act(Act::Finish, cx),
            (Screen::Setup, Step::Install, Phase::Fail(_)) => {
                self.flow.install = Install::new(Phase::Ready);
                self.flow.act_focus = 1;
            }
            (Screen::Setup, ..) => self.act(Act::Back, cx),
            (Screen::Restamp, ..) => self.restamp_leave(),
            (Screen::Steam, ..) => self.open_more(cx),
            (Screen::Mods | Screen::ModsReadme, ..) => self.mods_back(),
            (Screen::SavesRestore, ..) => self.restore_leave(),
            _ => self.screen = Screen::Title,
        }
    }

    pub(super) fn act(&mut self, act: Act, cx: &mut Context<Self>) {
        self.focus_act(act);
        match act {
            Act::Disc(slot) => self.pick_disc(slot, cx),
            Act::Patch(slot) => self.pick_patch(slot, cx),
            Act::MountStop => self.mount_stop(),
            Act::GameLang | Act::LauncherLang => self.change_lang(act, 1),
            Act::Back => {
                if self.flow.step == 0 {
                    self.screen = Screen::Title;
                } else {
                    self.go_step(self.flow.step - 1);
                }
            }
            Act::Next => self.next_step(cx),
            Act::Install | Act::Retry => self.install_start(cx),
            Act::Details => self.flow.install.details = !self.flow.install.details,
            Act::CancelInstall => {
                if let Some(p) = self.flow.install.process.take() {
                    p.stop();
                }
                self.flow.install._poll = None;
                self.flow.install.phase = Phase::Fail(self.text().install_cancelled.into());
                self.flow.act_focus = 1;
            }
            Act::OpenLog => cx.open_with_system(&self.flow.player.game_dir.join("build").join("log.txt")),
            Act::Finish => {
                self.flow.install_step = self.flow.player.needs_install(&self.game);
                self.flow.install = Install::new(Phase::Ready);
                self.screen = Screen::Title;
                self.rescan_states();
            }
            Act::Uninstall => {
                self.flow.modal = Some(Modal::Uninstall { delete_all: false });
                self.focus_act(Act::UninstallCancel);
            }
            Act::DeleteAll => {
                if let Some(Modal::Uninstall { delete_all }) = &mut self.flow.modal {
                    *delete_all = !*delete_all;
                }
            }
            Act::UninstallCancel => {
                self.flow.modal = None;
                if self.flow.uninstall_cli {
                    cx.quit();
                }
                self.focus_act(Act::Uninstall);
            }
            Act::UninstallGo => self.uninstall_now(cx),
            Act::MessageOk | Act::ClashCancel => self.flow.modal = None,
            Act::ClashBoth | Act::ClashSwap => self.resolve_clash(act == Act::ClashSwap, cx),
            Act::UpdateLater => self.update_later(),
            Act::UpdateGo => self.update_go(cx),
            Act::RestampCancel | Act::RestampContinue | Act::RestampBack | Act::RestampRetry | Act::OpenCopy | Act::PutBack => {
                self.restamp_act(act, cx)
            }
            Act::ManualLang => self.manual_switch_lang(cx),
            Act::Chapter(i) => self.manual_choose(i),
            Act::ManualText => {}
            // Enter on a field: the password signs in, the others go to the next control
            Act::Field(Field::RaPass) => self.login_go(cx),
            Act::Field(_) => self.flow.act_focus += 1,
            Act::RaSignIn | Act::RaOn | Act::RaFilter | Act::RaItem(_) | Act::RaRetry | Act::RaGamePage | Act::RaSignOut | Act::CreateAccount | Act::LoginCancel | Act::LoginGo => {
                self.achievements_act(act, cx)
            }
            Act::SteamOpen | Act::SteamArt(_) | Act::SteamStarts | Act::SteamAdd => self.steam_act(act, cx),
            Act::ArtRow(_) | Act::ArtFile(_) | Act::ArtReset | Act::ArtApply => self.art_act(act, cx),
            Act::Hack(_)
            | Act::JpDisc
            | Act::ModsReadme
            | Act::ModsPage
            | Act::ModsFolder
            | Act::ReadmeFolder
            | Act::ReadmeHack(_)
            | Act::ReadmeAgain
            | Act::ReadmeBack
            | Act::SetupHack(_)
            | Act::ModsChoose
            | Act::UncCancel
            | Act::UncGo
            | Act::BuildStop
            | Act::HdOn
            | Act::HdReplacements
            | Act::HdDump
            | Act::HdOpen
            | Act::HdChange => self.mods_act(act, cx),
            Act::SavesOpen(_)
            | Act::SavesWhere
            | Act::SavesWhat
            | Act::SavesCopy
            | Act::SavesRestore
            | Act::SavesApply
            | Act::RestoreItem(_)
            | Act::RestoreFolder
            | Act::RestoreBack
            | Act::RestoreCancel
            | Act::RestoreGo => self.saves_act(act, cx),
        }
    }

    fn go_step(&mut self, step: usize) {
        self.flow.step = step;
        self.flow.act_focus = 0;
        match self.step() {
            Step::Mods => self.setup_mods_enter(),
            Step::Backup => self.backup_enter(),
            _ => {}
        }
    }

    /// Opens the Setup window at `step` (an index of `steps()`).
    pub(super) fn open_setup(&mut self, step: Step) {
        self.screen = Screen::Setup;
        let i = self.steps().iter().position(|&s| s == step).unwrap_or(0);
        self.go_step(i);
    }

    fn next_step(&mut self, cx: &mut Context<Self>) {
        let t = self.text();
        if self.step() == Step::Disc && !self.flow.player.disc_ok() {
            return self.show_toast(t.choose_disc_first, cx);
        }
        if self.step() == Step::Backup {
            self.saves_apply(cx);
        }
        if self.flow.step + 1 < self.steps().len() {
            return self.go_step(self.flow.step + 1);
        }
        // the last step without an install: setup ends here
        self.finish_setup(cx);
        self.screen = Screen::Title;
        self.build_menu();
        self.show_toast(t.all_set, cx);
    }

    /// Setup is done: kept, and the game goes into Installed apps.
    fn finish_setup(&mut self, cx: &mut Context<Self>) {
        let p = &mut self.flow.player;
        p.ini.set("launcher", "setup_done", "1");
        p.save(&self.game);
        if p.package && !p.dry_run {
            if let Err(e) = userdata::register_app(&self.game, &p.game_dir, version(), None, None) {
                let t = self.text();
                self.show_toast(if e == userdata::RegisterError::Shortcut { t.shortcut_failed } else { t.entry_failed }, cx);
            }
        }
    }

    fn change_lang(&mut self, act: Act, delta: isize) {
        if act == Act::LauncherLang {
            let choices = [LangChoice::System, LangChoice::Fixed(Lang::En), LangChoice::Fixed(Lang::Pt)];
            let i = choices.iter().position(|&c| c == self.lang_choice).unwrap_or(0) as isize;
            self.set_lang_choice(choices[(i + delta).rem_euclid(3) as usize]);
        } else if let Some(langs) = &self.game.game_language {
            let i = self.game_language() as isize;
            let next = (i + delta).rem_euclid(langs.values.len() as isize) as usize;
            self.set_game_language(next);
        }
    }

    pub fn game_language(&self) -> usize {
        self.flow.player.game_language(&self.game, self.lang() == Lang::Pt)
    }

    pub(super) fn set_game_language(&mut self, index: usize) {
        let Some(langs) = &self.game.game_language else { return };
        self.flow.player.ini.set("game", "language", &langs.values[index].id);
        self.flow.player.save(&self.game);
    }

    pub(super) fn set_lang_choice(&mut self, choice: LangChoice) {
        self.lang_choice = choice;
        self.notice = None;
        let value = match choice {
            LangChoice::System => "system",
            LangChoice::Fixed(Lang::En) => "en",
            LangChoice::Fixed(Lang::Pt) => "pt",
        };
        self.flow.player.ini.set("launcher", "language", value);
        self.flow.player.save(&self.game);
    }

    pub(super) fn show_toast(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.flow.toast = Some(text.into());
        self.flow.toast_count += 1;
        let count = self.flow.toast_count;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(3)).await;
            let _ = this.update(cx, |view, cx| {
                if view.flow.toast_count == count {
                    view.flow.toast = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn pick_disc(&mut self, slot: usize, cx: &mut Context<Self>) {
        let t = self.text();
        if self.flow.player.dry_run {
            return self.show_toast(t.test_picker, cx);
        }
        let p = &self.flow.player;
        let dir_of = |slot: usize| p.discs.get(slot).and_then(|d| d.cue.parent()).filter(|d| !d.as_os_str().is_empty()).map(PathBuf::from);
        let start = dir_of(slot).or_else(|| dir_of(0)).unwrap_or_else(|| p.game_dir.clone());
        let label = self.disc_label(slot);
        let title = fill(t.pick_title, &[("label", &label), ("name", &self.game.game.name)]);
        let (filter, hwnd) = (t.pick_filter, self.flow.hwnd);
        let (tx, rx) = futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            let _ = tx.send(platform::pick_file(hwnd, &title, filter, "*.cue", Some(&start)));
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Some(cue)) = rx.await {
                let _ = this.update(cx, |view, cx| view.disc_chosen(slot, cue, cx));
            }
        })
        .detach();
    }

    pub fn disc_label(&self, slot: usize) -> String {
        let l = &self.game.disc[slot].label;
        if self.lang() == Lang::Pt { l.pt.clone() } else { l.en.clone() }
    }

    /// Starts the kit on disc 1 and shows its progress on the Install step.
    pub(super) fn install_start(&mut self, cx: &mut Context<Self>) {
        let t = self.text();
        if self.step() != Step::Install || self.screen != Screen::Setup {
            self.flow.install_step = true;
            self.open_setup(Step::Install);
        }
        // `--install` builds only; the player still goes through setup on first open, as in the C++
        if self.flow.step + 1 == self.steps().len() && !self.flow.player.setup_done() && !self.flow.quit_after_install {
            self.finish_setup(cx);
        }
        let mut install = Install::new(Phase::Run);
        install.status = t.install_starting.into();
        self.flow.install = install;
        self.flow.act_focus = 0;
        let p = &self.flow.player;
        if p.dry_run {
            return;
        }
        let cue = p.discs.first().map(|d| d.cue.clone()).unwrap_or_default();
        match kit::start(&self.game, &p.game_dir, &cue, p.rebuild) {
            Err(()) => {
                let python = self.game.install.as_ref().map(|i| i.python.replace('/', "\\")).unwrap_or_default();
                self.install_failed(fill(t.install_no_python, &[("path", &python)]), cx);
            }
            Ok(process) => {
                self.flow.install.process = Some(process);
                self.flow.install._poll = Some(cx.spawn(async move |this, cx| {
                    loop {
                        cx.background_executor().timer(POLL).await;
                        if !this.update(cx, |view, cx| view.install_tick(cx)).unwrap_or(false) {
                            break;
                        }
                    }
                }));
            }
        }
    }

    /// One look at the kit. False once it has ended.
    fn install_tick(&mut self, cx: &mut Context<Self>) -> bool {
        let build = self.flow.player.game_dir.join("build");
        let i = &mut self.flow.install;
        // asked before reading, so the kit's last line is read even when it ends in between
        let ended = i.process.as_ref().and_then(|p| p.exit_code());
        if let Ok(bytes) = std::fs::read(build.join("progress.txt")) {
            match kit::read_progress(&String::from_utf8_lossy(&bytes)) {
                Some(Progress::Percent(pct, what)) => {
                    i.percent = pct.clamp(0.0, 100.0);
                    i.status = what.into();
                }
                Some(Progress::Error(e)) => i.error = Some(e),
                None => {}
            }
        }
        if i.details {
            let log = std::fs::read(build.join("log.txt")).unwrap_or_default();
            i.log = kit::log_tail(&log).into_iter().map(SharedString::from).collect();
        }
        cx.notify();
        let Some(code) = ended else { return true };
        i.process = None;
        let p = &mut self.flow.player;
        p.find_game_exe(&self.game);
        if code == 0 && p.game_exe.is_some() {
            kit::clear_rebuild(&p.game_dir);
            p.rebuild = None;
            let minutes = (self.flow.install.started.elapsed().as_secs() + 30) / 60;
            self.flow.install.percent = 100.0;
            self.flow.install.phase = Phase::Done(minutes.max(1));
            self.flow.act_focus = 0;
            if self.flow.quit_after_install {
                println!("install ok: {}", p.game_exe.as_ref().unwrap().display());
                cx.quit();
            } else if crate::states::pending(&p.game_dir).hash != 0 {
                // the update's save states are renewed once the new game is built
                self.flow.install = Install::new(Phase::Ready);
                self.flow.install_step = self.flow.player.needs_install(&self.game);
                self.restamp_start(false, cx);
                self.build_menu();
            }
        } else {
            let why = self.flow.install.error.take().unwrap_or_else(|| self.text().install_stopped.into());
            self.install_failed(why, cx);
        }
        false
    }

    fn install_failed(&mut self, why: String, cx: &mut Context<Self>) {
        if self.flow.quit_after_install {
            println!("install failed: {why}");
            cx.quit();
        }
        self.flow.install.phase = Phase::Fail(why.into());
        self.flow.act_focus = 1;
    }

    /// The menu's Play: install first when the game needs it, else start it.
    pub(super) fn launch(&mut self, cx: &mut Context<Self>) {
        let t = self.text();
        let disc_ok = self.flow.player.disc_ok();
        if self.flow.player.needs_install(&self.game) {
            if disc_ok {
                self.install_start(cx);
            } else {
                self.open_setup(Step::Disc);
                self.show_toast(t.choose_disc_first, cx);
            }
            return;
        }
        let Some(exe) = self.flow.player.game_exe.clone() else {
            let text = fill(t.no_exe, &[("exe", &self.game.game.exe)]);
            self.flow.modal = Some(Modal::Message { title: t.cant_play, text: text.into() });
            return;
        };
        if !disc_ok {
            self.open_setup(Step::Disc);
            return self.show_toast(t.choose_disc_first, cx);
        }
        if self.flow.player.dry_run {
            return self.show_toast(fill(t.test_start, &[("name", &self.game.game.name)]), cx);
        }
        // with disc patches on the game gets the copy made with them (made first when needed)
        if !self.mods_ready_to_play(cx) {
            return;
        }
        let patched = self.has_patches() && self.mods_choice().any();
        let language = self.game_language();
        let p = &mut self.flow.player;
        if patched {
            let _ = files::disc_path_set_mounted(&p.udir, &crate::hacks::hacked_cue(&p.game_dir));
        } else {
            let _ = files::disc_path_save(&p.udir, &p.discs[0].cue);
        }
        p.save(&self.game);
        // this launcher is the game's only one: the framework's stays off
        let _ = files::framework_launcher_off(&p.udir);
        let mut cmd = std::process::Command::new(&exe);
        cmd.arg("--no-launcher").current_dir(&p.game_dir);
        if let Some(langs) = self.game.game_language.as_ref().filter(|l| !l.env.is_empty()) {
            match langs.values[language].env.as_str() {
                "" => cmd.env_remove(&langs.env),
                value => cmd.env(&langs.env, value),
            };
        }
        let child = match cmd.spawn() {
            Ok(c) => c,
            Err(_) => {
                self.flow.modal = Some(Modal::Message { title: t.cant_play, text: t.start_failed.into() });
                return;
            }
        };
        self.flow.launching = true;
        let poll = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(POLL).await;
                if !this.update(cx, |view, cx| view.game_tick(cx)).unwrap_or(false) {
                    break;
                }
            }
        });
        self.flow.game_run = Some(Running { child, started: Instant::now(), hidden: false, _poll: poll });
    }

    /// One look at the running game. False once it has ended.
    fn game_tick(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(run) = &mut self.flow.game_run else { return false };
        let ran = run.started.elapsed();
        if !run.hidden && ran >= Duration::from_millis(1500) {
            run.hidden = true;
            platform::show_window(self.flow.hwnd, false);
        }
        let code = match run.child.try_wait() {
            Ok(Some(status)) => status.code().unwrap_or(-1),
            Ok(None) => return true,
            Err(_) => -1,
        };
        // this very call runs inside the poll task: let it end on its own
        if let Some(run) = self.flow.game_run.take() {
            run._poll.detach();
        }
        if code == 0 || ran > Duration::from_secs(8) {
            cx.quit();
            return false;
        }
        self.flow.launching = false;
        self.flow.player.load(&self.game);
        self.read_unread_discs(cx);
        // the game may have changed its Icons choice, which the hints follow
        let udir = self.flow.player.udir.clone();
        self.settings.load_controls(&udir);
        // the game may have saved states
        self.rescan_states();
        platform::show_window(self.flow.hwnd, true);
        let text = fill(self.text().closed_early, &[("code", &code.to_string())]);
        self.flow.modal = Some(Modal::Message { title: self.text().cant_play, text: text.into() });
        self.flow.act_focus = 0;
        cx.notify();
        false
    }

    pub(super) fn open_more(&mut self, cx: &mut Context<Self>) {
        self.screen = Screen::More;
        self.flow.act_focus = 0;
        self.flow.installed_size = None;
        let dir = self.flow.player.game_dir.clone();
        cx.spawn(async move |this, cx| {
            let bytes = cx.background_spawn(async move { userdata::folder_bytes(&dir) }).await;
            let _ = this.update(cx, |view, cx| {
                view.flow.installed_size = Some(bytes);
                cx.notify();
            });
        })
        .detach();
    }

    fn uninstall_now(&mut self, cx: &mut Context<Self>) {
        let t = self.text();
        let delete_all = matches!(self.flow.modal, Some(Modal::Uninstall { delete_all: true }));
        if self.flow.player.dry_run {
            return self.show_toast(t.test_nothing_removed, cx);
        }
        if !self.can_uninstall() {
            return;
        }
        if self.flow.game_run.is_some() {
            return self.show_toast(t.close_game_first, cx);
        }
        // the kit would go on writing into what is being removed
        if let Some(kit) = self.flow.install.process.take() {
            kit.stop();
        }
        let p = &self.flow.player;
        let Ok(me) = std::env::current_exe() else { return };
        userdata::unregister_app(&self.game, None, None);
        userdata::remove_installed(&self.game, &p.game_dir, &me);
        if delete_all && p.files_own_dir() {
            userdata::remove_folder(&p.udir);
        }
        // this launcher goes after it closes, and the game folder with it when empty
        userdata::remove_after_exit(&me, &[p.game_dir.join("launcher"), p.game_dir.clone()]);
        cx.quit();
    }

    /// The main menu for where the player is: Install until the game is
    /// built, Play after.
    pub(super) fn build_menu(&mut self) {
        let p = &self.flow.player;
        let first = if !p.setup_done() || p.needs_install(&self.game) { MenuItem::Install } else { MenuItem::Play };
        let restamp = self.upd.installed > 0 && !p.needs_install(&self.game);
        let mut menu = vec![first, MenuItem::Settings, MenuItem::LauncherArt, MenuItem::Controls];
        if self.game.manual.is_some() {
            menu.push(MenuItem::Manual);
        }
        if restamp {
            menu.push(MenuItem::Restamp);
        }
        if self.offers_update() {
            menu.push(MenuItem::Update);
        }
        if self.has_patches() || self.has_textures() {
            menu.push(MenuItem::Mods);
        }
        if self.ra_game().is_some() {
            menu.push(MenuItem::Achievements);
        }
        menu.extend([MenuItem::Saves, MenuItem::More, MenuItem::Quit]);
        let focused = self.menu.get(self.menu_focus).copied();
        self.menu = menu;
        self.menu_focus = focused.and_then(|f| self.menu.iter().position(|&m| m == f)).unwrap_or(0);
    }

    /// What the launcher does on opening, before the player touches anything.
    pub fn startup(&mut self, play: bool, cx: &mut Context<Self>) {
        let p = &self.flow.player;
        if p.package && !p.dry_run && userdata::is_registered(&self.game, None) {
            // the entry in Installed apps follows the version that runs
            let _ = userdata::register_app(&self.game, &p.game_dir, version(), None, None);
        }
        // an image not known yet is read first, off the window's thread
        if self.read_unread_discs(cx) {
            self.disc.resume = Some(play);
        } else {
            self.start_with_discs(play, cx);
        }
        self.rescan_states();
        // not for a --uninstall or --install run, and not over the first setup
        // a test run asks only the --update-api server, and downloads nothing
        let ask = self.offers_update() && (!self.flow.player.dry_run || self.upd.api.is_some());
        if ask && self.screen != Screen::Setup && !self.flow.launching {
            self.check_start(false, cx);
        }
    }

    /// The start that depends on the discs: the setup, a pending rebuild, Play.
    pub(super) fn start_with_discs(&mut self, play: bool, cx: &mut Context<Self>) {
        let p = &self.flow.player;
        if !p.setup_done() {
            self.open_setup(Step::Disc);
        } else if p.rebuild.is_some() && p.disc_ok() && self.flow.install_step {
            // an update brought new code: build it before anything else
            self.install_start(cx);
        } else if p.rebuild.is_none() && p.game_exe.is_some() && crate::states::pending(&p.game_dir).hash != 0 && !p.dry_run {
            // a re-stamp that was interrupted
            self.restamp_start(false, cx);
        } else if play && p.disc_ok() {
            self.launch(cx);
        }
    }

    /// The install kit is at work.
    pub(super) fn installing(&self) -> bool {
        self.flow.install.process.is_some()
    }

    pub(super) fn game_running(&self) -> bool {
        self.flow.game_run.is_some()
    }

    /// `--install CUE`: the first setup from this disc, then quit with how it went.
    pub fn install_cli(&mut self, cue: &std::path::Path, cx: &mut Context<Self>) {
        self.flow.quit_after_install = true;
        self.flow.player.set_disc(&self.game, 0, cue);
        let check = &self.flow.player.discs[0].check;
        if check.status != Status::Ok {
            let why = self.disc_line(check, 0);
            return self.install_failed(why, cx);
        }
        self.flow.install_step = true;
        self.install_start(cx);
    }

    /// `--uninstall`, from Installed apps: the question alone; Cancel quits.
    pub fn uninstall_cli(&mut self, cx: &mut Context<Self>) {
        // a dev folder is never removed, whoever asks
        if !self.can_uninstall() {
            return cx.quit();
        }
        self.flow.uninstall_cli = true;
        self.open_more(cx);
        self.act(Act::Uninstall, cx);
    }

    /// `--state N` for photos and tests: the screens in that state, nothing run.
    pub fn show_state(&mut self, n: u32, cx: &mut Context<Self>) {
        let t = self.text();
        match n {
            1 => {
                self.screen = Screen::Settings;
                self.settings_enter();
            }
            2 => self.open_setup(Step::Disc),
            3 => self.open_setup(Step::Language),
            4..=7 => {
                self.flow.install_step = true;
                self.open_setup(Step::Install);
                let phase = match n {
                    4 => Phase::Ready,
                    5 => Phase::Run,
                    6 => Phase::Fail(t.install_stopped.into()),
                    _ => Phase::Done(4),
                };
                let mut install = Install::new(phase);
                if n == 5 {
                    install.percent = 42.0;
                    install.status = "overlays 12/31".into();
                    install.details = true;
                    install.log = (1..=12).map(|i| SharedString::from(format!("[{i:02}/31] cc -O2 -c overlay_{i:02}.c"))).collect();
                }
                self.flow.install = install;
                self.flow.act_focus = if n == 6 { 1 } else { 0 };
            }
            8 | 9 => {
                self.open_more(cx);
                // the photo is taken on the first frame: the size is counted now
                self.flow.installed_size = Some(userdata::folder_bytes(&self.flow.player.game_dir));
                if n == 9 {
                    self.act(Act::Uninstall, cx);
                }
            }
            10 => self.flow.launching = true,
            11..=13 => {
                self.screen = Screen::Controls;
                self.settings_enter();
                if n == 12 {
                    self.show_key_clash();
                } else if n == 13 {
                    self.show_face_capture();
                }
            }
            14..=18 => self.show_update_state(n),
            19 => self.open_manual(cx),
            20..=23 => self.show_achievements_state(n, cx),
            24..=27 => self.show_steam_state(n),
            28..=29 => self.show_art_state(n),
            30..=35 => self.show_mods_state(n, cx),
            36..=40 => self.show_saves_state(n),
            41..=48 => self.show_disc_state(n),
            _ => {}
        }
    }
}
