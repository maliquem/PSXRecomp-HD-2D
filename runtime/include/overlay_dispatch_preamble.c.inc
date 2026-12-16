#include "overlay_api.h"
#include "ws_cull_edge.h"   /* psx_ws_cull_bgez / psx_ws_clip_edge_x math */

/* ---- Overlay dispatch shim (inserted by compile_overlays.py) ----------- */
static OverlayCallbacks g_cbs;
static uint32_t s_pending_cycles;

/* Call-contract state (ABI v2): generated code reads/bumps the runtime's
 * bail state through these pointers (cpu_state.h PSX_OVERLAY_DLL_BUILD
 * branch).  They start at local dummies so a pre-init call can't fault. */
static int      s_bail_dummy;
static uint64_t s_ctr_dummy0, s_ctr_dummy1;
int      *g_psx_call_bail_p    = &s_bail_dummy;
uint64_t *g_psx_bail_first_p   = &s_ctr_dummy0;
uint64_t *g_psx_bail_resolved_p = &s_ctr_dummy1;
/* g_debug_last_store_pc (ABI v24): cpu_state.h maps the emitter's writes to
 * *g_psx_last_store_pc_p. The runtime reads the value in every build (memory.c
 * store filters, write attribution), so overlay_init points this at the host's
 * copy; the local one only catches a store made before init or on a NULL host. */
static uint32_t s_last_store_pc_local;
uint32_t *g_psx_last_store_pc_p = &s_last_store_pc_local;

#if defined(PSX_OVERLAY_TIER) && (PSX_OVERLAY_TIER >= 1) && !defined(__TINYC__)
#include "psx_fastmem.h"
#include "pgxp_fast.h"
/* Safe pre-init defaults so a call before overlay_init never dereferences NULL. */
static uint32_t        s_ovl_ram_mask_dummy      = 0x1FFFFFu;
static const uint32_t *g_ovl_ram_mask_p          = &s_ovl_ram_mask_dummy;
static PGXPFast        s_ovl_pgxp_fast_dummy;
static PGXPValue       s_ovl_pgxp_gpr_dummy[34];
static PGXPScalar      s_ovl_pgxp_gpr_s_dummy[34];
static uint32_t        s_ovl_pgxp_alu_mask_dummy = 0u;
static uint32_t        s_ovl_pgxp_mem_skip_dummy = 0xFFFFFFFFu;
static PGXPFast       *g_ovl_pgxp_fast_p         = &s_ovl_pgxp_fast_dummy;
static PGXPValue      *g_ovl_pgxp_gpr_p          = s_ovl_pgxp_gpr_dummy;
static PGXPScalar     *g_ovl_pgxp_gpr_s_p        = s_ovl_pgxp_gpr_s_dummy;
static const uint32_t *g_ovl_pgxp_alu_mask_p     = &s_ovl_pgxp_alu_mask_dummy;
static const uint32_t *g_ovl_pgxp_mem_skip_p     = &s_ovl_pgxp_mem_skip_dummy;
/* Safe closed defaults for ABI v33 store / I-Cache / load / slice / edge gates. */
static uint8_t        *s_ovl_fastmem_base_dummy  = NULL;
static uint8_t        **g_ovl_fastmem_base_p     = &s_ovl_fastmem_base_dummy;
static uint32_t        s_ovl_cyc_batch_dummy     = 0u;
static uint32_t        s_ovl_cyc_limit_dummy     = 0u;
static uint32_t        s_ovl_cyc_gate_dummy      = 32u;
static uint64_t        s_ovl_cycle_count_dummy   = 0u;
static uint64_t        s_ovl_next_svc_dummy      = 0u;
static int             s_ovl_frozen_dummy        = 1;
static uint32_t       *g_ovl_cyc_batch_p         = &s_ovl_cyc_batch_dummy;
static uint32_t       *g_ovl_cyc_batch_limit_p   = &s_ovl_cyc_limit_dummy;
static const uint32_t *g_ovl_cyc_gate_p          = &s_ovl_cyc_gate_dummy;
static uint64_t       *g_ovl_cycle_count_p       = &s_ovl_cycle_count_dummy;
static const uint64_t *g_ovl_next_service_cycle_p = &s_ovl_next_svc_dummy;
static const int      *g_ovl_guest_time_frozen_p = &s_ovl_frozen_dummy;
static int             s_ovl_ls_mode_dummy       = 1;
static volatile int    s_ovl_ds_rec_dummy        = 0;
static int             s_ovl_precise_slice_dummy = 1;
static const int      *g_ovl_ls_mode_p           = &s_ovl_ls_mode_dummy;
static const volatile int *g_ovl_ds_recording_p  = &s_ovl_ds_rec_dummy;
static const int      *g_ovl_precise_slice_p     = &s_ovl_precise_slice_dummy;
static uint32_t        s_ovl_mem_gate_dummy      = 1u;
static uint64_t        s_ovl_store_cnt_dummy     = 0u;
static int             s_ovl_track_store_dummy   = 0;
static uint32_t        s_ovl_last_st_a_dummy     = 0u;
static uint32_t        s_ovl_last_st_v_dummy     = 0u;
static const uint32_t *g_ovl_mem_gate_p          = &s_ovl_mem_gate_dummy;
static const uint8_t  *g_ovl_store_page_p        = NULL;
static const uint32_t *g_ovl_text_line_bitmap_p  = NULL;
static uint64_t       *g_ovl_guest_store_count_p = &s_ovl_store_cnt_dummy;
static const int      *g_ovl_track_last_store_p  = &s_ovl_track_store_dummy;
static uint32_t       *g_ovl_last_store_addr_p   = &s_ovl_last_st_a_dummy;
static uint32_t       *g_ovl_last_store_val_p    = &s_ovl_last_st_v_dummy;
static void          (*g_ovl_psx_write_word_fn)(uint32_t, uint32_t) = NULL;
static void          (*g_ovl_psx_write_half_fn)(uint32_t, uint16_t) = NULL;
static void          (*g_ovl_psx_write_byte_fn)(uint32_t, uint8_t)  = NULL;
static uint32_t        s_ovl_icache_tv_dummy[1024];
static uint8_t         s_ovl_icache_skip_dummy   = 0u;
static const uint32_t *g_ovl_icache_tv_p         = s_ovl_icache_tv_dummy;
static const uint8_t  *g_ovl_icache_turbo_skip_p = &s_ovl_icache_skip_dummy;
static uint32_t        s_ovl_u32_one_dummy       = 1u;
static uint32_t        s_ovl_u32_zero_dummy      = 0u;
static int             s_ovl_int_one_dummy       = 1;
static int             s_ovl_int_zero_dummy      = 0;
static uint32_t        s_ovl_maint_dummy         = 0u;
static const uint32_t *g_ovl_i_stat_p            = &s_ovl_u32_one_dummy;
static const uint32_t *g_ovl_i_mask_p            = &s_ovl_u32_one_dummy;
static uint32_t       *g_ovl_irq_fast_maint_p    = &s_ovl_maint_dummy;
static const int      *g_ovl_in_exception_p      = &s_ovl_int_zero_dummy;
static const int      *g_ovl_defer_switch_p      = &s_ovl_int_zero_dummy;
static const int      *g_ovl_netplay_seen_p      = &s_ovl_int_zero_dummy;
static const int      *g_ovl_ls_suppress_p       = &s_ovl_int_zero_dummy;
static const uint32_t *g_ovl_dirty_resume_p      = &s_ovl_u32_zero_dummy;
static const int      *g_ovl_idle_skip_p         = &s_ovl_int_zero_dummy;
static const int      *g_ovl_idle_area_count_p   = &s_ovl_int_zero_dummy;
static const uint32_t *g_ovl_idle_area_sites_p   = &s_ovl_u32_zero_dummy;
static const int      *g_ovl_in_shadow_p         = &s_ovl_int_one_dummy;
static const int      *g_ovl_suppress_irq_p      = &s_ovl_int_zero_dummy;
static const uint32_t *g_ovl_irq_budget_p        = &s_ovl_u32_zero_dummy;

/* True when pending cycles plus `add` reach the next device service deadline
 * (or the deadline is uncomputed / 0). Used by non-lean direct/B2 helpers and
 * overlay store cycle barrier; PSX_LN_* uses the register budget _psx_rem. */
static inline __attribute__((always_inline)) int ovl_deadline_due(uint64_t add) {
    const uint64_t pend = (uint64_t)*g_ovl_cyc_batch_p + add;
    if (pend == 0u) return 0;
    const uint64_t next = *g_ovl_next_service_cycle_p;
    return next == 0u || (*g_ovl_cycle_count_p + pend) >= next;
}
static inline __attribute__((always_inline)) int ovl_b2_due(uint32_t add) {
    return ((*g_ovl_cyc_gate_p | (uint32_t)*g_ovl_guest_time_frozen_p | s_pending_cycles) != 0u) ||
           ovl_deadline_due(add);
}
/* Remaining cycle budget strictly before the next device service deadline
 * (0 when gate/frozen/pending is active or deadline is reached/uncomputed,
 * clamped to 0x7FFFFFFF so callers can check _psx_lc >= _psx_rem in 32 bits
 * with a single register compare). */
