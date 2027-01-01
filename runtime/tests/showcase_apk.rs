// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::android::AppSession;
use minidex_runtime::render::render_text;
use std::path::Path;

const ID_LABEL: i32 = 0x7f030001;
const ID_BUTTON: i32 = 0x7f030002;

const INITIAL_TEXT: &str = concat!(
    "ready clicks=0 tag=triple total=2500000005 ",
    "{\"count\":0,\"total\":2500000005,\"tags\":3,\"weight\":5,",
    "\"clazz\":\"com.example.showcase.MainActivity\"}"
);
const FIRST_CLICK: &str = concat!(
    "click 1 total=2500000008 ",
    "{\"count\":1,\"total\":2500000008,\"tags\":3,\"weight\":5,",
    "\"clazz\":\"com.example.showcase.MainActivity\"}"
);
const SECOND_CLICK: &str = concat!(
    "click 2 total=2500000011 ",
    "{\"count\":2,\"total\":2500000011,\"tags\":3,\"weight\":5,",
    "\"clazz\":\"com.example.showcase.MainActivity\"}"
);

fn render_escaped(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}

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
fn showcase_end_to_end() {
    let path = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/showcase.apk"
    ));
    let mut out: Vec<u8> = Vec::new();
    {
        let mut session = AppSession::launch(path, &mut out).expect("launch showcase apk");

        assert_eq!(session.manifest.package, "com.example.showcase");
        assert_eq!(session.text_of(ID_BUTTON).expect("button text"), "Go");
        assert_eq!(session.text_of(ID_LABEL).expect("label text"), INITIAL_TEXT);

        let root = content_root(&mut session);
        let text = render_text(&mut session.vm, &root).expect("render text");
        assert!(
            text.contains("LinearLayout#2130903040"),
            "render tree missing root: {text}"
        );
        assert!(
            text.contains(&format!("TextView#2130903041 \"{}\"", render_escaped(INITIAL_TEXT))),
            "render tree missing initial text: {text}"
        );
        assert!(
            text.contains("Button#2130903042 \"Go\""),
            "render tree missing button: {text}"
        );

        session.click(ID_BUTTON).expect("first click");
        assert_eq!(session.text_of(ID_LABEL).expect("label text"), FIRST_CLICK);
        let root = content_root(&mut session);
        let text = render_text(&mut session.vm, &root).expect("render text after first click");
        assert!(
            text.contains(&format!("TextView#2130903041 \"{}\"", render_escaped(FIRST_CLICK))),
            "render tree missing first click text: {text}"
        );

        session.click(ID_BUTTON).expect("second click");
        assert_eq!(
            session.text_of(ID_LABEL).expect("label text"),
            SECOND_CLICK
        );
        let root = content_root(&mut session);
        let text = render_text(&mut session.vm, &root).expect("render text after second click");
        assert!(
            text.contains(&format!("TextView#2130903041 \"{}\"", render_escaped(SECOND_CLICK))),
            "render tree missing second click text: {text}"
        );
    }
    let log = String::from_utf8(out).expect("utf-8 log");
    assert!(log.contains(&format!("I/Showcase: {INITIAL_TEXT}")), "{log}");
    assert!(log.contains(&format!("I/Showcase: {FIRST_CLICK}")), "{log}");
    assert!(
        log.contains(&format!("I/Showcase: {SECOND_CLICK}")),
        "{log}"
    );
}
