// SPDX-License-Identifier: GPL-3.0-or-later
//! Scalable APK/ZIP access without loading the whole archive.
//!
//! The reader parses the End of Central Directory record (including the ZIP64
//! EOCD record/locator), walks the central directory once to build lightweight
//! entry metadata, and locates local file headers lazily when an entry is
//! opened. Stored entries stream straight from the underlying reader (and
//! support O(1) range reads); deflated entries are decoded with a built-in raw
//! DEFLATE (RFC 1951) decoder using a bounded 8 KiB input buffer and a 32 KiB
//! history window.
//!
//! Memory bounds (all independent of the archive size):
//! - EOCD search: at most 22 + 65535 bytes scanned from the end.
//! - Central directory: O(entry count + total entry-name length), read through
//!   an 8 KiB buffer; never the entry payloads.
//! - `EntryReader`: caller's output buffer + 40 KiB for deflated entries,
//!   caller's output buffer only for stored entries.
//! - `read_range`: for stored entries, direct seek + the requested bytes; for
//!   deflated entries, the requested bytes + 40 KiB + an 8 KiB skip buffer.

use std::collections::HashMap;
use std::fmt;
use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

const EOCD_SIG: u32 = 0x0605_4b50;
const ZIP64_EOCD_SIG: u32 = 0x0606_4b50;
const ZIP64_LOCATOR_SIG: u32 = 0x0706_4b50;
const CENTRAL_SIG: u32 = 0x0201_4b50;
const LOCAL_SIG: u32 = 0x0403_4b50;
const ZIP64_EXTRA_ID: u16 = 0x0001;
const EOCD_MIN_LEN: usize = 22;
const MAX_COMMENT_LEN: usize = 0xFFFF;
const CD_ENTRY_MIN_LEN: usize = 46;
const IN_BUF_LEN: usize = 8192;
const WINDOW_LEN: usize = 32768;
const RANGE_SKIP_BUF: usize = 8192;

#[derive(Debug)]
pub enum ZipError {
    Io(io::Error),
    Format(String),
    UnsupportedCompression(u16),
    Encrypted,
}

impl fmt::Display for ZipError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ZipError::Io(e) => write!(f, "I/O error: {e}"),
            ZipError::Format(msg) => write!(f, "invalid zip archive: {msg}"),
            ZipError::UnsupportedCompression(m) => {
                write!(f, "unsupported zip compression method {m}")
            }
            ZipError::Encrypted => write!(f, "encrypted zip entries are not supported"),
        }
    }
}

impl std::error::Error for ZipError {}

impl From<io::Error> for ZipError {
    fn from(e: io::Error) -> Self {
        ZipError::Io(e)
    }
}

impl From<ZipError> for io::Error {
    fn from(e: ZipError) -> Self {
        match e {
            ZipError::Io(e) => e,
            other => io::Error::new(io::ErrorKind::InvalidData, other.to_string()),
        }
    }
}

pub type ZipResult<T> = Result<T, ZipError>;

/// Compression method constants used by ZIP central directory records.
pub const METHOD_STORED: u16 = 0;
pub const METHOD_DEFLATE: u16 = 8;
pub const METHOD_DEFLATE64: u16 = 9;

/// Metadata for one central directory entry.
#[derive(Clone, Debug)]
pub struct ZipEntry {
    pub name: String,
    /// Raw ZIP compression method (0 = stored, 8 = deflate).
    pub compression: u16,
    pub flags: u16,
    pub crc32: u32,
    pub compressed_size: u64,
    pub uncompressed_size: u64,
    pub local_header_offset: u64,
    pub mod_time: u16,
    pub mod_date: u16,
    pub external_attributes: u32,
    pub is_dir: bool,
}

impl ZipEntry {
    pub fn is_encrypted(&self) -> bool {
        self.flags & 0x0001 != 0
    }

    pub fn has_data_descriptor(&self) -> bool {
        self.flags & 0x0008 != 0
    }

    pub fn method_name(&self) -> &'static str {
        match self.compression {
            METHOD_STORED => "stored",
            METHOD_DEFLATE => "deflate",
            METHOD_DEFLATE64 => "deflate64",
            _ => "other",
        }
    }

    pub fn is_supported(&self) -> bool {
        matches!(self.compression, METHOD_STORED | METHOD_DEFLATE)
    }
}

/// A ZIP/APK archive opened for streaming, bounded-memory access.
pub struct LargeZip<R: Read + Seek> {
    reader: R,
    file_len: u64,
    entries: Vec<ZipEntry>,
    by_name: HashMap<String, usize>,
    comment_len: u16,
}

