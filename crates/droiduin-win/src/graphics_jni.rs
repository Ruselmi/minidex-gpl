//! Software `DisplayList` opcode decoder & rasterizer for Windows.
//!
//! Registers `droiduin/graphics/DisplayList` (`nRecordPicture`, `nFreePicture`,
//! `nReplayInto`) and decodes the 4-byte-aligned little-endian `Op.java` stream
//! into alpha-blended `BGRA8888` draw commands presented to Win32 `HWND` via
//! `win32_host::HostWindow::present_bgra` inside `display_jni::nSubmit`.

use std::ffi::c_void;

use jni::objects::{JByteBuffer, JClass, JIntArray, JLongArray, JObjectArray};
use jni::sys::{jint, jlong};
use jni::{JNIEnv, NativeMethod};

const DISPLAY_LIST_CLASS: &str = "droiduin/graphics/DisplayList";
const PAINT_SLOTS: usize = 16;

// Op codes matching framework/src/droiduin/graphics/Op.java.
const OP_SAVE: u8 = 1;
const OP_RESTORE: u8 = 4;
const OP_RESTORE_TO_COUNT: u8 = 5;
const OP_TRANSLATE: u8 = 6;
const OP_SCALE: u8 = 7;
const OP_CLIP_RECT: u8 = 12;
const OP_DRAW_COLOR: u8 = 14;
const OP_DRAW_PAINT: u8 = 15;
const OP_DRAW_RECT: u8 = 16;
const OP_DRAW_RRECT: u8 = 17;
const OP_DRAW_OVAL: u8 = 18;
const OP_DRAW_CIRCLE: u8 = 19;
const OP_DRAW_LINE: u8 = 21;
const OP_DRAW_POINTS: u8 = 22;
const OP_DRAW_PATH: u8 = 23;
const OP_DRAW_TEXT: u8 = 24;
const OP_PAINT: u8 = 25;
const OP_DRAW_IMAGE_RECT: u8 = 26;

#[derive(Debug, Clone, Copy, PartialEq)]
struct CanvasState {
    tx: f32,
    ty: f32,
    sx: f32,
    sy: f32,
    clip: Option<[f32; 4]>,
}

/// A recorded command inside a software `RecordedPicture`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DrawCmd {
    ClearBgra {
        b: u8,
        g: u8,
        r: u8,
        a: u8,
    },
    FillRect {
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        bgra: [u8; 4],
    },
    FillOval {
        l: i32,
        t: i32,
        r: i32,
        b: i32,
        bgra: [u8; 4],
    },
    FillCircle {
        cx: i32,
        cy: i32,
        radius: i32,
        bgra: [u8; 4],
    },
    DrawLine {
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
        bgra: [u8; 4],
    },
    DrawText {
        x: i32,
        y: i32,
        text: String,
        bgra: [u8; 4],
    },
    BlitImage {
        src_w: u32,
        src_h: u32,
        rgba: Vec<u8>,
        src: [i32; 4],
        dst: [i32; 4],
    },
}

/// Minimal 5x7 uppercase/digit/symbol bitmap font rows (MSB = left pixel).
fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0E],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x12, 0x12, 0x0C],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x11, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F],
        '3' => [0x1E, 0x01, 0x01, 0x0E, 0x01, 0x01, 0x1E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x0E, 0x10, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x01, 0x0E],
        ' ' => [0x00; 7],
        '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C],
        ':' => [0x00, 0x0C, 0x0C, 0x00, 0x0C, 0x0C, 0x00],
        _ => [0x1F, 0x11, 0x11, 0x11, 0x11, 0x11, 0x1F],
    }
}

fn argb_to_bgra(argb: u32) -> [u8; 4] {
    let a = ((argb >> 24) & 0xFF) as u8;
    let r = ((argb >> 16) & 0xFF) as u8;
    let g = ((argb >> 8) & 0xFF) as u8;
    let b = (argb & 0xFF) as u8;
    [b, g, r, a]
}

