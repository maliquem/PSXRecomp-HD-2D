#ifndef PSX_FASTMEM_H
#define PSX_FASTMEM_H

/* Windows 4 GiB Virtual Fastmem (VirtualAlloc2 + MapViewOfFile3 + VEH).
 *
 * Pure C11 / TinyCC-safe header. Maps PS1 KUSEG/KSEG0/KSEG1 main RAM (4x 2 MiB
 * mirrors in retail mode or 1x 8 MiB in 8 MiB mode) and KUSEG/KSEG0 Scratchpad
 * into a 4 GiB virtual placeholder arena backed by one shared section.
 *
 * MMIO (0x1F801xxx) and BIOS (0x1FCxxxxx) NEVER raise VEH exceptions because
 * psx_fm_is_ram_fast / psx_fm_is_scratch_fast filter them in user-space in 2
 * instructions. The VEH handles only:
 *   1. Guest writes to PAGE_READONLY code/overlay pages (SMC invalidation)
 *   2. Guest RAM writes during COP0 Status.IsC == 1 (cache isolation)
 *
 * Host DMA / fread / memcpy writes through a separate always-RW host view
 * (g_psx_ram_host_rw / g_psx_scratch_host_rw) sharing the same physical pages.
 *
 * Kill-switch: PSX_FASTMEM=0 leaves g_psx_fastmem_base == NULL and routes all
 * accesses through the canonical software path. */

#include <stdint.h>
#include "psx_abi.h"

#ifdef __cplusplus
extern "C" {
#endif

/* Base pointer of the 4 GiB fastmem arena, or NULL when disabled/unavailable. */
extern uint8_t *g_psx_fastmem_base;
/* Host-only always-PAGE_READWRITE views over the same backing section. */
extern uint8_t *g_psx_ram_host_rw;
extern uint8_t *g_psx_scratch_host_rw;
/* Nonzero while COP0 Status.IsC == 1 isolates KUSEG/KSEG0 RAM writes. */
extern int      g_psx_isc_isolated;
/* Telemetry counters. */
extern uint64_t g_psx_fastmem_code_faults;
extern uint64_t g_psx_fastmem_isc_faults;

typedef void (*PsxFastmemCodeWriteCb)(uint32_t guest_addr);
typedef void (*PsxFastmemIscWriteCb)(uint32_t guest_addr);

/* Initialize (or re-latch RAM size on) the 4 GiB fastmem arena.
 * ram_bytes must be 0x200000 (2 MiB) or 0x800000 (8 MiB).
 * Returns 1 if Fastmem is active, 0 on fallback (g_psx_fastmem_base == NULL). */
int  psx_fastmem_init(uint32_t ram_bytes);
int  psx_fastmem_set_ram_size(uint32_t ram_bytes);
void psx_fastmem_shutdown(void);

/* Register runtime callbacks invoked from the VEH on code-page / IsC writes. */
void psx_fastmem_set_callbacks(PsxFastmemCodeWriteCb on_code_write,
                               PsxFastmemIscWriteCb on_isc_write);

/* Protect or unprotect a single 4 KiB RAM page (page_idx = phys_off >> 12)
 * across all mirrored KUSEG/KSEG0/KSEG1 views. */
void psx_fastmem_protect_code_page(uint32_t page_idx, int readonly);
/* Bulk reset: mark all RAM pages PAGE_READWRITE (called on boot / reset). */
void psx_fastmem_unprotect_all_pages(void);

/* Toggle COP0 Status.IsC cache isolation: switches KUSEG/KSEG0 RAM views to
 * PAGE_NOACCESS while leaving KSEG1 (uncached) untouched. */
void psx_fastmem_set_isc_isolated(int isolated);

/* Fast user-space segment filters (ZERO VEH on MMIO/BIOS/unmapped):
 *
 * psx_fm_is_ram_fast(addr):
 *   TRUE iff addr is in KUSEG RAM (0x00000000..0x007FFFFF),
 *   KSEG0 RAM (0x80000000..0x807FFFFF), or KSEG1 RAM (0xA0000000..0xA07FFFFF).
 *   Rejects 0x20000000, 0x40000000, 0x60000000, 0xC0000000+, MMIO, BIOS.
 *
 * psx_fm_is_scratch_fast(addr, size):
 *   TRUE iff [addr, addr+size) lies inside KUSEG (0x1F800000..0x1F8003FF) or
 *   KSEG0 (0x9F800000..0x9F8003FF) scratchpad. Rejects KSEG1 0xBF800000. */
static inline int psx_fm_is_ram_fast(uint32_t addr) {
    return ((addr & 0x5F800000u) == 0u) & ((addr & 0xA0000000u) != 0x20000000u);
}

static inline int psx_fm_is_scratch_fast(uint32_t addr, uint32_t size) {
    return ((addr & 0x7FFFFC00u) == 0x1F800000u) &
           ((addr & 0x3FFu) <= (1024u - size));
}

#ifdef __cplusplus
}
#endif

#endif /* PSX_FASTMEM_H */
