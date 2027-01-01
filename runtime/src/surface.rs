// SPDX-License-Identifier: GPL-3.0-or-later
//! Off-screen window surface compositor: paints the stub View tree into a
//! real pixel buffer (BMP/PPM output) using the measure pass.

use crate::measure::measure_nodes;
use crate::vm::{Value, Vm};
use std::path::Path;

pub const DEFAULT_WIDTH: i32 = 480;
pub const DEFAULT_HEIGHT: i32 = 800;
const MAX_DIMENSION: i32 = 8192;
const VISIBILITY_GONE: i32 = 8;
const MAX_DEPTH: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Rgb {
        Rgb { r, g, b }
    }
}

/// An RGB888 framebuffer with top-left origin.
pub struct Surface {
    pub width: i32,
    pub height: i32,
    pub pixels: Vec<u8>,
}

impl Surface {
    pub fn new(width: i32, height: i32, background: Rgb) -> Surface {
        let width = width.max(0);
        let height = height.max(0);
        let mut pixels = Vec::with_capacity((width * height * 3) as usize);
        for _ in 0..width * height {
            pixels.push(background.r);
            pixels.push(background.g);
            pixels.push(background.b);
        }
        Surface {
            width,
            height,
            pixels,
        }
    }

    fn set_pixel(&mut self, x: i32, y: i32, c: Rgb) {
        if x < 0 || y < 0 || x >= self.width || y >= self.height {
            return;
        }
        let off = ((y * self.width + x) * 3) as usize;
        self.pixels[off] = c.r;
        self.pixels[off + 1] = c.g;
        self.pixels[off + 2] = c.b;
    }