impl LargeZip<File> {
    /// Open a ZIP/APK file from disk without reading its payload.
    pub fn open(path: impl AsRef<Path>) -> ZipResult<Self> {
        let file = File::open(path)?;
        Self::new(file)
    }
}

impl<R: Read + Seek> LargeZip<R> {
    /// Parse the central directory of an archive.
    pub fn new(mut reader: R) -> ZipResult<Self> {
        let file_len = reader.seek(SeekFrom::End(0))?;
        if file_len < EOCD_MIN_LEN as u64 {
            return Err(ZipError::Format(
                "file is too small to be a zip archive".into(),
            ));
        }

        let eocd_offset = find_eocd(&mut reader, file_len)?;
        let eocd = read_at(&mut reader, eocd_offset, EOCD_MIN_LEN)?;
        let disk_no = le16(&eocd, 4).unwrap();
        let cd_disk = le16(&eocd, 6).unwrap();
        let entries_disk16 = le16(&eocd, 8).unwrap();
        let entries_total16 = le16(&eocd, 10).unwrap();
        let cd_size32 = le32(&eocd, 12).unwrap();
        let cd_offset32 = le32(&eocd, 16).unwrap();
        let comment_len = le16(&eocd, 20).unwrap();

        let needs_zip64 = entries_total16 == 0xFFFF
            || entries_disk16 == 0xFFFF
            || cd_size32 == 0xFFFF_FFFF
            || cd_offset32 == 0xFFFF_FFFF;

        let zip64 = if eocd_offset >= 20 {
            let locator = read_at(&mut reader, eocd_offset - 20, 20)?;
            if le32(&locator, 0) == Some(ZIP64_LOCATOR_SIG) {
                Some(parse_zip64_eocd(&mut reader, &locator, file_len)?)
            } else {
                None
            }
        } else {
            None
        };

        let (entries_total, cd_size, cd_offset) = if needs_zip64 {
            match zip64 {
                Some(v) => v,
                None => {
                    return Err(ZipError::Format(
                        "ZIP64 values present without a ZIP64 end of central directory".into(),
                    ))
                }
            }
        } else {
            if disk_no != 0 || cd_disk != 0 || entries_disk16 != entries_total16 {
                return Err(ZipError::Format(
                    "multi-disk zip archives are not supported".into(),
                ));
            }
            (
                entries_total16 as u64,
                cd_size32 as u64,
                cd_offset32 as u64,
            )
        };

        let cd_end = cd_offset
            .checked_add(cd_size)
            .ok_or_else(|| ZipError::Format("central directory offset overflow".into()))?;
        if cd_end > file_len {
            return Err(ZipError::Format(
                "central directory extends past end of file".into(),
            ));
        }
        if entries_total > cd_size / CD_ENTRY_MIN_LEN as u64 {
            return Err(ZipError::Format(
                "central directory entry count exceeds directory size".into(),
            ));
        }
        let entries_total = usize::try_from(entries_total)
            .map_err(|_| ZipError::Format("too many central directory entries".into()))?;

        reader.seek(SeekFrom::Start(cd_offset))?;
        let mut entries = Vec::with_capacity(entries_total.min(4096));
        let mut by_name = HashMap::with_capacity(entries_total.min(4096));
        {
            let mut cd = BufReader::with_capacity(8192, (&mut reader).take(cd_size));
            for _ in 0..entries_total {
                let entry = read_central_entry(&mut cd)?;
                let idx = entries.len();
                if !by_name.contains_key(&entry.name) {
                    by_name.insert(entry.name.clone(), idx);
                }
                entries.push(entry);
            }
        }

        Ok(LargeZip {
            reader,
            file_len,
            entries,
            by_name,
            comment_len,
        })
    }

    pub fn entries(&self) -> &[ZipEntry] {
        &self.entries
    }

    pub fn iter(&self) -> impl Iterator<Item = &ZipEntry> {
        self.entries.iter()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn entry(&self, name: &str) -> Option<&ZipEntry> {
        self.by_name.get(name).map(|&i| &self.entries[i])
    }

    pub fn comment_len(&self) -> u16 {
        self.comment_len
    }

    /// Access the underlying reader after the archive is dropped/borrowed.
    pub fn reader_ref(&self) -> &R {
        &self.reader
    }

    pub fn into_inner(self) -> R {
        self.reader
    }

    /// Resolve the absolute file offset of an entry's compressed payload by
    /// reading its local file header.
    pub fn local_data_offset(&mut self, entry: &ZipEntry) -> ZipResult<u64> {
        let offset = locate_data_offset(&mut self.reader, entry)?;
        let end = offset
            .checked_add(entry.compressed_size)
            .ok_or_else(|| ZipError::Format("entry data offset overflow".into()))?;
        if end > self.file_len {
            return Err(ZipError::Format(
                "entry data extends past end of file".into(),
            ));
        }
        Ok(offset)
    }

    /// Open a streaming reader for the named entry's *uncompressed* bytes.
    pub fn open_entry(&mut self, name: &str) -> ZipResult<EntryReader<'_, R>> {
        let entry = self
            .entry(name)
            .cloned()
            .ok_or_else(|| ZipError::Format(format!("entry not found: {name}")))?;
        self.open_entry_meta(&entry)
    }

