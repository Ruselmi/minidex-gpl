// SPDX-License-Identifier: GPL-3.0-or-later
//! Stage 11 media pipeline state: Annex-B H.264/HEVC `MediaCodec`,
//! `SurfaceTexture` frame latch/transform state, and ISO-BMFF `MediaMuxer`.

use anyhow::{bail, Result};
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::PathBuf;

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

#[derive(Debug, Default)]
pub struct MediaCodecState {
    instances: HashMap<u64, CodecInstance>,
    next_id: u64,
}

impl MediaCodecState {
    pub fn new() -> Self {
        Self {
            instances: HashMap::new(),
            next_id: 1,
        }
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
        let r = if keyframes > 0 {
            0xFF
        } else {
            (nals.wrapping_mul(37)) as u8
        };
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
    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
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

    pub fn attach_frame(&mut self, id: u64, width: u32, height: u32, rgba: Vec<u8>, ts_ns: i64) {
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

// ---------------------------------------------------------------------------
// AMediaCodec backend bridge (Media Foundation / FFmpeg / synthetic fallback)
// ---------------------------------------------------------------------------

/// One decoded frame or encoded access unit produced by [`CodecBridge`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodecOutputSample {
    pub data: Vec<u8>,
    pub pts_us: i64,
    pub keyframe: bool,
}

/// Which implementation is currently serving a [`CodecBridge`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodecBackendKind {
    /// Created but not started / configured yet.
    Unconfigured,
    /// Windows Media Foundation through `media_foundation`.
    MediaFoundation,
    /// Deterministic `media_foundation` mock backend.
    Mock,
    /// Dynamic FFmpeg shared libraries through `ffmpeg_bridge`.
    Ffmpeg,
    /// In-process deterministic fallback when no real backend is usable.
    Synthetic,
}

impl CodecBackendKind {
    pub fn name(self) -> &'static str {
        match self {
            CodecBackendKind::Unconfigured => "unconfigured",
            CodecBackendKind::MediaFoundation => "media_foundation",
            CodecBackendKind::Mock => "mock",
            CodecBackendKind::Ffmpeg => "ffmpeg",
            CodecBackendKind::Synthetic => "synthetic",
        }
    }
}

enum BridgeSession {
    Decoder(crate::media_foundation::DecoderSession),
    Encoder(crate::media_foundation::EncoderSession),
    FfmpegDecoder(crate::ffmpeg_bridge::Decoder),
    FfmpegEncoder(crate::ffmpeg_bridge::Encoder),
}

fn even_dim(v: u32) -> u32 {
    if v < 2 {
        0
    } else {
        v & !1
    }
}

fn video_codec_for(
    mime: &str,
) -> Option<(
    crate::media_foundation::Codec,
    crate::ffmpeg_bridge::VideoCodec,
)> {
    let mf_codec = crate::media_foundation::Codec::from_mime_type(mime)?;
    let ff = match mf_codec {
        crate::media_foundation::Codec::H264 => crate::ffmpeg_bridge::VideoCodec::H264,
        crate::media_foundation::Codec::Hevc => crate::ffmpeg_bridge::VideoCodec::Hevc,
        crate::media_foundation::Codec::Av1 => crate::ffmpeg_bridge::VideoCodec::Av1,
    };
    Some((mf_codec, ff))
}

/// Stateful `AMediaCodec` decode/encode bridge.
///
/// The bridge owns the backend session created at `start` and turns queued
/// input buffers into output samples that the HLE dispatcher copies into the
/// guest output buffers. Backend selection is deliberately graceful:
/// Windows Media Foundation first (on Windows), then FFmpeg shared libraries
/// when present, then the deterministic `media_foundation` mock, and finally
/// a pure synthetic generator so guest code always gets a frame or access
/// unit back instead of failing.
pub struct CodecBridge {
    mime: String,
    is_encoder: bool,
    width: u32,
    height: u32,
    bitrate_bps: Option<u32>,
    frame_rate: Option<f32>,
    started: bool,
    draining: bool,
    backend: CodecBackendKind,
    session: Option<BridgeSession>,
    pending: VecDeque<CodecOutputSample>,
    samples_in: u64,
    samples_out: u64,
    fallback_events: u64,
    last_error: String,
}

