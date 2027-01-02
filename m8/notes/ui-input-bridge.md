# M8 `ui_input_bridge` — desktop window input to `ViewTree` / `ui_canvas`

Files: `m8/src/ui_input_bridge.rs`, `m8/tests/m8_ui_input.rs` (no new
dependencies, no `m8/src/lib.rs` change — the module is already registered as
`pub mod ui_input_bridge`). Clean-room: no TinyDroid code; no Play Integrity or
anti-cheat behavior.

## What it provides

| Area | API |
|---|---|
| Coordinate transform | `Viewport` (`new`, `with_mode`, `with_scale_factor`, `resize`, `set_view_size`, `window_to_view`, `window_to_view_px`, `view_to_window`, `scales`, `offset`, `content_rect`, `contains_window`), `ScaleMode { Stretch, Fit, Fill }`, `RectF` |
| Events | `TouchEvent { phase, x, y, pointer_id, timestamp_ms }`, `TouchPhase { Down, Move, Up, Cancel }`, `ScrollEvent { x, y, delta_x, delta_y }`, `KeyInput { Text, Backspace, Delete, Enter, Back, Tab, ShiftTab, Up, Down, Left, Right, Home, End }` |
| Bridge | `InputBridge` (`new`, `with_config`, `viewport`, `set_viewport`, `config`, `add_view`, `views`, `set_focusable`, `hit_test`, `view_at_window`, `handle_touch`, `tick`, `register_scrollable`, `scroll_offset`, `handle_scroll`, `focused`, `request_focus`, `clear_focus`, `text`, `cursor`, `set_text`, `handle_key`, `set_label`, `clear_label`, `accessibility_label`, `accessibility_node`, `accessibility_nodes`) |
| Gesture config | `GestureConfig { long_press_ms: 500, double_click_ms: 300, touch_slop: 8.0 }` (view pixels) |
| App callbacks | `InputAction { Press, Click, DoubleClick, LongPress, Drag, DragEnd, Scroll, FocusChanged, TextChanged, TextInput, Submit, Enter, Back }` |
| Accessibility | `AccessibilityNode { id, role, label, bounds, focusable, focused, clickable, editable, value }`, roles `panel` / `text` / `button` / `text_field` |

All event coordinates are **logical window units** (winit `LogicalPosition`
style). `Viewport::scale_factor` multiplies them to physical window pixels
before fitting; pass `1.0` when the caller already delivers physical pixels.
`InputAction` coordinates are view-canvas pixels (floored).

## Coordinate transform

`Viewport::new(window_w, window_h, view_w, view_h)` defaults to `ScaleMode::Fit`
with `scale_factor = 1.0`.

- `Fit` (default): uniform `s = min(phys_w / view_w, phys_h / view_h)`, centered
  letterbox/pillarbox; `window_to_view` maps into the view even for the bars
  (negative or out-of-range view coords, so `hit_test` misses them).
- `Stretch`: independent x/y scale, offset 0.
- `Fill`: uniform `s = max(...)`, centered crop (negative offsets; the view
  canvas extends past the window; `content_rect` reports it in logical units).
- `scale_factor` is treated as logical -> physical DPI scale:
  `phys = window * scale_factor`, `view = (phys - offset) / s`,
  `scales()` returns view pixels per logical window unit (`sf / s`).
- `resize`/`set_view_size` recompute on the next mapping call; non-finite or
  non-positive scale factors fall back to `1.0`; zero sizes clamp to `1`.

## Pointer gestures (`handle_touch`)

State machine: idle or one `ActivePointer` (primary pointer id only; events
from other pointer ids while one is down are ignored — multi-touch is out of
scope).

- `Down`: hit-test at the view-space point (topmost rect, half-open edges like
  `Rect::contains`), emit `Press { view, x, y }`.
- `Move`: within `GestureConfig::touch_slop` stays a tap candidate; past the
  slop the pointer starts dragging (`Drag { view, dx, dy, x, y }` per move with
  the delta since the previous move). While held, not dragged, and
  `now - down_at >= long_press_ms`, emits `LongPress` once (either from
  `tick(now)` or lazily on the next move/up).
