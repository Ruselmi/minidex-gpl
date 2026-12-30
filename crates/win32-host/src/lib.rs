//! Windows presentation host library for Droiduin (stage 2 of the Windows port).
//!
//! Exposes [`WindowConfig`], [`HostEvent`], and [`HostWindow`] so `crates/droiduin`'s
//! display layer can open a native Win32 window per Android app, receive normalized
//! input/resize/close events, and present BGRA framebuffers without external crate
//! dependencies.

use std::io;

/// Configuration for creating a [`HostWindow`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowConfig {
    pub title: String,
    pub width: i32,
    pub height: i32,
}

impl Default for WindowConfig {
    fn default() -> Self {
        Self {
            title: "Droiduin (Windows port, stage 2)".to_owned(),
            width: 405,
            height: 720,
        }
    }
}

/// Mouse button reported by [`HostEvent::MouseButton`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerButton {
    Left,
    Right,
    Middle,
    Other(u32),
}

/// Normalized host window events aligned with `crates/droiduin/src/display/event.rs`.
#[derive(Debug, Clone, PartialEq)]
pub enum HostEvent {
    Resize {
        width: u32,
        height: u32,
    },
    Close,
    Key {
        vk: u32,
        pressed: bool,
    },
    Char {
        ch: char,
    },
    MouseMove {
        x: i32,
        y: i32,
    },
    MouseButton {
        button: PointerButton,
        pressed: bool,
        x: i32,
        y: i32,
    },
    Wheel {
        delta_y: i32,
    },
    Pointer {
        id: u32,
        pressed: bool,
        x: i32,
        y: i32,
    },
}

/// Validates that `pixels` holds a tightly packed 32-bit BGRA framebuffer of `width × height`.
pub fn validate_bgra_buffer(pixels: &[u8], width: u32, height: u32) -> io::Result<()> {
    if width == 0 || height == 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "framebuffer dimensions must be non-zero",
        ));
    }
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "framebuffer size overflow")
        })?;
    if pixels.len() != expected {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "expected {expected} BGRA bytes for {width}x{height}, got {}",
                pixels.len()
            ),
        ));
    }
    Ok(())
}

#[cfg(windows)]
mod imp {
    use super::{HostEvent, PointerButton, WindowConfig, validate_bgra_buffer};
    use std::cell::RefCell;
    use std::ffi::c_void;
    use std::io;
    use std::ptr::{null, null_mut};
    use std::sync::Once;

    type Hwnd = *mut c_void;
    type Hinstance = *mut c_void;
    type Hdc = *mut c_void;
    type Wparam = usize;
    type Lparam = isize;
    type Lresult = isize;

    const WS_OVERLAPPEDWINDOW: u32 = 0x00CF_0000;
    const WS_VISIBLE: u32 = 0x1000_0000;
    const CW_USEDEFAULT: i32 = i32::MIN;
    const WM_DESTROY: u32 = 0x0002;
    const WM_SIZE: u32 = 0x0005;
    const WM_CLOSE: u32 = 0x0010;
    const WM_KEYDOWN: u32 = 0x0100;
    const WM_KEYUP: u32 = 0x0101;
    const WM_CHAR: u32 = 0x0102;
    const WM_IME_CHAR: u32 = 0x0286;
    const WM_MOUSEMOVE: u32 = 0x0200;
    const WM_LBUTTONDOWN: u32 = 0x0201;
    const WM_LBUTTONUP: u32 = 0x0202;
    const WM_RBUTTONDOWN: u32 = 0x0204;
    const WM_RBUTTONUP: u32 = 0x0205;
    const WM_MBUTTONDOWN: u32 = 0x0207;
    const WM_MBUTTONUP: u32 = 0x0208;
    const WM_MOUSEWHEEL: u32 = 0x020A;
    const WM_POINTERDOWN: u32 = 0x0246;
    const WM_POINTERUP: u32 = 0x0247;
    const PM_REMOVE: u32 = 0x0001;
    const IDC_ARROW: *const u16 = 32512 as *const u16;
    const SRCCOPY: u32 = 0x00CC_0020;
    const DIB_RGB_COLORS: u32 = 0;
    const CF_UNICODETEXT: u32 = 13;
    const GMEM_MOVEABLE: u32 = 0x0002;

