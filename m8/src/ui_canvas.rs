// SPDX-License-Identifier: GPL-3.0-or-later
//! Stage 12 lightweight 2D software canvas, PNG codec wrapper, and View tree
//! for rendering Android `View` hierarchies (`Container`, `TextView`, `Button`,
//! `EditText`) with built-in 5x7 ASCII bitmap text and click hit-testing.

use anyhow::{bail, Result};
use std::fs::{self, File};
use std::io::{BufWriter, Cursor};
use std::path::Path;

#[derive(Debug, Clone)]
pub struct Bitmap {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Bitmap {
    pub fn new(width: u32, height: u32, bg_rgba: [u8; 4]) -> Self {
        let pixels = (width as usize).saturating_mul(height as usize);
        let mut rgba = Vec::with_capacity(pixels.saturating_mul(4));
        for _ in 0..pixels {
            rgba.extend_from_slice(&bg_rgba);
        }
        Self {
            width,
            height,
            rgba,
        }
    }

    pub fn set_pixel(&mut self, x: i32, y: i32, color: [u8; 4]) {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return;
        }
        let idx = ((y as usize) * (self.width as usize) + (x as usize)) * 4;
        if idx + 4 <= self.rgba.len() {
            self.rgba[idx..idx + 4].copy_from_slice(&color);
        }
    }

