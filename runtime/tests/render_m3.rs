// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::android::{AppSession, STUB_DEX};
use minidex_runtime::dex::Dex;
use minidex_runtime::render::{render_html, render_text};
use minidex_runtime::vm::{Object, Value, Vm};
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

fn make(vm: &mut Vm, class: &str) -> Value {
    let obj = vm.new_object(class).unwrap_or_else(|e| panic!("new {class}: {e}"));
    vm.call_method(
        class,
        "<init>",
        "(Landroid/content/Context;)V",
        &[obj.clone(), Value::Null],
    )
    .unwrap_or_else(|e| panic!("{class}<init>: {e}"));
    obj
}

fn call(vm: &mut Vm, class: &str, name: &str, proto: &str, args: &[Value]) {
    vm.call_method(class, name, proto, args)
        .unwrap_or_else(|e| panic!("{class}->{name}{proto}: {e}"));
}

fn string(s: &str) -> Value {
    Value::Object(Rc::new(RefCell::new(Object {
        class: "Ljava/lang/String;".into(),
        string: Some(s.to_string()),
        ..Default::default()
    })))
}

fn set_text(vm: &mut Vm, class: &str, view: &Value, s: &str) {
    call(
        vm,
        class,
        "setText",
        "(Ljava/lang/String;)V",
        &[view.clone(), string(s)],
    );
}

#[test]
fn renders_widget_state_and_container_orientation() {
    let mut out: Vec<u8> = Vec::new();
    let dexes = Dex::parse_container(STUB_DEX).expect("parse stub dex");
    let mut vm = Vm::new(dexes, &mut out);

    let root = make(&mut vm, "Landroid/widget/LinearLayout;");
    call(
        &mut vm,
        "Landroid/view/View;",
        "setId",
        "(I)V",
        &[root.clone(), Value::Int(42)],
    );
    call(
        &mut vm,
        "Landroid/widget/LinearLayout;",
        "setOrientation",
        "(I)V",
        &[root.clone(), Value::Int(0)],
    );

    let edit = make(&mut vm, "Landroid/widget/EditText;");
    call(
        &mut vm,
        "Landroid/view/View;",
        "setId",
        "(I)V",
        &[edit.clone(), Value::Int(1)],
    );
    call(
        &mut vm,
        "Landroid/widget/EditText;",
        "setHint",
        "(Ljava/lang/CharSequence;)V",
        &[edit.clone(), string("<name & co>")],
    );
    set_text(&mut vm, "Landroid/widget/EditText;", &edit, "Alice");

    let accept = make(&mut vm, "Landroid/widget/CheckBox;");
    call(
        &mut vm,
        "Landroid/view/View;",
        "setId",
        "(I)V",
        &[accept.clone(), Value::Int(2)],
    );
    call(
        &mut vm,
        "Landroid/widget/CheckBox;",
        "setChecked",
        "(Z)V",
        &[accept.clone(), Value::Int(1)],
    );
    set_text(&mut vm, "Landroid/widget/CheckBox;", &accept, "Accept");

    let news = make(&mut vm, "Landroid/widget/CheckBox;");
    call(
        &mut vm,
        "Landroid/view/View;",
        "setId",
        "(I)V",
        &[news.clone(), Value::Int(3)],
    );
    call(
        &mut vm,
        "Landroid/widget/CheckBox;",
        "setChecked",
        "(Z)V",
        &[news.clone(), Value::Int(0)],
    );
    set_text(&mut vm, "Landroid/widget/CheckBox;", &news, "News");

    let hidden = make(&mut vm, "Landroid/widget/TextView;");
    call(
        &mut vm,
        "Landroid/view/View;",
        "setId",
        "(I)V",
        &[hidden.clone(), Value::Int(4)],
    );
    set_text(&mut vm, "Landroid/widget/TextView;", &hidden, "Hidden");
    call(
        &mut vm,
        "Landroid/view/View;",
        "setVisibility",
        "(I)V",
        &[hidden.clone(), Value::Int(4)],
    );

    let gone = make(&mut vm, "Landroid/widget/Button;");
    call(
        &mut vm,
        "Landroid/view/View;",
        "setId",
        "(I)V",
        &[gone.clone(), Value::Int(5)],
    );
    set_text(&mut vm, "Landroid/widget/Button;", &gone, "Gone");
    call(
        &mut vm,
        "Landroid/view/View;",
        "setVisibility",
        "(I)V",
        &[gone.clone(), Value::Int(8)],
    );

    let empty = make(&mut vm, "Landroid/widget/FrameLayout;");
    call(
        &mut vm,
        "Landroid/view/View;",
        "setId",
        "(I)V",
        &[empty.clone(), Value::Int(6)],
    );

    for child in [&edit, &accept, &news, &hidden, &gone, &empty] {
        call(
            &mut vm,
            "Landroid/view/ViewGroup;",
            "addView",
            "(Landroid/view/View;)V",
            &[root.clone(), child.clone()],
        );
    }

    let text = render_text(&mut vm, &root).expect("render text");
    assert_eq!(
        text,
        "LinearLayout#42 [horizontal]\n\
         \x20 EditText#1 hint=\"<name & co>\" \"Alice\"\n\
         \x20 CheckBox#2 [checked] \"Accept\"\n\
         \x20 CheckBox#3 [unchecked] \"News\"\n\
         \x20 TextView#4 [invisible] \"Hidden\"\n\
         \x20 FrameLayout#6 [0 children]"
    );

    let html = render_html(&mut vm, &root).expect("render html");
    assert!(
        html.contains(
            "class=\"LinearLayout\" data-id=\"42\" data-orientation=\"horizontal\" style=\"display:flex;flex-direction:row\""
        ),
        "{html}"
    );
    assert!(
        html.contains(
            "class=\"EditText\" data-id=\"1\" data-type=\"edit\" data-hint=\"&lt;name &amp; co&gt;\">Alice</div>"
        ),
        "{html}"
    );
    assert!(
        html.contains(
            "class=\"CheckBox\" data-id=\"2\" data-type=\"checkbox\" data-checked=\"true\">Accept</div>"
        ),
        "{html}"
    );
    assert!(
        html.contains(
            "class=\"CheckBox\" data-id=\"3\" data-type=\"checkbox\" data-checked=\"false\">News</div>"
        ),
        "{html}"
    );
    assert!(
        html.contains(
            "class=\"TextView\" data-id=\"4\" data-visibility=\"invisible\">Hidden</div>"
        ),
        "{html}"
    );
    assert!(
        html.contains("class=\"FrameLayout\" data-id=\"6\" data-children=\"0\"></div>"),
        "{html}"
    );
    assert!(!html.contains("Gone"), "{html}");
    assert!(!text.contains("Gone"), "{text}");
}

