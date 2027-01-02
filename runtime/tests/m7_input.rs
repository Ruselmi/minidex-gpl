// SPDX-License-Identifier: GPL-3.0-or-later
//! M7.2 input & sensors: touch gestures/routing, keyboard mapping and text
//! commit, simulated sensor streams/listeners, and vibrator state.

use minidex_runtime::input::*;
use std::cell::RefCell;
use std::rc::Rc;

fn approx(a: f32, b: f32) {
    assert!((a - b).abs() < 1e-3, "expected {b}, got {a}");
}

#[test]
fn tap_routes_to_topmost_region() {
    let mut d = TouchDispatcher::default();
    d.add_region(10, Rect::new(0.0, 0.0, 100.0, 100.0));
    d.add_region(20, Rect::new(50.0, 50.0, 150.0, 150.0));
    assert_eq!(d.hit_test(10.0, 10.0), Some(10));
    assert_eq!(d.hit_test(60.0, 60.0), Some(20));
    assert_eq!(d.hit_test(200.0, 200.0), None);
    assert!(Rect::new(0.0, 0.0, 10.0, 10.0).contains(0.0, 0.0));
    assert!(!Rect::new(0.0, 0.0, 10.0, 10.0).contains(10.0, 0.0));

    let down = d.dispatch(MotionEvent::down(0, 10.0, 10.0, 0));
    assert_eq!(down.target, Some(10));
    assert!(down.gestures.is_empty());
    assert!(d.is_active());
    assert_eq!(d.active_target(), Some(10));
    assert_eq!(d.active_pointer_count(), 1);

    let up = d.dispatch(MotionEvent::up(0, 12.0, 12.0, 80));
    assert_eq!(up.target, Some(10));
    assert_eq!(
        up.gestures,
        vec![GestureEvent {
            target: Some(10),
            pointer_id: 0,
            timestamp_ms: 80,
            kind: GestureKind::Tap { x: 12.0, y: 12.0 },
        }]
    );
    assert!(!d.is_active());
}

#[test]
fn tap_uses_hit_test_callback_and_empty_target() {
    let mut d = TouchDispatcher::default();
    d.add_region(1, Rect::new(0.0, 0.0, 500.0, 500.0));
    d.set_hit_test(|x, y| if x >= 100.0 && y >= 100.0 { Some(77) } else { None });
    assert_eq!(d.hit_test(150.0, 120.0), Some(77));
    assert_eq!(d.hit_test(10.0, 10.0), None);

    let down = d.dispatch(MotionEvent::down(3, 10.0, 10.0, 0));
    assert_eq!(down.target, None);
    let up = d.dispatch(MotionEvent::up(3, 10.0, 10.0, 10));
    assert_eq!(up.target, None);
    assert_eq!(
        up.gestures,
        vec![GestureEvent {
            target: None,
            pointer_id: 3,
            timestamp_ms: 10,
            kind: GestureKind::Tap { x: 10.0, y: 10.0 },
        }]
    );

    d.clear_hit_test();
    assert_eq!(d.hit_test(10.0, 10.0), Some(1));
}

#[test]
fn long_press_via_advance_clock_and_no_tap_after() {
    let mut d = TouchDispatcher::new(TouchConfig {
        long_press_duration_ms: 300,
        ..TouchConfig::default()
    });
    d.add_region(5, Rect::new(0.0, 0.0, 100.0, 100.0));
    d.dispatch(MotionEvent::down(0, 20.0, 20.0, 1000));
    assert!(d.advance(1299).is_empty());
    let g = d.advance(1300);
    assert_eq!(
        g,
        vec![GestureEvent {
            target: Some(5),
            pointer_id: 0,
            timestamp_ms: 1300,
            kind: GestureKind::LongPress {
                x: 20.0,
                y: 20.0,
                duration_ms: 300,
            },
        }]
    );
    assert!(d.advance(2000).is_empty(), "long press fires only once");
    let up = d.dispatch(MotionEvent::up(0, 20.0, 20.0, 2000));
    assert!(up.gestures.is_empty(), "no tap after long press");
    assert!(!d.is_active());
}

