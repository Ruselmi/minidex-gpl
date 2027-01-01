// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::apk::Apk;
use minidex_runtime::res::{parse_arsc, Value};

fn u16b(v: &mut Vec<u8>, x: u16) {
    v.extend_from_slice(&x.to_le_bytes());
}

fn u32b(v: &mut Vec<u8>, x: u32) {
    v.extend_from_slice(&x.to_le_bytes());
}

fn string_pool(strings: &[&str], utf8: bool) -> Vec<u8> {
    let mut data = Vec::new();
    let mut offsets = Vec::new();
    for s in strings {
        offsets.push(data.len() as u32);
        if utf8 {
            let units = s.encode_utf16().count();
            if units > 0x7f {
                data.push(0x80 | (units >> 8) as u8);
                data.push(units as u8);
            } else {
                data.push(units as u8);
            }
            let bytes = s.as_bytes();
            if bytes.len() > 0x7f {
                data.push(0x80 | (bytes.len() >> 8) as u8);
                data.push(bytes.len() as u8);
            } else {
                data.push(bytes.len() as u8);
            }
            data.extend_from_slice(bytes);
            data.push(0);
        } else {
            let units: Vec<u16> = s.encode_utf16().collect();
            u16b(&mut data, units.len() as u16);
            for u in &units {
                u16b(&mut data, *u);
            }
            u16b(&mut data, 0);
        }
    }
    let strings_start = 28 + offsets.len() * 4;
    let mut out = Vec::new();
    u16b(&mut out, 0x0001);
    u16b(&mut out, 28);
    u32b(&mut out, 0);
    u32b(&mut out, strings.len() as u32);
    u32b(&mut out, 0);
    u32b(&mut out, if utf8 { 0x100 } else { 0 });
    u32b(&mut out, strings_start as u32);
    u32b(&mut out, 0);
    for o in &offsets {
        u32b(&mut out, *o);
    }
    out.extend_from_slice(&data);
    while out.len() % 4 != 0 {
        out.push(0);
    }
    let size = out.len() as u32;
    out[4..8].copy_from_slice(&size.to_le_bytes());
    out
}

fn entry_normal(key: u32, data_type: u8, data: u32) -> Vec<u8> {
    let mut e = Vec::new();
    u16b(&mut e, 8);
    u16b(&mut e, 0);
    u32b(&mut e, key);
    u16b(&mut e, 8);
    e.push(0);
    e.push(data_type);
    u32b(&mut e, data);
    e
}

fn entry_compact(key: u16, data_type: u8, data: u32) -> Vec<u8> {
    let mut e = Vec::new();
    u16b(&mut e, key);
    u16b(&mut e, 0x0008 | ((data_type as u16) << 8));
    u32b(&mut e, data);
    e
}

fn entry_bag(key: u32) -> Vec<u8> {
    let mut e = Vec::new();
    u16b(&mut e, 16);
    u16b(&mut e, 0x0001);
    u32b(&mut e, key);
    u32b(&mut e, 0);
    u32b(&mut e, 0);
    e
}

/// Build a RES_TABLE_TYPE_TYPE chunk. `flags`: 1 = sparse, 2 = 16-bit offsets.
fn type_chunk(type_id: u8, flags: u8, entries: &[(u16, Vec<u8>)]) -> Vec<u8> {
    let config_size: u32 = 64;
    let header_size = 20 + config_size as usize;
    let sparse = flags & 1 != 0;
    let offset16 = flags & 2 != 0;
    let mut entry_data = Vec::new();
    let mut offsets: Vec<u32>;
    let entry_count: usize;
    if sparse {
        entry_count = entries.len();
        offsets = Vec::new();
        for (idx, e) in entries {
            offsets.push((*idx as u32) | (((entry_data.len() / 4) as u32) << 16));
            entry_data.extend_from_slice(e);
        }
    } else {
        entry_count = entries.iter().map(|(i, _)| *i as usize + 1).max().unwrap_or(0);
        offsets = vec![0xffff_ffff; entry_count];
        for (idx, e) in entries {
            offsets[*idx as usize] = entry_data.len() as u32;
            entry_data.extend_from_slice(e);
        }
    }
    let rec_size = if offset16 && !sparse { 2 } else { 4 };
    let entries_start = header_size + entry_count * rec_size;
    let mut out = Vec::new();
    u16b(&mut out, 0x0201);
    u16b(&mut out, header_size as u16);
    u32b(&mut out, 0);
    out.push(type_id);
    out.push(flags);
    u16b(&mut out, 0);
    u32b(&mut out, entry_count as u32);
    u32b(&mut out, entries_start as u32);
    u32b(&mut out, config_size);
    out.resize(header_size, 0);
    for i in 0..entry_count {
        let o = offsets[i];
        if sparse {
            u32b(&mut out, o);
        } else if offset16 {
            u16b(
                &mut out,
                if o == 0xffff_ffff { 0xffff } else { (o / 4) as u16 },
            );
        } else {
            u32b(&mut out, o);
        }
    }
    out.extend_from_slice(&entry_data);
    while out.len() % 4 != 0 {
        out.push(0);
    }
    let size = out.len() as u32;
    out[4..8].copy_from_slice(&size.to_le_bytes());
    out
}

