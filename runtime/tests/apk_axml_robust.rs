// SPDX-License-Identifier: GPL-3.0-or-later
//! Robustness tests for malformed AXML/APK manifests: every bad input must
//! return `Err` (or, where the parser is deliberately lenient, `Ok`) without
//! panicking.

use minidex_runtime::apk::{parse_manifest, Apk};
use std::io::Read;
use std::path::{Path, PathBuf};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn manifest_bytes(name: &str) -> Vec<u8> {
    let path = fixture(name);
    let file = std::fs::File::open(&path).unwrap_or_else(|e| panic!("open {name}: {e}"));
    let mut zip = zip::ZipArchive::new(file).unwrap_or_else(|e| panic!("zip {name}: {e}"));
    let mut entry = zip
        .by_name("AndroidManifest.xml")
        .unwrap_or_else(|e| panic!("manifest entry in {name}: {e}"));
    let mut out = Vec::new();
    entry
        .read_to_end(&mut out)
        .unwrap_or_else(|e| panic!("read manifest in {name}: {e}"));
    out
}

fn u16b(v: &mut Vec<u8>, x: u16) {
    v.extend_from_slice(&x.to_le_bytes());
}
fn u32b(v: &mut Vec<u8>, x: u32) {
    v.extend_from_slice(&x.to_le_bytes());
}

fn utf16_pool(strings: &[&str]) -> Vec<u8> {
    let mut data = Vec::new();
    let mut offsets = Vec::new();
    for s in strings {
        offsets.push(data.len() as u32);
        let units: Vec<u16> = s.encode_utf16().collect();
        u16b(&mut data, units.len() as u16);
        for u in units {
            u16b(&mut data, u);
        }
        u16b(&mut data, 0);
    }
    while data.len() % 4 != 0 {
        data.push(0);
    }
    let header_size = 28u32;
    let strings_start = header_size + 4 * strings.len() as u32;
    let size = strings_start + data.len() as u32;
    let mut out = Vec::new();
    u16b(&mut out, 0x0001);
    u16b(&mut out, header_size as u16);
    u32b(&mut out, size);
    u32b(&mut out, strings.len() as u32);
    u32b(&mut out, 0);
    u32b(&mut out, 0); // UTF-16
    u32b(&mut out, strings_start);
    u32b(&mut out, 0);
    for o in offsets {
        u32b(&mut out, o);
    }
    out.extend_from_slice(&data);
    out
}

fn push_len8(out: &mut Vec<u8>, n: usize) {
    if n >= 0x80 {
        out.push(0x80 | ((n >> 8) as u8));
        out.push((n & 0xff) as u8);
    } else {
        out.push(n as u8);
    }
}

fn utf8_pool(strings: &[String]) -> Vec<u8> {
    let mut data = Vec::new();
    let mut offsets = Vec::new();
    for s in strings {
        offsets.push(data.len() as u32);
        push_len8(&mut data, s.encode_utf16().count());
        push_len8(&mut data, s.len());
        data.extend_from_slice(s.as_bytes());
        data.push(0);
    }
    while data.len() % 4 != 0 {
        data.push(0);
    }
    let header_size = 28u32;
    let strings_start = header_size + 4 * strings.len() as u32;
    let size = strings_start + data.len() as u32;
    let mut out = Vec::new();
    u16b(&mut out, 0x0001);
    u16b(&mut out, header_size as u16);
    u32b(&mut out, size);
    u32b(&mut out, strings.len() as u32);
    u32b(&mut out, 0);
    u32b(&mut out, 0x100); // UTF-8
    u32b(&mut out, strings_start);
    u32b(&mut out, 0);
    for o in offsets {
        u32b(&mut out, o);
    }
    out.extend_from_slice(&data);
    out
}

fn start_elem(name_idx: u32, attrs: &[(u32, u8, u32)]) -> Vec<u8> {
    let mut c = Vec::new();
    u16b(&mut c, 0x0102);
    u16b(&mut c, 16);
    u32b(&mut c, (36 + 20 * attrs.len()) as u32);
    u32b(&mut c, 0);
    u32b(&mut c, 0xffff_ffff);
    u32b(&mut c, 0xffff_ffff);
    u32b(&mut c, name_idx);
    u16b(&mut c, 20);
    u16b(&mut c, 20);
    u16b(&mut c, attrs.len() as u16);
    u16b(&mut c, 0);
    u16b(&mut c, 0);
    u16b(&mut c, 0);
    for &(aname, dtype, data) in attrs {
        u32b(&mut c, 0xffff_ffff);
        u32b(&mut c, aname);
        u32b(&mut c, 0xffff_ffff);
        u16b(&mut c, 8);
        c.push(0);
        c.push(dtype);
        u32b(&mut c, data);
    }
    c
}

