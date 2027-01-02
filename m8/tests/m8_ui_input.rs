// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests for the desktop-window -> ViewTree input bridge.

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

/// 320x240 view in a 320x240 logical window: 1:1 coordinates.
fn scene() -> (ViewTree, InputBridge) {
    let mut tree = ViewTree::new();
    let mut bridge = InputBridge::new(Viewport::new(320, 240, 320, 240));
    let nodes = [
        view("bg", ViewKind::Container, 0, 0, 320, 240, ""),
        view("title", ViewKind::TextView, 10, 10, 300, 30, "MINIDEX"),
        view("btn_ok", ViewKind::Button, 40, 80, 120, 40, "OK"),
        view("btn_cancel", ViewKind::Button, 180, 80, 100, 40, "CANCEL"),
        view("entry", ViewKind::EditText, 30, 140, 260, 36, ""),
        view("panel", ViewKind::Container, 0, 190, 320, 50, ""),
    ];
    for node in nodes {
        bridge.add_view(&mut tree, node);
    }
    bridge.register_scrollable("panel", 320.0, 800.0);
    (tree, bridge)
}

fn taps(bridge: &mut InputBridge, tree: &mut ViewTree, x: f32, y: f32, t0: u64) -> Vec<InputAction> {
    let mut out = bridge.handle_touch(tree, TouchEvent::new(TouchPhase::Down, x, y, t0));
    out.extend(bridge.handle_touch(tree, TouchEvent::new(TouchPhase::Up, x, y, t0 + 40)));
    out
}

// ---------------------------------------------------------------------------
// Coordinate transform
// ---------------------------------------------------------------------------

#[test]
fn viewport_fit_letterboxes_and_roundtrips() {
    // 200x100 view inside a 400x400 window: 2x scale, 100px letterbox top/bottom.
    let vp = Viewport::new(400, 400, 200, 100);
    assert_eq!(vp.mode, ScaleMode::Fit);
    assert_eq!(vp.scales(), (0.5, 0.5));
    assert_eq!(vp.offset(), (0.0, 100.0));
    assert_eq!(
        vp.content_rect(),
        RectF {
            x: 0.0,
            y: 100.0,
            w: 400.0,
            h: 200.0
        }
    );
    assert_eq!(vp.window_to_view(100.0, 150.0), (50.0, 25.0));
    assert_eq!(vp.window_to_view_px(101.0, 151.0), (50, 25));
    assert_eq!(vp.view_to_window(50.0, 25.0), (100.0, 150.0));

    // Letterbox bars are outside the content and map above/below the view.
    assert!(!vp.contains_window(100.0, 50.0));
    assert!(vp.contains_window(100.0, 100.0));
    assert!(vp.contains_window(100.0, 299.9));
    assert!(!vp.contains_window(100.0, 300.0));
    assert_eq!(vp.window_to_view(100.0, 50.0), (50.0, -25.0));
}

#[test]
fn viewport_hidpi_scale_factor_maps_logical_window_units() {
    // Same layout at scale_factor 2.0: physical 800x800, view scaled 4x.
    let vp = Viewport::new(400, 400, 200, 100).with_scale_factor(2.0);
    assert_eq!(vp.scales(), (0.5, 0.5));
    assert_eq!(vp.offset(), (0.0, 200.0));
    assert_eq!(
        vp.content_rect(),
        RectF {
            x: 0.0,
            y: 100.0,
            w: 400.0,
            h: 200.0
        }
    );
    assert_eq!(vp.window_to_view(50.0, 75.0), (25.0, -12.5));
    assert_eq!(vp.view_to_window(25.0, -12.5), (50.0, 75.0));
    assert_eq!(vp.window_to_view(100.0, 100.0), (50.0, 0.0));
    assert_eq!(vp.view_to_window(50.0, 0.0), (100.0, 100.0));
    assert_eq!(vp.view_to_window(50.0, 50.0), (100.0, 200.0));
}

