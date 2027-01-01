// SPDX-License-Identifier: GPL-3.0-or-later
//! Heuristic measure/layout pass for the stub View tree.

use crate::vm::{Value, Vm};

const MAX_DEPTH: usize = 128;
const VISIBILITY_GONE: i32 = 8;
const ORIENTATION_HORIZONTAL: i32 = 0;

const MATCH_PARENT: i32 = -1;
const WRAP_CONTENT: i32 = -2;

const MEASURE_SPEC_EXACTLY: i32 = 1_073_741_824;
const MEASURE_SPEC_AT_MOST: i32 = i32::MIN;
const MEASURE_SPEC_SIZE_MASK: i32 = 0x3fffffff;

fn make_measure_spec(size: i32, mode: i32) -> i32 {
    (size.max(0) & MEASURE_SPEC_SIZE_MASK) | mode
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LayoutNodeInfo {
    pub class: String,
    pub id: i32,
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
    pub depth: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LayoutResult {
    pub root: Rect,
    pub nodes: Vec<LayoutNodeInfo>,
}

#[derive(Clone, Debug)]
struct Lp {
    width: i32,
    height: i32,
    left_margin: i32,
    top_margin: i32,
    right_margin: i32,
    bottom_margin: i32,
    weight: f32,
}

impl Default for Lp {
    fn default() -> Self {
        Lp {
            width: WRAP_CONTENT,
            height: WRAP_CONTENT,
            left_margin: 0,
            top_margin: 0,
            right_margin: 0,
            bottom_margin: 0,
            weight: 0.0,
        }
    }
}

struct Measured {
    value: Value,
    class: String,
    id: i32,
    lp: Lp,
    padding: [i32; 4],
    is_linear: bool,
    horizontal: bool,
    width: i32,
    height: i32,
    children: Vec<Measured>,
}

/// True when the concrete class (or an application superclass below the stub
/// framework) declares its own `name`+`proto`. Framework stubs like TextView
/// declare empty onMeasure/onLayout placeholders, so the heuristic stays in
/// charge there.
fn class_overrides(vm: &Vm, class_desc: &str, name: &str, proto: &str) -> bool {
    let mut cur = Some(class_desc.to_string());
    let mut guard = 0;
    while let Some(c) = cur {
        guard += 1;
        if guard > 64 {
            break;
        }
        if !c.starts_with('L')
            || c.starts_with("Landroid/")
            || c.starts_with("Ljava/")
            || c.starts_with("Ljavax/")
            || c.starts_with("Ldalvik/")
        {
            return false;
        }
        if vm
            .reflect_declared_methods(&c)
            .iter()
            .any(|m| m.name == name && m.proto == proto)
        {
            return true;
        }
        cur = vm.reflect_superclass(&c);
    }
    false
}

fn measure_spec_for(dimension: i32, force: Option<i32>, available: i32) -> i32 {
    if let Some(forced) = force {
        return make_measure_spec(forced, MEASURE_SPEC_EXACTLY);
    }
    if dimension >= 0 {
        make_measure_spec(dimension, MEASURE_SPEC_EXACTLY)
    } else if dimension == MATCH_PARENT {
        make_measure_spec(available, MEASURE_SPEC_EXACTLY)
    } else {
        make_measure_spec(available, MEASURE_SPEC_AT_MOST)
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

fn class_of(value: &Value) -> Result<String, String> {
    match value {
        Value::Object(o) => Ok(o.borrow().class.clone()),
        Value::Null => Err("cannot measure null view".into()),
        other => Err(format!("cannot measure non-view value: {other:?}")),
    }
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

fn value_i32(v: &Value) -> Option<i32> {
    match v {
        Value::Int(i) => Some(*i),
        Value::Long(l) => Some(*l as i32),
        Value::Float(f) => Some(*f as i32),
        Value::Double(d) => Some(*d as i32),
        _ => None,
    }
}

fn value_f32(v: &Value) -> Option<f32> {
    match v {
        Value::Int(i) => Some(*i as f32),
        Value::Long(l) => Some(*l as f32),
        Value::Float(f) => Some(*f),
        Value::Double(d) => Some(*d as f32),
        _ => None,
    }
}

/// Some stub float getters surface their raw IEEE bits as `Value::Int`.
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
        other => value_f32(other),
    }
}

/// The readable tail of a stored field key: both plain names ("weight") and
/// interpreter keys ("Landroid/view/ViewGroup$LayoutParams;->width:I") resolve.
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

fn read_lp(vm: &mut Vm, value: &Value, class_desc: &str) -> Result<Lp, String> {
    let mut lp = Lp::default();
    let params = call_optional(
        vm,
        class_desc,
        "getLayoutParams",
        "()Landroid/view/ViewGroup$LayoutParams;",
        &[value.clone()],
    )?
    .filter(|v| !matches!(v, Value::Null));
    match params {
        Some(p) => {
            if let Some(w) = find_field(&p, &["width"]).and_then(|v| value_i32(&v)) {
                lp.width = w;
            }
            if let Some(h) = find_field(&p, &["height"]).and_then(|v| value_i32(&v)) {
                lp.height = h;
            }
            lp.left_margin = find_field(&p, &["leftMargin", "marginLeft"])
                .and_then(|v| value_i32(&v))
                .unwrap_or(0);
            lp.top_margin = find_field(&p, &["topMargin", "marginTop"])
                .and_then(|v| value_i32(&v))
                .unwrap_or(0);
            lp.right_margin = find_field(&p, &["rightMargin", "marginRight"])
                .and_then(|v| value_i32(&v))
                .unwrap_or(0);
            lp.bottom_margin = find_field(&p, &["bottomMargin", "marginBottom"])
                .and_then(|v| value_i32(&v))
                .unwrap_or(0);
            lp.weight = find_field(&p, &["weight", "layoutWeight"])
                .and_then(|v| value_f32(&v))
                .unwrap_or(0.0);
        }
        None => {
            if let Some(w) = find_field(value, &["layoutWidth"]).and_then(|v| value_i32(&v)) {
                lp.width = w;
            }
            if let Some(h) = find_field(value, &["layoutHeight"]).and_then(|v| value_i32(&v)) {
                lp.height = h;
            }
            lp.left_margin = find_field(value, &["marginLeft"])
                .and_then(|v| value_i32(&v))
                .unwrap_or(0);
            lp.top_margin = find_field(value, &["marginTop"])
                .and_then(|v| value_i32(&v))
                .unwrap_or(0);
            lp.right_margin = find_field(value, &["marginRight"])
                .and_then(|v| value_i32(&v))
                .unwrap_or(0);
            lp.bottom_margin = find_field(value, &["marginBottom"])
                .and_then(|v| value_i32(&v))
                .unwrap_or(0);
            lp.weight = find_field(value, &["layoutWeight"])
                .and_then(|v| value_f32(&v))
                .unwrap_or(0.0);
        }
    }
    Ok(lp)
}

fn read_padding(vm: &mut Vm, class_desc: &str, value: &Value) -> Result<[i32; 4], String> {
    let getters = [
        "getPaddingLeft",
        "getPaddingTop",
        "getPaddingRight",
        "getPaddingBottom",
    ];
    let fields = ["paddingLeft", "paddingTop", "paddingRight", "paddingBottom"];
    let mut pad = [0i32; 4];
    for i in 0..4 {
        // Direct fields win over the stub's constant-zero getters, mirroring
        // the inflater's padding fallback.
        if let Some(v) = find_field(value, &[fields[i]]) {
            pad[i] = value_i32(&v).unwrap_or(0);
            continue;
        }
        if let Some(v) = call_optional(vm, class_desc, getters[i], "()I", &[value.clone()])? {
            pad[i] = value_i32(&v).unwrap_or(0);
        }
    }
    Ok(pad.map(|v| v.max(0)))
}

fn read_orientation(vm: &mut Vm, class_desc: &str, value: &Value) -> Result<(bool, bool), String> {
    match call_optional(vm, class_desc, "getOrientation", "()I", &[value.clone()])? {
        Some(v) => Ok((true, value_i32(&v).unwrap_or(1) == ORIENTATION_HORIZONTAL)),
        None => Ok((false, false)),
    }
}

fn read_visibility(vm: &mut Vm, class_desc: &str, value: &Value) -> Result<i32, String> {
    Ok(call_optional(vm, class_desc, "getVisibility", "()I", &[value.clone()])?
        .and_then(|v| value_i32(&v))
        .unwrap_or(0))
}

fn intrinsic_text(
    vm: &mut Vm,
    class_desc: &str,
    value: &Value,
) -> Result<Option<(i32, i32)>, String> {
    let mut text = match call_optional(
        vm,
        class_desc,
        "getText",
        "()Ljava/lang/String;",
        &[value.clone()],
    )? {
        Some(Value::Null) => return Ok(None),
        Some(v) => vm.value_text(&v),
        None => match call_optional(
            vm,
            class_desc,
            "getText",
            "()Ljava/lang/CharSequence;",
            &[value.clone()],
        )? {
            Some(Value::Null) | None => return Ok(None),
            Some(v) => vm.value_text(&v),
        },
    };
    if text.is_empty() {
        text.clear();
    }
    let size = call_optional(vm, class_desc, "getTextSize", "()F", &[value.clone()])?
        .and_then(|v| float_value(&v))
        .filter(|s| s.is_finite() && *s > 0.0)
        .map(|s| s.clamp(1.0, 256.0))
        .unwrap_or(14.0);
    let char_w = (size * 0.6).round().max(1.0) as i32;
    let line_h = (size * 1.4).round().max(1.0) as i32;
    let chars = text.chars().count().min(1_000_000) as i32;
    Ok(Some((chars.saturating_mul(char_w), line_h)))
}

fn child_avail(inner: i32, margin_a: i32, margin_b: i32) -> i32 {
    (inner - margin_a - margin_b).max(0)
}

fn measure_node(
    vm: &mut Vm,
    value: &Value,
    avail_w: i32,
    avail_h: i32,
    force_w: Option<i32>,
    force_h: Option<i32>,
    depth: usize,
) -> Result<Measured, String> {
    if depth > MAX_DEPTH {
        return Err("view tree too deep".into());
    }
    let class_desc = class_of(value)?;
    let id = call_optional(vm, &class_desc, "getId", "()I", &[value.clone()])?
        .and_then(|v| value_i32(&v))
        .unwrap_or(0);
    let lp = read_lp(vm, value, &class_desc)?;
    let padding = read_padding(vm, &class_desc, value)?;
    let (is_linear, horizontal) = read_orientation(vm, &class_desc, value)?;
    let avail_w = avail_w.max(0);
    let avail_h = avail_h.max(0);

    let known_w = force_w.or(match lp.width {
        w if w >= 0 => Some(w),
        MATCH_PARENT => Some(avail_w),
        _ => None,
    });
    let known_h = force_h.or(match lp.height {
        h if h >= 0 => Some(h),
        MATCH_PARENT => Some(avail_h),
        _ => None,
    });
    let inner_w = (known_w.unwrap_or(avail_w) - padding[0] - padding[2]).max(0);
    let inner_h = (known_h.unwrap_or(avail_h) - padding[1] - padding[3]).max(0);

    let mut child_values: Vec<(Value, Lp)> = Vec::new();
    if let Some(count) = call_optional(vm, &class_desc, "getChildCount", "()I", &[value.clone()])?
    {
        let count = value_i32(&count).unwrap_or(0).max(0);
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
            let child_class = match &child {
                Value::Object(o) => o.borrow().class.clone(),
                _ => continue,
            };
            if read_visibility(vm, &child_class, &child)? == VISIBILITY_GONE {
                continue;
            }
            let child_lp = read_lp(vm, &child, &child_class)?;
            child_values.push((child, child_lp));
        }
    }

    let mut children: Vec<Measured> = Vec::with_capacity(child_values.len());
    for (child, child_lp) in &child_values {
        let cw = child_avail(inner_w, child_lp.left_margin, child_lp.right_margin);
        let ch = child_avail(inner_h, child_lp.top_margin, child_lp.bottom_margin);
        children.push(measure_node(vm, child, cw, ch, None, None, depth + 1)?);
    }

    if is_linear && !children.is_empty() {
        if horizontal {
            if let Some(axis_total) = known_w {
                let content = (axis_total - padding[0] - padding[2]).max(0);
                distribute_weights(
                    vm,
                    &mut children,
                    &child_values,
                    content,
                    inner_w,
                    inner_h,
                    padding,
                    depth,
                    true,
                )?;
            }
        } else if let Some(axis_total) = known_h {
            let content = (axis_total - padding[1] - padding[3]).max(0);
            distribute_weights(
                vm,
                &mut children,
                &child_values,
                content,
                inner_w,
                inner_h,
                padding,
                depth,
                false,
            )?;
        }
    }

    let (intr_w, intr_h) = if children.is_empty() {
        intrinsic_text(vm, &class_desc, value)?.unwrap_or((0, 0))
    } else {
        (0, 0)
    };

    let contrib_w = |c: &Measured| {
        let filled = c.lp.width == MATCH_PARENT && !children.is_empty();
        (if filled { 0 } else { c.width }) + c.lp.left_margin + c.lp.right_margin
    };
    let contrib_h = |c: &Measured| {
        let filled = c.lp.height == MATCH_PARENT && !children.is_empty();
        (if filled { 0 } else { c.height }) + c.lp.top_margin + c.lp.bottom_margin
    };

    let (wrap_w, wrap_h) = if children.is_empty() {
        (intr_w, intr_h)
    } else if is_linear && horizontal {
        (
            children.iter().map(contrib_w).sum::<i32>(),
            children.iter().map(contrib_h).max().unwrap_or(0),
        )
    } else if is_linear {
        (
            children.iter().map(contrib_w).max().unwrap_or(0),
            children.iter().map(contrib_h).sum::<i32>(),
        )
    } else {
        (
            children.iter().map(contrib_w).max().unwrap_or(0),
            children.iter().map(contrib_h).max().unwrap_or(0),
        )
    };
    let wrap_w = (wrap_w + padding[0] + padding[2]).min(avail_w).max(0);
    let wrap_h = (wrap_h + padding[1] + padding[3]).min(avail_h).max(0);

    let mut width = force_w.or(known_w).unwrap_or(wrap_w).max(0);
    let mut height = force_h.or(known_h).unwrap_or(wrap_h).max(0);

    // Drive the real View.measure()/onMeasure() callback. Stub views keep
    // their heuristic size (and have it published through
    // setMeasuredDimension); application subclasses that override onMeasure
    // report their own measured dimensions.
    let width_spec = measure_spec_for(lp.width, force_w, avail_w);
    let height_spec = measure_spec_for(lp.height, force_h, avail_h);
    let _ = call_optional(
        vm,
        &class_desc,
        "measure",
        "(II)V",
        &[value.clone(), Value::Int(width_spec), Value::Int(height_spec)],
    )?;
    if class_overrides(vm, &class_desc, "onMeasure", "(II)V") {
        let measured_w = call_optional(
            vm,
            &class_desc,
            "getMeasuredWidth",
            "()I",
            &[value.clone()],
        )?
        .and_then(|v| value_i32(&v));
        let measured_h = call_optional(
            vm,
            &class_desc,
            "getMeasuredHeight",
            "()I",
            &[value.clone()],
        )?
        .and_then(|v| value_i32(&v));
        if let Some(w) = measured_w {
            if w > 0 {
                width = w;
            }
        }
        if let Some(h) = measured_h {
            if h > 0 {
                height = h;
            }
        }
    } else {
        let _ = call_optional(
            vm,
            &class_desc,
            "setMeasuredDimension",
            "(II)V",
            &[value.clone(), Value::Int(width), Value::Int(height)],
        )?;
    }

    // A MATCH_PARENT child of a WRAP_CONTENT parent was measured against the
    // parent's available area; tighten it to the parent's final size.
    for (i, child) in children.iter_mut().enumerate() {
        let clp = child.lp.clone();
        let mut need_w = None;
        let mut need_h = None;
        if clp.width == MATCH_PARENT {
            let w = (width - padding[0] - padding[2] - clp.left_margin - clp.right_margin)
                .max(0);
            if w != child.width {
                need_w = Some(w);
            }
        }
        if clp.height == MATCH_PARENT {
            let h = (height - padding[1] - padding[3] - clp.top_margin - clp.bottom_margin)
                .max(0);
            if h != child.height {
                need_h = Some(h);
            }
        }
        if need_w.is_some() || need_h.is_some() {
            let cv = &child_values[i].0;
            let cw = child_avail(inner_w, clp.left_margin, clp.right_margin);
            let ch = child_avail(inner_h, clp.top_margin, clp.bottom_margin);
            let fw = need_w.or(Some(child.width));
            let fh = need_h.or(Some(child.height));
            *child = measure_node(vm, cv, cw, ch, fw, fh, depth + 1)?;
        }
    }

    Ok(Measured {
        value: value.clone(),
        class: simple_name(&class_desc),
        id,
        lp,
        padding,
        is_linear,
        horizontal,
        width,
        height,
        children,
    })
}

#[allow(clippy::too_many_arguments)]
fn distribute_weights(
    vm: &mut Vm,
    children: &mut [Measured],
    child_values: &[(Value, Lp)],
    content_axis: i32,
    inner_w: i32,
    inner_h: i32,
    _padding: [i32; 4],
    depth: usize,
    horizontal: bool,
) -> Result<(), String> {
    let mut base_sum = 0i32;
    let mut total_weight = 0.0f32;
    for child in children.iter() {
        let clp = &child.lp;
        let along_lp = if horizontal { clp.width } else { clp.height };
        let base = if clp.weight > 0.0 {
            if along_lp > 0 {
                along_lp
            } else {
                0
            }
        } else {
            if horizontal {
                child.width
            } else {
                child.height
            }
        };
        let margin_sum = if horizontal {
            clp.left_margin + clp.right_margin
        } else {
            clp.top_margin + clp.bottom_margin
        };
        base_sum += base + margin_sum;
        if clp.weight > 0.0 {
            total_weight += clp.weight;
        }
    }
    let remaining = content_axis - base_sum;
    if total_weight <= 0.0 || remaining <= 0 {
        return Ok(());
    }
    for (i, child) in children.iter_mut().enumerate() {
        let clp = child.lp.clone();
        if clp.weight <= 0.0 {
            continue;
        }
        let share = (remaining as f32 * clp.weight / total_weight).round() as i32;
        let along_lp = if horizontal { clp.width } else { clp.height };
        let base = if along_lp > 0 { along_lp } else { 0 };
        let final_axis = (base + share).max(0);
        let cw = child_avail(inner_w, clp.left_margin, clp.right_margin);
        let ch = child_avail(inner_h, clp.top_margin, clp.bottom_margin);
        let (fw, fh) = if horizontal {
            (Some(final_axis), Some(child.height))
        } else {
            (Some(child.width), Some(final_axis))
        };
        let cv = &child_values[i].0;
        *child = measure_node(vm, cv, cw, ch, fw, fh, depth + 1)?;
    }
    Ok(())
}

fn call_i32(
    vm: &mut Vm,
    class_desc: &str,
    value: &Value,
    getter: &str,
) -> Result<Option<i32>, String> {
    Ok(
        call_optional(vm, class_desc, getter, "()I", &[value.clone()])?
            .and_then(|v| value_i32(&v)),
    )
}

fn read_layout_rect(
    vm: &mut Vm,
    class_desc: &str,
    value: &Value,
) -> Result<(i32, i32, i32, i32), String> {
    let left = call_i32(vm, class_desc, value, "getLeft")?.unwrap_or(0);
    let top = call_i32(vm, class_desc, value, "getTop")?.unwrap_or(0);
    let width = call_i32(vm, class_desc, value, "getWidth")?.unwrap_or(0);
    let height = call_i32(vm, class_desc, value, "getHeight")?.unwrap_or(0);
    Ok((left, top, width, height))
}

fn heuristic_child_positions(node: &Measured) -> Vec<(i32, i32)> {
    let pad_l = node.padding[0];
    let pad_t = node.padding[1];
    let mut positions = Vec::with_capacity(node.children.len());
    if node.is_linear && node.horizontal {
        let mut cursor = pad_l;
        for child in &node.children {
            let cx = cursor + child.lp.left_margin;
            let cy = pad_t + child.lp.top_margin;
            positions.push((cx, cy));
            cursor = cx + child.width + child.lp.right_margin;
        }
    } else if node.is_linear {
        let mut cursor = pad_t;
        for child in &node.children {
            let cx = pad_l + child.lp.left_margin;
            let cy = cursor + child.lp.top_margin;
            positions.push((cx, cy));
            cursor = cy + child.height + child.lp.bottom_margin;
        }
    } else {
        for child in &node.children {
            positions.push((
                pad_l + child.lp.left_margin,
                pad_t + child.lp.top_margin,
            ));
        }
    }
    positions
}

/// Lays out one node through the real `View.layout()` callback and records the
/// rectangle the view ends up with. When an application parent overrides
/// onLayout, its callback positions the children; those rectangles are read
/// back from the child views instead of being replaced by heuristic positions.
#[allow(clippy::too_many_arguments)]
fn layout_node(
    vm: &mut Vm,
    node: &mut Measured,
    abs_x: i32,
    abs_y: i32,
    rel_x: i32,
    rel_y: i32,
    skip_self_layout: bool,
    depth: usize,
    nodes: &mut Vec<LayoutNodeInfo>,
) -> Result<(), String> {
    let class_desc = match &node.value {
        Value::Object(o) => o.borrow().class.clone(),
        _ => return Err("cannot layout non-view value".into()),
    };
    if !skip_self_layout {
        let _ = call_optional(
            vm,
            &class_desc,
            "layout",
            "(IIII)V",
            &[
                node.value.clone(),
                Value::Int(rel_x),
                Value::Int(rel_y),
                Value::Int(rel_x + node.width),
                Value::Int(rel_y + node.height),
            ],
        )?;
    }
    let (mut left, mut top, mut width, mut height) =
        read_layout_rect(vm, &class_desc, &node.value)?;
    // A skipped child may not have been laid out by the parent callback; fall
    // back to the heuristic rectangle in that case.
    if skip_self_layout && width == 0 && height == 0 && (node.width > 0 || node.height > 0) {
        let _ = call_optional(
            vm,
            &class_desc,
            "layout",
            "(IIII)V",
            &[
                node.value.clone(),
                Value::Int(rel_x),
                Value::Int(rel_y),
                Value::Int(rel_x + node.width),
                Value::Int(rel_y + node.height),
            ],
        )?;
        (left, top, width, height) = read_layout_rect(vm, &class_desc, &node.value)?;
    }
    if width == 0 && height == 0 && (node.width > 0 || node.height > 0) {
        left = rel_x;
        top = rel_y;
        width = node.width;
        height = node.height;
    }
    let node_abs_x = abs_x + left;
    let node_abs_y = abs_y + top;
    nodes.push(LayoutNodeInfo {
        class: node.class.clone(),
        id: node.id,
        left: node_abs_x,
        top: node_abs_y,
        width,
        height,
        depth,
    });
    let parent_laid_out_children = class_overrides(vm, &class_desc, "onLayout", "(ZIIII)V");
    let positions = heuristic_child_positions(node);
    for (i, child) in node.children.iter_mut().enumerate() {
        let (cx, cy) = positions[i];
        layout_node(
            vm,
            child,
            node_abs_x,
            node_abs_y,
            cx,
            cy,
            parent_laid_out_children,
            depth + 1,
            nodes,
        )?;
    }
    Ok(())
}

pub fn measure_tree(vm: &mut Vm, root: &Value, width: i32, height: i32) -> Result<Rect, String> {
    Ok(measure_nodes(vm, root, width, height)?.root)
}

pub fn measure_nodes(
    vm: &mut Vm,
    root: &Value,
    width: i32,
    height: i32,
) -> Result<LayoutResult, String> {
    let width = width.max(0);
    let height = height.max(0);
    let mut measured = measure_node(vm, root, width, height, Some(width), Some(height), 0)?;
    let mut nodes = Vec::new();
    layout_node(vm, &mut measured, 0, 0, 0, 0, false, 0, &mut nodes)?;
    Ok(LayoutResult {
        root: Rect {
            left: 0,
            top: 0,
            width,
            height,
        },
        nodes,
    })
}
