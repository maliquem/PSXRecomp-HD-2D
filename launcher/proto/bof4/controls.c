/* controls.c - Wyrmbreath IV's Controls for the launcher (launcher_controls.h),
 * on top of the game's model (src/shared/bof4_controls_model.c): its rows,
 * the face buttons' swap rule, the keys and the rule for a key used twice, and
 * its files (bof4_controls.txt, bof4_mouse.txt, bof4_autobattle.txt,
 * bof4_icons.txt). The launcher adds section titles and the Icons row (the
 * game's Options > Icons, kept in bof4_icons.txt). */
#include "launcher_controls.h"
#include "bof4_controls_model.h"

#include <assert.h>
#include <stdio.h>
#include <string.h>

#define N(a) ((int)(sizeof a / sizeof a[0]))

static Bof4Controls s_c;
static int s_fn[BOF4_PH_COUNT];
static int s_mouse[BOF4_MOUSE_OPTIONS];
static Bof4AutoBattle s_ab;
static int s_icons;
enum { D_CONTROLS = 1, D_MOUSE = 2, D_AUTOBATTLE = 4, D_ICONS = 8 };
static int s_dirty;

/* ---- the rows: the model's, with titles and the Icons row --------------------- */
#define ROW_ICONS (-2)
typedef struct { const char *head; const Bof4CtlRow *r; int extra; } Row;
static Row s_rows[3][64];
static int s_n[3];

static void add(int tab, const char *head, const Bof4CtlRow *r, int extra) {
    assert(s_n[tab] < N(s_rows[0]) && "more rows than s_rows holds");
    s_rows[tab][s_n[tab]++] = (Row){head, r, extra};
}
static void build_rows(void) {
    if (s_n[0]) return;
    for (int tab = 0; tab < BOF4_TABS; tab++) {
        int n;
        const Bof4CtlRow *rs = bof4_ctl_rows(tab, &n);
        int l2 = 0;
        if (tab == BOF4_TAB_PAD) add(tab, "Buttons", NULL, 0);
        for (int i = 0; i < n; i++) {
            const Bof4CtlRow *r = &rs[i];
            if (r->kind == BOF4_R_TABS || r->kind == BOF4_R_DEFAULTS) continue;   /* the window's own */
            if (r->kind == BOF4_R_DPAD_MODE) add(tab, "D-Pad", NULL, 0);
            if (r->kind == BOF4_R_FIXED && !strcmp(r->label, "{L1} / {R1}")) add(tab, "Fixed", NULL, 0);
            if (r->kind == BOF4_R_AUTOBATTLE && r->arg == 0) add(tab, "Battle and hints", NULL, 0);
            if (r->kind == BOF4_R_SLOT && r->arg >= BOF4_SL_L2_FACE && !l2++) add(tab, "Shortcuts: L2 held +", NULL, 0);
            add(tab, NULL, r, 0);
        }
        if (tab == BOF4_TAB_PAD) add(tab, NULL, NULL, ROW_ICONS);
    }
}
static const Row *row(int tab, int r) {
    build_rows();
    return tab >= 0 && tab < BOF4_TABS && r >= 0 && r < s_n[tab] ? &s_rows[tab][r] : NULL;
}

int lc_tab_count(void) { return BOF4_TABS; }
const char *lc_tab_key(int tab) {
    static const char *const k[BOF4_TABS] = {"pad", "keys", "mouse"};
    return tab >= 0 && tab < BOF4_TABS ? k[tab] : "";
}
const char *lc_tab_name(int tab) {
    static const char *const k[BOF4_TABS] = {"Controller", "Keyboard", "Mouse"};
    return tab >= 0 && tab < BOF4_TABS ? k[tab] : "";
}
int lc_row_count(int tab) {
    build_rows();
    return tab >= 0 && tab < BOF4_TABS ? s_n[tab] : 0;
}

int lc_row_kind(int tab, int r) {
    const Row *w = row(tab, r);
    if (!w || w->head) return LC_HEAD;
    if (w->extra == ROW_ICONS) return LC_CHOICE;
    switch (w->r->kind) {
    case BOF4_R_FACE: return LC_FACE;
    case BOF4_R_FIXED: case BOF4_R_CAMDIR: case BOF4_R_DPAD_ANGLE: return LC_FIXED;   /* the game's own options */
    default: return bof4_ctl_is_key_row(w->r) ? LC_KEY : LC_CHOICE;
    }
}

