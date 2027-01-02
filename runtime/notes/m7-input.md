# M7.2 input & sensors (`runtime/src/input.rs`)

Status: implemented, self-contained (std-only, no VM dependency). Tests in
`runtime/tests/m7_input.rs` (17 tests, all green). `android.rs` / `vm.rs` were
not modified; `pub mod input;` was already wired in `lib.rs`.

## Touch

- `MotionEvent { action: MotionAction, action_pointer: Option<i32>, pointers: Vec<Pointer>, timestamp_ms: u64 }`
  - `MotionAction::{Down, Move, Up, Cancel}` with
    `from_android_action(i32)` / `android_action()`; Android pointer actions
    5/6/7 map to Down/Up/Move.
  - Constructors: `MotionEvent::down/move_to/up/cancel(pointer_id, x, y, t)`,
    `MotionEvent::cancel_all(t)`, and
    `MotionEvent::multi(action, action_pointer, pointers, t)` for multi-touch
    snapshots. Each event carries the full active pointer set; `Pointer { id, x, y }`.
- `Rect { left, top, right, bottom }` with half-open `contains(x, y)`.
- `TouchConfig { touch_slop, long_press_duration_ms, fling_min_velocity, pinch_slop }`
  (defaults: 8 px, 500 ms, 50 px/s, 0.01 scale).
- `TouchDispatcher`
  - Target routing: ordered rect list (`add_region(target, rect)`,
    `set_regions`, `clear_regions`; last added / topmost wins) or a custom
    `set_hit_test(|x, y| -> Option<u32>)` callback (callback takes precedence);
    `hit_test(x, y)` is public. The target is captured on the initial down and
    attached to every `GestureEvent` and `DispatchResult.target`.
  - `dispatch(MotionEvent) -> DispatchResult { target, event, gestures }`:
    raw event routing plus recognized gestures. Unknown/idle events return
    `target: None` and no gestures.
  - `advance(timestamp_ms) -> Vec<GestureEvent>`: gesture clock tick for
    stationary long-press (call periodically from `AndroidSession`); long press
    fires once, then the following up emits no tap.
  - `is_active()`, `active_target()`, `active_pointer_count()`,
    `cancel_sequence()`.
- `GestureKind` / `GestureEvent { target, pointer_id, timestamp_ms, kind }`:
  - `Tap { x, y }` — up within slop and before the long-press timeout.
  - `LongPress { x, y, duration_ms }` — stationary hold; emitted from move,
    `advance`, or on up if the timeout elapsed.
  - `Drag { start_x, start_y, x, y, dx, dy }` — per move beyond slop; `dx/dy`
    relative to the down point. A slow up after drag emits nothing further.
  - `Fling { x, y, velocity_x, velocity_y }` — on up when lift velocity
    (px/s, from the previous sample) reaches `fling_min_velocity` after a drag.
  - `Pinch { focus_x, focus_y, scale, span, initial_span }` — two-finger scale
    relative to the span when the second pointer went down; emitted on move
    when the scale changes by at least `pinch_slop`. Pointer up while another
    pointer remains keeps the sequence alive; pinched sequences never emit a
    tap/fling.
  - `Cancel` clears the active sequence without emitting a gesture.

### AndroidSession / VM integration

1. In the native `android.view.MotionEvent` bridge, translate
   `getActionMasked()` via `MotionAction::from_android_action`, pointer ids
   via `getPointerId`, and coords via `getX/getY` into `MotionEvent::multi`;
   use `getEventTime()` (or the session clock) as `timestamp_ms`.
2. Keep one `TouchDispatcher` per `AppSession` (or per root view) and call
   `dispatch` from the input injection entry point; apply `config` from
   `ViewConfiguration` / the device profile.
3. Route the raw event to the `target` view (`View.dispatchTouchEvent` /
   `onTouchEvent`) using the original pointer ids; gesture events can be
   forwarded to `GestureDetector`-style listeners or used by tests/scripts to
   synthesize taps, long-press, drags, flings, and pinches.
4. Call `dispatcher.advance(now_ms)` on session ticks so long-press fires
   even when only a down event was injected.
5. `click(view_id)` can stay as-is (direct `performClick`) or be layered on a
   down/up pair via `MotionEvent::down` + `up` once the view's bounds feed the
   region list.

## Keyboard

- `KeyCode` enum with Android `KeyEvent.KEYCODE_*` values: letters `A..Z`
  (29..54), digits `Zero..Nine` (7..16), `Enter` (66), `Del` (67),
  `ForwardDel` (112), `Space` (62), `Tab` (61), `DpadUp/Down/Left/Right`
  (19..22), `ShiftLeft/Right` (59/60), `CtrlLeft/Right` (113/114),
  `AltLeft/Right` (57/58), `Back` (4), `Escape` (111).
  `KeyCode::from_android(i32) -> Option<KeyCode>` / `android_code()`.
- `MetaState(u32)` bit set with `NONE`, `SHIFT_ON`, `SHIFT_LEFT_ON`,
  `SHIFT_RIGHT_ON`, `CTRL_ON`, `CTRL_LEFT_ON`, `CTRL_RIGHT_ON`, `ALT_ON`,
  `ALT_LEFT_ON`, `ALT_RIGHT_ON`; predicates `is_shift/is_ctrl/is_alt`,
  `insert/remove/with/contains`, and `|` / `&`.
- `KeyEvent { action: KeyAction::{Down, Up}, key_code, meta_state, timestamp_ms, repeat }`
  with `down/up`, `with_repeat`, `unicode_char()`.
