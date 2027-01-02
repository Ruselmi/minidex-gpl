// SPDX-License-Identifier: GPL-3.0-or-later
//! M8 next-wave HLE thunk mappings: clock/time/locale, logging variants,
//! AAsset/AAssetManager, ANativeWindow, EGL/GLES get-proc, media codec/audio
//! stubs, and errno-returning networking stubs.

use minidex_m8::arm64_jit::Arm64CpuState;
use minidex_m8::hle_thunks::HleRegistry;
use minidex_m8::memory::{GuestMemory, PROT_READ, PROT_WRITE};
use std::collections::HashMap;

const BASE: u64 = 0x1000_0000;

fn fresh() -> (HleRegistry, GuestMemory, u64) {
    let mut mem = GuestMemory::new();
    let base = mem.alloc_at(BASE, 0x20000, PROT_READ | PROT_WRITE).unwrap();
    (HleRegistry::new(), mem, base + 0x1000)
}

fn call_cpu(
    hle: &mut HleRegistry,
    mem: &mut GuestMemory,
    symbol: &str,
    args: &[u64],
) -> Arm64CpuState {
    let mut cpu = Arm64CpuState::default();
    for (i, &a) in args.iter().enumerate() {
        cpu.x[i] = a;
    }
    hle.dispatch(symbol, &mut cpu, mem, None, None);
    cpu
}

fn call(hle: &mut HleRegistry, mem: &mut GuestMemory, symbol: &str, args: &[u64]) -> u64 {
    call_cpu(hle, mem, symbol, args).x[0]
}

fn call_f32(
    hle: &mut HleRegistry,
    mem: &mut GuestMemory,
    symbol: &str,
    args: &[u64],
    f0: f32,
) -> u64 {
    let mut cpu = Arm64CpuState::default();
    for (i, &a) in args.iter().enumerate() {
        cpu.x[i] = a;
    }
    cpu.v[0] = f0.to_bits() as u128;
    hle.dispatch(symbol, &mut cpu, mem, None, None);
    cpu.x[0]
}

fn put_str(mem: &mut GuestMemory, at: u64, s: &str) -> u64 {
    mem.write_cstr(at, s).unwrap();
    at
}

fn read_cstr_at(mem: &GuestMemory, va: u64) -> String {
    mem.read_cstr(va, 4096).unwrap_or_default()
}

fn errno_value(hle: &mut HleRegistry, mem: &mut GuestMemory) -> i32 {
    let ptr = call(hle, mem, "__errno", &[]);
    assert_ne!(ptr, 0, "__errno must return a guest pointer");
    mem.read_u32(ptr).unwrap() as i32
}