#[test]
fn long_press_from_move_within_slop() {
    let mut d = TouchDispatcher::new(TouchConfig {
        touch_slop: 8.0,
        long_press_duration_ms: 500,
        ..TouchConfig::default()
    });
    d.add_region(2, Rect::new(0.0, 0.0, 100.0, 100.0));
    d.dispatch(MotionEvent::down(0, 10.0, 10.0, 0));
    let early = d.dispatch(MotionEvent::move_to(0, 13.0, 10.0, 400));
    assert!(early.gestures.is_empty());
    let held = d.dispatch(MotionEvent::move_to(0, 14.0, 10.0, 500));
    assert_eq!(held.gestures.len(), 1);
    assert_eq!(
        held.gestures[0].kind,
        GestureKind::LongPress {
            x: 14.0,
            y: 10.0,
            duration_ms: 500,
        }
    );
}

#[test]
fn drag_emits_moves_and_slow_lift_has_no_fling() {
    let mut d = TouchDispatcher::default();
    d.add_region(5, Rect::new(0.0, 0.0, 200.0, 200.0));
    let down = d.dispatch(MotionEvent::down(0, 10.0, 10.0, 0));
    assert_eq!(down.target, Some(5));

    let within = d.dispatch(MotionEvent::move_to(0, 15.0, 10.0, 10));
    assert!(within.gestures.is_empty());

    let dragged = d.dispatch(MotionEvent::move_to(0, 30.0, 25.0, 40));
    assert_eq!(dragged.target, Some(5));
    assert_eq!(
        dragged.gestures,
        vec![GestureEvent {
            target: Some(5),
            pointer_id: 0,
            timestamp_ms: 40,
            kind: GestureKind::Drag {
                start_x: 10.0,
                start_y: 10.0,
                x: 30.0,
                y: 25.0,
                dx: 20.0,
                dy: 15.0,
            },
        }]
    );

    let up = d.dispatch(MotionEvent::up(0, 30.0, 25.0, 400));
    assert!(up.gestures.is_empty(), "slow lift after drag is not a fling");
    assert!(!d.is_active());
}

#[test]
fn fling_detected_and_threshold_configurable() {
    let mut d = TouchDispatcher::new(TouchConfig {
        fling_min_velocity: 1000.0,
        ..TouchConfig::default()
    });
    d.add_region(9, Rect::new(0.0, 0.0, 500.0, 500.0));
    d.dispatch(MotionEvent::down(0, 0.0, 0.0, 0));
    let drag = d.dispatch(MotionEvent::move_to(0, 100.0, 0.0, 10));
    assert_eq!(drag.gestures.len(), 1);
    assert!(matches!(drag.gestures[0].kind, GestureKind::Drag { .. }));
    let up = d.dispatch(MotionEvent::up(0, 200.0, 0.0, 20));
    assert_eq!(up.target, Some(9));
    assert_eq!(up.gestures.len(), 1);
    match &up.gestures[0].kind {
        GestureKind::Fling {
            x,
            y,
            velocity_x,
            velocity_y,
        } => {
            approx(*x, 200.0);
            approx(*y, 0.0);
            approx(*velocity_x, 10000.0);
            approx(*velocity_y, 0.0);
        }
        other => panic!("expected fling, got {other:?}"),
    }

    // Raising the threshold suppresses the same gesture.
    d.set_config(TouchConfig {
        fling_min_velocity: 20000.0,
        ..TouchConfig::default()
    });
    d.dispatch(MotionEvent::down(0, 0.0, 0.0, 100));
    d.dispatch(MotionEvent::move_to(0, 100.0, 0.0, 110));
    let up = d.dispatch(MotionEvent::up(0, 200.0, 0.0, 120));
    assert!(up.gestures.is_empty());
}

#[test]
fn slop_configuration_changes_tap_vs_drag() {
    let mut d = TouchDispatcher::new(TouchConfig {
        touch_slop: 20.0,
        ..TouchConfig::default()
    });
    d.dispatch(MotionEvent::down(0, 0.0, 0.0, 0));
    let move_small = d.dispatch(MotionEvent::move_to(0, 15.0, 0.0, 10));
    assert!(move_small.gestures.is_empty());
    let up = d.dispatch(MotionEvent::up(0, 15.0, 0.0, 20));
    assert_eq!(up.gestures.len(), 1);
    assert!(matches!(up.gestures[0].kind, GestureKind::Tap { .. }));

    d.dispatch(MotionEvent::down(0, 0.0, 0.0, 100));
    let move_big = d.dispatch(MotionEvent::move_to(0, 25.0, 0.0, 110));
    assert_eq!(move_big.gestures.len(), 1);
    assert!(matches!(move_big.gestures[0].kind, GestureKind::Drag { .. }));
}

