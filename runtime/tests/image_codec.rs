// SPDX-License-Identifier: GPL-3.0-or-later
//! Image codec tests: PNG decode/encode roundtrips, baseline JPEG decode,
//! WebP lossless decode, bounds probing, malformed-input handling and the
//! `BitmapFactory` facade.
//!
//! The fixture byte strings at the bottom of this file were produced offline
//! with a reference PNG encoder, a baseline JPEG encoder and `cwebp
//! -lossless`; the expected pixel buffers are the source images those
//! fixtures were generated from. No external tools are needed to run the
//! tests.

use minidex_runtime::image_codec::*;
use std::fs;

fn hex(s: &str) -> Vec<u8> {
    assert!(s.len() % 2 == 0, "hex string must have an even length");
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(s.len() / 2);
    for i in (0..b.len()).step_by(2) {
        let hi = (b[i] as char).to_digit(16).unwrap() as u8;
        let lo = (b[i + 1] as char).to_digit(16).unwrap() as u8;
        out.push((hi << 4) | lo);
    }
    out
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &byte in data {
        crc ^= byte as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 { 0xedb8_8320 ^ (crc >> 1) } else { crc >> 1 };
        }
    }
    !crc
}

fn check_png_exact(bytes_hex: &str, size: (u32, u32), rgba_hex: &str) {
    let bytes = hex(bytes_hex);
    let expected = hex(rgba_hex);
    let img = decode_png(&bytes).expect("PNG should decode");
    assert_eq!((img.width, img.height), size);
    assert_eq!(img.pixels.len(), expected.len());
    assert_eq!(img.pixels, expected);
    assert_eq!(png_bounds(&bytes).unwrap(), size);
    assert_eq!(BitmapFactory::decode_bounds(&bytes).unwrap(), size);
    assert_eq!(detect_format(&bytes), Some(ImageFormat::Png));
    let via_factory = BitmapFactory::decode(&bytes).unwrap();
    assert_eq!(via_factory, img);
}

// ---------------------------------------------------------------------------
// PNG decoding
// ---------------------------------------------------------------------------

#[test]
fn png_decode_rgba8() {
    check_png_exact(PNG_RGBA8_BYTES, PNG_RGBA8_SIZE, PNG_RGBA8_RGBA);
}

#[test]
fn png_decode_rgb8() {
    check_png_exact(PNG_RGB8_BYTES, PNG_RGB8_SIZE, PNG_RGB8_RGBA);
}

#[test]
fn png_decode_gray8() {
    check_png_exact(PNG_GRAY8_BYTES, PNG_GRAY8_SIZE, PNG_GRAY8_RGBA);
}

#[test]
fn png_decode_gray1() {
    check_png_exact(PNG_GRAY1_BYTES, PNG_GRAY1_SIZE, PNG_GRAY1_RGBA);
}

#[test]
fn png_decode_palette_with_trns() {
    check_png_exact(PNG_PALETTE4_BYTES, PNG_PALETTE4_SIZE, PNG_PALETTE4_RGBA);
}

#[test]
fn png_decode_gray_alpha() {
    check_png_exact(PNG_LA8_BYTES, PNG_LA8_SIZE, PNG_LA8_RGBA);
}

#[test]
fn png_decode_rgb16() {
    check_png_exact(PNG_RGB16_BYTES, PNG_RGB16_SIZE, PNG_RGB16_RGBA);
}

#[test]
fn png_decode_interlaced() {
    check_png_exact(PNG_INTERLACED_BYTES, PNG_INTERLACED_SIZE, PNG_INTERLACED_RGBA);
}

#[test]
fn png_decode_filtered_16x16() {
    check_png_exact(PNG_RGB16X16_BYTES, PNG_RGB16X16_SIZE, PNG_RGB16X16_RGBA);
}

#[test]
fn png_decode_plain_and_aliases() {
    // Identical bytes hex should decode identically via every entry point.
    let bytes = hex(PNG_RGBA8_BYTES);
    let a = decode_png(&bytes).unwrap();
    let b = decode_image(&bytes).unwrap();
    let c = BitmapFactory::decode(&bytes).unwrap();
    assert_eq!(a, b);
    assert_eq!(b, c);
    assert_eq!(a.pixel(1, 1), {
        let i = (1 * 4 + 1) * 4;
        [a.pixels[i], a.pixels[i + 1], a.pixels[i + 2], a.pixels[i + 3]]
    });
}

// ---------------------------------------------------------------------------
// PNG encoding
// ---------------------------------------------------------------------------

fn chunk_types(bytes: &[u8]) -> Vec<[u8; 4]> {
    let mut types = Vec::new();
    let mut pos = 8usize;
    while pos + 12 <= bytes.len() {
        let len = u32::from_be_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]])
            as usize;
        let t = [bytes[pos + 4], bytes[pos + 5], bytes[pos + 6], bytes[pos + 7]];
        types.push(t);
        if &t == b"IEND" {
            break;
        }
        pos += 12 + len;
    }
    types
}

#[test]
fn png_encode_roundtrip_pattern() {
    let (w, h) = (5u32, 4u32);
    let mut img = Image::new(w, h).unwrap();
    for y in 0..h {
        for x in 0..w {
            img.set_pixel(
                x,
                y,
                [
                    (x * 53 + y * 7) as u8,
                    (y * 61 + x * 3) as u8,
                    (x * y * 29 + 11) as u8,
                    if (x + y) % 2 == 0 { 255 } else { 40 + (x * 9) as u8 },
                ],
            );
        }
    }
    let encoded = encode_png(&img).unwrap();
    assert_eq!(&encoded[..8], &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
    assert_eq!(
        chunk_types(&encoded),
        vec![*b"IHDR", *b"IDAT", *b"IEND"]
    );
    let decoded = decode_png(&encoded).unwrap();
    assert_eq!(decoded, img);
    assert_eq!(png_bounds(&encoded).unwrap(), (w, h));
}

#[test]
fn png_encode_roundtrip_solid_and_striped() {
    for &(w, h, fill) in &[
        (1u32, 1u32, 0u8),
        (1, 9, 1),
        (13, 1, 2),
        (6, 6, 3),
    ] {
        let mut img = Image::new(w, h).unwrap();
        for y in 0..h {
            for x in 0..w {
                let (r, g, b, a) = match fill {
                    0 => (0, 0, 0, 0),
                    1 => (255, 255, 255, 255),
                    2 => ((x * 20) as u8, 128, (y * 30) as u8, 255),
                    _ => (7, 200, 90, 180),
                };
                img.set_pixel(x, y, [r, g, b, a]);
            }
        }
        let encoded = encode_png(&img).unwrap();
        let decoded = decode_png(&encoded).unwrap();
        assert_eq!(decoded, img, "roundtrip failed for {w}x{h} fill {fill}");
    }
}

#[test]
fn png_encode_rejects_bad_image() {
    let bad = Image { width: 2, height: 2, pixels: vec![0; 3] };
    assert!(matches!(encode_png(&bad), Err(ImageError::Malformed(_))));
    let zero = Image { width: 0, height: 0, pixels: Vec::new() };
    assert!(encode_png(&zero).is_err());
    assert!(Image::new(0, 4).is_err());
    assert!(Image::new(4, 0).is_err());
}

// ---------------------------------------------------------------------------
// PNG malformed input
// ---------------------------------------------------------------------------

fn png_chunk(ctype: &[u8; 4], data: &[u8], crc_ok: bool) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(ctype);
    out.extend_from_slice(data);
    let mut crc = crc32(&out[4..]);
    if !crc_ok {
        crc ^= 0xffff_ffff;
    }
    out.extend_from_slice(&crc.to_be_bytes());
    out
}

fn tiny_png(width: u32, height: u32, color_type: u8, bit_depth: u8, idat: &[u8]) -> Vec<u8> {
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[bit_depth, color_type, 0, 0, 0]);
    out.extend_from_slice(&png_chunk(b"IHDR", &ihdr, true));
    out.extend_from_slice(&png_chunk(b"IDAT", idat, true));
    out.extend_from_slice(&png_chunk(b"IEND", &[], true));
    out
}

#[test]
fn png_errors_not_png_and_too_short() {
    assert_eq!(decode_png(b""), Err(ImageError::TooShort));
    assert_eq!(decode_png(&[0x89, b'P']), Err(ImageError::TooShort));
    assert_eq!(decode_png(&[0u8; 32]), Err(ImageError::NotPng));
    assert_eq!(decode_png(b"RIFF....WEBP"), Err(ImageError::NotPng));
    let valid = hex(PNG_RGBA8_BYTES);
    assert_eq!(decode_png(&valid[..10]), Err(ImageError::TooShort));
    assert_eq!(decode_png(&valid[..valid.len() - 5]), Err(ImageError::TooShort));
}

#[test]
fn png_errors_bad_crc() {
    let mut bytes = hex(PNG_RGBA8_BYTES);
    // Flip a byte inside the IDAT payload without fixing its CRC.
    let pos = bytes.len() - 20;
    bytes[pos] ^= 0x01;
    assert_eq!(decode_png(&bytes), Err(ImageError::BadCrc));

    let mut out = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&1u32.to_be_bytes());
    ihdr.extend_from_slice(&1u32.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    out.extend_from_slice(&png_chunk(b"IHDR", &ihdr, false));
    assert_eq!(decode_png(&out), Err(ImageError::BadCrc));
}

#[test]
fn png_errors_bad_zlib_payload() {
    // Valid chunk CRC, but the zlib stream inside IDAT is corrupt.
    let payload = vec![0x78, 0x9c, 0xde, 0xad, 0xbe, 0xef, 0x00, 0x00, 0x00, 0x00];
    let bytes = tiny_png(1, 1, 6, 8, &payload);
    match decode_png(&bytes) {
        Err(ImageError::Malformed(_)) | Err(ImageError::TooShort) | Err(ImageError::BadCrc) => {}
        other => panic!("expected malformed zlib error, got {other:?}"),
    }
    // Correct zlib header/Adler but wrong decompressed length.
    let short = zlib_compress(&[0, 0, 0]);
    let bytes = tiny_png(1, 1, 6, 8, &short);
    assert!(matches!(decode_png(&bytes), Err(ImageError::Malformed(_))));
}

#[test]
fn png_errors_bad_header_fields() {
    // Unsupported color type.
    let z = zlib_compress(&[0, 0, 0, 0]);
    let bytes = tiny_png(1, 1, 5, 8, &z);
    match decode_png(&bytes) {
        Err(ImageError::Unsupported(_)) => {}
        other => panic!("expected unsupported color type, got {other:?}"),
    }
    // Unsupported bit depth for RGB.
    let bytes = tiny_png(1, 1, 2, 4, &z);
    match decode_png(&bytes) {
        Err(ImageError::Unsupported(_)) => {}
        other => panic!("expected unsupported bit depth, got {other:?}"),
    }
    // Zero dimension.
    let bytes = tiny_png(0, 1, 6, 8, &z);
    assert!(matches!(decode_png(&bytes), Err(ImageError::Malformed(_))));
    // Palette type without PLTE.
    let bytes = tiny_png(1, 1, 3, 8, &z);
    assert!(matches!(decode_png(&bytes), Err(ImageError::Malformed(_))));
    // Missing IEND (truncate exactly before IEND chunk).
    let mut valid = hex(PNG_RGBA8_BYTES);
    let iend_start = valid.len() - 12;
    valid.truncate(iend_start);
    assert!(decode_png(&valid).is_err());
    // Missing IDAT.
    let mut no_idat = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&1u32.to_be_bytes());
    ihdr.extend_from_slice(&1u32.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    no_idat.extend_from_slice(&png_chunk(b"IHDR", &ihdr, true));
    no_idat.extend_from_slice(&png_chunk(b"IEND", &[], true));
    assert!(matches!(decode_png(&no_idat), Err(ImageError::Malformed(_))));
}

#[test]
fn png_errors_oversized_dimensions() {
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&60000u32.to_be_bytes());
    ihdr.extend_from_slice(&60000u32.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    out.extend_from_slice(&png_chunk(b"IHDR", &ihdr, true));
    out.extend_from_slice(&png_chunk(b"IEND", &[], true));
    assert!(matches!(decode_png(&out), Err(ImageError::Unsupported(_))));
}

// ---------------------------------------------------------------------------
// zlib helpers
// ---------------------------------------------------------------------------

