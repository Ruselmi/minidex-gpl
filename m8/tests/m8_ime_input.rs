// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests for Android IME text events, key down/up events, soft-keyboard
//! visibility and deterministic event ordering in `ui_input_bridge`.

use minidex_m8::ui_canvas::{Rect, ViewKind, ViewNode, ViewTree};
use minidex_m8::ui_input_bridge::*;

fn view(id: &str, kind: ViewKind, x: i32, y: i32, w: i32, h: i32, text: &str) -> ViewNode {
    ViewNode {
        id: id.to_string(),
        kind,
        rect: Rect { x, y, w, h },
        text: text.to_string(),
        bg_rgba: [20, 24, 32, 255],
        fg_rgba: [255, 255, 255, 255],
        clicks: 0,
    }
}

fn scene() -> (ViewTree, InputBridge) {
    let mut tree = ViewTree::new();
    let mut bridge = InputBridge::new(Viewport::new(320, 240, 320, 240));
    let nodes = [
        view("bg", ViewKind::Container, 0, 0, 320, 240, ""),
        view("btn_ok", ViewKind::Button, 40, 80, 120, 40, "OK"),
        view("entry", ViewKind::EditText, 30, 140, 260, 36, ""),
        view("entry2", ViewKind::EditText, 30, 190, 260, 36, "seed"),
    ];
    for node in nodes {
        bridge.add_view(&mut tree, node);
    }
    (tree, bridge)
}

fn focused_scene() -> (ViewTree, InputBridge) {
    let (tree, mut bridge) = scene();
    bridge.request_focus("entry");
    (tree, bridge)
}

fn text_changed(text: &str) -> InputAction {
    InputAction::TextChanged {
        view: "entry".to_string(),
        text: text.to_string(),
    }
}

fn composition_changed(text: &str, composing: &str, start: usize, end: usize) -> InputAction {
    InputAction::CompositionChanged {
        view: "entry".to_string(),
        text: text.to_string(),
        composing: composing.to_string(),
        start,
        end,
    }
}

// ---------------------------------------------------------------------------
// Visibility
// ---------------------------------------------------------------------------

#[test]
fn ime_visibility_starts_hidden_and_toggles_idempotently() {
    let (_tree, mut bridge) = scene();
    assert_eq!(bridge.ime_visibility(), ImeVisibility::Hidden);
    assert!(!bridge.ime_visible());

    assert_eq!(
        bridge.handle_ime(ImeEvent::Show),
        vec![InputAction::ImeVisibilityChanged { visible: true }]
    );
    assert_eq!(bridge.ime_visibility(), ImeVisibility::Visible);
    assert!(bridge.ime_visible());
    assert!(bridge.handle_ime(ImeEvent::Show).is_empty());

    assert_eq!(
        bridge.handle_ime(ImeEvent::Hide),
        vec![InputAction::ImeVisibilityChanged { visible: false }]
    );
    assert_eq!(bridge.ime_visibility(), ImeVisibility::Hidden);
    assert!(bridge.handle_ime(ImeEvent::Hide).is_empty());
}

#[test]
fn hide_cancels_active_composition_before_hiding() {
    let (_tree, mut bridge) = focused_scene();
    bridge.handle_ime(ImeEvent::Show);
    let a = bridge.handle_ime(ImeEvent::Compose("abc".to_string()));
    assert_eq!(
        a,
        vec![
            text_changed("abc"),
            composition_changed("abc", "abc", 0, 3)
        ]
    );
    assert!(bridge.composition().is_some());

    let a = bridge.handle_ime(ImeEvent::Hide);
    assert_eq!(
        a,
        vec![
            text_changed(""),
            InputAction::CompositionCancelled {
                view: "entry".to_string(),
                text: String::new(),
            },
            InputAction::ImeVisibilityChanged { visible: false },
        ]
    );
    assert_eq!(bridge.text("entry"), Some(""));
    assert_eq!(bridge.composition(), None);
}

