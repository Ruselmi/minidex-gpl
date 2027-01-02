// SPDX-License-Identifier: GPL-3.0-or-later
//! Unit tests for the interactive MiniDeX M8 launcher: ViewTree layout,
//! click/hover/wheel routing, microG toggle, and the app-store install flow
//! driven through the offline `FakeInstallBackend`.

use minidex_m8::android_shell::{InstalledPackage, PackageManagerState};
use minidex_m8::app_store::{AppSource, AppStoreManager};
use minidex_m8::launcher::{
    run_headless, FakeInstallBackend, HeadlessConfig, HeadlessEvent, InstallBackend,
    InstallRequest, LauncherAction, LauncherState, StatusKind, AURORA_PACKAGE, FDROID_PACKAGE,
};
use minidex_m8::live_window::SoftwareSurface;
use minidex_m8::ui_canvas::Bitmap;
use std::path::PathBuf;

fn fake_state(download_dir: &str) -> LauncherState {
    LauncherState::new(
        AppStoreManager::new(),
        PackageManagerState::new(),
        Box::new(FakeInstallBackend::new()),
        download_dir,
    )
}

fn center(state: &LauncherState, id: &str) -> (i32, i32) {
    let tree = state.view_tree();
    let r = tree
        .get_view(id)
        .unwrap_or_else(|| panic!("view {id} missing"))
        .rect;
    (r.x + r.w / 2, r.y + r.h / 2)
}

fn click_view(state: &mut LauncherState, id: &str) -> Option<LauncherAction> {
    let (x, y) = center(state, id);
    state.click(x, y)
}

#[test]
fn launcher_lists_catalog_with_microg_enabled_by_default() {
    let state = fake_state("m8_test_downloads");
    assert!(state.microg_enabled());
    assert!(state.store().microg_config().enabled_by_default);

    let tree = state.view_tree();
    for pkg in [
        FDROID_PACKAGE,
        AURORA_PACKAGE,
        "com.google.android.gms",
        "com.google.android.gsf",
    ] {
        let view = tree
            .get_view(&format!("catalog:{pkg}"))
            .unwrap_or_else(|| panic!("catalog row {pkg} missing"));
        assert!(view.text.to_uppercase().contains("MICROG") || view.text.contains("[FDROID]") || view.text.contains("[AURORA]"));
    }
    let fdroid_row = tree.get_view(&format!("catalog:{FDROID_PACKAGE}")).unwrap();
    assert!(fdroid_row.text.contains("F-Droid"));
    assert!(fdroid_row.text.contains("[FDROID]"));

    let toggle = tree.get_view("toggle:microg").expect("microg toggle");
    assert!(toggle.text.contains("ON"));
    assert!(tree.get_view("install:fdroid").is_some());
    assert!(tree.get_view("install:aurora").is_some());
    assert!(tree.get_view("install:apk").is_some());
    assert!(tree.get_view("installed:empty").is_some());
    assert_eq!(state.packages().list_packages().len(), 0);
}

#[test]
fn launcher_click_launches_installed_app_via_viewtree_hit() {
    let mut pm = PackageManagerState::new();
    pm.install_package(InstalledPackage {
        package_id: "org.example.game".to_string(),
        label: "Example Game".to_string(),
        version: "2.0.1".to_string(),
        main_activity: ".MainActivity".to_string(),
        apk_path: None,
    });
    let mut state = LauncherState::new(
        AppStoreManager::new(),
        pm,
        Box::new(FakeInstallBackend::new()),
        "m8_test_downloads",
    );
    let action = click_view(&mut state, "app:org.example.game").expect("launch action");
    assert_eq!(
        action,
        LauncherAction::Launch {
            package_id: "org.example.game".to_string(),
            component: Some("org.example.game/.MainActivity".to_string()),
        }
    );
    assert_eq!(
        state.launches(),
        &["org.example.game/.MainActivity".to_string()]
    );
    assert!(state.status().starts_with("LAUNCHED"));
    assert_eq!(state.status_kind(), StatusKind::Ok);
    assert_eq!(state.last_hit(), Some("app:org.example.game"));

    // Header and footer are not interactive.
    let (hx, hy) = center(&state, "header");
    assert!(state.click(hx, hy).is_none());
    assert!(state.click(950, 630).is_none());
    assert_eq!(state.launches().len(), 1);
}