#[test]
fn zlib_roundtrip_and_errors() {
    let cases: Vec<Vec<u8>> = vec![
        Vec::new(),
        b"a".to_vec(),
        b"hello hello hello hello".to_vec(),
        (0..5000u32).map(|i| (i % 251) as u8).collect(),
        vec![0u8; 10000],
        (0..2000u32).map(|i| ((i * 7) % 13) as u8).collect(),
    ];
    for case in cases {
        let z = zlib_compress(&case);
        // zlib header: DEFLATE method, valid FCHECK.
        assert_eq!(z[0] & 0x0f, 8);
        assert_eq!(((z[0] as u16) << 8 | z[1] as u16) % 31, 0);
        let out = zlib_decompress(&z, case.len().max(16)).unwrap();
        assert_eq!(out, case);
        // Corrupt Adler-32 trailer.
        let mut bad = z.clone();
        let last = bad.len() - 1;
        bad[last] ^= 0x01;
        assert_eq!(zlib_decompress(&bad, 1 << 20), Err(ImageError::BadCrc));
        // Output cap is enforced.
        if !case.is_empty() {
            assert!(zlib_decompress(&z, case.len() - 1).is_err());
        }
    }
    assert_eq!(zlib_decompress(&[0x78], 10), Err(ImageError::TooShort));
    assert!(zlib_decompress(&[0x00, 0x00, 0x00], 10).is_err());
    // Preset dictionary flag is rejected as unsupported.
    let mut with_dict = zlib_compress(b"abc");
    with_dict[1] |= 0x20;
    let fix = (31 - (((with_dict[0] as u16) << 8 | with_dict[1] as u16) % 31)) as u8;
    with_dict[1] = with_dict[1].wrapping_add(fix);
    assert!(matches!(zlib_decompress(&with_dict, 100), Err(ImageError::Unsupported(_))));
}

// ---------------------------------------------------------------------------
// JPEG decoding
// ---------------------------------------------------------------------------

fn jpeg_check(bytes_hex: &str, size: (u32, u32), rgb_hex: &str, mae_limit: f64, max_limit: u32) -> Image {
    let bytes = hex(bytes_hex);
    let expected = hex(rgb_hex);
    let img = decode_jpeg(&bytes).expect("JPEG should decode");
    assert_eq!((img.width, img.height), size);
    assert_eq!(img.pixels.len(), expected.len() / 3 * 4);
    let mut total = 0u64;
    let mut max_diff = 0u32;
    for (i, chunk) in expected.chunks_exact(3).enumerate() {
        let p = &img.pixels[i * 4..i * 4 + 4];
        assert_eq!(p[3], 255, "JPEG alpha must be opaque");
        for c in 0..3 {
            let d = (p[c] as i32 - chunk[c] as i32).unsigned_abs();
            total += d as u64;
            max_diff = max_diff.max(d);
        }
    }
    let mae = total as f64 / expected.len() as f64;
    assert!(
        mae <= mae_limit,
        "mean abs error {mae:.3} exceeds {mae_limit} for {}x{}",
        size.0,
        size.1
    );
    assert!(max_diff <= max_limit, "max channel error {max_diff} exceeds {max_limit}");
    assert_eq!(jpeg_bounds(&bytes).unwrap(), size);
    assert_eq!(BitmapFactory::decode_bounds(&bytes).unwrap(), size);
    assert_eq!(detect_format(&bytes), Some(ImageFormat::Jpeg));
    img
}

#[test]
fn jpeg_decode_grayscale() {
    jpeg_check(JPG_GRAY8_BYTES, JPG_GRAY8_SIZE, JPG_GRAY8_RGB, 2.0, 12);
}

#[test]
fn jpeg_decode_444() {
    jpeg_check(JPG_RGB444_BYTES, JPG_RGB444_SIZE, JPG_RGB444_RGB, 2.0, 12);
}

#[test]
fn jpeg_decode_420() {
    jpeg_check(JPG_RGB420_BYTES, JPG_RGB420_SIZE, JPG_RGB420_RGB, 1.5, 15);
}

#[test]
fn jpeg_decode_422() {
    jpeg_check(JPG_RGB422_BYTES, JPG_RGB422_SIZE, JPG_RGB422_RGB, 1.5, 15);
}

#[test]
fn jpeg_decode_odd_dimensions_420() {
    jpeg_check(JPG_ODD420_BYTES, JPG_ODD420_SIZE, JPG_ODD420_RGB, 1.5, 15);
}

#[test]
fn jpeg_decode_solid_color() {
    let bytes = hex(JPG_SOLID_BYTES);
    let img = decode_jpeg(&bytes).unwrap();
    assert_eq!((img.width, img.height), (8, 8));
    for p in img.pixels.chunks_exact(4) {
        assert!((p[0] as i32 - 200).abs() <= 2, "red {}", p[0]);
        assert!((p[1] as i32 - 30).abs() <= 2, "green {}", p[1]);
        assert!((p[2] as i32 - 90).abs() <= 2, "blue {}", p[2]);
        assert_eq!(p[3], 255);
    }
}

#[test]
fn jpeg_decode_restart_markers() {
    // Handcrafted baseline stream: four DC-only blocks with DRI=1 and
    // RST0/RST1/RST2 between them, all decoding to mid gray.
    jpeg_check(JPG_RESTART_BYTES, JPG_RESTART_SIZE, JPG_RESTART_RGB, 1.0, 2);
}

#[test]
fn jpeg_errors_wrong_format_and_truncated() {
    assert_eq!(decode_jpeg(b""), Err(ImageError::NotJpeg));
    assert_eq!(decode_jpeg(&[0xFF, 0xD9]), Err(ImageError::NotJpeg));
    assert_eq!(decode_jpeg(&hex(PNG_RGBA8_BYTES)), Err(ImageError::NotJpeg));
    let valid = hex(JPG_RGB444_BYTES);
    let mut saw_error = 0;
    for cut in [valid.len() / 4, valid.len() / 2, valid.len() - 8] {
        if decode_jpeg(&valid[..cut]).is_err() {
            saw_error += 1;
        }
    }
    assert!(saw_error >= 2, "truncated JPEGs should fail to decode");
    assert_eq!(decode_jpeg(&[0xFF, 0xD8, 0xFF, 0xD9]), Err(ImageError::Malformed("JPEG has no frame header".into())));
}

fn mutate_marker(bytes: &mut [u8], from: u8, to: u8) -> bool {
    for i in 0..bytes.len().saturating_sub(1) {
        if bytes[i] == 0xFF && bytes[i + 1] == from {
            bytes[i + 1] = to;
            return true;
        }
    }
    false
}

#[test]
fn jpeg_errors_unsupported_variants() {
    // Turn SOF0 into SOF2 (progressive) -> clear unsupported error.
    let mut bytes = hex(JPG_RGB444_BYTES);
    assert!(mutate_marker(&mut bytes, 0xC0, 0xC2));
    match decode_jpeg(&bytes) {
        Err(ImageError::Unsupported(ref m)) => assert!(m.contains("progressive")),
        other => panic!("expected progressive unsupported, got {other:?}"),
    }
    // SOF0 -> SOF3 (lossless).
    let mut bytes = hex(JPG_RGB444_BYTES);
    assert!(mutate_marker(&mut bytes, 0xC0, 0xC3));
    assert!(matches!(decode_jpeg(&bytes), Err(ImageError::Unsupported(_))));

    // Corrupt the quantization table id to an invalid value.
    let mut bytes = hex(JPG_RGB444_BYTES);
    let mut patched = false;
    for i in 0..bytes.len().saturating_sub(1) {
        if bytes[i] == 0xFF && bytes[i + 1] == 0xDB {
            // DQT: length(2), Pq/Tq byte. Set table id to 4.
            bytes[i + 4] |= 0x04;
            patched = true;
            break;
        }
    }
    assert!(patched);
    assert!(decode_jpeg(&bytes).is_err());
}

#[test]
fn jpeg_errors_corrupt_entropy_data() {
    // Corrupt every marker-adjacent entropy byte region by overwriting the
    // middle of the scan with 0xFF bytes so the reader hits an early marker
    // or an invalid Huffman code.
    let mut bytes = hex(JPG_SOLID_BYTES);
    let mut sof = None;
    for i in 0..bytes.len().saturating_sub(1) {
        if bytes[i] == 0xFF && bytes[i + 1] == 0xDA {
            sof = Some(i);
            break;
        }
    }
    let sos = sof.expect("SOS marker");
    // Find start of entropy data after SOS header.
    let seg_len = u16::from_be_bytes([bytes[sos + 2], bytes[sos + 3]]) as usize;
    let start = sos + 2 + seg_len;
    let mid = (start + (bytes.len() - start) / 3).min(bytes.len().saturating_sub(4));
    let end = (mid + 6).min(bytes.len());
    for b in &mut bytes[mid..end] {
        *b = 0xFF;
    }
    match decode_jpeg(&bytes) {
        Err(_) => {}
        Ok(img) => {
            // Even if the corruption decodes, it must not match the clean image.
            let clean = decode_jpeg(&hex(JPG_SOLID_BYTES)).unwrap();
            assert_ne!(img, clean);
        }
    }
}

// ---------------------------------------------------------------------------
// WebP decoding
// ---------------------------------------------------------------------------

fn check_webp_exact(bytes_hex: &str, size: (u32, u32), rgba_hex: &str) {
    let bytes = hex(bytes_hex);
    let expected = hex(rgba_hex);
    let img = decode_webp(&bytes).expect("WebP should decode");
    assert_eq!((img.width, img.height), size);
    assert_eq!(img.pixels, expected);
    assert_eq!(webp_bounds(&bytes).unwrap(), size);
    assert_eq!(BitmapFactory::decode_bounds(&bytes).unwrap(), size);
    assert_eq!(detect_format(&bytes), Some(ImageFormat::WebP));
    assert_eq!(decode_image(&bytes).unwrap(), img);
}

#[test]
fn webp_decode_single_pixel() {
    check_webp_exact(WEBP_1X1_BYTES, WEBP_1X1_SIZE, WEBP_1X1_RGBA);
}

#[test]
fn webp_decode_gradient_rgba() {
    check_webp_exact(WEBP_GRAD8_BYTES, WEBP_GRAD8_SIZE, WEBP_GRAD8_RGBA);
}

#[test]
fn webp_decode_noise_rgba() {
    check_webp_exact(WEBP_NOISE16_BYTES, WEBP_NOISE16_SIZE, WEBP_NOISE16_RGBA);
}

#[test]
fn webp_decode_palette_indexing() {
    check_webp_exact(WEBP_PALETTE4_BYTES, WEBP_PALETTE4_SIZE, WEBP_PALETTE4_RGBA);
    check_webp_exact(WEBP_PALETTE16_BYTES, WEBP_PALETTE16_SIZE, WEBP_PALETTE16_RGBA);
}

#[test]
fn webp_decode_smooth_rgb() {
    check_webp_exact(WEBP_SMOOTH32_BYTES, WEBP_SMOOTH32_SIZE, WEBP_SMOOTH32_RGBA);
}

#[test]
fn webp_decode_dense_huffman_streams() {
    // Streams whose prefix codes use the max-symbol token budget with
    // repeat runs; regression coverage for code-length decoding.
    check_webp_exact(WEBP_NOISE47X2_BYTES, WEBP_NOISE47X2_SIZE, WEBP_NOISE47X2_RGBA);
    check_webp_exact(WEBP_PALETTE2X33_BYTES, WEBP_PALETTE2X33_SIZE, WEBP_PALETTE2X33_RGBA);
    check_webp_exact(
        WEBP_GRADIENT42X13_BYTES,
        WEBP_GRADIENT42X13_SIZE,
        WEBP_GRADIENT42X13_RGBA,
    );
}

#[test]
fn webp_lossy_reports_unsupported_but_bounds_work() {
    let bytes = hex(WEBP_LOSSY8_BYTES);
    match decode_webp(&bytes) {
        Err(ImageError::Unsupported(ref m)) => assert!(m.contains("lossy")),
        other => panic!("expected unsupported lossy WebP, got {other:?}"),
    }
    match decode_image(&bytes) {
        Err(ImageError::Unsupported(_)) => {}
        other => panic!("expected unsupported lossy WebP via facade, got {other:?}"),
    }
    assert_eq!(webp_bounds(&bytes).unwrap(), WEBP_LOSSY8_SIZE);
    assert_eq!(BitmapFactory::decode_bounds(&bytes).unwrap(), WEBP_LOSSY8_SIZE);
}

#[test]
fn webp_errors_container() {
    assert_eq!(decode_webp(b""), Err(ImageError::TooShort));
    assert_eq!(decode_webp(b"RIFF\x04\x00\x00\x00WEB"), Err(ImageError::TooShort));
    assert_eq!(
        decode_webp(b"RIFF\x04\x00\x00\x00WAVEfmt "),
        Err(ImageError::NotWebp)
    );
    let mut bytes = hex(WEBP_1X1_BYTES);
    bytes.truncate(bytes.len() - 10);
    assert!(decode_webp(&bytes).is_err());
    // RIFF/WEBP with no recognized image chunk.
    let empty = b"RIFF\x04\x00\x00\x00WEBP";
    assert!(matches!(decode_webp(empty), Err(ImageError::Malformed(_))));
    // Bad VP8L signature byte.
    let mut bytes = hex(WEBP_1X1_BYTES);
    let sig_pos = bytes.windows(4).position(|w| w == b"VP8L").unwrap() + 8;
    bytes[sig_pos] = 0x2e;
    assert!(matches!(decode_webp(&bytes), Err(ImageError::Malformed(_))));
    // Truncated chunk payload.
    let mut bytes = hex(WEBP_GRAD8_BYTES);
    bytes.truncate(bytes.len() - 8);
    assert!(decode_webp(&bytes).is_err());
}

