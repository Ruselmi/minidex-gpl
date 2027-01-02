// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests for the pure-Rust software 2D canvas (`ui_skia`).

use minidex_runtime::ui_skia::*;
use std::f32::consts::PI;

fn close(a: u8, b: u8, tol: u8) -> bool {
    (a as i32 - b as i32).abs() <= tol as i32
}

fn assert_color(actual: Color, expected: Color, tol: u8) {
    assert!(
        close(actual.r, expected.r, tol)
            && close(actual.g, expected.g, tol)
            && close(actual.b, expected.b, tol)
            && close(actual.a, expected.a, tol),
        "expected {:?}, got {:?}",
        expected,
        actual
    );
}

#[test]
fn fill_rect_is_crisp_and_clipped_to_canvas() {
    let mut c = Canvas::new(20, 20);
    c.draw_rect(Rect::new(2.0, 3.0, 10.0, 6.0), &Paint::fill(Color::RED));
    assert_eq!(c.pixel(2, 3), Color::RED);
    assert_eq!(c.pixel(11, 8), Color::RED);
    assert_eq!(c.pixel(12, 8), Color::TRANSPARENT);
    assert_eq!(c.pixel(1, 3), Color::TRANSPARENT);
    assert_eq!(c.pixel(2, 9), Color::TRANSPARENT);
    // Partially off-canvas rect must not panic or wrap.
    let mut d = Canvas::new(20, 20);
    d.draw_rect(Rect::new(-5.0, -5.0, 10.0, 10.0), &Paint::fill(Color::BLUE));
    assert_eq!(d.pixel(0, 0), Color::BLUE);
    assert_eq!(d.pixel(4, 4), Color::BLUE);
    assert_eq!(d.pixel(5, 5), Color::TRANSPARENT);
}

#[test]
fn antialiasing_produces_fractional_coverage() {
    let mut c = Canvas::new(8, 4);
    c.draw_rect(Rect::new(2.5, 0.0, 4.0, 4.0), &Paint::fill(Color::RED));
    // Left half-covered column and right half-covered column.
    assert_color(c.pixel(2, 1), Color::new(255, 0, 0, 128), 2);
    assert_color(c.pixel(6, 1), Color::new(255, 0, 0, 128), 2);
    assert_eq!(c.pixel(3, 1), Color::RED);
    assert_eq!(c.pixel(4, 1), Color::RED);
    assert_eq!(c.pixel(5, 1), Color::RED);
    assert_eq!(c.pixel(0, 1).a, 0);
    assert_eq!(c.pixel(7, 1).a, 0);
}

#[test]
fn antialias_off_snaps_coverage_to_binary() {
    let mut c = Canvas::new(8, 4);
    let paint = Paint::fill(Color::RED).with_antialias(false);
    c.draw_rect(Rect::new(2.5, 0.0, 4.0, 4.0), &paint);
    for x in 0..8 {
        let a = c.pixel(x, 1).a;
        assert!(a == 0 || a == 255, "pixel {x} alpha {a} should be binary");
    }
    assert_eq!(c.pixel(4, 1), Color::RED);
    assert_eq!(c.pixel(0, 1).a, 0);
    assert_eq!(c.pixel(7, 1).a, 0);
}

#[test]
fn circle_and_round_rect_leave_corners_empty() {
    let mut c = Canvas::new(24, 24);
    c.draw_circle(12.0, 12.0, 8.0, &Paint::fill(Color::GREEN));
    assert_eq!(c.pixel(12, 12), Color::GREEN);
    assert_eq!(c.pixel(12, 8), Color::GREEN);
    // Bounding-box corners are outside the circle.
    assert_eq!(c.pixel(5, 5).a, 0);
    assert_eq!(c.pixel(19, 19).a, 0);
    // Antialiased boundary pixel has partial alpha.
    let edge = c.pixel(17, 17).a;
    assert!(
        edge > 0 && edge < 255,
        "expected partial edge alpha, got {edge}"
    );

    let mut d = Canvas::new(24, 24);
    d.draw_round_rect(
        Rect::new(2.0, 2.0, 20.0, 20.0),
        8.0,
        8.0,
        &Paint::fill(Color::BLUE),
    );
    assert_eq!(d.pixel(12, 12), Color::BLUE);
    assert_eq!(d.pixel(4, 12), Color::BLUE);
    assert_eq!(d.pixel(3, 3).a, 0);
    assert_eq!(d.pixel(20, 20).a, 0);
}

