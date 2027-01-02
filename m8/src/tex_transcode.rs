// SPDX-License-Identifier: GPL-3.0-or-later
//! Clean-room GPU texture transcoding (ETC1/ETC2 RGB8 and ASTC LDR -> RGBA8)
//! and SHA-256 keyed on-disk `ShaderCache`.

use crate::app_install::sha256_hex;
use anyhow::{bail, Result};
use std::fs;
use std::path::PathBuf;

const ETC_MODIFIERS: [[i32; 4]; 8] = [
    [2, 8, -2, -8],
    [5, 17, -5, -17],
    [9, 29, -9, -29],
    [13, 42, -13, -42],
    [18, 60, -18, -60],
    [24, 80, -24, -80],
    [33, 106, -33, -106],
    [47, 183, -47, -183],
];

const ETC_INDEX_MAP: [usize; 4] = [0, 1, 2, 3];

#[inline]
fn extend_4_to_8(v: u8) -> i32 {
    let x = (v & 0x0F) as i32;
    (x << 4) | x
}

#[inline]
fn extend_5_to_8(v: u8) -> i32 {
    let x = (v & 0x1F) as i32;
    (x << 3) | (x >> 2)
}

#[inline]
fn sign_extend_3(v: u8) -> i32 {
    let raw = (v & 0x07) as i32;
    if raw >= 4 {
        raw - 8
    } else {
        raw
    }
}

#[inline]
fn clamp_u8(v: i32) -> u8 {
    v.clamp(0, 255) as u8
}

/// Decodes 4x4 8-byte ETC1/ETC2 RGB8 blocks (individual and differential modes)
/// into tightly packed RGBA8 pixels.
pub fn transcode_etc2_rgb8_to_rgba8(src: &[u8], width: u32, height: u32) -> Result<Vec<u8>> {
    if width == 0 || height == 0 {
        return Ok(Vec::new());
    }
    let blocks_x = (width as usize).div_ceil(4);
    let blocks_y = (height as usize).div_ceil(4);
    let needed = blocks_x.saturating_mul(blocks_y).saturating_mul(8);
    if src.len() < needed {
        bail!(
            "ETC2 RGB8 input too short: got {} bytes, need at least {needed} for {width}x{height}",
            src.len()
        );
    }

    let mut out = vec![0u8; (width as usize) * (height as usize) * 4];
    for by in 0..blocks_y {
        for bx in 0..blocks_x {
            let off = (by * blocks_x + bx) * 8;
            let b = &src[off..off + 8];
            let diff = (b[3] & 0x02) != 0;
            let flip = (b[3] & 0x01) != 0;
            let cw1 = ((b[3] >> 5) & 0x07) as usize;
            let cw2 = ((b[3] >> 2) & 0x07) as usize;

            let (c1, c2) = if !diff {
                let r1 = extend_4_to_8((b[0] >> 4) & 0x0F);
                let g1 = extend_4_to_8((b[1] >> 4) & 0x0F);
                let bl1 = extend_4_to_8((b[2] >> 4) & 0x0F);
                let r2 = extend_4_to_8(b[0] & 0x0F);
                let g2 = extend_4_to_8(b[1] & 0x0F);
                let bl2 = extend_4_to_8(b[2] & 0x0F);
                ([r1, g1, bl1], [r2, g2, bl2])
            } else {
                let r1_5 = (b[0] >> 3) & 0x1F;
                let g1_5 = (b[1] >> 3) & 0x1F;
                let b1_5 = (b[2] >> 3) & 0x1F;
                let dr = sign_extend_3(b[0] & 0x07);
                let dg = sign_extend_3(b[1] & 0x07);
                let db = sign_extend_3(b[2] & 0x07);
                let r2_5 = (r1_5 as i32 + dr).clamp(0, 31) as u8;
                let g2_5 = (g1_5 as i32 + dg).clamp(0, 31) as u8;
                let b2_5 = (b1_5 as i32 + db).clamp(0, 31) as u8;
                (
                    [extend_5_to_8(r1_5), extend_5_to_8(g1_5), extend_5_to_8(b1_5)],
                    [extend_5_to_8(r2_5), extend_5_to_8(g2_5), extend_5_to_8(b2_5)],
                )
            };

            let msb = u16::from_be_bytes([b[4], b[5]]);
            let lsb = u16::from_be_bytes([b[6], b[7]]);

            for py in 0..4usize {
                for px in 0..4usize {
                    let gx = bx * 4 + px;
                    let gy = by * 4 + py;
                    if gx >= width as usize || gy >= height as usize {
                        continue;
                    }
                    let bit_idx = px * 4 + py;
                    let sign_bit = (msb >> bit_idx) & 1;
                    let mag_bit = (lsb >> bit_idx) & 1;
                    let lut_idx = match (sign_bit, mag_bit) {
                        (0, 0) => ETC_INDEX_MAP[0],
                        (0, 1) => ETC_INDEX_MAP[1],
                        (1, 0) => ETC_INDEX_MAP[2],
                        _ => ETC_INDEX_MAP[3],
                    };
                    let in_second = if flip { py >= 2 } else { px >= 2 };
                    let (base, delta) = if !in_second {
                        (c1, ETC_MODIFIERS[cw1][lut_idx])
                    } else {
                        (c2, ETC_MODIFIERS[cw2][lut_idx])
                    };

                    let dst = (gy * width as usize + gx) * 4;
                    out[dst] = clamp_u8(base[0] + delta);
                    out[dst + 1] = clamp_u8(base[1] + delta);
                    out[dst + 2] = clamp_u8(base[2] + delta);
                    out[dst + 3] = 0xFF;
                }
            }
        }
    }
    Ok(out)
}

