// SPDX-License-Identifier: GPL-3.0-or-later
//! Host-side rendering of Android drawable resources into a [`Canvas`].
//!
//! This module models the common framework drawables (`ColorDrawable`,
//! `ShapeDrawable`/`GradientDrawable`, `LayerDrawable`, `StateListDrawable`,
//! `RippleDrawable`, `InsetDrawable`, `ScaleDrawable`, `ClipDrawable`,
//! `BitmapDrawable` and basic nine-patch stretch) as plain host data, and
//! paints them with the pure-Rust `ui_skia` canvas. It does not touch the VM
//! or parse XML: callers build a [`Drawable`] tree, set bounds/state/level and
//! call [`Drawable::draw`].
//!
//! Semantics follow Android where it is cheap to do so:
//! * `set_bounds` sets the drawable's pixel rectangle (empty bounds draw
//!   nothing); compound drawables compute child bounds at draw time.
//! * `set_state` propagates a [`DrawableState`] through every child so nested
//!   state lists and ripple content react to the same pressed/focused/checked/
//!   selected/disabled flags.
//! * `set_level` propagates the 0..=10000 level used by `ScaleDrawable` and
//!   `ClipDrawable`.
//! * `set_alpha` multiplies into every paint and bitmap blit.
//! * `intrinsic_width`/`intrinsic_height` return `-1` when a drawable has no
//!   intrinsic size, matching Android's `Drawable` contract.

use crate::image_codec::{decode_image, Image, ImageError};
use crate::ui_skia::{
    Bitmap, BitmapPaint, Canvas, Color, ColorStop, Paint, Path, Point, Rect, Shader,
};

// ---------------------------------------------------------------------------
// State
// ---------------------------------------------------------------------------

/// View state flags relevant to state-list drawables.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrawableState {
    pub pressed: bool,
    pub focused: bool,
    pub hovered: bool,
    pub checked: bool,
    pub selected: bool,
    /// `false` means the view is disabled (Android's `state_enabled=false`).
    pub enabled: bool,
    pub active: bool,
    pub window_focused: bool,
}

impl Default for DrawableState {
    fn default() -> Self {
        DrawableState {
            pressed: false,
            focused: false,
            hovered: false,
            checked: false,
            selected: false,
            enabled: true,
            active: false,
            window_focused: false,
        }
    }
}

impl DrawableState {
    pub fn new() -> DrawableState {
        DrawableState::default()
    }

    pub fn with_pressed(mut self, value: bool) -> DrawableState {
        self.pressed = value;
        self
    }

    pub fn with_focused(mut self, value: bool) -> DrawableState {
        self.focused = value;
        self
    }

    pub fn with_hovered(mut self, value: bool) -> DrawableState {
        self.hovered = value;
        self
    }

    pub fn with_checked(mut self, value: bool) -> DrawableState {
        self.checked = value;
        self
    }

    pub fn with_selected(mut self, value: bool) -> DrawableState {
        self.selected = value;
        self
    }

    pub fn with_enabled(mut self, value: bool) -> DrawableState {
        self.enabled = value;
        self
    }

    pub fn with_active(mut self, value: bool) -> DrawableState {
        self.active = value;
        self
    }

    pub fn with_window_focused(mut self, value: bool) -> DrawableState {
        self.window_focused = value;
        self
    }

    /// Mark the state as disabled (`enabled = false`).
    pub fn disabled(mut self) -> DrawableState {
        self.enabled = false;
        self
    }
}

/// A state-list item's requirements. `None` for a flag means "don't care".
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StateSpec {
    pub pressed: Option<bool>,
    pub focused: Option<bool>,
    pub hovered: Option<bool>,
    pub checked: Option<bool>,
    pub selected: Option<bool>,
    pub enabled: Option<bool>,
    pub active: Option<bool>,
    pub window_focused: Option<bool>,
}

impl StateSpec {
    pub fn new() -> StateSpec {
        StateSpec::default()
    }

    pub fn pressed(mut self, value: bool) -> StateSpec {
        self.pressed = Some(value);
        self
    }

    pub fn focused(mut self, value: bool) -> StateSpec {
        self.focused = Some(value);
        self
    }

    pub fn hovered(mut self, value: bool) -> StateSpec {
        self.hovered = Some(value);
        self
    }

    pub fn checked(mut self, value: bool) -> StateSpec {
        self.checked = Some(value);
        self
    }

    pub fn selected(mut self, value: bool) -> StateSpec {
        self.selected = Some(value);
        self
    }

    pub fn enabled(mut self, value: bool) -> StateSpec {
        self.enabled = Some(value);
        self
    }

    pub fn active(mut self, value: bool) -> StateSpec {
        self.active = Some(value);
        self
    }

    pub fn window_focused(mut self, value: bool) -> StateSpec {
        self.window_focused = Some(value);
        self
    }

    /// True when this spec constrains no flags (a wildcard/default item).
    pub fn is_empty(&self) -> bool {
        self.pressed.is_none()
            && self.focused.is_none()
            && self.hovered.is_none()
            && self.checked.is_none()
            && self.selected.is_none()
            && self.enabled.is_none()
            && self.active.is_none()
            && self.window_focused.is_none()
    }

    pub fn matches(&self, state: &DrawableState) -> bool {
        fn fits(spec: Option<bool>, actual: bool) -> bool {
            spec.map_or(true, |v| v == actual)
        }
        fits(self.pressed, state.pressed)
            && fits(self.focused, state.focused)
            && fits(self.hovered, state.hovered)
            && fits(self.checked, state.checked)
            && fits(self.selected, state.selected)
            && fits(self.enabled, state.enabled)
            && fits(self.active, state.active)
            && fits(self.window_focused, state.window_focused)
    }
}

// ---------------------------------------------------------------------------
// Gravity (alignment inside bounds)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gravity {
    /// Stretch to fill the bounds (default for bitmaps).
    Fill,
    /// Intrinsic size, centered.
    Center,
    /// Scale to fit inside the bounds, preserving aspect ratio, centered.
    FitCenter,
    /// Scale to fill the bounds, preserving aspect ratio, centered and clipped.
    CenterCrop,
    TopLeft,
    Top,
    TopRight,
    Left,
    Right,
    BottomLeft,
    Bottom,
    BottomRight,
}