#[test]
fn stroke_line_and_rect() {
    let mut c = Canvas::new(24, 24);
    c.draw_line(4.0, 12.0, 20.0, 12.0, &Paint::stroke(Color::RED, 4.0));
    // 4px wide pen centered on y=12 covers pixel rows 10, 11, 12 and 13.
    assert_eq!(c.pixel(10, 10), Color::RED);
    assert_eq!(c.pixel(10, 11), Color::RED);
    assert_eq!(c.pixel(10, 12), Color::RED);
    assert_eq!(c.pixel(10, 13), Color::RED);
    assert_eq!(c.pixel(10, 9).a, 0);
    assert_eq!(c.pixel(10, 14).a, 0);
    assert_eq!(c.pixel(16, 11), Color::RED);
    // Round cap extends past x=20.
    assert!(c.pixel(21, 12).a > 0);

    let mut d = Canvas::new(20, 20);
    d.draw_rect(
        Rect::new(2.0, 2.0, 16.0, 16.0),
        &Paint::stroke(Color::BLACK, 2.0),
    );
    assert_eq!(d.pixel(10, 10).a, 0);
    assert_eq!(d.pixel(10, 2), Color::BLACK);
    assert_eq!(d.pixel(10, 17), Color::BLACK);
    assert_eq!(d.pixel(2, 10), Color::BLACK);
    assert_eq!(d.pixel(17, 10), Color::BLACK);
}

#[test]
fn path_fill_line_and_curves() {
    let mut c = Canvas::new(28, 24);
    let mut tri = Path::new();
    tri.move_to(2.0, 2.0)
        .line_to(26.0, 2.0)
        .line_to(14.0, 22.0)
        .close();
    c.fill_path(&tri, &Paint::fill(Color::RED));
    assert_eq!(c.pixel(14, 6), Color::RED);
    assert_eq!(c.pixel(1, 1).a, 0);
    assert_eq!(c.pixel(26, 21).a, 0);

    // Quadratic curve arch: from (2,2) through control (14,22) to (26,2).
    // Apex is around y=12, so (14,8) is inside the closed shape and (14,18)
    // is below the arch.
    let mut arch = Path::new();
    arch.move_to(2.0, 2.0)
        .quad_to(14.0, 22.0, 26.0, 2.0)
        .line_to(26.0, 2.0)
        .close();
    let flattened = arch.flatten(0.1);
    assert_eq!(flattened.len(), 1);
    let pts = &flattened[0];
    assert!(
        pts.len() > 8,
        "quadratic should subdivide, got {}",
        pts.len()
    );
    assert!((pts[0].x - 2.0).abs() < 1e-6 && (pts[0].y - 2.0).abs() < 1e-6);
    // The closed subpath ends back at its start, after visiting (26,2).
    assert!(pts
        .iter()
        .any(|p| (p.x - 26.0).abs() < 1e-6 && (p.y - 2.0).abs() < 1e-6));
    let last = pts[pts.len() - 1];
    assert!((last.x - 2.0).abs() < 1e-6 && (last.y - 2.0).abs() < 1e-6);
    let max_y = pts.iter().fold(0.0f32, |m, p| m.max(p.y));
    assert!((max_y - 12.0).abs() < 0.5, "quad apex y = {max_y}");

    let mut c2 = Canvas::new(28, 24);
    c2.fill_path(&arch, &Paint::fill(Color::BLUE));
    assert_eq!(c2.pixel(14, 8), Color::BLUE);
    assert_eq!(c2.pixel(14, 18).a, 0);

    // Cubic S-curve through (2,10) -> controls (8,0),(20,20) -> (26,10).
    let mut cubic = Path::new();
    cubic
        .move_to(2.0, 10.0)
        .cubic_to(8.0, 0.0, 20.0, 20.0, 26.0, 10.0);
    let flat = cubic.flatten(0.05);
    let pts = &flat[0];
    assert!(pts.len() > 8, "cubic should subdivide, got {}", pts.len());
    assert!((pts[0].x - 2.0).abs() < 1e-6);
    let last = pts[pts.len() - 1];
    assert!((last.x - 26.0).abs() < 1e-6 && (last.y - 10.0).abs() < 1e-6);
    // Midpoint of the cubic at t=0.5 is (14,10).
    assert!(pts
        .iter()
        .any(|p| (p.x - 14.0).abs() < 0.6 && (p.y - 10.0).abs() < 0.6));
}

