// The launcher.toml schema. Shared verbatim by build.rs (validation at the
// game's build) and the exe (reading the embedded copy), via include!.

#[derive(serde::Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct GameConfig {
    pub game: GameSection,
    #[serde(default)]
    pub disc: Vec<DiscSection>,
    pub install: Option<InstallSection>,
    pub game_language: Option<GameLanguageSection>,
    pub update: Option<UpdateSection>,
    pub achievements: Option<AchievementsSection>,
    pub steam: Option<SteamSection>,
    #[serde(default)]
    pub features: FeaturesSection,
    #[serde(default)]
    pub art: ArtSection,
    pub manual: Option<ManualSection>,
    pub options: OptionsSection,
    /// The Controls window: the game's launcher_controls.h adapter (c/launcher_controls.h),
    /// its controls model and the Portuguese texts by English text.
    pub controls: OptionsSection,
    pub theme: ThemeSection,
    pub support: Option<SupportSection>,
}

#[derive(serde::Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct GameSection {
    /// Public name, never the official title.
    pub name: String,
    /// The game's id in its game.toml (e.g. SLUS-01324): the texture packs'
    /// folder and the pack check use it.
    pub id: String,
    pub exe: String,
    /// Documents\My Games\<user_dir>
    pub user_dir: String,
    pub registry_key: String,
    pub launcher_ini: String,
    /// The game's own player files next to launcher_ini (graphics, controls...):
    /// copied into the player's folder on the first run.
    #[serde(default)]
    pub player_files: Vec<String>,
    /// The Start menu shortcut's description.
    pub description: String,
    /// "owner/name" on GitHub, for Installed apps' link; empty: none.
    #[serde(default)]
    pub repo: String,
    /// The exe's icon (.ico), relative to launcher.toml; empty: Windows' default.
    #[serde(default)]
    pub icon: String,
}

#[derive(serde::Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Localized {
    pub en: String,
    pub pt: String,
}

#[derive(serde::Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct DiscSection {
    pub serial: String,
    pub label: Localized,
    /// The disc may also be another release the patch turns into this one.
    pub patch: Option<DiscPatch>,
}

/// A release of the disc the game is not made from, and the patch (the
/// player's own file, never shipped) that makes the game's image from it.
/// Sizes and MD5s are of the single .bin; the image is written to <game>\disc.
#[derive(serde::Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct DiscPatch {
    /// What the patch is, as the step names it ("the English Extended translation").
    pub label: Localized,
    pub source_size: u64,
    pub source_md5: String,
    /// The patch's file name as its makers give it.
    pub file: String,
    pub md5: String,
    /// The image's name, without .bin/.cue.
    pub image: String,
    pub image_size: u64,
    pub image_md5: String,
}

#[derive(serde::Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct InstallSection {
    pub kit: String,
    pub python: String,
}

#[derive(serde::Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct LanguageValue {
    /// Kept in the launcher ini, [game] language.
    pub id: String,
    pub label: String,
    /// What the game gets in `game_language.env` with this language; empty:
    /// the variable is removed.
    #[serde(default)]
    pub env: String,
}

#[derive(serde::Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct GameLanguageSection {
    pub values: Vec<LanguageValue>,
    /// The environment variable the game reads at start (WA2: WA2_TEXT);
    /// empty: the game has no switch yet and the choice is only kept.
    #[serde(default)]
    pub env: String,
}

#[derive(serde::Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct UpdateSection {
    pub repo: String,
    pub key: String,
}

#[derive(serde::Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct AchievementsSection {
    /// 0 hides the screen.
    pub ra_game_id: u32,
}

#[derive(serde::Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct SteamSection {
    /// The original game's name, which SteamGridDB knows it by (default: [game] name).
    pub sgdb_search: String,
}

#[derive(serde::Deserialize, Clone, Debug, Default)]
#[serde(deny_unknown_fields)]
pub struct FeaturesSection {
    #[serde(default)]
    pub hacks: bool,
    #[serde(default)]
    pub pad_capture: bool,
}

#[derive(serde::Deserialize, Clone, Debug, Default)]
#[serde(deny_unknown_fields)]
pub struct ArtSection {
    /// Relative to the game folder; stays outside the exe and the git tree.
    pub background: Option<String>,
    pub logo: Option<String>,
    /// Title lines drawn with the display font when there is no logo image.
    #[serde(default)]
    pub wordmark: Vec<String>,
}