fn align_rect(bounds: Rect, w: f32, h: f32, gravity: Gravity) -> Rect {
    let (fx, fy) = match gravity {
        Gravity::TopLeft => (0.0, 0.0),
        Gravity::Top => (0.5, 0.0),
        Gravity::TopRight => (1.0, 0.0),
        Gravity::Left => (0.0, 0.5),
        Gravity::Right => (1.0, 0.5),
        Gravity::BottomLeft => (0.0, 1.0),
        Gravity::Bottom => (0.5, 1.0),
        Gravity::BottomRight => (1.0, 1.0),
        Gravity::Fill | Gravity::Center | Gravity::FitCenter | Gravity::CenterCrop => (0.5, 0.5),
    };
    Rect::new(
        bounds.x + (bounds.w - w) * fx,
        bounds.y + (bounds.h - h) * fy,
        w,
        h,
    )
}

fn center_rect(bounds: Rect, w: f32, h: f32) -> Rect {
    Rect::new(
        bounds.x + (bounds.w - w) * 0.5,
        bounds.y + (bounds.h - h) * 0.5,
        w,
        h,
    )
}

fn horizontal_anchor(gravity: Gravity) -> f32 {
    match gravity {
        Gravity::TopLeft | Gravity::Left | Gravity::BottomLeft => 0.0,
        Gravity::TopRight | Gravity::Right | Gravity::BottomRight => 1.0,
        _ => 0.5,
    }
}

fn vertical_anchor(gravity: Gravity) -> f32 {
    match gravity {
        Gravity::TopLeft | Gravity::Top | Gravity::TopRight => 0.0,
        Gravity::BottomLeft | Gravity::Bottom | Gravity::BottomRight => 1.0,
        _ => 0.5,
    }
}

// ---------------------------------------------------------------------------
// Shape drawable (GradientDrawable)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShapeKind {
    Rectangle,
    Oval,
    Line,
    Ring,
}

/// Per-corner radii in pixels (Android's `<corners>` radii).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CornerRadii {
    pub top_left: f32,
    pub top_right: f32,
    pub bottom_right: f32,
    pub bottom_left: f32,
}

impl CornerRadii {
    pub fn all(radius: f32) -> CornerRadii {
        CornerRadii {
            top_left: radius,
            top_right: radius,
            bottom_right: radius,
            bottom_left: radius,
        }
    }

    pub fn is_zero(&self) -> bool {
        self.top_left <= 0.0
            && self.top_right <= 0.0
            && self.bottom_right <= 0.0
            && self.bottom_left <= 0.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GradientType {
    Linear,
    Radial,
    /// `ui_skia` has no conic shader; sweep gradients fall back to a
    /// horizontal linear ramp from `start_color` to `end_color`.
    Sweep,
}

/// Gradient description mirroring `GradientDrawable` attributes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gradient {
    pub gradient_type: GradientType,
    pub start_color: Color,
    pub center_color: Option<Color>,
    pub end_color: Color,
    /// Linear gradient angle in degrees: 0 = left-to-right, 90 = bottom-to-top.
    pub angle: f32,
    /// Radial center as a fraction of the bounds (0.5, 0.5 = centered).
    pub center_x: f32,
    pub center_y: f32,
    /// Radial radius in pixels; `<= 0` uses half the larger bounds side.
    pub radius: f32,
}

impl Gradient {
    pub fn linear(angle: f32, start_color: Color, end_color: Color) -> Gradient {
        Gradient {
            gradient_type: GradientType::Linear,
            start_color,
            center_color: None,
            end_color,
            angle,
            center_x: 0.5,
            center_y: 0.5,
            radius: 0.0,
        }
    }

    pub fn radial(radius: f32, center_color: Color, end_color: Color) -> Gradient {
        Gradient {
            gradient_type: GradientType::Radial,
            start_color: center_color,
            center_color: None,
            end_color,
            angle: 0.0,
            center_x: 0.5,
            center_y: 0.5,
            radius,
        }
    }

    pub fn sweep(start_color: Color, end_color: Color) -> Gradient {
        Gradient {
            gradient_type: GradientType::Sweep,
            start_color,
            center_color: None,
            end_color,
            angle: 0.0,
            center_x: 0.5,
            center_y: 0.5,
            radius: 0.0,
        }
    }

    pub fn with_center_color(mut self, color: Color) -> Gradient {
        self.center_color = Some(color);
        self
    }

    pub fn with_center(mut self, x: f32, y: f32) -> Gradient {
        self.center_x = x;
        self.center_y = y;
        self
    }
}

/// Fill and stroke description for a shape. `GradientDrawable` is the
/// framework name for the same data, exposed as [`GradientDrawable`].
#[derive(Clone, Debug, PartialEq)]
pub struct ShapeDrawable {
    pub shape: ShapeKind,
    pub solid: Option<Color>,
    pub gradient: Option<Gradient>,
    pub corners: CornerRadii,
    /// Outline stroke width in pixels (0 = no stroke).
    pub stroke_width: f32,
    pub stroke_color: Option<Color>,
    /// Dash length and gap in pixels; `dash_width <= 0` draws a solid stroke.
    pub dash_width: f32,
    pub dash_gap: f32,
    /// Ring inner hole radius and ring band thickness in pixels.
    pub ring_inner_radius: f32,
    pub ring_thickness: f32,
    pub intrinsic_width: i32,
    pub intrinsic_height: i32,
}

/// Android's XML name for [`ShapeDrawable`].
pub type GradientDrawable = ShapeDrawable;

impl ShapeDrawable {
    pub fn new(shape: ShapeKind) -> ShapeDrawable {
        ShapeDrawable {
            shape,
            solid: None,
            gradient: None,
            corners: CornerRadii::default(),
            stroke_width: 0.0,
            stroke_color: None,
            dash_width: 0.0,
            dash_gap: 0.0,
            ring_inner_radius: 0.0,
            ring_thickness: 0.0,
            intrinsic_width: -1,
            intrinsic_height: -1,
        }
    }

    pub fn rectangle() -> ShapeDrawable {
        ShapeDrawable::new(ShapeKind::Rectangle)
    }

    pub fn oval() -> ShapeDrawable {
        ShapeDrawable::new(ShapeKind::Oval)
    }

    pub fn line() -> ShapeDrawable {
        ShapeDrawable::new(ShapeKind::Line)
    }

    pub fn ring(inner_radius: f32, thickness: f32) -> ShapeDrawable {
        let mut shape = ShapeDrawable::new(ShapeKind::Ring);
        shape.ring_inner_radius = inner_radius;
        shape.ring_thickness = thickness;
        shape
    }

    pub fn with_solid(mut self, color: Color) -> ShapeDrawable {
        self.solid = Some(color);
        self
    }

    pub fn with_gradient(mut self, gradient: Gradient) -> ShapeDrawable {
        self.gradient = Some(gradient);
        self
    }

    pub fn with_corners(mut self, radius: f32) -> ShapeDrawable {
        self.corners = CornerRadii::all(radius);
        self
    }