#[test]
fn clock_time_and_locale_mappings() {
    let (mut hle, mut mem, s) = fresh();

    // time(&out)
    let t_out = s;
    let now = call(&mut hle, &mut mem, "time", &[t_out]);
    assert!(now > 1_700_000_000, "time() returned {now}");
    assert_eq!(mem.read_u64(t_out).unwrap(), now);
    let now_again = call(&mut hle, &mut mem, "time", &[0]);
    assert!(now_again >= now);

    // gettimeofday(&tv, NULL)
    let tv = s + 0x20;
    assert_eq!(call(&mut hle, &mut mem, "gettimeofday", &[tv, 0]), 0);
    let tv_sec = mem.read_u64(tv).unwrap();
    let tv_usec = mem.read_u64(tv + 8).unwrap();
    assert!(tv_sec > 1_700_000_000);
    assert!(tv_usec < 1_000_000);

    // clock_gettime(CLOCK_REALTIME) and CLOCK_MONOTONIC
    let ts = s + 0x40;
    assert_eq!(call(&mut hle, &mut mem, "clock_gettime", &[0, ts]), 0);
    let rt_sec = mem.read_u64(ts).unwrap();
    let rt_nsec = mem.read_u64(ts + 8).unwrap();
    assert!(rt_sec > 1_700_000_000);
    assert!(rt_nsec < 1_000_000_000);

    let mono_ts = s + 0x60;
    assert_eq!(call(&mut hle, &mut mem, "clock_gettime", &[1, mono_ts]), 0);
    let mono_sec = mem.read_u64(mono_ts).unwrap();
    let mono_nsec = mem.read_u64(mono_ts + 8).unwrap();
    assert!(mono_sec >= 60, "monotonic clock should look like uptime");
    assert!(mono_sec < rt_sec);
    assert!(mono_nsec < 1_000_000_000);

    // Invalid clock id -> -1 + EINVAL
    assert_eq!(call(&mut hle, &mut mem, "clock_gettime", &[99, ts]), (-1i64) as u64);
    assert_eq!(errno_value(&mut hle, &mut mem), 22);
    assert_eq!(hle.current_errno(), 22);

    // clock_getres
    let res = s + 0x80;
    assert_eq!(call(&mut hle, &mut mem, "clock_getres", &[0, res]), 0);
    assert_eq!(mem.read_u64(res).unwrap(), 0);
    assert_eq!(mem.read_u64(res + 8).unwrap(), 1);

    // clock() reports microseconds of process time
    let _ = call(&mut hle, &mut mem, "clock", &[]);

    // localtime_r / gmtime_r on the canonical 2023-11-14 22:13:20 UTC instant
    let t_fixed = s + 0xa0;
    let epoch = 1_700_000_000u64;
    mem.write_u64(t_fixed, epoch).unwrap();
    let tm = s + 0xc0;
    assert_eq!(call(&mut hle, &mut mem, "localtime_r", &[t_fixed, tm]), tm);
    assert_eq!(mem.read_u32(tm).unwrap() as i32, 20); // tm_sec
    assert_eq!(mem.read_u32(tm + 4).unwrap() as i32, 13); // tm_min
    assert_eq!(mem.read_u32(tm + 8).unwrap() as i32, 22); // tm_hour
    assert_eq!(mem.read_u32(tm + 12).unwrap() as i32, 14); // tm_mday
    assert_eq!(mem.read_u32(tm + 16).unwrap() as i32, 10); // tm_mon (0-based)
    assert_eq!(mem.read_u32(tm + 20).unwrap() as i32, 123); // tm_year (since 1900)
    assert_eq!(mem.read_u32(tm + 24).unwrap() as i32, 2); // Tuesday
    assert_eq!(mem.read_u32(tm + 28).unwrap() as i32, 317); // tm_yday
    assert_eq!(mem.read_u64(tm + 40).unwrap() as i64, 0); // tm_gmtoff
    let zone_ptr = mem.read_u64(tm + 48).unwrap();
    assert_eq!(read_cstr_at(&mem, zone_ptr), "UTC");

    // mktime round-trips
    assert_eq!(call(&mut hle, &mut mem, "mktime", &[tm]), epoch);

    // strftime
    let dst = s + 0x120;
    let fmt = put_str(&mut mem, s + 0x180, "%Y-%m-%d %H:%M:%S %a");
    let written = call(&mut hle, &mut mem, "strftime", &[dst, 64, fmt, tm]);
    assert_eq!(written, 23);
    assert_eq!(read_cstr_at(&mem, dst), "2023-11-14 22:13:20 Tue");
    // Too-small buffer returns 0
    assert_eq!(call(&mut hle, &mut mem, "strftime", &[dst, 4, fmt, tm]), 0);

    // localtime() static buffer path
    let lt = call(&mut hle, &mut mem, "localtime", &[t_fixed]);
    assert_ne!(lt, 0);
    assert_eq!(mem.read_u32(lt + 20).unwrap() as i32, 123);
    assert_eq!(call(&mut hle, &mut mem, "gmtime", &[t_fixed]), lt);

    // difftime returns f64 in v0
    let d = call_cpu(&mut hle, &mut mem, "difftime", &[epoch + 10, epoch]);
    assert_eq!(f64::from_bits(d.v[0] as u64), 10.0);

    // setlocale / localeconv / nl_langinfo
    let cur = call(&mut hle, &mut mem, "setlocale", &[6, 0]);
    assert_eq!(read_cstr_at(&mem, cur), "C");
    let want = put_str(&mut mem, s + 0x1c0, "C.UTF-8");
    let picked = call(&mut hle, &mut mem, "setlocale", &[6, want]);
    assert_eq!(read_cstr_at(&mem, picked), "C.UTF-8");
    let cur2 = call(&mut hle, &mut mem, "setlocale", &[6, 0]);
    assert_eq!(read_cstr_at(&mem, cur2), "C.UTF-8");

    let lc = call(&mut hle, &mut mem, "localeconv", &[]);
    assert_ne!(lc, 0);
    let dot_ptr = mem.read_u64(lc).unwrap();
    assert_eq!(read_cstr_at(&mem, dot_ptr), ".");

    let codeset = call(&mut hle, &mut mem, "nl_langinfo", &[14]);
    assert_eq!(read_cstr_at(&mem, codeset), "UTF-8");
}

#[test]
fn android_log_variants_and_loggable() {
    let (mut hle, mut mem, s) = fresh();
    let tag = put_str(&mut mem, s, "HLE");
    let msg = put_str(&mut mem, s + 0x20, "GLES ready");

    // __android_log_write keeps the classic shape
    assert_eq!(call(&mut hle, &mut mem, "__android_log_write", &[4, tag, msg]), 0);
    assert_eq!(
        hle.android_logs.last().cloned(),
        Some((4, "HLE".to_string(), "GLES ready".to_string()))
    );

    // __android_log_print formats register varargs
    let fmt = put_str(&mut mem, s + 0x40, "x=%d s=%s");
    let arg = put_str(&mut mem, s + 0x60, "ok");
    assert_eq!(
        call(&mut hle, &mut mem, "__android_log_print", &[4, tag, fmt, 42, arg]),
        0
    );
    assert_eq!(
        hle.android_logs.last().cloned(),
        Some((4, "HLE".to_string(), "x=42 s=ok".to_string()))
    );

    // __android_log_buf_write / buf_print keep priority and route to the same sink
    assert_eq!(
        call(&mut hle, &mut mem, "__android_log_buf_write", &[0, 3, tag, msg]),
        0
    );
    assert_eq!(
        hle.android_logs.last().cloned(),
        Some((3, "HLE".to_string(), "GLES ready".to_string()))
    );
    let fmt2 = put_str(&mut mem, s + 0x80, "n=%u hello=%s");
    let hello = put_str(&mut mem, s + 0xa0, "world");
    assert_eq!(
        call(&mut hle, &mut mem, "__android_log_buf_print", &[0, 5, tag, fmt2, 7, hello]),
        0
    );
    assert_eq!(
        hle.android_logs.last().cloned(),
        Some((5, "HLE".to_string(), "n=7 hello=world".to_string()))
    );

    // __android_log_assert logs FATAL and records the abort message
    let fmt3 = put_str(&mut mem, s + 0xc0, "boom %d");
    assert_eq!(
        call(&mut hle, &mut mem, "__android_log_assert", &[0, tag, fmt3, 5]),
        0
    );
    assert_eq!(
        hle.android_logs.last().cloned(),
        Some((7, "HLE".to_string(), "boom 5".to_string()))
    );
    assert_eq!(hle.abort_message, "boom 5");
    let abort = put_str(&mut mem, s + 0xe0, "manual abort");
    assert_eq!(call(&mut hle, &mut mem, "android_set_abort_message", &[abort]), 0);
    assert_eq!(hle.abort_message, "manual abort");

    // __android_log_vprint consumes an AAPCS64 va_list struct
    let va = s + 0x100;
    let arg_slot = s + 0x140;
    mem.write_u64(arg_slot, 99).unwrap();
    mem.write_u64(va, 0).unwrap(); // __stack
    mem.write_u64(va + 8, arg_slot + 8).unwrap(); // __gr_top
    mem.write_u64(va + 16, 0).unwrap(); // __vr_top
    mem.write_u32(va + 24, (-8i32) as u32).unwrap(); // __gr_offs
    mem.write_u32(va + 28, 0).unwrap(); // __vr_offs
    let fmt4 = put_str(&mut mem, s + 0x160, "v=%d");
    assert_eq!(
        call(&mut hle, &mut mem, "__android_log_vprint", &[4, tag, fmt4, va]),
        0
    );
    assert_eq!(
        hle.android_logs.last().cloned(),
        Some((4, "HLE".to_string(), "v=99".to_string()))
    );

    // loggable thresholds + minimum priority get/set
    assert_eq!(call(&mut hle, &mut mem, "__android_log_is_loggable", &[4, tag, 4]), 1);
    assert_eq!(call(&mut hle, &mut mem, "__android_log_is_loggable", &[2, tag, 4]), 0);
    assert_eq!(
        call(&mut hle, &mut mem, "__android_log_is_loggable_len", &[4, tag, 3, 5]),
        0
    );
    assert_eq!(call(&mut hle, &mut mem, "__android_log_set_minimum_priority", &[5]), 2);
    assert_eq!(call(&mut hle, &mut mem, "__android_log_get_minimum_priority", &[]), 5);
    assert_eq!(call(&mut hle, &mut mem, "__android_log_is_loggable", &[4, tag, (-1i64) as u64]), 0);
    assert_eq!(call(&mut hle, &mut mem, "__android_log_set_minimum_priority", &[2]), 5);
    assert_eq!(call(&mut hle, &mut mem, "__android_log_close", &[]), 0);
}

