# Framework expansion phase 6 — DeviceInfo startup walls and broad pure-Java stubs

Date: 2027-01-01. All changes are pure-Java additions under `framework/src/**`;
no runtime (`src/*.rs`) edits. Stub jar + dex rebuilt with the javac + D8
container flow (`~/.capy/work/di_chase/build_stubs.sh`, same steps as
`framework/README.md`; the stub dex is now ~350 KB).

## Stub additions (phase 6)

Prioritised from the M3 coverage report (`notes/m3-coverage.md`) and the
DeviceInfo walls:

- `android.content.res.ColorStateList` (new): `EMPTY` (non-final, see VM note),
  `(int[][], int[])`, `valueOf(int)`, `getColorForState`, `getDefaultColor`,
  `isStateful`, `withAlpha`, `getStates`, `getColors`, `isOpaque`.
- `android.text.TextUtils`: `isEmpty(CharSequence)`,
  `equals(CharSequence, CharSequence)`, `equalsIgnoreCase`, `join` (Iterable
  and Object[]), `split(String, String)` (literal delimiter), `substring`,
  `getTrimmedLength`, `concat`, `ellipsize`, `writeToParcel`,
  `getLayoutDirectionFromLocale`, `isDigitsOnly`, `htmlEncode`, and the
  `CHAR_SEQUENCE_CREATOR` field. New `android.text.TextPaint`.
- `android.util.Log`: `isLoggable` (false), `wtf` overloads, `println`,
  `getStackTraceString`, priority constants; 3-arg `v/d/i/w/e` delegate to
  the existing native 2-arg hooks.
- `android.os.Parcel`: `writeNoException`, `readException`, `readStrongBinder`,
  `writeStrongBinder`, `writeStrongInterface`, `writeInterfaceToken`,
  `enforceInterface`, serializable/list/map/typed-array/value helpers,
  `createTypedArrayList`, `readArrayList`, `readHashMap`, `dataAvail`,
  `writeBoolean`/`readBoolean`, `readByteArray(byte[])`, `createTypedArray`,
  `readTypedArray`, `readParcelableArray`, `writeParcelableArray`.
- `android.os.IBinder`: `queryLocalInterface`, `transact`,
  `getInterfaceDescriptor`, `pingBinder`, `isBinderAlive`, link/unlink death,
  `DeathRecipient`, `LAST_CALL_TRANSACTION`, `FLAG_ONEWAY`.
  New `android.os.IInterface`, `android.os.RemoteException`,
  `android.os.Binder` (attach/query/transact, calling pid/uid no-ops).
- `android.os.Build`: `BOARD`, `HARDWARE`, `TAGS`, `DISPLAY`, `BOOTLOADER`,
  `CPU_ABI`, `CPU_ABI2`, `SOC_MANUFACTURER`, `SOC_MODEL`, `HOST`, `USER`,
  `SERIAL`, `RADIO_VERSION`, `SUPPORTED_ABIS`/32/64, `TIME`,
  `VERSION.BASE_OS`, `VERSION.SECURITY_PATCH`, `VERSION.PREVIEW_SDK_FINGERPRINT`,
  `Build.VERSION_CODES` (through `CINNAMON_BUN`).
- `android.content.res.Configuration`: added `locale`, `mcc`, `mnc`,
  `touchscreen`, `navigationHidden`, `colorMode`, `fontWeightAdjustment`,
  `hardKeyboardHidden`, `getLocale()`, and the SCREENLAYOUT/UI_MODE/KEYBOARD/
  NAVIGATION/TOUCHSCREEN/DENSITY constants; `setTo` copies the new fields.
