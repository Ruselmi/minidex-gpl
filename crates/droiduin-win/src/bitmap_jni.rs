//! Windows-native PNG + 9-patch (`npTc`) decoder and `android.graphics.Bitmap` JNI backend.
//!
//! Unblocks `AssetManager.nativeDecodeImage` and `NinePatchDrawable.inflate` without
//! Linux/Skia dependencies using the `png` crate already present in `Cargo.lock`.

use std::ffi::c_void;
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::ptr;
use std::sync::{Arc, Mutex};

use jni::objects::{
    JByteArray, JByteBuffer, JClass, JFloatArray, JIntArray, JObject, JValue,
};
use jni::sys::{jboolean, jbyteArray, jint, jlong};
use jni::{JNIEnv, NativeMethod};

const BITMAP_CLASS: &str = "android/graphics/Bitmap";
const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
const NPTC_HEADER: usize = 32;

/// AOSP `Bitmap.Config.ARGB_8888.ordinal()`.
pub const CONFIG_ARGB_8888: i32 = 3;

#[derive(Debug, Clone)]
pub struct WinBitmap {
    pub width: u32,
    pub height: u32,
    pub config: i32,
    pub has_alpha: bool,
    pub pixels: Vec<u8>,
    pub nine_patch: Option<Vec<u8>>,
}

impl WinBitmap {
    pub fn new(width: u32, height: u32, config: i32, has_alpha: bool) -> Self {
        let len = (width as usize).saturating_mul(height as usize).saturating_mul(4);
        Self {
            width,
            height,
            config,
            has_alpha,
            pixels: vec![0u8; len],
            nine_patch: None,
        }
    }

    pub fn opaque(&self) -> bool {
        if !self.has_alpha {
            return true;
        }
        self.pixels.chunks_exact(4).all(|px| px[3] == 0xFF)
    }

    pub fn into_handle(self) -> jlong {
        Arc::into_raw(Arc::new(Mutex::new(self))) as usize as jlong
    }

    pub fn get_pixel(&self, x: i32, y: i32) -> i32 {
        if x < 0 || y < 0 || x as u32 >= self.width || y as u32 >= self.height {
            return 0;
        }
        let idx = ((y as usize) * (self.width as usize) + (x as usize)) * 4;
        let [r, g, b, a] = [
            self.pixels[idx] as u32,
            self.pixels[idx + 1] as u32,
            self.pixels[idx + 2] as u32,
            self.pixels[idx + 3] as u32,
        ];
        ((a << 24) | (r << 16) | (g << 8) | b) as i32
    }

    pub fn set_pixel(&mut self, x: i32, y: i32, argb: i32) {
        if x < 0 || y < 0 || x as u32 >= self.width || y as u32 >= self.height {
            return;
        }
        let u = argb as u32;
        let idx = ((y as usize) * (self.width as usize) + (x as usize)) * 4;
        self.pixels[idx] = ((u >> 16) & 0xFF) as u8;
        self.pixels[idx + 1] = ((u >> 8) & 0xFF) as u8;
        self.pixels[idx + 2] = (u & 0xFF) as u8;
        self.pixels[idx + 3] = ((u >> 24) & 0xFF) as u8;
    }
}

fn be_u32(d: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(d.get(at..at + 4)?.try_into().ok()?))
}

