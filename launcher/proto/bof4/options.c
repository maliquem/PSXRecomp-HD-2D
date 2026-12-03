/* options.c - Wyrmbreath IV's graphics options for the launcher's Settings
 * (launcher_options.h), on top of the game's table (src/shared/bof4_options.c)
 * and its file, bof4_graphics.txt. */
#include "launcher_options.h"
#include "bof4_options.h"

#include <assert.h>
#include <stdio.h>
#include <string.h>

#define N(a) ((int)(sizeof a / sizeof a[0]))

static Bof4Graphics s_g;
static int s_foreign;

static int find(const char *key) {
    for (int i = 0; i < bof4_option_count(); i++)
        if (!strcmp(bof4_option(i)->key, key)) return i;
    return -1;
}
static int value_of(const char *key) { return bof4_option_get(&s_g, bof4_option_find(key)); }
static void set_key(const char *key, int v) { bof4_option_set(&s_g, bof4_option_find(key), v); }

/* ---- the tabs: the game's pages, in the approved Settings order ---------------- */
#define ROW_LOOK "#look"
#define ROW_PROFILE "#profile"
#define ROW_RENDERER "#renderer"
#define ROW_HDR "#hdr"
static const char *const k_display[] = {"display.vsync", "display.mode", "display.size", "display.scaling",
                                        "display.downsample", "display.aspect", ROW_RENDERER};
static const char *const k_hdr[] = {ROW_HDR, "hdr.contrast", "hdr.highlights", "hdr.dynamic", "hdr.white", "hdr.peak"};
static const char *const k_graphics[] = {ROW_LOOK, ROW_PROFILE, "graphics.res", "graphics.aa", "graphics.fix3d",
                                         "graphics.motion", "graphics.fps60"};
static const char *const k_crt[] = {"graphics.crt", "crt.curve", "crt.curvature", "crt.mask", "crt.scanlines",
                                    "crt.pixel", "crt.halo", "crt.bright"};
static const char *const k_effects[] = {"effects.color", "effects.vignette", "effects.ao", "effects.water"};
static const char *const k_lights[] = {"lights.ss", "lights.gi", "lights.bloom", "lights.spells", "lights.fire",
                                       "lights.night", "lights.placed", "lights.shafts"};
static const char *const k_filter[] = {"filter.textures", "filter.texture_edges", "filter.sprites",
                                       "filter.sprite_edges", "filter.menus"};
static const struct { const char *key, *name; const char *const *rows; int n; } k_tabs[] = {
    {"display", "Display", k_display, N(k_display)},   {"hdr", "HDR", k_hdr, N(k_hdr)},
    {"graphics", "Graphics", k_graphics, N(k_graphics)}, {"crt", "CRT", k_crt, N(k_crt)},
    {"effects", "Effects", k_effects, N(k_effects)},   {"lights", "Lights", k_lights, N(k_lights)},
    {"filter", "Filters", k_filter, N(k_filter)},
};
static int s_rows[N(k_tabs)][16];

int lo_tab_count(void) { return N(k_tabs); }
const char *lo_tab_key(int t) { return t >= 0 && t < N(k_tabs) ? k_tabs[t].key : ""; }
const char *lo_tab_name(int t) { return t >= 0 && t < N(k_tabs) ? k_tabs[t].name : ""; }
int lo_tab_rows(int t, const int **rows) {
    if (t < 0 || t >= N(k_tabs)) { *rows = NULL; return 0; }
    assert(k_tabs[t].n <= N(s_rows[0]) && "more rows than s_rows holds");
    if (k_tabs[t].n > N(s_rows[0])) { *rows = NULL; return 0; }
    for (int r = 0; r < k_tabs[t].n; r++) {
        const char *k = k_tabs[t].rows[r];
        s_rows[t][r] = !strcmp(k, ROW_LOOK) ? LO_ROW_LOOK : !strcmp(k, ROW_PROFILE) ? LO_ROW_PROFILE
                     : !strcmp(k, ROW_RENDERER) ? LO_ROW_RENDERER : !strcmp(k, ROW_HDR) ? LO_ROW_HDR : find(k);
    }
    *rows = s_rows[t];
    return k_tabs[t].n;
}

/* ---- the options ---------------------------------------------------------------- */
static const Bof4Option *opt(int o) { return o >= 0 && o < bof4_option_count() ? bof4_option(o) : NULL; }

