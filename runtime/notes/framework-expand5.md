# Framework expansion phase 5 — LayoutInflater factories and DeviceInfo walls 1-3

Date: 2027-01-01. Pure-Java additions in `framework/src/**`. No runtime
(`src/*.rs`) edits. Stub jar + dex rebuilt with the javac + D8 container flow
(`~/.capy/work/di_chase/build_stubs.sh`, same steps as `framework/README.md`).

## Goal: clear `LayoutInflater.getFactory()` blocker for `di_test.apk`

The reflection/annotations pass in `notes/reflection-annotations.md` left the
real DeviceInfo APK stopping at:

```
launch failed: unresolved method: Landroid/view/LayoutInflater;->getFactory()Landroid/view/LayoutInflater$Factory;
```

Added:

- `android.view.LayoutInflater`
  - nested `Factory` (`onCreateView(String, Context, AttributeSet)`) and
    `Factory2` (`onCreateView(View, String, Context, AttributeSet)`) interfaces
  - `getFactory`/`setFactory`/`getFactory2`/`setFactory2`
    (`setFactory2` also sets `getFactory`, matching upstream), `cloneInContext`
  - `createView(String, AttributeSet)` + `createView(View, String, AttributeSet)`
    that consult the installed factory first, then instantiate the standard
    tags (`View`, `ViewGroup`, `ViewStub`, `TextView`, `Button`, `ImageButton`,
    `ImageView`, `EditText`, `CheckBox`, `ProgressBar`, `LinearLayout`,
    `FrameLayout`, `RelativeLayout`, `ScrollView`, `Toolbar`), stripping
    `android.widget.` / `android.view.` / `android.webkit.` prefixes.
  - `inflate(int, ViewGroup)` / `inflate(int, ViewGroup, boolean)` remains pure
    Java: returns a placeholder `FrameLayout`, honoring `attachToRoot` by
    adding it to the root and returning the root. Real XML inflation is still
    done by the VM's native `Activity.setContentView(I)` path.
- `android.util.AttributeSet` interface with the referenced getters
  (`getAttributeCount`, `getAttribute*Value`, name/namespace/resource/style
  accessors).
- `android.view.View`: `getContext`, `(Context, AttributeSet[, int])`
  constructors, `getParent`/package-private `setParent`, `getViewTreeObserver`,
  `OnTouchListener` + `setOnTouchListener`/`getOnTouchListener`, and
  `dispatchTouchEvent`.
- `android.view.ViewParent` interface with the referenced nested-scroll and
  accessibility methods; `ViewGroup implements ViewParent` (`getParent`,
  `isLayoutRequested`, request/accessibility/nested-scroll no-ops). `addView`
  now assigns the child's parent.
- `android.view.ViewTreeObserver` with `OnGlobalLayoutListener`,
  `OnScrollChangedListener`, `OnDrawListener`, `OnPreDrawListener`, listener
  add/remove, `isAlive`, and dispatch methods plus listener counts for
  observability.
- `android.view.ViewStub` (extends `View`): layout resource / inflated id /
  inflater accessors, `setVisibility`, `inflate()` returning a placeholder
  `FrameLayout`.
- `android.widget.PopupWindow` with all constructors and the methods referenced
  by the APK (`setContentView`/`getContentView`, width/height,
  focusable/touchable/outside-touchable/clipping/overlap/input-method/window
  layout type/animation style, background, dismiss listener, touch
  interceptor, show/update/dismiss, `getMaxAvailableHeight`, transition
  setters). `dismiss()` invokes `OnDismissListener` when showing.
- `android.transition.Transition` minimal (listener, target, clone, epicenter
  callback) so `PopupWindow.setEnterTransition/setExitTransition` resolve.
- `android.content.ContextWrapper` (delegates resources/system service/string/
  content resolver/shared prefs to base) and `android.content.MutableContextWrapper`
  (keeps its own base field so `setBaseContext` works on the current VM, which
  does not propagate a write to the inherited protected `base` field).
