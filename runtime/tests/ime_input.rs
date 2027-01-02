// SPDX-License-Identifier: GPL-3.0-or-later
//! Integration tests for the clean-room IME / text input engine
//! (`minidex_runtime::ime_input`).

use minidex_runtime::ime_input::*;
use std::cell::RefCell;
use std::rc::Rc;

fn conn() -> InputConnection {
    InputConnection::new(EditorInfo::default())
}

fn dict() -> Dictionary {
    let mut d = Dictionary::new();
    d.insert("hello", 10);
    d.insert("help", 5);
    d.insert("helmet", 2);
    d.insert("the", 20);
    d.insert("world", 8);
    d.insert("cat", 4);
    d
}

struct SharedListener(Rc<RefCell<RecordingListener>>);

impl InputConnectionListener for SharedListener {
    fn on_text_changed(&mut self, change: &TextChange) {
        self.0.borrow_mut().on_text_changed(change);
    }

    fn on_selection_changed(&mut self, selection: TextRange, composing: Option<TextRange>) {
        self.0.borrow_mut().on_selection_changed(selection, composing);
    }

    fn on_editor_action(&mut self, action: ImeAction) {
        self.0.borrow_mut().on_editor_action(action);
    }

    fn on_clipboard_changed(&mut self, text: Option<&str>) {
        self.0.borrow_mut().on_clipboard_changed(text);
    }

    fn on_focus_changed(&mut self, focused: bool) {
        self.0.borrow_mut().on_focus_changed(focused);
    }

    fn on_key_event(&mut self, event: &KeyEvent) {
        self.0.borrow_mut().on_key_event(event);
    }
}

// ---------------------------------------------------------------------------
// Editing buffer / InputConnection
// ---------------------------------------------------------------------------

#[test]
fn set_text_commit_and_cursor_positions() {
    let mut c = conn();
    assert!(c.set_text("hello"));
    assert_eq!(c.text(), "hello");
    assert_eq!(c.buffer().len(), 5);
    assert_eq!(c.cursor(), 5);
    assert_eq!(c.selection(), TextRange::collapsed(5));

    assert!(c.commit_text("!", 1));
    assert_eq!(c.text(), "hello!");
    assert_eq!(c.cursor(), 6);

    // newCursorPosition 0 places the cursor before the committed text.
    assert!(c.commit_text("X", 0));
    assert_eq!(c.text(), "hello!X");
    assert_eq!(c.cursor(), 6);
    assert_eq!(c.get_text_before_cursor(5), "ello!");
    assert_eq!(c.get_text_after_cursor(5), "X");

    // negative positions are relative to the start of the committed text.
    assert!(c.commit_text("YZ", -1));
    assert_eq!(c.text(), "hello!YZX");
    assert_eq!(c.cursor(), 5);
    assert_eq!(c.get_text_before_cursor(10), "hello");
    assert_eq!(c.get_text_after_cursor(10), "!YZX");
}

#[test]
fn commit_replaces_selection_and_reversed_selection() {
    let mut c = conn();
    c.set_text("hello world");
    assert!(c.set_selection(6, 11));
    assert_eq!(c.get_selected_text().as_deref(), Some("world"));
    assert!(c.commit_text("there", 1));
    assert_eq!(c.text(), "hello there");
    assert_eq!(c.cursor(), 11);
    assert!(!c.buffer().has_selection());

    c.set_selection(5, 0);
    assert_eq!(c.selection(), TextRange::new(5, 0));
    assert_eq!(c.buffer().selected_range(), TextRange::new(0, 5));
    assert_eq!(c.get_selected_text().as_deref(), Some("hello"));
    assert!(c.buffer().selected_range().contains(0));
    assert!(!c.buffer().selected_range().contains(5));
}

#[test]
fn commit_text_with_no_composing_and_offset_cursor() {
    let mut c = conn();
    c.set_text("ab");
    c.set_cursor(0);
    assert!(c.commit_text("XYZ", 2)); // end of insertion + 1
    assert_eq!(c.text(), "XYZab");
    assert_eq!(c.cursor(), 4);
    assert_eq!(c.get_selected_text(), None);
}

#[test]
fn delete_surrounding_text_and_code_points() {
    let mut c = conn();
    c.set_text("abcdef");
    c.set_cursor(3);
    assert!(c.delete_surrounding_text(2, 1));
    assert_eq!(c.text(), "aef");
    assert_eq!(c.cursor(), 1);
    assert!(!c.delete_surrounding_text(0, 0));

    c.set_text("abc");
    c.set_selection(1, 2);
    assert!(c.delete_surrounding_text(0, 0)); // deletes the selection
    assert_eq!(c.text(), "ac");
    assert_eq!(c.cursor(), 1);

    c.set_text("a\u{1F600}b"); // "a😀b", emoji is two UTF-16 units
    assert_eq!(c.buffer().len(), 4);
    c.set_cursor(3); // after the emoji
    assert!(c.delete_surrounding_text_in_code_points(1, 0));
    assert_eq!(c.text(), "ab");
    assert_eq!(c.cursor(), 1);

    // The code-unit variant snaps to whole scalar values rather than
    // splitting a surrogate pair.
    c.set_text("a\u{1F600}b");
    c.set_cursor(3);
    assert!(c.delete_surrounding_text(1, 0));
    assert_eq!(c.text(), "ab");
    assert_eq!(c.cursor(), 1);
}

#[test]
fn send_key_event_edits_and_moves_cursor() {
    let mut c = conn();
    c.set_text("abc");
    assert!(c.send_key_event(KeyEvent::down(KeyCode::Enter, 1)));
    assert_eq!(c.text(), "abc\n");
    assert_eq!(c.cursor(), 4);

    // Del removes the newline at the end, then the character before the caret.
    assert!(c.send_key_event(KeyEvent::down(KeyCode::Del, 2)));
    assert_eq!(c.text(), "abc");
    assert_eq!(c.cursor(), 3);
    assert!(c.send_key_event(KeyEvent::down(KeyCode::DpadLeft, 3)));
    assert_eq!(c.cursor(), 2);
    assert!(c.send_key_event(KeyEvent::down(KeyCode::Del, 4)));
    assert_eq!(c.text(), "ac");
    assert_eq!(c.cursor(), 1);

    assert!(c.send_key_event(KeyEvent::down(KeyCode::MoveHome, 5)));
    assert_eq!(c.cursor(), 0);
    assert!(c.send_key_event(KeyEvent::down(KeyCode::ForwardDel, 6)));
    assert_eq!(c.text(), "c");

    assert!(c.send_key_event(KeyEvent::down(KeyCode::Letter('a'), 7).with_meta(MetaState::SHIFT)));
    assert_eq!(c.text(), "Ac");
    assert!(c.send_key_event(KeyEvent::down(KeyCode::Digit(7), 8)));
    assert_eq!(c.text(), "A7c");

    // ctrl/alt shortcuts are not consumed as text.
    assert!(!c.send_key_event(KeyEvent::down(KeyCode::Letter('c'), 9).with_meta(MetaState::CTRL)));
    assert_eq!(c.text(), "A7c");

    // key-up events are surfaced but do not edit.
    assert!(c.send_key_event(KeyEvent::up(KeyCode::Letter('x'), 10)));
    assert_eq!(c.text(), "A7c");
    assert!(!c.send_key_event(KeyEvent::down(KeyCode::DpadUp, 11)));
}

