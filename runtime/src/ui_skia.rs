// SPDX-License-Identifier: GPL-3.0-or-later
//! Pure-Rust 2D software canvas renderer (Skia-style subset).
//!
//! The renderer owns an RGBA8888 surface (non-premultiplied, top-left origin)
//! and supports paths (lines, quadratic and cubic beziers flattened to
//! polylines), fills and strokes, coverage antialiasing, rectangular and
//! arbitrary path clipping, an affine transform state stack, linear and radial
//! gradients, Porter-Duff-style alpha blending, a 5x7 bitmap font, and bitmap
//! blitting with alpha, scaling and rotation. No external crates are used.

use std::path::Path as FsPath;

// ---------------------------------------------------------------------------
// Basic geometry and color types
// ---------------------------------------------------------------------------

/// Straight-alpha RGBA color (0..=255 per channel).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const TRANSPARENT: Color = Color::new(0, 0, 0, 0);
    pub const BLACK: Color = Color::new(0, 0, 0, 255);
    pub const WHITE: Color = Color::new(255, 255, 255, 255);
    pub const RED: Color = Color::new(255, 0, 0, 255);
    pub const GREEN: Color = Color::new(0, 255, 0, 255);
    pub const BLUE: Color = Color::new(0, 0, 255, 255);

    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Color {
        Color { r, g, b, a }
    }

    pub const fn rgb(r: u8, g: u8, b: u8) -> Color {
        Color { r, g, b, a: 255 }
    }

    /// Build from `0xRRGGBBAA`.
    pub const fn from_rgba_u32(v: u32) -> Color {
        Color {
            r: (v >> 24) as u8,
            g: (v >> 16) as u8,
            b: (v >> 8) as u8,
            a: v as u8,
        }
    }

    /// Encode as `0xRRGGBBAA`.
    pub const fn to_rgba_u32(self) -> u32 {
        ((self.r as u32) << 24) | ((self.g as u32) << 16) | ((self.b as u32) << 8) | self.a as u32
    }

    pub const fn with_alpha(self, a: u8) -> Color {
        Color { a, ..self }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub const fn new(x: f32, y: f32) -> Point {
        Point { x, y }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }

    pub const fn from_ltrb(left: f32, top: f32, right: f32, bottom: f32) -> Rect {
        Rect {
            x: left,
            y: top,
            w: right - left,
            h: bottom - top,
        }
    }

    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }

    pub fn is_empty(&self) -> bool {
        self.w <= 0.0 || self.h <= 0.0
    }

    pub fn intersect(&self, other: Rect) -> Rect {
        let left = self.x.max(other.x);
        let top = self.y.max(other.y);
        let right = self.right().min(other.right());
        let bottom = self.bottom().min(other.bottom());
        Rect {
            x: left,
            y: top,
            w: (right - left).max(0.0),
            h: (bottom - top).max(0.0),
        }
    }

    pub fn contains(&self, p: Point) -> bool {
        p.x >= self.x && p.y >= self.y && p.x < self.right() && p.y < self.bottom()
    }
}

/// 2D affine transform: `x' = a*x + c*y + tx`, `y' = b*x + d*y + ty`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Matrix {
    pub a: f32,
    pub b: f32,
    pub c: f32,
    pub d: f32,
    pub tx: f32,
    pub ty: f32,
}

impl Matrix {
    pub const fn identity() -> Matrix {
        Matrix {
            a: 1.0,
            b: 0.0,
            c: 0.0,
            d: 1.0,
            tx: 0.0,
            ty: 0.0,
        }
    }

    pub const fn translate(tx: f32, ty: f32) -> Matrix {
        Matrix {
            a: 1.0,
            b: 0.0,
            c: 0.0,
            d: 1.0,
            tx,
            ty,
        }
    }

    pub const fn scale(sx: f32, sy: f32) -> Matrix {
        Matrix {
            a: sx,
            b: 0.0,
            c: 0.0,
            d: sy,
            tx: 0.0,
            ty: 0.0,
        }
    }

    pub fn rotate(radians: f32) -> Matrix {
        let (sin, cos) = radians.sin_cos();
        Matrix {
            a: cos,
            b: sin,
            c: -sin,
            d: cos,
            tx: 0.0,
            ty: 0.0,
        }
    }

    /// Matrix product `self * other`: points are transformed by `other` first,
    /// then by `self`.
    pub fn mul(&self, other: &Matrix) -> Matrix {
        Matrix {
            a: self.a * other.a + self.c * other.b,
            b: self.b * other.a + self.d * other.b,
            c: self.a * other.c + self.c * other.d,
            d: self.b * other.c + self.d * other.d,
            tx: self.a * other.tx + self.c * other.ty + self.tx,
            ty: self.b * other.tx + self.d * other.ty + self.ty,
        }
    }

    pub fn map_point(&self, p: Point) -> Point {
        Point {
            x: self.a * p.x + self.c * p.y + self.tx,
            y: self.b * p.x + self.d * p.y + self.ty,
        }
    }

    pub fn determinant(&self) -> f32 {
        self.a * self.d - self.b * self.c
    }

    pub fn inverse(&self) -> Option<Matrix> {
        let det = self.determinant();
        if det.abs() < 1e-12 {
            return None;
        }
        let inv = 1.0 / det;
        let a = self.d * inv;
        let b = -self.b * inv;
        let c = -self.c * inv;
        let d = self.a * inv;
        Some(Matrix {
            a,
            b,
            c,
            d,
            tx: -(a * self.tx + c * self.ty),
            ty: -(b * self.tx + d * self.ty),
        })
    }

    /// Uniform scale factor for stroke widths (square root of |det|).
    pub fn scale_factor(&self) -> f32 {
        self.determinant().abs().sqrt()
    }
}

