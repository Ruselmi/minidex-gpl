// SPDX-License-Identifier: GPL-3.0-or-later
//! Synthetic binary Android XML (AXML) fixtures for the layout parser.

use minidex_runtime::layout_xml::{parse_layout, AttrValue};

const NO_INDEX: u32 = 0xFFFF_FFFF;
const ANDROID: &str = "http://schemas.android.com/apk/res/android";

fn push16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn push32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

enum TestVal {
    Str(&'static str),
    Int(i32),
    Bool(bool),
    Ref(u32),
    Other,
}

struct TestAttr {
    ns: Option<&'static str>,
    name: &'static str,
    val: TestVal,
}

struct Builder {
    strings: Vec<String>,
    chunks: Vec<Vec<u8>>,
}

impl Builder {
    fn new() -> Self {
        Self { strings: Vec::new(), chunks: Vec::new() }
    }

    fn intern(&mut self, s: &str) -> u32 {
        if let Some(i) = self.strings.iter().position(|x| x == s) {
            return i as u32;
        }
        self.strings.push(s.to_string());
        (self.strings.len() - 1) as u32
    }

    fn ns_chunk(&mut self, ty: u16, prefix: &str, uri: &str) {
        let p = self.intern(prefix);
        let u = self.intern(uri);
        let mut c = Vec::new();
        push16(&mut c, ty);
        push16(&mut c, 16);
        push32(&mut c, 24);
        push32(&mut c, 0);
        push32(&mut c, NO_INDEX);
        push32(&mut c, p);
        push32(&mut c, u);
        self.chunks.push(c);
    }

    fn start_ns(&mut self, prefix: &str, uri: &str) {
        self.ns_chunk(0x0100, prefix, uri);
    }

    fn end_ns(&mut self, prefix: &str, uri: &str) {
        self.ns_chunk(0x0101, prefix, uri);
    }

    fn cdata(&mut self, text: &str) {
        let idx = self.intern(text);
        let mut c = Vec::new();
        push16(&mut c, 0x0104);
        push16(&mut c, 16);
        push32(&mut c, 28);
        push32(&mut c, 0);
        push32(&mut c, NO_INDEX);
        push32(&mut c, idx);
        push16(&mut c, 8);
        c.push(0);
        c.push(0x03);
        push32(&mut c, idx);
        self.chunks.push(c);
    }

    fn start_element(&mut self, name: &str, attrs: &[TestAttr]) {
        let name_idx = self.intern(name);
        let mut attr_bytes = Vec::new();
        for a in attrs {
            let ns = match a.ns {
                Some(u) => self.intern(u),
                None => NO_INDEX,
            };
            let n = self.intern(a.name);
            let (dtype, data) = match a.val {
                TestVal::Str(s) => (0x03u8, self.intern(s)),
                TestVal::Int(v) => (0x10u8, v as u32),
                TestVal::Bool(v) => (0x12u8, v as u32),
                TestVal::Ref(v) => (0x01u8, v),
                TestVal::Other => (0x05u8, 0),
            };
            push32(&mut attr_bytes, ns);
            push32(&mut attr_bytes, n);
            push32(&mut attr_bytes, NO_INDEX);
            push16(&mut attr_bytes, 8);
            attr_bytes.push(0);
            attr_bytes.push(dtype);
            push32(&mut attr_bytes, data);
        }
        let csz = 16 + 20 + attr_bytes.len();
        let mut c = Vec::new();
        push16(&mut c, 0x0102);
        push16(&mut c, 16);
        push32(&mut c, csz as u32);
        push32(&mut c, 0);
        push32(&mut c, NO_INDEX);
        push32(&mut c, NO_INDEX);
        push32(&mut c, name_idx);
        push16(&mut c, 20);
        push16(&mut c, 20);
        push16(&mut c, attrs.len() as u16);
        push16(&mut c, 0);
        push16(&mut c, 0);
        push16(&mut c, 0);
        c.extend_from_slice(&attr_bytes);
        self.chunks.push(c);
    }

