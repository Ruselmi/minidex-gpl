// SPDX-License-Identifier: GPL-3.0-or-later
//! Extended resources.arsc tests: resource/type names, complex bag (array)
//! entries, raw typed getters, and config selection preferring the default
//! configuration.

use minidex_runtime::apk::Apk;
use minidex_runtime::res::{parse_arsc, ResValue, Value};
use std::path::Path;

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

/// ResTable_map_entry with `parent` and a list of (name, data_type, data).
fn entry_bag(key: u32, parent: u32, items: &[(u32, u8, u32)]) -> Vec<u8> {
    let mut e = Vec::new();
    u16b(&mut e, 16);
    u16b(&mut e, 0x0001);
    u32b(&mut e, key);
    u32b(&mut e, parent);
    u32b(&mut e, items.len() as u32);
    for (name, dt, data) in items {
        u32b(&mut e, *name);
        u16b(&mut e, 8);
        e.push(0);
        e.push(*dt);
        u32b(&mut e, *data);
    }
    e
}

fn type_chunk_cfg(
    type_id: u8,
    flags: u8,
    cfg_byte: u8,
    entries: &[(u16, Vec<u8>)],
) -> Vec<u8> {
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
    if cfg_byte != 0 {
        out[20 + 4] = cfg_byte;
    }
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

fn type_chunk(type_id: u8, flags: u8, entries: &[(u16, Vec<u8>)]) -> Vec<u8> {
    type_chunk_cfg(type_id, flags, 0, entries)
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
    let global = string_pool(
        &[
            "Hello",
            "res/layout/activity_main.xml",
            "Alpha",
            "Beta",
            "Local",
        ],
        utf8,
    );
    let types = string_pool(
        &[
            "string",
            "layout",
            "array",
            "dimens",
            "bools",
            "cfg",
        ],
        utf8,
    );
    let keys = string_pool(
        &[
            "app_name",
            "activity_main",
            "greetings",
            "numbers",
            "space",
            "enabled",
            "cfg_value",
        ],
        !utf8,
    );
    let children = vec![
        // type 1 "string": names + string + array bag + compact-name entry
        type_chunk(
            1,
            0,
            &[
                (0, entry_normal(0, 0x03, 0)),
                (
                    1,
                    entry_bag(
                        2,
                        0,
                        &[(0, 0x03, 2), (0, 0x03, 3)],
                    ),
                ),
                (2, entry_compact(0, 0x03, 2)),
            ],
        ),
        // type 2 "layout"
        type_chunk(2, 0, &[(0, entry_normal(1, 0x03, 1))]),
        // type 3 "array": integer array referencing ints is not needed; use
        // literal ints and a reference to "Hello".
        type_chunk(
            3,
            0,
            &[
                (
                    0,
                    entry_bag(
                        3,
                        0,
                        &[(0, 0x10, 1), (0, 0x10, 2), (0, 0x10, 3)],
                    ),
                ),
                (
                    1,
                    entry_bag(
                        3,
                        0,
                        &[(0, 0x03, 0), (0, 0x03, 4)],
                    ),
                ),
            ],
        ),
        // type 4 "dimens": a dimension (complex fixed point) and a dimension
        // exposed through a reference.
        type_chunk(
            4,
            0,
            &[
                (0, entry_normal(4, 0x05, 0x0000_0105)),
                (1, entry_normal(4, 0x01, 0x7f04_0000)),
            ],
        ),
        // type 5 "bools"
        type_chunk(5, 0, &[(0, entry_normal(5, 0x12, 0xffff_ffff))]),
        // type 6 "cfg": non-default config first, then default. Default must
        // win even though it appears later in the file.
        type_chunk_cfg(
            6,
            0,
            1,
            &[(0, entry_normal(6, 0x03, 4))],
        ),
        type_chunk_cfg(
            6,
            0,
            0,
            &[(0, entry_normal(6, 0x03, 0))],
        ),
    ];
    arsc(&global, &[package(0x7f, &types, &keys, &children)])
}

#[test]
fn names_and_type_names_come_from_package_pools() {
    let bytes = synthetic_table(true);
    let res = parse_arsc(&bytes).unwrap();

    assert_eq!(res.name(0x7f01_0000).as_deref(), Some("app_name"));
    assert_eq!(res.type_name(0x7f01_0000).as_deref(), Some("string"));
    assert_eq!(res.name(0x7f01_0001).as_deref(), Some("greetings"));
    assert_eq!(res.type_name(0x7f01_0001).as_deref(), Some("string"));
    assert_eq!(res.name(0x7f01_0002).as_deref(), Some("app_name"));
    assert_eq!(res.name(0x7f02_0000).as_deref(), Some("activity_main"));
    assert_eq!(res.type_name(0x7f02_0000).as_deref(), Some("layout"));
    assert_eq!(res.name(0x7f99_0000), None);
    assert_eq!(res.type_name(0x7f99_0000), None);
}

#[test]
fn arrays_are_parsed_as_bags_and_resolved() {
    let bytes = synthetic_table(true);
    let res = parse_arsc(&bytes).unwrap();

    // Array entry is not part of the simple-entry id index, but is a bag.
    assert!(!res.has(0x7f01_0001));
    assert!(res.has_bag(0x7f01_0001));
    assert!(res.bag_ids().contains(&0x7f01_0001));

    let items = res.array(0x7f01_0001).expect("array bag");
    assert_eq!(items.len(), 2);
    assert_eq!(
        items[0],
        ResValue {
            name: 0,
            data_type: 0x03,
            data: 2
        }
    );
    assert_eq!(
        res.string_array(0x7f01_0001).unwrap(),
        vec!["Alpha".to_string(), "Beta".to_string()]
    );

    assert_eq!(res.int_array(0x7f03_0000).unwrap(), vec![1, 2, 3]);
    assert_eq!(res.array_values(0x7f03_0000).unwrap().len(), 3);
    assert_eq!(
        res.string_array(0x7f03_0001).unwrap(),
        vec!["Hello".to_string(), "Local".to_string()]
    );
    // A simple entry is not an array.
    assert_eq!(res.array(0x7f01_0000), None);
    assert_eq!(res.array_values(0x7f01_0000), None);
    assert_eq!(res.string_array(0x7f01_0000), None);
}

#[test]
fn raw_typed_getters_and_bool() {
    let bytes = synthetic_table(true);
    let res = parse_arsc(&bytes).unwrap();

    assert_eq!(res.dimension_raw(0x7f04_0000), Some(0x0000_0105));
    // Reference to a dimension resolves through the reference chain.
    assert_eq!(res.dimension_raw(0x7f04_0001), Some(0x0000_0105));
    assert_eq!(res.raw(0x7f04_0000), Some((0x05, 0x0000_0105)));
    assert_eq!(res.bool(0x7f05_0000), Some(true));
    assert_eq!(res.value(0x7f04_0000), Some(Value::Other));
    assert_eq!(res.dimension_raw(0x7f01_0000), None);
}

#[test]
fn config_selection_prefers_default_then_first_available() {
    let bytes = synthetic_table(true);
    let res = parse_arsc(&bytes).unwrap();

    // Default config ("Hello") was encoded after a non-default config
    // ("Local") and must still win.
    assert_eq!(res.string(0x7f06_0000).as_deref(), Some("Hello"));
}

#[test]
fn real_apk_resources_expose_names_and_bags() {
    let path = Path::new(r"C:\Users\rusel\.capy\work\di_test.apk");
    if !path.exists() {
        return;
    }
    let apk = Apk::load(path).unwrap();
    if !apk.has_resources {
        return;
    }
    let bytes = apk.read("resources.arsc").unwrap();
    let res = parse_arsc(&bytes).unwrap();

    let mut named = 0usize;
    let mut typed = 0usize;
    let mut layouts = 0usize;
    for id in res.ids() {
        if res.name(id).is_some() {
            named += 1;
        }
        if res.type_name(id).is_some() {
            typed += 1;
        }
        if let Some(p) = res.layout_path(id) {
            if p.starts_with("res/layout") && p.ends_with(".xml") {
                layouts += 1;
            }
        }
    }
    let bags = res.bag_ids();
    let arrays = bags
        .iter()
        .filter(|id| res.type_name(**id).map(|t| t.contains("array")).unwrap_or(false))
        .count();
    let mut sample_array: Option<(u32, Vec<Value>)> = None;
    for id in &bags {
        if let Some(vals) = res.array_values(*id) {
            if !vals.is_empty() && sample_array.is_none() {
                sample_array = Some((*id, vals));
            }
        }
    }
    println!(
        "real apk: {} ids, {} named, {} typed, {} layouts, {} bags, {} arrays, sample {:?}",
        res.ids().len(),
        named,
        typed,
        layouts,
        bags.len(),
        arrays,
        sample_array
    );
    assert!(named > 0, "expected named resources");
    assert!(typed > 0, "expected resource type names");
    assert!(layouts > 0, "expected layout paths");
    assert!(!bags.is_empty(), "expected complex/bag entries");
    assert!(sample_array.is_some(), "expected at least one non-empty bag");
}