/* A PlayStation pad's names of the places (south east north west). */
static const char *const k_place[BOF4_PH_COUNT] = {"Cross", "Circle", "Triangle", "Square"};

const char *lc_row_label(int tab, int r) {
    static char s[64];
    const Row *w = row(tab, r);
    if (!w) return "";
    if (w->head) return w->head;
    if (w->extra == ROW_ICONS) return "Icons";
    if (w->r->kind == BOF4_R_FACE) {
        snprintf(s, sizeof s, "%s button", k_place[w->r->arg]);
        return s;
    }
    if (w->r->kind == BOF4_R_SLOT && w->r->arg >= BOF4_SL_L2_FACE && w->r->arg < BOF4_SL_L2_DPAD) {
        snprintf(s, sizeof s, "L2 + %s", k_place[bof4_l2_face_ph[w->r->arg - BOF4_SL_L2_FACE]]);
        return s;
    }
    bof4_ctl_plain_label(w->r->label, s, (int)sizeof s);
    return s;
}

/* The model's text: '\001' splits the help, '|' is the degree sign. */
static const char *plain(const char *t) {
    static char s[160];
    size_t n = 0;
    for (; t && *t && n + 3 < sizeof s; t++) {
        if (*t == '\001') s[n++] = '\n';
        else if (*t == '|') { s[n++] = (char)0xC2; s[n++] = (char)0xB0; }
        else s[n++] = *t;
    }
    s[n] = 0;
    return s;
}

const char *lc_row_help(int tab, int r) {
    const Row *w = row(tab, r);
    if (!w || w->head) return "";
    if (w->extra == ROW_ICONS) return "The button pictures in the game.\nAuto follows the pad last used.";
    if (w->r->kind == BOF4_R_CAMDIR || w->r->kind == BOF4_R_DPAD_ANGLE)
        return "Set in the game's Options page\n(kept with your save).";
    return plain(bof4_ctl_help(w->r));
}

int lc_row_values(int tab, int r) {
    const Row *w = row(tab, r);
    if (!w || w->head) return 0;
    if (w->extra == ROW_ICONS) return BOF4_ICON_CHOICES;
    switch (w->r->kind) {
    case BOF4_R_FACE: return BOF4_FN_COUNT;
    case BOF4_R_SLOT: return BOF4_A_COUNT;
    case BOF4_R_HINTS: return BOF4_HINTS_COUNT;
    case BOF4_R_MOUSE: return bof4_mouse_opt_n[w->r->arg];
    case BOF4_R_DPAD_MODE: case BOF4_R_CAMERA: case BOF4_R_MOVE: case BOF4_R_AUTOBATTLE: return 2;
    default: return 0;
    }
}

const char *lc_row_value(int tab, int r, int v) {
    const Row *w = row(tab, r);
    if (!w || w->head) return "";
    const int n = lc_row_values(tab, r);
    if (n > 0 && (v < 0 || v >= n)) return "";
    if (w->extra == ROW_ICONS) return bof4_icon_choice_name[v];
    switch (w->r->kind) {
    case BOF4_R_FIXED: return w->r->value;
    case BOF4_R_CAMDIR: case BOF4_R_DPAD_ANGLE: return "In the game";
    case BOF4_R_FACE: return bof4_fn_name[v];
    case BOF4_R_SLOT: return bof4_act_name[v];
    case BOF4_R_MOUSE: return bof4_mouse_opt_value[w->r->arg][v];
    default: return bof4_ctl_value_name(w->r->kind, v);
    }
}

int lc_row_get(int tab, int r) {
    const Row *w = row(tab, r);
    if (!w || w->head) return 0;
    if (w->extra == ROW_ICONS) return s_icons;
    switch (w->r->kind) {
    case BOF4_R_FACE: return s_fn[w->r->arg];
    case BOF4_R_DPAD_MODE: return s_c.dpad_mode;
    case BOF4_R_SLOT: return s_c.slot[w->r->arg];
    case BOF4_R_CAMERA: return s_c.cam_free;
    case BOF4_R_MOVE: return s_c.move_analog;
    case BOF4_R_AUTOBATTLE: return w->r->arg ? s_ab.safety : s_ab.enabled;
    case BOF4_R_HINTS: return s_c.hints;
    case BOF4_R_MOUSE: return s_mouse[w->r->arg];
    default: return 0;
    }
}

