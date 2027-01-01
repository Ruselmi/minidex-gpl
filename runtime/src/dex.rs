// SPDX-License-Identifier: GPL-3.0-or-later
//! DEX reader for versions 035..041, including the v41 container layout
//! (`header_size == 0x78` with `container_size` and `header_offset`).

const LOCAL_HEADER_MAGIC: &[u8; 8] = b"MDXLOC41";

pub const NO_INDEX: u32 = 0xffff_ffff;
pub const ACC_STATIC: u32 = 0x0008;

fn rd_u16(d: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([d[o], d[o + 1]])
}

fn rd_u32(d: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([d[o], d[o + 1], d[o + 2], d[o + 3]])
}

fn uleb(d: &[u8], mut o: usize) -> (u32, usize) {
    let mut result = 0u32;
    let mut shift = 0;
    loop {
        let b = d[o];
        o += 1;
        result |= ((b & 0x7f) as u32) << shift;
        if b < 0x80 {
            return (result, o);
        }
        shift += 7;
    }
}

fn sleb(d: &[u8], mut o: usize) -> (i32, usize) {
    let mut result = 0i32;
    let mut shift = 0;
    let mut b;
    loop {
        b = d[o];
        o += 1;
        result |= ((b & 0x7f) as i32) << shift;
        shift += 7;
        if b < 0x80 {
            break;
        }
    }
    if shift < 32 && (b & 0x40) != 0 {
        result |= !0i32 << shift;
    }
    (result, o)
}

fn decode_mutf8(bytes: &[u8]) -> String {
    let mut units: Vec<u16> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let a = bytes[i] as u16;
        if a & 0x80 == 0 {
            units.push(a);
            i += 1;
        } else if a & 0xe0 == 0xc0 {
            let b = bytes[i + 1] as u16;
            units.push(((a & 0x1f) << 6) | (b & 0x3f));
            i += 2;
        } else {
            let b = bytes[i + 1] as u16;
            let c = bytes[i + 2] as u16;
            units.push(((a & 0x0f) << 12) | ((b & 0x3f) << 6) | (c & 0x3f));
            i += 3;
        }
    }
    String::from_utf16_lossy(&units)
}

#[derive(Clone)]
pub struct Dex {
    pub data: Vec<u8>,
    pub version: u32,
}

#[derive(Clone, Debug)]
pub struct EncodedMethod {
    pub method_idx: u32,
    pub access_flags: u32,
    pub code_off: u32,
}

#[derive(Clone, Debug, Default)]
pub struct ClassData {
    pub static_fields: Vec<(u32, u32)>,
    pub instance_fields: Vec<(u32, u32)>,
    pub direct_methods: Vec<EncodedMethod>,
    pub virtual_methods: Vec<EncodedMethod>,
}

impl ClassData {
    pub fn all_methods(&self) -> impl Iterator<Item = &EncodedMethod> {
        self.direct_methods.iter().chain(self.virtual_methods.iter())
    }
}

#[derive(Clone, Debug)]
pub struct ClassInfo {
    pub class_idx: u32,
    pub descriptor: String,
    pub access_flags: u32,
    pub superclass: Option<String>,
    pub source_file: Option<String>,
    pub static_values_off: u32,
    pub data: ClassData,
}

impl ClassInfo {
    pub fn methods(&self) -> impl Iterator<Item = &EncodedMethod> {
        self.data.all_methods()
    }
}

#[derive(Clone, Debug)]
pub struct TryItem {
    pub start_pc: u32,
    pub end_pc: u32,
    pub handlers: Vec<(Option<u32>, u32)>,
}

#[derive(Clone, Debug)]
pub struct CodeItem {
    pub registers_size: u16,
    pub ins_size: u16,
    pub outs_size: u16,
    pub insns: Vec<u16>,
    pub tries: Vec<TryItem>,
}

