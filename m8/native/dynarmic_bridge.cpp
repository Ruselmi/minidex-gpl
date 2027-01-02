// SPDX-License-Identifier: GPL-3.0-or-later
// C++ hybrid Dynarmic A64 bridge for minidex-m8.
// Built via CMake when linking with `--features dynarmic-ffi`.

#include "dynarmic_bridge.h"

#include <dynarmic/interface/A64/a64.h>
#include <dynarmic/interface/A64/config.h>
#include <dynarmic/interface/exclusive_monitor.h>

#include <cstdarg>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <exception>
#include <limits>
#include <memory>
#include <mutex>
#include <optional>
#include <utility>

namespace {

constexpr uint64_t HLE_TRAMPOLINE_BASE = 0x7FFF00000000ULL;
constexpr uint64_t HLE_TRAMPOLINE_END = 0x7FFF00100000ULL;
constexpr uint64_t EXIT_SENTINEL_VA = 0x7FFFFFFFF000ULL;
constexpr std::uint64_t DEFAULT_RUN_TICKS = 1'000'000;
constexpr std::size_t X_REGISTER_COUNT = 31;
constexpr std::size_t V_REGISTER_COUNT = 8;

static_assert(sizeof(M8Arm64CpuState{}.v) == V_REGISTER_COUNT * 2 * sizeof(std::uint64_t),
              "M8Arm64CpuState::v must hold 8 128-bit vector registers");
static_assert(sizeof(M8Arm64CpuState{}.x) == X_REGISTER_COUNT * sizeof(std::uint64_t),
              "M8Arm64CpuState::x must hold 31 64-bit registers");

thread_local char g_last_error[256] = {};

void ClearLastError() noexcept {
    g_last_error[0] = '\0';
}

void SetLastError(const char* format, ...) noexcept {
    va_list args;
    va_start(args, format);
    std::vsnprintf(g_last_error, sizeof(g_last_error), format, args);
    va_end(args);
    g_last_error[sizeof(g_last_error) - 1] = '\0';
}

void ReportLastError(const char* prefix) noexcept {
    std::fprintf(stderr, "[dyn] %s: %s\n", prefix, g_last_error);
}

class M8Callbacks final : public Dynarmic::A64::UserCallbacks {
public:
    explicit M8Callbacks(M8MemoryCallbacks cb) noexcept : cb_(cb) {}
    void SetJit(Dynarmic::A64::Jit* jit) noexcept { jit_ = jit; }
    void ResetRunState(std::uint64_t max_ticks) noexcept {
        has_halt_pc_ = false;
        halt_pc_ = 0;
        ticks_left_ = max_ticks == 0 ? DEFAULT_RUN_TICKS : max_ticks;
    }
    bool HasHaltPC() const noexcept { return has_halt_pc_; }
    std::uint64_t GetHaltPC() const noexcept { return halt_pc_; }

    std::optional<std::uint32_t> MemoryReadCode(Dynarmic::A64::VAddr vaddr) override {
        if ((vaddr >= HLE_TRAMPOLINE_BASE && vaddr < HLE_TRAMPOLINE_END) ||
            vaddr == EXIT_SENTINEL_VA) {
            halt_pc_ = vaddr;
            has_halt_pc_ = true;
            if (jit_) jit_->HaltExecution();
            return std::nullopt; // stop translation immediately at sentinel/trampoline
        }
        return MemoryRead32(vaddr);
    }

    std::uint8_t MemoryRead8(Dynarmic::A64::VAddr vaddr) override {
        return cb_.read_u8 ? cb_.read_u8(cb_.ctx, vaddr) : 0;
    }
    std::uint16_t MemoryRead16(Dynarmic::A64::VAddr vaddr) override {
        return static_cast<uint16_t>(MemoryRead8(vaddr)) |
               (static_cast<uint16_t>(MemoryRead8(vaddr + 1)) << 8);
    }
    std::uint32_t MemoryRead32(Dynarmic::A64::VAddr vaddr) override {
        return cb_.read_u32 ? cb_.read_u32(cb_.ctx, vaddr) : 0;
    }
    std::uint64_t MemoryRead64(Dynarmic::A64::VAddr vaddr) override {
        return cb_.read_u64 ? cb_.read_u64(cb_.ctx, vaddr) : 0;
    }
    Dynarmic::A64::Vector MemoryRead128(Dynarmic::A64::VAddr vaddr) override {
        return {MemoryRead64(vaddr), MemoryRead64(vaddr + 8)};
    }