- `android.view.View`: huge API surface for the startup/measure/layout path:
  `getMeasuredWidth/Height/State`, `setMeasuredDimension`, `measure`, `layout`,
  `getResources`, `getBackground`/`setBackground`/`setBackgroundDrawable`,
  `getScrollX/Y`/`scrollBy`/`scrollTo`, `setAlpha/getAlpha`, `getDrawableState`,
  `refreshDrawableState`, keyed `setTag(int, Object)`/`getTag(int)`,
  `setContentDescription/getContentDescription`, translation/rotations/scales/
  elevation/Z, `animate()` (`ViewPropertyAnimator`), `getLocationOnScreen/
  InWindow`, `setWillNotDraw`, `combineMeasuredStates`, `resolveSize(AndState)`,
  `getDefaultSize`, `generateViewId`, `mergeDrawableStates`, `isShown`,
  `getRootView`, `isAttachedToWindow`, attach-state/layout listeners,
  `onApplyWindowInsets`, `getWindowVisibility`, `getWindowVisibleDisplayFrame`,
  `getSystemUiVisibility/setSystemUiVisibility`, `getBaseline`,
  `getSuggestedMinimumWidth/Height`, `getGlobalVisibleRect`, `getDrawingRect`,
  `getHitRect`, `getMatrix`, `isLayoutRequested`, `getOverScrollMode`,
  `setLayerType`, `playSoundEffect`, `startAnimation/clearAnimation/
  setAnimation`, `invalidateOutline`, `postInvalidateOnAnimation`,
  `unscheduleDrawable`, `bringToFront`, `sendAccessibilityEvent`,
  `getLayoutDirection`, `getPaddingStart/End`, `setTextAlignment`,
  `setSaveEnabled`, `jumpDrawablesToCurrentState`, `setStateListAnimator`,
  `getImportantForAccessibility`, `awakenScrollBars`, `setDrawingCacheEnabled`,
  `draw/onDraw/onTouchEvent`, `getKeyDispatcherState`, selection/pressed/
  activated/focus state, `OnLongClickListener`/`OnKeyListener`/
  `OnFocusChangeListener`/`OnAttachStateChangeListener`/
  `OnLayoutChangeListener`/`OnApplyWindowInsetsListener` and the
  `MEASURED_*`/`LAYER_TYPE_*`/`OVER_SCROLL_*`/`NO_ID` constants.
- New `android.view.ViewPropertyAnimator` (chainable alpha/translation/
  scale/rotation, setDuration, setStartDelay, setInterpolator, setListener,
  start, cancel), `android.view.KeyEvent` (constants, `Callback`,
  `DispatcherState`, action/keyCode/meta/repeat/flags, modifier queries,
  `normalizeMetaState`, `isModifierKey`, `dispatch`), `KeyCharacterMap`,
  `android.view.WindowInsets`, `android.view.WindowInsetsController`,
  `android.view.SearchEvent`, `android.view.InputEvent`,
  `android.view.KeyboardShortcutGroup`, `KeyboardShortcutInfo`,
  `android.view.ActionMode`, `android.view.Menu`, `MenuItem`, `MenuInflater`,
  `android.view.WindowManager` (+ `LayoutParams`), `android.view.Display`,
  `android.view.DragEvent`, `DragAndDropPermissions`,
  `android.window.OnBackInvokedDispatcher`/`OnBackInvokedCallback`.
- Animation: `android.animation.Animator` (`AnimatorListener`,
  `AnimatorPauseListener`), `AnimatorListenerAdapter`, `AnimatorSet`,
  `ObjectAnimator` (ofFloat/ofInt/ofObject, TypeEvaluator, update listeners),
  `PropertyValuesHolder`, `ArgbEvaluator`, `StateListAnimator`;
  `android.view.animation.Animation` (+ `AnimationListener`),
  `AnimationUtils`, `LayoutAnimationController`, `Interpolator`.
  `LinearInterpolator` and friends now implement
  `android.view.animation.Interpolator`.
- `android.view.Window`: `Callback` interface (all methods),
  `getCallback/setCallback`, `addFlags/clearFlags/setFlags`, `getAttributes/
  setAttributes`, `setBackgroundDrawable`, `peekDecorView`, `setStatusBarColor`,
  `setNavigationBarColor/getNavigationBarColor/getStatusBarColor`, `hasFeature`,
  `setLayout`, `superDispatchKeyEvent`, `setDecorFitsSystemWindows`,
  `getInsetsController`.
- `android.app.Activity`: now `implements Window.Callback` (all methods,
  no-op/false), and `getWindow()` installs `this` as the window callback (the
  APK threw `IllegalArgumentException: Window callback may not be null`
  otherwise). `getMenuInflater()` now returns `android.view.MenuInflater`
  (Android signature; was `LayoutInflater`), plus `getComponentName`,
  `getFragmentManager`, `getWindowManager`, `getDisplay`,
  `registerActivityLifecycleCallbacks`, `onKeyUp/onKeyDown/onKeyLongPress`,
  `startIntentSenderForResult` (two overloads), `getOnBackInvokedDispatcher`,
  `requestDragAndDropPermissions`. New `android.app.FragmentManager`,
  `android.app.Application.ActivityLifecycleCallbacks`.
