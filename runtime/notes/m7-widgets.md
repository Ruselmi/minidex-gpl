# M7 widgets + assets/drawables framework expansion

Date: 2027-01-02. Pure-Java stubs under `runtime/framework/src/**`, rebuilt
`runtime/framework/android_stubs.jar` and `android_stubs.dex` (javac 17
`--release 8`, D8 `--min-api 37` with the container experiment flag). No
`Cargo.toml`, `lib.rs`, or workflow edits.

## Widgets

- `android.widget.CompoundButton` — checked state + `OnCheckedChangeListener`
  (fires only on change), `toggle()`, `performClick()` toggles when the click
  listener did not itself change checked state; added `(Context)` /
  `(Context, int)` / `(Context, AttributeSet)` constructors.
- `android.widget.CheckBox` — tracks checked state, listener, `performClick()`
  toggles (with the same no-double-toggle guard so existing apps that manually
  flip state in an `OnClickListener` still work), `toggle()`.
- `android.widget.Switch` (new implementation, was an empty gen stub) — extends
  `CompoundButton`; `textOn`/`textOff` (defaults `"ON"`/`"OFF"`), checked state
  keeps `TextView` text in sync, `showText`, padding/resource/tint setters,
  click toggles checked state.
- `android.widget.ToggleButton` — extends `CompoundButton`; `setTextOn` /
  `setTextOff`, `getTextOn` / `getTextOff`, checked state updates the label,
  click toggles.
- `android.widget.RadioButton` — extends `CompoundButton`; `toggle()` is a
  no-op, `setChecked(true)` notifies its parent `RadioGroup`, `performClick()`
  checks the button.
- `android.widget.RadioGroup` (new) — extends `LinearLayout`; tracks
  `checkedId`, `check(id)`, `clearCheck()`, `getCheckedRadioButtonId()`,
  `OnCheckedChangeListener`, auto-registers `RadioButton` children on
  `addView` (a pre-checked child claims the group), unchecks siblings.
- `android.widget.SeekBar` — extends `ProgressBar`; keeps progress/max, clamps
  progress to `[min, max]`, overrides `setProgress` to notify
  `OnSeekBarChangeListener.onProgressChanged(seekBar, progress, false)`,
  exposes `onStartTrackingTouch` / `onStopTrackingTouch`, thumb/offset/key
  increment state.
- `android.widget.RatingBar` — extends `ProgressBar`; `rating`, `numStars`
  (default 5), `stepSize` (default 0.5), `isIndicator`, `setRating` clamps and
  notifies `OnRatingBarChangeListener`.
- `android.widget.Spinner` — extends `AdapterView`; `setAdapter(SpinnerAdapter)`
  selects the first item, `setSelection(int[, boolean])` fires
  `OnItemSelectedListener`, `getSelectedItem` / `getSelectedItemId` read through
  the adapter, prompt and dropdown state getters/setters.
- `android.widget.SpinnerAdapter` — now an interface extending `Adapter` with a
  default `getDropDownView`; `ListAdapter` extends it so `ArrayAdapter` and
  other list adapters work with `Spinner`.
- `android.widget.GridLayout` — extends `ViewGroup`; column/row counts,
  orientation, alignment mode, default margins, order-preserved flags,
  `Spec` helper and `LayoutParams` (rowSpec/columnSpec).
- `android.widget.AdapterView` / `ListView` / `ArrayAdapter` kept their
  existing minimal adapter and item-click behavior (`performItemClick`).

## Assets, drawables, text

- `android.content.res.AssetManager` — `list`/`getLocales` return empty arrays,
  `open` returns an empty stream, `openFd` returns an `AssetFileDescriptor`,
  `AssetInputStream` minimal stream.
- `android.content.res.AssetFileDescriptor` — constructors over
  `ParcelFileDescriptor`/`FileDescriptor`, length/start offset state,
  `getFileDescriptor`, `getParcelFileDescriptor`, `createInputStream` (from an
  explicit FD), `close`.
- `android.content.Context.getAssets()` — caches one `AssetManager` per
  context; `Context.getDrawable` returns a `ColorDrawable`.
- `android.content.res.Resources.getDrawable` / `getDrawable(id, theme)` /
  `getDrawableForDensity` and `Resources.Theme.getDrawable` return a
  `ColorDrawable` instead of `null`.
- `android.graphics.drawable.StateListDrawable` — ordered state list,
  `addState`, last-matching `setState` selection, `getCurrent`,
  `selectDrawable`, `getStateDrawable`/`getStateSet`, alpha/color-filter
  forwarding.
- `android.graphics.drawable.GradientDrawable` — shape constants
  (`RECTANGLE`/`OVAL`/`LINE`/`RING`), `Orientation` enum, color/colors,
  corner radius/radii, stroke width/color, gradient type/radius, intrinsic size.
- `android.graphics.drawable.AnimatedStateListDrawable` — extends
  `StateListDrawable`, adds transition no-op.
- `android.graphics.BitmapFactory` — `Options` fields (`inJustDecodeBounds`,
  `inSampleSize`, `inPreferredConfig`, `inBitmap`, density fields, out fields)
  and `decode*` entry points returning `null` safely.
- `android.graphics.PixelFormat` — opacity/format constants used by drawables.
- `android.text.Editable` — implements `Spannable`/`CharSequence`, real
  insert/replace/delete/append, span storage (`setSpan`, `removeSpan`,
  `getSpanStart`/`End`/`Flags`, `getSpans`, `nextSpanTransition`),
  `Factory.newEditable`.
- `android.text.SpannableString` and `SpannableStringBuilder` — span-aware
  implementations backed by `Editable` with chainable builders.

## Build

From `runtime/framework`:

```
find src -name '*.java' > sources.txt
javac --release 8 -d out_stubs @sources.txt
jar cf android_stubs.jar -C out_stubs .
java -Dcom.android.tools.r8.dexContainerExperiment=true \
  -cp "C:/Users/rusel/.capy/work/build-tools/android-37.0/lib/d8.jar" \
  com.android.tools.r8.D8 --min-api 37 --output . android_stubs.jar
mv classes.dex android_stubs.dex
```

(`sources.txt` is removed after the build; `out_stubs/` remains as the javac
output directory.)

## Verification

`cargo test --test android --test m4_services --test m7_corpus -j 1` — all
green: android 1/1, m4_services 5/5, m7_corpus 5/5 (including
`settings_fixture_toggles_preferences_and_logs`).

A standalone JVM smoke test against `out_stubs` exercised Switch text/click,
ToggleButton, RadioGroup check/uncheck, SeekBar listener, RatingBar, Spinner
selection via ArrayAdapter, GridLayout, StateListDrawable state selection,
GradientDrawable setters, Editable spans/replace, SpannableStringBuilder, and
AssetManager (`SMOKE OK`).