- `android.app.Activity`: `getLayoutInflater` (cached), `getMenuInflater`,
  `getApplication`, `attachBaseContext`, `setResult(int)`/`setResult(int, Intent)`
  + `getResultCode`/`getResultIntent`, `startActivityForResult(Intent, int,
  Bundle)`, `getTitle`, `setTheme`, `setRequestedOrientation`,
  `setFinishOnTouchOutside`, `overridePendingTransition`, `isDestroyed`,
  `isChangingConfigurations`, `isChild`, `isInMultiWindowMode`,
  `closeOptionsMenu`/`openOptionsMenu`/`invalidateOptionsMenu`, `recreate`,
  `finishAffinity`, `reportFullyDrawn`, `requestPermissions`,
  `shouldShowRequestPermissionRationale`, lifecycle no-ops (`onRestart`,
  `onPostCreate`, `onPostResume`, `onNewIntent`, `onConfigurationChanged`,
  `onActivityResult`, `onBackPressed`, `onUserInteraction`, `onUserLeaveHint`,
  `onTrimMemory`, `onTitleChanged`), `setContentView(View, LayoutParams)`,
  `getLastNonConfigurationInstance`, `getParentActivityIntent`,
  `navigateUpTo`, `shouldUpRecreateTask`.
  - **Signature fix:** `requestWindowFeature(int)` now returns `boolean` (the
    APK calls `()Z`; the old `void` stub did not match). This required
    regenerating the existing `tests/fixtures/framework_expand3.dex` from its
    unchanged source; its expected stdout is unchanged and the test is green.
- `android.content.Context`: `getPackageManager`, `getApplicationInfo`,
  `checkSelfPermission`/`checkCallingOrSelfPermission`/`checkPermission`
  (return `PERMISSION_GRANTED`), `getFilesDir`, `getCacheDir`.
- `android.content.pm` package: `PackageManager` (permission constants,
  feature constants, component-enabled constants, flags wrappers
  `PackageInfoFlags`/`ApplicationInfoFlags` with `of(long)`,
  `NameNotFoundException`, package/application/component info queries,
  `hasSystemFeature` false, `queryIntent*` empty lists, install helper
  no-ops), plus `PackageInfo`, `ApplicationInfo`, `PackageItemInfo`,
  `ComponentInfo`, `ActivityInfo`, `ServiceInfo`, `ProviderInfo`,
  `ResolveInfo`, `Signature`.
- `android.content.ComponentName` minimal.
- `android.os.LocaleList` + `Configuration.getLocales/setLocales/setLocale/
  setLayoutDirection/diff/equals(Configuration)`; `Build.getRadioVersion()`
  returns `""`.

## DeviceInfo APK rounds (`apkrun` on `C:\Users\rusel\.capy\work\di_test.apk`)

Each round: rebuild stub dex + `cargo run --quiet --bin apkrun -- ...`.

| Round | Wall | Cleared by |
|-------|------|------------|
| 0 (before) | `LayoutInflater.getFactory()LayoutInflater$Factory` | new LayoutInflater factory API |
| 1 | `Activity.getLastNonConfigurationInstance()Object` | Activity additions |
| 2 | `Context.getPackageManager()PackageManager` | Context + `content.pm` stubs |
| 3 | `Configuration.getLocales()LocaleList` | Configuration + LocaleList |
| 4 | `String.split(String,int)[String` | not a framework stub — VM `String` gap, left for the VM/java owner |

Round wall-clock: 176.6s (incl. first rebuild), 116.6s, 201.0s, 126.9s. No
app `Log.i` output was produced before the current `String.split` wall; this is
still component startup. The `String.split(String,int)` wall is recorded in
`notes/deviceinfo-after-wave4.md` as a minor VM gap; it now blocks the APK ahead
of the `res/` payload wall.

## Fixture and test

`tests/java_src/framework_expand5/FrameworkExpand5.java` covers
LayoutInflater factories/`createView`/`cloneInContext`/`inflate`,
ContextWrapper/MutableContextWrapper, ViewParent/View.getParent/ViewGroup
parenting, ViewTreeObserver listeners and dispatch, ViewStub, PopupWindow
show/dismiss/update/listener, and the new Activity methods.
`tests/framework_expand5.rs` loads `STUB_DEX` + `tests/fixtures/framework_expand5.dex`
and asserts stdout equals the JVM run (`build/fx5_expected.txt`, 87 lines).

Build commands are in the header of `tests/framework_expand5.rs` (javac
`--release 8`, JVM run for expected output, D8 `--min-api 37` to
`tests/fixtures/framework_expand5.dex`).

VM caveat found: writing an inherited protected field (`base`) from a
subclass method (`MutableContextWrapper.setBaseContext`) did not update the
field visible through the superclass getter, so `MutableContextWrapper` keeps
its own `mutableBase` field; fixture parity passes.

## Verification

- `cargo test --test framework_expand3 --test framework_expand5` — both pass
- `cargo test --no-fail-fast` — all test binaries passed, 0 failed (including
  `framework_expand5`, `framework_expand3`, `android`, `android_layout*`,
  `framework_expand*`, `showcase_apk`, `android_surface`, and
  `deviceinfo_smoke`)
