// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests for the clean-room Parcel binary codec (`binder_parcel`).
use minidex_runtime::binder_parcel::{
    begin_service_call, parse_service_call, ParcelError, ParcelReader, ParcelWriter,
    ParcelableHeader, ServiceCallHeader, ALIGNMENT, DEFAULT_STRICT_MODE_POLICY,
};

fn eof(offset: usize, needed: usize, available: usize) -> ParcelError {
    ParcelError::UnexpectedEof {
        offset,
        needed,
        available,
    }
}

#[test]
fn primitive_encodings_are_little_endian() {
    let mut w = ParcelWriter::new();
    w.write_int(0x0102_0304);
    assert_eq!(w.as_bytes(), &[0x04, 0x03, 0x02, 0x01]);

    w.clear();
    w.write_uint(0xDEAD_BEEF);
    assert_eq!(w.as_bytes(), &[0xEF, 0xBE, 0xAD, 0xDE]);

    w.clear();
    w.write_long(0x0102_0304_0506_0708);
    assert_eq!(
        w.as_bytes(),
        &[0x08, 0x07, 0x06, 0x05, 0x04, 0x03, 0x02, 0x01]
    );

    w.clear();
    w.write_float(1.5);
    assert_eq!(w.as_bytes(), &[0x00, 0x00, 0xC0, 0x3F]);

    w.clear();
    w.write_double(1.5);
    assert_eq!(
        w.as_bytes(),
        &[0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xF8, 0x3F]
    );

    w.clear();
    w.write_bool(true);
    w.write_bool(false);
    assert_eq!(w.as_bytes(), &[1, 0, 0, 0, 0, 0, 0, 0]);

    w.clear();
    w.write_byte(-2);
    assert_eq!(w.as_bytes(), &[0xFE, 0xFF, 0xFF, 0xFF]);
}

#[test]
fn primitive_roundtrip() {
    let mut w = ParcelWriter::new();
    w.write_int(i32::MIN);
    w.write_int(0);
    w.write_int(0x7FFF_FFFF);
    w.write_uint(u32::MAX);
    w.write_long(i64::MIN);
    w.write_long(0x0123_4567_89AB_CDEF);
    w.write_bool(true);
    w.write_bool(false);
    w.write_byte(-128);
    w.write_byte(127);
    w.write_float(f32::MIN_POSITIVE);
    w.write_float(-42.25);
    w.write_double(f64::MAX);
    w.write_double(-0.125);
    assert_eq!(w.position() % ALIGNMENT, 0);

    let bytes = w.into_bytes();
    let mut r = ParcelReader::new(&bytes);
    assert_eq!(r.read_int().unwrap(), i32::MIN);
    assert_eq!(r.read_int().unwrap(), 0);
    assert_eq!(r.read_int().unwrap(), 0x7FFF_FFFF);
    assert_eq!(r.read_uint().unwrap(), u32::MAX);
    assert_eq!(r.read_long().unwrap(), i64::MIN);
    assert_eq!(r.read_long().unwrap(), 0x0123_4567_89AB_CDEF);
    assert!(r.read_bool().unwrap());
    assert!(!r.read_bool().unwrap());
    assert_eq!(r.read_byte().unwrap(), -128);
    assert_eq!(r.read_byte().unwrap(), 127);
    assert_eq!(r.read_float().unwrap().to_bits(), f32::MIN_POSITIVE.to_bits());
    assert_eq!(r.read_float().unwrap().to_bits(), (-42.25f32).to_bits());
    assert_eq!(r.read_double().unwrap().to_bits(), f64::MAX.to_bits());
    assert_eq!(r.read_double().unwrap().to_bits(), (-0.125f64).to_bits());
    assert_eq!(r.remaining(), 0);
    assert!(r.is_empty());
}

#[test]
fn string16_layout_roundtrip_and_alignment() {
    let mut w = ParcelWriter::new();
    w.write_string16("ab");
    assert_eq!(
        w.as_bytes(),
        &[0x02, 0, 0, 0, b'a', 0, b'b', 0, 0, 0, 0, 0]
    );
    assert_eq!(w.len(), 12);

    w.clear();
    w.write_string16("");
    assert_eq!(w.as_bytes(), &[0, 0, 0, 0, 0, 0, 0, 0]);

    w.clear();
    w.write_string16("héllo 😀");
    w.write_int(77);
    assert_eq!(w.len() % 4, 0);
    let bytes = w.into_bytes();
    let mut r = ParcelReader::new(&bytes);
    assert_eq!(r.read_string16().unwrap().as_deref(), Some("héllo 😀"));
    assert_eq!(r.read_int().unwrap(), 77);
    assert_eq!(r.remaining(), 0);
}

