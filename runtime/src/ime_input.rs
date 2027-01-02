// SPDX-License-Identifier: GPL-3.0-or-later
//! Clean-room IME / soft-keyboard text input engine.
//!
//! Standalone (`std` only) model of what an Android input method does against an
//! editable text field:
//!
//! * [`EditBuffer`] + [`InputConnection`] — the editing buffer with UTF-16
//!   code-unit offsets (matching `InputConnection` offsets on Android), cursor /
//!   selection / composing spans, `setText`, `commitText`,
//!   `setComposingText` / `setComposingRegion`, `deleteSurroundingText`,
//!   `sendKeyEvent`, `finishComposingText`, `performEditorAction`, and
//!   clipboard cut/copy/paste.
//! * [`KeyboardState`] — three-mode soft keyboard layout state
//!   (letters / numbers / symbols) with single shift, caps lock (double-tap
//!   shift), mode switches and labels.
//! * [`KeyTouchTracker`] / [`SoftKeyboard`] — multi-touch key press tracking:
//!   per-pointer press / release / cancel / repeat events and key hit testing
//!   over a layout grid.
//! * [`Dictionary`] / [`SuggestionEngine`] — trie-backed prefix completion and
//!   edit-distance autocorrection.
//! * [`ImeEngine`] — ties the keyboard, touch tracker, suggestions and
//!   [`InputConnection`] together into the full IME flow (composing words,
//!   accepting suggestions, autocorrect on space/punctuation, editor actions).
//! * [`InputConnectionListener`] / [`RecordingListener`] — text, selection,
//!   editor action, clipboard, focus and key callbacks.
//!
//! Offsets exposed by this module are UTF-16 code units (what Android's
//! `Editable` and `InputConnection` use), so emoji and other supplementary
//! characters count as two units. Offsets are snapped to scalar-value
//! boundaries internally so the buffer never splits a surrogate pair.

use std::collections::BTreeMap;

// ---------------------------------------------------------------------------
// UTF-16 offset helpers
// ---------------------------------------------------------------------------

/// Length of `s` in UTF-16 code units.
pub fn utf16_len(s: &str) -> usize {
    s.chars().map(char::len_utf16).sum()
}

/// Snap a UTF-16 offset down to the nearest scalar-value boundary.
fn snap_utf16(s: &str, offset: usize) -> usize {
    let mut units = 0usize;
    for ch in s.chars() {
        let w = ch.len_utf16();
        if units + w > offset {
            return units;
        }
        units += w;
        if units == offset {
            return units;
        }
    }
    units
}

/// Snap a UTF-16 offset up to the nearest scalar-value boundary.
fn snap_utf16_up(s: &str, offset: usize) -> usize {
    let mut units = 0usize;
    for ch in s.chars() {
        units += ch.len_utf16();
        if units >= offset {
            return units;
        }
    }
    units
}

fn byte_of_utf16(s: &str, offset: usize) -> usize {
    if offset == 0 {
        return 0;
    }
    let mut units = 0usize;
    for (bi, ch) in s.char_indices() {
        let w = ch.len_utf16();
        if units + w > offset {
            return bi;
        }
        units += w;
        if units == offset {
            return bi + ch.len_utf8();
        }
    }
    s.len()
}

fn prev_boundary(s: &str, offset: usize) -> usize {
    let mut units = 0usize;
    let mut prev = 0usize;
    for ch in s.chars() {
        if units >= offset {
            break;
        }
        prev = units;
        units += ch.len_utf16();
    }
    prev
}

fn next_boundary(s: &str, offset: usize) -> usize {
    let mut units = 0usize;
    for ch in s.chars() {
        units += ch.len_utf16();
        if units > offset {
            return units;
        }
    }
    units
}

fn units_for_chars_back(s: &str, offset: usize, count: usize) -> usize {
    let byte = byte_of_utf16(s, offset);
    s[..byte]
        .chars()
        .rev()
        .take(count)
        .map(char::len_utf16)
        .sum()
}

fn units_for_chars_forward(s: &str, offset: usize, count: usize) -> usize {
    let byte = byte_of_utf16(s, offset);
    s[byte..]
        .chars()
        .take(count)
        .map(char::len_utf16)
        .sum()
}

// ---------------------------------------------------------------------------
// Ranges and text changes
// ---------------------------------------------------------------------------

/// A half-open span of UTF-16 code units. Selections may be stored reversed
/// (`start > end`); [`TextRange::normalized`] orders the endpoints.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct TextRange {
    pub start: usize,
    pub end: usize,
}

impl TextRange {
    pub const fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }

    pub const fn collapsed(offset: usize) -> Self {
        Self {
            start: offset,
            end: offset,
        }
    }

    pub const fn len(&self) -> usize {
        self.end.saturating_sub(self.start)
    }

    pub const fn is_empty(&self) -> bool {
        self.start == self.end
    }

    pub const fn normalized(self) -> Self {
        if self.start <= self.end {
            self
        } else {
            Self {
                start: self.end,
                end: self.start,
            }
        }
    }

    pub fn clamp(self, len: usize) -> Self {
        Self {
            start: self.start.min(len),
            end: self.end.min(len),
        }
    }

    /// True when `offset` lies in `[start, end)` of the normalized range.
    pub fn contains(&self, offset: usize) -> bool {
        let n = self.normalized();
        offset >= n.start && offset < n.end
    }
}

/// Snapshot of one text mutation, delivered to [`InputConnectionListener`]s.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextChange {
    pub before: String,
    pub after: String,
    pub selection: TextRange,
    pub composing: Option<TextRange>,
}

// ---------------------------------------------------------------------------
// Editable buffer
// ---------------------------------------------------------------------------

/// Editable text buffer with cursor/selection and composing span. Offsets are
/// UTF-16 code units.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EditBuffer {
    text: String,
    selection_start: usize,
    selection_end: usize,
    composing: Option<TextRange>,
}

impl EditBuffer {
    pub fn new() -> Self {
        Self::default()
    }

