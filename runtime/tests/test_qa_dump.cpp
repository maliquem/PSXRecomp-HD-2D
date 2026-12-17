/*
 * test_qa_dump.cpp - End-to-end tests for agy-vision (--qa-dump) integration:
 *   1. CLI parsing (--state, --qa-dump, --qa-warmup, --qa-frames, --qa-audio-ms, --qa-headless)
 *   2. Full session FSM (WAIT_STATE -> WARMUP -> CAPTURE -> FINALIZE) emitting
 *      .rqabuf passes (native_1x, scene_raw, depth, scene_postfx, ui_plane, final),
 *      SPU IEEE Float32 pre-clamp WAV (audio/mixer_f32.wav), and manifest.json
 *   3. Real SPU multi-voice hot mix: verifies pre-clamp Float32 tap peak > 1.0f
 *      while int16_t PCM output saturates on the 16-bit mix bus
 *   4. Live verification with `agy-vision check-dump --manifest <dir>/manifest.json`
 *      asserting exit code 0 and `"overall_status": "PASSED"`.
 */

#include "qa_dump.h"
#include "spu.h"

#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <string>
#include <vector>

namespace fs = std::filesystem;

/* ---- Minimal extern stubs required by src/spu.c ---- */
static uint64_t g_test_cycle = 0;

extern "C" {
uint64_t s_frame_count = 0;
int g_golden_on = 0;

uint64_t psx_get_cycle_count(void) { return g_test_cycle; }
void audio_trace_pcm(int tap, const int16_t *stereo, int frames) {
    (void)tap; (void)stereo; (void)frames;
}
void audio_trace_event(uint16_t kind, uint32_t a, uint32_t b) {
    (void)kind; (void)a; (void)b;
}
void psx_irq_raise(uint32_t bit, uint32_t detail) {
    (void)bit; (void)detail;
}
bool spu_shadow_enabled(void) { return false; }
bool spu_shadow_active(void) { return false; }
void spu_shadow_reset(void) {}
void spu_shadow_process(int16_t *canon, int frames) {
    (void)canon; (void)frames;
}
void golden_spu_block(const int16_t *stereo, uint32_t frames) {
    (void)stereo; (void)frames;
}
} /* extern "C" */

static int g_checks = 0;
static int g_fails = 0;

#define CHECK(cond, msg)                                                       \
    do {                                                                       \
        ++g_checks;                                                            \
        if (!(cond)) {                                                         \
            ++g_fails;                                                         \
            std::fprintf(stderr, "FAIL [%s:%d]: %s\n", __FILE__, __LINE__, msg); \
        } else {                                                               \
            std::printf("ok:   %s\n", msg);                                    \
        }                                                                      \
    } while (0)

static std::string find_agy_vision_binary() {
    std::error_code ec;
    if (const char *env = std::getenv("AGY_VISION_BIN")) {
        if (env[0] != '\0' && fs::is_regular_file(env, ec)) {
            return std::string(env);
        }
    }
#if defined(_WIN32)
    if (const char *up = std::getenv("USERPROFILE")) {
        fs::path p = fs::path(up) / ".cargo" / "bin" / "agy-vision.exe";
        if (fs::is_regular_file(p, ec)) return p.string();
    }
    {
        fs::path p("C:\\Users\\raissa\\.cargo\\bin\\agy-vision.exe");
        if (fs::is_regular_file(p, ec)) return p.string();
    }
#else
    if (const char *home = std::getenv("HOME")) {
        fs::path p = fs::path(home) / ".cargo" / "bin" / "agy-vision";
        if (fs::is_regular_file(p, ec)) return p.string();
    }
#endif
    /* Fallback to PATH lookup. */
    if (const char *path_env = std::getenv("PATH")) {
#if defined(_WIN32)
        const char sep = ';';
        const char *exe_name = "agy-vision.exe";
#else
        const char sep = ':';
        const char *exe_name = "agy-vision";
#endif
        std::string paths(path_env);
        size_t pos = 0;
        while (pos < paths.size()) {
            size_t next = paths.find(sep, pos);
            std::string dir = (next == std::string::npos)
                ? paths.substr(pos)
                : paths.substr(pos, next - pos);
            if (!dir.empty()) {
                fs::path cand = fs::path(dir) / exe_name;
                if (fs::is_regular_file(cand, ec)) return cand.string();
            }
            if (next == std::string::npos) break;
            pos = next + 1;
        }
    }
    return std::string();
}

