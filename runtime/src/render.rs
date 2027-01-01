// SPDX-License-Identifier: GPL-3.0-or-later
//! Headless renderer for the stub View tree: indented text tree and
//! escaped minimal HTML.

use crate::vm::{Value, Vm};

const MAX_DEPTH: usize = 128;
const VISIBILITY_INVISIBLE: i32 = 4;
const VISIBILITY_GONE: i32 = 8;
const ORIENTATION_HORIZONTAL: i32 = 0;

struct Node {
    class: String,
    id: i32,
    visible: bool,
    invisible: bool,
    text: Option<String>,
    hint: Option<String>,
    checked: Option<bool>,
    horizontal: bool,
    child_count: Option<usize>,
    children: Vec<Node>,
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

fn as_i32(v: Option<Value>) -> i32 {
    match v {
        Some(Value::Int(i)) => i,
        Some(Value::Long(l)) => l as i32,
        _ => 0,
    }
}

fn as_bool(v: Option<Value>) -> Option<bool> {
    match v {
        Some(Value::Int(i)) => Some(i != 0),
        Some(Value::Long(l)) => Some(l != 0),
        _ => None,
    }
}

/// Read a `CharSequence`/`String` returning method, trying both return types.
fn call_string_optional(
    vm: &mut Vm,
    class: &str,
    name: &str,
    value: &Value,
) -> Result<Option<String>, String> {
    for proto in ["()Ljava/lang/CharSequence;", "()Ljava/lang/String;"] {
        let res = call_optional(vm, class, name, proto, &[value.clone()])?;
        match res {
            Some(Value::Null) => return Ok(None),
            Some(v) => return Ok(Some(vm.value_text(&v))),
            None => continue,
        }
    }
    Ok(None)
}

fn build_tree(vm: &mut Vm, value: &Value, depth: usize) -> Result<Node, String> {
    if depth > MAX_DEPTH {
        return Err("view tree too deep".into());
    }
    let class_desc = match value {
        Value::Object(o) => o.borrow().class.clone(),
        Value::Null => return Err("cannot render null view".into()),
        other => return Err(format!("cannot render non-view value: {other:?}")),
    };
    let id = as_i32(call_optional(vm, &class_desc, "getId", "()I", &[value.clone()])?);
    let visibility = as_i32(call_optional(
        vm,
        &class_desc,
        "getVisibility",
        "()I",
        &[value.clone()],
    )?);
    let text = match call_optional(
        vm,
        &class_desc,
        "getText",
        "()Ljava/lang/String;",
        &[value.clone()],
    )? {
        Some(v) if !matches!(v, Value::Null) => Some(vm.value_text(&v)),
        _ => None,
    };
    let hint = call_string_optional(vm, &class_desc, "getHint", value)?
        .filter(|h| !h.is_empty());
    let checked = as_bool(call_optional(
        vm,
        &class_desc,
        "isChecked",
        "()Z",
        &[value.clone()],
    )?);
    let horizontal = match call_optional(
        vm,
        &class_desc,
        "getOrientation",
        "()I",
        &[value.clone()],
    )? {
        Some(v) => as_i32(Some(v)) == ORIENTATION_HORIZONTAL,
        None => false,
    };
    let mut child_count = None;
    let mut children = Vec::new();
    if let Some(count) = call_optional(
        vm,
        &class_desc,
        "getChildCount",
        "()I",
        &[value.clone()],
    )? {
        let count = as_i32(Some(count)).max(0);
        child_count = Some(count as usize);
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
            let node = build_tree(vm, &child, depth + 1)?;
            if node.visible {
                children.push(node);
            }
        }
    }
    Ok(Node {
        class: simple_name(&class_desc),
        id,
        visible: visibility != VISIBILITY_GONE,
        invisible: visibility == VISIBILITY_INVISIBLE,
        text,
        hint,
        checked,
        horizontal,
        child_count,
        children,
    })
}

fn quote_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

/// State flags shown on a node. Defaults (visible, vertical, non-empty) stay
/// implicit so unchanged views render exactly as before.
fn flags(node: &Node) -> Vec<String> {
    let mut flags = Vec::new();
    if node.horizontal {
        flags.push("horizontal".to_string());
    }
    if let Some(checked) = node.checked {
        flags.push(if checked { "checked" } else { "unchecked" }.to_string());
    }
    if node.child_count == Some(0) {
        flags.push("0 children".to_string());
    }
    if node.invisible {
        flags.push("invisible".to_string());
    }
    flags
}

fn text_lines(node: &Node, depth: usize, lines: &mut Vec<String>) {
    let mut line = String::new();
    for _ in 0..depth {
        line.push_str("  ");
    }
    line.push_str(&node.class);
    if node.id != 0 {
        line.push('#');
        line.push_str(&node.id.to_string());
    }
    let flags = flags(node);
    if !flags.is_empty() {
        line.push_str(" [");
        line.push_str(&flags.join(", "));
        line.push(']');
    }
    if let Some(h) = &node.hint {
        line.push_str(" hint=");
        line.push_str(&quote_text(h));
    }
    if let Some(t) = &node.text {
        line.push(' ');
        line.push_str(&quote_text(t));
    }
    lines.push(line);
    for child in &node.children {
        text_lines(child, depth + 1, lines);
    }
}

fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
    out
}

fn html_node(node: &Node) -> String {
    let mut out = String::new();
    out.push_str("<div class=\"");
    out.push_str(&escape_html(&node.class));
    out.push('"');
    if node.id != 0 {
        out.push_str(" data-id=\"");
        out.push_str(&node.id.to_string());
        out.push('"');
    }
    if let Some(checked) = node.checked {
        out.push_str(" data-type=\"checkbox\" data-checked=\"");
        out.push_str(if checked { "true" } else { "false" });
        out.push('"');
    } else if node.hint.is_some() || node.class.contains("EditText") {
        out.push_str(" data-type=\"edit\"");
        if let Some(h) = &node.hint {
            out.push_str(" data-hint=\"");
            out.push_str(&escape_html(h));
            out.push('"');
        }
    }
    if node.horizontal {
        out.push_str(" data-orientation=\"horizontal\" style=\"display:flex;flex-direction:row\"");
    }
    if node.child_count == Some(0) {
        out.push_str(" data-children=\"0\"");
    }
    if node.invisible {
        out.push_str(" data-visibility=\"invisible\"");
    }
    out.push('>');
    if let Some(t) = &node.text {
        out.push_str(&escape_html(t));
    }
    for child in &node.children {
        out.push_str(&html_node(child));
    }
    out.push_str("</div>");
    out
}

pub fn render_text(vm: &mut Vm, root: &Value) -> Result<String, String> {
    let tree = build_tree(vm, root, 0)?;
    let mut lines = Vec::new();
    text_lines(&tree, 0, &mut lines);
    Ok(lines.join("\n"))
}

pub fn render_html(vm: &mut Vm, root: &Value) -> Result<String, String> {
    let tree = build_tree(vm, root, 0)?;
    Ok(html_node(&tree))
}