    /// Buffer seeded with `text`, cursor at the end and no composing span.
    pub fn from_text(text: impl Into<String>) -> Self {
        let text = text.into();
        let end = utf16_len(&text);
        Self {
            text,
            selection_start: end,
            selection_end: end,
            composing: None,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// Length of the text in UTF-16 code units.
    pub fn len(&self) -> usize {
        utf16_len(&self.text)
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// Raw selection; `start` may be greater than `end` for a reversed
    /// selection made with [`EditBuffer::set_selection`].
    pub fn selection(&self) -> TextRange {
        TextRange::new(self.selection_start, self.selection_end)
    }

    pub fn selection_start(&self) -> usize {
        self.selection_start
    }

    pub fn selection_end(&self) -> usize {
        self.selection_end
    }

    /// Caret offset (the selection end), or the end of a selection.
    pub fn cursor(&self) -> usize {
        self.selection_end
    }

    pub fn has_selection(&self) -> bool {
        self.selection_start != self.selection_end
    }

    /// Selection ordered as `start <= end`.
    pub fn selected_range(&self) -> TextRange {
        self.selection().normalized()
    }

    pub fn selected_text(&self) -> Option<&str> {
        if self.has_selection() {
            Some(self.slice(self.selected_range()))
        } else {
            None
        }
    }

    pub fn composing(&self) -> Option<TextRange> {
        self.composing
    }

    pub fn has_composing(&self) -> bool {
        self.composing.is_some()
    }

    pub fn composing_text(&self) -> Option<&str> {
        self.composing.map(|r| self.slice(r))
    }

    /// Slice of text covered by `range` (clamped and snapped to boundaries).
    pub fn slice(&self, range: TextRange) -> &str {
        let len = self.len();
        let n = range.normalized().clamp(len);
        let start = snap_utf16(&self.text, n.start);
        let end = snap_utf16_up(&self.text, n.end).max(start);
        let a = byte_of_utf16(&self.text, start);
        let b = byte_of_utf16(&self.text, end);
        &self.text[a..b]
    }

    /// At most `length` UTF-16 units of text before the selection start.
    pub fn text_before_cursor(&self, length: usize) -> &str {
        let sel = self.selected_range();
        let start = snap_utf16(&self.text, sel.start.saturating_sub(length));
        self.slice(TextRange::new(start, sel.start))
    }

    /// At most `length` UTF-16 units of text after the selection end.
    pub fn text_after_cursor(&self, length: usize) -> &str {
        let sel = self.selected_range();
        let end = snap_utf16_up(&self.text, (sel.end + length).min(self.len()));
        self.slice(TextRange::new(sel.end, end))
    }

    /// Replace the whole text; cursor moves to the end and composing clears.
    pub fn set_text(&mut self, text: &str) {
        self.text.clear();
        self.text.push_str(text);
        let end = self.len();
        self.selection_start = end;
        self.selection_end = end;
        self.composing = None;
    }

    /// Set the selection (clamped, order preserved). Does not clear composing.
    pub fn set_selection(&mut self, start: usize, end: usize) {
        let len = self.len();
        self.selection_start = snap_utf16(&self.text, start.min(len));
        self.selection_end = snap_utf16(&self.text, end.min(len));
    }

    /// Collapse the selection to `offset`.
    pub fn set_cursor(&mut self, offset: usize) {
        self.set_selection(offset, offset);
    }

    pub fn select_all(&mut self) {
        let len = self.len();
        self.selection_start = 0;
        self.selection_end = len;
    }

    /// Collapse a selection to its start, or move the caret back one scalar
    /// value. Returns whether anything moved.
    pub fn move_cursor_left(&mut self) -> bool {
        let sel = self.selected_range();
        let target = if self.has_selection() {
            sel.start
        } else {
            prev_boundary(&self.text, sel.start)
        };
        let changed = self.selection() != TextRange::collapsed(target);
        self.selection_start = target;
        self.selection_end = target;
        changed
    }

    /// Collapse a selection to its end, or move the caret forward one scalar
    /// value. Returns whether anything moved.
    pub fn move_cursor_right(&mut self) -> bool {
        let sel = self.selected_range();
        let target = if self.has_selection() {
            sel.end
        } else {
            next_boundary(&self.text, sel.end)
        };
        let changed = self.selection() != TextRange::collapsed(target);
        self.selection_start = target;
        self.selection_end = target;
        changed
    }

    pub fn move_cursor_home(&mut self) -> bool {
        let changed = self.selection() != TextRange::collapsed(0);
        self.selection_start = 0;
        self.selection_end = 0;
        changed
    }

    pub fn move_cursor_end(&mut self) -> bool {
        let len = self.len();
        let changed = self.selection() != TextRange::collapsed(len);
        self.selection_start = len;
        self.selection_end = len;
        changed
    }

    /// Replace `range` with `replacement`. Selection offsets are remapped and
    /// the composing span is shifted when the edit is disjoint from it, or
    /// cleared when the edit overlaps it. Returns the inserted range.
    pub fn replace_range(&mut self, range: TextRange, replacement: &str) -> TextRange {
        let len = self.len();
        let n = range.normalized().clamp(len);
        let start = snap_utf16(&self.text, n.start);
        let end = snap_utf16(&self.text, n.end).max(start);
        let ba = byte_of_utf16(&self.text, start);
        let bb = byte_of_utf16(&self.text, end);
        let removed_units = end - start;
        let inserted_units = utf16_len(replacement);
        let delta = inserted_units as isize - removed_units as isize;
        let inserted_end = start + inserted_units;

        self.text.replace_range(ba..bb, replacement);

        let map_offset = |offset: usize| -> usize {
            if offset <= start {
                offset
            } else if offset >= end {
                (offset as isize + delta) as usize
            } else {
                inserted_end
            }
        };
        self.selection_start = map_offset(self.selection_start);
        self.selection_end = map_offset(self.selection_end);
        self.composing = self.composing.and_then(|comp| {
            if end <= comp.start {
                Some(TextRange::new(map_offset(comp.start), map_offset(comp.end)))
            } else if start >= comp.end {
                Some(comp)
            } else {
                None
            }
        });

        TextRange::new(start, inserted_end)
    }

    fn change_since(
        &self,
        before: &str,
        old_selection: TextRange,
        old_composing: Option<TextRange>,
    ) -> Option<TextChange> {
        if self.text == before && self.selection() == old_selection && self.composing == old_composing
        {
            None
        } else {
            Some(TextChange {
                before: before.to_string(),
                after: self.text.clone(),
                selection: self.selection(),
                composing: self.composing,
            })
        }
    }

    /// Replace the selection with `text`, clear composing and place the caret
    /// after the inserted text. Returns `None` when nothing changed.
    pub fn insert_text(&mut self, text: &str) -> Option<TextChange> {
        let before = self.text.clone();
        let old_selection = self.selection();
        let old_composing = self.composing;
        let range = self.selected_range();
        let inserted = self.replace_range(range, text);
        self.composing = None;
        self.selection_start = inserted.end;
        self.selection_end = inserted.end;
        self.change_since(&before, old_selection, old_composing)
    }

    /// Delete the selected range. Returns `None` when there is no selection.
    pub fn delete_selection(&mut self) -> Option<TextChange> {
        if !self.has_selection() {
            return None;
        }
        let before = self.text.clone();
        let old_selection = self.selection();
        let old_composing = self.composing;
        let range = self.selected_range();
        self.replace_range(range, "");
        self.composing = None;
        self.selection_start = range.start;
        self.selection_end = range.start;
        self.change_since(&before, old_selection, old_composing)
    }

    /// Delete the selection if any, otherwise the scalar value before the
    /// caret.
    pub fn delete_backward(&mut self) -> Option<TextChange> {
        if self.has_selection() {
            return self.delete_selection();
        }
        let caret = snap_utf16(&self.text, self.selection_end);
        if caret == 0 {
            return None;
        }
        let prev = prev_boundary(&self.text, caret);
        let before = self.text.clone();
        let old_selection = self.selection();
        let old_composing = self.composing;
        self.replace_range(TextRange::new(prev, caret), "");
        self.composing = None;
        self.selection_start = prev;
        self.selection_end = prev;
        self.change_since(&before, old_selection, old_composing)
    }

    /// Delete the selection if any, otherwise the scalar value after the
    /// caret.
    pub fn delete_forward(&mut self) -> Option<TextChange> {
        if self.has_selection() {
            return self.delete_selection();
        }
        let caret = snap_utf16(&self.text, self.selection_end);
        if caret >= self.len() {
            return None;
        }
        let next = next_boundary(&self.text, caret);
        let before = self.text.clone();
        let old_selection = self.selection();
        let old_composing = self.composing;
        self.replace_range(TextRange::new(caret, next), "");
        self.composing = None;
        self.selection_start = caret;
        self.selection_end = caret;
        self.change_since(&before, old_selection, old_composing)
    }

    /// Delete `before` UTF-16 units before the selection start and `after`
    /// units after the selection end (the selection itself is deleted too).
    /// The caret ends where the deleted range started.
    pub fn delete_surrounding(&mut self, before: usize, after: usize) -> Option<TextChange> {
        let sel = self.selected_range();
        let len = self.len();
        let start = snap_utf16(&self.text, sel.start.saturating_sub(before));
        let end = snap_utf16_up(&self.text, (sel.end + after).min(len));
        if start >= end {
            return None;
        }
        let snapshot = self.text.clone();
        let old_selection = self.selection();
        let old_composing = self.composing;
        self.replace_range(TextRange::new(start, end), "");
        self.composing = None;
        self.selection_start = start;
        self.selection_end = start;
        self.change_since(&snapshot, old_selection, old_composing)
    }

    /// Like [`EditBuffer::delete_surrounding`] but counts Unicode scalar
    /// values rather than UTF-16 code units.
    pub fn delete_surrounding_code_points(
        &mut self,
        before: usize,
        after: usize,
    ) -> Option<TextChange> {
        let sel = self.selected_range();
        let before_units = units_for_chars_back(&self.text, sel.start, before);
        let after_units = units_for_chars_forward(&self.text, sel.end, after);
        self.delete_surrounding(before_units, after_units)
    }

    /// Set the composing span. An empty span clears it. Clamps to the text.
    pub fn set_composing_region(&mut self, start: usize, end: usize) -> bool {
        let len = self.len();
        let a = snap_utf16(&self.text, start.min(len));
        let b = snap_utf16(&self.text, end.min(len));
        let range = TextRange::new(a, b).normalized();
        self.composing = if range.is_empty() { None } else { Some(range) };
        true
    }

    /// Clear the composing span; returns whether there was one.
    pub fn finish_composing(&mut self) -> bool {
        self.composing.take().is_some()
    }
}

// ---------------------------------------------------------------------------
// Key codes, meta state, key events
// ---------------------------------------------------------------------------

/// Hardware/IME key codes, aligned with Android `KeyEvent.KEYCODE_*`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KeyCode {
    /// Letter key; stored lowercase, uppercase comes from shift/caps meta.
    Letter(char),
    /// Digit key `0..=9`.
    Digit(u8),
    Space,
    Enter,
    Del,
    ForwardDel,
    Tab,
    Escape,
    DpadLeft,
    DpadRight,
    DpadUp,
    DpadDown,
    MoveHome,
    MoveEnd,
    ShiftLeft,
    ShiftRight,
    CtrlLeft,
    CtrlRight,
    AltLeft,
    AltRight,
}

impl KeyCode {
    /// Map an Android `KeyEvent.KEYCODE_*` value to a key code.
    pub fn from_android(code: i32) -> Option<Self> {
        Some(match code {
            7..=16 => KeyCode::Digit((code - 7) as u8),
            29..=54 => KeyCode::Letter((b'a' + (code - 29) as u8) as char),
            62 => KeyCode::Space,
            66 => KeyCode::Enter,
            67 => KeyCode::Del,
            112 => KeyCode::ForwardDel,
            61 => KeyCode::Tab,
            111 => KeyCode::Escape,
            19 => KeyCode::DpadUp,
            20 => KeyCode::DpadDown,
            21 => KeyCode::DpadLeft,
            22 => KeyCode::DpadRight,
            122 => KeyCode::MoveHome,
            123 => KeyCode::MoveEnd,
            59 => KeyCode::ShiftLeft,
            60 => KeyCode::ShiftRight,
            113 => KeyCode::CtrlLeft,
            114 => KeyCode::CtrlRight,
            57 => KeyCode::AltLeft,
            58 => KeyCode::AltRight,
            _ => return None,
        })
    }

    /// Android `KEYCODE_*` value for this key.
    pub fn to_android(self) -> i32 {
        match self {
            KeyCode::Digit(d) => 7 + d.min(9) as i32,
            KeyCode::Letter(c) => 29 + (c.to_ascii_lowercase() as i32 - 'a' as i32),
            KeyCode::Space => 62,
            KeyCode::Enter => 66,
            KeyCode::Del => 67,
            KeyCode::ForwardDel => 112,
            KeyCode::Tab => 61,
            KeyCode::Escape => 111,
            KeyCode::DpadUp => 19,
            KeyCode::DpadDown => 20,
            KeyCode::DpadLeft => 21,
            KeyCode::DpadRight => 22,
            KeyCode::MoveHome => 122,
            KeyCode::MoveEnd => 123,
            KeyCode::ShiftLeft => 59,
            KeyCode::ShiftRight => 60,
            KeyCode::CtrlLeft => 113,
            KeyCode::CtrlRight => 114,
            KeyCode::AltLeft => 57,
            KeyCode::AltRight => 58,
        }
    }

    pub fn is_modifier(self) -> bool {
        matches!(
            self,
            KeyCode::ShiftLeft
                | KeyCode::ShiftRight
                | KeyCode::CtrlLeft
                | KeyCode::CtrlRight
                | KeyCode::AltLeft
                | KeyCode::AltRight
        )
    }
}

/// Android `KeyEvent.META_*` modifier bits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct MetaState(pub u32);

impl MetaState {
    pub const NONE: MetaState = MetaState(0);
    pub const SHIFT: MetaState = MetaState(0x1);
    pub const ALT: MetaState = MetaState(0x2);
    pub const ALT_LEFT: MetaState = MetaState(0x10);
    pub const ALT_RIGHT: MetaState = MetaState(0x20);
    pub const SHIFT_LEFT: MetaState = MetaState(0x40);
    pub const SHIFT_RIGHT: MetaState = MetaState(0x80);
    pub const CTRL: MetaState = MetaState(0x1000);
    pub const CTRL_LEFT: MetaState = MetaState(0x2000);
    pub const CTRL_RIGHT: MetaState = MetaState(0x4000);
    pub const CAPS_LOCK: MetaState = MetaState(0x100000);

    pub const fn bits(self) -> u32 {
        self.0
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub const fn contains(self, other: MetaState) -> bool {
        self.0 & other.0 == other.0
    }

    pub fn insert(&mut self, other: MetaState) {
        self.0 |= other.0;
    }

    pub fn remove(&mut self, other: MetaState) {
        self.0 &= !other.0;
    }

    pub const fn with(self, other: MetaState) -> MetaState {
        MetaState(self.0 | other.0)
    }

    pub const fn is_shift(self) -> bool {
        self.0 & (0x1 | 0x40 | 0x80) != 0
    }

    pub const fn is_ctrl(self) -> bool {
        self.0 & (0x1000 | 0x2000 | 0x4000) != 0
    }

    pub const fn is_alt(self) -> bool {
        self.0 & (0x2 | 0x10 | 0x20) != 0
    }

    pub const fn is_caps_lock(self) -> bool {
        self.0 & 0x100000 != 0
    }
}

impl std::ops::BitOr for MetaState {
    type Output = MetaState;
    fn bitor(self, rhs: MetaState) -> MetaState {
        MetaState(self.0 | rhs.0)
    }
}

impl std::ops::BitAnd for MetaState {
    type Output = MetaState;
    fn bitand(self, rhs: MetaState) -> MetaState {
        MetaState(self.0 & rhs.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KeyAction {
    Down,
    Up,
}

/// Hardware key event delivered through `InputConnection.sendKeyEvent`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyEvent {
    pub action: KeyAction,
    pub key_code: KeyCode,
    pub meta_state: MetaState,
    pub timestamp_ms: u64,
    pub repeat: u32,
}

impl KeyEvent {
    pub fn down(key_code: KeyCode, timestamp_ms: u64) -> Self {
        Self {
            action: KeyAction::Down,
            key_code,
            meta_state: MetaState::NONE,
            timestamp_ms,
            repeat: 0,
        }
    }

    pub fn up(key_code: KeyCode, timestamp_ms: u64) -> Self {
        Self {
            action: KeyAction::Up,
            key_code,
            meta_state: MetaState::NONE,
            timestamp_ms,
            repeat: 0,
        }
    }

    pub fn with_meta(mut self, meta_state: MetaState) -> Self {
        self.meta_state = meta_state;
        self
    }

    pub fn with_repeat(mut self, repeat: u32) -> Self {
        self.repeat = repeat;
        self
    }

    /// Printable character produced by this event, applying shift / caps lock
    /// for letters and digits. Control/alt modified keys yield `None`.
    pub fn char(&self) -> Option<char> {
        if self.meta_state.is_ctrl() || self.meta_state.is_alt() {
            return None;
        }
        let shift = self.meta_state.is_shift();
        match self.key_code {
            KeyCode::Letter(c) => {
                let c = c.to_ascii_lowercase();
                if shift || self.meta_state.is_caps_lock() {
                    Some(c.to_ascii_uppercase())
                } else {
                    Some(c)
                }
            }
            KeyCode::Digit(d) => {
                let c = (b'0' + d.min(9)) as char;
                if shift {
                    Some(shift_map(c).unwrap_or(c))
                } else {
                    Some(c)
                }
            }
            KeyCode::Space => Some(' '),
            KeyCode::Tab => Some('\t'),
            KeyCode::Enter => Some('\n'),
            _ => None,
        }
    }
}

fn shift_map(c: char) -> Option<char> {
    Some(match c {
        '1' => '!',
        '2' => '@',
        '3' => '#',
        '4' => '$',
        '5' => '%',
        '6' => '^',
        '7' => '&',
        '8' => '*',
        '9' => '(',
        '0' => ')',
        '-' => '_',
        '=' => '+',
        '[' => '{',
        ']' => '}',
        '\\' => '|',
        ';' => ':',
        '\'' => '"',
        ',' => '<',
        '.' => '>',
        '/' => '?',
        '`' => '~',
        _ => return None,
    })
}

// ---------------------------------------------------------------------------
// IME actions and editor info
// ---------------------------------------------------------------------------

/// Android `EditorInfo.IME_ACTION_*` values.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ImeAction {
    Unspecified,
    None,
    Go,
    Search,
    Send,
    Next,
    Done,
    Previous,
}

impl ImeAction {
    pub const ALL: [ImeAction; 8] = [
        ImeAction::Unspecified,
        ImeAction::None,
        ImeAction::Go,
        ImeAction::Search,
        ImeAction::Send,
        ImeAction::Next,
        ImeAction::Done,
        ImeAction::Previous,
    ];

    pub fn from_android(code: i32) -> Option<Self> {
        Some(match code {
            0 => ImeAction::Unspecified,
            1 => ImeAction::None,
            2 => ImeAction::Go,
            3 => ImeAction::Search,
            4 => ImeAction::Send,
            5 => ImeAction::Next,
            6 => ImeAction::Done,
            7 => ImeAction::Previous,
            _ => return None,
        })
    }

    pub fn android_code(self) -> i32 {
        match self {
            ImeAction::Unspecified => 0,
            ImeAction::None => 1,
            ImeAction::Go => 2,
            ImeAction::Search => 3,
            ImeAction::Send => 4,
            ImeAction::Next => 5,
            ImeAction::Done => 6,
            ImeAction::Previous => 7,
        }
    }

    /// Label for the keyboard's action key; `"return"` for no explicit action.
    pub fn label(self) -> &'static str {
        match self {
            ImeAction::Unspecified | ImeAction::None => "return",
            ImeAction::Go => "go",
            ImeAction::Search => "search",
            ImeAction::Send => "send",
            ImeAction::Next => "next",
            ImeAction::Done => "done",
            ImeAction::Previous => "previous",
        }
    }

    /// True when the action key triggers an editor action rather than a
    /// newline / return.
    pub fn is_action(self) -> bool {
        !matches!(self, ImeAction::Unspecified | ImeAction::None)
    }
}

/// Coarse editor input kind, used to choose the initial keyboard mode and
/// whether Enter inserts a newline.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InputType {
    Text,
    Number,
    Phone,
    Email,
    Password,
    Url,
    MultiLine,
}

impl InputType {
    pub fn initial_mode(self) -> KeyboardMode {
        match self {
            InputType::Number | InputType::Phone => KeyboardMode::Numbers,
            _ => KeyboardMode::Letters,
        }
    }

    pub fn is_multiline(self) -> bool {
        self == InputType::MultiLine
    }
}

/// Description of the editor a connection is attached to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditorInfo {
    pub input_type: InputType,
    pub ime_action: ImeAction,
    pub hint_text: String,
    pub package_name: String,
    pub field_id: i32,
}

impl Default for EditorInfo {
    fn default() -> Self {
        Self {
            input_type: InputType::Text,
            ime_action: ImeAction::Unspecified,
            hint_text: String::new(),
            package_name: String::new(),
            field_id: 0,
        }
    }
}

impl EditorInfo {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn text() -> Self {
        Self::default()
    }

