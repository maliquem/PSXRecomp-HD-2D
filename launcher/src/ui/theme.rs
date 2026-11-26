//! The game's theme as GPUI colors. Every color on screen comes from here, and
//! everything here comes from the game's launcher.toml.

use crate::game::{ThemeSection, parse_hex_color};
use gpui_kit::*;

#[derive(Clone)]
pub struct Palette {
    pub surface: Hsla,
    pub foreground: Hsla,
    pub muted: Hsla,
    pub border: Hsla,
    pub bevel: Hsla,
    pub selection: Hsla,
    pub selection_line: Hsla,
    pub selection_ink: Hsla,
    pub tab: Hsla,
    pub tab_ink: Hsla,
    pub primary: Hsla,
    pub field: Hsla,
    pub bar: Hsla,
    pub on_primary: Hsla,
    pub success: Hsla,
    pub warning: Hsla,
    pub danger: Hsla,
    pub title_bg: Hsla,
    pub title_fg: Hsla,
    pub title_muted: Hsla,
    pub title_focus: Hsla,
    pub title_accent: Hsla,
    pub title_border: Hsla,
    pub display_family: SharedString,
    pub body_family: SharedString,
    pub frame_border: f32,
    pub frame_bevel: f32,
    pub frame_corners: bool,
}

impl Global for Palette {}

fn color(hex: &str) -> Hsla {
    rgb(parse_hex_color(hex).expect("validated at build time")).into()
}

impl Palette {
    pub fn new(t: &ThemeSection) -> Self {
        Palette {
            surface: color(&t.surface),
            foreground: color(&t.foreground),
            muted: color(&t.muted),
            border: color(&t.border),
            bevel: color(&t.bevel),
            selection: color(&t.selection),
            selection_line: color(&t.selection_line),
            selection_ink: color(&t.selection_ink),
            tab: color(&t.tab),
            tab_ink: color(&t.tab_ink),
            primary: color(&t.primary),
            field: color(&t.field),
            bar: color(&t.bar),
            on_primary: color(&t.on_primary),
            success: color(&t.success),
            warning: color(&t.warning),
            danger: color(&t.danger),
            title_bg: color(&t.title.background),
            title_fg: color(&t.title.foreground),
            title_muted: color(&t.title.muted),
            title_focus: color(&t.title.focus),
            title_accent: color(&t.title.accent),
            title_border: color(&t.title.border),
            display_family: t.font_display_family.clone().into(),
            body_family: t.font_body_family.clone().into(),
            frame_border: t.frame_border as f32,
            frame_bevel: t.frame_bevel as f32,
            frame_corners: t.frame_corners,
        }
    }
}

pub fn with_alpha(mut c: Hsla, a: f32) -> Hsla {
    c.a = a;
    c
}

/// Pixel fonts are drawn on a 16-device-pixel grid; any other size blurs them.
/// Returns the logical size nearest to `design` that lands on that grid at the
/// window's scale factor.
pub fn pixel_size(design: f32, scale: f32) -> Pixels {
    let k = (design * scale / 16.0).round().max(1.0);
    px(16.0 * k / scale)
}

#[cfg(test)]
mod tests {
    use super::pixel_size;
    use gpui_kit::px;

    #[test]
    fn sizes_land_on_the_16px_grid() {
        assert_eq!(pixel_size(17.0, 1.0), px(16.0));
        assert_eq!(pixel_size(26.0, 1.0), px(32.0));
        assert_eq!(pixel_size(26.0, 1.5), px(32.0 / 1.5)); // 39 device px -> 32
        assert_eq!(pixel_size(10.0, 1.0), px(16.0));
    }
}