    /// Open a streaming reader for a previously listed entry.
    pub fn open_entry_meta(&mut self, entry: &ZipEntry) -> ZipResult<EntryReader<'_, R>> {
        if entry.is_encrypted() {
            return Err(ZipError::Encrypted);
        }
        let data_offset = locate_data_offset(&mut self.reader, entry)?;
        let data_end = data_offset
            .checked_add(entry.compressed_size)
            .ok_or_else(|| ZipError::Format("entry data offset overflow".into()))?;
        if data_end > self.file_len {
            return Err(ZipError::Format(
                "entry data extends past end of file".into(),
            ));
        }
        let inner = match entry.compression {
            METHOD_STORED => {
                if entry.compressed_size != entry.uncompressed_size {
                    return Err(ZipError::Format(
                        "stored entry compressed and uncompressed sizes differ".into(),
                    ));
                }
                self.reader.seek(SeekFrom::Start(data_offset))?;
                EntryInner::Stored {
                    src: &mut self.reader,
                    remaining: entry.compressed_size,
                }
            }
            METHOD_DEFLATE => {
                self.reader.seek(SeekFrom::Start(data_offset))?;
                EntryInner::Deflate(Inflater::new(&mut self.reader, entry.compressed_size))
            }
            other => return Err(ZipError::UnsupportedCompression(other)),
        };
        Ok(EntryReader {
            inner,
            crc: 0,
            expected_crc: entry.crc32,
            expected_size: entry.uncompressed_size,
            produced: 0,
            finished: false,
        })
    }

    /// Read a range of the entry's uncompressed bytes.
    ///
    /// Stored entries seek directly; deflated entries stream from the start of
    /// the entry to the requested offset with bounded memory.
    pub fn read_range(&mut self, name: &str, offset: u64, len: usize) -> ZipResult<Vec<u8>> {
        let entry = self
            .entry(name)
            .cloned()
            .ok_or_else(|| ZipError::Format(format!("entry not found: {name}")))?;
        self.read_range_meta(&entry, offset, len)
    }

    pub fn read_range_meta(
        &mut self,
        entry: &ZipEntry,
        offset: u64,
        len: usize,
    ) -> ZipResult<Vec<u8>> {
        let len64 = len as u64;
        let end = offset
            .checked_add(len64)
            .ok_or_else(|| ZipError::Format("range offset overflow".into()))?;
        if end > entry.uncompressed_size {
            return Err(ZipError::Format(format!(
                "range {offset}..{end} outside entry of {} bytes",
                entry.uncompressed_size
            )));
        }
        if len == 0 {
            return Ok(Vec::new());
        }
        if entry.compression == METHOD_STORED && !entry.is_encrypted() {
            let data_offset = locate_data_offset(&mut self.reader, entry)?;
            let abs = data_offset
                .checked_add(offset)
                .ok_or_else(|| ZipError::Format("range offset overflow".into()))?;
            let abs_end = abs
                .checked_add(len64)
                .ok_or_else(|| ZipError::Format("range offset overflow".into()))?;
            if abs_end > self.file_len {
                return Err(ZipError::Format(
                    "range extends past end of file".into(),
                ));
            }
            self.reader.seek(SeekFrom::Start(abs))?;
            let mut buf = vec![0u8; len];
            self.reader.read_exact(&mut buf)?;
            return Ok(buf);
        }

        let mut reader = self.open_entry_meta(entry)?;
        skip_bytes(&mut reader, offset)?;
        let mut buf = vec![0u8; len];
        reader.read_exact(&mut buf)?;
        if end == entry.uncompressed_size {
            let mut probe = [0u8; 1];
            let _ = reader.read(&mut probe)?;
        }
        Ok(buf)
    }

    /// Read a range of the entry's *compressed* payload bytes, as stored in
    /// the archive. Useful for handing deflate streams to another decoder.
    pub fn read_raw_range(&mut self, name: &str, offset: u64, len: usize) -> ZipResult<Vec<u8>> {
        let entry = self
            .entry(name)
            .cloned()
            .ok_or_else(|| ZipError::Format(format!("entry not found: {name}")))?;
        let end = offset
            .checked_add(len as u64)
            .ok_or_else(|| ZipError::Format("range offset overflow".into()))?;
        if end > entry.compressed_size {
            return Err(ZipError::Format(format!(
                "raw range {offset}..{end} outside compressed payload of {} bytes",
                entry.compressed_size
            )));
        }
        if len == 0 {
            return Ok(Vec::new());
        }
        let data_offset = locate_data_offset(&mut self.reader, &entry)?;
        let abs = data_offset
            .checked_add(offset)
            .ok_or_else(|| ZipError::Format("range offset overflow".into()))?;
        let abs_end = abs
            .checked_add(len as u64)
            .ok_or_else(|| ZipError::Format("range offset overflow".into()))?;
        if abs_end > self.file_len {
            return Err(ZipError::Format(
                "raw range extends past end of file".into(),
            ));
        }
        self.reader.seek(SeekFrom::Start(abs))?;
        let mut buf = vec![0u8; len];
        self.reader.read_exact(&mut buf)?;
        Ok(buf)
    }
}

