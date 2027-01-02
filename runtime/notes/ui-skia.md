# ui_skia: pure-Rust software 2D canvas

`runtime/src/ui_skia.rs` adds a dependency-free, Skia-style 2D renderer that
paints into its own RGBA8888 surface. It does not depend on the Android VM or
any external crate; `runtime/src/lib.rs` already declares `pub mod ui_skia;`.

## Surface and readback

- `Canvas::new(w, h)` (transparent) or `Canvas::with_color(w, h, color)`.
- Pixels are straight-alpha RGBA, row-major, top-left origin; `clear`,
  `pixel`, `pixels_rgba`, `to_rgba`.
- `to_surface()` alpha-composites over white and returns the existing
  `surface::Surface` (RGB888); `to_png()` uses `Surface::to_png()` and
  `write_png(path)` writes it. No new PNG encoder was added.

## Geometry, paint and blending

- `Color` (RGBA helpers/constants), `Point`, `Rect`, `Matrix` (2D affine with
  inverse and uniform scale factor).
- `Path`: `move_to`, `line_to`, `quad_to`, `cubic_to`, `close`, `add_rect`,
  `add_round_rect`, `add_oval`, `add_circle`, `add_path`, `flatten(tol)`.
  Quadratic/cubic curves are adaptively subdivided (de Casteljau, flatness
  test, depth cap 16), so flattening stays within the requested tolerance.
- `Paint { color, style (Fill/Stroke), stroke_width, anti_alias, shader,
  blend }` with `Paint::fill(color)`, `Paint::stroke(color, width)` and
  `with_shader` / `with_blend` / `with_antialias` builders.
- `BlendMode`: Clear, Src, Dst, SrcOver, DstOver, SrcIn, DstIn, SrcOut,
  DstOut, SrcAtop, DstAtop, Xor, Plus, Multiply, Screen. Compositing is done
  with premultiplied float math and un-premultiplied back to RGBA bytes.

## Drawing, antialiasing and clipping

- `draw_rect`, `draw_round_rect(rect, rx, ry, paint)`, `draw_circle`,
  `draw_oval`, `draw_line`, `draw_path` (fill or stroke per `paint.style`),
  `fill_path`, `stroke_path`.
- Fills flatten the path, map it through the current matrix, and compute
  nonzero winding coverage with 4x4 supersampling per pixel (single center
  sample when `anti_alias == false`). Strokes use a distance-to-segment field
  with round caps/joins; width is local `stroke_width` times
  `sqrt(|det(matrix)|)`.
- Clipping: `clip_rect`, `clip_path` intersect a per-pixel `f32` coverage mask
  (antialiased, path clipping supported); clip is part of the saved state and
  `clip_bounds()` reports the remaining active pixel box.
- Transforms and state: `save`, `restore`, `restore_to_count`, `save_count`,
  `translate`, `scale`, `rotate`, `concat`, `set_matrix`, `reset_matrix`,
  `matrix`. `save` snapshots both matrix and clip mask. `restore` on an empty
  stack is a no-op.

## Gradients

`Shader::linear(start, end, stops)` and `Shader::radial(center, radius,
stops)` with `ColorStop { offset, color }`. Gradients are sampled in local
(pre-transform) coordinates, so canvas transforms and clipping apply. Out-of-
range `t` clamps to the first/last stop.

## Text

Built-in 5x7 bitmap font (ASCII 0x20..=0x7E, `?` fallback) implemented inside
`ui_skia` (same glyph table as the legacy `surface::Surface` font). `draw_text`
renders each lit glyph cell as a vector rectangle through `fill_path`, so AA,
transforms, clipping, shaders and blend modes all apply. `scale` is the size of
one font pixel in local units (1.0 => 7 px tall, 6 px advance). Multi-line `\n`
is supported (9*scale line pitch). `text_width(text, scale)` /
`text_height(scale)` give metrics; `draw_text` returns the widest-line advance.

## Bitmaps

- `Bitmap { width, height, pixels }` RGBA8888 with `new`, `from_color`,
  `from_rgba` (length checked), `pixel`, `set_pixel`.
- `draw_bitmap(bitmap, dst_rect, &BitmapPaint)` blits nearest-neighbour into
  the destination rectangle with options `alpha` (multiplies source alpha),
  `rotation` (radians about the center of `dst`), and `blend`. Canvas
  transform, clip mask and other state apply as usual.

## Verification

`runtime/tests/ui_skia.rs` contains 17 integration tests:
- crisp rect fill/off-canvas clipping, AA fractional coverage vs AA-off;
- circles, rounded rects, stroke lines (round caps) and stroke rect;
- path triangle fill, quadratic/cubic flattening, closed subpath behavior;
- rect/path clipping, save/restore including `restore_to_count`;
- translate/scale/rotate transforms and gradient-under-transform;
- linear/radial gradients;
- SrcOver, Clear, Src, Plus, Multiply, DstOut blending;
- 5x7 text metrics, glyph pixels, scale, multiline, clip/transform;
- bitmap scaling, alpha, 90-degree rotation, transform + clip;
- RGBA readback, `to_surface` compositing over white, PNG chunk presence.

Local run: all 17 tests pass. The shared `D:\cargo\target` was 100% full during
concurrent builds, and a later `cargo test --test ui_skia` on the real crate
stopped on an unrelated in-progress module in the shared lib (a missing `Value`
variant) while `ui_skia.rs` itself compiled cleanly. To verify without that
blocker, the same `ui_skia.rs` and `runtime/tests/ui_skia.rs` were compiled
directly with `rustc` against a tiny scratch shim crate (`~/.capy/work/ui_skia_check`)
that mimics `crate::surface` (same three public fields plus `to_png`); all 17
tests pass there. Re-run `cargo test --test ui_skia` in `runtime/` once the
shared lib and disk space settle.

## Integration notes

- `lib.rs` already has `pub mod ui_skia;`, no other edits are needed.
- No external dependencies, no changes to `Cargo.toml`/`Cargo.lock`, and no
  TinyDroid code were used.
- Legacy `surface::Surface` remains RGB888; use `Canvas::to_surface()` /
  `to_png()` when an existing snapshot path expects that type.