#[test]
fn asset_manager_and_aaasset_surface() {
    let (mut hle, mut mem, s) = fresh();
    let mut assets = HashMap::new();
    assets.insert("fonts/font.ttf".to_string(), vec![1u8, 2, 3, 4]);
    assets.insert("levels/a.txt".to_string(), b"hello".to_vec());
    assets.insert("root.bin".to_string(), vec![9u8]);
    hle.load_assets(&assets);

    // Missing asset returns NULL and sets ENOENT
    let missing = put_str(&mut mem, s, "nope.bin");
    assert_eq!(call(&mut hle, &mut mem, "AAssetManager_open", &[0, missing, 0]), 0);
    assert_eq!(errno_value(&mut hle, &mut mem), 2);

    // Existing asset opens
    let path = put_str(&mut mem, s + 0x20, "fonts/font.ttf");
    let h = call(&mut hle, &mut mem, "AAssetManager_open", &[0, path, 0]);
    assert_ne!(h, 0);
    assert_eq!(call(&mut hle, &mut mem, "AAsset_getLength", &[h]), 4);
    assert_eq!(call(&mut hle, &mut mem, "AAsset_getLength64", &[h]), 4);
    assert_eq!(call(&mut hle, &mut mem, "AAsset_getRemainingLength", &[h]), 4);

    let buf = s + 0x200;
    assert_eq!(call(&mut hle, &mut mem, "AAsset_read", &[h, buf, 2]), 2);
    assert_eq!(mem.read_u8(buf).unwrap(), 1);
    assert_eq!(mem.read_u8(buf + 1).unwrap(), 2);
    assert_eq!(call(&mut hle, &mut mem, "AAsset_getRemainingLength64", &[h]), 2);
    assert_eq!(call(&mut hle, &mut mem, "AAsset_read", &[h, buf, 8]), 2);
    assert_eq!(mem.read_u8(buf).unwrap(), 3);
    assert_eq!(call(&mut hle, &mut mem, "AAsset_read", &[h, buf, 8]), 0);

    // seek: SET=0, CUR=1, END=2
    assert_eq!(call(&mut hle, &mut mem, "AAsset_seek", &[h, 2, 0]), 2);
    assert_eq!(call(&mut hle, &mut mem, "AAsset_seek64", &[h, 1, 1]), 3);
    assert_eq!(call(&mut hle, &mut mem, "AAsset_seek", &[h, 0, 2]), 4);
    assert_eq!(call(&mut hle, &mut mem, "AAsset_seek", &[h, 10, 0]), (-1i64) as u64);

    // getBuffer maps the whole asset into guest memory
    let mapped = call(&mut hle, &mut mem, "AAsset_getBuffer", &[h]);
    assert_ne!(mapped, 0);
    let mut bytes = [0u8; 4];
    mem.read_bytes(mapped, &mut bytes).unwrap();
    assert_eq!(bytes, [1, 2, 3, 4]);
    assert_eq!(call(&mut hle, &mut mem, "AAsset_getBuffer", &[h]), mapped);
    assert_eq!(call(&mut hle, &mut mem, "AAsset_isAllocated", &[h]), 1);
    assert_eq!(call(&mut hle, &mut mem, "AAsset_isCompressed", &[h]), 0);
    assert_eq!(call(&mut hle, &mut mem, "AAsset_openFileDescriptor", &[h, 0, 0]), (-1i64) as u64);
    assert_eq!(errno_value(&mut hle, &mut mem), 38);
    assert_eq!(call(&mut hle, &mut mem, "AAsset_close", &[h]), 0);
    assert_eq!(call(&mut hle, &mut mem, "AAsset_getLength", &[h]), 0);

    // Directory iteration
    let dir = put_str(&mut mem, s + 0x40, "fonts");
    let dh = call(&mut hle, &mut mem, "AAssetManager_openDir", &[0, dir]);
    assert_ne!(dh, 0);
    let name = call(&mut hle, &mut mem, "AAssetDir_getNextFileName", &[dh]);
    assert_eq!(read_cstr_at(&mem, name), "font.ttf");
    assert_eq!(call(&mut hle, &mut mem, "AAssetDir_getNextFileName", &[dh]), 0);
    assert_eq!(call(&mut hle, &mut mem, "AAssetDir_rewind", &[dh]), 0);
    let again = call(&mut hle, &mut mem, "AAssetDir_getNextFileName", &[dh]);
    assert_eq!(read_cstr_at(&mem, again), "font.ttf");
    assert_eq!(call(&mut hle, &mut mem, "AAssetDir_close", &[dh]), 0);

    let root_dir = put_str(&mut mem, s + 0x60, "");
    let rh = call(&mut hle, &mut mem, "AAssetManager_openDir", &[0, root_dir]);
    let n1 = call(&mut hle, &mut mem, "AAssetDir_getNextFileName", &[rh]);
    let n2 = call(&mut hle, &mut mem, "AAssetDir_getNextFileName", &[rh]);
    let n3 = call(&mut hle, &mut mem, "AAssetDir_getNextFileName", &[rh]);
    assert_eq!(read_cstr_at(&mem, n1), "fonts/font.ttf");
    assert_eq!(read_cstr_at(&mem, n2), "levels/a.txt");
    assert_eq!(read_cstr_at(&mem, n3), "root.bin");
    assert_eq!(call(&mut hle, &mut mem, "AAssetDir_getNextFileName", &[rh]), 0);

    assert_ne!(call(&mut hle, &mut mem, "AAssetManager_fromJava", &[0, 0]), 0);
}

