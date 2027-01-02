# Image codecs (PNG / JPEG / WebP)

Clean-room, dependency-free image decoding and encoding in
`runtime/src/image_codec.rs` (registered as `minidex_runtime::image_codec` in
`lib.rs`), with tests in `runtime/tests/image_codec.rs`.

No new crates were added: the module only uses `std`. DEFLATE (RFC 1951) and
zlib (RFC 1950) are implemented inside the file because the crate's `zip`
dependency does not expose its deflate codec publicly.

## Public API

```rust
pub struct Image { pub width: u32, pub height: u32, pub pixels: Vec<u8> } // RGBA8
impl Image {
    pub fn new(width, height) -> Result<Image, ImageError>;
    pub fn from_rgba(width, height, pixels: Vec<u8>) -> Result<Image, ImageError>;
    pub fn from_rgb(width, height, rgb: &[u8]) -> Result<Image, ImageError>;
    pub fn pixel(&self, x, y) -> [u8; 4];
    pub fn set_pixel(&mut self, x, y, rgba: [u8; 4]);
    pub fn row_offset(&self, y: u32) -> usize;
}

pub enum ImageError {
    Io(String), TooShort, UnknownFormat, NotPng, NotJpeg, NotWebp,
    BadCrc, Malformed(String), Unsupported(String),
}

pub enum ImageFormat { Png, Jpeg, WebP }

pub fn detect_format(bytes: &[u8]) -> Option<ImageFormat>;
pub fn decode_image(bytes: &[u8]) -> Result<Image, ImageError>;   // sniffs format
pub fn image_bounds(bytes: &[u8]) -> Result<(u32, u32), ImageError>; // header only

pub fn decode_png(bytes: &[u8]) -> Result<Image, ImageError>;
pub fn encode_png(image: &Image) -> Result<Vec<u8>, ImageError>;
pub fn decode_jpeg(bytes: &[u8]) -> Result<Image, ImageError>;
pub fn decode_webp(bytes: &[u8]) -> Result<Image, ImageError>;
pub fn png_bounds / jpeg_bounds / webp_bounds(bytes) -> Result<(u32, u32), ImageError>;

pub fn zlib_compress(data: &[u8]) -> Vec<u8>;
pub fn zlib_decompress(data: &[u8], max_output: usize) -> Result<Vec<u8>, ImageError>;

pub struct BitmapFactory;
impl BitmapFactory {
    pub fn decode(bytes: &[u8]) -> Result<Image, ImageError>;
    pub fn decode_file(path: impl AsRef<Path>) -> Result<Image, ImageError>;
    pub fn decode_bounds(bytes: &[u8]) -> Result<(u32, u32), ImageError>;
    pub fn decode_bounds_file(path: impl AsRef<Path>) -> Result<(u32, u32), ImageError>;
    pub fn format(bytes: &[u8]) -> Option<ImageFormat>;
}
```

`BitmapFactory::decode*` are the BitmapFactory-style facade: bytes/path decode,
bounds-only probing, and format sniffing. Decoded pixels are always RGBA8.

## Format support

### PNG
- Decode: color types 0 (gray), 2 (RGB), 3 (palette), 4 (gray+alpha), 6 (RGBA);
  bit depths 1/2/4/8/16 as allowed by the spec; all five row filters; Adam7
  interlacing; `PLTE` and `tRNS` (palette alpha, gray and RGB color keys);
  CRC32 verified on every chunk; zlib Adler-32 verified.
- Encode: RGBA8, color type 6 / depth 8, adaptive row filter selection
  (minimum sum of absolute signed residuals), fixed-Huffman DEFLATE with
  greedy LZ77 (`zlib_compress`).
- Errors: bad signature -> `NotPng`, truncated -> `TooShort`, chunk CRC or
  Adler mismatch -> `BadCrc`, unsupported color type/depth/interlace ->
  `Unsupported`, invalid palette/index/filters -> `Malformed`.

### JPEG
- Baseline and extended-sequential (SOF0/SOF1), 8-bit Huffman only.
- Segments: DQT (8/16-bit), DHT, DRI, SOS, APPn (Adobe APP14 transform),
  COM; unknown length-prefixed segments are skipped.
- Entropy: byte stuffing (`FF 00`), restart markers (RSTn + DC predictor
  reset), multi-scan sequential streams (interleaved and single-component
  scans), DC/AC Huffman decoding with standard zigzag.
- IDCT: separable floating-point 8x8, dequantization from natural-order
  quant tables.
- Color: grayscale, YCbCr->RGB (BT.601 full-range coefficients), RGB when
  Adobe APP14 transform is 0 or component ids are `R`,`G`,`B`.
- Chroma upsampling: centered bilinear interpolation on component planes.
  For the common 2x factors this matches libjpeg "fancy" upsampling (3:1
  triangle filter), and the differential tests match Pillow/libjpeg to a
  mean error under 0.2/255 and max 3/255.
