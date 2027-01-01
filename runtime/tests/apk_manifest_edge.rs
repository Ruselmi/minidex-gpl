// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::apk::{
    parse_manifest, Apk, Component, ComponentKind, Manifest,
};
use std::path::{Path, PathBuf};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn load(name: &str) -> Apk {
    Apk::load(&fixture(name)).unwrap_or_else(|e| panic!("load {name}: {e}"))
}

fn manifest(name: &str) -> Manifest {
    let apk = load(name);
    let bytes = apk
        .read("AndroidManifest.xml")
        .unwrap_or_else(|e| panic!("read manifest from {name}: {e}"));
    let parsed = parse_manifest(&bytes).unwrap_or_else(|e| panic!("parse {name}: {e}"));
    assert_eq!(parsed.package, apk.manifest.package);
    assert_eq!(parsed.main_activity, apk.manifest.main_activity);
    parsed
}

fn component<'a>(m: &'a Manifest, name: &str) -> &'a Component {
    m.components
        .iter()
        .find(|c| c.name == name)
        .unwrap_or_else(|| panic!("missing component {name} in {:?}", m.components))
}

#[test]
fn activity_alias_with_main_launcher_is_the_launchable_entry() {
    let m = manifest("manifest_edge_alias.apk");
    assert_eq!(m.package, "com.example.alias");
    assert_eq!(m.application_label.as_deref(), Some("Alias Demo"));
    assert_eq!(
        m.main_activity.as_deref(),
        Some("com.example.alias.LauncherAlias")
    );
    assert_eq!(m.components.len(), 2);
    let real = component(&m, "com.example.alias.RealActivity");
    assert_eq!(real.kind, ComponentKind::Activity);
    let alias = component(&m, "com.example.alias.LauncherAlias");
    assert_eq!(alias.kind, ComponentKind::Activity);
    assert_eq!(alias.exported, Some(true));
}

#[test]
fn multiple_activities_pick_only_the_main_launcher() {
    let m = manifest("manifest_edge_multi.apk");
    assert_eq!(m.package, "com.example.multi");
    assert_eq!(
        m.main_activity.as_deref(),
        Some("com.example.multi.MainActivity")
    );
    assert_eq!(m.components.len(), 4);
    let names: Vec<&str> = m.components.iter().map(|c| c.name.as_str()).collect();
    assert!(names.contains(&"com.example.multi.SettingsActivity"));
    assert!(names.contains(&"com.example.multi.SecondActivity"));
    assert!(names.contains(&"com.example.multi.MainActivity"));
    assert!(names.contains(&"com.example.multi.ViewerActivity"));
}

#[test]
fn relative_and_fully_qualified_activity_names_resolve() {
    let m = manifest("manifest_edge_names.apk");
    assert_eq!(m.package, "com.example.names");
    assert_eq!(
        m.main_activity.as_deref(),
        Some("com.other.FullyQualifiedActivity")
    );
    let names: Vec<&str> = m.components.iter().map(|c| c.name.as_str()).collect();
    assert!(names.contains(&"com.example.names.RelativeActivity"));
    assert!(names.contains(&"com.example.names.BareActivity"));
    assert!(names.contains(&"com.example.names.sub.NestedActivity"));
    assert!(names.contains(&"com.other.FullyQualifiedActivity"));
    assert!(names.contains(&"com.example.names.AliasToOther"));
    assert_eq!(m.components.len(), 5);
}

#[test]
fn exported_attribute_is_optional_and_prefix_stripped() {
    let m = manifest("manifest_edge_noexport.apk");
    assert_eq!(m.package, "com.example.export");
    assert_eq!(
        component(&m, "com.example.export.NoExportActivity").exported,
        None
    );
    assert_eq!(
        component(&m, "com.example.export.TrueActivity").exported,
        Some(true)
    );
    assert_eq!(
        component(&m, "com.example.export.FalseActivity").exported,
        Some(false)
    );
    let svc = component(&m, "com.example.export.NoExportService");
    assert_eq!(svc.kind, ComponentKind::Service);
    assert_eq!(svc.exported, None);
    let rcv = component(&m, "com.example.export.NoExportReceiver");
    assert_eq!(rcv.kind, ComponentKind::Receiver);
    assert_eq!(rcv.exported, Some(true));
    assert_eq!(
        m.main_activity.as_deref(),
        Some("com.example.export.NoExportActivity")
    );
}

#[test]
fn unicode_application_label_survives_axml_string_pool() {
    let m = manifest("manifest_edge_unicode.apk");
    assert_eq!(m.package, "com.example.unicode");
    assert_eq!(
        m.application_label.as_deref(),
        Some("Caf\u{e9} \u{2615} \u{65e5}\u{672c}\u{8a9e} \u{1f680}")
    );
    assert_eq!(
        m.main_activity.as_deref(),
        Some("com.example.unicode.MainActivity")
    );
}

#[test]
fn missing_uses_sdk_leaves_bounds_unset() {
    let m = manifest("manifest_edge_nosdk.apk");
    assert_eq!(m.package, "com.example.nosdk");
    assert_eq!(m.min_sdk, None);
    assert_eq!(m.target_sdk, None);
    assert_eq!(m.version_code, Some(3));
    assert_eq!(m.version_name.as_deref(), Some("0.3"));
    assert_eq!(
        m.main_activity.as_deref(),
        Some("com.example.nosdk.MainActivity")
    );
}

#[test]
fn malformed_and_truncated_manifests_are_rejected() {
    assert!(parse_manifest(b"").is_err());
    assert!(parse_manifest(b"<manifest package=\"x\"/>").is_err());
    assert!(parse_manifest(&[0x03, 0x00, 0x08, 0x00]).is_err());

    let cases = [
        ("manifest_edge_plainxml.apk", "not an Android binary XML manifest"),
        ("manifest_edge_truncated.apk", "string pool string truncated"),
        ("manifest_edge_badpool.apk", "string pool offsets out of range"),
        ("manifest_edge_badattr.apk", "attribute truncated"),
        ("manifest_edge_nomanifest.apk", "no AndroidManifest.xml in apk"),
    ];
    for (name, needle) in cases {
        let err = match Apk::load(&fixture(name)) {
            Ok(_) => panic!("{name}: expected Apk::load to fail"),
            Err(e) => e,
        };
        assert!(
            err.contains(needle),
            "{name}: expected error containing {needle:?}, got {err:?}"
        );
    }
}
