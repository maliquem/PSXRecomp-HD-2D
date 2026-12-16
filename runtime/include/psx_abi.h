#ifndef PSX_ABI_H
#define PSX_ABI_H

/* C11-safe calling convention & cold-path attributes.
 * Clang on x86_64 supports preserve_most in both C11 and C++ modes, keeping
 * RAX/RCX/RDX/R8-R10 and all callee-saved GPRs live across cold helper calls
 * (only R11 and any return register RAX are clobbered).
 * Guarded away on TinyCC (__TINYC__), GCC, and non-x86_64 targets. */
#if defined(__clang__) && defined(__x86_64__) && !defined(__TINYC__)
#  define PSX_PRESERVE_MOST __attribute__((preserve_most))
#  define PSX_COLD_HELPER   __attribute__((preserve_most, noinline, cold))
#elif (defined(__clang__) || defined(__GNUC__)) && !defined(__TINYC__)
#  define PSX_PRESERVE_MOST
#  define PSX_COLD_HELPER   __attribute__((noinline, cold))
#else
#  define PSX_PRESERVE_MOST
#  define PSX_COLD_HELPER
#endif

#if (defined(__clang__) || defined(__GNUC__)) && !defined(__TINYC__)
#  define PSX_LIKELY(x)   __builtin_expect(!!(x), 1)
#  define PSX_UNLIKELY(x) __builtin_expect(!!(x), 0)
#else
#  define PSX_LIKELY(x)   (x)
#  define PSX_UNLIKELY(x) (x)
#endif

#endif /* PSX_ABI_H */
