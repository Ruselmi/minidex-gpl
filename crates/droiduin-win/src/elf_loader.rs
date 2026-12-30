//! Minimal pure-Rust ELF64 shared library (`.so`) inspector & Bionic dependency classifier.
//!
//! Parses ELF64 headers, program headers (`PT_DYNAMIC`), and dynamic tags (`DT_NEEDED`,
//! `DT_STRTAB`, `DT_SONAME`) directly from APK entries or disk files with zero Linux APIs.
//! Used by `droiduin-win inspect` and `NativeLoader.nLoad` diagnostics to distinguish
//! Android Bionic system libraries from app-native code and map known Windows `.dll`
//! replacements (e.g. `librushtify.so` -> `rushtify.dll`).

use std::collections::{BTreeMap, BTreeSet};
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
    UnsupportedArch(u16),
    NoLoadSegments,
    AllocFailed,
}

impl fmt::Display for ElfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ElfError::TooShort => write!(f, "file too short for ELF64 header"),
            ElfError::BadMagic => write!(f, "invalid ELF magic"),
            ElfError::NotElf64 => write!(f, "not an ELF64 binary"),
            ElfError::NotLittleEndian => write!(f, "not little-endian ELF"),
            ElfError::TruncatedTable => write!(f, "truncated ELF program/dynamic table"),
            ElfError::UnsupportedArch(m) => write!(f, "unsupported ELF machine {m} (need x86_64=62)"),
            ElfError::NoLoadSegments => write!(f, "ELF has no PT_LOAD segments"),
            ElfError::AllocFailed => write!(f, "failed to allocate executable memory"),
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

/// Maps core Android Bionic/POSIX symbols to their Windows UCRT/Win32/Droiduin shim targets.
pub fn bionic_ucrt_shim(symbol: &str) -> Option<&'static str> {
    Some(match symbol {
        "malloc" => "ucrtbase!malloc",
        "free" => "ucrtbase!free",
        "calloc" => "ucrtbase!calloc",
        "realloc" => "ucrtbase!realloc",
        "memcpy" => "ucrtbase!memcpy",
        "memmove" => "ucrtbase!memmove",
        "memset" => "ucrtbase!memset",
        "memcmp" => "ucrtbase!memcmp",
        "strlen" => "ucrtbase!strlen",
        "strcmp" => "ucrtbase!strcmp",
        "strncmp" => "ucrtbase!strncmp",
        "strcpy" => "ucrtbase!strcpy",
        "snprintf" => "ucrtbase!_snprintf",
        "abort" => "ucrtbase!abort",
        "dlopen" => "kernel32!LoadLibraryW",
        "dlsym" => "kernel32!GetProcAddress",
        "dlclose" => "kernel32!FreeLibrary",
        "pthread_mutex_lock" => "kernel32!AcquireSRWLockExclusive",
        "pthread_mutex_unlock" => "kernel32!ReleaseSRWLockExclusive",
        "clock_gettime" => "kernel32!QueryPerformanceCounter",
        "usleep" => "kernel32!Sleep",
        "__android_log_print" => "droiduin!android_log_print",
        "__android_log_write" => "droiduin!android_log_write",
        _ => return None,
    })
}

