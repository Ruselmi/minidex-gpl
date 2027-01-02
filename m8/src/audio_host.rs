// SPDX-License-Identifier: GPL-3.0-or-later
//! Host PCM audio output ring-buffer mixer with optional Windows `winmm.dll` probing.

use anyhow::{bail, Result};
use std::collections::{HashSet, VecDeque};
use std::fs::File;
use std::io::Write;
use std::path::Path;

/// Maximum number of interleaved PCM `f32` samples retained in the ring buffer.
pub const MAX_RING_SAMPLES: usize = 65_536;

/// Software ring-buffer PCM mixer with safe headless fallback on all platforms.
pub struct HostAudioOutput {
    ring: VecDeque<f32>,
    total_frames: u64,
    winmm_available: bool,
}

impl Default for HostAudioOutput {
    fn default() -> Self {
        Self::new()
    }
}

impl HostAudioOutput {
    /// Create a new host audio output mixer and probe `winmm.dll` on Windows.
    pub fn new() -> Self {
        Self {
            ring: VecDeque::with_capacity(MAX_RING_SAMPLES.min(4096)),
            total_frames: 0,
            winmm_available: probe_winmm(),
        }
    }

    /// Push interleaved signed 16-bit PCM samples into the ring buffer.
    /// Returns the number of frames written.
    pub fn write_pcm_i16(&mut self, samples: &[i16], channels: u32) -> u64 {
        if channels == 0 {
            return 0;
        }
        let frames = (samples.len() as u64) / (channels as u64);
        for &s in samples {
            let norm = (s as f32 / 32_768.0).clamp(-1.0, 1.0);
            self.push_sample(norm);
        }
        self.total_frames = self.total_frames.saturating_add(frames);
        frames
    }

    /// Push interleaved 32-bit float PCM samples into the ring buffer.
    /// Returns the number of frames written.
    pub fn write_pcm_f32(&mut self, samples: &[f32], channels: u32) -> u64 {
        if channels == 0 {
            return 0;
        }
        let frames = (samples.len() as u64) / (channels as u64);
        for &s in samples {
            let norm = if s.is_finite() {
                s.clamp(-1.0, 1.0)
            } else {
                0.0
            };
            self.push_sample(norm);
        }
        self.total_frames = self.total_frames.saturating_add(frames);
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
}

#[cfg(windows)]
fn probe_winmm() -> bool {
    unsafe { libloading::Library::new("winmm.dll").is_ok() }
}

#[cfg(not(windows))]
fn probe_winmm() -> bool {
    false
}

/// Software microphone PCM capture buffer (`AudioRecord` compatibility state).
#[derive(Debug, Default)]
pub struct AudioRecordState {
    recording: bool,
    buffer: VecDeque<i16>,
}

impl AudioRecordState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn start(&mut self) {
        self.recording = true;
    }

    pub fn stop(&mut self) {
        self.recording = false;
    }

    pub fn push_mic_pcm_i16(&mut self, samples: &[i16]) {
        for &s in samples {
            if self.buffer.len() >= MAX_RING_SAMPLES {
                self.buffer.pop_front();
            }
            self.buffer.push_back(s);
        }
    }

    pub fn read_mic_pcm_i16(&mut self, max: usize) -> Vec<i16> {
        let count = max.min(self.buffer.len());
        self.buffer.drain(..count).collect()
    }

    pub fn is_recording(&self) -> bool {
        self.recording
    }
}

/// Minimal synthetic Camera HAL state for headless camera capture testing.
#[derive(Debug, Default)]
pub struct CameraHalState {
    open_cameras: HashSet<u32>,
    frame_counter: u64,
}

impl CameraHalState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn open_camera(&mut self, id: u32) -> bool {
        self.open_cameras.insert(id);
        true
    }

    pub fn capture_frame_rgba(&mut self, id: u32, w: u32, h: u32) -> Result<Vec<u8>> {
        if !self.open_cameras.contains(&id) {
            bail!("camera {id} is not open");
        }
        if w == 0 || h == 0 {
            bail!("invalid camera frame dimensions: {w}x{h}");
        }
        let seed = (self.frame_counter as u8).wrapping_add((id as u8).wrapping_mul(37));
        self.frame_counter = self.frame_counter.wrapping_add(1);
        let len = (w as usize)
            .checked_mul(h as usize)
            .and_then(|px| px.checked_mul(4))
            .ok_or_else(|| anyhow::anyhow!("camera frame buffer overflow"))?;
        let mut rgba = Vec::with_capacity(len);
        for y in 0..h {
            for x in 0..w {
                let r = ((x * 255) / w.max(1)) as u8 ^ seed;
                let g = ((y * 255) / h.max(1)) as u8;
                let b = seed.wrapping_add(((x + y) & 0xFF) as u8);
                rgba.extend_from_slice(&[r, g, b, 255]);
            }
        }
        Ok(rgba)
    }

    pub fn close_camera(&mut self, id: u32) {
        self.open_cameras.remove(&id);
    }
}
