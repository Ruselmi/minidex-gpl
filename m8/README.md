# MiniDeX M8 — Hybrid ARM64 JIT + Hardware GPU

Rust-dominated C++ hybrid compatibility layer for MiniDeX (`GPL-3.0-or-later`).
Isolated in `m8/` so `runtime/` (M0–M7) remains untouched.

## Architecture

| Layer | Default (Local Rust, no CMake required) | Optional C++ Hybrid |
|---|---|---|
| ARM64 Execution | `CraneliftArm64Jit` (`cranelift-jit`, Apache-2.0) — compiles AArch64 blocks to native x86_64 | `native/dynarmic_bridge.cpp` (`--features dynarmic-ffi`, `merryhime/dynarmic`, 0BSD) |
| Hardware GPU | `HardwareGpu` (`wgpu`, MIT/Apache-2.0) — native DX12 / Vulkan / Metal | `AngleProbe` via `libloading` + `native/angle_bridge.h` (ANGLE, BSD-3-Clause) |
| Guest Loader | `Elf64Image` (`src/elf64.rs`) — PT_LOAD, `.dynsym`, `RELA`/`JMPREL`, HLE GOT binding | — |
| Bionic / Linux | `BionicSyscalls` (`src/syscall_bionic.rs`) — `SVC #0` (`write`, `mmap`, `brk`, `clock_gettime`, `getpid`, `uname`, `exit`) | — |
| Android HLE | `HleRegistry` (`src/hle_thunks.rs`) — `liblog`, `libc`, `libEGL`, `libGLESv3`, `libvulkan`, `libandroid` | — |

## Quick Start (Windows / Linux)

```powershell
cd m8
$env:CARGO_TARGET_DIR = "D:\cargo\target"
cargo test
cargo run --release --bin m8run -- --probe --out m8_probe.png
```

## Optional C++ Hybrid Build (Dynarmic)

```bash
cmake -S m8/native -B m8/native/build -DM8_FETCH_DYNARMIC=ON
cmake --build m8/native/build --config Release
M8_NATIVE_LIB_DIR=m8/native/build/Release cargo test --manifest-path m8/Cargo.toml --features dynarmic-ffi
```

## License Compatibility

All components are compatible with `GPL-3.0-or-later`:
- `cranelift-*`: Apache-2.0 with LLVM Exception
- `wgpu`, `pollster`, `png`, `anyhow`: MIT / Apache-2.0
- `libloading`: ISC
- `dynarmic` (0BSD), `ANGLE` (BSD-3-Clause)
- No code copied from TinyDroid (PolyForm Noncommercial).
