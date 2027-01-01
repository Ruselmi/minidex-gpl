# Review: M2 runtime (vm.rs / android.rs / apk.rs / apkrun / dexrun)

Reviewed 2026-12-31 15:40 UTC. The runtime sources are being edited concurrently by
other agents; line numbers below are for `src/vm.rs` md5 `690a7210a0e3b5789f92628d79f00160`,
`src/android.rs` `6256bbf6…`, `src/apk.rs` `837b3d0e…`, `src/bin/apkrun.rs` `d62fcd91…`,
`src/bin/dexrun.rs` `5448b312…`. Re-check line numbers if the files moved.

Baseline: `cargo test --lib --test android --test features --test hello` -> 15 passed
(3 unit + 1 android + 7 features + 4 hello), 0 failed.

Scratch repro files live in `C:\Users\rusel\.capy\work\review-m2` (outside the repo);
nothing here was committed. Each repro was compiled with `javac --release 8` + D8 and run
against `dexrun` / `apkrun` built from the runtime at review time.

---

## HIGH

### H1. Reading/writing a static field never runs the class initializer (`<clinit>`)
- **Where:** `src/vm.rs:1355-1373` (`0x60..=0x6d` sget/sput arm in `exec_simple`).
- **Why it breaks:** `sget*`/`sput*` read/write `self.statics` directly. `init_class()` is
  only called by `new-instance` (`0x22`), `new_object`, static `invoke`, and `run_main`;
  static field access never calls it. So for a class that was not already initialized, the
  initial values from `static_values` and the `<clinit>` body have not run, and `sget`
  returns the hard-coded `Int(0)` / `Null` default. `static int X = compute();` reads as 0,
  `static final String TAG = "x"` reads as `null`, and `<clinit>` side effects (registering
  listeners, filling arrays/tables) never happen. This is extremely common app code.
- **Repro:** `review-m2/clin/dex/classes.dex` (`Main` prints `B.B_Y`, `A.A_X`, `C.C_Z`):
  `dexrun clin/dex/classes.dex Main` prints `B.Y=0`, `A.X=0`, `C.Z=0`; JVM prints 5, 7, 9.
  `C clinit`/`A clinit` were never printed.
- **Suggested fix:** before the `sget`/`sput` access (and before `iget`/`iput` for
  completeness of semantics), derive the declaring class of `fid` and call
  `self.init_class(&decl_class)?`. Keep the `Ljava/lang/System;->out` special case.
  Also fix H4 (superclass init) so the whole chain initializes.

### H2. Threads started inside host-invoked code never run; `join()` on them hangs forever
- **Where:** `src/vm.rs:277-296` (`call_method`), `:661-686` (`run_thread_to_completion`),
  `:1643-1690` (`thread_native` `Thread.start` / `Thread.join`).
- **Why it breaks:** `call_method` creates a local `ThreadState` ("host") and runs it with
  `run_thread_to_completion(&mut th, usize::MAX)`. It is never registered in
  `self.threads`, and `run_scheduler` is only called from `run_main`. When the host-run
  code calls `Thread.start()`, the new thread is pushed onto `self.threads` but nothing
  ever steps it, so the worker body never executes (its `isAlive()` is even `true`).
  Worse, `Thread.join()` on such a thread sees `alive == true`, sets
  `th.status = Joining(target)` and returns `YieldSame`; `run_thread_to_completion` handles
  `Step::Yield` with `continue` and ignores the thread status, so `join()` re-executes
  forever -> infinite loop (no step-limit error because each iteration is a fresh
  `invoke_dispatch`/step and `max_steps` is 50M, i.e. effectively a hang).
  Because all M2 entry points (`AppSession::launch`, `click`, `text_of`, and the inflater/
  render helpers, which call `call_method`) use this host path, every app that spawns a
  background thread from lifecycle/click code hits this (or worse, deadlocks).
- **Repro:** `review-m2/hostthread_nojoin.apk` (`onCreate` starts a Thread, logs
  `isAlive`): `apkrun hostthread_nojoin.apk` prints `after start isAlive=true` and never
  `worker ran`. `review-m2/hostthread_join.apk` (adds `t.join()`):
  `timeout 8 apkrun hostthread_join.apk` never terminates (exit 124).