#[test]
fn string16_null_and_empty() {
    let mut w = ParcelWriter::new();
    w.write_opt_string16(None);
    w.write_opt_string16(Some(""));
    w.write_null_string16();
    let bytes = w.into_bytes();
    assert_eq!(bytes[0..4], [0xFF, 0xFF, 0xFF, 0xFF]);
    let mut r = ParcelReader::new(&bytes);
    assert_eq!(r.read_string16().unwrap(), None);
    assert_eq!(r.read_string16().unwrap().as_deref(), Some(""));
    assert_eq!(r.read_string16().unwrap(), None);
    assert_eq!(r.remaining(), 0);

    let mut r = ParcelReader::new(&bytes);
    assert_eq!(
        r.read_required_string16(),
        Err(ParcelError::UnexpectedNull("string16"))
    );
}

#[test]
fn string8_layout_roundtrip_and_unicode() {
    let mut w = ParcelWriter::new();
    w.write_string8("hi");
    assert_eq!(w.as_bytes(), &[0x02, 0, 0, 0, b'h', b'i', 0, 0]);

    w.write_string8("hé");
    w.write_opt_string8(None);
    w.write_int(-9);
    let bytes = w.into_bytes();
    let mut r = ParcelReader::new(&bytes);
    assert_eq!(r.read_string8().unwrap().as_deref(), Some("hi"));
    assert_eq!(r.read_string8().unwrap().as_deref(), Some("hé"));
    assert_eq!(r.read_string8().unwrap(), None);
    assert_eq!(r.read_int().unwrap(), -9);
    assert_eq!(r.remaining(), 0);

    let null_only = {
        let mut w = ParcelWriter::new();
        w.write_null_string8();
        w.into_bytes()
    };
    let mut r = ParcelReader::new(&null_only);
    assert_eq!(
        r.read_required_string8(),
        Err(ParcelError::UnexpectedNull("string8"))
    );
}

#[test]
fn byte_array_padding_and_roundtrip() {
    let mut w = ParcelWriter::new();
    w.write_byte_array(&[1, 2, 3]);
    assert_eq!(w.as_bytes(), &[3, 0, 0, 0, 1, 2, 3, 0]);

    w.write_byte_array(&[]);
    w.write_opt_byte_array(None);
    w.write_byte_array(&[0xAA, 0xBB, 0xCC, 0xDD, 0xEE]);
    w.write_int(0x1234);
    assert_eq!(w.position() % 4, 0);

    let bytes = w.into_bytes();
    let mut r = ParcelReader::new(&bytes);
    assert_eq!(r.read_byte_array().unwrap(), Some(vec![1, 2, 3]));
    assert_eq!(r.read_byte_array().unwrap(), Some(Vec::new()));
    assert_eq!(r.read_byte_array().unwrap(), None);
    assert_eq!(
        r.read_byte_array().unwrap(),
        Some(vec![0xAA, 0xBB, 0xCC, 0xDD, 0xEE])
    );
    assert_eq!(r.read_int().unwrap(), 0x1234);
    assert_eq!(r.remaining(), 0);
}

#[test]
fn int_array_roundtrip() {
    let mut w = ParcelWriter::new();
    w.write_int_array(&[1, -1, i32::MAX, i32::MIN]);
    w.write_int_array(&[]);
    w.write_opt_int_array(None);
    let bytes = w.into_bytes();

    let mut r = ParcelReader::new(&bytes);
    assert_eq!(
        r.read_int_array().unwrap(),
        Some(vec![1, -1, i32::MAX, i32::MIN])
    );
    assert_eq!(r.read_int_array().unwrap(), Some(Vec::new()));
    assert_eq!(r.read_int_array().unwrap(), None);
    assert_eq!(r.remaining(), 0);
}