/// Parses an aapt2 `npTc` chunk and serializes it to Android's little-endian
/// `Bitmap.getNinePatchChunk()` layout (see `crates/droiduin/src/natives/graphics/ninepatch.rs`).
pub fn find_nine_patch(data: &[u8]) -> Option<Vec<u8>> {
    let mut r = Cursor::new(data);
    let mut head = [0u8; 8];
    r.read_exact(&mut head).ok()?;
    if head != PNG_SIGNATURE {
        return None;
    }
    loop {
        r.read_exact(&mut head).ok()?;
        let len = u32::from_be_bytes(head[..4].try_into().ok()?);
        match &head[4..] {
            b"npTc" => {
                let mut body = Vec::new();
                r.take(u64::from(len)).read_to_end(&mut body).ok()?;
                if body.len() != len as usize {
                    return None;
                }
                let nx = *body.get(1)? as usize;
                let ny = *body.get(2)? as usize;
                let nc = *body.get(3)? as usize;
                if nx % 2 != 0 || ny % 2 != 0 || body.len() < NPTC_HEADER + 4 * (nx + ny + nc) {
                    return None;
                }
                let mut out = Vec::with_capacity(NPTC_HEADER + 4 * (nx + ny + nc));
                out.extend([1, nx as u8, ny as u8, nc as u8]);
                let x_off = NPTC_HEADER as u32;
                let y_off = x_off + 4 * nx as u32;
                let c_off = y_off + 4 * ny as u32;
                out.extend(x_off.to_le_bytes());
                out.extend(y_off.to_le_bytes());
                for p_off in [12usize, 16, 20, 24] {
                    out.extend((be_u32(&body, p_off)? as i32).to_le_bytes());
                }
                out.extend(c_off.to_le_bytes());
                for k in 0..nx {
                    out.extend((be_u32(&body, NPTC_HEADER + 4 * k)? as i32).to_le_bytes());
                }
                let y_start = NPTC_HEADER + 4 * nx;
                for k in 0..ny {
                    out.extend((be_u32(&body, y_start + 4 * k)? as i32).to_le_bytes());
                }
                let c_start = y_start + 4 * ny;
                for k in 0..nc {
                    out.extend(be_u32(&body, c_start + 4 * k)?.to_le_bytes());
                }
                return Some(out);
            }
            b"IDAT" | b"IEND" => return None,
            _ => {
                r.seek(SeekFrom::Current(i64::from(len) + 4)).ok()?;
            }
        }
    }
}

/// Decodes PNG bytes (including optional `npTc` nine-patch chunk) into RGBA8888 `WinBitmap`.
pub fn decode_png(bytes: &[u8]) -> Option<WinBitmap> {
    let nine_patch = find_nine_patch(bytes);
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let buf_size = reader.output_buffer_size()?;
    let mut raw = vec![0u8; buf_size];
    let info = reader.next_frame(&mut raw).ok()?;
    raw.truncate(info.buffer_size());

    let (w, h) = (info.width, info.height);
    let px_count = (w as usize).saturating_mul(h as usize);
    let (pixels, has_alpha) = match info.color_type {
        png::ColorType::Rgba => (raw, true),
        png::ColorType::Rgb => {
            let mut rgba = Vec::with_capacity(px_count * 4);
            for rgb in raw.chunks_exact(3) {
                rgba.extend_from_slice(&[rgb[0], rgb[1], rgb[2], 0xFF]);
            }
            (rgba, false)
        }
        png::ColorType::GrayscaleAlpha => {
            let mut rgba = Vec::with_capacity(px_count * 4);
            for ga in raw.chunks_exact(2) {
                rgba.extend_from_slice(&[ga[0], ga[0], ga[0], ga[1]]);
            }
            (rgba, true)
        }
        png::ColorType::Grayscale => {
            let mut rgba = Vec::with_capacity(px_count * 4);
            for &g in &raw {
                rgba.extend_from_slice(&[g, g, g, 0xFF]);
            }
            (rgba, false)
        }
        png::ColorType::Indexed => return None,
    };

    Some(WinBitmap {
        width: w,
        height: h,
        config: CONFIG_ARGB_8888,
        has_alpha,
        pixels,
        nine_patch,
    })
}

unsafe fn with_bmp<R>(handle: jlong, f: impl FnOnce(&mut WinBitmap) -> R) -> Option<R> {
    if handle == 0 {
        return None;
    }
    let arc = unsafe { &*(handle as usize as *const Mutex<WinBitmap>) };
    let mut guard = arc.lock().ok()?;
    Some(f(&mut guard))
}