    void MemoryWrite8(Dynarmic::A64::VAddr vaddr, std::uint8_t value) override {
        if (cb_.write_u8) cb_.write_u8(cb_.ctx, vaddr, value);
    }
    void MemoryWrite16(Dynarmic::A64::VAddr vaddr, std::uint16_t value) override {
        MemoryWrite8(vaddr, static_cast<uint8_t>(value & 0xFF));
        MemoryWrite8(vaddr + 1, static_cast<uint8_t>((value >> 8) & 0xFF));
    }
    void MemoryWrite32(Dynarmic::A64::VAddr vaddr, std::uint32_t value) override {
        if (cb_.write_u32) cb_.write_u32(cb_.ctx, vaddr, value);
    }
    void MemoryWrite64(Dynarmic::A64::VAddr vaddr, std::uint64_t value) override {
        if (cb_.write_u64) cb_.write_u64(cb_.ctx, vaddr, value);
    }
    void MemoryWrite128(Dynarmic::A64::VAddr vaddr, Dynarmic::A64::Vector value) override {
        MemoryWrite64(vaddr, value[0]);
        MemoryWrite64(vaddr + 8, value[1]);
    }

    bool MemoryWriteExclusive8(Dynarmic::A64::VAddr vaddr, std::uint8_t value, std::uint8_t expected) override {
        if (MemoryRead8(vaddr) != expected) return false;
        MemoryWrite8(vaddr, value);
        return true;
    }
    bool MemoryWriteExclusive16(Dynarmic::A64::VAddr vaddr, std::uint16_t value, std::uint16_t expected) override {
        if (MemoryRead16(vaddr) != expected) return false;
        MemoryWrite16(vaddr, value);
        return true;
    }
    bool MemoryWriteExclusive32(Dynarmic::A64::VAddr vaddr, std::uint32_t value, std::uint32_t expected) override {
        if (MemoryRead32(vaddr) != expected) return false;
        MemoryWrite32(vaddr, value);
        return true;
    }
    bool MemoryWriteExclusive64(Dynarmic::A64::VAddr vaddr, std::uint64_t value, std::uint64_t expected) override {
        if (MemoryRead64(vaddr) != expected) return false;
        MemoryWrite64(vaddr, value);
        return true;
    }
    bool MemoryWriteExclusive128(Dynarmic::A64::VAddr vaddr, Dynarmic::A64::Vector value, Dynarmic::A64::Vector expected) override {
        if (MemoryRead128(vaddr) != expected) return false;
        MemoryWrite128(vaddr, value);
        return true;
    }

    void InterpreterFallback(Dynarmic::A64::VAddr, std::size_t) override {}
    void CallSVC(std::uint32_t swi) override {
        if (cb_.call_svc) cb_.call_svc(cb_.ctx, swi);
        if (jit_) jit_->HaltExecution();
    }
    void ExceptionRaised(Dynarmic::A64::VAddr pc, Dynarmic::A64::Exception) override {
        halt_pc_ = pc;
        has_halt_pc_ = true;
        if (jit_) jit_->HaltExecution();
    }
    void AddTicks(std::uint64_t ticks) override {
        ticks_ = ticks > std::numeric_limits<std::uint64_t>::max() - ticks_
                     ? std::numeric_limits<std::uint64_t>::max()
                     : ticks_ + ticks;
        ticks_left_ = ticks >= ticks_left_ ? 0 : ticks_left_ - ticks;
    }
    std::uint64_t GetTicksRemaining() override { return ticks_left_; }
    std::uint64_t GetCNTPCT() override { return ticks_; }

private:
    M8MemoryCallbacks cb_;
    Dynarmic::A64::Jit* jit_ = nullptr;
    std::uint64_t ticks_ = 0;
    std::uint64_t ticks_left_ = DEFAULT_RUN_TICKS;
    std::uint64_t halt_pc_ = 0;
    bool has_halt_pc_ = false;
};

void SyncStateFromJit(
    Dynarmic::A64::Jit& jit,
    M8Callbacks& callbacks,
    std::uint64_t& tpidr_el0,
    M8Arm64CpuState& cpu) {
    for (std::size_t i = 0; i < X_REGISTER_COUNT; ++i) cpu.x[i] = jit.GetRegister(i);
    for (std::size_t i = 0; i < V_REGISTER_COUNT; ++i) {
        auto vec = jit.GetVector(i);
        cpu.v[i * 2] = vec[0];
        cpu.v[i * 2 + 1] = vec[1];
    }
    cpu.tpidr_el0 = tpidr_el0;
    cpu.sp = jit.GetSP();
    cpu.pc = callbacks.HasHaltPC() ? callbacks.GetHaltPC() : jit.GetPC();
    cpu.nzcv = jit.GetPstate();
}

} // namespace