static int run_command_capture(const std::string &cmd, std::string &stdout_out) {
    stdout_out.clear();
#if defined(_WIN32)
    /* Windows cmd.exe /C strips outer quotes when both start and end are quoted,
     * so wrap the full command line in an extra pair of quotes. */
    std::string wrapped = "\"" + cmd + "\"";
    FILE *pipe = _popen(wrapped.c_str(), "r");
#else
    FILE *pipe = popen(cmd.c_str(), "r");
#endif
    if (!pipe) return -1;
    char buf[512];
    while (std::fgets(buf, sizeof(buf), pipe) != nullptr) {
        stdout_out += buf;
    }
#if defined(_WIN32)
    return _pclose(pipe);
#else
    int rc = pclose(pipe);
    return rc;
#endif
}

static void test_cli_parsing(const char *argv0) {
    const char *argv_disabled[] = { argv0, "--hidden-window" };
    CHECK(qa_dump_init_cli(2, argv_disabled) == 0, "CLI without --qa-dump leaves qa_dump disabled");
    CHECK(qa_dump_enabled() == 0, "qa_dump_enabled() == 0 when disabled");

    const char *argv_bad[] = { argv0, "--qa-dump", "out", "--qa-warmup", "notanumber" };
    CHECK(qa_dump_init_cli(5, argv_bad) < 0, "CLI rejects non-numeric --qa-warmup");

    const char *argv_zero[] = { argv0, "--qa-dump=out", "--qa-frames=0" };
    CHECK(qa_dump_init_cli(3, argv_zero) < 0, "CLI rejects --qa-frames=0");

    qa_dump_reset();
}

