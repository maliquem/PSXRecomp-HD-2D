/* fastmem_win.c — Windows 4 GiB Virtual Fastmem (VirtualAlloc2 + MapViewOfFile3 + VEH).
 *
 * Dynamic API loading from kernelbase.dll ensures zero link dependency on
 * onecore.lib and clean fallback to software memory on Windows < 1803 or when
 * PSX_FASTMEM=0 is set. */

#include "psx_fastmem.h"
#include <stdlib.h>
#include <string.h>

uint8_t *g_psx_fastmem_base = NULL;
uint8_t *g_psx_ram_host_rw = NULL;
uint8_t *g_psx_scratch_host_rw = NULL;
int      g_psx_isc_isolated = 0;
uint64_t g_psx_fastmem_code_faults = 0;
uint64_t g_psx_fastmem_isc_faults = 0;

static PsxFastmemCodeWriteCb s_code_write_cb = NULL;
static PsxFastmemIscWriteCb  s_isc_write_cb  = NULL;

void psx_fastmem_set_callbacks(PsxFastmemCodeWriteCb on_code_write,
                               PsxFastmemIscWriteCb on_isc_write) {
    s_code_write_cb = on_code_write;
    s_isc_write_cb  = on_isc_write;
}

#if !defined(_WIN32) || !defined(_M_X64) && !defined(__x86_64__)

int psx_fastmem_init(uint32_t ram_bytes) { (void)ram_bytes; return 0; }
int psx_fastmem_set_ram_size(uint32_t ram_bytes) { (void)ram_bytes; return 0; }
void psx_fastmem_shutdown(void) {}
void psx_fastmem_protect_code_page(uint32_t page_idx, int readonly) { (void)page_idx; (void)readonly; }
void psx_fastmem_unprotect_all_pages(void) {}
void psx_fastmem_set_isc_isolated(int isolated) { g_psx_isc_isolated = isolated ? 1 : 0; }

#else

#define WIN32_LEAN_AND_MEAN
#include <windows.h>

#ifndef MEM_RESERVE_PLACEHOLDER
#define MEM_RESERVE_PLACEHOLDER 0x00040000
#endif
#ifndef MEM_PRESERVE_PLACEHOLDER
#define MEM_PRESERVE_PLACEHOLDER 0x00000002
#endif
#ifndef MEM_REPLACE_PLACEHOLDER
#define MEM_REPLACE_PLACEHOLDER 0x00004000
#endif
#ifndef MEM_COALESCE_PLACEHOLDERS
#define MEM_COALESCE_PLACEHOLDERS 0x00000001
#endif

typedef PVOID (WINAPI *PFN_VirtualAlloc2)(
    HANDLE Process, PVOID BaseAddress, SIZE_T Size,
    ULONG AllocationType, ULONG PageProtection,
    void *ExtendedParameters, ULONG ParameterCount);

typedef PVOID (WINAPI *PFN_MapViewOfFile3)(
    HANDLE FileMapping, HANDLE Process, PVOID BaseAddress,
    ULONG64 Offset, SIZE_T ViewSize, ULONG AllocationType,
    ULONG PageProtection, void *ExtendedParameters, ULONG ParameterCount);

typedef BOOL (WINAPI *PFN_UnmapViewOfFile2)(
    HANDLE Process, PVOID BaseAddress, ULONG UnmapFlags);

static PFN_VirtualAlloc2    s_VirtualAlloc2    = NULL;
static PFN_MapViewOfFile3   s_MapViewOfFile3   = NULL;
static PFN_UnmapViewOfFile2 s_UnmapViewOfFile2 = NULL;

enum {
    FM_RAM_MAX_BYTES   = 0x00800000u, /* 8 MiB max RAM */
    FM_RAM_RETAIL      = 0x00200000u, /* 2 MiB retail RAM */
    FM_SCRATCH_OFFSET  = 0x00800000u, /* section offset for 64 KiB scratch/guard */
    FM_SECTION_BYTES   = 0x00810000u, /* 8 MiB + 64 KiB */
    FM_PAGE_SIZE       = 0x1000u,
    FM_MAX_PAGES       = FM_RAM_MAX_BYTES / FM_PAGE_SIZE, /* 2048 pages */
    FM_NUM_RAM_SEGS    = 3
};