    pub fn with_corner_radii(mut self, radii: CornerRadii) -> ShapeDrawable {
        self.corners = radii;
        self
    }

    pub fn with_stroke(mut self, width: f32, color: Color) -> ShapeDrawable {
        self.stroke_width = width;
        self.stroke_color = Some(color);
        self
    }

    pub fn with_dash(mut self, dash_width: f32, dash_gap: f32) -> ShapeDrawable {
        self.dash_width = dash_width;
        self.dash_gap = dash_gap;
        self
    }

    pub fn with_intrinsic_size(mut self, width: i32, height: i32) -> ShapeDrawable {
        self.intrinsic_width = width;
        self.intrinsic_height = height;
        self
    }
}

// ---------------------------------------------------------------------------
// Layer drawable
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub drawable: Drawable,
    pub inset_left: f32,
    pub inset_top: f32,
    pub inset_right: f32,
    pub inset_bottom: f32,
}

impl Layer {
    pub fn new(drawable: Drawable) -> Layer {
        Layer {
            drawable,
            inset_left: 0.0,
            inset_top: 0.0,
            inset_right: 0.0,
            inset_bottom: 0.0,
        }
    }

    pub fn with_insets(mut self, left: f32, top: f32, right: f32, bottom: f32) -> Layer {
        self.inset_left = left;
        self.inset_top = top;
        self.inset_right = right;
        self.inset_bottom = bottom;
        self
    }
}

/// A stack of drawables painted in order; each layer may be inset from the
/// parent bounds.
#[derive(Clone, Debug, PartialEq)]
pub struct LayerDrawable {
    pub layers: Vec<Layer>,
}

impl LayerDrawable {
    pub fn new(layers: Vec<Layer>) -> LayerDrawable {
        LayerDrawable { layers }
    }

    pub fn add(mut self, layer: Layer) -> LayerDrawable {
        self.layers.push(layer);
        self
    }

    pub fn add_drawable(self, drawable: Drawable) -> LayerDrawable {
        self.add(Layer::new(drawable))
    }
}

// ---------------------------------------------------------------------------
// State list drawable
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct StateItem {
    pub spec: StateSpec,
    pub drawable: Drawable,
}

impl StateItem {
    pub fn new(spec: StateSpec, drawable: Drawable) -> StateItem {
        StateItem { spec, drawable }
    }
}

/// Picks the first item whose [`StateSpec`] matches the current state. When
/// no item matches, the first wildcard (empty spec) item is used, as in
/// Android's `StateListDrawable`.
#[derive(Clone, Debug, PartialEq)]
pub struct StateListDrawable {
    pub items: Vec<StateItem>,
}

impl StateListDrawable {
    pub fn new(items: Vec<StateItem>) -> StateListDrawable {
        StateListDrawable { items }
    }

    pub fn add(mut self, spec: StateSpec, drawable: Drawable) -> StateListDrawable {
        self.items.push(StateItem::new(spec, drawable));
        self
    }

    pub fn selected_index(&self, state: &DrawableState) -> Option<usize> {
        for (i, item) in self.items.iter().enumerate() {
            if item.spec.matches(state) {
                return Some(i);
            }
        }
        for (i, item) in self.items.iter().enumerate() {
            if item.spec.is_empty() {
                return Some(i);
            }
        }
        None
    }

    pub fn selected(&self, state: &DrawableState) -> Option<&Drawable> {
        self.selected_index(state)
            .map(|i| &self.items[i].drawable)
    }
}

// ---------------------------------------------------------------------------
// Ripple drawable (static fallback)
// ---------------------------------------------------------------------------

/// Static fallback for `RippleDrawable`: draws the content (whose state is
/// propagated) and, while pressed and enabled, overlays the ripple color over
/// the bounds. No touch-origin animation is attempted.
#[derive(Clone, Debug, PartialEq)]
pub struct RippleDrawable {
    pub content: Option<Box<Drawable>>,
    /// Ripple mask. Accepted for state propagation and intrinsic sizing; the
    /// static fallback ignores it for rendering.
    pub mask: Option<Box<Drawable>>,
    pub ripple_color: Option<Color>,
}

impl Default for RippleDrawable {
    fn default() -> RippleDrawable {
        RippleDrawable {
            content: None,
            mask: None,
            ripple_color: Some(Color::new(0, 0, 0, 64)),
        }
    }
}

impl RippleDrawable {
    pub fn new(ripple_color: Color) -> RippleDrawable {
        RippleDrawable {
            content: None,
            mask: None,
            ripple_color: Some(ripple_color),
        }
    }

    pub fn with_content(mut self, drawable: Drawable) -> RippleDrawable {
        self.content = Some(Box::new(drawable));
        self
    }

    pub fn with_mask(mut self, drawable: Drawable) -> RippleDrawable {
        self.mask = Some(Box::new(drawable));
        self
    }
}

// ---------------------------------------------------------------------------
// Inset drawable
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct InsetDrawable {
    pub drawable: Box<Drawable>,
    pub inset_left: f32,
    pub inset_top: f32,
    pub inset_right: f32,
    pub inset_bottom: f32,
}

impl InsetDrawable {
    pub fn new(drawable: Drawable, left: f32, top: f32, right: f32, bottom: f32) -> InsetDrawable {
        InsetDrawable {
            drawable: Box::new(drawable),
            inset_left: left,
            inset_top: top,
            inset_right: right,
            inset_bottom: bottom,
        }
    }

    pub fn uniform(drawable: Drawable, inset: f32) -> InsetDrawable {
        InsetDrawable::new(drawable, inset, inset, inset, inset)
    }
}

// ---------------------------------------------------------------------------
// Scale drawable
// ---------------------------------------------------------------------------

/// Scales its child by `level / 10000`. At level 10000 the child occupies
/// `scale_width * bounds.width` by `scale_height * bounds.height`, aligned by
/// `gravity`. Level 0 (the Android default) draws nothing.
#[derive(Clone, Debug, PartialEq)]
pub struct ScaleDrawable {
    pub drawable: Box<Drawable>,
    pub scale_width: f32,
    pub scale_height: f32,
    pub gravity: Gravity,
}

impl ScaleDrawable {
    pub fn new(drawable: Drawable) -> ScaleDrawable {
        ScaleDrawable {
            drawable: Box::new(drawable),
            scale_width: 1.0,
            scale_height: 1.0,
            gravity: Gravity::Center,
        }
    }

    pub fn with_scale(mut self, width: f32, height: f32) -> ScaleDrawable {
        self.scale_width = width;
        self.scale_height = height;
        self
    }