- `Up`:
  - dragged -> `DragEnd`, no click;
  - long press fired -> nothing;
  - moved past slop, or released on a different view than it pressed -> nothing;
  - otherwise a tap: focus handling first (`EditText` gets focus; any other
    view clears focus), then `tree.dispatch_click(down_x, down_y)` so the
    ViewTree's `clicks` counter is updated, and emit `Click { view, x, y }`
    with the up coordinates. If the same view is clicked again within
    `double_click_ms`, `DoubleClick` is also emitted and the sequence resets
    (triple click = click+double, then click).
- `Cancel`: drops the pointer (emits `DragEnd` if it was dragging), no click.
- `tick(now)` is meant to be called from the event loop timer/redraw so long
  press fires while the finger is still down.

## Scroll (`handle_scroll`)

1. Hit-test the pointer in view space (miss -> no action).
2. Pick the topmost view under the point registered with
   `register_scrollable(id, content_w, content_h)`.
3. Add `(delta_x, delta_y)` to the per-view offset, clamped to
   `[0, max(0, content - rect)]`; the action carries the **applied** `dx/dy` and
   the resulting `offset_x/offset_y`. Read back with `scroll_offset(id)`.
4. If nothing scrollable is under the point, emit `Scroll` with the hit view,
   zero deltas, and zero offsets (so the app can still react); no hit = no
   action.

## Keyboard, focus and text (`handle_key`)

- Focus state: `focused: Option<id>`. `Button` and `EditText` are focusable by
  default; other kinds opt in with `set_focusable`. `request_focus` rejects
  unknown or non-focusable ids. Focus changes emit
  `InputAction::FocusChanged { from, to }`.
- `Tab` / `Shift+Tab`: cycle focusable views in registration order (wrapping).
  Arrow keys move focus spatially (nearest focusable in that direction by
  weighted center distance; with no focus they behave like Tab).
- Focused `EditText` keeps a per-view edit buffer seeded from the registered
  view text on first focus (`set_text` can prefill it, `text(id)` reads it,
  `cursor(id)` returns the character cursor). `Text` inserts at the cursor,
  `Backspace`/`Delete` edit around it, `Left`/`Right` move the cursor,
  `Home`/`End` jump, all UTF-8 boundary safe. Every edit emits
  `TextChanged { view, text }`.
- `Enter`: focused EditText -> `Submit { view, text }`; focused other view ->
  activates it (`tree.dispatch_click` at the rect center + `Click`); nothing
  focused -> `Enter { view: None }`.
- `Back`: clears focus first (`FocusChanged` to `None`), then emits
  `InputAction::Back` for the app. `Backspace` on an empty EditText acts as
  `Back` (like dismissing an IME without leaving the field).
- `Text` with no editable focus emits `TextInput { view: focused, text }`.

## Android key events (`handle_key_event`)

`KeyEvent { action: KeyAction::{Down, Up}, keycode, meta_state, repeat_count,
timestamp_ms, text }` carries Android `AKEYCODE_*` keycodes (constants
exported next to `key_input_for_android_keycode`). On `Down` the bridge emits
`InputAction::KeyDown { keycode, repeat_count }` first and then applies the
semantic key (`key_input_for_android_keycode`, with a host-supplied `text`
override for printable keys). `repeat_count` is auto-incremented while the
same keycode stays down unless the event supplies one explicitly. On `Up` it
removes the pressed tracking and emits only `InputAction::KeyUp { keycode }`.
Mapped keys reuse the existing `handle_key` behavior; Ctrl/Alt combos emit only
the raw key event.

## IME text and visibility (`handle_ime`)

`ImeEvent::{Show, Hide, Compose(String), Commit(String), Cancel}` drives the
soft-keyboard state:

- `ime_visibility()` / `ime_visible()` report `ImeVisibility::{Hidden, Visible}`.
  `Show`/`Hide` emit `ImeVisibilityChanged { visible }` only on transitions.
  `Hide` cancels any active composition first.
- `Compose` (`setComposingText`) replaces the active composition region (or
  inserts at the cursor), updating the edit buffer and cursor and emitting
  `TextChanged` then `CompositionChanged { view, text, composing, start, end }`
  (character offsets). `composition()` returns the live
  `Composition { view, start, end, text }`.
