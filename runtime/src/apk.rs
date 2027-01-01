// SPDX-License-Identifier: GPL-3.0-or-later
//! APK reader and Android binary XML (AXML) manifest parser.

use crate::dex::Dex;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Manifest {
    pub package: String,
    pub version_code: Option<u32>,
    pub version_name: Option<String>,
    pub min_sdk: Option<u32>,
    pub target_sdk: Option<u32>,
    pub application_label: Option<String>,
    pub main_activity: Option<String>,
    pub components: Vec<Component>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ComponentKind {
    Activity,
    ActivityAlias,
    Service,
    Receiver,
    Provider,
}

#[derive(Clone, Debug)]
pub struct Component {
    pub kind: ComponentKind,
    pub name: String,
    pub exported: Option<bool>,
}

#[derive(Clone, Debug)]
enum AttrVal {
    Str(String),
    Int(i64),
    Bool(bool),
    Ref(u32),
    Other,
}

impl AttrVal {
    fn as_u32(&self) -> Option<u32> {
        match self {
            AttrVal::Int(i) if *i >= 0 => Some(*i as u32),
            AttrVal::Str(s) => s.parse::<u32>().ok(),
            _ => None,
        }
    }
    fn as_string(&self) -> Option<String> {
        match self {
            AttrVal::Str(s) => Some(s.clone()),
            AttrVal::Int(i) => Some(i.to_string()),
            AttrVal::Bool(b) => Some(b.to_string()),
            _ => None,
        }
    }
    fn as_bool(&self) -> Option<bool> {
        match self {
            AttrVal::Bool(b) => Some(*b),
            AttrVal::Int(i) => Some(*i != 0),
            AttrVal::Str(s) => match s.as_str() {
                "true" => Some(true),
                "false" => Some(false),
                _ => None,
            },
            _ => None,
        }
    }
}

fn rd16(d: &[u8], o: usize) -> Option<u16> {
    let end = o.checked_add(2)?;
    let b = d.get(o..end)?;
    Some(u16::from_le_bytes([b[0], b[1]]))
}
fn rd32(d: &[u8], o: usize) -> Option<u32> {
    let end = o.checked_add(4)?;
    let b = d.get(o..end)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn parse_string_pool(d: &[u8], start: usize, hsize: usize, size: usize) -> Result<Vec<String>, String> {
    let pool_end = start
        .checked_add(size)
        .ok_or_else(|| "string pool truncated".to_string())?;
    if pool_end > d.len()
        || start
            .checked_add(28)
            .map_or(true, |header_end| header_end > pool_end)
    {
        return Err("string pool truncated".into());
    }
    if hsize < 28 || hsize > size {
        return Err("string pool header size out of range".into());
    }
    let count = rd32(d, start + 8).ok_or_else(|| "string pool truncated".to_string())? as usize;
    let flags = rd32(d, start + 16).ok_or_else(|| "string pool truncated".to_string())?;
    let strings_start = rd32(d, start + 20).ok_or_else(|| "string pool truncated".to_string())? as usize;
    if strings_start > size {
        return Err("string pool strings_start out of range".into());
    }
    let offsets_at = start + hsize;
    let offsets_len = count
        .checked_mul(4)
        .ok_or_else(|| "string pool offsets out of range".to_string())?;
    let offsets_end = offsets_at
        .checked_add(offsets_len)
        .ok_or_else(|| "string pool offsets out of range".to_string())?;
    if offsets_at < start || offsets_end > pool_end {
        return Err("string pool offsets out of range".into());
    }
    let utf8 = flags & 0x100 != 0;
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let rel = rd32(d, offsets_at + 4 * i)
            .ok_or_else(|| "string pool offsets out of range".to_string())?
            as usize;
        let mut p = start
            .checked_add(strings_start)
            .and_then(|x| x.checked_add(rel))
            .ok_or_else(|| "string pool string truncated".to_string())?;
        if p >= pool_end {
            return Err("string pool string truncated".into());
        }
        if utf8 {
            // UTF-16 length (1 or 2 bytes), then UTF-8 byte length (1 or 2 bytes).
            let (_, q) = utf8_len(d, p).ok_or_else(|| "string pool string truncated".to_string())?;
            let (byte_len, q) =
                utf8_len(d, q).ok_or_else(|| "string pool string truncated".to_string())?;
            let end = q
                .checked_add(byte_len)
                .ok_or_else(|| "string pool string truncated".to_string())?;
            if end > pool_end {
                return Err("string pool string truncated".into());
            }
            let s = std::str::from_utf8(&d[q..end])
                .map_err(|_| "string pool invalid utf8".to_string())?;
            out.push(s.to_string());
        } else {
            if p.checked_add(2).map_or(true, |x| x > pool_end) {
                return Err("string pool string truncated".into());
            }
            let mut len = rd16(d, p).ok_or_else(|| "string pool string truncated".to_string())?
                as usize;
            p += 2;
            if len & 0x8000 != 0 {
                if p.checked_add(2).map_or(true, |x| x > pool_end) {
                    return Err("string pool long string truncated".into());
                }
                len = ((len & 0x7fff) << 16)
                    | rd16(d, p).ok_or_else(|| "string pool long string truncated".to_string())?
                        as usize;
                p += 2;
            }
            let bytes = len
                .checked_mul(2)
                .ok_or_else(|| "string pool string truncated".to_string())?;
            let end = p
                .checked_add(bytes)
                .ok_or_else(|| "string pool string truncated".to_string())?;
            if end > pool_end {
                return Err("string pool string truncated".into());
            }
            let mut units = Vec::with_capacity(len);
            for j in 0..len {
                units.push(
                    rd16(d, p + 2 * j)
                        .ok_or_else(|| "string pool string truncated".to_string())?,
                );
            }
            let s = String::from_utf16(&units)
                .map_err(|_| "string pool invalid utf16".to_string())?;
            out.push(s);
        }
    }
    Ok(out)
}

fn utf8_len(d: &[u8], p: usize) -> Option<(usize, usize)> {
    let b0 = *d.get(p)? as usize;
    if b0 & 0x80 != 0 {
        let b1 = *d.get(p.checked_add(1)?)? as usize;
        Some((((b0 & 0x7f) << 8) | b1, p + 2))
    } else {
        Some((b0, p + 1))
    }
}

fn local_name(s: &str) -> &str {
    s.rsplit(':').next().unwrap_or(s)
}

fn parse_start_element(
    d: &[u8],
    off: usize,
    chunk_end: usize,
    strings: &[String],
) -> Result<(String, Vec<(String, AttrVal)>), String> {
    if chunk_end > d.len()
        || off
            .checked_add(36)
            .map_or(true, |header_end| header_end > chunk_end)
    {
        return Err("start element truncated".into());
    }
    let name_idx = rd32(d, off + 20).ok_or_else(|| "start element truncated".to_string())?
        as usize;
    let name = strings
        .get(name_idx)
        .map(|s| local_name(s).to_string())
        .unwrap_or_default();
    let attr_start = rd16(d, off + 24).ok_or_else(|| "start element truncated".to_string())?
        as usize;
    let attr_size = rd16(d, off + 26).ok_or_else(|| "start element truncated".to_string())?
        as usize;
    let attr_count = rd16(d, off + 28).ok_or_else(|| "start element truncated".to_string())?
        as usize;
    if attr_count > 0 && attr_size < 20 {
        return Err("attribute truncated".into());
    }
    let base = off
        .checked_add(16)
        .and_then(|x| x.checked_add(attr_start))
        .ok_or_else(|| "attribute truncated".to_string())?;
    let mut attrs = Vec::with_capacity(attr_count);
    for i in 0..attr_count {
        let a = i
            .checked_mul(attr_size)
            .and_then(|x| base.checked_add(x))
            .ok_or_else(|| "attribute truncated".to_string())?;
        let a_end = a
            .checked_add(20)
            .ok_or_else(|| "attribute truncated".to_string())?;
        if a_end > chunk_end {
            return Err("attribute truncated".into());
        }
        let aname_idx = rd32(d, a + 4).ok_or_else(|| "attribute truncated".to_string())?
            as usize;
        let raw = rd32(d, a + 8).ok_or_else(|| "attribute truncated".to_string())?;
        let data_type = *d
            .get(a + 15)
            .ok_or_else(|| "attribute truncated".to_string())?;
        let data = rd32(d, a + 16).ok_or_else(|| "attribute truncated".to_string())?;
        let aname = strings
            .get(aname_idx)
            .map(|s| local_name(s).to_string())
            .unwrap_or_default();
        let val = match data_type {
            0x03 => {
                let idx = if raw != 0xffff_ffff { raw } else { data } as usize;
                match strings.get(idx) {
                    Some(s) => AttrVal::Str(s.clone()),
                    None => AttrVal::Str(String::new()),
                }
            }
            0x01 => AttrVal::Ref(data),
            0x10 | 0x11 => AttrVal::Int(data as i32 as i64),
            0x12 => AttrVal::Bool(data != 0),
            0x04 => AttrVal::Other,
            _ => {
                if raw != 0xffff_ffff {
                    match strings.get(raw as usize) {
                        Some(s) => AttrVal::Str(s.clone()),
                        None => AttrVal::Other,
                    }
                } else {
                    AttrVal::Other
                }
            }
        };
        attrs.push((aname, val));
    }
    Ok((name, attrs))
}

fn attr<'a>(attrs: &'a [(String, AttrVal)], name: &str) -> Option<&'a AttrVal> {
    attrs.iter().find(|(n, _)| n == name).map(|(_, v)| v)
}

