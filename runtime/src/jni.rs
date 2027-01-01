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
use std::collections::HashMap;
use std::rc::Rc;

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

/// Mangling rules from the JNI specification used in `Java_*` symbol names:
/// `/` becomes `_`, `_` becomes `_1`, `;` becomes `_2`, `[` becomes `_3`,
/// and non-ASCII code units become `_0xxxx`.
pub fn jni_mangle_name(part: &str) -> String {
    let mut out = String::new();
    for ch in part.chars() {
        match ch {
            'a'..='z' | 'A'..='Z' | '0'..='9' => out.push(ch),
            '/' => out.push('_'),
            '_' => out.push_str("_1"),
            ';' => out.push_str("_2"),
            '[' => out.push_str("_3"),
            c if (c as u32) < 0x80 => out.push(c),
            c => {
                let mut buf = [0u16; 2];
                for unit in c.encode_utf16(&mut buf) {
                    out.push_str(&format!("_0{unit:04x}"));
                }
            }
        }
    }
    out
}

/// Short JNI name: `Java_<mangled class>_<mangled method>`. The leading `L`
/// and trailing `;` of a class descriptor are dropped; array and primitive
/// descriptors are mangled directly.
pub fn jni_symbol_base(class_desc: &str, method: &str) -> String {
    let inner = class_desc
        .strip_prefix('L')
        .and_then(|s| s.strip_suffix(';'))
        .unwrap_or(class_desc);
    format!("Java_{}_{}", jni_mangle_name(inner), jni_mangle_name(method))
}

/// Long (overloaded) JNI name: short name plus `__` and the mangled
/// parameter descriptor from `proto`.
pub fn jni_symbol_overloaded(class_desc: &str, method: &str, proto: &str) -> String {
    let params = proto
        .strip_prefix('(')
        .and_then(|p| p.split(')').next())
        .unwrap_or("");
    format!("{}__{}", jni_symbol_base(class_desc, method), jni_mangle_name(params))
}

/// Symbol names to try for a native method, short first then overloaded.
pub fn jni_symbol_candidates(class_desc: &str, method: &str, proto: &str) -> Vec<String> {
    let short = jni_symbol_base(class_desc, method);
    let long = jni_symbol_overloaded(class_desc, method, proto);
    if short == long {
        vec![short]
    } else {
        vec![short, long]
    }
}

/// Slot indices in the standard `JNINativeInterface_` function table from
/// `jni.h` (JNI 1.6, JDK 17 layout: 4 reserved slots, `GetObjectRefType` at
/// 232, `GetModule` at 233). The host env shims and unit tests both use
/// these constants so the table cannot drift from the JNI ABI again.
pub mod jni_table {
    pub const LEN: usize = 240;
    pub const GET_VERSION: usize = 4;
    pub const EXCEPTION_OCCURRED: usize = 15;
    pub const EXCEPTION_CLEAR: usize = 17;
    pub const PUSH_LOCAL_FRAME: usize = 19;
    pub const POP_LOCAL_FRAME: usize = 20;
    pub const NEW_GLOBAL_REF: usize = 21;
    pub const DELETE_GLOBAL_REF: usize = 22;
    pub const DELETE_LOCAL_REF: usize = 23;
    pub const IS_SAME_OBJECT: usize = 24;
    pub const NEW_LOCAL_REF: usize = 25;
    pub const ENSURE_LOCAL_CAPACITY: usize = 26;
    pub const GET_OBJECT_CLASS: usize = 31;
    pub const NEW_STRING_UTF: usize = 167;
    pub const GET_STRING_UTF_LENGTH: usize = 168;
    pub const GET_STRING_UTF_CHARS: usize = 169;
    pub const RELEASE_STRING_UTF_CHARS: usize = 170;
    pub const GET_ARRAY_LENGTH: usize = 171;
    pub const NEW_INT_ARRAY: usize = 179;
    pub const GET_INT_ARRAY_ELEMENTS: usize = 187;
    pub const RELEASE_INT_ARRAY_ELEMENTS: usize = 195;
    pub const GET_INT_ARRAY_REGION: usize = 203;
    pub const SET_INT_ARRAY_REGION: usize = 211;
    pub const REGISTER_NATIVES: usize = 215;
    pub const UNREGISTER_NATIVES: usize = 216;
    pub const GET_JAVA_VM: usize = 219;
    pub const EXCEPTION_CHECK: usize = 228;
}

