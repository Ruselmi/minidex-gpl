// SPDX-License-Identifier: GPL-3.0-or-later
//! High-precision hybrid sleep/spin frame pacer targeting up to 165+ FPS.

use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy)]
pub struct FrameMetrics {
    pub frame_count: u64,
    pub fps: f64,
    pub last_frame_ms: f64,
    pub elapsed_secs: f64,
}

pub struct FramePacer {
    target_fps: u32,
    period: Duration,
    start: Instant,
    next_deadline: Instant,
    last_frame: Instant,
    window_start: Instant,
    window_frames: u64,
    total_frames: u64,
    rolling_fps: f64,
}

impl FramePacer {
    pub fn new(target_fps: u32) -> Self {
        let fps = target_fps.clamp(1, 1000);
        let period = Duration::from_secs_f64(1.0 / fps as f64);
        let now = Instant::now();
        Self {
            target_fps: fps,
            period,
            start: now,
            next_deadline: now + period,
            last_frame: now,
            window_start: now,
            window_frames: 0,
            total_frames: 0,
            rolling_fps: 0.0,
        }
    }

    pub fn target_fps(&self) -> u32 {
        self.target_fps
    }

    /// Pace execution until the next target frame boundary and return live FPS metrics.
    pub fn wait_next_frame(&mut self) -> FrameMetrics {
        let mut now = Instant::now();
        if now < self.next_deadline {
            let remaining = self.next_deadline - now;
            if remaining > Duration::from_millis(2) {
                std::thread::sleep(remaining - Duration::from_millis(2));
            }
            while Instant::now() < self.next_deadline {
                std::hint::spin_loop();
            }
            now = Instant::now();
        }

        // Prevent runaway catch-up if we fell behind by more than 2 frames.
        if now > self.next_deadline + self.period * 2 {
            self.next_deadline = now + self.period;
        } else {
            self.next_deadline += self.period;
        }

        let last_frame_ms = (now - self.last_frame).as_secs_f64() * 1000.0;
        self.last_frame = now;
        self.total_frames += 1;
        self.window_frames += 1;

        let win_dt = (now - self.window_start).as_secs_f64();
        if win_dt >= 0.25 {
            self.rolling_fps = self.window_frames as f64 / win_dt;
            self.window_start = now;
            self.window_frames = 0;
        } else if self.rolling_fps == 0.0 && win_dt > 0.0 {
            self.rolling_fps = self.window_frames as f64 / win_dt;
        }

        FrameMetrics {
            frame_count: self.total_frames,
            fps: self.rolling_fps,
            last_frame_ms,
            elapsed_secs: (now - self.start).as_secs_f64(),
        }
    }
}
