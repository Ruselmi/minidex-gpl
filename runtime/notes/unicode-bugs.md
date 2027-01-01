# String / unicode bugs found by tests/unicode.rs

Found while running `tests/fixtures/unicode.dex` (source: `tests/java_src/unicode/Unicode.java`)
on the VM and comparing each line with the same program on a JVM (JDK 17).
The affected assertions are marked `#[ignore]` in `tests/unicode.rs`.

## 1. `String.indexOf(String)` returns a code-point index, not a UTF-16 index

- Location: `src/vm.rs`, `try_native_string`, arm `Ljava/lang/String;->indexOf(Ljava/lang/String;)I` (~line 1861).
- Current code:
  ```rust
  let i = s.find(&p).map(|b| s[..b].chars().count() as i32).unwrap_or(-1);
  ```
  `chars().count()` counts Unicode scalars, so a surrogate pair counts as 1 while Java counts
  it as 2 UTF-16 code units.
- Fixture: `mixed = "a😀bé!"`.
  - `mixed.indexOf("b")`: JVM returns `3`, VM returns `2`.
  - `mixed.indexOf("é")`: JVM returns `4`, VM returns `3`.
- Fix: count UTF-16 units of the prefix, e.g.
  `s[..b].encode_utf16().count() as i32`, or search over `s.encode_utf16()`.
- Ignored tests: `index_of_utf16_offsets_after_emoji` (covers both cases).

## 2. `String.equals(Object)` treats `null` as the empty string

- Location: `src/vm.rs`, `try_native_string`, arm `Ljava/lang/String;->equals(Ljava/lang/Object;)Z` (~line 1821).
- Current code maps any non-String argument (including `Value::Null`) to `String::new()`, so
  `"".equals(null)` returns `true`. Java requires `false`, and the same path also makes
  `"".equals(nonStringObject)` return `true`.
- Fixture: `"".equals(null)`: JVM returns `false`, VM returns `true`.
- Fix: return `false` immediately when the argument is not `Value::Object` carrying a `string`
  (or is `Value::Null`).
- Ignored test: `equals_null_on_empty_string`.

## 3. `const-wide` decodes 64-bit literals incorrectly (affects `String.valueOf(long)` and `StringBuilder.append(long)`)

- Location: `src/vm.rs`, opcode `0x18` (`const-wide`) handler (~line 983).
- Current code combines the four 16-bit code units as:
  ```rust
  let lo = unit!(1) as u64 | (unit!(2) as u64) << 32;
  let hi = unit!(3) as u64 | (unit!(4) as u64) << 32;
  frame.regs[a] = Value::Long((lo | hi << 32) as i64);
  ```
  Each pair should be `unit!(n) | (unit!(n+1) << 16)`, then `lo | (hi << 32)`.
- Fixture:
  - `String.valueOf(9000000000L)`: JVM `9000000000`, VM `26882200312320`.
  - `String.valueOf(-9876543210L)`: JVM `-9876543210`, VM `281470681803030`.
  - `StringBuilder.append(long)` produces the same wrong digits.
- This is an interpreter bug rather than a String bug: any 64-bit constant loaded with
  `const-wide` is affected.
- Ignored tests: `string_value_of_long` and `string_builder_append_long`.

Note: `String.substring` slices with `String::from_utf16_lossy`, so an index that lands inside a
surrogate pair replaces the lone surrogate with U+FFFD instead of preserving it; the fixture
avoids split-surrogate substrings and this was not added as an ignored test.
