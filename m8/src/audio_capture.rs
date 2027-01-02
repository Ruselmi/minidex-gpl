// SPDX-License-Identifier: GPL-3.0-or-later
//! Real-time host audio input capture.
//!
//! Portable core: PCM sample-format / channel / rate conversion, packet pacing
//! for the capture clock, permission and error-state handling, and clean
//! shutdown. Two backends plug into the core:
//!
//! - [`wasapi::WasapiCapture`] (Windows only): default capture endpoint via
//!   WASAPI shared-mode `IAudioCaptureClient`, opened in the device mix format.
//! - [`NullCaptureBackend`]: portable silent source used when no native capture
//!   device is available (headless hosts, tests, Linux).
//!
//! [`AaudioCaptureRouter`] wires guest AAudio input streams (direction
//! `AAUDIO_DIRECTION_INPUT`) to the host [`AudioRecordHost`] backend: opened
//! capture streams are converted to interleaved PCM16 and injected into an
//! `AudioRecord` ring, and `AAudioStream_read` pulls frames back out.

use crate::camera_audio::{
    AudioRecordConfig, AudioRecordHost, ERROR, ERROR_BAD_VALUE, ERROR_DEAD_OBJECT,
    ERROR_INVALID_OPERATION, ERROR_PERMISSION_DENIED, MAX_CHANNEL_COUNT, MAX_SAMPLE_RATE,
    MIN_SAMPLE_RATE, SUCCESS,
};
use std::collections::{BTreeMap, VecDeque};
use std::fmt;

/// Default capture sample rate (Hz) when none is requested.
pub const DEFAULT_CAPTURE_SAMPLE_RATE: u32 = 48_000;
/// Default capture channel count when none is requested.
pub const DEFAULT_CAPTURE_CHANNELS: u16 = 2;
/// Default capture ring size in frames.
pub const DEFAULT_CAPTURE_BUFFER_FRAMES: usize = 1024;
/// Upper bound on buffered capture packets the pacer will catch up.
pub const MAX_PACKET_BACKLOG: u64 = 4;
/// WASAPI shared-mode buffer duration in 100 ns units (100 ms).
pub const WASAPI_BUFFER_DURATION_100NS: i64 = 1_000_000;

/// `AAudio` result codes (subset used by the input-stream router).
pub const AAUDIO_OK: i32 = 0;
/// `AAUDIO_ERROR_INVALID_HANDLE` (matches the runtime's existing `-899` mapping).
pub const AAUDIO_ERROR_INVALID_HANDLE: i32 = -899;
/// `AAUDIO_ERROR_ILLEGAL_ARGUMENT`
pub const AAUDIO_ERROR_ILLEGAL_ARGUMENT: i32 = -898;
/// `AAUDIO_ERROR_INVALID_STATE`
pub const AAUDIO_ERROR_INVALID_STATE: i32 = -895;
/// `AAUDIO_ERROR_UNAVAILABLE`
pub const AAUDIO_ERROR_UNAVAILABLE: i32 = -889;
/// `AAUDIO_ERROR_INVALID_FORMAT`
pub const AAUDIO_ERROR_INVALID_FORMAT: i32 = -883;
/// `AAUDIO_ERROR_INVALID_RATE`
pub const AAUDIO_ERROR_INVALID_RATE: i32 = -880;

/// `AAudioStreamBuilder_setDirection` constants.
pub const AAUDIO_DIRECTION_OUTPUT: i32 = 0;
/// Capture direction.
pub const AAUDIO_DIRECTION_INPUT: i32 = 1;
/// `AAUDIO_FORMAT_PCM_I16`
pub const AAUDIO_FORMAT_PCM_I16: i32 = 1;
/// `AAUDIO_FORMAT_PCM_FLOAT`
pub const AAUDIO_FORMAT_PCM_FLOAT: i32 = 2;

const WAVE_FORMAT_PCM: u16 = 1;
const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
const WAVE_FORMAT_EXTENSIBLE: u16 = 0xFFFE;

// ---------------------------------------------------------------------------
// Sample formats and errors
// ---------------------------------------------------------------------------

/// Native interleaved PCM sample encoding produced by a capture backend.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PcmFormat {
    /// Signed 16-bit little-endian PCM.
    I16,
    /// Signed 32-bit little-endian PCM.
    I32,
    /// 32-bit little-endian IEEE float in `-1.0..=1.0`.
    F32,
}

impl PcmFormat {
    pub fn bytes_per_sample(self) -> usize {
        match self {
            PcmFormat::I16 => 2,
            PcmFormat::I32 | PcmFormat::F32 => 4,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            PcmFormat::I16 => "i16",
            PcmFormat::I32 => "i32",
            PcmFormat::F32 => "f32",
        }
    }

    /// Map an AAudio format constant to a capture sample format.
    pub fn from_aaudio_format(format: i32) -> Option<Self> {
        match format {
            AAUDIO_FORMAT_PCM_I16 => Some(PcmFormat::I16),
            AAUDIO_FORMAT_PCM_FLOAT => Some(PcmFormat::F32),
            _ => None,
        }
    }

    /// AAudio format constant for this sample format.
    pub fn aaudio_format(self) -> i32 {
        match self {
            PcmFormat::I16 => AAUDIO_FORMAT_PCM_I16,
            PcmFormat::F32 => AAUDIO_FORMAT_PCM_FLOAT,
            // AudioRecord only encodes PCM16; I32 is decoded to PCM16.
            PcmFormat::I32 => AAUDIO_FORMAT_PCM_I16,
        }
    }
}

/// Capture failure states, mapped onto both `AudioRecord` and `AAudio` codes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureError {
    /// `RECORD_AUDIO` permission was not granted.
    PermissionDenied,
    /// Invalid capture configuration (rate, channels, buffer size, format).
    BadValue,
    /// Operation is not valid in the current stream state.
    InvalidOperation,
    /// State machine transition rejected.
    InvalidState,
    /// No capture device / endpoint could be opened.
    DeviceUnavailable,
    /// Backend or sample format is not supported on this platform.
    Unsupported,
    /// The capture handle was already released.
    DeadObject,
}

impl CaptureError {
    /// `AudioRecord` error code (`SUCCESS` is never an error).
    pub fn audiorecord_code(self) -> i32 {
        match self {
            CaptureError::PermissionDenied => ERROR_PERMISSION_DENIED,
            CaptureError::BadValue => ERROR_BAD_VALUE,
            CaptureError::InvalidOperation | CaptureError::InvalidState => ERROR_INVALID_OPERATION,
            CaptureError::DeviceUnavailable | CaptureError::Unsupported => ERROR,
            CaptureError::DeadObject => ERROR_DEAD_OBJECT,
        }
    }

    /// `AAudio` result code.
    pub fn aaudio_code(self) -> i32 {
        match self {
            CaptureError::PermissionDenied | CaptureError::DeviceUnavailable => {
                AAUDIO_ERROR_UNAVAILABLE
            }
            CaptureError::BadValue => AAUDIO_ERROR_ILLEGAL_ARGUMENT,
            CaptureError::InvalidOperation | CaptureError::InvalidState => {
                AAUDIO_ERROR_INVALID_STATE
            }
            CaptureError::Unsupported => AAUDIO_ERROR_INVALID_FORMAT,
            CaptureError::DeadObject => AAUDIO_ERROR_INVALID_HANDLE,
        }
    }

