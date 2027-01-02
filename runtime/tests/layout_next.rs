// SPDX-License-Identifier: GPL-3.0-or-later
//! Layout inflation + resources.arsc coverage:
//! compiled AXML value types (dimensions, floats, `?attr` references, colors),
//! resource references (string/dimen/color/bool/integer/drawable), style and
//! theme resolution (parent chains, `android:theme`, manifest theme,
//! `style`/defStyleAttr), `<include>` overrides and multi-config qualifier
//! selection (port/land/sw600dp/night/xxhdpi).

use minidex_runtime::android::STUB_DEX;
use minidex_runtime::apk::Apk;
use minidex_runtime::dex::Dex;
use minidex_runtime::inflater::{inflate, inflate_with_config};
use minidex_runtime::layout_xml::{android_attr_id, parse_layout, AttrValue, LayoutNode};
use minidex_runtime::res::{parse_arsc, DeviceConfig, Resources, Value as ResValue};
use minidex_runtime::vm::{Value, Vm};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

const NO_INDEX: u32 = 0xffff_ffff;
const TYPE_REFERENCE: u8 = 0x01;
const TYPE_ATTRIBUTE: u8 = 0x02;
const TYPE_STRING: u8 = 0x03;
const TYPE_FLOAT: u8 = 0x04;
const TYPE_DIMENSION: u8 = 0x05;
const TYPE_INT_DEC: u8 = 0x10;
const TYPE_INT_BOOLEAN: u8 = 0x12;
const TYPE_INT_COLOR_ARGB8: u8 = 0x1c;
const ENTRY_FLAG_COMPLEX: u16 = 0x0001;

// ---------------------------------------------------------------------------
// AXML builder