    pub fn number() -> Self {
        Self {
            input_type: InputType::Number,
            ..Self::default()
        }
    }

    pub fn multiline() -> Self {
        Self {
            input_type: InputType::MultiLine,
            ..Self::default()
        }
    }

    pub fn with_action(mut self, action: ImeAction) -> Self {
        self.ime_action = action;
        self
    }

    pub fn with_input_type(mut self, input_type: InputType) -> Self {
        self.input_type = input_type;
        self
    }

    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint_text = hint.into();
        self
    }

    pub fn with_package(mut self, package: impl Into<String>) -> Self {
        self.package_name = package.into();
        self
    }
}

// ---------------------------------------------------------------------------
// Clipboard
// ---------------------------------------------------------------------------

/// Single-slot text clipboard with buffer-level cut/copy/paste helpers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Clipboard {
    text: Option<String>,
}

impl Clipboard {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn text(&self) -> Option<&str> {
        self.text.as_deref()
    }

    pub fn has_text(&self) -> bool {
        self.text.as_deref().is_some_and(|t| !t.is_empty())
    }

    /// Store `text`. Empty text clears the clipboard and returns `false`.
    pub fn set_text(&mut self, text: impl Into<String>) -> bool {
        let text = text.into();
        if text.is_empty() {
            self.text = None;
            false
        } else {
            self.text = Some(text);
            true
        }
    }

    pub fn clear(&mut self) {
        self.text = None;
    }

    /// Copy the buffer's selected text; returns `false` when nothing is
    /// selected.
    pub fn copy_from(&mut self, buffer: &mut EditBuffer) -> bool {
        match buffer.selected_text() {
            Some(text) if !text.is_empty() => {
                let text = text.to_string();
                self.set_text(text)
            }
            _ => false,
        }
    }

    /// Copy and delete the buffer's selection.
    pub fn cut_from(&mut self, buffer: &mut EditBuffer) -> bool {
        if !self.copy_from(buffer) {
            return false;
        }
        buffer.delete_selection();
        true
    }

    /// Replace the buffer's selection with the clipboard text.
    pub fn paste_into(&mut self, buffer: &mut EditBuffer) -> bool {
        let Some(text) = self.text.clone() else {
            return false;
        };
        buffer.insert_text(&text);
        true
    }
}

// ---------------------------------------------------------------------------
// Listeners
// ---------------------------------------------------------------------------

/// Everything a [`RecordingListener`] records.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListenerEvent {
    TextChanged(TextChange),
    SelectionChanged {
        selection: TextRange,
        composing: Option<TextRange>,
    },
    EditorAction(ImeAction),
    ClipboardChanged(Option<String>),
    FocusChanged(bool),
    KeyEvent(KeyEvent),
}

/// Callbacks from an [`InputConnection`]. All methods default to no-ops.
pub trait InputConnectionListener {
    fn on_text_changed(&mut self, _change: &TextChange) {}
    fn on_selection_changed(&mut self, _selection: TextRange, _composing: Option<TextRange>) {}
    fn on_editor_action(&mut self, _action: ImeAction) {}
    fn on_clipboard_changed(&mut self, _text: Option<&str>) {}
    fn on_focus_changed(&mut self, _focused: bool) {}
    fn on_key_event(&mut self, _event: &KeyEvent) {}
}

/// Listener that appends every callback to `events` (used by tests and
/// diagnostics).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecordingListener {
    pub events: Vec<ListenerEvent>,
}

impl RecordingListener {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn actions(&self) -> Vec<ImeAction> {
        self.events
            .iter()
            .filter_map(|e| match e {
                ListenerEvent::EditorAction(a) => Some(*a),
                _ => None,
            })
            .collect()
    }

    pub fn text_changes(&self) -> Vec<&TextChange> {
        self.events
            .iter()
            .filter_map(|e| match e {
                ListenerEvent::TextChanged(c) => Some(c),
                _ => None,
            })
            .collect()
    }

    pub fn clear(&mut self) {
        self.events.clear();
    }
}

impl InputConnectionListener for RecordingListener {
    fn on_text_changed(&mut self, change: &TextChange) {
        self.events.push(ListenerEvent::TextChanged(change.clone()));
    }

    fn on_selection_changed(&mut self, selection: TextRange, composing: Option<TextRange>) {
        self.events.push(ListenerEvent::SelectionChanged {
            selection,
            composing,
        });
    }

    fn on_editor_action(&mut self, action: ImeAction) {
        self.events.push(ListenerEvent::EditorAction(action));
    }

