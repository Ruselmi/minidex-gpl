// SPDX-License-Identifier: GPL-3.0-or-later
//! Pixel tests for the host drawable renderer (`drawable_render`).

use minidex_runtime::drawable_render::*;
use minidex_runtime::image_codec::{encode_png, Image};
use minidex_runtime::ui_skia::{Bitmap, Canvas, Color, Rect};

const PURPLE: Color = Color::new(128, 0, 128, 255);
const ORANGE: Color = Color::new(255, 165, 0, 255);
const CYAN: Color = Color::new(0, 255, 255, 255);
const YELLOW: Color = Color::new(255, 255, 0, 255);
const MAGENTA: Color = Color::new(255, 0, 255, 255);
const GRAY: Color = Color::new(200, 200, 200, 255);
const DARK_GRAY: Color = Color::new(64, 64, 64, 255);

fn assert_rgba(actual: Color, expected: Color, tol: u8) {
    let ok = (actual.r as i32 - expected.r as i32).abs() <= tol as i32
        && (actual.g as i32 - expected.g as i32).abs() <= tol as i32
        && (actual.b as i32 - expected.b as i32).abs() <= tol as i32
        && (actual.a as i32 - expected.a as i32).abs() <= tol as i32;
    assert!(ok, "expected {:?}, got {:?}", expected, actual);
}

fn assert_transparent(actual: Color) {
    assert_eq!(actual.a, 0, "expected transparent pixel, got {:?}", actual);
}

fn draw_drawable(d: &Drawable, w: usize, h: usize) -> Canvas {
    let mut canvas = Canvas::new(w, h);
    d.draw(&mut canvas);
    canvas
}

// ---------------------------------------------------------------------------
// Color
// ---------------------------------------------------------------------------

#[test]
fn color_drawable_fills_bounds_and_respects_alpha() {
    let d = Drawable::color(Color::RED).with_bounds(Rect::new(2.0, 3.0, 6.0, 4.0));
    let canvas = draw_drawable(&d, 12, 10);
    assert_eq!(canvas.pixel(2, 3), Color::RED);
    assert_eq!(canvas.pixel(7, 6), Color::RED);
    assert_transparent(canvas.pixel(1, 3));
    assert_transparent(canvas.pixel(2, 2));
    assert_transparent(canvas.pixel(8, 3));
    assert_transparent(canvas.pixel(2, 7));

    let d = Drawable::color(Color::RED)
        .with_bounds(Rect::new(2.0, 3.0, 6.0, 4.0))
        .with_alpha(128);
    let canvas = draw_drawable(&d, 12, 10);
    let px = canvas.pixel(4, 4);
    assert_rgba(px, Color::new(255, 0, 0, 128), 1);

    // Empty bounds draw nothing.
    let d = Drawable::color(Color::RED).with_bounds(Rect::new(2.0, 2.0, 0.0, 4.0));
    let canvas = draw_drawable(&d, 8, 8);
    for y in 0..8 {
        for x in 0..8 {
            assert_transparent(canvas.pixel(x, y));
        }
    }
}

// ---------------------------------------------------------------------------
// Shape / GradientDrawable
// ---------------------------------------------------------------------------

