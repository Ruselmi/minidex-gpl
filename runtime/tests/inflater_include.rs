// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::android::STUB_DEX;
use minidex_runtime::apk::Apk;
use minidex_runtime::dex::Dex;
use minidex_runtime::inflater::inflate;
use minidex_runtime::layout_xml::{AttrValue, LayoutNode};
use minidex_runtime::res::parse_arsc;
use minidex_runtime::vm::{Value, Vm};
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

const LAYOUT_ID: u32 = 0x7f020000;
const ID_TARGET_ROOT: u32 = 0x7f030010;
const ID_TARGET_TEXT: u32 = 0x7f030011;
const ID_OVERRIDE: u32 = 0x7f030020;

fn ln(tag: &str, attrs: Vec<(&str, AttrValue)>, children: Vec<LayoutNode>) -> LayoutNode {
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

fn text_view(text: &str) -> LayoutNode {
    ln("TextView", vec![("text", s(text))], vec![])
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
    for proto in ["()Ljava/lang/CharSequence;", "()Ljava/lang/String;"] {
        if let Ok(Some(v)) = vm.call_method(&cls, "getText", proto, &[view.clone()]) {
            return vm.value_text(&v);
        }
    }
    vm.get_string_field(view, "text")
        .unwrap_or_else(|| panic!("{cls}->getText() failed"))
}

fn fixture_path() -> PathBuf {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/layout_demo.apk"
    ))
    .to_path_buf()
}

fn write_len8(data: &mut Vec<u8>, n: usize) {
    if n < 0x80 {
        data.push(n as u8);
    } else {
        data.push(0x80 | ((n >> 8) as u8));
        data.push((n & 0xff) as u8);
    }
}

