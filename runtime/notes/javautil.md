# java.util stub subset

Pure-Java collections added to the bundled framework (`framework/src/java/util/`),
compiled into `android_stubs.jar` / `android_stubs.dex` with the normal stub
rebuild. No native methods were added.

## Included

- `Collection`, `List`, `Iterator`, `Map` interfaces
- `ArrayList`: `Object[]` backing array with doubling growth; `size`,
  `isEmpty`, `add`, `add(index)`, `addAll`, `get`, `set`, `remove(int)`,
  `remove(Object)`, `clear`, `contains`, `indexOf`, `toArray`, `iterator`
- `LinkedList`: doubly-linked nodes; same `List` surface plus `iterator`
- `HashMap`: power-of-two bucket array with chained `Entry` nodes, loaded at
  0.75 and rehashed on growth; `size`, `isEmpty`, `get`, `put`, `remove`,
  `clear`, `containsKey`, `containsValue`, `keyIterator` (non-standard helper
  since `keySet`/`Map.Entry` are not implemented)
- `Collections`: `emptyList()` (immutable via overridden mutators), `addAll`
- `Arrays`: `toString` for `Object[]`/`int[]`/`long[]`/`boolean[]`/`byte[]`/
  `char[]`; insertion `sort` for `int[]`/`long[]`/`Object[]`; `fill` with and
  without ranges for `int[]`/`Object[]` plus whole-array `fill` for
  `long[]`/`boolean[]`/`byte[]`/`char[]`

Keys are compared with `equals` and hashed with `hashCode`, so `String` keys and
other `java.lang` value types work through the existing VM natives.

## Fixture and test

`tests/java_src/javautil/JarUtilDemo.java` exercises all of the above. Build:

```
javac --release 8 -encoding UTF-8 -d build/classes tests/java_src/javautil/JarUtilDemo.java
java -cp build/classes JarUtilDemo    # expected output
jar cf build/fixture.jar -C build/classes .
java -Dcom.android.tools.r8.dexContainerExperiment=true \
  -cp "C:\Users\rusel\.capy\work\build-tools\android-37.0\lib\d8.jar" \
  com.android.tools.r8.D8 --min-api 37 --output build build/fixture.jar
cp build/classes.dex tests/fixtures/javautil.dex
```

`tests/javautil.rs` loads `STUB_DEX` followed by `javautil.dex` and asserts
`run_main("LJarUtilDemo;")` matches the JVM output.

## VM caveat found while writing the stubs

DEX `if-eq`/`if-ne` (opcodes `0x32`/`0x33`) currently go through integer
comparison only (`Value::as_int`), so object identity checks such as
`a[i] == a` fail with "expected int". Null checks (`if-eqz`/`if-nez`) and
`String.equals` work, so the stubs avoid object-to-object `==`. (`Arrays`
`toString` dropped the JDK's `(this Array)` self-reference special case.)

`cargo test --test android --test inflater --test render --test javautil`
passes.