#[test]
fn shape_rectangle_solid_corners_and_stroke() {
    let full = Rect::new(0.0, 0.0, 20.0, 20.0);
    let d = Drawable::shape(ShapeDrawable::rectangle().with_solid(Color::RED)).with_bounds(full);
    let canvas = draw_drawable(&d, 20, 20);
    assert_eq!(canvas.pixel(0, 0), Color::RED);
    assert_eq!(canvas.pixel(10, 10), Color::RED);
    assert_eq!(canvas.pixel(19, 19), Color::RED);

    let d = Drawable::shape(
        ShapeDrawable::rectangle()
            .with_solid(Color::RED)
            .with_corners(6.0),
    )
    .with_bounds(full);
    let canvas = draw_drawable(&d, 20, 20);
    // Antialiased corner fringe: mostly empty, not full coverage.
    assert!(canvas.pixel(0, 0).a < 64, "corner AA {:?}", canvas.pixel(0, 0));
    assert!(canvas.pixel(1, 1).a < 64, "corner AA {:?}", canvas.pixel(1, 1));
    assert_eq!(canvas.pixel(2, 2), Color::RED);
    assert_eq!(canvas.pixel(10, 10), Color::RED);

    // Per-corner radii: top-left rounded, others square.
    let radii = CornerRadii {
        top_left: 8.0,
        top_right: 0.0,
        bottom_right: 0.0,
        bottom_left: 0.0,
    };
    let d = Drawable::shape(
        ShapeDrawable::rectangle()
            .with_solid(Color::BLUE)
            .with_corner_radii(radii),
    )
    .with_bounds(full);
    let canvas = draw_drawable(&d, 20, 20);
    assert!(canvas.pixel(0, 0).a < 64, "corner AA {:?}", canvas.pixel(0, 0));
    assert_eq!(canvas.pixel(19, 0), Color::BLUE);
    assert_eq!(canvas.pixel(0, 19), Color::BLUE);
    assert_eq!(canvas.pixel(10, 10), Color::BLUE);

    // Solid fill with a red stroke: border is red, interior is blue.
    let d = Drawable::shape(
        ShapeDrawable::rectangle()
            .with_solid(Color::BLUE)
            .with_stroke(4.0, Color::RED),
    )
    .with_bounds(Rect::new(5.0, 5.0, 20.0, 20.0));
    let canvas = draw_drawable(&d, 32, 32);
    assert_eq!(canvas.pixel(5, 5), Color::RED);
    assert_eq!(canvas.pixel(24, 24), Color::RED);
    assert_eq!(canvas.pixel(15, 15), Color::BLUE);
    assert_transparent(canvas.pixel(1, 10));

    // Stroke-only rectangle (no solid): interior stays empty.
    let d = Drawable::shape(
        ShapeDrawable::rectangle()
            .with_stroke(4.0, Color::GREEN),
    )
    .with_bounds(Rect::new(5.0, 5.0, 20.0, 20.0));
    let canvas = draw_drawable(&d, 32, 32);
    assert_eq!(canvas.pixel(5, 5), Color::GREEN);
    assert_transparent(canvas.pixel(15, 15));
}

#[test]
fn shape_oval_line_and_ring() {
    let d = Drawable::shape(ShapeDrawable::oval().with_solid(Color::GREEN))
        .with_bounds(Rect::new(0.0, 0.0, 24.0, 24.0));
    let canvas = draw_drawable(&d, 24, 24);
    assert_transparent(canvas.pixel(0, 0));
    assert_transparent(canvas.pixel(23, 23));
    assert_eq!(canvas.pixel(12, 12), Color::GREEN);
    assert_eq!(canvas.pixel(12, 2), Color::GREEN);

    let d = Drawable::shape(
        ShapeDrawable::line()
            .with_solid(Color::RED)
            .with_stroke(4.0, Color::RED),
    )
    .with_bounds(Rect::new(4.0, 10.0, 20.0, 4.0));
    let canvas = draw_drawable(&d, 32, 24);
    assert_eq!(canvas.pixel(10, 12), Color::RED);
    assert_eq!(canvas.pixel(4, 12), Color::RED);
    assert_eq!(canvas.pixel(23, 12), Color::RED);
    assert_transparent(canvas.pixel(10, 4));
    assert_transparent(canvas.pixel(10, 20));

    let d = Drawable::shape(ShapeDrawable::ring(4.0, 4.0).with_solid(Color::BLUE))
        .with_bounds(Rect::new(0.0, 0.0, 24.0, 24.0));
    let canvas = draw_drawable(&d, 24, 24);
    assert_transparent(canvas.pixel(12, 12));
    assert_transparent(canvas.pixel(0, 0));
    assert_eq!(canvas.pixel(12, 5), Color::BLUE);
    assert_eq!(canvas.pixel(5, 12), Color::BLUE);
    assert_eq!(canvas.pixel(18, 12), Color::BLUE);
    assert_eq!(canvas.pixel(12, 18), Color::BLUE);
}

#[test]
fn shape_dashed_stroke_has_gaps() {
    let d = Drawable::shape(
        ShapeDrawable::rectangle()
            .with_stroke(2.0, Color::BLUE)
            .with_dash(6.0, 6.0),
    )
    .with_bounds(Rect::new(0.0, 0.0, 40.0, 20.0));
    let canvas = draw_drawable(&d, 40, 20);
    // Top edge: dashes are [0,6), [12,18), ... with gaps between.
    assert_eq!(canvas.pixel(1, 0), Color::BLUE);
    assert_transparent(canvas.pixel(9, 0));
    assert_eq!(canvas.pixel(13, 0), Color::BLUE);
    assert_transparent(canvas.pixel(21, 0));
    // Stroke-only shape: the interior is empty.
    assert_transparent(canvas.pixel(20, 10));
}

