// SPDX-License-Identifier: GPL-3.0-or-later
//! Host PCM audio output: recording ring buffer, optional Windows WASAPI
//! real-time render backend, and portable format/pacing state machines.

use anyhow::{bail, Result};
use std::collections::VecDeque;
use std::fs::File;
use std::io::Write;
use std::path::Path;
use std::time::{Duration, Instant};

/// Maximum number of interleaved PCM `f32` samples retained in the ring buffer.
pub const MAX_RING_SAMPLES: usize = 65_536;

/// Default sample rate used when the caller does not supply one (AAudio HLE path).
pub const DEFAULT_SAMPLE_RATE: u32 = 48_000;

/// Maximum interleaved source samples queued for the real-time renderer.
pub const MAX_PLAYBACK_SAMPLES: usize = 384_000;

// ---------------------------------------------------------------------------
// Portable device format + conversion
// ---------------------------------------------------------------------------

/// Sample representation of a render device's mix format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PcmFormat {
    F32,
    I16,
    I24,
    I32,
}

impl PcmFormat {
    pub fn bytes_per_sample(self) -> usize {
        match self {
            PcmFormat::F32 | PcmFormat::I32 => 4,
            PcmFormat::I16 => 2,
            PcmFormat::I24 => 3,
        }
    }
}

/// Parsed render device format (`WAVEFORMATEX` / `WAVEFORMATEXTENSIBLE`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceFormat {
    pub sample_rate: u32,
    pub channels: u16,
    pub format: PcmFormat,
    pub channel_mask: u32,
}

impl DeviceFormat {
    pub fn block_align(&self) -> usize {
        self.channels as usize * self.format.bytes_per_sample()
    }
}

const WAVE_FORMAT_PCM: u16 = 1;
const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
const WAVE_FORMAT_EXTENSIBLE: u16 = 0xfffe;

const KSDATAFORMAT_SUBTYPE_PCM: [u8; 16] = [
    0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71,
];
const KSDATAFORMAT_SUBTYPE_IEEE_FLOAT: [u8; 16] = [
    0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71,
];

fn read_u16_le(bytes: &[u8], offset: usize) -> Option<u16> {
    let b = bytes.get(offset..offset + 2)?;
    Some(u16::from_le_bytes([b[0], b[1]]))
}

