# DeviceInfo APK (`di_test.apk`) — blocker triage

APK: `C:\Users\rusel\.capy\work\di_test.apk` (package `com.ytheekshana.deviceinfo`, versionName 3.3.5.0, versionCode 193, minSdk 23, targetSdk 33).

This is a real, heavily packaged release build: `classes.dex` alone is 6.3 MB with 6 759 classes / 41 771 methods (AndroidX, Material, Glide, Play Services Ads, Billing, Firebase/measurement, WorkManager, Room, Transport). Launchable activity: `com.ytheekshana.deviceinfo.SplashActivity`.

> Note: the worktree is shared and several runtime modules (`res.rs`, `inflater.rs`, `render.rs`, `layout_xml.rs`, `natives_java.rs`, `vm.rs`) were being landed by other agents while this analysis ran. The opcode blockers below were live at the first `apkrun` run (15:2x UTC) and had been implemented by the time of the second run. Re-run `apkrun` before acting on any specific item.

## Evidence

### Inventory (`apkinfo`)

```
$ cargo run --bin apkinfo -- 'C:\Users\rusel\.capy\work\di_test.apk'
package: com.ytheekshana.deviceinfo
versionCode: 193
versionName: 3.3.5.0
sdk: min=23 target=33
launchable: com.ytheekshana.deviceinfo.SplashActivity
components: 67
...
dex: ["classes.dex"]
resources.arsc: true
```

### Zip entries (Python `zipfile`)

```
activity_main.txt 4423
AndroidManifest.xml 36908
classes.dex 6348460        (DEX 035, 31641 strings, 6759 classes, 41771 methods)
dump.txt 154309320
res.txt 1749924
resources.arsc 1537284
tabdashboard.txt 61648
tabmemory.txt 32113
```
`res/` entries: **0**. `lib/` entries: **0**. `classes.dex` has **0 native methods**.

### `apkrun` — run 1 (first failure)

```
$ cargo run --bin apkrun -- 'C:\Users\rusel\.capy\work\di_test.apk'
launch failed: La8/x;-><clinit>()V: fill-array-data not implemented
error: process didn't exit successfully ... (exit code: 1)
```

### `apkrun` — run 2 (after other agents landed several opcodes)

```
$ cargo run --bin apkrun -- 'C:\Users\rusel\.capy\work\di_test.apk'
launch failed: unresolved method: Ljava/util/concurrent/atomic/AtomicReference;-><init>()V
```

## Prioritized blockers

### P0 — currently blocking: missing `java.*` library classes (runtime natives)

`launch failed: unresolved method: Ljava/util/concurrent/atomic/AtomicReference;-><init>()V`

Of the 7 888 reference types in `classes.dex`, **1 103** are not defined in the APK dex and not in the 26-class stub framework. By package:

- `java.*`: 348 (java.util 125, java.lang 86, java.io 39, java.security 36, java.net 24, java.nio 18, java.time 9, java.text 8, java.math 3)
- `android.*`: 713 (graphics/drawable 27, content/pm 21, database/sqlite 18, media/metrics 13, content/res 12, view/animation 12, view/accessibility 11, app/job 6, graphics/fonts 6, hardware/biometrics 6, text/method 5, text/style 5, view/inputmethod 5, graphics/pdf 4, hardware/camera2 4, …)
- `javax.*`: 24, `org.json`/`org.xmlpull`: 7, `dalvik.*`: 8

The app's startup path pulls in `java.util.concurrent.atomic.AtomicReference` (and likely the rest of `java.util.concurrent.atomic`, `ConcurrentHashMap`, `CopyOnWriteArrayList`, etc.). Since the VM resolves these only via `natives_java.rs` and the stub dex, each first use is an "unresolved method/class" fault. This is the immediate next wall: either add `java.*` natives / stub classes (AtomicReference/AtomicInteger/AtomicBoolean, ConcurrentHashMap, …) or make unresolved `java.*` invocations degrade gracefully.

### P1 — missing `android.*` framework classes (stub framework coverage)

The bundled framework has only 26 classes (Activity, Context, Intent, Resources, Color, Typeface, Build, Bundle, Handler, Looper, TextUtils, Log, LayoutInflater, View, ViewGroup, Button, CheckBox, EditText, FrameLayout, ImageView, LinearLayout, ProgressBar, RelativeLayout, ScrollView, TextView, Toast). The app references **713** `android.*` types beyond that; the most used gaps are `android.graphics.drawable.*` (27), `android.content.pm.*` (21), `android.database.sqlite.*` (18), `android.view.animation.*` (12), `android.view.accessibility.*` (11), `android.content.res.*` (12), `android.media.metrics.*` (13). Any of those reached during `SplashActivity`/`MainActivity` init will fault as `unresolved method: ...`.

### P2 — opcodes still unimplemented (verified present in `vm.rs` after the other agents' landing)

Still not handled in `src/vm.rs` (grep `0xfa|0xfe` is empty):

- `0xfa`/`0xfb` `invoke-polymorphic` / `invoke-polymorphic/range` — 37 + 50 sites in 28 + 31 classes (Kotlin/MethodHandle-style adapters).
- `0xfe`/`0xff` `const-method-handle` / `const-method-type` — 54 + 629 sites in 40 + 143 classes (Java 8+ lambdas / string concat in modern AndroidX & Play libraries).

Both would surface as `unimplemented opcode 0x..` once the missing-class work advances. (`0xfc`/`0xfd` invoke-custom is already handled at `vm.rs:863`.)

### P3 — resources: APK contains no `res/` payload

`resources.arsc` is present (1.5 MB, `res.rs` parses it) and `apkinfo` reports `resources.arsc: true`, but the zip has **zero** `res/` entries. Every `res/...` file referenced by the table (`res/layout/activity_main.xml`, `res/anim/...`, drawables, …) is missing; the only layout data in the APK is aapt2 *text* dumps at the zip root: `activity_main.txt`, `tabdashboard.txt`, `tabmemory.txt` (plus a 154 MB `dump.txt` and `res.txt` listing the table). `Resources::layout_path` will resolve ids to `res/layout/*.xml` paths that do not exist, so any `setContentView(R.layout.activity_main)` will fail to inflate unless the runtime learns to read those `.txt` dumps or the APK is rebuilt with real `res/`.

### P4 — native libraries / JNI

None: no `lib/` entries, no `ACC_NATIVE` methods in `classes.dex`. No native blocker in the app itself; the only native surface is the framework stub layer.

## First 5 concrete issues to make it launch

1. Implement `java.lang.Object`/library support for `java.util.concurrent.atomic.AtomicReference` (and the other `java.util.concurrent.*` classes the AndroidX lifecycle/startup code touches) — current `apkrun` failure.
2. Broaden `java.*` missing-class/native coverage (348 referenced types absent) or return benign defaults for unresolved library classes during init.
3. Add the `android.*` framework stubs the app touches during startup (drawables, `content.pm`, `view.animation`, `content.res`), starting from whatever the launch path requests next.
4. Handle `invoke-polymorphic` (0xfa/0xfb) and `const-method-handle`/`const-method-type` (0xfe/0xff) so modern AndroidX/Play classes can run.
5. Supply the missing `res/layout/*.xml` payload (or teach the inflater to read the `activity_main.txt`/`tabdashboard.txt`/`tabmemory.txt` dumps) so `setContentView` can inflate the splash and main layouts.
