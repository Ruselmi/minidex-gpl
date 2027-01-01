# Host-backed Android services (PackageManager / ActivityManager / Display)

The bundled Java stubs for `PackageManager`, `ActivityManager` and
`WindowManager`/`Display` return hard-coded placeholders. With an APK loaded,
the runtime now answers those calls from the APK's parsed manifest instead.

## Manifest attachment (`src/vm.rs`, `src/android.rs`)

- `Vm::attach_manifest(Manifest)` stores a clone of the manifest that
  `AppSession::launch_inner` already parses from the APK (`Manifest` already
  derives `Clone`). `Vm::manifest()` reads it back.
- `AppSession` calls `vm.attach_manifest(manifest.clone())` next to
  `vm.attach_apk(apk)`.
- The new early hook `Vm::try_services_native` runs in `call_method` and in
  `invoke_dispatch` (host path) right before the resources natives, i.e.
  before the Java method is resolved, exactly like the `Resources` hooks.
- **Gated on the manifest**: when no manifest is attached (bare-DEX runs via
  `run_main`, e.g. the `framework_expand*` fixtures) the hook returns
  `Ok(None)` and the Java stub bodies keep their old behaviour.
- Each interception also checks that the method's declaring class *and* the
  receiver are assignable to the service class, so unrelated classes with the
  same method name are never caught. `WindowManager` is matched through the
  interface, so both `invoke-interface WindowManager.getDefaultDisplay()` and
  direct `WindowManagerImpl` calls hit the hook.

Framework objects are allocated with `Vm::new_object` + their Java `<init>`
(so stub field defaults/constructors apply) and the host then writes fields
through their **full resolved keys** (`Lclass;->name:type`, via
`resolve_instance_field`) so guest `iget`/`iput` bytecode sees them.

## What each call returns

| Call | Host behaviour |
| --- | --- |
| `PackageManager.getPackageInfo(String, int)` and `(String, PackageInfoFlags)` | `PackageInfo` with `packageName`, `versionCode`, `longVersionCode`, `versionName`, `minSdkVersion`, `targetSdkVersion`, `applicationInfo`, `activities`/`receivers`/`services`/`providers` arrays |
| `PackageManager.getApplicationInfo(String, int)` / `(String, ApplicationInfoFlags)` | `ApplicationInfo` for the app (`packageName`, `name`, `nonLocalizedLabel` = manifest label, version fields, sdk fields, `processName` = package, `dataDir` = `/data/data/<pkg>`, `sourceDir`/`publicSourceDir` = APK path) |
| `PackageManager.getApplicationLabel(ApplicationInfo)` | manifest application label (falls back to the package name); null argument → NPE |
| `PackageManager.getLaunchIntentForPackage(String)` | `Intent` with action `android.intent.action.MAIN`, category `android.intent.category.LAUNCHER`, component `<pkg>/<launcher activity>`, flags `FLAG_ACTIVITY_NEW_TASK` (0x10000000); `null` for another package or no launcher activity |
| `PackageManager.hasSystemFeature(String)` | `true` only for `android.hardware.touchscreen`; `false` for every other feature (camera, nfc, wifi, telephony, ...) |
| `ActivityManager.isLowRamDevice()` | `false` |
| `ActivityManager.getMemoryInfo(MemoryInfo)` | `totalMem` 4 GiB, `availMem` 2 GiB, `threshold` 256 MiB, `lowMemory` false |
| `ActivityManager.getRunningAppProcesses()` | `ArrayList` with one `RunningAppProcessInfo`: `processName` = package, `pid` 1, `uid` 10068, importance `IMPORTANCE_FOREGROUND` (100), `pkgList` = `[package]` |
| `ActivityManager.getDeviceConfigurationInfo()` | `ConfigurationInfo` with `reqGlEsVersion` 0x00030002 (3.2), `reqTouchScreen` 3 (finger), `reqKeyboardType` 1 (none), `reqNavigation` 1 (nonav) |
| `WindowManager(Impl).getDefaultDisplay()` | fresh `android.view.Display` |
| `Display.getMetrics(DisplayMetrics)` / `getRealMetrics(DisplayMetrics)` | sets `widthPixels` 1280, `heightPixels` 720, `density` 1.0, `densityDpi` 160, `scaledDensity` 1.0, `xdpi`/`ydpi` 160.0 on the supplied object |
| `Display.getWidth()` / `getHeight()` | 1280 / 720 |
| `Display.getSize(Point)` / `getRealSize(Point)` | `x` 1280, `y` 720 |
| `PackageManager.getPackageInfo`/`getApplicationInfo` for an unknown package | throws `android.content.pm.PackageManager$NameNotFoundException` (`detailMessage` = requested package name) |

Manifest defaults when an attribute is missing: `versionCode` 1, `versionName`
"1.0" (same as the stub defaults), `minSdkVersion` 1, `targetSdkVersion` =
`minSdkVersion` (or 1). Component arrays are always present (possibly empty):
activities and receivers are `ActivityInfo[]`, services `ServiceInfo[]`,
providers `ProviderInfo[]`; each entry carries `name` (fully qualified),
`packageName`, `applicationInfo` and `exported` when the manifest states it.

`Manifest.components` already resolves relative component names against the
package (`src/apk.rs`), so entries/starter components hold full class names.

## Fixture (`tests/fixtures/m4_services.apk`)

Built by `scripts/build_m4_services_apk.py` (same AXML + D8 container-v041
recipe as `m3.apk`, no resources needed). Manifest: package
`com.example.m4`, versionCode 7, versionName "1.2.3", minSdk 24, targetSdk 37,
label "M4 Services Demo", activities `.ServicesActivity` (MAIN/LAUNCHER) and
`.SecondActivity`, service `.SyncService`, receiver `.BootReceiver`.

`tests/java_src/m4_services/com/example/m4/ServicesActivity.java` calls every
API above in `onCreate` and logs the results under tag `M4`.

## Tests (`tests/m4_services.rs`)

Five tests launch the APK through `AppSession::launch` and assert the logged
values (and that `vm.manifest()` carries the manifest metadata):

- `package_manager_reports_manifest_metadata`: package/version/sdk/label,
  application info, component arrays, the `PackageInfoFlags` overload,
  `getApplicationInfo` and `getApplicationLabel`.
- `launch_intent_and_features_come_from_the_manifest`: launch intent
  component/action/category/flags, `null` for a foreign package,
  `hasSystemFeature` true/false.
- `unknown_package_throws_name_not_found`: `getPackageInfo` and
  `getApplicationInfo` for `com.example.other` throw
  `PackageManager$NameNotFoundException` (caught as `Exception` and checked
  with `instanceof`; message is the requested package name).
- `activity_manager_reports_host_values`: low-RAM false, memory info, the
  single running app process, configuration info.
- `display_reports_host_geometry`: `getMetrics` values, `getRealMetrics`,
  `getWidth`/`getHeight` and `getRealSize(Point)`.

Note: `new WindowManagerImpl().getDefaultDisplay().getWidth()` in the
manifest-free `framework_expand7` fixture still returns the stub's 1080,
because no manifest is attached there — the hook is inert without one.