- `android.content.Context`: `obtainStyledAttributes` (4 overloads),
  `getTheme`, `setTheme`, `startActivity`/`startActivities`, `getClassLoader`,
  `getSystemService(Class)`, `getSystemServiceName`, `getDatabasePath`,
  `isRestricted`, `getAssets`, `bindService`/`unbindService`, `getDir`,
  `createPackageContext`, `getMainLooper`, `deleteDatabase`/`deleteFile`,
  `getCodeCacheDir`/`getNoBackupFilesDir`/`getDataDir`, `openFileOutput/
  openFileInput`, `createConfigurationContext`, `startService`/
  `startForegroundService`, `getMainExecutor`, `createDeviceProtectedStorage
  Context`/`isDeviceProtectedStorage`, `getOpPackageName`, external dirs,
  `getDrawable`/`getColor`, `registerReceiver` overloads,
  `registerComponentCallbacks`. New `android.content.ServiceConnection`,
  `ComponentCallbacks`.
- `android.content.res.Resources`: `getDimensionPixelOffset`, `getIdentifier`,
  `getBoolean`, `getStringArray`, `getText`, `getResourceName`,
  `getResourceEntryName`, `getResourcePackageName`, `getResourceTypeName`,
  `getValue`, `obtainAttributes`, `newTheme`, `getInteger`, `getDrawable`
  (incl. theme/density variants), `getColor(id, theme)`,
  `getColorStateList` (2 overloads), `getIntArray`, `obtainTypedArray`,
  `openRawResource`, `openRawResourceFd`, `getQuantityString`, `getAssets`,
  `updateConfiguration`, `getXml`/`getAnimation`, `parseBundleExtra`,
  `addLoaders`, `getSystem`; new nested `Resources.Theme`
  (`applyStyle`, `setTo`, `obtainStyledAttributes` overloads, `getDrawable`,
  `getColor`, `resolveAttribute`). New `AssetManager`,
  `AssetFileDescriptor`, `XmlResourceParser`.
- `android.content.res.TypedArray`: `getFloat`, `getColor`, `getInteger`,
  `getDrawable`, `peekValue`, `getIndexCount`, `getIndex`,
  `getLayoutDimension`, `getTextArray`, `getValue`, `getText`,
  `getColorStateList`, `getPositionDescription`, `getResources`, `getType`,
  `getChangingConfigurations`.
- New `android.util.TypedValue` (type/COMPLEX_* constants, `applyDimension`,
  `getDimension`, `getFraction`, `complexToFloat`,
  `complexToDimensionPixelSize`, `getFloat`, `setTo`, `coerceToString`).
  Note `RADIX_MULTS` is non-final (see VM note).
- `android.widget.TextView`: `getText()` is kept returning `String` (existing
  runtime helpers `AppSession::text_of` and fixtures `inflater` /
  `android_layout` / `m3_apk` / `android_intent` call
  `getText()Ljava/lang/String;`; changing it to the Android `CharSequence`
  signature broke those tests and was reverted). The APK calls the
  `CharSequence` descriptor, which stays an unresolved framework-method wall
  for now. `TextView.setHint`/`getHint` and `setAllCaps`/`isAllCaps` were
  deliberately left off `TextView` because the native inflater
  (`src/inflater.rs`) falls back to setting the `hint` field and to
  uppercasing the text when those methods are absent; declaring them made
  `inflater_attrs` fail (hint lost / text not uppercased). `EditText` keeps its
  own `hint` accessors. Also: `setTextColor(ColorStateList)`, `getTextColors`,
  `getCurrentTextColor`,
  `getPaint`, `setTypeface` variants, `getTypeface`, `setInputType`/
  `getInputType`, `setHint`/`getHint`, `setImeOptions`/`getImeOptions`,
  `setAllCaps`, `setHorizontallyScrolling`, `setIncludeFontPadding`,
  line spacing, min/max lines/width/ems, `getLineCount`, break strategy,
  hyphenation, autosize methods, text-changed/transformation/key listeners,
  compound drawables, `getCompoundPadding*`, `getTotalPadding*`, editable/
  batch edit, `onCreateInputConnection`, `getLayout`, text locale/letter
  spacing/font variation, selection accessors, `getTextDirectionHeuristic`,
  `getTextMetricsParams`, `getTextClassifier/setTextClassifier`.
  New `android.text.TextPaint`, `TextWatcher`, `InputFilter`, `Spanned`,
  `Spannable`, `Layout`, `TextDirectionHeuristic`, `PrecomputedText`,
  `method.TransformationMethod`, `method.KeyListener`,
  `view.textclassifier.TextClassifier`, `view.inputmethod.EditorInfo`,
  `view.inputmethod.InputConnection`.