#[test]
fn webp_errors_bad_streams() {
    // Valid container, corrupt VP8L bitstream: truncate the compressed payload.
    let bytes = hex(WEBP_NOISE16_BYTES);
    let vp8l_pos = bytes.windows(4).position(|w| w == b"VP8L").unwrap();
    let payload_start = vp8l_pos + 8;
    let payload_len = u32::from_le_bytes([
        bytes[vp8l_pos + 4],
        bytes[vp8l_pos + 5],
        bytes[vp8l_pos + 6],
        bytes[vp8l_pos + 7],
    ]) as usize;
    let cut = payload_start + payload_len / 2;
    let mut corrupt = bytes[..cut].to_vec();
    corrupt.extend_from_slice(&[0u8; 4]);
    assert!(decode_webp(&corrupt).is_err());
}

// ---------------------------------------------------------------------------
// BitmapFactory facade
// ---------------------------------------------------------------------------

#[test]
fn bitmap_factory_decode_file_and_bounds() {
    let dir = std::env::temp_dir();
    let pid = std::process::id();
    for (idx, &(name, bytes_hex, size)) in [
        ("png_tmp", PNG_RGBA8_BYTES, PNG_RGBA8_SIZE),
        ("jpg_tmp", JPG_RGB444_BYTES, JPG_RGB444_SIZE),
        ("webp_tmp", WEBP_GRAD8_BYTES, WEBP_GRAD8_SIZE),
    ]
    .iter()
    .enumerate()
    {
        let path = dir.join(format!("minidex_image_codec_test_{pid}_{idx}_{name}.bin"));
        let bytes = hex(bytes_hex);
        fs::write(&path, &bytes).unwrap();
        let img = BitmapFactory::decode_file(&path).unwrap();
        assert_eq!((img.width, img.height), size);
        assert_eq!(BitmapFactory::decode_bounds_file(&path).unwrap(), size);
        let _ = fs::remove_file(&path);
    }
    let missing = dir.join(format!("minidex_image_codec_missing_{pid}.bin"));
    assert!(matches!(BitmapFactory::decode_file(&missing), Err(ImageError::Io(_))));
}

#[test]
fn bitmap_factory_rejects_unknown_and_truncated() {
    assert_eq!(detect_format(b"GIF89a....."), None);
    assert_eq!(decode_image(b"not an image at all"), Err(ImageError::UnknownFormat));
    assert_eq!(image_bounds(b""), Err(ImageError::UnknownFormat));
    assert_eq!(BitmapFactory::format(b"\x89PNG\r\n\x1a\n"), Some(ImageFormat::Png));
    assert_eq!(
        BitmapFactory::format(&[0xFF, 0xD8, 0xFF, 0xE0]),
        Some(ImageFormat::Jpeg)
    );
    // Bounds probes reject truncated headers cleanly.
    assert!(png_bounds(&hex(PNG_RGBA8_BYTES)[..12]).is_err());
    assert!(jpeg_bounds(&[0xFF, 0xD8, 0xFF]).is_err());
    assert!(webp_bounds(b"RIFF\x04\x00\x00\x00WEBP").is_err());
}

#[test]
fn image_constructors_and_accessors() {
    let mut img = Image::new(2, 2).unwrap();
    assert_eq!(img.pixels.len(), 16);
    img.set_pixel(1, 1, [1, 2, 3, 4]);
    assert_eq!(img.pixel(1, 1), [1, 2, 3, 4]);
    assert_eq!(img.pixel(0, 0), [0, 0, 0, 0]);
    assert_eq!(img.row_offset(1), 8);
    let from_rgb = Image::from_rgb(2, 1, &[9, 8, 7, 6, 5, 4]).unwrap();
    assert_eq!(from_rgb.pixels, vec![9, 8, 7, 255, 6, 5, 4, 255]);
    assert!(Image::from_rgba(2, 2, vec![0; 15]).is_err());
    assert!(Image::from_rgb(2, 2, &[0; 11]).is_err());
    assert!(matches!(Image::new(70000, 1), Err(ImageError::Unsupported(_))));
}


#[test]
fn decoders_do_not_panic_on_truncation_or_mutation() {
    use std::panic::{catch_unwind, AssertUnwindSafe};
    let decoders: [fn(&[u8]) -> Result<Image, ImageError>; 3] = [decode_png, decode_jpeg, decode_webp];
    let seeds = [
        (0usize, PNG_RGBA8_BYTES),
        (0, PNG_PALETTE4_BYTES),
        (0, PNG_INTERLACED_BYTES),
        (0, PNG_RGB16X16_BYTES),
        (1, JPG_RGB444_BYTES),
        (1, JPG_GRAY8_BYTES),
        (1, JPG_ODD420_BYTES),
        (1, JPG_RESTART_BYTES),
        (2, WEBP_GRAD8_BYTES),
        (2, WEBP_PALETTE4_BYTES),
        (2, WEBP_NOISE16_BYTES),
        (2, WEBP_GRADIENT42X13_BYTES),
    ];
    let mut state = 0x1234_5678u32;
    let mut next = move || {
        state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (state >> 8) & 0xff
    };
    for (di, seed_hex) in seeds {
        let seed = hex(seed_hex);
        let decode = decoders[di];
        for cut in [0usize, 1, 2, 5, seed.len() / 3, seed.len() / 2, seed.len() - 1] {
            let slice = &seed[..cut.min(seed.len())];
            let r = catch_unwind(AssertUnwindSafe(|| {
                let _ = decode(slice);
                let _ = image_bounds(slice);
            }));
            assert!(r.is_ok(), "decoder {di} panicked on truncation at {cut}");
        }
        for _ in 0..50 {
            let mut mutated = seed.clone();
            let pos = ((next() as usize) << 8 | next() as usize) % mutated.len();
            mutated[pos] ^= 1 << (next() % 8);
            let r = catch_unwind(AssertUnwindSafe(|| {
                let _ = decode(&mutated);
                let _ = image_bounds(&mutated);
            }));
            assert!(r.is_ok(), "decoder {di} panicked on mutation at byte {pos}");
        }
    }
}

#[test]
fn lossy_webp_and_unknown_formats_via_factory() {
    // WebP lossy fails decoding but still reports container format and bounds.
    let bytes = hex(WEBP_LOSSY8_BYTES);
    assert_eq!(BitmapFactory::format(&bytes), Some(ImageFormat::WebP));
    assert_eq!(BitmapFactory::decode_bounds(&bytes).unwrap(), WEBP_LOSSY8_SIZE);
    assert!(BitmapFactory::decode(&bytes).is_err());
    // Truncated PNG header reports NotPng vs TooShort distinctly.
    assert_eq!(decode_png(b"\x89PNG\r\n\x1a\n"), Err(ImageError::TooShort));
}
const PNG_RGBA8_BYTES: &str = "89504e470d0a1a0a0000000d4948445200000004000000030806000000b4f4aec60000002f49444154789c2dc8b11100101000b01456f92d4ca0328eeed9c97e9c3b6502b3720667338b2e09c422f2c5474b9a0bfb3208b62f1eb7f20000000049454e44ae426082";
const PNG_RGBA8_RGBA: &str = "000000803c0000ff780000ffb4000080005000ff3c5025ff78504a80b4506fff00a000ff3ca04a8078a094ffb4a0deff";
const PNG_RGBA8_SIZE: (u32, u32) = (4, 3);

const PNG_RGB8_BYTES: &str = "89504e470d0a1a0a0000000d4948445200000004000000020802000000f0caea340000001649444154789c6364603861c4f0088258185218e000004ed4046e036fd4790000000049454e44ae426082";
const PNG_RGB8_RGBA: &str = "0000c8ff3200aaff64008cff96006eff0064c8ff3264aaff64648cff96646eff";
const PNG_RGB8_SIZE: (u32, u32) = (4, 2);

const PNG_GRAY8_BYTES: &str = "89504e470d0a1a0a0000000d4948445200000003000000020800000000b81f39c60000001049444154789c636470706038f15f11000747026a10417a2f0000000049454e44ae426082";
const PNG_GRAY8_RGBA: &str = "000000ff404040ff808080ffc8c8c8ffffffffff212121ff";
const PNG_GRAY8_SIZE: (u32, u32) = (3, 2);

const PNG_GRAY1_BYTES: &str = "89504e470d0a1a0a0000000d49484452000000080000000201000000004defa0400000000c49444154789c638864f20500016000a9f446ccb90000000049454e44ae426082";
const PNG_GRAY1_RGBA: &str = "000000ffffffffff000000ffffffffffffffffff000000ff000000ffffffffffffffffff000000ffffffffff000000ff000000ffffffffffffffffff000000ff";
const PNG_GRAY1_SIZE: (u32, u32) = (8, 2);

const PNG_PALETTE4_BYTES: &str = "89504e470d0a1a0a0000000d4948445200000004000000030803000000832a5ef400000300504c5445000000ff000000ff000000ffffff008080ff0000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000004bdeea170000000574524e53ffc86400ffd92a8ba50000001449444154789c636060646206611606166626460000b9001bde35ed100000000049454e44ae426082";
const PNG_PALETTE4_RGBA: &str = "000000ffff0000c800ff00640000ff00ff0000c800ff00640000ff00ffff00ffffff00ff0000ff0000ff0064ff0000c8";
const PNG_PALETTE4_SIZE: (u32, u32) = (4, 3);

const PNG_LA8_BYTES: &str = "89504e470d0a1a0a0000000d4948445200000003000000020804000000377dae910000001649444154789c63e0fa5fd1f0818181c1c1f7c4ffff0026e50645b32fd5c10000000049454e44ae426082";
const PNG_LA8_RGBA: &str = "0a0a0aff78787880f0f0f000000000404d4d4dc8ffffffff";
const PNG_LA8_SIZE: (u32, u32) = (3, 2);

const PNG_RGB16_BYTES: &str = "89504e470d0a1a0a0000000d494844520000000300000002100200000042862d0e000000234944415478da6360601032f90f040c0c0d0c8c4ccc2cac6c0c0d0df5f5ffa180010c0113e011cbb24b6aed0000000049454e44ae426082";
const PNG_RGB16_RGBA: &str = "0012ffffff0080ff010305ff807fffffffffffff000000ff";
const PNG_RGB16_SIZE: (u32, u32) = (3, 2);

const PNG_INTERLACED_BYTES: &str = "89504e470d0a1a0a0000000d4948445200000008000000080806000001b3088e1d000000d24944415478da158eb1ad843010444772055781a5935c01391191a50d099d923a24a1000a7082e8800e6c5ab80608ce25fc16e6cf65abd9ddf706000c1b2603ca645bd90d23ded6b068288bb5726915df3646ada382a813f4c5c6bedbd62f6bfd63f0783161e089990f56c2c78129ce3ce3ca271e0acacc54569ee5e0536e057d65ea07cf7ef3e95f02e1451f640a7a0db205bd07198310e167cd037d9e6ccc42e5c5b62c5cdead6521f3af679de9abaa55a1abea55e1ab2a5629aa6ac2adf46eb7d11d4ceeb2cddd3cddc79afbf2717ff60ff2497ac10217ffd90000000049454e44ae426082";
const PNG_INTERLACED_RGBA: &str = "0000004d1f0011ff3e00224d5d0033ff7c00444d9b0055ffba00664dd90077ff002511ff1f25224d3e2533ff5d25444d7c2555ff9b25664dba2577ffd925884d004a224d1f4a33ff3e4a444d5d4a55ff7c4a664d9b4a77ffba4a884dd94a99ff006f33ff1f6f444d3e6f55ff5d6f664d7c6f77ff9b6f884dba6f99ffd96faa4d0094444d1f9455ff3e94664d5d9477ff7c94884d9b9499ffba94aa4dd994bbff00b955ff1fb9664d3eb977ff5db9884d7cb999ff9bb9aa4dbab9bbffd9b9cc4d00de664d1fde77ff3ede884d5dde99ff7cdeaa4d9bdebbffbadecc4dd9deddff000377ff1f03884d3e0399ff5d03aa4d7c03bbff9b03cc4dba03ddffd903ee4d";
const PNG_INTERLACED_SIZE: (u32, u32) = (8, 8);