// ---------------------------------------------------------------------------
// Gradients
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColorStop {
    pub offset: f32,
    pub color: Color,
}

impl ColorStop {
    pub const fn new(offset: f32, color: Color) -> ColorStop {
        ColorStop { offset, color }
    }
}

/// Shader evaluated in local (pre-transform) coordinates.
#[derive(Clone, Debug, PartialEq)]
pub enum Shader {
    Linear {
        start: Point,
        end: Point,
        stops: Vec<ColorStop>,
    },
    Radial {
        center: Point,
        radius: f32,
        stops: Vec<ColorStop>,
    },
}

impl Shader {
    pub fn linear(start: Point, end: Point, stops: Vec<ColorStop>) -> Shader {
        Shader::Linear { start, end, stops }
    }

    pub fn radial(center: Point, radius: f32, stops: Vec<ColorStop>) -> Shader {
        Shader::Radial {
            center,
            radius,
            stops,
        }
    }

    pub fn sample(&self, local: Point) -> Color {
        match self {
            Shader::Linear { start, end, stops } => {
                let dx = end.x - start.x;
                let dy = end.y - start.y;
                let len2 = dx * dx + dy * dy;
                let t = if len2 < 1e-12 {
                    0.0
                } else {
                    ((local.x - start.x) * dx + (local.y - start.y) * dy) / len2
                };
                sample_stops(stops, t)
            }
            Shader::Radial {
                center,
                radius,
                stops,
            } => {
                if *radius <= 0.0 {
                    return sample_stops(stops, 1.0);
                }
                let dx = local.x - center.x;
                let dy = local.y - center.y;
                let t = (dx * dx + dy * dy).sqrt() / *radius;
                sample_stops(stops, t)
            }
        }
    }
}

fn sample_stops(stops: &[ColorStop], t: f32) -> Color {
    if stops.is_empty() {
        return Color::TRANSPARENT;
    }
    let t = t.clamp(0.0, 1.0);
    if t <= stops[0].offset {
        return stops[0].color;
    }
    for pair in stops.windows(2) {
        let a = pair[0];
        let b = pair[1];
        if t <= b.offset {
            let span = b.offset - a.offset;
            let f = if span.abs() < 1e-6 {
                1.0
            } else {
                ((t - a.offset) / span).clamp(0.0, 1.0)
            };
            return lerp_color(a.color, b.color, f);
        }
    }
    stops[stops.len() - 1].color
}