#[test]
fn launcher_install_fdroid_and_aurora_wire_app_store_plans() {
    let mut state = fake_state("m8_test_dl");
    let action = click_view(&mut state, "install:fdroid").expect("install action");
    match &action {
        LauncherAction::Install {
            package_id,
            ok,
            message,
        } => {
            assert_eq!(package_id, FDROID_PACKAGE);
            assert!(ok);
            assert!(message.contains("F-Droid"));
        }
        other => panic!("unexpected action {other:?}"),
    }
    assert!(state.packages().get_package(FDROID_PACKAGE).is_some());
    assert_eq!(state.installs_ok(), 1);
    assert_eq!(state.installs_failed(), 0);

    let requests = state.install_requests();
    assert_eq!(requests.len(), 1);
    match &requests[0] {
        InstallRequest::Catalog {
            package_id,
            url,
            dest_path,
            source,
            ..
        } => {
            assert_eq!(package_id, FDROID_PACKAGE);
            assert_eq!(url, "https://f-droid.org/F-Droid.apk");
            assert_eq!(*source, AppSource::FDroid);
            assert_eq!(
                dest_path,
                &PathBuf::from("m8_test_dl/org.fdroid.fdroid-1.21.1.apk")
            );
        }
        other => panic!("unexpected request {other:?}"),
    }

    let action = click_view(&mut state, "install:aurora").expect("install action");
    assert!(action.is_ok());
    assert!(state.packages().get_package(AURORA_PACKAGE).is_some());
    assert_eq!(state.installs_ok(), 2);
    assert_eq!(state.install_requests().len(), 2);

    // Installed rows replace the placeholder and can be launched.
    let tree = state.view_tree();
    assert!(tree.get_view(&format!("app:{FDROID_PACKAGE}")).is_some());
    assert!(tree.get_view(&format!("app:{AURORA_PACKAGE}")).is_some());
    assert!(tree.get_view("installed:empty").is_none());
    let action = click_view(&mut state, &format!("app:{AURORA_PACKAGE}")).expect("launch action");
    assert!(matches!(
        action,
        LauncherAction::Launch {
            component: Some(_),
            ..
        }
    ));
    assert_eq!(state.launches().len(), 1);
}

#[test]
fn launcher_catalog_row_click_installs_repo_entry() {
    let mut store = AppStoreManager::new();
    let added = store.parse_fdroid_repo_lines(
        "org.example.tool|Example Tool|1.2.3|https://f-droid.org/repo/org.example.tool_123.apk\n",
    );
    assert_eq!(added, 1);
    let mut state = LauncherState::new(
        store,
        PackageManagerState::new(),
        Box::new(FakeInstallBackend::new()),
        "m8_repo_dl",
    );

    let action = click_view(&mut state, "catalog:org.example.tool").expect("install action");
    match &action {
        LauncherAction::Install {
            package_id,
            ok,
            message,
        } => {
            assert_eq!(package_id, "org.example.tool");
            assert!(ok);
            assert!(message.contains("Example Tool"));
        }
        other => panic!("unexpected action {other:?}"),
    }
    match &state.install_requests()[0] {
        InstallRequest::Catalog { url, version, .. } => {
            assert_eq!(url, "https://f-droid.org/repo/org.example.tool_123.apk");
            assert_eq!(version, "1.2.3");
        }
        other => panic!("unexpected request {other:?}"),
    }
    assert!(state.packages().get_package("org.example.tool").is_some());
}