const PNG_RGB16X16_BYTES: &str = "89504e470d0a1a0a0000000d494844520000001000000010080200000090916836000000684944415478dadd91d109803014035b6239a48829222222bcfda7748516f4c7018e24979c5272c6c20583675cf18257dcf086777ce0135ff8665254652454106846152d68450d6d6847073ad18586811802622821862a45ff86e81f1dfd96e245ad9fffe05ffc501fb7c41bb5bed90fe20000000049454e44ae426082";
const PNG_RGB16X16_RGBA: &str = "000000ff100107ff20040eff300915ff40101cff501923ff60242aff703131ff804038ff90513fffa06446ffb0794dffc09054ffd0a95bffe0c462fff0e169ff03200bff132112ff232419ff332920ff433027ff53392eff634435ff73513cff836043ff93714affa38451ffb39958ffc3b05fffd3c966ffe3e46dfff30174ff064016ff16411dff264424ff36492bff465032ff565939ff666440ff767147ff86804eff969155ffa6a45cffb6b963ffc6d06affd6e971ffe60478fff6217fff096021ff196128ff29642fff396936ff49703dff597944ff69844bff799152ff89a059ff99b160ffa9c467ffb9d96effc9f075ffd9097cffe92483fff9418aff0c802cff1c8133ff2c843aff3c8941ff4c9048ff5c994fff6ca456ff7cb15dff8cc064ff9cd16bfface472ffbcf979ffcc1080ffdc2987ffec448efffc6195ff0fa037ff1fa13eff2fa445ff3fa94cff4fb053ff5fb95aff6fc461ff7fd168ff8fe06fff9ff176ffaf047dffbf1984ffcf308bffdf4992ffef6499ffff81a0ff12c042ff22c149ff32c450ff42c957ff52d05eff62d965ff72e46cff82f173ff92007affa21181ffb22488ffc2398fffd25096ffe2699dfff284a4ff02a1abff15e04dff25e154ff35e45bff45e962ff55f069ff65f970ff750477ff85117eff952085ffa5318cffb54493ffc5599affd570a1ffe589a8fff5a4afff05c1b6ff180058ff28015fff380466ff48096dff581074ff68197bff782482ff883189ff984090ffa85197ffb8649effc879a5ffd890acffe8a9b3fff8c4baff08e1c1ff1b2063ff2b216aff3b2471ff4b2978ff5b307fff6b3986ff7b448dff8b5194ff9b609bffab71a2ffbb84a9ffcb99b0ffdbb0b7ffebc9befffbe4c5ff0b01ccff1e406eff2e4175ff3e447cff4e4983ff5e508aff6e5991ff7e6498ff8e719fff9e80a6ffae91adffbea4b4ffceb9bbffded0c2ffeee9c9fffe04d0ff0e21d7ff216079ff316180ff416487ff51698eff617095ff71799cff8184a3ff9191aaffa1a0b1ffb1b1b8ffc1c4bfffd1d9c6ffe1f0cdfff109d4ff0124dbff1141e2ff248084ff34818bff448492ff548999ff6490a0ff7499a7ff84a4aeff94b1b5ffa4c0bcffb4d1c3ffc4e4caffd4f9d1ffe410d8fff429dfff0444e6ff1461edff27a08fff37a196ff47a49dff57a9a4ff67b0abff77b9b2ff87c4b9ff97d1c0ffa7e0c7ffb7f1ceffc704d5ffd719dcffe730e3fff749eaff0764f1ff1781f8ff2ac09aff3ac1a1ff4ac4a8ff5ac9afff6ad0b6ff7ad9bdff8ae4c4ff9af1cbffaa00d2ffba11d9ffca24e0ffda39e7ffea50eefffa69f5ff0a84fcff1aa103ff2de0a5ff3de1acff4de4b3ff5de9baff6df0c1ff7df9c8ff8d04cfff9d11d6ffad20ddffbd31e4ffcd44ebffdd59f2ffed70f9fffd8900ff0da407ff1dc10eff";
const PNG_RGB16X16_SIZE: (u32, u32) = (16, 16);

const JPG_GRAY8_BYTES: &str = "ffd8ffe000104a46494600010100000100010000ffdb0043000302020302020303030304030304050805050404050a070706080c0a0c0c0b0a0b0b0d0e12100d0e110e0b0b1016101113141515150c0f171816141812141514ffdb00430103040405040509050509140d0b0d1414141414141414141414141414141414141414141414141414141414141414141414141414141414141414141414141414ffc00011080008000803012200021101031101ffc4001f0000010501010101010100000000000000000102030405060708090a0bffc400b5100002010303020403050504040000017d01020300041105122131410613516107227114328191a1082342b1c11552d1f02433627282090a161718191a25262728292a3435363738393a434445464748494a535455565758595a636465666768696a737475767778797a838485868788898a92939495969798999aa2a3a4a5a6a7a8a9aab2b3b4b5b6b7b8b9bac2c3c4c5c6c7c8c9cad2d3d4d5d6d7d8d9dae1e2e3e4e5e6e7e8e9eaf1f2f3f4f5f6f7f8f9faffc4001f0100030101010101010101010000000000000102030405060708090a0bffc400b51100020102040403040705040400010277000102031104052131061241510761711322328108144291a1b1c109233352f0156272d10a162434e125f11718191a262728292a35363738393a434445464748494a535455565758595a636465666768696a737475767778797a82838485868788898a92939495969798999aa2a3a4a5a6a7a8a9aab2b3b4b5b6b7b8b9bac2c3c4c5c6c7c8c9cad2d3d4d5d6d7d8d9dae2e3e4e5e6e7e8e9eaf2f3f4f5f6f7f8f9faffda000c03010002110311003f004fd927c23ff1e5f27a76a28a2803ffd9";
const JPG_GRAY8_RGB: &str = "2828283c3c3c5050506464647878788c8c8ca0a0a0b4b4b42d2d2d4141415555556969697d7d7d919191a5a5a5b9b9b93232324646465a5a5a6e6e6e828282969696aaaaaabebebe3737374b4b4b5f5f5f7373738787879b9b9bafafafc3c3c33c3c3c5050506464647878788c8c8ca0a0a0b4b4b4c8c8c84141415555556969697d7d7d919191a5a5a5b9b9b9cdcdcd4646465a5a5a6e6e6e828282969696aaaaaabebebed2d2d24b4b4b5f5f5f7373738787879b9b9bafafafc3c3c3d7d7d7";
const JPG_GRAY8_SIZE: (u32, u32) = (8, 8);

const JPG_RGB444_BYTES: &str = "ffd8ffe000104a46494600010100000100010000ffdb004300030202020202030202020303030304060404040404080606050609080a0a090809090a0c0f0c0a0b0e0b09090d110d0e0f101011100a0c12131210130f101010ffdb00430103030304030408040408100b090b1010101010101010101010101010101010101010101010101010101010101010101010101010101010101010101010101010ffc00011080010001003011100021101031101ffc4001f0000010501010101010100000000000000000102030405060708090a0bffc400b5100002010303020403050504040000017d01020300041105122131410613516107227114328191a1082342b1c11552d1f02433627282090a161718191a25262728292a3435363738393a434445464748494a535455565758595a636465666768696a737475767778797a838485868788898a92939495969798999aa2a3a4a5a6a7a8a9aab2b3b4b5b6b7b8b9bac2c3c4c5c6c7c8c9cad2d3d4d5d6d7d8d9dae1e2e3e4e5e6e7e8e9eaf1f2f3f4f5f6f7f8f9faffc4001f0100030101010101010101010000000000000102030405060708090a0bffc400b51100020102040403040705040400010277000102031104052131061241510761711322328108144291a1b1c109233352f0156272d10a162434e125f11718191a262728292a35363738393a434445464748494a535455565758595a636465666768696a737475767778797a82838485868788898a92939495969798999aa2a3a4a5a6a7a8a9aab2b3b4b5b6b7b8b9bac2c3c4c5c6c7c8c9cad2d3d4d5d6d7d8d9dae2e3e4e5e6e7e8e9eaf2f3f4f5f6f7f8f9faffda000c03010002110311003f00f957c29f0a7ee7fa37e95fb0661c41bea79fc1dc53f0fbc7b3784fe14fdcff0046fd2be1b30e20df53faaf83b8a7e1f78f62f09fc29fb9fe8de9dabe1f30e20df53fcc6e0ee29f87de3d9bc29f0a7ee7fa37e95f0b987106fa9fd55c1dc53f0fbc7fffd9";
const JPG_RGB444_RGB: &str = "000080100080200080300080400080500080600080700080800080900080a00080b00080c00080d00080e00080f00080001080101080201080301080401080501080601080701080801080901080a01080b01080c01080d01080e01080f01080002080102080202080302080402080502080602080702080802080902080a02080b02080c02080d02080e02080f02080003080103080203080303080403080503080603080703080803080903080a03080b03080c03080d03080e03080f03080004080104080204080304080404080504080604080704080804080904080a04080b04080c04080d04080e04080f04080005080105080205080305080405080505080605080705080805080905080a05080b05080c05080d05080e05080f05080006080106080206080306080406080506080606080706080806080906080a06080b06080c06080d06080e06080f06080007080107080207080307080407080507080607080707080807080907080a07080b07080c07080d07080e07080f07080008080108080208080308080408080508080608080708080808080908080a08080b08080c08080d08080e08080f08080009080109080209080309080409080509080609080709080809080909080a09080b09080c09080d09080e09080f0908000a08010a08020a08030a08040a08050a08060a08070a08080a08090a080a0a080b0a080c0a080d0a080e0a080f0a08000b08010b08020b08030b08040b08050b08060b08070b08080b08090b080a0b080b0b080c0b080d0b080e0b080f0b08000c08010c08020c08030c08040c08050c08060c08070c08080c08090c080a0c080b0c080c0c080d0c080e0c080f0c08000d08010d08020d08030d08040d08050d08060d08070d08080d08090d080a0d080b0d080c0d080d0d080e0d080f0d08000e08010e08020e08030e08040e08050e08060e08070e08080e08090e080a0e080b0e080c0e080d0e080e0e080f0e08000f08010f08020f08030f08040f08050f08060f08070f08080f08090f080a0f080b0f080c0f080d0f080e0f080f0f080";
const JPG_RGB444_SIZE: (u32, u32) = (16, 16);

const JPG_RGB420_BYTES: &str = "ffd8ffe000104a46494600010100000100010000ffdb004300030202020202030202020303030304060404040404080606050609080a0a090809090a0c0f0c0a0b0e0b09090d110d0e0f101011100a0c12131210130f101010ffdb00430103030304030408040408100b090b1010101010101010101010101010101010101010101010101010101010101010101010101010101010101010101010101010ffc00011080010001003012200021101031101ffc4001f0000010501010101010100000000000000000102030405060708090a0bffc400b5100002010303020403050504040000017d01020300041105122131410613516107227114328191a1082342b1c11552d1f02433627282090a161718191a25262728292a3435363738393a434445464748494a535455565758595a636465666768696a737475767778797a838485868788898a92939495969798999aa2a3a4a5a6a7a8a9aab2b3b4b5b6b7b8b9bac2c3c4c5c6c7c8c9cad2d3d4d5d6d7d8d9dae1e2e3e4e5e6e7e8e9eaf1f2f3f4f5f6f7f8f9faffc4001f0100030101010101010101010000000000000102030405060708090a0bffc400b51100020102040403040705040400010277000102031104052131061241510761711322328108144291a1b1c109233352f0156272d10a162434e125f11718191a262728292a35363738393a434445464748494a535455565758595a636465666768696a737475767778797a82838485868788898a92939495969798999aa2a3a4a5a6a7a8a9aab2b3b4b5b6b7b8b9bac2c3c4c5c6c7c8c9cad2d3d4d5d6d7d8d9dae2e3e4e5e6e7e8e9eaf2f3f4f5f6f7f8f9faffda000c03010002110311003f00e06cf48e9f2d6e59e93d3e5ad8b3d23a7cb5b967a4f4f96be8e58a3d4ca335db53ffd9";
const JPG_RGB420_RGB: &str = "6450806850816c50827050837450847850857c50868050878450888850898c508a90508b94508c98508d9c508ea0508f6454816854826c54837054847454857854867c548780548884548988548a8c548b90548c94548d98548e9c548fa054906458826858836c58847058857458867858877c588880588984588a88588b8c588c90588d94588e98588f9c5890a05891645c83685c846c5c85705c86745c87785c887c5c89805c8a845c8b885c8c8c5c8d905c8e945c8f985c909c5c91a05c926460846860856c60867060877460887860897c608a80608b84608c88608d8c608e90608f9460909860919c6092a060936464856864866c648770648874648978648a7c648b80648c84648d88648e8c648f9064909464919864929c6493a064946468866868876c688870688974688a78688b7c688c80688d84688e88688f8c68909068919468929868939c6894a06895646c87686c886c6c89706c8a746c8b786c8c7c6c8d806c8e846c8f886c908c6c91906c92946c93986c949c6c95a06c966470886870896c708a70708b74708c78708d7c708e80708f8470908870918c70929070939470949870959c7096a0709764748968748a6c748b70748c74748d78748e7c748f8074908474918874928c74939074949474959874969c7497a0749864788a68788b6c788c70788d74788e78788f7c78908078918478928878938c78949078959478969878979c7898a07899647c8b687c8c6c7c8d707c8e747c8f787c907c7c91807c92847c93887c948c7c95907c96947c97987c989c7c99a07c9a64808c68808d6c808e70808f7480907880917c80928080938480948880958c80969080979480989880999c809aa0809b64848d68848e6c848f7084907484917884927c84938084948484958884968c849790849894849998849a9c849ba0849c64888e68888f6c88907088917488927888937c88948088958488968888978c889890889994889a98889b9c889ca0889d648c8f688c906c8c91708c92748c93788c947c8c95808c96848c97888c988c8c99908c9a948c9b988c9c9c8c9da08c9e";
const JPG_RGB420_SIZE: (u32, u32) = (16, 16);

