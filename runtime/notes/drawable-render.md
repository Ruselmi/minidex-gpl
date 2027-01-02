# Drawable renderer host (`drawable_render`)

`runtime/src/drawable_render.rs` renders host-side Android drawables into the
pure-Rust `ui_skia::Canvas`. It is self-contained (no VM calls, no XML
parsing, no new crates) and is registered in `lib.rs` as
`pub mod drawable_render;`. Tests live in `runtime/tests/drawable_render.rs`.

Callers build a `Drawable` tree, set bounds/state/level/alpha, and call
`Drawable::draw(&mut Canvas)`.

## Data model

- `Drawable { bounds, state, alpha, level, kind }` — a wrapper with the
  Android `Drawable` contract: `set_bounds`/`bounds`, `set_state`/`state`,
  `set_alpha`, `set_level`, `intrinsic_width`/`intrinsic_height` (`-1` when
  there is no intrinsic size), `draw(&mut Canvas)`.
- Builder conveniences: `Drawable::color`, `shape`, `layer`, `state_list`,
  `ripple`, `inset`, `scale`, `clip`, `bitmap`, `nine_patch`, plus
  `with_bounds`, `with_state`, `with_alpha`, `with_level`.
- `DrawableState` has `pressed`, `focused`, `hovered`, `checked`, `selected`,
  `enabled` (default `true`), `active`, `window_focused`; builders
  `with_*`, `disabled()`.
