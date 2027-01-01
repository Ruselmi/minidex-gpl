# Framework expansion phase 7 — DeviceInfo startup deep run + Intent/Uri/Drawable batch

Date: 2027-01-01. Pure-Java additions under `framework/src/**` and additive
signature-only changes to existing stubs; no runtime (`src/*.rs`) edits.
`framework/android_stubs.jar` + `framework/android_stubs.dex` rebuilt with the
javac + D8 container flow (`~/.capy/work/di_chase/build_stubs.sh`, same steps
as `framework/README.md`; stub dex is now ~394 KB).

## DeviceInfo APK rounds (`apkrun` on `C:\Users\rusel\.capy\work\di_test.apk`)

| Round | Wall | Cleared by |
|-------|------|------------|
| 1 | `Ljava/lang/Thread;->getStackTrace()[Ljava/lang/StackTraceElement;` | VM native gap; the VM owner landed it in `src/vm.rs` while this phase ran (no stub change needed) |
| 2 | `NullPointerException: Parameter specified as non-null is null: method androidx.activity.m.onCreate, parameter invoker` | Root cause: `Landroidx/activity/j;->a(Landroid/app/Activity;)` returns `Activity.getOnBackInvokedDispatcher()`, which was `null`; the Kotlin call site then ran `Intrinsics.checkNotNullParameter(dispatcher, "invoker")` and threw. `Activity.getOnBackInvokedDispatcher()` now lazily caches a new `android.window.OnBackInvokedDispatcherImpl` (no-op register/unregister). |
| 3 (current) | `Ljava/util/HashMap;->values()Ljava/util/Collection;` | **VM native gap** (`src/natives_java.rs`), not a framework stub. Note: this run took ~730 s (vs ~200 s in phase 6), so the APK now gets much further past startup. Left for the VM owner. |

Note: round 2's first build attempt failed on another agent's in-flight
`src/natives_java.rs` / `src/vm.rs` edits (E0308 in `string_subsequence`,
match-arm type mismatch); the rebuild after those landed was clean.

Cumulative M3 coverage after this phase (temp run of `scripts/coverage_m3.py`,
report not committed to `notes/m3-coverage.md`): missing framework classes
784 -> 640, missing framework methods 4649 -> 3423.

## Stub additions (phase 7)

Driven by the per-class "missing methods on already-stubbed classes" slice of
the coverage report:

- `android.content.Intent` (was 2 methods): full pure-Java Intent — all
  constructors (`()`, `(String)`, `(String,Uri)`, `(Context,Class)`,
  `(String,Uri,Context,Class)`, copy), action/category/data/type/component/
  package/identifier/flags accessors, typed `putExtra`/`get*Extra` overloads
  (primitives, String, CharSequence, arrays, Bundle, Parcelable,
  Serializable, ArrayList variants via `put*ArrayListExtra`),
  `hasExtra`/`removeExtra`/`getExtras`/`putExtras`/`replaceExtras`,
  `resolveActivity`, `filterEquals`/`filterHashCode`, `clone`/`cloneFilter`,
  `createChooser`, `makeMainActivity`, `normalizeMimeType`, `toString`, plus
  ACTION_*/CATEGORY_*/EXTRA_*/FLAG_* constants (String constants are declared
  non-final to dodge the `Dex::encoded_value` sign-extension issue documented
  in phase 6).
- `android.net.Uri`: `buildUpon()`, nested `Uri.Builder` (scheme/authority/
  opaque/path/appendPath/query/appendQueryParameter/fragment/build), static
  `encode`/`decode`.
- `android.graphics.drawable.Drawable`: `Callback`, `ConstantState`,
  `setCallback`/`getCallback`, `invalidateSelf`/`scheduleSelf`/`unscheduleSelf`,
  `draw(Canvas)`, `setState`/`getState`/`isStateful`, `setLevel`/`getLevel`,
  `getPadding(Rect)`, `setColorFilter` overloads/`getColorFilter`/
  `clearColorFilter`, `setXfermode`, `getOpacity`/`setOpacity`,
  `getChangingConfigurations`/`getConstantState`, `copyBounds`, `setDither`/
  `setFilterBitmap`/`setAutoMirrored`/`setHotspot`, `getCurrent`,
  `applyTheme`/`canApplyTheme`, layout-direction hooks.
  New `ColorDrawable` (`getColor`/`setColor(int|ColorStateList)`/`isStateful`).
