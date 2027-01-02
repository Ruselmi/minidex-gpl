// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests for the M8 native Android service/HAL layer.

use minidex_m8::arm64_jit::Arm64CpuState;
use minidex_m8::memory::{GuestMemory, PROT_READ, PROT_WRITE};
use minidex_m8::native_services::*;
use std::collections::BTreeSet;

fn app_package() -> PackageRecord {
    PackageRecord::new("com.example.app", 42, "1.4.2")
        .with_label("Example App")
        .with_installer("com.android.vending")
        .with_target_sdk(35)
        .with_permissions(&[
            "android.permission.INTERNET",
            "android.permission.ACCESS_FINE_LOCATION",
        ])
        .with_activity(
            "com.example.app.MainActivity",
            true,
            vec![IntentFilter::new()
                .add_action(ACTION_MAIN)
                .add_category(CATEGORY_LAUNCHER)
                .add_category(CATEGORY_DEFAULT)],
        )
        .with_activity(
            "com.example.app.ShareActivity",
            true,
            vec![IntentFilter::new()
                .add_action(ACTION_SEND)
                .add_category(CATEGORY_DEFAULT)
                .add_mime_type("text/plain")],
        )
        .with_activity(
            "com.example.app.InternalActivity",
            false,
            vec![IntentFilter::new().add_action("com.example.app.OPEN")],
        )
        .with_activity(
            "com.example.app.NoDefaultActivity",
            true,
            vec![IntentFilter::new()
                .add_action(ACTION_VIEW)
                .add_scheme("https")
                .add_mime_type("text/html")],
        )
        .with_service(
            "com.example.app.SyncService",
            true,
            vec![IntentFilter::new().add_action("com.example.app.action.SYNC")],
        )
        .with_receiver(
            "com.example.app.PingReceiver",
            true,
            vec![IntentFilter::new().add_action("com.example.app.action.PING")],
        )
}

fn gallery_package() -> PackageRecord {
    PackageRecord::new("com.example.gallery", 7, "0.7")
        .with_label("Gallery")
        .with_activity(
            "com.example.gallery.ViewActivity",
            true,
            vec![IntentFilter::new()
                .add_action(ACTION_VIEW)
                .add_category(CATEGORY_DEFAULT)
                .add_scheme("content")
                .add_mime_type("image/*")
                .with_priority(5)],
        )
        .with_activity(
            "com.example.gallery.HighPriorityViewActivity",
            true,
            vec![IntentFilter::new()
                .add_action(ACTION_VIEW)
                .add_category(CATEGORY_DEFAULT)
                .add_scheme("content")
                .add_mime_type("image/*")
                .with_priority(50)],
        )
}

#[test]
fn package_manager_records_features_and_permissions() {
    let mut state = NativeServicesState::new();
    let pm = &mut state.packages;

    assert!(pm.install(app_package()));
    assert!(pm.install(gallery_package()));
    assert_eq!(pm.count(), 2);
    assert_eq!(
        pm.package_names(),
        vec!["com.example.app", "com.example.gallery"]
    );

    let app = pm.get("com.example.app").unwrap();
    assert_eq!(app.version_code, 42);
    assert_eq!(app.version_name, "1.4.2");
    assert_eq!(app.label, "Example App");
    assert_eq!(app.installer, "com.android.vending");
    assert_eq!(app.target_sdk, 35);
    assert_eq!(app.uid, 10_000);
    assert_eq!(pm.get("com.example.gallery").unwrap().uid, 10_001);
    assert!(
        app.component("com.example.app.MainActivity")
            .unwrap()
            .exported
    );
    assert!(
        !app.component("com.example.app.InternalActivity")
            .unwrap()
            .exported
    );
    assert_eq!(app.components_of(ComponentKind::Service).count(), 1);
    assert_eq!(app.components_of(ComponentKind::Receiver).count(), 1);

    // Reinstalling replaces the record but is not a new package.
    assert!(!pm.install(PackageRecord::new("com.example.app", 43, "1.4.3")));
    assert_eq!(pm.get("com.example.app").unwrap().version_code, 43);
    assert!(!pm.install(app_package()));
    assert_eq!(pm.get("com.example.app").unwrap().version_code, 42);

    // System features.
    assert!(pm.has_system_feature("android.hardware.wifi"));
    assert!(!pm.has_system_feature("android.hardware.nfc"));
    pm.add_system_feature("android.hardware.nfc");
    assert!(pm.has_system_feature("android.hardware.nfc"));
    pm.set_system_features(&["android.hardware.touchscreen"]);
    assert!(pm.has_system_feature("android.hardware.touchscreen"));
    assert!(!pm.has_system_feature("android.hardware.wifi"));

    // Permissions.
    assert_eq!(
        pm.check_permission("android.permission.INTERNET", "com.example.app"),
        PERMISSION_GRANTED
    );
    assert_eq!(
        pm.check_permission("android.permission.CAMERA", "com.example.app"),
        PERMISSION_DENIED
    );
    assert_eq!(
        pm.check_permission("android.permission.INTERNET", "com.example.missing"),
        PERMISSION_DENIED
    );
    assert!(pm.revoke_permission("android.permission.INTERNET", "com.example.app"));
    assert_eq!(
        pm.check_permission("android.permission.INTERNET", "com.example.app"),
        PERMISSION_DENIED
    );
    assert!(pm.grant_permission("android.permission.INTERNET", "com.example.app"));
    assert_eq!(
        pm.check_permission("android.permission.INTERNET", "com.example.app"),
        PERMISSION_GRANTED
    );
    assert!(!pm.grant_permission("android.permission.CAMERA", "com.example.app"));
    assert!(!pm.grant_permission("android.permission.INTERNET", "com.example.missing"));

    // Uninstall.
    let removed = pm.uninstall("com.example.gallery").unwrap();
    assert_eq!(removed.package_name, "com.example.gallery");
    assert!(!pm.contains("com.example.gallery"));
    assert_eq!(pm.count(), 1);
}

