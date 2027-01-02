// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests for the portable gamepad model and its `InputBridge` integration.

use minidex_m8::gamepad::*;
use minidex_m8::ui_canvas::{Rect, ViewKind, ViewNode, ViewTree};
use minidex_m8::ui_input_bridge::*;

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn reading(packet: u32, buttons: GamepadButtons) -> GamepadReading {
    GamepadReading {
        packet,
        sample: GamepadSample {
            buttons: buttons.bits(),
            ..Default::default()
        },
    }
}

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
        view("btn_a", ViewKind::Button, 20, 80, 80, 40, "A"),
        view("btn_b", ViewKind::Button, 120, 80, 80, 40, "B"),
        view("btn_c", ViewKind::Button, 220, 80, 80, 40, "C"),
        view("entry", ViewKind::EditText, 30, 140, 260, 36, ""),
        view("panel", ViewKind::Container, 0, 190, 320, 50, ""),
    ];
    for node in nodes {
        bridge.add_view(&mut tree, node);
    }
    bridge.set_focusable("panel", true);
    bridge.register_scrollable("panel", 320.0, 800.0);
    (tree, bridge)
}

fn poll_slot(
    mgr: &mut GamepadManager,
    bridge: &mut InputBridge,
    tree: &mut ViewTree,
    slot: usize,
    r: Option<GamepadReading>,
    now_ms: u64,
) -> Vec<InputAction> {
    let mut readings = [None; MAX_GAMEPADS];
    readings[slot] = r;
    let events = mgr.poll(&readings);
    let mut out = Vec::new();
    for ev in &events {
        out.extend(bridge.handle_gamepad(tree, ev, now_ms));
    }
    out
}

fn focus_of(actions: &[InputAction]) -> Option<Option<String>> {
    actions.iter().find_map(|a| match a {
        InputAction::FocusChanged { to, .. } => Some(to.clone()),
        _ => None,
    })
}

// ---------------------------------------------------------------------------
// Portable model
// ---------------------------------------------------------------------------

#[test]
fn button_bits_match_xinput_constants() {
    assert_eq!(GamepadButtons::DPAD_UP.bits(), 0x0001);
    assert_eq!(GamepadButtons::DPAD_DOWN.bits(), 0x0002);
    assert_eq!(GamepadButtons::DPAD_LEFT.bits(), 0x0004);
    assert_eq!(GamepadButtons::DPAD_RIGHT.bits(), 0x0008);
    assert_eq!(GamepadButtons::START.bits(), 0x0010);
    assert_eq!(GamepadButtons::BACK.bits(), 0x0020);
    assert_eq!(GamepadButtons::LEFT_THUMB.bits(), 0x0040);
    assert_eq!(GamepadButtons::RIGHT_THUMB.bits(), 0x0080);
    assert_eq!(GamepadButtons::LEFT_SHOULDER.bits(), 0x0100);
    assert_eq!(GamepadButtons::RIGHT_SHOULDER.bits(), 0x0200);
    assert_eq!(GamepadButtons::A.bits(), 0x1000);
    assert_eq!(GamepadButtons::B.bits(), 0x2000);
    assert_eq!(GamepadButtons::X.bits(), 0x4000);
    assert_eq!(GamepadButtons::Y.bits(), 0x8000);

    let both = GamepadButtons::A | GamepadButtons::B;
    assert!(both.contains(GamepadButtons::A));
    assert!(both.contains(GamepadButtons::B));
    assert!(!both.contains(GamepadButtons::X));
    assert_eq!(
        (both - GamepadButtons::A).bits(),
        GamepadButtons::B.bits()
    );
    assert!(GamepadButtons::NONE.is_empty());
}