#[test]
fn viewport_stretch_and_fill_modes() {
    let stretch = Viewport::new(400, 400, 200, 100).with_mode(ScaleMode::Stretch);
    assert_eq!(stretch.scales(), (0.5, 0.25));
    assert_eq!(stretch.window_to_view(100.0, 150.0), (50.0, 37.5));
    assert_eq!(stretch.view_to_window(50.0, 37.5), (100.0, 150.0));
    assert_eq!(
        stretch.content_rect(),
        RectF {
            x: 0.0,
            y: 0.0,
            w: 400.0,
            h: 400.0
        }
    );

    let fill = Viewport::new(400, 400, 200, 100).with_mode(ScaleMode::Fill);
    assert_eq!(fill.scales(), (0.25, 0.25));
    assert_eq!(fill.offset(), (-200.0, 0.0));
    assert_eq!(fill.window_to_view(100.0, 100.0), (75.0, 25.0));
    assert_eq!(fill.view_to_window(75.0, 25.0), (100.0, 100.0));
    assert_eq!(
        fill.content_rect(),
        RectF {
            x: -200.0,
            y: 0.0,
            w: 800.0,
            h: 400.0
        }
    );
    assert!(fill.contains_window(100.0, 100.0));
    assert!(!fill.contains_window(0.0, 500.0));
}

#[test]
fn viewport_resize_recomputes_transform() {
    let mut vp = Viewport::new(400, 400, 200, 100);
    assert_eq!(vp.window_to_view(100.0, 150.0), (50.0, 25.0));
    vp.resize(800, 400);
    assert_eq!(vp.scales(), (0.25, 0.25));
    assert_eq!(vp.offset(), (0.0, 0.0));
    assert_eq!(vp.window_to_view(100.0, 100.0), (25.0, 25.0));
    vp.set_view_size(100, 100);
    // 800x400 window, 100x100 view: 4x scale with 200px pillarbox on each side.
    assert_eq!(vp.scales(), (0.25, 0.25));
    assert_eq!(vp.offset(), (200.0, 0.0));
    assert_eq!(vp.window_to_view(200.0, 0.0), (0.0, 0.0));
    assert_eq!(vp.window_to_view(400.0, 400.0), (50.0, 100.0));
}

// ---------------------------------------------------------------------------
// Hit testing
// ---------------------------------------------------------------------------

#[test]
fn hit_test_topmost_and_boundaries() {
    let (tree, bridge) = scene();
    assert_eq!(bridge.hit_test(50.0, 90.0), Some("btn_ok"));
    assert_eq!(bridge.hit_test(39.9, 90.0), Some("bg"));
    assert_eq!(bridge.hit_test(40.0, 80.0), Some("btn_ok"));
    // Rect is half-open: x == x + w is outside.
    assert_eq!(bridge.hit_test(160.0, 90.0), Some("bg"));
    assert_eq!(bridge.hit_test(159.9, 90.0), Some("btn_ok"));
    assert_eq!(bridge.hit_test(20.0, 20.0), Some("title"));
    assert_eq!(bridge.hit_test(20.0, 200.0), Some("panel"));
    assert_eq!(bridge.hit_test(-1.0, 10.0), None);
    assert_eq!(bridge.hit_test(320.0, 10.0), None);
    assert_eq!(bridge.hit_test(10.0, 500.0), None);
    assert_eq!(bridge.view_at_window(50.0, 90.0), Some("btn_ok"));
    assert_eq!(tree.get_view("btn_ok").unwrap().clicks, 0);
}

#[test]
fn hit_test_uses_viewport_transform() {
    // 200x100 view in 400x400 window (Fit): view pixel = (win - offset) / 2.
    let mut tree = ViewTree::new();
    let mut bridge = InputBridge::new(Viewport::new(400, 400, 200, 100));
    bridge.add_view(&mut tree, view("bg", ViewKind::Container, 0, 0, 200, 100, ""));
    bridge.add_view(&mut tree, view("btn", ViewKind::Button, 40, 20, 100, 40, "GO"));
    // Window (100, 150) -> view (50, 25).
    assert_eq!(bridge.view_at_window(100.0, 150.0), Some("btn"));
    // In the letterbox bar: view y is negative -> no hit.
    assert_eq!(bridge.view_at_window(100.0, 50.0), None);
    assert_eq!(bridge.hit_test(50.0, 25.0), Some("btn"));
    assert_eq!(bridge.hit_test(50.0, 19.0), Some("bg"));
}

// ---------------------------------------------------------------------------
// Touch: down/up click, drag, long press, double click
// ---------------------------------------------------------------------------

#[test]
fn tap_dispatches_click_and_updates_viewtree_counter() {
    let (mut tree, mut bridge) = scene();
    let actions = taps(&mut bridge, &mut tree, 60.0, 90.0, 1_000);
    assert_eq!(
        actions,
        vec![
            InputAction::Press {
                view: "btn_ok".to_string(),
                x: 60,
                y: 90
            },
            InputAction::Click {
                view: "btn_ok".to_string(),
                x: 60,
                y: 90
            },
        ]
    );
    assert_eq!(tree.get_view("btn_ok").unwrap().clicks, 1);
    assert_eq!(tree.get_view("bg").unwrap().clicks, 0);
    assert_eq!(tree.get_view("btn_cancel").unwrap().clicks, 0);
}