- **Suggested fix:** make host calls participate in the scheduler: either run the host
  invocation as a normal entry in `self.threads` and call `run_scheduler()` for the
  `call_method` lifetime, or after `run_thread_to_completion` returns, if
  `self.threads` gained runnable entries, drain them with `run_scheduler`. Also make
  `run_thread_to_completion` honour `Joining`/`WaitingMonitor`/`Sleeping` instead of
  `continue`-ing on `Yield`, and use a real thread id instead of `usize::MAX` (the
  monitor-owner logic uses `usize::MAX` as an identity; a contended `monitor-enter` in a
  host call also spins forever for the same reason).

### H3. Malformed AndroidManifest AXML panics the process instead of returning `Err`
- **Where:** `src/apk.rs:136-144` (`utf8_len`, called from `parse_string_pool` at
  `:101-102`); same class of unchecked read in the end-element branch
  `src/apk.rs:328` (`rd32(d, off + 20)` with no chunk-length check).
- **Why it breaks:** `utf8_len(d, p)` indexes `d[p]`/`d[p+1]` with no bounds check. A
  string-pool entry whose relative offset points past the file (or a UTF-8 pool in a
  truncated APK) hits a Rust index panic; the CLI aborts with exit 101 instead of the
  documented `Err(String)`. `Apk::load`/`parse_manifest` is the first thing that touches
  an untrusted APK, so this is a trivial crash/DoS. The `0x0103` branch also does
  `rd32(d, off+20)` after only checking `off + 8 <= end`, so a short/truncated end-element
  chunk near EOF can panic the same way.
- **Repro:** `review-m2/badpool_utf8.apk` (one-string UTF-8 pool, offset `0xffff`):
  `apkrun badpool_utf8.apk --list-components` ->
  `panicked at src\apk.rs:137:14: index out of bounds: the len is 48 but the index is 65575`,
  exit 101.
- **Suggested fix:** make `utf8_len` return `Option`/`Result` with `p+1 < d.len()` checks
  (and check `p < d.len()` before calling it), and bound the `0x0103` name read by the
  chunk's declared size (`off + 24 <= end` or use `parse_start`-style guard). Consider
  bounds-checking every `rd16`/`rd32` through a checked helper.

---

## MEDIUM

### M1. `System.arraycopy` with out-of-range arguments panics (Rust slice index)
- **Where:** `src/vm.rs:1841-1858` (`try_native`, `arraycopy` arm), panic at `:1848` and
  `:1854`.
- **Why it breaks:** `&a[src_pos..src_pos + len]` and `arr[dst_pos + i]` use unchecked
  Rust indexing. A bad position/length from app code aborts the whole process instead of
  throwing `ArrayIndexOutOfBoundsException`/`IndexOutOfBoundsException`, which Java code
  is allowed to catch. (It also does not validate `src_pos + len <= src.len()`,
  `dst_pos + len <= dst.len()`, or negative positions.)
- **Repro:** `review-m2/t6/dex/classes.dex`:
  `dexrun t6/dex/classes.dex Main` -> `panicked at src\vm.rs:1854:24: index out of bounds:
  the len is 2 but the index is 3`, exit 101. JVM throws `ArrayIndexOutOfBoundsException`.
- **Suggested fix:** validate the four bounds first and return
  `Err(Fault::Exc(throwable("Ljava/lang/ArrayIndexOutOfBoundsException;")))` on failure;
  use `get`/`get_mut`/`copy_within` or a checked copy loop.

### M2. Uninitialized instance fields read as `Int(0)` instead of their type default
- **Where:** `src/vm.rs:1351` (`frame.regs[a] = v.unwrap_or(Value::Int(0));` in
  `0x52..=0x5f` iget arm). Related: `move-result*` fallback `Value::Int(0)` at `:942`.