    fn on_clipboard_changed(&mut self, text: Option<&str>) {
        self.events
            .push(ListenerEvent::ClipboardChanged(text.map(str::to_string)));
    }

    fn on_focus_changed(&mut self, focused: bool) {
        self.events.push(ListenerEvent::FocusChanged(focused));
    }

    fn on_key_event(&mut self, event: &KeyEvent) {
        self.events.push(ListenerEvent::KeyEvent(*event));
    }
}

// ---------------------------------------------------------------------------
// InputConnection
// ---------------------------------------------------------------------------

fn cursor_for(inserted: TextRange, new_cursor_position: i32) -> usize {
    if new_cursor_position > 0 {
        inserted
            .end
            .saturating_add(new_cursor_position as usize - 1)
    } else {
        inserted.start.saturating_sub(new_cursor_position.unsigned_abs() as usize)
    }
}

/// Editing connection between an IME and one editable field: Android
/// `InputConnection` methods over an [`EditBuffer`], with clipboard, listeners
/// and editor actions.
pub struct InputConnection {
    buffer: EditBuffer,
    info: EditorInfo,
    clipboard: Clipboard,
    listeners: Vec<Box<dyn InputConnectionListener>>,
    focused: bool,
}

impl InputConnection {
    pub fn new(info: EditorInfo) -> Self {
        Self {
            buffer: EditBuffer::new(),
            info,
            clipboard: Clipboard::new(),
            listeners: Vec::new(),
            focused: false,
        }
    }

    /// Connection seeded with `text` (cursor at the end).
    pub fn with_text(info: EditorInfo, text: &str) -> Self {
        let mut connection = Self::new(info);
        connection.buffer = EditBuffer::from_text(text);
        connection
    }

    pub fn info(&self) -> &EditorInfo {
        &self.info
    }

    pub fn set_info(&mut self, info: EditorInfo) {
        self.info = info;
    }

    pub fn buffer(&self) -> &EditBuffer {
        &self.buffer
    }

    pub fn clipboard(&self) -> &Clipboard {
        &self.clipboard
    }

    pub fn clipboard_mut(&mut self) -> &mut Clipboard {
        &mut self.clipboard
    }

    pub fn add_listener(&mut self, listener: impl InputConnectionListener + 'static) {
        self.listeners.push(Box::new(listener));
    }

    pub fn clear_listeners(&mut self) {
        self.listeners.clear();
    }

    pub fn listener_count(&self) -> usize {
        self.listeners.len()
    }

    pub fn is_focused(&self) -> bool {
        self.focused
    }

    /// Mark the field as focused, notifying listeners on change.
    pub fn focus(&mut self) -> bool {
        if !self.focused {
            self.focused = true;
            for listener in self.listeners.iter_mut() {
                listener.on_focus_changed(true);
            }
        }
        true
    }

    /// End input on the field: finish composing and notify listeners.
    pub fn clear_focus(&mut self) -> bool {
        if self.focused {
            self.focused = false;
            let old_selection = self.buffer.selection();
            let old_composing = self.buffer.composing();
            self.buffer.finish_composing();
            self.notify_selection_changed(old_selection, old_composing);
            for listener in self.listeners.iter_mut() {
                listener.on_focus_changed(false);
            }
        }
        true
    }

    fn notify_text_mutation(
        &mut self,
        before: &str,
        old_selection: TextRange,
        old_composing: Option<TextRange>,
    ) {
        let Some(change) = self.buffer.change_since(before, old_selection, old_composing) else {
            return;
        };
        let selection_changed =
            change.selection != old_selection || change.composing != old_composing;
        for listener in self.listeners.iter_mut() {
            listener.on_text_changed(&change);
        }
        if selection_changed {
            for listener in self.listeners.iter_mut() {
                listener.on_selection_changed(change.selection, change.composing);
            }
        }
    }

    fn notify_selection_changed(
        &mut self,
        old_selection: TextRange,
        old_composing: Option<TextRange>,
    ) {
        let selection = self.buffer.selection();
        let composing = self.buffer.composing();
        if selection == old_selection && composing == old_composing {
            return;
        }
        for listener in self.listeners.iter_mut() {
            listener.on_selection_changed(selection, composing);
        }
    }

    // ---- text accessors ---------------------------------------------------

    pub fn text(&self) -> &str {
        self.buffer.text()
    }

    pub fn len(&self) -> usize {
        self.buffer.len()
    }

    pub fn is_empty(&self) -> bool {
        self.buffer.is_empty()
    }

    pub fn selection(&self) -> TextRange {
        self.buffer.selection()
    }

    pub fn selection_start(&self) -> usize {
        self.buffer.selection_start()
    }

    pub fn selection_end(&self) -> usize {
        self.buffer.selection_end()
    }

    pub fn cursor(&self) -> usize {
        self.buffer.cursor()
    }

    pub fn composing(&self) -> Option<TextRange> {
        self.buffer.composing()
    }

    pub fn composing_text(&self) -> Option<&str> {
        self.buffer.composing_text()
    }

    pub fn get_selected_text(&self) -> Option<String> {
        self.buffer.selected_text().map(str::to_string)
    }

    pub fn get_text_before_cursor(&self, length: usize) -> String {
        self.buffer.text_before_cursor(length).to_string()
    }

    pub fn get_text_after_cursor(&self, length: usize) -> String {
        self.buffer.text_after_cursor(length).to_string()
    }

    // ---- editing ----------------------------------------------------------

    /// Replace the whole text. Cursor goes to the end and composing clears.
    pub fn set_text(&mut self, text: &str) -> bool {
        let before = self.buffer.text().to_string();
        let old_selection = self.buffer.selection();
        let old_composing = self.buffer.composing();
        self.buffer.set_text(text);
        self.notify_text_mutation(&before, old_selection, old_composing);
        true
    }

    /// `InputConnection.commitText`: replace the composing region (or current
    /// selection) with `text` and place the cursor per `new_cursor_position`
    /// (positive: relative to the end of the inserted text, 1 = after it;
    /// zero or negative: relative to the start of the inserted text).
    pub fn commit_text(&mut self, text: &str, new_cursor_position: i32) -> bool {
        let before = self.buffer.text().to_string();
        let old_selection = self.buffer.selection();
        let old_composing = self.buffer.composing();
        let range = self
            .buffer
            .composing()
            .unwrap_or_else(|| self.buffer.selected_range());
        let inserted = self.buffer.replace_range(range, text);
        self.buffer.finish_composing();
        let caret = cursor_for(inserted, new_cursor_position);
        self.buffer.set_selection(caret, caret);
        self.notify_text_mutation(&before, old_selection, old_composing);
        true
    }

    /// `InputConnection.setComposingText`: replace the composing region (or
    /// selection) with `text` and mark the inserted text as composing.
    pub fn set_composing_text(&mut self, text: &str, new_cursor_position: i32) -> bool {
        let before = self.buffer.text().to_string();
        let old_selection = self.buffer.selection();
        let old_composing = self.buffer.composing();
        let range = self
            .buffer
            .composing()
            .unwrap_or_else(|| self.buffer.selected_range());
        let inserted = self.buffer.replace_range(range, text);
        self.buffer.set_composing_region(inserted.start, inserted.end);
        let caret = cursor_for(inserted, new_cursor_position);
        self.buffer.set_selection(caret, caret);
        self.notify_text_mutation(&before, old_selection, old_composing);
        true
    }

    /// Mark an existing text range as composing (an empty range clears it).
    /// Negative bounds are rejected.
    pub fn set_composing_region(&mut self, start: i32, end: i32) -> bool {
        if start < 0 || end < 0 {
            return false;
        }
        let old_selection = self.buffer.selection();
        let old_composing = self.buffer.composing();
        let len = self.buffer.len();
        let ok = self
            .buffer
            .set_composing_region((start as usize).min(len), (end as usize).min(len));
        self.notify_selection_changed(old_selection, old_composing);
        ok
    }

    /// Remove the composing span, keeping its text. Returns whether a
    /// composing span was active.
    pub fn finish_composing_text(&mut self) -> bool {
        let old_selection = self.buffer.selection();
        let old_composing = self.buffer.composing();
        let had = self.buffer.finish_composing();
        if had {
            self.notify_selection_changed(old_selection, old_composing);
        }
        had
    }

    /// `InputConnection.setSelection`: finish composing and move the
    /// selection (clamped; order preserved).
    pub fn set_selection(&mut self, start: usize, end: usize) -> bool {
        let old_selection = self.buffer.selection();
        let old_composing = self.buffer.composing();
        self.buffer.finish_composing();
        self.buffer.set_selection(start, end);
        self.notify_selection_changed(old_selection, old_composing);
        true
    }

    pub fn set_cursor(&mut self, offset: usize) -> bool {
        self.set_selection(offset, offset)
    }

    pub fn select_all(&mut self) -> bool {
        let old_selection = self.buffer.selection();
        let old_composing = self.buffer.composing();
        self.buffer.finish_composing();
        self.buffer.select_all();
        self.notify_selection_changed(old_selection, old_composing);
        true
    }

    /// Delete `before` UTF-16 units before and `after` units after the
    /// selection (or the selection itself when both are zero). Returns whether
    /// any text was removed.
    pub fn delete_surrounding_text(&mut self, before_length: usize, after_length: usize) -> bool {
        let before = self.buffer.text().to_string();
        let old_selection = self.buffer.selection();
        let old_composing = self.buffer.composing();
        let changed = self.buffer.delete_surrounding(before_length, after_length);
        self.notify_text_mutation(&before, old_selection, old_composing);
        changed.is_some()
    }

    /// Code-point variant of [`InputConnection::delete_surrounding_text`].
    pub fn delete_surrounding_text_in_code_points(
        &mut self,
        before_length: usize,
        after_length: usize,
    ) -> bool {
        let before = self.buffer.text().to_string();
        let old_selection = self.buffer.selection();
        let old_composing = self.buffer.composing();
        let changed = self
            .buffer
            .delete_surrounding_code_points(before_length, after_length);
        self.notify_text_mutation(&before, old_selection, old_composing);
        changed.is_some()
    }

    fn delete_backward_notified(&mut self) {
        let before = self.buffer.text().to_string();
        let old_selection = self.buffer.selection();
        let old_composing = self.buffer.composing();
        let changed = self.buffer.delete_backward();
        self.notify_text_mutation(&before, old_selection, old_composing);
        let _ = changed;
    }

    fn delete_forward_notified(&mut self) {
        let before = self.buffer.text().to_string();
        let old_selection = self.buffer.selection();
        let old_composing = self.buffer.composing();
        let changed = self.buffer.delete_forward();
        self.notify_text_mutation(&before, old_selection, old_composing);
        let _ = changed;
    }

