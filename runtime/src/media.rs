// SPDX-License-Identifier: GPL-3.0-or-later
//! M7.1 media primitives: host-backed `MediaPlayer` / `AudioTrack` state
//! machines, a PCM WAV parser/decoder, and a small software mixer.
//!
//! Everything is synchronous and callback-free: callers drive playback time
//! through `advance_playback` and poll `take_prepared_event` /
//! `take_completion_event` to dispatch Java listener callbacks from native
//! hooks.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, OnceLock};

pub const AUDIO_FORMAT_INVALID: i32 = 0;
pub const AUDIO_FORMAT_DEFAULT: i32 = 1;
pub const AUDIO_FORMAT_PCM_16BIT: i32 = 2;

pub const CHANNEL_OUT_MONO: i32 = 0x4;
pub const CHANNEL_OUT_STEREO: i32 = 0xC;

pub const MODE_STATIC: i32 = 0;
pub const MODE_STREAM: i32 = 1;

const MIN_SAMPLE_RATE: u32 = 4_000;
const MAX_SAMPLE_RATE: u32 = 192_000;
const MAX_GAIN: f32 = 16.0;

fn le_u16(bytes: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([bytes[off], bytes[off + 1]])
}

fn le_u32(bytes: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
}

fn clamp_i16(value: f32) -> i16 {
    value.round().clamp(i16::MIN as f32, i16::MAX as f32) as i16
}

fn validate_gain(gain: f32) -> Result<f32, String> {
    if !gain.is_finite() || gain < 0.0 || gain > MAX_GAIN {
        return Err(format!("media: invalid gain {gain}"));
    }
    Ok(gain)
}

fn validate_volume(volume: f32) -> Result<f32, String> {
    if !volume.is_finite() || !(0.0..=1.0).contains(&volume) {
        return Err(format!("media: invalid volume {volume}"));
    }
    Ok(volume)
}

fn validate_sample_rate(sample_rate: u32, what: &str) -> Result<u32, String> {
    if !(MIN_SAMPLE_RATE..=MAX_SAMPLE_RATE).contains(&sample_rate) {
        return Err(format!("{what}: invalid sample rate {sample_rate}"));
    }
    Ok(sample_rate)
}

fn channels_for_mask(channel_mask: i32, what: &str) -> Result<u16, String> {
    match channel_mask {
        CHANNEL_OUT_MONO => Ok(1),
        CHANNEL_OUT_STEREO => Ok(2),
        _ => Err(format!("{what}: unsupported channel mask 0x{channel_mask:x}")),
    }
}

// ---------------------------------------------------------------------------
// WAV parsing / decoding
// ---------------------------------------------------------------------------

/// Metadata for a PCM16 RIFF/WAVE stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WavInfo {
    pub sample_rate: u32,
    pub channels: u16,
    pub bits_per_sample: u16,
    pub data_offset: usize,
    pub data_len: usize,
    pub frame_count: u64,
}

impl WavInfo {
    pub fn block_align(&self) -> usize {
        self.channels as usize * (self.bits_per_sample as usize / 8)
    }

    pub fn sample_count(&self) -> u64 {
        self.frame_count * self.channels as u64
    }

    pub fn duration_ms(&self) -> u64 {
        self.frame_count * 1000 / self.sample_rate as u64
    }
}

/// Parse a RIFF/WAVE header, requiring 16-bit PCM mono or stereo.
pub fn parse_wav(bytes: &[u8]) -> Result<WavInfo, String> {
    if bytes.len() < 12 {
        return Err("wav: truncated header".to_string());
    }
    if &bytes[0..4] != b"RIFF" {
        return Err("wav: missing RIFF header".to_string());
    }
    if &bytes[8..12] != b"WAVE" {
        return Err("wav: missing WAVE form type".to_string());
    }

    let mut fmt: Option<(u16, u32, u16, u16)> = None;
    let mut data: Option<(usize, usize)> = None;
    let mut off = 12usize;
    while off + 8 <= bytes.len() {
        let id = [bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]];
        let size = le_u32(bytes, off + 4) as usize;
        let body = off + 8;
        let end = body
            .checked_add(size)
            .ok_or_else(|| "wav: chunk size overflow".to_string())?;
        if end > bytes.len() {
            return Err(format!(
                "wav: truncated {} chunk",
                String::from_utf8_lossy(&id)
            ));
        }
        match &id {
            b"fmt " => {
                if size < 16 {
                    return Err("wav: fmt chunk too small".to_string());
                }
                let mut format = le_u16(bytes, body);
                let channels = le_u16(bytes, body + 2);
                let sample_rate = le_u32(bytes, body + 4);
                let _byte_rate = le_u32(bytes, body + 8);
                let block_align = le_u16(bytes, body + 12);
                let bits = le_u16(bytes, body + 14);
                if format == 0xFFFE {
                    if size < 40 {
                        return Err("wav: extensible fmt chunk too small".to_string());
                    }
                    format = le_u16(bytes, body + 24);
                }
                if format != 1 {
                    return Err(format!("wav: unsupported audio format {format}"));
                }
                if channels != 1 && channels != 2 {
                    return Err(format!("wav: unsupported channel count {channels}"));
                }
                if bits != 16 {
                    return Err(format!("wav: unsupported bits per sample {bits}"));
                }
                validate_sample_rate(sample_rate, "wav")?;
                let expected_align = channels * 2;
                if block_align != expected_align {
                    return Err(format!("wav: unexpected block align {block_align}"));
                }
                fmt = Some((channels, sample_rate, bits, block_align));
            }
            b"data" => {
                data = Some((body, size));
                if fmt.is_some() {
                    break;
                }
            }
            _ => {}
        }
        let next = end + (size & 1);
        if next <= off {
            return Err("wav: malformed chunk".to_string());
        }
        off = next;
    }

    let (channels, sample_rate, bits, block_align) =
        fmt.ok_or_else(|| "wav: missing fmt chunk".to_string())?;
    let (data_offset, mut data_len) =
        data.ok_or_else(|| "wav: missing data chunk".to_string())?;
    let block = block_align as usize;
    data_len -= data_len % block;
    Ok(WavInfo {
        sample_rate,
        channels,
        bits_per_sample: bits,
        data_offset,
        data_len,
        frame_count: (data_len / block) as u64,
    })
}