#[test]
fn intent_resolution_explicit_implicit_and_priority() {
    let mut state = NativeServicesState::new();
    state.packages.install(app_package());
    state.packages.install(gallery_package());

    // Explicit component resolution, including ".Class" expansion.
    let explicit = Intent::new().with_component("com.example.app", ".MainActivity");
    let resolved = state.resolve_activity(&explicit).unwrap();
    assert_eq!(resolved.package, "com.example.app");
    assert_eq!(resolved.class, "com.example.app.MainActivity");
    assert_eq!(resolved.kind, ComponentKind::Activity);
    assert_eq!(
        resolved.flatten(),
        "com.example.app/com.example.app.MainActivity"
    );
    assert_eq!(
        resolved.component_name(),
        ComponentName::parse("com.example.app/com.example.app.MainActivity").unwrap()
    );
    assert_eq!(
        resolved.component_name().flatten(),
        "com.example.app/com.example.app.MainActivity"
    );

    // Unknown component or wrong component kind does not resolve.
    assert!(state
        .resolve_activity(&Intent::new().with_component("com.example.app", ".Nope"))
        .is_none());
    assert!(state
        .packages
        .resolve(
            &Intent::new().with_component("com.example.app", ".SyncService"),
            ComponentKind::Activity
        )
        .is_none());
    // Explicit component is reachable even when not exported.
    assert_eq!(
        state
            .resolve_activity(&Intent::new().with_component("com.example.app", ".InternalActivity"))
            .unwrap()
            .class,
        "com.example.app.InternalActivity"
    );

    // Launcher intent -> MainActivity; an unknown category filters it out.
    let launcher = Intent::new()
        .with_action(ACTION_MAIN)
        .with_category(CATEGORY_LAUNCHER);
    assert_eq!(
        state.resolve_activity(&launcher).unwrap().class,
        "com.example.app.MainActivity"
    );
    let browsable = Intent::new()
        .with_action(ACTION_MAIN)
        .with_category("android.intent.category.BROWSABLE");
    assert!(state.resolve_activity(&browsable).is_none());

    // SEND text/plain -> ShareActivity; a mismatched MIME type resolves nothing.
    let send = Intent::new()
        .with_action(ACTION_SEND)
        .with_type("text/plain");
    assert_eq!(
        state.resolve_activity(&send).unwrap().class,
        "com.example.app.ShareActivity"
    );
    let send_image = Intent::new()
        .with_action(ACTION_SEND)
        .with_type("image/png");
    assert!(state.resolve_activity(&send_image).is_none());

    // VIEW content:// image/png -> highest-priority gallery activity wins.
    let view = Intent::new()
        .with_action(ACTION_VIEW)
        .with_data("content://media/external/images/1")
        .with_type("image/png");
    assert_eq!(
        state.resolve_activity(&view).unwrap().class,
        "com.example.gallery.HighPriorityViewActivity"
    );
    let all = state.resolve_activity_all(&view);
    let classes: Vec<&str> = all.iter().map(|c| c.class.as_str()).collect();
    assert_eq!(
        classes,
        vec![
            "com.example.gallery.HighPriorityViewActivity",
            "com.example.gallery.ViewActivity"
        ]
    );

    // Data scheme mismatch: gallery only handles content://, app only https.
    let https = Intent::new()
        .with_action(ACTION_VIEW)
        .with_data("https://example.com/x.png")
        .with_type("image/png");
    assert!(state.resolve_activity(&https).is_none());

    // Unexported components are invisible to implicit intents.
    let open = Intent::new().with_action("com.example.app.OPEN");
    assert!(state.resolve_activity(&open).is_none());

    // Package restriction narrows implicit resolution.
    let scoped_app = Intent::new()
        .with_action(ACTION_VIEW)
        .with_data("content://x/1")
        .with_type("image/png")
        .with_package("com.example.app");
    assert!(state.resolve_activity(&scoped_app).is_none());
    let scoped_gallery = Intent::new()
        .with_action(ACTION_VIEW)
        .with_data("content://x/1")
        .with_type("image/png")
        .with_package("com.example.gallery");
    assert_eq!(
        state.resolve_activity(&scoped_gallery).unwrap().package,
        "com.example.gallery"
    );

    // MATCH_DEFAULT_ONLY requires CATEGORY_DEFAULT on the matched filter.
    let web = Intent::new()
        .with_action(ACTION_VIEW)
        .with_data("https://example.com")
        .with_type("text/html");
    assert_eq!(
        state.resolve_activity(&web).unwrap().class,
        "com.example.app.NoDefaultActivity"
    );
    let web_default_only = web.clone().with_flag(MATCH_DEFAULT_ONLY);
    assert!(state.resolve_activity(&web_default_only).is_none());
}

#[test]
fn start_activity_records_success_and_failure() {
    let mut state = NativeServicesState::new();
    state.packages.install(app_package());
    state.packages.install(gallery_package());

    let started = state.start_activity(
        Intent::new()
            .with_action(ACTION_MAIN)
            .with_category(CATEGORY_LAUNCHER),
    );
    assert_eq!(started.unwrap().class, "com.example.app.MainActivity");
    assert_eq!(state.activities.launches().len(), 1);
    let launch = state.activities.last_launch().unwrap();
    assert!(launch.started);
    assert_eq!(launch.intent.action.as_deref(), Some(ACTION_MAIN));
    assert_eq!(launch.resolved.as_ref().unwrap().package, "com.example.app");

    let failed = state.start_activity(Intent::new().with_action("com.example.app.NO_SUCH_ACTION"));
    assert!(failed.is_none());
    assert_eq!(state.activities.launches().len(), 2);
    let launch = state.activities.last_launch().unwrap();
    assert!(!launch.started);
    assert!(launch.resolved.is_none());
}

#[test]
fn broadcast_dispatch_queue_and_dynamic_registration() {
    let mut state = NativeServicesState::new();
    state.packages.install(app_package());

    let ping = Intent::new().with_action("com.example.app.action.PING");
    assert_eq!(state.send_broadcast(&ping), 1);
    assert_eq!(state.broadcasts.queue_len(), 1);
    let delivery = state.next_broadcast().unwrap();
    assert_eq!(
        delivery.receiver,
        ReceiverTarget::Static {
            package: "com.example.app".to_string(),
            class: "com.example.app.PingReceiver".to_string(),
        }
    );
    assert_eq!(
        delivery.receiver.label(),
        "com.example.app/com.example.app.PingReceiver"
    );
    assert_eq!(
        delivery.intent.action.as_deref(),
        Some("com.example.app.action.PING")
    );
    assert!(delivery.ordered_id.is_none());
    assert!(state.next_broadcast().is_none());

    // Non-matching broadcast queues nothing.
    assert_eq!(
        state.send_broadcast(&Intent::new().with_action("com.example.app.action.OTHER")),
        0
    );
    assert_eq!(state.broadcasts.queue_len(), 0);

    // Dynamic registration joins the static receiver; static comes first.
    let filter = IntentFilter::new()
        .add_action("com.example.app.action.PING")
        .with_priority(10);
    let reg = state.register_receiver("com.example.app.DynamicPing", vec![filter]);
    assert_eq!(state.send_broadcast(&ping), 2);
    let first = state.next_broadcast().unwrap();
    assert_eq!(
        first.receiver.label(),
        "com.example.app/com.example.app.PingReceiver"
    );
    let second = state.next_broadcast().unwrap();
    assert_eq!(
        second.receiver,
        ReceiverTarget::Dynamic {
            handle: reg,
            class: "com.example.app.DynamicPing".to_string(),
        }
    );
    assert!(state.unregister_receiver(reg));
    assert!(!state.unregister_receiver(reg));
    assert_eq!(state.send_broadcast(&ping), 1);
    state.next_broadcast().unwrap();
    assert!(state.next_broadcast().is_none());
}

