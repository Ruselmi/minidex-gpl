// SPDX-License-Identifier: GPL-3.0-or-later
//! JNI-facing helpers: ELF symbol metadata, JNI symbol lookup on packaged
//! shared libraries, a registry of libraries "loaded" by System.load*, and
//! host-side dynamic loading via `dlopen` for env-free JNI natives.
//!
//! `parse_elf_symbols` reads the section headers of a little-endian
//! ELF32/ELF64 image, walks `.symtab` and `.dynsym`, and reports the
//! defined function symbols (plus any `JNI_OnLoad` / `Java_*` names even if
//! their type is unusual), sorted by name. `System.loadLibrary`/`System.load`
//! in `natives_java.rs` use the loaded-library registry below to record
//! validated library names. On Unix hosts `HostLibrary` loads a real shared
//! object with `dlopen` and invokes simple env-free JNI entry points
//! (`jint (JNIEnv*, jobject, jint, jint)` and `JNI_OnLoad`); on other hosts
//! `HostLibrary::load` returns an error.

use crate::apk::Apk;
use std::cell::RefCell;

#[derive(Clone, Debug, PartialEq)]
pub struct ElfSymbol {
    pub name: String,
    pub value: u64,
    pub size: u64,
}

const SHT_SYMTAB: u32 = 2;
const SHT_STRTAB: u32 = 3;
const SHT_DYNSYM: u32 = 11;
const STT_FUNC: u8 = 2;

fn u16_at(bytes: &[u8], off: usize) -> Result<u16, String> {
    bytes
        .get(off..off + 2)
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .ok_or_else(|| format!("truncated ELF at offset {off}"))
}

fn u32_at(bytes: &[u8], off: usize) -> Result<u32, String> {
    bytes
        .get(off..off + 4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .ok_or_else(|| format!("truncated ELF at offset {off}"))
}

fn u64_at(bytes: &[u8], off: usize) -> Result<u64, String> {
    bytes
        .get(off..off + 8)
        .map(|b| u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))
        .ok_or_else(|| format!("truncated ELF at offset {off}"))
}

struct SectionHeader {
    sh_type: u32,
    offset: u64,
    size: u64,
    link: u32,
    entsize: u64,
}

fn section_slice<'a>(bytes: &'a [u8], sec: &SectionHeader, what: &str) -> Result<&'a [u8], String> {
    let end = sec
        .offset
        .checked_add(sec.size)
        .ok_or_else(|| format!("{what} out of range"))?;
    if end > bytes.len() as u64 {
        return Err(format!("{what} out of range"));
    }
    Ok(&bytes[sec.offset as usize..end as usize])
}

fn read_cstr(strtab: &[u8], off: usize) -> Result<&str, String> {
    if off >= strtab.len() {
        return Err(format!("symbol name offset {off} out of range"));
    }
    let rest = &strtab[off..];
    let len = rest
        .iter()
        .position(|&b| b == 0)
        .ok_or_else(|| "unterminated symbol name".to_string())?;
    Ok(std::str::from_utf8(&rest[..len]).unwrap_or(""))
}

fn is_jni_name(name: &str) -> bool {
    name == "JNI_OnLoad" || name.starts_with("Java_")
}

fn collect_symbols(
    strtab: &[u8],
    symtab: &[u8],
    entsize: usize,
    is64: bool,
    out: &mut Vec<ElfSymbol>,
) -> Result<(), String> {
    let min_entsize = if is64 { 24 } else { 16 };
    if entsize < min_entsize {
        return Err(format!("invalid symbol entry size: {entsize}"));
    }
    if symtab.len() % entsize != 0 {
        return Err(format!(
            "symbol table size {} is not a multiple of entry size {entsize}",
            symtab.len()
        ));
    }
    for entry in symtab.chunks_exact(entsize) {
        let st_name = u32_at(entry, 0)? as usize;
        if st_name == 0 {
            continue;
        }
        let name = read_cstr(strtab, st_name)?;
        if name.is_empty() {
            continue;
        }
        let (st_info, st_shndx, st_value, st_size) = if is64 {
            (
                entry[4],
                u16::from_le_bytes([entry[6], entry[7]]),
                u64_at(entry, 8)?,
                u64_at(entry, 16)?,
            )
        } else {
            (
                entry[12],
                u16::from_le_bytes([entry[14], entry[15]]),
                u32_at(entry, 4)? as u64,
                u32_at(entry, 8)? as u64,
            )
        };
        // SHN_UNDEF: imported symbol, not defined by this library.
        if st_shndx == 0 {
            continue;
        }
        let sym_type = st_info & 0xf;
        if sym_type != STT_FUNC && !is_jni_name(name) {
            continue;
        }
        out.push(ElfSymbol {
            name: name.to_string(),
            value: st_value,
            size: st_size,
        });
    }
    Ok(())
}

