//! The Settings window. The game's tabs and rows come from its options table
//! (options.rs, the game's C); the launcher adds two tabs of its own, Game
//! (discs, game language) and Launcher (its language). A value changes in
//! place with left/right and is saved at once. A row that does nothing now
//! stays visible, muted, with the reason, and focus skips it. The column on the
//! right says what the focused row does. The Controls window is the same
//! window on the game's controls tabs (controls.rs): a key row waits for the
//! new key, and a key another row has asks what to do with the two.

use super::flow::Modal;
use super::text::{Lang, Text, fill};
use super::theme::{Palette, pixel_size};
use super::{LangChoice, LauncherView, Screen};
use crate::controls::{self, Controls};
use crate::files;
use crate::options::{self, Loaded, Options, Why};
use crate::pad::{Family, Nav};
use gpui_kit::prelude::*;
use gpui_kit::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tab {
    Options(usize),
    Game,
    Launcher,
    Controls(usize),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Opt(i32),
    Profile,
    Look,
    Renderer,
    Hdr,
    Disc(usize),
    GameLang,
    SteamStarts,
    LauncherLang,
    /// A row of the Controls tab.
    Ctl(usize),
}

pub struct SettingsState {
    tab: usize,
    /// Index into the tab's rows; the rows' count is the Defaults button.
    focus: usize,
    opts: Options,
    loaded: Loaded,
    vulkan: bool,
    hdr: bool,
    /// A screen is in HDR in Windows now.
    screen_hdr: bool,
    /// The Custom profile's values, kept when a profile replaced them.
    custom: Option<Vec<i32>>,
    /// The profile picked or read last: a step from Custom goes back to it.
    last_profile: Option<i32>,
    /// The rows list scrolls when a tab has more rows than fit.
    scroll: ScrollHandle,
    /// The Controls window's tab, apart from the Settings window's.
    ctl_tab: usize,
    ctl: Controls,
    /// The Controls row waiting for a key, and the modifiers held meanwhile.
    capture: Option<usize>,
    held: Modifiers,
    /// The face button row waiting for a controller button.
    face_capture: Option<usize>,
}

struct Row {
    kind: Kind,
    name: SharedString,
    value: SharedString,
    index: usize,
    count: usize,
    /// Left/right go round (two choices); otherwise they stop at the ends.
    wraps: bool,
    off: Option<SharedString>,
    help: SharedString,
    weight: u8,
    /// Part of the profiles: changing it makes the profile Custom.
    profiled: bool,
    /// A section title, not a row.
    head: bool,
    /// Another row of the tab has the same key: its name.
    clash: Option<SharedString>,
    /// What the option waits for, always under its help.
    tail: Option<SharedString>,
    /// A warning under the help, in the warning color.
    warn: Option<SharedString>,
}

impl Row {
    fn takes_focus(&self) -> bool {
        self.off.is_none() && !self.head
    }
}

impl SettingsState {
    pub fn new() -> Self {
        SettingsState { tab: 0, focus: 0, opts: Options::new(), loaded: Loaded::NoFile, vulkan: true, hdr: false, screen_hdr: false, custom: None, last_profile: None, scroll: ScrollHandle::new(), ctl_tab: 0, ctl: Controls::new(), capture: None, held: Modifiers::default(), face_capture: None }
    }
}

fn lang_index(choice: LangChoice) -> usize {
    match choice {
        LangChoice::System => 0,
        LangChoice::Fixed(Lang::En) => 1,
        LangChoice::Fixed(Lang::Pt) => 2,
    }
}

/// What an option waits for, as the line under its help says it.
fn need_text(t: &Text, why: Why) -> &'static str {
    match why {
        Why::Fix3d => t.need_3dfix,
        Why::Crt | Why::CrtLacks => t.need_crt,
        Why::Curve => t.need_curve,
        Why::Gi => t.need_gi,
        Why::Filter => t.need_filter,
        Why::Sun => t.need_sun,
    }
}

fn why_text(t: &Text, why: Why) -> &'static str {
    match why {
        Why::Fix3d => t.why_3dfix,
        Why::Crt => t.why_crt,
        Why::CrtLacks => t.why_crt_lacks,
        Why::Curve => t.why_curve,
        Why::Gi => t.why_gi,
        Why::Filter => t.why_filter,
        Why::Sun => t.why_sun,
    }
}

/// What a key pressed while a row waits does.
#[derive(Debug, PartialEq)]
enum Caught {
    Cancel,
    Wait,
    Key(i32, i32),
}

/// bof4_controls.c capture_poll's rules: Esc cancels, Backspace / Delete leave
/// no key, a hotkey row (`hot`) waits past a modifier alone and takes the
/// Ctrl / Alt / Shift held with its key; the other rows take no modifiers.
fn caught(sc: i32, hot: bool, m: Modifiers) -> Caught {
    match sc {
        41 => Caught::Cancel,
        0 => Caught::Wait,
        224..=231 if hot => Caught::Wait,
        42 | 76 => Caught::Key(0, 0),
        _ if hot => Caught::Key(
            sc,
            (if m.control { controls::MOD_CTRL } else { 0 }) | (if m.alt { controls::MOD_ALT } else { 0 }) | (if m.shift { controls::MOD_SHIFT } else { 0 }),
        ),
        _ => Caught::Key(sc, 0),
    }
}

/// A button under the rows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Button {
    TabDefaults,
    AllDefaults,
    /// From Custom back to this profile.
    Back(i32),
}

/// The profile row's values: the profiles, then Custom (0) last.
fn profile_order(count: i32) -> Vec<i32> {
    (1..count).chain([0]).collect()
}

impl SettingsState {
    /// The controls' files, for the game's Icons choice before Controls opens.
    pub fn load_controls(&mut self, dir: &std::path::Path) {
        self.ctl.load(dir);
    }
}

