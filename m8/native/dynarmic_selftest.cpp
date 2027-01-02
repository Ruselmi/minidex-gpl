// SPDX-License-Identifier: GPL-3.0-or-later
// Standalone self-test for the C++ Dynarmic A64 bridge. Exercises the FFI
// boundary contract: ABI queries, null/misaligned argument handling, CPU state
// copy round-trip, memory callbacks, tick budgeting, and concurrent runs on one
// handle. Built by m8/native/CMakeLists.txt as `m8_dynarmic_selftest`.

#include "dynarmic_bridge.h"

#include <atomic>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <thread>

namespace {

constexpr uint64_t EXIT_SENTINEL_VA = 0x7FFFFFFFF000ULL;
constexpr uint64_t CODE_VA = 0x1000;
constexpr uint64_t DATA_VA = 0x2000;
constexpr std::size_t MEM_SIZE = 0x4000;

struct TestMemory {
    uint8_t bytes[MEM_SIZE] = {};
    std::atomic<uint64_t> reads{0};
    std::atomic<uint64_t> writes{0};
};

bool in_range(uint64_t va, std::size_t len) {
    return va < MEM_SIZE && len <= MEM_SIZE - va;
}

uint8_t test_read_u8(void* ctx, uint64_t va) {
    auto* mem = static_cast<TestMemory*>(ctx);
    mem->reads.fetch_add(1, std::memory_order_relaxed);
    return in_range(va, 1) ? mem->bytes[va] : 0;
}

uint32_t test_read_u32(void* ctx, uint64_t va) {
    auto* mem = static_cast<TestMemory*>(ctx);
    mem->reads.fetch_add(1, std::memory_order_relaxed);
    if (!in_range(va, 4)) return 0;
    uint32_t value = 0;
    std::memcpy(&value, &mem->bytes[va], 4);
    return value;
}

uint64_t test_read_u64(void* ctx, uint64_t va) {
    auto* mem = static_cast<TestMemory*>(ctx);
    mem->reads.fetch_add(1, std::memory_order_relaxed);
    if (!in_range(va, 8)) return 0;
    uint64_t value = 0;
    std::memcpy(&value, &mem->bytes[va], 8);
    return value;
}

void test_write_u8(void* ctx, uint64_t va, uint8_t val) {
    auto* mem = static_cast<TestMemory*>(ctx);
    mem->writes.fetch_add(1, std::memory_order_relaxed);
    if (in_range(va, 1)) mem->bytes[va] = val;
}

void test_write_u32(void* ctx, uint64_t va, uint32_t val) {
    auto* mem = static_cast<TestMemory*>(ctx);
    mem->writes.fetch_add(1, std::memory_order_relaxed);
    if (in_range(va, 4)) std::memcpy(&mem->bytes[va], &val, 4);
}

void test_write_u64(void* ctx, uint64_t va, uint64_t val) {
    auto* mem = static_cast<TestMemory*>(ctx);
    mem->writes.fetch_add(1, std::memory_order_relaxed);
    if (in_range(va, 8)) std::memcpy(&mem->bytes[va], &val, 8);
}

void test_svc(void*, uint32_t) {}

M8MemoryCallbacks make_callbacks(TestMemory* mem) {
    M8MemoryCallbacks cb{};
    cb.ctx = mem;
    cb.read_u8 = test_read_u8;
    cb.read_u32 = test_read_u32;
    cb.read_u64 = test_read_u64;
    cb.write_u8 = test_write_u8;
    cb.write_u32 = test_write_u32;
    cb.write_u64 = test_write_u64;
    cb.call_svc = test_svc;
    return cb;
}

void put32(TestMemory& mem, uint64_t va, uint32_t instruction) {
    std::memcpy(&mem.bytes[va], &instruction, 4);
}

uint64_t get64(const TestMemory& mem, uint64_t va) {
    uint64_t value = 0;
    std::memcpy(&value, &mem.bytes[va], 8);
    return value;
}

int failures = 0;

void check(bool condition, const char* expression, int line) {
    if (!condition) {
        ++failures;
        std::printf("FAIL (line %d): %s\n", line, expression);
    }
}

#define CHECK(expr) check((expr), #expr, __LINE__)

} // namespace

