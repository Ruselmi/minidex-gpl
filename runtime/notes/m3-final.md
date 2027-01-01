# M3 final cleanup: last framework classes, coverage refresh, smoke fixture

Date: 2027-01-01. Additive stub work in `framework/src/**`, rebuilt
`framework/android_stubs.jar` and `framework/android_stubs.dex`
(javac --release 8 + D8 `--min-api 37`), refreshed
`notes/m3-coverage.md` via `scripts/coverage_m3.py`, added
`tests/java_src/m3_final/M3Final.java` -> `tests/fixtures/m3_final.dex` and
`tests/m3_final.rs`. No `src/*.rs` edits.

## Last five missing framework classes

All five classes reported in the previous `notes/m3-coverage.md` are now in
the stub dex; missing framework classes are back to **0**.

- `java.lang.Thread$UncaughtExceptionHandler` — declared as a nested interface
  inside a new `framework/src/java/lang/Thread.java`. The earlier javac 17 bug
  was for a top-level `$`-named source file; the nested form compiles and
  produces `Thread$UncaughtExceptionHandler.class`. The Thread stub's methods
  are declared `native` (no code), so `Vm::thread_native` still intercepts
  `Thread` calls first (verified by `m3_apk`, `natives_m3`, `waitnotify`).
- `java.lang.Character$UnicodeBlock` — nested static class inside a new
  `java.lang.Character` stub, with `of(int)` returning null. Character's
  existing VM natives are declared `native` on the stub so they remain
  reachable.
- `dalvik.system.DexClassLoader`, `dalvik.system.PathClassLoader`,
  `dalvik.system.DelegateLastClassLoader` — new files under
  `framework/src/dalvik/system/`, extending a minimal
  `java.lang.ClassLoader` stub. Constructors are no-ops; `ClassLoader`'s
  `loadClass(String,boolean)` and `PathClassLoader`'s override delegate through
  `super`, so the existing `natives_java` ClassLoader handlers still run.

No classes were deliberately skipped. Real Binder/AMS internals remain out of
scope and are still documented gaps, e.g. `android.os.Binder.clearCallingIdentity`
and `android.os.Process.myUserHandle`.

## Coverage (`scripts/coverage_m3.py`, `di_test.apk`)

| metric | before | after |
| --- | ---: | ---: |
| stub classes defined | 1,153 | 1,161 |
| stub methods declared | 8,220 | 8,265 |
| framework classes in stubs | 965 | 973 |
| framework classes covered only by natives | 29 | 26 |
| **missing framework classes** | **5** | **0** |
| missing class references (weighted) | 41 | 0 |
| framework methods covered | 6,096 | 6,104 |
| **missing framework methods** | **117** | **109** |
| missing method invocations (weighted) | 527 | 462 |
| missing field accesses (context) | 312 | 297 |

`notes/m3-coverage.md` has been regenerated with these final counts.

The remaining 109 missing methods (462 weighted invocations) are descriptor
conflicts: the APK references a signature that differs from the existing stub
declaration, mostly return types or overload shapes. Examples:

- `TextView.getText()Ljava/lang/CharSequence;` (stub returns `String`),
  `EditText.getText()Landroid/text/Editable;`.
- `Resources$Theme.resolveAttribute(ILandroid/util/TypedValue;Z)Z` (stub
  returns `void`).
- `Drawable.setVisible(ZZ)Z` (stub returns `void`), `ValueAnimator.setDuration(J)`
  (stub returns `void`), `Animator.setStartDelay(J)V`.
- `Integer.highestOneBit(I)I`, `Long.intValue()I`, `Double.<init>(D)V`,
  `Class.asSubclass(Ljava/lang/Class;)Ljava/lang/Class;` and the
  `Character` code-point/surrogate helpers are not declared on the generated
  stub classes.
- A few Android-internal gaps (`Binder.clearCallingIdentity`, `Activity.onKeyDown`
  etc.) are left as documented out-of-scope gaps.

## Final smoke fixture

`tests/java_src/m3_final/M3Final.java` combines resource lookup, layout
inflation, regex, collections, reflection, service stubs and the new
`dalvik.system` classloader stubs. Its expected output for the stub-only run is
captured from OpenJDK 17; `tests/m3_final.rs` runs it twice:

1. `m3_final_matches_jvm` (stub dex only) — matches JVM output exactly.
2. `m3_final_inflates_apk_layout_and_reads_resources` — attaches
   `tests/fixtures/layout_demo.apk` + resources, asserting `Layout Hello` and
   inflated `TextView`/`Button` texts.

## Full test run

`cargo test --no-fail-fast -j 1` (runtime): **213 passed, 0 failed, 1 ignored**
across 79 test binaries. The single ignored test is the known
`difftest::bug_exception_message` (NPE message names the VM register slot).