fn package(pkg_id: u32, type_pool: &[u8], key_pool: &[u8], children: &[Vec<u8>]) -> Vec<u8> {
    let header_size = 288usize;
    let mut p = Vec::new();
    u16b(&mut p, 0x0200);
    u16b(&mut p, header_size as u16);
    u32b(&mut p, 0);
    u32b(&mut p, pkg_id);
    p.extend_from_slice(&[0u8; 256]);
    u32b(&mut p, header_size as u32);
    u32b(&mut p, 0);
    u32b(&mut p, (header_size + type_pool.len()) as u32);
    u32b(&mut p, 0);
    u32b(&mut p, 0);
    assert_eq!(p.len(), header_size);
    p.extend_from_slice(type_pool);
    p.extend_from_slice(key_pool);
    for c in children {
        p.extend_from_slice(c);
    }
    let size = p.len() as u32;
    p[4..8].copy_from_slice(&size.to_le_bytes());
    p
}

fn arsc(global_pool: &[u8], packages: &[Vec<u8>]) -> Vec<u8> {
    let mut t = Vec::new();
    u16b(&mut t, 0x0002);
    u16b(&mut t, 12);
    u32b(&mut t, 0);
    u32b(&mut t, packages.len() as u32);
    t.extend_from_slice(global_pool);
    for p in packages {
        t.extend_from_slice(p);
    }
    let size = t.len() as u32;
    t[4..8].copy_from_slice(&size.to_le_bytes());
    t
}

fn synthetic_table(utf8: bool) -> Vec<u8> {
    let global = string_pool(&["Hello", "res/layout/activity_main.xml"], utf8);
    let types = string_pool(
        &["string", "layout", "integer", "alias", "sparse", "offset16"],
        utf8,
    );
    let keys = string_pool(&["app_name", "activity_main", "answer", "alias_name"], !utf8);
    let children = vec![
        // type id 1 "string": entry 0 -> string "Hello", entry 1 -> int 42
        type_chunk(
            1,
            0,
            &[
                (0, entry_normal(0, 0x03, 0)),
                (1, entry_normal(1, 0x10, 42)),
                (2, entry_bag(1)),
            ],
        ),
        // type id 2 "layout": entry 0 -> layout path string
        type_chunk(2, 0, &[(0, entry_normal(1, 0x03, 1))]),
        // type id 3 "integer": compact entry + normal entry
        type_chunk(
            3,
            0,
            &[
                (0, entry_compact(2, 0x10, 42)),
                (1, entry_normal(2, 0x10, 7)),
            ],
        ),
        // type id 4 "alias": references to string and layout ids
        type_chunk(
            4,
            0,
            &[
                (0, entry_normal(3, 0x01, 0x7f01_0000)),
                (1, entry_normal(3, 0x01, 0x7f02_0000)),
            ],
        ),
        // type id 5 "sparse": sparse record index 3 -> string "Hello"
        type_chunk(5, 1, &[(3, entry_normal(0, 0x03, 0))]),
        // type id 6 "offset16": 16-bit offset, entry 1 -> int 9
        type_chunk(6, 2, &[(1, entry_normal(0, 0x10, 9))]),
    ];
    arsc(&global, &[package(0x7f, &types, &keys, &children)])
}