    fn move_cursor_notified(&mut self, op: impl FnOnce(&mut EditBuffer)) {
        let old_selection = self.buffer.selection();
        let old_composing = self.buffer.composing();
        self.buffer.finish_composing();
        op(&mut self.buffer);
        self.notify_selection_changed(old_selection, old_composing);
    }

    // ---- hardware key events ---------------------------------------------

    /// Feed a hardware key event (`InputConnection.sendKeyEvent`). Returns
    /// whether the connection handled it; modified shortcut keys (Ctrl/Alt)
    /// are left for the application.
    pub fn send_key_event(&mut self, event: KeyEvent) -> bool {
        for listener in self.listeners.iter_mut() {
            listener.on_key_event(&event);
        }
        if event.action == KeyAction::Up {
            return true;
        }
        if event.key_code.is_modifier() {
            return true;
        }
        if event.meta_state.is_ctrl() || event.meta_state.is_alt() {
            return false;
        }
        match event.key_code {
            KeyCode::Enter => {
                self.commit_text("\n", 1);
                true
            }
            KeyCode::Tab => {
                self.commit_text("\t", 1);
                true
            }
            KeyCode::Del => {
                self.delete_backward_notified();
                true
            }
            KeyCode::ForwardDel => {
                self.delete_forward_notified();
                true
            }
            KeyCode::DpadLeft => {
                self.move_cursor_notified(|b| {
                    b.finish_composing();
                    b.move_cursor_left();
                });
                true
            }
            KeyCode::DpadRight => {
                self.move_cursor_notified(|b| {
                    b.finish_composing();
                    b.move_cursor_right();
                });
                true
            }
            KeyCode::MoveHome => {
                self.move_cursor_notified(|b| {
                    b.finish_composing();
                    b.move_cursor_home();
                });
                true
            }
            KeyCode::MoveEnd => {
                self.move_cursor_notified(|b| {
                    b.finish_composing();
                    b.move_cursor_end();
                });
                true
            }
            KeyCode::Escape => {
                self.finish_composing_text();
                true
            }
            KeyCode::DpadUp | KeyCode::DpadDown => false,
            _ => match event.char() {
                Some(ch) => {
                    let text = ch.to_string();
                    self.commit_text(&text, 1);
                    true
                }
                None => false,
            },
        }
    }

    /// Deliver an editor action (`IME_ACTION_DONE` etc.) to listeners.
    /// Returns `false` only for [`ImeAction::Unspecified`].
    pub fn perform_editor_action(&mut self, action: ImeAction) -> bool {
        if action == ImeAction::Unspecified {
            return false;
        }
        for listener in self.listeners.iter_mut() {
            listener.on_editor_action(action);
        }
        true
    }

    // ---- clipboard --------------------------------------------------------

    fn notify_clipboard(&mut self) {
        let text = self.clipboard.text().map(str::to_string);
        for listener in self.listeners.iter_mut() {
            listener.on_clipboard_changed(text.as_deref());
        }
    }

    /// Copy the selected text into the clipboard.
    pub fn copy(&mut self) -> bool {
        let Some(text) = self.buffer.selected_text().map(str::to_string) else {
            return false;
        };
        if !self.clipboard.set_text(text) {
            return false;
        }
        self.notify_clipboard();
        true
    }

    /// Cut the selected text into the clipboard.
    pub fn cut(&mut self) -> bool {
        let Some(text) = self.buffer.selected_text().map(str::to_string) else {
            return false;
        };
        if !self.clipboard.set_text(text) {
            return false;
        }
        let before = self.buffer.text().to_string();
        let old_selection = self.buffer.selection();
        let old_composing = self.buffer.composing();
        self.buffer.delete_selection();
        self.notify_text_mutation(&before, old_selection, old_composing);
        self.notify_clipboard();
        true
    }

    /// Paste the clipboard text over the selection (or at the caret).
    pub fn paste(&mut self) -> bool {
        let Some(text) = self.clipboard.text().map(str::to_string) else {
            return false;
        };
        let before = self.buffer.text().to_string();
        let old_selection = self.buffer.selection();
        let old_composing = self.buffer.composing();
        let changed = self.buffer.insert_text(&text).is_some();
        self.notify_text_mutation(&before, old_selection, old_composing);
        changed
    }
}

// ---------------------------------------------------------------------------
// Keyboard layout state
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KeyboardMode {
    Letters,
    Numbers,
    Symbols,
}

impl KeyboardMode {
    pub const ALL: [KeyboardMode; 3] = [
        KeyboardMode::Letters,
        KeyboardMode::Numbers,
        KeyboardMode::Symbols,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ShiftState {
    Off,
    Shifted,
    CapsLock,
}

/// Soft-keyboard keys. `Char(c)` is the unshifted identity of a character key;
/// [`KeyboardState::resolve_char`] applies shift / caps lock.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KeyId {
    Char(char),
    Shift,
    Backspace,
    Enter,
    Space,
    Comma,
    Period,
    Numbers,
    Symbols,
    Letters,
}

/// A key as drawn by the current layout, with its resolved label.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyCap {
    pub key: KeyId,
    pub label: String,
}

fn row_chars(s: &str) -> Vec<KeyId> {
    s.chars().map(KeyId::Char).collect()
}

/// Layout and modifier state of the soft keyboard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyboardState {
    mode: KeyboardMode,
    shift: ShiftState,
    action: ImeAction,
    last_shift_tap: Option<u64>,
}

impl Default for KeyboardState {
    fn default() -> Self {
        Self::new()
    }
}

impl KeyboardState {
    /// Maximum gap between two shift taps that promotes Shift to Caps Lock.
    pub const DOUBLE_TAP_TIMEOUT_MS: u64 = 300;

    pub fn new() -> Self {
        Self {
            mode: KeyboardMode::Letters,
            shift: ShiftState::Off,
            action: ImeAction::Unspecified,
            last_shift_tap: None,
        }
    }

    pub fn with_action(action: ImeAction) -> Self {
        Self {
            action,
            ..Self::new()
        }
    }

    pub fn mode(&self) -> KeyboardMode {
        self.mode
    }

    pub fn shift(&self) -> ShiftState {
        self.shift
    }

    pub fn is_shifted(&self) -> bool {
        self.shift != ShiftState::Off
    }

    pub fn is_caps_lock(&self) -> bool {
        self.shift == ShiftState::CapsLock
    }

    pub fn action(&self) -> ImeAction {
        self.action
    }

    pub fn set_action(&mut self, action: ImeAction) {
        self.action = action;
    }

    /// Switch keyboard mode. Leaving the current mode resets shift. Entering
    /// the mode that is already active is a no-op.
    pub fn set_mode(&mut self, mode: KeyboardMode) {
        if self.mode != mode {
            self.mode = mode;
            self.shift = ShiftState::Off;
            self.last_shift_tap = None;
        }
    }

    /// Cycle Letters -> Numbers -> Symbols -> Letters.
    pub fn cycle_mode(&mut self) -> KeyboardMode {
        let next = match self.mode {
            KeyboardMode::Letters => KeyboardMode::Numbers,
            KeyboardMode::Numbers => KeyboardMode::Symbols,
            KeyboardMode::Symbols => KeyboardMode::Letters,
        };
        self.set_mode(next);
        self.mode
    }

    pub fn set_shift(&mut self, shift: ShiftState) {
        self.shift = shift;
        self.last_shift_tap = None;
    }

    /// Toggle between Off and Shifted; Caps Lock turns off.
    pub fn toggle_shift(&mut self) -> ShiftState {
        self.shift = match self.shift {
            ShiftState::Off => ShiftState::Shifted,
            ShiftState::Shifted | ShiftState::CapsLock => ShiftState::Off,
        };
        self.last_shift_tap = None;
        self.shift
    }

    /// Toggle Caps Lock (Caps Lock -> Off, anything else -> Caps Lock).
    pub fn toggle_caps_lock(&mut self) -> ShiftState {
        self.shift = match self.shift {
            ShiftState::CapsLock => ShiftState::Off,
            _ => ShiftState::CapsLock,
        };
        self.last_shift_tap = None;
        self.shift
    }

    /// Shift key press with Android-style double-tap caps lock: Off -> Shifted
    /// -> (second tap within [`Self::DOUBLE_TAP_TIMEOUT_MS`]) Caps Lock; a tap
    /// on Caps Lock turns it off.
    pub fn press_shift(&mut self, timestamp_ms: u64) -> ShiftState {
        let double_tap = self
            .last_shift_tap
            .is_some_and(|t| timestamp_ms.saturating_sub(t) <= Self::DOUBLE_TAP_TIMEOUT_MS);
        self.shift = match (self.shift, double_tap) {
            (ShiftState::Off, _) => ShiftState::Shifted,
            (ShiftState::Shifted, true) => ShiftState::CapsLock,
            (ShiftState::Shifted, false) => ShiftState::Off,
            (ShiftState::CapsLock, _) => ShiftState::Off,
        };
        self.last_shift_tap = if self.shift == ShiftState::CapsLock {
            None
        } else {
            Some(timestamp_ms)
        };
        self.shift
    }

    /// Called after a character key is committed: a one-shot shifted state
    /// returns to Off, Caps Lock stays on.
    pub fn consume_shift(&mut self) {
        if self.shift == ShiftState::Shifted {
            self.shift = ShiftState::Off;
        }
        self.last_shift_tap = None;
    }

    /// Character produced by an unshifted key identity under the current mode
    /// and modifier state.
    pub fn resolve_char(&self, c: char) -> char {
        if c.is_ascii_lowercase() {
            if self.shift != ShiftState::Off {
                c.to_ascii_uppercase()
            } else {
                c
            }
        } else if self.shift == ShiftState::Shifted {
            shift_map(c).unwrap_or(c)
        } else {
            c
        }
    }