int lc_row_set(int tab, int r, int v) {
    const Row *w = row(tab, r);
    const int n = lc_row_values(tab, r);
    if (!w || n <= 0) return 0;
    v = v < 0 ? 0 : v >= n ? n - 1 : v;
    if (w->extra == ROW_ICONS) { s_icons = v; s_dirty |= D_ICONS; return LC_OWN; }
    switch (w->r->kind) {
    case BOF4_R_FACE: {   /* the button that had the job takes this one's old job */
        for (int p = 0; p < BOF4_PH_COUNT; p++)
            if (s_fn[p] == v) s_fn[p] = s_fn[w->r->arg];
        s_fn[w->r->arg] = v;
        return LC_FACES;
    }
    case BOF4_R_DPAD_MODE: s_c.dpad_mode = v; break;
    case BOF4_R_SLOT: s_c.slot[w->r->arg] = (uint8_t)v; break;
    case BOF4_R_CAMERA: s_c.cam_free = v; break;
    case BOF4_R_MOVE: s_c.move_analog = v; break;
    case BOF4_R_HINTS: s_c.hints = v; break;
    case BOF4_R_AUTOBATTLE:
        if (w->r->arg) s_ab.safety = v;
        else s_ab.enabled = v;
        s_dirty |= D_AUTOBATTLE;
        return LC_OWN;
    case BOF4_R_MOUSE: s_mouse[w->r->arg] = v; s_dirty |= D_MOUSE; return LC_OWN;
    default: return 0;
    }
    s_dirty |= D_CONTROLS;
    return LC_OWN;
}

const char *lc_row_off(int tab, int r) {
    const Row *w = row(tab, r);
    if (!w || w->head || !w->r) return NULL;
    if (w->r->kind == BOF4_R_SLOT && w->r->arg < BOF4_SL_L2_FACE && s_c.dpad_mode == BOF4_DPAD_MOVE)
        return "Only with the D-Pad on Shortcuts";
    if (w->r->kind == BOF4_R_MOUSE && w->r->arg != BOF4_MOUSE_ENABLED && !s_mouse[BOF4_MOUSE_ENABLED])
        return "Only with the mouse on";
    return NULL;
}

/* ---- keys ------------------------------------------------------------------------- */
static const Bof4CtlRow *key_row(int tab, int r) {
    const Row *w = row(tab, r);
    return w && w->r && bof4_ctl_is_key_row(w->r) ? w->r : NULL;
}
int lc_key_get(int tab, int r, int *mods) {
    const Bof4CtlRow *k = key_row(tab, r);
    *mods = 0;
    return k ? bof4_ctl_row_key(k, &s_c, mods) : 0;
}
int lc_key_set(int tab, int r, int scancode, int mods) {
    const Bof4CtlRow *k = key_row(tab, r);
    if (!k) return 0;
    if (k->kind != BOF4_R_KEY_HOST) mods = 0;
    const int what = bof4_ctl_set_row_key(k, &s_c, scancode, mods);
    if (what == 2) s_dirty |= D_CONTROLS;
    return what == 1 ? LC_KEYS : what == 2 ? LC_OWN : 0;
}
int lc_key_mods(int tab, int r) {
    const Bof4CtlRow *k = key_row(tab, r);
    return k && k->kind == BOF4_R_KEY_HOST;
}
static int pad_key(const Bof4CtlRow *k) { return k && (k->kind == BOF4_R_KEY_DIR || k->kind == BOF4_R_KEY_PSX); }
int lc_key_takes(int tab, int r, int other) { return pad_key(key_row(tab, r)) && pad_key(key_row(tab, other)); }

/* BOF4_ICON_* run as LC_ICONS_* (no Keyboard choice) */
int lc_icons(void) { return s_icons; }
int lc_icons_row(int tab) {
    for (int r = 0; row(tab, r); r++)
        if (row(tab, r)->extra == ROW_ICONS) return r;
    return -1;
}