#[derive(serde::Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct ManualSection {
    pub en: String,
    pub pt: String,
    /// The folder of the pictures the manual names; without it, the manual's own.
    #[serde(default)]
    pub pictures: Option<String>,
}

/// The Settings window's graphics options: paths relative to launcher.toml.
#[derive(serde::Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct OptionsSection {
    /// The game's launcher_options.h adapter (c/launcher_options.h).
    pub adapter: String,
    /// The game's own options table; their folders are the include path.
    pub sources: Vec<String>,
    /// Portuguese tab, profile and option texts, by key (English comes from the C).
    pub pt: String,
}

#[derive(serde::Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct SupportSection {
    pub kofi: String,
}

/// Window roles come from the original launcher's ui.h; the title roles from
/// the approved title-screen mockup. Colors are "#rrggbb".
#[derive(serde::Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct ThemeSection {
    pub surface: String,
    pub field: String,
    pub foreground: String,
    pub text_shadow: Option<String>,
    pub muted: String,
    pub border: String,
    pub bevel: String,
    pub selection: String,
    pub selection_line: String,
    pub selection_ink: String,
    pub tab: String,
    pub tab_ink: String,
    pub bar: String,
    pub primary: String,
    pub on_primary: String,
    pub success: String,
    pub warning: String,
    pub danger: String,
    /// Paths relative to launcher.toml; embedded in the exe.
    pub font_display: String,
    pub font_body: String,
    /// Family names inside those font files.
    pub font_display_family: String,
    pub font_body_family: String,
    #[serde(default)]
    pub cursor: String,
    /// Window frame: outer border and inner bevel widths in px; corner
    /// brackets in `primary` instead of a bevel (FM2).
    #[serde(default = "one")]
    pub frame_border: u8,
    #[serde(default)]
    pub frame_bevel: u8,
    #[serde(default)]
    pub frame_corners: bool,
    /// Text pairs allowed below 4.5:1, e.g. "muted/surface", kept on purpose.
    #[serde(default)]
    pub allow_low_contrast: Vec<String>,
    pub title: TitleTheme,
}

#[derive(serde::Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct TitleTheme {
    pub background: String,
    pub foreground: String,
    pub muted: String,
    pub focus: String,
    pub accent: String,
    pub on_accent: String,
    pub border: String,
}

fn one() -> u8 {
    1
}

pub fn parse_hex_color(s: &str) -> Option<u32> {
    let hex = s.strip_prefix('#')?;
    if hex.len() != 6 {
        return None;
    }
    u32::from_str_radix(hex, 16).ok()
}