fn lerp_color(a: Color, b: Color, t: f32) -> Color {
    let mix = |x: u8, y: u8| -> u8 {
        ((x as f32) + ((y as f32) - (x as f32)) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color {
        r: mix(a.r, b.r),
        g: mix(a.g, b.g),
        b: mix(a.b, b.b),
        a: mix(a.a, b.a),
    }
}

// ---------------------------------------------------------------------------
// Paths
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
enum Cmd {
    Move(Point),
    Line(Point),
    Quad(Point, Point),
    Cubic(Point, Point, Point),
    Close,
}

/// A vector path made of line, quadratic and cubic segments.
#[derive(Clone, Debug, Default)]
pub struct Path {
    cmds: Vec<Cmd>,
}

impl Path {
    pub fn new() -> Path {
        Path { cmds: Vec::new() }
    }

    pub fn move_to(&mut self, x: f32, y: f32) -> &mut Path {
        self.cmds.push(Cmd::Move(Point::new(x, y)));
        self
    }

    pub fn line_to(&mut self, x: f32, y: f32) -> &mut Path {
        self.cmds.push(Cmd::Line(Point::new(x, y)));
        self
    }

    pub fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) -> &mut Path {
        self.cmds
            .push(Cmd::Quad(Point::new(cx, cy), Point::new(x, y)));
        self
    }

    pub fn cubic_to(
        &mut self,
        c1x: f32,
        c1y: f32,
        c2x: f32,
        c2y: f32,
        x: f32,
        y: f32,
    ) -> &mut Path {
        self.cmds.push(Cmd::Cubic(
            Point::new(c1x, c1y),
            Point::new(c2x, c2y),
            Point::new(x, y),
        ));
        self
    }

    pub fn close(&mut self) -> &mut Path {
        self.cmds.push(Cmd::Close);
        self
    }

    pub fn add_rect(&mut self, rect: Rect) -> &mut Path {
        self.move_to(rect.x, rect.y);
        self.line_to(rect.right(), rect.y);
        self.line_to(rect.right(), rect.bottom());
        self.line_to(rect.x, rect.bottom());
        self.close()
    }

    pub fn add_round_rect(&mut self, rect: Rect, rx: f32, ry: f32) -> &mut Path {
        if rect.is_empty() {
            return self;
        }
        let rx = rx.max(0.0).min(rect.w * 0.5);
        let ry = ry.max(0.0).min(rect.h * 0.5);
        if rx <= 0.0 || ry <= 0.0 {
            return self.add_rect(rect);
        }
        let x = rect.x;
        let y = rect.y;
        let r = rect.right();
        let b = rect.bottom();
        // Cubic approximation of a quarter ellipse.
        let k = 0.552_284_8;
        let kx = rx * k;
        let ky = ry * k;
        self.move_to(x + rx, y);
        self.line_to(r - rx, y);
        self.cubic_to(r - rx + kx, y, r, y + ry - ky, r, y + ry);
        self.line_to(r, b - ry);
        self.cubic_to(r, b - ry + ky, r - rx + kx, b, r - rx, b);
        self.line_to(x + rx, b);
        self.cubic_to(x + rx - kx, b, x, b - ry + ky, x, b - ry);
        self.line_to(x, y + ry);
        self.cubic_to(x, y + ry - ky, x + rx - kx, y, x + rx, y);
        self.close()
    }

    pub fn add_oval(&mut self, rect: Rect) -> &mut Path {
        if rect.is_empty() {
            return self;
        }
        let cx = rect.x + rect.w * 0.5;
        let cy = rect.y + rect.h * 0.5;
        let rx = rect.w * 0.5;
        let ry = rect.h * 0.5;
        let k = 0.552_284_8;
        let kx = rx * k;
        let ky = ry * k;
        self.move_to(cx + rx, cy);
        self.cubic_to(cx + rx, cy + ky, cx + kx, cy + ry, cx, cy + ry);
        self.cubic_to(cx - kx, cy + ry, cx - rx, cy + ky, cx - rx, cy);
        self.cubic_to(cx - rx, cy - ky, cx - kx, cy - ry, cx, cy - ry);
        self.cubic_to(cx + kx, cy - ry, cx + rx, cy - ky, cx + rx, cy);
        self.close()
    }

    pub fn add_circle(&mut self, cx: f32, cy: f32, r: f32) -> &mut Path {
        self.add_oval(Rect::new(cx - r, cy - r, r * 2.0, r * 2.0))
    }

    pub fn add_path(&mut self, other: &Path) -> &mut Path {
        self.cmds.extend_from_slice(&other.cmds);
        self
    }

    /// True when the path has no commands.
    pub fn is_empty(&self) -> bool {
        self.cmds.is_empty()
    }

    /// Approximate the path with polylines whose curve segments stay within
    /// `tolerance` (in path units) of the true curves.
    pub fn flatten(&self, tolerance: f32) -> Vec<Vec<Point>> {
        let tol = if tolerance.is_finite() && tolerance > 0.0 {
            tolerance
        } else {
            0.25
        };
        let mut polys = Vec::new();
        let mut current: Vec<Point> = Vec::new();
        let mut cur = Point::new(0.0, 0.0);
        let mut start = Point::new(0.0, 0.0);
        for cmd in &self.cmds {
            match *cmd {
                Cmd::Move(p) => {
                    flush_polyline(&mut current, &mut polys);
                    current.push(p);
                    cur = p;
                    start = p;
                }
                Cmd::Line(p) => {
                    if current.is_empty() {
                        current.push(cur);
                    }
                    push_unique(&mut current, p);
                    cur = p;
                }
                Cmd::Quad(c, p) => {
                    if current.is_empty() {
                        current.push(cur);
                    }
                    flatten_quad(cur, c, p, tol, 0, &mut current);
                    cur = p;
                }
                Cmd::Cubic(c1, c2, p) => {
                    if current.is_empty() {
                        current.push(cur);
                    }
                    flatten_cubic(cur, c1, c2, p, tol, 0, &mut current);
                    cur = p;
                }
                Cmd::Close => {
                    if !current.is_empty() {
                        push_unique(&mut current, start);
                        flush_polyline(&mut current, &mut polys);
                    }
                    cur = start;
                }
            }
        }
        flush_polyline(&mut current, &mut polys);
        polys
    }
}

fn flush_polyline(current: &mut Vec<Point>, polys: &mut Vec<Vec<Point>>) {
    if current.len() >= 2 {
        polys.push(std::mem::take(current));
    } else {
        current.clear();
    }
}

fn push_unique(out: &mut Vec<Point>, p: Point) {
    if let Some(last) = out.last() {
        if (last.x - p.x).abs() < 1e-6 && (last.y - p.y).abs() < 1e-6 {
            return;
        }
    }
    out.push(p);
}

fn dist_to_line(p: Point, a: Point, b: Point) -> f32 {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let len2 = dx * dx + dy * dy;
    if len2 < 1e-12 {
        return ((p.x - a.x).powi(2) + (p.y - a.y).powi(2)).sqrt();
    }
    ((p.x - a.x) * dy - (p.y - a.y) * dx).abs() / len2.sqrt()
}

fn flatten_quad(p0: Point, p1: Point, p2: Point, tol: f32, depth: u32, out: &mut Vec<Point>) {
    if depth >= 16 || dist_to_line(p1, p0, p2) <= tol {
        push_unique(out, p2);
        return;
    }
    let p01 = Point::new((p0.x + p1.x) * 0.5, (p0.y + p1.y) * 0.5);
    let p12 = Point::new((p1.x + p2.x) * 0.5, (p1.y + p2.y) * 0.5);
    let p012 = Point::new((p01.x + p12.x) * 0.5, (p01.y + p12.y) * 0.5);
    flatten_quad(p0, p01, p012, tol, depth + 1, out);
    flatten_quad(p012, p12, p2, tol, depth + 1, out);
}

fn flatten_cubic(
    p0: Point,
    p1: Point,
    p2: Point,
    p3: Point,
    tol: f32,
    depth: u32,
    out: &mut Vec<Point>,
) {
    let flat = dist_to_line(p1, p0, p3).max(dist_to_line(p2, p0, p3));
    if depth >= 16 || flat <= tol {
        push_unique(out, p3);
        return;
    }
    let p01 = mid(p0, p1);
    let p12 = mid(p1, p2);
    let p23 = mid(p2, p3);
    let p012 = mid(p01, p12);
    let p123 = mid(p12, p23);
    let p0123 = mid(p012, p123);
    flatten_cubic(p0, p01, p012, p0123, tol, depth + 1, out);
    flatten_cubic(p0123, p123, p23, p3, tol, depth + 1, out);
}

fn mid(a: Point, b: Point) -> Point {
    Point::new((a.x + b.x) * 0.5, (a.y + b.y) * 0.5)
}

// ---------------------------------------------------------------------------
// Paint and blending
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Fill,
    Stroke,
}

/// Porter-Duff-style compositing modes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlendMode {
    Clear,
    Src,
    Dst,
    SrcOver,
    DstOver,
    SrcIn,
    DstIn,
    SrcOut,
    DstOut,
    SrcAtop,
    DstAtop,
    Xor,
    Plus,
    Multiply,
    Screen,
}

