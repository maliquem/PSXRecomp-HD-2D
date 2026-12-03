/* options.c - Vanguard Sortie II's graphics options for the launcher's
 * Settings (launcher_options.h), on top of the game's table
 * (src/shared/fm2_options.c) and its file, fm2_graphics.txt. The window rows
 * (mode, size, vsync) live in settings.toml: the launcher reads and writes
 * those itself. */
#include "launcher_options.h"
#include "fm2_options.h"

#include <stdio.h>

static Fm2Graphics s_g;

/* The approved Settings' cost marks (the game's table has none). */
static int weight(int o) {
    switch (o) {
    case FM2_O_RES: case FM2_O_MOTION: case FM2_O_AO: case FM2_O_GLOW: case FM2_O_FIRE: case FM2_O_UNITS:
    case FM2_O_CRT: return 2;
    case FM2_O_SUN: return 3;
    case FM2_O_AA: case FM2_O_BLOOM: case FM2_O_COLOR: case FM2_O_VIGNETTE: return 1;
    default: return 0;
    }
}

static const char *const k_tab_key[FM2_TABS] = {"graphics", "crt", "filter", "display", "turbo"};
int lo_tab_count(void) { return FM2_TABS; }
const char *lo_tab_key(int t) { return t >= 0 && t < FM2_TABS ? k_tab_key[t] : ""; }
const char *lo_tab_name(int t) { return t >= 0 && t < FM2_TABS ? fm2_tab_name[t] : ""; }
int lo_tab_rows(int t, const int **rows) {
    _Static_assert(FM2_ROW_PRESET == LO_ROW_PROFILE, "the profile row keeps the game's number");
    return fm2_tab_rows(t, rows);
}

static const Fm2Option *opt(int o) { return o >= 0 && o < FM2_O_COUNT ? &fm2_option[o] : NULL; }

int lo_option_count(void) { return FM2_O_COUNT; }
const char *lo_option_key(int o) { return opt(o) ? opt(o)->key : ""; }
const char *lo_option_name(int o) { return opt(o) ? opt(o)->name : ""; }
const char *lo_option_help(int o) { return opt(o) ? opt(o)->help : ""; }
/* shortcut: the table gives Mode 3 values and 2 labels (exclusive fullscreen
 * is gone); 2 here until fm2_options.c says 2 itself. */
int lo_option_values(int o) { return o == FM2_O_MODE ? 2 : opt(o) ? opt(o)->count : 0; }
const char *lo_option_label(int o, int v) {
    const Fm2Option *p = opt(o);
    return p && p->labels && v >= 0 && v < lo_option_values(o) ? p->labels[v] : NULL;
}
int lo_option_default(int o) { return o == FM2_O_MODE ? 1 : opt(o) ? opt(o)->def : 0; }
int lo_option_weight(int o) { return weight(o); }
int lo_option_flags(int o) {
    const Fm2Option *p = opt(o);
    if (!p) return 0;
    return (p->flags & FM2_OPT_SLIDER ? LO_SLIDER : 0) | (p->flags & FM2_OPT_PROFILE ? LO_PROFILE : 0) |
           (p->flags & FM2_OPT_HOST ? LO_HOST : 0) | (p->flags & FM2_OPT_SOON ? LO_SOON : 0);
}
/* As the game's menu greys a row (fm2_gfx_menu.c). */
int lo_option_why(int o) {
    const Fm2Option *p = opt(o);
    if (!p) return LO_WHY_NONE;
    if (p->flags & FM2_OPT_UNDER_CRT) {
        if (s_g.v[FM2_O_CRT] == 0) return LO_WHY_CRT;
        if (!fm2_crt_uses(s_g.v[FM2_O_CRT], o)) return LO_WHY_CRT_LACKS;
        return o == FM2_O_CRT_CURVATURE && !s_g.v[FM2_O_CRT_CURVE] ? LO_WHY_CURVE : LO_WHY_NONE;
    }
    if ((o == FM2_O_TEX_EDGE && !s_g.v[FM2_O_TEX]) || (o == FM2_O_SPR_EDGE && !s_g.v[FM2_O_SPR])) return LO_WHY_FILTER;
    return LO_WHY_NONE;
}

int lo_get(int o) { return opt(o) ? s_g.v[o] : 0; }
void lo_set(int o, int v) {
    if (o == FM2_O_MODE && v > 1) v = 1;
    fm2_graphics_set(&s_g, o, v);
}

void lo_defaults(int ss, int window_width) {
    (void)window_width;   /* the window rows are settings.toml's */
    fm2_graphics_defaults(&s_g);
    s_g.v[FM2_O_MODE] = lo_option_default(FM2_O_MODE);
    if (ss > 0) s_g.v[FM2_O_RES] = ss > 8 ? 7 : ss - 1;   /* the framework's scale until picked */
}

/* Not chosen again: a framework row leaves the file (the framework's value). */
void lo_reset(int o, int ss, int window_width) {
    (void)window_width;
    if (!opt(o)) return;
    s_g.v[o] = lo_option_default(o);
    s_g.set[o] = 0;
    if (o == FM2_O_RES && ss > 0) s_g.v[o] = ss > 8 ? 7 : ss - 1;
}

int lo_load(int ss, int window_width) {
    FILE *f = fopen(FM2_OPTIONS_FILE, "r");
    const int exists = f != NULL;
    if (f) fclose(f);
    fm2_graphics_load(&s_g);
    if (s_g.v[FM2_O_MODE] > 1) s_g.v[FM2_O_MODE] = 1;   /* never in the file: the table's default */
    if (!s_g.set[FM2_O_RES] && ss > 0) s_g.v[FM2_O_RES] = ss > 8 ? 7 : ss - 1;
    (void)window_width;
    return exists;
}

int lo_save(void) { return fm2_graphics_save(&s_g); }

int lo_profile_count(void) { return FM2_PROFILE_COUNT; }
const char *lo_profile_name(int p) { return p >= 0 && p < FM2_PROFILE_COUNT ? fm2_profile_name[p] : ""; }
const char *lo_profile_help(int p) { return p >= 0 && p < FM2_PROFILE_COUNT ? fm2_profile_help[p] : ""; }
int lo_profile_now(void) { return fm2_profile_now(&s_g); }
void lo_profile_set(int p) { fm2_profile_set(&s_g, p); }
int lo_profile_for_gpu(void) { return 0; }
int lo_option_needs(int o) {
    if (!opt(o)) return 0;
    int n = opt(o)->flags & FM2_OPT_UNDER_CRT ? 1 << LO_WHY_CRT_LACKS : 0;
    if (o == FM2_O_CRT_CURVATURE) n |= 1 << LO_WHY_CURVE;
    if (o == FM2_O_TEX_EDGE || o == FM2_O_SPR_EDGE) n |= 1 << LO_WHY_FILTER;
    return n;
}
int lo_option_off_value(int o) { (void)o; return -1; }

/* No Visual row in this game. */
int lo_look_now(void) { return 0; }
int lo_look_values(char *out, int size) { (void)out; (void)size; return 0; }
void lo_look_set(int enhanced, const char *saved) { (void)enhanced; (void)saved; }