pub(crate) fn copy_rgba(handle: jlong) -> Option<(u32, u32, Vec<u8>)> {
    unsafe { with_bmp(handle, |bmp| (bmp.width, bmp.height, bmp.pixels.clone())) }
}

extern "system" fn n_create(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    width: jint,
    height: jint,
    config: jint,
    has_alpha: jboolean,
) -> jlong {
    WinBitmap::new(
        width.max(1) as u32,
        height.max(1) as u32,
        config,
        has_alpha != 0,
    )
    .into_handle()
}

extern "system" fn n_free(_env: JNIEnv<'_>, _cls: JClass<'_>, handle: jlong) {
    if handle != 0 {
        unsafe {
            drop(Arc::from_raw(handle as usize as *const Mutex<WinBitmap>));
        }
    }
}

extern "system" fn n_retain(_env: JNIEnv<'_>, _cls: JClass<'_>, handle: jlong) {
    if handle != 0 {
        unsafe {
            Arc::increment_strong_count(handle as usize as *const Mutex<WinBitmap>);
        }
    }
}

extern "system" fn n_set_hardware(_env: JNIEnv<'_>, _cls: JClass<'_>, _handle: jlong) {}

extern "system" fn n_reconfigure(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    handle: jlong,
    width: jint,
    height: jint,
    config: jint,
    has_alpha: jboolean,
) -> jboolean {
    let needed = (width.max(1) as usize)
        .saturating_mul(height.max(1) as usize)
        .saturating_mul(4);
    unsafe {
        with_bmp(handle, |bmp| {
            if bmp.pixels.len() < needed {
                return false;
            }
            bmp.width = width.max(1) as u32;
            bmp.height = height.max(1) as u32;
            bmp.config = config;
            bmp.has_alpha = has_alpha != 0;
            true
        })
    }
    .unwrap_or(false) as jboolean
}

extern "system" fn n_copy(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    handle: jlong,
    width: jint,
    height: jint,
    _filter: jboolean,
) -> jlong {
    let copied = unsafe {
        with_bmp(handle, |bmp| {
            let mut c = bmp.clone();
            if width > 0 && height > 0 && (width as u32 != bmp.width || height as u32 != bmp.height) {
                let mut resized = vec![0u8; (width as usize) * (height as usize) * 4];
                for y in 0..height as u32 {
                    let sy = ((y as u64) * (bmp.height as u64) / (height as u64)) as u32;
                    for x in 0..width as u32 {
                        let sx = ((x as u64) * (bmp.width as u64) / (width as u64)) as u32;
                        let si = ((sy as usize) * (bmp.width as usize) + (sx as usize)) * 4;
                        let di = ((y as usize) * (width as usize) + (x as usize)) * 4;
                        resized[di..di + 4].copy_from_slice(&bmp.pixels[si..si + 4]);
                    }
                }
                c.width = width as u32;
                c.height = height as u32;
                c.pixels = resized;
            }
            c
        })
    };
    copied.map(WinBitmap::into_handle).unwrap_or(0)
}

extern "system" fn n_color_space(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _handle: jlong,
    _out: JFloatArray<'_>,
) {
}

extern "system" fn n_set_color_space(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _handle: jlong,
    _form: JFloatArray<'_>,
) {
}

extern "system" fn n_get_pixel(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    handle: jlong,
    x: jint,
    y: jint,
) -> jint {
    unsafe { with_bmp(handle, |bmp| bmp.get_pixel(x, y)) }.unwrap_or(0)
}

extern "system" fn n_set_pixel(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    handle: jlong,
    x: jint,
    y: jint,
    color: jint,
) {
    unsafe {
        let _ = with_bmp(handle, |bmp| bmp.set_pixel(x, y, color));
    }
}

