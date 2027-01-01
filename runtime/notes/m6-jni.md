# M6.1 JNI bridge inside the VM

Native methods declared in DEX (`ACC_NATIVE`, no code item) are now dispatched
into a real shared library loaded on the host. The bridge lives in
`src/vm.rs`, `src/jni.rs`, the `m6_jni` fixture and `tests/native/jnifn.c`.

## Library loading (`src/vm.rs`)

`System.loadLibrary(name)` / `System.load(path)` keep their existing
validation in `natives_java.rs` (APK entry check, `UnsatisfiedLinkError`).
After the native returns successfully, the VM runs `jni_after_system_load`:

- `loadLibrary(name)` looks for `lib<name>.so`:
  - with an attached APK: picks `lib/<host-abi>/lib<name>.so`
    (`x86_64`, `arm64-v8a`, `armeabi-v7a`, `x86`), extracts it with
    `Apk::extract_native_lib` into `$TMPDIR/minidex-jni-<pid>/`, and
    `dlopen`s the extracted file;
  - otherwise: `$MINIDEX_JNI_LIB_DIR/lib<name>.so`, then `./lib<name>.so`.
- `load(path)` `dlopen`s the absolute path directly.

Each loaded library is stored in `Vm::jni_libs: Vec<(String, HostLibrary)>`
and stays loaded for the VM's lifetime (dropped → `dlclose`). On load the VM
calls `JNI_OnLoad(JavaVM*, void*)` with a real `JavaVM*`; a negative return
rejects the library, a missing `JNI_OnLoad` is fine. Load failures are kept
in `Vm::jni_load_error()` and never turn a previously accepted
`System.load*` into an exception (so host-side APK loads such as `m4_jni`
keep working when the packaged `.so` has a foreign ABI).

On non-Unix hosts `HostLibrary::load` fails and `jni_libs` stays empty; the
existing "unresolved method" error is returned for native declarations.

## Dispatch (`Vm::try_jni_native`)

After DEX method resolution and framework natives fall through, the VM walks
the target class and its superclasses for a method with `code_off == 0` and
`access_flags & ACC_NATIVE (0x0100)`. If found it resolves the entry point:

1. `jni_registry` — natives registered via `RegisterNatives`
   (`(class descriptor, name, proto) -> address`), then
2. the loaded libraries' exported symbols, trying
   `Java_<mangled class>_<mangled method>` first and then the overloaded
   `...__<mangled params>` form.

The call uses a fixed raw signature
`u64 fn(JNIEnv*, jobject, u64, u64, u64, u64, u64, u64)` passing the real
env table and, for static methods, a `jclass` handle for the declaring class
(else a handle for the receiver). Integer/long/boolean/byte/char/short
arguments and `void`/primitive/object returns are converted; object
arguments and object returns are passed through a per-call handle table, so a
native may return any handle it received or created with `NewStringUTF`.
Unsupported: more than 6 parameters, and `float`/`double` parameters or
returns (rejected with an explicit error). The raw trampoline is ABI-correct
on 64-bit hosts (x86_64 and aarch64); the 32-bit ARM/X86 ABIs are not
covered.

## Symbol mangling (`src/jni.rs`)

Public helpers, unit-tested on every host:

- `jni_mangle_name("a/b_c;d[e")` → `a_b_1c_2d_3e` (`/`→`_`, `_`→`_1`,
  `;`→`_2`, `[`→`_3`, non-ASCII → `_0xxxx`).
- `jni_symbol_base("Lcom/example/m6/JniProbe;", "add")` →
  `Java_com_example_m6_JniProbe_add`.
- `jni_symbol_overloaded(..., "(II)I")` → `Java_..._add__II`.
- `jni_symbol_candidates` returns short then overloaded.

## Linux CI SIGSEGV fix (M6.1)

The first Linux `cargo test --test m6_jni` crashed with SIGSEGV in the test
binary. Root cause was the two-level `JNIEnv*` / `JavaVM*` indirection:

- `env_pointer()` and `vm_pointer()` stored the function-table address in a
  `static OnceLock<usize>` slot, then returned `*slot as *const usize` —
  i.e. the table's own address, not the address of the slot holding it.
- C code dereferences `env` once (`(*env)->Fn(...)`) to load the table
  pointer. It therefore read table slot 0 (`reserved0`, always 0) as the
  table pointer and jumped through NULL on the first env call
  (`RegisterNatives`, `GetStringUTFChars`, ...). Fixture `add` is env-free,
  so the crash happened in `registerNatives` / `greet`; Windows skipped the
  unix path, hiding it.

Fix: return the slot's own address (`slot as *const usize as *mut c_void`)
so `(*env)` yields the table pointer, for both `JNIEnv*` and `JavaVM*`.

The hand-built `JNINativeInterface_` layout was also using non-standard
indices (142/144/190 instead of the `jni.h` values 167/169/215). Both the
Rust table and the C fixture struct were shifted together so the fixture
could hide the mismatch, but any real `jni.h` consumer would crash. The
indices now live in `jni::jni_table` as named constants validated by
`jni_env_table_indices_match_jni_h` in `tests/m6_jni.rs`, and
`tests/native/jnifn.c` pads to the same standard slots:

| Function | `jni.h` index |
| --- | --- |
| `GetVersion` | 4 |
| `ExceptionOccurred` / `ExceptionClear` | 15 / 17 |
| `PushLocalFrame` / `PopLocalFrame` | 19 / 20 |
| `NewGlobalRef` ... `EnsureLocalCapacity` | 21 .. 26 |
| `GetObjectClass` | 31 |
| `NewStringUTF` / `GetStringUTFLength` | 167 / 168 |
| `GetStringUTFChars` / `ReleaseStringUTFChars` | 169 / 170 |
| `GetArrayLength` | 171 |
| `NewIntArray` | 179 |
| `GetIntArrayElements` / `ReleaseIntArrayElements` | 187 / 195 |
| `GetIntArrayRegion` / `SetIntArrayRegion` | 203 / 211 |
| `RegisterNatives` / `UnregisterNatives` | 215 / 216 |
| `GetJavaVM` | 219 |
| `ExceptionCheck` | 228 |