static PSX_PRESERVE_MOST __attribute__((noinline)) uint32_t ovl_refresh_rem_pm(void) {
    if (PSX_UNLIKELY((*g_ovl_cyc_gate_p | (uint32_t)*g_ovl_guest_time_frozen_p | s_pending_cycles) != 0u))
        return 0u;
    const uint64_t next = *g_ovl_next_service_cycle_p;
    const uint64_t now_total = *g_ovl_cycle_count_p + (uint64_t)*g_ovl_cyc_batch_p;
    if (PSX_UNLIKELY(next == 0u || now_total >= next)) return 0u;
    const uint64_t diff = next - now_total;
    return diff > 0x7FFFFFFFuLL ? 0x7FFFFFFFu : (uint32_t)diff;
}
static PSX_COLD_HELPER void ovl_flush_cycles_cold(void) {
    const uint32_t cycles = s_pending_cycles;
    const uint32_t b = *g_ovl_cyc_batch_p;
    s_pending_cycles = 0u;
    if ((cycles | b) == 0u || !g_cbs.cpu_charge) return;
    if (cycles == 0u && (*g_ovl_cyc_gate_p | (uint32_t)*g_ovl_guest_time_frozen_p) == 0u) {
        const uint64_t cyc = *g_ovl_cycle_count_p;
        const uint64_t next = *g_ovl_next_service_cycle_p;
        if (next != 0u && cyc + (uint64_t)b < next) {
            *g_ovl_cycle_count_p = cyc + (uint64_t)b;
            *g_ovl_cyc_batch_p = 0u;
            *g_ovl_cyc_batch_limit_p = 0u;
            return;
        }
    }
    g_cbs.cpu_charge(cycles);
}
static inline __attribute__((always_inline)) void ovl_flush_cycles_inline(void) {
    if (PSX_UNLIKELY((s_pending_cycles | *g_ovl_cyc_batch_p) != 0u)) ovl_flush_cycles_cold();
}
static inline __attribute__((always_inline)) void ovl_flush_if_due(void) {
    if (PSX_UNLIKELY(s_pending_cycles != 0u || ovl_deadline_due(0u))) ovl_flush_cycles_cold();
}
static PSX_COLD_HELPER void ovl_cyc_charge_cold(uint32_t n) {
    if (PSX_UNLIKELY(s_pending_cycles != 0u)) {
        const uint32_t p = s_pending_cycles;
        s_pending_cycles = 0u;
        if (g_cbs.cpu_charge) g_cbs.cpu_charge(p);
    }
    if (g_cbs.cpu_charge) g_cbs.cpu_charge(n);
}
static inline __attribute__((always_inline)) void ovl_ln_publish(uint32_t n) {
    const uint32_t prior = *g_ovl_cyc_batch_p, sum = prior + n;
    if (PSX_LIKELY((*g_ovl_cyc_gate_p == 0u) & (sum >= prior)))
        *g_ovl_cyc_batch_p = sum;
    else
        ovl_cyc_charge_cold(n);
}
static inline __attribute__((always_inline)) void ovl_cyc_charge_inline(uint32_t c) {
    if (c) ovl_ln_publish(c);
}
static inline __attribute__((always_inline)) int ovl_cyc_charge_quiet(uint32_t cycles) {
    const uint32_t prior = *g_ovl_cyc_batch_p, sum = prior + cycles;
    if (PSX_LIKELY((*g_ovl_cyc_gate_p == 0u) & (sum >= prior))) {
        *g_ovl_cyc_batch_p = sum;
        return 1;
    }
    return 0;
}
static PSX_COLD_HELPER uint32_t ovl_charge_check_pm(void) {
    if (PSX_UNLIKELY(*g_ovl_cyc_gate_p != 0u)) return 0xFFFFFFFFu;
    return ovl_refresh_rem_pm();
}
static PSX_COLD_HELPER uint32_t ovl_charge_cold_lc(uint32_t lc, uint32_t c) {
    if (lc) ovl_ln_publish(lc);
    ovl_cyc_charge_cold(c);
    return ovl_refresh_rem_pm();
}
#endif

PSX_OVERLAY_EXPORT void overlay_flush_cycles(void) {
#if defined(PSX_OVERLAY_TIER) && (PSX_OVERLAY_TIER >= 1) && !defined(__TINYC__)
    ovl_flush_cycles_inline();
#else
    uint32_t cycles = s_pending_cycles;
    s_pending_cycles = 0;
    if (cycles && g_cbs.cpu_charge) g_cbs.cpu_charge(cycles);
#endif
}

PSX_OVERLAY_EXPORT int overlay_abi(void) {
    return PSX_OVERLAY_ABI_VERSION | (PSX_OVERLAY_FLAVOR << 16);
}

PSX_OVERLAY_EXPORT void overlay_init(const OverlayCallbacks *cbs) {
    g_cbs = *cbs;
    if (g_cbs.call_bail_flag) g_psx_call_bail_p    = g_cbs.call_bail_flag;
    if (g_cbs.bail_first)     g_psx_bail_first_p   = g_cbs.bail_first;
    if (g_cbs.bail_resolved)  g_psx_bail_resolved_p = g_cbs.bail_resolved;
    g_psx_last_store_pc_p = g_cbs.last_store_pc ? g_cbs.last_store_pc
                                                : &s_last_store_pc_local;
#if defined(PSX_OVERLAY_TIER) && (PSX_OVERLAY_TIER >= 1) && !defined(__TINYC__)
    g_ovl_ram_mask_p = g_cbs.ram_mask_ptr ? g_cbs.ram_mask_ptr : &s_ovl_ram_mask_dummy;
    if (g_cbs.pgxp_fast_ptr && g_cbs.pgxp_gpr_ptr && g_cbs.pgxp_gpr_s_ptr) {
        g_ovl_pgxp_fast_p  = g_cbs.pgxp_fast_ptr;
        g_ovl_pgxp_gpr_p   = g_cbs.pgxp_gpr_ptr;
        g_ovl_pgxp_gpr_s_p = g_cbs.pgxp_gpr_s_ptr;
    } else {
        g_ovl_pgxp_fast_p  = &s_ovl_pgxp_fast_dummy;
        g_ovl_pgxp_gpr_p   = s_ovl_pgxp_gpr_dummy;
        g_ovl_pgxp_gpr_s_p = s_ovl_pgxp_gpr_s_dummy;
    }
    g_ovl_pgxp_alu_mask_p = g_cbs.pgxp_alu_mask_ptr ? g_cbs.pgxp_alu_mask_ptr
                                                    : &s_ovl_pgxp_alu_mask_dummy;
    g_ovl_pgxp_mem_skip_p = g_cbs.pgxp_mem_skip_ptr ? g_cbs.pgxp_mem_skip_ptr
                                                    : &s_ovl_pgxp_mem_skip_dummy;
    g_ovl_fastmem_base_p = g_cbs.fastmem_base_ptr ? g_cbs.fastmem_base_ptr
                                                  : &s_ovl_fastmem_base_dummy;
    if (g_cbs.cyc_batch_ptr && g_cbs.cyc_batch_limit_ptr && g_cbs.cyc_gate_ptr &&
        g_cbs.cycle_count_ptr && g_cbs.next_service_cycle_ptr && g_cbs.guest_time_frozen_ptr) {
        g_ovl_cyc_batch_p          = g_cbs.cyc_batch_ptr;
        g_ovl_cyc_batch_limit_p    = g_cbs.cyc_batch_limit_ptr;
        g_ovl_cyc_gate_p           = g_cbs.cyc_gate_ptr;
        g_ovl_cycle_count_p        = g_cbs.cycle_count_ptr;
        g_ovl_next_service_cycle_p = g_cbs.next_service_cycle_ptr;
        g_ovl_guest_time_frozen_p  = g_cbs.guest_time_frozen_ptr;
    } else {
        g_ovl_cyc_batch_p          = &s_ovl_cyc_batch_dummy;
        g_ovl_cyc_batch_limit_p    = &s_ovl_cyc_limit_dummy;
        g_ovl_cyc_gate_p           = &s_ovl_cyc_gate_dummy;
        g_ovl_cycle_count_p        = &s_ovl_cycle_count_dummy;
        g_ovl_next_service_cycle_p = &s_ovl_next_svc_dummy;
        g_ovl_guest_time_frozen_p  = &s_ovl_frozen_dummy;
    }
    if (g_cbs.ls_mode_ptr && g_cbs.ds_recording_ptr && g_cbs.fastmem_base_ptr && g_cbs.ram_mask_ptr) {
        g_ovl_ls_mode_p      = g_cbs.ls_mode_ptr;
        g_ovl_ds_recording_p = g_cbs.ds_recording_ptr;
    } else {
        g_ovl_ls_mode_p      = &s_ovl_ls_mode_dummy;
        g_ovl_ds_recording_p = &s_ovl_ds_rec_dummy;
    }
    g_ovl_precise_slice_p = g_cbs.precise_slice_ptr ? g_cbs.precise_slice_ptr
                                                    : &s_ovl_precise_slice_dummy;
    if (g_cbs.mem_gate_ptr && g_cbs.fastmem_base_ptr && g_cbs.ram_mask_ptr &&
        g_cbs.store_page_table && g_cbs.text_line_bitmap &&
        g_cbs.guest_store_count_ptr && g_cbs.track_last_store_ptr &&
        g_cbs.last_store_addr_ptr && g_cbs.last_store_val_ptr &&
        g_cbs.psx_write_word_fn && g_cbs.psx_write_half_fn && g_cbs.psx_write_byte_fn) {
        g_ovl_mem_gate_p          = g_cbs.mem_gate_ptr;
        g_ovl_store_page_p        = g_cbs.store_page_table;
        g_ovl_text_line_bitmap_p  = g_cbs.text_line_bitmap;
        g_ovl_guest_store_count_p = g_cbs.guest_store_count_ptr;
        g_ovl_track_last_store_p  = g_cbs.track_last_store_ptr;
        g_ovl_last_store_addr_p   = g_cbs.last_store_addr_ptr;
        g_ovl_last_store_val_p    = g_cbs.last_store_val_ptr;
        g_ovl_psx_write_word_fn   = g_cbs.psx_write_word_fn;
        g_ovl_psx_write_half_fn   = g_cbs.psx_write_half_fn;
        g_ovl_psx_write_byte_fn   = g_cbs.psx_write_byte_fn;
    } else {
        g_ovl_mem_gate_p          = &s_ovl_mem_gate_dummy;
        g_ovl_psx_write_word_fn   = NULL;
        g_ovl_psx_write_half_fn   = NULL;
        g_ovl_psx_write_byte_fn   = NULL;
    }
    if (g_cbs.icache_tv_ptr && g_cbs.icache_turbo_skip_ptr) {
        g_ovl_icache_tv_p         = g_cbs.icache_tv_ptr;
        g_ovl_icache_turbo_skip_p = g_cbs.icache_turbo_skip_ptr;
    } else {
        for (int _i = 0; _i < 1024; _i++) s_ovl_icache_tv_dummy[_i] = 1u;
        g_ovl_icache_tv_p         = s_ovl_icache_tv_dummy;
        g_ovl_icache_turbo_skip_p = &s_ovl_icache_skip_dummy;
    }
    if (g_cbs.i_stat_ptr && g_cbs.i_mask_ptr && g_cbs.irq_fast_maint_ptr &&
        g_cbs.guest_time_frozen_ptr && g_cbs.in_exception_ptr &&
        g_cbs.defer_switch_pending_ptr && g_cbs.netplay_seen_ptr &&
        g_cbs.ls_suppress_record_ptr && g_cbs.dirty_safe_resume_pc_ptr &&
        g_cbs.idle_skip_enabled_ptr && g_cbs.idle_area_count_ptr &&
        g_cbs.idle_area_sites_ptr && g_cbs.in_shadow_ptr &&
        g_cbs.suppress_irq_ptr && g_cbs.irq_budget_cycles_ptr) {
        g_ovl_i_stat_p          = g_cbs.i_stat_ptr;
        g_ovl_i_mask_p          = g_cbs.i_mask_ptr;
        g_ovl_irq_fast_maint_p  = g_cbs.irq_fast_maint_ptr;
        g_ovl_in_exception_p    = g_cbs.in_exception_ptr;
        g_ovl_defer_switch_p    = g_cbs.defer_switch_pending_ptr;
        g_ovl_netplay_seen_p    = g_cbs.netplay_seen_ptr;
        g_ovl_ls_suppress_p     = g_cbs.ls_suppress_record_ptr;
        g_ovl_dirty_resume_p    = g_cbs.dirty_safe_resume_pc_ptr;
        g_ovl_idle_skip_p       = g_cbs.idle_skip_enabled_ptr;
        g_ovl_idle_area_count_p = g_cbs.idle_area_count_ptr;
        g_ovl_idle_area_sites_p = g_cbs.idle_area_sites_ptr;
        g_ovl_in_shadow_p       = g_cbs.in_shadow_ptr;
        g_ovl_suppress_irq_p    = g_cbs.suppress_irq_ptr;
        g_ovl_irq_budget_p      = g_cbs.irq_budget_cycles_ptr;
    } else {
        g_ovl_in_shadow_p       = &s_ovl_int_one_dummy;
    }
#endif
}

