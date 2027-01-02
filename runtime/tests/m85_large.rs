// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests for the scalable APK/ZIP reader (`m85_large`).

use minidex_runtime::m85_large::{
    LargeZip, ZipError, METHOD_DEFLATE, METHOD_DEFLATE64, METHOD_STORED,
};
use std::fs::File;
use std::io::{self, Cursor, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use zip::write::SimpleFileOptions;
use zip::CompressionMethod;

static TEMP_COUNTER: AtomicU32 = AtomicU32::new(0);

fn temp_path(tag: &str) -> PathBuf {
    let n = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "m85_large_{}_{}_{}.zip",
        std::process::id(),
        tag,
        n
    ))
}

fn build_zip_file(path: &Path, entries: &[(&str, &[u8], CompressionMethod)]) -> io::Result<()> {
    let file = File::create(path)?;
    let mut writer = zip::ZipWriter::new(file);
    for (name, data, method) in entries {
        let opts = SimpleFileOptions::default().compression_method(*method);
        writer
            .start_file(*name, opts)
            .map_err(|e| io::Error::new(io::ErrorKind::Other, e))?;
        writer.write_all(data)?;
    }
    writer
        .finish()
        .map_err(|e| io::Error::new(io::ErrorKind::Other, e))?;
    Ok(())
}

fn load_file(path: &Path) -> Vec<u8> {
    let mut f = File::open(path).unwrap();
    let mut buf = Vec::new();
    f.read_to_end(&mut buf).unwrap();
    buf
}

fn big_pattern(len: usize) -> Vec<u8> {
    let mut data = vec![0u8; len];
    let mut x: u32 = 0x1234_5678;
    for (i, b) in data.iter_mut().enumerate() {
        if (i / 512) % 4 == 1 {
            *b = (i / 512) as u8;
        } else {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            *b = x as u8;
        }
    }
    data
}

fn text_pattern(len: usize) -> Vec<u8> {
    let phrase = b"The quick brown fox jumps over the lazy dog. 0123456789\n";
    let mut data = Vec::with_capacity(len);
    while data.len() < len {
        data.extend_from_slice(phrase);
    }
    data.truncate(len);
    data
}

fn random_pattern(len: usize) -> Vec<u8> {
    let mut data = vec![0u8; len];
    let mut x: u32 = 0xDEAD_BEEF;
    for b in data.iter_mut() {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        *b = x as u8;
    }
    data
}

fn stream_all<R: Read + Seek>(archive: &mut LargeZip<R>, name: &str, chunk: usize) -> io::Result<Vec<u8>> {
    let mut reader = archive
        .open_entry(name)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
    let mut out = Vec::new();
    let mut buf = vec![0u8; chunk];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        out.extend_from_slice(&buf[..n]);
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Synthetic raw ZIP builder (for ZIP64 and malformed/edge cases)
// ---------------------------------------------------------------------------

fn crc32(data: &[u8]) -> u32 {
    let mut c: u32 = 0xFFFF_FFFF;
    for &b in data {
        c ^= b as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
    }
    !c
}

fn push16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_le_bytes());
}
fn push32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}
fn push64(out: &mut Vec<u8>, v: u64) {
    out.extend_from_slice(&v.to_le_bytes());
}

struct RawEntry<'a> {
    name: &'a str,
    data: &'a [u8],
    method: u16,
    flags: u16,
    crc_override: Option<u32>,
}

fn raw_entry<'a>(name: &'a str, data: &'a [u8]) -> RawEntry<'a> {
    RawEntry {
        name,
        data,
        method: METHOD_STORED,
        flags: 0,
        crc_override: None,
    }
}