struct M8DynarmicHandle {
    M8Callbacks callbacks;
    Dynarmic::ExclusiveMonitor monitor;
    std::uint64_t tpidr_el0 = 0;
    std::unique_ptr<Dynarmic::A64::Jit> jit;
    std::mutex run_mutex;

    explicit M8DynarmicHandle(const M8MemoryCallbacks& cb)
        : callbacks(cb), monitor(1) {
        Dynarmic::A64::UserConfig cfg{};
        cfg.callbacks = &callbacks;
        cfg.global_monitor = &monitor;
        cfg.tpidr_el0 = &tpidr_el0;
        cfg.code_cache_size = 8 * 1024 * 1024;
        cfg.processor_id = 0;
        jit = std::make_unique<Dynarmic::A64::Jit>(cfg);
        callbacks.SetJit(jit.get());
    }

    ~M8DynarmicHandle() {
        // Tear down the JIT before its callback table, monitor and tpidr
        // storage, which the JIT holds raw pointers to.
        jit.reset();
        callbacks.SetJit(nullptr);
    }

    M8DynarmicHandle(const M8DynarmicHandle&) = delete;
    M8DynarmicHandle& operator=(const M8DynarmicHandle&) = delete;
};

extern "C" uint32_t m8_dynarmic_abi_version(void) {
    return M8_DYNARMIC_ABI_VERSION;
}

extern "C" uint32_t m8_dynarmic_cpu_state_size(void) {
    return static_cast<uint32_t>(sizeof(M8Arm64CpuState));
}

extern "C" const char* m8_dynarmic_last_error(void) {
    return g_last_error;
}

extern "C" M8DynarmicHandle* m8_dynarmic_create(const M8MemoryCallbacks* callbacks) {
    ClearLastError();
    if (!callbacks) {
        SetLastError("m8_dynarmic_create: callbacks must not be null");
        ReportLastError("create failed");
        return nullptr;
    }
    try {
        return new M8DynarmicHandle(*callbacks);
    } catch (const std::exception& e) {
        SetLastError("m8_dynarmic_create: %s", e.what());
    } catch (...) {
        SetLastError("m8_dynarmic_create: unknown C++ exception");
    }
    ReportLastError("create failed");
    return nullptr;
}

extern "C" void m8_dynarmic_destroy(M8DynarmicHandle* handle) {
    ClearLastError();
    if (!handle) return;
    try {
        delete handle;
    } catch (const std::exception& e) {
        SetLastError("m8_dynarmic_destroy: %s", e.what());
        ReportLastError("destroy failed");
    } catch (...) {
        SetLastError("m8_dynarmic_destroy: unknown C++ exception");
        ReportLastError("destroy failed");
    }
}

extern "C" uint64_t m8_dynarmic_run(
    M8DynarmicHandle* handle,
    M8Arm64CpuState* cpu,
    uint64_t max_cycles) {
    ClearLastError();
    if (!handle || !cpu) {
        SetLastError("m8_dynarmic_run: %s must not be null", !handle ? "handle" : "cpu");
        ReportLastError("run failed");
        return 0;
    }
    if (reinterpret_cast<std::uintptr_t>(cpu) % alignof(M8Arm64CpuState) != 0) {
        SetLastError("m8_dynarmic_run: cpu state pointer is misaligned");
        ReportLastError("run failed");
        return 0;
    }

    std::lock_guard<std::mutex> lock(handle->run_mutex);
    try {
        auto& jit = *handle->jit;
        for (std::size_t i = 0; i < X_REGISTER_COUNT; ++i) jit.SetRegister(i, cpu->x[i]);
        for (std::size_t i = 0; i < V_REGISTER_COUNT; ++i) {
            jit.SetVector(i, {cpu->v[i * 2], cpu->v[i * 2 + 1]});
        }
        handle->callbacks.ResetRunState(max_cycles);
        handle->tpidr_el0 = cpu->tpidr_el0;
        jit.SetSP(cpu->sp);
        jit.SetPC(cpu->pc);
        jit.SetPstate(cpu->nzcv);
        jit.Run();
        SyncStateFromJit(jit, handle->callbacks, handle->tpidr_el0, *cpu);
        return cpu->pc;
    } catch (const std::exception& e) {
        SetLastError("m8_dynarmic_run: %s", e.what());
    } catch (...) {
        SetLastError("m8_dynarmic_run: unknown C++ exception");
    }
    // Best-effort state recovery: keep the caller's CPU snapshot coherent even
    // if the guest run faulted internally.
    try {
        SyncStateFromJit(*handle->jit, handle->callbacks, handle->tpidr_el0, *cpu);
    } catch (...) {
    }
    ReportLastError("run failed");
    return cpu->pc;
}
