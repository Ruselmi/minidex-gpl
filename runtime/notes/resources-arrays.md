# Typed resource natives (arrays, colors, dimensions)

`Vm::try_resources_native` now serves the typed `resources.arsc` getters from
the same early-interception hook that already handled `getString`/`getText`/
`getInteger`/`getBoolean`/`getLayout` (both in host-side `Vm::call_method` and in
`invoke_dispatch` for Java callers). The receiver check accepts
`Landroid/content/res/Resources;` and `Landroid/content/Context;`, so calls on
an `Activity` receiver resolve too.

New natives (all take `(I)` plus the receiver in `args[0]`):

| method | proto | source |
| --- | --- | --- |
| `getStringArray` | `(I)[Ljava/lang/String;` | `Resources::string_array` |
| `getIntArray` | `(I)[I` | `Resources::int_array` |
| `getColor` | `(I)I` | `Resources::raw`, accepted when the resolved `data_type` is a `TYPE_INT_COLOR_*` (0x1c..=0x1f) |
| `getDimension` | `(I)F` | `Resources::dimension_raw` + `TypedValue.complexToDimension` |
| `getDimensionPixelSize` | `(I)I` | `Resources::dimension_raw` + `TypedValue.complexToDimensionPixelSize` |
| `getDimensionPixelOffset` | `(I)I` | `Resources::dimension_raw` + truncation |

Behaviour:

- Arrays are allocated as real VM array objects (`class` `[Ljava/lang/String;`
  / `[I`, `Object::array` payload). Array items that are `TYPE_REFERENCE` are
  followed by `res.rs` before boxing, so `@string/...`/`@integer/...` elements
  work.
- A missing id, or an id whose value is not of the requested kind (e.g.
  `getStringArray` on an int-array bag, `getColor` on a string), throws a
  catchable `Landroid/content/res/Resources$NotFoundException;` with a
  `detailMessage` naming the id.
- Dimension values use `DisplayMetrics` defaults for mdpi: density 1.0,
  scaled density 1.0, xdpi 160. `dp`/`sp` therefore convert 1:1, `pt` is
  `value * 160 / 72`, `in` is `value * 160`, `mm` is `value * 160 / 25.4`.
  `getDimensionPixelSize` rounds half away from zero and clamps a non-zero
  value that rounds to 0 to ±1; `getDimensionPixelOffset` truncates.
  Radix/mantissa decoding follows AOSP `TypedValue.complexToFloat`.

## Fixture

`scripts/build_res_array_apk.py` builds `tests/fixtures/res_array.apk` from
`tests/java_src/resarray` (javac --release 8 + D8 container v041). The
hand-built `resources.arsc` contains:

- type `string` (0x7f01): `app_name`, `greeting`
- type `array` (0x7f02): `words` (3 strings), `numbers` (5 ints), `alias_ints`
  (one `TYPE_REFERENCE` item), `names` (two string references)
- type `color` (0x7f03): `primary` `#FF1E88E5`, `accent` `#80FF0000`
  (`TYPE_INT_COLOR_ARGB8`)
- type `dimen` (0x7f04): `spacing` 16dp, `gap` 10px, `text_size` 14sp,
  `half` 1.5dp (`TYPE_DIMENSION`, radix 0 or 1)
- type `integer` (0x7f05): `answer` 42

The APK's `MainActivity.onCreate` reads the array/color/dimension natives
through the Java stub API and logs the result as
`I/ResArray: words=3:alpha:gamma nums=5:3:5 color=ff1e88e5 spacing=16 px=16 half=2`.

## Tests

`tests/android_resources_arrays.rs` launches `res_array.apk` via
`AppSession::launch`, fetches the `Resources` object from `getResources`, and
asserts:

- `getStringArray` on `words` and on the reference-only `names`; `getIntArray`
  on `numbers` and on the reference-only `alias_ints`.
- `getColor` returns the ARGB8 pack as the raw `int` (0xff1e88e5, 0x80ff0000).
- `getDimension` returns 16.0 / 10.0 / 14.0 / 1.5; `getDimensionPixelSize`
  returns 16 / 10 / 14 / 2 (half rounds up); `getDimensionPixelOffset` returns
  1 for 1.5dp and 16 for 16dp.
- The same values through the `Context` receiver (`activity`), plus
  `Context.getColor`.
- `NotFoundException` for every method on a missing id, on a wrong-kind id
  (array vs int array vs color vs dimension), and for `getStringArray` on a
  plain string id.
- The `onCreate` log line produced by the Java fixture.

Existing suites (`android_resources`, `resources_m3`, `android_layout`, ...)
are unchanged and still green.