#[test]
fn launcher_microg_toggle_flips_store_and_label() {
    let mut state = fake_state("m8_test_dl");
    let action = click_view(&mut state, "toggle:microg").expect("toggle action");
    assert_eq!(action, LauncherAction::ToggleMicroG { enabled: false });
    assert!(!state.microg_enabled());
    assert!(!state.store().microg_config().gms_shim_enabled);
    assert!(state.store().microg_config().enabled_by_default);
    assert!(state
        .view_tree()
        .get_view("toggle:microg")
        .unwrap()
        .text
        .contains("OFF"));

    let action = click_view(&mut state, "toggle:microg").expect("toggle action");
    assert_eq!(action, LauncherAction::ToggleMicroG { enabled: true });
    assert!(state.microg_enabled());
    assert!(state
        .view_tree()
        .get_view("toggle:microg")
        .unwrap()
        .text
        .contains("ON"));
}

#[test]
fn launcher_install_failure_reports_error_status() {
    let mut state = LauncherState::new(
        AppStoreManager::new(),
        PackageManagerState::new(),
        Box::new(FakeInstallBackend::with_failure(AURORA_PACKAGE)),
        "m8_test_dl",
    );
    let action = click_view(&mut state, "install:aurora").expect("install action");
    match action {
        LauncherAction::Install {
            package_id,
            ok,
            message,
        } => {
            assert_eq!(package_id, AURORA_PACKAGE);
            assert!(!ok);
            assert!(message.starts_with("INSTALL FAILED"));
        }
        other => panic!("unexpected action {other:?}"),
    }
    assert!(state.packages().get_package(AURORA_PACKAGE).is_none());
    assert_eq!(state.installs_ok(), 0);
    assert_eq!(state.installs_failed(), 1);
    assert_eq!(state.status_kind(), StatusKind::Error);
    assert!(state.status().starts_with("INSTALL FAILED"));
    // The toggle still works after a failed install.
    assert!(click_view(&mut state, "toggle:microg").unwrap().is_ok());
}

#[test]
fn launcher_install_local_apk_button_requires_path_and_installs() {
    let mut state = fake_state("m8_test_dl");
    let action = click_view(&mut state, "install:apk").expect("apk action");
    match &action {
        LauncherAction::InstallLocalApk { path, ok, message } => {
            assert!(path.is_none());
            assert!(!ok);
            assert!(message.contains("NO LOCAL APK"));
        }
        other => panic!("unexpected action {other:?}"),
    }
    assert!(state.status().contains("NO LOCAL APK SET"));
    assert_eq!(state.installs_failed(), 0);

    let apk = PathBuf::from("demo/com.example.app-1.4.2.apk");
    state.set_local_apk(Some(apk.clone()));
    let action = click_view(&mut state, "install:apk").expect("apk action");
    match &action {
        LauncherAction::InstallLocalApk {
            path: Some(path),
            ok: true,
            ..
        } => assert_eq!(path, &apk),
        other => panic!("unexpected action {other:?}"),
    }
    assert_eq!(state.local_apk(), Some(apk.as_path()));
    assert!(state.packages().get_package("com.example.app").is_some());
    assert_eq!(state.installs_ok(), 1);
    match &state.install_requests()[0] {
        InstallRequest::LocalApk { path } => assert_eq!(path, &apk),
        other => panic!("unexpected request {other:?}"),
    }
    assert!(state
        .view_tree()
        .get_view("app:com.example.app")
        .is_some());
}