#[test]
fn rect_clip_and_state_restore() {
    let mut c = Canvas::with_color(30, 30, Color::WHITE);
    c.save();
    c.clip_rect(Rect::new(5.0, 5.0, 10.0, 10.0));
    c.draw_rect(Rect::new(0.0, 0.0, 30.0, 30.0), &Paint::fill(Color::RED));
    assert_eq!(c.pixel(5, 5), Color::RED);
    assert_eq!(c.pixel(14, 14), Color::RED);
    assert_eq!(c.pixel(4, 5), Color::WHITE);
    assert_eq!(c.pixel(15, 14), Color::WHITE);
    c.restore();
    // Clip is restored: painting a small green rect outside the old clip lands.
    c.draw_rect(Rect::new(0.0, 0.0, 3.0, 3.0), &Paint::fill(Color::GREEN));
    assert_eq!(c.pixel(1, 1), Color::GREEN);
    assert_eq!(c.pixel(10, 10), Color::RED);
}

#[test]
fn path_clip_is_round_and_antialiased() {
    let mut c = Canvas::with_color(30, 30, Color::WHITE);
    c.save();
    c.clip_path(&{
        let mut p = Path::new();
        p.add_circle(15.0, 15.0, 8.0);
        p
    });
    c.draw_rect(Rect::new(0.0, 0.0, 30.0, 30.0), &Paint::fill(Color::BLACK));
    assert_eq!(c.pixel(15, 15), Color::BLACK);
    assert_eq!(c.pixel(15, 8), Color::BLACK);
    assert_eq!(c.pixel(4, 4), Color::WHITE);
    assert_eq!(c.pixel(25, 25), Color::WHITE);
    // Diagonal edge pixel partially clipped.
    let edge = c.pixel(20, 20);
    assert!(
        edge.r > 0 && edge.r < 255,
        "expected partial clip coverage, got {edge:?}"
    );
    c.restore();
    c.draw_rect(Rect::new(0.0, 0.0, 2.0, 2.0), &Paint::fill(Color::GREEN));
    assert_eq!(c.pixel(0, 0), Color::GREEN);
}

