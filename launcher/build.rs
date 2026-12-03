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
            panic!("{what} = {rel}: {} does not exist", p.display());
        }
        println!("cargo:rerun-if-changed={}", p.display());
        p
    };
    let display = resolve(&cfg.theme.font_display, "theme.font_display");
    let body = resolve(&cfg.theme.font_body, "theme.font_body");
    let options_pt = resolve(&cfg.options.pt, "options.pt");
    let adapter = resolve(&cfg.options.adapter, "options.adapter");
    let option_sources: Vec<PathBuf> = cfg.options.sources.iter().map(|s| resolve(s, "options.sources")).collect();
    let controls_pt = resolve(&cfg.controls.pt, "controls.pt");
    let controls = resolve(&cfg.controls.adapter, "controls.adapter");
    // the release's public key: X||Y of P-256, as tools/update-key.ps1 writes it
    let key = cfg.update.as_ref().map(|u| resolve(&u.key, "update.key"));
    if let Some(k) = &key {
        let n = std::fs::metadata(k).unwrap().len();
        assert!(n == 64, "update.key = {}: {n} bytes, a P-256 public key has 64", k.display());
    }
    let key = key.map_or_else(|| "&[]".to_owned(), |k| format!("include_bytes!({k:?})"));
    let control_sources: Vec<PathBuf> = cfg.controls.sources.iter().map(|s| resolve(s, "controls.sources")).collect();
    let icon = (!cfg.game.icon.is_empty()).then(|| resolve(&cfg.game.icon, "game.icon"));

    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    std::fs::write(out.join("game.toml"), &text).unwrap();
    let embedded = format!(
        "pub const GAME_TOML: &str = include_str!({:?});\n\
         pub const FONT_DISPLAY: &[u8] = include_bytes!({:?});\n\
         pub const FONT_BODY: &[u8] = include_bytes!({:?});\n\
         pub const OPTIONS_PT: &str = include_str!({:?});\n\
         pub const CONTROLS_PT: &str = include_str!({:?});\n\
         pub const UPDATE_KEY: &[u8] = {key};\n",
        out.join("game.toml"),
        display,
        body,
        options_pt,
        controls_pt,
    );
    std::fs::write(out.join("embedded.rs"), embedded).unwrap();

    windows_resources(&cfg.game.name, icon.as_deref(), &out);
    compile_framework_c();
    compile_texture_validator();
    compile_game_options(&adapter, &option_sources);
    compile_game_controls(&controls, &control_sources);
}

/// The exe's icon and the version data Explorer shows (product name,
/// description, version: PSX_LAUNCHER_VERSION, the game's, else the crate's).
fn windows_resources(name: &str, icon: Option<&Path>, out: &Path) {
    println!("cargo:rerun-if-env-changed=PSX_LAUNCHER_VERSION");
    let version = std::env::var("PSX_LAUNCHER_VERSION").ok().filter(|v| !v.is_empty()).unwrap_or_else(|| std::env::var("CARGO_PKG_VERSION").unwrap());
    let mut n = version.split(|c: char| !c.is_ascii_digit()).filter(|s| !s.is_empty()).map(|s| s.parse::<u16>().unwrap_or(0));
    let numbers = format!("{},{},{},0", n.next().unwrap_or(0), n.next().unwrap_or(0), n.next().unwrap_or(0));
    let quoted = |s: &str| s.replace('"', "\"\"");
    let mut rc = String::from("#pragma code_page(65001)\n");
    if let Some(icon) = icon {
        rc += &format!("1 ICON \"{}\"\n", icon.display().to_string().replace('\\', "/"));
    }
    let (name, version) = (quoted(name), quoted(&version));
    rc += &format!(
        "1 VERSIONINFO\nFILEVERSION {numbers}\nPRODUCTVERSION {numbers}\nFILEOS 0x40004\nFILETYPE 0x1\nBEGIN\n BLOCK \"StringFileInfo\"\n BEGIN\n  BLOCK \"040904b0\"\n  BEGIN\n   VALUE \"ProductName\", \"{name}\"\n   VALUE \"FileDescription\", \"{name} Launcher\"\n   VALUE \"FileVersion\", \"{version}\"\n   VALUE \"ProductVersion\", \"{version}\"\n  END\n END\n BLOCK \"VarFileInfo\"\n BEGIN\n  VALUE \"Translation\", 0x409, 1200\n END\nEND\n"
    );
    let path = out.join("launcher.rc");
    std::fs::write(&path, rc).unwrap();
    embed_resource::compile(&path, embed_resource::NONE).manifest_optional().unwrap();
}

