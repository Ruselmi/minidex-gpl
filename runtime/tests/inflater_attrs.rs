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

fn new_vm() -> (Vm<'static>, Value) {
    let out: &'static mut Vec<u8> = Box::leak(Box::new(Vec::new()));
    let dexes = Dex::parse_container(STUB_DEX).unwrap();
    let mut vm = Vm::new(dexes, out);
    let context = vm.new_object("Landroid/content/Context;").unwrap();
    (vm, context)
}

fn lp_int(vm: &Vm, lp: &Value, key: &str) -> i32 {
    match vm.get_object_field(lp, key) {
        Some(Value::Int(i)) => i,
        other => panic!("field {key} = {other:?}"),
    }
}

fn get_text(vm: &mut Vm, view: &Value) -> String {
    let cls = cls_of(view);
    let v = call(vm, &cls, "getText", "()Ljava/lang/String;", &[view.clone()]);
    vm.value_text(&v)
}

#[test]
fn hint_checked_and_input_type_attributes() {
    let (mut vm, context) = new_vm();

    let edit_node = node(
        "EditText",
        vec![
            ("android:hint", AttrValue::Str("Search".into())),
            ("android:inputType", AttrValue::Int(1)),
            ("android:text", AttrValue::Str("initial".into())),
        ],
        vec![],
    );
    let edit = inflate(&mut vm, &context, &edit_node).expect("inflate EditText");
    assert_eq!(cls_of(&edit), "Landroid/widget/EditText;");
    let hint = call(
        &mut vm,
        "Landroid/widget/EditText;",
        "getHint",
        "()Ljava/lang/CharSequence;",
        &[edit.clone()],
    );
    assert_eq!(vm.value_text(&hint), "Search");
    let input_type = call(
        &mut vm,
        "Landroid/widget/EditText;",
        "getInputType",
        "()I",
        &[edit.clone()],
    );
    assert_eq!(as_int(&input_type), 1);
    assert_eq!(get_text(&mut vm, &edit), "initial");

    let check_node = node(
        "CheckBox",
        vec![
            ("android:checked", AttrValue::Bool(true)),
            ("android:text", AttrValue::Str("Agree".into())),
        ],
        vec![],
    );
    let check = inflate(&mut vm, &context, &check_node).expect("inflate CheckBox");
    assert_eq!(cls_of(&check), "Landroid/widget/CheckBox;");
    let checked = call(
        &mut vm,
        "Landroid/widget/CheckBox;",
        "isChecked",
        "()Z",
        &[check.clone()],
    );
    assert_eq!(as_int(&checked), 1);

    let off_node = node(
        "CheckBox",
        vec![("android:checked", AttrValue::Int(0))],
        vec![],
    );
    let off = inflate(&mut vm, &context, &off_node).expect("inflate unchecked CheckBox");
    let checked = call(
        &mut vm,
        "Landroid/widget/CheckBox;",
        "isChecked",
        "()Z",
        &[off.clone()],
    );
    assert_eq!(as_int(&checked), 0);

    // Unsupported EditText (falls back to TextView) keeps a hint field.
    let text_node = node(
        "TextView",
        vec![("android:hint", AttrValue::Str("fallback hint".into()))],
        vec![],
    );
    let view = inflate(&mut vm, &context, &text_node).expect("inflate TextView");
    assert_eq!(
        vm.get_string_field(&view, "hint").as_deref(),
        Some("fallback hint")
    );
}

#[test]
fn gravity_max_lines_single_line_and_text_all_caps() {
    let (mut vm, context) = new_vm();

    let text_node = node(
        "TextView",
        vec![
            ("android:text", AttrValue::Str("hello world".into())),
            ("android:gravity", AttrValue::Str("center".into())),
            ("android:maxLines", AttrValue::Int(3)),
        ],
        vec![],
    );
    let view = inflate(&mut vm, &context, &text_node).expect("inflate TextView");
    let max_lines = call(
        &mut vm,
        "Landroid/widget/TextView;",
        "getMaxLines",
        "()I",
        &[view.clone()],
    );
    assert_eq!(as_int(&max_lines), 3);

    let single_node = node(
        "TextView",
        vec![
            ("android:text", AttrValue::Str("one line".into())),
            ("android:singleLine", AttrValue::Bool(true)),
        ],
        vec![],
    );
    let single = inflate(&mut vm, &context, &single_node).expect("inflate single line");
    let max_lines = call(
        &mut vm,
        "Landroid/widget/TextView;",
        "getMaxLines",
        "()I",
        &[single.clone()],
    );
    assert_eq!(as_int(&max_lines), 1);

    let caps_node = node(
        "TextView",
        vec![
            ("android:text", AttrValue::Str("Mixed Case".into())),
            ("android:textAllCaps", AttrValue::Bool(true)),
        ],
        vec![],
    );
    let caps = inflate(&mut vm, &context, &caps_node).expect("inflate caps");
    assert_eq!(get_text(&mut vm, &caps), "MIXED CASE");
    assert_eq!(as_int(&vm.get_object_field(&caps, "allCaps").unwrap()), 1);

    let no_caps_node = node(
        "TextView",
        vec![
            ("android:text", AttrValue::Str("Keep Case".into())),
            ("android:textAllCaps", AttrValue::Bool(false)),
        ],
        vec![],
    );
    let no_caps = inflate(&mut vm, &context, &no_caps_node).expect("inflate no caps");
    assert_eq!(get_text(&mut vm, &no_caps), "Keep Case");

    // Plain View has no setGravity, so the resolved gravity lands in the field.
    let view_node = node(
        "View",
        vec![("android:gravity", AttrValue::Int(0x11))],
        vec![],
    );
    let plain = inflate(&mut vm, &context, &view_node).expect("inflate View");
    assert_eq!(
        as_int(&vm.get_object_field(&plain, "gravity").unwrap()),
        0x11
    );
}