/// Parse the defined function symbols of a little-endian ELF32/ELF64 image
/// from its `.symtab` and `.dynsym` sections. Symbols are deduplicated
/// (same name/value/size in both tables appears once) and sorted by name,
/// then value. An ELF with no section headers yields an empty list; a
/// malformed image returns an error.
pub fn parse_elf_symbols(bytes: &[u8]) -> Result<Vec<ElfSymbol>, String> {
    if bytes.len() < 16 {
        return Err("truncated ELF identification".to_string());
    }
    if bytes[0..4] != *b"\x7fELF" {
        return Err("not an ELF file".to_string());
    }
    let is64 = match bytes[4] {
        1 => false,
        2 => true,
        other => return Err(format!("unsupported ELF class: {other}")),
    };
    if bytes[5] != 1 {
        return Err(format!("unsupported ELF data encoding: {}", bytes[5]));
    }
    let ehsize = if is64 { 64 } else { 52 };
    if bytes.len() < ehsize {
        return Err("truncated ELF header".to_string());
    }
    let (shoff, shentsize, shnum) = if is64 {
        (
            u64_at(bytes, 40)?,
            u16_at(bytes, 58)? as usize,
            u16_at(bytes, 60)? as usize,
        )
    } else {
        (
            u32_at(bytes, 32)? as u64,
            u16_at(bytes, 46)? as usize,
            u16_at(bytes, 48)? as usize,
        )
    };
    if shoff == 0 || shnum == 0 {
        return Ok(Vec::new());
    }
    let sh_min = if is64 { 64 } else { 40 };
    if shentsize < sh_min {
        return Err(format!("invalid section header entry size: {shentsize}"));
    }
    let table_end = shoff
        .checked_add((shnum as u64).saturating_mul(shentsize as u64))
        .ok_or_else(|| "section header table out of range".to_string())?;
    if table_end > bytes.len() as u64 {
        return Err("section header table out of range".to_string());
    }
    let mut sections = Vec::with_capacity(shnum);
    for i in 0..shnum {
        let base = shoff as usize + i * shentsize;
        let sec = if is64 {
            SectionHeader {
                sh_type: u32_at(bytes, base + 4)?,
                offset: u64_at(bytes, base + 24)?,
                size: u64_at(bytes, base + 32)?,
                link: u32_at(bytes, base + 40)?,
                entsize: u64_at(bytes, base + 56)?,
            }
        } else {
            SectionHeader {
                sh_type: u32_at(bytes, base + 4)?,
                offset: u32_at(bytes, base + 16)? as u64,
                size: u32_at(bytes, base + 20)? as u64,
                link: u32_at(bytes, base + 24)?,
                entsize: u32_at(bytes, base + 36)? as u64,
            }
        };
        sections.push(sec);
    }
    let mut out = Vec::new();
    for (i, sec) in sections.iter().enumerate() {
        if sec.sh_type != SHT_SYMTAB && sec.sh_type != SHT_DYNSYM {
            continue;
        }
        let link = sec.link as usize;
        let strtab_sec = sections
            .get(link)
            .ok_or_else(|| format!("symbol table section {i} has invalid string table link {link}"))?;
        if strtab_sec.sh_type != SHT_STRTAB {
            return Err(format!(
                "symbol table section {i} links to non-string-table section {link}"
            ));
        }
        let strtab = section_slice(bytes, strtab_sec, "string table")?;
        let symtab = section_slice(bytes, sec, "symbol table")?;
        let default_entsize = if is64 { 24 } else { 16 };
        let entsize = if sec.entsize == 0 {
            default_entsize
        } else {
            sec.entsize as usize
        };
        collect_symbols(strtab, symtab, entsize, is64, &mut out)?;
    }
    out.sort_by(|a, b| {
        a.name
            .cmp(&b.name)
            .then(a.value.cmp(&b.value))
            .then(a.size.cmp(&b.size))
    });
    out.dedup();
    Ok(out)
}

/// Read `lib/<abi>/<name>` from the APK's zip and return its parsed function
/// symbols. The entry must be listed by `Apk::native_libs`.
pub fn native_lib_symbols(apk: &Apk, abi: &str, name: &str) -> Result<Vec<ElfSymbol>, String> {
    let entry = apk
        .native_libs()
        .into_iter()
        .find(|(a, path)| a == abi && path.rsplit('/').next() == Some(name))
        .map(|(_, path)| path)
        .ok_or_else(|| format!("native lib not found: lib/{abi}/{name}"))?;
    let bytes = apk.read(&entry)?;
    parse_elf_symbols(&bytes).map_err(|e| format!("invalid ELF library {entry}: {e}"))
}