#[test]
fn hardware_key_clears_composing() {
    let mut c = conn();
    c.set_composing_text("hel", 1);
    assert_eq!(c.composing(), Some(TextRange::new(0, 3)));
    assert!(c.send_key_event(KeyEvent::down(KeyCode::Letter('x'), 1)));
    assert_eq!(c.text(), "x");
    assert_eq!(c.composing(), None);
}

#[test]
fn select_all_and_delete_backward_over_utf16() {
    let mut c = conn();
    c.set_text("abc");
    c.set_composing_text("XY", 1);
    assert!(c.select_all());
    assert_eq!(c.composing(), None);
    assert_eq!(c.selection(), TextRange::new(0, 5));
    assert!(c.delete_surrounding_text(0, 0));
    assert_eq!(c.text(), "");

    let mut c = conn();
    c.set_text("a\u{1F600}b");
    assert_eq!(c.cursor(), 4);
    assert!(c.send_key_event(KeyEvent::down(KeyCode::Del, 1)));
    assert_eq!(c.text(), "a\u{1F600}");
    assert_eq!(c.cursor(), 3);
    assert!(c.send_key_event(KeyEvent::down(KeyCode::Del, 2)));
    assert_eq!(c.text(), "a");
    assert_eq!(c.cursor(), 1);

    // Arrow keys step over a whole surrogate pair.
    c.set_text("a\u{1F600}");
    c.set_cursor(3);
    assert!(c.send_key_event(KeyEvent::down(KeyCode::DpadLeft, 3)));
    assert_eq!(c.cursor(), 1);
    assert!(c.send_key_event(KeyEvent::down(KeyCode::DpadRight, 4)));
    assert_eq!(c.cursor(), 3);
}

// ---------------------------------------------------------------------------
// Composing
// ---------------------------------------------------------------------------

#[test]
fn composing_text_and_region_flow() {
    let mut c = conn();
    assert!(c.set_composing_text("hel", 1));
    assert_eq!(c.text(), "hel");
    assert_eq!(c.composing(), Some(TextRange::new(0, 3)));
    assert_eq!(c.composing_text(), Some("hel"));
    assert_eq!(c.cursor(), 3);

    assert!(c.set_composing_text("hello", 1));
    assert_eq!(c.text(), "hello");
    assert_eq!(c.composing(), Some(TextRange::new(0, 5)));
    assert_eq!(c.composing_text(), Some("hello"));

    // commitText replaces the composing text itself.
    assert!(c.commit_text("!", 1));
    assert_eq!(c.text(), "!");
    assert_eq!(c.composing(), None);
    assert_eq!(c.cursor(), 1);

    // finishing composing keeps the text, then a commit inserts after it.
    c.set_text("");
    assert!(c.set_composing_text("hello", 1));
    assert!(c.finish_composing_text());
    assert_eq!(c.composing_text(), None);
    assert!(c.commit_text("!", 1));
    assert_eq!(c.text(), "hello!");
    assert_eq!(c.cursor(), 6);

    // setComposingRegion marks existing text without moving the cursor.
    c.set_text("hello world");
    c.set_cursor(0);
    assert!(c.set_composing_region(0, 5));
    assert_eq!(c.composing(), Some(TextRange::new(0, 5)));
    assert_eq!(c.composing_text(), Some("hello"));
    assert_eq!(c.cursor(), 0);

    // negative bounds rejected; an empty region clears composing.
    assert!(!c.set_composing_region(-1, 3));
    assert!(c.set_composing_region(2, 2));
    assert_eq!(c.composing(), None);

    // finishing composing keeps the text and clears the span.
    assert!(c.set_composing_region(0, 5));
    assert!(c.finish_composing_text());
    assert_eq!(c.composing(), None);
    assert_eq!(c.text(), "hello world");
    assert!(!c.finish_composing_text());
}

#[test]
fn composing_replaces_selection_and_is_replaced_by_commit() {
    let mut c = conn();
    c.set_text("hello world");
    c.set_selection(6, 11);
    assert!(c.set_composing_text("wor", 1));
    assert_eq!(c.text(), "hello wor");
    assert_eq!(c.composing(), Some(TextRange::new(6, 9)));
    assert_eq!(c.cursor(), 9);
    assert!(c.commit_text("world", 1));
    assert_eq!(c.text(), "hello world");
    assert_eq!(c.composing(), None);
    assert_eq!(c.cursor(), 11);
}

#[test]
fn cursor_movement_finishes_composing_and_edits_shift_the_span() {
    let mut c = conn();
    c.set_text("abc");
    c.set_cursor(3);
    c.set_composing_text("XY", 1);
    assert_eq!(c.text(), "abcXY");
    assert_eq!(c.composing(), Some(TextRange::new(3, 5)));
    assert!(c.set_selection(1, 1));
    assert_eq!(c.composing(), None);
    assert_eq!(c.text(), "abcXY");

    // Editing before a composing span shifts it; editing inside clears it.
    let mut buf = EditBuffer::from_text("abc");
    buf.set_cursor(3);
    assert!(buf.set_composing_region(1, 3));
    buf.replace_range(TextRange::collapsed(0), "Z");
    assert_eq!(buf.text(), "Zabc");
    assert_eq!(buf.composing(), Some(TextRange::new(2, 4)));
    assert_eq!(buf.composing_text(), Some("bc"));
    buf.replace_range(TextRange::new(2, 3), "x");
    assert_eq!(buf.text(), "Zaxc");
    assert_eq!(buf.composing(), None);
}

// ---------------------------------------------------------------------------
// Clipboard
// ---------------------------------------------------------------------------