fn read_u32_le(bytes: &[u8], offset: usize) -> Option<u32> {
    let b = bytes.get(offset..offset + 4)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// Parse a `WAVEFORMATEX` (or `WAVEFORMATEXTENSIBLE`) byte buffer into a
/// renderable [`DeviceFormat`]. Returns `None` for unsupported encodings.
pub fn parse_wave_format(bytes: &[u8]) -> Option<DeviceFormat> {
    if bytes.len() < 18 {
        return None;
    }
    let format_tag = read_u16_le(bytes, 0)?;
    let channels = read_u16_le(bytes, 2)?;
    let sample_rate = read_u32_le(bytes, 4)?;
    let block_align = read_u16_le(bytes, 12)?;
    let bits_per_sample = read_u16_le(bytes, 14)?;
    let cb_size = read_u16_le(bytes, 16)?;
    if channels == 0 || sample_rate == 0 || bits_per_sample == 0 || block_align == 0 {
        return None;
    }

    let (format, channel_mask) = if format_tag == WAVE_FORMAT_EXTENSIBLE {
        if cb_size < 22 || bytes.len() < 40 {
            return None;
        }
        let mask = read_u32_le(bytes, 20)?;
        let subformat = bytes.get(24..40)?;
        let format = if subformat == KSDATAFORMAT_SUBTYPE_PCM {
            match bits_per_sample {
                16 => PcmFormat::I16,
                24 => PcmFormat::I24,
                32 => PcmFormat::I32,
                _ => return None,
            }
        } else if subformat == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT && bits_per_sample == 32 {
            PcmFormat::F32
        } else {
            return None;
        };
        (format, mask)
    } else if format_tag == WAVE_FORMAT_PCM {
        let format = match bits_per_sample {
            16 => PcmFormat::I16,
            24 => PcmFormat::I24,
            32 => PcmFormat::I32,
            _ => return None,
        };
        (format, 0)
    } else if format_tag == WAVE_FORMAT_IEEE_FLOAT && bits_per_sample == 32 {
        (PcmFormat::F32, 0)
    } else {
        return None;
    };

    let expected_align = channels as usize * format.bytes_per_sample();
    if block_align as usize != expected_align {
        return None;
    }

    Some(DeviceFormat {
        sample_rate,
        channels,
        format,
        channel_mask,
    })
}

/// Encode normalized interleaved `f32` samples into device PCM bytes.
pub fn encode_pcm(samples: &[f32], format: PcmFormat, out: &mut Vec<u8>) {
    out.reserve(samples.len() * format.bytes_per_sample());
    for &sample in samples {
        let value = if sample.is_finite() {
            sample.clamp(-1.0, 1.0)
        } else {
            0.0
        };
        match format {
            PcmFormat::F32 => out.extend_from_slice(&value.to_le_bytes()),
            PcmFormat::I16 => {
                let q = (value * 32_767.0).round() as i16;
                out.extend_from_slice(&q.to_le_bytes());
            }
            PcmFormat::I24 => {
                let q = (value * 8_388_607.0).round() as i32;
                out.push(q as u8);
                out.push((q >> 8) as u8);
                out.push((q >> 16) as u8);
            }
            PcmFormat::I32 => {
                let q = (value as f64 * 2_147_483_647.0).round() as i32;
                out.extend_from_slice(&q.to_le_bytes());
            }
        }
    }
}

/// Streaming linear-interpolation resampler with interleaved channel mapping
/// from source `f32` frames into a destination [`DeviceFormat`].
pub struct PcmConverter {
    dst: DeviceFormat,
    src_rate: u32,
    src_channels: u16,
    pending: Vec<f32>,
    pos: f64,
}

impl PcmConverter {
    pub fn new(dst: DeviceFormat) -> Self {
        Self {
            dst,
            src_rate: DEFAULT_SAMPLE_RATE,
            src_channels: 2,
            pending: Vec::new(),
            pos: 0.0,
        }
    }

    /// Change the source stream format, discarding any partial resample state.
    pub fn set_source(&mut self, sample_rate: u32, channels: u16) {
        if sample_rate != self.src_rate || channels != self.src_channels {
            self.src_rate = sample_rate;
            self.src_channels = channels;
            self.pending.clear();
            self.pos = 0.0;
        }
    }

    pub fn destination(&self) -> DeviceFormat {
        self.dst
    }

    /// Append converted interleaved destination samples to `out`.
    pub fn convert(&mut self, input: &[f32], out: &mut Vec<f32>) {
        let src_channels = self.src_channels as usize;
        let dst_channels = self.dst.channels as usize;
        if src_channels == 0
            || dst_channels == 0
            || self.src_rate == 0
            || self.dst.sample_rate == 0
        {
            return;
        }
        let aligned = input.len() - input.len() % src_channels;
        for &s in &input[..aligned] {
            let v = if s.is_finite() {
                s.clamp(-1.0, 1.0)
            } else {
                0.0
            };
            self.pending.push(v);
        }

        let frames = self.pending.len() / src_channels;
        let step = self.src_rate as f64 / self.dst.sample_rate as f64;
        loop {
            let index = self.pos.floor() as usize;
            if index + 1 >= frames {
                break;
            }
            let frac = (self.pos - index as f64) as f32;
            let current = index * src_channels;
            let next = (index + 1) * src_channels;
            for d in 0..dst_channels {
                let a = map_channel(&self.pending[current..current + src_channels], d, src_channels, dst_channels);
                let b = map_channel(&self.pending[next..next + src_channels], d, src_channels, dst_channels);
                out.push((a + (b - a) * frac).clamp(-1.0, 1.0));
            }
            self.pos += step;
        }

        let keep_from = self.pos.floor().max(0.0) as usize;
        if keep_from > 0 {
            let drop_frames = keep_from.min(frames);
            if drop_frames > 0 {
                self.pending.drain(0..drop_frames * src_channels);
                self.pos -= drop_frames as f64;
            }
        }
    }
}

fn map_channel(frame: &[f32], dst_channel: usize, src_channels: usize, dst_channels: usize) -> f32 {
    if dst_channels == 1 && src_channels > 1 {
        frame.iter().sum::<f32>() / src_channels as f32
    } else if src_channels == 1 {
        frame[0]
    } else if dst_channel < src_channels {
        frame[dst_channel]
    } else {
        0.0
    }
}

// ---------------------------------------------------------------------------
// Portable queue + pacing + backend state machine
// ---------------------------------------------------------------------------

/// Bounded interleaved PCM queue with source format tracking.
pub struct PcmQueue {
    samples: VecDeque<f32>,
    channels: u16,
    sample_rate: u32,
    capacity_samples: usize,
    dropped_frames: u64,
}

impl PcmQueue {
    pub fn new(capacity_samples: usize) -> Self {
        Self {
            samples: VecDeque::with_capacity(capacity_samples.min(4096)),
            channels: 0,
            sample_rate: 0,
            capacity_samples: capacity_samples.max(1),
            dropped_frames: 0,
        }
    }

    /// Push interleaved samples. Returns the number of complete frames accepted.
    pub fn push(&mut self, samples: &[f32], channels: u16, sample_rate: u32) -> usize {
        if channels == 0 || sample_rate == 0 {
            return 0;
        }
        let ch = channels as usize;
        let aligned = samples.len() - samples.len() % ch;
        if aligned == 0 {
            return 0;
        }
        if !self.samples.is_empty() && (self.channels != channels || self.sample_rate != sample_rate) {
            self.samples.clear();
        }
        self.channels = channels;
        self.sample_rate = sample_rate;
        let capacity = self.capacity_samples.max(ch);
        let frames = aligned / ch;
        for f in 0..frames {
            if self.samples.len() + ch > capacity {
                let drop = ch.min(self.samples.len());
                self.samples.drain(0..drop);
                self.dropped_frames += 1;
            }
            for &s in &samples[f * ch..(f + 1) * ch] {
                let v = if s.is_finite() {
                    s.clamp(-1.0, 1.0)
                } else {
                    0.0
                };
                self.samples.push_back(v);
            }
        }
        frames
    }

    /// Pop up to `max_frames` complete frames as interleaved samples.
    pub fn pop_up_to(&mut self, max_frames: usize) -> Vec<f32> {
        let ch = self.channels as usize;
        if ch == 0 || max_frames == 0 {
            return Vec::new();
        }
        let frames = (self.samples.len() / ch).min(max_frames);
        if frames == 0 {
            return Vec::new();
        }
        self.samples.drain(0..frames * ch).collect()
    }

    pub fn format(&self) -> Option<(u32, u16)> {
        if self.channels == 0 || self.sample_rate == 0 {
            None
        } else {
            Some((self.sample_rate, self.channels))
        }
    }

    pub fn len_frames(&self) -> usize {
        if self.channels == 0 {
            0
        } else {
            self.samples.len() / self.channels as usize
        }
    }

    pub fn dropped_frames(&self) -> u64 {
        self.dropped_frames
    }

    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }
}

/// Frames that can be submitted without overrunning the shared render buffer.
pub fn frames_writable(buffer_frames: u32, padding: u32) -> u32 {
    buffer_frames.saturating_sub(padding)
}