const JPG_RGB422_BYTES: &str = "ffd8ffe000104a46494600010100000100010000ffdb0043000302020302020303030304030304050805050404050a070706080c0a0c0c0b0a0b0b0d0e12100d0e110e0b0b1016101113141515150c0f171816141812141514ffdb00430103040405040509050509140d0b0d1414141414141414141414141414141414141414141414141414141414141414141414141414141414141414141414141414ffc00011080018002003012100021101031101ffc4001f0000010501010101010100000000000000000102030405060708090a0bffc400b5100002010303020403050504040000017d01020300041105122131410613516107227114328191a1082342b1c11552d1f02433627282090a161718191a25262728292a3435363738393a434445464748494a535455565758595a636465666768696a737475767778797a838485868788898a92939495969798999aa2a3a4a5a6a7a8a9aab2b3b4b5b6b7b8b9bac2c3c4c5c6c7c8c9cad2d3d4d5d6d7d8d9dae1e2e3e4e5e6e7e8e9eaf1f2f3f4f5f6f7f8f9faffc4001f0100030101010101010101010000000000000102030405060708090a0bffc400b51100020102040403040705040400010277000102031104052131061241510761711322328108144291a1b1c109233352f0156272d10a162434e125f11718191a262728292a35363738393a434445464748494a535455565758595a636465666768696a737475767778797a82838485868788898a92939495969798999aa2a3a4a5a6a7a8a9aab2b3b4b5b6b7b8b9bac2c3c4c5c6c7c8c9cad2d3d4d5d6d7d8d9dae2e3e4e5e6e7e8e9eaf2f3f4f5f6f7f8f9faffda000c03010002110311003f00f9aedb49e9f2d6adb693d3e5afd26554ebc16236352db49e9f2d6a5b693d38ae49553eff000588d8ad6da4f4f96b52db49e9c571caa9f8e60b11b1a96da4f4f96b56db49e9f2d724aa9f7d82c46c55b6d27a7cb5ab6da4f4f96b8e554fc730588d8d4b6d27a715a96da4f4f96b92554fbfc162363fffd9";
const JPG_RGB422_RGB: &str = "3c32783f327842327945327948327a4b327a4e327b51327b54327c57327c5a327d5d327d60327e63327e66327f69327f6c32806f32807232817532817832827b32827e32838132838432848732848a32858d32859032869332869632879932873c36783f367842367945367948367a4b367a4e367b51367b54367c57367c5a367d5d367d60367e63367e66367f69367f6c36806f36807236817536817836827b36827e36838136838436848736848a36858d36859036869336869636879936873c3a793f3a79423a7a453a7a483a7b4b3a7b4e3a7c513a7c543a7d573a7d5a3a7e5d3a7e603a7f633a7f663a80693a806c3a816f3a81723a82753a82783a837b3a837e3a84813a84843a85873a858a3a868d3a86903a87933a87963a88993a883c3e793f3e79423e7a453e7a483e7b4b3e7b4e3e7c513e7c543e7d573e7d5a3e7e5d3e7e603e7f633e7f663e80693e806c3e816f3e81723e82753e82783e837b3e837e3e84813e84843e85873e858a3e868d3e86903e87933e87963e88993e883c427a3f427a42427b45427b48427c4b427c4e427d51427d54427e57427e5a427f5d427f6042806342806642816942816c42826f42827242837542837842847b42847e42858142858442868742868a42878d42879042889342889642899942893c467a3f467a42467b45467b48467c4b467c4e467d51467d54467e57467e5a467f5d467f6046806346806646816946816c46826f46827246837546837846847b46847e46858146858446868746868a46878d46879046889346889646899946893c4a7b3f4a7b424a7c454a7c484a7d4b4a7d4e4a7e514a7e544a7f574a7f5a4a805d4a80604a81634a81664a82694a826c4a836f4a83724a84754a84784a857b4a857e4a86814a86844a87874a878a4a888d4a88904a89934a89964a8a994a8a3c4e7b3f4e7b424e7c454e7c484e7d4b4e7d4e4e7e514e7e544e7f574e7f5a4e805d4e80604e81634e81664e82694e826c4e836f4e83724e84754e84784e857b4e857e4e86814e86844e87874e878a4e888d4e88904e89934e89964e8a994e8a3c527c3f527c42527d45527d48527e4b527e4e527f51527f5452805752805a52815d52816052826352826652836952836c52846f52847252857552857852867b52867e52878152878452888752888a52898d528990528a93528a96528b99528b3c567c3f567c42567d45567d48567e4b567e4e567f51567f5456805756805a56815d56816056826356826656836956836c56846f56847256857556857856867b56867e56878156878456888756888a56898d568990568a93568a96568b99568b3c5a7d3f5a7d425a7e455a7e485a7f4b5a7f4e5a80515a80545a81575a815a5a825d5a82605a83635a83665a84695a846c5a856f5a85725a86755a86785a877b5a877e5a88815a88845a89875a898a5a8a8d5a8a905a8b935a8b965a8c995a8c3c5e7d3f5e7d425e7e455e7e485e7f4b5e7f4e5e80515e80545e81575e815a5e825d5e82605e83635e83665e84695e846c5e856f5e85725e86755e86785e877b5e877e5e88815e88845e89875e898a5e8a8d5e8a905e8b935e8b965e8c995e8c3c627e3f627e42627f45627f4862804b62804e62815162815462825762825a62835d62836062846362846662856962856c62866f62867262877562877862887b62887e628981628984628a87628a8a628b8d628b90628c93628c96628d99628d3c667e3f667e42667f45667f4866804b66804e66815166815466825766825a66835d66836066846366846666856966856c66866f66867266877566877866887b66887e668981668984668a87668a8a668b8d668b90668c93668c96668d99668d3c6a7f3f6a7f426a80456a80486a814b6a814e6a82516a82546a83576a835a6a845d6a84606a85636a85666a86696a866c6a876f6a87726a88756a88786a897b6a897e6a8a816a8a846a8b876a8b8a6a8c8d6a8c906a8d936a8d966a8e996a8e3c6e7f3f6e7f426e80456e80486e814b6e814e6e82516e82546e83576e835a6e845d6e84606e85636e85666e86696e866c6e876f6e87726e88756e88786e897b6e897e6e8a816e8a846e8b876e8b8a6e8c8d6e8c906e8d936e8d966e8e996e8e3c72803f72804272814572814872824b72824e72835172835472845772845a72855d72856072866372866672876972876c72886f728872728975728978728a7b728a7e728b81728b84728c87728c8a728d8d728d90728e93728e96728f99728f3c76803f76804276814576814876824b76824e76835176835476845776845a76855d76856076866376866676876976876c76886f768872768975768978768a7b768a7e768b81768b84768c87768c8a768d8d768d90768e93768e96768f99768f3c7a813f7a81427a82457a82487a834b7a834e7a84517a84547a85577a855a7a865d7a86607a87637a87667a88697a886c7a896f7a89727a8a757a8a787a8b7b7a8b7e7a8c817a8c847a8d877a8d8a7a8e8d7a8e907a8f937a8f967a90997a903c7e813f7e81427e82457e82487e834b7e834e7e84517e84547e85577e855a7e865d7e86607e87637e87667e88697e886c7e896f7e89727e8a757e8a787e8b7b7e8b7e7e8c817e8c847e8d877e8d8a7e8e8d7e8e907e8f937e8f967e90997e903c82823f82824282834582834882844b82844e82855182855482865782865a82875d82876082886382886682896982896c828a6f828a72828b75828b78828c7b828c7e828d81828d84828e87828e8a828f8d828f9082909382909682919982913c86823f86824286834586834886844b86844e86855186855486865786865a86875d86876086886386886686896986896c868a6f868a72868b75868b78868c7b868c7e868d81868d84868e87868e8a868f8d868f9086909386909686919986913c8a833f8a83428a84458a84488a854b8a854e8a86518a86548a87578a875a8a885d8a88608a89638a89668a8a698a8a6c8a8b6f8a8b728a8c758a8c788a8d7b8a8d7e8a8e818a8e848a8f878a8f8a8a908d8a90908a91938a91968a92998a923c8e833f8e83428e84458e84488e854b8e854e8e86518e86548e87578e875a8e885d8e88608e89638e89668e8a698e8a6c8e8b6f8e8b728e8c758e8c788e8d7b8e8d7e8e8e818e8e848e8f878e8f8a8e908d8e90908e91938e91968e92998e92";
const JPG_RGB422_SIZE: (u32, u32) = (32, 24);

const JPG_ODD420_BYTES: &str = "ffd8ffe000104a46494600010100000100010000ffdb0043000403030303020403030304040405060a06060505060c0809070a0e0c0f0e0e0c0d0d0f1116130f1015110d0d131a131517181919190f121b1d1b181d16181918ffdb0043010404040605060b06060b18100d101818181818181818181818181818181818181818181818181818181818181818181818181818181818181818181818181818ffc0001108000d001103012200021101031101ffc4001f0000010501010101010100000000000000000102030405060708090a0bffc400b5100002010303020403050504040000017d01020300041105122131410613516107227114328191a1082342b1c11552d1f02433627282090a161718191a25262728292a3435363738393a434445464748494a535455565758595a636465666768696a737475767778797a838485868788898a92939495969798999aa2a3a4a5a6a7a8a9aab2b3b4b5b6b7b8b9bac2c3c4c5c6c7c8c9cad2d3d4d5d6d7d8d9dae1e2e3e4e5e6e7e8e9eaf1f2f3f4f5f6f7f8f9faffc4001f0100030101010101010101010000000000000102030405060708090a0bffc400b51100020102040403040705040400010277000102031104052131061241510761711322328108144291a1b1c109233352f0156272d10a162434e125f11718191a262728292a35363738393a434445464748494a535455565758595a636465666768696a737475767778797a82838485868788898a92939495969798999aa2a3a4a5a6a7a8a9aab2b3b4b5b6b7b8b9bac2c3c4c5c6c7c8c9cad2d3d4d5d6d7d8d9dae2e3e4e5e6e7e8e9eaf2f3f4f5f6f7f8f9faffda000c03010002110311003f00c4834dff0066b52df4de9f2d6b5bda47c56a5bda47c57b3571ac32dcc5e873ff00d9bfecd15d67d923a2b9bebacfa2fed167ffd9";
const JPG_ODD420_RGB: &str = "645a96685a966c5a96705a97745a97785a977c5a98805a98845a98885a998c5a99905a99945a9a985a9a9c5a9aa05a9ba45a9b645f96685f966c5f96705f97745f97785f977c5f98805f98845f98885f998c5f99905f99945f9a985f9a9c5f9aa05f9ba45f9b6464966864966c64967064977464977864977c64988064988464988864998c649990649994649a98649a9c649aa0649ba4649b6469966869966c69967069977469977869977c69988069988469988869998c699990699994699a98699a9c699aa0699ba4699b646e96686e966c6e96706e97746e97786e977c6e98806e98846e98886e998c6e99906e99946e9a986e9a9c6e9aa06e9ba46e9b6473966873966c73967073977473977873977c73988073988473988873998c739990739994739a98739a9c739aa0739ba4739b6478966878966c78967078977478977878977c78988078988478988878998c789990789994789a98789a9c789aa0789ba4789b647d96687d966c7d96707d97747d97787d977c7d98807d98847d98887d998c7d99907d99947d9a987d9a9c7d9aa07d9ba47d9b6482966882966c82967082977482977882977c82988082988482988882998c829990829994829a98829a9c829aa0829ba4829b6487966887966c87967087977487977887977c87988087988487988887998c879990879994879a98879a9c879aa0879ba4879b648c96688c966c8c96708c97748c97788c977c8c98808c98848c98888c998c8c99908c99948c9a988c9a9c8c9aa08c9ba48c9b6491966891966c91967091977491977891977c91988091988491988891998c919990919994919a98919a9c919aa0919ba4919b6496966896966c96967096977496977896977c96988096988496988896998c969990969994969a98969a9c969aa0969ba4969b";
const JPG_ODD420_SIZE: (u32, u32) = (17, 13);

const JPG_SOLID_BYTES: &str = "ffd8ffe000104a46494600010100000100010000ffdb00430001010101010101010101010101010101010101010101010101010101010101010101010101010101010101010101010101010101010101010101010101010101ffdb00430101010101010101010101010101010101010101010101010101010101010101010101010101010101010101010101010101010101010101010101010101010101ffc00011080008000803011100021101031101ffc4001f0000010501010101010100000000000000000102030405060708090a0bffc400b5100002010303020403050504040000017d01020300041105122131410613516107227114328191a1082342b1c11552d1f02433627282090a161718191a25262728292a3435363738393a434445464748494a535455565758595a636465666768696a737475767778797a838485868788898a92939495969798999aa2a3a4a5a6a7a8a9aab2b3b4b5b6b7b8b9bac2c3c4c5c6c7c8c9cad2d3d4d5d6d7d8d9dae1e2e3e4e5e6e7e8e9eaf1f2f3f4f5f6f7f8f9faffc4001f0100030101010101010101010000000000000102030405060708090a0bffc400b51100020102040403040705040400010277000102031104052131061241510761711322328108144291a1b1c109233352f0156272d10a162434e125f11718191a262728292a35363738393a434445464748494a535455565758595a636465666768696a737475767778797a82838485868788898a92939495969798999aa2a3a4a5a6a7a8a9aab2b3b4b5b6b7b8b9bac2c3c4c5c6c7c8c9cad2d3d4d5d6d7d8d9dae2e3e4e5e6e7e8e9eaf2f3f4f5f6f7f8f9faffda000c03010002110311003f00fcbfae83fea00fffd9";
const JPG_SOLID_RGB: &str = "c81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5ac81e5a";
const JPG_SOLID_SIZE: (u32, u32) = (8, 8);