#[test]
fn clipboard_copy_cut_paste_on_connection() {
    let mut c = conn();
    c.set_text("hello world");
    assert!(!c.copy());
    assert!(!c.cut());
    assert!(!c.paste());

    assert!(c.set_selection(0, 5));
    assert!(c.copy());
    assert_eq!(c.clipboard().text(), Some("hello"));
    assert_eq!(c.text(), "hello world");

    assert!(c.set_selection(6, 11));
    assert!(c.paste());
    assert_eq!(c.text(), "hello hello");
    assert_eq!(c.cursor(), 11);

    // cut removes the selection into the clipboard.
    assert!(c.set_selection(0, 5));
    assert!(c.cut());
    assert_eq!(c.text(), " hello");
    assert_eq!(c.cursor(), 0);
    assert_eq!(c.clipboard().text(), Some("hello"));

    assert!(c.set_cursor(6));
    assert!(c.paste());
    assert_eq!(c.text(), " hellohello");
    assert_eq!(c.cursor(), 11);
}

#[test]
fn clipboard_buffer_helpers() {
    let mut clip = Clipboard::new();
    assert!(!clip.has_text());
    assert!(!clip.set_text(""));
    clip.set_text("one");
    assert!(clip.has_text());

    let mut buf = EditBuffer::from_text("one two");
    buf.set_selection(0, 3);
    assert!(clip.copy_from(&mut buf));
    assert_eq!(buf.text(), "one two");

    buf.set_selection(4, 7);
    assert!(clip.paste_into(&mut buf));
    assert_eq!(buf.text(), "one one");
    assert_eq!(buf.cursor(), 7);

    buf.select_all();
    assert!(clip.cut_from(&mut buf));
    assert_eq!(buf.text(), "");
    assert_eq!(clip.text(), Some("one one"));

    clip.clear();
    assert!(!clip.has_text());
    assert!(!clip.paste_into(&mut buf));
}

// ---------------------------------------------------------------------------
// Listeners and focus
// ---------------------------------------------------------------------------

#[test]
fn listeners_receive_lifecycle_events() {
    let mut c = conn();
    let log = Rc::new(RefCell::new(RecordingListener::new()));
    c.add_listener(SharedListener(log.clone()));
    assert_eq!(c.listener_count(), 1);

    c.focus();
    c.focus(); // focus events fire only on change
    c.set_text("abc");
    c.set_selection(1, 2);
    assert!(c.copy());
    assert!(c.set_composing_region(0, 2));
    assert!(c.finish_composing_text());
    assert!(c.perform_editor_action(ImeAction::Send));
    assert!(!c.perform_editor_action(ImeAction::Unspecified));
    c.send_key_event(KeyEvent::down(KeyCode::Enter, 42));
    c.clear_focus();

    let events = log.borrow().events.clone();
    assert_eq!(events[0], ListenerEvent::FocusChanged(true));
    assert!(matches!(events[1], ListenerEvent::TextChanged(_)));
    assert!(events.contains(&ListenerEvent::ClipboardChanged(Some("b".to_string()))));
    assert!(events.contains(&ListenerEvent::EditorAction(ImeAction::Send)));
    assert!(events.contains(&ListenerEvent::KeyEvent(KeyEvent::down(
        KeyCode::Enter,
        42
    ))));
    assert_eq!(events.last(), Some(&ListenerEvent::FocusChanged(false)));
    assert_eq!(log.borrow().actions(), vec![ImeAction::Send]);
    assert_eq!(log.borrow().text_changes().len(), 2); // set_text + Enter newline

    // RecordingListener works standalone too.
    let mut rec = RecordingListener::new();
    rec.on_selection_changed(TextRange::new(0, 1), None);
    rec.on_text_changed(&TextChange {
        before: "a".into(),
        after: "ab".into(),
        selection: TextRange::collapsed(2),
        composing: None,
    });
    assert_eq!(rec.events.len(), 2);
    assert_eq!(rec.text_changes()[0].after, "ab");
    rec.clear();
    assert!(rec.events.is_empty());
}

// ---------------------------------------------------------------------------
// Keyboard layout state
// ---------------------------------------------------------------------------

#[test]
fn keyboard_modes_shift_and_caps_lock() {
    let mut kb = KeyboardState::new();
    assert_eq!(kb.mode(), KeyboardMode::Letters);
    assert_eq!(kb.shift(), ShiftState::Off);
    assert!(!kb.is_shifted());
    assert_eq!(kb.resolve_char('a'), 'a');

    kb.set_shift(ShiftState::Shifted);
    assert_eq!(kb.resolve_char('a'), 'A');
    assert_eq!(kb.resolve_char('1'), '!');
    kb.consume_shift();
    assert_eq!(kb.shift(), ShiftState::Off);

    // single tap -> shifted, quick second tap -> caps lock, tap again -> off.
    assert_eq!(kb.press_shift(1_000), ShiftState::Shifted);
    assert_eq!(kb.press_shift(1_100), ShiftState::CapsLock);
    assert!(kb.is_caps_lock());
    assert_eq!(kb.resolve_char('b'), 'B');
    assert_eq!(kb.resolve_char('2'), '2');
    assert_eq!(kb.press_shift(1_500), ShiftState::Off);
    assert_eq!(kb.press_shift(2_000), ShiftState::Shifted);
    assert_eq!(kb.press_shift(3_000), ShiftState::Off); // slow second tap toggles off

    kb.set_shift(ShiftState::Shifted);
    kb.set_mode(KeyboardMode::Numbers);
    assert_eq!(kb.shift(), ShiftState::Off);
    assert_eq!(kb.mode(), KeyboardMode::Numbers);
    assert_eq!(kb.cycle_mode(), KeyboardMode::Symbols);
    assert_eq!(kb.cycle_mode(), KeyboardMode::Letters);
    assert_eq!(kb.toggle_shift(), ShiftState::Shifted);
    assert_eq!(kb.toggle_shift(), ShiftState::Off);
    assert_eq!(kb.toggle_caps_lock(), ShiftState::CapsLock);
    assert_eq!(kb.toggle_caps_lock(), ShiftState::Off);
}