#[test]
fn launcher_hover_and_wheel_scroll_route_by_hit_region() {
    let mut store = AppStoreManager::new();
    for i in 0..10 {
        store.parse_fdroid_repo_lines(&format!(
            "org.example.app{i}|Example App {i}|1.0.{i}|https://f-droid.org/repo/org.example.app{i}.apk\n"
        ));
    }
    let mut state = LauncherState::new(
        store,
        PackageManagerState::new(),
        Box::new(FakeInstallBackend::new()),
        "m8_test_dl",
    );

    let (bx, by) = center(&state, "install:fdroid");
    assert_eq!(state.hover(bx, by).as_deref(), Some("install:fdroid"));
    let before = state.hover_events();
    assert!(before >= 1);
    assert_eq!(state.hover(bx + 1, by), Some("install:fdroid".to_string()));
    assert_eq!(state.hover_events(), before, "same hover must not re-count");
    assert_eq!(state.hover(5, 5), None);
    assert_eq!(state.hover_events(), before, "leaving a view is not a hover event");

    assert_eq!(state.catalog_scroll(), 0);
    assert!(!state.scroll_at(100, 300, 1));
    assert!(state.scroll_at(100, 300, -1));
    assert_eq!(state.catalog_scroll(), 48);
    assert!(state.scroll_at(100, 300, -50));
    let max = state.catalog_scroll();
    assert!(max > 48);
    assert!(!state.scroll_at(100, 300, -50), "scroll must clamp at bottom");
    assert_eq!(state.catalog_scroll(), max);

    // Wheel over the installed panel does not move the catalog.
    assert!(!state.scroll_at(700, 300, -3));
    assert_eq!(state.catalog_scroll(), max);
    // First catalog row is scrolled out of the viewport.
    let tree = state.view_tree();
    assert!(tree.get_view(&format!("catalog:{FDROID_PACKAGE}")).is_none());
    assert!(tree
        .views()
        .iter()
        .filter(|v| v.id.starts_with("catalog:"))
        .all(|v| v.rect.y >= 190));

    assert!(state.scroll_at(100, 300, 50));
    assert_eq!(state.catalog_scroll(), 0);
    assert!(state
        .view_tree()
        .get_view(&format!("catalog:{FDROID_PACKAGE}"))
        .is_some());
}

#[test]
fn launcher_installed_panel_scrolls_when_it_overflows() {
    let mut pm = PackageManagerState::new();
    for i in 0..14 {
        pm.install_package(InstalledPackage {
            package_id: format!("org.example.app{i:02}"),
            label: format!("App {i:02}"),
            version: "1.0".to_string(),
            main_activity: ".Main".to_string(),
            apk_path: None,
        });
    }
    let mut state = LauncherState::new(
        AppStoreManager::new(),
        pm,
        Box::new(FakeInstallBackend::new()),
        "m8_test_dl",
    );
    assert_eq!(state.installed_scroll(), 0);
    assert!(state.scroll_at(700, 300, -1));
    assert_eq!(state.installed_scroll(), 48);
    let visible: Vec<String> = state
        .view_tree()
        .views()
        .iter()
        .filter(|v| v.id.starts_with("app:"))
        .map(|v| v.id.clone())
        .collect();
    assert!(!visible.contains(&"app:org.example.app00".to_string()));
    assert!(visible.contains(&"app:org.example.app01".to_string()));
    assert!(visible.len() >= 5);

    // Growing the window clamps the scroll offset back into range.
    state.set_viewport(960, 2000);
    assert_eq!(state.installed_scroll(), 0);
    assert!(state
        .view_tree()
        .get_view("app:org.example.app00")
        .is_some());
}

