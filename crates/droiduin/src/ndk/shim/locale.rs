//! Bionic's locales: `setlocale` and `newlocale` know only `C` and `C.UTF-8` (under the names
//! ``, `C`, `C.UTF-8`, `en_US.UTF-8` and `POSIX`), where glibc's load the host's: an app's
//! usual `setlocale(LC_ALL, "")` would take the user's decimal comma into every `strtod` and
//! `printf` of the process. `setlocale` changes nothing but the name it reports; the process
//! keeps the locale `crate::jvm` set.
//!
//! Spec reference: bionic `libc/bionic/locale.cpp` @ android-15.0.0_r36.

use std::{
    ffi::{CStr, c_char, c_int, c_void},
    sync::atomic::{AtomicBool, Ordering::Relaxed},
};

unsafe extern "C" {
    #[link_name = "newlocale"]
    fn glibc_newlocale(mask: c_int, name: *const c_char, base: *mut c_void) -> *mut c_void;
}

pub(super) fn lookup(name: &[u8]) -> Option<usize> {
    Some(match name {
        b"setlocale" => setlocale as *const () as usize,
        b"newlocale" => newlocale as *const () as usize,
        _ => return None,
    })
}

/// `LC_IDENTIFICATION`, the last category (the same numbers on bionic and glibc).
const LAST_CATEGORY: c_int = 12;

/// Whether the locale last set is `C.UTF-8`, bionic's at start, rather than `C`.
static UTF8: AtomicBool = AtomicBool::new(true);

/// Whether bionic's locale `name` is `C.UTF-8` (else `C`); `None` for one it lacks.
fn is_utf8(name: &CStr) -> Option<bool> {
    match name.to_bytes() {
        b"" | b"C.UTF-8" | b"en_US.UTF-8" => Some(true),
        b"C" | b"POSIX" => Some(false),
        _ => None,
    }
}

fn set_errno(e: c_int) {
    // SAFETY: the calling thread's errno.
    unsafe { *::libc::__errno_location() = e };
}

/// # Safety
/// `name` is null or a NUL-terminated string.
unsafe extern "C" fn setlocale(category: c_int, name: *const c_char) -> *const c_char {
    if !(0..=LAST_CATEGORY).contains(&category) {
        set_errno(::libc::EINVAL);
        return std::ptr::null();
    }
    if !name.is_null() {
        // SAFETY: per the contract.
        let Some(utf8) = is_utf8(unsafe { CStr::from_ptr(name) }) else {
            set_errno(::libc::ENOENT);
            return std::ptr::null();
        };
        UTF8.store(utf8, Relaxed);
    }
    if UTF8.load(Relaxed) { c"C.UTF-8" } else { c"C" }.as_ptr()
}

/// A glibc `locale_t` of the host's `C.UTF-8` (`C` without it) or `C`.
///
/// # Safety
/// As `newlocale`.
unsafe extern "C" fn newlocale(mask: c_int, name: *const c_char, base: *mut c_void) -> *mut c_void {
    if name.is_null() {
        set_errno(::libc::EINVAL);
        return std::ptr::null_mut();
    }
    // SAFETY: per the contract; the names passed on are C strings.
    unsafe {
        let Some(utf8) = is_utf8(CStr::from_ptr(name)) else {
            set_errno(::libc::ENOENT);
            return std::ptr::null_mut();
        };
        if utf8 {
            let l = glibc_newlocale(mask, c"C.UTF-8".as_ptr(), base);
            if !l.is_null() {
                return l;
            }
        }
        glibc_newlocale(mask, c"C".as_ptr(), base)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_bionic_locales() {
        // SAFETY: C strings; a null base; the locale is freed.
        unsafe {
            let name = |p: *const c_char| (!p.is_null()).then(|| CStr::from_ptr(p));
            assert_eq!(name(setlocale(6, std::ptr::null())), Some(c"C.UTF-8"));
            assert_eq!(name(setlocale(6, c"vi_VN".as_ptr())), None);
            assert_eq!(name(setlocale(13, c"C".as_ptr())), None);
            assert_eq!(name(setlocale(1, c"POSIX".as_ptr())), Some(c"C"));
            assert_eq!(name(setlocale(6, c"".as_ptr())), Some(c"C.UTF-8"));

            let null = std::ptr::null_mut();
            assert!(newlocale(::libc::LC_ALL_MASK, c"de_DE.UTF-8".as_ptr(), null).is_null());
            let l = newlocale(::libc::LC_ALL_MASK, c"en_US.UTF-8".as_ptr(), null);
            assert!(!l.is_null());
            ::libc::freelocale(l.cast());
        }
    }
}
