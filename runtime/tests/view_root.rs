// SPDX-License-Identifier: GPL-3.0-or-later
//! Integration tests for the ViewRoot/DecorView rendering pipeline over a
//! synthetic view tree built from the framework stubs.

use minidex_runtime::android::STUB_DEX;
use minidex_runtime::dex::Dex;
use minidex_runtime::input::{
    GestureKind, MotionEvent, TouchConfig, TouchDispatcher,
};
use minidex_runtime::ui_skia::Color;
use minidex_runtime::view_root::{
    set_view_background_color, DecorView, ViewRootImpl, WindowTransform, ANDROID_CONTENT_ID,
};
use minidex_runtime::vm::{Value, Vm};
use std::rc::Rc;

const LINEAR: &str = "Landroid/widget/LinearLayout;";
const VIEWGROUP: &str = "Landroid/view/ViewGroup;";
const TEXT: &str = "Landroid/widget/TextView;";
const BUTTON: &str = "Landroid/widget/Button;";
const LP_CLASS: &str = "Landroid/view/ViewGroup$LayoutParams;";
const COLOR_DRAWABLE: &str = "Landroid/graphics/drawable/ColorDrawable;";

fn new_vm() -> Vm<'static> {
    let out: &'static mut Vec<u8> = Box::leak(Box::new(Vec::new()));
    let dexes = Dex::parse_container(STUB_DEX).expect("parse stub dex");
    Vm::new(dexes, out)
}

fn call(vm: &mut Vm, cls: &str, name: &str, proto: &str, args: &[Value]) -> Value {
    vm.call_method(cls, name, proto, args)
        .unwrap_or_else(|e| panic!("{cls}->{name}{proto} failed: {e}"))
        .unwrap_or(Value::Null)
}

fn new_widget(vm: &mut Vm, class: &str) -> Value {
    let view = vm.new_object(class).expect("new view object");
    call(
        vm,
        class,
        "<init>",
        "(Landroid/content/Context;)V",
        &[view.clone(), Value::Null],
    );
    view
}

fn set_id(vm: &mut Vm, view: &Value, id: i32) {
    call(
        vm,
        "Landroid/view/View;",
        "setId",
        "(I)V",
        &[view.clone(), Value::Int(id)],
    );
}

fn get_id(vm: &mut Vm, view: &Value) -> i32 {
    match call(
        vm,
        "Landroid/view/View;",
        "getId",
        "()I",
        &[view.clone()],
    ) {
        Value::Int(id) => id,
        other => panic!("getId returned {other:?}"),
    }
}

fn set_visibility(vm: &mut Vm, view: &Value, visibility: i32) {
    call(
        vm,
        "Landroid/view/View;",
        "setVisibility",
        "(I)V",
        &[view.clone(), Value::Int(visibility)],
    );
}

fn add_child(
    vm: &mut Vm,
    parent: &Value,
    child: &Value,
    width: i32,
    height: i32,
) {
    let lp = vm.new_object(LP_CLASS).expect("new lp");
    call(
        vm,
        LP_CLASS,
        "<init>",
        "(II)V",
        &[lp.clone(), Value::Int(width), Value::Int(height)],
    );
    call(
        vm,
        "Landroid/view/View;",
        "setLayoutParams",
        "(Landroid/view/ViewGroup$LayoutParams;)V",
        &[child.clone(), lp],
    );
    call(
        vm,
        VIEWGROUP,
        "addView",
        "(Landroid/view/View;)V",
        &[parent.clone(), child.clone()],
    );
}

fn vertical_linear(vm: &mut Vm) -> Value {
    let view = new_widget(vm, LINEAR);
    call(
        vm,
        LINEAR,
        "setOrientation",
        "(I)V",
        &[view.clone(), Value::Int(1)],
    );
    view
}

fn text_with(vm: &mut Vm, text: &str) -> Value {
    let view = new_widget(vm, TEXT);
    let string = vm.new_string(text);
    call(
        vm,
        TEXT,
        "setText",
        "(Ljava/lang/CharSequence;)V",
        &[view.clone(), string],
    );
    view
}

fn int_of(value: Value) -> i32 {
    match value {
        Value::Int(i) => i,
        other => panic!("expected int, got {other:?}"),
    }
}

