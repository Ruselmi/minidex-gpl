// SPDX-License-Identifier: GPL-3.0-or-later
//! Turns a parsed layout tree into live stub View objects inside the VM.

use crate::layout_xml::{AttrValue, LayoutNode};
use crate::res::{DeviceConfig, ResValue, Resources, Value as ResValueKind};
use crate::vm::{Value, Vm};

const VIEW: &str = "Landroid/view/View;";
const VIEW_GROUP: &str = "Landroid/view/ViewGroup;";
const TEXT_VIEW: &str = "Landroid/widget/TextView;";

const MAX_INCLUDE_DEPTH: usize = 32;

const TYPE_REFERENCE: u8 = 0x01;
const TYPE_ATTRIBUTE: u8 = 0x02;
const TYPE_STRING: u8 = 0x03;
const TYPE_FLOAT: u8 = 0x04;
const TYPE_DIMENSION: u8 = 0x05;
const TYPE_DYNAMIC_REFERENCE: u8 = 0x07;
const TYPE_DYNAMIC_ATTRIBUTE: u8 = 0x08;
const TYPE_INT_DEC: u8 = 0x10;
const TYPE_INT_BOOLEAN: u8 = 0x12;
const TYPE_LAST_INT: u8 = 0x1f;

/// Effective device configuration and theme style for one inflation pass.
#[derive(Clone, Debug)]
struct Ctx {
    cfg: DeviceConfig,
    theme: Option<u32>,
}

/// Inflates `node` using the context's `Configuration` (orientation, screen
/// width, night mode, density) to pick qualified resources and its manifest
/// theme to resolve `?attr/...` references.
pub fn inflate(vm: &mut Vm, context: &Value, node: &LayoutNode) -> Result<Value, String> {
    let cfg = device_config(vm, context);
    let theme = default_theme(vm, context, &cfg);
    let ctx = Ctx { cfg, theme };
    inflate_node(vm, context, node, 0, &ctx)
}

/// Inflates `node` with an explicit configuration (used by tests and callers
/// that drive resource qualifier selection directly). The theme is still
/// derived from the manifest and any `android:theme` attributes.
pub fn inflate_with_config(
    vm: &mut Vm,
    context: &Value,
    node: &LayoutNode,
    cfg: &DeviceConfig,
) -> Result<Value, String> {
    let theme = default_theme(vm, context, cfg);
    let ctx = Ctx {
        cfg: cfg.clone(),
        theme,
    };
    inflate_node(vm, context, node, 0, &ctx)
}

fn short_tag(tag: &str) -> &str {
    let short = tag.rsplit('.').next().unwrap_or(tag);
    short.rsplit(':').next().unwrap_or(short)
}

fn read_int_field(vm: &Vm, obj: &Value, cls: &str, name: &str) -> Option<i32> {
    for key in [format!("{cls}->{name}:I"), name.to_string()] {
        match vm.get_object_field(obj, &key) {
            Some(Value::Int(i)) => return Some(i),
            Some(Value::Long(l)) => return Some(l as i32),
            _ => {}
        }
    }
    None
}

/// Reads the device configuration exposed by the context's `Resources`
/// (`Resources.getConfiguration()`). Missing fields fall back to defaults.
fn device_config(vm: &mut Vm, context: &Value) -> DeviceConfig {
    let Some(cls) = class_of(context) else {
        return DeviceConfig::default();
    };
    let Ok(Some(res)) = vm.call_method(
        &cls,
        "getResources",
        "()Landroid/content/res/Resources;",
        &[context.clone()],
    ) else {
        return DeviceConfig::default();
    };
    let res_cls = class_of(&res).unwrap_or_else(|| "Landroid/content/res/Resources;".to_string());
    let Ok(Some(conf)) = vm.call_method(
        &res_cls,
        "getConfiguration",
        "()Landroid/content/res/Configuration;",
        &[res.clone()],
    ) else {
        return DeviceConfig::default();
    };
    let conf_cls =
        class_of(&conf).unwrap_or_else(|| "Landroid/content/res/Configuration;".to_string());
    let orientation = read_int_field(vm, &conf, &conf_cls, "orientation").unwrap_or(0);
    let density = read_int_field(vm, &conf, &conf_cls, "densityDpi").unwrap_or(0);
    let sw = read_int_field(vm, &conf, &conf_cls, "smallestScreenWidthDp").unwrap_or(0);
    let w = read_int_field(vm, &conf, &conf_cls, "screenWidthDp").unwrap_or(0);
    let h = read_int_field(vm, &conf, &conf_cls, "screenHeightDp").unwrap_or(0);
    let ui = read_int_field(vm, &conf, &conf_cls, "uiMode").unwrap_or(0);
    DeviceConfig::from_configuration(orientation, density, sw, w, h, ui)
}