- Unsupported (clear `ImageError::Unsupported`): progressive (SOF2 etc.),
  lossless/differential/arithmetic SOFs, sample precision != 8, CMYK or
  other component counts, non-integer subsampling ratios.

### WebP
- Container: RIFF/WEBP chunk walker (VP8, VP8L, VP8X, ALPH, ANIM/ANMF).
- VP8L lossless decode per RFC 9649: LSB-first bit reader, prefix-coded
  integers, canonical Huffman codes (simple and normal code lengths with
  repeat codes and the max-symbol token budget), meta prefix codes /
  entropy image, color cache, LZ77 backward references with the 120-entry
  2D distance map, and all four inverse transforms (predictor 0..13,
  color transform, subtract green, color indexing with 1/2/4/8-pixel
  bundling and delta-coded palette).
- Lossy `VP8 ` bitstreams, alpha (`ALPH`) chunks attached to lossy data, and
  animations return `ImageError::Unsupported` with a message; `webp_bounds`
  can still read VP8 / VP8X / VP8L dimensions without decoding pixels.
- `webp_bounds` reads the VP8L header, the VP8 keyframe header (14-bit
  dimensions) or the VP8X canvas size.

### Shared infrastructure
- `BitReader` (LSB-first, used by DEFLATE and VP8L) and `BitWriter`.
- Canonical `Huffman` tree builder/decoder; single-leaf trees consume zero
  bits in VP8L and one bit in DEFLATE/JPEG as those formats require.
- DEFLATE inflate: stored / fixed / dynamic blocks, bounded output.
- DEFLATE deflate: single fixed-Huffman block, greedy LZ77 (32 KiB window).
- CRC32 (const table) and Adler-32.
- Resource guard: `MAX_IMAGE_PIXELS = 1 << 26` and dimension limit 65535;
  oversized headers fail with `Unsupported` before allocating pixels.

## Tests

`runtime/tests/image_codec.rs` has 43 tests, self-contained (fixture bytes are
embedded as hex strings; expected pixels are the source images the fixtures
were generated from):

- PNG decode (RGBA, RGB, gray 8/1-bit, palette+tRNS, gray+alpha, RGB16,
  Adam7 interlaced, 16x16 filtered) compared exactly; bounds; aliases.
- PNG encode roundtrips (pattern, 1x1, striped) and bad-image rejection.
- PNG malformed: not-PNG/short, bad CRC, corrupt zlib payload, wrong
  decompressed size, bad header fields, missing IEND/IDAT, oversized dims.
- zlib roundtrip over empty/repetitive/random-ish buffers, output cap,
  corrupt Adler, preset-dictionary rejection.
- JPEG decode: grayscale, 4:4:4, 4:2:0, 4:2:2, odd dimensions 4:2:0, solid
  color, and a handcrafted 4-block restart-marker stream (DRI=1,
  RST0..RST2), all compared against reference pixels with tolerance.
- JPEG errors: wrong format/truncated, progressive and lossless SOF
  rejection, invalid table ids, corrupt entropy data.
- WebP lossless decode with exact pixels: 1x1, alpha gradient, noise RGBA,
  palette (color indexing), dense Huffman streams (repeat/max-symbol
  regression), 32x32 smooth RGB.
- WebP errors: lossy VP8 -> `Unsupported` while bounds still work; truncated
  container, wrong fourcc, bad VP8L signature, corrupt payload.
- BitmapFactory: path decode/bounds via temp files, missing file -> `Io`,
  unknown format, truncated bounds probes.
- Robustness: truncation and deterministic byte mutations across PNG, JPEG
  and WebP fixtures never panic (all decoders return `Result`).

Run with `cargo test --test image_codec`.

## Verification beyond the unit tests

During development the decoders were also differential-tested against
Pillow 12 (libpng/libjpeg/libwebp) and `cwebp -lossless`:
- 25 random PNGs across RGBA/RGB/L/LA/P/1 modes: exact pixel match.
- 13 random baseline JPEGs (4:4:4, 4:2:2, 4:2:0, odd sizes, gray):
  mean error <= 0.17/255, max error <= 3/255.
- 10 random lossless WebP files (cwebp `-lossless -exact`, methods 0..6,
  palette/2-color/gradient/noise images): exact pixel match.

## Integration notes

- `lib.rs` already declares `pub mod image_codec;`; no other module was
  touched.
- Only owned files were edited: `src/image_codec.rs`, `tests/image_codec.rs`,
  `notes/image-codec.md`.
- `zlib_compress` / `zlib_decompress` are public in case other modules
  (e.g. APK/resource helpers) want a small dependency-free zlib.
- The module is self-contained (std only), so it can be compiled standalone
  with `rustc --crate-type lib` for quick verification without the full
  crate build.