/// Short pacing delay after rendering `frames_written` frames.
pub fn pacing_delay(frames_written: u32, sample_rate: u32, buffer_frames: u32) -> Duration {
    if sample_rate == 0 {
        return Duration::from_millis(1);
    }
    let written_ms = frames_written as u64 * 1000 / sample_rate as u64;
    let buffer_ms = if buffer_frames > 0 {
        buffer_frames as u64 * 1000 / sample_rate as u64
    } else {
        10
    };
    let max_ms = (buffer_ms / 4).clamp(1, 10);
    let ms = (written_ms / 2).clamp(1, max_ms);
    Duration::from_millis(ms)
}

/// Idle wait when the render buffer is full or no source data is queued.
pub fn idle_wait_delay(buffer_frames: u32, sample_rate: u32) -> Duration {
    if sample_rate == 0 || buffer_frames == 0 {
        return Duration::from_millis(2);
    }
    let buffer_ms = buffer_frames as u64 * 1000 / sample_rate as u64;
    Duration::from_millis((buffer_ms / 4).clamp(1, 10))
}

/// Lifecycle of the real-time render backend, with device-failure fallback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackendState {
    Idle,
    Starting,
    Running,
    Fallback,
    Stopped,
}

/// Retry policy after a device open failure or device loss.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BackendPolicy {
    pub max_attempts: u32,
    pub retry_cooldown: Duration,
}

impl Default for BackendPolicy {
    fn default() -> Self {
        Self {
            max_attempts: 3,
            retry_cooldown: Duration::from_secs(2),
        }
    }
}

/// Portable state machine for the WASAPI backend lifecycle.
#[derive(Debug, Clone)]
pub struct BackendStateMachine {
    state: BackendState,
    attempts: u32,
    failures: u32,
    retry_at: Option<Instant>,
    policy: BackendPolicy,
}

impl Default for BackendStateMachine {
    fn default() -> Self {
        Self::new()
    }
}

impl BackendStateMachine {
    pub fn new() -> Self {
        Self::with_policy(BackendPolicy::default())
    }

    pub fn with_policy(policy: BackendPolicy) -> Self {
        Self {
            state: BackendState::Idle,
            attempts: 0,
            failures: 0,
            retry_at: None,
            policy,
        }
    }

    pub fn state(&self) -> BackendState {
        self.state
    }

    pub fn attempts(&self) -> u32 {
        self.attempts
    }

    pub fn failures(&self) -> u32 {
        self.failures
    }

    pub fn policy(&self) -> BackendPolicy {
        self.policy
    }

    pub fn should_retry(&self, now: Instant) -> bool {
        self.state == BackendState::Fallback
            && self.attempts < self.policy.max_attempts
            && self.retry_at.map_or(true, |at| now >= at)
    }

    pub fn can_open(&self, now: Instant) -> bool {
        match self.state {
            BackendState::Idle => true,
            BackendState::Fallback => self.should_retry(now),
            BackendState::Starting | BackendState::Running | BackendState::Stopped => false,
        }
    }

    /// Attempt to leave `Idle`/`Fallback` and enter `Starting`.
    pub fn on_open_started(&mut self, now: Instant) -> bool {
        if !self.can_open(now) {
            return false;
        }
        self.state = BackendState::Starting;
        self.attempts = self.attempts.saturating_add(1);
        self.retry_at = None;
        true
    }

    pub fn on_open_succeeded(&mut self) {
        if self.state == BackendState::Starting {
            self.state = BackendState::Running;
        }
    }

    pub fn on_open_failed(&mut self, now: Instant) {
        if self.state == BackendState::Starting {
            self.state = BackendState::Fallback;
            self.failures = self.failures.saturating_add(1);
            self.retry_at = now.checked_add(self.policy.retry_cooldown);
        }
    }

    pub fn on_device_lost(&mut self, now: Instant) {
        if self.state == BackendState::Running {
            self.state = BackendState::Fallback;
            self.failures = self.failures.saturating_add(1);
            self.retry_at = now.checked_add(self.policy.retry_cooldown);
        }
    }

    pub fn on_stop(&mut self) {
        self.state = BackendState::Stopped;
        self.retry_at = None;
    }
}

// ---------------------------------------------------------------------------
// Host audio output
// ---------------------------------------------------------------------------

/// Software ring-buffer PCM mixer with optional real-time WASAPI output.
pub struct HostAudioOutput {
    ring: VecDeque<f32>,
    total_frames: u64,
    winmm_available: bool,
    #[cfg(windows)]
    realtime: win_wasapi::RealtimeOutput,
}

impl Default for HostAudioOutput {
    fn default() -> Self {
        Self::new()
    }
}

impl HostAudioOutput {
    /// Create a new host audio output mixer and probe `winmm.dll` on Windows.
    /// The WASAPI backend starts lazily on the first PCM write.
    pub fn new() -> Self {
        Self {
            ring: VecDeque::with_capacity(MAX_RING_SAMPLES.min(4096)),
            total_frames: 0,
            winmm_available: probe_winmm(),
            #[cfg(windows)]
            realtime: win_wasapi::RealtimeOutput::new(),
        }
    }

    /// Push interleaved signed 16-bit PCM samples at the default 48 kHz rate.
    /// Returns the number of frames written.
    pub fn write_pcm_i16(&mut self, samples: &[i16], channels: u32) -> u64 {
        self.write_pcm_i16_at(samples, channels, DEFAULT_SAMPLE_RATE)
    }

