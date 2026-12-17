/*
 * qa_dump.h - Deterministic agy-vision (--qa-dump) capture coordinator.
 *
 * Bridges CLI options (--state, --qa-dump, --qa-warmup, --qa-frames,
 * --qa-audio-ms, --qa-headless), GPU pass .rqabuf dumps, SPU IEEE Float32
 * pre-clamp audio capture, and manifest.json (schema_version: 1) emission.
 */

#ifndef PSXRECOMP_QA_DUMP_H
#define PSXRECOMP_QA_DUMP_H

#include <stddef.h>
#include <stdint.h>

#include "rqa_dump.h"

#ifdef __cplusplus
extern "C" {
#endif

typedef enum QaDumpPhase {
    QA_DUMP_OFF        = 0,
    QA_DUMP_WAIT_STATE = 1,
    QA_DUMP_WARMUP     = 2,
    QA_DUMP_CAPTURE    = 3,
    QA_DUMP_DONE       = 4,
    QA_DUMP_ERROR      = 5
} QaDumpPhase;

/* Parse CLI options via rqa_parse_cli_options and initialize dump directories.
 * Returns: 1 if --qa-dump is enabled, 0 if disabled, -1 on invalid args / I/O error. */
int qa_dump_init_cli(int argc, const char *const *argv);

/* Reset all internal state (intended for unit tests and clean teardown). */
void qa_dump_reset(void);

int qa_dump_enabled(void);
int qa_dump_headless_requested(void);
const char *qa_dump_state_path(void);
int qa_dump_phase(void);

void qa_dump_set_backend(const char *backend);
void qa_dump_set_scene_static(int is_static);

/* Read --state file bytes from disk (caller frees *out_data with free()).
 * Returns 1 on success, 0 on error (message printed to stderr). */
int qa_dump_read_state_file(uint8_t **out_data, size_t *out_size);

/* Savestate load lifecycle transitions. */
void qa_dump_on_state_loaded(void);
void qa_dump_on_state_failed(const char *reason);

/* Telemetry baseline (snapshotted on entry to CAPTURE) and live updates. */
int  qa_dump_take_need_baseline(void);
void qa_dump_set_telemetry_baseline(uint64_t validation_errors,
                                    uint64_t nan_vertex_rejections,
                                    uint64_t audio_ring_underruns);
void qa_dump_update_telemetry(uint64_t validation_errors,
                              uint64_t nan_vertex_rejections,
                              uint64_t audio_ring_underruns);
void qa_dump_note_gl_error(void);

/* Video pass capture hooks. */
int qa_dump_wants_video_frame(uint32_t *out_frame_index);
void qa_dump_set_frame_graph_order(const char *const *stages, size_t count);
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
                         size_t payload_size);
void qa_dump_on_frame_presented(void);

/* SPU Float32 pre-clamp audio tap callback (matches SpuPreclampTapFn). */
void qa_dump_spu_tap_cb(const float *interleaved_lr, int frames, void *user);
uint64_t qa_dump_captured_audio_frames(void);

/* Completion check and manifest + WAV finalization. */
int qa_dump_is_ready_to_finalize(void);
int qa_dump_finalize(void);

/* Helper for tests/tools: semantic enum -> canonical manifest name. */
const char *qa_dump_semantic_name(uint16_t semantic);

#ifdef __cplusplus
}
#endif

#endif /* PSXRECOMP_QA_DUMP_H */