#[test]
fn pinch_scales_and_suppresses_tap() {
    let mut d = TouchDispatcher::default();
    d.add_region(3, Rect::new(0.0, 0.0, 400.0, 400.0));
    let down0 = d.dispatch(MotionEvent::down(0, 100.0, 100.0, 0));
    assert_eq!(down0.target, Some(3));

    let down1 = d.dispatch(MotionEvent::multi(
        MotionAction::Down,
        1,
        vec![Pointer::new(0, 100.0, 100.0), Pointer::new(1, 200.0, 100.0)],
        10,
    ));
    assert_eq!(down1.target, Some(3));
    assert!(down1.gestures.is_empty(), "pinch baseline set on second down");
    assert_eq!(d.active_pointer_count(), 2);

    let spread = d.dispatch(MotionEvent::multi(
        MotionAction::Move,
        0,
        vec![Pointer::new(0, 50.0, 100.0), Pointer::new(1, 200.0, 100.0)],
        20,
    ));
    assert_eq!(
        spread.gestures,
        vec![GestureEvent {
            target: Some(3),
            pointer_id: 0,
            timestamp_ms: 20,
            kind: GestureKind::Pinch {
                focus_x: 125.0,
                focus_y: 100.0,
                scale: 1.5,
                span: 150.0,
                initial_span: 100.0,
            },
        }]
    );

    let pinch_in = d.dispatch(MotionEvent::multi(
        MotionAction::Move,
        1,
        vec![Pointer::new(0, 50.0, 100.0), Pointer::new(1, 100.0, 100.0)],
        30,
    ));
    assert_eq!(pinch_in.gestures.len(), 1);
    match &pinch_in.gestures[0].kind {
        GestureKind::Pinch {
            focus_x,
            focus_y,
            scale,
            span,
            initial_span,
        } => {
            approx(*focus_x, 75.0);
            approx(*focus_y, 100.0);
            approx(*scale, 0.5);
            approx(*span, 50.0);
            approx(*initial_span, 100.0);
        }
        other => panic!("expected pinch, got {other:?}"),
    }

    // Lifting one finger keeps the sequence alive; lifting the last ends it
    // without a tap or fling.
    let up1 = d.dispatch(MotionEvent::multi(
        MotionAction::Up,
        1,
        vec![Pointer::new(0, 50.0, 100.0), Pointer::new(1, 100.0, 100.0)],
        40,
    ));
    assert!(up1.gestures.is_empty());
    assert_eq!(d.active_pointer_count(), 1);
    let up0 = d.dispatch(MotionEvent::up(0, 50.0, 100.0, 50));
    assert!(up0.gestures.is_empty());
    assert!(!d.is_active());
}

#[test]
fn cancel_drops_sequence_without_gesture() {
    let mut d = TouchDispatcher::default();
    d.add_region(4, Rect::new(0.0, 0.0, 100.0, 100.0));
    d.dispatch(MotionEvent::down(0, 10.0, 10.0, 0));
    let cancel = d.dispatch(MotionEvent::cancel_all(10));
    assert_eq!(cancel.target, Some(4));
    assert!(cancel.gestures.is_empty());
    assert!(!d.is_active());
    let stray_up = d.dispatch(MotionEvent::up(0, 10.0, 10.0, 20));
    assert_eq!(stray_up.target, None);
    assert!(stray_up.gestures.is_empty());
}

