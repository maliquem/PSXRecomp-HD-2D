/* controls.c - Vanguard Sortie II's Controls for the launcher (launcher_controls.h),
 * on top of the game's model (src/shared/fm2_controls_model.c) and its file,
 * fm2_controls.txt; the rows follow the game's Controls page (fm2_controls.c),
 * less the keys held for what comes later (they do nothing yet). */
#include "launcher_controls.h"
#include "fm2_controls_model.h"
#include "host_keymap.h"
#include "psx_keybinds.h"

#include <stdio.h>
#include <string.h>

#define N(a) ((int)(sizeof a / sizeof a[0]))

static Fm2Controls s_c;
static int s_fn[FM2_PH_COUNT];   /* the PSX button each face place sends */
static int s_dirty;

enum { R_HEAD, R_FACE, R_MOD, R_SLOT, R_FIXED, R_KEY_PSX, R_KEY_HOST, R_KEY_OWN };
typedef struct { int kind, arg; const char *label; } Row;
static const char *const k_fixed[] = {"Turbo (held)", "L2 / R2", "L1 / R1"};
static const char *const k_fixed_help[] = {"Held: the game runs fast.", "The game's L2 and R2.",
                                           "The same as L1 and R1."};
static const Row k_pad_rows[] = {
    {R_HEAD, 0, "Buttons"},
    {R_FACE, FM2_PH_SOUTH, "Cross button"}, {R_FACE, FM2_PH_EAST, "Circle button"},
    {R_FACE, FM2_PH_NORTH, "Triangle button"}, {R_FACE, FM2_PH_WEST, "Square button"},
    {R_FIXED, 0, "R2 button"}, {R_FIXED, 1, "Right stick Up/Down"}, {R_FIXED, 2, "Right stick Left/Right"},
    {R_HEAD, 1, NULL},   /* "Shortcuts: <button> held +" */
    {R_MOD, 0, "Shortcut button"},
    {R_SLOT, FM2_SL_SQUARE, 0}, {R_SLOT, FM2_SL_TRIANGLE, 0}, {R_SLOT, FM2_SL_CIRCLE, 0},
    {R_SLOT, FM2_SL_CROSS, 0}, {R_SLOT, FM2_SL_UP, 0}, {R_SLOT, FM2_SL_RIGHT, 0}, {R_SLOT, FM2_SL_DOWN, 0},
    {R_SLOT, FM2_SL_LEFT, 0},
};
static const Row k_key_rows[] = {
    {R_KEY_PSX, PSX_KB_UP, "Up"}, {R_KEY_PSX, PSX_KB_DOWN, "Down"}, {R_KEY_PSX, PSX_KB_LEFT, "Left"},
    {R_KEY_PSX, PSX_KB_RIGHT, "Right"}, {R_KEY_PSX, PSX_KB_CIRCLE, "Circle (Confirm)"},
    {R_KEY_PSX, PSX_KB_CROSS, "Cross (Cancel)"}, {R_KEY_PSX, PSX_KB_TRIANGLE, "Triangle"},
    {R_KEY_PSX, PSX_KB_SQUARE, "Square"}, {R_KEY_PSX, PSX_KB_L1, "L1"}, {R_KEY_PSX, PSX_KB_R1, "R1"},
    {R_KEY_PSX, PSX_KB_L2, "L2"}, {R_KEY_PSX, PSX_KB_R2, "R2"}, {R_KEY_PSX, PSX_KB_START, "START"},
    {R_KEY_PSX, PSX_KB_SELECT, "SELECT"},
    {R_KEY_HOST, HOST_KEYMAP_SAVE_STATE_MENU, "Save States"}, {R_KEY_OWN, FM2_K_QSAVE, "Quick Save"},
    {R_KEY_OWN, FM2_K_QLOAD, "Quick Load"}, {R_KEY_HOST, HOST_KEYMAP_TURBO, "Turbo (held)"},
    {R_KEY_HOST, HOST_KEYMAP_TURBO_TOGGLE, "Turbo Lock"}, {R_KEY_OWN, FM2_K_CHEATS, "Turbo Page"},
    {R_KEY_HOST, HOST_KEYMAP_REWIND, "Rewind"},
    {R_KEY_OWN, FM2_K_GRAPHICS, "Graphics"}, {R_KEY_OWN, FM2_K_DISPLAY, "Display"},
    {R_KEY_OWN, FM2_K_CONTROLS, "Controls"}, {R_KEY_OWN, FM2_K_CRT, "CRT Filter"},
    {R_KEY_OWN, FM2_K_DOWNSAMPLE, "Downsample"}, {R_KEY_OWN, FM2_K_SCREENSHOT, "Screenshot"},
    {R_KEY_HOST, HOST_KEYMAP_FULLSCREEN, "Fullscreen"}, {R_KEY_HOST, HOST_KEYMAP_DISPLAY_PERF, "FPS Readout"},
    {R_KEY_HOST, HOST_KEYMAP_BUG_REPORT, "Bug Report"},
};
enum { TAB_PAD, TAB_KEYS, TABS };

