//! Minimal pure-Rust ELF64 shared library (`.so`) inspector & Bionic dependency classifier.
//!
//! Parses ELF64 headers, program headers (`PT_DYNAMIC`), and dynamic tags (`DT_NEEDED`,
//! `DT_STRTAB`, `DT_SONAME`) directly from APK entries or disk files with zero Linux APIs.
//! Used by `droiduin-win inspect` and `NativeLoader.nLoad` diagnostics to distinguish
//! Android Bionic system libraries from app-native code and map known Windows `.dll`
//! replacements (e.g. `librushtify.so` -> `rushtify.dll`).

use std::collections::BTreeSet;
use std::fmt;

pub const EM_X86_64: u16 = 62;
pub const EM_AARCH64: u16 = 183;
pub const EM_ARM: u16 = 40;
pub const EM_386: u16 = 3;

const PT_LOAD: u32 = 1;
const PT_DYNAMIC: u32 = 2;

const DT_NULL: u64 = 0;
const DT_NEEDED: u64 = 1;
const DT_STRTAB: u64 = 5;
const DT_STRSZ: u64 = 10;
const DT_SONAME: u64 = 14;

/// Known Android Bionic / NDK runtime libraries that need a shim on Windows.
const BIONIC_LIBS: &[&str] = &[
    "libc.so",
    "libm.so",
    "libdl.so",
    "liblog.so",
    "libandroid.so",
    "libz.so",
    "libGLESv2.so",
    "libGLESv3.so",
    "libEGL.so",
    "libvulkan.so",
    "libOpenSLES.so",
    "libaaudio.so",
    "libjnigraphics.so",
    "libmediandk.so",
    "libc++_shared.so",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ElfInfo {
    pub machine: u16,
    pub elf_type: u16,
    pub soname: Option<String>,
    pub needed: Vec<String>,
    pub bionic_deps: Vec<String>,
    pub app_deps: Vec<String>,
}

impl ElfInfo {
    pub fn arch_label(&self) -> &'static str {
        match self.machine {
            EM_X86_64 => "x86_64",
            EM_AARCH64 => "arm64-v8a",
            EM_ARM => "armeabi-v7a",
            EM_386 => "x86",
            _ => "unknown",
        }
    }

    pub fn needs_arm_translation(&self) -> bool {
        matches!(self.machine, EM_AARCH64 | EM_ARM)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ElfError {
    TooShort,
    BadMagic,
    NotElf64,
    NotLittleEndian,
    TruncatedTable,
}

impl fmt::Display for ElfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ElfError::TooShort => write!(f, "file too short for ELF64 header"),
            ElfError::BadMagic => write!(f, "invalid ELF magic"),
            ElfError::NotElf64 => write!(f, "not an ELF64 binary"),
            ElfError::NotLittleEndian => write!(f, "not little-endian ELF"),
            ElfError::TruncatedTable => write!(f, "truncated ELF program/dynamic table"),
        }
    }
}

impl std::error::Error for ElfError {}

fn read_u16(bytes: &[u8], off: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(off..off + 2)?.try_into().ok()?))
}

fn read_u32(bytes: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(off..off + 4)?.try_into().ok()?))
}

fn read_u64(bytes: &[u8], off: usize) -> Option<u64> {
    Some(u64::from_le_bytes(bytes.get(off..off + 8)?.try_into().ok()?))
}

fn read_cstr(bytes: &[u8], off: usize) -> Option<String> {
    let tail = bytes.get(off..)?;
    let end = tail.iter().position(|&b| b == 0)?;
    Some(String::from_utf8_lossy(&tail[..end]).into_owned())
}

#[derive(Clone, Copy)]
struct LoadSeg {
    vaddr: u64,
    offset: u64,
    filesz: u64,
}

fn vaddr_to_offset(segs: &[LoadSeg], vaddr: u64) -> Option<usize> {
    for seg in segs {
        if vaddr >= seg.vaddr && vaddr < seg.vaddr.saturating_add(seg.filesz) {
            let delta = vaddr - seg.vaddr;
            return usize::try_from(seg.offset.saturating_add(delta)).ok();
        }
    }
    None
}

