// SPDX-License-Identifier: GPL-3.0-or-later
//! M6.4 theme/style attribute resolution: `resources.arsc` style bags with
//! parent chains and `?attr` indirections, the `resolve_theme_attr`/
//! `style_entries` APIs, and the stub `Resources.Theme` /
//! `TypedArray` bridge driven through `m6_theme.apk`.

use minidex_runtime::android::AppSession;
use minidex_runtime::apk::Apk;
use minidex_runtime::res::{parse_arsc, ResValue};
use minidex_runtime::vm::Value;
use std::path::Path;

const ATTR_COLOR_PRIMARY: u32 = 0x7f010000;
const ATTR_TEXT_COLOR: u32 = 0x7f010001;
const ATTR_TEXT_SIZE: u32 = 0x7f010002;
const ATTR_IS_ENABLED: u32 = 0x7f010003;
const ATTR_TITLE: u32 = 0x7f010004;
const ATTR_DIVIDER: u32 = 0x7f010005;
const ATTR_MISSING: u32 = 0x7f010006;

const COLOR_PRIMARY: u32 = 0x7f020000;
const COLOR_ACCENT: u32 = 0x7f020001;
const STRING_TITLE: u32 = 0x7f030001;
const DIMEN_TEXT_SIZE: u32 = 0x7f040000;
const STYLE_BASE: u32 = 0x7f050000;
const STYLE_APPCOMPAT: u32 = 0x7f050001;
const STYLE_DERIVED: u32 = 0x7f050002;

const TYPE_REFERENCE: u8 = 0x01;
const TYPE_STRING: u8 = 0x03;
const TYPE_DIMENSION: u8 = 0x05;
const TYPE_INT_BOOLEAN: u8 = 0x12;
const TYPE_INT_COLOR_ARGB8: u8 = 0x1c;

const COLOR_PRIMARY_ARGB: u32 = 0xff1e88e5;
const COLOR_ACCENT_ARGB: u32 = 0xff00c853;
const DIMEN_16DP: u32 = 0x0000_1001;

const EXPECTED_SUMMARY: &str = "cp=ff1e88e5 tc=ff1e88e5 size=16 dim=16 en=true title=Theme Title div=ff1e88e5 missing=-1 has=true value=false type=0 attr=ff1e88e5 colorType=28";
const EXPECTED_DERIVED: &str = "ff1e88e5/Theme Title/false/ff00c853";

fn fixture_apk() -> &'static Path {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/m6_theme.apk"
    ))
}

fn table() -> minidex_runtime::res::Resources {
    let apk = Apk::load(fixture_apk()).expect("load m6_theme.apk");
    let bytes = apk.read("resources.arsc").expect("read resources.arsc");
    parse_arsc(&bytes).expect("parse resources.arsc")
}

fn rv(name: u32, data_type: u8, data: u32) -> ResValue {
    ResValue {
        name,
        data_type,
        data,
    }
}

#[test]
fn style_and_attr_names_come_from_arsc() {
    let res = table();
    assert_eq!(res.name(ATTR_COLOR_PRIMARY).as_deref(), Some("colorPrimary"));
    assert_eq!(res.type_name(ATTR_COLOR_PRIMARY).as_deref(), Some("attr"));
    assert_eq!(res.name(ATTR_TITLE).as_deref(), Some("title"));
    assert_eq!(res.name(COLOR_PRIMARY).as_deref(), Some("primary"));
    assert_eq!(res.type_name(COLOR_PRIMARY).as_deref(), Some("color"));
    assert_eq!(res.name(COLOR_ACCENT).as_deref(), Some("accent"));
    assert_eq!(res.name(DIMEN_TEXT_SIZE).as_deref(), Some("text_size"));
    assert_eq!(res.type_name(DIMEN_TEXT_SIZE).as_deref(), Some("dimen"));
    assert_eq!(
        res.name(STYLE_APPCOMPAT).as_deref(),
        Some("Theme.AppCompat")
    );
    assert_eq!(res.type_name(STYLE_APPCOMPAT).as_deref(), Some("style"));
    assert!(res.is_style(STYLE_APPCOMPAT));
    assert!(res.is_style(STYLE_DERIVED));
    assert!(!res.is_style(COLOR_PRIMARY));
    assert!(!res.is_style(ATTR_COLOR_PRIMARY));
}