#[derive(Clone, Debug)]
pub enum EncodedValue {
    Byte(i8),
    Short(i16),
    Char(u16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    String(String),
    Type(String),
    MethodHandle(u32),
    MethodType(u32),
    Null,
    Boolean(bool),
    Other,
}

#[derive(Clone, Debug)]
pub struct MethodHandleItem {
    pub kind: u16,
    pub method_idx: u32,
}

#[derive(Clone, Debug)]
pub struct CallSite {
    pub handle: MethodHandleItem,
    pub name: String,
    pub proto: String,
    pub extra: Vec<EncodedValue>,
}

impl Dex {
    /// Parse one or more logical DEX files from the bytes (v41 container aware).
    pub fn parse_container(data: &[u8]) -> Result<Vec<Dex>, String> {
        if data.len() < 0x70 {
            return Err("dex smaller than header".into());
        }
        let version = parse_version(data)?;
        let header_size = rd_u32(data, 0x24) as usize;
        let file_size = rd_u32(data, 0x20) as usize;
        if header_size != 0x70 && header_size != 0x78 {
            return Err(format!("unexpected header_size {header_size:#x}"));
        }
        if version < 41 || header_size < 0x78 {
            if file_size > data.len() {
                return Err(format!(
                    "file_size {file_size} exceeds mapped size {}",
                    data.len()
                ));
            }
            return Ok(vec![Dex {
                data: data[..file_size].to_vec(),
                version,
            }]);
        }
        let container_size = rd_u32(data, 0x70) as usize;
        let header_offset = rd_u32(data, 0x74) as usize;
        if header_offset != 0 {
            return Err(format!(
                "v41 container starts at header_offset {header_offset:#x}, not 0"
            ));
        }
        if container_size > data.len() {
            return Err(format!(
                "container_size {container_size} exceeds mapped size {}",
                data.len()
            ));
        }
        let mut entries = Vec::new();
        let mut off = 0usize;
        while off < container_size {
            if off + 0x78 > container_size {
                return Err(format!("truncated v41 container entry at {off:#x}"));
            }
            let slice = &data[off..];
            parse_version(slice)?;
            let hs = rd_u32(slice, 0x24) as usize;
            if hs < 0x78 {
                return Err(format!("v41 entry at {off:#x} has header_size {hs:#x}"));
            }
            let fs = rd_u32(slice, 0x20) as usize;
            let cs = rd_u32(slice, 0x70) as usize;
            let ho = rd_u32(slice, 0x74) as usize;
            if cs != container_size {
                return Err(format!(
                    "entry {off:#x}: container_size {cs} != {container_size}"
                ));
            }
            if ho != off {
                return Err(format!("entry at {off:#x}: header_offset {ho:#x}"));
            }
            if fs == 0 || off + fs > container_size {
                return Err(format!("entry at {off:#x}: bad file_size {fs}"));
            }
            entries.push((off, fs));
            off += fs;
        }
        if off != container_size {
            return Err(format!(
                "v41 container entries end at {off:#x}, container_size {container_size:#x}"
            ));
        }
        let mut files = Vec::with_capacity(entries.len());
        for &(off, fs) in &entries {
            files.push(Dex {
                data: rebase_v41_entry(data, &entries, off, fs, container_size)?,
                version: 41,
            });
        }
        Ok(files)
    }

    fn hdr_u32(&self, field: usize) -> u32 {
        let n = self.data.len();
        if n >= 0x78 + 8 && &self.data[n - 8..] == LOCAL_HEADER_MAGIC {
            return rd_u32(&self.data, n - 8 - 0x78 + field);
        }
        rd_u32(&self.data, field)
    }

    pub fn string_count(&self) -> u32 {
        self.hdr_u32(0x38)
    }
    pub fn type_count(&self) -> u32 {
        self.hdr_u32(0x40)
    }
    pub fn proto_count(&self) -> u32 {
        self.hdr_u32(0x48)
    }
    pub fn field_count(&self) -> u32 {
        self.hdr_u32(0x50)
    }
    pub fn method_count(&self) -> u32 {
        self.hdr_u32(0x58)
    }
    pub fn class_def_count(&self) -> u32 {
        self.hdr_u32(0x60)
    }

    pub fn string(&self, idx: u32) -> String {
        let str_off = self.hdr_u32(0x3c) as usize;
        let data_off = rd_u32(&self.data, str_off + 4 * idx as usize) as usize;
        let (_utf16_len, mut p) = uleb(&self.data, data_off);
        let start = p;
        while self.data[p] != 0 {
            p += 1;
        }
        decode_mutf8(&self.data[start..p])
    }

