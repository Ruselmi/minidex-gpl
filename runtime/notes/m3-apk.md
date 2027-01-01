# M3 APK fixture (`tests/fixtures/m3.apk`)

End-to-end Android 17 (SDK 37) fixture built from scratch by
`scripts/build_m3_apk.py`:

- `AndroidManifest.xml` — binary AXML, package `com.example.m3`, launcher
  `.MainActivity` (MAIN/LAUNCHER).
- `classes.dex` — `javac --release 8` against `framework/android_stubs.jar`
  plus D8 (`--min-api 37`, container v041).
- `resources.arsc` — minimal ResTable with three types:
  - `string`: `0x7f010000` -> `"Hello from res"`, `0x7f010001` -> `"Type here"`
  - `layout`: `0x7f020000` -> `res/layout/activity_main.xml`
  - `id`: `0x7f030000` root, `0x7f030001` label, `0x7f030002` button,
    `0x7f030003` input
- `res/layout/activity_main.xml` — binary AXML: `LinearLayout` root with
  `TextView` (text `M3 Initial`), `Button` (text `Run`) and `EditText`
  (input id `0x7f030003`, `android:hint="Type here"`). The AXML resource map
  covers `id`/`orientation`/`text`/`hint`.

## What `MainActivity` exercises

1. `setContentView(0x7f020000)` and `findViewById` for label/button/input.
2. `Resources.getString(0x7f010000)` and `getString(0x7f010001)` from arsc
   (greeting and EditText hint); also `input.setText("seed")` and `getText()`.
3. `Bundle.putInt("clicks", 4)` / `getInt("clicks", -1)` — initial click
   count is 4.
4. Reflection: `Class.forName("com.example.m3.MainActivity")`,
   `getMethod("statusLine", int.class, String.class)`, `Method.invoke(this, ...)`.
5. Lambda: custom `Formatter` interface implemented with `(n, s) -> n + ":" + s`,
   plus lambdas passed as `Runnable` to `Handler.post` and `new Thread(...)`.
6. `Handler`/`Looper`: `new Handler(Looper.getMainLooper()).post(runnable)`
   (the stub Looper runs the task inline while not looping).
7. `Thread` start/join: worker sets a captured array slot to 41.
8. `try/catch`: throws and catches `IllegalStateException`.
9. `String.format` builds the initial label text and the click text; each is
   written to the TextView and to `Log.i("M3", ...)`.

Initial label text (also the first log line):

```
Hello from res clicks=4 refl=2/Hello from res lambda=3:ok post=posted thread=42 catch=1
```

Clicking the button increments `clicks` (5, 6, ...) and formats
`click N input=seed hint=Type here`.

## Test

`tests/m3_apk.rs` launches `AppSession`, asserts manifest package/activity,
initial label/button/input texts, EditText hint, the full render tree
(including `hint="Type here"` on the EditText node), click updates to text
and render tree, and the emitted `I/M3: ...` log lines.

Run:

```
python scripts/build_m3_apk.py
cargo test --test m3_apk
```

## Notes / observations

- The layout inflater gained `android:hint` support (concurrently, while this
  fixture was being added): the EditText node renders as
  `EditText#2130903043 hint="Type here" "seed"`. `MainActivity` still calls
  `input.setHint(getString(0x7f010001))` after inflation, so the hint is
  validated both through the layout attribute and the resource string.
- No runtime bugs were hit; the only failures during bring-up were the test's
  own wrong click-count expectation (clicks starts at the Bundle value 4,
  not 0).