fn build_raw_zip(entries: &[RawEntry<'_>], zip64: bool) -> Vec<u8> {
    let mut out = Vec::new();
    let mut cd_rows = Vec::new();
    for entry in entries {
        let local_offset = out.len() as u64;
        let crc = entry.crc_override.unwrap_or_else(|| crc32(entry.data));
        let len = entry.data.len() as u32;
        push32(&mut out, 0x0403_4b50);
        push16(&mut out, 45);
        push16(&mut out, entry.flags);
        push16(&mut out, entry.method);
        push16(&mut out, 0);
        push16(&mut out, 0);
        push32(&mut out, crc);
        push32(&mut out, len);
        push32(&mut out, len);
        push16(&mut out, entry.name.len() as u16);
        push16(&mut out, 0);
        out.extend_from_slice(entry.name.as_bytes());
        out.extend_from_slice(entry.data);
        cd_rows.push((entry, local_offset, crc));
    }
    let cd_offset = out.len() as u64;
    for (entry, local_offset, crc) in &cd_rows {
        let len = entry.data.len() as u64;
        push32(&mut out, 0x0201_4b50);
        push16(&mut out, 45);
        push16(&mut out, 45);
        push16(&mut out, entry.flags);
        push16(&mut out, entry.method);
        push16(&mut out, 0);
        push16(&mut out, 0);
        push32(&mut out, *crc);
        if zip64 {
            push32(&mut out, 0xFFFF_FFFF);
            push32(&mut out, 0xFFFF_FFFF);
        } else {
            push32(&mut out, len as u32);
            push32(&mut out, len as u32);
        }
        push16(&mut out, entry.name.len() as u16);
        push16(&mut out, if zip64 { 28 } else { 0 });
        push16(&mut out, 0);
        push16(&mut out, 0);
        push16(&mut out, 0);
        push32(&mut out, 0);
        if zip64 {
            push32(&mut out, 0xFFFF_FFFF);
        } else {
            push32(&mut out, *local_offset as u32);
        }
        out.extend_from_slice(entry.name.as_bytes());
        if zip64 {
            push16(&mut out, 0x0001);
            push16(&mut out, 24);
            push64(&mut out, len);
            push64(&mut out, len);
            push64(&mut out, *local_offset);
        }
    }
    let cd_size = out.len() as u64 - cd_offset;
    let count = entries.len() as u64;
    if zip64 {
        let z64_offset = out.len() as u64;
        push32(&mut out, 0x0606_4b50);
        push64(&mut out, 44);
        push16(&mut out, 45);
        push16(&mut out, 45);
        push32(&mut out, 0);
        push32(&mut out, 0);
        push64(&mut out, count);
        push64(&mut out, count);
        push64(&mut out, cd_size);
        push64(&mut out, cd_offset);
        push32(&mut out, 0x0706_4b50);
        push32(&mut out, 0);
        push64(&mut out, z64_offset);
        push32(&mut out, 1);
        push32(&mut out, 0x0605_4b50);
        push16(&mut out, 0);
        push16(&mut out, 0);
        push16(&mut out, 0xFFFF);
        push16(&mut out, 0xFFFF);
        push32(&mut out, 0xFFFF_FFFF);
        push32(&mut out, 0xFFFF_FFFF);
        push16(&mut out, 0);
    } else {
        push32(&mut out, 0x0605_4b50);
        push16(&mut out, 0);
        push16(&mut out, 0);
        push16(&mut out, entries.len() as u16);
        push16(&mut out, entries.len() as u16);
        push32(&mut out, cd_size as u32);
        push32(&mut out, cd_offset as u32);
        push16(&mut out, 0);
    }
    out
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[test]
fn lists_metadata_and_entry_methods() {
    let stored = big_pattern(3 * 1024 * 1024 + 123);
    let text = text_pattern(1024 * 1024 + 7);
    let random = random_pattern(320 * 1024);
    let path = temp_path("meta");
    build_zip_file(
        &path,
        &[
            ("AndroidManifest.xml", &stored[..777], CompressionMethod::Stored),
            ("assets/big.bin", &stored, CompressionMethod::Stored),
            ("assets/text.txt", &text, CompressionMethod::Deflated),
            ("assets/random.bin", &random, CompressionMethod::Deflated),
            ("lib/arm64-v8a/libfoo.so", b"\x7fELFfake", CompressionMethod::Stored),
        ],
    )
    .unwrap();

    let archive = LargeZip::open(&path).unwrap();
    assert_eq!(archive.len(), 5);
    assert_eq!(
        archive.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
        vec![
            "AndroidManifest.xml",
            "assets/big.bin",
            "assets/text.txt",
            "assets/random.bin",
            "lib/arm64-v8a/libfoo.so",
        ]
    );
    let big = archive.entry("assets/big.bin").unwrap();
    assert_eq!(big.compression, METHOD_STORED);
    assert_eq!(big.compressed_size, stored.len() as u64);
    assert_eq!(big.uncompressed_size, stored.len() as u64);
    assert_eq!(big.crc32, crc32(&stored));
    assert!(big.is_supported());
    assert!(!big.is_encrypted());

    let txt = archive.entry("assets/text.txt").unwrap();
    assert_eq!(txt.compression, METHOD_DEFLATE);
    assert!(txt.compressed_size < txt.uncompressed_size);
    assert_eq!(txt.uncompressed_size, text.len() as u64);
    assert_eq!(txt.crc32, crc32(&text));
    assert!(txt.is_supported());

    let rnd = archive.entry("assets/random.bin").unwrap();
    assert_eq!(rnd.compression, METHOD_DEFLATE);
    assert_eq!(rnd.uncompressed_size, random.len() as u64);
    assert!(archive.entry("missing").is_none());

    let _ = std::fs::remove_file(&path);
}

#[test]
fn streams_entries_in_bounded_chunks() {
    let big = big_pattern(2 * 1024 * 1024 + 31);
    let text = text_pattern(1024 * 1024 + 5);
    let random = random_pattern(256 * 1024 + 3);
    let path = temp_path("stream");
    build_zip_file(
        &path,
        &[
            ("assets/big.bin", &big, CompressionMethod::Stored),
            ("assets/text.txt", &text, CompressionMethod::Deflated),
            ("assets/random.bin", &random, CompressionMethod::Deflated),
        ],
    )
    .unwrap();

    let mut archive = LargeZip::open(&path).unwrap();
    for chunk in [251usize, 4093, 65536] {
        let got = stream_all(&mut archive, "assets/big.bin", chunk).unwrap();
        assert_eq!(got.len(), big.len());
        assert!(got == big, "stored mismatch at chunk {chunk}");
        let got = stream_all(&mut archive, "assets/text.txt", chunk).unwrap();
        assert!(got == text, "deflate text mismatch at chunk {chunk}");
        let got = stream_all(&mut archive, "assets/random.bin", chunk).unwrap();
        assert!(got == random, "deflate random mismatch at chunk {chunk}");
    }

    // A reader that reached EOF stays at EOF.
    let mut reader = archive.open_entry("assets/text.txt").unwrap();
    let mut sink = Vec::new();
    reader.read_to_end(&mut sink).unwrap();
    assert!(sink == text);
    let mut one = [0u8; 1];
    assert_eq!(reader.read(&mut one).unwrap(), 0);
    assert_eq!(reader.read(&mut one).unwrap(), 0);

    let _ = std::fs::remove_file(&path);
}

#[test]
fn random_access_ranges_match() {
    let big = big_pattern(2 * 1024 * 1024 + 77);
    let text = text_pattern(900 * 1024 + 13);
    let random = random_pattern(200 * 1024);
    let path = temp_path("ranges");
    build_zip_file(
        &path,
        &[
            ("assets/big.bin", &big, CompressionMethod::Stored),
            ("assets/text.txt", &text, CompressionMethod::Deflated),
            ("assets/random.bin", &random, CompressionMethod::Deflated),
            ("assets/empty", b"", CompressionMethod::Stored),
        ],
    )
    .unwrap();
    let mut archive = LargeZip::open(&path).unwrap();

    for (name, data) in [
        ("assets/big.bin", big.as_slice()),
        ("assets/text.txt", text.as_slice()),
        ("assets/random.bin", random.as_slice()),
    ] {
        let len = data.len();
        let cases = [
            (0usize, 0usize),
            (0, 1),
            (0, 97),
            (17, 1000),
            (len / 3, len / 4),
            (len - 23, 23),
            (len, 0),
        ];
        for (offset, count) in cases {
            let got = archive.read_range(name, offset as u64, count).unwrap();
            assert_eq!(
                got,
                &data[offset..offset + count],
                "range mismatch for {name} at {offset}..{}",
                offset + count
            );
        }
        assert!(archive.read_range(name, len as u64, 1).is_err());
        assert!(archive.read_range(name, 0, len + 1).is_err());

        let entry = archive.entry(name).unwrap().clone();
        let raw_all = archive
            .read_raw_range(name, 0, entry.compressed_size as usize)
            .unwrap();
        assert_eq!(raw_all.len() as u64, entry.compressed_size);
        let split = (entry.compressed_size / 2) as usize;
        let raw_a = archive.read_raw_range(name, 0, split).unwrap();
        let raw_b = archive
            .read_raw_range(name, split as u64, raw_all.len() - split)
            .unwrap();
        assert_eq!(raw_a, raw_all[..split]);
        assert_eq!(raw_b, raw_all[split..]);
        assert!(archive
            .read_raw_range(name, entry.compressed_size, 1)
            .is_err());
        if entry.compression == METHOD_STORED {
            assert_eq!(raw_all, data);
        }
    }

    let empty = archive.entry("assets/empty").unwrap().clone();
    assert_eq!(empty.uncompressed_size, 0);
    assert_eq!(archive.read_range("assets/empty", 0, 0).unwrap(), Vec::<u8>::new());
    assert_eq!(stream_all(&mut archive, "assets/empty", 16).unwrap(), Vec::<u8>::new());
    assert!(archive.local_data_offset(&empty).unwrap() > 0);

    let _ = std::fs::remove_file(&path);
}

#[test]
fn zip64_central_directory_and_extras_parse() {
    let a = big_pattern(4096 + 111);
    let b = text_pattern(130_000);
    let raw = build_raw_zip(
        &[
            raw_entry("assets/a.bin", &a),
            raw_entry("assets/b.bin", &b),
            raw_entry("assets/", b""),
        ],
        true,
    );
    assert!(raw.len() > 130_000);
    let mut archive = LargeZip::new(Cursor::new(raw)).unwrap();
    assert_eq!(archive.len(), 3);
    for e in archive.entries() {
        assert!(e.is_supported());
    }
    let entry_a = archive.entry("assets/a.bin").unwrap().clone();
    assert_eq!(entry_a.uncompressed_size, a.len() as u64);
    assert_eq!(entry_a.compressed_size, a.len() as u64);
    assert_eq!(entry_a.crc32, crc32(&a));
    assert!(archive.entry("assets/").unwrap().is_dir);

    let got_a = stream_all(&mut archive, "assets/a.bin", 777).unwrap();
    assert!(got_a == a);
    let got_b = stream_all(&mut archive, "assets/b.bin", 4096).unwrap();
    assert!(got_b == b);
    assert_eq!(
        archive.read_range("assets/b.bin", 1000, 500).unwrap(),
        &b[1000..1500]
    );
    let offset_a = archive.local_data_offset(&entry_a).unwrap();
    assert!(offset_a > 0);
    assert_eq!(archive.read_range("assets/a.bin", 0, 64).unwrap(), &a[..64]);
    assert_eq!(stream_all(&mut archive, "assets/", 16).unwrap(), Vec::<u8>::new());
}

struct CountingReader {
    file: File,
    max_read: usize,
    bytes_read: u64,
}

impl CountingReader {
    fn new(path: &Path) -> io::Result<Self> {
        Ok(CountingReader {
            file: File::open(path)?,
            max_read: 0,
            bytes_read: 0,
        })
    }
}

impl Read for CountingReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.file.read(buf)?;
        self.max_read = self.max_read.max(n);
        self.bytes_read += n as u64;
        Ok(n)
    }
}