    pub fn type_name(&self, idx: u32) -> String {
        let type_off = self.hdr_u32(0x44) as usize;
        let descriptor_idx = rd_u32(&self.data, type_off + 4 * idx as usize);
        self.string(descriptor_idx)
    }

    pub fn proto_descriptor(&self, idx: u32) -> String {
        let proto_off = self.hdr_u32(0x4c) as usize;
        let item = proto_off + 12 * idx as usize;
        let ret_idx = rd_u32(&self.data, item + 4);
        let params_off = rd_u32(&self.data, item + 8) as usize;
        let mut out = String::from("(");
        if params_off != 0 {
            let n = rd_u32(&self.data, params_off) as usize;
            for i in 0..n {
                let t = rd_u16(&self.data, params_off + 4 + 2 * i) as u32;
                out.push_str(&self.type_name(t));
            }
        }
        out.push(')');
        out.push_str(&self.type_name(ret_idx));
        out
    }

    pub fn field_class(&self, idx: u32) -> String {
        let off = self.hdr_u32(0x54) as usize + 8 * idx as usize;
        self.type_name(rd_u16(&self.data, off) as u32)
    }
    pub fn field_name(&self, idx: u32) -> String {
        let off = self.hdr_u32(0x54) as usize + 8 * idx as usize;
        self.string(rd_u32(&self.data, off + 4))
    }
    pub fn field_type(&self, idx: u32) -> String {
        let off = self.hdr_u32(0x54) as usize + 8 * idx as usize;
        self.type_name(rd_u16(&self.data, off + 2) as u32)
    }
    pub fn field_key(&self, idx: u32) -> String {
        format!(
            "{}->{}:{}",
            self.field_class(idx),
            self.field_name(idx),
            self.field_type(idx)
        )
    }

    pub fn method_class(&self, idx: u32) -> String {
        let off = self.hdr_u32(0x5c) as usize + 8 * idx as usize;
        self.type_name(rd_u16(&self.data, off) as u32)
    }
    pub fn method_name(&self, idx: u32) -> String {
        let off = self.hdr_u32(0x5c) as usize + 8 * idx as usize;
        self.string(rd_u32(&self.data, off + 4))
    }
    pub fn method_proto(&self, idx: u32) -> String {
        let off = self.hdr_u32(0x5c) as usize + 8 * idx as usize;
        self.proto_descriptor(rd_u16(&self.data, off + 2) as u32)
    }
    pub fn method_key(&self, idx: u32) -> String {
        format!(
            "{}->{}{}",
            self.method_class(idx),
            self.method_name(idx),
            self.method_proto(idx)
        )
    }

    fn read_encoded_fields(&self, mut p: usize, count: u32) -> (Vec<(u32, u32)>, usize) {
        let mut out = Vec::with_capacity(count as usize);
        let mut idx = 0u32;
        for _ in 0..count {
            let (diff, q) = uleb(&self.data, p);
            let (flags, q) = uleb(&self.data, q);
            idx += diff;
            p = q;
            out.push((idx, flags));
        }
        (out, p)
    }

    fn read_encoded_methods(&self, mut p: usize, count: u32) -> (Vec<EncodedMethod>, usize) {
        let mut out = Vec::with_capacity(count as usize);
        let mut idx = 0u32;
        for _ in 0..count {
            let (diff, q) = uleb(&self.data, p);
            let (flags, q) = uleb(&self.data, q);
            let (code_off, q) = uleb(&self.data, q);
            idx += diff;
            p = q;
            out.push(EncodedMethod {
                method_idx: idx,
                access_flags: flags,
                code_off,
            });
        }
        (out, p)
    }

    pub fn class_data_at(&self, off: usize) -> ClassData {
        if off == 0 {
            return ClassData::default();
        }
        let p = off;
        let (sf, q) = uleb(&self.data, p);
        let (inf, q) = uleb(&self.data, q);
        let (dm, q) = uleb(&self.data, q);
        let (vm, q) = uleb(&self.data, q);
        let (static_fields, q) = self.read_encoded_fields(q, sf);
        let (instance_fields, q) = self.read_encoded_fields(q, inf);
        let (direct_methods, q) = self.read_encoded_methods(q, dm);
        let (virtual_methods, _) = self.read_encoded_methods(q, vm);
        ClassData {
            static_fields,
            instance_fields,
            direct_methods,
            virtual_methods,
        }
    }

