//! The game this exe was built for: launcher.toml and fonts, embedded by build.rs.

#![allow(dead_code)]

include!("game_schema.rs");
include!(concat!(env!("OUT_DIR"), "/embedded.rs"));

/// Parsed once; build.rs already validated the same text, so this cannot fail.
pub fn config() -> GameConfig {
    toml::from_str(GAME_TOML).expect("launcher.toml was validated at build time")
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOF4: &str = include_str!("../proto/bof4/launcher.toml");

    #[test]
    fn prototype_configs_are_valid() {
        for text in [BOF4, include_str!("../proto/wa2/launcher.toml"), include_str!("../proto/fm2/launcher.toml")] {
            let cfg: GameConfig = toml::from_str(text).unwrap();
            assert_eq!(validate(&cfg), Vec::<String>::new());
        }
    }

    #[test]
    fn bad_colour_and_unlisted_low_contrast_are_refused() {
        let mut cfg: GameConfig = toml::from_str(BOF4).unwrap();
        cfg.theme.muted = cfg.theme.surface.clone();
        let errors = validate(&cfg);
        assert!(errors.iter().any(|e| e.contains("muted/surface") && e.contains("below 4.5:1")), "{errors:?}");
        cfg.theme.allow_low_contrast = vec!["muted/surface".into()];
        assert_eq!(validate(&cfg), Vec::<String>::new());
        cfg.theme.border = "red".into();
        assert!(validate(&cfg).iter().any(|e| e.contains("theme.border = \"red\"")));
    }

    #[test]
    fn a_disc_patch_needs_hashes_sizes_and_plain_names() {
        let mut cfg: GameConfig = toml::from_str(include_str!("../proto/fm2/launcher.toml")).unwrap();
        let p = cfg.disc[0].patch.as_mut().expect("the FM2 prototype has a disc patch");
        p.md5 = "F8B2".into();
        p.image_size = p.source_size;
        p.image = "disc\\FM2".into();
        cfg.disc[0].serial.clear();
        let errors = validate(&cfg).join("\n");
        for want in ["disc 1 patch.md5", "are the same", "disc 1 patch.image", "needs its serial"] {
            assert!(errors.contains(want), "{want}: {errors}");
        }
    }
}