    #[repr(C)]
    struct WndClassW {
        style: u32,
        lpfn_wnd_proc: Option<unsafe extern "system" fn(Hwnd, u32, Wparam, Lparam) -> Lresult>,
        cb_cls_extra: i32,
        cb_wnd_extra: i32,
        h_instance: Hinstance,
        h_icon: *mut c_void,
        h_cursor: *mut c_void,
        hbr_background: *mut c_void,
        lpsz_menu_name: *const u16,
        lpsz_class_name: *const u16,
    }

    #[repr(C)]
    struct Msg {
        hwnd: Hwnd,
        message: u32,
        w_param: Wparam,
        l_param: Lparam,
        time: u32,
        pt_x: i32,
        pt_y: i32,
        l_private: u32,
    }

    #[repr(C)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[repr(C)]
    struct BitmapInfoHeader {
        bi_size: u32,
        bi_width: i32,
        bi_height: i32,
        bi_planes: u16,
        bi_bit_count: u16,
        bi_compression: u32,
        bi_size_image: u32,
        bi_x_pels_per_meter: i32,
        bi_y_pels_per_meter: i32,
        bi_clr_used: u32,
        bi_clr_important: u32,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn RegisterClassW(class: *const WndClassW) -> u16;
        fn CreateWindowExW(
            ex_style: u32,
            class_name: *const u16,
            window_name: *const u16,
            style: u32,
            x: i32,
            y: i32,
            width: i32,
            height: i32,
            parent: Hwnd,
            menu: *mut c_void,
            instance: Hinstance,
            param: *mut c_void,
        ) -> Hwnd;
        fn DestroyWindow(hwnd: Hwnd) -> i32;
        fn DefWindowProcW(hwnd: Hwnd, msg: u32, w: Wparam, l: Lparam) -> Lresult;
        fn PeekMessageW(msg: *mut Msg, hwnd: Hwnd, min: u32, max: u32, remove: u32) -> i32;
        fn TranslateMessage(msg: *const Msg) -> i32;
        fn DispatchMessageW(msg: *const Msg) -> Lresult;
        fn GetClientRect(hwnd: Hwnd, rect: *mut Rect) -> i32;
        fn GetDC(hwnd: Hwnd) -> Hdc;
        fn ReleaseDC(hwnd: Hwnd, hdc: Hdc) -> i32;
        fn LoadCursorW(instance: Hinstance, name: *const u16) -> *mut c_void;
        fn EnableMouseInPointer(enable: i32) -> i32;
        fn GetDpiForWindow(hwnd: Hwnd) -> u32;
        fn OpenClipboard(hwnd_new_owner: Hwnd) -> i32;
        fn CloseClipboard() -> i32;
        fn EmptyClipboard() -> i32;
        fn GetClipboardData(format: u32) -> *mut c_void;
        fn SetClipboardData(format: u32, mem: *mut c_void) -> *mut c_void;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleW(name: *const u16) -> Hinstance;
        fn GlobalAlloc(flags: u32, bytes: usize) -> *mut c_void;
        fn GlobalLock(mem: *mut c_void) -> *mut c_void;
        fn GlobalUnlock(mem: *mut c_void) -> i32;
        fn GlobalFree(mem: *mut c_void) -> *mut c_void;
    }

    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn StretchDIBits(
            hdc: Hdc,
            x_dest: i32,
            y_dest: i32,
            dest_width: i32,
            dest_height: i32,
            x_src: i32,
            y_src: i32,
            src_width: i32,
            src_height: i32,
            bits: *const c_void,
            lpbmi: *const BitmapInfoHeader,
            usage: u32,
            rop: u32,
        ) -> i32;
    }

    thread_local! {
        static EVENTS: RefCell<Vec<HostEvent>> = const { RefCell::new(Vec::new()) };
    }

    static REGISTER: Once = Once::new();
    const CLASS_NAME: &str = "DroiduinAppWindow";

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    fn lo_word(v: Lparam) -> i32 {
        (v & 0xFFFF) as i16 as i32
    }

    fn hi_word(v: Lparam) -> i32 {
        ((v >> 16) & 0xFFFF) as i16 as i32
    }

    fn push_event(event: HostEvent) {
        EVENTS.with(|q| q.borrow_mut().push(event));
    }

    unsafe extern "system" fn wnd_proc(hwnd: Hwnd, msg: u32, w: Wparam, l: Lparam) -> Lresult {
        match msg {
            WM_SIZE => {
                let width = (l & 0xFFFF) as u32;
                let height = ((l >> 16) & 0xFFFF) as u32;
                push_event(HostEvent::Resize { width, height });
                0
            }
            WM_KEYDOWN | WM_KEYUP => {
                push_event(HostEvent::Key {
                    vk: w as u32,
                    pressed: msg == WM_KEYDOWN,
                });
                0
            }
            WM_CHAR | WM_IME_CHAR => {
                if let Some(ch) = char::from_u32(w as u32) {
                    push_event(HostEvent::Char { ch });
                }
                0
            }
            WM_MOUSEMOVE => {
                push_event(HostEvent::MouseMove {
                    x: lo_word(l),
                    y: hi_word(l),
                });
                0
            }
            WM_LBUTTONDOWN | WM_LBUTTONUP => {
                push_event(HostEvent::MouseButton {
                    button: PointerButton::Left,
                    pressed: msg == WM_LBUTTONDOWN,
                    x: lo_word(l),
                    y: hi_word(l),
                });
                0
            }
            WM_RBUTTONDOWN | WM_RBUTTONUP => {
                push_event(HostEvent::MouseButton {
                    button: PointerButton::Right,
                    pressed: msg == WM_RBUTTONDOWN,
                    x: lo_word(l),
                    y: hi_word(l),
                });
                0
            }
            WM_MBUTTONDOWN | WM_MBUTTONUP => {
                push_event(HostEvent::MouseButton {
                    button: PointerButton::Middle,
                    pressed: msg == WM_MBUTTONDOWN,
                    x: lo_word(l),
                    y: hi_word(l),
                });
                0
            }
            WM_MOUSEWHEEL => {
                push_event(HostEvent::Wheel {
                    delta_y: hi_word(w as Lparam),
                });
                0
            }
            WM_POINTERDOWN | WM_POINTERUP => {
                push_event(HostEvent::Pointer {
                    id: (w & 0xFFFF) as u32,
                    pressed: msg == WM_POINTERDOWN,
                    x: lo_word(l),
                    y: hi_word(l),
                });
                0
            }
            WM_CLOSE | WM_DESTROY => {
                push_event(HostEvent::Close);
                0
            }
            _ => unsafe { DefWindowProcW(hwnd, msg, w, l) },
        }
    }

    pub struct HostWindow {
        hwnd: Hwnd,
    }

    impl HostWindow {
        pub fn create(config: WindowConfig) -> io::Result<Self> {
            let instance = unsafe { GetModuleHandleW(null()) };
            let class_name = wide(CLASS_NAME);
            let mut reg_err = None;
            REGISTER.call_once(|| {
                let class = WndClassW {
                    style: 0,
                    lpfn_wnd_proc: Some(wnd_proc),
                    cb_cls_extra: 0,
                    cb_wnd_extra: 0,
                    h_instance: instance,
                    h_icon: null_mut(),
                    h_cursor: unsafe { LoadCursorW(null_mut(), IDC_ARROW) },
                    hbr_background: null_mut(),
                    lpsz_menu_name: null(),
                    lpsz_class_name: class_name.as_ptr(),
                };
                if unsafe { RegisterClassW(&class) } == 0 {
                    reg_err = Some(io::Error::last_os_error());
                }
                unsafe { EnableMouseInPointer(1) };
            });
            if let Some(err) = reg_err {
                return Err(err);
            }
            let title = wide(&config.title);
            let hwnd = unsafe {
                CreateWindowExW(
                    0,
                    class_name.as_ptr(),
                    title.as_ptr(),
                    WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                    CW_USEDEFAULT,
                    CW_USEDEFAULT,
                    config.width.max(1),
                    config.height.max(1),
                    null_mut(),
                    null_mut(),
                    instance,
                    null_mut(),
                )
            };
            if hwnd.is_null() {
                return Err(io::Error::last_os_error());
            }
            Ok(Self { hwnd })
        }

        pub fn poll_events(&mut self) -> Vec<HostEvent> {
            unsafe {
                let mut msg: Msg = std::mem::zeroed();
                while PeekMessageW(&mut msg, self.hwnd, 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            EVENTS.with(|q| std::mem::take(&mut *q.borrow_mut()))
        }

        pub fn present_bgra(&self, pixels: &[u8], width: u32, height: u32) -> io::Result<()> {
            validate_bgra_buffer(pixels, width, height)?;
            let (dst_w, dst_h) = self.client_size();
            let hdc = unsafe { GetDC(self.hwnd) };
            if hdc.is_null() {
                return Err(io::Error::last_os_error());
            }
            let bmi = BitmapInfoHeader {
                bi_size: std::mem::size_of::<BitmapInfoHeader>() as u32,
                bi_width: width as i32,
                bi_height: -(height as i32), // top-down
                bi_planes: 1,
                bi_bit_count: 32,
                bi_compression: 0, // BI_RGB
                bi_size_image: 0,
                bi_x_pels_per_meter: 0,
                bi_y_pels_per_meter: 0,
                bi_clr_used: 0,
                bi_clr_important: 0,
            };
            let copied = unsafe {
                StretchDIBits(
                    hdc,
                    0,
                    0,
                    dst_w.max(1) as i32,
                    dst_h.max(1) as i32,
                    0,
                    0,
                    width as i32,
                    height as i32,
                    pixels.as_ptr() as *const c_void,
                    &bmi,
                    DIB_RGB_COLORS,
                    SRCCOPY,
                )
            };
            unsafe { ReleaseDC(self.hwnd, hdc) };
            if copied == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        }

        pub fn hwnd(&self) -> usize {
            self.hwnd as usize
        }

        pub fn dpi_scale(&self) -> f32 {
            let dpi = unsafe { GetDpiForWindow(self.hwnd) };
            if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 }
        }

        pub fn client_size(&self) -> (u32, u32) {
            let mut rect = Rect {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            unsafe { GetClientRect(self.hwnd, &mut rect) };
            (rect.right.max(1) as u32, rect.bottom.max(1) as u32)
        }
    }

    impl Drop for HostWindow {
        fn drop(&mut self) {
            if !self.hwnd.is_null() {
                unsafe { DestroyWindow(self.hwnd) };
                self.hwnd = null_mut();
            }
        }
    }

    pub fn clipboard_get_text() -> Option<String> {
        unsafe {
            if OpenClipboard(null_mut()) == 0 {
                return None;
            }
            let handle = GetClipboardData(CF_UNICODETEXT);
            let result = if handle.is_null() {
                None
            } else {
                let ptr = GlobalLock(handle) as *const u16;
                if ptr.is_null() {
                    None
                } else {
                    let mut len = 0usize;
                    while *ptr.add(len) != 0 {
                        len += 1;
                    }
                    let slice = std::slice::from_raw_parts(ptr, len);
                    let text = super::decode_utf16_nul(slice);
                    GlobalUnlock(handle);
                    Some(text)
                }
            };
            CloseClipboard();
            result
        }
    }

    pub fn clipboard_set_text(text: &str) -> io::Result<()> {
        let utf16 = super::encode_utf16_nul(text);
        let bytes = utf16.len() * std::mem::size_of::<u16>();
        unsafe {
            if OpenClipboard(null_mut()) == 0 {
                return Err(io::Error::last_os_error());
            }
            if EmptyClipboard() == 0 {
                let err = io::Error::last_os_error();
                CloseClipboard();
                return Err(err);
            }
            let hmem = GlobalAlloc(GMEM_MOVEABLE, bytes);
            if hmem.is_null() {
                let err = io::Error::last_os_error();
                CloseClipboard();
                return Err(err);
            }
            let dst = GlobalLock(hmem) as *mut u16;
            if dst.is_null() {
                let err = io::Error::last_os_error();
                GlobalFree(hmem);
                CloseClipboard();
                return Err(err);
            }
            std::ptr::copy_nonoverlapping(utf16.as_ptr(), dst, utf16.len());
            GlobalUnlock(hmem);
            if SetClipboardData(CF_UNICODETEXT, hmem).is_null() {
                let err = io::Error::last_os_error();
                GlobalFree(hmem);
                CloseClipboard();
                return Err(err);
            }
            CloseClipboard();
            Ok(())
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::{HostEvent, WindowConfig, validate_bgra_buffer};
    use std::io;

    pub struct HostWindow;

    impl HostWindow {
        pub fn create(_config: WindowConfig) -> io::Result<Self> {
            Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "win32-host requires Windows",
            ))
        }

        pub fn poll_events(&mut self) -> Vec<HostEvent> {
            Vec::new()
        }

        pub fn present_bgra(&self, pixels: &[u8], width: u32, height: u32) -> io::Result<()> {
            validate_bgra_buffer(pixels, width, height)?;
            Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "win32-host requires Windows",
            ))
        }

        pub fn hwnd(&self) -> usize {
            0
        }

        pub fn dpi_scale(&self) -> f32 {
            1.0
        }

        pub fn client_size(&self) -> (u32, u32) {
            (0, 0)
        }
    }

    pub fn clipboard_get_text() -> Option<String> {
        None
    }

    pub fn clipboard_set_text(_text: &str) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "win32-host clipboard requires Windows",
        ))
    }
}