#[test]
fn key_mapping_and_android_codes() {
    assert_eq!(KeyCode::A.android_code(), 29);
    assert_eq!(KeyCode::from_android(29), Some(KeyCode::A));
    assert_eq!(KeyCode::from_android(66), Some(KeyCode::Enter));
    assert_eq!(KeyCode::from_android(67), Some(KeyCode::Del));
    assert_eq!(KeyCode::from_android(21), Some(KeyCode::DpadLeft));
    assert_eq!(KeyCode::from_android(999), None);

    assert_eq!(key_to_char(KeyCode::A, MetaState::NONE), Some('a'));
    assert_eq!(key_to_char(KeyCode::A, MetaState::SHIFT_ON), Some('A'));
    assert_eq!(key_to_char(KeyCode::Z, MetaState::SHIFT_RIGHT_ON), Some('Z'));
    assert_eq!(key_to_char(KeyCode::One, MetaState::NONE), Some('1'));
    assert_eq!(key_to_char(KeyCode::One, MetaState::SHIFT_ON), Some('!'));
    assert_eq!(key_to_char(KeyCode::Zero, MetaState::SHIFT_ON), Some(')'));
    assert_eq!(key_to_char(KeyCode::Space, MetaState::NONE), Some(' '));
    assert_eq!(key_to_char(KeyCode::Enter, MetaState::NONE), Some('\n'));
    assert_eq!(key_to_char(KeyCode::Del, MetaState::NONE), None);
    assert_eq!(key_to_char(KeyCode::DpadUp, MetaState::NONE), None);
    assert_eq!(key_to_char(KeyCode::A, MetaState::CTRL_ON), None);

    let ev = KeyEvent::down(KeyCode::X, MetaState::SHIFT_ON, 5).with_repeat(2);
    assert_eq!(ev.unicode_char(), Some('X'));
    assert_eq!(ev.repeat, 2);
    assert_eq!(ev.action, KeyAction::Down);

    assert_eq!(MotionAction::from_android_action(0), Some(MotionAction::Down));
    assert_eq!(MotionAction::from_android_action(5), Some(MotionAction::Down));
    assert_eq!(MotionAction::from_android_action(6), Some(MotionAction::Up));
    assert_eq!(MotionAction::from_android_action(3), Some(MotionAction::Cancel));
    assert_eq!(MotionAction::from_android_action(99), None);
    assert_eq!(MotionAction::Up.android_action(), 1);
}

#[test]
fn keyboard_shift_editing_arrow_and_ctrl() {
    let mut kb = Keyboard::new();

    let o = kb.handle_key(KeyEvent::down(KeyCode::ShiftLeft, MetaState::NONE, 0));
    assert!(o.handled);
    assert!(o.text.is_none());
    assert!(kb.meta_state().is_shift());

    let o = kb.handle_key(KeyEvent::down(KeyCode::A, MetaState::NONE, 10));
    assert_eq!(o.text.as_deref(), Some("A"));
    assert_eq!(kb.text(), "A");
    assert_eq!(kb.cursor(), 1);

    let o = kb.handle_key(KeyEvent::down(KeyCode::B, MetaState::SHIFT_ON, 15));
    assert_eq!(o.text.as_deref(), Some("B"), "event meta applies too");

    kb.handle_key(KeyEvent::up(KeyCode::B, MetaState::SHIFT_ON, 16));
    let o = kb.handle_key(KeyEvent::up(KeyCode::ShiftLeft, MetaState::NONE, 20));
    assert!(o.text.is_none());
    assert!(!kb.meta_state().is_shift());

    let o = kb.handle_key(KeyEvent::down(KeyCode::Two, MetaState::NONE, 30));
    assert_eq!(o.text.as_deref(), Some("2"));
    let o = kb.handle_key(KeyEvent::down(KeyCode::Enter, MetaState::NONE, 40));
    assert_eq!(o.text.as_deref(), Some("\n"));
    assert_eq!(kb.text(), "AB2\n");
    assert_eq!(kb.cursor(), 4);

    kb.handle_key(KeyEvent::down(KeyCode::DpadLeft, MetaState::NONE, 50));
    assert_eq!(kb.cursor(), 3);
    let o = kb.handle_key(KeyEvent::down(KeyCode::Del, MetaState::NONE, 60));
    assert!(o.handled);
    assert!(o.text.is_none());
    assert_eq!(kb.text(), "AB\n");
    assert_eq!(kb.cursor(), 2);

    kb.handle_key(KeyEvent::down(KeyCode::DpadLeft, MetaState::NONE, 70));
    assert_eq!(kb.cursor(), 1);
    kb.commit_text("XY");
    assert_eq!(kb.text(), "AXYB\n");
    assert_eq!(kb.cursor(), 3);

    // CTRL suppresses character commit but still queues the key.
    kb.handle_key(KeyEvent::down(KeyCode::CtrlLeft, MetaState::NONE, 80));
    assert!(kb.meta_state().is_ctrl());
    let before = kb.text().to_string();
    let o = kb.handle_key(KeyEvent::down(KeyCode::C, MetaState::NONE, 90));
    assert!(o.text.is_none());
    assert_eq!(kb.text(), before);
    kb.handle_key(KeyEvent::up(KeyCode::CtrlLeft, MetaState::NONE, 100));
    assert!(!kb.meta_state().is_ctrl());

    let o = kb.handle_key(KeyEvent::down(KeyCode::DpadUp, MetaState::NONE, 110));
    assert!(o.handled);
    assert_eq!(kb.cursor(), 3);

    assert_eq!(kb.take_text(), "AXYB\n");
    assert_eq!(kb.text(), "");
    assert_eq!(kb.cursor(), 0);
}