#[test]
fn ordered_broadcast_priority_result_and_abort() {
    let mut state = NativeServicesState::new();
    state.packages.install(app_package());
    let low = state.register_receiver(
        "com.example.LowReceiver",
        vec![IntentFilter::new()
            .add_action("com.example.action.ORDERED")
            .with_priority(1)],
    );
    let high = state.register_receiver(
        "com.example.HighReceiver",
        vec![IntentFilter::new()
            .add_action("com.example.action.ORDERED")
            .with_priority(100)],
    );
    let intent = Intent::new().with_action("com.example.action.ORDERED");

    let id = state.send_ordered_broadcast(&intent);
    assert_eq!(state.broadcasts.queue_len(), 2);
    let first = state.next_broadcast().unwrap();
    assert_eq!(
        first.receiver,
        ReceiverTarget::Dynamic {
            handle: high,
            class: "com.example.HighReceiver".to_string(),
        }
    );
    assert_eq!(first.ordered_id, Some(id));
    assert!(state.set_broadcast_result(id, 42, Some("high")));
    let ordered = state.broadcasts.ordered(id).unwrap();
    assert_eq!(ordered.result_code, 42);
    assert_eq!(ordered.result_data.as_deref(), Some("high"));
    assert!(!ordered.aborted);
    assert!(!ordered.finished);
    assert_eq!(ordered.remaining, 1);

    // Aborting skips the remaining low-priority receiver.
    assert!(state.abort_broadcast(id));
    assert!(state.broadcasts.ordered(id).unwrap().aborted);
    assert_eq!(state.broadcasts.queue_len(), 0);
    assert!(state.next_broadcast().is_none());

    // Without abort both receivers see the broadcast in priority order.
    let id = state.send_ordered_broadcast(&intent);
    let first = state.next_broadcast().unwrap();
    assert_eq!(
        first.receiver,
        ReceiverTarget::Dynamic {
            handle: high,
            class: "com.example.HighReceiver".to_string(),
        }
    );
    let second = state.next_broadcast().unwrap();
    assert_eq!(
        second.receiver,
        ReceiverTarget::Dynamic {
            handle: low,
            class: "com.example.LowReceiver".to_string(),
        }
    );
    assert!(state.broadcasts.ordered(id).unwrap().finished);
    assert!(state.next_broadcast().is_none());

    // An ordered broadcast with no receivers is finished immediately.
    let empty = state.send_ordered_broadcast(&Intent::new().with_action("com.example.action.NONE"));
    assert!(state.broadcasts.ordered(empty).unwrap().finished);
    assert_eq!(state.broadcasts.queue_len(), 0);
}

#[test]
fn service_start_stop_and_binding() {
    let mut state = NativeServicesState::new();
    state.packages.install(app_package());

    let implicit = Intent::new().with_action("com.example.app.action.SYNC");
    let handle = state.start_service(&implicit).unwrap();
    assert_eq!(state.services.running().len(), 1);
    assert_eq!(
        state.services.running()[0].class,
        "com.example.app.SyncService"
    );
    assert_eq!(state.services.pending_starts(), 1);

    let start = state.next_service_start().unwrap();
    assert_eq!(start.handle, handle);
    assert_eq!(start.start_id, 1);
    assert_eq!(
        start.component.flatten(),
        "com.example.app/com.example.app.SyncService"
    );
    assert_eq!(
        start.intent.action.as_deref(),
        Some("com.example.app.action.SYNC")
    );
    assert_eq!(state.services.pending_starts(), 0);
    assert!(state.next_service_start().is_none());

    // A second start queues another onStartCommand with a new start id.
    let explicit = Intent::new().with_component("com.example.app", ".SyncService");
    let second = state.start_service(&explicit).unwrap();
    assert_ne!(second, handle);
    assert_eq!(state.services.start(second).unwrap().start_id, 2);
    assert_eq!(state.services.running().len(), 1);

    // Unknown service resolves to None.
    assert!(state
        .start_service(&Intent::new().with_action("com.example.app.action.NOPE"))
        .is_none());

    // stopService drops queued starts and running state.
    assert!(state.stop_service(&implicit));
    assert!(state.services.running().is_empty());
    assert_eq!(state.services.pending_starts(), 0);
    assert!(state.services.start(second).is_none());
    assert!(!state.stop_service(&implicit));

    // Binding marks the service running; unbind clears the binding.
    let binding = state.bind_service(&implicit).unwrap();
    assert_eq!(state.services.active_bindings(), 1);
    assert_eq!(
        state.services.binding(binding).unwrap().component.class,
        "com.example.app.SyncService"
    );
    assert!(state.services.is_running(&ResolvedComponent {
        package: "com.example.app".to_string(),
        class: "com.example.app.SyncService".to_string(),
        kind: ComponentKind::Service,
    }));
    assert!(state.unbind_service(binding));
    assert!(!state.unbind_service(binding));
    assert_eq!(state.services.active_bindings(), 0);
    assert!(state
        .bind_service(&Intent::new().with_action("com.example.app.action.NOPE"))
        .is_none());
}

#[test]
fn clipboard_primary_clip_get_set_and_clear() {
    let mut state = NativeServicesState::new();
    assert!(!state.clipboard.has_primary_clip());
    assert_eq!(state.clipboard.sequence(), 0);
    assert_eq!(state.clipboard.primary_text(), None);

    state
        .clipboard
        .set_primary_clip(ClipData::text("note", "hello clipboard"));
    assert!(state.clipboard.has_primary_clip());
    assert_eq!(state.clipboard.sequence(), 1);
    assert_eq!(state.clipboard.set_count(), 1);
    assert_eq!(state.clipboard.primary_text(), Some("hello clipboard"));
    let clip = state.clipboard.primary_clip().unwrap();
    assert_eq!(clip.label, "note");
    assert_eq!(clip.mime_types(), vec!["text/plain"]);
    assert_eq!(clip.first_text(), Some("hello clipboard"));

    state
        .clipboard
        .set_primary_clip(ClipData::uri("link", "content://example/1"));
    assert_eq!(state.clipboard.sequence(), 2);
    assert_eq!(state.clipboard.set_count(), 2);
    assert_eq!(state.clipboard.primary_text(), None);
    assert_eq!(
        state.clipboard.primary_clip().unwrap().first_uri(),
        Some("content://example/1")
    );
    assert_eq!(
        state.clipboard.primary_clip().unwrap().mime_types(),
        vec!["text/uri-list"]
    );

    assert!(state.clipboard.clear_primary_clip());
    assert!(!state.clipboard.has_primary_clip());
    assert_eq!(state.clipboard.sequence(), 3);
    // Clearing an empty clipboard does not advance the sequence.
    assert!(!state.clipboard.clear_primary_clip());
    assert_eq!(state.clipboard.sequence(), 3);
}

