# IME keyboard and text input engine (`runtime/src/ime_input.rs`)

Status: implemented, self-contained (`std` only, no VM or `input.rs` dependency).
Tests in `runtime/tests/ime_input.rs` (35 tests). `lib.rs` already registers
`pub mod ime_input;`; no other files were touched. Clean-room implementation
from the Android `InputConnection` / `EditorInfo` / soft-keyboard contract.

Offsets everywhere are **UTF-16 code units** (what Android's `Editable` /
`InputConnection` use). Inputs are snapped to Unicode scalar boundaries so a
surrogate pair is never split.

## Editing buffer and InputConnection

- `TextRange { start, end }` — half-open; `normalized()` orders reversed
  selections, `len()`, `is_empty()`, `clamp(len)`, `contains(offset)`.
  `TextChange { before, after, selection, composing }` snapshots one edit.
- `EditBuffer` — `text`, selection (`selection_start/end`, stays reversed if
  set that way), caret (`cursor()` = selection end), composing span.
  - `set_text` (cursor to end, composing cleared), `set_selection`, `set_cursor`,
    `select_all`, `move_cursor_left/right/home/end` (step over whole scalar
    values; a selection collapses to its start/end first).
  - `replace_range(range, replacement)` remaps the selection and shifts a
    composing span when the edit is disjoint, or clears it on overlap.
  - `insert_text`, `delete_selection`, `delete_backward`, `delete_forward`,
    `delete_surrounding(before, after)` (selection deleted too; caret lands at
    the start of the removed range), `delete_surrounding_code_points`.
  - `slice`, `text_before_cursor(n)`, `text_after_cursor(n)`, `set_composing_region`,
    `finish_composing`.
- `InputConnection::new(EditorInfo)` / `with_text(info, text)` — Android-like
  methods, each returning the Android `bool` where applicable:
  - `set_text`, `commit_text(text, new_cursor_position)`,
    `set_composing_text(text, new_cursor_position)`,
    `set_composing_region(start, end)`, `finish_composing_text` (returns whether
    a span was active), `delete_surrounding_text(before, after)`,
    `delete_surrounding_text_in_code_points`, `set_selection`, `set_cursor`,
    `select_all`, `get_selected_text`, `get_text_before_cursor/after_cursor`.
  - Cursor semantics: `new_cursor_position > 0` → `inserted.end + n - 1`
    (1 = end of inserted text); `<= 0` → `inserted.start + n` (0 = before the
    inserted text), clamped. `commit_text` replaces the composing region when
    one exists (Android behaviour), otherwise the selection; `set_composing_text`
    does the same and marks the inserted range composing.
  - Hardware keys: `send_key_event(KeyEvent)` — Enter/Tab/letters/digits insert
    text (clearing composing), Del/ForwardDel delete, DpadLeft/Right and
    MoveHome/End move the caret and finish composing, Escape finishes
    composing, Ctrl/Alt-modified keys return `false` (left to the app), Up
    events only notify listeners. `KeyCode::from_android/to_android` map Android
    `KEYCODE_*` values (letters 29..54, digits 7..16, Enter 66, Del 67, …).
  - Editor actions: `perform_editor_action(ImeAction)` notifies listeners and
    returns `false` only for `Unspecified`.
  - Clipboard: `copy`, `cut`, `paste` on the connection (using its embedded
    `Clipboard`), plus `Clipboard::copy_from/cut_from/paste_into(&mut EditBuffer)`
    for buffer-level use. Empty text never enters the clipboard.
  - Focus: `focus()`, `clear_focus()`, `is_focused()` (clears composing and
    notifies on change). Listener registration: `add_listener`,
    `clear_listeners`, `listener_count`.

## Listeners

- `InputConnectionListener` trait with default no-ops: `on_text_changed`,
  `on_selection_changed(selection, composing)`, `on_editor_action`,
  `on_clipboard_changed`, `on_focus_changed`, `on_key_event`.
- Text edits emit `TextChanged` and then `SelectionChanged` only if the
  selection/composing changed; selection-only changes emit just
  `SelectionChanged`.
- `RecordingListener { events: Vec<ListenerEvent> }` records everything;
  `actions()`, `text_changes()`, `clear()` helpers. `ListenerEvent` carries
  `TextChanged`, `SelectionChanged`, `EditorAction`, `ClipboardChanged`,
  `FocusChanged`, `KeyEvent`.

## Keyboard layout state