fn attr_as_string(v: &AttrValue) -> Option<String> {
    match v {
        AttrValue::Str(s) => Some(s.clone()),
        AttrValue::Int(i) => Some(i.to_string()),
        AttrValue::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

/// Theme style declared on the manifest `<application>` / launch `<activity>`
/// via `android:theme="@style/..."`.
fn default_theme(vm: &mut Vm, context: &Value, cfg: &DeviceConfig) -> Option<u32> {
    let bytes = {
        let apk = vm.apk()?;
        apk.read("AndroidManifest.xml").ok()?
    };
    let root = crate::layout_xml::parse_layout(&bytes).ok()?;
    let activity_name = class_of(context)
        .unwrap_or_default()
        .trim_start_matches('L')
        .trim_end_matches(';')
        .to_string();
    let package = vm
        .manifest()
        .map(|m| m.package.clone())
        .unwrap_or_default();
    let mut app_theme = None;
    let mut act_theme = None;
    for app in &root.children {
        if short_tag(&app.tag) != "application" {
            continue;
        }
        app_theme = app.attr("theme").and_then(|v| style_id_of_value(vm, v, cfg));
        for child in &app.children {
            if !matches!(short_tag(&child.tag), "activity" | "activity-alias") {
                continue;
            }
            let name = child
                .attr("name")
                .and_then(attr_as_string)
                .unwrap_or_default();
            let full = if let Some(rest) = name.strip_prefix('.') {
                format!("{package}{rest}")
            } else if !name.contains('.') {
                format!("{package}.{name}")
            } else {
                name.clone()
            };
            if full.replace('.', "/") == activity_name {
                act_theme = child.attr("theme").and_then(|v| style_id_of_value(vm, v, cfg));
            }
        }
    }
    act_theme.or(app_theme)
}

fn resolve_style_name(vm: &Vm, text: &str, cfg: &DeviceConfig) -> Option<u32> {
    let _ = cfg;
    let res = vm.resources()?;
    let t = text.trim();
    if let Some(rest) = t.strip_prefix('@') {
        let rest = rest.strip_prefix("android:").unwrap_or(rest);
        if let Some((ty, name)) = rest.split_once('/') {
            if ty == "style" {
                return res.find("style", name);
            }
        }
        return None;
    }
    if let Some(hex) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        return u32::from_str_radix(hex, 16).ok();
    }
    if let Ok(id) = t.parse::<u32>() {
        return Some(id);
    }
    res.find("style", t)
}

fn style_id_of_value(vm: &Vm, v: &AttrValue, cfg: &DeviceConfig) -> Option<u32> {
    match v {
        AttrValue::Ref(id) => Some(*id),
        AttrValue::Int(i) if *i > 0 => Some(*i as u32),
        AttrValue::Str(s) => resolve_style_name(vm, s, cfg),
        _ => None,
    }
}

fn resolve_style_value(vm: &Vm, v: &AttrValue, ctx: &Ctx) -> Option<u32> {
    match v {
        AttrValue::Str(s) if s.trim_start().starts_with('?') => {
            let av = resolve_attr_ref_value(vm, s, ctx)?;
            style_id_of_value(vm, &av, &ctx.cfg)
        }
        other => style_id_of_value(vm, other, &ctx.cfg),
    }
}

fn resolve_def_style_attr(vm: &Vm, v: &AttrValue, ctx: &Ctx) -> Option<u32> {
    let res = vm.resources()?;
    let attr_id = match v {
        AttrValue::Int(i) if *i > 0 => *i as u32,
        AttrValue::Ref(id) => *id,
        AttrValue::Str(s) => {
            let t = s.trim().trim_start_matches('?');
            let t = t.strip_prefix("attr/").unwrap_or(t);
            let t = t.rsplit('/').next().unwrap_or(t);
            res.find("attr", t)
                .or_else(|| crate::layout_xml::android_attr_id(t))?
        }
        _ => return None,
    };
    let theme = ctx.theme?;
    let rv = res.resolve_theme_attr_for(theme, attr_id, &ctx.cfg)?;
    match rv.data_type {
        TYPE_REFERENCE | TYPE_DYNAMIC_REFERENCE if rv.data != 0 => Some(rv.data),
        TYPE_INT_DEC => Some(rv.data),
        _ => None,
    }
}

fn node_attr<'a>(node: &'a LayoutNode, name: &str) -> Option<&'a AttrValue> {
    node.attrs
        .iter()
        .find(|(k, _)| local_name(k) == name)
        .map(|(_, v)| v)
}