#[test]
fn interface_token_layout_and_enforcement() {
    let mut w = ParcelWriter::new();
    w.write_interface_token("a.b");
    let bytes = w.into_bytes();
    assert_eq!(
        bytes,
        vec![
            0x00, 0x00, 0x00, 0x00, // strict-mode policy 0
            0x03, 0x00, 0x00, 0x00, // string16 length 3
            b'a', 0, b'.', 0, b'b', 0, 0, 0, // descriptor + NUL
        ]
    );

    let mut r = ParcelReader::new(&bytes);
    let token = r.read_interface_token().unwrap();
    assert_eq!(token.descriptor, "a.b");
    assert_eq!(token.strict_mode_policy, DEFAULT_STRICT_MODE_POLICY);
    assert_eq!(r.remaining(), 0);

    let mut r = ParcelReader::new(&bytes);
    assert_eq!(r.enforce_interface("a.b").unwrap().descriptor, "a.b");

    let mut r = ParcelReader::new(&bytes);
    assert_eq!(
        r.enforce_interface("x.y"),
        Err(ParcelError::InterfaceMismatch {
            expected: "x.y".to_string(),
            actual: Some("a.b".to_string()),
        })
    );

    let mut w = ParcelWriter::new();
    w.write_interface_token_with_policy("x.y", 0x20);
    let bytes = w.into_bytes();
    let mut r = ParcelReader::new(&bytes);
    let token = r.read_interface_token().unwrap();
    assert_eq!(token.descriptor, "x.y");
    assert_eq!(token.strict_mode_policy, 0x20);

    // A null descriptor at the token position is rejected.
    let mut w = ParcelWriter::new();
    w.write_int(0);
    w.write_null_string16();
    let bytes = w.into_bytes();
    let mut r = ParcelReader::new(&bytes);
    assert_eq!(
        r.read_interface_token(),
        Err(ParcelError::MissingInterfaceToken)
    );
    let mut r = ParcelReader::new(&bytes);
    assert_eq!(
        r.enforce_interface("x.y"),
        Err(ParcelError::InterfaceMismatch {
            expected: "x.y".to_string(),
            actual: None,
        })
    );
}

#[test]
fn service_call_pattern_roundtrip() {
    let mut call = begin_service_call("android.content.pm.IPackageManager", 0x0000_0005);
    call.write_string16("com.example.app");
    call.write_int(0x64);
    call.write_byte_array(&[9, 8, 7]);
    call.write_bool(true);
    let bytes = call.into_bytes();

    let (header, mut r) = parse_service_call(&bytes).unwrap();
    assert_eq!(
        header,
        ServiceCallHeader {
            interface: "android.content.pm.IPackageManager".to_string(),
            strict_mode_policy: DEFAULT_STRICT_MODE_POLICY,
            code: 0x0000_0005,
        }
    );
    assert_eq!(r.read_string16().unwrap().as_deref(), Some("com.example.app"));
    assert_eq!(r.read_int().unwrap(), 0x64);
    assert_eq!(r.read_byte_array().unwrap(), Some(vec![9, 8, 7]));
    assert!(r.read_bool().unwrap());
    assert_eq!(r.remaining(), 0);

    // enforce_call accepts the expected descriptor + code...
    let mut r = ParcelReader::new(&bytes);
    let header = r
        .enforce_call("android.content.pm.IPackageManager", 0x0000_0005)
        .unwrap();
    assert_eq!(header.code, 5);

    // ...and rejects a wrong code or descriptor before arguments are read.
    let mut r = ParcelReader::new(&bytes);
    assert_eq!(
        r.enforce_call("android.content.pm.IPackageManager", 6),
        Err(ParcelError::CodeMismatch {
            expected: 6,
            actual: 5,
        })
    );

    let mut r = ParcelReader::new(&bytes);
    assert_eq!(
        r.enforce_call("android.os.IServiceManager", 5),
        Err(ParcelError::InterfaceMismatch {
            expected: "android.os.IServiceManager".to_string(),
            actual: Some("android.content.pm.IPackageManager".to_string()),
        })
    );

    // A call with a custom policy still parses.
    let mut w = ParcelWriter::new();
    w.write_interface_token_with_policy("android.os.IPowerManager", 0x100);
    w.write_uint(12);
    let bytes = w.into_bytes();
    let (header, r) = parse_service_call(&bytes).unwrap();
    assert_eq!(header.strict_mode_policy, 0x100);
    assert_eq!(header.interface, "android.os.IPowerManager");
    assert_eq!(header.code, 12);
    assert_eq!(r.remaining(), 0);
}

#[test]
fn interface_token_length_is_utf16_units() {
    let mut w = ParcelWriter::new();
    w.write_interface_token("hé😀");
    let bytes = w.into_bytes();
    // "hé😀" is 4 UTF-16 code units ('h', 'é', surrogate pair).
    assert_eq!(&bytes[4..8], &[4, 0, 0, 0]);
    let mut r = ParcelReader::new(&bytes);
    assert_eq!(r.read_interface_token().unwrap().descriptor, "hé😀");
}

