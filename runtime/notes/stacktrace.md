# Stack trace natives

Gap hit by DeviceInfo: `Ljava/lang/Thread;->getStackTrace()[Ljava/lang/StackTraceElement;`.

Implemented in `src/vm.rs`:

- `Thread.getStackTrace()` returns an array of synthetic `StackTraceElement`
  objects built from the calling thread's live DEX frames (innermost first;
  class descriptor canonicalised, method name from the frame's method key).
- `Throwable` stack capture: `Vm::unwind` snapshots the current frames into a
  `stackTrace` field on the thrown object the first time it unwinds, so a
  caught exception keeps the throw-site frames.
- `Throwable.getStackTrace()` returns that snapshot (or an empty array for
  exceptions that were never thrown); `getSuppressed()` stays empty.
- `Throwable.printStackTrace()` and `printStackTrace(PrintStream)` write a
  Java-like trace to the VM output stream (`Style: <class>: <message>` plus
  `\tat Class.method(Unknown Source)` frames, following `cause` chains with
  `Caused by:`).
- `Throwable.setStackTrace` records a supplied array.
- `StackTraceElement` `<init>`, `getClassName`, `getMethodName`,
  `getFileName`, `getLineNumber`, `isNativeMethod`, and `toString`.
- `System.err` now resolves to the same `PrintStream` marker as `System.out`.

Line numbers are not available from the DEX code items, so `getLineNumber()`
returns `-1` and `toString()` renders `Unknown Source`.

Fixture: `tests/java_src/stacktrace/StackTrace.java` built with
`javac --release 8` + D8 (`--min-api 37`, container experiment) into
`tests/fixtures/stacktrace.dex`; test `tests/stacktrace.rs`.