#[test]
fn sample_normalization_applies_deadzones_and_trigger_threshold() {
    // Inside the left deadzone.
    let s = GamepadSample {
        left_x: 7000,
        left_y: 0,
        ..Default::default()
    };
    assert_eq!(s.normalized().left_stick, (0.0, 0.0));

    // Full right deflection on the left stick normalizes to 1.0.
    let s = GamepadSample {
        left_x: 32767,
        left_y: 0,
        ..Default::default()
    };
    let st = s.normalized();
    assert!((st.left_stick.0 - 1.0).abs() < 1e-4);
    assert_eq!(st.left_stick.1, 0.0);

    // Radial scaling preserves direction on a diagonal.
    let s = GamepadSample {
        left_x: 20000,
        left_y: 20000,
        ..Default::default()
    };
    let (x, y) = s.normalized().left_stick;
    assert!(x > 0.0 && y > 0.0);
    assert!((x - y).abs() < 1e-4);
    assert!(x > 0.5 && x < 0.7);

    // Right stick has the larger built-in deadzone.
    let s = GamepadSample {
        right_x: 8500,
        right_y: 0,
        ..Default::default()
    };
    assert_eq!(s.normalized().right_stick, (0.0, 0.0));

    // Triggers ignore values at or below the XInput threshold.
    let s = GamepadSample {
        left_trigger: TRIGGER_THRESHOLD,
        right_trigger: 255,
        ..Default::default()
    };
    let st = s.normalized();
    assert_eq!(st.left_trigger, 0.0);
    assert_eq!(st.right_trigger, 1.0);

    let s = GamepadSample {
        left_trigger: 142,
        ..Default::default()
    };
    assert!(s.normalized().left_trigger > 0.4 && s.normalized().left_trigger < 0.6);
}

#[test]
fn direction_prefers_dpad_then_dominant_stick_axis() {
    let dpad = GamepadState {
        buttons: GamepadButtons::DPAD_LEFT,
        left_stick: (1.0, 0.0),
        ..Default::default()
    };
    assert_eq!(dpad.direction(), Some(Direction::Left));

    let stick_up = GamepadState {
        left_stick: (0.1, 0.8),
        ..Default::default()
    };
    assert_eq!(stick_up.direction(), Some(Direction::Up));

    let stick_down = GamepadState {
        left_stick: (-0.2, -0.9),
        ..Default::default()
    };
    assert_eq!(stick_down.direction(), Some(Direction::Down));

    let stick_right = GamepadState {
        left_stick: (0.7, 0.6),
        ..Default::default()
    };
    assert_eq!(stick_right.direction(), Some(Direction::Right));

    let centered = GamepadState {
        left_stick: (0.3, 0.3),
        ..Default::default()
    };
    assert_eq!(centered.direction(), None);
    assert!(GamepadState::default().is_neutral());
}

// ---------------------------------------------------------------------------
// Enumeration, polling, edges, disconnect
// ---------------------------------------------------------------------------

#[test]
fn manager_emits_connect_input_edges_and_disconnect() {
    let mut mgr = GamepadManager::new();
    let empty = [None; MAX_GAMEPADS];
    assert!(mgr.poll(&empty).is_empty());
    assert!(!mgr.is_connected(0));

    let mut readings = [None; MAX_GAMEPADS];
    readings[1] = Some(reading(1, GamepadButtons::A));
    let events = mgr.poll(&readings);
    assert_eq!(events.len(), 2);
    assert_eq!(events[0], GamepadEvent::Connected { slot: 1 });
    match &events[1] {
        GamepadEvent::Input {
            slot,
            state,
            pressed,
            released,
        } => {
            assert_eq!(*slot, 1);
            assert!(state.buttons.contains(GamepadButtons::A));
            assert_eq!(*pressed, GamepadButtons::A);
            assert!(released.is_empty());
        }
        other => panic!("unexpected event {other:?}"),
    }
    assert_eq!(mgr.connected_slots(), vec![1]);
    assert!(mgr.state(1).is_some());

    // Unchanged packet number: no duplicate events.
    assert!(mgr.poll(&readings).is_empty());

    // Button transition: A released, B pressed.
    readings[1] = Some(reading(2, GamepadButtons::B));
    let events = mgr.poll(&readings);
    assert_eq!(events.len(), 1);
    match &events[0] {
        GamepadEvent::Input {
            pressed, released, ..
        } => {
            assert!(pressed.contains(GamepadButtons::B));
            assert!(!pressed.contains(GamepadButtons::A));
            assert!(released.contains(GamepadButtons::A));
            assert!(!released.contains(GamepadButtons::B));
        }
        other => panic!("unexpected event {other:?}"),
    }

    // Disconnect clears the slot.
    readings[1] = None;
    assert_eq!(
        mgr.poll(&readings),
        vec![GamepadEvent::Disconnected { slot: 1 }]
    );
    assert!(!mgr.is_connected(1));
    assert_eq!(mgr.state(1), None);
    assert!(mgr.connected_slots().is_empty());
    assert!(mgr.poll(&readings).is_empty());

    // Reconnect re-emits Connected and fresh pressed edges with the same packet.
    readings[1] = Some(reading(2, GamepadButtons::A));
    let events = mgr.poll(&readings);
    assert_eq!(events[0], GamepadEvent::Connected { slot: 1 });
    match &events[1] {
        GamepadEvent::Input { pressed, .. } => {
            assert_eq!(*pressed, GamepadButtons::A);
        }
        other => panic!("unexpected event {other:?}"),
    }
}