#[test]
fn parcelable_header_and_presence_roundtrip() {
    let mut w = ParcelWriter::new();
    w.write_presence(true);
    w.write_parcelable_header("com.example.Item", 0x3);
    w.write_byte_array(&[1, 2, 3, 4]);
    w.write_presence(false);
    w.write_null_parcelable_header();
    w.write_null();
    let bytes = w.into_bytes();

    let mut r = ParcelReader::new(&bytes);
    assert!(r.read_presence().unwrap());
    assert_eq!(
        r.read_parcelable_header().unwrap(),
        Some(ParcelableHeader {
            class_name: "com.example.Item".to_string(),
            flags: 0x3,
        })
    );
    assert_eq!(r.read_byte_array().unwrap(), Some(vec![1, 2, 3, 4]));
    assert!(!r.read_presence().unwrap());
    assert_eq!(r.read_parcelable_header().unwrap(), None);
    assert_eq!(r.read_null(), Ok(()));
    assert_eq!(r.remaining(), 0);

    // Exact layout of write_parcelable_header: string16 class name + flags.
    let mut w = ParcelWriter::new();
    w.write_parcelable_header("a.b", 7);
    assert_eq!(
        w.as_bytes(),
        &[3, 0, 0, 0, b'a', 0, b'.', 0, b'b', 0, 0, 0, 7, 0, 0, 0]
    );
}

#[test]
fn malformed_primitive_reads_report_bounds() {
    let mut r = ParcelReader::new(&[]);
    assert_eq!(r.read_int(), Err(eof(0, 4, 0)));

    let data = [0u8; 7];
    let mut r = ParcelReader::new(&data);
    assert_eq!(r.read_long(), Err(eof(0, 8, 7)));

    let data = [0u8; 5];
    let mut r = ParcelReader::new(&data);
    assert_eq!(r.read_int(), Ok(0));
    assert_eq!(r.read_int(), Err(eof(4, 4, 1)));

    let mut r = ParcelReader::new(&[0u8; 4]);
    assert_eq!(r.read_double(), Err(eof(0, 8, 4)));
}

#[test]
fn malformed_boolean_and_markers() {
    let mut r = ParcelReader::new(&[2, 0, 0, 0]);
    assert_eq!(r.read_bool(), Err(ParcelError::InvalidBoolean(2)));

    let mut r = ParcelReader::new(&[3, 0, 0, 0]);
    assert_eq!(r.read_presence(), Err(ParcelError::InvalidPresence(3)));

    let mut r = ParcelReader::new(&[4, 0, 0, 0]);
    assert_eq!(r.read_null(), Err(ParcelError::ExpectedNull(4)));
}

#[test]
fn malformed_string_reads_report_lengths_and_bounds() {
    // Length -2 is neither null nor valid.
    let data = (-2i32).to_le_bytes();
    let mut r = ParcelReader::new(&data);
    assert_eq!(
        r.read_string16(),
        Err(ParcelError::InvalidLength {
            kind: "string16",
            length: -2,
        })
    );
    let mut r = ParcelReader::new(&data);
    assert_eq!(
        r.read_string8(),
        Err(ParcelError::InvalidLength {
            kind: "string8",
            length: -2,
        })
    );
    let mut r = ParcelReader::new(&data);
    assert_eq!(
        r.read_byte_array(),
        Err(ParcelError::InvalidLength {
            kind: "byte array",
            length: -2,
        })
    );
    let mut r = ParcelReader::new(&data);
    assert_eq!(
        r.read_int_array(),
        Err(ParcelError::InvalidLength {
            kind: "int array",
            length: -2,
        })
    );

    // Claims 10 UTF-16 units but only 2 data bytes follow: 22 bytes padded to
    // 24 needed after the 4-byte length.
    let data = [10, 0, 0, 0, 0x61, 0];
    let mut r = ParcelReader::new(&data);
    assert_eq!(r.read_string16(), Err(eof(4, 24, 2)));

    // String8 claims 5 bytes, has 2.
    let data = [5, 0, 0, 0, b'a', b'b'];
    let mut r = ParcelReader::new(&data);
    assert_eq!(r.read_string8(), Err(eof(4, 8, 2)));

    // Byte array claims 250 bytes.
    let mut data = 250i32.to_le_bytes().to_vec();
    data.extend_from_slice(&[1, 2, 3]);
    let mut r = ParcelReader::new(&data);
    assert_eq!(r.read_byte_array(), Err(eof(4, 252, 3)));

    // Int array claims 1_000_000_000 entries with no payload.
    let data = 1_000_000_000i32.to_le_bytes();
    let mut r = ParcelReader::new(&data);
    assert_eq!(r.read_int_array(), Err(eof(4, 4_000_000_000, 0)));

    // Int array claims 2 entries, only one is present.
    let mut data = 2i32.to_le_bytes().to_vec();
    data.extend_from_slice(&7i32.to_le_bytes());
    let mut r = ParcelReader::new(&data);
    assert_eq!(r.read_int_array(), Err(eof(4, 8, 4)));

    // Truncated ByteArray data is not consumed past the end: a failed read
    // leaves the cursor where it was.
    let data = [5, 0, 0, 0, 1, 2];
    let mut r = ParcelReader::new(&data);
    assert!(r.read_byte_array().is_err());
    assert_eq!(r.position(), 4);
    assert_eq!(r.remaining(), 2);
}

