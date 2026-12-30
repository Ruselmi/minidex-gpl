//! Windows presentation host for Droiduin — stage 1 of the Windows port.
//!
//! On Linux, Droiduin presents each Android app in its own Wayland toplevel
//! (smithay-client-toolkit + wayland-client, `crates/droiduin/src/display/`).
//! This crate is the Windows counterpart seed: one native Win32 window per
//! app, keyboard/mouse/touch input, and a frame presented to the window.
//!
//! Stage 1 deliberately has no dependencies and talks to Win32/GDI through
//! raw FFI, so it cross-compiles from Linux with only the mingw linker:
//!
//! ```text
//! cargo build --release -p win32-host --target x86_64-pc-windows-gnu
//! ```
//!
//! What it does today: opens a phone-shaped window, paints a test frame
//! (gradient + moving box, ~60 fps via WM_TIMER), and prints every input
//! event it receives to the console. That proves the three things the port
//! needs from the host layer — window lifecycle, input, frame presentation —
//! on the target OS. The next stages replace the GDI test frame with the
//! Skia/Vulkan surface the Linux display already renders into, and feed the
//! input events into the same event types `display/event.rs` uses.
//!
//! On non-Windows targets this builds as a stub that explains itself, so
//! `cargo build --workspace` on Linux keeps working.

#[cfg(not(windows))]
fn main() {
    println!("droiduin-win32-host is the Windows presentation host.");
    println!("Cross-compile it with:");
    println!("  cargo build --release -p win32-host --target x86_64-pc-windows-gnu");
}

#[cfg(windows)]
fn main() {
    win32::run();
}

