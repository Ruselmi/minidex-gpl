# Boxed wrapper and Comparable natives

Date: 2027-01-01. Runtime-only work (`src/natives_java.rs`, tests, fixture),
closing the `deviceinfo-phase8.md` gaps for boxed primitives. `src/vm.rs`
untouched.

## What changed (`src/natives_java.rs`)

Instance methods on wrappers are dispatched by the VM's receiver-class walk
(`invoke_dispatch` tries `c -> name+proto` for `c` = receiver class and its
superclasses before `decl_key`), so every method below is a match arm on the
wrapper descriptor. `Comparable.compareTo(Ljava/lang/Object;)I` calls
(invoke-interface through `java.lang.Comparable`) land on the concrete
`Integer`/`Long`/`Boolean`/`Float`/`Double`/`String` arm.

- `Integer`: `valueOf(String)`, `valueOf(String,int)`, `toString()`,
  `equals(Object)`, `hashCode()`, `compareTo(Integer)`/`compareTo(Object)`.
- `Long`: `parseLong(String,int)`, `valueOf(String)`, `valueOf(String,int)`,
  `toString()`, `equals(Object)`, `hashCode()` (`(int)(v ^ (v >>> 32))`),
  `compareTo(Long)`/`compareTo(Object)`.
- `Boolean`: `equals(Object)`, `hashCode()` (1231/1237),
  `compareTo(Boolean)`/`compareTo(Object)`; `toString()` now reads through
  the generic unbox helper.
- `Float` / `Double`: `valueOf(String)` (trim, `f`/`d` suffix, `NaN`,
  `Infinity`), `toString()`, static `toString(F)`/`toString(D)`,
  `equals(Object)` (bitwise `floatToIntBits`/`doubleToLongBits`, so NaN equals
  NaN and +0.0 differs from -0.0), `hashCode()` (Java bit formulas),
  `compareTo` (numeric, then signed bits so NaN sorts high and +0.0 > -0.0).
- `Number`: `intValue()`, `longValue()`, `floatValue()`, `doubleValue()` for
  any boxed numeric receiver (`Integer`/`Long`/`Float`/`Double`), so calls
  typed as `Number` or inherited methods (`Integer.longValue()`, etc.) resolve.
- `String`: `compareTo(Object)` (the `Comparable` bridge signature) alongside
  the existing `compareTo(String)`.
- Arrays: `Object.toString()`, `hashCode()`, `equals(Object)` for receivers
  whose class is an array descriptor (`[I`, `[Ljava/lang/String;`, ...).
  `toString()` is `<getClass().getName()>@<hex identity hash>` with `/`
  replaced by `.` in element types (`[I@1b6d3586`,
  `[Ljava.lang.String;@...`), matching `hashCode()` so
  `toString().equals("[I@" + Integer.toHexString(hashCode()))` holds.
  Previously the receiver walk had no super for array classes and calls
  failed as unresolved.

Helpers added: `box_i32`/`box_i64`/`box_f32`/`box_f64` (unbox through the
`value` field), `compare_i32`/`compare_f32`/`compare_f64`, `f32_bits`/`f64_bits`
(canonical NaN bits), `is_wrapper_arg`/`require_wrapper_arg` (throws
`NullPointerException` for null and `ClassCastException` for wrong wrapper
class on `compareTo`), `parse_java_f32`/`parse_java_f64`,
`array_class_name`, `try_array_native`.

## Out of scope / remaining

- `getClass().getName()` on boxed/array objects still prints the raw descriptor
  (vm.rs, not our files).
- No `Byte`/`Short`/`Character` equality/hash/compare arms; `Character` only
  has the existing static helpers and `valueOf`/`charValue`.
- `Float.toString` uses the same shortest-decimal formatting helper as the
  existing `println` path (no Java `E` exponent style), good for ordinary
  magnitudes only.

## Fixture and test

`tests/java_src/boxed/BoxedNatives.java` prints: Integer/Long `toString`
(via `valueOf(int)`, `valueOf(String)`, `valueOf(String,int)`),
`Long.parseLong` via `valueOf(String,int)`, `hashCode`, `equals` (including
cross-type `"42"`), `compareTo` both directly and through `Comparable`
variables (plus Boolean, Float, Double and two `String` cases), `valueOf`
parse failure (`nfe`), `Number`-typed `intValue/longValue/floatValue/doubleValue`
plus inherited ones, NaN/-0.0 edge cases, and array `toString`/`hashCode`/
`equals` parity. 106 output lines, all compared to the JVM run.

Build:

```
javac --release 8 -encoding UTF-8 -d build/boxed_classes tests/java_src/boxed/BoxedNatives.java
java -cp build/boxed_classes BoxedNatives            # expected.txt
jar cf build/boxed.jar -C build/boxed_classes .
java -Dcom.android.tools.r8.dexContainerExperiment=true \
  -cp "C:\Users\rusel\.capy\work\build-tools\android-37.0\lib\d8.jar" \
  com.android.tools.r8.D8 --min-api 37 --output build/boxed_dex build/boxed.jar
cp build/boxed_dex/classes.dex tests/fixtures/boxed.dex
```

`tests/boxed_natives.rs` runs `tests/fixtures/boxed.dex` (`LBoxedNatives;`)
and asserts the exact JVM output.

## Verification

- `cargo test --test boxed_natives --test natives_java --test natives_extra --test natives_m3`
  green (1/1/1/1 passed).
