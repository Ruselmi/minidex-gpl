// SPDX-License-Identifier: GPL-3.0-or-later
//! Android NDK `libmediandk` host state for the M8 HLE layer.
//!
//! Provides the backing state machine for `AMediaCodec`, `AMediaFormat`,
//! `AMediaCrypto`, `AMediaExtractor` and `AMediaMuxer`. The HLE thunk layer
//! (`hle_thunks.rs`) owns all guest pointer marshalling: it maps a guest
//! pointer to a stable `u64` handle allocated by [`MediaCodecHost`], copies
//! guest data into the software buffer slots and converts the returned
//! constants back to `media_status_t` values.
//!
//! The codec implementation is a deterministic software codec: input buffers
//! are consumed synchronously when queued (`queue_input_buffer`) and output
//! buffers are produced from the matching payload; `c2.android.avc`, `hevc`,
//! `av1` and `vp9` decoder/encoder names are accepted. Asynchronous
//! notification callbacks are emulated as a drainable event queue
//! ([`MediaCodecHost::drain_codec_events`]) rather than re-entrant calls, so
//! the HLE layer can dispatch them into the JIT guest at a safe point.

use std::collections::{HashMap, VecDeque};

// ---------------------------------------------------------------------------
// media_status_t values (NdkMediaError.h)
// ---------------------------------------------------------------------------

pub const AMEDIA_OK: i32 = 0;
pub const AMEDIA_ERROR_UNKNOWN: i32 = -10000;
pub const AMEDIA_ERROR_INVALID_PARAMETER: i32 = -10001;
pub const AMEDIA_ERROR_INVALID_OPERATION: i32 = -10002;
pub const AMEDIA_ERROR_INVALID_OBJECT: i32 = -10003;
pub const AMEDIA_ERROR_INVALID_DATA: i32 = -10004;
pub const AMEDIA_ERROR_UNSUPPORTED: i32 = -10005;
pub const AMEDIA_ERROR_TIMED_OUT: i32 = -10006;
pub const AMEDIA_ERROR_END_OF_STREAM: i32 = -10100;
pub const AMEDIACODEC_ERROR_INSUFFICIENT_RESOURCE: i32 = 1100;
pub const AMEDIACODEC_ERROR_RECLAIMED: i32 = 1101;

// ---------------------------------------------------------------------------
// AMediaCodec constants (NdkMediaCodec.h)
// ---------------------------------------------------------------------------

pub const AMEDIACODEC_BUFFER_FLAG_KEY_FRAME: u32 = 1;
pub const AMEDIACODEC_BUFFER_FLAG_CODEC_CONFIG: u32 = 2;
pub const AMEDIACODEC_BUFFER_FLAG_END_OF_STREAM: u32 = 4;
pub const AMEDIACODEC_BUFFER_FLAG_PARTIAL_FRAME: u32 = 8;

const BUFFER_FLAGS_ALLOWED: u32 = AMEDIACODEC_BUFFER_FLAG_KEY_FRAME
    | AMEDIACODEC_BUFFER_FLAG_CODEC_CONFIG
    | AMEDIACODEC_BUFFER_FLAG_END_OF_STREAM
    | AMEDIACODEC_BUFFER_FLAG_PARTIAL_FRAME;

pub const AMEDIACODEC_CONFIGURE_FLAG_ENCODE: u32 = 1;

pub const AMEDIACODEC_INFO_OUTPUT_BUFFERS_CHANGED: i32 = -3;
pub const AMEDIACODEC_INFO_OUTPUT_FORMAT_CHANGED: i32 = -2;
pub const AMEDIACODEC_INFO_TRY_AGAIN_LATER: i32 = -1;

// ---------------------------------------------------------------------------
// AMediaFormat keys and well-known values
// ---------------------------------------------------------------------------

pub const KEY_MIME: &str = "mime";
pub const KEY_WIDTH: &str = "width";
pub const KEY_HEIGHT: &str = "height";
pub const KEY_CSD0: &str = "csd-0";
pub const KEY_CSD1: &str = "csd-1";
pub const KEY_BITRATE: &str = "bitrate";
pub const KEY_FRAME_RATE: &str = "frame-rate";
pub const KEY_COLOR_FORMAT: &str = "color-format";
pub const KEY_PROFILE: &str = "profile";
pub const KEY_LEVEL: &str = "level";
pub const KEY_MAX_INPUT_SIZE: &str = "max-input-size";

/// `COLOR_FormatYUV420Flexible`; default decoder output color format.
pub const COLOR_FORMAT_YUV420_FLEXIBLE: i32 = 21;

// ---------------------------------------------------------------------------
// Codec naming (c2.android.* software codecs)
// ---------------------------------------------------------------------------

/// Supported software codec names exposed to `AMediaCodec_createCodecByName`.
pub const SUPPORTED_CODECS: [&str; 8] = [
    "c2.android.avc.decoder",
    "c2.android.avc.encoder",
    "c2.android.hevc.decoder",
    "c2.android.hevc.encoder",
    "c2.android.av1.decoder",
    "c2.android.av1.encoder",
    "c2.android.vp9.decoder",
    "c2.android.vp9.encoder",
];

const CODEC_MIMES: [(&str, &str); 4] = [
    ("avc", "video/avc"),
    ("hevc", "video/hevc"),
    ("av1", "video/av01"),
    ("vp9", "video/x-vnd.on2.vp9"),
];

/// Default software buffer pool sizing.
pub const DEFAULT_INPUT_BUFFERS: usize = 4;
pub const DEFAULT_OUTPUT_BUFFERS: usize = 4;
pub const DEFAULT_INPUT_BUFFER_SIZE: usize = 64 * 1024;

/// ClearKey crypto scheme UUID (`1077efec-c0b2-4d02-ace3-3c1e52e2fb4b`).
pub const CLEAR_KEY_UUID: [u8; 16] = [
    0x10, 0x77, 0xef, 0xec, 0xc0, 0xb2, 0x4d, 0x02, 0xac, 0xe3, 0x3c, 0x1e, 0x52, 0xe2, 0xfb,
    0x4b,
];
/// Widevine crypto scheme UUID (`edef8ba9-79d6-4ace-a3c8-27dcd51d21ed`).
pub const WIDEVINE_UUID: [u8; 16] = [
    0xed, 0xef, 0x8b, 0xa9, 0x79, 0xd6, 0x4a, 0xce, 0xa3, 0xc8, 0x27, 0xdc, 0xd5, 0x1d, 0x21,
    0xed,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodecKind {
    Decoder,
    Encoder,
}

/// Parse a supported `c2.android.<id>.<decoder|encoder>` codec name into its
/// kind and MIME type. Returns `None` for unsupported names.
pub fn parse_codec_name(name: &str) -> Option<(CodecKind, &'static str)> {
    let rest = name.strip_prefix("c2.android.")?;
    let (id, suffix) = rest.rsplit_once('.')?;
    let kind = match suffix {
        "decoder" => CodecKind::Decoder,
        "encoder" => CodecKind::Encoder,
        _ => return None,
    };
    let mime = CODEC_MIMES
        .iter()
        .find(|(key, _)| *key == id)
        .map(|(_, mime)| *mime)?;
    Some((kind, mime))
}

/// Resolve the canonical `c2.android.*` codec name for a MIME type and kind.
pub fn codec_name_for_mime(mime: &str, kind: CodecKind) -> Option<&'static str> {
    let (id, _) = CODEC_MIMES.iter().find(|(_, m)| *m == mime)?;
    let suffix = match kind {
        CodecKind::Decoder => "decoder",
        CodecKind::Encoder => "encoder",
    };
    SUPPORTED_CODECS
        .iter()
        .find(|name| **name == format!("c2.android.{id}.{suffix}"))
        .copied()
}

// ---------------------------------------------------------------------------
// AMediaCodecBufferInfo
// ---------------------------------------------------------------------------

/// Mirrors `AMediaCodecBufferInfo`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BufferInfo {
    pub offset: u32,
    pub size: u32,
    pub presentation_time_us: i64,
    pub flags: u32,
}

// ---------------------------------------------------------------------------
// AMediaFormat
// ---------------------------------------------------------------------------

/// Typed value stored in a [`MediaFormat`].
#[derive(Debug, Clone, PartialEq)]
pub enum FormatValue {
    Int32(i32),
    Int64(i64),
    Float(f32),
    String(String),
    Buffer(Vec<u8>),
}

/// Host state for an `AMediaFormat`. Typed like the NDK accessors: reading a
/// key with the wrong type returns `None` (matching `AMediaFormat_get*`
/// returning `false`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MediaFormat {
    entries: HashMap<String, FormatValue>,
}

