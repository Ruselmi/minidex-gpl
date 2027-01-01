# M5: pure-Rust PNG snapshots

`Surface::to_png()` (src/surface.rs) encodes the RGB888 framebuffer as a valid
8-bit truecolor PNG with no external crates:

- signature `89 50 4E 47 0D 0A 1A 0A`
- IHDR: width/height big-endian, bit depth 8, color type 2 (RGB), compression
  0, filter 0, interlace 0
- IDAT: a zlib stream (header `78 01`, no preset dictionary) containing DEFLATE
  stored blocks (BTYPE 00, <= 65535 bytes of payload each, last block flagged)
  followed by the big-endian Adler32 of the filter-0 scanline data
- IEND (empty)
- each chunk's CRC32 is computed over the 4-byte type + data (poly 0xEDB88320,
  reflected, init/final xor 0xFFFFFFFF)

Raw scanline data is one filter-0 byte followed by the row's RGB bytes, so its
size is `height * (width*3 + 1)`.

`write_png(path, vm, root, w, h)` renders the view tree via `render_rgb` and
writes the PNG. `apkrun --snapshot <out>` now dispatches on the extension:
`.png` -> PNG, `.ppm` -> binary PPM, anything else -> 24-bit BMP. The printed
path on stdout and the `--width`/`--height` handling are unchanged.

Verification lives in tests/m5_png.rs: it runs `apkrun --snapshot out.png` on
`layout_demo.apk` (240x160 and the default 480x800), parses every chunk and
recomputes its CRC32, and decodes the IDAT with a minimal stored-block
inflater that also checks the zlib header and Adler32, asserting the result is
`h * (w*3 + 1)` bytes and that the pixels are not a flat color. A 200x200
solid surface exercises the multi-stored-block path (payload exceeds 65535
bytes), and a 3x2 surface with known painted pixels round-trips exactly.
