# Exception and ANR trace engine (`src/anr_trace.rs`)

Clean-room formatter for runtime DEX frames: Java-style throwable stack traces,
cause/suppressed chains, Android-style thread dumps, an ANR watchdog with
main-thread blocked detection, and a bounded trace file writer. The module is
pure data-in/text-out and does not touch `vm.rs`; hookup is adapter calls only.

## API surface

- `FrameInfo { class, method, file, line, native }`
  - `FrameInfo::new("Lcom/example/Foo;", "bar")`
  - `FrameInfo::from_method_key("Lcom/example/Foo;->bar(I)V")` parses the VM's
    method key into class descriptor + method name.
  - `.with_file("Foo.java").with_line(42)`, `.with_native()`
  - `describe()` → `com.example.Foo.bar(Foo.java:42)` / `(Native Method)` /
    `(Unknown Source)`; `format_frame()` adds the leading `\tat `.
  - `canonical_class_name()` handles `L...;`, arrays `[L...;`/`[[I`, primitives,
    and already-dotted names.
- `ThrowableTrace { class, message, frames, cause, suppressed }`
  - `format_exception(&trace, &TraceLimits)` renders the whole chain:
    `class: message`, `\tat` frames, `Caused by: ...` with Java-style elision
    of trailing frames shared with the parent (`\t... N more`), and
    `\tSuppressed: ...` blocks indented one level.
- `ThreadTrace` / `ThreadDump` / `HeldLock` / `LockAction` / `ThreadState`
  - `ThreadDump::render(&limits)` writes the Android-shaped header
    `----- pid N at TIMESTAMP -----`, `Cmd line:`, per-thread
    `"name" prio=N tid=N State`, `  | daemon=... state=...`, `  \tat ...`
    frames, `  - waiting to lock <0x...> (a java.lang.Object) held by tid N`
    locks, and `----- end N -----`.
  - `main_thread()` prefers tid 1 then a thread named `main`;
    `main_thread_blocked()` is true when it is `Blocked` or waiting to lock.
- `AnrReport { reason, main_blocked_ms, exception, dump }` →
  `render(&limits)` combines an `ANR in <cmdline> (pid N)` header, reason,
  blocked duration, optional pending exception trace and the thread dump.
- `TraceLimits { max_frames, max_message_chars, max_bytes }` — defaults are
  64 frames per trace, 512 message characters, 256 KiB file budget.
- `truncate_trace(text, max_bytes)` cuts on a UTF-8 boundary and appends
  `... (trace truncated: N bytes omitted)`; result length never exceeds the
  budget. `write_trace_file` / `write_anr_trace` write
  `<dir>/anr_<pid>_<timestamp_ms>.trace` and create parent directories.
- `sanitize_text` escapes `\n`, `\r`, `\t`, replaces other control characters
  with `?`, and truncates with `...`. Exception messages, ANR reasons, command
  lines and thread names all pass through it, so a hostile message cannot
  inject fake trace lines.

## Watchdog

`AnrWatchdog::new(timeout)` is a deterministic state machine driven by a
monotonic clock supplied by the caller (`Duration` since a chosen epoch):

```rust
let mut watchdog = AnrWatchdog::new(Duration::from_millis(5_000));
watchdog.start(clock.now());
// main loop, after handling a message:
watchdog.heartbeat(clock.now());
// supervisor loop:
if let Some(event) = watchdog.poll(clock.now()) {
    let dump = build_dump(); // from VM thread states
    let report = AnrReport { reason: "Input dispatching timed out".into(),
        main_blocked_ms: event.blocked_for.as_millis() as u64, exception: None, dump };
    write_anr_trace(Path::new("traces"), pid, epoch_ms, &report.render(&limits), limits.max_bytes)?;
}
```

- `poll(now)` fires once per stall episode when `now - last_heartbeat > timeout`;
  repeated polls stay quiet until `heartbeat` (or `reset`) starts a new episode.
- `is_blocked(now)` / `blocked_for(now)` expose the live state; `anr_count()`
  counts fired episodes; `stop()` disarms while keeping the count.
- Events carry `AnrKind::MainThreadBlocked`, `blocked_for` and `timeout`;
  `Display` prints `main thread blocked for N ms (timeout M ms)`.

## Hookup in `vm.rs` (not applied here)

`vm.rs` already snapshots frames on unwind into `stackTrace` and has
`stack_trace_element_from_key` / `descriptor_to_canonical`. Suggested wiring:

1. **Frame capture**: replace the snapshot body with
   `FrameInfo::from_method_key(&frame.method_key)` (optionally attach
   `file`/`line` once the DEX reader exposes debug info). Keep the
   `StackTraceElement` fields byte-for-byte the same so existing
   `tests/stacktrace.rs` output is unchanged.
2. **Throwable formatting**: in the
   `Throwable.printStackTrace()V` / `printStackTrace(PrintStream)` arm, build a
   `ThrowableTrace` for the receiver and follow the `cause` field (and any
   `suppressedExceptions` if added) instead of the ad-hoc `Caused by:` loop;
   write `format_exception` to the same `System.err`/`System.out` stream. Pass
   `message` through as `Option<&str>` (the formatter sanitizes it).
3. **Thread dumps**: map each `ThreadState` to `ThreadState` here
   (`Sleeping`/`Joining`/`WaitingObject` → `TimedWaiting`/`Waiting`,
   `WaitingMonitor` → `Blocked`, `Runnable` → `Runnable`), build a frame list
   per thread and `HeldLock` from the monitor ids, and expose a
   `thread_dump()` helper on `Vm` that calls `ThreadDump::render`.
4. **Watchdog**: add an `AnrWatchdog` next to the main-thread scheduler (for
   the single-threaded interpreter, the main loop calls `heartbeat` after each
   dispatched message/callback; a supervisor polls with the same monotonic
   clock from the host loop, e.g. `lifecycle_host`/`android`). On an event,
   render an `AnrReport` and write it under the app's files dir via
   `write_anr_trace`; an unmapped exception can also be written with
   `write_trace_file` before being rethrown.
5. `System.err` already resolves to the print stream marker; the trace file
   writer is independent of it (it writes to a path, not `vm.out`).

## Tests

- `cargo test --lib anr_trace` — in-module unit tests for canonical names,
  frame locations, throwable/cause/suppressed rendering, common-frame elision,
  message sanitization/truncation, thread dump format and main-thread lookup,
  ANR report rendering, UTF-8-safe truncation at many byte budgets, watchdog
  episode dedup/heartbeat/stop/reset and trace file writing.
- `cargo test --test anr_trace` — integration test building traces from VM
  method keys, driving a watchdog through a stall, rendering the combined ANR
  report and writing full + truncated trace files under the temp dir.

Files: `runtime/src/anr_trace.rs`, `runtime/tests/anr_trace.rs`,
`runtime/notes/anr-trace.md`. No changes to `vm.rs`, `lib.rs` (module already
registered), or `Cargo.toml`.
