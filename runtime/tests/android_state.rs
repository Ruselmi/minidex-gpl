// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::android::{AppSession, LifecycleState, SavedValue};
use std::path::{Path, PathBuf};

const ID_LABEL: i32 = 0x7f030001;
const ID_BUTTON: i32 = 0x7f030002;

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/state_demo.apk")
}

#[test]
fn cold_start_renders_fresh_activity_and_increments() {
    let mut out: Vec<u8> = Vec::new();
    {
        let mut session = AppSession::launch(&fixture(), &mut out).expect("launch state demo");
        assert_eq!(session.manifest.package, "com.example.statedemo");
        assert_eq!(session.lifecycle_state(), LifecycleState::Resumed);
        assert_eq!(session.text_of(ID_LABEL).unwrap(), "State Demo");
        assert_eq!(session.text_of(ID_BUTTON).unwrap(), "Increment");
        session.click(ID_BUTTON).unwrap();
        assert_eq!(session.text_of(ID_LABEL).unwrap(), "clicked 1");
        session.click(ID_BUTTON).unwrap();
        assert_eq!(session.text_of(ID_LABEL).unwrap(), "clicked 2");
    }
    let log = String::from_utf8(out).unwrap();
    // launch() keeps the historical host behaviour of passing an empty,
    // non-null Bundle to onCreate, so the activity sees empty saved values.
    assert!(
        log.contains("I/StateDemo: restored counter=0 note=fresh bumped=false stamp=0"),
        "{log}"
    );
    assert!(log.contains("I/StateDemo: clicked 1"), "{log}");
    assert!(log.contains("I/StateDemo: clicked 2"), "{log}");
}

#[test]
fn saved_state_restores_across_two_separate_vm_instances() {
    let mut first_out: Vec<u8> = Vec::new();
    let saved = {
        let mut session = AppSession::launch(&fixture(), &mut first_out).expect("launch state demo");
        session.click(ID_BUTTON).unwrap();
        session.click(ID_BUTTON).unwrap();
        assert_eq!(session.text_of(ID_LABEL).unwrap(), "clicked 2");
        let saved = session.save_state().expect("save state");
        session.pause().unwrap();
        session.destroy().unwrap();
        assert_eq!(session.lifecycle_state(), LifecycleState::Destroyed);
        assert!(session.save_state().is_err());
        saved
    };
    let first_log = String::from_utf8(first_out).unwrap();
    assert!(
        first_log.contains("I/StateDemo: saved counter=2 note=clicked 2"),
        "{first_log}"
    );
    assert!(first_log.contains("I/StateDemo: onDestroy counter=2"), "{first_log}");

    assert_eq!(saved.get("counter"), Some(&SavedValue::Int(2)));
    assert_eq!(saved.get("note").and_then(|v| v.as_str()), Some("clicked 2"));
    assert_eq!(saved.get("bumped").and_then(|v| v.as_bool()), Some(true));
    assert_eq!(saved.get("stamp").and_then(|v| v.as_long()), Some(102));
    assert_eq!(saved.len(), 5);
    let meta = saved
        .get("meta")
        .and_then(|v| v.as_bundle())
        .expect("nested bundle");
    assert_eq!(meta.get("tag").and_then(|v| v.as_str()), Some("nested"));
    assert_eq!(meta.get("level").and_then(|v| v.as_int()), Some(2));

    let restore_input = saved.clone();
    drop(saved);
    let mut second_out: Vec<u8> = Vec::new();
    {
        let mut session = AppSession::launch_with_state(&fixture(), &mut second_out, Some(restore_input))
            .expect("relaunch with saved state");
        assert_eq!(session.lifecycle_state(), LifecycleState::Resumed);
        assert_eq!(session.text_of(ID_LABEL).unwrap(), "clicked 2");
        // The counter also came back, so the next click continues at 3.
        session.click(ID_BUTTON).unwrap();
        assert_eq!(session.text_of(ID_LABEL).unwrap(), "clicked 3");
    }
    let second_log = String::from_utf8(second_out).unwrap();
    assert!(
        second_log.contains("I/StateDemo: meta=nested:2"),
        "{second_log}"
    );
    assert!(
        second_log.contains(
            "I/StateDemo: restored counter=2 note=clicked 2 bumped=true stamp=102"
        ),
        "{second_log}"
    );
}

#[test]
fn launch_with_state_none_is_a_true_cold_start() {
    let mut out: Vec<u8> = Vec::new();
    {
        let mut session =
            AppSession::launch_with_state(&fixture(), &mut out, None).expect("cold start");
        assert_eq!(session.text_of(ID_LABEL).unwrap(), "State Demo");
        session.click(ID_BUTTON).unwrap();
        assert_eq!(session.text_of(ID_LABEL).unwrap(), "clicked 1");
    }
    let log = String::from_utf8(out).unwrap();
    assert!(log.contains("I/StateDemo: cold start"), "{log}");
    assert!(
        !log.contains("I/StateDemo: restored"),
        "None saved state must not restore anything: {log}"
    );
}