#[derive(Clone, Debug)]
pub struct Paint {
    pub color: Color,
    pub style: Style,
    pub stroke_width: f32,
    pub anti_alias: bool,
    pub shader: Option<Shader>,
    pub blend: BlendMode,
}

impl Paint {
    pub fn fill(color: Color) -> Paint {
        Paint {
            color,
            style: Style::Fill,
            stroke_width: 1.0,
            anti_alias: true,
            shader: None,
            blend: BlendMode::SrcOver,
        }
    }

    pub fn stroke(color: Color, width: f32) -> Paint {
        Paint {
            color,
            style: Style::Stroke,
            stroke_width: width,
            anti_alias: true,
            shader: None,
            blend: BlendMode::SrcOver,
        }
    }

    pub fn with_shader(mut self, shader: Shader) -> Paint {
        self.shader = Some(shader);
        self
    }

    pub fn with_blend(mut self, blend: BlendMode) -> Paint {
        self.blend = blend;
        self
    }

    pub fn with_antialias(mut self, anti_alias: bool) -> Paint {
        self.anti_alias = anti_alias;
        self
    }
}

impl Default for Paint {
    fn default() -> Paint {
        Paint::fill(Color::BLACK)
    }
}

/// Composite `src` over/with `dst` according to a Porter-Duff-style mode.
/// Channels in `dst` are straight-alpha RGBA bytes.
fn blend_pixel(dst: &mut [u8], src: Color, coverage: f32, mode: BlendMode) {
    let cov = coverage.clamp(0.0, 1.0);
    if cov <= 0.0 || dst.len() < 4 {
        return;
    }
    let sr = src.r as f32 / 255.0;
    let sg = src.g as f32 / 255.0;
    let sb = src.b as f32 / 255.0;
    let sa = (src.a as f32 / 255.0) * cov;
    let da = dst[3] as f32 / 255.0;
    let dr = dst[0] as f32 / 255.0;
    let dg = dst[1] as f32 / 255.0;
    let db = dst[2] as f32 / 255.0;

    // Premultiplied source and destination components.
    let srp = sr * sa;
    let sgp = sg * sa;
    let sbp = sb * sa;
    let drp = dr * da;
    let dgp = dg * da;
    let dbp = db * da;

    let combine = |s: f32, d: f32| -> f32 {
        match mode {
            BlendMode::Clear => 0.0,
            BlendMode::Src => s,
            BlendMode::Dst => d,
            BlendMode::SrcOver => s + d * (1.0 - sa),
            BlendMode::DstOver => d + s * (1.0 - da),
            BlendMode::SrcIn => s * da,
            BlendMode::DstIn => d * sa,
            BlendMode::SrcOut => s * (1.0 - da),
            BlendMode::DstOut => d * (1.0 - sa),
            BlendMode::SrcAtop => s * da + d * (1.0 - sa),
            BlendMode::DstAtop => d * sa + s * (1.0 - da),
            BlendMode::Xor => s * (1.0 - da) + d * (1.0 - sa),
            BlendMode::Plus => (s + d).min(1.0),
            BlendMode::Multiply => s * d + s * (1.0 - da) + d * (1.0 - sa),
            BlendMode::Screen => s + d - s * d,
        }
    };

    let oa = combine(sa, da).clamp(0.0, 1.0);
    if oa <= 1e-6 {
        dst[0] = 0;
        dst[1] = 0;
        dst[2] = 0;
        dst[3] = 0;
        return;
    }
    let orp = combine(srp, drp).clamp(0.0, 1.0);
    let ogp = combine(sgp, dgp).clamp(0.0, 1.0);
    let obp = combine(sbp, dbp).clamp(0.0, 1.0);
    let to_u8 = |v: f32| -> u8 { (v.clamp(0.0, 1.0) * 255.0).round() as u8 };
    dst[0] = to_u8(orp / oa);
    dst[1] = to_u8(ogp / oa);
    dst[2] = to_u8(obp / oa);
    dst[3] = to_u8(oa);
}

// ---------------------------------------------------------------------------
// Canvas
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct State {
    matrix: Matrix,
    clip: Vec<f32>,
}

const AA_OFFSETS: [f32; 4] = [0.125, 0.375, 0.625, 0.875];

#[derive(Clone, Copy, Debug)]
struct Edge {
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
}

/// RGBA8888 software canvas with a save/restore state stack.
#[derive(Clone)]
pub struct Canvas {
    width: usize,
    height: usize,
    pixels: Vec<u8>,
    state: State,
    stack: Vec<State>,
}

impl Canvas {
    pub fn new(width: usize, height: usize) -> Canvas {
        let pixels = vec![0u8; width * height * 4];
        Canvas {
            width,
            height,
            pixels,
            state: State {
                matrix: Matrix::identity(),
                clip: vec![1.0; width * height],
            },
            stack: Vec::new(),
        }
    }

    pub fn with_color(width: usize, height: usize, color: Color) -> Canvas {
        let mut canvas = Canvas::new(width, height);
        canvas.clear(color);
        canvas
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.height
    }

    /// Replace every pixel with `color`, ignoring transform, clip and blend.
    pub fn clear(&mut self, color: Color) {
        for chunk in self.pixels.chunks_exact_mut(4) {
            chunk[0] = color.r;
            chunk[1] = color.g;
            chunk[2] = color.b;
            chunk[3] = color.a;
        }
    }

    pub fn pixel(&self, x: usize, y: usize) -> Color {
        if x >= self.width || y >= self.height {
            return Color::TRANSPARENT;
        }
        let off = (y * self.width + x) * 4;
        Color::new(
            self.pixels[off],
            self.pixels[off + 1],
            self.pixels[off + 2],
            self.pixels[off + 3],
        )
    }