/// Thread-safe-ish shared table of natives registered by `RegisterNatives`.
pub type NativeRegistry = Rc<RefCell<HashMap<(String, String, String), usize>>>;

/// Create an empty native-method registry for one VM.
pub fn new_native_registry() -> NativeRegistry {
    Rc::new(RefCell::new(HashMap::new()))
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

        /// Raw address of `symbol`, or `None` if it is not exported.
        pub fn symbol_address(&self, symbol: &str) -> Option<usize> {
            self.resolve(symbol).ok().map(|p| p as usize)
        }

        /// Call `JNI_OnLoad(JavaVM*, void*)` with a real `JavaVM*` table so
        /// the library can fetch a `JNIEnv*` and call `RegisterNatives`.
        pub fn call_onload_with_vm(&self, vm: *mut c_void) -> Result<i32, String> {
            type JniOnLoad = unsafe extern "C" fn(*mut c_void, *mut c_void) -> i32;
            let addr = self.resolve("JNI_OnLoad")?;
            let f: JniOnLoad = unsafe { transmute(addr) };
            Ok(unsafe { f(vm, ptr::null_mut()) })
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

    pub fn symbol_address(&self, _symbol: &str) -> Option<usize> {
        None
    }

    pub fn call_onload_with_vm(&self, _vm: *mut std::ffi::c_void) -> Result<i32, String> {
        Err(HOST_LOAD_UNSUPPORTED.to_string())
    }
}

#[cfg(unix)]
mod env {
    use super::NativeRegistry;
    use crate::vm::{alloc_obj, Object, Value};
    use std::cell::{Cell, RefCell};
    use std::ffi::{c_char, c_int, c_void, CStr, CString};
    use std::ptr;
    use std::sync::OnceLock;

    /// Number of entries in `JNINativeInterface_` (JNI 1.6 plus Android
    /// extensions). Indices come from `crate::jni::jni_table`.
    const ENV_TABLE_LEN: usize = super::jni_table::LEN;

    #[derive(Clone)]
    pub enum JniHandle {
        Obj(Value),
        Class(String),
    }

    struct IntArrayBuf {
        ptr: *mut i32,
        buf: Vec<i32>,
        value: Value,
    }

    /// Per-native-call handle table and temporary allocations. All methods
    /// take `&self` and use interior mutability so the C env shims can hold
    /// a shared reference while the VM still owns the value.
    pub struct JniCall {
        handles: RefCell<Vec<Box<JniHandle>>>,
        registry: NativeRegistry,
        strings: RefCell<Vec<CString>>,
        int_arrays: RefCell<Vec<IntArrayBuf>>,
    }

    impl JniCall {
        pub fn new(registry: NativeRegistry) -> Self {
            JniCall {
                handles: RefCell::new(Vec::new()),
                registry,
                strings: RefCell::new(Vec::new()),
                int_arrays: RefCell::new(Vec::new()),
            }
        }

        pub fn push_object(&self, value: Value) -> *mut c_void {
            self.push_handle(JniHandle::Obj(value))
        }

        pub fn push_class(&self, desc: &str) -> *mut c_void {
            self.push_handle(JniHandle::Class(desc.to_string()))
        }

        fn push_handle(&self, handle: JniHandle) -> *mut c_void {
            let b = Box::new(handle);
            let p = &*b as *const JniHandle as *mut c_void;
            self.handles.borrow_mut().push(b);
            p
        }

        pub fn lookup_object(&self, handle: *mut c_void) -> Option<Value> {
            match self.lookup(handle) {
                Some(JniHandle::Obj(v)) => Some(v),
                _ => None,
            }
        }

        fn lookup(&self, handle: *mut c_void) -> Option<JniHandle> {
            if handle.is_null() {
                return None;
            }
            self.handles
                .borrow()
                .iter()
                .find(|h| (&***h as *const JniHandle as *mut c_void) == handle)
                .map(|h| (**h).clone())
        }

        fn add_string(&self, text: String) -> *const c_char {
            let bytes: Vec<u8> = text.into_bytes();
            let cut = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
            match CString::new(&bytes[..cut]) {
                Ok(c) => {
                    let p = c.as_ptr();
                    self.strings.borrow_mut().push(c);
                    p
                }
                Err(_) => ptr::null(),
            }
        }
    }

    thread_local! {
        static CURRENT: Cell<*const JniCall> = const { Cell::new(ptr::null()) };
    }

    fn current<'a>() -> Option<&'a JniCall> {
        let p = CURRENT.with(|c| c.get());
        if p.is_null() {
            None
        } else {
            Some(unsafe { &*p })
        }
    }

    /// Install `call` as the thread-local JNI call context and run `f` with
    /// the JNIEnv table pointer.
    pub fn with_jni_env<R>(call: &JniCall, f: impl FnOnce(*mut c_void) -> R) -> R {
        let prev = CURRENT.with(|c| c.replace(call as *const JniCall));
        let out = f(env_pointer());
        CURRENT.with(|c| c.set(prev));
        out
    }

    fn env_table() -> *const c_void {
        static TABLE: OnceLock<Box<[usize; ENV_TABLE_LEN]>> = OnceLock::new();
        use super::jni_table as idx;
        let t = TABLE.get_or_init(|| {
            let mut t = Box::new([0usize; ENV_TABLE_LEN]);
            t[idx::GET_VERSION] = env_get_version as *const () as usize;
            t[idx::EXCEPTION_OCCURRED] = env_exception_occurred as *const () as usize;
            t[idx::EXCEPTION_CLEAR] = env_exception_clear as *const () as usize;
            t[idx::PUSH_LOCAL_FRAME] = env_push_local_frame as *const () as usize;
            t[idx::POP_LOCAL_FRAME] = env_pop_local_frame as *const () as usize;
            t[idx::NEW_GLOBAL_REF] = env_new_global_ref as *const () as usize;
            t[idx::DELETE_GLOBAL_REF] = env_delete_global_ref as *const () as usize;
            t[idx::DELETE_LOCAL_REF] = env_delete_local_ref as *const () as usize;
            t[idx::IS_SAME_OBJECT] = env_is_same_object as *const () as usize;
            t[idx::NEW_LOCAL_REF] = env_new_local_ref as *const () as usize;
            t[idx::ENSURE_LOCAL_CAPACITY] = env_ensure_local_capacity as *const () as usize;
            t[idx::GET_OBJECT_CLASS] = env_get_object_class as *const () as usize;
            t[idx::NEW_STRING_UTF] = env_new_string_utf as *const () as usize;
            t[idx::GET_STRING_UTF_LENGTH] = env_get_string_utf_length as *const () as usize;
            t[idx::GET_STRING_UTF_CHARS] = env_get_string_utf_chars as *const () as usize;
            t[idx::RELEASE_STRING_UTF_CHARS] = env_release_string_utf_chars as *const () as usize;
            t[idx::GET_ARRAY_LENGTH] = env_get_array_length as *const () as usize;
            t[idx::NEW_INT_ARRAY] = env_new_int_array as *const () as usize;
            t[idx::GET_INT_ARRAY_ELEMENTS] = env_get_int_array_elements as *const () as usize;
            t[idx::RELEASE_INT_ARRAY_ELEMENTS] = env_release_int_array_elements as *const () as usize;
            t[idx::GET_INT_ARRAY_REGION] = env_get_int_array_region as *const () as usize;
            t[idx::SET_INT_ARRAY_REGION] = env_set_int_array_region as *const () as usize;
            t[idx::REGISTER_NATIVES] = env_register_natives as *const () as usize;
            t[idx::UNREGISTER_NATIVES] = env_unregister_natives as *const () as usize;
            t[idx::GET_JAVA_VM] = env_get_java_vm as *const () as usize;
            t[idx::EXCEPTION_CHECK] = env_exception_check as *const () as usize;
            t
        });
        t.as_ptr() as *const c_void
    }

    /// `JNIEnv*` is a pointer to a slot holding the function-table pointer.
    fn env_pointer() -> *mut c_void {
        static SLOT: OnceLock<usize> = OnceLock::new();
        let slot: &usize = SLOT.get_or_init(|| env_table() as usize);
        // The C side dereferences this pointer once to get the table, so the
        // address of the slot (not the table address) is what must be handed
        // out. `*slot` is the table pointer stored inside the slot.
        slot as *const usize as *mut c_void
    }

    fn vm_table() -> *const c_void {
        static TABLE: OnceLock<Box<[usize; 8]>> = OnceLock::new();
        let t = TABLE.get_or_init(|| {
            let mut t = Box::new([0usize; 8]);
            t[3] = vm_destroy as *const () as usize;
            t[4] = vm_attach as *const () as usize;
            t[5] = vm_detach as *const () as usize;
            t[6] = vm_get_env as *const () as usize;
            t[7] = vm_attach as *const () as usize;
            t
        });
        t.as_ptr() as *const c_void
    }

    /// `JavaVM*` is a pointer to a slot holding the invoke-table pointer.
    fn vm_pointer() -> *mut c_void {
        static SLOT: OnceLock<usize> = OnceLock::new();
        let slot: &usize = SLOT.get_or_init(|| vm_table() as usize);
        slot as *const usize as *mut c_void
    }

    /// The `JavaVM*` handed to `JNI_OnLoad`.
    pub fn java_vm_pointer() -> *mut c_void {
        vm_pointer()
    }

    /// Call a raw JNI native address:
    /// `u64 fn(JNIEnv*, jobject, u64, u64, u64, u64, u64, u64)`. Integer and
    /// pointer arguments only; float/double arguments are rejected by the VM.
    ///
    /// # Safety
    /// `addr` must point at code with this calling convention.
    pub unsafe fn call_jni_symbol(addr: usize, env: *mut c_void, thiz: *mut c_void, args: &[u64; 6]) -> u64 {
        type Raw = unsafe extern "C" fn(*mut c_void, *mut c_void, u64, u64, u64, u64, u64, u64) -> u64;
        let f: Raw = std::mem::transmute(addr);
        f(env, thiz, args[0], args[1], args[2], args[3], args[4], args[5])
    }

    /* ---- JNIEnv shims ---- */

    unsafe extern "C" fn env_get_version(_env: *mut c_void) -> c_int {
        0x0001_0006
    }

    unsafe extern "C" fn env_exception_occurred(_env: *mut c_void) -> *mut c_void {
        ptr::null_mut()
    }

    unsafe extern "C" fn env_exception_clear(_env: *mut c_void) {}

    unsafe extern "C" fn env_exception_check(_env: *mut c_void) -> u8 {
        0
    }

    unsafe extern "C" fn env_push_local_frame(_env: *mut c_void, _capacity: c_int) -> c_int {
        0
    }

    unsafe extern "C" fn env_pop_local_frame(_env: *mut c_void, result: *mut c_void) -> *mut c_void {
        result
    }

    unsafe extern "C" fn env_new_global_ref(_env: *mut c_void, obj: *mut c_void) -> *mut c_void {
        let Some(ctx) = current() else { return ptr::null_mut() };
        match ctx.lookup(obj) {
            Some(h) => ctx.push_handle(h),
            None => ptr::null_mut(),
        }
    }

    unsafe extern "C" fn env_delete_global_ref(_env: *mut c_void, _obj: *mut c_void) {}
    unsafe extern "C" fn env_delete_local_ref(_env: *mut c_void, _obj: *mut c_void) {}

    unsafe extern "C" fn env_new_local_ref(_env: *mut c_void, obj: *mut c_void) -> *mut c_void {
        let Some(ctx) = current() else { return ptr::null_mut() };
        match ctx.lookup(obj) {
            Some(h) => ctx.push_handle(h),
            None => ptr::null_mut(),
        }
    }

    unsafe extern "C" fn env_ensure_local_capacity(_env: *mut c_void, _capacity: c_int) -> c_int {
        0
    }

    unsafe extern "C" fn env_is_same_object(_env: *mut c_void, a: *mut c_void, b: *mut c_void) -> u8 {
        if a == b {
            return 1;
        }
        let Some(ctx) = current() else { return 0 };
        match (ctx.lookup(a), ctx.lookup(b)) {
            (Some(JniHandle::Obj(x)), Some(JniHandle::Obj(y))) => match (x, y) {
                (Value::Object(rx), Value::Object(ry)) => (std::rc::Rc::ptr_eq(&rx, &ry)) as u8,
                _ => 1,
            },
            (Some(JniHandle::Class(x)), Some(JniHandle::Class(y))) => (x == y) as u8,
            _ => 0,
        }
    }

    unsafe extern "C" fn env_get_object_class(_env: *mut c_void, obj: *mut c_void) -> *mut c_void {
        let Some(ctx) = current() else { return ptr::null_mut() };
        let desc = match ctx.lookup(obj) {
            Some(JniHandle::Obj(Value::Object(o))) => o.borrow().class.clone(),
            Some(JniHandle::Class(c)) => c,
            _ => return ptr::null_mut(),
        };
        ctx.push_class(&desc)
    }

    unsafe extern "C" fn env_new_string_utf(_env: *mut c_void, chars: *const c_char) -> *mut c_void {
        let Some(ctx) = current() else { return ptr::null_mut() };
        let text = if chars.is_null() {
            String::new()
        } else {
            CStr::from_ptr(chars).to_string_lossy().into_owned()
        };
        let s = alloc_obj(Object {
            class: "Ljava/lang/String;".into(),
            string: Some(text),
            ..Default::default()
        });
        ctx.push_object(s)
    }

    unsafe extern "C" fn env_get_string_utf_length(_env: *mut c_void, handle: *mut c_void) -> c_int {
        let Some(ctx) = current() else { return 0 };
        match ctx.lookup(handle) {
            Some(JniHandle::Obj(Value::Object(o))) => {
                o.borrow().string.as_ref().map(|s| s.len()).unwrap_or(0) as c_int
            }
            _ => 0,
        }
    }

    unsafe extern "C" fn env_get_string_utf_chars(
        _env: *mut c_void,
        handle: *mut c_void,
        _is_copy: *mut u8,
    ) -> *const c_char {
        let Some(ctx) = current() else { return ptr::null() };
        let text = match ctx.lookup(handle) {
            Some(JniHandle::Obj(Value::Object(o))) => o.borrow().string.clone(),
            _ => None,
        };
        match text {
            Some(s) => ctx.add_string(s),
            None => ptr::null(),
        }
    }

    unsafe extern "C" fn env_release_string_utf_chars(
        _env: *mut c_void,
        _handle: *mut c_void,
        _chars: *const c_char,
    ) {
    }

    unsafe extern "C" fn env_get_array_length(_env: *mut c_void, handle: *mut c_void) -> c_int {
        let Some(ctx) = current() else { return 0 };
        match ctx.lookup(handle) {
            Some(JniHandle::Obj(Value::Object(o))) => {
                let ob = o.borrow();
                if let Some(a) = &ob.array {
                    a.len() as c_int
                } else if let Some(s) = &ob.string {
                    s.encode_utf16().count() as c_int
                } else {
                    0
                }
            }
            _ => 0,
        }
    }

    unsafe extern "C" fn env_new_int_array(_env: *mut c_void, len: c_int) -> *mut c_void {
        let Some(ctx) = current() else { return ptr::null_mut() };
        let n = if len < 0 { 0 } else { len as usize };
        let v = alloc_obj(Object {
            class: "[I".into(),
            array: Some(vec![Value::Int(0); n]),
            ..Default::default()
        });
        ctx.push_object(v)
    }

    unsafe extern "C" fn env_get_int_array_elements(
        _env: *mut c_void,
        handle: *mut c_void,
        _is_copy: *mut u8,
    ) -> *mut i32 {
        let Some(ctx) = current() else { return ptr::null_mut() };
        let Some(JniHandle::Obj(value @ Value::Object(_))) = ctx.lookup(handle) else {
            return ptr::null_mut();
        };
        let buf: Vec<i32> = match &value {
            Value::Object(o) => o
                .borrow()
                .array
                .as_ref()
                .map(|a| {
                    a.iter()
                        .map(|v| match v {
                            Value::Int(i) => *i,
                            _ => 0,
                        })
                        .collect()
                })
                .unwrap_or_default(),
            _ => Vec::new(),
        };
        let mut buf = buf;
        let p = buf.as_mut_ptr();
        ctx.int_arrays.borrow_mut().push(IntArrayBuf {
            ptr: p,
            buf,
            value,
        });
        p
    }

    unsafe extern "C" fn env_release_int_array_elements(
        _env: *mut c_void,
        _handle: *mut c_void,
        elems: *mut i32,
        mode: c_int,
    ) {
        let Some(ctx) = current() else { return };
        let mut arrays = ctx.int_arrays.borrow_mut();
        let Some(pos) = arrays.iter().position(|a| a.ptr == elems) else { return };
        let entry = arrays.remove(pos);
        if mode == 2 {
            // JNI_ABORT: discard changes.
            return;
        }
        if let Value::Object(o) = &entry.value {
            if let Some(arr) = o.borrow_mut().array.as_mut() {
                for (i, v) in entry.buf.iter().enumerate() {
                    if let Some(Value::Int(x)) = arr.get_mut(i) {
                        *x = *v;
                    }
                }
            }
        }
    }

    unsafe extern "C" fn env_get_int_array_region(
        _env: *mut c_void,
        handle: *mut c_void,
        start: c_int,
        len: c_int,
        buf: *mut i32,
    ) {
        if buf.is_null() || start < 0 || len < 0 {
            return;
        }
        let Some(ctx) = current() else { return };
        let Some(JniHandle::Obj(Value::Object(o))) = ctx.lookup(handle) else { return };
        let values: Vec<i32> = match o.borrow().array.as_ref() {
            Some(arr) => (0..len as usize)
                .map(|i| match arr.get(start as usize + i) {
                    Some(Value::Int(x)) => *x,
                    _ => 0,
                })
                .collect(),
            None => return,
        };
        for (i, v) in values.into_iter().enumerate() {
            *buf.add(i) = v;
        }
    }

    unsafe extern "C" fn env_set_int_array_region(
        _env: *mut c_void,
        handle: *mut c_void,
        start: c_int,
        len: c_int,
        buf: *const i32,
    ) {
        if buf.is_null() || start < 0 || len < 0 {
            return;
        }
        let Some(ctx) = current() else { return };
        let Some(JniHandle::Obj(Value::Object(o))) = ctx.lookup(handle) else { return };
        let values: Vec<i32> = (0..len as usize).map(|i| *buf.add(i)).collect();
        let mut ob = o.borrow_mut();
        if let Some(arr) = ob.array.as_mut() {
            for (i, v) in values.into_iter().enumerate() {
                if let Some(slot) = arr.get_mut(start as usize + i) {
                    *slot = Value::Int(v);
                }
            }
        }
    }

    #[repr(C)]
    struct JniNativeMethod {
        name: *const c_char,
        signature: *const c_char,
        fn_ptr: *mut c_void,
    }

    unsafe extern "C" fn env_register_natives(
        _env: *mut c_void,
        clazz: *mut c_void,
        methods: *const JniNativeMethod,
        count: c_int,
    ) -> c_int {
        let Some(ctx) = current() else { return -1 };
        let class = match ctx.lookup(clazz) {
            Some(JniHandle::Class(c)) => c,
            Some(JniHandle::Obj(Value::Object(o))) => o.borrow().class.clone(),
            _ => return -1,
        };
        if methods.is_null() || count < 0 {
            return -1;
        }
        let slice = std::slice::from_raw_parts(methods, count as usize);
        let mut reg = ctx.registry.borrow_mut();
        for m in slice {
            if m.name.is_null() || m.signature.is_null() || m.fn_ptr.is_null() {
                continue;
            }
            let name = CStr::from_ptr(m.name).to_string_lossy().into_owned();
            let sig = CStr::from_ptr(m.signature).to_string_lossy().into_owned();
            reg.insert((class.clone(), name, sig), m.fn_ptr as usize);
        }
        0
    }

    unsafe extern "C" fn env_unregister_natives(_env: *mut c_void, clazz: *mut c_void) -> c_int {
        let Some(ctx) = current() else { return -1 };
        let class = match ctx.lookup(clazz) {
            Some(JniHandle::Class(c)) => c,
            Some(JniHandle::Obj(Value::Object(o))) => o.borrow().class.clone(),
            _ => return -1,
        };
        ctx.registry.borrow_mut().retain(|(c, _, _), _| *c != class);
        0
    }

    unsafe extern "C" fn env_get_java_vm(_env: *mut c_void, out: *mut *mut c_void) -> c_int {
        if !out.is_null() {
            *out = vm_pointer();
        }
        0
    }

    /* ---- JavaVM shims ---- */

    unsafe extern "C" fn vm_destroy(_vm: *mut c_void) -> c_int {
        0
    }

    unsafe extern "C" fn vm_attach(_vm: *mut c_void, out: *mut *mut c_void, _args: *mut c_void) -> c_int {
        if !out.is_null() {
            *out = env_pointer();
        }
        0
    }

    unsafe extern "C" fn vm_detach(_vm: *mut c_void) -> c_int {
        0
    }

    unsafe extern "C" fn vm_get_env(_vm: *mut c_void, out: *mut *mut c_void, _version: c_int) -> c_int {
        if !out.is_null() {
            *out = env_pointer();
        }
        0
    }
}

#[cfg(unix)]
pub use env::{call_jni_symbol, java_vm_pointer, with_jni_env, JniCall};