    /// Push interleaved signed 16-bit PCM samples at an explicit sample rate.
    /// Returns the number of frames written.
    pub fn write_pcm_i16_at(&mut self, samples: &[i16], channels: u32, sample_rate: u32) -> u64 {
        if channels == 0 {
            return 0;
        }
        let frames = (samples.len() as u64) / (channels as u64);
        #[cfg(windows)]
        let mut normalized = Vec::with_capacity(samples.len());
        for &s in samples {
            let norm = (s as f32 / 32_768.0).clamp(-1.0, 1.0);
            self.push_sample(norm);
            #[cfg(windows)]
            normalized.push(norm);
        }
        self.total_frames = self.total_frames.saturating_add(frames);
        #[cfg(windows)]
        self.feed_realtime(&normalized, channels, sample_rate);
        #[cfg(not(windows))]
        let _ = sample_rate;
        frames
    }

    /// Push interleaved 32-bit float PCM samples at the default 48 kHz rate.
    /// Returns the number of frames written.
    pub fn write_pcm_f32(&mut self, samples: &[f32], channels: u32) -> u64 {
        self.write_pcm_f32_at(samples, channels, DEFAULT_SAMPLE_RATE)
    }

    /// Push interleaved 32-bit float PCM samples at an explicit sample rate.
    /// Returns the number of frames written.
    pub fn write_pcm_f32_at(&mut self, samples: &[f32], channels: u32, sample_rate: u32) -> u64 {
        if channels == 0 {
            return 0;
        }
        let frames = (samples.len() as u64) / (channels as u64);
        #[cfg(windows)]
        let mut normalized = Vec::with_capacity(samples.len());
        for &s in samples {
            let norm = if s.is_finite() {
                s.clamp(-1.0, 1.0)
            } else {
                0.0
            };
            self.push_sample(norm);
            #[cfg(windows)]
            normalized.push(norm);
        }
        self.total_frames = self.total_frames.saturating_add(frames);
        #[cfg(windows)]
        self.feed_realtime(&normalized, channels, sample_rate);
        #[cfg(not(windows))]
        let _ = sample_rate;
        frames
    }

    /// Total number of audio frames written since creation.
    pub fn total_frames(&self) -> u64 {
        self.total_frames
    }

    /// Peak absolute sample amplitude currently stored in the ring buffer (`0.0..=1.0`).
    pub fn peak_amplitude(&self) -> f32 {
        self.ring.iter().fold(0.0f32, |peak, &s| peak.max(s.abs()))
    }

    /// Whether `winmm.dll` was successfully probed on Windows.
    pub fn winmm_available(&self) -> bool {
        self.winmm_available
    }

    /// Current real-time backend state (`Idle` on non-Windows platforms).
    pub fn realtime_state(&self) -> BackendState {
        #[cfg(windows)]
        {
            self.realtime.shared.backend_state()
        }
        #[cfg(not(windows))]
        {
            BackendState::Idle
        }
    }

    /// Number of frames successfully submitted to the real-time device.
    pub fn realtime_frames_rendered(&self) -> u64 {
        #[cfg(windows)]
        {
            self.realtime.shared.frames_rendered()
        }
        #[cfg(not(windows))]
        {
            0
        }
    }

    /// Human-readable name of the active output path.
    pub fn backend_name(&self) -> &'static str {
        if self.realtime_state() == BackendState::Running {
            "wasapi"
        } else {
            "ring"
        }
    }

    /// Export the current ring buffer contents to a standard 16-bit PCM RIFF/WAVE file.
    /// Returns the number of samples written.
    pub fn export_wav(&self, path: &Path, sample_rate: u32, channels: u16) -> Result<usize> {
        if channels == 0 {
            bail!("WAV channel count must be > 0");
        }
        let sample_count = self.ring.len();
        let data_bytes = (sample_count as u32).saturating_mul(2);
        let chunk_size = 36u32.saturating_add(data_bytes);
        let byte_rate = sample_rate
            .saturating_mul(channels as u32)
            .saturating_mul(2);
        let block_align = channels.saturating_mul(2);

        let mut file = File::create(path)?;
        file.write_all(b"RIFF")?;
        file.write_all(&chunk_size.to_le_bytes())?;
        file.write_all(b"WAVE")?;
        file.write_all(b"fmt ")?;
        file.write_all(&16u32.to_le_bytes())?; // PCM subchunk size
        file.write_all(&1u16.to_le_bytes())?; // PCM format
        file.write_all(&channels.to_le_bytes())?;
        file.write_all(&sample_rate.to_le_bytes())?;
        file.write_all(&byte_rate.to_le_bytes())?;
        file.write_all(&block_align.to_le_bytes())?;
        file.write_all(&16u16.to_le_bytes())?; // bits per sample
        file.write_all(b"data")?;
        file.write_all(&data_bytes.to_le_bytes())?;

        let mut pcm = Vec::with_capacity(sample_count * 2);
        for &s in &self.ring {
            let clamped = if s.is_finite() {
                s.clamp(-1.0, 1.0)
            } else {
                0.0
            };
            let q = (clamped * 32_767.0).round() as i16;
            pcm.extend_from_slice(&q.to_le_bytes());
        }
        file.write_all(&pcm)?;
        Ok(sample_count)
    }

    fn push_sample(&mut self, sample: f32) {
        if self.ring.len() >= MAX_RING_SAMPLES {
            self.ring.pop_front();
        }
        self.ring.push_back(sample);
    }

    #[cfg(windows)]
    fn feed_realtime(&mut self, normalized: &[f32], channels: u32, sample_rate: u32) {
        if self.realtime.disabled || channels == 0 || channels > u16::MAX as u32 {
            return;
        }
        self.realtime
            .shared
            .push_samples(normalized, channels as u16, sample_rate);
        self.ensure_realtime();
    }

    #[cfg(windows)]
    fn ensure_realtime(&mut self) {
        if self.realtime.disabled {
            return;
        }
        let now = Instant::now();
        if !self.realtime.shared.can_open(now) {
            return;
        }
        if let Some(handle) = self.realtime.worker.take() {
            if !handle.is_finished() {
                self.realtime.worker = Some(handle);
                return;
            }
            let _ = handle.join();
        }
        if !self.realtime.shared.begin_open(now) {
            return;
        }
        let shared = std::sync::Arc::clone(&self.realtime.shared);
        match std::thread::Builder::new()
            .name("minidex-wasapi".to_string())
            .spawn(move || win_wasapi::run_render_thread(shared))
        {
            Ok(handle) => self.realtime.worker = Some(handle),
            Err(_) => self.realtime.shared.on_open_failed(now),
        }
    }
}