#[test]
fn native_window_basics() {
    let (mut hle, mut mem, s) = fresh();

    // Defaults without ANGLE/wgpu
    assert_eq!(call(&mut hle, &mut mem, "ANativeWindow_getWidth", &[0]), 1280);
    assert_eq!(call(&mut hle, &mut mem, "ANativeWindow_getHeight", &[0]), 720);
    assert_eq!(call(&mut hle, &mut mem, "ANativeWindow_getFormat", &[0]), 1);

    let win = call(&mut hle, &mut mem, "ANativeWindow_fromSurface", &[0, 0]);
    assert_ne!(win, 0);
    assert_eq!(call(&mut hle, &mut mem, "ANativeWindow_acquire", &[win]), 0);

    // setBuffersGeometry stores requested geometry
    assert_eq!(
        call(&mut hle, &mut mem, "ANativeWindow_setBuffersGeometry", &[win, 640, 360, 1]),
        0
    );
    assert_eq!(call(&mut hle, &mut mem, "ANativeWindow_getWidth", &[win]), 640);
    assert_eq!(call(&mut hle, &mut mem, "ANativeWindow_getHeight", &[win]), 360);
    assert_eq!(call(&mut hle, &mut mem, "ANativeWindow_getFormat", &[win]), 1);

    // lock fills ANativeWindow_Buffer
    let out = s + 0x100;
    assert_eq!(call(&mut hle, &mut mem, "ANativeWindow_lock", &[win, out, 0]), 0);
    assert_eq!(mem.read_u32(out).unwrap() as i32, 640);
    assert_eq!(mem.read_u32(out + 4).unwrap() as i32, 360);
    assert_eq!(mem.read_u32(out + 8).unwrap() as i32, 640); // stride
    assert_eq!(mem.read_u32(out + 12).unwrap() as i32, 1); // RGBA_8888
    let bits = mem.read_u64(out + 16).unwrap();
    assert_ne!(bits, 0);
    mem.write_bytes(bits, &[0xAA, 0xBB, 0xCC, 0xFF]).unwrap();
    assert_eq!(mem.read_u8(bits).unwrap(), 0xAA);

    assert_eq!(call(&mut hle, &mut mem, "ANativeWindow_unlockAndPost", &[win]), 0);
    assert_eq!(hle.window_frames_posted(), 1);
    assert_eq!(call(&mut hle, &mut mem, "ANativeWindow_setBuffersTransform", &[win, 0]), 0);
    assert_eq!(call(&mut hle, &mut mem, "ANativeWindow_setBuffersDataSpace", &[win, 0]), 0);
    assert_eq!(call_f32(&mut hle, &mut mem, "ANativeWindow_setFrameRate", &[win, 0], 60.0), 0);
    assert_eq!(call(&mut hle, &mut mem, "ANativeWindow_toSurface", &[0, win]), 0);
    assert_eq!(call(&mut hle, &mut mem, "ANativeWindow_release", &[win]), 0);

    // lock with NULL out buffer fails cleanly
    assert_eq!(call(&mut hle, &mut mem, "ANativeWindow_lock", &[win, 0, 0]), (-1i64) as u64);
}