void psx_dispatch_call(CPUState *cpu, uint32_t addr, uint32_t ra) {
    overlay_flush_cycles();
    (void)ra;
    g_cbs.dispatch_call(cpu, addr, cpu->gpr[31]);
}
void psx_check_interrupts(CPUState *cpu) {
    overlay_flush_cycles();
    g_cbs.check_interrupts(cpu);
}
void psx_check_interrupts_at(CPUState *cpu, uint32_t resume_pc) {
    overlay_flush_cycles();
    if (g_cbs.check_interrupts_at) g_cbs.check_interrupts_at(cpu, resume_pc);
    else g_cbs.check_interrupts(cpu);
}
/* The CPU charge (psx_cycles.h): overlay code is guest CPU work, so its
 * charges accumulate here raw and publish through cpu_charge, the host's
 * psx_cpu_charge, which applies [timing] guest_cycle_scale exactly as it does
 * for native code. psx_advance_cycles is kept as the same accumulator for
 * code generated before the emitter named the CPU charge. */
void psx_cpu_charge(uint32_t cycles) {
#if defined(PSX_OVERLAY_TIER) && (PSX_OVERLAY_TIER >= 1) && !defined(__TINYC__)
    if (cycles) ovl_ln_publish(cycles);
    return;
#endif
    if (cycles > UINT32_MAX - s_pending_cycles) overlay_flush_cycles();
    s_pending_cycles += cycles;
}
void psx_advance_cycles(uint32_t cycles) { psx_cpu_charge(cycles); }
void gte_execute(CPUState *cpu, uint32_t cmd) {
    overlay_flush_cycles();
    g_cbs.gte_execute(cpu, cmd);
}
int psx_syscall(CPUState *cpu, uint32_t code) {
    overlay_flush_cycles();
    return g_cbs.psx_syscall(cpu, code);
}
void psx_native_bad_entry(CPUState *cpu, uint32_t owner, uint32_t pc) {
    overlay_flush_cycles();
    if (g_cbs.psx_native_bad_entry) g_cbs.psx_native_bad_entry(cpu, owner, pc);
}
void psx_unknown_dispatch(CPUState *cpu, uint32_t addr, uint32_t phys) {
    overlay_flush_cycles();
    g_cbs.psx_unknown_dispatch(cpu, addr, phys);
}
void debug_server_log_call_entry(uint32_t func_addr) {
    if (g_cbs.log_call_entry) g_cbs.log_call_entry(func_addr);
}
void psx_restore_state_escape(void) {
    overlay_flush_cycles();
    if (g_cbs.psx_restore_state_escape) g_cbs.psx_restore_state_escape();
}
/* RFE escape marker (ABI v12): emitted at every `rfe`, including in
 * overlay-resident exception-context code. Mutates the runtime's shared
 * RFE-pending state, so it MUST forward (a local no-op would swallow
 * exception returns). Unconditional — v12 hosts always supply it; the
 * ABI gate rejects mixes that don't. */
void psx_rfe_mark_escape(void) {
    overlay_flush_cycles();
    g_cbs.rfe_mark_escape();
}
/* Stale-static guard (ABI v22). The emitter emits this at block entry and
 * before every direct jal, but it is DEFINED IN THE GENERATED DISPATCH SHARD
 * (executable side), so an overlay DLL cannot resolve it without this shim.
 * Its absence is what made 107 shards fail to link on the 2026-09-02 bump.
 * NULL-guarded: returning 0 sends the guest down the dispatcher path, which is
 * slower but never wrong -- the opposite choice (returning 1) would let an
 * overlay run native code the guard was trying to reject. */
int psx_game_text_native_ok(uint32_t addr) {
    return g_cbs.game_text_native_ok ? g_cbs.game_text_native_ok(addr) : 0;
}
/* Faithful-timing functions (ABI v9): overlay code built with PSX_ENABLE_BLOCK_CYCLES
 * emits these; forward to the runtime's real impls so native overlays charge cycles on
 * the SAME timeline as the interp/BIOS (a local copy would diverge). NULL-guarded so a
 * v9 DLL stays safe on a host that predates a given callback. */
/* Exact-timing load shims (non-block mode): must preserve the host's
 * read_absorb / read_fudge / ld_which_t pipeline state bit-for-bit.
 * Block-timing Fastmem inline loads live below (ovl_ln_load_*). */
uint32_t psx_cyc_load_word(CPUState *cpu, uint32_t addr, uint32_t rt, uint32_t reg_mask) {
    overlay_flush_cycles();
    return g_cbs.cyc_load_word ? g_cbs.cyc_load_word(cpu, addr, rt, reg_mask) : cpu->read_word(addr);
}
uint16_t psx_cyc_load_half(CPUState *cpu, uint32_t addr, uint32_t rt, uint32_t reg_mask) {
    overlay_flush_cycles();
    return g_cbs.cyc_load_half ? g_cbs.cyc_load_half(cpu, addr, rt, reg_mask) : cpu->read_half(addr);
}
uint8_t psx_cyc_load_byte(CPUState *cpu, uint32_t addr, uint32_t rt, uint32_t reg_mask) {
    overlay_flush_cycles();
    return g_cbs.cyc_load_byte ? g_cbs.cyc_load_byte(cpu, addr, rt, reg_mask) : cpu->read_byte(addr);
}
uint32_t psx_cyc_lwc2_read(CPUState *cpu, uint32_t addr) {
    overlay_flush_cycles();
    return g_cbs.cyc_lwc2_read ? g_cbs.cyc_lwc2_read(cpu, addr) : cpu->read_word(addr);
}
void psx_icache_fetch(CPUState *cpu, uint32_t addr) {
    overlay_flush_cycles();
    if (g_cbs.icache_fetch) g_cbs.icache_fetch(cpu, addr);
}
void psx_muldiv_set(CPUState *cpu, uint32_t latency) {
    overlay_flush_cycles();
    if (g_cbs.muldiv_set) g_cbs.muldiv_set(cpu, latency);
}
void psx_muldiv_stall(CPUState *cpu) {
    overlay_flush_cycles();
    if (g_cbs.muldiv_stall) g_cbs.muldiv_stall(cpu);
}
uint32_t psx_mult_latency_s(uint32_t rs) {
    return g_cbs.mult_latency_s ? g_cbs.mult_latency_s(rs) : 0u;
}
uint32_t psx_mult_latency_u(uint32_t rs) {
    return g_cbs.mult_latency_u ? g_cbs.mult_latency_u(rs) : 0u;
}
void psx_gte_stall(CPUState *cpu) {
    overlay_flush_cycles();
    if (g_cbs.gte_stall) g_cbs.gte_stall(cpu);
}
void psx_gte_read(CPUState *cpu, uint32_t rt) {
    overlay_flush_cycles();
    if (g_cbs.gte_read) g_cbs.gte_read(cpu, rt);
}
int psx_slice_block(CPUState *cpu, uint32_t block_addr, uint32_t bcyc, int side_effects) {
    overlay_flush_cycles();
    return g_cbs.slice_block ? g_cbs.slice_block(cpu, block_addr, bcyc, side_effects) : 0;
}
/* GTE special-register accessors (ABI v10). The emitter routes masked,
 * sign-extended, aliased/FIFO, read-only, precision-sensitive, flag/IR, and
 * derived registers through these as DIRECT calls, so any
 * GTE-heavy overlay (Tomba2 lava / Trolley attract demos) fails to link
 * without them — undefined gte_read_ctrl was the signature that silently
 * blocked all new overlay coverage. GTE state is SHARED runtime state; a
 * local fallback would fork that timeline, so these forward
 * unconditionally (ABI v10 hosts always supply them; the v10 gate rejects
 * DLL/host mixes that don't).
 * Proven bit-transparent registers retain direct CPUState-array fast paths;
 * the shared emitter classification header is the source of truth. */
