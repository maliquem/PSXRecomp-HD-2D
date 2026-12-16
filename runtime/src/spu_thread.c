/* spu_thread.c — lock-free SPSC worker thread for SPU/WSOLA audio offload.
 *
 * Moves WSOLA time-compression (audio_turbo.c), music-tempo separation
 * (audio_music.c), fade/master-volume ramps, and host audio ring push off the
 * emulation thread. Guest SPU state remains strictly deterministic on the
 * emulation thread; this worker touches only host audio output state.
 *
 * Kill-switch: PSX_SPU_THREAD=0 disables the worker cleanly. */

#include "spu_thread.h"
#include "audio_turbo.h"

#include <stdatomic.h>
#include <stdlib.h>
#include <string.h>

#ifdef _WIN32
#  define WIN32_LEAN_AND_MEAN
#  include <windows.h>
#  include <process.h>
typedef SRWLOCK            st_mutex;
typedef CONDITION_VARIABLE st_cond;
typedef HANDLE             st_thread;
static void st_mtx_init(st_mutex *m) { InitializeSRWLock(m); }
static void st_mtx_lock(st_mutex *m) { AcquireSRWLockExclusive(m); }
static void st_mtx_unlock(st_mutex *m) { ReleaseSRWLockExclusive(m); }
static void st_cnd_init(st_cond *c) { InitializeConditionVariable(c); }
static void st_cnd_wait(st_cond *c, st_mutex *m) { SleepConditionVariableSRW(c, m, INFINITE, 0); }
static void st_cnd_signal(st_cond *c) { WakeConditionVariable(c); }
static void st_cnd_bcast(st_cond *c) { WakeAllConditionVariable(c); }
#else
#  include <pthread.h>
typedef pthread_mutex_t st_mutex;
typedef pthread_cond_t  st_cond;
typedef pthread_t       st_thread;
static void st_mtx_init(st_mutex *m) { pthread_mutex_init(m, NULL); }
static void st_mtx_lock(st_mutex *m) { pthread_mutex_lock(m); }
static void st_mtx_unlock(st_mutex *m) { pthread_mutex_unlock(m); }
static void st_cnd_init(st_cond *c) { pthread_cond_init(c, NULL); }
static void st_cnd_wait(st_cond *c, st_mutex *m) { pthread_cond_wait(c, m); }
static void st_cnd_signal(st_cond *c) { pthread_cond_signal(c); }
static void st_cnd_bcast(st_cond *c) { pthread_cond_broadcast(c); }
#endif

static SpuAudioJob   *s_ring = NULL;
static _Atomic uint32_t s_head;   /* consumer index (monotonic) */
static _Atomic uint32_t s_tail;   /* producer index (monotonic) */
static _Atomic uint32_t s_done;   /* jobs completely processed */
static _Atomic int      s_running;
static _Atomic int      s_quit;
static _Atomic int      s_worker_sleeping;
static _Atomic int      s_flush_waiting;
static _Atomic uint64_t s_jobs_processed;

static st_mutex         s_mtx;
static st_cond          s_wake_worker;
static st_cond          s_wake_flush;
static st_thread        s_worker;
static SpuThreadSinkFn  s_sink = NULL;
static void            *s_userdata = NULL;

static int16_t          s_out_buf[44100 * 2];

static void apply_gain_ramp(int16_t *pcm, int frames, float g0, float g1) {
    if (frames <= 0) return;
    const float inv = frames > 1 ? 1.0f / (float)(frames - 1) : 0.0f;
    for (int i = 0; i < frames; i++) {
        const float g = g0 + (g1 - g0) * ((float)i * inv);
        int32_t l = (int32_t)((float)pcm[i * 2 + 0] * g);
        int32_t r = (int32_t)((float)pcm[i * 2 + 1] * g);
        if (l > 32767) l = 32767; else if (l < -32768) l = -32768;
        if (r > 32767) r = 32767; else if (r < -32768) r = -32768;
        pcm[i * 2 + 0] = (int16_t)l;
        pcm[i * 2 + 1] = (int16_t)r;
    }
}

static void process_job(const SpuAudioJob *job) {
    int frames = job->frames;
    int16_t *obuf = s_out_buf;

    if (job->compress || at_backlog() > 0 || job->want >= 0) {
        at_push(job->samples, frames);
        frames = at_pull(s_out_buf, 44100, job->want > 0 ? job->want : 0, job->compress);
    } else {
        if (frames > SPU_THREAD_MAX_FRAMES) frames = SPU_THREAD_MAX_FRAMES;
        memcpy(s_out_buf, job->samples, (size_t)frames * 2u * sizeof(int16_t));
    }

    if (frames <= 0) return;

    if (job->fade_frames > 0) {
        int ramp = job->fade_frames < frames ? job->fade_frames : frames;
        apply_gain_ramp(obuf, ramp, job->fade_g0, job->fade_g1);
    }
    if (job->host_volume < 100) {
        const float g = (float)job->host_volume / 100.0f;
        apply_gain_ramp(obuf, frames, g, g);
    }

    if (s_sink) {
        s_sink(obuf, frames, s_userdata);
    }
}