extern "system" fn n_get_pixels(
    env: JNIEnv<'_>,
    _cls: JClass<'_>,
    handle: jlong,
    out: JIntArray<'_>,
    offset: jint,
    stride: jint,
    x: jint,
    y: jint,
    width: jint,
    height: jint,
) {
    if out.is_null() || width <= 0 || height <= 0 {
        return;
    }
    let mut rows = vec![0i32; width as usize];
    unsafe {
        let _ = with_bmp(handle, |bmp| {
            for ry in 0..height {
                for rx in 0..width {
                    rows[rx as usize] = bmp.get_pixel(x + rx, y + ry);
                }
                let start = offset + ry * stride;
                let _ = env.set_int_array_region(&out, start, &rows);
            }
        });
    }
}

extern "system" fn n_set_pixels(
    env: JNIEnv<'_>,
    _cls: JClass<'_>,
    handle: jlong,
    colors: JIntArray<'_>,
    offset: jint,
    stride: jint,
    x: jint,
    y: jint,
    width: jint,
    height: jint,
) {
    if colors.is_null() || width <= 0 || height <= 0 {
        return;
    }
    let mut rows = vec![0i32; width as usize];
    unsafe {
        let _ = with_bmp(handle, |bmp| {
            for ry in 0..height {
                let start = offset + ry * stride;
                if env.get_int_array_region(&colors, start, &mut rows).is_ok() {
                    for rx in 0..width {
                        bmp.set_pixel(x + rx, y + ry, rows[rx as usize]);
                    }
                }
            }
        });
    }
}

extern "system" fn n_erase(_env: JNIEnv<'_>, _cls: JClass<'_>, handle: jlong, color: jint) {
    let u = color as u32;
    let rgba = [
        ((u >> 16) & 0xFF) as u8,
        ((u >> 8) & 0xFF) as u8,
        (u & 0xFF) as u8,
        ((u >> 24) & 0xFF) as u8,
    ];
    unsafe {
        let _ = with_bmp(handle, |bmp| {
            for px in bmp.pixels.chunks_exact_mut(4) {
                px.copy_from_slice(&rgba);
            }
        });
    }
}

extern "system" fn n_nine_patch_chunk(
    env: JNIEnv<'_>,
    _cls: JClass<'_>,
    handle: jlong,
) -> jbyteArray {
    let chunk = unsafe { with_bmp(handle, |bmp| bmp.nine_patch.clone()) }.flatten();
    let Some(bytes) = chunk else {
        return ptr::null_mut();
    };
    env.byte_array_from_slice(&bytes)
        .map(|a| a.into_raw())
        .unwrap_or(ptr::null_mut())
}

extern "system" fn n_compress(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _handle: jlong,
    _format: jint,
    _quality: jint,
) -> jbyteArray {
    ptr::null_mut()
}

extern "system" fn n_copy_pixels_to(
    env: JNIEnv<'_>,
    _cls: JClass<'_>,
    handle: jlong,
    out: JByteArray<'_>,
) {
    if out.is_null() {
        return;
    }
    let len = env.get_array_length(&out).unwrap_or(0).max(0) as usize;
    unsafe {
        let _ = with_bmp(handle, |bmp| {
            let n = len.min(bmp.pixels.len());
            let signed: &[i8] = std::slice::from_raw_parts(bmp.pixels.as_ptr().cast(), n);
            let _ = env.set_byte_array_region(&out, 0, signed);
        });
    }
}

extern "system" fn n_copy_pixels_from(
    env: JNIEnv<'_>,
    _cls: JClass<'_>,
    handle: jlong,
    src: JByteArray<'_>,
) {
    if src.is_null() {
        return;
    }
    if let Ok(bytes) = env.convert_byte_array(&src) {
        unsafe {
            let _ = with_bmp(handle, |bmp| {
                let n = bytes.len().min(bmp.pixels.len());
                bmp.pixels[..n].copy_from_slice(&bytes[..n]);
            });
        }
    }
}

