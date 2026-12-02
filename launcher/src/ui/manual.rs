//! The Manual window: the game's manual_<lang>.md beside the launcher. A small
//! Markdown, the one tools/make_manual.py reads too: `# title`, `## chapter`,
//! `### section`, `- bullet`, `![caption](picture)`, `**bold**`; one line, one
//! paragraph. The chapters are a list on the left, the chosen one's text on the
//! right; Right goes into the text to scroll it, Left comes back.

use super::flow::Act;
use super::text::Lang;
use super::theme::{Palette, pixel_size};
use super::{LauncherView, Screen};
use crate::pad::Nav;
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::collections::HashMap;
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

/// The pictures' width: the page's text column less the scroll bar's margin.
const PAGE_W: f32 = 450.;
/// One Up or Down in the text.
const STEP: f32 = 64.;

#[derive(Debug, PartialEq, Clone)]
pub enum Block {
    Section(String),
    Bullet(Rich),
    Text(Rich),
    Picture { caption: String, file: String },
}

/// A line with its **bold** parts, as byte ranges of `text`.
#[derive(Debug, PartialEq, Clone, Default)]
pub struct Rich {
    pub text: String,
    pub bold: Vec<Range<usize>>,
}

fn rich(line: &str) -> Rich {
    let mut r = Rich::default();
    let mut open = None;
    for (i, part) in line.split("**").enumerate() {
        if i > 0 {
            match open.take() {
                Some(start) if start < r.text.len() => r.bold.push(start..r.text.len()),
                Some(_) => {}
                None => open = Some(r.text.len()),
            }
        }
        r.text.push_str(&part.replace('`', ""));
    }
    r
}

#[derive(Debug, Default)]
pub struct Doc {
    pub chapters: Vec<(String, Vec<Block>)>,
}

/// The lines before the first chapter open the first one.
pub fn parse(md: &str) -> Doc {
    let mut title = String::new();
    let mut intro = Vec::new();
    let mut chapters: Vec<(String, Vec<Block>)> = Vec::new();
    for line in md.lines().map(str::trim_end).filter(|l| !l.is_empty()) {
        let block = if let Some(t) = line.strip_prefix("# ") {
            title = t.to_owned();
            continue;
        } else if let Some(t) = line.strip_prefix("## ") {
            let blocks = if chapters.is_empty() { std::mem::take(&mut intro) } else { Vec::new() };
            chapters.push((t.to_owned(), blocks));
            continue;
        } else if let Some(t) = line.strip_prefix("### ") {
            Block::Section(t.to_owned())
        } else if let Some(t) = line.strip_prefix("- ") {
            Block::Bullet(rich(t))
        } else if let Some((caption, rest)) = line.strip_prefix("![").and_then(|l| l.split_once("](")) {
            Block::Picture { caption: caption.to_owned(), file: rest.trim_end_matches(')').to_owned() }
        } else {
            Block::Text(rich(line))
        };
        match chapters.last_mut() {
            Some((_, blocks)) => blocks.push(block),
            None => intro.push(block),
        }
    }
    if chapters.is_empty() && !intro.is_empty() {
        chapters.push((title, intro));
    }
    Doc { chapters }
}

struct Picture {
    /// Its size on the page.
    h: f32,
    /// None while it is decoded.
    image: Option<Arc<RenderImage>>,
}

#[derive(Default)]
pub struct ManualState {
    lang: Option<Lang>,
    doc: Doc,
    pub chapter: usize,
    pictures: HashMap<String, Picture>,
    scroll: ScrollHandle,
    /// The window's scale at startup: the pictures are made the page's size in
    /// device pixels once, so they are not shrunk again on the screen.
    // shortcut: a move to a monitor of another scale keeps the first size, as the logo does.
    scale: f32,
}

impl ManualState {
    pub fn new(scale: f32) -> Self {
        ManualState { scale, ..Default::default() }
    }
}

impl LauncherView {
    pub(super) fn open_manual(&mut self, cx: &mut Context<Self>) {
        let lang = self.lang();
        self.manual_load(lang, cx);
        self.manual.chapter = 0;
        self.screen = Screen::Manual;
        self.focus_act(Act::Chapter(0));
    }