fn same_value(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => Rc::ptr_eq(x, y),
        _ => false,
    }
}

fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::rgb(r, g, b)
}

#[test]
fn decor_content_container_exposes_android_content_id() {
    let mut vm = new_vm();
    let content = vertical_linear(&mut vm);
    set_id(&mut vm, &content, 42);

    let mut root = ViewRootImpl::new(200, 120);
    let decor = root.attach_content(&mut vm, content.clone()).unwrap();

    assert_eq!(ANDROID_CONTENT_ID, 0x0102_0002);
    assert_eq!(ANDROID_CONTENT_ID, DecorView::CONTENT_ID);
    assert!(root.is_attached());
    assert!(root.layout_requested());
    assert!(root.invalidate_requested());
    assert!(same_value(root.decor_view().unwrap(), &decor));

    let container = root.content_container().cloned().unwrap();
    assert_eq!(get_id(&mut vm, &container), ANDROID_CONTENT_ID);

    let found = call(
        &mut vm,
        VIEWGROUP,
        "findViewById",
        "(I)Landroid/view/View;",
        &[decor.clone(), Value::Int(ANDROID_CONTENT_ID)],
    );
    assert!(same_value(&found, &container), "decor findViewById(content)");

    let count = call(
        &mut vm,
        VIEWGROUP,
        "getChildCount",
        "()I",
        &[container.clone()],
    );
    assert_eq!(int_of(count), 1);
    let child = call(
        &mut vm,
        VIEWGROUP,
        "getChildAt",
        "(I)Landroid/view/View;",
        &[container, Value::Int(0)],
    );
    assert_eq!(get_id(&mut vm, &child), 42);
}

#[test]
fn measure_layout_and_draw_produces_rgba_and_png() {
    let mut vm = new_vm();
    let content = vertical_linear(&mut vm);
    set_id(&mut vm, &content, 100);

    let first = text_with(&mut vm, "Hi");
    set_id(&mut vm, &first, 11);
    set_view_background_color(&first, 0xFFFF_0000u32 as i32);
    add_child(&mut vm, &content, &first, 100, 30);

    let second = new_widget(&mut vm, BUTTON);
    set_id(&mut vm, &second, 12);
    set_view_background_color(&second, 0xFF00_00FFu32 as i32);
    add_child(&mut vm, &content, &second, 100, 30);

    let mut root = ViewRootImpl::new(100, 70);
    root.set_window_background(Some(Color::WHITE));
    root.attach_content(&mut vm, content).unwrap();

    root.traverse(&mut vm).unwrap();
    assert!(!root.layout_requested());
    assert!(root.invalidate_requested());
    let layout = root.last_layout().expect("layout result");
    let n1 = layout.nodes.iter().find(|n| n.id == 11).unwrap();
    assert_eq!((n1.left, n1.top, n1.width, n1.height), (0, 0, 100, 30));
    let n2 = layout.nodes.iter().find(|n| n.id == 12).unwrap();
    assert_eq!((n2.left, n2.top, n2.width, n2.height), (0, 30, 100, 30));

    let canvas = root.draw(&mut vm).unwrap();
    assert_eq!(canvas.width(), 100);
    assert_eq!(canvas.height(), 70);
    assert!(!root.invalidate_requested());
    assert_eq!(canvas.pixel(50, 10), rgb(255, 0, 0));
    assert_eq!(canvas.pixel(50, 40), rgb(0, 0, 255));
    assert_eq!(canvas.pixel(50, 65), Color::WHITE);

    // The TextView's bitmap text was painted over the red background.
    let mut text_pixels = 0usize;
    for y in 0..30 {
        for x in 0..100 {
            let p = canvas.pixel(x, y);
            if p.r < 120 && p.g < 120 && p.b < 120 {
                text_pixels += 1;
            }
        }
    }
    assert!(text_pixels > 0, "expected dark text pixels over red");

    let rgba = canvas.to_rgba();
    assert_eq!(rgba.len(), 100 * 70 * 4);
    let red_off = (10 * 100 + 50) * 4;
    assert_eq!(&rgba[red_off..red_off + 4], &[255, 0, 0, 255]);
    let png = root.render_png(&mut vm).unwrap();
    assert!(png.starts_with(&[0x89, b'P', b'N', b'G']), "PNG signature");
}

