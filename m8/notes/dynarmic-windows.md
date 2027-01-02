# Dynarmic A64 bridge on Windows (MSVC)

The C++ hybrid backend (`--features dynarmic-ffi`) is built from `m8/native` on
Linux (GCC, system Boost/fmt) and Windows (MSVC, `windows-latest` CI job
`C++ Dynarmic A64 bridge (windows-msvc)` in `.github/workflows/m8-hybrid-ci.yml`).

## What the Windows job does

1. `vcpkg install boost-headers --triplet x64-windows` — dynarmic's
   `find_package(Boost 1.57 REQUIRED)` needs Boost headers (icl/variant); every
   other dependency (fmt, mcl, robin-map, xbyak, Zydis/Zycore) is vendored inside
   the fetched `yuzu-mirror/dynarmic` tree under `externals/`.
2. `VsDevCmd.bat -arch=x64` loads the MSVC environment, then CMake configures
   with the Ninja generator and the vcpkg toolchain file so `find_package(Boost)`
   resolves to the vcpkg headers:
   ```
   cmake -S m8/native -B m8/native/build -G Ninja -DCMAKE_BUILD_TYPE=Release ^
     -DM8_FETCH_DYNARMIC=ON ^
     -DCMAKE_TOOLCHAIN_FILE=%VCPKG_INSTALLATION_ROOT%/scripts/buildsystems/vcpkg.cmake
   cmake --build m8/native/build --parallel
   ```
3. `cargo check --features dynarmic-ffi` and the six pure-CPU AArch64
   integration tests run with `M8_NATIVE_LIB_DIR=%GITHUB_WORKSPACE%/m8/native/build/lib`.

Local equivalent (Developer PowerShell for VS 2022, Ninja on PATH, vcpkg):

```
cmake -S m8/native -B m8/native/build -G Ninja -DCMAKE_BUILD_TYPE=Release `
  -DM8_FETCH_DYNARMIC=ON -DCMAKE_TOOLCHAIN_FILE="$env:VCPKG_INSTALLATION_ROOT/scripts/buildsystems/vcpkg.cmake"
cmake --build m8/native/build --parallel
$env:M8_NATIVE_LIB_DIR = "$PWD/m8/native/build/lib"
cargo test --manifest-path m8/Cargo.toml --features dynarmic-ffi --test m8_integration -- --test-threads=1 `
  cranelift_jit_arm64_fibonacci_and_stack cranelift_jit_arm64_ndk_isa_bytes_div_csel_ubfm `
  cranelift_jit_arm64_fp32_math cranelift_jit_stage5_ldur_signed_loads_tbz_and_tpidr `
  arm64_atomics_ldxr_stxr_cas_ldadd_and_barriers pthread_create_and_join_executes_arm64_worker
```

If Boost is unpacked somewhere instead of vcpkg, pass
`-DBOOST_ROOT=<boost-dir> -DBoost_NO_BOOST_CMAKE=ON` (header-only module mode).

## CMake changes for Windows

- **Single archive directory.** `CMAKE_ARCHIVE_OUTPUT_DIRECTORY` is forced to
  `${CMAKE_BINARY_DIR}/lib`, so the bridge, `dynarmic`, `mcl`, `fmt`, `Zydis` and
  `Zycore` all land in one flat directory. That directory is what
  `M8_NATIVE_LIB_DIR` must point to on both platforms.
- **Pinned dynarmic.** `M8_DYNARMIC_TAG` (cache var) pins the
  `yuzu-mirror/dynarmic` commit instead of tracking `master`; `GIT_SHALLOW FALSE`
  keeps a pinned non-tip commit fetchable. The vendored `externals/` are regular
  files in that repository, so no submodules are cloned.