impl Drop for HostAudioOutput {
    fn drop(&mut self) {
        #[cfg(windows)]
        {
            self.realtime.shared.request_stop();
            if let Some(handle) = self.realtime.worker.take() {
                let _ = handle.join();
            }
        }
    }
}

#[cfg(windows)]
fn probe_winmm() -> bool {
    unsafe { libloading::Library::new("winmm.dll").is_ok() }
}

#[cfg(not(windows))]
fn probe_winmm() -> bool {
    false
}

// ---------------------------------------------------------------------------
// Windows WASAPI backend (dynamic COM vtable calls, no extra crates)
// ---------------------------------------------------------------------------

#[cfg(windows)]
mod win_wasapi {
    use super::*;
    use libloading::Library;
    use std::ffi::c_void;
    use std::ptr;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::{Arc, Condvar, Mutex};
    use std::time::{Duration, Instant};

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    impl Guid {
        const fn new(data1: u32, data2: u16, data3: u16, data4: [u8; 8]) -> Self {
            Self {
                data1,
                data2,
                data3,
                data4,
            }
        }
    }

    const CLSID_MM_DEVICE_ENUMERATOR: Guid =
        Guid::new(0xbcde0395, 0xe52f, 0x467c, [0x8e, 0x3d, 0xc4, 0x57, 0x92, 0x91, 0x69, 0x2e]);
    const IID_IMM_DEVICE_ENUMERATOR: Guid =
        Guid::new(0xa95664d2, 0x9614, 0x4f35, [0xa7, 0x46, 0xde, 0x8d, 0xb6, 0x36, 0x17, 0xe6]);
    const IID_IAUDIO_CLIENT: Guid =
        Guid::new(0x1cb9ad4c, 0xdbfa, 0x4c32, [0xb1, 0x78, 0xc2, 0xf5, 0x68, 0xa7, 0x03, 0xb2]);
    const IID_IAUDIO_RENDER_CLIENT: Guid =
        Guid::new(0xf294acfc, 0x3146, 0x4483, [0xa7, 0xbf, 0xad, 0xdc, 0xa7, 0xc2, 0x60, 0xe2]);

    const CLSCTX_ALL: u32 = 0x17;
    const RPC_E_CHANGED_MODE: i32 = 0x8001_0106u32 as i32;
    const AUDCLNT_SHAREMODE_SHARED: u32 = 0;
    const AUDCLNT_STREAMFLAGS_NONE: u32 = 0;
    const WASAPI_BUFFER_HNS: i64 = 1_000_000; // 100 ms

    type CoInitializeExFn = unsafe extern "system" fn(*mut c_void, u32) -> i32;
    type CoCreateInstanceFn = unsafe extern "system" fn(
        *const Guid,
        *mut c_void,
        u32,
        *const Guid,
        *mut *mut c_void,
    ) -> i32;
    type CoUninitializeFn = unsafe extern "system" fn();
    type CoTaskMemFreeFn = unsafe extern "system" fn(*mut c_void);

    struct Ole32 {
        _lib: Library,
        co_initialize_ex: CoInitializeExFn,
        co_create_instance: CoCreateInstanceFn,
        co_uninitialize: CoUninitializeFn,
        co_task_mem_free: CoTaskMemFreeFn,
    }

    impl Ole32 {
        fn load() -> Result<Self, String> {
            unsafe {
                let lib = Library::new("ole32.dll").map_err(|e| format!("ole32 load: {e}"))?;
                let co_initialize_ex = *lib
                    .get::<CoInitializeExFn>(b"CoInitializeEx\0")
                    .map_err(|e| format!("CoInitializeEx symbol: {e}"))?;
                let co_create_instance = *lib
                    .get::<CoCreateInstanceFn>(b"CoCreateInstance\0")
                    .map_err(|e| format!("CoCreateInstance symbol: {e}"))?;
                let co_uninitialize = *lib
                    .get::<CoUninitializeFn>(b"CoUninitialize\0")
                    .map_err(|e| format!("CoUninitialize symbol: {e}"))?;
                let co_task_mem_free = *lib
                    .get::<CoTaskMemFreeFn>(b"CoTaskMemFree\0")
                    .map_err(|e| format!("CoTaskMemFree symbol: {e}"))?;
                Ok(Self {
                    _lib: lib,
                    co_initialize_ex,
                    co_create_instance,
                    co_uninitialize,
                    co_task_mem_free,
                })
            }
        }
    }

    unsafe fn vtable_entry(ptr: *mut c_void, index: usize) -> *const c_void {
        let vtable = *(ptr as *const *const *const c_void);
        *vtable.add(index)
    }

    unsafe fn com_release(ptr: *mut c_void) {
        if ptr.is_null() {
            return;
        }
        let vtable = *(ptr as *const *const *const c_void);
        if vtable.is_null() {
            return;
        }
        let release: unsafe extern "system" fn(*mut c_void) -> u32 =
            std::mem::transmute(*vtable.add(2));
        release(ptr);
    }