- `Commit` (`commitText`) replaces the composition region (or inserts at the
  cursor) with final text, clears the composition, and emits `TextChanged`
  then `CompositionCommitted { view, text, committed }`.
- `Cancel` rolls the composing text back out of the buffer and emits
  `TextChanged` then `CompositionCancelled { view, text }`.
- Focus changes and `set_text` clear an active composition; a direct key
  press while composing finalizes the composition first
  (`CompositionCommitted` precedes the key's own actions).
- `AndroidInputEvent::{Key, Ime}` can be queued with `enqueue_input` and
  drained with `flush_input` in strict FIFO order (actions concatenated in
  input order); `handle_input_event` processes one event synchronously.

Dedicated tests live in `m8/tests/m8_ime_input.rs` (26 tests).

## Accessibility

`set_label(id, text)` is the content description. `accessibility_label(id)`
returns the content description if non-empty, else the live text (edit buffer
for edited views), else the view id. `accessibility_node(s)` returns role,
label, bounds, focusable/focused, clickable (Button/EditText), editable
(EditText), and `value` (live text; `None` when empty), with focus and text
reflecting the bridge's current state.

## Wiring (for `live_window` / launcher, not changed here)

- Build `Viewport::new(win_w, win_h, view_w, view_h).with_scale_factor(scale)`
  on resume/resize and `bridge.set_viewport(...)`.
- Register views with `bridge.add_view(&mut rt.hle.ui_tree, node)` (same order
  as `ViewTree::add_view`; the bridge mirrors ids/rects/kinds for hit-testing
  and focus because `ViewTree::views` is private).
- Map window events: `CursorMoved` -> `TouchEvent::Move` (+ `bridge.tick` in
  the redraw loop for long press), `MouseInput` left -> `Down`/`Up`,
  `MouseWheel` -> `ScrollEvent`, `KeyboardInput`/`Ime::Commit` -> `KeyInput`.
  `CursorMoved` positions are physical in winit, so use `scale_factor = 1.0`
  for those and translate `LogicalPosition` yourself if mixing.
- Drain the returned `Vec<InputAction>` into launcher/app callbacks
  (`Click`/`LongPress`/`Submit`/`Back`...) and re-render `rt.hle.ui_tree` using
  `bridge.text(id)` / `bridge.scroll_offset(id)` for edited text and scroll.

## Tests

`m8/tests/m8_ui_input.rs` (34 tests, no GPU/window needed):

- coordinate transform: Fit letterbox + roundtrip + content rect, hidpi
  `scale_factor`, Stretch, Fill, resize/set_view_size
- hit testing: topmost, half-open edges, outside, scaled-window mapping
- touch: tap -> Press/Click + ViewTree click counter, scaled-window click
  coordinates, miss, drag past slop (no click, `Drag`/`DragEnd`), movement
  within slop, release on another view, long press via `tick` and via late
  `Up` (click suppressed), drag prevents long press, double click within window,
  slow second click, different views never double, cancel, secondary pointer
  ignored
- scroll: accumulation, negative delta, clamp at both ends, horizontal clamp,
  non-scrollable target, miss
- keyboard/focus/text: click focuses EditText, Tab/Shift+Tab cycle and wrap,
  non-editable click clears focus, arrow spatial focus, unknown/unfocusable
  requests rejected, typing with cursor/Home/End/Backspace/Delete, empty
  Backspace -> Back, Enter submits EditText / activates Button / `Enter`
  pass-through, Back clears focus then reaches app, unfocused typing ->
  `TextInput`, UTF-8 editing (é, 漢, emoji), `set_text` prefill
- accessibility: default labels (text, id), content description override,
  roles/bounds/flags/values, focus and live text reflected, node order

All 34 pass against a stub `ui_canvas` built with `rustc --test` (the local
`gcc` is broken so `cargo test` cannot build `ring` here; the shared crate
build is verified on CI).

## CI expectations

The existing `M8 Hybrid CI` workflow (`m8-hybrid-ci.yml`) runs
`cargo test --no-fail-fast -- --test-threads=1` in `m8/` on Ubuntu and Windows,
so `m8_ui_input` runs automatically. The module only uses `std` and
`crate::ui_canvas`; it adds no dependencies, no features, and does not touch
`lib.rs`, `Cargo.toml`, or any peer file, so no workflow changes are needed.