/// Parses an ELF64 little-endian shared object from memory.
pub fn parse_elf64(bytes: &[u8]) -> Result<ElfInfo, ElfError> {
    if bytes.len() < 64 {
        return Err(ElfError::TooShort);
    }
    if &bytes[0..4] != b"\x7fELF" {
        return Err(ElfError::BadMagic);
    }
    if bytes[4] != 2 {
        return Err(ElfError::NotElf64);
    }
    if bytes[5] != 1 {
        return Err(ElfError::NotLittleEndian);
    }

    let elf_type = read_u16(bytes, 16).ok_or(ElfError::TooShort)?;
    let machine = read_u16(bytes, 18).ok_or(ElfError::TooShort)?;
    let phoff = read_u64(bytes, 32).ok_or(ElfError::TooShort)? as usize;
    let phentsize = read_u16(bytes, 54).ok_or(ElfError::TooShort)? as usize;
    let phnum = read_u16(bytes, 56).ok_or(ElfError::TooShort)? as usize;

    let mut loads = Vec::new();
    let mut dyn_range: Option<(usize, usize)> = None;

    if phentsize >= 56 && phnum > 0 {
        for i in 0..phnum {
            let base = phoff
                .checked_add(i.checked_mul(phentsize).ok_or(ElfError::TruncatedTable)?)
                .ok_or(ElfError::TruncatedTable)?;
            let p_type = read_u32(bytes, base).ok_or(ElfError::TruncatedTable)?;
            let p_offset = read_u64(bytes, base + 8).ok_or(ElfError::TruncatedTable)?;
            let p_vaddr = read_u64(bytes, base + 16).ok_or(ElfError::TruncatedTable)?;
            let p_filesz = read_u64(bytes, base + 32).ok_or(ElfError::TruncatedTable)?;
            match p_type {
                PT_LOAD => loads.push(LoadSeg {
                    vaddr: p_vaddr,
                    offset: p_offset,
                    filesz: p_filesz,
                }),
                PT_DYNAMIC => {
                    let off = usize::try_from(p_offset).map_err(|_| ElfError::TruncatedTable)?;
                    let sz = usize::try_from(p_filesz).map_err(|_| ElfError::TruncatedTable)?;
                    dyn_range = Some((off, sz));
                }
                _ => {}
            }
        }
    }

    let mut needed_offs = Vec::new();
    let mut soname_off = None;
    let mut strtab_vaddr = None;
    let mut strsz = None;

    if let Some((off, sz)) = dyn_range {
        let end = off.checked_add(sz).ok_or(ElfError::TruncatedTable)?;
        if end > bytes.len() {
            return Err(ElfError::TruncatedTable);
        }
        let mut cur = off;
        while cur + 16 <= end {
            let tag = read_u64(bytes, cur).unwrap_or(DT_NULL);
            let val = read_u64(bytes, cur + 8).unwrap_or(0);
            match tag {
                DT_NULL => break,
                DT_NEEDED => needed_offs.push(val),
                DT_SONAME => soname_off = Some(val),
                DT_STRTAB => strtab_vaddr = Some(val),
                DT_STRSZ => strsz = Some(val),
                _ => {}
            }
            cur += 16;
        }
    }

    let mut needed = Vec::new();
    let mut soname = None;
    if let Some(vaddr) = strtab_vaddr {
        let str_off = vaddr_to_offset(&loads, vaddr).or_else(|| usize::try_from(vaddr).ok());
        if let Some(base) = str_off {
            let limit = strsz.map(|s| base.saturating_add(s as usize)).unwrap_or(bytes.len());
            let slice = bytes.get(base..limit.min(bytes.len())).unwrap_or(&[]);
            for noff in needed_offs {
                if let Some(s) = read_cstr(slice, noff as usize) {
                    needed.push(s);
                }
            }
            if let Some(soff) = soname_off {
                soname = read_cstr(slice, soff as usize);
            }
        }
    }

    let bionic_set: BTreeSet<&str> = BIONIC_LIBS.iter().copied().collect();
    let mut bionic_deps = Vec::new();
    let mut app_deps = Vec::new();
    for dep in &needed {
        if bionic_set.contains(dep.as_str()) {
            bionic_deps.push(dep.clone());
        } else {
            app_deps.push(dep.clone());
        }
    }

    Ok(ElfInfo {
        machine,
        elf_type,
        soname,
        needed,
        bionic_deps,
        app_deps,
    })
}

