/* controls.c - Savage Arms 2's Controls for the launcher (launcher_controls.h),
 * on top of the game's model (src/shared/wa2_controls_model.c) and its file,
 * wa2_controls.txt; the rows follow the game's Controls page (wa2_controls.c).
 * The nine actions are the game's own Button Config, in its RAM and saves: the
 * launcher only names them, and has no rows for their keys either. */
#include "launcher_controls.h"
#include "wa2_controls_model.h"
#include "host_keymap.h"
#include "psx_keybinds.h"

#include <stdio.h>
#include <string.h>

#define N(a) ((int)(sizeof a / sizeof a[0]))

static Wa2Controls s_c;
static int s_dirty;

enum { R_HEAD, R_ACTION, R_STICK_L, R_STICK_TURN, R_STICK_UP, R_STICK_DOWN, R_TURBO, R_ICONS, R_MOD, R_SLOT,
       R_KEY_PSX, R_KEY_HOST, R_KEY_OWN };
typedef struct { int kind, arg; const char *label, *help; } Row;
static const Row k_pad_rows[] = {
    {R_HEAD, 0, "Sticks", NULL},
    {R_STICK_L, 0, "Left stick moves", "The left stick walks and moves the\ncursor, as the D-pad."},
    {R_STICK_TURN, 0, "Right stick turns", "Right stick left and right turn the\ncamera in the field."},
    {R_STICK_UP, 0, "Right stick up", "What pushing the right stick up does."},
    {R_STICK_DOWN, 0, "Right stick down", "What pushing the right stick down does."},
    {R_TURBO, 0, "Turbo", "Hold R2 to fast forward."},
    {R_ICONS, 0, "Icons", "The button pictures in the game.\nAuto follows the device last used."},
    {R_HEAD, 1, NULL, NULL},   /* "Shortcuts: <button> held +" */
    {R_MOD, 0, "Shortcut button", "The button you hold for the shortcuts.\nOff: no shortcuts."},
    {R_SLOT, WA2_SL_SQUARE, NULL, NULL}, {R_SLOT, WA2_SL_TRIANGLE, NULL, NULL},
    {R_SLOT, WA2_SL_CIRCLE, NULL, NULL}, {R_SLOT, WA2_SL_CROSS, NULL, NULL},
    {R_SLOT, WA2_SL_UP, NULL, NULL}, {R_SLOT, WA2_SL_RIGHT, NULL, NULL},
    {R_SLOT, WA2_SL_DOWN, NULL, NULL}, {R_SLOT, WA2_SL_LEFT, NULL, NULL},
    {R_HEAD, 2, "The game's buttons", NULL},
    {R_ACTION, 0, NULL, NULL}, {R_ACTION, 1, NULL, NULL}, {R_ACTION, 2, NULL, NULL},
    {R_ACTION, 3, NULL, NULL}, {R_ACTION, 4, NULL, NULL}, {R_ACTION, 5, NULL, NULL},
    {R_ACTION, 6, NULL, NULL}, {R_ACTION, 7, NULL, NULL}, {R_ACTION, 8, NULL, NULL},
};
static const Row k_key_rows[] = {
    {R_KEY_PSX, PSX_KB_UP, "Up", NULL}, {R_KEY_PSX, PSX_KB_DOWN, "Down", NULL},
    {R_KEY_PSX, PSX_KB_LEFT, "Left", NULL}, {R_KEY_PSX, PSX_KB_RIGHT, "Right", NULL},
    {R_KEY_HOST, HOST_KEYMAP_SAVE_STATE_MENU, "Save states", NULL},
    {R_KEY_OWN, WA2_K_QSAVE, "Quick save", "Saves to the empty slot or the oldest."},
    {R_KEY_OWN, WA2_K_QLOAD, "Quick load", "Loads the newest slot."},
    {R_KEY_HOST, HOST_KEYMAP_TURBO, "Turbo (hold)", NULL},
    {R_KEY_HOST, HOST_KEYMAP_TURBO_TOGGLE, "Turbo lock", NULL},
    {R_KEY_HOST, HOST_KEYMAP_REWIND, "Rewind", NULL},
    {R_KEY_OWN, WA2_K_GRAPHICS, "Graphics", "Opens the Graphics page."},
    {R_KEY_OWN, WA2_K_CONTROLS, "Controls", "Opens the Controls page."},
    {R_KEY_OWN, WA2_K_CRT, "CRT filter", "The next CRT filter."},
    {R_KEY_OWN, WA2_K_DOWNSAMPLE, "Downsample", "The next Downsample."},
    {R_KEY_OWN, WA2_K_SCREENSHOT, "Screenshot", "The picture as a PNG in the\nscreenshot folder."},
    {R_KEY_HOST, HOST_KEYMAP_FULLSCREEN, "Fullscreen", NULL},
    {R_KEY_HOST, HOST_KEYMAP_DISPLAY_PERF, "FPS meter", NULL},
    {R_KEY_HOST, HOST_KEYMAP_BUG_REPORT, "Bug report", NULL},
};
enum { TAB_PAD, TAB_KEYS, TABS };

