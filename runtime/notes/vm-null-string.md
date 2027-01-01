# Null references in VM string conversions

`Vm` represents a null reference as either `Value::Null` or `Value::Int(0)`.
Several `src/vm.rs` object-to-string paths passed object arguments straight to
`object_to_string` without the `is_null_ref` check, so `Int(0)` rendered as the
real integer text `"0"` instead of `"null"`. `object_to_string` itself is left
unchanged because primitive `int` arguments (e.g. `println(int)`) are also
represented as `Value::Int`, and a real `0` must still print `"0"`.

## Fixed paths in `src/vm.rs`

- `String.valueOf(Ljava/lang/Object;)Ljava/lang/String;` (`try_native_string`):
  null reference (`Null` or `Int(0)`) now returns `"null"`.
- `String.concat(Ljava/lang/String;)Ljava/lang/String;`: a null argument appends
  `"null"` (lenient in this VM; the real JDK throws `NullPointerException` for
  `"a".concat(null)`, so the JVM fixture exercises concatenation through `+`
  instead).
- String concatenation via `invoke_custom` (`StringConcatFactory.makeConcat` /
  `makeConcatWithConstants`): argument descriptors are taken from the call
  site proto, and reference-typed arguments go through the new
  `concat_arg_text` helper so null references render as `"null"` while a
  primitive `int 0` still renders as `"0"`.
- `StringBuilder.append(Ljava/lang/String;)` and `append(Ljava/lang/Object;)`
  (`try_native_string_builder`): null references append `"null"`. The
  framework `StringBuffer` stub delegates to `StringBuilder`, so it inherits
  the fix.
- `PrintStream.print/println(Object)` and `(String)`
  (`try_native_printstream`): reference-typed arguments that are null
  references print `"null"`, while `println(int)`/`println(long)` keep
  printing `0`.

## Already correct (audited, not changed)

- `String.valueOf([C)` / `String.valueOf([CII)` in `src/natives_java.rs`:
  null char arrays throw `NullPointerException`, matching the JVM.
- `String.format("%s", ...)` / `PrintStream.printf` in `src/natives_java.rs`
  (`format_value_text`): already maps `Value::Int(0)` to `"null"` and boxes
  real integer `0` as an `Integer` object, which formats as `"0"`.
- `StringBuilder.append(CharSequence)` in `src/natives_java.rs`: already checks
  both `Value::Null` and `Value::Int(0)`.

## Fixture

- Source: `tests/java_src/vm_null_string/NullString.java`
- JVM-recorded output: `tests/java_src/vm_null_string/NullString.expected`
- DEX: `tests/fixtures/vm_null_string.dex`
- Test: `tests/vm_null_string.rs`

Covers `String.valueOf` for `Object`/`String`/`Integer`/`int`/`char[]`
(including the null `char[]` NPE), `+` concatenation, `String.format %s`,
`StringBuilder`/`StringBuffer` `append(Object)`/`append(String)`/`append(int)`,
and `PrintStream.println`/`print` for null references versus integer `0`.