extern "system" fn n_read_direct(
    env: JNIEnv<'_>,
    _cls: JClass<'_>,
    handle: jlong,
    dst: JByteBuffer<'_>,
) {
    if dst.is_null() {
        return;
    }
    if let (Ok(ptr), Ok(cap)) = (
        env.get_direct_buffer_address(&dst),
        env.get_direct_buffer_capacity(&dst),
    ) && !ptr.is_null()
    {
        unsafe {
            let _ = with_bmp(handle, |bmp| {
                let n = cap.min(bmp.pixels.len());
                std::slice::from_raw_parts_mut(ptr, n).copy_from_slice(&bmp.pixels[..n]);
            });
        }
    }
}

extern "system" fn n_write_direct(
    env: JNIEnv<'_>,
    _cls: JClass<'_>,
    handle: jlong,
    src: JByteBuffer<'_>,
) {
    if src.is_null() {
        return;
    }
    if let (Ok(ptr), Ok(cap)) = (
        env.get_direct_buffer_address(&src),
        env.get_direct_buffer_capacity(&src),
    ) && !ptr.is_null()
    {
        unsafe {
            let _ = with_bmp(handle, |bmp| {
                let n = cap.min(bmp.pixels.len());
                bmp.pixels[..n].copy_from_slice(std::slice::from_raw_parts(ptr, n));
            });
        }
    }
}

pub fn register(env: &mut JNIEnv<'_>) -> Result<(), Box<dyn std::error::Error>> {
    macro_rules! m {
        ($name:literal, $sig:literal, $f:expr) => {
            NativeMethod {
                name: $name.into(),
                sig: $sig.into(),
                fn_ptr: $f as *mut c_void,
            }
        };
    }
    let cls = env.find_class(BITMAP_CLASS)?;
    env.register_native_methods(
        cls,
        &[
            m!("nCreate", "(IIIZ)J", n_create),
            m!("nFree", "(J)V", n_free),
            m!("nRetain", "(J)V", n_retain),
            m!("nSetHardware", "(J)V", n_set_hardware),
            m!("nReconfigure", "(JIIIZ)Z", n_reconfigure),
            m!("nCopy", "(JIIZ)J", n_copy),
            m!("nColorSpace", "(J[F)V", n_color_space),
            m!("nSetColorSpace", "(J[F)V", n_set_color_space),
            m!("nGetPixel", "(JII)I", n_get_pixel),
            m!("nSetPixel", "(JIII)V", n_set_pixel),
            m!("nGetPixels", "(J[IIIIIII)V", n_get_pixels),
            m!("nSetPixels", "(J[IIIIIII)V", n_set_pixels),
            m!("nErase", "(JI)V", n_erase),
            m!("nNinePatchChunk", "(J)[B", n_nine_patch_chunk),
            m!("nCompress", "(JII)[B", n_compress),
            m!("nCopyPixelsTo", "(J[B)V", n_copy_pixels_to),
            m!("nCopyPixelsFrom", "(J[B)V", n_copy_pixels_from),
            m!("nReadDirect", "(JLjava/nio/ByteBuffer;)V", n_read_direct),
            m!("nWriteDirect", "(JLjava/nio/ByteBuffer;)V", n_write_direct),
        ],
    )?;
    register_factory(env)?;
    Ok(())
}

fn decode_into_info(env: &JNIEnv<'_>, bytes: &[u8], info: &JIntArray<'_>) -> jlong {
    let mut bounds_only = false;
    if !info.is_null() {
        let mut req = [0i32; 4];
        if env.get_array_length(info).unwrap_or(0) >= 4
            && env.get_int_array_region(info, 0, &mut req).is_ok()
        {
            bounds_only = (req[3] & 1) != 0;
        }
    }
    let Some(bmp) = decode_png(bytes) else {
        return 0;
    };
    if !info.is_null() {
        let chunk_len = bmp.nine_patch.as_ref().map(|c| c.len() as jint).unwrap_or(0);
        let row = [
            bmp.width as jint,
            bmp.height as jint,
            jint::from(bmp.opaque()),
            chunk_len,
            1,
            bmp.config,
            0, // MIME_TYPES[0] = "image/png"
        ];
        let room = env.get_array_length(info).unwrap_or(0).max(0) as usize;
        let _ = env.set_int_array_region(info, 0, &row[..room.min(row.len())]);
    }
    if bounds_only {
        0
    } else {
        bmp.into_handle()
    }
}

