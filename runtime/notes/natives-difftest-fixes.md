# Natives/difftest fixes

Scope: `src/natives_java.rs` only (plus the parity fixture below). Fixes the
natives/java gaps listed in `notes/difftest.md`.

## Implemented in `src/natives_java.rs`

- `Class.getSimpleName()`: nested classes strip everything up to and including
  the last `$` (`Outer$Inner` -> `Inner`). Anonymous classes (`Outer$1`, or any
  pure-digit suffix after `$`) return `""`; local classes (`Outer$1Local`)
  return `Local`. Arrays keep their element simple name + `[]` (`int[]`,
  `String[]`, `Nested[]`).
- `String(char[])` and `String(char[], int, int)` constructors (key
  `Ljava/lang/String;-><init>([C)V` / `([CII)V`), with NPE on null array and
  `StringIndexOutOfBoundsException` on bad offset/count.
- Float/Double:
  - `Double.isNaN(D)Z`, `Double.isInfinite(D)Z`, `Float.isNaN(F)Z`,
    `Float.isInfinite(F)Z` (plus the instance `isNaN()Z`/`isInfinite()Z`).
  - `Double.compare(DD)I`, `Float.compare(FF)I` (total order; NaN greater than
    everything, `0.0 > -0.0`).
  - `Double.parseDouble` / `Float.parseFloat`: leading/trailing trim of chars
    `<= 0x20`, optional sign, type suffixes `f/F/d/D`, `NaN`, `Infinity`,
    decimal with optional fraction/exponent, hex floats (`0x1.8p3`),
    NPE on null, `NumberFormatException` on malformed input. `valueOf(String)`
    now also throws NPE on null to match the JVM.
  - `doubleToLongBits` / `doubleToRawLongBits` / `longBitsToDouble` /
    `floatToIntBits` / `floatToRawIntBits` / `intBitsToFloat` (canonical NaN
    for the non-raw conversions).
- `StringBuilder.setLength(I)V` (negative -> `StringIndexOutOfBoundsException`,
  truncates or pads with NUL), `StringBuilder.indexOf(String)I` and
  `indexOf(String, I)I` (null -> NPE, negative `fromIndex` clamps to 0, empty
  needle returns `min(fromIndex, length)`).
- `Arrays.deepToString([Ljava/lang/Object;)Ljava/lang/String;` in the native
  whitelist: nested arrays, primitive element arrays, strings, null elements
  (`Value::Int(0)` is the VM representation of null inside object arrays),
  non-array objects via `toString()` dispatch, cycle guard printing `[...]`,
  and `null` input returning `"null"` (JVM behaviour).
- `Math.IEEEremainder(DD)D` implemented as `x - rint(x / y) * y`.
- Java text formatting in `float_to_java_string` / `float_to_java_string_f32`
  now matches `Double.toString`/`Float.toString`: shortest round-trip digits
  with plain notation for `1e-3 <= |x| < 1e7` and `E` scientific notation
  otherwise (`1.0E7`, `1.0E-4`, `-0.0`), used by `String.valueOf(F/D)`,
  `Double.toString`, `Float.toString` and `StringBuilder.append(F/D)`.

## JVM-parity fixture

- Source: `tests/java_src/natives_difftest/NativesDifftestFixes.java`
- Recorded JVM stdout: `tests/java_src/natives_difftest/NativesDifftestFixes.expected`
- DEX fixture: `tests/fixtures/natives_difftest.dex` (built with
  `javac --release 8` + D8 `--min-api 37`)
- Rust test: `tests/natives_difftest_fixes.rs` — compares stdout byte-for-byte
  with the JVM recording.

Note: unlike the other fixtures this test runs **without** `android_stubs.dex`,
because the bundled framework stub `java.util.Arrays.deepToString` (`return
null`) is resolved before the native and shadows it. If the framework stub is
later changed to delegate (or removed), the fixture should be switched back to
load `STUB_DEX` as well.

## Verification

```
cargo test --test natives_difftest_fixes --test natives_java --test natives_extra --test natives_m3
cargo test --test difftest   # 12 passed, 8 ignored probes unchanged
```

All pass.

## Remaining (outside this scope)

- `tests/difftest.rs` ignored probes `bug_simple_name`, `bug_string_char_ctor`
  and `bug_double_is_nan` are now satisfied by these natives and can be
  un-ignored by the owner of that file. `bug_array_deep_to_string` still hits
  the framework stub; see above. `bug_double_format` only affects
  `println(double/float)` / `StringBuilder.append` paths in `src/vm.rs`
  (`java_float_text`), which this change does not touch.
- `notes/difftest.md` items 1-3 (toString dispatch, VM float text, exception
  detail messages), `LinkedHashMap` order, and the allocation-limit stall are
  all in `src/vm.rs` or `framework/`, outside this file's scope.