#[test]
fn shape_linear_and_radial_gradients() {
    let linear = Gradient::linear(0.0, Color::RED, Color::BLUE);
    let d = Drawable::shape(ShapeDrawable::rectangle().with_gradient(linear))
        .with_bounds(Rect::new(0.0, 0.0, 20.0, 10.0));
    let canvas = draw_drawable(&d, 20, 10);
    let left = canvas.pixel(1, 5);
    assert!(left.r > 200 && left.b < 60, "left {:?}", left);
    let right = canvas.pixel(18, 5);
    assert!(right.b > 200 && right.r < 60, "right {:?}", right);
    let mid = canvas.pixel(10, 5);
    assert!(
        (90..=165).contains(&mid.r) && (90..=165).contains(&mid.b),
        "mid {:?}",
        mid
    );

    // Angle 90 runs bottom (start) to top (end).
    let vertical = Gradient::linear(90.0, Color::RED, Color::BLUE);
    let d = Drawable::shape(ShapeDrawable::rectangle().with_gradient(vertical))
        .with_bounds(Rect::new(0.0, 0.0, 20.0, 20.0));
    let canvas = draw_drawable(&d, 20, 20);
    let top = canvas.pixel(10, 1);
    let bottom = canvas.pixel(10, 18);
    assert!(top.b > 200 && top.r < 60, "top {:?}", top);
    assert!(bottom.r > 200 && bottom.b < 60, "bottom {:?}", bottom);

    // Three-stop gradient puts the center color at the midpoint.
    let three = Gradient::linear(0.0, Color::RED, Color::BLUE).with_center_color(Color::GREEN);
    let d = Drawable::shape(ShapeDrawable::rectangle().with_gradient(three))
        .with_bounds(Rect::new(0.0, 0.0, 20.0, 10.0));
    let canvas = draw_drawable(&d, 20, 10);
    let mid = canvas.pixel(10, 5);
    assert!(mid.g > 90 && mid.r < 40, "mid {:?}", mid);

    let radial = Gradient::radial(10.0, Color::RED, Color::BLUE);
    let d = Drawable::shape(ShapeDrawable::oval().with_gradient(radial))
        .with_bounds(Rect::new(0.0, 0.0, 20.0, 20.0));
    let canvas = draw_drawable(&d, 20, 20);
    let center = canvas.pixel(10, 10);
    assert!(center.r > 200 && center.b < 60, "center {:?}", center);
    let edge = canvas.pixel(19, 10);
    assert!(edge.b > 200 && edge.r < 60, "edge {:?}", edge);

    // Sweep is not supported by ui_skia: falls back to a horizontal ramp.
    let sweep = Gradient::sweep(Color::RED, Color::BLUE);
    let d = Drawable::shape(ShapeDrawable::rectangle().with_gradient(sweep))
        .with_bounds(Rect::new(0.0, 0.0, 20.0, 10.0));
    let canvas = draw_drawable(&d, 20, 10);
    assert!(canvas.pixel(1, 5).r > 180);
    assert!(canvas.pixel(18, 5).b > 180);
}

#[test]
fn shape_gradient_respects_alpha() {
    let linear = Gradient::linear(0.0, Color::RED, Color::BLUE);
    let d = Drawable::shape(ShapeDrawable::rectangle().with_gradient(linear))
        .with_bounds(Rect::new(0.0, 0.0, 20.0, 10.0))
        .with_alpha(128);
    let canvas = draw_drawable(&d, 20, 10);
    let px = canvas.pixel(10, 5);
    assert_eq!(px.a, 128);
}

// ---------------------------------------------------------------------------
// Layer, StateList, Ripple
// ---------------------------------------------------------------------------

#[test]
fn layer_drawable_paints_in_order_with_insets() {
    let layer = LayerDrawable::new(vec![
        Layer::new(Drawable::color(Color::RED)),
        Layer::new(Drawable::color(Color::BLUE)).with_insets(4.0, 4.0, 4.0, 4.0),
    ]);
    let d = Drawable::layer(layer).with_bounds(Rect::new(0.0, 0.0, 20.0, 20.0));
    let canvas = draw_drawable(&d, 20, 20);
    assert_eq!(canvas.pixel(2, 10), Color::RED);
    assert_eq!(canvas.pixel(10, 2), Color::RED);
    assert_eq!(canvas.pixel(10, 10), Color::BLUE);
    assert_eq!(canvas.pixel(4, 4), Color::BLUE);
    assert_eq!(canvas.pixel(15, 15), Color::BLUE);
    assert_eq!(canvas.pixel(16, 10), Color::RED);
}