    pub fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, color: [u8; 4]) {
        if w <= 0 || h <= 0 {
            return;
        }
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = x.saturating_add(w).min(self.width as i32);
        let y1 = y.saturating_add(h).min(self.height as i32);
        for py in y0..y1 {
            for px in x0..x1 {
                self.set_pixel(px, py, color);
            }
        }
    }

    pub fn draw_rect_outline(&mut self, x: i32, y: i32, w: i32, h: i32, color: [u8; 4]) {
        if w <= 0 || h <= 0 {
            return;
        }
        let x1 = x.saturating_add(w - 1);
        let y1 = y.saturating_add(h - 1);
        for px in x..=x1 {
            self.set_pixel(px, y, color);
            self.set_pixel(px, y1, color);
        }
        for py in y..=y1 {
            self.set_pixel(x, py, color);
            self.set_pixel(x1, py, color);
        }
    }

    /// Porter-Duff SrcOver alpha blend of `color` onto pixel `(x, y)`.
    pub fn blend_pixel(&mut self, x: i32, y: i32, color: [u8; 4]) {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return;
        }
        let idx = ((y as usize) * (self.width as usize) + (x as usize)) * 4;
        if idx + 4 > self.rgba.len() {
            return;
        }
        let sa = color[3] as f32 / 255.0;
        let da = self.rgba[idx + 3] as f32 / 255.0;
        let out_a = sa + da * (1.0 - sa);
        if out_a <= 0.0 {
            self.rgba[idx..idx + 4].copy_from_slice(&[0, 0, 0, 0]);
            return;
        }
        for c in 0..3 {
            let sc = color[c] as f32 / 255.0;
            let dc = self.rgba[idx + c] as f32 / 255.0;
            let out_c = (sc * sa + dc * da * (1.0 - sa)) / out_a;
            self.rgba[idx + c] = (out_c.clamp(0.0, 1.0) * 255.0).round() as u8;
        }
        self.rgba[idx + 3] = (out_a.clamp(0.0, 1.0) * 255.0).round() as u8;
    }

    /// Bresenham integer line drawing from `(x0, y0)` to `(x1, y1)`.
    pub fn draw_line(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, color: [u8; 4]) {
        let mut x = x0;
        let mut y = y0;
        let dx = (x1 - x0).abs();
        let sx = if x0 < x1 { 1 } else { -1 };
        let dy = -(y1 - y0).abs();
        let sy = if y0 < y1 { 1 } else { -1 };
        let mut err = dx + dy;

        loop {
            self.blend_pixel(x, y, color);
            if x == x1 && y == y1 {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x += sx;
            }
            if e2 <= dx {
                err += dx;
                y += sy;
            }
        }
    }

    /// Filled circle centered at `(cx, cy)` with radius `r`.
    pub fn fill_circle(&mut self, cx: i32, cy: i32, r: i32, color: [u8; 4]) {
        if r <= 0 {
            return;
        }
        let r2 = (r as i64) * (r as i64);
        for dy in -r..=r {
            for dx in -r..=r {
                if (dx as i64) * (dx as i64) + (dy as i64) * (dy as i64) <= r2 {
                    self.blend_pixel(cx + dx, cy + dy, color);
                }
            }
        }
    }

    /// Filled rounded rectangle with corner radius clamped to `min(w, h) / 2`.
    pub fn draw_rounded_rect(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        radius: i32,
        color: [u8; 4],
    ) {
        if w <= 0 || h <= 0 {
            return;
        }
        let r = radius.clamp(0, w.min(h) / 2);
        if r == 0 {
            self.fill_rect(x, y, w, h, color);
            return;
        }
        let r2 = (r as i64) * (r as i64);
        for py in y..y.saturating_add(h) {
            for px in x..x.saturating_add(w) {
                let lx = px - x;
                let ly = py - y;
                let inside = if lx < r && ly < r {
                    let dx = (r - 1 - lx) as i64;
                    let dy = (r - 1 - ly) as i64;
                    dx * dx + dy * dy <= r2
                } else if lx >= w - r && ly < r {
                    let dx = (lx - (w - r)) as i64;
                    let dy = (r - 1 - ly) as i64;
                    dx * dx + dy * dy <= r2
                } else if lx < r && ly >= h - r {
                    let dx = (r - 1 - lx) as i64;
                    let dy = (ly - (h - r)) as i64;
                    dx * dx + dy * dy <= r2
                } else if lx >= w - r && ly >= h - r {
                    let dx = (lx - (w - r)) as i64;
                    let dy = (ly - (h - r)) as i64;
                    dx * dx + dy * dy <= r2
                } else {
                    true
                };
                if inside {
                    self.blend_pixel(px, py, color);
                }
            }
        }
    }

    pub fn draw_text_5x7(
        &mut self,
        x: i32,
        y: i32,
        text: &str,
        color: [u8; 4],
        scale: i32,
    ) {
        let s = scale.max(1);
        let mut cx = x;
        for ch in text.chars() {
            let glyph = glyph_5x7(ch.to_ascii_uppercase());
            for (row, bits) in glyph.iter().enumerate() {
                for col in 0..5 {
                    if (bits & (1 << (4 - col))) != 0 {
                        self.fill_rect(
                            cx + col * s,
                            y + (row as i32) * s,
                            s,
                            s,
                            color,
                        );
                    }
                }
            }
            cx = cx.saturating_add(6 * s);
        }
    }

    pub fn save_png(&self, path: &Path) -> Result<()> {
        let expected = (self.width as usize)
            .saturating_mul(self.height as usize)
            .saturating_mul(4);
        if self.rgba.len() != expected {
            bail!(
                "bitmap RGBA buffer length mismatch: got {}, expected {}",
                self.rgba.len(),
                expected
            );
        }
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let file = File::create(path)?;
        let mut encoder = png::Encoder::new(BufWriter::new(file), self.width, self.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(&self.rgba)?;
        Ok(())
    }

    pub fn decode_png(bytes: &[u8]) -> Result<Self> {
        let decoder = png::Decoder::new(Cursor::new(bytes));
        let mut reader = decoder.read_info()?;
        let mut buf = vec![0u8; reader.output_buffer_size()];
        let info = reader.next_frame(&mut buf)?;
        let raw = &buf[..info.buffer_size()];
        let rgba = match info.color_type {
            png::ColorType::Rgba => raw.to_vec(),
            png::ColorType::Rgb => {
                let mut out = Vec::with_capacity((info.width * info.height * 4) as usize);
                for px in raw.chunks_exact(3) {
                    out.extend_from_slice(&[px[0], px[1], px[2], 0xFF]);
                }
                out
            }
            png::ColorType::GrayscaleAlpha => {
                let mut out = Vec::with_capacity((info.width * info.height * 4) as usize);
                for px in raw.chunks_exact(2) {
                    out.extend_from_slice(&[px[0], px[0], px[0], px[1]]);
                }
                out
            }
            png::ColorType::Grayscale => {
                let mut out = Vec::with_capacity((info.width * info.height * 4) as usize);
                for &g in raw {
                    out.extend_from_slice(&[g, g, g, 0xFF]);
                }
                out
            }
            other => bail!("unsupported PNG color type: {other:?}"),
        };
        Ok(Self {
            width: info.width,
            height: info.height,
            rgba,
        })
    }
}