static void test_warmup0_telemetry_and_write_failure(const char *argv0) {
    std::error_code ec;
    const fs::path tmp_root = fs::temp_directory_path(ec) / "psxrecomp_qa_dump_regress";
    fs::remove_all(tmp_root, ec);

    /* 1. --qa-warmup=0 must preserve GL errors occurring on frame 0 even if
     *    qa_dump_set_telemetry_baseline() is invoked afterwards. */
    {
        const fs::path dump_dir = tmp_root / "warmup0";
        const std::string dump_arg = dump_dir.string();
        const char *argv[] = { argv0, "--qa-dump", dump_arg.c_str(), "--qa-frames=1", "--qa-audio-ms=0" };
        CHECK(qa_dump_init_cli(5, argv) == 1, "warmup=0 enters CAPTURE immediately");
        CHECK(qa_dump_phase() == QA_DUMP_CAPTURE, "warmup=0 phase is QA_DUMP_CAPTURE");

        /* Frame 0 GL error occurs before external baseline snapshot. */
        qa_dump_note_gl_error();
        qa_dump_set_telemetry_baseline(0u, 0u, 2u);
        qa_dump_update_telemetry(0u, 0u, 3u);

        std::vector<uint8_t> px(16u * 16u * 4u, 255u);
        CHECK(qa_dump_write_buffer(0u, RQA_SEM_FINAL, RQA_FMT_RGBA8_UNORM,
                                   16u, 16u, 64u, 1.0f, 0.0f, 1.0f,
                                   RQA_FLAG_TOP_LEFT_ORIGIN | RQA_FLAG_SRGB,
                                   px.data(), px.size()) == 0,
              "warmup=0 writes frame 0 final buffer");
        qa_dump_on_frame_presented();
        CHECK(qa_dump_finalize() == 0, "warmup=0 finalizes cleanly");

        std::ifstream mf(dump_dir / "manifest.json", std::ios::binary);
        std::string content((std::istreambuf_iterator<char>(mf)), std::istreambuf_iterator<char>());
        CHECK(content.find("\"validation_errors\": 1") != std::string::npos,
              "warmup=0 preserves frame-0 GL error in manifest telemetry");
        CHECK(content.find("\"audio_ring_underruns\": 1") != std::string::npos,
              "warmup=0 reports underrun delta in manifest telemetry");
        qa_dump_reset();
    }

    /* 2. Missing required 'final' buffer causes qa_dump_finalize() to fail. */
    {
        const fs::path dump_dir = tmp_root / "missing_final";
        const std::string dump_arg = dump_dir.string();
        const char *argv[] = { argv0, "--qa-dump", dump_arg.c_str(), "--qa-frames=1", "--qa-audio-ms=0" };
        CHECK(qa_dump_init_cli(5, argv) == 1, "missing_final session initialized");
        qa_dump_on_frame_presented();
        CHECK(qa_dump_finalize() < 0, "finalize fails when required 'final' buffer was not written");
        qa_dump_reset();
    }

    /* 3. Buffer write error causes qa_dump_finalize() to fail (no false exit 0). */
    {
        const fs::path dump_dir = tmp_root / "write_fail";
        const std::string dump_arg = dump_dir.string();
        const char *argv[] = { argv0, "--qa-dump", dump_arg.c_str(), "--qa-frames=1", "--qa-audio-ms=0" };
        CHECK(qa_dump_init_cli(5, argv) == 1, "write_fail session initialized");
        std::vector<uint8_t> px(16u * 16u * 4u, 255u);
        CHECK(qa_dump_write_buffer(0u, RQA_SEM_FINAL, RQA_FMT_RGBA8_UNORM,
                                   16u, 16u, 64u, 1.0f, 0.0f, 1.0f,
                                   RQA_FLAG_TOP_LEFT_ORIGIN | RQA_FLAG_SRGB,
                                   px.data(), 4u) < 0,
              "truncated payload fails qa_dump_write_buffer");
        CHECK(qa_dump_write_buffer(0u, RQA_SEM_FINAL, RQA_FMT_RGBA8_UNORM,
                                   16u, 16u, 64u, 1.0f, 0.0f, 1.0f,
                                   RQA_FLAG_TOP_LEFT_ORIGIN | RQA_FLAG_SRGB,
                                   px.data(), px.size()) == 0,
              "subsequent valid write still succeeds");
        qa_dump_on_frame_presented();
        CHECK(qa_dump_finalize() < 0, "finalize fails when any prior buffer write failed");
        qa_dump_reset();
    }

    fs::remove_all(tmp_root, ec);
}

