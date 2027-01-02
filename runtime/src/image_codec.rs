// SPDX-License-Identifier: GPL-3.0-or-later
//! Clean-room, dependency-free image codecs.
//!
//! This module implements a small, self-contained set of image decoders and
//! encoders that mirror the shape of Android's `Bitmap`/`BitmapFactory`
//! surface:
//!
//! * PNG: decode (grayscale, RGB, palette, gray+alpha, RGBA; bit depths
//!   1/2/4/8/16; all five row filters; Adam7 interlacing; `tRNS`) and
//!   encode (RGBA8, adaptive row filtering).
//! * JPEG: baseline / extended-sequential (SOF0/SOF1) decode with Huffman
//!   coding, dequantization, IDCT, restart markers, 4:4:4 / 4:2:2 / 4:2:0
//!   (and 4:4:0) chroma subsampling, grayscale, YCbCr->RGB conversion.
//! * WebP: lossless (VP8L) decode per RFC 9649 including predictor, color
//!   and subtract-green transforms, color indexing, color cache, LZ77 and
//!   meta prefix codes. Lossy (VP8) and animated WebP are reported as
//!   `ImageError::Unsupported`.
//! * A `BitmapFactory` facade that decodes from bytes or a file path and
//!   exposes a bounds-only probe without decoding pixel data.
//!
//! The DEFLATE (RFC 1951) compressor/decompressor and the zlib wrapper
//! (RFC 1950) needed by PNG are implemented here as well, since the crate
//! intentionally has no dedicated compression dependency.

use std::fmt;
use std::fs;
use std::path::Path;
use std::sync::OnceLock;

/// Largest pixel count accepted while decoding or constructing images.
/// Protects against malicious headers that ask for gigabytes of pixels.
pub const MAX_IMAGE_PIXELS: usize = 1 << 26;
const MAX_IMAGE_DIMENSION: u32 = 0xffff;

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageError {
    Io(String),
    TooShort,
    UnknownFormat,
    NotPng,
    NotJpeg,
    NotWebp,
    BadCrc,
    Malformed(String),
    Unsupported(String),
}

fn malformed(msg: &str) -> ImageError {
    ImageError::Malformed(msg.to_string())
}

fn unsupported(msg: &str) -> ImageError {
    ImageError::Unsupported(msg.to_string())
}

impl fmt::Display for ImageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ImageError::Io(msg) => write!(f, "i/o error: {msg}"),
            ImageError::TooShort => write!(f, "unexpected end of image data"),
            ImageError::UnknownFormat => write!(f, "unrecognized image format"),
            ImageError::NotPng => write!(f, "not a PNG image"),
            ImageError::NotJpeg => write!(f, "not a JPEG image"),
            ImageError::NotWebp => write!(f, "not a WebP image"),
            ImageError::BadCrc => write!(f, "checksum mismatch"),
            ImageError::Malformed(msg) => write!(f, "malformed image data: {msg}"),
            ImageError::Unsupported(msg) => write!(f, "unsupported image feature: {msg}"),
        }
    }
}

impl std::error::Error for ImageError {}

impl From<std::io::Error> for ImageError {
    fn from(e: std::io::Error) -> Self {
        ImageError::Io(e.to_string())
    }
}

// ---------------------------------------------------------------------------
// Image container
// ---------------------------------------------------------------------------

/// Decoded image: tightly packed RGBA8 pixels in row-major order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    /// `width * height * 4` bytes, R, G, B, A order.
    pub pixels: Vec<u8>,
}

impl Image {
    fn checked_len(width: u32, height: u32) -> Result<usize, ImageError> {
        if width == 0 || height == 0 {
            return Err(malformed("image has zero dimension"));
        }
        if width > MAX_IMAGE_DIMENSION || height > MAX_IMAGE_DIMENSION {
            return Err(unsupported("image dimensions are too large"));
        }
        let pixels = (width as usize)
            .checked_mul(height as usize)
            .ok_or_else(|| unsupported("image dimensions are too large"))?;
        if pixels > MAX_IMAGE_PIXELS {
            return Err(unsupported("image dimensions are too large"));
        }
        Ok(pixels * 4)
    }

    /// Allocate a fully transparent (0,0,0,0) image.
    pub fn new(width: u32, height: u32) -> Result<Self, ImageError> {
        let len = Self::checked_len(width, height)?;
        Ok(Self { width, height, pixels: vec![0; len] })
    }

    /// Build an image from a tightly packed RGBA8 buffer.
    pub fn from_rgba(width: u32, height: u32, pixels: Vec<u8>) -> Result<Self, ImageError> {
        let len = Self::checked_len(width, height)?;
        if pixels.len() != len {
            return Err(malformed("pixel buffer size does not match dimensions"));
        }
        Ok(Self { width, height, pixels })
    }

    /// Build an image from a tightly packed RGB8 buffer (alpha forced to 255).
    pub fn from_rgb(width: u32, height: u32, rgb: &[u8]) -> Result<Self, ImageError> {
        let len = Self::checked_len(width, height)?;
        if rgb.len() != len / 4 * 3 {
            return Err(malformed("pixel buffer size does not match dimensions"));
        }
        let mut pixels = Vec::with_capacity(len);
        for chunk in rgb.chunks_exact(3) {
            pixels.extend_from_slice(chunk);
            pixels.push(255);
        }
        Ok(Self { width, height, pixels })
    }

    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let idx = ((y as usize) * (self.width as usize) + (x as usize)) * 4;
        [self.pixels[idx], self.pixels[idx + 1], self.pixels[idx + 2], self.pixels[idx + 3]]
    }

    pub fn set_pixel(&mut self, x: u32, y: u32, rgba: [u8; 4]) {
        let idx = ((y as usize) * (self.width as usize) + (x as usize)) * 4;
        self.pixels[idx..idx + 4].copy_from_slice(&rgba);
    }

    /// Byte offset of the start of row `y`.
    pub fn row_offset(&self, y: u32) -> usize {
        y as usize * self.width as usize * 4
    }
}

/// Recognized container formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFormat {
    Png,
    Jpeg,
    WebP,
}

/// Sniff the image container format from its magic bytes.
pub fn detect_format(bytes: &[u8]) -> Option<ImageFormat> {
    if bytes.len() >= 8 && bytes[..8] == PNG_SIGNATURE {
        Some(ImageFormat::Png)
    } else if bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
        Some(ImageFormat::Jpeg)
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some(ImageFormat::WebP)
    } else {
        None
    }
}

/// Decode an image, dispatching on the container signature.
pub fn decode_image(bytes: &[u8]) -> Result<Image, ImageError> {
    match detect_format(bytes) {
        Some(ImageFormat::Png) => decode_png(bytes),
        Some(ImageFormat::Jpeg) => decode_jpeg(bytes),
        Some(ImageFormat::WebP) => decode_webp(bytes),
        None => Err(ImageError::UnknownFormat),
    }
}

/// Read the pixel dimensions of an image without decoding pixel data.
pub fn image_bounds(bytes: &[u8]) -> Result<(u32, u32), ImageError> {
    match detect_format(bytes) {
        Some(ImageFormat::Png) => png_bounds(bytes),
        Some(ImageFormat::Jpeg) => jpeg_bounds(bytes),
        Some(ImageFormat::WebP) => webp_bounds(bytes),
        None => Err(ImageError::UnknownFormat),
    }
}

/// `BitmapFactory`-style facade: decode bytes or files, and probe bounds.
pub struct BitmapFactory;

impl BitmapFactory {
    /// Decode PNG, JPEG or WebP bytes into an RGBA image.
    pub fn decode(bytes: &[u8]) -> Result<Image, ImageError> {
        decode_image(bytes)
    }

    /// Decode an image file from disk.
    pub fn decode_file(path: impl AsRef<Path>) -> Result<Image, ImageError> {
        let bytes = fs::read(path)?;
        decode_image(&bytes)
    }

    /// Read just the image dimensions (no pixel decoding).
    pub fn decode_bounds(bytes: &[u8]) -> Result<(u32, u32), ImageError> {
        image_bounds(bytes)
    }

    /// Read just the image dimensions of a file on disk.
    pub fn decode_bounds_file(path: impl AsRef<Path>) -> Result<(u32, u32), ImageError> {
        let bytes = fs::read(path)?;
        image_bounds(&bytes)
    }

    /// Sniff the container format.
    pub fn format(bytes: &[u8]) -> Option<ImageFormat> {
        detect_format(bytes)
    }
}

// ---------------------------------------------------------------------------
// Checksums
// ---------------------------------------------------------------------------

const fn crc32_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut i = 0usize;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
            k += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
}

static CRC32_TABLE: OnceLock<[u32; 256]> = OnceLock::new();

fn crc32(data: &[u8]) -> u32 {
    let table = CRC32_TABLE.get_or_init(crc32_table);
    let mut crc = 0xffff_ffffu32;
    for &b in data {
        crc = table[((crc ^ b as u32) & 0xff) as usize] ^ (crc >> 8);
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    const MOD: u32 = 65521;
    let mut a = 1u32;
    let mut b = 0u32;
    for &byte in data {
        a = (a + byte as u32) % MOD;
        b = (b + a) % MOD;
    }
    (b << 16) | a
}

// ---------------------------------------------------------------------------
// LSB-first bit reader / writer (DEFLATE and WebP lossless)
// ---------------------------------------------------------------------------

struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    buf: u64,
    nbits: u32,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0, buf: 0, nbits: 0 }
    }

    fn refill(&mut self, need: u32) {
        while self.nbits < need && self.pos < self.data.len() {
            self.buf |= (self.data[self.pos] as u64) << self.nbits;
            self.pos += 1;
            self.nbits += 8;
        }
    }

    fn read_bits(&mut self, n: u32) -> Result<u32, ImageError> {
        if n == 0 {
            return Ok(0);
        }
        if n > 32 {
            return Err(malformed("bit field wider than 32 bits"));
        }
        self.refill(n);
        if self.nbits < n {
            return Err(ImageError::TooShort);
        }
        let v = (self.buf & ((1u64 << n) - 1)) as u32;
        self.buf >>= n;
        self.nbits -= n;
        Ok(v)
    }

    fn read_bit(&mut self) -> Result<u32, ImageError> {
        self.read_bits(1)
    }

    fn align_byte(&mut self) {
        let drop = self.nbits % 8;
        self.buf >>= drop;
        self.nbits -= drop;
    }
}

struct BitWriter {
    out: Vec<u8>,
    buf: u64,
    nbits: u32,
}

impl BitWriter {
    fn new() -> Self {
        Self { out: Vec::new(), buf: 0, nbits: 0 }
    }

    /// Append the low `n` bits of `value`, least significant bit first.
    fn write_bits(&mut self, value: u32, n: u32) {
        self.buf |= (value as u64) << self.nbits;
        self.nbits += n;
        while self.nbits >= 8 {
            self.out.push((self.buf & 0xff) as u8);
            self.buf >>= 8;
            self.nbits -= 8;
        }
    }

    /// Append the low `n` bits of `value`, most significant bit first.
    fn write_bits_msb(&mut self, value: u32, n: u32) {
        for i in (0..n).rev() {
            self.write_bits((value >> i) & 1, 1);
        }
    }

    fn finish(mut self) -> Vec<u8> {
        if self.nbits > 0 {
            self.out.push((self.buf & 0xff) as u8);
        }
        self.out
    }
}