#[test]
fn tap_through_scaled_window_maps_click_coordinates() {
    let mut tree = ViewTree::new();
    let mut bridge = InputBridge::new(Viewport::new(400, 400, 200, 100));
    bridge.add_view(&mut tree, view("bg", ViewKind::Container, 0, 0, 200, 100, ""));
    bridge.add_view(&mut tree, view("btn", ViewKind::Button, 40, 20, 100, 40, "GO"));
    // Window (100, 150) -> view (50, 25), inside btn.
    let actions = taps(&mut bridge, &mut tree, 100.0, 150.0, 500);
    assert_eq!(
        actions,
        vec![
            InputAction::Press {
                view: "btn".to_string(),
                x: 50,
                y: 25
            },
            InputAction::Click {
                view: "btn".to_string(),
                x: 50,
                y: 25
            },
        ]
    );
    assert_eq!(tree.get_view("btn").unwrap().clicks, 1);
}

#[test]
fn tap_outside_views_emits_nothing_and_no_click() {
    let (mut tree, mut bridge) = scene();
    let actions = taps(&mut bridge, &mut tree, 400.0, 400.0, 100);
    assert!(actions.is_empty());
    assert_eq!(tree.get_view("bg").unwrap().clicks, 0);
}

#[test]
fn drag_past_slop_cancels_click_and_emits_drag_events() {
    let (mut tree, mut bridge) = scene();
    let mut actions = bridge.handle_touch(&mut tree, TouchEvent::new(TouchPhase::Down, 60.0, 90.0, 0));
    actions.extend(bridge.handle_touch(&mut tree, TouchEvent::new(TouchPhase::Move, 64.0, 90.0, 10)));
    assert_eq!(actions.len(), 1, "within slop: no drag yet");
    actions.extend(bridge.handle_touch(&mut tree, TouchEvent::new(TouchPhase::Move, 80.0, 90.0, 20)));
    actions.extend(bridge.handle_touch(&mut tree, TouchEvent::new(TouchPhase::Up, 80.0, 90.0, 30)));
    assert_eq!(
        actions,
        vec![
            InputAction::Press {
                view: "btn_ok".to_string(),
                x: 60,
                y: 90
            },
            InputAction::Drag {
                view: Some("btn_ok".to_string()),
                x: 80,
                y: 90,
                dx: 16.0,
                dy: 0.0
            },
            InputAction::DragEnd {
                view: Some("btn_ok".to_string()),
                x: 80,
                y: 90
            },
        ]
    );
    assert_eq!(tree.get_view("btn_ok").unwrap().clicks, 0);
}

#[test]
fn movement_within_slop_still_clicks() {
    let (mut tree, mut bridge) = scene();
    bridge.handle_touch(&mut tree, TouchEvent::new(TouchPhase::Down, 60.0, 90.0, 0));
    let mut actions = bridge.handle_touch(&mut tree, TouchEvent::new(TouchPhase::Move, 64.0, 92.0, 10));
    assert!(actions.is_empty());
    actions = bridge.handle_touch(&mut tree, TouchEvent::new(TouchPhase::Up, 64.0, 92.0, 20));
    assert_eq!(
        actions,
        vec![InputAction::Click {
            view: "btn_ok".to_string(),
            x: 64,
            y: 92
        }]
    );
    assert_eq!(tree.get_view("btn_ok").unwrap().clicks, 1);
}

#[test]
fn release_outside_pressed_view_does_not_click() {
    let (mut tree, mut bridge) = scene();
    // Press near the right edge of btn_ok (ends at x=160), then release on
    // btn_cancel: a different view, so no click is dispatched.
    let mut actions = bridge.handle_touch(&mut tree, TouchEvent::new(TouchPhase::Down, 158.0, 90.0, 0));
    assert!(matches!(actions.pop(), Some(InputAction::Press { view, .. }) if view == "btn_ok"));
    let actions = bridge.handle_touch(&mut tree, TouchEvent::new(TouchPhase::Up, 181.0, 90.0, 30));
    assert!(actions.is_empty(), "up on a different view must not click: {actions:?}");
    assert_eq!(tree.get_view("btn_ok").unwrap().clicks, 0);
    assert_eq!(tree.get_view("btn_cancel").unwrap().clicks, 0);
}