#[test]
fn keyboard_layout_rows_and_labels() {
    let mut kb = KeyboardState::with_action(ImeAction::Search);
    let rows = kb.rows();
    assert_eq!(rows.len(), 4);
    assert_eq!(
        rows[0][0],
        KeyCap {
            key: KeyId::Char('q'),
            label: "q".into()
        }
    );
    assert_eq!(rows[0].len(), 10);
    assert_eq!(rows[2][0].key, KeyId::Shift);
    assert_eq!(rows[2].last().unwrap().key, KeyId::Backspace);
    assert_eq!(rows[3][0].key, KeyId::Numbers);
    assert_eq!(rows[3].last().unwrap().label, "search");

    kb.set_shift(ShiftState::Shifted);
    assert_eq!(kb.rows()[0][0].label, "Q");
    assert_eq!(kb.key_label(KeyId::Shift), "shift");
    kb.set_shift(ShiftState::CapsLock);
    assert_eq!(kb.key_label(KeyId::Shift), "caps");

    kb.set_mode(KeyboardMode::Numbers);
    let number_rows = kb.rows();
    assert_eq!(
        number_rows[0][0],
        KeyCap {
            key: KeyId::Char('1'),
            label: "1".into()
        }
    );
    assert_eq!(number_rows[0][9].key, KeyId::Char('0'));
    assert!(number_rows[2].contains(&KeyCap {
        key: KeyId::Backspace,
        label: "\u{232b}".into()
    }));

    kb.set_mode(KeyboardMode::Symbols);
    let symbol_rows = kb.rows();
    assert_eq!(symbol_rows[0][0].key, KeyId::Char('['));
    assert_eq!(kb.enter_label(), "search");
    assert_eq!(kb.key_label(KeyId::Symbols), "=\\");
    assert_eq!(kb.key_label(KeyId::Letters), "ABC");
    assert_eq!(kb.key_label(KeyId::Numbers), "?123");

    let mut done = KeyboardState::with_action(ImeAction::Done);
    assert_eq!(done.enter_label(), "done");
    done.set_action(ImeAction::Next);
    assert_eq!(done.key_label(KeyId::Enter), "next");
    assert_eq!(KeyboardState::with_action(ImeAction::Send).enter_label(), "send");
    assert_eq!(
        KeyboardState::with_action(ImeAction::Unspecified).enter_label(),
        "return"
    );
    assert_eq!(
        KeyboardState::with_action(ImeAction::None).enter_label(),
        "return"
    );
}

#[test]
fn ime_action_android_codes_and_labels() {
    for (code, action) in [
        (0, ImeAction::Unspecified),
        (1, ImeAction::None),
        (2, ImeAction::Go),
        (3, ImeAction::Search),
        (4, ImeAction::Send),
        (5, ImeAction::Next),
        (6, ImeAction::Done),
        (7, ImeAction::Previous),
    ] {
        assert_eq!(ImeAction::from_android(code), Some(action));
        assert_eq!(action.android_code(), code);
    }
    assert_eq!(ImeAction::from_android(99), None);
    assert!(ImeAction::Done.is_action());
    assert!(ImeAction::Next.is_action());
    assert!(ImeAction::Search.is_action());
    assert!(ImeAction::Send.is_action());
    assert!(!ImeAction::None.is_action());
    assert!(!ImeAction::Unspecified.is_action());
    assert_eq!(ImeAction::Done.label(), "done");
    assert_eq!(ImeAction::Next.label(), "next");
    assert_eq!(ImeAction::Search.label(), "search");
    assert_eq!(ImeAction::Send.label(), "send");
}

// ---------------------------------------------------------------------------
// Geometry and multi-touch
// ---------------------------------------------------------------------------

#[test]
fn soft_keyboard_geometry_and_mode_layout() {
    let mut kb = SoftKeyboard::new(1000.0, 400.0);
    let keys = kb.keys();
    assert_eq!(keys.len(), 10 + 9 + 9 + 5);
    let q = kb.key_rect(KeyId::Char('q')).unwrap();
    assert_eq!(q, Rect::new(0.0, 0.0, 100.0, 100.0));
    assert_eq!(kb.key_at(50.0, 50.0), Some(KeyId::Char('q')));
    assert_eq!(kb.key_at(50.0, 99.9), Some(KeyId::Char('q')));
    assert_eq!(kb.key_at(50.0, 100.0), Some(KeyId::Char('a')));
    assert_eq!(kb.key_at(-1.0, 10.0), None);
    assert_eq!(kb.key_at(1000.0, 10.0), None);
    assert_eq!(kb.key_center(KeyId::Enter), Some((900.0, 350.0)));

    kb.state_mut().set_mode(KeyboardMode::Numbers);
    assert_eq!(kb.key_at(50.0, 50.0), Some(KeyId::Char('1')));
    assert!(kb.key_rect(KeyId::Shift).is_none());
    assert!(kb.key_rect(KeyId::Letters).is_some());

    // zero-sized keys yield no geometry.
    assert!(build_key_rects(kb.state(), 0.0, 400.0).is_empty());
}

#[test]
fn multi_touch_key_tracker_press_release_cancel() {
    let keys = vec![
        (KeyId::Shift, Rect::new(0.0, 0.0, 100.0, 100.0)),
        (KeyId::Char('a'), Rect::new(100.0, 0.0, 200.0, 100.0)),
        (KeyId::Backspace, Rect::new(200.0, 0.0, 300.0, 100.0)),
        (KeyId::Char('b'), Rect::new(0.0, 100.0, 100.0, 200.0)),
    ];
    let mut t = KeyTouchTracker::new();

    // pointer 1 presses and holds shift; pointer 2 presses and releases 'a'.
    let ev = t.on_pointer(PointerEvent::new(1, TouchAction::Down, 50.0, 50.0, 10), &keys);
    assert_eq!(
        ev,
        vec![KeyPressEvent::new(1, KeyId::Shift, KeyPressKind::Press, 10)]
    );
    let ev = t.on_pointer(PointerEvent::new(2, TouchAction::Down, 150.0, 50.0, 20), &keys);
    assert_eq!(
        ev,
        vec![KeyPressEvent::new(
            2,
            KeyId::Char('a'),
            KeyPressKind::Press,
            20
        )]
    );
    assert_eq!(t.pointer_count(), 2);
    assert!(t.is_pressed(KeyId::Shift));
    assert!(t.is_pressed(KeyId::Char('a')));
    assert_eq!(t.pressed_keys().len(), 2);
    assert_eq!(t.press_time(1), Some(10));
    assert_eq!(t.press_time(99), None);

    let ev = t.on_pointer(PointerEvent::new(2, TouchAction::Up, 150.0, 50.0, 30), &keys);
    assert_eq!(
        ev,
        vec![KeyPressEvent::new(
            2,
            KeyId::Char('a'),
            KeyPressKind::Release,
            30
        )]
    );
    assert!(!t.is_pressed(KeyId::Char('a')));

    // pointer 1 slides off shift -> cancel, then up outside -> nothing.
    let ev = t.on_pointer(PointerEvent::new(1, TouchAction::Move, 500.0, 500.0, 40), &keys);
    assert_eq!(
        ev,
        vec![KeyPressEvent::new(
            1,
            KeyId::Shift,
            KeyPressKind::Cancel,
            40
        )]
    );
    assert_eq!(t.pointer_count(), 1);
    let ev = t.on_pointer(PointerEvent::new(1, TouchAction::Up, 500.0, 500.0, 50), &keys);
    assert!(ev.is_empty());
    assert_eq!(t.pointer_count(), 0);

    // pointer 3 starts outside, slides onto 'b' (pressed) and releases there.
    let ev = t.on_pointer(PointerEvent::new(3, TouchAction::Down, 500.0, 500.0, 60), &keys);
    assert!(ev.is_empty());
    assert_eq!(t.pointer_count(), 1);
    let ev = t.on_pointer(PointerEvent::new(3, TouchAction::Move, 50.0, 150.0, 70), &keys);
    assert_eq!(
        ev,
        vec![KeyPressEvent::new(
            3,
            KeyId::Char('b'),
            KeyPressKind::Press,
            70
        )]
    );
    let ev = t.on_pointer(PointerEvent::new(3, TouchAction::Move, 50.0, 150.0, 75), &keys);
    assert!(ev.is_empty());
    let ev = t.on_pointer(PointerEvent::new(3, TouchAction::Up, 50.0, 150.0, 80), &keys);
    assert_eq!(
        ev,
        vec![KeyPressEvent::new(
            3,
            KeyId::Char('b'),
            KeyPressKind::Release,
            80
        )]
    );

    // cancel action releases the tracked pointer.
    t.on_pointer(PointerEvent::new(4, TouchAction::Down, 150.0, 50.0, 90), &keys);
    let ev = t.on_pointer(PointerEvent::new(4, TouchAction::Cancel, 150.0, 50.0, 95), &keys);
    assert_eq!(
        ev,
        vec![KeyPressEvent::new(
            4,
            KeyId::Char('a'),
            KeyPressKind::Cancel,
            95
        )]
    );
    assert_eq!(t.pointer_count(), 0);

    // a new Down for an existing pointer cancels the old key first.
    t.on_pointer(PointerEvent::new(5, TouchAction::Down, 150.0, 50.0, 100), &keys);
    let ev = t.on_pointer(PointerEvent::new(5, TouchAction::Down, 50.0, 150.0, 110), &keys);
    assert_eq!(
        ev,
        vec![
            KeyPressEvent::new(5, KeyId::Char('a'), KeyPressKind::Cancel, 110),
            KeyPressEvent::new(5, KeyId::Char('b'), KeyPressKind::Press, 110),
        ]
    );
    let ev = t.cancel_all(120);
    assert_eq!(
        ev,
        vec![KeyPressEvent::new(
            5,
            KeyId::Char('b'),
            KeyPressKind::Cancel,
            120
        )]
    );
    assert_eq!(t.pointer_count(), 0);
}