// ---------------------------------------------------------------------------
// Canonical Huffman codes
// ---------------------------------------------------------------------------

/// Binary tree for canonical prefix codes. Codes are read from the bitstream
/// starting with the most significant bit of the canonical code.
#[derive(Clone, Debug)]
struct Huffman {
    /// Node children: `>= 0` is a node index, `-1` an invalid path and
    /// `<= -2` a leaf holding symbol `-v - 2`.
    nodes: Vec<[i32; 2]>,
    /// Set when the code has exactly one symbol (VP8L decodes it with zero
    /// bits consumed).
    single_symbol: Option<u16>,
}

impl Huffman {
    fn from_lengths(lengths: &[u8], max_bits: u8) -> Result<Self, ImageError> {
        let max_bits = max_bits as usize;
        let mut count = vec![0u32; max_bits + 1];
        let mut nonzero = 0usize;
        let mut only_symbol = 0u16;
        for (sym, &len) in lengths.iter().enumerate() {
            if len > 0 {
                if len as usize > max_bits {
                    return Err(malformed("prefix code length exceeds maximum"));
                }
                count[len as usize] += 1;
                nonzero += 1;
                only_symbol = sym as u16;
            }
        }
        let mut next_code = vec![0u32; max_bits + 1];
        let mut code = 0u32;
        for bits in 1..=max_bits {
            code = (code + count[bits - 1]) << 1;
            next_code[bits] = code;
            if code + count[bits] > (1u32 << bits) {
                return Err(malformed("oversubscribed prefix code"));
            }
        }
        let mut nodes: Vec<[i32; 2]> = vec![[-1, -1]];
        for (sym, &len) in lengths.iter().enumerate() {
            if len == 0 {
                continue;
            }
            let len = len as usize;
            let c = next_code[len];
            next_code[len] += 1;
            let mut node = 0usize;
            for i in (0..len).rev() {
                let bit = ((c >> i) & 1) as usize;
                if i == 0 {
                    nodes[node][bit] = -((sym as i32) + 2);
                } else {
                    let next = nodes[node][bit];
                    if next >= 0 {
                        node = next as usize;
                    } else if next == -1 {
                        nodes.push([-1, -1]);
                        let idx = (nodes.len() - 1) as i32;
                        nodes[node][bit] = idx;
                        node = idx as usize;
                    } else {
                        return Err(malformed("conflicting prefix code"));
                    }
                }
            }
        }
        let single_symbol = if nonzero == 1 { Some(only_symbol) } else { None };
        Ok(Self { nodes, single_symbol })
    }

    fn decode(&self, br: &mut BitReader) -> Result<u16, ImageError> {
        let mut node = 0usize;
        loop {
            let bit = br.read_bit()? as usize;
            let next = self.nodes[node][bit];
            if next >= 0 {
                node = next as usize;
            } else if next == -1 {
                return Err(malformed("invalid prefix code"));
            } else {
                return Ok((-next - 2) as u16);
            }
        }
    }

    /// Decode a VP8L symbol: a single-leaf tree consumes no bits.
    fn decode_vp8l(&self, br: &mut BitReader) -> Result<u16, ImageError> {
        if let Some(sym) = self.single_symbol {
            return Ok(sym);
        }
        self.decode(br)
    }
}

// ---------------------------------------------------------------------------
// DEFLATE (RFC 1951) and zlib (RFC 1950)
// ---------------------------------------------------------------------------

const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
    131, 163, 195, 227, 258,
];
const LEN_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12,
    13, 13,
];

static FIXED_LIT: OnceLock<Huffman> = OnceLock::new();
static FIXED_DIST: OnceLock<Huffman> = OnceLock::new();

fn fixed_tables() -> Result<(&'static Huffman, &'static Huffman), ImageError> {
    let lit = FIXED_LIT.get_or_init(|| {
        let mut lengths = [0u8; 288];
        for (i, l) in lengths.iter_mut().enumerate() {
            *l = match i {
                0..=143 => 8,
                144..=255 => 9,
                256..=279 => 7,
                _ => 8,
            };
        }
        Huffman::from_lengths(&lengths, 15).expect("fixed literal table")
    });
    let dist = FIXED_DIST.get_or_init(|| {
        let lengths = [5u8; 32];
        Huffman::from_lengths(&lengths, 15).expect("fixed distance table")
    });
    Ok((lit, dist))
}

fn read_dynamic_tables(
    br: &mut BitReader,
) -> Result<(Huffman, Huffman), ImageError> {
    let hlit = br.read_bits(5)? as usize + 257;
    let hdist = br.read_bits(5)? as usize + 1;
    let hclen = br.read_bits(4)? as usize + 4;
    if hlit > 286 || hdist > 30 {
        return Err(malformed("invalid DEFLATE code counts"));
    }
    const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
    let mut cl_lengths = [0u8; 19];
    for i in 0..hclen {
        cl_lengths[ORDER[i]] = br.read_bits(3)? as u8;
    }
    let cl_tree = Huffman::from_lengths(&cl_lengths, 7)?;
    let total = hlit + hdist;
    let mut lengths = vec![0u8; total];
    let mut i = 0usize;
    while i < total {
        let sym = cl_tree.decode(br)?;
        match sym {
            0..=15 => {
                lengths[i] = sym as u8;
                i += 1;
            }
            16 => {
                if i == 0 {
                    return Err(malformed("DEFLATE repeat with no previous length"));
                }
                let rep = 3 + br.read_bits(2)? as usize;
                let prev = lengths[i - 1];
                if i + rep > total {
                    return Err(malformed("DEFLATE code length repeat overflow"));
                }
                for _ in 0..rep {
                    lengths[i] = prev;
                    i += 1;
                }
            }
            17 => {
                let rep = 3 + br.read_bits(3)? as usize;
                if i + rep > total {
                    return Err(malformed("DEFLATE code length repeat overflow"));
                }
                i += rep;
            }
            18 => {
                let rep = 11 + br.read_bits(7)? as usize;
                if i + rep > total {
                    return Err(malformed("DEFLATE code length repeat overflow"));
                }
                i += rep;
            }
            _ => return Err(malformed("invalid DEFLATE code length symbol")),
        }
    }
    let lit = Huffman::from_lengths(&lengths[..hlit], 15)?;
    let dist = Huffman::from_lengths(&lengths[hlit..], 15)?;
    Ok((lit, dist))
}

fn inflate_block(
    br: &mut BitReader,
    out: &mut Vec<u8>,
    max_output: usize,
    lit: &Huffman,
    dist: &Huffman,
) -> Result<(), ImageError> {
    loop {
        let sym = lit.decode(br)? as usize;
        if sym < 256 {
            if out.len() >= max_output {
                return Err(malformed("DEFLATE output exceeds expected size"));
            }
            out.push(sym as u8);
        } else if sym == 256 {
            return Ok(());
        } else if sym <= 285 {
            let li = sym - 257;
            let len = LEN_BASE[li] as usize + br.read_bits(LEN_EXTRA[li] as u32)? as usize;
            let dsym = dist.decode(br)? as usize;
            if dsym > 29 {
                return Err(malformed("invalid DEFLATE distance code"));
            }
            let d = DIST_BASE[dsym] as usize + br.read_bits(DIST_EXTRA[dsym] as u32)? as usize;
            if d > out.len() {
                return Err(malformed("DEFLATE distance is too far back"));
            }
            if out.len() + len > max_output {
                return Err(malformed("DEFLATE output exceeds expected size"));
            }
            for _ in 0..len {
                let b = out[out.len() - d];
                out.push(b);
            }
        } else {
            return Err(malformed("invalid DEFLATE literal/length code"));
        }
    }
}

fn inflate_stream(br: &mut BitReader, max_output: usize) -> Result<Vec<u8>, ImageError> {
    let mut out: Vec<u8> = Vec::new();
    loop {
        let bfinal = br.read_bits(1)?;
        let btype = br.read_bits(2)?;
        match btype {
            0 => {
                br.align_byte();
                let len = br.read_bits(16)? as u16;
                let nlen = br.read_bits(16)? as u16;
                if len != !nlen {
                    return Err(malformed("DEFLATE stored block length mismatch"));
                }
                if out.len() + len as usize > max_output {
                    return Err(malformed("DEFLATE output exceeds expected size"));
                }
                for _ in 0..len {
                    out.push(br.read_bits(8)? as u8);
                }
            }
            1 => {
                let (lit, dist) = fixed_tables()?;
                inflate_block(br, &mut out, max_output, lit, dist)?;
            }
            2 => {
                let (lit, dist) = read_dynamic_tables(br)?;
                inflate_block(br, &mut out, max_output, &lit, &dist)?;
            }
            _ => return Err(malformed("invalid DEFLATE block type")),
        }
        if bfinal == 1 {
            break;
        }
    }
    Ok(out)
}

/// Inflate a zlib (RFC 1950) stream and verify its Adler-32 trailer.
fn inflate_zlib(data: &[u8], max_output: usize) -> Result<Vec<u8>, ImageError> {
    if data.len() < 2 {
        return Err(ImageError::TooShort);
    }
    let cmf = data[0];
    let flg = data[1];
    if cmf & 0x0f != 8 {
        return Err(malformed("zlib stream is not DEFLATE"));
    }
    if ((cmf as u16) << 8 | flg as u16) % 31 != 0 {
        return Err(malformed("invalid zlib header"));
    }
    if flg & 0x20 != 0 {
        return Err(unsupported("zlib preset dictionaries"));
    }
    if cmf >> 4 > 7 {
        return Err(malformed("invalid zlib window size"));
    }
    let mut br = BitReader::new(&data[2..]);
    let out = inflate_stream(&mut br, max_output)?;
    br.align_byte();
    let mut stored = 0u32;
    for _ in 0..4 {
        stored = (stored << 8) | br.read_bits(8)?;
    }
    if stored != adler32(&out) {
        return Err(ImageError::BadCrc);
    }
    Ok(out)
}

fn hash3(data: &[u8]) -> usize {
    let b0 = data[0] as usize;
    let b1 = data[1] as usize;
    let b2 = data[2] as usize;
    ((b0 << 10) ^ (b1 << 5) ^ b2) & 0x7fff
}

fn write_fixed_literal(w: &mut BitWriter, sym: u32) {
    if sym <= 143 {
        w.write_bits_msb(0x30 + sym, 8);
    } else {
        w.write_bits_msb(0x190 + (sym - 144), 9);
    }
}

fn write_fixed_length(w: &mut BitWriter, len: usize) {
    let mut idx = 28usize;
    for i in 0..29 {
        let base = LEN_BASE[i] as usize;
        let span = 1usize << LEN_EXTRA[i];
        if len >= base && len < base + span {
            idx = i;
            break;
        }
    }
    let sym = 257 + idx as u32;
    if sym <= 279 {
        w.write_bits_msb(sym - 256, 7);
    } else {
        w.write_bits_msb(0xc0 + (sym - 280), 8);
    }
    w.write_bits((len - LEN_BASE[idx] as usize) as u32, LEN_EXTRA[idx] as u32);
}

fn write_fixed_distance(w: &mut BitWriter, dist: usize) {
    let mut idx = 29usize;
    for i in 0..30 {
        let base = DIST_BASE[i] as usize;
        let span = 1usize << DIST_EXTRA[i];
        if dist >= base && dist < base + span {
            idx = i;
            break;
        }
    }
    w.write_bits_msb(idx as u32, 5);
    w.write_bits((dist - DIST_BASE[idx] as usize) as u32, DIST_EXTRA[idx] as u32);
}

