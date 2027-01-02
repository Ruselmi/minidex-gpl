# M7.7 real open-source APK corpus

Six small, genuinely open-licensed APKs from F-Droid were fetched and run
through `apkrun` to triage real-world launch failures. They complement the
synthetic fixtures (no native libs, no split APKs, all single-dex, all
DEX <= 36 KB) and together weigh ~147 KB, so they live in
`tests/fixtures/open_*.apk`.

`scripts/fetch_open_apks.py [--dest DIR] [--only NAME ...]` re-downloads them
from `https://f-droid.org/repo/` with pinned SHA-256 digests and byte sizes.

## Corpus

| fixture | package (versionCode) | F-Droid URL | licence | upstream | size | sha256 |
| --- | --- | --- | --- | --- | --- | --- |
| `open_red_screen.apk` | `org.vi_server.red_screen` (3) | `org.vi_server.red_screen_3.apk` | MIT | github.com/vi/redscreen.apk | 17562 | `70e9b8490e5303210b93c7505e05f6b04724f20a426f5ac20c5d677b9147d085` |
| `open_signboard.apk` | `com.veszelovszki.signboard` (7) | `com.veszelovszki.signboard_7.apk` | MIT | github.com/vdavid/signboard | 30584 | `53e15288f9382ec0f6df7d1bc2c23e4234d038f4e9bc0ddb2f08551a503b7976` |
| `open_badpixels.apk` | `tk.al54.dev.badpixels` (4) | `tk.al54.dev.badpixels_4.apk` | GPL-3.0-only | github.com/SibDev/BadPixels | 13949 | `43842c079c9f8cde375dc4a25ad62f7cd39237b4dcbf5ddbbb45738a620dd82f` |
| `open_bizzle.apk` | `com.page.bizzle` (2) | `com.page.bizzle_2.apk` | GPL-3.0-only | github.com/8izzle/page | 21183 | `918a8e017d7fd0eb9cc42dccf583643c5040476c039481c786d2d4a8fd3b7f5c` |
| `open_textlauncher.apk` | `ademar.textlauncher` (10) | `ademar.textlauncher_10.apk` | MIT | gitlab.com/ademar111190/textlauncher | 25503 | `dbe9cbe58703b6a7f067bfa7338a4913a3fa043c6cbe161b46e87d1938a32bf3` |
| `open_fileexplorer.apk` | `com.martinmimigames.simplefileexplorer` (17) | `com.martinmimigames.simplefileexplorer_17.apk` | GPL-3.0-only | github.com/martinmimigames/little-file-explorer | 38042 | `49706bdf07c4e12165b4a6b8169500caa88e31b23ea0f89bfa72dd070c515a62` |

URLs are `https://f-droid.org/repo/<apkname>`. Licence/source taken from the
F-Droid index (`index-v1.json`, 2027-01-02). All six are single-dex, contain
no `lib/*.so`, no split/config APKs and no `<uses-sdk>` above target 37.

## Invocation

Built `apkrun` (debug, shared `CARGO_TARGET_DIR`) then, per fixture:

```
cargo run --bin apkrun -- tests/fixtures/open_<name>.apk \
    --tree --snapshot out/<name>.png --width 240 --height 160
```

Run from `runtime/`. All six exit `1` at launch (no tree/snapshot written):

| fixture | stderr | phase |
| --- | --- | --- |
| `open_red_screen` | `launch failed: uncaught exception Ljava/lang/NullPointerException;: Cannot invoke "View.setBackgroundColor(int)" because "<local2>" is null` | `onCreate` |
| `open_signboard` | `launch failed: unresolved method: Landroid/view/View;->setKeepScreenOn(Z)V` | `onCreate` |
| `open_badpixels` | `launch failed: unresolved method: Landroid/view/GestureDetector;-><init>(Landroid/view/GestureDetector$OnGestureListener;)V` | `onCreate` |
| `open_bizzle` | `launch failed: uncaught exception Ljava/lang/ClassCastException;` | `MainActivity.initialize` |
| `open_textlauncher` | `tree failed: activity has no contentView` | after `onStart` |
| `open_fileexplorer` | `launch failed: uncaught exception Ljava/lang/NullPointerException;: Cannot invoke "Object.getClass()" because "<local15>" is null` | `onCreate` |

