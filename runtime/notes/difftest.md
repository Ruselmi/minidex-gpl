# Differential testing (minidex vs JVM)

## Harness

- Sources: `tests/java_src/difftest/<Case>.java` (one public class with `main`).
- Expected stdout (recorded on the JVM): `tests/java_src/difftest/<Case>.expected`.
- DEX fixture: `tests/fixtures/difftest_<case>.dex` (lowercased case name).
- Build/diff tool: `scripts/difftest.py`
  - `python scripts/difftest.py` — compile every case with `javac --release 8`,
    run on `java` to refresh `.expected`, jar + D8 (`--min-api 37`) to
    `tests/fixtures/difftest_*.dex`, then run each fixture on `dexrun` and diff.
  - `--build-only` / `--check-only` and case-name filtering are supported.
  - Loads `framework/android_stubs.dex` before each fixture so framework
    classes (collections, etc.) are available, same as the unit tests.
- Rust test: `tests/difftest.rs` runs each fixture through `Vm::run_main` and
  asserts stdout equals the recorded JVM output. Passing cases are plain tests;
  known divergences are kept as `#[ignore = "<reason>"]` probes.

### Passing cases (11)

| Case | Coverage |
| --- | --- |
| `Arith` | int/long arithmetic, overflow, div/rem signs, shifts, bit ops, compound assignment, casts |
| `FloatCase` | float/double arithmetic, NaN/Inf, casts, comparisons, Math.*, accumulation |
| `ArraysCase` | creation, sort/copyOf/fill/equals, arraycopy overlap, 2D/jagged, clone, foreach, bounds/NPE |
| `StringsCase` | String methods, StringBuilder append/insert/reverse/substring, concat, valueOf, split |
| `SwitchCase` | tableswitch, lookupswitch, fallthrough, char switch, string switch (incl. null NPE parity) |
| `LoopsCase` | for/while/do-while, labeled break/continue, nested loops, long loop, Pascal triangle |
| `ExceptionsCase` | custom/subclass exceptions, catch order, finally ordering, rethrow, built-in exceptions, cause |
| `InterfacesCase` | interface + default method dispatch, abstract base, instanceof, anonymous class, lambdas from default method |
| `LambdasCase` | lambdas, capture, java.util.function andThen/compose/negate/and/or, method ref, Runnable, curried |
| `CollectionsCase` | ArrayList, HashSet, HashMap, Comparator sort, Collections.sort, iterator, OOB |
| `StaticInitCase` | static field init order, static blocks, superclass init, lazy init, interface constants, instance init |

## Divergences found

Each probe below is compiled/recorded like the passing cases and left as an
ignored test in `tests/difftest.rs` (expect its `.expected` to be the JVM output).

### 1. Object-to-string conversion ignores `toString()` — VM (`src/vm.rs`)

`Vm::value_to_string` formats any non-String object as `[<descriptor>]`, and
`StringBuilder.append(Object)` / `PrintStream.println(Object)` call it directly
instead of dispatching `toString()`. Boxed values and user classes with a
`toString()` override both print the raw descriptor.

Probe: `BugBoxedToString`
```java
Object boxed = Integer.valueOf(7);
System.out.println(boxed);              // JVM: 7      VM: [Ljava/lang/Integer;]
System.out.println("x=" + boxed);       // JVM: x=7    VM: x=[Ljava/lang/Integer;]
```
Also failed for a user class overriding `toString()` (`Tag#7` vs
`[LBugBoxedToString$Tag;]`), so this is not just boxing. This is the single
highest-impact divergence found; it affected `CollectionsCase` and
`LambdasCase` before they were rewritten to unbox/pass primitives.

Classification: VM (`src/vm.rs` `value_to_string` /
`try_native_string_builder` `append(Object)`; `natives_java.rs`
`try_native_printstream` uses the same helper). Fix: resolve/virtual-dispatch
`toString()Ljava/lang/String;` on the argument class before falling back to the
`[descriptor]` placeholder.

### 2. Java double/float text formatting — VM (`src/vm.rs`)

`java_float_text` uses Rust's `{d}` formatting, so values that Java prints in
scientific notation (`>= 1e7` or `< 1e-3`) are printed in fixed notation.

Probe: `BugDoubleFormat`
```java
System.out.println(1.0e7);     // JVM: 1.0E7   VM: 10000000.0
System.out.println(0.0001);    // JVM: 1.0E-4  VM: 0.0001
System.out.println(1.23456789012345E20); // JVM: 1.23456789012345E20 VM: 123456789012345000000.0
```
`Double.toString(1.0e7)` and `1.0e7f` are also wrong, so the issue is in the
shared float-text native/helper, not only `println`.