#[test]
fn long_press_fires_via_tick_while_held_and_suppresses_click() {
    let (mut tree, mut bridge) = scene();
    let actions = bridge.handle_touch(&mut tree, TouchEvent::new(TouchPhase::Down, 60.0, 90.0, 1_000));
    assert_eq!(actions.len(), 1);
    assert!(bridge.tick(1_200).is_empty());
    let actions = bridge.tick(1_500);
    assert_eq!(
        actions,
        vec![InputAction::LongPress {
            view: "btn_ok".to_string(),
            x: 60,
            y: 90
        }]
    );
    assert!(bridge.tick(1_600).is_empty(), "long press fires once");
    let actions = bridge.handle_touch(&mut tree, TouchEvent::new(TouchPhase::Up, 60.0, 90.0, 1_700));
    assert!(actions.is_empty(), "no click after long press: {actions:?}");
    assert_eq!(tree.get_view("btn_ok").unwrap().clicks, 0);
}

#[test]
fn long_press_fires_on_late_release_without_tick() {
    let (mut tree, mut bridge) = scene();
    bridge.handle_touch(&mut tree, TouchEvent::new(TouchPhase::Down, 60.0, 90.0, 2_000));
    let actions = bridge.handle_touch(&mut tree, TouchEvent::new(TouchPhase::Up, 60.0, 90.0, 2_700));
    assert_eq!(
        actions,
        vec![InputAction::LongPress {
            view: "btn_ok".to_string(),
            x: 60,
            y: 90
        }]
    );
    assert_eq!(tree.get_view("btn_ok").unwrap().clicks, 0);
}

#[test]
fn dragging_prevents_long_press() {
    let (mut tree, mut bridge) = scene();
    bridge.handle_touch(&mut tree, TouchEvent::new(TouchPhase::Down, 60.0, 90.0, 0));
    bridge.handle_touch(&mut tree, TouchEvent::new(TouchPhase::Move, 100.0, 90.0, 50));
    assert!(bridge.tick(2_000).is_empty());
    let actions = bridge.handle_touch(&mut tree, TouchEvent::new(TouchPhase::Up, 100.0, 90.0, 2_100));
    assert!(matches!(actions.last(), Some(InputAction::DragEnd { .. })));
}

#[test]
fn double_click_within_window_emits_double_click() {
    let (mut tree, mut bridge) = scene();
    let a1 = taps(&mut bridge, &mut tree, 60.0, 90.0, 1_000);
    assert_eq!(
        a1,
        vec![
            InputAction::Press {
                view: "btn_ok".to_string(),
                x: 60,
                y: 90
            },
            InputAction::Click {
                view: "btn_ok".to_string(),
                x: 60,
                y: 90
            },
        ]
    );
    let a2 = taps(&mut bridge, &mut tree, 62.0, 91.0, 1_200);
    assert_eq!(
        a2,
        vec![
            InputAction::Press {
                view: "btn_ok".to_string(),
                x: 62,
                y: 91
            },
            InputAction::Click {
                view: "btn_ok".to_string(),
                x: 62,
                y: 91
            },
            InputAction::DoubleClick {
                view: "btn_ok".to_string(),
                x: 62,
                y: 91
            },
        ]
    );
    assert_eq!(tree.get_view("btn_ok").unwrap().clicks, 2);
    // A third tap starts a fresh click sequence.
    let a3 = taps(&mut bridge, &mut tree, 60.0, 90.0, 1_350);
    assert!(!a3.iter().any(|a| matches!(a, InputAction::DoubleClick { .. })));
}

#[test]
fn slow_second_click_is_not_a_double_click() {
    let (mut tree, mut bridge) = scene();
    taps(&mut bridge, &mut tree, 60.0, 90.0, 1_000);
    let a2 = taps(&mut bridge, &mut tree, 60.0, 90.0, 1_400);
    assert!(!a2.iter().any(|a| matches!(a, InputAction::DoubleClick { .. })));
}

#[test]
fn clicks_on_different_views_never_double() {
    let (mut tree, mut bridge) = scene();
    taps(&mut bridge, &mut tree, 60.0, 90.0, 1_000);
    let a2 = taps(&mut bridge, &mut tree, 200.0, 90.0, 1_050);
    assert!(a2
        .iter()
        .any(|a| matches!(a, InputAction::Click { view, .. } if view == "btn_cancel")));
    assert!(!a2.iter().any(|a| matches!(a, InputAction::DoubleClick { .. })));
}