fn decode_info_samples(bytes: &[u8], info: &WavInfo) -> Vec<i16> {
    let count = info.sample_count() as usize;
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let b = info.data_offset + i * 2;
        out.push(i16::from_le_bytes([bytes[b], bytes[b + 1]]));
    }
    out
}

/// Parse and fully decode a PCM16 WAV stream into interleaved samples.
pub fn decode_wav(bytes: &[u8]) -> Result<(WavInfo, Vec<i16>), String> {
    let info = parse_wav(bytes)?;
    let samples = decode_info_samples(bytes, &info);
    Ok((info, samples))
}

/// Borrowed WAV stream with random frame access.
#[derive(Debug, Clone)]
pub struct WavDecoder<'a> {
    bytes: &'a [u8],
    info: WavInfo,
}

impl<'a> WavDecoder<'a> {
    pub fn new(bytes: &'a [u8]) -> Result<Self, String> {
        let info = parse_wav(bytes)?;
        Ok(Self { bytes, info })
    }

    pub fn info(&self) -> &WavInfo {
        &self.info
    }

    pub fn samples(&self) -> Vec<i16> {
        decode_info_samples(self.bytes, &self.info)
    }

    pub fn sample_at(&self, frame: usize, channel: usize) -> Result<i16, String> {
        if frame >= self.info.frame_count as usize {
            return Err(format!("wav: frame {frame} out of bounds"));
        }
        if channel >= self.info.channels as usize {
            return Err(format!("wav: channel {channel} out of bounds"));
        }
        let b = self.info.data_offset + (frame * self.info.channels as usize + channel) * 2;
        Ok(i16::from_le_bytes([self.bytes[b], self.bytes[b + 1]]))
    }

    pub fn frames(&self, start_frame: usize, count: usize) -> Result<Vec<i16>, String> {
        let total = self.info.frame_count as usize;
        let end = start_frame
            .checked_add(count)
            .ok_or_else(|| "wav: frame range overflow".to_string())?;
        if end > total {
            return Err(format!(
                "wav: frame range {start_frame}..{end} out of bounds ({total} frames)"
            ));
        }
        let ch = self.info.channels as usize;
        let mut out = Vec::with_capacity(count * ch);
        for idx in (start_frame * ch)..(end * ch) {
            let b = self.info.data_offset + idx * 2;
            out.push(i16::from_le_bytes([self.bytes[b], self.bytes[b + 1]]));
        }
        Ok(out)
    }

    pub fn resampled(&self, target_rate: u32) -> Result<Vec<i16>, String> {
        resample_pcm(
            &self.samples(),
            self.info.channels,
            self.info.sample_rate,
            target_rate,
        )
    }
}

// ---------------------------------------------------------------------------
// Resampling, gain, channel conversion, mixing
// ---------------------------------------------------------------------------

/// Linear-interpolation resampler for interleaved 16-bit PCM.
pub fn resample_pcm(
    samples: &[i16],
    channels: u16,
    src_rate: u32,
    dst_rate: u32,
) -> Result<Vec<i16>, String> {
    let ch = match channels {
        1 | 2 => channels as usize,
        _ => return Err(format!("media: unsupported channel count {channels}")),
    };
    validate_sample_rate(src_rate, "resample")?;
    validate_sample_rate(dst_rate, "resample")?;
    if src_rate == dst_rate {
        return Ok(samples.to_vec());
    }
    let frames = samples.len() / ch;
    if frames == 0 {
        return Ok(Vec::new());
    }
    let out_frames = ((frames as u64 * dst_rate as u64 + src_rate as u64 / 2) / src_rate as u64)
        .max(1) as usize;
    let mut out = Vec::with_capacity(out_frames * ch);
    for i in 0..out_frames {
        let src_pos = i as f64 * src_rate as f64 / dst_rate as f64;
        let i0 = (src_pos.floor() as usize).min(frames - 1);
        let i1 = (i0 + 1).min(frames - 1);
        let frac = src_pos - i0 as f64;
        for c in 0..ch {
            let a = samples[i0 * ch + c] as f64;
            let b = samples[i1 * ch + c] as f64;
            out.push(clamp_i16((a + (b - a) * frac) as f32));
        }
    }
    Ok(out)
}

