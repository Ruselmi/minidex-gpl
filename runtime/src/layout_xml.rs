// SPDX-License-Identifier: GPL-3.0-or-later
//! Binary Android XML (AXML) layout reader.

const RES_STRING_POOL_TYPE: u16 = 0x0001;
const RES_XML_TYPE: u16 = 0x0003;
const RES_XML_START_NAMESPACE_TYPE: u16 = 0x0100;
const RES_XML_END_NAMESPACE_TYPE: u16 = 0x0101;
const RES_XML_START_ELEMENT_TYPE: u16 = 0x0102;
const RES_XML_END_ELEMENT_TYPE: u16 = 0x0103;
const RES_XML_CDATA_TYPE: u16 = 0x0104;
const RES_XML_RESOURCE_MAP_TYPE: u16 = 0x0180;

const NO_INDEX: u32 = 0xFFFF_FFFF;
const UTF8_FLAG: u32 = 0x100;

const TYPE_REFERENCE: u8 = 0x01;
const TYPE_STRING: u8 = 0x03;
const TYPE_INT_DEC: u8 = 0x10;
const TYPE_INT_HEX: u8 = 0x11;
const TYPE_INT_BOOLEAN: u8 = 0x12;

#[derive(Clone, Debug, PartialEq)]
pub enum AttrValue {
    Str(String),
    Int(i32),
    Bool(bool),
    Ref(u32),
    Other,
}

#[derive(Clone, Debug)]
pub struct LayoutNode {
    pub tag: String,
    pub attrs: Vec<(String, AttrValue)>,
    pub children: Vec<LayoutNode>,
}

impl LayoutNode {
    pub fn new(tag: impl Into<String>) -> Self {
        Self { tag: tag.into(), attrs: Vec::new(), children: Vec::new() }
    }

    pub fn attr(&self, name: &str) -> Option<&AttrValue> {
        let key = normalize_attr_name(name);
        self.attrs
            .iter()
            .find(|(k, _)| *k == key || k.as_str() == name)
            .map(|(_, v)| v)
    }

