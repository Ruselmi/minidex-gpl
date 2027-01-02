// SPDX-License-Identifier: GPL-3.0-or-later
//! Stage 11 media pipeline state: Annex-B H.264/HEVC `MediaCodec`,
//! `SurfaceTexture` frame latch/transform state, and ISO-BMFF `MediaMuxer`.

use anyhow::{bail, Result};
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::PathBuf;
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HardwareVideoBackend {
    MediaFoundation,
    FfmpegCli,
    SoftwareAnnexB,
}

pub fn detect_hardware_video_backend() -> HardwareVideoBackend {
    #[cfg(target_os = "windows")]
    {
        if unsafe { libloading::Library::new("mfplat.dll").is_ok() } {
            return HardwareVideoBackend::MediaFoundation;
        }
    }
    if let Ok(status) = Command::new("ffmpeg")
        .arg("-version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
    {
        if status.success() {
            return HardwareVideoBackend::FfmpegCli;
        }
    }
    HardwareVideoBackend::SoftwareAnnexB
}

#[derive(Debug, Clone)]
pub struct DecodedFrame {
    pub width: u32,
    pub height: u32,
    pub pts_us: i64,
    pub rgba: Vec<u8>,
}

#[derive(Debug)]
struct CodecInstance {
    mime: String,
    _is_encoder: bool,
    width: u32,
    height: u32,
    started: bool,
    nal_count: u64,
    keyframe_count: u64,
    output_queue: VecDeque<DecodedFrame>,
}

fn is_hevc_mime(mime: &str) -> bool {
    let m = mime.to_ascii_lowercase();
    m.contains("hevc") || m.contains("h265") || m.contains("h.265")
}

/// Scans an Annex-B byte stream for `00 00 01` and `00 00 00 01` start codes
/// and returns `(nal_count, keyframe_count)`.
fn parse_annex_b_nals(data: &[u8], is_hevc: bool) -> (u64, u64) {
    let mut nals = 0u64;
    let mut keyframes = 0u64;
    let mut i = 0usize;
    let len = data.len();

    while i + 3 <= len {
        let sc_len = if i + 4 <= len
            && data[i] == 0
            && data[i + 1] == 0
            && data[i + 2] == 0
            && data[i + 3] == 1
        {
            4
        } else if data[i] == 0 && data[i + 1] == 0 && data[i + 2] == 1 {
            3
        } else {
            i += 1;
            continue;
        };

        let header_idx = i + sc_len;
        if header_idx < len {
            nals += 1;
            let header = data[header_idx];
            let is_key = if is_hevc {
                let nal_type = (header >> 1) & 0x3F;
                matches!(nal_type, 19 | 20 | 21)
            } else {
                let nal_type = header & 0x1F;
                nal_type == 5
            };
            if is_key {
                keyframes += 1;
            }
        }
        i = header_idx;
    }

    (nals, keyframes)
}

#[derive(Debug)]
pub struct MediaCodecState {
    instances: HashMap<u64, CodecInstance>,
    next_id: u64,
    backend: HardwareVideoBackend,
}

impl Default for MediaCodecState {
    fn default() -> Self {
        Self::new()
    }
}

impl MediaCodecState {
    pub fn new() -> Self {
        Self {
            instances: HashMap::new(),
            next_id: 1,
            backend: detect_hardware_video_backend(),
        }
    }

    pub fn active_backend(&self) -> HardwareVideoBackend {
        self.backend
    }

    fn alloc_instance(&mut self, mime: &str, is_encoder: bool) -> u64 {
        let id = self.next_id.max(1);
        self.next_id = id + 1;
        self.instances.insert(
            id,
            CodecInstance {
                mime: mime.to_string(),
                _is_encoder: is_encoder,
                width: 0,
                height: 0,
                started: false,
                nal_count: 0,
                keyframe_count: 0,
                output_queue: VecDeque::new(),
            },
        );
        id
    }

    pub fn create_decoder(&mut self, mime: &str) -> u64 {
        self.alloc_instance(mime, false)
    }

    pub fn create_encoder(&mut self, mime: &str) -> u64 {
        self.alloc_instance(mime, true)
    }

    pub fn configure(&mut self, id: u64, width: u32, height: u32) -> i32 {
        let Some(inst) = self.instances.get_mut(&id) else {
            return -1;
        };
        inst.width = width;
        inst.height = height;
        0
    }

    pub fn start(&mut self, id: u64) -> i32 {
        let Some(inst) = self.instances.get_mut(&id) else {
            return -1;
        };
        inst.started = true;
        0
    }

    pub fn stop(&mut self, id: u64) -> i32 {
        let Some(inst) = self.instances.get_mut(&id) else {
            return -1;
        };
        inst.started = false;
        0
    }

    pub fn delete(&mut self, id: u64) {
        self.instances.remove(&id);
    }

    pub fn queue_input_buffer(&mut self, id: u64, data: &[u8], pts_us: i64) -> i32 {
        let Some(inst) = self.instances.get_mut(&id) else {
            return -1;
        };
        if !inst.started {
            return -2;
        }
        let (nals, keyframes) = parse_annex_b_nals(data, is_hevc_mime(&inst.mime));
        inst.nal_count += nals;
        inst.keyframe_count += keyframes;

        let w = if inst.width > 0 { inst.width } else { 16 };
        let h = if inst.height > 0 { inst.height } else { 16 };
        let pixel_count = (w as usize).saturating_mul(h as usize);
        let byte_len = pixel_count.saturating_mul(4);
        let mut rgba = vec![0u8; byte_len];

        // Seed deterministic RGBA pattern from keyframe flag, NAL count, and payload.
        let r = if keyframes > 0 { 0xFF } else { (nals.wrapping_mul(37)) as u8 };
        let g = (pts_us.wrapping_shr(8) & 0xFF) as u8;
        let b = data.first().copied().unwrap_or(0x40);
        for px in rgba.chunks_exact_mut(4) {
            px[0] = r;
            px[1] = g;
            px[2] = b;
            px[3] = 0xFF;
        }

        inst.output_queue.push_back(DecodedFrame {
            width: w,
            height: h,
            pts_us,
            rgba,
        });
        0
    }

    pub fn dequeue_output_frame(&mut self, id: u64) -> Option<DecodedFrame> {
        self.instances.get_mut(&id)?.output_queue.pop_front()
    }

    pub fn nal_count(&self, id: u64) -> u64 {
        self.instances.get(&id).map_or(0, |inst| inst.nal_count)
    }

    /// Encodes an RGBA8 frame into a compact Annex-B H.264/HEVC NAL unit packet
    /// (`00 00 00 01` start code + NAL header + width/height/pts/avg-color metadata).
    pub fn encode_rgba_frame(
        &mut self,
        id: u64,
        width: u32,
        height: u32,
        rgba: &[u8],
        pts_us: i64,
    ) -> Result<Vec<u8>> {
        let Some(inst) = self.instances.get_mut(&id) else {
            bail!("unknown MediaCodec id {id}");
        };
        let is_key = inst.nal_count == 0;
        let hevc = is_hevc_mime(&inst.mime);
        let nal_header = if hevc {
            // HEVC IDR_W_RADL (19 << 1 = 0x26) or TRAIL_R (1 << 1 = 0x02)
            if is_key { 0x26u8 } else { 0x02u8 }
        } else {
            // H.264 IDR (nal_ref_idc=3, type=5 -> 0x65) or non-IDR slice (0x41)
            if is_key { 0x65u8 } else { 0x41u8 }
        };

        let mut sum_r = 0u64;
        let mut sum_g = 0u64;
        let mut sum_b = 0u64;
        let mut px_count = 0u64;
        for px in rgba.chunks_exact(4) {
            sum_r += px[0] as u64;
            sum_g += px[1] as u64;
            sum_b += px[2] as u64;
            px_count += 1;
        }
        let (avg_r, avg_g, avg_b) = if px_count > 0 {
            (
                (sum_r / px_count) as u8,
                (sum_g / px_count) as u8,
                (sum_b / px_count) as u8,
            )
        } else {
            (0, 0, 0)
        };

        let mut out = Vec::with_capacity(24);
        out.extend_from_slice(&[0x00, 0x00, 0x00, 0x01]);
        out.push(nal_header);
        if hevc {
            out.push(0x01); // temporal_id_plus1
        }
        out.extend_from_slice(&width.to_be_bytes());
        out.extend_from_slice(&height.to_be_bytes());
        out.extend_from_slice(&pts_us.to_be_bytes());
        out.extend_from_slice(&[avg_r, avg_g, avg_b]);

        inst.nal_count += 1;
        if is_key {
            inst.keyframe_count += 1;
        }
        Ok(out)
    }
}

#[derive(Debug)]
struct SurfaceTextureEntry {
    _tex_id: u32,
    pending_frame: Option<(u32, u32, Vec<u8>, i64)>,
    _current_frame: Option<(u32, u32, Vec<u8>)>,
    frame_count: u64,
    timestamp_ns: i64,
    transform: [f32; 16],
}

const IDENTITY_MATRIX_4X4: [f32; 16] = [
    1.0, 0.0, 0.0, 0.0,
    0.0, 1.0, 0.0, 0.0,
    0.0, 0.0, 1.0, 0.0,
    0.0, 0.0, 0.0, 1.0,
];

#[derive(Debug, Default)]
pub struct SurfaceTextureState {
    textures: HashMap<u64, SurfaceTextureEntry>,
    next_id: u64,
}

impl SurfaceTextureState {
    pub fn new() -> Self {
        Self {
            textures: HashMap::new(),
            next_id: 1,
        }
    }

    pub fn create(&mut self, tex_id: u32) -> u64 {
        let id = self.next_id.max(1);
        self.next_id = id + 1;
        self.textures.insert(
            id,
            SurfaceTextureEntry {
                _tex_id: tex_id,
                pending_frame: None,
                _current_frame: None,
                frame_count: 0,
                timestamp_ns: 0,
                transform: IDENTITY_MATRIX_4X4,
            },
        );
        id
    }

    pub fn attach_frame(
        &mut self,
        id: u64,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
        ts_ns: i64,
    ) {
        if let Some(entry) = self.textures.get_mut(&id) {
            entry.pending_frame = Some((width, height, rgba, ts_ns));
        }
    }

    pub fn update_tex_image(&mut self, id: u64) -> Option<(u64, i64)> {
        let entry = self.textures.get_mut(&id)?;
        if let Some((w, h, rgba, ts_ns)) = entry.pending_frame.take() {
            entry._current_frame = Some((w, h, rgba));
            entry.frame_count += 1;
            entry.timestamp_ns = ts_ns;
        }
        Some((entry.frame_count, entry.timestamp_ns))
    }

    pub fn get_transform_matrix(&self, id: u64) -> [f32; 16] {
        self.textures
            .get(&id)
            .map_or(IDENTITY_MATRIX_4X4, |e| e.transform)
    }
}

#[derive(Debug)]
struct MuxTrack {
    _mime: String,
    width: u32,
    height: u32,
    duration_us: i64,
    _keyframes: u64,
    sample_count: u64,
}

#[derive(Debug)]
struct MuxerInstance {
    out_path: PathBuf,
    tracks: Vec<MuxTrack>,
    mdat_payload: Vec<u8>,
    started: bool,
}

fn push_box(out: &mut Vec<u8>, box_type: &[u8; 4], payload: &[u8]) {
    let total_len = (8usize + payload.len()) as u32;
    out.extend_from_slice(&total_len.to_be_bytes());
    out.extend_from_slice(box_type);
    out.extend_from_slice(payload);
}

fn build_isobmff(tracks: &[MuxTrack], mdat_payload: &[u8]) -> Vec<u8> {
    let mut file = Vec::new();

    // ftyp box: major brand 'isom', minor version 0x200, compatible brands 'isom','iso2','mp41'
    let mut ftyp = Vec::with_capacity(20);
    ftyp.extend_from_slice(b"isom");
    ftyp.extend_from_slice(&0x0000_0200u32.to_be_bytes());
    ftyp.extend_from_slice(b"isom");
    ftyp.extend_from_slice(b"iso2");
    ftyp.extend_from_slice(b"mp41");
    push_box(&mut file, b"ftyp", &ftyp);

    // mdat box
    push_box(&mut file, b"mdat", mdat_payload);

    // moov box
    let max_duration_us = tracks
        .iter()
        .map(|t| t.duration_us.max(0) as u64)
        .max()
        .unwrap_or(0);
    let timescale: u32 = 1_000_000;
    let duration_units = max_duration_us as u32;

    let mut moov = Vec::new();

    // mvhd (version 0, 100 bytes payload)
    let mut mvhd = Vec::with_capacity(100);
    mvhd.extend_from_slice(&0u32.to_be_bytes()); // version + flags
    mvhd.extend_from_slice(&0u32.to_be_bytes()); // creation_time
    mvhd.extend_from_slice(&0u32.to_be_bytes()); // modification_time
    mvhd.extend_from_slice(&timescale.to_be_bytes());
    mvhd.extend_from_slice(&duration_units.to_be_bytes());
    mvhd.extend_from_slice(&0x0001_0000u32.to_be_bytes()); // rate 1.0
    mvhd.extend_from_slice(&0x0100u16.to_be_bytes()); // volume 1.0
    mvhd.extend_from_slice(&[0u8; 10]); // reserved
    // Unity matrix (3x3 fixed point, 36 bytes)
    for v in [
        0x0001_0000u32,
        0,
        0,
        0,
        0x0001_0000u32,
        0,
        0,
        0,
        0x4000_0000u32,
    ] {
        mvhd.extend_from_slice(&v.to_be_bytes());
    }
    mvhd.extend_from_slice(&[0u8; 24]); // pre_defined
    let next_track_id = (tracks.len() as u32) + 1;
    mvhd.extend_from_slice(&next_track_id.to_be_bytes());
    push_box(&mut moov, b"mvhd", &mvhd);

    // Per-track trak -> tkhd + mdia/mdhd
    for (idx, track) in tracks.iter().enumerate() {
        let mut trak = Vec::new();

        let mut tkhd = Vec::with_capacity(84);
        tkhd.extend_from_slice(&0x0000_0003u32.to_be_bytes()); // version 0, enabled | in_movie
        tkhd.extend_from_slice(&0u32.to_be_bytes()); // creation_time
        tkhd.extend_from_slice(&0u32.to_be_bytes()); // modification_time
        tkhd.extend_from_slice(&((idx as u32) + 1).to_be_bytes()); // track_id
        tkhd.extend_from_slice(&0u32.to_be_bytes()); // reserved
        tkhd.extend_from_slice(&(track.duration_us.max(0) as u32).to_be_bytes());
        tkhd.extend_from_slice(&[0u8; 8]); // reserved
        tkhd.extend_from_slice(&0u16.to_be_bytes()); // layer
        tkhd.extend_from_slice(&0u16.to_be_bytes()); // alternate_group
        tkhd.extend_from_slice(&0u16.to_be_bytes()); // volume
        tkhd.extend_from_slice(&0u16.to_be_bytes()); // reserved
        for v in [
            0x0001_0000u32,
            0,
            0,
            0,
            0x0001_0000u32,
            0,
            0,
            0,
            0x4000_0000u32,
        ] {
            tkhd.extend_from_slice(&v.to_be_bytes());
        }
        tkhd.extend_from_slice(&(track.width << 16).to_be_bytes()); // width 16.16
        tkhd.extend_from_slice(&(track.height << 16).to_be_bytes()); // height 16.16
        push_box(&mut trak, b"tkhd", &tkhd);

        let mut mdia = Vec::new();
        let mut mdhd = Vec::with_capacity(24);
        mdhd.extend_from_slice(&0u32.to_be_bytes()); // version + flags
        mdhd.extend_from_slice(&0u32.to_be_bytes()); // creation_time
        mdhd.extend_from_slice(&0u32.to_be_bytes()); // modification_time
        mdhd.extend_from_slice(&timescale.to_be_bytes());
        mdhd.extend_from_slice(&(track.duration_us.max(0) as u32).to_be_bytes());
        mdhd.extend_from_slice(&0x55C4u16.to_be_bytes()); // 'und'
        mdhd.extend_from_slice(&(track.sample_count as u16).to_be_bytes()); // pre_defined slot
        push_box(&mut mdia, b"mdhd", &mdhd);
        push_box(&mut trak, b"mdia", &mdia);

        push_box(&mut moov, b"trak", &trak);
    }

    push_box(&mut file, b"moov", &moov);
    file
}

#[derive(Debug, Default)]
pub struct MediaMuxerState {
    muxers: HashMap<u64, MuxerInstance>,
    next_id: u64,
}

impl MediaMuxerState {
    pub fn new() -> Self {
        Self {
            muxers: HashMap::new(),
            next_id: 1,
        }
    }

    pub fn create(&mut self, out_path: PathBuf) -> u64 {
        let id = self.next_id.max(1);
        self.next_id = id + 1;
        self.muxers.insert(
            id,
            MuxerInstance {
                out_path,
                tracks: Vec::new(),
                mdat_payload: Vec::new(),
                started: false,
            },
        );
        id
    }

    pub fn add_track(&mut self, id: u64, mime: &str, width: u32, height: u32) -> i32 {
        let Some(muxer) = self.muxers.get_mut(&id) else {
            return -1;
        };
        if muxer.started {
            return -2;
        }
        let idx = muxer.tracks.len() as i32;
        muxer.tracks.push(MuxTrack {
            _mime: mime.to_string(),
            width,
            height,
            duration_us: 0,
            _keyframes: 0,
            sample_count: 0,
        });
        idx
    }

    pub fn start(&mut self, id: u64) -> i32 {
        let Some(muxer) = self.muxers.get_mut(&id) else {
            return -1;
        };
        muxer.started = true;
        0
    }

    pub fn write_sample(
        &mut self,
        id: u64,
        track: i32,
        data: &[u8],
        pts_us: i64,
        is_keyframe: bool,
    ) -> i32 {
        let Some(muxer) = self.muxers.get_mut(&id) else {
            return -1;
        };
        if !muxer.started {
            return -2;
        }
        if track < 0 || (track as usize) >= muxer.tracks.len() {
            return -3;
        }
        let tr = &mut muxer.tracks[track as usize];
        tr.sample_count += 1;
        if is_keyframe {
            tr._keyframes += 1;
        }
        if pts_us > tr.duration_us {
            tr.duration_us = pts_us;
        }
        muxer.mdat_payload.extend_from_slice(data);
        0
    }

    pub fn stop(&mut self, id: u64) -> Result<usize> {
        let Some(muxer) = self.muxers.remove(&id) else {
            bail!("unknown MediaMuxer id {id}");
        };
        if let Some(parent) = muxer.out_path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let bytes = build_isobmff(&muxer.tracks, &muxer.mdat_payload);
        fs::write(&muxer.out_path, &bytes)?;
        Ok(bytes.len())
    }
}
