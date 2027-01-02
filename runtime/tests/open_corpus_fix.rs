// SPDX-License-Identifier: GPL-3.0-or-later
//! Regression tests for the six real F-Droid APKs in
//! `tests/fixtures/open_*.apk` (see `notes/m7-real-apks.md` and
//! `notes/real-apks-next.md`).
//!
//! Each app must launch its launcher Activity and render a view tree:
//! - `open_red_screen` looks up `android.R.id.content` after `setContentView`
//! - `open_signboard` drives a custom View with `setKeepScreenOn`,
//!   `Rect.intersects`, `Theme.resolveAttribute` and `EditText.getText`
//! - `open_badpixels` builds a `GestureDetector`
//! - `open_bizzle` inflates a form layout with SeekBar/EditText
//! - `open_textlauncher` is a trampoline Activity that `startActivity`s the
//!   real launcher screen
//! - `open_fileexplorer` branches on `getIntent().getAction()` and inflates
//!   dialog layouts via `Dialog.setContentView(int)`
use minidex_runtime::android::AppSession;
use minidex_runtime::render::render_text;
use minidex_runtime::vm::Value;
use std::path::{Path, PathBuf};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn content_root(session: &mut AppSession) -> Value {
    session
        .vm
        .get_object_field(
            &session.activity,
            "Landroid/app/Activity;->contentView:Landroid/view/View;",
        )
        .or_else(|| session.vm.get_object_field(&session.activity, "contentView"))
        .expect("activity contentView")
}

fn launch_tree(apk: &str) -> (String, String) {
    let mut out = Vec::new();
    let mut session = match AppSession::launch(&fixture(apk), &mut out) {
        Ok(s) => s,
        Err(e) => panic!("launch {apk} failed: {e}"),
    };
    let root = content_root(&mut session);
    let tree = render_text(&mut session.vm, &root)
        .unwrap_or_else(|e| panic!("render {apk} failed: {e}"));
    (tree, session.activity_class.clone())
}

#[test]
fn launcher_intent_is_action_main_with_launcher_category() {
    let mut out = Vec::new();
    let mut session = AppSession::launch(&fixture("intent_demo.apk"), &mut out).expect("launch");
    let intent = session
        .vm
        .call_method(
            &session.activity_class,
            "getIntent",
            "()Landroid/content/Intent;",
            &[session.activity.clone()],
        )
        .expect("getIntent")
        .expect("intent");
    let action = session
        .vm
        .call_method(
            "Landroid/content/Intent;",
            "getAction",
            "()Ljava/lang/String;",
            &[intent.clone()],
        )
        .expect("getAction")
        .expect("action");
    assert_eq!(
        session.vm.value_text(&action),
        "android.intent.action.MAIN",
        "default launch intent must carry ACTION_MAIN"
    );
    let category = session.vm.new_string("android.intent.category.LAUNCHER");
    let has = session
        .vm
        .call_method(
            "Landroid/content/Intent;",
            "hasCategory",
            "(Ljava/lang/String;)Z",
            &[intent, category],
        )
        .expect("hasCategory")
        .expect("hasCategory result");
    assert!(
        matches!(has, Value::Int(i) if i != 0),
        "default launch intent must carry CATEGORY_LAUNCHER"
    );
}

#[test]
fn uncaught_exception_reports_java_stack_frames() {
    let mut out: Vec<u8> = Vec::new();
    let err = match AppSession::launch(&fixture("edge_throw.apk"), &mut out) {
        Ok(_) => panic!("launch should fail when onCreate throws"),
        Err(e) => e,
    };
    assert!(err.contains("uncaught exception"), "{err}");
    assert!(
        err.contains("\n\tat "),
        "expected Java stack frames in the launch error, got:\n{err}"
    );
    assert!(
        err.contains("onCreate(Unknown Source)"),
        "expected onCreate frame, got:\n{err}"
    );
}

#[test]
fn red_screen_launches_and_finds_android_content_id() {
    let mut out = Vec::new();
    let mut session =
        AppSession::launch(&fixture("open_red_screen.apk"), &mut out).expect("launch red_screen");
    assert!(
        session.find_view(0x0102_0002).is_ok(),
        "android.R.id.content must resolve to the activity content view"
    );
    let root = content_root(&mut session);
    let tree = render_text(&mut session.vm, &root).expect("render red_screen");
    assert!(tree.contains("LinearLayout"), "{tree}");
}

#[test]
fn signboard_launches_with_custom_view() {
    let (tree, _) = launch_tree("open_signboard.apk");
    assert!(tree.contains("Long-press to edit"), "{tree}");
}

#[test]
fn badpixels_launches_with_gesture_detector() {
    let (tree, _) = launch_tree("open_badpixels.apk");
    assert!(tree.contains("Bad Pixels"), "{tree}");
}

#[test]
fn bizzle_launches_form_layout() {
    let (tree, _) = launch_tree("open_bizzle.apk");
    assert!(tree.contains("EditText"), "{tree}");
    assert!(tree.contains("Write here."), "{tree}");
}

#[test]
fn textlauncher_follows_trampoline_start_activity() {
    let (tree, activity_class) = launch_tree("open_textlauncher.apk");
    assert_eq!(activity_class, "Lademar/textlauncher/Activity;");
    assert!(tree.contains("ListView"), "{tree}");
    assert!(tree.contains("Filter apps"), "{tree}");
}

#[test]
fn fileexplorer_launches_with_main_intent_and_dialogs() {
    let (tree, _) = launch_tree("open_fileexplorer.apk");
    assert!(tree.contains("RelativeLayout"), "{tree}");
    assert!(tree.contains("ScrollView"), "{tree}");
}
