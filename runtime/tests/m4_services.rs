// SPDX-License-Identifier: GPL-3.0-or-later
//! Host-backed PackageManager / ActivityManager / Display services.
//!
//! Fixture: tests/fixtures/m4_services.apk (scripts/build_m4_services_apk.py),
//! source tests/java_src/m4_services/com/example/m4/ServicesActivity.java.
//! AppSession attaches the APK manifest to the Vm; the early service natives
//! answer from it before the Java stubs run.
use minidex_runtime::android::AppSession;
use std::path::Path;

fn launch() -> (String, Vec<String>) {
    let path = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/m4_services.apk"
    ));
    let mut out: Vec<u8> = Vec::new();
    {
        let session = AppSession::launch(path, &mut out).expect("launch m4_services apk");
        let manifest = session.vm.manifest().expect("manifest attached to vm");
        assert_eq!(manifest.package, "com.example.m4");
        assert_eq!(manifest.version_code, Some(7));
        assert_eq!(manifest.version_name.as_deref(), Some("1.2.3"));
        assert_eq!(manifest.min_sdk, Some(24));
        assert_eq!(manifest.target_sdk, Some(37));
        assert_eq!(manifest.application_label.as_deref(), Some("M4 Services Demo"));
        assert_eq!(
            manifest.main_activity.as_deref(),
            Some("com.example.m4.ServicesActivity")
        );
        assert_eq!(manifest.components.len(), 4);
    }
    let log = String::from_utf8(out).expect("utf-8 log");
    let lines = log.lines().map(|l| l.to_string()).collect();
    (log, lines)
}

fn assert_line(log: &str, expected: &str) {
    assert!(
        log.contains(expected),
        "missing log line `{expected}` in:\n{log}"
    );
}

#[test]
fn package_manager_reports_manifest_metadata() {
    let (log, _) = launch();
    assert_line(
        &log,
        "I/M4: pkg=com.example.m4 vc=7 vn=1.2.3 long=7 min=24 target=37",
    );
    assert_line(
        &log,
        "I/M4: app=com.example.m4 name=com.example.m4 label=M4 Services Demo t=37",
    );
    assert_line(
        &log,
        "I/M4: acts=2 a0=com.example.m4.ServicesActivity a1=com.example.m4.SecondActivity svc=1 rcv=1",
    );
    assert_line(&log, "I/M4: flags=com.example.m4 1.2.3");
    assert_line(&log, "I/M4: ai=com.example.m4 7 1.2.3 true com.example.m4");
    assert_line(&log, "I/M4: label=M4 Services Demo");
}

#[test]
fn launch_intent_and_features_come_from_the_manifest() {
    let (log, _) = launch();
    assert_line(
        &log,
        "I/M4: launch=com.example.m4/com.example.m4.ServicesActivity android.intent.action.MAIN true 268435456",
    );
    assert_line(&log, "I/M4: nolaunch=true");
    assert_line(&log, "I/M4: feat=true false false");
}

#[test]
fn unknown_package_throws_name_not_found() {
    let (log, _) = launch();
    assert_line(
        &log,
        "I/M4: nfe=nfe:com.example.other nfe2=nfe:com.example.other",
    );
    assert!(!log.contains("launch-failed"), "{log}");
}

#[test]
fn activity_manager_reports_host_values() {
    let (log, _) = launch();
    assert_line(&log, "I/M4: lowram=false");
    assert_line(&log, "I/M4: mem=4294967296/2147483648/268435456/false");
    assert_line(&log, "I/M4: procs=1 com.example.m4 imp=100 pkgs=1");
    assert_line(&log, "I/M4: cfg=196610 3 1 1");
}

#[test]
fn display_reports_host_geometry() {
    let (log, _) = launch();
    assert_line(
        &log,
        "I/M4: metrics=1280x720 d=1.0 dpi=160 xdpi=160.0 ydpi=160.0 sc=1.0",
    );
    assert_line(&log, "I/M4: real=1280x720");
    assert_line(&log, "I/M4: size=1280x720");
    assert_line(&log, "I/M4: point=1280x720");
}
