// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::android::AppSession;
use minidex_runtime::vm::{Fault, Value};
use std::path::Path;

const ID_STRING: i32 = 0x7f010000;
const ID_LAYOUT: i32 = 0x7f020000;
const ID_MISSING: i32 = 0x7f990000;

fn launch<'w>(out: &'w mut Vec<u8>) -> AppSession<'w> {
    let path = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/layout_demo.apk"
    ));
    AppSession::launch(path, out).expect("launch layout_demo apk")
}

fn resources_of(session: &mut AppSession) -> Value {
    session
        .vm
        .call_method(
            &session.activity_class,
            "getResources",
            "()Landroid/content/res/Resources;",
            &[session.activity.clone()],
        )
        .expect("getResources")
        .expect("resources object")
}

#[test]
fn resources_get_string_returns_arsc_value() {
    let mut out = Vec::new();
    let mut session = launch(&mut out);
    let res = resources_of(&mut session);

    let v = session
        .vm
        .call_method(
            "Landroid/content/res/Resources;",
            "getString",
            "(I)Ljava/lang/String;",
            &[res.clone(), Value::Int(ID_STRING)],
        )
        .expect("Resources.getString")
        .expect("string result");
    assert_eq!(session.vm.value_text(&v), "Layout Hello");

    let v = session
        .vm
        .call_method(
            "Landroid/content/res/Resources;",
            "getText",
            "(I)Ljava/lang/CharSequence;",
            &[res.clone(), Value::Int(ID_STRING)],
        )
        .expect("Resources.getText")
        .expect("text result");
    assert_eq!(session.vm.value_text(&v), "Layout Hello");
}

#[test]
fn context_get_string_uses_arsc() {
    let mut out = Vec::new();
    let mut session = launch(&mut out);
    let v = session
        .vm
        .call_method(
            &session.activity_class,
            "getString",
            "(I)Ljava/lang/String;",
            &[session.activity.clone(), Value::Int(ID_STRING)],
        )
        .expect("Context.getString")
        .expect("string result");
    assert_eq!(session.vm.value_text(&v), "Layout Hello");
}

#[test]
fn missing_resource_id_throws_not_found() {
    let mut out = Vec::new();
    let mut session = launch(&mut out);
    let res = resources_of(&mut session);

    for (name, proto) in [
        ("getString", "(I)Ljava/lang/String;"),
        ("getText", "(I)Ljava/lang/CharSequence;"),
    ] {
        let err = session
            .vm
            .call_method(
                "Landroid/content/res/Resources;",
                name,
                proto,
                &[res.clone(), Value::Int(ID_MISSING)],
            )
            .expect_err("missing id must throw");
        match err {
            Fault::Exc(Value::Object(o)) => {
                assert_eq!(
                    o.borrow().class,
                    "Landroid/content/res/Resources$NotFoundException;"
                );
            }
            other => panic!("expected NotFoundException, got {other:?}"),
        }
    }

    let err = session
        .vm
        .call_method(
            &session.activity_class,
            "getString",
            "(I)Ljava/lang/String;",
            &[session.activity.clone(), Value::Int(ID_MISSING)],
        )
        .expect_err("missing id must throw");
    assert!(matches!(err, Fault::Exc(_)), "unexpected {err:?}");
}

#[test]
fn layout_id_resolves_and_missing_layout_is_zero() {
    let mut out = Vec::new();
    let mut session = launch(&mut out);
    let res = resources_of(&mut session);

    let v = session
        .vm
        .call_method(
            "Landroid/content/res/Resources;",
            "getLayout",
            "(I)I",
            &[res.clone(), Value::Int(ID_LAYOUT)],
        )
        .expect("Resources.getLayout")
        .expect("int result");
    match v {
        Value::Int(id) => assert_ne!(id, 0, "layout id should be nonzero"),
        other => panic!("expected int, got {other:?}"),
    }

    let v = session
        .vm
        .call_method(
            "Landroid/content/res/Resources;",
            "getLayout",
            "(I)I",
            &[res, Value::Int(ID_MISSING)],
        )
        .expect("Resources.getLayout missing")
        .expect("int result");
    assert_eq!(session.vm.value_text(&v), "0");
}
