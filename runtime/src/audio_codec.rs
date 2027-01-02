// SPDX-License-Identifier: GPL-3.0-or-later
//! M8.4 audio codec basics: WAV PCM, resampling, mixing, gain/pan,
//! a sample ring buffer, ADPCM (IMA / MS) block decoders, a small
//! note-to-PCM tone generator and an AudioTrack-style pull queue.
//!
//! Everything here is dependency-free and stores PCM as interleaved
//! signed 16-bit samples (`i16`) unless stated otherwise.

use std::fmt;

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AudioError {
    TooShort,
    NotRiff,
    NotWave,
    MissingFmt,
    MissingData,
    BadChunk,
    UnsupportedFormat(u16),
    UnsupportedBits(u16),
    UnsupportedChannels(u16),
}

impl fmt::Display for AudioError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AudioError::TooShort => write!(f, "buffer too short"),
            AudioError::NotRiff => write!(f, "missing RIFF header"),
            AudioError::NotWave => write!(f, "not a WAVE file"),
            AudioError::MissingFmt => write!(f, "missing fmt chunk"),
            AudioError::MissingData => write!(f, "missing data chunk"),
            AudioError::BadChunk => write!(f, "malformed chunk"),
            AudioError::UnsupportedFormat(fmt) => write!(f, "unsupported WAV format tag {fmt}"),
            AudioError::UnsupportedBits(bits) => write!(f, "unsupported bit depth {bits}"),
            AudioError::UnsupportedChannels(ch) => write!(f, "unsupported channel count {ch}"),
        }
    }
}

impl std::error::Error for AudioError {}

// ---------------------------------------------------------------------------
// Core buffer
// ---------------------------------------------------------------------------

/// Interleaved signed 16-bit PCM.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AudioBuffer {
    pub sample_rate: u32,
    pub channels: u16,
    pub samples: Vec<i16>,
}

impl AudioBuffer {
    pub fn new(sample_rate: u32, channels: u16, samples: Vec<i16>) -> Self {
        Self { sample_rate, channels, samples }
    }

    pub fn frames(&self) -> usize {
        let ch = self.channels.max(1) as usize;
        self.samples.len() / ch
    }

    pub fn duration_ms(&self) -> u64 {
        if self.sample_rate == 0 {
            0
        } else {
            self.frames() as u64 * 1000 / self.sample_rate as u64
        }
    }

    pub fn resampled(&self, to_rate: u32) -> AudioBuffer {
        AudioBuffer {
            sample_rate: to_rate,
            channels: self.channels,
            samples: resample_linear(&self.samples, self.channels, self.sample_rate, to_rate),
        }
    }

    pub fn to_mono(&self) -> AudioBuffer {
        AudioBuffer {
            sample_rate: self.sample_rate,
            channels: 1,
            samples: mix_channels(&self.samples, self.channels, 1),
        }
    }
}

// ---------------------------------------------------------------------------
// WAV PCM
// ---------------------------------------------------------------------------

