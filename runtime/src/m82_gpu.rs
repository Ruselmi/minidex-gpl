// SPDX-License-Identifier: GPL-3.0-or-later
//! Clean-room software GPU pipeline foundations (M8.2).
//!
//! Dependency-free implementation of the small subset of GLES20-style
//! rendering the runtime needs to draw surfaces without a host GPU:
//!
//! * [`Matrix4`] / [`TransformStack`] — column-major 4x4 matrix math
//!   (translate, rotate, scale, ortho, perspective, look-at) and a
//!   push/pop matrix stack.
//! * [`Texture`] — RGBA8888 texture with nearest/bilinear sampling,
//!   clamp/repeat/mirrored-repeat wrapping and GLES-style parameter
//!   constants (`GL_TEXTURE_*`).
//! * [`Framebuffer`] — RGBA8888 / RGB565 color target with a depth buffer.
//! * [`Pipeline`] — vertex transform, point/line/triangle rasterization,
//!   viewport/scissor clipping, back/front-face culling, depth test/write,
//!   alpha and factor blending, and pluggable [`Shader`]s (flat color,
//!   vertex color, screen gradient, textured).
//!
//! All coordinates use a top-left screen origin with +y pointing down.
//! Depth values live in `[0, 1]` where `0` is the near plane.

use crate::surface::Surface;

// ---------------------------------------------------------------------------
// GLES20 constants (subset)
// ---------------------------------------------------------------------------

pub const GL_POINTS: i32 = 0x0000;
pub const GL_LINES: i32 = 0x0001;
pub const GL_LINE_STRIP: i32 = 0x0003;
pub const GL_TRIANGLES: i32 = 0x0004;
pub const GL_TRIANGLE_STRIP: i32 = 0x0005;
pub const GL_TRIANGLE_FAN: i32 = 0x0006;

pub const GL_NEAREST: i32 = 0x2600;
pub const GL_LINEAR: i32 = 0x2601;
pub const GL_TEXTURE_MAG_FILTER: i32 = 0x2800;
pub const GL_TEXTURE_MIN_FILTER: i32 = 0x2801;
pub const GL_TEXTURE_WRAP_S: i32 = 0x2802;
pub const GL_TEXTURE_WRAP_T: i32 = 0x2803;
pub const GL_REPEAT: i32 = 0x2901;
pub const GL_CLAMP_TO_EDGE: i32 = 0x812F;
pub const GL_MIRRORED_REPEAT: i32 = 0x8370;

// ---------------------------------------------------------------------------
// Color
// ---------------------------------------------------------------------------

/// Linear-ish RGBA color with components nominally in `[0, 1]`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub const TRANSPARENT: Color = Color { r: 0.0, g: 0.0, b: 0.0, a: 0.0 };
    pub const BLACK: Color = Color { r: 0.0, g: 0.0, b: 0.0, a: 1.0 };
    pub const WHITE: Color = Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 };
    pub const RED: Color = Color { r: 1.0, g: 0.0, b: 0.0, a: 1.0 };
    pub const GREEN: Color = Color { r: 0.0, g: 1.0, b: 0.0, a: 1.0 };
    pub const BLUE: Color = Color { r: 0.0, g: 0.0, b: 1.0, a: 1.0 };
    pub const YELLOW: Color = Color { r: 1.0, g: 1.0, b: 0.0, a: 1.0 };
    pub const CYAN: Color = Color { r: 0.0, g: 1.0, b: 1.0, a: 1.0 };
    pub const MAGENTA: Color = Color { r: 1.0, g: 0.0, b: 1.0, a: 1.0 };

    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Color {
        Color { r, g, b, a }
    }

    pub const fn rgb(r: f32, g: f32, b: f32) -> Color {
        Color { r, g, b, a: 1.0 }
    }

    pub fn from_u8(r: u8, g: u8, b: u8, a: u8) -> Color {
        Color {
            r: r as f32 / 255.0,
            g: g as f32 / 255.0,
            b: b as f32 / 255.0,
            a: a as f32 / 255.0,
        }
    }

    /// `0xRRGGBBAA`, matching `android.graphics.Color` packing.
    pub fn from_u32_rgba(v: u32) -> Color {
        Color::from_u8(
            ((v >> 24) & 0xff) as u8,
            ((v >> 16) & 0xff) as u8,
            ((v >> 8) & 0xff) as u8,
            (v & 0xff) as u8,
        )
    }

    pub fn to_u32_rgba(self) -> u32 {
        let [r, g, b, a] = self.to_rgba_u8();
        ((r as u32) << 24) | ((g as u32) << 16) | ((b as u32) << 8) | a as u32
    }

    pub fn from_rgb888(v: u32) -> Color {
        Color::from_u8(
            ((v >> 16) & 0xff) as u8,
            ((v >> 8) & 0xff) as u8,
            (v & 0xff) as u8,
            255,
        )
    }

    pub fn to_rgb888(self) -> u32 {
        let [r, g, b, _] = self.to_rgba_u8();
        ((r as u32) << 16) | ((g as u32) << 8) | b as u32
    }

    pub fn from_rgb565(v: u16) -> Color {
        let r = ((v >> 11) & 0x1f) as f32 / 31.0;
        let g = ((v >> 5) & 0x3f) as f32 / 63.0;
        let b = (v & 0x1f) as f32 / 31.0;
        Color { r, g, b, a: 1.0 }
    }

    pub fn to_rgb565(self) -> u16 {
        let c = self.clamp();
        let r = (c.r * 31.0 + 0.5) as u16;
        let g = (c.g * 63.0 + 0.5) as u16;
        let b = (c.b * 31.0 + 0.5) as u16;
        (r << 11) | (g << 5) | b
    }

    pub fn clamp(self) -> Color {
        Color {
            r: self.r.clamp(0.0, 1.0),
            g: self.g.clamp(0.0, 1.0),
            b: self.b.clamp(0.0, 1.0),
            a: self.a.clamp(0.0, 1.0),
        }
    }

    pub fn to_rgba_u8(self) -> [u8; 4] {
        let c = self.clamp();
        [
            (c.r * 255.0 + 0.5) as u8,
            (c.g * 255.0 + 0.5) as u8,
            (c.b * 255.0 + 0.5) as u8,
            (c.a * 255.0 + 0.5) as u8,
        ]
    }

    pub fn to_rgb_u8(self) -> [u8; 3] {
        let [r, g, b, _] = self.to_rgba_u8();
        [r, g, b]
    }

    pub fn lerp(self, other: Color, t: f32) -> Color {
        let t = t.clamp(0.0, 1.0);
        Color {
            r: self.r + (other.r - self.r) * t,
            g: self.g + (other.g - self.g) * t,
            b: self.b + (other.b - self.b) * t,
            a: self.a + (other.a - self.a) * t,
        }
    }

    pub fn mul(self, other: Color) -> Color {
        Color {
            r: self.r * other.r,
            g: self.g * other.g,
            b: self.b * other.b,
            a: self.a * other.a,
        }
    }

    pub fn with_alpha(self, a: f32) -> Color {
        Color { a, ..self }
    }
}

// ---------------------------------------------------------------------------
// Matrix math
// ---------------------------------------------------------------------------

/// Column-major 4x4 matrix, matching OpenGL/GLES uniform layout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Matrix4 {
    pub m: [f32; 16],
}

impl Matrix4 {
    pub fn identity() -> Matrix4 {
        Matrix4 {
            m: [
                1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
            ],
        }
    }

    pub fn from_array(m: [f32; 16]) -> Matrix4 {
        Matrix4 { m }
    }

    pub fn as_array(&self) -> [f32; 16] {
        self.m
    }

    /// Matrix product `self * rhs`.
    pub fn mul(&self, rhs: &Matrix4) -> Matrix4 {
        let a = &self.m;
        let b = &rhs.m;
        let mut out = [0.0f32; 16];
        for col in 0..4 {
            for row in 0..4 {
                out[col * 4 + row] = a[row] * b[col * 4]
                    + a[4 + row] * b[col * 4 + 1]
                    + a[8 + row] * b[col * 4 + 2]
                    + a[12 + row] * b[col * 4 + 3];
            }
        }
        Matrix4 { m: out }
    }