static const uint64_t kRamSegBases[FM_NUM_RAM_SEGS] = {
    0x00000000ULL, /* KUSEG */
    0x80000000ULL, /* KSEG0 */
    0xA0000000ULL  /* KSEG1 */
};

static HANDLE   s_section = NULL;
static PVOID    s_veh_handle = NULL;
static uint32_t s_mapped_ram_bytes = 0; /* 0, 2 MiB, or 8 MiB */
static uint8_t  s_page_ro[FM_MAX_PAGES];
static int      s_scratch_mapped = 0;

static int load_win_apis(void) {
    if (s_VirtualAlloc2 && s_MapViewOfFile3 && s_UnmapViewOfFile2)
        return 1;
    HMODULE kb = GetModuleHandleW(L"kernelbase.dll");
    if (!kb) kb = LoadLibraryW(L"kernelbase.dll");
    if (!kb) return 0;
    s_VirtualAlloc2    = (PFN_VirtualAlloc2)(void *)GetProcAddress(kb, "VirtualAlloc2");
    s_MapViewOfFile3   = (PFN_MapViewOfFile3)(void *)GetProcAddress(kb, "MapViewOfFile3");
    s_UnmapViewOfFile2 = (PFN_UnmapViewOfFile2)(void *)GetProcAddress(kb, "UnmapViewOfFile2");
    return (s_VirtualAlloc2 && s_MapViewOfFile3 && s_UnmapViewOfFile2) ? 1 : 0;
}

/* Minimal x86-64 store instruction length decoder for COP0 IsC=1 discard.
 * Handles legacy prefixes (66/67/F0/F2/F3/segment), REX (40..4F),
 * MOV r/m8/16/32/64 <- r (88/89) and MOV r/m8/16/32/64 <- imm (C6/C7),
 * ModRM + SIB + disp8/disp32 + imm8/imm16/imm32. Returns 0 on unrecognized op. */
static size_t decode_x64_mov_store_len(const uint8_t *p) {
    size_t i = 0;
    int op66 = 0;
    int rex_w = 0;

    /* Legacy prefixes (up to 4) */
    while (i < 6) {
        uint8_t b = p[i];
        if (b == 0x66u) { op66 = 1; i++; continue; }
        if (b == 0x67u || b == 0x26u || b == 0x2Eu || b == 0x36u ||
            b == 0x3Eu || b == 0x64u || b == 0x65u || b == 0xF0u ||
            b == 0xF2u || b == 0xF3u) {
            i++;
            continue;
        }
        break;
    }
    /* Optional REX prefix */
    if ((p[i] & 0xF0u) == 0x40u) {
        rex_w = (p[i] & 0x08u) != 0;
        i++;
    }
    uint8_t op = p[i++];
    size_t imm_bytes = 0;
    if (op == 0x88u || op == 0x89u) {
        imm_bytes = 0;
    } else if (op == 0xC6u) {
        imm_bytes = 1;
    } else if (op == 0xC7u) {
        imm_bytes = (op66 && !rex_w) ? 2 : 4;
    } else {
        return 0;
    }

    uint8_t modrm = p[i++];
    uint8_t mod = (modrm >> 6) & 3u;
    uint8_t rm  = modrm & 7u;
    if (mod == 3u) return 0; /* register-register cannot fault */

    if (rm == 4u) {
        /* SIB byte present */
        uint8_t sib = p[i++];
        uint8_t base = sib & 7u;
        if (mod == 0u && base == 5u) i += 4; /* disp32 */
    } else if (mod == 0u && rm == 5u) {
        i += 4; /* RIP-relative disp32 */
    }

    if (mod == 1u) i += 1;      /* disp8 */
    else if (mod == 2u) i += 4; /* disp32 */

    return i + imm_bytes;
}