`apkinfo` parsed every manifest/resources/arsc/dex cleanly: package, sdk,
launchable activity, components and dex list all correct.

## Per-app triage

### red_screen (MIT) — missing decor/content view

`onCreate` inflates `R.layout.main` (sets content OK), then does
`findViewById(android.R.id.content)` (resource id `0x01020002`) and calls
`setBackgroundColor` on the result. `Activity.findViewById` in the framework
stub only searches `contentView`, and the inflated root has no id
`0x01020002`; real Android exposes the decor/content container with that id.
Result: null → NPE.

Evidence: dex disassembly shows the request is the framework id
`0x01020002` (no app `R$id` class in the dex), and the earlier
`setContentView`, `Color.parseColor` and `requestWindowFeature` calls all
succeed. Also calls `getWindow().getDecorView().setSystemUiVisibility`,
`WindowManager.LayoutParams.screenBrightness/type`, `PowerManager.newWakeLock`.

Blocker: `Activity.findViewById(android.R.id.content)` (and hence
`getWindow().getDecorView()`) has no content container to find.

### signboard (MIT) — first of several missing `View`/`TextView` APIs

First unresolved call: `View.setKeepScreenOn(Z)V` in `onCreate`.
Full set of android.* methods referenced by the app that the bundled stubs
do not provide (walking superclass chain):

- `android.view.View.setKeepScreenOn(Z)V`
- `android.view.View.onSizeChanged(IIII)V`
- `android.widget.TextView.setHint(Ljava/lang/CharSequence;)V`
- `android.widget.EditText.getText()Landroid/text/Editable;`
- `android.graphics.Rect.intersects(Landroid/graphics/Rect;Landroid/graphics/Rect;)Z`
- `android.content.res.Resources$Theme.resolveAttribute(ILandroid/util/TypedValue;Z)Z`

It is otherwise the richest UI app of the six: custom `View` subclass with
`onDraw` (Paint/Canvas/TextPaint), `ViewTreeObserver` pre-draw listener,
window insets / display cutout, `SharedPreferences` editor, `AlertDialog`
with EditText, ArrayAdapter, CheckBox, OnLongClick etc.

### badpixels (GPL-3.0-only) — GestureDetector missing

First unresolved call: `GestureDetector.<init>(GestureDetector$OnGestureListener)`.
Missing APIs: that constructor and `android.app.Activity.onOptionsItemSelected(MenuItem)Z`.
Uses a `res/layout-v17` variant of the layout; the base layout inflates and
the failure comes from `onCreate` before any tree is produced.

### bizzle (GPL-3.0-only) — ClassCastException, root cause not yet isolated

Launch fails with a bare `ClassCastException` (the VM throws it from
`check-cast` or from the boxed-wrapper argument check). The only `check-cast`
instructions on the launch path are the nine widget finds in
`MainActivity.initialize` (LinearLayout / EditText / LinearLayout / TextView /
LinearLayout / LinearLayout / SeekBar / TextView / TextView).

A synthetic probe APK built with the same layout (`LinearLayout` nesting with
the same ids and `background`/`padding`/`gravity`/`layout_margin`/`textSize`/
`textStyle`/`hint`/`max`/`progress` attributes, `EditText`, `SeekBar`,
`TextView`, plus the same listener registrations and `SharedPreferences`
reads) runs cleanly through `apkrun --tree`: every cast returns the expected
class (`SeekBar` inflation itself was verified working). So the CCE is in an
app-specific path not covered by the probe — most likely the theme/style from
the manifest or the `GradientDrawable` helper — and needs a Java stack trace
to pin down.

Missing APIs: `Activity.onOptionsItemSelected(MenuItem)Z`,
`EditText.getText()Editable`, `ListView.getCheckedItemPositions()`.

### textlauncher (MIT) — trampoline launcher activity

