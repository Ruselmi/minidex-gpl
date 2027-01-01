// SPDX-License-Identifier: GPL-3.0-or-later
//! Turns a parsed layout tree into live stub View objects inside the VM.

use crate::layout_xml::{AttrValue, LayoutNode};
use crate::vm::{Value, Vm};

const VIEW: &str = "Landroid/view/View;";
const VIEW_GROUP: &str = "Landroid/view/ViewGroup;";
const TEXT_VIEW: &str = "Landroid/widget/TextView;";

const MAX_INCLUDE_DEPTH: usize = 32;

pub fn inflate(vm: &mut Vm, context: &Value, node: &LayoutNode) -> Result<Value, String> {
    inflate_node(vm, context, node, 0)
}

fn short_tag(tag: &str) -> &str {
    let short = tag.rsplit('.').next().unwrap_or(tag);
    short.rsplit(':').next().unwrap_or(short)
}

fn inflate_node(
    vm: &mut Vm,
    context: &Value,
    node: &LayoutNode,
    depth: usize,
) -> Result<Value, String> {
    match short_tag(&node.tag) {
        "merge" => {
            let obj = construct(vm, "FrameLayout", context)?;
            for child in &node.children {
                inflate_into(vm, context, &obj, child, depth)?;
            }
            Ok(obj)
        }
        "include" => inflate_include(vm, context, node, depth),
        _ => {
            let obj = construct(vm, &node.tag, context)?;
            apply_attrs(vm, &obj, node);
            for child in &node.children {
                inflate_into(vm, context, &obj, child, depth)?;
            }
            Ok(obj)
        }
    }
}

fn inflate_into(
    vm: &mut Vm,
    context: &Value,
    parent: &Value,
    node: &LayoutNode,
    depth: usize,
) -> Result<(), String> {
    match short_tag(&node.tag) {
        "merge" => {
            for child in &node.children {
                inflate_into(vm, context, parent, child, depth)?;
            }
            Ok(())
        }
        "include" => {
            let included = load_included_layout(vm, node, depth)?;
            if short_tag(&included.tag) == "merge" {
                for child in &included.children {
                    inflate_into(vm, context, parent, child, depth + 1)?;
                }
                return Ok(());
            }
            let child = inflate_node(vm, context, &included, depth + 1)?;
            apply_include_overrides(vm, &child, node);
            add_child(vm, parent, &child, &node.tag)
        }
        _ => {
            let child = inflate_node(vm, context, node, depth)?;
            add_child(vm, parent, &child, &node.tag)
        }
    }
}

fn inflate_include(
    vm: &mut Vm,
    context: &Value,
    node: &LayoutNode,
    depth: usize,
) -> Result<Value, String> {
    let included = load_included_layout(vm, node, depth)?;
    if short_tag(&included.tag) == "merge" {
        let root = construct(vm, "FrameLayout", context)?;
        for child in &included.children {
            inflate_into(vm, context, &root, child, depth + 1)?;
        }
        apply_include_overrides(vm, &root, node);
        return Ok(root);
    }
    let root = inflate_node(vm, context, &included, depth + 1)?;
    apply_include_overrides(vm, &root, node);
    Ok(root)
}

fn load_included_layout(
    vm: &Vm,
    node: &LayoutNode,
    depth: usize,
) -> Result<LayoutNode, String> {
    if depth >= MAX_INCLUDE_DEPTH {
        return Err(format!(
            "<include> depth limit exceeded ({MAX_INCLUDE_DEPTH}); possible circular include"
        ));
    }
    let value = node
        .attr("layout")
        .ok_or_else(|| "<include> is missing a layout attribute".to_string())?;
    let path = resolve_layout_path(vm, value)?;
    let bytes = match vm.apk() {
        Some(apk) => apk
            .read(&path)
            .map_err(|e| format!("<include> cannot read layout {path}: {e}"))?,
        None => return Err(format!("<include> needs an APK attached to load {path}")),
    };
    crate::layout_xml::parse_layout(&bytes)
        .map_err(|e| format!("<include> invalid layout {path}: {e}"))
}

