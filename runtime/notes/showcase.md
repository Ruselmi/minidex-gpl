# Showcase APK fixture

`tests/fixtures/showcase.apk` is a richer end-to-end Android 17 (SDK 37)
fixture built from scratch by `scripts/build_showcase_apk.py` (same binary
manifest / resources.arsc / layout AXML approach as
`scripts/build_layout_fixture.py`).

## What it exercises

- Package `com.example.showcase`, launcher `.MainActivity`, label `Showcase`.
- Layout `res/layout/activity_main.xml` (`0x7f020000`): `LinearLayout`
  (`0x7f030000`) holding `TextView` (`0x7f030001`, initial text `Showcase`)
  and `Button` (`0x7f030002`, text `Go`).
- `MainActivity.onCreate`:
  - `ArrayList` of three tags and `HashMap` of weights, read back via `size()`
    and `get("beta")`.
  - `org.json.JSONObject`: insertion-order JSON with `count`, `total`, `tags`,
    `weight`, `clazz`; checked `JSONException` handled with try/catch.
  - `String.format` for the initial label text.
  - `Math.max` / `Math.abs` feeding a `switch (int)` returning a tag string
    (`case 1/2/3/default`).
  - `long` arithmetic (`10000000000L + count * 3L` then `/ 4L` plus 5) so the
    total is `2500000005` initially.
  - Reflection: `getClass().getName()` -> `com.example.showcase.MainActivity`.
  - Saved state: `savedInstanceState.getInt("clicks", 0)`,
    `putInt("clicks", start + 1)`, then read back and decremented; the
    `AppSession::launch` fresh Bundle yields a cold start at 0.
- Button listener increments the counter, adds `3L` to the total, rebuilds the
  JSON, sets the TextView text to
  `click N total=T {"count":N,...}` and logs the same string with
  `Log.i("Showcase", ...)`.
- Initial label text:
  `ready clicks=0 tag=triple total=2500000005 {"count":0,"total":2500000005,"tags":3,"weight":5,"clazz":"com.example.showcase.MainActivity"}`
- After clicks: total `2500000008`, `2500000011`.

## Build

```
python scripts/build_showcase_apk.py
```

Uses `javac --release 8` against `framework/android_stubs.jar` and D8
(`--min-api 37`, `-Dcom.android.tools.r8.dexContainerExperiment=true`) to emit
a `dex\n041` container. The `android-37.0` D8 build-tools are located under
`~/.capy/work/build-tools` (or `D8_JAR` / `ANDROID_HOME`).

## Test

`tests/showcase_apk.rs` (`cargo test --test showcase_apk`) launches
`AppSession`, checks package, button and initial label text, the render tree
(`render_text` escapes `"` as `\"`), two button clicks, and the `I/Showcase:`
log lines.

Result: 1 passed. No runtime source changes were needed; every feature in the
fixture worked on the first run.
