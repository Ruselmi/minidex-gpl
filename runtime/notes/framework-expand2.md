# Framework expansion phase 2

Pure-Java additions to `framework/src/` for the remaining high-frequency types
from `notes/deviceinfo-retry.md`. No new native methods were added.
`framework/android_stubs.jar` and `framework/android_stubs.dex` were rebuilt
with the normal javac + D8 container flow.

## Added / changed

- `android.view.ViewGroup.LayoutParams` (nested): public `width`/`height`,
  `MATCH_PARENT = -1`, `FILL_PARENT = -1`, `WRAP_CONTENT = -2`, `(int, int)`
  and copy constructors. Also added `ViewGroup.MarginLayoutParams` with the four
  margins and `setMargins`.
- `android.view.View`: `setLayoutParams(ViewGroup.LayoutParams)` and
  `getLayoutParams()`. `ViewGroup` now also has `addView(View, LayoutParams)`.
- `android.view.Gravity`: common gravity constants plus `getAbsoluteGravity`.
- `android.content.res.TypedArray`: simple `int[]`/`String[]` backing with
  public constructors, `length`, `hasValue`, `getString`, typed `getInt` /
  `getBoolean` / `getDimension*` / `getResourceId` (with default overloads),
  `recycle` and `isRecycled`.
- `android.content.res.Configuration`: orientation/density/screen-size fields,
  orientation constants, copy constructor, `setTo` / `updateFrom`.
- `android.os.BaseBundle`: typed key/value map now holds `String`, boxed
  primitives, `String[]` and arbitrary objects; `get`, `put`, typed
  getters/setters with defaults, `containsKey`, `size`, `isEmpty`, `remove`,
  `clear`, copy constructor. `android.os.Bundle` now extends `BaseBundle` and
  keeps its existing API through inheritance.
- `android.os.Environment`: `getExternalStorageDirectory()` (a `File` rooted at
  `/storage/emulated/0`), `getExternalStorageState()` (`"mounted"`),
  `getExternalStoragePublicDirectory`, data/download-cache directories,
  emulation/removable predicates, media state constants.
- `android.text.Editable`: simple mutable text holder backed by a `String`
  with `length`, `charAt`, append (`String`/`char`/`int`), `clear`, `delete`,
  `insert`, `replace`, `toString`.
- `android.widget.AdapterView`: minimal `ViewGroup` subclass with
  `OnItemClickListener` / `OnItemLongClickListener` / `OnItemSelectedListener`,
  selection state, `getCount`, `setAdapter`, `performItemClick` and
  `performLongClick`.
- `android.graphics.Bitmap`: `createBitmap` overloads, `width`/`height`/
  `getWidth`/`getHeight`, nested `Config` constants (plain class, not an enum),
  `getConfig`, `isMutable`, `recycle`/`isRecycled`, `getPixel`/`setPixel` over
  an `int[]`.
- `android.content.SharedPreferences` interface plus `SharedPreferencesImpl`
  in-memory implementation with a transactional `Editor` (`put*`, `remove`,
  `clear`, `commit`/`apply`) and change-listener notification.
- `android.content.Context`: `getSharedPreferences(name, mode)` returning a
  cached in-memory implementation per name, plus mode constants.
- `java.io.File`: pure-Java subset (`getName`, `getPath`, `getAbsolutePath`,
  `getParent`, `getParentFile`, `exists() = false`, `isDirectory() = false`,
  `isFile() = false`, `mkdirs() = false`, `length() = 0`, `toString`,
  `equals`/`hashCode`, `compareTo`). All filesystem probes return false/0.
- `java.nio.Buffer` and `java.nio.ByteBuffer`: minimal `allocate`, `wrap`,
  byte/int/short/long get/put (positional and relative), position/limit/
  capacity/mark, `remaining`, `hasRemaining`, `flip`, `clear`, `rewind`,
  `array`, `arrayOffset`, `hasArray`, `duplicate`, `slice`. Big-endian layout.

## Fixture and test

`tests/java_src/framework_expand2/FrameworkExpand2.java` exercises every type
above. `tests/framework_expand2.rs` loads `STUB_DEX` +
`tests/fixtures/framework_expand2.dex` and asserts the VM stdout matches the
JVM run of the same fixture:

```
javac --release 8 -encoding UTF-8 -cp framework/android_stubs.jar \
  -d build/fx2_classes tests/java_src/framework_expand2/FrameworkExpand2.java
java -cp "build/fx2_classes;framework/android_stubs.jar" FrameworkExpand2
jar cf build/fx2.jar -C build/fx2_classes .
java -Dcom.android.tools.r8.dexContainerExperiment=true \
  -cp "C:\Users\rusel\.capy\work\build-tools\android-37.0\lib\d8.jar" \
  com.android.tools.r8.D8 --min-api 37 --output build/fx2_dex build/fx2.jar
cp build/fx2_dex/classes.dex tests/fixtures/framework_expand2.dex
```

## VM caveats found while writing the stubs

- `StringBuilder.delete(II)` is not implemented by the VM native shim, so
  `Editable` is backed by immutable `String` concatenation/substrings instead.
- The VM stores instance fields by the field reference's declaring class plus
  name/type. Accessing an inherited field via a subclass field reference
  (`ByteBuffer.position` vs `Buffer.position`) creates a different key, so
  `ByteBuffer` declares its own position/limit/capacity fields and overrides
  all `Buffer` methods it uses. `ByteBuffer` methods that the JDK declares with
  return type `java.nio.Buffer` (`position(int)`, `limit(int)`, `flip`,
  `clear`, `rewind`, `mark`, `reset`) use that exact return descriptor.
- `javac` compiles `java.*` stub sources against the platform API for method
  resolution in fixtures, so stub descriptors for `java.nio.ByteBuffer` must
  match JDK 8 signatures (in particular the `Buffer` return types above).
- On the JVM run of the fixture, `java.io.File` is the JDK class, not the stub;
  tests avoid absolute-path/`mkdirs` side effects and compare only
  platform-independent `File` results.

## Verification

- `cargo test --test framework_expand2` — 1 passed
- `cargo test --test android --test android_layout --test android_layout_interact --test framework_expand --test javautil` — all passed
- `cargo test --no-fail-fast` — all test binaries green (only the 4 known
  `unicode.rs` ignored VM bugs).