#[cfg(windows)]
mod win32 {
    use std::ffi::c_void;
    use std::ptr::null_mut;
    use std::sync::atomic::{AtomicI32, Ordering};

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
    const WM_PAINT: u32 = 0x000F;
    const WM_CLOSE: u32 = 0x0010;
    const WM_KEYDOWN: u32 = 0x0100;
    const WM_KEYUP: u32 = 0x0101;
    const WM_CHAR: u32 = 0x0102;
    const WM_TIMER: u32 = 0x0113;
    const WM_MOUSEMOVE: u32 = 0x0200;
    const WM_LBUTTONDOWN: u32 = 0x0201;
    const WM_LBUTTONUP: u32 = 0x0202;
    const WM_RBUTTONDOWN: u32 = 0x0204;
    const WM_MOUSEWHEEL: u32 = 0x020A;
    const WM_POINTERDOWN: u32 = 0x0246;
    const WM_POINTERUP: u32 = 0x0247;
    const WM_POINTERUPDATE: u32 = 0x0245;
    const IDC_ARROW: *const u16 = 32512 as *const u16;
    const SRCCOPY: u32 = 0x00CC_0020;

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
    struct PaintStruct {
        hdc: Hdc,
        f_erase: i32,
        rc_paint: Rect,
        f_restore: i32,
        f_inc_update: i32,
        rgb_reserved: [u8; 32],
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
        fn DefWindowProcW(hwnd: Hwnd, msg: u32, w: Wparam, l: Lparam) -> Lresult;
        fn GetMessageW(msg: *mut Msg, hwnd: Hwnd, min: u32, max: u32) -> i32;
        fn TranslateMessage(msg: *const Msg) -> i32;
        fn DispatchMessageW(msg: *const Msg) -> Lresult;
        fn PostQuitMessage(code: i32);
        fn BeginPaint(hwnd: Hwnd, ps: *mut PaintStruct) -> Hdc;
        fn EndPaint(hwnd: Hwnd, ps: *const PaintStruct) -> i32;
        fn GetClientRect(hwnd: Hwnd, rect: *mut Rect) -> i32;
        fn InvalidateRect(hwnd: Hwnd, rect: *const Rect, erase: i32) -> i32;
        fn SetTimer(hwnd: Hwnd, id: usize, elapse_ms: u32, proc: *mut c_void) -> usize;
        fn LoadCursorW(instance: Hinstance, name: *const u16) -> *mut c_void;
        fn EnableMouseInPointer(enable: i32) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleW(name: *const u16) -> Hinstance;
    }

    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn CreateCompatibleDC(hdc: Hdc) -> Hdc;
        fn CreateDIBSection(
            hdc: Hdc,
            bmi: *const BitmapInfoHeader,
            usage: u32,
            bits: *mut *mut c_void,
            section: *mut c_void,
            offset: u32,
        ) -> *mut c_void;
        fn SelectObject(hdc: Hdc, obj: *mut c_void) -> *mut c_void;
        fn BitBlt(
            dst: Hdc,
            x: i32,
            y: i32,
            w: i32,
            h: i32,
            src: Hdc,
            sx: i32,
            sy: i32,
            rop: u32,
        ) -> i32;
        fn DeleteObject(obj: *mut c_void) -> i32;
        fn DeleteDC(hdc: Hdc) -> i32;
    }

    static FRAME: AtomicI32 = AtomicI32::new(0);

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    fn lo_word(v: Lparam) -> i32 {
        (v & 0xFFFF) as i16 as i32
    }
    fn hi_word(v: Lparam) -> i32 {
        ((v >> 16) & 0xFFFF) as i16 as i32
    }

    /// Paint the stage-1 test frame: an Android-17-ish purple gradient with a
    /// moving box, rendered into a DIB section and blitted — the same shape
    /// as presenting a software framebuffer from the runtime.
    unsafe fn paint(hwnd: Hwnd) {
        let mut ps: PaintStruct = unsafe { std::mem::zeroed() };
        let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
        let mut rect = Rect { left: 0, top: 0, right: 0, bottom: 0 };
        unsafe { GetClientRect(hwnd, &mut rect) };
        let (w, h) = (rect.right.max(1), rect.bottom.max(1));

        let bmi = BitmapInfoHeader {
            bi_size: std::mem::size_of::<BitmapInfoHeader>() as u32,
            bi_width: w,
            bi_height: -h, // top-down
            bi_planes: 1,
            bi_bit_count: 32,
            bi_compression: 0, // BI_RGB
            bi_size_image: 0,
            bi_x_pels_per_meter: 0,
            bi_y_pels_per_meter: 0,
            bi_clr_used: 0,
            bi_clr_important: 0,
        };
        let mut bits: *mut c_void = null_mut();
        let dib = unsafe { CreateDIBSection(hdc, &bmi, 0, &mut bits, null_mut(), 0) };
        if !dib.is_null() && !bits.is_null() {
            let frame = FRAME.load(Ordering::Relaxed);
            let px = bits as *mut u32;
            let box_x = ((frame * 3) % (w + 120)) - 60;
            for y in 0..h {
                for x in 0..w {
                    // Vertical gradient #381E72 -> #D0BCFF (Pixel Android 17).
                    let t = y as f32 / h as f32;
                    let r = (0x38 as f32 + (0xD0 - 0x38) as f32 * t) as u32;
                    let g = (0x1E as f32 + (0xBC - 0x1E) as f32 * t) as u32;
                    let b = (0x72 as f32 + (0xFF - 0x72) as f32 * t) as u32;
                    let in_box = (x - box_x).abs() < 40 && (y - h / 2).abs() < 40;
                    let color = if in_box { 0x00FF_FFFF } else { (r << 16) | (g << 8) | b };
                    unsafe { *px.add((y * w + x) as usize) = color };
                }
            }
            let mem = unsafe { CreateCompatibleDC(hdc) };
            let old = unsafe { SelectObject(mem, dib) };
            unsafe { BitBlt(hdc, 0, 0, w, h, mem, 0, 0, SRCCOPY) };
            unsafe { SelectObject(mem, old) };
            unsafe { DeleteDC(mem) };
            unsafe { DeleteObject(dib) };
        }
        unsafe { EndPaint(hwnd, &ps) };
    }

    unsafe extern "system" fn wnd_proc(hwnd: Hwnd, msg: u32, w: Wparam, l: Lparam) -> Lresult {
        match msg {
            WM_PAINT => {
                unsafe { paint(hwnd) };
                0
            }
            WM_TIMER => {
                FRAME.fetch_add(1, Ordering::Relaxed);
                unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
                0
            }
            WM_KEYDOWN => {
                println!("input: key down vk=0x{w:02X}");
                0
            }
            WM_KEYUP => {
                println!("input: key up   vk=0x{w:02X}");
                0
            }
            WM_CHAR => {
                if let Some(c) = char::from_u32(w as u32) {
                    println!("input: char {c:?}");
                }
                0
            }
            WM_MOUSEMOVE => 0, // too chatty; buttons/wheel below prove the path
            WM_LBUTTONDOWN => {
                println!("input: mouse left down  at {},{}", lo_word(l), hi_word(l));
                0
            }
            WM_LBUTTONUP => {
                println!("input: mouse left up    at {},{}", lo_word(l), hi_word(l));
                0
            }
            WM_RBUTTONDOWN => {
                println!("input: mouse right down at {},{}", lo_word(l), hi_word(l));
                0
            }
            WM_MOUSEWHEEL => {
                println!("input: wheel delta={}", hi_word(w as Lparam));
                0
            }
            WM_POINTERDOWN | WM_POINTERUP | WM_POINTERUPDATE => {
                // With EnableMouseInPointer, mouse also arrives here; the
                // pointer id/type split is stage-2 work (touch vs pen).
                if msg != WM_POINTERUPDATE {
                    println!("input: pointer {} id={}", if msg == WM_POINTERDOWN { "down" } else { "up" }, w & 0xFFFF);
                }
                0
            }
            WM_CLOSE => unsafe { DefWindowProcW(hwnd, msg, w, l) },
            WM_DESTROY => {
                unsafe { PostQuitMessage(0) };
                0
            }
            _ => unsafe { DefWindowProcW(hwnd, msg, w, l) },
        }
    }

    pub fn run() {
        println!("Droiduin Windows host (stage 1: window + input + test frame)");
        println!("Click / type / scroll in the window; events print here. Close to exit.");
        unsafe {
            let instance = GetModuleHandleW(std::ptr::null());
            let class_name = wide("DroiduinAppWindow");
            let class = WndClassW {
                style: 0,
                lpfn_wnd_proc: Some(wnd_proc),
                cb_cls_extra: 0,
                cb_wnd_extra: 0,
                h_instance: instance,
                h_icon: null_mut(),
                h_cursor: LoadCursorW(null_mut(), IDC_ARROW),
                hbr_background: null_mut(),
                lpsz_menu_name: std::ptr::null(),
                lpsz_class_name: class_name.as_ptr(),
            };
            if RegisterClassW(&class) == 0 {
                eprintln!("RegisterClassW failed");
                std::process::exit(1);
            }
            // Touch/pen arrive as WM_POINTER alongside mouse.
            EnableMouseInPointer(1);
            let title = wide("Droiduin (Windows port, stage 1)");
            // Phone-shaped default window, like one Android app toplevel.
            let hwnd = CreateWindowExW(
                0,
                class_name.as_ptr(),
                title.as_ptr(),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                405,
                720,
                null_mut(),
                null_mut(),
                instance,
                null_mut(),
            );
            if hwnd.is_null() {
                eprintln!("CreateWindowExW failed");
                std::process::exit(1);
            }
            SetTimer(hwnd, 1, 16, null_mut()); // ~60 fps test frame
            let mut msg: Msg = std::mem::zeroed();
            loop {
                let got = GetMessageW(&mut msg, null_mut(), 0, 0);
                if got <= 0 {
                    break;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        println!("window closed, bye");
    }
}
