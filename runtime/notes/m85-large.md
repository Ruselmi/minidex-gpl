# M8.5 — Scalable APK/ZIP access (`m85_large`)

`runtime/src/m85_large.rs` implements a bounded-memory ZIP/APK reader that never
loads the archive (or whole entries) into memory. It uses only `std`; the
existing `zip` crate dependency is used only by the tests to generate fixtures.

## API

```rust
pub struct LargeZip<R: Read + Seek> { .. }

impl LargeZip<File> {
    pub fn open(path: impl AsRef<Path>) -> ZipResult<Self>;
}
impl<R: Read + Seek> LargeZip<R> {
    pub fn new(reader: R) -> ZipResult<Self>;

    pub fn entries(&self) -> &[ZipEntry];
    pub fn iter(&self) -> impl Iterator<Item = &ZipEntry>;
    pub fn len(&self) -> usize;
    pub fn is_empty(&self) -> bool;
    pub fn entry(&self, name: &str) -> Option<&ZipEntry>;

    pub fn local_data_offset(&mut self, entry: &ZipEntry) -> ZipResult<u64>;

    // Streaming (uncompressed) entry bytes as a std::io::Read reader.
    pub fn open_entry(&mut self, name: &str) -> ZipResult<EntryReader<'_, R>>;
    pub fn open_entry_meta(&mut self, entry: &ZipEntry) -> ZipResult<EntryReader<'_, R>>;

    // Uncompressed range read (stored = O(1) seek; deflate = stream from start).
    pub fn read_range(&mut self, name: &str, offset: u64, len: usize) -> ZipResult<Vec<u8>>;
    pub fn read_range_meta(&mut self, entry: &ZipEntry, offset: u64, len: usize)
        -> ZipResult<Vec<u8>>;

    // Raw compressed payload range read (for callers with their own decoder).
    pub fn read_raw_range(&mut self, name: &str, offset: u64, len: usize) -> ZipResult<Vec<u8>>;

    pub fn reader_ref(&self) -> &R;
    pub fn into_inner(self) -> R;
}
```

`ZipEntry` exposes: `name`, `compression` (raw ZIP method: 0 stored, 8 deflate),
`flags`, `crc32`, `compressed_size`, `uncompressed_size`, `local_header_offset`,
`mod_time`, `mod_date`, `external_attributes`, `is_dir`, plus `is_encrypted()`,
`has_data_descriptor()`, `method_name()`, `is_supported()`.

`EntryReader` implements `std::io::Read`. It validates the declared uncompressed
size and CRC-32 when EOF is reached (yielding `io::ErrorKind::InvalidData` on a
mismatch). A `ZipError` enum (`Io`, `Format`, `UnsupportedCompression`,
`Encrypted`) is returned by archive-level operations.

## Format coverage

- EOCD search over the final `22 + 65535` bytes, verifying the comment length
  reaches end-of-file.
- ZIP64: detects the ZIP64 EOCD locator immediately before the EOCD; when
  EOCD entry count / CD size / CD offset are saturated (`0xFFFF` /
  `0xFFFFFFFF`) it reads the ZIP64 EOCD record (56-byte fixed part) and uses
  its 64-bit counts/sizes/offset. Central directory ZIP64 extra field
  (`0x0001`) supplies 64-bit uncompressed size, compressed size, local header
  offset and disk start in the standard order for saturated fields.
- Central directory is walked sequentially with an 8 KiB `BufReader`, validates
  signatures and bounds, and rejects multi-disk archives.
- Local file header is read lazily when an entry is opened; the data offset is
  `local_header_offset + 30 + local_name_len + local_extra_len`.
- Compression: stored (method 0) and deflate (method 8) are fully supported.
  Deflate uses a built-in raw RFC 1951 decoder (stored, fixed-Huffman and
  dynamic-Huffman blocks). No external decompression dependency is required.
  Other methods (e.g. deflate64, method 9) are listed in metadata but
  `open_entry`/`read_range` return `ZipError::UnsupportedCompression`.
  Encrypted entries (flag bit 0) return `ZipError::Encrypted`.

## Memory bounds

All bounds are independent of archive size and entry payload size:

| Operation | Working memory |
|---|---|
| `LargeZip::new` EOCD scan | at most 22 + 65,535 bytes (tail buffer) |
| Central directory scan | 8 KiB read buffer + one `ZipEntry` and name per entry |
| Stored `EntryReader` | caller's `Read` buffer only (no internal copy) |
| Deflated `EntryReader` | caller's `Read` buffer + 8 KiB input buffer + 32 KiB history window |
| Stored `read_range` | seek + requested range bytes only |
| Deflated `read_range` | requested range bytes + 8 KiB skip buffer + 40 KiB decoder state |
| `read_raw_range` | requested raw bytes only |

`LargeZip::new` reads the tail of the file plus the central directory; entry
payloads are never read during open. `open_entry`/`read_range` read only the
30-byte local header plus the streamed payload.

## Limitations / notes

- Offsets are interpreted relative to the start of the file (no prepended-data
  adjustment for self-extracting archives).
- ZIP64 local headers with a ZIP64 extra field are handled because only the
  local header length is needed; sizes/offsets come from the central directory.
- Entry names are decoded as UTF-8 with lossy replacement for non-UTF-8 bytes.
- Deflated `read_range` is O(offset) time (decodes from the entry start) with
  O(1) memory; stored range reads are O(1) seeks.
- Data descriptors are fine: sizes come from the central directory.

## Tests (`runtime/tests/m85_large.rs`)

Run: `cargo test --test m85_large -j 1` (in `runtime/`).

Coverage:
1. `lists_metadata_and_entry_methods` — multi-MB synthetic APK built with the
   `zip` crate; names, sizes, CRC, compression methods.
2. `streams_entries_in_bounded_chunks` — stored and deflated entries streamed
   with 251 / 4093 / 65536-byte chunks; byte-for-byte comparison; repeated EOF.
3. `random_access_ranges_match` — range reads at head/middle/tail/empty/full
   and out-of-range errors for stored and deflated entries; split raw compressed
   range reads.
4. `zip64_central_directory_and_extras_parse` — hand-built ZIP64 archive with
   saturated EOCD/CD fields, ZIP64 EOCD + locator, ZIP64 extra fields; metadata,
   streaming, range reads, directory entry.
5. `parsing_and_streaming_use_bounded_reads` — `CountingReader` asserts open
   reads < 70 KiB of a >4 MiB archive and streaming never issues a read larger
   than the EOCD scan bound.
6. `rejects_bad_and_unsupported_archives` — non-zip, truncated EOCD,
   unsupported method, encrypted entry, bad CRC, corrupt local header, missing
   entry, out-of-range reads.
7. `corrupt_deflate_payload_is_reported` — flipped byte in a deflate entry
   fails decoding or CRC validation.