/// The keys the hint bar names: a controller's buttons, or the keyboard's.
pub(super) struct HintKeys {
    pub confirm: &'static str,
    pub back: &'static str,
    pub tabs: &'static str,
    pub manual: &'static str,
}

impl LauncherView {
    /// The hints follow what is in use: a controller's own buttons (or the
    /// pictures the game's Icons row picked), the keyboard's keys when there is
    /// no controller or Icons says Keyboard.
    pub(super) fn hint_keys(&self) -> HintKeys {
        let family = crate::pad::family().and_then(|pad| self.settings.ctl.icons().unwrap_or(Some(pad)));
        let (confirm, back, manual, tabs) = match family {
            Some(Family::PlayStation) => ("✕", "○", "△", "L1 R1"),
            Some(Family::Xbox) => ("A", "B", "Y", "LB RB"),
            Some(Family::Nintendo) => ("B", "A", "X", "L R"),
            None => ("Enter", "Esc", "F1", "Q E"),
        };
        HintKeys { confirm, back, tabs, manual }
    }

    /// Reads the game's files again: the game may have changed them.
    pub(super) fn settings_enter(&mut self) {
        let dir = self.flow.player.udir.clone();
        let s = &mut self.settings;
        s.capture = None;
        s.face_capture = None;
        if self.screen == Screen::Controls {
            s.ctl.load(&dir);
            s.ctl_tab = s.ctl_tab.min(s.ctl.tabs().saturating_sub(1));
            return self.first_focusable();
        }
        s.loaded = s.opts.load(&dir);
        s.vulkan = files::renderer_vulkan_load(&dir);
        s.hdr = files::hdr_load(&dir);
        s.screen_hdr = crate::platform::screen_in_hdr();
        s.custom = None;
        let now = s.opts.profile_now();
        if now != 0 {
            s.last_profile = Some(now);
        }
        self.settings.tab = self.settings.tab.min(self.tabs().len() - 1);
        self.first_focusable();
    }

    fn tabs(&self) -> Vec<Tab> {
        if self.screen == Screen::Controls {
            return (0..self.settings.ctl.tabs()).map(Tab::Controls).collect();
        }
        let mut tabs: Vec<Tab> = (0..self.settings.opts.tabs()).map(Tab::Options).collect();
        tabs.extend([Tab::Game, Tab::Launcher]);
        tabs
    }

    fn tab(&self) -> Tab {
        let tabs = self.tabs();
        tabs[self.tab_index().min(tabs.len() - 1)]
    }

    fn tab_index(&self) -> usize {
        if self.screen == Screen::Controls { self.settings.ctl_tab } else { self.settings.tab }
    }

    fn tab_name(&self, tab: Tab) -> SharedString {
        let t = self.text();
        match tab {
            Tab::Options(i) => self.settings.opts.tab_name(i, self.lang() == Lang::Pt).into(),
            Tab::Game => t.tab_game.into(),
            Tab::Launcher => t.tab_launcher.into(),
            Tab::Controls(i) => self.settings.ctl.tab_name(i, self.lang() == Lang::Pt).into(),
        }
    }

    fn rows(&self) -> Vec<Row> {
        let t = self.text();
        let row = |kind, name: SharedString, labels: Vec<SharedString>, index: usize, help: SharedString| Row {
            kind,
            name,
            value: labels.get(index).cloned().unwrap_or_default(),
            index,
            count: labels.len(),
            wraps: labels.len() == 2,
            off: None,
            help,
            weight: 0,
            profiled: false,
            head: false,
            clash: None,
            tail: None,
            warn: None,
        };
        match self.tab() {
            Tab::Controls(i) => (0..self.settings.ctl.rows(i)).map(|r| self.control_row(i, r)).collect(),
            Tab::Options(i) => self.settings.opts.tab_rows(i).into_iter().map(|r| self.option_row(r)).collect(),
            Tab::Game => {
                let mut rows: Vec<Row> = (0..self.flow.player.discs.len())
                    .map(|slot| {
                        let cue = &self.flow.player.discs[slot].cue;
                        let file = cue.file_name().map_or(t.no_disc.into(), |f| f.to_string_lossy().into_owned());
                        let help = format!("{} {}", t.disc_help, self.disc_line(&self.flow.player.discs[slot].check, slot));
                        Row { wraps: false, ..row(Kind::Disc(slot), self.disc_label(slot).into(), vec![file.into()], 0, help.into()) }
                    })
                    .collect();
                if let Some(l) = &self.game.game_language {
                    let labels = l.values.iter().map(|v| v.label.clone().into()).collect();
                    rows.push(row(Kind::GameLang, t.game_language.into(), labels, self.game_language(), t.game_language_help.into()));
                }
                let starts = vec![t.steam_show_launcher.into(), t.steam_start_game.into()];
                rows.push(row(Kind::SteamStarts, t.steam_starts.into(), starts, self.steam_starts_game() as usize, t.steam_starts_help.into()));
                rows
            }
            Tab::Launcher => vec![row(
                Kind::LauncherLang,
                t.launcher_language.into(),
                vec![t.system.into(), "English".into(), "Português".into()],
                lang_index(self.lang_choice),
                t.launcher_language_help.into(),
            )],
        }
    }

