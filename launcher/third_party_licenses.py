"""The licence texts of everything built into the launcher exe, in one file.

    python -I third_party_licenses.py --config <launcher.toml> --target-dir <cargo target dir> --out <file>

Run by psxrecomp_add_launcher after cargo builds the exe. Parts: the Rust crates
the exe links (cargo metadata; each crate's LICENSE/COPYING/NOTICE files, SDL3's
inside sdl3-src), libwebp (as build.rs unpacked it), stb_image, toml11 and the
game's fonts (the licence files next to them).
"""
import argparse
import json
import os
import pathlib
import subprocess
import sys
import tomllib

HERE = pathlib.Path(__file__).resolve().parent
FRAMEWORK = HERE.parent
MIT = """Permission is hereby granted, free of charge, to any person obtaining a copy of this software and
associated documentation files (the "Software"), to deal in the Software without restriction, including
without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the
following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial
portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT
LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO
EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER
IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE
USE OR OTHER DEALINGS IN THE SOFTWARE."""
LICENCE_NAMES = ("LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE", "COPYRIGHT", "OFL", "PATENTS")


def licence_files(folder: pathlib.Path) -> list[pathlib.Path]:
    # a few bytes are a symlink kept as text (plotters' LICENSE is "../LICENSE"), not a licence
    return sorted(p for p in folder.iterdir()
                  if p.is_file() and p.name.upper().startswith(LICENCE_NAMES) and p.stat().st_size >= 64)


def section(title: str, files: list[pathlib.Path], fallback: str = "") -> str:
    body = "\n\n".join(f.read_text(encoding="utf-8", errors="replace").strip() for f in files) or fallback
    return f"{'=' * 78}\n{title}\n{'=' * 78}\n\n{body}\n\n"


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--config", required=True, type=pathlib.Path)
    parser.add_argument("--target-dir", required=True, type=pathlib.Path)
    parser.add_argument("--out", required=True, type=pathlib.Path)
    parser.add_argument("--cargo", default="cargo")
    args = parser.parse_args()

    meta = json.loads(subprocess.run(
        [args.cargo, "metadata", "--format-version", "1", "--locked", "--filter-platform", "x86_64-pc-windows-msvc",
         "--manifest-path", str(HERE / "Cargo.toml")],
        check=True, capture_output=True, encoding="utf-8").stdout)
    # only what the exe links: the resolve graph from the launcher, normal dependencies, and the
    # *-src build dependencies (C sources built and linked in, as SDL3's sdl3-src)
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    packages = {p["id"]: p for p in meta["packages"]}
    linked, todo = set(), [meta["resolve"]["root"]]
    while todo:
        node = nodes[todo.pop()]
        for dep in node["deps"]:
            links = any(k["kind"] is None for k in dep["dep_kinds"]) or packages[dep["pkg"]]["name"].endswith("-src")
            if links and dep["pkg"] not in linked:
                linked.add(dep["pkg"])
                todo.append(dep["pkg"])

    out = ["Third-party parts of the launcher exe, and their licences.\n\n"]
    # one copy of each text, under every crate that ships it
    groups: dict[str, list[str]] = {}
    for pkg in sorted((packages[i] for i in linked), key=lambda p: (p["name"], p["version"])):
        folder = pathlib.Path(pkg["manifest_path"]).parent
        files = licence_files(folder)
        if pkg.get("license_file") and (folder / pkg["license_file"]).stat().st_size >= 64:
            files = sorted(set(files) | {folder / pkg["license_file"]})
        body = "\n\n".join(f.read_text(encoding="utf-8", errors="replace").strip() for f in files) or (
            f"Licence: {pkg.get('license')} (the crate ships no licence file; the standard texts are at the end)\n"
            f"Copyright: {', '.join(pkg.get('authors') or ['its authors'])}")
        groups.setdefault(body, []).append(f"{pkg['name']} {pkg['version']} ({pkg.get('license') or 'see text'})")
    short = [names[0] for body, names in groups.items() if len(body) < 64]
    if short:
        sys.exit(f"licence text too short to be one: {short}")
    for body, names in groups.items():
        out.append(f"{'=' * 78}\n{chr(10).join(names)}\n{'=' * 78}\n\n{body}\n\n")

    # where build.rs unpacked it (PSX_LIBWEBP_SOURCE_DIR when the build was given one); the newest build
    webp = [pathlib.Path(os.environ["PSX_LIBWEBP_SOURCE_DIR"])] if os.environ.get("PSX_LIBWEBP_SOURCE_DIR") else \
        sorted([*args.target_dir.glob("release/build/psxrecomp-launcher-*/out/libwebp/src/libwebp-*"),
                *args.target_dir.glob("*/release/build/psxrecomp-launcher-*/out/libwebp/src/libwebp-*")],
               key=lambda p: p.stat().st_mtime)
    if not webp:
        sys.exit(f"libwebp is not unpacked under {args.target_dir}: build the launcher first")
    out.append(section("libwebp (decoder)", licence_files(webp[-1])))
    stb = (FRAMEWORK / "runtime/third_party/stb_image.h").read_text(encoding="utf-8")
    start = stb.index("This software is available under 2 licenses")
    out.append(section("stb_image", [], stb[start:stb.index("*/", start)].strip()))
    out.append(section("toml11", licence_files(FRAMEWORK / "recompiler/lib/toml11")))

    config = tomllib.loads(args.config.read_text(encoding="utf-8"))
    theme = config.get("theme", {})
    fonts = {(args.config.parent / theme[k]).resolve().parent for k in ("font_display", "font_body") if theme.get(k)}
    for folder in sorted(fonts):
        out.append(section(f"Fonts ({folder.name})", [f for f in licence_files(folder) if f.suffix == ".txt"]))

    out.append(section("Standard text: MIT", [], MIT))
    apache = [b for b in groups if b.startswith("Apache License") and "Version 2.0" in b[:200]]
    out.append(section("Standard text: Apache-2.0", [], min(apache, key=len) if apache else "https://www.apache.org/licenses/LICENSE-2.0"))

    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text("".join(out), encoding="utf-8", newline="\n")
    print(f"{len(linked)} crates -> {args.out}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