static void apply_page_protect_locked(uint32_t page_idx, DWORD prot, int include_kseg1) {
    if (!g_psx_fastmem_base || !s_mapped_ram_bytes) return;
    const uint32_t max_pg = s_mapped_ram_bytes / FM_PAGE_SIZE;
    if (page_idx >= max_pg) return;
    const uint32_t mirrors = FM_RAM_MAX_BYTES / s_mapped_ram_bytes; /* 4 or 1 */
    const int nsegs = include_kseg1 ? FM_NUM_RAM_SEGS : 2; /* KUSEG+KSEG0 or all 3 */
    const uint64_t pg_off = (uint64_t)page_idx * FM_PAGE_SIZE;
    for (int s = 0; s < nsegs; s++) {
        for (uint32_t m = 0; m < mirrors; m++) {
            void *addr = g_psx_fastmem_base + kRamSegBases[s] +
                         (uint64_t)m * s_mapped_ram_bytes + pg_off;
            DWORD old_prot = 0;
            VirtualProtect(addr, FM_PAGE_SIZE, prot, &old_prot);
        }
    }
}

static LONG CALLBACK psx_fastmem_veh(PEXCEPTION_POINTERS ep) {
    if (!ep || !ep->ExceptionRecord || !ep->ContextRecord)
        return EXCEPTION_CONTINUE_SEARCH;
    if (ep->ExceptionRecord->ExceptionCode != EXCEPTION_ACCESS_VIOLATION)
        return EXCEPTION_CONTINUE_SEARCH;
    if (!g_psx_fastmem_base)
        return EXCEPTION_CONTINUE_SEARCH;

    const uintptr_t base = (uintptr_t)g_psx_fastmem_base;
    const uintptr_t fault = (uintptr_t)ep->ExceptionRecord->ExceptionInformation[1];
    if (fault < base || fault >= base + 0x100000000ULL)
        return EXCEPTION_CONTINUE_SEARCH;

    const ULONG_PTR access_type = ep->ExceptionRecord->ExceptionInformation[0]; /* 0=read, 1=write */
    const uint32_t guest_addr = (uint32_t)(fault - base);

    /* Case 1: COP0 Status.IsC == 1 write isolation (KUSEG / KSEG0 RAM only). */
    if (g_psx_isc_isolated && access_type == 1 && guest_addr < 0xA0000000u &&
        psx_fm_is_ram_fast(guest_addr)) {
        if (s_isc_write_cb) s_isc_write_cb(guest_addr);
        const uint8_t *rip = (const uint8_t *)(uintptr_t)ep->ContextRecord->Rip;
        const size_t len = decode_x64_mov_store_len(rip);
        if (len > 0) {
            g_psx_fastmem_isc_faults++;
            ep->ContextRecord->Rip += len;
            return EXCEPTION_CONTINUE_EXECUTION;
        }
        return EXCEPTION_CONTINUE_SEARCH;
    }

    /* Case 2: Guest write to a PAGE_READONLY code/overlay RAM page. */
    if (access_type == 1 && psx_fm_is_ram_fast(guest_addr) && s_mapped_ram_bytes) {
        const uint32_t phys = (guest_addr & 0x1FFFFFFFu) & (s_mapped_ram_bytes - 1u);
        const uint32_t pg = phys / FM_PAGE_SIZE;
        if (pg < FM_MAX_PAGES && s_page_ro[pg]) {
            s_page_ro[pg] = 0;
            g_psx_fastmem_code_faults++;
            if (s_code_write_cb) s_code_write_cb(guest_addr);
            apply_page_protect_locked(pg, PAGE_READWRITE, 1);
            /* Re-execute the native x86 MOV instruction immediately at full speed. */
            return EXCEPTION_CONTINUE_EXECUTION;
        }
    }

    return EXCEPTION_CONTINUE_SEARCH;
}

static int split_placeholder(uint64_t offset, SIZE_T size) {
    if (!VirtualFree(g_psx_fastmem_base + offset, size,
                     MEM_RELEASE | MEM_PRESERVE_PLACEHOLDER)) {
        return 0;
    }
    return 1;
}