#[test]
fn hide_cancels_composition_even_when_keyboard_already_hidden() {
    let (_tree, mut bridge) = focused_scene();
    // Compose before ever showing the keyboard.
    bridge.handle_ime(ImeEvent::Compose("tmp".to_string()));
    assert!(bridge.composition().is_some());
    let a = bridge.handle_ime(ImeEvent::Hide);
    assert_eq!(
        a,
        vec![
            text_changed(""),
            InputAction::CompositionCancelled {
                view: "entry".to_string(),
                text: String::new(),
            },
        ]
    );
    assert_eq!(bridge.ime_visibility(), ImeVisibility::Hidden);
    assert_eq!(bridge.composition(), None);
}

// ---------------------------------------------------------------------------
// Compose / commit / cancel
// ---------------------------------------------------------------------------

#[test]
fn compose_inserts_then_replaces_the_active_region() {
    let (_tree, mut bridge) = focused_scene();
    let a = bridge.handle_ime(ImeEvent::Compose("hel".to_string()));
    assert_eq!(
        a,
        vec![
            text_changed("hel"),
            composition_changed("hel", "hel", 0, 3)
        ]
    );
    let comp = bridge.composition().unwrap();
    assert_eq!(comp.view, "entry");
    assert_eq!((comp.start, comp.end), (0, 3));
    assert_eq!(comp.text, "hel");
    assert_eq!(bridge.cursor("entry"), 3);

    let a = bridge.handle_ime(ImeEvent::Compose("hello".to_string()));
    assert_eq!(
        a,
        vec![
            text_changed("hello"),
            composition_changed("hello", "hello", 0, 5)
        ]
    );
    assert_eq!(bridge.text("entry"), Some("hello"));
    assert_eq!(bridge.cursor("entry"), 5);
    assert_eq!(bridge.composition().unwrap().text, "hello");
}

#[test]
fn compose_starts_at_cursor_and_replaces_only_its_own_region() {
    let (_tree, mut bridge) = scene();
    bridge.set_text("entry", "abcd");
    bridge.request_focus("entry");
    bridge.handle_key(&mut ViewTree::new(), KeyInput::Left);
    bridge.handle_key(&mut ViewTree::new(), KeyInput::Left);
    assert_eq!(bridge.cursor("entry"), 2);

    let a = bridge.handle_ime(ImeEvent::Compose("XY".to_string()));
    assert_eq!(
        a,
        vec![
            text_changed("abXYcd"),
            composition_changed("abXYcd", "XY", 2, 4)
        ]
    );
    assert_eq!(bridge.cursor("entry"), 4);

    let a = bridge.handle_ime(ImeEvent::Compose("Z".to_string()));
    assert_eq!(
        a,
        vec![
            text_changed("abZcd"),
            composition_changed("abZcd", "Z", 2, 3)
        ]
    );
    assert_eq!(bridge.text("entry"), Some("abZcd"));
    assert_eq!(bridge.cursor("entry"), 3);
}

#[test]
fn compose_without_a_focused_edit_text_is_a_noop() {
    let (_tree, mut bridge) = scene();
    assert!(bridge
        .handle_ime(ImeEvent::Compose("abc".to_string()))
        .is_empty());
    assert_eq!(bridge.composition(), None);
    assert!(bridge.text("entry").unwrap().is_empty());

    bridge.request_focus("btn_ok");
    assert!(bridge
        .handle_ime(ImeEvent::Compose("abc".to_string()))
        .is_empty());
    assert_eq!(bridge.composition(), None);
}

