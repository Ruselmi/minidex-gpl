// SPDX-License-Identifier: GPL-3.0-or-later
//! Typed resources.arsc natives: `Resources.getStringArray`, `getIntArray`,
//! `getColor`, `getDimension`, `getDimensionPixelSize` and
//! `getDimensionPixelOffset`, driven through a real APK (`res_array.apk`).

use minidex_runtime::android::AppSession;
use minidex_runtime::vm::{Fault, Value};
use std::path::Path;

const STRING_ARRAY: i32 = 0x7f020000;
const INT_ARRAY: i32 = 0x7f020001;
const ALIAS_INTS: i32 = 0x7f020002;
const REF_NAMES: i32 = 0x7f020003;
const COLOR_PRIMARY: i32 = 0x7f030000;
const COLOR_ACCENT: i32 = 0x7f030001;
const DIMEN_SPACING: i32 = 0x7f040000;
const DIMEN_GAP: i32 = 0x7f040001;
const DIMEN_TEXT_SIZE: i32 = 0x7f040002;
const DIMEN_HALF: i32 = 0x7f040003;
const STRING_APP: i32 = 0x7f010000;
const MISSING: i32 = 0x7f990000;

fn launch<'w>(out: &'w mut Vec<u8>) -> AppSession<'w> {
    let path = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/res_array.apk"
    ));
    AppSession::launch(path, out).expect("launch res_array apk")
}

fn resources_of(session: &mut AppSession) -> Value {
    session
        .vm
        .call_method(
            &session.activity_class,
            "getResources",
            "()Landroid/content/res/Resources;",
            &[session.activity.clone()],
        )
        .expect("getResources")
        .expect("resources object")
}

fn call_res(
    session: &mut AppSession,
    res: &Value,
    name: &str,
    proto: &str,
    id: i32,
) -> Result<Option<Value>, Fault> {
    session
        .vm
        .call_method(
            "Landroid/content/res/Resources;",
            name,
            proto,
            &[res.clone(), Value::Int(id)],
        )
}

fn string_items(v: &Value) -> Vec<String> {
    let Value::Object(o) = v else {
        panic!("expected string array object, got {v:?}");
    };
    let ob = o.borrow();
    assert_eq!(ob.class, "[Ljava/lang/String;");
    ob.array
        .as_ref()
        .expect("array payload")
        .iter()
        .map(|e| match e {
            Value::Object(s) => s
                .borrow()
                .string
                .clone()
                .expect("string array element must be a String"),
            other => panic!("unexpected string array element {other:?}"),
        })
        .collect()
}

fn int_items(v: &Value) -> Vec<i32> {
    let Value::Object(o) = v else {
        panic!("expected int array object, got {v:?}");
    };
    let ob = o.borrow();
    assert_eq!(ob.class, "[I");
    ob.array
        .as_ref()
        .expect("array payload")
        .iter()
        .map(|e| match e {
            Value::Int(i) => *i,
            other => panic!("unexpected int array element {other:?}"),
        })
        .collect()
}

fn as_int(v: Option<Value>) -> i32 {
    match v {
        Some(Value::Int(i)) => i,
        other => panic!("expected int result, got {other:?}"),
    }
}

fn as_float(v: Option<Value>) -> f32 {
    match v {
        Some(Value::Float(f)) => f,
        other => panic!("expected float result, got {other:?}"),
    }
}

fn assert_not_found(err: Fault) {
    match err {
        Fault::Exc(Value::Object(o)) => {
            assert_eq!(
                o.borrow().class,
                "Landroid/content/res/Resources$NotFoundException;"
            );
        }
        other => panic!("expected NotFoundException, got {other:?}"),
    }
}

#[test]
fn get_string_array_returns_arsc_items() {
    let mut out = Vec::new();
    let mut session = launch(&mut out);
    let res = resources_of(&mut session);

    let v = call_res(
        &mut session,
        &res,
        "getStringArray",
        "(I)[Ljava/lang/String;",
        STRING_ARRAY,
    )
    .expect("getStringArray")
    .expect("string array result");
    assert_eq!(string_items(&v), vec!["alpha", "beta", "gamma"]);

    let v = call_res(
        &mut session,
        &res,
        "getStringArray",
        "(I)[Ljava/lang/String;",
        REF_NAMES,
    )
    .expect("getStringArray refs")
    .expect("string array result");
    assert_eq!(string_items(&v), vec!["ResArray", "Hello array"]);
}

#[test]
fn get_int_array_returns_arsc_items() {
    let mut out = Vec::new();
    let mut session = launch(&mut out);
    let res = resources_of(&mut session);

    let v = call_res(&mut session, &res, "getIntArray", "(I)[I", INT_ARRAY)
        .expect("getIntArray")
        .expect("int array result");
    assert_eq!(int_items(&v), vec![3, 1, 4, 1, 5]);

    let v = call_res(&mut session, &res, "getIntArray", "(I)[I", ALIAS_INTS)
        .expect("getIntArray refs")
        .expect("int array result");
    assert_eq!(int_items(&v), vec![42]);
}

#[test]
fn get_color_returns_argb_pack() {
    let mut out = Vec::new();
    let mut session = launch(&mut out);
    let res = resources_of(&mut session);

    let v = call_res(&mut session, &res, "getColor", "(I)I", COLOR_PRIMARY);
    assert_eq!(as_int(v.expect("getColor")), 0xFF1E88E5u32 as i32);

    let v = call_res(&mut session, &res, "getColor", "(I)I", COLOR_ACCENT);
    assert_eq!(as_int(v.expect("getColor")), 0x80FF0000u32 as i32);
}