What to watch on CI: the Linux `m6_jni` run must print
`add=5\nsub=5\ngreet=hello, world\n` (previously SIGSEGV). If a native calls
an unimplemented env slot it now hits a NULL table entry; if a new env shim
is added, add its index to `jni::jni_table` and the layout test.

## Minimal JNIEnv (`src/jni.rs`, `cfg(unix)`)

`JNIEnv*` / `JavaVM*` follow the C two-level layout (pointer to a slot that
holds the function-table pointer). `JNINativeInterface_` has 240 entries with
the standard `jni.h` indices (see `jni::jni_table`); implemented shims:

- `GetVersion` (1.6), `GetJavaVM`
- strings: `NewStringUTF`, `GetStringUTFChars`, `ReleaseStringUTFChars`,
  `GetStringUTFLength`
- arrays: `GetArrayLength`, `NewIntArray`, `GetIntArrayElements`,
  `ReleaseIntArrayElements` (copies back unless `JNI_ABORT`),
  `GetIntArrayRegion`, `SetIntArrayRegion`
- handles: `NewGlobalRef`/`DeleteGlobalRef`, `NewLocalRef`/`DeleteLocalRef`,
  `IsSameObject`, `GetObjectClass`, `PushLocalFrame`/`PopLocalFrame`,
  `EnsureLocalCapacity`
- `RegisterNatives`, `UnregisterNatives`
- `ExceptionCheck`/`ExceptionOccurred`/`ExceptionClear` return "no pending
  exception"; `Throw`/`ThrowNew` are not implemented.

`JNI_OnLoad` / `JNIEnv` calls are single-threaded per VM call; the context is
installed in a thread-local for the duration of the native call. Handle
strings are freed when the native call returns; `ReleaseStringUTFChars` is a
no-op. `FindClass`, method/field access (`Call*Method`, `GetFieldID`, ...),
`NewObject`, object arrays and `CallIntMethod` are not implemented — natives
that need them must be adapted or handled elsewhere.

## Fixture and tests

`tests/java_src/m6_jni/com/example/m6/JniProbe.java` declares native
`add`, `greet`, `registerNatives`, `sub` and `main`. Built to
`tests/fixtures/m6_jni.dex` with:

```bash
javac --release 8 -d build/m6classes \
  tests/java_src/m6_jni/com/example/m6/JniProbe.java
(cd build/m6classes && jar cf ../m6.jar .)
java -Dcom.android.tools.r8.dexContainerExperiment=true \
  -cp "C:\Users\rusel\.capy\work\build-tools\android-37.0\lib\d8.jar" \
  com.android.tools.r8.D8 --min-api 37 --output build/m6dex build/m6.jar
cp build/m6dex/classes.dex tests/fixtures/m6_jni.dex
```

`main` calls `System.loadLibrary("m6jni")`, prints `add(2, 3)`, registers
`sub` via `RegisterNatives` and prints `sub(9, 4)`, then prints
`greet("world")` through `GetStringUTFChars`/`NewStringUTF`.

`tests/native/jnifn.c` keeps the m5 env-free `add`, `JNI_OnLoad`, and adds
the m6 natives and a hand-laid-out `JNINativeInterface` tail (no `jni.h`
needed; builds with a host compiler and NDK clang).

`tests/m6_jni.rs`:

- always: mangling tests; on non-Unix also asserts the fixture fails with
  `unresolved method: Lcom/example/m6/JniProbe;->add(II)I` without a host
  library.
- Unix: compiles `tests/native/jnifn.c` into
  `$TMPDIR/minidex_m6_jni_<pid>/libm6jni.so` with `$CC`/`cc`/`gcc`/`clang`,
  points `MINIDEX_JNI_LIB_DIR` at it, runs the DEX through `Vm` and asserts
  exactly `add=5\nsub=5\ngreet=hello, world\n` and that `m6jni` is recorded
  in `Vm::jni_loaded_libs()`. Skips gracefully if no compiler is found.

Run:

```bash
cargo test --test m6_jni --test m4_jni --test m5_jni --test natives_java
```

## CI emulator check (Android target)

`HostLibrary` and the JNIEnv table are `cfg(unix)`, so the bridge builds for
Android with bionic `dlopen`/`dlsym`.

```bash
NDK=${ANDROID_NDK_HOME:-$ANDROID_HOME/ndk/26.1.10909125}
CC=$NDK/toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android34-clang
$CC -shared -fPIC -O2 -o libm6jni.so tests/native/jnifn.c

cargo build --release --target aarch64-linux-android --bin dexrun
adb push libm6jni.so /data/local/tmp/
adb push tests/fixtures/m6_jni.dex /data/local/tmp/
adb push target/aarch64-linux-android/release/dexrun /data/local/tmp/
adb shell chmod +x /data/local/tmp/dexrun

adb shell "MINIDEX_JNI_LIB_DIR=/data/local/tmp /data/local/tmp/dexrun /data/local/tmp/m6_jni.dex 'Lcom/example/m6/JniProbe;'"
# expect:
# add=5
# sub=5
# greet=hello, world
```

On an `x86_64` emulator image use `x86_64-linux-android34-clang` and
`--target x86_64-linux-android`; the commands are otherwise identical. The
`MINIDEX_JNI_LIB_DIR` path avoids needing a writable `std::env::temp_dir()`
on the emulator when no APK is attached.