uint32_t gte_read_data(CPUState *cpu, uint8_t reg) {
    overlay_flush_cycles();
    return g_cbs.gte_read_data(cpu, reg);
}
uint32_t gte_read_ctrl(CPUState *cpu, uint8_t reg) {
    overlay_flush_cycles();
    return g_cbs.gte_read_ctrl(cpu, reg);
}
void gte_write_data(CPUState *cpu, uint8_t reg, uint32_t value) {
    overlay_flush_cycles();
    g_cbs.gte_write_data(cpu, reg, value);
}
void gte_write_ctrl(CPUState *cpu, uint8_t reg, uint32_t value) {
    overlay_flush_cycles();
    g_cbs.gte_write_ctrl(cpu, reg, value);
}
/* Widescreen hooks (ABI v3): forward to the runtime's live widescreen state.
 * Identity fallback if the host predates the callbacks (NULL) — so a v3 DLL
 * stays correct (4:3) on an older host. */
int psx_ws_backdrop_x(int x) {
    return g_cbs.ws_backdrop_x ? g_cbs.ws_backdrop_x(x) : (int)(short)x;
}
int psx_ws_x_margin(void) {
    return g_cbs.ws_x_margin ? g_cbs.ws_x_margin() : 0;
}
/* Overdraw guard band (ABI v31), added by the screen-cull helpers below only;
 * same as gpu.c ws_cull_xm / psx_ws_cull_sltiu_y. 0 on an older host. */
static int ovl_overdraw(int axis) { return g_cbs.overdraw ? g_cbs.overdraw(axis) : 0; }
static int ovl_cull_xm(void) { return psx_ws_x_margin() + ovl_overdraw(0); }
/* Shared render-funnel screen-X cull widening ([widescreen.cull] auto_screen_x).
 * The recompiler emits `rt = psx_ws_cull_sltiu(sx, imm)` at every width-compare
 * cull site, INCLUDING in overlay-resident code, so the overlay DLL must define
 * it or it fails to link (undefined reference) -> no native shard -> that overlay
 * variant runs interpreted forever (the dwarf-village-style lag). Self-contained:
 * depends only on psx_ws_x_margin() above. Identity at 4:3 (margin 0). MUST stay
 * byte-for-byte identical to gpu.c psx_ws_cull_sltiu. */
int psx_ws_cull_sltiu(uint32_t sx, uint32_t imm) {
    int m = ovl_cull_xm();
    return ((uint32_t)((int32_t)(int16_t)(uint16_t)sx + m)
            < (uint32_t)((int32_t)imm + 2 * m)) ? 1 : 0;
}
int psx_ws_cull_sltiu_y(uint32_t sy, uint32_t imm) {
    const int m = ovl_overdraw(1);
    return ((uint32_t)((int32_t)(int16_t)(uint16_t)sy + m)
            < (uint32_t)((int32_t)imm + 2 * m)) ? 1 : 0;
}
/* MUST stay byte-for-byte identical to gpu.c psx_ws_cull_sltu_band. */
int psx_ws_cull_sltu_band(uint32_t sx, uint32_t bound) {
    int m = psx_ws_x_margin();
    if (m <= 0) return sx < bound ? 1 : 0;
    int32_t x = (int32_t)(int16_t)(uint16_t)sx;
    return (x >= -4 * m && x < (int32_t)bound) ? 1 : 0;  /* WS_SLTU_BAND_LEFT_REACH */
}
/* Signed-funnel variants (min/max + center±halfwidth idioms). Same contract:
 * self-contained, identity at margin 0, MUST stay byte-for-byte identical to
 * the gpu.c implementations. */
int psx_ws_cull_slti(uint32_t sx, uint32_t imm) {
    return ((int32_t)sx < (int32_t)imm + ovl_cull_xm()) ? 1 : 0;
}
int psx_ws_cull_slti_lower(uint32_t sx, uint32_t imm) {
    int32_t bound = (int32_t)(int16_t)(uint16_t)imm;
    return ((int32_t)sx < bound - psx_ws_x_margin()) ? 1 : 0;
}
int psx_ws_cull_bltz(uint32_t v) {
    return ((int32_t)v < -ovl_cull_xm()) ? 1 : 0;
}
/* [widescreen.cull] bgez_sites and clip_edge_x_load_sites. The emitter writes
 * these at a listed address whose instruction matches in overlay code too, so
 * the shard must define them. Same math as gpu.c: both call the pure helpers
 * in ws_cull_edge.h (stdint-only), over psx_ws_x_margin() above. */
int psx_ws_cull_bgez(uint32_t v) {
    return psx_ws_cull_bgez_value((int32_t)v, ovl_cull_xm());
}
uint32_t psx_ws_clip_edge_x(uint32_t v, uint32_t w) {
    return psx_ws_clip_edge_x_value(v, w, psx_ws_x_margin());
}
/* [widescreen.cull] screen_x_sites on `lui` and `bltz` (a screen X in the high
 * half of a register). Emitted in overlay code at a listed address whose
 * instruction matches, so the shard must define them. Same math as gpu.c. */
uint32_t psx_ws_cull_lui_hi(uint32_t imm) {
    return psx_ws_cull_lui_hi_value(imm, psx_ws_x_margin());
}
int psx_ws_cull_bltz_hi(uint32_t v) {
    return psx_ws_cull_bltz_hi_value(v, psx_ws_x_margin());
}
int psx_ws_cull_vxrange(uint32_t x, uint32_t imm) {
    int32_t margin = psx_ws_x_margin();
    uint32_t bound = (uint32_t)(int32_t)(int16_t)(uint16_t)imm;
    return (((x + (uint32_t)margin) & 0xFFFFu) <
            (bound + 2u * (uint32_t)margin)) ? 1 : 0;
}
void psx_ws_sprite_tag(CPUState *cpu) {
    if (g_cbs.ws_sprite_tag) g_cbs.ws_sprite_tag(cpu);
}
/* Widescreen backdrop column-preload value (ABI v4). Identity fallback if the
 * host predates the callback, so the DLL stays correct (4:3) on an older host. */
uint32_t psx_ws_backdrop_value(uint32_t orig, int is_end, int window_cols) {
    return g_cbs.ws_backdrop_value ? g_cbs.ws_backdrop_value(orig, is_end, window_cols) : orig;
}
/* Typed native-wide signed player-X bound (ABI v13). The emitter rewrites a
 * configured [widescreen] signed_x_bound LUI site into
 * psx_ws_player_x_bound(vanilla) (Einhander player bounds), including in
 * overlay-resident code, so the DLL must define it or the shard fails to link
 * (undefined reference — the rfe/gte_read_ctrl class). Computes against the
 * host's live widescreen state; identity fallback (the vanilla constant, i.e.
 * 4:3 behavior) if the host predates the callback. */
int32_t psx_ws_player_x_bound(int32_t vanilla) {
    return g_cbs.ws_player_x_bound ? g_cbs.ws_player_x_bound(vanilla) : vanilla;
}
int32_t psx_ws_screen_x_bound(int32_t vanilla) {
    return g_cbs.ws_screen_x_bound ? g_cbs.ws_screen_x_bound(vanilla) : vanilla;
}
void psx_mod_instruction(CPUState *cpu, uint32_t address, uint32_t word) {
    overlay_flush_cycles();
    if (g_cbs.mod_instruction) g_cbs.mod_instruction(cpu, address, word);
}
int psx_mod_function_entry(CPUState *cpu, uint32_t address) {
    overlay_flush_cycles();
    return g_cbs.mod_function_entry ? g_cbs.mod_function_entry(cpu, address) : 0;
}
int32_t psx_ws_depth_bound(int32_t imm) {
    return g_cbs.ws_depth_bound ? g_cbs.ws_depth_bound(imm) : imm;
}
int32_t psx_ws_plane_nx(int32_t nx) {
    return g_cbs.ws_plane_nx ? g_cbs.ws_plane_nx(nx) : nx;
}
uint32_t psx_ws_xclip_bound(uint32_t vanilla) {
    return g_cbs.ws_xclip_bound ? g_cbs.ws_xclip_bound(vanilla) : vanilla;
}
/* [[widescreen.cull.sxy]] fold AND (ws_cull_edge.h). MUST match gpu.c. */
uint32_t psx_ws_cull_sxy_and(uint32_t acc, uint32_t sxy) {
    return psx_ws_sxy_and_value(acc, sxy, psx_ws_x_margin());
}
uint32_t psx_ws_cull_keep_result(uint32_t vanilla, uint32_t forced) {
    return g_cbs.ws_cull_keep_result
        ? g_cbs.ws_cull_keep_result(vanilla, forced)
        : vanilla;
}
int psx_ws_masked_reject(uint32_t flags, uint32_t mask) {
    return g_cbs.ws_masked_reject ? g_cbs.ws_masked_reject(flags, mask) : flags != 0u;
}
int psx_ws_nclip_branch(uint32_t pc, uint32_t instr, int32_t mac0, int vanilla) {
    return g_cbs.ws_nclip_branch ? g_cbs.ws_nclip_branch(pc, instr, mac0, vanilla) : vanilla;
}
uint32_t psx_ws_aspect_cone_result(uint32_t site, uint32_t vanilla,
                                   uint32_t object, int32_t x, int32_t z,
                                   int32_t y) {
    return g_cbs.ws_aspect_cone_result
        ? g_cbs.ws_aspect_cone_result(site, vanilla, object, x, z, y)
        : vanilla;
}
uint32_t psx_ws_angle_widen(uint32_t vanilla) {
    return g_cbs.ws_angle_widen
        ? g_cbs.ws_angle_widen(vanilla)
        : vanilla;
}
int32_t psx_ws_cull_scale(int32_t bound, int32_t half_extent) {
    return g_cbs.ws_cull_scale
        ? g_cbs.ws_cull_scale(bound, half_extent)
        : bound;
}
int32_t gte_nclip_exact_sign(int32_t native_mac0, uint32_t pc) {
    return g_cbs.nclip_exact_sign
        ? g_cbs.nclip_exact_sign(native_mac0, pc)
        : (native_mac0 < 0 ? -1 : (native_mac0 > 0 ? 1 : 0));
}
/* Sub-pixel GTE precision-store tracker (ABI v14). The emitter emits a direct
 * gte_precision_store_word() call for every swc2 (GTE store-word), including in
 * overlay-resident code, so the DLL must define it or the shard fails to link
 * (undefined reference — the rfe/gte_read_ctrl class). Forwards to the host's
 * stateful tracker (gte.cpp); no-op if the host predates the callback
 * (precision tracking is a widescreen enhancement, off by default — 4:3
 * behavior is unaffected). */