- **Why it breaks:** `new_object`/`new-instance` allocates `Object` with an empty `fields`
  map, so any field never written by `<init>` is missing. `iget`/`iget-object`/`iget-wide`
  then returns `Value::Int(0)` regardless of the field's declared type. A `String`/object
  field prints as `0`, is passed to native methods as an `Int` (e.g. `length()` then
  operates on `"0"`), and a `long`/`double` field becomes an `Int` (works by accident for
  arithmetic, not for exact type checks or `value_to_string`).
- **Repro:** `review-m2/clin/dex/classes.dex`, class `Holder { String s; }`,
  `System.out.println(new Holder().s)` prints `0`; JVM prints `null`.
- **Suggested fix:** look up the field type with `dexs[frame.dex_idx].field_type(fid)` and
  use `default_for_type(&ftype)` as the fallback (also return `Null` for
  `move-result-object` when `last_result` is `None`).

### M3. Null references are only "null" for if-eqz/if-nez; elsewhere they behave as integer 0
- **Where:** `src/vm.rs:950-955` (`0x12 const/4` always writes `Value::Int`),
  register init at `:591`, `invoke_dispatch` non-object receiver branch `:1573-1580`,
  `value_to_string` `:2101-2107`, `if-eqz` special case `:1273-1300`.
- **Why it breaks:** D8 emits `const/4 v, 0` for a null reference; the VM stores it as
  `Int(0)`. The null-safe `if-eqz`/`if-nez` arm added recently (objects => 1, zero => 0)
  does make `== null` / `!= null` tests work for both `Null` and `Int(0)`, so that part
  is fine. But everywhere else a null reference is visibly an integer:
  `System.out.println((String) null)` prints `0` (should be `null`);
  `String s = null; s.length()` takes the non-object native fallback and returns `1`
  (from `as_text(Int(0)) == "0"`) instead of throwing `NullPointerException`;
  `throw null` yields `Fault::Exc(Int(0))` and the error message is
  `uncaught exception Int(0)`. Any `catch (NullPointerException)` around these paths
  can never fire.
- **Repro:** `review-m2/t5/dex/classes.dex`:
  `dexrun t5/dex/classes.dex Main` prints `0` then `1`, exit 0; JVM prints `null` then
  throws NPE. `review-m2/t4/dex/classes.dex` (D8 constant-folded `throw null`) prints
  `error: uncaught exception Int(0)`.
- **Suggested fix:** distinguish null from int zero at the source: when the reference
  target is a reference-typed operand/register (or in the runtime APIs), treat
  `Value::Int(0)` as `Value::Null`; better, track zero constants as `Null` when the
  destination is a reference register/field and throw a real
  `NullPointerException` on null receivers (including native fallback), `throw` of a
  non-object, and `iget`/`iput` on a null receiver.

### M4. Superclass `<clinit>` is never run when a subclass is initialized
- **Where:** `src/vm.rs:366-393` (`init_class`).
- **Why it breaks:** `init_class` inserts `desc` into `initialized`, fills its statics and
  runs its `<clinit>`, but never initializes `class.superclass` first. Java requires the
  superclass to be initialized before the subclass, so superclass static initializers
  (and inherited static field values) are skipped unless something later touches the
  superclass directly. `class B extends A` with `A` having a static initializer: using
  only `B` never runs `A.<clinit>`.
- **Repro:** `review-m2/t2/dex/classes.dex`: `class A { static int x = init(); ... }`,
  `class B extends A { static void m() {...} }`, `main` calls `B.m()`. VM prints only
  `B.m`; JVM prints `A clinit` first.
- **Suggested fix:** in `init_class`, resolve `info.superclass` and recursively
  `init_class(&super)` before populating the subclass's statics/running its `<clinit>`
  (guard against cycles / missing classes). Also consider un-marking `desc` on `<clinit>`
  failure so the class isn't treated as successfully initialized after throwing.

### M5. Array bounds errors are uncatchable VM errors; negative index wraps in `aput`
- **Where:** `src/vm.rs:1301-1331` (`0x44..=0x51` aget/aput arm, errors at `:1311`,
  `:1323`, and `as_int()? as usize` at `:1305`).
