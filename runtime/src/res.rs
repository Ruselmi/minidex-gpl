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

/// Device configuration used to choose between qualified resource variants
/// (`layout-land`, `values-sw600dp`, `values-night`, `drawable-xxhdpi`, ...).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeviceConfig {
    /// `Configuration.ORIENTATION_*`: 0 unspecified, 1 portrait, 2 landscape.
    pub orientation: u8,
    /// Screen density in dpi (160 = mdpi, 320 = xhdpi, 480 = xxhdpi); 0 = default.
    pub density_dpi: u16,
    /// `Configuration.smallestScreenWidthDp`; 0 = unspecified.
    pub smallest_screen_width_dp: u16,
    pub screen_width_dp: u16,
    pub screen_height_dp: u16,
    /// `Configuration.uiMode & UI_MODE_NIGHT_MASK`; `Some(true)` = night.
    pub night: Option<bool>,
}

impl DeviceConfig {
    /// True when no qualifier is requested: matches the legacy "prefer the
    /// default configuration, otherwise the first stored value" behaviour.
    pub fn is_default(&self) -> bool {
        self.orientation == 0
            && self.density_dpi == 0
            && self.smallest_screen_width_dp == 0
            && self.screen_width_dp == 0
            && self.screen_height_dp == 0
            && !matches!(self.night, Some(true))
    }

    /// Build a configuration from the fields of an `android.content.res.Configuration`.
    pub fn from_configuration(
        orientation: i32,
        density_dpi: i32,
        smallest_screen_width_dp: i32,
        screen_width_dp: i32,
        screen_height_dp: i32,
        ui_mode: i32,
    ) -> Self {
        let night = match ui_mode & 0x30 {
            0x20 => Some(true),
            0x10 => Some(false),
            _ => None,
        };
        DeviceConfig {
            orientation: orientation.clamp(0, 255) as u8,
            density_dpi: density_dpi.clamp(0, 65535) as u16,
            smallest_screen_width_dp: smallest_screen_width_dp.clamp(0, 65535) as u16,
            screen_width_dp: screen_width_dp.clamp(0, 65535) as u16,
            screen_height_dp: screen_height_dp.clamp(0, 65535) as u16,
            night,
        }
    }

    /// Pixel density factor for this configuration (mdpi = 1.0).
    pub fn density_scale(&self) -> f32 {
        if self.density_dpi == 0 {
            1.0
        } else {
            self.density_dpi as f32 / 160.0
        }
    }
}

/// Parsed `ResTable_config` qualifiers of one resource candidate.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct ResConfig {
    mcc: u16,
    mnc: u16,
    language: [u8; 2],
    country: [u8; 2],
    orientation: u8,
    touchscreen: u8,
    density: u16,
    keyboard: u8,
    navigation: u8,
    screen_width: u16,
    screen_height: u16,
    sdk_version: u16,
    screen_layout: u8,
    ui_mode: u8,
    smallest_width_dp: u16,
    screen_width_dp: u16,
    screen_height_dp: u16,
    screen_layout2: u8,
    color_mode: u8,
    is_default: bool,
}

impl ResConfig {
    fn parse(b: &[u8]) -> Self {
        let size = rd_u32(b, 0).unwrap_or(0) as usize;
        let end = size.min(b.len());
        let mut c = ResConfig::default();
        if end <= 4 {
            c.is_default = true;
            return c;
        }
        let h = |off: usize| rd_u16(b, off).unwrap_or(0);
        let byte = |off: usize| b.get(off).copied().unwrap_or(0);
        c.mcc = h(4);
        c.mnc = h(6);
        c.language = [byte(8), byte(9)];
        c.country = [byte(10), byte(11)];
        c.orientation = byte(12);
        c.touchscreen = byte(13);
        c.density = h(14);
        c.keyboard = byte(16);
        c.navigation = byte(17);
        c.screen_width = h(20);
        c.screen_height = h(22);
        c.sdk_version = h(24);
        c.screen_layout = byte(28);
        c.ui_mode = byte(29);
        c.smallest_width_dp = h(30);
        c.screen_width_dp = h(32);
        c.screen_height_dp = h(34);
        c.screen_layout2 = byte(48);
        c.color_mode = byte(49);
        c.is_default = b[4..end].iter().all(|&x| x == 0);
        c
    }