const WEBP_1X1_BYTES: &str = "524946461e000000574542505650384c110000002f000000100750913214a74e8188e87f0000";
const WEBP_1X1_RGBA: &str = "0c22384e";
const WEBP_1X1_SIZE: (u32, u32) = (1, 1);

const WEBP_GRAD8_BYTES: &str = "5249464638000000574542505650384c2b0000002f07c00110b93244f43f76e52f7ff43f0c64d2369552ff3a7b4dc1181002495bbced1ffc0938bff5b8de0300";
const WEBP_GRAD8_RGBA: &str = "000000ff200000f7400000ef600000e7800000dfa00000d7c00000cfe00000c7002000f7202004ef402008e760200cdf802010d7a02014cfc02018c7e0201cbf004000ef204008e7404010df604018d7804020cfa04028c7c04030bfe04038b7006000e720600cdf406018d7606024cf806030c7a0603cbfc06048b7e06054af008000df208010d7408020cf608030c7808040bfa08050b7c08060afe08070a700a000d720a014cf40a028c760a03cbf80a050b7a0a064afc0a078a7e0a08c9f00c000cf20c018c740c030bf60c048b780c060afa0c078a7c0c0909fe0c0a89700e000c720e01cbf40e038b760e054af80e070a7a0e08c9fc0e0a897e0e0c48f";
const WEBP_GRAD8_SIZE: (u32, u32) = (8, 8);

const WEBP_NOISE16_BYTES: &str = "5249464648040000574542505650384c3b0400002f0fc00310ff073900d8b451941a8e999999f936b8116eac1be326c127333306ed2ab5aaac014900c03252e38c6ddbc6d3e70b73da936d7beb94706ddb36f65c7efe62db46992aaf94574b9d2ead6dff36ce773feb22089834a31926bb263bcd88416099b5b601bcef258b882ab219f91dc14abf5e32d42237dbcadab84a38e5906a1495f74456150061d4c01fff3420d8affbf5c88317c32342239f89ce2fd0ec68658f0cc75533b46950e59b2961018c88992899721c410eac4f02d2da3b55b416d6a73a12a248fc5bb444f26fd025db36418bce1f0287a6df1097274659d87841ffb5a2fe3a15f7f34a3c03ef2d2bc54024dd038eb7155237fe2cf20fa64fc93015893aff4dfd8b82279b02fa3c8a0c37405068ce98de2cdbae468098fadf23e1fcb9ffa16f0a7e55dbf80baaf59aaeb9d07c23baf90f27c1e86089cd08c051d9758e1ee83bf57ca9418ae8c8a661757e683f95659f07a8d5fbf2ce7c4a8ca1c6bc64b4d118d107e648eef684b243346c9e8b2f559658c2fa2af45d9d6b48661182a836c120422d002f80f12c27a119175dcc4bccde08ea7b594ef8c5311154e3fb1c9729d86f90f7f549f440502ba33e95150d8c8d430b436d4687b6a4d71a1a8c8de751bc807a4f299d314ffc10bcf42408893b632a90ebf0c6ec403123263dfbd98de805a4c2463b21a7cf58975048bf2cd55ca0cec29087fe86f948e408b9995abde5ca8aff47e0c48d7d33b403a94b20fe9870741fa55a9f4c811e93ffe68d62e1fc053bb0d88d4d66d5693e0436a97674f6ccdc9ef6bd20723edcccff1732ca7ba727a8d4edc554ed1168340cff26f83cb22fffd6da27f71d47335518af6ef948f815f043c095bb0ed1bfcd47e9b62f8fe6edf280e67b4895ea7d824b48baaffc31250b12f3b5962924d7d5c776e870b3021bfc04a6d85607697c50a45dbda925cfa60e41170535660e2ec6e59d14a36e6d8e93465326c4f98dd5f3987a83f7b8e0f763c8adadd54dba570d90298abc75d59f564f96b72ef343215190fc4e3cf0d5a236ef61d698201006f3f17e6e3b88c4723a6192f2e342494c12ec76393ad1a77671e6ad83539ae562fa7623ff17ecdc6c7c28cffd696fde9cb0f3a20285000010b66ddbb66ddbb66ddbb66ddbb66ddbb63622fa1f5e4b34dd22c8e71cc1905f195c25f096d19244a5b2cc538a0ef3e55714a355204afc68036c41492c27ec7a0f310df1b646ce7c98db7de8de3d30f69b70edc98b82064cc66dfea0a4eebebca133b0058eff6652aab4047376785a380c65d7f8699d9a867ee9cffd9f2be3af9123b32a4d3747a90bd3fa1b3e10e4abad3be0ef13801f6421c76077b17bc05b3915870209cadf6f2e4e4f85a27fcd6397d872b7fb59357511dc0a83d2263cace2bfc21e94e11d6a56ae54d51a6158f436280181742f51c56745956b7943c412f7f529001624ba713f5deba8b8328c9c896e2d8d99e6a707508884bbd03ab9da408fb5c3f29ed642f96208d9cb93ea171848bdd4a600";
const WEBP_NOISE16_RGBA: &str = "a54dca002530bb006d132cffd6237b00d91e3f401fcb1940174494ff493c9d403460be00201e69ffdaa0eeffb9997f407c2999ffafe593003cd654804dfad70027a0ae80fee923008af221009ee491ffb10bec80563bfc006f934240cbc8fe0055e5cd8046dc8effb7c276402a5a4d407706f84086900240d6bda3401be9c8ffccc935ffcd1f61006ae15300ae1a34004d33ba00246ac04081b1baff3e3bf9fff5f79f004934af80f5520b40b94b0d802e85bb40b672a840637acd4066fcb6000e8ff18063b0e480ba29700074f0648068f700ffb02b3dff66f45bffaa2ccaffcd2b5140410e4dff4af2b340430a070047de63400e806c807ba684ff431fb5ffd7424d00e15d02405848f2001fa6f7001d7f61801532e70020e2a6408de7f4408467e540d53ec8ffa1257bff256c9b004fbb498046ef7000cbf9534052dcce80d764b6802fbb0980eae109ffa997200075352b808b145c8042d884ff4cfda7008e1d5dff25890800852a7100873ee800add58940167a384086195c409f9c6980e45b8a80098012000961f340e436ddffc99d6e40af6547ffb11b42002482dc401c2bc3807c9617ff5e5089ff0186ba80a57d11806fb65d00abc32aff8e667f002e872d40cc15c900999b77004fc7a6ff4c914a00db4708402b0f1540b835c0ff19097dff8701e9002f21f2802687784076ebfcff27f5930065274b80829b4400f61ff880326ffa8092edeeff3c669f00f20894ff27e689ff6b6b26004886b8408f39ba40fef8c9005101fbffcf9a48ffb0c0a100a900a680cb3d64009481be00c9c72780db8c1880341a92407f88df8061bfdb00cc682900d2e64680f8194140f1d4af80988285ff7a9af7ff3d5552006afe70ffaae6da40627c2e40af2ea340bc846700d3c4d340c08aad00ff8eb8406e2f8a40c4cce4ff9f0b4100d9f2fa0025c8efff7f3772404d37ea0014004040139b4180df3932009962c68072000580eb8ea140f3787e00d29d1c0063ffd7008374d98074fc1180d7b9ca4003952240fd669f4076ee71809737fd4072f8d5004ac91b400c48d4001e5ec9ffa0392840a8615eff109fc180a9e2560001288f00b3d73f40c2b69eff2c19f240bee46280baf20fff7ecf14ff11ed200083632080b98bab0086a28d8001210c4036f3eeff80dcfc40fe5d04804d78a780ebb92840c8517eff2111f68052da3500872b6a00d7ffe4407744d5ff783e96808f89be808565e0405f7d78409060a700ca807d4033ed120002f376ffbf1496403d19614026be5bff850336806f13bc804816688013680580d1be5e80276810fff720d000ca4f2e40cb8ad1809dd51a80b6d4d500ba64c8ff6803de40d83a2effbaeb5340071a48ff2dbd5740b29152402237c4ff659a4000f7a11bff2c5271ff64f25d4015cc50ffb73f4c40621513803cc7e980";
const WEBP_NOISE16_SIZE: (u32, u32) = (16, 16);

const WEBP_PALETTE4_BYTES: &str = "524946463c000000574542505650384c300000002f03c000101f20102078f0bf6a434890d0fdbf578100c188ff4b0282a2eb960bfce4a882408008b168ce84c688fec709";
const WEBP_PALETTE4_RGBA: &str = "ff0000ff00ff00ff0000ffff0a141e8000ff00ff0000ffff0a141e80ff0000ff0000ffff0a141e80ff0000ff00ff00ff0a141e80ff0000ff00ff00ff0000ffff";
const WEBP_PALETTE4_SIZE: (u32, u32) = (4, 4);

const WEBP_PALETTE16_BYTES: &str = "5249464640000000574542505650384c330000002f0fc003002770f1ff419985f98f34330341b64d32852b1ce00af7e79a4344ff5bb093ee90eea4954b6482542e910952b9442600";
const WEBP_PALETTE16_RGBA: &str = "00ff00ff78a521ff28e10bffa0872cff50c316ff00ff00ff78a521ff28e10bffa0872cff50c316ff00ff00ff78a521ff28e10bffa0872cff50c316ff00ff00ff50c316ff00ff00ff78a521ff28e10bffa0872cff50c316ff00ff00ff78a521ff28e10bffa0872cff50c316ff00ff00ff78a521ff28e10bffa0872cff50c316ffa0872cff50c316ff00ff00ff78a521ff28e10bffa0872cff50c316ff00ff00ff78a521ff28e10bffa0872cff50c316ff00ff00ff78a521ff28e10bffa0872cff28e10bffa0872cff50c316ff00ff00ff78a521ff28e10bffa0872cff50c316ff00ff00ff78a521ff28e10bffa0872cff50c316ff00ff00ff78a521ff28e10bff78a521ff28e10bffa0872cff50c316ff00ff00ff78a521ff28e10bffa0872cff50c316ff00ff00ff78a521ff28e10bffa0872cff50c316ff00ff00ff78a521ff00ff00ff78a521ff28e10bffa0872cff50c316ff00ff00ff78a521ff28e10bffa0872cff50c316ff00ff00ff78a521ff28e10bffa0872cff50c316ff00ff00ff50c316ff00ff00ff78a521ff28e10bffa0872cff50c316ff00ff00ff78a521ff28e10bffa0872cff50c316ff00ff00ff78a521ff28e10bffa0872cff50c316ffa0872cff50c316ff00ff00ff78a521ff28e10bffa0872cff50c316ff00ff00ff78a521ff28e10bffa0872cff50c316ff00ff00ff78a521ff28e10bffa0872cff28e10bffa0872cff50c316ff00ff00ff78a521ff28e10bffa0872cff50c316ff00ff00ff78a521ff28e10bffa0872cff50c316ff00ff00ff78a521ff28e10bff78a521ff28e10bffa0872cff50c316ff00ff00ff78a521ff28e10bffa0872cff50c316ff00ff00ff78a521ff28e10bffa0872cff50c316ff00ff00ff78a521ff00ff00ff78a521ff28e10bffa0872cff50c316ff00ff00ff78a521ff28e10bffa0872cff50c316ff00ff00ff78a521ff28e10bffa0872cff50c316ff00ff00ff50c316ff00ff00ff78a521ff28e10bffa0872cff50c316ff00ff00ff78a521ff28e10bffa0872cff50c316ff00ff00ff78a521ff28e10bffa0872cff50c316ffa0872cff50c316ff00ff00ff78a521ff28e10bffa0872cff50c316ff00ff00ff78a521ff28e10bffa0872cff50c316ff00ff00ff78a521ff28e10bffa0872cff28e10bffa0872cff50c316ff00ff00ff78a521ff28e10bffa0872cff50c316ff00ff00ff78a521ff28e10bffa0872cff50c316ff00ff00ff78a521ff28e10bff78a521ff28e10bffa0872cff50c316ff00ff00ff78a521ff28e10bffa0872cff50c316ff00ff00ff78a521ff28e10bffa0872cff50c316ff00ff00ff78a521ff00ff00ff78a521ff28e10bffa0872cff50c316ff00ff00ff78a521ff28e10bffa0872cff50c316ff00ff00ff78a521ff28e10bffa0872cff50c316ff00ff00ff";
const WEBP_PALETTE16_SIZE: (u32, u32) = (16, 16);