#[test]
fn commit_replaces_composition_with_final_text() {
    let (_tree, mut bridge) = focused_scene();
    bridge.handle_ime(ImeEvent::Compose("teh".to_string()));
    let a = bridge.handle_ime(ImeEvent::Commit("the".to_string()));
    assert_eq!(
        a,
        vec![
            text_changed("the"),
            InputAction::CompositionCommitted {
                view: "entry".to_string(),
                text: "the".to_string(),
                committed: "the".to_string(),
            },
        ]
    );
    assert_eq!(bridge.text("entry"), Some("the"));
    assert_eq!(bridge.cursor("entry"), 3);
    assert_eq!(bridge.composition(), None);
}

#[test]
fn commit_without_composition_inserts_at_cursor() {
    let (_tree, mut bridge) = scene();
    bridge.set_text("entry", "hi");
    bridge.request_focus("entry");
    let a = bridge.handle_ime(ImeEvent::Commit("!".to_string()));
    assert_eq!(
        a,
        vec![
            text_changed("hi!"),
            InputAction::CompositionCommitted {
                view: "entry".to_string(),
                text: "hi!".to_string(),
                committed: "!".to_string(),
            },
        ]
    );
    assert_eq!(bridge.cursor("entry"), 3);

    // Empty commit with no composition changes nothing.
    assert!(bridge.handle_ime(ImeEvent::Commit(String::new())).is_empty());
    assert_eq!(bridge.text("entry"), Some("hi!"));
}

#[test]
fn empty_commit_removes_active_composition() {
    let (_tree, mut bridge) = focused_scene();
    bridge.handle_ime(ImeEvent::Compose("tmp".to_string()));
    let a = bridge.handle_ime(ImeEvent::Commit(String::new()));
    assert_eq!(
        a,
        vec![
            text_changed(""),
            InputAction::CompositionCommitted {
                view: "entry".to_string(),
                text: String::new(),
                committed: String::new(),
            },
        ]
    );
    assert_eq!(bridge.text("entry"), Some(""));
    assert_eq!(bridge.composition(), None);
}

#[test]
fn cancel_removes_composing_text_and_restores_buffer() {
    let (_tree, mut bridge) = scene();
    bridge.set_text("entry", "ab");
    bridge.request_focus("entry");
    bridge.handle_ime(ImeEvent::Compose("XY".to_string()));
    assert_eq!(bridge.text("entry"), Some("abXY"));

    let a = bridge.handle_ime(ImeEvent::Cancel);
    assert_eq!(
        a,
        vec![
            text_changed("ab"),
            InputAction::CompositionCancelled {
                view: "entry".to_string(),
                text: "ab".to_string(),
            },
        ]
    );
    assert_eq!(bridge.text("entry"), Some("ab"));
    assert_eq!(bridge.cursor("entry"), 2);
    assert_eq!(bridge.composition(), None);

    // Cancel with no active composition is a no-op.
    assert!(bridge.handle_ime(ImeEvent::Cancel).is_empty());
}

#[test]
fn cancel_without_composition_emits_nothing() {
    let (_tree, mut bridge) = focused_scene();
    assert!(bridge.handle_ime(ImeEvent::Cancel).is_empty());
    assert_eq!(bridge.text("entry"), Some(""));
}

#[test]
fn utf8_composition_uses_character_offsets() {
    let (_tree, mut bridge) = scene();
    bridge.set_text("entry", "é漢");
    bridge.request_focus("entry");
    bridge.handle_key(&mut ViewTree::new(), KeyInput::Home);

    let a = bridge.handle_ime(ImeEvent::Compose("😀".to_string()));
    assert_eq!(
        a,
        vec![
            text_changed("😀é漢"),
            composition_changed("😀é漢", "😀", 0, 1)
        ]
    );
    assert_eq!(bridge.cursor("entry"), 1);
    let comp = bridge.composition().unwrap();
    assert_eq!((comp.start, comp.end), (0, 1));
    assert_eq!(comp.text, "😀");

    let a = bridge.handle_ime(ImeEvent::Commit("X".to_string()));
    assert_eq!(
        a,
        vec![
            text_changed("Xé漢"),
            InputAction::CompositionCommitted {
                view: "entry".to_string(),
                text: "Xé漢".to_string(),
                committed: "X".to_string(),
            },
        ]
    );
    assert_eq!(bridge.text("entry"), Some("Xé漢"));
}