#[test]
fn state_list_selects_pressed_focused_checked_selected_disabled() {
    let list = StateListDrawable::new(vec![
        StateItem::new(StateSpec::new().pressed(true), Drawable::color(Color::RED)),
        StateItem::new(StateSpec::new().focused(true), Drawable::color(Color::GREEN)),
        StateItem::new(StateSpec::new().checked(true), Drawable::color(Color::BLUE)),
        StateItem::new(StateSpec::new().selected(true), Drawable::color(YELLOW)),
        StateItem::new(StateSpec::new().enabled(false), Drawable::color(DARK_GRAY)),
        StateItem::new(StateSpec::new(), Drawable::color(GRAY)),
    ]);
    let bounds = Rect::new(0.0, 0.0, 8.0, 8.0);

    let cases: Vec<(DrawableState, Color)> = vec![
        (DrawableState::new().with_pressed(true), Color::RED),
        (DrawableState::new().with_focused(true), Color::GREEN),
        (DrawableState::new().with_checked(true), Color::BLUE),
        (DrawableState::new().with_selected(true), YELLOW),
        (DrawableState::new().with_enabled(false), DARK_GRAY),
        (DrawableState::new(), GRAY),
        // First matching item wins.
        (
            DrawableState::new().with_pressed(true).with_focused(true),
            Color::RED,
        ),
        (
            DrawableState::new().with_checked(true).with_selected(true),
            Color::BLUE,
        ),
        // A pressed spec without an enabled constraint matches disabled+
        // pressed, and its earlier position wins over the disabled item.
        (DrawableState::new().with_enabled(false).with_pressed(true), Color::RED),
    ];
    for (state, expected) in cases {
        let d = Drawable::state_list(list.items.clone())
            .with_bounds(bounds)
            .with_state(state);
        let canvas = draw_drawable(&d, 8, 8);
        assert_eq!(canvas.pixel(4, 4), expected, "state {:?}", state);
    }
}

#[test]
fn state_list_falls_back_to_wildcard_and_propagates_through_containers() {
    // No wildcard and no match: nothing is drawn.
    let list = StateListDrawable::new(vec![StateItem::new(
        StateSpec::new().pressed(true),
        Drawable::color(Color::RED),
    )]);
    let d = Drawable::state_list(list.items).with_bounds(Rect::new(0.0, 0.0, 8.0, 8.0));
    let canvas = draw_drawable(&d, 8, 8);
    assert_transparent(canvas.pixel(4, 4));

    // State propagates from a Layer root into a nested state list.
    let inner = StateListDrawable::new(vec![
        StateItem::new(StateSpec::new().pressed(true), Drawable::color(Color::RED)),
        StateItem::new(StateSpec::new(), Drawable::color(Color::WHITE)),
    ]);
    let root = Drawable::layer(LayerDrawable::new(vec![Layer::new(
        Drawable::state_list(inner.items),
    )]))
    .with_bounds(Rect::new(0.0, 0.0, 8.0, 8.0));

    let idle = draw_drawable(&root, 8, 8);
    assert_eq!(idle.pixel(4, 4), Color::WHITE);

    let mut pressed = root.clone();
    pressed.set_state(DrawableState::new().with_pressed(true));
    let canvas = draw_drawable(&pressed, 8, 8);
    assert_eq!(canvas.pixel(4, 4), Color::RED);

    // Alpha propagates down through the layer too.
    let mut faded = pressed.clone();
    faded.set_alpha(128);
    let canvas = draw_drawable(&faded, 8, 8);
    assert_rgba(canvas.pixel(4, 4), Color::new(255, 0, 0, 128), 1);
}

#[test]
fn ripple_fallback_draws_content_and_overlays_when_pressed() {
    let ripple = RippleDrawable::new(Color::new(0, 0, 255, 128))
        .with_content(Drawable::color(Color::WHITE));
    let bounds = Rect::new(0.0, 0.0, 10.0, 10.0);

    let idle = Drawable::ripple(ripple.clone()).with_bounds(bounds);
    let canvas = draw_drawable(&idle, 10, 10);
    assert_eq!(canvas.pixel(5, 5), Color::WHITE);

    let pressed = Drawable::ripple(ripple.clone())
        .with_bounds(bounds)
        .with_state(DrawableState::new().with_pressed(true));
    let canvas = draw_drawable(&pressed, 10, 10);
    // Blue @ ~50% over white: (127, 127, 255).
    assert_rgba(canvas.pixel(5, 5), Color::new(127, 127, 255, 255), 3);

    let disabled = Drawable::ripple(ripple.clone())
        .with_bounds(bounds)
        .with_state(DrawableState::new().with_pressed(true).with_enabled(false));
    let canvas = draw_drawable(&disabled, 10, 10);
    assert_eq!(canvas.pixel(5, 5), Color::WHITE);

    // Ripple state also reaches the content state list.
    let inner = StateListDrawable::new(vec![
        StateItem::new(StateSpec::new().pressed(true), Drawable::color(Color::RED)),
        StateItem::new(StateSpec::new(), Drawable::color(Color::WHITE)),
    ]);
    let with_selector = RippleDrawable::new(Color::new(0, 0, 255, 128))
        .with_content(Drawable::state_list(inner.items));
    let pressed = Drawable::ripple(with_selector)
        .with_bounds(bounds)
        .with_state(DrawableState::new().with_pressed(true));
    let canvas = draw_drawable(&pressed, 10, 10);
    // Blue @ ~50% over red content: (127, 0, 128).
    assert_rgba(canvas.pixel(5, 5), Color::new(127, 0, 128, 255), 3);
}

