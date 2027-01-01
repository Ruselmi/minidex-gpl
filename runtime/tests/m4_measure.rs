// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::android::{AppSession, STUB_DEX};
use minidex_runtime::dex::Dex;
use minidex_runtime::measure::{measure_nodes, measure_tree, LayoutResult, Rect};
use minidex_runtime::vm::{Object, Value, Vm};
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

const LINEAR: &str = "Landroid/widget/LinearLayout;";
const TEXT: &str = "Landroid/widget/TextView;";

fn new_vm() -> (Vm<'static>, Value) {
    let out: &'static mut Vec<u8> = Box::leak(Box::new(Vec::new()));
    let dexes = Dex::parse_container(STUB_DEX).expect("parse stub dex");
    let mut vm = Vm::new(dexes, out);
    let context = vm.new_object("Landroid/content/Context;").unwrap();
    (vm, context)
}

fn call(vm: &mut Vm, cls: &str, name: &str, proto: &str, args: &[Value]) -> Value {
    vm.call_method(cls, name, proto, args)
        .unwrap_or_else(|e| panic!("{cls}->{name}{proto} failed: {e}"))
        .unwrap_or(Value::Null)
}

fn jstr(s: &str) -> Value {
    Value::Object(Rc::new(RefCell::new(Object {
        class: "Ljava/lang/String;".into(),
        string: Some(s.into()),
        ..Default::default()
    })))
}

fn new_linear(vm: &mut Vm, context: &Value, horizontal: bool) -> Value {
    let v = vm.new_object(LINEAR).unwrap();
    call(
        vm,
        LINEAR,
        "<init>",
        "(Landroid/content/Context;)V",
        &[v.clone(), context.clone()],
    );
    call(
        vm,
        LINEAR,
        "setOrientation",
        "(I)V",
        &[v.clone(), Value::Int(if horizontal { 0 } else { 1 })],
    );
    v
}

fn new_text(vm: &mut Vm, context: &Value, text: &str) -> Value {
    let v = vm.new_object(TEXT).unwrap();
    call(
        vm,
        TEXT,
        "<init>",
        "(Landroid/content/Context;)V",
        &[v.clone(), context.clone()],
    );
    call(
        vm,
        TEXT,
        "setText",
        "(Ljava/lang/String;)V",
        &[v.clone(), jstr(text)],
    );
    v
}

fn lp(vm: &mut Vm, width: i32, height: i32) -> Value {
    let v = vm
        .new_object("Landroid/widget/LinearLayout$LayoutParams;")
        .unwrap();
    call(
        vm,
        "Landroid/widget/LinearLayout$LayoutParams;",
        "<init>",
        "(II)V",
        &[v.clone(), Value::Int(width), Value::Int(height)],
    );
    v
}

fn weighted_lp(vm: &mut Vm, width: i32, height: i32, weight: f32) -> Value {
    let v = vm
        .new_object("Landroid/widget/LinearLayout$LayoutParams;")
        .unwrap();
    call(
        vm,
        "Landroid/widget/LinearLayout$LayoutParams;",
        "<init>",
        "(IIF)V",
        &[
            v.clone(),
            Value::Int(width),
            Value::Int(height),
            Value::Float(weight),
        ],
    );
    v
}

fn set_margins(vm: &mut Vm, lp: &Value, left: i32, top: i32, right: i32, bottom: i32) {
    call(
        vm,
        "Landroid/view/ViewGroup$MarginLayoutParams;",
        "setMargins",
        "(IIII)V",
        &[
            lp.clone(),
            Value::Int(left),
            Value::Int(top),
            Value::Int(right),
            Value::Int(bottom),
        ],
    );
}

fn add_view(vm: &mut Vm, parent: &Value, child: &Value, params: Option<Value>) {
    match params {
        Some(lp) => {
            call(
                vm,
                LINEAR,
                "addView",
                "(Landroid/view/View;Landroid/view/ViewGroup$LayoutParams;)V",
                &[parent.clone(), child.clone(), lp],
            );
        }
        None => {
            call(
                vm,
                LINEAR,
                "addView",
                "(Landroid/view/View;)V",
                &[parent.clone(), child.clone()],
            );
        }
    }
}

fn set_int_field(value: &Value, key: &str, val: i32) {
    if let Value::Object(o) = value {
        o.borrow_mut().fields.insert(key.into(), Value::Int(val));
    }
}

