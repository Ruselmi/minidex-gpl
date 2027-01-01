// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::android::STUB_DEX;
use minidex_runtime::dex::Dex;
use minidex_runtime::inflater::inflate;
use minidex_runtime::layout_xml::{AttrValue, LayoutNode};
use minidex_runtime::vm::{Value, Vm};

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

fn s(v: &str) -> AttrValue {
    AttrValue::Str(v.to_string())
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

fn child_count(vm: &mut Vm, view: &Value) -> i32 {
    let cls = cls_of(view);
    as_int(&call(vm, &cls, "getChildCount", "()I", &[view.clone()]))
}

fn child_at(vm: &mut Vm, view: &Value, index: i32) -> Value {
    let cls = cls_of(view);
    call(
        vm,
        &cls,
        "getChildAt",
        "(I)Landroid/view/View;",
        &[view.clone(), Value::Int(index)],
    )
}

fn find(vm: &mut Vm, root: &Value, id: i32) -> Value {
    let cls = cls_of(root);
    call(
        vm,
        &cls,
        "findViewById",
        "(I)Landroid/view/View;",
        &[root.clone(), Value::Int(id)],
    )
}

fn get_id(vm: &mut Vm, view: &Value) -> i32 {
    let cls = cls_of(view);
    as_int(&call(vm, &cls, "getId", "()I", &[view.clone()]))
}

fn get_visibility(vm: &mut Vm, view: &Value) -> i32 {
    let cls = cls_of(view);
    as_int(&call(vm, &cls, "getVisibility", "()I", &[view.clone()]))
}

fn get_text(vm: &mut Vm, view: &Value) -> String {
    let cls = cls_of(view);
    let v = call(
        vm,
        &cls,
        "getText",
        "()Ljava/lang/String;",
        &[view.clone()],
    );
    vm.value_text(&v)
}

#[test]
fn inflates_linear_layout_with_children_ids_texts_and_orientation() {
    let root_node = node(
        "LinearLayout",
        vec![
            ("android:id", AttrValue::Ref(0x7f050001)),
            ("android:orientation", AttrValue::Int(1)),
            ("android:padding", AttrValue::Int(16)),
        ],
        vec![
            node(
                "TextView",
                vec![
                    ("android:id", AttrValue::Ref(0x7f050002)),
                    ("android:text", s("Hello from minidex")),
                ],
                vec![],
            ),
            node(
                "Button",
                vec![
                    ("android:id", AttrValue::Int(0x7f050003)),
                    ("android:text", s("Click me")),
                    ("android:visibility", AttrValue::Int(4)),
                ],
                vec![],
            ),
            node(
                "FrameLayout",
                vec![("android:id", AttrValue::Ref(0x7f050004))],
                vec![node(
                    "TextView",
                    vec![
                        ("android:id", AttrValue::Ref(0x7f050005)),
                        ("android:text", s("nested")),
                    ],
                    vec![],
                )],
            ),
        ],
    );

    let mut out: Vec<u8> = Vec::new();
    {
        let dexes = Dex::parse_container(STUB_DEX).unwrap();
        let mut vm = Vm::new(dexes, &mut out);
        let context = vm.new_object("Landroid/content/Context;").unwrap();
        let root = inflate(&mut vm, &context, &root_node).expect("inflate layout");

        assert_eq!(cls_of(&root), "Landroid/widget/LinearLayout;");
        assert_eq!(get_id(&mut vm, &root), 0x7f050001);
        assert_eq!(
            as_int(&call(
                &mut vm,
                "Landroid/widget/LinearLayout;",
                "getOrientation",
                "()I",
                &[root.clone()]
            )),
            1
        );
        assert_eq!(child_count(&mut vm, &root), 3);

        let text_view = find(&mut vm, &root, 0x7f050002);
        assert_eq!(cls_of(&text_view), "Landroid/widget/TextView;");
        assert_eq!(get_id(&mut vm, &text_view), 0x7f050002);
        assert_eq!(get_text(&mut vm, &text_view), "Hello from minidex");
        assert_eq!(get_visibility(&mut vm, &text_view), 0);

        let button = find(&mut vm, &root, 0x7f050003);
        assert_eq!(cls_of(&button), "Landroid/widget/Button;");
        assert_eq!(get_text(&mut vm, &button), "Click me");
        assert_eq!(get_visibility(&mut vm, &button), 4);
        assert!(matches!(
            find(&mut vm, &root, 0x7f050004),
            Value::Object(_)
        ));

        let frame = find(&mut vm, &root, 0x7f050004);
        assert_eq!(cls_of(&frame), "Landroid/widget/FrameLayout;");
        assert_eq!(child_count(&mut vm, &frame), 1);
        let deep = find(&mut vm, &root, 0x7f050005);
        assert_eq!(get_text(&mut vm, &deep), "nested");

        assert_eq!(cls_of(&child_at(&mut vm, &root, 0)), "Landroid/widget/TextView;");
        assert_eq!(cls_of(&child_at(&mut vm, &root, 1)), "Landroid/widget/Button;");
        assert_eq!(
            cls_of(&child_at(&mut vm, &root, 2)),
            "Landroid/widget/FrameLayout;"
        );
        let third = child_at(&mut vm, &root, 2);
        assert_eq!(get_id(&mut vm, &third), 0x7f050004);
    }
}

#[test]
fn widget_classes_missing_from_stubs_fall_back_to_generic_views() {
    let root_node = node(
        "FrameLayout",
        vec![("android:id", AttrValue::Ref(0x7f060001))],
        vec![
            node(
                "EditText",
                vec![
                    ("android:id", AttrValue::Ref(0x7f060002)),
                    ("android:text", s("type here")),
                ],
                vec![],
            ),
            node("ImageView", vec![("android:id", AttrValue::Ref(0x7f060003))], vec![]),
            node(
                "ScrollView",
                vec![("android:id", AttrValue::Ref(0x7f060004))],
                vec![node(
                    "TextView",
                    vec![
                        ("android:id", AttrValue::Ref(0x7f060005)),
                        ("android:text", s("scrolled")),
                    ],
                    vec![],
                )],
            ),
            node(
                "com.example.AdBanner",
                vec![("android:id", AttrValue::Ref(0x7f060006))],
                vec![],
            ),
        ],
    );

    let mut out: Vec<u8> = Vec::new();
    {
        let dexes = Dex::parse_container(STUB_DEX).unwrap();
        let has_class = |desc: &str| dexes.iter().any(|d| d.find_class(desc).is_some());
        let expected_edit = if has_class("Landroid/widget/EditText;") {
            "Landroid/widget/EditText;"
        } else {
            "Landroid/widget/TextView;"
        };
        let expected_image = if has_class("Landroid/widget/ImageView;") {
            "Landroid/widget/ImageView;"
        } else {
            "Landroid/view/View;"
        };
        let expected_scroll = if has_class("Landroid/widget/ScrollView;") {
            "Landroid/widget/ScrollView;"
        } else {
            "Landroid/widget/FrameLayout;"
        };
        let mut vm = Vm::new(dexes, &mut out);
        let context = vm.new_object("Landroid/content/Context;").unwrap();
        let root = inflate(&mut vm, &context, &root_node).expect("inflate layout");

        assert_eq!(child_count(&mut vm, &root), 4);

        let edit = find(&mut vm, &root, 0x7f060002);
        assert_eq!(cls_of(&edit), expected_edit);
        assert_eq!(get_text(&mut vm, &edit), "type here");

        let image = find(&mut vm, &root, 0x7f060003);
        assert_eq!(cls_of(&image), expected_image);

        let scroll = find(&mut vm, &root, 0x7f060004);
        assert_eq!(cls_of(&scroll), expected_scroll);
        assert_eq!(child_count(&mut vm, &scroll), 1);
        let scrolled = find(&mut vm, &root, 0x7f060005);
        assert_eq!(get_text(&mut vm, &scrolled), "scrolled");

        let custom = find(&mut vm, &root, 0x7f060006);
        assert_eq!(cls_of(&custom), "Landroid/view/View;");
    }
}

#[test]
fn supports_plain_attribute_names_and_enum_strings() {
    let root_node = node(
        "LinearLayout",
        vec![
            ("id", AttrValue::Int(0x7f070001)),
            ("orientation", s("horizontal")),
        ],
        vec![
            node(
                "TextView",
                vec![
                    ("id", AttrValue::Int(0x7f070002)),
                    ("text", s("plain")),
                    ("visibility", s("gone")),
                ],
                vec![],
            ),
            node(
                "View",
                vec![
                    ("android:id", AttrValue::Ref(0x7f070003)),
                    ("android:visibility", s("invisible")),
                    ("android:enabled", AttrValue::Bool(false)),
                ],
                vec![],
            ),
        ],
    );

    let mut out: Vec<u8> = Vec::new();
    {
        let dexes = Dex::parse_container(STUB_DEX).unwrap();
        let mut vm = Vm::new(dexes, &mut out);
        let context = vm.new_object("Landroid/content/Context;").unwrap();
        let root = inflate(&mut vm, &context, &root_node).expect("inflate layout");

        assert_eq!(get_id(&mut vm, &root), 0x7f070001);
        assert_eq!(
            as_int(&call(
                &mut vm,
                "Landroid/widget/LinearLayout;",
                "getOrientation",
                "()I",
                &[root.clone()]
            )),
            0
        );

        let text_view = find(&mut vm, &root, 0x7f070002);
        assert_eq!(get_text(&mut vm, &text_view), "plain");
        assert_eq!(get_visibility(&mut vm, &text_view), 8);

        let view = find(&mut vm, &root, 0x7f070003);
        assert_eq!(cls_of(&view), "Landroid/view/View;");
        assert_eq!(get_visibility(&mut vm, &view), 4);
        assert_eq!(
            as_int(&call(
                &mut vm,
                "Landroid/view/View;",
                "isEnabled",
                "()Z",
                &[view.clone()]
            )),
            0
        );
    }
}

#[test]
fn children_under_a_non_container_are_rejected() {
    let root_node = node(
        "TextView",
        vec![("android:text", s("leaf"))],
        vec![node("View", vec![], vec![])],
    );
    let mut out: Vec<u8> = Vec::new();
    let dexes = Dex::parse_container(STUB_DEX).unwrap();
    let mut vm = Vm::new(dexes, &mut out);
    let context = vm.new_object("Landroid/content/Context;").unwrap();
    let err = inflate(&mut vm, &context, &root_node).expect_err("should not nest views");
    assert!(err.contains("cannot contain child views"), "{err}");
}