    /// Reverse-map an `AudioRecord` error code.
    pub fn from_audiorecord(code: i32) -> Self {
        match code {
            ERROR_PERMISSION_DENIED => CaptureError::PermissionDenied,
            ERROR_BAD_VALUE => CaptureError::BadValue,
            ERROR_INVALID_OPERATION => CaptureError::InvalidOperation,
            ERROR_DEAD_OBJECT => CaptureError::DeadObject,
            _ => CaptureError::DeviceUnavailable,
        }
    }
}

impl fmt::Display for CaptureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CaptureError::PermissionDenied => write!(f, "RECORD_AUDIO permission denied"),
            CaptureError::BadValue => write!(f, "invalid capture configuration"),
            CaptureError::InvalidOperation => write!(f, "invalid capture operation"),
            CaptureError::InvalidState => write!(f, "invalid capture state"),
            CaptureError::DeviceUnavailable => write!(f, "capture device unavailable"),
            CaptureError::Unsupported => write!(f, "capture backend unsupported"),
            CaptureError::DeadObject => write!(f, "capture stream released"),
        }
    }
}

impl std::error::Error for CaptureError {}

// ---------------------------------------------------------------------------
// Capture configuration
// ---------------------------------------------------------------------------

/// Host capture configuration. The capture ring always stores interleaved
/// PCM16; `format` describes the native sample format delivered by the
/// backend before conversion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CaptureConfig {
    pub sample_rate: u32,
    pub channels: u16,
    pub format: PcmFormat,
    /// Ring capacity and packet size in frames.
    pub buffer_frames: usize,
}

impl Default for CaptureConfig {
    fn default() -> Self {
        Self::new(DEFAULT_CAPTURE_SAMPLE_RATE, DEFAULT_CAPTURE_CHANNELS)
    }
}

impl CaptureConfig {
    pub fn new(sample_rate: u32, channels: u16) -> Self {
        Self {
            sample_rate,
            channels,
            format: PcmFormat::I16,
            buffer_frames: DEFAULT_CAPTURE_BUFFER_FRAMES,
        }
    }

    pub fn with_format(mut self, format: PcmFormat) -> Self {
        self.format = format;
        self
    }

    pub fn with_buffer_frames(mut self, frames: usize) -> Self {
        self.buffer_frames = frames;
        self
    }

    /// Validate rate, channels, format and buffer size.
    pub fn validate(&self) -> Result<(), CaptureError> {
        if self.sample_rate < MIN_SAMPLE_RATE || self.sample_rate > MAX_SAMPLE_RATE {
            return Err(CaptureError::BadValue);
        }
        if self.channels == 0 || self.channels > MAX_CHANNEL_COUNT {
            return Err(CaptureError::BadValue);
        }
        if self.buffer_frames == 0 || self.buffer_frames > 1_048_576 {
            return Err(CaptureError::BadValue);
        }
        Ok(())
    }

    /// Interleaved frame size in bytes for `format`.
    pub fn bytes_per_frame(&self, format: PcmFormat) -> usize {
        format.bytes_per_sample() * self.channels.max(1) as usize
    }

    /// Equivalent PCM16 `AudioRecord` configuration used by the host backend.
    pub fn to_record_config(&self) -> AudioRecordConfig {
        AudioRecordConfig::new(self.sample_rate, self.channels)
    }

    /// Minimum `AudioRecord` ring size that holds one capture packet.
    pub fn record_buffer_bytes(&self) -> usize {
        self.buffer_frames
            .saturating_mul(self.channels.max(1) as usize)
            .saturating_mul(2)
    }
}

// ---------------------------------------------------------------------------
// PCM conversion
// ---------------------------------------------------------------------------

/// Quantize a normalized float sample to PCM16 (non-finite values become 0).
pub fn encode_pcm16(sample: f32) -> i16 {
    if !sample.is_finite() {
        return 0;
    }
    (sample.clamp(-1.0, 1.0) * 32_768.0)
        .round()
        .clamp(-32_768.0, 32_767.0) as i16
}

fn decode_sample(format: PcmFormat, bytes: &[u8]) -> f32 {
    match format {
        PcmFormat::I16 => {
            if bytes.len() < 2 {
                return 0.0;
            }
            i16::from_le_bytes([bytes[0], bytes[1]]) as f32 / 32_768.0
        }
        PcmFormat::I32 => {
            if bytes.len() < 4 {
                return 0.0;
            }
            i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as f32
                / 2_147_483_648.0
        }
        PcmFormat::F32 => {
            if bytes.len() < 4 {
                return 0.0;
            }
            let value = f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
            if value.is_finite() {
                value.clamp(-1.0, 1.0)
            } else {
                0.0
            }
        }
    }
}

fn map_channels(src: &[f32], dst: &mut [f32]) {
    let s = src.len();
    let d = dst.len();
    if s == d {
        dst.copy_from_slice(src);
    } else if d == 1 {
        let sum: f32 = src.iter().copied().sum();
        dst[0] = if s == 0 { 0.0 } else { sum / s as f32 };
    } else if s == 1 {
        for slot in dst.iter_mut() {
            *slot = src[0];
        }
    } else {
        for (i, slot) in dst.iter_mut().enumerate() {
            *slot = if i < s { src[i] } else { 0.0 };
        }
    }
}

/// Streaming converter from a backend's native interleaved layout (sample
/// format, channel count, sample rate) to interleaved PCM16 at the capture
/// stream's target layout. Linear interpolation handles sample-rate changes
/// while preserving phase continuity across consecutive buffers.
#[derive(Clone, Debug)]
pub struct PcmConverter {
    source_format: PcmFormat,
    source_channels: u16,
    source_rate: u32,
    target_channels: u16,
    target_rate: u32,
    step: f64,
    prev_frame: Vec<f32>,
    has_prev: bool,
    next_out_frame: f64,
    frames_seen: u64,
    emitted_frames: u64,
}

impl PcmConverter {
    pub fn new(
        source_format: PcmFormat,
        source_channels: u16,
        source_rate: u32,
        target_channels: u16,
        target_rate: u32,
    ) -> Result<Self, CaptureError> {
        if source_channels == 0
            || target_channels == 0
            || source_rate == 0
            || target_rate == 0
        {
            return Err(CaptureError::BadValue);
        }
        Ok(Self {
            source_format,
            source_channels,
            source_rate,
            target_channels,
            target_rate,
            step: source_rate as f64 / target_rate as f64,
            prev_frame: vec![0.0; target_channels as usize],
            has_prev: false,
            next_out_frame: 0.0,
            frames_seen: 0,
            emitted_frames: 0,
        })
    }

    pub fn source_format(&self) -> PcmFormat {
        self.source_format
    }

    pub fn source_channels(&self) -> u16 {
        self.source_channels
    }

    pub fn source_rate(&self) -> u32 {
        self.source_rate
    }

    pub fn emitted_frames(&self) -> u64 {
        self.emitted_frames
    }

    /// Drop all resampling state (call after a seek/restart).
    pub fn reset(&mut self) {
        self.prev_frame.fill(0.0);
        self.has_prev = false;
        self.next_out_frame = 0.0;
        self.frames_seen = 0;
        self.emitted_frames = 0;
    }

