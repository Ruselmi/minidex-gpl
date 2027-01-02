// SPDX-License-Identifier: GPL-3.0-or-later
//! Android `ViewRootImpl`/`DecorView` window rendering pipeline over the stub
//! View tree.
//!
//! The module consumes the VM-backed view objects produced by the inflater or
//! by application code, runs the existing `measure` pass, paints the tree into
//! a `ui_skia::Canvas`, and exposes the same geometry to `input::TouchDispatcher`
//! as hit-test regions. Host code (Activity/AppSession) can drive one
//! [`ViewRootImpl`] per window:
//!
//! 1. `attach_content(vm, content)` wraps the activity content in a
//!    `DecorView`/`android.R.id.content` (`0x01020002`) container.
//! 2. `traverse(vm)` measures/lays out when `requestLayout()` flagged a change.
//! 3. `draw(vm)` returns a `Canvas` with `to_rgba()`/`to_png()` readback.
//! 4. `sync_touch_dispatcher`/`dispatch_touch` feed `input::TouchDispatcher`
//!    using the current layout, scroll offsets and window transform.

use crate::input::{DispatchResult, MotionEvent, Rect as InputRect, TouchDispatcher};
use crate::measure::{self, LayoutNodeInfo, LayoutResult};
use crate::ui_skia::{Canvas, Color, Paint, Rect as SkRect};
use crate::vm::{Value, Vm};

/// `android.R.id.content`: the id of the DecorView's content container.
pub const ANDROID_CONTENT_ID: i32 = 0x0102_0002;

pub const VIEW_VISIBLE: i32 = 0;
pub const VIEW_INVISIBLE: i32 = 4;
pub const VIEW_GONE: i32 = 8;

const MATCH_PARENT: i32 = -1;
const MAX_DEPTH: usize = 128;
const SYNTHETIC_TARGET_BIT: u32 = 0x8000_0000;

// ---------------------------------------------------------------------------
// Coordinate transforms
// ---------------------------------------------------------------------------

/// Maps view-space coordinates to window/surface-space coordinates:
/// `window = view * scale + offset`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowTransform {
    pub scale_x: f32,
    pub scale_y: f32,
    pub offset_x: f32,
    pub offset_y: f32,
}

impl Default for WindowTransform {
    fn default() -> Self {
        Self::identity()
    }
}

impl WindowTransform {
    pub const fn identity() -> Self {
        WindowTransform {
            scale_x: 1.0,
            scale_y: 1.0,
            offset_x: 0.0,
            offset_y: 0.0,
        }
    }

    pub const fn uniform(scale: f32) -> Self {
        WindowTransform {
            scale_x: scale,
            scale_y: scale,
            offset_x: 0.0,
            offset_y: 0.0,
        }
    }

    pub const fn with_offset(mut self, x: f32, y: f32) -> Self {
        self.offset_x = x;
        self.offset_y = y;
        self
    }

    fn sanitized(&self) -> Self {
        let sx = if self.scale_x.is_finite() && self.scale_x > 0.0 {
            self.scale_x
        } else {
            1.0
        };
        let sy = if self.scale_y.is_finite() && self.scale_y > 0.0 {
            self.scale_y
        } else {
            1.0
        };
        WindowTransform {
            scale_x: sx,
            scale_y: sy,
            offset_x: if self.offset_x.is_finite() {
                self.offset_x
            } else {
                0.0
            },
            offset_y: if self.offset_y.is_finite() {
                self.offset_y
            } else {
                0.0
            },
        }
    }

    /// View-space point to window/surface-space point.
    pub fn view_to_window(&self, x: f32, y: f32) -> (f32, f32) {
        let t = self.sanitized();
        (x * t.scale_x + t.offset_x, y * t.scale_y + t.offset_y)
    }

    /// Window/surface-space point to view-space point.
    pub fn window_to_view(&self, x: f32, y: f32) -> (f32, f32) {
        let t = self.sanitized();
        ((x - t.offset_x) / t.scale_x, (y - t.offset_y) / t.scale_y)
    }

    pub fn rect_view_to_window(&self, rect: InputRect) -> InputRect {
        let (l, t) = self.view_to_window(rect.left, rect.top);
        let (r, b) = self.view_to_window(rect.right, rect.bottom);
        InputRect::new(l.min(r), t.min(b), l.max(r), t.max(b))
    }

    pub fn rect_window_to_view(&self, rect: InputRect) -> InputRect {
        let (l, t) = self.window_to_view(rect.left, rect.top);
        let (r, b) = self.window_to_view(rect.right, rect.bottom);
        InputRect::new(l.min(r), t.min(b), l.max(r), t.max(b))
    }

    /// Rendered surface size for a view-space window size.
    pub fn surface_size(&self, width: i32, height: i32) -> (usize, usize) {
        let t = self.sanitized();
        let w = (width.max(0) as f32 * t.scale_x).round().max(0.0) as usize;
        let h = (height.max(0) as f32 * t.scale_y).round().max(0.0) as usize;
        (w, h)
    }
}