fn resolve_layout_path(vm: &Vm, value: &AttrValue) -> Result<String, String> {
    match value {
        AttrValue::Ref(id) => resource_layout_path(vm, *id),
        AttrValue::Int(i) => resource_layout_path(vm, *i as u32),
        AttrValue::Str(s) => {
            let text = s.trim();
            if let Some(name) = text.strip_prefix("@layout/") {
                if let Some(res) = vm.resources() {
                    for id in res.ids() {
                        if res.type_name(id).as_deref() == Some("layout")
                            && res.name(id).as_deref() == Some(name)
                        {
                            if let Some(path) = res.layout_path(id) {
                                return Ok(path);
                            }
                        }
                    }
                }
                return Err(format!("<include> layout @layout/{name} not found"));
            }
            let numeric = text.strip_prefix("0x").and_then(|h| u32::from_str_radix(h, 16).ok());
            if let Some(id) = numeric {
                return resource_layout_path(vm, id);
            }
            if let Ok(id) = text.parse::<u32>() {
                if vm.resources().and_then(|r| r.layout_path(id)).is_some() {
                    return resource_layout_path(vm, id);
                }
            }
            if text.is_empty() {
                return Err("<include> layout attribute is empty".to_string());
            }
            Ok(text.to_string())
        }
        AttrValue::Bool(_) | AttrValue::Other => {
            Err("<include> layout attribute is not a layout reference".to_string())
        }
    }
}

fn resource_layout_path(vm: &Vm, id: u32) -> Result<String, String> {
    vm.resources()
        .and_then(|r| r.layout_path(id))
        .ok_or_else(|| format!("<include> layout resource 0x{id:08x} not found"))
}

fn apply_include_overrides(vm: &mut Vm, root: &Value, include: &LayoutNode) {
    let attrs: Vec<(String, AttrValue)> = include
        .attrs
        .iter()
        .filter(|(name, _)| matches!(local_name(name), "id" | "visibility"))
        .cloned()
        .collect();
    if attrs.is_empty() {
        return;
    }
    let overrides = LayoutNode {
        tag: include.tag.clone(),
        attrs,
        children: Vec::new(),
    };
    apply_attrs(vm, root, &overrides);
}

/// Stub classes to try for a layout tag, best first. The tail of each list is a
/// graceful fallback for widget classes the bundled framework does not ship.
fn tag_candidates(tag: &str) -> Vec<String> {
    let short = tag.rsplit('.').next().unwrap_or(tag);
    let found = |desc: &str| desc.to_string();
    match short {
        "LinearLayout" => vec![found("Landroid/widget/LinearLayout;"), found(VIEW)],
        "FrameLayout" => vec![found("Landroid/widget/FrameLayout;"), found(VIEW_GROUP), found(VIEW)],
        "ScrollView" => vec![
            found("Landroid/widget/ScrollView;"),
            found("Landroid/widget/FrameLayout;"),
            found(VIEW),
        ],
        "TextView" => vec![found(TEXT_VIEW), found(VIEW)],
        "EditText" => vec![
            found("Landroid/widget/EditText;"),
            found(TEXT_VIEW),
            found(VIEW),
        ],
        "Button" => vec![found("Landroid/widget/Button;"), found(TEXT_VIEW), found(VIEW)],
        "ImageView" => vec![found("Landroid/widget/ImageView;"), found(VIEW)],
        "ViewGroup" => vec![found(VIEW_GROUP), found(VIEW)],
        _ => vec![
            format!("Landroid/widget/{short};"),
            format!("Landroid/view/{short};"),
            found(VIEW),
        ],
    }
}

fn class_of(v: &Value) -> Option<String> {
    match v {
        Value::Object(o) => Some(o.borrow().class.clone()),
        _ => None,
    }
}

fn construct(vm: &mut Vm, tag: &str, context: &Value) -> Result<Value, String> {
    for desc in tag_candidates(tag) {
        let desc = desc.as_str();
        let obj = match vm.new_object(desc) {
            Ok(o) => o,
            Err(_) => continue,
        };
        if vm
            .call_method(
                desc,
                "<init>",
                "(Landroid/content/Context;)V",
                &[obj.clone(), context.clone()],
            )
            .is_ok()
        {
            return Ok(obj);
        }
        if vm.call_method(desc, "<init>", "()V", &[obj.clone()]).is_ok() {
            return Ok(obj);
        }
    }
    Err(format!("no stub View class available for <{tag}>"))
}