    /// Raw RGBA8888 pixels (row-major, top-left origin, straight alpha).
    pub fn pixels_rgba(&self) -> &[u8] {
        &self.pixels
    }

    pub fn to_rgba(&self) -> Vec<u8> {
        self.pixels.clone()
    }

    /// Composite the RGBA surface over white and convert it to the crate's
    /// RGB888 [`crate::surface::Surface`], which supplies BMP/PPM/PNG output.
    pub fn to_surface(&self) -> crate::surface::Surface {
        let mut rgb = Vec::with_capacity(self.width * self.height * 3);
        for chunk in self.pixels.chunks_exact(4) {
            let a = chunk[3] as u32;
            let inv = 255 - a;
            for &c in &chunk[0..3] {
                let v = (c as u32 * a + 255 * inv + 127) / 255;
                rgb.push(v as u8);
            }
        }
        crate::surface::Surface {
            width: self.width as i32,
            height: self.height as i32,
            pixels: rgb,
        }
    }

    /// Encode the composited canvas as an 8-bit RGB PNG via the existing
    /// `Surface::to_png` encoder.
    pub fn to_png(&self) -> Vec<u8> {
        self.to_surface().to_png()
    }

    pub fn write_png(&self, path: &FsPath) -> std::io::Result<()> {
        std::fs::write(path, self.to_png())
    }

    // -- Transform and state stack -----------------------------------------

    pub fn save(&mut self) {
        self.stack.push(self.state.clone());
    }

    pub fn restore(&mut self) {
        if let Some(prev) = self.stack.pop() {
            self.state = prev;
        }
    }

    /// Number of saved states currently on the stack.
    pub fn save_count(&self) -> usize {
        self.stack.len()
    }

    /// Pop saved states until the stack holds `count` entries.
    pub fn restore_to_count(&mut self, count: usize) {
        while self.stack.len() > count {
            self.restore();
        }
    }

    pub fn concat(&mut self, m: &Matrix) {
        self.state.matrix = self.state.matrix.mul(m);
    }

    pub fn set_matrix(&mut self, m: Matrix) {
        self.state.matrix = m;
    }

    pub fn matrix(&self) -> Matrix {
        self.state.matrix
    }

    pub fn reset_matrix(&mut self) {
        self.state.matrix = Matrix::identity();
    }

    pub fn translate(&mut self, tx: f32, ty: f32) {
        self.concat(&Matrix::translate(tx, ty));
    }

    pub fn scale(&mut self, sx: f32, sy: f32) {
        self.concat(&Matrix::scale(sx, sy));
    }

    pub fn rotate(&mut self, radians: f32) {
        self.concat(&Matrix::rotate(radians));
    }

    // -- Clipping ----------------------------------------------------------

    pub fn clip_rect(&mut self, rect: Rect) {
        let mut path = Path::new();
        path.add_rect(rect);
        self.clip_path(&path);
    }

    /// Intersect the current clip with the interior of `path` (nonzero fill).
    /// The clip persists until the matching `restore`.
    pub fn clip_path(&mut self, path: &Path) {
        let polys = self.transformed_polylines(path);
        let mut edges = Vec::new();
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for poly in &polys {
            if poly.len() < 2 {
                continue;
            }
            for p in poly {
                min_x = min_x.min(p.x);
                min_y = min_y.min(p.y);
                max_x = max_x.max(p.x);
                max_y = max_y.max(p.y);
            }
            for i in 0..poly.len() {
                let a = poly[i];
                let b = poly[(i + 1) % poly.len()];
                if a.y != b.y {
                    edges.push(Edge {
                        x0: a.x,
                        y0: a.y,
                        x1: b.x,
                        y1: b.y,
                    });
                }
            }
        }
        if edges.is_empty() {
            for c in self.state.clip.iter_mut() {
                *c = 0.0;
            }
            return;
        }
        let (x0, y0, x1, y1) = self.pixel_bounds(min_x, min_y, max_x, max_y);
        // Zero everything outside the path bounds, then multiply coverage
        // inside them.
        for y in 0..self.height {
            for x in 0..self.width {
                let idx = y * self.width + x;
                if self.state.clip[idx] == 0.0 {
                    continue;
                }
                if x < x0 || x >= x1 || y < y0 || y >= y1 {
                    self.state.clip[idx] = 0.0;
                } else {
                    let cov = sample_coverage(&edges, x, y, true);
                    self.state.clip[idx] *= cov;
                }
            }
        }
    }

    /// Bounding box of pixels with a non-zero clip, in device pixels.
    pub fn clip_bounds(&self) -> Option<Rect> {
        let mut min_x = usize::MAX;
        let mut min_y = usize::MAX;
        let mut max_x = 0usize;
        let mut max_y = 0usize;
        let mut any = false;
        for y in 0..self.height {
            for x in 0..self.width {
                if self.state.clip[y * self.width + x] > 0.0 {
                    any = true;
                    min_x = min_x.min(x);
                    min_y = min_y.min(y);
                    max_x = max_x.max(x);
                    max_y = max_y.max(y);
                }
            }
        }
        if any {
            Some(Rect::new(
                min_x as f32,
                min_y as f32,
                (max_x - min_x + 1) as f32,
                (max_y - min_y + 1) as f32,
            ))
        } else {
            None
        }
    }

    fn pixel_bounds(
        &self,
        min_x: f32,
        min_y: f32,
        max_x: f32,
        max_y: f32,
    ) -> (usize, usize, usize, usize) {
        let w = self.width as f32;
        let h = self.height as f32;
        let x0 = min_x.floor().max(0.0).min(w) as usize;
        let y0 = min_y.floor().max(0.0).min(h) as usize;
        let x1 = max_x.ceil().max(0.0).min(w) as usize;
        let y1 = max_y.ceil().max(0.0).min(h) as usize;
        (x0, y0, x1, y1)
    }