#[test]
fn manager_tracks_multiple_slots_independently() {
    let mut mgr = GamepadManager::new();
    let mut readings = [None; MAX_GAMEPADS];
    readings[0] = Some(reading(10, GamepadButtons::A));
    readings[3] = Some(reading(20, GamepadButtons::B));
    let events = mgr.poll(&readings);
    assert_eq!(mgr.connected_slots(), vec![0, 3]);
    assert!(events.contains(&GamepadEvent::Connected { slot: 0 }));
    assert!(events.contains(&GamepadEvent::Connected { slot: 3 }));

    readings[0] = None;
    let events = mgr.poll(&readings);
    assert_eq!(events, vec![GamepadEvent::Disconnected { slot: 0 }]);
    assert_eq!(mgr.connected_slots(), vec![3]);
}

// ---------------------------------------------------------------------------
// Action mapping
// ---------------------------------------------------------------------------

#[test]
fn mapper_maps_buttons_and_triggers_on_edges_only() {
    let mut mapper = GamepadMapper::new();

    let a = GamepadState {
        buttons: GamepadButtons::A,
        ..Default::default()
    };
    assert_eq!(
        mapper.update(&a, GamepadButtons::A, 0),
        vec![GamepadAction::Confirm]
    );
    // Still held (no new press): no repeat for face buttons.
    assert!(mapper.update(&a, GamepadButtons::NONE, 50).is_empty());

    let b = GamepadState {
        buttons: GamepadButtons::B,
        ..Default::default()
    };
    assert_eq!(
        mapper.update(&b, GamepadButtons::B, 100),
        vec![GamepadAction::Back]
    );

    let shoulders = GamepadState {
        buttons: GamepadButtons::LEFT_SHOULDER | GamepadButtons::RIGHT_SHOULDER,
        ..Default::default()
    };
    assert_eq!(
        mapper.update(
            &shoulders,
            GamepadButtons::LEFT_SHOULDER | GamepadButtons::RIGHT_SHOULDER,
            200,
        ),
        vec![GamepadAction::PrevFocus, GamepadAction::NextFocus]
    );

    // Trigger axes fire on crossing above the XInput threshold, once.
    let mut trigger = GamepadState::default();
    trigger.left_trigger = 0.5;
    assert_eq!(
        mapper.update(&trigger, GamepadButtons::NONE, 300),
        vec![GamepadAction::PrevFocus]
    );
    assert!(mapper.update(&trigger, GamepadButtons::NONE, 316).is_empty());
    trigger.left_trigger = 0.0;
    assert!(mapper.update(&trigger, GamepadButtons::NONE, 332).is_empty());
    trigger.left_trigger = 1.0;
    assert_eq!(
        mapper.update(&trigger, GamepadButtons::NONE, 348),
        vec![GamepadAction::PrevFocus]
    );
    trigger.left_trigger = 0.0;
    trigger.right_trigger = 1.0;
    assert_eq!(
        mapper.update(&trigger, GamepadButtons::NONE, 364),
        vec![GamepadAction::NextFocus]
    );
}