// ---------------------------------------------------------------------------
// DecorView / content container
// ---------------------------------------------------------------------------

/// Host-side DecorView: a root container whose child is the
/// `android.R.id.content` (`0x01020002`) container that holds the activity's
/// content view.
#[derive(Clone, Debug)]
pub struct DecorView {
    pub view: Value,
    pub content: Value,
}

impl DecorView {
    pub const CONTENT_ID: i32 = ANDROID_CONTENT_ID;

    pub fn root(&self) -> &Value {
        &self.view
    }

    pub fn content_container(&self) -> &Value {
        &self.content
    }
}

/// Build a synthetic DecorView frame tree. When `app_content` is supplied it
/// is added to the content container (reusing its existing LayoutParams, or
/// MATCH_PARENT when it has none).
pub fn build_decor_view(
    vm: &mut Vm,
    app_content: Option<&Value>,
) -> Result<DecorView, String> {
    let decor = new_window_container(vm)?;
    let content = new_window_container(vm)?;
    set_view_id(vm, &content, ANDROID_CONTENT_ID)?;
    add_child(vm, &decor, &content, MATCH_PARENT, MATCH_PARENT)?;
    if let Some(child) = app_content {
        add_child_preserving_lp(vm, &content, child)?;
    }
    Ok(DecorView { view: decor, content })
}

fn new_window_container(vm: &mut Vm) -> Result<Value, String> {
    let cls = "Landroid/widget/LinearLayout;";
    let view = vm.new_object(cls).map_err(|e| e.to_string())?;
    call_checked(
        vm,
        cls,
        "<init>",
        "(Landroid/content/Context;)V",
        &[view.clone(), Value::Null],
    )?;
    Ok(view)
}

fn new_layout_params(vm: &mut Vm, width: i32, height: i32) -> Result<Value, String> {
    let cls = "Landroid/view/ViewGroup$LayoutParams;";
    let lp = vm.new_object(cls).map_err(|e| e.to_string())?;
    call_checked(
        vm,
        cls,
        "<init>",
        "(II)V",
        &[lp.clone(), Value::Int(width), Value::Int(height)],
    )?;
    Ok(lp)
}