#[test]
fn held_backspace_repeats_after_delay() {
    let keys = vec![(KeyId::Backspace, Rect::new(0.0, 0.0, 100.0, 100.0))];
    let mut t = KeyTouchTracker::new();
    t.set_repeat_timing(400, 80);
    assert_eq!(t.repeat_delay_ms(), 400);
    assert_eq!(t.repeat_interval_ms(), 80);

    let ev = t.on_pointer(PointerEvent::new(1, TouchAction::Down, 10.0, 10.0, 1_000), &keys);
    assert_eq!(ev.len(), 1);
    assert!(t.advance(1_399).is_empty());
    let ev = t.advance(1_400);
    assert_eq!(
        ev,
        vec![KeyPressEvent::new(
            1,
            KeyId::Backspace,
            KeyPressKind::Repeat,
            1_400
        )]
    );

    let ev = t.advance(1_600);
    assert_eq!(ev.len(), 2);
    assert!(ev.iter().all(|e| e.kind == KeyPressKind::Repeat));

    let ev = t.on_pointer(PointerEvent::new(1, TouchAction::Up, 10.0, 10.0, 1_650), &keys);
    assert_eq!(
        ev,
        vec![KeyPressEvent::new(
            1,
            KeyId::Backspace,
            KeyPressKind::Release,
            1_650
        )]
    );
    assert!(t.advance(2_000).is_empty());
}

// ---------------------------------------------------------------------------
// IME engine: typing, suggestions, autocorrect, actions
// ---------------------------------------------------------------------------

#[test]
fn engine_types_composing_word_with_suggestions() {
    let mut engine = ImeEngine::new(dict());
    engine.tap_key(KeyId::Char('h'));
    engine.tap_key(KeyId::Char('e'));
    engine.tap_key(KeyId::Char('l'));
    assert_eq!(engine.connection().text(), "hel");
    assert_eq!(engine.connection().cursor(), 3);
    assert_eq!(engine.connection().composing_text(), Some("hel"));
    let words: Vec<&str> = engine
        .current_suggestions()
        .iter()
        .map(|s| s.word.as_str())
        .collect();
    assert_eq!(words, vec!["hello", "help", "helmet"]);

    assert!(engine.accept_suggestion(0));
    assert_eq!(engine.connection().text(), "hello ");
    assert_eq!(engine.connection().cursor(), 6);
    assert_eq!(engine.connection().composing_text(), None);
    assert!(engine.current_suggestions().is_empty());
    assert!(!engine.accept_suggestion(0));

    // an exact dictionary word is kept as typed on space.
    engine.tap_key(KeyId::Char('c'));
    engine.tap_key(KeyId::Char('a'));
    engine.tap_key(KeyId::Char('t'));
    assert_eq!(engine.connection().composing_text(), Some("cat"));
    engine.tap_key(KeyId::Space);
    assert_eq!(engine.connection().text(), "hello cat ");
    assert_eq!(engine.connection().composing_text(), None);
}

#[test]
fn engine_shift_and_caps_lock_typing() {
    let mut engine = ImeEngine::new(dict());
    engine.set_autocorrect_enabled(false);
    engine.tap_key_at(KeyId::Shift, 1_000);
    assert_eq!(engine.keyboard().state().shift(), ShiftState::Shifted);
    engine.tap_key_at(KeyId::Char('h'), 1_050);
    assert_eq!(engine.connection().text(), "H");
    assert_eq!(engine.keyboard().state().shift(), ShiftState::Off);

    // double tap shift -> caps lock; stays on across letters.
    engine.tap_key_at(KeyId::Shift, 2_000);
    engine.tap_key_at(KeyId::Shift, 2_100);
    assert!(engine.keyboard().state().is_caps_lock());
    engine.tap_key_at(KeyId::Char('i'), 2_200);
    engine.tap_key_at(KeyId::Char('!'), 2_300);
    assert_eq!(engine.connection().text(), "HI!");
    assert!(engine.keyboard().state().is_caps_lock());
    engine.tap_key_at(KeyId::Shift, 2_400);
    assert_eq!(engine.keyboard().state().shift(), ShiftState::Off);
}