#[test]
fn mapper_repeats_held_direction_and_switches_immediately() {
    let mut mapper = GamepadMapper::new();
    let up = GamepadState {
        buttons: GamepadButtons::DPAD_UP,
        ..Default::default()
    };
    assert_eq!(
        mapper.update(&up, GamepadButtons::DPAD_UP, 1000),
        vec![GamepadAction::Navigate(Direction::Up)]
    );
    assert_eq!(mapper.held_direction(), Some(Direction::Up));

    // Same direction before the repeat delay emits nothing.
    assert!(mapper.update(&up, GamepadButtons::NONE, 1200).is_empty());
    assert!(mapper.tick(1399).is_empty());
    assert_eq!(
        mapper.tick(1400),
        vec![GamepadAction::Navigate(Direction::Up)]
    );
    assert!(mapper.tick(1450).is_empty());
    assert_eq!(
        mapper.tick(1520),
        vec![GamepadAction::Navigate(Direction::Up)]
    );

    // Changing direction fires immediately and restarts the delay.
    let down = GamepadState {
        buttons: GamepadButtons::DPAD_DOWN,
        ..Default::default()
    };
    assert_eq!(
        mapper.update(&down, GamepadButtons::DPAD_DOWN, 1600),
        vec![GamepadAction::Navigate(Direction::Down)]
    );
    assert!(mapper.tick(1999).is_empty());
    assert_eq!(
        mapper.tick(2000),
        vec![GamepadAction::Navigate(Direction::Down)]
    );

    // Releasing clears the held direction and stops repeats.
    let neutral = GamepadState::default();
    assert!(mapper.update(&neutral, GamepadButtons::NONE, 2100).is_empty());
    assert_eq!(mapper.held_direction(), None);
    assert!(mapper.tick(9000).is_empty());
}

#[test]
fn mapper_scrolls_with_right_stick_and_ignores_deadzone() {
    let mut mapper = GamepadMapper::new();
    let stick_up = GamepadState {
        right_stick: (0.0, 1.0),
        ..Default::default()
    };
    assert_eq!(
        mapper.update(&stick_up, GamepadButtons::NONE, 0),
        vec![GamepadAction::Scroll {
            dx: 0.0,
            dy: -STICK_SCROLL_SPEED,
        }]
    );

    let small = GamepadState {
        right_stick: (0.2, 0.2),
        ..Default::default()
    };
    assert!(mapper.update(&small, GamepadButtons::NONE, 16).is_empty());

    let stick_right = GamepadState {
        right_stick: (0.8, 0.0),
        ..Default::default()
    };
    assert_eq!(
        mapper.update(&stick_right, GamepadButtons::NONE, 32),
        vec![GamepadAction::Scroll {
            dx: 0.8 * STICK_SCROLL_SPEED,
            dy: 0.0,
        }]
    );
}

// ---------------------------------------------------------------------------
// InputBridge integration
// ---------------------------------------------------------------------------

#[test]
fn bridge_adopts_first_controller_and_confirms_focused_view() {
    let (mut tree, mut bridge) = scene();
    let mut mgr = GamepadManager::new();

    // Connect with no focus: A maps to Enter pass-through.
    let actions = poll_slot(
        &mut mgr,
        &mut bridge,
        &mut tree,
        0,
        Some(reading(1, GamepadButtons::A)),
        100,
    );
    assert_eq!(bridge.active_gamepad(), Some(0));
    assert_eq!(actions, vec![InputAction::Enter { view: None }]);

    // Release A, focus btn_b, then press A to activate it.
    poll_slot(
        &mut mgr,
        &mut bridge,
        &mut tree,
        0,
        Some(reading(2, GamepadButtons::NONE)),
        200,
    );
    bridge.request_focus("btn_b");
    let actions = poll_slot(
        &mut mgr,
        &mut bridge,
        &mut tree,
        0,
        Some(reading(3, GamepadButtons::A)),
        300,
    );
    assert_eq!(actions.len(), 1);
    match &actions[0] {
        InputAction::Click { view, .. } => assert_eq!(view, "btn_b"),
        other => panic!("unexpected action {other:?}"),
    }
}