/// The game's options table and its launcher_options.h adapter.
fn compile_game_options(adapter: &Path, sources: &[PathBuf]) {
    let c_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("c");
    println!("cargo:rerun-if-changed={}", c_dir.join("launcher_options.h").display());
    let framework = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
    let mut build = cc::Build::new();
    build
        .file(adapter)
        .files(sources)
        .include(&c_dir)
        .include(framework.join("runtime/include"))
        .include(Path::new(sdl3_src::SOURCE_DIR).join("include"))
        .define("PSX_SDL3", None);
    for s in sources {
        build.include(s.parent().unwrap());
        // only a header that exists: a missing one makes Cargo rerun this every build
        let h = s.with_extension("h");
        if h.is_file() {
            println!("cargo:rerun-if-changed={}", h.display());
        }
    }
    build.std("c11").warnings(true).compile("game_options");
}

/// The game's controls model and its launcher_controls.h adapter, built against
/// the framework's headers (the models use psx_keybinds.h and host_keymap.h).
fn compile_game_controls(adapter: &Path, sources: &[PathBuf]) {
    let c_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("c");
    let framework = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
    println!("cargo:rerun-if-changed={}", c_dir.join("launcher_controls.h").display());
    let mut build = cc::Build::new();
    build
        .file(adapter)
        .files(sources)
        .include(&c_dir)
        .include(framework.join("runtime/include"))
        .include(Path::new(sdl3_src::SOURCE_DIR).join("include"))
        .define("PSX_SDL3", None);
    for s in sources {
        build.include(s.parent().unwrap());
        // only a header that exists: a missing one makes Cargo rerun this every build
        let h = s.with_extension("h");
        if h.is_file() {
            println!("cargo:rerun-if-changed={}", h.display());
        }
    }
    build.std("c11").warnings(true).compile("game_controls");
}

/// The framework's texture pack check (texture_pack_install.cpp) with the name
/// parser and image decoders the runtime uses, so the launcher accepts and
/// refuses exactly what the game loads.
fn compile_texture_validator() {
    let framework = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
    let webp = libwebp_source(&framework);
    let mut c = cc::Build::new();
    for dir in ["src/dec", "src/dsp", "src/utils"] {
        let mut files: Vec<PathBuf> = std::fs::read_dir(webp.join(dir))
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|x| x == "c") && !p.file_name().unwrap().to_string_lossy().contains("_enc"))
            .collect();
        files.sort();
        c.files(files);
    }
    // stb_image as the runtime builds it (texture_image_decode.cpp only declares it)
    let stb = Path::new(env!("CARGO_MANIFEST_DIR")).join("c").join("stb_image_impl.c");
    println!("cargo:rerun-if-changed={}", stb.display());
    c.file(stb).include(&webp).include(webp.join("src")).warnings(false).compile("webpdecoder");

    let sources = ["runtime/src/texture_pack_install.cpp", "runtime/src/duckstation_texture_pack.cpp", "runtime/src/texture_image_decode.cpp"];
    for s in sources {
        println!("cargo:rerun-if-changed={}", framework.join(s).display());
    }
    cc::Build::new()
        .cpp(true)
        .std("c++17")
        .files(sources.iter().map(|s| framework.join(s)))
        .include(framework.join("runtime/include"))
        .include(framework.join("runtime/src"))
        .include(framework.join("recompiler/lib/toml11"))
        .include(webp.join("src"))
        .define("NOMINMAX", None)
        .flag_if_supported("/utf-8")
        .flag_if_supported("/EHsc")
        .warnings(false)
        .compile("texture_pack_check");
}