    fn option_row(&self, r: options::Row) -> Row {
        let t = self.text();
        let s = &self.settings;
        let o = &s.opts;
        let pt = self.lang() == Lang::Pt;
        let two = |kind, name: &'static str, a: &'static str, b: &'static str, index: usize, help: &'static str, weight| Row {
            kind,
            name: name.into(),
            value: if index == 0 { a } else { b }.into(),
            index,
            count: 2,
            wraps: true,
            off: None,
            help: help.into(),
            weight,
            profiled: false,
            head: false,
            clash: None,
            tail: None,
            warn: None,
        };
        match r {
            options::Row::Look => two(Kind::Look, t.look, t.look_original, t.look_enhanced, o.look_enhanced() as usize, t.look_help, 0),
            options::Row::Renderer => two(Kind::Renderer, t.renderer, "Vulkan", "OpenGL", (!s.vulkan) as usize, t.renderer_help, 0),
            options::Row::Hdr => {
                let help = if s.screen_hdr { t.hdr_help_screen } else { t.hdr_help };
                let mut row = two(Kind::Hdr, "HDR", t.on, t.off, (!s.hdr) as usize, help, 1);
                row.warn = (s.hdr && !s.screen_hdr).then(|| t.hdr_no_screen.into());
                row
            }
            options::Row::Profile => {
                let order = self.profile_values();
                let now = o.profile_now();
                let mut help = o.profile_help(now, pt);
                if let Some(gpu) = o.profile_for_gpu().filter(|&g| g != now) {
                    help = format!("{help}\n{}", fill(t.profile_gpu, &[("name", &o.profile_name(gpu, pt))]));
                }
                let back = if now == 0 { s.last_profile } else { None };
                let tail = match back {
                    Some(p) => fill(t.profile_back, &[("name", &o.profile_name(p, pt))]),
                    None if now != 0 => t.profile_pick.to_owned(),
                    None => String::new(),
                };
                Row {
                    kind: Kind::Profile,
                    name: t.profile.into(),
                    value: o.profile_name(now, pt).into(),
                    index: order.iter().position(|&p| p == now).unwrap_or(0),
                    count: order.len(),
                    wraps: true,
                    off: None,
                    help: help.into(),
                    weight: 0,
                    profiled: false,
                    head: false,
                    clash: None,
                    tail: (!tail.is_empty()).then(|| tail.into()),
                    warn: None,
                }
            }
            options::Row::Option(i) => {
                let flags = o.flags(i);
                let v = o.get(i);
                let count = o.values(i).max(1) as usize;
                let off = if flags & options::SOON != 0 {
                    Some(o.label(i, v, pt))
                } else if let Some(why) = o.why(i) {
                    Some(why_text(t, why).into())
                } else if flags & options::UNDER_HDR != 0 && !s.hdr {
                    Some(t.why_hdr.into())
                } else if flags & options::VULKAN != 0 && !s.vulkan {
                    Some(t.why_vulkan.into())
                } else {
                    None
                };
                let mut needs: Vec<&str> = o.needs(i).into_iter().map(|w| need_text(t, w)).collect();
                if flags & options::UNDER_HDR != 0 {
                    needs.push(t.need_hdr);
                }
                if flags & options::VULKAN != 0 {
                    needs.push(t.need_vulkan);
                }
                let soon = flags & options::SOON != 0;
                Row {
                    kind: Kind::Opt(i),
                    name: o.name(i, pt).into(),
                    value: o.label(i, v, pt).into(),
                    index: v.clamp(0, count as i32 - 1) as usize,
                    count,
                    wraps: count == 2,
                    off: off.map(Into::into),
                    help: o.help(i, pt).into(),
                    weight: o.weight(i),
                    profiled: flags & options::PROFILE != 0,
                    head: false,
                    clash: None,
                    tail: (!soon && !needs.is_empty()).then(|| format!("{}.", needs.join(" · ")).into()),
                    warn: (!soon && flags & options::UNDER_HDR != 0 && s.hdr && !s.screen_hdr).then(|| t.hdr_no_screen.into()),
                }
            }
        }
    }

    fn control_row(&self, tab: usize, r: usize) -> Row {
        let c = &self.settings.ctl;
        let pt = self.lang() == Lang::Pt;
        let kind = c.kind(tab, r);
        let (value, index, count) = match kind {
            controls::Kind::Face if self.settings.face_capture == Some(r) => (self.text().press_button.to_owned(), 0, 1),
            controls::Kind::Choice | controls::Kind::Face => {
                let n = c.values(tab, r).max(1);
                let v = c.get(tab, r).min(n - 1);
                (c.value(tab, r, v, pt), v, n)
            }
            controls::Kind::Fixed => (c.value(tab, r, 0, pt), 0, 1),
            controls::Kind::Key if self.settings.capture == Some(r) => (self.text().press_key.to_owned(), 0, 1),
            controls::Kind::Key => {
                let (sc, mods) = c.key(tab, r);
                (self.key_text(sc, mods), 0, 1)
            }
            controls::Kind::Head => (String::new(), 0, 0),
        };
        let clash = (kind == controls::Kind::Key)
            .then(|| {
                let (sc, mods) = c.key(tab, r);
                c.key_user(tab, r, sc, mods)
            })
            .flatten()
            .map(|o| c.label(tab, o, pt).into());
        // Auto names the controller it follows, as the old launcher did (none: PlayStation's)
        let value = if c.icons_row(tab) == Some(r) && index == 0 {
            format!("{value} ({})", crate::pad::family().unwrap_or(Family::PlayStation).name())
        } else {
            value
        };
        let help = c.help(tab, r, pt);
        let help = if help.is_empty() && kind == controls::Kind::Key { self.text().key_row_help.to_owned() } else { help };
        Row {
            kind: Kind::Ctl(r),
            name: c.label(tab, r, pt).into(),
            value: value.into(),
            index,
            count,
            wraps: true,
            off: c.off(tab, r, pt).map(Into::into),
            help: help.into(),
            weight: 0,
            profiled: false,
            head: kind == controls::Kind::Head,
            clash,
            tail: None,
            warn: None,
        }
    }

    /// A key's name in the launcher's language.
    pub(super) fn key_text(&self, sc: i32, mods: i32) -> String {
        if sc <= 0 { self.text().no_key.to_owned() } else { controls::key_name(sc, mods) }
    }

    pub(super) fn settings_control_label(&self, tab: usize, r: usize) -> String {
        self.settings.ctl.label(tab, r, self.lang() == Lang::Pt)
    }

    pub(super) fn capturing(&self) -> bool {
        self.screen == Screen::Controls && self.settings.capture.is_some()
    }