int lo_option_count(void) { return bof4_option_count(); }
const char *lo_option_key(int o) { return opt(o) ? opt(o)->key : ""; }
const char *lo_option_name(int o) { return opt(o) ? opt(o)->name : ""; }
const char *lo_option_help(int o) { return opt(o) ? opt(o)->help : ""; }
int lo_option_values(int o) { return opt(o) ? opt(o)->count : 0; }
const char *lo_option_label(int o, int v) {
    const Bof4Option *p = opt(o);
    return p && p->labels && v >= 0 && v < p->count ? p->labels[v] : NULL;
}
int lo_option_default(int o) { return opt(o) ? opt(o)->def : 0; }
int lo_option_weight(int o) { return opt(o) ? opt(o)->weight : 0; }
int lo_option_flags(int o) {
    const Bof4Option *p = opt(o);
    if (!p) return 0;
    return (p->flags & BOF4_OPT_SLIDER ? LO_SLIDER : 0) | (p->flags & BOF4_OPT_PROFILE ? LO_PROFILE : 0) |
           (p->flags & BOF4_OPT_UNDER_HDR ? LO_UNDER_HDR : 0) | (!strcmp(p->key, "effects.water") ? LO_VULKAN : 0);
}
int lo_option_why(int o) {
    const Bof4Option *p = opt(o);
    if (!p || bof4_option_ready(&s_g, p)) return LO_WHY_NONE;
    const int fix_off = value_of("graphics.fix3d") != 0;   /* On is 0 */
    if ((p->flags & BOF4_OPT_NEEDS_3DFIX) && fix_off) return LO_WHY_3DFIX;
    if (p->flags & BOF4_OPT_UNDER_CRT) {
        if (value_of("graphics.crt") == 0) return LO_WHY_CRT;
        if (!bof4_crt_uses(value_of("graphics.crt"), p)) return LO_WHY_CRT_LACKS;
        return LO_WHY_CURVE;
    }
    if (!strcmp(p->key, "lights.night")) return fix_off ? LO_WHY_3DFIX : LO_WHY_GI;
    return LO_WHY_FILTER;   /* the two edge rows */
}

int lo_option_needs(int o) {
    const Bof4Option *p = opt(o);
    if (!p) return 0;
    int n = (p->flags & BOF4_OPT_NEEDS_3DFIX ? 1 << LO_WHY_3DFIX : 0) | (p->flags & BOF4_OPT_UNDER_CRT ? 1 << LO_WHY_CRT_LACKS : 0);
    if (!strcmp(p->key, "crt.curvature")) n |= 1 << LO_WHY_CURVE;
    if (!strcmp(p->key, "lights.night")) n |= 1 << LO_WHY_3DFIX | 1 << LO_WHY_GI;
    if (!strcmp(p->key, "filter.texture_edges") || !strcmp(p->key, "filter.sprite_edges")) n |= 1 << LO_WHY_FILTER;
    return n;
}

int lo_option_off_value(int o) { return opt(o) ? bof4_option_off_value(opt(o)) : -1; }

/* The game keeps the profile it is in (effects.profile) next to the rows. */
static void note_profile(void) { set_key("effects.profile", bof4_profile_now(&s_g, 15)); }

int lo_get(int o) { return opt(o) ? bof4_option_get(&s_g, opt(o)) : 0; }
void lo_set(int o, int v) {
    const Bof4Option *p = opt(o);
    if (!p) return;
    bof4_option_set(&s_g, p, v < 0 ? 0 : v >= p->count ? p->count - 1 : v);
    note_profile();
}

/* ---- the file ------------------------------------------------------------------- */
void lo_defaults(int ss, int window_width) {
    bof4_graphics_defaults(&s_g);
    /* the resolution and window the player has in settings.toml: Res = scale - 1,
     * Size = window height / 240 - 1 (the window is 4:3) */
    if (ss > 0) set_key("graphics.res", ss > 16 ? 15 : ss - 1);
    if (window_width > 0) {
        const int m = (window_width * 3 / 4 + 120) / 240;
        set_key("display.size", m <= 1 ? 0 : m > 8 ? 7 : m - 1);
    }
}

void lo_reset(int o, int ss, int window_width) {
    const Bof4Option *p = opt(o);
    if (!p) return;
    const Bof4Graphics now = s_g;
    lo_defaults(ss, window_width);
    const int v = bof4_option_get(&s_g, p);
    s_g = now;
    bof4_option_set(&s_g, p, v);
    note_profile();
}

int lo_load(int ss, int window_width) {
    lo_defaults(ss, window_width);
    s_foreign = 0;
    Bof4Graphics g = s_g;
    int version = 1;
    if (bof4_graphics_read(BOF4_GRAPHICS_FILE, &g, &version) <= 0) return 0;
    s_g = g;
    if (version > BOF4_GRAPHICS_VERSION) {   /* a newer game wrote it: shown, never written */
        s_foreign = 1;
        return -1;
    }
    /* A file from before the Night row, in the Enhanced look: Enhanced has the
     * night on, so it is turned on there, once (the file is then the new layout). */
    if (version < 9 && lo_look_now() == 1) {
        set_key("lights.night", 0);
        (void)lo_save();
    }
    return 1;
}