fn demo_root() -> (AppSession<'static>, Value) {
    let path = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/demo.apk"
    ));
    let out: &'static mut Vec<u8> = Box::leak(Box::new(Vec::new()));
    let session = AppSession::launch(path, out).expect("launch demo apk");
    let root = session
        .vm
        .get_object_field(&session.activity, "contentView")
        .or_else(|| {
            session.vm.get_object_field(
                &session.activity,
                "Landroid/app/Activity;->contentView:Landroid/view/View;",
            )
        })
        .expect("activity contentView");
    (session, root)
}

fn assert_stacked_vertical(result: &LayoutResult) {
    for pair in result.nodes.windows(2) {
        let parent = &pair[0];
        let child = &pair[1];
        assert!(child.width > 0, "child width positive: {result:?}");
        assert!(child.height > 0, "child height positive: {result:?}");
        if parent.class == "LinearLayout" && child.depth == 1 {
            assert!(child.left >= parent.left);
            assert!(child.top >= parent.top);
        }
    }
}

#[test]
fn measures_demo_apk_vertical_stack() {
    let (mut session, root) = demo_root();
    let rect = measure_tree(&mut session.vm, &root, 320, 480).expect("measure tree");
    assert_eq!(
        rect,
        Rect {
            left: 0,
            top: 0,
            width: 320,
            height: 480
        }
    );

    let result = measure_nodes(&mut session.vm, &root, 320, 480).expect("measure nodes");
    assert_eq!(result.nodes.len(), 3, "{result:?}");
    let root_node = &result.nodes[0];
    assert_eq!(root_node.class, "LinearLayout");
    assert_eq!(
        (
            root_node.left,
            root_node.top,
            root_node.width,
            root_node.height
        ),
        (0, 0, 320, 480)
    );

    let label = &result.nodes[1];
    assert_eq!(label.class, "TextView");
    assert_eq!(label.id, 1001);
    assert_eq!((label.left, label.top), (0, 0));
    assert_eq!((label.width, label.height), (18 * 8, 20));

    let button = &result.nodes[2];
    assert_eq!(button.class, "Button");
    assert_eq!(button.id, 1002);
    assert_eq!(button.left, label.left);
    assert_eq!(button.top, label.height);
    assert_eq!((button.width, button.height), (6 * 8, 20));

    assert_stacked_vertical(&result);
}

#[test]
fn measures_layout_demo_apk_through_inflation() {
    let path = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/layout_demo.apk"
    ));
    let mut out: Vec<u8> = Vec::new();
    let mut session = AppSession::launch(path, &mut out).expect("launch layout_demo apk");
    let root = session
        .vm
        .get_object_field(
            &session.activity,
            "Landroid/app/Activity;->contentView:Landroid/view/View;",
        )
        .expect("activity contentView");

    let result = measure_nodes(&mut session.vm, &root, 400, 800).expect("measure nodes");
    assert_eq!(
        (
            result.root.left,
            result.root.top,
            result.root.width,
            result.root.height
        ),
        (0, 0, 400, 800)
    );
    let classes: Vec<&str> = result.nodes.iter().map(|n| n.class.as_str()).collect();
    assert_eq!(classes, ["LinearLayout", "TextView", "Button"]);
    let label = &result.nodes[1];
    let button = &result.nodes[2];
    assert_eq!(label.id, 0x7f030001);
    assert_eq!(label.top, 0);
    assert_eq!((label.width, label.height), (12 * 8, 20));
    assert_eq!(button.left, label.left);
    assert_eq!(button.top, label.height);
    assert_eq!((button.width, button.height), (5 * 8, 20));
}

#[test]
fn horizontal_linear_layout_stacks_children_left_to_right() {
    let (mut vm, context) = new_vm();
    let root = new_linear(&mut vm, &context, true);
    let a = new_text(&mut vm, &context, "AAAA");
    let b = new_text(&mut vm, &context, "BBBBBBBB");
    let c = new_text(&mut vm, &context, "CC");
    add_view(&mut vm, &root, &a, None);
    add_view(&mut vm, &root, &b, None);
    let c_lp = lp(&mut vm, 40, 10);
    add_view(&mut vm, &root, &c, Some(c_lp));

    let result = measure_nodes(&mut vm, &root, 200, 100).expect("measure");
    assert_eq!(
        result.root,
        Rect {
            left: 0,
            top: 0,
            width: 200,
            height: 100
        }
    );
    assert_eq!(result.nodes.len(), 4, "{result:?}");
    let (a_node, b_node, c_node) = (&result.nodes[1], &result.nodes[2], &result.nodes[3]);
    assert_eq!((a_node.left, a_node.top, a_node.width, a_node.height), (0, 0, 32, 20));
    assert_eq!((b_node.left, b_node.top, b_node.width, b_node.height), (32, 0, 64, 20));
    assert_eq!((c_node.left, c_node.top, c_node.width, c_node.height), (96, 0, 40, 10));
}