/// Compress with a single fixed-Huffman DEFLATE block and greedy LZ77.
fn deflate_raw(input: &[u8]) -> Vec<u8> {
    let mut w = BitWriter::new();
    w.write_bits(1, 1); // BFINAL
    w.write_bits(1, 2); // BTYPE = fixed Huffman
    let mut head = vec![u32::MAX; 1 << 15];
    let mut prev = vec![u32::MAX; input.len()];
    let mut pos = 0usize;
    while pos < input.len() {
        let mut best_len = 0usize;
        let mut best_dist = 0usize;
        if pos + 3 <= input.len() {
            let h = hash3(&input[pos..]);
            let mut cand = head[h];
            let mut chain = 0;
            while cand != u32::MAX && chain < 64 {
                let c = cand as usize;
                let dist = pos - c;
                if dist == 0 || dist > 32768 {
                    break;
                }
                let max_len = (input.len() - pos).min(258);
                let mut l = 0;
                while l < max_len && input[c + l] == input[pos + l] {
                    l += 1;
                }
                if l > best_len {
                    best_len = l;
                    best_dist = dist;
                    if l >= 128 {
                        break;
                    }
                }
                cand = prev[c];
                chain += 1;
            }
            prev[pos] = head[h];
            head[h] = pos as u32;
        }
        if best_len >= 3 {
            write_fixed_length(&mut w, best_len);
            write_fixed_distance(&mut w, best_dist);
            for k in 1..best_len {
                let p = pos + k;
                if p + 3 <= input.len() {
                    let h = hash3(&input[p..]);
                    prev[p] = head[h];
                    head[h] = p as u32;
                }
            }
            pos += best_len;
        } else {
            write_fixed_literal(&mut w, input[pos] as u32);
            pos += 1;
        }
    }
    w.write_bits_msb(0, 7); // end of block (symbol 256)
    w.finish()
}

/// Compress into a zlib (RFC 1950) stream.
pub fn zlib_compress(data: &[u8]) -> Vec<u8> {
    let mut out = vec![0x78, 0x01];
    out.extend_from_slice(&deflate_raw(data));
    out.extend_from_slice(&adler32(data).to_be_bytes());
    out
}

/// Decompress a zlib (RFC 1950) stream, rejecting output beyond `max_output`.
pub fn zlib_decompress(data: &[u8], max_output: usize) -> Result<Vec<u8>, ImageError> {
    inflate_zlib(data, max_output)
}

// ---------------------------------------------------------------------------
// PNG
// ---------------------------------------------------------------------------

const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];

#[derive(Debug, Clone, Copy)]
struct PngHeader {
    width: u32,
    height: u32,
    bit_depth: u8,
    color_type: u8,
    interlace: u8,
}

impl PngHeader {
    fn channels(&self) -> usize {
        match self.color_type {
            0 => 1,
            2 => 3,
            3 => 1,
            4 => 2,
            6 => 4,
            _ => 1,
        }
    }

    fn bits_per_pixel(&self) -> usize {
        self.channels() * self.bit_depth as usize
    }

    fn row_bytes(&self, width: usize) -> usize {
        (width * self.bits_per_pixel() + 7) / 8
    }

    fn filter_bpp(&self) -> usize {
        ((self.bits_per_pixel() + 7) / 8).max(1)
    }
}

fn parse_ihdr(data: &[u8]) -> Result<PngHeader, ImageError> {
    if data.len() != 13 {
        return Err(malformed("PNG IHDR chunk is not 13 bytes"));
    }
    let width = u32::from_be_bytes([data[0], data[1], data[2], data[3]]);
    let height = u32::from_be_bytes([data[4], data[5], data[6], data[7]]);
    let bit_depth = data[8];
    let color_type = data[9];
    let compression = data[10];
    let filter = data[11];
    let interlace = data[12];
    if width == 0 || height == 0 {
        return Err(malformed("PNG image has zero dimension"));
    }
    if compression != 0 {
        return Err(unsupported("PNG compression method"));
    }
    if filter != 0 {
        return Err(unsupported("PNG filter method"));
    }
    if interlace > 1 {
        return Err(unsupported("PNG interlace method"));
    }
    let valid_depth = match color_type {
        0 => matches!(bit_depth, 1 | 2 | 4 | 8 | 16),
        2 => matches!(bit_depth, 8 | 16),
        3 => matches!(bit_depth, 1 | 2 | 4 | 8),
        4 => matches!(bit_depth, 8 | 16),
        6 => matches!(bit_depth, 8 | 16),
        _ => return Err(unsupported("PNG color type")),
    };
    if !valid_depth {
        return Err(unsupported("PNG bit depth for color type"));
    }
    Ok(PngHeader { width, height, bit_depth, color_type, interlace })
}

pub fn png_bounds(bytes: &[u8]) -> Result<(u32, u32), ImageError> {
    if bytes.len() < 8 {
        return Err(ImageError::TooShort);
    }
    if bytes[..8] != PNG_SIGNATURE {
        return Err(ImageError::NotPng);
    }
    if bytes.len() < 8 + 8 + 13 + 4 || &bytes[12..16] != b"IHDR" {
        return Err(ImageError::TooShort);
    }
    let h = parse_ihdr(&bytes[16..29])?;
    Ok((h.width, h.height))
}

fn paeth(a: i32, b: i32, c: i32) -> i32 {
    let p = a + b - c;
    let pa = (p - a).abs();
    let pb = (p - b).abs();
    let pc = (p - c).abs();
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

fn unfilter_rows(
    raw: &[u8],
    offset: &mut usize,
    height: usize,
    bpp: usize,
    row_bytes: usize,
) -> Result<Vec<u8>, ImageError> {
    let mut out = vec![0u8; height * row_bytes];
    let mut prev = vec![0u8; row_bytes];
    for y in 0..height {
        if *offset + 1 + row_bytes > raw.len() {
            return Err(ImageError::TooShort);
        }
        let filter = raw[*offset];
        *offset += 1;
        let row_in = &raw[*offset..*offset + row_bytes];
        *offset += row_bytes;
        let row_out = &mut out[y * row_bytes..(y + 1) * row_bytes];
        for i in 0..row_bytes {
            let a = if i >= bpp { row_out[i - bpp] as i32 } else { 0 };
            let b = prev[i] as i32;
            let c = if i >= bpp { prev[i - bpp] as i32 } else { 0 };
            let x = row_in[i] as i32;
            let v = match filter {
                0 => x,
                1 => x + a,
                2 => x + b,
                3 => x + ((a + b) >> 1),
                4 => x + paeth(a, b, c),
                _ => return Err(malformed("unknown PNG row filter")),
            };
            row_out[i] = v as u8;
        }
        prev.copy_from_slice(row_out);
    }
    Ok(out)
}

fn png_sample(row: &[u8], index: usize, depth: u8) -> u16 {
    match depth {
        8 => row[index] as u16,
        16 => ((row[index * 2] as u16) << 8) | row[index * 2 + 1] as u16,
        _ => {
            let d = depth as usize;
            let per_byte = 8 / d;
            let byte = row[index / per_byte];
            let shift = 8 - d * ((index % per_byte) + 1);
            ((byte >> shift) & ((1u8 << d) - 1)) as u16
        }
    }
}

fn scale_gray(v: u16, depth: u8) -> u8 {
    match depth {
        1 => (v * 255) as u8,
        2 => (v * 85) as u8,
        4 => (v * 17) as u8,
        8 => v as u8,
        _ => (v >> 8) as u8,
    }
}

fn expand_png_row(
    hdr: &PngHeader,
    row: &[u8],
    run_width: usize,
    palette: &[[u8; 3]],
    trns: Option<&[u8]>,
    out: &mut [u8],
    out_width: usize,
    x0: usize,
    y: usize,
    step: usize,
) -> Result<(), ImageError> {
    let depth = hdr.bit_depth;
    for x in 0..run_width {
        let (r, g, b, a): (u8, u8, u8, u8) = match hdr.color_type {
            0 => {
                let s = png_sample(row, x, depth);
                let gray = scale_gray(s, depth);
                let alpha = match trns {
                    Some(t) if t.len() >= 2 => {
                        let tv = ((t[0] as u16) << 8) | t[1] as u16;
                        if tv == s { 0 } else { 255 }
                    }
                    _ => 255,
                };
                (gray, gray, gray, alpha)
            }
            2 => {
                let r16 = png_sample(row, x * 3, depth);
                let g16 = png_sample(row, x * 3 + 1, depth);
                let b16 = png_sample(row, x * 3 + 2, depth);
                let alpha = match trns {
                    Some(t) if t.len() >= 6 => {
                        let tr = ((t[0] as u16) << 8) | t[1] as u16;
                        let tg = ((t[2] as u16) << 8) | t[3] as u16;
                        let tb = ((t[4] as u16) << 8) | t[5] as u16;
                        if r16 == tr && g16 == tg && b16 == tb { 0 } else { 255 }
                    }
                    _ => 255,
                };
                let r = if depth == 16 { (r16 >> 8) as u8 } else { r16 as u8 };
                let g = if depth == 16 { (g16 >> 8) as u8 } else { g16 as u8 };
                let b = if depth == 16 { (b16 >> 8) as u8 } else { b16 as u8 };
                (r, g, b, alpha)
            }
            3 => {
                let idx = png_sample(row, x, depth) as usize;
                if idx >= palette.len() {
                    return Err(malformed("PNG palette index out of range"));
                }
                let c = palette[idx];
                let alpha = match trns {
                    Some(t) if idx < t.len() => t[idx],
                    _ => 255,
                };
                (c[0], c[1], c[2], alpha)
            }
            4 => {
                let s = png_sample(row, x * 2, depth);
                let gray = scale_gray(s, depth);
                let a16 = png_sample(row, x * 2 + 1, depth);
                let alpha = if depth == 16 { (a16 >> 8) as u8 } else { a16 as u8 };
                (gray, gray, gray, alpha)
            }
            _ => {
                let r16 = png_sample(row, x * 4, depth);
                let g16 = png_sample(row, x * 4 + 1, depth);
                let b16 = png_sample(row, x * 4 + 2, depth);
                let a16 = png_sample(row, x * 4 + 3, depth);
                let conv = |v: u16| if depth == 16 { (v >> 8) as u8 } else { v as u8 };
                (conv(r16), conv(g16), conv(b16), conv(a16))
            }
        };
        let px = x0 + x * step;
        let idx = (y * out_width + px) * 4;
        out[idx] = r;
        out[idx + 1] = g;
        out[idx + 2] = b;
        out[idx + 3] = a;
    }
    Ok(())
}

pub fn decode_png(bytes: &[u8]) -> Result<Image, ImageError> {
    if bytes.len() < 8 {
        return Err(ImageError::TooShort);
    }
    if bytes[..8] != PNG_SIGNATURE {
        return Err(ImageError::NotPng);
    }
    let mut pos = 8usize;
    let mut header: Option<PngHeader> = None;
    let mut palette: Vec<[u8; 3]> = Vec::new();
    let mut has_plte = false;
    let mut trns: Option<Vec<u8>> = None;
    let mut idat: Vec<u8> = Vec::new();
    let mut saw_iend = false;
    let mut first = true;
    while pos + 12 <= bytes.len() {
        let len = u32::from_be_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]])
            as usize;
        let ctype = &bytes[pos + 4..pos + 8];
        if pos + 12 + len > bytes.len() {
            return Err(ImageError::TooShort);
        }
        let data = &bytes[pos + 8..pos + 8 + len];
        let crc = u32::from_be_bytes([
            bytes[pos + 8 + len],
            bytes[pos + 9 + len],
            bytes[pos + 10 + len],
            bytes[pos + 11 + len],
        ]);
        if crc != crc32(&bytes[pos + 4..pos + 8 + len]) {
            return Err(ImageError::BadCrc);
        }
        if first && ctype != b"IHDR" {
            return Err(malformed("PNG does not start with IHDR"));
        }
        first = false;
        match ctype {
            b"IHDR" => {
                if header.is_some() {
                    return Err(malformed("duplicate PNG IHDR"));
                }
                header = Some(parse_ihdr(data)?);
            }
            b"PLTE" => {
                if data.is_empty() || data.len() % 3 != 0 || data.len() > 768 {
                    return Err(malformed("invalid PNG palette"));
                }
                palette = data.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
                has_plte = true;
            }
            b"tRNS" => {
                trns = Some(data.to_vec());
            }
            b"IDAT" => idat.extend_from_slice(data),
            b"IEND" => {
                saw_iend = true;
                break;
            }
            _ => {}
        }
        pos += 12 + len;
    }
    let hdr = header.ok_or(ImageError::TooShort)?;
    if !saw_iend {
        return Err(ImageError::TooShort);
    }
    if hdr.color_type == 3 && !has_plte {
        return Err(malformed("palette PNG is missing PLTE"));
    }
    let expected = Image::checked_len(hdr.width, hdr.height)?;
    let _ = expected;
    let width = hdr.width as usize;
    let height = hdr.height as usize;
    let bpp = hdr.filter_bpp();

    let passes: &[(usize, usize, usize, usize)] = if hdr.interlace == 0 {
        &[(0, 0, 1, 1)]
    } else {
        &[
            (0, 0, 8, 8),
            (4, 0, 8, 8),
            (0, 4, 4, 8),
            (2, 0, 4, 4),
            (0, 2, 2, 4),
            (1, 0, 2, 2),
            (0, 1, 1, 2),
        ]
    };
    let mut raw_size = 0usize;
    for &(x0, y0, dx, dy) in passes {
        let pw = if width > x0 { (width - x0 + dx - 1) / dx } else { 0 };
        let ph = if height > y0 { (height - y0 + dy - 1) / dy } else { 0 };
        if pw == 0 || ph == 0 {
            continue;
        }
        raw_size += ph * (1 + hdr.row_bytes(pw));
    }
    if idat.is_empty() {
        return Err(malformed("PNG has no image data"));
    }
    let raw = inflate_zlib(&idat, raw_size)?;
    if raw.len() != raw_size {
        return Err(malformed("PNG image data has unexpected size"));
    }

    let mut out = vec![0u8; width * height * 4];
    let mut offset = 0usize;
    for &(x0, y0, dx, dy) in passes {
        let pw = if width > x0 { (width - x0 + dx - 1) / dx } else { 0 };
        let ph = if height > y0 { (height - y0 + dy - 1) / dy } else { 0 };
        if pw == 0 || ph == 0 {
            continue;
        }
        let row_bytes = hdr.row_bytes(pw);
        let rows = unfilter_rows(&raw, &mut offset, ph, bpp, row_bytes)?;
        for ry in 0..ph {
            let row = &rows[ry * row_bytes..(ry + 1) * row_bytes];
            expand_png_row(
                &hdr,
                row,
                pw,
                &palette,
                trns.as_deref(),
                &mut out,
                width,
                x0,
                y0 + ry * dy,
                dx,
            )?;
        }
    }
    Image::from_rgba(hdr.width, hdr.height, out)
}

