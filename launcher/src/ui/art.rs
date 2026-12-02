//! Launcher art: the title's background and logo from the game (the
//! original), from SteamGridDB (the Steam window's key and art) or from a
//! picture of the player's. A choice is saved in <player>\launcher_custom
//! (background, logo, no extension, as the old launchers kept them) and the
//! title changes at once; "Back to the original" removes both.

use super::account::Field;
use super::flow::Act;
use super::panels::{Kind, window_frame};
use super::shortcut::Thumb;
use super::text::fill;
use super::theme::{Palette, pixel_size};
use super::{Art, LauncherView, Screen};
use crate::platform;
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The two pictures: their file names in launcher_custom, and their lists on
/// SteamGridDB (steam::ART_KINDS: background is the hero, then the logo).
pub const NAMES: [&str; 2] = ["background", "logo"];
const SGDB_LIST: [usize; 2] = [2, 3];
/// A player's picture is read up to this size.
const FILE_LIMIT: u64 = 32 << 20;

#[derive(Clone, PartialEq, Debug)]
pub enum Source {
    /// What launcher_custom holds now.
    Saved,
    Original,
    Sgdb(usize),
    File(PathBuf),
}

pub struct ArtState {
    /// Device pixels per point when the window opened: the logo is sized for it.
    pub scale: f32,
    /// The game's own art, for the preview of Original.
    pub original: Art,
    pub choice: [Source; 2],
    /// The player's pictures picked in this visit, one per kind.
    files: [Option<PathBuf>; 2],
    previews: HashMap<PathBuf, Option<Arc<RenderImage>>>,
    busy: bool,
}

impl ArtState {
    pub fn new(scale: f32, original: Art) -> ArtState {
        ArtState { scale, original, choice: [Source::Original, Source::Original], files: [None, None], previews: HashMap::new(), busy: false }
    }
}

/// launcher_custom\<name> in the player's folder.
pub fn custom_path(udir: &Path, name: &str) -> PathBuf {
    udir.join("launcher_custom").join(name)
}

impl LauncherView {
    fn custom(&self, k: usize) -> PathBuf {
        custom_path(&self.flow.player.udir, NAMES[k])
    }

    /// The choices ←→ go through, in order.
    fn art_sources(&self, k: usize) -> Vec<Source> {
        let mut v = Vec::new();
        if self.custom(k).is_file() {
            v.push(Source::Saved);
        }
        v.push(Source::Original);
        let n = self.steam_list(SGDB_LIST[k]).len();
        v.extend((0..n).map(Source::Sgdb));
        if let Some(f) = &self.lart.files[k] {
            v.push(Source::File(f.clone()));
        }
        v
    }

    pub(super) fn open_art(&mut self) {
        self.screen = Screen::Art;
        self.flow.act_focus = 0;
        self.lart.files = [None, None];
        self.lart.choice = [0, 1].map(|k| if self.custom(k).is_file() { Source::Saved } else { Source::Original });
    }

    pub(super) fn art_acts(&self) -> Vec<Act> {
        if self.lart.busy {
            return vec![];
        }
        let mut acts = Vec::new();
        if self.steam_art_missing() {
            acts.push(Act::Field(Field::SgdbKey));
        }
        acts.extend([Act::ArtRow(0), Act::ArtFile(0), Act::ArtRow(1), Act::ArtFile(1)]);
        if self.custom(0).is_file() || self.custom(1).is_file() {
            acts.push(Act::ArtReset);
        }
        acts.push(Act::ArtApply);
        acts
    }

    pub(super) fn art_change(&mut self, k: usize, step: isize, cx: &mut Context<Self>) {
        let list = self.art_sources(k);
        let at = list.iter().position(|s| *s == self.lart.choice[k]).unwrap_or(0) as isize;
        self.lart.choice[k] = list[(at + step).rem_euclid(list.len() as isize) as usize].clone();
        self.art_previews(cx);
    }

    pub(super) fn art_act(&mut self, act: Act, cx: &mut Context<Self>) {
        match act {
            Act::ArtRow(k) => self.art_change(k, 1, cx),
            Act::ArtFile(k) => self.art_pick_file(k, cx),
            Act::ArtReset => self.art_reset(cx),
            Act::ArtApply => self.art_apply(cx),
            _ => {}
        }
    }