#[test]
fn keyboard_queue_order_and_commit() {
    let mut kb = Keyboard::new();
    let h = KeyEvent::down(KeyCode::H, MetaState::NONE, 1);
    let i = KeyEvent::down(KeyCode::I, MetaState::NONE, 2);
    kb.handle_key(h.clone());
    kb.handle_key(i.clone());
    kb.commit_text("!");
    let events: Vec<InputEvent> = kb.queue().iter().cloned().collect();
    assert_eq!(
        events,
        vec![
            InputEvent::Key(h),
            InputEvent::Text("h".to_string()),
            InputEvent::Key(i),
            InputEvent::Text("i".to_string()),
            InputEvent::Text("!".to_string()),
        ]
    );
    assert_eq!(kb.queue_len(), 5);
    let first = kb.pop_event().unwrap();
    assert!(matches!(first, InputEvent::Key(_)));
    while kb.pop_event().is_some() {}
    assert!(kb.queue().is_empty());
}

#[test]
fn input_queue_fifo() {
    let mut q = InputQueue::new();
    assert!(q.is_empty());
    let motion = MotionEvent::down(0, 1.0, 2.0, 3);
    let key = KeyEvent::down(KeyCode::Enter, MetaState::NONE, 4);
    q.enqueue_motion(motion.clone());
    q.enqueue_key(key.clone());
    q.commit_text("hi");
    assert_eq!(q.len(), 3);
    assert_eq!(q.peek(), Some(&InputEvent::Motion(motion.clone())));
    assert_eq!(q.pop(), Some(InputEvent::Motion(motion)));
    assert_eq!(q.pop(), Some(InputEvent::Key(key)));
    assert_eq!(q.pop(), Some(InputEvent::Text("hi".to_string())));
    assert!(q.pop().is_none());
    q.push_text("a");
    assert_eq!(q.drain(), vec![InputEvent::Text("a".to_string())]);
}

#[test]
fn sensors_default_gravity_and_sampling() {
    let mut mgr = SensorManager::new();
    assert_eq!(mgr.now_ms(), 0);
    assert_eq!(
        mgr.sensor_value(SensorType::Accelerometer),
        [0.0, 0.0, 9.81]
    );
    assert_eq!(mgr.sensor_value(SensorType::Gyroscope), [0.0, 0.0, 0.0]);
    assert_eq!(
        mgr.sensor_value(SensorType::Magnetometer),
        [0.0, 30.0, -40.0]
    );

    let seen: Rc<RefCell<Vec<SensorSample>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = seen.clone();
    let id = mgr.register_listener(SensorType::Accelerometer, 20, move |s| {
        sink.borrow_mut().push(*s);
    });
    assert_eq!(mgr.listener_count(), 1);
    assert_eq!(mgr.listener_interval(id), Some(20));

    assert!(mgr.advance(19).is_empty());
    let out = mgr.advance(1);
    assert_eq!(
        out,
        vec![SensorSample {
            sensor: SensorType::Accelerometer,
            x: 0.0,
            y: 0.0,
            z: 9.81,
            timestamp_ms: 20,
        }]
    );
    approx(out[0].magnitude(), 9.81);
    assert_eq!(seen.borrow().as_slice(), out.as_slice());
    assert_eq!(mgr.pending_samples(), 1);

    let out = mgr.advance(40);
    assert_eq!(out.len(), 2);
    assert_eq!(out[0].timestamp_ms, 40);
    assert_eq!(out[1].timestamp_ms, 60);
    assert_eq!(seen.borrow().len(), 3);
    assert_eq!(mgr.pending_samples(), 3);

    mgr.set_sensor_value(SensorType::Accelerometer, [1.5, -2.0, 9.0]);
    let out = mgr.advance(20);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].values(), [1.5, -2.0, 9.0]);
    assert_eq!(out[0].timestamp_ms, 80);

    assert_eq!(mgr.drain_samples().len(), 4);
    assert_eq!(mgr.pending_samples(), 0);
    assert!(mgr.poll_sample().is_none());

    assert!(mgr.unregister_listener(id));
    assert!(!mgr.unregister_listener(id));
    assert_eq!(mgr.listener_count(), 0);
    assert!(mgr.advance(100).is_empty());
    assert_eq!(seen.borrow().len(), 4);
}