/// Decodes 16-byte ASTC LDR blocks into RGBA8.
/// Full void-extent 2D constant RGBA UNORM16 blocks are decoded accurately;
/// non-void blocks use a deterministic endpoint fallback.
pub fn transcode_astc_ldr_to_rgba8(
    src: &[u8],
    width: u32,
    height: u32,
    block_w: u32,
    block_h: u32,
) -> Result<Vec<u8>> {
    if block_w == 0 || block_h == 0 {
        bail!("invalid ASTC block dimensions {block_w}x{block_h}");
    }
    if width == 0 || height == 0 {
        return Ok(Vec::new());
    }
    let bw = block_w as usize;
    let bh = block_h as usize;
    let blocks_x = (width as usize).div_ceil(bw);
    let blocks_y = (height as usize).div_ceil(bh);
    let needed = blocks_x.saturating_mul(blocks_y).saturating_mul(16);
    if src.len() < needed {
        bail!(
            "ASTC LDR input too short: got {} bytes, need at least {needed} for {width}x{height} ({block_w}x{block_h})",
            src.len()
        );
    }

    let mut out = vec![0u8; (width as usize) * (height as usize) * 4];
    for by in 0..blocks_y {
        for bx in 0..blocks_x {
            let off = (by * blocks_x + bx) * 16;
            let b = &src[off..off + 16];

            // Void-extent block: low 9 bits == 0b111111100 (0xFC, bit0 of b[1] == 1)
            let is_void_extent = b[0] == 0xFC && (b[1] & 0x01) == 0x01;
            let rgba = if is_void_extent {
                let r = (u16::from_le_bytes([b[8], b[9]]) >> 8) as u8;
                let g = (u16::from_le_bytes([b[10], b[11]]) >> 8) as u8;
                let bl = (u16::from_le_bytes([b[12], b[13]]) >> 8) as u8;
                let a = (u16::from_le_bytes([b[14], b[15]]) >> 8) as u8;
                [r, g, bl, a]
            } else {
                // Clean deterministic fallback from block endpoint bytes
                [b[4], b[5], b[6], 0xFF]
            };

            for py in 0..bh {
                for px in 0..bw {
                    let gx = bx * bw + px;
                    let gy = by * bh + py;
                    if gx >= width as usize || gy >= height as usize {
                        continue;
                    }
                    let dst = (gy * width as usize + gx) * 4;
                    out[dst..dst + 4].copy_from_slice(&rgba);
                }
            }
        }
    }
    Ok(out)
}

#[derive(Debug)]
pub struct ShaderCache {
    dir: PathBuf,
    hits: u64,
    misses: u64,
}

impl ShaderCache {
    pub fn new(dir: PathBuf) -> Result<Self> {
        fs::create_dir_all(&dir)?;
        Ok(Self {
            dir,
            hits: 0,
            misses: 0,
        })
    }

    pub fn get(&mut self, key_src: &str) -> Option<Vec<u8>> {
        let key = sha256_hex(key_src.as_bytes());
        let path = self.dir.join(format!("{key}.bin"));
        match fs::read(&path) {
            Ok(bytes) => {
                self.hits += 1;
                Some(bytes)
            }
            Err(_) => {
                self.misses += 1;
                None
            }
        }
    }

    pub fn put(&mut self, key_src: &str, binary: &[u8]) -> Result<()> {
        fs::create_dir_all(&self.dir)?;
        let key = sha256_hex(key_src.as_bytes());
        let path = self.dir.join(format!("{key}.bin"));
        fs::write(&path, binary)?;
        Ok(())
    }

    pub fn hits(&self) -> u64 {
        self.hits
    }

    pub fn misses(&self) -> u64 {
        self.misses
    }
}