const WEBP_SMOOTH32_BYTES: &str = "5249464634000000574542505650384c270000002f1fc00700b98ce87f2c04024908fb03cf508801ef7f1478080908d1ffd7b23208111300d6de1b00";
const WEBP_SMOOTH32_RGBA: &str = "000000ff080004ff100008ff18000cff200010ff280014ff300018ff38001cff400020ff480024ff500028ff58002cff600030ff680034ff700038ff78003cff800040ff880044ff900048ff98004cffa00050ffa80054ffb00058ffb8005cffc00060ffc80064ffd00068ffd8006cffe00070ffe80074fff00078fff8007cff000804ff080808ff10080cff180810ff200814ff280818ff30081cff380820ff400824ff480828ff50082cff580830ff600834ff680838ff70083cff780840ff800844ff880848ff90084cff980850ffa00854ffa80858ffb0085cffb80860ffc00864ffc80868ffd0086cffd80870ffe00874ffe80878fff0087cfff80880ff001008ff08100cff101010ff181014ff201018ff28101cff301020ff381024ff401028ff48102cff501030ff581034ff601038ff68103cff701040ff781044ff801048ff88104cff901050ff981054ffa01058ffa8105cffb01060ffb81064ffc01068ffc8106cffd01070ffd81074ffe01078ffe8107cfff01080fff81084ff00180cff081810ff101814ff181818ff20181cff281820ff301824ff381828ff40182cff481830ff501834ff581838ff60183cff681840ff701844ff781848ff80184cff881850ff901854ff981858ffa0185cffa81860ffb01864ffb81868ffc0186cffc81870ffd01874ffd81878ffe0187cffe81880fff01884fff81888ff002010ff082014ff102018ff18201cff202020ff282024ff302028ff38202cff402030ff482034ff502038ff58203cff602040ff682044ff702048ff78204cff802050ff882054ff902058ff98205cffa02060ffa82064ffb02068ffb8206cffc02070ffc82074ffd02078ffd8207cffe02080ffe82084fff02088fff8208cff002814ff082818ff10281cff182820ff202824ff282828ff30282cff382830ff402834ff482838ff50283cff582840ff602844ff682848ff70284cff782850ff802854ff882858ff90285cff982860ffa02864ffa82868ffb0286cffb82870ffc02874ffc82878ffd0287cffd82880ffe02884ffe82888fff0288cfff82890ff003018ff08301cff103020ff183024ff203028ff28302cff303030ff383034ff403038ff48303cff503040ff583044ff603048ff68304cff703050ff783054ff803058ff88305cff903060ff983064ffa03068ffa8306cffb03070ffb83074ffc03078ffc8307cffd03080ffd83084ffe03088ffe8308cfff03090fff83094ff00381cff083820ff103824ff183828ff20382cff283830ff303834ff383838ff40383cff483840ff503844ff583848ff60384cff683850ff703854ff783858ff80385cff883860ff903864ff983868ffa0386cffa83870ffb03874ffb83878ffc0387cffc83880ffd03884ffd83888ffe0388cffe83890fff03894fff83898ff004020ff084024ff104028ff18402cff204030ff284034ff304038ff38403cff404040ff484044ff504048ff58404cff604050ff684054ff704058ff78405cff804060ff884064ff904068ff98406cffa04070ffa84074ffb04078ffb8407cffc04080ffc84084ffd04088ffd8408cffe04090ffe84094fff04098fff8409cff004824ff084828ff10482cff184830ff204834ff284838ff30483cff384840ff404844ff484848ff50484cff584850ff604854ff684858ff70485cff784860ff804864ff884868ff90486cff984870ffa04874ffa84878ffb0487cffb84880ffc04884ffc84888ffd0488cffd84890ffe04894ffe84898fff0489cfff848a0ff005028ff08502cff105030ff185034ff205038ff28503cff305040ff385044ff405048ff48504cff505050ff585054ff605058ff68505cff705060ff785064ff805068ff88506cff905070ff985074ffa05078ffa8507cffb05080ffb85084ffc05088ffc8508cffd05090ffd85094ffe05098ffe8509cfff050a0fff850a4ff00582cff085830ff105834ff185838ff20583cff285840ff305844ff385848ff40584cff485850ff505854ff585858ff60585cff685860ff705864ff785868ff80586cff885870ff905874ff985878ffa0587cffa85880ffb05884ffb85888ffc0588cffc85890ffd05894ffd85898ffe0589cffe858a0fff058a4fff858a8ff006030ff086034ff106038ff18603cff206040ff286044ff306048ff38604cff406050ff486054ff506058ff58605cff606060ff686064ff706068ff78606cff806070ff886074ff906078ff98607cffa06080ffa86084ffb06088ffb8608cffc06090ffc86094ffd06098ffd8609cffe060a0ffe860a4fff060a8fff860acff006834ff086838ff10683cff186840ff206844ff286848ff30684cff386850ff406854ff486858ff50685cff586860ff606864ff686868ff70686cff786870ff806874ff886878ff90687cff986880ffa06884ffa86888ffb0688cffb86890ffc06894ffc86898ffd0689cffd868a0ffe068a4ffe868a8fff068acfff868b0ff007038ff08703cff107040ff187044ff207048ff28704cff307050ff387054ff407058ff48705cff507060ff587064ff607068ff68706cff707070ff787074ff807078ff88707cff907080ff987084ffa07088ffa8708cffb07090ffb87094ffc07098ffc8709cffd070a0ffd870a4ffe070a8ffe870acfff070b0fff870b4ff00783cff087840ff107844ff187848ff20784cff287850ff307854ff387858ff40785cff487860ff507864ff587868ff60786cff687870ff707874ff787878ff80787cff887880ff907884ff987888ffa0788cffa87890ffb07894ffb87898ffc0789cffc878a0ffd078a4ffd878a8ffe078acffe878b0fff078b4fff878b8ff008040ff088044ff108048ff18804cff208050ff288054ff308058ff38805cff408060ff488064ff508068ff58806cff608070ff688074ff708078ff78807cff808080ff888084ff908088ff98808cffa08090ffa88094ffb08098ffb8809cffc080a0ffc880a4ffd080a8ffd880acffe080b0ffe880b4fff080b8fff880bcff008844ff088848ff10884cff188850ff208854ff288858ff30885cff388860ff408864ff488868ff50886cff588870ff608874ff688878ff70887cff788880ff808884ff888888ff90888cff988890ffa08894ffa88898ffb0889cffb888a0ffc088a4ffc888a8ffd088acffd888b0ffe088b4ffe888b8fff088bcfff888c0ff009048ff08904cff109050ff189054ff209058ff28905cff309060ff389064ff409068ff48906cff509070ff589074ff609078ff68907cff709080ff789084ff809088ff88908cff909090ff989094ffa09098ffa8909cffb090a0ffb890a4ffc090a8ffc890acffd090b0ffd890b4ffe090b8ffe890bcfff090c0fff890c4ff00984cff089850ff109854ff189858ff20985cff289860ff309864ff389868ff40986cff489870ff509874ff589878ff60987cff689880ff709884ff789888ff80988cff889890ff909894ff989898ffa0989cffa898a0ffb098a4ffb898a8ffc098acffc898b0ffd098b4ffd898b8ffe098bcffe898c0fff098c4fff898c8ff00a050ff08a054ff10a058ff18a05cff20a060ff28a064ff30a068ff38a06cff40a070ff48a074ff50a078ff58a07cff60a080ff68a084ff70a088ff78a08cff80a090ff88a094ff90a098ff98a09cffa0a0a0ffa8a0a4ffb0a0a8ffb8a0acffc0a0b0ffc8a0b4ffd0a0b8ffd8a0bcffe0a0c0ffe8a0c4fff0a0c8fff8a0ccff00a854ff08a858ff10a85cff18a860ff20a864ff28a868ff30a86cff38a870ff40a874ff48a878ff50a87cff58a880ff60a884ff68a888ff70a88cff78a890ff80a894ff88a898ff90a89cff98a8a0ffa0a8a4ffa8a8a8ffb0a8acffb8a8b0ffc0a8b4ffc8a8b8ffd0a8bcffd8a8c0ffe0a8c4ffe8a8c8fff0a8ccfff8a8d0ff00b058ff08b05cff10b060ff18b064ff20b068ff28b06cff30b070ff38b074ff40b078ff48b07cff50b080ff58b084ff60b088ff68b08cff70b090ff78b094ff80b098ff88b09cff90b0a0ff98b0a4ffa0b0a8ffa8b0acffb0b0b0ffb8b0b4ffc0b0b8ffc8b0bcffd0b0c0ffd8b0c4ffe0b0c8ffe8b0ccfff0b0d0fff8b0d4ff00b85cff08b860ff10b864ff18b868ff20b86cff28b870ff30b874ff38b878ff40b87cff48b880ff50b884ff58b888ff60b88cff68b890ff70b894ff78b898ff80b89cff88b8a0ff90b8a4ff98b8a8ffa0b8acffa8b8b0ffb0b8b4ffb8b8b8ffc0b8bcffc8b8c0ffd0b8c4ffd8b8c8ffe0b8ccffe8b8d0fff0b8d4fff8b8d8ff00c060ff08c064ff10c068ff18c06cff20c070ff28c074ff30c078ff38c07cff40c080ff48c084ff50c088ff58c08cff60c090ff68c094ff70c098ff78c09cff80c0a0ff88c0a4ff90c0a8ff98c0acffa0c0b0ffa8c0b4ffb0c0b8ffb8c0bcffc0c0c0ffc8c0c4ffd0c0c8ffd8c0ccffe0c0d0ffe8c0d4fff0c0d8fff8c0dcff00c864ff08c868ff10c86cff18c870ff20c874ff28c878ff30c87cff38c880ff40c884ff48c888ff50c88cff58c890ff60c894ff68c898ff70c89cff78c8a0ff80c8a4ff88c8a8ff90c8acff98c8b0ffa0c8b4ffa8c8b8ffb0c8bcffb8c8c0ffc0c8c4ffc8c8c8ffd0c8ccffd8c8d0ffe0c8d4ffe8c8d8fff0c8dcfff8c8e0ff00d068ff08d06cff10d070ff18d074ff20d078ff28d07cff30d080ff38d084ff40d088ff48d08cff50d090ff58d094ff60d098ff68d09cff70d0a0ff78d0a4ff80d0a8ff88d0acff90d0b0ff98d0b4ffa0d0b8ffa8d0bcffb0d0c0ffb8d0c4ffc0d0c8ffc8d0ccffd0d0d0ffd8d0d4ffe0d0d8ffe8d0dcfff0d0e0fff8d0e4ff00d86cff08d870ff10d874ff18d878ff20d87cff28d880ff30d884ff38d888ff40d88cff48d890ff50d894ff58d898ff60d89cff68d8a0ff70d8a4ff78d8a8ff80d8acff88d8b0ff90d8b4ff98d8b8ffa0d8bcffa8d8c0ffb0d8c4ffb8d8c8ffc0d8ccffc8d8d0ffd0d8d4ffd8d8d8ffe0d8dcffe8d8e0fff0d8e4fff8d8e8ff00e070ff08e074ff10e078ff18e07cff20e080ff28e084ff30e088ff38e08cff40e090ff48e094ff50e098ff58e09cff60e0a0ff68e0a4ff70e0a8ff78e0acff80e0b0ff88e0b4ff90e0b8ff98e0bcffa0e0c0ffa8e0c4ffb0e0c8ffb8e0ccffc0e0d0ffc8e0d4ffd0e0d8ffd8e0dcffe0e0e0ffe8e0e4fff0e0e8fff8e0ecff00e874ff08e878ff10e87cff18e880ff20e884ff28e888ff30e88cff38e890ff40e894ff48e898ff50e89cff58e8a0ff60e8a4ff68e8a8ff70e8acff78e8b0ff80e8b4ff88e8b8ff90e8bcff98e8c0ffa0e8c4ffa8e8c8ffb0e8ccffb8e8d0ffc0e8d4ffc8e8d8ffd0e8dcffd8e8e0ffe0e8e4ffe8e8e8fff0e8ecfff8e8f0ff00f078ff08f07cff10f080ff18f084ff20f088ff28f08cff30f090ff38f094ff40f098ff48f09cff50f0a0ff58f0a4ff60f0a8ff68f0acff70f0b0ff78f0b4ff80f0b8ff88f0bcff90f0c0ff98f0c4ffa0f0c8ffa8f0ccffb0f0d0ffb8f0d4ffc0f0d8ffc8f0dcffd0f0e0ffd8f0e4ffe0f0e8ffe8f0ecfff0f0f0fff8f0f4ff00f87cff08f880ff10f884ff18f888ff20f88cff28f890ff30f894ff38f898ff40f89cff48f8a0ff50f8a4ff58f8a8ff60f8acff68f8b0ff70f8b4ff78f8b8ff80f8bcff88f8c0ff90f8c4ff98f8c8ffa0f8ccffa8f8d0ffb0f8d4ffb8f8d8ffc0f8dcffc8f8e0ffd0f8e4ffd8f8e8ffe0f8ecffe8f8f0fff0f8f4fff8f8f8ff";
const WEBP_SMOOTH32_SIZE: (u32, u32) = (32, 32);

