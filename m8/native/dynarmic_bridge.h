// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

// Bump whenever the layout of M8Arm64CpuState or the M8MemoryCallbacks table
// changes. Callers should compare this with m8_dynarmic_abi_version().
#define M8_DYNARMIC_ABI_VERSION 1u

typedef struct M8DynarmicHandle M8DynarmicHandle;

#if defined(__cplusplus)
#define M8_DYNARMIC_ALIGNAS(n) alignas(n)
#elif defined(__STDC_VERSION__) && __STDC_VERSION__ >= 201112L
#define M8_DYNARMIC_ALIGNAS(n) _Alignas(n)
#else
#define M8_DYNARMIC_ALIGNAS(n)
#endif

// Must match Rust `#[repr(C)] struct Arm64CpuState` in src/arm64_jit.rs.
// `v` is 16 x uint64_t here and `[u128; 8]` in Rust, which gives the whole
// struct 16-byte alignment in Rust; align the C layout to match.
typedef struct M8_DYNARMIC_ALIGNAS(16) M8Arm64CpuState {
    uint64_t x[31];
    uint64_t sp;
    uint64_t pc;
    uint32_t nzcv;
    uint32_t halted;
    uint64_t tpidr_el0;
    int32_t exit_code;
    int32_t _pad;
    uint64_t v[16];
} M8Arm64CpuState;

#undef M8_DYNARMIC_ALIGNAS

#if defined(__cplusplus)
static_assert(sizeof(M8Arm64CpuState) == 416, "M8Arm64CpuState ABI size drift");
static_assert(alignof(M8Arm64CpuState) == 16, "M8Arm64CpuState ABI alignment drift");
static_assert(offsetof(M8Arm64CpuState, x) == 0, "M8Arm64CpuState::x offset drift");
static_assert(offsetof(M8Arm64CpuState, sp) == 248, "M8Arm64CpuState::sp offset drift");
static_assert(offsetof(M8Arm64CpuState, pc) == 256, "M8Arm64CpuState::pc offset drift");
static_assert(offsetof(M8Arm64CpuState, nzcv) == 264, "M8Arm64CpuState::nzcv offset drift");
static_assert(offsetof(M8Arm64CpuState, halted) == 268, "M8Arm64CpuState::halted offset drift");
static_assert(offsetof(M8Arm64CpuState, tpidr_el0) == 272, "M8Arm64CpuState::tpidr_el0 offset drift");
static_assert(offsetof(M8Arm64CpuState, exit_code) == 280, "M8Arm64CpuState::exit_code offset drift");
static_assert(offsetof(M8Arm64CpuState, v) == 288, "M8Arm64CpuState::v offset drift");
#endif

typedef uint8_t (*M8ReadU8Fn)(void* ctx, uint64_t va);
typedef uint32_t (*M8ReadU32Fn)(void* ctx, uint64_t va);
typedef uint64_t (*M8ReadU64Fn)(void* ctx, uint64_t va);
typedef void (*M8WriteU8Fn)(void* ctx, uint64_t va, uint8_t val);
typedef void (*M8WriteU32Fn)(void* ctx, uint64_t va, uint32_t val);
typedef void (*M8WriteU64Fn)(void* ctx, uint64_t va, uint64_t val);
typedef void (*M8SvcFn)(void* ctx, uint32_t swi);

// Every callback receives the opaque `ctx` supplied at creation. Any callback
// pointer may be NULL; reads then return 0 and writes are dropped. Callbacks
// are only invoked from inside m8_dynarmic_run() on the calling thread.
typedef struct M8MemoryCallbacks {
    void* ctx;
    M8ReadU8Fn read_u8;
    M8ReadU32Fn read_u32;
    M8ReadU64Fn read_u64;
    M8WriteU8Fn write_u8;
    M8WriteU32Fn write_u32;
    M8WriteU64Fn write_u64;
    M8SvcFn call_svc;
} M8MemoryCallbacks;

uint32_t m8_dynarmic_abi_version(void);
uint32_t m8_dynarmic_cpu_state_size(void);

// Thread-local message describing the most recent create/run/destroy failure.
// Empty when the last call succeeded. The pointer remains valid until the next
// bridge call on the same thread.
const char* m8_dynarmic_last_error(void);

// Returns NULL on failure (never throws); use m8_dynarmic_last_error() for why.
M8DynarmicHandle* m8_dynarmic_create(const M8MemoryCallbacks* callbacks);

// Safe to call with NULL. Must not run concurrently with m8_dynarmic_run() on
// the same handle (runs are serialized per handle, destruction is not).
void m8_dynarmic_destroy(M8DynarmicHandle* handle);

// Copies `cpu` into the JIT, runs for at most `max_cycles` emulated ticks (0
// selects the default budget), and copies the architectural state back.
// Concurrent calls on one handle are serialized. Returns the resulting PC, or
// 0 for invalid arguments (never throws, never unwinds across the ABI).
uint64_t m8_dynarmic_run(M8DynarmicHandle* handle, M8Arm64CpuState* cpu, uint64_t max_cycles);

#ifdef __cplusplus
}
#endif