#[test]
fn focus_change_cancels_composition_before_focus_changed() {
    let (_tree, mut bridge) = focused_scene();
    bridge.handle_ime(ImeEvent::Compose("tmp".to_string()));
    let a = bridge.request_focus("btn_ok");
    assert_eq!(
        a,
        vec![
            text_changed(""),
            InputAction::CompositionCancelled {
                view: "entry".to_string(),
                text: String::new(),
            },
            InputAction::FocusChanged {
                from: Some("entry".to_string()),
                to: Some("btn_ok".to_string()),
            },
        ]
    );
    assert_eq!(bridge.composition(), None);
    assert_eq!(bridge.text("entry"), Some(""));

    // clear_focus follows the same cancellation path.
    bridge.request_focus("entry");
    bridge.handle_ime(ImeEvent::Compose("x".to_string()));
    let a = bridge.clear_focus();
    assert_eq!(
        a,
        vec![
            text_changed(""),
            InputAction::CompositionCancelled {
                view: "entry".to_string(),
                text: String::new(),
            },
            InputAction::FocusChanged {
                from: Some("entry".to_string()),
                to: None,
            },
        ]
    );
}

#[test]
fn direct_key_commits_composition_before_applying_key() {
    let (mut tree, mut bridge) = focused_scene();
    bridge.handle_ime(ImeEvent::Compose("he".to_string()));
    let a = bridge.handle_key(&mut tree, KeyInput::Text("y".to_string()));
    assert_eq!(
        a,
        vec![
            InputAction::CompositionCommitted {
                view: "entry".to_string(),
                text: "he".to_string(),
                committed: "he".to_string(),
            },
            text_changed("hey"),
        ]
    );
    assert_eq!(bridge.composition(), None);
    assert_eq!(bridge.text("entry"), Some("hey"));
}

#[test]
fn set_text_clears_active_composition_for_that_view() {
    let (_tree, mut bridge) = focused_scene();
    bridge.handle_ime(ImeEvent::Compose("abc".to_string()));
    bridge.set_text("entry", "prefilled");
    assert_eq!(bridge.composition(), None);
    assert_eq!(bridge.text("entry"), Some("prefilled"));
}

// ---------------------------------------------------------------------------
// Key down / key up
// ---------------------------------------------------------------------------

#[test]
fn key_down_inserts_and_key_up_only_releases() {
    let (mut tree, mut bridge) = focused_scene();
    let a = bridge.handle_key_event(&mut tree, KeyEvent::down(AKEYCODE_A, 10));
    assert_eq!(
        a,
        vec![
            InputAction::KeyDown {
                keycode: AKEYCODE_A,
                repeat_count: 0,
            },
            text_changed("a"),
        ]
    );
    assert_eq!(bridge.text("entry"), Some("a"));

    let a = bridge.handle_key_event(&mut tree, KeyEvent::up(AKEYCODE_A, 20));
    assert_eq!(
        a,
        vec![InputAction::KeyUp {
            keycode: AKEYCODE_A,
        }]
    );
    assert_eq!(bridge.text("entry"), Some("a"));
}

