// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::android::AppSession;
use std::path::Path;

#[test]
fn launches_demo_apk_clicks_button_and_drives_lifecycle() {
    let path = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/demo.apk"
    ));
    let mut out: Vec<u8> = Vec::new();
    {
        let mut session = AppSession::launch(path, &mut out).expect("launch demo apk");
        assert_eq!(session.manifest.package, "com.example.demo");
        assert_eq!(session.text_of(1001).unwrap(), "Hello from minidex");
        session.click(1002).unwrap();
        assert_eq!(session.text_of(1001).unwrap(), "clicked 1");
        session.click(1002).unwrap();
        assert_eq!(session.text_of(1001).unwrap(), "clicked 2");
        session.pause().unwrap();
        session.destroy().unwrap();
    }
    let log = String::from_utf8(out).unwrap();
    assert!(log.contains("I/Demo: onCreate"), "{log}");
    assert!(log.contains("I/Toast: launched"), "{log}");
    assert!(log.contains("I/Demo: onStart"), "{log}");
    assert!(log.contains("I/Demo: onResume"), "{log}");
    assert!(log.contains("I/Demo: clicked 1"), "{log}");
    assert!(log.contains("I/Demo: clicked 2"), "{log}");
}
