// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::android::AppSession;
use minidex_runtime::render::render_text;
use minidex_runtime::vm::Value;
use std::path::Path;

const ID_ROOT: i32 = 0x7f030000;
const ID_LABEL: i32 = 0x7f030001;
const ID_BUTTON: i32 = 0x7f030002;
const LAYOUT_MISSING: i32 = 0x7f990000;

fn package_of(session: &mut AppSession) -> String {
    let v = session
        .vm
        .call_method(
            &session.activity_class,
            "getPackageName",
            "()Ljava/lang/String;",
            &[session.activity.clone()],
        )
        .expect("getPackageName")
        .expect("string result");
    session.vm.value_text(&v)
}

#[test]
fn inflates_layout_resource_and_finds_views() {
    let path = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/layout_demo.apk"
    ));
    let mut out: Vec<u8> = Vec::new();
    let mut session = AppSession::launch(path, &mut out).expect("launch layout_demo apk");

    assert_eq!(session.manifest.package, "com.example.layoutdemo");
    assert_eq!(package_of(&mut session), "com.example.layoutdemo");

    assert_eq!(session.text_of(ID_LABEL).expect("label text"), "Layout Hello");
    assert_eq!(session.text_of(ID_BUTTON).expect("button text"), "Press");

    for id in [ID_ROOT, ID_LABEL, ID_BUTTON] {
        let view = session.find_view(id).unwrap_or_else(|e| panic!("find {id}: {e}"));
        assert!(matches!(view, Value::Object(_)), "view {id} is an object");
    }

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
}

#[test]
fn set_content_view_without_layout_resource_faults_clearly() {
    let path = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/demo.apk"
    ));
    let mut out: Vec<u8> = Vec::new();
    let mut session = AppSession::launch(path, &mut out).expect("launch demo apk");
    let err = session
        .vm
        .call_method(
            "Landroid/app/Activity;",
            "setContentView",
            "(I)V",
            &[session.activity.clone(), Value::Int(LAYOUT_MISSING)],
        )
        .expect_err("missing layout must fault");
    let msg = err.to_string();
    assert!(
        msg.contains("no layout resource"),
        "unexpected error: {msg}"
    );
}
