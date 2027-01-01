# M3 bootstrap natives: System, Runtime, ClassLoader, Thread

Implemented in `src/natives_java.rs`, exercised by
`tests/java_src/natives_m3/NativesM3.java` -> `tests/fixtures/natives_m3.dex`
and `tests/natives_m3.rs` (expected output captured from OpenJDK 17).

## System

- `loadLibrary(String)` / `load(String)` / `gc()`: no-ops.
- `getProperty(String)` / `getProperty(String, String)`: a fixed table of
  common JVM properties (`java.version`/`java.specification.version` = 17,
  `java.vendor` = Minidex, `java.vm.name` = minidex, `os.name`/`os.arch` from
  the host, `file.separator`/`path.separator`/`line.separator` consistent with
  the runtime's `\n` line endings, `user.dir`/`user.home`/`user.name`,
  `java.io.tmpdir`, `java.class.path`, `java.home`, `sun.arch.data.model`,
  ...). Unknown keys return null (or the supplied default); null key throws
  `NullPointerException`.
- `getenv(String)`: reads the host environment, null when unset.
- `lineSeparator()`: `"\n"`.
- `identityHashCode(Object)`: pointer-derived stable 31-bit hash, `0` for
  null.

## Runtime

- `getRuntime()`: per-thread singleton, so repeated calls return the same
  object. `availableProcessors()` reports host parallelism.
- `maxMemory()`/`totalMemory()`/`freeMemory()` return steady 512/64/32 MiB
  values satisfying the JVM invariants (`free <= total <= max`).
- `gc()`: no-op.

## ClassLoader

- `getSystemClassLoader()`: per-thread singleton object.
- `getResourceAsStream(String)`: null.
- `loadClass(String)` / `loadClass(String, boolean)`: resolves names against
  the loaded DEX classes and throws `ClassNotFoundException` when absent.
- `Class.getClassLoader()` arm is present here, but `Vm::try_native_class`
  currently intercepts it and returns null first; the fixture therefore only
  asserts loader stability, which holds on both JVM and runtime.

## Thread

- `getId()` in `natives_java` (after `Vm::thread_native` finds no handler):
  stable positive id derived from the Thread object's address, or `id` field
  when present.