impl CodecBridge {
    pub fn new(mime: &str, is_encoder: bool) -> Self {
        Self {
            mime: mime.to_string(),
            is_encoder,
            width: 0,
            height: 0,
            bitrate_bps: None,
            frame_rate: None,
            started: false,
            draining: false,
            backend: CodecBackendKind::Unconfigured,
            session: None,
            pending: VecDeque::new(),
            samples_in: 0,
            samples_out: 0,
            fallback_events: 0,
            last_error: String::new(),
        }
    }

    pub fn mime(&self) -> &str {
        &self.mime
    }

    pub fn is_encoder(&self) -> bool {
        self.is_encoder
    }

    pub fn is_started(&self) -> bool {
        self.started
    }

    pub fn backend_kind(&self) -> CodecBackendKind {
        self.backend
    }

    pub fn backend_name(&self) -> &'static str {
        self.backend.name()
    }

    pub fn samples_in(&self) -> u64 {
        self.samples_in
    }

    pub fn samples_out(&self) -> u64 {
        self.samples_out
    }

    pub fn fallback_events(&self) -> u64 {
        self.fallback_events
    }

    pub fn pending_len(&self) -> usize {
        self.pending.len()
    }

    pub fn last_error(&self) -> &str {
        &self.last_error
    }

    /// Apply the `AMediaFormat` geometry and optional encoder parameters.
    pub fn configure(
        &mut self,
        width: u32,
        height: u32,
        bitrate_bps: Option<u32>,
        frame_rate: Option<f32>,
    ) {
        self.width = width.min(crate::media_foundation::MAX_DIMENSION);
        self.height = height.min(crate::media_foundation::MAX_DIMENSION);
        self.bitrate_bps = bitrate_bps;
        self.frame_rate = frame_rate;
        self.session = None;
        self.backend = CodecBackendKind::Unconfigured;
    }

    /// Create the backend session and begin accepting input.
    pub fn start(&mut self) {
        if self.started {
            return;
        }
        self.started = true;
        self.draining = false;
        self.pending.clear();
        self.open_backend();
    }

    fn open_backend(&mut self) {
        self.session = None;
        self.last_error.clear();
        let Some((mf_codec, ff_codec)) = video_codec_for(&self.mime) else {
            self.backend = CodecBackendKind::Synthetic;
            return;
        };
        let w = even_dim(self.width);
        let h = even_dim(self.height);

        if cfg!(windows) {
            if let Some((session, kind)) =
                self.open_mf_session(mf_codec, w, h, crate::media_foundation::BackendKind::Auto)
            {
                self.session = Some(session);
                self.backend = kind;
                return;
            }
        }

        if crate::ffmpeg_bridge::probe().available {
            if let Some(session) = self.open_ffmpeg_session(ff_codec, w, h) {
                self.session = Some(session);
                self.backend = CodecBackendKind::Ffmpeg;
                return;
            }
        }

        if let Some((session, kind)) =
            self.open_mf_session(mf_codec, w, h, crate::media_foundation::BackendKind::Mock)
        {
            self.session = Some(session);
            self.backend = kind;
            return;
        }

        self.backend = CodecBackendKind::Synthetic;
    }

    fn open_mf_session(
        &self,
        codec: crate::media_foundation::Codec,
        w: u32,
        h: u32,
        kind: crate::media_foundation::BackendKind,
    ) -> Option<(BridgeSession, CodecBackendKind)> {
        use crate::media_foundation as mf;
        if self.is_encoder {
            if w < 2 || h < 2 {
                return None;
            }
            let mut cfg = mf::EncoderConfig::new(codec, w, h);
            if let Some(b) = self.bitrate_bps {
                if (mf::MIN_BITRATE_BPS..=mf::MAX_BITRATE_BPS).contains(&b) {
                    cfg = cfg.with_bitrate(b);
                }
            }
            if let Some(fps) = self.frame_rate {
                let num = fps.round() as u32;
                if (1..=1000).contains(&num) {
                    cfg = cfg.with_frame_rate(num, 1);
                }
            }
            let session = mf::EncoderSession::with_backend(cfg, kind).ok()?;
            let resolved = match session.backend() {
                mf::BackendKind::MediaFoundation => CodecBackendKind::MediaFoundation,
                _ => CodecBackendKind::Mock,
            };
            Some((BridgeSession::Encoder(session), resolved))
        } else {
            let mut cfg = mf::DecoderConfig::new(codec).with_output_format(mf::PixelFormat::Rgba);
            if w >= 2 && h >= 2 {
                cfg = cfg.with_size(w, h);
            }
            let session = mf::DecoderSession::with_backend(cfg, kind).ok()?;
            let resolved = match session.backend() {
                mf::BackendKind::MediaFoundation => CodecBackendKind::MediaFoundation,
                _ => CodecBackendKind::Mock,
            };
            Some((BridgeSession::Decoder(session), resolved))
        }
    }

    fn open_ffmpeg_session(
        &self,
        codec: crate::ffmpeg_bridge::VideoCodec,
        w: u32,
        h: u32,
    ) -> Option<BridgeSession> {
        let bridge = crate::ffmpeg_bridge::FfmpegBridge::load().ok()?;
        if self.is_encoder {
            if w < 2 || h < 2 || !bridge.swscale_available() {
                return None;
            }
            let mut cfg = crate::ffmpeg_bridge::EncoderConfig::new(w, h);
            if let Some(b) = self.bitrate_bps {
                cfg.bit_rate = b as u64;
            }
            if let Some(fps) = self.frame_rate {
                let n = fps.round() as i32;
                if n > 0 {
                    cfg.time_base_num = 1;
                    cfg.time_base_den = n;
                }
            }
            bridge
                .open_encoder(codec, &cfg)
                .ok()
                .map(BridgeSession::FfmpegEncoder)
        } else {
            bridge
                .open_decoder(codec)
                .ok()
                .map(BridgeSession::FfmpegDecoder)
        }
    }

    fn frame_dims(&self) -> (u32, u32) {
        if self.width >= 2 && self.height >= 2 {
            (self.width & !1, self.height & !1)
        } else {
            (16, 16)
        }
    }

    /// Queue one compressed access unit (decoder) or raw frame (encoder).
    /// Empty payloads are ignored, mirroring the android `queueInputBuffer`
    /// flag-only calls.
    pub fn queue_input(&mut self, data: &[u8], pts_us: i64) {
        if !self.started || data.is_empty() {
            return;
        }
        self.samples_in += 1;
        let mut session = self.session.take();
        let output: Vec<CodecOutputSample> = match session.as_mut() {
            Some(BridgeSession::Decoder(dec)) => {
                let (_, keyframes) = parse_annex_b_nals(data, is_hevc_mime(&self.mime));
                let keyframe = keyframes > 0;
                match video_codec_for(&self.mime) {
                    Some((codec, _)) => {
                        let unit =
                            crate::media_foundation::AccessUnit::new(codec, data.to_vec(), pts_us)
                                .with_keyframe(keyframe);
                        match dec.feed(&unit).and_then(|_| dec.drain()) {
                            Ok(frames) if !frames.is_empty() => frames
                                .into_iter()
                                .map(|f| CodecOutputSample {
                                    data: f.data,
                                    pts_us: f.pts_us,
                                    keyframe,
                                })
                                .collect(),
                            Ok(_) => {
                                self.last_error =
                                    "decoder produced no frame; using synthetic fallback"
                                        .to_string();
                                self.fallback_events += 1;
                                self.synthetic_samples(data, pts_us, keyframe)
                            }
                            Err(err) => {
                                self.last_error = err.to_string();
                                self.fallback_events += 1;
                                self.synthetic_samples(data, pts_us, keyframe)
                            }
                        }
                    }
                    None => self.synthetic_samples(data, pts_us, keyframe),
                }
            }
            Some(BridgeSession::Encoder(enc)) => {
                let (w, h) = self.frame_dims();
                match build_encoder_frame(data, w, h, pts_us) {
                    Ok(frame) => match enc.feed_frame(&frame).and_then(|_| enc.drain()) {
                        Ok(units) if !units.is_empty() => units
                            .into_iter()
                            .map(|u| CodecOutputSample {
                                data: u.data,
                                pts_us: u.pts_us,
                                keyframe: u.keyframe,
                            })
                            .collect(),
                        Ok(_) => {
                            self.last_error =
                                "encoder produced no frame; using synthetic fallback".to_string();
                            self.fallback_events += 1;
                            self.synthetic_samples(data, pts_us, true)
                        }
                        Err(err) => {
                            self.last_error = err.to_string();
                            self.fallback_events += 1;
                            self.synthetic_samples(data, pts_us, true)
                        }
                    },
                    Err(msg) => {
                        self.last_error = msg;
                        self.fallback_events += 1;
                        self.synthetic_samples(data, pts_us, true)
                    }
                }
            }
            Some(BridgeSession::FfmpegDecoder(decoder)) => {
                match decoder.decode_to_rgba(data, Some(pts_us)) {
                    Ok(frames) if !frames.is_empty() => frames
                        .into_iter()
                        .map(|f| CodecOutputSample {
                            data: f.data,
                            pts_us: f.pts.unwrap_or(pts_us),
                            keyframe: false,
                        })
                        .collect(),
                    Ok(_) => {
                        self.last_error =
                            "decoder produced no frame; using synthetic fallback".to_string();
                        self.fallback_events += 1;
                        self.synthetic_samples(data, pts_us, false)
                    }
                    Err(err) => {
                        self.last_error = err.to_string();
                        self.fallback_events += 1;
                        self.synthetic_samples(data, pts_us, false)
                    }
                }
            }
            Some(BridgeSession::FfmpegEncoder(encoder)) => {
                let (w, h) = self.frame_dims();
                match nv12_or_rgba_to_rgba(data, w, h) {
                    Some(rgba) => match encoder.encode_rgba(&rgba, pts_us) {
                        Ok(packets) if !packets.is_empty() => packets
                            .into_iter()
                            .map(|p| CodecOutputSample {
                                data: p.data,
                                pts_us: p.pts.unwrap_or(pts_us),
                                keyframe: p.keyframe,
                            })
                            .collect(),
                        Ok(_) => {
                            self.last_error =
                                "encoder produced no frame; using synthetic fallback".to_string();
                            self.fallback_events += 1;
                            self.synthetic_samples(data, pts_us, true)
                        }
                        Err(err) => {
                            self.last_error = err.to_string();
                            self.fallback_events += 1;
                            self.synthetic_samples(data, pts_us, true)
                        }
                    },
                    None => {
                        self.last_error = format!(
                            "encoder input buffer of {} bytes does not match {}x{} NV12 or RGBA",
                            data.len(),
                            w,
                            h
                        );
                        self.fallback_events += 1;
                        self.synthetic_samples(data, pts_us, true)
                    }
                }
            }
            None => {
                self.fallback_events += 1;
                let (_, keyframes) = parse_annex_b_nals(data, is_hevc_mime(&self.mime));
                self.synthetic_samples(data, pts_us, keyframes > 0)
            }
        };
        self.session = session;
        for sample in output {
            self.samples_out += 1;
            self.pending.push_back(sample);
        }
    }

    fn synthetic_samples(
        &self,
        data: &[u8],
        pts_us: i64,
        keyframe: bool,
    ) -> Vec<CodecOutputSample> {
        if self.is_encoder {
            let mut out = Vec::with_capacity(6 + data.len().min(256));
            out.extend_from_slice(&[0, 0, 0, 1, 0x65]);
            out.extend_from_slice(&data[..data.len().min(256)]);
            vec![CodecOutputSample {
                data: out,
                pts_us,
                keyframe: true,
            }]
        } else {
            let (w, h) = self.frame_dims();
            let mut rgba = vec![0u8; (w as usize) * (h as usize) * 4];
            let r = if keyframe {
                0xFF
            } else {
                ((data.len() as u64).wrapping_mul(37) & 0xFF) as u8
            };
            let g = ((pts_us >> 8) & 0xFF) as u8;
            let b = data.first().copied().unwrap_or(0x40);
            for px in rgba.chunks_exact_mut(4) {
                px[0] = r;
                px[1] = g;
                px[2] = b;
                px[3] = 0xFF;
            }
            vec![CodecOutputSample {
                data: rgba,
                pts_us,
                keyframe,
            }]
        }
    }

    /// Pop every available output sample.
    pub fn drain(&mut self) -> Vec<CodecOutputSample> {
        self.pending.drain(..).collect()
    }

    /// Pop the next available output sample.
    pub fn next_output(&mut self) -> Option<CodecOutputSample> {
        self.pending.pop_front()
    }

    /// Signal end-of-stream; remaining backend output is drained into the
    /// pending queue so the caller can hand it out before emitting EOS.
    pub fn signal_eos(&mut self) {
        if !self.started || self.draining {
            return;
        }
        self.draining = true;
        let mut session = self.session.take();
        let mut out = Vec::new();
        match session.as_mut() {
            Some(BridgeSession::Decoder(dec)) => {
                if let Err(err) = dec.signal_eos() {
                    self.last_error = err.to_string();
                }
                match dec.drain() {
                    Ok(frames) => out.extend(frames.into_iter().map(|f| CodecOutputSample {
                        data: f.data,
                        pts_us: f.pts_us,
                        keyframe: false,
                    })),
                    Err(err) => self.last_error = err.to_string(),
                }
            }
            Some(BridgeSession::Encoder(enc)) => match enc.finish() {
                Ok(units) => out.extend(units.into_iter().map(|u| CodecOutputSample {
                    data: u.data,
                    pts_us: u.pts_us,
                    keyframe: u.keyframe,
                })),
                Err(err) => self.last_error = err.to_string(),
            },
            Some(BridgeSession::FfmpegDecoder(decoder)) => {
                if let Err(err) = decoder.flush() {
                    self.last_error = err.to_string();
                }
                while let Ok(Some(frame)) = decoder.receive_rgba() {
                    out.push(CodecOutputSample {
                        data: frame.data,
                        pts_us: frame.pts.unwrap_or(0),
                        keyframe: false,
                    });
                }
            }
            Some(BridgeSession::FfmpegEncoder(encoder)) => {
                if let Err(err) = encoder.flush() {
                    self.last_error = err.to_string();
                }
                while let Ok(Some(packet)) = encoder.receive_packet() {
                    out.push(CodecOutputSample {
                        data: packet.data,
                        pts_us: packet.pts.unwrap_or(0),
                        keyframe: packet.keyframe,
                    });
                }
            }
            None => {}
        }
        self.session = session;
        for sample in out {
            self.samples_out += 1;
            self.pending.push_back(sample);
        }
    }

    /// Discard pending output and return the backend session to a fresh state.
    pub fn reset(&mut self) {
        self.pending.clear();
        self.draining = false;
        match &mut self.session {
            Some(BridgeSession::Decoder(dec)) => {
                let _ = dec.reset();
            }
            Some(BridgeSession::Encoder(enc)) => {
                let _ = enc.reset();
            }
            Some(BridgeSession::FfmpegDecoder(decoder)) => decoder.reset(),
            Some(BridgeSession::FfmpegEncoder(encoder)) => encoder.reset(),
            None => {}
        }
    }

    /// Stop and release the backend session.
    pub fn stop(&mut self) {
        self.started = false;
        self.draining = false;
        self.pending.clear();
        self.session = None;
        self.backend = CodecBackendKind::Unconfigured;
    }
}