static void test_full_dump_and_agy_vision(const char *argv0) {
    std::error_code ec;
    const fs::path tmp_root = fs::temp_directory_path(ec) / "psxrecomp_qa_dump_test";
    fs::remove_all(tmp_root, ec);
    const fs::path dump_dir = tmp_root / "dump_out";
    const fs::path fake_state = tmp_root / "wild_arms_2_town.pst";
    fs::create_directories(tmp_root, ec);
    {
        std::ofstream sf(fake_state, std::ios::binary);
        sf << "PSXSTATE";
    }

    const std::string dump_arg = dump_dir.string();
    const std::string state_arg = fake_state.string();
    const char *argv[] = {
        argv0,
        "--state", state_arg.c_str(),
        "--qa-dump", dump_arg.c_str(),
        "--qa-warmup=2",
        "--qa-frames", "2",
        "--qa-audio-ms=100",
        "--qa-headless"
    };

    const int argc_full = static_cast<int>(sizeof(argv) / sizeof(argv[0]));
    CHECK(qa_dump_init_cli(argc_full, argv) == 1, "qa_dump_init_cli enables session with all flags");
    CHECK(qa_dump_enabled() == 1, "qa_dump_enabled() == 1");
    CHECK(qa_dump_headless_requested() == 1, "--qa-headless parsed");
    CHECK(qa_dump_phase() == QA_DUMP_WAIT_STATE, "initial phase is WAIT_STATE when --state given");

    uint8_t *state_buf = nullptr;
    size_t state_sz = 0;
    CHECK(qa_dump_read_state_file(&state_buf, &state_sz) == 1 && state_sz == 8u,
          "qa_dump_read_state_file reads .pst bytes");
    std::free(state_buf);

    qa_dump_set_backend("opengl");
    qa_dump_set_scene_static(1);

    /* State loaded -> enters WARMUP (2 frames). */
    qa_dump_on_state_loaded();
    CHECK(qa_dump_phase() == QA_DUMP_WARMUP, "WAIT_STATE -> WARMUP after state load");

    uint32_t fidx = 99u;
    CHECK(qa_dump_wants_video_frame(&fidx) == 0, "no video capture during WARMUP");
    qa_dump_on_frame_presented();
    CHECK(qa_dump_phase() == QA_DUMP_WARMUP, "still WARMUP after 1/2 warmup frames");
    qa_dump_on_frame_presented();
    CHECK(qa_dump_phase() == QA_DUMP_CAPTURE, "WARMUP -> CAPTURE after 2/2 warmup frames");
    CHECK(qa_dump_take_need_baseline() == 1, "baseline flag set on transition to CAPTURE");
    CHECK(qa_dump_take_need_baseline() == 0, "baseline flag clears after take");

    /* Baseline telemetry at 5 underruns; capture stays at 5 -> delta must be 0. */
    qa_dump_set_telemetry_baseline(0u, 0u, 5u);
    qa_dump_update_telemetry(0u, 0u, 5u);

    /* Drive REAL SPU with pre-clamp tap active: clean continuous 440 Hz sine via CD input. */
    g_test_cycle = 0;
    spu_init();
    spu_set_preclamp_tap(qa_dump_spu_tap_cb, nullptr);
    spu_write(0x1F801DAAu, 0x8001u); /* SPU on + CD audio on */
    spu_write(0x1F801D80u, 0x3FFFu); /* main vol L = max direct */
    spu_write(0x1F801D82u, 0x3FFFu); /* main vol R = max direct */
    spu_write(0x1F801DB0u, 0x3FFFu); /* CD vol L */
    spu_write(0x1F801DB2u, 0x3FFFu); /* CD vol R */

    const int audio_frames = 6000; /* ~136 ms > 100 ms target */
    std::vector<int16_t> cd_sine(static_cast<size_t>(audio_frames) * 2u, 0);
    const double two_pi = 6.28318530717958647692;
    for (int i = 0; i < audio_frames; ++i) {
        double env = 1.0;
        if (i < 128) env = (double)i / 128.0;
        else if (i > audio_frames - 128) env = (double)(audio_frames - 1 - i) / 128.0;
        const double s = std::sin(two_pi * 440.0 * (double)i / 44100.0) * 0.25 * env;
        const int16_t v = static_cast<int16_t>(s * 32767.0);
        cd_sine[static_cast<size_t>(i) * 2u + 0u] = v;
        cd_sine[static_cast<size_t>(i) * 2u + 1u] = v;
    }
    /* Push and catch up in 1024-frame blocks so CD FIFO never overflows. */
    int pushed = 0;
    while (pushed < audio_frames) {
        int chunk = audio_frames - pushed;
        if (chunk > 1024) chunk = 1024;
        spu_cd_audio_push(cd_sine.data() + static_cast<size_t>(pushed) * 2u, chunk);
        g_test_cycle += static_cast<uint64_t>(chunk) * 768u;
        spu_catch_up();
        pushed += chunk;
    }
    CHECK(qa_dump_captured_audio_frames() == static_cast<uint64_t>(audio_frames),
          "SPU pre-clamp tap captured exact stereo frames during CAPTURE");

    /* Emit 2 clean synthetic frames (64x64) across all passes. */
    const uint32_t W = 64u, H = 64u;
    std::vector<uint8_t> scene(W * H * 4u, 0u);
    std::vector<uint8_t> ui(W * H * 4u, 0u);
    std::vector<uint8_t> final_img(W * H * 4u, 0u);
    std::vector<float> depth(W * H, 0.5f);

    for (uint32_t y = 0; y < H; ++y) {
        for (uint32_t x = 0; x < W; ++x) {
            const size_t o = ((size_t)y * W + x) * 4u;
            const uint8_t r = static_cast<uint8_t>(40u + (x * 160u) / W);
            const uint8_t g = static_cast<uint8_t>(50u + (y * 150u) / H);
            const uint8_t b = 120u;
            scene[o + 0] = r; scene[o + 1] = g; scene[o + 2] = b; scene[o + 3] = 255u;
            final_img[o + 0] = r; final_img[o + 1] = g; final_img[o + 2] = b; final_img[o + 3] = 255u;
            if (x >= 8u && x < 24u && y >= 8u && y < 24u) {
                ui[o + 0] = 220u; ui[o + 1] = 210u; ui[o + 2] = 40u; ui[o + 3] = 255u;
                final_img[o + 0] = 220u; final_img[o + 1] = 210u; final_img[o + 2] = 40u; final_img[o + 3] = 255u;
            }
            depth[(size_t)y * W + x] = 0.2f + 0.6f * ((float)y / (float)H);
        }
    }

    const char *graph[] = { "vram_draw", "present_compose", "bloom", "ui_composite", "present_swap" };
    qa_dump_set_frame_graph_order(graph, 5);

    for (uint32_t frame = 0; frame < 2u; ++frame) {
        CHECK(qa_dump_wants_video_frame(&fidx) == 1 && fidx == frame,
              "qa_dump_wants_video_frame returns expected frame index");
        const uint32_t color_flags = RQA_FLAG_TOP_LEFT_ORIGIN | RQA_FLAG_SRGB;
        CHECK(qa_dump_write_buffer(frame, RQA_SEM_NATIVE_1X, RQA_FMT_RGBA8_UNORM,
                                   W, H, W * 4u, 1.0f, 0.0f, 1.0f, color_flags,
                                   scene.data(), scene.size()) == 0,
              "write native_1x .rqabuf");
        CHECK(qa_dump_write_buffer(frame, RQA_SEM_SCENE_RAW, RQA_FMT_RGBA8_UNORM,
                                   W, H, W * 4u, 2.0f, 0.0f, 1.0f, color_flags,
                                   scene.data(), scene.size()) == 0,
              "write scene_raw .rqabuf");
        CHECK(qa_dump_write_buffer(frame, RQA_SEM_DEPTH, RQA_FMT_R32F,
                                   W, H, W * 4u, 2.0f, 0.0f, 1.0f, RQA_FLAG_TOP_LEFT_ORIGIN,
                                   depth.data(), depth.size() * sizeof(float)) == 0,
              "write depth .rqabuf");
        CHECK(qa_dump_write_buffer(frame, RQA_SEM_SCENE_POSTFX, RQA_FMT_RGBA8_UNORM,
                                   W, H, W * 4u, 2.0f, 0.0f, 1.0f, color_flags,
                                   scene.data(), scene.size()) == 0,
              "write scene_postfx .rqabuf");
        CHECK(qa_dump_write_buffer(frame, RQA_SEM_UI_PLANE, RQA_FMT_RGBA8_UNORM,
                                   W, H, W * 4u, 2.0f, 0.0f, 1.0f, color_flags,
                                   ui.data(), ui.size()) == 0,
              "write ui_plane .rqabuf");
        CHECK(qa_dump_write_buffer(frame, RQA_SEM_FINAL, RQA_FMT_RGBA8_UNORM,
                                   W, H, W * 4u, 2.0f, 0.0f, 1.0f, color_flags,
                                   final_img.data(), final_img.size()) == 0,
              "write final .rqabuf");
        qa_dump_on_frame_presented();
    }

    CHECK(qa_dump_wants_video_frame(&fidx) == 0, "no more video frames wanted after M frames");
    CHECK(qa_dump_is_ready_to_finalize() == 1, "ready to finalize once frames + audio target met");
    CHECK(qa_dump_finalize() == 0, "qa_dump_finalize writes WAV and manifest.json");
    spu_set_preclamp_tap(nullptr, nullptr);

    const fs::path manifest_path = dump_dir / "manifest.json";
    CHECK(fs::is_regular_file(manifest_path, ec), "manifest.json created");
    CHECK(fs::is_regular_file(dump_dir / "audio" / "mixer_f32.wav", ec), "audio/mixer_f32.wav created");
    CHECK(fs::is_regular_file(dump_dir / "frames" / "f0_scene_raw.rqabuf", ec), "f0_scene_raw.rqabuf created");
    CHECK(fs::is_regular_file(dump_dir / "frames" / "f0_scene_postfx.rqabuf", ec), "f0_scene_postfx.rqabuf created");
    CHECK(fs::is_regular_file(dump_dir / "frames" / "f0_ui_plane.rqabuf", ec), "f0_ui_plane.rqabuf created");
    CHECK(fs::is_regular_file(dump_dir / "frames" / "f0_final.rqabuf", ec), "f0_final.rqabuf created");
    CHECK(fs::is_regular_file(dump_dir / "frames" / "f1_final.rqabuf", ec), "f1_final.rqabuf created");

    /* Run real agy-vision check-dump over the generated manifest. */
    const std::string agy_bin = find_agy_vision_binary();
    CHECK(!agy_bin.empty(), "located agy-vision binary");
    if (!agy_bin.empty()) {
        std::string cmd = "\"" + agy_bin + "\" check-dump --manifest \"" + manifest_path.string() + "\"";
        std::string output;
        const int rc = run_command_capture(cmd, output);
        if (rc != 0) {
            std::fprintf(stderr, "agy-vision output (rc=%d):\n%s\n", rc, output.c_str());
        }
        CHECK(rc == 0, "agy-vision check-dump exited with code 0");
        const bool passed_json =
            output.find("\"passed\": true") != std::string::npos ||
            output.find("\"passed\":true") != std::string::npos ||
            output.find("\"overall_status\": \"PASSED\"") != std::string::npos ||
            output.find("\"overall_status\":\"PASSED\"") != std::string::npos;
        const bool no_failed_rules =
            output.find("\"failed_rules\": []") != std::string::npos ||
            output.find("\"failed_rules\":[]") != std::string::npos;
        if (!passed_json || !no_failed_rules) {
            std::fprintf(stderr, "agy-vision JSON did not report passed:\n%s\n", output.c_str());
        }
        CHECK(passed_json && no_failed_rules,
              "agy-vision check-dump reported passed=true with empty failed_rules");
    }

    qa_dump_reset();
    fs::remove_all(tmp_root, ec);
}