#[test]
fn sensors_listener_intervals_and_multiple_streams() {
    let mut mgr = SensorManager::new();
    let gyro_seen: Rc<RefCell<Vec<SensorSample>>> = Rc::new(RefCell::new(Vec::new()));
    let gsink = gyro_seen.clone();
    let mag_seen: Rc<RefCell<Vec<SensorSample>>> = Rc::new(RefCell::new(Vec::new()));
    let msink = mag_seen.clone();

    let gid = mgr.register_listener(SensorType::Gyroscope, 10, move |s| {
        gsink.borrow_mut().push(*s);
    });
    let mid = mgr.register_listener(SensorType::Magnetometer, 0, move |s| {
        msink.borrow_mut().push(*s);
    });
    assert_eq!(
        mgr.listener_interval(mid),
        Some(SensorType::Magnetometer.default_interval_ms())
    );
    assert_eq!(mgr.listener_interval(mid), Some(40));
    let extra = mgr.register_listener(SensorType::Accelerometer, 0, |_| {});
    assert_eq!(extra.0, 3, "listener ids increase");
    assert!(mgr.unregister_listener(extra));

    let samples = mgr.advance_to(40);
    let gyro: Vec<_> = samples
        .iter()
        .filter(|s| s.sensor == SensorType::Gyroscope)
        .collect();
    assert_eq!(gyro.len(), 4);
    assert_eq!(
        gyro.iter().map(|s| s.timestamp_ms).collect::<Vec<_>>(),
        vec![10, 20, 30, 40]
    );
    assert_eq!(gyro[0].values(), [0.0, 0.0, 0.0]);
    let mag: Vec<_> = samples
        .iter()
        .filter(|s| s.sensor == SensorType::Magnetometer)
        .collect();
    assert_eq!(mag.len(), 1);
    assert_eq!(mag[0].timestamp_ms, 40);
    assert_eq!(mag[0].values(), [0.0, 30.0, -40.0]);
    assert_eq!(gyro_seen.borrow().len(), 4);
    assert_eq!(mag_seen.borrow().len(), 1);

    // Past timestamps are a no-op, current timestamp returns no duplicates.
    assert!(mgr.advance_to(40).is_empty());
    assert!(mgr.advance_to(10).is_empty());

    // Changing a listener's interval reschedules from the current clock.
    assert!(mgr.set_listener_interval(gid, 20));
    assert_eq!(mgr.listener_interval(gid), Some(20));
    assert!(!mgr.set_listener_interval(ListenerId(999), 10));
    let samples = mgr.advance(20); // now 60, gyro next at 60, mag next at 80
    let gyro: Vec<_> = samples
        .iter()
        .filter(|s| s.sensor == SensorType::Gyroscope)
        .collect();
    assert_eq!(gyro.len(), 1);
    assert_eq!(gyro[0].timestamp_ms, 60);
    assert!(samples.iter().all(|s| s.sensor == SensorType::Gyroscope));
    assert_eq!(gyro_seen.borrow().len(), 5);

    mgr.set_sample(SensorType::Gyroscope, 0.25, -0.5, 0.75);
    let samples = mgr.advance(20); // now 80: gyro @80, magnetometer @80
    assert!(samples
        .iter()
        .any(|s| s.sensor == SensorType::Gyroscope && s.values() == [0.25, -0.5, 0.75]));
    assert!(samples
        .iter()
        .any(|s| s.sensor == SensorType::Magnetometer && s.timestamp_ms == 80));
    assert_eq!(mag_seen.borrow().len(), 2);
}