// ---------------------------------------------------------------------------
// Inset, Scale, Clip
// ---------------------------------------------------------------------------

#[test]
fn inset_drawable_offsets_child_bounds() {
    let d = Drawable::inset(InsetDrawable::new(
        Drawable::color(Color::RED),
        4.0,
        5.0,
        4.0,
        5.0,
    ))
    .with_bounds(Rect::new(0.0, 0.0, 20.0, 20.0));
    let canvas = draw_drawable(&d, 20, 20);
    assert_transparent(canvas.pixel(2, 2));
    assert_transparent(canvas.pixel(3, 5));
    assert_eq!(canvas.pixel(4, 5), Color::RED);
    assert_eq!(canvas.pixel(15, 14), Color::RED);
    assert_transparent(canvas.pixel(16, 14));
    assert_transparent(canvas.pixel(10, 15));

    // Intrinsic size adds the insets on both axes.
    let child = Drawable::shape(
        ShapeDrawable::rectangle()
            .with_solid(Color::RED)
            .with_intrinsic_size(10, 8),
    );
    let d = Drawable::inset(InsetDrawable::new(child, 4.0, 5.0, 4.0, 5.0));
    assert_eq!(d.intrinsic_width(), 18);
    assert_eq!(d.intrinsic_height(), 18);
}

#[test]
fn scale_drawable_scales_with_level_and_gravity() {
    let base = Drawable::scale(ScaleDrawable::new(Drawable::color(Color::RED)))
        .with_bounds(Rect::new(0.0, 0.0, 20.0, 20.0));

    let zero = base.clone().with_level(0);
    let canvas = draw_drawable(&zero, 20, 20);
    assert_transparent(canvas.pixel(10, 10));

    let half = base.clone().with_level(5000);
    let canvas = draw_drawable(&half, 20, 20);
    // 10x10 centered => (5,5)..(15,15).
    assert_transparent(canvas.pixel(4, 4));
    assert_eq!(canvas.pixel(5, 5), Color::RED);
    assert_eq!(canvas.pixel(14, 14), Color::RED);
    assert_transparent(canvas.pixel(15, 15));

    let full = base.clone().with_level(10_000);
    let canvas = draw_drawable(&full, 20, 20);
    assert_eq!(canvas.pixel(0, 0), Color::RED);
    assert_eq!(canvas.pixel(19, 19), Color::RED);

    // scaleWidth/scaleHeight fractions at level 10000, top-left anchored.
    let d = Drawable::scale(
        ScaleDrawable::new(Drawable::color(Color::BLUE))
            .with_scale(0.5, 0.5)
            .with_gravity(Gravity::TopLeft),
    )
    .with_bounds(Rect::new(0.0, 0.0, 20.0, 20.0))
    .with_level(10_000);
    let canvas = draw_drawable(&d, 20, 20);
    assert_eq!(canvas.pixel(0, 0), Color::BLUE);
    assert_eq!(canvas.pixel(9, 9), Color::BLUE);
    assert_transparent(canvas.pixel(10, 10));
    assert_transparent(canvas.pixel(15, 15));
}

