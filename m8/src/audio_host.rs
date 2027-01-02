// SPDX-License-Identifier: GPL-3.0-or-later
//! Host PCM audio output ring-buffer mixer with optional Windows `winmm.dll` probing.

use std::collections::VecDeque;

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