    fn transformed_polylines(&self, path: &Path) -> Vec<Vec<Point>> {
        let scale = self.state.matrix.scale_factor();
        if scale <= 0.0 || !scale.is_finite() {
            return Vec::new();
        }
        let tol = 0.1 / scale;
        path.flatten(tol)
            .into_iter()
            .map(|poly| {
                poly.into_iter()
                    .map(|p| self.state.matrix.map_point(p))
                    .collect()
            })
            .collect()
    }

    // -- Drawing -----------------------------------------------------------

    /// Draw `path` using `paint.style` (fill or stroke).
    pub fn draw_path(&mut self, path: &Path, paint: &Paint) {
        match paint.style {
            Style::Fill => self.fill_path(path, paint),
            Style::Stroke => self.stroke_path(path, paint),
        }
    }

    /// Fill `path` with the paint's color/shader (ignores `paint.style`).
    pub fn fill_path(&mut self, path: &Path, paint: &Paint) {
        let inv = match self.state.matrix.inverse() {
            Some(inv) => inv,
            None => return,
        };
        let polys = self.transformed_polylines(path);
        let mut edges = Vec::new();
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for poly in &polys {
            if poly.len() < 2 {
                continue;
            }
            for p in poly {
                min_x = min_x.min(p.x);
                min_y = min_y.min(p.y);
                max_x = max_x.max(p.x);
                max_y = max_y.max(p.y);
            }
            for i in 0..poly.len() {
                let a = poly[i];
                let b = poly[(i + 1) % poly.len()];
                if a.y != b.y {
                    edges.push(Edge {
                        x0: a.x,
                        y0: a.y,
                        x1: b.x,
                        y1: b.y,
                    });
                }
            }
        }
        if edges.is_empty() {
            return;
        }
        let (x0, y0, x1, y1) = self.pixel_bounds(min_x, min_y, max_x, max_y);
        let color = paint.color;
        for y in y0..y1 {
            for x in x0..x1 {
                let idx = y * self.width + x;
                let clip = self.state.clip[idx];
                if clip <= 0.0 {
                    continue;
                }
                let cov = sample_coverage(&edges, x, y, paint.anti_alias) * clip;
                if cov <= 0.0 {
                    continue;
                }
                let src = match &paint.shader {
                    Some(shader) => {
                        let local = inv.map_point(Point::new(x as f32 + 0.5, y as f32 + 0.5));
                        shader.sample(local)
                    }
                    None => color,
                };
                self.blend_at(x, y, src, cov, paint.blend);
            }
        }
    }

    /// Stroke `path` with a round-capped, round-joined pen of
    /// `paint.stroke_width` (in local units, scaled by the current matrix).
    pub fn stroke_path(&mut self, path: &Path, paint: &Paint) {
        let scale = self.state.matrix.scale_factor();
        if scale <= 0.0 || !scale.is_finite() {
            return;
        }
        let half = paint.stroke_width.max(0.0) * scale * 0.5;
        if half <= 0.0 {
            return;
        }
        let inv = match self.state.matrix.inverse() {
            Some(inv) => inv,
            None => return,
        };
        let polys = self.transformed_polylines(path);
        let mut segments: Vec<(Point, Point)> = Vec::new();
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for poly in &polys {
            if poly.is_empty() {
                continue;
            }
            for p in poly {
                min_x = min_x.min(p.x);
                min_y = min_y.min(p.y);
                max_x = max_x.max(p.x);
                max_y = max_y.max(p.y);
            }
            if poly.len() == 1 {
                segments.push((poly[0], poly[0]));
            } else {
                for i in 0..poly.len() - 1 {
                    segments.push((poly[i], poly[i + 1]));
                }
            }
        }
        if segments.is_empty() {
            return;
        }
        let (x0, y0, x1, y1) = self.pixel_bounds(
            min_x - half - 1.0,
            min_y - half - 1.0,
            max_x + half + 1.0,
            max_y + half + 1.0,
        );
        let color = paint.color;
        for y in y0..y1 {
            for x in x0..x1 {
                let idx = y * self.width + x;
                let clip = self.state.clip[idx];
                if clip <= 0.0 {
                    continue;
                }
                let cov_shape = if paint.anti_alias {
                    let mut hits = 0u32;
                    for &oy in &AA_OFFSETS {
                        for &ox in &AA_OFFSETS {
                            let p = Point::new(x as f32 + ox, y as f32 + oy);
                            if point_within_stroke(p, &segments, half) {
                                hits += 1;
                            }
                        }
                    }
                    hits as f32 / 16.0
                } else {
                    let p = Point::new(x as f32 + 0.5, y as f32 + 0.5);
                    if point_within_stroke(p, &segments, half) {
                        1.0
                    } else {
                        0.0
                    }
                };
                let cov = cov_shape * clip;
                if cov <= 0.0 {
                    continue;
                }
                let src = match &paint.shader {
                    Some(shader) => {
                        let local = inv.map_point(Point::new(x as f32 + 0.5, y as f32 + 0.5));
                        shader.sample(local)
                    }
                    None => color,
                };
                self.blend_at(x, y, src, cov, paint.blend);
            }
        }
    }

    pub fn draw_rect(&mut self, rect: Rect, paint: &Paint) {
        let mut path = Path::new();
        path.add_rect(rect);
        self.draw_path(&path, paint);
    }

    pub fn draw_round_rect(&mut self, rect: Rect, rx: f32, ry: f32, paint: &Paint) {
        let mut path = Path::new();
        path.add_round_rect(rect, rx, ry);
        self.draw_path(&path, paint);
    }

