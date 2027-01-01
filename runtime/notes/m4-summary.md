# M4 summary — host services, in-memory IPC, native-lib info, measure/layout

Status per 2027-01-01. M4 adds four layers on top of the existing interpreter;
no native code is executed and no platform service is contacted.

## Done

### 1. Host-backed PackageManager / ActivityManager / Display

- `AppSession` attaches the parsed APK manifest to the VM
  (`Vm::attach_manifest`, `Vm::manifest()`).
- New early hook `Vm::try_services_native` in `call_method` and host
  `invoke_dispatch`, gated on an attached manifest. Bare-DEX runs keep the old
  stub behaviour; declaration class and receiver are verified, `WindowManager`
  matched through its interface.
- Answers from manifest: `getPackageInfo` (both overloads), `getApplicationInfo`,
  `getApplicationLabel`, `getLaunchIntentForPackage`, `hasSystemFeature`
  (only touchscreen true), component arrays, version/SDK/label defaults.
  Unknown package throws `PackageManager$NameNotFoundException`.
- `ActivityManager` (`isLowRamDevice`, `getMemoryInfo`,
  `getRunningAppProcesses`, `getDeviceConfigurationInfo`) and
  `WindowManager(Impl)`/`Display` geometry (1280x720, density 1.0, 160 dpi)
  return fixed host values.
- Fixture `tests/fixtures/m4_services.apk` (`scripts/build_m4_services_apk.py`),
  tests `tests/m4_services.rs` (5).

### 2. In-memory Parcel / Binder IPC core

- `android.os.Parcel` rewritten over a growable little-endian `byte[]` with a
  `position` cursor and `dataSize`: primitives, UTF-16 strings, arrays,
  string/typed lists and arrays, `Parcelable` (reflective `CREATOR`),
  `Bundle`/`writeValue`, lists/maps, strong binders via in-process identity
  table, interface tokens, `appendFrom`/`marshall`/`unmarshall`,
  exception round-trip, 8-slot `obtain`/`recycle` pool. Out-of-range reads stay
  lenient (old stub defaults) to keep existing fixtures green.
- `android.os.Binder`: interface attach/query, descriptor, `transact` rewinds
  the data parcel and dispatches to overridable `onTransact`, liveness true,
  death recipients stored. `Parcelable.ClassLoaderCreator` fixed to a real
  interface; `RemoteException` gained `(String, Throwable)`.
- Fixture `tests/fixtures/m4_parcel.dex`; `tests/m4_parcel.rs` compares full
  output byte-for-byte with the JVM run.

### 3. APK native-lib listing / ELF header extraction

- `Apk::native_libs`, `native_lib_info`, `extract_native_lib`,
  `parse_elf_header` (`ElfInfo { bits, little_endian, machine, arch }` for
  x86/mips/arm/x86_64/aarch64/riscv/unknown).
- Strict path validation (single plain segment, no traversal/drive/NUL, `.so`
  suffix with non-empty stem, hidden names skipped); invalid input never
  touches disk; non-ELF `.so` rejected before any write.
- Fixture `tests/fixtures/native_lib_demo.apk`
  (`scripts/build_native_lib_apk.py`); `tests/m4_native_libs.rs` (9).
- `System.loadLibrary`/`System.load` remain **no-op** in `src/natives_java.rs`.

### 4. View measure/layout pass

- `src/measure.rs`: `measure_tree` (root rect = requested window size) and
  `measure_nodes` (root rect + pre-order non-GONE `LayoutNodeInfo`).
- Heuristics: LayoutParams width/height/margins/weight (+ inflater fallback
  fields), padding from fields or getters, LinearLayout orientation,
  MATCH_PARENT/WRAP_CONTENT, text intrinsic size (~0.6em per char, 1.4em line
  height), weight distribution, GONE children skipped, null-root error.
- Tests `tests/m4_measure.rs` (8) over `demo.apk` and `layout_demo.apk`.

## Verification

`cargo test --no-fail-fast -j 1` (runtime): **236 passed, 0 failed, 1 ignored**
across 82 test binaries (unit lib + 3 bin + 78 integration). The single
ignored test is the known divergence probe `difftest::bug_exception_message`.

## Not done (honest gaps)

- Real JNI execution: no library-name → APK entry resolution, no unpacking into
  a process dir, no `dlopen`, `JNI_OnLoad`, `JNIEnv`, `RegisterNatives`, or
  `native` method binding. APK `.so` entries stay inert data.
- Real platform Binder/AMS/`system_server`: the IPC core is in-process Java
  only; `PackageManager` reports only the app itself; `ActivityManager`/
  `Display` return fixed host values; `Context.getSystemService` is still a
  stub.
- Real windowing: no GPU/Canvas drawing, no surface/compositor, no system
  input events; measure/layout is heuristic and does not call guest
  `onMeasure`/`onLayout`; render stays headless (text/HTML).
- DeviceInfo APK still cannot launch fully: it ships no `res/` payloads, so
  AppCompat layout inflation cannot read layout XML.

See the individual notes for details: `notes/m4-services.md`,
`notes/m4-parcel.md`, `notes/m4-native-libs.md`, `notes/m4-measure.md`.
