# Framework expand wave 12: ordered maps, difftest probes, non-android stubs

## 1. LinkedHashMap / LinkedHashSet insertion order

`framework/src/java/util/LinkedHashMap.java` was rewritten to maintain a
doubly-linked entry list over a `HashMap` index:

- iteration order (`keySet`, `values`, `entrySet`, `forEach`) is insertion order;
- re-putting an existing key keeps its position; removing and re-adding moves it
  to the end;
- the `(initialCapacity, loadFactor, accessOrder=true)` constructor moves entries
  to the end on `get`/`put`, matching `java.util.LinkedHashMap`;
- `removeEldestEntry` is honored on insertion.

`LinkedHashSet` now delegates to `LinkedHashMap` (still implementing `Set`),
so its iteration order is insertion order as well.

`HashMap` ordering stays hash-bucket order; no existing test asserts raw
`HashMap` iteration order (`CollectionsCase` and `FrameworkExpand8` only check
sizes/contents or sort keys first). `BugLinkedHashOrder` now passes on the VM.

## 2. Difftest probes

Un-ignored in `tests/difftest.rs` because they now pass:

| probe | status |
| --- | --- |
| `BugBoxedToString` | passes |
| `BugSimpleName` | passes |
| `BugDoubleFormat` | passes |
| `BugStringCharCtor` | passes |
| `BugDoubleIsNaN` | passes |
| `BugLinkedHashOrder` | passes (framework fix above) |
| `BugArrayDeepToString` | passes (`Arrays.deepToString` implemented) |

Still ignored:

- `BugExceptionMessage`: the three messages match except the NPE message names
  the VM register slot `<local5>` instead of the JVM local slot `<local1>`.

`Arrays.deepToString(Object[])` was implemented recursively, covering nested
`Object[]` plus all primitive array element types (with self-reference
`[...]`). `Arrays.toString(short[]/float[]/double[])` were added to support it.

## 3. Non-android framework stubs

Baseline (`scripts/coverage_m3.py`, before this wave): 944 stub classes,
7,310 stub methods, 191 missing framework classes, 710 missing framework
methods (Android + non-Android).

After adding stubs and rebuilding `framework/android_stubs.jar` and
`framework/android_stubs.dex`: 1,153 stub classes, 8,220 stub methods,
**5 missing framework classes**, **117 missing framework methods**, missing
class refs 4,527 -> 41, missing invocation weight 3,513 -> 527.

Remaining missing classes: `java/lang/Thread$UncaughtExceptionHandler`,
`java/lang/Character$UnicodeBlock`, and three `dalvik/system/*ClassLoader`
classes. (`Thread$UncaughtExceptionHandler` hits a javac 17 bug when compiled
as a top-level `$` class; left unresolved.)

### Hand-written (functional) stubs

- `java.lang`: `Byte`, `Short`, `Number`, `StringBuffer`, `ThreadLocal`,
  `Void`, `Process`, `ProcessBuilder`, `ThreadGroup`, `CharSequence`,
  exception classes (`NullPointerException`, `UnsupportedOperationException`,
  `IndexOutOfBoundsException`, `ArithmeticException`,
  `ArrayIndexOutOfBoundsException`, `ClassCastException`,
  `NumberFormatException`, `SecurityException`, `ClassNotFoundException`,
  `AssertionError`, `Error`, `ExceptionInInitializerError`,
  `IllegalThreadStateException`, `InterruptedException`, `OutOfMemoryError`,
  `NoClassDefFoundError`, `NoSuchFieldError`, `UnsupportedClassVersionError`)
  with `detailMessage`/`getMessage`; `java.lang.annotation.Annotation`,
  `java.lang.Deprecated`, `java.lang.reflect.Modifier`,
  `java.lang.reflect.InvocationTargetException`.
- `java.math`: `BigDecimal`, `BigInteger`, `RoundingMode`.
- `java.io`/`java.net`/`java.nio`/`java.security`: exception classes with
  `getMessage`, `Format`/`DecimalFormat`, `PrivilegedActionException`.
- `javax.crypto`: `Cipher`, `Mac`, `AEADBadTagException`.
- Existing files patched additively: `Arrays`, `Map`/`Map.Entry`/`Set`/`List`/
  `Collection` interface declarations, `Locale` 3-arg constructor,
  `SimpleDateFormat(String, Locale)`, `InputStreamReader`/`OutputStreamWriter`
  Charset constructors, `org.json.JSONObject.remove` now returns the removed
  value.

### Generated stubs (`framework/src/gen/...`, new files only)

`java.io` (streams/readers), `java.net` (URL/Socket/InetAddress/URLEncoder...),
`java.nio` (buffers/channels), `java.security` + `cert` + `spec`,
`java.text`, `java.time` (`Instant`, `LocalDate`, `LocalDateTime`,
`OffsetDateTime`, `Period`, `ZoneId`, `ZoneOffset`, `ZonedDateTime`,
`format.DateTimeFormatter`), `java.util` (`Calendar`, `BitSet`, `EnumMap`,
`EnumSet`, `TreeSet`, `Vector`, `PriorityQueue`, `Scanner`, `ServiceLoader`,
`TimeZone`, `Timer`, interfaces `ListIterator`, `NavigableMap/Set`,
`SortedMap/Set`, `RandomAccess`), `java.util.concurrent` (+ `atomic`, `locks`),
`java.util.logging`, `java.util.zip`, `javax.crypto`, `javax.net`,
`javax.security`, `javax.microedition.khronos.egl`, `org.json` rewritten.

Android stub signatures were left untouched.

## 4. Tests

- New JVM-parity fixture `tests/java_src/framework_expand12/FrameworkExpand12.java`
  (expected output recorded on the JVM) and `tests/framework_expand12.rs`.
  Covers LinkedHashMap/LinkedHashSet ordering, access-order mode,
  `Arrays.deepToString`, `Byte`/`Short`, `BigDecimal`/`BigInteger`/`RoundingMode`,
  `StringBuffer`, `ThreadLocal`, and exception construction/catch parity.
- Full `cargo test --no-fail-fast -j 1` verified (see final report):
  all suites pass; `bug_exception_message` remains the only ignored difftest.