    pub fn class_at(&self, idx: u32) -> ClassInfo {
        let defs_off = self.hdr_u32(0x64) as usize;
        let o = defs_off + 32 * idx as usize;
        let class_idx = rd_u32(&self.data, o);
        let access = rd_u32(&self.data, o + 4);
        let super_idx = rd_u32(&self.data, o + 8);
        let source_idx = rd_u32(&self.data, o + 16);
        let class_data_off = rd_u32(&self.data, o + 24) as usize;
        let static_values_off = rd_u32(&self.data, o + 28);
        ClassInfo {
            class_idx,
            descriptor: self.type_name(class_idx),
            access_flags: access,
            superclass: if super_idx == NO_INDEX {
                None
            } else {
                Some(self.type_name(super_idx))
            },
            source_file: if source_idx == NO_INDEX {
                None
            } else {
                Some(self.string(source_idx))
            },
            static_values_off,
            data: self.class_data_at(class_data_off),
        }
    }

    pub fn classes(&self) -> Vec<ClassInfo> {
        (0..self.class_def_count())
            .map(|i| self.class_at(i))
            .collect()
    }

    pub fn find_class(&self, descriptor: &str) -> Option<ClassInfo> {
        self.classes().into_iter().find(|c| c.descriptor == descriptor)
    }

    pub fn find_method_in(
        &self,
        class: &ClassInfo,
        name: &str,
        proto: &str,
    ) -> Option<EncodedMethod> {
        class
            .methods()
            .find(|m| self.method_name(m.method_idx) == name && self.method_proto(m.method_idx) == proto)
            .cloned()
    }

    fn map_items(&self) -> Vec<(u16, u32, u32)> {
        let map_off = self.hdr_u32(0x34) as usize;
        let mut out = Vec::new();
        if map_off == 0 {
            return out;
        }
        let n = rd_u32(&self.data, map_off);
        for i in 0..n {
            let p = map_off + 4 + 12 * i as usize;
            out.push((rd_u16(&self.data, p), rd_u32(&self.data, p + 4), rd_u32(&self.data, p + 8)));
        }
        out
    }

    fn map_entry(&self, kind: u16) -> Option<(u32, u32)> {
        self.map_items().into_iter().find(|m| m.0 == kind).map(|m| (m.1, m.2))
    }

    pub fn method_handle(&self, idx: u32) -> Option<MethodHandleItem> {
        let (size, off) = self.map_entry(0x0008)?;
        if idx >= size {
            return None;
        }
        let p = off as usize + 8 * idx as usize;
        Some(MethodHandleItem {
            kind: rd_u16(&self.data, p),
            method_idx: rd_u16(&self.data, p + 4) as u32,
        })
    }