fn png_write_chunk(out: &mut Vec<u8>, ctype: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(ctype);
    out.extend_from_slice(data);
    let crc = crc32(&out[start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

/// Encode an image as a non-interlaced RGBA8 PNG using adaptive row filters.
pub fn encode_png(image: &Image) -> Result<Vec<u8>, ImageError> {
    let width = image.width as usize;
    let height = image.height as usize;
    if width == 0 || height == 0 || width > MAX_IMAGE_DIMENSION as usize || height > MAX_IMAGE_DIMENSION as usize {
        return Err(malformed("invalid image dimensions for PNG"));
    }
    if image.pixels.len() != width * height * 4 {
        return Err(malformed("pixel buffer size does not match dimensions"));
    }
    let row_bytes = width * 4;
    let mut raw = Vec::with_capacity((row_bytes + 1) * height);
    let mut prev = vec![0u8; row_bytes];
    let mut candidate = vec![0u8; row_bytes];
    let mut best_row = vec![0u8; row_bytes];
    for y in 0..height {
        let row = &image.pixels[y * row_bytes..(y + 1) * row_bytes];
        let mut best_filter = 0u8;
        let mut best_score = u64::MAX;
        for filter in 0..5u8 {
            let mut score = 0u64;
            for i in 0..row_bytes {
                let a = if i >= 4 { row[i - 4] as i32 } else { 0 };
                let b = prev[i] as i32;
                let c = if i >= 4 { prev[i - 4] as i32 } else { 0 };
                let x = row[i] as i32;
                let v = match filter {
                    0 => x,
                    1 => x - a,
                    2 => x - b,
                    3 => x - ((a + b) >> 1),
                    _ => x - paeth(a, b, c),
                };
                candidate[i] = v as u8;
                score += (v as i8 as i32).unsigned_abs() as u64;
            }
            if score < best_score {
                best_score = score;
                best_filter = filter;
                best_row.copy_from_slice(&candidate);
            }
        }
        raw.push(best_filter);
        raw.extend_from_slice(&best_row);
        prev.copy_from_slice(row);
    }
    let compressed = zlib_compress(&raw);
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&image.width.to_be_bytes());
    ihdr.extend_from_slice(&image.height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    let mut out = Vec::with_capacity(compressed.len() + 64);
    out.extend_from_slice(&PNG_SIGNATURE);
    png_write_chunk(&mut out, b"IHDR", &ihdr);
    png_write_chunk(&mut out, b"IDAT", &compressed);
    png_write_chunk(&mut out, b"IEND", &[]);
    Ok(out)
}

// ---------------------------------------------------------------------------
// JPEG (baseline and extended sequential, 8-bit Huffman)
// ---------------------------------------------------------------------------

const ZIGZAG: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27,
    20, 13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51,
    58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

struct JpegBitReader<'a> {
    data: &'a [u8],
    pos: usize,
    cur: u8,
    nbits: u32,
}

impl<'a> JpegBitReader<'a> {
    fn new(data: &'a [u8], pos: usize) -> Self {
        Self { data, pos, cur: 0, nbits: 0 }
    }

    fn next_byte(&mut self) -> Result<u8, ImageError> {
        if self.pos >= self.data.len() {
            return Err(ImageError::TooShort);
        }
        let b = self.data[self.pos];
        self.pos += 1;
        if b != 0xFF {
            return Ok(b);
        }
        if self.pos >= self.data.len() {
            return Err(ImageError::TooShort);
        }
        let mut m = self.data[self.pos];
        while m == 0xFF {
            self.pos += 1;
            if self.pos >= self.data.len() {
                return Err(ImageError::TooShort);
            }
            m = self.data[self.pos];
        }
        if m == 0x00 {
            self.pos += 1;
            return Ok(0xFF);
        }
        Err(malformed("unexpected marker inside JPEG entropy data"))
    }

    fn read_bit(&mut self) -> Result<u32, ImageError> {
        if self.nbits == 0 {
            self.cur = self.next_byte()?;
            self.nbits = 8;
        }
        self.nbits -= 1;
        Ok(((self.cur >> self.nbits) & 1) as u32)
    }

    fn read_bits(&mut self, n: u32) -> Result<u32, ImageError> {
        let mut v = 0u32;
        for _ in 0..n {
            v = (v << 1) | self.read_bit()?;
        }
        Ok(v)
    }

    fn align(&mut self) {
        self.nbits = 0;
    }

    fn consume_restart(&mut self) -> Result<(), ImageError> {
        self.align();
        let m = next_marker(self.data, &mut self.pos)?;
        if !(0xD0..=0xD7).contains(&m) {
            return Err(malformed("expected JPEG restart marker"));
        }
        Ok(())
    }
}

impl Huffman {
    fn decode_jpeg(&self, br: &mut JpegBitReader) -> Result<u16, ImageError> {
        let mut node = 0usize;
        loop {
            let bit = br.read_bit()? as usize;
            let next = self.nodes[node][bit];
            if next >= 0 {
                node = next as usize;
            } else if next == -1 {
                return Err(malformed("invalid JPEG Huffman code"));
            } else {
                return Ok((-next - 2) as u16);
            }
        }
    }
}

/// JPEG Huffman table: the canonical tree yields a position that is mapped
/// through the symbol list from the DHT segment.
#[derive(Clone)]
struct JpegHuffman {
    tree: Huffman,
    symbols: Vec<u8>,
}

impl JpegHuffman {
    fn decode(&self, br: &mut JpegBitReader) -> Result<u8, ImageError> {
        let pos = self.tree.decode_jpeg(br)? as usize;
        self.symbols
            .get(pos)
            .copied()
            .ok_or_else(|| malformed("JPEG Huffman symbol index out of range"))
    }
}

/// Locate the next marker (skipping fill bytes and stuffed `0xFF 0x00` pairs).
fn next_marker(data: &[u8], pos: &mut usize) -> Result<u8, ImageError> {
    let mut i = *pos;
    while i < data.len() {
        if data[i] != 0xFF {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < data.len() && data[j] == 0xFF {
            j += 1;
        }
        if j >= data.len() {
            return Err(ImageError::TooShort);
        }
        let m = data[j];
        if m == 0x00 {
            i = j + 1;
            continue;
        }
        *pos = j + 1;
        return Ok(m);
    }
    Err(ImageError::TooShort)
}

fn read_segment<'a>(data: &'a [u8], pos: &mut usize) -> Result<&'a [u8], ImageError> {
    if *pos + 2 > data.len() {
        return Err(ImageError::TooShort);
    }
    let len = u16::from_be_bytes([data[*pos], data[*pos + 1]]) as usize;
    if len < 2 || *pos + len > data.len() {
        return Err(malformed("invalid JPEG segment length"));
    }
    let payload = &data[*pos + 2..*pos + len];
    *pos += len;
    Ok(payload)
}

struct JpegComponent {
    id: u8,
    h: u8,
    v: u8,
    tq: u8,
    blocks_x: usize,
    blocks_y: usize,
    coeffs: Vec<i16>,
    dc_table: u8,
    ac_table: u8,
    dc_pred: i32,
}

struct JpegFrame {
    width: u32,
    height: u32,
    components: Vec<JpegComponent>,
    max_h: u8,
    max_v: u8,
    mcu_x: usize,
    mcu_y: usize,
}

fn parse_sof(data: &[u8], pos: &mut usize) -> Result<JpegFrame, ImageError> {
    let payload = read_segment(data, pos)?;
    if payload.len() < 6 {
        return Err(malformed("JPEG SOF segment is too short"));
    }
    let precision = payload[0];
    if precision != 8 {
        return Err(unsupported("JPEG sample precision other than 8 bits"));
    }
    let height = u16::from_be_bytes([payload[1], payload[2]]) as u32;
    let width = u16::from_be_bytes([payload[3], payload[4]]) as u32;
    let ncomp = payload[5] as usize;
    if width == 0 || height == 0 {
        return Err(malformed("JPEG has zero dimension"));
    }
    if ncomp == 0 {
        return Err(malformed("JPEG frame has no components"));
    }
    if payload.len() != 6 + ncomp * 3 {
        return Err(malformed("invalid JPEG SOF segment"));
    }
    let mut comps = Vec::with_capacity(ncomp);
    let mut max_h = 0u8;
    let mut max_v = 0u8;
    for i in 0..ncomp {
        let b = &payload[6 + i * 3..9 + i * 3];
        let id = b[0];
        let h = b[1] >> 4;
        let v = b[1] & 0x0f;
        let tq = b[2];
        if h == 0 || v == 0 {
            return Err(malformed("invalid JPEG sampling factors"));
        }
        if tq > 3 {
            return Err(malformed("invalid JPEG quantization table index"));
        }
        if comps.iter().any(|c: &JpegComponent| c.id == id) {
            return Err(malformed("duplicate JPEG component id"));
        }
        max_h = max_h.max(h);
        max_v = max_v.max(v);
        comps.push(JpegComponent {
            id,
            h,
            v,
            tq,
            blocks_x: 0,
            blocks_y: 0,
            coeffs: Vec::new(),
            dc_table: 0,
            ac_table: 0,
            dc_pred: 0,
        });
    }
    for c in &comps {
        if max_h % c.h != 0 || max_v % c.v != 0 {
            return Err(unsupported("JPEG non-integer chroma subsampling"));
        }
    }
    Image::checked_len(width, height)?;
    let mcu_x = (width as usize + max_h as usize * 8 - 1) / (max_h as usize * 8);
    let mcu_y = (height as usize + max_v as usize * 8 - 1) / (max_v as usize * 8);
    for c in comps.iter_mut() {
        c.blocks_x = mcu_x * c.h as usize;
        c.blocks_y = mcu_y * c.v as usize;
        c.coeffs = vec![0i16; c.blocks_x * c.blocks_y * 64];
    }
    Ok(JpegFrame { width, height, components: comps, max_h, max_v, mcu_x, mcu_y })
}

fn parse_dqt(data: &[u8], pos: &mut usize, quant: &mut [Option<[u16; 64]>; 4]) -> Result<(), ImageError> {
    let payload = read_segment(data, pos)?;
    let mut i = 0usize;
    while i < payload.len() {
        let pq_tq = payload[i];
        i += 1;
        let precision = pq_tq >> 4;
        let id = (pq_tq & 0x0f) as usize;
        if id > 3 || precision > 1 {
            return Err(malformed("invalid JPEG quantization table header"));
        }
        let mut table = [0u16; 64];
        if precision == 0 {
            if i + 64 > payload.len() {
                return Err(malformed("truncated JPEG DQT"));
            }
            for (k, &v) in payload[i..i + 64].iter().enumerate() {
                table[ZIGZAG[k]] = v as u16;
            }
            i += 64;
        } else {
            if i + 128 > payload.len() {
                return Err(malformed("truncated JPEG DQT"));
            }
            for k in 0..64 {
                table[ZIGZAG[k]] = u16::from_be_bytes([payload[i + 2 * k], payload[i + 2 * k + 1]]);
            }
            i += 128;
        }
        quant[id] = Some(table);
    }
    Ok(())
}

fn parse_dht(
    data: &[u8],
    pos: &mut usize,
    dc_tables: &mut [Option<JpegHuffman>; 4],
    ac_tables: &mut [Option<JpegHuffman>; 4],
) -> Result<(), ImageError> {
    let payload = read_segment(data, pos)?;
    let mut i = 0usize;
    while i < payload.len() {
        let tc_th = payload[i];
        i += 1;
        let class = tc_th >> 4;
        let id = (tc_th & 0x0f) as usize;
        if class > 1 || id > 3 {
            return Err(malformed("invalid JPEG Huffman table id"));
        }
        if i + 16 > payload.len() {
            return Err(malformed("truncated JPEG DHT"));
        }
        let mut counts = [0usize; 17];
        let mut total = 0usize;
        for l in 1..=16usize {
            counts[l] = payload[i + l - 1] as usize;
            total += counts[l];
        }
        if total > 256 {
            return Err(malformed("JPEG Huffman table is too large"));
        }
        i += 16;
        if i + total > payload.len() {
            return Err(malformed("truncated JPEG DHT symbols"));
        }
        let mut lengths = vec![0u8; total];
        let mut idx = 0usize;
        for l in 1..=16usize {
            for _ in 0..counts[l] {
                lengths[idx] = l as u8;
                idx += 1;
            }
        }
        let tree = Huffman::from_lengths(&lengths, 16)?;
        let symbols = payload[i..i + total].to_vec();
        i += total;
        let table = JpegHuffman { tree, symbols };
        if class == 0 {
            dc_tables[id] = Some(table);
        } else {
            ac_tables[id] = Some(table);
        }
    }
    Ok(())
}

fn extend(v: i32, bits: u8) -> i32 {
    if bits == 0 {
        return 0;
    }
    if v < (1 << (bits - 1)) {
        v - ((1 << bits) - 1)
    } else {
        v
    }
}

fn decode_block(
    reader: &mut JpegBitReader,
    comp: &mut JpegComponent,
    bx: usize,
    by: usize,
    dc_tables: &[Option<JpegHuffman>; 4],
    ac_tables: &[Option<JpegHuffman>; 4],
) -> Result<(), ImageError> {
    let dc = dc_tables[comp.dc_table as usize]
        .as_ref()
        .ok_or_else(|| malformed("missing JPEG DC Huffman table"))?;
    let ac = ac_tables[comp.ac_table as usize]
        .as_ref()
        .ok_or_else(|| malformed("missing JPEG AC Huffman table"))?;
    let mut block = [0i16; 64];
    let cat = dc.decode(reader)? as u32;
    if cat > 11 {
        return Err(malformed("invalid JPEG DC coefficient category"));
    }
    let diff = extend(reader.read_bits(cat)? as i32, cat as u8);
    comp.dc_pred += diff;
    block[0] = comp.dc_pred as i16;
    let mut k = 1usize;
    while k < 64 {
        let rs = ac.decode(reader)?;
        let r = (rs >> 4) as usize;
        let s = (rs & 0x0f) as u32;
        if s == 0 {
            if r == 15 {
                k += 16;
                continue;
            }
            break;
        }
        k += r;
        if k >= 64 {
            return Err(malformed("JPEG AC coefficient index overflow"));
        }
        if s > 10 {
            return Err(malformed("invalid JPEG AC coefficient category"));
        }
        let val = extend(reader.read_bits(s)? as i32, s as u8);
        block[ZIGZAG[k]] = val as i16;
        k += 1;
    }
    let base = (by * comp.blocks_x + bx) * 64;
    comp.coeffs[base..base + 64].copy_from_slice(&block);
    Ok(())
}

fn decode_scan(
    data: &[u8],
    mut pos: usize,
    frame: &mut JpegFrame,
    quant: &[Option<[u16; 64]>; 4],
    dc_tables: &[Option<JpegHuffman>; 4],
    ac_tables: &[Option<JpegHuffman>; 4],
    restart_interval: u16,
) -> Result<usize, ImageError> {
    let payload = read_segment(data, &mut pos)?;
    if payload.is_empty() {
        return Err(malformed("empty JPEG SOS segment"));
    }
    let ns = payload[0] as usize;
    if ns == 0 || ns > 4 || payload.len() != 1 + ns * 2 + 3 {
        return Err(malformed("invalid JPEG SOS segment"));
    }
    let mut scan_comps: Vec<usize> = Vec::with_capacity(ns);
    for i in 0..ns {
        let cs = payload[1 + i * 2];
        let td = payload[2 + i * 2] >> 4;
        let ta = payload[2 + i * 2] & 0x0f;
        if td > 3 || ta > 3 {
            return Err(malformed("invalid JPEG scan table selector"));
        }
        let idx = frame
            .components
            .iter()
            .position(|c| c.id == cs)
            .ok_or_else(|| malformed("JPEG scan references unknown component"))?;
        frame.components[idx].dc_table = td;
        frame.components[idx].ac_table = ta;
        scan_comps.push(idx);
    }
    let tail = &payload[1 + ns * 2..];
    if tail[0] != 0 || tail[1] != 63 || tail[2] != 0 {
        return Err(unsupported("progressive JPEG spectral selection"));
    }
    for &ci in &scan_comps {
        let c = &frame.components[ci];
        if dc_tables[c.dc_table as usize].is_none() {
            return Err(malformed("missing JPEG DC Huffman table"));
        }
        if ac_tables[c.ac_table as usize].is_none() {
            return Err(malformed("missing JPEG AC Huffman table"));
        }
        if quant[c.tq as usize].is_none() {
            return Err(malformed("missing JPEG quantization table"));
        }
    }
    for c in frame.components.iter_mut() {
        c.dc_pred = 0;
    }
    let mut reader = JpegBitReader::new(data, pos);
    let interval = restart_interval as usize;
    let mut restarts_left = interval;

    if ns == 1 {
        let ci = scan_comps[0];
        let c = &frame.components[ci];
        let bw = (frame.width as usize * c.h as usize + frame.max_h as usize * 8 - 1)
            / (frame.max_h as usize * 8);
        let bh = (frame.height as usize * c.v as usize + frame.max_v as usize * 8 - 1)
            / (frame.max_v as usize * 8);
        for by in 0..bh {
            for bx in 0..bw {
                if interval > 0 && restarts_left == 0 {
                    reader.consume_restart()?;
                    for comp in frame.components.iter_mut() {
                        comp.dc_pred = 0;
                    }
                    restarts_left = interval;
                }
                decode_block(
                    &mut reader,
                    &mut frame.components[ci],
                    bx,
                    by,
                    dc_tables,
                    ac_tables,
                )?;
                if interval > 0 {
                    restarts_left -= 1;
                }
            }
        }
    } else {
        let mcu_x = frame.mcu_x;
        let mcu_y = frame.mcu_y;
        for my in 0..mcu_y {
            for mx in 0..mcu_x {
                if interval > 0 && restarts_left == 0 {
                    reader.consume_restart()?;
                    for comp in frame.components.iter_mut() {
                        comp.dc_pred = 0;
                    }
                    restarts_left = interval;
                }
                for &ci in &scan_comps {
                    let h = frame.components[ci].h as usize;
                    let v = frame.components[ci].v as usize;
                    for vy in 0..v {
                        for hx in 0..h {
                            decode_block(
                                &mut reader,
                                &mut frame.components[ci],
                                mx * h + hx,
                                my * v + vy,
                                dc_tables,
                                ac_tables,
                            )?;
                        }
                    }
                }
                if interval > 0 {
                    restarts_left -= 1;
                }
            }
        }
    }
    reader.align();
    Ok(reader.pos)
}

fn jpeg_cos() -> &'static [[f32; 8]; 8] {
    static TABLE: OnceLock<[[f32; 8]; 8]> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut t = [[0f32; 8]; 8];
        for (x, row) in t.iter_mut().enumerate() {
            for (u, v) in row.iter_mut().enumerate() {
                *v = (((2 * x + 1) as f32) * (u as f32) * std::f32::consts::PI / 16.0).cos();
            }
        }
        t
    })
}

