// SPDX-License-Identifier: GPL-3.0-or-later
//! Android `resources.arsc` reader.
//!
//! Parses the resource table (chunk `RES_TABLE_TYPE`), its global string pool,
//! package chunks and their type chunks, and indexes simple entry values by
//! resource id (`package << 24 | type << 16 | entry`). Complex/bag entries
//! (arrays, styleables) are recorded separately as a minimal list of
//! `ResValue` items. Resource names and type names are recovered from the
//! package's type and key string pools. References (`TYPE_REFERENCE`) are
//! resolved on lookup.

use std::collections::HashMap;

const RES_STRING_POOL_TYPE: u16 = 0x0001;
const RES_TABLE_TYPE: u16 = 0x0002;
const RES_TABLE_PACKAGE_TYPE: u16 = 0x0200;
const RES_TABLE_TYPE_TYPE: u16 = 0x0201;

const TYPE_NULL: u8 = 0x00;
const TYPE_REFERENCE: u8 = 0x01;
const TYPE_ATTRIBUTE: u8 = 0x02;
const TYPE_STRING: u8 = 0x03;
const TYPE_DYNAMIC_REFERENCE: u8 = 0x07;
const TYPE_DYNAMIC_ATTRIBUTE: u8 = 0x08;
const TYPE_INT_DEC: u8 = 0x10;
const TYPE_INT_HEX: u8 = 0x11;
const TYPE_INT_BOOLEAN: u8 = 0x12;
const TYPE_LAST_INT: u8 = 0x1f;
const TYPE_DIMENSION: u8 = 0x05;
const TYPE_FLOAT: u8 = 0x04;

const ENTRY_FLAG_COMPLEX: u16 = 0x0001;
const ENTRY_FLAG_COMPACT: u16 = 0x0008;

const TYPE_FLAG_SPARSE: u8 = 0x01;
const TYPE_FLAG_OFFSET16: u8 = 0x02;

const NO_ENTRY32: u32 = 0xffff_ffff;
const NO_ENTRY16: u16 = 0xffff;

const MAX_REF_DEPTH: u32 = 16;

/// A resolved resource value.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    String(String),
    Int(i32),
    Bool(bool),
    /// An unresolved reference (the target id has no value).
    Ref(u32),
    /// Any other value kind (float, dimension, color, ...).
    Other,
}

#[derive(Clone, Copy, Debug)]
struct RawValue {
    data_type: u8,
    data: u32,
}

/// One item of a complex/bag resource entry (`ResTable_map`): the attribute
/// name id it is bound to and its raw typed value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResValue {
    pub name: u32,
    pub data_type: u8,
    pub data: u32,
}

/// A complex entry: a parent reference (normally 0 for arrays) and its items.
#[derive(Clone, Debug, Default)]
pub struct Bag {
    pub parent: u32,
    pub items: Vec<ResValue>,
}

#[derive(Clone, Debug, Default)]
pub struct Resources {
    strings: Vec<String>,
    entries: HashMap<u32, Vec<RawValue>>,
    bags: HashMap<u32, Vec<Bag>>,
    names: HashMap<u32, String>,
    type_names: HashMap<u32, String>,
}

