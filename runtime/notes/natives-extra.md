# Extra Java library natives

Implemented in `src/natives_java.rs`, exercised by
`tests/java_src/natives_extra/NativesExtra.java` ->
`tests/fixtures/natives_extra.dex` and `tests/natives_extra.rs` (expected
output captured from OpenJDK 17).

## Formatter

- `String.format(String, Object[])` and
  `String.format(Locale, String, Object[])` (locale ignored).
- `PrintStream.printf(String, Object[])` and
  `PrintStream.printf(Locale, String, Object[])`: formatted text is written
  through the VM's existing `PrintStream.print(String)` native and the
  receiver is returned.
- Conversions: `%s`/`%S`, `%d`, `%f`, `%e`/`%E`, `%x`/`%X`, `%o`, `%c`/`%C`,
  `%b`/`%B`, `%%`, `%n`; flags `-`, `0`, `+`, space; width and precision
  (e.g. `%05d`, `%-5s`, `%.2f`).
- Boxed `Integer`/`Long`/`Float`/`Double`/`Boolean`/`Character` arguments are
  unboxed for formatting. The VM represents a null slot in an `Object[]` as
  `Int(0)`, so a bare `Int(0)` argument renders as `null`.

## Wrappers

- `Integer`: `toBinaryString`, `toOctalString`, `toString(int, radix)`
  (invalid radix falls back to 10), `max`, `min`, `compare`, `bitCount`,
  `decode` (sign, `0x`/`0X`/`#` hex, leading-zero octal; NFE on bad input).
- `Boolean`: `parseBoolean`, `toString(boolean)`, `valueOf(String)`,
  `valueOf(boolean)`, `booleanValue`, `toString()`.
- `Character`: `toUpperCase(C)`, `toLowerCase(C)`, `toString(C)`,
  `valueOf(C)`, `charValue()`.
- `Float`/`Double`: `valueOf` and `floatValue`/`doubleValue` (needed for
  autoboxing through the formatter).

## Math

- `round(double)` (long, Java's `floor(x + 0.5)` semantics including negative
  halves), `round(float)` (int), `floor(double)`, `ceil(double)`,
  `atan2(double, double)`, `pow(double, double)`.

## Fixture rebuild

```
javac --release 8 -encoding UTF-8 -d build/ne/classes tests/java_src/natives_extra/NativesExtra.java
java -cp build/ne/classes NativesExtra
(cd build/ne/classes && jar cf ../fixture.jar .)
java -Dcom.android.tools.r8.dexContainerExperiment=true \
  -cp "C:\Users\rusel\.capy\work\build-tools\android-37.0\lib\d8.jar" \
  com.android.tools.r8.D8 --min-api 37 --output build/ne build/ne/fixture.jar
cp build/ne/classes.dex tests/fixtures/natives_extra.dex
```