fn build_encoder_frame(
    data: &[u8],
    w: u32,
    h: u32,
    pts_us: i64,
) -> std::result::Result<crate::media_foundation::VideoFrame, String> {
    use crate::media_foundation as mf;
    if w < 2 || h < 2 {
        return Err("encoder size is not configured".to_string());
    }
    let pixels = (w as usize) * (h as usize);
    if data.len() == pixels * 4 {
        let nv12 = mf::rgba_to_nv12(data, w, h).map_err(|e| e.to_string())?;
        mf::VideoFrame::nv12(w, h, pts_us, nv12).map_err(|e| e.to_string())
    } else if data.len() == pixels * 3 / 2 {
        mf::VideoFrame::nv12(w, h, pts_us, data.to_vec()).map_err(|e| e.to_string())
    } else {
        Err(format!(
            "encoder input buffer of {} bytes does not match {}x{} NV12 or RGBA",
            data.len(),
            w,
            h
        ))
    }
}

fn nv12_or_rgba_to_rgba(data: &[u8], w: u32, h: u32) -> Option<Vec<u8>> {
    use crate::media_foundation as mf;
    if w < 2 || h < 2 {
        return None;
    }
    let pixels = (w as usize) * (h as usize);
    if data.len() == pixels * 4 {
        Some(data.to_vec())
    } else if data.len() == pixels * 3 / 2 {
        mf::nv12_to_rgba(data, w, h).ok()
    } else {
        None
    }
}