- `key_to_char(KeyCode, MetaState) -> Option<char>`: lowercase letters,
  uppercase with SHIFT, US shifted digits (`1 -> !`, `0 -> )`, ...), space,
  `'\n'` for ENTER, `'\t'` for TAB; CTRL/ALT and DEL/DPAD return `None`.
- `InputEvent::{Key(KeyEvent), Text(String), Motion(MotionEvent)}` and
  `InputQueue` (FIFO): `enqueue`, `enqueue_key`, `enqueue_motion`,
  `commit_text`/`push_text`, `pop`, `peek`, `len`, `is_empty`, `clear`,
  `drain`, `iter`.
- `Keyboard`:
  - Tracks sticky SHIFT/CTRL/ALT from modifier key down/up; combines with
    each event's `meta_state`.
  - `handle_key(KeyEvent) -> KeyOutcome { event, text, handled }`: queues the
    key, commits printable chars / ENTER (`InputEvent::Text`), applies DEL as
    backspace and DPAD left/right as cursor movement.
  - `commit_text(&str)` inserts at the cursor and queues `InputEvent::Text`.
  - Editable buffer API: `text()`, `take_text()`, `cursor()`, `set_cursor`,
    `clear_text()`, `queue()`, `queue_len()`, `pop_event()`.
- VM integration: map Java `KeyEvent`/`InputConnection` calls
  (`commitText`, `deleteSurroundingText`) onto `Keyboard::commit_text` and
  `handle_key`; drain `InputQueue` into the session/event loop. Text commit
  is modeled both as a queued `InputEvent::Text` and as buffer content.

## Sensors

- `SensorType::{Accelerometer, Gyroscope, Magnetometer}` with `name()`,
  `default_interval_ms()` (20/20/40 ms), and `default_value()`:
  accelerometer static gravity `[0, 0, 9.81]`, gyroscope at rest `[0, 0, 0]`,
  magnetometer static field `[0, 30, -40]`.
- `SensorSample { sensor, x, y, z, timestamp_ms }` with `values()`,
  `magnitude()`.
- `SensorManager`:
  - `register_listener(sensor, interval_ms, callback: FnMut(&SensorSample)) -> ListenerId`
    (0 ms uses the sensor default); `unregister_listener(id)`,
    `listener_count()`, `listener_interval(id)`, `set_listener_interval(id, ms)`.
  - Simulated readings: `set_sensor_value(sensor, [x, y, z])`,
    `set_sample(sensor, x, y, z)`, `sensor_value(sensor)`.
  - Clock/sampling: `advance(delta_ms)` / `advance_to(timestamp_ms)` emit
    one sample per elapsed interval per listener (timestamped at the due
    time), invoke callbacks, and enqueue into a bounded (4096) sample queue;
    `poll_sample()`, `drain_samples()`, `pending_samples()`, `now_ms()`.
- VM integration: create one `SensorManager` in `AppSession`; the Java
  `SensorManager.registerListener` bridge allocates a `ListenerId` and a
  callback that posts the sample back into the VM/event loop
  (`SensorEvent.values`), `unregisterListener` calls `unregister_listener`,
  and the session tick drives `advance(delta_ms)`. `set_sample` lets tests
  inject gravity changes/shake events.

## Vibrator

- `Vibrator::new(has_vibrator: bool)` / `Default` (present).
  - `has_vibrator()`, `set_has_vibrator(bool)` (removing it cancels active
    vibration).
  - `vibrate(duration_ms) -> bool`: one-shot; 0 ms or no vibrator refuses.
  - `vibrate_pattern(pattern, repeat) -> bool`: Android-style alternating
    off/on pattern where `pattern[0]` is the initial off delay, odd indices
    are on segments; `repeat == -1` runs once, otherwise restarts at the
    given pattern index. All-zero/empty patterns are rejected.
  - `cancel()`, `is_vibrating()` (motor currently on), `is_active()` (pattern
    or duration still running, including off gaps), `remaining_ms()`,
    `pattern_index()`.
  - `advance(delta_ms)` steps durations/segments; exact end of a timed
    vibration stops it, pattern end either stops or wraps to `repeat`.
- VM integration: `Vibrator.vibrate(long)` / `vibrate(long[], int)` map to
  `vibrate` / `vibrate_pattern`; `cancel()` maps to `cancel`;
  `hasVibrator()` returns `has_vibrator()`; the session tick calls
  `advance(delta_ms)`. State is pure simulation (no hardware).

## Tests

`runtime/tests/m7_input.rs` covers:

- Touch: topmost region routing, custom hit-test callback + empty target,
  tap, long press via `advance` and via move, drag deltas, slow lift no
  fling, fling threshold config, slop config, pinch scale/focus/initial span
  and suppressed tap, cancel clearing the sequence.
- Keyboard: Android code round-trips, shift/shifted-digit/newline mapping,
  modifier tracking, text buffer insert/backspace/cursor/DPAD, CTRL
  suppression, commit text, queue ordering and FIFO.
- Sensors: static gravity defaults, sampling at interval boundaries,
  callbacks + queue, custom readings, listener unregister, multiple sensor
  streams, interval rescheduling, `advance_to` idempotence.
- Vibrator: duration, cancel, zero duration, missing-vibrator behavior,
  pattern transitions, initial delay, repeat wrap, invalid patterns.

Targeted command:

```
cd runtime && cargo test --test m7_input --lib -j 1
```