#[test]
fn repeated_key_down_tracks_repeat_count() {
    let (mut tree, mut bridge) = focused_scene();
    bridge.handle_key_event(&mut tree, KeyEvent::down(AKEYCODE_A, 10));
    let a = bridge.handle_key_event(&mut tree, KeyEvent::down(AKEYCODE_A, 20));
    assert_eq!(
        a,
        vec![
            InputAction::KeyDown {
                keycode: AKEYCODE_A,
                repeat_count: 1,
            },
            text_changed("aa"),
        ]
    );
    let a = bridge.handle_key_event(
        &mut tree,
        KeyEvent::down(AKEYCODE_A, 30).with_repeat_count(7),
    );
    assert_eq!(
        a,
        vec![
            InputAction::KeyDown {
                keycode: AKEYCODE_A,
                repeat_count: 7,
            },
            text_changed("aaa"),
        ]
    );
    bridge.handle_key_event(&mut tree, KeyEvent::up(AKEYCODE_A, 40));
    // A fresh press starts the repeat count over.
    let a = bridge.handle_key_event(&mut tree, KeyEvent::down(AKEYCODE_A, 50));
    assert_eq!(
        a,
        vec![
            InputAction::KeyDown {
                keycode: AKEYCODE_A,
                repeat_count: 0,
            },
            text_changed("aaaa"),
        ]
    );
}

#[test]
fn shift_and_host_text_resolve_printable_keys() {
    let (mut tree, mut bridge) = focused_scene();
    bridge.handle_key_event(
        &mut tree,
        KeyEvent::down(AKEYCODE_A, 1).with_meta_state(AMETA_SHIFT_ON),
    );
    bridge.handle_key_event(&mut tree, KeyEvent::down(AKEYCODE_0 + 1, 2));
    bridge.handle_key_event(
        &mut tree,
        KeyEvent::down(AKEYCODE_0 + 1, 3).with_meta_state(AMETA_SHIFT_ON),
    );
    bridge.handle_key_event(
        &mut tree,
        KeyEvent::down(AKEYCODE_PERIOD, 4).with_meta_state(AMETA_SHIFT_ON),
    );
    bridge.handle_key_event(
        &mut tree,
        KeyEvent::down(AKEYCODE_A, 5).with_text("é"),
    );
    assert_eq!(bridge.text("entry"), Some("A1!>é"));
}

#[test]
fn ctrl_combo_does_not_insert_text() {
    let (mut tree, mut bridge) = focused_scene();
    let a = bridge.handle_key_event(
        &mut tree,
        KeyEvent::down(AKEYCODE_A, 1).with_meta_state(AMETA_CTRL_ON),
    );
    assert_eq!(
        a,
        vec![InputAction::KeyDown {
            keycode: AKEYCODE_A,
            repeat_count: 0,
        }]
    );
    assert_eq!(bridge.text("entry"), Some(""));
}

#[test]
fn unicode_host_text_is_inserted_verbatim() {
    let (mut tree, mut bridge) = focused_scene();
    let a = bridge.handle_key_event(
        &mut tree,
        KeyEvent::down(AKEYCODE_SPACE, 1).with_text("日本語"),
    );
    assert_eq!(
        a,
        vec![
            InputAction::KeyDown {
                keycode: AKEYCODE_SPACE,
                repeat_count: 0,
            },
            text_changed("日本語"),
        ]
    );
}

