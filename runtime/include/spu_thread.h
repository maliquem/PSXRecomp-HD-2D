#ifndef PSXRECOMP_SPU_THREAD_H
#define PSXRECOMP_SPU_THREAD_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Maximum stereo frames per SPSC audio job (matches SPU block cap 2048). */
#define SPU_THREAD_MAX_FRAMES 2048
#define SPU_THREAD_RING_SLOTS 256u

typedef void (*SpuThreadSinkFn)(const int16_t *pcm, int frames, void *userdata);

typedef struct SpuAudioJob {
    int16_t samples[SPU_THREAD_MAX_FRAMES * 2];
    int     frames;
    int     compress;
    int     want;
    int     host_volume;        /* 0..100 */
    float   fade_g0;
    float   fade_g1;
    int     fade_frames;
} SpuAudioJob;

/* Start the dedicated SPU/WSOLA audio worker thread (no-op if PSX_SPU_THREAD=0
 * or already running). Returns 1 if active, 0 if disabled/failed. */
int spu_thread_start(SpuThreadSinkFn sink, void *userdata);

/* Drain all pending jobs synchronously and stop the worker thread. */
void spu_thread_stop(void);

/* Non-blocking SPSC publish from the emulation thread.
 * Returns 1 if enqueued, 0 if the worker is inactive or the ring is full
 * (caller should execute synchronously after flushing). */
int spu_thread_submit(const SpuAudioJob *job);

/* Wait until all queued SPSC jobs have finished processing. Call before
 * savestate load, audio reset, mode transitions, or shutdown. */
void spu_thread_flush_sync(void);

/* Observability. */
int spu_thread_active(void);
uint64_t spu_thread_jobs_processed(void);

#ifdef __cplusplus
}
#endif

#endif /* PSXRECOMP_SPU_THREAD_H */