fn end_elem(name_idx: u32) -> Vec<u8> {
    let mut c = Vec::new();
    u16b(&mut c, 0x0103);
    u16b(&mut c, 16);
    u32b(&mut c, 24);
    u32b(&mut c, 0);
    u32b(&mut c, 0xffff_ffff);
    u32b(&mut c, 0xffff_ffff);
    u32b(&mut c, name_idx);
    c
}

fn document(pool: Vec<u8>, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    u16b(&mut out, 0x0003);
    u16b(&mut out, 8);
    u32b(&mut out, (8 + pool.len() + body.len()) as u32);
    out.extend_from_slice(&pool);
    out.extend_from_slice(body);
    out
}

fn valid_manifest() -> Vec<u8> {
    let strings = [
        "manifest",
        "package",
        "com.example.robust",
        "activity",
        "name",
        ".MainActivity",
        "intent-filter",
        "action",
        "android.intent.action.MAIN",
        "category",
        "android.intent.category.LAUNCHER",
    ];
    let idx = |s: &str| strings.iter().position(|x| *x == s).unwrap() as u32;
    let mut body = Vec::new();
    body.extend(start_elem(
        idx("manifest"),
        &[(idx("package"), 0x03, idx("com.example.robust"))],
    ));
    body.extend(start_elem(
        idx("activity"),
        &[(idx("name"), 0x03, idx(".MainActivity"))],
    ));
    body.extend(start_elem(idx("intent-filter"), &[]));
    body.extend(start_elem(
        idx("action"),
        &[(idx("name"), 0x03, idx("android.intent.action.MAIN"))],
    ));
    body.extend(end_elem(idx("action")));
    body.extend(start_elem(
        idx("category"),
        &[(idx("name"), 0x03, idx("android.intent.category.LAUNCHER"))],
    ));
    body.extend(end_elem(idx("category")));
    body.extend(end_elem(idx("intent-filter")));
    body.extend(end_elem(idx("activity")));
    body.extend(end_elem(idx("manifest")));
    document(utf16_pool(&strings), &body)
}

#[test]
fn bad_axml_fixtures_return_err_without_panicking() {
    let cases = [
        ("bad_axml_utf8_oob_offset.apk", "string pool string truncated"),
        ("bad_axml_utf8_oversize_len.apk", "string pool string truncated"),
        ("bad_axml_utf8_split_len.apk", "string pool string truncated"),
        ("bad_axml_utf8_invalid.apk", "string pool invalid utf8"),
        ("bad_axml_utf16_unpaired.apk", "string pool invalid utf16"),
        ("bad_axml_utf16_oversize_len.apk", "string pool string truncated"),
        ("bad_axml_pool_count_huge.apk", "string pool offsets out of range"),
        (
            "bad_axml_pool_strings_start_oob.apk",
            "string pool strings_start out of range",
        ),
        (
            "bad_axml_pool_bad_hsize.apk",
            "string pool header size out of range",
        ),
        ("bad_axml_pool_string_at_end.apk", "string pool string truncated"),
        ("bad_axml_manifest_truncated.apk", "manifest truncated"),
        ("bad_axml_header_total_zero.apk", "manifest header truncated"),
        (
            "bad_axml_chunk_size_zero.apk",
            "manifest chunk header size out of range",
        ),
        ("bad_axml_chunk_out_of_range.apk", "manifest chunk out of range"),
        ("bad_axml_end_elem_truncated.apk", "end element truncated"),
        ("bad_axml_start_elem_truncated.apk", "start element truncated"),
        ("bad_axml_attr_size_zero.apk", "attribute truncated"),
        ("bad_axml_attr_truncated.apk", "attribute truncated"),
        ("bad_axml_attr_count_huge.apk", "attribute truncated"),
    ];
    for (name, needle) in cases {
        let bytes = manifest_bytes(name);
        let err = match parse_manifest(&bytes) {
            Ok(_) => panic!("{name}: expected parse_manifest to fail"),
            Err(e) => e,
        };
        assert!(
            err.contains(needle),
            "{name}: expected error containing {needle:?}, got {err:?}"
        );
        let load_err = match Apk::load(&fixture(name)) {
            Ok(_) => panic!("{name}: expected Apk::load to fail"),
            Err(e) => e,
        };
        assert!(
            load_err.contains(needle),
            "{name}: Apk::load expected {needle:?}, got {load_err:?}"
        );
    }
}

