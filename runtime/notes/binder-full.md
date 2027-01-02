# `binder_full` — full Binder/AIDL client over ServiceManager

`runtime/src/binder_full.rs` is the clean-room Binder/AIDL client layer on top
of `binder_client.rs` (platform binaries: `service`, `cmd`, `am`) and
`binder_parcel.rs` (Parcel codec). It adds the pieces an AIDL client needs:
ServiceManager, an `IBinder` proxy with `transact`, typed reply decoding,
remote exception / dead-object mapping and per-service AIDL helpers.

No `unsafe`, no `libbinder`, no JNI; only `std::process::Command`,
`binder_client`, `binder_parcel`.

## ServiceManager

`ServiceManager<T: PlatformBridge = PlatformTransport>` is created with
`ServiceManager::new()` (platform) or `ServiceManager::with_transport(mock)`.

| Method | Platform call | Notes |
|---|---|---|
| `list_services()` | `service list` | parses `code\tname: [descriptor]` via `binder_client::parse_service_list` |
| `get_service(name)` | `service list` lookup | `Option<BinderProxy>`; carries cached descriptor + handle |
| `require_service(name)` | same | `Err(ServiceNotFound)` instead of `None` |
| `connect_service(name, fallback_descriptor)` | same | fills descriptor when `service list` reported none |
| `check_service(name)` | `service check <name>` | parses `Service <name>: found/not found`; falls back to a `service list` lookup |
| `add_service(name, descriptor)` | transport hook | real `service` binary has no addService → `BinderError::Unsupported`; custom bridges can implement it |
| `ping_service(name)` | `transact(PING_TRANSACTION)` | `IBinder.pingBinder()` semantics (dead/missing → `Ok(false)`) |
| `package_manager()` / `activity_manager()` / `window_manager()` | — | helper clients |

## `IBinder` proxy and transactions

`BinderProxy` holds `service` name, AIDL `descriptor`, ServiceManager `handle`
and an `Arc<AtomicBool>` dead flag.

- `transact(code, &RequestParcel) -> Result<ParcelReply, BinderError>`
  - rejects a dead proxy (`DeadObject`) before any bridge call,
  - validates that the request descriptor matches the proxy descriptor
    (`ParcelError::InterfaceMismatch`),
  - sends typed arguments through the bridge and wraps reply words in a
    `ParcelReply`,
  - marks the proxy dead when the reply is a dead-object error.
- `ping()` — `PING_TRANSACTION` (`0x5f4e5446` = `_NTE`); `Ok(false)` on
  `DeadObject` or `ServiceNotFound`.
- `query_descriptor()` — `INTERFACE_TRANSACTION` (`0x5f494e54` = `_INT`),
  reads the descriptor `String16` from the reply.
- `is_alive()`, `kill()` (local death marking), `service_name()`,
  `descriptor()` / `interface_descriptor()`, `handle()`.

`RequestParcel` is built with `RequestParcel::new(descriptor)` followed by
`write_int`, `write_long`, `write_bool`, `write_float`, `write_double`,
`write_string`, `write_opt_string`, `write_null_binder`, `write_int_array`,
`write_byte_array`, `write_string_array`, `write_parcelable`,
`write_null_parcelable`.

- `bytes()` is the self-contained AIDL buffer: interface token
  (strict-mode word + descriptor `String16`) then the arguments.
- `args()` is the typed argument list (`CallArgument::{Int, Long, Float,
  Double, String, Null, Opaque}`) used by the platform transport. The real
  `service call` syntax is `i32 N`, `i64 N`, `f N`, `d N`, `s16 STR`, `null`;
  values that the tool cannot marshal (arrays, Parcelables, null strings)
  become `Opaque` and the platform transport returns
  `BinderError::Unsupported` instead of sending a wrong argument.

The platform `service` binary writes the interface token itself before the
arguments, which is why the platform transport only forwards `args()`.

## Typed reply decoding

`ParcelReply` (`from_words`, `from_bytes`, `words`, `bytes`, `reader`) exposes
`ReplyReader`, which mirrors `binder_parcel::ParcelReader` with
`BinderError` results:

