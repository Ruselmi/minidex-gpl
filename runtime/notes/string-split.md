# String.split and regex-lite

Session: 2027-01-01. Added to `src/natives_java.rs`:

- `String.split(String)` and `String.split(String, int)` natives, matching the
  JDK `Pattern.split` behavior: `limit > 0` caps the number of entries with the
  last entry holding the unsplit remainder; `limit == 0` drops trailing empty
  strings; `limit < 0` keeps them; a zero-width match at the start of the input
  does not emit a leading empty string; a null regex throws
  `NullPointerException`. No match returns `[original]`; `""` input returns
  `[""]`; an empty regex splits into per-character entries.
- A pragmatic backtracking regex subset in `natives_java.rs` (greedy/lazy
  quantifiers, leftmost-first match order):
  - literals; `.` (not a line terminator); `^` and `$` anchors (input
    boundaries only, not multiline)
  - character classes `[...]` / `[^...]` with ranges and escapes
  - `\d \D \w \W \s \S` (ASCII semantics, matching Java defaults),
    `\t \n \r \f`, `\uXXXX`, `\Q...\E`, backslash-escaped punctuation
  - groups `(...)` and `(?:...)`, alternation `|`
  - quantifiers `* + ? {n} {n,} {n,m}` with optional lazy `?`
  - word boundaries `\b` / `\B`
  - Unsupported (throw `PatternSyntaxException` or are treated literally):
    backreferences, lookaround, possessive quantifiers, inline flags.
    `java.util.regex.Pattern.compile` / `quote` are not implemented yet.
- Invalid patterns throw `java/util/regex/PatternSyntaxException`.

## Test

`tests/string_split.rs` runs `tests/fixtures/string_split.dex` (built from
`tests/java_src/string_split/StringSplit.java` with `javac --release 8` and
`d8 --min-api 37`) and compares all 47 lines of stdout against the captured JVM
run of the same class. Cases cover limit variants, trailing/consecutive empty
entries, empty regex and empty input, escaped dot / `$` / `?` / `|`,
character classes and ranges, `\d+` / `\s+`, brace and lazy quantifiers,
anchors, alternation, unicode literals, and null-regex NPEs.

`cargo test --test string_split --test natives_java --test natives_m3 --test string_more`
(all green; built in an isolated `CARGO_TARGET_DIR` because a concurrent agent
had the default target's `apkrun.exe` locked).