/// Maps an Android `.so` name (`librushtify.so`) to its Windows `.dll` stem (`rushtify.dll`).
pub fn windows_dll_name(so_name: &str) -> String {
    let base = so_name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(so_name);
    let stripped = base
        .strip_prefix("lib")
        .unwrap_or(base);
    let stem = stripped
        .strip_suffix(".so")
        .unwrap_or(stripped);
    format!("{stem}.dll")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic_elf64_arm64() -> Vec<u8> {
        // Minimal valid ELF64 LE shared object with 1 PT_LOAD + 1 PT_DYNAMIC + .dynstr.
        let dynstr = b"\0libc.so\0liblog.so\0libfoo.so\0librushtify.so\0";
        let mut buf = vec![0u8; 512];
        buf[0..4].copy_from_slice(b"\x7fELF");
        buf[4] = 2; // ELF64
        buf[5] = 1; // LE
        buf[16..18].copy_from_slice(&3u16.to_le_bytes()); // ET_DYN
        buf[18..20].copy_from_slice(&EM_AARCH64.to_le_bytes());
        buf[32..40].copy_from_slice(&64u64.to_le_bytes()); // e_phoff
        buf[54..56].copy_from_slice(&56u16.to_le_bytes()); // e_phentsize
        buf[56..58].copy_from_slice(&2u16.to_le_bytes()); // e_phnum

        // PH0: PT_LOAD covering [0..512)
        let ph0 = 64;
        buf[ph0..ph0 + 4].copy_from_slice(&PT_LOAD.to_le_bytes());
        buf[ph0 + 8..ph0 + 16].copy_from_slice(&0u64.to_le_bytes());
        buf[ph0 + 16..ph0 + 24].copy_from_slice(&0u64.to_le_bytes());
        let total_len = buf.len() as u64;
        buf[ph0 + 32..ph0 + 40].copy_from_slice(&total_len.to_le_bytes());

        // PH1: PT_DYNAMIC at offset 192, size 128
        let ph1 = 64 + 56;
        buf[ph1..ph1 + 4].copy_from_slice(&PT_DYNAMIC.to_le_bytes());
        buf[ph1 + 8..ph1 + 16].copy_from_slice(&192u64.to_le_bytes());
        buf[ph1 + 16..ph1 + 24].copy_from_slice(&192u64.to_le_bytes());
        buf[ph1 + 32..ph1 + 40].copy_from_slice(&128u64.to_le_bytes());

        // .dynstr at offset 320
        buf[320..320 + dynstr.len()].copy_from_slice(dynstr);

        let entries: &[(u64, u64)] = &[
            (DT_STRTAB, 320),
            (DT_STRSZ, dynstr.len() as u64),
            (DT_NEEDED, 1),   // libc.so
            (DT_NEEDED, 9),   // liblog.so
            (DT_NEEDED, 19),  // libfoo.so
            (DT_SONAME, 29),  // librushtify.so
            (DT_NULL, 0),
        ];
        for (i, (tag, val)) in entries.iter().enumerate() {
            let off = 192 + i * 16;
            buf[off..off + 8].copy_from_slice(&tag.to_le_bytes());
            buf[off + 8..off + 16].copy_from_slice(&val.to_le_bytes());
        }
        buf
    }

    #[test]
    fn parses_elf64_deps_and_classifies_bionic() {
        let info = parse_elf64(&synthetic_elf64_arm64()).unwrap();
        assert_eq!(info.arch_label(), "arm64-v8a");
        assert!(info.needs_arm_translation());
        assert_eq!(info.soname.as_deref(), Some("librushtify.so"));
        assert_eq!(info.bionic_deps, vec!["libc.so", "liblog.so"]);
        assert_eq!(info.app_deps, vec!["libfoo.so"]);
    }

    #[test]
    fn maps_so_name_to_windows_dll() {
        assert_eq!(windows_dll_name("librushtify.so"), "rushtify.dll");
        assert_eq!(windows_dll_name("lib/arm64-v8a/librushtify.so"), "rushtify.dll");
        assert_eq!(windows_dll_name("foo.so"), "foo.dll");
    }

    #[test]
    fn rejects_invalid_magic() {
        assert_eq!(parse_elf64(&[0u8; 64]), Err(ElfError::BadMagic));
    }
}