    fn end_element(&mut self, name: &str) {
        let idx = self.intern(name);
        let mut c = Vec::new();
        push16(&mut c, 0x0103);
        push16(&mut c, 16);
        push32(&mut c, 24);
        push32(&mut c, 0);
        push32(&mut c, NO_INDEX);
        push32(&mut c, NO_INDEX);
        push32(&mut c, idx);
        self.chunks.push(c);
    }

    fn resource_map(&mut self, ids: &[u32]) {
        let mut c = Vec::new();
        push16(&mut c, 0x0180);
        push16(&mut c, 8);
        push32(&mut c, 8 + 4 * ids.len() as u32);
        for id in ids {
            push32(&mut c, *id);
        }
        self.chunks.push(c);
    }

    fn string_pool(&self, utf8: bool) -> Vec<u8> {
        let mut offsets = Vec::new();
        let mut data = Vec::new();
        for s in &self.strings {
            offsets.push(data.len() as u32);
            if utf8 {
                let utf16_len = s.encode_utf16().count();
                push_len8(&mut data, utf16_len);
                push_len8(&mut data, s.len());
                data.extend_from_slice(s.as_bytes());
                data.push(0);
            } else {
                let units: Vec<u16> = s.encode_utf16().collect();
                push16(&mut data, units.len() as u16);
                for u in units {
                    push16(&mut data, u);
                }
                push16(&mut data, 0);
            }
        }
        while data.len() % 4 != 0 {
            data.push(0);
        }
        let header_size = 28u32;
        let strings_start = header_size + 4 * self.strings.len() as u32;
        let total = strings_start + data.len() as u32;
        let mut out = Vec::new();
        push16(&mut out, 0x0001);
        push16(&mut out, 28);
        push32(&mut out, total);
        push32(&mut out, self.strings.len() as u32);
        push32(&mut out, 0);
        push32(&mut out, if utf8 { 0x100 } else { 0 });
        push32(&mut out, strings_start);
        push32(&mut out, 0);
        for o in offsets {
            push32(&mut out, o);
        }
        out.extend_from_slice(&data);
        out
    }

