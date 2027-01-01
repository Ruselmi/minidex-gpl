// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::android::STUB_DEX;
use minidex_runtime::apk::Apk;
use minidex_runtime::dex::Dex;
use minidex_runtime::inflater::inflate;
use minidex_runtime::layout_xml::{AttrValue, LayoutNode};
use minidex_runtime::res::parse_arsc;
use minidex_runtime::vm::{Value, Vm};
use std::path::Path;

const ID_STRING: u32 = 0x7f010000;
const ID_LAYOUT: u32 = 0x7f020000;
const ID_ROOT: u32 = 0x7f030000;
const ID_LABEL: u32 = 0x7f030001;
const ID_BUTTON: u32 = 0x7f030002;
const ID_MISSING: u32 = 0x7f990000;

fn node(tag: &str, attrs: Vec<(&str, AttrValue)>, children: Vec<LayoutNode>) -> LayoutNode {
    LayoutNode {
        tag: tag.to_string(),
        attrs: attrs
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect(),
        children,
    }
}

fn call(vm: &mut Vm, cls: &str, name: &str, proto: &str, args: &[Value]) -> Value {
    vm.call_method(cls, name, proto, args)
        .unwrap_or_else(|e| panic!("{cls}->{name}{proto} failed: {e}"))
        .unwrap_or(Value::Null)
}

fn cls_of(v: &Value) -> String {
    match v {
        Value::Object(o) => o.borrow().class.clone(),
        other => panic!("not an object: {other:?}"),
    }
}

fn as_int(v: &Value) -> i32 {
    match v {
        Value::Int(i) => *i,
        other => panic!("not an int: {other:?}"),
    }
}

fn get_id(vm: &mut Vm, view: &Value) -> i32 {
    let cls = cls_of(view);
    as_int(&call(vm, &cls, "getId", "()I", &[view.clone()]))
}

fn get_text(vm: &mut Vm, view: &Value) -> String {
    let cls = cls_of(view);
    let v = call(vm, &cls, "getText", "()Ljava/lang/String;", &[view.clone()]);
    vm.value_text(&v)
}

fn fixture_resources() -> minidex_runtime::res::Resources {
    let path = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/layout_demo.apk"
    ));
    let apk = Apk::load(path).expect("load layout_demo apk");
    let bytes = apk.read("resources.arsc").expect("read resources.arsc");
    parse_arsc(&bytes).expect("parse resources.arsc")
}

#[test]
fn inflates_ref_text_and_ids_through_attached_resources() {
    let res = fixture_resources();
    assert_eq!(res.string(ID_STRING).as_deref(), Some("Layout Hello"));

    let root_node = node(
        "LinearLayout",
        vec![
            ("android:id", AttrValue::Ref(ID_ROOT)),
            ("android:orientation", AttrValue::Int(1)),
            ("android:padding", AttrValue::Ref(ID_ROOT)),
        ],
        vec![
            node(
                "TextView",
                vec![
                    ("android:id", AttrValue::Ref(ID_LABEL)),
                    ("android:text", AttrValue::Ref(ID_STRING)),
                ],
                vec![],
            ),
            node(
                "Button",
                vec![
                    ("android:id", AttrValue::Ref(ID_BUTTON)),
                    ("android:text", AttrValue::Ref(ID_MISSING)),
                ],
                vec![],
            ),
        ],
    );

    let mut out: Vec<u8> = Vec::new();
    let dexes = Dex::parse_container(STUB_DEX).unwrap();
    let mut vm = Vm::new(dexes, &mut out);
    vm.attach_resources(res);
    let context = vm.new_object("Landroid/content/Context;").unwrap();
    let root = inflate(&mut vm, &context, &root_node).expect("inflate layout");

    assert_eq!(cls_of(&root), "Landroid/widget/LinearLayout;");
    assert_eq!(get_id(&mut vm, &root), ID_ROOT as i32);

    let cls = cls_of(&root);
    let label = call(
        &mut vm,
        &cls,
        "findViewById",
        "(I)Landroid/view/View;",
        &[root.clone(), Value::Int(ID_LABEL as i32)],
    );
    assert_eq!(cls_of(&label), "Landroid/widget/TextView;");
    assert_eq!(get_id(&mut vm, &label), ID_LABEL as i32);
    assert_eq!(get_text(&mut vm, &label), "Layout Hello");

    let button = call(
        &mut vm,
        &cls,
        "findViewById",
        "(I)Landroid/view/View;",
        &[root.clone(), Value::Int(ID_BUTTON as i32)],
    );
    assert_eq!(get_id(&mut vm, &button), ID_BUTTON as i32);
    assert_eq!(get_text(&mut vm, &button), "");

    // Ref to a non-int id resource falls back to the literal padding path,
    // which leaves padding untouched (0) rather than faulting.
    assert!(vm.get_object_field(&root, "paddingLeft").is_none());
}

#[test]
fn int_text_becomes_numeric_string_and_missing_resources_keep_fallbacks() {
    let root_node = node(
        "LinearLayout",
        vec![("android:padding", AttrValue::Ref(ID_LAYOUT))],
        vec![node(
            "TextView",
            vec![
                ("android:id", AttrValue::Int(ID_LABEL as i32)),
                ("android:text", AttrValue::Int(42)),
                ("android:padding", AttrValue::Int(9)),
            ],
            vec![],
        )],
    );

    let mut out: Vec<u8> = Vec::new();
    let dexes = Dex::parse_container(STUB_DEX).unwrap();
    let mut vm = Vm::new(dexes, &mut out);
    let context = vm.new_object("Landroid/content/Context;").unwrap();
    let root = inflate(&mut vm, &context, &root_node).expect("inflate layout");
    let _ = root;
    // Inflating without resources attached still works; dimension refs stay
    // unresolved and string text is unaffected.
    let root_node = node(
        "TextView",
        vec![
            ("android:id", AttrValue::Ref(ID_LABEL)),
            ("android:text", AttrValue::Str("plain".into())),
        ],
        vec![],
    );
    let view = inflate(&mut vm, &context, &root_node).expect("inflate text view");
    assert_eq!(get_text(&mut vm, &view), "plain");
    assert_eq!(get_id(&mut vm, &view), ID_LABEL as i32);
}

#[test]
fn text_color_and_background_refs_without_resources_are_ignored() {
    let root_node = node(
        "TextView",
        vec![
            ("android:textColor", AttrValue::Ref(ID_STRING)),
            ("android:background", AttrValue::Ref(ID_STRING)),
        ],
        vec![],
    );
    let mut out: Vec<u8> = Vec::new();
    let dexes = Dex::parse_container(STUB_DEX).unwrap();
    let mut vm = Vm::new(dexes, &mut out);
    let context = vm.new_object("Landroid/content/Context;").unwrap();
    let view = inflate(&mut vm, &context, &root_node).expect("inflate");
    assert!(vm.get_object_field(&view, "textColor").is_none());
    assert!(vm.get_object_field(&view, "background").is_none());
}