static const Row *row(int tab, int r) {
    if (tab == TAB_PAD) return r >= 0 && r < N(k_pad_rows) ? &k_pad_rows[r] : NULL;
    if (tab == TAB_KEYS) return r >= 0 && r < N(k_key_rows) ? &k_key_rows[r] : NULL;
    return NULL;
}
static int is_key(const Row *w) { return w && (w->kind == R_KEY_PSX || w->kind == R_KEY_HOST || w->kind == R_KEY_OWN); }
static const char *mod_or_shortcut(void) { return s_c.mod ? fm2_mod_name[s_c.mod] : "Shortcut"; }

int lc_tab_count(void) { return TABS; }
const char *lc_tab_key(int tab) { return tab == TAB_PAD ? "pad" : tab == TAB_KEYS ? "keys" : ""; }
const char *lc_tab_name(int tab) { return tab == TAB_PAD ? "Controller" : tab == TAB_KEYS ? "Keyboard" : ""; }
int lc_row_count(int tab) { return tab == TAB_PAD ? N(k_pad_rows) : tab == TAB_KEYS ? N(k_key_rows) : 0; }

int lc_row_kind(int tab, int r) {
    const Row *w = row(tab, r);
    if (!w || w->kind == R_HEAD) return LC_HEAD;
    if (w->kind == R_FACE) return LC_FACE;
    if (w->kind == R_FIXED) return LC_FIXED;
    return is_key(w) ? LC_KEY : LC_CHOICE;
}

const char *lc_row_label(int tab, int r) {
    static char s[64];
    const Row *w = row(tab, r);
    if (!w) return "";
    if (w->kind == R_HEAD && w->arg == 1) snprintf(s, sizeof s, "Shortcuts: %s held +", mod_or_shortcut());
    else if (w->kind == R_SLOT) snprintf(s, sizeof s, "%s + %s", mod_or_shortcut(), fm2_slot_button[w->arg]);
    else snprintf(s, sizeof s, "%s", w->label ? w->label : "");
    return s;
}

const char *lc_row_help(int tab, int r) {
    const Row *w = row(tab, r);
    switch (w ? w->kind : R_HEAD) {
    case R_FIXED: return k_fixed_help[w->arg];
    case R_FACE: return "Which button this one is\nfor the game.";
    case R_MOD: return "Held: the face buttons and\nthe D-pad are shortcuts.";
    case R_SLOT: return "What this shortcut does.";
    case R_KEY_PSX: case R_KEY_HOST: case R_KEY_OWN: return "Confirm, then press the new key.";
    default: return "";
    }
}

int lc_row_values(int tab, int r) {
    const Row *w = row(tab, r);
    switch (w ? w->kind : R_HEAD) {
    case R_FACE: return FM2_FN_COUNT;
    case R_MOD: return FM2_MOD_COUNT;
    case R_SLOT: return FM2_A_COUNT;
    default: return 0;
    }
}

const char *lc_row_value(int tab, int r, int v) {
    const Row *w = row(tab, r);
    const int n = lc_row_values(tab, r);
    if (!w || (n > 0 && (v < 0 || v >= n))) return "";
    switch (w->kind) {
    case R_FIXED: return k_fixed[w->arg];
    case R_FACE: return fm2_fn_name[v];
    case R_MOD: return fm2_mod_name[v];
    case R_SLOT: return fm2_act_name[v];
    default: return "";
    }
}