Classification: VM/`natives_java.rs` shared formatting (`java_float_text`).

### 3. VM-generated exceptions have no detail message — VM (`src/vm.rs`)

`ArithmeticException`, `ArrayIndexOutOfBoundsException` and
`NullPointerException` thrown by the VM carry `null` message where the JVM
provides a message (message text is JVM-version-specific, but non-null/format
matters for parity).

Probe: `BugExceptionMessage`
```java
try { int z = 1 / 0; } catch (ArithmeticException e) {
    System.out.println("msg=" + e.getMessage()); // JVM: msg=/ by zero  VM: msg=null
}
```
Classification: VM (`throwable(...)` creation sites in `src/vm.rs` for
`div/rem`, array bounds, null deref). User-constructed exceptions with messages
match the JVM (`ExceptionsCase` passes).

### 4. `Class.getSimpleName()` keeps outer-class prefix — natives (`src/natives_java.rs`)

`class_simple_name_of` only strips the package, not the enclosing-class `$`
prefix; nested classes return `Outer$Inner` instead of `Inner`.

Probe: `BugSimpleName`
```java
static class Inner {}
System.out.println(new Inner().getClass().getSimpleName()); // JVM: Inner  VM: BugSimpleName$Inner
```
Classification: native (`src/natives_java.rs`); for local/anonymous classes the
JVM simple name is empty, which needs the same handling.

### 5. `LinkedHashMap` iteration order — framework stub

The stub's `LinkedHashMap` visits keys in hash-bucket order instead of
insertion order.

Probe: `BugLinkedHashOrder`
```java
Map<String,Integer> m = new LinkedHashMap<>();
m.put("b", 2); m.put("a", 1); m.put("c", 3);
// keys -> JVM: bac   VM: abc
```
Classification: framework stub (`framework/src/java/util/LinkedHashMap.java`).

### 6. `String(char[])` constructor unresolved — native/stub

Probe: `BugStringCharCtor`
```java
String s = new String(new char[]{'d','e','x'});
// VM: error: unresolved method: Ljava/lang/String;-><init>([C)V
```
Classification: missing native/VM implementation (`src/vm.rs`
`try_native_string` handles `()` and `(String)` constructors but not `([C)`),
`String.valueOf(char[])` exists and passes in `ArraysCase`/`StringsCase`.

### 7. `Double.isNaN` / `isInfinite` / `Float.isNaN` unresolved — natives

Probe: `BugDoubleIsNaN`
```java
double nan = 0.0 / 0.0;
System.out.println(Double.isNaN(nan));
// VM: error: unresolved method: Ljava/lang/Double;->isNaN(D)Z
```
Classification: missing natives in `src/natives_java.rs`. Workaround used in
`FloatCase` (`nan != nan`).

### 8. `Arrays.deepToString` unresolved — framework stub

Probe: `BugArrayDeepToString`
```java
System.out.println(Arrays.deepToString(new int[][]{{1,2},{3,4}}));
// VM: error: unresolved method: Ljava/util/Arrays;->deepToString([Ljava/lang/Object;)Ljava/lang/String;
```
Classification: framework stub (`framework/src/java/util/Arrays.java`). The
single-level `toString`/`sort`/`fill`/`copyOf`/`equals` paths pass in
`ArraysCase`.

## Other missing methods encountered while trimming probes

These were also unresolved when exercised directly (all missing natives/stubs,
no semantic mismatch):

- `java.lang.StringBuilder.setLength(I)V`
- `java.lang.StringBuilder.indexOf(Ljava/lang/String;)I`
- `java.lang.Double.compare(DD)I`, `java.lang.Float.compare(FF)I`
- `java.lang.Double.parseDouble(Ljava/lang/String;)D`,
  `java.lang.Float.parseFloat(Ljava/lang/String;)F`
- `java.lang.Double.doubleToLongBits(D)J`, `longBitsToDouble(J)D`
- `java.lang.Math.IEEEremainder(DD)D`

## Non-termination observation

`new int[2][100000000]` (an `OutOfMemoryError` on the JVM) did not produce an
error on the VM within 60s — `dexrun` stalled in allocation instead of
throwing `OutOfMemoryError`. Removed from `ArraysCase`; worth a separate
allocation-limit fix in `src/vm.rs`.

## Notes / follow-ups

- `Difftest` fixtures are regenerated only by `scripts/difftest.py`; the
  `.expected` files are committed alongside sources (no Java required to run
  `cargo test --test difftest`).
- Suggested next probes: enum switch, `String.format`, `Integer`/`Long` boundary
  `toString` (MIN_VALUE), `Arrays.asList`, `HashMap` resize/rehash order,
  `StringBuilder` capacity growth, interface `instanceof` with arrays.