- **Why it breaks:** out-of-range array access returns `Fault::Err(String)` instead of a
  Java exception, so app `try { ... } catch (ArrayIndexOutOfBoundsException e)` cannot
  catch it and the whole invocation fails (`error: aget out of bounds`). The index is cast
  to `usize` before the bounds check, so a negative index wraps to a huge value (safe but
  produces the same uncatchable error). `aget` on a null array is `Err("aget on
  non-object")` rather than `NullPointerException`. `array-length` (`:1031-1045`) has the
  same issue.
- **Repro:** `review-m2/t2/dex/classes.dex`:
  `try { int[] a = new int[2]; System.out.println(a[5]); } catch (ArrayIndexOutOfBoundsException e) { ... }`
  -> `error: aget out of bounds`, exit 1; JVM prints `caught AIOOBE`.
- **Suggested fix:** return `Err(Fault::Exc(throwable("Ljava/lang/ArrayIndexOutOfBoundsException;")))`
  (or NPE for null array) and check `idx < arr.len()` on the signed value before casting.

### M6. `android:activity-alias` parsed as `Activity`; `ComponentKind::ActivityAlias` is dead
- **Where:** `src/apk.rs:281-287` (`"activity" | "activity-alias" => ComponentKind::Activity`).
- **Why it breaks:** the manifest model and `apkrun --list-components` (`kind_name`) have a
  separate `ActivityAlias` kind, but no alias is ever tagged that way; aliases are
  indistinguishable from real activities in `Manifest.components`, and any consumer that
  filters on kind gets wrong results.
- **Repro:** `apkrun tests/fixtures/manifest_edge_alias.apk --list-components` prints
  `activity com.example.alias.LauncherAlias exported=true` (expected
  `activity-alias ...`). `ComponentKind::ActivityAlias` is never constructed.
- **Suggested fix:** map `"activity-alias"` to `ComponentKind::ActivityAlias`; keep the
  launcher detection (`is_main`) accepting both `Activity` and `ActivityAlias`.

### M7. `AppSession::launch` passes a non-null empty `Bundle` as `savedInstanceState` on cold start
- **Where:** `src/android.rs:46-56`.
- **Why it breaks:** Android passes `null` for `savedInstanceState` on a fresh launch; apps
  routinely branch on `if (savedInstanceState == null) { /* first launch */ }`. The host
  always creates and passes an empty `Bundle`, so that branch is never taken and apps may
  skip initialization or restore logic. The `bundle` is also added to `vm.roots`
  permanently (`src/android.rs:47`) and never removed.
- **Suggested fix:** pass `Value::Null` for `savedInstanceState` on the initial `onCreate`
  call; create a `Bundle` only when restoring saved state (and root it only for the
  duration of the call). Add an `onSaveInstanceState` path if state restoration is
  intended.

---

## LOW

### L1. Scheduler exits successfully on deadlock / swallows worker-thread exceptions
- **Where:** `src/vm.rs:688-756` (`run_scheduler`), specifically `:739-748` (breaks and
  returns `Ok(())` when nothing ran and nobody is Sleeping) and `:750-754` (only thread 0's
  `uncaught` is reported).
- **Why it breaks:** a main thread blocked in `Joining`/`WaitingMonitor` on a thread that
  can never make progress (e.g. monitor held by a dead thread) makes the scheduler return
  `Ok(())` as if the program finished, hiding hangs. Exceptions thrown by any
  `Thread.start()` worker are stored in `th.uncaught` and never surfaced (the Java
  default handler would print them to stderr).