#[test]
fn launcher_headless_replays_clicks_and_writes_png() {
    let mut state = fake_state("m8_headless_dl");
    let (fx, fy) = center(&state, "install:fdroid");
    let (tx, ty) = center(&state, "toggle:microg");
    let out = std::env::temp_dir().join(format!(
        "minidex_m8_launcher_headless_{}.png",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&out);
    let events = vec![
        HeadlessEvent::Hover(fx, fy),
        HeadlessEvent::Click(fx, fy),
        HeadlessEvent::Click(tx, ty),
        HeadlessEvent::Click(2, 2),
        HeadlessEvent::Scroll(100, 300, -2),
    ];
    let cfg = HeadlessConfig {
        width: Some(960),
        height: Some(640),
        events,
        out_png: Some(out.clone()),
    };
    let report = run_headless(&mut state, &cfg).unwrap();
    assert_eq!(report.clicks, 3);
    assert_eq!(report.actions.len(), 2);
    assert!(matches!(
        &report.actions[0],
        LauncherAction::Install {
            package_id,
            ok: true,
            ..
        } if package_id == FDROID_PACKAGE
    ));
    assert_eq!(
        report.actions[1],
        LauncherAction::ToggleMicroG { enabled: false }
    );
    assert_eq!(report.installed_count, 1);
    assert!(!report.microg_enabled);
    assert_eq!(report.png_path.as_deref(), Some(out.as_path()));
    assert_eq!(report.frames, 1);
    assert!(report.final_status.contains("MICROG SHIM OFF"));

    let bytes = std::fs::read(&out).expect("headless PNG written");
    let bmp = Bitmap::decode_png(&bytes).unwrap();
    assert_eq!((bmp.width, bmp.height), (960, 640));
    let first_pixel = [bmp.rgba[0], bmp.rgba[1], bmp.rgba[2], bmp.rgba[3]];
    assert!(
        bmp.rgba
            .chunks_exact(4)
            .any(|px| px[0] != first_pixel[0] || px[1] != first_pixel[1]),
        "launcher frame must not be a flat color"
    );
    let _ = std::fs::remove_file(&out);
}

#[test]
fn launcher_software_surface_pointer_and_render_flow() {
    let mut state = fake_state("m8_surface_dl");
    let (fx, fy) = center(&state, "install:fdroid");
    assert!(state.pointer_move(fx, fy));
    assert_eq!(state.hovered(), Some("install:fdroid"));
    assert!(!state.pointer_move(fx + 1, fy));
    assert!(state.pointer_click(fx, fy));
    assert!(state.packages().get_package(FDROID_PACKAGE).is_some());
    let (tx, ty) = center(&state, "toggle:microg");
    assert!(state.pointer_click(tx, ty));
    assert!(!state.microg_enabled());

    let bmp = SoftwareSurface::render_frame(&mut state, 800, 600);
    assert_eq!((bmp.width, bmp.height), (800, 600));
    assert_eq!(state.viewport(), (800, 600));
    assert_eq!(state.preferred_size(), (800, 600));
    assert!(state.window_title().contains("microG off"));
    assert_eq!(state.frames_rendered(), 1);
    assert!(!state.wheel(100, 300, -1), "catalog fits, nothing to scroll");
}

#[test]
fn launcher_rows_clip_to_viewport_and_respect_footer() {
    let mut state = fake_state("m8_test_dl");
    state.set_viewport(640, 360);
    let bmp = state.render();
    assert_eq!((bmp.width, bmp.height), (640, 360));
    let tree = state.view_tree();
    let footer_y = tree.get_view("footer").unwrap().rect.y;
    let catalog_rows: Vec<_> = tree
        .views()
        .iter()
        .filter(|v| v.id.starts_with("catalog:"))
        .collect();
    assert!(!catalog_rows.is_empty());
    for view in catalog_rows {
        assert!(view.rect.y >= 190);
        assert!(view.rect.y + view.rect.h <= footer_y - 4);
        assert!(view.rect.h >= 20);
    }
    // Footer click is inert.
    let (fx, fy) = center(&state, "footer");
    assert!(state.click(fx, fy).is_none());
}

#[test]
fn fake_backend_records_requests_and_supports_noop_trait_defaults() {
    struct NullBackend;
    impl InstallBackend for NullBackend {
        fn install(
            &mut self,
            _store: &mut AppStoreManager,
            request: &InstallRequest,
        ) -> Result<InstalledPackage, String> {
            Err(format!("null backend refused {}", request.package_id()))
        }
    }
    let mut state = LauncherState::new(
        AppStoreManager::new(),
        PackageManagerState::new(),
        Box::new(NullBackend),
        "m8_test_dl",
    );
    assert!(state.install_requests().is_empty());
    let action = click_view(&mut state, "install:fdroid").unwrap();
    assert!(!action.is_ok());
    assert!(state.packages().list_packages().is_empty());
    assert!(state.status().contains("null backend refused"));
}