    /// Convert interleaved native `bytes` and append PCM16 frames to `out`.
    /// Returns the number of target frames appended.
    pub fn convert(&mut self, bytes: &[u8], out: &mut Vec<i16>) -> usize {
        let src_ch = self.source_channels as usize;
        let dst_ch = self.target_channels as usize;
        let sample_bytes = self.source_format.bytes_per_sample();
        let frame_bytes = sample_bytes * src_ch;
        let frames = bytes.len() / frame_bytes;
        let mut decoded = vec![0f32; src_ch];
        let mut mapped = vec![0f32; dst_ch];
        let mut produced = 0usize;
        for f in 0..frames {
            let base = f * frame_bytes;
            for c in 0..src_ch {
                let off = base + c * sample_bytes;
                decoded[c] = decode_sample(self.source_format, &bytes[off..off + sample_bytes]);
            }
            map_channels(&decoded, &mut mapped);
            if self.source_rate == self.target_rate {
                for &value in &mapped {
                    out.push(encode_pcm16(value));
                }
                produced += 1;
            } else {
                produced += self.resample_push(&mapped, out);
            }
            self.frames_seen += 1;
        }
        self.emitted_frames += produced as u64;
        produced
    }

    fn resample_push(&mut self, cur: &[f32], out: &mut Vec<i16>) -> usize {
        let ch = self.target_channels as usize;
        if !self.has_prev {
            self.prev_frame.clear();
            self.prev_frame.extend_from_slice(cur);
            self.has_prev = true;
            self.next_out_frame = 0.0;
            return 0;
        }
        let cur_idx = self.frames_seen as f64;
        let prev_idx = cur_idx - 1.0;
        let mut produced = 0;
        while self.next_out_frame <= cur_idx + 1e-12 {
            let frac = ((self.next_out_frame - prev_idx).clamp(0.0, 1.0)) as f32;
            for c in 0..ch {
                let value = self.prev_frame[c] * (1.0 - frac) + cur[c] * frac;
                out.push(encode_pcm16(value));
            }
            produced += 1;
            self.next_out_frame += self.step;
        }
        self.prev_frame.clear();
        self.prev_frame.extend_from_slice(cur);
        produced
    }
}

// ---------------------------------------------------------------------------
// Packet pacing
// ---------------------------------------------------------------------------

/// Capture clock that turns elapsed wall time into due capture packets, caps
/// catch-up backlog after stalls, and reports the next packet deadline.
#[derive(Clone, Debug)]
pub struct CapturePacer {
    sample_rate: u32,
    frames_per_packet: usize,
    started_ms: Option<u64>,
    packets_emitted: u64,
    frames_emitted: u64,
    late_dropped: u64,
}

impl CapturePacer {
    pub fn new(sample_rate: u32, frames_per_packet: usize) -> Result<Self, CaptureError> {
        if sample_rate < MIN_SAMPLE_RATE || sample_rate > MAX_SAMPLE_RATE || frames_per_packet == 0
        {
            return Err(CaptureError::BadValue);
        }
        Ok(Self {
            sample_rate,
            frames_per_packet,
            started_ms: None,
            packets_emitted: 0,
            frames_emitted: 0,
            late_dropped: 0,
        })
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn frames_per_packet(&self) -> usize {
        self.frames_per_packet
    }

    /// Reset counters and begin pacing at `now_ms`.
    pub fn start(&mut self, now_ms: u64) {
        self.started_ms = Some(now_ms);
        self.packets_emitted = 0;
        self.frames_emitted = 0;
        self.late_dropped = 0;
    }

    pub fn stop(&mut self) {
        self.started_ms = None;
    }

    pub fn is_started(&self) -> bool {
        self.started_ms.is_some()
    }

    /// Number of packets the elapsed clock has made due since start.
    pub fn packets_due(&self, now_ms: u64) -> u64 {
        let Some(started) = self.started_ms else {
            return 0;
        };
        let elapsed_ms = now_ms.saturating_sub(started) as u128;
        let elapsed_frames = elapsed_ms * self.sample_rate as u128 / 1000;
        (elapsed_frames / self.frames_per_packet as u128) as u64
    }

    /// Packets that should be captured now. Backlog beyond
    /// [`MAX_PACKET_BACKLOG`] is skipped and counted in [`late_dropped`].
    pub fn packets_to_capture(&mut self, now_ms: u64) -> usize {
        let due = self.packets_due(now_ms);
        let mut backlog = due.saturating_sub(self.packets_emitted);
        if backlog > MAX_PACKET_BACKLOG {
            let drop = backlog - MAX_PACKET_BACKLOG;
            self.packets_emitted += drop;
            self.late_dropped += drop;
            backlog = MAX_PACKET_BACKLOG;
        }
        backlog as usize
    }

    /// Record one captured packet (0 frames counts as an underrun slot).
    pub fn note_packet(&mut self, frames: usize) {
        self.packets_emitted += 1;
        self.frames_emitted += frames as u64;
    }

    pub fn packets_emitted(&self) -> u64 {
        self.packets_emitted
    }

    pub fn frames_emitted(&self) -> u64 {
        self.frames_emitted
    }

    pub fn late_dropped(&self) -> u64 {
        self.late_dropped
    }

    /// Absolute deadline (ms) of the next packet not yet emitted.
    pub fn next_deadline_ms(&self) -> Option<u64> {
        let started = self.started_ms?;
        let target_frames = (self.packets_emitted as u128 + 1) * self.frames_per_packet as u128;
        let rate = self.sample_rate as u128;
        let target_ms = ((target_frames * 1000 + rate - 1) / rate) as u64;
        Some(started.saturating_add(target_ms))
    }

    /// Milliseconds to wait before the next packet is due (0 when already due).
    pub fn wait_ms(&self, now_ms: u64) -> u64 {
        self.next_deadline_ms()
            .map(|deadline| deadline.saturating_sub(now_ms))
            .unwrap_or(0)
    }
}

// ---------------------------------------------------------------------------
// Capture stream (state machine + ring + conversion + pacing)
// ---------------------------------------------------------------------------

/// Lifecycle of a capture stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureState {
    /// Configured but not started.
    Initialized,
    /// Capturing packets.
    Started,
    /// Stopped; may be restarted.
    Stopped,
    /// Released; terminal state.
    Closed,
    /// Backend failure; terminal until recreated.
    Failed(CaptureError),
}

/// Running counters for one capture stream.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CaptureStats {
    pub frames_pushed: u64,
    pub frames_read: u64,
    pub frames_dropped: u64,
    pub frames_missing: u64,
    pub packets: u64,
    pub silent_packets: u64,
    pub discontinuities: u64,
}

/// One captured packet descriptor returned by a backend.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CaptureChunk {
    /// Source frames appended to the output buffer.
    pub frames: usize,
    /// Packet was flagged silent (buffer content is zeros).
    pub silent: bool,
    /// Data discontinuity was reported (device glitch / format switch).
    pub discontinuity: bool,
}

/// Native audio input source.
pub trait CaptureBackend {
    fn backend_name(&self) -> &'static str;
    fn source_format(&self) -> PcmFormat;
    fn source_channels(&self) -> u16;
    fn source_sample_rate(&self) -> u32;
    /// Non-blocking: append up to `max_bytes` of native interleaved sample
    /// bytes to `out`.
    fn read_native(
        &mut self,
        out: &mut Vec<u8>,
        max_bytes: usize,
    ) -> Result<CaptureChunk, CaptureError>;
    /// Stop the device and release native resources (idempotent).
    fn stop(&mut self);
    fn is_open(&self) -> bool;
}