#[test]
fn layout_params_and_margins_are_applied() {
    let (mut vm, context) = new_vm();
    let root_node = node(
        "LinearLayout",
        vec![("android:orientation", AttrValue::Int(1))],
        vec![
            node(
                "TextView",
                vec![
                    ("android:id", AttrValue::Int(1)),
                    ("android:text", AttrValue::Str("weighted".into())),
                    ("android:layout_width", AttrValue::Str("match_parent".into())),
                    ("android:layout_height", AttrValue::Int(48)),
                    ("android:layout_weight", AttrValue::Str("1.5".into())),
                    ("android:layout_margin", AttrValue::Int(8)),
                    ("android:layout_marginTop", AttrValue::Int(12)),
                ],
                vec![],
            ),
            node(
                "TextView",
                vec![
                    ("android:id", AttrValue::Int(2)),
                    ("android:text", AttrValue::Str("wrap".into())),
                    ("android:layout_width", AttrValue::Str("wrap_content".into())),
                    ("android:layout_height", AttrValue::Str("wrap_content".into())),
                ],
                vec![],
            ),
        ],
    );
    let root = inflate(&mut vm, &context, &root_node).expect("inflate layout");
    assert_eq!(cls_of(&root), "Landroid/widget/LinearLayout;");

    let first = call(
        &mut vm,
        "Landroid/widget/LinearLayout;",
        "findViewById",
        "(I)Landroid/view/View;",
        &[root.clone(), Value::Int(1)],
    );
    let lp = call(
        &mut vm,
        &cls_of(&first),
        "getLayoutParams",
        "()Landroid/view/ViewGroup$LayoutParams;",
        &[first.clone()],
    );
    assert_eq!(cls_of(&lp), "Landroid/view/ViewGroup$MarginLayoutParams;");
    assert_eq!(lp_int(&vm, &lp, "Landroid/view/ViewGroup$LayoutParams;->width:I"), -1);
    assert_eq!(lp_int(&vm, &lp, "Landroid/view/ViewGroup$LayoutParams;->height:I"), 48);
    assert_eq!(
        lp_int(
            &vm,
            &lp,
            "Landroid/view/ViewGroup$MarginLayoutParams;->leftMargin:I"
        ),
        8
    );
    assert_eq!(
        lp_int(
            &vm,
            &lp,
            "Landroid/view/ViewGroup$MarginLayoutParams;->topMargin:I"
        ),
        12
    );
    assert_eq!(
        lp_int(
            &vm,
            &lp,
            "Landroid/view/ViewGroup$MarginLayoutParams;->rightMargin:I"
        ),
        8
    );
    assert_eq!(
        lp_int(
            &vm,
            &lp,
            "Landroid/view/ViewGroup$MarginLayoutParams;->bottomMargin:I"
        ),
        8
    );
    assert!(matches!(
        vm.get_object_field(&lp, "weight"),
        Some(Value::Float(f)) if (f - 1.5).abs() < 1e-6
    ));

    let second = call(
        &mut vm,
        "Landroid/widget/LinearLayout;",
        "findViewById",
        "(I)Landroid/view/View;",
        &[root.clone(), Value::Int(2)],
    );
    let lp = call(
        &mut vm,
        &cls_of(&second),
        "getLayoutParams",
        "()Landroid/view/ViewGroup$LayoutParams;",
        &[second.clone()],
    );
    assert_eq!(cls_of(&lp), "Landroid/view/ViewGroup$LayoutParams;");
    assert_eq!(lp_int(&vm, &lp, "Landroid/view/ViewGroup$LayoutParams;->width:I"), -2);
    assert_eq!(lp_int(&vm, &lp, "Landroid/view/ViewGroup$LayoutParams;->height:I"), -2);
}

#[test]
fn image_src_stores_field_and_ref_attributes_resolve() {
    let path = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/layout_demo.apk"
    ));
    let apk = Apk::load(path).expect("load layout_demo apk");
    let bytes = apk.read("resources.arsc").expect("read resources.arsc");
    let res = parse_arsc(&bytes).expect("parse resources.arsc");

    let out: &'static mut Vec<u8> = Box::leak(Box::new(Vec::new()));
    let dexes = Dex::parse_container(STUB_DEX).unwrap();
    let mut vm = Vm::new(dexes, out);
    vm.attach_resources(res);
    let context = vm.new_object("Landroid/content/Context;").unwrap();

    let image_node = node(
        "ImageView",
        vec![("android:src", AttrValue::Ref(0x7f040000))],
        vec![],
    );
    let image = inflate(&mut vm, &context, &image_node).expect("inflate ImageView");
    assert_eq!(cls_of(&image), "Landroid/widget/ImageView;");
    assert_eq!(
        as_int(&vm.get_object_field(&image, "src").unwrap()),
        0x7f040000
    );

    let edit_node = node(
        "EditText",
        vec![("android:hint", AttrValue::Ref(ID_STRING))],
        vec![],
    );
    let edit = inflate(&mut vm, &context, &edit_node).expect("inflate EditText");
    let hint = call(
        &mut vm,
        "Landroid/widget/EditText;",
        "getHint",
        "()Ljava/lang/CharSequence;",
        &[edit.clone()],
    );
    assert_eq!(vm.value_text(&hint), "Layout Hello");

    // A ref that resolves to a string is not a valid gravity; nothing is stored.
    let view_node = node(
        "View",
        vec![("android:gravity", AttrValue::Ref(ID_STRING))],
        vec![],
    );
    let view = inflate(&mut vm, &context, &view_node).expect("inflate View");
    assert!(vm.get_object_field(&view, "gravity").is_none());
}