#[test]
fn request_layout_and_invalidate_flags_drive_traversal() {
    let mut vm = new_vm();
    let content = vertical_linear(&mut vm);
    let mut root = ViewRootImpl::new(50, 50);
    root.attach_content(&mut vm, content).unwrap();
    assert!(root.layout_requested() && root.invalidate_requested());

    root.traverse(&mut vm).unwrap();
    assert!(!root.layout_requested());
    assert!(root.invalidate_requested());
    assert_eq!(root.layout_count(), 1);

    let _ = root.draw(&mut vm).unwrap();
    assert!(!root.layout_requested());
    assert!(!root.invalidate_requested());
    assert_eq!(root.draw_count(), 1);
    assert_eq!(root.layout_count(), 1);

    root.invalidate();
    assert!(!root.layout_requested());
    assert!(root.invalidate_requested());
    root.traverse(&mut vm).unwrap();
    assert_eq!(root.layout_count(), 1);

    root.request_layout();
    assert!(root.layout_requested());
    assert!(root.invalidate_requested());
    root.traverse(&mut vm).unwrap();
    assert_eq!(root.layout_count(), 2);
    assert!(!root.layout_requested());
    assert!(root.invalidate_requested());
    let _ = root.draw(&mut vm).unwrap();
    assert!(!root.invalidate_requested());

    root.set_size(60, 50);
    assert!(root.layout_requested() && root.invalidate_requested());
    let _ = root.draw(&mut vm).unwrap();
    assert_eq!(root.layout_count(), 3);

    root.set_transform(WindowTransform::uniform(2.0).with_offset(10.0, 5.0));
    assert!(!root.layout_requested());
    assert!(root.invalidate_requested());
    let canvas = root.draw(&mut vm).unwrap();
    assert_eq!(canvas.width(), 120);
    assert_eq!(canvas.height(), 100);
    assert_eq!(root.layout_count(), 3);
}

#[test]
fn scroll_offsets_draw_and_hit_testing_into_touch_dispatcher() {
    let mut vm = new_vm();
    let content = vertical_linear(&mut vm);
    set_id(&mut vm, &content, 42);

    let first = text_with(&mut vm, "top");
    set_id(&mut vm, &first, 11);
    set_view_background_color(&first, 0xFFFF_0000u32 as i32);
    add_child(&mut vm, &content, &first, 100, 30);

    let second = new_widget(&mut vm, BUTTON);
    set_id(&mut vm, &second, 12);
    set_view_background_color(&second, 0xFF00_00FFu32 as i32);
    add_child(&mut vm, &content, &second, 100, 30);

    let mut root = ViewRootImpl::new(100, 60);
    root.set_window_background(Some(rgb(255, 255, 0)));
    root.attach_content(&mut vm, content.clone()).unwrap();

    call(
        &mut vm,
        LINEAR,
        "scrollTo",
        "(II)V",
        &[content.clone(), Value::Int(0), Value::Int(20)],
    );

    let canvas = root.draw(&mut vm).unwrap();
    assert_eq!(canvas.pixel(50, 5), rgb(255, 0, 0));
    assert_eq!(canvas.pixel(50, 15), rgb(0, 0, 255));
    assert_eq!(canvas.pixel(50, 45), rgb(255, 255, 0));

    assert_eq!(root.hit_test(&mut vm, 50.0, 5.0).unwrap().unwrap().target, 11);
    assert_eq!(
        root.hit_test(&mut vm, 50.0, 15.0).unwrap().unwrap().target,
        12
    );
    assert_eq!(
        root.hit_test(&mut vm, 50.0, 45.0).unwrap().unwrap().target,
        42
    );

    let mut dispatcher = TouchDispatcher::new(TouchConfig::default());
    let down = MotionEvent::down(0, 50.0, 15.0, 100);
    let down_result = root
        .dispatch_touch(&mut vm, &mut dispatcher, down)
        .unwrap();
    assert_eq!(down_result.target, Some(12));
    let up = MotionEvent::up(0, 50.0, 15.0, 120);
    let up_result = root.dispatch_touch(&mut vm, &mut dispatcher, up).unwrap();
    assert_eq!(up_result.target, Some(12));
    assert!(up_result
        .gestures
        .iter()
        .any(|g| matches!(g.kind, GestureKind::Tap { .. }) && g.target == Some(12)));
}