    pub fn enter_label(&self) -> &'static str {
        self.action.label()
    }

    /// Label for `key` as currently drawn.
    pub fn key_label(&self, key: KeyId) -> String {
        match key {
            KeyId::Char(c) => self.resolve_char(c).to_string(),
            KeyId::Shift => match self.shift {
                ShiftState::CapsLock => "caps".to_string(),
                _ => "shift".to_string(),
            },
            KeyId::Backspace => "\u{232b}".to_string(),
            KeyId::Enter => self.enter_label().to_string(),
            KeyId::Space => " ".to_string(),
            KeyId::Comma => ",".to_string(),
            KeyId::Period => ".".to_string(),
            KeyId::Numbers => "?123".to_string(),
            KeyId::Symbols => "=\\".to_string(),
            KeyId::Letters => "ABC".to_string(),
        }
    }

    /// Key rows for `mode`.
    pub fn row_keys(mode: KeyboardMode) -> Vec<Vec<KeyId>> {
        match mode {
            KeyboardMode::Letters => {
                let row0 = row_chars("qwertyuiop");
                let row1 = row_chars("asdfghjkl");
                let mut row2 = vec![KeyId::Shift];
                row2.extend(row_chars("zxcvbnm"));
                row2.push(KeyId::Backspace);
                let row3 = vec![
                    KeyId::Numbers,
                    KeyId::Comma,
                    KeyId::Space,
                    KeyId::Period,
                    KeyId::Enter,
                ];
                vec![row0, row1, row2, row3]
            }
            KeyboardMode::Numbers => {
                let row0 = row_chars("1234567890");
                let row1 = row_chars("@#$%&*()-+");
                let mut row2 = vec![KeyId::Letters];
                row2.extend(row_chars("'\":;!?/"));
                row2.push(KeyId::Backspace);
                let row3 = vec![
                    KeyId::Symbols,
                    KeyId::Comma,
                    KeyId::Space,
                    KeyId::Period,
                    KeyId::Enter,
                ];
                vec![row0, row1, row2, row3]
            }
            KeyboardMode::Symbols => {
                let row0 = row_chars("[]{}#%^*+=");
                let row1 = row_chars("_\\|~<>€£¥•");
                let mut row2 = vec![KeyId::Letters];
                row2.extend(row_chars(".,?!'\""));
                row2.push(KeyId::Backspace);
                let row3 = vec![
                    KeyId::Numbers,
                    KeyId::Comma,
                    KeyId::Space,
                    KeyId::Period,
                    KeyId::Enter,
                ];
                vec![row0, row1, row2, row3]
            }
        }
    }

    /// Current key rows with resolved labels.
    pub fn rows(&self) -> Vec<Vec<KeyCap>> {
        Self::row_keys(self.mode)
            .into_iter()
            .map(|row| {
                row.into_iter()
                    .map(|key| KeyCap {
                        key,
                        label: self.key_label(key),
                    })
                    .collect()
            })
            .collect()
    }
}

// ---------------------------------------------------------------------------
// Multi-touch key tracking
// ---------------------------------------------------------------------------