/// Scale interleaved samples by a non-negative gain, saturating to i16.
pub fn apply_volume(samples: &[i16], volume: f32) -> Result<Vec<i16>, String> {
    let gain = validate_gain(volume)?;
    Ok(samples
        .iter()
        .map(|&s| clamp_i16(s as f32 * gain))
        .collect())
}

fn convert_channels(samples: &[i16], src: u16, dst: u16) -> Vec<i16> {
    if src == dst {
        return samples.to_vec();
    }
    let src_ch = src as usize;
    let frames = samples.len() / src_ch;
    let mut out = Vec::with_capacity(frames * dst as usize);
    match (src, dst) {
        (1, 2) => {
            for &s in &samples[..frames] {
                out.push(s);
                out.push(s);
            }
        }
        (2, 1) => {
            for f in 0..frames {
                let l = samples[f * 2] as i32;
                let r = samples[f * 2 + 1] as i32;
                out.push(((l + r) / 2) as i16);
            }
        }
        _ => {}
    }
    out
}

/// Small interleaved PCM16 mixing buffer at a fixed sample rate / channel count.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MixerBuffer {
    sample_rate: u32,
    channels: u16,
    samples: Vec<i16>,
}

impl MixerBuffer {
    pub fn new(sample_rate: u32, channels: u16) -> Result<Self, String> {
        validate_sample_rate(sample_rate, "mixer")?;
        if channels != 1 && channels != 2 {
            return Err(format!("mixer: unsupported channel count {channels}"));
        }
        Ok(Self {
            sample_rate,
            channels,
            samples: Vec::new(),
        })
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn channels(&self) -> u16 {
        self.channels
    }

    pub fn samples(&self) -> &[i16] {
        &self.samples
    }

    pub fn frame_count(&self) -> usize {
        self.samples.len() / self.channels as usize
    }

    pub fn duration_ms(&self) -> u64 {
        self.frame_count() as u64 * 1000 / self.sample_rate as u64
    }

    pub fn clear(&mut self) {
        self.samples.clear();
    }

    /// Decode a WAV stream, resample/convert it to this buffer's format, and
    /// mix it in at frame 0. Returns the number of frames mixed.
    pub fn mix_wav(&mut self, wav_bytes: &[u8], volume: f32) -> Result<usize, String> {
        self.mix_wav_at(wav_bytes, volume, 0)
    }

    pub fn mix_wav_at(
        &mut self,
        wav_bytes: &[u8],
        volume: f32,
        offset_frames: usize,
    ) -> Result<usize, String> {
        let (info, samples) = decode_wav(wav_bytes)?;
        self.mix_pcm_at(
            &samples,
            info.channels,
            info.sample_rate,
            volume,
            offset_frames,
        )
    }

    pub fn mix_pcm_at(
        &mut self,
        samples: &[i16],
        src_channels: u16,
        src_rate: u32,
        volume: f32,
        offset_frames: usize,
    ) -> Result<usize, String> {
        let gain = validate_gain(volume)?;
        let resampled = resample_pcm(samples, src_channels, src_rate, self.sample_rate)?;
        let converted = convert_channels(&resampled, src_channels, self.channels);
        let ch = self.channels as usize;
        let frames = converted.len() / ch;
        let start = offset_frames
            .checked_mul(ch)
            .ok_or_else(|| "mixer: offset overflow".to_string())?;
        let end = start
            .checked_add(converted.len())
            .ok_or_else(|| "mixer: mix length overflow".to_string())?;
        if end > self.samples.len() {
            self.samples.resize(end, 0);
        }
        for (i, &s) in converted.iter().enumerate() {
            let dst = start + i;
            let sum = self.samples[dst] as f32 + s as f32 * gain;
            self.samples[dst] = clamp_i16(sum);
        }
        Ok(frames)
    }
}

// ---------------------------------------------------------------------------
// MediaMetadata
// ---------------------------------------------------------------------------

/// Minimal tag container mirroring the `MediaMetadata` fields used by the
/// framework stubs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MediaMetadata {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub composer: Option<String>,
    pub duration_ms: Option<u64>,
    pub track_number: Option<u32>,
    pub year: Option<u32>,
}

impl MediaMetadata {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_wav(bytes: &[u8]) -> Result<Self, String> {
        let info = parse_wav(bytes)?;
        Ok(Self {
            duration_ms: Some(info.duration_ms()),
            ..Self::default()
        })
    }