#[test]
fn engine_mode_switch_and_numbers() {
    let mut engine = ImeEngine::new(dict());
    engine.tap_key(KeyId::Numbers);
    assert_eq!(engine.keyboard().state().mode(), KeyboardMode::Numbers);
    engine.tap_key(KeyId::Char('4'));
    engine.tap_key(KeyId::Char('2'));
    assert_eq!(engine.connection().text(), "42");
    assert_eq!(engine.connection().composing_text(), None);

    engine.tap_key(KeyId::Letters);
    assert_eq!(engine.keyboard().state().mode(), KeyboardMode::Letters);
    engine.tap_key(KeyId::Symbols);
    assert_eq!(engine.keyboard().state().mode(), KeyboardMode::Symbols);
    engine.tap_key(KeyId::Char('['));
    assert_eq!(engine.connection().text(), "42[");
    engine.tap_key(KeyId::Numbers);
    assert_eq!(engine.keyboard().state().mode(), KeyboardMode::Numbers);
}

#[test]
fn engine_autocorrect_on_space_and_punctuation() {
    let mut engine = ImeEngine::new(dict());
    for ch in "teh".chars() {
        engine.tap_key(KeyId::Char(ch));
    }
    assert_eq!(engine.connection().composing_text(), Some("teh"));
    engine.tap_key(KeyId::Space);
    assert_eq!(engine.connection().text(), "the ");
    assert_eq!(engine.connection().composing_text(), None);

    // exact dictionary words are untouched.
    for ch in "hello".chars() {
        engine.tap_key(KeyId::Char(ch));
    }
    engine.tap_key(KeyId::Space);
    assert_eq!(engine.connection().text(), "the hello ");

    // capitalization shape is preserved.
    for ch in "Teh".chars() {
        engine.tap_key(KeyId::Char(ch));
    }
    engine.tap_key(KeyId::Space);
    assert_eq!(engine.connection().text(), "the hello The ");

    // punctuation finalizes and corrects too.
    for ch in "teh".chars() {
        engine.tap_key(KeyId::Char(ch));
    }
    engine.tap_key(KeyId::Period);
    assert_eq!(engine.connection().text(), "the hello The the.");

    // autocorrect can be turned off.
    engine.set_autocorrect_enabled(false);
    for ch in "teh".chars() {
        engine.tap_key(KeyId::Char(ch));
    }
    engine.tap_key(KeyId::Space);
    assert_eq!(engine.connection().text(), "the hello The the.teh ");
}

#[test]
fn engine_backspace_edits_composing_and_text() {
    let mut engine = ImeEngine::new(dict());
    for ch in "hel".chars() {
        engine.tap_key(KeyId::Char(ch));
    }
    engine.tap_key(KeyId::Backspace);
    assert_eq!(engine.connection().text(), "he");
    assert_eq!(engine.connection().composing_text(), Some("he"));
    let words: Vec<&str> = engine
        .current_suggestions()
        .iter()
        .map(|s| s.word.as_str())
        .collect();
    assert_eq!(words, vec!["hello", "help", "helmet"]);

    engine.tap_key(KeyId::Backspace);
    engine.tap_key(KeyId::Backspace);
    assert_eq!(engine.connection().text(), "");
    assert_eq!(engine.connection().composing_text(), None);
    assert!(engine.current_suggestions().is_empty());

    // deleting across a finalized word
    for ch in "cat".chars() {
        engine.tap_key(KeyId::Char(ch));
    }
    engine.tap_key(KeyId::Space);
    assert_eq!(engine.connection().text(), "cat ");
    engine.tap_key(KeyId::Backspace);
    assert_eq!(engine.connection().text(), "cat");
    engine.connection_mut().set_selection(0, 3);
    engine.tap_key(KeyId::Backspace);
    assert_eq!(engine.connection().text(), "");
}

#[test]
fn engine_ime_actions_done_next_search_send_and_enter() {
    for action in [
        ImeAction::Done,
        ImeAction::Next,
        ImeAction::Search,
        ImeAction::Send,
        ImeAction::Go,
        ImeAction::Previous,
    ] {
        let info = EditorInfo::text().with_action(action);
        let mut engine = ImeEngine::with_editor_info(dict(), info);
        let log = Rc::new(RefCell::new(RecordingListener::new()));
        engine
            .connection_mut()
            .add_listener(SharedListener(log.clone()));
        for ch in "cat".chars() {
            engine.tap_key(KeyId::Char(ch));
        }
        engine.tap_key(KeyId::Enter);
        assert_eq!(engine.connection().text(), "cat", "action {action:?}");
        assert_eq!(engine.connection().composing_text(), None);
        assert_eq!(log.borrow().actions(), vec![action]);
        assert_eq!(engine.keyboard().state().action(), action);
        assert_eq!(engine.keyboard().state().enter_label(), action.label());
    }

    // multi-line editors insert a newline, single-line text defaults to Done.
    let mut multi = ImeEngine::with_editor_info(dict(), EditorInfo::multiline());
    for ch in "cat".chars() {
        multi.tap_key(KeyId::Char(ch));
    }
    multi.tap_key(KeyId::Enter);
    assert_eq!(multi.connection().text(), "cat\n");

    let mut single = ImeEngine::new(dict());
    let log = Rc::new(RefCell::new(RecordingListener::new()));
    single
        .connection_mut()
        .add_listener(SharedListener(log.clone()));
    for ch in "cat".chars() {
        single.tap_key(KeyId::Char(ch));
    }
    single.tap_key(KeyId::Enter);
    assert_eq!(single.connection().text(), "cat");
    assert_eq!(log.borrow().actions(), vec![ImeAction::Done]);
}

#[test]
fn engine_touch_events_type_through_layout_geometry() {
    let mut engine = ImeEngine::new(dict());
    engine.resize_keyboard(1000.0, 400.0);
    let (qx, qy) = engine.keyboard().key_center(KeyId::Char('q')).unwrap();
    let ev = engine.on_touch(PointerEvent::new(1, TouchAction::Down, qx, qy, 10));
    assert_eq!(
        ev,
        vec![KeyPressEvent::new(
            1,
            KeyId::Char('q'),
            KeyPressKind::Press,
            10
        )]
    );
    assert_eq!(engine.connection().text(), ""); // committed on release
    let ev = engine.on_touch(PointerEvent::new(1, TouchAction::Up, qx, qy, 20));
    assert_eq!(
        ev,
        vec![KeyPressEvent::new(
            1,
            KeyId::Char('q'),
            KeyPressKind::Release,
            20
        )]
    );
    assert_eq!(engine.connection().text(), "q");
    assert_eq!(engine.connection().composing_text(), Some("q"));

    // multi-touch chord: hold shift with pointer 2 while pointer 3 taps 'a'.
    let (sx, sy) = engine.keyboard().key_center(KeyId::Shift).unwrap();
    let (ax, ay) = engine.keyboard().key_center(KeyId::Char('a')).unwrap();
    engine.on_touch(PointerEvent::new(2, TouchAction::Down, sx, sy, 100));
    assert_eq!(engine.keyboard().state().shift(), ShiftState::Shifted);
    engine.on_touch(PointerEvent::new(3, TouchAction::Down, ax, ay, 110));
    engine.on_touch(PointerEvent::new(3, TouchAction::Up, ax, ay, 120));
    engine.on_touch(PointerEvent::new(2, TouchAction::Up, sx, sy, 130));
    assert_eq!(engine.connection().text(), "qA");
    assert_eq!(engine.keyboard().state().shift(), ShiftState::Off);

    // dragging off a key cancels it: no text is produced.
    let before = engine.connection().text().to_string();
    engine.on_touch(PointerEvent::new(4, TouchAction::Down, qx, qy, 200));
    engine.on_touch(PointerEvent::new(4, TouchAction::Move, 500.0, 500.0, 210));
    engine.on_touch(PointerEvent::new(4, TouchAction::Up, 500.0, 500.0, 220));
    assert_eq!(engine.connection().text(), before);
}