#[test]
fn egl_get_proc_and_context_state() {
    let (mut hle, mut mem, s) = fresh();

    let dpy = call(&mut hle, &mut mem, "eglGetDisplay", &[0]);
    assert_ne!(dpy, 0);
    assert_eq!(call(&mut hle, &mut mem, "eglGetDisplay", &[0]), dpy);
    assert_eq!(call(&mut hle, &mut mem, "eglGetPlatformDisplay", &[0x31DD, 0, 0]), dpy);

    let major = s;
    let minor = s + 4;
    assert_eq!(call(&mut hle, &mut mem, "eglInitialize", &[dpy, major, minor]), 1);
    assert_eq!(mem.read_u32(major).unwrap(), 1);
    assert_eq!(mem.read_u32(minor).unwrap(), 5);

    let vendor_name = put_str(&mut mem, s + 0x40, "EGL_VENDOR");
    let _ = vendor_name;
    let vendor = call(&mut hle, &mut mem, "eglQueryString", &[dpy, 0x3053]);
    assert_eq!(read_cstr_at(&mem, vendor), "MiniDeX");
    let version = call(&mut hle, &mut mem, "eglQueryString", &[dpy, 0x3054]);
    assert!(read_cstr_at(&mem, version).contains("1.5"));

    // Config selection and attributes
    let configs = s + 0x60;
    let num = s + 0x80;
    assert_eq!(
        call(&mut hle, &mut mem, "eglChooseConfig", &[dpy, 0, configs, 1, num]),
        1
    );
    assert_eq!(mem.read_u32(num).unwrap(), 1);
    let cfg = mem.read_u64(configs).unwrap();
    assert_ne!(cfg, 0);
    let val = s + 0xa0;
    assert_eq!(
        call(&mut hle, &mut mem, "eglGetConfigAttrib", &[dpy, cfg, 0x3040, val]),
        1
    );
    assert_ne!(mem.read_u32(val).unwrap(), 0);

    // Context/surface lifecycle
    let ctx = call(&mut hle, &mut mem, "eglCreateContext", &[dpy, cfg, 0, 0]);
    assert_ne!(ctx, 0);
    let surf = call(&mut hle, &mut mem, "eglCreateWindowSurface", &[dpy, cfg, 0, 0]);
    assert_ne!(surf, 0);
    assert_eq!(call(&mut hle, &mut mem, "eglMakeCurrent", &[dpy, surf, surf, ctx]), 1);
    assert_eq!(call(&mut hle, &mut mem, "eglGetCurrentContext", &[]), ctx);
    assert_eq!(call(&mut hle, &mut mem, "eglGetCurrentSurface", &[0x3000]), surf);
    assert_eq!(call(&mut hle, &mut mem, "eglGetCurrentDisplay", &[]), dpy);

    let qw = s + 0xc0;
    assert_eq!(
        call(&mut hle, &mut mem, "eglQuerySurface", &[dpy, surf, 0x3057, qw]),
        1
    );
    assert_eq!(mem.read_u32(qw).unwrap(), 1280);
    assert_eq!(call(&mut hle, &mut mem, "eglGetError", &[]), 0x3000);
    assert_eq!(call(&mut hle, &mut mem, "eglBindAPI", &[0x30A0]), 1);
    assert_eq!(call(&mut hle, &mut mem, "eglSwapInterval", &[dpy, 1]), 1);

    // eglGetProcAddress routes through the HLE trampoline table
    let gl_name = put_str(&mut mem, s + 0xe0, "glCustomEntryPoint");
    let gl_va = call(&mut hle, &mut mem, "eglGetProcAddress", &[gl_name]);
    assert!(GuestMemory::is_hle_trampoline(gl_va));
    assert_eq!(mem.lookup_hle_symbol(gl_va), Some("glCustomEntryPoint"));
    assert_eq!(
        call(&mut hle, &mut mem, "eglGetProcAddress", &[gl_name]),
        gl_va
    );
    let egl_name = put_str(&mut mem, s + 0x110, "eglCustomEntryPoint");
    let egl_va = call(&mut hle, &mut mem, "eglGetProcAddress", &[egl_name]);
    assert!(GuestMemory::is_hle_trampoline(egl_va));
    assert_eq!(mem.lookup_hle_symbol(egl_va), Some("eglCustomEntryPoint"));
    let bogus = put_str(&mut mem, s + 0x140, "not_a_function");
    assert_eq!(call(&mut hle, &mut mem, "eglGetProcAddress", &[bogus]), 0);

    // dlsym on an unknown GL symbol lands on the same trampoline registry
    let dl = call(&mut hle, &mut mem, "dlopen", &[0]);
    assert_ne!(dl, 0);
    let gl2 = put_str(&mut mem, s + 0x160, "glAnotherEntry");
    let dl_va = call(&mut hle, &mut mem, "dlsym", &[dl, gl2]);
    assert_eq!(mem.lookup_hle_symbol(dl_va), Some("glAnotherEntry"));

    assert_eq!(call(&mut hle, &mut mem, "eglDestroySurface", &[dpy, surf]), 1);
    assert_eq!(call(&mut hle, &mut mem, "eglGetCurrentSurface", &[0x3000]), 0);
    assert_eq!(call(&mut hle, &mut mem, "eglDestroyContext", &[dpy, ctx]), 1);
    assert_eq!(call(&mut hle, &mut mem, "eglGetCurrentContext", &[]), 0);
    assert_eq!(call(&mut hle, &mut mem, "eglTerminate", &[dpy]), 1);
}

