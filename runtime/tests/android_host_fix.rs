// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::android::{AppSession, LifecycleState};
use minidex_runtime::vm::Value;
use std::path::{Path, PathBuf};
use std::rc::Rc;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

#[test]
fn launch_error_includes_exception_class_and_message() {
    let path = fixture("edge_throw.apk");
    let mut out: Vec<u8> = Vec::new();
    let err = match AppSession::launch(&path, &mut out) {
        Ok(_) => panic!("launch should fail when onCreate throws"),
        Err(e) => e,
    };
    assert!(
        err.contains("uncaught exception"),
        "expected uncaught exception, got: {err}"
    );
    assert!(
        err.contains("IllegalArgumentException"),
        "expected exception class, got: {err}"
    );
    assert!(err.contains("boom"), "expected detailMessage, got: {err}");
    let log = String::from_utf8_lossy(&out);
    assert!(log.contains("I/EdgeThrow: onCreate"), "{log}");
}

#[test]
fn nullable_saved_instance_state_on_cold_start() {
    let mut out: Vec<u8> = Vec::new();
    {
        let mut session =
            AppSession::launch_with_state(&fixture("demo.apk"), &mut out, None).expect("launch");
        assert_eq!(session.lifecycle_state(), LifecycleState::Resumed);
        assert_eq!(session.text_of(1001).unwrap(), "Hello from minidex");
    }

    let mut state_out: Vec<u8> = Vec::new();
    let _ = AppSession::launch_with_state(&fixture("edge_state.apk"), &mut state_out, None);
    let log = String::from_utf8_lossy(&state_out);
    assert!(
        log.contains("I/EdgeState: saved-null=true"),
        "expected null savedInstanceState, got: {log}"
    );
}

#[test]
fn saved_state_round_trips_through_save_state_and_launch_with_state() {
    let mut first_out: Vec<u8> = Vec::new();
    let bundle = {
        let mut session = AppSession::launch(&fixture("edge_state.apk"), &mut first_out)
            .expect("launch state apk");
        let bundle = session.save_state().expect("save state");
        session.pause().unwrap();
        session.destroy().unwrap();
        bundle
    };
    let first_log = String::from_utf8_lossy(&first_out);
    assert!(
        first_log.contains("I/EdgeState: onSaveInstanceState"),
        "{first_log}"
    );

    let mut second_out: Vec<u8> = Vec::new();
    {
        let session = AppSession::launch_with_state(
            &fixture("edge_state.apk"),
            &mut second_out,
            Some(bundle),
        )
        .expect("restore state apk");
        assert_eq!(session.lifecycle_state(), LifecycleState::Resumed);
    }
    let second_log = String::from_utf8_lossy(&second_out);
    assert!(
        second_log.contains("I/EdgeState: saved-null=false"),
        "{second_log}"
    );
    assert!(
        second_log.contains("I/EdgeState: roundtrip=value"),
        "{second_log}"
    );
}

#[test]
fn activity_and_views_remain_rooted_across_gc() {
    let path = fixture("demo.apk");
    let mut out: Vec<u8> = Vec::new();
    let mut session = AppSession::launch(&path, &mut out).expect("launch demo apk");
    let view = session.find_view(1001).expect("find view");
    let activity = session.activity.clone();
    session.vm.collect_garbage();
    if let Value::Object(o) = &activity {
        assert!(Rc::strong_count(o) >= 2, "activity root was collected");
    } else {
        panic!("activity is not an object");
    }
    if let Value::Object(o) = &view {
        assert!(Rc::strong_count(o) >= 2, "returned view was not rooted");
    } else {
        panic!("view is not an object");
    }
    assert_eq!(session.text_of(1001).unwrap(), "Hello from minidex");
    session.vm.collect_garbage();
    session.click(1002).unwrap();
    assert_eq!(session.text_of(1001).unwrap(), "clicked 1");
}

#[test]
fn pause_and_destroy_are_idempotent_and_report_state_errors() {
    let path = fixture("demo.apk");
    let mut out: Vec<u8> = Vec::new();
    let mut session = AppSession::launch(&path, &mut out).expect("launch demo apk");
    assert_eq!(session.lifecycle_state(), LifecycleState::Resumed);
    session.pause().expect("first pause");
    assert_eq!(session.lifecycle_state(), LifecycleState::Stopped);
    session.pause().expect("second pause is a no-op");
    session.destroy().expect("first destroy");
    assert_eq!(session.lifecycle_state(), LifecycleState::Destroyed);
    session.destroy().expect("second destroy is a no-op");
    assert!(
        session.pause().is_err(),
        "pausing a destroyed activity should report an error"
    );
    assert!(
        session.find_view(1001).is_err(),
        "view lookup after destroy should report an error"
    );
}

#[test]
fn destroy_without_pause_is_allowed_and_idempotent() {
    let path = fixture("demo.apk");
    let mut out: Vec<u8> = Vec::new();
    let mut session = AppSession::launch(&path, &mut out).expect("launch demo apk");
    session.destroy().expect("destroy from resumed");
    assert_eq!(session.lifecycle_state(), LifecycleState::Destroyed);
    session.destroy().expect("destroy is idempotent");
}
