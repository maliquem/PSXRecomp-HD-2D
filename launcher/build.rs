// Builds the launcher for ONE game: PSX_LAUNCHER_GAME names that game's
// launcher.toml. The config, theme and fonts are validated here and embedded
// in the exe, so the exe carries the game's identity and serves no other game.
// The framework's own C (keybinds.ini / config.ini [KeyMap] format owner) is
// compiled in, so there is one implementation of those formats.

use std::path::{Path, PathBuf};

include!("src/game_schema.rs");

fn main() {
    println!("cargo:rerun-if-env-changed=PSX_LAUNCHER_GAME");
    println!("cargo:rerun-if-changed=src/game_schema.rs");
    let Ok(toml_path) = std::env::var("PSX_LAUNCHER_GAME") else {
        panic!(
            "PSX_LAUNCHER_GAME is not set: point it at the game's launcher/launcher.toml \
             (the game's CMake does this through psxrecomp_add_launcher)"
        );
    };
    // absolute(), not canonicalize(): no \?\ prefix in messages and include paths.
    let toml_path = std::path::absolute(&toml_path).unwrap_or_else(|e| panic!("PSX_LAUNCHER_GAME: {e}"));
    println!("cargo:rerun-if-changed={}", toml_path.display());
    let text = std::fs::read_to_string(&toml_path).unwrap_or_else(|e| panic!("{}: {e}", toml_path.display()));
    let cfg: GameConfig = toml::from_str(&text).unwrap_or_else(|e| panic!("{}:\n{e}", toml_path.display()));
    let errors = validate(&cfg);
    if !errors.is_empty() {
        panic!("{} is not valid:\n  - {}", toml_path.display(), errors.join("\n  - "));
    }

    let base = toml_path.parent().unwrap();
    let resolve = |rel: &str, what: &str| -> PathBuf {
        let p = std::path::absolute(base.join(rel)).unwrap();
        if !p.is_file() {
            panic!("theme.{what} = {rel}: {} does not exist", p.display());
        }
        println!("cargo:rerun-if-changed={}", p.display());
        p
    };
    let display = resolve(&cfg.theme.font_display, "font_display");
    let body = resolve(&cfg.theme.font_body, "font_body");

    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    std::fs::write(out.join("game.toml"), &text).unwrap();
    let embedded = format!(
        "pub const GAME_TOML: &str = include_str!({:?});\n\
         pub const FONT_DISPLAY: &[u8] = include_bytes!({:?});\n\
         pub const FONT_BODY: &[u8] = include_bytes!({:?});\n",
        out.join("game.toml"),
        display,
        body,
    );
    std::fs::write(out.join("embedded.rs"), embedded).unwrap();

    compile_framework_c();
}

fn compile_framework_c() {
    let framework = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
    let sources = ["runtime/src/psx_keybinds.c", "runtime/src/host_keymap.c"];
    for s in sources {
        println!("cargo:rerun-if-changed={}", framework.join(s).display());
    }
    println!("cargo:rerun-if-changed={}", framework.join("runtime/include").display());
    let mut build = cc::Build::new();
    build
        .files(sources.iter().map(|s| framework.join(s)))
        .include(framework.join("runtime/include"))
        .include(Path::new(sdl3_src::SOURCE_DIR).join("include"))
        .define("PSX_SDL3", None)
        .warnings(false);
    build.compile("psxrecomp_framework_c");
}
