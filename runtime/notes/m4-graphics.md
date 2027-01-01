# M4 software Bitmap/Canvas backend

Pure-Java software rasterizer in the stub framework, so `android.graphics.Bitmap`
and `android.graphics.Canvas` actually draw into an `int[]` pixel buffer instead
of being no-ops. No `java.awt` and no VM natives were needed; everything is
plain Java in `framework/src/android/graphics/` and lands in
`android_stubs.dex` (rebuilt).

## Bitmap

- Backed by an ARGB `int[] pixels`; `createBitmap(w,h)`,
  `createBitmap(w,h,Config)`, `createBitmap(int[],w,h)`,
  `createBitmap(int[],w,h,Config)`, `createBitmap(Bitmap)` (copy),
  `createBitmap(Bitmap,x,y,w,h,Matrix,boolean)` (crop),
  `createScaledBitmap` (nearest neighbour), `copy`.
- `getWidth`/`height`/`width()`/`height()`, `getConfig`, `isMutable` (always
  true), `getPixel`/`setPixel` (out-of-bounds reads return 0, writes ignored),
  `getPixels`/`setPixels` (with offset/stride bounds checks), `eraseColor`
  (fills every pixel with the raw ARGB value).
- `recycle`/`isRecycled` flags only; the pixel array is kept so a recycled
  bitmap can still be inspected. `reconfigure` reallocates `pixels`.
- `getRowBytes` = width * config.getBytesPerPixel(); `getAllocationByteCount`
  = pixels.length * 4; `hasAlpha` defaults true and is settable. `density`
  and `premultiplied` are stored but only informational.

## Canvas

State: bitmap, `scaleX/scaleY`, `transX/transY`, integer clip rect
(`[clipLeft, clipRight) x [clipTop, clipBottom)`). `save`/`restore`/
`restoreToCount` push and pop all of it on a fixed 64-deep stack; `setBitmap`
resets state and the clip to the bitmap bounds.

Transforms: `translate`, `scale`, `scale(sx,sy,px,py)` (translate-scale-
translate) are matrix-free (axis-aligned scale + offset). `rotate`/`skew`/
`concat` stay no-ops. Shapes are evaluated in local coordinates from each
pixel centre (`(x+0.5-trans)/scale`), so non-uniform scale works and a zero
scale simply draws nothing.

Clip: `clipRect(Rect/RectF/floats/ints)` maps the rect into device space,
intersects it with the current clip and returns true when the clip is
non-empty. `getClipBounds`, `clipPath`, `clipOutRect`, `clipRect(...,Op)` and
`saveLayerAlpha` keep their previous stub returns so existing fixtures
(`framework_expand11`) are unchanged.

Painting:

- Colour is `paint.getColor()`, with an extra multiplier from
  `paint.getAlpha()` (clamped 0..255).
- Blending is source-over with non-premultiplied arithmetic on the raw ARGB
  ints: `srcA = srcAlpha * paintAlpha / 255`; if 0 nothing, if 255 the colour is
  stored as-is; otherwise `outA = srcA + dstA*(255-srcA)/255`,
  `outC = (srcC*srcA + dstC*(dstA*(255-srcA)/255)) / outA`. This is
  deterministic integer math shared by the JVM and the VM.
- `Style.FILL` fills, `Style.STROKE` strokes, `Style.FILL_AND_STROKE` does
  both. Stroke half-width is `max(strokeWidth, 1) / 2`; pixels with their
  centre inside the outer shape and outside the inner (shrunk) shape are
  painted. Fills use the pixel centre; `drawLine` samples integer pixel
  positions against the segment distance (`<= hw^2`), so a 1px axis-aligned
  line covers exactly one row/column.
- Implemented draws: `drawColor`, `drawRGB`, `drawARGB`, `drawPaint`,
  `drawPoint`, `drawLine`/`drawLines`, `drawRect` (coords, `Rect`, `RectF`),
  `drawRoundRect` (fill + stroke), `drawCircle` (fill + stroke),
  `drawOval` (fill + stroke), `drawArc` (delegates to oval fill),
  `drawText` (String/char[]/CharSequence).
- `drawPath` and `drawBitmap` remain no-ops (not in scope for M4).

## Text

`drawText` renders a built-in 5x7 bitmap font for ASCII digits, uppercase and
lowercase letters (case-insensitive, same glyphs), covering `A-Z`, `0-9`.
Space is blank; any other character draws a solid 5x7 cell. Glyph cell size is
`textSize / 7`, advance `6 * textSize / 7`, baseline at `y` (glyph top is
`y - textSize`), and `Paint.Align` LEFT/CENTER/RIGHT shifts the origin.
Glyph bits are drawn with the same `fillRectLocal` path as shapes, so they
obey transforms, clip and paint colour/alpha.

## Color

`parseColor` was already `#RRGGBB`/`#AARRGGBB`; added `colorToHSV(color, hsv)`
and `HSVToColor([alpha,] hsv)`. `parseColor` keeps returning BLACK for
malformed input as before.

## Tests

`tests/m4_graphics.rs` runs `tests/fixtures/m4_graphics.dex`
(`tests/java_src/m4_graphics/M4Graphics.java`) and compares against output
captured from the JVM on the same stub classes (`framework/android_stubs.jar`).
It asserts parseColor, HSV round-trip, bitmap create/copy/scale/get-setPixels/
recycle, rectangle fill/stroke, line widths, circle/oval/round-rect, translate/
scale/pivot, save/restore, clipRect return values and clipping, alpha blending
(paint alpha and colour alpha), and the 5x7 `A` glyph rows plus text scaling
and alignment.

Existing `android_surface`, `framework_expand*`, and other fixtures were
re-run against the rebuilt stub dex and stay green.

## Rebuild

From `runtime/framework`:

```
javac --release 8 -encoding UTF-8 -d out_stubs $(find src -name '*.java')
jar cf android_stubs.jar -C out_stubs .
java -Dcom.android.tools.r8.dexContainerExperiment=true \
  -cp "C:\Users\rusel\.capy\work\build-tools\android-37.0\lib\d8.jar" \
  com.android.tools.r8.D8 --min-api 37 --output <dir> android_stubs.jar
cp <dir>/classes.dex android_stubs.dex
```