#[test]
fn out_of_range_string_index_does_not_panic() {
    let bytes = manifest_bytes("bad_axml_end_elem_name_oob.apk");
    assert!(parse_manifest(&bytes).is_ok());
    assert!(Apk::load(&fixture("bad_axml_end_elem_name_oob.apk")).is_ok());
}

#[test]
fn every_truncated_prefix_is_rejected() {
    let good = valid_manifest();
    let parsed = parse_manifest(&good).unwrap();
    assert_eq!(parsed.package, "com.example.robust");
    assert_eq!(
        parsed.main_activity.as_deref(),
        Some("com.example.robust.MainActivity")
    );
    assert_eq!(parsed.components.len(), 1);

    for cut in 0..good.len() {
        assert!(
            parse_manifest(&good[..cut]).is_err(),
            "prefix of {cut} bytes was accepted"
        );
    }
    assert!(parse_manifest(&good).is_ok());
}

#[test]
fn arbitrary_byte_corruption_never_panics() {
    let good = valid_manifest();
    for i in 0..good.len() {
        for fill in [0x00u8, 0x01, 0x7f, 0x80, 0xff] {
            let mut bad = good.clone();
            bad[i] = fill;
            let _ = parse_manifest(&bad);
        }
    }
    for i in (0..good.len().saturating_sub(3)).step_by(4) {
        for word in [0u32, 1, 0x7fff_ffff, 0x8000_0000, 0xffff_ffff] {
            let mut bad = good.clone();
            bad[i..i + 4].copy_from_slice(&word.to_le_bytes());
            let _ = parse_manifest(&bad);
        }
    }
}

#[test]
fn valid_utf8_pool_manifest_still_parses() {
    let long_label = "L".repeat(200);
    let strings: Vec<String> = vec![
        "manifest".into(),
        "package".into(),
        "com.example.utf8".into(),
        "application".into(),
        "label".into(),
        long_label.clone(),
    ];
    let idx = |s: &str| strings.iter().position(|x| x == s).unwrap() as u32;
    let mut body = Vec::new();
    body.extend(start_elem(
        idx("manifest"),
        &[(idx("package"), 0x03, idx("com.example.utf8"))],
    ));
    body.extend(start_elem(
        idx("application"),
        &[(idx("label"), 0x03, idx(&long_label))],
    ));
    body.extend(end_elem(idx("application")));
    body.extend(end_elem(idx("manifest")));
    let bytes = document(utf8_pool(&strings), &body);
    let parsed = parse_manifest(&bytes).unwrap();
    assert_eq!(parsed.package, "com.example.utf8");
    assert_eq!(parsed.application_label.as_deref(), Some(long_label.as_str()));
}

#[test]
fn header_and_chunk_edge_cases() {
    assert!(parse_manifest(b"").is_err());
    assert!(parse_manifest(&[0x03, 0x00, 0x08, 0x00]).is_err());
    assert!(parse_manifest(b"<manifest/>").is_err());

    let mut zero_total = Vec::new();
    u16b(&mut zero_total, 0x0003);
    u16b(&mut zero_total, 8);
    u32b(&mut zero_total, 0);
    assert!(parse_manifest(&zero_total).is_err());

    let mut empty_doc = Vec::new();
    u16b(&mut empty_doc, 0x0003);
    u16b(&mut empty_doc, 8);
    u32b(&mut empty_doc, 8);
    assert!(parse_manifest(&empty_doc).is_ok());

    let mut trailing = Vec::new();
    u16b(&mut trailing, 0x0003);
    u16b(&mut trailing, 8);
    u32b(&mut trailing, 9);
    trailing.push(0);
    assert!(parse_manifest(&trailing).is_err());

    let mut oversized = Vec::new();
    u16b(&mut oversized, 0x0003);
    u16b(&mut oversized, 8);
    u32b(&mut oversized, 0xffff_ffff);
    assert!(parse_manifest(&oversized).is_err());
}
