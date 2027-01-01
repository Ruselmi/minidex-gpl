# BaseBundle typed APIs and Android surface stubs

Session: 2027-01-01. Scope: additive `framework/src/**`, rebuilt
`framework/android_stubs.{jar,dex}`, new fixture `tests/android_surface.rs`
(`tests/java_src/android_surface/AndroidSurface.java`,
`tests/fixtures/android_surface.dex`).

## What changed

### `android.os.BaseBundle` (rewritten on `HashMap<String, Object>`)

The array-backed store was replaced with the existing pure-Java `HashMap` and
typed casts. Public API now covers:

- `put`/`get`/`containsKey`/`remove`/`clear`/`size`/`isEmpty`/`keySet`
  (`keySet` returns a fresh `HashSet<String>` copy) and `putAll(BaseBundle)`
- `putBundle`/`getBundle`, `putParcelable`/`getParcelable` (generic),
  `putParcelableArray`/`getParcelableArray`,
  `putParcelableArrayList`/`getParcelableArrayList` (generic `ArrayList<T>`)
- `putSerializable`/`getSerializable` (generic `T extends Serializable`)
- `putString`/`getString`, `putCharSequence`/`getCharSequence`
- `putInt`/`getInt`, `putLong`/`getLong`, `putFloat`/`getFloat`,
  `putDouble`/`getDouble`, `putBoolean`/`getBoolean`,
  `putByte`/`getByte`, `putShort`/`getShort`, `putChar`/`getChar`
- `putStringArray`/`getStringArray`, `putIntArray`/`getIntArray`,
  `putBooleanArray`/`getBooleanArray`,
  `putStringArrayList`/`getStringArrayList`,
  `putIntegerArrayList`/`getIntegerArrayList`

Notes:

- `byte`/`short`/`char` values are stored boxed as `Integer` and narrowed on
  read, because the VM has no `Byte`/`Short` wrapper natives.
- `getByte(String, byte)` returns primitive `byte` rather than the AOSP
  `Byte` return, for the same reason. The one-arg `getByte` matches AOSP.
- Added `java/io/Serializable.java` (empty marker interface) so
  `putSerializable`/`getSerializable` compile and resolve in the VM.

### New platform stubs (all pure Java, no native methods)

- `android.util.SparseArray<E>` (sorted `put`, `append`, `get` with default,
  `remove`/`delete`/`removeAt`, `size`, `keyAt`, `valueAt`, `setValueAt`,
  `indexOfKey`, `indexOfValue`, `clear`, `toString`)
- `android.util.SparseIntArray`, `android.util.SparseBooleanArray` (same shape)
- `android.util.Pair`
- `android.graphics.Paint` (color/alpha/flags/text size/scale/antialias/
  style/align/cap/join/typeface/stroke, `measureText`, `getTextBounds`)
- `android.graphics.Canvas` (constructor from `Bitmap`; no-op draw/save/
  restore/clip/translate/scale/rotate methods)
- `android.graphics.Path` (minimal move/line/quad/cubic/close/rects/circle)
- `android.graphics.RectF`
- `android.view.MotionEvent` (action/axis constants, `obtain` overloads,
  action masking/index, x/y per pointer, raw coords, pointer count/id,
  pressure/size/source/flags)
- `android.view.View`: added `MeasureSpec`, padding/rect getters, no-op
  layout/background helpers, `post`/`postDelayed`, `getWindowToken`
  (`ViewGroup.MarginLayoutParams`, `setPadding`, `setLayoutParams` already
  existed)
- `android.animation.ValueAnimator` (`ofInt`/`ofFloat`/`ofArgb`,
  `setDuration`, `setStartDelay`, `setInterpolator`, `addUpdateListener`,
  `start`, `cancel`, `end`, `getAnimatedValue`, `getAnimatedFraction`,
  `isStarted`/`isRunning`, repeat mode/count) — instant-completion semantics:
  `start()` jumps to the final value and notifies listeners once
- `android.animation.TimeInterpolator` plus
  `android.view.animation.{Linear,Accelerate,Decelerate,AccelerateDecelerate}Interpolator`
- `android.net.Uri` (`parse`, `fromParts`, `withAppendedPath`, scheme/
  authority/host/port/path/query/fragment, `getQueryParameter` with percent
  decoding, `getLastPathSegment`, `getPathSegments`, `toString`, `equals`)
- `android.database.Cursor` (constants and the common getters/navigation
  methods), `android.database.CursorIndexOutOfBoundsException`
- `android.content.ContentResolver`, `android.content.ContentValues`
- `android.view.inputmethod.InputMethodManager` and `android.os.IBinder`
  marker interface
- `android.widget.Toolbar` minimal (title/subtitle/colors/icon/logo)
- `android.content.Context`: service-name constants, `getSystemService`
  (null base), `getContentResolver`; `Activity.getSystemService` now returns
  an `InputMethodManager` for `Context.INPUT_METHOD_SERVICE`

## VM constraints discovered while building the fixture

- `String.indexOf(int, int)` is not resolved; use `indexOf(String, int)`.
- `StringBuilder(int capacity)` is not resolved; use the no-arg constructor.
- `System.out.println((String) null)` prints `0`, not `null`; fixtures should
  print an `== null` boolean instead.
- `Byte`/`Short`/`Number` wrapper methods are unavailable (see BaseBundle notes).
- Enum `.toString()` via `println` prints an array descriptor
  (`[L...$Style;`); compare constants with `==` in fixtures.
- Printing a field inherited from a superclass through a subclass-typed
  reference printed `0`; casting to the declaring type fixed it. Keep this in
  mind for future fixtures.

## Test

`tests/android_surface.rs` runs `AndroidSurface` on the VM and compares the
entire stdout against the captured JVM run of the same classes against
`framework/android_stubs.jar` (84 lines covering every API above).

Full `cargo test --no-fail-fast -j 1` result: 44 test binaries green,
121 passed, 0 failed, 0 ignored. (A parallel `cargo test` run hit transient
`ld returned 5` linker failures across unrelated test binaries; rerunning
with `-j 1` compiled and linked everything cleanly.)