/// Streaming decoder for one ZIP entry. Validates uncompressed size and CRC32
/// when the end of the entry is reached.
pub struct EntryReader<'a, R: Read + Seek> {
    inner: EntryInner<'a, R>,
    crc: u32,
    expected_crc: u32,
    expected_size: u64,
    produced: u64,
    finished: bool,
}

enum EntryInner<'a, R: Read + Seek> {
    Stored {
        src: &'a mut R,
        remaining: u64,
    },
    Deflate(Inflater<'a, R>),
}

impl<R: Read + Seek> Read for EntryReader<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.finished || buf.is_empty() {
            return Ok(0);
        }
        let n = match &mut self.inner {
            EntryInner::Stored { src, remaining } => {
                let want = (*remaining).min(buf.len() as u64) as usize;
                if want == 0 {
                    0
                } else {
                    let n = src.read(&mut buf[..want])?;
                    *remaining -= n as u64;
                    n
                }
            }
            EntryInner::Deflate(inflater) => inflater.read_output(buf)?,
        };
        if n == 0 {
            self.finished = true;
            if self.produced != self.expected_size {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "entry size mismatch: expected {} bytes, got {}",
                        self.expected_size, self.produced
                    ),
                ));
            }
            if self.crc != self.expected_crc {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "entry CRC mismatch: expected {:08x}, got {:08x}",
                        self.expected_crc, self.crc
                    ),
                ));
            }
            return Ok(0);
        }
        if self.produced + n as u64 > self.expected_size {
            self.finished = true;
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "entry produced more data than its declared size",
            ));
        }
        self.crc = crc32_update(self.crc, &buf[..n]);
        self.produced += n as u64;
        Ok(n)
    }
}

fn skip_bytes<R: Read>(reader: &mut R, mut n: u64) -> ZipResult<()> {
    let mut buf = [0u8; RANGE_SKIP_BUF];
    while n > 0 {
        let want = n.min(buf.len() as u64) as usize;
        reader.read_exact(&mut buf[..want])?;
        n -= want as u64;
    }
    Ok(())
}

fn read_at<R: Read + Seek>(reader: &mut R, offset: u64, len: usize) -> ZipResult<Vec<u8>> {
    reader.seek(SeekFrom::Start(offset))?;
    let mut buf = vec![0u8; len];
    reader.read_exact(&mut buf)?;
    Ok(buf)
}

fn le16(d: &[u8], o: usize) -> Option<u16> {
    let b = d.get(o..o.checked_add(2)?)?;
    Some(u16::from_le_bytes([b[0], b[1]]))
}

