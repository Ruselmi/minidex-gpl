# Framework expansion phase 3

Pure-Java additions to `framework/src/` for common app-facing Android classes.
No new native methods were added. `framework/android_stubs.jar` and
`framework/android_stubs.dex` were rebuilt with the normal javac + D8 container
flow.

## Added classes

- `android.app.Application` (extends `Context`): `onCreate`, `onTerminate`,
  `onConfigurationChanged`, `onLowMemory`, `onTrimMemory`, `attachBaseContext`,
  `getBaseContext`; `getApplicationContext` returns `this`.
- `android.app.Service` (abstract, extends `Context`): `onCreate`,
  `onStartCommand` (returns `START_STICKY`), `onDestroy`, `onBind`, `onUnbind`,
  `onRebind`, `onTaskRemoved`, `stopSelf`/`stopSelfResult`, start-mode
  constants.
- `android.app.Dialog` (implements `DialogInterface`): `show`, `dismiss`,
  `cancel`, `hide`, `isShowing`, `setTitle(CharSequence/int)`, `getTitle`,
  `setContentView(View/int)`, `findViewById`, `getWindow`, cancelable flags.
- `android.app.AlertDialog` with nested `Builder`: `setTitle`, `setMessage`,
  `setPositiveButton`, `setNegativeButton` (text and resId overloads),
  `setCancelable`, `create`, `show`; dialog exposes `getMessage`,
  `getPositiveButtonText`, `getNegativeButtonText`, `performPositiveClick`,
  `performNegativeClick` for observability.
- `android.content.DialogInterface` (`BUTTON_*`, `OnClickListener`,
  `OnCancelListener`, `OnDismissListener`).
- `android.app.ActionBar` minimal stub; `Activity.getActionBar()` returns null.
- `android.content.BroadcastReceiver` (abstract `onReceive`).
- `android.content.IntentFilter`: action/category lists with `addAction`,
  `hasAction`, `countActions`, `getAction`, `addCategory`, `hasCategory`,
  `countCategories`, `getCategory`.
- `android.view.Window`: `FEATURE_*` constants, `setTitle`/`getTitle`,
  `setContentView(View/int)`, `getDecorView` (lazily creates a `View`),
  `getContentView`, `findViewById`, `requestFeature`.
- `android.os.SystemClock`: `uptimeMillis`, `elapsedRealtime`,
  `elapsedRealtimeNanos`, `currentThreadTimeMillis` all return `0L`;
  `sleep` is a no-op.
- `android.os.Parcelable` interface (`describeContents`, `writeToParcel`,
  nested `Creator<T>`, `CONTENTS_FILE_DESCRIPTOR`,
  `PARCELABLE_WRITE_RETURN_VALUE`).
- `android.util.DisplayMetrics`: public `widthPixels`, `heightPixels`,
  `density`, `densityDpi`, `scaledDensity`, `xdpi`, `ydpi`; defaults are
  1080x1920 at 320 dpi / density 2.0 (`densityDpi = DENSITY_XHIGH`), plus
  `setToDefaults`, `setTo`, density constants.
- `android.widget.Adapter`, `ListAdapter` interfaces; abstract `BaseAdapter`
  with Android's default `getItem`/`getItemId`/view-type methods.
- `android.widget.ArrayAdapter<T>`: `(Context, int)`, `(Context, int, T[])`,
  `(Context, int, List<T>)` constructors, `getCount`, `getItem`, `getItemId`,
  `getView` (returns/reuses a `TextView`), `add`, `insert`, `remove`, `clear`,
  `getPosition`, `notifyDataSetChanged`.
- `android.widget.ListView` (extends `AdapterView`).
- `android.widget.ImageButton` (extends `ImageView`).

## Changed classes

- `android.content.Context`: `registerReceiver` (returns null),
  `unregisterReceiver`, `sendBroadcast`, `getResources()`, `getText(int)`,
  `getString(int, Object...)`. `getString(int)` still returns `""`.
- `android.content.res.Resources`: `getDisplayMetrics()` (cached per
  instance), `getConfiguration()`.
- `android.app.Activity`: `getWindow()` (lazy), `setTitle(CharSequence/int)`,
  `requestWindowFeature(int)` no-op, `getActionBar()` returning null.
- `android.os.Parcel`: extra no-op array/byte/Parcelable helpers
  (`writeIntArray`, `readIntArray`, `createIntArray`, `writeStringArray`,
  `readStringArray`, `createStringArray`, `writeStringList`, `readStringList`,
  `createStringArrayList`, `writeByteArray`, `readByteArray`,
  `createByteArray`, `writeParcelable`, `readParcelable`). Existing read/write
  semantics unchanged.
- `android.widget.AdapterView`: `setAdapter(Adapter)`/`getAdapter()`;
  `getCount()` returns the adapter count when an adapter is set, otherwise the
  existing child count (keeps `framework_expand2` behavior).
- `android.widget.TextView`: `append(CharSequence)`,
  `append(CharSequence, int, int)`, `setSingleLine()`/`(boolean)`,
  `setMaxLines`/`getMaxLines` (default `Integer.MAX_VALUE`),
  `setEllipsize`/`getEllipsize`, `setTextAppearance` overloads,
  `setText(CharSequence/int)`, `getTextSequence`. `getText()` keeps its
  original `String` return type.
- `android.text.TextUtils`: nested `TruncateAt` class (`START`, `MIDDLE`,
  `END`, `MARQUEE`) with `name()`/`toString()`.

## Fixture and test

`tests/java_src/framework_expand3/FrameworkExpand3.java` exercises the new
classes: Application, DisplayMetrics, SystemClock, Window/Activity, Dialog,
AlertDialog.Builder, BroadcastReceiver/IntentFilter, Parcelable/Parcel
extras, ArrayAdapter/BaseAdapter/ListView, TextView additions, ProgressBar,
ImageButton and Service. `tests/framework_expand3.rs` loads `STUB_DEX` +
`tests/fixtures/framework_expand3.dex` and asserts the VM stdout matches the
JVM run of the same fixture.

```
javac --release 8 -encoding UTF-8 -cp framework/android_stubs.jar \
  -d build/fx3_classes tests/java_src/framework_expand3/FrameworkExpand3.java
java -cp "build/fx3_classes;framework/android_stubs.jar" FrameworkExpand3
jar cf build/fx3.jar -C build/fx3_classes .
java -Dcom.android.tools.r8.dexContainerExperiment=true \
  -cp "C:\Users\rusel\.capy\work\build-tools\android-37.0\lib\d8.jar" \
  com.android.tools.r8.D8 --min-api 37 --output build/fx3_dex build/fx3.jar
cp build/fx3_dex/classes.dex tests/fixtures/framework_expand3.dex
```

## VM caveats found while writing the stubs

- `CharSequence` is not fully implemented by the VM: `subSequence(II)` is an
  unresolved method. `TextView.append(CharSequence, int, int)` converts to
  `String` and uses `String.substring(II)` instead.
- `instanceof` does not walk interfaces (see `framework-expand.md`), so the
  fixture avoids asserting interface `instanceof` and only checks class
  hierarchy (`convertView instanceof TextView`, base-class casts).

## Verification

- `cargo test --test framework_expand3` — 1 passed
- `cargo test --test android --test android_layout --test android_layout_interact --test framework_expand --test framework_expand2 --test javautil` — all passed
- `cargo test --no-fail-fast` — all test binaries green (only the 4 known
  ignored `unicode.rs` VM bugs).