    pub fn with_title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn with_artist(mut self, artist: impl Into<String>) -> Self {
        self.artist = Some(artist.into());
        self
    }

    pub fn with_album(mut self, album: impl Into<String>) -> Self {
        self.album = Some(album.into());
        self
    }

    pub fn with_album_artist(mut self, album_artist: impl Into<String>) -> Self {
        self.album_artist = Some(album_artist.into());
        self
    }

    pub fn with_composer(mut self, composer: impl Into<String>) -> Self {
        self.composer = Some(composer.into());
        self
    }

    pub fn with_track_number(mut self, track_number: u32) -> Self {
        self.track_number = Some(track_number);
        self
    }

    pub fn with_year(mut self, year: u32) -> Self {
        self.year = Some(year);
        self
    }
}

// ---------------------------------------------------------------------------
// MediaPlayer
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaPlayerState {
    Idle,
    Initialized,
    Prepared,
    Started,
    Paused,
    Stopped,
    PlaybackCompleted,
    Error,
    Released,
}

/// Host-backed `android.media.MediaPlayer` state machine for PCM16 WAV data.
#[derive(Debug)]
pub struct MediaPlayer {
    state: MediaPlayerState,
    source: Option<Vec<u8>>,
    info: Option<WavInfo>,
    samples: Vec<i16>,
    duration_ms: u64,
    position_ms: u64,
    volume: f32,
    prepared_event: bool,
    completion_event: bool,
    last_error: Option<String>,
}

impl Default for MediaPlayer {
    fn default() -> Self {
        Self::new()
    }
}

impl MediaPlayer {
    pub fn new() -> Self {
        Self {
            state: MediaPlayerState::Idle,
            source: None,
            info: None,
            samples: Vec::new(),
            duration_ms: 0,
            position_ms: 0,
            volume: 1.0,
            prepared_event: false,
            completion_event: false,
            last_error: None,
        }
    }

    pub fn state(&self) -> MediaPlayerState {
        self.state
    }

    pub fn is_playing(&self) -> bool {
        self.state == MediaPlayerState::Started
    }

    pub fn wav_info(&self) -> Option<&WavInfo> {
        self.info.as_ref()
    }

    pub fn samples(&self) -> &[i16] {
        &self.samples
    }

    pub fn volume(&self) -> f32 {
        self.volume
    }

    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    fn check_not_released(&self) -> Result<(), String> {
        if self.state == MediaPlayerState::Released {
            Err("mediaplayer: released".to_string())
        } else {
            Ok(())
        }
    }

    fn has_prepared_data(&self) -> bool {
        matches!(
            self.state,
            MediaPlayerState::Prepared
                | MediaPlayerState::Started
                | MediaPlayerState::Paused
                | MediaPlayerState::Stopped
                | MediaPlayerState::PlaybackCompleted
        )
    }

    fn invalid(&self, action: &str) -> String {
        format!("mediaplayer: {action} invalid in state {:?}", self.state)
    }

    fn clear_prepared(&mut self) {
        self.info = None;
        self.samples.clear();
        self.duration_ms = 0;
        self.position_ms = 0;
        self.prepared_event = false;
        self.completion_event = false;
    }

    /// Idle/Error -> Initialized. Only the source bytes are stored; decoding
    /// happens in `prepare` / `prepare_async`.
    pub fn set_data_source(&mut self, data: Vec<u8>) -> Result<(), String> {
        self.check_not_released()?;
        if self.state != MediaPlayerState::Idle && self.state != MediaPlayerState::Error {
            return Err(self.invalid("setDataSource"));
        }
        self.source = Some(data);
        self.clear_prepared();
        self.last_error = None;
        self.state = MediaPlayerState::Initialized;
        Ok(())
    }

    pub fn set_data_source_slice(&mut self, data: &[u8]) -> Result<(), String> {
        self.set_data_source(data.to_vec())
    }

    pub fn set_data_source_path(&mut self, path: &str) -> Result<(), String> {
        let data = std::fs::read(path).map_err(|e| format!("mediaplayer: {path}: {e}"))?;
        self.set_data_source(data)
    }

    fn prepare_internal(&mut self, async_event: bool) -> Result<(), String> {
        self.check_not_released()?;
        if self.state != MediaPlayerState::Initialized && self.state != MediaPlayerState::Stopped {
            return Err(self.invalid("prepare"));
        }
        let Some(source) = self.source.take() else {
            let msg = "mediaplayer: no data source".to_string();
            self.state = MediaPlayerState::Error;
            self.last_error = Some(msg.clone());
            return Err(msg);
        };
        let decoded = decode_wav(&source);
        self.source = Some(source);
        match decoded {
            Ok((info, samples)) => {
                self.duration_ms = info.duration_ms();
                self.info = Some(info);
                self.samples = samples;
                self.position_ms = 0;
                self.prepared_event = async_event;
                self.completion_event = false;
                self.last_error = None;
                self.state = MediaPlayerState::Prepared;
                Ok(())
            }
            Err(err) => {
                self.state = MediaPlayerState::Error;
                self.last_error = Some(err.clone());
                self.prepared_event = false;
                Err(err)
            }
        }
    }