    fn encoded_value(&self, o: usize) -> (EncodedValue, usize) {
        let b = self.data[o];
        let arg = (b >> 5) as usize;
        let t = b & 0x1f;
        let mut p = o + 1;
        let read_unsigned = |p: &mut usize, n: usize| -> u64 {
            let mut v: u64 = 0;
            for i in 0..n {
                v |= (self.data[*p + i] as u64) << (8 * i);
            }
            *p += n;
            v
        };
        let read_signed = |p: &mut usize, n: usize| -> i64 {
            let v = read_unsigned(p, n) as i64;
            if n < 8 && (v & (1i64 << (8 * n - 1))) != 0 {
                v | (-1i64 << (8 * n))
            } else {
                v
            }
        };
        match t {
            0x00 => { let v = read_signed(&mut p, arg + 1) as i8; (EncodedValue::Byte(v), p) }
            0x02 => { let v = read_signed(&mut p, arg + 1) as i16; (EncodedValue::Short(v), p) }
            0x03 => { let v = read_unsigned(&mut p, arg + 1) as u16; (EncodedValue::Char(v), p) }
            0x04 => { let v = read_signed(&mut p, arg + 1) as i32; (EncodedValue::Int(v), p) }
            0x06 => { let v = read_signed(&mut p, arg + 1); (EncodedValue::Long(v), p) }
            0x10 => {
                let v = read_unsigned(&mut p, arg + 1) as u32;
                let bits = v << (32 - 4 * (arg + 1));
                (EncodedValue::Float(f32::from_bits(bits)), p)
            }
            0x11 => {
                let v = read_unsigned(&mut p, arg + 1);
                let bits = v << (64 - 4 * (arg + 1));
                (EncodedValue::Double(f64::from_bits(bits)), p)
            }
            0x15 => { let v = read_unsigned(&mut p, arg + 1) as u32; (EncodedValue::MethodType(v), p) }
            0x16 => { let v = read_unsigned(&mut p, arg + 1) as u32; (EncodedValue::MethodHandle(v), p) }
            0x17 => { let v = read_unsigned(&mut p, arg + 1) as u32; (EncodedValue::String(self.string(v)), p) }
            0x18 => { let v = read_unsigned(&mut p, arg + 1) as u32; (EncodedValue::Type(self.type_name(v)), p) }
            0x19 => { let _ = read_unsigned(&mut p, arg + 1); (EncodedValue::Other, p) }
            0x1a => { let _ = read_unsigned(&mut p, arg + 1); (EncodedValue::Other, p) }
            0x1b => { let _ = read_unsigned(&mut p, arg + 1); (EncodedValue::Other, p) }
            0x1c => { let _ = read_unsigned(&mut p, arg + 1); (EncodedValue::Other, p) }
            0x1d => { let _ = read_unsigned(&mut p, arg + 1); (EncodedValue::Other, p) }
            0x1e => (EncodedValue::Null, p),
            0x1f => { let v = read_unsigned(&mut p, arg + 1) != 0; (EncodedValue::Boolean(v), p) }
            _ => (EncodedValue::Other, p),
        }
    }

    pub fn static_values(&self, class: &ClassInfo) -> Vec<EncodedValue> {
        let mut out = Vec::new();
        if class.static_values_off == 0 {
            return out;
        }
        let mut p = class.static_values_off as usize;
        let (n, q) = uleb(&self.data, p);
        p = q;
        for _ in 0..n {
            let (v, q) = self.encoded_value(p);
            p = q;
            out.push(v);
        }
        out
    }

    pub fn call_site(&self, idx: u32) -> Option<CallSite> {
        let (size, off) = self.map_entry(0x0007)?;
        if idx >= size {
            return None;
        }
        let site_off = rd_u32(&self.data, off as usize + 4 * idx as usize) as usize;
        let mut p = site_off;
        let (n, q) = uleb(&self.data, p);
        p = q;
        let (hv, q) = self.encoded_value(p);
        p = q;
        let (nv, q) = self.encoded_value(p);
        p = q;
        let (tv, q) = self.encoded_value(p);
        p = q;
        let handle_idx = match hv {
            EncodedValue::MethodHandle(i) => i,
            _ => return None,
        };
        let handle = self.method_handle(handle_idx)?;
        let name = match nv {
            EncodedValue::String(s) => s,
            _ => String::new(),
        };
        let proto = match tv {
            EncodedValue::MethodType(i) => self.proto_descriptor(i),
            _ => String::new(),
        };
        let mut extra = Vec::new();
        for _ in 3..n {
            let (v, q) = self.encoded_value(p);
            p = q;
            extra.push(v);
        }
        Some(CallSite { handle, name, proto, extra })
    }