pub use imp::{HostWindow, clipboard_get_text, clipboard_set_text};

/// Encodes UTF-8 text as a NUL-terminated UTF-16 buffer for Win32 `CF_UNICODETEXT`.
pub fn encode_utf16_nul(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// Decodes a UTF-16 slice (stopping at the first NUL unit if present) into a `String`.
pub fn decode_utf16_nul(units: &[u16]) -> String {
    let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
    String::from_utf16_lossy(&units[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_window_config_is_phone_shaped() {
        let cfg = WindowConfig::default();
        assert_eq!((cfg.width, cfg.height), (405, 720));
        assert!(!cfg.title.is_empty());
    }

    #[test]
    fn validates_bgra_buffer_dimensions_and_length() {
        assert!(validate_bgra_buffer(&[0u8; 4 * 2 * 3], 2, 3).is_ok());
        assert!(validate_bgra_buffer(&[], 0, 10).is_err());
        assert!(validate_bgra_buffer(&[], 10, 0).is_err());
        assert!(validate_bgra_buffer(&[0u8; 16], 3, 2).is_err());
        assert!(validate_bgra_buffer(&[0u8; 4], u32::MAX, u32::MAX).is_err());
    }

    #[test]
    fn host_event_variants_are_clonable_and_comparable() {
        let ev = HostEvent::MouseButton {
            button: PointerButton::Left,
            pressed: true,
            x: 12,
            y: 34,
        };
        assert_eq!(ev.clone(), ev);
        assert_ne!(ev, HostEvent::Close);
    }

    #[test]
    fn encodes_and_decodes_utf16_clipboard_text() {
        let encoded = encode_utf16_nul("Droiduin 🎵 Halo");
        assert_eq!(encoded.last(), Some(&0));
        assert_eq!(decode_utf16_nul(&encoded), "Droiduin 🎵 Halo");
        assert_eq!(decode_utf16_nul(&[65, 66, 0, 67]), "AB");
    }
}