    pub(super) fn capture_key(&mut self, ks: &Keystroke, cx: &mut Context<Self>) {
        let (Some(r), Tab::Controls(tab)) = (self.settings.capture, self.tab()) else { return };
        match caught(controls::scancode_of(&ks.key), self.settings.ctl.key_mods(tab, r), ks.modifiers) {
            Caught::Wait => {}
            Caught::Cancel => self.settings.capture = None,
            Caught::Key(sc, mods) => {
                self.settings.capture = None;
                self.assign_key(tab, r, sc, mods, cx);
            }
        }
    }

    /// A pad button's row takes a modifier pressed on its own, as the game does.
    pub(super) fn capture_modifiers(&mut self, now: Modifiers, cx: &mut Context<Self>) {
        let before = std::mem::replace(&mut self.settings.held, now);
        let (Some(r), Tab::Controls(tab)) = (self.settings.capture, self.tab()) else { return };
        if self.settings.ctl.key_mods(tab, r) {
            return;
        }
        // shortcut: GPUI does not say which side's modifier went down; the row takes the left one
        let sc = if now.control && !before.control {
            224
        } else if now.shift && !before.shift {
            225
        } else if now.alt && !before.alt {
            226
        } else if now.platform && !before.platform {
            227
        } else {
            return;
        };
        self.settings.capture = None;
        self.assign_key(tab, r, sc, 0, cx);
    }

    pub(super) fn face_capturing(&self) -> bool {
        self.screen == Screen::Controls && self.flow.modal.is_none() && self.settings.face_capture.is_some()
    }

    /// A controller button while a face row waits (screens.cpp cap_button):
    /// a face button takes the row's job, Back cancels, the rest wait.
    pub(super) fn pad_button(&mut self, button: &str, cx: &mut Context<Self>) {
        let (Some(r), Tab::Controls(tab)) = (self.settings.face_capture, self.tab()) else { return };
        if button == "back" {
            self.settings.face_capture = None;
        } else {
            let m = self.settings.ctl.face_press(tab, r, button);
            if m != 0 {
                self.settings.face_capture = None;
                self.save_controls(m, cx);
            }
        }
        cx.notify();
    }

    /// --state 13: the first face button row waiting for a controller button.
    pub(super) fn show_face_capture(&mut self) {
        let c = &self.settings.ctl;
        for tab in 0..c.tabs() {
            if let Some(r) = (0..c.rows(tab)).find(|&r| c.kind(tab, r) == controls::Kind::Face) {
                self.settings.ctl_tab = tab;
                self.settings.focus = r;
                self.settings.face_capture = Some(r);
                return;
            }
        }
    }

    /// --state 12: the first keyboard row asked to take the next row's key.
    pub(super) fn show_key_clash(&mut self) {
        let c = &self.settings.ctl;
        for tab in 0..c.tabs() {
            let keys: Vec<usize> = (0..c.rows(tab)).filter(|&r| c.kind(tab, r) == controls::Kind::Key && c.key(tab, r).0 > 0).collect();
            if let [row, other, ..] = keys[..] {
                let (sc, mods) = c.key(tab, other);
                let takes = c.key_takes(tab, row, other);
                self.settings.ctl_tab = tab;
                self.settings.focus = row;
                self.flow.modal = Some(Modal::KeyClash { tab, row, other, sc, mods, takes });
                self.flow.act_focus = 2;
                return;
            }
        }
    }

    /// Sets the key, or asks first when another row of the tab has it.
    fn assign_key(&mut self, tab: usize, r: usize, sc: i32, mods: i32, cx: &mut Context<Self>) {
        let c = &self.settings.ctl;
        if c.key(tab, r) == (sc, mods) {
            return;
        }
        if let Some(other) = c.key_user(tab, r, sc, mods) {
            let takes = c.key_takes(tab, r, other);
            self.flow.modal = Some(Modal::KeyClash { tab, row: r, other, sc, mods, takes });
            self.flow.act_focus = 2;
            return;
        }
        let m = self.settings.ctl.key_set(tab, r, sc, mods);
        self.save_controls(m, cx);
    }

    /// The key clash answered: the key goes on the row anyway (both rows keep
    /// it, or the other loses it), or the two rows swap keys.
    pub(super) fn resolve_clash(&mut self, swap: bool, cx: &mut Context<Self>) {
        let Some(Modal::KeyClash { tab, row, other, sc, mods, .. }) = self.flow.modal.take() else { return };
        let m = self.settings.ctl.resolve_clash(tab, row, other, sc, mods, swap);
        self.save_controls(m, cx);
    }

    fn save_controls(&mut self, mask: i32, cx: &mut Context<Self>) {
        if self.settings.ctl.save(mask, self.flow.player.dry_run).is_err() {
            self.show_toast(self.text().save_failed, cx);
        }
    }

    /// The profile row's values now: Custom only once there is one to go back to.
    fn profile_values(&self) -> Vec<i32> {
        let s = &self.settings;
        let custom = s.custom.is_some() || s.opts.profile_now() == 0;
        profile_order(s.opts.profiles()).into_iter().filter(|&p| p != 0 || custom).collect()
    }

    /// The window's buttons under the rows, on the game's tabs: this tab's
    /// defaults, every graphics option's, and from Custom the way back to the
    /// profile left last (the old launcher's Advanced graphics buttons).
    fn buttons(&self) -> Vec<Button> {
        let s = &self.settings;
        match self.tab() {
            Tab::Controls(_) => vec![Button::TabDefaults],
            Tab::Options(i) => {
                let custom = s.opts.tab_rows(i).contains(&options::Row::Profile) && s.opts.profile_now() == 0;
                let back = s.last_profile.filter(|_| custom).map(Button::Back);
                back.into_iter().chain([Button::TabDefaults, Button::AllDefaults]).collect()
            }
            Tab::Game | Tab::Launcher => Vec::new(),
        }
    }