The launcher activity (`LauncherActivity`) is a trampoline: `onStart` calls
`startActivity(new Intent(this, Activity.class))` then `finish()`.
`Activity.startActivity`/`finish` are empty stubs, so the session stays on
`LauncherActivity`, which never called `setContentView` → `apkrun --tree`
reports `activity has no contentView`.

The real `Activity` calls `setContentView(R.layout.main)` and then
`PackageManager.queryIntentActivities` (launcher list) / `ResolveInfo.loadLabel`,
`SharedPreferences`, `ImageView.setVisibility`, `EditText` editing.
Missing APIs: `IntentFilter.addDataScheme(String)`.

### fileexplorer (GPL-3.0-only) — launcher intent has no action

`MainActivity.onCreate` reads `getIntent().getAction()` and immediately
compares it against `android.intent.action.GET_CONTENT` /
`OPEN_DOCUMENT`; the compiler emits a null check (`getClass()`) on the
result. The stubbed `Activity` has a default empty `Intent` whose action is
null (real Android delivers `ACTION_MAIN`), so the app NPEs before doing
anything.

After that guard the app would still need (missing APIs):
`TextView.getText()CharSequence`, `EditText.getText()Editable`,
`TextView.setWidth(I)V`, `FrameLayout.setForegroundGravity(I)V`,
`ClipboardManager.getText()/setText(CharSequence)`,
`ClipData.newRawUri(CharSequence,Uri)`, `ClipData$Item.getText()`,
`Environment.isExternalStorageManager()`.

## Blocker priorities (across the corpus)

1. **Default launcher Intent lacks ACTION_MAIN/CATEGORY_LAUNCHER.** Make the
   app's initial `Intent` carry `action = "android.intent.action.MAIN"` and
   `categories = [CATEGORY_LAUNCHER]`; fixes the immediate NPE in
   fileexplorer (and any app branching on `getIntent().getAction()`).
2. **`Activity.findViewById(android.R.id.content)` / decor view.** Give the
   inflated content root (or a wrapper container) the framework id
   `0x01020002` and make `Window.getDecorView()` return a real view.
   Fixes red_screen's launch NPE.
3. **Follow `startActivity` from the launcher activity.** `Activity.startActivity`
   is a no-op; a trampoline launcher (textlauncher) leaves the session on an
   activity with no content view. At minimum switch the session's content
   view/activity on `startActivity(Intent)` for internal targets.
4. **Common missing framework APIs** (each appears in more than one app and
   blocks at `onCreate`):
   - `TextView.getText()CharSequence` / `EditText.getText()Editable`
   - `View.setKeepScreenOn(Z)V`, `TextView.setHint(CharSequence)`,
     `View.onSizeChanged(IIII)V`, `TextView.setWidth(I)V`
   - `GestureDetector.<init>(OnGestureListener)` (needs stub class)
   - `ClipboardManager.getText()/setText()`, `ClipData.newRawUri`,
     `ClipData$Item.getText`, `Environment.isExternalStorageManager()`,
     `FrameLayout.setForegroundGravity`, `ListView.getCheckedItemPositions`,
     `Activity.onOptionsItemSelected(MenuItem)`, `IntentFilter.addDataScheme`,
     `Rect.intersects`, `Theme.resolveAttribute`
5. **Uncaught-exception stack traces.** `apkrun` only prints
   `uncaught exception <class>`; adding the Java stack (method/class) would
   have isolated bizzle's ClassCastException immediately, and makes every
   future real-APK triage much faster.

## Reproduction notes

- Raw run logs and dexdump output: `~/.capy/work/m7-apks/logs/`
  (`<apk>.out`/`.err`, `dexdump_<apk>.txt`, `framework_dexdump.txt`).
- Missing-API list computed by disassembling each `classes.dex` with
  `dexdump -d` and diffing referenced `Landroid/...` methods against
  `framework/android_stubs.dex`, walking each stub class's superclass chain.
- Synthetic SeekBar/attribute/listener probe: `~/.capy/work/m7-apks/probe_seekbar.py`.
- No Rust sources, Cargo manifests, or workflows were modified; the fixtures
  and fetch script are the only repository additions.