fn add_child(vm: &mut Vm, parent: &Value, child: &Value, tag: &str) -> Result<(), String> {
    let Some(cls) = class_of(parent) else {
        return Err(format!("<{tag}> is not a view object"));
    };
    match vm.call_method(
        &cls,
        "addView",
        "(Landroid/view/View;)V",
        &[parent.clone(), child.clone()],
    ) {
        Ok(_) => Ok(()),
        Err(e) => {
            let msg = e.to_string();
            if msg.starts_with("unresolved method:") {
                Err(format!("<{tag}> cannot contain child views: {cls} is not a ViewGroup"))
            } else {
                Err(msg)
            }
        }
    }
}

fn local_name(name: &str) -> &str {
    match name.rfind(|c| c == ':' || c == '}') {
        Some(i) => &name[i + 1..],
        None => name,
    }
}

fn parse_dim(s: &str) -> Option<i32> {
    let lower = s.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return None;
    }
    let digits: String = lower
        .chars()
        .take_while(|c| c.is_ascii_digit() || matches!(c, '-' | '+' | '.'))
        .collect();
    digits.parse::<f64>().ok().map(|f| f.round() as i32)
}

fn resource_value(vm: &Vm, v: &AttrValue) -> Option<crate::res::Value> {
    match v {
        AttrValue::Ref(id) => vm.resources().and_then(|r| r.value(*id)),
        _ => None,
    }
}

fn as_int(vm: &Vm, v: &AttrValue) -> Option<i32> {
    match v {
        AttrValue::Int(i) => Some(*i),
        AttrValue::Bool(b) => Some(*b as i32),
        AttrValue::Str(s) => parse_dim(s),
        AttrValue::Ref(_) => match resource_value(vm, v)? {
            crate::res::Value::Int(i) => Some(i),
            _ => None,
        },
        AttrValue::Other => None,
    }
}

fn as_text(vm: &Vm, v: &AttrValue) -> Option<String> {
    match v {
        AttrValue::Str(s) => Some(s.clone()),
        AttrValue::Int(i) => Some(i.to_string()),
        AttrValue::Ref(id) => vm.resources().and_then(|r| r.string(*id)),
        _ => None,
    }
}

fn parse_color(s: &str) -> Option<i32> {
    let t = s.trim();
    if let Some(hex) = t.strip_prefix('#') {
        return i64::from_str_radix(hex, 16).ok().map(|v| v as i32);
    }
    t.parse::<i32>().ok()
}

fn as_bool(vm: &Vm, v: &AttrValue) -> Option<bool> {
    match v {
        AttrValue::Bool(b) => Some(*b),
        AttrValue::Int(i) => Some(*i != 0),
        AttrValue::Str(s) => match s.trim().to_ascii_lowercase().as_str() {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        },
        AttrValue::Ref(_) => match resource_value(vm, v)? {
            crate::res::Value::Bool(b) => Some(b),
            crate::res::Value::Int(i) => Some(i != 0),
            _ => None,
        },
        AttrValue::Other => None,
    }
}

fn as_f32(vm: &Vm, v: &AttrValue) -> Option<f32> {
    match v {
        AttrValue::Int(i) => Some(*i as f32),
        AttrValue::Bool(b) => Some(*b as i32 as f32),
        AttrValue::Str(s) => s.trim().parse::<f32>().ok(),
        AttrValue::Ref(_) => match resource_value(vm, v)? {
            crate::res::Value::Int(i) => Some(i as f32),
            crate::res::Value::Bool(b) => Some(b as i32 as f32),
            _ => None,
        },
        AttrValue::Other => None,
    }
}

fn parse_layout_dim(s: &str) -> Option<i32> {
    match s.trim().to_ascii_lowercase().as_str() {
        "match_parent" | "fill_parent" => Some(-1),
        "wrap_content" => Some(-2),
        _ => parse_dim(s),
    }
}