#[test]
fn malformed_string_payloads_are_rejected() {
    // String8 with invalid UTF-8 byte 0xFF.
    let data = [1, 0, 0, 0, 0xFF, 0, 0, 0];
    let mut r = ParcelReader::new(&data);
    assert_eq!(r.read_string8(), Err(ParcelError::InvalidString8));

    // String16 with an unpaired high surrogate 0xD800.
    let data = [1, 0, 0, 0, 0x00, 0xD8, 0, 0, 0, 0];
    let mut r = ParcelReader::new(&data);
    assert_eq!(r.read_string16(), Err(ParcelError::InvalidString16));
}

#[test]
fn malformed_interface_token_and_call_header() {
    // Token with policy but no descriptor string.
    let data = [0u8; 4];
    let mut r = ParcelReader::new(&data);
    assert_eq!(r.read_interface_token(), Err(eof(4, 4, 0)));

    // Token with a length prefix that is truncated.
    let data = [0, 0, 0, 0, 1, 0, 0, 0];
    let mut r = ParcelReader::new(&data);
    assert_eq!(r.read_interface_token(), Err(eof(8, 4, 0)));

    // Full token but no transaction code word.
    let mut w = ParcelWriter::new();
    w.write_interface_token("a.b");
    let bytes = w.into_bytes();
    let mut r = ParcelReader::new(&bytes);
    assert_eq!(r.read_call_header(), Err(eof(16, 4, 0)));

    // Interface mismatch is reported before the missing/odd code.
    let mut r = ParcelReader::new(&bytes);
    assert_eq!(
        r.enforce_call("z.z", 1),
        Err(ParcelError::InterfaceMismatch {
            expected: "z.z".to_string(),
            actual: Some("a.b".to_string()),
        })
    );

    // Enforce on an empty buffer reports the bounds error naturally.
    let mut r = ParcelReader::new(&[]);
    assert_eq!(r.enforce_call("a.b", 1), Err(eof(0, 4, 0)));
}

#[test]
fn error_display_is_descriptive() {
    let text = ParcelError::UnexpectedEof {
        offset: 4,
        needed: 8,
        available: 2,
    }
    .to_string();
    assert!(text.contains("underflow"), "unexpected message: {text}");
    assert!(text.contains("offset 4"));
    assert!(ParcelError::InterfaceMismatch {
        expected: "a".to_string(),
        actual: Some("b".to_string()),
    }
    .to_string()
    .contains("`a`"));
    assert!(ParcelError::CodeMismatch {
        expected: 1,
        actual: 2,
    }
    .to_string()
    .contains("2"));
}

#[test]
fn mixed_sequence_stays_aligned_and_consumes_exactly() {
    let mut w = ParcelWriter::with_capacity(128);
    w.write_int(1);
    w.write_string16("x");
    w.write_byte_array(&[0x11]);
    w.write_string8("y");
    w.write_double(3.5);
    w.write_int_array(&[4, 5, 6]);
    w.write_opt_string16(None);
    w.write_presence(true);
    let written = w.position();
    let bytes = w.into_bytes();
    assert_eq!(bytes.len(), written);
    assert_eq!(bytes.len() % ALIGNMENT, 0);

    let mut r = ParcelReader::from_bytes(&bytes);
    assert_eq!(r.data_size(), bytes.len());
    assert_eq!(r.read_int().unwrap(), 1);
    assert_eq!(r.read_string16().unwrap().as_deref(), Some("x"));
    assert_eq!(r.read_byte_array().unwrap(), Some(vec![0x11]));
    assert_eq!(r.read_string8().unwrap().as_deref(), Some("y"));
    assert_eq!(r.read_double().unwrap(), 3.5);
    assert_eq!(r.read_int_array().unwrap(), Some(vec![4, 5, 6]));
    assert_eq!(r.read_string16().unwrap(), None);
    assert!(r.read_presence().unwrap());
    assert!(r.is_empty());
    assert!(r.read_int().is_err());
}