/// Axis-aligned key rectangle; half-open on the right and bottom edges.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Rect {
    pub const fn new(left: f32, top: f32, right: f32, bottom: f32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    pub fn from_xywh(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self::new(x, y, x + width, y + height)
    }

    pub fn width(&self) -> f32 {
        self.right - self.left
    }

    pub fn height(&self) -> f32 {
        self.bottom - self.top
    }

    pub fn center(&self) -> (f32, f32) {
        (
            (self.left + self.right) * 0.5,
            (self.top + self.bottom) * 0.5,
        )
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TouchAction {
    Down,
    Move,
    Up,
    Cancel,
}

/// Touch sample from a soft keyboard surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointerEvent {
    pub pointer_id: i32,
    pub action: TouchAction,
    pub x: f32,
    pub y: f32,
    pub timestamp_ms: u64,
}

impl PointerEvent {
    pub fn new(
        pointer_id: i32,
        action: TouchAction,
        x: f32,
        y: f32,
        timestamp_ms: u64,
    ) -> Self {
        Self {
            pointer_id,
            action,
            x,
            y,
            timestamp_ms,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KeyPressKind {
    Press,
    Release,
    Cancel,
    Repeat,
}

/// Key-level event emitted by the multi-touch tracker.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct KeyPressEvent {
    pub pointer_id: i32,
    pub key: KeyId,
    pub kind: KeyPressKind,
    pub timestamp_ms: u64,
}

impl KeyPressEvent {
    pub fn new(pointer_id: i32, key: KeyId, kind: KeyPressKind, timestamp_ms: u64) -> Self {
        Self {
            pointer_id,
            key,
            kind,
            timestamp_ms,
        }
    }
}

/// First key in `keys` whose rectangle contains the point.
pub fn key_at(keys: &[(KeyId, Rect)], x: f32, y: f32) -> Option<KeyId> {
    keys.iter()
        .find(|(_, rect)| rect.contains(x, y))
        .map(|(key, _)| *key)
}

#[derive(Clone, Debug)]
struct PointerState {
    key: Option<KeyId>,
    press_time: u64,
    next_repeat: u64,
}

/// Tracks independent touch pointers over key rectangles and emits press /
/// release / cancel / repeat events. A pointer that slides off a key cancels
/// it; sliding onto another key presses the new one.
#[derive(Clone, Debug)]
pub struct KeyTouchTracker {
    pointers: BTreeMap<i32, PointerState>,
    repeat_delay_ms: u64,
    repeat_interval_ms: u64,
}

impl Default for KeyTouchTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl KeyTouchTracker {
    pub const DEFAULT_REPEAT_DELAY_MS: u64 = 400;
    pub const DEFAULT_REPEAT_INTERVAL_MS: u64 = 60;

    pub fn new() -> Self {
        Self {
            pointers: BTreeMap::new(),
            repeat_delay_ms: Self::DEFAULT_REPEAT_DELAY_MS,
            repeat_interval_ms: Self::DEFAULT_REPEAT_INTERVAL_MS,
        }
    }

    pub fn set_repeat_timing(&mut self, delay_ms: u64, interval_ms: u64) {
        self.repeat_delay_ms = delay_ms;
        self.repeat_interval_ms = interval_ms.max(1);
    }

    pub fn repeat_delay_ms(&self) -> u64 {
        self.repeat_delay_ms
    }

    pub fn repeat_interval_ms(&self) -> u64 {
        self.repeat_interval_ms
    }

    /// Feed one pointer sample. Keys that change state produce events in
    /// order.
    pub fn on_pointer(
        &mut self,
        event: PointerEvent,
        keys: &[(KeyId, Rect)],
    ) -> Vec<KeyPressEvent> {
        let mut out = Vec::new();
        let hit = key_at(keys, event.x, event.y);
        match event.action {
            TouchAction::Down => {
                if let Some(old) = self.pointers.remove(&event.pointer_id) {
                    if let Some(key) = old.key {
                        out.push(KeyPressEvent::new(
                            event.pointer_id,
                            key,
                            KeyPressKind::Cancel,
                            event.timestamp_ms,
                        ));
                    }
                }
                if let Some(key) = hit {
                    out.push(KeyPressEvent::new(
                        event.pointer_id,
                        key,
                        KeyPressKind::Press,
                        event.timestamp_ms,
                    ));
                }
                self.pointers.insert(
                    event.pointer_id,
                    PointerState {
                        key: hit,
                        press_time: event.timestamp_ms,
                        next_repeat: event.timestamp_ms.saturating_add(self.repeat_delay_ms),
                    },
                );
            }
            TouchAction::Move => {
                let Some(state) = self.pointers.get_mut(&event.pointer_id) else {
                    return out;
                };
                if state.key != hit {
                    if let Some(old_key) = state.key {
                        out.push(KeyPressEvent::new(
                            event.pointer_id,
                            old_key,
                            KeyPressKind::Cancel,
                            event.timestamp_ms,
                        ));
                    }
                    if let Some(new_key) = hit {
                        out.push(KeyPressEvent::new(
                            event.pointer_id,
                            new_key,
                            KeyPressKind::Press,
                            event.timestamp_ms,
                        ));
                        state.press_time = event.timestamp_ms;
                        state.next_repeat = event.timestamp_ms.saturating_add(self.repeat_delay_ms);
                    }
                    state.key = hit;
                }
            }
            TouchAction::Up => {
                let Some(state) = self.pointers.remove(&event.pointer_id) else {
                    return out;
                };
                if let Some(key) = state.key {
                    let kind = if hit == Some(key) {
                        KeyPressKind::Release
                    } else {
                        KeyPressKind::Cancel
                    };
                    out.push(KeyPressEvent::new(
                        event.pointer_id,
                        key,
                        kind,
                        event.timestamp_ms,
                    ));
                }
            }
            TouchAction::Cancel => {
                if let Some(state) = self.pointers.remove(&event.pointer_id) {
                    if let Some(key) = state.key {
                        out.push(KeyPressEvent::new(
                            event.pointer_id,
                            key,
                            KeyPressKind::Cancel,
                            event.timestamp_ms,
                        ));
                    }
                }
            }
        }
        out
    }

    /// Emit held-key repeats (Backspace) once the repeat delay has elapsed.
    pub fn advance(&mut self, timestamp_ms: u64) -> Vec<KeyPressEvent> {
        let mut out = Vec::new();
        for (pointer_id, state) in self.pointers.iter_mut() {
            if !matches!(state.key, Some(KeyId::Backspace)) {
                continue;
            }
            while timestamp_ms >= state.next_repeat {
                out.push(KeyPressEvent::new(
                    *pointer_id,
                    KeyId::Backspace,
                    KeyPressKind::Repeat,
                    timestamp_ms,
                ));
                state.next_repeat = state.next_repeat.saturating_add(self.repeat_interval_ms);
            }
        }
        out
    }

    /// Keys currently held down (under any pointer), sorted by key identity.
    pub fn pressed_keys(&self) -> Vec<KeyId> {
        let mut keys: Vec<KeyId> = self
            .pointers
            .values()
            .filter_map(|state| state.key)
            .collect();
        keys.sort_by_key(|k| format!("{k:?}"));
        keys
    }

    pub fn is_pressed(&self, key: KeyId) -> bool {
        self.pointers.values().any(|state| state.key == Some(key))
    }

    pub fn pointer_count(&self) -> usize {
        self.pointers.len()
    }

    pub fn press_time(&self, pointer_id: i32) -> Option<u64> {
        self.pointers.get(&pointer_id).map(|s| s.press_time)
    }

    /// Cancel every active pointer and clear the tracked state.
    pub fn cancel_all(&mut self, timestamp_ms: u64) -> Vec<KeyPressEvent> {
        let mut out = Vec::new();
        for (pointer_id, state) in self.pointers.iter() {
            if let Some(key) = state.key {
                out.push(KeyPressEvent::new(
                    *pointer_id,
                    key,
                    KeyPressKind::Cancel,
                    timestamp_ms,
                ));
            }
        }
        self.pointers.clear();
        out
    }
}

// ---------------------------------------------------------------------------
// Soft keyboard geometry
// ---------------------------------------------------------------------------

/// Build key rectangles for the current layout by splitting the surface into
/// equal-height rows and equal-width keys within each row.
pub fn build_key_rects(state: &KeyboardState, width: f32, height: f32) -> Vec<(KeyId, Rect)> {
    let rows = KeyboardState::row_keys(state.mode());
    if rows.is_empty() || width <= 0.0 || height <= 0.0 {
        return Vec::new();
    }
    let row_height = height / rows.len() as f32;
    let mut out = Vec::new();
    for (row_index, row) in rows.iter().enumerate() {
        if row.is_empty() {
            continue;
        }
        let key_width = width / row.len() as f32;
        let top = row_index as f32 * row_height;
        for (column, key) in row.iter().enumerate() {
            let left = column as f32 * key_width;
            out.push((
                *key,
                Rect::new(left, top, left + key_width, top + row_height),
            ));
        }
    }
    out
}

/// Soft keyboard surface: layout state, key geometry and the multi-touch
/// tracker. Produces [`KeyPressEvent`]s; [`ImeEngine`] turns them into edits.
#[derive(Clone, Debug)]
pub struct SoftKeyboard {
    state: KeyboardState,
    tracker: KeyTouchTracker,
    width: f32,
    height: f32,
}

impl SoftKeyboard {
    pub fn new(width: f32, height: f32) -> Self {
        Self {
            state: KeyboardState::new(),
            tracker: KeyTouchTracker::new(),
            width,
            height,
        }
    }

    pub fn with_action(width: f32, height: f32, action: ImeAction) -> Self {
        Self {
            state: KeyboardState::with_action(action),
            ..Self::new(width, height)
        }
    }

    pub fn state(&self) -> &KeyboardState {
        &self.state
    }

    pub fn state_mut(&mut self) -> &mut KeyboardState {
        &mut self.state
    }

    pub fn tracker(&self) -> &KeyTouchTracker {
        &self.tracker
    }

    pub fn tracker_mut(&mut self) -> &mut KeyTouchTracker {
        &mut self.tracker
    }

    pub fn width(&self) -> f32 {
        self.width
    }

    pub fn height(&self) -> f32 {
        self.height
    }

    pub fn resize(&mut self, width: f32, height: f32) {
        self.width = width;
        self.height = height;
    }

    /// Key rectangles for the current mode.
    pub fn keys(&self) -> Vec<(KeyId, Rect)> {
        build_key_rects(&self.state, self.width, self.height)
    }

    pub fn key_at(&self, x: f32, y: f32) -> Option<KeyId> {
        key_at(&self.keys(), x, y)
    }

    pub fn key_rect(&self, key: KeyId) -> Option<Rect> {
        self.keys()
            .into_iter()
            .find(|(k, _)| *k == key)
            .map(|(_, rect)| rect)
    }

    pub fn key_center(&self, key: KeyId) -> Option<(f32, f32)> {
        self.key_rect(key).map(|rect| rect.center())
    }

    /// Feed a pointer event through the multi-touch tracker.
    pub fn on_touch(&mut self, event: PointerEvent) -> Vec<KeyPressEvent> {
        let keys = self.keys();
        self.tracker.on_pointer(event, &keys)
    }

    /// Tick the repeat clock for held keys.
    pub fn advance(&mut self, timestamp_ms: u64) -> Vec<KeyPressEvent> {
        self.tracker.advance(timestamp_ms)
    }

    pub fn pressed_keys(&self) -> Vec<KeyId> {
        self.tracker.pressed_keys()
    }
}

// ---------------------------------------------------------------------------
// Dictionary, suggestions and autocorrect
// ---------------------------------------------------------------------------

/// Levenshtein edit distance over Unicode scalar values.
pub fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if a.is_empty() {
        return b.len();
    }
    if b.is_empty() {
        return a.len();
    }
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0usize; b.len() + 1];
    for (i, ca) in a.iter().enumerate() {
        cur[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != cb);
            cur[j + 1] = (prev[j + 1] + 1).min(cur[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()]
}

/// A completion candidate with a ranking score (higher is better).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    pub word: String,
    pub score: i64,
}

/// Autocorrection candidate. `distance` is the Levenshtein distance from the
/// typed word (0 = exact dictionary entry).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Correction {
    pub word: String,
    pub distance: usize,
    pub frequency: u32,
}

#[derive(Clone, Debug, Default)]
struct TrieNode {
    children: BTreeMap<char, usize>,
    frequency: u32,
    terminal: bool,
}

/// Case-insensitive trie dictionary for prefix completion, with a word table
/// used for edit-distance autocorrection.
#[derive(Clone, Debug)]
pub struct Dictionary {
    nodes: Vec<TrieNode>,
    words: BTreeMap<String, u32>,
}

impl Default for Dictionary {
    fn default() -> Self {
        Self::new()
    }
}

impl Dictionary {
    pub fn new() -> Self {
        Self {
            nodes: vec![TrieNode::default()],
            words: BTreeMap::new(),
        }
    }

    /// Build a dictionary from words, each with frequency 1.
    pub fn from_words<I, S>(words: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut dictionary = Self::new();
        for word in words {
            dictionary.insert(word.as_ref(), 1);
        }
        dictionary
    }

    /// Insert (or reinforce) a word. Frequencies accumulate on repeats. Words
    /// are stored lowercase. Returns `false` for empty input.
    pub fn insert(&mut self, word: &str, frequency: u32) -> bool {
        let key = word.trim().to_lowercase();
        if key.is_empty() {
            return false;
        }
        let freq = frequency.max(1);
        let mut node = 0usize;
        for ch in key.chars() {
            let next = self.nodes[node].children.get(&ch).copied();
            node = match next {
                Some(index) => index,
                None => {
                    let index = self.nodes.len();
                    self.nodes.push(TrieNode::default());
                    self.nodes[node].children.insert(ch, index);
                    index
                }
            };
        }
        if self.nodes[node].terminal {
            self.nodes[node].frequency = self.nodes[node].frequency.saturating_add(freq);
        } else {
            self.nodes[node].terminal = true;
            self.nodes[node].frequency = freq;
        }
        self.words.insert(key, self.nodes[node].frequency);
        true
    }

    fn find_node(&self, key: &str) -> Option<usize> {
        let mut node = 0usize;
        for ch in key.chars() {
            node = *self.nodes[node].children.get(&ch)?;
        }
        Some(node)
    }

    /// Case-insensitive membership test.
    pub fn contains(&self, word: &str) -> bool {
        let key = word.trim().to_lowercase();
        self.find_node(&key)
            .is_some_and(|node| self.nodes[node].terminal)
    }

    pub fn frequency(&self, word: &str) -> Option<u32> {
        let key = word.trim().to_lowercase();
        let node = self.find_node(&key)?;
        if self.nodes[node].terminal {
            Some(self.nodes[node].frequency)
        } else {
            None
        }
    }

    /// True when some dictionary word (or prefix of one) starts with `prefix`.
    pub fn starts_with(&self, prefix: &str) -> bool {
        self.find_node(&prefix.to_lowercase()).is_some()
    }

    pub fn word_count(&self) -> usize {
        self.words.len()
    }

    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    /// All dictionary words, lowercase, in lexicographic order.
    pub fn words(&self) -> impl Iterator<Item = &str> {
        self.words.keys().map(String::as_str)
    }

    fn collect_words(
        &self,
        node: usize,
        prefix: &mut String,
        prefix_len: usize,
        out: &mut Vec<Suggestion>,
    ) {
        let entry = &self.nodes[node];
        if entry.terminal {
            let extra = prefix.chars().count().saturating_sub(prefix_len) as i64;
            out.push(Suggestion {
                word: prefix.clone(),
                score: entry.frequency as i64 * 100 - extra,
            });
        }
        for (ch, child) in &entry.children {
            prefix.push(*ch);
            self.collect_words(*child, prefix, prefix_len, out);
            prefix.pop();
        }
    }

    /// Prefix completion ranked by frequency (then shorter first, then
    /// lexicographic), at most `limit` results.
    pub fn complete(&self, prefix: &str, limit: usize) -> Vec<Suggestion> {
        if limit == 0 {
            return Vec::new();
        }
        let key = prefix.to_lowercase();
        if key.is_empty() {
            return Vec::new();
        }
        let Some(node) = self.find_node(&key) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let mut buffer = key.clone();
        let key_len = key.chars().count();
        self.collect_words(node, &mut buffer, key_len, &mut out);
        out.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.word.cmp(&b.word)));
        out.truncate(limit);
        out
    }

    /// Closest dictionary word within `max_distance` edits, preferring the
    /// smallest distance, then highest frequency, then shortest word.
    pub fn correct(&self, word: &str, max_distance: usize) -> Option<Correction> {
        let key = word.trim().to_lowercase();
        if key.is_empty() {
            return None;
        }
        let mut best: Option<Correction> = None;
        for (candidate, &frequency) in &self.words {
            let distance = edit_distance(&key, candidate);
            if distance > max_distance {
                continue;
            }
            let take = match &best {
                None => true,
                Some(current) => {
                    (
                        distance,
                        std::cmp::Reverse(frequency),
                        candidate.chars().count(),
                        candidate.as_str(),
                    ) < (
                        current.distance,
                        std::cmp::Reverse(current.frequency),
                        current.word.chars().count(),
                        current.word.as_str(),
                    )
                }
            };
            if take {
                best = Some(Correction {
                    word: candidate.clone(),
                    distance,
                    frequency,
                });
            }
        }
        best
    }
}

/// Suggestion / autocorrect settings around a [`Dictionary`].
#[derive(Clone, Debug)]
pub struct SuggestionEngine {
    dictionary: Dictionary,
    max_suggestions: usize,
    max_edit_distance: usize,
    enabled: bool,
}

impl SuggestionEngine {
    pub const DEFAULT_MAX_SUGGESTIONS: usize = 3;
    pub const DEFAULT_MAX_EDIT_DISTANCE: usize = 2;

    pub fn new(dictionary: Dictionary) -> Self {
        Self {
            dictionary,
            max_suggestions: Self::DEFAULT_MAX_SUGGESTIONS,
            max_edit_distance: Self::DEFAULT_MAX_EDIT_DISTANCE,
            enabled: true,
        }
    }

    pub fn dictionary(&self) -> &Dictionary {
        &self.dictionary
    }

    pub fn dictionary_mut(&mut self) -> &mut Dictionary {
        &mut self.dictionary
    }

    pub fn set_dictionary(&mut self, dictionary: Dictionary) {
        self.dictionary = dictionary;
    }

    pub fn max_suggestions(&self) -> usize {
        self.max_suggestions
    }

    pub fn set_max_suggestions(&mut self, max_suggestions: usize) {
        self.max_suggestions = max_suggestions;
    }

    pub fn max_edit_distance(&self) -> usize {
        self.max_edit_distance
    }

