// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::android::AppSession;
use minidex_runtime::render::render_text;
use std::path::Path;

const ID_LABEL: i32 = 0x7f030001;
const ID_BUTTON: i32 = 0x7f030002;

fn content_root(session: &mut AppSession) -> minidex_runtime::vm::Value {
    session
        .vm
        .get_object_field(
            &session.activity,
            "Landroid/app/Activity;->contentView:Landroid/view/View;",
        )
        .expect("activity contentView")
}

#[test]
fn button_click_updates_label_render_tree_and_log() {
    let path = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/layout_demo.apk"
    ));
    let mut out: Vec<u8> = Vec::new();
    {
        let mut session = AppSession::launch(path, &mut out).expect("launch layout_demo apk");

        assert_eq!(session.text_of(ID_BUTTON).expect("button text"), "Press");
        assert_eq!(session.text_of(ID_LABEL).expect("label text"), "Layout Hello");

        session.click(ID_BUTTON).expect("first click");
        assert_eq!(session.text_of(ID_LABEL).expect("label text"), "clicked 1");
        let root = content_root(&mut session);
        let text = render_text(&mut session.vm, &root).expect("render text");
        assert!(
            text.contains("TextView#2130903041 \"clicked 1\""),
            "unexpected render tree after first click: {text}"
        );

        session.click(ID_BUTTON).expect("second click");
        assert_eq!(session.text_of(ID_LABEL).expect("label text"), "clicked 2");
        let root = content_root(&mut session);
        let text = render_text(&mut session.vm, &root).expect("render text");
        assert!(
            text.contains("TextView#2130903041 \"clicked 2\""),
            "unexpected render tree after second click: {text}"
        );
    }
    let log = String::from_utf8(out).expect("utf-8 log");
    assert!(log.contains("I/LayoutDemo: clicked 1"), "{log}");
    assert!(log.contains("I/LayoutDemo: clicked 2"), "{log}");
}
