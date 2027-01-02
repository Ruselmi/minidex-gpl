// SPDX-License-Identifier: GPL-3.0-or-later
// C++ hybrid Dynarmic A64 bridge for minidex-m8.
// Built via CMake when linking with `--features dynarmic-ffi`.

#include "dynarmic_bridge.h"

#include <dynarmic/interface/A64/a64.h>
#include <dynarmic/interface/A64/config.h>
#include <dynarmic/interface/exclusive_monitor.h>
#include <cstdio>
#include <memory>

namespace {

constexpr uint64_t HLE_TRAMPOLINE_BASE = 0x7FFF00000000ULL;
constexpr uint64_t HLE_TRAMPOLINE_END = 0x7FFF00100000ULL;
constexpr uint64_t EXIT_SENTINEL_VA = 0x7FFFFFFFF000ULL;

class M8Callbacks final : public Dynarmic::A64::UserCallbacks {
public:
    explicit M8Callbacks(M8MemoryCallbacks cb) : cb_(cb) {}
    void SetJit(Dynarmic::A64::Jit* jit) { jit_ = jit; }

    std::optional<std::uint32_t> MemoryReadCode(Dynarmic::A64::VAddr vaddr) override {
        if ((vaddr >= HLE_TRAMPOLINE_BASE && vaddr < HLE_TRAMPOLINE_END) ||
            vaddr == EXIT_SENTINEL_VA) {
            if (jit_) jit_->HaltExecution();
            return 0xD503201Fu; // NOP while halting back to Rust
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
        auto v = cb_.read_u64 ? cb_.read_u64(cb_.ctx, vaddr) : 0;
        std::fprintf(stderr, "[dynarmic] Read64(0x%llx) -> 0x%llx\n",
            static_cast<unsigned long long>(vaddr), static_cast<unsigned long long>(v));
        return v;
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
        std::fprintf(stderr, "[dynarmic] Write64(0x%llx, 0x%llx)\n",
            static_cast<unsigned long long>(vaddr), static_cast<unsigned long long>(value));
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
        auto cur = MemoryRead64(vaddr);
        bool ok = (cur == expected);
        std::fprintf(stderr, "[dynarmic] WriteExcl64(0x%llx, val=0x%llx, exp=0x%llx, cur=0x%llx) -> %d\n",
            static_cast<unsigned long long>(vaddr), static_cast<unsigned long long>(value),
            static_cast<unsigned long long>(expected), static_cast<unsigned long long>(cur), ok ? 1 : 0);
        if (!ok) return false;
        MemoryWrite64(vaddr, value);
        return true;
    }
    bool MemoryWriteExclusive128(Dynarmic::A64::VAddr vaddr, Dynarmic::A64::Vector value, Dynarmic::A64::Vector expected) override {
        if (MemoryRead128(vaddr) != expected) return false;
        MemoryWrite128(vaddr, value);
        return true;
    }

    void InterpreterFallback(Dynarmic::A64::VAddr pc, std::size_t num) override {
        std::fprintf(stderr, "[dynarmic] InterpreterFallback(pc=0x%llx, num=%zu)\n",
            static_cast<unsigned long long>(pc), num);
    }
    void CallSVC(std::uint32_t swi) override {
        if (cb_.call_svc) cb_.call_svc(cb_.ctx, swi);
        if (jit_) jit_->HaltExecution();
    }
    void ExceptionRaised(Dynarmic::A64::VAddr pc, Dynarmic::A64::Exception ex) override {
        std::fprintf(stderr, "[dynarmic] ExceptionRaised(pc=0x%llx, ex=%d)\n",
            static_cast<unsigned long long>(pc), static_cast<int>(ex));
    }
    void AddTicks(std::uint64_t ticks) override { ticks_ += ticks; }
    std::uint64_t GetTicksRemaining() override { return 1'000'000; }
    std::uint64_t GetCNTPCT() override { return ticks_; }

private:
    M8MemoryCallbacks cb_;
    Dynarmic::A64::Jit* jit_ = nullptr;
    std::uint64_t ticks_ = 0;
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
        jit = std::make_unique<Dynarmic::A64::Jit>(cfg);
        callbacks.SetJit(jit.get());
    }
};

extern "C" M8DynarmicHandle* m8_dynarmic_create(const M8MemoryCallbacks* callbacks) {
    if (!callbacks) return nullptr;
    return new M8DynarmicHandle(*callbacks);
}

extern "C" void m8_dynarmic_destroy(M8DynarmicHandle* handle) {
    delete handle;
}

extern "C" uint64_t m8_dynarmic_run(
    M8DynarmicHandle* handle,
    M8Arm64CpuState* cpu,
    uint64_t /*max_cycles*/) {
    if (!handle || !cpu) return 0;
    for (size_t i = 0; i < 31; ++i) handle->jit->SetRegister(i, cpu->x[i]);
    for (size_t i = 0; i < 8; ++i) {
        handle->jit->SetVector(i, {cpu->v[i * 2], cpu->v[i * 2 + 1]});
    }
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
    cpu->pc = handle->jit->GetPC();
    cpu->nzcv = handle->jit->GetPstate();
    return cpu->pc;
}