    pub fn set_max_edit_distance(&mut self, max_edit_distance: usize) {
        self.max_edit_distance = max_edit_distance;
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    /// Suggestions for a (partial) word prefix.
    pub fn suggest(&self, prefix: &str) -> Vec<Suggestion> {
        if !self.enabled {
            return Vec::new();
        }
        self.dictionary.complete(prefix, self.max_suggestions)
    }

    /// Best correction for `word`, if one is within the configured edit
    /// distance.
    pub fn autocorrect(&self, word: &str) -> Option<Correction> {
        if !self.enabled {
            return None;
        }
        self.dictionary.correct(word, self.max_edit_distance)
    }
}

// ---------------------------------------------------------------------------
// IME engine
// ---------------------------------------------------------------------------

pub const DEFAULT_KEYBOARD_WIDTH: f32 = 1080.0;
pub const DEFAULT_KEYBOARD_HEIGHT: f32 = 480.0;

/// Apply the capitalization shape of `original` to a lowercase `candidate`:
/// all-uppercase input yields uppercase, an initial capital is kept.
pub fn apply_case(original: &str, candidate: &str) -> String {
    let first = original.chars().find(|c| c.is_alphabetic());
    let Some(first) = first else {
        return candidate.to_string();
    };
    let alpha: Vec<char> = original.chars().filter(|c| c.is_alphabetic()).collect();
    let all_upper = alpha.iter().all(|c| c.is_uppercase());
    if all_upper && alpha.len() > 1 {
        return candidate.to_uppercase();
    }
    if first.is_uppercase() {
        let mut out = String::with_capacity(candidate.len());
        let mut chars = candidate.chars();
        if let Some(c) = chars.next() {
            out.extend(c.to_uppercase());
            out.push_str(chars.as_str());
        }
        out
    } else {
        candidate.to_string()
    }
}

/// Full soft-keyboard IME: layout + multi-touch, word composing with
/// suggestions and autocorrect, clipboard and editor actions over one
/// [`InputConnection`].
pub struct ImeEngine {
    connection: InputConnection,
    keyboard: SoftKeyboard,
    suggestions: SuggestionEngine,
    autocorrect_enabled: bool,
    current_suggestions: Vec<Suggestion>,
}

impl ImeEngine {
    /// Engine with a default text editor and a keyboard at the standard size.
    pub fn new(dictionary: Dictionary) -> Self {
        Self::with_editor_info(dictionary, EditorInfo::default())
    }

    /// Engine configured from `info`: keyboard action label and initial mode
    /// follow the editor's IME action and input type.
    pub fn with_editor_info(dictionary: Dictionary, info: EditorInfo) -> Self {
        let mut keyboard = SoftKeyboard::with_action(
            DEFAULT_KEYBOARD_WIDTH,
            DEFAULT_KEYBOARD_HEIGHT,
            info.ime_action,
        );
        keyboard.state_mut().set_mode(info.input_type.initial_mode());
        Self {
            connection: InputConnection::new(info),
            keyboard,
            suggestions: SuggestionEngine::new(dictionary),
            autocorrect_enabled: true,
            current_suggestions: Vec::new(),
        }
    }

    pub fn connection(&self) -> &InputConnection {
        &self.connection
    }

    pub fn connection_mut(&mut self) -> &mut InputConnection {
        &mut self.connection
    }

    pub fn keyboard(&self) -> &SoftKeyboard {
        &self.keyboard
    }

    pub fn keyboard_mut(&mut self) -> &mut SoftKeyboard {
        &mut self.keyboard
    }

    pub fn suggestion_engine(&self) -> &SuggestionEngine {
        &self.suggestions
    }

    pub fn suggestion_engine_mut(&mut self) -> &mut SuggestionEngine {
        &mut self.suggestions
    }

    /// Suggestions for the word currently being composed.
    pub fn current_suggestions(&self) -> &[Suggestion] {
        &self.current_suggestions
    }

    pub fn autocorrect_enabled(&self) -> bool {
        self.autocorrect_enabled
    }

    pub fn set_autocorrect_enabled(&mut self, enabled: bool) {
        self.autocorrect_enabled = enabled;
    }

    /// Reattach to a different editor field: updates action key and mode,
    /// finishes composing and drops stale suggestions.
    pub fn set_editor_info(&mut self, info: EditorInfo) {
        let action = info.ime_action;
        let mode = info.input_type.initial_mode();
        self.connection.set_info(info);
        self.keyboard.state_mut().set_action(action);
        self.keyboard.state_mut().set_mode(mode);
        self.keyboard.state_mut().set_shift(ShiftState::Off);
        self.connection.finish_composing_text();
        self.current_suggestions.clear();
    }

    pub fn resize_keyboard(&mut self, width: f32, height: f32) {
        self.keyboard.resize(width, height);
    }

    /// Feed a pointer event. Returns the key press events generated, after
    /// applying released keys to the connection.
    pub fn on_touch(&mut self, event: PointerEvent) -> Vec<KeyPressEvent> {
        let events = self.keyboard.on_touch(event);
        self.process_key_events(&events);
        events
    }

    /// Tick held-key repeats (Backspace). Returns the repeat events generated.
    pub fn advance(&mut self, timestamp_ms: u64) -> Vec<KeyPressEvent> {
        let events = self.keyboard.advance(timestamp_ms);
        self.process_key_events(&events);
        events
    }

    fn process_key_events(&mut self, events: &[KeyPressEvent]) {
        for event in events {
            match event.kind {
                KeyPressKind::Press => {
                    if event.key == KeyId::Shift {
                        self.keyboard.state_mut().press_shift(event.timestamp_ms);
                    }
                }
                KeyPressKind::Release => {
                    if event.key != KeyId::Shift {
                        self.activate_key(event.key, event.timestamp_ms);
                    }
                }
                KeyPressKind::Repeat => {
                    if event.key == KeyId::Backspace {
                        self.backspace();
                    }
                }
                KeyPressKind::Cancel => {}
            }
        }
    }

    /// Programmatic tap of a key (shift uses the double-tap clock at t = 0).
    pub fn tap_key(&mut self, key: KeyId) {
        self.tap_key_at(key, 0);
    }

    /// Programmatic tap of a key at `timestamp_ms`.
    pub fn tap_key_at(&mut self, key: KeyId, timestamp_ms: u64) {
        if key == KeyId::Shift {
            self.keyboard.state_mut().press_shift(timestamp_ms);
        } else {
            self.activate_key(key, timestamp_ms);
        }
    }

    /// Apply one released key to the connection and keyboard state.
    pub fn activate_key(&mut self, key: KeyId, timestamp_ms: u64) {
        match key {
            KeyId::Char(c) => self.type_char(c),
            KeyId::Shift => {
                self.keyboard.state_mut().press_shift(timestamp_ms);
            }
            KeyId::Backspace => self.backspace(),
            KeyId::Enter => self.enter(),
            KeyId::Space => self.finalize_word(Some(" ")),
            KeyId::Comma => self.finalize_word(Some(",")),
            KeyId::Period => self.finalize_word(Some(".")),
            KeyId::Numbers => self.keyboard.state_mut().set_mode(KeyboardMode::Numbers),
            KeyId::Symbols => self.keyboard.state_mut().set_mode(KeyboardMode::Symbols),
            KeyId::Letters => self.keyboard.state_mut().set_mode(KeyboardMode::Letters),
        }
    }

    /// Commit literal text at the cursor (candidate bar / paste-like use).
    pub fn type_text(&mut self, text: &str) {
        self.connection.commit_text(text, 1);
        self.current_suggestions.clear();
    }

    /// Apply one suggestion: commits it followed by a space.
    pub fn accept_suggestion(&mut self, index: usize) -> bool {
        let Some(suggestion) = self.current_suggestions.get(index).cloned() else {
            return false;
        };
        let original = self
            .connection
            .composing_text()
            .unwrap_or_default()
            .to_string();
        let word = apply_case(&original, &suggestion.word);
        self.connection.commit_text(&format!("{word} "), 1);
        self.current_suggestions.clear();
        true
    }

    fn type_char(&mut self, key_char: char) {
        let mode = self.keyboard.state().mode();
        let ch = self.keyboard.state().resolve_char(key_char);
        if mode == KeyboardMode::Letters && ch.is_ascii_alphabetic() {
            let mut word = self
                .connection
                .composing_text()
                .map(str::to_string)
                .unwrap_or_default();
            word.push(ch);
            self.connection.set_composing_text(&word, 1);
            self.refresh_suggestions();
        } else {
            self.finalize_word(Some(&ch.to_string()));
        }
        self.keyboard.state_mut().consume_shift();
    }

    /// Commit the current composing word (autocorrected when enabled),
    /// optionally followed by a terminator, and clear suggestions.
    pub fn finalize_word(&mut self, terminator: Option<&str>) {
        let mut out = String::new();
        if let Some(word) = self.connection.composing_text().map(str::to_string) {
            out.push_str(&self.correct_word(&word));
        }
        if let Some(terminator) = terminator {
            out.push_str(terminator);
        }
        if !out.is_empty() {
            self.connection.commit_text(&out, 1);
        }
        self.current_suggestions.clear();
    }

    fn correct_word(&self, word: &str) -> String {
        if !self.autocorrect_enabled || !self.suggestions.is_enabled() {
            return word.to_string();
        }
        let lower = word.to_lowercase();
        if self.suggestions.dictionary().contains(&lower) {
            return word.to_string();
        }
        match self.suggestions.autocorrect(word) {
            Some(correction) if correction.distance > 0 => apply_case(word, &correction.word),
            _ => word.to_string(),
        }
    }

    fn refresh_suggestions(&mut self) {
        match self.connection.composing_text() {
            Some(word) if !word.is_empty() => {
                self.current_suggestions = self.suggestions.suggest(word);
            }
            _ => self.current_suggestions.clear(),
        }
    }

    fn backspace(&mut self) {
        let selection = self.connection.selection();
        if selection.start != selection.end {
            self.connection.delete_surrounding_text(0, 0);
        } else if let Some(word) = self.connection.composing_text().map(str::to_string) {
            let mut chars: Vec<char> = word.chars().collect();
            chars.pop();
            let remaining: String = chars.into_iter().collect();
            self.connection.set_composing_text(&remaining, 1);
        } else {
            self.connection.delete_surrounding_text(1, 0);
        }
        self.refresh_suggestions();
    }

    fn enter(&mut self) {
        let info = self.connection.info().clone();
        self.finalize_word(None);
        match info.ime_action {
            ImeAction::Unspecified | ImeAction::None => {
                if info.input_type.is_multiline() {
                    self.connection.commit_text("\n", 1);
                } else {
                    self.connection.perform_editor_action(ImeAction::Done);
                }
            }
            action => {
                self.connection.perform_editor_action(action);
            }
        }
    }
}