#[test]
fn location_providers_last_known_and_listener_delivery() {
    let mut state = NativeServicesState::new();
    assert_eq!(
        state.location.providers(false),
        vec!["fused", "gps", "network", "passive"]
    );
    assert!(state.location.is_provider_enabled(GPS_PROVIDER));
    assert!(state
        .location
        .get_last_known_location(GPS_PROVIDER)
        .is_none());

    // No listeners: the fix lands as last-known with the simulated epoch time.
    assert_eq!(
        state.location.simulate_fix(GPS_PROVIDER, -6.2, 106.8, 5.0),
        Some(0)
    );
    let fix = state
        .location
        .get_last_known_location(GPS_PROVIDER)
        .unwrap();
    assert_eq!(fix.latitude, -6.2);
    assert_eq!(fix.longitude, 106.8);
    assert_eq!(fix.accuracy_m, 5.0);
    assert_eq!(fix.time_ms, SIM_EPOCH_MS);
    assert_eq!(state.location.clock_ms(), SIM_EPOCH_MS + 1000);

    // Disabled provider: no fix simulated, last known hidden.
    assert!(state.location.set_provider_enabled(GPS_PROVIDER, false));
    assert_eq!(
        state.location.simulate_fix(GPS_PROVIDER, 0.0, 0.0, 5.0),
        None
    );
    assert!(state
        .location
        .get_last_known_location(GPS_PROVIDER)
        .is_none());
    assert_eq!(
        state.location.providers(true),
        vec!["fused", "network", "passive"]
    );
    assert!(state.location.set_provider_enabled(GPS_PROVIDER, true));
    assert_eq!(
        state
            .location
            .get_last_known_location(GPS_PROVIDER)
            .unwrap()
            .latitude,
        -6.2
    );
    assert!(!state.location.set_provider_enabled("carrier_pigeon", true));

    // A gps listener receives the next fix once, through the queue.
    let listener = state
        .location
        .request_location_updates(GPS_PROVIDER, 0, 0.0)
        .unwrap();
    assert_eq!(state.location.active_listener_count(), 1);
    assert_eq!(
        state.location.simulate_fix(GPS_PROVIDER, -6.3, 106.9, 4.0),
        Some(1)
    );
    assert_eq!(state.location.pending_updates(), 1);
    let update = state.location.next_update().unwrap();
    assert_eq!(update.listener, listener);
    assert_eq!(update.fix.latitude, -6.3);
    assert_eq!(
        state.location.location(update.handle).unwrap().latitude,
        -6.3
    );
    assert_eq!(state.location.pending_updates(), 0);
    assert!(state.location.next_update().is_none());

    // A network-only listener does not receive gps fixes.
    let net = state
        .location
        .request_location_updates(NETWORK_PROVIDER, 0, 0.0)
        .unwrap();
    assert_eq!(
        state.location.listener(net).unwrap().provider,
        NETWORK_PROVIDER
    );
    assert_eq!(
        state.location.simulate_fix(GPS_PROVIDER, -6.4, 107.0, 4.0),
        Some(1)
    );
    state.location.next_update().unwrap();
    assert_eq!(state.location.pending_updates(), 0);
    assert_eq!(
        state
            .location
            .simulate_fix(NETWORK_PROVIDER, -6.4, 107.0, 4.0),
        Some(1)
    );
    state.location.next_update().unwrap();

    // removeUpdates stops delivery.
    assert!(state.location.remove_updates(listener));
    assert!(!state.location.remove_updates(listener));
    assert_eq!(
        state.location.simulate_fix(GPS_PROVIDER, -6.5, 107.1, 4.0),
        Some(0)
    );
}

#[test]
fn location_single_shot_and_min_time_distance_gating() {
    let mut state = NativeServicesState::new();

    // Single-shot listener is removed after its first delivery.
    let once = state.location.request_single_update(GPS_PROVIDER).unwrap();
    assert_eq!(
        state.location.simulate_fix(GPS_PROVIDER, 1.0, 2.0, 3.0),
        Some(1)
    );
    let update = state.location.next_update().unwrap();
    assert_eq!(update.listener, once);
    assert_eq!(state.location.active_listener_count(), 0);

    // min_time_ms gating: one fix per simulated second, require 5 s spacing.
    let _gated = state
        .location
        .request_location_updates(FUSED_PROVIDER, 5000, 0.0)
        .unwrap();
    assert_eq!(
        state.location.simulate_fix(GPS_PROVIDER, 10.0, 20.0, 5.0),
        Some(1)
    );
    for _ in 0..4 {
        assert_eq!(
            state
                .location
                .simulate_fix(GPS_PROVIDER, 10.001, 20.001, 5.0),
            Some(0)
        );
    }
    assert_eq!(
        state
            .location
            .simulate_fix(GPS_PROVIDER, 10.002, 20.002, 5.0),
        Some(1)
    );
    while state.location.next_update().is_some() {}

    // min_distance_m gating on a fresh gps listener (1 km threshold).
    let walker = state
        .location
        .request_location_updates(GPS_PROVIDER, 0, 1000.0)
        .unwrap();
    // First fix after registration is always delivered to the walker.
    let delivered = state.location.simulate_fix(GPS_PROVIDER, 0.0, 0.0, 5.0);
    assert_eq!(delivered, Some(1));
    let update = state.location.next_update().unwrap();
    assert_eq!(update.listener, walker);
    assert_eq!(update.fix.latitude, 0.0);
    // ~111 m north: below the 1 km threshold, skipped.
    assert_eq!(
        state.location.simulate_fix(GPS_PROVIDER, 0.001, 0.0, 5.0),
        Some(0)
    );
    // ~2.2 km north: delivered to the walker.
    assert_eq!(
        state.location.simulate_fix(GPS_PROVIDER, 0.02, 0.0, 5.0),
        Some(1)
    );
    let update = state.location.next_update().unwrap();
    assert_eq!(update.listener, walker);
    assert_eq!(update.fix.latitude, 0.02);
    // Drain the queued deliveries from earlier fixes.
    while state.location.next_update().is_some() {}
}