    fn has_unknown_qualifiers(&self) -> bool {
        self.mcc != 0
            || self.mnc != 0
            || self.language != [0, 0]
            || self.country != [0, 0]
            || self.touchscreen != 0
            || self.keyboard != 0
            || self.navigation != 0
            || self.screen_width != 0
            || self.screen_height != 0
            || self.sdk_version != 0
            || self.screen_layout != 0
            || (self.ui_mode & !0x30) != 0
            || self.screen_layout2 != 0
            || self.color_mode != 0
    }

    fn eligible(&self, q: &DeviceConfig) -> bool {
        if self.has_unknown_qualifiers() {
            return false;
        }
        if self.orientation != 0 && self.orientation != q.orientation {
            return false;
        }
        let night = self.ui_mode & 0x30;
        if night != 0 {
            let want = if matches!(q.night, Some(true)) { 0x20 } else { 0x10 };
            if night != want {
                return false;
            }
        }
        let qsw = if q.smallest_screen_width_dp == 0 {
            320
        } else {
            q.smallest_screen_width_dp
        };
        if self.smallest_width_dp != 0 && self.smallest_width_dp > qsw {
            return false;
        }
        if self.screen_width_dp != 0 {
            let qw = if q.screen_width_dp == 0 {
                320
            } else {
                q.screen_width_dp
            };
            if self.screen_width_dp > qw {
                return false;
            }
        }
        if self.screen_height_dp != 0 {
            let qh = if q.screen_height_dp == 0 {
                480
            } else {
                q.screen_height_dp
            };
            if self.screen_height_dp > qh {
                return false;
            }
        }
        true
    }

    fn preference(&self, q: &DeviceConfig) -> (u8, u16, u8, i32) {
        let count = (self.orientation != 0) as u8
            + (self.ui_mode & 0x30 != 0) as u8
            + (self.smallest_width_dp != 0) as u8
            + (self.density != 0) as u8
            + (self.screen_width_dp != 0) as u8
            + (self.screen_height_dp != 0) as u8;
        let qd = if q.density_dpi == 0 {
            160i32
        } else {
            q.density_dpi as i32
        };
        let d = self.density as i32;
        let density = if d == 0 {
            0
        } else if d == qd {
            1000
        } else if d > qd {
            500 - ((d - qd) / 16).min(400)
        } else {
            200 - ((qd - d) / 16).min(150)
        };
        (count, self.smallest_width_dp, self.orientation, density)
    }
}

#[derive(Clone, Copy, Debug)]
struct Entry {
    cfg: ResConfig,
    rv: RawValue,
}

#[derive(Clone, Debug)]
struct BagEntry {
    cfg: ResConfig,
    bag: Bag,
}

fn pick_candidate(cfgs: impl Iterator<Item = (usize, ResConfig)>, q: &DeviceConfig) -> Option<usize> {
    if q.is_default() {
        return cfgs.into_iter().next().map(|(i, _)| i);
    }
    let mut best: Option<(usize, (u8, u16, u8, i32))> = None;
    let mut first: Option<usize> = None;
    for (i, cfg) in cfgs {
        if first.is_none() {
            first = Some(i);
        }
        if !cfg.eligible(q) {
            continue;
        }
        let pref = cfg.preference(q);
        if best.map_or(true, |(_, b)| pref > b) {
            best = Some((i, pref));
        }
    }
    best.map(|(i, _)| i).or(first)
}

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
    entries: HashMap<u32, Vec<Entry>>,
    bags: HashMap<u32, Vec<BagEntry>>,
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

