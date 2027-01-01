# M6.2 `binder_client` — real Android system-service client

`src/binder_client.rs` is the runtime-side client for **real** Android system
services. It is distinct from `src/ipc.rs` (the clean-room loopback transport
that imitates Binder frames between two local processes): `binder_client`
only does anything useful on an Android device/emulator, where it shells out
to the platform binaries that are themselves Binder clients:

| `AndroidServices` method | platform command | parsed result |
|--------------------------|------------------|---------------|
| `package_path(package)` | `/system/bin/cmd package path <pkg>` | APK path(s), newline-joined for split APKs |
| `package_list(filter)` | `/system/bin/cmd package list packages` | package names, local case-insensitive substring filter, deduped |
| `start_activity(component)` | `/system/bin/am start -n <component>` | trimmed `am` output (errors surfaced from `Error:` lines) |
| `service_list()` | `/system/bin/service list` | service names from ServiceManager |
| `getprop(name)` | `/system/bin/getprop <name>` | trimmed property value (empty = error) |
| `binder_call(service, code, args)` | `/system/bin/service call <svc> <code> [int...]` | decoded 32-bit reply words, 4 per line (`words=N`) |

All execution goes through `std::process::Command`; there is no `unsafe`, no
`libbinder`/`ioctl` dependency, and no code borrowed from other runtimes.

## Output parsing

Public helpers (also unit-tested from `tests/m6_binder_client.rs`):

- `parse_service_line` / `parse_service_list` — parse
  `12<TAB>isms: [descriptor]` into `ServiceEntry { code, name, descriptor }`,
  skipping `Found N services:` headers and malformed lines.
- `parse_package_paths` — strips `package:`, keeps absolute paths, dedupes.
- `parse_package_list` — strips `package:`, applies the substring filter,
  dedupes, drops `Error...`/whitespace lines.
- `parse_prop_value` — trims trailing newline/whitespace.
- `parse_call_words` — reads both `Result: Parcel(00000000 ... '....')` and
  `0x00000000: 00000000 ...` hex-dump rows into `u32` words.
- `format_call_output` — `words=N` plus up to four 8-digit hex words per line;
  returns `Err` for `Error:` replies/empty output and falls back to the
  trimmed raw text when no parcel words are present.
- `error_line` — finds the first platform `Error:` / `Error type` line.

## Override / test hook

`MINIDEX_PLATFORM_BIN=<dir>` replaces the default `/system/bin` lookup
directory (`platform_bin_dir`). On a non-Android host the default path does
not exist, so `run_platform` returns:

```
cannot run /system/bin/<program>: ... (minidex binder_client talks to Android
system services; run on a device or emulator, or set MINIDEX_PLATFORM_BIN)
```

## Mapping to real Binder/AIDL

Android's framework APIs are thin AIDL stubs over Binder transactions:
`PackageManager` talks to the `package` service (`IPackageManager`),
`ActivityManager` to `activity`, `ServiceManager` itself is the registry
behind `service list`, and `SystemProperties` readings are served by the
property service behind `getprop`. The platform binaries wrap exactly those
transactions:

- `service list` → `IServiceManager.listServices()`; each line is a handle
  plus the AIDL interface descriptor (`android.content.pm.IPackageManager`,
  etc.). The descriptor is what Binder's `interface_cast` matches against.
- `service call <svc> <code> [int...]` → `IBinder.transact(code, data, reply, 0)`.
  The `code` is the AIDL transaction code (first field of an AIDL method ID),
  each `int` argument is one 32-bit word written into the request `Parcel`,
  and the printed hex words are the reply `Parcel` contents. This is the raw
  layer AIDL-generated `Stub.onTransact` switches on.
- `cmd package path/list` → `IPackageManager.getPackageInfo(...)` /
  `getInstalledPackages(...)` filtered by the `cmd` service's argument parser;
  paths map to `ApplicationInfo.sourceDir` (and `splitSourceDirs`).
- `am start -n` → `IActivityManager.startActivity(...)` with an explicit
  `ComponentName`; the `Starting: Intent { cmp=... }` line is `am` echoing the
  intent it sent.
- `getprop` → `SystemProperties.get(name)`, served by the property service.

So the module covers the same semantics the runtime's host-backed
`PackageManager`/`ActivityManager` natives provide, but backed by the real
device services instead of manifest data.

## Hooking into `Vm::try_services_native` later

`Vm::try_services_native` (`src/vm.rs`) currently answers service methods in
process: manifest-backed PackageManager queries, stub ActivityManager values,
and so on. A future integration (not part of this change, since `vm.rs` is
owned elsewhere) can layer real services behind it:

1. Add an opt-in platform flag/field on `Vm` (e.g. a `platform_services:
   Option<AndroidServices>` toggled by CLI/env) so host tests stay pure.
2. At the top of `try_services_native`, when the flag is set, route by
   `(name, proto)` before the manifest-backed arm:
   - `getPackageInfo` / `getApplicationInfo` for a package other than the
     APK under test → `services.package_path(pkg)`, fill
     `sourceDir`/`dataDir` in the framework instance.
   - `PackageManager.getInstalledPackages` / `listPackages` →
     `services.package_list(filter)` returning a `List<String>`.
   - `PackageManager.queryIntentActivities` / `getLaunchIntentForPackage`
     misses and `ActivityManager.startActivity` → `services.start_activity(
     "<pkg>/<activity>")`.
   - `SystemProperties.get`-style natives (`android.os.SystemProperties`) →
     `services.getprop(name)`; return `Value::Null`/empty when unset.
   - `ServiceManager.getService`/`listServices` or `IBinder.transact` natives
     → `services.service_list()` / `services.binder_call(service, code,
     &args_words)`; the returned hex words can be read back into a `Parcel`
     for AIDL stub dispatch.
3. Keep the manifest-backed arms as fallback when the platform command fails
   (e.g. non-Android host), so existing M4 service tests keep passing.

## Tests

`cargo test --test m6_binder_client --lib`:

- parser tests for every helper (service lines/lists, package paths, package
  list + case-insensitive filter, prop trimming, both `service call` output
  forms, formatting, `Error:` detection),
- command error path with `MINIDEX_PLATFORM_BIN` pointed at a nonexistent
  directory (works on host and device), and
- empty-argument validation before any process spawn.

## Emulator CI commands

```sh
cargo build --release
adb push target/release/dexrun /data/local/tmp/dexrun
# (once hooked into vm.rs)
adb shell /data/local/tmp/dexrun ...
# or exercise the module directly from a small Rust test binary on device
```