struct HotMixCapture {
    float max_abs_float = 0.0f;
    size_t frames = 0;
};

static void hot_mix_tap_cb(const float *lr, int frames, void *user) {
    HotMixCapture *cap = static_cast<HotMixCapture *>(user);
    for (int i = 0; i < frames * 2; ++i) {
        const float a = std::fabs(lr[i]);
        if (a > cap->max_abs_float) cap->max_abs_float = a;
    }
    cap->frames += static_cast<size_t>(frames);
}

static void test_spu_preclamp_hot_multivoice() {
    g_test_cycle = 0;
    spu_init();

    /* Stage loud looping ADPCM block at SPU RAM offset 0x1000.
     * Shift=0, Filter=0, all nibbles = +7 -> decodes to high positive PCM (~28672). */
    uint8_t *ram = spu_get_ram_ptr();
    CHECK(ram != nullptr, "spu_get_ram_ptr returns valid SPU RAM");
    for (uint32_t b = 0; b < 4u; ++b) {
        uint8_t *blk = ram + 0x1000u + b * 16u;
        blk[0] = 0x00u;                   /* shift=0, filter=0 */
        blk[1] = (b == 3u) ? 0x03u : 0x00u; /* loop on block 3 */
        std::memset(blk + 2, 0x77, 14);   /* +7 nibbles -> +28672 */
    }

    spu_write(0x1F801DAAu, 0x8000u); /* SPU on */
    spu_write(0x1F801D80u, 0x3FFFu); /* main vol L = max direct (+32766) */
    spu_write(0x1F801D82u, 0x3FFFu); /* main vol R = max direct (+32766) */

    /* Configure 4 identical voices at full volume to overdrive the 16-bit mix bus. */
    for (int v = 0; v < 4; ++v) {
        const uint32_t base = 0x1F801C00u + static_cast<uint32_t>(v) * 16u;
        spu_write(base + 0x0u, 0x3FFFu);      /* vol L = max direct */
        spu_write(base + 0x2u, 0x3FFFu);      /* vol R = max direct */
        spu_write(base + 0x4u, 0x1000u);      /* pitch 1.0 */
        spu_write(base + 0x6u, 0x1000u >> 3); /* start addr */
        spu_write(base + 0x8u, 0x000Fu);      /* fastest attack, sustain level max */
        spu_write(base + 0xAu, 0x0000u);
        spu_write(base + 0xEu, 0x1000u >> 3); /* repeat addr */
    }

    HotMixCapture cap{};
    spu_set_preclamp_tap(hot_mix_tap_cb, &cap);

    /* Key on voices 0..3 and advance 128 samples so ADSR reaches full level. */
    spu_write(0x1F801D88u, 0x000Fu);
    g_test_cycle += 768u * 128u;
    spu_catch_up();
    spu_set_preclamp_tap(nullptr, nullptr);

    int16_t pcm[128 * 2];
    const uint32_t popped = spu_output_pop(pcm, 128u);
    int32_t max_pcm = 0;
    for (uint32_t i = 0; i < popped * 2u; ++i) {
        const int32_t a = pcm[i] < 0 ? -static_cast<int32_t>(pcm[i]) : static_cast<int32_t>(pcm[i]);
        if (a > max_pcm) max_pcm = a;
    }

    std::printf("info: hot multi-voice tap peak=%.4f, int16 pcm peak=%d (frames=%zu)\n",
                cap.max_abs_float, (int)max_pcm, cap.frames);
    CHECK(cap.frames == 128u, "pre-clamp tap received all 128 rendered frames");
    CHECK(cap.max_abs_float > 1.0f, "pre-clamp Float32 tap exceeds 1.0f on hot multi-voice mix");
    CHECK(max_pcm >= 32765, "int16 PCM output saturates at 16-bit bus ceiling");
}

int main(int argc, char **argv) {
    const char *argv0 = (argc > 0 && argv && argv[0]) ? argv[0] : "qa_dump_test";
    test_cli_parsing(argv0);
    test_warmup0_telemetry_and_write_failure(argv0);
    test_full_dump_and_agy_vision(argv0);
    test_spu_preclamp_hot_multivoice();

    std::printf("qa_dump_test: %d checks, %d failed\n", g_checks, g_fails);
    return g_fails == 0 ? 0 : 1;
}
