//! Themes and attribute resolution for Windows (`AssetManager` `obtainStyledAttributes`).
//!
//! Pure-Rust port of `crates/droiduin/src/natives/resources/style.rs` mirroring AOSP
//! `libs/androidfw` at android-15.0.0_r36 (`AssetManager2::GetResource`,
//! `ResolveReference`, `Theme::ApplyStyle`, `Theme::GetAttribute`, `ApplyStyle`,
//! `RetrieveAttributes`). Output rows match `TypedArray`'s 7-int layout.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use apk::{ResolvedBag, ResolvedBagEntry, ResourceTable, Value, XmlParser};

/// Ints per attribute in `TypedArray.mData`.
pub(crate) const STYLE_NUM_ENTRIES: usize = 7;
const STYLE_TYPE: usize = 0;
const STYLE_DATA: usize = 1;
const STYLE_ASSET_COOKIE: usize = 2;
const STYLE_RESOURCE_ID: usize = 3;
const STYLE_CHANGING_CONFIGURATIONS: usize = 4;
const STYLE_DENSITY: usize = 5;
const STYLE_SOURCE_RESOURCE_ID: usize = 6;

const MAX_ITERATIONS: u32 = 20;

/// Thin wrapper around `apk::ResourceTable` with per-configuration bag caching.
pub(crate) struct WinTables<'a> {
    table: ResourceTable<'a>,
    generation: u64,
    bags: RefCell<HashMap<u32, Option<Arc<ResolvedBag>>>>,
}

impl<'a> WinTables<'a> {
    pub fn new(table: ResourceTable<'a>, generation: u64) -> Self {
        Self {
            table,
            generation,
            bags: RefCell::new(HashMap::new()),
        }
    }

    pub fn table(&self) -> &ResourceTable<'a> {
        &self.table
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn value_override(&self, _resid: u32) -> Option<(u8, u32)> {
        None
    }