fn channel_luminance(c: u32) -> f64 {
    let v = c as f64 / 255.0;
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

/// WCAG contrast ratio between two "#rrggbb" colors.
pub fn contrast_ratio(a: u32, b: u32) -> f64 {
    let lum = |c: u32| {
        0.2126 * channel_luminance((c >> 16) & 0xff)
            + 0.7152 * channel_luminance((c >> 8) & 0xff)
            + 0.0722 * channel_luminance(c & 0xff)
    };
    let (la, lb) = (lum(a), lum(b));
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

impl ThemeSection {
    /// Every (name, color) pair, for validation.
    pub fn colors(&self) -> Vec<(&'static str, &str)> {
        let mut v = vec![
            ("surface", self.surface.as_str()),
            ("field", self.field.as_str()),
            ("foreground", self.foreground.as_str()),
            ("muted", self.muted.as_str()),
            ("border", self.border.as_str()),
            ("bevel", self.bevel.as_str()),
            ("selection", self.selection.as_str()),
            ("selection_line", self.selection_line.as_str()),
            ("selection_ink", self.selection_ink.as_str()),
            ("tab", self.tab.as_str()),
            ("tab_ink", self.tab_ink.as_str()),
            ("bar", self.bar.as_str()),
            ("primary", self.primary.as_str()),
            ("on_primary", self.on_primary.as_str()),
            ("success", self.success.as_str()),
            ("warning", self.warning.as_str()),
            ("danger", self.danger.as_str()),
            ("title.background", self.title.background.as_str()),
            ("title.foreground", self.title.foreground.as_str()),
            ("title.muted", self.title.muted.as_str()),
            ("title.focus", self.title.focus.as_str()),
            ("title.accent", self.title.accent.as_str()),
            ("title.on_accent", self.title.on_accent.as_str()),
            ("title.border", self.title.border.as_str()),
        ];
        if let Some(s) = &self.text_shadow {
            v.push(("text_shadow", s.as_str()));
        }
        v
    }

    /// Text-on-background pairs the screens actually draw, as "text/background".
    pub fn text_pairs(&self) -> Vec<(String, &str, &str)> {
        [
            ("foreground", "surface", &self.foreground, &self.surface),
            ("foreground", "field", &self.foreground, &self.field),
            ("muted", "surface", &self.muted, &self.surface),
            ("selection_ink", "selection", &self.selection_ink, &self.selection),
            ("tab_ink", "tab", &self.tab_ink, &self.tab),
            ("on_primary", "primary", &self.on_primary, &self.primary),
            ("success", "surface", &self.success, &self.surface),
            ("warning", "surface", &self.warning, &self.surface),
            ("danger", "surface", &self.danger, &self.surface),
            ("on_primary", "danger", &self.on_primary, &self.danger),
            ("title.foreground", "title.background", &self.title.foreground, &self.title.background),
            ("title.foreground", "title.focus", &self.title.foreground, &self.title.focus),
            ("title.muted", "title.background", &self.title.muted, &self.title.background),
            ("title.on_accent", "title.accent", &self.title.on_accent, &self.title.accent),
        ]
        .into_iter()
        .map(|(t, b, tc, bc)| (format!("{t}/{b}"), tc.as_str(), bc.as_str()))
        .collect()
    }
}

/// Every problem in the config, as readable messages; empty when valid.
pub fn validate(cfg: &GameConfig) -> Vec<String> {
    let mut errors = Vec::new();
    let g = &cfg.game;
    for (field, value) in [
        ("game.name", &g.name),
        ("game.id", &g.id),
        ("game.exe", &g.exe),
        ("game.user_dir", &g.user_dir),
        ("game.registry_key", &g.registry_key),
        ("game.launcher_ini", &g.launcher_ini),
    ] {
        if value.trim().is_empty() {
            errors.push(format!("{field} is empty"));
        }
    }
    if cfg.disc.is_empty() {
        errors.push("at least one [[disc]] is required".into());
    }
    for (n, d) in cfg.disc.iter().enumerate() {
        let Some(p) = &d.patch else { continue };
        let at = format!("disc {} patch", n + 1);
        if d.serial.is_empty() {
            errors.push(format!("{at}: the disc needs its serial"));
        }
        for (field, md5) in [("source_md5", &p.source_md5), ("md5", &p.md5), ("image_md5", &p.image_md5)] {
            if md5.len() != 32 || !md5.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)) {
                errors.push(format!("{at}.{field} = \"{md5}\" is not 32 lowercase hex digits"));
            }
        }
        for (field, size) in [("source_size", p.source_size), ("image_size", p.image_size)] {
            if size == 0 || size % 2352 != 0 {
                errors.push(format!("{at}.{field} = {size} is not a whole number of 2352-byte sectors"));
            }
        }
        // the step tells the two releases apart by size before it reads them
        if p.source_size == p.image_size {
            errors.push(format!("{at}: source_size and image_size are the same"));
        }
        for (field, name) in [("file", &p.file), ("image", &p.image)] {
            if name.trim().is_empty() || name.contains(['/', '\\', ':']) {
                errors.push(format!("{at}.{field} = \"{name}\" must be a plain file name"));
            }
        }
    }
    if let Some(lang) = &cfg.game_language {
        if lang.values.is_empty() {
            errors.push("game_language.values is empty".into());
        }
    }
    if cfg.art.logo.is_none() && cfg.art.wordmark.is_empty() {
        errors.push("[art] needs a logo or a wordmark".into());
    }
    let t = &cfg.theme;
    let mut colors_ok = true;
    for (name, value) in t.colors() {
        if parse_hex_color(value).is_none() {
            errors.push(format!("theme.{name} = \"{value}\" is not #rrggbb"));
            colors_ok = false;
        }
    }
    if colors_ok {
        for (pair, text, bg) in t.text_pairs() {
            let ratio = contrast_ratio(parse_hex_color(text).unwrap(), parse_hex_color(bg).unwrap());
            if ratio < 4.5 && !t.allow_low_contrast.iter().any(|p| p == &pair) {
                errors.push(format!(
                    "theme {pair} contrast is {ratio:.2}:1, below 4.5:1 (list it in theme.allow_low_contrast to keep it on purpose)"
                ));
            }
        }
    }
    errors
}
