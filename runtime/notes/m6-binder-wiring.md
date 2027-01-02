# M6.2 `binder_client` wiring into `Vm` services

`Vm::try_services_native` now layers the real Android system-service client
(`src/binder_client.rs`, `AndroidServices`) ahead of the manifest-backed
service answers. It is **opt-in** so host and manifest tests are unchanged.

## Enabling

- `MINIDEX_PLATFORM_SERVICES=1` (also accepts `true`, `yes`, `on`) enables the
  flag when `Vm::new` runs.
- Explicit setter/getter:
  - `Vm::set_platform_services(bool)`
  - `Vm::platform_services_enabled()`
- The flag is active only when `cfg!(target_os = "android")` **or**
  `MINIDEX_PLATFORM_BIN` is set (the existing mock/override directory hook in
  `binder_client`). On a plain host without the override the flag is inert.

Every platform call is best-effort: when the platform command fails, the
manifest-backed arm (or the bundled Java stub) still answers.

## Routes

| Guest call | Platform call | Result / fallback |
|---|---|---|
| `PackageManager.getPackageInfo(pkg, flags)` for `pkg != manifest.package` | `AndroidServices::package_path(pkg)` | `PackageInfo` with `packageName = pkg`, `versionCode = 0`, `versionName = "0"`, `longVersionCode = 0`, and `applicationInfo.sourceDir` / `publicSourceDir` set to the first APK path (split-APK lines follow the first). On failure throws `NameNotFoundException` as before. |
| `PackageManager.getApplicationInfo(pkg, flags)` for `pkg != manifest.package` | `AndroidServices::package_path(pkg)` | Same platform `ApplicationInfo` (name/processName/dataDir, `sourceDir`/`publicSourceDir`, version 0); on failure throws `NameNotFoundException`. |
| `PackageManager.getInstalledPackages(int / PackageInfoFlags)` | `AndroidServices::package_list("")` | `ArrayList<PackageInfo>` with package names (version 0); platform failure leaves the stub's empty list. |
| `PackageManager.getInstalledApplications(int)` | `AndroidServices::package_list("")` | `ArrayList<ApplicationInfo>` for the listed packages; platform failure leaves the stub behavior. |
| `Context`/`Activity.startActivity(Intent[, Bundle])` with an explicit non-null `ComponentName` | `AndroidServices::start_activity("pkg/cls")` | Returns null (void). No explicit component keeps the stub no-op; `am` failures are logged (`W/MINIDEX: ...`) and treated as the stub no-op. |
| `SystemProperties.get(String)` / `get(String, String)` (static) | `AndroidServices::getprop(name)` | Property string; unset/failed reads return the default (or `""`). Handled for static calls from guest DEX even though the class is absent from the framework stubs. |
| `ServiceManager.listServices()` / `listServices(int)` (static) | `AndroidServices::service_list()` | `String[]` of service names; platform failure falls back to the stub's empty array. |

`getPackageInfo`/`getApplicationInfo` for the APK's own manifest package keep
the existing manifest-backed values (activities, services, version, label).

## Fallback contract

- Platform command succeeds → platform-derived object.
- Platform command fails for another package → `NameNotFoundException`
  (matches the previous manifest behavior for unknown packages).
- Platform command fails for list queries / startActivity / properties /
  ServiceManager → log line plus stub/default value; no guest exception.

## Tests

`runtime/tests/m6_services_platform.rs` (plus helper unit tests in `vm.rs`):

- flag defaults off, setter toggles, `MINIDEX_PLATFORM_SERVICES=1` enables at
  construction (`0` stays off),
- package routing failure still yields `NameNotFoundException`,
- Unix mock `cmd`/`am` scripts under `MINIDEX_PLATFORM_BIN` verify
  `getPackageInfo` fills `applicationInfo.sourceDir`/`publicSourceDir` with the
  real path, `getInstalledPackages` returns the listed packages, and
  `startActivity` invokes `am start -n pkg/cls` only for an explicit component.
- `vm.rs` unit tests cover the platform `PackageInfo`/`ApplicationInfo` builder
  and explicit `ComponentName` extraction.