#[test]
fn resolve_theme_attr_follows_refs_parents_and_attr_refs() {
    let res = table();

    // Direct reference to a color.
    assert_eq!(
        res.resolve_theme_attr(STYLE_APPCOMPAT, ATTR_COLOR_PRIMARY),
        Some(rv(ATTR_COLOR_PRIMARY, TYPE_INT_COLOR_ARGB8, COLOR_PRIMARY_ARGB))
    );
    // Child (Theme.AppCompat) overrides the parent (Theme.Base) value.
    assert_eq!(
        res.resolve_theme_attr(STYLE_APPCOMPAT, ATTR_TEXT_COLOR),
        Some(rv(ATTR_TEXT_COLOR, TYPE_INT_COLOR_ARGB8, COLOR_PRIMARY_ARGB))
    );
    assert_eq!(
        res.resolve_theme_attr(STYLE_BASE, ATTR_TEXT_COLOR),
        Some(rv(ATTR_TEXT_COLOR, TYPE_INT_COLOR_ARGB8, COLOR_ACCENT_ARGB))
    );
    // Inherited boolean from the parent, through a reference to a dimension.
    assert_eq!(
        res.resolve_theme_attr(STYLE_APPCOMPAT, ATTR_IS_ENABLED),
        Some(rv(ATTR_IS_ENABLED, TYPE_INT_BOOLEAN, 0xffff_ffff))
    );
    assert_eq!(
        res.resolve_theme_attr(STYLE_APPCOMPAT, ATTR_TEXT_SIZE),
        Some(rv(ATTR_TEXT_SIZE, TYPE_DIMENSION, DIMEN_16DP))
    );
    let title = res
        .resolve_theme_attr(STYLE_APPCOMPAT, ATTR_TITLE)
        .expect("inherited title");
    assert_eq!(title.data_type, TYPE_STRING);
    assert_eq!(res.string(STRING_TITLE).as_deref(), Some("Theme Title"));
    // `?attr/colorPrimary` indirection.
    assert_eq!(
        res.resolve_theme_attr(STYLE_APPCOMPAT, ATTR_DIVIDER),
        Some(rv(ATTR_DIVIDER, TYPE_INT_COLOR_ARGB8, COLOR_PRIMARY_ARGB))
    );
    // Three-level chain: Derived -> AppCompat -> Base.
    assert_eq!(
        res.resolve_theme_attr(STYLE_DERIVED, ATTR_TEXT_COLOR),
        Some(rv(ATTR_TEXT_COLOR, TYPE_INT_COLOR_ARGB8, COLOR_PRIMARY_ARGB))
    );
    // Grandchild overrides the inherited boolean.
    assert_eq!(
        res.resolve_theme_attr(STYLE_DERIVED, ATTR_IS_ENABLED),
        Some(rv(ATTR_IS_ENABLED, TYPE_INT_BOOLEAN, 0))
    );
    assert_eq!(
        res.resolve_theme_attr(STYLE_DERIVED, ATTR_TEXT_SIZE),
        Some(rv(ATTR_TEXT_SIZE, TYPE_DIMENSION, DIMEN_16DP))
    );

    // Missing attributes and non-style ids resolve to None.
    assert_eq!(res.resolve_theme_attr(STYLE_APPCOMPAT, ATTR_MISSING), None);
    assert_eq!(res.resolve_theme_attr(COLOR_PRIMARY, ATTR_COLOR_PRIMARY), None);
    assert_eq!(res.resolve_theme_attr(0x7f990000, ATTR_COLOR_PRIMARY), None);
}