static const Row *row(int tab, int r) {
    if (tab == TAB_PAD) return r >= 0 && r < N(k_pad_rows) ? &k_pad_rows[r] : NULL;
    if (tab == TAB_KEYS) return r >= 0 && r < N(k_key_rows) ? &k_key_rows[r] : NULL;
    return NULL;
}
static int is_key(const Row *w) { return w && (w->kind == R_KEY_PSX || w->kind == R_KEY_HOST || w->kind == R_KEY_OWN); }

int lc_tab_count(void) { return TABS; }
const char *lc_tab_key(int tab) { return tab == TAB_PAD ? "pad" : tab == TAB_KEYS ? "keys" : ""; }
const char *lc_tab_name(int tab) { return tab == TAB_PAD ? "Controller" : tab == TAB_KEYS ? "Keyboard" : ""; }
int lc_row_count(int tab) { return tab == TAB_PAD ? N(k_pad_rows) : tab == TAB_KEYS ? N(k_key_rows) : 0; }

int lc_row_kind(int tab, int r) {
    const Row *w = row(tab, r);
    if (!w || w->kind == R_HEAD) return LC_HEAD;
    if (w->kind == R_ACTION || w->kind == R_TURBO) return LC_FIXED;
    return is_key(w) ? LC_KEY : LC_CHOICE;
}

static const char *mod_or_shortcut(void) { return s_c.mod ? wa2_mod_name[s_c.mod] : "Shortcut"; }

const char *lc_row_label(int tab, int r) {
    static char s[64];
    const Row *w = row(tab, r);
    if (!w) return "";
    if (w->kind == R_HEAD && w->arg == 1) snprintf(s, sizeof s, "Shortcuts: %s held +", mod_or_shortcut());
    else if (w->kind == R_SLOT) snprintf(s, sizeof s, "%s + %s", mod_or_shortcut(), wa2_slot_button[w->arg]);
    else if (w->kind == R_ACTION) snprintf(s, sizeof s, "%s", wa2_act_label[w->arg]);
    else snprintf(s, sizeof s, "%s", w->label ? w->label : "");
    return s;
}

const char *lc_row_help(int tab, int r) {
    static char s[96];
    const Row *w = row(tab, r);
    if (!w || w->kind == R_HEAD) return "";
    if (w->help) return w->help;
    if (w->kind == R_ACTION) return "The game's own Button Config, kept\nwith your save: set it in the game.";
    if (w->kind == R_SLOT) {
        snprintf(s, sizeof s, "What %s + %s does.", mod_or_shortcut(), wa2_slot_button[w->arg]);
        return s;
    }
    return "Confirm, then press the new key.";
}

int lc_row_values(int tab, int r) {
    const Row *w = row(tab, r);
    switch (w ? w->kind : R_HEAD) {
    case R_STICK_L: case R_STICK_TURN: return 2;
    case R_STICK_UP: case R_STICK_DOWN: return WA2_STICK_COUNT;
    case R_ICONS: return WA2_ICONS_COUNT;
    case R_MOD: return WA2_MOD_COUNT;
    case R_SLOT: return WA2_A_COUNT;
    default: return 0;
    }
}

const char *lc_row_value(int tab, int r, int v) {
    static const char *const k_off_on[2] = {"Off", "On"};
    const Row *w = row(tab, r);
    const int n = lc_row_values(tab, r);
    if (!w || (n > 0 && (v < 0 || v >= n))) return "";
    switch (w->kind) {
    case R_ACTION: return "In the game";
    case R_TURBO: return "R2 held";
    case R_STICK_L: case R_STICK_TURN: return k_off_on[v];
    case R_STICK_UP: case R_STICK_DOWN: return wa2_stick_name[v];
    case R_ICONS: return wa2_icons_name[v];
    case R_MOD: return wa2_mod_name[v];
    case R_SLOT: return wa2_act_name[v];
    default: return "";
    }
}

int lc_row_get(int tab, int r) {
    const Row *w = row(tab, r);
    switch (w ? w->kind : R_HEAD) {
    case R_STICK_L: return s_c.left_stick;
    case R_STICK_TURN: return s_c.right_turn;
    case R_STICK_UP: return s_c.stick_up;
    case R_STICK_DOWN: return s_c.stick_down;
    case R_ICONS: return s_c.icons;
    case R_MOD: return s_c.mod;
    case R_SLOT: return s_c.slot[w->arg];
    default: return 0;
    }
}

int lc_row_set(int tab, int r, int v) {
    const Row *w = row(tab, r);
    const int n = lc_row_values(tab, r);
    if (!w || n <= 0) return 0;
    v = v < 0 ? 0 : v >= n ? n - 1 : v;
    switch (w->kind) {
    case R_STICK_L: s_c.left_stick = v; break;
    case R_STICK_TURN: s_c.right_turn = v; break;
    case R_STICK_UP: s_c.stick_up = v; break;
    case R_STICK_DOWN: s_c.stick_down = v; break;
    case R_ICONS: s_c.icons = v; break;
    case R_MOD: s_c.mod = v; break;
    case R_SLOT: s_c.slot[w->arg] = (uint8_t)v; break;
    default: return 0;
    }
    s_dirty = 1;
    return LC_OWN;
}