void gte_precision_store_word(uint32_t addr, uint8_t reg) {
    if (g_cbs.gte_precision_store_word) g_cbs.gte_precision_store_word(addr, reg);
}
#if defined(PSX_PGXP) && PSX_PGXP
/* PGXP dataflow-shadowing hooks (pgxp_hooks.h; docs/ENHANCEMENTS.md G1.10). Only a
 * pgxp-flavour shard (compiled -DPSX_PGXP=1, flavor bit set) references these
 * — base-flavour shards preprocess the PGXP_*() macros away, so this block is
 * compiled out of them entirely. Forwards to the host engine through the
 * appended-last table; every hook no-ops on a host that predates it
 * (precision shadowing is visual-only, never load-bearing). */
void psx_pgxp_load(struct CPUState *cpu, uint32_t instr, uint32_t addr, uint32_t value) {
    if (g_cbs.pgxp && g_cbs.pgxp->load) g_cbs.pgxp->load(cpu, instr, addr, value);
}
void psx_pgxp_store(struct CPUState *cpu, uint32_t instr, uint32_t addr, uint32_t value) {
    if (g_cbs.pgxp && g_cbs.pgxp->store) g_cbs.pgxp->store(cpu, instr, addr, value);
}
void psx_pgxp_alu(struct CPUState *cpu, uint32_t instr, uint32_t result, uint32_t s1, uint32_t s2) {
    if (g_cbs.pgxp && g_cbs.pgxp->alu) g_cbs.pgxp->alu(cpu, instr, result, s1, s2);
}
void psx_pgxp_muldiv(struct CPUState *cpu, uint32_t instr, uint32_t hi, uint32_t lo, uint32_t s1, uint32_t s2) {
    if (g_cbs.pgxp && g_cbs.pgxp->muldiv) g_cbs.pgxp->muldiv(cpu, instr, hi, lo, s1, s2);
}
void psx_pgxp_cop2(struct CPUState *cpu, uint32_t instr, uint32_t value, uint32_t addr) {
    if (g_cbs.pgxp && g_cbs.pgxp->cop2) g_cbs.pgxp->cop2(cpu, instr, value, addr);
}
#if defined(PSX_OVERLAY_TIER) && (PSX_OVERLAY_TIER >= 1) && !defined(__TINYC__)
/* ABI v33 Tier-1 inline PGXP gate + pgxp_fast fast-path with preserve_most
 * cold fallbacks so suppressed/unmarked instructions keep volatile GPRs live. */
static PSX_COLD_HELPER void psx_pgxp_muldiv_ovl_cold(struct CPUState *cpu, uint32_t instr, uint32_t hi, uint32_t lo, uint32_t s1, uint32_t s2) {
    if (g_cbs.pgxp && g_cbs.pgxp->muldiv) g_cbs.pgxp->muldiv(cpu, instr, hi, lo, s1, s2);
}
static PSX_COLD_HELPER void psx_pgxp_cop2_ovl_cold(struct CPUState *cpu, uint32_t instr, uint32_t value, uint32_t addr) {
    if (g_cbs.pgxp && g_cbs.pgxp->cop2) g_cbs.pgxp->cop2(cpu, instr, value, addr);
}
static inline int psx_ovl_pgxp_unmarked(const PGXPFast *pf, uint32_t addr) {
    const uint32_t m = addr & 0x1FFFFFFFu;
    const uint8_t *bits = pf->live_bits;
    if (m >= PSX_MAIN_RAM_WINDOW_BYTES) {
        if ((m & 0xFFFFFC00u) != 0x1F800000u || !bits) return -1;
        const uint32_t i = PGXP_FAST_SCRATCH_BIT0 + ((m & 0x3FCu) >> 2);
        return !((bits[i >> 3] >> (i & 7u)) & 1u);
    }
    if (!pf->ram) return 1;
    if (!bits) return -1;
    const uint32_t i = (m & *g_ovl_ram_mask_p) >> 2;
    return !((bits[i >> 3] >> (i & 7u)) & 1u);
}
static inline int psx_ovl_pgxp_fast_load(const PGXPFast *pf, uint32_t instr, uint32_t addr, uint32_t value) {
    const uint32_t rt = (instr >> 16) & 31u;
    if (rt == 0u) return 1;
    if ((instr >> 26) != 0x23u || !pf->mem_live || psx_ovl_pgxp_unmarked(pf, addr) != 1)
        return 0;
    g_ovl_pgxp_gpr_s_p[rt].gen = 0;
    PGXPValue *d = &g_ovl_pgxp_gpr_p[rt];
    d->x16 = 0; d->y16 = 0; d->z = 0;
    d->flags = 0;
    d->value = value;
    d->gen = pf->gen;
    return 1;
}
static inline int psx_ovl_pgxp_fast_store(const PGXPFast *pf, uint32_t instr, uint32_t addr) {
    if ((instr >> 26) != 0x2Bu || !pf->mem_live || pf->cpu_mode) return 0;
    const uint32_t rt = (instr >> 16) & 31u;
    if (rt != 0u) {
        const PGXPValue *s = &g_ovl_pgxp_gpr_p[rt];
        if (s->gen == pf->gen && (s->flags & PGXP_FAST_F_VXY)) return 0;
    }
    return psx_ovl_pgxp_unmarked(pf, addr) == 1;
}
static inline void psx_ovl_pgxp_fast_move(const PGXPFast *pf, uint32_t d, uint32_t s, uint32_t result) {
    PGXPValue *dst = &g_ovl_pgxp_gpr_p[d];
    if (s != 0u && g_ovl_pgxp_gpr_p[s].gen == pf->gen) {
        PGXPValue v = g_ovl_pgxp_gpr_p[s];
        const uint32_t diff = v.value ^ result;
        if (diff) v.flags &= (uint16_t)~8u;
        if ((v.flags & 1u) && (diff & 0x0000FFFFu)) v.flags &= (uint16_t)~(1u | 16u | 4u);
        if ((v.flags & 2u) && (diff & 0xFFFF0000u)) v.flags &= (uint16_t)~(2u | 32u | 4u);
        v.value = result;
        *dst = v;
        return;
    }
    dst->x16 = 0; dst->y16 = 0; dst->z = 0;
    dst->flags = 0;
    dst->value = result;
    dst->gen = pf->gen;
}
static inline int psx_ovl_pgxp_fast_alu(const PGXPFast *pf, uint32_t instr, uint32_t result) {
    if (pf->cpu_mode) return 0;
    const uint32_t op = instr >> 26, rs = (instr >> 21) & 31u, rt = (instr >> 16) & 31u;
    if (op == 0u) {
        const uint32_t funct = instr & 63u, rd = (instr >> 11) & 31u;
        if (funct == 0x11u || funct == 0x13u) return 0;
        if (rd == 0u) return 1;
        if ((funct == 0x25u && (rs == 0u || rt == 0u)) ||
            (funct >= 0x20u && funct <= 0x23u && (rt == 0u || (funct < 0x22u && rs == 0u)))) {
            psx_ovl_pgxp_fast_move(pf, rd, rt == 0u ? rs : rt, result);
            return 1;
        }
        return 0;
    }
    if (rt == 0u) return 1;
    if (op == 0x0Fu) {
        PGXPValue *dst = &g_ovl_pgxp_gpr_p[rt];
        dst->x16 = 0;
        dst->y16 = (int32_t)(result & 0xFFFF0000u);
        dst->z = 0;
        dst->flags = PGXP_FAST_F_VXY;
        dst->value = result;
        dst->gen = pf->gen;
        return 1;
    }
    if ((op == 0x08u || op == 0x09u) && (instr & 0xFFFFu) == 0u) {
        psx_ovl_pgxp_fast_move(pf, rt, rs, result);
        return 1;
    }
    return 0;
}
/* TU-local preserve_most fast-path helpers: zero cross-DLL calls for unmarked
 * slots and zero volatile GPR clobbers, while keeping each call site to 2-3
 * instructions so large shards stay inside L1i and compile fast. */
static PSX_PRESERVE_MOST __attribute__((noinline)) void psx_pgxp_load_ovl_cold(
        struct CPUState *cpu, uint32_t instr, uint32_t addr, uint32_t value) {
    if (psx_ovl_pgxp_fast_load(g_ovl_pgxp_fast_p, instr, addr, value)) return;
    if (g_cbs.pgxp && g_cbs.pgxp->load) g_cbs.pgxp->load(cpu, instr, addr, value);
}
static PSX_PRESERVE_MOST __attribute__((noinline)) void psx_pgxp_store_ovl_cold(
        struct CPUState *cpu, uint32_t instr, uint32_t addr, uint32_t value) {
    if (psx_ovl_pgxp_fast_store(g_ovl_pgxp_fast_p, instr, addr)) return;
    if (g_cbs.pgxp && g_cbs.pgxp->store) g_cbs.pgxp->store(cpu, instr, addr, value);
}
static PSX_PRESERVE_MOST __attribute__((noinline)) void psx_pgxp_alu_ovl_cold(
        struct CPUState *cpu, uint32_t instr, uint32_t result, uint32_t s1, uint32_t s2) {
    if (psx_ovl_pgxp_fast_alu(g_ovl_pgxp_fast_p, instr, result)) return;
    if (g_cbs.pgxp && g_cbs.pgxp->alu) g_cbs.pgxp->alu(cpu, instr, result, s1, s2);
}
static PSX_COLD_HELPER void psx_pgxp_alu_raw_ovl_cold(
        struct CPUState *cpu, uint32_t instr, uint32_t result, uint32_t s1, uint32_t s2) {
    if (g_cbs.pgxp && g_cbs.pgxp->alu) g_cbs.pgxp->alu(cpu, instr, result, s1, s2);
}
#undef PGXP_LOAD
#undef PGXP_STORE
#undef PGXP_ALU
#undef PGXP_ALU_K
#undef PGXP_MULDIV
#undef PGXP_COP2
#define PGXP_LOAD(instr, addr, val) \
    do { const uint32_t _pi = (instr); \
         if (g_ovl_pgxp_fast_p->active && PGXP_MEM_ON_MASK(*g_ovl_pgxp_mem_skip_p, _pi)) \
             psx_pgxp_load_ovl_cold(cpu, _pi, (addr), (val)); } while (0)