    fn finish(self, utf8: bool, with_map: bool) -> Vec<u8> {
        let pool = self.string_pool(utf8);
        let mut body = pool;
        if with_map {
            let mut b = Builder::new();
            b.resource_map(&[0x0100_0000, 0x0101_0000]);
            // resource map chunk is independent of the string pool
            let map = b.chunks.pop().unwrap();
            body.extend_from_slice(&map);
        }
        for c in &self.chunks {
            body.extend_from_slice(c);
        }
        let mut out = Vec::new();
        push16(&mut out, 0x0003);
        push16(&mut out, 8);
        push32(&mut out, 8 + body.len() as u32);
        out.extend_from_slice(&body);
        out
    }
}

fn push_len8(out: &mut Vec<u8>, len: usize) {
    if len >= 0x80 {
        out.push(0x80 | ((len >> 8) as u8));
        out.push((len & 0xff) as u8);
    } else {
        out.push(len as u8);
    }
}

fn build_layout(utf8: bool) -> Vec<u8> {
    let mut b = Builder::new();
    b.start_ns("android", ANDROID);
    b.start_element(
        "LinearLayout",
        &[
            TestAttr { ns: None, name: "android:orientation", val: TestVal::Str("vertical") },
            TestAttr { ns: Some(ANDROID), name: "padding", val: TestVal::Int(16) },
        ],
    );
    b.cdata("ignored text");
    b.start_element(
        "TextView",
        &[
            TestAttr { ns: Some(ANDROID), name: "id", val: TestVal::Ref(0x7f05_0001) },
            TestAttr { ns: None, name: "text", val: TestVal::Str("Hello World") },
        ],
    );
    b.end_element("TextView");
    b.start_element(
        "Button",
        &[
            TestAttr { ns: Some(ANDROID), name: "id", val: TestVal::Ref(0x7f05_0002) },
            TestAttr { ns: None, name: "android:text", val: TestVal::Str("Click Me") },
            TestAttr { ns: Some(ANDROID), name: "visibility", val: TestVal::Bool(false) },
        ],
    );
    b.end_element("Button");
    b.end_element("LinearLayout");
    b.end_ns("android", ANDROID);
    b.finish(utf8, true)
}

#[test]
fn parses_layout_tree_and_attributes() {
    let bytes = build_layout(true);
    let root = parse_layout(&bytes).expect("parse UTF-8 layout");
    assert_eq!(root.tag, "LinearLayout");
    assert_eq!(root.attr_str("orientation"), Some("vertical"));
    assert_eq!(root.attr_str("android:orientation"), Some("vertical"));
    assert_eq!(root.attr_int("padding"), Some(16));
    assert_eq!(root.children.len(), 2);

    let tv = &root.children[0];
    assert_eq!(tv.tag, "TextView");
    assert_eq!(tv.attr_ref("id"), Some(0x7f05_0001));
    assert_eq!(tv.attr_ref("android:id"), Some(0x7f05_0001));
    assert_eq!(tv.attr_str("text"), Some("Hello World"));
    assert!(tv.attrs.iter().any(|(k, v)| k == "id" && *v == AttrValue::Ref(0x7f05_0001)));
    assert!(tv.children.is_empty());

    let btn = &root.children[1];
    assert_eq!(btn.tag, "Button");
    assert_eq!(btn.attr_ref("id"), Some(0x7f05_0002));
    assert_eq!(btn.attr_str("text"), Some("Click Me"));
    assert_eq!(btn.attr_bool("visibility"), Some(false));
    assert_eq!(btn.attr_int("text"), None);
    assert_eq!(btn.attr_str("missing"), None);
}

#[test]
fn parses_utf16_string_pool_and_other_types() {
    let bytes = build_layout(false);
    let root = parse_layout(&bytes).expect("parse UTF-16 layout");
    assert_eq!(root.tag, "LinearLayout");
    assert_eq!(root.attr_str("orientation"), Some("vertical"));
    assert_eq!(root.children[1].attr_str("text"), Some("Click Me"));
    assert_eq!(root.children[1].attr_bool("visibility"), Some(false));

    let mut b = Builder::new();
    b.start_element(
        "View",
        &[
            TestAttr { ns: None, name: "layout_width", val: TestVal::Other },
            TestAttr { ns: None, name: "enabled", val: TestVal::Bool(true) },
            TestAttr { ns: None, name: "text", val: TestVal::Str("x") },
        ],
    );
    b.end_element("View");
    let parsed = parse_layout(&b.finish(true, false)).expect("parse other types");
    assert_eq!(parsed.tag, "View");
    assert_eq!(parsed.attr("layout_width"), Some(&AttrValue::Other));
    assert_eq!(parsed.attr_bool("enabled"), Some(true));
    assert_eq!(parsed.attr_str("text"), Some("x"));
}

#[test]
fn rejects_malformed_input() {
    assert!(parse_layout(b"").is_err());
    assert!(parse_layout(b"not binary xml").is_err());
    assert!(parse_layout(b"\x03\x00\x08\x00\xff\xff\xff\xff").is_err());

    let valid = build_layout(true);
    assert!(parse_layout(&valid[..valid.len() - 4]).is_err());
    assert!(parse_layout(&valid[..12]).is_err());

    let mut bad_total = valid.clone();
    bad_total[4..8].copy_from_slice(&(valid.len() as u32 + 100).to_le_bytes());
    assert!(parse_layout(&bad_total).is_err());

    let mut wrong_magic = valid.clone();
    wrong_magic[0] = 0x42;
    assert!(parse_layout(&wrong_magic).is_err());
}