#[test]
fn margins_and_padding_offset_children() {
    let (mut vm, context) = new_vm();
    let root = new_linear(&mut vm, &context, false);
    set_int_field(&root, "paddingLeft", 7);
    set_int_field(&root, "paddingTop", 11);
    let first = new_text(&mut vm, &context, "First");
    let first_lp = lp(&mut vm, 50, 20);
    set_margins(&mut vm, &first_lp, 4, 6, 2, 8);
    add_view(&mut vm, &root, &first, Some(first_lp));
    let second = new_text(&mut vm, &context, "X");
    add_view(&mut vm, &root, &second, None);

    let result = measure_nodes(&mut vm, &root, 300, 400).expect("measure");
    let (first_node, second_node) = (&result.nodes[1], &result.nodes[2]);
    assert_eq!(
        (first_node.left, first_node.top, first_node.width, first_node.height),
        (11, 17, 50, 20)
    );
    assert_eq!(
        (second_node.left, second_node.top, second_node.width, second_node.height),
        (7, 45, 8, 20)
    );
}

#[test]
fn weights_distribute_remaining_height() {
    let (mut vm, context) = new_vm();
    let root = new_linear(&mut vm, &context, false);
    let a = new_text(&mut vm, &context, "a");
    let b = new_text(&mut vm, &context, "b");
    let a_lp = weighted_lp(&mut vm, -1, 0, 1.0);
    let b_lp = weighted_lp(&mut vm, -1, 0, 3.0);
    add_view(&mut vm, &root, &a, Some(a_lp));
    add_view(&mut vm, &root, &b, Some(b_lp));

    let result = measure_nodes(&mut vm, &root, 200, 300).expect("measure");
    let (a_node, b_node) = (&result.nodes[1], &result.nodes[2]);
    assert_eq!((a_node.left, a_node.top, a_node.width, a_node.height), (0, 0, 200, 75));
    assert_eq!((b_node.left, b_node.top, b_node.width, b_node.height), (0, 75, 200, 225));
}

#[test]
fn weights_distribute_remaining_width_horizontally() {
    let (mut vm, context) = new_vm();
    let root = new_linear(&mut vm, &context, true);
    let a = new_text(&mut vm, &context, "a");
    let b = new_text(&mut vm, &context, "b");
    let a_lp = weighted_lp(&mut vm, 0, -1, 1.0);
    let b_lp = weighted_lp(&mut vm, 0, -1, 1.0);
    add_view(&mut vm, &root, &a, Some(a_lp));
    add_view(&mut vm, &root, &b, Some(b_lp));

    let result = measure_nodes(&mut vm, &root, 120, 50).expect("measure");
    let (a_node, b_node) = (&result.nodes[1], &result.nodes[2]);
    assert_eq!((a_node.left, a_node.top, a_node.width, a_node.height), (0, 0, 60, 50));
    assert_eq!((b_node.left, b_node.top, b_node.width, b_node.height), (60, 0, 60, 50));
}

#[test]
fn gone_children_do_not_take_space() {
    let (mut vm, context) = new_vm();
    let root = new_linear(&mut vm, &context, false);
    let a = new_text(&mut vm, &context, "a");
    let gone = new_text(&mut vm, &context, "gone");
    let b = new_text(&mut vm, &context, "b");
    call(
        &mut vm,
        TEXT,
        "setVisibility",
        "(I)V",
        &[gone.clone(), Value::Int(8)],
    );
    add_view(&mut vm, &root, &a, None);
    add_view(&mut vm, &root, &gone, None);
    add_view(&mut vm, &root, &b, None);

    let result = measure_nodes(&mut vm, &root, 100, 100).expect("measure");
    assert_eq!(result.nodes.len(), 3, "{result:?}");
    assert_eq!(result.nodes[1].top, 0);
    assert_eq!(result.nodes[2].top, result.nodes[1].height);
}

#[test]
fn measure_reports_null_root() {
    let (mut vm, _context) = new_vm();
    let err = measure_tree(&mut vm, &Value::Null, 10, 10).unwrap_err();
    assert!(err.contains("null"), "{err}");
}