    pub fn translate(x: f32, y: f32, z: f32) -> Matrix4 {
        let mut m = Matrix4::identity();
        m.m[12] = x;
        m.m[13] = y;
        m.m[14] = z;
        m
    }

    pub fn scale(x: f32, y: f32, z: f32) -> Matrix4 {
        let mut m = [0.0f32; 16];
        m[0] = x;
        m[5] = y;
        m[10] = z;
        m[15] = 1.0;
        Matrix4 { m }
    }

    pub fn rotate_x(radians: f32) -> Matrix4 {
        let (s, c) = radians.sin_cos();
        let mut m = Matrix4::identity();
        m.m[5] = c;
        m.m[6] = s;
        m.m[9] = -s;
        m.m[10] = c;
        m
    }

    pub fn rotate_y(radians: f32) -> Matrix4 {
        let (s, c) = radians.sin_cos();
        let mut m = Matrix4::identity();
        m.m[0] = c;
        m.m[2] = -s;
        m.m[8] = s;
        m.m[10] = c;
        m
    }

    pub fn rotate_z(radians: f32) -> Matrix4 {
        let (s, c) = radians.sin_cos();
        let mut m = Matrix4::identity();
        m.m[0] = c;
        m.m[1] = s;
        m.m[4] = -s;
        m.m[5] = c;
        m
    }

    /// Orthographic projection mapping `[left, right] x [bottom, top] x
    /// [near, far]` to NDC `[-1, 1]` (OpenGL convention).
    pub fn ortho(left: f32, right: f32, bottom: f32, top: f32, near: f32, far: f32) -> Matrix4 {
        let mut m = [0.0f32; 16];
        m[0] = 2.0 / (right - left);
        m[5] = 2.0 / (top - bottom);
        m[10] = -2.0 / (far - near);
        m[12] = -(right + left) / (right - left);
        m[13] = -(top + bottom) / (top - bottom);
        m[14] = -(far + near) / (far - near);
        m[15] = 1.0;
        Matrix4 { m }
    }

    /// Right-handed perspective projection (`fovy` in degrees).
    pub fn perspective(fovy_degrees: f32, aspect: f32, near: f32, far: f32) -> Matrix4 {
        let f = 1.0 / (fovy_degrees.to_radians() * 0.5).tan();
        let mut m = [0.0f32; 16];
        m[0] = f / aspect;
        m[5] = f;
        m[10] = (far + near) / (near - far);
        m[11] = -1.0;
        m[14] = (2.0 * far * near) / (near - far);
        Matrix4 { m }
    }

    /// Right-handed look-at view matrix.
    pub fn look_at(eye: [f32; 3], center: [f32; 3], up: [f32; 3]) -> Matrix4 {
        let f = normalize(sub(center, eye));
        let s = normalize(cross(f, up));
        let u = cross(s, f);
        let mut m = Matrix4::identity();
        m.m[0] = s[0];
        m.m[1] = u[0];
        m.m[2] = -f[0];
        m.m[4] = s[1];
        m.m[5] = u[1];
        m.m[6] = -f[1];
        m.m[8] = s[2];
        m.m[9] = u[2];
        m.m[10] = -f[2];
        m.m[12] = -dot(s, eye);
        m.m[13] = -dot(u, eye);
        m.m[14] = dot(f, eye);
        m.m[15] = 1.0;
        m
    }

    pub fn transform_vec4(&self, v: [f32; 4]) -> [f32; 4] {
        let m = &self.m;
        [
            m[0] * v[0] + m[4] * v[1] + m[8] * v[2] + m[12] * v[3],
            m[1] * v[0] + m[5] * v[1] + m[9] * v[2] + m[13] * v[3],
            m[2] * v[0] + m[6] * v[1] + m[10] * v[2] + m[14] * v[3],
            m[3] * v[0] + m[7] * v[1] + m[11] * v[2] + m[15] * v[3],
        ]
    }

    /// Transform a point and apply the perspective divide when `w != 0`.
    pub fn transform_point(&self, p: [f32; 3]) -> [f32; 3] {
        let v = self.transform_vec4([p[0], p[1], p[2], 1.0]);
        if v[3] != 0.0 && v[3] != 1.0 {
            [v[0] / v[3], v[1] / v[3], v[2] / v[3]]
        } else {
            [v[0], v[1], v[2]]
        }
    }
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalize(v: [f32; 3]) -> [f32; 3] {
    let len = dot(v, v).sqrt();
    if len > 0.0 {
        [v[0] / len, v[1] / len, v[2] / len]
    } else {
        v
    }
}

/// GL-style matrix stack: `push`/`pop` around `translate`, `rotate*`,
/// `scale`, `ortho`, and `perspective`. Every operation post-multiplies
/// the current top of stack, so the local transform applies first.
#[derive(Clone, Debug)]
pub struct TransformStack {
    stack: Vec<Matrix4>,
}

impl TransformStack {
    pub fn new() -> TransformStack {
        TransformStack {
            stack: vec![Matrix4::identity()],
        }
    }

    pub fn with_matrix(matrix: Matrix4) -> TransformStack {
        TransformStack { stack: vec![matrix] }
    }

    pub fn depth(&self) -> usize {
        self.stack.len()
    }

    pub fn current(&self) -> Matrix4 {
        *self.stack.last().unwrap_or(&Matrix4::IDENTITY_FALLBACK)
    }

    pub fn push(&mut self) {
        let top = self.current();
        self.stack.push(top);
    }

    /// Pops the current matrix; the identity base is never popped.
    pub fn pop(&mut self) -> bool {
        if self.stack.len() > 1 {
            self.stack.pop();
            true
        } else {
            false
        }
    }

    pub fn load_identity(&mut self) {
        *self.current_mut() = Matrix4::identity();
    }

    pub fn load_matrix(&mut self, m: Matrix4) {
        *self.current_mut() = m;
    }

    /// `current = current * m`.
    pub fn multiply(&mut self, m: &Matrix4) {
        let top = self.current();
        *self.current_mut() = top.mul(m);
    }

    pub fn translate(&mut self, x: f32, y: f32, z: f32) {
        self.multiply(&Matrix4::translate(x, y, z));
    }

    pub fn scale(&mut self, x: f32, y: f32, z: f32) {
        self.multiply(&Matrix4::scale(x, y, z));
    }

    pub fn rotate_x(&mut self, radians: f32) {
        self.multiply(&Matrix4::rotate_x(radians));
    }

    pub fn rotate_y(&mut self, radians: f32) {
        self.multiply(&Matrix4::rotate_y(radians));
    }

    pub fn rotate_z(&mut self, radians: f32) {
        self.multiply(&Matrix4::rotate_z(radians));
    }

    /// Alias for the common 2D rotation case.
    pub fn rotate(&mut self, radians: f32) {
        self.rotate_z(radians);
    }

    pub fn ortho(&mut self, left: f32, right: f32, bottom: f32, top: f32, near: f32, far: f32) {
        self.multiply(&Matrix4::ortho(left, right, bottom, top, near, far));
    }

    pub fn perspective(&mut self, fovy_degrees: f32, aspect: f32, near: f32, far: f32) {
        self.multiply(&Matrix4::perspective(fovy_degrees, aspect, near, far));
    }

    pub fn look_at(&mut self, eye: [f32; 3], center: [f32; 3], up: [f32; 3]) {
        self.multiply(&Matrix4::look_at(eye, center, up));
    }

