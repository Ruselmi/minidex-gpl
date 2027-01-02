// SPDX-License-Identifier: GPL-3.0-or-later
//! M7.3 minimal WebView support: a self-contained HTML parser/renderer (plain
//! text lines and RGBA pixels) plus WebView navigation, settings, history and
//! the JavaScript interface bridge. No external crates and no network access:
//! http/https loads only consult an injected fetcher.

use crate::surface::{Rgb, Surface};
use std::fmt;

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WebViewErrorKind {
    UnsupportedScheme,
    InvalidUrl,
    InvalidDataUrl,
    Network,
    JavascriptDisabled,
    JavascriptError,
    UnknownInterface,
    UnknownMethod,
    InvalidSetting,
    MissingElement,
    UnsupportedOperation,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebViewError {
    pub kind: WebViewErrorKind,
    pub message: String,
}

impl WebViewError {
    pub fn new(kind: WebViewErrorKind, message: impl Into<String>) -> WebViewError {
        WebViewError {
            kind,
            message: message.into(),
        }
    }
}

impl fmt::Display for WebViewError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}: {}", self.kind, self.message)
    }
}

impl std::error::Error for WebViewError {}

// ---------------------------------------------------------------------------
// Entity decoding
// ---------------------------------------------------------------------------

fn named_entity(name: &str) -> Option<&'static str> {
    Some(match name {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        "nbsp" => "\u{00a0}",
        "copy" => "\u{00a9}",
        "reg" => "\u{00ae}",
        "trade" => "\u{2122}",
        "hellip" => "\u{2026}",
        "mdash" => "\u{2014}",
        "ndash" => "\u{2013}",
        "lsquo" => "\u{2018}",
        "rsquo" => "\u{2019}",
        "ldquo" => "\u{201c}",
        "rdquo" => "\u{201d}",
        "bull" => "\u{2022}",
        "middot" => "\u{00b7}",
        "times" => "\u{00d7}",
        "divide" => "\u{00f7}",
        "deg" => "\u{00b0}",
        "euro" => "\u{20ac}",
        "pound" => "\u{00a3}",
        "yen" => "\u{00a5}",
        "cent" => "\u{00a2}",
        "laquo" => "\u{00ab}",
        "raquo" => "\u{00bb}",
        "larr" => "\u{2190}",
        "rarr" => "\u{2192}",
        "uarr" => "\u{2191}",
        "darr" => "\u{2193}",
        "frac12" => "\u{00bd}",
        "frac14" => "\u{00bc}",
        "frac34" => "\u{00be}",
        "sup2" => "\u{00b2}",
        "sup3" => "\u{00b3}",
        "micro" => "\u{00b5}",
        _ => return None,
    })
}

/// Decode HTML entities: the named basics plus decimal (`&#123;`) and hex
/// (`&#x1F600;`) character references. Unknown entities stay literal.
pub fn decode_entities(input: &str) -> String {
    if !input.contains('&') {
        return input.to_string();
    }
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < input.len() {
        let rest = &input[i..];
        let ch = rest.chars().next().unwrap();
        if ch != '&' {
            out.push(ch);
            i += ch.len_utf8();
            continue;
        }
        if let Some((decoded, consumed)) = decode_entity_at(rest) {
            out.push_str(&decoded);
            i += consumed;
        } else {
            out.push('&');
            i += 1;
        }
    }
    out
}

fn decode_entity_at(rest: &str) -> Option<(String, usize)> {
    let semi = rest[..rest.len().min(40)].find(';')?;
    if semi < 2 {
        return None;
    }
    let body = &rest[1..semi];
    if let Some(num) = body.strip_prefix('#') {
        let (radix, digits) = if let Some(hex) = num.strip_prefix('x').or_else(|| num.strip_prefix('X')) {
            (16, hex)
        } else {
            (10, num)
        };
        if digits.is_empty() {
            return None;
        }
        let value = u32::from_str_radix(digits, radix).ok()?;
        let c = char::from_u32(value).unwrap_or('\u{fffd}');
        return Some((c.to_string(), semi + 1));
    }
    let decoded = named_entity(&body.to_ascii_lowercase())?;
    Some((decoded.to_string(), semi + 1))
}

fn collapse_ws(s: &str) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        if ch.is_whitespace() {
            if !out.is_empty() && !out.ends_with(' ') {
                out.push(' ');
            }
        } else {
            out.push(ch);
        }
    }
    out.trim().to_string()
}

// ---------------------------------------------------------------------------
// CSS (inline style attribute + presentational attributes)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum CssLength {
    Px(f32),
    Percent(f32),
    Auto,
}

impl CssLength {
    pub fn parse(value: &str) -> Option<CssLength> {
        let v = value.trim().to_ascii_lowercase();
        if v.is_empty() {
            return None;
        }
        if v == "auto" {
            return Some(CssLength::Auto);
        }
        if let Some(num) = v.strip_suffix('%') {
            return num.trim().parse::<f32>().ok().map(CssLength::Percent);
        }
        if let Some(num) = v.strip_suffix("px") {
            return num.trim().parse::<f32>().ok().map(CssLength::Px);
        }
        if let Some(num) = v.strip_suffix("pt") {
            return num
                .trim()
                .parse::<f32>()
                .ok()
                .map(|n| CssLength::Px(n * 4.0 / 3.0));
        }
        if let Some(num) = v.strip_suffix("em") {
            return num.trim().parse::<f32>().ok().map(|n| CssLength::Px(n * 16.0));
        }
        if let Some(num) = v.strip_suffix("rem") {
            return num.trim().parse::<f32>().ok().map(|n| CssLength::Px(n * 16.0));
        }
        v.parse::<f32>().ok().map(CssLength::Px)
    }