fn record_entry(
    out: &mut HashMap<u32, Vec<Entry>>,
    id: u32,
    data_type: u8,
    data: u32,
    cfg: ResConfig,
) {
    let entry = Entry {
        cfg,
        rv: RawValue { data_type, data },
    };
    let vec = out.entry(id).or_default();
    if cfg.is_default {
        vec.insert(0, entry);
    } else {
        vec.push(entry);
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
    let cfg = ResConfig::parse(&b[20..header_size]);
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
            if cfg.is_default {
                vec.insert(0, BagEntry { cfg, bag });
            } else {
                vec.push(BagEntry { cfg, bag });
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
        record_entry(&mut res.entries, id, data_type, data, cfg);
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

    fn pick_entry(&self, list: &[Entry], cfg: &DeviceConfig) -> Option<usize> {
        pick_candidate(list.iter().enumerate().map(|(i, e)| (i, e.cfg)), cfg)
    }

    fn pick_bag(&self, list: &[BagEntry], cfg: &DeviceConfig) -> Option<usize> {
        pick_candidate(list.iter().enumerate().map(|(i, e)| (i, e.cfg)), cfg)
    }

    fn resolve(&self, id: u32, depth: u32, cfg: &DeviceConfig) -> Option<Value> {
        if depth > MAX_REF_DEPTH {
            return None;
        }
        let candidates = self.entries.get(&id)?;
        let primary = self.pick_entry(candidates, cfg).unwrap_or(0);
        let mut dangling_ref = None;
        let mut order: Vec<usize> = Vec::with_capacity(candidates.len());
        order.push(primary);
        for i in 0..candidates.len() {
            if i != primary {
                order.push(i);
            }
        }
        for i in order {
            let rv = &candidates[i].rv;
            match self.classify_raw(rv.data_type, rv.data, depth, cfg) {
                RawOutcome::Value(v) => return Some(v),
                RawOutcome::Dangling(t) => dangling_ref = Some(t),
                RawOutcome::Skip => continue,
            }
        }
        dangling_ref.map(Value::Ref)
    }

    fn classify_raw(&self, data_type: u8, data: u32, depth: u32, cfg: &DeviceConfig) -> RawOutcome {
        match data_type {
            TYPE_REFERENCE | TYPE_DYNAMIC_REFERENCE => {
                if data == 0 {
                    return RawOutcome::Skip;
                }
                match self.resolve(data, depth + 1, cfg) {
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
        self.raw_depth(id, 0, &DeviceConfig::default())
    }

    /// Configuration-aware variant of [`Resources::raw`].
    pub fn raw_for(&self, id: u32, cfg: &DeviceConfig) -> Option<(u8, u32)> {
        self.raw_depth(id, 0, cfg)
    }

    fn raw_depth(&self, id: u32, depth: u32, cfg: &DeviceConfig) -> Option<(u8, u32)> {
        if depth > MAX_REF_DEPTH {
            return None;
        }
        let list = self.entries.get(&id)?;
        let idx = self.pick_entry(list, cfg)?;
        let rv = &list[idx].rv;
        match rv.data_type {
            TYPE_REFERENCE | TYPE_DYNAMIC_REFERENCE if rv.data != 0 => {
                self.raw_depth(rv.data, depth + 1, cfg)
                    .or(Some((rv.data_type, rv.data)))
            }
            _ => Some((rv.data_type, rv.data)),
        }
    }

    /// Raw `data` of a `TYPE_DIMENSION` value (complex fixed-point float).
    pub fn dimension_raw(&self, id: u32) -> Option<u32> {
        self.dimension_raw_for(id, &DeviceConfig::default())
    }

    /// Configuration-aware variant of [`Resources::dimension_raw`].
    pub fn dimension_raw_for(&self, id: u32, cfg: &DeviceConfig) -> Option<u32> {
        let (dt, data) = self.raw_for(id, cfg)?;
        if dt == TYPE_DIMENSION {
            Some(data)
        } else {
            None
        }
    }

    /// Raw `data` of a `TYPE_FLOAT` value.
    pub fn float_raw(&self, id: u32) -> Option<u32> {
        self.float_raw_for(id, &DeviceConfig::default())
    }

    /// Configuration-aware variant of [`Resources::float_raw`].
    pub fn float_raw_for(&self, id: u32, cfg: &DeviceConfig) -> Option<u32> {
        let (dt, data) = self.raw_for(id, cfg)?;
        if dt == TYPE_FLOAT {
            Some(data)
        } else {
            None
        }
    }

    /// Resolve a resource id (following reference chains) to a typed value.
    pub fn value(&self, id: u32) -> Option<Value> {
        self.resolve(id, 0, &DeviceConfig::default())
    }

    /// Configuration-aware variant of [`Resources::value`].
    pub fn value_for(&self, id: u32, cfg: &DeviceConfig) -> Option<Value> {
        self.resolve(id, 0, cfg)
    }

    pub fn string(&self, id: u32) -> Option<String> {
        self.string_for(id, &DeviceConfig::default())
    }

    pub fn string_for(&self, id: u32, cfg: &DeviceConfig) -> Option<String> {
        match self.resolve(id, 0, cfg) {
            Some(Value::String(s)) => Some(s),
            _ => None,
        }
    }

    pub fn int(&self, id: u32) -> Option<i32> {
        self.int_for(id, &DeviceConfig::default())
    }

    pub fn int_for(&self, id: u32, cfg: &DeviceConfig) -> Option<i32> {
        match self.resolve(id, 0, cfg) {
            Some(Value::Int(i)) => Some(i),
            _ => None,
        }
    }

    pub fn bool(&self, id: u32) -> Option<bool> {
        self.bool_for(id, &DeviceConfig::default())
    }

    pub fn bool_for(&self, id: u32, cfg: &DeviceConfig) -> Option<bool> {
        match self.resolve(id, 0, cfg) {
            Some(Value::Bool(b)) => Some(b),
            _ => None,
        }
    }

    /// Layout path for a layout resource id, e.g. `res/layout/activity_main.xml`.
    pub fn layout_path(&self, id: u32) -> Option<String> {
        self.layout_path_for(id, &DeviceConfig::default())
    }

    /// Configuration-aware variant of [`Resources::layout_path`]; layout
    /// aliases (a layout entry that is a reference to another layout id) are
    /// followed automatically.
    pub fn layout_path_for(&self, id: u32, cfg: &DeviceConfig) -> Option<String> {
        self.string_for(id, cfg)
    }

    /// String pool entry by raw index (for values extracted as `TYPE_STRING`).
    pub fn string_at(&self, index: u32) -> String {
        self.strings.get(index as usize).cloned().unwrap_or_default()
    }

    /// Find a resource id by type and entry name (e.g. `("style", "Theme.App")`).
    pub fn find(&self, type_name: &str, name: &str) -> Option<u32> {
        let mut hits: Vec<u32> = self
            .names
            .iter()
            .filter(|(id, n)| {
                n.as_str() == name
                    && self.type_names.get(id).map(String::as_str) == Some(type_name)
            })
            .map(|(id, _)| *id)
            .collect();
        hits.sort_unstable();
        hits.first().copied()
    }

    /// Resolve a `color` resource to an ARGB int. Handles plain color/int
    /// values as well as `ColorStateList` bags (the default state item,
    /// `name == 0`, wins; otherwise the first int item is used).
    pub fn color(&self, id: u32) -> Option<i32> {
        self.color_for(id, &DeviceConfig::default())
    }

    /// Configuration-aware variant of [`Resources::color`].
    pub fn color_for(&self, id: u32, cfg: &DeviceConfig) -> Option<i32> {
        if let Some(Value::Int(i)) = self.resolve(id, 0, cfg) {
            return Some(i);
        }
        let bag = self.find_bag(id, 0, cfg)?;
        let mut fallback = None;
        for item in &bag.items {
            if let RawOutcome::Value(Value::Int(i)) =
                self.classify_raw(item.data_type, item.data, 0, cfg)
            {
                if item.name == 0 {
                    return Some(i);
                }
                if fallback.is_none() {
                    fallback = Some(i);
                }
            }
        }
        fallback
    }

    fn find_bag(&self, id: u32, depth: u32, cfg: &DeviceConfig) -> Option<&Bag> {
        if depth > MAX_REF_DEPTH {
            return None;
        }
        if let Some(bags) = self.bags.get(&id) {
            if let Some(idx) = self.pick_bag(bags, cfg) {
                return Some(&bags[idx].bag);
            }
        }
        let candidates = self.entries.get(&id)?;
        let primary = self.pick_entry(candidates, cfg).unwrap_or(0);
        let mut order: Vec<usize> = Vec::with_capacity(candidates.len());
        order.push(primary);
        for i in 0..candidates.len() {
            if i != primary {
                order.push(i);
            }
        }
        for i in order {
            let rv = &candidates[i].rv;
            if matches!(rv.data_type, TYPE_REFERENCE | TYPE_DYNAMIC_REFERENCE) && rv.data != 0 {
                if let Some(bag) = self.find_bag(rv.data, depth + 1, cfg) {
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
        self.array_for(id, &DeviceConfig::default())
    }

    /// Configuration-aware variant of [`Resources::array`].
    pub fn array_for(&self, id: u32, cfg: &DeviceConfig) -> Option<Vec<ResValue>> {
        let bag = self.find_bag(id, 0, cfg)?;
        Some(bag.items.clone())
    }

    /// Array items resolved to typed values (references followed).
    pub fn array_values(&self, id: u32) -> Option<Vec<Value>> {
        self.array_values_for(id, &DeviceConfig::default())
    }

    /// Configuration-aware variant of [`Resources::array_values`].
    pub fn array_values_for(&self, id: u32, cfg: &DeviceConfig) -> Option<Vec<Value>> {
        let items = self.array_for(id, cfg)?;
        let mut out = Vec::with_capacity(items.len());
        for item in items {
            match self.classify_raw(item.data_type, item.data, 0, cfg) {
                RawOutcome::Value(v) => out.push(v),
                RawOutcome::Dangling(t) => out.push(Value::Ref(t)),
                RawOutcome::Skip => out.push(Value::Other),
            }
        }
        Some(out)
    }

    /// Select the plural form for `quantity` from a plurals bag.
    ///
    /// English-style CLDR rules are used: `one` for 1, `zero` for 0 when
    /// present, otherwise `other`; missing categories fall back to `other`
    /// and then to the first string item.
    pub fn plural(&self, id: u32, quantity: u32) -> Option<String> {
        self.plural_for(id, quantity, &DeviceConfig::default())
    }

    /// Configuration-aware variant of [`Resources::plural`].
    pub fn plural_for(&self, id: u32, quantity: u32, cfg: &DeviceConfig) -> Option<String> {
        const PLURAL_OTHER: u32 = 0x0100_0004;
        const PLURAL_ZERO: u32 = 0x0100_0005;
        const PLURAL_ONE: u32 = 0x0100_0006;
        let bag = self.find_bag(id, 0, cfg)?;
        let preferred: [u32; 2] = if quantity == 1 {
            [PLURAL_ONE, PLURAL_OTHER]
        } else if quantity == 0 {
            [PLURAL_ZERO, PLURAL_OTHER]
        } else {
            [PLURAL_OTHER, PLURAL_ONE]
        };
        for want in preferred {
            if let Some(item) = bag.items.iter().find(|it| it.name == want) {
                if let RawOutcome::Value(Value::String(s)) =
                    self.classify_raw(item.data_type, item.data, 0, cfg)
                {
                    return Some(s);
                }
            }
        }
        for item in &bag.items {
            if let RawOutcome::Value(Value::String(s)) =
                self.classify_raw(item.data_type, item.data, 0, cfg)
            {
                return Some(s);
            }
        }
        None
    }

    /// True when `id` names a `style`-typed resource (style or theme).
    pub fn is_style(&self, id: u32) -> bool {
        self.type_name(id).as_deref() == Some("style")
            && self.find_bag(id, 0, &DeviceConfig::default()).is_some()
    }

    /// Raw item for `attr_id` in the style `style_id`, following the style's
    /// `parent` chain (child items win over parent ones). The value's
    /// reference/attribute indirections are NOT resolved; see
    /// [`Resources::resolve_theme_attr`] for that.
    pub fn style_attr(&self, style_id: u32, attr_id: u32) -> Option<ResValue> {
        self.style_attr_for(style_id, attr_id, &DeviceConfig::default())
    }

    /// Configuration-aware variant of [`Resources::style_attr`].
    pub fn style_attr_for(
        &self,
        style_id: u32,
        attr_id: u32,
        cfg: &DeviceConfig,
    ) -> Option<ResValue> {
        let mut cur = style_id;
        let mut seen: Vec<u32> = Vec::new();
        for _ in 0..=MAX_REF_DEPTH {
            if seen.contains(&cur) {
                break;
            }
            seen.push(cur);
            let bag = self.find_bag(cur, 0, cfg)?;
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
        self.style_entries_for(style_id, &DeviceConfig::default())
    }

    /// Configuration-aware variant of [`Resources::style_entries`].
    pub fn style_entries_for(&self, style_id: u32, cfg: &DeviceConfig) -> Option<Vec<ResValue>> {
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
            let bag = match self.find_bag(cur, 0, cfg) {
                Some(b) => b,
                None => break,
            };
            found = true;
            for item in &bag.items {
                if claimed.contains(&item.name) {
                    continue;
                }
                claimed.push(item.name);
                if let Some(v) = self.finalize_style_item(*item, style_id, 0, cfg) {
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
        self.resolve_theme_attr_for(style_id, attr_id, &DeviceConfig::default())
    }

    /// Configuration-aware variant of [`Resources::resolve_theme_attr`].
    pub fn resolve_theme_attr_for(
        &self,
        style_id: u32,
        attr_id: u32,
        cfg: &DeviceConfig,
    ) -> Option<ResValue> {
        let item = self.style_attr_for(style_id, attr_id, cfg)?;
        self.finalize_style_item(item, style_id, 0, cfg)
    }

    fn resolve_style_attr(
        &self,
        style_id: u32,
        attr_id: u32,
        depth: u32,
        cfg: &DeviceConfig,
    ) -> Option<ResValue> {
        if depth > MAX_REF_DEPTH {
            return None;
        }
        let item = self.style_attr_for(style_id, attr_id, cfg)?;
        self.finalize_style_item(item, style_id, depth, cfg)
    }

    fn finalize_style_item(
        &self,
        item: ResValue,
        style_id: u32,
        depth: u32,
        cfg: &DeviceConfig,
    ) -> Option<ResValue> {
        if depth > MAX_REF_DEPTH {
            return None;
        }
        match item.data_type {
            TYPE_REFERENCE | TYPE_DYNAMIC_REFERENCE if item.data != 0 => {
                match self.raw_depth(item.data, 0, cfg) {
                    Some((dt, data)) if matches!(dt, TYPE_ATTRIBUTE | TYPE_DYNAMIC_ATTRIBUTE) => {
                        match self.resolve_style_attr(style_id, data, depth + 1, cfg) {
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
                match self.resolve_style_attr(style_id, item.data, depth + 1, cfg) {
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
    fn style_payload(&self, id: u32, cfg: &DeviceConfig) -> Option<Vec<String>> {
        let entries = self.style_entries_for(id, cfg)?;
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
        self.string_array_for(id, &DeviceConfig::default())
    }

    /// Configuration-aware variant of [`Resources::string_array`].
    pub fn string_array_for(&self, id: u32, cfg: &DeviceConfig) -> Option<Vec<String>> {
        if self.is_style(id) {
            return self.style_payload(id, cfg);
        }
        let vals = self.array_values_for(id, cfg)?;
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
        self.int_array_for(id, &DeviceConfig::default())
    }

    /// Configuration-aware variant of [`Resources::int_array`].
    pub fn int_array_for(&self, id: u32, cfg: &DeviceConfig) -> Option<Vec<i32>> {
        let vals = self.array_values_for(id, cfg)?;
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

/// Decode an Android `TYPE_DIMENSION` complex fixed-point value to its unit
/// value (density-independent number, e.g. `16dp` -> `16.0`).
pub fn complex_to_float(complex: u32) -> f32 {
    let radix = (complex >> 4) & 3;
    let mult = match radix {
        0 => 1.0 / 256.0,
        1 => 1.0 / 32768.0,
        2 => 1.0 / 8_388_608.0,
        _ => 1.0 / 2_147_483_648.0,
    };
    ((complex & 0xffff_ff00) as i32) as f32 * mult
}

/// Unit nibble of a `TYPE_DIMENSION` value: 0 px, 1 dp, 2 sp, 3 pt, 4 in, 5 mm.
pub fn dimension_unit(complex: u32) -> u8 {
    (complex & 0xf) as u8
}

/// Convert a `TYPE_DIMENSION` value to pixels using the display metrics
/// (`density` for dp, `scaled_density` for sp, `xdpi` for absolute units).
pub fn dimension_to_px(complex: u32, density: f32, scaled_density: f32, xdpi: f32) -> f32 {
    let v = complex_to_float(complex);
    match dimension_unit(complex) {
        1 => v * density,
        2 => v * scaled_density,
        3 => v * xdpi * (1.0 / 72.0),
        4 => v * xdpi,
        5 => v * xdpi * (1.0 / 25.4),
        _ => v,
    }
}

/// Same as [`dimension_to_px`] rounded half away from zero with the
/// `getDimensionPixelSize` non-zero clamp.
pub fn dimension_px_round(complex: u32, density: f32, scaled_density: f32, xdpi: f32) -> i32 {
    let v = dimension_to_px(complex, density, scaled_density, xdpi);
    let r = if v >= 0.0 {
        (v + 0.5) as i32
    } else {
        (v - 0.5) as i32
    };
    if r != 0 || v == 0.0 {
        r
    } else if v > 0.0 {
        1
    } else {
        -1
    }
}

/// Textual form of a `TYPE_DIMENSION` value (`16dp`, `14sp`, ...). Used when
/// converting compiled XML dimension attributes into `AttrValue` strings.
pub fn dimension_string(complex: u32) -> String {
    let v = complex_to_float(complex);
    let unit = match dimension_unit(complex) {
        0 => "px",
        1 => "dp",
        2 => "sp",
        3 => "pt",
        4 => "in",
        5 => "mm",
        _ => "px",
    };
    let number = if (v - v.round()).abs() < 1e-4 {
        format!("{}", v.round() as i64)
    } else {
        format!("{v}")
    };
    format!("{number}{unit}")
}

/// Textual form of a `TYPE_FLOAT` bit pattern (`1.5`).
pub fn float_string(bits: u32) -> String {
    let f = f32::from_bits(bits);
    if f.fract() == 0.0 {
        format!("{}", f as i64)
    } else {
        format!("{f}")
    }
}