#[test]
fn notification_post_update_cancel_and_channels() {
    let mut state = NativeServicesState::new();
    assert!(state.notifications.are_notifications_enabled());
    let pkg = DEFAULT_CURRENT_PACKAGE;

    assert!(state
        .notifications
        .notify(Notification::new(pkg, 7, "Sync", "Syncing")));
    assert_eq!(state.notifications.active_count(), 1);
    let n = state.notifications.find(pkg, None, 7).unwrap();
    assert_eq!(n.title, "Sync");
    assert_eq!(n.when_ms, SIM_EPOCH_MS);
    assert_eq!(n.key(), "minidex.app|null|7");

    // Same (package, tag, id) replaces in place.
    assert!(state
        .notifications
        .notify(Notification::new(pkg, 7, "Sync", "Done").with_ongoing(true)));
    assert_eq!(state.notifications.active_count(), 1);
    let n = state.notifications.find(pkg, None, 7).unwrap();
    assert_eq!(n.text, "Done");
    assert!(n.ongoing);
    assert_eq!(n.when_ms, SIM_EPOCH_MS + 1000);

    // Different tag or id is a separate notification.
    assert!(state
        .notifications
        .notify(Notification::new(pkg, 7, "Tagged", "t").with_tag("chat")));
    assert!(state
        .notifications
        .notify(Notification::new(pkg, 8, "Other", "o")));
    assert_eq!(state.notifications.active_count(), 3);
    assert_eq!(state.notifications.posted_count(), 4);

    // Channels: missing channels are created; disabled channels block posts.
    assert!(state
        .notifications
        .notify(Notification::new(pkg, 9, "Chan", "c").with_channel("alerts")));
    assert_eq!(
        state.notifications.channel("alerts").unwrap().importance,
        IMPORTANCE_DEFAULT
    );
    assert!(state.notifications.set_channel_enabled("alerts", false));
    assert!(!state
        .notifications
        .notify(Notification::new(pkg, 10, "Chan", "c").with_channel("alerts")));
    assert!(state.notifications.find(pkg, None, 10).is_none());
    assert!(state.notifications.set_channel_enabled("alerts", true));
    assert!(state
        .notifications
        .notify(Notification::new(pkg, 10, "Chan", "c").with_channel("alerts")));
    state
        .notifications
        .create_channel("silent", "Silent", IMPORTANCE_LOW);
    assert_eq!(
        state.notifications.channel("silent").unwrap().importance,
        IMPORTANCE_LOW
    );
    assert!(state.notifications.delete_channel("silent"));
    assert!(state.notifications.channel("silent").is_none());

    // Cancel by id/tag and cancel_all.
    assert!(state.notifications.cancel(pkg, None, 8));
    assert!(state.notifications.find(pkg, None, 8).is_none());
    assert!(!state.notifications.cancel(pkg, None, 8));
    assert!(state.notifications.cancel(pkg, Some("chat"), 7));
    assert!(state.notifications.find(pkg, Some("chat"), 7).is_none());
    assert_eq!(state.notifications.cancelled_count(), 2);
    let before = state.notifications.active_count();
    assert_eq!(state.notifications.cancel_all(None), before);
    assert_eq!(state.notifications.active_count(), 0);

    // Disabled notifications drop posts; interruption filter is a plain switch.
    state.notifications.set_enabled(false);
    assert!(!state
        .notifications
        .notify(Notification::new(pkg, 11, "Off", "x")));
    assert_eq!(state.notifications.active_count(), 0);
    state.notifications.set_enabled(true);
    state
        .notifications
        .set_interruption_filter(INTERRUPTION_FILTER_PRIORITY);
    assert_eq!(
        state.notifications.interruption_filter(),
        INTERRUPTION_FILTER_PRIORITY
    );
    assert!(state
        .notifications
        .notify(Notification::new(pkg, 11, "On", "x")));
    assert_eq!(state.notifications.active_count(), 1);

    // cancel_all scoped to one package.
    assert!(state
        .notifications
        .notify(Notification::new("com.other.app", 1, "Other", "x")));
    assert_eq!(state.notifications.cancel_all(Some(pkg)), 1);
    assert_eq!(state.notifications.active_count(), 1);
    assert_eq!(
        state
            .notifications
            .find("com.other.app", None, 1)
            .unwrap()
            .title,
        "Other"
    );
}

#[test]
fn service_function_table_is_complete_and_well_formed() {
    let mut symbols = BTreeSet::new();
    let mut ops = BTreeSet::new();
    for f in SERVICE_FUNCTIONS {
        assert!(symbols.insert(f.symbol), "duplicate symbol {}", f.symbol);
        assert!(ops.insert(f.op), "duplicate op {:?}", f.op);
        assert!(
            f.symbol.starts_with(SVC_SYMBOL_PREFIX),
            "symbol must use the svc:: prefix: {}",
            f.symbol
        );
        let parts: Vec<&str> = f.symbol.split("::").collect();
        assert_eq!(parts.len(), 3, "symbol shape: {}", f.symbol);
        assert!(!parts[1].is_empty() && !parts[2].is_empty(), "{}", f.symbol);
        assert!(
            f.class.starts_with('L') && f.class.ends_with(';'),
            "class: {}",
            f.class
        );
        assert!(!f.method.is_empty());
        assert!(
            f.descriptor.starts_with('(') && f.descriptor.contains(')'),
            "descriptor: {}",
            f.descriptor
        );
        assert_eq!(
            NativeServicesState::lookup_function(f.symbol).map(|e| e.op),
            Some(f.op),
            "lookup_function must find {}",
            f.symbol
        );
    }
    assert!(SERVICE_FUNCTIONS.len() >= 60);
    assert_eq!(symbols.len(), SERVICE_FUNCTIONS.len());

    let get_clip =
        NativeServicesState::lookup_function("svc::ClipboardManager::getPrimaryClip").unwrap();
    assert_eq!(get_clip.class, "Landroid/content/ClipboardManager;");
    assert_eq!(get_clip.method, "getPrimaryClip");
    assert_eq!(get_clip.descriptor, "()Landroid/content/ClipData;");
    assert_eq!(get_clip.op, ServiceOp::ClipboardGetPrimaryClip);
    assert!(!get_clip.synthetic);

    assert!(NativeServicesState::lookup_function("svc::NoSuch::op").is_none());
    assert!(NativeServicesState::lookup_function("ALooper_prepare").is_none());
}

struct Guest {
    mem: GuestMemory,
    next: u64,
}

impl Guest {
    fn new() -> Self {
        Self {
            mem: GuestMemory::new(),
            next: 0x0060_0000,
        }
    }

    fn cstr(&mut self, s: &str) -> u64 {
        let va = self.next;
        self.mem
            .alloc_at(va, 0x1000, PROT_READ | PROT_WRITE)
            .unwrap();
        self.mem.write_cstr(va, s).unwrap();
        self.next += 0x1000;
        va
    }

    fn read_cstr(&self, va: u64) -> String {
        self.mem.read_cstr(va, 512).unwrap()
    }
}

fn cpu(args: &[u64]) -> Arm64CpuState {
    let mut cpu = Arm64CpuState::default();
    for (i, &value) in args.iter().enumerate() {
        cpu.x[i] = value;
    }
    cpu
}

