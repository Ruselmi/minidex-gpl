# Reference comparisons and host-path thread scheduling

Fixes for the two issues noted in `notes/javautil.md` and `notes/review-m2.md`
(H2).

## Reference `if-eq`/`if-ne` and `if-eqz`/`if-nez`

- `0x32`/`0x33` (`if-eq`/`if-ne`) now compare by reference when either operand
  is an object or null: same `Rc` pointer is equal, `null == null` is true,
  object vs `null` is false, and a null stored as `const/4 0` compares equal to
  null. Pure int/long/boolean operands keep the 32-bit integer comparison.
- `0x38`/`0x39` (`if-eqz`/`if-nez`) and the other zero-test forms handle
  objects (`== null` false / `!= null` true), null, int, and the full 64-bit
  range of a `long` (a long like `1L << 40` no longer truncates to zero).
- String literals (`const-string`/`const-string/jumbo`) are interned through a
  weak table, so `"a" == "a"` is true while `new String("a") == "a"` and two
  `new String("a")` results are distinct. The weak table adds no GC roots, so
  unreachable literals are still collected like before.
- `String.<init>()` / `String.<init>(String)` are handled natively so
  `new String(...)` produces a fresh object.

## Host-path green-thread scheduling

- `Vm::call_method` reserves a slot in `self.threads` for the host thread. The
  host runs directly while runnable; when it blocks (`Thread.join`, `sleep`,
  `wait`/monitor), the host state is parked into the slot and `run_scheduler()`
  drives all green threads until the host finishes or wakes. When the host
  method returns normally, remaining live worker threads are drained through
  `run_scheduler()` as well. Return values and uncaught exceptions from the
  host method are preserved, and thread ids stay unique so `Thread.join` and
  monitor ownership work from host code.
- `run_thread_to_completion` (still used for `<clinit>`) no longer spins
  forever on a blocked `Yield`; it reports the blocked status as an error.

## Fixture and tests

`tests/java_src/vmref/VmRef.java` covers String identity, object/null/array
identity, int/boolean `if-eq` and long `if-eqz`/zero tests, plus host-callable
static methods (`hostAdd`, `hostThrow`, `hostStartOnly`, `hostStartJoin`).
Expected output is the JVM output:

```
javac --release 8 -encoding UTF-8 -d classes tests/java_src/vmref/VmRef.java
java -cp classes VmRef
jar cf fixture.jar -C classes .
java -Dcom.android.tools.r8.dexContainerExperiment=true \
  -cp "C:\Users\rusel\.capy\work\build-tools\android-37.0\lib\d8.jar" \
  com.android.tools.r8.D8 --min-api 37 --output dex fixture.jar
cp dex/classes.dex tests/fixtures/vmref.dex
```

`tests/vm_ref_compare.rs` asserts `run_main` output equals JVM output and
exercises `Vm::call_method` host calls: return value, exception propagation,
worker execution after the host returns, and `join()` draining the worker
without hanging.

`cargo test` passes in full.