    unsafe fn enumerator_get_default_endpoint(
        enumerator: *mut c_void,
        flow: u32,
        role: u32,
    ) -> Result<*mut c_void, i32> {
        type Fn = unsafe extern "system" fn(*mut c_void, u32, u32, *mut *mut c_void) -> i32;
        let f: Fn = std::mem::transmute(vtable_entry(enumerator, 4));
        let mut device: *mut c_void = ptr::null_mut();
        let hr = f(enumerator, flow, role, &mut device);
        if hr < 0 {
            Err(hr)
        } else if device.is_null() {
            Err(-1)
        } else {
            Ok(device)
        }
    }

    unsafe fn device_activate(device: *mut c_void, iid: *const Guid) -> Result<*mut c_void, i32> {
        type Fn = unsafe extern "system" fn(
            *mut c_void,
            *const Guid,
            u32,
            *mut c_void,
            *mut *mut c_void,
        ) -> i32;
        let f: Fn = std::mem::transmute(vtable_entry(device, 3));
        let mut iface: *mut c_void = ptr::null_mut();
        let hr = f(device, iid, CLSCTX_ALL, ptr::null_mut(), &mut iface);
        if hr < 0 {
            Err(hr)
        } else if iface.is_null() {
            Err(-1)
        } else {
            Ok(iface)
        }
    }

    unsafe fn audio_client_initialize(client: *mut c_void, format: *const c_void) -> i32 {
        type Fn = unsafe extern "system" fn(
            *mut c_void,
            u32,
            u32,
            i64,
            i64,
            *const c_void,
            *const Guid,
        ) -> i32;
        let f: Fn = std::mem::transmute(vtable_entry(client, 3));
        f(
            client,
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_NONE,
            WASAPI_BUFFER_HNS,
            0,
            format,
            ptr::null(),
        )
    }

    unsafe fn audio_client_get_buffer_size(client: *mut c_void) -> Result<u32, i32> {
        type Fn = unsafe extern "system" fn(*mut c_void, *mut u32) -> i32;
        let f: Fn = std::mem::transmute(vtable_entry(client, 4));
        let mut frames = 0u32;
        let hr = f(client, &mut frames);
        if hr < 0 {
            Err(hr)
        } else {
            Ok(frames)
        }
    }

    unsafe fn audio_client_get_mix_format(client: *mut c_void) -> Result<*mut c_void, i32> {
        type Fn = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32;
        let f: Fn = std::mem::transmute(vtable_entry(client, 8));
        let mut format: *mut c_void = ptr::null_mut();
        let hr = f(client, &mut format);
        if hr < 0 {
            Err(hr)
        } else if format.is_null() {
            Err(-1)
        } else {
            Ok(format)
        }
    }

    unsafe fn audio_client_get_current_padding(client: *mut c_void) -> Result<u32, i32> {
        type Fn = unsafe extern "system" fn(*mut c_void, *mut u32) -> i32;
        let f: Fn = std::mem::transmute(vtable_entry(client, 6));
        let mut padding = 0u32;
        let hr = f(client, &mut padding);
        if hr < 0 {
            Err(hr)
        } else {
            Ok(padding)
        }
    }

    unsafe fn audio_client_start(client: *mut c_void) -> i32 {
        type Fn = unsafe extern "system" fn(*mut c_void) -> i32;
        let f: Fn = std::mem::transmute(vtable_entry(client, 10));
        f(client)
    }

    unsafe fn audio_client_stop(client: *mut c_void) -> i32 {
        type Fn = unsafe extern "system" fn(*mut c_void) -> i32;
        let f: Fn = std::mem::transmute(vtable_entry(client, 11));
        f(client)
    }

    unsafe fn audio_client_get_service(
        client: *mut c_void,
        iid: *const Guid,
    ) -> Result<*mut c_void, i32> {
        type Fn = unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32;
        let f: Fn = std::mem::transmute(vtable_entry(client, 14));
        let mut service: *mut c_void = ptr::null_mut();
        let hr = f(client, iid, &mut service);
        if hr < 0 {
            Err(hr)
        } else if service.is_null() {
            Err(-1)
        } else {
            Ok(service)
        }
    }

    unsafe fn render_client_get_buffer(render: *mut c_void, frames: u32) -> Result<*mut u8, i32> {
        type Fn = unsafe extern "system" fn(*mut c_void, u32, *mut *mut u8) -> i32;
        let f: Fn = std::mem::transmute(vtable_entry(render, 3));
        let mut data: *mut u8 = ptr::null_mut();
        let hr = f(render, frames, &mut data);
        if hr < 0 {
            Err(hr)
        } else if data.is_null() {
            Err(-1)
        } else {
            Ok(data)
        }
    }

    unsafe fn render_client_release_buffer(render: *mut c_void, frames: u32, flags: u32) -> i32 {
        type Fn = unsafe extern "system" fn(*mut c_void, u32, u32) -> i32;
        let f: Fn = std::mem::transmute(vtable_entry(render, 4));
        f(render, frames, flags)
    }

    struct WasapiRender {
        ole: Option<Ole32>,
        com_initialized: bool,
        enumerator: *mut c_void,
        device: *mut c_void,
        client: *mut c_void,
        render: *mut c_void,
        format: DeviceFormat,
        buffer_frames: u32,
        started: bool,
    }