#[derive(Clone)]
struct CompBuild {
    kind: ComponentKind,
    name: String,
    exported: Option<bool>,
    actions: Vec<String>,
    categories: Vec<String>,
    in_filter: bool,
}

pub fn parse_manifest(d: &[u8]) -> Result<Manifest, String> {
    if d.len() < 8 || rd16(d, 0) != Some(0x0003) {
        return Err("not an Android binary XML manifest".into());
    }
    let total = rd32(d, 4)
        .ok_or_else(|| "not an Android binary XML manifest".to_string())? as usize;
    if total < 8 {
        return Err("manifest header truncated".into());
    }
    if total > d.len() {
        return Err("manifest truncated".into());
    }
    let end = total;
    let mut strings: Vec<String> = Vec::new();
    let mut package = String::new();
    let mut version_code = None;
    let mut version_name = None;
    let mut min_sdk = None;
    let mut target_sdk = None;
    let mut application_label = None;
    let mut main_activity: Option<String> = None;
    let mut components = Vec::new();
    let mut current: Option<CompBuild> = None;

    let mut off = 8usize;
    while off < end {
        if off.checked_add(8).map_or(true, |x| x > end) {
            return Err("manifest chunk header truncated".into());
        }
        let ty = rd16(d, off).ok_or_else(|| "manifest chunk header truncated".to_string())?;
        let hs = rd16(d, off + 2).ok_or_else(|| "manifest chunk header truncated".to_string())?
            as usize;
        let sz = rd32(d, off + 4).ok_or_else(|| "manifest chunk header truncated".to_string())?
            as usize;
        if sz < 8 || hs < 8 || hs > sz {
            return Err("manifest chunk header size out of range".into());
        }
        let chunk_end = off
            .checked_add(sz)
            .ok_or_else(|| "manifest chunk out of range".to_string())?;
        if chunk_end > end {
            return Err("manifest chunk out of range".into());
        }
        match ty {
            0x0001 => {
                strings = parse_string_pool(d, off, hs, sz)?;
            }
            0x0102 => {
                let (name, attrs) = parse_start_element(d, off, chunk_end, &strings)?;
                match name.as_str() {
                    "manifest" => {
                        if let Some(v) = attr(&attrs, "package") {
                            if let Some(s) = v.as_string() {
                                package = s;
                            }
                        }
                        if let Some(v) = attr(&attrs, "versionCode") {
                            version_code = v.as_u32();
                        }
                        if let Some(v) = attr(&attrs, "versionName") {
                            version_name = v.as_string();
                        }
                    }
                    "uses-sdk" => {
                        if let Some(v) = attr(&attrs, "minSdkVersion") {
                            min_sdk = v.as_u32();
                        }
                        if let Some(v) = attr(&attrs, "targetSdkVersion") {
                            target_sdk = v.as_u32();
                        }
                    }
                    "application" => {
                        if let Some(v) = attr(&attrs, "label") {
                            application_label = v.as_string();
                        }
                    }
                    "activity" | "activity-alias" | "service" | "receiver" | "provider" => {
                        let kind = match name.as_str() {
                            "activity" | "activity-alias" => ComponentKind::Activity,
                            "service" => ComponentKind::Service,
                            "receiver" => ComponentKind::Receiver,
                            _ => ComponentKind::Provider,
                        };
                        let cname = attr(&attrs, "name")
                            .and_then(|v| v.as_string())
                            .unwrap_or_default();
                        let exported = attr(&attrs, "exported").and_then(|v| v.as_bool());
                        current = Some(CompBuild {
                            kind,
                            name: cname,
                            exported,
                            actions: Vec::new(),
                            categories: Vec::new(),
                            in_filter: false,
                        });
                    }
                    "intent-filter" => {
                        if let Some(c) = current.as_mut() {
                            c.in_filter = true;
                        }
                    }
                    "action" => {
                        if let Some(c) = current.as_mut() {
                            if c.in_filter {
                                if let Some(v) = attr(&attrs, "name").and_then(|v| v.as_string()) {
                                    c.actions.push(v);
                                }
                            }
                        }
                    }
                    "category" => {
                        if let Some(c) = current.as_mut() {
                            if c.in_filter {
                                if let Some(v) = attr(&attrs, "name").and_then(|v| v.as_string()) {
                                    c.categories.push(v);
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            0x0103 => {
                if off
                    .checked_add(24)
                    .map_or(true, |name_end| name_end > chunk_end)
                {
                    return Err("end element truncated".into());
                }
                let name_idx =
                    rd32(d, off + 20).ok_or_else(|| "end element truncated".to_string())?
                        as usize;
                let name = strings
                    .get(name_idx)
                    .map(|s| local_name(s).to_string())
                    .unwrap_or_default();
                match name.as_str() {
                    "intent-filter" => {
                        if let Some(c) = current.as_mut() {
                            c.in_filter = false;
                        }
                    }
                    "activity" | "activity-alias" | "service" | "receiver" | "provider" => {
                        if let Some(c) = current.take() {
                            let full = resolve_name(&package, &c.name);
                            let is_main = matches!(c.kind, ComponentKind::Activity)
                                && c.actions
                                    .iter()
                                    .any(|a| a == "android.intent.action.MAIN")
                                && c.categories
                                    .iter()
                                    .any(|a| a == "android.intent.category.LAUNCHER");
                            components.push(Component {
                                kind: c.kind,
                                name: full.clone(),
                                exported: c.exported,
                            });
                            if is_main {
                                main_activity = Some(full);
                            }
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        off = chunk_end;
    }

    Ok(Manifest {
        package,
        version_code,
        version_name,
        min_sdk,
        target_sdk,
        application_label,
        main_activity,
        components,
    })
}

fn resolve_name(package: &str, name: &str) -> String {
    if name.starts_with('.') {
        format!("{package}{name}")
    } else if !name.contains('.') {
        format!("{package}.{name}")
    } else {
        name.to_string()
    }
}

fn normalize_asset_path(path: &str) -> Result<String, String> {
    if path.is_empty() {
        return Err("empty asset path".into());
    }
    if path.as_bytes().contains(&0) {
        return Err("asset path contains NUL".into());
    }
    if path.starts_with('/') || path.starts_with('\\') {
        return Err(format!("absolute asset path: {path}"));
    }
    let bytes = path.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
        return Err(format!("absolute asset path: {path}"));
    }
    let mut parts: Vec<&str> = Vec::new();
    for comp in path.split(['/', '\\']) {
        match comp {
            "" | "." => continue,
            ".." => return Err(format!("asset path traversal: {path}")),
            c => parts.push(c),
        }
    }
    if parts.is_empty() {
        return Err("empty asset path".into());
    }
    if parts[0] == "assets" {
        if parts.len() < 2 {
            return Err(format!("asset path is a directory: {path}"));
        }
        Ok(parts.join("/"))
    } else {
        Ok(format!("assets/{}", parts.join("/")))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ElfInfo {
    pub bits: u8,
    pub little_endian: bool,
    pub machine: u16,
    pub arch: String,
}

/// Parse the minimal ELF identification header: word size, endianness,
/// `e_machine`, and a friendly architecture name. Only the first 20 bytes
/// (ELF ident plus `e_type`/`e_machine`) are needed.
pub fn parse_elf_header(d: &[u8]) -> Result<ElfInfo, String> {
    if d.len() < 20 {
        return Err("ELF header truncated".into());
    }
    if d[0..4] != *b"\x7fELF" {
        return Err("not an ELF file".into());
    }
    let bits = match d[4] {
        1 => 32u8,
        2 => 64u8,
        c => return Err(format!("unsupported ELF class: {c}")),
    };
    let little_endian = match d[5] {
        1 => true,
        2 => false,
        e => return Err(format!("unsupported ELF data encoding: {e}")),
    };
    let machine = if little_endian {
        u16::from_le_bytes([d[18], d[19]])
    } else {
        u16::from_be_bytes([d[18], d[19]])
    };
    let arch = match machine {
        3 => "x86",
        8 => "mips",
        40 => "arm",
        62 => "x86_64",
        183 => "aarch64",
        243 => "riscv",
        _ => "unknown",
    };
    Ok(ElfInfo {
        bits,
        little_endian,
        machine,
        arch: arch.to_string(),
    })
}

fn validate_native_part(kind: &str, value: &str) -> Result<(), String> {
    if value.is_empty() || value == "." || value == ".." {
        return Err(format!("invalid native lib {kind}: {value:?}"));
    }
    if value
        .chars()
        .any(|c| c == '/' || c == '\\' || c == ':' || c == '\0')
    {
        return Err(format!("invalid native lib {kind}: {value}"));
    }
    Ok(())
}

pub struct Apk {
    pub path: String,
    pub manifest: Manifest,
    pub entries: Vec<String>,
    pub dex_files: Vec<String>,
    pub has_resources: bool,
}

impl Apk {
    pub fn load(path: &Path) -> Result<Apk, String> {
        let file = File::open(path).map_err(|e| e.to_string())?;
        let mut zip = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
        let mut entries = Vec::with_capacity(zip.len());
        for i in 0..zip.len() {
            if let Ok(f) = zip.by_index(i) {
                entries.push(f.name().to_string());
            }
        }
        let mut manifest_bytes = Vec::new();
        zip.by_name("AndroidManifest.xml")
            .map_err(|_| "no AndroidManifest.xml in apk".to_string())?
            .read_to_end(&mut manifest_bytes)
            .map_err(|e| e.to_string())?;
        let manifest = parse_manifest(&manifest_bytes)?;
        let mut dex_files: Vec<String> = entries
            .iter()
            .filter(|n| n.ends_with(".dex") && !n.contains('/'))
            .cloned()
            .collect();
        dex_files.sort();
        let has_resources = entries.iter().any(|n| n == "resources.arsc");
        Ok(Apk {
            path: path.display().to_string(),
            manifest,
            entries,
            dex_files,
            has_resources,
        })
    }

    /// List file entries stored under `assets/`, as full zip entry names,
    /// sorted. Directory entries (trailing `/`) are omitted.
    pub fn assets(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .entries
            .iter()
            .filter(|n| n.starts_with("assets/") && !n.ends_with('/') && n.len() > "assets/".len())
            .cloned()
            .collect();
        out.sort();
        out
    }

    pub fn has_entry(&self, name: &str) -> bool {
        self.entries.iter().any(|n| n == name)
    }

    pub fn read_asset(&self, path: &str) -> Result<Vec<u8>, String> {
        let name = normalize_asset_path(path)?;
        if !self.has_entry(&name) {
            return Err(format!("asset not found: {name}"));
        }
        self.read(&name)
    }

    /// List packaged JNI libraries (`lib/<abi>/<name>.so`), sorted, as
    /// `(abi, zip entry path)` pairs. Directory entries, nested paths, and
    /// non-`.so` files are excluded.
    pub fn native_libs(&self) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = Vec::new();
        for entry in &self.entries {
            let Some(rest) = entry.strip_prefix("lib/") else {
                continue;
            };
            let mut parts = rest.split('/');
            let (Some(abi), Some(name), None) = (parts.next(), parts.next(), parts.next()) else {
                continue;
            };
            if abi.is_empty() || abi == "." || abi == ".." {
                continue;
            }
            if name.starts_with('.') || name.len() <= ".so".len() || !name.ends_with(".so") {
                continue;
            }
            out.push((abi.to_string(), entry.clone()));
        }
        out.sort();
        out
    }

    fn native_lib_entry(&self, abi: &str, name: &str) -> Result<String, String> {
        validate_native_part("abi", abi)?;
        validate_native_part("name", name)?;
        if name.starts_with('.') {
            return Err(format!("invalid native lib name: {name}"));
        }
        if name.len() <= ".so".len() || !name.ends_with(".so") {
            return Err(format!("native lib name must end with .so: {name}"));
        }
        let entry = format!("lib/{abi}/{name}");
        if !self.has_entry(&entry) {
            return Err(format!("native lib not found: {entry}"));
        }
        Ok(entry)
    }

    /// Read one packaged library and parse its ELF header without writing it
    /// to disk.
    pub fn native_lib_info(&self, abi: &str, name: &str) -> Result<ElfInfo, String> {
        let entry = self.native_lib_entry(abi, name)?;
        let bytes = self.read(&entry)?;
        parse_elf_header(&bytes).map_err(|e| format!("invalid ELF library {entry}: {e}"))
    }

    /// Extract `lib/<abi>/<name>` into `dest_dir/<name>` and return the
    /// written path. Both path components must be single plain segments
    /// (no `/`, `\`, `..`, drive prefixes, or NUL), the entry must exist in
    /// this APK zip, and its bytes must start with the ELF magic.
    pub fn extract_native_lib(
        &self,
        abi: &str,
        name: &str,
        dest_dir: &Path,
    ) -> Result<PathBuf, String> {
        let entry = self.native_lib_entry(abi, name)?;
        let bytes = self.read(&entry)?;
        if bytes.len() < 4 || bytes[0..4] != *b"\x7fELF" {
            return Err(format!("not an ELF shared library: {entry}"));
        }
        parse_elf_header(&bytes).map_err(|e| format!("invalid ELF library {entry}: {e}"))?;
        let dest = dest_dir.join(name);
        if !dest.starts_with(dest_dir) || dest == dest_dir {
            return Err(format!(
                "unsafe native lib destination: {}",
                dest.display()
            ));
        }
        std::fs::create_dir_all(dest_dir).map_err(|e| e.to_string())?;
        std::fs::write(&dest, &bytes).map_err(|e| e.to_string())?;
        Ok(dest)
    }

    pub fn load_dexes(&self) -> Result<Vec<Dex>, String> {
        let mut out = Vec::new();
        for name in &self.dex_files {
            let bytes = self.read(name)?;
            out.extend(Dex::parse_container(&bytes)?);
        }
        Ok(out)
    }

    pub fn read(&self, name: &str) -> Result<Vec<u8>, String> {
        let file = File::open(&self.path).map_err(|e| e.to_string())?;
        let mut zip = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
        let mut f = zip.by_name(name).map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        f.read_to_end(&mut out).map_err(|e| e.to_string())?;
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    fn u16b(v: &mut Vec<u8>, x: u16) {
        v.extend_from_slice(&x.to_le_bytes());
    }
    fn u32b(v: &mut Vec<u8>, x: u32) {
        v.extend_from_slice(&x.to_le_bytes());
    }

    fn pool(strings: &[&str]) -> Vec<u8> {
        let n = strings.len();
        let mut data = Vec::new();
        let mut offsets = Vec::new();
        for s in strings {
            offsets.push(data.len() as u32);
            let units: Vec<u16> = s.encode_utf16().collect();
            u16b(&mut data, units.len() as u16);
            for u in units {
                u16b(&mut data, u);
            }
            u16b(&mut data, 0);
        }
        while data.len() % 4 != 0 {
            data.push(0);
        }
        let strings_start = (28 + 4 * n) as u32;
        let size = strings_start as usize + data.len();
        let mut c = Vec::new();
        u16b(&mut c, 0x0001);
        u16b(&mut c, 28);
        u32b(&mut c, size as u32);
        u32b(&mut c, n as u32);
        u32b(&mut c, 0);
        u32b(&mut c, 0);
        u32b(&mut c, strings_start);
        u32b(&mut c, 0);
        for o in offsets {
            u32b(&mut c, o);
        }
        c.extend_from_slice(&data);
        c
    }

    #[derive(Clone)]
    enum V<'a> {
        S(&'a str),
        I(u32),
        B(bool),
    }

    fn sidx(strings: &[&str], s: &str) -> usize {
        strings.iter().position(|x| *x == s).unwrap()
    }

    fn start_elem(strings: &[&str], name: &str, attrs: &[(&str, V)]) -> Vec<u8> {
        let n = attrs.len();
        let size = 16 + 20 + 20 * n;
        let mut c = Vec::new();
        u16b(&mut c, 0x0102);
        u16b(&mut c, 16);
        u32b(&mut c, size as u32);
        u32b(&mut c, 0);
        u32b(&mut c, 0xffff_ffff);
        u32b(&mut c, 0xffff_ffff);
        u32b(&mut c, sidx(strings, name) as u32);
        u16b(&mut c, 20);
        u16b(&mut c, 20);
        u16b(&mut c, n as u16);
        u16b(&mut c, 0);
        u16b(&mut c, 0);
        u16b(&mut c, 0);
        for (an, av) in attrs {
            u32b(&mut c, 0xffff_ffff);
            u32b(&mut c, sidx(strings, an) as u32);
            u32b(&mut c, 0xffff_ffff);
            u16b(&mut c, 8);
            c.push(0);
            match av {
                V::S(s) => {
                    c.push(0x03);
                    u32b(&mut c, sidx(strings, s) as u32);
                }
                V::I(i) => {
                    c.push(0x10);
                    u32b(&mut c, *i);
                }
                V::B(b) => {
                    c.push(0x12);
                    u32b(&mut c, *b as u32);
                }
            }
        }
        c
    }

    fn end_elem(strings: &[&str], name: &str) -> Vec<u8> {
        let mut c = Vec::new();
        u16b(&mut c, 0x0103);
        u16b(&mut c, 16);
        u32b(&mut c, 24);
        u32b(&mut c, 0);
        u32b(&mut c, 0xffff_ffff);
        u32b(&mut c, 0xffff_ffff);
        u32b(&mut c, sidx(strings, name) as u32);
        c
    }

    fn build_manifest() -> Vec<u8> {
        let strings = [
            "manifest",
            "package",
            "com.example.demo",
            "versionCode",
            "versionName",
            "1.2.3",
            "uses-sdk",
            "minSdkVersion",
            "targetSdkVersion",
            "application",
            "label",
            "Demo",
            "activity",
            "name",
            "exported",
            ".MainActivity",
            "intent-filter",
            "action",
            "android.intent.action.MAIN",
            "category",
            "android.intent.category.LAUNCHER",
        ];
        let mut body = Vec::new();
        body.extend(start_elem(
            &strings,
            "manifest",
            &[
                ("package", V::S("com.example.demo")),
                ("versionCode", V::I(7)),
                ("versionName", V::S("1.2.3")),
            ],
        ));
        body.extend(start_elem(
            &strings,
            "uses-sdk",
            &[
                ("minSdkVersion", V::I(37)),
                ("targetSdkVersion", V::I(37)),
            ],
        ));
        body.extend(end_elem(&strings, "uses-sdk"));
        body.extend(start_elem(
            &strings,
            "application",
            &[("label", V::S("Demo"))],
        ));
        body.extend(start_elem(
            &strings,
            "activity",
            &[("name", V::S(".MainActivity")), ("exported", V::B(true))],
        ));
        body.extend(start_elem(&strings, "intent-filter", &[]));
        body.extend(start_elem(
            &strings,
            "action",
            &[("name", V::S("android.intent.action.MAIN"))],
        ));
        body.extend(end_elem(&strings, "action"));
        body.extend(start_elem(
            &strings,
            "category",
            &[("name", V::S("android.intent.category.LAUNCHER"))],
        ));
        body.extend(end_elem(&strings, "category"));
        body.extend(end_elem(&strings, "intent-filter"));
        body.extend(end_elem(&strings, "activity"));
        body.extend(end_elem(&strings, "application"));
        body.extend(end_elem(&strings, "manifest"));

        let mut out = Vec::new();
        u16b(&mut out, 0x0003);
        u16b(&mut out, 8);
        u32b(&mut out, 0);
        out.extend(pool(&strings));
        out.extend(body);
        let size = out.len() as u32;
        out[4..8].copy_from_slice(&size.to_le_bytes());
        out
    }

    #[test]
    fn parses_synthetic_manifest() {
        let axml = build_manifest();
        let m = parse_manifest(&axml).unwrap();
        assert_eq!(m.package, "com.example.demo");
        assert_eq!(m.version_code, Some(7));
        assert_eq!(m.version_name.as_deref(), Some("1.2.3"));
        assert_eq!(m.min_sdk, Some(37));
        assert_eq!(m.target_sdk, Some(37));
        assert_eq!(m.application_label.as_deref(), Some("Demo"));
        assert_eq!(
            m.main_activity.as_deref(),
            Some("com.example.demo.MainActivity")
        );
        assert_eq!(m.components.len(), 1);
        assert_eq!(m.components[0].name, "com.example.demo.MainActivity");
        assert_eq!(m.components[0].exported, Some(true));
    }

    #[test]
    fn loads_apk_zip() {
        let axml = build_manifest();
        let path = std::env::temp_dir().join(format!("minidex-apk-{}.apk", std::process::id()));
        {
            let f = File::create(&path).unwrap();
            let mut zw = zip::ZipWriter::new(f);
            let opts = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored);
            zw.start_file("AndroidManifest.xml", opts).unwrap();
            zw.write_all(&axml).unwrap();
            zw.start_file("classes.dex", opts).unwrap();
            zw.write_all(b"dex\n041\0").unwrap();
            zw.start_file("resources.arsc", opts).unwrap();
            zw.write_all(b"x").unwrap();
            zw.finish().unwrap();
        }
        let apk = Apk::load(&path).unwrap();
        assert_eq!(apk.manifest.package, "com.example.demo");
        assert_eq!(apk.dex_files, vec!["classes.dex".to_string()]);
        assert!(apk.has_resources);
        let _ = std::fs::remove_file(&path);
    }
}
