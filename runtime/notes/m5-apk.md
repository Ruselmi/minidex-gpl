# M5 end-to-end APK fixture

`scripts/build_m5_apk.py` builds `tests/fixtures/m5.apk` from
`tests/java_src/m5/com/example/m5/` (javac --release 8 against
`framework/android_stubs.jar`, D8 container v041). It combines the M4/M5
runtime surfaces into one app:

- **Manifest**: package `com.example.m5`, launcher `.MainActivity`.
- **Layout** (`res/layout/activity_main.xml`, binary AXML): vertical
  `LinearLayout` (id `0x7f030000`) with `TextView` `0x7f030001`
  ("M5 Initial"), `Button` `0x7f030002` ("Go") and `EditText` `0x7f030003`
  (hint "Enter name").
- **resources.arsc**: type 1 string (`greeting` "Hi-5", `hint`
  "Enter name"), type 2 layout (`activity_main`), type 3 id
  (`root`/`label`/`button`/`input`/`gauge`), type 4 `array` (string bag
  `words` = alpha/beta/gamma), type 5 `color` (`accent` `#FF1E88E5`),
  type 6 `dimen` (`gap` 16dp).

## MainActivity

`onCreate` calls `setContentView(0x7f020000)`, then:

- `getString(0x7f010000)` through the `Context` receiver, and
  `getResources().getString/getStringArray/getColor/getDimension/
  getDimensionPixelSize` through `Resources`.
- Draws a 16x12 `Bitmap`: `Canvas.drawColor(0xFF000000)` then
  `drawRect(0,0,8,12)` in the accent colour, reads pixels with
  `getPixels`, and logs the channel-sum checksum (37920) and first pixel
  (`ff1e88e5`).
- `ValueAnimator.ofInt(0,10)` with an update listener; `start()` runs the
  listener synchronously with fraction 1.0, giving 10.
- `Handler(Looper.getMainLooper()).post(lambda)`; runs synchronously and
  sets `"posted"`.
- Reflection: `Class.forName` + `getMethod("statusLine", int, String)` +
  `invoke` -> `7/Hi-5`.
- Lambda over a custom `Joiner` interface -> `lam:3`.
- Adds a programmatic custom `GaugeView` (id `0x7f030004`) to the root
  `LinearLayout`; it overrides `onMeasure` (60x24) and `onLayout` and logs
  both with tag `M5`.
- Click listener (anonymous `View.OnClickListener`) increments the click
  counter and updates the label to
  `click N input=seed hint=Enter name anim=10`, logging under `I/M5`.

Initial label text:

```
res=Hi-5 words=3:alpha color=ff1e88e5 gap=16/16 anim=10 post=posted refl=7/Hi-5 lam=lam:3 bmp=16x12 cs=37920 px=ff1e88e5
```

## Test

`tests/m5_apk.rs` launches the APK with `AppSession`, asserts manifest,
initial/click label text (two clicks), the `GaugeView` entry from
`measure_nodes` (60x24), the full `render_text` tree including the custom
view, a non-uniform `render_rgb` surface, a valid 240x160 `render_surface`
BMP, and the expected `I/M5:` log lines including the gauge callbacks.

## Runtime status

No runtime limitations blocked this fixture; every feature above ran as
written with the current stub framework (BMP/Canvas from M4, typed resource
natives, measure callbacks, and synchronous ValueAnimator/Handler posts).