    pub fn draw_circle(&mut self, cx: f32, cy: f32, r: f32, paint: &Paint) {
        let mut path = Path::new();
        path.add_circle(cx, cy, r);
        self.draw_path(&path, paint);
    }

    pub fn draw_oval(&mut self, rect: Rect, paint: &Paint) {
        let mut path = Path::new();
        path.add_oval(rect);
        self.draw_path(&path, paint);
    }

    /// Draw a line segment. The stroke width comes from `paint.stroke_width`
    /// (or 1.0 if not positive).
    pub fn draw_line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, paint: &Paint) {
        let mut path = Path::new();
        path.move_to(x0, y0);
        path.line_to(x1, y1);
        let mut stroke_paint = paint.clone();
        if stroke_paint.stroke_width <= 0.0 {
            stroke_paint.stroke_width = 1.0;
        }
        self.stroke_path(&path, &stroke_paint);
    }

    fn blend_at(&mut self, x: usize, y: usize, src: Color, coverage: f32, mode: BlendMode) {
        let off = (y * self.width + x) * 4;
        blend_pixel(&mut self.pixels[off..off + 4], src, coverage, mode);
    }

    // -- Text --------------------------------------------------------------

    /// Advance width of `text` for a font pixel scale (1.0 = 7 px tall).
    pub fn text_width(text: &str, scale: f32) -> f32 {
        let scale = scale.max(0.0);
        if scale <= 0.0 {
            return 0.0;
        }
        let cols = text
            .split('\n')
            .map(|line| line.chars().count())
            .max()
            .unwrap_or(0);
        if cols == 0 {
            return 0.0;
        }
        cols as f32 * 6.0 * scale - scale
    }

    /// Height of a single text line for a font pixel scale.
    pub fn text_height(scale: f32) -> f32 {
        7.0 * scale.max(0.0)
    }

    /// Draw `text` with the built-in 5x7 bitmap font. `(x, y)` is the top-left
    /// corner in local coordinates; `scale` is the size of one font pixel in
    /// local units (1.0 gives a 7 px tall glyph). Glyphs are filled as vector
    /// rectangles so transforms, clipping, shaders and blending all apply.
    /// Returns the advance width of the widest line.
    pub fn draw_text(&mut self, text: &str, x: f32, y: f32, scale: f32, paint: &Paint) -> f32 {
        if scale <= 0.0 {
            return 0.0;
        }
        let mut line_y = y;
        let mut max_width = 0.0f32;
        for line in text.split('\n') {
            let mut pen_x = x;
            let mut path = Path::new();
            for ch in line.chars() {
                if ch == '\r' {
                    continue;
                }
                let glyph = glyph_for(ch);
                for col in 0..5 {
                    let bits = glyph[col];
                    if bits == 0 {
                        continue;
                    }
                    for row in 0..7 {
                        if (bits >> row) & 1 == 0 {
                            continue;
                        }
                        let px = pen_x + col as f32 * scale;
                        let py = line_y + row as f32 * scale;
                        path.add_rect(Rect::new(px, py, scale, scale));
                    }
                }
                pen_x += 6.0 * scale;
            }
            let width = if line.is_empty() {
                0.0
            } else {
                pen_x - x - scale
            };
            if width > max_width {
                max_width = width;
            }
            if !path.is_empty() {
                self.fill_path(&path, paint);
            }
            line_y += 9.0 * scale;
        }
        max_width
    }

    // -- Bitmaps -----------------------------------------------------------

    /// Blit `bitmap` into the destination rectangle `dst` (local coordinates).
    /// `opt.alpha` multiplies the source alpha, `opt.rotation` rotates the
    /// image (radians) about the center of `dst`, and `opt.blend` selects the
    /// compositing mode. Sampling is nearest-neighbour.
    pub fn draw_bitmap(&mut self, bitmap: &Bitmap, dst: Rect, opt: &BitmapPaint) {
        if bitmap.width == 0 || bitmap.height == 0 || dst.w <= 0.0 || dst.h <= 0.0 {
            return;
        }
        let inv = match self.state.matrix.inverse() {
            Some(inv) => inv,
            None => return,
        };
        let alpha = opt.alpha.clamp(0.0, 1.0);
        if alpha <= 0.0 {
            return;
        }
        // Device-space bounds of the (possibly rotated) destination rect.
        let cx = dst.x + dst.w * 0.5;
        let cy = dst.y + dst.h * 0.5;
        let corners = [
            Point::new(dst.x, dst.y),
            Point::new(dst.right(), dst.y),
            Point::new(dst.right(), dst.bottom()),
            Point::new(dst.x, dst.bottom()),
        ];
        let (sin, cos) = opt.rotation.sin_cos();
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for corner in &corners {
            let rx = cx + (corner.x - cx) * cos - (corner.y - cy) * sin;
            let ry = cy + (corner.x - cx) * sin + (corner.y - cy) * cos;
            let dev = self.state.matrix.map_point(Point::new(rx, ry));
            min_x = min_x.min(dev.x);
            min_y = min_y.min(dev.y);
            max_x = max_x.max(dev.x);
            max_y = max_y.max(dev.y);
        }
        let (x0, y0, x1, y1) = self.pixel_bounds(min_x, min_y, max_x, max_y);
        let bw = bitmap.width as f32;
        let bh = bitmap.height as f32;
        for y in y0..y1 {
            for x in x0..x1 {
                let clip = self.state.clip[y * self.width + x];
                if clip <= 0.0 {
                    continue;
                }
                let dev = Point::new(x as f32 + 0.5, y as f32 + 0.5);
                let local = inv.map_point(dev);
                // Undo rotation about the destination center.
                let dx = local.x - cx;
                let dy = local.y - cy;
                let ux = cx + dx * cos + dy * sin;
                let uy = cy - dx * sin + dy * cos;
                let u = (ux - dst.x) / dst.w;
                let v = (uy - dst.y) / dst.h;
                if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
                    continue;
                }
                let sx = ((u * bw).floor() as usize).min(bitmap.width - 1);
                let sy = ((v * bh).floor() as usize).min(bitmap.height - 1);
                let mut src = bitmap.pixel(sx, sy);
                let effective = (src.a as f32 / 255.0) * alpha;
                src.a = (effective * 255.0).round() as u8;
                if src.a == 0 {
                    continue;
                }
                self.blend_at(x, y, src, clip, opt.blend);
            }
        }
    }
}