#[test]
fn cancel_clears_pointer_without_click() {
    let (mut tree, mut bridge) = scene();
    bridge.handle_touch(&mut tree, TouchEvent::new(TouchPhase::Down, 60.0, 90.0, 0));
    let actions = bridge.handle_touch(&mut tree, TouchEvent::new(TouchPhase::Cancel, 60.0, 90.0, 10));
    assert!(actions.is_empty());
    let actions = bridge.handle_touch(&mut tree, TouchEvent::new(TouchPhase::Up, 60.0, 90.0, 20));
    assert!(actions.is_empty());
    assert_eq!(tree.get_view("btn_ok").unwrap().clicks, 0);
}

#[test]
fn secondary_pointer_events_are_ignored_while_primary_is_down() {
    let (mut tree, mut bridge) = scene();
    let down = TouchEvent::new(TouchPhase::Down, 60.0, 90.0, 0).with_pointer_id(1);
    bridge.handle_touch(&mut tree, down);
    let other_move = TouchEvent::new(TouchPhase::Move, 10.0, 10.0, 10).with_pointer_id(2);
    assert!(bridge.handle_touch(&mut tree, other_move).is_empty());
    let other_up = TouchEvent::new(TouchPhase::Up, 60.0, 90.0, 20).with_pointer_id(2);
    assert!(bridge.handle_touch(&mut tree, other_up).is_empty());
    let up = TouchEvent::new(TouchPhase::Up, 60.0, 90.0, 30).with_pointer_id(1);
    let actions = bridge.handle_touch(&mut tree, up);
    assert!(actions
        .iter()
        .any(|a| matches!(a, InputAction::Click { view, .. } if view == "btn_ok")));
    assert_eq!(tree.get_view("btn_ok").unwrap().clicks, 1);
}

// ---------------------------------------------------------------------------
// Scroll
// ---------------------------------------------------------------------------

#[test]
fn scroll_accumulates_and_clamps_to_content() {
    let (mut tree, mut bridge) = scene();
    let _ = &mut tree;
    let a = bridge.handle_scroll(ScrollEvent::new(10.0, 200.0, 0.0, 100.0));
    assert_eq!(
        a,
        vec![InputAction::Scroll {
            view: Some("panel".to_string()),
            x: 10,
            y: 200,
            dx: 0.0,
            dy: 100.0,
            offset_x: 0.0,
            offset_y: 100.0,
        }]
    );
    assert_eq!(bridge.scroll_offset("panel"), (0.0, 100.0));

    // Negative delta scrolls back up.
    let a = bridge.handle_scroll(ScrollEvent::new(10.0, 200.0, 0.0, -40.0));
    assert_eq!(
        a,
        vec![InputAction::Scroll {
            view: Some("panel".to_string()),
            x: 10,
            y: 200,
            dx: 0.0,
            dy: -40.0,
            offset_x: 0.0,
            offset_y: 60.0,
        }]
    );

    // Overscroll clamps to [0, content - view]: max_y = 800 - 50 = 750.
    let a = bridge.handle_scroll(ScrollEvent::new(10.0, 200.0, 30.0, 5_000.0));
    assert_eq!(
        a,
        vec![InputAction::Scroll {
            view: Some("panel".to_string()),
            x: 10,
            y: 200,
            dx: 0.0,
            dy: 690.0,
            offset_x: 0.0,
            offset_y: 750.0,
        }]
    );
    let a = bridge.handle_scroll(ScrollEvent::new(10.0, 200.0, 0.0, -5_000.0));
    assert_eq!(
        a,
        vec![InputAction::Scroll {
            view: Some("panel".to_string()),
            x: 10,
            y: 200,
            dx: 0.0,
            dy: -750.0,
            offset_x: 0.0,
            offset_y: 0.0,
        }]
    );
    // Horizontal content fits the view width exactly: dx is clamped away.
    let a = bridge.handle_scroll(ScrollEvent::new(10.0, 200.0, 25.0, 0.0));
    assert_eq!(
        a,
        vec![InputAction::Scroll {
            view: Some("panel".to_string()),
            x: 10,
            y: 200,
            dx: 0.0,
            dy: 0.0,
            offset_x: 0.0,
            offset_y: 0.0,
        }]
    );
}

