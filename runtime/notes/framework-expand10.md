# Framework expansion phase 10 — pure-Java stubs from `notes/m3-coverage.md`

Date: 2027-01-01. Additive work in `framework/src/**` plus a rebuilt
`framework/android_stubs.jar` / `framework/android_stubs.dex` (javac --release 8
+ D8 `--min-api 37`, same flow as `framework/README.md`). No runtime `src/*.rs`
edits.

## Coverage before / after

`scripts/coverage_m3.py` (input `C:/Users/rusel/.capy/work/di_test.apk`) ran
without script changes. The "before" column is the committed
`notes/m3-coverage.md` at the start of this phase; the "after" column is the
script run after the stub dex rebuild (scratch output at
`~/.capy/work/m3-coverage-after.md`; `notes/m3-coverage.md` was left untouched
because other threads share the tree).

| metric | before | after |
| --- | ---: | ---: |
| stub classes defined | 247 | 511 |
| stub methods declared | 2,252 | 4,737 |
| framework classes in stubs | 191 | 382 |
| missing framework classes | 784 | 586 |
| missing framework methods | 4,649 | 3,015 |
| missing method invocations (weighted) | 21,488 | 8,775 |
| missing class references (weighted) | 16,186 | 8,951 |
| missing field accesses (context) | 1,799 | 883 |
| native method keys (static scan) | 340 | 438 |

The after numbers include concurrent work by other threads (native keys and
stub additions landed in the shared tree during this phase), so they are not
attributable to phase 10 alone. Phase-10-specific check: after the rebuild the
coverage script reports zero missing methods for `JsonReader`,
`SQLiteDatabase`, `ColorStateList`, `ServiceManager`, `ActivityManager`,
`WindowManager`, `Vibrator`, `Location`, `TelephonyManager`,
`ConnectivityManager`, `NetworkInfo`, `Base64`, `Html`, `StatFs`, `Cursor`,
`ContentObserver`, `DataSetObserver` and `JsonToken`. The remaining near
matches are unrelated classes (`MatrixCursor`, `Base64OutputStream`).

## New classes

- `android.util.JsonToken` (plain value class with static constants, `.name()`,
  `.ordinal()`, `values()`, `valueOf()`; plain class instead of a Java `enum` so
  it works on the VM) and `android.util.JsonReader`: minimal deterministic JSON
  parser over a `java.io.Reader` — `peek`, `hasNext`,
  `beginObject`/`endObject`, `beginArray`/`endArray`, `nextName`, `nextString`,
  `nextInt`, `nextLong`, `nextDouble`, `nextBoolean`, `skipValue`, `getPath`,
  `close`. Tokenizes eagerly and distinguishes object names from string values.
  Number parsing is done in-Java (no `Double.parseDouble`/`Long.parseLong`
  dependency), and string encoding uses `StringBuilder.append(char)` because the
  VM has no `String(byte[])` constructor.
- `android.database.sqlite.SQLiteDatabase`: `openOrCreateDatabase` (File/String,
  with optional `DatabaseErrorHandler`), `openDatabase`, `deleteDatabase`,
  `getPath`, `isOpen`, `close`, `execSQL`, `rawQuery`/`query` variants returning
  `null`, `insert*`/`replace*` returning `1`, `update`/`delete` returning `0`,
  transactions (`beginTransaction`, `setTransactionSuccessful`,
  `endTransaction`, `inTransaction`), `compileStatement`, `getAttachedDbs`,
  `CursorFactory` nested interface. Supporting classes: `SQLiteClosable`,
  `SQLiteProgram`, `SQLiteStatement`, `SQLiteQuery`, `SQLiteCursorDriver`,
  `SQLiteCursor` (implements `Cursor`), `SQLiteException`,
  `SQLiteOpenHelper`, `SQLiteTransactionListener`, `DatabaseErrorHandler`.
- `android.database.ContentObserver`, `android.database.DataSetObserver`;
  `android.database.Cursor` gained `requery`, `getExtras`,
  `register/unregisterContentObserver`, `register/unregisterDataSetObserver`.
- `android.os.ServiceManager`: `getService`/`checkService` -> `null`,
  `listServices` -> empty array, `addService` no-op.
- `android.app.ActivityManager` with nested `MemoryInfo`,
  `RunningAppProcessInfo`, `RunningTaskInfo`, `RecentTaskInfo` (deterministic
  4 GiB / 512 MB heap, one foreground process/task);
  `android.content.pm.ConfigurationInfo.getGlEsVersion` -> `"3.2"`.
- `android.view.WindowManager` now declares
  `getCurrentWindowMetrics`/`getMaximumWindowMetrics` (already implemented by
  `WindowManagerImpl`).
- `android.os.Vibrator`, `VibrationEffect` (one-shot/waveform factories),
  `VibratorManager`, `AudioAttributes`, `StatFs` (fixed 4096-byte blocks,
  4194304 total / 1048576 available), `CancellationSignal`.
- `android.location.Location` (fields + deterministic `toString`),
  `LocationManager`, `LocationListener`, `Criteria`, `GpsStatus`.
- `android.telephony.TelephonyManager` (single SIM, unknown network type, empty
  operator strings, null ids), `TelephonyCallback`, `TelephonyDisplayInfo`,
  `ServiceState`.
- `android.net.ConnectivityManager` (disconnected `NetworkInfo`, null
  active network/capabilities, `NetworkCallback`), `NetworkInfo` with
  plain-class `State`/`DetailedState` constants, `Network`, `NetworkCapabilities`,
  `LinkProperties`, `NetworkRequest` + `Builder`.
- `android.util.Base64`: `encodeToString` now builds the result with
  `StringBuilder.append(char)` (previously `new String(byte[])`, unresolved on
  the VM); behavior unchanged.
- `android.text.Html`: `fromHtml` strips tags and decodes common entities into a
  `Spanned` (`length`, `charAt`, `subSequence`, `toString`), plus `toHtml` and
  `escapeHtml`.
- `android.content.Context`: added `TELEPHONY_SERVICE`, `LOCATION_SERVICE`,
  `VIBRATOR_MANAGER_SERVICE`, `WIFI_SERVICE` constants.
- `android.app.Activity.getSystemService`: now returns `WindowManagerImpl`,
  `ActivityManager`, `Vibrator`, `VibratorManager`, `ConnectivityManager`,
  `TelephonyManager`, `LocationManager` for the matching service names.
- `android.util.Base64` and `android.content.res.ColorStateList` already existed
  and covered the M3 references; no changes were needed.

## Tests

`tests/framework_expand10.rs` runs
`tests/java_src/framework_expand10/FrameworkExpand10.java` (packaged as
`tests/fixtures/framework_expand10.dex`) and compares stdout byte-for-byte with
the JVM run against `framework/android_stubs.jar`. It covers the JsonReader
token walk, SQLiteDatabase/statement/cursor behavior, Base64 + ColorStateList,
ServiceManager/ActivityManager/Vibrator, Location/TelephonyManager,
ConnectivityManager/NetworkInfo/NetworkRequest, Html, StatFs and
WindowManagerImpl metrics.