    fn button_text(&self, b: Button) -> (String, &'static str) {
        let t = self.text();
        match b {
            Button::TabDefaults => (t.tab_defaults.into(), t.tab_defaults_help),
            Button::AllDefaults => (t.all_defaults.into(), t.all_defaults_help),
            Button::Back(p) => {
                let name = self.settings.opts.profile_name(p, self.lang() == Lang::Pt);
                (fill(t.profile_back_button, &[("name", &name)]), t.profile_back_help)
            }
        }
    }

    fn press(&mut self, b: Button, cx: &mut Context<Self>) {
        match b {
            Button::TabDefaults => self.tab_defaults(cx),
            Button::AllDefaults => self.all_defaults(cx),
            Button::Back(p) => {
                if self.settings.loaded == Loaded::Newer {
                    return self.show_toast(self.text().read_only_toast, cx);
                }
                self.set_profile(p);
                let dir = self.flow.player.udir.clone();
                if !self.flow.player.dry_run && !self.settings.opts.save(&dir) {
                    self.show_toast(self.text().save_failed, cx);
                }
                // the button goes with Custom: focus the profile row
                if let Some(r) = self.rows().iter().position(|r| r.kind == Kind::Profile) {
                    self.settings.focus = r;
                }
            }
        }
    }

    /// Moves focus by `step` over the rows that take it and the buttons.
    fn move_focus(&mut self, step: isize) {
        let rows = self.rows();
        let n = rows.len() + self.buttons().len();
        let mut i = self.settings.focus as isize;
        for _ in 0..n {
            i = (i + step).rem_euclid(n as isize);
            if rows.get(i as usize).is_none_or(Row::takes_focus) {
                self.settings.focus = i as usize;
                if (i as usize) < rows.len() {
                    self.settings.scroll.scroll_to_item(i as usize);
                }
                return;
            }
        }
    }

    fn first_focusable(&mut self) {
        self.settings.focus = self.rows().iter().position(Row::takes_focus).unwrap_or(0);
        self.settings.scroll.scroll_to_item(0);
    }

    /// A row that went muted (its parent changed) gives focus to the next one.
    fn keep_focus_on_a_row(&mut self) {
        if self.rows().get(self.settings.focus).is_some_and(|r| !r.takes_focus()) {
            self.move_focus(1);
        }
    }

    fn change(&mut self, kind: Kind, delta: isize, wrap: bool, cx: &mut Context<Self>) {
        // a click elsewhere ends the wait for a key or a button
        self.settings.capture = None;
        self.settings.face_capture = None;
        let Some(row) = self.rows().into_iter().find(|r| r.kind == kind) else { return };
        if !row.takes_focus() {
            return;
        }
        if let (Kind::Ctl(r), Tab::Controls(tab)) = (kind, self.tab()) {
            match self.settings.ctl.kind(tab, r) {
                // Confirm or a click waits for the new key; left/right do nothing
                controls::Kind::Key if wrap => {
                    self.settings.capture = Some(r);
                    self.settings.held = Modifiers::default();
                    return;
                }
                // Confirm or a click waits for a controller button (BoF4); left/right change the job
                controls::Kind::Face if wrap && self.game.features.pad_capture => {
                    if crate::pad::connected() {
                        self.settings.face_capture = Some(r);
                    } else {
                        self.show_toast(self.text().plug_pad, cx);
                    }
                    return;
                }
                controls::Kind::Choice | controls::Kind::Face => {}
                _ => return,
            }
        }
        if let Kind::Disc(slot) = kind {
            return self.pick_disc(slot, cx);
        }
        let wrap = wrap || row.wraps;
        let next = row.index as isize + delta;
        let next = if wrap { next.rem_euclid(row.count as isize) } else { next.clamp(0, row.count as isize - 1) } as usize;
        if next == row.index {
            return;
        }
        let game_file = matches!(kind, Kind::Opt(_) | Kind::Profile | Kind::Look);
        if game_file && self.settings.loaded == Loaded::Newer {
            return self.show_toast(self.text().read_only_toast, cx);
        }
        let dir = self.flow.player.udir.clone();
        let dry = self.flow.player.dry_run;
        let mut saved = Ok(());
        match kind {
            Kind::Opt(o) => {
                self.settings.opts.set(o, next as i32);
                if !dry {
                    saved = self.settings.opts.save_host(&dir, o);
                }
            }
            Kind::Profile => {
                // from Custom either way goes back to the profile left last
                let back = if self.settings.opts.profile_now() == 0 { self.settings.last_profile } else { None };
                self.set_profile(back.unwrap_or(self.profile_values()[next]));
            }
            Kind::Look => self.set_look(next == 1),
            Kind::Renderer => {
                self.settings.vulkan = next == 0;
                if !dry {
                    saved = files::renderer_vulkan_save(&dir, next == 0);
                }
            }
            Kind::Hdr => {
                self.settings.hdr = next == 0;
                if !dry {
                    saved = files::hdr_save(&dir, next == 0);
                }
            }
            Kind::GameLang => self.set_game_language(next),
            Kind::SteamStarts => self.set_steam_starts_game(next == 1),
            Kind::LauncherLang => self.set_lang_choice(match next {
                0 => LangChoice::System,
                1 => LangChoice::Fixed(Lang::En),
                _ => LangChoice::Fixed(Lang::Pt),
            }),
            Kind::Disc(_) => {}
            Kind::Ctl(r) => {
                let Tab::Controls(tab) = self.tab() else { return };
                let m = self.settings.ctl.set(tab, r, next);
                saved = self.settings.ctl.save(m, dry);
            }
        }
        if game_file && !dry && !self.settings.opts.save(&dir) {
            saved = Err(std::io::Error::other("options file"));
        }
        if saved.is_err() {
            self.show_toast(self.text().save_failed, cx);
        }
        self.keep_focus_on_a_row();
    }

