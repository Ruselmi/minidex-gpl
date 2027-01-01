// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::android::{AppSession, STUB_DEX};
use minidex_runtime::dex::Dex;
use minidex_runtime::render::{render_html, render_text};
use minidex_runtime::vm::{Object, Value, Vm};
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

#[test]
fn renders_demo_view_tree_and_updates_after_click() {
    let path = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/demo.apk"
    ));
    let mut out: Vec<u8> = Vec::new();
    let mut session = AppSession::launch(path, &mut out).expect("launch demo apk");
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

    let text = render_text(&mut session.vm, &root).expect("render text");
    assert_eq!(
        text,
        "LinearLayout\n  TextView#1001 \"Hello from minidex\"\n  Button#1002 \"Tap me\""
    );

    let html = render_html(&mut session.vm, &root).expect("render html");
    assert!(html.contains("class=\"LinearLayout\""), "{html}");
    assert!(
        html.contains("class=\"TextView\" data-id=\"1001\">Hello from minidex</div>"),
        "{html}"
    );
    assert!(
        html.contains("class=\"Button\" data-id=\"1002\">Tap me</div>"),
        "{html}"
    );

    session.click(1002).expect("click button 1002");
    let text = render_text(&mut session.vm, &root).expect("render text after click");
    assert!(
        text.contains("TextView#1001 \"clicked 1\""),
        "{text}"
    );
    let html = render_html(&mut session.vm, &root).expect("render html after click");
    assert!(html.contains(">clicked 1</div>"), "{html}");

    session.click(1002).expect("click button 1002 again");
    let text = render_text(&mut session.vm, &root).expect("render text after second click");
    assert!(
        text.contains("TextView#1001 \"clicked 2\""),
        "{text}"
    );
}

#[test]
fn renders_nested_views_and_escapes_output() {
    let mut out: Vec<u8> = Vec::new();
    let dexes = Dex::parse_container(STUB_DEX).expect("parse stub dex");
    let mut vm = Vm::new(dexes, &mut out);

    let root = vm.new_object("Landroid/widget/LinearLayout;").unwrap();
    vm.call_method(
        "Landroid/widget/LinearLayout;",
        "<init>",
        "(Landroid/content/Context;)V",
        &[root.clone(), Value::Null],
    )
    .unwrap();
    vm.call_method(
        "Landroid/view/View;",
        "setId",
        "(I)V",
        &[root.clone(), Value::Int(7)],
    )
    .unwrap();

    let label = vm.new_object("Landroid/widget/TextView;").unwrap();
    vm.call_method(
        "Landroid/widget/TextView;",
        "<init>",
        "(Landroid/content/Context;)V",
        &[label.clone(), Value::Null],
    )
    .unwrap();
    let fancy = Value::Object(Rc::new(RefCell::new(Object {
        class: "Ljava/lang/String;".into(),
        string: Some("<b>a & \"b\"</b>".into()),
        ..Default::default()
    })));
    vm.call_method(
        "Landroid/widget/TextView;",
        "setText",
        "(Ljava/lang/String;)V",
        &[label.clone(), fancy],
    )
    .unwrap();
    vm.call_method(
        "Landroid/view/View;",
        "setId",
        "(I)V",
        &[label.clone(), Value::Int(1001)],
    )
    .unwrap();
    vm.call_method(
        "Landroid/view/ViewGroup;",
        "addView",
        "(Landroid/view/View;)V",
        &[root.clone(), label.clone()],
    )
    .unwrap();

    let gone = vm.new_object("Landroid/widget/Button;").unwrap();
    vm.call_method(
        "Landroid/widget/Button;",
        "<init>",
        "(Landroid/content/Context;)V",
        &[gone.clone(), Value::Null],
    )
    .unwrap();
    vm.call_method(
        "Landroid/view/View;",
        "setVisibility",
        "(I)V",
        &[gone.clone(), Value::Int(8)],
    )
    .unwrap();
    vm.call_method(
        "Landroid/view/ViewGroup;",
        "addView",
        "(Landroid/view/View;)V",
        &[root.clone(), gone.clone()],
    )
    .unwrap();

    let text = render_text(&mut vm, &root).expect("render text");
    assert_eq!(
        text,
        "LinearLayout#7\n  TextView#1001 \"<b>a & \\\"b\\\"</b>\""
    );

    let html = render_html(&mut vm, &root).expect("render html");
    assert!(
        html.contains("class=\"LinearLayout\" data-id=\"7\"><div class=\"TextView\" data-id=\"1001\">&lt;b&gt;a &amp; &quot;b&quot;&lt;/b&gt;</div></div>"),
        "{html}"
    );
    assert!(!html.contains("Button"), "{html}");
}

#[test]
fn render_reports_null_root() {
    let mut out: Vec<u8> = Vec::new();
    let dexes = Dex::parse_container(STUB_DEX).expect("parse stub dex");
    let mut vm = Vm::new(dexes, &mut out);
    let err = render_text(&mut vm, &Value::Null).unwrap_err();
    assert!(err.contains("null"), "{err}");
    let err = render_html(&mut vm, &Value::Null).unwrap_err();
    assert!(err.contains("null"), "{err}");
}