    fn art_pick_file(&mut self, k: usize, cx: &mut Context<Self>) {
        let t = self.text();
        if self.flow.player.dry_run {
            return self.show_toast(t.test_picker, cx);
        }
        let what = [t.art_hero, t.art_logo][k].to_lowercase();
        let title = fill(t.art_file_title, &[("what", &what)]);
        let (filter, hwnd) = (t.art_file_filter, self.flow.hwnd);
        let start = self.lart.files[k].as_ref().and_then(|f| f.parent()).map(Path::to_path_buf);
        let (tx, rx) = futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            let _ = tx.send(platform::pick_file(hwnd, &title, filter, "*.png;*.jpg;*.jpeg", start.as_deref()));
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Some(file)) = rx.await {
                let _ = this.update(cx, |view, cx| {
                    view.lart.files[k] = Some(file.clone());
                    view.lart.choice[k] = Source::File(file);
                    view.art_previews(cx);
                    view.focus_act(Act::ArtApply);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// What the preview needs: the SteamGridDB pictures picked, the player's files.
    fn art_previews(&mut self, cx: &mut Context<Self>) {
        let mut urls = Vec::new();
        for k in 0..2 {
            match self.lart.choice[k].clone() {
                Source::Sgdb(i) => urls.extend(self.steam_list(SGDB_LIST[k]).get(i).map(|im| im.thumb.clone())),
                Source::File(f) if !self.lart.previews.contains_key(&f) => {
                    self.lart.previews.insert(f.clone(), None);
                    cx.spawn(async move |this, cx| {
                        let path = f.clone();
                        let image = cx.background_spawn(async move { read_picture(&path).map(|i| super::to_render_image(i.into_rgba8())) }).await;
                        let _ = this.update(cx, |view, cx| {
                            view.lart.previews.insert(f, image);
                            cx.notify();
                        });
                    })
                    .detach();
                }
                _ => {}
            }
        }
        self.fetch_thumbs(urls, cx);
    }

    fn art_reload(&mut self) {
        let p = &self.flow.player;
        self.art = super::load_art(&self.game, &p.game_dir, Some(&p.udir), self.lart.scale);
    }

    fn art_reset(&mut self, cx: &mut Context<Self>) {
        let t = self.text();
        if self.flow.player.dry_run {
            return self.show_toast(t.art_test, cx);
        }
        for k in 0..2 {
            let _ = std::fs::remove_file(self.custom(k));
        }
        self.art_reload();
        self.lart.choice = [Source::Original, Source::Original];
        self.focus_act(Act::ArtApply);
        self.show_toast(t.art_restored, cx);
    }

    /// Each picture as chosen: downloaded, copied or removed, then the title again.
    fn art_apply(&mut self, cx: &mut Context<Self>) {
        let t = self.text();
        if self.flow.player.dry_run {
            return self.show_toast(t.art_test, cx);
        }
        if self.lart.busy {
            return;
        }
        let jobs: Vec<(PathBuf, Source, Option<String>)> = (0..2)
            .map(|k| {
                let url = match self.lart.choice[k] {
                    Source::Sgdb(i) => self.steam_list(SGDB_LIST[k]).get(i).map(|im| im.url.clone()),
                    _ => None,
                };
                (self.custom(k), self.lart.choice[k].clone(), url)
            })
            .collect();
        let agent = self.agent_name();
        self.lart.busy = true;
        cx.spawn(async move |this, cx| {
            let ok = cx
                .background_spawn(async move {
                    let mut ok = true;
                    for (to, source, url) in jobs {
                        let bytes = match source {
                            Source::Saved => continue,
                            Source::Original => {
                                let _ = std::fs::remove_file(&to);
                                continue;
                            }
                            Source::Sgdb(_) => url.and_then(|u| crate::steam::download(&agent, &u)),
                            Source::File(f) => read_file(&f),
                        };
                        // only a picture the launcher can show goes in
                        ok &= bytes
                            .filter(|b| image::load_from_memory(b).is_ok())
                            .is_some_and(|b| to.parent().is_some_and(|d| std::fs::create_dir_all(d).is_ok()) && crate::files::write_file(&to, &b).is_ok());
                    }
                    ok
                })
                .await;
            let _ = this.update(cx, |view, cx| {
                view.lart.busy = false;
                view.art_reload();
                view.lart.choice = [0, 1].map(|k| if view.custom(k).is_file() { Source::Saved } else { Source::Original });
                let t = view.text();
                view.show_toast(if ok { t.art_changed } else { t.art_failed }, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// The picture a choice shows, if there is one yet.
    fn art_image(&self, k: usize) -> Option<Arc<RenderImage>> {
        let of = |a: &Art| if k == 0 { a.background.clone() } else { a.logo.as_ref().map(|l| l.0.clone()) };
        match &self.lart.choice[k] {
            Source::Saved => of(&self.art),
            Source::Original => of(&self.lart.original),
            Source::Sgdb(i) => match self.steam_list(SGDB_LIST[k]).get(*i).and_then(|im| self.steam_thumb(&im.thumb)) {
                Some(Thumb::Ready(image)) => Some(image.clone()),
                _ => None,
            },
            Source::File(f) => self.lart.previews.get(f).cloned().flatten(),
        }
    }

    fn art_value(&self, k: usize) -> SharedString {
        let t = self.text();
        match &self.lart.choice[k] {
            Source::Saved => t.art_saved.into(),
            Source::Original => t.art_original.into(),
            Source::Sgdb(i) => fill(t.art_sgdb, &[("n", &(i + 1).to_string()), ("m", &self.steam_list(SGDB_LIST[k]).len().to_string())]).into(),
            Source::File(f) => f.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()).into(),
        }
    }

    fn art_preview(&self, p: &Palette, scale: f32, k: usize, w: f32, h: f32) -> Div {
        let t = self.text();
        let inside = match self.art_image(k) {
            Some(image) => img(ImageSource::Render(image)).size_full().object_fit(if k == 0 { ObjectFit::Cover } else { ObjectFit::Contain }).into_any_element(),
            None if k == 1 && matches!(self.lart.choice[1], Source::Original) => div().text_color(p.title_fg).child(self.game.game.name.clone()).into_any_element(),
            // a game without a background picture: the title's plain color
            None if k == 0 && matches!(self.lart.choice[0], Source::Original) => div().text_color(p.muted).child(t.art_plain).into_any_element(),
            None => div().text_color(p.muted).child("…").into_any_element(),
        };
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(div().w(px(w)).h(px(h)).flex().items_center().justify_center().overflow_hidden().border_1().border_color(p.border).bg(p.title_bg).child(inside))
            .child(div().text_size(pixel_size(15., scale)).text_color(p.muted).child([t.art_hero, t.art_logo][k]))
    }

    pub(super) fn render_art(&self, p: &Palette, scale: f32, cx: &mut Context<Self>) -> AnyElement {
        let t = self.text();
        let row = |view: &Self, k: usize, cx: &mut Context<Self>| {
            div()
                .flex()
                .items_center()
                .gap(px(14.))
                .child(div().flex_1().min_w_0().child(view.choice_row(p, Act::ArtRow(k), [t.art_hero, t.art_logo][k], view.art_value(k), cx)))
                .child(view.button(p, Act::ArtFile(k), t.art_file_button, Kind::Normal, cx))
        };
        let mut body = div().flex().flex_col().child(div().mb(px(14.)).child(t.art_lead));
        if self.steam_art_missing() {
            body = body
                .child(self.text_field(p, Field::SgdbKey, t.sgdb_key, 180., cx))
                .child(div().mt(px(4.)).mb(px(8.)).text_size(pixel_size(15., scale)).text_color(p.muted).child(self.steam_art_note()));
        }
        body = body
            .child(row(self, 0, cx))
            .child(div().h(px(8.)))
            .child(row(self, 1, cx))
            .child(div().mt(px(14.)).flex().gap(px(24.)).items_start().child(self.art_preview(p, scale, 0, 352., 198.)).child(self.art_preview(p, scale, 1, 220., 110.)));
        let mut buttons = Vec::new();
        if self.custom(0).is_file() || self.custom(1).is_file() {
            buttons.push(self.button(p, Act::ArtReset, t.art_reset, Kind::Normal, cx));
        }
        buttons.push(self.button(p, Act::ArtApply, if self.lart.busy { t.art_applying } else { t.art_apply }, Kind::Primary, cx));
        window_frame(p, "art-window", self.window_content(p, scale, t.launcher_art.into(), None, body, buttons))
    }

    /// `--state` 28 and 29 for the photos: the window as it opens, and with
    /// made-up SteamGridDB art picked (the game's own pictures stand in).
    pub(super) fn show_art_state(&mut self, n: u32) {
        if n == 29 {
            self.steam_fake_art();
        }
        self.open_art();
        if n == 29 {
            self.lart.choice = [Source::Sgdb(1), Source::Sgdb(0)];
            self.focus_act(Act::ArtRow(1));
        }
    }
}

fn read_file(f: &Path) -> Option<Vec<u8>> {
    let len = std::fs::metadata(f).ok()?.len();
    (len <= FILE_LIMIT).then(|| std::fs::read(f).ok()).flatten()
}

/// A picture by its content (the saved ones have no extension).
pub fn read_picture(f: &Path) -> Option<image::DynamicImage> {
    image::load_from_memory(&read_file(f)?).ok()
}