fn as_layout_dim(vm: &Vm, v: &AttrValue) -> Option<i32> {
    match v {
        AttrValue::Str(s) => parse_layout_dim(s),
        _ => as_int(vm, v),
    }
}

fn parse_gravity(s: &str) -> Option<i32> {
    let mut out: Option<i32> = None;
    for part in s.split('|') {
        let flag = match part.trim().to_ascii_lowercase().as_str() {
            "center" => 0x11,
            "center_horizontal" => 0x01,
            "center_vertical" => 0x10,
            "left" => 0x03,
            "right" => 0x05,
            "top" => 0x30,
            "bottom" => 0x50,
            "start" => 0x00800003,
            "end" => 0x00800005,
            "fill" => 0x77,
            "fill_horizontal" => 0x07,
            "fill_vertical" => 0x70,
            "clip_horizontal" => 0x08,
            "clip_vertical" => 0x80,
            _ => return None,
        };
        out = Some(out.unwrap_or(0) | flag);
    }
    out
}

fn as_gravity(vm: &Vm, v: &AttrValue) -> Option<i32> {
    match v {
        AttrValue::Str(s) => parse_gravity(s),
        _ => as_int(vm, v),
    }
}

fn set_int_attr(vm: &mut Vm, cls: &str, obj: &Value, setter: &str, field: &str, v: i32) {
    if vm
        .call_method(cls, setter, "(I)V", &[obj.clone(), Value::Int(v)])
        .is_err()
    {
        vm.field_set(obj, field, Value::Int(v));
    }
}

fn apply_text_color(vm: &mut Vm, cls: &str, obj: &Value, color: i32) {
    if vm
        .call_method(cls, "setTextColor", "(I)V", &[obj.clone(), Value::Int(color)])
        .is_err()
    {
        vm.field_set(obj, "textColor", Value::Int(color));
    }
}