    pub fn with_gravity(mut self, gravity: Gravity) -> ScaleDrawable {
        self.gravity = gravity;
        self
    }
}

// ---------------------------------------------------------------------------
// Clip drawable
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipOrientation {
    Horizontal,
    Vertical,
}

/// Clips its child by `level / 10000` of the bounds, anchored by `gravity`.
/// Level 0 draws nothing, level 10000 draws the entire child.
#[derive(Clone, Debug, PartialEq)]
pub struct ClipDrawable {
    pub drawable: Box<Drawable>,
    pub orientation: ClipOrientation,
    pub gravity: Gravity,
}

impl ClipDrawable {
    pub fn new(drawable: Drawable, orientation: ClipOrientation) -> ClipDrawable {
        let gravity = match orientation {
            ClipOrientation::Horizontal => Gravity::Left,
            ClipOrientation::Vertical => Gravity::Top,
        };
        ClipDrawable {
            drawable: Box::new(drawable),
            orientation,
            gravity,
        }
    }

    pub fn with_gravity(mut self, gravity: Gravity) -> ClipDrawable {
        self.gravity = gravity;
        self
    }
}

// ---------------------------------------------------------------------------
// Bitmap drawable
// ---------------------------------------------------------------------------

/// Wraps a decoded RGBA8888 bitmap. Use [`BitmapDrawable::from_bytes`] to go
/// through `image_codec` (PNG/JPEG/WebP).
#[derive(Clone, Debug, PartialEq)]
pub struct BitmapDrawable {
    pub bitmap: Bitmap,
    pub gravity: Gravity,
}

impl BitmapDrawable {
    pub fn new(bitmap: Bitmap) -> BitmapDrawable {
        BitmapDrawable {
            bitmap,
            gravity: Gravity::Fill,
        }
    }

    pub fn from_bitmap(bitmap: Bitmap) -> BitmapDrawable {
        BitmapDrawable::new(bitmap)
    }

    pub fn from_image(image: Image) -> BitmapDrawable {
        BitmapDrawable::new(image_to_bitmap(image))
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<BitmapDrawable, ImageError> {
        let image = decode_image(bytes)?;
        Ok(BitmapDrawable::from_image(image))
    }

    pub fn with_gravity(mut self, gravity: Gravity) -> BitmapDrawable {
        self.gravity = gravity;
        self
    }
}

fn image_to_bitmap(image: Image) -> Bitmap {
    Bitmap {
        width: image.width as usize,
        height: image.height as usize,
        pixels: image.pixels,
    }
}

// ---------------------------------------------------------------------------
// Nine-patch drawable (basic stretch)
// ---------------------------------------------------------------------------

/// Basic nine-patch: a bitmap, optionally with a 1px marker ring, stretched
/// into nine regions. Stretch markers on the top/left border select the
/// stretchable column/row span, and markers on the bottom/right border give
/// the content padding. Multiple disjoint marker runs collapse to the span
/// from the first to the last marker.
#[derive(Clone, Debug, PartialEq)]
pub struct NinePatchDrawable {
    pub bitmap: Bitmap,
    /// Stretchable column range `[start, end)` in bitmap pixel coordinates.
    pub stretch_x: (usize, usize),
    /// Stretchable row range `[start, end)` in bitmap pixel coordinates.
    pub stretch_y: (usize, usize),
    /// Content padding (left, top, right, bottom) in source pixels.
    pub padding: (f32, f32, f32, f32),
    /// When true a 1px marker ring is present and excluded from drawing.
    pub has_markers: bool,
}

impl NinePatchDrawable {
    /// Build a nine-patch without a marker ring. Ranges are in bitmap pixels
    /// and are clamped to the bitmap.
    pub fn new(bitmap: Bitmap, stretch_x: (usize, usize), stretch_y: (usize, usize)) -> NinePatchDrawable {
        let w = bitmap.width;
        let h = bitmap.height;
        NinePatchDrawable {
            bitmap,
            stretch_x: clamp_range(stretch_x, w),
            stretch_y: clamp_range(stretch_y, h),
            padding: (0.0, 0.0, 0.0, 0.0),
            has_markers: false,
        }
    }

    /// Parse the `.9.png` marker border from an already decoded bitmap.
    pub fn from_bitmap(bitmap: Bitmap) -> Result<NinePatchDrawable, String> {
        let w = bitmap.width;
        let h = bitmap.height;
        if w < 3 || h < 3 {
            return Err(format!(
                "nine-patch bitmap must be at least 3x3 pixels, got {w}x{h}"
            ));
        }
        let marker = |x: usize, y: usize| bitmap.pixel(x, y).a > 0;

        let mut stretch_x = (1usize, w - 1);
        let mut found = false;
        for x in 1..w - 1 {
            if marker(x, 0) {
                if !found {
                    stretch_x.0 = x;
                    found = true;
                }
                stretch_x.1 = x + 1;
            }
        }
        let mut stretch_y = (1usize, h - 1);
        let mut found = false;
        for y in 1..h - 1 {
            if marker(0, y) {
                if !found {
                    stretch_y.0 = y;
                    found = true;
                }
                stretch_y.1 = y + 1;
            }
        }

        let mut padding = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        let mut first: Option<usize> = None;
        let mut last = 0usize;
        for x in 1..w - 1 {
            if marker(x, h - 1) {
                if first.is_none() {
                    first = Some(x);
                }
                last = x;
            }
        }
        if let Some(f) = first {
            padding.0 = (f - 1) as f32;
            padding.2 = (w - last - 2) as f32;
        }
        let mut first: Option<usize> = None;
        let mut last = 0usize;
        for y in 1..h - 1 {
            if marker(w - 1, y) {
                if first.is_none() {
                    first = Some(y);
                }
                last = y;
            }
        }
        if let Some(f) = first {
            padding.1 = (f - 1) as f32;
            padding.3 = (h - last - 2) as f32;
        }

        Ok(NinePatchDrawable {
            bitmap,
            stretch_x,
            stretch_y,
            padding,
            has_markers: true,
        })
    }