fn blend_pixel(dst: &mut [u8], src: [u8; 4]) {
    let sa = src[3] as u32;
    if sa == 0 {
        return;
    }
    if sa == 255 {
        dst.copy_from_slice(&src);
        return;
    }
    let inv = 255 - sa;
    dst[0] = ((src[0] as u32 * sa + dst[0] as u32 * inv) / 255) as u8;
    dst[1] = ((src[1] as u32 * sa + dst[1] as u32 * inv) / 255) as u8;
    dst[2] = ((src[2] as u32 * sa + dst[2] as u32 * inv) / 255) as u8;
    dst[3] = (sa + (dst[3] as u32 * inv) / 255).min(255) as u8;
}

fn read_u32(bytes: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(off..off + 4)?.try_into().ok()?))
}

fn read_f32(bytes: &[u8], off: usize) -> Option<f32> {
    Some(f32::from_bits(read_u32(bytes, off)?))
}

/// Decodes a `DisplayList` (`Op.java`) binary stream into software draw commands.
#[allow(dead_code)]
pub fn decode_display_list(bytes: &[u8]) -> Vec<DrawCmd> {
    decode_display_list_with_handles(bytes, &[])
}

pub fn decode_display_list_with_handles(bytes: &[u8], handles: &[jni::sys::jlong]) -> Vec<DrawCmd> {
    let mut cmds = Vec::new();
    let mut paints = [[0x00, 0x00, 0x00, 0xFF]; PAINT_SLOTS];
    let mut stack = vec![CanvasState {
        tx: 0.0,
        ty: 0.0,
        sx: 1.0,
        sy: 1.0,
        clip: None,
    }];
    let mut off = 0usize;

    while let Some(header) = read_u32(bytes, off) {
        let op = (header & 0xFF) as u8;
        let arg = ((header >> 8) as usize) % PAINT_SLOTS;
        off += 4;
        let cur = *stack.last().unwrap();

        match op {
            OP_SAVE => stack.push(cur),
            OP_RESTORE => {
                if stack.len() > 1 {
                    stack.pop();
                }
            }
            OP_RESTORE_TO_COUNT => {
                let Some(count) = read_u32(bytes, off) else {
                    break;
                };
                off += 4;
                let keep = (count as usize).max(1);
                if stack.len() > keep {
                    stack.truncate(keep);
                }
            }
            OP_TRANSLATE => {
                let (Some(dx), Some(dy)) = (read_f32(bytes, off), read_f32(bytes, off + 4)) else {
                    break;
                };
                off += 8;
                if let Some(top) = stack.last_mut() {
                    top.tx += dx * top.sx;
                    top.ty += dy * top.sy;
                }
            }
            OP_SCALE => {
                let (Some(sx), Some(sy)) = (read_f32(bytes, off), read_f32(bytes, off + 4)) else {
                    break;
                };
                off += 8;
                if let Some(top) = stack.last_mut() {
                    top.sx *= sx;
                    top.sy *= sy;
                }
            }
            OP_CLIP_RECT => {
                let (Some(l), Some(t), Some(r), Some(b), Some(_clip_op)) = (
                    read_f32(bytes, off),
                    read_f32(bytes, off + 4),
                    read_f32(bytes, off + 8),
                    read_f32(bytes, off + 12),
                    read_u32(bytes, off + 16),
                ) else {
                    break;
                };
                off += 20;
                let nl = l + cur.tx;
                let nt = t + cur.ty;
                let nr = r + cur.tx;
                let nb = b + cur.ty;
                if let Some(top) = stack.last_mut() {
                    top.clip = Some(match top.clip {
                        Some([cl, ct, cr, cb]) => [cl.max(nl), ct.max(nt), cr.min(nr), cb.min(nb)],
                        None => [nl, nt, nr, nb],
                    });
                }
            }
            OP_DRAW_COLOR => {
                let (Some(argb), Some(_mode)) = (read_u32(bytes, off), read_u32(bytes, off + 4))
                else {
                    break;
                };
                off += 8;
                let [b, g, r, a] = argb_to_bgra(argb);
                cmds.push(DrawCmd::ClearBgra { b, g, r, a });
            }
            OP_DRAW_PAINT => {
                let bgra = paints[arg];
                if let Some([l, t, r, b]) = cur.clip {
                    cmds.push(DrawCmd::FillRect {
                        x: l.round() as i32,
                        y: t.round() as i32,
                        w: (r - l).round() as i32,
                        h: (b - t).round() as i32,
                        bgra,
                    });
                } else {
                    cmds.push(DrawCmd::ClearBgra {
                        b: bgra[0],
                        g: bgra[1],
                        r: bgra[2],
                        a: bgra[3],
                    });
                }
            }
            OP_DRAW_RECT => {
                let (Some(l), Some(t), Some(r), Some(b)) = (
                    read_f32(bytes, off),
                    read_f32(bytes, off + 4),
                    read_f32(bytes, off + 8),
                    read_f32(bytes, off + 12),
                ) else {
                    break;
                };
                off += 16;
                let x = (l + cur.tx).round() as i32;
                let y = (t + cur.ty).round() as i32;
                cmds.push(DrawCmd::FillRect {
                    x,
                    y,
                    w: (r - l).round() as i32,
                    h: (b - t).round() as i32,
                    bgra: paints[arg],
                });
            }
            OP_DRAW_RRECT => {
                let (Some(l), Some(t), Some(r), Some(b)) = (
                    read_f32(bytes, off),
                    read_f32(bytes, off + 4),
                    read_f32(bytes, off + 8),
                    read_f32(bytes, off + 12),
                ) else {
                    break;
                };
                off += 24; // l,t,r,b,rx,ry
                cmds.push(DrawCmd::FillRect {
                    x: (l + cur.tx).round() as i32,
                    y: (t + cur.ty).round() as i32,
                    w: (r - l).round() as i32,
                    h: (b - t).round() as i32,
                    bgra: paints[arg],
                });
            }
            OP_DRAW_OVAL => {
                let (Some(l), Some(t), Some(r), Some(b)) = (
                    read_f32(bytes, off),
                    read_f32(bytes, off + 4),
                    read_f32(bytes, off + 8),
                    read_f32(bytes, off + 12),
                ) else {
                    break;
                };
                off += 16;
                cmds.push(DrawCmd::FillOval {
                    l: (l * cur.sx + cur.tx).round() as i32,
                    t: (t * cur.sy + cur.ty).round() as i32,
                    r: (r * cur.sx + cur.tx).round() as i32,
                    b: (b * cur.sy + cur.ty).round() as i32,
                    bgra: paints[arg],
                });
            }
            OP_DRAW_CIRCLE => {
                let (Some(cx), Some(cy), Some(rad)) = (
                    read_f32(bytes, off),
                    read_f32(bytes, off + 4),
                    read_f32(bytes, off + 8),
                ) else {
                    break;
                };
                off += 12;
                cmds.push(DrawCmd::FillCircle {
                    cx: (cx + cur.tx).round() as i32,
                    cy: (cy + cur.ty).round() as i32,
                    radius: rad.round().max(0.0) as i32,
                    bgra: paints[arg],
                });
            }
            OP_DRAW_LINE => {
                let (Some(x0), Some(y0), Some(x1), Some(y1)) = (
                    read_f32(bytes, off),
                    read_f32(bytes, off + 4),
                    read_f32(bytes, off + 8),
                    read_f32(bytes, off + 12),
                ) else {
                    break;
                };
                off += 16;
                cmds.push(DrawCmd::DrawLine {
                    x0: (x0 * cur.sx + cur.tx).round() as i32,
                    y0: (y0 * cur.sy + cur.ty).round() as i32,
                    x1: (x1 * cur.sx + cur.tx).round() as i32,
                    y1: (y1 * cur.sy + cur.ty).round() as i32,
                    bgra: paints[arg],
                });
            }
            OP_DRAW_POINTS => {
                let (Some(mode), Some(n)) = (read_u32(bytes, off), read_u32(bytes, off + 4)) else {
                    break;
                };
                off += 8;
                let n = n as usize;
                let needed = n.saturating_mul(4);
                if off + needed > bytes.len() {
                    break;
                }
                let coords: Vec<f32> = (0..n).filter_map(|i| read_f32(bytes, off + i * 4)).collect();
                off += needed;
                if mode == 1 {
                    for seg in coords.chunks_exact(4) {
                        cmds.push(DrawCmd::DrawLine {
                            x0: (seg[0] * cur.sx + cur.tx).round() as i32,
                            y0: (seg[1] * cur.sy + cur.ty).round() as i32,
                            x1: (seg[2] * cur.sx + cur.tx).round() as i32,
                            y1: (seg[3] * cur.sy + cur.ty).round() as i32,
                            bgra: paints[arg],
                        });
                    }
                } else {
                    for pt in coords.chunks_exact(2) {
                        cmds.push(DrawCmd::FillRect {
                            x: (pt[0] * cur.sx + cur.tx).round() as i32,
                            y: (pt[1] * cur.sy + cur.ty).round() as i32,
                            w: 1,
                            h: 1,
                            bgra: paints[arg],
                        });
                    }
                }
            }
            OP_DRAW_PATH => {
                let (Some(_fill), Some(n_verbs), Some(n_coords)) = (
                    read_u32(bytes, off),
                    read_u32(bytes, off + 4),
                    read_u32(bytes, off + 8),
                ) else {
                    break;
                };
                off += 12;
                let nv = n_verbs as usize;
                let verbs_padded = (nv + 3) & !3;
                let nc = n_coords as usize;
                if off + verbs_padded + nc * 4 > bytes.len() {
                    break;
                }
                let verbs = &bytes[off..off + nv];
                off += verbs_padded;
                let coords: Vec<f32> = (0..nc)
                    .filter_map(|i| read_f32(bytes, off + i * 4))
                    .collect();
                off += nc * 4;
                let mut ci = 0usize;
                let mut start = (0.0f32, 0.0f32);
                let mut pos = (0.0f32, 0.0f32);
                for &v in verbs {
                    match v {
                        0 if ci + 2 <= coords.len() => {
                            start = (coords[ci], coords[ci + 1]);
                            pos = start;
                            ci += 2;
                        }
                        1 if ci + 2 <= coords.len() => {
                            let next = (coords[ci], coords[ci + 1]);
                            cmds.push(DrawCmd::DrawLine {
                                x0: (pos.0 * cur.sx + cur.tx).round() as i32,
                                y0: (pos.1 * cur.sy + cur.ty).round() as i32,
                                x1: (next.0 * cur.sx + cur.tx).round() as i32,
                                y1: (next.1 * cur.sy + cur.ty).round() as i32,
                                bgra: paints[arg],
                            });
                            pos = next;
                            ci += 2;
                        }
                        2 => ci += 4,
                        3 => ci += 5,
                        4 => ci += 6,
                        5 => {
                            cmds.push(DrawCmd::DrawLine {
                                x0: (pos.0 * cur.sx + cur.tx).round() as i32,
                                y0: (pos.1 * cur.sy + cur.ty).round() as i32,
                                x1: (start.0 * cur.sx + cur.tx).round() as i32,
                                y1: (start.1 * cur.sy + cur.ty).round() as i32,
                                bgra: paints[arg],
                            });
                            pos = start;
                        }
                        _ => break,
                    }
                }
            }
            OP_DRAW_TEXT => {
                let (Some(x), Some(y), Some(_bidi), Some(n)) = (
                    read_f32(bytes, off),
                    read_f32(bytes, off + 4),
                    read_u32(bytes, off + 8),
                    read_u32(bytes, off + 12),
                ) else {
                    break;
                };
                off += 16;
                let n = n as usize;
                let padded = (n.saturating_mul(2) + 3) & !3;
                if off + padded > bytes.len() {
                    break;
                }
                let units: Vec<u16> = (0..n)
                    .filter_map(|i| {
                        let base = off + i * 2;
                        Some(u16::from_le_bytes([bytes[base], bytes[base + 1]]))
                    })
                    .collect();
                off += padded;
                let text = String::from_utf16_lossy(&units);
                cmds.push(DrawCmd::DrawText {
                    x: (x * cur.sx + cur.tx).round() as i32,
                    y: (y * cur.sy + cur.ty).round() as i32,
                    text,
                    bgra: paints[arg],
                });
            }
            OP_PAINT => {
                let Some(argb) = read_u32(bytes, off) else {
                    break;
                };
                paints[arg] = argb_to_bgra(argb);
                if off + 15 * 4 <= bytes.len() {
                    off += 15 * 4;
                } else {
                    break;
                }
            }
            OP_DRAW_IMAGE_RECT => {
                let (
                    Some(obj_idx),
                    Some(sl),
                    Some(st),
                    Some(sr),
                    Some(sb),
                    Some(dl),
                    Some(dt),
                    Some(dr),
                    Some(db),
                ) = (
                    read_u32(bytes, off),
                    read_f32(bytes, off + 4),
                    read_f32(bytes, off + 8),
                    read_f32(bytes, off + 12),
                    read_f32(bytes, off + 16),
                    read_f32(bytes, off + 20),
                    read_f32(bytes, off + 24),
                    read_f32(bytes, off + 28),
                    read_f32(bytes, off + 32),
                ) else {
                    break;
                };
                off += 36;
                if let Some(&h) = handles.get(obj_idx as usize)
                    && let Some((sw, sh, rgba)) = crate::bitmap_jni::copy_rgba(h)
                {
                    cmds.push(DrawCmd::BlitImage {
                        src_w: sw,
                        src_h: sh,
                        rgba,
                        src: [sl.round() as i32, st.round() as i32, sr.round() as i32, sb.round() as i32],
                        dst: [
                            (dl * cur.sx + cur.tx).round() as i32,
                            (dt * cur.sy + cur.ty).round() as i32,
                            (dr * cur.sx + cur.tx).round() as i32,
                            (db * cur.sy + cur.ty).round() as i32,
                        ],
                    });
                }
            }
            _ => break,
        }
    }
    cmds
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
                DrawCmd::FillRect {
                    x,
                    y,
                    w: rw,
                    h: rh,
                    bgra,
                } => {
                    let x0 = x.max(0) as u32;
                    let y0 = y.max(0) as u32;
                    let x1 = x.saturating_add(rw).max(0).min(w as i32) as u32;
                    let y1 = y.saturating_add(rh).max(0).min(h as i32) as u32;
                    for py in y0..y1 {
                        let row_off = (py as usize) * (w as usize) * 4;
                        for px in x0..x1 {
                            let idx = row_off + (px as usize) * 4;
                            blend_pixel(&mut dst[idx..idx + 4], bgra);
                        }
                    }
                }
                DrawCmd::FillOval { l, t, r, b, bgra } => {
                    let cx = (l + r) as f32 * 0.5;
                    let cy = (t + b) as f32 * 0.5;
                    let rx = ((r - l).abs() as f32 * 0.5).max(0.5);
                    let ry = ((b - t).abs() as f32 * 0.5).max(0.5);
                    let x0 = l.min(r).max(0);
                    let y0 = t.min(b).max(0);
                    let x1 = l.max(r).min(w as i32 - 1);
                    let y1 = t.max(b).min(h as i32 - 1);
                    for py in y0..=y1 {
                        let ny = (py as f32 - cy) / ry;
                        let row_off = (py as usize) * (w as usize) * 4;
                        for px in x0..=x1 {
                            let nx = (px as f32 - cx) / rx;
                            if nx * nx + ny * ny <= 1.0 {
                                let idx = row_off + (px as usize) * 4;
                                blend_pixel(&mut dst[idx..idx + 4], bgra);
                            }
                        }
                    }
                }
                DrawCmd::FillCircle {
                    cx,
                    cy,
                    radius,
                    bgra,
                } => {
                    let r2 = (radius as i64) * (radius as i64);
                    let x0 = cx.saturating_sub(radius).max(0);
                    let y0 = cy.saturating_sub(radius).max(0);
                    let x1 = cx.saturating_add(radius).min(w as i32 - 1);
                    let y1 = cy.saturating_add(radius).min(h as i32 - 1);
                    for py in y0..=y1 {
                        let dy = (py - cy) as i64;
                        let row_off = (py as usize) * (w as usize) * 4;
                        for px in x0..=x1 {
                            let dx = (px - cx) as i64;
                            if dx * dx + dy * dy <= r2 {
                                let idx = row_off + (px as usize) * 4;
                                blend_pixel(&mut dst[idx..idx + 4], bgra);
                            }
                        }
                    }
                }
                DrawCmd::DrawLine {
                    x0,
                    y0,
                    x1,
                    y1,
                    bgra,
                } => {
                    let (mut x, mut y) = (x0, y0);
                    let dx = (x1 - x0).abs();
                    let sx = if x0 < x1 { 1 } else { -1 };
                    let dy = -(y1 - y0).abs();
                    let sy = if y0 < y1 { 1 } else { -1 };
                    let mut err = dx + dy;
                    loop {
                        if x >= 0 && y >= 0 && x < w as i32 && y < h as i32 {
                            let idx = ((y as usize) * (w as usize) + (x as usize)) * 4;
                            blend_pixel(&mut dst[idx..idx + 4], bgra);
                        }
                        if x == x1 && y == y1 {
                            break;
                        }
                        let e2 = 2 * err;
                        if e2 >= dy {
                            err += dy;
                            x += sx;
                        }
                        if e2 <= dx {
                            err += dx;
                            y += sy;
                        }
                    }
                }
                DrawCmd::DrawText {
                    x,
                    y,
                    ref text,
                    bgra,
                } => {
                    let mut pen_x = x;
                    let top_y = y - 6;
                    for ch in text.chars() {
                        let rows = glyph_5x7(ch);
                        for (ry, bits) in rows.iter().enumerate() {
                            let py = top_y + ry as i32;
                            if py < 0 || py >= h as i32 {
                                continue;
                            }
                            for rx in 0..5 {
                                if (bits & (1 << (4 - rx))) != 0 {
                                    let px = pen_x + rx;
                                    if px >= 0 && px < w as i32 {
                                        let idx =
                                            ((py as usize) * (w as usize) + (px as usize)) * 4;
                                        blend_pixel(&mut dst[idx..idx + 4], bgra);
                                    }
                                }
                            }
                        }
                        pen_x += 6;
                    }
                }
                DrawCmd::BlitImage {
                    src_w,
                    src_h,
                    ref rgba,
                    src,
                    dst: rect,
                } => {
                    let dw = (rect[2] - rect[0]).max(0);
                    let dh = (rect[3] - rect[1]).max(0);
                    let sw = (src[2] - src[0]).max(1);
                    let sh = (src[3] - src[1]).max(1);
                    if dw == 0 || dh == 0 || src_w == 0 || src_h == 0 {
                        continue;
                    }
                    for dy in 0..dh {
                        let py = rect[1] + dy;
                        if py < 0 || py >= h as i32 {
                            continue;
                        }
                        let sy = (src[1] + dy * sh / dh).clamp(0, src_h as i32 - 1) as usize;
                        for dx in 0..dw {
                            let px = rect[0] + dx;
                            if px < 0 || px >= w as i32 {
                                continue;
                            }
                            let sx = (src[0] + dx * sw / dw).clamp(0, src_w as i32 - 1) as usize;
                            let si = (sy * src_w as usize + sx) * 4;
                            if si + 4 <= rgba.len() {
                                let bgra = [rgba[si + 2], rgba[si + 1], rgba[si], rgba[si + 3]];
                                let di = (py as usize * w as usize + px as usize) * 4;
                                blend_pixel(&mut dst[di..di + 4], bgra);
                            }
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
    mut env: JNIEnv<'_>,
    _cls: JClass<'_>,
    buffers: JObjectArray<'_>,
    _lists: JIntArray<'_>,
    list_count: jint,
    _refs: JIntArray<'_>,
    handles_arr: JLongArray<'_>,
    handle_count: jint,
    _props: JByteBuffer<'_>,
    _props_size: jint,
    _sync: JIntArray<'_>,
    width: jint,
    height: jint,
) -> jlong {
    let w = width.max(1) as u32;
    let h = height.max(1) as u32;
    let mut handle_vec = Vec::new();
    if !handles_arr.is_null() && handle_count > 0 {
        let n = handle_count as usize;
        handle_vec.resize(n, 0i64);
        if env.get_long_array_region(&handles_arr, 0, &mut handle_vec).is_err() {
            handle_vec.clear();
        }
    }
    let mut decoded = Vec::new();
    if !buffers.is_null()
        && let Ok(len) = env.get_array_length(&buffers)
        && len > 0
        && let Ok(obj) = env.get_object_array_element(&buffers, 0)
        && !obj.is_null()
    {
        let bb = JByteBuffer::from(obj);
        if let (Ok(ptr), Ok(cap)) = (
            env.get_direct_buffer_address(&bb),
            env.get_direct_buffer_capacity(&bb),
        ) && !ptr.is_null()
            && cap > 0
        {
            let slice = unsafe { std::slice::from_raw_parts(ptr, cap) };
            decoded = decode_display_list_with_handles(slice, &handle_vec);
        }
    }
    let pic = if !decoded.is_empty() {
        RecordedPicture {
            width: w,
            height: h,
            list_count: list_count.max(0) as usize,
            commands: decoded,
        }
    } else {
        RecordedPicture::from_scene(w, h, list_count.max(0) as usize)
    };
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

    fn push_u32(buf: &mut Vec<u8>, v: u32) {
        buf.extend_from_slice(&v.to_le_bytes());
    }
    fn push_f32(buf: &mut Vec<u8>, v: f32) {
        push_u32(buf, v.to_bits());
    }

    #[test]
    fn rasterizes_recorded_picture_to_bgra() {
        let pic = RecordedPicture::from_scene(64, 64, 2);
        let mut buf = Vec::new();
        pic.rasterize_bgra(&mut buf, 64, 64);
        assert_eq!(buf.len(), 64 * 64 * 4);
        assert_eq!(&buf[0..4], &[0xA4, 0x50, 0x67, 0xFF]);
        let end = buf.len() - 4;
        assert_eq!(&buf[end..end + 4], &[0x2B, 0x1B, 0x1B, 0xFF]);
    }

    #[test]
    fn decodes_op_stream_and_rasterizes_pixels() {
        let mut stream = Vec::new();
        // DRAW_COLOR #FF102030
        push_u32(&mut stream, OP_DRAW_COLOR as u32);
        push_u32(&mut stream, 0xFF10_2030);
        push_u32(&mut stream, 0);
        // PAINT slot 1 = #FFFF0000 (red), simple 15-word header
        push_u32(&mut stream, (OP_PAINT as u32) | (1 << 8));
        push_u32(&mut stream, 0xFFFF_0000);
        for _ in 0..14 {
            push_u32(&mut stream, 0);
        }
        // SAVE, TRANSLATE(10, 10), DRAW_RECT(0, 0, 8, 8) slot 1, RESTORE
        push_u32(&mut stream, OP_SAVE as u32);
        push_u32(&mut stream, OP_TRANSLATE as u32);
        push_f32(&mut stream, 10.0);
        push_f32(&mut stream, 10.0);
        push_u32(&mut stream, (OP_DRAW_RECT as u32) | (1 << 8));
        push_f32(&mut stream, 0.0);
        push_f32(&mut stream, 0.0);
        push_f32(&mut stream, 8.0);
        push_f32(&mut stream, 8.0);
        push_u32(&mut stream, OP_RESTORE as u32);

        let cmds = decode_display_list(&stream);
        assert_eq!(cmds.len(), 2);
        let pic = RecordedPicture {
            width: 32,
            height: 32,
            list_count: 1,
            commands: cmds,
        };
        let mut buf = Vec::new();
        pic.rasterize_bgra(&mut buf, 32, 32);
        // (0,0) = clear color #FF102030 -> BGRA [0x30, 0x20, 0x10, 0xFF]
        assert_eq!(&buf[0..4], &[0x30, 0x20, 0x10, 0xFF]);
        // (12,12) = red rect #FFFF0000 -> BGRA [0x00, 0x00, 0xFF, 0xFF]
        let idx = (12 * 32 + 12) * 4;
        assert_eq!(&buf[idx..idx + 4], &[0x00, 0x00, 0xFF, 0xFF]);
    }

    #[test]
    fn decodes_and_rasterizes_text_oval_and_path() {
        let mut stream = Vec::new();
        // Clear black
        push_u32(&mut stream, OP_DRAW_COLOR as u32);
        push_u32(&mut stream, 0xFF00_0000);
        push_u32(&mut stream, 0);
        // PAINT slot 0 = white
        push_u32(&mut stream, OP_PAINT as u32);
        push_u32(&mut stream, 0xFFFF_FFFF);
        for _ in 0..14 {
            push_u32(&mut stream, 0);
        }
        // DRAW_OVAL (2, 2, 10, 10)
        push_u32(&mut stream, OP_DRAW_OVAL as u32);
        for v in [2.0f32, 2.0, 10.0, 10.0] {
            push_f32(&mut stream, v);
        }
        // DRAW_TEXT "HI" at (12, 10)
        push_u32(&mut stream, OP_DRAW_TEXT as u32);
        push_f32(&mut stream, 12.0);
        push_f32(&mut stream, 10.0);
        push_u32(&mut stream, 2); // bidi
        push_u32(&mut stream, 2); // len
        stream.extend_from_slice(&(b'H' as u16).to_le_bytes());
        stream.extend_from_slice(&(b'I' as u16).to_le_bytes());
        // DRAW_PATH: MOVE(0, 20), LINE(15, 20), CLOSE
        push_u32(&mut stream, OP_DRAW_PATH as u32);
        push_u32(&mut stream, 0); // fillType
        push_u32(&mut stream, 3); // nVerbs
        push_u32(&mut stream, 4); // nCoords
        stream.extend_from_slice(&[0u8, 1u8, 5u8, 0u8]); // padded to 4
        for v in [0.0f32, 20.0, 15.0, 20.0] {
            push_f32(&mut stream, v);
        }

        let cmds = decode_display_list(&stream);
        assert!(cmds.iter().any(|c| matches!(c, DrawCmd::FillOval { .. })));
        assert!(cmds.iter().any(|c| matches!(c, DrawCmd::DrawText { text, .. } if text == "HI")));
        assert!(cmds.iter().any(|c| matches!(c, DrawCmd::DrawLine { y0: 20, y1: 20, .. })));

        let pic = RecordedPicture {
            width: 32,
            height: 32,
            list_count: 1,
            commands: cmds,
        };
        let mut buf = Vec::new();
        pic.rasterize_bgra(&mut buf, 32, 32);
        let oval_center = (6 * 32 + 6) * 4;
        assert_eq!(&buf[oval_center..oval_center + 4], &[0xFF, 0xFF, 0xFF, 0xFF]);
        let path_px = (20 * 32 + 8) * 4;
        assert_eq!(&buf[path_px..path_px + 4], &[0xFF, 0xFF, 0xFF, 0xFF]);
        // Text 'H' top-left pixel at (12, 4)
        let text_px = (4 * 32 + 12) * 4;
        assert_eq!(&buf[text_px..text_px + 4], &[0xFF, 0xFF, 0xFF, 0xFF]);
    }

    #[test]
    fn blits_win_bitmap_via_draw_image_rect() {
        let mut bmp = crate::bitmap_jni::WinBitmap::new(2, 2, crate::bitmap_jni::CONFIG_ARGB_8888, true);
        bmp.set_pixel(0, 0, 0xFF11_2233_u32 as i32);
        bmp.set_pixel(1, 0, 0xFF11_2233_u32 as i32);
        bmp.set_pixel(0, 1, 0xFF11_2233_u32 as i32);
        bmp.set_pixel(1, 1, 0xFF11_2233_u32 as i32);
        let handle = bmp.into_handle();

        let mut stream = Vec::new();
        push_u32(&mut stream, OP_DRAW_IMAGE_RECT as u32);
        push_u32(&mut stream, 0); // object index 0
        for v in [0.0f32, 0.0, 2.0, 2.0, 4.0, 4.0, 8.0, 8.0] {
            push_f32(&mut stream, v);
        }
        let cmds = decode_display_list_with_handles(&stream, &[handle]);
        unsafe {
            drop(std::sync::Arc::from_raw(
                handle as usize as *const std::sync::Mutex<crate::bitmap_jni::WinBitmap>,
            ));
        }
        let pic = RecordedPicture {
            width: 16,
            height: 16,
            list_count: 1,
            commands: cmds,
        };
        let mut buf = Vec::new();
        pic.rasterize_bgra(&mut buf, 16, 16);
        // #FF112233 -> BGRA [0x33, 0x22, 0x11, 0xFF]
        let px = (5 * 16 + 5) * 4;
        assert_eq!(&buf[px..px + 4], &[0x33, 0x22, 0x11, 0xFF]);
    }
}