#[test]
fn transforms_translate_scale_rotate_and_restore() {
    let mut c = Canvas::new(40, 40);
    c.save();
    c.translate(10.0, 5.0);
    c.scale(2.0, 2.0);
    c.draw_rect(Rect::new(0.0, 0.0, 5.0, 5.0), &Paint::fill(Color::RED));
    assert_eq!(c.pixel(12, 7), Color::RED);
    assert_eq!(c.pixel(19, 14), Color::RED);
    assert_eq!(c.pixel(9, 7).a, 0);
    assert_eq!(c.pixel(20, 7).a, 0);
    assert_eq!(c.pixel(12, 15).a, 0);
    c.restore();
    assert_eq!(c.matrix(), Matrix::identity());

    // Second transform: rotation around a point.
    c.save();
    c.translate(20.0, 20.0);
    c.rotate(PI / 2.0);
    c.draw_rect(Rect::new(0.0, 0.0, 10.0, 4.0), &Paint::fill(Color::BLUE));
    // (x,y) -> (20 - y, 20 + x): device x in [16,20), y in [20,30).
    assert_eq!(c.pixel(18, 25), Color::BLUE);
    assert_eq!(c.pixel(17, 29), Color::BLUE);
    assert_eq!(c.pixel(25, 18).a, 0);
    assert_eq!(c.pixel(15, 25).a, 0);
    c.restore();
    c.draw_rect(Rect::new(0.0, 0.0, 2.0, 2.0), &Paint::fill(Color::GREEN));
    assert_eq!(c.pixel(1, 1), Color::GREEN);
}

#[test]
fn state_stack_depth_is_tracked() {
    let mut c = Canvas::new(8, 8);
    c.save();
    c.translate(4.0, 4.0);
    c.save();
    c.scale(2.0, 2.0);
    assert_eq!(c.save_count(), 2);
    assert_eq!(
        c.matrix().map_point(Point::new(1.0, 0.0)),
        Point::new(6.0, 4.0)
    );
    c.restore_to_count(1);
    assert_eq!(c.save_count(), 1);
    assert_eq!(
        c.matrix().map_point(Point::new(1.0, 0.0)),
        Point::new(5.0, 4.0)
    );
    c.restore();
    assert_eq!(c.save_count(), 0);
    assert_eq!(c.matrix(), Matrix::identity());
    // Extra restore is a no-op.
    c.restore();
    assert_eq!(c.matrix(), Matrix::identity());
}

#[test]
fn linear_and_radial_gradients() {
    let mut c = Canvas::new(16, 4);
    let shader = Shader::linear(
        Point::new(0.0, 0.0),
        Point::new(16.0, 0.0),
        vec![
            ColorStop::new(0.0, Color::BLACK),
            ColorStop::new(1.0, Color::WHITE),
        ],
    );
    c.draw_rect(
        Rect::new(0.0, 0.0, 16.0, 4.0),
        &Paint::fill(Color::BLACK).with_shader(shader),
    );
    let left = c.pixel(0, 2);
    let mid = c.pixel(8, 2);
    let right = c.pixel(15, 2);
    assert!(left.r < 16, "left gradient endpoint too bright: {left:?}");
    assert!(right.r > 240, "right gradient endpoint too dark: {right:?}");
    assert!(mid.r > left.r && mid.r < right.r);
    assert!(close(mid.r, 136, 6), "mid gradient value {}", mid.r);

    // Radial gradient centered at (8,8) with radius 8.
    let mut d = Canvas::new(16, 16);
    let radial = Shader::radial(
        Point::new(8.0, 8.0),
        8.0,
        vec![
            ColorStop::new(0.0, Color::RED),
            ColorStop::new(1.0, Color::BLUE),
        ],
    );
    d.draw_rect(
        Rect::new(0.0, 0.0, 16.0, 16.0),
        &Paint::fill(Color::RED).with_shader(radial),
    );
    let center = d.pixel(8, 8);
    let corner = d.pixel(0, 0);
    assert!(center.r > 200 && center.b < 60, "center {center:?}");
    assert!(corner.b > 200 && corner.r < 60, "corner {corner:?}");
}

#[test]
fn gradient_follows_canvas_transform() {
    let mut c = Canvas::new(20, 10);
    c.translate(10.0, 0.0);
    let shader = Shader::linear(
        Point::new(0.0, 0.0),
        Point::new(10.0, 0.0),
        vec![
            ColorStop::new(0.0, Color::BLACK),
            ColorStop::new(1.0, Color::WHITE),
        ],
    );
    c.draw_rect(
        Rect::new(0.0, 0.0, 10.0, 10.0),
        &Paint::fill(Color::BLACK).with_shader(shader),
    );
    let dark = c.pixel(10, 5);
    let bright = c.pixel(19, 5);
    assert!(dark.r < 20, "translated gradient start {dark:?}");
    assert!(bright.r > 230, "translated gradient end {bright:?}");
    assert_eq!(c.pixel(9, 5).a, 0);
}

