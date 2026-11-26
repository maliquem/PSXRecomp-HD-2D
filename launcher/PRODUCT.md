# Product

<!-- impeccable:product-schema 1 -->

Scope: the shared game launcher of the psxrecomp PS1 recomps (this folder),
not the framework or the in-game menu (recomp-ui, ImGui), which stay as they are.

## Platform

web

(The real product is a native Windows desktop app in Rust + GPUI. The mockups are
HTML; the design follows the GPUI Kit Design Guides, not web conventions.)

## Stack

Rust + GPUI (gpui-kit). Decided by the owner on 2026-11-26. Mockups: static HTML/CSS.

## Users

Players of each recomp on Windows: they own the PS1 disc, are not developers, and
use the launcher a few times (install, settings, update) and then mostly to press
Play. Many reach it through a Steam shortcut, often from the couch, Big Picture or
a Steam Deck–like setup, holding a controller.

## Product Purpose

Turn the player's own disc into a native PC game and start it. The launcher
installs from the disc (it runs the hidden Python kit that compiles on the
player's PC), keeps the tools up to date without touching saves, holds the
settings and keys in the files the game reads, shows the manual, and opens the
game. Success: the player goes from disc to playing without reading anything
technical, and comes back only to press Play.

## Positioning

One code base, same behaviour and same screens, from which each psxrecomp PS1
title builds and ships its own launcher exe with its own identity (Wyrmbreath IV,
Savage Arms 2, Vanguard Sortie II, more later): name, icon, colours, fonts and
art come from the game. No launcher picks between games. It ships no game code:
the game is built from the player's disc on their own machine.

## Operating Context

- Windows desktop window (today 1280×800 at display scale), also a Steam
  non-Steam-game shortcut, opened with a controller as often as with a mouse.
- Install runs `kit\python\python.exe kit\kit_build.py --cue <cue> --game-dir <dir>`
  hidden, progress read from `build\progress.txt`; minutes long.
- Update: GitHub releases of the game's repo, ECDSA P-256 signed, relaunch with
  `--updated`; never touches saves.
- Settings live in `config.ini` / `keybinds.ini` (format owned by the framework),
  `settings.toml`, the launcher's own ini and `retroachievements.ini`.
- Tests drive it by command line: `--play --install --game-dir --steam-root
  --uninstall --update-api --cloud-home --selftest --shot --keys --state
  --dry-run --allow-writes`.

## Capabilities and Constraints

- Screens: Play (home), Install from disc (wizard), Settings, Controls, Update,
  Manual, Hacks (only Wyrmbreath IV), Achievements (RetroAchievements), Saves &
  backup, Steam shortcut, Account, Uninstall.
- Per-game differences: discs (one for BoF4, two for WA2), language step (WA2
  Japanese text), hacks (BoF4), RA game id, update repo and key, exe name,
  registry key, user folder.
- Whole launcher navigable by controller and by mouse; focus always visible
  (owner, 2026-11-26).
- UI in English and Portuguese, chosen from the system language (owner,
  2026-11-26); the manual already has en and pt.
- No game code or game art in the public package: art comes from local
  launcher_art or SteamGridDB, chosen by the player.

## Brand Commitments

- Public names: Wyrmbreath IV (Breath of Fire IV), Savage Arms 2 (Wild Arms 2),
  Vanguard Sortie II (Front Mission 2). Official titles are not the brand.
- Each game keeps its own colours and theme as the base (owner, 2026-11-26).
- Pixel fonts already shipped (OFL): DotGothic16, Pixelify Sans.
- Ko-fi link of the author in the footer.

## Evidence on Hand

- Old launchers: `K:\src\BreathOfFire4Recomp\launcher`, `K:\src\WildArms2Recomp\launcher`.
- Wyrmbreath IV art: `launcher_art\background.png`, `logo.png` (local, not shipped).
- No launcher art yet for Savage Arms 2 or Vanguard Sortie II; mockups use
  captures of the recomp running, marked as stand-ins.

## Product Principles

1. Play is one press away once installed; everything else is secondary.
2. Never risk the player's saves; say plainly what an action touches.
3. Plain words, no build jargon: the kit, overlays and hashes stay invisible.
4. Same structure for every game; the game owns the colour, art and voice.
5. Works the same with a controller and with a mouse.

## Accessibility & Inclusion

Controller-only navigation with a visible focus ring; text ≥4.5:1 on its ground;
readable at TV distance (no body text under 15 px at 1280×800).