- **CMake 4 policy floor.** The vendored `robin-map` declares
  `cmake_minimum_required(VERSION 3.1)`; CMake >= 4 refuses to configure it
  unless `CMAKE_POLICY_VERSION_MINIMUM` is set. The CMakeLists now defaults that
  cache variable to `3.5`, so `-DCMAKE_POLICY_VERSION_MINIMUM=3.5` is no longer
  required on the command line (fmt 9+ and xbyak/zydis declare >= 3.8/3.5 and
  only emit deprecation warnings).
- **MSVC link discovery.** `m8/build.rs` finds static libraries by the Unix
  `lib<name>.a` file-name pattern and emits one `rustc-link-lib` per match.
  MSVC's outputs are bare `<name>.lib`, so on MSVC the post-build step of
  `minidex_m8_native` mirrors `dynarmic.lib`, `mcl.lib`, `fmt.lib`, `Zydis.lib`
  and `Zycore.lib` to `lib<name>.a` aliases in the same output directory. The
  generated link line then names every dependency in dependents-first order
  (`minidex_m8_native, dynarmic, mcl, fmt, Zydis, Zycore`) while `link.exe`
  resolves the real `.lib` files from the same search directory. No `build.rs`
  change is needed for MSVC.
- Portable source tweak: `dynarmic_bridge.cpp` now includes `<cstddef>`,
  `<cstdint>` and `<optional>` explicitly (MSVC does not pull `std::optional` in
  transitively through the dynarmic headers).

## Verified locally (Windows 11 x64, MSVC 14.44, CMake 3.31.6, Ninja 1.12.1)

- `cmake -S m8/native -B ... -G Ninja -DCMAKE_BUILD_TYPE=Release` configures
  cleanly against `yuzu-mirror/dynarmic` with header-only Boost 1.87
  (`-DBOOST_ROOT=... -DBoost_NO_BOOST_CMAKE=ON`) and emits `lib/Zycore.lib`,
  `lib/Zydis.lib`, `lib/fmt.lib`, `lib/mcl.lib`, then `dynarmic.lib` and
  `minidex_m8_native.lib` plus the `lib*.a` aliases after the build completes.
- The Linux job keeps its existing configure line (the explicit
  `-DCMAKE_POLICY_VERSION_MINIMUM=3.5` is harmless and still accepted).

## Bridge hardening and native self-test

`m8/native/dynarmic_bridge.{h,cpp}` exposes a narrow C ABI:

- `m8_dynarmic_abi_version()` / `m8_dynarmic_cpu_state_size()` let the Rust
  side verify the `Arm64CpuState` layout (`size 416`, `align 16`) before creating
  a handle. `M8Arm64CpuState` has compile-time size/offset/alignment assertions
  in the header, and `DynarmicBackend::new()` refuses a mismatched bridge.
- `m8_dynarmic_last_error()` returns a thread-local message for the last
  failure; the bridge never throws across `extern "C"` (create/run/destroy wrap
  allocations and Dynarmic calls in `try`/`catch` and report to stderr).
- `m8_dynarmic_run()` validates null and misaligned pointers, enforces the
  `max_cycles` tick budget (0 selects the 1M-tick default), serializes runs on
  one handle with a mutex, and copies exactly 31 X registers and 8 V registers.
  Destruction must not race with a run on the same handle.
- `m8_dynarmic_create(nullptr)` returns `nullptr` with a clear error, and a
  zeroed callback table is accepted (reads return 0, writes are dropped).

`m8/native/dynarmic_selftest.cpp` is built as `m8_dynarmic_selftest` and
registered with CTest (`option(M8_BUILD_DYNARMIC_SELFTEST ON)` by default). It
covers the ABI queries, null/misaligned argument handling, CPU state copy
round-trip, memory callbacks, tick budgeting, concurrent runs and all-NULL
callbacks. Run it directly or via:

```
cmake --build m8/native/build --parallel
ctest --test-dir m8/native/build --output-on-failure
```

The hybrid CI job runs CTest after building on both Linux and Windows MSVC.