#[test]
fn visibility_skips_draw_and_hit_testing_but_keeps_layout_space() {
    let mut vm = new_vm();
    let content = vertical_linear(&mut vm);
    set_id(&mut vm, &content, 42);

    let a = new_widget(&mut vm, BUTTON);
    set_id(&mut vm, &a, 11);
    set_view_background_color(&a, 0xFFFF_0000u32 as i32);
    add_child(&mut vm, &content, &a, 100, 20);

    let b = new_widget(&mut vm, BUTTON);
    set_id(&mut vm, &b, 12);
    set_view_background_color(&b, 0xFF00_00FFu32 as i32);
    set_visibility(&mut vm, &b, 4);
    add_child(&mut vm, &content, &b, 100, 20);

    let gone = new_widget(&mut vm, BUTTON);
    set_id(&mut vm, &gone, 14);
    set_view_background_color(&gone, 0xFFFF_00FFu32 as i32);
    set_visibility(&mut vm, &gone, 8);
    add_child(&mut vm, &content, &gone, 100, 20);

    let c = new_widget(&mut vm, BUTTON);
    set_id(&mut vm, &c, 13);
    set_view_background_color(&c, 0xFF00_FF00u32 as i32);
    add_child(&mut vm, &content, &c, 100, 20);

    let mut root = ViewRootImpl::new(100, 60);
    root.set_window_background(Some(Color::WHITE));
    root.attach_content(&mut vm, content).unwrap();

    let canvas = root.draw(&mut vm).unwrap();
    let layout = root.last_layout().unwrap();
    assert!(!layout.nodes.iter().any(|n| n.id == 14), "GONE excluded");
    let nb = layout.nodes.iter().find(|n| n.id == 12).unwrap();
    assert_eq!((nb.top, nb.height), (20, 20));
    let nc = layout.nodes.iter().find(|n| n.id == 13).unwrap();
    assert_eq!((nc.top, nc.height), (40, 20));

    assert_eq!(canvas.pixel(50, 10), rgb(255, 0, 0));
    assert_eq!(canvas.pixel(50, 30), Color::WHITE);
    assert_eq!(canvas.pixel(50, 50), rgb(0, 255, 0));

    assert_eq!(root.hit_test(&mut vm, 50.0, 10.0).unwrap().unwrap().target, 11);
    assert_eq!(root.hit_test(&mut vm, 50.0, 30.0).unwrap().unwrap().target, 42);
    assert_eq!(root.hit_test(&mut vm, 50.0, 50.0).unwrap().unwrap().target, 13);
}

#[test]
fn ancestor_clip_and_window_transform_apply_to_draw_and_input() {
    let mut vm = new_vm();
    let content_frame = new_widget(&mut vm, LINEAR);
    set_id(&mut vm, &content_frame, 1);
    let inner = new_widget(&mut vm, LINEAR);
    set_id(&mut vm, &inner, 3);
    add_child(&mut vm, &content_frame, &inner, 50, 50);

    let child = new_widget(&mut vm, BUTTON);
    set_id(&mut vm, &child, 2);
    set_view_background_color(&child, 0xFF00_00FFu32 as i32);
    add_child(&mut vm, &inner, &child, 200, 50);

    let mut root = ViewRootImpl::new(200, 50);
    root.set_window_background(Some(Color::WHITE));
    root.attach_content(&mut vm, content_frame).unwrap();

    let canvas = root.draw(&mut vm).unwrap();
    assert_eq!(canvas.pixel(40, 10), rgb(0, 0, 255));
    assert_eq!(canvas.pixel(60, 10), Color::WHITE);

    assert_eq!(root.hit_test(&mut vm, 40.0, 10.0).unwrap().unwrap().target, 2);
    assert_eq!(root.hit_test(&mut vm, 60.0, 10.0).unwrap().unwrap().target, 1);
    assert_eq!(root.hit_test(&mut vm, 150.0, 10.0).unwrap().unwrap().target, 1);

    let transform = WindowTransform::uniform(2.0).with_offset(10.0, 5.0);
    root.set_transform(transform);
    assert_eq!(root.transform(), transform);
    let canvas = root.draw(&mut vm).unwrap();
    assert_eq!((canvas.width(), canvas.height()), (400, 100));
    assert_eq!(canvas.pixel(20, 10), rgb(0, 0, 255));
    assert_eq!(canvas.pixel(5, 2), Color::WHITE);

    let hit = root.hit_test_window(&mut vm, 20.0, 10.0).unwrap().unwrap();
    assert_eq!(hit.target, 2);
    let outside = root.hit_test_window(&mut vm, 5.0, 2.0).unwrap();
    assert!(outside.is_none());
    let host = root.hit_test_window(&mut vm, 110.0, 10.0).unwrap().unwrap();
    assert_eq!(host.target, 1);

    let mut dispatcher = TouchDispatcher::new(TouchConfig::default());
    let down = MotionEvent::down(0, 20.0, 10.0, 10);
    let res = root.dispatch_touch(&mut vm, &mut dispatcher, down).unwrap();
    assert_eq!(res.target, Some(2));
}