    pub fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: Rgb) {
        if w <= 0 || h <= 0 {
            return;
        }
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x.saturating_add(w)).min(self.width);
        let y1 = (y.saturating_add(h)).min(self.height);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        for yy in y0..y1 {
            for xx in x0..x1 {
                self.set_pixel(xx, yy, c);
            }
        }
    }

    pub fn stroke_rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: Rgb) {
        if w <= 0 || h <= 0 {
            return;
        }
        self.fill_rect(x, y, w, 1, c);
        self.fill_rect(x, y + h - 1, w, 1, c);
        self.fill_rect(x, y, 1, h, c);
        self.fill_rect(x + w - 1, y, 1, h, c);
    }

    /// Draw `text` with the 5x7 font at `scale`, clipped to the pixel rect
    /// `(clip_x, clip_y, clip_w, clip_h)`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_text_clipped(
        &mut self,
        x: i32,
        y: i32,
        scale: i32,
        text: &str,
        c: Rgb,
        clip: (i32, i32, i32, i32),
    ) {
        let scale = scale.max(1);
        let (clip_x, clip_y, clip_w, clip_h) = clip;
        if clip_w <= 0 || clip_h <= 0 {
            return;
        }
        let mut pen_x = x;
        for ch in text.chars() {
            if ch == '\n' || ch == '\r' {
                break;
            }
            let glyph = glyph_for(ch);
            for col in 0..5 {
                let bits = glyph[col as usize];
                for row in 0..7 {
                    if (bits >> row) & 1 == 0 {
                        continue;
                    }
                    for sy in 0..scale {
                        for sx in 0..scale {
                            let px = pen_x + col * scale + sx;
                            let py = y + row * scale + sy;
                            if px < clip_x
                                || py < clip_y
                                || px >= clip_x + clip_w
                                || py >= clip_y + clip_h
                            {
                                continue;
                            }
                            self.set_pixel(px, py, c);
                        }
                    }
                }
            }
            pen_x += 6 * scale;
            if pen_x >= clip_x + clip_w {
                break;
            }
        }
    }

    pub fn text_width(text: &str, scale: i32) -> i32 {
        let chars = text.chars().count() as i32;
        if chars == 0 {
            0
        } else {
            chars * 6 * scale.max(1) - scale.max(1)
        }
    }

    pub fn text_height(scale: i32) -> i32 {
        7 * scale.max(1)
    }

    /// Encode as a 24-bit bottom-up BMP.
    pub fn to_bmp(&self) -> Vec<u8> {
        let row_stride = ((self.width * 3 + 3) / 4) * 4;
        let data_size = row_stride * self.height;
        let file_size = 54 + data_size;
        let mut out = Vec::with_capacity(file_size as usize);
        out.extend_from_slice(b"BM");
        out.extend_from_slice(&(file_size as u32).to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&54u32.to_le_bytes());
        out.extend_from_slice(&40u32.to_le_bytes());
        out.extend_from_slice(&self.width.to_le_bytes());
        out.extend_from_slice(&self.height.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&24u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&(data_size as u32).to_le_bytes());
        out.extend_from_slice(&2835i32.to_le_bytes());
        out.extend_from_slice(&2835i32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        for row in (0..self.height).rev() {
            let mut written = 0;
            for x in 0..self.width {
                let off = ((row * self.width + x) * 3) as usize;
                out.push(self.pixels[off + 2]);
                out.push(self.pixels[off + 1]);
                out.push(self.pixels[off]);
                written += 3;
            }
            while written < row_stride {
                out.push(0);
                written += 1;
            }
        }
        out
    }

    /// Encode as a binary PPM (P6).
    pub fn to_ppm(&self) -> Vec<u8> {
        let header = format!("P6\n{} {}\n255\n", self.width, self.height);
        let mut out = Vec::with_capacity(header.len() + self.pixels.len());
        out.extend_from_slice(header.as_bytes());
        out.extend_from_slice(&self.pixels);
        out
    }

    /// Encode as an 8-bit truecolor PNG: one filter-0 scanline per row,
    /// zlib-wrapped stored DEFLATE blocks, CRC32 per chunk.
    pub fn to_png(&self) -> Vec<u8> {
        let width = self.width.max(0) as u32;
        let height = self.height.max(0) as u32;
        let row_bytes = (self.width.max(0) as usize) * 3;
        let mut raw = Vec::with_capacity((row_bytes + 1) * (height as usize));
        for y in 0..height {
            raw.push(0);
            let start = (y as usize) * row_bytes;
            raw.extend_from_slice(&self.pixels[start..start + row_bytes]);
        }
        let mut out = Vec::with_capacity(raw.len() + raw.len() / 65535 * 5 + 64);
        out.extend_from_slice(&PNG_SIGNATURE);
        let mut ihdr = Vec::with_capacity(13);
        ihdr.extend_from_slice(&width.to_be_bytes());
        ihdr.extend_from_slice(&height.to_be_bytes());
        ihdr.push(8);
        ihdr.push(2);
        ihdr.push(0);
        ihdr.push(0);
        ihdr.push(0);
        png_chunk(&mut out, b"IHDR", &ihdr);
        png_chunk(&mut out, b"IDAT", &zlib_stored(&raw));
        png_chunk(&mut out, b"IEND", &[]);
        out
    }
}

const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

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

fn png_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let crc = crc32(&out[start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

/// A zlib stream (RFC 1950) holding DEFLATE stored blocks (RFC 1951).
fn zlib_stored(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + data.len() / 65535 * 5 + 16);
    out.push(0x78);
    out.push(0x01);
    if data.is_empty() {
        out.push(0x01);
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0xFFFFu16.to_le_bytes());
    } else {
        let mut chunks = data.chunks(65535).peekable();
        while let Some(chunk) = chunks.next() {
            let last = chunks.peek().is_none();
            out.push(if last { 0x01 } else { 0x00 });
            let len = chunk.len() as u16;
            let nlen = !len;
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(&nlen.to_le_bytes());
            out.extend_from_slice(chunk);
        }
    }
    out.extend_from_slice(&adler32(data).to_be_bytes());
    out
}

fn call_optional(
    vm: &mut Vm,
    class: &str,
    name: &str,
    proto: &str,
    args: &[Value],
) -> Result<Option<Value>, String> {
    match vm.call_method(class, name, proto, args) {
        Ok(v) => Ok(v),
        Err(e) => {
            let msg = e.to_string();
            if msg.starts_with("unresolved method:") {
                Ok(None)
            } else {
                Err(msg)
            }
        }
    }
}

fn as_i32(v: &Value) -> Option<i32> {
    match v {
        Value::Int(i) => Some(*i),
        Value::Long(l) => Some(*l as i32),
        _ => None,
    }
}

fn class_desc_of(value: &Value) -> Option<String> {
    match value {
        Value::Object(o) => Some(o.borrow().class.clone()),
        _ => None,
    }
}