- `read_exception()` — reads the AIDL exception status word (`0` = none) and
  maps non-zero statuses to `BinderError::Remote` (status codes: `-1`
  Security, `-2` BadParcelable, `-3` IllegalArgument, `-4` NullPointer, `-5`
  IllegalState, `-6` NetworkMainThread, `-7` UnsupportedOperation, `-8`
  ServiceSpecific, `-9` Parcelable, `-32` DeadObject, `-129`
  TransactionFailed).
- `read_int`, `read_uint`, `read_long`, `read_bool`, `read_byte`,
  `read_float`, `read_double`, `read_string` / `read_required_string`,
  `read_int_array`, `read_byte_array`, `read_string_array` (nullable),
  `read_presence`, `read_null`, `read_parcelable_header`.
- `read_nullable::<T>()` / `read_required::<T>()` for any type implementing
  `Parcelable` (`read_from(&mut ParcelReader)`, `write_to(&mut ParcelWriter)`);
  the wire form is a presence word (`1`/`0`) followed by the body.

## AIDL helpers

`codes` holds the transaction codes used; `*_with_code` variants accept an
explicit code for other Android releases.

| Helper | Code / platform call | Reply decoding |
|---|---|---|
| `PackageManager::ping()` | `PING_TRANSACTION` | `bool` |
| `PackageManager::package_path(pkg)` | `cmd package path <pkg>` (stable `IPackageManager.getPackageInfo` wrapper) | split APK paths, deduped |
| `PackageManager::check_package_startable(pkg, userId)` | `IPackageManager.checkPackageStartable` code 1 | exception only |
| `PackageManager::is_package_available(pkg, userId)` | `IPackageManager.isPackageAvailable` code 2 | exception + bool |
| `ActivityManager::ping()` | `PING_TRANSACTION` | `bool` |
| `ActivityManager::start_activity(component)` | `am start -n <component>` (stable `IActivityManager.startActivity` wrapper) | trimmed `am` output |
| `WindowManager::ping()` | `PING_TRANSACTION` | `bool` |
| `WindowManager::display_size(id)` / `initial_display_size(id)` | `IWindowManager.getBaseDisplaySize` code 6 / `getInitialDisplaySize` code 5 | exception + `Point` → `DisplaySize { width, height }` |
| `WindowManager::display_density(id)` / `initial_display_density(id)` | code 10 / code 9 | exception + int |

Descriptor constants: `PACKAGE_DESCRIPTOR = android.content.pm.IPackageManager`,
`ACTIVITY_DESCRIPTOR = android.app.IActivityManager`,
`WINDOW_DESCRIPTOR = android.view.IWindowManager`; service names `package`,
`activity`, `window`.

Notes on codes:

- `IWINDOW_*` codes 1–10 follow the AOSP-declared ABI order (the first three
  are explicitly frozen upstream; `openSession` = 4, `getInitialDisplaySize` =
  5, `getBaseDisplaySize` = 6, `getInitialDisplayDensity` = 9,
  `getBaseDisplayDensity` = 10).
- `IPACKAGE_*` and `IACTIVITY_*` codes follow the AOSP main (Android 17)
  method order and are version sensitive. `package_path` and `start_activity`
  intentionally use the stable shell wrappers for that reason.
- `display_size` decoding accepts both the modern reply layout
  (`exception, presence=1, x, y`) and the older layout (`exception, x, y`);
  a null presence (`0`) or any other shape is a `BinderError::Protocol`.

## Error model, death and fallback

- `AidlException` + `BinderError::{Unavailable, ServiceNotFound, NotFound,
  DeadObject, Remote, Platform, Parcel, Protocol, Unsupported}`.
- `BinderError::is_dead_object()` (also true for `Remote { DeadObject }`),
  `is_unavailable()`, `exception()`, `exception_name()`.