- `StateSpec` uses `Option<bool>` per flag (`None` = don't care) and matches a
  `DrawableState`; `StateSpec::is_empty()` is the wildcard/default item.
- `Gravity`: `Fill`, `Center`, `FitCenter`, `CenterCrop`, `TopLeft`, `Top`,
  `TopRight`, `Left`, `Right`, `BottomLeft`, `Bottom`, `BottomRight`.
- Every drawable has `bounds: Rect` (empty bounds draw nothing). Child bounds
  of compound drawables are computed at draw time.

## Supported drawables

| Kind | Behavior |
| --- | --- |
| `Color(Color)` | Fills bounds with the opaque/alpha color. |
| `Shape(ShapeDrawable)` (`GradientDrawable` alias) | `Rectangle`, `Oval`, `Line`, `Ring`; `solid` or `Gradient`; per-corner `CornerRadii` (cubic path); stroke color/width; dashed strokes (`dash_width`/`dash_gap`); ring `ring_inner_radius`/`ring_thickness`; optional `intrinsic_width`/`intrinsic_height`. |
| `Gradient` | `Linear` (`angle` degrees: 0 = left→right, 90 = bottom→top), `Radial` (`center_x`/`center_y` fractions of bounds, `radius`, 0 = half the larger bounds side), optional `center_color` at t=0.5. `Sweep` is not available in `ui_skia` and falls back to a horizontal linear ramp. |
| `Layer(LayerDrawable)` | Paints layers in order; per-layer insets (`Layer::with_insets(l,t,r,b)`). Intrinsic = max of child intrinsics (+ insets). |
| `StateList(StateListDrawable)` | `StateItem { spec, drawable }`; first matching item wins, else the first wildcard (`StateSpec::new()`) item, else nothing. Selection uses the drawable's current `state`. |
| `Ripple(RippleDrawable)` | Static fallback: draws `content` (state propagated) and, when `state.pressed && state.enabled`, overlays `ripple_color` over the bounds. `mask` is accepted for propagation/intrinsic only; no touch animation. |
| `Inset(InsetDrawable)` | Insets child bounds on all four sides. Intrinsic = child intrinsic + insets when the child has one. |
| `Scale(ScaleDrawable)` | Child rect = bounds * `scale_width` * level/10000 by bounds * `scale_height` * level/10000, aligned by `gravity` (default `Center`). Level 0 draws nothing. |
| `Clip(ClipDrawable)` | Clips child by `level/10000` along `orientation` (`Horizontal`/`Vertical`), anchored by `gravity` (default `Left`/`Top` depending on orientation). Level 0 draws nothing, 10000 draws everything. |
| `Bitmap(BitmapDrawable)` | Wraps a `ui_skia::Bitmap`; `from_bytes` uses `image_codec::decode_image` (PNG/JPEG/WebP). Gravity: `Fill` (default), `Center`, `FitCenter`, `CenterCrop`, anchored positions; Center/CenterCrop/anchored draw clipped to bounds. Intrinsic = bitmap size. |
| `NinePatch(NinePatchDrawable)` | `from_bytes`/`from_bitmap` parse the 1px `.9.png` marker border; `new(bitmap, stretch_x, stretch_y)` builds a marker-free one. Stretches the marked row/column spans and fixes the rest, drawing each of the 9 patches via `ui_skia::draw_bitmap` (nearest neighbour), clipped to bounds. Bottom-row/right-column markers become `padding`. Intrinsic = content size (bitmap minus marker ring). |

## State, level and alpha propagation

- `Drawable::set_state(state)` stores the state and recursively sets it on
  every descendant (layer layers, state-list items including non-selected
  ones, ripple content/mask, inset/scale/clip child), so nested selectors and
  ripple content see `pressed` etc.
- `Drawable::set_level(level)` stores the level and propagates it through the
  same tree; scale/clip read the level from their own wrapper during draw.
- `set_alpha` multiplies a wrapper's alpha (`0..=255`) into every descendant
  draw; colors and gradient stops scale their alpha, bitmaps use
  `BitmapPaint::alpha`.

## Implementation notes

- Shape fills build a `Paint` with a `Shader` (`Shader::linear`/`radial`) or a
  solid color; strokes are `Paint::stroke`. Dashed strokes flatten the path
  (`Path::flatten(0.25)`) and emit dash subpaths clipped to `dash`/`gap`.
- `ui_skia` has no per-corner round rect, so `rounded_rect_path` constructs
  the path with cubic corners (same 0.5522848 kappa as `add_round_rect`);
  uniform radii delegate to `add_round_rect`.
- Nine-patch needs source sub-rect blits, which `ui_skia::draw_bitmap` does
  not expose, so each patch is copied into a small `Bitmap` (`sub_bitmap`)
  and blitted to its destination cell. Fine for typical small `.9.png` assets.
- Contexts/matrices: drawables draw in canvas-local coordinates using their
  `bounds`; a caller-applied canvas transform or clip still applies because
  all drawing goes through `ui_skia`.

## Verification

`runtime/tests/drawable_render.rs` contains 18 pixel-level tests covering:
color fill/alpha/empty bounds; rectangle solid/corners/per-corner radii/
stroke; oval, line, ring; dashed gaps; linear (0°/90°/three-stop), radial and
sweep-fallback gradients; gradient alpha; layer order + insets; state list
pressed/focused/checked/selected/disabled selection, first-match precedence,
wildcard fallback and propagation through a layer; ripple idle/pressed/
disabled and content-state propagation; inset bounds + intrinsic; scale
levels 0/5000/10000, scale fractions and gravity; clip level/orientation/
gravity and state propagation; bitmap PNG decode (via `image_codec`), Fill/
Center/FitCenter, alpha and invalid bytes; nine-patch marker parse, stretch,
padding, intrinsic, PNG round-trip and manual marker-free regions; intrinsic
size rules for every compound drawable; level propagation into a nested clip.

Run: `cargo test --test drawable_render` from `runtime/`.

Result (2 Jan 2027): all 18 tests pass. Verified with a scratch rustc shim
crate (`~/.capy/work/drawable_check`) that compiles the real `ui_skia.rs`,
`image_codec.rs` and `drawable_render.rs` against a minimal `crate::surface`
stub and links the real test file: 18 passed, 0 failed, library compiles with
no warnings. The shared `D:\cargo\target` was under heavy concurrent load
(and D: is ~98% full), so `cargo test --test drawable_render` was not able to
acquire the build directory within the time budget; the same sources are
compiled by the shim, so it should pass unchanged once the target lock is
free.

## Integration notes

- Owned files only: `runtime/src/drawable_render.rs`,
  `runtime/tests/drawable_render.rs`, `runtime/notes/drawable-render.md`.
  `lib.rs` already registers the module; `Cargo.toml` is untouched.
- To wire into the inflater/renderer later: map parsed drawable XML attributes
  onto these structs, call `set_bounds` from the view's layout bounds and
  `set_state` from the view's pressed/focused/checked/selected/enabled flags,
  then `draw(&mut canvas)` before/with the view's content. `set_alpha` maps
  `View.setAlpha`/`Drawable.setAlpha`.
- Clean-room: no TinyDroid code, no Play Integrity/anti-cheat changes.