impl Seek for CountingReader {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        self.file.seek(pos)
    }
}

#[test]
fn parsing_and_streaming_use_bounded_reads() {
    let big = big_pattern(4 * 1024 * 1024 + 9);
    let path = temp_path("bounded");
    build_zip_file(&path, &[("assets/huge.bin", &big, CompressionMethod::Stored)]).unwrap();
    let file_len = std::fs::metadata(&path).unwrap().len();
    assert!(file_len > 4 * 1024 * 1024);

    // Opening the archive must not read the multi-MB payload.
    let archive = LargeZip::new(CountingReader::new(&path).unwrap()).unwrap();
    let stats = archive.reader_ref();
    assert!(
        stats.bytes_read < 70_000,
        "open read {} bytes of a {} byte archive",
        stats.bytes_read,
        file_len
    );
    assert!(
        stats.max_read <= 22 + 0xFFFF,
        "single open read was {} bytes",
        stats.max_read
    );
    drop(archive);

    // Streaming in 4 KiB chunks must never issue a large read.
    let mut archive = LargeZip::new(CountingReader::new(&path).unwrap()).unwrap();
    let mut reader = archive.open_entry("assets/huge.bin").unwrap();
    let mut out = vec![0u8; 4096];
    let mut total = 0usize;
    loop {
        let n = reader.read(&mut out).unwrap();
        if n == 0 {
            break;
        }
        total += n;
    }
    assert_eq!(total, big.len());
    drop(reader);
    let stats = archive.reader_ref();
    assert!(
        stats.max_read <= 22 + 0xFFFF,
        "single streaming read was {} bytes",
        stats.max_read
    );
    assert!(stats.bytes_read < 4 * 1024 * 1024 + 70_000);
    drop(archive);

    let _ = std::fs::remove_file(&path);
}