- `android.widget.LinearLayout.LayoutParams` (weight, gravity, 6 constructors)
  and `android.widget.FrameLayout.LayoutParams` (gravity, 5 constructors);
  `android.widget.CompoundButton`; `AutoCompleteTextView`.
- `android.content.pm`: `PackageManager.getPackageInstaller()` now returns
  `PackageInstaller` and `getInstallSourceInfo` returns `InstallSourceInfo`
  (was `Object`); new `PackageInstaller` (+ `SessionParams`, `Session`),
  `IntentSender`, `InstallSourceInfo`, `FeatureInfo`, `SigningInfo`.
  `PackageInfo` gained `activities/receivers/services/providers/reqFeatures/
  installLocation/signingInfo/CREATOR`; `ApplicationInfo` gained
  `metaData/nativeLibraryDir/CREATOR`; `ResolveInfo` gained
  `specificIndex/filter/isDefault/match`; `Signature` gained
  `equals/hashCode/CREATOR`.
- `android.graphics`: new `Matrix` (translate/scale/rotate/mapPoints/mapRect/
  invert/isIdentity/getValues/setValues), `Point`, `PointF`, `PorterDuff`
  (+ `Mode`); `Icon`. New `PorterDuff.Mode` referenced by TextView tint APIs.
- Startup utilities: `android.os.Trace`, `android.os.StrictMode`
  (`ThreadPolicy`/`VmPolicy` + Builders), `android.os.HandlerThread`,
  `android.os.Process`, `android.view.ViewConfiguration`,
  `android.view.accessibility.AccessibilityManager` (+ state-change listener
  interfaces), `AccessibilityServiceInfo`, `AccessibilityNodeInfo`
  (CollectionInfo/CollectionItemInfo/AccessibilityAction),
  `android.util.Base64`, `android.view.VelocityTracker`,
  `android.widget.EdgeEffect`, `android.widget.OverScroller`.

## DeviceInfo APK rounds (`apkrun` on `C:\Users\rusel\.capy\work\di_test.apk`)

Each round: rebuild stub dex, `cargo run --quiet --bin apkrun -- ...`.
Round wall-times are ~200-240 s each (APK startup dominates).

| Round | Wall | Cleared by |
|-------|------|------------|
| 0 (before) | `String.split(String,int)[String` (VM gap; another agent landed it during phase 6) | — |
| 1 | runtime panic `dex.rs:15` reading stub `Build$VERSION` static values | see VM note below; stub workaround (non-final Build strings) |
| 2 | `Window.getCallback()Window$Callback` | Window callbacks + Activity.getWindow callback wiring |
| 3 | `IllegalArgumentException: Window callback may not be null` (thrown by APK) | Activity implements Window.Callback; getWindow() installs this |
| 4 | `Activity.getOnBackInvokedDispatcher()OnBackInvokedDispatcher` | Activity additions (Back dispatcher) + pre-emptive stubs (Trace, StrictMode, ViewConfiguration, AccessibilityManager, AccessibilityNodeInfo, Base64, VelocityTracker, EdgeEffect, OverScroller, HandlerThread, Process) |
| 5 | `uncaught exception Ljava/lang/NullPointerException;` (no message) | located with temporary `Log.i("P6", …)` breadcrumbs in DeviceInfo's `Context`/`PackageManager`. After `getPackageManager` the APK called `getActivityInfo(ComponentName, int)` which returned null. Fixed by returning non-null `ActivityInfo`/`ServiceInfo`/`ProviderInfo`/`ResolveInfo` from `getActivityInfo`/`getReceiverInfo`/`getServiceInfo`/`getProviderInfo`/`resolveActivity`/`resolveService`/`resolveContentProvider`, non-null `metaData` on `ApplicationInfo`, non-null `getInstallerPackageName`/`getNameForUid` (`""`), and `getMainExecutor()` returning an immediate `Executor` |
| 6 | `android.app.FragmentManager.findFragmentByTag(String)Fragment` | new `Fragment`, `FragmentTransaction`; `FragmentManager` gained `findFragmentByTag`/`findFragmentById`/`beginTransaction`/`isAdded` |
| 7 | `android.os.ext.SdkExtensions.getExtensionVersion(I)I` | new `android.os.ext.SdkExtensions` (returns 0); also `Build.VERSION.SDK` |
| 8 (current) | `java.lang.Thread.getStackTrace()[Ljava/lang/StackTraceElement;` | **VM gap, not a framework stub** — `src/vm.rs` handles only a subset of `Ljava/lang/Thread;->` keys; left for the VM owner |