#[test]
fn raw_style_attrs_and_effective_entries() {
    let res = table();

    // Raw (unresolved) item of a style chain.
    assert_eq!(
        res.style_attr(STYLE_APPCOMPAT, ATTR_COLOR_PRIMARY),
        Some(rv(ATTR_COLOR_PRIMARY, TYPE_REFERENCE, COLOR_PRIMARY))
    );
    assert_eq!(
        res.style_attr(STYLE_DERIVED, ATTR_TITLE),
        Some(rv(ATTR_TITLE, TYPE_REFERENCE, STRING_TITLE))
    );
    assert_eq!(res.style_attr(STYLE_BASE, ATTR_COLOR_PRIMARY), None);

    let entries = res.style_entries(STYLE_APPCOMPAT).expect("style entries");
    // AppCompat: 4 own attrs + Base's isEnabled/title (textColor overridden).
    assert_eq!(entries.len(), 6);
    let find = |attr: u32| entries.iter().find(|e| e.name == attr).copied();
    assert_eq!(
        find(ATTR_COLOR_PRIMARY),
        Some(rv(ATTR_COLOR_PRIMARY, TYPE_INT_COLOR_ARGB8, COLOR_PRIMARY_ARGB))
    );
    assert_eq!(
        find(ATTR_TEXT_COLOR),
        Some(rv(ATTR_TEXT_COLOR, TYPE_INT_COLOR_ARGB8, COLOR_PRIMARY_ARGB))
    );
    assert_eq!(
        find(ATTR_DIVIDER),
        Some(rv(ATTR_DIVIDER, TYPE_INT_COLOR_ARGB8, COLOR_PRIMARY_ARGB))
    );
    assert_eq!(
        find(ATTR_IS_ENABLED),
        Some(rv(ATTR_IS_ENABLED, TYPE_INT_BOOLEAN, 0xffff_ffff))
    );

    // Attr entries themselves are parsed (empty complex entries).
    assert!(res.has_bag(ATTR_COLOR_PRIMARY));
    assert!(res.has_bag(STYLE_APPCOMPAT));
    assert_eq!(res.style_entries(COLOR_PRIMARY), None);

    // The stub-Theme bridge encodes style entries as attr:type:data:text.
    let payload = res.string_array(STYLE_APPCOMPAT).expect("style payload");
    assert_eq!(payload.len(), 6);
    assert!(payload
        .iter()
        .any(|s| s == &format!("{}:{}:{}:", ATTR_COLOR_PRIMARY, TYPE_INT_COLOR_ARGB8, COLOR_PRIMARY_ARGB)));
    assert!(payload
        .iter()
        .any(|s| *s == format!("{}:{}:{}:Theme Title", ATTR_TITLE, TYPE_STRING, 1)));
    // Non-style bags keep regular string-array behavior.
    assert_eq!(res.string_array(COLOR_PRIMARY), None);
}

fn launch<'w>(out: &'w mut Vec<u8>) -> AppSession<'w> {
    AppSession::launch(fixture_apk(), out).expect("launch m6_theme apk")
}

#[test]
fn fixture_obtain_styled_attributes_resolves_theme_values() {
    let mut out = Vec::new();
    {
        let mut session = launch(&mut out);
        assert_eq!(session.manifest.package, "com.example.m6theme");
        assert_eq!(
            session.manifest.main_activity.as_deref(),
            Some("com.example.m6theme.MainActivity")
        );

        let summary = session
            .vm
            .call_method(
                &session.activity_class,
                "summary",
                "()Ljava/lang/String;",
                &[session.activity.clone()],
            )
            .expect("summary")
            .expect("summary value");
        assert_eq!(session.vm.value_text(&summary), EXPECTED_SUMMARY);

        let derived = session
            .vm
            .call_method(
                &session.activity_class,
                "derivedSummary",
                "()Ljava/lang/String;",
                &[session.activity.clone()],
            )
            .expect("derivedSummary")
            .expect("derivedSummary value");
        assert_eq!(session.vm.value_text(&derived), EXPECTED_DERIVED);

        // TypedArray objects produced by Theme.obtainStyledAttributes are
        // ordinary Java objects with resolved typed entries.
        let ta = session
            .vm
            .call_method(
                &session.activity_class,
                "lastArray",
                "()Landroid/content/res/TypedArray;",
                &[session.activity.clone()],
            )
            .expect("lastArray")
            .expect("typed array");
        assert!(matches!(ta, Value::Object(_)));
        let len = session
            .vm
            .call_method(
                "Landroid/content/res/TypedArray;",
                "length",
                "()I",
                &[ta.clone()],
            )
            .expect("length")
            .expect("length value");
        assert_eq!(session.vm.value_text(&len), "7");
        let color = session
            .vm
            .call_method(
                "Landroid/content/res/TypedArray;",
                "getColor",
                "(II)I",
                &[ta.clone(), Value::Int(5), Value::Int(0)],
            )
            .expect("getColor")
            .expect("color value");
        match color {
            Value::Int(i) => assert_eq!(i, 0xff1e88e5u32 as i32),
            other => panic!("expected int color, got {other:?}"),
        }
        let title = session
            .vm
            .call_method(
                "Landroid/content/res/TypedArray;",
                "getString",
                "(I)Ljava/lang/String;",
                &[ta, Value::Int(4)],
            )
            .expect("getString")
            .expect("string value");
        assert_eq!(session.vm.value_text(&title), "Theme Title");
    }
    let log = String::from_utf8(out).expect("utf-8 log");
    assert!(
        log.contains(&format!("I/M6Theme: {EXPECTED_SUMMARY}")),
        "missing summary log: {log}"
    );
    assert!(
        log.contains(&format!("I/M6Theme: {EXPECTED_DERIVED}")),
        "missing derived log: {log}"
    );
}