fn le32(d: &[u8], o: usize) -> Option<u32> {
    let b = d.get(o..o.checked_add(4)?)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn le64(d: &[u8], o: usize) -> Option<u64> {
    let b = d.get(o..o.checked_add(8)?)?;
    Some(u64::from_le_bytes([
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
    ]))
}

fn find_eocd<R: Read + Seek>(reader: &mut R, file_len: u64) -> ZipResult<u64> {
    let max_tail = (EOCD_MIN_LEN + MAX_COMMENT_LEN) as u64;
    let tail_len = file_len.min(max_tail) as usize;
    let tail_start = file_len - tail_len as u64;
    let tail = read_at(reader, tail_start, tail_len)?;
    let last = tail_len - EOCD_MIN_LEN;
    for i in (0..=last).rev() {
        if le32(&tail, i) == Some(EOCD_SIG) {
            let comment_len = le16(&tail, i + 20).unwrap() as usize;
            if i + EOCD_MIN_LEN + comment_len == tail_len {
                return Ok(tail_start + i as u64);
            }
        }
    }
    Err(ZipError::Format(
        "end of central directory record not found".into(),
    ))
}

fn parse_zip64_eocd<R: Read + Seek>(
    reader: &mut R,
    locator: &[u8],
    file_len: u64,
) -> ZipResult<(u64, u64, u64)> {
    let total_disks = le32(locator, 16).unwrap();
    if total_disks > 1 {
        return Err(ZipError::Format(
            "multi-disk zip archives are not supported".into(),
        ));
    }
    let z64_offset = le64(locator, 8).unwrap();
    let z64_end = z64_offset
        .checked_add(56)
        .ok_or_else(|| ZipError::Format("ZIP64 EOCD offset overflow".into()))?;
    if z64_end > file_len {
        return Err(ZipError::Format(
            "ZIP64 end of central directory record extends past end of file".into(),
        ));
    }
    let rec = read_at(reader, z64_offset, 56)?;
    if le32(&rec, 0) != Some(ZIP64_EOCD_SIG) {
        return Err(ZipError::Format(
            "bad ZIP64 end of central directory signature".into(),
        ));
    }
    let record_size = le64(&rec, 4).unwrap();
    if record_size < 44 {
        return Err(ZipError::Format(
            "ZIP64 end of central directory record too small".into(),
        ));
    }
    let disk = le32(&rec, 16).unwrap();
    let cd_disk = le32(&rec, 20).unwrap();
    let entries_disk = le64(&rec, 24).unwrap();
    let entries_total = le64(&rec, 32).unwrap();
    let cd_size = le64(&rec, 40).unwrap();
    let cd_offset = le64(&rec, 48).unwrap();
    if disk != 0 || cd_disk != 0 || entries_disk != entries_total {
        return Err(ZipError::Format(
            "multi-disk zip archives are not supported".into(),
        ));
    }
    Ok((entries_total, cd_size, cd_offset))
}

fn read_central_entry<R: Read>(reader: &mut R) -> ZipResult<ZipEntry> {
    let mut fixed = [0u8; CD_ENTRY_MIN_LEN];
    reader
        .read_exact(&mut fixed)
        .map_err(|e| ZipError::Format(format!("truncated central directory entry: {e}")))?;
    if le32(&fixed, 0) != Some(CENTRAL_SIG) {
        return Err(ZipError::Format(
            "bad central directory entry signature".into(),
        ));
    }
    let flags = le16(&fixed, 8).unwrap();
    let compression = le16(&fixed, 10).unwrap();
    let mod_time = le16(&fixed, 12).unwrap();
    let mod_date = le16(&fixed, 14).unwrap();
    let crc32 = le32(&fixed, 16).unwrap();
    let mut compressed_size = le32(&fixed, 20).unwrap() as u64;
    let mut uncompressed_size = le32(&fixed, 24).unwrap() as u64;
    let name_len = le16(&fixed, 28).unwrap() as usize;
    let extra_len = le16(&fixed, 30).unwrap() as usize;
    let comment_len = le16(&fixed, 32).unwrap() as usize;
    let mut disk_start = le16(&fixed, 34).unwrap() as u32;
    let external_attributes = le32(&fixed, 38).unwrap();
    let mut local_header_offset = le32(&fixed, 42).unwrap() as u64;

    let mut name_bytes = vec![0u8; name_len];
    reader
        .read_exact(&mut name_bytes)
        .map_err(|e| ZipError::Format(format!("truncated entry name: {e}")))?;
    let mut extra = vec![0u8; extra_len];
    reader
        .read_exact(&mut extra)
        .map_err(|e| ZipError::Format(format!("truncated extra field: {e}")))?;
    if comment_len > 0 {
        let mut comment = vec![0u8; comment_len];
        reader
            .read_exact(&mut comment)
            .map_err(|e| ZipError::Format(format!("truncated entry comment: {e}")))?;
    }

    let mut p = 0usize;
    while p + 4 <= extra.len() {
        let id = le16(&extra, p).unwrap();
        let size = le16(&extra, p + 2).unwrap() as usize;
        let body_start = p + 4;
        let body_end = body_start
            .checked_add(size)
            .ok_or_else(|| ZipError::Format("extra field length overflow".into()))?;
        if body_end > extra.len() {
            return Err(ZipError::Format("truncated extra field body".into()));
        }
        if id == ZIP64_EXTRA_ID {
            let body = &extra[body_start..body_end];
            let mut q = 0usize;
            if uncompressed_size == 0xFFFF_FFFF {
                if q + 8 > body.len() {
                    return Err(ZipError::Format("missing ZIP64 uncompressed size".into()));
                }
                uncompressed_size = le64(body, q).unwrap();
                q += 8;
            }
            if compressed_size == 0xFFFF_FFFF {
                if q + 8 > body.len() {
                    return Err(ZipError::Format("missing ZIP64 compressed size".into()));
                }
                compressed_size = le64(body, q).unwrap();
                q += 8;
            }
            if local_header_offset == 0xFFFF_FFFF {
                if q + 8 > body.len() {
                    return Err(ZipError::Format("missing ZIP64 local header offset".into()));
                }
                local_header_offset = le64(body, q).unwrap();
                q += 8;
            }
            if disk_start == 0xFFFF {
                if q + 4 > body.len() {
                    return Err(ZipError::Format("missing ZIP64 disk start".into()));
                }
                disk_start = le32(body, q).unwrap();
            }
        }
        p = body_end;
    }
    if disk_start != 0 {
        return Err(ZipError::Format(
            "multi-disk zip archives are not supported".into(),
        ));
    }

    let name = String::from_utf8_lossy(&name_bytes).into_owned();
    let is_dir = name.ends_with('/') || (external_attributes & 0x10) != 0;
    Ok(ZipEntry {
        name,
        compression,
        flags,
        crc32,
        compressed_size,
        uncompressed_size,
        local_header_offset,
        mod_time,
        mod_date,
        external_attributes,
        is_dir,
    })
}

fn locate_data_offset<R: Read + Seek>(reader: &mut R, entry: &ZipEntry) -> ZipResult<u64> {
    let mut hdr = [0u8; 30];
    reader.seek(SeekFrom::Start(entry.local_header_offset))?;
    reader
        .read_exact(&mut hdr)
        .map_err(|e| ZipError::Format(format!("truncated local file header: {e}")))?;
    if le32(&hdr, 0) != Some(LOCAL_SIG) {
        return Err(ZipError::Format(format!(
            "bad local file header signature for {}",
            entry.name
        )));
    }
    let name_len = le16(&hdr, 26).unwrap() as u64;
    let extra_len = le16(&hdr, 28).unwrap() as u64;
    entry
        .local_header_offset
        .checked_add(30 + name_len + extra_len)
        .ok_or_else(|| ZipError::Format("local header offset overflow".into()))
}

const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LEN_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];
const CODE_LENGTH_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