fn idct_block(coeffs: &[i16], qt: &[u16; 64], plane: &mut [u8], stride: usize, ox: usize, oy: usize) {
    const INV_SQRT2: f32 = std::f32::consts::FRAC_1_SQRT_2;
    let cos = jpeg_cos();
    let mut tmp = [0f32; 64];
    for row in 0..8 {
        for x in 0..8 {
            let mut s = 0f32;
            for u in 0..8 {
                let f = coeffs[row * 8 + u] as f32 * qt[row * 8 + u] as f32;
                if f != 0.0 {
                    let cu = if u == 0 { INV_SQRT2 } else { 1.0 };
                    s += cu * f * cos[x][u];
                }
            }
            tmp[row * 8 + x] = s;
        }
    }
    for col in 0..8 {
        for y in 0..8 {
            let mut s = 0f32;
            for v in 0..8 {
                let f = tmp[v * 8 + col];
                if f != 0.0 {
                    let cv = if v == 0 { INV_SQRT2 } else { 1.0 };
                    s += cv * f * cos[y][v];
                }
            }
            let val = s * 0.25 + 128.0;
            plane[(oy + y) * stride + ox + col] = val.round().clamp(0.0, 255.0) as u8;
        }
    }
}

fn render_jpeg(
    frame: &JpegFrame,
    quant: &[Option<[u16; 64]>; 4],
    adobe_transform: Option<u8>,
) -> Result<Image, ImageError> {
    let n = frame.components.len();
    if n != 1 && n != 3 {
        return Err(unsupported("JPEG with this number of color components"));
    }
    let is_rgb = if n == 3 {
        match adobe_transform {
            Some(t) => t == 0,
            None => {
                frame.components[0].id == b'R'
                    && frame.components[1].id == b'G'
                    && frame.components[2].id == b'B'
            }
        }
    } else {
        false
    };
    let width = frame.width as usize;
    let height = frame.height as usize;
    let max_h = frame.max_h as usize;
    let max_v = frame.max_v as usize;
    let mut planes: Vec<Vec<u8>> = Vec::with_capacity(n);
    for c in &frame.components {
        let qt = quant[c.tq as usize]
            .as_ref()
            .ok_or_else(|| malformed("missing JPEG quantization table"))?;
        let pw = c.blocks_x * 8;
        let ph = c.blocks_y * 8;
        let mut plane = vec![0u8; pw * ph];
        for by in 0..c.blocks_y {
            for bx in 0..c.blocks_x {
                let base = (by * c.blocks_x + bx) * 64;
                idct_block(&c.coeffs[base..base + 64], qt, &mut plane, pw, bx * 8, by * 8);
            }
        }
        let ch = c.h as usize;
        let cv = c.v as usize;
        if ch == max_h && cv == max_v {
            let mut full = vec![0u8; width * height];
            for y in 0..height {
                full[y * width..(y + 1) * width].copy_from_slice(&plane[y * pw..y * pw + width]);
            }
            planes.push(full);
        } else {
            // Chroma upsampling: centered bilinear interpolation. For the
            // common 2x subsampling ratios this is the classic 3:1 triangle
            // filter (matching libjpeg's fancy upsampling).
            let src_w = ((width * ch + max_h - 1) / max_h).min(pw).max(1);
            let src_h = ((height * cv + max_v - 1) / max_v).min(ph).max(1);
            let rx = ch as f32 / max_h as f32;
            let ry = cv as f32 / max_v as f32;
            let mut full = vec![0u8; width * height];
            for y in 0..height {
                let fy = ((y as f32 + 0.5) * ry - 0.5).max(0.0);
                let y0 = (fy.floor() as usize).min(src_h - 1);
                let y1 = (y0 + 1).min(src_h - 1);
                let wy = if y0 == y1 { 0.0 } else { fy - y0 as f32 };
                for x in 0..width {
                    let fx = ((x as f32 + 0.5) * rx - 0.5).max(0.0);
                    let x0 = (fx.floor() as usize).min(src_w - 1);
                    let x1 = (x0 + 1).min(src_w - 1);
                    let wx = if x0 == x1 { 0.0 } else { fx - x0 as f32 };
                    let p00 = plane[y0 * pw + x0] as f32;
                    let p10 = plane[y0 * pw + x1] as f32;
                    let p01 = plane[y1 * pw + x0] as f32;
                    let p11 = plane[y1 * pw + x1] as f32;
                    let top = p00 * (1.0 - wx) + p10 * wx;
                    let bot = p01 * (1.0 - wx) + p11 * wx;
                    let v = top * (1.0 - wy) + bot * wy;
                    full[y * width + x] = v.round().clamp(0.0, 255.0) as u8;
                }
            }
            planes.push(full);
        }
    }
    let mut out = vec![0u8; width * height * 4];
    for i in 0..width * height {
        let idx = i * 4;
        if n == 1 {
            let v = planes[0][i];
            out[idx] = v;
            out[idx + 1] = v;
            out[idx + 2] = v;
            out[idx + 3] = 255;
        } else {
            let vals = [planes[0][i], planes[1][i], planes[2][i]];
            let (r, g, b) = if is_rgb {
                (vals[0], vals[1], vals[2])
            } else {
                let yv = vals[0] as f32;
                let cb = vals[1] as f32 - 128.0;
                let cr = vals[2] as f32 - 128.0;
                let r = yv + 1.402 * cr;
                let g = yv - 0.344136 * cb - 0.714136 * cr;
                let b = yv + 1.772 * cb;
                (
                    r.round().clamp(0.0, 255.0) as u8,
                    g.round().clamp(0.0, 255.0) as u8,
                    b.round().clamp(0.0, 255.0) as u8,
                )
            };
            out[idx] = r;
            out[idx + 1] = g;
            out[idx + 2] = b;
            out[idx + 3] = 255;
        }
    }
    Image::from_rgba(frame.width, frame.height, out)
}