extern "system" fn bf_n_decode(
    env: JNIEnv<'_>,
    _cls: JClass<'_>,
    data: JByteArray<'_>,
    offset: jint,
    length: jint,
    _color_space: JFloatArray<'_>,
    _reuse: jlong,
    info: JIntArray<'_>,
    _out_color_space: JFloatArray<'_>,
) -> jlong {
    if data.is_null() || offset < 0 || length <= 0 {
        return 0;
    }
    let Ok(all) = env.convert_byte_array(&data) else {
        return 0;
    };
    let start = offset as usize;
    let end = start.saturating_add(length as usize).min(all.len());
    if start >= end {
        return 0;
    }
    decode_into_info(&env, &all[start..end], &info)
}

extern "system" fn bf_n_decode_fd(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _fd: JObject<'_>,
    _keep_offset: jboolean,
    _color_space: JFloatArray<'_>,
    _reuse: jlong,
    _info: JIntArray<'_>,
    _out_color_space: JFloatArray<'_>,
) -> jlong {
    0
}

extern "system" fn bf_n_decode_fd_range(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _fd: JObject<'_>,
    _offset: jlong,
    _length: jlong,
    _color_space: JFloatArray<'_>,
    _reuse: jlong,
    _info: JIntArray<'_>,
    _out_color_space: JFloatArray<'_>,
) -> jlong {
    0
}

extern "system" fn bf_n_decode_stream(
    mut env: JNIEnv<'_>,
    _cls: JClass<'_>,
    stream: JObject<'_>,
    storage: JByteArray<'_>,
    _color_space: JFloatArray<'_>,
    _reuse: jlong,
    info: JIntArray<'_>,
    _out_color_space: JFloatArray<'_>,
) -> jlong {
    if stream.is_null() {
        return 0;
    }
    let buf = if !storage.is_null() && env.get_array_length(&storage).unwrap_or(0) > 0 {
        storage
    } else if let Ok(b) = env.new_byte_array(16 * 1024) {
        b
    } else {
        return 0;
    };
    let cap = env.get_array_length(&buf).unwrap_or(0).max(0) as usize;
    let mut chunk = vec![0i8; cap];
    let mut all = Vec::new();
    let buf_obj = JObject::from(buf);
    loop {
        let read_rc = env
            .call_method(&stream, "read", "([B)I", &[JValue::Object(&buf_obj)])
            .and_then(|v| v.i());
        match read_rc {
            Ok(n) if n > 0 => {
                let n = (n as usize).min(chunk.len());
                if env
                    .get_byte_array_region(JByteArray::from(env.new_local_ref(&buf_obj).unwrap()), 0, &mut chunk[..n])
                    .is_ok()
                {
                    all.extend(chunk[..n].iter().map(|&b| b as u8));
                } else {
                    break;
                }
            }
            Ok(_) => break,
            Err(_) => {
                let _ = env.exception_clear();
                break;
            }
        }
    }
    if all.is_empty() {
        return 0;
    }
    decode_into_info(&env, &all, &info)
}

extern "system" fn bf_n_decode_asset(
    env: JNIEnv<'_>,
    _cls: JClass<'_>,
    asset: jlong,
    _color_space: JFloatArray<'_>,
    _reuse: jlong,
    info: JIntArray<'_>,
    _out_color_space: JFloatArray<'_>,
) -> jlong {
    let Some(bytes) = crate::resources::read_asset_remaining(asset) else {
        return 0;
    };
    decode_into_info(&env, &bytes, &info)
}