    /// Leaving Custom keeps its values, so picking Custom brings them back.
    fn set_profile(&mut self, p: i32) {
        if p != 0 {
            self.settings.last_profile = Some(p);
        }
        let o = &mut self.settings.opts;
        if p == 0 {
            if let Some(values) = self.settings.custom.clone() {
                for (i, v) in values.into_iter().enumerate() {
                    if o.flags(i as i32) & options::PROFILE != 0 {
                        o.set(i as i32, v);
                    }
                }
            }
            return;
        }
        if o.profile_now() == 0 {
            self.settings.custom = Some((0..o.count()).map(|i| o.get(i)).collect());
        }
        o.profile_set(p);
    }

    /// Original keeps the Enhanced values in the launcher's ini, so going back
    /// to Enhanced brings the player's own look back.
    fn set_look(&mut self, enhanced: bool) {
        let p = &mut self.flow.player;
        if enhanced {
            let saved = p.ini.get("visual", "enhanced_look").unwrap_or("").to_owned();
            self.settings.opts.look_set(true, &saved);
        } else {
            let values = self.settings.opts.look_values();
            if !values.is_empty() {
                p.ini.set("visual", "enhanced_look", &values);
                p.save(&self.game);
            }
            self.settings.opts.look_set(false, "");
        }
    }

    /// Every graphics option back to the game's default, every tab at once.
    fn all_defaults(&mut self, cx: &mut Context<Self>) {
        if self.settings.loaded == Loaded::Newer {
            return self.show_toast(self.text().read_only_toast, cx);
        }
        let dir = self.flow.player.udir.clone();
        let dry = self.flow.player.dry_run;
        let s = &mut self.settings;
        s.opts.defaults();
        s.custom = None;
        s.vulkan = true;
        s.hdr = false;
        let mut ok = true;
        if !dry {
            for o in 0..s.opts.count() {
                ok &= s.opts.save_host(&dir, o).is_ok();
            }
            ok &= files::renderer_vulkan_save(&dir, true).is_ok() && files::hdr_save(&dir, false).is_ok() && s.opts.save(&dir);
        }
        let t = self.text();
        self.show_toast(if ok { t.all_defaults_done } else { t.save_failed }, cx);
    }

    /// Every option of this tab back to the game's default.
    fn tab_defaults(&mut self, cx: &mut Context<Self>) {
        if let Tab::Controls(i) = self.tab() {
            let m = self.settings.ctl.defaults(i);
            let ok = self.settings.ctl.save(m, self.flow.player.dry_run).is_ok();
            let t = self.text();
            return self.show_toast(if ok { t.controls_defaults_done } else { t.save_failed }, cx);
        }
        let Tab::Options(i) = self.tab() else { return };
        if self.settings.loaded == Loaded::Newer {
            return self.show_toast(self.text().read_only_toast, cx);
        }
        let dir = self.flow.player.udir.clone();
        let dry = self.flow.player.dry_run;
        let mut ok = true;
        for r in self.settings.opts.tab_rows(i) {
            match r {
                options::Row::Option(o) => {
                    self.settings.opts.reset(o);
                    ok &= dry || self.settings.opts.save_host(&dir, o).is_ok();
                }
                options::Row::Renderer => {
                    self.settings.vulkan = true;
                    ok &= dry || files::renderer_vulkan_save(&dir, true).is_ok();
                }
                options::Row::Hdr => {
                    self.settings.hdr = false;
                    ok &= dry || files::hdr_save(&dir, false).is_ok();
                }
                options::Row::Profile | options::Row::Look => {}
            }
        }
        ok &= dry || self.settings.opts.save(&dir);
        let t = self.text();
        self.show_toast(if ok { t.tab_defaults_done } else { t.save_failed }, cx);
    }

    fn set_tab(&mut self, tab: usize) {
        self.settings.capture = None;
        self.settings.face_capture = None;
        if self.screen == Screen::Controls {
            self.settings.ctl_tab = tab;
        } else {
            self.settings.tab = tab;
        }
        self.first_focusable();
    }

    pub(super) fn settings_nav(&mut self, input: Nav, cx: &mut Context<Self>) {
        if self.settings.capture.is_some() {
            // the pad's Back cancels; the keyboard's key goes to capture_key
            if input == Nav::Back {
                self.settings.capture = None;
            }
            return;
        }
        if self.settings.face_capture.is_some() {
            // the keyboard's Esc cancels; the pad's buttons go to pad_button
            if input == Nav::Back {
                self.settings.face_capture = None;
            }
            return;
        }
        let rows = self.rows();
        let focused = rows.get(self.settings.focus).map(|r| r.kind);
        match input {
            Nav::Up => self.move_focus(-1),
            Nav::Down => self.move_focus(1),
            Nav::Left | Nav::Right | Nav::Confirm => match focused {
                Some(kind) => {
                    let delta = if input == Nav::Left { -1 } else { 1 };
                    self.change(kind, delta, input == Nav::Confirm, cx);
                }
                None if input == Nav::Confirm => {
                    if let Some(&b) = self.buttons().get(self.settings.focus.saturating_sub(rows.len())) {
                        self.press(b, cx);
                    }
                }
                None => {}
            },
            Nav::TabPrev | Nav::TabNext => {
                let n = self.tabs().len();
                let step = if input == Nav::TabPrev { n - 1 } else { 1 };
                self.set_tab((self.tab_index() + step) % n);
            }
            Nav::Back => self.screen = Screen::Title,
            Nav::Manual | Nav::Start => {}
        }
    }

    /// Three bars: how much the option asks of the graphics card.
    fn weight_bars(weight: u8, color: Hsla) -> Div {
        div().flex().items_end().gap(px(2.)).children((1..=3u8).map(move |i| {
            div().w(px(4.)).h(px(10.)).bg(color).opacity(if i <= weight { 0.9 } else { 0.25 })
        }))
    }