/// Minimal 5x7 monochrome ASCII font (each row uses the low 5 bits, MSB left).
fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch {
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x12, 0x12, 0x0C],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F],
        '3' => [0x1F, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        ' ' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C],
        ',' => [0x00, 0x00, 0x00, 0x00, 0x06, 0x04, 0x08],
        ':' => [0x00, 0x0C, 0x0C, 0x00, 0x0C, 0x0C, 0x00],
        ';' => [0x00, 0x0C, 0x0C, 0x00, 0x0C, 0x04, 0x08],
        '!' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x00, 0x04],
        '?' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x00, 0x04],
        '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        '_' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x1F],
        '+' => [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00],
        '=' => [0x00, 0x00, 0x1F, 0x00, 0x1F, 0x00, 0x00],
        '/' => [0x01, 0x02, 0x02, 0x04, 0x08, 0x08, 0x10],
        '(' => [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
        ')' => [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
        '[' => [0x0E, 0x08, 0x08, 0x08, 0x08, 0x08, 0x0E],
        ']' => [0x0E, 0x02, 0x02, 0x02, 0x02, 0x02, 0x0E],
        _ => [0x00, 0x0E, 0x0A, 0x0A, 0x0A, 0x0E, 0x00],
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewKind {
    Container,
    TextView,
    Button,
    EditText,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn contains(&self, px: i32, py: i32) -> bool {
        px >= self.x
            && py >= self.y
            && px < self.x.saturating_add(self.w)
            && py < self.y.saturating_add(self.h)
    }
}

#[derive(Debug, Clone)]
pub struct ViewNode {
    pub id: String,
    pub kind: ViewKind,
    pub rect: Rect,
    pub text: String,
    pub bg_rgba: [u8; 4],
    pub fg_rgba: [u8; 4],
    pub clicks: u64,
}

#[derive(Debug, Default)]
pub struct ViewTree {
    views: Vec<ViewNode>,
}

impl ViewTree {
    pub fn new() -> Self {
        Self { views: Vec::new() }
    }

    pub fn add_view(&mut self, node: ViewNode) {
        self.views.push(node);
    }

    pub fn get_view(&self, id: &str) -> Option<&ViewNode> {
        self.views.iter().find(|v| v.id == id)
    }

    pub fn render(&self, width: u32, height: u32) -> Bitmap {
        let mut bmp = Bitmap::new(width, height, [0x14, 0x16, 0x1B, 0xFF]);
        for view in &self.views {
            bmp.fill_rect(
                view.rect.x,
                view.rect.y,
                view.rect.w,
                view.rect.h,
                view.bg_rgba,
            );
            match view.kind {
                ViewKind::Button | ViewKind::EditText => {
                    bmp.draw_rect_outline(
                        view.rect.x,
                        view.rect.y,
                        view.rect.w,
                        view.rect.h,
                        view.fg_rgba,
                    );
                }
                ViewKind::Container | ViewKind::TextView => {}
            }
            if !view.text.is_empty() {
                let scale = if view.rect.h >= 40 { 2 } else { 1 };
                let text_x = view.rect.x + 6;
                let text_y = view.rect.y + ((view.rect.h - 7 * scale) / 2).max(2);
                bmp.draw_text_5x7(text_x, text_y, &view.text, view.fg_rgba, scale);
            }
        }
        bmp
    }

    pub fn dispatch_click(&mut self, x: i32, y: i32) -> Option<String> {
        for view in self.views.iter_mut().rev() {
            if view.rect.contains(x, y) {
                view.clicks += 1;
                return Some(view.id.clone());
            }
        }
        None
    }
}
