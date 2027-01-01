# java.util.regex Pattern / Matcher (regex-lite)

Session: 2027-01-01. Extended the regex-lite engine in `src/natives_java.rs`
(previously only used by `String.split`) into a shared native regex module and
added `java.util.regex` and `String` regex natives.

## Engine changes

- The parser now records capture groups (`(...)`; `(?:...)` remains
  non-capturing), producing `RxNode::Group(index, node)`.
- Matching threads capture slots through the backtracking continuations, with
  snapshots/restores on alternation failure so captures stay consistent across
  backtracking.
- `RxCompiled { root, groups, flags }` plus `RxFlags` for the common Java flags:
  `UNIX_LINES` (0x01), `CASE_INSENSITIVE` (0x02), `COMMENTS` (0x04),
  `MULTILINE` (0x08), `LITERAL` (0x10), `DOTALL` (0x20), `UNICODE_CASE` (0x40).
  `^`/`$` honor multiline line boundaries, `.` honors DOTALL, literals and
  classes honor case-insensitivity, LITERAL quotes the whole pattern, and
  COMMENTS strips unescaped whitespace/`#` comments outside classes.
- Compiled patterns are stored in synthetic objects as the source string,
  flags, and group count; `Pattern` and `Matcher` objects are created directly
  with `Object { class: "Ljava/util/regex/..." }`, so they work even when no
  stub class exists in the dex.

## Natives

- `Pattern.compile(String)`, `compile(String,int)`, `quote(String)`,
  `matcher(CharSequence)`, `matches(String,CharSequence)`, `pattern()`,
  `split(CharSequence)`, `split(CharSequence,int)`.
- `Matcher.matches()`, `find()`, `find(int)`, `group()`, `group(int)`,
  `start()`, `start(int)`, `end()`, `end(int)`, `groupCount()`, `reset()`,
  `reset(CharSequence)`. `find()` searches sequentially and advances past
  zero-width matches; group 0 is the whole match. `start`/`end` return UTF-16
  offsets; `group` on an unmatched group returns null.
- `String.matches(String)`, `replaceAll(String,String)`,
  `replaceFirst(String,String)` with Java `$n` group references and `\`
  escaping in the replacement (invalid group number raises
  IndexOutOfBoundsException, matching the JDK).
- Invalid patterns raise `java/util/regex/PatternSyntaxException` (with a
  detail message); null arguments raise `NullPointerException`; unmatched
  `group()`/`start()`/`end()` raise `IllegalStateException`; out-of-range
  group indexes raise `IndexOutOfBoundsException`.

## Test

`tests/regex_lite.rs` runs `tests/fixtures/regex_lite.dex` (built from
`tests/java_src/regex_lite/RegexLite.java` with `javac --release 8` and
`d8 --min-api 37`) and compares its full output against the captured JVM run of
the same class. Coverage: compile/pattern/matches, full-match and sequential
find with spans, capture groups (matched, unmatched, non-capturing, alternation
numbering), group/start/end, reset and reset(CharSequence), flags
(CASE_INSENSITIVE, DOTALL, MULTILINE, LITERAL, COMMENTS, combinations),
Pattern.quote, Pattern.split with limits, String.matches, replaceAll /
replaceFirst including group references and zero-width patterns, and
PatternSyntaxException / NullPointerException / IllegalStateException /
IndexOutOfBoundsException cases.

`cargo test --test regex_lite --test string_split --test natives_java`
(all green).