- `KeyboardState` — `KeyboardMode::{Letters, Numbers, Symbols}`,
  `ShiftState::{Off, Shifted, CapsLock}`, current `ImeAction`.
  - `set_mode` (resets shift when the mode changes), `cycle_mode`,
    `press_shift(timestamp_ms)`: Off → Shifted → (second tap within
    `DOUBLE_TAP_TIMEOUT_MS` = 300 ms) CapsLock → Off; a slow second tap
    toggles Shifted → Off. `toggle_shift`, `toggle_caps_lock`, `set_shift`,
    `consume_shift` (called after committing a character: one-shot Shift
    clears, CapsLock stays).
  - `resolve_char(c)`: letters uppercase under Shift/CapsLock; shifted
    digits/symbols (`1! 2@ … -_ =+ [ { ] } \ | ;: ' " ,< .> /? `` `~ ``)
    only under one-shot Shift.
  - Layouts: `row_keys(mode)` and `rows() -> Vec<Vec<KeyCap>>`
    (4 rows each): QWERTY letters (`Shift`, `Backspace`, `?123`, comma, space,
    period, `Enter` action key), digits/symbols rows with `ABC` switch keys.
    Row shape matches the `SoftKeyboard` geometry (equal widths per row).
  - Labels: `key_label(key)` (shifted char / `caps` / `⌫` / IME action label),
    `enter_label()` = `ImeAction::label()` (`done`, `next`, `search`, `send`,
    `go`, `previous`, or `return`).
- `ImeAction` — Android codes 0..7 (`Unspecified`, `None`, `Go`, `Search`,
  `Send`, `Next`, `Done`, `Previous`) with `from_android`/`android_code`,
  `label()`, `is_action()`.
- `EditorInfo { input_type, ime_action, hint_text, package_name, field_id }`
  with builders `text()`, `number()`, `multiline()`, `with_action`,
  `with_input_type`, `with_hint`, `with_package`. `InputType::{Text, Number,
  Phone, Email, Password, Url, MultiLine}`; `initial_mode()` = Numbers for
  Number/Phone, Letters otherwise.

## Multi-touch key tracking and geometry

- `Rect` (half-open), `PointerEvent { pointer_id, action: TouchAction::{Down,
  Move, Up, Cancel}, x, y, timestamp_ms }`.
- `KeyTouchTracker` — per-pointer state over `&[(KeyId, Rect)]`:
  - Down on key → `Press`; slide off → `Cancel`, slide onto another key →
    `Press` for the new key; Up inside the tracked key → `Release`, Up after
    sliding off → `Cancel`; Cancel action cancels. A second Down for the same
    pointer cancels the old key first. Multiple pointers are independent.
  - `advance(timestamp_ms)` emits `Repeat` events for a held `Backspace`
    (`repeat_delay_ms` default 400, `repeat_interval_ms` default 60,
    configurable via `set_repeat_timing`).
  - `pressed_keys()`, `is_pressed(key)`, `pointer_count()`, `press_time(pid)`,
    `cancel_all(timestamp_ms)`.
- `build_key_rects(state, width, height)` lays rows out evenly (`width/row_len`,
  `height/4`). `SoftKeyboard::new(width, height)` / `with_action(w, h, action)`
  wraps state + tracker: `keys()`, `key_rect(key)`, `key_center(key)`,
  `key_at(x, y)`, `on_touch(event)`, `advance(ts)`, `resize`, `pressed_keys`.
  Geometry is rebuilt from the current mode, so switching to Numbers/Symbols
  changes the hit-tested keys automatically.

## Dictionary, suggestions, autocorrect

- `Dictionary` — case-insensitive lowercase trie plus a word→frequency map.
  `insert(word, frequency)` (repeats accumulate), `contains`, `frequency`,
  `starts_with`, `word_count`, `words`, `from_words`.
  - `complete(prefix, limit)` → `Vec<Suggestion>` ranked by
    `frequency * 100 - (extra characters)` then lexicographic.
  - `correct(word, max_distance)` → `Option<Correction>`; Levenshtein over
    scalar values (`edit_distance`), preferring smallest distance, then
    highest frequency, then shortest word, then lexicographic. Exact words
    return distance 0.
- `SuggestionEngine` — wraps a `Dictionary` with `max_suggestions` (default 3),
  `max_edit_distance` (default 2) and an `enabled` switch; `suggest(prefix)`,
  `autocorrect(word)`, dictionary accessors/setters.
- `apply_case(original, candidate)` — ALL-CAPS input yields uppercase, an
  initial capital is preserved, otherwise lowercase.

## ImeEngine (full soft-keyboard flow)