#[test]
fn porter_duff_blending_modes() {
    // SrcOver with 50% alpha red over opaque white.
    let mut c = Canvas::with_color(4, 4, Color::WHITE);
    c.draw_rect(
        Rect::new(0.0, 0.0, 4.0, 4.0),
        &Paint::fill(Color::new(255, 0, 0, 128)),
    );
    assert_color(c.pixel(1, 1), Color::new(255, 127, 127, 255), 2);

    // Clear erases to transparent.
    let mut c = Canvas::with_color(4, 4, Color::WHITE);
    c.draw_rect(
        Rect::new(1.0, 1.0, 2.0, 2.0),
        &Paint::fill(Color::WHITE).with_blend(BlendMode::Clear),
    );
    assert_eq!(c.pixel(1, 1), Color::TRANSPARENT);
    assert_eq!(c.pixel(0, 0), Color::WHITE);

    // Src replaces pixels outright.
    let mut c = Canvas::with_color(2, 2, Color::WHITE);
    c.draw_rect(
        Rect::new(0.0, 0.0, 2.0, 2.0),
        &Paint::fill(Color::GREEN).with_blend(BlendMode::Src),
    );
    assert_eq!(c.pixel(0, 0), Color::GREEN);

    // Plus adds channels (clamped).
    let mut c = Canvas::with_color(2, 2, Color::new(100, 100, 100, 255));
    c.draw_rect(
        Rect::new(0.0, 0.0, 2.0, 2.0),
        &Paint::fill(Color::new(100, 100, 100, 255)).with_blend(BlendMode::Plus),
    );
    assert_color(c.pixel(0, 0), Color::new(200, 200, 200, 255), 1);

    // Multiply of white with mid-grey keeps the grey.
    let mut c = Canvas::with_color(2, 2, Color::WHITE);
    c.draw_rect(
        Rect::new(0.0, 0.0, 2.0, 2.0),
        &Paint::fill(Color::new(128, 64, 32, 255)).with_blend(BlendMode::Multiply),
    );
    assert_color(c.pixel(0, 0), Color::new(128, 64, 32, 255), 1);

    // DstOut removes destination where the source is opaque.
    let mut c = Canvas::with_color(4, 4, Color::WHITE);
    c.draw_rect(
        Rect::new(0.0, 0.0, 2.0, 4.0),
        &Paint::fill(Color::WHITE).with_blend(BlendMode::DstOut),
    );
    assert_eq!(c.pixel(1, 1).a, 0);
    assert_eq!(c.pixel(3, 1), Color::WHITE);
}