#[test]
fn clip_drawable_clips_by_level_orientation_and_gravity() {
    let bounds = Rect::new(0.0, 0.0, 20.0, 10.0);
    let base = Drawable::clip(ClipDrawable::new(
        Drawable::color(Color::GREEN),
        ClipOrientation::Horizontal,
    ))
    .with_bounds(bounds);

    let zero = base.clone().with_level(0);
    let canvas = draw_drawable(&zero, 20, 10);
    assert_transparent(canvas.pixel(5, 5));

    // Left-anchored half clip: x in [0, 10).
    let half = base.clone().with_level(5000);
    let canvas = draw_drawable(&half, 20, 10);
    assert_eq!(canvas.pixel(0, 5), Color::GREEN);
    assert_eq!(canvas.pixel(9, 5), Color::GREEN);
    assert_transparent(canvas.pixel(10, 5));
    assert_transparent(canvas.pixel(19, 5));

    // Right-anchored quarter clip: x in [15, 20).
    let right = Drawable::clip(
        ClipDrawable::new(Drawable::color(Color::GREEN), ClipOrientation::Horizontal)
            .with_gravity(Gravity::Right),
    )
    .with_bounds(bounds)
    .with_level(2500);
    let canvas = draw_drawable(&right, 20, 10);
    assert_transparent(canvas.pixel(14, 5));
    assert_eq!(canvas.pixel(15, 5), Color::GREEN);
    assert_eq!(canvas.pixel(19, 5), Color::GREEN);

    // Vertical clip, top-anchored half: y in [0, 5).
    let vertical = Drawable::clip(ClipDrawable::new(
        Drawable::color(Color::BLUE),
        ClipOrientation::Vertical,
    ))
    .with_bounds(bounds)
    .with_level(5000);
    let canvas = draw_drawable(&vertical, 20, 10);
    assert_eq!(canvas.pixel(10, 0), Color::BLUE);
    assert_eq!(canvas.pixel(10, 4), Color::BLUE);
    assert_transparent(canvas.pixel(10, 5));
    assert_transparent(canvas.pixel(10, 9));

    // State reaches the clipped child.
    let inner = StateListDrawable::new(vec![
        StateItem::new(StateSpec::new().pressed(true), Drawable::color(Color::RED)),
        StateItem::new(StateSpec::new(), Drawable::color(Color::WHITE)),
    ]);
    let d = Drawable::clip(ClipDrawable::new(
        Drawable::state_list(inner.items),
        ClipOrientation::Horizontal,
    ))
    .with_bounds(bounds)
    .with_level(10_000)
    .with_state(DrawableState::new().with_pressed(true));
    let canvas = draw_drawable(&d, 20, 10);
    assert_eq!(canvas.pixel(10, 5), Color::RED);
}

// ---------------------------------------------------------------------------
// Bitmap + Image codec
// ---------------------------------------------------------------------------

fn png_2x2() -> Vec<u8> {
    let pixels = vec![
        255, 0, 0, 255, // top-left red
        0, 255, 0, 255, // top-right green
        0, 0, 255, 255, // bottom-left blue
        255, 255, 255, 255, // bottom-right white
    ];
    let image = Image::from_rgba(2, 2, pixels).expect("2x2 image");
    encode_png(&image).expect("encode 2x2 png")
}

#[test]
fn bitmap_drawable_decodes_png_and_blits_with_gravity() {
    let bytes = png_2x2();
    let bd = BitmapDrawable::from_bytes(&bytes).expect("decode png");
    assert_eq!(bd.bitmap.width, 2);
    assert_eq!(bd.bitmap.height, 2);

    let d = Drawable::bitmap(bd.clone()).with_bounds(Rect::new(0.0, 0.0, 20.0, 20.0));
    assert_eq!(d.intrinsic_width(), 2);
    assert_eq!(d.intrinsic_height(), 2);
    let canvas = draw_drawable(&d, 20, 20);
    assert_eq!(canvas.pixel(0, 0), Color::RED);
    assert_eq!(canvas.pixel(19, 0), Color::GREEN);
    assert_eq!(canvas.pixel(0, 19), Color::BLUE);
    assert_eq!(canvas.pixel(19, 19), Color::WHITE);

    // Center gravity keeps intrinsic size: 2x2 centered in 10x10 => (4,4).
    let centered = Drawable::bitmap(bd.clone().with_gravity(Gravity::Center))
        .with_bounds(Rect::new(0.0, 0.0, 10.0, 10.0));
    let canvas = draw_drawable(&centered, 10, 10);
    assert_transparent(canvas.pixel(1, 1));
    assert_eq!(canvas.pixel(4, 4), Color::RED);
    assert_eq!(canvas.pixel(5, 4), Color::GREEN);
    assert_eq!(canvas.pixel(4, 5), Color::BLUE);
    assert_eq!(canvas.pixel(5, 5), Color::WHITE);
    assert_transparent(canvas.pixel(8, 8));

    // FitCenter: 2x2 into 20x10 => 10x10 at (5, 0).
    let fit = Drawable::bitmap(bd.clone().with_gravity(Gravity::FitCenter))
        .with_bounds(Rect::new(0.0, 0.0, 20.0, 10.0));
    let canvas = draw_drawable(&fit, 20, 10);
    assert_transparent(canvas.pixel(4, 0));
    assert_eq!(canvas.pixel(5, 0), Color::RED);
    assert_eq!(canvas.pixel(14, 0), Color::GREEN);
    assert_eq!(canvas.pixel(5, 9), Color::BLUE);
    assert_transparent(canvas.pixel(15, 0));

    // Alpha multiplies the blitted pixels.
    let faded = Drawable::bitmap(bd.clone())
        .with_bounds(Rect::new(0.0, 0.0, 4.0, 4.0))
        .with_alpha(128);
    let canvas = draw_drawable(&faded, 4, 4);
    let px = canvas.pixel(0, 0);
    assert_rgba(px, Color::new(255, 0, 0, 128), 1);

    assert!(BitmapDrawable::from_bytes(b"not an image").is_err());
}