const char *lc_row_off(int tab, int r) {
    const Row *w = row(tab, r);
    return w && w->kind == R_SLOT && !s_c.mod ? "Pick a shortcut button first" : NULL;
}

/* ---- keys ------------------------------------------------------------------------- */
int lc_key_get(int tab, int r, int *mods) {
    const Row *w = row(tab, r);
    *mods = 0;
    switch (w ? w->kind : R_HEAD) {
    case R_KEY_PSX: return (int)psx_keybinds_get_button(1, w->arg);
    case R_KEY_HOST: return host_keymap_get((HostKeymapAction)w->arg, mods);
    case R_KEY_OWN: return s_c.key[w->arg];
    default: return 0;
    }
}
int lc_key_set(int tab, int r, int scancode, int mods) {
    const Row *w = row(tab, r);
    switch (w ? w->kind : R_HEAD) {
    case R_KEY_PSX: psx_keybinds_set_button(1, w->arg, (SDL_Scancode)scancode); return LC_KEYS;
    case R_KEY_HOST: host_keymap_set((HostKeymapAction)w->arg, scancode, mods); return LC_KEYS;
    case R_KEY_OWN: s_c.key[w->arg] = scancode; s_dirty = 1; return LC_OWN;
    default: return 0;
    }
}
int lc_key_mods(int tab, int r) {
    const Row *w = row(tab, r);
    return w && w->kind == R_KEY_HOST;
}
int lc_key_takes(int tab, int r, int other) {
    const Row *a = row(tab, r), *b = row(tab, other);
    return a && b && a->kind == R_KEY_PSX && b->kind == R_KEY_PSX;
}

/* ---- defaults and files ------------------------------------------------------------ */
/* The hotkeys as this game lays them out (wa2_controls.c's host_keys_defaults). */
static void host_keys_defaults(void) {
    host_keymap_set(HOST_KEYMAP_SAVE_STATE_MENU, SDL_SCANCODE_F3, 0);
    host_keymap_set(HOST_KEYMAP_FULLSCREEN, SDL_SCANCODE_F11, 0);
    host_keymap_add(HOST_KEYMAP_FULLSCREEN, SDL_SCANCODE_RETURN, KMOD_ALT);
    host_keymap_set(HOST_KEYMAP_DISPLAY_PERF, SDL_SCANCODE_F12, 0);
    host_keymap_set(HOST_KEYMAP_PERF_RECORD, SDL_SCANCODE_F12, KMOD_SHIFT);
    host_keymap_set(HOST_KEYMAP_SCANLINES, 0, 0);   /* the CRT filter has F6 */
}

/* WA2_ICONS_* run as LC_ICONS_* */
int lc_icons(void) { return s_c.icons; }
int lc_icons_row(int tab) {
    for (int r = 0; row(tab, r); r++)
        if (row(tab, r)->kind == R_ICONS) return r;
    return -1;
}

int lc_tab_defaults(int tab) {
    if (tab == TAB_PAD) {
        wa2_controls_defaults(&s_c, 1, 0);
        s_dirty = 1;
        return LC_OWN;
    }
    if (tab == TAB_KEYS) {   /* as the game's keys_defaults */
        psx_keybinds_reset_player(1);
        host_keymap_reset_defaults();
        host_keys_defaults();
        wa2_controls_defaults(&s_c, 0, 1);
        s_dirty = 1;
        return LC_KEYS | LC_OWN;
    }
    return 0;
}

/* The game moves an older file on at its first frame (wa2_controls.c's
 * first_vblank); a file the launcher writes is the new version, so the
 * launcher makes the same moves first. */
int lc_load(void) {
    s_dirty = 0;
    const int version = wa2_controls_read(WA2_CONTROLS_FILE, &s_c);
    if (version >= WA2_CONTROLS_VERSION) return 0;
    if (version >= 0 && psx_keybinds_get_button(1, PSX_KB_CIRCLE) == SDL_SCANCODE_X &&
        psx_keybinds_get_button(1, PSX_KB_CROSS) == SDL_SCANCODE_S) {
        psx_keybinds_set_button(1, PSX_KB_CIRCLE, SDL_SCANCODE_S);
        psx_keybinds_set_button(1, PSX_KB_CROSS, SDL_SCANCODE_X);
    }
    if (version < 1) host_keys_defaults();
    s_dirty = 1;
    return LC_KEYS | LC_OWN;
}

int lc_save(void) {
    if (!s_dirty) return 1;
    if (wa2_controls_write(WA2_CONTROLS_FILE, &s_c) != 1) return 0;
    s_dirty = 0;
    return 1;
}

void lc_faces_from_sources(const char *const src[4]) { (void)src; }
const char *lc_face_place(int f) { (void)f; return ""; }
const char *lc_tab_note(int tab) { (void)tab; return NULL; }
int lc_face_press(int tab, int r, const char *button) { (void)tab; (void)r; (void)button; return 0; }   /* no pad capture */