- **Suggested fix:** return an `Err` (with the blocked threads' states) when no thread is
  runnable; report uncaught exceptions from every dead thread, not just index 0; remove
  dead `ThreadState`s / clean `thread_objects` (`thread_objects` keys are raw `Rc` pointer
  addresses, so a new `Thread` object at a recycled address can map to an old dead tid;
  `vm.rs:1666-1667`).

### L2. Garbage collection never runs on the host path; dead threads and `roots` leak
- **Where:** `src/vm.rs:730` (only call site of `collect_garbage`), `src/android.rs:42,47`
  (`add_root`), `src/vm.rs:506-574` (`collect_garbage`).
- **Why it breaks:** `collect_garbage` is only invoked from `run_scheduler`, which only
  `run_main` calls. An `AppSession` (all lifecycle/click/inflater/render work via
  `call_method`) never collects, so long-lived sessions accumulate all objects and
  `OBJECTS` grows without bound. GC root marking itself looked complete for the scheduler
  path (statics, roots, all frame registers/results/pending exceptions, thread objects,
  fields, arrays); but dead threads stay in `self.threads` forever with their
  `thread_obj` still rooted, and `Vm::roots` is additive-only (the launch `Bundle` can
  never be collected).
- **Suggested fix:** run `collect_garbage()` at safe points in the host path (between
  `call_method` invocations), drop dead threads after reporting their uncaught state,
  and add a way to remove temporary roots.

### L3. Stub framework DEX precedes app DEX, so stubs shadow app classes
- **Where:** `src/android.rs:29-34` (`dexes.extend(app_dexes)` after `STUB_DEX`) and
  `src/vm.rs:352-359` (`find_class_any` returns the first dex match).
- **Why it breaks:** if an app bundles a class with the same descriptor as one in the
  bundled stubs (e.g. its own `androidx`/support/`org.*` class that the stub set also
  defines), the stub definition wins for class lookup and method resolution, instead of
  the app's own `classes.dex` taking precedence as on Android.
- **Suggested fix:** put the app dexes first (`let mut dexes = app_dexes; dexes.extend(stub_dexes)`)
  or search app dexes before the framework dex.

### L4. `exported` defaults are not derived from intent-filters
- **Where:** `src/apk.rs:291` (`attr(&attrs, "exported")` only) and `:349-353`.
- **Why it breaks:** `exported` stays `None` unless explicitly set. For pre-API-31
  semantics a component with an intent-filter defaults to exported=true; `apkrun
  --list-components` prints `exported=implicit` for a launcher activity, so consumers
  that need the effective value can't tell (the test output above shows
  `activity com.example.unicode.MainActivity exported=implicit`). If the manifest is
  from a targetSdk>=31 app, the effective rule differs; either way the current model
  just reports "implicit" with no filter-derived value.
- **Suggested fix:** after closing a component, when `exported` is `None`, default it to
  `Some(!actions.is_empty())` (Android's rule: exported=true iff the component has an
  intent-filter, for targetSdk < 31), or record `has_intent_filter` alongside the explicit
  flag so callers can apply the rule for their targetSdk.

### L5. `apkrun --json` stdout is polluted by component/text output
- **Where:** `src/bin/apkrun.rs:120-129` (component `println!` even when `--json`),
  `:160-166` (`--text` prints raw text to stdout), `:177-191` (JSON printed after).
- **Why it breaks:** combining `--json` with `--list-components` or `--text` writes
  human-readable lines before the JSON object, so stdout is not parseable as JSON.
  Also `--list-components` alone suppresses the app launch (`:139` condition), which may
  surprise users who pass both `--list-components` and `--click`. Duplicate `--text` ids
  produce duplicate JSON object keys (`texts`).
- **Suggested fix:** with `--json`, emit component/text data only inside the JSON (or to
  stderr) and keep stdout to a single JSON document; make `texts` a list of
  `{id, text}` or dedupe; launch when actions are given regardless of `--list-components`.

---

## Checked and found OK
- Multi-dex method resolution across app/stub dexes (`resolve_method`,
  `invoke_dispatch` returning the declaring dex index, `find_class_any` consistency,
  `invoke_custom` call sites) works for the multi-dex fixture
  (`edge_multidex.apk` passes and `tests/fixtures/classes.dex` etc. run).
- `if-eqz`/`if-nez` null safety for `Value::Null`, `Value::Int(0)`, and `Value::Object`
  is correct in `src/vm.rs:1273-1300` (the only caveat is the null-representation issue
  M3 above).
- `Thread.yield/sleep/join/start/currentThread/isAlive` logic under the `run_main`
  scheduler passes the green-thread tests; the defects are in the host-`call_method`
  interaction (H2) and diagnostics (L1).
- `src/bin/dexrun.rs`: no functional bug found; argument slicing (`args[1..len-1]` +
  last arg as main class) and error paths are correct.
