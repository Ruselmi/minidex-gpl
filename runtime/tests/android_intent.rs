// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::android::{AppSession, ExtraValue, IntentExtras};
use std::path::{Path, PathBuf};

const ID_LABEL: i32 = 0x7f030001;

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/intent_demo.apk")
}

#[test]
fn launch_with_intent_delivers_string_extra_to_get_intent() {
    let mut extras = IntentExtras::new();
    extras
        .put_string("name", "Ada")
        .put_int("count", 7)
        .put_bool("flag", true)
        .put_long("stamp", 42);
    assert_eq!(extras.len(), 4);
    assert_eq!(extras.get("name"), Some(&ExtraValue::String("Ada".into())));
    assert_eq!(extras.get("count"), Some(&ExtraValue::Int(7)));
    assert_eq!(extras.get("flag"), Some(&ExtraValue::Bool(true)));
    assert_eq!(extras.get("stamp"), Some(&ExtraValue::Long(42)));

    let mut out: Vec<u8> = Vec::new();
    {
        let mut session = AppSession::launch_with_intent(&fixture(), &mut out, extras)
            .expect("launch intent demo");
        assert_eq!(session.manifest.package, "com.example.intentdemo");
        assert_eq!(session.text_of(ID_LABEL).unwrap(), "Hello, Ada");
    }
    let log = String::from_utf8(out).unwrap();
    assert!(log.contains("I/IntentDemo: name=Ada"), "{log}");
}

#[test]
fn launch_without_extras_sees_missing_name() {
    let mut out: Vec<u8> = Vec::new();
    {
        let mut session = AppSession::launch(&fixture(), &mut out).expect("launch intent demo");
        assert_eq!(session.text_of(ID_LABEL).unwrap(), "no name");
    }
    let log = String::from_utf8(out).unwrap();
    assert!(log.contains("I/IntentDemo: name="), "{log}");
    assert!(!log.contains("Ada"), "{log}");
}

#[test]
fn launch_with_empty_intent_keeps_default_intent_behaviour() {
    let mut out: Vec<u8> = Vec::new();
    let extras = IntentExtras::new();
    assert!(extras.is_empty());
    {
        let mut session = AppSession::launch_with_intent(&fixture(), &mut out, extras)
            .expect("launch intent demo");
        assert_eq!(session.text_of(ID_LABEL).unwrap(), "no name");
    }
}
