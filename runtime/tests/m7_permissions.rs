// SPDX-License-Identifier: GPL-3.0-or-later
//! M7.5 integration tests: runtime permissions, request registry, persistence
//! and notifications through the public `minidex_runtime::permissions` API.

use minidex_runtime::permissions::*;

const MANIFEST_XML: &str = r#"
<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="com.example.demo">
    <uses-permission android:name="android.permission.INTERNET"/>
    <uses-permission android:name="android.permission.CAMERA"/>
    <uses-permission android:name="android.permission.RECORD_AUDIO"/>
    <uses-permission android:name="android.permission.POST_NOTIFICATIONS"/>
    <uses-permission android:name="android.permission.ACCESS_FINE_LOCATION"/>
    <uses-permission android:name="android.permission.READ_CONTACTS"/>
    <application android:name=".DemoApp"/>
</manifest>
"#;

#[test]
fn manifest_permissions_split_into_runtime_and_normal() {
    let manifest = ManifestPermissions::parse(MANIFEST_XML);
    assert_eq!(manifest.requested().len(), 6);
    assert_eq!(manifest.normal(), vec!["android.permission.INTERNET"]);
    assert_eq!(manifest.dangerous().len(), 5);
    assert!(manifest.requires_runtime_grant("CAMERA"));
    assert!(manifest.requires_runtime_grant("POST_NOTIFICATIONS"));
    assert!(!manifest.requires_runtime_grant("INTERNET"));
    assert!(!manifest.requires_runtime_grant("READ_SMS"));

    assert!(is_dangerous_permission("CAMERA"));
    assert!(is_dangerous_permission("ACCESS_FINE_LOCATION"));
    assert!(is_dangerous_permission("RECORD_AUDIO"));
    assert!(is_dangerous_permission("POST_NOTIFICATIONS"));
    assert!(is_dangerous_permission("READ_EXTERNAL_STORAGE"));
    assert!(!is_dangerous_permission("INTERNET"));
    assert!(is_normal_permission("INTERNET"));
    assert!(is_normal_permission("VIBRATE"));
    assert_eq!(permission_group("RECORD_AUDIO"), Some("microphone"));
}

#[test]
fn runtime_request_grant_deny_rationale_and_callback() {
    let manifest = ManifestPermissions::parse(MANIFEST_XML);
    let mut ctrl = PermissionController::for_package("com.example.demo");
    ctrl.install_package("com.example.demo", &manifest);

    // Normal permission is granted at install; dangerous ones start denied.
    assert_eq!(ctrl.check_self_permission("INTERNET"), PERMISSION_GRANTED);
    assert_eq!(ctrl.check_self_permission("CAMERA"), PERMISSION_DENIED);
    assert_eq!(ctrl.check_permission("com.example.demo", "CAMERA"), PERMISSION_DENIED);

    let req = ctrl
        .start_request(
            "com.example.demo",
            &["CAMERA".into(), "RECORD_AUDIO".into()],
            &manifest,
        )
        .unwrap();
    assert_eq!(req.request_id, 1);
    assert_eq!(ctrl.requests.pending_count(), 1);

    let result = ctrl.deliver_decision(req.request_id, &[true, false]).unwrap();
    assert_eq!(result.results.len(), 2);
    assert!(result.granted("CAMERA"));
    assert!(!result.granted("RECORD_AUDIO"));
    assert_eq!(ctrl.check_self_permission("CAMERA"), PERMISSION_GRANTED);
    assert!(ctrl.should_show_request_permission_rationale("com.example.demo", "RECORD_AUDIO"));
    assert!(!ctrl.should_show_request_permission_rationale("com.example.demo", "CAMERA"));
    assert_eq!(ctrl.take_result(req.request_id).unwrap().results.len(), 2);
    assert!(ctrl.take_result(req.request_id).is_none());

    // Second denial puts the permission into don't-ask-again.
    let req2 = ctrl
        .start_request("com.example.demo", &["RECORD_AUDIO".into()], &manifest)
        .unwrap();
    assert_eq!(req2.request_id, 2);
    ctrl.deliver_decision(req2.request_id, &[false]).unwrap();
    assert!(!ctrl.should_show_request_permission_rationale("com.example.demo", "RECORD_AUDIO"));
    let rec = ctrl.store.record("com.example.demo", "RECORD_AUDIO").unwrap();
    assert_eq!(rec.denial_count, 2);
    assert!(rec.permanently_denied);

    // Undeclared and non-runtime permissions are rejected.
    assert_eq!(
        ctrl.start_request("com.example.demo", &["READ_SMS".into()], &manifest),
        Err(PermissionError::NotDeclared("android.permission.READ_SMS".into()))
    );
    assert_eq!(
        ctrl.start_request("com.example.demo", &["INTERNET".into()], &manifest),
        Err(PermissionError::NotRequestable("android.permission.INTERNET".into()))
    );
}