    pub fn from_image(image: Image) -> Result<NinePatchDrawable, String> {
        NinePatchDrawable::from_bitmap(image_to_bitmap(image))
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<NinePatchDrawable, String> {
        let image = decode_image(bytes).map_err(|e| e.to_string())?;
        NinePatchDrawable::from_image(image)
    }

    pub fn with_padding(mut self, left: f32, top: f32, right: f32, bottom: f32) -> NinePatchDrawable {
        self.padding = (left, top, right, bottom);
        self
    }

    /// Size of the drawable content (excluding any marker ring).
    pub fn content_size(&self) -> (usize, usize) {
        let border = if self.has_markers { 1 } else { 0 };
        (
            self.bitmap.width.saturating_sub(border * 2),
            self.bitmap.height.saturating_sub(border * 2),
        )
    }
}

fn clamp_range(range: (usize, usize), len: usize) -> (usize, usize) {
    let start = range.0.min(len);
    let end = range.1.min(len).max(start);
    (start, end)
}

// ---------------------------------------------------------------------------
// Drawable wrapper
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum DrawableKind {
    Color(Color),
    Shape(ShapeDrawable),
    Layer(LayerDrawable),
    StateList(StateListDrawable),
    Ripple(RippleDrawable),
    Inset(InsetDrawable),
    Scale(ScaleDrawable),
    Clip(ClipDrawable),
    Bitmap(BitmapDrawable),
    NinePatch(NinePatchDrawable),
}

/// A drawable node: bounds, state, alpha and level plus the concrete kind.
#[derive(Clone, Debug, PartialEq)]
pub struct Drawable {
    bounds: Rect,
    state: DrawableState,
    alpha: u8,
    level: i32,
    kind: DrawableKind,
}

impl Drawable {
    pub fn new(kind: DrawableKind) -> Drawable {
        Drawable {
            bounds: Rect::new(0.0, 0.0, 0.0, 0.0),
            state: DrawableState::default(),
            alpha: 255,
            level: 0,
            kind,
        }
    }

    pub fn color(color: Color) -> Drawable {
        Drawable::new(DrawableKind::Color(color))
    }

    pub fn shape(shape: ShapeDrawable) -> Drawable {
        Drawable::new(DrawableKind::Shape(shape))
    }

    pub fn layer(layer: LayerDrawable) -> Drawable {
        Drawable::new(DrawableKind::Layer(layer))
    }

    pub fn state_list(items: Vec<StateItem>) -> Drawable {
        Drawable::new(DrawableKind::StateList(StateListDrawable::new(items)))
    }

    pub fn ripple(ripple: RippleDrawable) -> Drawable {
        Drawable::new(DrawableKind::Ripple(ripple))
    }

    pub fn inset(inset: InsetDrawable) -> Drawable {
        Drawable::new(DrawableKind::Inset(inset))
    }

    pub fn scale(scale: ScaleDrawable) -> Drawable {
        Drawable::new(DrawableKind::Scale(scale))
    }

    pub fn clip(clip: ClipDrawable) -> Drawable {
        Drawable::new(DrawableKind::Clip(clip))
    }

    pub fn bitmap(bitmap: BitmapDrawable) -> Drawable {
        Drawable::new(DrawableKind::Bitmap(bitmap))
    }

    pub fn nine_patch(nine_patch: NinePatchDrawable) -> Drawable {
        Drawable::new(DrawableKind::NinePatch(nine_patch))
    }

    pub fn kind(&self) -> &DrawableKind {
        &self.kind
    }

    pub fn bounds(&self) -> Rect {
        self.bounds
    }

    pub fn set_bounds(&mut self, bounds: Rect) {
        self.bounds = bounds;
    }

    pub fn with_bounds(mut self, bounds: Rect) -> Drawable {
        self.bounds = bounds;
        self
    }

    pub fn state(&self) -> DrawableState {
        self.state
    }

    /// Set this drawable's state and propagate it to every descendant.
    pub fn set_state(&mut self, state: DrawableState) {
        self.state = state;
        match &mut self.kind {
            DrawableKind::Layer(layer) => {
                for l in &mut layer.layers {
                    l.drawable.set_state(state);
                }
            }
            DrawableKind::StateList(list) => {
                for item in &mut list.items {
                    item.drawable.set_state(state);
                }
            }
            DrawableKind::Ripple(ripple) => {
                if let Some(content) = &mut ripple.content {
                    content.set_state(state);
                }
                if let Some(mask) = &mut ripple.mask {
                    mask.set_state(state);
                }
            }
            DrawableKind::Inset(inset) => inset.drawable.set_state(state),
            DrawableKind::Scale(scale) => scale.drawable.set_state(state),
            DrawableKind::Clip(clip) => clip.drawable.set_state(state),
            DrawableKind::Color(_) | DrawableKind::Shape(_) | DrawableKind::Bitmap(_) | DrawableKind::NinePatch(_) => {}
        }
    }

    pub fn with_state(mut self, state: DrawableState) -> Drawable {
        self.set_state(state);
        self
    }

    pub fn alpha(&self) -> u8 {
        self.alpha
    }

    pub fn set_alpha(&mut self, alpha: u8) {
        self.alpha = alpha;
    }

    pub fn with_alpha(mut self, alpha: u8) -> Drawable {
        self.alpha = alpha;
        self
    }

    pub fn level(&self) -> i32 {
        self.level
    }

    /// Set the drawable level (0..=10000 for level-aware drawables) and
    /// propagate it to descendants.
    pub fn set_level(&mut self, level: i32) {
        self.level = level;
        match &mut self.kind {
            DrawableKind::Layer(layer) => {
                for l in &mut layer.layers {
                    l.drawable.set_level(level);
                }
            }
            DrawableKind::StateList(list) => {
                for item in &mut list.items {
                    item.drawable.set_level(level);
                }
            }
            DrawableKind::Ripple(ripple) => {
                if let Some(content) = &mut ripple.content {
                    content.set_level(level);
                }
                if let Some(mask) = &mut ripple.mask {
                    mask.set_level(level);
                }
            }
            DrawableKind::Inset(inset) => inset.drawable.set_level(level),
            DrawableKind::Scale(scale) => scale.drawable.set_level(level),
            DrawableKind::Clip(clip) => clip.drawable.set_level(level),
            DrawableKind::Color(_) | DrawableKind::Shape(_) | DrawableKind::Bitmap(_) | DrawableKind::NinePatch(_) => {}
        }
    }

    pub fn with_level(mut self, level: i32) -> Drawable {
        self.set_level(level);
        self
    }

    /// Intrinsic width in pixels, or `-1` when the drawable has none.
    pub fn intrinsic_width(&self) -> i32 {
        self.intrinsic_size().0
    }

    /// Intrinsic height in pixels, or `-1` when the drawable has none.
    pub fn intrinsic_height(&self) -> i32 {
        self.intrinsic_size().1
    }

