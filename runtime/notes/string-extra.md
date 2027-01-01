# Extra String / Math / Character natives

Implemented in `src/natives_java.rs::try_native` (the arms after the existing
Integer/Long/Float/Double/Math/Character/String ones), exercised by
`tests/java_src/string_extra/StringExtra.java` ->
`tests/fixtures/string_extra.dex` and `tests/string_extra.rs` (expected output
captured from the JDK that produced the fixture; every value in the fixture is
charset-independent so it matches any JVM).

## String

- `contains(CharSequence)Z` — UTF-16 substring search; empty needle is `true`.
- `replace(CharSequence, CharSequence)String` — literal (non-regex), left to
  right, non-overlapping; an empty target inserts the replacement at the front,
  between every char, and at the end (`"abc".replace("", "-")` -> `"-a-b-c-"`).
  `replaceAll` (regex) is intentionally not provided.
- `compareTo(String)I` / `compareToIgnoreCase(String)I` — first differing
  UTF-16 unit difference, else the length difference. Ignore-case folds each
  unit through `toUpperCase` then `toLowerCase` (BMP only).
- `equalsIgnoreCase(String)Z` — same length and every unit equal after folding.
- `regionMatches(ILjava/lang/String;II)Z` and
  `regionMatches(ZILjava/lang/String;II)Z` — negative offsets/length or
  out-of-range spans return `false`.
- `codePointAt(I)I` — surrogate pair is combined to one code point; a bad index
  throws `StringIndexOutOfBoundsException`.
- `codePointCount(II)I` — counts code points in a UTF-16 subrange.
- `toCharArray()[C` — allocates a `[C` object whose elements are the string's
  UTF-16 units (`Value::Int`, unsigned).
- `getBytes()[B` — allocates a `[B` object of UTF-8 bytes, each stored as a
  sign-extended byte (`Value::Int(b as i8 as i32)`), matching how
  `fill-array-data` fills `[B`.
- `getBytes(String)[B` — `UTF-8`/`utf8` encodes UTF-8, any other charset maps
  non-ASCII chars to `?`.
- `startsWith(String, I)Z` — offset past the end or negative returns `false`.
- `join(CharSequence, CharSequence[])String` — joins with the delimiter; a
  `null` element renders as `"null"`. The VM stores a null reference inside an
  `Object[]` as `Value::Int(0)`, so both `Null` and `Int(0)` map to `"null"`.

## Math

- Integer/long: `floorMod(II)` / `floorMod(JJ)` and `floorDiv(II)` /
  `floorDiv(JJ)` (Java floor semantics, `MIN / -1` saturates like Java, divide
  by zero throws `ArithmeticException`).
- Double/float: `signum(D)` / `signum(F)` (NaN -> NaN, `-0.0` keeps its sign),
  `exp`, `log`, `log10`, `sin`, `cos`, `tan`, `asin`, `acos`, `atan`, `cbrt`,
  `sinh`, `cosh`, `tanh`, `hypot(DD)`, `toRadians`, `toDegrees`,
  `copySign(DD)` / `copySign(FF)`, `rint(D)` (round half to even, sign of zero
  preserved), `min`/`max` for `(DD)` and `(FF)` (NaN propagates, `-0.0 < 0.0`
  as in Java), `random()` (splitmix64 seeded from the clock, always `[0, 1)`).

## Character

- `getNumericValue(C)I` — Unicode decimal digit value, `a`..`z`/`A`..`Z` map to
  10..35, otherwise `-1`.
- `isWhitespace(C)Z` — Java's set: `\t`..`\r`, `0x1C`..`0x1F`, space and the
  Unicode space separators except the no-break ones (`0x00A0`, `0x2007`,
  `0x202F`), plus `0x2028`/`0x2029`.
- `isSpaceChar(C)Z` — Unicode `Zs`/`Zl`/`Zp` (includes the no-break spaces,
  excludes `\t`).
- `isUpperCase(C)Z` / `isLowerCase(C)Z` (derived Rust properties),
  `isLetterOrDigit(C)Z`, `isAlphabetic(I)Z`.

## Fixture rebuild

```
javac --release 8 -encoding UTF-8 -d build/se/classes tests/java_src/string_extra/StringExtra.java
java -cp build/se/classes StringExtra > build/se/expected.txt
(cd build/se/classes && jar cf ../fixture.jar .)
java -Dcom.android.tools.r8.dexContainerExperiment=true \
  -cp "C:\Users\rusel\.capy\work\build-tools\android-37.0\lib\d8.jar" \
  com.android.tools.r8.D8 --min-api 37 --output build/se build/se/fixture.jar
cp build/se/classes.dex tests/fixtures/string_extra.dex
```

The expected text in `tests/string_extra.rs` is `build/se/expected.txt` (no
CRLF). Note the fixture uses explicit `getBytes("UTF-8")` for non-ASCII text
and the no-arg `getBytes()` only on ASCII, so it does not depend on the JVM's
default charset (a JDK 8 on Windows defaults to cp1252; the runtime always
uses UTF-8).