#[test]
fn named_keys_map_to_semantic_actions() {
    let (mut tree, mut bridge) = focused_scene();
    bridge.handle_key(&mut tree, KeyInput::Text("abc".to_string()));

    let a = bridge.handle_key_event(&mut tree, KeyEvent::down(AKEYCODE_DEL, 1));
    assert_eq!(
        a,
        vec![
            InputAction::KeyDown {
                keycode: AKEYCODE_DEL,
                repeat_count: 0,
            },
            text_changed("ab"),
        ]
    );
    bridge.handle_key_event(&mut tree, KeyEvent::down(AKEYCODE_MOVE_HOME, 2));
    bridge.handle_key_event(&mut tree, KeyEvent::down(AKEYCODE_FORWARD_DEL, 3));
    assert_eq!(bridge.text("entry"), Some("b"));
    assert_eq!(bridge.cursor("entry"), 0);

    let a = bridge.handle_key_event(&mut tree, KeyEvent::down(AKEYCODE_ENTER, 4));
    assert_eq!(
        a,
        vec![
            InputAction::KeyDown {
                keycode: AKEYCODE_ENTER,
                repeat_count: 0,
            },
            InputAction::Submit {
                view: "entry".to_string(),
                text: "b".to_string(),
            },
        ]
    );

    let a = bridge.handle_key_event(&mut tree, KeyEvent::down(AKEYCODE_ESCAPE, 5));
    assert_eq!(
        a,
        vec![
            InputAction::KeyDown {
                keycode: AKEYCODE_ESCAPE,
                repeat_count: 0,
            },
            InputAction::FocusChanged {
                from: Some("entry".to_string()),
                to: None,
            },
        ]
    );
    bridge.handle_key_event(&mut tree, KeyEvent::up(AKEYCODE_ESCAPE, 6));
    let a = bridge.handle_key_event(&mut tree, KeyEvent::down(AKEYCODE_ESCAPE, 7));
    assert_eq!(
        a,
        vec![
            InputAction::KeyDown {
                keycode: AKEYCODE_ESCAPE,
                repeat_count: 0,
            },
            InputAction::Back,
        ]
    );
}

#[test]
fn shift_tab_and_arrows_map_through_android_keycodes() {
    let (mut tree, mut bridge) = focused_scene();
    let a = bridge.handle_key_event(&mut tree, KeyEvent::down(AKEYCODE_TAB, 1));
    assert_eq!(
        a,
        vec![
            InputAction::KeyDown {
                keycode: AKEYCODE_TAB,
                repeat_count: 0,
            },
            InputAction::FocusChanged {
                from: Some("entry".to_string()),
                to: Some("entry2".to_string()),
            },
        ]
    );
    bridge.handle_key_event(&mut tree, KeyEvent::up(AKEYCODE_TAB, 2));
    let a = bridge.handle_key_event(
        &mut tree,
        KeyEvent::down(AKEYCODE_TAB, 3).with_meta_state(AMETA_SHIFT_ON),
    );
    assert_eq!(
        a,
        vec![
            InputAction::KeyDown {
                keycode: AKEYCODE_TAB,
                repeat_count: 0,
            },
            InputAction::FocusChanged {
                from: Some("entry2".to_string()),
                to: Some("entry".to_string()),
            },
        ]
    );

    // In an EditText, left/right move the cursor without emitting actions.
    bridge.handle_key(&mut tree, KeyInput::Text("xy".to_string()));
    let a = bridge.handle_key_event(&mut tree, KeyEvent::down(AKEYCODE_DPAD_LEFT, 3));
    assert_eq!(
        a,
        vec![InputAction::KeyDown {
            keycode: AKEYCODE_DPAD_LEFT,
            repeat_count: 0,
        }]
    );
    assert_eq!(bridge.cursor("entry"), 1);
}

#[test]
fn unmapped_keycodes_still_emit_down_and_up() {
    let (mut tree, mut bridge) = focused_scene();
    let a = bridge.handle_key_event(&mut tree, KeyEvent::down(AKEYCODE_HOME, 1));
    assert_eq!(
        a,
        vec![InputAction::KeyDown {
            keycode: AKEYCODE_HOME,
            repeat_count: 0,
        }]
    );
    let a = bridge.handle_key_event(&mut tree, KeyEvent::up(AKEYCODE_HOME, 2));
    assert_eq!(
        a,
        vec![InputAction::KeyUp {
            keycode: AKEYCODE_HOME,
        }]
    );
}

// ---------------------------------------------------------------------------
// Deterministic ordering / queue
// ---------------------------------------------------------------------------