    fn caption(&self, p: &Palette, scale: f32, rows: &[Row]) -> Div {
        let t = self.text();
        let small = pixel_size(15., scale);
        let col = div().w(px(220.)).flex_shrink_0().flex().flex_col().gap(px(10.)).text_size(small);
        let on_now = |col: Div| match self.on_now() {
            Some((line, heavy)) => col.child(div().text_color(if heavy { p.warning } else { p.muted }).child(line)),
            None => col,
        };
        let Some(row) = rows.get(self.settings.focus) else {
            let Some(&b) = self.buttons().get(self.settings.focus.saturating_sub(rows.len())) else { return col };
            let (title, help) = self.button_text(b);
            return on_now(col.child(div().text_color(p.primary).child(title)).child(div().text_color(p.foreground).child(help)));
        };
        if self.capturing() {
            return col.child(div().text_color(p.primary).child(t.press_key)).child(div().text_color(p.foreground).child(t.press_key_help));
        }
        if let (Some(r), Tab::Controls(tab)) = (self.settings.face_capture, self.tab()) {
            let c = &self.settings.ctl;
            let job = c.value(tab, r, c.get(tab, r), self.lang() == Lang::Pt);
            return col
                .child(div().text_color(p.primary).child(fill(t.press_button_for, &[("job", &job)])))
                .child(div().text_color(p.foreground).child(t.press_button_help));
        }
        let weight = [t.weight_light, t.weight_medium, t.weight_heavy];
        // the Controls tab's note, and the controller in use (not on the Mouse tab)
        let mut notes = Vec::new();
        if let Tab::Controls(tab) = self.tab() {
            let c = &self.settings.ctl;
            notes = c.note(tab, self.lang() == Lang::Pt);
            if c.tab_key(tab) != "mouse" {
                notes.push(crate::pad::name().map_or(t.no_pad.to_owned(), |name| fill(t.pad_in_use, &[("name", &name)])));
            }
        }
        let title = if row.count <= 1 && row.value.is_empty() { row.name.to_string() } else { format!("{}: {}", row.name, row.value) };
        let col = col
            .child(div().text_color(p.primary).child(title))
            .child(div().text_color(p.foreground).child(row.help.clone()))
            .when_some(row.warn.clone(), |el, warn| el.child(div().text_color(p.warning).child(warn)))
            .when_some(row.tail.clone(), |el, tail| el.child(div().text_color(p.muted).child(tail)))
            .when_some(row.clash.clone(), |el, other| el.child(div().text_color(p.warning).child(fill(t.same_key, &[("row", &other)]))))
            .when(row.weight > 0, |el| {
                el.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.))
                        .text_color(p.muted)
                        // min_w_0: a long line wraps inside the column instead of running past it
                        .child(div().min_w_0().child(format!("{}: {}", t.weight, weight[row.weight as usize - 1])))
                        .child(Self::weight_bars(row.weight, p.muted)),
                )
            })
            .when(row.profiled && self.settings.opts.profiles() > 1, |el| el.child(div().text_color(p.muted).child(t.profiled)))
            .children(notes.into_iter().map(|n| div().text_color(p.muted).child(n)));
        on_now(col)
    }

    /// "On now: N heavy, M medium, L light": the options that cost something
    /// now, on the game's tabs; true when one is heavy. None when the game
    /// does not say its options' off values.
    fn on_now(&self) -> Option<(String, bool)> {
        if !matches!(self.tab(), Tab::Options(_)) {
            return None;
        }
        let s = &self.settings;
        let o = &s.opts;
        let mut n = [0; 4];
        for i in 0..o.count() {
            let (flags, w) = (o.flags(i), o.weight(i));
            if w == 0 {
                continue;
            }
            let off = o.off_value(i)?;
            let idle = flags & options::SOON != 0
                || (flags & options::VULKAN != 0 && !s.vulkan)
                || (flags & options::UNDER_HDR != 0 && !s.hdr)
                || o.why(i).is_some()
                || o.get(i) == off;
            if !idle {
                n[w as usize] += 1;
            }
        }
        let count = |w: usize| n[w].to_string();
        let line = fill(self.text().on_now, &[("heavy", &count(3)), ("medium", &count(2)), ("light", &count(1))]);
        Some((line, n[3] > 0))
    }

    pub(super) fn render_settings(&self, p: &Palette, scale: f32, cx: &mut Context<Self>) -> AnyElement {
        let t = self.text();
        let body = pixel_size(17., scale);
        let read_only = self.settings.loaded == Loaded::Newer && matches!(self.tab(), Tab::Options(_));

        let header = div()
            .pt(px(26.))
            .px(px(40.))
            .flex()
            .items_baseline()
            .justify_between()
            .child(div().font_family(p.display_family.clone()).text_size(pixel_size(32., scale)).text_color(p.foreground).child(if self.screen == Screen::Controls { t.controls } else { t.settings }))
            .when(read_only, |el| el.child(div().text_color(p.muted).child(t.read_only)));

        let tabs = div()
            .mt(px(18.))
            .mx(px(40.))
            .flex()
            .gap(px(4.))
            .border_b_1()
            .border_color(p.border)
            .children(self.tabs().into_iter().enumerate().map(|(i, tab)| {
                let active = i == self.tab_index();
                div()
                    .id(("tab", i))
                    .relative()
                    .px(px(9.))
                    .pt(px(6.))
                    .pb(px(8.))
                    .text_color(if active { p.tab_ink } else { p.muted })
                    .cursor_pointer()
                    .when(active, |el| {
                        el.bg(p.tab).child(div().absolute().left_0().right_0().bottom(px(-1.)).h(px(2.)).bg(p.selection_line))
                    })
                    .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                        view.set_tab(i);
                        cx.notify();
                    }))
                    .child(self.tab_name(tab))
            }));

        let rows = self.rows();
        let list = div()
            .id("settings-rows")
            .flex_1()
            .min_w_0()
            .overflow_y_scroll()
            .track_scroll(&self.settings.scroll)
            .flex()
            .flex_col()
            .gap(px(2.))
            .children(rows.iter().enumerate().map(|(i, row)| {
            if row.head {
                return div()
                    .id(("row", i))
                    .pt(px(if i == 0 { 2. } else { 16. }))
                    .pb(px(4.))
                    .px(px(8.))
                    .border_b_1()
                    .border_color(p.border)
                    .text_size(pixel_size(15., scale))
                    .text_color(p.muted)
                    .child(row.name.clone())
                    .into_any_element();
            }
            let focused = i == self.settings.focus && row.takes_focus();
            let ink = if focused { p.selection_ink } else if row.off.is_some() { p.muted } else { p.foreground };
            let kind = row.kind;
            let arrow = |glyph: &'static str, delta: isize, at_end: bool| {
                let opacity = if at_end { 0.15 } else if focused { 1.0 } else { 0.45 };
                div()
                    .id((if delta < 0 { "less" } else { "more" }, i))
                    .px(px(6.))
                    .opacity(opacity)
                    .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                        // The arrow steps its own way; the row's click must not add +1.
                        cx.stop_propagation();
                        view.settings.focus = i;
                        view.change(kind, delta, false, cx);
                        cx.notify();
                    }))
                    .child(glyph)
            };
            let value = match &row.off {
                Some(_) => div(),
                // one value (a disc, a key, what a fixed button does): no arrows
                None if row.count <= 1 => {
                    div().min_w(px(168.)).max_w(px(200.)).flex().justify_end().overflow_hidden().child(row.value.clone())
                }
                None => {
                    let first = !row.wraps && row.index == 0;
                    let last = !row.wraps && row.index + 1 == row.count;
                    // one width for every row, so the arrows line up whatever the value
                    div()
                        .w(px(230.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .child(arrow("<", -1, first))
                        .child(div().flex_1().min_w_0().flex().justify_center().child(row.value.clone()))
                        .child(arrow(">", 1, last))
                }
            };
            div()
                .id(("row", i))
                .relative()
                .min_h(px(44.))
                .pl(px(20.))
                .pr(px(10.))
                .flex()
                .items_center()
                .gap(px(12.))
                .text_color(ink)
                .when(focused, |el| el.bg(p.selection).child(div().absolute().inset_0().border_1().border_color(p.selection_line)))
                .when(row.takes_focus(), |el| {
                    el.cursor_pointer()
                        .on_mouse_move(cx.listener(move |view, _: &MouseMoveEvent, _, cx| {
                            if view.settings.focus != i {
                                view.settings.focus = i;
                                cx.notify();
                            }
                        }))
                        .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                            view.settings.focus = i;
                            view.change(kind, 1, true, cx);
                            cx.notify();
                        }))
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .py(px(4.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(10.))
                                .child(row.name.clone())
                                .when(row.weight > 0, |el| el.child(Self::weight_bars(row.weight, ink)))
                                .when(row.clash.is_some(), |el| el.child(div().text_color(if focused { ink } else { p.warning }).child("!"))),
                        )
                        .when_some(row.off.clone(), |el, why| el.child(div().text_size(pixel_size(14., scale)).child(why))),
                )
                .child(value)
                .into_any_element()
        }));

        let footer = div().px(px(40.)).pb(px(26.)).flex().justify_end().gap(px(12.)).children(self.buttons().into_iter().enumerate().map(|(k, b)| {
            let at = rows.len() + k;
            let focused = self.settings.focus == at;
            div()
                    .id(("settings-button", k))
                    .relative()
                    .h(px(44.))
                    .px(px(22.))
                    .flex()
                    .items_center()
                    .bg(p.surface)
                    .text_color(p.foreground)
                    .border_1()
                    .border_color(p.border)
                    .cursor_pointer()
                    .when(focused, |el| {
                        el.child(div().absolute().top(px(-4.)).left(px(-4.)).right(px(-4.)).bottom(px(-4.)).border_2().border_color(p.foreground))
                    })
                    .on_mouse_move(cx.listener(move |view, _: &MouseMoveEvent, _, cx| {
                        if view.settings.focus != at {
                            view.settings.focus = at;
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                        view.settings.focus = at;
                        view.press(b, cx);
                        cx.notify();
                    }))
                    .child(self.button_text(b).0)
        }));

        let content = div()
            .size_full()
            .flex()
            .flex_col()
            .bg(p.surface)
            .text_size(body)
            .child(header)
            .child(tabs)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .pt(px(18.))
                    .px(px(40.))
                    .pb(px(16.))
                    .flex()
                    .gap(px(20.))
                    // the rows end 18 px short of the edge: the scroll bar's lane
                    .child(div().relative().flex_1().min_w_0().flex().child(list.pr(px(18.))).child(super::panels::scrollbar(&self.settings.scroll, p)))
                    .child(self.caption(p, scale, &rows)),
            )
            .child(footer);
        super::panels::window_frame(p, "settings-window", content)
    }
}

#[cfg(test)]
mod tests {
    use super::{Caught, caught, profile_order};
    use crate::controls;
    use gpui_kit::Modifiers;

    #[test]
    fn a_caught_key_follows_the_games_rules() {
        let ctrl = Modifiers { control: true, ..Default::default() };
        assert_eq!(caught(41, false, ctrl), Caught::Cancel);
        assert_eq!(caught(42, true, ctrl), Caught::Key(0, 0));
        assert_eq!(caught(76, false, Modifiers::default()), Caught::Key(0, 0));
        assert_eq!(caught(224, true, ctrl), Caught::Wait);
        assert_eq!(caught(224, false, ctrl), Caught::Key(224, 0));
        assert_eq!(caught(4, true, ctrl), Caught::Key(4, controls::MOD_CTRL));
        assert_eq!(caught(4, false, ctrl), Caught::Key(4, 0));
        assert_eq!(caught(0, false, ctrl), Caught::Wait);
    }

    #[test]
    fn custom_is_the_last_profile() {
        assert_eq!(profile_order(5), [1, 2, 3, 4, 0]);
        assert_eq!(profile_order(1), [0]);
    }
}
