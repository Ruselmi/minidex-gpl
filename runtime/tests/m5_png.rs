// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::surface::{Rgb, Surface};
use std::path::PathBuf;
use std::process::Command;

fn layout_apk() -> String {
    format!("{}/tests/fixtures/layout_demo.apk", env!("CARGO_MANIFEST_DIR"))
}

fn temp_snapshot(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!(
        "minidex-m5-png-{}-{tag}-{nanos}.png",
        std::process::id()
    ))
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= byte as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    let mut a = 1u32;
    let mut b = 0u32;
    for &byte in data {
        a = (a + byte as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

struct Chunk {
    kind: String,
    data: Vec<u8>,
}

fn parse_chunks(png: &[u8]) -> Vec<Chunk> {
    assert_eq!(
        &png[..8],
        &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A],
        "bad PNG signature"
    );
    let mut chunks = Vec::new();
    let mut pos = 8;
    while pos < png.len() {
        assert!(pos + 12 <= png.len(), "truncated chunk header at {pos}");
        let len = u32::from_be_bytes(png[pos..pos + 4].try_into().unwrap()) as usize;
        let kind = String::from_utf8(png[pos + 4..pos + 8].to_vec()).unwrap();
        let body_start = pos + 8;
        assert!(body_start + len + 4 <= png.len(), "truncated chunk {kind}");
        let body = &png[body_start..body_start + len];
        let stored = u32::from_be_bytes(
            png[body_start + len..body_start + len + 4]
                .try_into()
                .unwrap(),
        );
        let computed = crc32(&png[pos + 4..body_start + len]);
        assert_eq!(stored, computed, "bad CRC32 on chunk {kind}");
        chunks.push(Chunk {
            kind,
            data: body.to_vec(),
        });
        pos = body_start + len + 4;
    }
    assert_eq!(pos, png.len());
    chunks
}

/// Minimal zlib decoder that only understands stored DEFLATE blocks.
fn inflate_stored(z: &[u8]) -> Vec<u8> {
    assert!(z.len() >= 2, "zlib stream too short");
    assert_eq!(z[0] & 0x0F, 8, "zlib CM must be deflate");
    assert_eq!((z[0] >> 4) & 0x0F, 7, "zlib window must be 32K");
    assert_eq!(
        ((z[0] as u16) << 8 | z[1] as u16) % 31,
        0,
        "zlib header check failed"
    );
    assert_eq!(z[1] & 0x20, 0, "FDICT is not expected");
    let mut pos = 2;
    let mut out = Vec::new();
    loop {
        let hdr = *z.get(pos).expect("deflate block header");
        pos += 1;
        let btype = (hdr >> 1) & 0x03;
        assert_eq!(btype, 0, "test decoder only handles stored blocks");
        let len = u16::from_le_bytes([z[pos], z[pos + 1]]) as usize;
        let nlen = u16::from_le_bytes([z[pos + 2], z[pos + 3]]) as usize;
        pos += 4;
        assert_eq!(len, !nlen & 0xFFFF, "NLEN mismatch");
        out.extend_from_slice(&z[pos..pos + len]);
        pos += len;
        if hdr & 0x01 == 1 {
            break;
        }
    }
    assert_eq!(pos + 4, z.len(), "trailing bytes after deflate stream");
    let stored = u32::from_be_bytes(z[pos..pos + 4].try_into().unwrap());
    assert_eq!(stored, adler32(&out), "Adler32 mismatch");
    out
}

struct PngImage {
    width: u32,
    height: u32,
    raw: Vec<u8>,
    pixels: Vec<u8>,
}

fn decode_png(png: &[u8]) -> PngImage {
    let chunks = parse_chunks(png);
    assert_eq!(chunks[0].kind, "IHDR", "first chunk must be IHDR");
    assert_eq!(chunks.last().unwrap().kind, "IEND", "last chunk must be IEND");
    assert!(chunks.last().unwrap().data.is_empty(), "IEND must be empty");
    let ihdr = &chunks[0].data;
    assert_eq!(ihdr.len(), 13, "IHDR length must be 13");
    let width = u32::from_be_bytes(ihdr[0..4].try_into().unwrap());
    let height = u32::from_be_bytes(ihdr[4..8].try_into().unwrap());
    assert_eq!(ihdr[8], 8, "bit depth must be 8");
    assert_eq!(ihdr[9], 2, "color type must be truecolor (2)");
    assert_eq!(ihdr[10], 0, "compression method must be 0");
    assert_eq!(ihdr[11], 0, "filter method must be 0");
    assert_eq!(ihdr[12], 0, "interlace method must be 0");
    let idat: Vec<u8> = chunks
        .iter()
        .filter(|c| c.kind == "IDAT")
        .flat_map(|c| c.data.iter().copied())
        .collect();
    assert!(!idat.is_empty(), "no IDAT data");
    let raw = inflate_stored(&idat);
    let row_bytes = (width as usize) * 3 + 1;
    assert_eq!(raw.len(), row_bytes * height as usize, "decompressed size");
    let mut pixels = Vec::with_capacity((width as usize) * (height as usize) * 3);
    for y in 0..height as usize {
        let row = &raw[y * row_bytes..(y + 1) * row_bytes];
        assert_eq!(row[0], 0, "expected filter type 0 on row {y}");
        pixels.extend_from_slice(&row[1..]);
    }
    PngImage {
        width,
        height,
        raw,
        pixels,
    }
}

#[test]
fn apkrun_snapshot_writes_valid_png() {
    let path = temp_snapshot("cli");
    let out = Command::new(env!("CARGO_BIN_EXE_apkrun"))
        .args([
            &layout_apk(),
            "--snapshot",
            path.to_str().unwrap(),
            "--width",
            "240",
            "--height",
            "160",
        ])
        .output()
        .expect("spawn apkrun");
    assert!(out.status.success(), "status: {:?}", out.status);
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(
        stdout.contains(path.to_str().unwrap()),
        "snapshot path not printed: {stdout}"
    );
    let data = std::fs::read(&path).expect("snapshot file exists");
    let _ = std::fs::remove_file(&path);

    let img = decode_png(&data);
    assert_eq!((img.width, img.height), (240, 160));
    assert_eq!(img.raw.len(), 160 * (240 * 3 + 1));

    // The rendered view tree is not a flat color.
    let first = &img.pixels[..3];
    assert!(
        img.pixels.chunks_exact(3).any(|px| px != first),
        "rendered PNG is a single flat color"
    );
}

#[test]
fn apkrun_snapshot_png_default_size_is_480x800() {
    let path = temp_snapshot("default");
    let out = Command::new(env!("CARGO_BIN_EXE_apkrun"))
        .args([&layout_apk(), "--snapshot", path.to_str().unwrap()])
        .output()
        .expect("spawn apkrun");
    assert!(out.status.success(), "status: {:?}", out.status);
    let data = std::fs::read(&path).expect("snapshot file exists");
    let _ = std::fs::remove_file(&path);
    let img = decode_png(&data);
    assert_eq!((img.width, img.height), (480, 800));
    assert_eq!(img.raw.len(), 800 * (480 * 3 + 1));
}

#[test]
fn apkrun_snapshot_keeps_bmp_and_ppm_extensions() {
    let bmp_path = temp_snapshot("bmp").with_extension("bmp");
    let out = Command::new(env!("CARGO_BIN_EXE_apkrun"))
        .args([
            &layout_apk(),
            "--snapshot",
            bmp_path.to_str().unwrap(),
            "--width",
            "120",
            "--height",
            "80",
        ])
        .output()
        .expect("spawn apkrun");
    assert!(out.status.success(), "status: {:?}", out.status);
    let bmp = std::fs::read(&bmp_path).expect("bmp exists");
    let _ = std::fs::remove_file(&bmp_path);
    assert_eq!(&bmp[..2], b"BM");

    let ppm_path = temp_snapshot("ppm").with_extension("ppm");
    let out = Command::new(env!("CARGO_BIN_EXE_apkrun"))
        .args([
            &layout_apk(),
            "--snapshot",
            ppm_path.to_str().unwrap(),
            "--width",
            "120",
            "--height",
            "80",
        ])
        .output()
        .expect("spawn apkrun");
    assert!(out.status.success(), "status: {:?}", out.status);
    let ppm = std::fs::read(&ppm_path).expect("ppm exists");
    let _ = std::fs::remove_file(&ppm_path);
    assert_eq!(&ppm[..2], b"P6");
}

#[test]
fn surface_to_png_round_trips_small_surface() {
    let mut surface = Surface::new(3, 2, Rgb::new(0x10, 0x20, 0x30));
    surface.fill_rect(1, 0, 1, 1, Rgb::new(0xFF, 0x00, 0x00));
    surface.fill_rect(2, 1, 1, 1, Rgb::new(0x00, 0xFF, 0x00));
    let expected = surface.pixels.clone();

    let png = surface.to_png();
    let img = decode_png(&png);
    assert_eq!((img.width, img.height), (3, 2));
    assert_eq!(img.raw.len(), 2 * (3 * 3 + 1));
    assert_eq!(img.pixels, expected);
    assert_eq!(
        &img.pixels[..9],
        &[0x10, 0x20, 0x30, 0xFF, 0x00, 0x00, 0x10, 0x20, 0x30]
    );
    assert_eq!(
        &img.pixels[9..18],
        &[0x10, 0x20, 0x30, 0x10, 0x20, 0x30, 0x00, 0xFF, 0x00]
    );
}

#[test]
fn surface_to_png_handles_multiple_stored_blocks() {
    // 200x200 RGB needs 200*(200*3+1) = 120,200 raw bytes, which exceeds the
    // 65,535-byte stored block limit and forces a multi-block stream.
    let surface = Surface::new(200, 200, Rgb::new(0x7F, 0x80, 0x81));
    assert!(surface.pixels.len() > 65535);
    let png = surface.to_png();
    let img = decode_png(&png);
    assert_eq!((img.width, img.height), (200, 200));
    assert_eq!(img.raw.len(), 200 * (200 * 3 + 1));
    assert_eq!(img.pixels, surface.pixels);
}