    pub fn attr_str(&self, name: &str) -> Option<&str> {
        match self.attr(name)? {
            AttrValue::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn attr_int(&self, name: &str) -> Option<i32> {
        match self.attr(name)? {
            AttrValue::Int(v) => Some(*v),
            _ => None,
        }
    }

    pub fn attr_bool(&self, name: &str) -> Option<bool> {
        match self.attr(name)? {
            AttrValue::Bool(v) => Some(*v),
            _ => None,
        }
    }

    pub fn attr_ref(&self, name: &str) -> Option<u32> {
        match self.attr(name)? {
            AttrValue::Ref(v) => Some(*v),
            _ => None,
        }
    }
}

fn normalize_attr_name(name: &str) -> String {
    match name.rfind(':') {
        Some(i) if i + 1 < name.len() => name[i + 1..].to_string(),
        _ => name.to_string(),
    }
}

fn u16_at(bytes: &[u8], off: usize) -> Result<u16, String> {
    let s = bytes
        .get(off..off.checked_add(2).ok_or("offset overflow")?)
        .ok_or_else(|| format!("truncated AXML at offset {off}"))?;
    Ok(u16::from_le_bytes([s[0], s[1]]))
}

fn u32_at(bytes: &[u8], off: usize) -> Result<u32, String> {
    let s = bytes
        .get(off..off.checked_add(4).ok_or("offset overflow")?)
        .ok_or_else(|| format!("truncated AXML at offset {off}"))?;
    Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn read_len8(bytes: &[u8], p: usize, end: usize) -> Result<(usize, usize), String> {
    if p >= end {
        return Err("truncated string pool length".into());
    }
    let b0 = bytes[p];
    if b0 & 0x80 != 0 {
        if p + 1 >= end {
            return Err("truncated string pool length".into());
        }
        Ok(((((b0 & 0x7f) as usize) << 8) | bytes[p + 1] as usize, p + 2))
    } else {
        Ok((b0 as usize, p + 1))
    }
}

fn read_len16(bytes: &[u8], p: usize, end: usize) -> Result<(usize, usize), String> {
    if p + 2 > end {
        return Err("truncated string pool length".into());
    }
    let v0 = u16::from_le_bytes([bytes[p], bytes[p + 1]]);
    if v0 & 0x8000 != 0 {
        if p + 4 > end {
            return Err("truncated string pool length".into());
        }
        let v1 = u16::from_le_bytes([bytes[p + 2], bytes[p + 3]]);
        Ok(((((v0 & 0x7fff) as usize) << 16) | v1 as usize, p + 4))
    } else {
        Ok((v0 as usize, p + 2))
    }
}

fn parse_string_pool(
    bytes: &[u8],
    start: usize,
    header_size: usize,
    chunk_size: usize,
) -> Result<Vec<String>, String> {
    if header_size < 28 {
        return Err("string pool header too small".into());
    }
    let end = start
        .checked_add(chunk_size)
        .ok_or("string pool size overflow")?;
    if end > bytes.len() {
        return Err("string pool extends past end of input".into());
    }
    let count = u32_at(bytes, start + 8)? as usize;
    let flags = u32_at(bytes, start + 16)?;
    let strings_start = u32_at(bytes, start + 20)? as usize;

    let offsets_end = start
        .checked_add(header_size)
        .and_then(|v| v.checked_add(count.checked_mul(4)?))
        .ok_or("string pool offset table overflow")?;
    if offsets_end > end {
        return Err("string pool offset table out of bounds".into());
    }
    let data_start = start
        .checked_add(strings_start)
        .ok_or("string pool data offset overflow")?;
    if data_start > end {
        return Err("string pool data out of bounds".into());
    }

    let utf8 = flags & UTF8_FLAG != 0;
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let rel = u32_at(bytes, start + header_size + i * 4)? as usize;
        let mut p = data_start
            .checked_add(rel)
            .ok_or("string offset overflow")?;
        if p >= end {
            return Err("string offset out of range".into());
        }
        if utf8 {
            let (_, np) = read_len8(bytes, p, end)?;
            p = np;
            let (byte_len, np) = read_len8(bytes, p, end)?;
            p = np;
            let str_end = p.checked_add(byte_len).ok_or("string length overflow")?;
            if str_end > end {
                return Err("string data out of range".into());
            }
            out.push(String::from_utf8_lossy(&bytes[p..str_end]).into_owned());
        } else {
            let (unit_len, np) = read_len16(bytes, p, end)?;
            p = np;
            let byte_len = unit_len.checked_mul(2).ok_or("string length overflow")?;
            let str_end = p.checked_add(byte_len).ok_or("string length overflow")?;
            if str_end > end {
                return Err("string data out of range".into());
            }
            let mut units = Vec::with_capacity(unit_len);
            for k in 0..unit_len {
                units.push(u16::from_le_bytes([bytes[p + 2 * k], bytes[p + 2 * k + 1]]));
            }
            let s: String = char::decode_utf16(units)
                .map(|r| r.unwrap_or('\u{FFFD}'))
                .collect();
            out.push(s);
        }
    }
    Ok(out)
}

fn decode_attr_value(raw: u32, data_type: u8, data: u32, strings: &[String]) -> AttrValue {
    match data_type {
        TYPE_STRING => {
            let idx = if data != NO_INDEX { data } else { raw };
            match strings.get(idx as usize) {
                Some(s) => AttrValue::Str(s.clone()),
                None => AttrValue::Other,
            }
        }
        TYPE_INT_DEC | TYPE_INT_HEX => AttrValue::Int(data as i32),
        TYPE_INT_BOOLEAN => AttrValue::Bool(data != 0),
        TYPE_REFERENCE => AttrValue::Ref(data),
        _ => AttrValue::Other,
    }
}

fn string_at(strings: &[String], idx: u32, what: &str) -> Result<String, String> {
    if idx == NO_INDEX {
        return Err(format!("missing {what} string index"));
    }
    strings
        .get(idx as usize)
        .cloned()
        .ok_or_else(|| format!("{what} string index {idx} out of range"))
}

fn parse_start_element(
    bytes: &[u8],
    off: usize,
    header_size: usize,
    chunk_size: usize,
    strings: &[String],
) -> Result<LayoutNode, String> {
    if header_size < 16 || chunk_size < header_size {
        return Err("start element chunk too small".into());
    }
    let end = off.checked_add(chunk_size).ok_or("chunk size overflow")?;
    let name_idx = u32_at(bytes, off + 20)?;
    let attr_start = u16_at(bytes, off + 24)? as usize;
    let attr_size = u16_at(bytes, off + 26)? as usize;
    let attr_count = u16_at(bytes, off + 28)? as usize;

    let attrs_base = off
        .checked_add(16)
        .and_then(|v| v.checked_add(attr_start))
        .ok_or("attribute table offset overflow")?;
    if attr_count > 0 {
        if attr_size < 20 {
            return Err("attribute record too small".into());
        }
        let attrs_end = attrs_base
            .checked_add(
                attr_count
                    .checked_mul(attr_size)
                    .ok_or("attribute table overflow")?,
            )
            .ok_or("attribute table overflow")?;
        if attrs_end > end {
            return Err("attribute table out of bounds".into());
        }
    }

    let tag = string_at(strings, name_idx, "element name")?;
    let mut node = LayoutNode::new(tag);
    for i in 0..attr_count {
        let a = attrs_base + i * attr_size;
        let name_idx = u32_at(bytes, a + 4)?;
        let raw = u32_at(bytes, a + 8)?;
        let data_type = bytes[a + 15];
        let data = u32_at(bytes, a + 16)?;
        let raw_name = string_at(strings, name_idx, "attribute name")?;
        let key = normalize_attr_name(&raw_name);
        let value = decode_attr_value(raw, data_type, data, strings);
        node.attrs.push((key, value));
    }
    Ok(node)
}

pub fn parse_layout(bytes: &[u8]) -> Result<LayoutNode, String> {
    if bytes.len() < 8 {
        return Err("input too short to be binary XML".into());
    }
    let chunk_type = u16_at(bytes, 0)?;
    if chunk_type != RES_XML_TYPE {
        return Err(format!("not a binary XML document (chunk type 0x{chunk_type:04x})"));
    }
    let header_size = u16_at(bytes, 2)? as usize;
    let total_size = u32_at(bytes, 4)? as usize;
    if header_size < 8 || header_size > bytes.len() {
        return Err("bad binary XML header size".into());
    }
    if total_size < header_size || total_size > bytes.len() {
        return Err("truncated binary XML document".into());
    }

    let mut strings: Vec<String> = Vec::new();
    let mut stack: Vec<LayoutNode> = Vec::new();
    let mut root: Option<LayoutNode> = None;

    let mut off = header_size;
    while off < total_size {
        if off + 8 > total_size {
            if bytes[off..total_size].iter().all(|&b| b == 0) {
                break;
            }
            return Err("truncated chunk header".into());
        }
        let cty = u16_at(bytes, off)?;
        let chs = u16_at(bytes, off + 2)? as usize;
        let csz = u32_at(bytes, off + 4)? as usize;
        if chs < 8 || csz < chs || off.checked_add(csz).map_or(true, |e| e > total_size) {
            return Err(format!("bad chunk (type 0x{cty:04x}) at offset {off}"));
        }

        match cty {
            RES_STRING_POOL_TYPE => {
                strings = parse_string_pool(bytes, off, chs, csz)?;
            }
            RES_XML_RESOURCE_MAP_TYPE
            | RES_XML_START_NAMESPACE_TYPE
            | RES_XML_END_NAMESPACE_TYPE
            | RES_XML_CDATA_TYPE => {}
            RES_XML_START_ELEMENT_TYPE => {
                let node = parse_start_element(bytes, off, chs, csz, &strings)?;
                stack.push(node);
            }
            RES_XML_END_ELEMENT_TYPE => {
                if chs < 16 || csz < 24 {
                    return Err("end element chunk too small".into());
                }
                let node = stack.pop().ok_or("unexpected end element")?;
                match stack.last_mut() {
                    Some(parent) => parent.children.push(node),
                    None => {
                        if root.is_some() {
                            return Err("multiple root elements".into());
                        }
                        root = Some(node);
                    }
                }
            }
            _ => {}
        }

        off += csz;
    }

    if let Some(open) = stack.first() {
        return Err(format!("unclosed element <{}>", open.tag));
    }
    root.ok_or_else(|| "binary XML document has no root element".into())
}
