// SPDX-License-Identifier: GPL-3.0-or-later
// C++ hybrid Dynarmic A64 bridge for minidex-m8.
// Built via CMake when linking with `--features dynarmic-ffi`.

#include "dynarmic_bridge.h"

#include <dynarmic/interface/A64/a64.h>
#include <dynarmic/interface/A64/config.h>
#include <dynarmic/interface/exclusive_monitor.h>
#include <chrono>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <memory>
#include <optional>

namespace {

constexpr uint64_t HLE_TRAMPOLINE_BASE = 0x7FFF00000000ULL;
constexpr uint64_t HLE_TRAMPOLINE_END = 0x7FFF00100000ULL;
constexpr uint64_t EXIT_SENTINEL_VA = 0x7FFFFFFFF000ULL;

class M8Callbacks final : public Dynarmic::A64::UserCallbacks {
public:
    explicit M8Callbacks(M8MemoryCallbacks cb) : cb_(cb) {}
    void SetJit(Dynarmic::A64::Jit* jit) { jit_ = jit; }
    void ResetRunState() {
        halt_pc_ = 0;
        ticks_left_ = 1'000'000;
    }
    std::uint64_t GetHaltPC() const { return halt_pc_; }

    std::optional<std::uint32_t> MemoryReadCode(Dynarmic::A64::VAddr vaddr) override {
        if ((vaddr >= HLE_TRAMPOLINE_BASE && vaddr < HLE_TRAMPOLINE_END) ||
            vaddr == EXIT_SENTINEL_VA) {
            halt_pc_ = vaddr;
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
        if (jit_) jit_->HaltExecution();
    }
    void AddTicks(std::uint64_t ticks) override {
        ticks_ += ticks;
        ticks_left_ = ticks >= ticks_left_ ? 0 : ticks_left_ - ticks;
    }
    std::uint64_t GetTicksRemaining() override { return ticks_left_; }
    std::uint64_t GetCNTPCT() override { return ticks_; }

private:
    M8MemoryCallbacks cb_;
    Dynarmic::A64::Jit* jit_ = nullptr;
    std::uint64_t ticks_ = 0;
    std::uint64_t ticks_left_ = 1'000'000;
    std::uint64_t halt_pc_ = 0;
};

} // namespace

struct M8DynarmicHandle {
    M8Callbacks callbacks;
    Dynarmic::ExclusiveMonitor monitor;
    std::uint64_t tpidr_el0 = 0;
    std::unique_ptr<Dynarmic::A64::Jit> jit;

    explicit M8DynarmicHandle(const M8MemoryCallbacks& cb)
        : callbacks(cb), monitor(1) {
        Dynarmic::A64::UserConfig cfg;
        cfg.callbacks = &callbacks;
        cfg.global_monitor = &monitor;
        cfg.tpidr_el0 = &tpidr_el0;
        cfg.code_cache_size = 8 * 1024 * 1024;
        cfg.processor_id = 0;
        jit = std::make_unique<Dynarmic::A64::Jit>(cfg);
        callbacks.SetJit(jit.get());
    }
};

extern "C" M8DynarmicHandle* m8_dynarmic_create(const M8MemoryCallbacks* callbacks) {
    if (!callbacks) return nullptr;
    auto t0 = std::chrono::steady_clock::now();
    auto* h = new M8DynarmicHandle(*callbacks);
    auto ms = std::chrono::duration_cast<std::chrono::milliseconds>(std::chrono::steady_clock::now() - t0).count();
    std::fprintf(stderr, "[dyn] create=%lldms\n", static_cast<long long>(ms));
    return h;
}

extern "C" void m8_dynarmic_destroy(M8DynarmicHandle* handle) {
    auto t0 = std::chrono::steady_clock::now();
    delete handle;
    auto ms = std::chrono::duration_cast<std::chrono::milliseconds>(std::chrono::steady_clock::now() - t0).count();
    std::fprintf(stderr, "[dyn] destroy=%lldms\n", static_cast<long long>(ms));
}

extern "C" uint64_t m8_dynarmic_run(
    M8DynarmicHandle* handle,
    M8Arm64CpuState* cpu,
    uint64_t /*max_cycles*/) {
    if (!handle || !cpu) return 0;
    auto t0 = std::chrono::steady_clock::now();
    for (size_t i = 0; i < 31; ++i) handle->jit->SetRegister(i, cpu->x[i]);
    for (size_t i = 0; i < 8; ++i) {
        handle->jit->SetVector(i, {cpu->v[i * 2], cpu->v[i * 2 + 1]});
    }
    handle->callbacks.ResetRunState();
    handle->tpidr_el0 = cpu->tpidr_el0;
    handle->jit->SetSP(cpu->sp);
    handle->jit->SetPC(cpu->pc);
    handle->jit->SetPstate(cpu->nzcv);
    handle->jit->Run();
    for (size_t i = 0; i < 31; ++i) cpu->x[i] = handle->jit->GetRegister(i);
    for (size_t i = 0; i < 8; ++i) {
        auto vec = handle->jit->GetVector(i);
        cpu->v[i * 2] = vec[0];
        cpu->v[i * 2 + 1] = vec[1];
    }
    cpu->tpidr_el0 = handle->tpidr_el0;
    cpu->sp = handle->jit->GetSP();
    std::uint64_t halt_pc = handle->callbacks.GetHaltPC();
    cpu->pc = halt_pc != 0 ? halt_pc : handle->jit->GetPC();
    cpu->nzcv = handle->jit->GetPstate();
    auto ms = std::chrono::duration_cast<std::chrono::milliseconds>(std::chrono::steady_clock::now() - t0).count();
    std::fprintf(
        stderr,
        "[dyn] run=%lldms pc=0x%llx halt=0x%llx\n",
        static_cast<long long>(ms),
        static_cast<unsigned long long>(cpu->pc),
        static_cast<unsigned long long>(halt_pc));
    return cpu->pc;
}