    fn intrinsic_size(&self) -> (i32, i32) {
        match &self.kind {
            DrawableKind::Color(_) => (-1, -1),
            DrawableKind::Shape(shape) => (shape.intrinsic_width, shape.intrinsic_height),
            DrawableKind::Layer(layer) => {
                let mut width = -1;
                let mut height = -1;
                for l in &layer.layers {
                    let cw = l.drawable.intrinsic_width();
                    if cw >= 0 {
                        let value =
                            cw + (l.inset_left + l.inset_right).round().max(0.0) as i32;
                        width = width.max(value);
                    }
                    let ch = l.drawable.intrinsic_height();
                    if ch >= 0 {
                        let value =
                            ch + (l.inset_top + l.inset_bottom).round().max(0.0) as i32;
                        height = height.max(value);
                    }
                }
                (width, height)
            }
            DrawableKind::StateList(list) => match list.selected_index(&self.state) {
                Some(i) => {
                    let d = &list.items[i].drawable;
                    (d.intrinsic_width(), d.intrinsic_height())
                }
                None => (-1, -1),
            },
            DrawableKind::Ripple(ripple) => ripple
                .content
                .as_ref()
                .or(ripple.mask.as_ref())
                .map(|d| (d.intrinsic_width(), d.intrinsic_height()))
                .unwrap_or((-1, -1)),
            DrawableKind::Inset(inset) => {
                let (cw, ch) = (
                    inset.drawable.intrinsic_width(),
                    inset.drawable.intrinsic_height(),
                );
                let width = if cw >= 0 {
                    cw + (inset.inset_left + inset.inset_right).round().max(0.0) as i32
                } else {
                    -1
                };
                let height = if ch >= 0 {
                    ch + (inset.inset_top + inset.inset_bottom).round().max(0.0) as i32
                } else {
                    -1
                };
                (width, height)
            }
            DrawableKind::Scale(scale) => (
                scale.drawable.intrinsic_width(),
                scale.drawable.intrinsic_height(),
            ),
            DrawableKind::Clip(clip) => (
                clip.drawable.intrinsic_width(),
                clip.drawable.intrinsic_height(),
            ),
            DrawableKind::Bitmap(bitmap) => (bitmap.bitmap.width as i32, bitmap.bitmap.height as i32),
            DrawableKind::NinePatch(nine_patch) => {
                let (w, h) = nine_patch.content_size();
                (w as i32, h as i32)
            }
        }
    }

    /// Paint the drawable into `canvas` at its current bounds.
    pub fn draw(&self, canvas: &mut Canvas) {
        self.draw_in(canvas, self.bounds, 1.0);
    }