/// Read the text of one view (via `getText`, or `getHint` when empty).
fn node_text(vm: &mut Vm, class_desc: &str, value: &Value) -> Result<Option<String>, String> {
    let text = read_string_method(vm, class_desc, "getText", value)?;
    if let Some(t) = text {
        if !t.is_empty() {
            return Ok(Some(t));
        }
    }
    read_string_method(vm, class_desc, "getHint", value)
}

fn read_string_method(
    vm: &mut Vm,
    class_desc: &str,
    name: &str,
    value: &Value,
) -> Result<Option<String>, String> {
    for proto in ["()Ljava/lang/CharSequence;", "()Ljava/lang/String;"] {
        match call_optional(vm, class_desc, name, proto, &[value.clone()])? {
            Some(Value::Null) | None => continue,
            Some(v) => {
                let text = vm.value_text(&v);
                if text.is_empty() && proto == "()Ljava/lang/CharSequence;" {
                    // An empty CharSequence view may still expose a String getter.
                    if let Some(s) =
                        call_optional(vm, class_desc, name, "()Ljava/lang/String;", &[value.clone()])?
                    {
                        if !matches!(s, Value::Null) {
                            return Ok(Some(vm.value_text(&s)));
                        }
                    }
                }
                return Ok(Some(text));
            }
        }
    }
    Ok(None)
}

/// Collect per-view text in the same pre-order traversal (skipping GONE
/// children) that `measure_nodes` reports layout nodes in.
fn collect_texts(vm: &mut Vm, value: &Value, depth: usize, out: &mut Vec<Option<String>>) -> Result<(), String> {
    if depth > MAX_DEPTH {
        return Err("view tree too deep".into());
    }
    let Some(class_desc) = class_desc_of(value) else {
        return Ok(());
    };
    out.push(node_text(vm, &class_desc, value)?);
    if let Some(count) = call_optional(vm, &class_desc, "getChildCount", "()I", &[value.clone()])?
        .and_then(|v| as_i32(&v))
    {
        let count = count.max(0);
        for i in 0..count {
            let child = call_optional(
                vm,
                &class_desc,
                "getChildAt",
                "(I)Landroid/view/View;",
                &[value.clone(), Value::Int(i)],
            )?;
            let Some(child) = child else { continue };
            if matches!(child, Value::Null) {
                continue;
            }
            let Some(child_class) = class_desc_of(&child) else {
                continue;
            };
            let visibility = call_optional(vm, &child_class, "getVisibility", "()I", &[child.clone()])?
                .and_then(|v| as_i32(&v))
                .unwrap_or(0);
            if visibility == VISIBILITY_GONE {
                continue;
            }
            collect_texts(vm, &child, depth + 1, out)?;
        }
    }
    Ok(())
}

struct Style {
    fill: Option<Rgb>,
    border: Option<Rgb>,
    text: Option<Rgb>,
}

const WINDOW_BACKGROUND: Rgb = Rgb::new(0xF4, 0xF4, 0xF4);
const CONTAINER_BORDER: Rgb = Rgb::new(0xD0, 0xD0, 0xD0);