static int map_ram_views(uint32_t ram_bytes) {
    const uint32_t mirrors = FM_RAM_MAX_BYTES / ram_bytes; /* 4 (2 MiB) or 1 (8 MiB) */
    for (int s = 0; s < FM_NUM_RAM_SEGS; s++) {
        for (uint32_t m = 0; m < mirrors; m++) {
            const uint64_t off = kRamSegBases[s] + (uint64_t)m * ram_bytes;
            if (mirrors > 1) {
                /* Split each 2 MiB slice out of the 8 MiB segment placeholder. */
                if (m + 1 < mirrors) {
                    if (!split_placeholder(off, ram_bytes)) return 0;
                }
            }
            PVOID view = s_MapViewOfFile3(
                s_section, GetCurrentProcess(),
                g_psx_fastmem_base + off,
                0ULL, ram_bytes,
                MEM_REPLACE_PLACEHOLDER, PAGE_READWRITE,
                NULL, 0);
            if (!view) return 0;
        }
    }
    s_mapped_ram_bytes = ram_bytes;
    return 1;
}

static void unmap_ram_views(void) {
    if (!g_psx_fastmem_base || !s_mapped_ram_bytes) return;
    const uint32_t mirrors = FM_RAM_MAX_BYTES / s_mapped_ram_bytes;
    for (int s = 0; s < FM_NUM_RAM_SEGS; s++) {
        for (uint32_t m = 0; m < mirrors; m++) {
            const uint64_t off = kRamSegBases[s] + (uint64_t)m * s_mapped_ram_bytes;
            s_UnmapViewOfFile2(GetCurrentProcess(), g_psx_fastmem_base + off,
                               MEM_PRESERVE_PLACEHOLDER);
        }
        if (mirrors > 1) {
            /* Coalesce the 4x 2 MiB placeholders back into a single 8 MiB placeholder. */
            VirtualFree(g_psx_fastmem_base + kRamSegBases[s], FM_RAM_MAX_BYTES,
                        MEM_RELEASE | MEM_COALESCE_PLACEHOLDERS);
        }
    }
    s_mapped_ram_bytes = 0;
}