The temporary `Log.i("P6", …)` breadcrumbs used to locate the message-less NPE
were removed again after the diagnosis; the final stub dex has no debug
logging. Next unblockers for the DeviceInfo APK:
`Ljava/lang/Thread;->getStackTrace()[Ljava/lang/StackTraceElement;` (a VM
native gap in `src/vm.rs`, same class as the earlier `String.split` wall), then
`Landroid/widget/TextView;->getText()Ljava/lang/CharSequence;` (blocked on the
stub keeping the `String` return the runtime's `text_of` and existing fixtures
need; would need either `text_of` to accept `CharSequence` or a second
accessor).

## VM / dex-parser notes (not framework stubs; for whoever owns `src/dex.rs`)

- `Dex::encoded_value` reads string/type indices with the sign-extending
  `read_int` helper. A `static final` String constant whose string-pool index
  is >= 128 therefore comes back negative and `Dex::string` indexes far out of
  bounds (panic `index out of bounds` in `rd_u32` at `dex.rs:15`, observed with
  `Landroid/os/Build$VERSION;`). Workaround in stubs: `Build` / `Build.VERSION`
  String constants are declared non-final so they are initialised in
  `<clinit>` instead of `static_values`. A proper fix is to read the index as
  unsigned (u32) and rebuild the stub dex as final if desired.
- `java.lang.StringBuilder` in the VM lacks `append(CharSequence)`,
  `append(float)` and `append(double)` overloads. Stub code avoids
  `StringBuilder.append(CharSequence)` (calls `.toString()`); `String.concat`
  of floats in fixtures triggers `append(F)`.
- `CharSequence.subSequence` and array `.clone()` are unresolved in the VM;
  `TextUtils` uses charAt loops instead and stubs copy arrays manually.
- `TextView.getText()` was briefly changed to `CharSequence` (the Android
  signature the APK wants) but that broke `inflater`, `android_layout`,
  `android_state`, `render`, `apkrun_cli`, `m3_apk`, `android_intent` and
  `AppSession::text_of` (all expect `getText()Ljava/lang/String;`), so it was
  reverted to `String`. `tests/fixtures/framework_expand3.dex` and
  `framework_expand6.dex` were rebuilt from unchanged sources afterwards.

## Fixture and test

`tests/java_src/framework_expand6/FrameworkExpand6.java` covers ColorStateList
(stateful lookup/withAlpha), TextUtils (isEmpty/join/split/substring/trim),
Log.isLoggable, Parcel no-ops, Build fields/VERSION_CODES, Configuration
fields, LinearLayout/FrameLayout LayoutParams, View measure/alpha/translation/
tags/content description/resources/animate, ViewPropertyAnimator, Context/
Resources/TypedArray/Theme, PackageManager/InstallSourceInfo/PackageInfo/
ApplicationInfo/Signature, Matrix, TypedValue, and TextView.

`tests/framework_expand6.rs` loads `STUB_DEX` + `tests/fixtures/framework_expand6.dex`
and asserts stdout equals the JVM run (`build/fx6_expected.txt`, 94 lines).
Build commands are in the header of `tests/framework_expand6.rs`.

## Verification

- `cargo test --no-fail-fast -j 1` (all test targets except `vm_cache`, which
  another agent is mid-edit on: it references a `Vm::cache_stats()` API not yet
  present in `src/vm.rs`): all 56 other test binaries pass, 0 failed, including
  `android`, `android_layout*`, `android_state`, `android_surface`,
  `framework_expand*` (incl. new `framework_expand6`), `showcase_apk`,
  `inflater*`, `render*`, `m3_apk`, `resources_m3` and `deviceinfo_smoke`.
- `-j 1` was needed because a parallel build exhausts the Windows paging file
  (`os error 1455`).