    impl WasapiRender {
        fn open() -> Result<Self, String> {
            let ole = Ole32::load()?;
            let hr = unsafe { (ole.co_initialize_ex)(ptr::null_mut(), 0) };
            if hr < 0 && hr != RPC_E_CHANGED_MODE {
                return Err(format!("CoInitializeEx failed: 0x{:08x}", hr as u32));
            }
            let mut render = Self {
                ole: Some(ole),
                com_initialized: hr >= 0,
                enumerator: ptr::null_mut(),
                device: ptr::null_mut(),
                client: ptr::null_mut(),
                render: ptr::null_mut(),
                format: DeviceFormat {
                    sample_rate: 0,
                    channels: 0,
                    format: PcmFormat::F32,
                    channel_mask: 0,
                },
                buffer_frames: 0,
                started: false,
            };
            if let Err(err) = render.open_inner() {
                render.close();
                return Err(err);
            }
            Ok(render)
        }

        fn open_inner(&mut self) -> Result<(), String> {
            let (co_create, co_task_free) = {
                let ole = self
                    .ole
                    .as_ref()
                    .ok_or_else(|| "ole32 not loaded".to_string())?;
                (ole.co_create_instance, ole.co_task_mem_free)
            };

            let enumerator = unsafe {
                let mut ptr_out: *mut c_void = ptr::null_mut();
                let hr = co_create(
                    &CLSID_MM_DEVICE_ENUMERATOR,
                    ptr::null_mut(),
                    CLSCTX_ALL,
                    &IID_IMM_DEVICE_ENUMERATOR,
                    &mut ptr_out,
                );
                if hr < 0 || ptr_out.is_null() {
                    return Err(format!(
                        "CoCreateInstance(MMDeviceEnumerator): 0x{:08x}",
                        hr as u32
                    ));
                }
                ptr_out
            };
            self.enumerator = enumerator;

            let device = unsafe {
                enumerator_get_default_endpoint(self.enumerator, 0, 0)
                    .map_err(|hr| format!("GetDefaultAudioEndpoint: 0x{:08x}", hr as u32))?
            };
            self.device = device;

            let client = unsafe {
                device_activate(self.device, &IID_IAUDIO_CLIENT).map_err(|hr| {
                    format!("IMMDevice::Activate(IAudioClient): 0x{:08x}", hr as u32)
                })?
            };
            self.client = client;

            let fmt_ptr = unsafe {
                audio_client_get_mix_format(self.client)
                    .map_err(|hr| format!("GetMixFormat: 0x{:08x}", hr as u32))?
            };

            let parsed = unsafe {
                let cb_size = ptr::read_unaligned((fmt_ptr as *const u8).add(16) as *const u16);
                let len = 18usize.saturating_add((cb_size as usize).min(512));
                let bytes = std::slice::from_raw_parts(fmt_ptr as *const u8, len);
                parse_wave_format(bytes)
            };

            let init_hr = unsafe { audio_client_initialize(self.client, fmt_ptr as *const c_void) };
            unsafe { co_task_free(fmt_ptr) };
            if init_hr < 0 {
                return Err(format!("IAudioClient::Initialize: 0x{:08x}", init_hr as u32));
            }
            let format = parsed.ok_or_else(|| "unsupported WASAPI mix format".to_string())?;

            let buffer_frames = unsafe {
                audio_client_get_buffer_size(self.client)
                    .map_err(|hr| format!("GetBufferSize: 0x{:08x}", hr as u32))?
            };
            if buffer_frames == 0 {
                return Err("GetBufferSize returned 0".to_string());
            }

            let render = unsafe {
                audio_client_get_service(self.client, &IID_IAUDIO_RENDER_CLIENT).map_err(|hr| {
                    format!(
                        "IAudioClient::GetService(IAudioRenderClient): 0x{:08x}",
                        hr as u32
                    )
                })?
            };
            self.render = render;

            let hr = unsafe { audio_client_start(self.client) };
            if hr < 0 {
                return Err(format!("IAudioClient::Start: 0x{:08x}", hr as u32));
            }
            self.started = true;
            self.format = format;
            self.buffer_frames = buffer_frames;
            Ok(())
        }

        fn current_padding(&self) -> Result<u32, i32> {
            unsafe { audio_client_get_current_padding(self.client) }
        }

        fn write_frames(&self, frames: u32, bytes: &[u8]) -> Result<(), i32> {
            if frames == 0 {
                return Ok(());
            }
            let expected = frames as usize * self.format.block_align();
            if bytes.len() < expected {
                return Err(-2);
            }
            let data = unsafe { render_client_get_buffer(self.render, frames)? };
            unsafe {
                ptr::copy_nonoverlapping(bytes.as_ptr(), data, expected);
            }
            let hr = unsafe { render_client_release_buffer(self.render, frames, 0) };
            if hr < 0 {
                Err(hr)
            } else {
                Ok(())
            }
        }

        fn close(&mut self) {
            unsafe {
                if self.started && !self.client.is_null() {
                    let _ = audio_client_stop(self.client);
                    self.started = false;
                }
                if !self.render.is_null() {
                    com_release(self.render);
                    self.render = ptr::null_mut();
                }
                if !self.client.is_null() {
                    com_release(self.client);
                    self.client = ptr::null_mut();
                }
                if !self.device.is_null() {
                    com_release(self.device);
                    self.device = ptr::null_mut();
                }
                if !self.enumerator.is_null() {
                    com_release(self.enumerator);
                    self.enumerator = ptr::null_mut();
                }
                if self.com_initialized {
                    if let Some(ole) = self.ole.as_ref() {
                        (ole.co_uninitialize)();
                    }
                    self.com_initialized = false;
                }
            }
            self.ole = None;
        }
    }

    impl Drop for WasapiRender {
        fn drop(&mut self) {
            self.close();
        }
    }

    pub struct SharedPlayback {
        queue: Mutex<PcmQueue>,
        signal: Condvar,
        stop: AtomicBool,
        state: Mutex<BackendStateMachine>,
        frames_rendered: AtomicU64,
    }

