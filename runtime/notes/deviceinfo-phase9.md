# DeviceInfo phase 9 — native LayoutInflater.inflate routing

Date: 2027-01-01. Runtime edit in `src/vm.rs` (only file changed outside the
fixture/test); stub jar/dex unchanged this phase.

## What changed in `src/vm.rs`

Phase 8 called out that `try_native_android` only hooked
`Activity.setContentView(int)`, so every `LayoutInflater.inflate(...)` from
library code (AppCompat's `createSubDecor`) returned the stub's empty
`FrameLayout`. That is now routed to the real inflater.

- Protos handled by `native_layout_inflate` (new method on `Vm`):
  - `(ILandroid/view/ViewGroup;)Landroid/view/View;`
  - `(ILandroid/view/ViewGroup;Z)Landroid/view/View;`
- `try_native_android` dispatches any key of the form
  `<class>->inflate<proto>` where `<class>` is assignable to
  `Landroid/view/LayoutInflater;` and `<proto>` is one of the four inflate
  protos (the two `Lorg/xmlpull/v1/XmlPullParser;` overloads are recognised by
  `is_layout_inflate_proto` but intentionally fall through to the normal
  unresolved-method path: there is no `XmlPullParser` stub to read a document
  from).
- Path resolution mirrors `setContentView`: `Resources::layout_path(id)` →
  `Apk::read(path)` → `layout_xml::parse_layout` → `crate::inflater::inflate`.
  The context is read from the receiver's
  `Landroid/view/LayoutInflater;->context:Landroid/content/Context;` field.
  With `root != null && attachToRoot` the inflated view is attached with
  `parent.addView(view)` (via `Vm::call_method`) and `root` is returned;
  otherwise the inflated view is returned. Both returned views are added to
  the GC roots.
- **Interception point:** `resolve_method` runs before `try_native` in
  `invoke_dispatch`, and the stub `LayoutInflater` still has a Java body for
  `inflate`, so Java code would always win. Rather than turning the stub
  methods `native` (which would break `framework_expand5`'s expectations for
  `inflate(1, root, ...)` with no resources attached), `invoke_dispatch` now
  tries `try_native_android` for `inflate` calls on a `LayoutInflater` receiver
  *before* `resolve_method`. When the id has no layout resource (or no APK),
  `native_layout_inflate` returns `Ok(None)` and the call falls back to the
  existing Java stub body unchanged. Subclass overrides are still intercepted
  when the receiver is a `LayoutInflater` subtype; the stub is the only
  implementation in the runtime today.
- Unknown/missing layout resource ids behave as before (stub empty
  `FrameLayout`). A resource id that resolves to a layout path but whose
  payload file is missing from the APK logs
  `W/LayoutInflater: cannot read <path>: ...; falling back to stub view` and
  returns `Ok(None)` so the stub Java body supplies its empty `FrameLayout`
  (this is what `di_test.apk` hits; a hard fault here would break
  `deviceinfo_smoke`, which expects only `unresolved method:` /
  `uncaught exception` failures).

## Fixture and test

- `tests/java_src/layout_inflater/LayoutInflaterNative.java` runs against
  `tests/fixtures/layout_demo.apk` (layout `0x7f020000` = LinearLayout root,
  TextView "Layout Hello" `0x7f030001`, Button "Press" `0x7f030002`):
  `LayoutInflater.from(activity).inflate(layout, parent, false)` returns the
  inflated LinearLayout (`instanceof LinearLayout`, not `parent`, parent child
  count 0), `findViewById(0x7f030002)` returns a `Button` with text `Press`,
  `findViewById(0x7f030001)` returns `Layout Hello`; `attachToRoot = true` and
  the 2-arg `inflate(int, ViewGroup)` attach to the parent and return it
  (child count 1, then 2); `inflate(layout, null)` returns a detached
  ViewGroup; `inflate(1, null)` still returns the stub `FrameLayout`.
- `tests/layout_inflater_native.rs` loads `STUB_DEX` + the fixture dex, attaches
  `layout_demo.apk` (apk + parsed `resources.arsc`), and compares all 18 output
  lines.

Build commands (in the test header):

```
javac --release 8 -encoding UTF-8 -cp framework/android_stubs.jar \
  -d build/li_classes tests/java_src/layout_inflater/LayoutInflaterNative.java
(cd build/li_classes && jar cf ../li.jar .)
java -Dcom.android.tools.r8.dexContainerExperiment=true \
  -cp "C:\Users\rusel\.capy\work\build-tools\android-37.0\lib\d8.jar" \
  com.android.tools.r8.D8 --min-api 37 --output build/li_dex build/li.jar
cp build/li_dex/classes.dex tests/fixtures/layout_inflater.dex
```

## DeviceInfo APK (`C:\Users\rusel\.capy\work\di_test.apk`) — hard wall

`cargo run --bin apkrun -- "C:\Users\rusel\.capy\work\di_test.apk"` now gets
past `LayoutInflater.from(context)` into real inflation. The layout id
resolves to `res/layout/abc_screen_simple_overlay_action_mode.xml`, but the
APK has no such entry, so the call logs and falls back to the stub view:

```
W/LayoutInflater: cannot read res/layout/abc_screen_simple_overlay_action_mode.xml: specified file not found in archive; falling back to stub view
W/LayoutInflater: cannot read res/layout/abc_screen_simple_overlay_action_mode.xml: specified file not found in archive; falling back to stub view
D/ViewUtils: Could not find method computeFitSystemWindows. Oh well.
D/ViewUtils: Could not find method makeOptionalFitsSystemWindows. Oh well...
launch failed: uncaught exception Ljava/lang/NullPointerException;
```

That is the phase-8 round-5 NPE in AppCompat `createSubDecor` again
(`subDecor.findViewById(R.id.action_bar_activity_content)` is null because the
fallback view is empty). Total run ~25 s.

Root cause: the APK carries a real `resources.arsc` (strings for
`res/layout/abc_screen_simple.xml`, `abc_screen_simple_overlay_action_mode.xml`,
`activity_main.xml`, ...) but **no `res/` entries at all**. `unzip -l` lists
only `AndroidManifest.xml`, `classes.dex`, `resources.arsc`, plus five
`.txt` files (`activity_main.txt`, `tabdashboard.txt`, `tabmemory.txt`,
`res.txt`, `dump.txt`); the archive has no `res/layout/*.xml` payloads. The
`.txt` files are UI-hierarchy dumps (`N:`/`E:`/`A:` lines), not layout
sources, so the res/ payloads cannot be recovered from them. Every AppCompat
inflation therefore resolves an id to a path that cannot be read and the
runtime cannot render any real UI for this APK.

Per the task instructions this is the stopping point for the DeviceInfo chase:
there is no next runtime wall until an APK with real `res/` payloads (or a
rebuilt one) is supplied.

## Not addressed

- `LayoutInflater.inflate(XmlPullParser, ViewGroup)` /
  `(XmlPullParser, ViewGroup, boolean)`: no `XmlPullParser` stub exists, so
  these protos are recognised but left to fall through as unresolved.
- Layout id `0x7f030000` (a *view* id in `layout_demo.apk`, not a layout id)
  has no layout resource and therefore keeps the stub fallback; the layout
  resource there is `0x7f020000`.

## Verification

- `cargo test --test layout_inflater_native`: 1 passed.
- `cargo test --test framework_expand5 --test android_layout
  --test android_layout_interact --test inflater --test layout_xml
  --test render`: all green (`framework_expand5` exercises the stub fallback
  for `inflate(1, ...)`).
- Full suite `cargo test --no-fail-fast -j 1` (final run after the fallback
  change): 69 test targets ok (includes the new `layout_inflater_native`);
  `deviceinfo_smoke` aborted once with `STATUS_STACK_BUFFER_OVERRUN`
  (0xc0000409, allocation failure from machine memory pressure — the same
  environmental flake as phase 8). Rerunning `cargo test --test
  deviceinfo_smoke -j 1` alone: 1 passed in 22 s. Earlier attempts at the full
  suite also hit linker/rustc out-of-memory and fork failures while other
  agents were building; those are not code failures.