/// Decode an uncompressed PCM WAV (8/16/24/32-bit, mono or stereo) into an
/// `AudioBuffer`. Handles `WAVE_FORMAT_EXTENSIBLE` when its sub-format is PCM
/// and skips unknown chunks such as `LIST`/`fact`.
pub fn decode_wav(bytes: &[u8]) -> Result<AudioBuffer, AudioError> {
    if bytes.len() < 12 {
        return Err(AudioError::TooShort);
    }
    if &bytes[0..4] != b"RIFF" {
        return Err(AudioError::NotRiff);
    }
    if &bytes[8..12] != b"WAVE" {
        return Err(AudioError::NotWave);
    }

    let mut fmt: Option<(u16, u16, u32, u16)> = None;
    let mut data: Option<&[u8]> = None;

    let mut pos = 12usize;
    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let size = u32::from_le_bytes([
            bytes[pos + 4],
            bytes[pos + 5],
            bytes[pos + 6],
            bytes[pos + 7],
        ]) as usize;
        let start = pos + 8;
        if start + size > bytes.len() {
            if id == b"data" {
                data = Some(&bytes[start..]);
                break;
            }
            return Err(AudioError::BadChunk);
        }
        let body = &bytes[start..start + size];
        if id == b"fmt " {
            if size < 16 {
                return Err(AudioError::BadChunk);
            }
            let mut format = u16::from_le_bytes([body[0], body[1]]);
            let channels = u16::from_le_bytes([body[2], body[3]]);
            let rate = u32::from_le_bytes([body[4], body[5], body[6], body[7]]);
            let bits = u16::from_le_bytes([body[14], body[15]]);
            if format == 0xFFFE {
                if size < 40 {
                    return Err(AudioError::BadChunk);
                }
                format = u16::from_le_bytes([body[24], body[25]]);
            }
            fmt = Some((format, channels, rate, bits));
        } else if id == b"data" {
            data = Some(body);
        }
        pos = start + size + (size & 1);
    }

    let (format, channels, rate, bits) = fmt.ok_or(AudioError::MissingFmt)?;
    if format != 1 {
        return Err(AudioError::UnsupportedFormat(format));
    }
    if channels != 1 && channels != 2 {
        return Err(AudioError::UnsupportedChannels(channels));
    }
    let bps = match bits {
        8 => 1usize,
        16 => 2,
        24 => 3,
        32 => 4,
        _ => return Err(AudioError::UnsupportedBits(bits)),
    };
    let data = data.ok_or(AudioError::MissingData)?;

    let ch = channels as usize;
    let frame_bytes = bps * ch;
    let frames = data.len() / frame_bytes;
    let total = frames * ch;
    let mut samples = Vec::with_capacity(total);
    let mut i = 0usize;
    for _ in 0..total {
        let s = match bits {
            8 => ((data[i] as i16) - 128) << 8,
            16 => i16::from_le_bytes([data[i], data[i + 1]]),
            24 => {
                let v = (data[i] as i32)
                    | ((data[i + 1] as i32) << 8)
                    | ((data[i + 2] as i8 as i32) << 16);
                (v >> 8) as i16
            }
            _ => {
                let v = i32::from_le_bytes([
                    data[i],
                    data[i + 1],
                    data[i + 2],
                    data[i + 3],
                ]);
                (v >> 16) as i16
            }
        };
        samples.push(s);
        i += bps;
    }

    Ok(AudioBuffer { sample_rate: rate, channels, samples })
}