    impl SharedPlayback {
        fn new(capacity_samples: usize) -> Self {
            Self {
                queue: Mutex::new(PcmQueue::new(capacity_samples)),
                signal: Condvar::new(),
                stop: AtomicBool::new(false),
                state: Mutex::new(BackendStateMachine::new()),
                frames_rendered: AtomicU64::new(0),
            }
        }

        pub fn push_samples(&self, samples: &[f32], channels: u16, sample_rate: u32) {
            if let Ok(mut queue) = self.queue.lock() {
                queue.push(samples, channels, sample_rate);
            }
            self.signal.notify_all();
        }

        fn pop_source(&self, max_frames: usize) -> Option<(Vec<f32>, u16, u32)> {
            let mut queue = self.queue.lock().ok()?;
            let (rate, channels) = queue.format()?;
            let samples = queue.pop_up_to(max_frames);
            if samples.is_empty() {
                None
            } else {
                Some((samples, channels, rate))
            }
        }

        fn current_source_format(&self) -> Option<(u32, u16)> {
            self.queue.lock().ok().and_then(|q| q.format())
        }

        pub fn backend_state(&self) -> BackendState {
            self.state
                .lock()
                .map(|s| s.state())
                .unwrap_or(BackendState::Fallback)
        }

        pub fn can_open(&self, now: Instant) -> bool {
            self.state
                .lock()
                .map(|s| s.can_open(now))
                .unwrap_or(false)
        }

        pub fn begin_open(&self, now: Instant) -> bool {
            match self.state.lock() {
                Ok(mut state) => state.on_open_started(now),
                Err(_) => false,
            }
        }

        fn on_open_succeeded(&self) {
            if let Ok(mut state) = self.state.lock() {
                state.on_open_succeeded();
            }
        }

        pub fn on_open_failed(&self, now: Instant) {
            if let Ok(mut state) = self.state.lock() {
                state.on_open_failed(now);
            }
        }

        fn on_device_lost(&self, now: Instant) {
            if let Ok(mut state) = self.state.lock() {
                state.on_device_lost(now);
            }
        }

        pub fn request_stop(&self) {
            self.stop.store(true, Ordering::SeqCst);
            if let Ok(mut state) = self.state.lock() {
                state.on_stop();
            }
            self.signal.notify_all();
        }

        fn is_stop_requested(&self) -> bool {
            self.stop.load(Ordering::SeqCst)
        }

        fn add_frames_rendered(&self, frames: u64) {
            self.frames_rendered.fetch_add(frames, Ordering::Relaxed);
        }

        pub fn frames_rendered(&self) -> u64 {
            self.frames_rendered.load(Ordering::Relaxed)
        }

        fn wait_for_change(&self, timeout: Duration) {
            if let Ok(queue) = self.queue.lock() {
                if let Ok((guard, _)) = self.signal.wait_timeout(queue, timeout) {
                    drop(guard);
                }
            }
        }
    }

    pub struct RealtimeOutput {
        pub shared: Arc<SharedPlayback>,
        pub worker: Option<std::thread::JoinHandle<()>>,
        pub disabled: bool,
    }

    impl RealtimeOutput {
        pub fn new() -> Self {
            let disabled = std::env::var_os("MINIDEX_DISABLE_WASAPI").is_some();
            Self {
                shared: Arc::new(SharedPlayback::new(MAX_PLAYBACK_SAMPLES)),
                worker: None,
                disabled,
            }
        }
    }

    pub fn run_render_thread(shared: Arc<SharedPlayback>) {
        match WasapiRender::open() {
            Ok(backend) => {
                shared.on_open_succeeded();
                render_loop(&shared, backend);
            }
            Err(_) => {
                shared.on_open_failed(Instant::now());
            }
        }
    }

    fn render_loop(shared: &Arc<SharedPlayback>, backend: WasapiRender) {
        let dst = backend.format;
        let dst_channels = dst.channels as usize;
        let mut converter = PcmConverter::new(dst);
        let mut staged: Vec<f32> = Vec::new();
        let mut raw: Vec<f32> = Vec::new();
        let mut encoded: Vec<u8> = Vec::new();

        while !shared.is_stop_requested() {
            let padding = match backend.current_padding() {
                Ok(padding) => padding,
                Err(_) => {
                    shared.on_device_lost(Instant::now());
                    return;
                }
            };
            let writable = frames_writable(backend.buffer_frames, padding);
            if writable > 0 {
                let staged_frames = staged.len() / dst_channels;
                if staged_frames < writable as usize {
                    let need_out = writable as usize - staged_frames;
                    if let Some((rate, _channels)) = shared.current_source_format() {
                        let need_src = ((need_out as f64) * rate as f64 / dst.sample_rate as f64)
                            .ceil() as usize
                            + 2;
                        if let Some((samples, ch, srate)) = shared.pop_source(need_src) {
                            converter.set_source(srate, ch);
                            converter.convert(&samples, &mut staged);
                        }
                    }
                }
                let available = (staged.len() / dst_channels).min(writable as usize);
                if available > 0 {
                    let n_samples = available * dst_channels;
                    raw.clear();
                    raw.extend(staged.drain(..n_samples));
                    encoded.clear();
                    encode_pcm(&raw, dst.format, &mut encoded);
                    if backend.write_frames(available as u32, &encoded).is_err() {
                        shared.on_device_lost(Instant::now());
                        return;
                    }
                    shared.add_frames_rendered(available as u64);
                    shared.wait_for_change(pacing_delay(
                        available as u32,
                        dst.sample_rate,
                        backend.buffer_frames,
                    ));
                    continue;
                }
            }
            shared.wait_for_change(idle_wait_delay(backend.buffer_frames, dst.sample_rate));
        }
    }
}