int lc_row_get(int tab, int r) {
    const Row *w = row(tab, r);
    switch (w ? w->kind : R_HEAD) {
    case R_FACE: return s_fn[w->arg];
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
    case R_FACE:   /* the place that sent v takes this one's old button: the four stay a permutation */
        for (int p = 0; p < FM2_PH_COUNT; p++)
            if (s_fn[p] == v) s_fn[p] = s_fn[w->arg];
        s_fn[w->arg] = v;
        return LC_FACES;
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
int lc_key_conflict(int tab, int r) {
    int m1, m2;
    const int k1 = is_key(row(tab, r)) ? lc_key_get(tab, r, &m1) : 0;
    if (k1 <= 0) return -1;
    for (int i = 0; i < lc_row_count(tab); i++)
        if (i != r && is_key(row(tab, i)) && lc_key_get(tab, i, &m2) == k1 && m1 == m2) return i;
    return -1;
}
int lc_key_takes(int tab, int r, int other) {
    const Row *a = row(tab, r), *b = row(tab, other);
    return a && b && a->kind == R_KEY_PSX && b->kind == R_KEY_PSX;
}

/* ---- defaults and files ------------------------------------------------------------ */
/* X sends the game's Circle, S its Cross (fm2_controls.c's keys_confirm_on_x). */
static void keys_confirm_on_x(void) {
    psx_keybinds_set_button(1, PSX_KB_CIRCLE, SDL_SCANCODE_X);
    psx_keybinds_set_button(1, PSX_KB_CROSS, SDL_SCANCODE_S);
}
/* The hotkeys as this game lays them out (fm2_controls.c's host_keys_defaults). */
static void host_keys_defaults(void) {
    host_keymap_set(HOST_KEYMAP_SAVE_STATE_MENU, SDL_SCANCODE_F3, 0);
    host_keymap_set(HOST_KEYMAP_FULLSCREEN, SDL_SCANCODE_F11, 0);
    host_keymap_add(HOST_KEYMAP_FULLSCREEN, SDL_SCANCODE_RETURN, KMOD_ALT);
    host_keymap_set(HOST_KEYMAP_DISPLAY_PERF, SDL_SCANCODE_F12, 0);
    host_keymap_set(HOST_KEYMAP_PERF_RECORD, SDL_SCANCODE_F12, KMOD_SHIFT);
    host_keymap_set(HOST_KEYMAP_SCANLINES, 0, 0);   /* the CRT filter has F6 */
}

int lc_tab_defaults(int tab) {
    if (tab == TAB_PAD) {
        fm2_faces_default(s_fn);
        fm2_controls_defaults(&s_c, 1, 0);
        s_dirty = 1;
        return LC_FACES | LC_OWN;
    }
    if (tab == TAB_KEYS) {   /* as the game's keys_defaults */
        psx_keybinds_reset_player(1);
        keys_confirm_on_x();
        host_keymap_reset_defaults();
        host_keys_defaults();
        fm2_controls_defaults(&s_c, 0, 1);
        s_dirty = 1;
        return LC_KEYS | LC_OWN;
    }
    return 0;
}

static int move_key(HostKeymapAction a, int old_sc, int old_mods, int sc, int mods) {
    int m = 0;
    if (host_keymap_get(a, &m) != old_sc || m != old_mods) return 0;
    host_keymap_set(a, sc, mods);
    return 1;
}

/* The game moves an older file on at its first frame (fm2_controls.c's
 * first_vblank); a file the launcher writes is the new version, so the
 * launcher makes the same moves first. */
int lc_load(void) {
    int changed = 0;
    s_dirty = 0;
    const int version = fm2_controls_read(FM2_CONTROLS_FILE, &s_c);
    if (version < FM2_CONTROLS_VERSION) {
        if (s_fn[FM2_PH_SOUTH] == FM2_FN_CROSS && s_fn[FM2_PH_EAST] == FM2_FN_CIRCLE) {
            s_fn[FM2_PH_SOUTH] = FM2_FN_CIRCLE;
            s_fn[FM2_PH_EAST] = FM2_FN_CROSS;
            changed |= LC_FACES;
        }
        if (psx_keybinds_get_button(1, PSX_KB_CIRCLE) == SDL_SCANCODE_S &&
            psx_keybinds_get_button(1, PSX_KB_CROSS) == SDL_SCANCODE_X)
            keys_confirm_on_x();
        move_key(HOST_KEYMAP_SAVE_STATE_MENU, SDL_SCANCODE_F7, 0, SDL_SCANCODE_F3, 0);
        move_key(HOST_KEYMAP_DISPLAY_PERF, SDL_SCANCODE_F, 0, SDL_SCANCODE_F12, 0);
        move_key(HOST_KEYMAP_PERF_RECORD, SDL_SCANCODE_F, KMOD_SHIFT, SDL_SCANCODE_F12, KMOD_SHIFT);
        if (host_keymap_get(HOST_KEYMAP_FULLSCREEN, NULL) == SDL_SCANCODE_RETURN) {
            host_keymap_set(HOST_KEYMAP_FULLSCREEN, SDL_SCANCODE_F11, 0);
            host_keymap_add(HOST_KEYMAP_FULLSCREEN, SDL_SCANCODE_RETURN, KMOD_ALT);
        }
        if (version == 1) fm2_controls_migrate_v1(&s_c);
        s_dirty = 1;
        changed |= LC_KEYS | LC_OWN;
    }
    if (host_keymap_get(HOST_KEYMAP_SCANLINES, NULL)) {   /* the game clears it at every start */
        host_keymap_set(HOST_KEYMAP_SCANLINES, 0, 0);
        changed |= LC_KEYS;
    }
    return changed;
}

int lc_save(void) {
    if (!s_dirty) return 1;
    if (fm2_controls_write(FM2_CONTROLS_FILE, &s_c) != 1) return 0;
    s_dirty = 0;
    return 1;
}

void lc_faces_from_sources(const char *const src[4]) { fm2_faces_from_sources(src, s_fn); }
const char *lc_face_place(int f) {
    for (int p = 0; p < FM2_PH_COUNT; p++)
        if (s_fn[p] == f) return fm2_ph_sdl[p];
    return "";
}