#[derive(Clone, Default)]
struct Huffman {
    count: [u16; 16],
    symbol: Vec<u16>,
}

impl Huffman {
    fn build(lengths: &[u8]) -> ZipResult<Self> {
        let mut count = [0u16; 16];
        for &l in lengths {
            if l > 15 {
                return Err(ZipError::Format("huffman code length exceeds 15".into()));
            }
            if l != 0 {
                count[l as usize] += 1;
            }
        }
        let mut left: i32 = 1;
        for len in 1..=15 {
            left = (left << 1) - count[len] as i32;
            if left < 0 {
                return Err(ZipError::Format("over-subscribed huffman code".into()));
            }
        }
        let mut next = [0u16; 16];
        let mut total = 0u16;
        for len in 1..=15 {
            next[len] = total;
            total += count[len];
        }
        let mut symbol = vec![0u16; total as usize];
        for (sym, &l) in lengths.iter().enumerate() {
            if l != 0 {
                let idx = next[l as usize] as usize;
                symbol[idx] = sym as u16;
                next[l as usize] += 1;
            }
        }
        Ok(Huffman { count, symbol })
    }

    fn fixed_lit() -> Self {
        let mut lengths = [0u8; 288];
        for i in 0..=143 {
            lengths[i] = 8;
        }
        for i in 144..=255 {
            lengths[i] = 9;
        }
        for i in 256..=279 {
            lengths[i] = 7;
        }
        for i in 280..=287 {
            lengths[i] = 8;
        }
        Huffman::build(&lengths).unwrap()
    }

    fn fixed_dist() -> Self {
        Huffman::build(&[5u8; 32]).unwrap()
    }
}

fn decode_symbol(bits: &mut BitReader<'_, impl Read + Seek>, h: &Huffman) -> ZipResult<u16> {
    let mut code = 0u32;
    let mut first = 0u32;
    let mut index = 0u32;
    for len in 1..=15 {
        code |= bits.bits(1)?;
        let count = h.count[len] as u32;
        if code < first + count {
            let pos = (index + (code - first)) as usize;
            return h
                .symbol
                .get(pos)
                .copied()
                .ok_or_else(|| ZipError::Format("invalid huffman symbol".into()));
        }
        index += count;
        first = (first + count) << 1;
        code <<= 1;
    }
    Err(ZipError::Format("invalid huffman code".into()))
}

struct BitReader<'a, R: Read + Seek> {
    src: &'a mut R,
    buf: Box<[u8]>,
    pos: usize,
    len: usize,
    remaining: u64,
    bit_buf: u64,
    bit_cnt: u32,
}