    pub fn code(&self, code_off: u32) -> Option<CodeItem> {
        if code_off == 0 {
            return None;
        }
        let o = code_off as usize;
        let registers_size = rd_u16(&self.data, o);
        let ins_size = rd_u16(&self.data, o + 2);
        let outs_size = rd_u16(&self.data, o + 4);
        let tries_size = rd_u16(&self.data, o + 6) as usize;
        let insns_size = rd_u32(&self.data, o + 12) as usize;
        let start = o + 16;
        let mut insns = Vec::with_capacity(insns_size);
        for i in 0..insns_size {
            insns.push(rd_u16(&self.data, start + 2 * i));
        }
        let mut tries = Vec::new();
        if tries_size > 0 {
            let mut t = start + 2 * insns_size;
            if insns_size % 2 == 1 {
                t += 2;
            }
            let handlers_base = t + tries_size * 8;
            for i in 0..tries_size {
                let item = t + 8 * i;
                let start_pc = rd_u32(&self.data, item);
                let count = rd_u16(&self.data, item + 4) as u32;
                let handler_off = rd_u16(&self.data, item + 6) as usize;
                let mut hp = handlers_base + handler_off;
                let (size, q) = sleb(&self.data, hp);
                hp = q;
                let mut handlers = Vec::new();
                for _ in 0..size.abs() {
                    let (type_idx, q) = uleb(&self.data, hp);
                    hp = q;
                    let (addr, q) = uleb(&self.data, hp);
                    hp = q;
                    handlers.push((Some(type_idx), addr));
                }
                if size <= 0 {
                    let (addr, _q) = uleb(&self.data, hp);
                    handlers.push((None, addr));
                }
                tries.push(TryItem {
                    start_pc,
                    end_pc: start_pc + count,
                    handlers,
                });
            }
        }
        Some(CodeItem {
            registers_size,
            ins_size,
            outs_size,
            insns,
            tries,
        })
    }
}

fn wr_u32(d: &mut [u8], o: usize, v: u32) {
    d[o..o + 4].copy_from_slice(&v.to_le_bytes());
}

fn push_uleb(out: &mut Vec<u8>, mut v: u32) {
    loop {
        let mut b = (v & 0x7f) as u8;
        v >>= 7;
        if v != 0 {
            b |= 0x80;
        }
        out.push(b);
        if v == 0 {
            break;
        }
    }
}

fn string_data_end(
    container: &[u8],
    entries: &[(usize, usize)],
    root: usize,
    container_size: usize,
) -> usize {
    let mut end = container_size;
    for &(eoff, efs) in entries {
        if root < eoff || root >= eoff + efs {
            continue;
        }
        let map_off = rd_u32(container, eoff + 0x34) as usize;
        if map_off < eoff || map_off + 4 > eoff + efs {
            continue;
        }
        let n = rd_u32(container, map_off);
        for i in 0..n as usize {
            let p = map_off + 4 + 12 * i;
            if p + 12 > eoff + efs {
                break;
            }
            let item_off = rd_u32(container, p + 8) as usize;
            if item_off > root && item_off < end {
                end = item_off;
            }
        }
    }
    end
}

fn reencode_class_data(
    container: &[u8],
    out: &mut Vec<u8>,
    abs: usize,
    base: usize,
) -> Result<usize, String> {
    let mut p = abs;
    let (sf, q) = uleb(container, p);
    p = q;
    let (inf, q) = uleb(container, p);
    p = q;
    let (dm, q) = uleb(container, p);
    p = q;
    let (vm, q) = uleb(container, p);
    p = q;
    let new_off = out.len();
    push_uleb(out, sf);
    push_uleb(out, inf);
    push_uleb(out, dm);
    push_uleb(out, vm);
    for _ in 0..sf + inf {
        let (diff, q) = uleb(container, p);
        p = q;
        let (flags, q) = uleb(container, p);
        p = q;
        push_uleb(out, diff);
        push_uleb(out, flags);
    }
    for _ in 0..dm + vm {
        let (diff, q) = uleb(container, p);
        p = q;
        let (flags, q) = uleb(container, p);
        p = q;
        let (code_off, q) = uleb(container, p);
        p = q;
        let local_code = if code_off == 0 {
            0
        } else {
            code_off.checked_sub(base as u32).ok_or_else(|| {
                format!("code_off {code_off:#x} before container entry base {base:#x}")
            })?
        };
        push_uleb(out, diff);
        push_uleb(out, flags);
        push_uleb(out, local_code);
    }
    Ok(new_off)
}

/// Rebase a v041 container entry's container-absolute offsets into the entry's
/// own slice. Shared string tables (which live in another entry's span) are
/// copied to the end of the slice with their data offsets rewritten.
fn rebase_v41_entry(
    container: &[u8],
    entries: &[(usize, usize)],
    base: usize,
    fs: usize,
    container_size: usize,
) -> Result<Vec<u8>, String> {
    let orig_header = container[base..base + 0x78].to_vec();
    let mut out = container[base..base + fs].to_vec();
    let string_ids_size = rd_u32(&out, 0x38) as usize;
    let string_ids_off = rd_u32(&out, 0x3c) as usize;
    let map_off_abs = rd_u32(&out, 0x34) as usize;
    let map_off = map_off_abs
        .checked_sub(base)
        .filter(|&o| o + 4 <= fs)
        .ok_or_else(|| format!("entry at {base:#x}: map_off {map_off_abs:#x} outside span"))?;
    let map_n = rd_u32(&out, map_off);
    let mut map_items = Vec::with_capacity(map_n as usize);
    for i in 0..map_n as usize {
        let p = map_off + 4 + 12 * i;
        if p + 12 > fs {
            return Err(format!("entry at {base:#x}: truncated map list"));
        }
        map_items.push((
            rd_u16(&out, p),
            rd_u32(&out, p + 4),
            rd_u32(&out, p + 8) as usize,
        ));
    }
    let str_data_root = map_items.iter().find(|m| m.0 == 0x2002).map(|m| m.2);

    let in_place_ids = string_ids_off
        .checked_sub(base)
        .filter(|&o| o + 4 * string_ids_size <= fs);
    let in_place_data = str_data_root.map_or(string_ids_size == 0, |r| {
        r >= base && r + 1 <= base + fs
    });
    if base == 0 && in_place_ids.is_some() && in_place_data {
        return Ok(out);
    }
    let (str_ids_new, str_data_new) = if in_place_ids.is_some() && in_place_data {
        let ids_local = string_ids_off - base;
        for i in 0..string_ids_size {
            let p = ids_local + 4 * i;
            let abs = rd_u32(&out, p) as usize;
            let local = abs.checked_sub(base).filter(|&o| o < fs).ok_or_else(|| {
                format!("entry at {base:#x}: string data offset {abs:#x} outside span")
            })?;
            wr_u32(&mut out, p, local as u32);
        }
        wr_u32(&mut out, 0x3c, ids_local as u32);
        let data_local = str_data_root
            .map(|r| r - base)
            .filter(|&o| o < fs)
            .unwrap_or(0);
        (ids_local, data_local)
    } else if string_ids_size == 0 {
        wr_u32(&mut out, 0x3c, 0);
        (0, 0)
    } else {
        let root = str_data_root
            .ok_or_else(|| format!("entry at {base:#x}: no string_data map item"))?;
        let data_end = string_data_end(container, entries, root, container_size);
        if root + 1 > data_end {
            return Err(format!("entry at {base:#x}: bad string data range"));
        }
        while out.len() % 4 != 0 {
            out.push(0);
        }
        let ids_new = out.len();
        let data_new = ids_new + 4 * string_ids_size;
        out.reserve(4 * string_ids_size + (data_end - root));
        for i in 0..string_ids_size {
            let abs = rd_u32(container, string_ids_off + 4 * i) as usize;
            if abs < root || abs >= data_end {
                return Err(format!(
                    "entry at {base:#x}: string data offset {abs:#x} outside shared table"
                ));
            }
            out.extend_from_slice(&((data_new + (abs - root)) as u32).to_le_bytes());
        }
        out.extend_from_slice(&container[root..data_end]);
        wr_u32(&mut out, 0x3c, ids_new as u32);
        (ids_new, data_new)
    };

    for hdr in [0x30usize, 0x34, 0x44, 0x4c, 0x54, 0x5c, 0x64, 0x6c] {
        let abs = rd_u32(&out, hdr) as usize;
        if abs != 0 {
            let local = abs.checked_sub(base).filter(|&o| o < fs).ok_or_else(|| {
                format!("entry at {base:#x}: header offset {abs:#x} outside span")
            })?;
            wr_u32(&mut out, hdr, local as u32);
        }
    }

    for i in 0..map_items.len() {
        let p = map_off + 4 + 12 * i;
        let (kind, _, abs) = map_items[i];
        let new = match kind {
            0x0001 => str_ids_new as u32,
            0x2002 => str_data_new as u32,
            _ if abs == 0 => 0,
            _ => abs
                .checked_sub(base)
                .filter(|&o| o < fs)
                .ok_or_else(|| {
                    format!("entry at {base:#x}: map item {kind:#x} offset {abs:#x} outside span")
                })? as u32,
        };
        wr_u32(&mut out, p + 8, new);
    }

    for i in 0..map_items.len() {
        if map_items[i].0 == 0x0007 {
            let p = map_off + 4 + 12 * i;
            let size = rd_u32(&out, p + 4) as usize;
            let table = rd_u32(&out, p + 8) as usize;
            for j in 0..size {
                let o = table + 4 * j;
                let abs = rd_u32(&out, o) as usize;
                if abs != 0 {
                    let local = abs.checked_sub(base).filter(|&x| x < fs).ok_or_else(|| {
                        format!("entry at {base:#x}: call site offset {abs:#x} outside span")
                    })?;
                    wr_u32(&mut out, o, local as u32);
                }
            }
        }
    }

    let proto_off = rd_u32(&out, 0x4c) as usize;
    let proto_count = rd_u32(&out, 0x48) as usize;
    for i in 0..proto_count {
        let item = proto_off + 12 * i;
        let abs = rd_u32(&out, item + 8) as usize;
        if abs != 0 {
            let local = abs.checked_sub(base).filter(|&o| o < fs).ok_or_else(|| {
                format!("entry at {base:#x}: proto params offset {abs:#x} outside span")
            })?;
            wr_u32(&mut out, item + 8, local as u32);
        }
    }

    let class_defs_off = rd_u32(&out, 0x64) as usize;
    let class_def_count = rd_u32(&out, 0x60) as usize;
    for i in 0..class_def_count {
        let item = class_defs_off + 32 * i;
        let sv_abs = rd_u32(&out, item + 28) as usize;
        if sv_abs != 0 {
            let local = sv_abs.checked_sub(base).filter(|&o| o < fs).ok_or_else(|| {
                format!("entry at {base:#x}: static values offset {sv_abs:#x} outside span")
            })?;
            wr_u32(&mut out, item + 28, local as u32);
        }
        let cdo_abs = rd_u32(&out, item + 24) as usize;
        if cdo_abs != 0 && base != 0 {
            let new_off = reencode_class_data(container, &mut out, cdo_abs, base)?;
            wr_u32(&mut out, item + 24, new_off as u32);
        }
    }

    wr_u32(&mut out, 0x74, 0);
    let local_header = out[..0x78].to_vec();
    out[..0x78].copy_from_slice(&orig_header);
    out.extend_from_slice(&local_header);
    out.extend_from_slice(LOCAL_HEADER_MAGIC);
    Ok(out)
}

fn parse_version(data: &[u8]) -> Result<u32, String> {
    if &data[0..4] != b"dex\n" {
        return Err("bad dex magic".into());
    }
    let s = std::str::from_utf8(&data[4..7]).map_err(|_| "bad version bytes".to_string())?;
    let v: u32 = s.parse().map_err(|_| format!("bad dex version {s:?}"))?;
    if !(35..=41).contains(&v) {
        return Err(format!("unsupported dex version {v}"));
    }
    if data[7] != 0 {
        return Err("dex magic not NUL-terminated".into());
    }
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HELLO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/hello41.dex");

    #[test]
    fn reads_v41_header_and_classes() {
        let bytes = std::fs::read(HELLO).unwrap();
        let dexes = Dex::parse_container(&bytes).unwrap();
        assert_eq!(dexes.len(), 1);
        let dex = &dexes[0];
        assert_eq!(dex.version, 41);
        let classes = dex.classes();
        assert!(classes.iter().any(|c| c.descriptor == "LHello;"));
        let hello = dex.find_class("LHello;").unwrap();
        let main = dex.find_method_in(&hello, "main", "([Ljava/lang/String;)V").unwrap();
        let code = dex.code(main.code_off).unwrap();
        assert_eq!(code.registers_size, 2);
        assert_eq!(code.ins_size, 1);
        assert!(!code.insns.is_empty());
        assert_eq!(code.insns[0] & 0xff, 0x62); // sget-object
    }
}