#define PGXP_STORE(instr, addr, val) \
    do { const uint32_t _pi = (instr); \
         if (g_ovl_pgxp_fast_p->active && PGXP_MEM_ON_MASK(*g_ovl_pgxp_mem_skip_p, _pi)) \
             psx_pgxp_store_ovl_cold(cpu, _pi, (addr), (val)); } while (0)
#define PGXP_ALU(instr, res, s1, s2) \
    do { if (g_ovl_pgxp_fast_p->active) \
             psx_pgxp_alu_raw_ovl_cold(cpu, (instr), (res), (s1), (s2)); } while (0)
#define PGXP_ALU_K(k, instr, res, s1, s2) \
    do { if (g_ovl_pgxp_fast_p->active && (*g_ovl_pgxp_alu_mask_p & (1u << (k)))) \
             psx_pgxp_alu_ovl_cold(cpu, (instr), (res), (s1), (s2)); } while (0)
#define PGXP_MULDIV(instr, hi, lo, s1, s2) \
    do { if (g_ovl_pgxp_fast_p->active) \
             psx_pgxp_muldiv_ovl_cold(cpu, (instr), (hi), (lo), (s1), (s2)); } while (0)
#define PGXP_COP2(instr, val, addr) \
    do { if (g_ovl_pgxp_fast_p->active) \
             psx_pgxp_cop2_ovl_cold(cpu, (instr), (val), (addr)); } while (0)
#endif /* PSX_OVERLAY_TIER >= 1 */
#endif /* PSX_PGXP */

#if defined(PSX_OVERLAY_TIER) && (PSX_OVERLAY_TIER >= 1) && !defined(__TINYC__)
/* ABI v33 Tier-1 inline block-loads, Fastmem stores, I-Cache hit, slice, and
 * quiet edge checks with PSX_COLD_HELPER (preserve_most) fallbacks. */
#define PSX_OVL_LOAD_FN(T, name, read_fn, size, compl_c, c_ram, c_scr) \
    static PSX_COLD_HELPER T name##_cold(uint32_t packed, CPUState *cpu, uint32_t addr) { \
        const uint32_t c = psx_blk_access_cost(packed, addr & 0x1FFFFFFFu, (size), (compl_c)); \
        if (c) ovl_cyc_charge_cold(c); \
        else ovl_flush_cycles_inline(); \
        return (T)cpu->read_fn(addr); \
    } \
    static PSX_COLD_HELPER uint64_t name##_cold_lc(uint32_t packed, CPUState *cpu, uint32_t addr, uint32_t lc) { \
        if (lc) ovl_ln_publish(lc); \
        const uint32_t c = psx_blk_access_cost(packed, addr & 0x1FFFFFFFu, (size), (compl_c)); \
        if (c) ovl_cyc_charge_cold(c); \
        else ovl_flush_cycles_inline(); \
        const T v = (T)cpu->read_fn(addr); \
        return ((uint64_t)ovl_refresh_rem_pm() << 32) | (uint32_t)v; \
    } \
    static inline int name(uint32_t packed, uint32_t addr, T *out, uint32_t *lc, uint32_t rem) { \
        const uint32_t cur_lc = *lc; \
        uint8_t * const fm = *g_ovl_fastmem_base_p; \
        if (PSX_LIKELY(fm != NULL && (addr & ((size) - 1u)) == 0u && \
                       (*g_ovl_ls_mode_p | (int)*g_ovl_ds_recording_p) == 0)) { \
            if (PSX_LIKELY(psx_fm_is_ram_fast(addr))) { \
                const uint32_t nlc = cur_lc + (c_ram); \
                if (PSX_UNLIKELY(nlc >= rem)) return 0; \
                *lc = nlc; \
                memcpy(out, fm + addr, sizeof(T)); \
                return 1; \
            } \
            if (psx_fm_is_scratch_fast(addr, (size))) { \
                const uint32_t nlc = cur_lc + (c_scr); \
                if (PSX_UNLIKELY(nlc >= rem)) return 0; \
                *lc = nlc; \
                memcpy(out, fm + addr, sizeof(T)); \
                return 1; \
            } \
        } \
        return 0; \
    } \
    static inline __attribute__((always_inline)) int name##_b2(uint32_t packed, uint32_t addr, T *out, uint32_t *cost_out) { \
        uint8_t * const fm = *g_ovl_fastmem_base_p; \
        if (PSX_LIKELY(fm != NULL && (addr & ((size) - 1u)) == 0u && \
                       (*g_ovl_ls_mode_p | (int)*g_ovl_ds_recording_p) == 0)) { \
            if (PSX_LIKELY(psx_fm_is_ram_fast(addr))) { \
                const uint32_t c = (c_ram); \
                if (PSX_UNLIKELY(ovl_b2_due(c))) return 0; \
                memcpy(out, fm + addr, sizeof(T)); \
                *cost_out = c; \
                return 1; \
            } \
            if (psx_fm_is_scratch_fast(addr, (size))) { \
                const uint32_t c = (c_scr); \
                if (PSX_UNLIKELY(ovl_b2_due(c))) return 0; \
                memcpy(out, fm + addr, sizeof(T)); \
                *cost_out = c; \
                return 1; \
            } \
        } \
        return 0; \
    } \
    static inline T name##_direct(uint32_t packed, CPUState *cpu, uint32_t addr) { \
        T v; uint32_t c = 0u; \
        if (PSX_LIKELY(name##_b2(packed, addr, &v, &c) && (!c || ovl_cyc_charge_quiet(c)))) { \
            return v; \
        } \
        return name##_cold(packed, cpu, addr); \
    }
PSX_OVL_LOAD_FN(uint32_t, ovl_ln_load_word, read_word, 4u, 2u, (packed & 3u) + 5u, (packed >> 8) & 0xFFu)
PSX_OVL_LOAD_FN(uint16_t, ovl_ln_load_half, read_half, 2u, 2u, (packed & 3u) + 5u, (packed >> 8) & 0xFFu)
PSX_OVL_LOAD_FN(uint8_t,  ovl_ln_load_byte, read_byte, 1u, 2u, (packed & 3u) + 5u, (packed >> 8) & 0xFFu)
PSX_OVL_LOAD_FN(uint32_t, ovl_ln_lwc2,      read_word, 4u, 1u, (packed & 3u) + 4u, 0u)
#undef PSX_OVL_LOAD_FN

static inline uint8_t *ovl_store_ptr(const CPUState *cpu, uint32_t addr, uint32_t size,
                                     uint32_t lc, uint32_t rem) {
    uint8_t * const fm = *g_ovl_fastmem_base_p;
    if (PSX_UNLIKELY(lc >= rem || fm == NULL || (addr & (size - 1u)) != 0u ||
                     (*g_ovl_mem_gate_p | (cpu->cop0[12] & 0x10000u)) != 0u))
        return NULL;
    if (PSX_LIKELY(psx_fm_is_ram_fast(addr))) {
        const uint32_t off = addr & *g_ovl_ram_mask_p;
        const uint32_t kind = g_ovl_store_page_p[off >> PSX_STORE_PAGE_SHIFT];
        if (PSX_LIKELY(kind == 1u ||
                       (kind == 2u && ((g_ovl_text_line_bitmap_p[off >> 11] >> ((off >> 6) & 31u)) & 1u))))
            return fm + addr;
        return NULL;
    }
    if (psx_fm_is_scratch_fast(addr, size)) return fm + addr;
    return NULL;
}

#define PSX_OVL_STORE_FN(T, kind, size, track) \
    static PSX_COLD_HELPER void ovl_store_##kind##_cold(CPUState *cpu, uint32_t addr, T val) { \
        ovl_flush_cycles_inline(); \
        cpu->write_##kind(addr, val); \
    } \
    static PSX_COLD_HELPER uint32_t ovl_store_##kind##_cold_lc(CPUState *cpu, uint32_t addr, T val, uint32_t lc) { \
        if (lc) ovl_ln_publish(lc); \
        ovl_flush_cycles_inline(); \
        cpu->write_##kind(addr, val); \
        return ovl_refresh_rem_pm(); \
    } \
    static inline void ovl_store_##kind##_direct(CPUState *cpu, uint32_t addr, T val) { \
        uint8_t *p = (cpu->write_##kind == g_ovl_psx_write_##kind##_fn) \
                         ? ovl_store_ptr(cpu, addr, (size), 0u, ovl_b2_due(0u) ? 0u : 1u) : NULL; \
        if (PSX_LIKELY(p != NULL)) { \
            (*g_ovl_guest_store_count_p)++; \
            track \
            memcpy(p, &val, (size)); \
        } else { \
            ovl_store_##kind##_cold(cpu, addr, val); \
        } \
    }
#define PSX_OVL_TRACK_W(a, v) \
    if (*g_ovl_track_last_store_p) { *g_ovl_last_store_addr_p = (a); *g_ovl_last_store_val_p = (v); }
#define PSX_OVL_TRACK_HB \
    if (*g_ovl_track_last_store_p) { *g_ovl_last_store_addr_p = 0xFFFFFFFFu; }
PSX_OVL_STORE_FN(uint32_t, word, 4u, PSX_OVL_TRACK_W(addr, val))
PSX_OVL_STORE_FN(uint16_t, half, 2u, PSX_OVL_TRACK_HB)
PSX_OVL_STORE_FN(uint8_t,  byte, 1u, PSX_OVL_TRACK_HB)
#undef PSX_OVL_STORE_FN