#[test]
fn bridge_b_button_back_clears_focus_then_emits_back() {
    let (mut tree, mut bridge) = scene();
    let mut mgr = GamepadManager::new();
    bridge.request_focus("btn_b");

    let actions = poll_slot(
        &mut mgr,
        &mut bridge,
        &mut tree,
        0,
        Some(reading(1, GamepadButtons::B)),
        100,
    );
    assert_eq!(focus_of(&actions), Some(None));
    assert_eq!(actions.len(), 1);

    poll_slot(
        &mut mgr,
        &mut bridge,
        &mut tree,
        0,
        Some(reading(2, GamepadButtons::NONE)),
        200,
    );
    let actions = poll_slot(
        &mut mgr,
        &mut bridge,
        &mut tree,
        0,
        Some(reading(3, GamepadButtons::B)),
        300,
    );
    assert_eq!(actions, vec![InputAction::Back]);
}

#[test]
fn bridge_dpad_and_stick_move_focus_with_held_repeat() {
    let (mut tree, mut bridge) = scene();
    let mut mgr = GamepadManager::new();
    bridge.request_focus("btn_a");

    // D-pad right moves btn_a -> btn_b.
    let actions = poll_slot(
        &mut mgr,
        &mut bridge,
        &mut tree,
        0,
        Some(reading(1, GamepadButtons::DPAD_RIGHT)),
        1000,
    );
    assert_eq!(focus_of(&actions), Some(Some("btn_b".to_string())));

    // Held direction repeats via tick_gamepad -> btn_b -> btn_c.
    assert!(bridge.tick_gamepad(&mut tree, 1399).is_empty());
    let actions = bridge.tick_gamepad(&mut tree, 1400);
    assert_eq!(focus_of(&actions), Some(Some("btn_c".to_string())));

    // Release, then use the left stick to move back left.
    poll_slot(
        &mut mgr,
        &mut bridge,
        &mut tree,
        0,
        Some(reading(2, GamepadButtons::NONE)),
        1500,
    );
    let mut sample = GamepadSample::default();
    sample.left_x = -32767;
    let actions = poll_slot(
        &mut mgr,
        &mut bridge,
        &mut tree,
        0,
        Some(GamepadReading { packet: 3, sample }),
        1600,
    );
    assert_eq!(focus_of(&actions), Some(Some("btn_b".to_string())));
}

#[test]
fn bridge_shoulder_buttons_cycle_focus() {
    let (mut tree, mut bridge) = scene();
    let mut mgr = GamepadManager::new();
    bridge.request_focus("btn_a");

    let actions = poll_slot(
        &mut mgr,
        &mut bridge,
        &mut tree,
        0,
        Some(reading(1, GamepadButtons::RIGHT_SHOULDER)),
        100,
    );
    assert_eq!(focus_of(&actions), Some(Some("btn_b".to_string())));

    poll_slot(
        &mut mgr,
        &mut bridge,
        &mut tree,
        0,
        Some(reading(2, GamepadButtons::NONE)),
        200,
    );
    let actions = poll_slot(
        &mut mgr,
        &mut bridge,
        &mut tree,
        0,
        Some(reading(3, GamepadButtons::LEFT_SHOULDER)),
        300,
    );
    assert_eq!(focus_of(&actions), Some(Some("btn_a".to_string())));
}

#[test]
fn bridge_right_stick_scrolls_focused_scrollable() {
    let (mut tree, mut bridge) = scene();
    bridge.request_focus("panel");

    let connected = GamepadEvent::Connected { slot: 0 };
    assert!(bridge.handle_gamepad(&mut tree, &connected, 0).is_empty());

    let ev = GamepadEvent::Input {
        slot: 0,
        state: GamepadState {
            right_stick: (0.0, -1.0),
            ..Default::default()
        },
        pressed: GamepadButtons::NONE,
        released: GamepadButtons::NONE,
    };
    let actions = bridge.handle_gamepad(&mut tree, &ev, 16);
    assert_eq!(actions.len(), 1);
    match &actions[0] {
        InputAction::Scroll {
            view,
            dx,
            dy,
            offset_y,
            ..
        } => {
            assert_eq!(view.as_deref(), Some("panel"));
            assert_eq!(*dx, 0.0);
            assert_eq!(*dy, STICK_SCROLL_SPEED);
            assert_eq!(*offset_y, STICK_SCROLL_SPEED);
        }
        other => panic!("unexpected action {other:?}"),
    }
    assert_eq!(bridge.scroll_offset("panel"), (0.0, STICK_SCROLL_SPEED));
}