#[test]
fn dispatch_package_intent_and_activity_flow() {
    let mut state = NativeServicesState::new();
    state.packages.install(app_package());
    state.packages.install(gallery_package());
    let mut g = Guest::new();
    let pm_handle = 0x100;

    let s_get = g.cstr("com.example.app");
    let s_missing = g.cstr("com.example.missing");
    let mut c = cpu(&[0, pm_handle, s_get, 0]);
    let info = state
        .dispatch("svc::PackageManager::getPackageInfo", &mut c, &mut g.mem)
        .unwrap();
    assert_ne!(info, 0);
    assert_eq!(state.packages.info(info).unwrap().version_code, 42);

    let mut c = cpu(&[0, pm_handle, s_missing, 0]);
    assert_eq!(
        state
            .dispatch("svc::PackageManager::getPackageInfo", &mut c, &mut g.mem)
            .unwrap(),
        0
    );

    // getApplicationLabel reads the stored label back into guest memory.
    let mut c = cpu(&[0, pm_handle, info]);
    let label_ptr = state
        .dispatch(
            "svc::PackageManager::getApplicationLabel",
            &mut c,
            &mut g.mem,
        )
        .unwrap();
    assert_eq!(g.read_cstr(label_ptr), "Example App");

    // Permission checks; self permission uses the current package.
    let s_perm = g.cstr("android.permission.INTERNET");
    let s_absent = g.cstr("android.permission.CAMERA");
    let s_pkg = g.cstr("com.example.app");
    let mut c = cpu(&[0, pm_handle, s_perm, s_pkg]);
    assert_eq!(
        state
            .dispatch("svc::PackageManager::checkPermission", &mut c, &mut g.mem)
            .unwrap() as i32,
        PERMISSION_GRANTED
    );
    let mut c = cpu(&[0, pm_handle, s_absent, s_pkg]);
    assert_eq!(
        state
            .dispatch("svc::PackageManager::checkPermission", &mut c, &mut g.mem)
            .unwrap() as i32,
        PERMISSION_DENIED
    );
    state.set_current_package("com.example.app");
    let mut c = cpu(&[0, pm_handle, s_perm]);
    assert_eq!(
        state
            .dispatch(
                "svc::PackageManager::checkSelfPermission",
                &mut c,
                &mut g.mem
            )
            .unwrap() as i32,
        PERMISSION_GRANTED
    );

    // System features.
    let s_wifi = g.cstr("android.hardware.wifi");
    let s_nfc = g.cstr("android.hardware.nfc");
    let mut c = cpu(&[0, pm_handle, s_wifi]);
    assert_eq!(
        state
            .dispatch("svc::PackageManager::hasSystemFeature", &mut c, &mut g.mem)
            .unwrap(),
        1
    );
    let mut c = cpu(&[0, pm_handle, s_nfc]);
    assert_eq!(
        state
            .dispatch("svc::PackageManager::hasSystemFeature", &mut c, &mut g.mem)
            .unwrap(),
        0
    );

    // Build an implicit launcher intent through the table.
    let intent = state
        .dispatch("svc::Intent::new", &mut cpu(&[]), &mut g.mem)
        .unwrap();
    assert_ne!(intent, 0);
    let s_main = g.cstr(ACTION_MAIN);
    let s_launcher = g.cstr(CATEGORY_LAUNCHER);
    let mut c = cpu(&[0, intent, s_main]);
    assert_eq!(
        state
            .dispatch("svc::Intent::setAction", &mut c, &mut g.mem)
            .unwrap(),
        intent
    );
    let mut c = cpu(&[0, intent, s_launcher]);
    state
        .dispatch("svc::Intent::addCategory", &mut c, &mut g.mem)
        .unwrap();

    let mut c = cpu(&[0, intent]);
    let action_ptr = state
        .dispatch("svc::Intent::getAction", &mut c, &mut g.mem)
        .unwrap();
    assert_eq!(g.read_cstr(action_ptr), ACTION_MAIN);

    // resolveActivity -> component handle -> flatten.
    let mut c = cpu(&[0, 0, intent, 0]);
    let component = state
        .dispatch("svc::PackageManager::resolveActivity", &mut c, &mut g.mem)
        .unwrap();
    assert_ne!(component, 0);
    let mut c = cpu(&[0, component]);
    let flat_ptr = state
        .dispatch("svc::ComponentName::flatten", &mut c, &mut g.mem)
        .unwrap();
    assert_eq!(
        g.read_cstr(flat_ptr),
        "com.example.app/com.example.app.MainActivity"
    );

    // startActivity succeeds and records the launch.
    let mut c = cpu(&[0, 0, intent]);
    assert_eq!(
        state
            .dispatch("svc::ActivityManager::startActivity", &mut c, &mut g.mem)
            .unwrap() as i32,
        START_ACTIVITY_OK
    );
    assert_eq!(state.activities.launches().len(), 1);
    assert_eq!(
        state
            .activities
            .last_launch()
            .unwrap()
            .resolved
            .as_ref()
            .unwrap()
            .class,
        "com.example.app.MainActivity"
    );

    // An unresolvable intent returns START_ACTIVITY_NOT_FOUND and is recorded.
    let bad = state
        .dispatch("svc::Intent::new", &mut cpu(&[]), &mut g.mem)
        .unwrap();
    let s_bad_action = g.cstr("com.example.action.DOES_NOT_EXIST");
    let mut c = cpu(&[0, bad, s_bad_action]);
    state
        .dispatch("svc::Intent::setAction", &mut c, &mut g.mem)
        .unwrap();
    let mut c = cpu(&[0, 0, bad]);
    assert_eq!(
        state
            .dispatch("svc::ActivityManager::startActivity", &mut c, &mut g.mem)
            .unwrap() as i32,
        START_ACTIVITY_NOT_FOUND
    );
    assert_eq!(state.activities.launches().len(), 2);
    assert!(!state.activities.last_launch().unwrap().started);

    // Unknown symbols are ignored without touching state.
    let before = state.dispatch_count;
    assert!(state
        .dispatch("svc::Nope::nope", &mut cpu(&[]), &mut g.mem)
        .is_none());
    assert_eq!(state.dispatch_count, before);
}