#[test]
fn color_drawable_background_is_drawn() {
    let mut vm = new_vm();
    let content = new_widget(&mut vm, LINEAR);
    let drawable = vm.new_object(COLOR_DRAWABLE).unwrap();
    call(
        &mut vm,
        COLOR_DRAWABLE,
        "<init>",
        "(I)V",
        &[drawable.clone(), Value::Int(0xFF00_FF00u32 as i32)],
    );
    call(
        &mut vm,
        "Landroid/view/View;",
        "setBackground",
        "(Landroid/graphics/drawable/Drawable;)V",
        &[content.clone(), drawable],
    );

    let mut root = ViewRootImpl::new(30, 30);
    root.attach_content(&mut vm, content).unwrap();
    let canvas = root.draw(&mut vm).unwrap();
    assert_eq!(canvas.pixel(5, 5), rgb(0, 255, 0));
    assert_eq!(canvas.pixel(25, 25), rgb(0, 255, 0));
}

#[test]
fn set_content_view_replaces_child_and_detach_blocks_draw() {
    let mut vm = new_vm();
    let content_a = new_widget(&mut vm, LINEAR);
    set_id(&mut vm, &content_a, 5);
    set_view_background_color(&content_a, 0xFFFF_0000u32 as i32);

    let mut root = ViewRootImpl::new(50, 50);
    root.attach_content(&mut vm, content_a).unwrap();
    let canvas = root.draw(&mut vm).unwrap();
    assert_eq!(canvas.pixel(10, 10), rgb(255, 0, 0));
    assert_eq!(root.hit_test(&mut vm, 10.0, 10.0).unwrap().unwrap().target, 5);

    let content_b = new_widget(&mut vm, LINEAR);
    set_id(&mut vm, &content_b, 6);
    set_view_background_color(&content_b, 0xFF00_00FFu32 as i32);
    root.set_content_view(&mut vm, content_b).unwrap();
    assert!(root.layout_requested() && root.invalidate_requested());
    let canvas = root.draw(&mut vm).unwrap();
    assert_eq!(canvas.pixel(10, 10), rgb(0, 0, 255));
    assert_eq!(root.hit_test(&mut vm, 10.0, 10.0).unwrap().unwrap().target, 6);

    let container = root.content_container().cloned().unwrap();
    let count = call(
        &mut vm,
        VIEWGROUP,
        "getChildCount",
        "()I",
        &[container],
    );
    assert_eq!(int_of(count), 1);

    root.detach(&mut vm).unwrap();
    assert!(!root.is_attached());
    let err = match root.draw(&mut vm) {
        Ok(_) => panic!("detached draw should fail"),
        Err(e) => e,
    };
    assert!(err.contains("detached"), "{err}");
    assert!(root.last_layout().is_none());

    root.attach(&mut vm).unwrap();
    assert!(root.is_attached() && root.layout_requested());
    let canvas = root.draw(&mut vm).unwrap();
    assert_eq!(canvas.pixel(10, 10), rgb(0, 0, 255));
}