#[test]
fn dimension_getters_convert_fixed_point() {
    let mut out = Vec::new();
    let mut session = launch(&mut out);
    let res = resources_of(&mut session);

    for (id, expected) in [
        (DIMEN_SPACING, 16.0f32),
        (DIMEN_GAP, 10.0),
        (DIMEN_TEXT_SIZE, 14.0),
        (DIMEN_HALF, 1.5),
    ] {
        let v = call_res(&mut session, &res, "getDimension", "(I)F", id)
            .expect("getDimension")
            .expect("float result");
        let f = as_float(Some(v));
        assert!(
            (f - expected).abs() < 1e-4,
            "id {id:#x}: expected {expected}, got {f}"
        );
    }

    // getDimensionPixelSize rounds half away from zero.
    for (id, expected) in [
        (DIMEN_SPACING, 16),
        (DIMEN_GAP, 10),
        (DIMEN_TEXT_SIZE, 14),
        (DIMEN_HALF, 2),
    ] {
        let v = call_res(&mut session, &res, "getDimensionPixelSize", "(I)I", id);
        assert_eq!(as_int(v.expect("getDimensionPixelSize")), expected, "id {id:#x}");
    }

    // getDimensionPixelOffset truncates instead of rounding.
    let v = call_res(&mut session, &res, "getDimensionPixelOffset", "(I)I", DIMEN_HALF);
    assert_eq!(as_int(v.expect("getDimensionPixelOffset")), 1);
    let v = call_res(&mut session, &res, "getDimensionPixelOffset", "(I)I", DIMEN_SPACING);
    assert_eq!(as_int(v.expect("getDimensionPixelOffset")), 16);
}

#[test]
fn context_receivers_serve_the_same_values() {
    let mut out = Vec::new();
    let mut session = launch(&mut out);

    let ctx_call = |session: &mut AppSession, name: &str, proto: &str, id: i32| {
        let act = session.activity.clone();
        session
            .vm
            .call_method(&session.activity_class, name, proto, &[act, Value::Int(id)])
    };

    let v = ctx_call(&mut session, "getStringArray", "(I)[Ljava/lang/String;", STRING_ARRAY)
        .expect("Context.getStringArray")
        .expect("string array result");
    assert_eq!(string_items(&v), vec!["alpha", "beta", "gamma"]);

    let v = ctx_call(&mut session, "getIntArray", "(I)[I", INT_ARRAY)
        .expect("Context.getIntArray")
        .expect("int array result");
    assert_eq!(int_items(&v), vec![3, 1, 4, 1, 5]);

    let v = ctx_call(&mut session, "getColor", "(I)I", COLOR_PRIMARY);
    assert_eq!(as_int(v.expect("Context.getColor")), 0xFF1E88E5u32 as i32);

    let v = ctx_call(&mut session, "getDimension", "(I)F", DIMEN_SPACING);
    assert_eq!(as_float(v.expect("Context.getDimension")), 16.0);

    let v = ctx_call(&mut session, "getDimensionPixelSize", "(I)I", DIMEN_SPACING);
    assert_eq!(as_int(v.expect("Context.getDimensionPixelSize")), 16);

    let res = resources_of(&mut session);
    let v = call_res(
        &mut session,
        &res,
        "getString",
        "(I)Ljava/lang/String;",
        STRING_APP,
    )
    .expect("Resources.getString")
    .expect("string result");
    assert_eq!(session.vm.value_text(&v), "ResArray");
}

#[test]
fn missing_or_mistyped_ids_throw_not_found() {
    let mut out = Vec::new();
    let mut session = launch(&mut out);
    let res = resources_of(&mut session);

    let cases = [
        ("getStringArray", "(I)[Ljava/lang/String;", MISSING),
        ("getStringArray", "(I)[Ljava/lang/String;", INT_ARRAY),
        ("getStringArray", "(I)[Ljava/lang/String;", STRING_APP),
        ("getIntArray", "(I)[I", MISSING),
        ("getIntArray", "(I)[I", STRING_ARRAY),
        ("getIntArray", "(I)[I", COLOR_PRIMARY),
        ("getColor", "(I)I", MISSING),
        ("getColor", "(I)I", STRING_APP),
        ("getColor", "(I)I", INT_ARRAY),
        ("getDimension", "(I)F", MISSING),
        ("getDimension", "(I)F", COLOR_PRIMARY),
        ("getDimension", "(I)F", INT_ARRAY),
        ("getDimensionPixelSize", "(I)I", MISSING),
        ("getDimensionPixelSize", "(I)I", COLOR_PRIMARY),
        ("getDimensionPixelOffset", "(I)I", MISSING),
    ];
    for (name, proto, id) in cases {
        let err = call_res(&mut session, &res, name, proto, id)
            .expect_err(&format!("{name}({id:#x}) must throw"));
        assert_not_found(err);
    }
}

#[test]
fn activity_on_create_reads_typed_resources() {
    let mut out = Vec::new();
    let session = launch(&mut out);
    drop(session);
    let log = String::from_utf8_lossy(&out).into_owned();
    assert!(
        log.contains(
            "I/ResArray: words=3:alpha:gamma nums=5:3:5 color=ff1e88e5 spacing=16 px=16 half=2"
        ),
        "unexpected log: {log}"
    );
}