#[test]
fn bridge_disconnect_clears_active_slot_and_stops_repeat() {
    let (mut tree, mut bridge) = scene();
    let mut mgr = GamepadManager::new();
    bridge.request_focus("btn_a");

    poll_slot(
        &mut mgr,
        &mut bridge,
        &mut tree,
        0,
        Some(reading(1, GamepadButtons::DPAD_RIGHT)),
        1000,
    );
    assert_eq!(bridge.active_gamepad(), Some(0));

    // Unplug while the direction is held.
    let actions = poll_slot(&mut mgr, &mut bridge, &mut tree, 0, None, 1100);
    assert!(actions.is_empty());
    assert_eq!(bridge.active_gamepad(), None);
    assert!(bridge.tick_gamepad(&mut tree, 5000).is_empty());

    // A second controller can now take over.
    bridge.request_focus("btn_a");
    poll_slot(
        &mut mgr,
        &mut bridge,
        &mut tree,
        1,
        Some(reading(9, GamepadButtons::DPAD_RIGHT)),
        6000,
    );
    assert_eq!(bridge.active_gamepad(), Some(1));
}

#[test]
fn bridge_ignores_second_controller_while_first_is_active() {
    let (mut tree, mut bridge) = scene();
    let mut mgr = GamepadManager::new();
    bridge.request_focus("btn_a");

    let mut readings = [None; MAX_GAMEPADS];
    readings[0] = Some(reading(1, GamepadButtons::NONE));
    readings[1] = Some(reading(1, GamepadButtons::NONE));
    for ev in mgr.poll(&readings) {
        assert!(bridge.handle_gamepad(&mut tree, &ev, 100).is_empty());
    }
    assert_eq!(bridge.active_gamepad(), Some(0));

    // Slot 1 input while slot 0 is active is ignored.
    readings[1] = Some(reading(2, GamepadButtons::DPAD_RIGHT));
    let mut actions = Vec::new();
    for ev in mgr.poll(&readings) {
        actions.extend(bridge.handle_gamepad(&mut tree, &ev, 200));
    }
    assert!(actions.is_empty());
    assert_eq!(bridge.active_gamepad(), Some(0));

    // Once slot 0 disconnects, the next slot 1 input takes over.
    readings[0] = None;
    readings[1] = Some(reading(3, GamepadButtons::DPAD_RIGHT));
    let mut actions = Vec::new();
    for ev in mgr.poll(&readings) {
        actions.extend(bridge.handle_gamepad(&mut tree, &ev, 300));
    }
    assert_eq!(focus_of(&actions), Some(Some("btn_b".to_string())));
    assert_eq!(bridge.active_gamepad(), Some(1));
}

#[test]
fn xinput_backend_feeds_portable_manager() {
    let mut backend = XInputBackend::new();
    #[cfg(not(windows))]
    assert!(!backend.is_available());

    let mut readings = [None; MAX_GAMEPADS];
    readings[2] = Some(reading(7, GamepadButtons::A));
    let events = backend.poll_readings(&readings);
    assert_eq!(events.first(), Some(&GamepadEvent::Connected { slot: 2 }));
    assert!(matches!(
        events.get(1),
        Some(GamepadEvent::Input { slot: 2, pressed, .. }) if *pressed == GamepadButtons::A
    ));
    assert!(backend.manager().is_connected(2));

    #[cfg(not(windows))]
    assert!(backend.poll().is_empty());

    #[cfg(windows)]
    {
        // Exercises the dynamic XInput load on Windows; no controller is
        // required for this call to be safe. Event contents depend on the
        // attached hardware and are intentionally not asserted.
        let _ = backend.poll();
    }
}