static void worker_loop(void) {
    for (;;) {
        uint32_t head = atomic_load_explicit(&s_head, memory_order_relaxed);
        uint32_t tail = atomic_load_explicit(&s_tail, memory_order_acquire);
        if (head == tail) {
            if (atomic_load_explicit(&s_flush_waiting, memory_order_acquire)) {
                st_mtx_lock(&s_mtx);
                st_cnd_bcast(&s_wake_flush);
                st_mtx_unlock(&s_mtx);
            }
            if (atomic_load_explicit(&s_quit, memory_order_acquire))
                break;

            st_mtx_lock(&s_mtx);
            atomic_store_explicit(&s_worker_sleeping, 1, memory_order_seq_cst);
            tail = atomic_load_explicit(&s_tail, memory_order_seq_cst);
            if (head == tail && !atomic_load_explicit(&s_quit, memory_order_seq_cst)) {
                st_cnd_wait(&s_wake_worker, &s_mtx);
            }
            atomic_store_explicit(&s_worker_sleeping, 0, memory_order_relaxed);
            st_mtx_unlock(&s_mtx);
            continue;
        }

        const uint32_t slot = head & (SPU_THREAD_RING_SLOTS - 1u);
        process_job(&s_ring[slot]);
        atomic_store_explicit(&s_head, head + 1u, memory_order_release);
        atomic_fetch_add_explicit(&s_done, 1u, memory_order_release);
        atomic_fetch_add_explicit(&s_jobs_processed, 1u, memory_order_relaxed);
    }
}

#ifdef _WIN32
static unsigned __stdcall worker_entry(void *arg) {
    (void)arg;
    worker_loop();
    return 0;
}
#else
static void *worker_entry(void *arg) {
    (void)arg;
    worker_loop();
    return NULL;
}
#endif

int spu_thread_start(SpuThreadSinkFn sink, void *userdata) {
    if (atomic_load_explicit(&s_running, memory_order_acquire))
        return 1;
    const char *env = getenv("PSX_SPU_THREAD");
    if (env && env[0] == '0')
        return 0;

    if (!s_ring) {
        s_ring = (SpuAudioJob *)calloc(SPU_THREAD_RING_SLOTS, sizeof(SpuAudioJob));
        if (!s_ring) return 0;
    }

    s_sink = sink;
    s_userdata = userdata;
    atomic_store_explicit(&s_head, 0u, memory_order_relaxed);
    atomic_store_explicit(&s_tail, 0u, memory_order_relaxed);
    atomic_store_explicit(&s_done, 0u, memory_order_relaxed);
    atomic_store_explicit(&s_quit, 0, memory_order_relaxed);
    atomic_store_explicit(&s_worker_sleeping, 0, memory_order_relaxed);
    atomic_store_explicit(&s_flush_waiting, 0, memory_order_relaxed);
    atomic_store_explicit(&s_jobs_processed, 0u, memory_order_relaxed);
    st_mtx_init(&s_mtx);
    st_cnd_init(&s_wake_worker);
    st_cnd_init(&s_wake_flush);

#ifdef _WIN32
    uintptr_t h = _beginthreadex(NULL, 0, worker_entry, NULL, 0, NULL);
    if (!h) return 0;
    s_worker = (HANDLE)h;
#else
    if (pthread_create(&s_worker, NULL, worker_entry, NULL) != 0)
        return 0;
#endif
    atomic_store_explicit(&s_running, 1, memory_order_release);
    return 1;
}

void spu_thread_stop(void) {
    if (!atomic_load_explicit(&s_running, memory_order_acquire))
        return;
    spu_thread_flush_sync();
    st_mtx_lock(&s_mtx);
    atomic_store_explicit(&s_quit, 1, memory_order_seq_cst);
    st_cnd_bcast(&s_wake_worker);
    st_mtx_unlock(&s_mtx);

#ifdef _WIN32
    WaitForSingleObject(s_worker, INFINITE);
    CloseHandle(s_worker);
    s_worker = NULL;
#else
    pthread_join(s_worker, NULL);
#endif
    atomic_store_explicit(&s_running, 0, memory_order_release);
    free(s_ring);
    s_ring = NULL;
    s_sink = NULL;
    s_userdata = NULL;
}

int spu_thread_submit(const SpuAudioJob *job) {
    if (!job || !atomic_load_explicit(&s_running, memory_order_acquire))
        return 0;
    const uint32_t tail = atomic_load_explicit(&s_tail, memory_order_relaxed);
    const uint32_t head = atomic_load_explicit(&s_head, memory_order_acquire);
    if ((uint32_t)(tail - head) >= SPU_THREAD_RING_SLOTS)
        return 0; /* ring full */

    const uint32_t slot = tail & (SPU_THREAD_RING_SLOTS - 1u);
    s_ring[slot] = *job;
    atomic_store_explicit(&s_tail, tail + 1u, memory_order_seq_cst);
    if (atomic_load_explicit(&s_worker_sleeping, memory_order_seq_cst)) {
        st_mtx_lock(&s_mtx);
        st_cnd_signal(&s_wake_worker);
        st_mtx_unlock(&s_mtx);
    }
    return 1;
}

void spu_thread_flush_sync(void) {
    if (!atomic_load_explicit(&s_running, memory_order_acquire))
        return;
    const uint32_t target = atomic_load_explicit(&s_tail, memory_order_relaxed);
    if (atomic_load_explicit(&s_done, memory_order_acquire) == target)
        return;

    st_mtx_lock(&s_mtx);
    atomic_store_explicit(&s_flush_waiting, 1, memory_order_seq_cst);
    st_cnd_signal(&s_wake_worker);
    while (atomic_load_explicit(&s_done, memory_order_acquire) != target) {
        st_cnd_wait(&s_wake_flush, &s_mtx);
    }
    atomic_store_explicit(&s_flush_waiting, 0, memory_order_relaxed);
    st_mtx_unlock(&s_mtx);
}

int spu_thread_active(void) {
    return atomic_load_explicit(&s_running, memory_order_acquire);
}

uint64_t spu_thread_jobs_processed(void) {
    return atomic_load_explicit(&s_jobs_processed, memory_order_relaxed);
}