int psx_fastmem_init(uint32_t ram_bytes) {
    if (ram_bytes != FM_RAM_RETAIL && ram_bytes != FM_RAM_MAX_BYTES)
        ram_bytes = FM_RAM_RETAIL;

    const char *env = getenv("PSX_FASTMEM");
    if (env && env[0] == '0') {
        if (g_psx_fastmem_base) psx_fastmem_shutdown();
        return 0;
    }

    /* Already initialized: simply re-latch RAM geometry if needed. */
    if (g_psx_fastmem_base) {
        return psx_fastmem_set_ram_size(ram_bytes);
    }

    if (!load_win_apis())
        return 0;

    s_section = CreateFileMappingW(
        INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE,
        0, FM_SECTION_BYTES, NULL);
    if (!s_section)
        return 0;

    /* Separate always-RW host views (DMA, fread, savestates, memory.c). */
    g_psx_ram_host_rw = (uint8_t *)MapViewOfFile(
        s_section, FILE_MAP_ALL_ACCESS, 0, 0, FM_RAM_MAX_BYTES + FM_PAGE_SIZE);
    g_psx_scratch_host_rw = (uint8_t *)MapViewOfFile(
        s_section, FILE_MAP_ALL_ACCESS, 0, FM_SCRATCH_OFFSET, 0x10000u);
    if (!g_psx_ram_host_rw || !g_psx_scratch_host_rw) {
        psx_fastmem_shutdown();
        return 0;
    }

    /* Reserve 4 GiB placeholder arena. */
    g_psx_fastmem_base = (uint8_t *)s_VirtualAlloc2(
        GetCurrentProcess(), NULL, 0x100000000ULL,
        MEM_RESERVE | MEM_RESERVE_PLACEHOLDER, PAGE_NOACCESS,
        NULL, 0);
    if (!g_psx_fastmem_base) {
        psx_fastmem_shutdown();
        return 0;
    }

    /* Carve out exact placeholders for the 3 RAM 8 MiB windows and 2 Scratchpad
     * 64 KiB windows (KUSEG + KSEG0; KSEG1 0xBF800000 stays PAGE_NOACCESS). */
    if (!split_placeholder(0x00000000ULL, FM_RAM_MAX_BYTES) ||
        !split_placeholder(0x1F800000ULL, 0x10000u) ||
        !split_placeholder(0x80000000ULL, FM_RAM_MAX_BYTES) ||
        !split_placeholder(0x9F800000ULL, 0x10000u) ||
        !split_placeholder(0xA0000000ULL, FM_RAM_MAX_BYTES)) {
        psx_fastmem_shutdown();
        return 0;
    }

    /* Map KUSEG and KSEG0 Scratchpad (64 KiB view at section offset 0x800000;
     * page 0 = 0x000..0xFFF RW, pages 1..15 = 0x1000..0xFFFF PAGE_NOACCESS so
     * MMIO 0x1F801xxx is never writable through the scratchpad view). */
    const uint64_t scratch_segs[2] = { 0x1F800000ULL, 0x9F800000ULL };
    for (int i = 0; i < 2; i++) {
        PVOID v = s_MapViewOfFile3(
            s_section, GetCurrentProcess(),
            g_psx_fastmem_base + scratch_segs[i],
            FM_SCRATCH_OFFSET, 0x10000u,
            MEM_REPLACE_PLACEHOLDER, PAGE_READWRITE,
            NULL, 0);
        if (!v) {
            psx_fastmem_shutdown();
            return 0;
        }
        DWORD old_prot = 0;
        VirtualProtect(g_psx_fastmem_base + scratch_segs[i] + FM_PAGE_SIZE,
                       0x10000u - FM_PAGE_SIZE, PAGE_NOACCESS, &old_prot);
    }
    s_scratch_mapped = 1;

    if (!map_ram_views(ram_bytes)) {
        psx_fastmem_shutdown();
        return 0;
    }

    memset(s_page_ro, 0, sizeof(s_page_ro));
    g_psx_isc_isolated = 0;
    s_veh_handle = AddVectoredExceptionHandler(1, psx_fastmem_veh);
    if (!s_veh_handle) {
        psx_fastmem_shutdown();
        return 0;
    }
    return 1;
}

int psx_fastmem_set_ram_size(uint32_t ram_bytes) {
    if (!g_psx_fastmem_base) return 0;
    if (ram_bytes != FM_RAM_RETAIL && ram_bytes != FM_RAM_MAX_BYTES)
        ram_bytes = FM_RAM_RETAIL;
    if (ram_bytes == s_mapped_ram_bytes) {
        psx_fastmem_unprotect_all_pages();
        return 1;
    }
    unmap_ram_views();
    memset(s_page_ro, 0, sizeof(s_page_ro));
    g_psx_isc_isolated = 0;
    if (!map_ram_views(ram_bytes)) {
        psx_fastmem_shutdown();
        return 0;
    }
    return 1;
}

void psx_fastmem_protect_code_page(uint32_t page_idx, int readonly) {
    if (!g_psx_fastmem_base || !s_mapped_ram_bytes) return;
    const uint32_t max_pg = s_mapped_ram_bytes / FM_PAGE_SIZE;
    if (page_idx >= max_pg) return;
    const uint8_t want = readonly ? 1u : 0u;
    if (s_page_ro[page_idx] == want) return;
    s_page_ro[page_idx] = want;
    if (g_psx_isc_isolated) {
        /* KUSEG/KSEG0 stay PAGE_NOACCESS until IsC clears; update KSEG1 now. */
        const uint32_t mirrors = FM_RAM_MAX_BYTES / s_mapped_ram_bytes;
        const uint64_t pg_off = (uint64_t)page_idx * FM_PAGE_SIZE;
        const DWORD prot = want ? PAGE_READONLY : PAGE_READWRITE;
        for (uint32_t m = 0; m < mirrors; m++) {
            DWORD old_prot = 0;
            VirtualProtect(g_psx_fastmem_base + kRamSegBases[2] +
                           (uint64_t)m * s_mapped_ram_bytes + pg_off,
                           FM_PAGE_SIZE, prot, &old_prot);
        }
        return;
    }
    apply_page_protect_locked(page_idx, want ? PAGE_READONLY : PAGE_READWRITE, 1);
}

