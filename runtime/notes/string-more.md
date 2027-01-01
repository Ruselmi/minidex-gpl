# String / StringBuilder extra natives

Session: 2027-01-01. Added to `src/natives_java.rs`:

- `String.indexOf(int, int)` / `String.lastIndexOf(int, int)` with Java
  clamping of `fromIndex` (negative -> 0 for indexOf, -1 result for
  lastIndexOf), UTF-16 code-unit search, and supplementary code point matching.
- `String.valueOf(char[])` and `String.valueOf(char[], int, int)` (null arrays
  throw `NullPointerException`; out-of-range slices throw
  `StringIndexOutOfBoundsException`).
- `StringBuilder(int capacity)` constructor (negative capacity throws
  `NegativeArraySizeException`), `delete(int, int)` (end clamped to length),
  `setCharAt(int, char)`, `substring(int)`, `substring(int, int)`,
  `replace(int, int, String)` (end clamped, null replacement throws NPE), and
  `appendCodePoint(int)` (surrogate pair encoding for supplementary points,
  invalid code points throw `IllegalArgumentException`).

## Test

`tests/string_more.rs` runs `tests/fixtures/string_more.dex` (built from
`tests/java_src/string_more/StringMore.java` with javac --release 8 and d8
--min-api 37) and compares the full 84-line stdout against the captured JVM run
of the same class.

`cargo test --test string_more --test natives_java --test string_extra
--test natives_extra`: all 4 test binaries green.