#[test]
fn rejects_bad_and_unsupported_archives() {
    // Not a zip.
    assert!(matches!(
        LargeZip::new(Cursor::new(b"not a zip file at all".to_vec())),
        Err(ZipError::Format(_))
    ));

    // Truncated EOCD.
    let a = b"hello world".to_vec();
    let mut raw = build_raw_zip(&[raw_entry("a.txt", &a)], false);
    raw.truncate(raw.len() - 7);
    assert!(matches!(
        LargeZip::new(Cursor::new(raw)),
        Err(ZipError::Format(_))
    ));

    // Unsupported compression method: listed, but open fails.
    let mut m9 = raw_entry("compressed.bin", b"payload");
    m9.method = METHOD_DEFLATE64;
    let raw = build_raw_zip(&[m9], false);
    let mut archive = LargeZip::new(Cursor::new(raw)).unwrap();
    let entry = archive.entry("compressed.bin").unwrap().clone();
    assert_eq!(entry.compression, METHOD_DEFLATE64);
    assert!(!entry.is_supported());
    assert!(matches!(
        archive.open_entry("compressed.bin"),
        Err(ZipError::UnsupportedCompression(METHOD_DEFLATE64))
    ));
    assert!(matches!(
        archive.read_range("compressed.bin", 0, 1),
        Err(ZipError::UnsupportedCompression(METHOD_DEFLATE64))
    ));

    // Encrypted entry: listed, but open fails.
    let mut enc = raw_entry("secret.txt", b"ciphertext");
    enc.flags = 0x0001;
    let raw = build_raw_zip(&[enc], false);
    let mut archive = LargeZip::new(Cursor::new(raw)).unwrap();
    assert!(archive.entry("secret.txt").unwrap().is_encrypted());
    assert!(matches!(
        archive.open_entry("secret.txt"),
        Err(ZipError::Encrypted)
    ));

    // Bad CRC is detected at end of stream.
    let mut bad_crc = raw_entry("bad.txt", b"some data");
    bad_crc.crc_override = Some(0x1234_5678);
    let raw = build_raw_zip(&[bad_crc], false);
    let mut archive = LargeZip::new(Cursor::new(raw)).unwrap();
    let mut reader = archive.open_entry("bad.txt").unwrap();
    let mut buf = Vec::new();
    let err = reader.read_to_end(&mut buf).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidData);

    // Bad local header offset/signature is rejected on open.
    let raw = build_raw_zip(&[raw_entry("a.txt", b"abc")], false);
    let mut corrupt = raw.clone();
    corrupt[0] = 0;
    let mut archive = LargeZip::new(Cursor::new(corrupt)).unwrap();
    assert!(archive.open_entry("a.txt").is_err());

    // Missing entry.
    let mut archive = LargeZip::new(Cursor::new(raw)).unwrap();
    assert!(archive.open_entry("nope").is_err());
    assert!(archive.read_range("a.txt", 2, 5).is_err());
    assert_eq!(archive.read_range("a.txt", 1, 2).unwrap(), b"bc");
}

#[test]
fn corrupt_deflate_payload_is_reported() {
    let text = text_pattern(200_000);
    let path = temp_path("corrupt");
    build_zip_file(
        &path,
        &[("assets/text.txt", &text, CompressionMethod::Deflated)],
    )
    .unwrap();
    let data_offset = {
        let mut archive = LargeZip::open(&path).unwrap();
        let entry = archive.entry("assets/text.txt").unwrap().clone();
        assert!(entry.compressed_size > 16);
        archive.local_data_offset(&entry).unwrap()
    };
    // Flip a byte in the middle of the deflate payload.
    let mut bytes = load_file(&path);
    let pos = data_offset as usize + (bytes.len() / 6).max(8);
    bytes[pos] ^= 0xFF;
    std::fs::write(&path, &bytes).unwrap();

    let mut archive = LargeZip::open(&path).unwrap();
    let mut reader = archive.open_entry("assets/text.txt").unwrap();
    let mut buf = vec![0u8; 4096];
    let mut errored = false;
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(_) => {}
            Err(_) => {
                errored = true;
                break;
            }
        }
    }
    assert!(errored, "corrupted deflate stream should fail decoding or CRC");
    let _ = std::fs::remove_file(&path);
}