    fn current_mut(&mut self) -> &mut Matrix4 {
        self.stack.last_mut().expect("transform stack is never empty")
    }
}

impl Default for TransformStack {
    fn default() -> TransformStack {
        TransformStack::new()
    }
}

impl Matrix4 {
    const IDENTITY_FALLBACK: Matrix4 = Matrix4 {
        m: [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ],
    };
}

// ---------------------------------------------------------------------------
// Texture
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextureFilter {
    Nearest,
    Linear,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextureWrap {
    ClampToEdge,
    Repeat,
    MirroredRepeat,
}

/// RGBA8888 texture. Row 0 is the top row in this software pipeline, so
/// texture coordinate `(0, 0)` samples the top-left texel.
#[derive(Clone, Debug)]
pub struct Texture {
    pub width: u32,
    pub height: u32,
    /// Tightly packed RGBA8888 bytes (`width * height * 4`).
    pub pixels: Vec<u8>,
    /// Sampling filter used by [`Texture::sample`].
    pub mag_filter: TextureFilter,
    /// Stored for GLES state parity; `sample` uses `mag_filter` because no
    /// mip/LOD derivatives are tracked in this software pipeline.
    pub min_filter: TextureFilter,
    pub wrap_s: TextureWrap,
    pub wrap_t: TextureWrap,
}

impl Texture {
    /// Build a texture from tightly packed RGBA8888 bytes.
    pub fn from_rgba(width: u32, height: u32, rgba: &[u8]) -> Result<Texture, String> {
        let expected = (width as usize) * (height as usize) * 4;
        if rgba.len() != expected {
            return Err(format!(
                "texture from_rgba expects {} bytes for {}x{}, got {}",
                expected,
                width,
                height,
                rgba.len()
            ));
        }
        Ok(Texture {
            width,
            height,
            pixels: rgba.to_vec(),
            mag_filter: TextureFilter::Nearest,
            min_filter: TextureFilter::Nearest,
            wrap_s: TextureWrap::Repeat,
            wrap_t: TextureWrap::Repeat,
        })
    }

    /// Build a texture from tightly packed RGB888 bytes (alpha = 255).
    pub fn from_rgb888(width: u32, height: u32, rgb: &[u8]) -> Result<Texture, String> {
        let expected = (width as usize) * (height as usize) * 3;
        if rgb.len() != expected {
            return Err(format!(
                "texture from_rgb888 expects {} bytes for {}x{}, got {}",
                expected,
                width,
                height,
                rgb.len()
            ));
        }
        let mut rgba = Vec::with_capacity(expected / 3 * 4);
        for chunk in rgb.chunks_exact(3) {
            rgba.extend_from_slice(&[chunk[0], chunk[1], chunk[2], 255]);
        }
        Texture::from_rgba(width, height, &rgba)
    }

    /// Build a texture from tightly packed little-endian RGB565 pixels.
    pub fn from_rgb565(width: u32, height: u32, rgb565: &[u8]) -> Result<Texture, String> {
        let expected = (width as usize) * (height as usize) * 2;
        if rgb565.len() != expected {
            return Err(format!(
                "texture from_rgb565 expects {} bytes for {}x{}, got {}",
                expected,
                width,
                height,
                rgb565.len()
            ));
        }
        let mut rgba = Vec::with_capacity(expected / 2 * 4);
        for chunk in rgb565.chunks_exact(2) {
            let c = Color::from_rgb565(u16::from_le_bytes([chunk[0], chunk[1]]));
            let [r, g, b, a] = c.to_rgba_u8();
            rgba.extend_from_slice(&[r, g, b, a]);
        }
        Texture::from_rgba(width, height, &rgba)
    }

    pub fn solid(width: u32, height: u32, color: Color) -> Texture {
        let [r, g, b, a] = color.to_rgba_u8();
        let mut pixels = Vec::with_capacity((width as usize) * (height as usize) * 4);
        for _ in 0..(width as usize) * (height as usize) {
            pixels.extend_from_slice(&[r, g, b, a]);
        }
        Texture::from_rgba(width, height, &pixels).expect("solid texture size is consistent")
    }

    /// Procedural checkerboard with `cell`-sized texels.
    pub fn checker(width: u32, height: u32, cell: u32, a: Color, b: Color) -> Texture {
        let cell = cell.max(1);
        let mut pixels = Vec::with_capacity((width as usize) * (height as usize) * 4);
        for y in 0..height {
            for x in 0..width {
                let color = if ((x / cell) + (y / cell)) % 2 == 0 { a } else { b };
                pixels.extend_from_slice(&color.to_rgba_u8());
            }
        }
        Texture::from_rgba(width, height, &pixels).expect("checker texture size is consistent")
    }

    pub fn set_min_filter(&mut self, filter: TextureFilter) {
        self.min_filter = filter;
    }

    pub fn set_mag_filter(&mut self, filter: TextureFilter) {
        self.mag_filter = filter;
    }

    pub fn set_wrap_s(&mut self, wrap: TextureWrap) {
        self.wrap_s = wrap;
    }

    pub fn set_wrap_t(&mut self, wrap: TextureWrap) {
        self.wrap_t = wrap;
    }

    pub fn set_wrap(&mut self, wrap: TextureWrap) {
        self.wrap_s = wrap;
        self.wrap_t = wrap;
    }

    /// GLES-style `glTexParameteri`. Returns `false` for unknown parameters
    /// or invalid values, mirroring a `GL_INVALID_ENUM` rejection.
    pub fn set_param(&mut self, pname: i32, value: i32) -> bool {
        match pname {
            GL_TEXTURE_MAG_FILTER | GL_TEXTURE_MIN_FILTER => match value {
                GL_NEAREST => {
                    if pname == GL_TEXTURE_MAG_FILTER {
                        self.mag_filter = TextureFilter::Nearest;
                    } else {
                        self.min_filter = TextureFilter::Nearest;
                    }
                    true
                }
                GL_LINEAR => {
                    if pname == GL_TEXTURE_MAG_FILTER {
                        self.mag_filter = TextureFilter::Linear;
                    } else {
                        self.min_filter = TextureFilter::Linear;
                    }
                    true
                }
                _ => false,
            },
            GL_TEXTURE_WRAP_S | GL_TEXTURE_WRAP_T => {
                let wrap = match value {
                    GL_CLAMP_TO_EDGE => TextureWrap::ClampToEdge,
                    GL_REPEAT => TextureWrap::Repeat,
                    GL_MIRRORED_REPEAT => TextureWrap::MirroredRepeat,
                    _ => return false,
                };
                if pname == GL_TEXTURE_WRAP_S {
                    self.wrap_s = wrap;
                } else {
                    self.wrap_t = wrap;
                }
                true
            }
            _ => false,
        }
    }

    /// Read back the current GLES parameter value for `pname`.
    pub fn get_param(&self, pname: i32) -> Option<i32> {
        match pname {
            GL_TEXTURE_MAG_FILTER => Some(filter_to_gl(self.mag_filter)),
            GL_TEXTURE_MIN_FILTER => Some(filter_to_gl(self.min_filter)),
            GL_TEXTURE_WRAP_S => Some(wrap_to_gl(self.wrap_s)),
            GL_TEXTURE_WRAP_T => Some(wrap_to_gl(self.wrap_t)),
            _ => None,
        }
    }

    /// Raw texel lookup, clamped to the texture bounds (no wrapping).
    pub fn texel(&self, x: i32, y: i32) -> Color {
        if self.width == 0 || self.height == 0 {
            return Color::TRANSPARENT;
        }
        let x = x.clamp(0, self.width as i32 - 1) as usize;
        let y = y.clamp(0, self.height as i32 - 1) as usize;
        let off = (y * self.width as usize + x) * 4;
        Color::from_u8(
            self.pixels[off],
            self.pixels[off + 1],
            self.pixels[off + 2],
            self.pixels[off + 3],
        )
    }

    fn wrapped_texel(&self, x: i32, y: i32) -> Color {
        let w = self.width as i32;
        let h = self.height as i32;
        self.texel(wrap_coord(x, w, self.wrap_s), wrap_coord(y, h, self.wrap_t))
    }

    /// Sample using the texture's `mag_filter`.
    pub fn sample(&self, u: f32, v: f32) -> Color {
        if self.width == 0 || self.height == 0 {
            return Color::TRANSPARENT;
        }
        match self.mag_filter {
            TextureFilter::Nearest => self.sample_nearest(u, v),
            TextureFilter::Linear => self.sample_linear(u, v),
        }
    }

    pub fn sample_nearest(&self, u: f32, v: f32) -> Color {
        if self.width == 0 || self.height == 0 {
            return Color::TRANSPARENT;
        }
        let x = (u * self.width as f32).floor() as i32;
        let y = (v * self.height as f32).floor() as i32;
        self.wrapped_texel(x, y)
    }

    pub fn sample_linear(&self, u: f32, v: f32) -> Color {
        if self.width == 0 || self.height == 0 {
            return Color::TRANSPARENT;
        }
        let x = u * self.width as f32 - 0.5;
        let y = v * self.height as f32 - 0.5;
        let x0 = x.floor();
        let y0 = y.floor();
        let fx = x - x0;
        let fy = y - y0;
        let x0 = x0 as i32;
        let y0 = y0 as i32;
        let c00 = self.wrapped_texel(x0, y0);
        let c10 = self.wrapped_texel(x0 + 1, y0);
        let c01 = self.wrapped_texel(x0, y0 + 1);
        let c11 = self.wrapped_texel(x0 + 1, y0 + 1);
        let top = c00.lerp(c10, fx);
        let bottom = c01.lerp(c11, fx);
        top.lerp(bottom, fy)
    }
}

fn filter_to_gl(filter: TextureFilter) -> i32 {
    match filter {
        TextureFilter::Nearest => GL_NEAREST,
        TextureFilter::Linear => GL_LINEAR,
    }
}

fn wrap_to_gl(wrap: TextureWrap) -> i32 {
    match wrap {
        TextureWrap::ClampToEdge => GL_CLAMP_TO_EDGE,
        TextureWrap::Repeat => GL_REPEAT,
        TextureWrap::MirroredRepeat => GL_MIRRORED_REPEAT,
    }
}

fn wrap_coord(coord: i32, size: i32, wrap: TextureWrap) -> i32 {
    if size <= 0 {
        return 0;
    }
    match wrap {
        TextureWrap::ClampToEdge => coord.clamp(0, size - 1),
        TextureWrap::Repeat => coord.rem_euclid(size),
        TextureWrap::MirroredRepeat => {
            let period = size * 2;
            let m = coord.rem_euclid(period);
            if m < size {
                m
            } else {
                period - 1 - m
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Framebuffer
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorFormat {
    /// 4 bytes per pixel, RGBA byte order (`RGBA_8888`).
    Rgba8888,
    /// 2 bytes per pixel, little-endian RGB565 (`RGB_565`).
    Rgb565,
}

impl ColorFormat {
    pub fn bytes_per_pixel(self) -> usize {
        match self {
            ColorFormat::Rgba8888 => 4,
            ColorFormat::Rgb565 => 2,
        }
    }
}

/// Color + depth render target.
pub struct Framebuffer {
    pub width: i32,
    pub height: i32,
    pub format: ColorFormat,
    pub pixels: Vec<u8>,
    /// Depth values in `[0, 1]`, cleared to `1.0`.
    pub depth: Vec<f32>,
}

impl Framebuffer {
    pub fn new(width: i32, height: i32, format: ColorFormat) -> Framebuffer {
        let width = width.max(0);
        let height = height.max(0);
        let count = (width as usize) * (height as usize);
        Framebuffer {
            width,
            height,
            format,
            pixels: vec![0u8; count * format.bytes_per_pixel()],
            depth: vec![1.0f32; count],
        }
    }

    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && x < self.width && y < self.height
    }

    /// Clears color and resets depth to `1.0`.
    pub fn clear(&mut self, color: Color) {
        self.clear_color(color);
        self.clear_depth(1.0);
    }

    pub fn clear_color(&mut self, color: Color) {
        let bpp = self.format.bytes_per_pixel();
        for pixel in self.pixels.chunks_exact_mut(bpp) {
            store_color(self.format, pixel, color);
        }
    }

    pub fn clear_depth(&mut self, depth: f32) {
        for d in self.depth.iter_mut() {
            *d = depth;
        }
    }

    fn pixel_offset(&self, x: i32, y: i32) -> usize {
        (y as usize * self.width as usize + x as usize) * self.format.bytes_per_pixel()
    }

    pub fn set_pixel(&mut self, x: i32, y: i32, color: Color) {
        if !self.contains(x, y) {
            return;
        }
        let bpp = self.format.bytes_per_pixel();
        let off = self.pixel_offset(x, y);
        store_color(self.format, &mut self.pixels[off..off + bpp], color);
    }

    pub fn pixel(&self, x: i32, y: i32) -> Color {
        if !self.contains(x, y) {
            return Color::TRANSPARENT;
        }
        let bpp = self.format.bytes_per_pixel();
        let off = self.pixel_offset(x, y);
        let bytes = &self.pixels[off..off + bpp];
        match self.format {
            ColorFormat::Rgba8888 => Color::from_u8(bytes[0], bytes[1], bytes[2], bytes[3]),
            ColorFormat::Rgb565 => {
                Color::from_rgb565(u16::from_le_bytes([bytes[0], bytes[1]]))
            }
        }
    }

    pub fn depth_at(&self, x: i32, y: i32) -> f32 {
        if !self.contains(x, y) {
            return 1.0;
        }
        self.depth[y as usize * self.width as usize + x as usize]
    }

    pub fn set_depth(&mut self, x: i32, y: i32, depth: f32) {
        if !self.contains(x, y) {
            return;
        }
        self.depth[y as usize * self.width as usize + x as usize] = depth;
    }

    /// Convert the render target to tightly packed RGBA8888 bytes.
    pub fn to_rgba8888(&self) -> Vec<u8> {
        let count = (self.width as usize) * (self.height as usize);
        let mut out = Vec::with_capacity(count * 4);
        for y in 0..self.height {
            for x in 0..self.width {
                out.extend_from_slice(&self.pixel(x, y).to_rgba_u8());
            }
        }
        out
    }

    /// Convert the render target to tightly packed little-endian RGB565.
    pub fn to_rgb565(&self) -> Vec<u8> {
        let count = (self.width as usize) * (self.height as usize);
        let mut out = Vec::with_capacity(count * 2);
        for y in 0..self.height {
            for x in 0..self.width {
                out.extend_from_slice(&self.pixel(x, y).to_rgb565().to_le_bytes());
            }
        }
        out
    }

    /// Top-down tightly packed RGB888 (as used by [`Surface`]).
    pub fn to_rgb888(&self) -> Vec<u8> {
        let count = (self.width as usize) * (self.height as usize);
        let mut out = Vec::with_capacity(count * 3);
        for y in 0..self.height {
            for x in 0..self.width {
                out.extend_from_slice(&self.pixel(x, y).to_rgb_u8());
            }
        }
        out
    }

    /// View this framebuffer through the existing [`Surface`] helpers.
    pub fn to_surface(&self) -> Surface {
        Surface {
            width: self.width,
            height: self.height,
            pixels: self.to_rgb888(),
        }
    }

    /// 24-bit bottom-up BMP, encoded via [`Surface::to_bmp`].
    pub fn to_bmp(&self) -> Vec<u8> {
        self.to_surface().to_bmp()
    }
}

fn store_color(format: ColorFormat, dst: &mut [u8], color: Color) {
    match format {
        ColorFormat::Rgba8888 => {
            let [r, g, b, a] = color.to_rgba_u8();
            dst[0] = r;
            dst[1] = g;
            dst[2] = b;
            dst[3] = a;
        }
        ColorFormat::Rgb565 => {
            let v = color.to_rgb565();
            let bytes = v.to_le_bytes();
            dst[0] = bytes[0];
            dst[1] = bytes[1];
        }
    }
}

// ---------------------------------------------------------------------------
// Pipeline state
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Primitive {
    Points,
    Lines,
    LineStrip,
    Triangles,
    TriangleStrip,
    TriangleFan,
}

impl Primitive {
    pub fn from_gl(mode: i32) -> Option<Primitive> {
        match mode {
            GL_POINTS => Some(Primitive::Points),
            GL_LINES => Some(Primitive::Lines),
            GL_LINE_STRIP => Some(Primitive::LineStrip),
            GL_TRIANGLES => Some(Primitive::Triangles),
            GL_TRIANGLE_STRIP => Some(Primitive::TriangleStrip),
            GL_TRIANGLE_FAN => Some(Primitive::TriangleFan),
            _ => None,
        }
    }

    pub fn to_gl(self) -> i32 {
        match self {
            Primitive::Points => GL_POINTS,
            Primitive::Lines => GL_LINES,
            Primitive::LineStrip => GL_LINE_STRIP,
            Primitive::Triangles => GL_TRIANGLES,
            Primitive::TriangleStrip => GL_TRIANGLE_STRIP,
            Primitive::TriangleFan => GL_TRIANGLE_FAN,
        }
    }
}

/// Rect in pixel coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { x, y, w, h }
    }

    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }

    pub fn intersect(&self, other: Rect) -> Rect {
        let x0 = self.x.max(other.x);
        let y0 = self.y.max(other.y);
        let x1 = (self.x + self.w).min(other.x + other.w);
        let y1 = (self.y + self.h).min(other.y + other.h);
        Rect {
            x: x0,
            y: y0,
            w: (x1 - x0).max(0),
            h: (y1 - y0).max(0),
        }
    }
}

/// Front faces are counter-clockwise in NDC (GLES default), which is a
/// negative signed area in this pipeline's y-down screen space.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CullMode {
    None,
    Back,
    Front,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DepthFunc {
    Never,
    Less,
    LessEqual,
    Equal,
    Greater,
    GreaterEqual,
    Always,
}

impl DepthFunc {
    /// Returns `true` when the incoming fragment passes against `stored`.
    pub fn test(self, incoming: f32, stored: f32) -> bool {
        match self {
            DepthFunc::Never => false,
            DepthFunc::Less => incoming < stored,
            DepthFunc::LessEqual => incoming <= stored,
            DepthFunc::Equal => incoming == stored,
            DepthFunc::Greater => incoming > stored,
            DepthFunc::GreaterEqual => incoming >= stored,
            DepthFunc::Always => true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlendFactor {
    Zero,
    One,
    SrcColor,
    OneMinusSrcColor,
    SrcAlpha,
    OneMinusSrcAlpha,
    DstColor,
    OneMinusDstColor,
    DstAlpha,
    OneMinusDstAlpha,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlendState {
    pub src: BlendFactor,
    pub dst: BlendFactor,
}

impl BlendState {
    /// Straight-alpha blending: `src * srcAlpha + dst * (1 - srcAlpha)`.
    pub const ALPHA: BlendState = BlendState {
        src: BlendFactor::SrcAlpha,
        dst: BlendFactor::OneMinusSrcAlpha,
    };
    /// Additive blending: `src * srcAlpha + dst`.
    pub const ADDITIVE: BlendState = BlendState {
        src: BlendFactor::SrcAlpha,
        dst: BlendFactor::One,
    };
    /// Premultiplied-alpha blending: `src + dst * (1 - srcAlpha)`.
    pub const PREMULTIPLIED: BlendState = BlendState {
        src: BlendFactor::One,
        dst: BlendFactor::OneMinusSrcAlpha,
    };
}

/// Fixed-function pipeline state. Defaults match GLES (everything disabled).
#[derive(Clone, Debug)]
pub struct RenderState {
    pub cull: CullMode,
    pub depth_test: bool,
    pub depth_write: bool,
    pub depth_func: DepthFunc,
    /// `None` disables blending.
    pub blend: Option<BlendState>,
    /// `None` uses the full framebuffer.
    pub viewport: Option<Rect>,
    /// `None` uses the full framebuffer.
    pub scissor: Option<Rect>,
}

impl Default for RenderState {
    fn default() -> RenderState {
        RenderState {
            cull: CullMode::None,
            depth_test: false,
            depth_write: true,
            depth_func: DepthFunc::Less,
            blend: None,
            viewport: None,
            scissor: None,
        }
    }
}

/// Simple shader hooks. Vertex position always goes through the transform
/// stack; per-fragment color selection is one of these modes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shader {
    /// Constant color.
    Flat(Color),
    /// Interpolated per-vertex color (smooth gradient).
    VertexColor,
    /// Screen-space linear gradient across the viewport.
    Gradient { from: Color, to: Color, horizontal: bool },
    /// Sample the bound texture at the interpolated UV, modulated by the
    /// interpolated vertex color and `tint`.
    Textured { tint: Color },
}

impl Shader {
    fn shade(&self, texture: Option<&Texture>, v: &Varying, viewport: Rect) -> Color {
        match *self {
            Shader::Flat(c) => c,
            Shader::VertexColor => v.color,
            Shader::Gradient {
                from,
                to,
                horizontal,
            } => {
                let t = if horizontal {
                    (v.x - viewport.x as f32) / viewport.w.max(1) as f32
                } else {
                    (v.y - viewport.y as f32) / viewport.h.max(1) as f32
                };
                from.lerp(to, t.clamp(0.0, 1.0))
            }
            Shader::Textured { tint } => {
                let modulated = v.color.mul(tint);
                match texture {
                    Some(tex) => tex.sample(v.uv[0], v.uv[1]).mul(modulated),
                    None => modulated,
                }
            }
        }
    }
}

/// Per-fragment interpolation inputs handed to the shader.
#[derive(Clone, Copy, Debug)]
pub struct Varying {
    pub color: Color,
    pub uv: [f32; 2],
    pub x: f32,
    pub y: f32,
}

/// Vertex layout: 3D position, RGBA color, 2D texture coordinate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub color: Color,
    pub uv: [f32; 2],
}

impl Vertex {
    pub fn new(pos: [f32; 3], color: Color, uv: [f32; 2]) -> Vertex {
        Vertex { pos, color, uv }
    }

    /// 2D vertex at `z = 0` with white color and zero UV.
    pub fn xy(x: f32, y: f32) -> Vertex {
        Vertex {
            pos: [x, y, 0.0],
            color: Color::WHITE,
            uv: [0.0, 0.0],
        }
    }

    pub fn xyz(x: f32, y: f32, z: f32) -> Vertex {
        Vertex {
            pos: [x, y, z],
            color: Color::WHITE,
            uv: [0.0, 0.0],
        }
    }

    pub fn with_color(mut self, color: Color) -> Vertex {
        self.color = color;
        self
    }

    pub fn with_uv(mut self, u: f32, v: f32) -> Vertex {
        self.uv = [u, v];
        self
    }

    pub fn with_pos(mut self, x: f32, y: f32, z: f32) -> Vertex {
        self.pos = [x, y, z];
        self
    }
}

/// Lightweight CPU vertex buffer matching `glVertexAttribPointer` +
/// `glBufferData` for array/indexed draws.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VertexBuffer {
    pub vertices: Vec<Vertex>,
}

impl VertexBuffer {
    pub fn new() -> VertexBuffer {
        VertexBuffer {
            vertices: Vec::new(),
        }
    }

    pub fn from_vertices(vertices: Vec<Vertex>) -> VertexBuffer {
        VertexBuffer { vertices }
    }

    pub fn push(&mut self, vertex: Vertex) {
        self.vertices.push(vertex);
    }

    pub fn len(&self) -> usize {
        self.vertices.len()
    }

    pub fn is_empty(&self) -> bool {
        self.vertices.is_empty()
    }

    pub fn clear(&mut self) {
        self.vertices.clear();
    }

    pub fn as_slice(&self) -> &[Vertex] {
        &self.vertices
    }
}

#[derive(Clone, Copy)]
struct ScreenVertex {
    x: f32,
    y: f32,
    z: f32,
    inv_w: f32,
    color: Color,
    uv: [f32; 2],
}

/// Software rasterizer + shader stage rendering into a [`Framebuffer`].
pub struct Pipeline {
    pub framebuffer: Framebuffer,
    pub state: RenderState,
    pub transform: TransformStack,
    pub shader: Shader,
    pub texture: Option<Texture>,
}

impl Pipeline {
    pub fn new(width: i32, height: i32, format: ColorFormat) -> Pipeline {
        Pipeline::with_framebuffer(Framebuffer::new(width, height, format))
    }

    pub fn with_framebuffer(framebuffer: Framebuffer) -> Pipeline {
        Pipeline {
            framebuffer,
            state: RenderState::default(),
            transform: TransformStack::new(),
            shader: Shader::Flat(Color::WHITE),
            texture: None,
        }
    }

    pub fn reset_state(&mut self) {
        self.state = RenderState::default();
    }

    pub fn clear(&mut self, color: Color) {
        self.framebuffer.clear(color);
    }

    pub fn clear_color(&mut self, color: Color) {
        self.framebuffer.clear_color(color);
    }

    pub fn clear_depth(&mut self, depth: f32) {
        self.framebuffer.clear_depth(depth);
    }

    pub fn set_shader(&mut self, shader: Shader) {
        self.shader = shader;
    }

    pub fn bind_texture(&mut self, texture: Option<Texture>) {
        self.texture = texture;
    }

    pub fn set_viewport(&mut self, viewport: Option<Rect>) {
        self.state.viewport = viewport;
    }

    pub fn set_scissor(&mut self, scissor: Option<Rect>) {
        self.state.scissor = scissor;
    }

    pub fn set_alpha_blending(&mut self, enabled: bool) {
        self.state.blend = if enabled {
            Some(BlendState::ALPHA)
        } else {
            None
        };
    }

    /// Viewport rect in pixels (defaults to the full framebuffer).
    pub fn viewport_rect(&self) -> Rect {
        self.state.viewport.unwrap_or(Rect::new(
            0,
            0,
            self.framebuffer.width,
            self.framebuffer.height,
        ))
    }

    /// Viewport ∩ scissor ∩ framebuffer bounds.
    pub fn clip_rect(&self) -> Rect {
        let fb = Rect::new(
            0,
            0,
            self.framebuffer.width.max(0),
            self.framebuffer.height.max(0),
        );
        let vp = self.viewport_rect().intersect(fb);
        match self.state.scissor {
            Some(scissor) => vp.intersect(scissor),
            None => vp,
        }
    }

    /// Draw `vertices` in order with the given primitive mode.
    pub fn draw_arrays(&mut self, mode: Primitive, vertices: &[Vertex]) {
        let count = vertices.len();
        self.draw_range(mode, vertices, 0, count);
    }

    /// Draw a slice of a vertex array, matching `(mode, first, count)`.
    pub fn draw_range(&mut self, mode: Primitive, vertices: &[Vertex], first: usize, count: usize) {
        if vertices.is_empty() {
            return;
        }
        let end = first.saturating_add(count).min(vertices.len());
        if first >= end {
            return;
        }
        let viewport = self.viewport_rect();
        let clip = self.clip_rect();
        if clip.w <= 0 || clip.h <= 0 {
            return;
        }
        let transformed: Vec<Option<ScreenVertex>> = vertices[first..end]
            .iter()
            .map(|v| self.transform_vertex(v, viewport))
            .collect();
        match mode {
            Primitive::Points => {
                for v in transformed.into_iter().flatten() {
                    self.draw_point(v, clip);
                }
            }
            Primitive::Lines => {
                for pair in transformed.chunks(2) {
                    if pair.len() == 2 {
                        if let (Some(a), Some(b)) = (pair[0], pair[1]) {
                            self.draw_line(a, b, clip);
                        }
                    }
                }
            }
            Primitive::LineStrip => {
                for pair in transformed.windows(2) {
                    if let (Some(a), Some(b)) = (pair[0], pair[1]) {
                        self.draw_line(a, b, clip);
                    }
                }
            }
            Primitive::Triangles => {
                for tri in transformed.chunks(3) {
                    if tri.len() == 3 {
                        if let (Some(a), Some(b), Some(c)) = (tri[0], tri[1], tri[2]) {
                            self.draw_triangle(a, b, c, clip);
                        }
                    }
                }
            }
            Primitive::TriangleStrip => {
                for i in 0..transformed.len().saturating_sub(2) {
                    let (a, b, c) = if i % 2 == 0 {
                        (transformed[i], transformed[i + 1], transformed[i + 2])
                    } else {
                        (transformed[i + 1], transformed[i], transformed[i + 2])
                    };
                    if let (Some(a), Some(b), Some(c)) = (a, b, c) {
                        self.draw_triangle(a, b, c, clip);
                    }
                }
            }
            Primitive::TriangleFan => {
                for i in 1..transformed.len().saturating_sub(1) {
                    if let (Some(a), Some(b), Some(c)) =
                        (transformed[0], transformed[i], transformed[i + 1])
                    {
                        self.draw_triangle(a, b, c, clip);
                    }
                }
            }
        }
    }

    /// Indexed draw (`glDrawElements`) using 32-bit indices.
    pub fn draw_elements(&mut self, mode: Primitive, vertices: &[Vertex], indices: &[u32]) {
        if indices.is_empty() || vertices.is_empty() {
            return;
        }
        let mut gathered = Vec::with_capacity(indices.len());
        for &index in indices {
            match vertices.get(index as usize) {
                Some(v) => gathered.push(*v),
                None => return,
            }
        }
        self.draw_arrays(mode, &gathered);
    }

    /// Indexed draw (`glDrawElements(GL_UNSIGNED_SHORT, ...)`).
    pub fn draw_elements_u16(&mut self, mode: Primitive, vertices: &[Vertex], indices: &[u16]) {
        let widened: Vec<u32> = indices.iter().map(|&i| i as u32).collect();
        self.draw_elements(mode, vertices, &widened);
    }

    /// Convenience wrapper drawing a [`VertexBuffer`] range.
    pub fn draw_buffer(
        &mut self,
        mode: Primitive,
        buffer: &VertexBuffer,
        first: usize,
        count: usize,
    ) {
        self.draw_range(mode, buffer.as_slice(), first, count);
    }

    fn transform_vertex(&self, v: &Vertex, viewport: Rect) -> Option<ScreenVertex> {
        let clip = self
            .transform
            .current()
            .transform_vec4([v.pos[0], v.pos[1], v.pos[2], 1.0]);
        if clip[3] <= 1.0e-7 || !clip[3].is_finite() {
            return None;
        }
        let inv_w = 1.0 / clip[3];
        let ndc_x = clip[0] * inv_w;
        let ndc_y = clip[1] * inv_w;
        let ndc_z = clip[2] * inv_w;
        let sx = viewport.x as f32 + (ndc_x * 0.5 + 0.5) * viewport.w as f32;
        let sy = viewport.y as f32 + (0.5 - ndc_y * 0.5) * viewport.h as f32;
        let sz = ndc_z * 0.5 + 0.5;
        Some(ScreenVertex {
            x: sx,
            y: sy,
            z: sz,
            inv_w,
            color: v.color,
            uv: v.uv,
        })
    }

    fn draw_point(&mut self, v: ScreenVertex, clip: Rect) {
        let px = v.x.floor() as i32;
        let py = v.y.floor() as i32;
        if !clip.contains(px, py) {
            return;
        }
        let varying = Varying {
            color: v.color,
            uv: v.uv,
            x: v.x,
            y: v.y,
        };
        self.raster_pixel(px, py, v.z, varying, clip);
    }

    fn draw_line(&mut self, a: ScreenVertex, b: ScreenVertex, clip: Rect) {
        let x_min = clip.x as f32;
        let y_min = clip.y as f32;
        let x_max = (clip.x + clip.w) as f32;
        let y_max = (clip.y + clip.h) as f32;
        let dx = b.x - a.x;
        let dy = b.y - a.y;
        let mut t0 = 0.0f32;
        let mut t1 = 1.0f32;
        let edges = [
            (-dx, a.x - x_min),
            (dx, x_max - a.x),
            (-dy, a.y - y_min),
            (dy, y_max - a.y),
        ];
        for (p, q) in edges {
            if p == 0.0 {
                if q < 0.0 {
                    return;
                }
            } else {
                let r = q / p;
                if p < 0.0 {
                    if r > t1 {
                        return;
                    }
                    if r > t0 {
                        t0 = r;
                    }
                } else {
                    if r < t0 {
                        return;
                    }
                    if r < t1 {
                        t1 = r;
                    }
                }
            }
        }
        if t0 > t1 {
            return;
        }
        let start_x = a.x + dx * t0;
        let start_y = a.y + dy * t0;
        let start_z = a.z + (b.z - a.z) * t0;
        let end_x = a.x + dx * t1;
        let end_y = a.y + dy * t1;
        let end_z = a.z + (b.z - a.z) * t1;
        let c0 = a.color.lerp(b.color, t0);
        let c1 = a.color.lerp(b.color, t1);
        let uv0 = [a.uv[0] + (b.uv[0] - a.uv[0]) * t0, a.uv[1] + (b.uv[1] - a.uv[1]) * t0];
        let uv1 = [a.uv[0] + (b.uv[0] - a.uv[0]) * t1, a.uv[1] + (b.uv[1] - a.uv[1]) * t1];
        let seg_dx = end_x - start_x;
        let seg_dy = end_y - start_y;
        let steps = seg_dx.abs().max(seg_dy.abs()).ceil().max(1.0) as i32;
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let x = start_x + seg_dx * t;
            let y = start_y + seg_dy * t;
            let px = x.floor() as i32;
            let py = y.floor() as i32;
            if !clip.contains(px, py) {
                continue;
            }
            let varying = Varying {
                color: c0.lerp(c1, t),
                uv: [uv0[0] + (uv1[0] - uv0[0]) * t, uv0[1] + (uv1[1] - uv0[1]) * t],
                x,
                y,
            };
            self.raster_pixel(px, py, start_z + (end_z - start_z) * t, varying, clip);
        }
    }

    fn draw_triangle(&mut self, a: ScreenVertex, b: ScreenVertex, c: ScreenVertex, clip: Rect) {
        let area = cross2(b.x - a.x, b.y - a.y, c.x - a.x, c.y - a.y);
        if area == 0.0 || !area.is_finite() {
            return;
        }
        // Front faces (CCW in NDC) have negative signed area in y-down space.
        match self.state.cull {
            CullMode::Back if area > 0.0 => return,
            CullMode::Front if area < 0.0 => return,
            _ => {}
        }
        let min_x = a.x.min(b.x).min(c.x);
        let max_x = a.x.max(b.x).max(c.x);
        let min_y = a.y.min(b.y).min(c.y);
        let max_y = a.y.max(b.y).max(c.y);
        let x0 = (min_x.floor() as i32).max(clip.x);
        let x1 = (max_x.ceil() as i32).min(clip.x + clip.w);
        let y0 = (min_y.floor() as i32).max(clip.y);
        let y1 = (max_y.ceil() as i32).min(clip.y + clip.h);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let area_sign = if area > 0.0 { 1.0f32 } else { -1.0f32 };
        // Edge vectors in traversal order (b->c, c->a, a->b) for top-left rule.
        let e0d = (c.x - b.x, c.y - b.y);
        let e1d = (a.x - c.x, a.y - c.y);
        let e2d = (b.x - a.x, b.y - a.y);
        for py in y0..y1 {
            for px in x0..x1 {
                let cx = px as f32 + 0.5;
                let cy = py as f32 + 0.5;
                let e0 = cross2(e0d.0, e0d.1, cx - b.x, cy - b.y);
                let e1 = cross2(e1d.0, e1d.1, cx - c.x, cy - c.y);
                let e2 = cross2(e2d.0, e2d.1, cx - a.x, cy - a.y);
                if !edge_inside(e0, e0d, area_sign)
                    || !edge_inside(e1, e1d, area_sign)
                    || !edge_inside(e2, e2d, area_sign)
                {
                    continue;
                }
                let inv_area = 1.0 / area;
                let l0 = e0 * inv_area;
                let l1 = e1 * inv_area;
                let l2 = e2 * inv_area;
                let z = a.z * l0 + b.z * l1 + c.z * l2;
                let inv_w = a.inv_w * l0 + b.inv_w * l1 + c.inv_w * l2;
                let (color, uv) = if inv_w > 1.0e-9 {
                    let w = 1.0 / inv_w;
                    let r = (a.color.r * a.inv_w * l0
                        + b.color.r * b.inv_w * l1
                        + c.color.r * c.inv_w * l2)
                        * w;
                    let g = (a.color.g * a.inv_w * l0
                        + b.color.g * b.inv_w * l1
                        + c.color.g * c.inv_w * l2)
                        * w;
                    let bl = (a.color.b * a.inv_w * l0
                        + b.color.b * b.inv_w * l1
                        + c.color.b * c.inv_w * l2)
                        * w;
                    let al = (a.color.a * a.inv_w * l0
                        + b.color.a * b.inv_w * l1
                        + c.color.a * c.inv_w * l2)
                        * w;
                    let u = (a.uv[0] * a.inv_w * l0
                        + b.uv[0] * b.inv_w * l1
                        + c.uv[0] * c.inv_w * l2)
                        * w;
                    let v = (a.uv[1] * a.inv_w * l0
                        + b.uv[1] * b.inv_w * l1
                        + c.uv[1] * c.inv_w * l2)
                        * w;
                    (Color::new(r, g, bl, al), [u, v])
                } else {
                    (Color::TRANSPARENT, [0.0, 0.0])
                };
                let varying = Varying {
                    color,
                    uv,
                    x: cx,
                    y: cy,
                };
                self.raster_pixel(px, py, z, varying, clip);
            }
        }
    }

    fn raster_pixel(&mut self, x: i32, y: i32, depth: f32, varying: Varying, clip: Rect) {
        if !clip.contains(x, y) {
            return;
        }
        if self.state.depth_test {
            let stored = self.framebuffer.depth_at(x, y);
            if !self.state.depth_func.test(depth, stored) {
                return;
            }
        }
        if self.state.depth_write {
            self.framebuffer.set_depth(x, y, depth);
        }
        let viewport = self.viewport_rect();
        let shaded = self
            .shader
            .shade(self.texture.as_ref(), &varying, viewport)
            .clamp();
        match self.state.blend {
            Some(blend) => {
                let dst = self.framebuffer.pixel(x, y);
                self.framebuffer
                    .set_pixel(x, y, blend_colors(blend, shaded, dst));
            }
            None => self.framebuffer.set_pixel(x, y, shaded),
        }
    }
}

fn cross2(ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    ax * by - ay * bx
}

fn edge_inside(e: f32, dir: (f32, f32), area_sign: f32) -> bool {
    let e = e * area_sign;
    if e > 0.0 {
        return true;
    }
    if e < 0.0 {
        return false;
    }
    // Top-left fill rule: include pixels whose centers land exactly on a top
    // or left edge so adjacent triangles cover shared edges exactly once.
    let (dx, dy) = if area_sign > 0.0 {
        dir
    } else {
        (-dir.0, -dir.1)
    };
    (dy == 0.0 && dx > 0.0) || dy > 0.0
}

fn blend_factor_value(factor: BlendFactor, src: Color, dst: Color, channel: usize) -> f32 {
    let (s, d) = match channel {
        0 => (src.r, dst.r),
        1 => (src.g, dst.g),
        2 => (src.b, dst.b),
        _ => (src.a, dst.a),
    };
    match factor {
        BlendFactor::Zero => 0.0,
        BlendFactor::One => 1.0,
        BlendFactor::SrcColor => s,
        BlendFactor::OneMinusSrcColor => 1.0 - s,
        BlendFactor::SrcAlpha => src.a,
        BlendFactor::OneMinusSrcAlpha => 1.0 - src.a,
        BlendFactor::DstColor => d,
        BlendFactor::OneMinusDstColor => 1.0 - d,
        BlendFactor::DstAlpha => dst.a,
        BlendFactor::OneMinusDstAlpha => 1.0 - dst.a,
    }
}

/// Evaluate `src * srcFactor + dst * dstFactor` per channel.
pub fn blend_colors(blend: BlendState, src: Color, dst: Color) -> Color {
    let channel = |c: usize| {
        (src_component(src, c) * blend_factor_value(blend.src, src, dst, c)
            + src_component(dst, c) * blend_factor_value(blend.dst, src, dst, c))
        .clamp(0.0, 1.0)
    };
    Color {
        r: channel(0),
        g: channel(1),
        b: channel(2),
        a: channel(3),
    }
}

fn src_component(c: Color, channel: usize) -> f32 {
    match channel {
        0 => c.r,
        1 => c.g,
        2 => c.b,
        _ => c.a,
    }
}

// ---------------------------------------------------------------------------
// Demo scene
// ---------------------------------------------------------------------------

/// Render a small self-contained scene used by tests and the BMP export
/// path: a vertical gradient background, a checker-textured quad, an
/// alpha-blended triangle, a line and a few points.
pub fn render_demo(width: i32, height: i32, format: ColorFormat) -> Framebuffer {
    let mut pipe = Pipeline::new(width, height, format);
    if width <= 0 || height <= 0 {
        return pipe.framebuffer;
    }
    let w = width as f32;
    let h = height as f32;
    pipe.transform
        .load_matrix(Matrix4::ortho(0.0, w, h, 0.0, -1.0, 1.0));
    pipe.state.cull = CullMode::None;
    pipe.state.depth_test = true;
    pipe.state.depth_write = true;

    pipe.shader = Shader::Gradient {
        from: Color::from_u8(18, 26, 48, 255),
        to: Color::from_u8(88, 150, 214, 255),
        horizontal: false,
    };
    let background = [
        Vertex::xy(0.0, 0.0).with_pos(0.0, 0.0, -0.8),
        Vertex::xy(w, 0.0).with_pos(w, 0.0, -0.8),
        Vertex::xy(w, h).with_pos(w, h, -0.8),
        Vertex::xy(0.0, h).with_pos(0.0, h, -0.8),
    ];
    pipe.draw_elements(Primitive::Triangles, &background, &[0, 1, 2, 0, 2, 3]);

    let quad = [
        Vertex::xy(w * 0.2, h * 0.2)
            .with_pos(w * 0.2, h * 0.2, 0.0)
            .with_uv(0.0, 0.0),
        Vertex::xy(w * 0.8, h * 0.2)
            .with_pos(w * 0.8, h * 0.2, 0.0)
            .with_uv(1.0, 0.0),
        Vertex::xy(w * 0.8, h * 0.7)
            .with_pos(w * 0.8, h * 0.7, 0.0)
            .with_uv(1.0, 1.0),
        Vertex::xy(w * 0.2, h * 0.7)
            .with_pos(w * 0.2, h * 0.7, 0.0)
            .with_uv(0.0, 1.0),
    ];
    let texture = Texture::checker(
        8,
        8,
        2,
        Color::from_u8(240, 214, 92, 255),
        Color::from_u8(54, 84, 148, 255),
    );
    pipe.bind_texture(Some(texture));
    pipe.shader = Shader::Textured { tint: Color::WHITE };
    pipe.draw_elements(Primitive::Triangles, &quad, &[0, 1, 2, 0, 2, 3]);

    pipe.shader = Shader::Flat(Color::from_u8(255, 120, 40, 160));
    pipe.set_alpha_blending(true);
    pipe.state.cull = CullMode::None;
    let orange = Color::from_u8(255, 120, 40, 160);
    let tri = [
        Vertex::xy(w * 0.35, h * 0.60)
            .with_pos(w * 0.35, h * 0.60, 0.4)
            .with_color(orange),
        Vertex::xy(w * 0.65, h * 0.60)
            .with_pos(w * 0.65, h * 0.60, 0.4)
            .with_color(orange),
        Vertex::xy(w * 0.50, h * 0.88)
            .with_pos(w * 0.50, h * 0.88, 0.4)
            .with_color(orange),
    ];
    pipe.draw_arrays(Primitive::Triangles, &tri);

    pipe.shader = Shader::Flat(Color::from_u8(255, 255, 255, 255));
    pipe.set_alpha_blending(false);
    let line = [
        Vertex::xy(0.0, h * 0.76).with_pos(0.0, h * 0.76, 0.6),
        Vertex::xy(w, h * 0.76).with_pos(w, h * 0.76, 0.6),
    ];
    pipe.draw_arrays(Primitive::Lines, &line);
    let points = [
        Vertex::xy(w * 0.10, h * 0.10).with_pos(w * 0.10, h * 0.10, 0.8),
        Vertex::xy(w * 0.90, h * 0.10).with_pos(w * 0.90, h * 0.10, 0.8),
        Vertex::xy(w * 0.90, h * 0.90).with_pos(w * 0.90, h * 0.90, 0.8),
    ];
    pipe.draw_arrays(Primitive::Points, &points);

    pipe.framebuffer
}

// ---------------------------------------------------------------------------
// Internal unit tests (lib target)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_rgba8888_roundtrip() {
        let c = Color::from_u8(0x12, 0x34, 0x56, 0x78);
        assert_eq!(c.to_rgba_u8(), [0x12, 0x34, 0x56, 0x78]);
        assert_eq!(Color::from_u32_rgba(0x12345678).to_u32_rgba(), 0x12345678);
    }