#[test]
fn engine_long_press_backspace_repeats() {
    let mut engine = ImeEngine::new(dict());
    engine.resize_keyboard(1000.0, 400.0);
    engine.type_text("abc");
    let (bx, by) = engine
        .keyboard()
        .key_center(KeyId::Backspace)
        .unwrap();
    let events = engine.on_touch(PointerEvent::new(1, TouchAction::Down, bx, by, 1_000));
    assert_eq!(events[0].kind, KeyPressKind::Press);
    assert!(engine.advance(1_200).is_empty());
    let repeats = engine.advance(1_400);
    assert_eq!(
        repeats,
        vec![KeyPressEvent::new(
            1,
            KeyId::Backspace,
            KeyPressKind::Repeat,
            1_400
        )]
    );
    assert_eq!(engine.connection().text(), "ab");
    let repeats = engine.advance(1_520);
    assert_eq!(repeats.len(), 2);
    assert_eq!(engine.connection().text(), "");
    engine.on_touch(PointerEvent::new(1, TouchAction::Up, bx, by, 1_600));
    assert_eq!(engine.connection().text(), "");
}

#[test]
fn engine_editor_info_retargets_action_and_mode() {
    let info = EditorInfo::number()
        .with_action(ImeAction::Next)
        .with_hint("Age")
        .with_package("com.example");
    assert_eq!(info.hint_text, "Age");
    assert_eq!(info.package_name, "com.example");

    let mut engine = ImeEngine::with_editor_info(dict(), info.clone());
    assert_eq!(engine.keyboard().state().mode(), KeyboardMode::Numbers);
    assert_eq!(engine.keyboard().state().action(), ImeAction::Next);
    assert_eq!(engine.keyboard().state().enter_label(), "next");
    assert_eq!(engine.connection().info(), &info);

    engine.set_editor_info(EditorInfo::text().with_action(ImeAction::Send));
    assert_eq!(engine.keyboard().state().mode(), KeyboardMode::Letters);
    assert_eq!(engine.keyboard().state().action(), ImeAction::Send);
    assert_eq!(engine.keyboard().state().enter_label(), "send");

    assert_eq!(InputType::Phone.initial_mode(), KeyboardMode::Numbers);
    assert_eq!(InputType::Email.initial_mode(), KeyboardMode::Letters);
    assert!(InputType::MultiLine.is_multiline());
    assert!(!InputType::Text.is_multiline());
}

// ---------------------------------------------------------------------------
// Dictionary and suggestions
// ---------------------------------------------------------------------------

#[test]
fn dictionary_trie_completion_and_autocorrect() {
    let mut d = Dictionary::new();
    assert!(d.is_empty());
    assert!(!d.insert("", 5));
    assert!(d.insert("Hello", 10));
    assert!(d.insert("help", 5));
    assert!(d.insert("hell", 3));
    assert!(d.insert("hello", 2)); // accumulates with the earlier "Hello"
    assert_eq!(d.word_count(), 3);
    assert!(d.contains("hello"));
    assert!(d.contains("HELLO"));
    assert!(!d.contains("hel"));
    assert_eq!(d.frequency("hello"), Some(12));
    assert_eq!(d.frequency("nope"), None);
    assert!(d.starts_with("hel"));
    assert!(!d.starts_with("xyz"));
    assert_eq!(
        d.words().collect::<Vec<_>>(),
        vec!["hell", "hello", "help"]
    );

    let all = d.complete("hel", 10);
    let words: Vec<&str> = all.iter().map(|s| s.word.as_str()).collect();
    assert_eq!(words, vec!["hello", "help", "hell"]);
    assert_eq!(all[0].score, 1_198); // 1200 minus two extra characters
    assert_eq!(d.complete("hel", 2).len(), 2);
    assert_eq!(d.complete("hel", 0).len(), 0);
    assert!(d.complete("zzz", 5).is_empty());
    assert!(d.complete("", 5).is_empty());

    assert_eq!(d.correct("helo", 2).unwrap().word, "hello");
    assert_eq!(d.correct("helo", 2).unwrap().distance, 1);
    assert_eq!(d.correct("hello", 2).unwrap().distance, 0);
    assert_eq!(d.correct("hulp", 2).unwrap().word, "help");
    assert!(d.correct("zzzzzz", 2).is_none());
    assert_eq!(edit_distance("kitten", "sitting"), 3);
    assert_eq!(edit_distance("", "abc"), 3);
    assert_eq!(edit_distance("abc", "abc"), 0);

    let from_list = Dictionary::from_words(["alpha", "beta"]);
    assert_eq!(from_list.word_count(), 2);
    assert!(from_list.contains("alpha"));
    assert_eq!(Dictionary::default().word_count(), 0);
}

#[test]
fn suggestion_engine_limits_and_disable() {
    let mut se = SuggestionEngine::new(dict());
    assert!(se.is_enabled());
    assert_eq!(se.max_suggestions(), SuggestionEngine::DEFAULT_MAX_SUGGESTIONS);
    assert_eq!(se.max_edit_distance(), SuggestionEngine::DEFAULT_MAX_EDIT_DISTANCE);
    assert_eq!(se.suggest("he").len(), 3);

    se.set_max_suggestions(1);
    assert_eq!(
        se.suggest("he"),
        vec![Suggestion {
            word: "hello".into(),
            score: 997
        }]
    );

    se.set_enabled(false);
    assert!(se.suggest("he").is_empty());
    assert!(se.autocorrect("teh").is_none());
    se.set_enabled(true);
    assert_eq!(se.autocorrect("teh").unwrap().word, "the");

    se.set_max_edit_distance(1);
    assert!(se.autocorrect("teh").is_none());
    assert_eq!(se.dictionary().word_count(), 6);

    se.dictionary_mut().insert("teh", 100);
    assert_eq!(se.autocorrect("teh").unwrap().distance, 0);
    se.set_dictionary(Dictionary::from_words(["zebra"]));
    assert_eq!(se.dictionary().word_count(), 1);
}

