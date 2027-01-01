# Framework expansion: atomics, Set/HashSet, org.json, Android stubs

Pure-Java additions to `framework/src/` targeted at the missing platform
classes from `notes/deviceinfo-retry.md`. No new native methods; `android_stubs.jar`
and `android_stubs.dex` were rebuilt with the normal javac + D8 container flow.

## Added / changed

- `java.util.concurrent.atomic.AtomicReference<V>`: `get`, `set`, `lazySet`,
  `getAndSet`, `compareAndSet`, `weakCompareAndSet`, `toString`
- `java.util.concurrent.atomic.AtomicInteger`: `get`, `set`, `lazySet`,
  `getAndSet`, `compareAndSet`, `weakCompareAndSet`, `getAndIncrement`,
  `incrementAndGet`, `getAndDecrement`, `decrementAndGet`, `addAndGet`,
  `getAndAdd`, `toString`
- `java.util.concurrent.atomic.AtomicBoolean`: `get`, `set`, `lazySet`,
  `getAndSet`, `compareAndSet`, `weakCompareAndSet`, `toString`
- `java.util.Set` interface
- `java.util.HashSet<E>`, backed by `HashMap` with a shared `PRESENT` marker
  (constructors, `add`/`remove`/`contains`/`containsAll`/`size`/`isEmpty`/
  `clear`/`iterator`/`toArray`/`addAll`/`toString`)
- `java.util.Map.Entry<K,V>` (`getKey`, `getValue`, `setValue`) and
  `Map.putAll`, `Map.keySet`, `Map.entrySet`
- `java.util.HashMap`: inner entry nodes now implement `Map.Entry`,
  `keySet()` and `entrySet()` return live `Set` views (read/remove/clear backed
  by the map; mutation throws `UnsupportedOperationException`), existing
  `keyIterator()` kept as-is
- `org.json.JSONException`, `org.json.JSONObject` (`put` for
  String/int/long/boolean/Object, `get`, `getString`, `getInt`, `getBoolean`,
  `optString`/`optInt`/`optBoolean`, `has`, `isNull`, `remove`, `length`,
  `keys`, insertion-ordered `toString`), `org.json.JSONArray` (`put`,
  `get`/`getString`/`getInt`/`getBoolean`/`getJSONObject`, `optJSONObject`,
  `length`, `toString`)
- `android.os.Bundle`: now stores `Object` values so `putInt`/`getInt`,
  `putLong`/`getLong`, `putBoolean`/`getBoolean`, `putStringArray`/
  `getStringArray` (plus default-value overloads), `remove`, `clear`, `isEmpty`,
  copy constructor; existing `putString`/`getString`/`containsKey`/`size` kept
- `android.graphics.Rect`: public `left`/`top`/`right`/`bottom`, constructors,
  `set`, `setEmpty`, `isEmpty`, `width`, `height`, `centerX`, `centerY`,
  `contains`, `offset`, `inset`, `equals`, `hashCode`, `toString`
- `android.graphics.drawable.Drawable` stub: bounds, intrinsic size (-1),
  alpha, visibility, `mutate`
- `android.os.Parcel` stub: `obtain`/`recycle`, positioning, typed
  write/read no-ops returning defaults, `marshall`/`unmarshall`/`appendFrom`

## Fixture and test

`tests/java_src/framework_expand/FrameworkExpand.java` exercises all of the
above. `tests/framework_expand.rs` loads `STUB_DEX` + `tests/fixtures/framework_expand.dex`
and asserts the VM stdout matches the JVM run of the same fixture (compiled
against `framework/android_stubs.jar`, so `org.json` and `android.*` come from
the stubs on both sides):

```
javac --release 8 -encoding UTF-8 -cp framework/android_stubs.jar \
  -d build/fx_classes tests/java_src/framework_expand/FrameworkExpand.java
java -cp "build/fx_classes;framework/android_stubs.jar" FrameworkExpand
jar cf build/fx.jar -C build/fx_classes .
java -Dcom.android.tools.r8.dexContainerExperiment=true \
  -cp "C:\Users\rusel\.capy\work\build-tools\android-37.0\lib\d8.jar" \
  com.android.tools.r8.D8 --min-api 37 --output build/fx_dex build/fx.jar
cp build/fx_dex/classes.dex tests/fixtures/framework_expand.dex
```

## Stub rebuild

From `runtime/framework`:

```
rm -rf out_stubs && mkdir out_stubs
find src -name '*.java' -print0 | xargs -0 javac --release 8 -encoding UTF-8 -d out_stubs
jar cf android_stubs.jar -C out_stubs .
java -Dcom.android.tools.r8.dexContainerExperiment=true \
  -cp "C:\Users\rusel\.capy\work\build-tools\android-37.0\lib\d8.jar" \
  com.android.tools.r8.D8 --min-api 37 --output . android_stubs.jar
mv classes.dex android_stubs.dex
```

## VM caveats found while writing the stubs

- `instanceof` only walks the superclass chain (`Vm::is_assignable` ->
  `super_of`), not interfaces. `HashMap`'s entry-set view therefore tests
  `instanceof HashMap.Entry` rather than `instanceof Map.Entry`. Interface
  method dispatch itself works.
- `String.valueOf(Object)` / `StringBuilder.append(Object)` use
  `value_to_string`, which returns `[L<class>;` for objects without a `string`
  field instead of calling `toString()`. The stubs avoid relying on it for
  nested non-String values (`JSONObject.valueToString` calls `.toString()`
  explicitly for `JSONObject`/`JSONArray`), and the fixture prints boxed
  integers via `intValue()`.

## Verification

- `cargo test --test framework_expand` — 1 passed
- `cargo test --test android --test android_layout --test inflater --test render --test javautil` — all passed
- Full `cargo test` run recorded in the task report.