    pub fn bag(&self, id: u32) -> Option<Arc<ResolvedBag>> {
        let mut bags = self.bags.borrow_mut();
        if let Some(b) = bags.get(&id) {
            return b.clone();
        }
        let bag = self.table.resolved_bag(id).ok().flatten().map(Arc::new);
        bags.insert(id, bag.clone());
        bag
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Selected {
    pub ty: u8,
    pub data: u32,
    pub cookie: i32,
    pub flags: u32,
    pub resid: u32,
    pub density: u16,
}

impl Selected {
    pub const NULL: Selected = Selected {
        ty: Value::TYPE_NULL,
        data: Value::DATA_NULL_UNDEFINED,
        cookie: -1,
        flags: 0,
        resid: 0,
        density: 0,
    };

    fn from_bag(bag: &ResolvedBag, e: &ResolvedBagEntry) -> Selected {
        Selected {
            ty: e.value.data_type,
            data: e.value.data,
            cookie: e.table as i32,
            flags: bag.type_spec_flags,
            ..Selected::NULL
        }
    }

    fn is_null(&self) -> bool {
        self.ty == Value::TYPE_NULL
    }

    fn is_empty(&self) -> bool {
        self.ty == Value::TYPE_NULL && self.data == Value::DATA_NULL_EMPTY
    }

    pub fn java_cookie(&self) -> i32 {
        if self.cookie >= 0 {
            self.cookie + 1
        } else {
            -1
        }
    }

    fn write(&self, out: &mut [i32], source_resid: u32) {
        out[STYLE_TYPE] = self.ty as i32;
        out[STYLE_DATA] = self.data as i32;
        out[STYLE_ASSET_COOKIE] = self.java_cookie();
        out[STYLE_RESOURCE_ID] = self.resid as i32;
        out[STYLE_CHANGING_CONFIGURATIONS] = self.flags as i32;
        out[STYLE_DENSITY] = self.density as i32;
        out[STYLE_SOURCE_RESOURCE_ID] = source_resid as i32;
    }

    pub fn write_value6(&self, out: &mut [i32; 6]) {
        out[0] = self.ty as i32;
        out[1] = self.data as i32;
        out[2] = self.java_cookie();
        out[3] = self.resid as i32;
        out[4] = self.flags as i32;
        out[5] = self.density as i32;
    }
}

fn is_undefined(ty: u8, data: u32) -> bool {
    ty == Value::TYPE_NULL && data != Value::DATA_NULL_EMPTY
}

pub(crate) fn get_resource(tables: &WinTables<'_>, resid: u32, may_be_bag: bool) -> Option<Selected> {
    get_resource_for_density(tables, resid, may_be_bag, 0)
}

pub(crate) fn get_resource_for_density(
    tables: &WinTables<'_>,
    resid: u32,
    may_be_bag: bool,
    density: u16,
) -> Option<Selected> {
    let t = tables.table();
    if let Some((ty, data)) = tables.value_override(resid) {
        return Some(Selected {
            ty,
            data,
            cookie: 0,
            flags: t.spec_flags(resid).unwrap_or(0),
            resid,
            density: 0,
        });
    }
    let entry = t.entry_for_density(resid, density).ok()??;
    let (ty, data) = match entry.value() {
        Some(v) => (v.data_type, v.data),
        None if may_be_bag => (Value::TYPE_REFERENCE, resid),
        None => return None,
    };
    Some(Selected {
        ty,
        data,
        cookie: entry.table_index() as i32,
        flags: t.spec_flags(resid).unwrap_or(0),
        resid,
        density: entry.config().density,
    })
}

pub(crate) fn resolve_reference(tables: &WinTables<'_>, v: &mut Selected) {
    if v.ty != Value::TYPE_REFERENCE || v.data == 0 {
        return;
    }
    let original_flags = v.flags;
    let mut combined_flags = 0;
    let mut resid = v.data;
    for i in 0.. {
        let Some(r) = get_resource(tables, resid, true) else {
            v.resid = resid;
            return;
        };
        *v = r;
        v.flags |= combined_flags;
        if r.ty != Value::TYPE_REFERENCE
            || r.data == Value::DATA_NULL_UNDEFINED
            || r.data == resid
            || i == MAX_ITERATIONS
        {
            v.flags |= original_flags;
            return;
        }
        combined_flags = r.flags;
        resid = r.data;
    }
}

pub(crate) fn bag_value(tables: &WinTables<'_>, resid: u32, key: u32) -> Option<Selected> {
    let bag = tables.bag(resid)?;
    let mut v = Selected::from_bag(&bag, bag.find(key)?);
    resolve_reference(tables, &mut v);
    Some(v)
}

pub(crate) fn resource_array(tables: &WinTables<'_>, resid: u32, out: &mut Vec<i32>) -> bool {
    let Some(bag) = tables.bag(resid) else {
        return false;
    };
    out.resize(bag.entries.len() * STYLE_NUM_ENTRIES, 0);
    let (rows, _) = out.as_chunks_mut::<STYLE_NUM_ENTRIES>();
    for (e, row) in bag.entries.iter().zip(rows) {
        let mut v = Selected::from_bag(&bag, e);
        resolve_reference(tables, &mut v);
        if v.ty == Value::TYPE_REFERENCE && v.data == 0 {
            v = Selected::NULL;
        }
        v.write(row, 0);
    }
    true
}

#[derive(Debug, Clone, Copy)]
struct ThemeEntry {
    ty: u8,
    data: u32,
    cookie: i32,
    flags: u32,
}

#[derive(Debug, Clone, Copy)]
enum Cached {
    Unknown,
    Missing,
    Value(Selected),
}

#[derive(Debug, Clone)]
pub(crate) struct Theme {
    keys: Vec<u32>,
    entries: Vec<ThemeEntry>,
    resolved: Vec<Cached>,
    type_spec_flags: u32,
    applied: Vec<(u32, bool)>,
    generation: u64,
}

impl Theme {
    pub fn new(generation: u64) -> Theme {
        Theme {
            keys: Vec::new(),
            entries: Vec::new(),
            resolved: Vec::new(),
            type_spec_flags: 0,
            applied: Vec::new(),
            generation,
        }
    }

    pub fn type_spec_flags(&self) -> u32 {
        self.type_spec_flags
    }

    pub fn sync(&mut self, tables: &WinTables<'_>) {
        if self.generation == tables.generation() {
            return;
        }
        self.generation = tables.generation();
        self.keys.clear();
        self.entries.clear();
        self.type_spec_flags = 0;
        self.resolved.clear();
        for (resid, force) in std::mem::take(&mut self.applied) {
            self.apply_style(tables, resid, force);
        }
    }

    pub fn apply_style(&mut self, tables: &WinTables<'_>, resid: u32, force: bool) -> bool {
        self.sync(tables);
        let Some(bag) = tables.bag(resid) else {
            return false;
        };
        self.applied.push((resid, force));
        self.type_spec_flags |= bag.type_spec_flags;
        let cap = self.keys.len() + bag.entries.len();
        let (mut keys, mut entries) = (Vec::with_capacity(cap), Vec::with_capacity(cap));
        let mut old = 0;
        let mut wrote_undefined = false;
        for e in &bag.entries {
            let undefined = is_undefined(e.value.data_type, e.value.data);
            if !force && undefined {
                continue;
            }
            let entry = ThemeEntry {
                ty: e.value.data_type,
                data: e.value.data,
                cookie: e.table as i32,
                flags: bag.type_spec_flags,
            };
            let below = self.keys[old..].partition_point(|&k| k <= e.key);
            keys.extend_from_slice(&self.keys[old..old + below]);
            entries.extend_from_slice(&self.entries[old..old + below]);
            old += below;
            if keys.last() == Some(&e.key) {
                let last = entries.last_mut().expect("parallel to keys");
                if force || is_undefined(last.ty, last.data) {
                    *last = entry;
                    wrote_undefined |= undefined;
                }
            } else if !undefined {
                keys.push(e.key);
                entries.push(entry);
            }
        }
        keys.extend_from_slice(&self.keys[old..]);
        entries.extend_from_slice(&self.entries[old..]);
        if wrote_undefined {
            let mut kept = 0;
            for i in 0..keys.len() {
                if !is_undefined(entries[i].ty, entries[i].data) {
                    keys[kept] = keys[i];
                    entries[kept] = entries[i];
                    kept += 1;
                }
            }
            keys.truncate(kept);
            entries.truncate(kept);
        }
        keys.shrink_to_fit();
        entries.shrink_to_fit();
        self.resolved = vec![Cached::Unknown; keys.len()];
        self.keys = keys;
        self.entries = entries;
        true
    }

    pub fn set_to(&mut self, other: &Theme) {
        self.clone_from(other);
    }

    pub fn get_attribute(&self, attr: u32) -> Option<Selected> {
        let mut flags = 0;
        let mut resid = attr;
        for _ in 0..=MAX_ITERATIONS {
            let i = self.keys.binary_search(&resid).ok()?;
            let e = self.entries[i];
            if is_undefined(e.ty, e.data) {
                return None;
            }
            flags |= e.flags;
            if e.ty == Value::TYPE_ATTRIBUTE {
                resid = e.data;
                continue;
            }
            return Some(Selected {
                ty: e.ty,
                data: e.data,
                cookie: e.cookie,
                flags,
                ..Selected::NULL
            });
        }
        None
    }

    pub fn resolved_attribute(&mut self, tables: &WinTables<'_>, attr: u32) -> Option<Selected> {
        let i = self.keys.binary_search(&attr).ok()?;
        match self.resolved[i] {
            Cached::Value(v) => return Some(v),
            Cached::Missing => return None,
            Cached::Unknown => {}
        }
        let v = self.get_attribute(attr).map(|mut v| {
            resolve_reference(tables, &mut v);
            v
        });
        self.resolved[i] = v.map_or(Cached::Missing, Cached::Value);
        v
    }

    fn resolve_attribute_reference(&mut self, tables: &WinTables<'_>, v: &mut Selected) -> bool {
        if v.ty != Value::TYPE_ATTRIBUTE {
            resolve_reference(tables, v);
            return true;
        }
        match self.resolved_attribute(tables, v.data) {
            Some(mut r) => {
                r.flags |= v.flags;
                *v = r;
                true
            }
            None => false,
        }
    }

    fn style_bag(&self, tables: &WinTables<'_>, v: Selected) -> Option<Arc<ResolvedBag>> {
        (v.ty == Value::TYPE_REFERENCE)
            .then(|| tables.bag(v.data))
            .flatten()
    }
}

#[derive(Clone, Copy)]
pub(crate) struct XmlAttrs<'p, 'a> {
    pub parser: &'p XmlParser<'a>,
    pub source_resid: u32,
}

#[derive(Default)]
pub(crate) struct Scratch {
    xml_ids: Vec<(u32, usize)>,
}

impl Scratch {
    fn load_xml(&mut self, xml: Option<XmlAttrs<'_, '_>>) {
        self.xml_ids.clear();
        if let Some(x) = xml {
            let p = x.parser;
            self.xml_ids
                .extend((0..p.attribute_count()).filter_map(|i| {
                    p.attribute(i)
                        .and_then(|a| a.resource_id())
                        .map(|id| (id, i))
                }));
        }
    }

    fn find_xml(&self, attr: u32) -> Option<usize> {
        self.xml_ids
            .iter()
            .find(|&&(id, _)| id == attr)
            .map(|&(_, i)| i)
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_style(
    theme: &mut Theme,
    tables: &WinTables<'_>,
    xml: Option<XmlAttrs<'_, '_>>,
    def_style_attr: u32,
    def_style_res: u32,
    attrs: &[u32],
    out_values: &mut [i32],
    out_indices: &mut [i32],
    scratch: &mut Scratch,
) {
    theme.sync(tables);

    let mut def_style_flags = 0;
    let mut def_style = None;
    if def_style_attr != 0
        && let Some(v) = theme.get_attribute(def_style_attr)
    {
        def_style_flags |= v.flags;
        def_style = theme.style_bag(tables, v);
    }
    if def_style.is_none() && def_style_res != 0 {
        def_style = tables.bag(def_style_res);
    }

    let xml_style_flags = 0;
    let xml_style = xml.and_then(|x| {
        let p = x.parser;
        let v = p.attribute(p.style_attribute()?)?.value;
        match v.data_type {
            Value::TYPE_ATTRIBUTE => {
                let r = theme.get_attribute(v.data)?;
                def_style_flags |= r.flags;
                theme.style_bag(tables, r)
            }
            Value::TYPE_REFERENCE => tables.bag(v.data),
            _ => None,
        }
    });

    scratch.load_xml(xml);
    let mut n_indices = 0;
    for (ii, (&attr, row)) in attrs
        .iter()
        .zip(out_values.as_chunks_mut::<STYLE_NUM_ENTRIES>().0.iter_mut())
        .enumerate()
    {
        let mut v = Selected::NULL;
        let mut source = 0;

        if let (Some(x), Some(i)) = (xml, scratch.find_xml(attr))
            && let Some(a) = x.parser.attribute(i)
        {
            v.ty = a.value.data_type;
            v.data = a.value.data;
            source = x.source_resid;
        }
        for (bag, flags) in [(&xml_style, xml_style_flags), (&def_style, def_style_flags)] {
            if v.is_null()
                && !v.is_empty()
                && let Some(bag) = bag
                && let Some(e) = bag.find(attr)
            {
                v = Selected::from_bag(bag, e);
                v.flags |= flags;
                source = e.style;
            }
        }

        if !v.is_null() {
            theme.resolve_attribute_reference(tables, &mut v);
        } else if !v.is_empty()
            && let Some(t) = theme.resolved_attribute(tables, attr)
        {
            v = t;
        }

        finish(&mut v);
        v.write(row, source);
        if (!v.is_null() || v.is_empty()) && n_indices + 1 < out_indices.len() {
            n_indices += 1;
            out_indices[n_indices] = ii as i32;
        }
    }
    if !out_indices.is_empty() {
        out_indices[0] = n_indices as i32;
    }
}

pub(crate) fn retrieve_attributes(
    tables: &WinTables<'_>,
    xml: XmlAttrs<'_, '_>,
    attrs: &[u32],
    out_values: &mut [i32],
    out_indices: &mut [i32],
    scratch: &mut Scratch,
) {
    scratch.load_xml(Some(xml));
    let mut n_indices = 0;
    for (ii, (&attr, row)) in attrs
        .iter()
        .zip(out_values.as_chunks_mut::<STYLE_NUM_ENTRIES>().0.iter_mut())
        .enumerate()
    {
        let mut v = Selected::NULL;
        if let Some(a) = scratch.find_xml(attr).and_then(|i| xml.parser.attribute(i)) {
            v.ty = a.value.data_type;
            v.data = a.value.data;
            resolve_reference(tables, &mut v);
        }
        finish(&mut v);
        v.write(row, 0);
        if (!v.is_null() || v.is_empty()) && n_indices + 1 < out_indices.len() {
            n_indices += 1;
            out_indices[n_indices] = ii as i32;
        }
    }
    if !out_indices.is_empty() {
        out_indices[0] = n_indices as i32;
    }
}

fn finish(v: &mut Selected) {
    if v.ty == Value::TYPE_REFERENCE && v.data == 0 {
        v.ty = Value::TYPE_NULL;
        v.data = Value::DATA_NULL_UNDEFINED;
        v.cookie = -1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selected_writes_seven_int_typed_array_row() {
        let s = Selected {
            ty: Value::TYPE_INT_DEC,
            data: 42,
            cookie: 1,
            flags: 0x04,
            resid: 0x7f01_0002,
            density: 240,
        };
        let mut row = [0i32; STYLE_NUM_ENTRIES];
        s.write(&mut row, 0x7f02_0003);
        assert_eq!(row, [Value::TYPE_INT_DEC as i32, 42, 2, 0x7f01_0002, 4, 240, 0x7f02_0003]);
    }

    #[test]
    fn finish_normalizes_null_reference() {
        let mut s = Selected {
            ty: Value::TYPE_REFERENCE,
            data: 0,
            cookie: 0,
            flags: 0,
            resid: 0,
            density: 0,
        };
        finish(&mut s);
        assert_eq!(s.ty, Value::TYPE_NULL);
        assert_eq!(s.data, Value::DATA_NULL_UNDEFINED);
        assert_eq!(s.cookie, -1);
    }
}