fn rd_u16(b: &[u8], off: usize) -> Option<u16> {
    let s = b.get(off..off.checked_add(2)?)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

fn rd_u32(b: &[u8], off: usize) -> Option<u32> {
    let s = b.get(off..off.checked_add(4)?)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn read_utf8_len(b: &[u8], p: &mut usize) -> Option<usize> {
    let b0 = *b.get(*p)?;
    *p += 1;
    if b0 & 0x80 != 0 {
        let b1 = *b.get(*p)? as usize;
        *p += 1;
        Some(((b0 as usize & 0x7f) << 8) | b1)
    } else {
        Some(b0 as usize)
    }
}

fn parse_string_pool(b: &[u8]) -> Option<Vec<String>> {
    if b.len() < 28 || rd_u16(b, 0)? != RES_STRING_POOL_TYPE {
        return None;
    }
    let header_size = rd_u16(b, 2)? as usize;
    let chunk_size = rd_u32(b, 4)? as usize;
    let end = chunk_size.min(b.len());
    let count = rd_u32(b, 8)? as usize;
    let flags = rd_u32(b, 16)?;
    let strings_start = rd_u32(b, 20)? as usize;
    let utf8 = flags & 0x100 != 0;
    let offsets_base = header_size;
    offsets_base.checked_add(count.checked_mul(4)?)?;
    if offsets_base + count * 4 > end {
        return None;
    }
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let off = rd_u32(b, offsets_base + i * 4)? as usize;
        let mut p = match strings_start.checked_add(off) {
            Some(p) if p < end => p,
            _ => {
                out.push(String::new());
                continue;
            }
        };
        if utf8 {
            let s = (|| -> Option<String> {
                // UTF-16 length (skipped), then UTF-8 byte length.
                read_utf8_len(b, &mut p)?;
                let len = read_utf8_len(b, &mut p)?;
                let bytes = b.get(p..p.checked_add(len)?)?;
                Some(String::from_utf8_lossy(bytes).into_owned())
            })();
            out.push(s.unwrap_or_default());
        } else {
            let s = (|| -> Option<String> {
                let first = rd_u16(b, p)? as usize;
                p += 2;
                let len = if first & 0x8000 != 0 {
                    let low = rd_u16(b, p)? as usize;
                    p += 2;
                    ((first & 0x7fff) << 16) | low
                } else {
                    first
                };
                let mut units = Vec::with_capacity(len.min(1024));
                for i in 0..len {
                    match rd_u16(b, p + i * 2) {
                        Some(u) => units.push(u),
                        None => break,
                    }
                }
                Some(
                    char::decode_utf16(units)
                        .map(|r| r.unwrap_or('\u{fffd}'))
                        .collect(),
                )
            })();
            out.push(s.unwrap_or_default());
        }
    }
    Some(out)
}

fn config_is_default(cfg: &[u8]) -> bool {
    let size = rd_u32(cfg, 0).unwrap_or(0) as usize;
    let end = size.min(cfg.len());
    if end <= 4 {
        return true;
    }
    cfg[4..end].iter().all(|&b| b == 0)
}

fn record_entry(
    out: &mut HashMap<u32, Vec<RawValue>>,
    id: u32,
    data_type: u8,
    data: u32,
    default_cfg: bool,
) {
    let rv = RawValue { data_type, data };
    let vec = out.entry(id).or_default();
    if default_cfg {
        vec.insert(0, rv);
    } else {
        vec.push(rv);
    }
}

fn parse_type_chunk(
    b: &[u8],
    pkg_id: u32,
    type_id_offset: u32,
    type_names: &[String],
    key_names: &[String],
    res: &mut Resources,
) {
    if b.len() < 20 || rd_u16(b, 0) != Some(RES_TABLE_TYPE_TYPE) {
        return;
    }
    let header_size = rd_u16(b, 2).unwrap_or(0) as usize;
    let chunk_size = rd_u32(b, 4).unwrap_or(0) as usize;
    let end = chunk_size.min(b.len());
    if header_size < 20 || header_size > end {
        return;
    }
    let type_id = b[8] as u32;
    let flags = b[9];
    let entry_count = rd_u32(b, 12).unwrap_or(0) as usize;
    let entries_start = rd_u32(b, 16).unwrap_or(0) as usize;
    let sparse = flags & TYPE_FLAG_SPARSE != 0;
    let offset16 = flags & TYPE_FLAG_OFFSET16 != 0;
    let default_cfg = config_is_default(&b[20..header_size]);
    let rec_size = if offset16 && !sparse { 2 } else { 4 };
    let max_recs = end.saturating_sub(header_size) / rec_size;
    let count = entry_count.min(max_recs);
    let type_name = (type_id as usize)
        .checked_sub(1)
        .and_then(|i| type_names.get(i))
        .cloned()
        .unwrap_or_default();

    for i in 0..count {
        let rec = header_size + i * rec_size;
        let (entry_index, rel) = if sparse {
            let raw = match rd_u32(b, rec) {
                Some(v) => v,
                None => continue,
            };
            let idx = (raw & 0xffff) as usize;
            let off = (raw >> 16) as u16;
            if off == NO_ENTRY16 {
                continue;
            }
            (idx, off as usize * 4)
        } else if offset16 {
            let off = match rd_u16(b, rec) {
                Some(v) => v,
                None => continue,
            };
            if off == NO_ENTRY16 {
                continue;
            }
            (i, off as usize * 4)
        } else {
            let off = match rd_u32(b, rec) {
                Some(v) => v,
                None => continue,
            };
            if off == NO_ENTRY32 {
                continue;
            }
            (i, off as usize)
        };
        let e = match entries_start.checked_add(rel) {
            Some(e) if e + 8 <= end => e,
            _ => continue,
        };
        let eflags = match rd_u16(b, e + 2) {
            Some(f) => f,
            None => continue,
        };
        let key = if eflags & ENTRY_FLAG_COMPACT != 0 {
            rd_u16(b, e).unwrap_or(0) as u32
        } else {
            rd_u32(b, e + 4).unwrap_or(u32::MAX)
        };
        let id = (pkg_id << 24)
            | (((type_id + type_id_offset) & 0xff) << 16)
            | (entry_index as u32 & 0xffff);
        if let Some(k) = key_names.get(key as usize) {
            res.names.entry(id).or_insert_with(|| k.clone());
        }
        if !type_name.is_empty() {
            res.type_names.entry(id).or_insert(type_name.clone());
        }
        if eflags & ENTRY_FLAG_COMPLEX != 0 && eflags & ENTRY_FLAG_COMPACT == 0 {
            // ResTable_map_entry: base entry (8) + parent (4) + count (4).
            let esize = match rd_u16(b, e) {
                Some(s) if s >= 16 => s as usize,
                _ => continue,
            };
            let parent = match rd_u32(b, e + 8) {
                Some(v) => v,
                None => continue,
            };
            let item_count = match rd_u32(b, e + 12) {
                Some(v) => v as usize,
                None => continue,
            };
            let maps_start = e + esize;
            let mut items = Vec::with_capacity(item_count.min(256));
            for j in 0..item_count {
                let m = match maps_start.checked_add(j * 12) {
                    Some(m) if m + 12 <= end => m,
                    _ => break,
                };
                let name = match rd_u32(b, m) {
                    Some(v) => v,
                    None => break,
                };
                let data_type = b[m + 7];
                let data = match rd_u32(b, m + 8) {
                    Some(v) => v,
                    None => break,
                };
                items.push(ResValue {
                    name,
                    data_type,
                    data,
                });
            }
            let bag = Bag { parent, items };
            let vec = res.bags.entry(id).or_default();
            if default_cfg {
                vec.insert(0, bag);
            } else {
                vec.push(bag);
            }
            continue;
        }
        let (data_type, data) = if eflags & ENTRY_FLAG_COMPACT != 0 {
            // Compact entry: key:u16, flags:u16 (high byte = data type), data:u32.
            let data = match rd_u32(b, e + 4) {
                Some(d) => d,
                None => continue,
            };
            ((eflags >> 8) as u8, data)
        } else {
            let esize = match rd_u16(b, e) {
                Some(s) if s >= 8 => s as usize,
                _ => continue,
            };
            let v = match e.checked_add(esize) {
                Some(v) if v + 8 <= end => v,
                _ => continue,
            };
            let dt = b[v + 3];
            let data = match rd_u32(b, v + 4) {
                Some(d) => d,
                None => continue,
            };
            (dt, data)
        };
        if data_type == TYPE_NULL {
            continue;
        }
        record_entry(&mut res.entries, id, data_type, data, default_cfg);
    }
}

fn parse_package(res: &mut Resources, b: &[u8]) -> Result<(), String> {
    if b.len() < 284 || rd_u16(b, 0) != Some(RES_TABLE_PACKAGE_TYPE) {
        return Err("invalid RES_TABLE_PACKAGE_TYPE chunk".into());
    }
    let header_size = rd_u16(b, 2).ok_or("truncated package header")? as usize;
    let chunk_size = rd_u32(b, 4).ok_or("truncated package header")? as usize;
    let end = chunk_size.min(b.len());
    if header_size < 284 || header_size > end {
        return Err("invalid package header size".into());
    }
    let pkg = &b[..end];
    let pkg_id = rd_u32(pkg, 8).unwrap_or(0);
    let type_id_offset = if header_size >= 288 {
        rd_u32(pkg, 284).unwrap_or(0)
    } else {
        0
    };
    let mut type_names = Vec::new();
    let type_pool_off = rd_u32(pkg, 268).unwrap_or(0) as usize;
    if type_pool_off >= header_size && type_pool_off < end {
        type_names = parse_string_pool(&pkg[type_pool_off..end]).unwrap_or_default();
    }
    let mut key_names = Vec::new();
    let key_pool_off = rd_u32(pkg, 276).unwrap_or(0) as usize;
    if key_pool_off >= header_size && key_pool_off < end {
        key_names = parse_string_pool(&pkg[key_pool_off..end]).unwrap_or_default();
    }
    let mut off = header_size;
    while off + 8 <= end {
        let ctype = rd_u16(pkg, off).unwrap_or(0);
        let csize = rd_u32(pkg, off + 4).unwrap_or(0) as usize;
        if csize < 8 || off + csize > end {
            break;
        }
        if ctype == RES_TABLE_TYPE_TYPE {
            parse_type_chunk(
                &pkg[off..off + csize],
                pkg_id,
                type_id_offset,
                &type_names,
                &key_names,
                res,
            );
        }
        off += csize;
    }
    Ok(())
}

/// Parse a `resources.arsc` file image.
pub fn parse_arsc(bytes: &[u8]) -> Result<Resources, String> {
    if bytes.len() < 12 || rd_u16(bytes, 0) != Some(RES_TABLE_TYPE) {
        return Err("not a resources.arsc table".into());
    }
    let header_size = rd_u16(bytes, 2).ok_or("truncated table header")? as usize;
    let size = rd_u32(bytes, 4).ok_or("truncated table header")? as usize;
    if header_size < 12 || size < header_size {
        return Err("invalid resource table header".into());
    }
    let end = size.min(bytes.len());
    let mut res = Resources::default();
    let mut off = header_size;
    while off + 8 <= end {
        let ctype = rd_u16(bytes, off).unwrap_or(0);
        let csize = rd_u32(bytes, off + 4).unwrap_or(0) as usize;
        if csize < 8 || off + csize > end {
            break;
        }
        let chunk = &bytes[off..off + csize];
        match ctype {
            RES_STRING_POOL_TYPE => {
                if let Some(pool) = parse_string_pool(chunk) {
                    res.strings = pool;
                }
            }
            RES_TABLE_PACKAGE_TYPE => parse_package(&mut res, chunk)?,
            _ => {}
        }
        off += csize;
    }
    Ok(res)
}

impl Resources {
    /// Sorted list of all resource ids with at least one simple value.
    pub fn ids(&self) -> Vec<u32> {
        let mut ids: Vec<u32> = self.entries.keys().copied().collect();
        ids.sort_unstable();
        ids
    }

    pub fn has(&self, id: u32) -> bool {
        self.entries.contains_key(&id)
    }

    /// Sorted list of all complex/bag resource ids.
    pub fn bag_ids(&self) -> Vec<u32> {
        let mut ids: Vec<u32> = self.bags.keys().copied().collect();
        ids.sort_unstable();
        ids
    }

    pub fn has_bag(&self, id: u32) -> bool {
        self.bags.contains_key(&id)
    }

    /// Entry name of a resource id, from the package's key string pool.
    pub fn name(&self, id: u32) -> Option<String> {
        self.names.get(&id).cloned()
    }

    /// Resource type name of a resource id (e.g. `string`, `layout`, `array`).
    pub fn type_name(&self, id: u32) -> Option<String> {
        self.type_names.get(&id).cloned()
    }

    fn resolve(&self, id: u32, depth: u32) -> Option<Value> {
        if depth > MAX_REF_DEPTH {
            return None;
        }
        let candidates = self.entries.get(&id)?;
        let mut dangling_ref = None;
        for rv in candidates {
            match self.classify_raw(rv.data_type, rv.data, depth) {
                RawOutcome::Value(v) => return Some(v),
                RawOutcome::Dangling(t) => dangling_ref = Some(t),
                RawOutcome::Skip => continue,
            }
        }
        dangling_ref.map(Value::Ref)
    }

    fn classify_raw(&self, data_type: u8, data: u32, depth: u32) -> RawOutcome {
        match data_type {
            TYPE_REFERENCE | TYPE_DYNAMIC_REFERENCE => {
                if data == 0 {
                    return RawOutcome::Skip;
                }
                match self.resolve(data, depth + 1) {
                    Some(Value::Ref(target)) => RawOutcome::Dangling(target),
                    Some(v) => RawOutcome::Value(v),
                    None => RawOutcome::Dangling(data),
                }
            }
            TYPE_ATTRIBUTE | TYPE_DYNAMIC_ATTRIBUTE => RawOutcome::Dangling(data),
            TYPE_STRING => RawOutcome::Value(Value::String(
                self.strings.get(data as usize).cloned().unwrap_or_default(),
            )),
            TYPE_INT_DEC | TYPE_INT_HEX => RawOutcome::Value(Value::Int(data as i32)),
            TYPE_INT_BOOLEAN => RawOutcome::Value(Value::Bool(data != 0)),
            dt if dt >= TYPE_INT_DEC && dt <= TYPE_LAST_INT => {
                RawOutcome::Value(Value::Int(data as i32))
            }
            _ => RawOutcome::Value(Value::Other),
        }
    }

    /// Raw (data_type, data) pair of the selected candidate for a simple id,
    /// following reference chains.
    pub fn raw(&self, id: u32) -> Option<(u8, u32)> {
        self.raw_depth(id, 0)
    }

    fn raw_depth(&self, id: u32, depth: u32) -> Option<(u8, u32)> {
        if depth > MAX_REF_DEPTH {
            return None;
        }
        let rv = self.entries.get(&id)?.first()?;
        match rv.data_type {
            TYPE_REFERENCE | TYPE_DYNAMIC_REFERENCE if rv.data != 0 => {
                self.raw_depth(rv.data, depth + 1).or(Some((rv.data_type, rv.data)))
            }
            _ => Some((rv.data_type, rv.data)),
        }
    }

    /// Raw `data` of a `TYPE_DIMENSION` value (complex fixed-point float).
    pub fn dimension_raw(&self, id: u32) -> Option<u32> {
        let (dt, data) = self.raw(id)?;
        if dt == TYPE_DIMENSION {
            Some(data)
        } else {
            None
        }
    }

    /// Raw `data` of a `TYPE_FLOAT` value.
    pub fn float_raw(&self, id: u32) -> Option<u32> {
        let (dt, data) = self.raw(id)?;
        if dt == TYPE_FLOAT {
            Some(data)
        } else {
            None
        }
    }

    /// Resolve a resource id (following reference chains) to a typed value.
    pub fn value(&self, id: u32) -> Option<Value> {
        self.resolve(id, 0)
    }

    pub fn string(&self, id: u32) -> Option<String> {
        match self.resolve(id, 0) {
            Some(Value::String(s)) => Some(s),
            _ => None,
        }
    }

    pub fn int(&self, id: u32) -> Option<i32> {
        match self.resolve(id, 0) {
            Some(Value::Int(i)) => Some(i),
            _ => None,
        }
    }

    pub fn bool(&self, id: u32) -> Option<bool> {
        match self.resolve(id, 0) {
            Some(Value::Bool(b)) => Some(b),
            _ => None,
        }
    }

    /// Layout path for a layout resource id, e.g. `res/layout/activity_main.xml`.
    pub fn layout_path(&self, id: u32) -> Option<String> {
        self.string(id)
    }

    fn find_bag(&self, id: u32, depth: u32) -> Option<&Bag> {
        if depth > MAX_REF_DEPTH {
            return None;
        }
        if let Some(bags) = self.bags.get(&id) {
            if let Some(bag) = bags.first() {
                return Some(bag);
            }
        }
        let candidates = self.entries.get(&id)?;
        for rv in candidates {
            if matches!(rv.data_type, TYPE_REFERENCE | TYPE_DYNAMIC_REFERENCE) && rv.data != 0 {
                if let Some(bag) = self.find_bag(rv.data, depth + 1) {
                    return Some(bag);
                }
            }
        }
        None
    }

    /// Items of a complex/bag resource id. Arrays (entries whose type is
    /// `array`/`integer-array`/`string-array`, or any bag with parent 0) are
    /// returned in order; the item `name` is the attribute id for styleables
    /// or 0 for plain array slots.
    pub fn array(&self, id: u32) -> Option<Vec<ResValue>> {
        let bag = self.find_bag(id, 0)?;
        Some(bag.items.clone())
    }

    /// Array items resolved to typed values (references followed).
    pub fn array_values(&self, id: u32) -> Option<Vec<Value>> {
        let items = self.array(id)?;
        let mut out = Vec::with_capacity(items.len());
        for item in items {
            match self.classify_raw(item.data_type, item.data, 0) {
                RawOutcome::Value(v) => out.push(v),
                RawOutcome::Dangling(t) => out.push(Value::Ref(t)),
                RawOutcome::Skip => out.push(Value::Other),
            }
        }
        Some(out)
    }

    /// True when `id` names a `style`-typed resource (style or theme).
    pub fn is_style(&self, id: u32) -> bool {
        self.type_name(id).as_deref() == Some("style") && self.find_bag(id, 0).is_some()
    }

    /// Raw item for `attr_id` in the style `style_id`, following the style's
    /// `parent` chain (child items win over parent ones). The value's
    /// reference/attribute indirections are NOT resolved; see
    /// [`Resources::resolve_theme_attr`] for that.
    pub fn style_attr(&self, style_id: u32, attr_id: u32) -> Option<ResValue> {
        let mut cur = style_id;
        let mut seen: Vec<u32> = Vec::new();
        for _ in 0..=MAX_REF_DEPTH {
            if seen.contains(&cur) {
                break;
            }
            seen.push(cur);
            let bag = self.find_bag(cur, 0)?;
            if let Some(item) = bag.items.iter().find(|it| it.name == attr_id) {
                return Some(*item);
            }
            if bag.parent == 0 || bag.parent == cur {
                break;
            }
            cur = bag.parent;
        }
        None
    }

    /// Effective attributes of the style `style_id` (parent chain included,
    /// child items overriding parent ones), in first-defined order. Reference
    /// values are resolved to the referenced resource's typed value;
    /// `?attr/...` indirections are resolved against the same style chain when
    /// possible and otherwise returned as a `TYPE_ATTRIBUTE` item. Each
    /// returned item's `name` is the attribute id.
    pub fn style_entries(&self, style_id: u32) -> Option<Vec<ResValue>> {
        let mut out: Vec<ResValue> = Vec::new();
        let mut claimed: Vec<u32> = Vec::new();
        let mut seen: Vec<u32> = Vec::new();
        let mut cur = style_id;
        let mut found = false;
        for _ in 0..=MAX_REF_DEPTH {
            if seen.contains(&cur) {
                break;
            }
            seen.push(cur);
            let bag = match self.find_bag(cur, 0) {
                Some(b) => b,
                None => break,
            };
            found = true;
            for item in &bag.items {
                if claimed.contains(&item.name) {
                    continue;
                }
                claimed.push(item.name);
                if let Some(v) = self.finalize_style_item(*item, style_id, 0) {
                    out.push(v);
                }
            }
            if bag.parent == 0 || bag.parent == cur {
                break;
            }
            cur = bag.parent;
        }
        if found {
            Some(out)
        } else {
            None
        }
    }

    /// Resolve `attr_id` from the theme style `style_id`: walk the style's
    /// parent chain, then follow `TYPE_REFERENCE` chains (to simple entries)
    /// and `?attr/...` (`TYPE_ATTRIBUTE`) indirections within the same style
    /// chain. Returns the final typed value with `name = attr_id`, or `None`
    /// when the attribute is not defined by the style.
    pub fn resolve_theme_attr(&self, style_id: u32, attr_id: u32) -> Option<ResValue> {
        let item = self.style_attr(style_id, attr_id)?;
        self.finalize_style_item(item, style_id, 0)
    }

    fn resolve_style_attr(
        &self,
        style_id: u32,
        attr_id: u32,
        depth: u32,
    ) -> Option<ResValue> {
        if depth > MAX_REF_DEPTH {
            return None;
        }
        let item = self.style_attr(style_id, attr_id)?;
        self.finalize_style_item(item, style_id, depth)
    }

    fn finalize_style_item(
        &self,
        item: ResValue,
        style_id: u32,
        depth: u32,
    ) -> Option<ResValue> {
        if depth > MAX_REF_DEPTH {
            return None;
        }
        match item.data_type {
            TYPE_REFERENCE | TYPE_DYNAMIC_REFERENCE if item.data != 0 => {
                match self.raw_depth(item.data, 0) {
                    Some((dt, data)) if matches!(dt, TYPE_ATTRIBUTE | TYPE_DYNAMIC_ATTRIBUTE) => {
                        match self.resolve_style_attr(style_id, data, depth + 1) {
                            Some(v) => Some(ResValue {
                                name: item.name,
                                data_type: v.data_type,
                                data: v.data,
                            }),
                            None => Some(item),
                        }
                    }
                    Some((dt, data))
                        if !matches!(dt, TYPE_REFERENCE | TYPE_DYNAMIC_REFERENCE) =>
                    {
                        Some(ResValue {
                            name: item.name,
                            data_type: dt,
                            data,
                        })
                    }
                    _ => Some(item),
                }
            }
            TYPE_ATTRIBUTE | TYPE_DYNAMIC_ATTRIBUTE if item.data != 0 => {
                match self.resolve_style_attr(style_id, item.data, depth + 1) {
                    Some(v) => Some(ResValue {
                        name: item.name,
                        data_type: v.data_type,
                        data: v.data,
                    }),
                    None => Some(item),
                }
            }
            TYPE_NULL => None,
            _ => Some(item),
        }
    }

    /// Encoded style entries transported through the stub `Resources.Theme`
    /// bridge: one string per attribute, `attrId:dataType:data:stringValue`.
    fn style_payload(&self, id: u32) -> Option<Vec<String>> {
        let entries = self.style_entries(id)?;
        let mut out = Vec::with_capacity(entries.len());
        for e in entries {
            let text = if e.data_type == TYPE_STRING {
                self.strings.get(e.data as usize).cloned().unwrap_or_default()
            } else {
                String::new()
            };
            out.push(format!("{}:{}:{}:{}", e.name, e.data_type, e.data, text));
        }
        Some(out)
    }

    /// String array contents (`TYPE_ARRAY` bag of strings).
    ///
    /// For `style`-typed bags the items are returned in the encoded form used
    /// by the stub `Resources.Theme` bridge (`attrId:dataType:data:text`), see
    /// [`Resources::style_entries`]; the native `getStringArray`/`getIntArray`
    /// paths are the only way the Java stubs can reach the resource table.
    pub fn string_array(&self, id: u32) -> Option<Vec<String>> {
        if self.is_style(id) {
            return self.style_payload(id);
        }
        let vals = self.array_values(id)?;
        let mut out = Vec::with_capacity(vals.len());
        for v in vals {
            match v {
                Value::String(s) => out.push(s),
                _ => return None,
            }
        }
        Some(out)
    }

    /// Integer array contents (`TYPE_ARRAY` bag of ints).
    pub fn int_array(&self, id: u32) -> Option<Vec<i32>> {
        let vals = self.array_values(id)?;
        let mut out = Vec::with_capacity(vals.len());
        for v in vals {
            match v {
                Value::Int(i) => out.push(i),
                _ => return None,
            }
        }
        Some(out)
    }
}

enum RawOutcome {
    Value(Value),
    Dangling(u32),
    Skip,
}