    fn draw_in(&self, canvas: &mut Canvas, bounds: Rect, inherited_alpha: f32) {
        if bounds.w <= 0.0 || bounds.h <= 0.0 {
            return;
        }
        let alpha = (inherited_alpha * (self.alpha as f32 / 255.0)).clamp(0.0, 1.0);
        if alpha <= 0.0 {
            return;
        }
        match &self.kind {
            DrawableKind::Color(color) => draw_color(canvas, bounds, *color, alpha),
            DrawableKind::Shape(shape) => draw_shape(canvas, bounds, shape, alpha),
            DrawableKind::Layer(layer) => {
                for l in &layer.layers {
                    let child = inset_bounds(
                        bounds,
                        l.inset_left,
                        l.inset_top,
                        l.inset_right,
                        l.inset_bottom,
                    );
                    l.drawable.draw_in(canvas, child, alpha);
                }
            }
            DrawableKind::StateList(list) => {
                if let Some(i) = list.selected_index(&self.state) {
                    list.items[i].drawable.draw_in(canvas, bounds, alpha);
                }
            }
            DrawableKind::Ripple(ripple) => draw_ripple(canvas, bounds, ripple, &self.state, alpha),
            DrawableKind::Inset(inset) => {
                let child = inset_bounds(
                    bounds,
                    inset.inset_left,
                    inset.inset_top,
                    inset.inset_right,
                    inset.inset_bottom,
                );
                inset.drawable.draw_in(canvas, child, alpha);
            }
            DrawableKind::Scale(scale) => {
                let fraction = (self.level.clamp(0, 10_000) as f32) / 10_000.0;
                if fraction <= 0.0 {
                    return;
                }
                let w = bounds.w * scale.scale_width * fraction;
                let h = bounds.h * scale.scale_height * fraction;
                let child = align_rect(bounds, w, h, scale.gravity);
                scale.drawable.draw_in(canvas, child, alpha);
            }
            DrawableKind::Clip(clip) => {
                let fraction = (self.level.clamp(0, 10_000) as f32) / 10_000.0;
                if fraction <= 0.0 {
                    return;
                }
                let region = match clip.orientation {
                    ClipOrientation::Horizontal => {
                        let w = bounds.w * fraction;
                        let x = bounds.x + (bounds.w - w) * horizontal_anchor(clip.gravity);
                        Rect::new(x, bounds.y, w, bounds.h)
                    }
                    ClipOrientation::Vertical => {
                        let h = bounds.h * fraction;
                        let y = bounds.y + (bounds.h - h) * vertical_anchor(clip.gravity);
                        Rect::new(bounds.x, y, bounds.w, h)
                    }
                };
                canvas.save();
                canvas.clip_rect(region);
                clip.drawable.draw_in(canvas, bounds, alpha);
                canvas.restore();
            }
            DrawableKind::Bitmap(bitmap) => draw_bitmap(canvas, bounds, bitmap, alpha),
            DrawableKind::NinePatch(nine_patch) => draw_nine_patch(canvas, bounds, nine_patch, alpha),
        }
    }
}

fn inset_bounds(bounds: Rect, left: f32, top: f32, right: f32, bottom: f32) -> Rect {
    Rect::new(
        bounds.x + left,
        bounds.y + top,
        (bounds.w - left - right).max(0.0),
        (bounds.h - top - bottom).max(0.0),
    )
}

fn apply_alpha(color: Color, alpha: f32) -> Color {
    let a = (color.a as f32 * alpha.clamp(0.0, 1.0))
        .round()
        .clamp(0.0, 255.0) as u8;
    Color::new(color.r, color.g, color.b, a)
}

// ---------------------------------------------------------------------------
// Rendering: color, shape, ripple, bitmap, nine-patch
// ---------------------------------------------------------------------------

fn draw_color(canvas: &mut Canvas, bounds: Rect, color: Color, alpha: f32) {
    let color = apply_alpha(color, alpha);
    if color.a == 0 {
        return;
    }
    canvas.draw_rect(bounds, &Paint::fill(color));
}

fn shape_shader(
    shape: &ShapeDrawable,
    bounds: Rect,
    alpha: f32,
    radius_override: Option<f32>,
) -> Option<Shader> {
    let gradient = shape.gradient.as_ref()?;
    Some(gradient_shader(gradient, bounds, alpha, radius_override))
}

fn gradient_shader(
    gradient: &Gradient,
    bounds: Rect,
    alpha: f32,
    radius_override: Option<f32>,
) -> Shader {
    let mut stops = Vec::with_capacity(3);
    stops.push(ColorStop::new(0.0, apply_alpha(gradient.start_color, alpha)));
    if let Some(mid) = gradient.center_color {
        stops.push(ColorStop::new(0.5, apply_alpha(mid, alpha)));
    }
    stops.push(ColorStop::new(1.0, apply_alpha(gradient.end_color, alpha)));

    let cx = bounds.x + bounds.w * 0.5;
    let cy = bounds.y + bounds.h * 0.5;
    match gradient.gradient_type {
        GradientType::Linear => {
            let radians = gradient.angle.to_radians();
            let (sin, cos) = radians.sin_cos();
            let dx = cos;
            let dy = -sin;
            let half = (bounds.w * dx.abs() + bounds.h * dy.abs()) * 0.5;
            let start = Point::new(cx - dx * half, cy - dy * half);
            let end = Point::new(cx + dx * half, cy + dy * half);
            Shader::linear(start, end, stops)
        }
        GradientType::Radial => {
            let center = Point::new(
                bounds.x + bounds.w * gradient.center_x,
                bounds.y + bounds.h * gradient.center_y,
            );
            let radius = radius_override
                .filter(|r| *r > 0.0)
                .or_else(|| (gradient.radius > 0.0).then_some(gradient.radius))
                .unwrap_or_else(|| bounds.w.max(bounds.h) * 0.5);
            Shader::radial(center, radius.max(0.001), stops)
        }
        GradientType::Sweep => {
            let start = Point::new(bounds.x, cy);
            let end = Point::new(bounds.right(), cy);
            Shader::linear(start, end, stops)
        }
    }
}

fn shape_fill_paint(
    shape: &ShapeDrawable,
    bounds: Rect,
    alpha: f32,
    radius_override: Option<f32>,
) -> Option<Paint> {
    if let Some(shader) = shape_shader(shape, bounds, alpha, radius_override) {
        return Some(Paint::fill(Color::WHITE).with_shader(shader));
    }
    shape
        .solid
        .map(|color| Paint::fill(apply_alpha(color, alpha)))
}

fn shape_stroke_paint(shape: &ShapeDrawable, alpha: f32) -> Option<Paint> {
    if shape.stroke_width <= 0.0 {
        return None;
    }
    shape
        .stroke_color
        .map(|color| Paint::stroke(apply_alpha(color, alpha), shape.stroke_width))
}

fn draw_shape(canvas: &mut Canvas, bounds: Rect, shape: &ShapeDrawable, alpha: f32) {
    if bounds.w <= 0.0 || bounds.h <= 0.0 || alpha <= 0.0 {
        return;
    }
    match shape.shape {
        ShapeKind::Rectangle => {
            let path = rounded_rect_path(bounds, shape.corners);
            if let Some(paint) = shape_fill_paint(shape, bounds, alpha, None) {
                canvas.fill_path(&path, &paint);
            }
            if let Some(paint) = shape_stroke_paint(shape, alpha) {
                stroke_or_dash(canvas, &path, &paint, shape);
            }
        }
        ShapeKind::Oval => {
            let mut path = Path::new();
            path.add_oval(bounds);
            if let Some(paint) = shape_fill_paint(shape, bounds, alpha, None) {
                canvas.fill_path(&path, &paint);
            }
            if let Some(paint) = shape_stroke_paint(shape, alpha) {
                stroke_or_dash(canvas, &path, &paint, shape);
            }
        }
        ShapeKind::Line => {
            let width = if shape.stroke_width > 0.0 {
                shape.stroke_width
            } else {
                1.0
            };
            let mut paint = Paint::stroke(Color::WHITE, width);
            if let Some(shader) = shape_shader(shape, bounds, alpha, None) {
                paint = paint.with_shader(shader);
            } else if let Some(color) = shape.solid.or(shape.stroke_color) {
                paint.color = apply_alpha(color, alpha);
            } else {
                return;
            }
            let y = bounds.y + bounds.h * 0.5;
            let mut path = Path::new();
            path.move_to(bounds.x, y);
            path.line_to(bounds.right(), y);
            stroke_or_dash(canvas, &path, &paint, shape);
        }
        ShapeKind::Ring => {
            let max_radius = bounds.w.min(bounds.h) * 0.5;
            let inner = shape.ring_inner_radius.max(0.0).min(max_radius);
            let mut thickness = if shape.ring_thickness > 0.0 {
                shape.ring_thickness
            } else if shape.stroke_width > 0.0 {
                shape.stroke_width
            } else {
                0.0
            };
            if thickness <= 0.0 {
                thickness = max_radius - inner;
            }
            let outer = (inner + thickness).min(max_radius);
            let thickness = outer - inner;
            if thickness <= 0.0 {
                return;
            }
            let mid = inner + thickness * 0.5;
            let cx = bounds.x + bounds.w * 0.5;
            let cy = bounds.y + bounds.h * 0.5;
            let oval = Rect::new(cx - mid, cy - mid, mid * 2.0, mid * 2.0);
            let mut path = Path::new();
            path.add_oval(oval);
            let mut paint = Paint::stroke(Color::WHITE, thickness);
            if let Some(shader) = shape_shader(shape, bounds, alpha, Some(outer)) {
                paint = paint.with_shader(shader);
            } else if let Some(color) = shape.solid.or(shape.stroke_color) {
                paint.color = apply_alpha(color, alpha);
            } else {
                return;
            }
            stroke_or_dash(canvas, &path, &paint, shape);
        }
    }
}

fn stroke_or_dash(canvas: &mut Canvas, path: &Path, paint: &Paint, shape: &ShapeDrawable) {
    if shape.dash_width > 0.0 {
        stroke_dashed(canvas, path, paint, shape.dash_width, shape.dash_gap);
    } else {
        canvas.stroke_path(path, paint);
    }
}

fn stroke_dashed(canvas: &mut Canvas, path: &Path, paint: &Paint, dash: f32, gap: f32) {
    let dash = dash.max(0.01);
    let gap = gap.max(0.0);
    let period = dash + gap;
    let mut dashed = Path::new();
    for poly in path.flatten(0.25) {
        if poly.len() < 2 {
            continue;
        }
        let mut traveled = 0.0f32;
        for pair in poly.windows(2) {
            let a = pair[0];
            let b = pair[1];
            let seg_len = ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt();
            if seg_len <= 1e-6 {
                continue;
            }
            let seg_end = traveled + seg_len;
            let mut t = traveled;
            while t < seg_end - 1e-6 {
                let phase = t % period;
                if phase < dash {
                    let on_end = (t - phase + dash).min(seg_end);
                    let u0 = (t - traveled) / seg_len;
                    let u1 = (on_end - traveled) / seg_len;
                    dashed.move_to(a.x + (b.x - a.x) * u0, a.y + (b.y - a.y) * u0);
                    dashed.line_to(a.x + (b.x - a.x) * u1, a.y + (b.y - a.y) * u1);
                    t = on_end;
                } else {
                    t = (t - phase + period).min(seg_end);
                }
            }
            traveled = seg_end;
        }
    }
    if !dashed.is_empty() {
        canvas.stroke_path(&dashed, paint);
    }
}

fn rounded_rect_path(bounds: Rect, radii: CornerRadii) -> Path {
    let max_radius = bounds.w.min(bounds.h) * 0.5;
    let tl = radii.top_left.max(0.0).min(max_radius);
    let tr = radii.top_right.max(0.0).min(max_radius);
    let br = radii.bottom_right.max(0.0).min(max_radius);
    let bl = radii.bottom_left.max(0.0).min(max_radius);
    let mut path = Path::new();
    if tl == tr && tr == br && br == bl {
        path.add_round_rect(bounds, tl, tl);
        return path;
    }
    let x = bounds.x;
    let y = bounds.y;
    let r = bounds.right();
    let b = bounds.bottom();
    let k = 0.552_284_8;
    path.move_to(x + tl, y);
    path.line_to(r - tr, y);
    if tr > 0.0 {
        path.cubic_to(r - tr + tr * k, y, r, y + tr - tr * k, r, y + tr);
    }
    path.line_to(r, b - br);
    if br > 0.0 {
        path.cubic_to(r, b - br + br * k, r - br + br * k, b, r - br, b);
    }
    path.line_to(x + bl, b);
    if bl > 0.0 {
        path.cubic_to(x + bl - bl * k, b, x, b - bl + bl * k, x, b - bl);
    }
    path.line_to(x, y + tl);
    if tl > 0.0 {
        path.cubic_to(x, y + tl - tl * k, x + tl - tl * k, y, x + tl, y);
    }
    path.close();
    path
}

fn draw_ripple(
    canvas: &mut Canvas,
    bounds: Rect,
    ripple: &RippleDrawable,
    state: &DrawableState,
    alpha: f32,
) {
    if let Some(content) = &ripple.content {
        content.draw_in(canvas, bounds, alpha);
    }
    if state.pressed && state.enabled {
        if let Some(color) = ripple.ripple_color {
            let overlay = apply_alpha(color, alpha);
            if overlay.a > 0 {
                canvas.draw_rect(bounds, &Paint::fill(overlay));
            }
        }
    }
}

fn draw_bitmap(canvas: &mut Canvas, bounds: Rect, drawable: &BitmapDrawable, alpha: f32) {
    let bitmap = &drawable.bitmap;
    if bitmap.width == 0 || bitmap.height == 0 {
        return;
    }
    let bw = bitmap.width as f32;
    let bh = bitmap.height as f32;
    let (dst, clip) = match drawable.gravity {
        Gravity::Fill => (bounds, false),
        Gravity::FitCenter => {
            let scale = (bounds.w / bw).min(bounds.h / bh);
            (center_rect(bounds, bw * scale, bh * scale), false)
        }
        Gravity::CenterCrop => {
            let scale = (bounds.w / bw).max(bounds.h / bh);
            (center_rect(bounds, bw * scale, bh * scale), true)
        }
        g => (align_rect(bounds, bw, bh, g), true),
    };
    let paint = BitmapPaint::new().with_alpha(alpha);
    if clip {
        canvas.save();
        canvas.clip_rect(bounds);
        canvas.draw_bitmap(bitmap, dst, &paint);
        canvas.restore();
    } else {
        canvas.draw_bitmap(bitmap, dst, &paint);
    }
}

fn draw_nine_patch(canvas: &mut Canvas, bounds: Rect, drawable: &NinePatchDrawable, alpha: f32) {
    let border = if drawable.has_markers { 1usize } else { 0usize };
    let (content_w, content_h) = drawable.content_size();
    if content_w == 0 || content_h == 0 {
        return;
    }
    let sx0 = drawable.stretch_x.0.saturating_sub(border).min(content_w);
    let sx1 = drawable.stretch_x.1.saturating_sub(border).min(content_w).max(sx0);
    let sy0 = drawable.stretch_y.0.saturating_sub(border).min(content_h);
    let sy1 = drawable.stretch_y.1.saturating_sub(border).min(content_h).max(sy0);

    let src_cols = [(0usize, sx0), (sx0, sx1), (sx1, content_w)];
    let src_rows = [(0usize, sy0), (sy0, sy1), (sy1, content_h)];

    let left_w = sx0 as f32;
    let right_w = (content_w - sx1) as f32;
    let mid_w = (bounds.w - left_w - right_w).max(0.0);
    let dst_x = [
        bounds.x,
        bounds.x + left_w,
        bounds.right() - right_w,
    ];
    let dst_w = [left_w, mid_w, right_w];

    let top_h = sy0 as f32;
    let bottom_h = (content_h - sy1) as f32;
    let mid_h = (bounds.h - top_h - bottom_h).max(0.0);
    let dst_y = [
        bounds.y,
        bounds.y + top_h,
        bounds.bottom() - bottom_h,
    ];
    let dst_h = [top_h, mid_h, bottom_h];

    let paint = BitmapPaint::new().with_alpha(alpha);
    canvas.save();
    canvas.clip_rect(bounds);
    for (row, &(sy_start, sy_end)) in src_rows.iter().enumerate() {
        let src_h = sy_end - sy_start;
        if src_h == 0 || dst_h[row] <= 0.0 {
            continue;
        }
        for (col, &(sx_start, sx_end)) in src_cols.iter().enumerate() {
            let src_w = sx_end - sx_start;
            if src_w == 0 || dst_w[col] <= 0.0 {
                continue;
            }
            let patch = sub_bitmap(
                &drawable.bitmap,
                border + sx_start,
                border + sy_start,
                src_w,
                src_h,
            );
            let dst = Rect::new(dst_x[col], dst_y[row], dst_w[col], dst_h[row]);
            canvas.draw_bitmap(&patch, dst, &paint);
        }
    }
    canvas.restore();
}

fn sub_bitmap(bitmap: &Bitmap, sx: usize, sy: usize, width: usize, height: usize) -> Bitmap {
    let mut out = Bitmap::new(width, height);
    for y in 0..height {
        for x in 0..width {
            out.set_pixel(x, y, bitmap.pixel(sx + x, sy + y));
        }
    }
    out
}