/// libwebp's sources, resolved as cmake/psx_dependency_archive.cmake does:
/// PSX_LIBWEBP_SOURCE_DIR, else the pinned archive (third_party/ or downloaded
/// into OUT_DIR), checked against the SHA256 in third_party/deps.manifest.
fn libwebp_source(framework: &Path) -> PathBuf {
    println!("cargo:rerun-if-env-changed=PSX_LIBWEBP_SOURCE_DIR");
    if let Ok(dir) = std::env::var("PSX_LIBWEBP_SOURCE_DIR") {
        return PathBuf::from(dir);
    }
    let manifest = framework.join("third_party/deps.manifest");
    println!("cargo:rerun-if-changed={}", manifest.display());
    let text = std::fs::read_to_string(&manifest).unwrap();
    let row: Vec<&str> = text
        .lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>())
        .find(|f| f.len() == 4 && f[0] == "psx_libwebp")
        .expect("no psx_libwebp row in third_party/deps.manifest");
    let (file, sha, url) = (row[1], row[2], row[3]);
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("libwebp");
    let done = out.join(sha);
    if done.is_file() {
        return PathBuf::from(std::fs::read_to_string(&done).unwrap());
    }
    std::fs::create_dir_all(&out).unwrap();
    let vendored = framework.join("third_party").join(file);
    let archive = if vendored.is_file() { vendored } else { out.join(file) };
    let windows = PathBuf::from(std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into())).join("System32");
    if !archive.is_file() {
        let ok = std::process::Command::new(windows.join("curl.exe")).args(["-fsSL", "-o"]).arg(&archive).arg(url).status().is_ok_and(|s| s.success());
        assert!(ok, "could not download {url}; set PSX_LIBWEBP_SOURCE_DIR or put {file} in third_party/");
    }
    use sha2::Digest;
    let got = format!("{:x}", sha2::Sha256::digest(std::fs::read(&archive).unwrap()));
    if got != sha {
        let _ = std::fs::remove_file(out.join(file));
        panic!("{} has SHA256 {got}, the pin is {sha}", archive.display());
    }
    let src = out.join("src");
    let _ = std::fs::remove_dir_all(&src);
    std::fs::create_dir_all(&src).unwrap();
    let ok = std::process::Command::new(windows.join("tar.exe")).arg("-xzf").arg(&archive).arg("-C").arg(&src).status().is_ok_and(|s| s.success());
    assert!(ok, "could not unpack {}", archive.display());
    // the archive holds one folder, libwebp-<commit>
    let top = std::fs::read_dir(&src).unwrap().next().unwrap().unwrap().path();
    std::fs::write(&done, top.to_string_lossy().as_bytes()).unwrap();
    top
}

fn compile_framework_c() {
    let framework = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
    // quality_*: the graphics card's class, for a game's suggested profile
    let sources = ["runtime/src/psx_keybinds.c", "runtime/src/host_keymap.c", "runtime/src/quality_tier.c", "runtime/src/quality_probe.c"];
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
    // host_keymap.c binds Rewind (F8) only in a game built with the framework's
    // rewind, as runtime.cmake has it by default: PSX_LAUNCHER_REWIND=0 for one without
    println!("cargo:rerun-if-env-changed=PSX_LAUNCHER_REWIND");
    if std::env::var("PSX_LAUNCHER_REWIND").map_or(true, |v| v != "0") {
        build.define("PSX_HAS_RBENGINE_SNAP", "1");
    }
    build.compile("psxrecomp_framework_c");
}
