// SPDX-License-Identifier: GPL-3.0-or-later
//! Measure/layout callbacks: `measure()`/`layout()` reach application
//! overrides of `onMeasure`/`onLayout` through the stub framework.
//!
//! Fixture: tests/fixtures/m4_callbacks.apk (scripts/build_m4_callbacks_apk.py),
//! sources under tests/java_src/m4_callbacks/com/example/m4callbacks/.
use minidex_runtime::android::AppSession;
use minidex_runtime::measure::{measure_nodes, measure_tree};
use minidex_runtime::vm::{Value, Vm};
use std::path::Path;

const FRAME: &str = "Lcom/example/m4callbacks/MyFrame;";
const BOX: &str = "Lcom/example/m4callbacks/MyBox;";
const TEXT: &str = "Landroid/widget/TextView;";

fn call(vm: &mut Vm, cls: &str, name: &str, proto: &str, args: &[Value]) -> Value {
    vm.call_method(cls, name, proto, args)
        .unwrap_or_else(|e| panic!("{cls}->{name}{proto} failed: {e}"))
        .unwrap_or(Value::Null)
}

fn int_of(vm: &mut Vm, cls: &str, name: &str, view: &Value) -> i32 {
    match call(vm, cls, name, "()I", &[view.clone()]) {
        Value::Int(i) => i,
        other => panic!("{name} returned {other:?}"),
    }
}

fn launch() -> (AppSession<'static>, Value, *const Vec<u8>) {
    let path = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/m4_callbacks.apk"
    ));
    let out: &'static mut Vec<u8> = Box::leak(Box::new(Vec::new()));
    let out_ptr: *const Vec<u8> = out;
    let session = AppSession::launch(path, out).expect("launch m4_callbacks apk");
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
    (session, root, out_ptr)
}

#[test]
fn custom_callbacks_drive_measured_sizes_and_layout_rects() {
    let (mut session, root, out_ptr) = launch();
    let tree = measure_tree(&mut session.vm, &root, 300, 400).expect("measure tree");
    assert_eq!(
        tree,
        minidex_runtime::measure::Rect {
            left: 0,
            top: 0,
            width: 300,
            height: 400
        }
    );

    let result = measure_nodes(&mut session.vm, &root, 300, 400).expect("measure nodes");
    let classes: Vec<&str> = result.nodes.iter().map(|n| n.class.as_str()).collect();
    assert_eq!(classes, ["MyFrame", "MyBox", "TextView"], "{result:?}");

    let frame = &result.nodes[0];
    assert_eq!((frame.left, frame.top, frame.width, frame.height), (0, 0, 300, 400));
    assert_eq!(frame.id, 0x7f010000);

    // MyBox.onMeasure calls setMeasuredDimension(40, 30); MyFrame.onLayout
    // places it at (12, 20).
    let box_node = &result.nodes[1];
    assert_eq!(box_node.class, "MyBox");
    assert_eq!(box_node.id, 0x7f010001);
    assert_eq!((box_node.left, box_node.top), (12, 20));
    assert_eq!((box_node.width, box_node.height), (40, 30));

    // TextView has no callback override and keeps the heuristic text size
    // (2 chars * 8 x 20); MyFrame places it after the box: 12 + 40 + 4 = 56.
    let label = &result.nodes[2];
    assert_eq!(label.class, "TextView");
    assert_eq!(label.id, 0x7f010002);
    assert_eq!((label.left, label.top), (56, 20));
    assert_eq!((label.width, label.height), (16, 20));

    // The real view state matches the reported rectangles.
    let box_view = call(
        &mut session.vm,
        FRAME,
        "getChildAt",
        "(I)Landroid/view/View;",
        &[root.clone(), Value::Int(0)],
    );
    let label_view = call(
        &mut session.vm,
        FRAME,
        "getChildAt",
        "(I)Landroid/view/View;",
        &[root.clone(), Value::Int(1)],
    );
    assert_eq!(int_of(&mut session.vm, BOX, "getMeasuredWidth", &box_view), 40);
    assert_eq!(int_of(&mut session.vm, BOX, "getMeasuredHeight", &box_view), 30);
    assert_eq!(int_of(&mut session.vm, BOX, "getLeft", &box_view), 12);
    assert_eq!(int_of(&mut session.vm, BOX, "getTop", &box_view), 20);
    assert_eq!(int_of(&mut session.vm, BOX, "getRight", &box_view), 52);
    assert_eq!(int_of(&mut session.vm, BOX, "getBottom", &box_view), 50);
    assert_eq!(int_of(&mut session.vm, BOX, "getWidth", &box_view), 40);
    assert_eq!(int_of(&mut session.vm, BOX, "getHeight", &box_view), 30);
    assert_eq!(int_of(&mut session.vm, TEXT, "getLeft", &label_view), 56);
    assert_eq!(int_of(&mut session.vm, TEXT, "getTop", &label_view), 20);
    assert_eq!(int_of(&mut session.vm, TEXT, "getWidth", &label_view), 16);
    assert_eq!(int_of(&mut session.vm, TEXT, "getHeight", &label_view), 20);

    let log = unsafe { (*out_ptr).clone() };
    let log = String::from_utf8(log).expect("utf-8 log");
    for line in [
        "I/M4C: box-onMeasure AT_MOST:300 AT_MOST:400",
        "I/M4C: frame-onLayout 0,0,300,400 count=2",
        "I/M4C: box-onLayout 12,20,52,50 40x30",
    ] {
        assert!(log.contains(line), "missing `{line}` in:\n{log}");
    }
}