    pub fn resolve(&self, basis: f32) -> Option<f32> {
        match self {
            CssLength::Px(px) => Some(*px),
            CssLength::Percent(p) => Some(basis * p / 100.0),
            CssLength::Auto => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CssDisplay {
    Block,
    Inline,
    InlineBlock,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CssStyle {
    pub color: Option<[u8; 4]>,
    pub background_color: Option<[u8; 4]>,
    pub width: Option<CssLength>,
    pub height: Option<CssLength>,
    pub font_size: Option<i32>,
    pub display: Option<CssDisplay>,
    pub text_align: Option<TextAlign>,
    pub bold: Option<bool>,
}

impl CssStyle {
    pub fn merge_from(&mut self, other: &CssStyle) {
        if other.color.is_some() {
            self.color = other.color;
        }
        if other.background_color.is_some() {
            self.background_color = other.background_color;
        }
        if other.width.is_some() {
            self.width = other.width.clone();
        }
        if other.height.is_some() {
            self.height = other.height.clone();
        }
        if other.font_size.is_some() {
            self.font_size = other.font_size;
        }
        if other.display.is_some() {
            self.display = other.display;
        }
        if other.text_align.is_some() {
            self.text_align = other.text_align;
        }
        if other.bold.is_some() {
            self.bold = other.bold;
        }
    }
}

/// Parse an inline `style="..."` attribute into a [`CssStyle`].
pub fn parse_inline_style(css: &str) -> CssStyle {
    let mut style = CssStyle::default();
    for decl in css.split(';') {
        let decl = decl.trim();
        if decl.is_empty() {
            continue;
        }
        let (prop, value) = match decl.split_once(':') {
            Some(pair) => pair,
            None => continue,
        };
        let prop = prop.trim().to_ascii_lowercase();
        let mut value = value.trim();
        if let Some(idx) = value.to_ascii_lowercase().find("!important") {
            value = value[..idx].trim();
        }
        if value.is_empty() {
            continue;
        }
        match prop.as_str() {
            "color" => {
                if let Some(c) = parse_css_color(value) {
                    style.color = Some(c);
                }
            }
            "background" | "background-color" => {
                // `background: #fff url(...)` -> first parsable color token.
                let parsed = parse_css_color(value).or_else(|| {
                    value
                        .split_whitespace()
                        .find_map(parse_css_color)
                });
                if let Some(c) = parsed {
                    style.background_color = Some(c);
                }
            }
            "width" => style.width = CssLength::parse(value),
            "height" => style.height = CssLength::parse(value),
            "font-size" => {
                let lower = value.to_ascii_lowercase();
                let px = if let Some(num) = lower.strip_suffix("px") {
                    num.trim().parse::<f32>().ok()
                } else if let Some(num) = lower.strip_suffix("em") {
                    num.trim().parse::<f32>().ok().map(|n| n * 16.0)
                } else if let Some(num) = lower.strip_suffix('%') {
                    num.trim().parse::<f32>().ok().map(|n| n * 16.0 / 100.0)
                } else {
                    lower.parse::<f32>().ok()
                };
                if let Some(px) = px {
                    style.font_size = Some(px.round().clamp(6.0, 256.0) as i32);
                }
            }
            "display" => {
                style.display = match value.to_ascii_lowercase().as_str() {
                    "none" => Some(CssDisplay::None),
                    "block" => Some(CssDisplay::Block),
                    "inline-block" => Some(CssDisplay::InlineBlock),
                    "inline" => Some(CssDisplay::Inline),
                    _ => None,
                };
            }
            "text-align" => {
                style.text_align = match value.to_ascii_lowercase().as_str() {
                    "left" => Some(TextAlign::Left),
                    "center" => Some(TextAlign::Center),
                    "right" => Some(TextAlign::Right),
                    _ => None,
                };
            }
            "font-weight" => {
                let v = value.to_ascii_lowercase();
                style.bold = Some(v == "bold" || v.parse::<i32>().map(|n| n >= 600).unwrap_or(false));
            }
            _ => {}
        }
    }
    style
}

/// Parse a CSS color: hex (`#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`),
/// `rgb()`/`rgba()`, `transparent`, or a basic named color.
pub fn parse_css_color(value: &str) -> Option<[u8; 4]> {
    let v = value.trim().to_ascii_lowercase();
    if v.is_empty() {
        return None;
    }
    match v.as_str() {
        "transparent" => return Some([0, 0, 0, 0]),
        "black" => return Some([0, 0, 0, 255]),
        "white" => return Some([255, 255, 255, 255]),
        "red" => return Some([255, 0, 0, 255]),
        "green" => return Some([0, 128, 0, 255]),
        "lime" => return Some([0, 255, 0, 255]),
        "blue" => return Some([0, 0, 255, 255]),
        "yellow" => return Some([255, 255, 0, 255]),
        "orange" => return Some([255, 165, 0, 255]),
        "purple" => return Some([128, 0, 128, 255]),
        "pink" => return Some([255, 192, 203, 255]),
        "cyan" | "aqua" => return Some([0, 255, 255, 255]),
        "magenta" | "fuchsia" => return Some([255, 0, 255, 255]),
        "gray" | "grey" => return Some([128, 128, 128, 255]),
        "silver" => return Some([192, 192, 192, 255]),
        "maroon" => return Some([128, 0, 0, 255]),
        "olive" => return Some([128, 128, 0, 255]),
        "navy" => return Some([0, 0, 128, 255]),
        "teal" => return Some([0, 128, 128, 255]),
        "darkgray" | "darkgrey" => return Some([169, 169, 169, 255]),
        "lightgray" | "lightgrey" => return Some([211, 211, 211, 255]),
        _ => {}
    }
    if let Some(hex) = v.strip_prefix('#') {
        let bytes: Vec<u8> = hex
            .bytes()
            .map(|b| match b {
                b'0'..=b'9' => Some(b - b'0'),
                b'a'..=b'f' => Some(b - b'a' + 10),
                _ => None,
            })
            .collect::<Option<Vec<u8>>>()?;
        let nib = |b: u8| b * 17;
        return match bytes.len() {
            3 => Some([nib(bytes[0]), nib(bytes[1]), nib(bytes[2]), 255]),
            4 => Some([nib(bytes[0]), nib(bytes[1]), nib(bytes[2]), nib(bytes[3])]),
            6 => Some([
                bytes[0] * 16 + bytes[1],
                bytes[2] * 16 + bytes[3],
                bytes[4] * 16 + bytes[5],
                255,
            ]),
            8 => Some([
                bytes[0] * 16 + bytes[1],
                bytes[2] * 16 + bytes[3],
                bytes[4] * 16 + bytes[5],
                bytes[6] * 16 + bytes[7],
            ]),
            _ => None,
        };
    }
    if let Some(inner) = v.strip_prefix("rgb(").or_else(|| v.strip_prefix("rgba(")) {
        let inner = inner.strip_suffix(')')?;
        let parts: Vec<&str> = inner.split(',').map(|p| p.trim()).collect();
        if parts.len() != 3 && parts.len() != 4 {
            return None;
        }
        let comp = |p: &str| -> Option<u8> {
            if let Some(pct) = p.strip_suffix('%') {
                let n: f32 = pct.trim().parse().ok()?;
                Some((n * 255.0 / 100.0).round().clamp(0.0, 255.0) as u8)
            } else {
                let n: f32 = p.parse().ok()?;
                Some(n.round().clamp(0.0, 255.0) as u8)
            }
        };
        let r = comp(parts[0])?;
        let g = comp(parts[1])?;
        let b = comp(parts[2])?;
        let a = if parts.len() == 4 {
            let p = parts[3];
            if let Some(pct) = p.strip_suffix('%') {
                let n: f32 = pct.trim().parse().ok()?;
                (n * 2.55).round().clamp(0.0, 255.0) as u8
            } else {
                let n: f32 = p.parse().ok()?;
                (n * 255.0).round().clamp(0.0, 255.0) as u8
            }
        } else {
            255
        };
        return Some([r, g, b, a]);
    }
    None
}

fn parse_px_attr(value: &str) -> Option<i32> {
    let v = value.trim().to_ascii_lowercase();
    let num = v.strip_suffix("px").unwrap_or(&v);
    num.trim().parse::<f32>().ok().map(|n| n.round() as i32)
}

// ---------------------------------------------------------------------------
// DOM
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Element(Element),
    Text(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Element {
    pub tag: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<Node>,
}

impl Element {
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    pub fn has_attr(&self, name: &str) -> bool {
        self.attrs.iter().any(|(k, _)| k == name)
    }

    pub fn set_attr(&mut self, name: &str, value: &str) {
        if let Some((_, v)) = self.attrs.iter_mut().find(|(k, _)| k == name) {
            *v = value.to_string();
        } else {
            self.attrs.push((name.to_string(), value.to_string()));
        }
    }

    pub fn remove_attr(&mut self, name: &str) {
        self.attrs.retain(|(k, _)| k != name);
    }

    pub fn id(&self) -> Option<&str> {
        self.attr("id")
    }

    pub fn class(&self) -> Option<&str> {
        self.attr("class")
    }

    /// Inline style, presentational attributes, then the `style` attribute.
    pub fn computed_style(&self) -> CssStyle {
        let mut style = CssStyle::default();
        if let Some(c) = self.attr("bgcolor").and_then(parse_css_color) {
            style.background_color = Some(c);
        }
        if let Some(c) = self.attr("color").and_then(parse_css_color) {
            style.color = Some(c);
        }
        if let Some(w) = self.attr("width").and_then(parse_px_attr) {
            style.width = Some(CssLength::Px(w as f32));
        }
        if let Some(h) = self.attr("height").and_then(parse_px_attr) {
            style.height = Some(CssLength::Px(h as f32));
        }
        if self.tag == "center" {
            style.text_align = Some(TextAlign::Center);
        }
        if let Some(css) = self.attr("style") {
            style.merge_from(&parse_inline_style(css));
        }
        style
    }

    pub fn is_display_none(&self) -> bool {
        self.computed_style().display == Some(CssDisplay::None)
    }

    /// Raw concatenated text of all descendants.
    pub fn text_content(&self) -> String {
        let mut out = String::new();
        collect_text_content(&self.children, &mut out);
        out
    }

    pub fn find_by_id(&self, id: &str) -> Option<&Element> {
        if self.id() == Some(id) {
            return Some(self);
        }
        for child in &self.children {
            if let Node::Element(el) = child {
                if let Some(found) = el.find_by_id(id) {
                    return Some(found);
                }
            }
        }
        None
    }

    pub fn find_by_id_mut(&mut self, id: &str) -> Option<&mut Element> {
        if self.id() == Some(id) {
            return Some(self);
        }
        for child in &mut self.children {
            if let Node::Element(el) = child {
                if let Some(found) = el.find_by_id_mut(id) {
                    return Some(found);
                }
            }
        }
        None
    }
}

fn collect_text_content(nodes: &[Node], out: &mut String) {
    for node in nodes {
        match node {
            Node::Text(t) => out.push_str(t),
            Node::Element(el) => collect_text_content(&el.children, out),
        }
    }
}

fn find_title_element(nodes: &[Node]) -> Option<String> {
    for node in nodes {
        if let Node::Element(el) = node {
            if el.tag == "title" {
                return Some(collapse_ws(&el.text_content()));
            }
            if let Some(t) = find_title_element(&el.children) {
                return Some(t);
            }
        }
    }
    None
}

fn set_title_element(nodes: &mut [Node], title: &str) -> bool {
    for node in nodes {
        if let Node::Element(el) = node {
            if el.tag == "title" {
                el.children = vec![Node::Text(title.to_string())];
                return true;
            }
            if set_title_element(&mut el.children, title) {
                return true;
            }
        }
    }
    false
}

fn find_element<'a>(nodes: &'a [Node], tag: &str) -> Option<&'a Element> {
    for node in nodes {
        if let Node::Element(el) = node {
            if el.tag == tag {
                return Some(el);
            }
            if let Some(found) = find_element(&el.children, tag) {
                return Some(found);
            }
        }
    }
    None
}

fn find_element_mut<'a>(nodes: &'a mut [Node], tag: &str) -> Option<&'a mut Element> {
    for node in nodes {
        if let Node::Element(el) = node {
            if el.tag == tag {
                return Some(el);
            }
            if let Some(found) = find_element_mut(&mut el.children, tag) {
                return Some(found);
            }
        }
    }
    None
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkInfo {
    pub href: String,
    pub text: String,
    pub id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageInfo {
    pub src: String,
    pub alt: String,
    pub width: Option<i32>,
    pub height: Option<i32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InputInfo {
    pub tag: String,
    pub input_type: String,
    pub name: String,
    pub id: Option<String>,
    pub value: Option<String>,
    pub placeholder: Option<String>,
    pub required: bool,
    pub checked: bool,
    pub disabled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormInfo {
    pub action: Option<String>,
    pub method: String,
    pub id: Option<String>,
    pub name: Option<String>,
    pub inputs: Vec<InputInfo>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Document {
    pub nodes: Vec<Node>,
    pub title: String,
    pub links: Vec<LinkInfo>,
    pub images: Vec<ImageInfo>,
    pub forms: Vec<FormInfo>,
}

impl Document {
    pub fn parse(html: &str) -> Document {
        let nodes = parse_html_fragment(html);
        let mut doc = Document {
            nodes,
            title: String::new(),
            links: Vec::new(),
            images: Vec::new(),
            forms: Vec::new(),
        };
        doc.extract();
        doc
    }

    /// Re-scan the DOM for title/links/images/forms after a mutation. The
    /// title is only overwritten when a `<title>` element exists.
    pub fn extract(&mut self) {
        if let Some(title) = find_title_element(&self.nodes) {
            self.title = title;
        }
        let mut links = Vec::new();
        let mut images = Vec::new();
        let mut forms = Vec::new();
        collect_links(&self.nodes, &mut links);
        collect_images(&self.nodes, &mut images);
        collect_forms(&self.nodes, &mut forms);
        self.links = links;
        self.images = images;
        self.forms = forms;
    }

    pub fn find_by_id(&self, id: &str) -> Option<&Element> {
        for node in &self.nodes {
            if let Node::Element(el) = node {
                if let Some(found) = el.find_by_id(id) {
                    return Some(found);
                }
            }
        }
        None
    }

    pub fn find_by_id_mut(&mut self, id: &str) -> Option<&mut Element> {
        for node in &mut self.nodes {
            if let Node::Element(el) = node {
                if let Some(found) = el.find_by_id_mut(id) {
                    return Some(found);
                }
            }
        }
        None
    }

    pub fn find_element(&self, tag: &str) -> Option<&Element> {
        find_element(&self.nodes, &tag.to_ascii_lowercase())
    }

    pub fn find_element_mut(&mut self, tag: &str) -> Option<&mut Element> {
        find_element_mut(&mut self.nodes, &tag.to_ascii_lowercase())
    }

    pub fn set_title(&mut self, title: &str) {
        self.title = title.to_string();
        set_title_element(&mut self.nodes, title);
    }

    /// Visible text rendered as plain lines.
    pub fn render_text(&self) -> String {
        render_nodes_text(&self.nodes)
    }

    /// Render the document into an RGBA image.
    pub fn render_image(&self, width: i32, height: i32) -> RgbaImage {
        render_document_rgba(self, width, height)
    }
}

fn collect_links(nodes: &[Node], out: &mut Vec<LinkInfo>) {
    for node in nodes {
        if let Node::Element(el) = node {
            if el.tag == "a" {
                if let Some(href) = el.attr("href") {
                    out.push(LinkInfo {
                        href: href.trim().to_string(),
                        text: collapse_ws(&el.text_content()),
                        id: el.id().map(|s| s.to_string()),
                    });
                }
            }
            collect_links(&el.children, out);
        }
    }
}

fn collect_images(nodes: &[Node], out: &mut Vec<ImageInfo>) {
    for node in nodes {
        if let Node::Element(el) = node {
            if el.tag == "img" {
                if let Some(src) = el.attr("src") {
                    out.push(ImageInfo {
                        src: src.trim().to_string(),
                        alt: el.attr("alt").unwrap_or("").to_string(),
                        width: el
                            .attr("width")
                            .and_then(parse_px_attr)
                            .or_else(|| match el.computed_style().width {
                                Some(CssLength::Px(px)) => Some(px.round() as i32),
                                _ => None,
                            }),
                        height: el
                            .attr("height")
                            .and_then(parse_px_attr)
                            .or_else(|| match el.computed_style().height {
                                Some(CssLength::Px(px)) => Some(px.round() as i32),
                                _ => None,
                            }),
                    });
                }
            }
            collect_images(&el.children, out);
        }
    }
}

fn collect_inputs(nodes: &[Node], out: &mut Vec<InputInfo>) {
    for node in nodes {
        if let Node::Element(el) = node {
            match el.tag.as_str() {
                "input" | "textarea" | "select" | "button" => {
                    let input_type = if el.tag == "input" {
                        el.attr("type").unwrap_or("text").to_ascii_lowercase()
                    } else {
                        el.tag.clone()
                    };
                    let value = el.attr("value").map(|s| s.to_string()).or_else(|| {
                        if el.tag == "textarea" || el.tag == "button" {
                            let text = collapse_ws(&el.text_content());
                            if text.is_empty() {
                                None
                            } else {
                                Some(text)
                            }
                        } else {
                            None
                        }
                    });
                    out.push(InputInfo {
                        tag: el.tag.clone(),
                        input_type,
                        name: el.attr("name").unwrap_or("").to_string(),
                        id: el.id().map(|s| s.to_string()),
                        value,
                        placeholder: el.attr("placeholder").map(|s| s.to_string()),
                        required: el.has_attr("required"),
                        checked: el.has_attr("checked"),
                        disabled: el.has_attr("disabled"),
                    });
                }
                _ => {}
            }
            collect_inputs(&el.children, out);
        }
    }
}

fn collect_forms(nodes: &[Node], out: &mut Vec<FormInfo>) {
    for node in nodes {
        if let Node::Element(el) = node {
            if el.tag == "form" {
                let mut inputs = Vec::new();
                collect_inputs(&el.children, &mut inputs);
                out.push(FormInfo {
                    action: el.attr("action").map(|s| s.trim().to_string()),
                    method: el
                        .attr("method")
                        .unwrap_or("get")
                        .trim()
                        .to_ascii_lowercase(),
                    id: el.id().map(|s| s.to_string()),
                    name: el.attr("name").map(|s| s.to_string()),
                    inputs,
                });
            }
            collect_forms(&el.children, out);
        }
    }
}

/// Serialize nodes back to HTML (used by `innerHTML` reads).
pub fn serialize_nodes(nodes: &[Node]) -> String {
    let mut out = String::new();
    for node in nodes {
        match node {
            Node::Text(t) => out.push_str(&escape_html(t)),
            Node::Element(el) => {
                out.push('<');
                out.push_str(&el.tag);
                for (k, v) in &el.attrs {
                    out.push(' ');
                    out.push_str(k);
                    out.push_str("=\"");
                    out.push_str(&escape_html(v));
                    out.push('"');
                }
                out.push('>');
                if !is_void_tag(&el.tag) {
                    out.push_str(&serialize_nodes(&el.children));
                    out.push_str("</");
                    out.push_str(&el.tag);
                    out.push('>');
                }
            }
        }
    }
    out
}

fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}

// ---------------------------------------------------------------------------
// HTML parser
// ---------------------------------------------------------------------------

fn is_void_tag(tag: &str) -> bool {
    matches!(
        tag,
        "area" | "base" | "br" | "col" | "embed" | "hr" | "img" | "input" | "link" | "meta"
            | "param" | "source" | "track" | "wbr"
    )
}

fn is_raw_text_tag(tag: &str) -> bool {
    matches!(tag, "script" | "style" | "title" | "textarea")
}

fn is_block_tag(tag: &str) -> bool {
    matches!(
        tag,
        "address"
            | "article"
            | "aside"
            | "blockquote"
            | "dd"
            | "div"
            | "dl"
            | "dt"
            | "fieldset"
            | "figcaption"
            | "figure"
            | "footer"
            | "form"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "header"
            | "hr"
            | "li"
            | "main"
            | "nav"
            | "ol"
            | "p"
            | "pre"
            | "section"
            | "table"
            | "tbody"
            | "td"
            | "tfoot"
            | "th"
            | "thead"
            | "tr"
            | "ul"
    )
}

fn is_special_block_tag(tag: &str) -> bool {
    matches!(
        tag,
        "p" | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "div"
            | "section"
            | "article"
            | "header"
            | "footer"
            | "main"
            | "nav"
            | "aside"
            | "blockquote"
            | "pre"
            | "form"
            | "fieldset"
            | "figure"
            | "address"
            | "table"
            | "ul"
            | "ol"
            | "dl"
    )
}

struct Parser<'a> {
    src: &'a str,
    lower: String,
    pos: usize,
    stack: Vec<Element>,
    root: Vec<Node>,
}

impl<'a> Parser<'a> {
    fn new(src: &'a str) -> Parser<'a> {
        Parser {
            src,
            lower: src.to_ascii_lowercase(),
            pos: 0,
            stack: Vec::new(),
            root: Vec::new(),
        }
    }

    fn append_node(&mut self, node: Node) {
        if let Some(top) = self.stack.last_mut() {
            top.children.push(node);
        } else {
            self.root.push(node);
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.src.len() {
            let ch = self.src[self.pos..].chars().next().unwrap();
            if ch.is_whitespace() {
                self.pos += ch.len_utf8();
            } else {
                break;
            }
        }
    }

    fn read_name(&mut self) -> String {
        let start = self.pos;
        while self.pos < self.src.len() {
            let ch = self.src[self.pos..].chars().next().unwrap();
            if ch.is_whitespace() || ch == '>' || ch == '/' || ch == '<' {
                break;
            }
            self.pos += ch.len_utf8();
        }
        self.src[start..self.pos].to_ascii_lowercase()
    }

    fn read_attr_name(&mut self) -> String {
        let start = self.pos;
        while self.pos < self.src.len() {
            let ch = self.src[self.pos..].chars().next().unwrap();
            if ch.is_whitespace() || ch == '=' || ch == '>' || ch == '/' || ch == '<' {
                break;
            }
            self.pos += ch.len_utf8();
        }
        self.src[start..self.pos].to_ascii_lowercase()
    }

    fn read_attrs(&mut self) -> (Vec<(String, String)>, bool) {
        let mut attrs = Vec::new();
        let mut self_closing = false;
        loop {
            self.skip_ws();
            if self.pos >= self.src.len() {
                break;
            }
            let rest = &self.src[self.pos..];
            if rest.starts_with("/>") {
                self.pos += 2;
                self_closing = true;
                break;
            }
            if rest.starts_with('>') {
                self.pos += 1;
                break;
            }
            if rest.starts_with('/') {
                self.pos += 1;
                continue;
            }
            let name = self.read_attr_name();
            if name.is_empty() {
                // Unknown character (e.g. a stray quote): skip it.
                let ch = self.src[self.pos..].chars().next().unwrap();
                self.pos += ch.len_utf8();
                continue;
            }
            self.skip_ws();
            let mut value = String::new();
            if self.pos < self.src.len() && self.src[self.pos..].starts_with('=') {
                self.pos += 1;
                self.skip_ws();
                if self.pos < self.src.len() {
                    let quote = self.src[self.pos..].chars().next().unwrap();
                    if quote == '"' || quote == '\'' {
                        self.pos += quote.len_utf8();
                        let start = self.pos;
                        while self.pos < self.src.len() {
                            let ch = self.src[self.pos..].chars().next().unwrap();
                            if ch == quote {
                                break;
                            }
                            self.pos += ch.len_utf8();
                        }
                        value = decode_entities(&self.src[start..self.pos]);
                        if self.pos < self.src.len() {
                            self.pos += quote.len_utf8();
                        }
                    } else {
                        let start = self.pos;
                        while self.pos < self.src.len() {
                            let ch = self.src[self.pos..].chars().next().unwrap();
                            if ch.is_whitespace() || ch == '>' {
                                break;
                            }
                            if ch == '/' && self.src[self.pos..].starts_with("/>") {
                                break;
                            }
                            self.pos += ch.len_utf8();
                        }
                        value = decode_entities(&self.src[start..self.pos]);
                    }
                }
            }
            attrs.push((name, value));
        }
        (attrs, self_closing)
    }

    fn auto_close(&mut self, tag: &str) {
        loop {
            let top = match self.stack.last() {
                Some(el) => el.tag.clone(),
                None => break,
            };
            let closes = match tag {
                "li" => top == "li",
                "dt" | "dd" => top == "dt" || top == "dd",
                "option" => top == "option",
                "tr" => top == "tr" || top == "td" || top == "th",
                "td" | "th" => top == "td" || top == "th",
                "p" => top == "p",
                _ => is_block_tag(tag) && top == "p",
            };
            if closes {
                let el = self.stack.pop().unwrap();
                self.append_node(Node::Element(el));
            } else {
                break;
            }
        }
    }

    fn close_tag(&mut self, tag: &str) {
        if let Some(idx) = self.stack.iter().rposition(|el| el.tag == tag) {
            while self.stack.len() > idx {
                let el = self.stack.pop().unwrap();
                self.append_node(Node::Element(el));
            }
        }
    }

    fn consume_raw_text(&mut self, tag: &str) {
        let needle = format!("</{}", tag);
        if let Some(rel) = self.lower[self.pos..].find(&needle) {
            let end = self.pos + rel;
            let text = decode_entities(&self.src[self.pos..end]);
            if !text.is_empty() {
                self.append_node(Node::Text(text));
            }
            self.pos = match self.src[end..].find('>') {
                Some(i) => end + i + 1,
                None => self.src.len(),
            };
            self.close_tag(tag);
        } else {
            let text = decode_entities(&self.src[self.pos..]);
            if !text.is_empty() {
                self.append_node(Node::Text(text));
            }
            self.pos = self.src.len();
            self.close_tag(tag);
        }
    }

    fn run(&mut self) {
        while self.pos < self.src.len() {
            let rest = &self.src[self.pos..];
            if rest.starts_with("<!--") {
                self.pos = match rest[4..].find("-->") {
                    Some(i) => self.pos + 4 + i + 3,
                    None => self.src.len(),
                };
                continue;
            }
            if rest.starts_with("<!") || rest.starts_with("<?") {
                self.pos = match rest.find('>') {
                    Some(i) => self.pos + i + 1,
                    None => self.src.len(),
                };
                continue;
            }
            if rest.starts_with("</") {
                self.pos += 2;
                let name = self.read_name();
                self.pos = match self.src[self.pos..].find('>') {
                    Some(i) => self.pos + i + 1,
                    None => self.src.len(),
                };
                if !name.is_empty() {
                    self.close_tag(&name);
                }
                continue;
            }
            let next_is_tag = rest.len() > 1
                && rest.as_bytes()[0] == b'<'
                && rest[1..]
                    .chars()
                    .next()
                    .map(|c| c.is_ascii_alphabetic())
                    .unwrap_or(false);
            if next_is_tag {
                self.pos += 1;
                let tag = self.read_name();
                let (attrs, self_closing) = self.read_attrs();
                self.auto_close(&tag);
                let el = Element {
                    tag: tag.clone(),
                    attrs,
                    children: Vec::new(),
                };
                if is_void_tag(&tag) || self_closing {
                    self.append_node(Node::Element(el));
                } else {
                    self.stack.push(el);
                    if is_raw_text_tag(&tag) {
                        self.consume_raw_text(&tag);
                    }
                }
                continue;
            }
            // Text run (including a stray '<' that does not open a tag).
            let start = self.pos;
            self.pos += 1;
            while self.pos < self.src.len() && !self.src[self.pos..].starts_with('<') {
                let ch = self.src[self.pos..].chars().next().unwrap();
                self.pos += ch.len_utf8();
            }
            let text = decode_entities(&self.src[start..self.pos]);
            if !text.is_empty() {
                self.append_node(Node::Text(text));
            }
        }
        while let Some(el) = self.stack.pop() {
            self.append_node(Node::Element(el));
        }
    }
}

/// Parse an arbitrary HTML fragment into nodes.
pub fn parse_html_fragment(html: &str) -> Vec<Node> {
    let mut parser = Parser::new(html);
    parser.run();
    parser.root
}

/// Parse a full HTML document.
pub fn parse_html(html: &str) -> Document {
    Document::parse(html)
}

// ---------------------------------------------------------------------------
// Plain-text rendering
// ---------------------------------------------------------------------------

fn skip_text_tag(tag: &str) -> bool {
    matches!(
        tag,
        "script"
            | "style"
            | "head"
            | "title"
            | "meta"
            | "link"
            | "noscript"
            | "template"
            | "iframe"
            | "svg"
            | "canvas"
            | "audio"
            | "video"
            | "object"
    )
}

struct TextCollector {
    lines: Vec<String>,
    cur: String,
}

impl TextCollector {
    fn new() -> TextCollector {
        TextCollector {
            lines: Vec::new(),
            cur: String::new(),
        }
    }

    fn push_text(&mut self, text: &str, pre: bool) {
        if pre {
            for ch in text.chars() {
                if ch == '\n' {
                    self.flush();
                } else {
                    self.cur.push(ch);
                }
            }
            return;
        }
        for ch in text.chars() {
            if ch.is_whitespace() {
                if !self.cur.is_empty() && !self.cur.ends_with(' ') {
                    self.cur.push(' ');
                }
            } else {
                self.cur.push(ch);
            }
        }
    }

    fn flush(&mut self) {
        let line = self.cur.trim_end().to_string();
        let line = line.trim_start().to_string();
        self.lines.push(line);
        self.cur.clear();
    }

    fn newline(&mut self) {
        self.flush();
    }

    fn soft_newline(&mut self) {
        if self.cur.trim().is_empty() {
            self.cur.clear();
        } else {
            self.flush();
        }
    }

    fn ensure_blank(&mut self) {
        self.flush();
        if !self.lines.is_empty() && !self.lines.last().unwrap().is_empty() {
            self.lines.push(String::new());
        }
    }

    fn finish(mut self) -> String {
        self.flush();
        let mut lines: Vec<String> = Vec::new();
        for line in self.lines {
            if line.is_empty() {
                if !lines.is_empty() && !lines.last().unwrap().is_empty() {
                    lines.push(String::new());
                }
            } else {
                lines.push(line);
            }
        }
        while lines.last().map(|l| l.is_empty()).unwrap_or(false) {
            lines.pop();
        }
        lines.join("\n")
    }
}

fn collect_visible(nodes: &[Node], col: &mut TextCollector, pre: bool) {
    for node in nodes {
        match node {
            Node::Text(text) => col.push_text(text, pre),
            Node::Element(el) => {
                let tag = el.tag.as_str();
                if skip_text_tag(tag) || el.is_display_none() {
                    continue;
                }
                match tag {
                    "br" => col.newline(),
                    "hr" => col.ensure_blank(),
                    "img" => {}
                    "input" | "select" | "textarea" => {}
                    "li" | "dt" | "dd" => {
                        col.soft_newline();
                        if tag == "li" {
                            col.cur.push_str("- ");
                        }
                        collect_visible(&el.children, col, pre);
                        col.soft_newline();
                    }
                    "tr" => {
                        col.soft_newline();
                        collect_visible(&el.children, col, pre);
                        col.soft_newline();
                    }
                    "td" | "th" => {
                        if !col.cur.is_empty() {
                            col.cur.push(' ');
                        }
                        collect_visible(&el.children, col, pre);
                        col.cur.push(' ');
                    }
                    "pre" => {
                        col.ensure_blank();
                        collect_visible(&el.children, col, true);
                        col.ensure_blank();
                    }
                    _ if is_special_block_tag(tag) => {
                        col.ensure_blank();
                        collect_visible(&el.children, col, pre);
                        col.ensure_blank();
                    }
                    _ if is_block_tag(tag) => {
                        collect_visible(&el.children, col, pre);
                    }
                    _ => {
                        collect_visible(&el.children, col, pre);
                    }
                }
            }
        }
    }
}

pub fn render_nodes_text(nodes: &[Node]) -> String {
    let mut col = TextCollector::new();
    collect_visible(nodes, &mut col, false);
    col.finish()
}

pub fn render_html_text(html: &str) -> String {
    Document::parse(html).render_text()
}

// ---------------------------------------------------------------------------
// RGBA image + minimal painter
// ---------------------------------------------------------------------------

/// RGBA8888 image with top-left origin, matching [`Surface`] conventions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RgbaImage {
    pub width: i32,
    pub height: i32,
    pub pixels: Vec<u8>,
}

impl RgbaImage {
    pub fn new(width: i32, height: i32, background: [u8; 4]) -> RgbaImage {
        let width = width.max(0);
        let height = height.max(0);
        let mut pixels = Vec::with_capacity((width * height * 4) as usize);
        for _ in 0..width * height {
            pixels.extend_from_slice(&background);
        }
        RgbaImage {
            width,
            height,
            pixels,
        }
    }

    pub fn set_pixel(&mut self, x: i32, y: i32, c: [u8; 4]) {
        if x < 0 || y < 0 || x >= self.width || y >= self.height {
            return;
        }
        let off = ((y * self.width + x) * 4) as usize;
        if c[3] == 255 {
            self.pixels[off..off + 4].copy_from_slice(&c);
        } else if c[3] > 0 {
            let a = c[3] as u32;
            for i in 0..3 {
                let dst = self.pixels[off + i] as u32;
                let src = c[i] as u32;
                self.pixels[off + i] = ((src * a + dst * (255 - a)) / 255) as u8;
            }
            self.pixels[off + 3] = 255;
        }
    }

    pub fn get_pixel(&self, x: i32, y: i32) -> [u8; 4] {
        if x < 0 || y < 0 || x >= self.width || y >= self.height {
            return [0, 0, 0, 0];
        }
        let off = ((y * self.width + x) * 4) as usize;
        [
            self.pixels[off],
            self.pixels[off + 1],
            self.pixels[off + 2],
            self.pixels[off + 3],
        ]
    }

    pub fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: [u8; 4]) {
        if w <= 0 || h <= 0 {
            return;
        }
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = x.saturating_add(w).min(self.width);
        let y1 = y.saturating_add(h).min(self.height);
        for yy in y0..y1 {
            for xx in x0..x1 {
                self.set_pixel(xx, yy, c);
            }
        }
    }

    pub fn stroke_rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: [u8; 4]) {
        if w <= 0 || h <= 0 {
            return;
        }
        self.fill_rect(x, y, w, 1, c);
        self.fill_rect(x, y + h - 1, w, 1, c);
        self.fill_rect(x, y, 1, h, c);
        self.fill_rect(x + w - 1, y, 1, h, c);
    }

    /// Convert to the crate's RGB888 [`Surface`] pixel layout.
    pub fn to_rgb_surface(&self) -> Surface {
        let mut pixels = Vec::with_capacity((self.width * self.height * 3) as usize);
        for chunk in self.pixels.chunks_exact(4) {
            pixels.push(chunk[0]);
            pixels.push(chunk[1]);
            pixels.push(chunk[2]);
        }
        Surface {
            width: self.width,
            height: self.height,
            pixels,
        }
    }

    /// Convert to RGB888 with an explicit background color for translucent
    /// pixels.
    pub fn to_rgb_surface_on(&self, background: Rgb) -> Surface {
        let mut surface = Surface::new(self.width, self.height, background);
        for y in 0..self.height {
            for x in 0..self.width {
                let px = self.get_pixel(x, y);
                if px[3] > 0 {
                    let off = ((y * self.width + x) * 3) as usize;
                    let a = px[3] as u32;
                    let blend = |src: u8, dst: u8| -> u8 {
                        ((src as u32 * a + dst as u32 * (255 - a)) / 255) as u8
                    };
                    surface.pixels[off] = blend(px[0], surface.pixels[off]);
                    surface.pixels[off + 1] = blend(px[1], surface.pixels[off + 1]);
                    surface.pixels[off + 2] = blend(px[2], surface.pixels[off + 2]);
                }
            }
        }
        surface
    }
}

/// 5x7 column bitmap font (bit 0 = top row), ASCII mapped to upper case.
fn glyph(ch: char) -> [u8; 5] {
    match ch.to_ascii_uppercase() {
        ' ' => [0x00, 0x00, 0x00, 0x00, 0x00],
        '!' => [0x00, 0x00, 0x5F, 0x00, 0x00],
        '"' => [0x00, 0x07, 0x00, 0x07, 0x00],
        '#' => [0x14, 0x7F, 0x14, 0x7F, 0x14],
        '$' => [0x24, 0x2A, 0x7F, 0x2A, 0x12],
        '%' => [0x23, 0x13, 0x08, 0x64, 0x62],
        '&' => [0x36, 0x49, 0x55, 0x22, 0x50],
        '\'' => [0x00, 0x05, 0x03, 0x00, 0x00],
        '(' => [0x00, 0x1C, 0x22, 0x41, 0x00],
        ')' => [0x00, 0x41, 0x22, 0x1C, 0x00],
        '*' => [0x14, 0x08, 0x3E, 0x08, 0x14],
        '+' => [0x08, 0x08, 0x3E, 0x08, 0x08],
        ',' => [0x00, 0x50, 0x30, 0x00, 0x00],
        '-' => [0x08, 0x08, 0x08, 0x08, 0x08],
        '.' => [0x00, 0x60, 0x60, 0x00, 0x00],
        '/' => [0x20, 0x10, 0x08, 0x04, 0x02],
        '0' => [0x3E, 0x51, 0x49, 0x45, 0x3E],
        '1' => [0x00, 0x42, 0x7F, 0x40, 0x00],
        '2' => [0x42, 0x61, 0x51, 0x49, 0x46],
        '3' => [0x21, 0x41, 0x45, 0x4B, 0x31],
        '4' => [0x18, 0x14, 0x12, 0x7F, 0x10],
        '5' => [0x27, 0x45, 0x45, 0x45, 0x39],
        '6' => [0x3C, 0x4A, 0x49, 0x49, 0x30],
        '7' => [0x01, 0x71, 0x09, 0x05, 0x03],
        '8' => [0x36, 0x49, 0x49, 0x49, 0x36],
        '9' => [0x06, 0x49, 0x49, 0x29, 0x1E],
        ':' => [0x00, 0x36, 0x36, 0x00, 0x00],
        ';' => [0x00, 0x56, 0x36, 0x00, 0x00],
        '<' => [0x08, 0x14, 0x22, 0x41, 0x00],
        '=' => [0x14, 0x14, 0x14, 0x14, 0x14],
        '>' => [0x00, 0x41, 0x22, 0x14, 0x08],
        '?' => [0x02, 0x01, 0x51, 0x09, 0x06],
        '@' => [0x32, 0x49, 0x79, 0x41, 0x3E],
        'A' => [0x7E, 0x11, 0x11, 0x11, 0x7E],
        'B' => [0x7F, 0x49, 0x49, 0x49, 0x36],
        'C' => [0x3E, 0x41, 0x41, 0x41, 0x22],
        'D' => [0x7F, 0x41, 0x41, 0x22, 0x1C],
        'E' => [0x7F, 0x49, 0x49, 0x49, 0x41],
        'F' => [0x7F, 0x09, 0x09, 0x09, 0x01],
        'G' => [0x3E, 0x41, 0x49, 0x49, 0x7A],
        'H' => [0x7F, 0x08, 0x08, 0x08, 0x7F],
        'I' => [0x00, 0x41, 0x7F, 0x41, 0x00],
        'J' => [0x20, 0x40, 0x41, 0x3F, 0x01],
        'K' => [0x7F, 0x08, 0x14, 0x22, 0x41],
        'L' => [0x7F, 0x40, 0x40, 0x40, 0x40],
        'M' => [0x7F, 0x02, 0x0C, 0x02, 0x7F],
        'N' => [0x7F, 0x04, 0x08, 0x10, 0x7F],
        'O' => [0x3E, 0x41, 0x41, 0x41, 0x3E],
        'P' => [0x7F, 0x09, 0x09, 0x09, 0x06],
        'Q' => [0x3E, 0x41, 0x51, 0x21, 0x5E],
        'R' => [0x7F, 0x09, 0x19, 0x29, 0x46],
        'S' => [0x46, 0x49, 0x49, 0x49, 0x31],
        'T' => [0x01, 0x01, 0x7F, 0x01, 0x01],
        'U' => [0x3F, 0x40, 0x40, 0x40, 0x3F],
        'V' => [0x1F, 0x20, 0x40, 0x20, 0x1F],
        'W' => [0x3F, 0x40, 0x38, 0x40, 0x3F],
        'X' => [0x63, 0x14, 0x08, 0x14, 0x63],
        'Y' => [0x07, 0x08, 0x70, 0x08, 0x07],
        'Z' => [0x61, 0x51, 0x49, 0x45, 0x43],
        '[' => [0x00, 0x7F, 0x41, 0x41, 0x00],
        '\\' => [0x02, 0x04, 0x08, 0x10, 0x20],
        ']' => [0x00, 0x41, 0x41, 0x7F, 0x00],
        '^' => [0x04, 0x02, 0x01, 0x02, 0x04],
        '_' => [0x40, 0x40, 0x40, 0x40, 0x40],
        '`' => [0x00, 0x01, 0x02, 0x04, 0x00],
        '{' => [0x00, 0x08, 0x36, 0x41, 0x00],
        '|' => [0x00, 0x00, 0x7F, 0x00, 0x00],
        '}' => [0x00, 0x41, 0x36, 0x08, 0x00],
        '~' => [0x08, 0x04, 0x08, 0x10, 0x08],
        _ => [0x7F, 0x41, 0x41, 0x41, 0x7F],
    }
}

struct Painter<'a> {
    img: &'a mut RgbaImage,
    x: i32,
    y: i32,
    left: i32,
    right: i32,
    line_h: i32,
    pending_space: bool,
}

fn style_scale(style: &CssStyle) -> i32 {
    let font_size = style.font_size.unwrap_or(8);
    ((font_size as f32) / 8.0).round().clamp(1.0, 4.0) as i32
}

fn merge_style(inherited: &CssStyle, el: &Element) -> CssStyle {
    let mut merged = inherited.clone();
    merged.merge_from(&el.computed_style());
    match el.tag.as_str() {
        "h1" | "h2" => {
            if merged.font_size.unwrap_or(8) < 16 {
                merged.font_size = Some(16);
            }
        }
        "h3" | "h4" | "h5" | "h6" => {
            if merged.font_size.unwrap_or(8) < 12 {
                merged.font_size = Some(12);
            }
        }
        _ => {}
    }
    merged
}

impl<'a> Painter<'a> {
    fn text_color(&self, style: &CssStyle, in_link: bool) -> [u8; 4] {
        if let Some(c) = style.color {
            if c[3] > 0 {
                return c;
            }
        }
        if in_link {
            [0, 0, 238, 255]
        } else {
            [16, 16, 16, 255]
        }
    }

    fn newline(&mut self) {
        self.x = self.left;
        self.y += self.line_h.max(1);
        self.pending_space = false;
    }

    fn flush_line(&mut self) {
        if self.x > self.left {
            self.newline();
        } else {
            self.pending_space = false;
            self.x = self.left;
        }
    }

    fn draw_glyph(&mut self, ch: char, scale: i32, color: [u8; 4]) {
        let g = glyph(ch);
        for (ci, bits) in g.iter().enumerate() {
            for row in 0..7 {
                if bits & (1 << row) != 0 {
                    self.img.fill_rect(
                        self.x + ci as i32 * scale,
                        self.y + row as i32 * scale,
                        scale,
                        scale,
                        color,
                    );
                }
            }
        }
    }

    fn paint_text(&mut self, text: &str, style: &CssStyle, in_link: bool, pre: bool) {
        let scale = style_scale(style);
        let color = self.text_color(style, in_link);
        let glyph_h = 7 * scale;
        let glyph_w = 6 * scale;
        if self.line_h < glyph_h + 2 {
            self.line_h = glyph_h + 2;
        }
        if pre {
            for ch in text.chars() {
                if ch == '\r' {
                    continue;
                }
                if ch == '\n' {
                    self.newline();
                    continue;
                }
                if self.x + glyph_w > self.right && self.x > self.left {
                    self.newline();
                }
                self.draw_glyph(ch, scale, color);
                self.x += glyph_w;
            }
            return;
        }
        for word in text.split_whitespace() {
            let word_w = word.chars().count() as i32 * glyph_w;
            let space = if self.pending_space && self.x > self.left {
                glyph_w
            } else {
                0
            };
            if self.x > self.left && self.x + space + word_w > self.right {
                self.newline();
            }
            if self.pending_space && self.x > self.left {
                self.x += glyph_w;
            }
            self.pending_space = false;
            for ch in word.chars() {
                self.draw_glyph(ch, scale, color);
                self.x += glyph_w;
            }
            self.pending_space = true;
        }
        if text.chars().last().map(|c| c.is_whitespace()).unwrap_or(false) {
            self.pending_space = true;
        }
    }

    fn paint_image(&mut self, el: &Element, style: &CssStyle) {
        let avail = (self.right - self.left).max(1) as f32;
        let w = style
            .width
            .as_ref()
            .and_then(|l| l.resolve(avail))
            .map(|v| v.round() as i32)
            .or_else(|| el.attr("width").and_then(parse_px_attr))
            .unwrap_or(32)
            .max(1);
        let h = style
            .height
            .as_ref()
            .and_then(|l| l.resolve(self.img.height as f32))
            .map(|v| v.round() as i32)
            .or_else(|| el.attr("height").and_then(parse_px_attr))
            .unwrap_or(32)
            .max(1);
        if self.x + w > self.right && self.x > self.left {
            self.newline();
        }
        if self.pending_space && self.x > self.left {
            self.x += 6;
        }
        self.pending_space = false;
        let top = self.y;
        let fill = style.background_color.unwrap_or([204, 204, 204, 255]);
        self.img.fill_rect(self.x, top, w, h, fill);
        self.img.stroke_rect(self.x, top, w, h, [102, 102, 102, 255]);
        // A small mountain mark so the placeholder is recognizable.
        self.img.fill_rect(self.x + w / 4, top + h / 2, w / 4, h / 4, [120, 160, 120, 255]);
        self.img.fill_rect(self.x + w / 2, top + h / 3, w / 4, h / 3, [90, 130, 170, 255]);
        self.x += w + 4;
        if h > self.line_h {
            self.line_h = h;
        }
    }

    fn paint_input(&mut self, el: &Element, style: &CssStyle, inherited: &CssStyle) {
        let avail = (self.right - self.left).max(1) as f32;
        let w = style
            .width
            .as_ref()
            .and_then(|l| l.resolve(avail))
            .map(|v| v.round() as i32)
            .or_else(|| el.attr("width").and_then(parse_px_attr))
            .unwrap_or(120)
            .max(8);
        let h = style
            .height
            .as_ref()
            .and_then(|l| l.resolve(self.img.height as f32))
            .map(|v| v.round() as i32)
            .or_else(|| el.attr("height").and_then(parse_px_attr))
            .unwrap_or(18)
            .max(8);
        if self.x + w > self.right && self.x > self.left {
            self.newline();
        }
        let top = self.y;
        self.img.fill_rect(self.x, top, w, h, [255, 255, 255, 255]);
        self.img.stroke_rect(self.x, top, w, h, [119, 119, 119, 255]);
        let value = if el.tag == "textarea" {
            collapse_ws(&el.text_content())
        } else {
            el.attr("value")
                .or_else(|| el.attr("placeholder"))
                .unwrap_or("")
                .to_string()
        };
        if !value.is_empty() {
            let saved_x = self.x;
            let saved_y = self.y;
            let saved_line = self.line_h;
            self.x += 3;
            self.y = top + ((h - 7) / 2).max(1);
            self.line_h = 9;
            let mut text_style = inherited.clone();
            text_style.font_size = Some(8);
            self.paint_text(&value, &text_style, false, false);
            self.x = saved_x;
            self.y = saved_y;
            self.line_h = saved_line;
        }
        self.x += w + 4;
        if h > self.line_h {
            self.line_h = h;
        }
    }

    fn paint_block(
        &mut self,
        el: &Element,
        merged: &CssStyle,
        in_link: bool,
        pre: bool,
    ) {
        self.flush_line();
        let start_y = self.y;
        let saved_left = self.left;
        let saved_right = self.right;
        let saved_line_h = self.line_h;
        let saved_x = self.x;

        let avail_w = (self.right - self.left).max(1) as f32;
        let avail_h = (self.img.height - start_y).max(1) as f32;
        let width = merged
            .width
            .as_ref()
            .and_then(|l| l.resolve(avail_w))
            .map(|v| v.max(1.0))
            .unwrap_or(avail_w);
        let explicit_h = merged
            .height
            .as_ref()
            .and_then(|l| l.resolve(avail_h))
            .map(|v| v.round() as i32);
        let mut block_left = saved_left;
        match merged.text_align {
            Some(TextAlign::Center) => {
                block_left += ((avail_w - width) / 2.0).max(0.0) as i32;
            }
            Some(TextAlign::Right) => {
                block_left += (avail_w - width).max(0.0) as i32;
            }
            _ => {}
        }
        if let Some(bg) = merged.background_color {
            let h = explicit_h.unwrap_or((self.img.height - start_y).max(1));
            self.img
                .fill_rect(block_left, start_y, width.round().max(1.0) as i32, h, bg);
        }
        self.left = block_left;
        self.right = block_left + width.round().max(1.0) as i32;
        self.x = self.left;
        self.line_h = (8 * style_scale(merged)).max(9);
        self.pending_space = false;

        if el.tag == "li" {
            self.paint_text("-", merged, in_link, false);
            self.x += 6;
        }
        self.paint_nodes(&el.children, merged, in_link, pre || el.tag == "pre");
        self.flush_line();

        if let Some(h) = explicit_h {
            if h > 0 {
                self.y = start_y + h;
            }
        } else {
            self.y += 2;
        }
        self.left = saved_left;
        self.right = saved_right;
        self.line_h = saved_line_h;
        self.x = saved_x;
        self.pending_space = false;
        self.flush_line_from_saved();
    }

    fn flush_line_from_saved(&mut self) {
        // `flush_line` may have reset `x`; keep y as computed.
        if self.x > self.left {
            self.x = self.left;
        }
    }

    fn paint_element(&mut self, el: &Element, inherited: &CssStyle, in_link: bool, pre: bool) {
        let tag = el.tag.as_str();
        if skip_text_tag(tag) {
            return;
        }
        let merged = merge_style(inherited, el);
        if merged.display == Some(CssDisplay::None) {
            return;
        }
        match tag {
            "br" => self.newline(),
            "hr" => {
                self.flush_line();
                let y = self.y;
                self.img
                    .fill_rect(self.left, y, (self.right - self.left).max(1), 1, [136, 136, 136, 255]);
                self.y += 4;
                self.x = self.left;
            }
            "img" => self.paint_image(el, &merged),
            "input" | "textarea" | "select" | "button" => {
                self.paint_input(el, &merged, inherited)
            }
            _ if is_block_tag(tag) => self.paint_block(el, &merged, in_link, pre),
            _ => {
                let child_link = in_link || tag == "a";
                self.paint_nodes(&el.children, &merged, child_link, pre);
            }
        }
    }

    fn paint_nodes(&mut self, nodes: &[Node], inherited: &CssStyle, in_link: bool, pre: bool) {
        for node in nodes {
            match node {
                Node::Text(text) => self.paint_text(text, inherited, in_link, pre),
                Node::Element(el) => self.paint_element(el, inherited, in_link, pre),
            }
        }
    }
}

/// Render a parsed document into an RGBA image.
pub fn render_document_rgba(doc: &Document, width: i32, height: i32) -> RgbaImage {
    let width = width.clamp(0, 8192);
    let height = height.clamp(0, 8192);
    let mut background = [255, 255, 255, 255];
    if let Some(html) = doc.find_element("html") {
        if let Some(c) = html.computed_style().background_color {
            background = c;
        }
    }
    if let Some(body) = doc.find_element("body") {
        if let Some(c) = body.computed_style().background_color {
            background = c;
        }
    }
    let mut img = RgbaImage::new(width, height, background);
    if width <= 0 || height <= 0 {
        return img;
    }
    let margin = 8;
    if width <= margin * 2 + 1 || height <= margin * 2 + 1 {
        return img;
    }
    let inherited = CssStyle {
        font_size: Some(8),
        ..CssStyle::default()
    };
    {
        let mut painter = Painter {
            img: &mut img,
            x: margin,
            y: margin,
            left: margin,
            right: width - margin,
            line_h: 10,
            pending_space: false,
        };
        if let Some(body) = doc.find_element("body") {
            painter.paint_nodes(&body.children, &inherited, false, false);
        } else {
            painter.paint_nodes(&doc.nodes, &inherited, false, false);
        }
    }
    img
}

/// Convenience: parse HTML and render it into an RGBA image.
pub fn render_html_image(html: &str, width: i32, height: i32) -> RgbaImage {
    let doc = Document::parse(html);
    render_document_rgba(&doc, width, height)
}

// ---------------------------------------------------------------------------
// URL helpers
// ---------------------------------------------------------------------------

/// Lower-cased URL scheme (the part before `:`) when it is syntactically valid.
pub fn url_scheme(url: &str) -> Option<String> {
    let s = url.trim();
    let idx = s.find(':')?;
    if idx == 0 {
        return None;
    }
    let scheme = &s[..idx];
    let mut chars = scheme.chars();
    if !chars.next()?.is_ascii_alphabetic() {
        return None;
    }
    if scheme
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '-' || c == '.')
    {
        Some(scheme.to_ascii_lowercase())
    } else {
        None
    }
}

fn percent_decode(input: &str) -> Vec<u8> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = (bytes[i + 1] as char).to_digit(16);
            let lo = (bytes[i + 2] as char).to_digit(16);
            if let (Some(hi), Some(lo)) = (hi, lo) {
                out.push((hi * 16 + lo) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    out
}

fn base64_value(b: u8) -> Option<u8> {
    match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

/// Decode standard base64 (whitespace ignored, `=` padding optional).
pub fn base64_decode(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut buf: u32 = 0;
    let mut bits: u32 = 0;
    for b in input.bytes() {
        if b.is_ascii_whitespace() {
            continue;
        }
        if b == b'=' {
            break;
        }
        let v = base64_value(b)? as u32;
        buf = (buf << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    Some(out)
}

/// Parse a `data:` URL into `(mime, decoded_text)`.
pub fn parse_data_url(url: &str) -> Result<(String, String), WebViewError> {
    let rest = url
        .trim()
        .strip_prefix("data:")
        .or_else(|| url.trim().strip_prefix("DATA:"))
        .ok_or_else(|| WebViewError::new(WebViewErrorKind::InvalidDataUrl, "not a data: URL"))?;
    let comma = rest.find(',').ok_or_else(|| {
        WebViewError::new(WebViewErrorKind::InvalidDataUrl, "data: URL has no comma")
    })?;
    let header = &rest[..comma];
    let payload = &rest[comma + 1..];
    let mut is_base64 = false;
    let mut mime = String::from("text/html");
    for part in header.split(';') {
        let part = part.trim();
        if part.eq_ignore_ascii_case("base64") {
            is_base64 = true;
        } else if part.contains('/') {
            mime = part.to_ascii_lowercase();
        }
    }
    let bytes = if is_base64 {
        base64_decode(payload).ok_or_else(|| {
            WebViewError::new(WebViewErrorKind::InvalidDataUrl, "invalid base64 payload")
        })?
    } else {
        percent_decode(payload)
    };
    Ok((mime, String::from_utf8_lossy(&bytes).into_owned()))
}

fn normalize_path(path: &str) -> String {
    let mut segments: Vec<&str> = Vec::new();
    for seg in path.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                segments.pop();
            }
            other => segments.push(other),
        }
    }
    format!("/{}", segments.join("/"))
}

/// Resolve a possibly relative reference against an http(s) base URL. Other
/// bases (about:, data:, relative) return the reference unchanged.
pub fn resolve_url(base: &str, reference: &str) -> String {
    let r = reference.trim();
    if r.is_empty() {
        return base.to_string();
    }
    if url_scheme(r).is_some() {
        return r.to_string();
    }
    let scheme = match url_scheme(base) {
        Some(s) => s,
        None => return r.to_string(),
    };
    let after_scheme = match base.find("://") {
        Some(i) => &base[i + 3..],
        None => return r.to_string(),
    };
    let auth_end = after_scheme
        .find(|c| c == '/' || c == '?' || c == '#')
        .unwrap_or(after_scheme.len());
    let authority = &after_scheme[..auth_end];
    if r.starts_with("//") {
        return format!("{}:{}", scheme, r);
    }
    if r.starts_with('#') {
        let mut out = base.split('#').next().unwrap_or(base).to_string();
        out.push_str(r);
        return out;
    }
    if r.starts_with('?') {
        let base_no_query = base.split(['#', '?']).next().unwrap_or(base);
        return format!("{}{}", base_no_query, r);
    }
    let path_part = &after_scheme[auth_end..];
    let path_only = path_part.split(['?', '#']).next().unwrap_or("");
    if r.starts_with('/') {
        let (path, suffix) = split_url_suffix(r);
        return format!("{}://{}{}{}", scheme, authority, normalize_path(path), suffix);
    }
    let dir = match path_only.rfind('/') {
        Some(i) => &path_only[..=i],
        None => "/",
    };
    let combined = format!("{}{}", dir, r);
    let (path, suffix) = split_url_suffix(&combined);
    format!(
        "{}://{}{}{}",
        scheme,
        authority,
        normalize_path(path),
        suffix
    )
}

fn split_url_suffix(url: &str) -> (&str, &str) {
    match url.find(['?', '#']) {
        Some(i) => (&url[..i], &url[i..]),
        None => (url, ""),
    }
}

// ---------------------------------------------------------------------------
// JavaScript values and bridge call parsing
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum JsValue {
    Undefined,
    Null,
    Bool(bool),
    Number(f64),
    String(String),
}

impl JsValue {
    pub fn type_name(&self) -> &'static str {
        match self {
            JsValue::Undefined => "undefined",
            JsValue::Null => "object",
            JsValue::Bool(_) => "boolean",
            JsValue::Number(_) => "number",
            JsValue::String(_) => "string",
        }
    }

    pub fn is_nullish(&self) -> bool {
        matches!(self, JsValue::Undefined | JsValue::Null)
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            JsValue::String(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            JsValue::Number(n) => Some(*n),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            JsValue::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn truthy(&self) -> bool {
        match self {
            JsValue::Undefined | JsValue::Null => false,
            JsValue::Bool(b) => *b,
            JsValue::Number(n) => *n != 0.0 && !n.is_nan(),
            JsValue::String(s) => !s.is_empty(),
        }
    }

    pub fn to_js_string(&self) -> String {
        match self {
            JsValue::Undefined => "undefined".to_string(),
            JsValue::Null => "null".to_string(),
            JsValue::Bool(b) => b.to_string(),
            JsValue::Number(n) => {
                if n.is_nan() {
                    "NaN".to_string()
                } else if n.is_infinite() {
                    if *n > 0.0 { "Infinity" } else { "-Infinity" }.to_string()
                } else if n.fract() == 0.0 && n.abs() < 1e15 {
                    format!("{}", *n as i64)
                } else {
                    format!("{}", n)
                }
            }
            JsValue::String(s) => s.clone(),
        }
    }

    /// JSON encoding (undefined becomes `null`).
    pub fn to_json(&self) -> String {
        match self {
            JsValue::Undefined | JsValue::Null => "null".to_string(),
            JsValue::Bool(b) => b.to_string(),
            JsValue::Number(_n) => self.to_js_string(),
            JsValue::String(s) => {
                let mut out = String::from("\"");
                for ch in s.chars() {
                    match ch {
                        '"' => out.push_str("\\\""),
                        '\\' => out.push_str("\\\\"),
                        '\n' => out.push_str("\\n"),
                        '\r' => out.push_str("\\r"),
                        '\t' => out.push_str("\\t"),
                        c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
                        c => out.push(c),
                    }
                }
                out.push('"');
                out
            }
        }
    }
}

impl From<&str> for JsValue {
    fn from(s: &str) -> JsValue {
        JsValue::String(s.to_string())
    }
}

impl From<String> for JsValue {
    fn from(s: String) -> JsValue {
        JsValue::String(s)
    }
}

impl From<bool> for JsValue {
    fn from(b: bool) -> JsValue {
        JsValue::Bool(b)
    }
}

impl From<f64> for JsValue {
    fn from(n: f64) -> JsValue {
        JsValue::Number(n)
    }
}

impl From<i64> for JsValue {
    fn from(n: i64) -> JsValue {
        JsValue::Number(n as f64)
    }
}

/// Parse a single- or double-quoted JavaScript string starting at `s[0]`.
/// Returns the decoded string and the number of bytes consumed.
pub fn parse_js_string_at(s: &str) -> Option<(String, usize)> {
    let mut chars = s.char_indices();
    let (_, quote) = chars.next()?;
    if quote != '\'' && quote != '"' {
        return None;
    }
    let mut out = String::new();
    while let Some((idx, ch)) = chars.next() {
        if ch == quote {
            return Some((out, idx + ch.len_utf8()));
        }
        if ch == '\\' {
            match chars.next() {
                Some((_, esc)) => match esc {
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    '0' => out.push('\0'),
                    'b' => out.push('\u{0008}'),
                    'f' => out.push('\u{000c}'),
                    '\\' => out.push('\\'),
                    '\'' => out.push('\''),
                    '"' => out.push('"'),
                    'u' => {
                        let mut hex = String::new();
                        for _ in 0..4 {
                            if let Some((_, h)) = chars.next() {
                                hex.push(h);
                            }
                        }
                        if let Ok(code) = u32::from_str_radix(&hex, 16) {
                            if let Some(c) = char::from_u32(code) {
                                out.push(c);
                            }
                        }
                    }
                    'x' => {
                        let mut hex = String::new();
                        for _ in 0..2 {
                            if let Some((_, h)) = chars.next() {
                                hex.push(h);
                            }
                        }
                        if let Ok(code) = u32::from_str_radix(&hex, 16) {
                            if let Some(c) = char::from_u32(code) {
                                out.push(c);
                            }
                        }
                    }
                    other => out.push(other),
                },
                None => return None,
            }
        } else {
            out.push(ch);
        }
    }
    None
}

fn parse_js_literal(s: &str) -> Option<JsValue> {
    let t = s.trim();
    if t.is_empty() {
        return None;
    }
    if let Some((text, consumed)) = parse_js_string_at(t) {
        if consumed == t.len() {
            return Some(JsValue::String(text));
        }
    }
    match t {
        "true" => return Some(JsValue::Bool(true)),
        "false" => return Some(JsValue::Bool(false)),
        "null" => return Some(JsValue::Null),
        "undefined" => return Some(JsValue::Undefined),
        _ => {}
    }
    let first = t.chars().next().unwrap();
    if first.is_ascii_digit() || first == '-' || first == '+' || first == '.' {
        if let Ok(n) = t.parse::<f64>() {
            return Some(JsValue::Number(n));
        }
    }
    None
}

fn split_js_args(inner: &str) -> Option<Vec<&str>> {
    let trimmed = inner.trim();
    if trimmed.is_empty() {
        return Some(Vec::new());
    }
    let mut args = Vec::new();
    let mut start = 0;
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    let mut esc = false;
    for (i, ch) in trimmed.char_indices() {
        if let Some(q) = quote {
            if esc {
                esc = false;
            } else if ch == '\\' {
                esc = true;
            } else if ch == q {
                quote = None;
            }
            continue;
        }
        match ch {
            '\'' | '"' => quote = Some(ch),
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => {
                let piece = trimmed[start..i].trim();
                if piece.is_empty() {
                    return None;
                }
                args.push(piece);
                start = i + 1;
            }
            _ => {}
        }
    }
    if quote.is_some() || depth != 0 {
        return None;
    }
    let last = trimmed[start..].trim();
    if last.is_empty() {
        return None;
    }
    args.push(last);
    Some(args)
}

#[derive(Clone, Debug, PartialEq)]
pub struct JsCall {
    /// Registered JavaScript interface name (the object before `.method`).
    pub interface: String,
    pub method: String,
    pub args: Vec<JsValue>,
}

fn is_js_identifier(s: &str) -> bool {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' || c == '$' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
}

/// Parse a JavaScript bridge call of the form `Interface.method(arg, ...)`,
/// optionally prefixed with `window.` / `return ` and terminated with `;`.
pub fn parse_bridge_call(script: &str) -> Option<JsCall> {
    let mut s = script.trim();
    if let Some(rest) = s.strip_prefix("return ").or_else(|| s.strip_prefix("return\t")) {
        s = rest.trim();
    }
    if let Some(rest) = s.strip_prefix("await ") {
        s = rest.trim();
    }
    while let Some(stripped) = s.strip_suffix(';') {
        s = stripped.trim_end();
    }
    let open = s.find('(')?;
    if !s.ends_with(')') || open + 1 > s.len() - 1 {
        return None;
    }
    let callee = s[..open].trim();
    if let Some(rest) = callee.strip_prefix("window.") {
        return parse_bridge_callee(rest, &s[open + 1..s.len() - 1]);
    }
    parse_bridge_callee(callee, &s[open + 1..s.len() - 1])
}

fn parse_bridge_callee(callee: &str, args_src: &str) -> Option<JsCall> {
    let parts: Vec<&str> = callee.split('.').collect();
    if parts.len() < 2 {
        return None;
    }
    if !parts.iter().all(|p| is_js_identifier(p.trim())) {
        return None;
    }
    let method = parts.last()?.trim().to_string();
    let interface = parts[parts.len() - 2].trim().to_string();
    let args = split_js_args(args_src)?
        .into_iter()
        .map(parse_js_literal)
        .collect::<Option<Vec<JsValue>>>()?;
    Some(JsCall {
        interface,
        method,
        args,
    })
}

// ---------------------------------------------------------------------------
// WebView state
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebViewSettings {
    pub java_script_enabled: bool,
    pub dom_storage_enabled: bool,
    pub database_enabled: bool,
    pub loads_images_automatically: bool,
    pub allow_file_access: bool,
    pub built_in_zoom: bool,
    pub support_zoom: bool,
    pub media_playback_requires_user_gesture: bool,
    pub user_agent_string: String,
}

impl Default for WebViewSettings {
    fn default() -> WebViewSettings {
        WebViewSettings {
            java_script_enabled: true,
            dom_storage_enabled: false,
            database_enabled: false,
            loads_images_automatically: true,
            allow_file_access: true,
            built_in_zoom: false,
            support_zoom: false,
            media_playback_requires_user_gesture: true,
            user_agent_string: "Mozilla/5.0 (Linux; Android 17) AppleWebKit/537.36 (KHTML, like Gecko) Version/4.0 Chrome/120.0 Mobile Safari/537.36".to_string(),
        }
    }
}

fn normalize_setting_key(key: &str) -> String {
    key.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_lowercase()
}

fn parse_bool_setting(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Some(true),
        "false" | "0" | "no" | "off" => Some(false),
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct HistoryEntry {
    pub url: String,
    pub base_url: Option<String>,
    pub html: String,
    pub title: String,
    pub http: bool,
}

type JsInterfaceFn = Box<dyn FnMut(&str, &[JsValue]) -> Result<JsValue, String>>;

struct JsInterface {
    name: String,
    handler: JsInterfaceFn,
}

pub struct WebView {
    settings: WebViewSettings,
    history: Vec<HistoryEntry>,
    index: usize,
    document: Document,
    title: String,
    base_url: Option<String>,
    error: Option<WebViewError>,
    interfaces: Vec<JsInterface>,
    fetcher: Option<Box<dyn FnMut(&str) -> Result<String, String>>>,
}

impl Default for WebView {
    fn default() -> WebView {
        WebView::new()
    }
}

impl WebView {
    pub fn new() -> WebView {
        let initial = HistoryEntry {
            url: "about:blank".to_string(),
            base_url: None,
            html: String::new(),
            title: String::new(),
            http: false,
        };
        WebView {
            settings: WebViewSettings::default(),
            history: vec![initial],
            index: 0,
            document: Document::parse(""),
            title: String::new(),
            base_url: None,
            error: None,
            interfaces: Vec::new(),
            fetcher: None,
        }
    }

    /// Inject the only code path that may fetch http/https pages. With no
    /// fetcher, http/https loads only track URL state.
    pub fn set_fetcher<F>(&mut self, fetcher: F)
    where
        F: FnMut(&str) -> Result<String, String> + 'static,
    {
        self.fetcher = Some(Box::new(fetcher));
    }

    pub fn clear_fetcher(&mut self) {
        self.fetcher = None;
    }

    pub fn settings(&self) -> &WebViewSettings {
        &self.settings
    }

    pub fn settings_mut(&mut self) -> &mut WebViewSettings {
        &mut self.settings
    }

    pub fn java_script_enabled(&self) -> bool {
        self.settings.java_script_enabled
    }

    pub fn set_javascript_enabled(&mut self, enabled: bool) {
        self.settings.java_script_enabled = enabled;
    }

    pub fn get_setting(&self, key: &str) -> Option<String> {
        let k = normalize_setting_key(key);
        let b = |v: bool| Some(v.to_string());
        match k.as_str() {
            "javascriptenabled" => b(self.settings.java_script_enabled),
            "domstorageenabled" => b(self.settings.dom_storage_enabled),
            "databaseenabled" => b(self.settings.database_enabled),
            "loadsimagesautomatically" => b(self.settings.loads_images_automatically),
            "allowfileaccess" => b(self.settings.allow_file_access),
            "builtinzoomcontrols" | "builtinzoom" => b(self.settings.built_in_zoom),
            "supportzoom" => b(self.settings.support_zoom),
            "mediaplaybackrequiresusergesture" => {
                b(self.settings.media_playback_requires_user_gesture)
            }
            "useragentstring" | "useragent" => Some(self.settings.user_agent_string.clone()),
            _ => None,
        }
    }

    pub fn set_setting(&mut self, key: &str, value: &str) -> Result<(), WebViewError> {
        let k = normalize_setting_key(key);
        let slot = match k.as_str() {
            "javascriptenabled" => &mut self.settings.java_script_enabled,
            "domstorageenabled" => &mut self.settings.dom_storage_enabled,
            "databaseenabled" => &mut self.settings.database_enabled,
            "loadsimagesautomatically" => &mut self.settings.loads_images_automatically,
            "allowfileaccess" => &mut self.settings.allow_file_access,
            "builtinzoomcontrols" | "builtinzoom" => &mut self.settings.built_in_zoom,
            "supportzoom" => &mut self.settings.support_zoom,
            "mediaplaybackrequiresusergesture" => {
                &mut self.settings.media_playback_requires_user_gesture
            }
            "useragentstring" | "useragent" => {
                self.settings.user_agent_string = value.to_string();
                return Ok(());
            }
            _ => {
                return Err(WebViewError::new(
                    WebViewErrorKind::InvalidSetting,
                    format!("unknown WebView setting: {}", key),
                ))
            }
        };
        let parsed = parse_bool_setting(value).ok_or_else(|| {
            WebViewError::new(
                WebViewErrorKind::InvalidSetting,
                format!("invalid boolean value for {}: {}", key, value),
            )
        })?;
        *slot = parsed;
        Ok(())
    }

    fn set_error(&mut self, err: WebViewError) -> WebViewError {
        self.error = Some(err.clone());
        err
    }

    pub fn get_error(&self) -> Option<&WebViewError> {
        self.error.as_ref()
    }

    pub fn clear_error(&mut self) {
        self.error = None;
    }

    pub fn current_url(&self) -> String {
        self.history
            .get(self.index)
            .map(|e| e.url.clone())
            .unwrap_or_else(|| "about:blank".to_string())
    }

    pub fn get_url(&self) -> String {
        self.current_url()
    }

    pub fn get_title(&self) -> String {
        self.title.clone()
    }

    pub fn base_url(&self) -> Option<&str> {
        self.base_url.as_deref()
    }

    pub fn document(&self) -> &Document {
        &self.document
    }

    pub fn links(&self) -> &[LinkInfo] {
        &self.document.links
    }

    pub fn images(&self) -> &[ImageInfo] {
        &self.document.images
    }

    pub fn forms(&self) -> &[FormInfo] {
        &self.document.forms
    }

    pub fn render_text(&self) -> String {
        self.document.render_text()
    }

    pub fn render_image(&self, width: i32, height: i32) -> RgbaImage {
        self.document.render_image(width, height)
    }

    pub fn history_len(&self) -> usize {
        self.history.len()
    }

    pub fn history_index(&self) -> usize {
        self.index
    }

    pub fn history(&self) -> &[HistoryEntry] {
        &self.history
    }

    pub fn can_go_back(&self) -> bool {
        self.index > 0
    }

    pub fn can_go_forward(&self) -> bool {
        self.index + 1 < self.history.len()
    }

    fn load_entry(&mut self, entry: HistoryEntry, push: bool) {
        if push {
            self.history.truncate(self.index + 1);
            self.history.push(entry);
            self.index = self.history.len() - 1;
        } else {
            self.history[self.index] = entry;
        }
        let entry = self.history[self.index].clone();
        self.base_url = entry.base_url.clone();
        self.document = Document::parse(&entry.html);
        let title = if self.document.title.is_empty() {
            entry.title.clone()
        } else {
            self.document.title.clone()
        };
        self.title = title.clone();
        self.history[self.index].title = title;
    }

    pub fn load_url(&mut self, url: &str) -> Result<(), WebViewError> {
        let raw = url.trim();
        if raw.is_empty() {
            return Err(self.set_error(WebViewError::new(
                WebViewErrorKind::InvalidUrl,
                "empty URL",
            )));
        }
        let mut target = raw.to_string();
        let scheme = match url_scheme(&target) {
            Some(s) => s,
            None => {
                let current = self.current_url();
                if matches!(url_scheme(&current).as_deref(), Some("http") | Some("https")) {
                    target = resolve_url(&current, &target);
                    match url_scheme(&target) {
                        Some(s) => s,
                        None => {
                            return Err(self.set_error(WebViewError::new(
                                WebViewErrorKind::InvalidUrl,
                                format!("invalid URL: {}", raw),
                            )))
                        }
                    }
                } else {
                    return Err(self.set_error(WebViewError::new(
                        WebViewErrorKind::InvalidUrl,
                        format!("invalid URL: {}", raw),
                    )));
                }
            }
        };
        match scheme.as_str() {
            "about" => {
                if target.eq_ignore_ascii_case("about:blank") {
                    let entry = HistoryEntry {
                        url: "about:blank".to_string(),
                        base_url: None,
                        html: String::new(),
                        title: String::new(),
                        http: false,
                    };
                    self.load_entry(entry, true);
                    self.error = None;
                    Ok(())
                } else {
                    Err(self.set_error(WebViewError::new(
                        WebViewErrorKind::UnsupportedScheme,
                        format!("unsupported about: URL: {}", target),
                    )))
                }
            }
            "data" => match parse_data_url(&target) {
                Ok((_mime, html)) => {
                    let entry = HistoryEntry {
                        url: target,
                        base_url: None,
                        html,
                        title: String::new(),
                        http: false,
                    };
                    self.load_entry(entry, true);
                    self.error = None;
                    Ok(())
                }
                Err(err) => Err(self.set_error(err)),
            },
            "http" | "https" => {
                let fetched = match self.fetcher.as_mut() {
                    Some(fetcher) => Some(fetcher(&target)),
                    None => None,
                };
                let html = match fetched {
                    Some(Ok(html)) => html,
                    Some(Err(msg)) => {
                        return Err(self.set_error(WebViewError::new(
                            WebViewErrorKind::Network,
                            msg,
                        )))
                    }
                    None => String::new(),
                };
                let entry = HistoryEntry {
                    url: target,
                    base_url: None,
                    html,
                    title: String::new(),
                    http: true,
                };
                self.load_entry(entry, true);
                self.error = None;
                Ok(())
            }
            other => Err(self.set_error(WebViewError::new(
                WebViewErrorKind::UnsupportedScheme,
                format!("unsupported URL scheme: {}", other),
            ))),
        }
    }

    fn decode_data_payload(data: &str, encoding: &str) -> Result<String, WebViewError> {
        if encoding.trim().eq_ignore_ascii_case("base64") {
            let bytes = base64_decode(data).ok_or_else(|| {
                WebViewError::new(WebViewErrorKind::InvalidDataUrl, "invalid base64 data")
            })?;
            Ok(String::from_utf8_lossy(&bytes).into_owned())
        } else {
            Ok(data.to_string())
        }
    }

    pub fn load_data(
        &mut self,
        data: &str,
        _mime_type: &str,
        encoding: &str,
    ) -> Result<(), WebViewError> {
        let html = match Self::decode_data_payload(data, encoding) {
            Ok(h) => h,
            Err(err) => return Err(self.set_error(err)),
        };
        let entry = HistoryEntry {
            url: "about:blank".to_string(),
            base_url: None,
            html,
            title: String::new(),
            http: false,
        };
        self.load_entry(entry, true);
        self.error = None;
        Ok(())
    }

    pub fn load_data_with_base_url(
        &mut self,
        base_url: Option<&str>,
        data: &str,
        _mime_type: &str,
        encoding: &str,
        history_url: Option<&str>,
    ) -> Result<(), WebViewError> {
        let html = match Self::decode_data_payload(data, encoding) {
            Ok(h) => h,
            Err(err) => return Err(self.set_error(err)),
        };
        let base = base_url.filter(|s| !s.trim().is_empty()).map(|s| s.trim().to_string());
        let url = history_url
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.trim().to_string())
            .or_else(|| base.clone())
            .unwrap_or_else(|| "about:blank".to_string());
        let entry = HistoryEntry {
            url,
            base_url: base,
            html,
            title: String::new(),
            http: false,
        };
        self.load_entry(entry, true);
        self.error = None;
        Ok(())
    }

    pub fn go_back(&mut self) -> bool {
        if self.index == 0 {
            return false;
        }
        self.index -= 1;
        let entry = self.history[self.index].clone();
        self.load_entry(entry, false);
        self.error = None;
        true
    }

    pub fn go_forward(&mut self) -> bool {
        if self.index + 1 >= self.history.len() {
            return false;
        }
        self.index += 1;
        let entry = self.history[self.index].clone();
        self.load_entry(entry, false);
        self.error = None;
        true
    }

    pub fn reload(&mut self) -> Result<(), WebViewError> {
        let entry = match self.history.get(self.index) {
            Some(e) => e.clone(),
            None => {
                return Err(self.set_error(WebViewError::new(
                    WebViewErrorKind::InvalidUrl,
                    "no page to reload",
                )))
            }
        };
        let mut updated = entry.clone();
        if entry.http {
            let fetched = match self.fetcher.as_mut() {
                Some(fetcher) => Some(fetcher(&entry.url)),
                None => None,
            };
            match fetched {
                Some(Ok(html)) => updated.html = html,
                Some(Err(msg)) => {
                    return Err(self.set_error(WebViewError::new(
                        WebViewErrorKind::Network,
                        msg,
                    )))
                }
                None => {}
            }
        }
        self.load_entry(updated, false);
        self.error = None;
        Ok(())
    }

    pub fn clear_history(&mut self) {
        if let Some(current) = self.history.get(self.index).cloned() {
            self.history = vec![current];
            self.index = 0;
        }
    }

    // -- JavaScript ---------------------------------------------------------

    pub fn add_javascript_interface<F>(
        &mut self,
        name: &str,
        handler: F,
    ) -> Result<(), WebViewError>
    where
        F: FnMut(&str, &[JsValue]) -> Result<JsValue, String> + 'static,
    {
        let name = name.trim();
        if name.is_empty() {
            return Err(WebViewError::new(
                WebViewErrorKind::InvalidSetting,
                "JavaScript interface name must not be empty",
            ));
        }
        self.interfaces.retain(|i| i.name != name);
        self.interfaces.push(JsInterface {
            name: name.to_string(),
            handler: Box::new(handler),
        });
        Ok(())
    }

    pub fn remove_javascript_interface(&mut self, name: &str) -> bool {
        let before = self.interfaces.len();
        self.interfaces.retain(|i| i.name != name);
        self.interfaces.len() != before
    }

    pub fn has_javascript_interface(&self, name: &str) -> bool {
        self.interfaces.iter().any(|i| i.name == name)
    }

    pub fn interface_names(&self) -> Vec<String> {
        self.interfaces.iter().map(|i| i.name.clone()).collect()
    }

    pub fn dispatch_bridge_call(&mut self, call: &JsCall) -> Result<JsValue, WebViewError> {
        if !self.settings.java_script_enabled {
            return Err(WebViewError::new(
                WebViewErrorKind::JavascriptDisabled,
                "JavaScript is disabled",
            ));
        }
        let iface = self
            .interfaces
            .iter_mut()
            .find(|i| i.name == call.interface)
            .ok_or_else(|| {
                WebViewError::new(
                    WebViewErrorKind::UnknownInterface,
                    format!("no JavaScript interface named '{}'", call.interface),
                )
            })?;
        let result = (iface.handler)(&call.method, &call.args);
        result.map_err(|msg| WebViewError::new(WebViewErrorKind::JavascriptError, msg))
    }

    fn set_document_title(&mut self, title: &str) {
        self.document.set_title(title);
        self.title = self.document.title.clone();
        if let Some(entry) = self.history.get_mut(self.index) {
            entry.title = self.title.clone();
        }
    }

    fn refresh_after_mutation(&mut self) {
        self.document.extract();
        if !self.document.title.is_empty() {
            self.title = self.document.title.clone();
        }
        if let Some(entry) = self.history.get_mut(self.index) {
            entry.title = self.title.clone();
        }
    }

    fn read_element_property(
        &self,
        el: &Element,
        prop: &str,
    ) -> Result<JsValue, WebViewError> {
        let s = |v: String| Ok(JsValue::String(v));
        match prop {
            "textContent" => s(el.text_content()),
            "innerText" => Ok(JsValue::String(render_nodes_text(&[Node::Element(
                el.clone(),
            )]))),
            "innerHTML" => s(serialize_nodes(&el.children)),
            "value" => {
                if let Some(v) = el.attr("value") {
                    s(v.to_string())
                } else if el.tag == "textarea" {
                    s(el.text_content())
                } else {
                    s(String::new())
                }
            }
            "checked" => Ok(JsValue::Bool(el.has_attr("checked"))),
            "disabled" => Ok(JsValue::Bool(el.has_attr("disabled"))),
            "id" => s(el.id().unwrap_or("").to_string()),
            "name" => s(el.attr("name").unwrap_or("").to_string()),
            "className" => s(el.class().unwrap_or("").to_string()),
            "placeholder" => s(el.attr("placeholder").unwrap_or("").to_string()),
            "tagName" => s(el.tag.to_ascii_uppercase()),
            "href" | "src" => {
                let attr = el.attr(prop).unwrap_or("");
                if attr.is_empty() {
                    s(String::new())
                } else if let Some(base) = self.base_url.as_deref() {
                    s(resolve_url(base, attr))
                } else {
                    s(attr.to_string())
                }
            }
            other => Err(WebViewError::new(
                WebViewErrorKind::UnsupportedOperation,
                format!("unsupported element property: {}", other),
            )),
        }
    }

    fn assign(&mut self, lhs: &str, value: &JsValue) -> Result<(), WebViewError> {
        let lhs = lhs.trim();
        let lhs = lhs.strip_prefix("window.").unwrap_or(lhs).trim();
        let text = value.to_js_string();
        if lhs == "document.title" {
            self.set_document_title(&text);
            return Ok(());
        }
        if let Some((id, prop)) = parse_get_element_by_id(lhs) {
            let prop = prop.ok_or_else(|| {
                WebViewError::new(
                    WebViewErrorKind::UnsupportedOperation,
                    "cannot assign to an element object",
                )
            })?;
            let mut found = false;
            if let Some(el) = self.document.find_by_id_mut(&id) {
                found = true;
                match prop.as_str() {
                    "textContent" | "innerText" => {
                        el.children = if text.is_empty() {
                            Vec::new()
                        } else {
                            vec![Node::Text(text.clone())]
                        };
                    }
                    "innerHTML" => {
                        el.children = parse_html_fragment(&text);
                    }
                    "value" => {
                        if el.tag == "textarea" {
                            el.children = vec![Node::Text(text.clone())];
                        }
                        el.set_attr("value", &text);
                    }
                    "id" => el.set_attr("id", &text),
                    "name" => el.set_attr("name", &text),
                    "className" => el.set_attr("class", &text),
                    "placeholder" => el.set_attr("placeholder", &text),
                    "checked" | "disabled" => {
                        if value.truthy() {
                            el.set_attr(&prop, &prop);
                        } else {
                            el.remove_attr(&prop);
                        }
                    }
                    other => {
                        return Err(WebViewError::new(
                            WebViewErrorKind::UnsupportedOperation,
                            format!("unsupported assignment to element property: {}", other),
                        ))
                    }
                }
            }
            if !found {
                return Err(WebViewError::new(
                    WebViewErrorKind::MissingElement,
                    format!("no element with id '{}'", id),
                ));
            }
            self.refresh_after_mutation();
            return Ok(());
        }
        Err(WebViewError::new(
            WebViewErrorKind::UnsupportedOperation,
            format!("unsupported assignment target: {}", lhs),
        ))
    }

    fn eval_expr(&mut self, expr: &str) -> Result<JsValue, WebViewError> {
        let e = expr.trim();
        if let Some(v) = parse_js_literal(e) {
            return Ok(v);
        }
        let e_norm = e.strip_prefix("window.").unwrap_or(e);
        match e_norm {
            "document.title" => return Ok(JsValue::String(self.title.clone())),
            "document.URL"
            | "document.location"
            | "document.location.href"
            | "location.href"
            | "location" => return Ok(JsValue::String(self.current_url())),
            "document.body.innerText"
            | "document.body.textContent"
            | "document.documentElement.innerText"
            | "document.documentElement.textContent" => {
                return Ok(JsValue::String(self.document.render_text()))
            }
            "document.links.length" => {
                return Ok(JsValue::Number(self.document.links.len() as f64))
            }
            "document.images.length" => {
                return Ok(JsValue::Number(self.document.images.len() as f64))
            }
            "document.forms.length" => {
                return Ok(JsValue::Number(self.document.forms.len() as f64))
            }
            _ => {}
        }
        if let Some((id, prop)) = parse_get_element_by_id(e) {
            let el = match self.document.find_by_id(&id) {
                Some(el) => el,
                None => return Ok(JsValue::Null),
            };
            return match prop {
                Some(p) => self.read_element_property(el, &p),
                None => Ok(JsValue::String(el.text_content())),
            };
        }
        if e_norm.starts_with("console.log(")
            || e_norm.starts_with("console.warn(")
            || e_norm.starts_with("console.error(")
            || e_norm.starts_with("alert(")
        {
            return Ok(JsValue::Undefined);
        }
        if let Some(call) = parse_bridge_call(e) {
            return self.dispatch_bridge_call(&call);
        }
        Err(WebViewError::new(
            WebViewErrorKind::JavascriptError,
            format!("unsupported JavaScript expression: {}", e),
        ))
    }

    /// Evaluate a small, safe subset of JavaScript: property reads/writes on
    /// `document` and `getElementById`, and bridge calls.
    pub fn evaluate_javascript(&mut self, script: &str) -> Result<JsValue, WebViewError> {
        if !self.settings.java_script_enabled {
            return Err(WebViewError::new(
                WebViewErrorKind::JavascriptDisabled,
                "JavaScript is disabled",
            ));
        }
        let mut text = script.trim();
        if let Some(rest) = text.strip_prefix("javascript:") {
            text = rest.trim();
        }
        while let Some(stripped) = text.strip_suffix(';') {
            text = stripped.trim_end();
        }
        if let Some(rest) = text.strip_prefix("return ") {
            text = rest.trim();
        }
        if text.is_empty() {
            return Ok(JsValue::Undefined);
        }
        if let Some((lhs, rhs)) = split_assignment(text) {
            let value = self.eval_expr(rhs)?;
            self.assign(lhs.trim(), &value)?;
            return Ok(value);
        }
        self.eval_expr(text)
    }
}

fn parse_get_element_by_id(expr: &str) -> Option<(String, Option<String>)> {
    let e = expr.trim();
    let e = e.strip_prefix("window.").unwrap_or(e).trim();
    let prefix = "document.getElementById(";
    if !e.starts_with(prefix) {
        return None;
    }
    let rest = &e[prefix.len()..];
    let mut quote: Option<char> = None;
    let mut esc = false;
    let mut close = None;
    for (i, ch) in rest.char_indices() {
        if let Some(q) = quote {
            if esc {
                esc = false;
            } else if ch == '\\' {
                esc = true;
            } else if ch == q {
                quote = None;
            }
        } else if ch == '\'' || ch == '"' {
            quote = Some(ch);
        } else if ch == ')' {
            close = Some(i);
            break;
        }
    }
    let close = close?;
    let inner = rest[..close].trim();
    let (id, consumed) = parse_js_string_at(inner)?;
    if consumed != inner.len() {
        return None;
    }
    let tail = rest[close + 1..].trim();
    if tail.is_empty() {
        return Some((id, None));
    }
    let prop = tail.strip_prefix('.')?.trim();
    if prop.is_empty()
        || !prop
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
    {
        return None;
    }
    Some((id, Some(prop.to_string())))
}

fn split_assignment(s: &str) -> Option<(&str, &str)> {
    let bytes = s.as_bytes();
    let mut quote: Option<char> = None;
    let mut esc = false;
    let mut depth = 0i32;
    let mut i = 0;
    while i < s.len() {
        let ch = s[i..].chars().next().unwrap();
        let clen = ch.len_utf8();
        if let Some(q) = quote {
            if esc {
                esc = false;
            } else if ch == '\\' {
                esc = true;
            } else if ch == q {
                quote = None;
            }
            i += clen;
            continue;
        }
        if ch == '\'' || ch == '"' {
            quote = Some(ch);
            i += clen;
            continue;
        }
        if ch == '(' || ch == '[' || ch == '{' {
            depth += 1;
            i += clen;
            continue;
        }
        if ch == ')' || ch == ']' || ch == '}' {
            depth -= 1;
            i += clen;
            continue;
        }
        if ch == '=' && depth == 0 {
            let prev = if i > 0 { bytes[i - 1] as char } else { ' ' };
            let next = if i + 1 < bytes.len() {
                bytes[i + 1] as char
            } else {
                ' '
            };
            if next == '=' {
                i += 2;
                continue;
            }
            if matches!(
                prev,
                '=' | '!' | '<' | '>' | '+' | '-' | '*' | '/' | '%' | '&' | '|' | '^'
            ) {
                i += 1;
                continue;
            }
            let lhs = &s[..i];
            let rhs = &s[i + 1..];
            if lhs.trim().is_empty() || rhs.trim().is_empty() {
                return None;
            }
            return Some((lhs, rhs));
        }
        i += clen;
    }
    None
}