impl MediaFormat {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_string(&mut self, key: &str, value: &str) {
        self.entries
            .insert(key.to_string(), FormatValue::String(value.to_string()));
    }

    pub fn set_i32(&mut self, key: &str, value: i32) {
        self.entries.insert(key.to_string(), FormatValue::Int32(value));
    }

    pub fn set_i64(&mut self, key: &str, value: i64) {
        self.entries.insert(key.to_string(), FormatValue::Int64(value));
    }

    pub fn set_f32(&mut self, key: &str, value: f32) {
        self.entries.insert(key.to_string(), FormatValue::Float(value));
    }

    pub fn set_buffer(&mut self, key: &str, value: &[u8]) {
        self.entries
            .insert(key.to_string(), FormatValue::Buffer(value.to_vec()));
    }

    pub fn get_string(&self, key: &str) -> Option<&str> {
        match self.entries.get(key) {
            Some(FormatValue::String(s)) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn get_i32(&self, key: &str) -> Option<i32> {
        match self.entries.get(key) {
            Some(FormatValue::Int32(v)) => Some(*v),
            _ => None,
        }
    }

    pub fn get_i64(&self, key: &str) -> Option<i64> {
        match self.entries.get(key) {
            Some(FormatValue::Int64(v)) => Some(*v),
            _ => None,
        }
    }

    pub fn get_f32(&self, key: &str) -> Option<f32> {
        match self.entries.get(key) {
            Some(FormatValue::Float(v)) => Some(*v),
            _ => None,
        }
    }

    pub fn get_buffer(&self, key: &str) -> Option<&[u8]> {
        match self.entries.get(key) {
            Some(FormatValue::Buffer(b)) => Some(b.as_slice()),
            _ => None,
        }
    }

    pub fn remove(&mut self, key: &str) -> bool {
        self.entries.remove(key).is_some()
    }

    pub fn contains(&self, key: &str) -> bool {
        self.entries.contains_key(key)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn keys(&self) -> Vec<&str> {
        let mut keys: Vec<&str> = self.entries.keys().map(|k| k.as_str()).collect();
        keys.sort_unstable();
        keys
    }

    pub fn set_mime(&mut self, mime: &str) {
        self.set_string(KEY_MIME, mime);
    }

    pub fn mime(&self) -> Option<&str> {
        self.get_string(KEY_MIME)
    }

    pub fn set_dimensions(&mut self, width: i32, height: i32) {
        self.set_i32(KEY_WIDTH, width);
        self.set_i32(KEY_HEIGHT, height);
    }

    pub fn width(&self) -> Option<i32> {
        self.get_i32(KEY_WIDTH)
    }

    pub fn height(&self) -> Option<i32> {
        self.get_i32(KEY_HEIGHT)
    }

    pub fn set_csd(&mut self, index: usize, data: &[u8]) {
        self.set_buffer(&format!("csd-{index}"), data);
    }

    pub fn csd(&self, index: usize) -> Option<&[u8]> {
        self.get_buffer(&format!("csd-{index}"))
    }

    pub fn set_bitrate(&mut self, bps: i32) {
        self.set_i32(KEY_BITRATE, bps);
    }

    pub fn bitrate(&self) -> Option<i32> {
        self.get_i32(KEY_BITRATE)
    }

    pub fn set_frame_rate(&mut self, fps: f32) {
        self.set_f32(KEY_FRAME_RATE, fps);
    }

    pub fn frame_rate(&self) -> Option<f32> {
        self.get_f32(KEY_FRAME_RATE)
    }

    pub fn set_color_format(&mut self, color_format: i32) {
        self.set_i32(KEY_COLOR_FORMAT, color_format);
    }

    pub fn color_format(&self) -> Option<i32> {
        self.get_i32(KEY_COLOR_FORMAT)
    }

    pub fn set_profile(&mut self, profile: i32) {
        self.set_i32(KEY_PROFILE, profile);
    }

    pub fn profile(&self) -> Option<i32> {
        self.get_i32(KEY_PROFILE)
    }

    pub fn set_level(&mut self, level: i32) {
        self.set_i32(KEY_LEVEL, level);
    }

    pub fn level(&self) -> Option<i32> {
        self.get_i32(KEY_LEVEL)
    }
}

fn derive_output_format(kind: CodecKind, input: &MediaFormat) -> MediaFormat {
    let mut out = input.clone();
    if kind == CodecKind::Decoder {
        if !out.contains(KEY_COLOR_FORMAT) {
            out.set_color_format(COLOR_FORMAT_YUV420_FLEXIBLE);
        }
        if let (Some(w), Some(h)) = (out.width(), out.height()) {
            if w > 0 && h > 0 {
                out.set_i32("crop-left", 0);
                out.set_i32("crop-top", 0);
                out.set_i32("crop-right", w - 1);
                out.set_i32("crop-bottom", h - 1);
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Codec state machine
// ---------------------------------------------------------------------------

/// Lifecycle state of an `AMediaCodec`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodecState {
    Created,
    Configured,
    Started,
    Stopped,
}

/// Result of `AMediaCodec_dequeueOutputBuffer`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputDequeue {
    Buffer(usize),
    OutputFormatChanged,
    OutputBuffersChanged,
    TryAgainLater,
}

impl OutputDequeue {
    /// Convert to the raw NDK return value.
    pub fn to_i32(self) -> i32 {
        match self {
            Self::Buffer(index) => index as i32,
            Self::OutputFormatChanged => AMEDIACODEC_INFO_OUTPUT_FORMAT_CHANGED,
            Self::OutputBuffersChanged => AMEDIACODEC_INFO_OUTPUT_BUFFERS_CHANGED,
            Self::TryAgainLater => AMEDIACODEC_INFO_TRY_AGAIN_LATER,
        }
    }
}

/// Registered async callback target (`AMediaCodec_setAsyncNotifyCallback`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AsyncCallback {
    pub callback_va: u64,
    pub userdata: u64,
}

/// Event queued for an async callback; drained by the HLE layer.
#[derive(Debug, Clone, PartialEq)]
pub enum CodecEvent {
    InputBufferAvailable(usize),
    OutputBufferAvailable(usize, BufferInfo),
    OutputFormatChanged,
    Error(i32),
    FrameRendered(usize, i64),
}

/// Per-session codec accounting (reset on `start_codec`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CodecStats {
    pub inputs_queued: u64,
    pub bytes_queued: u64,
    pub config_buffers: u64,
    pub outputs_produced: u64,
    pub bytes_produced: u64,
    pub outputs_dequeued: u64,
    pub outputs_released: u64,
    pub frames_rendered: u64,
    pub frames_dropped: u64,
    pub eos_queued: bool,
}

/// Snapshot of the software buffer pools.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BufferPoolStats {
    pub input_total: usize,
    pub input_free: usize,
    pub input_dequeued: usize,
    pub output_total: usize,
    pub output_free: usize,
    pub output_ready: usize,
    pub output_dequeued: usize,
    pub pending_outputs: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SlotState {
    /// Owned by the codec pool.
    Free,
    /// Owned by the app (dequeued input, announced async output, or
    /// dequeued output).
    Dequeued,
    /// Produced output waiting for a synchronous dequeue.
    Ready,
}

#[derive(Debug, Clone)]
struct BufferSlot {
    state: SlotState,
    capacity: usize,
    data: Vec<u8>,
    info: BufferInfo,
}

impl BufferSlot {
    fn input(capacity: usize) -> Self {
        Self {
            state: SlotState::Free,
            capacity,
            data: vec![0u8; capacity],
            info: BufferInfo::default(),
        }
    }

    fn output() -> Self {
        Self {
            state: SlotState::Free,
            capacity: 0,
            data: Vec::new(),
            info: BufferInfo::default(),
        }
    }

    fn reset_input(&mut self) {
        self.state = SlotState::Free;
        self.info = BufferInfo::default();
        self.data.iter_mut().for_each(|b| *b = 0);
    }

    fn reset_output(&mut self) {
        self.state = SlotState::Free;
        self.capacity = 0;
        self.data.clear();
        self.info = BufferInfo::default();
    }
}

/// Host state of a single `AMediaCodec` instance.
#[derive(Debug, Clone)]
pub struct MediaCodecState {
    name: String,
    kind: CodecKind,
    state: CodecState,
    mime: String,
    input_format: MediaFormat,
    output_format: MediaFormat,
    crypto: Option<u64>,
    flags: u32,
    input_buffers: Vec<BufferSlot>,
    output_buffers: Vec<BufferSlot>,
    ready_queue: VecDeque<usize>,
    pending_outputs: VecDeque<(Vec<u8>, BufferInfo)>,
    format_changed_pending: bool,
    buffers_changed_pending: bool,
    eos_queued: bool,
    output_frames: u64,
    async_cb: Option<AsyncCallback>,
    events: VecDeque<CodecEvent>,
    stats: CodecStats,
}

impl MediaCodecState {
    fn new(name: &str, kind: CodecKind, mime: &str) -> Self {
        Self {
            name: name.to_string(),
            kind,
            state: CodecState::Created,
            mime: mime.to_string(),
            input_format: MediaFormat::new(),
            output_format: MediaFormat::new(),
            crypto: None,
            flags: 0,
            input_buffers: Vec::new(),
            output_buffers: Vec::new(),
            ready_queue: VecDeque::new(),
            pending_outputs: VecDeque::new(),
            format_changed_pending: false,
            buffers_changed_pending: false,
            eos_queued: false,
            output_frames: 0,
            async_cb: None,
            events: VecDeque::new(),
            stats: CodecStats::default(),
        }
    }

    pub fn state(&self) -> CodecState {
        self.state
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn kind(&self) -> CodecKind {
        self.kind
    }

    pub fn mime(&self) -> &str {
        &self.mime
    }

    pub fn input_format(&self) -> &MediaFormat {
        &self.input_format
    }

    pub fn output_format(&self) -> &MediaFormat {
        &self.output_format
    }

    pub fn crypto(&self) -> Option<u64> {
        self.crypto
    }

    pub fn configure_flags(&self) -> u32 {
        self.flags
    }

    pub fn stats(&self) -> CodecStats {
        self.stats
    }

    pub fn async_callback(&self) -> Option<AsyncCallback> {
        self.async_cb
    }

    pub fn buffer_stats(&self) -> BufferPoolStats {
        let count = |slots: &[BufferSlot], want: SlotState| {
            slots.iter().filter(|s| s.state == want).count()
        };
        BufferPoolStats {
            input_total: self.input_buffers.len(),
            input_free: count(&self.input_buffers, SlotState::Free),
            input_dequeued: count(&self.input_buffers, SlotState::Dequeued),
            output_total: self.output_buffers.len(),
            output_free: count(&self.output_buffers, SlotState::Free),
            output_ready: count(&self.output_buffers, SlotState::Ready),
            output_dequeued: count(&self.output_buffers, SlotState::Dequeued),
            pending_outputs: self.pending_outputs.len(),
        }
    }

    fn config_payload(&self) -> Vec<u8> {
        let mut out = Vec::new();
        if let Some(csd0) = self.input_format.get_buffer(KEY_CSD0) {
            out.extend_from_slice(csd0);
        }
        if let Some(csd1) = self.input_format.get_buffer(KEY_CSD1) {
            out.extend_from_slice(csd1);
        }
        out
    }

    fn configure(&mut self, format: &MediaFormat, crypto: Option<u64>, flags: u32) -> Result<(), i32> {
        if !matches!(self.state, CodecState::Created | CodecState::Stopped) {
            return Err(AMEDIA_ERROR_INVALID_OPERATION);
        }
        if flags & !AMEDIACODEC_CONFIGURE_FLAG_ENCODE != 0 {
            return Err(AMEDIA_ERROR_INVALID_PARAMETER);
        }
        let wants_encode = flags & AMEDIACODEC_CONFIGURE_FLAG_ENCODE != 0;
        if wants_encode != (self.kind == CodecKind::Encoder) {
            return Err(AMEDIA_ERROR_INVALID_PARAMETER);
        }
        let mime = format.mime().ok_or(AMEDIA_ERROR_INVALID_PARAMETER)?;
        if mime != self.mime {
            return Err(AMEDIA_ERROR_INVALID_PARAMETER);
        }
        self.flags = flags;
        self.crypto = crypto;
        self.input_format = format.clone();
        self.output_format = derive_output_format(self.kind, format);
        let capacity = format
            .get_i32(KEY_MAX_INPUT_SIZE)
            .filter(|&v| v > 0)
            .map(|v| v as usize)
            .unwrap_or(DEFAULT_INPUT_BUFFER_SIZE);
        self.input_buffers = (0..DEFAULT_INPUT_BUFFERS)
            .map(|_| BufferSlot::input(capacity))
            .collect();
        self.output_buffers = (0..DEFAULT_OUTPUT_BUFFERS)
            .map(|_| BufferSlot::output())
            .collect();
        self.pending_outputs.clear();
        self.events.clear();
        self.format_changed_pending = false;
        self.buffers_changed_pending = false;
        self.eos_queued = false;
        self.output_frames = 0;
        self.stats = CodecStats::default();
        self.state = CodecState::Configured;
        Ok(())
    }

    fn reset_buffers(&mut self) {
        for slot in &mut self.input_buffers {
            slot.reset_input();
        }
        for slot in &mut self.output_buffers {
            slot.reset_output();
        }
        self.ready_queue.clear();
        self.pending_outputs.clear();
        self.format_changed_pending = false;
        self.buffers_changed_pending = false;
    }

    fn signal_format_changed(&mut self) {
        if self.async_cb.is_some() {
            self.events.push_back(CodecEvent::OutputFormatChanged);
        } else {
            self.format_changed_pending = true;
        }
    }

    fn announce_inputs(&mut self) {
        if self.async_cb.is_none() || self.eos_queued {
            return;
        }
        let free: Vec<usize> = self
            .input_buffers
            .iter()
            .enumerate()
            .filter(|(_, s)| s.state == SlotState::Free)
            .map(|(i, _)| i)
            .collect();
        for idx in free {
            self.input_buffers[idx].state = SlotState::Dequeued;
            self.events.push_back(CodecEvent::InputBufferAvailable(idx));
        }
    }

    fn produce_output(&mut self, payload: Vec<u8>, info: BufferInfo) {
        self.pending_outputs.push_back((payload, info));
        self.materialize_outputs();
    }

    fn materialize_outputs(&mut self) {
        loop {
            let Some(idx) = self
                .output_buffers
                .iter()
                .position(|s| s.state == SlotState::Free)
            else {
                break;
            };
            let Some((payload, info)) = self.pending_outputs.pop_front() else {
                break;
            };
            let size = payload.len() as u32;
            let slot = &mut self.output_buffers[idx];
            slot.data = payload;
            slot.capacity = slot.data.len();
            slot.info = info;
            self.stats.outputs_produced += 1;
            self.stats.bytes_produced += size as u64;
            if self.async_cb.is_some() {
                slot.state = SlotState::Dequeued;
                self.events
                    .push_back(CodecEvent::OutputBufferAvailable(idx, info));
            } else {
                slot.state = SlotState::Ready;
                self.ready_queue.push_back(idx);
            }
        }
    }

    fn start(&mut self) -> Result<(), i32> {
        if self.state != CodecState::Configured {
            return Err(AMEDIA_ERROR_INVALID_OPERATION);
        }
        self.state = CodecState::Started;
        self.reset_buffers();
        self.events.clear();
        self.eos_queued = false;
        self.output_frames = 0;
        self.stats = CodecStats::default();
        let csd = self.config_payload();
        if !csd.is_empty() {
            self.signal_format_changed();
            let info = BufferInfo {
                offset: 0,
                size: csd.len() as u32,
                presentation_time_us: 0,
                flags: AMEDIACODEC_BUFFER_FLAG_CODEC_CONFIG,
            };
            self.produce_output(csd, info);
        }
        self.announce_inputs();
        Ok(())
    }

    fn stop(&mut self) -> i32 {
        self.reset_buffers();
        self.events.clear();
        self.eos_queued = false;
        self.output_frames = 0;
        self.state = CodecState::Stopped;
        AMEDIA_OK
    }

    fn flush(&mut self) -> Result<(), i32> {
        if self.state != CodecState::Started {
            return Err(AMEDIA_ERROR_INVALID_OPERATION);
        }
        self.reset_buffers();
        self.events.clear();
        self.eos_queued = false;
        self.output_frames = 0;
        self.announce_inputs();
        Ok(())
    }

    fn dequeue_input(&mut self, _timeout_us: i64) -> Result<Option<usize>, i32> {
        if self.state != CodecState::Started {
            return Err(AMEDIA_ERROR_INVALID_OPERATION);
        }
        if self.eos_queued || self.async_cb.is_some() {
            return Ok(None);
        }
        if let Some(idx) = self
            .input_buffers
            .iter()
            .position(|s| s.state == SlotState::Free)
        {
            self.input_buffers[idx].state = SlotState::Dequeued;
            return Ok(Some(idx));
        }
        Ok(None)
    }

    fn queue_input(
        &mut self,
        index: i32,
        offset: u32,
        size: u32,
        pts_us: i64,
        flags: u32,
    ) -> i32 {
        if self.state != CodecState::Started {
            return AMEDIA_ERROR_INVALID_OPERATION;
        }
        if self.eos_queued {
            return AMEDIA_ERROR_INVALID_OPERATION;
        }
        let idx = match check_index(index, self.input_buffers.len()) {
            Ok(idx) => idx,
            Err(e) => return e,
        };
        if flags & !BUFFER_FLAGS_ALLOWED != 0 {
            return AMEDIA_ERROR_INVALID_PARAMETER;
        }
        let slot = &self.input_buffers[idx];
        if slot.state != SlotState::Dequeued {
            return AMEDIA_ERROR_INVALID_OPERATION;
        }
        let start = offset as usize;
        let end = match start.checked_add(size as usize) {
            Some(end) if end <= slot.capacity => end,
            _ => return AMEDIA_ERROR_INVALID_PARAMETER,
        };
        let payload = slot.data[start..end].to_vec();
        {
            let slot = &mut self.input_buffers[idx];
            slot.state = SlotState::Free;
            slot.info = BufferInfo::default();
        }
        self.stats.inputs_queued += 1;
        self.stats.bytes_queued += size as u64;
        let is_config = flags & AMEDIACODEC_BUFFER_FLAG_CODEC_CONFIG != 0;
        let is_eos = flags & AMEDIACODEC_BUFFER_FLAG_END_OF_STREAM != 0;
        if is_config {
            self.stats.config_buffers += 1;
        }
        if self.async_cb.is_some() && !is_eos {
            self.input_buffers[idx].state = SlotState::Dequeued;
            self.events.push_back(CodecEvent::InputBufferAvailable(idx));
        }
        if is_eos {
            self.eos_queued = true;
            self.stats.eos_queued = true;
        }
        if is_config {
            self.signal_format_changed();
            if is_eos {
                let info = BufferInfo {
                    offset: 0,
                    size: 0,
                    presentation_time_us: pts_us,
                    flags: AMEDIACODEC_BUFFER_FLAG_END_OF_STREAM,
                };
                self.produce_output(Vec::new(), info);
            }
            return AMEDIA_OK;
        }
        let mut out_flags = flags
            & (AMEDIACODEC_BUFFER_FLAG_KEY_FRAME
                | AMEDIACODEC_BUFFER_FLAG_PARTIAL_FRAME
                | AMEDIACODEC_BUFFER_FLAG_END_OF_STREAM);
        if self.kind == CodecKind::Encoder && self.output_frames == 0 {
            out_flags |= AMEDIACODEC_BUFFER_FLAG_KEY_FRAME;
        }
        self.output_frames += 1;
        let info = BufferInfo {
            offset: 0,
            size: payload.len() as u32,
            presentation_time_us: pts_us,
            flags: out_flags,
        };
        self.produce_output(payload, info);
        AMEDIA_OK
    }

    fn dequeue_output(&mut self, _timeout_us: i64) -> Result<OutputDequeue, i32> {
        if self.state != CodecState::Started {
            return Err(AMEDIA_ERROR_INVALID_OPERATION);
        }
        if self.async_cb.is_some() {
            return Ok(OutputDequeue::TryAgainLater);
        }
        self.materialize_outputs();
        if self.buffers_changed_pending {
            self.buffers_changed_pending = false;
            return Ok(OutputDequeue::OutputBuffersChanged);
        }
        if self.format_changed_pending {
            self.format_changed_pending = false;
            return Ok(OutputDequeue::OutputFormatChanged);
        }
        while let Some(idx) = self.ready_queue.pop_front() {
            if self.output_buffers[idx].state == SlotState::Ready {
                self.output_buffers[idx].state = SlotState::Dequeued;
                self.stats.outputs_dequeued += 1;
                return Ok(OutputDequeue::Buffer(idx));
            }
        }
        Ok(OutputDequeue::TryAgainLater)
    }

    fn release_output(&mut self, index: i32, render: bool) -> i32 {
        if self.state != CodecState::Started {
            return AMEDIA_ERROR_INVALID_OPERATION;
        }
        let idx = match check_index(index, self.output_buffers.len()) {
            Ok(idx) => idx,
            Err(e) => return e,
        };
        if self.output_buffers[idx].state != SlotState::Dequeued {
            return AMEDIA_ERROR_INVALID_OPERATION;
        }
        let pts = self.output_buffers[idx].info.presentation_time_us;
        self.output_buffers[idx].reset_output();
        self.stats.outputs_released += 1;
        if render {
            self.stats.frames_rendered += 1;
            if self.async_cb.is_some() {
                self.events.push_back(CodecEvent::FrameRendered(idx, pts));
            }
        } else {
            self.stats.frames_dropped += 1;
        }
        self.materialize_outputs();
        AMEDIA_OK
    }

    fn install_async(&mut self, callback_va: u64, userdata: u64) {
        if callback_va == 0 {
            self.async_cb = None;
            return;
        }
        let enabling = self.async_cb.is_none();
        self.async_cb = Some(AsyncCallback {
            callback_va,
            userdata,
        });
        if !enabling || self.state != CodecState::Started {
            return;
        }
        if self.format_changed_pending {
            self.format_changed_pending = false;
            self.events.push_back(CodecEvent::OutputFormatChanged);
        }
        let ready: Vec<usize> = self
            .output_buffers
            .iter()
            .enumerate()
            .filter(|(_, s)| s.state == SlotState::Ready)
            .map(|(i, _)| i)
            .collect();
        for idx in ready {
            self.output_buffers[idx].state = SlotState::Dequeued;
            let info = self.output_buffers[idx].info;
            self.events
                .push_back(CodecEvent::OutputBufferAvailable(idx, info));
        }
        self.ready_queue.clear();
        self.materialize_outputs();
        self.announce_inputs();
    }

    fn drain_events(&mut self) -> Vec<CodecEvent> {
        self.events.drain(..).collect()
    }

    fn set_format_changed(&mut self) {
        self.signal_format_changed();
    }

    fn set_buffers_changed(&mut self) {
        if self.async_cb.is_some() {
            self.events.push_back(CodecEvent::OutputFormatChanged);
        } else {
            self.buffers_changed_pending = true;
        }
    }
}

fn check_index(index: i32, len: usize) -> Result<usize, i32> {
    if index < 0 {
        return Err(AMEDIA_ERROR_INVALID_PARAMETER);
    }
    let idx = index as usize;
    if idx >= len {
        return Err(AMEDIA_ERROR_INVALID_PARAMETER);
    }
    Ok(idx)
}

// ---------------------------------------------------------------------------
// AMediaCrypto
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaCryptoState {
    uuid: [u8; 16],
    init_data_len: usize,
    session_id: Option<Vec<u8>>,
}

impl MediaCryptoState {
    pub fn uuid(&self) -> [u8; 16] {
        self.uuid
    }

    pub fn init_data_len(&self) -> usize {
        self.init_data_len
    }

    pub fn is_encrypted(&self) -> bool {
        self.uuid != CLEAR_KEY_UUID
    }

    pub fn requires_secure_video_decoder(&self) -> bool {
        self.uuid == WIDEVINE_UUID
    }

    pub fn session_id(&self) -> Option<&[u8]> {
        self.session_id.as_deref()
    }
}

// ---------------------------------------------------------------------------
// AMediaExtractor
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DataSource {
    Path(String),
    Buffer { len: usize },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractorSample {
    pub data: Vec<u8>,
    pub pts_us: i64,
    pub flags: u32,
}

#[derive(Debug, Clone)]
struct ExtractorTrackState {
    format: MediaFormat,
    samples: Vec<ExtractorSample>,
    cursor: usize,
    selected: bool,
}

#[derive(Debug, Clone)]
pub struct MediaExtractorState {
    source: Option<DataSource>,
    tracks: Vec<ExtractorTrackState>,
    active_track: Option<usize>,
}

impl MediaExtractorState {
    fn new() -> Self {
        Self {
            source: None,
            tracks: Vec::new(),
            active_track: None,
        }
    }

    pub fn source(&self) -> Option<&DataSource> {
        self.source.as_ref()
    }

    pub fn track_count(&self) -> usize {
        self.tracks.len()
    }

    pub fn is_selected(&self, track: usize) -> Option<bool> {
        self.tracks.get(track).map(|t| t.selected)
    }

    pub fn active_track(&self) -> Option<usize> {
        self.active_track
    }
}

// ---------------------------------------------------------------------------
// AMediaMuxer
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MuxerState {
    Created,
    Started,
    Stopped,
}

#[derive(Debug, Clone)]
struct MuxerTrackState {
    format: MediaFormat,
    samples_written: u64,
    bytes_written: u64,
}

#[derive(Debug, Clone)]
pub struct MediaMuxerState {
    path: String,
    container: String,
    tracks: Vec<MuxerTrackState>,
    state: MuxerState,
    orientation_hint: u32,
    location: Option<(f32, f32)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MuxerStats {
    pub state: MuxerState,
    pub track_count: usize,
    pub samples_written: u64,
    pub bytes_written: u64,
    pub track_samples: Vec<u64>,
    pub track_bytes: Vec<u64>,
}

impl MediaMuxerState {
    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn container(&self) -> &str {
        &self.container
    }

    pub fn state(&self) -> MuxerState {
        self.state
    }

    pub fn track_count(&self) -> usize {
        self.tracks.len()
    }

    pub fn orientation_hint(&self) -> u32 {
        self.orientation_hint
    }

    pub fn location(&self) -> Option<(f32, f32)> {
        self.location
    }

    pub fn track_format(&self, track: usize) -> Option<&MediaFormat> {
        self.tracks.get(track).map(|t| &t.format)
    }

    pub fn stats(&self) -> MuxerStats {
        let mut samples_written = 0;
        let mut bytes_written = 0;
        let mut track_samples = Vec::with_capacity(self.tracks.len());
        let mut track_bytes = Vec::with_capacity(self.tracks.len());
        for t in &self.tracks {
            samples_written += t.samples_written;
            bytes_written += t.bytes_written;
            track_samples.push(t.samples_written);
            track_bytes.push(t.bytes_written);
        }
        MuxerStats {
            state: self.state,
            track_count: self.tracks.len(),
            samples_written,
            bytes_written,
            track_samples,
            track_bytes,
        }
    }
}

// ---------------------------------------------------------------------------
// Handle table
// ---------------------------------------------------------------------------

enum MediaObject {
    Codec(MediaCodecState),
    Format(MediaFormat),
    Extractor(MediaExtractorState),
    Muxer(MediaMuxerState),
    Crypto(MediaCryptoState),
}

/// Root host state for the `libmediandk` HLE surface. Owns every media object
/// created by the guest; handles are opaque `u64` values that HLE thunks
/// hand back to the guest (typically encoded as guest pointers).
pub struct MediaCodecHost {
    next_handle: u64,
    objects: HashMap<u64, MediaObject>,
}

impl Default for MediaCodecHost {
    fn default() -> Self {
        Self::new()
    }
}

impl MediaCodecHost {
    pub fn new() -> Self {
        Self {
            next_handle: 1,
            objects: HashMap::new(),
        }
    }

    /// Number of live objects (codecs, formats, extractors, muxers, cryptos).
    pub fn handle_count(&self) -> usize {
        self.objects.len()
    }

    fn alloc(&mut self, object: MediaObject) -> u64 {
        let handle = self.next_handle.max(1);
        self.next_handle = handle + 1;
        self.objects.insert(handle, object);
        handle
    }

    fn remove_object<F: FnOnce(&MediaObject) -> bool>(&mut self, handle: u64, pred: F) -> i32 {
        let matches = self.objects.get(&handle).map(pred).unwrap_or(false);
        if matches {
            self.objects.remove(&handle);
            AMEDIA_OK
        } else {
            AMEDIA_ERROR_INVALID_OBJECT
        }
    }

    fn codec_ref(&self, handle: u64) -> Result<&MediaCodecState, i32> {
        match self.objects.get(&handle) {
            Some(MediaObject::Codec(c)) => Ok(c),
            _ => Err(AMEDIA_ERROR_INVALID_OBJECT),
        }
    }

    fn codec_mut(&mut self, handle: u64) -> Result<&mut MediaCodecState, i32> {
        match self.objects.get_mut(&handle) {
            Some(MediaObject::Codec(c)) => Ok(c),
            _ => Err(AMEDIA_ERROR_INVALID_OBJECT),
        }
    }

    fn format_ref(&self, handle: u64) -> Result<&MediaFormat, i32> {
        match self.objects.get(&handle) {
            Some(MediaObject::Format(f)) => Ok(f),
            _ => Err(AMEDIA_ERROR_INVALID_OBJECT),
        }
    }

    fn format_mut(&mut self, handle: u64) -> Result<&mut MediaFormat, i32> {
        match self.objects.get_mut(&handle) {
            Some(MediaObject::Format(f)) => Ok(f),
            _ => Err(AMEDIA_ERROR_INVALID_OBJECT),
        }
    }

    fn extractor_ref(&self, handle: u64) -> Result<&MediaExtractorState, i32> {
        match self.objects.get(&handle) {
            Some(MediaObject::Extractor(e)) => Ok(e),
            _ => Err(AMEDIA_ERROR_INVALID_OBJECT),
        }
    }

    fn extractor_mut(&mut self, handle: u64) -> Result<&mut MediaExtractorState, i32> {
        match self.objects.get_mut(&handle) {
            Some(MediaObject::Extractor(e)) => Ok(e),
            _ => Err(AMEDIA_ERROR_INVALID_OBJECT),
        }
    }

    fn muxer_ref(&self, handle: u64) -> Result<&MediaMuxerState, i32> {
        match self.objects.get(&handle) {
            Some(MediaObject::Muxer(m)) => Ok(m),
            _ => Err(AMEDIA_ERROR_INVALID_OBJECT),
        }
    }

    fn muxer_mut(&mut self, handle: u64) -> Result<&mut MediaMuxerState, i32> {
        match self.objects.get_mut(&handle) {
            Some(MediaObject::Muxer(m)) => Ok(m),
            _ => Err(AMEDIA_ERROR_INVALID_OBJECT),
        }
    }

    fn crypto_ref(&self, handle: u64) -> Result<&MediaCryptoState, i32> {
        match self.objects.get(&handle) {
            Some(MediaObject::Crypto(c)) => Ok(c),
            _ => Err(AMEDIA_ERROR_INVALID_OBJECT),
        }
    }

    fn crypto_mut(&mut self, handle: u64) -> Result<&mut MediaCryptoState, i32> {
        match self.objects.get_mut(&handle) {
            Some(MediaObject::Crypto(c)) => Ok(c),
            _ => Err(AMEDIA_ERROR_INVALID_OBJECT),
        }
    }

    // -----------------------------------------------------------------------
    // AMediaFormat
    // -----------------------------------------------------------------------

    pub fn create_format(&mut self) -> u64 {
        self.alloc(MediaObject::Format(MediaFormat::new()))
    }

    pub fn delete_format(&mut self, format: u64) -> i32 {
        self.remove_object(format, |o| matches!(o, MediaObject::Format(_)))
    }

    pub fn format_len(&self, format: u64) -> Result<usize, i32> {
        Ok(self.format_ref(format)?.len())
    }

    pub fn format_keys(&self, format: u64) -> Result<Vec<String>, i32> {
        Ok(self
            .format_ref(format)?
            .keys()
            .into_iter()
            .map(|s| s.to_string())
            .collect())
    }

    pub fn format_has_key(&self, format: u64, key: &str) -> Result<bool, i32> {
        Ok(self.format_ref(format)?.contains(key))
    }

    pub fn format_snapshot(&self, format: u64) -> Result<MediaFormat, i32> {
        Ok(self.format_ref(format)?.clone())
    }

    pub fn format_set_string(&mut self, format: u64, key: &str, value: &str) -> i32 {
        match self.format_mut(format) {
            Ok(f) => {
                f.set_string(key, value);
                AMEDIA_OK
            }
            Err(e) => e,
        }
    }

    pub fn format_set_i32(&mut self, format: u64, key: &str, value: i32) -> i32 {
        match self.format_mut(format) {
            Ok(f) => {
                f.set_i32(key, value);
                AMEDIA_OK
            }
            Err(e) => e,
        }
    }

    pub fn format_set_i64(&mut self, format: u64, key: &str, value: i64) -> i32 {
        match self.format_mut(format) {
            Ok(f) => {
                f.set_i64(key, value);
                AMEDIA_OK
            }
            Err(e) => e,
        }
    }

    pub fn format_set_f32(&mut self, format: u64, key: &str, value: f32) -> i32 {
        match self.format_mut(format) {
            Ok(f) => {
                f.set_f32(key, value);
                AMEDIA_OK
            }
            Err(e) => e,
        }
    }

    pub fn format_set_buffer(&mut self, format: u64, key: &str, value: &[u8]) -> i32 {
        match self.format_mut(format) {
            Ok(f) => {
                f.set_buffer(key, value);
                AMEDIA_OK
            }
            Err(e) => e,
        }
    }

    pub fn format_remove_key(&mut self, format: u64, key: &str) -> i32 {
        match self.format_mut(format) {
            Ok(f) => {
                f.remove(key);
                AMEDIA_OK
            }
            Err(e) => e,
        }
    }

    pub fn format_get_string(&self, format: u64, key: &str) -> Result<Option<String>, i32> {
        Ok(self.format_ref(format)?.get_string(key).map(String::from))
    }

    pub fn format_get_i32(&self, format: u64, key: &str) -> Result<Option<i32>, i32> {
        Ok(self.format_ref(format)?.get_i32(key))
    }

    pub fn format_get_i64(&self, format: u64, key: &str) -> Result<Option<i64>, i32> {
        Ok(self.format_ref(format)?.get_i64(key))
    }

    pub fn format_get_f32(&self, format: u64, key: &str) -> Result<Option<f32>, i32> {
        Ok(self.format_ref(format)?.get_f32(key))
    }

    pub fn format_get_buffer(&self, format: u64, key: &str) -> Result<Option<&[u8]>, i32> {
        Ok(self.format_ref(format)?.get_buffer(key))
    }

    // -----------------------------------------------------------------------
    // AMediaCodec
    // -----------------------------------------------------------------------

    /// `AMediaCodec_createCodecByName`. Unknown codec names return
    /// `AMEDIA_ERROR_INVALID_PARAMETER` (the thunk layer maps that to NULL).
    pub fn create_codec(&mut self, name: &str) -> Result<u64, i32> {
        let (kind, mime) = parse_codec_name(name).ok_or(AMEDIA_ERROR_INVALID_PARAMETER)?;
        Ok(self.alloc(MediaObject::Codec(MediaCodecState::new(
            name, kind, mime,
        ))))
    }

    /// `AMediaCodec_createDecoderByType`.
    pub fn create_decoder_by_type(&mut self, mime: &str) -> Result<u64, i32> {
        let name = codec_name_for_mime(mime, CodecKind::Decoder)
            .ok_or(AMEDIA_ERROR_INVALID_PARAMETER)?;
        self.create_codec(name)
    }

    /// `AMediaCodec_createEncoderByType`.
    pub fn create_encoder_by_type(&mut self, mime: &str) -> Result<u64, i32> {
        let name = codec_name_for_mime(mime, CodecKind::Encoder)
            .ok_or(AMEDIA_ERROR_INVALID_PARAMETER)?;
        self.create_codec(name)
    }

    pub fn delete_codec(&mut self, codec: u64) -> i32 {
        self.remove_object(codec, |o| matches!(o, MediaObject::Codec(_)))
    }

    pub fn codec_state(&self, codec: u64) -> Result<CodecState, i32> {
        Ok(self.codec_ref(codec)?.state())
    }

    pub fn codec_name(&self, codec: u64) -> Result<&str, i32> {
        Ok(self.codec_ref(codec)?.name())
    }

    pub fn codec_kind(&self, codec: u64) -> Result<CodecKind, i32> {
        Ok(self.codec_ref(codec)?.kind())
    }

    pub fn codec_mime(&self, codec: u64) -> Result<&str, i32> {
        Ok(self.codec_ref(codec)?.mime())
    }

    pub fn codec_input_format(&self, codec: u64) -> Result<&MediaFormat, i32> {
        Ok(self.codec_ref(codec)?.input_format())
    }

    pub fn codec_output_format(&self, codec: u64) -> Result<&MediaFormat, i32> {
        Ok(self.codec_ref(codec)?.output_format())
    }

    pub fn codec_stats(&self, codec: u64) -> Result<CodecStats, i32> {
        Ok(self.codec_ref(codec)?.stats())
    }

    pub fn codec_crypto(&self, codec: u64) -> Result<Option<u64>, i32> {
        Ok(self.codec_ref(codec)?.crypto())
    }

    pub fn codec_configure_flags(&self, codec: u64) -> Result<u32, i32> {
        Ok(self.codec_ref(codec)?.configure_flags())
    }

    pub fn codec_buffer_stats(&self, codec: u64) -> Result<BufferPoolStats, i32> {
        Ok(self.codec_ref(codec)?.buffer_stats())
    }

    pub fn codec_async_callback(&self, codec: u64) -> Result<Option<AsyncCallback>, i32> {
        Ok(self.codec_ref(codec)?.async_callback())
    }

    /// `AMediaCodec_configure`. `flags` is `0` for decoders and
    /// `AMEDIACODEC_CONFIGURE_FLAG_ENCODE` for encoders; `crypto` and
    /// `descrambler` handles are accepted as `Option<u64>`.
    pub fn configure_codec(
        &mut self,
        codec: u64,
        format: u64,
        crypto: Option<u64>,
        flags: u32,
    ) -> i32 {
        let fmt = match self.format_ref(format) {
            Ok(f) => f.clone(),
            Err(e) => return e,
        };
        if let Some(crypto_handle) = crypto {
            if let Err(e) = self.crypto_ref(crypto_handle) {
                return e;
            }
        }
        let state = match self.codec_mut(codec) {
            Ok(c) => c,
            Err(e) => return e,
        };
        match state.configure(&fmt, crypto, flags) {
            Ok(()) => AMEDIA_OK,
            Err(e) => e,
        }
    }

    pub fn start_codec(&mut self, codec: u64) -> i32 {
        let state = match self.codec_mut(codec) {
            Ok(c) => c,
            Err(e) => return e,
        };
        match state.start() {
            Ok(()) => AMEDIA_OK,
            Err(e) => e,
        }
    }

    pub fn stop_codec(&mut self, codec: u64) -> i32 {
        match self.codec_mut(codec) {
            Ok(state) => state.stop(),
            Err(e) => e,
        }
    }

    pub fn flush_codec(&mut self, codec: u64) -> i32 {
        let state = match self.codec_mut(codec) {
            Ok(c) => c,
            Err(e) => return e,
        };
        match state.flush() {
            Ok(()) => AMEDIA_OK,
            Err(e) => e,
        }
    }

    /// `AMediaCodec_dequeueInputBuffer`. `Ok(None)` maps to
    /// `AMEDIACODEC_INFO_TRY_AGAIN_LATER` (no timeout blocking is emulated).
    pub fn dequeue_input_buffer(&mut self, codec: u64, timeout_us: i64) -> Result<Option<usize>, i32> {
        self.codec_mut(codec)?.dequeue_input(timeout_us)
    }

    /// `AMediaCodec_getInputBuffer`: returns the writable capacity of a
    /// dequeued input buffer, or the full slot for buffer 0..n.
    pub fn input_buffer_capacity(&self, codec: u64, index: i32) -> Result<usize, i32> {
        let state = self.codec_ref(codec)?;
        if state.state() == CodecState::Created {
            return Err(AMEDIA_ERROR_INVALID_OPERATION);
        }
        let idx = check_index(index, state.input_buffers.len())?;
        Ok(state.input_buffers[idx].capacity)
    }

    /// Read view of an input slot (the HLE layer copies guest bytes from here
    /// or writes them with [`Self::write_input_buffer`]).
    pub fn input_buffer_data(&self, codec: u64, index: i32) -> Result<&[u8], i32> {
        let state = self.codec_ref(codec)?;
        let idx = check_index(index, state.input_buffers.len())?;
        Ok(&state.input_buffers[idx].data)
    }

    /// Copy host bytes into a dequeued input buffer slot.
    pub fn write_input_buffer(
        &mut self,
        codec: u64,
        index: i32,
        offset: usize,
        data: &[u8],
    ) -> i32 {
        let state = match self.codec_mut(codec) {
            Ok(c) => c,
            Err(e) => return e,
        };
        let idx = match check_index(index, state.input_buffers.len()) {
            Ok(idx) => idx,
            Err(e) => return e,
        };
        let slot = &mut state.input_buffers[idx];
        if slot.state != SlotState::Dequeued {
            return AMEDIA_ERROR_INVALID_OPERATION;
        }
        let end = match offset.checked_add(data.len()) {
            Some(end) if end <= slot.capacity => end,
            _ => return AMEDIA_ERROR_INVALID_PARAMETER,
        };
        slot.data[offset..end].copy_from_slice(data);
        AMEDIA_OK
    }

    /// `AMediaCodec_queueInputBuffer`. Consumes the buffer synchronously and
    /// queues the corresponding output buffer (unless the input was a
    /// `CODEC_CONFIG` buffer).
    pub fn queue_input_buffer(
        &mut self,
        codec: u64,
        index: i32,
        offset: u32,
        size: u32,
        pts_us: i64,
        flags: u32,
    ) -> i32 {
        match self.codec_mut(codec) {
            Ok(state) => state.queue_input(index, offset, size, pts_us, flags),
            Err(e) => e,
        }
    }

    /// `AMediaCodec_dequeueOutputBuffer`.
    pub fn dequeue_output_buffer(&mut self, codec: u64, timeout_us: i64) -> Result<OutputDequeue, i32> {
        self.codec_mut(codec)?.dequeue_output(timeout_us)
    }

    /// `AMediaCodec_getOutputBuffer` info (`AMediaCodecBufferInfo`).
    pub fn output_buffer_info(&self, codec: u64, index: i32) -> Result<BufferInfo, i32> {
        let state = self.codec_ref(codec)?;
        let idx = check_index(index, state.output_buffers.len())?;
        Ok(state.output_buffers[idx].info)
    }

    /// `AMediaCodec_getOutputBuffer` payload for a dequeued output buffer.
    pub fn output_buffer_data(&self, codec: u64, index: i32) -> Result<&[u8], i32> {
        let state = self.codec_ref(codec)?;
        let idx = check_index(index, state.output_buffers.len())?;
        Ok(state.output_buffers[idx].data.as_slice())
    }

    /// `AMediaCodec_releaseOutputBuffer`. `render = false` drops the frame
    /// (counting it in `frames_dropped`); `render = true` counts it as
    /// rendered and emits `FrameRendered` in async mode.
    pub fn release_output_buffer(&mut self, codec: u64, index: i32, render: bool) -> i32 {
        match self.codec_mut(codec) {
            Ok(state) => state.release_output(index, render),
            Err(e) => e,
        }
    }

    /// `AMediaCodec_setAsyncNotifyCallback`. Pass `callback_va = 0` to clear.
    pub fn set_async_notify_callback(
        &mut self,
        codec: u64,
        callback_va: u64,
        userdata: u64,
    ) -> i32 {
        match self.codec_mut(codec) {
            Ok(state) => {
                state.install_async(callback_va, userdata);
                AMEDIA_OK
            }
            Err(e) => e,
        }
    }

    /// Drain queued async callback events for a codec (in emission order).
    pub fn drain_codec_events(&mut self, codec: u64) -> Result<Vec<CodecEvent>, i32> {
        Ok(self.codec_mut(codec)?.drain_events())
    }

    /// Test / host hook: mark the output format as changed (emits
    /// `OutputFormatChanged` on next dequeue or async event).
    pub fn signal_format_changed(&mut self, codec: u64) -> i32 {
        match self.codec_mut(codec) {
            Ok(state) => {
                state.set_format_changed();
                AMEDIA_OK
            }
            Err(e) => e,
        }
    }

    /// Test / host hook: mark output buffers as changed (legacy signal).
    pub fn signal_buffers_changed(&mut self, codec: u64) -> i32 {
        match self.codec_mut(codec) {
            Ok(state) => {
                state.set_buffers_changed();
                AMEDIA_OK
            }
            Err(e) => e,
        }
    }

    // -----------------------------------------------------------------------
    // AMediaCrypto
    // -----------------------------------------------------------------------

    pub fn create_crypto(&mut self, uuid: [u8; 16], init_data: &[u8]) -> Result<u64, i32> {
        if uuid == [0u8; 16] {
            return Err(AMEDIA_ERROR_INVALID_PARAMETER);
        }
        Ok(self.alloc(MediaObject::Crypto(MediaCryptoState {
            uuid,
            init_data_len: init_data.len(),
            session_id: None,
        })))
    }

    pub fn delete_crypto(&mut self, crypto: u64) -> i32 {
        self.remove_object(crypto, |o| matches!(o, MediaObject::Crypto(_)))
    }

    pub fn crypto_is_encrypted(&self, crypto: u64) -> Result<bool, i32> {
        Ok(self.crypto_ref(crypto)?.is_encrypted())
    }

    pub fn crypto_requires_secure_video_decoder(&self, crypto: u64) -> Result<bool, i32> {
        Ok(self.crypto_ref(crypto)?.requires_secure_video_decoder())
    }

    pub fn crypto_set_media_drm_session(&mut self, crypto: u64, session_id: &[u8]) -> i32 {
        match self.crypto_mut(crypto) {
            Ok(c) => {
                c.session_id = Some(session_id.to_vec());
                AMEDIA_OK
            }
            Err(e) => e,
        }
    }

    pub fn crypto_session_id(&self, crypto: u64) -> Result<Option<Vec<u8>>, i32> {
        Ok(self.crypto_ref(crypto)?.session_id().map(|s| s.to_vec()))
    }

    pub fn crypto_uuid(&self, crypto: u64) -> Result<[u8; 16], i32> {
        Ok(self.crypto_ref(crypto)?.uuid())
    }

    pub fn crypto_init_data_len(&self, crypto: u64) -> Result<usize, i32> {
        Ok(self.crypto_ref(crypto)?.init_data_len())
    }

    // -----------------------------------------------------------------------
    // AMediaExtractor
    // -----------------------------------------------------------------------

    pub fn create_extractor(&mut self) -> u64 {
        self.alloc(MediaObject::Extractor(MediaExtractorState::new()))
    }

    pub fn delete_extractor(&mut self, extractor: u64) -> i32 {
        self.remove_object(extractor, |o| matches!(o, MediaObject::Extractor(_)))
    }

    /// In-memory data source: records the source length (the bytes are not
    /// parsed; samples are fed through [`Self::extractor_push_sample`]).
    pub fn extractor_set_data_source_buffer(&mut self, extractor: u64, len: usize) -> i32 {
        match self.extractor_mut(extractor) {
            Ok(ex) => {
                ex.source = Some(DataSource::Buffer { len });
                AMEDIA_OK
            }
            Err(e) => e,
        }
    }

    /// Path data source: records the path; content is not read until demuxing
    /// is implemented.
    pub fn extractor_set_data_source_path(&mut self, extractor: u64, path: &str) -> i32 {
        if path.is_empty() {
            return AMEDIA_ERROR_INVALID_PARAMETER;
        }
        match self.extractor_mut(extractor) {
            Ok(ex) => {
                ex.source = Some(DataSource::Path(path.to_string()));
                AMEDIA_OK
            }
            Err(e) => e,
        }
    }

    pub fn extractor_source(&self, extractor: u64) -> Result<Option<DataSource>, i32> {
        Ok(self.extractor_ref(extractor)?.source().cloned())
    }

    /// Feed API: append a track described by a copy of the format object.
    pub fn extractor_add_track(&mut self, extractor: u64, format: u64) -> Result<usize, i32> {
        let fmt = self.format_ref(format)?.clone();
        let ex = self.extractor_mut(extractor)?;
        if ex.source.is_none() {
            return Err(AMEDIA_ERROR_INVALID_OPERATION);
        }
        ex.tracks.push(ExtractorTrackState {
            format: fmt,
            samples: Vec::new(),
            cursor: 0,
            selected: false,
        });
        Ok(ex.tracks.len() - 1)
    }

    /// Feed API: append a sample to a track.
    pub fn extractor_push_sample(
        &mut self,
        extractor: u64,
        track: usize,
        sample: ExtractorSample,
    ) -> i32 {
        let ex = match self.extractor_mut(extractor) {
            Ok(ex) => ex,
            Err(e) => return e,
        };
        if ex.source.is_none() {
            return AMEDIA_ERROR_INVALID_OPERATION;
        }
        match ex.tracks.get_mut(track) {
            Some(t) => {
                t.samples.push(sample);
                AMEDIA_OK
            }
            None => AMEDIA_ERROR_INVALID_PARAMETER,
        }
    }

    pub fn extractor_track_count(&self, extractor: u64) -> Result<usize, i32> {
        Ok(self.extractor_ref(extractor)?.track_count())
    }

    pub fn extractor_get_track_format(&self, extractor: u64, track: usize) -> Result<MediaFormat, i32> {
        let ex = self.extractor_ref(extractor)?;
        ex.tracks
            .get(track)
            .map(|t| t.format.clone())
            .ok_or(AMEDIA_ERROR_INVALID_PARAMETER)
    }

    pub fn extractor_select_track(&mut self, extractor: u64, track: usize, time_us: i64) -> i32 {
        if time_us < 0 {
            return AMEDIA_ERROR_INVALID_PARAMETER;
        }
        let ex = match self.extractor_mut(extractor) {
            Ok(ex) => ex,
            Err(e) => return e,
        };
        let Some(t) = ex.tracks.get_mut(track) else {
            return AMEDIA_ERROR_INVALID_PARAMETER;
        };
        t.selected = true;
        t.cursor = t
            .samples
            .iter()
            .position(|s| s.pts_us >= time_us)
            .unwrap_or(t.samples.len());
        ex.active_track = Some(track);
        AMEDIA_OK
    }

    pub fn extractor_unselect_track(&mut self, extractor: u64, track: usize) -> i32 {
        let ex = match self.extractor_mut(extractor) {
            Ok(ex) => ex,
            Err(e) => return e,
        };
        let Some(t) = ex.tracks.get_mut(track) else {
            return AMEDIA_ERROR_INVALID_PARAMETER;
        };
        t.selected = false;
        if ex.active_track == Some(track) {
            ex.active_track = None;
        }
        AMEDIA_OK
    }

    /// `AMediaExtractor_readSampleData`: current sample of the active track.
    pub fn extractor_read_sample_data(&self, extractor: u64) -> Result<Option<&ExtractorSample>, i32> {
        let ex = self.extractor_ref(extractor)?;
        let Some(track) = ex.active_track else {
            return Ok(None);
        };
        let t = &ex.tracks[track];
        if !t.selected || t.cursor >= t.samples.len() {
            return Ok(None);
        }
        Ok(Some(&t.samples[t.cursor]))
    }

    /// `AMediaExtractor_advance`: move to the next sample of the active
    /// track; returns `false` once the track is exhausted.
    pub fn extractor_advance(&mut self, extractor: u64) -> Result<bool, i32> {
        let ex = self.extractor_mut(extractor)?;
        let Some(track) = ex.active_track else {
            return Ok(false);
        };
        let t = &mut ex.tracks[track];
        if t.cursor + 1 < t.samples.len() {
            t.cursor += 1;
            Ok(true)
        } else {
            t.cursor = t.samples.len();
            Ok(false)
        }
    }

    /// `AMediaExtractor_seekTo`: reposition the active track to the first
    /// sample with `pts_us >= time_us`.
    pub fn extractor_seek_to(&mut self, extractor: u64, time_us: i64) -> i32 {
        if time_us < 0 {
            return AMEDIA_ERROR_INVALID_PARAMETER;
        }
        let ex = match self.extractor_mut(extractor) {
            Ok(ex) => ex,
            Err(e) => return e,
        };
        let Some(track) = ex.active_track else {
            return AMEDIA_ERROR_INVALID_OPERATION;
        };
        let t = &mut ex.tracks[track];
        t.cursor = t
            .samples
            .iter()
            .position(|s| s.pts_us >= time_us)
            .unwrap_or(t.samples.len());
        AMEDIA_OK
    }

    pub fn extractor_sample_time(&self, extractor: u64) -> Result<i64, i32> {
        Ok(self
            .extractor_read_sample_data(extractor)?
            .map(|s| s.pts_us)
            .unwrap_or(-1))
    }

    pub fn extractor_sample_size(&self, extractor: u64) -> Result<usize, i32> {
        Ok(self
            .extractor_read_sample_data(extractor)?
            .map(|s| s.data.len())
            .unwrap_or(0))
    }

    pub fn extractor_sample_flags(&self, extractor: u64) -> Result<u32, i32> {
        Ok(self
            .extractor_read_sample_data(extractor)?
            .map(|s| s.flags)
            .unwrap_or(0))
    }

    pub fn extractor_sample_track_index(&self, extractor: u64) -> Result<i32, i32> {
        let ex = self.extractor_ref(extractor)?;
        Ok(match ex.active_track {
            Some(t) if ex.tracks[t].selected && ex.tracks[t].cursor < ex.tracks[t].samples.len() => {
                t as i32
            }
            _ => -1,
        })
    }

    // -----------------------------------------------------------------------
    // AMediaMuxer
    // -----------------------------------------------------------------------

    /// `AMediaMuxer_new`.
    pub fn create_muxer(&mut self, path: &str, container: &str) -> Result<u64, i32> {
        if path.is_empty()
            || !matches!(container, "mp4" | "webm" | "3gp" | "heif" | "ogg" | "mpeg2ts")
        {
            return Err(AMEDIA_ERROR_INVALID_PARAMETER);
        }
        Ok(self.alloc(MediaObject::Muxer(MediaMuxerState {
            path: path.to_string(),
            container: container.to_string(),
            tracks: Vec::new(),
            state: MuxerState::Created,
            orientation_hint: 0,
            location: None,
        })))
    }

    pub fn delete_muxer(&mut self, muxer: u64) -> i32 {
        self.remove_object(muxer, |o| matches!(o, MediaObject::Muxer(_)))
    }

    /// `AMediaMuxer_addTrack`: returns the new track index.
    pub fn muxer_add_track(&mut self, muxer: u64, format: u64) -> Result<usize, i32> {
        let fmt = self.format_ref(format)?.clone();
        if fmt.mime().is_none() {
            return Err(AMEDIA_ERROR_INVALID_PARAMETER);
        }
        let m = self.muxer_mut(muxer)?;
        if m.state != MuxerState::Created {
            return Err(AMEDIA_ERROR_INVALID_OPERATION);
        }
        m.tracks.push(MuxerTrackState {
            format: fmt,
            samples_written: 0,
            bytes_written: 0,
        });
        Ok(m.tracks.len() - 1)
    }

    pub fn muxer_start(&mut self, muxer: u64) -> i32 {
        let m = match self.muxer_mut(muxer) {
            Ok(m) => m,
            Err(e) => return e,
        };
        if m.state != MuxerState::Created || m.tracks.is_empty() {
            return AMEDIA_ERROR_INVALID_OPERATION;
        }
        m.state = MuxerState::Started;
        AMEDIA_OK
    }

    pub fn muxer_write_sample_data(
        &mut self,
        muxer: u64,
        track: i32,
        data: &[u8],
        pts_us: i64,
        _flags: u32,
    ) -> i32 {
        let m = match self.muxer_mut(muxer) {
            Ok(m) => m,
            Err(e) => return e,
        };
        if m.state != MuxerState::Started {
            return AMEDIA_ERROR_INVALID_OPERATION;
        }
        let idx = match check_index(track, m.tracks.len()) {
            Ok(idx) => idx,
            Err(e) => return e,
        };
        let _ = pts_us;
        let t = &mut m.tracks[idx];
        t.samples_written += 1;
        t.bytes_written += data.len() as u64;
        AMEDIA_OK
    }

    pub fn muxer_stop(&mut self, muxer: u64) -> i32 {
        let m = match self.muxer_mut(muxer) {
            Ok(m) => m,
            Err(e) => return e,
        };
        if m.state != MuxerState::Started {
            return AMEDIA_ERROR_INVALID_OPERATION;
        }
        m.state = MuxerState::Stopped;
        AMEDIA_OK
    }

    pub fn muxer_set_orientation_hint(&mut self, muxer: u64, degrees: u32) -> i32 {
        if !matches!(degrees, 0 | 90 | 180 | 270) {
            return AMEDIA_ERROR_INVALID_PARAMETER;
        }
        match self.muxer_mut(muxer) {
            Ok(m) => {
                m.orientation_hint = degrees;
                AMEDIA_OK
            }
            Err(e) => e,
        }
    }

    pub fn muxer_set_location(&mut self, muxer: u64, latitude: f32, longitude: f32) -> i32 {
        if !(-90.0..=90.0).contains(&latitude) || !(-180.0..=180.0).contains(&longitude) {
            return AMEDIA_ERROR_INVALID_PARAMETER;
        }
        match self.muxer_mut(muxer) {
            Ok(m) => {
                m.location = Some((latitude, longitude));
                AMEDIA_OK
            }
            Err(e) => e,
        }
    }

    pub fn muxer_info(&self, muxer: u64) -> Result<&MediaMuxerState, i32> {
        self.muxer_ref(muxer)
    }

    pub fn muxer_stats(&self, muxer: u64) -> Result<MuxerStats, i32> {
        Ok(self.muxer_ref(muxer)?.stats())
    }
}