#[test]
fn text_uses_5x7_font_and_respects_scale() {
    assert_eq!(Canvas::text_width("AB", 1.0), 11.0);
    assert_eq!(Canvas::text_height(1.0), 7.0);
    assert_eq!(Canvas::text_width("", 1.0), 0.0);
    assert_eq!(Canvas::text_width("AB", 2.0), 22.0);

    let mut c = Canvas::with_color(40, 24, Color::WHITE);
    let drawn = c.draw_text("AB", 1.0, 1.0, 1.0, &Paint::fill(Color::BLACK));
    assert_eq!(drawn, 11.0);
    // Glyph 'A' has column mask 0x7E: row 0 empty, rows 1..6 lit.
    assert_eq!(c.pixel(1, 1), Color::WHITE);
    assert_eq!(c.pixel(1, 2), Color::BLACK);
    // Column 1 mask 0x11: rows 0 and 4 lit.
    assert_eq!(c.pixel(2, 1), Color::BLACK);
    assert_eq!(c.pixel(2, 2), Color::WHITE);
    // 'B' begins at x=1+6=7 and column 0 mask is 0x7F: fully lit.
    for row in 0..7 {
        assert_eq!(c.pixel(7, 1 + row), Color::BLACK, "row {row}");
    }
    // Space before and after stays clean.
    assert_eq!(c.pixel(0, 1), Color::WHITE);
    assert_eq!(c.pixel(13, 1), Color::WHITE);

    // Scale 2 doubles the pixel blocks and scales the reported width.
    let mut d = Canvas::with_color(40, 24, Color::WHITE);
    let drawn2 = d.draw_text("A", 1.0, 1.0, 2.0, &Paint::fill(Color::RED));
    assert_eq!(drawn2, 10.0);
    assert_eq!(d.pixel(1, 1), Color::WHITE); // top row empty in glyph 'A'
    assert_eq!(d.pixel(1, 3), Color::RED); // rows 1..2 of scaled glyph
    assert_eq!(d.pixel(2, 3), Color::RED); // second column of the 2x2 block
    assert_eq!(d.pixel(3, 3), Color::WHITE); // column 1 has no bit at row 1

    // Multi-line text draws both lines; unknown glyphs fall back without panic.
    let mut e = Canvas::with_color(40, 32, Color::WHITE);
    e.draw_text("Hi\n?", 1.0, 1.0, 1.0, &Paint::fill(Color::BLACK));
    let first_line_ink = (1..9).any(|y| (1..12).any(|x| e.pixel(x, y) != Color::WHITE));
    let second_line_ink = (11..18).any(|y| (1..8).any(|x| e.pixel(x, y) != Color::WHITE));
    assert!(first_line_ink, "first text line should contain ink");
    assert!(second_line_ink, "second text line should contain ink");
    let copy = e.to_rgba();
    assert_eq!(copy.len(), 40 * 32 * 4);
}

#[test]
fn text_respects_clip_and_transform() {
    let mut c = Canvas::with_color(40, 16, Color::WHITE);
    c.save();
    c.clip_rect(Rect::new(0.0, 0.0, 3.0, 8.0));
    c.draw_text("HHH", 1.0, 1.0, 1.0, &Paint::fill(Color::BLACK));
    c.restore();
    // Some ink inside the clip, none outside.
    assert!((1..3).any(|x| (1..8).any(|y| c.pixel(x, y) == Color::BLACK)));
    for x in 3..30 {
        for y in 0..10 {
            assert_eq!(c.pixel(x, y), Color::WHITE, "leak at ({x},{y})");
        }
    }
    // Transformed text lands where the matrix puts it.
    let mut d = Canvas::with_color(40, 40, Color::WHITE);
    d.translate(20.0, 20.0);
    d.scale(2.0, 2.0);
    d.draw_text("I", 0.0, 0.0, 1.0, &Paint::fill(Color::BLACK));
    // Glyph 'I' has center column (col 2) fully lit: local x in [2,3), y in [0,7).
    assert_eq!(d.pixel(24, 22), Color::BLACK);
    assert_eq!(d.pixel(20, 22), Color::WHITE);
}