/// Theme override supplied by `android:theme` on a layout node (applies to the
/// node and its descendants, matching Android theme overlays).
fn node_ctx(vm: &Vm, node: &LayoutNode, ctx: &Ctx) -> Ctx {
    let theme = match node_attr(node, "theme") {
        Some(v) => resolve_style_value(vm, v, ctx).or(ctx.theme),
        None => ctx.theme,
    };
    Ctx {
        cfg: ctx.cfg.clone(),
        theme,
    }
}

fn inflate_node(
    vm: &mut Vm,
    context: &Value,
    node: &LayoutNode,
    depth: usize,
    ctx: &Ctx,
) -> Result<Value, String> {
    let ctx = node_ctx(vm, node, ctx);
    match short_tag(&node.tag) {
        "merge" => {
            let obj = construct(vm, "FrameLayout", context)?;
            for child in &node.children {
                inflate_into(vm, context, &obj, child, depth, &ctx)?;
            }
            Ok(obj)
        }
        "include" => inflate_include(vm, context, node, depth, &ctx),
        _ => {
            let obj = construct(vm, &node.tag, context)?;
            apply_attrs(vm, &obj, node, &ctx);
            for child in &node.children {
                inflate_into(vm, context, &obj, child, depth, &ctx)?;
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
    ctx: &Ctx,
) -> Result<(), String> {
    let ctx = node_ctx(vm, node, ctx);
    match short_tag(&node.tag) {
        "merge" => {
            for child in &node.children {
                inflate_into(vm, context, parent, child, depth, &ctx)?;
            }
            Ok(())
        }
        "include" => {
            let included = load_included_layout(vm, node, depth, &ctx)?;
            if short_tag(&included.tag) == "merge" {
                for child in &included.children {
                    inflate_into(vm, context, parent, child, depth + 1, &ctx)?;
                }
                return Ok(());
            }
            let child = inflate_node(vm, context, &included, depth + 1, &ctx)?;
            apply_include_overrides(vm, &child, node, &ctx);
            add_child(vm, parent, &child, &node.tag)
        }
        _ => {
            let child = inflate_node(vm, context, node, depth, &ctx)?;
            add_child(vm, parent, &child, &node.tag)
        }
    }
}

fn inflate_include(
    vm: &mut Vm,
    context: &Value,
    node: &LayoutNode,
    depth: usize,
    ctx: &Ctx,
) -> Result<Value, String> {
    let included = load_included_layout(vm, node, depth, ctx)?;
    if short_tag(&included.tag) == "merge" {
        let root = construct(vm, "FrameLayout", context)?;
        for child in &included.children {
            inflate_into(vm, context, &root, child, depth + 1, ctx)?;
        }
        apply_include_overrides(vm, &root, node, ctx);
        return Ok(root);
    }
    let root = inflate_node(vm, context, &included, depth + 1, ctx)?;
    apply_include_overrides(vm, &root, node, ctx);
    Ok(root)
}

fn load_included_layout(
    vm: &Vm,
    node: &LayoutNode,
    depth: usize,
    ctx: &Ctx,
) -> Result<LayoutNode, String> {
    if depth >= MAX_INCLUDE_DEPTH {
        return Err(format!(
            "<include> depth limit exceeded ({MAX_INCLUDE_DEPTH}); possible circular include"
        ));
    }
    let value = node_attr(node, "layout")
        .ok_or_else(|| "<include> is missing a layout attribute".to_string())?;
    let path = resolve_layout_path(vm, value, &ctx.cfg)?;
    let bytes = match vm.apk() {
        Some(apk) => apk
            .read(&path)
            .map_err(|e| format!("<include> cannot read layout {path}: {e}"))?,
        None => return Err(format!("<include> needs an APK attached to load {path}")),
    };
    crate::layout_xml::parse_layout(&bytes)
        .map_err(|e| format!("<include> invalid layout {path}: {e}"))
}

fn resolve_layout_path(vm: &Vm, value: &AttrValue, cfg: &DeviceConfig) -> Result<String, String> {
    match value {
        AttrValue::Ref(id) => resource_layout_path(vm, *id, cfg),
        AttrValue::Int(i) => resource_layout_path(vm, *i as u32, cfg),
        AttrValue::Str(s) => {
            let text = s.trim();
            if let Some(name) = text.strip_prefix("@layout/") {
                if let Some(res) = vm.resources() {
                    if let Some(id) = res.find("layout", name.trim()) {
                        if let Some(path) = res.layout_path_for(id, cfg) {
                            return Ok(path);
                        }
                    }
                }
                return Err(format!("<include> layout @layout/{name} not found"));
            }
            let numeric = text
                .strip_prefix("0x")
                .and_then(|h| u32::from_str_radix(h, 16).ok());
            if let Some(id) = numeric {
                return resource_layout_path(vm, id, cfg);
            }
            if let Ok(id) = text.parse::<u32>() {
                if vm.resources().and_then(|r| r.layout_path_for(id, cfg)).is_some() {
                    return resource_layout_path(vm, id, cfg);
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

fn resource_layout_path(vm: &Vm, id: u32, cfg: &DeviceConfig) -> Result<String, String> {
    vm.resources()
        .and_then(|r| r.layout_path_for(id, cfg))
        .ok_or_else(|| format!("<include> layout resource 0x{id:08x} not found"))
}

fn apply_include_overrides(vm: &mut Vm, root: &Value, include: &LayoutNode, ctx: &Ctx) {
    let attrs: Vec<(String, AttrValue)> = include
        .attrs
        .iter()
        .filter(|(name, _)| {
            let n = local_name(name);
            n == "id" || n == "visibility" || n.starts_with("layout_")
        })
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
    apply_attrs(vm, root, &overrides, ctx);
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

fn parse_dim_f(s: &str, density: f32) -> Option<f32> {
    let lower = s.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return None;
    }
    let digits: String = lower
        .chars()
        .take_while(|c| c.is_ascii_digit() || matches!(c, '-' | '+' | '.'))
        .collect();
    let number: f64 = digits.parse().ok()?;
    let unit = lower[digits.len()..].trim();
    let d = density as f64;
    let px = match unit {
        "" | "px" => number,
        "dp" | "dip" => number * d,
        "sp" => number * d,
        "pt" => number * d * 160.0 / 72.0,
        "in" => number * d * 160.0,
        "mm" => number * d * 160.0 / 25.4,
        _ => return None,
    };
    Some(px as f32)
}

fn parse_dim(s: &str, density: f32) -> Option<i32> {
    parse_dim_f(s, density).map(|f| f.round() as i32)
}

fn resource_value(vm: &Vm, v: &AttrValue, cfg: &DeviceConfig) -> Option<ResValueKind> {
    match v {
        AttrValue::Ref(id) => vm.resources().and_then(|r| r.value_for(*id, cfg)),
        _ => None,
    }
}

fn value_to_int(v: &ResValueKind) -> Option<i32> {
    match v {
        ResValueKind::Int(i) => Some(*i),
        ResValueKind::Bool(b) => Some(*b as i32),
        _ => None,
    }
}

fn ref_int(vm: &Vm, id: u32, cfg: &DeviceConfig) -> Option<i32> {
    let res = vm.resources()?;
    if let Some((dt, data)) = res.raw_for(id, cfg) {
        if dt == TYPE_DIMENSION {
            let d = cfg.density_scale();
            return Some(crate::res::dimension_px_round(data, d, d, 160.0 * d));
        }
        if dt == TYPE_FLOAT {
            return Some(f32::from_bits(data) as i32);
        }
    }
    value_to_int(&res.value_for(id, cfg)?)
}

fn as_int(vm: &Vm, v: &AttrValue, cfg: &DeviceConfig) -> Option<i32> {
    match v {
        AttrValue::Int(i) => Some(*i),
        AttrValue::Bool(b) => Some(*b as i32),
        AttrValue::Str(s) => parse_dim(s, cfg.density_scale()),
        AttrValue::Ref(id) => ref_int(vm, *id, cfg),
        AttrValue::Other => None,
    }
}

fn as_color(vm: &Vm, v: &AttrValue, cfg: &DeviceConfig) -> Option<i32> {
    match v {
        AttrValue::Int(i) => Some(*i),
        AttrValue::Str(s) => parse_color(s),
        AttrValue::Ref(id) => vm.resources().and_then(|r| r.color_for(*id, cfg)),
        _ => None,
    }
}

fn as_text(vm: &Vm, v: &AttrValue, cfg: &DeviceConfig) -> Option<String> {
    match v {
        AttrValue::Str(s) => Some(s.clone()),
        AttrValue::Int(i) => Some(i.to_string()),
        AttrValue::Bool(b) => Some(b.to_string()),
        AttrValue::Ref(id) => {
            let res = vm.resources()?;
            if let Some(s) = res.string_for(*id, cfg) {
                return Some(s);
            }
            match res.value_for(*id, cfg)? {
                ResValueKind::Int(i) => Some(i.to_string()),
                ResValueKind::Bool(b) => Some(b.to_string()),
                ResValueKind::String(s) => Some(s),
                _ => None,
            }
        }
        AttrValue::Other => None,
    }
}

fn parse_color(s: &str) -> Option<i32> {
    let t = s.trim();
    if let Some(hex) = t.strip_prefix('#') {
        return i64::from_str_radix(hex, 16).ok().map(|v| v as i32);
    }
    t.parse::<i32>().ok()
}

fn as_bool(vm: &Vm, v: &AttrValue, cfg: &DeviceConfig) -> Option<bool> {
    match v {
        AttrValue::Bool(b) => Some(*b),
        AttrValue::Int(i) => Some(*i != 0),
        AttrValue::Str(s) => match s.trim().to_ascii_lowercase().as_str() {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        },
        AttrValue::Ref(_) => match resource_value(vm, v, cfg)? {
            ResValueKind::Bool(b) => Some(b),
            ResValueKind::Int(i) => Some(i != 0),
            _ => None,
        },
        AttrValue::Other => None,
    }
}

fn as_f32(vm: &Vm, v: &AttrValue, cfg: &DeviceConfig) -> Option<f32> {
    match v {
        AttrValue::Int(i) => Some(*i as f32),
        AttrValue::Bool(b) => Some(*b as i32 as f32),
        AttrValue::Str(s) => s.trim().parse::<f32>().ok(),
        AttrValue::Ref(id) => {
            let res = vm.resources()?;
            if let Some((TYPE_FLOAT, data)) = res.raw_for(*id, cfg) {
                return Some(f32::from_bits(data));
            }
            match res.value_for(*id, cfg)? {
                ResValueKind::Int(i) => Some(i as f32),
                ResValueKind::Bool(b) => Some(b as i32 as f32),
                _ => None,
            }
        }
        AttrValue::Other => None,
    }
}

fn as_text_size(vm: &Vm, v: &AttrValue, cfg: &DeviceConfig) -> Option<f32> {
    let d = cfg.density_scale();
    match v {
        AttrValue::Int(i) => Some(*i as f32),
        AttrValue::Str(s) => parse_dim_f(s, d),
        AttrValue::Ref(id) => {
            let res = vm.resources()?;
            if let Some((dt, data)) = res.raw_for(*id, cfg) {
                if dt == TYPE_DIMENSION {
                    return Some(crate::res::dimension_to_px(data, d, d, 160.0 * d));
                }
                if dt == TYPE_FLOAT {
                    return Some(f32::from_bits(data));
                }
            }
            match res.value_for(*id, cfg)? {
                ResValueKind::Int(i) => Some(i as f32),
                _ => None,
            }
        }
        _ => None,
    }
}

fn parse_layout_dim(s: &str, density: f32) -> Option<i32> {
    match s.trim().to_ascii_lowercase().as_str() {
        "match_parent" | "fill_parent" => Some(-1),
        "wrap_content" => Some(-2),
        _ => parse_dim(s, density),
    }
}

fn as_layout_dim(vm: &Vm, v: &AttrValue, cfg: &DeviceConfig) -> Option<i32> {
    match v {
        AttrValue::Str(s) => parse_layout_dim(s, cfg.density_scale()),
        _ => as_int(vm, v, cfg),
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

fn as_gravity(vm: &Vm, v: &AttrValue, cfg: &DeviceConfig) -> Option<i32> {
    match v {
        AttrValue::Str(s) => parse_gravity(s),
        AttrValue::Ref(_) => match resource_value(vm, v, cfg) {
            Some(ResValueKind::Int(i)) => Some(i),
            _ => None,
        },
        _ => as_int(vm, v, cfg),
    }
}

fn attr_ref_id(res: &Resources, text: &str) -> Option<u32> {
    let t = text.trim().trim_start_matches('?');
    let t = t.strip_prefix("android:").unwrap_or(t);
    let t = t.strip_prefix("attr/").unwrap_or(t);
    let t = t.rsplit('/').next().unwrap_or(t);
    if let Some(hex) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        return u32::from_str_radix(hex, 16).ok();
    }
    if let Ok(id) = t.parse::<u32>() {
        return Some(id);
    }
    res.find("attr", t)
        .or_else(|| crate::layout_xml::android_attr_id(t))
}

fn res_value_to_attr(res: &Resources, rv: ResValue, ctx: &Ctx, depth: u32) -> AttrValue {
    if depth > 8 {
        return AttrValue::Other;
    }
    match rv.data_type {
        TYPE_STRING => AttrValue::Str(res.string_at(rv.data)),
        TYPE_REFERENCE | TYPE_DYNAMIC_REFERENCE => AttrValue::Ref(rv.data),
        TYPE_ATTRIBUTE | TYPE_DYNAMIC_ATTRIBUTE => {
            match ctx
                .theme
                .and_then(|s| res.resolve_theme_attr_for(s, rv.data, &ctx.cfg))
            {
                Some(inner) => res_value_to_attr(res, inner, ctx, depth + 1),
                None => AttrValue::Str(format!("?0x{:08x}", rv.data)),
            }
        }
        TYPE_DIMENSION => AttrValue::Str(crate::res::dimension_string(rv.data)),
        TYPE_FLOAT => AttrValue::Str(crate::res::float_string(rv.data)),
        TYPE_INT_BOOLEAN => AttrValue::Bool(rv.data != 0),
        dt if dt >= TYPE_INT_DEC && dt <= TYPE_LAST_INT => AttrValue::Int(rv.data as i32),
        _ => AttrValue::Other,
    }
}

fn resolve_attr_ref_value(vm: &Vm, text: &str, ctx: &Ctx) -> Option<AttrValue> {
    let res = vm.resources()?;
    let attr_id = attr_ref_id(res, text)?;
    let theme = ctx.theme?;
    let rv = res.resolve_theme_attr_for(theme, attr_id, &ctx.cfg)?;
    Some(res_value_to_attr(res, rv, ctx, 0))
}

fn resolve_theme_value(vm: &Vm, v: &AttrValue, ctx: &Ctx) -> Option<AttrValue> {
    match v {
        AttrValue::Str(s) if s.trim_start().starts_with('?') => resolve_attr_ref_value(vm, s, ctx),
        AttrValue::Ref(id) => {
            let is_attr =
                vm.resources().and_then(|r| r.type_name(*id)).as_deref() == Some("attr");
            if is_attr {
                resolve_attr_ref_value(vm, &format!("?0x{id:08x}"), ctx)
            } else {
                Some(v.clone())
            }
        }
        other => Some(other.clone()),
    }
}

/// Attribute list for one view: the node's `style` (defStyle) fills in
/// attributes the node does not set directly, and theme references (`?attr`)
/// are resolved against the active theme chain. Direct attributes win.
fn effective_attrs(vm: &Vm, node: &LayoutNode, ctx: &Ctx) -> Vec<(String, AttrValue)> {
    let mut out: Vec<(String, AttrValue)> = Vec::new();
    let direct: Vec<String> = node
        .attrs
        .iter()
        .map(|(k, _)| local_name(k).to_string())
        .collect();
    let style_id = node_attr(node, "style")
        .and_then(|v| resolve_style_value(vm, v, ctx))
        .or_else(|| {
            node_attr(node, "defStyleAttr").and_then(|v| resolve_def_style_attr(vm, v, ctx))
        });
    if let Some(style_id) = style_id {
        if let Some(res) = vm.resources() {
            if let Some(entries) = res.style_entries_for(style_id, &ctx.cfg) {
                for rv in entries {
                    let name = res.name(rv.name).or_else(|| {
                        crate::layout_xml::android_attr_name(rv.name).map(str::to_string)
                    });
                    let Some(name) = name else { continue };
                    let local = local_name(&name).to_string();
                    if direct.contains(&local)
                        || matches!(local.as_str(), "style" | "theme" | "defStyleAttr")
                    {
                        continue;
                    }
                    let av = res_value_to_attr(res, rv, ctx, 0);
                    if !matches!(av, AttrValue::Other) {
                        out.push((local, av));
                    }
                }
            }
        }
    }
    for (k, v) in &node.attrs {
        let local = local_name(k);
        if matches!(local, "style" | "theme" | "defStyleAttr") {
            continue;
        }
        if let Some(rv) = resolve_theme_value(vm, v, ctx) {
            out.push((local.to_string(), rv));
        }
    }
    out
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

fn apply_background(vm: &mut Vm, cls: &str, obj: &Value, v: &AttrValue, ctx: &Ctx) {
    match v {
        AttrValue::Ref(id) => {
            let color = vm.resources().and_then(|r| r.color_for(*id, &ctx.cfg));
            if let Some(c) = color {
                if vm
                    .call_method(cls, "setBackgroundColor", "(I)V", &[obj.clone(), Value::Int(c)])
                    .is_err()
                {
                    vm.field_set(obj, "backgroundColor", Value::Int(c));
                }
                return;
            }
            if let Some(s) = vm.resources().and_then(|r| r.string_for(*id, &ctx.cfg)) {
                let _ = vm.call_method(
                    cls,
                    "setBackgroundResource",
                    "(I)V",
                    &[obj.clone(), Value::Int(*id as i32)],
                );
                let sv = vm.make_string(s);
                vm.field_set(obj, "background", sv);
            }
        }
        AttrValue::Int(i) => {
            if vm
                .call_method(cls, "setBackgroundColor", "(I)V", &[obj.clone(), Value::Int(*i)])
                .is_err()
            {
                vm.field_set(obj, "backgroundColor", Value::Int(*i));
            }
        }
        AttrValue::Str(s) => {
            if let Some(c) = parse_color(s) {
                if vm
                    .call_method(cls, "setBackgroundColor", "(I)V", &[obj.clone(), Value::Int(c)])
                    .is_err()
                {
                    vm.field_set(obj, "backgroundColor", Value::Int(c));
                }
            } else {
                let sv = vm.make_string(s.clone());
                vm.field_set(obj, "background", sv);
            }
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

fn apply_attrs(vm: &mut Vm, obj: &Value, node: &LayoutNode, ctx: &Ctx) {
    let Some(cls) = class_of(obj) else { return };
    let attrs = effective_attrs(vm, node, ctx);
    let cfg = &ctx.cfg;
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
    for (raw_name, val) in &attrs {
        match raw_name.as_str() {
            "id" => {
                let id = match val {
                    AttrValue::Ref(r) => Some(*r as i32),
                    AttrValue::Int(i) => Some(*i),
                    AttrValue::Str(s) => {
                        let t = s.trim();
                        if let Some(name) = t.strip_prefix("@id/") {
                            vm.resources()
                                .and_then(|r| r.find("id", name.trim()))
                                .map(|id| id as i32)
                        } else {
                            t.strip_prefix("0x")
                                .and_then(|h| u32::from_str_radix(h, 16).ok())
                                .map(|id| id as i32)
                        }
                    }
                    _ => None,
                };
                if let Some(id) = id {
                    set_int_attr(vm, &cls, obj, "setId", "id", id);
                }
            }
            "text" => {
                if let Some(s) = as_text(vm, val, cfg) {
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
                if let Some(c) = as_color(vm, val, cfg) {
                    apply_text_color(vm, &cls, obj, c);
                }
            }
            "textSize" => {
                if let Some(px) = as_text_size(vm, val, cfg) {
                    if vm
                        .call_method(&cls, "setTextSize", "(F)V", &[obj.clone(), Value::Float(px)])
                        .is_err()
                    {
                        vm.field_set(obj, "textSize", Value::Float(px));
                    }
                }
            }
            "background" => apply_background(vm, &cls, obj, val, ctx),
            "orientation" => {
                let o = as_int(vm, val, cfg).or_else(|| match val {
                    AttrValue::Str(s) if s.eq_ignore_ascii_case("horizontal") => Some(0),
                    AttrValue::Str(s) if s.eq_ignore_ascii_case("vertical") => Some(1),
                    _ => None,
                });
                if let Some(o) = o {
                    set_int_attr(vm, &cls, obj, "setOrientation", "orientation", o);
                }
            }
            "visibility" => {
                let vis = as_int(vm, val, cfg).or_else(|| match val {
                    AttrValue::Str(s) => match s.trim().to_ascii_lowercase().as_str() {
                        "visible" => Some(0),
                        "invisible" => Some(4),
                        "gone" => Some(8),
                        _ => None,
                    },
                    _ => None,
                });
                if let Some(v) = vis {
                    set_int_attr(vm, &cls, obj, "setVisibility", "visibility", v);
                }
            }
            "enabled" => {
                if let Some(b) = as_bool(vm, val, cfg) {
                    if vm
                        .call_method(&cls, "setEnabled", "(Z)V", &[obj.clone(), Value::Int(b as i32)])
                        .is_err()
                    {
                        vm.field_set(obj, "enabled", Value::Int(b as i32));
                    }
                }
            }
            "padding" => {
                if let Some(p) = as_int(vm, val, cfg) {
                    padding = [p; 4];
                    has_padding = true;
                }
            }
            "paddingLeft" | "paddingStart" => {
                if let Some(p) = as_int(vm, val, cfg) {
                    padding[0] = p;
                    has_padding = true;
                }
            }
            "paddingTop" => {
                if let Some(p) = as_int(vm, val, cfg) {
                    padding[1] = p;
                    has_padding = true;
                }
            }
            "paddingRight" | "paddingEnd" => {
                if let Some(p) = as_int(vm, val, cfg) {
                    padding[2] = p;
                    has_padding = true;
                }
            }
            "paddingBottom" => {
                if let Some(p) = as_int(vm, val, cfg) {
                    padding[3] = p;
                    has_padding = true;
                }
            }
            "paddingHorizontal" => {
                if let Some(p) = as_int(vm, val, cfg) {
                    pad_h = p;
                    has_padding = true;
                }
            }
            "paddingVertical" => {
                if let Some(p) = as_int(vm, val, cfg) {
                    pad_v = p;
                    has_padding = true;
                }
            }
            "hint" => {
                if let Some(s) = as_text(vm, val, cfg) {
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
                    let _ = called;
                    vm.field_set(obj, "hint", sv);
                }
            }
            "checked" => {
                if let Some(b) = as_bool(vm, val, cfg) {
                    if vm
                        .call_method(&cls, "setChecked", "(Z)V", &[obj.clone(), Value::Int(b as i32)])
                        .is_err()
                    {
                        vm.field_set(obj, "checked", Value::Int(b as i32));
                    }
                }
            }
            "gravity" => {
                if let Some(g) = as_gravity(vm, val, cfg) {
                    set_int_attr(vm, &cls, obj, "setGravity", "gravity", g);
                }
            }
            "maxLines" => {
                if let Some(n) = as_int(vm, val, cfg) {
                    set_int_attr(vm, &cls, obj, "setMaxLines", "maxLines", n);
                }
            }
            "singleLine" => {
                if let Some(b) = as_bool(vm, val, cfg) {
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
                all_caps = as_bool(vm, val, cfg);
            }
            "inputType" => {
                if let Some(t) = as_int(vm, val, cfg) {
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
                if let AttrValue::Ref(r) = val {
                    let is_drawable = vm
                        .resources()
                        .map(|res| res.type_name(*r).as_deref() == Some("drawable"))
                        .unwrap_or(false);
                    if is_drawable {
                        let _ = vm.call_method(
                            &cls,
                            "setImageResource",
                            "(I)V",
                            &[obj.clone(), Value::Int(*r as i32)],
                        );
                    }
                }
            }
            "layout_width" => {
                if let Some(w) = as_layout_dim(vm, val, cfg) {
                    layout_w = Some(w);
                    has_layout = true;
                }
            }
            "layout_height" => {
                if let Some(h) = as_layout_dim(vm, val, cfg) {
                    layout_h = Some(h);
                    has_layout = true;
                }
            }
            "layout_weight" | "weight" => {
                if let Some(w) = as_f32(vm, val, cfg) {
                    layout_weight = Some(w);
                    has_layout = true;
                }
            }
            "layout_margin" => {
                if let Some(m) = as_int(vm, val, cfg) {
                    margins = [Some(m); 4];
                    has_layout = true;
                }
            }
            "layout_marginLeft" | "layout_marginStart" => {
                if let Some(m) = as_int(vm, val, cfg) {
                    margins[0] = Some(m);
                    has_layout = true;
                }
            }
            "layout_marginTop" => {
                if let Some(m) = as_int(vm, val, cfg) {
                    margins[1] = Some(m);
                    has_layout = true;
                }
            }
            "layout_marginRight" | "layout_marginEnd" => {
                if let Some(m) = as_int(vm, val, cfg) {
                    margins[2] = Some(m);
                    has_layout = true;
                }
            }
            "layout_marginBottom" => {
                if let Some(m) = as_int(vm, val, cfg) {
                    margins[3] = Some(m);
                    has_layout = true;
                }
            }
            "layout_marginHorizontal" => {
                if let Some(m) = as_int(vm, val, cfg) {
                    margin_pad[0] = m;
                    has_layout = true;
                }
            }
            "layout_marginVertical" => {
                if let Some(m) = as_int(vm, val, cfg) {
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