    /// The manual's chosen language, the launcher's when it opens.
    pub(super) fn manual_lang(&self) -> Lang {
        self.manual.lang.unwrap_or(self.lang())
    }

    pub(super) fn manual_load(&mut self, lang: Lang, cx: &mut Context<Self>) {
        let Some(m) = &self.game.manual else { return };
        let file = self.flow.player.game_dir.join(if lang == Lang::Pt { &m.pt } else { &m.en });
        let pictures = match &m.pictures {
            Some(p) => self.flow.player.game_dir.join(p),
            None => file.parent().map(Path::to_path_buf).unwrap_or_default(),
        };
        self.manual.lang = Some(lang);
        self.manual.doc = std::fs::read_to_string(&file).map(|md| parse(&md)).unwrap_or_default();
        self.manual.chapter = self.manual.chapter.min(self.manual.doc.chapters.len().saturating_sub(1));
        self.manual.scroll.set_offset(point(px(0.), px(0.)));
        // the sizes now, so the page does not move when a picture comes in
        let mut todo = Vec::new();
        for (_, blocks) in &self.manual.doc.chapters {
            for b in blocks {
                let Block::Picture { file, .. } = b else { continue };
                // a name, never a path out of the folder
                let Some(name) = Path::new(file).file_name() else { continue };
                let path = pictures.join(name);
                if self.manual.pictures.contains_key(file) {
                    continue;
                }
                if let Ok((w, h)) = image::image_dimensions(&path) {
                    let page_h = PAGE_W * h as f32 / w.max(1) as f32;
                    self.manual.pictures.insert(file.clone(), Picture { h: page_h, image: None });
                    todo.push((file.clone(), path, page_h));
                }
            }
        }
        if todo.is_empty() {
            return;
        }
        let scale = self.manual.scale.max(1.0);
        cx.spawn(async move |this, cx| {
            let done = cx
                .background_spawn(async move {
                    todo.into_iter()
                        .filter_map(|(file, path, h)| {
                            let rgba = image::open(path).ok()?.into_rgba8();
                            let (w, h) = ((PAGE_W * scale).round() as u32, (h * scale).round().max(1.) as u32);
                            let fitted = if rgba.width() > w { image::imageops::resize(&rgba, w, h, image::imageops::FilterType::CatmullRom) } else { rgba };
                            Some((file, super::to_render_image(fitted)))
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            let _ = this.update(cx, |view, cx| {
                for (file, image) in done {
                    if let Some(p) = view.manual.pictures.get_mut(&file) {
                        p.image = Some(image);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn manual_acts(&self) -> Vec<Act> {
        let mut acts = vec![Act::ManualLang];
        acts.extend((0..self.manual.doc.chapters.len()).map(Act::Chapter));
        acts.push(Act::ManualText);
        acts
    }

    pub(super) fn manual_choose(&mut self, chapter: usize) {
        if self.manual.chapter != chapter {
            self.manual.chapter = chapter;
            self.manual.scroll.set_offset(point(px(0.), px(0.)));
        }
    }

    pub(super) fn manual_switch_lang(&mut self, cx: &mut Context<Self>) {
        let other = if self.manual_lang() == Lang::Pt { Lang::En } else { Lang::Pt };
        self.manual_load(other, cx);
    }

    /// What differs from the other windows; false leaves the input to `flow_nav`.
    pub(super) fn manual_nav(&mut self, input: Nav, cx: &mut Context<Self>) -> bool {
        let focused = self.focused_act();
        let chapters = self.manual.doc.chapters.len();
        match (input, focused) {
            (Nav::Left | Nav::Right | Nav::Confirm, Some(Act::ManualLang)) => self.manual_switch_lang(cx),
            (Nav::Up | Nav::Down, Some(Act::ManualText)) => {
                let (now, max) = (self.manual.scroll.offset(), self.manual.scroll.max_offset());
                let step = if input == Nav::Up { STEP } else { -STEP };
                // before the first layout max is 0: the layout clamps the bottom itself
                let y = (now.y + px(step)).min(px(0.));
                self.manual.scroll.set_offset(point(now.x, if max.y > px(0.) { y.max(-max.y) } else { y }));
            }
            (Nav::Left, Some(Act::ManualText)) => self.focus_act(Act::Chapter(self.manual.chapter)),
            (Nav::Right | Nav::Confirm, Some(Act::Chapter(i))) => {
                self.manual_choose(i);
                self.focus_act(Act::ManualText);
            }
            // Up and Down go round the language and the chapters; a chapter shows as it is reached
            (Nav::Up | Nav::Down, _) => {
                let n = chapters + 1;
                let at = self.flow.act_focus.min(n - 1);
                self.flow.act_focus = if input == Nav::Up { (at + n - 1) % n } else { (at + 1) % n };
                if let Some(Act::Chapter(i)) = self.focused_act() {
                    self.manual_choose(i);
                }
            }
            (Nav::TabPrev | Nav::TabNext, _) if chapters > 0 => {
                let step = if input == Nav::TabPrev { chapters - 1 } else { 1 };
                self.manual_choose((self.manual.chapter + step) % chapters);
                if matches!(focused, Some(Act::Chapter(_))) {
                    self.focus_act(Act::Chapter(self.manual.chapter));
                }
            }
            (Nav::Left | Nav::Right | Nav::Confirm, _) => {}
            _ => return false,
        }
        true
    }

    /// Where the text is, when it is longer than its box. Drawn at paint time,
    /// after the text's layout, so it always matches the chapter on screen.
    fn manual_scrollbar(&self, p: &Palette) -> impl IntoElement {
        let s = self.manual.scroll.clone();
        let (track, thumb) = (p.border, p.muted);
        canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                let (max, view) = (s.max_offset().y, s.bounds().size.height);
                if max <= px(1.) || view <= px(0.) {
                    return;
                }
                // inside the page's right margin, clear of the focus line on every side
                let x = bounds.right() - px(12.);
                let h = bounds.size.height - px(12.);
                let thumb_h = (h * (view / (view + max))).max(px(30.));
                let top = (h - thumb_h) * (-s.offset().y / max).clamp(0., 1.);
                let y = bounds.top() + px(6.);
                window.paint_quad(fill(Bounds::new(point(x, y), size(px(4.), h)), track));
                window.paint_quad(fill(Bounds::new(point(x, y + top), size(px(4.), thumb_h)), thumb));
            },
        )
        .absolute()
        .inset_0()
    }

    fn rich_text(&self, p: &Palette, r: &Rich) -> StyledText {
        let bold = HighlightStyle { color: Some(p.primary), ..Default::default() };
        StyledText::new(r.text.clone()).with_highlights(r.bold.iter().map(|range| (range.clone(), bold)))
    }

    fn manual_block(&self, p: &Palette, scale: f32, b: &Block) -> AnyElement {
        match b {
            Block::Section(t) => div()
                .pt(px(14.))
                .pb(px(4.))
                .font_family(p.display_family.clone())
                .text_size(pixel_size(20., scale))
                .child(t.clone())
                .into_any_element(),
            Block::Bullet(r) => div()
                .flex()
                .gap(px(10.))
                .py(px(4.))
                .child(div().flex_none().mt(px(9.)).size(px(6.)).bg(p.primary))
                .child(div().flex_1().min_w_0().child(self.rich_text(p, r)))
                .into_any_element(),
            Block::Text(r) => div().py(px(5.)).child(self.rich_text(p, r)).into_any_element(),
            Block::Picture { caption, file } => {
                let Some(pic) = self.manual.pictures.get(file) else { return div().into_any_element() };
                let frame = div().w(px(PAGE_W)).h(px(pic.h)).bg(p.field);
                let frame = match &pic.image {
                    Some(image) => frame.child(img(ImageSource::Render(image.clone())).size_full()),
                    None => frame,
                };
                div()
                    .pt(px(8.))
                    .pb(px(10.))
                    .child(frame)
                    .child(div().mt(px(6.)).text_size(pixel_size(15., scale)).text_color(p.muted).child(caption.clone()))
                    .into_any_element()
            }
        }
    }

    pub(super) fn render_manual(&self, p: &Palette, scale: f32, cx: &mut Context<Self>) -> AnyElement {
        let t = self.text();
        let doc = &self.manual.doc;
        let lang_value: SharedString = if self.manual_lang() == Lang::Pt { "Português".into() } else { "English".into() };
        let focused = self.focused_act();

        let list = div().w(px(200.)).flex_none().flex().flex_col().gap(px(2.)).children(doc.chapters.iter().enumerate().map(|(i, (name, _))| {
            let act = Act::Chapter(i);
            let here = focused == Some(act);
            let ink = if here { p.selection_ink } else if i == self.manual.chapter { p.primary } else { p.foreground };
            div()
                .id(act.id())
                .relative()
                .min_h(px(40.))
                .pl(px(20.))
                .pr(px(10.))
                .py(px(6.))
                .flex()
                .items_center()
                .text_color(ink)
                .cursor_pointer()
                .when(i == self.manual.chapter, |el| el.child(div().absolute().left(px(6.)).top(px(16.)).size(px(6.)).bg(p.primary)))
                .when(here, |el| el.bg(p.selection).child(div().absolute().inset_0().border_1().border_color(p.selection_line)))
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
                // min_w_0: a long name wraps inside the list
                .child(div().flex_1().min_w_0().child(name.clone()))
        }));

        let blocks = doc.chapters.get(self.manual.chapter).map(|(_, b)| b.as_slice()).unwrap_or_default();
        let text_focused = focused == Some(Act::ManualText);
        let page = div()
            .id("manual-text")
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            .track_scroll(&self.manual.scroll)
            .pl(px(4.))
            .pr(px(18.))
            .pb(px(20.))
            .line_height(relative(1.5))
            .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
                view.focus_act(Act::ManualText);
                cx.notify();
            }))
            .when(doc.chapters.is_empty(), |el| el.child(div().text_color(p.muted).child(t.manual_missing)))
            .children(blocks.iter().map(|b| self.manual_block(p, scale, b)));
        let page = div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(page)
            .child(self.manual_scrollbar(p))
            .when(text_focused, |el| el.child(div().absolute().inset_0().border_1().border_color(p.selection_line)));

        let body = div()
            .size_full()
            .flex()
            .flex_col()
            .child(div().w(px(540.)).mb(px(14.)).child(self.choice_row(p, Act::ManualLang, t.manual_language, lang_value, cx)))
            .child(div().flex_1().min_h_0().flex().gap(px(28.)).child(list).child(page));
        let content = self.window_content(p, scale, t.manual.into(), None, body, vec![]);
        super::panels::window_frame(p, "manual-window", content)
    }
}

#[cfg(test)]
mod tests {
    use super::{Block, Rich, parse};

    #[test]
    fn a_manual_is_read() {
        let doc = parse(
            "# Manual\r\n\r\nIntro **line**.\r\n\r\n## One\r\n\r\n- **Bold:** `code` and more\r\n### Sub\r\n![A picture](pic.jpg)\r\n\r\n## Two\r\nText **open\r\n",
        );
        let names: Vec<_> = doc.chapters.iter().map(|c| c.0.as_str()).collect();
        assert_eq!(names, ["One", "Two"]);
        let one = &doc.chapters[0].1;
        assert_eq!(one[0], Block::Text(Rich { text: "Intro line.".into(), bold: vec![6..10] }));
        assert_eq!(one[1], Block::Bullet(Rich { text: "Bold: code and more".into(), bold: vec![0..5] }));
        assert_eq!(one[2], Block::Section("Sub".into()));
        assert_eq!(one[3], Block::Picture { caption: "A picture".into(), file: "pic.jpg".into() });
        // an unclosed ** is left plain
        assert_eq!(doc.chapters[1].1, [Block::Text(Rich { text: "Text open".into(), bold: vec![] })]);
        // no chapters: the whole text under the title
        assert_eq!(parse("# T\nA line").chapters[0].0, "T");
        assert!(parse("").chapters.is_empty());
    }
}