fn add_child_with_lp(
    vm: &mut Vm,
    parent: &Value,
    child: &Value,
    lp: Value,
) -> Result<(), String> {
    if let Err(e) = vm.call_method(
        "Landroid/view/View;",
        "setLayoutParams",
        "(Landroid/view/ViewGroup$LayoutParams;)V",
        &[child.clone(), lp.clone()],
    ) {
        let msg = e.to_string();
        if msg.starts_with("unresolved method:") {
            if let Value::Object(o) = child {
                o.borrow_mut().fields.insert("layoutParams".into(), lp);
            }
        } else {
            return Err(msg);
        }
    }
    vm.call_method(
        "Landroid/view/ViewGroup;",
        "addView",
        "(Landroid/view/View;)V",
        &[parent.clone(), child.clone()],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

fn add_child(
    vm: &mut Vm,
    parent: &Value,
    child: &Value,
    width: i32,
    height: i32,
) -> Result<(), String> {
    let lp = new_layout_params(vm, width, height)?;
    add_child_with_lp(vm, parent, child, lp)
}

fn add_child_preserving_lp(vm: &mut Vm, parent: &Value, child: &Value) -> Result<(), String> {
    let child_class = class_of(child)?;
    let existing = call_optional(
        vm,
        &child_class,
        "getLayoutParams",
        "()Landroid/view/ViewGroup$LayoutParams;",
        &[child.clone()],
    )?
    .filter(|v| !matches!(v, Value::Null));
    match existing {
        Some(lp) => add_child_with_lp(vm, parent, child, lp),
        None => add_child(vm, parent, child, MATCH_PARENT, MATCH_PARENT),
    }
}

fn set_view_id(vm: &mut Vm, view: &Value, id: i32) -> Result<(), String> {
    match call_optional(
        vm,
        "Landroid/view/View;",
        "setId",
        "(I)V",
        &[view.clone(), Value::Int(id)],
    )? {
        Some(_) => Ok(()),
        None => {
            if let Value::Object(o) = view {
                o.borrow_mut().fields.insert("id".into(), Value::Int(id));
            }
            Ok(())
        }
    }
}

fn find_view_by_id(
    vm: &mut Vm,
    view: &Value,
    id: i32,
    depth: usize,
) -> Result<Option<Value>, String> {
    if depth > MAX_DEPTH {
        return Ok(None);
    }
    let class = class_of(view)?;
    if read_id(vm, &class, view)? == id {
        return Ok(Some(view.clone()));
    }
    let count = child_count(vm, &class, view)?;
    for i in 0..count {
        if let Some(child) = child_at(vm, &class, view, i)? {
            if let Some(hit) = find_view_by_id(vm, &child, id, depth + 1)? {
                return Ok(Some(hit));
            }
        }
    }
    Ok(None)
}

// ---------------------------------------------------------------------------
// Construction helpers
// ---------------------------------------------------------------------------

/// Host helper for tests and framework stubs: the stub `setBackgroundColor`
/// is a no-op, so the host stores the color in the view's `backgroundColor`
/// field for the renderer to pick up.
pub fn set_view_background_color(view: &Value, argb: i32) {
    if let Value::Object(o) = view {
        o.borrow_mut()
            .fields
            .insert("backgroundColor".into(), Value::Int(argb));
    }
}

/// Host helper matching [`set_view_background_color`] for text color.
pub fn set_view_text_color(view: &Value, argb: i32) {
    if let Value::Object(o) = view {
        o.borrow_mut()
            .fields
            .insert("textColor".into(), Value::Int(argb));
    }
}

fn class_of(value: &Value) -> Result<String, String> {
    match value {
        Value::Object(o) => Ok(o.borrow().class.clone()),
        Value::Null => Err("cannot traverse null view".into()),
        other => Err(format!("cannot traverse non-view value: {other:?}")),
    }
}

fn simple_name(desc: &str) -> String {
    let name = desc
        .strip_prefix('L')
        .unwrap_or(desc)
        .strip_suffix(';')
        .unwrap_or(desc);
    name.rsplit('/').next().unwrap_or(name).to_string()
}

/// Call a method on `class`, treating "method not present on this class or
/// its superclasses" as `None` instead of an error.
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

fn call_checked(
    vm: &mut Vm,
    class: &str,
    name: &str,
    proto: &str,
    args: &[Value],
) -> Result<Option<Value>, String> {
    vm.call_method(class, name, proto, args)
        .map_err(|e| e.to_string())
}

fn value_i32(v: &Value) -> Option<i32> {
    match v {
        Value::Int(i) => Some(*i),
        Value::Long(l) => Some(*l as i32),
        Value::Float(f) => Some(*f as i32),
        Value::Double(d) => Some(*d as i32),
        _ => None,
    }
}

fn float_value(v: &Value) -> Option<f32> {
    match v {
        Value::Int(i) => {
            let plain = *i as f32;
            if (0.0..=1000.0).contains(&plain) {
                Some(plain)
            } else {
                let bits = f32::from_bits(*i as u32);
                bits.is_finite().then_some(bits)
            }
        }
        Value::Long(l) => {
            let plain = *l as f32;
            if (0.0..=1000.0).contains(&plain) {
                Some(plain)
            } else {
                let bits = f32::from_bits(*l as u32);
                bits.is_finite().then_some(bits)
            }
        }
        Value::Float(f) => Some(*f),
        Value::Double(d) => Some(*d as f32),
        _ => None,
    }
}

fn field_short_name(key: &str) -> &str {
    let rest = match key.rsplit_once("->") {
        Some((_, rest)) => rest,
        None => key,
    };
    rest.split(':').next().unwrap_or(rest)
}

fn find_field(obj: &Value, names: &[&str]) -> Option<Value> {
    if let Value::Object(o) = obj {
        let o = o.borrow();
        for name in names {
            for (key, val) in &o.fields {
                if field_short_name(key) == *name {
                    return Some(val.clone());
                }
            }
        }
    }
    None
}

fn argb_to_color(argb: i32) -> Color {
    let v = argb as u32;
    Color::new(
        ((v >> 16) & 0xff) as u8,
        ((v >> 8) & 0xff) as u8,
        (v & 0xff) as u8,
        ((v >> 24) & 0xff) as u8,
    )
}

// ---------------------------------------------------------------------------
// View tree readers
// ---------------------------------------------------------------------------

fn read_id(vm: &mut Vm, class: &str, value: &Value) -> Result<i32, String> {
    if let Some(v) = find_field(value, &["id", "mID"]) {
        if let Some(i) = value_i32(&v) {
            return Ok(i);
        }
    }
    Ok(call_optional(vm, class, "getId", "()I", &[value.clone()])?
        .and_then(|v| value_i32(&v))
        .unwrap_or(0))
}

fn read_visibility(vm: &mut Vm, class: &str, value: &Value) -> Result<i32, String> {
    if let Some(v) = find_field(value, &["visibility", "mVisibility"]) {
        if let Some(i) = value_i32(&v) {
            return Ok(i);
        }
    }
    Ok(call_optional(vm, class, "getVisibility", "()I", &[value.clone()])?
        .and_then(|v| value_i32(&v))
        .unwrap_or(VIEW_VISIBLE))
}

fn read_scroll(vm: &mut Vm, class: &str, value: &Value) -> Result<(i32, i32), String> {
    let x = call_optional(vm, class, "getScrollX", "()I", &[value.clone()])?
        .and_then(|v| value_i32(&v))
        .unwrap_or(0);
    let y = call_optional(vm, class, "getScrollY", "()I", &[value.clone()])?
        .and_then(|v| value_i32(&v))
        .unwrap_or(0);
    Ok((x, y))
}

fn read_padding(vm: &mut Vm, class: &str, value: &Value) -> Result<[i32; 4], String> {
    let getters = [
        "getPaddingLeft",
        "getPaddingTop",
        "getPaddingRight",
        "getPaddingBottom",
    ];
    let fields = ["paddingLeft", "paddingTop", "paddingRight", "paddingBottom"];
    let mut pad = [0i32; 4];
    for i in 0..4 {
        if let Some(v) = find_field(value, &[fields[i]]) {
            if let Some(n) = value_i32(&v) {
                pad[i] = n.max(0);
                continue;
            }
        }
        if let Some(v) = call_optional(vm, class, getters[i], "()I", &[value.clone()])? {
            pad[i] = value_i32(&v).unwrap_or(0).max(0);
        }
    }
    Ok(pad)
}

fn child_count(vm: &mut Vm, class: &str, value: &Value) -> Result<i32, String> {
    Ok(call_optional(vm, class, "getChildCount", "()I", &[value.clone()])?
        .and_then(|v| value_i32(&v))
        .unwrap_or(0)
        .max(0))
}

fn child_at(
    vm: &mut Vm,
    class: &str,
    value: &Value,
    index: i32,
) -> Result<Option<Value>, String> {
    let Some(child) = call_optional(
        vm,
        class,
        "getChildAt",
        "(I)Landroid/view/View;",
        &[value.clone(), Value::Int(index)],
    )? else {
        return Ok(None);
    };
    if matches!(child, Value::Null) {
        Ok(None)
    } else {
        Ok(Some(child))
    }
}

fn read_text(vm: &mut Vm, class: &str, value: &Value) -> Result<Option<String>, String> {
    for proto in ["()Ljava/lang/String;", "()Ljava/lang/CharSequence;"] {
        if let Some(v) = call_optional(vm, class, "getText", proto, &[value.clone()])? {
            return Ok(match v {
                Value::Null => None,
                other => Some(vm.value_text(&other)),
            });
        }
    }
    Ok(None)
}

fn read_text_size(vm: &mut Vm, class: &str, value: &Value) -> Result<f32, String> {
    let size = call_optional(vm, class, "getTextSize", "()F", &[value.clone()])?
        .and_then(|v| float_value(&v))
        .filter(|s| s.is_finite() && *s > 0.0)
        .unwrap_or(14.0);
    Ok(size.clamp(1.0, 256.0))
}

fn read_text_color(vm: &mut Vm, class: &str, value: &Value) -> Result<Color, String> {
    if let Some(v) = find_field(value, &["textColor"]) {
        if let Some(i) = value_i32(&v) {
            return Ok(argb_to_color(i));
        }
    }
    if let Some(v) = call_optional(vm, class, "getCurrentTextColor", "()I", &[value.clone()])? {
        if let Some(i) = value_i32(&v) {
            return Ok(argb_to_color(i));
        }
    }
    Ok(Color::BLACK)
}

fn read_drawable_color(
    vm: &mut Vm,
    class: &str,
    value: &Value,
) -> Result<Option<Color>, String> {
    if let Some(v) = find_field(value, &["color", "mColor"]) {
        if let Some(i) = value_i32(&v) {
            return Ok(Some(argb_to_color(i)));
        }
    }
    if let Some(v) = call_optional(vm, class, "getColor", "()I", &[value.clone()])? {
        if let Some(i) = value_i32(&v) {
            return Ok(Some(argb_to_color(i)));
        }
    }
    Ok(None)
}

fn read_background_color(
    vm: &mut Vm,
    class: &str,
    value: &Value,
) -> Result<Option<Color>, String> {
    if let Some(v) = find_field(value, &["backgroundColor"]) {
        if let Some(i) = value_i32(&v) {
            return Ok(Some(argb_to_color(i)));
        }
    }
    if let Some(v) = find_field(value, &["background"]) {
        match &v {
            Value::Int(i) => return Ok(Some(argb_to_color(*i))),
            Value::Object(o) => {
                let bg_class = o.borrow().class.clone();
                if let Some(c) = read_drawable_color(vm, &bg_class, &v)? {
                    return Ok(Some(c));
                }
            }
            _ => {}
        }
    }
    if let Some(bg) = call_optional(
        vm,
        class,
        "getBackground",
        "()Landroid/graphics/drawable/Drawable;",
        &[value.clone()],
    )? {
        if !matches!(bg, Value::Null) {
            let bg_class = class_of(&bg)?;
            if let Some(c) = read_drawable_color(vm, &bg_class, &bg)? {
                return Ok(Some(c));
            }
        }
    }
    Ok(None)
}

// ---------------------------------------------------------------------------
// Traversal state
// ---------------------------------------------------------------------------

/// One hit-testable visible view rectangle in window coordinates.
#[derive(Clone, Debug, PartialEq)]
pub struct HitTarget {
    /// `TouchDispatcher` target id: the view id when non-zero, otherwise a
    /// synthetic id derived from the preorder layout index.
    pub target: u32,
    pub view_id: i32,
    pub class: String,
    pub depth: usize,
    /// Visible rectangle after scroll and ancestor clipping, in view space.
    pub view_rect: InputRect,
    /// Same rectangle mapped through the root's `WindowTransform`.
    pub window_rect: InputRect,
}

fn intersect(a: InputRect, b: InputRect) -> InputRect {
    InputRect::new(
        a.left.max(b.left),
        a.top.max(b.top),
        a.right.min(b.right),
        a.bottom.min(b.bottom),
    )
}

fn is_empty(rect: InputRect) -> bool {
    rect.right <= rect.left || rect.bottom <= rect.top
}

fn target_for(view_id: i32, index: usize) -> u32 {
    if view_id != 0 {
        view_id as u32
    } else {
        SYNTHETIC_TARGET_BIT | ((index as u32) & 0x7fff_ffff)
    }
}

struct DrawState<'a> {
    nodes: &'a [LayoutNodeInfo],
    cursor: usize,
    canvas: &'a mut Canvas,
}

struct HitState<'a> {
    nodes: &'a [LayoutNodeInfo],
    cursor: usize,
    transform: WindowTransform,
    hits: Vec<HitTarget>,
}

