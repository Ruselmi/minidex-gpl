//! WASAPI audio output backend scaffold for Windows (stage 6).
//!
//! Matches the `pipewire::Output` method contract used by `audio/mod.rs`. Until the
//! full WASAPI COM render loop is implemented, `connect()` returns `Err` so `audio/mod.rs`
//! cleanly falls back to `Backend::Null` (real-time paced silent sink).

#![cfg(target_os = "windows")]

use std::io;
use std::sync::Arc;

use super::stream::Stream;

pub(super) struct Output;

impl Output {
    pub(super) fn connect() -> io::Result<Self> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "WASAPI render thread pending stage 6b",
        ))
    }

    pub(super) fn start(&self, _stream: Arc<Stream>) {}

    pub(super) fn pause(&self, _id: u32) {}

    pub(super) fn remove(&self, _id: u32) {}
}