#[test]
fn bitmap_draw_scale_alpha_and_rotation() {
    let mut bmp = Bitmap::new(2, 2);
    bmp.set_pixel(0, 0, Color::RED);
    bmp.set_pixel(1, 0, Color::GREEN);
    bmp.set_pixel(0, 1, Color::BLUE);
    bmp.set_pixel(1, 1, Color::WHITE);
    assert_eq!(bmp.pixel(1, 1), Color::WHITE);
    assert_eq!(Bitmap::from_rgba(2, 2, vec![0; 16]).unwrap().width, 2);
    assert!(Bitmap::from_rgba(2, 2, vec![0; 15]).is_err());

    // Scaled 2x into a 4x4 destination.
    let mut c = Canvas::new(10, 10);
    c.draw_bitmap(&bmp, Rect::new(0.0, 0.0, 4.0, 4.0), &BitmapPaint::new());
    assert_eq!(c.pixel(0, 0), Color::RED);
    assert_eq!(c.pixel(1, 1), Color::RED);
    assert_eq!(c.pixel(2, 0), Color::GREEN);
    assert_eq!(c.pixel(0, 2), Color::BLUE);
    assert_eq!(c.pixel(3, 3), Color::WHITE);
    assert_eq!(c.pixel(5, 5), Color::TRANSPARENT);

    // Alpha multiplies source alpha when compositing over white.
    let mut d = Canvas::with_color(6, 6, Color::WHITE);
    d.draw_bitmap(
        &Bitmap::from_color(2, 2, Color::RED),
        Rect::new(0.0, 0.0, 2.0, 2.0),
        &BitmapPaint::new().with_alpha(0.5),
    );
    assert_color(d.pixel(0, 0), Color::new(255, 127, 127, 255), 2);

    // 90-degree rotation about the center of the destination square.
    let mut e = Canvas::new(8, 8);
    e.draw_bitmap(
        &bmp,
        Rect::new(0.0, 0.0, 4.0, 4.0),
        &BitmapPaint::new().with_rotation(PI / 2.0),
    );
    // Original top-left (red) rotates to the top-right quadrant.
    assert_eq!(e.pixel(3, 0), Color::RED);
    assert_eq!(e.pixel(0, 0), Color::BLUE);
    assert_eq!(e.pixel(3, 3), Color::GREEN);
    assert_eq!(e.pixel(0, 3), Color::WHITE);

    // Bitmap drawing obeys canvas transform and clip.
    let mut f = Canvas::with_color(10, 10, Color::WHITE);
    f.save();
    f.translate(2.0, 2.0);
    f.scale(2.0, 2.0);
    f.clip_rect(Rect::new(0.0, 0.0, 1.0, 1.0));
    f.draw_bitmap(&bmp, Rect::new(0.0, 0.0, 2.0, 2.0), &BitmapPaint::new());
    f.restore();
    assert_eq!(f.pixel(2, 2), Color::RED);
    assert_eq!(f.pixel(3, 3), Color::RED);
    assert_eq!(f.pixel(4, 4), Color::WHITE);
    assert_eq!(f.pixel(0, 0), Color::WHITE);
}

#[test]
fn readback_rgba_and_png_through_surface() {
    let mut c = Canvas::new(8, 8);
    c.draw_rect(Rect::new(0.0, 0.0, 4.0, 4.0), &Paint::fill(Color::RED));
    let rgba = c.to_rgba();
    assert_eq!(rgba.len(), 8 * 8 * 4);
    assert_eq!(&rgba[0..4], &[255, 0, 0, 255]);
    assert_eq!(&rgba[(7 * 8 + 7) * 4..(7 * 8 + 7) * 4 + 4], &[0, 0, 0, 0]);
    assert_eq!(c.pixels_rgba(), rgba.as_slice());

    let surface = c.to_surface();
    assert_eq!(surface.width, 8);
    assert_eq!(surface.height, 8);
    assert_eq!(surface.pixels.len(), 8 * 8 * 3);
    // Transparent pixels composite over white in RGB readback.
    assert_eq!(&surface.pixels[0..3], &[255, 0, 0]);
    assert_eq!(
        &surface.pixels[(7 * 8 + 7) * 3..(7 * 8 + 7) * 3 + 3],
        &[255, 255, 255]
    );

    let png = c.to_png();
    assert_eq!(
        &png[0..8],
        &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]
    );
    assert!(png.windows(4).any(|w| w == b"IHDR"));
    assert!(png.windows(4).any(|w| w == b"IDAT"));
    assert!(png.windows(4).any(|w| w == b"IEND"));
}
