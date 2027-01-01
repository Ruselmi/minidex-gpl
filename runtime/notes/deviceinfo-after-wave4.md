# DeviceInfo APK — retry after wave 4 (reflection natives + surface stubs)

Date: 2027-01-01. No code or fixture edits in this session.

```
cd /c/Users/rusel/.capy/worktrees/jam_01MB66KJFEB717EZP9TQ7CG9EN/minidex-gpl/runtime
timeout 180 cargo run --quiet --bin apkrun -- 'C:\Users\rusel\.capy\work\di_test.apk'
```

(`--q` is not a cargo flag; `--quiet` is. The prebuilt binary at
`D:\cargo\target\debug\apkrun.exe` was also run directly to separate cargo
overhead from interpreter time.)

## Exact current failure

```
launch failed: unresolved method: Ljava/lang/reflect/Method;->getAnnotation(Ljava/lang/Class;)Ljava/lang/annotation/Annotation;

real    0m16.7s   (direct binary run; exit code 1)
```

No app `Log.i` output was produced before the failure, so the wall is hit
during component/application startup, before SplashActivity's first own log.

## What changed since `notes/deviceinfo-chase.md`

- Chase end state: `Bundle;->getBundle(String)` after ~55 s of interpreter
  time. That wall is gone — `android.os.BaseBundle` was rewritten on a
  `HashMap` with the full typed getter/putter set
  (`putBundle/getBundle`, parcelable/serializable/charsequence/arrays,
  `keySet`, `putAll`), per `notes/android-surface.md`.
- The `android.*` surface list from chase item 2 was landed:
  `SparseArray/SparseIntArray/SparseBooleanArray/Pair`, `Paint/Canvas/Path/
  RectF`, `MotionEvent`, `View` padding/post additions, `ValueAnimator` +
  interpolators, `Uri`, `Cursor/ContentResolver/ContentValues`,
  `InputMethodManager`, `Toolbar`, `Context` service constants.
- Reflection went from "returns empty arrays / unresolved" to real natives in
  `src/natives_java.rs` (`notes/reflection-methods.md`): `Class.forName`,
  `getDeclaredMethods/Fields/Constructors/getMethod/getField/getConstructor`,
  `newInstance`, `Method.invoke`, `Field.get/set` + primitive accessors,
  `Constructor.newInstance`, `setAccessible`. `Class`'s VM-side empty-array
  hooks were removed so they no longer shadow these.
- Fixtures added and green: `tests/android_surface.rs` (84-line stdout vs JVM)
  and `tests/reflection_methods.rs`; full `cargo test --no-fail-fast -j 1`
  reported 44 binaries, 121 passed, 0 failed (per `notes/android-surface.md`).

Net effect on the APK: the launch now fails **earlier in wall-clock/interpreter
time** (16.7 s vs ~55 s) and at a *different* layer. The reflection expansion
made `getDeclaredMethods()` return real `Method` objects, so AndroidX
lifecycle's annotation scan (`androidx.lifecycle.y` / `ClassesInfoCache`-style
`for (Method m : getDeclaredMethods()) m.getAnnotation(OnLifecycleEvent.class)`)
now proceeds and stops on the first annotation lookup. The DEX has exactly one
`getAnnotation` and one `isAnnotationPresent` string, and no `getAnnotations`
— consistent with that one lifecycle call site. This is progress (a later
startup phase in program order, without `res`/layout), not a regression.

## Top remaining blockers (in order)

1. **Annotation reflection — the current wall.**
   `Ljava/lang/reflect/Method;->getAnnotation(Ljava/lang/Class;)Ljava/lang/annotation/Annotation;`
   is unresolved. Cheap, benign fix in `src/natives_java.rs` (owner: the
   reflection natives / `natives_java.rs` agent): `Method.getAnnotation` ->
   `null`, `Method.isAnnotationPresent` -> `false` (plus `getDeclaredAnnotations`
   -> empty array, `Class.getAnnotation`/`getAnnotations`/`isAnnotationPresent`
   and the same on `Field`/`Constructor` for symmetry). Upstream treats null as
   "not annotated" (`if (annotation != null)`), so returning null is safe and
   keeps the startup path moving. Note `java.lang.annotation.Annotation` /
   `java.lang.reflect.AccessibleObject` must be resolvable as return types.
2. **Next `android.*` / `java.*` gaps surfaced after (1).** Each rebuild of the
   stub dex (`~/.capy/work/di_chase/build_stubs.sh` or the flow in
   `framework/README.md`) + one `apkrun` round has been exposing the next
   missing method; expect a chain of these. The chase list for item 2 is mostly
   closed now, but the APK is large (6759 classes) so keep iterating.
   Also stubbed-out but still weak: `org.json.JSONObject` opt*/NULL variants,
   `ClassName`-driven `Class.forName` only sees DEX-loaded classes.
3. **`res/` payload for `setContentView(R.layout.activity_main)`.**
   `di_test.apk` still has 0 `res/` entries (only `activity_main.txt` /
   `tabdashboard.txt` / `tabmemory.txt` aapt2 dumps + `resources.arsc`). This
   remains the hard wall once startup code is satisfied; belongs to the
   `res.rs`/`inflater.rs`/`layout_xml.rs` agents, not the stub agents.
4. **Minor VM/stub gaps noted earlier (not blocking this run):**
   `String.indexOf(int,int)` and `StringBuilder(int)` unresolved,
   `Byte`/`Short`/`Number` methods missing, enum `toString` printing a
   descriptor, `invoke-polymorphic` absent (0 sites in this DEX).

## Recommended next agents

- **Reflection/annotations agent** (`src/natives_java.rs`): implement the
  annotation no-op family (blocker 1) — the single cheapest unblock.
- **Android surface agent** (`framework/src/**`): rerun `apkrun` after that,
  add whatever `android.*` class/method is next (expect Surface/Window/
  Dialog/ViewManager style stubs from the splash -> dashboard transition).
- **Resources/inflater agent** (`res.rs`, `inflater.rs`, `layout_xml.rs`):
  make the aapt2 text dumps / `resources.arsc` inflate `activity_main` so the
  splash screen can actually draw once Java startup clears.

## Reproduce

```
cd /c/Users/rusel/.capy/worktrees/jam_01MB66KJFEB717EZP9TQ7CG9EN/minidex-gpl/runtime
cargo run --quiet --bin apkrun -- 'C:\Users\rusel\.capy\work\di_test.apk'
# or, after a build, directly:
/d/cargo/target/debug/apkrun.exe 'C:\Users\rusel\.capy\work\di_test.apk'
```