fn skip_descendants(nodes: &[LayoutNodeInfo], cursor: &mut usize, depth: usize) {
    while *cursor < nodes.len() && nodes[*cursor].depth > depth {
        *cursor += 1;
    }
}

fn consume_node<'a>(
    nodes: &'a [LayoutNodeInfo],
    cursor: &mut usize,
    class: &str,
) -> Result<&'a LayoutNodeInfo, String> {
    let index = *cursor;
    let node = nodes
        .get(index)
        .ok_or_else(|| format!("layout missing node at preorder index {index}"))?;
    let simple = simple_name(class);
    if node.class != simple {
        return Err(format!(
            "layout/view mismatch at index {index}: layout {} vs view {}",
            node.class, simple
        ));
    }
    *cursor += 1;
    Ok(node)
}

#[allow(clippy::too_many_arguments)]
fn draw_view(
    vm: &mut Vm,
    value: &Value,
    class: &str,
    offset_x: f32,
    offset_y: f32,
    depth: usize,
    st: &mut DrawState,
) -> Result<(), String> {
    if depth > MAX_DEPTH {
        return Err("view tree too deep".into());
    }
    let visibility = read_visibility(vm, class, value)?;
    if visibility == VIEW_GONE {
        return Ok(());
    }
    let node = consume_node(st.nodes, &mut st.cursor, class)?;
    let node_depth = node.depth;
    if visibility != VIEW_VISIBLE {
        skip_descendants(st.nodes, &mut st.cursor, node_depth);
        return Ok(());
    }

    let ax = node.left as f32 + offset_x;
    let ay = node.top as f32 + offset_y;
    let w = node.width as f32;
    let h = node.height as f32;
    let rect = SkRect::new(ax, ay, w, h);

    st.canvas.save();
    if w > 0.0 && h > 0.0 {
        st.canvas.clip_rect(rect);
        if let Some(color) = read_background_color(vm, class, value)? {
            if color.a > 0 {
                st.canvas.draw_rect(rect, &Paint::fill(color));
            }
        }
        if let Some(text) = read_text(vm, class, value)? {
            if !text.is_empty() {
                let size = read_text_size(vm, class, value)?;
                let scale = (size / 7.0).clamp(0.5, 64.0);
                let color = read_text_color(vm, class, value)?;
                let pad = read_padding(vm, class, value)?;
                st.canvas.draw_text(
                    &text,
                    ax + pad[0] as f32,
                    ay + pad[1] as f32,
                    scale,
                    &Paint::fill(color),
                );
            }
        }
    }

    let (scroll_x, scroll_y) = read_scroll(vm, class, value)?;
    let child_off_x = offset_x - scroll_x as f32;
    let child_off_y = offset_y - scroll_y as f32;
    let count = child_count(vm, class, value)?;
    for i in 0..count {
        if let Some(child) = child_at(vm, class, value, i)? {
            let child_class = class_of(&child)?;
            draw_view(
                vm,
                &child,
                &child_class,
                child_off_x,
                child_off_y,
                depth + 1,
                st,
            )?;
        }
    }
    st.canvas.restore();
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn collect_hits(
    vm: &mut Vm,
    value: &Value,
    class: &str,
    offset_x: f32,
    offset_y: f32,
    clip: InputRect,
    depth: usize,
    st: &mut HitState,
) -> Result<(), String> {
    if depth > MAX_DEPTH {
        return Err("view tree too deep".into());
    }
    let visibility = read_visibility(vm, class, value)?;
    if visibility == VIEW_GONE {
        return Ok(());
    }
    let index = st.cursor;
    let node = consume_node(st.nodes, &mut st.cursor, class)?.clone();
    if visibility != VIEW_VISIBLE {
        skip_descendants(st.nodes, &mut st.cursor, node.depth);
        return Ok(());
    }

    let left = node.left as f32 + offset_x;
    let top = node.top as f32 + offset_y;
    let right = left + node.width as f32;
    let bottom = top + node.height as f32;
    let visual = InputRect::new(left, top, right, bottom);
    let visible = intersect(clip, visual);
    if is_empty(visible) {
        skip_descendants(st.nodes, &mut st.cursor, node.depth);
        return Ok(());
    }
    let view_id = read_id(vm, class, value)?;
    let target = target_for(view_id, index);
    st.hits.push(HitTarget {
        target,
        view_id,
        class: simple_name(class),
        depth: node.depth,
        view_rect: visible,
        window_rect: st.transform.rect_view_to_window(visible),
    });

    let (scroll_x, scroll_y) = read_scroll(vm, class, value)?;
    let child_off_x = offset_x - scroll_x as f32;
    let child_off_y = offset_y - scroll_y as f32;
    let count = child_count(vm, class, value)?;
    for i in 0..count {
        if let Some(child) = child_at(vm, class, value, i)? {
            let child_class = class_of(&child)?;
            collect_hits(
                vm,
                &child,
                &child_class,
                child_off_x,
                child_off_y,
                visible,
                depth + 1,
                st,
            )?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// ViewRootImpl
// ---------------------------------------------------------------------------

/// A window's `ViewRootImpl` host state: DecorView/content container, window
/// size and transform, attach/detach state, traversal request flags, last
/// layout result and render counters.
#[derive(Clone, Debug)]
pub struct ViewRootImpl {
    decor: Option<Value>,
    content_container: Option<Value>,
    content: Option<Value>,
    width: i32,
    height: i32,
    transform: WindowTransform,
    attached: bool,
    layout_requested: bool,
    invalidate_requested: bool,
    layout: Option<LayoutResult>,
    window_background: Option<Color>,
    draw_count: u64,
    layout_count: u64,
}

impl ViewRootImpl {
    pub fn new(width: i32, height: i32) -> Self {
        ViewRootImpl {
            decor: None,
            content_container: None,
            content: None,
            width: width.max(0),
            height: height.max(0),
            transform: WindowTransform::identity(),
            attached: false,
            layout_requested: true,
            invalidate_requested: true,
            layout: None,
            window_background: None,
            draw_count: 0,
            layout_count: 0,
        }
    }

    pub fn width(&self) -> i32 {
        self.width
    }

    pub fn height(&self) -> i32 {
        self.height
    }

    pub fn size(&self) -> (i32, i32) {
        (self.width, self.height)
    }

    pub fn set_size(&mut self, width: i32, height: i32) {
        let width = width.max(0);
        let height = height.max(0);
        if width != self.width || height != self.height {
            self.width = width;
            self.height = height;
            self.request_layout();
        }
    }

    pub fn transform(&self) -> WindowTransform {
        self.transform
    }

    pub fn set_transform(&mut self, transform: WindowTransform) {
        let next = transform.sanitized();
        if next != self.transform {
            self.transform = next;
            self.invalidate();
        }
    }

    pub fn window_background(&self) -> Option<Color> {
        self.window_background
    }

    pub fn set_window_background(&mut self, color: Option<Color>) {
        if color != self.window_background {
            self.window_background = color;
            self.invalidate();
        }
    }

    // -- DecorView / content ------------------------------------------------

    /// Effective root view used for measure/layout/draw.
    pub fn root_view(&self) -> Option<&Value> {
        self.decor
            .as_ref()
            .or(self.content_container.as_ref())
            .or(self.content.as_ref())
    }

    /// The root DecorView (or raw root when `attach_root` was used).
    pub fn decor_view(&self) -> Option<&Value> {
        self.decor.as_ref()
    }

    /// The container that carries `android.R.id.content` (`0x01020002`).
    pub fn content_container(&self) -> Option<&Value> {
        self.content_container.as_ref()
    }

    /// The application content view supplied by the activity.
    pub fn content_view(&self) -> Option<&Value> {
        self.content.as_ref()
    }

    pub fn is_attached(&self) -> bool {
        self.attached
    }

    /// Build a DecorView/content container around `content` and attach it.
    /// Returns the DecorView root value.
    pub fn attach_content(&mut self, vm: &mut Vm, content: Value) -> Result<Value, String> {
        let decor = build_decor_view(vm, Some(&content))?;
        let root = decor.view.clone();
        self.decor = Some(decor.view);
        self.content_container = Some(decor.content);
        self.content = Some(content);
        self.attach(vm)?;
        Ok(root)
    }

    /// Attach an already-built DecorView/content pair.
    pub fn attach_decor(&mut self, vm: &mut Vm, decor: DecorView) -> Result<(), String> {
        self.decor = Some(decor.view);
        self.content_container = Some(decor.content);
        self.content = None;
        self.attach(vm)
    }

    /// Attach an existing raw view tree without wrapping it in a new
    /// DecorView. If the tree contains a view with `android.R.id.content`,
    /// it is recorded as the content container.
    pub fn attach_root(&mut self, vm: &mut Vm, root: Value) -> Result<(), String> {
        let content = find_view_by_id(vm, &root, ANDROID_CONTENT_ID, 0)?;
        self.content_container = content;
        self.content = None;
        self.decor = Some(root);
        self.attach(vm)
    }

    /// Mark the root attached, dispatch `onAttachedToWindow` to the tree and
    /// request a layout + draw.
    pub fn attach(&mut self, vm: &mut Vm) -> Result<(), String> {
        let Some(root) = self.root_view().cloned() else {
            return Err("ViewRoot has no view tree; call attach_content or attach_root first".into());
        };
        if self.attached {
            return Ok(());
        }
        self.attached = true;
        let class = class_of(&root)?;
        dispatch_lifecycle(vm, &root, &class, "onAttachedToWindow", 0)?;
        self.request_layout();
        Ok(())
    }

    /// Detach the tree, dispatch `onDetachedFromWindow` (when the stub
    /// provides it) and drop the cached layout.
    pub fn detach(&mut self, vm: &mut Vm) -> Result<(), String> {
        if let Some(root) = self.root_view().cloned() {
            let class = class_of(&root)?;
            dispatch_lifecycle(vm, &root, &class, "onDetachedFromWindow", 0)?;
        }
        self.attached = false;
        self.layout = None;
        self.layout_requested = false;
        self.invalidate_requested = false;
        Ok(())
    }

    /// Replace the activity content inside the existing content container.
    pub fn set_content_view(&mut self, vm: &mut Vm, content: Value) -> Result<(), String> {
        let Some(container) = self.content_container.clone() else {
            let _ = self.attach_content(vm, content)?;
            return Ok(());
        };
        if let Some(old) = self.content.clone() {
            let _ = call_optional(
                vm,
                "Landroid/view/ViewGroup;",
                "removeView",
                "(Landroid/view/View;)V",
                &[container.clone(), old],
            )?;
        }
        add_child_preserving_lp(vm, &container, &content)?;
        self.content = Some(content);
        self.request_layout();
        Ok(())
    }

    // -- Request flags ------------------------------------------------------

    /// Mark the window as needing a new measure/layout (and draw) pass.
    pub fn request_layout(&mut self) {
        self.layout_requested = true;
        self.invalidate_requested = true;
    }

    /// Mark the window as needing a new draw only.
    pub fn invalidate(&mut self) {
        self.invalidate_requested = true;
    }

    pub fn layout_requested(&self) -> bool {
        self.layout_requested
    }

    pub fn invalidate_requested(&self) -> bool {
        self.invalidate_requested
    }

    pub fn needs_traversal(&self) -> bool {
        self.layout_requested || self.invalidate_requested
    }

    pub fn take_layout_request(&mut self) -> bool {
        std::mem::replace(&mut self.layout_requested, false)
    }

    pub fn take_invalidate_request(&mut self) -> bool {
        std::mem::replace(&mut self.invalidate_requested, false)
    }

    pub fn clear_requests(&mut self) {
        self.layout_requested = false;
        self.invalidate_requested = false;
    }

    pub fn layout_count(&self) -> u64 {
        self.layout_count
    }

    pub fn draw_count(&self) -> u64 {
        self.draw_count
    }

    // -- Measure/layout -----------------------------------------------------

    pub fn last_layout(&self) -> Option<&LayoutResult> {
        self.layout.as_ref()
    }

    /// Run a full measure/layout pass now and store the result.
    pub fn perform_layout(&mut self, vm: &mut Vm) -> Result<(), String> {
        let Some(root) = self.root_view().cloned() else {
            return Err("ViewRoot has no view tree".into());
        };
        let result = measure::measure_nodes(vm, &root, self.width, self.height)?;
        self.layout = Some(result);
        self.layout_requested = false;
        self.layout_count += 1;
        Ok(())
    }

    /// Run measure/layout only when a layout request or no layout exists.
    pub fn traverse(&mut self, vm: &mut Vm) -> Result<(), String> {
        if !self.attached {
            return Err("ViewRoot is detached".into());
        }
        if self.layout_requested || self.layout.is_none() {
            self.perform_layout(vm)?;
        }
        Ok(())
    }

    // -- Draw ---------------------------------------------------------------

    fn render_canvas(&mut self, vm: &mut Vm) -> Result<Canvas, String> {
        let layout = self
            .layout
            .clone()
            .ok_or_else(|| "ViewRoot has no layout; call traverse first".to_string())?;
        let (cw, ch) = self.transform.surface_size(self.width, self.height);
        let mut canvas = match self.window_background {
            Some(color) => Canvas::with_color(cw, ch, color),
            None => Canvas::new(cw, ch),
        };
        let t = self.transform.sanitized();
        canvas.translate(t.offset_x, t.offset_y);
        canvas.scale(t.scale_x, t.scale_y);

        let root = self
            .root_view()
            .cloned()
            .ok_or_else(|| "ViewRoot has no view tree".to_string())?;
        let class = class_of(&root)?;
        let mut st = DrawState {
            nodes: &layout.nodes,
            cursor: 0,
            canvas: &mut canvas,
        };
        draw_view(vm, &root, &class, 0.0, 0.0, 0, &mut st)?;
        let _ = st.cursor;
        Ok(canvas)
    }

    /// Traverse (if needed) and draw the window into a fresh `ui_skia::Canvas`.
    /// Clears the invalidate request and increments the draw counter.
    pub fn draw(&mut self, vm: &mut Vm) -> Result<Canvas, String> {
        self.traverse(vm)?;
        let canvas = self.render_canvas(vm)?;
        self.invalidate_requested = false;
        self.draw_count += 1;
        Ok(canvas)
    }

    /// Traverse and draw, returning straight-alpha RGBA8888 bytes.
    pub fn render_rgba(&mut self, vm: &mut Vm) -> Result<Vec<u8>, String> {
        Ok(self.draw(vm)?.to_rgba())
    }

    /// Traverse and draw, returning an 8-bit RGB PNG.
    pub fn render_png(&mut self, vm: &mut Vm) -> Result<Vec<u8>, String> {
        Ok(self.draw(vm)?.to_png())
    }

    // -- Hit testing and input ---------------------------------------------

    /// Build the current list of visible, clipped hit regions in both view and
    /// window space. Order matches draw order (parents before children), so
    /// reverse iteration selects the topmost view.
    pub fn hit_regions(&mut self, vm: &mut Vm) -> Result<Vec<HitTarget>, String> {
        self.traverse(vm)?;
        let layout = self
            .layout
            .clone()
            .ok_or_else(|| "ViewRoot has no layout".to_string())?;
        let root = self
            .root_view()
            .cloned()
            .ok_or_else(|| "ViewRoot has no view tree".to_string())?;
        let class = class_of(&root)?;
        let window_clip = InputRect::new(0.0, 0.0, self.width as f32, self.height as f32);
        let mut st = HitState {
            nodes: &layout.nodes,
            cursor: 0,
            transform: self.transform.sanitized(),
            hits: Vec::new(),
        };
        collect_hits(
            vm,
            &root,
            &class,
            0.0,
            0.0,
            window_clip,
            0,
            &mut st,
        )?;
        Ok(st.hits)
    }

    /// Hit-test a point in view-space coordinates.
    pub fn hit_test(&mut self, vm: &mut Vm, x: f32, y: f32) -> Result<Option<HitTarget>, String> {
        let regions = self.hit_regions(vm)?;
        Ok(regions
            .into_iter()
            .rev()
            .find(|h| h.view_rect.contains(x, y)))
    }

    /// Hit-test a point in window/surface coordinates (after `WindowTransform`).
    pub fn hit_test_window(
        &mut self,
        vm: &mut Vm,
        x: f32,
        y: f32,
    ) -> Result<Option<HitTarget>, String> {
        let (vx, vy) = self.transform.window_to_view(x, y);
        self.hit_test(vm, vx, vy)
    }

    /// Replace the dispatcher's region list with the window-space rectangles
    /// of the current view tree. Returns the number of regions installed.
    pub fn sync_touch_dispatcher(
        &mut self,
        vm: &mut Vm,
        dispatcher: &mut TouchDispatcher,
    ) -> Result<usize, String> {
        let regions = self.hit_regions(vm)?;
        dispatcher.set_regions(
            regions
                .iter()
                .map(|h| (h.target, h.window_rect))
                .collect(),
        );
        Ok(regions.len())
    }

    /// Sync the current hit regions and dispatch one window-space event.
    pub fn dispatch_touch(
        &mut self,
        vm: &mut Vm,
        dispatcher: &mut TouchDispatcher,
        event: MotionEvent,
    ) -> Result<DispatchResult, String> {
        self.sync_touch_dispatcher(vm, dispatcher)?;
        Ok(dispatcher.dispatch(event))
    }
}

fn dispatch_lifecycle(
    vm: &mut Vm,
    value: &Value,
    class: &str,
    method: &str,
    depth: usize,
) -> Result<(), String> {
    if depth > MAX_DEPTH {
        return Ok(());
    }
    let _ = call_optional(vm, class, method, "()V", &[value.clone()])?;
    let count = child_count(vm, class, value)?;
    for i in 0..count {
        if let Some(child) = child_at(vm, class, value, i)? {
            let child_class = class_of(&child)?;
            dispatch_lifecycle(vm, &child, &child_class, method, depth + 1)?;
        }
    }
    Ok(())
}