fn style_for(class: &str) -> Style {
    let unknown = Style {
        fill: Some(Rgb::new(0xE8, 0xE8, 0xE8)),
        border: Some(Rgb::new(0x9E, 0x9E, 0x9E)),
        text: Some(Rgb::new(0x21, 0x21, 0x21)),
    };
    let leaf = |fill: Rgb, border: Rgb, text: Rgb| Style {
        fill: Some(fill),
        border: Some(border),
        text: Some(text),
    };
    match class {
        "TextView" => leaf(Rgb::new(0xFF, 0xFF, 0xFF), Rgb::new(0xBD, 0xBD, 0xBD), Rgb::new(0x21, 0x21, 0x21)),
        "Button" => leaf(Rgb::new(0x42, 0x85, 0xF4), Rgb::new(0x19, 0x5A, 0xB4), Rgb::new(0xFF, 0xFF, 0xFF)),
        "EditText" | "AutoCompleteTextView" | "MultiAutoCompleteTextView" => {
            leaf(Rgb::new(0xFF, 0xFF, 0xFF), Rgb::new(0x3F, 0x51, 0xB5), Rgb::new(0x21, 0x21, 0x21))
        }
        "CheckBox" | "RadioButton" | "Switch" | "ToggleButton" | "CheckedTextView" => {
            leaf(Rgb::new(0xFF, 0xFF, 0xFF), Rgb::new(0xBD, 0xBD, 0xBD), Rgb::new(0x21, 0x21, 0x21))
        }
        "ImageView" | "ImageButton" => leaf(Rgb::new(0xCF, 0xD8, 0xDC), Rgb::new(0x90, 0xA4, 0xAE), Rgb::new(0x21, 0x21, 0x21)),
        "ProgressBar" | "SeekBar" | "RatingBar" => leaf(Rgb::new(0xE0, 0xE0, 0xE0), Rgb::new(0x9E, 0x9E, 0x9E), Rgb::new(0x21, 0x21, 0x21)),
        "ListView" | "RecyclerView" | "GridView" | "ScrollView" | "HorizontalScrollView"
        | "ViewPager" | "ViewPager2" | "Spinner" => Style {
            fill: Some(Rgb::new(0xFA, 0xFA, 0xFA)),
            border: Some(CONTAINER_BORDER),
            text: None,
        },
        _ => {
            if class.ends_with("Layout") || class.ends_with("ViewGroup") || class == "View" {
                Style {
                    fill: None,
                    border: Some(CONTAINER_BORDER),
                    text: None,
                }
            } else {
                unknown
            }
        }
    }
}

fn paint_node(surface: &mut Surface, node: &crate::measure::LayoutNodeInfo, text: Option<&str>) {
    let style = style_for(&node.class);
    if node.width <= 0 || node.height <= 0 {
        return;
    }
    if let Some(fill) = style.fill {
        surface.fill_rect(node.left, node.top, node.width, node.height, fill);
    }
    if let Some(border) = style.border {
        if node.depth > 0 {
            surface.stroke_rect(node.left, node.top, node.width, node.height, border);
        }
    }
    if let (Some(color), Some(text)) = (style.text, text) {
        if text.is_empty() {
            return;
        }
        let inner_w = node.width - 8;
        let inner_h = node.height - 4;
        if inner_w <= 0 || inner_h <= 0 {
            return;
        }
        let text = text.lines().next().unwrap_or("");
        let scale = if inner_h >= 16 && inner_w >= Surface::text_width(text, 2) {
            2
        } else {
            1
        };
        let glyph_w = Surface::text_width(text, scale);
        let glyph_h = Surface::text_height(scale);
        let is_button_like = matches!(node.class.as_str(), "Button" | "ImageButton");
        let x = if is_button_like {
            node.left + ((node.width - glyph_w) / 2).max(4)
        } else {
            node.left + 4.max(0)
        };
        let y = node.top + ((node.height - glyph_h) / 2).max(2);
        let clip = (
            node.left + 1,
            node.top + 1,
            node.width - 2,
            node.height - 2,
        );
        surface.draw_text_clipped(x, y, scale, text, color, clip);
    }
}

/// Paint the view tree into an RGB surface using the measure pass.
pub fn render_rgb(vm: &mut Vm, root: &Value, width: i32, height: i32) -> Result<Surface, String> {
    if width <= 0 || height <= 0 {
        return Err(format!("bad surface size: {width}x{height}"));
    }
    if width > MAX_DIMENSION || height > MAX_DIMENSION {
        return Err(format!("surface too large: {width}x{height}"));
    }
    let layout = measure_nodes(vm, root, width, height)?;
    let mut texts = Vec::new();
    collect_texts(vm, root, 0, &mut texts)?;
    let mut surface = Surface::new(width, height, WINDOW_BACKGROUND);
    for (i, node) in layout.nodes.iter().enumerate() {
        paint_node(&mut surface, node, texts.get(i).and_then(|t| t.as_deref()));
    }
    Ok(surface)
}

/// Render the view tree and encode it as a 24-bit BMP.
pub fn render_surface(vm: &mut Vm, root: &Value, width: i32, height: i32) -> Result<Vec<u8>, String> {
    Ok(render_rgb(vm, root, width, height)?.to_bmp())
}

