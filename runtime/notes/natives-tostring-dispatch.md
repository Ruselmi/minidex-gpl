# Native object-to-String conversions honour `toString()`

Scope: `src/natives_java.rs` (plus the parity fixture below). The VM gained
`Vm::object_to_string` (`src/vm.rs`), which virtual-dispatches
`toString()Ljava/lang/String;` on the runtime class and falls back to
`Object.toString()` formatting; the remaining object-to-String conversions in
the natives now go through it instead of `Vm::value_text` (which only unwraps
String objects and otherwise prints `[<descriptor>]`).

## Converted (`src/natives_java.rs`)

- `String.format` / `PrintStream.printf` `%s`/`%S` arguments
  (`format_value_text`): non-wrapper objects are passed to `object_to_string`
  unchanged. Boxed wrappers are still unboxed first, so `%s` of
  `Integer`/`Long`/`Float`/`Double`/`Boolean`/`Character` and of `String`
  formats exactly as before; the unboxing is now limited to the eight wrapper
  descriptors, so a user object with a `value` field is no longer unboxed and
  its `toString()` is used. `Int(0)` (VM-encoded null reference) still prints
  `null`.
- `String.join(CharSequence, CharSequence[])`: delimiter and elements go
  through `object_to_string` (JVM `StringJoiner` uses `delimiter.toString()` and
  `append(CharSequence)`); null elements stay `null`. The element array is
  cloned before dispatching so a `toString()` that mutates the element cannot
  hit a live `RefCell` borrow.
- `StringBuilder.append(CharSequence)` (native fallback path): object arguments
  use `object_to_string`; null stays `null`; CharSequence objects that carry
  string content (String/StringBuilder) return it unchanged.
- `Pattern.matches(String, CharSequence)` input, the `Matcher` input
  (`matcher_input_text`, now `&mut Vm`), and `Pattern.split(CharSequence,...)`
  input: `object_to_string`. In the fixture the custom `CharSequence.toString()`
  equals its char content so JVM charAt-based and toString-based conversion
  agree.
- `java_value_text` (used by `Arrays.deepToString`) is now just
  `vm.object_to_string(v)`; it previously tried `call_method(toString)` itself
  and fell back to `value_text` (descriptor text).

## Left on `value_text`

Sites whose Java parameter is already a `String` (no object conversion in the
API), so a String receiver/argument produces identical text either way:
`String.matches(String)`, `StringBuilder.replace(int,int,String)`,
`Pattern.compile(String)`, `Pattern.quote(String)`, `Pattern.matches` pattern
argument, `String.replaceFirst/replaceAll` pattern and replacement, and
`string_split`/`arg_text` receivers. `CharSequence.subSequence` keeps the
`value_text` fallback for a non-String receiver (the receiver's own method is
what Java would call, not `toString`).

## Fixture

- Source: `tests/java_src/natives_tostring/NativesToString.java`
- JVM-recorded output: `tests/java_src/natives_tostring/NativesToString.expected`
- DEX: `tests/fixtures/natives_tostring.dex`
- Test: `tests/natives_tostring_dispatch.rs`

Covers a user class overriding `toString()` (with an `int value` field, so the
`%s` wrapper-unboxing path is exercised) through `String.format("%s",
%.3s)`, `String.valueOf`, `StringBuilder.append(Object)` and
`append(CharSequence)`, `String.join` with a custom `CharSequence` and a null
element, `Pattern.matches` with a `CharSequence` input, and String/boxed
`format`/`join`/`valueOf`/`append` parity.

## Observation outside this scope

`String.valueOf((Object) null)` returns `"0"` in the VM (JVM: `"null"`):
`try_native_string` in `src/vm.rs` passes the raw argument, which is `Int(0)`
for a null reference, straight to `object_to_string` without the
`Int(0)`-as-null check that `format_value_text` has. Lines exercising that
were left out of the fixture since `src/vm.rs` is not in this change's scope.