fn point_within_stroke(p: Point, segments: &[(Point, Point)], half: f32) -> bool {
    for &(a, b) in segments {
        if dist_point_segment(p, a, b) <= half {
            return true;
        }
    }
    false
}

fn dist_point_segment(p: Point, a: Point, b: Point) -> f32 {
    let abx = b.x - a.x;
    let aby = b.y - a.y;
    let len2 = abx * abx + aby * aby;
    let t = if len2 < 1e-12 {
        0.0
    } else {
        (((p.x - a.x) * abx + (p.y - a.y) * aby) / len2).clamp(0.0, 1.0)
    };
    let proj_x = a.x + abx * t;
    let proj_y = a.y + aby * t;
    ((p.x - proj_x).powi(2) + (p.y - proj_y).powi(2)).sqrt()
}

fn is_left(e: &Edge, px: f32, py: f32) -> f32 {
    (e.x1 - e.x0) * (py - e.y0) - (px - e.x0) * (e.y1 - e.y0)
}

fn point_in_edges(edges: &[Edge], px: f32, py: f32) -> bool {
    let mut winding = 0i32;
    for e in edges {
        if e.y0 <= py {
            if e.y1 > py && is_left(e, px, py) > 0.0 {
                winding += 1;
            }
        } else if e.y1 <= py && is_left(e, px, py) < 0.0 {
            winding -= 1;
        }
    }
    winding != 0
}

fn sample_coverage(edges: &[Edge], x: usize, y: usize, anti_alias: bool) -> f32 {
    if !anti_alias {
        return if point_in_edges(edges, x as f32 + 0.5, y as f32 + 0.5) {
            1.0
        } else {
            0.0
        };
    }
    let mut hits = 0u32;
    for &oy in &AA_OFFSETS {
        for &ox in &AA_OFFSETS {
            if point_in_edges(edges, x as f32 + ox, y as f32 + oy) {
                hits += 1;
            }
        }
    }
    hits as f32 / 16.0
}

// ---------------------------------------------------------------------------
// Bitmaps
// ---------------------------------------------------------------------------

/// Straight-alpha RGBA8888 image, row-major from the top-left corner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bitmap {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

impl Bitmap {
    /// Empty (transparent) bitmap of the given dimensions.
    pub fn new(width: usize, height: usize) -> Bitmap {
        Bitmap {
            width,
            height,
            pixels: vec![0u8; width * height * 4],
        }
    }

    pub fn from_color(width: usize, height: usize, color: Color) -> Bitmap {
        let mut bitmap = Bitmap::new(width, height);
        for chunk in bitmap.pixels.chunks_exact_mut(4) {
            chunk[0] = color.r;
            chunk[1] = color.g;
            chunk[2] = color.b;
            chunk[3] = color.a;
        }
        bitmap
    }

    /// Wrap existing RGBA bytes; the length must be `width * height * 4`.
    pub fn from_rgba(width: usize, height: usize, pixels: Vec<u8>) -> Result<Bitmap, String> {
        let expected = width.saturating_mul(height).saturating_mul(4);
        if pixels.len() != expected {
            return Err(format!(
                "bitmap buffer is {} bytes, expected {} for {}x{}",
                pixels.len(),
                expected,
                width,
                height
            ));
        }
        Ok(Bitmap {
            width,
            height,
            pixels,
        })
    }

    pub fn pixel(&self, x: usize, y: usize) -> Color {
        if x >= self.width || y >= self.height {
            return Color::TRANSPARENT;
        }
        let off = (y * self.width + x) * 4;
        Color::new(
            self.pixels[off],
            self.pixels[off + 1],
            self.pixels[off + 2],
            self.pixels[off + 3],
        )
    }

    pub fn set_pixel(&mut self, x: usize, y: usize, color: Color) {
        if x >= self.width || y >= self.height {
            return;
        }
        let off = (y * self.width + x) * 4;
        self.pixels[off] = color.r;
        self.pixels[off + 1] = color.g;
        self.pixels[off + 2] = color.b;
        self.pixels[off + 3] = color.a;
    }
}

/// Options for [`Canvas::draw_bitmap`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BitmapPaint {
    pub alpha: f32,
    /// Rotation in radians about the center of the destination rectangle.
    pub rotation: f32,
    pub blend: BlendMode,
}

impl BitmapPaint {
    pub fn new() -> BitmapPaint {
        BitmapPaint {
            alpha: 1.0,
            rotation: 0.0,
            blend: BlendMode::SrcOver,
        }
    }

    pub fn with_alpha(mut self, alpha: f32) -> BitmapPaint {
        self.alpha = alpha;
        self
    }

    pub fn with_rotation(mut self, rotation: f32) -> BitmapPaint {
        self.rotation = rotation;
        self
    }

    pub fn with_blend(mut self, blend: BlendMode) -> BitmapPaint {
        self.blend = blend;
        self
    }
}

impl Default for BitmapPaint {
    fn default() -> BitmapPaint {
        BitmapPaint::new()
    }
}

// ---------------------------------------------------------------------------
// 5x7 bitmap font (one byte per column, bit 0 is the top row)
// ---------------------------------------------------------------------------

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