/* ---- defaults and files ------------------------------------------------------------ */
int lc_tab_defaults(int tab) {
    switch (tab) {
    case BOF4_TAB_PAD:
        bof4_faces_default(s_fn);
        bof4_controls_defaults(&s_c, 1, 0);
        s_dirty |= D_CONTROLS; /* the game's restore_defaults: auto-battle and icons stay */
        return LC_FACES | LC_OWN;
    case BOF4_TAB_KEYS:
        bof4_ctl_keys_defaults(&s_c);
        s_dirty |= D_CONTROLS;
        return LC_KEYS | LC_OWN;
    case BOF4_TAB_MOUSE:
        memcpy(s_mouse, bof4_mouse_opt_default, sizeof s_mouse);
        s_dirty |= D_MOUSE;
        return LC_OWN;
    default: return 0;
    }
}

int lc_load(void) {
    s_dirty = 0;
    const int version = bof4_controls_read(BOF4_CONTROLS_FILE, &s_c);
    (void)bof4_mouse_cfg_read(BOF4_MOUSE_FILE, s_mouse);
    (void)bof4_autobattle_cfg_read(BOF4_AUTOBATTLE_FILE, &s_ab);
    (void)bof4_icons_cfg_read(BOF4_ICONS_FILE, &s_icons);
    if (!bof4_controls_migrate(&s_c, version)) return 0;
    s_dirty |= D_CONTROLS;
    return LC_KEYS | LC_OWN;
}

int lc_save(void) {
    int ok = 1;
    if (s_dirty & D_CONTROLS) ok &= bof4_controls_write(BOF4_CONTROLS_FILE, &s_c) == 1;
    if (s_dirty & D_MOUSE) ok &= bof4_mouse_cfg_write(BOF4_MOUSE_FILE, s_mouse) == 1;
    if (s_dirty & D_AUTOBATTLE) ok &= bof4_autobattle_cfg_write(BOF4_AUTOBATTLE_FILE, &s_ab) == 1;
    if (s_dirty & D_ICONS) ok &= bof4_icons_cfg_write(BOF4_ICONS_FILE, s_icons) == 1;
    if (ok) s_dirty = 0;
    return ok;
}

void lc_faces_from_sources(const char *const src[4]) { bof4_faces_from_sources(src, s_fn); }
int lc_face_press(int tab, int r, const char *button) {
    const Row *w = row(tab, r);
    if (!w || !w->r || w->r->kind != BOF4_R_FACE || !button) return 0;
    for (int to = 0; to < BOF4_PH_COUNT; to++)
        if (!strcmp(bof4_ph_sdl[to], button)) {   /* screens.cpp cap_button: the two buttons swap jobs */
            const int job = s_fn[w->r->arg];
            s_fn[w->r->arg] = s_fn[to];
            s_fn[to] = job;
            return LC_FACES;
        }
    return 0;
}
const char *lc_tab_note(int tab) {
    static char s[512];
    if (tab == BOF4_TAB_MOUSE)
        return "With the mouse on:\nPoint at an option and click to choose it.\nThe other button goes back (cancel).\n"
               "The wheel scrolls lists and turns pages.\nIn the field the wheel turns the camera.\n"
               "The pointer hides when you use the pad or the keys.";
    if (tab != BOF4_TAB_PAD) return NULL;
    /* the actions no shortcut has (the D-pad's count while it is on Shortcuts) */
    size_t n = (size_t)snprintf(s, sizeof s, "Not on a shortcut: ");
    const size_t head = n;
    for (int a = 1; a < BOF4_A_COUNT; a++) {
        int used = 0;
        for (int sl = 0; sl < BOF4_SL_COUNT; sl++)
            used |= s_c.slot[sl] == a && (sl >= BOF4_SL_L2_FACE || s_c.dpad_mode == BOF4_DPAD_SHORTCUTS);
        if (!used && n < sizeof s) n += (size_t)snprintf(s + n, sizeof s - n, "%s%s", n > head ? ", " : "", bof4_act_name[a]);
    }
    if (n == head) snprintf(s + n, sizeof s - n, "none");
    return s;
}

const char *lc_face_place(int f) {
    for (int p = 0; p < BOF4_PH_COUNT; p++)
        if (s_fn[p] == f) return bof4_ph_sdl[p];
    return "";
}