/// Portable silent capture backend used on hosts without a native capture
/// device and for deterministic tests.
pub struct NullCaptureBackend {
    config: CaptureConfig,
    open: bool,
    packets: u64,
}

impl NullCaptureBackend {
    pub fn new(config: &CaptureConfig) -> Result<Self, CaptureError> {
        config.validate()?;
        Ok(Self {
            config: *config,
            open: true,
            packets: 0,
        })
    }

    pub fn packets_read(&self) -> u64 {
        self.packets
    }
}

impl CaptureBackend for NullCaptureBackend {
    fn backend_name(&self) -> &'static str {
        "null"
    }

    fn source_format(&self) -> PcmFormat {
        self.config.format
    }

    fn source_channels(&self) -> u16 {
        self.config.channels
    }

    fn source_sample_rate(&self) -> u32 {
        self.config.sample_rate
    }

    fn read_native(
        &mut self,
        out: &mut Vec<u8>,
        max_bytes: usize,
    ) -> Result<CaptureChunk, CaptureError> {
        if !self.open {
            return Err(CaptureError::DeadObject);
        }
        let frame_bytes = self.config.bytes_per_frame(self.config.format);
        let frames = (max_bytes / frame_bytes).min(self.config.buffer_frames);
        let bytes = frames * frame_bytes;
        let start = out.len();
        out.resize(start + bytes, 0);
        self.packets += 1;
        Ok(CaptureChunk {
            frames,
            silent: true,
            discontinuity: false,
        })
    }

    fn stop(&mut self) {
        self.open = false;
    }

    fn is_open(&self) -> bool {
        self.open
    }
}

/// Capture stream: state machine, PCM conversion, ring buffer and pacer.
pub struct CaptureStream {
    config: CaptureConfig,
    state: CaptureState,
    pacer: CapturePacer,
    converter: PcmConverter,
    source_format: PcmFormat,
    source_channels: u16,
    source_rate: u32,
    ring: VecDeque<i16>,
    capacity_frames: usize,
    stats: CaptureStats,
    scratch: Vec<i16>,
}

impl CaptureStream {
    /// Create an `Initialized` stream with an identity converter matching
    /// `config`.
    pub fn new(config: CaptureConfig) -> Result<Self, CaptureError> {
        config.validate()?;
        let pacer = CapturePacer::new(config.sample_rate, config.buffer_frames)?;
        let converter = PcmConverter::new(
            config.format,
            config.channels,
            config.sample_rate,
            config.channels,
            config.sample_rate,
        )?;
        Ok(Self {
            config,
            state: CaptureState::Initialized,
            pacer,
            converter,
            source_format: config.format,
            source_channels: config.channels,
            source_rate: config.sample_rate,
            ring: VecDeque::with_capacity(
                config.buffer_frames.saturating_mul(config.channels as usize),
            ),
            capacity_frames: config.buffer_frames,
            stats: CaptureStats::default(),
            scratch: Vec::new(),
        })
    }

    pub fn config(&self) -> CaptureConfig {
        self.config
    }

    pub fn state(&self) -> CaptureState {
        self.state
    }

    pub fn is_started(&self) -> bool {
        self.state == CaptureState::Started
    }

    pub fn stats(&self) -> CaptureStats {
        self.stats
    }

    pub fn pacer(&self) -> &CapturePacer {
        &self.pacer
    }

    pub fn converter(&self) -> &PcmConverter {
        &self.converter
    }

    pub fn available_frames(&self) -> usize {
        self.ring.len() / self.config.channels.max(1) as usize
    }

    pub fn capacity_frames(&self) -> usize {
        self.capacity_frames
    }

    /// Set the native layout produced by the backend. Recreates the converter
    /// only when the layout changes so resampler state survives across packets.
    pub fn set_source_layout(
        &mut self,
        format: PcmFormat,
        channels: u16,
        sample_rate: u32,
    ) -> Result<(), CaptureError> {
        if format == self.source_format
            && channels == self.source_channels
            && sample_rate == self.source_rate
        {
            return Ok(());
        }
        let converter = PcmConverter::new(
            format,
            channels,
            sample_rate,
            self.config.channels,
            self.config.sample_rate,
        )?;
        self.converter = converter;
        self.source_format = format;
        self.source_channels = channels;
        self.source_rate = sample_rate;
        Ok(())
    }

    /// `Initialized`/`Stopped` -> `Started`, pacing from `now_ms`.
    pub fn start_at(&mut self, now_ms: u64) -> Result<(), CaptureError> {
        match self.state {
            CaptureState::Initialized | CaptureState::Stopped => {
                self.state = CaptureState::Started;
                self.pacer.start(now_ms);
                Ok(())
            }
            CaptureState::Failed(err) => Err(err),
            _ => Err(CaptureError::InvalidState),
        }
    }

    /// Convenience wrapper for [`CaptureStream::start_at`] with clock 0.
    pub fn start(&mut self) -> Result<(), CaptureError> {
        self.start_at(0)
    }

    /// `Started` -> `Stopped`.
    pub fn stop(&mut self) -> Result<(), CaptureError> {
        match self.state {
            CaptureState::Started => {
                self.state = CaptureState::Stopped;
                self.pacer.stop();
                Ok(())
            }
            CaptureState::Failed(err) => Err(err),
            _ => Err(CaptureError::InvalidOperation),
        }
    }

    /// Release the stream (idempotent): clears buffered audio and pacing.
    pub fn close(&mut self) {
        self.ring.clear();
        self.scratch.clear();
        self.pacer.stop();
        self.state = CaptureState::Closed;
    }

    /// Record a terminal backend failure.
    pub fn fail(&mut self, error: CaptureError) {
        if self.state != CaptureState::Closed {
            self.state = CaptureState::Failed(error);
        }
    }

    fn state_error(&self) -> CaptureError {
        match self.state {
            CaptureState::Failed(err) => err,
            CaptureState::Closed => CaptureError::DeadObject,
            _ => CaptureError::InvalidOperation,
        }
    }

    fn push_frame(&mut self, frame: &[i16]) {
        let channels = self.config.channels as usize;
        if self.ring.len() / channels >= self.capacity_frames {
            for _ in 0..channels {
                self.ring.pop_front();
            }
            self.stats.frames_dropped += 1;
        }
        for &sample in frame {
            self.ring.push_back(sample);
        }
    }

    fn push_pcm16_inner(&mut self, samples: &[i16]) -> usize {
        let channels = self.config.channels as usize;
        let frames = samples.len() / channels;
        for f in 0..frames {
            let frame = &samples[f * channels..(f + 1) * channels];
            self.push_frame(frame);
        }
        self.stats.frames_pushed += frames as u64;
        frames
    }

    /// Inject interleaved PCM16 samples at the target layout (already
    /// converted). Requires `Started`.
    pub fn push_pcm16(&mut self, samples: &[i16]) -> Result<usize, CaptureError> {
        if self.state != CaptureState::Started {
            return Err(self.state_error());
        }
        Ok(self.push_pcm16_inner(samples))
    }

    /// Convert native `bytes` from the current source layout and push the
    /// resulting PCM16 frames. Requires `Started`.
    pub fn push_native(&mut self, bytes: &[u8]) -> Result<usize, CaptureError> {
        if self.state != CaptureState::Started {
            return Err(self.state_error());
        }
        let mut scratch = std::mem::take(&mut self.scratch);
        scratch.clear();
        self.converter.convert(bytes, &mut scratch);
        let frames = self.push_pcm16_inner(&scratch);
        self.scratch = scratch;
        Ok(frames)
    }