pub fn decode_jpeg(bytes: &[u8]) -> Result<Image, ImageError> {
    if bytes.len() < 2 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return Err(ImageError::NotJpeg);
    }
    let mut pos = 2usize;
    let mut quant: [Option<[u16; 64]>; 4] = [None, None, None, None];
    let mut dc_tables: [Option<JpegHuffman>; 4] = [None, None, None, None];
    let mut ac_tables: [Option<JpegHuffman>; 4] = [None, None, None, None];
    let mut frame: Option<JpegFrame> = None;
    let mut restart_interval: u16 = 0;
    let mut adobe_transform: Option<u8> = None;
    loop {
        let marker = next_marker(bytes, &mut pos)?;
        match marker {
            0xD9 => break,
            0xC0 | 0xC1 => {
                if frame.is_some() {
                    return Err(malformed("multiple JPEG frames are not supported"));
                }
                frame = Some(parse_sof(bytes, &mut pos)?);
            }
            0xC2 | 0xC6 | 0xCA | 0xCE => return Err(unsupported("progressive JPEG")),
            0xC3 | 0xC7 | 0xCB | 0xCF => return Err(unsupported("lossless JPEG")),
            0xC5 | 0xCD => return Err(unsupported("differential JPEG")),
            0xC9 => return Err(unsupported("arithmetic-coded JPEG")),
            0xC4 => parse_dht(bytes, &mut pos, &mut dc_tables, &mut ac_tables)?,
            0xDB => parse_dqt(bytes, &mut pos, &mut quant)?,
            0xDD => {
                let payload = read_segment(bytes, &mut pos)?;
                if payload.len() != 2 {
                    return Err(malformed("invalid JPEG DRI segment"));
                }
                restart_interval = u16::from_be_bytes([payload[0], payload[1]]);
            }
            0xDA => {
                let f = frame.as_mut().ok_or_else(|| malformed("JPEG scan before frame header"))?;
                pos = decode_scan(
                    bytes,
                    pos,
                    f,
                    &quant,
                    &dc_tables,
                    &ac_tables,
                    restart_interval,
                )?;
            }
            0xE0..=0xEF => {
                let payload = read_segment(bytes, &mut pos)?;
                if marker == 0xEE && payload.len() >= 12 && &payload[0..5] == b"Adobe" {
                    adobe_transform = Some(payload[11]);
                }
            }
            0xFE => {
                let _ = read_segment(bytes, &mut pos)?;
            }
            0xD0..=0xD7 => return Err(malformed("unexpected JPEG restart marker")),
            0x01 => {}
            _ => {
                let _ = read_segment(bytes, &mut pos)?;
            }
        }
    }
    let frame = frame.ok_or_else(|| malformed("JPEG has no frame header"))?;
    render_jpeg(&frame, &quant, adobe_transform)
}

