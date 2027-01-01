# M4 software window surface and snapshot output

`src/surface.rs` turns the stub View tree into a real RGB framebuffer using the
measure/layout pass, and encodes it as a 24-bit BMP (or binary PPM). No new
crates, no VM natives, no framework changes.

## API

- `render_rgb(vm, root, width, height) -> Result<Surface, String>`: paint the
  tree into an RGB888 `Surface { width, height, pixels }`.
- `render_surface(vm, root, width, height) -> Result<Vec<u8>, String>`: same,
  encoded as a 24-bit bottom-up BMP (`"BM"`, 54-byte BITMAPINFOHEADER, 4-byte
  padded rows, BGR order).
- `write_bmp(path, vm, root, width, height) -> Result<(), String>`: writes the
  BMP, or a P6 PPM when the path ends in `.ppm`.
- `Surface::to_bmp` / `Surface::to_ppm` expose the encoders directly, and
  `Surface::fill_rect` / `stroke_rect` / `draw_text_clipped` do the painting.
- `DEFAULT_WIDTH = 480`, `DEFAULT_HEIGHT = 800` (used by `apkrun --snapshot`).
- Sizes must be `1..=8192`; anything else is an error.

## Compositing

1. `measure::measure_nodes(vm, root, w, h)` produces the layout rectangles.
2. A parallel pre-order walk (`collect_texts`) reads each view's text with
   `getText()` (String then CharSequence prototypes) and falls back to
   `getHint()` for empty EditTexts. It skips GONE children exactly like the
   measure pass, so its entries line up 1:1 with `LayoutResult::nodes`.
3. The framebuffer starts filled with the window background `#F4F4F4`.
   Nodes are painted in pre-order (root first), so children draw over parents
   and are clipped to the framebuffer bounds.
4. Every view is a filled rectangle with a 1px inset border:

   | class | fill | border | text |
   |---|---|---|---|
   | TextView | `#FFFFFF` | `#BDBDBD` | `#212121` |
   | Button / ImageButton | `#4285F4` | `#195AB4` | `#FFFFFF` |
   | EditText (+ AutoComplete) | `#FFFFFF` | `#3F51B5` | `#212121` |
   | CheckBox / RadioButton / Switch / ToggleButton | `#FFFFFF` | `#BDBDBD` | `#212121` |
   | ImageView | `#CFD8DC` | `#90A4AE` | `#212121` |
   | ProgressBar / SeekBar / RatingBar | `#E0E0E0` | `#9E9E9E` | `#212121` |
   | ListView / RecyclerView / ScrollView / ViewPager / Spinner | `#FAFAFA` | `#D0D0D0` | – |
   | `*Layout`, `*ViewGroup`, plain `View` | none | `#D0D0D0` | – |
   | anything else | `#E8E8E8` | `#9E9E9E` | `#212121` |

   The root node (depth 0) is only filled, never bordered, so the window edge
   stays clean.
5. Text uses a built-in 5x7 bitmap font (printable ASCII 0x20..0x7E, one byte
   per column, bit 0 = top row; other chars render as `?`). Only the first
   line of a label is drawn. Scale is 2 when the view is at least 16px tall and
   the text fits its width, else 1. Button text is horizontally centred, other
   text is left-aligned with a 4px inset; both are vertically centred and
   clipped to the view's inner rect.

## Verification

- `tests/m4_surface.rs` checks the `apkrun --snapshot` output (file exists,
  `"BM"` magic, 24/32-bit header with nonzero dimensions, >1000 bytes, file
  size matches the header) and calls `render_rgb`/`render_surface` on the
  `layout_demo.apk` root, asserting the dimensions and that the frame is not a
  uniform color (label pixels differ from the window background).
- A hand-checked 240x160 render of `layout_demo.apk` shows the white
  "Layout Hello" label and a blue "Press" button with legible glyphs.