#[test]
fn grants_persist_across_restart_via_json() {
    let manifest = ManifestPermissions::parse(MANIFEST_XML);
    let mut ctrl = PermissionController::for_package("com.example.demo");
    ctrl.install_package("com.example.demo", &manifest);
    let req = ctrl
        .start_request("com.example.demo", &["CAMERA".into(), "RECORD_AUDIO".into()], &manifest)
        .unwrap();
    ctrl.deliver_decision(req.request_id, &[true, false]).unwrap();
    ctrl.grant("com.example.demo", "POST_NOTIFICATIONS");

    let json = ctrl.store.to_json();
    let restored = PermissionStore::from_json(&json).unwrap();
    assert_eq!(restored, ctrl.store);

    let mut rebooted = PermissionController::for_package("com.example.demo");
    rebooted.store = restored;
    rebooted.install_package("com.example.demo", &manifest);
    assert_eq!(rebooted.check_self_permission("CAMERA"), PERMISSION_GRANTED);
    assert_eq!(rebooted.check_self_permission("POST_NOTIFICATIONS"), PERMISSION_GRANTED);
    assert_eq!(rebooted.check_self_permission("RECORD_AUDIO"), PERMISSION_DENIED);
    assert_eq!(rebooted.check_self_permission("INTERNET"), PERMISSION_GRANTED);
    assert!(rebooted.should_show_request_permission_rationale("com.example.demo", "RECORD_AUDIO"));

    // Revoking is also reflected in a roundtrip.
    rebooted.revoke("com.example.demo", "CAMERA");
    let json2 = rebooted.store.to_json();
    let restored2 = PermissionStore::from_json(&json2).unwrap();
    assert_eq!(restored2.check("com.example.demo", "CAMERA"), PERMISSION_DENIED);
    assert!(PermissionStore::from_json("garbage").is_err());
}

#[test]
fn notification_channel_and_posting_lifecycle() {
    let mut mgr = NotificationManager::new("com.example.demo");

    // Posting without a channel fails (Android 8+ requirement).
    let no_channel = Notification::builder("messages").id(1).title("Hi").build().unwrap();
    assert_eq!(
        mgr.notify(no_channel),
        Err(NotificationError::MissingChannel("messages".into()))
    );

    assert_eq!(
        NotificationChannel::new("", "Messages", IMPORTANCE_DEFAULT),
        Err(ChannelError::EmptyId)
    );
    assert_eq!(
        NotificationChannel::new("messages", "", IMPORTANCE_DEFAULT),
        Err(ChannelError::EmptyName)
    );
    assert_eq!(
        NotificationChannel::new("messages", "Messages", 9),
        Err(ChannelError::InvalidImportance(9))
    );

    let channel = NotificationChannel::new("messages", "Messages", IMPORTANCE_HIGH)
        .unwrap()
        .with_description("Chat messages")
        .with_badge(true);
    mgr.create_notification_channel(channel.clone()).unwrap();
    assert_eq!(mgr.get_notification_channel("messages"), Some(&channel));

    let n = Notification::builder("messages")
        .id(42)
        .title("Alice")
        .text("Dinner?")
        .priority(PRIORITY_HIGH)
        .small_icon("ic_stat_chat")
        .action("Reply", "com.example.demo.REPLY")
        .ongoing(false)
        .auto_cancel(true)
        .when(1_000)
        .build()
        .unwrap();
    mgr.notify(n.clone()).unwrap();
    assert_eq!(mgr.active_count(), 1);
    assert_eq!(mgr.get_active_notification(42), Some(&n));
    assert!(mgr.cancel(42));
    assert!(!mgr.cancel(42));

    // A channel with IMPORTANCE_NONE blocks posting.
    mgr.create_notification_channel(NotificationChannel::new("silent", "Silent", IMPORTANCE_NONE).unwrap())
        .unwrap();
    let blocked = Notification::builder("silent").id(43).title("T").build().unwrap();
    assert_eq!(
        mgr.notify(blocked),
        Err(NotificationError::BlockedChannel("silent".into()))
    );
}

#[test]
fn active_notifications_are_sorted_and_cancel_all_clears() {
    let mut mgr = NotificationManager::new("com.example.demo");
    mgr.create_notification_channel(NotificationChannel::new("alerts", "Alerts", IMPORTANCE_DEFAULT).unwrap())
        .unwrap();
    let items = [
        Notification::builder("alerts").id(10).title("low").priority(PRIORITY_LOW).when(300).build().unwrap(),
        Notification::builder("alerts").id(11).title("high").priority(PRIORITY_HIGH).when(100).build().unwrap(),
        Notification::builder("alerts").id(12).title("def-old").priority(PRIORITY_DEFAULT).when(50).build().unwrap(),
        Notification::builder("alerts").id(13).title("def-new").priority(PRIORITY_DEFAULT).when(90).build().unwrap(),
    ];
    for n in items {
        mgr.notify(n).unwrap();
    }
    let order: Vec<(&str, u32)> = mgr
        .get_active_notifications()
        .iter()
        .map(|n| (n.title.as_str(), n.id))
        .collect();
    assert_eq!(order, vec![("high", 11), ("def-new", 13), ("def-old", 12), ("low", 10)]);
    assert_eq!(mgr.cancel_all(), 4);
    assert_eq!(mgr.active_count(), 0);
}