- `classify_platform_error(service, message)` maps spawn/stderr/`Error:` text:
  `cannot run` / missing file → `Unavailable`; `DeadObjectException` /
  `dead object` → `DeadObject`; `Service ... does not exist` →
  `ServiceNotFound`; `SecurityException` / `Permission Denial` →
  `Remote(Security)`; `NameNotFoundException` / package-not-found →
  `NotFound`; other Java exceptions → matching `Remote`; everything else →
  `Platform`.
- Dead-object replies mark the `BinderProxy` dead; later `transact` calls fail
  with `DeadObject` without touching the bridge again.
- `fallback_if_unavailable(result, || fallback)` converts only
  `BinderError::Unavailable` into the caller's manifest-backed value; remote
  errors (dead object, security, protocol) still propagate.
- `PlatformTransport::is_available()` is true on Android or when the
  `MINIDEX_PLATFORM_BIN` directory has a `service` file.

## Override / test hook

`MINIDEX_PLATFORM_BIN=<dir>` (same variable as `binder_client`) replaces
`/system/bin` for `service`, `cmd` and `am`. On a host without that directory
all platform calls fail with `BinderError::Unavailable`; no shell is spawned
for argument validation or opaque arguments.

## Tests

`runtime/tests/binder_full.rs` (`cargo test --test binder_full`):

- request Parcel roundtrips through `ParcelReader` (primitives, strings,
  arrays, Parcelable, null binder/parcelable) plus the typed `args()` view;
- reply decoding for every typed shape, nullability, truncation and required
  null errors;
- exception status → `AidlException` mapping for all documented codes;
- in-process `MockBridge`: ServiceManager list/get/check/require/connect/add,
  descriptor mismatch, transact argument recording, dead-object marking and
  fail-fast, ping/interface special codes, PackageManager/ActivityManager/
  WindowManager helpers, display decode/errors, custom display code;
- platform error classification, `service check` output parsing,
  `fallback_if_unavailable`;
- host path: `MINIDEX_PLATFORM_BIN` pointed at a missing directory yields
  typed `Unavailable` errors, opaque args yield `Unsupported`;
- Unix-only: mock `service` / `cmd` / `am` shell scripts exercise the real
  `PlatformTransport` end to end (list/check/get, ping, `isPackageAvailable`,
  `checkPackageStartable`, `cmd package path`, `am start`, display
  size/density, dead-object error, missing service).

## Device / emulator behavior

- On a real device/emulator the default `/system/bin` binaries are used. The
  process must have the SELinux/shell permissions the `service` tool itself
  has; restricted services return `SecurityException` / permission denials,
  mapped to `BinderError::Remote { Security }`.
- `service call` re-resolves the service by name on every transaction, so a
  service that restarts becomes reachable again through a fresh proxy; a
  proxy marked dead stays dead locally.
- `service list` descriptors depend on the device: a service may report an
  empty descriptor. Helper clients fall back to the known descriptor
  constant; raw proxies keep the reported one.
- `service call` prints the reply Parcel as `Result: Parcel(...)`; the
  `binder_client::parse_call_words` parser handles both the single-line and
  hex-dump forms. A void/exception-free AIDL reply still has the status word
  `0`, so replies are never empty for normal calls.
- `addService` is not available through the platform binary; treat
  `BinderError::Unsupported` as the signal to keep the Binder server in
  process or fall back to the manifest-backed implementation.
- On a non-Android host without `MINIDEX_PLATFORM_BIN`, every helper fails
  fast with `Unavailable`; use `fallback_if_unavailable` to keep host tests
  and manifest-backed service answers working.

## Integration notes

- Only `runtime/src/binder_full.rs`, `runtime/tests/binder_full.rs` and this
  note were changed; `lib.rs` already declares `pub mod binder_full;`.
- `binder_client.rs` and `binder_parcel.rs` were reused as-is.
- A future `Vm::try_services_native` wiring can construct
  `ServiceManager::new()`, call the helpers when
  `ServiceManager::is_available()` (or use `fallback_if_unavailable`), and
  map `BinderError::exception_name()` onto the corresponding Java exception
  on remote failures.