#[test]
fn scroll_on_non_scrollable_view_reports_target_without_moving() {
    let (mut tree, mut bridge) = scene();
    let _ = &mut tree;
    let a = bridge.handle_scroll(ScrollEvent::new(60.0, 90.0, 0.0, 50.0));
    assert_eq!(
        a,
        vec![InputAction::Scroll {
            view: Some("btn_ok".to_string()),
            x: 60,
            y: 90,
            dx: 0.0,
            dy: 0.0,
            offset_x: 0.0,
            offset_y: 0.0,
        }]
    );
    assert_eq!(bridge.scroll_offset("btn_ok"), (0.0, 0.0));
    assert!(bridge
        .handle_scroll(ScrollEvent::new(400.0, 400.0, 0.0, 50.0))
        .is_empty());
}

// ---------------------------------------------------------------------------
// Keyboard, focus and text editing
// ---------------------------------------------------------------------------

#[test]
fn click_focuses_edittext_and_traversal_cycles_focusables() {
    let (mut tree, mut bridge) = scene();
    assert_eq!(bridge.focused(), None);

    let actions = taps(&mut bridge, &mut tree, 100.0, 150.0, 100);
    assert_eq!(
        actions,
        vec![
            InputAction::Press {
                view: "entry".to_string(),
                x: 100,
                y: 150
            },
            InputAction::FocusChanged {
                from: None,
                to: Some("entry".to_string())
            },
            InputAction::Click {
                view: "entry".to_string(),
                x: 100,
                y: 150
            },
        ]
    );
    assert_eq!(bridge.focused(), Some("entry"));

    // Tab cycles btn_ok -> btn_cancel -> entry -> btn_ok (title/bg are not
    // focusable, panel is a container).
    let mut order = Vec::new();
    for _ in 0..4 {
        let a = bridge.handle_key(&mut tree, KeyInput::Tab);
        assert_eq!(a.len(), 1);
        if let InputAction::FocusChanged { to, .. } = &a[0] {
            order.push(to.clone().unwrap());
        } else {
            panic!("expected FocusChanged, got {a:?}");
        }
    }
    assert_eq!(order, vec!["btn_ok", "btn_cancel", "entry", "btn_ok"]);

    // Shift+Tab goes backwards and wraps.
    let a = bridge.handle_key(&mut tree, KeyInput::ShiftTab);
    assert_eq!(
        a,
        vec![InputAction::FocusChanged {
            from: Some("btn_ok".to_string()),
            to: Some("entry".to_string())
        }]
    );

    // Clicking a non-editable view clears focus.
    let actions = taps(&mut bridge, &mut tree, 60.0, 90.0, 500);
    assert_eq!(
        actions[0],
        InputAction::Press {
            view: "btn_ok".to_string(),
            x: 60,
            y: 90
        }
    );
    assert_eq!(
        actions[1],
        InputAction::FocusChanged {
            from: Some("entry".to_string()),
            to: None
        }
    );
    assert_eq!(bridge.focused(), None);
}

#[test]
fn arrow_keys_move_focus_spatially() {
    let (mut tree, mut bridge) = scene();
    assert!(bridge
        .request_focus("btn_ok")
        .iter()
        .any(|a| matches!(a, InputAction::FocusChanged { .. })));
    let a = bridge.handle_key(&mut tree, KeyInput::Right);
    assert_eq!(
        a,
        vec![InputAction::FocusChanged {
            from: Some("btn_ok".to_string()),
            to: Some("btn_cancel".to_string())
        }]
    );
    let a = bridge.handle_key(&mut tree, KeyInput::Left);
    assert_eq!(
        a,
        vec![InputAction::FocusChanged {
            from: Some("btn_cancel".to_string()),
            to: Some("btn_ok".to_string())
        }]
    );
    // Down from a button row lands on the EditText below.
    let a = bridge.handle_key(&mut tree, KeyInput::Down);
    assert_eq!(
        a,
        vec![InputAction::FocusChanged {
            from: Some("btn_ok".to_string()),
            to: Some("entry".to_string())
        }]
    );
    // No focusable below the EditText.
    assert!(bridge.handle_key(&mut tree, KeyInput::Down).is_empty());
}

#[test]
fn focus_request_rejects_unknown_or_unfocusable_views() {
    let (_tree, mut bridge) = scene();
    assert!(bridge.request_focus("nope").is_empty());
    assert!(bridge.request_focus("title").is_empty());
    assert_eq!(bridge.focused(), None);
    // Non-button kinds can opt in.
    bridge.set_focusable("title", true);
    let a = bridge.request_focus("title");
    assert_eq!(
        a,
        vec![InputAction::FocusChanged {
            from: None,
            to: Some("title".to_string())
        }]
    );
}

