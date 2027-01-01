# M5 JNI: host dynamic loading and `jnirun`

This layer adds real host dynamic loading to `src/jni.rs` (behind
`cfg(unix)`) plus a small `jnirun` binary that loads a shared object and
invokes an env-free JNI entry point or `JNI_OnLoad`.

## `src/jni.rs`: `HostLibrary`

Uses `dlopen` / `dlsym` / `dlclose` / `dlerror` declared as plain
`extern "C"` functions (no new crates). `RTLD_NOW` is used so unresolved
symbols fail at load time. The handle is closed on `Drop`.

```rust
pub struct HostLibrary;
impl HostLibrary {
    pub fn load(path: &str) -> Result<Self, String>;
    pub fn symbol_exists(&self, name: &str) -> bool;
    pub fn call_jni_int_i_ii(&self, symbol: &str, a: i32, b: i32) -> Result<i32, String>;
    pub fn call_onload(&self) -> Result<i32, String>;
}
```

- `load(path)` calls `dlopen(path, RTLD_NOW)`; failure returns
  `dlopen failed for <path>: <dlerror>`. A path containing a NUL byte is
  rejected with an error.
- `symbol_exists(name)` is `dlsym(handle, name) != NULL`.
- `call_jni_int_i_ii(symbol, a, b)` resolves `symbol` and calls it with the
  JNI native signature `jint fn(JNIEnv*, jobject, jint, jint)`, passing null
  `JNIEnv*` and `jobject`. This works for env-free natives such as
  `Java_example_m5_Probe_add`. Missing symbols return
  `symbol not found: <symbol>`.
- `call_onload()` resolves `JNI_OnLoad` and calls
  `jint fn(JavaVM*, void*)` with null arguments.
- On non-Unix hosts (Windows) `HostLibrary::load` returns
  `Err("host dynamic loading is only supported on unix hosts (dlopen unavailable)")`,
  `symbol_exists` is `false`, and the call methods return the same error.
  Nothing panics.

Scope: env-free integer natives only. Functions needing a real `JNIEnv*`
(GetObjectClass, field/method access, etc.) are not covered by this calling
helper; the runtime's own JNI emulation handles those elsewhere.

## `src/bin/jnirun.rs`

```
jnirun <lib.so> <symbol> [a b]
```

Loads `<lib.so>` via `HostLibrary`, calls `call_jni_int_i_ii(symbol, a, b)`
(defaults `a = b = 0`; `0x` hex accepted), or `call_onload()` when `symbol`
is `JNI_OnLoad`. Prints `<symbol>=<decimal>`; for `JNI_OnLoad` a second line
`JNI_OnLoad_hex=0x%08x` is printed. Exit codes: 2 usage, 1 load/call error,
0 success. On non-Unix hosts it exits 1 with the unsupported-host error.

## Fixture: `tests/native/jnifn.c`

Declares JNI types by hand (no `jni.h` needed, builds with a host compiler
and with NDK clang):

- `Java_com_example_m5_Probe_add(void*, void*, jint, jint)` returns `a + b`.
- `JNI_OnLoad(void*, void*)` returns `0x00010006`.

## Test: `tests/m5_jni.rs`

On Unix, compiles `tests/native/jnifn.c` into
`$TMPDIR/minidex_m5_jni_<pid>/libjnifn.so` with `$CC`, `cc`, `gcc`, or
`clang` (whichever works first), then asserts load, `symbol_exists`
(positive and negative), `call_jni_int_i_ii(..., 2, 3) == 5`, negative
inputs, `call_onload() == 0x00010006`, error on a missing symbol, and
`dlopen failed` on a missing library. If no C compiler is available the test
prints a skip notice and returns without failing.

On non-Unix (Windows host), the test asserts `HostLibrary::load` returns an
error mentioning `unix` and `dlopen`.

Run with:

```
cargo test --test m5_jni
```

## CI emulator check (Android target)

`HostLibrary` is `cfg(unix)`, so it is also available in the Android build
(bionic `dlopen`). To verify on an emulator/device with the NDK:

```bash
NDK=${ANDROID_NDK_HOME:-$ANDROID_HOME/ndk/26.1.10909125}
CC=$NDK/toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android34-clang
$CC -shared -fPIC -O2 -o libjnifn.so tests/native/jnifn.c

adb push libjnifn.so /data/local/tmp/
adb push target/aarch64-linux-android/release/jnirun /data/local/tmp/
adb shell chmod +x /data/local/tmp/jnirun

adb shell /data/local/tmp/jnirun /data/local/tmp/libjnifn.so Java_com_example_m5_Probe_add 2 3
# expect: Java_com_example_m5_Probe_add=5
adb shell /data/local/tmp/jnirun /data/local/tmp/libjnifn.so JNI_OnLoad
# expect: JNI_OnLoad=65542 and JNI_OnLoad_hex=0x00010006
```

Build the binary with `cargo build --release --target aarch64-linux-android
--bin jnirun` (or the project's existing Android target/NDK linker setup).
On an `x86_64` emulator image use the `x86_64-linux-android34-clang`
toolchain instead; the command lines are otherwise identical.
