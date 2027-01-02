# M8 native library discovery (Task 03)

Module: `m8/src/native_lib.rs` — deterministic discovery and loading of the
optional `minidex_m8_native` shared library for Windows and Linux release
bundles. Tests: `m8/tests/m8_native_lib_discovery.rs`.

## Search order

1. `M8_NATIVE_LIB_DIR` — when set, this is strict: the expected library must
   exist in that directory, and no fallback locations are tried. This avoids
   silently loading a different build than the one explicitly requested.
2. The executable directory (`minidex_m8_native.dll` on Windows,
   `libminidex_m8_native.so` / `libminidex_m8_native.so.1` on Linux).
3. `<exe dir>/lib`.
4. `<exe dir>/../lib` and `<exe dir>/../lib64` (installed bundle layouts such
   as `bin/m8run` + `lib/`).
5. `PATH` on Windows, `LD_LIBRARY_PATH` on Linux (`DYLD_LIBRARY_PATH` on macOS).

Duplicate candidates are removed while preserving order. The first existing
regular file wins.

## Errors

`NativeLibError` distinguishes a missing/not-a-directory `M8_NATIVE_LIB_DIR`,
a missing file in an explicitly configured directory, a general not-found case
that lists every searched candidate in order plus the platform hint, and an
OS load failure naming the resolved path.

## CLI check

`m8run --native-lib-check` resolves and loads the library, prints the selected
path and origin, or exits with the detailed resolution error. Useful for
smoke-testing a Windows/Linux release bundle without starting the guest.

## Verification note

The full `minidex-m8` test build on this device is currently blocked by the
shared cargo target lock and disk space on `D:\cargo\target` / `C:`. The module
and its integration test were exercised in an isolated wrapper crate that
compiles the exact same `m8/src/native_lib.rs` against `libloading 0.8.9`
(the version in `m8/Cargo.lock`).