    /// Initialized/Stopped -> Prepared. Decodes the WAV synchronously.
    pub fn prepare(&mut self) -> Result<(), String> {
        self.prepare_internal(false)
    }

    /// Like `prepare`, but records an OnPrepared event for the caller to pick
    /// up with `take_prepared_event`.
    pub fn prepare_async(&mut self) -> Result<(), String> {
        self.prepare_internal(true)
    }

    pub fn take_prepared_event(&mut self) -> bool {
        std::mem::take(&mut self.prepared_event)
    }

    pub fn take_completion_event(&mut self) -> bool {
        std::mem::take(&mut self.completion_event)
    }

    pub fn start(&mut self) -> Result<(), String> {
        self.check_not_released()?;
        match self.state {
            MediaPlayerState::Prepared | MediaPlayerState::Paused => {
                self.state = MediaPlayerState::Started;
                self.completion_event = false;
                Ok(())
            }
            MediaPlayerState::PlaybackCompleted => {
                self.position_ms = 0;
                self.state = MediaPlayerState::Started;
                self.completion_event = false;
                Ok(())
            }
            _ => Err(self.invalid("start")),
        }
    }

    pub fn pause(&mut self) -> Result<(), String> {
        self.check_not_released()?;
        if self.state != MediaPlayerState::Started {
            return Err(self.invalid("pause"));
        }
        self.state = MediaPlayerState::Paused;
        Ok(())
    }

    pub fn stop(&mut self) -> Result<(), String> {
        self.check_not_released()?;
        match self.state {
            MediaPlayerState::Prepared
            | MediaPlayerState::Started
            | MediaPlayerState::Paused
            | MediaPlayerState::PlaybackCompleted => {
                self.position_ms = 0;
                self.state = MediaPlayerState::Stopped;
                Ok(())
            }
            _ => Err(self.invalid("stop")),
        }
    }

    /// Seek to `ms`, clamped to the duration. Seeking to the end while started
    /// transitions to `PlaybackCompleted` and raises the completion event.
    pub fn seek_to(&mut self, ms: u64) -> Result<(), String> {
        self.check_not_released()?;
        match self.state {
            MediaPlayerState::Prepared
            | MediaPlayerState::Started
            | MediaPlayerState::Paused
            | MediaPlayerState::PlaybackCompleted => {
                let target = ms.min(self.duration_ms);
                self.position_ms = target;
                if self.state == MediaPlayerState::Started && target >= self.duration_ms {
                    self.state = MediaPlayerState::PlaybackCompleted;
                    self.completion_event = true;
                }
                Ok(())
            }
            _ => Err(self.invalid("seekTo")),
        }
    }

    pub fn get_duration(&self) -> Result<u64, String> {
        self.check_not_released()?;
        if !self.has_prepared_data() {
            return Err(self.invalid("getDuration"));
        }
        Ok(self.duration_ms)
    }

    pub fn get_current_position(&self) -> Result<u64, String> {
        self.check_not_released()?;
        if !self.has_prepared_data() {
            return Err(self.invalid("getCurrentPosition"));
        }
        Ok(self.position_ms)
    }

    /// Advance playback by `delta_ms` while started. Returns the new position.
    pub fn advance_playback(&mut self, delta_ms: u64) -> Result<u64, String> {
        self.check_not_released()?;
        if self.state != MediaPlayerState::Started {
            return Err(self.invalid("advancePlayback"));
        }
        let target = self.position_ms.saturating_add(delta_ms);
        self.position_ms = target.min(self.duration_ms);
        if self.position_ms >= self.duration_ms {
            self.state = MediaPlayerState::PlaybackCompleted;
            self.completion_event = true;
        }
        Ok(self.position_ms)
    }

    pub fn set_volume(&mut self, volume: f32) -> Result<(), String> {
        self.check_not_released()?;
        self.volume = validate_volume(volume)?;
        Ok(())
    }

    /// Decode/resample the prepared track into a mixer buffer at frame 0.
    pub fn mix_into(&mut self, mixer: &mut MixerBuffer) -> Result<usize, String> {
        self.check_not_released()?;
        if !self.has_prepared_data() {
            return Err(self.invalid("mixInto"));
        }
        let info = self.info.ok_or_else(|| self.invalid("mixInto"))?;
        mixer.mix_pcm_at(&self.samples, info.channels, info.sample_rate, self.volume, 0)
    }

    /// Any state except Released -> Idle, dropping source and prepared data.
    pub fn reset(&mut self) -> Result<(), String> {
        self.check_not_released()?;
        self.state = MediaPlayerState::Idle;
        self.source = None;
        self.clear_prepared();
        self.volume = 1.0;
        self.last_error = None;
        Ok(())
    }