impl<'a, R: Read + Seek> BitReader<'a, R> {
    fn new(src: &'a mut R, compressed_size: u64) -> Self {
        BitReader {
            src,
            buf: vec![0u8; IN_BUF_LEN].into_boxed_slice(),
            pos: 0,
            len: 0,
            remaining: compressed_size,
            bit_buf: 0,
            bit_cnt: 0,
        }
    }

    fn next_byte(&mut self) -> ZipResult<Option<u8>> {
        if self.pos >= self.len {
            if self.remaining == 0 {
                return Ok(None);
            }
            let want = self.remaining.min(IN_BUF_LEN as u64) as usize;
            self.src.read_exact(&mut self.buf[..want])?;
            self.pos = 0;
            self.len = want;
            self.remaining -= want as u64;
        }
        let b = self.buf[self.pos];
        self.pos += 1;
        Ok(Some(b))
    }

    fn fill(&mut self, n: u32) -> ZipResult<()> {
        while self.bit_cnt < n {
            match self.next_byte()? {
                Some(b) => {
                    self.bit_buf |= (b as u64) << self.bit_cnt;
                    self.bit_cnt += 8;
                }
                None => {
                    return Err(ZipError::Format(
                        "unexpected end of deflate stream".into(),
                    ))
                }
            }
        }
        Ok(())
    }

    fn bits(&mut self, n: u32) -> ZipResult<u32> {
        if n == 0 {
            return Ok(0);
        }
        self.fill(n)?;
        let mask = if n >= 32 {
            u32::MAX as u64
        } else {
            (1u64 << n) - 1
        };
        let v = (self.bit_buf & mask) as u32;
        self.bit_buf >>= n;
        self.bit_cnt -= n;
        Ok(v)
    }

    fn align_byte(&mut self) {
        let drop = self.bit_cnt % 8;
        self.bit_buf >>= drop;
        self.bit_cnt -= drop;
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Header,
    Stored(u32),
    Huffman,
    Done,
}

struct Inflater<'a, R: Read + Seek> {
    bits: BitReader<'a, R>,
    mode: Mode,
    lit: Huffman,
    dist: Huffman,
    window: Box<[u8; WINDOW_LEN]>,
    win_pos: usize,
    total_out: u64,
    pending_len: usize,
    pending_dist: u32,
    final_block: bool,
    finished: bool,
}

impl<'a, R: Read + Seek> Inflater<'a, R> {
    fn new(src: &'a mut R, compressed_size: u64) -> Self {
        Inflater {
            bits: BitReader::new(src, compressed_size),
            mode: Mode::Header,
            lit: Huffman::default(),
            dist: Huffman::default(),
            window: vec![0u8; WINDOW_LEN].into_boxed_slice().try_into().unwrap(),
            win_pos: 0,
            total_out: 0,
            pending_len: 0,
            pending_dist: 0,
            final_block: false,
            finished: false,
        }
    }