// ---------------------------------------------------------------------------
// Nine-patch
// ---------------------------------------------------------------------------

fn marked_nine_patch_bitmap() -> Bitmap {
    let mut b = Bitmap::new(5, 5);
    // 3x3 content at (1..4, 1..4).
    b.set_pixel(1, 1, Color::RED);
    b.set_pixel(2, 1, PURPLE);
    b.set_pixel(3, 1, Color::GREEN);
    b.set_pixel(1, 2, ORANGE);
    b.set_pixel(2, 2, Color::WHITE);
    b.set_pixel(3, 2, MAGENTA);
    b.set_pixel(1, 3, Color::BLUE);
    b.set_pixel(2, 3, CYAN);
    b.set_pixel(3, 3, YELLOW);
    // Marker border.
    b.set_pixel(2, 0, Color::BLACK); // stretch column
    b.set_pixel(0, 2, Color::BLACK); // stretch row
    b.set_pixel(2, 4, Color::BLACK); // horizontal padding
    b.set_pixel(4, 2, Color::BLACK); // vertical padding
    b
}

#[test]
fn nine_patch_parses_markers_and_stretches_into_bounds() {
    let np = NinePatchDrawable::from_bitmap(marked_nine_patch_bitmap()).expect("parse markers");
    assert_eq!(np.stretch_x, (2, 3));
    assert_eq!(np.stretch_y, (2, 3));
    assert_eq!(np.padding, (1.0, 1.0, 1.0, 1.0));
    assert_eq!(np.content_size(), (3, 3));

    let d = Drawable::nine_patch(np).with_bounds(Rect::new(0.0, 0.0, 10.0, 10.0));
    assert_eq!(d.intrinsic_width(), 3);
    assert_eq!(d.intrinsic_height(), 3);
    let canvas = draw_drawable(&d, 10, 10);

    // Corners stay fixed, edges and center stretch.
    assert_eq!(canvas.pixel(0, 0), Color::RED);
    assert_eq!(canvas.pixel(9, 0), Color::GREEN);
    assert_eq!(canvas.pixel(0, 9), Color::BLUE);
    assert_eq!(canvas.pixel(9, 9), YELLOW);
    assert_eq!(canvas.pixel(5, 0), PURPLE);
    assert_eq!(canvas.pixel(1, 0), PURPLE);
    assert_eq!(canvas.pixel(0, 5), ORANGE);
    assert_eq!(canvas.pixel(9, 5), MAGENTA);
    assert_eq!(canvas.pixel(5, 9), CYAN);
    assert_eq!(canvas.pixel(5, 5), Color::WHITE);
    // Marker pixels never leak into the render.
    assert_eq!(canvas.pixel(1, 1), Color::WHITE);
}

#[test]
fn nine_patch_roundtrips_through_png_and_supports_manual_regions() {
    let bitmap = marked_nine_patch_bitmap();
    let image = Image::from_rgba(5, 5, bitmap.pixels.clone()).expect("image");
    let png = encode_png(&image).expect("encode png");
    let np = NinePatchDrawable::from_bytes(&png).expect("parse nine-patch png");
    assert_eq!(np.stretch_x, (2, 3));
    assert_eq!(np.stretch_y, (2, 3));
    assert_eq!(np.padding, (1.0, 1.0, 1.0, 1.0));

    let d = Drawable::nine_patch(np).with_bounds(Rect::new(0.0, 0.0, 6.0, 6.0));
    let canvas = draw_drawable(&d, 6, 6);
    assert_eq!(canvas.pixel(0, 0), Color::RED);
    assert_eq!(canvas.pixel(5, 5), YELLOW);
    assert_eq!(canvas.pixel(3, 3), Color::WHITE);
    assert_eq!(canvas.pixel(3, 0), PURPLE);

    // Manual (marker-free) nine-patch: source 3x3 with stretch center.
    let mut src = Bitmap::new(3, 3);
    src.set_pixel(0, 0, Color::RED);
    src.set_pixel(1, 0, Color::WHITE);
    src.set_pixel(2, 0, Color::GREEN);
    src.set_pixel(0, 1, Color::WHITE);
    src.set_pixel(1, 1, Color::WHITE);
    src.set_pixel(2, 1, Color::WHITE);
    src.set_pixel(0, 2, Color::BLUE);
    src.set_pixel(1, 2, Color::WHITE);
    src.set_pixel(2, 2, YELLOW);
    let manual = NinePatchDrawable::new(src, (1, 2), (1, 2)).with_padding(2.0, 3.0, 4.0, 5.0);
    assert_eq!(manual.padding, (2.0, 3.0, 4.0, 5.0));
    let d = Drawable::nine_patch(manual).with_bounds(Rect::new(0.0, 0.0, 7.0, 7.0));
    let canvas = draw_drawable(&d, 7, 7);
    assert_eq!(canvas.pixel(0, 0), Color::RED);
    assert_eq!(canvas.pixel(6, 0), Color::GREEN);
    assert_eq!(canvas.pixel(0, 6), Color::BLUE);
    assert_eq!(canvas.pixel(6, 6), YELLOW);
    assert_eq!(canvas.pixel(3, 3), Color::WHITE);

    assert!(NinePatchDrawable::from_bitmap(Bitmap::new(2, 2)).is_err());
}

