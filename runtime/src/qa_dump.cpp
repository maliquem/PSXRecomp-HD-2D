/*
 * qa_dump.cpp - Deterministic agy-vision (--qa-dump) capture coordinator.
 */

#define RQA_DUMP_IMPLEMENTATION
#include "qa_dump.h"

#include <atomic>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <map>
#include <mutex>
#include <string>
#include <vector>

#if defined(_WIN32)
#  ifndef WIN32_LEAN_AND_MEAN
#    define WIN32_LEAN_AND_MEAN
#  endif
#  include <windows.h>
#endif

namespace {

namespace fs = std::filesystem;

struct QaSessionState {
    std::mutex mtx;

    RqaCliOptions opts{};
    std::string state_path_str;
    std::string dump_dir_str;
    std::string frames_dir_str;
    std::string audio_dir_str;

    std::string project_id;
    std::string binary_path;
    std::string scene_id;
    std::string backend = "opengl";
    bool scene_static = false;

    std::atomic<int> phase{QA_DUMP_OFF};
    std::atomic<int> audio_recording{0};
    std::atomic<int> need_baseline{0};
    std::atomic<int> write_failed{0};

    uint32_t warmup_seen = 0;
    uint32_t captured_frames = 0;
    uint64_t target_audio_frames = 0;

    std::vector<std::string> frame_graph_order;
    std::map<uint32_t, std::map<std::string, std::string>> frames_map;

    std::mutex audio_mtx;
    std::vector<float> audio_samples; /* interleaved stereo float32 */
    std::atomic<uint64_t> audio_frames_count{0};

    /* Direct atomic GL error counter + baseline/latest external telemetry. */
    std::atomic<uint64_t> direct_gl_errors{0};
    uint64_t base_direct_gl_err = 0;

    uint64_t base_val_err = 0;
    uint64_t base_nan_rej = 0;
    uint64_t base_aud_underrun = 0;
    uint64_t cur_val_err = 0;
    uint64_t cur_nan_rej = 0;
    uint64_t cur_aud_underrun = 0;
};

QaSessionState &session() {
    static QaSessionState s;
    return s;
}

std::string json_escape(const std::string &in) {
    std::string out;
    out.reserve(in.size() + 8);
    for (unsigned char c : in) {
        switch (c) {
            case '"':  out += "\\\""; break;
            case '\\': out += "\\\\"; break;
            case '\b': out += "\\b";  break;
            case '\f': out += "\\f";  break;
            case '\n': out += "\\n";  break;
            case '\r': out += "\\r";  break;
            case '\t': out += "\\t";  break;
            default:
                if (c < 0x20u) {
                    char buf[8];
                    std::snprintf(buf, sizeof(buf), "\\u%04x", (unsigned)c);
                    out += buf;
                } else {
                    out.push_back(static_cast<char>(c));
                }
                break;
        }
    }
    return out;
}

std::string path_to_utf8(const fs::path &p) {
    auto u8 = p.u8string();
    return std::string(reinterpret_cast<const char *>(u8.data()), u8.size());
}

fs::path resolve_canonical_binary_fs_path(const char *argv0) {
    std::error_code ec;
#if defined(_WIN32)
    /* Prefer GetModuleFileNameW on Windows so non-ASCII paths stay lossless UTF-16 -> UTF-8. */
    wchar_t wbuf[32768];
    DWORD len = GetModuleFileNameW(nullptr, wbuf, (DWORD)(sizeof(wbuf) / sizeof(wbuf[0])));
    if (len > 0 && len < (DWORD)(sizeof(wbuf) / sizeof(wbuf[0]))) {
        fs::path p(wbuf);
        fs::path canon = fs::weakly_canonical(p, ec);
        if (!ec && !canon.empty()) return canon;
        return p;
    }
#endif
    if (argv0 && argv0[0] != '\0') {
        fs::path p(argv0);
        if (fs::exists(p, ec)) {
            fs::path canon = fs::weakly_canonical(p, ec);
            if (!ec && !canon.empty()) return canon;
            fs::path abs = fs::absolute(p, ec);
            if (!ec && !abs.empty()) return abs;
        }
    }
#if !defined(_WIN32)
    if (fs::exists("/proc/self/exe", ec)) {
        fs::path canon = fs::weakly_canonical("/proc/self/exe", ec);
        if (!ec && !canon.empty()) return canon;
    }
#endif
    if (argv0 && argv0[0] != '\0') {
        fs::path abs = fs::absolute(fs::path(argv0), ec);
        if (!ec && !abs.empty()) return abs;
        return fs::path(argv0);
    }
    return fs::path();
}

void enter_capture_locked(QaSessionState &s) {
    s.phase.store(QA_DUMP_CAPTURE, std::memory_order_release);
    s.base_direct_gl_err = s.direct_gl_errors.load(std::memory_order_acquire);
    s.base_val_err = 0;
    s.cur_val_err = 0;
    s.base_nan_rej = 0;
    s.cur_nan_rej = 0;
    s.base_aud_underrun = 0;
    s.cur_aud_underrun = 0;
    s.need_baseline.store(1, std::memory_order_release);
    {
        std::lock_guard<std::mutex> alk(s.audio_mtx);
        s.audio_samples.clear();
        s.audio_frames_count.store(0, std::memory_order_release);
    }
    s.audio_recording.store(1, std::memory_order_release);
}

} /* namespace */