const WEBP_LOSSY8_BYTES: &str = "524946463a00000057454250565038202e000000d001009d012a0800080002003425a00274ba01f80003b000fec4efff9b02b9ae7e96fff6777e8cdfa777f7be0000";
const WEBP_LOSSY8_RGBA: &str = "0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff0ac81eff";
const WEBP_LOSSY8_SIZE: (u32, u32) = (8, 8);

const JPG_RESTART_BYTES: &str = "ffd8ffdb0043000201010101010201010102020202020403020202020504040304060506060605060606070908060709070606080b08090a0a0a0a0a06080b0c0b0a0c090a0a0affc400d20000010501010101010100000000000000000102030405060708090a0b100002010303020403050504040000017d01020300041105122131410613516107227114328191a1082342b1c11552d1f02433627282090a161718191a25262728292a3435363738393a434445464748494a535455565758595a636465666768696a737475767778797a838485868788898a92939495969798999aa2a3a4a5a6a7a8a9aab2b3b4b5b6b7b8b9bac2c3c4c5c6c7c8c9cad2d3d4d5d6d7d8d9dae1e2e3e4e5e6e7e8e9eaf1f2f3f4f5f6f7f8f9faffc0000b080010001001011100ffdd00040001ffda0008010100003f002bffd02bffd12bffd22bffd9";
const JPG_RESTART_RGB: &str = "808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080808080";
const JPG_RESTART_SIZE: (u32, u32) = (16, 16);

const WEBP_NOISE47X2_BYTES: &str = "52494646a6010000574542505650384c990100002f2e400010ef0245000082d1bc25eb016b6b36a36d7bcdde25fbaeda68d76ce301b66deb258e1b4952e47041f7f0cc6bf7f8a0080040c0b966db6a4ebeeb4ab68dac64cdf6f6002735a6257b8bb6cd30ff911e10d5912493505943c9cc1b1daebbf496f5feac347a95bb4f4c1b96790c514b46553093248b5836a75d2c85d8a90023828040df4ec9258bccffd4604b9a62c86a5b3239ac3f9af48e2eb320f518ee15f53f109934fe46a512296b2aa613682db9a79eb7ce19af5caf69d0c779748b60a1f253c46edb96c18f47fc3fa80900c44673d7d5a39135e15150b430b3894323ce625433fbb52ca0ae7c37b056ec3fa78473d71802dc8d6b18472231894320e9d4a9d70b4af6200beedf463b8cf3c28d9339e6fd483f4e7dac5f2374789a5825b3d1c299663091202f855f9d0ca259ba566db847d21c4828c1410000642b68b66ddcb66ddb8ce87f08309569375bd9e3e7bd4b5a834a74a99566c3e0722b871e9d9ff4ed454ebe8beb2b3eed35d04e6cbe5d310a542bf07fb6aba74ee6188bd7134f9f0408e4f7da44ce45ee007ef723d791d2d587a10200";
const WEBP_NOISE47X2_RGBA: &str = "4cb05b0018c6b0003bf5d300a63ca3000d159eff0cba8cff0cbf16ffab2cf300844019fff56b0bffe1a940ff725254ff973b770062a41b00251e6efff4070e007a6da20065a90cff59ef9e00bdf21b0055c912ff31c233ff73ae8f009b394dffb1a1e7ffd7977700761c8b006f16ad003cb8b300af01dc004db811ff20807aff64796d005a68c3ffacceae0050460400bf6198ff4ee6bd006c5e8fffa62660ff3282de0055163aff14e873ff0902e6ff26d71e000f7038ff7b9edc005930bcff717bedff6734fdff43c0330051820b001044a000fcab2a00af1317004af28800fbbef9ff4575b1001351deff5c389a009825c6008e92fbff5ff8d5004d02b1ff29bbee0080b56000059470ff8b39b900c7f095ff707afc00398605000a740a0036037100233b9900fbb0bfffdf5624ff6e819cff771eaa009a85f5ffb50a4b004a31c90077ea2bff0efb7300f83e9dff72b2afff489cdeff6de35a006b5566004f40f6009f857a00f4950e00c2b4afff5c86bb0054787e00";
const WEBP_NOISE47X2_SIZE: (u32, u32) = (47, 2);

const WEBP_PALETTE2X33_BYTES: &str = "5249464648000000574542505650384c3b0000002f0100080017202448fe278699fd2610488cb29f603181402290fb9673cc7fc8de02056ddbb0a1fda58de87fa0dcf36442a8c29585c532be19e70000";
const WEBP_PALETTE2X33_RGBA: &str = "b58f0cffa62f81ff785af2ffa62f81ff785af2ffb58f0cff785af2ff785af2ffa62f81ff785af2ffa62f81ffa62f81ffb58f0cff785af2ff785af2ffb58f0cff785af2ffb58f0cffb58f0cffa62f81ffb58f0cffa62f81ffb58f0cffb58f0cff785af2ffa62f81ffa62f81ffb58f0cffb58f0cffb58f0cffa62f81ffa62f81ffa62f81ffb58f0cff785af2ffb58f0cffa62f81ffb58f0cffb58f0cffa62f81ffa62f81ffa62f81ff785af2ffa62f81ffb58f0cffa62f81ff785af2ff785af2ffb58f0cffa62f81ffb58f0cff785af2ffa62f81ffa62f81ffa62f81ff785af2ffb58f0cff785af2ffb58f0cff785af2ffa62f81ffa62f81ff785af2ffb58f0cffb58f0cff785af2ff";
const WEBP_PALETTE2X33_SIZE: (u32, u32) = (2, 33);

const WEBP_GRADIENT42X13_BYTES: &str = "524946465a000000574542505650384c4e0000002f29000310b93244f43f36e35ffee87f04b56ddb305cf3ffd101fa3a078ada467273ebeb47a2be6e92c9266dccd49e4294ba0250d7db280af115a001e0281954003c353713b000400526e0803400";
const WEBP_GRADIENT42X13_RGBA: &str = "000000c8070000c80e0000c8150000c81c0000c8230000c82a0000c8310000c8380000c83f0000c8460000c84d0000c8540000c85b0000c8620000c8690000c8700000c8770000c87e0000c8850000c88c0000c8930000c89a0000c8a10000c8a80000c8af0000c8b60000c8bd0000c8c40000c8cb0000c8d20000c8d90000c8e00000c8e70000c8ee0000c8f50000c8fc0000c8030000c80a0000c8110000c8180000c81f0000c8000900c8070901c80e0902c8150903c81c0904c8230905c82a0906c8310907c8380908c83f0909c846090ac84d090bc854090cc85b090dc862090ec869090fc8700910c8770911c87e0912c8850913c88c0914c8930915c89a0916c8a10917c8a80918c8af0919c8b6091ac8bd091bc8c4091cc8cb091dc8d2091ec8d9091fc8e00920c8e70921c8ee0922c8f50923c8fc0924c8030925c80a0926c8110927c8180928c81f0929c8001200c8071202c80e1204c8151206c81c1208c823120ac82a120cc831120ec8381210c83f1212c8461214c84d1216c8541218c85b121ac862121cc869121ec8701220c8771222c87e1224c8851226c88c1228c893122ac89a122cc8a1122ec8a81230c8af1232c8b61234c8bd1236c8c41238c8cb123ac8d2123cc8d9123ec8e01240c8e71242c8ee1244c8f51246c8fc1248c803124ac80a124cc811124ec8181250c81f1252c8001b00c8071b03c80e1b06c8151b09c81c1b0cc8231b0fc82a1b12c8311b15c8381b18c83f1b1bc8461b1ec84d1b21c8541b24c85b1b27c8621b2ac8691b2dc8701b30c8771b33c87e1b36c8851b39c88c1b3cc8931b3fc89a1b42c8a11b45c8a81b48c8af1b4bc8b61b4ec8bd1b51c8c41b54c8cb1b57c8d21b5ac8d91b5dc8e01b60c8e71b63c8ee1b66c8f51b69c8fc1b6cc8031b6fc80a1b72c8111b75c8181b78c81f1b7bc8002400c8072404c80e2408c815240cc81c2410c8232414c82a2418c831241cc8382420c83f2424c8462428c84d242cc8542430c85b2434c8622438c869243cc8702440c8772444c87e2448c885244cc88c2450c8932454c89a2458c8a1245cc8a82460c8af2464c8b62468c8bd246cc8c42470c8cb2474c8d22478c8d9247cc8e02480c8e72484c8ee2488c8f5248cc8fc2490c8032494c80a2498c811249cc81824a0c81f24a4c8002d00c8072d05c80e2d0ac8152d0fc81c2d14c8232d19c82a2d1ec8312d23c8382d28c83f2d2dc8462d32c84d2d37c8542d3cc85b2d41c8622d46c8692d4bc8702d50c8772d55c87e2d5ac8852d5fc88c2d64c8932d69c89a2d6ec8a12d73c8a82d78c8af2d7dc8b62d82c8bd2d87c8c42d8cc8cb2d91c8d22d96c8d92d9bc8e02da0c8e72da5c8ee2daac8f52dafc8fc2db4c8032db9c80a2dbec8112dc3c8182dc8c81f2dcdc8003600c8073606c80e360cc8153612c81c3618c823361ec82a3624c831362ac8383630c83f3636c846363cc84d3642c8543648c85b364ec8623654c869365ac8703660c8773666c87e366cc8853672c88c3678c893367ec89a3684c8a1368ac8a83690c8af3696c8b6369cc8bd36a2c8c436a8c8cb36aec8d236b4c8d936bac8e036c0c8e736c6c8ee36ccc8f536d2c8fc36d8c80336dec80a36e4c81136eac81836f0c81f36f6c8003f00c8073f07c80e3f0ec8153f15c81c3f1cc8233f23c82a3f2ac8313f31c8383f38c83f3f3fc8463f46c84d3f4dc8543f54c85b3f5bc8623f62c8693f69c8703f70c8773f77c87e3f7ec8853f85c88c3f8cc8933f93c89a3f9ac8a13fa1c8a83fa8c8af3fafc8b63fb6c8bd3fbdc8c43fc4c8cb3fcbc8d23fd2c8d93fd9c8e03fe0c8e73fe7c8ee3feec8f53ff5c8fc3ffcc8033f03c80a3f0ac8113f11c8183f18c81f3f1fc8004800c8074808c80e4810c8154818c81c4820c8234828c82a4830c8314838c8384840c83f4848c8464850c84d4858c8544860c85b4868c8624870c8694878c8704880c8774888c87e4890c8854898c88c48a0c89348a8c89a48b0c8a148b8c8a848c0c8af48c8c8b648d0c8bd48d8c8c448e0c8cb48e8c8d248f0c8d948f8c8e04800c8e74808c8ee4810c8f54818c8fc4820c8034828c80a4830c8114838c8184840c81f4848c8005100c8075109c80e5112c815511bc81c5124c823512dc82a5136c831513fc8385148c83f5151c846515ac84d5163c854516cc85b5175c862517ec8695187c8705190c8775199c87e51a2c88551abc88c51b4c89351bdc89a51c6c8a151cfc8a851d8c8af51e1c8b651eac8bd51f3c8c451fcc8cb5105c8d2510ec8d95117c8e05120c8e75129c8ee5132c8f5513bc8fc5144c803514dc80a5156c811515fc8185168c81f5171c8005a00c8075a0ac80e5a14c8155a1ec81c5a28c8235a32c82a5a3cc8315a46c8385a50c83f5a5ac8465a64c84d5a6ec8545a78c85b5a82c8625a8cc8695a96c8705aa0c8775aaac87e5ab4c8855abec88c5ac8c8935ad2c89a5adcc8a15ae6c8a85af0c8af5afac8b65a04c8bd5a0ec8c45a18c8cb5a22c8d25a2cc8d95a36c8e05a40c8e75a4ac8ee5a54c8f55a5ec8fc5a68c8035a72c80a5a7cc8115a86c8185a90c81f5a9ac8006300c807630bc80e6316c8156321c81c632cc8236337c82a6342c831634dc8386358c83f6363c846636ec84d6379c8546384c85b638fc862639ac86963a5c87063b0c87763bbc87e63c6c88563d1c88c63dcc89363e7c89a63f2c8a163fdc8a86308c8af6313c8b6631ec8bd6329c8c46334c8cb633fc8d2634ac8d96355c8e06360c8e7636bc8ee6376c8f56381c8fc638cc8036397c80a63a2c81163adc81863b8c81f63c3c8006c00c8076c0cc80e6c18c8156c24c81c6c30c8236c3cc82a6c48c8316c54c8386c60c83f6c6cc8466c78c84d6c84c8546c90c85b6c9cc8626ca8c8696cb4c8706cc0c8776cccc87e6cd8c8856ce4c88c6cf0c8936cfcc89a6c08c8a16c14c8a86c20c8af6c2cc8b66c38c8bd6c44c8c46c50c8cb6c5cc8d26c68c8d96c74c8e06c80c8e76c8cc8ee6c98c8f56ca4c8fc6cb0c8036cbcc80a6cc8c8116cd4c8186ce0c81f6cecc8";
const WEBP_GRADIENT42X13_SIZE: (u32, u32) = (42, 13);