#[test]
fn media_format_codec_extractor_and_audio_stubs() {
    let (mut hle, mut mem, s) = fresh();

    // AMediaFormat
    let fmt = call(&mut hle, &mut mem, "AMediaFormat_new", &[]);
    assert_ne!(fmt, 0);
    let k_width = put_str(&mut mem, s, "width");
    let k_dur = put_str(&mut mem, s + 0x20, "durationUs");
    let k_mime = put_str(&mut mem, s + 0x40, "mime");
    let k_fps = put_str(&mut mem, s + 0x60, "frame-rate");
    let k_buf = put_str(&mut mem, s + 0x80, "csd-0");
    let mime = put_str(&mut mem, s + 0xa0, "video/avc");

    call(&mut hle, &mut mem, "AMediaFormat_setInt32", &[fmt, k_width, 1280]);
    call(&mut hle, &mut mem, "AMediaFormat_setInt64", &[fmt, k_dur, 5_000_000]);
    call_f32(&mut hle, &mut mem, "AMediaFormat_setFloat", &[fmt, k_fps, 0], 30.0);
    call(&mut hle, &mut mem, "AMediaFormat_setString", &[fmt, k_mime, mime]);

    let out = s + 0xc0;
    assert_eq!(call(&mut hle, &mut mem, "AMediaFormat_getInt32", &[fmt, k_width, out]), 1);
    assert_eq!(mem.read_u32(out).unwrap() as i32, 1280);
    assert_eq!(call(&mut hle, &mut mem, "AMediaFormat_getInt64", &[fmt, k_dur, out]), 1);
    assert_eq!(mem.read_u64(out).unwrap(), 5_000_000);
    assert_eq!(call(&mut hle, &mut mem, "AMediaFormat_getFloat", &[fmt, k_fps, out]), 1);
    assert_eq!(mem.read_u32(out).unwrap(), 30.0f32.to_bits());
    let str_out = s + 0xd0;
    assert_eq!(call(&mut hle, &mut mem, "AMediaFormat_getString", &[fmt, k_mime, str_out]), 1);
    let got_mime = mem.read_u64(str_out).unwrap();
    assert_eq!(read_cstr_at(&mem, got_mime), "video/avc");
    assert_eq!(call(&mut hle, &mut mem, "AMediaFormat_containsKey", &[fmt, k_mime]), 1);
    let nope = put_str(&mut mem, s + 0xe0, "no-such-key");
    assert_eq!(call(&mut hle, &mut mem, "AMediaFormat_containsKey", &[fmt, nope]), 0);

    let text = call(&mut hle, &mut mem, "AMediaFormat_toString", &[fmt]);
    let text = read_cstr_at(&mem, text);
    assert!(text.contains("width=1280"), "toString: {text}");
    assert!(text.contains("mime=video/avc"), "toString: {text}");

    let blob = s + 0x100;
    mem.write_bytes(blob, &[7u8, 8, 9]).unwrap();
    call(&mut hle, &mut mem, "AMediaFormat_setBuffer", &[fmt, k_buf, blob, 3]);
    let data_out = s + 0x120;
    let size_out = s + 0x128;
    assert_eq!(
        call(&mut hle, &mut mem, "AMediaFormat_getBuffer", &[fmt, k_buf, data_out, size_out]),
        1
    );
    assert_eq!(mem.read_u64(size_out).unwrap(), 3);
    let data_ptr = mem.read_u64(data_out).unwrap();
    let mut got = [0u8; 3];
    mem.read_bytes(data_ptr, &mut got).unwrap();
    assert_eq!(got, [7, 8, 9]);

    // AMediaCodec
    let codec = call(&mut hle, &mut mem, "AMediaCodec_createDecoderByType", &[mime]);
    assert_ne!(codec, 0);
    let name = call(&mut hle, &mut mem, "AMediaCodec_getName", &[codec]);
    assert_eq!(read_cstr_at(&mem, name), "video/avc");
    assert_eq!(call(&mut hle, &mut mem, "AMediaCodec_configure", &[codec, fmt, 0, 0, 0]), 0);
    assert_eq!(call(&mut hle, &mut mem, "AMediaCodec_start", &[codec]), 0);

    let size_slot = s + 0x140;
    let in_buf = call(&mut hle, &mut mem, "AMediaCodec_getInputBuffer", &[codec, 0, size_slot]);
    assert_ne!(in_buf, 0);
    assert_eq!(mem.read_u64(size_slot).unwrap(), 256 * 1024);
    let out_buf = call(&mut hle, &mut mem, "AMediaCodec_getOutputBuffer", &[codec, 0, size_slot]);
    assert_ne!(out_buf, 0);

    assert_eq!(call(&mut hle, &mut mem, "AMediaCodec_dequeueInputBuffer", &[codec, 0]), 0);
    assert_eq!(
        call(&mut hle, &mut mem, "AMediaCodec_queueInputBuffer", &[codec, 0, 0, 0, 0, 0]),
        0
    );
    let info = s + 0x160;
    assert_eq!(
        call(&mut hle, &mut mem, "AMediaCodec_dequeueOutputBuffer", &[codec, info, 0]),
        (-1i64) as u64
    );
    // Queue EOS then read it back as a zero-size EOS buffer
    assert_eq!(
        call(&mut hle, &mut mem, "AMediaCodec_queueInputBuffer", &[codec, 0, 0, 0, 0, 4]),
        0
    );
    assert_eq!(
        call(&mut hle, &mut mem, "AMediaCodec_dequeueOutputBuffer", &[codec, info, 0]),
        0
    );
    assert_eq!(mem.read_u32(info + 16).unwrap() & 4, 4);
    assert_eq!(
        call(&mut hle, &mut mem, "AMediaCodec_dequeueOutputBuffer", &[codec, info, 0]),
        (-1i64) as u64
    );

    assert_eq!(call(&mut hle, &mut mem, "AMediaCodec_getOutputFormat", &[codec]), fmt);
    let surf_out = s + 0x180;
    assert_eq!(call(&mut hle, &mut mem, "AMediaCodec_createInputSurface", &[codec, surf_out]), 0);
    assert_eq!(mem.read_u64(surf_out).unwrap(), 0xE650);
    assert_eq!(call(&mut hle, &mut mem, "AMediaCodec_flush", &[codec]), 0);
    assert_eq!(call(&mut hle, &mut mem, "AMediaCodec_release", &[codec]), 0);
    assert_eq!(
        call(&mut hle, &mut mem, "AMediaCodec_start", &[codec]),
        (-10004i64) as u64
    );

    // AMediaExtractor
    let ex = call(&mut hle, &mut mem, "AMediaExtractor_new", &[]);
    assert_ne!(ex, 0);
    assert_eq!(call(&mut hle, &mut mem, "AMediaExtractor_getTrackCount", &[ex]), 1);
    let track_fmt = s + 0x1a0;
    assert_eq!(call(&mut hle, &mut mem, "AMediaExtractor_getTrackFormat", &[ex, 0, track_fmt]), 0);
    assert_ne!(mem.read_u64(track_fmt).unwrap(), 0);
    assert_eq!(call(&mut hle, &mut mem, "AMediaExtractor_selectTrack", &[ex, 0]), 0);
    let sample_buf = s + 0x1c0;
    assert_eq!(
        call(&mut hle, &mut mem, "AMediaExtractor_readSampleData", &[ex, sample_buf, 0, 16]),
        (-1i64) as u64
    );
    assert_eq!(call(&mut hle, &mut mem, "AMediaExtractor_advance", &[ex]), 0);
    assert_eq!(call(&mut hle, &mut mem, "AMediaExtractor_delete", &[ex]), 0);

    // AMediaCodecList
    let list = call(&mut hle, &mut mem, "AMediaCodecList_new", &[]);
    assert_ne!(list, 0);
    assert_eq!(call(&mut hle, &mut mem, "AMediaCodecList_getCodecCount", &[list]), 2);
    let dec_name = call(&mut hle, &mut mem, "AMediaCodecList_getCodecName", &[list, 0]);
    assert_eq!(read_cstr_at(&mem, dec_name), "c2.android.avc.decoder");
    assert_eq!(call(&mut hle, &mut mem, "AMediaCodecList_getCodecName", &[list, 9]), 0);

    // AAudio builder + stream lifecycle (routes through AudioState)
    let builder_out = s + 0x200;
    assert_eq!(call(&mut hle, &mut mem, "AAudio_createStreamBuilder", &[builder_out]), 0);
    let builder = mem.read_u64(builder_out).unwrap();
    assert_ne!(builder, 0);
    assert_eq!(call(&mut hle, &mut mem, "AAudioStreamBuilder_setSampleRate", &[builder, 48_000]), 0);
    assert_eq!(
        call(&mut hle, &mut mem, "AAudioStreamBuilder_setChannelCount", &[builder, 2]),
        0
    );
    let stream_out = s + 0x220;
    assert_eq!(
        call(&mut hle, &mut mem, "AAudioStreamBuilder_openStream", &[builder, stream_out]),
        0
    );
    let stream = mem.read_u64(stream_out).unwrap();
    assert_ne!(stream, 0);
    assert_eq!(call(&mut hle, &mut mem, "AAudioStream_getSampleRate", &[stream]), 48_000);
    assert_eq!(call(&mut hle, &mut mem, "AAudioStream_getChannelCount", &[stream]), 2);
    assert_eq!(call(&mut hle, &mut mem, "AAudioStream_getFormat", &[stream]), 1);
    assert_eq!(call(&mut hle, &mut mem, "AAudioStream_getState", &[stream]), 1);
    assert_eq!(call(&mut hle, &mut mem, "AAudioStream_requestStart", &[stream]), 0);
    assert_eq!(call(&mut hle, &mut mem, "AAudioStream_getState", &[stream]), 3);

    let pcm = s + 0x240;
    mem.write_bytes(pcm, &[0u8; 64]).unwrap();
    assert_eq!(call(&mut hle, &mut mem, "AAudioStream_write", &[stream, pcm, 16]), 16);
    assert_eq!(call(&mut hle, &mut mem, "AAudioStream_getFramesWritten", &[stream]), 16);
    assert_eq!(call(&mut hle, &mut mem, "AAudioStream_read", &[stream, pcm, 8, 0]), 8);
    assert_eq!(call(&mut hle, &mut mem, "AAudioStream_requestPause", &[stream]), 0);
    let next_state = s + 0x280;
    assert_eq!(
        call(&mut hle, &mut mem, "AAudioStream_waitForStateChange", &[stream, 3, next_state, 0]),
        0
    );
    assert_eq!(mem.read_u32(next_state).unwrap(), 3);
    assert_eq!(call(&mut hle, &mut mem, "AAudioStream_requestStop", &[stream]), 0);
    assert_eq!(call(&mut hle, &mut mem, "AAudioStream_getState", &[stream]), 1);
    assert_eq!(call(&mut hle, &mut mem, "AAudioStream_close", &[stream]), 0);
    assert_eq!(call(&mut hle, &mut mem, "AAudioStream_requestStart", &[stream]), (-899i64) as u64);
}