int lo_save(void) { return !s_foreign && bof4_graphics_write(BOF4_GRAPHICS_FILE, &s_g); }

/* ---- profiles --------------------------------------------------------------------- */
int lo_profile_count(void) { return BOF4_PROFILE_COUNT; }
const char *lo_profile_name(int p) { return p >= 0 && p < BOF4_PROFILE_COUNT ? bof4_profile_name[p] : ""; }
const char *lo_profile_help(int p) { return p >= 0 && p < BOF4_PROFILE_COUNT ? bof4_profile_help[p] : ""; }
int lo_profile_now(void) { return bof4_profile_now(&s_g, 15); }
void lo_profile_set(int p) {
    bof4_profile_set(&s_g, p, 15);
    note_profile();
}
/* BOF4_PROFILE_CUSTOM (0) is "none", as lo_profile_for_gpu says */
int lo_profile_for_gpu(void) { return bof4_profile_for_gpu(); }

/* ---- Visual: Original / Enhanced -----------------------------------------------
 * The look's rows: everything but window, size, sync, scaling, resolution and
 * the CRT's tuning. Rows added later go last, so a look saved before them
 * still fits (a shorter one takes the Enhanced values of the rows it lacks).
 * "On" is 0 on the two-choice rows. A look saved before Sprite Light had
 * levels (no "2:" in front) holds it as On (0) / Off (1). */
static const struct { const char *key; int original, enhanced; } k_look[] = {
    {"display.downsample", 0, 0}, {"display.aspect", 0, 1},
    {"graphics.aa", 0, 0},        {"graphics.filter", 0, 0},      {"graphics.fix3d", 1, 0},
    {"graphics.crt", 0, 0},       {"graphics.motion", 1, 1},
    {"effects.color", 0, 1},      {"effects.vignette", 0, 2},     {"effects.ao", 0, 3},
    {"lights.ss", 0, 3},          {"lights.gi", 0, 2},            {"lights.bloom", 0, 2},
    {"lights.spells", 0, 3},      {"lights.fire", 0, 2},          {"lights.night", 1, 0},
    {"filter.textures", 0, 0},    {"filter.texture_edges", 0, 0}, {"filter.sprites", 0, 0},
    {"filter.sprite_edges", 0, 0}, {"filter.menus", 0, 0},
};
#define LOOK_FIRST_N 15   /* the oldest saved look (before Night) */

int lo_look_now(void) {
    for (int i = 0; i < N(k_look); i++)
        if (value_of(k_look[i].key) != k_look[i].original) return 1;
    return 0;
}

int lo_look_values(char *out, int size) {
    int len = snprintf(out, (size_t)size, "2:");
    for (int i = 0; i < N(k_look) && len > 0 && len < size; i++)
        len += snprintf(out + len, (size_t)(size - len), i ? " %d" : "%d", value_of(k_look[i].key));
    return len > 0 && len < size ? len : 0;
}

void lo_look_set(int enhanced, const char *saved) {
    if (!enhanced) {
        for (int i = 0; i < N(k_look); i++) set_key(k_look[i].key, k_look[i].original);
        note_profile();
        return;
    }
    int v[N(k_look)], n = 0;
    const int levels = saved && !strncmp(saved, "2:", 2);
    const char *s = saved ? saved + (levels ? 2 : 0) : "";
    int x, used;
    while (n < N(k_look) && sscanf(s, "%d%n", &x, &used) == 1) {
        v[n++] = x;
        s += used;
    }
    if (!levels)   /* Sprite Light was On (0) / Off (1) */
        for (int i = 0; i < n; i++)
            if (!strcmp(k_look[i].key, "lights.ss")) v[i] = v[i] == 0 ? 3 : 0;
    if (n >= LOOK_FIRST_N)
        while (n < N(k_look)) { v[n] = k_look[n].enhanced; n++; }
    const int use_saved = n == N(k_look);
    for (int i = 0; i < N(k_look); i++) set_key(k_look[i].key, use_saved ? v[i] : k_look[i].enhanced);
    /* a saved look that is all "off" would make Enhanced look like Original */
    if (!lo_look_now())
        for (int i = 0; i < N(k_look); i++) set_key(k_look[i].key, k_look[i].enhanced);
    note_profile();
}
