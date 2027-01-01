// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::android::AppSession;
use std::path::{Path, PathBuf};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

#[test]
fn activity_throwing_in_oncreate_surfaces_error() {
    let path = fixture("edge_throw.apk");
    let mut out: Vec<u8> = Vec::new();
    let err = match AppSession::launch(&path, &mut out) {
        Ok(_) => panic!("launch should fail when onCreate throws"),
        Err(e) => e,
    };
    assert!(
        err.contains("uncaught exception") && err.contains("IllegalArgumentException"),
        "expected uncaught IllegalArgumentException, got: {err}"
    );
    let log = String::from_utf8_lossy(&out);
    assert!(log.contains("I/EdgeThrow: onCreate"), "{log}");
}

#[test]
fn apk_without_launcher_activity_is_rejected() {
    let path = fixture("edge_nolauncher.apk");
    let mut out: Vec<u8> = Vec::new();
    let err = match AppSession::launch(&path, &mut out) {
        Ok(_) => panic!("launch should fail without MAIN/LAUNCHER"),
        Err(e) => e,
    };
    assert!(
        err.contains("no MAIN/LAUNCHER activity"),
        "unexpected error: {err}"
    );
    assert!(String::from_utf8_lossy(&out).is_empty());
}

#[test]
fn multidex_app_resolves_helper_from_classes2() {
    let path = fixture("edge_multidex.apk");
    let mut out: Vec<u8> = Vec::new();
    {
        let session = AppSession::launch(&path, &mut out).expect("launch multidex apk");
        assert_eq!(session.manifest.package, "com.example.multidex");
        assert_eq!(session.manifest.main_activity.as_deref(), Some("com.example.multidex.MainActivity"));
    }
    let log = String::from_utf8(out).unwrap();
    assert!(log.contains("I/MultiDex: helper-ok"), "{log}");
}

#[test]
fn saved_instance_state_bundle_round_trips() {
    let path = fixture("edge_state.apk");
    let mut out: Vec<u8> = Vec::new();
    {
        let _session = AppSession::launch(&path, &mut out).expect("launch state apk");
    }
    let log = String::from_utf8(out).unwrap();
    assert!(log.contains("I/EdgeState: saved-null=false"), "{log}");
    assert!(log.contains("I/EdgeState: roundtrip=value"), "{log}");
}
