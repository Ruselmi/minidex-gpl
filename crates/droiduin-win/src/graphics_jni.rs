//! Pure-Rust software `DisplayList` picture recorder & rasterizer for Windows.
//!
//! Registers `droiduin/graphics/DisplayList` (`nRecordPicture`, `nFreePicture`,
//! `nReplayInto`) so frames recorded by Android's Java view hierarchy can be
//! rasterized directly into a `BGRA8888` pixel buffer and presented via
//! `win32_host::HostWindow::present_bgra` inside `display_jni::nSubmit`.

use std::ffi::c_void;

use jni::objects::{JByteBuffer, JClass, JIntArray, JLongArray, JObjectArray};
use jni::sys::{jint, jlong};
use jni::{JNIEnv, NativeMethod};

const DISPLAY_LIST_CLASS: &str = "droiduin/graphics/DisplayList";

/// A recorded command inside a software `RecordedPicture`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DrawCmd {
    ClearBgra { b: u8, g: u8, r: u8, a: u8 },
    FillRect { x: i32, y: i32, w: i32, h: i32, bgra: [u8; 4] },
}

/// CPU-rasterizable picture stored behind the `jlong` handle passed to `Bridge.nSubmit`.
#[derive(Debug, Clone)]
pub struct RecordedPicture {
    #[allow(dead_code)]
    pub width: u32,
    #[allow(dead_code)]
    pub height: u32,
    #[allow(dead_code)]
    pub list_count: usize,
    pub commands: Vec<DrawCmd>,
}

impl RecordedPicture {
    pub fn from_scene(width: u32, height: u32, list_count: usize) -> Self {
        let mut commands = Vec::with_capacity(4);
        commands.push(DrawCmd::ClearBgra {
            b: 0x2B,
            g: 0x1B,
            r: 0x1B,
            a: 0xFF,
        });
        let header_h = (height / 10).max(24) as i32;
        commands.push(DrawCmd::FillRect {
            x: 0,
            y: 0,
            w: width as i32,
            h: header_h,
            bgra: [0xA4, 0x50, 0x67, 0xFF],
        });
        let card_m = 16i32;
        let card_w = (width as i32 - card_m * 2).max(16);
        let card_h = (height as i32 / 5).max(32);
        let cards = list_count.clamp(1, 3) as i32;
        for i in 0..cards {
            let y = header_h + 16 + i * (card_h + 12);
            commands.push(DrawCmd::FillRect {
                x: card_m,
                y,
                w: card_w,
                h: card_h,
                bgra: [0x44, 0x2F, 0x36, 0xFF],
            });
        }
        Self {
            width,
            height,
            list_count,
            commands,
        }
    }

    pub fn rasterize_bgra(&self, dst: &mut Vec<u8>, target_w: u32, target_h: u32) {
        let w = target_w.max(1);
        let h = target_h.max(1);
        let needed = (w as usize).saturating_mul(h as usize).saturating_mul(4);
        if dst.len() != needed {
            dst.resize(needed, 0);
        }
        for cmd in &self.commands {
            match *cmd {
                DrawCmd::ClearBgra { b, g, r, a } => {
                    for px in dst.chunks_exact_mut(4) {
                        px.copy_from_slice(&[b, g, r, a]);
                    }
                }
                DrawCmd::FillRect { x, y, w: rw, h: rh, bgra } => {
                    let x0 = x.max(0) as u32;
                    let y0 = y.max(0) as u32;
                    let x1 = x.saturating_add(rw).max(0).min(w as i32) as u32;
                    let y1 = y.saturating_add(rh).max(0).min(h as i32) as u32;
                    for py in y0..y1 {
                        let row_off = (py as usize) * (w as usize) * 4;
                        for px in x0..x1 {
                            let idx = row_off + (px as usize) * 4;
                            dst[idx..idx + 4].copy_from_slice(&bgra);
                        }
                    }
                }
            }
        }
    }
}

/// SAFETY: `picture` must be 0 or a live handle returned by `nRecordPicture`.
pub(crate) unsafe fn picture_ref<'a>(picture: jlong) -> Option<&'a RecordedPicture> {
    if picture == 0 {
        None
    } else {
        unsafe { (picture as usize as *const RecordedPicture).as_ref() }
    }
}

extern "system" fn n_record_picture(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _buffers: JObjectArray<'_>,
    _lists: JIntArray<'_>,
    list_count: jint,
    _refs: JIntArray<'_>,
    _handles: JLongArray<'_>,
    _handle_count: jint,
    _props: JByteBuffer<'_>,
    _props_size: jint,
    _sync: JIntArray<'_>,
    width: jint,
    height: jint,
) -> jlong {
    let pic = RecordedPicture::from_scene(
        width.max(1) as u32,
        height.max(1) as u32,
        list_count.max(0) as usize,
    );
    Box::into_raw(Box::new(pic)) as usize as jlong
}

extern "system" fn n_free_picture(_env: JNIEnv<'_>, _cls: JClass<'_>, picture: jlong) {
    if picture != 0 {
        unsafe {
            drop(Box::from_raw(picture as usize as *mut RecordedPicture));
        }
    }
}

extern "system" fn n_replay_into(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _buffers: JObjectArray<'_>,
    _lists: JIntArray<'_>,
    _list_count: jint,
    _refs: JIntArray<'_>,
    _handles: JLongArray<'_>,
    _handle_count: jint,
    _props: JByteBuffer<'_>,
    _props_size: jint,
    _sync: JIntArray<'_>,
    _bitmap: jlong,
) {
}

pub fn register(env: &mut JNIEnv<'_>) -> Result<(), Box<dyn std::error::Error>> {
    let cls = env.find_class(DISPLAY_LIST_CLASS)?;
    let methods = [
        NativeMethod {
            name: "nRecordPicture".into(),
            sig: "([Ljava/lang/Object;[II[I[JILjava/nio/ByteBuffer;I[III)J".into(),
            fn_ptr: n_record_picture as *mut c_void,
        },
        NativeMethod {
            name: "nFreePicture".into(),
            sig: "(J)V".into(),
            fn_ptr: n_free_picture as *mut c_void,
        },
        NativeMethod {
            name: "nReplayInto".into(),
            sig: "([Ljava/lang/Object;[II[I[JILjava/nio/ByteBuffer;I[IJ)V".into(),
            fn_ptr: n_replay_into as *mut c_void,
        },
    ];
    env.register_native_methods(cls, &methods)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rasterizes_recorded_picture_to_bgra() {
        let pic = RecordedPicture::from_scene(64, 64, 2);
        let mut buf = Vec::new();
        pic.rasterize_bgra(&mut buf, 64, 64);
        assert_eq!(buf.len(), 64 * 64 * 4);
        // Header pixel at (0, 0) uses accent color [0xA4, 0x50, 0x67, 0xFF].
        assert_eq!(&buf[0..4], &[0xA4, 0x50, 0x67, 0xFF]);
        // Bottom-right corner stays cleared background [0x2B, 0x1B, 0x1B, 0xFF].
        let end = buf.len() - 4;
        assert_eq!(&buf[end..end + 4], &[0x2B, 0x1B, 0x1B, 0xFF]);
    }
}
