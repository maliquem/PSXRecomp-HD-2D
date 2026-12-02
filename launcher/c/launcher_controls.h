/* launcher_controls.h - what the launcher's Controls window asks of a game.
 * Each game implements it in a small controls.c next to its launcher.toml, on
 * top of its own controls model (src/shared/<game>_controls_model.c), so the
 * launcher has no list of rows of its own. The framework's files are the
 * launcher's: it loads keybinds.ini and config.ini [KeyMap] (psx_keybinds.c,
 * host_keymap.c, built in) before lc_load and saves them when a call says
 * LC_KEYS changed; it reads and writes input.ini's face lines itself. Plain C;
 * the state is held by the adapter, used from the launcher's UI thread only.
 * Text is English; the launcher translates it by the same English text. */
#pragma once

#ifdef __cplusplus
extern "C" {
#endif

/* Row kinds. */
enum {
    LC_HEAD,     /* a section title (its label) */
    LC_CHOICE,   /* left/right step through lc_row_values */
    LC_FIXED,    /* shown, no choice: lc_row_value(t, r, 0) is what it does */
    LC_KEY,      /* a key: lc_key_* */
    LC_FACE,     /* a face button's job: a choice that swaps with the button that had the new one */
};

/* What a change touched, so the launcher saves it. */
enum {
    LC_FACES = 1,   /* input.ini's face lines (lc_face_place) */
    LC_KEYS = 2,    /* the framework's keybinds.ini and config.ini [KeyMap] */
    LC_OWN = 4,     /* the game's own files (lc_save) */
};

int lc_tab_count(void);
const char *lc_tab_key(int tab);    /* a stable name: "pad", "keys", "mouse" */
const char *lc_tab_name(int tab);

int lc_row_count(int tab);
int lc_row_kind(int tab, int r);
/* The label in words (may follow the values: "L2 + Up"); valid until the next
 * lc_row_label call. */
const char *lc_row_label(int tab, int r);
const char *lc_row_help(int tab, int r);   /* '\n' may split it */
int lc_row_values(int tab, int r);          /* LC_CHOICE, LC_FACE */
const char *lc_row_value(int tab, int r, int v);
int lc_row_get(int tab, int r);
int lc_row_set(int tab, int r, int v);     /* clamped; returns LC_* */
const char *lc_row_off(int tab, int r);     /* why the row does nothing now, or NULL */
/* A note under the tab's help, lines split by '\n' ("Not on a shortcut: Item,
 * Run"), or NULL. */
const char *lc_tab_note(int tab);

/* Keys: an SDL scancode (0 none) and Ctrl/Alt/Shift (SDL_KMOD_* bits). */
int lc_key_get(int tab, int r, int *mods);
int lc_key_set(int tab, int r, int scancode, int mods);   /* returns LC_* */
int lc_key_mods(int tab, int r);            /* 1: Ctrl/Alt/Shift held with the key count */
/* 1 when setting r's key takes it off other by itself (two of the
 * framework's pad keys): the choice is Move, not Use for both. */
int lc_key_takes(int tab, int r, int other);

/* The tab back to the game's defaults; returns LC_*. */
int lc_tab_defaults(int tab);

/* The game's button pictures (its Icons row), which the launcher's own hints
 * follow too. AUTO: the controller in use. */
enum { LC_ICONS_AUTO, LC_ICONS_PLAYSTATION, LC_ICONS_XBOX, LC_ICONS_NINTENDO, LC_ICONS_KEYBOARD };
int lc_icons(void);            /* LC_ICONS_*; AUTO when the game has no such choice */
int lc_icons_row(int tab);     /* the Icons row of tab, or -1 */

/* The game's own files, in the current directory (the launcher makes it the
 * game folder around these calls), read after the framework's files and
 * lc_faces_from_sources. lc_load returns the LC_* a migration changed (saved
 * with the next change, as the game would), 0 when nothing did. lc_save
 * writes the files changed since lc_load. */
int lc_load(void);
int lc_save(void);   /* 1 written (or nothing to write) */

/* The face buttons, for games with LC_FACE rows. src[f]: input.ini's sources
 * of cross, circle, triangle, square ("a", "x,leftshoulder"; NULL none).
 * lc_face_place(f): the SDL gamepad button ("a" "b" "y" "x") that sends PSX
 * button f now. */
void lc_faces_from_sources(const char *const src[4]);
const char *lc_face_place(int f);
/* A controller button pressed for LC_FACE row r (launcher.toml
 * features.pad_capture): button, input.ini's name of a face button ("a" "b"
 * "x" "y"), takes the row's job, and the row's button the job it had (the
 * game's swap). Returns LC_FACES; 0 when button is not one of the four. */
int lc_face_press(int tab, int r, const char *button);

#ifdef __cplusplus
}
#endif