static PSX_COLD_HELPER void ovl_icache_miss_cold(CPUState *cpu, uint32_t addr) {
    ovl_flush_cycles_inline();
    if (g_cbs.icache_fetch) g_cbs.icache_fetch(cpu, addr);
}
static PSX_COLD_HELPER uint32_t ovl_icache_miss_cold_lc(CPUState *cpu, uint32_t addr, uint32_t lc) {
    if (lc) ovl_ln_publish(lc);
    ovl_flush_cycles_inline();
    if ((!*g_ovl_icache_turbo_skip_p && g_ovl_icache_tv_p[(addr & 0xFFCu) >> 2] != addr) &&
        g_cbs.icache_fetch)
        g_cbs.icache_fetch(cpu, addr);
    return ovl_refresh_rem_pm();
}
static inline __attribute__((always_inline)) void ovl_icache_fetch_inline(CPUState *cpu, uint32_t addr) {
    if (PSX_UNLIKELY((!*g_ovl_icache_turbo_skip_p &&
                      g_ovl_icache_tv_p[(addr & 0xFFCu) >> 2] != addr) ||
                     ovl_deadline_due(0u)))
        ovl_icache_miss_cold(cpu, addr);
}

static PSX_COLD_HELPER int ovl_slice_block_cold(CPUState *cpu, uint32_t addr, uint32_t n, int se) {
    ovl_flush_cycles_inline();
    return g_cbs.slice_block ? g_cbs.slice_block(cpu, addr, n, se) : 0;
}
static PSX_COLD_HELPER uint32_t ovl_slice_block_cold_lc(CPUState *cpu, uint32_t addr, uint32_t n, int se, uint32_t lc) {
    if (lc) ovl_ln_publish(lc);
    ovl_flush_cycles_inline();
    if (*g_ovl_precise_slice_p != 0 && g_cbs.slice_block && g_cbs.slice_block(cpu, addr, n, se))
        return 0xFFFFFFFFu;
    return ovl_refresh_rem_pm();
}
static inline __attribute__((always_inline)) int ovl_slice_block_inline(CPUState *cpu, uint32_t addr,
                                                                        uint32_t n, int se) {
    if (PSX_UNLIKELY(*g_ovl_precise_slice_p != 0 || ovl_deadline_due(0u)))
        return ovl_slice_block_cold(cpu, addr, n, se);
    return 0;
}

static PSX_COLD_HELPER uint32_t ovl_edge_cold_lc(CPUState *cpu, uint32_t resume_pc, uint32_t lc) {
    if (lc) ovl_cyc_charge_cold(lc);
    else ovl_flush_cycles_inline();
    if (g_cbs.check_interrupts_at) g_cbs.check_interrupts_at(cpu, resume_pc);
    else if (g_cbs.check_interrupts) g_cbs.check_interrupts(cpu);
    return ovl_refresh_rem_pm();
}
/* Leaf quiet-edge helper: 0..0x7FFFFFFF = done inline (returns new _psx_rem),
 * 0xFFFFFFFF = lc not yet consumed, 0xFFFFFFFE = lc committed to cycle_count
 * (caller must still run host check_interrupts_at). Never calls out to the
 * host, so callers flush OUT before any device service. */
static PSX_PRESERVE_MOST __attribute__((noinline)) uint32_t ovl_edge_fast_pm(
        CPUState *cpu, uint32_t resume_pc, uint32_t lc) {
    if (PSX_LIKELY((*g_ovl_cyc_gate_p | (uint32_t)*g_ovl_guest_time_frozen_p) == 0u)) {
        const uint32_t pend = s_pending_cycles;
        const uint32_t b = *g_ovl_cyc_batch_p;
        const uint64_t total = (uint64_t)b + (uint64_t)pend + (uint64_t)lc;
        const uint64_t cyc = *g_ovl_cycle_count_p;
        const uint64_t next = *g_ovl_next_service_cycle_p;
        uint32_t rem_out = 0u;
        if (total != 0u) {
            if (PSX_UNLIKELY(next == 0u || cyc + total >= next))
                return 0xFFFFFFFFu;
            const uint64_t ncyc = cyc + total;
            *g_ovl_cyc_batch_p = 0u;
            *g_ovl_cyc_batch_limit_p = 0u;
            *g_ovl_cycle_count_p = ncyc;
            s_pending_cycles = 0u;
            const uint64_t diff = next - ncyc;
            rem_out = diff > 0x7FFFFFFFuLL ? 0x7FFFFFFFu : (uint32_t)diff;
        } else if (next > cyc) {
            const uint64_t diff = next - cyc;
            rem_out = diff > 0x7FFFFFFFuLL ? 0x7FFFFFFFu : (uint32_t)diff;
        }
        const uint32_t sw = cpu->cop0[13] & cpu->cop0[12] & 0x0300u;
        if (PSX_LIKELY(((*g_ovl_i_stat_p & *g_ovl_i_mask_p) | sw) == 0u &&
                       ((uint32_t)(*g_ovl_in_exception_p | *g_ovl_defer_switch_p |
                                   *g_ovl_netplay_seen_p | *g_ovl_ls_suppress_p |
                                   *g_ovl_in_shadow_p | *g_ovl_suppress_irq_p) |
                        *g_ovl_dirty_resume_p | *g_ovl_irq_budget_p) == 0u)) {
            const uint32_t m = *g_ovl_irq_fast_maint_p + 1u;
            if (PSX_LIKELY((m & 0x3FFFu) != 0u)) {
                if (PSX_UNLIKELY(*g_ovl_idle_skip_p > 0)) {
                    const int n = *g_ovl_idle_area_count_p;
                    for (int i = 0; i < n; i++) {
                        if (g_ovl_idle_area_sites_p[i] == resume_pc) return 0xFFFFFFFEu;
                    }
                }
                *g_ovl_irq_fast_maint_p = m;
                return rem_out;
            }
        }
        return 0xFFFFFFFEu;
    }
    return 0xFFFFFFFFu;
}
static inline void ovl_check_interrupts_at_inline(CPUState *cpu, uint32_t resume_pc) {
    if (PSX_UNLIKELY((int32_t)ovl_edge_fast_pm(cpu, resume_pc, 0u) < 0))
        (void)ovl_edge_cold_lc(cpu, resume_pc, 0u);
}

#define psx_store_cycle_barrier()           ovl_flush_if_due()
#define psx_cyc_bb_defer_flush()            ((void)0)
#define psx_cyc_charge(c)                   ovl_cyc_charge_inline(c)
#define psx_blk_load_word(pk, c, a, rt, m)  ovl_ln_load_word_direct((pk), (c), (a))
#define psx_blk_load_half(pk, c, a, rt, m)  ovl_ln_load_half_direct((pk), (c), (a))
#define psx_blk_load_byte(pk, c, a, rt, m)  ovl_ln_load_byte_direct((pk), (c), (a))
#define psx_blk_lwc2_read(pk, c, a)         ovl_ln_lwc2_direct((pk), (c), (a))
#define psx_store_word(c, a, v)             ovl_store_word_direct((c), (a), (v))
#define psx_store_half(c, a, v)             ovl_store_half_direct((c), (a), (v))
#define psx_store_byte(c, a, v)             ovl_store_byte_direct((c), (a), (v))
#define psx_icache_fetch(c, a)              ovl_icache_fetch_inline((c), (a))
#define psx_slice_block(c, a, n, se)        ovl_slice_block_inline((c), (a), (n), (se))
#define psx_check_interrupts_at(c, pc)      ovl_check_interrupts_at_inline((c), (pc))
static PSX_PRESERVE_MOST __attribute__((noinline)) void ovl_log_call_entry_pm(uint32_t func_addr) {
    g_cbs.log_call_entry(func_addr);
}
#define debug_server_log_call_entry(a) \
    (PSX_UNLIKELY(g_cbs.log_call_entry != NULL) ? ovl_log_call_entry_pm(a) : (void)0)

#if defined(PSX_GPR_LOCALS) && PSX_GPR_LOCALS && !defined(PSX_GPR_LOCALS_OFF) && \
    !defined(PSX_COSIM) && defined(PSX_ENABLE_BLOCK_CYCLES) && \
    (defined(__clang__) || defined(__GNUC__))
/* ABI v33 Tier-1 [recompiler] gpr_locals + lean macros for overlay shards.
 * Mirrors psx_gpr_locals.h using the cached ABI v33 host pointers and
 * PSX_COLD_HELPER (preserve_most) slow paths; Tier-0 TCC leaves them off. */
#undef PSX_R
#undef PSX_B2_DECL
#undef PSX_B2_ST
#undef PSX_B2_SX
#undef PSX_B2_LD
#undef PSX_B2_ICACHE
#undef PSX_B2_CHARGE
#undef PSX_B2_EDGE
#undef PSX_B2_EDGE_FWD
#undef PSX_B2_SLICE
#undef PSX_B2_LOADW
#undef PSX_B2_LOADH
#undef PSX_B2_LOADB
#undef PSX_B2_LWC2
#undef PSX_B2_STOREW
#undef PSX_B2_STOREH
#undef PSX_B2_STOREB
#ifdef PSX_LEAN_NO_LOCALS
#define PSX_R(n)        cpu->gpr[n]
#define PSX_B2_DECL(n)
#define PSX_B2_ST(n)
#define PSX_B2_SX(n)
#define PSX_B2_LD(n)
#else
#define PSX_R(n)        _psx_r##n
#define PSX_B2_DECL(n)  uint32_t _psx_r##n = cpu->gpr[n];
#define PSX_B2_ST(n)    cpu->gpr[n] = _psx_r##n;
#define PSX_B2_SX(n)    (cpu->gpr[n] = _psx_r##n),
#define PSX_B2_LD(n)    _psx_r##n = cpu->gpr[n];
#endif
#define PSX_B2_ICACHE(addr, OUT) do { \
    const uint32_t _b2a = (addr); \
    if (PSX_UNLIKELY((!*g_ovl_icache_turbo_skip_p && g_ovl_icache_tv_p[(_b2a & 0xFFCu) >> 2] != _b2a) || \
                     ovl_deadline_due(0u))) { \
        OUT ovl_icache_miss_cold(cpu, _b2a); \
    } \
} while (0)
#define PSX_B2_CHARGE(n, OUT) do { \
    const uint32_t _b2c = (n); \
    if (PSX_UNLIKELY(!ovl_cyc_charge_quiet(_b2c))) { OUT ovl_cyc_charge_cold(_b2c); } \
} while (0)
#define PSX_B2_EDGE(pc, OUT, IN) do { \
    const uint32_t _b2p = (pc); \
    if (PSX_UNLIKELY((int32_t)ovl_edge_fast_pm(cpu, _b2p, 0u) < 0)) { OUT (void)ovl_edge_cold_lc(cpu, _b2p, 0u); IN } \
} while (0)
#define PSX_B2_EDGE_FWD(pc, OUT, IN) PSX_B2_EDGE(pc, OUT, IN)
#define PSX_B2_SLICE(addr, n, se, OUT, IN) do { \
    if (PSX_UNLIKELY(*g_ovl_precise_slice_p != 0 || ovl_deadline_due(0u))) { \
        OUT if (ovl_slice_block_cold(cpu, (addr), (n), (se))) return; IN \
    } \
} while (0)
#define PSX_B2_OVL_LOAD_(T, fn, packed, addr, rt, mask, OUT) ({ \
    const uint32_t _b2a = (addr); T _b2v; uint32_t _b2l = 0u; \
    if (PSX_UNLIKELY(!fn##_b2((packed), _b2a, &_b2v, &_b2l) || (_b2l && !ovl_cyc_charge_quiet(_b2l)))) { \
        OUT _b2v = fn##_cold((packed), cpu, _b2a); (void)(rt); (void)(mask); \
    } \
    _b2v; })