void psx_fastmem_unprotect_all_pages(void) {
    if (!g_psx_fastmem_base || !s_mapped_ram_bytes) return;
    const uint32_t max_pg = s_mapped_ram_bytes / FM_PAGE_SIZE;
    for (uint32_t pg = 0; pg < max_pg; pg++) {
        if (s_page_ro[pg]) {
            s_page_ro[pg] = 0;
            if (!g_psx_isc_isolated)
                apply_page_protect_locked(pg, PAGE_READWRITE, 1);
        }
    }
}

void psx_fastmem_set_isc_isolated(int isolated) {
    const int want = isolated ? 1 : 0;
    if (want == g_psx_isc_isolated) return;
    g_psx_isc_isolated = want;
    if (!g_psx_fastmem_base || !s_mapped_ram_bytes) return;

    const uint32_t mirrors = FM_RAM_MAX_BYTES / s_mapped_ram_bytes;
    if (want) {
        /* Isolate KUSEG (0x00000000) and KSEG0 (0x80000000); leave KSEG1 intact.
         * VirtualProtect cannot span multiple MapViewOfFile3 views in one call. */
        for (int s = 0; s < 2; s++) {
            for (uint32_t m = 0; m < mirrors; m++) {
                DWORD old_prot = 0;
                VirtualProtect(g_psx_fastmem_base + kRamSegBases[s] +
                               (uint64_t)m * s_mapped_ram_bytes,
                               s_mapped_ram_bytes, PAGE_NOACCESS, &old_prot);
            }
        }
    } else {
        /* Restore KUSEG and KSEG0 RAM views to RW, then re-apply any RO code pages. */
        for (int s = 0; s < 2; s++) {
            for (uint32_t m = 0; m < mirrors; m++) {
                DWORD old_prot = 0;
                VirtualProtect(g_psx_fastmem_base + kRamSegBases[s] +
                               (uint64_t)m * s_mapped_ram_bytes,
                               s_mapped_ram_bytes, PAGE_READWRITE, &old_prot);
            }
        }
        const uint32_t max_pg = s_mapped_ram_bytes / FM_PAGE_SIZE;
        for (uint32_t pg = 0; pg < max_pg; pg++) {
            if (s_page_ro[pg])
                apply_page_protect_locked(pg, PAGE_READONLY, 0);
        }
    }
}

void psx_fastmem_shutdown(void) {
    if (s_veh_handle) {
        RemoveVectoredExceptionHandler(s_veh_handle);
        s_veh_handle = NULL;
    }
    if (g_psx_fastmem_base) {
        unmap_ram_views();
        if (s_scratch_mapped) {
            s_UnmapViewOfFile2(GetCurrentProcess(), g_psx_fastmem_base + 0x1F800000ULL,
                               MEM_PRESERVE_PLACEHOLDER);
            s_UnmapViewOfFile2(GetCurrentProcess(), g_psx_fastmem_base + 0x9F800000ULL,
                               MEM_PRESERVE_PLACEHOLDER);
            s_scratch_mapped = 0;
        }
        VirtualFree(g_psx_fastmem_base, 0x100000000ULL,
                    MEM_RELEASE | MEM_COALESCE_PLACEHOLDERS);
        VirtualFree(g_psx_fastmem_base, 0, MEM_RELEASE);
        g_psx_fastmem_base = NULL;
    }
    if (g_psx_ram_host_rw) {
        UnmapViewOfFile(g_psx_ram_host_rw);
        g_psx_ram_host_rw = NULL;
    }
    if (g_psx_scratch_host_rw) {
        UnmapViewOfFile(g_psx_scratch_host_rw);
        g_psx_scratch_host_rw = NULL;
    }
    if (s_section) {
        CloseHandle(s_section);
        s_section = NULL;
    }
    s_mapped_ram_bytes = 0;
    g_psx_isc_isolated = 0;
    memset(s_page_ro, 0, sizeof(s_page_ro));
}

#endif