fn apply_background(vm: &mut Vm, cls: &str, obj: &Value, v: &AttrValue) {
    let resolved = match v {
        AttrValue::Ref(_) => resource_value(vm, v),
        AttrValue::Int(i) => Some(crate::res::Value::Int(*i)),
        AttrValue::Str(s) => parse_color(s).map(crate::res::Value::Int),
        _ => None,
    };
    match resolved {
        Some(crate::res::Value::Int(c)) => {
            if vm
                .call_method(cls, "setBackgroundColor", "(I)V", &[obj.clone(), Value::Int(c)])
                .is_err()
            {
                vm.field_set(obj, "backgroundColor", Value::Int(c));
            }
        }
        Some(crate::res::Value::String(s)) => {
            let sv = vm.make_string(s);
            vm.field_set(obj, "background", sv);
        }
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_layout_params(
    vm: &mut Vm,
    cls: &str,
    obj: &Value,
    layout_w: Option<i32>,
    layout_h: Option<i32>,
    layout_weight: Option<f32>,
    margins: [Option<i32>; 4],
) {
    let has_margin = margins.iter().any(|m| m.is_some());
    let lp_class = if has_margin {
        "Landroid/view/ViewGroup$MarginLayoutParams;"
    } else {
        "Landroid/view/ViewGroup$LayoutParams;"
    };
    let width = layout_w.unwrap_or(-2);
    let height = layout_h.unwrap_or(-2);
    let built = vm.new_object(lp_class).ok().and_then(|lp| {
        let args = [lp.clone(), Value::Int(width), Value::Int(height)];
        if vm.call_method(lp_class, "<init>", "(II)V", &args).is_ok() {
            Some(lp)
        } else {
            None
        }
    });
    let Some(lp) = built else {
        store_layout_fallback(vm, obj, layout_w, layout_h, layout_weight, margins);
        return;
    };
    if has_margin {
        let l = margins[0].unwrap_or(0);
        let t = margins[1].unwrap_or(0);
        let r = margins[2].unwrap_or(0);
        let b = margins[3].unwrap_or(0);
        let args = [
            lp.clone(),
            Value::Int(l),
            Value::Int(t),
            Value::Int(r),
            Value::Int(b),
        ];
        if vm.call_method(lp_class, "setMargins", "(IIII)V", &args).is_err() {
            vm.field_set(&lp, "leftMargin", Value::Int(l));
            vm.field_set(&lp, "topMargin", Value::Int(t));
            vm.field_set(&lp, "rightMargin", Value::Int(r));
            vm.field_set(&lp, "bottomMargin", Value::Int(b));
        }
    }
    if let Some(w) = layout_weight {
        vm.field_set(&lp, "weight", Value::Float(w));
    }
    if vm
        .call_method(
            cls,
            "setLayoutParams",
            "(Landroid/view/ViewGroup$LayoutParams;)V",
            &[obj.clone(), lp.clone()],
        )
        .is_err()
    {
        store_layout_fallback(vm, obj, layout_w, layout_h, layout_weight, margins);
    }
}

fn store_layout_fallback(
    vm: &mut Vm,
    obj: &Value,
    layout_w: Option<i32>,
    layout_h: Option<i32>,
    layout_weight: Option<f32>,
    margins: [Option<i32>; 4],
) {
    if let Some(w) = layout_w {
        vm.field_set(obj, "layoutWidth", Value::Int(w));
    }
    if let Some(h) = layout_h {
        vm.field_set(obj, "layoutHeight", Value::Int(h));
    }
    if let Some(w) = layout_weight {
        vm.field_set(obj, "layoutWeight", Value::Float(w));
    }
    let names = ["marginLeft", "marginTop", "marginRight", "marginBottom"];
    for (i, m) in margins.iter().enumerate() {
        if let Some(m) = m {
            vm.field_set(obj, names[i], Value::Int(*m));
        }
    }
}

fn apply_text_caps(vm: &mut Vm, cls: &str, obj: &Value, caps: bool) {
    vm.field_set(obj, "allCaps", Value::Int(caps as i32));
    if !caps {
        return;
    }
    if vm
        .call_method(cls, "setAllCaps", "(Z)V", &[obj.clone(), Value::Int(1)])
        .is_ok()
    {
        return;
    }
    let text = match vm.call_method(cls, "getText", "()Ljava/lang/String;", &[obj.clone()]) {
        Ok(Some(v)) => vm.value_text(&v),
        _ => match vm.get_string_field(obj, "text") {
            Some(t) => t,
            None => return,
        },
    };
    let upper = text.to_uppercase();
    let sv = vm.make_string(upper);
    if vm
        .call_method(
            cls,
            "setText",
            "(Ljava/lang/String;)V",
            &[obj.clone(), sv.clone()],
        )
        .is_err()
    {
        vm.field_set(obj, "text", sv);
    }
}

fn apply_attrs(vm: &mut Vm, obj: &Value, node: &LayoutNode) {
    let Some(cls) = class_of(obj) else { return };
    let mut padding = [0i32; 4];
    let mut pad_h = 0i32;
    let mut pad_v = 0i32;
    let mut has_padding = false;
    let mut layout_w: Option<i32> = None;
    let mut layout_h: Option<i32> = None;
    let mut layout_weight: Option<f32> = None;
    let mut has_layout = false;
    let mut margins: [Option<i32>; 4] = [None; 4];
    let mut margin_pad = [0i32; 2];
    let mut all_caps: Option<bool> = None;
    for (raw_name, val) in &node.attrs {
        match local_name(raw_name) {
            "id" => {
                let id = match val {
                    AttrValue::Ref(r) => Some(*r as i32),
                    AttrValue::Int(i) => Some(*i),
                    _ => None,
                };
                if let Some(id) = id {
                    set_int_attr(vm, &cls, obj, "setId", "id", id);
                }
            }
            "text" => {
                if let Some(s) = as_text(vm, val) {
                    let sv = vm.make_string(s);
                    if vm
                        .call_method(&cls, "setText", "(Ljava/lang/String;)V", &[obj.clone(), sv.clone()])
                        .is_err()
                    {
                        vm.field_set(obj, "text", sv);
                    }
                }
            }
            "textColor" => {
                let color = match val {
                    AttrValue::Int(i) => Some(*i),
                    AttrValue::Str(s) => parse_color(s),
                    AttrValue::Ref(_) => match resource_value(vm, val) {
                        Some(crate::res::Value::Int(i)) => Some(i),
                        _ => None,
                    },
                    _ => None,
                };
                if let Some(c) = color {
                    apply_text_color(vm, &cls, obj, c);
                }
            }
            "background" => apply_background(vm, &cls, obj, val),
            "orientation" => {
                let o = match val {
                    AttrValue::Int(i) => Some(*i),
                    AttrValue::Str(s) if s.eq_ignore_ascii_case("horizontal") => Some(0),
                    AttrValue::Str(s) if s.eq_ignore_ascii_case("vertical") => Some(1),
                    _ => None,
                };
                if let Some(o) = o {
                    set_int_attr(vm, &cls, obj, "setOrientation", "orientation", o);
                }
            }
            "visibility" => {
                let vis = match val {
                    AttrValue::Int(i) => Some(*i),
                    AttrValue::Str(s) => match s.trim().to_ascii_lowercase().as_str() {
                        "visible" => Some(0),
                        "invisible" => Some(4),
                        "gone" => Some(8),
                        _ => None,
                    },
                    _ => None,
                };
                if let Some(v) = vis {
                    set_int_attr(vm, &cls, obj, "setVisibility", "visibility", v);
                }
            }
            "enabled" => {
                if let Some(b) = as_bool(vm, val) {
                    if vm
                        .call_method(&cls, "setEnabled", "(Z)V", &[obj.clone(), Value::Int(b as i32)])
                        .is_err()
                    {
                        vm.field_set(obj, "enabled", Value::Int(b as i32));
                    }
                }
            }
            "padding" => {
                if let Some(p) = as_int(vm, val) {
                    padding = [p; 4];
                    has_padding = true;
                }
            }
            "paddingLeft" | "paddingStart" => {
                if let Some(p) = as_int(vm, val) {
                    padding[0] = p;
                    has_padding = true;
                }
            }
            "paddingTop" => {
                if let Some(p) = as_int(vm, val) {
                    padding[1] = p;
                    has_padding = true;
                }
            }
            "paddingRight" | "paddingEnd" => {
                if let Some(p) = as_int(vm, val) {
                    padding[2] = p;
                    has_padding = true;
                }
            }
            "paddingBottom" => {
                if let Some(p) = as_int(vm, val) {
                    padding[3] = p;
                    has_padding = true;
                }
            }
            "paddingHorizontal" => {
                if let Some(p) = as_int(vm, val) {
                    pad_h = p;
                    has_padding = true;
                }
            }
            "paddingVertical" => {
                if let Some(p) = as_int(vm, val) {
                    pad_v = p;
                    has_padding = true;
                }
            }
            "hint" => {
                if let Some(s) = as_text(vm, val) {
                    let sv = vm.make_string(s);
                    let called = vm
                        .call_method(
                            &cls,
                            "setHint",
                            "(Ljava/lang/CharSequence;)V",
                            &[obj.clone(), sv.clone()],
                        )
                        .is_ok()
                        || vm
                            .call_method(
                                &cls,
                                "setHint",
                                "(Ljava/lang/String;)V",
                                &[obj.clone(), sv.clone()],
                            )
                            .is_ok();
                    if !called {
                        vm.field_set(obj, "hint", sv);
                    }
                }
            }
            "checked" => {
                if let Some(b) = as_bool(vm, val) {
                    if vm
                        .call_method(&cls, "setChecked", "(Z)V", &[obj.clone(), Value::Int(b as i32)])
                        .is_err()
                    {
                        vm.field_set(obj, "checked", Value::Int(b as i32));
                    }
                }
            }
            "gravity" => {
                if let Some(g) = as_gravity(vm, val) {
                    set_int_attr(vm, &cls, obj, "setGravity", "gravity", g);
                }
            }
            "maxLines" => {
                if let Some(n) = as_int(vm, val) {
                    set_int_attr(vm, &cls, obj, "setMaxLines", "maxLines", n);
                }
            }
            "singleLine" => {
                if let Some(b) = as_bool(vm, val) {
                    if vm
                        .call_method(
                            &cls,
                            "setSingleLine",
                            "(Z)V",
                            &[obj.clone(), Value::Int(b as i32)],
                        )
                        .is_err()
                    {
                        vm.field_set(obj, "singleLine", Value::Int(b as i32));
                        if b {
                            set_int_attr(vm, &cls, obj, "setMaxLines", "maxLines", 1);
                        }
                    } else if b {
                        set_int_attr(vm, &cls, obj, "setMaxLines", "maxLines", 1);
                    }
                }
            }
            "textAllCaps" => {
                all_caps = as_bool(vm, val);
            }
            "inputType" => {
                if let Some(t) = as_int(vm, val) {
                    set_int_attr(vm, &cls, obj, "setInputType", "inputType", t);
                }
            }
            "src" => {
                let stored = match val {
                    AttrValue::Ref(r) => Some(Value::Int(*r as i32)),
                    AttrValue::Int(i) => Some(Value::Int(*i)),
                    AttrValue::Str(s) => Some(vm.make_string(s.clone())),
                    _ => None,
                };
                if let Some(v) = stored {
                    vm.field_set(obj, "src", v);
                }
            }
            "layout_width" => {
                if let Some(w) = as_layout_dim(vm, val) {
                    layout_w = Some(w);
                    has_layout = true;
                }
            }
            "layout_height" => {
                if let Some(h) = as_layout_dim(vm, val) {
                    layout_h = Some(h);
                    has_layout = true;
                }
            }
            "layout_weight" => {
                if let Some(w) = as_f32(vm, val) {
                    layout_weight = Some(w);
                    has_layout = true;
                }
            }
            "layout_margin" => {
                if let Some(m) = as_int(vm, val) {
                    margins = [Some(m); 4];
                    has_layout = true;
                }
            }
            "layout_marginLeft" | "layout_marginStart" => {
                if let Some(m) = as_int(vm, val) {
                    margins[0] = Some(m);
                    has_layout = true;
                }
            }
            "layout_marginTop" => {
                if let Some(m) = as_int(vm, val) {
                    margins[1] = Some(m);
                    has_layout = true;
                }
            }
            "layout_marginRight" | "layout_marginEnd" => {
                if let Some(m) = as_int(vm, val) {
                    margins[2] = Some(m);
                    has_layout = true;
                }
            }
            "layout_marginBottom" => {
                if let Some(m) = as_int(vm, val) {
                    margins[3] = Some(m);
                    has_layout = true;
                }
            }
            "layout_marginHorizontal" => {
                if let Some(m) = as_int(vm, val) {
                    margin_pad[0] = m;
                    has_layout = true;
                }
            }
            "layout_marginVertical" => {
                if let Some(m) = as_int(vm, val) {
                    margin_pad[1] = m;
                    has_layout = true;
                }
            }
            _ => {}
        }
    }
    if has_padding {
        let left = padding[0] + pad_h;
        let top = padding[1] + pad_v;
        let right = padding[2] + pad_h;
        let bottom = padding[3] + pad_v;
        let args = [
            obj.clone(),
            Value::Int(left),
            Value::Int(top),
            Value::Int(right),
            Value::Int(bottom),
        ];
        if vm.call_method(&cls, "setPadding", "(IIII)V", &args).is_err() {
            vm.field_set(obj, "paddingLeft", Value::Int(left));
            vm.field_set(obj, "paddingTop", Value::Int(top));
            vm.field_set(obj, "paddingRight", Value::Int(right));
            vm.field_set(obj, "paddingBottom", Value::Int(bottom));
        }
    }
    if has_layout {
        if margin_pad[0] != 0 || margin_pad[1] != 0 {
            for i in 0..4 {
                let extra = if i % 2 == 0 { margin_pad[0] } else { margin_pad[1] };
                margins[i] = Some(margins[i].unwrap_or(0) + extra);
            }
        }
        apply_layout_params(vm, &cls, obj, layout_w, layout_h, layout_weight, margins);
    }
    if let Some(caps) = all_caps {
        apply_text_caps(vm, &cls, obj, caps);
    }
}