extern "C" {

const char *qa_dump_semantic_name(uint16_t semantic) {
    switch (semantic) {
        case RQA_SEM_SCENE_RAW:    return "scene_raw";
        case RQA_SEM_DEPTH:        return "depth";
        case RQA_SEM_FOG_TRANS:    return "fog_trans";
        case RQA_SEM_AO_RAW:       return "ao_raw";
        case RQA_SEM_SCENE_POSTFX: return "scene_postfx";
        case RQA_SEM_UI_PLANE:     return "ui_plane";
        case RQA_SEM_FINAL:        return "final";
        case RQA_SEM_NATIVE_1X:    return "native_1x";
        default:                   return nullptr;
    }
}

void qa_dump_reset(void) {
    QaSessionState &s = session();
    std::lock_guard<std::mutex> lk(s.mtx);
    s.audio_recording.store(0, std::memory_order_release);
    s.phase.store(QA_DUMP_OFF, std::memory_order_release);
    s.need_baseline.store(0, std::memory_order_release);
    s.write_failed.store(0, std::memory_order_release);
    std::memset(&s.opts, 0, sizeof(s.opts));
    s.state_path_str.clear();
    s.dump_dir_str.clear();
    s.frames_dir_str.clear();
    s.audio_dir_str.clear();
    s.project_id.clear();
    s.binary_path.clear();
    s.scene_id.clear();
    s.backend = "opengl";
    s.scene_static = false;
    s.warmup_seen = 0;
    s.captured_frames = 0;
    s.target_audio_frames = 0;
    s.frame_graph_order.clear();
    s.frames_map.clear();
    {
        std::lock_guard<std::mutex> alk(s.audio_mtx);
        s.audio_samples.clear();
        s.audio_frames_count.store(0, std::memory_order_release);
    }
    s.direct_gl_errors.store(0, std::memory_order_release);
    s.base_direct_gl_err = 0;
    s.base_val_err = s.base_nan_rej = s.base_aud_underrun = 0;
    s.cur_val_err = s.cur_nan_rej = s.cur_aud_underrun = 0;
}

int qa_dump_init_cli(int argc, const char *const *argv) {
    qa_dump_reset();

    RqaCliOptions parsed{};
    const RqaResult rc = rqa_parse_cli_options(argc, argv, &parsed);
    if (rc != RQA_OK) {
        std::fprintf(stderr, "qa-dump: invalid CLI arguments (code=%d)\n", (int)rc);
        return -1;
    }

    QaSessionState &s = session();
    std::lock_guard<std::mutex> lk(s.mtx);
    s.opts = parsed;
    if (parsed.state_path && parsed.state_path[0] != '\0') {
        s.state_path_str = parsed.state_path;
        s.opts.state_path = s.state_path_str.c_str();
    }

    if (!parsed.enabled) {
        return 0;
    }

    if (parsed.qa_frames == 0u) {
        std::fprintf(stderr, "qa-dump: --qa-frames must be >= 1\n");
        return -1;
    }

    s.dump_dir_str = parsed.qa_dump_dir;
    s.opts.qa_dump_dir = s.dump_dir_str.c_str();

    fs::path root(s.dump_dir_str);
    fs::path frames_dir = root / "frames";
    fs::path audio_dir  = root / "audio";
    std::error_code ec;
    fs::create_directories(frames_dir, ec);
    if (ec) {
        std::fprintf(stderr, "qa-dump: failed to create frames dir '%s': %s\n",
                     frames_dir.string().c_str(), ec.message().c_str());
        return -1;
    }
    fs::create_directories(audio_dir, ec);
    if (ec) {
        std::fprintf(stderr, "qa-dump: failed to create audio dir '%s': %s\n",
                     audio_dir.string().c_str(), ec.message().c_str());
        return -1;
    }

    s.frames_dir_str = frames_dir.string();
    s.audio_dir_str  = audio_dir.string();

    const char *argv0 = (argc > 0 && argv && argv[0]) ? argv[0] : "";
    const fs::path bin_fs = resolve_canonical_binary_fs_path(argv0);
    s.binary_path = bin_fs.empty() ? std::string() : path_to_utf8(bin_fs);

    std::string proj_stem;
    if (!bin_fs.empty()) {
        proj_stem = path_to_utf8(bin_fs.stem());
    } else if (argv0[0] != '\0') {
        proj_stem = path_to_utf8(fs::path(argv0).stem());
    }
    s.project_id = proj_stem.empty() ? "PSXRecomp" : proj_stem;

    if (!s.state_path_str.empty()) {
        std::string stem = path_to_utf8(fs::path(s.state_path_str).stem());
        s.scene_id = stem.empty() ? "state" : stem;
    } else {
        s.scene_id = "boot";
    }

    s.target_audio_frames = (parsed.qa_audio_ms > 0u)
        ? (uint64_t)std::ceil((double)parsed.qa_audio_ms * 44.1)
        : 0u;

    if (!s.state_path_str.empty()) {
        s.phase.store(QA_DUMP_WAIT_STATE, std::memory_order_release);
    } else if (parsed.qa_warmup > 0u) {
        s.phase.store(QA_DUMP_WARMUP, std::memory_order_release);
    } else {
        enter_capture_locked(s);
    }

    return 1;
}

int qa_dump_enabled(void) {
    return session().phase.load(std::memory_order_acquire) != QA_DUMP_OFF ? 1 : 0;
}

int qa_dump_headless_requested(void) {
    QaSessionState &s = session();
    std::lock_guard<std::mutex> lk(s.mtx);
    return s.opts.qa_headless ? 1 : 0;
}

const char *qa_dump_state_path(void) {
    QaSessionState &s = session();
    std::lock_guard<std::mutex> lk(s.mtx);
    return s.state_path_str.empty() ? nullptr : s.state_path_str.c_str();
}

int qa_dump_phase(void) {
    return session().phase.load(std::memory_order_acquire);
}

void qa_dump_set_backend(const char *backend) {
    if (!backend || backend[0] == '\0') return;
    QaSessionState &s = session();
    std::lock_guard<std::mutex> lk(s.mtx);
    s.backend = backend;
}

void qa_dump_set_scene_static(int is_static) {
    QaSessionState &s = session();
    std::lock_guard<std::mutex> lk(s.mtx);
    s.scene_static = (is_static != 0);
}

int qa_dump_read_state_file(uint8_t **out_data, size_t *out_size) {
    if (!out_data || !out_size) return 0;
    *out_data = nullptr;
    *out_size = 0;

    std::string path;
    {
        QaSessionState &s = session();
        std::lock_guard<std::mutex> lk(s.mtx);
        path = s.state_path_str;
    }
    if (path.empty()) {
        std::fprintf(stderr, "qa-dump: --state path is empty\n");
        return 0;
    }

    std::ifstream in(path, std::ios::binary | std::ios::ate);
    if (!in.is_open()) {
        std::fprintf(stderr, "qa-dump: failed to open --state file '%s'\n", path.c_str());
        return 0;
    }
    const std::streampos end_pos = in.tellg();
    if (end_pos <= 0) {
        std::fprintf(stderr, "qa-dump: --state file '%s' is empty or unreadable\n", path.c_str());
        return 0;
    }
    const size_t sz = static_cast<size_t>(end_pos);
    uint8_t *buf = static_cast<uint8_t *>(std::malloc(sz));
    if (!buf) {
        std::fprintf(stderr, "qa-dump: out of memory reading --state file (%zu bytes)\n", sz);
        return 0;
    }
    in.seekg(0, std::ios::beg);
    if (!in.read(reinterpret_cast<char *>(buf), static_cast<std::streamsize>(sz))) {
        std::fprintf(stderr, "qa-dump: short read on --state file '%s'\n", path.c_str());
        std::free(buf);
        return 0;
    }
    *out_data = buf;
    *out_size = sz;
    return 1;
}

void qa_dump_on_state_loaded(void) {
    QaSessionState &s = session();
    std::lock_guard<std::mutex> lk(s.mtx);
    if (s.phase.load(std::memory_order_acquire) != QA_DUMP_WAIT_STATE) return;
    if (s.opts.qa_warmup > 0u) {
        s.warmup_seen = 0;
        s.phase.store(QA_DUMP_WARMUP, std::memory_order_release);
    } else {
        enter_capture_locked(s);
    }
}

void qa_dump_on_state_failed(const char *reason) {
    QaSessionState &s = session();
    s.audio_recording.store(0, std::memory_order_release);
    s.phase.store(QA_DUMP_ERROR, std::memory_order_release);
    std::fprintf(stderr, "qa-dump: failed to load --state: %s\n",
                 (reason && reason[0]) ? reason : "unknown error");
}

int qa_dump_take_need_baseline(void) {
    return session().need_baseline.exchange(0, std::memory_order_acq_rel);
}

void qa_dump_set_telemetry_baseline(uint64_t validation_errors,
                                    uint64_t nan_vertex_rejections,
                                    uint64_t audio_ring_underruns) {
    QaSessionState &s = session();
    std::lock_guard<std::mutex> lk(s.mtx);
    /* Do not fold direct_gl_errors here: enter_capture_locked() already snapshotted
     * base_direct_gl_err on CAPTURE entry so frame-0 GL errors are never swallowed. */
    s.base_val_err = validation_errors;
    s.base_nan_rej = nan_vertex_rejections;
    s.base_aud_underrun = audio_ring_underruns;
    s.cur_val_err = validation_errors;
    s.cur_nan_rej = nan_vertex_rejections;
    s.cur_aud_underrun = audio_ring_underruns;
}

void qa_dump_update_telemetry(uint64_t validation_errors,
                              uint64_t nan_vertex_rejections,
                              uint64_t audio_ring_underruns) {
    QaSessionState &s = session();
    std::lock_guard<std::mutex> lk(s.mtx);
    s.cur_val_err = validation_errors;
    s.cur_nan_rej = nan_vertex_rejections;
    s.cur_aud_underrun = audio_ring_underruns;
}

void qa_dump_note_gl_error(void) {
    session().direct_gl_errors.fetch_add(1, std::memory_order_relaxed);
}

int qa_dump_wants_video_frame(uint32_t *out_frame_index) {
    QaSessionState &s = session();
    if (s.phase.load(std::memory_order_acquire) != QA_DUMP_CAPTURE) return 0;
    std::lock_guard<std::mutex> lk(s.mtx);
    if (s.phase.load(std::memory_order_acquire) != QA_DUMP_CAPTURE) return 0;
    if (s.captured_frames >= s.opts.qa_frames) return 0;
    if (out_frame_index) *out_frame_index = s.captured_frames;
    return 1;
}

void qa_dump_set_frame_graph_order(const char *const *stages, size_t count) {
    if (!stages || count == 0) return;
    QaSessionState &s = session();
    std::lock_guard<std::mutex> lk(s.mtx);
    s.frame_graph_order.clear();
    s.frame_graph_order.reserve(count);
    for (size_t i = 0; i < count; ++i) {
        if (stages[i] && stages[i][0] != '\0') {
            s.frame_graph_order.emplace_back(stages[i]);
        }
    }
}

int qa_dump_write_buffer(uint32_t frame_index,
                         uint16_t semantic,
                         uint16_t pixel_format,
                         uint32_t width,
                         uint32_t height,
                         uint32_t row_pitch_bytes,
                         float scale_factor,
                         float depth_near,
                         float depth_far,
                         uint32_t flags,
                         const void *payload,
                         size_t payload_size) {
    const char *sem_name = qa_dump_semantic_name(semantic);
    QaSessionState &s = session();
    if (!sem_name || !payload || width == 0u || height == 0u) {
        if (s.phase.load(std::memory_order_acquire) == QA_DUMP_CAPTURE) {
            s.write_failed.store(1, std::memory_order_release);
        }
        return -1;
    }

    std::string frames_dir;
    {
        std::lock_guard<std::mutex> lk(s.mtx);
        if (s.phase.load(std::memory_order_acquire) != QA_DUMP_CAPTURE) return -1;
        frames_dir = s.frames_dir_str;
    }

    RqaBufHeader hdr{};
    const RqaResult ir = rqa_init_header(
        &hdr, width, height, row_pitch_bytes, pixel_format, semantic,
        frame_index, scale_factor, depth_near, depth_far, flags);
    if (ir != RQA_OK) {
        std::fprintf(stderr, "qa-dump: rqa_init_header failed (%d) for %s\n", (int)ir, sem_name);
        s.write_failed.store(1, std::memory_order_release);
        return -1;
    }

    char fname[96];
    std::snprintf(fname, sizeof(fname), "f%u_%s.rqabuf", (unsigned)frame_index, sem_name);
    const fs::path full_path = fs::path(frames_dir) / fname;
    const RqaResult wr = rqa_write_buf_file(full_path.string().c_str(), &hdr, payload, payload_size);
    if (wr != RQA_OK) {
        std::fprintf(stderr, "qa-dump: failed to write '%s' (%d)\n",
                     full_path.string().c_str(), (int)wr);
        s.write_failed.store(1, std::memory_order_release);
        return -1;
    }

    std::lock_guard<std::mutex> lk(s.mtx);
    s.frames_map[frame_index][sem_name] = std::string("frames/") + fname;
    return 0;
}

void qa_dump_on_frame_presented(void) {
    QaSessionState &s = session();
    const int p = s.phase.load(std::memory_order_acquire);
    if (p != QA_DUMP_WARMUP && p != QA_DUMP_CAPTURE) return;

    std::lock_guard<std::mutex> lk(s.mtx);
    const int cur = s.phase.load(std::memory_order_acquire);
    if (cur == QA_DUMP_WARMUP) {
        s.warmup_seen++;
        if (s.warmup_seen >= s.opts.qa_warmup) {
            enter_capture_locked(s);
        }
    } else if (cur == QA_DUMP_CAPTURE) {
        if (s.captured_frames < s.opts.qa_frames) {
            s.captured_frames++;
        }
    }
}

void qa_dump_spu_tap_cb(const float *interleaved_lr, int frames, void *user) {
    (void)user;
    if (!interleaved_lr || frames <= 0) return;
    QaSessionState &s = session();
    if (!s.audio_recording.load(std::memory_order_acquire)) return;

    std::lock_guard<std::mutex> alk(s.audio_mtx);
    if (!s.audio_recording.load(std::memory_order_relaxed)) return;
    const size_t n_floats = static_cast<size_t>(frames) * 2u;
    s.audio_samples.insert(s.audio_samples.end(), interleaved_lr, interleaved_lr + n_floats);
    s.audio_frames_count.fetch_add(static_cast<uint64_t>(frames), std::memory_order_release);
}

uint64_t qa_dump_captured_audio_frames(void) {
    return session().audio_frames_count.load(std::memory_order_acquire);
}

int qa_dump_is_ready_to_finalize(void) {
    QaSessionState &s = session();
    if (s.phase.load(std::memory_order_acquire) != QA_DUMP_CAPTURE) return 0;
    std::lock_guard<std::mutex> lk(s.mtx);
    if (s.phase.load(std::memory_order_acquire) != QA_DUMP_CAPTURE) return 0;
    if (s.captured_frames < s.opts.qa_frames) return 0;
    if (s.audio_frames_count.load(std::memory_order_acquire) < s.target_audio_frames) return 0;
    return 1;
}

int qa_dump_finalize(void) {
    QaSessionState &s = session();
    std::unique_lock<std::mutex> lk(s.mtx);
    const int cur = s.phase.load(std::memory_order_acquire);
    if (cur == QA_DUMP_DONE) return 0;
    if (cur == QA_DUMP_OFF || cur == QA_DUMP_ERROR) return -1;

    s.audio_recording.store(0, std::memory_order_release);

    if (s.write_failed.load(std::memory_order_acquire) != 0) {
        s.phase.store(QA_DUMP_ERROR, std::memory_order_release);
        std::fprintf(stderr, "qa-dump: aborting finalize after buffer write error\n");
        return -1;
    }
    for (uint32_t fi = 0; fi < s.opts.qa_frames; ++fi) {
        auto fit = s.frames_map.find(fi);
        if (fit == s.frames_map.end() || fit->second.find("final") == fit->second.end()) {
            s.phase.store(QA_DUMP_ERROR, std::memory_order_release);
            std::fprintf(stderr, "qa-dump: missing required 'final' buffer for frame %u\n",
                         (unsigned)fi);
            return -1;
        }
    }

    s.phase.store(QA_DUMP_DONE, std::memory_order_release);

    std::vector<float> audio_copy;
    {
        std::lock_guard<std::mutex> alk(s.audio_mtx);
        audio_copy = s.audio_samples;
    }

    const fs::path wav_path = fs::path(s.audio_dir_str) / "mixer_f32.wav";
    const size_t wav_frames = audio_copy.size() / 2u;
    const RqaResult wav_rc = rqa_write_wav_f32_stereo(
        wav_path.string().c_str(),
        44100u,
        wav_frames > 0 ? audio_copy.data() : nullptr,
        wav_frames);
    if (wav_rc != RQA_OK) {
        s.phase.store(QA_DUMP_ERROR, std::memory_order_release);
        std::fprintf(stderr, "qa-dump: failed to write '%s' (%d)\n",
                     wav_path.string().c_str(), (int)wav_rc);
        return -1;
    }

    const uint64_t gl_now = s.direct_gl_errors.load(std::memory_order_acquire);
    const uint64_t gl_delta = gl_now > s.base_direct_gl_err ? (gl_now - s.base_direct_gl_err) : 0u;
    const uint64_t ext_val = s.cur_val_err > s.base_val_err ? (s.cur_val_err - s.base_val_err) : 0u;
    const uint64_t cur_val = gl_delta + ext_val;
    const uint64_t cur_nan = s.cur_nan_rej > s.base_nan_rej ? (s.cur_nan_rej - s.base_nan_rej) : 0u;
    const uint64_t cur_und = s.cur_aud_underrun > s.base_aud_underrun
        ? (s.cur_aud_underrun - s.base_aud_underrun)
        : 0u;

    std::string json;
    json.reserve(4096);
    json += "{\n";
    json += "  \"schema_version\": 1,\n";
    json += "  \"project_id\": \"" + json_escape(s.project_id) + "\",\n";
    if (!s.binary_path.empty()) {
        json += "  \"binary_path\": \"" + json_escape(s.binary_path) + "\",\n";
    }
    json += "  \"scene_id\": \"" + json_escape(s.scene_id) + "\",\n";
    json += std::string("  \"scene_static\": ") + (s.scene_static ? "true" : "false") + ",\n";
    json += "  \"backend\": \"" + json_escape(s.backend) + "\",\n";

    json += "  \"frame_graph_order\": [";
    for (size_t i = 0; i < s.frame_graph_order.size(); ++i) {
        if (i > 0) json += ", ";
        json += "\"" + json_escape(s.frame_graph_order[i]) + "\"";
    }
    json += "],\n";

    json += "  \"telemetry\": {\n";
    json += "    \"validation_errors\": " + std::to_string(cur_val) + ",\n";
    json += "    \"nan_vertex_rejections\": " + std::to_string(cur_nan) + ",\n";
    json += "    \"audio_ring_underruns\": " + std::to_string(cur_und) + "\n";
    json += "  },\n";

    json += "  \"frames\": [\n";
    size_t f_idx = 0;
    for (const auto &kv : s.frames_map) {
        if (f_idx++ > 0) json += ",\n";
        json += "    {\n";
        json += "      \"frame_index\": " + std::to_string(kv.first) + ",\n";
        json += "      \"buffers\": {\n";
        size_t b_idx = 0;
        for (const auto &bkv : kv.second) {
            if (b_idx++ > 0) json += ",\n";
            json += "        \"" + json_escape(bkv.first) + "\": \"" + json_escape(bkv.second) + "\"";
        }
        json += "\n      }\n";
        json += "    }";
    }
    json += "\n  ],\n";

    json += "  \"audio\": {\n";
    json += "    \"wav_path\": \"audio/mixer_f32.wav\"\n";
    json += "  }\n";
    json += "}\n";

    const fs::path manifest_path = fs::path(s.dump_dir_str) / "manifest.json";
    const fs::path tmp_path = fs::path(s.dump_dir_str) / "manifest.json.tmp";
    std::ofstream out(tmp_path, std::ios::binary | std::ios::trunc);
    if (!out.is_open()) {
        s.phase.store(QA_DUMP_ERROR, std::memory_order_release);
        std::fprintf(stderr, "qa-dump: failed to open '%s' for writing\n",
                     tmp_path.string().c_str());
        return -1;
    }
    out.write(json.data(), static_cast<std::streamsize>(json.size()));
    out.close();
    if (!out) {
        std::error_code rm_ec;
        fs::remove(tmp_path, rm_ec);
        s.phase.store(QA_DUMP_ERROR, std::memory_order_release);
        std::fprintf(stderr, "qa-dump: failed to write '%s'\n",
                     tmp_path.string().c_str());
        return -1;
    }
    std::error_code ren_ec;
    fs::rename(tmp_path, manifest_path, ren_ec);
    if (ren_ec) {
        std::error_code rm_ec;
        fs::remove(manifest_path, rm_ec);
        ren_ec.clear();
        fs::rename(tmp_path, manifest_path, ren_ec);
        if (ren_ec) {
            fs::remove(tmp_path, rm_ec);
            s.phase.store(QA_DUMP_ERROR, std::memory_order_release);
            std::fprintf(stderr, "qa-dump: failed to rename '%s' -> '%s': %s\n",
                         tmp_path.string().c_str(), manifest_path.string().c_str(),
                         ren_ec.message().c_str());
            return -1;
        }
    }
    return 0;
}

} /* extern "C" */