- `android.view.ViewGroup`: `addView(View,int)` / `addView(View,int,LP)` /
  `addView(View,int,int)`, `updateViewLayout`, `removeView(View)`/
  `removeViewAt`/`removeViewInLayout`/`removeViews`/`removeAllViews(`
  `InLayout)`, `removeAllViewsInLayout`, `indexOfChild`, `bringChildToFront`,
  `getFocusedChild`, clip-to-padding/children, descendant focusability,
  `OnHierarchyChangeListener`, `getOverlay()` returning new
  `android.view.ViewGroupOverlay`, static `getChildMeasureSpec`,
  `measureChild`/`measureChildWithMargins`/`measureChildren`,
  `offsetDescendantRectToMyCoords`, `onMeasure`/`onLayout`/
  `onAttachedToWindow`/`onDetachedFromWindow`/`onSaveInstanceState`/
  `onRestoreInstanceState`, `onInterceptTouchEvent`, `checkLayoutParams`/
  `generateLayoutParams`/`generateDefaultLayoutParams`, and
  `LayoutParams(Context, AttributeSet)` + `MarginLayoutParams(Context,
  AttributeSet)` constructors.
- `android.widget.ImageView`: nested `ScaleType` enum +
  `setScaleType(ScaleType)` overload (the existing `setScaleType(int)` and
  `getScaleType()I` are kept: `framework_expand3` depends on them),
  `setImageDrawable`/`getDrawable`, `setImageURI`, `setColorFilter`/`clear`
  `ColorFilter`, `setImageMatrix`/`getImageMatrix`, `setImageAlpha`/
  `getImageAlpha`, `setCropToPadding`, `setImageLevel`/`setImageState`,
  `(Context, AttributeSet[,int])` constructors, `getAdjustViewBounds`.
- `android.view.Display`: `getSize`/`getRealSize`/`getCurrentSizeRange`/
  `getRectSize`/`getMetrics`/`getRealMetrics`, `getName`, `getRefreshRate`,
  `getState`, `isValid`.
- `android.view.WindowManager`: interface now declares `getDefaultDisplay()`
  (it was only on `WindowManagerImpl`, so calls through the interface type
  were unresolved).
- `android.os.Handler`: `Callback` interface, `(Callback)` and
  `(Looper, Callback)` constructors, `removeMessages(int[,Object])`,
  `removeCallbacksAndMessages(Object,boolean)`, `sendMessageAtFrontOfQueue`,
  `postAtTime(Runnable,Object,long)`, `postDelayed(Runnable,Object,long)`,
  `hasMessages(int,Object)`, `getMessageName`.
- `android.widget.Toast`: `makeText(Context, CharSequence, int)` overload.
- `android.content.SharedPreferences` + `SharedPreferencesImpl`:
  `getStringSet(String, Set)` and `Editor.putStringSet(String, Set)`.
- `android.graphics`: new `ColorFilter`, `PathEffect`, `Shader`, `Xfermode`;
  `Paint` gained `setColorFilter` overloads/`getColorFilter`,
  `setPathEffect`/`setShader`/`setXfermode` (+ getters), `ascent`/`descent`,
  `FontMetrics`/`FontMetricsInt` (+ `getFontMetrics*`), `getFontSpacing`,
  `setLetterSpacing`/`getLetterSpacing`, `setSubpixelText`/`setLinearText`,
  `setShadowLayer`/`clearShadowLayer`, `setHinting`,
  `getTextRunAdvances`.
- `android.view.MotionEvent`: `findPointerIndex`, history size/accessors,
  touch/tool major/minor, orientation, tool type, button state/action button,
  `getEventTimeNanos`, per-pointer raw X/Y.

## Intentionally unchanged

- `TextView.getText()` still returns `String` (runtime `AppSession::text_of`
  and existing fixtures require `()Ljava/lang/String;`).
- `TextView.setHint`/`setAllCaps` remain absent; `tests/inflater_attrs.rs` is
  green as-is (4/4), so no inflater regression came from this phase's changes.
- `Drawable.setVisible(ZZ)` kept its `void` return for the same reason.

## Fixture and test

`tests/java_src/framework_expand7/FrameworkExpand7.java` exercises Intent
(extras/flags/categories/component), Uri.Builder + encode/decode, Drawable
state/level/padding/callback, ColorDrawable, ViewGroup child ops +
getChildMeasureSpec, ImageView ScaleType/drawable, Handler callback
constructor, Toast CharSequence overload, Display size queries,
SharedPreferences string set, Paint metrics/filters, MotionEvent pointer
lookup. `tests/framework_expand7.rs` runs `STUB_DEX` +
`tests/fixtures/framework_expand7.dex` and asserts stdout matches the JVM run
(`build/fx7_expected.txt`, 56 lines). Build commands are in the test header;
the fixture dex was rebuilt from `tests/fixtures/framework_expand7.dex`
sources with D8 after the stub rebuild.

## Verification

- `cargo test --no-fail-fast -j 1`: 66 test binaries green, 0 failed
  (includes `framework_expand7`, `inflater_attrs` 4/4, `framework_expand3`,
  `framework_expand6`, `deviceinfo_smoke`, `m3_apk`, `render*`).
- `apkrun` reached `Ljava/util/HashMap;->values()Ljava/util/Collection;`
  (VM gap) after the round-3 launch; re-run it once the VM owner lands that
  native.
