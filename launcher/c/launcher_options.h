/* launcher_options.h - what the launcher's Settings window asks of a game's
 * graphics options. Each game implements it in a small options.c next to its
 * launcher.toml, on top of its own options table (src/shared/<game>_options.c),
 * so the launcher has no list of options of its own. Plain C; the state is one
 * set of values held by the adapter, used from the launcher's UI thread only. */
#pragma once

#ifdef __cplusplus
extern "C" {
#endif

/* Rows a tab holds besides the table's options (lo_tab_rows). */
enum {
    LO_ROW_PROFILE = -1,   /* the profiles (lo_profile_*) */
    LO_ROW_LOOK = -2,      /* Visual: Original / Enhanced (lo_look_*) */
    LO_ROW_RENDERER = -3,  /* settings.toml [video] renderer: the launcher's */
    LO_ROW_HDR = -4,       /* settings.toml [video] hdr: the launcher's */
};

enum {
    LO_SLIDER = 1,      /* 0..127, shown as a percentage, no labels */
    LO_PROFILE = 2,     /* a profile sets it: changing it may make the profile Custom */
    LO_HOST = 4,        /* settings.toml's (mode, size, vsync): the launcher reads and writes it */
    LO_SOON = 8,        /* shown, not yet a choice (its one label says so) */
    LO_UNDER_HDR = 16,  /* tunes HDR: only with HDR on */
    LO_VULKAN = 32,     /* does something only with the Vulkan renderer */
};

/* Why an option does nothing with the other values (lo_option_why). */
enum {
    LO_WHY_NONE,
    LO_WHY_3DFIX,       /* needs the 3D Fix on */
    LO_WHY_CRT,         /* needs a CRT filter */
    LO_WHY_CRT_LACKS,   /* the CRT filter picked has no such setting */
    LO_WHY_CURVE,       /* needs the CRT's Curve on */
    LO_WHY_GI,          /* needs Global Illumination */
    LO_WHY_FILTER,      /* needs a texture filter other than Nearest */
    LO_WHY_SUN,         /* needs the Sun on (WA2's sunlight) */
};

/* The tabs, in order; key: a stable name ("display", "graphics"...) for the
 * translations; name: the English one. rows: option indexes or LO_ROW_*. */
int lo_tab_count(void);
const char *lo_tab_key(int tab);
const char *lo_tab_name(int tab);
int lo_tab_rows(int tab, const int **rows);

int lo_option_count(void);
const char *lo_option_key(int o);    /* the stable name, also the translations' */
const char *lo_option_name(int o);
const char *lo_option_help(int o);   /* '\n' may split it */
int lo_option_values(int o);         /* sliders: 128 */
const char *lo_option_label(int o, int v);   /* NULL for sliders */
int lo_option_default(int o);
int lo_option_weight(int o);         /* 0 nothing worth saying, 1 light, 2 medium, 3 heavy */
int lo_option_flags(int o);
int lo_option_why(int o);            /* LO_WHY_* with the values now */
/* What the option may wait for, whatever the values now: 1 << LO_WHY_* bits
 * (the launcher lists them under its help). */
int lo_option_needs(int o);
/* The value at which the option does nothing and costs nothing; -1 when the
 * game does not say (no "on now" count then). */
int lo_option_off_value(int o);

int lo_get(int o);
void lo_set(int o, int v);           /* clamped to the option's values */

/* The game's file, in the current directory (the launcher makes it the game
 * folder around these calls: the games' own code opens it by name). ss and
 * window_width: settings.toml's [video] supersampling and window_width (0
 * when absent), which some games start from when there is no file. Returns 1
 * read, 0 no file (defaults), -1 a file from a newer game: its values are
 * shown, lo_save refuses. */
int lo_load(int ss, int window_width);
int lo_save(void);                   /* 1 written */
void lo_defaults(int ss, int window_width);   /* every option at the game's default */
void lo_reset(int o, int ss, int window_width);   /* one option at what lo_defaults gives it */

int lo_profile_count(void);          /* profile 0 is Custom (no profile matches) */
const char *lo_profile_name(int p);
const char *lo_profile_help(int p);
int lo_profile_now(void);
void lo_profile_set(int p);
int lo_profile_for_gpu(void);        /* made for this PC's graphics card; 0: none */

/* Visual (games with LO_ROW_LOOK): 0 Original, 1 Enhanced. lo_look_values
 * writes the look's rows as text (for the launcher's ini) and returns its
 * length; lo_look_set(1, saved) brings that text back (NULL or "": the
 * game's Enhanced). */
int lo_look_now(void);
int lo_look_values(char *out, int size);
void lo_look_set(int enhanced, const char *saved);

#ifdef __cplusplus
}
#endif