#[test]
fn typing_edits_focused_edittext_with_cursor_and_backspace() {
    let (mut tree, mut bridge) = scene();
    bridge.request_focus("entry");

    let a = bridge.handle_key(&mut tree, KeyInput::Text("hello".to_string()));
    assert_eq!(
        a,
        vec![InputAction::TextChanged {
            view: "entry".to_string(),
            text: "hello".to_string()
        }]
    );
    assert_eq!(bridge.text("entry"), Some("hello"));
    assert_eq!(bridge.cursor("entry"), 5);

    // Cursor navigation: left twice -> between 'l' and 'l'.
    assert!(bridge.handle_key(&mut tree, KeyInput::Left).is_empty());
    assert!(bridge.handle_key(&mut tree, KeyInput::Left).is_empty());
    assert_eq!(bridge.cursor("entry"), 3);
    bridge.handle_key(&mut tree, KeyInput::Text("X".to_string()));
    assert_eq!(bridge.text("entry"), Some("helXlo"));

    // Home / End + insert.
    bridge.handle_key(&mut tree, KeyInput::Home);
    bridge.handle_key(&mut tree, KeyInput::Text("A".to_string()));
    assert_eq!(bridge.text("entry"), Some("AhelXlo"));
    bridge.handle_key(&mut tree, KeyInput::End);
    assert_eq!(bridge.cursor("entry"), 7);

    // Backspace removes the character before the cursor.
    let a = bridge.handle_key(&mut tree, KeyInput::Backspace);
    assert_eq!(
        a,
        vec![InputAction::TextChanged {
            view: "entry".to_string(),
            text: "AhelXl".to_string()
        }]
    );

    // Home + Delete removes the character at the cursor.
    bridge.handle_key(&mut tree, KeyInput::Home);
    let a = bridge.handle_key(&mut tree, KeyInput::Delete);
    assert_eq!(
        a,
        vec![InputAction::TextChanged {
            view: "entry".to_string(),
            text: "helXl".to_string()
        }]
    );
    assert_eq!(bridge.cursor("entry"), 0);
    // Delete at end of text is a no-op.
    bridge.handle_key(&mut tree, KeyInput::End);
    assert!(bridge.handle_key(&mut tree, KeyInput::Delete).is_empty());
}

#[test]
fn backspace_on_empty_edittext_acts_as_back() {
    let (mut tree, mut bridge) = scene();
    bridge.request_focus("entry");
    let a = bridge.handle_key(&mut tree, KeyInput::Backspace);
    assert_eq!(a, vec![InputAction::Back]);
    assert_eq!(bridge.focused(), Some("entry"), "focus survives empty backspace");
}

#[test]
fn enter_submits_focused_edittext_and_activates_focused_button() {
    let (mut tree, mut bridge) = scene();
    bridge.request_focus("entry");
    bridge.handle_key(&mut tree, KeyInput::Text("ok".to_string()));
    let a = bridge.handle_key(&mut tree, KeyInput::Enter);
    assert_eq!(
        a,
        vec![InputAction::Submit {
            view: "entry".to_string(),
            text: "ok".to_string()
        }]
    );
    assert_eq!(tree.get_view("entry").unwrap().clicks, 0);

    bridge.request_focus("btn_ok");
    let a = bridge.handle_key(&mut tree, KeyInput::Enter);
    assert_eq!(
        a,
        vec![InputAction::Click {
            view: "btn_ok".to_string(),
            x: 100,
            y: 100
        }]
    );
    assert_eq!(tree.get_view("btn_ok").unwrap().clicks, 1);

    // With nothing focused, Enter is passed to the app.
    bridge.clear_focus();
    let a = bridge.handle_key(&mut tree, KeyInput::Enter);
    assert_eq!(a, vec![InputAction::Enter { view: None }]);
}

#[test]
fn back_clears_focus_then_reaches_the_app() {
    let (mut tree, mut bridge) = scene();
    bridge.request_focus("entry");
    let a = bridge.handle_key(&mut tree, KeyInput::Back);
    assert_eq!(
        a,
        vec![InputAction::FocusChanged {
            from: Some("entry".to_string()),
            to: None
        }]
    );
    assert_eq!(bridge.focused(), None);
    let a = bridge.handle_key(&mut tree, KeyInput::Back);
    assert_eq!(a, vec![InputAction::Back]);
}

#[test]
fn typing_without_focus_is_forwarded_as_text_input() {
    let (mut tree, mut bridge) = scene();
    let a = bridge.handle_key(&mut tree, KeyInput::Text("hi".to_string()));
    assert_eq!(
        a,
        vec![InputAction::TextInput {
            view: None,
            text: "hi".to_string()
        }]
    );
    bridge.request_focus("btn_ok");
    let a = bridge.handle_key(&mut tree, KeyInput::Text("z".to_string()));
    assert_eq!(
        a,
        vec![InputAction::TextInput {
            view: Some("btn_ok".to_string()),
            text: "z".to_string()
        }]
    );
}