    fn read_output(&mut self, out: &mut [u8]) -> ZipResult<usize> {
        let mut written = 0usize;
        while written < out.len() && !self.finished {
            if self.pending_len > 0 {
                let dist = self.pending_dist as usize;
                while self.pending_len > 0 && written < out.len() {
                    let idx = (self.win_pos + WINDOW_LEN - dist) % WINDOW_LEN;
                    let b = self.window[idx];
                    out[written] = b;
                    written += 1;
                    self.window[self.win_pos] = b;
                    self.win_pos = (self.win_pos + 1) % WINDOW_LEN;
                    self.total_out += 1;
                    self.pending_len -= 1;
                }
                continue;
            }
            match self.mode {
                Mode::Header => {
                    let last = self.bits.bits(1)? != 0;
                    let btype = self.bits.bits(2)?;
                    self.final_block = last;
                    match btype {
                        0 => {
                            self.bits.align_byte();
                            let len = self.bits.bits(16)?;
                            let nlen = self.bits.bits(16)?;
                            if (len ^ 0xFFFF) != nlen {
                                return Err(ZipError::Format(
                                    "invalid stored block length".into(),
                                ));
                            }
                            self.mode = if len == 0 {
                                if last {
                                    Mode::Done
                                } else {
                                    Mode::Header
                                }
                            } else {
                                Mode::Stored(len)
                            };
                        }
                        1 => {
                            self.lit = Huffman::fixed_lit();
                            self.dist = Huffman::fixed_dist();
                            self.mode = Mode::Huffman;
                        }
                        2 => {
                            let (lit, dist) = self.read_dynamic_tables()?;
                            self.lit = lit;
                            self.dist = dist;
                            self.mode = Mode::Huffman;
                        }
                        _ => {
                            return Err(ZipError::Format("invalid deflate block type 3".into()))
                        }
                    }
                }
                Mode::Stored(n) => {
                    let avail = (out.len() - written).min(n as usize);
                    for _ in 0..avail {
                        let b = self.bits.bits(8)? as u8;
                        out[written] = b;
                        written += 1;
                        self.window[self.win_pos] = b;
                        self.win_pos = (self.win_pos + 1) % WINDOW_LEN;
                        self.total_out += 1;
                    }
                    let left = n - avail as u32;
                    self.mode = if left == 0 {
                        if self.final_block {
                            Mode::Done
                        } else {
                            Mode::Header
                        }
                    } else {
                        Mode::Stored(left)
                    };
                }
                Mode::Huffman => {
                    let sym = decode_symbol(&mut self.bits, &self.lit)?;
                    if sym < 256 {
                        let b = sym as u8;
                        out[written] = b;
                        written += 1;
                        self.window[self.win_pos] = b;
                        self.win_pos = (self.win_pos + 1) % WINDOW_LEN;
                        self.total_out += 1;
                    } else if sym == 256 {
                        self.mode = if self.final_block {
                            Mode::Done
                        } else {
                            Mode::Header
                        };
                    } else if sym <= 285 {
                        let li = (sym - 257) as usize;
                        let len = LEN_BASE[li] as usize
                            + self.bits.bits(LEN_EXTRA[li] as u32)? as usize;
                        let dsym = decode_symbol(&mut self.bits, &self.dist)? as usize;
                        if dsym >= DIST_BASE.len() {
                            return Err(ZipError::Format(
                                "invalid deflate distance code".into(),
                            ));
                        }
                        let dist = DIST_BASE[dsym] as u32
                            + self.bits.bits(DIST_EXTRA[dsym] as u32)?;
                        if dist as usize > WINDOW_LEN || dist as u64 > self.total_out {
                            return Err(ZipError::Format(
                                "deflate distance too far back".into(),
                            ));
                        }
                        self.pending_len = len;
                        self.pending_dist = dist;
                    } else {
                        return Err(ZipError::Format("invalid deflate length code".into()));
                    }
                }
                Mode::Done => {
                    self.finished = true;
                }
            }
        }
        Ok(written)
    }

    fn read_dynamic_tables(&mut self) -> ZipResult<(Huffman, Huffman)> {
        let hlit = self.bits.bits(5)? as usize + 257;
        let hdist = self.bits.bits(5)? as usize + 1;
        let hclen = self.bits.bits(4)? as usize + 4;
        let mut cl = [0u8; 19];
        for &idx in CODE_LENGTH_ORDER.iter().take(hclen) {
            cl[idx] = self.bits.bits(3)? as u8;
        }
        let cl_huff = Huffman::build(&cl)?;
        let total = hlit + hdist;
        let mut lengths = vec![0u8; total];
        let mut i = 0usize;
        while i < total {
            let sym = decode_symbol(&mut self.bits, &cl_huff)?;
            match sym {
                0..=15 => {
                    lengths[i] = sym as u8;
                    i += 1;
                }
                16 => {
                    if i == 0 {
                        return Err(ZipError::Format(
                            "deflate repeat code with no previous length".into(),
                        ));
                    }
                    let prev = lengths[i - 1];
                    let rep = 3 + self.bits.bits(2)? as usize;
                    if i + rep > total {
                        return Err(ZipError::Format(
                            "deflate code length repeat overflow".into(),
                        ));
                    }
                    for _ in 0..rep {
                        lengths[i] = prev;
                        i += 1;
                    }
                }
                17 => {
                    let rep = 3 + self.bits.bits(3)? as usize;
                    if i + rep > total {
                        return Err(ZipError::Format(
                            "deflate code length repeat overflow".into(),
                        ));
                    }
                    i += rep;
                }
                18 => {
                    let rep = 11 + self.bits.bits(7)? as usize;
                    if i + rep > total {
                        return Err(ZipError::Format(
                            "deflate code length repeat overflow".into(),
                        ));
                    }
                    i += rep;
                }
                _ => {
                    return Err(ZipError::Format(
                        "invalid deflate code length symbol".into(),
                    ))
                }
            }
        }
        if lengths[256] == 0 {
            return Err(ZipError::Format(
                "deflate dynamic table has no end-of-block code".into(),
            ));
        }
        let lit = Huffman::build(&lengths[..hlit])?;
        let dist = Huffman::build(&lengths[hlit..])?;
        Ok((lit, dist))
    }
}

const fn crc_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut i = 0usize;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
            k += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
}

static CRC_TABLE: [u32; 256] = crc_table();

fn crc32_update(crc: u32, data: &[u8]) -> u32 {
    let mut c = !crc;
    for &b in data {
        c = (c >> 8) ^ CRC_TABLE[((c ^ b as u32) & 0xFF) as usize];
    }
    !c
}