    #[test]
    fn rgb565_roundtrip_within_quantization() {
        let c = Color::from_u8(255, 128, 0, 255);
        let back = Color::from_rgb565(c.to_rgb565());
        assert!((back.r - 1.0).abs() < 0.05);
        assert!((back.g - 0.502).abs() < 0.02);
        assert!(back.b.abs() < 0.001);
    }

    #[test]
    fn mirrored_repeat_wraps_inside_period() {
        assert_eq!(wrap_coord(0, 3, TextureWrap::MirroredRepeat), 0);
        assert_eq!(wrap_coord(1, 3, TextureWrap::MirroredRepeat), 1);
        assert_eq!(wrap_coord(2, 3, TextureWrap::MirroredRepeat), 2);
        assert_eq!(wrap_coord(3, 3, TextureWrap::MirroredRepeat), 2);
        assert_eq!(wrap_coord(4, 3, TextureWrap::MirroredRepeat), 1);
        assert_eq!(wrap_coord(5, 3, TextureWrap::MirroredRepeat), 0);
        assert_eq!(wrap_coord(6, 3, TextureWrap::MirroredRepeat), 0);
        assert_eq!(wrap_coord(-1, 3, TextureWrap::MirroredRepeat), 0);
        assert_eq!(wrap_coord(-2, 3, TextureWrap::MirroredRepeat), 1);
    }

    #[test]
    fn rect_intersection_clamps_to_overlap() {
        let a = Rect::new(0, 0, 10, 10);
        let b = Rect::new(5, 6, 8, 8);
        assert_eq!(a.intersect(b), Rect::new(5, 6, 5, 4));
        let c = Rect::new(20, 20, 4, 4);
        let empty = a.intersect(c);
        assert_eq!((empty.w, empty.h), (0, 0));
    }

    #[test]
    fn transform_stack_never_pops_base() {
        let mut stack = TransformStack::new();
        stack.translate(3.0, 0.0, 0.0);
        assert!(!stack.pop());
        assert_eq!(stack.depth(), 1);
        let p = stack.current().transform_point([1.0, 2.0, 0.0]);
        assert!((p[0] - 4.0).abs() < 1e-5);
    }
}