fn register_factory(env: &mut JNIEnv<'_>) -> Result<(), Box<dyn std::error::Error>> {
    macro_rules! m {
        ($name:literal, $sig:literal, $f:expr) => {
            NativeMethod {
                name: $name.into(),
                sig: $sig.into(),
                fn_ptr: $f as *mut c_void,
            }
        };
    }
    let cls = env.find_class("android/graphics/BitmapFactory")?;
    env.register_native_methods(
        cls,
        &[
            m!("nDecode", "([BII[FJ[I[F)J", bf_n_decode),
            m!(
                "nDecodeFd",
                "(Ljava/io/FileDescriptor;Z[FJ[I[F)J",
                bf_n_decode_fd
            ),
            m!(
                "nDecodeFdRange",
                "(Ljava/io/FileDescriptor;JJ[FJ[I[F)J",
                bf_n_decode_fd_range
            ),
            m!(
                "nDecodeStream",
                "(Ljava/io/InputStream;[B[FJ[I[F)J",
                bf_n_decode_stream
            ),
            m!("nDecodeAsset", "(J[FJ[I[F)J", bf_n_decode_asset),
        ],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode_test_png() -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut out, 2, 2);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            let pixels = [
                0xFF, 0x00, 0x00, 0xFF, // red
                0x00, 0xFF, 0x00, 0xFF, // green
                0x00, 0x00, 0xFF, 0xFF, // blue
                0xFF, 0xFF, 0xFF, 0x80, // translucent white
            ];
            writer.write_image_data(&pixels).unwrap();
        }
        out
    }

    #[test]
    fn decodes_png_rgba_pixels() {
        let png_bytes = encode_test_png();
        let bmp = decode_png(&png_bytes).expect("decode_png failed");
        assert_eq!(bmp.width, 2);
        assert_eq!(bmp.height, 2);
        assert_eq!(bmp.config, CONFIG_ARGB_8888);
        assert!(!bmp.opaque());
        assert_eq!(bmp.get_pixel(0, 0) as u32, 0xFFFF_0000);
        assert_eq!(bmp.get_pixel(1, 0) as u32, 0xFF00_FF00);
        assert_eq!(bmp.get_pixel(0, 1) as u32, 0xFF00_00FF);
    }

    #[test]
    fn parses_synthetic_nptc_chunk() {
        let mut data = Vec::new();
        data.extend_from_slice(&PNG_SIGNATURE);
        let mut body = vec![0u8; NPTC_HEADER + 4 * (2 + 2 + 1)];
        body[1] = 2; // nx
        body[2] = 2; // ny
        body[3] = 1; // nc
        body[12..16].copy_from_slice(&4u32.to_be_bytes()); // padL
        body[16..20].copy_from_slice(&5u32.to_be_bytes()); // padR
        body[20..24].copy_from_slice(&6u32.to_be_bytes()); // padT
        body[24..28].copy_from_slice(&7u32.to_be_bytes()); // padB
        body[NPTC_HEADER..NPTC_HEADER + 4].copy_from_slice(&1u32.to_be_bytes());
        body[NPTC_HEADER + 4..NPTC_HEADER + 8].copy_from_slice(&3u32.to_be_bytes());
        body[NPTC_HEADER + 8..NPTC_HEADER + 12].copy_from_slice(&2u32.to_be_bytes());
        body[NPTC_HEADER + 12..NPTC_HEADER + 16].copy_from_slice(&4u32.to_be_bytes());
        body[NPTC_HEADER + 16..NPTC_HEADER + 20].copy_from_slice(&1u32.to_be_bytes());
        data.extend_from_slice(&(body.len() as u32).to_be_bytes());
        data.extend_from_slice(b"npTc");
        data.extend_from_slice(&body);
        data.extend_from_slice(&0u32.to_be_bytes()); // CRC placeholder
        data.extend_from_slice(&0u32.to_be_bytes());
        data.extend_from_slice(b"IEND");

        let chunk = find_nine_patch(&data).expect("npTc should parse");
        assert_eq!(&chunk[0..4], &[1, 2, 2, 1]);
        assert_eq!(i32::from_le_bytes(chunk[12..16].try_into().unwrap()), 4);
        assert_eq!(i32::from_le_bytes(chunk[16..20].try_into().unwrap()), 5);
    }
}