#[test]
fn renders_inflated_layout_demo_and_reflects_orientation_change() {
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

    let text = render_text(&mut session.vm, &root).expect("render text");
    assert_eq!(
        text,
        "LinearLayout#2130903040\n  TextView#2130903041 \"Layout Hello\"\n  Button#2130903042 \"Press\""
    );
    let html = render_html(&mut session.vm, &root).expect("render html");
    assert!(
        html.contains("<div class=\"LinearLayout\" data-id=\"2130903040\">"),
        "{html}"
    );
    assert!(html.contains(">Layout Hello</div>"), "{html}");
    assert!(html.contains(">Press</div>"), "{html}");

    session
        .vm
        .call_method(
            "Landroid/widget/LinearLayout;",
            "setOrientation",
            "(I)V",
            &[root.clone(), Value::Int(0)],
        )
        .expect("setOrientation");

    let text = render_text(&mut session.vm, &root).expect("render text horizontal");
    assert!(
        text.starts_with("LinearLayout#2130903040 [horizontal]\n"),
        "{text}"
    );
    let html = render_html(&mut session.vm, &root).expect("render html horizontal");
    assert!(
        html.contains(
            "class=\"LinearLayout\" data-id=\"2130903040\" data-orientation=\"horizontal\" style=\"display:flex;flex-direction:row\""
        ),
        "{html}"
    );
}

#[test]
fn check_box_state_follows_toggle() {
    let mut out: Vec<u8> = Vec::new();
    let dexes = Dex::parse_container(STUB_DEX).expect("parse stub dex");
    let mut vm = Vm::new(dexes, &mut out);

    let box_view = make(&mut vm, "Landroid/widget/CheckBox;");
    set_text(&mut vm, "Landroid/widget/CheckBox;", &box_view, "Enable");
    let before = render_text(&mut vm, &box_view).expect("render text");
    assert_eq!(before, "CheckBox [unchecked] \"Enable\"");

    call(
        &mut vm,
        "Landroid/widget/CheckBox;",
        "toggle",
        "()V",
        &[box_view.clone()],
    );
    let after = render_text(&mut vm, &box_view).expect("render text after toggle");
    assert_eq!(after, "CheckBox [checked] \"Enable\"");
    let html = render_html(&mut vm, &box_view).expect("render html after toggle");
    assert!(html.contains("data-checked=\"true\">Enable</div>"), "{html}");
}