`ImeEngine::new(dictionary)` / `with_editor_info(dictionary, info)` owns
`InputConnection`, `SoftKeyboard`, `SuggestionEngine`, `current_suggestions`
and the `autocorrect_enabled` flag. Accessors: `connection[_mut]`,
`keyboard[_mut]`, `suggestion_engine[_mut]`, `current_suggestions`,
`set_autocorrect_enabled`, `set_editor_info` (re-targets action key, mode,
clears composing/suggestions), `resize_keyboard`.

- `on_touch(PointerEvent) -> Vec<KeyPressEvent>` (and `advance(ts)` for held
  Backspace repeats) runs tracker events through the engine:
  - `Shift` is applied on **Press** (so a multi-touch chord "hold Shift, tap
    letter" works); other keys commit on **Release**; `Cancel` does nothing;
    Backspace `Repeat` deletes.
  - `tap_key(key)` / `tap_key_at(key, ts)` are programmatic shortcuts.
- Typing letters in Letters mode composes a word via
  `set_composing_text(word, 1)` and refreshes `current_suggestions` from the
  composing text (case-insensitive trie completion); `consume_shift` runs after
  every character key.
- Space / comma / period / non-letter characters call `finalize_word`:
  autocorrects the composing word when enabled and not an exact dictionary
  entry (case shape preserved), commits word + terminator, clears suggestions.
- `accept_suggestion(index)` commits the suggestion plus a space.
- `backspace()`: selection → delete selection; composing → drop last scalar
  value via `set_composing_text` (clears composing when empty); otherwise
  `delete_surrounding_text(1, 0)`. Suggestions refresh afterwards.
- Enter: finalizes the word, then runs `ime_action` (Done/Next/Search/Send/Go/
  Previous → `perform_editor_action`); `Unspecified`/`None` inserts `\n` for
  `InputType::MultiLine` and otherwise performs `Done`.
- `type_text(text)` commits literal text.

## Tests (`runtime/tests/ime_input.rs`)

Covers: setText/commit/cursor maths, reversed selections, deleteSurrounding
(units and code points, emoji surrogate pairs), sendKeyEvent (Enter, Del,
ForwardDel, arrows over emoji, Shift/Ctrl meta), composing via
setComposingText/setComposingRegion/finishComposingText and composing-span
tracking on edits, clipboard copy/cut/paste (connection + buffer helpers),
listener lifecycle (text/selection/action/clipboard/focus/key), keyboard
modes/shift/caps-lock/double-tap/labels/rows, IME action codes/labels,
geometry hit testing, multi-touch press/release/cancel/slide-off/second Down/
cancel-all, held-Backspace repeat, engine typing/composing/suggestions/accept/
autocorrect/case/backspace/actions/multi-line/touch chord/drag-off, dictionary
trie completion/ranking/autocorrect/edit distance, suggestion limits/disable,
apply_case, EditBuffer cursor ops, key-code mapping/meta bits.

Result: 35/35 pass. Verified standalone by compiling the module with
`rustc --edition 2021 --crate-name minidex_runtime` and the test file with
`rustc --test` against it (the module is `std`-only). The module itself also
compiled as part of the full crate in `cargo check --lib`. A full
`cargo test --test ime_input` run could not complete on the shared target
directory because of 20-agent build-lock contention (and a transient
`Value::Bool` compile break in a sibling-owned `inflater.rs`); rerun once the
workspace is quiet.

## Integration notes

- Framework/VM wiring: an `EditText`-style view in the DEX framework would hold
  an `InputConnection` (or an `ImeEngine` when the soft keyboard is shown).
  `Editable`/`TextView` text + selection are mirrored into `EditBuffer`;
  listener callbacks (`TextChanged`, `SelectionChanged`) drive view
  invalidation, and `EditorAction` maps to `EditorActionListener` / focus
  navigation for Next/Previous.
- `android.view.inputmethod.EditorInfo.imeOptions`/`inputType` map onto
  `EditorInfo.ime_action`/`input_type`; `performEditorAction` should forward to
  the focused view's `onEditorAction`.
- The runtime's existing `input.rs` `Keyboard` (simple hardware-key text
  accumulator) and `TouchDispatcher` are untouched; `ime_input` complements
  them with the IME/soft-keyboard layer. `KeyCode`, `KeyEvent`, `Rect` names
  are module-scoped, so import qualified (`ime_input::*`) or alias to avoid
  collisions when combining both modules.
- No external crates, no persistent state, no allocation beyond `String`/`Vec`/
  `BTreeMap`; deterministic (unique timestamps only for shift double-tap and
  key repeat).