#define PSX_B2_LOADW(pk, a, rt, m, OUT) PSX_B2_OVL_LOAD_(uint32_t, ovl_ln_load_word, pk, a, rt, m, OUT)
#define PSX_B2_LOADH(pk, a, rt, m, OUT) PSX_B2_OVL_LOAD_(uint16_t, ovl_ln_load_half, pk, a, rt, m, OUT)
#define PSX_B2_LOADB(pk, a, rt, m, OUT) PSX_B2_OVL_LOAD_(uint8_t,  ovl_ln_load_byte, pk, a, rt, m, OUT)
#define PSX_B2_LWC2(pk, a, OUT)         PSX_B2_OVL_LOAD_(uint32_t, ovl_ln_lwc2,      pk, a, 0u, 0u, OUT)
#define PSX_B2_OVL_STORE_(T, kind, size, track, addr, val, OUT) do { \
    const uint32_t _b2a = (addr); const T _b2v = (val); \
    uint8_t *_b2p = (cpu->write_##kind == g_ovl_psx_write_##kind##_fn) \
                        ? ovl_store_ptr(cpu, _b2a, (size), 0u, ovl_b2_due(0u) ? 0u : 1u) : NULL; \
    if (PSX_LIKELY(_b2p != NULL)) { \
        (*g_ovl_guest_store_count_p)++; \
        track \
        memcpy(_b2p, &_b2v, (size)); \
    } else { \
        OUT ovl_store_##kind##_cold(cpu, _b2a, _b2v); \
    } \
} while (0)
#define PSX_B2_STOREW(a, v, OUT) PSX_B2_OVL_STORE_(uint32_t, word, 4u, PSX_OVL_TRACK_W(_b2a, _b2v), a, v, OUT)
#define PSX_B2_STOREH(a, v, OUT) PSX_B2_OVL_STORE_(uint16_t, half, 2u, PSX_OVL_TRACK_HB, a, v, OUT)
#define PSX_B2_STOREB(a, v, OUT) PSX_B2_OVL_STORE_(uint8_t,  byte, 1u, PSX_OVL_TRACK_HB, a, v, OUT)

#if !defined(PSX_LEAN_OFF)
#undef PSX_LN_DECL
#undef PSX_LN_PUB
#undef PSX_LN_PUBX
#undef PSX_LN_ICACHE
#undef PSX_LN_CHARGE
#undef PSX_LN_EDGE
#undef PSX_LN_EDGE_FWD
#undef PSX_LN_SLICE
#undef PSX_LN_LOADW
#undef PSX_LN_LOADH
#undef PSX_LN_LOADB
#undef PSX_LN_LWC2
#undef PSX_LN_STOREW
#undef PSX_LN_STOREH
#undef PSX_LN_STOREB
#define PSX_LN_DECL     uint32_t _psx_lc = 0u, _psx_rem = ovl_refresh_rem_pm(); (void)_psx_rem;
#define PSX_LN_PUB()    do { if (_psx_lc) { ovl_ln_publish(_psx_lc); _psx_lc = 0u; } _psx_rem = 0u; } while (0)
#define PSX_LN_PUBX     ((_psx_lc ? (ovl_ln_publish(_psx_lc), _psx_lc = 0u) : 0u), _psx_rem = 0u),
#define PSX_LN_ICACHE(addr, OUT) do { \
    const uint32_t _b2a = (addr); \
    if (PSX_UNLIKELY(_psx_lc >= _psx_rem || \
                     (!*g_ovl_icache_turbo_skip_p && g_ovl_icache_tv_p[(_b2a & 0xFFCu) >> 2] != _b2a))) { \
        OUT const uint32_t _b2l = _psx_lc; _psx_lc = 0u; \
        _psx_rem = ovl_icache_miss_cold_lc(cpu, _b2a, _b2l); \
    } \
} while (0)
#define PSX_LN_CHARGE(n, OUT) do { \
    const uint32_t _b2c = (n); \
    if (PSX_LIKELY(_psx_lc < _psx_rem && _b2c < 0x40000000u)) { \
        _psx_lc += _b2c; \
    } else { \
        const uint32_t _b2r = ovl_charge_check_pm(); \
        if (PSX_LIKELY(_b2r != 0xFFFFFFFFu && _b2c < 0x40000000u && _psx_lc < 0xB0000000u)) { \
            _psx_rem = _b2r; \
            _psx_lc += _b2c; \
        } else { \
            OUT const uint32_t _b2l = _psx_lc; _psx_lc = 0u; \
            _psx_rem = ovl_charge_cold_lc(_b2l, _b2c); \
        } \
    } \
} while (0)
#define PSX_LN_EDGE(pc, OUT, IN) do { \
    const uint32_t _b2p = (pc), _b2l = _psx_lc; _psx_lc = 0u; \
    const uint32_t _b2e = ovl_edge_fast_pm(cpu, _b2p, _b2l); \
    if (PSX_LIKELY((int32_t)_b2e >= 0)) { _psx_rem = _b2e; } \
    else { OUT _psx_rem = ovl_edge_cold_lc(cpu, _b2p, _b2e == 0xFFFFFFFFu ? _b2l : 0u); IN } \
} while (0)
#define PSX_LN_EDGE_FWD(pc, OUT, IN) PSX_LN_EDGE(pc, OUT, IN)
#define PSX_LN_SLICE(addr, n, se, OUT, IN) do { \
    if (PSX_UNLIKELY(_psx_lc >= _psx_rem || *g_ovl_precise_slice_p != 0)) { \
        OUT const uint32_t _b2l = _psx_lc; _psx_lc = 0u; \
        const uint32_t _b2s = ovl_slice_block_cold_lc(cpu, (addr), (n), (se), _b2l); \
        if ((int32_t)_b2s < 0) return; \
        _psx_rem = _b2s; IN \
    } \
} while (0)
#define PSX_LN_OVL_LOAD_(T, fn, packed, addr, rt, mask, OUT) ({ \
    const uint32_t _b2a = (addr); T _b2v; \
    if (PSX_UNLIKELY(!fn((packed), _b2a, &_b2v, &_psx_lc, _psx_rem))) { \
        OUT const uint32_t _b2l = _psx_lc; _psx_lc = 0u; \
        const uint64_t _b2r = fn##_cold_lc((packed), cpu, _b2a, _b2l); \
        _b2v = (T)_b2r; _psx_rem = (uint32_t)(_b2r >> 32); \
        (void)(rt); (void)(mask); \
    } \
    _b2v; })
#define PSX_LN_LOADW(pk, a, rt, m, OUT) PSX_LN_OVL_LOAD_(uint32_t, ovl_ln_load_word, pk, a, rt, m, OUT)
#define PSX_LN_LOADH(pk, a, rt, m, OUT) PSX_LN_OVL_LOAD_(uint16_t, ovl_ln_load_half, pk, a, rt, m, OUT)
#define PSX_LN_LOADB(pk, a, rt, m, OUT) PSX_LN_OVL_LOAD_(uint8_t,  ovl_ln_load_byte, pk, a, rt, m, OUT)
#define PSX_LN_LWC2(pk, a, OUT)         PSX_LN_OVL_LOAD_(uint32_t, ovl_ln_lwc2,      pk, a, 0u, 0u, OUT)
#define PSX_LN_OVL_STORE_(T, kind, size, track, addr, val, OUT) do { \
    const uint32_t _b2a = (addr); const T _b2v = (val); \
    uint8_t *_b2p = (cpu->write_##kind == g_ovl_psx_write_##kind##_fn) \
                        ? ovl_store_ptr(cpu, _b2a, (size), _psx_lc, _psx_rem) : NULL; \
    if (PSX_LIKELY(_b2p != NULL)) { \
        (*g_ovl_guest_store_count_p)++; \
        track \
        memcpy(_b2p, &_b2v, (size)); \
    } else { \
        OUT const uint32_t _b2l = _psx_lc; _psx_lc = 0u; \
        _psx_rem = ovl_store_##kind##_cold_lc(cpu, _b2a, _b2v, _b2l); \
    } \
} while (0)
#define PSX_LN_STOREW(a, v, OUT) PSX_LN_OVL_STORE_(uint32_t, word, 4u, PSX_OVL_TRACK_W(_b2a, _b2v), a, v, OUT)
#define PSX_LN_STOREH(a, v, OUT) PSX_LN_OVL_STORE_(uint16_t, half, 2u, PSX_OVL_TRACK_HB, a, v, OUT)
#define PSX_LN_STOREB(a, v, OUT) PSX_LN_OVL_STORE_(uint8_t,  byte, 1u, PSX_OVL_TRACK_HB, a, v, OUT)
#endif /* !PSX_LEAN_OFF */
#endif /* PSX_GPR_LOCALS */
#endif /* PSX_OVERLAY_TIER >= 1 */
/* ----------------------------------------------------------------------- */