fn string_pool(strings: &[String]) -> Vec<u8> {
    let mut offsets = Vec::with_capacity(strings.len());
    let mut data = Vec::new();
    for text in strings {
        offsets.push(data.len() as u32);
        let raw = text.as_bytes();
        write_len8(&mut data, text.encode_utf16().count());
        write_len8(&mut data, raw.len());
        data.extend_from_slice(raw);
        data.push(0);
    }
    while data.len() % 4 != 0 {
        data.push(0);
    }
    let count = strings.len() as u32;
    let header_size = 28u32;
    let strings_start = header_size + 4 * count;
    let size = strings_start as usize + data.len();
    let mut out = Vec::new();
    out.extend_from_slice(&0x0001u16.to_le_bytes());
    out.extend_from_slice(&(header_size as u16).to_le_bytes());
    out.extend_from_slice(&(size as u32).to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0x100u32.to_le_bytes());
    out.extend_from_slice(&strings_start.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    for off in offsets {
        out.extend_from_slice(&off.to_le_bytes());
    }
    out.extend_from_slice(&data);
    out
}

struct XmlBuilder {
    strings: Vec<String>,
    chunks: Vec<Vec<u8>>,
}

impl XmlBuilder {
    fn new() -> Self {
        Self {
            strings: Vec::new(),
            chunks: Vec::new(),
        }
    }

    fn intern(&mut self, value: &str) -> u32 {
        if let Some(i) = self.strings.iter().position(|x| x == value) {
            return i as u32;
        }
        self.strings.push(value.to_string());
        (self.strings.len() - 1) as u32
    }

    fn element(&mut self, node: &LayoutNode) {
        let name_idx = self.intern(&node.tag);
        let mut attr_bytes = Vec::new();
        for (name, value) in &node.attrs {
            let name_idx = self.intern(name);
            let (dtype, data, raw) = match value {
                AttrValue::Str(v) => {
                    let idx = self.intern(v);
                    (0x03u8, idx, idx)
                }
                AttrValue::Int(i) => (0x10u8, *i as u32, 0xffff_ffff),
                AttrValue::Bool(b) => (0x12u8, *b as u32, 0xffff_ffff),
                AttrValue::Ref(id) => (0x01u8, *id, 0xffff_ffff),
                AttrValue::Other => (0x00u8, 0, 0xffff_ffff),
            };
            attr_bytes.extend_from_slice(&0xffff_ffffu32.to_le_bytes());
            attr_bytes.extend_from_slice(&name_idx.to_le_bytes());
            attr_bytes.extend_from_slice(&raw.to_le_bytes());
            attr_bytes.extend_from_slice(&8u16.to_le_bytes());
            attr_bytes.push(0);
            attr_bytes.push(dtype);
            attr_bytes.extend_from_slice(&data.to_le_bytes());
        }
        let size = (16 + 20 + attr_bytes.len()) as u32;
        let mut chunk = Vec::new();
        chunk.extend_from_slice(&0x0102u16.to_le_bytes());
        chunk.extend_from_slice(&16u16.to_le_bytes());
        chunk.extend_from_slice(&size.to_le_bytes());
        chunk.extend_from_slice(&1u32.to_le_bytes());
        chunk.extend_from_slice(&0xffff_ffffu32.to_le_bytes());
        chunk.extend_from_slice(&0xffff_ffffu32.to_le_bytes());
        chunk.extend_from_slice(&name_idx.to_le_bytes());
        chunk.extend_from_slice(&20u16.to_le_bytes());
        chunk.extend_from_slice(&20u16.to_le_bytes());
        chunk.extend_from_slice(&(node.attrs.len() as u16).to_le_bytes());
        chunk.extend_from_slice(&0u16.to_le_bytes());
        chunk.extend_from_slice(&0u16.to_le_bytes());
        chunk.extend_from_slice(&0u16.to_le_bytes());
        chunk.extend_from_slice(&attr_bytes);
        self.chunks.push(chunk);

        for child in &node.children {
            self.element(child);
        }

        let end_name = self.intern(&node.tag);
        let mut end = Vec::new();
        end.extend_from_slice(&0x0103u16.to_le_bytes());
        end.extend_from_slice(&16u16.to_le_bytes());
        end.extend_from_slice(&24u32.to_le_bytes());
        end.extend_from_slice(&1u32.to_le_bytes());
        end.extend_from_slice(&0xffff_ffffu32.to_le_bytes());
        end.extend_from_slice(&0xffff_ffffu32.to_le_bytes());
        end.extend_from_slice(&end_name.to_le_bytes());
        self.chunks.push(end);
    }

    fn bytes(self) -> Vec<u8> {
        let pool = string_pool(&self.strings);
        let mut payload = pool;
        for chunk in &self.chunks {
            payload.extend_from_slice(chunk);
        }
        let mut out = Vec::new();
        out.extend_from_slice(&0x0003u16.to_le_bytes());
        out.extend_from_slice(&8u16.to_le_bytes());
        out.extend_from_slice(&((8 + payload.len()) as u32).to_le_bytes());
        out.extend_from_slice(&payload);
        out
    }
}

fn layout_xml(root: &LayoutNode) -> Vec<u8> {
    let mut builder = XmlBuilder::new();
    builder.element(root);
    builder.bytes()
}

static TEMP_COUNTER: AtomicUsize = AtomicUsize::new(0);

struct TempApk {
    path: PathBuf,
}

impl Drop for TempApk {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

fn temp_apk(layout_root: &LayoutNode) -> TempApk {
    let base = Apk::load(&fixture_path()).expect("load layout_demo apk");
    let manifest = base.read("AndroidManifest.xml").expect("manifest");
    let arsc = base.read("resources.arsc").expect("resources.arsc");
    let layout = layout_xml(layout_root);

    let n = TEMP_COUNTER.fetch_add(1, Ordering::SeqCst);
    let path = std::env::temp_dir().join(format!(
        "minidex_inflater_include_{}_{}.apk",
        std::process::id(),
        n
    ));
    let file = File::create(&path).expect("create temp apk");
    let mut zip = zip::ZipWriter::new(file);
    let opts =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let mut add = |name: &str, bytes: &[u8]| {
        zip.start_file(name, opts).expect("start zip entry");
        zip.write_all(bytes).expect("write zip entry");
    };
    add("AndroidManifest.xml", &manifest);
    add("resources.arsc", &arsc);
    add("res/layout/activity_main.xml", &layout);
    zip.finish().expect("finish apk");
    TempApk { path }
}

fn with_vm<F: FnOnce(&mut Vm, &Value)>(apk_path: &Path, f: F) {
    let mut out: Vec<u8> = Vec::new();
    let dexes = Dex::parse_container(STUB_DEX).unwrap();
    let mut vm = Vm::new(dexes, &mut out);
    let apk = Apk::load(apk_path).expect("load apk");
    let arsc = apk.read("resources.arsc").expect("read resources.arsc");
    let resources = parse_arsc(&arsc).expect("parse resources.arsc");
    vm.attach_apk(apk);
    vm.attach_resources(resources);
    let context = vm.new_object("Landroid/content/Context;").unwrap();
    f(&mut vm, &context);
}

fn target_layout() -> LayoutNode {
    ln(
        "LinearLayout",
        vec![("id", AttrValue::Ref(ID_TARGET_ROOT))],
        vec![ln(
            "TextView",
            vec![
                ("id", AttrValue::Ref(ID_TARGET_TEXT)),
                ("text", s("Included")),
            ],
            vec![],
        )],
    )
}

fn merge_layout() -> LayoutNode {
    ln(
        "merge",
        vec![],
        vec![text_view("M1"), text_view("M2")],
    )
}

#[test]
fn include_ref_inflates_referenced_layout() {
    let apk = temp_apk(&target_layout());
    let root_node = ln(
        "LinearLayout",
        vec![],
        vec![ln(
            "include",
            vec![("layout", AttrValue::Ref(LAYOUT_ID))],
            vec![],
        )],
    );
    with_vm(&apk.path, |vm, context| {
        let root = inflate(vm, context, &root_node).expect("inflate include");
        assert_eq!(cls_of(&root), "Landroid/widget/LinearLayout;");
        assert_eq!(child_count(vm, &root), 1);
        let included_root = child_at(vm, &root, 0);
        assert_eq!(cls_of(&included_root), "Landroid/widget/LinearLayout;");
        assert_eq!(get_id(vm, &included_root), ID_TARGET_ROOT as i32);
        let label = child_at(vm, &included_root, 0);
        assert_eq!(cls_of(&label), "Landroid/widget/TextView;");
        assert_eq!(get_text(vm, &label), "Included");
        assert_eq!(get_id(vm, &label), ID_TARGET_TEXT as i32);
    });
}

#[test]
fn include_string_layout_reference_resolves() {
    for value in [
        "res/layout/activity_main.xml",
        "@layout/activity_main",
        "0x7f020000",
    ] {
        let apk = temp_apk(&target_layout());
        let root_node = ln(
            "LinearLayout",
            vec![],
            vec![ln("include", vec![("layout", s(value))], vec![])],
        );
        with_vm(&apk.path, |vm, context| {
            let root = inflate(vm, context, &root_node)
                .unwrap_or_else(|e| panic!("include with {value:?} failed: {e}"));
            assert_eq!(child_count(vm, &root), 1);
            let included_root = child_at(vm, &root, 0);
            let label = child_at(vm, &included_root, 0);
            assert_eq!(get_text(vm, &label), "Included");
        });
    }
}

#[test]
fn include_applies_id_and_visibility_overrides() {
    let apk = temp_apk(&target_layout());
    let root_node = ln(
        "LinearLayout",
        vec![],
        vec![ln(
            "include",
            vec![
                ("layout", AttrValue::Ref(LAYOUT_ID)),
                ("android:id", AttrValue::Ref(ID_OVERRIDE)),
                ("android:visibility", s("gone")),
            ],
            vec![],
        )],
    );
    with_vm(&apk.path, |vm, context| {
        let root = inflate(vm, context, &root_node).expect("inflate include");
        let included_root = child_at(vm, &root, 0);
        assert_eq!(get_id(vm, &included_root), ID_OVERRIDE as i32);
        assert_eq!(get_visibility(vm, &included_root), 8);
        let label = child_at(vm, &included_root, 0);
        assert_eq!(get_text(vm, &label), "Included");
    });
}

#[test]
fn merge_inserts_children_into_parent_without_wrapper() {
    let root_node = ln(
        "LinearLayout",
        vec![],
        vec![ln(
            "merge",
            vec![],
            vec![text_view("One"), text_view("Two")],
        )],
    );
    let mut out: Vec<u8> = Vec::new();
    let dexes = Dex::parse_container(STUB_DEX).unwrap();
    let mut vm = Vm::new(dexes, &mut out);
    let context = vm.new_object("Landroid/content/Context;").unwrap();
    let root = inflate(&mut vm, &context, &root_node).expect("inflate merge");
    assert_eq!(cls_of(&root), "Landroid/widget/LinearLayout;");
    assert_eq!(child_count(&mut vm, &root), 2);
    let first = child_at(&mut vm, &root, 0);
    let second = child_at(&mut vm, &root, 1);
    assert_eq!(cls_of(&first), "Landroid/widget/TextView;");
    assert_eq!(cls_of(&second), "Landroid/widget/TextView;");
    assert_eq!(get_text(&mut vm, &first), "One");
    assert_eq!(get_text(&mut vm, &second), "Two");
}

#[test]
fn top_level_merge_returns_frame_layout_container() {
    let root_node = ln("merge", vec![], vec![text_view("A"), text_view("B")]);
    let mut out: Vec<u8> = Vec::new();
    let dexes = Dex::parse_container(STUB_DEX).unwrap();
    let mut vm = Vm::new(dexes, &mut out);
    let context = vm.new_object("Landroid/content/Context;").unwrap();
    let root = inflate(&mut vm, &context, &root_node).expect("inflate top-level merge");
    assert_eq!(cls_of(&root), "Landroid/widget/FrameLayout;");
    assert_eq!(child_count(&mut vm, &root), 2);
    let first = child_at(&mut vm, &root, 0);
    let second = child_at(&mut vm, &root, 1);
    assert_eq!(get_text(&mut vm, &first), "A");
    assert_eq!(get_text(&mut vm, &second), "B");
}

#[test]
fn include_of_merge_layout_inlines_children_into_parent() {
    let apk = temp_apk(&merge_layout());
    let root_node = ln(
        "LinearLayout",
        vec![],
        vec![ln(
            "include",
            vec![("layout", AttrValue::Ref(LAYOUT_ID))],
            vec![],
        )],
    );
    with_vm(&apk.path, |vm, context| {
        let root = inflate(vm, context, &root_node).expect("inflate merge include");
        assert_eq!(child_count(vm, &root), 2);
        let first = child_at(vm, &root, 0);
        let second = child_at(vm, &root, 1);
        assert_eq!(cls_of(&first), "Landroid/widget/TextView;");
        assert_eq!(cls_of(&second), "Landroid/widget/TextView;");
        assert_eq!(get_text(vm, &first), "M1");
        assert_eq!(get_text(vm, &second), "M2");
    });
}

#[test]
fn circular_include_hits_depth_cap() {
    let self_include = ln(
        "include",
        vec![("layout", AttrValue::Ref(LAYOUT_ID))],
        vec![],
    );
    let apk = temp_apk(&self_include);
    let root_node = ln(
        "LinearLayout",
        vec![],
        vec![ln(
            "include",
            vec![("layout", AttrValue::Ref(LAYOUT_ID))],
            vec![],
        )],
    );
    with_vm(&apk.path, |vm, context| {
        let err = inflate(vm, context, &root_node).expect_err("self include must fail");
        assert!(err.contains("depth limit"), "{err}");
        assert!(err.contains("circular"), "{err}");
    });
}

#[test]
fn include_errors_are_explicit() {
    let root_node = ln(
        "LinearLayout",
        vec![],
        vec![ln("include", vec![], vec![])],
    );
    let mut out: Vec<u8> = Vec::new();
    let dexes = Dex::parse_container(STUB_DEX).unwrap();
    let mut vm = Vm::new(dexes, &mut out);
    let context = vm.new_object("Landroid/content/Context;").unwrap();
    let err = inflate(&mut vm, &context, &root_node).expect_err("missing layout attr");
    assert!(err.contains("missing a layout attribute"), "{err}");

    let base = Apk::load(&fixture_path()).expect("load layout_demo apk");
    let arsc = base.read("resources.arsc").expect("read resources.arsc");
    vm.attach_resources(parse_arsc(&arsc).expect("parse resources.arsc"));
    let with_ref = ln(
        "LinearLayout",
        vec![],
        vec![ln(
            "include",
            vec![("layout", AttrValue::Ref(LAYOUT_ID))],
            vec![],
        )],
    );
    let err = inflate(&mut vm, &context, &with_ref).expect_err("no apk attached");
    assert!(err.contains("APK attached"), "{err}");
}