/// Encode an `AudioBuffer` as a canonical 44-byte-header WAV at the requested
/// bit depth (8, 16, 24 or 32). `bits` selects unsigned 8-bit or signed
/// little-endian 16/24/32-bit PCM.
pub fn encode_wav(buf: &AudioBuffer, bits: u16) -> Result<Vec<u8>, AudioError> {
    if buf.channels != 1 && buf.channels != 2 {
        return Err(AudioError::UnsupportedChannels(buf.channels));
    }
    let bps = match bits {
        8 => 1usize,
        16 => 2,
        24 => 3,
        32 => 4,
        _ => return Err(AudioError::UnsupportedBits(bits)),
    };
    let ch = buf.channels as usize;
    let frames = buf.samples.len() / ch;
    let data_len = frames * ch * bps;
    let pad = data_len & 1;
    let block_align = (ch * bps) as u16;
    let byte_rate = buf.sample_rate.saturating_mul(block_align as u32);

    let mut out = Vec::with_capacity(44 + data_len + pad);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&((36 + data_len + pad) as u32).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&buf.channels.to_le_bytes());
    out.extend_from_slice(&buf.sample_rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&bits.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data_len as u32).to_le_bytes());

    for &s in buf.samples.iter().take(frames * ch) {
        match bits {
            8 => out.push(((s >> 8) + 128).clamp(0, 255) as u8),
            16 => out.extend_from_slice(&s.to_le_bytes()),
            24 => {
                let v = (s as i32) << 8;
                out.extend_from_slice(&v.to_le_bytes()[..3]);
            }
            _ => {
                let v = (s as i32) << 16;
                out.extend_from_slice(&v.to_le_bytes());
            }
        }
    }
    if pad != 0 {
        out.push(0);
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Resampling (linear interpolation)
// ---------------------------------------------------------------------------

/// Resample interleaved PCM with linear interpolation. Output frame count is
/// `round(in_frames * to_rate / from_rate)`.
pub fn resample_linear(
    samples: &[i16],
    channels: u16,
    from_rate: u32,
    to_rate: u32,
) -> Vec<i16> {
    let ch = channels.max(1) as usize;
    let in_frames = samples.len() / ch;
    if in_frames == 0 || from_rate == 0 || to_rate == 0 || from_rate == to_rate {
        return samples[..in_frames * ch].to_vec();
    }
    let from = from_rate as u64;
    let to = to_rate as u64;
    let out_frames =
        ((in_frames as u64 * to + from / 2) / from) as usize;
    let mut out = Vec::with_capacity(out_frames * ch);
    let half = to as i64 / 2;
    for i in 0..out_frames {
        let num = i as u64 * from;
        let idx = (num / to) as usize;
        let rem = (num % to) as i64;
        let idx2 = (idx + 1).min(in_frames - 1);
        for c in 0..ch {
            let a = samples[idx * ch + c] as i64;
            let b = samples[idx2 * ch + c] as i64;
            let delta = (b - a) * rem;
            let v = a + (delta + if delta >= 0 { half } else { -half }) / to as i64;
            out.push(v.clamp(-32768, 32767) as i16);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Channel mixing, volume and pan
// ---------------------------------------------------------------------------

/// Convert an interleaved stream from `from` to `to` channels.
/// * down-mix to mono averages all input channels (rounded)
/// * mono up-mix duplicates the single channel
/// * other up-mixes copy the first channels and pad with silence
pub fn mix_channels(samples: &[i16], from: u16, to: u16) -> Vec<i16> {
    let from = from.max(1) as usize;
    let to = to.max(1) as usize;
    let frames = samples.len() / from;
    if from == to {
        return samples[..frames * from].to_vec();
    }
    let mut out = Vec::with_capacity(frames * to);
    for f in 0..frames {
        let src = &samples[f * from..f * from + from];
        if to == 1 {
            let sum: i32 = src.iter().map(|&s| s as i32).sum();
            let div = from as i32;
            let avg = (sum + if sum >= 0 { div / 2 } else { -div / 2 }) / div;
            out.push(avg.clamp(-32768, 32767) as i16);
        } else if from == 1 {
            for _ in 0..to {
                out.push(src[0]);
            }
        } else {
            for c in 0..to {
                out.push(if c < from { src[c] } else { 0 });
            }
        }
    }
    out
}

fn scale_sample(s: i16, gain: f32) -> i16 {
    ((s as f32) * gain).round().clamp(-32768.0, 32767.0) as i16
}

/// Scale every sample by `gain` in place. Negative or non-finite gains are
/// treated as silence.
pub fn apply_volume(samples: &mut [i16], gain: f32) {
    let g = if gain.is_finite() { gain.max(0.0) } else { 0.0 };
    for s in samples.iter_mut() {
        *s = scale_sample(*s, g);
    }
}

/// Apply a stereo balance pan in place. `pan` runs from -1.0 (full left) to
/// +1.0 (full right); 0.0 leaves both channels untouched. Only full stereo
/// frames (pairs) are affected.
pub fn apply_pan(samples: &mut [i16], pan: f32) {
    let p = if pan.is_finite() { pan.clamp(-1.0, 1.0) } else { 0.0 };
    let left = if p > 0.0 { 1.0 - p } else { 1.0 };
    let right = if p < 0.0 { 1.0 + p } else { 1.0 };
    for frame in samples.chunks_exact_mut(2) {
        frame[0] = scale_sample(frame[0], left);
        frame[1] = scale_sample(frame[1], right);
    }
}

// ---------------------------------------------------------------------------
// Ring buffer (interleaved frames)
// ---------------------------------------------------------------------------

/// Fixed-capacity FIFO of interleaved frames with wrap-around.
#[derive(Debug, Clone)]
pub struct RingBuffer {
    data: Vec<i16>,
    channels: usize,
    capacity_frames: usize,
    read_frame: usize,
    len_frames: usize,
}

impl RingBuffer {
    pub fn new(capacity_frames: usize, channels: u16) -> Self {
        let channels = channels.max(1) as usize;
        Self {
            data: vec![0i16; capacity_frames * channels],
            channels,
            capacity_frames,
            read_frame: 0,
            len_frames: 0,
        }
    }

    pub fn channels(&self) -> u16 {
        self.channels as u16
    }

    pub fn capacity_frames(&self) -> usize {
        self.capacity_frames
    }

    pub fn available_frames(&self) -> usize {
        self.len_frames
    }

    pub fn free_frames(&self) -> usize {
        self.capacity_frames - self.len_frames
    }

    pub fn is_empty(&self) -> bool {
        self.len_frames == 0
    }

    pub fn is_full(&self) -> bool {
        self.len_frames == self.capacity_frames
    }

    pub fn clear(&mut self) {
        self.read_frame = 0;
        self.len_frames = 0;
    }

    fn slot(&self, offset: usize) -> usize {
        (self.read_frame + offset) % self.capacity_frames
    }

    /// Push as many whole frames from `samples` as fit; returns frames written.
    pub fn push(&mut self, samples: &[i16]) -> usize {
        let want = samples.len() / self.channels;
        let n = want.min(self.free_frames());
        for f in 0..n {
            let slot = self.slot(self.len_frames + f);
            let dst = &mut self.data[slot * self.channels..(slot + 1) * self.channels];
            dst.copy_from_slice(&samples[f * self.channels..(f + 1) * self.channels]);
        }
        self.len_frames += n;
        n
    }

    /// Pop up to `out.len() / channels` frames; returns frames read.
    pub fn pull(&mut self, out: &mut [i16]) -> usize {
        let want = out.len() / self.channels;
        let n = want.min(self.len_frames);
        for f in 0..n {
            let slot = self.slot(f);
            let src = &self.data[slot * self.channels..(slot + 1) * self.channels];
            out[f * self.channels..(f + 1) * self.channels].copy_from_slice(src);
        }
        self.read_frame = (self.read_frame + n) % self.capacity_frames.max(1);
        self.len_frames -= n;
        if self.len_frames == 0 {
            self.read_frame = 0;
        }
        n
    }

    /// Drop up to `frames` of the oldest data; returns frames dropped.
    pub fn discard(&mut self, frames: usize) -> usize {
        let n = frames.min(self.len_frames);
        self.read_frame = (self.read_frame + n) % self.capacity_frames.max(1);
        self.len_frames -= n;
        if self.len_frames == 0 {
            self.read_frame = 0;
        }
        n
    }
}

// ---------------------------------------------------------------------------
// IMA ADPCM
// ---------------------------------------------------------------------------

pub const IMA_INDEX_TABLE: [i8; 8] = [-1, -1, -1, -1, 2, 4, 6, 8];

pub const IMA_STEP_TABLE: [i32; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66,
    73, 80, 88, 97, 107, 118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408,
    449, 494, 544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066,
    2272, 2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845, 8630,
    9493, 10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794,
    32767,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImaState {
    pub predictor: i32,
    pub index: i32,
}

impl ImaState {
    pub fn new(predictor: i16, index: i32) -> Self {
        Self { predictor: predictor as i32, index: index.clamp(0, 88) }
    }

    /// Decode one 4-bit IMA nibble and advance the predictor/index state.
    pub fn decode(&mut self, nibble: u8) -> i16 {
        let nibble = nibble & 0x0f;
        let step = IMA_STEP_TABLE[self.index as usize];
        let mut diff = step >> 3;
        if nibble & 1 != 0 {
            diff += step >> 2;
        }
        if nibble & 2 != 0 {
            diff += step >> 1;
        }
        if nibble & 4 != 0 {
            diff += step;
        }
        if nibble & 8 != 0 {
            self.predictor -= diff;
        } else {
            self.predictor += diff;
        }
        self.predictor = self.predictor.clamp(-32768, 32767);
        self.index =
            (self.index + IMA_INDEX_TABLE[(nibble & 7) as usize] as i32).clamp(0, 88);
        self.predictor as i16
    }
}

/// Decode one WAV-format IMA ADPCM block (mono or stereo).
///
/// Layout per channel: `i16` initial predictor, `u8` initial step index,
/// `u8` reserved. Payload nibbles are low nibble first. For stereo the payload
/// alternates 4-byte (8-nibble) groups for channel 0 then channel 1, and the
/// output is interleaved.
pub fn ima_adpcm_decode(block: &[u8], channels: u16) -> Result<Vec<i16>, AudioError> {
    if channels == 0 || channels > 2 {
        return Err(AudioError::UnsupportedChannels(channels));
    }
    let ch = channels as usize;
    let header = 4 * ch;
    if block.len() < header {
        return Err(AudioError::TooShort);
    }

    let mut states = Vec::with_capacity(ch);
    let mut out = Vec::new();
    for c in 0..ch {
        let h = &block[c * 4..c * 4 + 4];
        let pred = i16::from_le_bytes([h[0], h[1]]);
        states.push(ImaState::new(pred, h[2] as i32));
        out.push(pred);
    }

    let data = &block[header..];
    if ch == 1 {
        for &b in data {
            out.push(states[0].decode(b & 0x0f));
            out.push(states[0].decode(b >> 4));
        }
    } else {
        let mut pos = 0usize;
        while pos + 8 <= data.len() {
            let mut left = [0i16; 8];
            let mut right = [0i16; 8];
            for k in 0..4 {
                let b = data[pos + k];
                left[k * 2] = states[0].decode(b & 0x0f);
                left[k * 2 + 1] = states[0].decode(b >> 4);
            }
            for k in 0..4 {
                let b = data[pos + 4 + k];
                right[k * 2] = states[1].decode(b & 0x0f);
                right[k * 2 + 1] = states[1].decode(b >> 4);
            }
            for k in 0..8 {
                out.push(left[k]);
                out.push(right[k]);
            }
            pos += 8;
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Microsoft ADPCM
// ---------------------------------------------------------------------------

pub const MS_ADAPTATION_TABLE: [i32; 16] = [
    230, 230, 230, 230, 307, 409, 512, 614, 768, 614, 512, 409, 307, 230, 230, 230,
];

pub const MS_COEFF_TABLE: [[i32; 2]; 7] = [
    [256, 0],
    [512, -256],
    [0, 0],
    [192, 64],
    [240, 0],
    [460, -208],
    [392, -232],
];

fn ms_decode_nibble(
    nibble: u8,
    predictor_index: usize,
    delta: &mut i32,
    sample1: &mut i32,
    sample2: &mut i32,
) -> i16 {
    let nib = (nibble & 0x0f) as usize;
    let signed = if nib >= 8 { nib as i32 - 16 } else { nib as i32 };
    let coeff = MS_COEFF_TABLE[predictor_index.min(6)];
    let predicted = ((*sample1 * coeff[0]) + (*sample2 * coeff[1])) >> 8;
    let sample = (predicted + signed * *delta).clamp(-32768, 32767);
    *sample2 = *sample1;
    *sample1 = sample;
    let next = (MS_ADAPTATION_TABLE[nib] * *delta) >> 8;
    *delta = next.clamp(16, 32767);
    sample as i16
}

/// Decode one MS ADPCM block (mono or stereo).
///
/// Header: one predictor byte per channel, then one `i16` delta per channel,
/// then one `i16` sample1 per channel, then one `i16` sample2 per channel.
/// The block emits sample2 then sample1 per channel before the nibble data.
/// Mono bytes carry two samples (high nibble then low nibble); stereo bytes
/// carry the channel-0 sample in the high nibble and channel-1 in the low.
pub fn ms_adpcm_decode(block: &[u8], channels: u16) -> Result<Vec<i16>, AudioError> {
    if channels == 0 || channels > 2 {
        return Err(AudioError::UnsupportedChannels(channels));
    }
    let ch = channels as usize;
    let header = 7 * ch;
    if block.len() < header {
        return Err(AudioError::TooShort);
    }

    let mut pred = vec![0usize; ch];
    let mut delta = vec![0i32; ch];
    let mut s1 = vec![0i32; ch];
    let mut s2 = vec![0i32; ch];
    let mut p = 0usize;
    for c in 0..ch {
        pred[c] = block[p] as usize;
        p += 1;
    }
    for c in 0..ch {
        delta[c] = (i16::from_le_bytes([block[p], block[p + 1]]) as i32).max(16);
        p += 2;
    }
    for c in 0..ch {
        s1[c] = i16::from_le_bytes([block[p], block[p + 1]]) as i32;
        p += 2;
    }
    for c in 0..ch {
        s2[c] = i16::from_le_bytes([block[p], block[p + 1]]) as i32;
        p += 2;
    }

    let mut out = Vec::new();
    for c in 0..ch {
        out.push(s2[c] as i16);
    }
    for c in 0..ch {
        out.push(s1[c] as i16);
    }

    let data = &block[header..];
    if ch == 1 {
        for &b in data {
            let hi = ms_decode_nibble(b >> 4, pred[0], &mut delta[0], &mut s1[0], &mut s2[0]);
            out.push(hi);
            let lo = ms_decode_nibble(b & 0x0f, pred[0], &mut delta[0], &mut s1[0], &mut s2[0]);
            out.push(lo);
        }
    } else {
        for &b in data {
            let l = ms_decode_nibble(b >> 4, pred[0], &mut delta[0], &mut s1[0], &mut s2[0]);
            let r = ms_decode_nibble(b & 0x0f, pred[1], &mut delta[1], &mut s1[1], &mut s2[1]);
            out.push(l);
            out.push(r);
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Note-to-PCM tone generator
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Waveform {
    Sine,
    Square,
    Triangle,
    Saw,
}

/// Equal-tempered MIDI note to frequency, A4 (note 69) = 440 Hz.
pub fn midi_to_freq(note: f32) -> f32 {
    440.0 * ((note - 69.0) / 12.0).exp2()
}

/// Synthesize one mono note with linear attack/release fades (up to 5 ms) so
/// the result starts and ends at silence.
pub fn synthesize_note(
    note: u8,
    waveform: Waveform,
    sample_rate: u32,
    duration_ms: u32,
    gain: f32,
) -> Vec<i16> {
    let rate = sample_rate.max(1);
    let n = (rate as u64 * duration_ms as u64 / 1000) as usize;
    if n == 0 {
        return Vec::new();
    }
    let freq = midi_to_freq(note as f32);
    let fade = (n / 8).min(rate as usize / 200).max(1);
    let g = if gain.is_finite() { gain } else { 0.0 };
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let phase = (i as f32 / rate as f32) * freq;
        let frac = phase - phase.floor();
        let v = match waveform {
            Waveform::Sine => (2.0 * std::f32::consts::PI * frac).sin(),
            Waveform::Square => {
                if frac < 0.5 {
                    1.0
                } else {
                    -1.0
                }
            }
            Waveform::Triangle => {
                if frac < 0.25 {
                    frac * 4.0
                } else if frac < 0.75 {
                    2.0 - frac * 4.0
                } else {
                    frac * 4.0 - 4.0
                }
            }
            Waveform::Saw => 2.0 * frac - 1.0,
        };
        let mut env = 1.0f32;
        if i < fade {
            env = (i as f32 / fade as f32).min(env);
        }
        let tail = n - 1 - i;
        if tail < fade {
            env = (tail as f32 / fade as f32).min(env);
        }
        out.push((v * g * env * 32767.0).round().clamp(-32768.0, 32767.0) as i16);
    }
    out
}

/// Sine-wave convenience wrapper around [`synthesize_note`].
pub fn synthesize_tone(note: u8, sample_rate: u32, duration_ms: u32, gain: f32) -> Vec<i16> {
    synthesize_note(note, Waveform::Sine, sample_rate, duration_ms, gain)
}

/// Concatenate several `(note, duration_ms)` pairs into one mono track.
pub fn synthesize_sequence(
    notes: &[(u8, u32)],
    waveform: Waveform,
    sample_rate: u32,
    gain: f32,
) -> Vec<i16> {
    let mut out = Vec::new();
    for &(note, ms) in notes {
        out.extend(synthesize_note(note, waveform, sample_rate, ms, gain));
    }
    out
}

// ---------------------------------------------------------------------------
// AudioTrack-style pull queue
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayState {
    Stopped,
    Paused,
    Playing,
}

/// A callback-free streaming queue modelled on Android's `AudioTrack`:
/// producers `write` interleaved frames, consumers call `pull` whenever they
/// need the next chunk of audio. Under-runs and non-playing states yield
/// silence, so `pull` always fills the requested whole frames.
#[derive(Debug, Clone)]
pub struct AudioTrackQueue {
    ring: RingBuffer,
    sample_rate: u32,
    state: PlayState,
    frames_written: u64,
    frames_pulled: u64,
    underruns: u32,
}

impl AudioTrackQueue {
    pub fn new(sample_rate: u32, channels: u16, capacity_frames: usize) -> Self {
        Self {
            ring: RingBuffer::new(capacity_frames, channels),
            sample_rate,
            state: PlayState::Stopped,
            frames_written: 0,
            frames_pulled: 0,
            underruns: 0,
        }
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn channels(&self) -> u16 {
        self.ring.channels()
    }

    pub fn state(&self) -> PlayState {
        self.state
    }

    pub fn capacity_frames(&self) -> usize {
        self.ring.capacity_frames()
    }

    pub fn available_frames(&self) -> usize {
        self.ring.available_frames()
    }

    pub fn frames_written(&self) -> u64 {
        self.frames_written
    }

    pub fn frames_pulled(&self) -> u64 {
        self.frames_pulled
    }

    pub fn underruns(&self) -> u32 {
        self.underruns
    }

    /// Begin (or resume) playback.
    pub fn play(&mut self) {
        self.state = PlayState::Playing;
    }

    /// Pause playback; queued frames are kept.
    pub fn pause(&mut self) {
        if self.state == PlayState::Playing {
            self.state = PlayState::Paused;
        }
    }

    /// Stop playback and discard queued frames.
    pub fn stop(&mut self) {
        self.state = PlayState::Stopped;
        self.ring.clear();
    }

    /// Discard queued frames but keep the play state.
    pub fn flush(&mut self) {
        self.ring.clear();
    }

    /// Accept interleaved frames; returns the number of whole frames written.
    pub fn write(&mut self, samples: &[i16]) -> usize {
        let n = self.ring.push(samples);
        self.frames_written += n as u64;
        n
    }

    /// Pull up to `out.len() / channels` frames. Whole frames are processed:
    /// available audio is copied to the front, any remainder is zero-filled.
    /// Returns the number of real (non-silent-padded) frames copied. When not
    /// playing the whole buffer is zero-filled and 0 is returned.
    pub fn pull(&mut self, out: &mut [i16]) -> usize {
        let ch = self.channels() as usize;
        let frames = out.len() / ch;
        let total = frames * ch;
        for s in &mut out[..total] {
            *s = 0;
        }
        if self.state != PlayState::Playing || frames == 0 {
            return 0;
        }
        let n = self.ring.pull(&mut out[..total]);
        if n < frames {
            self.underruns = self.underruns.saturating_add(1);
        }
        self.frames_pulled += n as u64;
        n
    }
}