int main() {
    std::printf("M8 dynarmic bridge self-test\n");

    CHECK(m8_dynarmic_abi_version() == M8_DYNARMIC_ABI_VERSION);
    CHECK(m8_dynarmic_cpu_state_size() == sizeof(M8Arm64CpuState));
    CHECK(m8_dynarmic_last_error() != nullptr);

    M8Arm64CpuState dummy{};
    CHECK(m8_dynarmic_create(nullptr) == nullptr);
    CHECK(m8_dynarmic_last_error()[0] != '\0');
    m8_dynarmic_destroy(nullptr);
    CHECK(m8_dynarmic_run(nullptr, &dummy, 1000) == 0);
    CHECK(m8_dynarmic_last_error()[0] != '\0');

    TestMemory mem;
    M8MemoryCallbacks callbacks = make_callbacks(&mem);
    M8DynarmicHandle* handle = m8_dynarmic_create(&callbacks);
    CHECK(handle != nullptr);
    if (!handle) {
        std::printf("cannot continue without a handle\n");
        return 1;
    }
    CHECK(m8_dynarmic_last_error()[0] == '\0');

    // 1. CPU state copy round-trip and sentinel halt.
    put32(mem, CODE_VA + 0, 0xD2824680u);      // movz x0, #0x1234
    put32(mem, CODE_VA + 4, 0xD61F03C0u);      // br x30

    M8Arm64CpuState cpu{};
    for (std::size_t i = 0; i < 31; ++i) cpu.x[i] = 0x1000 + i;
    cpu.x[0] = 0xFFFFFFFFFFFFFFFFULL;
    cpu.x[1] = 0x1122334455667788ULL;
    cpu.x[30] = EXIT_SENTINEL_VA;
    cpu.sp = 0x30000;
    cpu.tpidr_el0 = 0xCAFEBABEULL;
    for (std::size_t i = 0; i < 16; ++i) cpu.v[i] = 0xDEADBEEF00000000ULL + i;
    cpu.pc = CODE_VA;

    uint64_t ret = m8_dynarmic_run(handle, &cpu, 10'000);
    CHECK(ret == EXIT_SENTINEL_VA);
    CHECK(cpu.pc == EXIT_SENTINEL_VA);
    CHECK(cpu.x[0] == 0x1234);
    CHECK(cpu.x[1] == 0x1122334455667788ULL);
    CHECK(cpu.x[30] == EXIT_SENTINEL_VA);
    CHECK(cpu.sp == 0x30000);
    CHECK(cpu.tpidr_el0 == 0xCAFEBABEULL);
    bool vectors_preserved = true;
    for (std::size_t i = 0; i < 16; ++i) {
        if (cpu.v[i] != 0xDEADBEEF00000000ULL + i) vectors_preserved = false;
    }
    CHECK(vectors_preserved);
    CHECK(mem.reads.load() > 0);
    CHECK(m8_dynarmic_last_error()[0] == '\0');

    // 2. Store/load through the memory callbacks.
    put32(mem, CODE_VA + 0x100, 0xD2840000u);  // movz x0, #0x2000
    put32(mem, CODE_VA + 0x104, 0xF9000001u);  // str x1, [x0]
    put32(mem, CODE_VA + 0x108, 0xF9400002u);  // ldr x2, [x0]
    put32(mem, CODE_VA + 0x10C, 0xD61F03C0u);  // br x30

    M8Arm64CpuState cpu_mem{};
    cpu_mem.x[1] = 0xC0FFEE123456789AULL;
    cpu_mem.x[30] = EXIT_SENTINEL_VA;
    cpu_mem.pc = CODE_VA + 0x100;
    uint64_t ret_mem = m8_dynarmic_run(handle, &cpu_mem, 10'000);
    CHECK(ret_mem == EXIT_SENTINEL_VA);
    CHECK(cpu_mem.x[2] == cpu_mem.x[1]);
    CHECK(get64(mem, DATA_VA) == cpu_mem.x[1]);
    CHECK(mem.writes.load() > 0);

    // 3. Tick budget bounds the run.
    put32(mem, CODE_VA + 0x200, 0x91000400u);  // add x0, x0, #1
    put32(mem, CODE_VA + 0x204, 0x17FFFFFFu);  // b .-4

    M8Arm64CpuState cpu_small{};
    cpu_small.x[30] = EXIT_SENTINEL_VA;
    cpu_small.pc = CODE_VA + 0x200;
    m8_dynarmic_run(handle, &cpu_small, 500);

    M8Arm64CpuState cpu_large{};
    cpu_large.x[30] = EXIT_SENTINEL_VA;
    cpu_large.pc = CODE_VA + 0x200;
    m8_dynarmic_run(handle, &cpu_large, 20'000);

    CHECK(cpu_small.x[0] > 0);
    CHECK(cpu_small.x[0] < cpu_large.x[0]);

    // 4. Misaligned CPU state pointer is rejected without touching memory.
    alignas(16) unsigned char raw_state[sizeof(M8Arm64CpuState) + 16] = {};
    auto* misaligned = reinterpret_cast<M8Arm64CpuState*>(raw_state + 1);
    CHECK(m8_dynarmic_run(handle, misaligned, 1000) == 0);
    CHECK(m8_dynarmic_last_error()[0] != '\0');

    // 5. Concurrent runs on one handle are serialized by the bridge.
    std::atomic<int> successes{0};
    auto worker = [&]() {
        M8Arm64CpuState worker_cpu{};
        worker_cpu.x[30] = EXIT_SENTINEL_VA;
        worker_cpu.pc = CODE_VA;
        uint64_t r = m8_dynarmic_run(handle, &worker_cpu, 10'000);
        if (r == EXIT_SENTINEL_VA && worker_cpu.x[0] == 0x1234) {
            successes.fetch_add(1, std::memory_order_relaxed);
        }
    };
    std::thread t1(worker);
    std::thread t2(worker);
    t1.join();
    t2.join();
    CHECK(successes.load() == 2);

    m8_dynarmic_destroy(handle);

    // 6. A callback table with all-NULL entries is accepted and runnable.
    M8MemoryCallbacks empty_cb{};
    M8DynarmicHandle* empty_handle = m8_dynarmic_create(&empty_cb);
    CHECK(empty_handle != nullptr);
    if (empty_handle) {
        M8Arm64CpuState sentinel_cpu{};
        sentinel_cpu.pc = EXIT_SENTINEL_VA;
        CHECK(m8_dynarmic_run(empty_handle, &sentinel_cpu, 1000) == EXIT_SENTINEL_VA);
        m8_dynarmic_destroy(empty_handle);
    }

    if (failures == 0) {
        std::printf("PASS\n");
        return 0;
    }
    std::printf("FAILED: %d check(s)\n", failures);
    return 1;
}
