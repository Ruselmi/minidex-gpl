// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::dex::{Dex, EncodedValue};

const NO_INDEX: u32 = 0xffff_ffff;
const HIGH_STRING_IDX: u32 = 0x8000;

fn push_u32(d: &mut Vec<u8>, v: u32) {
    d.extend_from_slice(&v.to_le_bytes());
}

fn push_uleb(d: &mut Vec<u8>, mut v: u32) {
    loop {
        let mut b = (v & 0x7f) as u8;
        v >>= 7;
        if v != 0 {
            b |= 0x80;
        }
        d.push(b);
        if v == 0 {
            break;
        }
    }
}

fn push_string_data(d: &mut Vec<u8>, s: &str) -> u32 {
    let off = d.len() as u32;
    let utf16_len = s.encode_utf16().count() as u32;
    push_uleb(d, utf16_len);
    d.extend_from_slice(s.as_bytes());
    d.push(0);
    off
}

fn align4(d: &mut Vec<u8>) {
    while d.len() % 4 != 0 {
        d.push(0);
    }
}

/// Builds a minimal v35 DEX with a single class whose static values exercise
/// encoded string/type indices, signed numeric literals, and index-only kinds.
fn build_dex() -> Vec<u8> {
    let mut d = vec![0u8; 0x70];
    d[0..8].copy_from_slice(b"dex\n035\0");

    let mut string_offsets = Vec::with_capacity(HIGH_STRING_IDX as usize + 1);
    let descriptor_off = push_string_data(&mut d, "LSynthetic;");
    let target_off = push_string_data(&mut d, "TARGET_HIGH_STRING");
    let high_off = push_string_data(&mut d, "HIGH_2BYTE_STRING");
    let filler_off = push_string_data(&mut d, "FILLER");
    for idx in 0..=HIGH_STRING_IDX {
        let off = match idx {
            0 => descriptor_off,
            128 => target_off,
            HIGH_STRING_IDX => high_off,
            _ => filler_off,
        };
        string_offsets.push(off);
    }

    align4(&mut d);
    let string_ids_off = d.len() as u32;
    for off in &string_offsets {
        push_u32(&mut d, *off);
    }

    align4(&mut d);
    let type_ids_off = d.len() as u32;
    let type_ids_size = 129u32;
    for idx in 0..type_ids_size {
        let s = if idx == 128 { 128 } else { 0 };
        push_u32(&mut d, s);
    }

    align4(&mut d);
    let class_defs_off = d.len() as u32;
    let class_def_off = d.len();
    d.resize(d.len() + 32, 0);
    d[class_def_off..class_def_off + 4].copy_from_slice(&0u32.to_le_bytes());
    d[class_def_off + 8..class_def_off + 12].copy_from_slice(&NO_INDEX.to_le_bytes());
    d[class_def_off + 16..class_def_off + 20].copy_from_slice(&NO_INDEX.to_le_bytes());

    let static_values_off = d.len() as u32;
    let mut values = Vec::new();
    push_uleb(&mut values, 10);
    // VALUE_STRING (0x17): index 128 in one byte; old signed reader made it -128.
    values.extend_from_slice(&[0x17, 0x80]);
    // VALUE_STRING (0x17): index 0x8000 as two bytes with the sign bit set.
    values.extend_from_slice(&[0x37, 0x00, 0x80]);
    // VALUE_TYPE (0x18): type index 128 in one byte.
    values.extend_from_slice(&[0x18, 0x80]);
    // VALUE_INT (0x04): -1 (signed literal must stay signed).
    values.extend_from_slice(&[0x04, 0xff]);
    // VALUE_LONG (0x06): -2.
    values.extend_from_slice(&[0x06, 0xfe]);
    // VALUE_BYTE (0x00): -128.
    values.extend_from_slice(&[0x00, 0x80]);
    // VALUE_SHORT (0x02): -32768 in two bytes (arg = 1).
    values.extend_from_slice(&[0x22, 0x00, 0x80]);
    // VALUE_CHAR (0x03): 0xff must stay unsigned.
    values.extend_from_slice(&[0x03, 0xff]);
    // VALUE_FIELD (0x19): field index 200 in one byte; ignored, but the
    // following boolean must still parse at the right byte.
    values.extend_from_slice(&[0x19, 0xc8]);
    // VALUE_BOOLEAN (0x1f): true.
    values.extend_from_slice(&[0x1f, 0x01]);
    d.extend_from_slice(&values);
    d[class_def_off + 28..class_def_off + 32]
        .copy_from_slice(&static_values_off.to_le_bytes());

    let file_size = d.len() as u32;
    d[0x20..0x24].copy_from_slice(&file_size.to_le_bytes());
    d[0x24..0x28].copy_from_slice(&0x70u32.to_le_bytes());
    d[0x28..0x2c].copy_from_slice(&0x12345678u32.to_le_bytes());
    d[0x38..0x3c].copy_from_slice(&(string_offsets.len() as u32).to_le_bytes());
    d[0x3c..0x40].copy_from_slice(&string_ids_off.to_le_bytes());
    d[0x40..0x44].copy_from_slice(&type_ids_size.to_le_bytes());
    d[0x44..0x48].copy_from_slice(&type_ids_off.to_le_bytes());
    d[0x60..0x64].copy_from_slice(&1u32.to_le_bytes());
    d[0x64..0x68].copy_from_slice(&class_defs_off.to_le_bytes());
    d
}

#[test]
fn static_values_read_high_indices_unsigned() {
    let bytes = build_dex();
    let dexes = Dex::parse_container(&bytes).unwrap();
    assert_eq!(dexes.len(), 1);
    let dex = &dexes[0];
    let class = dex.find_class("LSynthetic;").expect("synthetic class missing");
    let vals = dex.static_values(&class);
    assert_eq!(vals.len(), 10);

    match &vals[0] {
        EncodedValue::String(s) => assert_eq!(s, "TARGET_HIGH_STRING"),
        other => panic!("value 0 was {other:?}"),
    }
    match &vals[1] {
        EncodedValue::String(s) => assert_eq!(s, "HIGH_2BYTE_STRING"),
        other => panic!("value 1 was {other:?}"),
    }
    match &vals[2] {
        EncodedValue::Type(t) => assert_eq!(t, "TARGET_HIGH_STRING"),
        other => panic!("value 2 was {other:?}"),
    }
    assert!(matches!(vals[3], EncodedValue::Int(-1)), "value 3 was {:?}", vals[3]);
    assert!(matches!(vals[4], EncodedValue::Long(-2)), "value 4 was {:?}", vals[4]);
    assert!(matches!(vals[5], EncodedValue::Byte(-128)), "value 5 was {:?}", vals[5]);
    assert!(matches!(vals[6], EncodedValue::Short(-32768)), "value 6 was {:?}", vals[6]);
    assert!(matches!(vals[7], EncodedValue::Char(0xff)), "value 7 was {:?}", vals[7]);
    assert!(matches!(vals[8], EncodedValue::Other), "value 8 was {:?}", vals[8]);
    assert!(matches!(vals[9], EncodedValue::Boolean(true)), "value 9 was {:?}", vals[9]);
}

#[test]
fn string_table_lookup_above_127() {
    let bytes = build_dex();
    let dexes = Dex::parse_container(&bytes).unwrap();
    let dex = &dexes[0];
    assert_eq!(dex.string(128), "TARGET_HIGH_STRING");
    assert_eq!(dex.string(HIGH_STRING_IDX), "HIGH_2BYTE_STRING");
}