/// Render the view tree and write a `.bmp` (or `.ppm` when the path ends in
/// `.ppm`) snapshot to `path`.
pub fn write_bmp(path: &Path, vm: &mut Vm, root: &Value, width: i32, height: i32) -> Result<(), String> {
    let surface = render_rgb(vm, root, width, height)?;
    let is_ppm = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("ppm"))
        .unwrap_or(false);
    let bytes = if is_ppm { surface.to_ppm() } else { surface.to_bmp() };
    std::fs::write(path, bytes).map_err(|e| format!("write {} failed: {e}", path.display()))
}

/// Render the view tree and write an 8-bit RGB PNG snapshot to `path`.
pub fn write_png(path: &Path, vm: &mut Vm, root: &Value, width: i32, height: i32) -> Result<(), String> {
    let surface = render_rgb(vm, root, width, height)?;
    std::fs::write(path, surface.to_png()).map_err(|e| format!("write {} failed: {e}", path.display()))
}

/// The 5x7 font: one byte per column, bit 0 is the top row.
fn glyph_for(ch: char) -> [u8; 5] {
    let idx = ch as u32;
    if (0x20..=0x7E).contains(&idx) {
        FONT_5X7[(idx - 0x20) as usize]
    } else {
        FONT_5X7[(b'?' as usize) - 0x20]
    }
}