#[derive(Clone)]
enum Val {
    Str(&'static str),
    Enum(&'static str), // raw string with string-typed value
    Int(i32),
    Bool(bool),
    Ref(u32),
    Dim(f32, u8),
    Float(f32),
    AttrRef(u32),
    Color(u32),
}

fn dimen_bits(value: f32, unit: u8) -> u32 {
    let scales: [(u32, f32); 4] = [(0, 1.0), (1, 128.0), (2, 32768.0), (3, 8_388_608.0)];
    for (radix, scale) in scales {
        let scaled = value * scale;
        let mantissa = scaled.round() as i64;
        if (scaled - mantissa as f32).abs() < 1e-3 && mantissa >= -(1 << 23) && mantissa < (1 << 23)
        {
            return ((mantissa as u32 & 0x00ff_ffff) << 8) | (radix << 4) | unit as u32;
        }
    }
    0
}

struct Axml {
    strings: Vec<String>,
    chunks: Vec<Vec<u8>>,
    map: Vec<u32>,
}

impl Axml {
    fn new() -> Self {
        Self {
            strings: Vec::new(),
            chunks: Vec::new(),
            map: Vec::new(),
        }
    }

    fn s(&mut self, v: &str) -> u32 {
        if let Some(i) = self.strings.iter().position(|x| x == v) {
            return i as u32;
        }
        self.strings.push(v.to_string());
        (self.strings.len() - 1) as u32
    }

    fn raw_s(&mut self, v: &str) -> u32 {
        self.strings.push(v.to_string());
        (self.strings.len() - 1) as u32
    }

    fn map_at(&mut self, idx: u32, rid: u32) {
        let idx = idx as usize;
        if self.map.len() <= idx {
            self.map.resize(idx + 1, 0);
        }
        self.map[idx] = rid;
    }

    fn attr_name(&mut self, name: &str) -> u32 {
        let idx = self.s(name);
        if let Some(id) = android_attr_id(name) {
            self.map_at(idx, id);
        }
        idx
    }

    fn attr_bytes(&mut self, name_idx: u32, val: Val) -> Vec<u8> {
        let (dtype, data, raw) = match val {
            Val::Str(s) | Val::Enum(s) => {
                let idx = self.s(s);
                (TYPE_STRING, idx, idx)
            }
            Val::Int(i) => (TYPE_INT_DEC, i as u32, NO_INDEX),
            Val::Bool(b) => (TYPE_INT_BOOLEAN, b as u32, NO_INDEX),
            Val::Ref(id) => (TYPE_REFERENCE, id, NO_INDEX),
            Val::Dim(v, unit) => (TYPE_DIMENSION, dimen_bits(v, unit), NO_INDEX),
            Val::Float(f) => (TYPE_FLOAT, f.to_bits(), NO_INDEX),
            Val::AttrRef(id) => (TYPE_ATTRIBUTE, id, NO_INDEX),
            Val::Color(c) => (TYPE_INT_COLOR_ARGB8, c, NO_INDEX),
        };
        let mut out = Vec::new();
        out.extend_from_slice(&NO_INDEX.to_le_bytes());
        out.extend_from_slice(&name_idx.to_le_bytes());
        out.extend_from_slice(&raw.to_le_bytes());
        out.extend_from_slice(&8u16.to_le_bytes());
        out.push(0);
        out.push(dtype);
        out.extend_from_slice(&data.to_le_bytes());
        out
    }

    fn push_start(&mut self, name_idx: u32, body: &[u8], count: usize) {
        let size = (16 + 20 + body.len()) as u32;
        let mut c = Vec::new();
        c.extend_from_slice(&0x0102u16.to_le_bytes());
        c.extend_from_slice(&16u16.to_le_bytes());
        c.extend_from_slice(&size.to_le_bytes());
        c.extend_from_slice(&1u32.to_le_bytes());
        c.extend_from_slice(&NO_INDEX.to_le_bytes());
        c.extend_from_slice(&NO_INDEX.to_le_bytes());
        c.extend_from_slice(&name_idx.to_le_bytes());
        c.extend_from_slice(&20u16.to_le_bytes());
        c.extend_from_slice(&20u16.to_le_bytes());
        c.extend_from_slice(&(count as u16).to_le_bytes());
        c.extend_from_slice(&0u16.to_le_bytes());
        c.extend_from_slice(&0u16.to_le_bytes());
        c.extend_from_slice(&0u16.to_le_bytes());
        c.extend_from_slice(body);
        self.chunks.push(c);
    }

    fn start(&mut self, tag: &str, attrs: Vec<(&str, Val)>) {
        let name_idx = self.s(tag);
        let mut body = Vec::new();
        for (name, val) in &attrs {
            let n = self.attr_name(name);
            let rec = self.attr_bytes(n, val.clone());
            body.extend_from_slice(&rec);
        }
        self.push_start(name_idx, &body, attrs.len());
    }

    /// Emits attributes whose name string is empty, relying only on the XML
    /// resource map (aapt2 `--collapse-resource-names` style output).
    fn start_stripped(&mut self, tag: &str, attrs: Vec<(u32, Val)>) {
        let name_idx = self.s(tag);
        let mut body = Vec::new();
        for (attr_id, val) in &attrs {
            let n = self.raw_s("");
            self.map_at(n, *attr_id);
            let rec = self.attr_bytes(n, val.clone());
            body.extend_from_slice(&rec);
        }
        self.push_start(name_idx, &body, attrs.len());
    }

    fn end(&mut self, tag: &str) {
        let name_idx = self.s(tag);
        let mut c = Vec::new();
        c.extend_from_slice(&0x0103u16.to_le_bytes());
        c.extend_from_slice(&16u16.to_le_bytes());
        c.extend_from_slice(&24u32.to_le_bytes());
        c.extend_from_slice(&1u32.to_le_bytes());
        c.extend_from_slice(&NO_INDEX.to_le_bytes());
        c.extend_from_slice(&NO_INDEX.to_le_bytes());
        c.extend_from_slice(&name_idx.to_le_bytes());
        self.chunks.push(c);
    }

    fn bytes(self) -> Vec<u8> {
        let pool = string_pool(&self.strings);
        let mut parts = vec![pool];
        if !self.map.is_empty() {
            let mut c = Vec::new();
            c.extend_from_slice(&0x0180u16.to_le_bytes());
            c.extend_from_slice(&8u16.to_le_bytes());
            c.extend_from_slice(&((8 + self.map.len() * 4) as u32).to_le_bytes());
            for id in &self.map {
                c.extend_from_slice(&id.to_le_bytes());
            }
            parts.push(c);
        }
        parts.extend(self.chunks);
        let payload: Vec<u8> = parts.concat();
        let mut out = Vec::new();
        out.extend_from_slice(&0x0003u16.to_le_bytes());
        out.extend_from_slice(&8u16.to_le_bytes());
        out.extend_from_slice(&((8 + payload.len()) as u32).to_le_bytes());
        out.extend_from_slice(&payload);
        out
    }
}

fn string_pool(strings: &[String]) -> Vec<u8> {
    let mut offsets = Vec::new();
    let mut data = Vec::new();
    for s in strings {
        offsets.push(data.len() as u32);
        let raw = s.as_bytes();
        let units = s.encode_utf16().count();
        if units < 0x80 {
            data.push(units as u8);
        } else {
            data.push(0x80 | (units >> 8) as u8);
            data.push(units as u8);
        }
        if raw.len() < 0x80 {
            data.push(raw.len() as u8);
        } else {
            data.push(0x80 | (raw.len() >> 8) as u8);
            data.push(raw.len() as u8);
        }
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

// ---------------------------------------------------------------------------
// resources.arsc builder

#[derive(Clone, Copy, Default)]
struct Cfg {
    orientation: u8,
    density: u16,
    night: u8,
    sw: u16,
}

impl Cfg {
    fn bytes(&self) -> Vec<u8> {
        let mut c = vec![0u8; 48];
        c[0..4].copy_from_slice(&48u32.to_le_bytes());
        c[12] = self.orientation;
        c[14..16].copy_from_slice(&self.density.to_le_bytes());
        c[29] = self.night;
        c[30..32].copy_from_slice(&self.sw.to_le_bytes());
        c
    }
}

#[derive(Clone)]
enum ResVal {
    Str(&'static str),
    Int(i32),
    Bool(bool),
    Color(u32),
    Ref(u32),
    Dim(f32, u8),
    Raw(u8, u32),
    Bag {
        items: Vec<(u32, ResVal)>,
        parent: u32,
    },
}

struct Group {
    name: &'static str,
    chunks: Vec<(Cfg, Vec<(u16, &'static str, ResVal)>)>,
}

fn intern(vec: &mut Vec<String>, s: &str) -> u32 {
    if let Some(i) = vec.iter().position(|x| x == s) {
        return i as u32;
    }
    vec.push(s.to_string());
    (vec.len() - 1) as u32
}

fn res_value_bytes(dtype: u8, data: u32) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&8u16.to_le_bytes());
    out.push(0);
    out.push(dtype);
    out.extend_from_slice(&data.to_le_bytes());
    out
}

fn encode_val(v: &ResVal, global: &mut Vec<String>) -> (u8, u32) {
    match v {
        ResVal::Str(s) => (TYPE_STRING, intern(global, s)),
        ResVal::Int(i) => (TYPE_INT_DEC, *i as u32),
        ResVal::Bool(b) => (TYPE_INT_BOOLEAN, *b as u32),
        ResVal::Color(c) => (TYPE_INT_COLOR_ARGB8, *c),
        ResVal::Ref(id) => (TYPE_REFERENCE, *id),
        ResVal::Dim(val, unit) => (TYPE_DIMENSION, dimen_bits(*val, *unit)),
        ResVal::Raw(dt, data) => (*dt, *data),
        ResVal::Bag { .. } => unreachable!(),
    }
}

fn entry_bytes(key: u32, val: &ResVal, global: &mut Vec<String>) -> Vec<u8> {
    match val {
        ResVal::Bag { items, parent } => {
            let mut out = Vec::new();
            out.extend_from_slice(&16u16.to_le_bytes());
            out.extend_from_slice(&ENTRY_FLAG_COMPLEX.to_le_bytes());
            out.extend_from_slice(&key.to_le_bytes());
            out.extend_from_slice(&parent.to_le_bytes());
            out.extend_from_slice(&(items.len() as u32).to_le_bytes());
            for (name, item) in items {
                let (dt, data) = encode_val(item, global);
                out.extend_from_slice(&name.to_le_bytes());
                out.extend_from_slice(&res_value_bytes(dt, data));
            }
            out
        }
        _ => {
            let (dt, data) = encode_val(val, global);
            let mut out = Vec::new();
            out.extend_from_slice(&8u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&key.to_le_bytes());
            out.extend_from_slice(&res_value_bytes(dt, data));
            out
        }
    }
}

fn type_spec(type_id: u8, entry_count: usize) -> Vec<u8> {
    let size = 16 + 4 * entry_count;
    let mut out = Vec::new();
    out.extend_from_slice(&0x0202u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(&(size as u32).to_le_bytes());
    out.push(type_id);
    out.push(0);
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(entry_count as u32).to_le_bytes());
    out.resize(size, 0);
    out
}

fn type_chunk(type_id: u8, cfg: Cfg, entries: Vec<Option<Vec<u8>>>) -> Vec<u8> {
    let count = entries.len();
    let config = cfg.bytes();
    let header_size = 20 + config.len();
    let mut offsets = Vec::new();
    let mut data = Vec::new();
    for entry in &entries {
        match entry {
            Some(bytes) => {
                offsets.push(data.len() as u32);
                data.extend_from_slice(bytes);
            }
            None => offsets.push(NO_INDEX),
        }
    }
    let entries_start = header_size + 4 * count;
    let size = entries_start + data.len();
    let mut out = Vec::new();
    out.extend_from_slice(&0x0201u16.to_le_bytes());
    out.extend_from_slice(&(header_size as u16).to_le_bytes());
    out.extend_from_slice(&(size as u32).to_le_bytes());
    out.push(type_id);
    out.push(0);
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(count as u32).to_le_bytes());
    out.extend_from_slice(&(entries_start as u32).to_le_bytes());
    out.extend_from_slice(&config);
    for off in offsets {
        out.extend_from_slice(&off.to_le_bytes());
    }
    out.extend_from_slice(&data);
    while out.len() % 4 != 0 {
        out.push(0);
    }
    let len = out.len() as u32;
    out[4..8].copy_from_slice(&len.to_le_bytes());
    out
}

fn build_arsc(groups: &[Group]) -> Vec<u8> {
    let mut global: Vec<String> = Vec::new();
    let mut keys: Vec<String> = Vec::new();
    let mut body_chunks = Vec::new();
    for (gi, g) in groups.iter().enumerate() {
        let type_id = (gi + 1) as u8;
        let max_entries = g
            .chunks
            .iter()
            .flat_map(|(_, es)| es.iter().map(|(i, _, _)| *i as usize + 1))
            .max()
            .unwrap_or(0);
        body_chunks.push(type_spec(type_id, max_entries));
        for (cfg, entries) in &g.chunks {
            let mut slots: Vec<Option<Vec<u8>>> = vec![None; max_entries];
            for (idx, key, val) in entries {
                let kid = intern(&mut keys, key);
                slots[*idx as usize] = Some(entry_bytes(kid, val, &mut global));
            }
            body_chunks.push(type_chunk(type_id, *cfg, slots));
        }
    }
    let type_names: Vec<String> = groups.iter().map(|g| g.name.to_string()).collect();
    let type_pool = string_pool(&type_names);
    let key_pool = string_pool(&keys);
    let global_pool = string_pool(&global);

    let mut body = Vec::new();
    body.extend_from_slice(&type_pool);
    body.extend_from_slice(&key_pool);
    for c in body_chunks {
        body.extend_from_slice(&c);
    }
    let header_size = 288u32;
    let type_strings_off = header_size;
    let key_strings_off = header_size + type_pool.len() as u32;
    let pkg_size = header_size as usize + body.len();
    let mut pkg = Vec::new();
    pkg.extend_from_slice(&0x0200u16.to_le_bytes());
    pkg.extend_from_slice(&(header_size as u16).to_le_bytes());
    pkg.extend_from_slice(&(pkg_size as u32).to_le_bytes());
    pkg.extend_from_slice(&0x7fu32.to_le_bytes());
    let mut name_field = vec![0u8; 256];
    for (i, u) in "com.example.layoutnext".encode_utf16().enumerate() {
        let b = u.to_le_bytes();
        name_field[i * 2] = b[0];
        name_field[i * 2 + 1] = b[1];
    }
    pkg.extend_from_slice(&name_field);
    pkg.extend_from_slice(&type_strings_off.to_le_bytes());
    pkg.extend_from_slice(&0u32.to_le_bytes());
    pkg.extend_from_slice(&key_strings_off.to_le_bytes());
    pkg.extend_from_slice(&0u32.to_le_bytes());
    pkg.extend_from_slice(&0u32.to_le_bytes());
    pkg.extend_from_slice(&body);

    let total = 12 + global_pool.len() + pkg.len();
    let mut out = Vec::new();
    out.extend_from_slice(&0x0002u16.to_le_bytes());
    out.extend_from_slice(&12u16.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&global_pool);
    out.extend_from_slice(&pkg);
    out
}

// ---------------------------------------------------------------------------
// VM / assertions helpers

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

fn new_vm(resources: Option<Resources>) -> (Vm<'static>, Value) {
    let out: &'static mut Vec<u8> = Box::leak(Box::new(Vec::new()));
    let dexes = Dex::parse_container(STUB_DEX).expect("parse stubs");
    let mut vm = Vm::new(dexes, out);
    if let Some(res) = resources {
        vm.attach_resources(res);
    }
    let context = vm.new_object("Landroid/content/Context;").expect("context");
    (vm, context)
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

fn as_float(v: &Value) -> f32 {
    match v {
        Value::Float(f) => *f,
        Value::Int(i) => *i as f32,
        other => panic!("not a float: {other:?}"),
    }
}

fn get_text(vm: &mut Vm, view: &Value) -> String {
    let cls = cls_of(view);
    let v = call(vm, &cls, "getText", "()Ljava/lang/String;", &[view.clone()]);
    vm.value_text(&v)
}

fn get_text_size(vm: &mut Vm, view: &Value) -> f32 {
    let cls = cls_of(view);
    let v = call(vm, &cls, "getTextSize", "()F", &[view.clone()]);
    as_float(&v)
}

fn find_by_id(vm: &mut Vm, root: &Value, id: i32) -> Value {
    let cls = cls_of(root);
    call(
        vm,
        &cls,
        "findViewById",
        "(I)Landroid/view/View;",
        &[root.clone(), Value::Int(id)],
    )
}

fn lp_field(vm: &mut Vm, view: &Value, key: &str) -> i32 {
    let cls = cls_of(view);
    let lp = vm
        .call_method(
            &cls,
            "getLayoutParams",
            "()Landroid/view/ViewGroup$LayoutParams;",
            &[view.clone()],
        )
        .expect("getLayoutParams")
        .expect("layout params");
    match vm.get_object_field(&lp, key) {
        Some(Value::Int(i)) => i,
        other => panic!("{key} = {other:?}"),
    }
}

fn lp_width(vm: &mut Vm, view: &Value) -> i32 {
    lp_field(vm, view, "Landroid/view/ViewGroup$LayoutParams;->width:I")
}

fn lp_height(vm: &mut Vm, view: &Value) -> i32 {
    lp_field(vm, view, "Landroid/view/ViewGroup$LayoutParams;->height:I")
}

fn lp_margin(vm: &mut Vm, view: &Value, edge: &str) -> i32 {
    lp_field(
        vm,
        view,
        &format!("Landroid/view/ViewGroup$MarginLayoutParams;->{edge}Margin:I"),
    )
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

fn write_temp_apk(entries: &[(&str, &[u8])]) -> TempApk {
    let n = TEMP_COUNTER.fetch_add(1, Ordering::SeqCst);
    let path = std::env::temp_dir().join(format!(
        "minidex_layout_next_{}_{}.apk",
        std::process::id(),
        n
    ));
    let file = std::fs::File::create(&path).expect("create temp apk");
    let mut zip = zip::ZipWriter::new(file);
    let opts =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, bytes) in entries {
        zip.start_file(*name, opts).expect("start zip entry");
        zip.write_all(bytes).expect("write zip entry");
    }
    zip.finish().expect("finish apk");
    TempApk { path }
}

fn vm_with_apk(apk_path: &Path) -> (Vm<'static>, Value) {
    let out: &'static mut Vec<u8> = Box::leak(Box::new(Vec::new()));
    let dexes = Dex::parse_container(STUB_DEX).expect("parse stubs");
    let mut vm = Vm::new(dexes, out);
    let apk = Apk::load(apk_path).expect("load apk");
    let arsc = apk.read("resources.arsc").expect("read arsc");
    let resources = parse_arsc(&arsc).expect("parse arsc");
    vm.attach_apk(apk);
    vm.attach_resources(resources);
    let context = vm.new_object("Landroid/content/Context;").expect("context");
    (vm, context)
}

// ---------------------------------------------------------------------------
// Tests

#[test]
fn axml_decodes_compiled_value_types_and_resource_map_names() {
    let mut ax = Axml::new();
    ax.start(
        "TextView",
        vec![
            ("id", Val::Ref(0x7f03_0000)),
            ("text", Val::Str("Hello")),
            ("textSize", Val::Dim(14.0, 2)),
            ("textColor", Val::Color(0xff1e88e5)),
            ("layout_width", Val::Int(-1)),
            ("layout_height", Val::Int(-2)),
            ("layout_weight", Val::Float(1.5)),
            ("layout_marginTop", Val::Dim(8.0, 1)),
            ("padding", Val::Dim(4.0, 1)),
            ("gravity", Val::Int(0x11)),
            ("visibility", Val::Int(8)),
            ("checked", Val::Bool(true)),
        ],
    );
    ax.end("TextView");
    let bytes = ax.bytes();
    let node = parse_layout(&bytes).expect("parse axml");
    assert_eq!(node.tag, "TextView");
    assert_eq!(node.attr("text"), Some(&AttrValue::Str("Hello".into())));
    assert_eq!(
        node.attr("textSize"),
        Some(&AttrValue::Str("14sp".into()))
    );
    assert_eq!(node.attr("layout_width"), Some(&AttrValue::Int(-1)));
    assert_eq!(node.attr("layout_height"), Some(&AttrValue::Int(-2)));
    assert_eq!(
        node.attr("layout_weight"),
        Some(&AttrValue::Str("1.5".into()))
    );
    assert_eq!(
        node.attr("layout_marginTop"),
        Some(&AttrValue::Str("8dp".into()))
    );
    assert_eq!(node.attr("padding"), Some(&AttrValue::Str("4dp".into())));
    assert_eq!(node.attr("visibility"), Some(&AttrValue::Int(8)));
    assert_eq!(node.attr("checked"), Some(&AttrValue::Bool(true)));
    assert_eq!(node.attr("gravity"), Some(&AttrValue::Int(0x11)));
    assert_eq!(node.attr("id"), Some(&AttrValue::Ref(0x7f03_0000)));

    // Color typed values keep their ARGB ints.
    let mut ax = Axml::new();
    ax.start("View", vec![("textColor", Val::Color(0xff00ff00))]);
    ax.end("View");
    let node = parse_layout(&ax.bytes()).expect("parse color axml");
    assert_eq!(node.attr("textColor"), Some(&AttrValue::Int(0xff00ff00u32 as i32)));

    // `?attr/...` compiled as TYPE_ATTRIBUTE decodes to a `?0x<id>` marker.
    let mut ax = Axml::new();
    ax.start("View", vec![("textColor", Val::AttrRef(0x0101_0433))]);
    ax.end("View");
    let node = parse_layout(&ax.bytes()).expect("parse attr-ref axml");
    assert_eq!(
        node.attr("textColor"),
        Some(&AttrValue::Str("?0x01010433".into()))
    );

    // Name strings stripped: attribute names recovered from the resource map.
    let mut ax = Axml::new();
    ax.start_stripped(
        "TextView",
        vec![
            (0x0101_014f, Val::Str("Stripped")),
            (0x0101_0095, Val::Dim(12.0, 1)),
            (0x0101_00f6, Val::Dim(6.0, 1)),
        ],
    );
    ax.end("TextView");
    let node = parse_layout(&ax.bytes()).expect("parse stripped axml");
    assert_eq!(node.attr("text"), Some(&AttrValue::Str("Stripped".into())));
    assert_eq!(node.attr("textSize"), Some(&AttrValue::Str("12dp".into())));
    assert_eq!(
        node.attr("layout_margin"),
        Some(&AttrValue::Str("6dp".into()))
    );
}

#[test]
fn standard_attributes_apply_from_compiled_axml() {
    let mut ax = Axml::new();
    ax.start(
        "LinearLayout",
        vec![
            ("id", Val::Ref(0x7f03_0000)),
            ("orientation", Val::Int(1)),
            ("padding", Val::Dim(4.0, 1)),
        ],
    );
    ax.start(
        "TextView",
        vec![
            ("id", Val::Ref(0x7f03_0001)),
            ("text", Val::Str("Styled")),
            ("textSize", Val::Dim(14.0, 2)),
            ("textColor", Val::Color(0xff1e88e5)),
            ("gravity", Val::Int(0x11)),
            ("maxLines", Val::Int(3)),
            ("visibility", Val::Int(8)),
            ("layout_width", Val::Int(-1)),
            ("layout_height", Val::Dim(48.0, 0)),
            ("layout_weight", Val::Float(1.5)),
            ("layout_marginTop", Val::Dim(8.0, 1)),
            ("layout_marginLeft", Val::Dim(6.0, 1)),
        ],
    );
    ax.end("TextView");
    ax.start(
        "CheckBox",
        vec![
            ("id", Val::Ref(0x7f03_0002)),
            ("text", Val::Str("Agree")),
            ("checked", Val::Bool(true)),
        ],
    );
    ax.end("CheckBox");
    ax.end("LinearLayout");

    let node = parse_layout(&ax.bytes()).expect("parse layout");
    let (mut vm, context) = new_vm(None);
    let root = inflate(&mut vm, &context, &node).expect("inflate");
    assert_eq!(cls_of(&root), "Landroid/widget/LinearLayout;");

    let tv = find_by_id(&mut vm, &root, 0x7f03_0001);
    assert_eq!(cls_of(&tv), "Landroid/widget/TextView;");
    assert_eq!(get_text(&mut vm, &tv), "Styled");
    assert!((get_text_size(&mut vm, &tv) - 14.0).abs() < 1e-4);
    assert_eq!(
        as_int(&call(
            &mut vm,
            "Landroid/widget/TextView;",
            "getCurrentTextColor",
            "()I",
            &[tv.clone()]
        )),
        0xff1e88e5u32 as i32
    );
    assert_eq!(
        as_int(&call(
            &mut vm,
            "Landroid/widget/TextView;",
            "getGravity",
            "()I",
            &[tv.clone()]
        )),
        0x11
    );
    assert_eq!(
        as_int(&call(
            &mut vm,
            "Landroid/widget/TextView;",
            "getMaxLines",
            "()I",
            &[tv.clone()]
        )),
        3
    );
    assert_eq!(
        as_int(&call(
            &mut vm,
            "Landroid/widget/TextView;",
            "getVisibility",
            "()I",
            &[tv.clone()]
        )),
        8
    );
    assert_eq!(lp_width(&mut vm, &tv), -1);
    assert_eq!(lp_height(&mut vm, &tv), 48);
    assert_eq!(lp_margin(&mut vm, &tv, "top"), 8);
    assert_eq!(lp_margin(&mut vm, &tv, "left"), 6);

    let cb = find_by_id(&mut vm, &root, 0x7f03_0002);
    assert_eq!(cls_of(&cb), "Landroid/widget/CheckBox;");
    assert_eq!(
        as_int(&call(
            &mut vm,
            "Landroid/widget/CheckBox;",
            "isChecked",
            "()Z",
            &[cb.clone()]
        )),
        1
    );
}

const R_STRING: u32 = 0x7f01_0000;
const R_DIMEN: u32 = 0x7f02_0000;
const R_DIMEN_TEXT: u32 = 0x7f02_0001;
const R_COLOR: u32 = 0x7f03_0000;
const R_COLOR_STATE: u32 = 0x7f03_0001;
const R_INTEGER: u32 = 0x7f04_0000;
const R_BOOL: u32 = 0x7f05_0000;
const R_STYLE_BASE: u32 = 0x7f06_0000;
const R_STYLE_APP: u32 = 0x7f06_0001;
const R_STYLE_BUTTON: u32 = 0x7f06_0002;
const R_ATTR_CP: u32 = 0x7f07_0000;

const ATTR_BG: u32 = 0x0101_00d4;
const ATTR_CHECKED: u32 = 0x0101_0106;
const ATTR_ORIENTATION: u32 = 0x0101_00c4;
const ATTR_TEXT: u32 = 0x0101_014f;
const ATTR_TEXT_COLOR: u32 = 0x0101_0098;
const ATTR_TEXT_SIZE: u32 = 0x0101_0095;
const ATTR_TEXT_ALL_CAPS: u32 = 0x0101_038c;
const ATTR_LAYOUT_MARGIN_TOP: u32 = 0x0101_00f8;
const ATTR_PADDING: u32 = 0x0101_00d5;
const ATTR_COLOR_PRIMARY: u32 = 0x0101_0433;

fn theme_resources() -> Resources {
    let groups = vec![
        Group {
            name: "string",
            chunks: vec![(Cfg::default(), vec![(0, "app_name", ResVal::Str("Hello Res"))])],
        },
        Group {
            name: "dimen",
            chunks: vec![(
                Cfg::default(),
                vec![
                    (0, "spacing", ResVal::Dim(16.0, 1)),
                    (1, "text_size", ResVal::Dim(14.0, 2)),
                ],
            )],
        },
        Group {
            name: "color",
            chunks: vec![(
                Cfg::default(),
                vec![
                    (0, "accent", ResVal::Color(0xff1e88e5)),
                    (
                        1,
                        "stateful",
                        ResVal::Bag {
                            parent: 0,
                            items: vec![
                                (
                                    0x0101_0030, // some state attr
                                    ResVal::Color(0xff00c853),
                                ),
                                (0, ResVal::Color(0xff112233)),
                            ],
                        },
                    ),
                ],
            )],
        },
        Group {
            name: "integer",
            chunks: vec![(Cfg::default(), vec![(0, "answer", ResVal::Int(42))])],
        },
        Group {
            name: "bool",
            chunks: vec![(Cfg::default(), vec![(0, "flag", ResVal::Bool(true))])],
        },
        Group {
            name: "style",
            chunks: vec![(
                Cfg::default(),
                vec![
                    (
                        0,
                        "Theme.Base",
                        ResVal::Bag {
                            parent: 0,
                            items: vec![
                                (ATTR_TEXT_COLOR, ResVal::Ref(R_COLOR)),
                                (ATTR_TEXT_SIZE, ResVal::Ref(R_DIMEN_TEXT)),
                            ],
                        },
                    ),
                    (
                        1,
                        "Theme.App",
                        ResVal::Bag {
                            parent: R_STYLE_BASE,
                            items: vec![
                                (ATTR_COLOR_PRIMARY, ResVal::Ref(R_COLOR)),
                                (R_ATTR_CP, ResVal::Ref(R_COLOR)),
                                (ATTR_BG, ResVal::Ref(R_COLOR)),
                            ],
                        },
                    ),
                    (
                        2,
                        "Button.Primary",
                        ResVal::Bag {
                            parent: 0,
                            items: vec![
                                (ATTR_TEXT, ResVal::Ref(R_STRING)),
                                (ATTR_TEXT_ALL_CAPS, ResVal::Bool(true)),
                                (ATTR_PADDING, ResVal::Ref(R_DIMEN)),
                                (ATTR_LAYOUT_MARGIN_TOP, ResVal::Ref(R_DIMEN)),
                            ],
                        },
                    ),
                ],
            )],
        },
        Group {
            name: "attr",
            chunks: vec![(
                Cfg::default(),
                vec![(
                    0,
                    "colorPrimary",
                    ResVal::Bag {
                        parent: 0,
                        items: vec![],
                    },
                )],
            )],
        },
    ];
    parse_arsc(&build_arsc(&groups)).expect("parse theme arsc")
}

#[test]
fn resource_refs_style_theme_and_parent_chains_resolve() {
    let res = theme_resources();
    assert_eq!(res.find("style", "Theme.App"), Some(R_STYLE_APP));
    assert_eq!(res.find("attr", "colorPrimary"), Some(R_ATTR_CP));
    assert_eq!(res.color(R_COLOR), Some(0xff1e88e5u32 as i32));
    assert_eq!(res.color(R_COLOR_STATE), Some(0xff112233u32 as i32));
    assert_eq!(res.int(R_INTEGER), Some(42));
    assert_eq!(res.bool(R_BOOL), Some(true));
    assert_eq!(res.string(R_STRING).as_deref(), Some("Hello Res"));

    // Theme parent chain: Theme.App inherits textColor/textSize from Base.
    let base = res.resolve_theme_attr(R_STYLE_BASE, ATTR_TEXT_COLOR).unwrap();
    assert_eq!(base.data_type, TYPE_INT_COLOR_ARGB8);
    let inherited = res.resolve_theme_attr(R_STYLE_APP, ATTR_TEXT_SIZE).unwrap();
    assert_eq!(inherited.data_type, TYPE_DIMENSION);
    let own = res.resolve_theme_attr(R_STYLE_APP, ATTR_COLOR_PRIMARY).unwrap();
    assert_eq!(own.data_type, TYPE_INT_COLOR_ARGB8);
    assert_eq!(own.data, 0xff1e88e5);

    // Style entries include parent chain with child overrides; ?attr values
    // can be resolved with resolve_theme_attr.
    let entries = res.style_entries(R_STYLE_APP).unwrap();
    assert!(entries.iter().any(|e| e.name == ATTR_TEXT_SIZE));
    assert!(entries.iter().any(|e| e.name == ATTR_COLOR_PRIMARY));
    assert_eq!(res.style_entries(R_STYLE_APP).unwrap().len(), 5);

    let (mut vm, context) = new_vm(Some(res));
    let root = ln(
        "LinearLayout",
        vec![
            ("android:id", AttrValue::Int(1)),
            ("android:orientation", AttrValue::Int(1)),
            ("android:theme", AttrValue::Ref(R_STYLE_APP)),
            ("android:background", AttrValue::Ref(R_COLOR)),
        ],
        vec![
            ln(
                "TextView",
                vec![
                    ("android:id", AttrValue::Int(2)),
                    ("style", AttrValue::Ref(R_STYLE_BUTTON)),
                    ("android:textColor", AttrValue::Str("?attr/colorPrimary".into())),
                    ("android:textSize", AttrValue::Str("?attr/textSize".into())),
                    ("android:gravity", AttrValue::Ref(R_INTEGER)),
                ],
                vec![],
            ),
            ln(
                "TextView",
                vec![
                    ("android:id", AttrValue::Int(3)),
                    ("style", AttrValue::Ref(R_STYLE_BUTTON)),
                    ("android:text", AttrValue::Ref(R_STRING)),
                    ("android:textColor", AttrValue::Ref(R_COLOR_STATE)),
                    ("android:visibility", AttrValue::Ref(R_INTEGER)),
                ],
                vec![],
            ),
            ln(
                "CheckBox",
                vec![
                    ("android:id", AttrValue::Int(4)),
                    ("android:checked", AttrValue::Ref(R_BOOL)),
                ],
                vec![],
            ),
        ],
    );
    let view = inflate(&mut vm, &context, &root).expect("inflate themed layout");

    let tv = find_by_id(&mut vm, &view, 2);
    assert_eq!(get_text(&mut vm, &tv), "HELLO RES");
    assert_eq!(get_text_size(&mut vm, &tv), 14.0);
    assert_eq!(
        as_int(&call(
            &mut vm,
            "Landroid/widget/TextView;",
            "getCurrentTextColor",
            "()I",
            &[tv.clone()]
        )),
        0xff1e88e5u32 as i32
    );
    assert_eq!(
        as_int(&call(
            &mut vm,
            "Landroid/widget/TextView;",
            "getGravity",
            "()I",
            &[tv.clone()]
        )),
        42
    );
    assert_eq!(lp_margin(&mut vm, &tv, "top"), 16);

    let tv2 = find_by_id(&mut vm, &view, 3);
    // Direct text ref wins over style text, but textAllCaps from the style
    // still applies.
    assert_eq!(get_text(&mut vm, &tv2), "HELLO RES");
    assert_eq!(
        as_int(&call(
            &mut vm,
            "Landroid/widget/TextView;",
            "getCurrentTextColor",
            "()I",
            &[tv2.clone()]
        )),
        0xff112233u32 as i32
    );
    assert_eq!(
        as_int(&call(
            &mut vm,
            "Landroid/widget/TextView;",
            "getVisibility",
            "()I",
            &[tv2.clone()]
        )),
        42
    );

    let cb = find_by_id(&mut vm, &view, 4);
    assert_eq!(
        as_int(&call(
            &mut vm,
            "Landroid/widget/CheckBox;",
            "isChecked",
            "()Z",
            &[cb.clone()]
        )),
        1
    );
}

#[test]
fn theme_resolution_uses_androids_builtin_attr_ids() {
    let res = theme_resources();
    let (mut vm, context) = new_vm(Some(res));
    let root = ln(
        "LinearLayout",
        vec![
            ("android:id", AttrValue::Int(10)),
            ("android:theme", AttrValue::Ref(R_STYLE_APP)),
        ],
        vec![ln(
            "TextView",
            vec![
                ("android:id", AttrValue::Int(11)),
                // Compiled AXML form: TYPE_ATTRIBUTE decoded as "?0x...".
                ("android:textColor", AttrValue::Str("?0x01010433".into())),
                ("android:textSize", AttrValue::Str("?0x01010095".into())),
            ],
            vec![],
        )],
    );
    let view = inflate(&mut vm, &context, &root).expect("inflate");
    let tv = find_by_id(&mut vm, &view, 11);
    assert_eq!(
        as_int(&call(
            &mut vm,
            "Landroid/widget/TextView;",
            "getCurrentTextColor",
            "()I",
            &[tv.clone()]
        )),
        0xff1e88e5u32 as i32
    );
    assert_eq!(get_text_size(&mut vm, &tv), 14.0);
}

#[test]
fn multi_config_qualifier_selection() {
    let id_str = 0x7f01_0000u32;
    let id_color = 0x7f02_0000u32;
    let id_layout = 0x7f03_0000u32;
    let id_sw_only = 0x7f01_0001u32;
    let groups = vec![
        Group {
            name: "string",
            chunks: vec![
                (
                    Cfg::default(),
                    vec![
                        (0, "greeting", ResVal::Str("default")),
                        (1, "wide", ResVal::Str("default-wide")),
                    ],
                ),
                (
                    Cfg {
                        orientation: 1,
                        ..Cfg::default()
                    },
                    vec![(0, "greeting", ResVal::Str("port"))],
                ),
                (
                    Cfg {
                        orientation: 2,
                        ..Cfg::default()
                    },
                    vec![(0, "greeting", ResVal::Str("land"))],
                ),
                (
                    Cfg {
                        night: 0x20,
                        ..Cfg::default()
                    },
                    vec![(0, "greeting", ResVal::Str("night"))],
                ),
                (
                    Cfg {
                        sw: 600,
                        ..Cfg::default()
                    },
                    vec![(0, "greeting", ResVal::Str("sw600")), (1, "wide", ResVal::Str("sw600-wide"))],
                ),
                (
                    Cfg {
                        orientation: 2,
                        sw: 600,
                        night: 0x20,
                        ..Cfg::default()
                    },
                    vec![(0, "greeting", ResVal::Str("land-sw600-night"))],
                ),
            ],
        },
        Group {
            name: "color",
            chunks: vec![
                (
                    Cfg {
                        density: 160,
                        ..Cfg::default()
                    },
                    vec![(0, "tint", ResVal::Color(0xff111111))],
                ),
                (
                    Cfg {
                        density: 320,
                        ..Cfg::default()
                    },
                    vec![(0, "tint", ResVal::Color(0xff222222))],
                ),
                (
                    Cfg {
                        density: 480,
                        ..Cfg::default()
                    },
                    vec![(0, "tint", ResVal::Color(0xff333333))],
                ),
            ],
        },
        Group {
            name: "layout",
            chunks: vec![
                (
                    Cfg::default(),
                    vec![(0, "activity_main", ResVal::Str("res/layout/activity_main.xml"))],
                ),
                (
                    Cfg {
                        orientation: 2,
                        ..Cfg::default()
                    },
                    vec![(
                        0,
                        "activity_main",
                        ResVal::Str("res/layout-land/activity_main.xml"),
                    )],
                ),
                (
                    Cfg {
                        orientation: 2,
                        sw: 600,
                        ..Cfg::default()
                    },
                    vec![(
                        0,
                        "activity_main",
                        ResVal::Str("res/layout-land-sw600dp/activity_main.xml"),
                    )],
                ),
            ],
        },
    ];
    let res = parse_arsc(&build_arsc(&groups)).expect("parse config arsc");

    let default = DeviceConfig::default();
    assert_eq!(res.string(id_str).as_deref(), Some("default"));
    assert_eq!(res.string_for(id_str, &default).as_deref(), Some("default"));

    let mut port = DeviceConfig::default();
    port.orientation = 1;
    assert_eq!(res.string_for(id_str, &port).as_deref(), Some("port"));

    let mut land = DeviceConfig::default();
    land.orientation = 2;
    assert_eq!(res.string_for(id_str, &land).as_deref(), Some("land"));

    let mut night = DeviceConfig::default();
    night.night = Some(true);
    assert_eq!(res.string_for(id_str, &night).as_deref(), Some("night"));

    let mut sw = DeviceConfig::default();
    sw.smallest_screen_width_dp = 600;
    assert_eq!(res.string_for(id_str, &sw).as_deref(), Some("sw600"));
    assert_eq!(res.string_for(id_sw_only, &sw).as_deref(), Some("sw600-wide"));
    assert_eq!(res.string_for(id_sw_only, &default).as_deref(), Some("default-wide"));

    // Combined qualifiers all have to match.
    let mut combo = DeviceConfig::default();
    combo.orientation = 2;
    combo.smallest_screen_width_dp = 600;
    combo.night = Some(true);
    assert_eq!(
        res.string_for(id_str, &combo).as_deref(),
        Some("land-sw600-night")
    );
    combo.night = Some(false);
    assert_eq!(res.string_for(id_str, &combo).as_deref(), Some("sw600"));
    let combo_sw = combo.clone();
    combo.smallest_screen_width_dp = 400;
    assert_eq!(res.string_for(id_str, &combo).as_deref(), Some("land"));

    // Density selection: exact wins, then nearest above, then below.
    let mut mdpi = DeviceConfig::default();
    mdpi.density_dpi = 160;
    assert_eq!(res.color_for(id_color, &mdpi), Some(0xff111111u32 as i32));
    let mut xhdpi = DeviceConfig::default();
    xhdpi.density_dpi = 320;
    assert_eq!(res.color_for(id_color, &xhdpi), Some(0xff222222u32 as i32));
    let mut xxhdpi = DeviceConfig::default();
    xxhdpi.density_dpi = 480;
    assert_eq!(res.color_for(id_color, &xxhdpi), Some(0xff333333u32 as i32));
    let mut hdpi = DeviceConfig::default();
    hdpi.density_dpi = 240;
    assert_eq!(res.color_for(id_color, &hdpi), Some(0xff222222u32 as i32));

    // Layout path selection.
    assert_eq!(
        res.layout_path_for(id_layout, &default).as_deref(),
        Some("res/layout/activity_main.xml")
    );
    assert_eq!(
        res.layout_path_for(id_layout, &land).as_deref(),
        Some("res/layout-land/activity_main.xml")
    );
    assert_eq!(
        res.layout_path_for(id_layout, &combo_sw).as_deref(),
        Some("res/layout-land-sw600dp/activity_main.xml")
    );
    assert_eq!(res.find("layout", "activity_main"), Some(id_layout));
}

#[test]
fn config_aware_include_merge_and_overrides() {
    // Layout resources: default and landscape variants of `part`.
    let groups = vec![
        Group {
            name: "layout",
            chunks: vec![
                (
                    Cfg::default(),
                    vec![(0, "part", ResVal::Str("res/layout/part.xml"))],
                ),
                (
                    Cfg {
                        orientation: 2,
                        ..Cfg::default()
                    },
                    vec![(0, "part", ResVal::Str("res/layout-land/part.xml"))],
                ),
            ],
        },
        Group {
            name: "dimen",
            chunks: vec![(Cfg::default(), vec![(0, "gap", ResVal::Dim(12.0, 1))])],
        },
    ];
    let arsc = build_arsc(&groups);

    let mut part_default = Axml::new();
    part_default.start(
        "TextView",
        vec![("id", Val::Ref(0x7f09_0001)), ("text", Val::Str("Port part"))],
    );
    part_default.end("TextView");
    let part_default = part_default.bytes();

    let mut part_land = Axml::new();
    part_land.start(
        "TextView",
        vec![("id", Val::Ref(0x7f09_0001)), ("text", Val::Str("Land part"))],
    );
    part_land.end("TextView");
    let part_land = part_land.bytes();

    let mut main = Axml::new();
    main.start("LinearLayout", vec![("orientation", Val::Int(1))]);
    main.start(
        "include",
        vec![
            ("layout", Val::Str("@layout/part")),
            ("layout_marginTop", Val::Ref(0x7f02_0000)),
        ],
    );
    main.end("include");
    main.end("LinearLayout");
    let main = main.bytes();

    let mut manifest = Axml::new();
    manifest.start(
        "manifest",
        vec![("package", Val::Str("com.example.layoutnext"))],
    );
    manifest.start("application", vec![]);
    manifest.start("activity", vec![("name", Val::Str(".Main"))]);
    manifest.end("activity");
    manifest.end("application");
    manifest.end("manifest");
    let manifest = manifest.bytes();

    let apk = write_temp_apk(&[
        ("AndroidManifest.xml", &manifest[..]),
        ("resources.arsc", &arsc[..]),
        ("res/layout/main.xml", &main[..]),
        ("res/layout/part.xml", &part_default[..]),
        ("res/layout-land/part.xml", &part_land[..]),
    ]);
    let (mut vm, context) = vm_with_apk(&apk.path);
    let node = parse_layout(&main).expect("parse main layout");

    let port = DeviceConfig::default();
    let root = inflate_with_config(&mut vm, &context, &node, &port).expect("inflate port");
    let child = find_by_id(&mut vm, &root, 0x7f09_0001);
    assert_eq!(get_text(&mut vm, &child), "Port part");
    assert_eq!(lp_margin(&mut vm, &child, "top"), 12);

    let mut land = DeviceConfig::default();
    land.orientation = 2;
    let root = inflate_with_config(&mut vm, &context, &node, &land).expect("inflate land");
    let child = find_by_id(&mut vm, &root, 0x7f09_0001);
    assert_eq!(get_text(&mut vm, &child), "Land part");
    assert_eq!(lp_margin(&mut vm, &child, "top"), 12);
}

#[test]
fn arrays_plurals_attrs_and_config_bags() {
    const PLURAL_OTHER: u32 = 0x0100_0004;
    const PLURAL_ZERO: u32 = 0x0100_0005;
    const PLURAL_ONE: u32 = 0x0100_0006;
    let id_words = 0x7f01_0000u32;
    let id_nums = 0x7f01_0001u32;
    let id_plural = 0x7f02_0000u32;
    let id_alias = 0x7f02_0001u32;
    let id_style = 0x7f04_0000u32;
    let groups = vec![
        Group {
            name: "array",
            chunks: vec![(
                Cfg::default(),
                vec![
                    (
                        0,
                        "words",
                        ResVal::Bag {
                            parent: 0,
                            items: vec![
                                (0, ResVal::Str("alpha")),
                                (0, ResVal::Str("beta")),
                                (0, ResVal::Str("gamma")),
                            ],
                        },
                    ),
                    (
                        1,
                        "numbers",
                        ResVal::Bag {
                            parent: 0,
                            items: vec![
                                (0, ResVal::Int(3)),
                                (0, ResVal::Int(5)),
                                (0, ResVal::Int(8)),
                            ],
                        },
                    ),
                ],
            )],
        },
        Group {
            name: "plurals",
            chunks: vec![(
                Cfg::default(),
                vec![
                    (
                        0,
                        "items",
                        ResVal::Bag {
                            parent: 0,
                            items: vec![
                                (PLURAL_OTHER, ResVal::Str("many items")),
                                (PLURAL_ONE, ResVal::Str("one item")),
                                (PLURAL_ZERO, ResVal::Str("no items")),
                            ],
                        },
                    ),
                    (
                        1,
                        "alias",
                        ResVal::Bag {
                            parent: 0,
                            items: vec![(PLURAL_OTHER, ResVal::Ref(id_alias))],
                        },
                    ),
                ],
            )],
        },
        Group {
            name: "string",
            chunks: vec![(Cfg::default(), vec![(0, "solo", ResVal::Str("solo"))])],
        },
        Group {
            name: "style",
            chunks: vec![(
                Cfg::default(),
                vec![(
                    0,
                    "Custom",
                    ResVal::Bag {
                        parent: 0,
                        items: vec![(ATTR_TEXT, ResVal::Ref(0x7f03_0000))],
                    },
                )],
            )],
        },
        Group {
            name: "attr",
            chunks: vec![(
                Cfg::default(),
                vec![(
                    0,
                    "customAttr",
                    ResVal::Bag {
                        parent: 0,
                        items: vec![],
                    },
                )],
            )],
        },
    ];
    let res = parse_arsc(&build_arsc(&groups)).expect("parse arrays arsc");

    let cfg = DeviceConfig::default();
    assert_eq!(
        res.string_array_for(id_words, &cfg),
        Some(vec!["alpha".into(), "beta".into(), "gamma".into()])
    );
    assert_eq!(res.int_array_for(id_nums, &cfg), Some(vec![3, 5, 8]));
    assert_eq!(res.array_values_for(id_words, &cfg).unwrap().len(), 3);

    assert_eq!(res.plural(id_plural, 0).as_deref(), Some("no items"));
    assert_eq!(res.plural(id_plural, 1).as_deref(), Some("one item"));
    assert_eq!(res.plural(id_plural, 2).as_deref(), Some("many items"));
    assert_eq!(res.plural(id_plural, 11).as_deref(), Some("many items"));

    // attr type names and lookups
    assert_eq!(res.find("attr", "customAttr"), Some(0x7f05_0000));
    assert_eq!(res.type_name(0x7f05_0000).as_deref(), Some("attr"));
    assert_eq!(res.find("style", "Custom"), Some(id_style));
    let rv = res.resolve_theme_attr(id_style, ATTR_TEXT).unwrap();
    assert_eq!(rv.data_type, TYPE_STRING);
    assert_eq!(res.string_at(rv.data), "solo");

    // array alias bag with a dangling reference yields the reference value
    let vals = res.array_values_for(id_alias, &cfg).unwrap();
    assert_eq!(vals, vec![ResValue::Ref(id_alias)]);
}

#[test]
fn existing_layout_demo_fixture_inflates_with_refs() {
    let fixture = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/layout_demo.apk"
    ));
    let apk = Apk::load(fixture).expect("load layout_demo.apk");
    let res = parse_arsc(&apk.read("resources.arsc").expect("arsc")).expect("parse arsc");

    let (mut vm, context) = new_vm(Some(res));
    let bytes = apk
        .read("res/layout/activity_main.xml")
        .expect("read layout xml");
    let node = parse_layout(&bytes).expect("parse layout xml");
    let root = inflate_with_config(&mut vm, &context, &node, &DeviceConfig::default())
        .expect("inflate fixture layout");
    assert_eq!(cls_of(&root), "Landroid/widget/LinearLayout;");

    let label = find_by_id(&mut vm, &root, 0x7f03_0001);
    assert_eq!(get_text(&mut vm, &label), "Layout Hello");
    let button = find_by_id(&mut vm, &root, 0x7f03_0002);
    assert_eq!(get_text(&mut vm, &button), "Press");

    // Reference resolution through the fixture's resources.arsc.
    let res_node = ln(
        "TextView",
        vec![
            ("android:id", AttrValue::Int(0x7f03_0009)),
            ("android:text", AttrValue::Ref(0x7f01_0000)),
        ],
        vec![],
    );
    let tv = inflate_with_config(&mut vm, &context, &res_node, &DeviceConfig::default())
        .expect("inflate text ref");
    assert_eq!(get_text(&mut vm, &tv), "Layout Hello");
}
