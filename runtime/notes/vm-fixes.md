# VM correctness fixes (vm.rs)

Fixes the verified bugs from `notes/review-m2.md` (H1, M2, M4, M5, M3-related),
`notes/unicode-bugs.md` (#1, #2) and `notes/array-bugs.md` related array/exception
semantics. All changes are in `src/vm.rs`; fixture and tests live in
`tests/java_src/vmfix/VmFix.java`, `tests/fixtures/vmfix.dex`, and `tests/vm_correctness.rs`.

## 1. Class initialization on static field access (`sget*`/`sput*`)

`0x60..=0x6d` now resolves the class that actually declares the referenced static
field (walking the superclass chain via the new `resolve_static_field` helper), calls
`init_class` on that owner before any read or write, and falls back to the field
type's default (`default_for_type`) instead of a hard-coded `Int(0)`. The
`Ljava/lang/System;->out` special case is preserved.

`init_class` now initializes the superclass first (skipping `java/lang/Object` and
cycles via the existing `initialized` recursion guard), before populating the
subclass's static initial values and running its `<clinit>`. The class is removed
from `initialized` again if superclass init or `<clinit>` fails. Static values are
still installed before `<clinit>` runs, so self-referential static initializers work.

`java_super` was completed so exception catch handlers resolve the real hierarchy:
`ArrayIndexOutOfBoundsException`/`StringIndexOutOfBoundsException` ->
`IndexOutOfBoundsException` -> `RuntimeException`, `NumberFormatException` ->
`IllegalArgumentException`, `IllegalStateException`/`ArrayStoreException` ->
`RuntimeException`, `Error` -> `Throwable`.

## 2. Unset instance fields

`iget*` (`0x52..=0x5f`) now resolves the field's declared type from the field id in
the current dex and returns `default_for_type` (`Null` for `L`/`[`, `Long 0`,
`Float 0.0`, `Double 0.0`, `Int 0` otherwise) for fields never written. `iget`/
`iput` on a null (`Value::Null` or D8's `Int(0)` null) receiver throws
`NullPointerException`. `move-result-object` fallback is `Null`.

## 3. `System.arraycopy`

Validates null source/destination (throws `NullPointerException`) and negative or
out-of-range positions/lengths (throws `ArrayIndexOutOfBoundsException`) before
touching the backing vectors; overlapping copies still work through the temporary
copy. No unchecked Rust slice indexing remains.

## 4. String natives

- `String.equals(Object)` returns `false` for `null` and for any non-`String`
  receiver/argument (it previously coerced them to `""`), and compares only real
  `Ljava/lang/String;` objects.
- `indexOf(String)`, `indexOf(String,int)`, `lastIndexOf(String)` and
  `lastIndexOf(String,int)` are implemented over UTF-16 code units with Java
  clamping/empty-needle semantics; a null String argument throws
  `NullPointerException`.
- `String.substring` still uses `from_utf16_lossy`; slicing through the middle of a
  surrogate pair cannot preserve a lone surrogate because `Object.string` is a Rust
  `String` (UTF-8). Left as a known limitation.

## 5. Null receivers and catchable array errors

- Instance invocation with a null receiver (`Value::Null`, `Int(0)` or missing)
  now raises a catchable `NullPointerException` in `invoke_dispatch` instead of
  falling into the native/interpreter path with an integer 0.
- `aget`/`aput`/`array-length` throw `NullPointerException` on a null array and
  `ArrayIndexOutOfBoundsException` for negative or out-of-range indices instead of
  returning uncatchable `Fault::Err`. Signed indices are checked before casting.
- `throw` of a null reference (`Value::Null` or `Int(0)`, which D8 emits for
  constant-folded `throw null`, e.g. `nullArray.length`) now raises
  `NullPointerException` instead of an uncaught non-object exception.

## Tests

`tests/java_src/vmfix/VmFix.java` covers static/static-final/`<clinit>` ordering
(including superclass first), instance field defaults for every type, arraycopy
copy/overlap/bounds/null cases, String equals null/non-String and UTF-16 indexOf/
lastIndexOf after an emoji, null receivers, null arrays and out-of-bounds array
accesses. `tests/vm_correctness.rs` compares the VM output against the JVM output
for the same class files, plus focused per-bug assertions.

Rebuild fixture:

```
javac --release 8 -encoding UTF-8 -d classes tests/java_src/vmfix/VmFix.java
jar cf vmfix.jar -C classes .
java -Dcom.android.tools.r8.dexContainerExperiment=true -cp <d8.jar> com.android.tools.r8.D8 \
  --min-api 37 --output dex vmfix.jar   # copy dex/classes.dex to tests/fixtures/vmfix.dex
```

Verified: `cargo test --lib --test features --test hello --test opcodes_extra
--test natives_java --test vm_correctness --test android --test android_edge` passes,
and the four previously ignored `tests/unicode.rs` tests pass with `-- --ignored`.
Full `cargo test` only fails `tests/arrays.rs::rectangular_multidim_array_new_instance`
(fixture outside these files; `java.lang.reflect.Array.newInstance` native missing).