thread_local! {
    static LOADED_LIBS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// Record a library validated by `System.loadLibrary` (the requested short
/// name, e.g. `jni_demo`) or `System.load` (the absolute path). Re-loading
/// an already recorded library is a no-op.
pub(crate) fn record_loaded_lib(name: &str) {
    LOADED_LIBS.with(|libs| {
        let mut libs = libs.borrow_mut();
        if !libs.iter().any(|l| l == name) {
            libs.push(name.to_string());
        }
    });
}

/// Libraries "loaded" on this thread, in load order.
pub fn loaded_libs() -> Vec<String> {
    LOADED_LIBS.with(|libs| libs.borrow().clone())
}

/// Forget every recorded library on this thread (for test isolation).
pub fn clear_loaded_libs() {
    LOADED_LIBS.with(|libs| libs.borrow_mut().clear());
}

/// A shared library loaded on the host with `dlopen`.
///
/// Only Unix hosts (Linux, Android, macOS) can load libraries; on other
/// platforms every operation returns a clear `Err(String)`. The library is
/// unloaded with `dlclose` when this value is dropped.
#[cfg(unix)]
#[derive(Debug)]
pub struct HostLibrary {
    handle: *mut std::ffi::c_void,
}

#[cfg(not(unix))]
#[derive(Debug)]
pub struct HostLibrary {
    _private: (),
}

#[cfg(not(unix))]
const HOST_LOAD_UNSUPPORTED: &str =
    "host dynamic loading is only supported on unix hosts (dlopen unavailable)";

#[cfg(unix)]
mod host_dl {
    use super::HostLibrary;
    use std::ffi::{c_char, c_int, c_void, CStr, CString};
    use std::mem::transmute;
    use std::ptr;

    const RTLD_NOW: c_int = 2;

    extern "C" {
        fn dlopen(filename: *const c_char, flags: c_int) -> *mut c_void;
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
        fn dlclose(handle: *mut c_void) -> c_int;
        fn dlerror() -> *const c_char;
    }

    fn last_dl_error() -> String {
        let msg = unsafe { dlerror() };
        if msg.is_null() {
            "unknown dynamic loader error".to_string()
        } else {
            unsafe { CStr::from_ptr(msg) }
                .to_string_lossy()
                .into_owned()
        }
    }

    impl HostLibrary {
        /// Load a shared object from `path` with `RTLD_NOW`.
        pub fn load(path: &str) -> Result<Self, String> {
            let cpath = CString::new(path)
                .map_err(|_| format!("library path contains NUL byte: {path:?}"))?;
            let handle = unsafe { dlopen(cpath.as_ptr(), RTLD_NOW) };
            if handle.is_null() {
                return Err(format!("dlopen failed for {path}: {}", last_dl_error()));
            }
            Ok(HostLibrary { handle })
        }

        /// Whether `name` resolves to an address in the loaded library.
        pub fn symbol_exists(&self, name: &str) -> bool {
            let Ok(cname) = CString::new(name) else {
                return false;
            };
            !unsafe { dlsym(self.handle, cname.as_ptr()) }.is_null()
        }

        fn resolve(&self, symbol: &str) -> Result<*mut c_void, String> {
            let cname = CString::new(symbol)
                .map_err(|_| format!("symbol name contains NUL byte: {symbol:?}"))?;
            unsafe { dlerror() };
            let addr = unsafe { dlsym(self.handle, cname.as_ptr()) };
            if addr.is_null() {
                Err(format!("symbol not found: {symbol}"))
            } else {
                Ok(addr)
            }
        }

        /// Call a JNI native with signature
        /// `jint fn(JNIEnv*, jobject, jint, jint)` passing null `env` and
        /// `jobject`; suitable for env-free natives such as
        /// `Java_example_Probe_add`.
        pub fn call_jni_int_i_ii(&self, symbol: &str, a: i32, b: i32) -> Result<i32, String> {
            type JniIntIii = unsafe extern "C" fn(*mut c_void, *mut c_void, i32, i32) -> i32;
            let addr = self.resolve(symbol)?;
            let f: JniIntIii = unsafe { transmute(addr) };
            Ok(unsafe { f(ptr::null_mut(), ptr::null_mut(), a, b) })
        }

        /// Call `JNI_OnLoad(JavaVM*, void*)` passing null arguments.
        pub fn call_onload(&self) -> Result<i32, String> {
            type JniOnLoad = unsafe extern "C" fn(*mut c_void, *mut c_void) -> i32;
            let addr = self.resolve("JNI_OnLoad")?;
            let f: JniOnLoad = unsafe { transmute(addr) };
            Ok(unsafe { f(ptr::null_mut(), ptr::null_mut()) })
        }
    }

    impl Drop for HostLibrary {
        fn drop(&mut self) {
            unsafe {
                dlclose(self.handle);
            }
        }
    }
}

#[cfg(not(unix))]
impl HostLibrary {
    pub fn load(_path: &str) -> Result<Self, String> {
        Err(HOST_LOAD_UNSUPPORTED.to_string())
    }

    pub fn symbol_exists(&self, _name: &str) -> bool {
        false
    }

    pub fn call_jni_int_i_ii(&self, _symbol: &str, _a: i32, _b: i32) -> Result<i32, String> {
        Err(HOST_LOAD_UNSUPPORTED.to_string())
    }

    pub fn call_onload(&self) -> Result<i32, String> {
        Err(HOST_LOAD_UNSUPPORTED.to_string())
    }
}
