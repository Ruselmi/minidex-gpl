// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::android::AppSession;
use minidex_runtime::render::render_text;
use minidex_runtime::vm::Value;
use std::path::Path;

const ID_ROOT: i32 = 0x7f030000;
const ID_LABEL: i32 = 0x7f030001;
const ID_BUTTON: i32 = 0x7f030002;
const ID_INPUT: i32 = 0x7f030003;

const INITIAL: &str =
    "Hello from res clicks=4 refl=2/Hello from res lambda=3:ok post=posted thread=42 catch=1";

fn content_root(session: &mut AppSession) -> Value {
    session
        .vm
        .get_object_field(
            &session.activity,
            "Landroid/app/Activity;->contentView:Landroid/view/View;",
        )
        .expect("activity contentView")
}

#[test]
fn m3_fixture_launches_and_exercises_runtime_features() {
    let path = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/m3.apk"
    ));
    let mut out: Vec<u8> = Vec::new();
    {
        let mut session = AppSession::launch(path, &mut out).expect("launch m3 apk");

        assert_eq!(session.manifest.package, "com.example.m3");
        assert_eq!(
            session.manifest.main_activity.as_deref(),
            Some("com.example.m3.MainActivity")
        );

        assert_eq!(session.text_of(ID_LABEL).expect("label text"), INITIAL);
        assert_eq!(session.text_of(ID_BUTTON).expect("button text"), "Run");
        assert_eq!(session.text_of(ID_INPUT).expect("input text"), "seed");

        let edit = session.find_view(ID_INPUT).expect("find input");
        let hint = session
            .vm
            .call_method(
                "Landroid/widget/EditText;",
                "getHint",
                "()Ljava/lang/CharSequence;",
                &[edit],
            )
            .expect("getHint")
            .expect("hint value");
        assert_eq!(session.vm.value_text(&hint), "Type here");

        for id in [ID_ROOT, ID_LABEL, ID_BUTTON, ID_INPUT] {
            let view = session.find_view(id).unwrap_or_else(|e| panic!("find {id}: {e}"));
            assert!(matches!(view, Value::Object(_)), "view {id} is an object");
        }

        let root = content_root(&mut session);
        let tree = render_text(&mut session.vm, &root).expect("render text");
        let expected_tree = format!(
            "LinearLayout#2130903040\n  TextView#2130903041 \"{INITIAL}\"\n  Button#2130903042 \"Run\"\n  EditText#2130903043 hint=\"Type here\" \"seed\""
        );
        assert_eq!(tree, expected_tree);

        session.click(ID_BUTTON).expect("first click");
        assert_eq!(
            session.text_of(ID_LABEL).expect("label text"),
            "click 5 input=seed hint=Type here"
        );
        let root = content_root(&mut session);
        let tree = render_text(&mut session.vm, &root).expect("render text");
        assert!(
            tree.contains("TextView#2130903041 \"click 5 input=seed hint=Type here\""),
            "unexpected render tree after first click: {tree}"
        );

        session.click(ID_BUTTON).expect("second click");
        assert_eq!(
            session.text_of(ID_LABEL).expect("label text"),
            "click 6 input=seed hint=Type here"
        );
        let root = content_root(&mut session);
        let tree = render_text(&mut session.vm, &root).expect("render text");
        assert!(
            tree.contains("TextView#2130903041 \"click 6 input=seed hint=Type here\""),
            "unexpected render tree after second click: {tree}"
        );
    }
    let log = String::from_utf8(out).expect("utf-8 log");
    assert!(
        log.contains(&format!("I/M3: {INITIAL}")),
        "missing initial log: {log}"
    );
    assert!(
        log.contains("I/M3: click 5 input=seed hint=Type here"),
        "missing first click log: {log}"
    );
    assert!(
        log.contains("I/M3: click 6 input=seed hint=Type here"),
        "missing second click log: {log}"
    );
}