#[test]
fn synthetic_utf8_table_reads_strings_layouts_and_refs() {
    let bytes = synthetic_table(true);
    let res = parse_arsc(&bytes).unwrap();

    assert_eq!(res.string(0x7f01_0000).as_deref(), Some("Hello"));
    assert_eq!(res.int(0x7f01_0001), Some(42));
    assert_eq!(
        res.layout_path(0x7f02_0000).as_deref(),
        Some("res/layout/activity_main.xml")
    );
    // compact entry
    assert_eq!(res.int(0x7f03_0000), Some(42));
    assert_eq!(res.int(0x7f03_0001), Some(7));
    // reference chains
    assert_eq!(res.string(0x7f04_0000).as_deref(), Some("Hello"));
    assert_eq!(
        res.layout_path(0x7f04_0001).as_deref(),
        Some("res/layout/activity_main.xml")
    );
    // sparse and offset16 entries
    assert_eq!(res.string(0x7f05_0003).as_deref(), Some("Hello"));
    assert_eq!(res.int(0x7f06_0001), Some(9));

    // bag entries are skipped
    assert!(res.has(0x7f01_0000));
    assert!(!res.has(0x7f01_0002));
    assert!(!res.has(0x7f01_0003));
    assert_eq!(res.value(0x7f01_0000), Some(Value::String("Hello".into())));
    assert_eq!(res.value(0x7f01_0001), Some(Value::Int(42)));
    // a sparse slot without a record is absent
    assert!(!res.has(0x7f05_0000));
}

#[test]
fn synthetic_utf16_table_reads_non_ascii_values() {
    let global = string_pool(&["Héllo 😀", "res/layout/main.xml"], false);
    let types = string_pool(&["string", "layout"], false);
    let keys = string_pool(&["greeting", "main"], false);
    let children = vec![
        type_chunk(1, 0, &[(0, entry_normal(0, 0x03, 0))]),
        type_chunk(2, 0, &[(0, entry_normal(1, 0x03, 1))]),
    ];
    let bytes = arsc(&global, &[package(0x7f, &types, &keys, &children)]);
    let res = parse_arsc(&bytes).unwrap();
    assert_eq!(res.string(0x7f01_0000).as_deref(), Some("Héllo 😀"));
    assert_eq!(
        res.layout_path(0x7f02_0000).as_deref(),
        Some("res/layout/main.xml")
    );
}

#[test]
fn rejects_non_arsc_input() {
    assert!(parse_arsc(b"").is_err());
    assert!(parse_arsc(b"not a resource table at all").is_err());
    let mut bad = synthetic_table(true);
    bad[0] = 0x09;
    assert!(parse_arsc(&bad).is_err());
}

#[test]
fn real_apk_resources_parse() {
    let path = std::path::Path::new(r"C:\Users\rusel\.capy\work\di_test.apk");
    if !path.exists() {
        return;
    }
    let apk = Apk::load(path).unwrap();
    if !apk.has_resources {
        return;
    }
    let bytes = apk.read("resources.arsc").unwrap();
    let res = parse_arsc(&bytes).unwrap();
    let ids = res.ids();
    assert!(!ids.is_empty(), "no resource entries parsed");

    let mut string_count = 0usize;
    let mut layout_count = 0usize;
    let mut sample_layout: Option<(u32, String)> = None;
    for id in &ids {
        if res.string(*id).is_some() {
            string_count += 1;
        }
        if let Some(p) = res.layout_path(*id) {
            if p.starts_with("res/layout") && p.ends_with(".xml") {
                layout_count += 1;
                if sample_layout.is_none() {
                    sample_layout = Some((*id, p));
                }
            }
        }
    }
    println!(
        "parsed {} resource ids: {} strings, {} layout paths, sample layout {:?}",
        ids.len(),
        string_count,
        layout_count,
        sample_layout
    );
    assert!(string_count > 0, "expected at least one string resource");
    assert!(layout_count > 0, "expected at least one layout resource");
}
