//! The game this exe was built for: launcher.toml and fonts, embedded by build.rs.

#![allow(dead_code)]

include!("game_schema.rs");
include!(concat!(env!("OUT_DIR"), "/embedded.rs"));

/// Parsed once; build.rs already validated the same text, so this cannot fail.
pub fn config() -> GameConfig {
    toml::from_str(GAME_TOML).expect("launcher.toml was validated at build time")
}