// ---------------------------------------------------------------------------
// Intrinsic size and state/level propagation
// ---------------------------------------------------------------------------

#[test]
fn intrinsic_sizes_follow_kind_selection_and_level() {
    assert_eq!(Drawable::color(Color::RED).intrinsic_width(), -1);
    assert_eq!(Drawable::color(Color::RED).intrinsic_height(), -1);

    let small = Drawable::shape(
        ShapeDrawable::rectangle()
            .with_solid(GRAY)
            .with_intrinsic_size(10, 8),
    );
    let big = Drawable::shape(
        ShapeDrawable::rectangle()
            .with_solid(Color::RED)
            .with_intrinsic_size(20, 14),
    );
    let list = Drawable::state_list(vec![
        StateItem::new(StateSpec::new().pressed(true), big),
        StateItem::new(StateSpec::new(), small.clone()),
    ]);
    assert_eq!(list.intrinsic_width(), 10);
    assert_eq!(list.intrinsic_height(), 8);

    let mut pressed = list.clone();
    pressed.set_state(DrawableState::new().with_pressed(true));
    assert_eq!(pressed.intrinsic_width(), 20);
    assert_eq!(pressed.intrinsic_height(), 14);

    // Compound drawables select/delegate intrinsics.
    let inset = Drawable::inset(InsetDrawable::uniform(list.clone(), 3.0));
    assert_eq!(inset.intrinsic_width(), 16);
    assert_eq!(inset.intrinsic_height(), 14);

    let clip = Drawable::clip(ClipDrawable::new(list.clone(), ClipOrientation::Horizontal));
    assert_eq!(clip.intrinsic_width(), 10);
    let scale = Drawable::scale(ScaleDrawable::new(list.clone()));
    assert_eq!(scale.intrinsic_height(), 8);

    let bitmap = Drawable::bitmap(BitmapDrawable::from_bytes(&png_2x2()).expect("png"));
    let layer = Drawable::layer(LayerDrawable::new(vec![
        Layer::new(Drawable::color(Color::BLUE)),
        Layer::new(list.clone()),
        Layer::new(bitmap.clone()),
    ]));
    assert_eq!(layer.intrinsic_width(), 10);
    assert_eq!(layer.intrinsic_height(), 8);

    let with_inset_layer = Drawable::layer(LayerDrawable::new(vec![
        Layer::new(bitmap.clone()).with_insets(5.0, 7.0, 5.0, 7.0),
    ]));
    assert_eq!(with_inset_layer.intrinsic_width(), 12);
    assert_eq!(with_inset_layer.intrinsic_height(), 16);
    assert_eq!(bitmap.intrinsic_width(), 2);
}

#[test]
fn level_propagates_through_containers_to_clip_child() {
    let inner = Drawable::clip(ClipDrawable::new(
        Drawable::color(Color::GREEN),
        ClipOrientation::Horizontal,
    ));
    let root = Drawable::layer(LayerDrawable::new(vec![Layer::new(inner)]))
        .with_bounds(Rect::new(0.0, 0.0, 20.0, 10.0));

    let mut d = root.clone();
    d.set_level(2500);
    let canvas = draw_drawable(&d, 20, 10);
    // 25% of 20 px = 5 px clipped from the left.
    assert_eq!(canvas.pixel(4, 5), Color::GREEN);
    assert_transparent(canvas.pixel(5, 5));

    let mut full = root.clone();
    full.set_level(10_000);
    let canvas = draw_drawable(&full, 20, 10);
    assert_eq!(canvas.pixel(19, 5), Color::GREEN);
    assert_eq!(full.level(), 10_000);
}