#[test]
fn dispatch_broadcast_and_service_queues() {
    let mut state = NativeServicesState::new();
    state.packages.install(app_package());
    let mut g = Guest::new();

    // IntentFilter::new + addAction; register a dynamic receiver.
    let filter = state
        .dispatch("svc::IntentFilter::new", &mut cpu(&[]), &mut g.mem)
        .unwrap();
    let s_action = g.cstr("com.example.app.action.PING");
    let mut c = cpu(&[0, filter, s_action]);
    state
        .dispatch("svc::IntentFilter::addAction", &mut c, &mut g.mem)
        .unwrap();
    let s_class = g.cstr("com.example.DynamicPing");
    let mut c = cpu(&[0, 0, s_class, filter]);
    let reg = state
        .dispatch("svc::Context::registerReceiver", &mut c, &mut g.mem)
        .unwrap();
    assert_ne!(reg, 0);
    let registration = state.broadcasts.registration(reg).unwrap();
    assert_eq!(registration.class, "com.example.DynamicPing");
    assert_eq!(
        registration.filters[0].actions,
        vec!["com.example.app.action.PING".to_string()]
    );

    // Build the intent and send: static receiver + dynamic receiver.
    let intent = state
        .dispatch("svc::Intent::new", &mut cpu(&[]), &mut g.mem)
        .unwrap();
    let mut c = cpu(&[0, intent, s_action]);
    state
        .dispatch("svc::Intent::setAction", &mut c, &mut g.mem)
        .unwrap();
    let mut c = cpu(&[0, 0, intent]);
    assert_eq!(
        state
            .dispatch("svc::Context::sendBroadcast", &mut c, &mut g.mem)
            .unwrap(),
        2
    );

    // Drain the queue through the helpers.
    let delivery = state
        .dispatch(
            "svc::BroadcastQueue::nextDelivery",
            &mut cpu(&[]),
            &mut g.mem,
        )
        .unwrap();
    assert_ne!(delivery, 0);
    let mut c = cpu(&[0, delivery]);
    let recv_ptr = state
        .dispatch("svc::BroadcastQueue::deliveryReceiver", &mut c, &mut g.mem)
        .unwrap();
    assert_eq!(g.read_cstr(recv_ptr), "com.example.app.PingReceiver");
    let mut c = cpu(&[0, delivery]);
    let delivered_intent = state
        .dispatch("svc::BroadcastQueue::deliveryIntent", &mut c, &mut g.mem)
        .unwrap();
    assert_ne!(delivered_intent, 0);
    let mut c = cpu(&[0, delivered_intent]);
    let action_ptr = state
        .dispatch("svc::Intent::getAction", &mut c, &mut g.mem)
        .unwrap();
    assert_eq!(g.read_cstr(action_ptr), "com.example.app.action.PING");

    let delivery2 = state
        .dispatch(
            "svc::BroadcastQueue::nextDelivery",
            &mut cpu(&[]),
            &mut g.mem,
        )
        .unwrap();
    assert_ne!(delivery2, 0);
    let mut c = cpu(&[0, delivery2]);
    let recv2 = state
        .dispatch("svc::BroadcastQueue::deliveryReceiver", &mut c, &mut g.mem)
        .unwrap();
    assert_eq!(g.read_cstr(recv2), "com.example.DynamicPing");
    assert_eq!(
        state
            .dispatch(
                "svc::BroadcastQueue::nextDelivery",
                &mut cpu(&[]),
                &mut g.mem
            )
            .unwrap(),
        0
    );

    let mut c = cpu(&[0, 0, reg]);
    assert_eq!(
        state
            .dispatch("svc::Context::unregisterReceiver", &mut c, &mut g.mem)
            .unwrap(),
        1
    );

    // startService -> component handle -> queue drain -> startComponent/startIntent.
    let svc_intent = state
        .dispatch("svc::Intent::new", &mut cpu(&[]), &mut g.mem)
        .unwrap();
    let s_sync = g.cstr("com.example.app.action.SYNC");
    let mut c = cpu(&[0, svc_intent, s_sync]);
    state
        .dispatch("svc::Intent::setAction", &mut c, &mut g.mem)
        .unwrap();
    let mut c = cpu(&[0, 0, svc_intent]);
    let component = state
        .dispatch("svc::Context::startService", &mut c, &mut g.mem)
        .unwrap();
    assert_ne!(component, 0);
    let mut c = cpu(&[0, component]);
    let flat = state
        .dispatch("svc::ComponentName::flatten", &mut c, &mut g.mem)
        .unwrap();
    assert_eq!(
        g.read_cstr(flat),
        "com.example.app/com.example.app.SyncService"
    );

    let start = state
        .dispatch("svc::ServiceQueue::nextStart", &mut cpu(&[]), &mut g.mem)
        .unwrap();
    assert_ne!(start, 0);
    let mut c = cpu(&[0, start]);
    let comp_ptr = state
        .dispatch("svc::ServiceQueue::startComponent", &mut c, &mut g.mem)
        .unwrap();
    assert_eq!(
        g.read_cstr(comp_ptr),
        "com.example.app/com.example.app.SyncService"
    );
    let mut c = cpu(&[0, start]);
    let start_intent = state
        .dispatch("svc::ServiceQueue::startIntent", &mut c, &mut g.mem)
        .unwrap();
    assert_ne!(start_intent, 0);
    let mut c = cpu(&[0, start_intent]);
    let action_ptr = state
        .dispatch("svc::Intent::getAction", &mut c, &mut g.mem)
        .unwrap();
    assert_eq!(g.read_cstr(action_ptr), "com.example.app.action.SYNC");
    assert_eq!(
        state
            .dispatch("svc::ServiceQueue::nextStart", &mut cpu(&[]), &mut g.mem)
            .unwrap(),
        0
    );

    // stopService, bind and unbind through the table.
    let mut c = cpu(&[0, 0, svc_intent]);
    assert_eq!(
        state
            .dispatch("svc::Context::stopService", &mut c, &mut g.mem)
            .unwrap(),
        1
    );
    let mut c = cpu(&[0, 0, svc_intent]);
    let binding = state
        .dispatch("svc::Context::bindService", &mut c, &mut g.mem)
        .unwrap();
    assert_ne!(binding, 0);
    let mut c = cpu(&[0, 0, binding]);
    assert_eq!(
        state
            .dispatch("svc::Context::unbindService", &mut c, &mut g.mem)
            .unwrap(),
        1
    );
    let mut c = cpu(&[0, 0, binding]);
    assert_eq!(
        state
            .dispatch("svc::Context::unbindService", &mut c, &mut g.mem)
            .unwrap(),
        0
    );
}