    /// Pull due packets from `backend` according to the capture pacer,
    /// convert them and buffer them in the ring. Requires `Started`.
    pub fn pump<B: CaptureBackend + ?Sized>(
        &mut self,
        backend: &mut B,
        now_ms: u64,
    ) -> Result<usize, CaptureError> {
        if self.state != CaptureState::Started {
            return Err(self.state_error());
        }
        if !backend.is_open() {
            return Err(CaptureError::DeadObject);
        }
        self.set_source_layout(
            backend.source_format(),
            backend.source_channels(),
            backend.source_sample_rate(),
        )?;
        let packets = self.pacer.packets_to_capture(now_ms);
        let source_frame_bytes = backend.source_format().bytes_per_sample()
            * backend.source_channels().max(1) as usize;
        let max_bytes = self.config.buffer_frames.saturating_mul(source_frame_bytes);
        let mut native = Vec::new();
        let mut pumped = 0usize;
        for _ in 0..packets {
            native.clear();
            let info = match backend.read_native(&mut native, max_bytes) {
                Ok(info) => info,
                Err(err) => {
                    self.fail(err);
                    return Err(err);
                }
            };
            let frames = self.push_native(&native)?;
            self.pacer.note_packet(frames);
            self.stats.packets += 1;
            if info.silent || info.frames == 0 {
                self.stats.silent_packets += 1;
            }
            if info.discontinuity {
                self.stats.discontinuities += 1;
            }
            pumped += frames;
        }
        Ok(pumped)
    }

    /// Pop up to `dst.len()` samples (whole frames) from the ring. Missing
    /// frames are counted in `stats.frames_missing` and not zero-filled.
    pub fn read_pcm16(&mut self, dst: &mut [i16]) -> Result<usize, CaptureError> {
        if self.state != CaptureState::Started {
            return Err(self.state_error());
        }
        let channels = self.config.channels as usize;
        let frames = dst.len() / channels;
        if frames == 0 {
            return Ok(0);
        }
        let available = self.ring.len() / channels;
        let take = available.min(frames);
        let samples = take * channels;
        for slot in dst.iter_mut().take(samples) {
            *slot = self.ring.pop_front().unwrap_or(0);
        }
        self.stats.frames_read += take as u64;
        self.stats.frames_missing += (frames - take) as u64;
        Ok(samples)
    }
}

// ---------------------------------------------------------------------------
// Backends
// ---------------------------------------------------------------------------

/// Which capture backend to use when opening a stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureBackendKind {
    /// Native capture on Windows, silent fallback elsewhere.
    Auto,
    /// Always the portable silent backend.
    Null,
    /// Windows WASAPI capture (unsupported on other platforms).
    Wasapi,
}

impl CaptureBackendKind {
    pub fn as_str(self) -> &'static str {
        match self {
            CaptureBackendKind::Auto => "auto",
            CaptureBackendKind::Null => "null",
            CaptureBackendKind::Wasapi => "wasapi",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "auto" => Some(CaptureBackendKind::Auto),
            "null" => Some(CaptureBackendKind::Null),
            "wasapi" => Some(CaptureBackendKind::Wasapi),
            _ => None,
        }
    }
}

#[cfg(windows)]
fn open_platform_backend(config: &CaptureConfig) -> Result<Box<dyn CaptureBackend>, CaptureError> {
    Ok(Box::new(wasapi::WasapiCapture::open(config)?))
}

#[cfg(not(windows))]
fn open_platform_backend(config: &CaptureConfig) -> Result<Box<dyn CaptureBackend>, CaptureError> {
    Ok(Box::new(NullCaptureBackend::new(config)?))
}