#[test]
fn apply_case_preserves_capitalization_shape() {
    assert_eq!(apply_case("teh", "the"), "the");
    assert_eq!(apply_case("Teh", "the"), "The");
    assert_eq!(apply_case("TEH", "the"), "THE");
    assert_eq!(apply_case("", "the"), "the");
    assert_eq!(apply_case("123", "the"), "the");
}

// ---------------------------------------------------------------------------
// EditBuffer direct operations
// ---------------------------------------------------------------------------

#[test]
fn edit_buffer_cursor_and_selection_operations() {
    let mut b = EditBuffer::from_text("hello");
    assert_eq!(b.cursor(), 5);
    assert_eq!(b.text_before_cursor(3), "llo");
    assert_eq!(b.text_after_cursor(3), "");
    assert!(b.move_cursor_left());
    assert_eq!(b.cursor(), 4);
    assert_eq!(b.text_before_cursor(10), "hell");
    assert_eq!(b.text_after_cursor(10), "o");
    assert!(b.move_cursor_home());
    assert_eq!(b.cursor(), 0);
    assert!(!b.move_cursor_home());
    assert!(b.move_cursor_right());
    assert_eq!(b.cursor(), 1);

    b.set_selection(4, 1);
    assert!(b.move_cursor_left());
    assert_eq!(b.cursor(), 1); // collapses to the selection start
    b.set_selection(4, 1);
    assert!(b.move_cursor_right());
    assert_eq!(b.cursor(), 4); // collapses to the selection end

    b.set_selection(1, 4);
    let change = b.delete_backward().unwrap();
    assert_eq!(change.before, "hello");
    assert_eq!(change.after, "ho");
    assert_eq!(change.selection, TextRange::collapsed(1));
    assert_eq!(b.text(), "ho");
    assert_eq!(b.cursor(), 1);

    b.set_cursor(0);
    assert!(b.delete_forward().is_some()); // removes 'h'
    assert_eq!(b.text(), "o");
    b.set_cursor(1);
    assert!(b.delete_forward().is_none());
    assert!(b.delete_backward().is_some());
    assert_eq!(b.text(), "");
    assert!(b.delete_backward().is_none());
}

#[test]
fn edit_buffer_insert_and_composing_edits() {
    let mut b = EditBuffer::from_text("world");
    b.set_selection(0, 0);
    let change = b.insert_text("hello ").unwrap();
    assert_eq!(change.before, "world");
    assert_eq!(change.after, "hello world");
    assert_eq!(b.cursor(), 6);

    // insert with no change returns None
    let mut empty = EditBuffer::new();
    assert!(empty.insert_text("").is_none());

    // composing span is cleared by insert_text and finish_composing
    b.set_cursor(11);
    assert!(b.set_composing_region(6, 11));
    assert!(b.finish_composing());
    assert!(!b.finish_composing());
    assert!(b.insert_text("!").is_some());
    assert_eq!(b.text(), "hello world!");
    assert_eq!(b.composing(), None);
}

// ---------------------------------------------------------------------------
// Keys / meta state
// ---------------------------------------------------------------------------

#[test]
fn key_code_android_mapping_and_char_resolution() {
    assert_eq!(KeyCode::from_android(29), Some(KeyCode::Letter('a')));
    assert_eq!(KeyCode::from_android(54), Some(KeyCode::Letter('z')));
    assert_eq!(KeyCode::from_android(7), Some(KeyCode::Digit(0)));
    assert_eq!(KeyCode::from_android(16), Some(KeyCode::Digit(9)));
    assert_eq!(KeyCode::from_android(66), Some(KeyCode::Enter));
    assert_eq!(KeyCode::from_android(67), Some(KeyCode::Del));
    assert_eq!(KeyCode::from_android(999), None);

    for code in [
        KeyCode::Letter('q'),
        KeyCode::Digit(4),
        KeyCode::Enter,
        KeyCode::Space,
        KeyCode::DpadLeft,
        KeyCode::Del,
    ] {
        assert_eq!(KeyCode::from_android(code.to_android()), Some(code));
    }
    assert!(KeyCode::ShiftLeft.is_modifier());
    assert!(!KeyCode::Letter('a').is_modifier());

    let shift_a = KeyEvent::down(KeyCode::Letter('a'), 0).with_meta(MetaState::SHIFT);
    assert_eq!(shift_a.char(), Some('A'));
    let caps = KeyEvent::down(KeyCode::Letter('b'), 0).with_meta(MetaState::CAPS_LOCK);
    assert_eq!(caps.char(), Some('B'));
    let shifted_digit = KeyEvent::down(KeyCode::Digit(1), 0).with_meta(MetaState::SHIFT);
    assert_eq!(shifted_digit.char(), Some('!'));
    let ctrl = KeyEvent::down(KeyCode::Letter('a'), 0).with_meta(MetaState::CTRL);
    assert_eq!(ctrl.char(), None);
    assert_eq!(KeyEvent::down(KeyCode::Space, 5).char(), Some(' '));
    assert_eq!(KeyEvent::down(KeyCode::DpadLeft, 5).char(), None);
    assert_eq!(KeyEvent::down(KeyCode::Del, 5).with_repeat(3).repeat, 3);

    let mut meta = MetaState::NONE;
    meta.insert(MetaState::SHIFT | MetaState::SHIFT_LEFT);
    assert!(meta.is_shift());
    assert!(meta.contains(MetaState::SHIFT_LEFT));
    meta.remove(MetaState::SHIFT_LEFT);
    assert!(!meta.contains(MetaState::SHIFT_LEFT));
    assert!(meta.is_shift());
    assert!(MetaState::NONE.is_empty());
    assert_eq!((MetaState::SHIFT | MetaState::CTRL).bits(), 0x1001);
    assert_eq!(MetaState::SHIFT & MetaState::CTRL, MetaState::NONE);
    assert!(MetaState::ALT.is_alt());
    assert!(MetaState::CAPS_LOCK.is_caps_lock());
}

#[test]
fn input_connection_with_text_constructor() {
    let c = InputConnection::with_text(EditorInfo::text().with_action(ImeAction::Done), "abc");
    assert_eq!(c.text(), "abc");
    assert_eq!(c.cursor(), 3);
    assert_eq!(c.info().ime_action, ImeAction::Done);
    assert!(!c.is_focused());
    assert_eq!(c.listener_count(), 0);
}