#[test]
fn networking_errno_stubs() {
    let (mut hle, mut mem, s) = fresh();

    // errno cell starts at 0
    assert_eq!(errno_value(&mut hle, &mut mem), 0);

    // socket() reports sane errno values, no host socket is created
    assert_eq!(call(&mut hle, &mut mem, "socket", &[2, 1, 0]), (-1i64) as u64);
    assert_eq!(errno_value(&mut hle, &mut mem), 38);
    assert_eq!(hle.current_errno(), 38);
    assert_eq!(call(&mut hle, &mut mem, "socket", &[10, 1, 0]), (-1i64) as u64);
    assert_eq!(errno_value(&mut hle, &mut mem), 97);

    // fd-based calls fail with EBADF
    let addr = s + 0x100;
    assert_eq!(call(&mut hle, &mut mem, "connect", &[3, addr, 16]), (-1i64) as u64);
    assert_eq!(errno_value(&mut hle, &mut mem), 9);
    assert_eq!(call(&mut hle, &mut mem, "send", &[3, addr, 4, 0]), (-1i64) as u64);
    assert_eq!(call(&mut hle, &mut mem, "recv", &[3, addr, 4, 0]), (-1i64) as u64);
    assert_eq!(call(&mut hle, &mut mem, "shutdown", &[3, 2]), (-1i64) as u64);
    assert_eq!(errno_value(&mut hle, &mut mem), 9);
    assert_eq!(call(&mut hle, &mut mem, "close", &[3]), 0);
    assert_eq!(call(&mut hle, &mut mem, "poll", &[0, 0, 0]), 0);
    assert_eq!(call(&mut hle, &mut mem, "select", &[0, 0, 0, 0, 0]), 0);

    // byte order helpers
    assert_eq!(call(&mut hle, &mut mem, "htons", &[0x1234]), 0x3412);
    assert_eq!(call(&mut hle, &mut mem, "ntohs", &[0x3412]), 0x1234);
    assert_eq!(call(&mut hle, &mut mem, "htonl", &[0x1234_5678]), 0x7856_3412);
    assert_eq!(call(&mut hle, &mut mem, "ntohl", &[0x7856_3412]), 0x1234_5678);

    // inet_addr / inet_pton / inet_ntop
    let ip_str = put_str(&mut mem, s + 0x120, "1.2.3.4");
    assert_eq!(call(&mut hle, &mut mem, "inet_addr", &[ip_str]), 0x0102_0304);
    let bad = put_str(&mut mem, s + 0x140, "1.2.3");
    assert_eq!(call(&mut hle, &mut mem, "inet_addr", &[bad]), 0xFFFF_FFFF);

    let pton_src = put_str(&mut mem, s + 0x160, "10.0.0.7");
    let pton_dst = s + 0x180;
    assert_eq!(call(&mut hle, &mut mem, "inet_pton", &[2, pton_src, pton_dst]), 1);
    let mut octets = [0u8; 4];
    mem.read_bytes(pton_dst, &mut octets).unwrap();
    assert_eq!(octets, [10, 0, 0, 7]);
    let bad_src = put_str(&mut mem, s + 0x1a0, "10.0.0");
    assert_eq!(call(&mut hle, &mut mem, "inet_pton", &[2, bad_src, pton_dst]), 0);
    let v6_src = put_str(&mut mem, s + 0x1c0, "::1");
    assert_eq!(call(&mut hle, &mut mem, "inet_pton", &[10, v6_src, pton_dst]), (-1i64) as u64);
    assert_eq!(errno_value(&mut hle, &mut mem), 97);

    let ntop_dst = s + 0x1e0;
    assert_eq!(call(&mut hle, &mut mem, "inet_ntop", &[2, pton_dst, ntop_dst, 32]), ntop_dst);
    assert_eq!(read_cstr_at(&mem, ntop_dst), "10.0.0.7");
    assert_eq!(call(&mut hle, &mut mem, "inet_ntop", &[2, pton_dst, ntop_dst, 4]), 0);
    assert_eq!(errno_value(&mut hle, &mut mem), 28);

    // getaddrinfo family: no host resolution, EAI_NONAME + ENETUNREACH
    let node = put_str(&mut mem, s + 0x220, "example.invalid");
    let res = s + 0x240;
    mem.write_u64(res, 0xDEAD).unwrap();
    assert_eq!(
        call(&mut hle, &mut mem, "getaddrinfo", &[node, 0, 0, res]),
        (-2i64) as u64
    );
    assert_eq!(mem.read_u64(res).unwrap(), 0);
    assert_eq!(errno_value(&mut hle, &mut mem), 101);
    let gai = call(&mut hle, &mut mem, "gai_strerror", &[(-2i64) as u64]);
    assert_eq!(read_cstr_at(&mem, gai), "Name or service not known");
    assert_eq!(call(&mut hle, &mut mem, "freeaddrinfo", &[0]), 0);
    assert_eq!(call(&mut hle, &mut mem, "gethostbyname", &[node]), 0);
    assert_eq!(errno_value(&mut hle, &mut mem), 2);

    let h_result = s + 0x260;
    let h_err = s + 0x268;
    assert_eq!(
        call(&mut hle, &mut mem, "gethostbyname_r", &[node, s + 0x280, s + 0x300, 64, h_result, h_err]),
        1
    );
    assert_eq!(mem.read_u64(h_result).unwrap(), 0);
    assert_eq!(mem.read_u32(h_err).unwrap(), 1);

    let ifap = s + 0x380;
    assert_eq!(call(&mut hle, &mut mem, "getifaddrs", &[ifap]), (-1i64) as u64);
    assert_eq!(errno_value(&mut hle, &mut mem), 38);
    assert_eq!(call(&mut hle, &mut mem, "freeifaddrs", &[0]), 0);
    assert_eq!(call(&mut hle, &mut mem, "if_nametoindex", &[0]), 0);
    assert_eq!(errno_value(&mut hle, &mut mem), 19);

    // strerror / strerror_r map the errno constants we emit
    let msg = call(&mut hle, &mut mem, "strerror", &[97]);
    assert_eq!(read_cstr_at(&mem, msg), "Address family not supported by protocol");
    let err_buf = s + 0x3a0;
    assert_eq!(call(&mut hle, &mut mem, "strerror_r", &[9, err_buf, 32]), 0);
    assert_eq!(read_cstr_at(&mem, err_buf), "Bad file descriptor");
}