/// Splits imported symbol names into `(shimmed_pairs, unshimmed_names)`.
pub fn classify_imports(imports: &[String]) -> (Vec<(String, &'static str)>, Vec<String>) {
    let mut shimmed = Vec::new();
    let mut missing = Vec::new();
    for sym in imports {
        match bionic_ucrt_shim(sym) {
            Some(target) => shimmed.push((sym.clone(), target)),
            None => missing.push(sym.clone()),
        }
    }
    (shimmed, missing)
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ElfSymbols {
    pub exported_jni: Vec<String>,
    pub undefined_imports: Vec<String>,
}

/// Parses `.dynsym` (`SHT_DYNSYM = 11`) section headers from an ELF64 LE shared object.
pub fn parse_elf64_symbols(bytes: &[u8]) -> Result<ElfSymbols, ElfError> {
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
    const SHT_DYNSYM: u32 = 11;
    const SHN_UNDEF: u16 = 0;

    let shoff = read_u64(bytes, 40).ok_or(ElfError::TooShort)? as usize;
    let shentsize = read_u16(bytes, 58).ok_or(ElfError::TooShort)? as usize;
    let shnum = read_u16(bytes, 60).ok_or(ElfError::TooShort)? as usize;
    let mut out = ElfSymbols::default();
    if shoff == 0 || shentsize < 64 || shnum == 0 {
        return Ok(out);
    }

    for i in 0..shnum {
        let base = match shoff.checked_add(i.saturating_mul(shentsize)) {
            Some(b) if b + 64 <= bytes.len() => b,
            _ => break,
        };
        let sh_type = read_u32(bytes, base + 4).unwrap_or(0);
        if sh_type != SHT_DYNSYM {
            continue;
        }
        let sh_offset = read_u64(bytes, base + 24).unwrap_or(0) as usize;
        let sh_size = read_u64(bytes, base + 32).unwrap_or(0) as usize;
        let sh_link = read_u32(bytes, base + 40).unwrap_or(0) as usize;
        let sh_entsize = read_u64(bytes, base + 56).unwrap_or(24) as usize;
        if sh_entsize < 24 || sh_link >= shnum {
            continue;
        }
        let str_sh = match shoff.checked_add(sh_link.saturating_mul(shentsize)) {
            Some(b) if b + 64 <= bytes.len() => b,
            _ => continue,
        };
        let str_off = read_u64(bytes, str_sh + 24).unwrap_or(0) as usize;
        let str_sz = read_u64(bytes, str_sh + 32).unwrap_or(0) as usize;
        let Some(strtab) = bytes.get(str_off..str_off.saturating_add(str_sz).min(bytes.len()))
        else {
            continue;
        };
        let mut cur = sh_offset;
        let end = sh_offset.saturating_add(sh_size).min(bytes.len());
        while cur + 24 <= end {
            let st_name = read_u32(bytes, cur).unwrap_or(0) as usize;
            let st_shndx = read_u16(bytes, cur + 6).unwrap_or(0);
            if st_name > 0
                && let Some(name) = read_cstr(strtab, st_name)
                && !name.is_empty()
            {
                if st_shndx == SHN_UNDEF {
                    out.undefined_imports.push(name);
                } else if name == "JNI_OnLoad" || name.starts_with("Java_") {
                    out.exported_jni.push(name);
                }
            }
            cur += sh_entsize;
        }
    }
    Ok(out)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ElfRela {
    pub offset: u64,
    pub sym_index: u32,
    pub rel_type: u32,
    pub addend: i64,
}

/// Parses `SHT_RELA` (`4`) relocation tables from an ELF64 LE shared object.
#[allow(dead_code)]
pub fn parse_elf64_relas(bytes: &[u8]) -> Result<Vec<ElfRela>, ElfError> {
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
    const SHT_RELA: u32 = 4;
    let shoff = read_u64(bytes, 40).ok_or(ElfError::TooShort)? as usize;
    let shentsize = read_u16(bytes, 58).ok_or(ElfError::TooShort)? as usize;
    let shnum = read_u16(bytes, 60).ok_or(ElfError::TooShort)? as usize;
    let mut relas = Vec::new();
    if shoff == 0 || shentsize < 64 || shnum == 0 {
        return Ok(relas);
    }
    for i in 0..shnum {
        let base = match shoff.checked_add(i.saturating_mul(shentsize)) {
            Some(b) if b + 64 <= bytes.len() => b,
            _ => break,
        };
        if read_u32(bytes, base + 4).unwrap_or(0) != SHT_RELA {
            continue;
        }
        let sh_offset = read_u64(bytes, base + 24).unwrap_or(0) as usize;
        let sh_size = read_u64(bytes, base + 32).unwrap_or(0) as usize;
        let sh_entsize = read_u64(bytes, base + 56).unwrap_or(24) as usize;
        if sh_entsize < 24 {
            continue;
        }
        let mut cur = sh_offset;
        let end = sh_offset.saturating_add(sh_size).min(bytes.len());
        while cur + 24 <= end {
            let offset = read_u64(bytes, cur).unwrap_or(0);
            let info = read_u64(bytes, cur + 8).unwrap_or(0);
            let addend = read_u64(bytes, cur + 16).unwrap_or(0) as i64;
            relas.push(ElfRela {
                offset,
                sym_index: (info >> 32) as u32,
                rel_type: (info & 0xFFFF_FFFF) as u32,
                addend,
            });
            cur += sh_entsize;
        }
    }
    Ok(relas)
}

extern "C" fn bionic_android_log_write(
    prio: i32,
    tag: *const std::ffi::c_char,
    text: *const std::ffi::c_char,
) -> i32 {
    let t = if tag.is_null() {
        "Bionic".to_owned()
    } else {
        unsafe { std::ffi::CStr::from_ptr(tag) }
            .to_string_lossy()
            .into_owned()
    };
    let m = if text.is_null() {
        String::new()
    } else {
        unsafe { std::ffi::CStr::from_ptr(text) }
            .to_string_lossy()
            .into_owned()
    };
    let level = match prio {
        2 => 'V',
        3 => 'D',
        4 => 'I',
        5 => 'W',
        6 => 'E',
        _ => '?',
    };
    println!("{level}/{t}: {m}");
    0
}

extern "C" fn bionic_usleep(usec: u32) -> i32 {
    std::thread::sleep(std::time::Duration::from_micros(usec as u64));
    0
}

extern "C" fn bionic_getpid() -> i32 {
    std::process::id() as i32
}

#[cfg(windows)]
mod win_mem {
    use std::ffi::c_void;

    pub const MEM_COMMIT_RESERVE: u32 = 0x3000;
    pub const MEM_RELEASE: u32 = 0x8000;
    pub const PAGE_EXECUTE_READWRITE: u32 = 0x40;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        pub fn VirtualAlloc(
            lp_address: *mut c_void,
            dw_size: usize,
            fl_allocation_type: u32,
            fl_protect: u32,
        ) -> *mut u8;
        pub fn VirtualFree(lp_address: *mut c_void, dw_size: usize, dw_free_type: u32) -> i32;
        pub fn LoadLibraryA(lp_lib_file_name: *const i8) -> *mut c_void;
        pub fn GetProcAddress(h_module: *mut c_void, lp_proc_name: *const i8) -> *const c_void;
    }

    pub fn resolve_ucrt(name: &str) -> Option<usize> {
        let c_dll = c"ucrtbase.dll";
        let c_sym = std::ffi::CString::new(name).ok()?;
        let module = unsafe { LoadLibraryA(c_dll.as_ptr()) };
        if module.is_null() {
            return None;
        }
        let proc = unsafe { GetProcAddress(module, c_sym.as_ptr()) };
        (!proc.is_null()).then_some(proc as usize)
    }
}

/// Returns a live C-ABI thunk function pointer (or resolved `ucrtbase.dll` address on Windows)
/// for core Android Bionic runtime symbols.
pub fn bionic_thunk_addr(symbol: &str) -> Option<usize> {
    match symbol {
        "__android_log_write" => return Some(bionic_android_log_write as *const () as usize),
        "usleep" => return Some(bionic_usleep as *const () as usize),
        "getpid" => return Some(bionic_getpid as *const () as usize),
        _ => {}
    }
    #[cfg(windows)]
    {
        if matches!(
            symbol,
            "malloc"
                | "free"
                | "calloc"
                | "realloc"
                | "memcpy"
                | "memmove"
                | "memset"
                | "memcmp"
                | "strlen"
                | "strcmp"
                | "strncmp"
                | "strcpy"
                | "snprintf"
                | "abort"
        ) {
            return win_mem::resolve_ucrt(symbol);
        }
    }
    None
}

/// In-memory mapped x86_64 ELF64 shared object with Bionic->UCRT relocations applied.
pub struct LoadedElf {
    base: *mut u8,
    image_size: usize,
    exports: BTreeMap<String, usize>,
    unresolved: Vec<String>,
}

impl LoadedElf {
    pub fn load(bytes: &[u8]) -> Result<Self, ElfError> {
        let info = parse_elf64(bytes)?;
        if info.machine != EM_X86_64 {
            return Err(ElfError::UnsupportedArch(info.machine));
        }

        let phoff = read_u64(bytes, 32).ok_or(ElfError::TooShort)? as usize;
        let phentsize = read_u16(bytes, 54).ok_or(ElfError::TooShort)? as usize;
        let phnum = read_u16(bytes, 56).ok_or(ElfError::TooShort)? as usize;

        let mut segs: Vec<(u64, u64, u64, u64)> = Vec::new();
        for i in 0..phnum {
            let base = phoff
                .checked_add(i.checked_mul(phentsize).ok_or(ElfError::TruncatedTable)?)
                .ok_or(ElfError::TruncatedTable)?;
            let p_type = read_u32(bytes, base).ok_or(ElfError::TruncatedTable)?;
            if p_type != PT_LOAD {
                continue;
            }
            let p_offset = read_u64(bytes, base + 8).ok_or(ElfError::TruncatedTable)?;
            let p_vaddr = read_u64(bytes, base + 16).ok_or(ElfError::TruncatedTable)?;
            let p_filesz = read_u64(bytes, base + 32).ok_or(ElfError::TruncatedTable)?;
            let p_memsz = read_u64(bytes, base + 40).ok_or(ElfError::TruncatedTable)?;
            if p_memsz > 0 {
                segs.push((p_offset, p_vaddr, p_filesz, p_memsz));
            }
        }
        if segs.is_empty() {
            return Err(ElfError::NoLoadSegments);
        }

        let min_vaddr = segs.iter().map(|s| s.1).min().unwrap_or(0);
        let max_vaddr = segs
            .iter()
            .map(|s| s.1.saturating_add(s.3))
            .max()
            .unwrap_or(0);
        let raw_size = usize::try_from(max_vaddr.saturating_sub(min_vaddr))
            .map_err(|_| ElfError::AllocFailed)?;
        let image_size = raw_size.max(4096);

        #[cfg(windows)]
        let base = unsafe {
            win_mem::VirtualAlloc(
                std::ptr::null_mut(),
                image_size,
                win_mem::MEM_COMMIT_RESERVE,
                win_mem::PAGE_EXECUTE_READWRITE,
            )
        };
        #[cfg(not(windows))]
        let base: *mut u8 = std::ptr::null_mut();

        if base.is_null() {
            return Err(ElfError::AllocFailed);
        }

        unsafe {
            std::ptr::write_bytes(base, 0, image_size);
        }
        for &(p_offset, p_vaddr, p_filesz, _p_memsz) in &segs {
            let src_off = p_offset as usize;
            let src_len = p_filesz as usize;
            let dst_off = (p_vaddr - min_vaddr) as usize;
            if let Some(src) = bytes.get(src_off..src_off.saturating_add(src_len))
                && dst_off.saturating_add(src_len) <= image_size
            {
                unsafe {
                    std::ptr::copy_nonoverlapping(src.as_ptr(), base.add(dst_off), src_len);
                }
            }
        }

        // Parse .dynsym table in order so SHT_RELA sym_index maps directly.
        const SHT_DYNSYM: u32 = 11;
        let shoff = read_u64(bytes, 40).unwrap_or(0) as usize;
        let shentsize = read_u16(bytes, 58).unwrap_or(0) as usize;
        let shnum = read_u16(bytes, 60).unwrap_or(0) as usize;
        let mut syms: Vec<(String, u16, u64)> = Vec::new();
        let mut exports = BTreeMap::new();
        if shoff > 0 && shentsize >= 64 {
            for i in 0..shnum {
                let Some(sbase) = shoff.checked_add(i.saturating_mul(shentsize)) else {
                    break;
                };
                if sbase + 64 > bytes.len() {
                    break;
                }
                if read_u32(bytes, sbase + 4).unwrap_or(0) != SHT_DYNSYM {
                    continue;
                }
                let sh_offset = read_u64(bytes, sbase + 24).unwrap_or(0) as usize;
                let sh_size = read_u64(bytes, sbase + 32).unwrap_or(0) as usize;
                let sh_link = read_u32(bytes, sbase + 40).unwrap_or(0) as usize;
                let sh_entsize = read_u64(bytes, sbase + 56).unwrap_or(24) as usize;
                if sh_entsize < 24 || sh_link >= shnum {
                    continue;
                }
                let str_sh = shoff + sh_link * shentsize;
                let str_off = read_u64(bytes, str_sh + 24).unwrap_or(0) as usize;
                let str_sz = read_u64(bytes, str_sh + 32).unwrap_or(0) as usize;
                let Some(strtab) =
                    bytes.get(str_off..str_off.saturating_add(str_sz).min(bytes.len()))
                else {
                    continue;
                };
                let mut cur = sh_offset;
                let end = sh_offset.saturating_add(sh_size).min(bytes.len());
                while cur + 24 <= end {
                    let st_name = read_u32(bytes, cur).unwrap_or(0) as usize;
                    let st_shndx = read_u16(bytes, cur + 6).unwrap_or(0);
                    let st_value = read_u64(bytes, cur + 8).unwrap_or(0);
                    let name = read_cstr(strtab, st_name).unwrap_or_default();
                    if st_shndx != 0 && !name.is_empty() && st_value >= min_vaddr {
                        let addr = (base as usize).wrapping_add((st_value - min_vaddr) as usize);
                        exports.insert(name.clone(), addr);
                    }
                    syms.push((name, st_shndx, st_value));
                    cur += sh_entsize;
                }
            }
        }

        const R_X86_64_64: u32 = 1;
        const R_X86_64_GLOB_DAT: u32 = 6;
        const R_X86_64_JUMP_SLOT: u32 = 7;
        const R_X86_64_RELATIVE: u32 = 8;

        let mut unresolved = Vec::new();
        for rela in parse_elf64_relas(bytes)? {
            if rela.offset < min_vaddr {
                continue;
            }
            let dst_off = (rela.offset - min_vaddr) as usize;
            if dst_off + 8 > image_size {
                continue;
            }
            let val: Option<u64> = match rela.rel_type {
                R_X86_64_RELATIVE => Some(((base as i64).wrapping_add(rela.addend)) as u64),
                R_X86_64_64 | R_X86_64_GLOB_DAT | R_X86_64_JUMP_SLOT => {
                    if let Some((sym_name, _shndx, _st_val)) = syms.get(rela.sym_index as usize) {
                        let resolved = exports
                            .get(sym_name)
                            .copied()
                            .or_else(|| bionic_thunk_addr(sym_name));
                        if let Some(addr) = resolved {
                            Some(((addr as i64).wrapping_add(rela.addend)) as u64)
                        } else {
                            unresolved.push(sym_name.clone());
                            None
                        }
                    } else {
                        None
                    }
                }
                _ => None,
            };
            if let Some(v) = val {
                unsafe {
                    std::ptr::copy_nonoverlapping(v.to_le_bytes().as_ptr(), base.add(dst_off), 8);
                }
            }
        }

        Ok(Self {
            base,
            image_size,
            exports,
            unresolved,
        })
    }

    pub fn symbol_addr(&self, name: &str) -> Option<usize> {
        self.exports.get(name).copied()
    }

    pub fn unresolved(&self) -> &[String] {
        &self.unresolved
    }
}

impl Drop for LoadedElf {
    fn drop(&mut self) {
        if !self.base.is_null() {
            #[cfg(windows)]
            unsafe {
                let _ = win_mem::VirtualFree(
                    self.base.cast(),
                    0,
                    win_mem::MEM_RELEASE,
                );
            }
            self.base = std::ptr::null_mut();
            self.image_size = 0;
        }
    }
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

    #[test]
    fn classifies_bionic_ucrt_shims() {
        let imports = vec![
            "malloc".to_owned(),
            "__android_log_print".to_owned(),
            "custom_vendor_fn".to_owned(),
        ];
        let (shimmed, missing) = classify_imports(&imports);
        assert_eq!(
            shimmed,
            vec![
                ("malloc".to_owned(), "ucrtbase!malloc"),
                ("__android_log_print".to_owned(), "droiduin!android_log_print"),
            ]
        );
        assert_eq!(missing, vec!["custom_vendor_fn".to_owned()]);
        assert_eq!(bionic_ucrt_shim("dlopen"), Some("kernel32!LoadLibraryW"));
        assert_eq!(bionic_ucrt_shim("nonexistent"), None);
        assert!(bionic_thunk_addr("__android_log_write").is_some());
        assert!(bionic_thunk_addr("usleep").is_some());
        assert_eq!(bionic_getpid(), std::process::id() as i32);
    }

    #[cfg(all(windows, target_arch = "x86_64"))]
    #[test]
    fn resolves_live_ucrtbase_symbols() {
        assert!(bionic_thunk_addr("malloc").is_some());
        assert!(bionic_thunk_addr("free").is_some());
        assert!(bionic_thunk_addr("memcpy").is_some());
        assert!(bionic_thunk_addr("strlen").is_some());
        assert!(bionic_thunk_addr("strcmp").is_some());
    }

    #[cfg(all(windows, target_arch = "x86_64"))]
    #[test]
    fn loads_and_executes_x86_64_elf64_in_memory() {
        // Synthetic ELF64 x86_64 shared library layout:
        // 0x000: ELF header (64)
        // 0x040: PT_LOAD (56) covering [0x000..0x400)
        // 0x080: 3 section headers: NULL, .dynsym (link=.dynstr), .dynstr, .rela.dyn (4 total at 0x080..0x180)
        // 0x200: fn answer(): mov eax, 42; ret
        // 0x210: fn call_getpid(): mov rax, [rip + (0x300 - 0x217)]; jmp rax
        // 0x300: GOT slot patched by R_X86_64_GLOB_DAT -> bionic_getpid
        // 0x320: .dynstr
        // 0x360: .dynsym (4 entries * 24 = 96 bytes -> 0x3C0)
        // 0x3C0: .rela.dyn (1 entry * 24 = 24 bytes -> 0x3D8)
        let mut buf = vec![0u8; 0x400];
        buf[0..4].copy_from_slice(b"\x7fELF");
        buf[4] = 2; // ELF64
        buf[5] = 1; // LE
        buf[16..18].copy_from_slice(&3u16.to_le_bytes()); // ET_DYN
        buf[18..20].copy_from_slice(&EM_X86_64.to_le_bytes());
        buf[32..40].copy_from_slice(&64u64.to_le_bytes()); // e_phoff
        buf[40..48].copy_from_slice(&0x80u64.to_le_bytes()); // e_shoff
        buf[54..56].copy_from_slice(&56u16.to_le_bytes()); // e_phentsize
        buf[56..58].copy_from_slice(&1u16.to_le_bytes()); // e_phnum
        buf[58..60].copy_from_slice(&64u16.to_le_bytes()); // e_shentsize
        buf[60..62].copy_from_slice(&4u16.to_le_bytes()); // e_shnum

        // PT_LOAD: offset 0, vaddr 0, filesz 0x400, memsz 0x400
        let ph = 64;
        buf[ph..ph + 4].copy_from_slice(&PT_LOAD.to_le_bytes());
        buf[ph + 32..ph + 40].copy_from_slice(&0x400u64.to_le_bytes());
        buf[ph + 40..ph + 48].copy_from_slice(&0x400u64.to_le_bytes());

        // Code
        buf[0x200..0x206].copy_from_slice(&[0xB8, 0x2A, 0x00, 0x00, 0x00, 0xC3]);
        let disp: i32 = 0x300 - 0x217;
        buf[0x210..0x213].copy_from_slice(&[0x48, 0x8B, 0x05]);
        buf[0x213..0x217].copy_from_slice(&disp.to_le_bytes());
        buf[0x217..0x219].copy_from_slice(&[0xFF, 0xE0]);

        // .dynstr at 0x320
        let dynstr = b"\0answer\0call_getpid\0getpid\0";
        buf[0x320..0x320 + dynstr.len()].copy_from_slice(dynstr);

        // .dynsym at 0x360: [0]=NULL, [1]=answer(0x200), [2]=call_getpid(0x210), [3]=getpid(UNDEF)
        let write_sym = |b: &mut [u8], idx: usize, name_off: u32, shndx: u16, value: u64| {
            let off = 0x360 + idx * 24;
            b[off..off + 4].copy_from_slice(&name_off.to_le_bytes());
            b[off + 6..off + 8].copy_from_slice(&shndx.to_le_bytes());
            b[off + 8..off + 16].copy_from_slice(&value.to_le_bytes());
        };
        write_sym(&mut buf, 1, 1, 1, 0x200);
        write_sym(&mut buf, 2, 8, 1, 0x210);
        write_sym(&mut buf, 3, 20, 0, 0);

        // .rela.dyn at 0x3C0: R_X86_64_GLOB_DAT (6) for sym 3 at offset 0x300
        buf[0x3C0..0x3C8].copy_from_slice(&0x300u64.to_le_bytes());
        let r_info: u64 = (3u64 << 32) | 6u64;
        buf[0x3C8..0x3D0].copy_from_slice(&r_info.to_le_bytes());

        // Section header 1: .dynsym (type 11, offset 0x360, size 96, link 2, entsize 24)
        let s1 = 0x80 + 64;
        buf[s1 + 4..s1 + 8].copy_from_slice(&11u32.to_le_bytes());
        buf[s1 + 24..s1 + 32].copy_from_slice(&0x360u64.to_le_bytes());
        buf[s1 + 32..s1 + 40].copy_from_slice(&96u64.to_le_bytes());
        buf[s1 + 40..s1 + 44].copy_from_slice(&2u32.to_le_bytes());
        buf[s1 + 56..s1 + 64].copy_from_slice(&24u64.to_le_bytes());

        // Section header 2: .dynstr (type 3, offset 0x320, size dynstr.len())
        let s2 = 0x80 + 128;
        buf[s2 + 4..s2 + 8].copy_from_slice(&3u32.to_le_bytes());
        buf[s2 + 24..s2 + 32].copy_from_slice(&0x320u64.to_le_bytes());
        buf[s2 + 32..s2 + 40].copy_from_slice(&(dynstr.len() as u64).to_le_bytes());

        // Section header 3: .rela.dyn (type 4, offset 0x3C0, size 24, entsize 24)
        let s3 = 0x80 + 192;
        buf[s3 + 4..s3 + 8].copy_from_slice(&4u32.to_le_bytes());
        buf[s3 + 24..s3 + 32].copy_from_slice(&0x3C0u64.to_le_bytes());
        buf[s3 + 32..s3 + 40].copy_from_slice(&24u64.to_le_bytes());
        buf[s3 + 56..s3 + 64].copy_from_slice(&24u64.to_le_bytes());

        let loaded = LoadedElf::load(&buf).expect("LoadedElf::load should succeed");
        assert!(loaded.unresolved().is_empty());
        let answer_ptr = loaded.symbol_addr("answer").expect("answer export");
        let getpid_ptr = loaded.symbol_addr("call_getpid").expect("call_getpid export");
        let answer_fn: extern "C" fn() -> i32 = unsafe { std::mem::transmute(answer_ptr) };
        let call_getpid_fn: extern "C" fn() -> i32 = unsafe { std::mem::transmute(getpid_ptr) };
        assert_eq!(answer_fn(), 42);
        assert_eq!(call_getpid_fn(), std::process::id() as i32);
    }
}