#[test]
fn vibrator_duration_cancel_and_has_vibrator() {
    let mut v = Vibrator::new(true);
    assert!(v.has_vibrator());
    assert!(!v.is_vibrating());
    assert!(!v.is_active());
    assert_eq!(v.pattern_index(), None);

    assert!(v.vibrate(100));
    assert!(v.is_vibrating());
    assert!(v.is_active());
    assert_eq!(v.remaining_ms(), 100);
    v.advance(40);
    assert!(v.is_vibrating());
    assert_eq!(v.remaining_ms(), 60);
    v.advance(60);
    assert!(!v.is_vibrating());
    assert!(!v.is_active());
    assert_eq!(v.remaining_ms(), 0);

    // Cancel stops immediately and stays stopped.
    assert!(v.vibrate(1000));
    v.advance(10);
    assert!(v.is_vibrating());
    v.cancel();
    assert!(!v.is_vibrating());
    assert!(!v.is_active());
    v.advance(5000);
    assert!(!v.is_vibrating());

    // Zero duration does not start.
    assert!(!v.vibrate(0));
    assert!(!v.is_vibrating());

    // Device without a vibrator refuses every request.
    let mut none = Vibrator::new(false);
    assert!(!none.has_vibrator());
    assert!(!none.vibrate(100));
    assert!(!none.vibrate_pattern(&[0, 100], -1));
    assert!(!none.is_vibrating());
    assert!(!none.is_active());
    none.set_has_vibrator(true);
    assert!(none.vibrate(50));
    assert!(none.is_vibrating());
    none.set_has_vibrator(false);
    assert!(!none.is_vibrating(), "losing vibrator cancels active vibration");
}

#[test]
fn vibrator_pattern_sequence_and_repeat() {
    let mut v = Vibrator::new(true);
    // First entry is the initial off delay; index 1 is the first on segment.
    assert!(v.vibrate_pattern(&[0, 100, 50, 200], -1));
    assert_eq!(v.pattern_index(), Some(1));
    assert!(v.is_vibrating());
    assert_eq!(v.remaining_ms(), 100);

    v.advance(40);
    assert!(v.is_vibrating());
    assert_eq!(v.remaining_ms(), 60);

    v.advance(60); // transitions into the off gap
    assert!(!v.is_vibrating());
    assert!(v.is_active());
    assert_eq!(v.pattern_index(), Some(2));
    assert_eq!(v.remaining_ms(), 50);

    v.advance(50); // on segment 200ms
    assert!(v.is_vibrating());
    assert_eq!(v.pattern_index(), Some(3));
    assert_eq!(v.remaining_ms(), 200);

    v.advance(200); // single pass complete
    assert!(!v.is_vibrating());
    assert!(!v.is_active());
    assert_eq!(v.pattern_index(), None);

    // Non-zero initial delay.
    assert!(v.vibrate_pattern(&[50, 100, 50], -1));
    assert!(!v.is_vibrating());
    assert!(v.is_active());
    assert_eq!(v.remaining_ms(), 50);
    v.advance(50);
    assert!(v.is_vibrating());
    assert_eq!(v.remaining_ms(), 100);
    v.cancel();

    // Repeat wraps back to the configured index (an on segment here).
    assert!(v.vibrate_pattern(&[0, 100, 50, 100], 1));
    assert_eq!(v.pattern_index(), Some(1));
    v.advance(100);
    assert_eq!(v.pattern_index(), Some(2));
    v.advance(50);
    assert_eq!(v.pattern_index(), Some(3));
    v.advance(100);
    assert!(v.is_vibrating());
    assert!(v.is_active());
    assert_eq!(v.pattern_index(), Some(1));
    assert_eq!(v.remaining_ms(), 100);

    // All-zero or empty patterns are rejected and cancel previous state.
    assert!(!v.vibrate_pattern(&[], -1));
    assert!(!v.is_active());
    assert!(!v.vibrate_pattern(&[0, 0, 0], -1));
    assert!(!v.is_active());
}