#[test]
fn dispatch_clipboard_location_and_notification() {
    let mut state = NativeServicesState::new();
    let mut g = Guest::new();

    // ClipData::new -> setPrimaryClip -> getPrimaryClip -> ClipData::getText.
    let s_label = g.cstr("note");
    let s_text = g.cstr("from dispatch");
    let mut c = cpu(&[0, 0, s_label, s_text]);
    let clip = state
        .dispatch("svc::ClipData::new", &mut c, &mut g.mem)
        .unwrap();
    assert_ne!(clip, 0);
    let mut c = cpu(&[0, 0, clip]);
    assert_eq!(
        state
            .dispatch("svc::ClipboardManager::setPrimaryClip", &mut c, &mut g.mem)
            .unwrap(),
        1
    );
    assert_eq!(state.clipboard.primary_text(), Some("from dispatch"));
    assert_eq!(
        state
            .dispatch(
                "svc::ClipboardManager::hasPrimaryClip",
                &mut cpu(&[]),
                &mut g.mem
            )
            .unwrap(),
        1
    );
    let primary = state
        .dispatch(
            "svc::ClipboardManager::getPrimaryClip",
            &mut cpu(&[]),
            &mut g.mem,
        )
        .unwrap();
    assert_ne!(primary, 0);
    let mut c = cpu(&[0, primary]);
    let text_ptr = state
        .dispatch("svc::ClipData::getText", &mut c, &mut g.mem)
        .unwrap();
    assert_eq!(g.read_cstr(text_ptr), "from dispatch");
    assert_eq!(
        state
            .dispatch(
                "svc::ClipboardManager::clearPrimaryClip",
                &mut cpu(&[]),
                &mut g.mem
            )
            .unwrap(),
        0
    );
    assert_eq!(
        state
            .dispatch(
                "svc::ClipboardManager::hasPrimaryClip",
                &mut cpu(&[]),
                &mut g.mem
            )
            .unwrap(),
        0
    );
    assert_eq!(
        state
            .dispatch(
                "svc::ClipboardManager::getPrimaryClip",
                &mut cpu(&[]),
                &mut g.mem
            )
            .unwrap(),
        0
    );

    // Location: provider enabled, request updates, simulate fix, next update, getters.
    let s_gps = g.cstr(GPS_PROVIDER);
    let mut c = cpu(&[0, 0, s_gps]);
    assert_eq!(
        state
            .dispatch(
                "svc::LocationManager::isProviderEnabled",
                &mut c,
                &mut g.mem
            )
            .unwrap(),
        1
    );
    let mut c = cpu(&[0, 0, s_gps, 0, 0.0f32.to_bits() as u64]);
    let listener = state
        .dispatch(
            "svc::LocationManager::requestLocationUpdates",
            &mut c,
            &mut g.mem,
        )
        .unwrap();
    assert_ne!(listener, 0);
    let mut c = cpu(&[
        0,
        0,
        s_gps,
        (-6.2f64).to_bits(),
        (106.8f64).to_bits(),
        5.0f32.to_bits() as u64,
    ]);
    let delivered = state
        .dispatch("svc::LocationManager::simulateFix", &mut c, &mut g.mem)
        .unwrap();
    assert_eq!(delivered, 1);
    let fix_handle = state
        .dispatch(
            "svc::LocationManager::nextUpdate",
            &mut cpu(&[]),
            &mut g.mem,
        )
        .unwrap();
    assert_ne!(fix_handle, 0);
    let mut c = cpu(&[0, fix_handle]);
    let lat = f64::from_bits(
        state
            .dispatch("svc::Location::getLatitude", &mut c, &mut g.mem)
            .unwrap(),
    );
    assert!((lat - (-6.2)).abs() < 1e-9);
    let mut c = cpu(&[0, fix_handle]);
    let lon = f64::from_bits(
        state
            .dispatch("svc::Location::getLongitude", &mut c, &mut g.mem)
            .unwrap(),
    );
    assert!((lon - 106.8).abs() < 1e-9);
    let mut c = cpu(&[0, fix_handle]);
    let provider_ptr = state
        .dispatch("svc::Location::getProvider", &mut c, &mut g.mem)
        .unwrap();
    assert_eq!(g.read_cstr(provider_ptr), GPS_PROVIDER);

    let mut c = cpu(&[0, 0, s_gps]);
    let last = state
        .dispatch(
            "svc::LocationManager::getLastKnownLocation",
            &mut c,
            &mut g.mem,
        )
        .unwrap();
    assert_ne!(last, 0);
    assert_eq!(state.location.location(last).unwrap().latitude, -6.2);

    let mut c = cpu(&[0, 0, listener]);
    assert_eq!(
        state
            .dispatch("svc::LocationManager::removeUpdates", &mut c, &mut g.mem)
            .unwrap(),
        1
    );
    assert_eq!(state.location.active_listener_count(), 0);

    // Notification: draft -> channel -> notify -> activeCount -> cancel.
    let s_title = g.cstr("Build");
    let s_body = g.cstr("Done");
    let mut c = cpu(&[0, 0, s_title, s_body]);
    let draft = state
        .dispatch("svc::Notification::new", &mut c, &mut g.mem)
        .unwrap();
    assert_ne!(draft, 0);
    let s_channel = g.cstr("builds");
    let mut c = cpu(&[0, draft, s_channel]);
    state
        .dispatch("svc::Notification::setChannelId", &mut c, &mut g.mem)
        .unwrap();
    let mut c = cpu(&[0, draft, 1]);
    state
        .dispatch("svc::Notification::setOngoing", &mut c, &mut g.mem)
        .unwrap();
    let mut c = cpu(&[0, 0, 5, draft]);
    assert_eq!(
        state
            .dispatch("svc::NotificationManager::notify", &mut c, &mut g.mem)
            .unwrap(),
        1
    );
    let n = state
        .notifications
        .find(DEFAULT_CURRENT_PACKAGE, None, 5)
        .unwrap();
    assert_eq!(n.title, "Build");
    assert_eq!(n.text, "Done");
    assert_eq!(n.channel_id.as_deref(), Some("builds"));
    assert!(n.ongoing);
    assert_eq!(
        state
            .dispatch(
                "svc::NotificationManager::activeCount",
                &mut cpu(&[]),
                &mut g.mem
            )
            .unwrap(),
        1
    );

    // Re-notify updates in place; tagged post is a separate notification.
    let mut c = cpu(&[0, 0, 5, draft]);
    assert_eq!(
        state
            .dispatch("svc::NotificationManager::notify", &mut c, &mut g.mem)
            .unwrap(),
        1
    );
    let s_tag = g.cstr("chat");
    let mut c = cpu(&[0, 0, s_tag, 5, draft]);
    assert_eq!(
        state
            .dispatch("svc::NotificationManager::notifyTagged", &mut c, &mut g.mem)
            .unwrap(),
        1
    );
    assert_eq!(state.notifications.active_count(), 2);
    let mut c = cpu(&[0, 0, s_tag, 5]);
    assert_eq!(
        state
            .dispatch("svc::NotificationManager::cancelTagged", &mut c, &mut g.mem)
            .unwrap(),
        1
    );
    let mut c = cpu(&[0, 0, 5]);
    assert_eq!(
        state
            .dispatch("svc::NotificationManager::cancel", &mut c, &mut g.mem)
            .unwrap(),
        1
    );
    assert_eq!(state.notifications.active_count(), 0);
}
