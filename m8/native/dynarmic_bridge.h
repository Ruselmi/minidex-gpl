// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct M8DynarmicHandle M8DynarmicHandle;

// Must match Rust `#[repr(C)] struct Arm64CpuState` in src/arm64_jit.rs.
typedef struct M8Arm64CpuState {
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

typedef uint8_t (*M8ReadU8Fn)(void* ctx, uint64_t va);
typedef uint32_t (*M8ReadU32Fn)(void* ctx, uint64_t va);
typedef uint64_t (*M8ReadU64Fn)(void* ctx, uint64_t va);
typedef void (*M8WriteU8Fn)(void* ctx, uint64_t va, uint8_t val);
typedef void (*M8WriteU32Fn)(void* ctx, uint64_t va, uint32_t val);
typedef void (*M8WriteU64Fn)(void* ctx, uint64_t va, uint64_t val);
typedef void (*M8SvcFn)(void* ctx, uint32_t swi);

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

M8DynarmicHandle* m8_dynarmic_create(const M8MemoryCallbacks* callbacks);
void m8_dynarmic_destroy(M8DynarmicHandle* handle);
uint64_t m8_dynarmic_run(M8DynarmicHandle* handle, M8Arm64CpuState* cpu, uint64_t max_cycles);

#ifdef __cplusplus
}
#endif