#[rustfmt::skip]
const FONT_5X7: [[u8; 5]; 95] = [
    [0x00, 0x00, 0x00, 0x00, 0x00], // space
    [0x00, 0x00, 0x5F, 0x00, 0x00], // !
    [0x00, 0x07, 0x00, 0x07, 0x00], // "
    [0x14, 0x7F, 0x14, 0x7F, 0x14], // #
    [0x24, 0x2A, 0x7F, 0x2A, 0x12], // $
    [0x23, 0x13, 0x08, 0x64, 0x62], // %
    [0x36, 0x49, 0x55, 0x22, 0x50], // &
    [0x00, 0x05, 0x03, 0x00, 0x00], // '
    [0x00, 0x1C, 0x22, 0x41, 0x00], // (
    [0x00, 0x41, 0x22, 0x1C, 0x00], // )
    [0x14, 0x08, 0x3E, 0x08, 0x14], // *
    [0x08, 0x08, 0x3E, 0x08, 0x08], // +
    [0x00, 0x50, 0x30, 0x00, 0x00], // ,
    [0x08, 0x08, 0x08, 0x08, 0x08], // -
    [0x00, 0x60, 0x60, 0x00, 0x00], // .
    [0x20, 0x10, 0x08, 0x04, 0x02], // /
    [0x3E, 0x51, 0x49, 0x45, 0x3E], // 0
    [0x00, 0x42, 0x7F, 0x40, 0x00], // 1
    [0x42, 0x61, 0x51, 0x49, 0x46], // 2
    [0x21, 0x41, 0x45, 0x4B, 0x31], // 3
    [0x18, 0x14, 0x12, 0x7F, 0x10], // 4
    [0x27, 0x45, 0x45, 0x45, 0x39], // 5
    [0x3C, 0x4A, 0x49, 0x49, 0x30], // 6
    [0x01, 0x71, 0x09, 0x05, 0x03], // 7
    [0x36, 0x49, 0x49, 0x49, 0x36], // 8
    [0x06, 0x49, 0x49, 0x29, 0x1E], // 9
    [0x00, 0x36, 0x36, 0x00, 0x00], // :
    [0x00, 0x56, 0x36, 0x00, 0x00], // ;
    [0x08, 0x14, 0x22, 0x41, 0x00], // <
    [0x14, 0x14, 0x14, 0x14, 0x14], // =
    [0x00, 0x41, 0x22, 0x14, 0x08], // >
    [0x02, 0x01, 0x51, 0x09, 0x06], // ?
    [0x32, 0x49, 0x79, 0x41, 0x3E], // @
    [0x7E, 0x11, 0x11, 0x11, 0x7E], // A
    [0x7F, 0x49, 0x49, 0x49, 0x36], // B
    [0x3E, 0x41, 0x41, 0x41, 0x22], // C
    [0x7F, 0x41, 0x41, 0x22, 0x1C], // D
    [0x7F, 0x49, 0x49, 0x49, 0x41], // E
    [0x7F, 0x09, 0x09, 0x09, 0x01], // F
    [0x3E, 0x41, 0x49, 0x49, 0x7A], // G
    [0x7F, 0x08, 0x08, 0x08, 0x7F], // H
    [0x00, 0x41, 0x7F, 0x41, 0x00], // I
    [0x20, 0x40, 0x41, 0x3F, 0x01], // J
    [0x7F, 0x08, 0x14, 0x22, 0x41], // K
    [0x7F, 0x40, 0x40, 0x40, 0x40], // L
    [0x7F, 0x02, 0x0C, 0x02, 0x7F], // M
    [0x7F, 0x04, 0x08, 0x10, 0x7F], // N
    [0x3E, 0x41, 0x41, 0x41, 0x3E], // O
    [0x7F, 0x09, 0x09, 0x09, 0x06], // P
    [0x3E, 0x41, 0x51, 0x21, 0x5E], // Q
    [0x7F, 0x09, 0x19, 0x29, 0x46], // R
    [0x46, 0x49, 0x49, 0x49, 0x31], // S
    [0x01, 0x01, 0x7F, 0x01, 0x01], // T
    [0x3F, 0x40, 0x40, 0x40, 0x3F], // U
    [0x1F, 0x20, 0x40, 0x20, 0x1F], // V
    [0x3F, 0x40, 0x38, 0x40, 0x3F], // W
    [0x63, 0x14, 0x08, 0x14, 0x63], // X
    [0x07, 0x08, 0x70, 0x08, 0x07], // Y
    [0x61, 0x51, 0x49, 0x45, 0x43], // Z
    [0x00, 0x7F, 0x41, 0x41, 0x00], // [
    [0x02, 0x04, 0x08, 0x10, 0x20], // backslash
    [0x00, 0x41, 0x41, 0x7F, 0x00], // ]
    [0x04, 0x02, 0x01, 0x02, 0x04], // ^
    [0x40, 0x40, 0x40, 0x40, 0x40], // _
    [0x00, 0x01, 0x02, 0x04, 0x00], // `
    [0x20, 0x54, 0x54, 0x54, 0x78], // a
    [0x7F, 0x48, 0x44, 0x44, 0x38], // b
    [0x38, 0x44, 0x44, 0x44, 0x20], // c
    [0x38, 0x44, 0x44, 0x48, 0x7F], // d
    [0x38, 0x54, 0x54, 0x54, 0x18], // e
    [0x08, 0x7E, 0x09, 0x01, 0x02], // f
    [0x0C, 0x52, 0x52, 0x52, 0x3E], // g
    [0x7F, 0x08, 0x04, 0x04, 0x78], // h
    [0x00, 0x44, 0x7D, 0x40, 0x00], // i
    [0x20, 0x40, 0x44, 0x3D, 0x00], // j
    [0x7F, 0x10, 0x28, 0x44, 0x00], // k
    [0x00, 0x41, 0x7F, 0x40, 0x00], // l
    [0x7C, 0x04, 0x18, 0x04, 0x78], // m
    [0x7C, 0x08, 0x04, 0x04, 0x78], // n
    [0x38, 0x44, 0x44, 0x44, 0x38], // o
    [0x7C, 0x14, 0x14, 0x14, 0x08], // p
    [0x08, 0x14, 0x14, 0x18, 0x7C], // q
    [0x7C, 0x08, 0x04, 0x04, 0x08], // r
    [0x48, 0x54, 0x54, 0x54, 0x20], // s
    [0x04, 0x3F, 0x44, 0x40, 0x20], // t
    [0x3C, 0x40, 0x40, 0x20, 0x7C], // u
    [0x1C, 0x20, 0x40, 0x20, 0x1C], // v
    [0x3C, 0x40, 0x30, 0x40, 0x3C], // w
    [0x44, 0x28, 0x10, 0x28, 0x44], // x
    [0x0C, 0x50, 0x50, 0x50, 0x3C], // y
    [0x44, 0x64, 0x54, 0x4C, 0x44], // z
    [0x00, 0x08, 0x36, 0x41, 0x00], // {
    [0x00, 0x00, 0x7F, 0x00, 0x00], // |
    [0x00, 0x41, 0x36, 0x08, 0x00], // }
    [0x08, 0x04, 0x08, 0x10, 0x08], // ~
];