pub fn jpeg_bounds(bytes: &[u8]) -> Result<(u32, u32), ImageError> {
    if bytes.len() < 2 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return Err(ImageError::NotJpeg);
    }
    let mut pos = 2usize;
    loop {
        let marker = next_marker(bytes, &mut pos)?;
        match marker {
            0xD9 => return Err(malformed("JPEG has no frame header")),
            0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF => {
                if pos + 7 > bytes.len() {
                    return Err(ImageError::TooShort);
                }
                let height = u16::from_be_bytes([bytes[pos + 3], bytes[pos + 4]]) as u32;
                let width = u16::from_be_bytes([bytes[pos + 5], bytes[pos + 6]]) as u32;
                if width == 0 || height == 0 {
                    return Err(malformed("JPEG has zero dimension"));
                }
                return Ok((width, height));
            }
            0x01 | 0xD0..=0xD7 | 0xD8 => {}
            _ => {
                let _ = read_segment(bytes, &mut pos)?;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// WebP container and VP8L lossless decoder
// ---------------------------------------------------------------------------

fn riff_chunks(bytes: &[u8]) -> Result<Vec<([u8; 4], &[u8])>, ImageError> {
    if bytes.len() < 12 {
        return Err(ImageError::TooShort);
    }
    if &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
        return Err(ImageError::NotWebp);
    }
    let riff_size = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
    if riff_size < 4 {
        return Err(malformed("invalid WebP RIFF size"));
    }
    let end = riff_size.saturating_add(8).min(bytes.len());
    let mut chunks = Vec::new();
    let mut pos = 12usize;
    while pos + 8 <= end {
        let fourcc = [bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]];
        let size = u32::from_le_bytes([
            bytes[pos + 4],
            bytes[pos + 5],
            bytes[pos + 6],
            bytes[pos + 7],
        ]) as usize;
        pos += 8;
        if pos + size > end {
            return Err(ImageError::TooShort);
        }
        chunks.push((fourcc, &bytes[pos..pos + size]));
        pos += size + (size & 1);
    }
    Ok(chunks)
}

pub fn decode_webp(bytes: &[u8]) -> Result<Image, ImageError> {
    let chunks = riff_chunks(bytes)?;
    let mut vp8l: Option<&[u8]> = None;
    let mut has_vp8 = false;
    for (fourcc, payload) in &chunks {
        match fourcc {
            b"VP8L" => vp8l = Some(payload),
            b"VP8 " => has_vp8 = true,
            b"ANIM" | b"ANMF" => return Err(unsupported("animated WebP")),
            _ => {}
        }
    }
    if let Some(payload) = vp8l {
        decode_vp8l(payload)
    } else if has_vp8 {
        Err(unsupported("lossy WebP (VP8) decoding"))
    } else {
        Err(malformed("WebP has no image bitstream"))
    }
}

pub fn webp_bounds(bytes: &[u8]) -> Result<(u32, u32), ImageError> {
    let chunks = riff_chunks(bytes)?;
    for (fourcc, payload) in &chunks {
        match fourcc {
            b"VP8L" => {
                if payload.len() < 5 {
                    return Err(ImageError::TooShort);
                }
                if payload[0] != 0x2f {
                    return Err(malformed("bad VP8L signature"));
                }
                let bits = u32::from_le_bytes([payload[1], payload[2], payload[3], payload[4]]);
                let width = (bits & 0x3fff) + 1;
                let height = ((bits >> 14) & 0x3fff) + 1;
                return Ok((width, height));
            }
            b"VP8 " => {
                if payload.len() < 10 {
                    return Err(ImageError::TooShort);
                }
                if payload[3] != 0x9d || payload[4] != 0x01 || payload[5] != 0x2a {
                    return Err(malformed("bad VP8 start code"));
                }
                if payload[0] & 1 != 0 {
                    return Err(unsupported("WebP VP8 frame is not a keyframe"));
                }
                let width = (u16::from_le_bytes([payload[6], payload[7]]) & 0x3fff) as u32;
                let height = (u16::from_le_bytes([payload[8], payload[9]]) & 0x3fff) as u32;
                if width == 0 || height == 0 {
                    return Err(malformed("WebP has zero dimension"));
                }
                return Ok((width, height));
            }
            b"VP8X" => {
                if payload.len() < 10 {
                    return Err(ImageError::TooShort);
                }
                let width = 1 + (payload[4] as u32 | (payload[5] as u32) << 8 | (payload[6] as u32) << 16);
                let height = 1 + (payload[7] as u32 | (payload[8] as u32) << 8 | (payload[9] as u32) << 16);
                return Ok((width, height));
            }
            _ => {}
        }
    }
    Err(malformed("WebP has no image bitstream"))
}

const VP8L_DIST_MAP: [(i32, i32); 120] = [
    (0, 1), (1, 0), (1, 1), (-1, 1), (0, 2), (2, 0), (1, 2), (-1, 2), (2, 1), (-2, 1),
    (2, 2), (-2, 2), (0, 3), (3, 0), (1, 3), (-1, 3), (3, 1), (-3, 1), (2, 3), (-2, 3),
    (3, 2), (-3, 2), (0, 4), (4, 0), (1, 4), (-1, 4), (4, 1), (-4, 1), (3, 3), (-3, 3),
    (2, 4), (-2, 4), (4, 2), (-4, 2), (0, 5), (3, 4), (-3, 4), (4, 3), (-4, 3), (5, 0),
    (1, 5), (-1, 5), (5, 1), (-5, 1), (2, 5), (-2, 5), (5, 2), (-5, 2), (4, 4), (-4, 4),
    (3, 5), (-3, 5), (5, 3), (-5, 3), (0, 6), (6, 0), (1, 6), (-1, 6), (6, 1), (-6, 1),
    (2, 6), (-2, 6), (6, 2), (-6, 2), (4, 5), (-4, 5), (5, 4), (-5, 4), (3, 6), (-3, 6),
    (6, 3), (-6, 3), (0, 7), (7, 0), (1, 7), (-1, 7), (5, 5), (-5, 5), (7, 1), (-7, 1),
    (4, 6), (-4, 6), (6, 4), (-6, 4), (2, 7), (-2, 7), (7, 2), (-7, 2), (3, 7), (-3, 7),
    (7, 3), (-7, 3), (5, 6), (-5, 6), (6, 5), (-6, 5), (8, 0), (4, 7), (-4, 7), (7, 4),
    (-7, 4), (8, 1), (8, 2), (6, 6), (-6, 6), (8, 3), (5, 7), (-5, 7), (7, 5), (-7, 5),
    (8, 4), (6, 7), (-6, 7), (7, 6), (-7, 6), (8, 5), (7, 7), (-7, 7), (8, 6), (8, 7),
];

fn sub_sample_size(size: usize, bits: u32) -> usize {
    (size + (1usize << bits) - 1) >> bits
}

fn vp8l_prefix_value(br: &mut BitReader, prefix_code: u32) -> Result<u32, ImageError> {
    if prefix_code < 4 {
        return Ok(prefix_code + 1);
    }
    let extra_bits = (prefix_code - 2) >> 1;
    let offset = (2 + (prefix_code & 1)) << extra_bits;
    Ok(offset + br.read_bits(extra_bits)? + 1)
}

fn vp8l_distance(width: usize, code: u32) -> usize {
    if code > 120 {
        (code - 120) as usize
    } else {
        let (xi, yi) = VP8L_DIST_MAP[(code - 1) as usize];
        let d = xi + yi * width as i32;
        if d < 1 {
            1
        } else {
            d as usize
        }
    }
}

enum Vp8lTransform {
    Predictor { size_bits: u32, width: usize, data: Vec<u32> },
    Color { size_bits: u32, width: usize, data: Vec<u32> },
    SubtractGreen,
    ColorIndexing { width_bits: u32, orig_width: usize, table: Vec<u32> },
}

struct Vp8lGroup {
    green: Huffman,
    red: Huffman,
    blue: Huffman,
    alpha: Huffman,
    dist: Huffman,
}

fn read_vp8l_huffman(br: &mut BitReader, alphabet_size: usize) -> Result<Huffman, ImageError> {
    if br.read_bit()? == 1 {
        let num_symbols = br.read_bits(1)? as usize + 1;
        let first_8 = br.read_bits(1)?;
        let sym0 = br.read_bits(1 + 7 * first_8)? as usize;
        if sym0 >= alphabet_size {
            return Err(malformed("VP8L simple prefix code symbol out of range"));
        }
        let mut lengths = vec![0u8; alphabet_size];
        lengths[sym0] = 1;
        if num_symbols == 2 {
            let sym1 = br.read_bits(8)? as usize;
            if sym1 >= alphabet_size {
                return Err(malformed("VP8L simple prefix code symbol out of range"));
            }
            lengths[sym1] = 1;
        }
        Huffman::from_lengths(&lengths, 15)
    } else {
        let num_code_lengths = br.read_bits(4)? as usize + 4;
        const ORDER: [usize; 19] =
            [17, 18, 0, 1, 2, 3, 4, 5, 16, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];
        let mut cl = [0u8; 19];
        for i in 0..num_code_lengths {
            cl[ORDER[i]] = br.read_bits(3)? as u8;
        }
        let cl_tree = Huffman::from_lengths(&cl, 7)?;
        let max_symbol = if br.read_bit()? == 0 {
            alphabet_size
        } else {
            let nbits = 2 + 2 * br.read_bits(3)?;
            let m = 2 + br.read_bits(nbits)? as usize;
            if m > alphabet_size {
                return Err(malformed("VP8L max symbol exceeds alphabet size"));
            }
            m
        };
        let mut lengths = vec![0u8; alphabet_size];
        let mut i = 0usize;
        let mut prev = 8u8;
        // `max_symbol` bounds the number of code-length tokens (literal
        // lengths or repeat runs), not the number of symbols they write; a
        // repeat run may write past that count as long as it stays inside
        // the alphabet.
        let mut tokens_left = max_symbol;
        while i < alphabet_size && tokens_left > 0 {
            tokens_left -= 1;
            let s = cl_tree.decode_vp8l(br)? as u32;
            match s {
                0..=15 => {
                    lengths[i] = s as u8;
                    if s != 0 {
                        prev = s as u8;
                    }
                    i += 1;
                }
                16 => {
                    let rep = 3 + br.read_bits(2)? as usize;
                    if i + rep > alphabet_size {
                        return Err(malformed("VP8L code length repeat overflow"));
                    }
                    for _ in 0..rep {
                        lengths[i] = prev;
                        i += 1;
                    }
                }
                17 => {
                    let rep = 3 + br.read_bits(3)? as usize;
                    if i + rep > alphabet_size {
                        return Err(malformed("VP8L code length repeat overflow"));
                    }
                    i += rep;
                }
                18 => {
                    let rep = 11 + br.read_bits(7)? as usize;
                    if i + rep > alphabet_size {
                        return Err(malformed("VP8L code length repeat overflow"));
                    }
                    i += rep;
                }
                _ => return Err(malformed("invalid VP8L code length symbol")),
            }
        }
        Huffman::from_lengths(&lengths, 15)
    }
}

fn vp8l_add_pixels(a: u32, b: u32) -> u32 {
    let mut out = 0u32;
    for shift in [0u32, 8, 16, 24] {
        let s = ((a >> shift) & 0xff) + ((b >> shift) & 0xff);
        out |= (s & 0xff) << shift;
    }
    out
}

fn vp8l_avg2(a: u32, b: u32) -> u32 {
    let mut out = 0u32;
    for shift in [0u32, 8, 16, 24] {
        let s = (((a >> shift) & 0xff) + ((b >> shift) & 0xff)) / 2;
        out |= s << shift;
    }
    out
}

fn vp8l_select(l: u32, t: u32, tl: u32) -> u32 {
    let mut p_l = 0i32;
    let mut p_t = 0i32;
    for shift in [0u32, 8, 16, 24] {
        let lc = ((l >> shift) & 0xff) as i32;
        let tc = ((t >> shift) & 0xff) as i32;
        let tlc = ((tl >> shift) & 0xff) as i32;
        let p = lc + tc - tlc;
        p_l += (p - lc).abs();
        p_t += (p - tc).abs();
    }
    if p_l < p_t {
        l
    } else {
        t
    }
}

fn vp8l_clamp_add_sub_full(a: u32, b: u32, c: u32) -> u32 {
    let mut out = 0u32;
    for shift in [0u32, 8, 16, 24] {
        let v = (((a >> shift) & 0xff) as i32 + ((b >> shift) & 0xff) as i32
            - ((c >> shift) & 0xff) as i32)
            .clamp(0, 255);
        out |= (v as u32) << shift;
    }
    out
}

fn vp8l_clamp_add_sub_half(a: u32, b: u32) -> u32 {
    let mut out = 0u32;
    for shift in [0u32, 8, 16, 24] {
        let av = ((a >> shift) & 0xff) as i32;
        let bv = ((b >> shift) & 0xff) as i32;
        let v = (av + (av - bv) / 2).clamp(0, 255);
        out |= (v as u32) << shift;
    }
    out
}

fn vp8l_predict(mode: u32, l: u32, t: u32, tl: u32, tr: u32) -> Result<u32, ImageError> {
    Ok(match mode {
        0 => 0xff00_0000,
        1 => l,
        2 => t,
        3 => tr,
        4 => tl,
        5 => vp8l_avg2(vp8l_avg2(l, tr), t),
        6 => vp8l_avg2(l, tl),
        7 => vp8l_avg2(l, t),
        8 => vp8l_avg2(tl, t),
        9 => vp8l_avg2(t, tr),
        10 => vp8l_avg2(vp8l_avg2(l, tl), vp8l_avg2(t, tr)),
        11 => vp8l_select(l, t, tl),
        12 => vp8l_clamp_add_sub_full(l, t, tl),
        13 => vp8l_clamp_add_sub_half(vp8l_avg2(l, t), tl),
        _ => return Err(malformed("invalid VP8L predictor mode")),
    })
}

fn vp8l_color_delta(t: u8, c: u8) -> i32 {
    ((t as i8 as i32) * (c as i8 as i32)) >> 5
}

fn decode_vp8l_image(
    br: &mut BitReader,
    width: usize,
    height: usize,
    is_level0: bool,
) -> Result<Vec<u32>, ImageError> {
    let mut cur_width = width;
    let mut transforms: Vec<Vp8lTransform> = Vec::new();
    if is_level0 {
        loop {
            if br.read_bit()? == 0 {
                break;
            }
            let ttype = br.read_bits(2)?;
            match ttype {
                0 => {
                    let size_bits = br.read_bits(3)? + 2;
                    let tw = sub_sample_size(cur_width, size_bits);
                    let th = sub_sample_size(height, size_bits);
                    Image::checked_len(tw as u32, th as u32)?;
                    let data = decode_vp8l_image(br, tw, th, false)?;
                    transforms.push(Vp8lTransform::Predictor { size_bits, width: tw, data });
                }
                1 => {
                    let size_bits = br.read_bits(3)? + 2;
                    let tw = sub_sample_size(cur_width, size_bits);
                    let th = sub_sample_size(height, size_bits);
                    Image::checked_len(tw as u32, th as u32)?;
                    let data = decode_vp8l_image(br, tw, th, false)?;
                    transforms.push(Vp8lTransform::Color { size_bits, width: tw, data });
                }
                2 => transforms.push(Vp8lTransform::SubtractGreen),
                _ => {
                    let table_size = br.read_bits(8)? as usize + 1;
                    let width_bits = match table_size {
                        1..=2 => 3u32,
                        3..=4 => 2,
                        5..=16 => 1,
                        _ => 0,
                    };
                    let table_img = decode_vp8l_image(br, table_size, 1, false)?;
                    let mut table = Vec::with_capacity(table_size);
                    let mut prev = 0u32;
                    for p in table_img {
                        let a = (((p >> 24) & 0xff) + ((prev >> 24) & 0xff)) & 0xff;
                        let r = (((p >> 16) & 0xff) + ((prev >> 16) & 0xff)) & 0xff;
                        let g = (((p >> 8) & 0xff) + ((prev >> 8) & 0xff)) & 0xff;
                        let b = ((p & 0xff) + (prev & 0xff)) & 0xff;
                        let cur = (a << 24) | (r << 16) | (g << 8) | b;
                        table.push(cur);
                        prev = cur;
                    }
                    let orig_width = cur_width;
                    if width_bits > 0 {
                        cur_width = sub_sample_size(cur_width, width_bits);
                    }
                    transforms.push(Vp8lTransform::ColorIndexing {
                        width_bits,
                        orig_width,
                        table,
                    });
                }
            }
        }
    }
    let cache_bits = if br.read_bit()? == 1 {
        let b = br.read_bits(4)?;
        if !(1..=11).contains(&b) {
            return Err(malformed("invalid VP8L color cache size"));
        }
        b
    } else {
        0
    };
    let cache_size = if cache_bits > 0 { 1usize << cache_bits } else { 0 };
    let mut groups_count = 1usize;
    let mut meta: Option<(u32, usize, Vec<u32>)> = None;
    if is_level0 && br.read_bit()? == 1 {
        let huffman_bits = br.read_bits(3)? + 2;
        let mw = sub_sample_size(cur_width, huffman_bits);
        let mh = sub_sample_size(height, huffman_bits);
        let img = decode_vp8l_image(br, mw, mh, false)?;
        let mut max_index = 0usize;
        for p in &img {
            let idx = ((p >> 8) & 0xffff) as usize;
            if idx > max_index {
                max_index = idx;
            }
        }
        groups_count = max_index + 1;
        meta = Some((huffman_bits, mw, img));
    }
    if groups_count > 1 << 16 {
        return Err(malformed("too many VP8L prefix code groups"));
    }
    let mut groups = Vec::with_capacity(groups_count);
    for _ in 0..groups_count {
        let green = read_vp8l_huffman(br, 256 + 24 + cache_size)?;
        let red = read_vp8l_huffman(br, 256)?;
        let blue = read_vp8l_huffman(br, 256)?;
        let alpha = read_vp8l_huffman(br, 256)?;
        let dist = read_vp8l_huffman(br, 40)?;
        groups.push(Vp8lGroup { green, red, blue, alpha, dist });
    }
    let total = cur_width
        .checked_mul(height)
        .ok_or_else(|| unsupported("VP8L image is too large"))?;
    let mut out: Vec<u32> = Vec::with_capacity(total);
    let mut cache = vec![0u32; cache_size];
    while out.len() < total {
        let pos = out.len();
        let group = match &meta {
            Some((bits, mw, img)) => {
                let x = pos % cur_width;
                let y = pos / cur_width;
                let idx = ((img[(y >> bits) * mw + (x >> bits)] >> 8) & 0xffff) as usize;
                groups
                    .get(idx)
                    .ok_or_else(|| malformed("VP8L meta prefix code out of range"))?
            }
            None => &groups[0],
        };
        let sym = group.green.decode_vp8l(br)? as usize;
        if sym < 256 {
            let r = group.red.decode_vp8l(br)? as u32;
            let b = group.blue.decode_vp8l(br)? as u32;
            let a = group.alpha.decode_vp8l(br)? as u32;
            let px = (a << 24) | (r << 16) | ((sym as u32) << 8) | b;
            out.push(px);
            if cache_bits > 0 {
                let idx = (0x1e35_a7bdu32.wrapping_mul(px) >> (32 - cache_bits)) as usize;
                cache[idx] = px;
            }
        } else if sym < 280 {
            let len = vp8l_prefix_value(br, (sym - 256) as u32)? as usize;
            let dist_sym = group.dist.decode_vp8l(br)? as u32;
            let dist_code = vp8l_prefix_value(br, dist_sym)?;
            let dist = vp8l_distance(cur_width, dist_code);
            if dist == 0 || dist > out.len() {
                return Err(malformed("VP8L backward reference before start of image"));
            }
            if out.len() + len > total {
                return Err(malformed("VP8L backward reference overruns the image"));
            }
            for _ in 0..len {
                let px = out[out.len() - dist];
                out.push(px);
                if cache_bits > 0 {
                    let idx = (0x1e35_a7bdu32.wrapping_mul(px) >> (32 - cache_bits)) as usize;
                    cache[idx] = px;
                }
            }
        } else {
            let key = sym - 280;
            if key >= cache_size {
                return Err(malformed("VP8L color cache index out of range"));
            }
            let px = cache[key];
            out.push(px);
            if cache_bits > 0 {
                let idx = (0x1e35_a7bdu32.wrapping_mul(px) >> (32 - cache_bits)) as usize;
                cache[idx] = px;
            }
        }
    }

    // Apply the inverse transforms, last read first.
    let mut pixels = out;
    for t in transforms.iter().rev() {
        match t {
            Vp8lTransform::ColorIndexing { width_bits, orig_width, table } => {
                let wb = *width_bits;
                let bits_per_px = 8u32 >> wb;
                let mask = (1u32 << bits_per_px) - 1;
                let new_w = *orig_width;
                let mut expanded = vec![0u32; new_w * height];
                for y in 0..height {
                    let row = &pixels[y * cur_width..(y + 1) * cur_width];
                    for x in 0..new_w {
                        let idx = if wb == 0 {
                            ((row[x] >> 8) & 0xff) as usize
                        } else {
                            let packed = (row[x >> wb] >> 8) & 0xff;
                            let shift = (x as u32 & ((1u32 << wb) - 1)) * bits_per_px;
                            ((packed >> shift) & mask) as usize
                        };
                        expanded[y * new_w + x] =
                            if idx < table.len() { table[idx] } else { 0 };
                    }
                }
                pixels = expanded;
                cur_width = new_w;
            }
            Vp8lTransform::SubtractGreen => {
                for px in pixels.iter_mut() {
                    let g = (*px >> 8) & 0xff;
                    let r = (((*px >> 16) & 0xff) + g) & 0xff;
                    let b = ((*px & 0xff) + g) & 0xff;
                    *px = (*px & 0xff00_ff00) | (r << 16) | b;
                }
            }
            Vp8lTransform::Color { size_bits, width: tw, data } => {
                let sb = *size_bits;
                for y in 0..height {
                    for x in 0..cur_width {
                        let cte = data[(y >> sb) * tw + (x >> sb)];
                        let px = &mut pixels[y * cur_width + x];
                        let g = ((*px >> 8) & 0xff) as u8;
                        let raw_r = ((*px >> 16) & 0xff) as u8;
                        let raw_b = (*px & 0xff) as u8;
                        let g2r = (cte & 0xff) as u8;
                        let g2b = ((cte >> 8) & 0xff) as u8;
                        let r2b = ((cte >> 16) & 0xff) as u8;
                        let tmp_red = raw_r as i32 + vp8l_color_delta(g2r, g);
                        let tmp_blue = raw_b as i32
                            + vp8l_color_delta(g2b, g)
                            + vp8l_color_delta(r2b, (tmp_red & 0xff) as u8);
                        let nr = (tmp_red & 0xff) as u32;
                        let nb = (tmp_blue & 0xff) as u32;
                        *px = (*px & 0xff00_ff00) | (nr << 16) | nb;
                    }
                }
            }
            Vp8lTransform::Predictor { size_bits, width: tw, data } => {
                let sb = *size_bits;
                for y in 0..height {
                    for x in 0..cur_width {
                        let idx = y * cur_width + x;
                        let residual = pixels[idx];
                        let pred = if x == 0 && y == 0 {
                            0xff00_0000
                        } else if y == 0 {
                            pixels[idx - 1]
                        } else if x == 0 {
                            pixels[idx - cur_width]
                        } else {
                            let grid = data[(y >> sb) * tw + (x >> sb)];
                            let mode = (grid >> 8) & 0x0f;
                            let l = pixels[idx - 1];
                            let t = pixels[idx - cur_width];
                            let tl = pixels[idx - cur_width - 1];
                            let tr = if x + 1 < cur_width {
                                pixels[idx - cur_width + 1]
                            } else {
                                pixels[idx - x]
                            };
                            vp8l_predict(mode, l, t, tl, tr)?
                        };
                        pixels[idx] = vp8l_add_pixels(pred, residual);
                    }
                }
            }
        }
    }
    Ok(pixels)
}

fn decode_vp8l(payload: &[u8]) -> Result<Image, ImageError> {
    let mut br = BitReader::new(payload);
    if br.read_bits(8)? != 0x2f {
        return Err(malformed("bad VP8L signature"));
    }
    let width = br.read_bits(14)? as usize + 1;
    let height = br.read_bits(14)? as usize + 1;
    let _alpha_hint = br.read_bits(1)?;
    if br.read_bits(3)? != 0 {
        return Err(unsupported("VP8L bitstream version"));
    }
    Image::checked_len(width as u32, height as u32)?;
    let pixels = decode_vp8l_image(&mut br, width, height, true)?;
    if pixels.len() != width * height {
        return Err(malformed("VP8L decoded image has unexpected size"));
    }
    let mut out = Vec::with_capacity(pixels.len() * 4);
    for px in pixels {
        out.push(((px >> 16) & 0xff) as u8);
        out.push(((px >> 8) & 0xff) as u8);
        out.push((px & 0xff) as u8);
        out.push(((px >> 24) & 0xff) as u8);
    }
    Image::from_rgba(width as u32, height as u32, out)
}