#[test]
fn edittext_handles_utf8_on_char_boundaries() {
    let (mut tree, mut bridge) = scene();
    bridge.request_focus("entry");
    bridge.handle_key(&mut tree, KeyInput::Text("é漢a".to_string()));
    assert_eq!(bridge.text("entry"), Some("é漢a"));
    assert_eq!(bridge.cursor("entry"), 3);
    bridge.handle_key(&mut tree, KeyInput::Left);
    bridge.handle_key(&mut tree, KeyInput::Backspace);
    assert_eq!(bridge.text("entry"), Some("éa"));
    bridge.handle_key(&mut tree, KeyInput::Text("😀".to_string()));
    assert_eq!(bridge.text("entry"), Some("é😀a"));
    assert_eq!(bridge.cursor("entry"), 2);
}

#[test]
fn set_text_prefills_edit_buffer_for_display() {
    let (_tree, mut bridge) = scene();
    bridge.set_text("entry", "user@example");
    assert_eq!(bridge.text("entry"), Some("user@example"));
    assert_eq!(bridge.cursor("entry"), 12);
    // Untouched views still report their registered text.
    assert_eq!(bridge.text("title"), Some("MINIDEX"));
}

// ---------------------------------------------------------------------------
// Accessibility
// ---------------------------------------------------------------------------

#[test]
fn accessibility_labels_roles_and_state() {
    let (mut tree, mut bridge) = scene();

    // Defaults: registered text, else view id.
    assert_eq!(bridge.accessibility_label("title").as_deref(), Some("MINIDEX"));
    assert_eq!(bridge.accessibility_label("bg").as_deref(), Some("bg"));
    assert_eq!(bridge.accessibility_label("missing"), None);

    bridge.set_label("btn_ok", "Confirm purchase");
    assert_eq!(
        bridge.accessibility_label("btn_ok").as_deref(),
        Some("Confirm purchase")
    );
    bridge.clear_label("btn_ok");
    assert_eq!(bridge.accessibility_label("btn_ok").as_deref(), Some("OK"));

    let node = bridge.accessibility_node("btn_ok").unwrap();
    assert_eq!(node.id, "btn_ok");
    assert_eq!(node.role, "button");
    assert_eq!(node.label, "OK");
    assert_eq!(
        node.bounds,
        Rect {
            x: 40,
            y: 80,
            w: 120,
            h: 40
        }
    );
    assert!(node.focusable);
    assert!(node.clickable);
    assert!(!node.editable);
    assert!(!node.focused);
    assert_eq!(node.value.as_deref(), Some("OK"));

    let bg = bridge.accessibility_node("bg").unwrap();
    assert_eq!(bg.role, "panel");
    assert!(!bg.focusable);
    assert!(!bg.clickable);
    assert_eq!(bg.value, None);

    // State tracks focus and live text.
    bridge.request_focus("entry");
    bridge.handle_key(&mut tree, KeyInput::Text("abc".to_string()));
    let entry = bridge.accessibility_node("entry").unwrap();
    assert_eq!(entry.role, "text_field");
    assert!(entry.focused);
    assert!(entry.editable);
    assert_eq!(entry.value.as_deref(), Some("abc"));
    assert_eq!(entry.label, "abc", "live text becomes the label when empty");

    let nodes = bridge.accessibility_nodes();
    assert_eq!(nodes.len(), 6);
    assert_eq!(
        nodes.iter().filter(|n| n.focused).map(|n| n.id.as_str()).collect::<Vec<_>>(),
        vec!["entry"]
    );
    assert_eq!(
        nodes.iter().map(|n| n.role).collect::<Vec<_>>(),
        vec!["panel", "text", "button", "button", "text_field", "panel"]
    );
}

#[test]
fn accessibility_label_prefers_content_description() {
    let (mut tree, mut bridge) = scene();
    bridge.request_focus("entry");
    bridge.handle_key(&mut tree, KeyInput::Text("typed".to_string()));
    bridge.set_label("entry", "Username");
    assert_eq!(bridge.accessibility_label("entry").as_deref(), Some("Username"));
    bridge.set_label("entry", "");
    assert_eq!(bridge.accessibility_label("entry").as_deref(), Some("typed"));
}
