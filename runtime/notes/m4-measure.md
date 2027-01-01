# M4 View measure/layout pass

`src/measure.rs` implements a heuristic measure/layout pass for the stub View
tree. It walks the tree with `Vm::call_method` the same way `render` does.

## API

- `measure_tree(vm, root, width, height) -> Result<Rect, String>`: returns the
  root rect, whose width/height are always the requested window size.
- `measure_nodes(vm, root, width, height) -> Result<LayoutResult, String>`:
  returns the root `Rect` plus every non-GONE view in pre-order as
  `LayoutNodeInfo { class, id, left, top, width, height, depth }`; `left`/`top`
  are absolute coordinates relative to the root.

## Heuristics

Per view it reads:

- Layout params via `getLayoutParams()` (fields `width`, `height`, margins, and
  `weight`), plus the inflater fallback fields (`layoutWidth`, `layoutHeight`,
  `layoutWeight`, `marginLeft`, ...). `MATCH_PARENT = -1`, `WRAP_CONTENT = -2`.
  Field lookup accepts both plain keys and interpreter keys
  (`Landroid/view/ViewGroup$LayoutParams;->width:I`).
- Padding via direct `paddingLeft/Top/Right/Bottom` fields when present, then
  the `getPadding*` getters.
- Orientation via `getOrientation()` (0 horizontal, 1 vertical). A class
  without it (FrameLayout, plain ViewGroup) is treated as overlapping children
  at the padding origin.
- Children via `getChildCount()` / `getChildAt(i)`; GONE children are skipped.
- Text intrinsic size for `getText()` views: `textSize` (`getTextSize()`,
  default 14) gives ~0.6em per character and 1.4em line height. A stub float
  getter that surfaces raw IEEE bits as `Value::Int` is decoded back to a float.

Sizing:

- Explicit layout params win; MATCH_PARENT takes the available parent content
  area; WRAP_CONTENT is the intrinsic text size for leaves, or the children's
  stacked extents plus padding for containers (clamped to available space).
- LinearLayout vertical stacks heights + margins, horizontal stacks widths.
- Positive `weight` children are re-measured after fixed children take their
  base size: the remaining axis space is distributed proportionally to weight.
- Positions: vertical cursor advances by margin-top + height + margin-bottom;
  horizontal by margin-left + width + margin-right; both start at the parent's
  padding origin. MATCH_PARENT children are tightened to the parent's final
  size when the parent wraps.

## Tests

`tests/m4_measure.rs` covers:

- `tests/fixtures/demo.apk`: root rect equals requested 320x480; TextView
  "Hello from minidex" and Button "Tap me" have positive text-derived sizes and
  the button is stacked directly below the label.
- `tests/fixtures/layout_demo.apk`: inflated layout measures through the same
  path.
- Horizontal stacking left-to-right, vertical margins/padding offsets,
  vertical and horizontal weight distribution, GONE children, and null-root
  error reporting.

Passing with `cargo test --test m4_measure --test render --test android_layout`
(8 + 3 + 2 tests).