/// Open a capture backend for `kind` using `config`.
pub fn open_backend(
    kind: CaptureBackendKind,
    config: &CaptureConfig,
) -> Result<Box<dyn CaptureBackend>, CaptureError> {
    config.validate()?;
    match kind {
        CaptureBackendKind::Null => Ok(Box::new(NullCaptureBackend::new(config)?)),
        CaptureBackendKind::Auto => open_platform_backend(config),
        CaptureBackendKind::Wasapi => {
            #[cfg(windows)]
            {
                Ok(Box::new(wasapi::WasapiCapture::open(config)?))
            }
            #[cfg(not(windows))]
            {
                Err(CaptureError::Unsupported)
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Host integration with AudioRecordHost (permission gate + PCM16 record)
// ---------------------------------------------------------------------------

struct HostCapture {
    stream: CaptureStream,
    backend: Box<dyn CaptureBackend>,
    record_handle: i32,
}

/// Capture manager wired to [`AudioRecordHost`]. Opening a capture stream
/// requires `RECORD_AUDIO` (checked by the host permission gate), creates a
/// matching `AudioRecord` and feeds converted PCM16 into its ring.
pub struct AudioCaptureHost {
    pub audio: AudioRecordHost,
    streams: BTreeMap<u64, HostCapture>,
    next_stream_id: u64,
    backend_kind: CaptureBackendKind,
    fallback_streams: u64,
}

impl Default for AudioCaptureHost {
    fn default() -> Self {
        Self::new(CaptureBackendKind::Auto)
    }
}

impl AudioCaptureHost {
    pub fn new(backend_kind: CaptureBackendKind) -> Self {
        Self {
            audio: AudioRecordHost::new(),
            streams: BTreeMap::new(),
            next_stream_id: 1,
            backend_kind,
            fallback_streams: 0,
        }
    }

    pub fn backend_kind(&self) -> CaptureBackendKind {
        self.backend_kind
    }

    /// Number of streams that fell back to the silent backend after the
    /// native backend failed to open.
    pub fn fallback_streams(&self) -> u64 {
        self.fallback_streams
    }

    pub fn open_stream_count(&self) -> usize {
        self.streams.len()
    }

    pub fn grant_record_permission(&mut self) {
        self.audio.grant_permission(crate::camera_audio::PERMISSION_RECORD_AUDIO);
    }

    pub fn revoke_record_permission(&mut self) {
        self.audio.revoke_permission(crate::camera_audio::PERMISSION_RECORD_AUDIO);
    }

    /// Open a capture stream. Requires `RECORD_AUDIO`, else
    /// [`CaptureError::PermissionDenied`].
    pub fn open_stream(&mut self, config: CaptureConfig) -> Result<u64, CaptureError> {
        config.validate()?;
        let record_cfg = config.to_record_config();
        let record_handle = self
            .audio
            .create_record(record_cfg, config.record_buffer_bytes())
            .map_err(CaptureError::from_audiorecord)?;
        if let Some(record) = self.audio.record_mut(record_handle) {
            record.set_mic_simulation(false);
        }
        let mut fallback = false;
        let backend = match open_backend(self.backend_kind, &config) {
            Ok(backend) => backend,
            Err(_) if self.backend_kind == CaptureBackendKind::Auto => {
                fallback = true;
                match NullCaptureBackend::new(&config) {
                    Ok(null) => Box::new(null) as Box<dyn CaptureBackend>,
                    Err(null_err) => {
                        self.audio.release_record(record_handle);
                        return Err(null_err);
                    }
                }
            }
            Err(err) => {
                self.audio.release_record(record_handle);
                return Err(err);
            }
        };
        if fallback {
            self.fallback_streams += 1;
        }
        let mut stream = match CaptureStream::new(config) {
            Ok(stream) => stream,
            Err(err) => {
                self.audio.release_record(record_handle);
                return Err(err);
            }
        };
        if let Err(err) = stream.set_source_layout(
            backend.source_format(),
            backend.source_channels(),
            backend.source_sample_rate(),
        ) {
            self.audio.release_record(record_handle);
            return Err(err);
        }
        let id = self.next_stream_id;
        self.next_stream_id = self.next_stream_id.wrapping_add(1).max(1);
        self.streams.insert(
            id,
            HostCapture {
                stream,
                backend,
                record_handle,
            },
        );
        Ok(id)
    }

    /// Start capture on `id` at clock `now_ms`.
    pub fn start_stream(&mut self, id: u64, now_ms: u64) -> Result<(), CaptureError> {
        let handle = {
            let host = self.streams.get_mut(&id).ok_or(CaptureError::DeadObject)?;
            let handle = host.record_handle;
            host.stream.start_at(now_ms)?;
            handle
        };
        let rc = self.audio.start(handle);
        if rc != SUCCESS {
            if let Some(host) = self.streams.get_mut(&id) {
                host.stream.fail(CaptureError::from_audiorecord(rc));
            }
            return Err(CaptureError::from_audiorecord(rc));
        }
        Ok(())
    }

    /// Stop capture and release the capture device; the stream handle stays
    /// valid and can be restarted.
    pub fn stop_stream(&mut self, id: u64) -> Result<(), CaptureError> {
        let handle = {
            let host = self.streams.get_mut(&id).ok_or(CaptureError::DeadObject)?;
            host.backend.stop();
            host.stream.stop()?;
            host.record_handle
        };
        let _ = self.audio.stop(handle);
        Ok(())
    }

    /// Stop capture, release the underlying `AudioRecord` and drop the
    /// stream. Returns [`CaptureError::DeadObject`] when already closed.
    pub fn close_stream(&mut self, id: u64) -> Result<(), CaptureError> {
        let mut host = self.streams.remove(&id).ok_or(CaptureError::DeadObject)?;
        host.backend.stop();
        host.stream.close();
        let _ = self.audio.release_record(host.record_handle);
        Ok(())
    }

    /// Inject PCM16 at the capture config layout (tests/tools). The stream
    /// must be started.
    pub fn inject_pcm16(&mut self, id: u64, samples: &[i16]) -> Result<usize, CaptureError> {
        let host = self.streams.get_mut(&id).ok_or(CaptureError::DeadObject)?;
        host.stream.push_pcm16(samples)
    }

    /// Pull due packets from the backend into the capture ring.
    pub fn pump(&mut self, id: u64, now_ms: u64) -> Result<usize, CaptureError> {
        let host = self.streams.get_mut(&id).ok_or(CaptureError::DeadObject)?;
        host.stream.pump(host.backend.as_mut(), now_ms)
    }

    /// Pump due packets, convert to PCM16, feed the host `AudioRecord` ring and
    /// read up to `dst.len()` samples back out. Returns samples written.
    pub fn read_pcm16(
        &mut self,
        id: u64,
        dst: &mut [i16],
        now_ms: u64,
    ) -> Result<usize, CaptureError> {
        let (handle, pulled) = {
            let host = self.streams.get_mut(&id).ok_or(CaptureError::DeadObject)?;
            host.stream.pump(host.backend.as_mut(), now_ms)?;
            let mut tmp = vec![0i16; dst.len()];
            let n = host.stream.read_pcm16(&mut tmp)?;
            tmp.truncate(n);
            (host.record_handle, tmp)
        };
        if !pulled.is_empty() {
            self.audio
                .write_pcm16(handle, &pulled)
                .map_err(CaptureError::from_audiorecord)?;
        }
        self.audio
            .read_pcm16(handle, dst)
            .map_err(CaptureError::from_audiorecord)
    }

    pub fn stream_state(&self, id: u64) -> Option<CaptureState> {
        self.streams.get(&id).map(|host| host.stream.state())
    }

    pub fn stream_stats(&self, id: u64) -> Option<CaptureStats> {
        self.streams.get(&id).map(|host| host.stream.stats())
    }

    pub fn stream_config(&self, id: u64) -> Option<CaptureConfig> {
        self.streams.get(&id).map(|host| host.stream.config())
    }

    pub fn backend_name(&self, id: u64) -> Option<&'static str> {
        self.streams
            .get(&id)
            .map(|host| host.backend.backend_name())
    }

    pub fn record_handle(&self, id: u64) -> Option<i32> {
        self.streams.get(&id).map(|host| host.record_handle)
    }

    /// Clean shutdown of every open capture stream and its device.
    pub fn close_all(&mut self) {
        let ids: Vec<u64> = self.streams.keys().copied().collect();
        for id in ids {
            let _ = self.close_stream(id);
        }
    }
}

impl Drop for AudioCaptureHost {
    fn drop(&mut self) {
        self.close_all();
    }
}

// ---------------------------------------------------------------------------
// AAudio input stream router
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct InputCapture {
    capture_id: u64,
    channels: u16,
    frames_read: u64,
}

/// Routes AAudio input streams (`AAUDIO_DIRECTION_INPUT`) to the host capture
/// backend, translating builder requests and `AAudioStream_read` calls.
pub struct AaudioCaptureRouter {
    host: AudioCaptureHost,
    builder_direction: i32,
    builder_sample_rate: u32,
    builder_channels: u16,
    builder_format: i32,
    builder_buffer_frames: Option<usize>,
    inputs: BTreeMap<u64, InputCapture>,
}

impl Default for AaudioCaptureRouter {
    fn default() -> Self {
        Self::new(CaptureBackendKind::Auto)
    }
}

impl AaudioCaptureRouter {
    pub fn new(backend_kind: CaptureBackendKind) -> Self {
        Self {
            host: AudioCaptureHost::new(backend_kind),
            builder_direction: AAUDIO_DIRECTION_OUTPUT,
            builder_sample_rate: DEFAULT_CAPTURE_SAMPLE_RATE,
            builder_channels: DEFAULT_CAPTURE_CHANNELS,
            builder_format: AAUDIO_FORMAT_PCM_I16,
            builder_buffer_frames: None,
            inputs: BTreeMap::new(),
        }
    }

    /// Router whose host permission gate already grants `RECORD_AUDIO` (the
    /// HLE runtime grants runtime permissions to guest apps).
    pub fn with_default_permissions(backend_kind: CaptureBackendKind) -> Self {
        let mut router = Self::new(backend_kind);
        router.host.grant_record_permission();
        router
    }

    pub fn host(&self) -> &AudioCaptureHost {
        &self.host
    }

    pub fn host_mut(&mut self) -> &mut AudioCaptureHost {
        &mut self.host
    }

    pub fn grant_record_permission(&mut self) {
        self.host.grant_record_permission();
    }

    pub fn revoke_record_permission(&mut self) {
        self.host.revoke_record_permission();
    }

    /// Reset builder state for a new `AAudioStreamBuilder`.
    pub fn builder_reset(&mut self) {
        self.builder_direction = AAUDIO_DIRECTION_OUTPUT;
        self.builder_sample_rate = DEFAULT_CAPTURE_SAMPLE_RATE;
        self.builder_channels = DEFAULT_CAPTURE_CHANNELS;
        self.builder_format = AAUDIO_FORMAT_PCM_I16;
        self.builder_buffer_frames = None;
    }

    pub fn builder_set_direction(&mut self, direction: i32) -> i32 {
        match direction {
            AAUDIO_DIRECTION_OUTPUT | AAUDIO_DIRECTION_INPUT => {
                self.builder_direction = direction;
                AAUDIO_OK
            }
            _ => AAUDIO_ERROR_ILLEGAL_ARGUMENT,
        }
    }

    pub fn builder_set_sample_rate(&mut self, sample_rate: u32) -> i32 {
        if sample_rate == 0 {
            self.builder_sample_rate = DEFAULT_CAPTURE_SAMPLE_RATE;
            return AAUDIO_OK;
        }
        if sample_rate < MIN_SAMPLE_RATE || sample_rate > MAX_SAMPLE_RATE {
            return AAUDIO_ERROR_INVALID_RATE;
        }
        self.builder_sample_rate = sample_rate;
        AAUDIO_OK
    }

    pub fn builder_set_channel_count(&mut self, channels: u16) -> i32 {
        if channels == 0 {
            self.builder_channels = DEFAULT_CAPTURE_CHANNELS;
            return AAUDIO_OK;
        }
        if channels > MAX_CHANNEL_COUNT {
            return AAUDIO_ERROR_ILLEGAL_ARGUMENT;
        }
        self.builder_channels = channels;
        AAUDIO_OK
    }

    pub fn builder_set_format(&mut self, format: i32) -> i32 {
        if PcmFormat::from_aaudio_format(format).is_some() {
            self.builder_format = format;
            AAUDIO_OK
        } else {
            AAUDIO_ERROR_INVALID_FORMAT
        }
    }

    pub fn builder_set_buffer_frames(&mut self, frames: usize) -> i32 {
        if frames == 0 || frames > 1_048_576 {
            return AAUDIO_ERROR_ILLEGAL_ARGUMENT;
        }
        self.builder_buffer_frames = Some(frames);
        AAUDIO_OK
    }

    pub fn builder_direction(&self) -> i32 {
        self.builder_direction
    }

    pub fn builder_sample_rate(&self) -> u32 {
        self.builder_sample_rate
    }

    pub fn builder_channels(&self) -> u16 {
        self.builder_channels
    }

    pub fn builder_format(&self) -> i32 {
        self.builder_format
    }

    pub fn is_builder_input(&self) -> bool {
        self.builder_direction == AAUDIO_DIRECTION_INPUT
    }

    /// Open an input capture stream for `stream_id` using the builder state.
    /// Returns an `AAudio` result code.
    pub fn open_input_stream(&mut self, stream_id: u64) -> i32 {
        if !self.is_builder_input() {
            return AAUDIO_ERROR_INVALID_STATE;
        }
        if self.builder_format != AAUDIO_FORMAT_PCM_I16 {
            return AAUDIO_ERROR_INVALID_FORMAT;
        }
        if self.inputs.contains_key(&stream_id) {
            return AAUDIO_ERROR_INVALID_STATE;
        }
        let mut config = CaptureConfig::new(self.builder_sample_rate, self.builder_channels);
        if let Some(frames) = self.builder_buffer_frames {
            config = config.with_buffer_frames(frames);
        }
        match self.host.open_stream(config) {
            Ok(capture_id) => {
                self.inputs.insert(
                    stream_id,
                    InputCapture {
                        capture_id,
                        channels: config.channels,
                        frames_read: 0,
                    },
                );
                AAUDIO_OK
            }
            Err(err) => err.aaudio_code(),
        }
    }

    pub fn is_input_stream(&self, stream_id: u64) -> bool {
        self.inputs.contains_key(&stream_id)
    }

    pub fn input_channels(&self, stream_id: u64) -> Option<u16> {
        self.inputs.get(&stream_id).map(|input| input.channels)
    }

    pub fn frames_read(&self, stream_id: u64) -> Option<u64> {
        self.inputs.get(&stream_id).map(|input| input.frames_read)
    }

    pub fn start_input_stream(&mut self, stream_id: u64, now_ms: u64) -> i32 {
        let Some(input) = self.inputs.get(&stream_id).copied() else {
            return AAUDIO_ERROR_INVALID_HANDLE;
        };
        match self.host.start_stream(input.capture_id, now_ms) {
            Ok(()) => AAUDIO_OK,
            Err(err) => err.aaudio_code(),
        }
    }

    pub fn stop_input_stream(&mut self, stream_id: u64) -> i32 {
        let Some(input) = self.inputs.get(&stream_id).copied() else {
            return AAUDIO_ERROR_INVALID_HANDLE;
        };
        match self.host.stop_stream(input.capture_id) {
            Ok(()) => AAUDIO_OK,
            Err(err) => err.aaudio_code(),
        }
    }

    /// Inject PCM16 at the input stream's layout (tests/tools). Requires the
    /// stream to be started.
    pub fn inject_input_pcm16(
        &mut self,
        stream_id: u64,
        samples: &[i16],
    ) -> Result<usize, CaptureError> {
        let input = self
            .inputs
            .get(&stream_id)
            .copied()
            .ok_or(CaptureError::DeadObject)?;
        self.host.inject_pcm16(input.capture_id, samples)
    }

    /// Stop and release an input stream (clean shutdown).
    pub fn close_input_stream(&mut self, stream_id: u64) -> i32 {
        let Some(input) = self.inputs.remove(&stream_id) else {
            return AAUDIO_ERROR_INVALID_HANDLE;
        };
        match self.host.close_stream(input.capture_id) {
            Ok(()) => AAUDIO_OK,
            Err(err) => err.aaudio_code(),
        }
    }

    /// Read PCM16 frames from an input stream. Fills the requested frames
    /// (silence on underrun) and returns the frame count, or a negative
    /// `AAudio` error code.
    pub fn read_input_stream(&mut self, stream_id: u64, dst: &mut [i16], now_ms: u64) -> i32 {
        let Some(input) = self.inputs.get(&stream_id).copied() else {
            return AAUDIO_ERROR_INVALID_HANDLE;
        };
        let channels = input.channels.max(1) as usize;
        let frames_requested = dst.len() / channels;
        if frames_requested == 0 {
            return 0;
        }
        let want = frames_requested * channels;
        let mut buf = vec![0i16; want];
        let samples = match self.host.read_pcm16(input.capture_id, &mut buf, now_ms) {
            Ok(n) => n.min(want),
            Err(err) => return err.aaudio_code(),
        };
        dst[..samples].copy_from_slice(&buf[..samples]);
        for slot in dst[samples..want].iter_mut() {
            *slot = 0;
        }
        if let Some(entry) = self.inputs.get_mut(&stream_id) {
            entry.frames_read += (samples / channels) as u64;
        }
        frames_requested as i32
    }

    /// Close every input stream and its host capture device.
    pub fn close_all(&mut self) {
        let ids: Vec<u64> = self.inputs.keys().copied().collect();
        for id in ids {
            let _ = self.close_input_stream(id);
        }
        self.host.close_all();
    }
}

impl Drop for AaudioCaptureRouter {
    fn drop(&mut self) {
        self.close_all();
    }
}

// ---------------------------------------------------------------------------
// WASAPI capture backend (Windows)
// ---------------------------------------------------------------------------

#[cfg(windows)]
pub mod wasapi {
    use super::*;
    use windows::Win32::Media::Audio::{
        eCapture, eConsole, IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator,
        MMDeviceEnumerator, AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY, AUDCLNT_BUFFERFLAGS_SILENT,
        AUDCLNT_SHAREMODE_SHARED, WAVEFORMATEX, WAVEFORMATEXTENSIBLE,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
        COINIT_MULTITHREADED,
    };

    const RPC_E_CHANGED_MODE: i32 = 0x8001_0106u32 as i32;

    /// WASAPI shared-mode capture endpoint (`eCapture`, default console role).
    pub struct WasapiCapture {
        client: Option<IAudioClient>,
        capture: Option<IAudioCaptureClient>,
        format: PcmFormat,
        channels: u16,
        sample_rate: u32,
        block_align: u16,
        open: bool,
        started: bool,
        com_initialized: bool,
        packets_read: u64,
        silence_packets: u64,
        discontinuities: u64,
    }

    impl WasapiCapture {
        /// Open the default capture endpoint and start streaming in the
        /// device mix format.
        pub fn open(_config: &CaptureConfig) -> Result<Self, CaptureError> {
            unsafe {
                let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
                let com_initialized = hr.is_ok();
                if !com_initialized && hr.0 != RPC_E_CHANGED_MODE {
                    return Err(CaptureError::DeviceUnavailable);
                }
                let result = Self::open_initialized();
                match result {
                    Ok(mut capture) => {
                        capture.com_initialized = com_initialized;
                        Ok(capture)
                    }
                    Err(err) => {
                        if com_initialized {
                            CoUninitialize();
                        }
                        Err(err)
                    }
                }
            }
        }

        unsafe fn open_initialized() -> Result<Self, CaptureError> {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                    .map_err(|_| CaptureError::DeviceUnavailable)?;
            let device = enumerator
                .GetDefaultAudioEndpoint(eCapture, eConsole)
                .map_err(|_| CaptureError::DeviceUnavailable)?;
            let client: IAudioClient = device
                .Activate(CLSCTX_ALL, None)
                .map_err(|_| CaptureError::DeviceUnavailable)?;
            let mix_ptr = client
                .GetMixFormat()
                .map_err(|_| CaptureError::DeviceUnavailable)?;
            if mix_ptr.is_null() {
                return Err(CaptureError::DeviceUnavailable);
            }
            let wfx = std::ptr::read_unaligned(mix_ptr as *const WAVEFORMATEX);
            let mut format_tag = wfx.wFormatTag;
            if format_tag == WAVE_FORMAT_EXTENSIBLE {
                let ext = std::ptr::read_unaligned(mix_ptr as *const WAVEFORMATEXTENSIBLE);
                format_tag = (ext.SubFormat.data1 & 0xFFFF) as u16;
            }
            let format = match (format_tag, wfx.wBitsPerSample) {
                (WAVE_FORMAT_PCM, 16) => PcmFormat::I16,
                (WAVE_FORMAT_PCM, 32) => PcmFormat::I32,
                (WAVE_FORMAT_IEEE_FLOAT, 32) => PcmFormat::F32,
                _ => {
                    CoTaskMemFree(Some(mix_ptr as *const _));
                    return Err(CaptureError::Unsupported);
                }
            };
            let channels = wfx.nChannels;
            let sample_rate = wfx.nSamplesPerSec;
            let block_align = wfx.nBlockAlign;
            if channels == 0 || sample_rate == 0 || block_align == 0 {
                CoTaskMemFree(Some(mix_ptr as *const _));
                return Err(CaptureError::BadValue);
            }
            let init = client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                0,
                WASAPI_BUFFER_DURATION_100NS,
                0,
                mix_ptr,
                None,
            );
            CoTaskMemFree(Some(mix_ptr as *const _));
            init.map_err(|_| CaptureError::DeviceUnavailable)?;
            let capture: IAudioCaptureClient = client
                .GetService()
                .map_err(|_| CaptureError::DeviceUnavailable)?;
            client
                .Start()
                .map_err(|_| CaptureError::DeviceUnavailable)?;
            Ok(Self {
                client: Some(client),
                capture: Some(capture),
                format,
                channels,
                sample_rate,
                block_align,
                open: true,
                started: true,
                com_initialized: false,
                packets_read: 0,
                silence_packets: 0,
                discontinuities: 0,
            })
        }

        pub fn packets_read(&self) -> u64 {
            self.packets_read
        }

        pub fn silence_packets(&self) -> u64 {
            self.silence_packets
        }

        pub fn discontinuities(&self) -> u64 {
            self.discontinuities
        }
    }

    impl CaptureBackend for WasapiCapture {
        fn backend_name(&self) -> &'static str {
            "wasapi"
        }

        fn source_format(&self) -> PcmFormat {
            self.format
        }

        fn source_channels(&self) -> u16 {
            self.channels
        }

        fn source_sample_rate(&self) -> u32 {
            self.sample_rate
        }

        fn read_native(
            &mut self,
            out: &mut Vec<u8>,
            max_bytes: usize,
        ) -> Result<CaptureChunk, CaptureError> {
            if !self.open {
                return Err(CaptureError::DeadObject);
            }
            let capture = self.capture.clone().ok_or(CaptureError::DeadObject)?;
            let block_align = self.block_align.max(1) as usize;
            let mut total_frames = 0usize;
            let mut silent_any = false;
            let mut discontinuity = false;
            unsafe {
                loop {
                    if out.len() + block_align > max_bytes {
                        break;
                    }
                    let next = capture
                        .GetNextPacketSize()
                        .map_err(|_| CaptureError::DeviceUnavailable)?;
                    if next == 0 {
                        break;
                    }
                    let mut data: *mut u8 = std::ptr::null_mut();
                    let mut frames: u32 = 0;
                    let mut flags: u32 = 0;
                    capture
                        .GetBuffer(&mut data, &mut frames, &mut flags, None, None)
                        .map_err(|_| CaptureError::DeviceUnavailable)?;
                    let bytes = frames as usize * block_align;
                    let allowed = max_bytes.saturating_sub(out.len()).min(bytes);
                    let whole_frames = allowed / block_align;
                    let take_bytes = whole_frames * block_align;
                    let silent_flag = (flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32) != 0;
                    if silent_flag || data.is_null() {
                        out.resize(out.len() + take_bytes, 0);
                        silent_any = true;
                    } else if take_bytes > 0 {
                        let slice = std::slice::from_raw_parts(data, take_bytes);
                        out.extend_from_slice(slice);
                    }
                    if (flags & AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY.0 as u32) != 0 {
                        discontinuity = true;
                    }
                    let _ = capture.ReleaseBuffer(frames);
                    total_frames += whole_frames;
                    if whole_frames < frames as usize {
                        break;
                    }
                }
            }
            self.packets_read += 1;
            if silent_any {
                self.silence_packets += 1;
            }
            if discontinuity {
                self.discontinuities += 1;
            }
            Ok(CaptureChunk {
                frames: total_frames,
                silent: silent_any,
                discontinuity,
            })
        }

        fn stop(&mut self) {
            if self.started {
                if let Some(client) = &self.client {
                    unsafe {
                        let _ = client.Stop();
                    }
                }
                self.started = false;
            }
            self.open = false;
        }

        fn is_open(&self) -> bool {
            self.open
        }
    }

    impl Drop for WasapiCapture {
        fn drop(&mut self) {
            self.stop();
            self.capture = None;
            self.client = None;
            if self.com_initialized {
                unsafe {
                    CoUninitialize();
                }
                self.com_initialized = false;
            }
        }
    }
}
