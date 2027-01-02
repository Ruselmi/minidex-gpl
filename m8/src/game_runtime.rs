// SPDX-License-Identifier: GPL-3.0-or-later
//! Stage 6 game runtime state for NDK/Unity/Unreal HLE calls:
//! - `PthreadState`: TLS keys (`pthread_key_*`) and mutex bookkeeping
//! - `AudioState`: `AAudio` / `OpenSL ES` audio stream tracking
//! - `InputQueueState`: `AInputQueue` / `AMotionEvent` / `AKeyEvent` queue

use std::collections::{HashMap, VecDeque};

#[derive(Debug, Clone)]
pub struct GuestThread {
    pub id: u64,
    pub entry_va: u64,
    pub arg: u64,
    pub finished: bool,
    pub retval: u64,
}

#[derive(Default)]
pub struct PthreadState {
    pub keys: HashMap<u32, u64>,
    pub mutexes: HashMap<u64, bool>,
    pub threads: HashMap<u64, GuestThread>,
    next_key: u32,
    next_thread_id: u64,
    pub threads_created: u64,
}

impl PthreadState {
    pub fn new() -> Self {
        Self {
            keys: HashMap::new(),
            mutexes: HashMap::new(),
            threads: HashMap::new(),
            next_key: 1,
            next_thread_id: 2,
            threads_created: 0,
        }
    }

    pub fn spawn_thread(&mut self, entry_va: u64, arg: u64) -> u64 {
        let id = self.next_thread_id.max(2);
        self.next_thread_id = id + 1;
        self.threads_created += 1;
        self.threads.insert(
            id,
            GuestThread {
                id,
                entry_va,
                arg,
                finished: false,
                retval: 0,
            },
        );
        id
    }

    pub fn take_runnable(&mut self, id: u64) -> Option<(u64, u64)> {
        let t = self.threads.get(&id)?;
        if t.finished {
            None
        } else {
            Some((t.entry_va, t.arg))
        }
    }

    pub fn finish_thread(&mut self, id: u64, retval: u64) {
        if let Some(t) = self.threads.get_mut(&id) {
            t.finished = true;
            t.retval = retval;
        }
    }

    pub fn get_retval(&self, id: u64) -> Option<u64> {
        let t = self.threads.get(&id)?;
        if t.finished {
            Some(t.retval)
        } else {
            None
        }
    }

    pub fn cond_init(&mut self, _va: u64) -> i32 {
        0
    }

    pub fn cond_signal(&mut self, _va: u64) -> i32 {
        0
    }

    pub fn cond_broadcast(&mut self, _va: u64) -> i32 {
        0
    }

    pub fn cond_wait(&mut self, _cond: u64, _mutex: u64) -> i32 {
        0
    }

    pub fn cond_destroy(&mut self, _va: u64) -> i32 {
        0
    }

    pub fn key_create(&mut self) -> u32 {
        let k = self.next_key;
        self.next_key += 1;
        self.keys.insert(k, 0);
        k
    }

    pub fn setspecific(&mut self, key: u32, val: u64) -> i32 {
        self.keys.insert(key, val);
        0
    }

    pub fn getspecific(&self, key: u32) -> u64 {
        self.keys.get(&key).copied().unwrap_or(0)
    }

    pub fn mutex_init(&mut self, va: u64) -> i32 {
        self.mutexes.insert(va, false);
        0
    }

    pub fn mutex_lock(&mut self, va: u64) -> i32 {
        self.mutexes.insert(va, true);
        0
    }

    pub fn mutex_unlock(&mut self, va: u64) -> i32 {
        self.mutexes.insert(va, false);
        0
    }

    pub fn mutex_destroy(&mut self, va: u64) -> i32 {
        self.mutexes.remove(&va);
        0
    }
}

#[derive(Debug, Clone)]
pub struct AudioStreamInfo {
    pub sample_rate: u32,
    pub channels: u32,
    pub started: bool,
    pub frames_written: u64,
}

#[derive(Default)]
pub struct AudioState {
    pub streams: HashMap<u64, AudioStreamInfo>,
    pub sl_engines: u64,
    next_stream_id: u64,
}

impl AudioState {
    pub fn new() -> Self {
        Self {
            streams: HashMap::new(),
            sl_engines: 0,
            next_stream_id: 1,
        }
    }

    pub fn create_stream(&mut self, sample_rate: u32, channels: u32) -> u64 {
        let id = self.next_stream_id;
        self.next_stream_id += 1;
        self.streams.insert(
            id,
            AudioStreamInfo {
                sample_rate,
                channels,
                started: false,
                frames_written: 0,
            },
        );
        id
    }

    pub fn start_stream(&mut self, id: u64) -> i32 {
        if let Some(s) = self.streams.get_mut(&id) {
            s.started = true;
            0
        } else {
            -899 // AAUDIO_ERROR_INVALID_HANDLE
        }
    }

    pub fn write_frames(&mut self, id: u64, frames: u64) -> i64 {
        if let Some(s) = self.streams.get_mut(&id) {
            s.frames_written = s.frames_written.saturating_add(frames);
            frames as i64
        } else {
            -899
        }
    }

    pub fn close_stream(&mut self, id: u64) -> i32 {
        self.streams.remove(&id);
        0
    }

    pub fn create_sl_engine(&mut self) -> u64 {
        self.sl_engines += 1;
        self.sl_engines
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum InputEvent {
    Motion {
        action: i32,
        x: f32,
        y: f32,
        pointer_id: i32,
    },
    Key {
        action: i32,
        keycode: i32,
    },
}

pub const AINPUT_EVENT_TYPE_KEY: i32 = 1;
pub const AINPUT_EVENT_TYPE_MOTION: i32 = 2;

#[derive(Default)]
pub struct InputQueueState {
    pending: VecDeque<InputEvent>,
    active_events: HashMap<u64, InputEvent>,
    next_event_id: u64,
}

impl InputQueueState {
    pub fn new() -> Self {
        Self {
            pending: VecDeque::new(),
            active_events: HashMap::new(),
            next_event_id: 1,
        }
    }

    pub fn push_motion(&mut self, action: i32, x: f32, y: f32, pointer_id: i32) {
        self.pending.push_back(InputEvent::Motion {
            action,
            x,
            y,
            pointer_id,
        });
    }

    pub fn push_key(&mut self, action: i32, keycode: i32) {
        self.pending.push_back(InputEvent::Key { action, keycode });
    }

    pub fn poll_event(&mut self) -> Option<u64> {
        let ev = self.pending.pop_front()?;
        let id = self.next_event_id;
        self.next_event_id += 1;
        self.active_events.insert(id, ev);
        Some(id)
    }

    pub fn finish_event(&mut self, id: u64) {
        self.active_events.remove(&id);
    }

    pub fn get(&self, id: u64) -> Option<&InputEvent> {
        self.active_events.get(&id)
    }
}
