# Real F-Droid APK corpus — launch fixes

Follow-up to `notes/m7-real-apks.md`. All six `tests/fixtures/open_*.apk`
fixtures now launch their launcher Activity and render a view tree through
`apkrun --tree` (previously all six failed at launch).

| fixture | before | after |
| --- | --- | --- |
| `open_red_screen` | NPE in `onCreate` after `setContentView` | launches; `LinearLayout` |
| `open_signboard` | `unresolved method View.setKeepScreenOn` | launches; custom view renders |
| `open_badpixels` | `unresolved method GestureDetector.<init>` | launches; title/subtitle views render |
| `open_bizzle` | launched (form layout renders) | unchanged |
| `open_textlauncher` | `activity has no contentView` (trampoline) | switches to `ademar.textlauncher.Activity`; `ListView` renders |
| `open_fileexplorer` | NPE `getAction()` on null action | launches; main layout renders |

Run from `runtime/`:

```
cargo run --bin apkrun -- tests/fixtures/open_<name>.apk --tree
```

## Runtime-side fixes

All in owned runtime sources (`src/vm.rs`, `src/android.rs`); no framework
stub source or resource was changed.

1. **Default launcher Intent** (`android.rs`): `AppSession::launch_inner`
   always builds an `Intent` with `action = android.intent.action.MAIN` and
   `category = android.intent.category.LAUNCHER` and installs it via
   `setIntent` before `onCreate` (previously only created an Intent when
   extras were supplied, and even then without action/category). Fixes
   `fileexplorer`'s `getIntent().getAction()` null check and apps that branch
   on the launch action.
2. **`Activity.findViewById(android.R.id.content)`** (`vm.rs` host native):
   returns the activity's inflated `contentView` for `0x01020002`, mirroring
   real Android's decor content container. Fixes `red_screen`'s NPE.
3. **`Dialog.setContentView(int)` / `Dialog.findViewById`** (`vm.rs` host
   natives): inflates the layout resource into the dialog's `contentView`
   (same inflater as `Activity.setContentView`) and resolves ids through it.
   The stub previously left `Dialog.contentView` null. Fixes
   `fileexplorer`'s dialog setup (`Rename`, `Create folder`, etc.).
4. **In-app `startActivity(Intent)` trampolines** (`vm.rs` + `android.rs`):
   explicit intents whose target class exists in the APK are recorded as a
   pending launch; `AppSession::launch_inner` follows up to 8 hops after the
   initial `onResume`, creating the target Activity, setting its intent and
   running its `onCreate`/`onStart`/`onResume`. The session's
   `activity`/`activity_class` then point at the started Activity.
   External components keep the existing platform/stub behaviour. Fixes
   `textlauncher`.
5. **Uncaught exception stack traces** (`android.rs`): `fault_to_string`
   appends the VM-captured Java frames (`\tat Class.method(Unknown Source)`)
   from the exception's `stackTrace`, so launch failures include the throw
   site (used to locate `fileexplorer`'s NPE in `MainActivity.onCreate`).
6. **Missing framework API fallbacks** (`vm.rs`, only reached when the
   bundled Java stub does not resolve the method): `View.setKeepScreenOn`,
   `View.onSizeChanged`, `TextView.setWidth`, `TextView.setHint`,
   `TextView.getText()CharSequence`, `EditText.getText()Editable`,
   `TextView.getEditableText`, `Rect.intersects`, `Theme.resolveAttribute`
   (false), `Activity.onOptionsItemSelected` (false),
   `GestureDetector` constructors + `SimpleOnGestureListener.<init>` +
   `onTouchEvent`, `Environment.isExternalStorageManager`,
   `FrameLayout.setForegroundGravity`, `ListView.getCheckedItemPositions`,
   `IntentFilter.addDataScheme`, `ClipData.newRawUri`/`Item.getText`,
   `ClipboardManager`/`android.text.ClipboardManager` get/setText, and
   `Context.getSystemService("power")` returning a `PowerManager`.
   `EmptyActivity/App` window/input paths that depended on these now return
   sensible values instead of `unresolved method`.
7. **Diagnostics**: `Activity.findViewById` / `Dialog.findViewById` log a
   `W/MINIDEX` line when an id resolves to null; `startActivity` logs its
   target component.

## Tests

`tests/open_corpus_fix.rs` launches each of the six fixtures, asserts the
expected rendered tree, and covers the default MAIN/LAUNCHER intent plus
Java stack frames in uncaught-exception errors. Existing tests are
unchanged.

## Remaining gaps (not blocking launch)

- `signboard`/`textlauncher` interactive flows (dialogs, list adapters,
  clipboard paste) still rely on stubs for UI callbacks.
- `fileexplorer` renders an empty `LinearLayout#0x7f030005` until its
  background `Runnable` populates it; list directory enumeration runs through
  the stub `File` API.
- `GestureDetector.onTouchEvent` is a no-op (returns `false`), so swipe
  gestures in `badpixels` do not change state yet.