    pub fn release(&mut self) -> Result<(), String> {
        self.state = MediaPlayerState::Released;
        self.source = None;
        self.clear_prepared();
        self.volume = 1.0;
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// AudioTrack
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioTrackMode {
    Static,
    Stream,
}

impl AudioTrackMode {
    pub fn from_android(mode: i32) -> Option<Self> {
        match mode {
            MODE_STATIC => Some(AudioTrackMode::Static),
            MODE_STREAM => Some(AudioTrackMode::Stream),
            _ => None,
        }
    }

    pub fn android_value(self) -> i32 {
        match self {
            AudioTrackMode::Static => MODE_STATIC,
            AudioTrackMode::Stream => MODE_STREAM,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioTrackPlayState {
    Stopped,
    Playing,
    Paused,
    Released,
}

/// Host-backed `android.media.AudioTrack` with a PCM16 software queue.
#[derive(Debug)]
pub struct AudioTrack {
    sample_rate: u32,
    channels: u16,
    channel_mask: i32,
    audio_format: i32,
    mode: AudioTrackMode,
    buffer_size_bytes: usize,
    pcm: Vec<u8>,
    frames_written: u64,
    frames_played: u64,
    play_state: AudioTrackPlayState,
}

impl AudioTrack {
    pub fn new(
        sample_rate: u32,
        channel_mask: i32,
        audio_format: i32,
        mode: i32,
        buffer_size_bytes: usize,
    ) -> Result<Self, String> {
        if audio_format != AUDIO_FORMAT_PCM_16BIT {
            return Err(format!(
                "audiotrack: unsupported audio format {audio_format}"
            ));
        }
        let channels = channels_for_mask(channel_mask, "audiotrack")?;
        validate_sample_rate(sample_rate, "audiotrack")?;
        let mode = AudioTrackMode::from_android(mode)
            .ok_or_else(|| format!("audiotrack: invalid mode {mode}"))?;
        if buffer_size_bytes == 0 {
            return Err("audiotrack: buffer size must be positive".to_string());
        }
        let frame_size = channels as usize * 2;
        if buffer_size_bytes % frame_size != 0 {
            return Err(format!(
                "audiotrack: buffer size {buffer_size_bytes} is not a multiple of frame size {frame_size}"
            ));
        }
        Ok(Self {
            sample_rate,
            channels,
            channel_mask,
            audio_format,
            mode,
            buffer_size_bytes,
            pcm: Vec::new(),
            frames_written: 0,
            frames_played: 0,
            play_state: AudioTrackPlayState::Stopped,
        })
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn channel_count(&self) -> u16 {
        self.channels
    }

    pub fn channel_mask(&self) -> i32 {
        self.channel_mask
    }

    pub fn audio_format(&self) -> i32 {
        self.audio_format
    }

    pub fn mode(&self) -> AudioTrackMode {
        self.mode
    }

    pub fn buffer_size_bytes(&self) -> usize {
        self.buffer_size_bytes
    }

    pub fn frame_size(&self) -> usize {
        self.channels as usize * 2
    }

    pub fn state(&self) -> AudioTrackPlayState {
        self.play_state
    }

    pub fn is_playing(&self) -> bool {
        self.play_state == AudioTrackPlayState::Playing
    }

    pub fn is_released(&self) -> bool {
        self.play_state == AudioTrackPlayState::Released
    }

    fn check_not_released(&self) -> Result<(), String> {
        if self.play_state == AudioTrackPlayState::Released {
            Err("audiotrack: released".to_string())
        } else {
            Ok(())
        }
    }

    /// Append PCM16 bytes. Byte count must be frame-aligned; static tracks may
    /// not exceed their declared buffer size.
    pub fn write(&mut self, data: &[u8]) -> Result<usize, String> {
        self.check_not_released()?;
        let frame_size = self.frame_size();
        if data.len() % frame_size != 0 {
            return Err(format!(
                "audiotrack: byte count {} is not a multiple of frame size {frame_size}",
                data.len()
            ));
        }
        if self.mode == AudioTrackMode::Static
            && self.pcm.len() + data.len() > self.buffer_size_bytes
        {
            return Err(format!(
                "audiotrack: static buffer overflow ({} + {} > {})",
                self.pcm.len(),
                data.len(),
                self.buffer_size_bytes
            ));
        }
        self.pcm.extend_from_slice(data);
        self.frames_written += (data.len() / frame_size) as u64;
        Ok(data.len())
    }

    /// Append interleaved 16-bit samples. Returns the number of frames written.
    pub fn write_samples(&mut self, samples: &[i16]) -> Result<usize, String> {
        self.check_not_released()?;
        let ch = self.channels as usize;
        if samples.len() % ch != 0 {
            return Err(format!(
                "audiotrack: sample count {} is not a multiple of channel count {ch}",
                samples.len()
            ));
        }
        let mut bytes = Vec::with_capacity(samples.len() * 2);
        for &s in samples {
            bytes.extend_from_slice(&s.to_le_bytes());
        }
        self.write(&bytes)?;
        Ok(samples.len() / ch)
    }

    fn write_pcm(
        &mut self,
        samples: &[i16],
        src_channels: u16,
        src_rate: u32,
        volume: f32,
    ) -> Result<usize, String> {
        self.check_not_released()?;
        let gain = validate_gain(volume)?;
        let resampled = resample_pcm(samples, src_channels, src_rate, self.sample_rate)?;
        let converted = convert_channels(&resampled, src_channels, self.channels);
        let scaled: Vec<i16> = converted
            .iter()
            .map(|&s| clamp_i16(s as f32 * gain))
            .collect();
        self.write_samples(&scaled)
    }

    /// Decode a WAV stream, resample/convert it to this track's format, apply
    /// `volume`, and queue it. Returns the number of frames written.
    pub fn write_wav(&mut self, wav_bytes: &[u8], volume: f32) -> Result<usize, String> {
        self.check_not_released()?;
        let (info, samples) = decode_wav(wav_bytes)?;
        self.write_pcm(&samples, info.channels, info.sample_rate, volume)
    }

    /// Queue the decoded contents of a mixer buffer at `volume`.
    pub fn write_mixer(&mut self, mixer: &MixerBuffer, volume: f32) -> Result<usize, String> {
        self.check_not_released()?;
        self.write_pcm(
            mixer.samples(),
            mixer.channels(),
            mixer.sample_rate(),
            volume,
        )
    }

    pub fn play(&mut self) -> Result<(), String> {
        self.check_not_released()?;
        if self.mode == AudioTrackMode::Static {
            if self.pcm.is_empty() {
                return Err("audiotrack: static track has no data".to_string());
            }
            if self.frames_played >= self.frames_written {
                self.frames_played = 0;
            }
        }
        self.play_state = AudioTrackPlayState::Playing;
        Ok(())
    }

    pub fn pause(&mut self) -> Result<(), String> {
        self.check_not_released()?;
        match self.play_state {
            AudioTrackPlayState::Playing | AudioTrackPlayState::Paused => {
                self.play_state = AudioTrackPlayState::Paused;
                Ok(())
            }
            _ => Err("audiotrack: pause invalid when not playing".to_string()),
        }
    }

    pub fn stop(&mut self) -> Result<(), String> {
        self.check_not_released()?;
        match self.play_state {
            AudioTrackPlayState::Playing | AudioTrackPlayState::Paused => {
                self.play_state = AudioTrackPlayState::Stopped;
                if self.mode == AudioTrackMode::Static {
                    self.frames_played = 0;
                }
                Ok(())
            }
            _ => Err("audiotrack: stop invalid when not playing".to_string()),
        }
    }

    /// Discard queued data and rewind the playback head. Stream mode only.
    pub fn flush(&mut self) -> Result<(), String> {
        self.check_not_released()?;
        if self.mode != AudioTrackMode::Stream {
            return Err("audiotrack: flush is only supported in MODE_STREAM".to_string());
        }
        self.pcm.clear();
        self.frames_written = 0;
        self.frames_played = 0;
        Ok(())
    }

    pub fn release(&mut self) -> Result<(), String> {
        self.play_state = AudioTrackPlayState::Released;
        self.pcm.clear();
        self.frames_written = 0;
        self.frames_played = 0;
        Ok(())
    }

    /// Advance the software playback head while playing, consuming at most the
    /// queued frames. Returns the number of frames consumed. A static track
    /// stops once it reaches the end of its data.
    pub fn advance_playback(&mut self, frames: u64) -> Result<u64, String> {
        self.check_not_released()?;
        if self.play_state != AudioTrackPlayState::Playing {
            return Err("audiotrack: not playing".to_string());
        }
        let available = self.frames_written.saturating_sub(self.frames_played);
        let consumed = frames.min(available);
        self.frames_played += consumed;
        if self.mode == AudioTrackMode::Static && self.frames_played >= self.frames_written {
            self.play_state = AudioTrackPlayState::Stopped;
        }
        Ok(consumed)
    }

    pub fn get_playback_head_position(&self) -> Result<u32, String> {
        self.check_not_released()?;
        Ok(self.frames_played as u32)
    }

    pub fn get_playback_head_position_64(&self) -> u64 {
        self.frames_played
    }

    pub fn frames_written(&self) -> u64 {
        self.frames_written
    }

    pub fn frames_remaining(&self) -> u64 {
        self.frames_written.saturating_sub(self.frames_played)
    }

    pub fn buffered_frames(&self) -> u64 {
        self.frames_written
    }

    /// Duration in milliseconds of all frames written so far.
    pub fn duration_ms(&self) -> u64 {
        self.frames_written * 1000 / self.sample_rate as u64
    }
}

// ---------------------------------------------------------------------------
// Handle registries for VM native hooks
// ---------------------------------------------------------------------------

#[derive(Debug)]
pub struct MediaPlayerRegistry {
    next_id: i32,
    players: HashMap<i32, MediaPlayer>,
}

impl Default for MediaPlayerRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl MediaPlayerRegistry {
    pub fn new() -> Self {
        Self {
            next_id: 1,
            players: HashMap::new(),
        }
    }

    pub fn insert(&mut self, player: MediaPlayer) -> i32 {
        let id = self.next_id;
        self.next_id += 1;
        self.players.insert(id, player);
        id
    }

    pub fn create(&mut self) -> i32 {
        self.insert(MediaPlayer::new())
    }

    pub fn get(&self, id: i32) -> Option<&MediaPlayer> {
        self.players.get(&id)
    }

    pub fn get_mut(&mut self, id: i32) -> Option<&mut MediaPlayer> {
        self.players.get_mut(&id)
    }

    pub fn contains(&self, id: i32) -> bool {
        self.players.contains_key(&id)
    }

    pub fn remove(&mut self, id: i32) -> Result<MediaPlayer, String> {
        self.players
            .remove(&id)
            .ok_or_else(|| format!("mediaplayer: unknown id {id}"))
    }

    pub fn len(&self) -> usize {
        self.players.len()
    }

    pub fn is_empty(&self) -> bool {
        self.players.is_empty()
    }
}

#[derive(Debug)]
pub struct AudioTrackRegistry {
    next_id: i32,
    tracks: HashMap<i32, AudioTrack>,
}

impl Default for AudioTrackRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioTrackRegistry {
    pub fn new() -> Self {
        Self {
            next_id: 1,
            tracks: HashMap::new(),
        }
    }

    pub fn insert(&mut self, track: AudioTrack) -> i32 {
        let id = self.next_id;
        self.next_id += 1;
        self.tracks.insert(id, track);
        id
    }

    pub fn get(&self, id: i32) -> Option<&AudioTrack> {
        self.tracks.get(&id)
    }

    pub fn get_mut(&mut self, id: i32) -> Option<&mut AudioTrack> {
        self.tracks.get_mut(&id)
    }

    pub fn contains(&self, id: i32) -> bool {
        self.tracks.contains_key(&id)
    }

    pub fn remove(&mut self, id: i32) -> Result<AudioTrack, String> {
        self.tracks
            .remove(&id)
            .ok_or_else(|| format!("audiotrack: unknown id {id}"))
    }

    pub fn len(&self) -> usize {
        self.tracks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tracks.is_empty()
    }
}

pub fn media_player_registry() -> &'static Mutex<MediaPlayerRegistry> {
    static REGISTRY: OnceLock<Mutex<MediaPlayerRegistry>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(MediaPlayerRegistry::new()))
}

pub fn audio_track_registry() -> &'static Mutex<AudioTrackRegistry> {
    static REGISTRY: OnceLock<Mutex<AudioTrackRegistry>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(AudioTrackRegistry::new()))
}

fn lock_players() -> MutexGuard<'static, MediaPlayerRegistry> {
    media_player_registry()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn lock_tracks() -> MutexGuard<'static, AudioTrackRegistry> {
    audio_track_registry()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Create an idle MediaPlayer in the global registry. The id is stable until
/// `release_media_player` removes it.
pub fn create_media_player() -> i32 {
    lock_players().create()
}

/// Run a native-hook operation against a registered MediaPlayer. The callback
/// must not call back into the registry (the lock is held for its duration).
pub fn with_media_player<R>(
    id: i32,
    f: impl FnOnce(&mut MediaPlayer) -> Result<R, String>,
) -> Result<R, String> {
    let mut guard = lock_players();
    let player = guard
        .get_mut(id)
        .ok_or_else(|| format!("mediaplayer: unknown id {id}"))?;
    f(player)
}

/// Release and unregister a MediaPlayer handle.
pub fn release_media_player(id: i32) -> Result<(), String> {
    let mut guard = lock_players();
    let mut player = guard.remove(id)?;
    player.release()
}

/// Create an AudioTrack after validating its constructor parameters.
pub fn create_audio_track(
    sample_rate: u32,
    channel_mask: i32,
    audio_format: i32,
    mode: i32,
    buffer_size_bytes: usize,
) -> Result<i32, String> {
    let track = AudioTrack::new(
        sample_rate,
        channel_mask,
        audio_format,
        mode,
        buffer_size_bytes,
    )?;
    Ok(lock_tracks().insert(track))
}

/// Run a native-hook operation against a registered AudioTrack. The callback
/// must not call back into the registry (the lock is held for its duration).
pub fn with_audio_track<R>(
    id: i32,
    f: impl FnOnce(&mut AudioTrack) -> Result<R, String>,
) -> Result<R, String> {
    let mut guard = lock_tracks();
    let track = guard
        .get_mut(id)
        .ok_or_else(|| format!("audiotrack: unknown id {id}"))?;
    f(track)
}

/// Release and unregister an AudioTrack handle.
pub fn release_audio_track(id: i32) -> Result<(), String> {
    let mut guard = lock_tracks();
    let mut track = guard.remove(id)?;
    track.release()
}