#[test]
fn queued_events_are_flushed_in_strict_fifo_order() {
    let (mut tree, mut bridge) = focused_scene();
    bridge.enqueue_input(AndroidInputEvent::Ime(ImeEvent::Show));
    bridge.enqueue_input(AndroidInputEvent::Ime(ImeEvent::Compose(
        "he".to_string(),
    )));
    bridge.enqueue_input(AndroidInputEvent::Key(KeyEvent::down(AKEYCODE_L, 1)));
    bridge.enqueue_input(AndroidInputEvent::Key(KeyEvent::up(AKEYCODE_L, 2)));
    bridge.enqueue_input(AndroidInputEvent::Ime(ImeEvent::Compose(
        "lo".to_string(),
    )));
    bridge.enqueue_input(AndroidInputEvent::Ime(ImeEvent::Commit("!".to_string())));
    bridge.enqueue_input(AndroidInputEvent::Ime(ImeEvent::Hide));
    assert_eq!(bridge.queued_input_len(), 7);

    let a = bridge.flush_input(&mut tree);
    assert_eq!(bridge.queued_input_len(), 0);
    assert!(bridge.flush_input(&mut tree).is_empty());

    assert_eq!(
        a,
        vec![
            InputAction::ImeVisibilityChanged { visible: true },
            text_changed("he"),
            composition_changed("he", "he", 0, 2),
            InputAction::KeyDown {
                keycode: AKEYCODE_L,
                repeat_count: 0,
            },
            // Typing a physical key finalizes the active composition first.
            InputAction::CompositionCommitted {
                view: "entry".to_string(),
                text: "he".to_string(),
                committed: "he".to_string(),
            },
            text_changed("hel"),
            InputAction::KeyUp {
                keycode: AKEYCODE_L,
            },
            text_changed("hello"),
            composition_changed("hello", "lo", 3, 5),
            text_changed("hel!"),
            InputAction::CompositionCommitted {
                view: "entry".to_string(),
                text: "hel!".to_string(),
                committed: "!".to_string(),
            },
            InputAction::ImeVisibilityChanged { visible: false },
        ]
    );
    assert_eq!(bridge.text("entry"), Some("hel!"));
    assert_eq!(bridge.composition(), None);
}

#[test]
fn interleaved_key_and_ime_events_keep_input_order() {
    let (mut tree, mut bridge) = focused_scene();
    let events = vec![
        AndroidInputEvent::Key(KeyEvent::down(AKEYCODE_A, 1)),
        AndroidInputEvent::Key(KeyEvent::up(AKEYCODE_A, 2)),
        AndroidInputEvent::Ime(ImeEvent::Compose("bc".to_string())),
        AndroidInputEvent::Ime(ImeEvent::Cancel),
        AndroidInputEvent::Key(KeyEvent::down(AKEYCODE_B, 3)),
    ];
    let mut a = Vec::new();
    for ev in events {
        a.extend(bridge.handle_input_event(&mut tree, ev));
    }
    assert_eq!(
        a,
        vec![
            InputAction::KeyDown {
                keycode: AKEYCODE_A,
                repeat_count: 0,
            },
            text_changed("a"),
            InputAction::KeyUp {
                keycode: AKEYCODE_A,
            },
            text_changed("abc"),
            composition_changed("abc", "bc", 1, 3),
            text_changed("a"),
            InputAction::CompositionCancelled {
                view: "entry".to_string(),
                text: "a".to_string(),
            },
            InputAction::KeyDown {
                keycode: AKEYCODE_B,
                repeat_count: 0,
            },
            text_changed("ab"),
        ]
    );
}

#[test]
fn starting_a_new_composition_after_cancel_uses_current_cursor() {
    let (_tree, mut bridge) = focused_scene();
    bridge.handle_key(&mut ViewTree::new(), KeyInput::Text("ab".to_string()));
    bridge.handle_ime(ImeEvent::Compose("X".to_string()));
    bridge.handle_ime(ImeEvent::Cancel);
    let a = bridge.handle_ime(ImeEvent::Compose("Y".to_string()));
    assert_eq!(
        a,
        vec![
            text_changed("abY"),
            composition_changed("abY", "Y", 2, 3)
        ]
    );
}
