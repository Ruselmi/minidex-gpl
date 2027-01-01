# Java native gaps: StringBuilder, CharSequence, Object.clone

Added to `src/natives_java.rs`:

- `StringBuilder.append(CharSequence)` — appends the receiver text, `"null"` for null.
- `StringBuilder.append(C)`, `append(F)`, `append(D)` — char/float/double with Java `Float`/`Double` text formatting.
- `String.subSequence(II)`, `StringBuilder.subSequence(II)`, and `CharSequence.subSequence(II)` —
  return a new `String` for `[start, end)` and throw `StringIndexOutOfBoundsException` on bad bounds.
  Interface dispatch falls back to the receiver-class key and then the declaration key, so both
  String and StringBuilder receivers work via `invoke-interface`.
- `Object.clone()` (and any `*->clone()Ljava/lang/Object;` key, including array descriptors) —
  returns a shallow copy with the same class, array contents, string, and fields; monitor owner is
  cleared. Arrays are already treated as `Cloneable`/`Serializable` by the VM's assignability rules.

Fixture `tests/java_src/natives_gaps/NativesGaps.java` -> `tests/fixtures/natives_gaps.dex`,
tested in `tests/natives_gaps.rs` against JVM output: CharSequence/String/char/float/double append,
`subSequence` through `CharSequence`/`String`/`StringBuilder` including bounds errors, null append,
special float/double text, and array clone (int[], String[], Object[], char[]) plus a Cloneable
class using `super.clone()`.

Verified: `cargo test --test natives_gaps --test natives_java --test natives_extra --test string_extra --test string_more`.
