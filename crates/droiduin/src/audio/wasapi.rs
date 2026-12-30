//! Windows audio output backend using `winmm` (`waveOut*`).
//!
//! Matches the `pipewire::Output` method contract used by `audio/mod.rs` with zero
//! extra crates. When no output device is available (`waveOutGetNumDevs() == 0`),
//! `connect()` returns `Err` so `audio/mod.rs` falls back to `Backend::Null`.

#![cfg(target_os = "windows")]

use std::ffi::c_void;
use std::io;
use std::ptr;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

use super::monotonic_nanos;
use super::stream::{Encoding, Format, Render, Stream};

const WAVE_MAPPER: u32 = u32::MAX;
const WAVE_FORMAT_PCM: u16 = 1;
const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
const MMSYSERR_NOERROR: u32 = 0;
const WHDR_DONE: u32 = 0x0000_0001;
const RING_BUFFERS: usize = 3;
const BUFFER_MS: u32 = 20;
const POLL_INTERVAL: Duration = Duration::from_millis(5);

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct WaveFormatEx {
    w_format_tag: u16,
    n_channels: u16,
    n_samples_per_sec: u32,
    n_avg_bytes_per_sec: u32,
    n_block_align: u16,
    w_bits_per_sample: u16,
    cb_size: u16,
}

#[repr(C)]
struct WaveHdr {
    lp_data: *mut u8,
    dw_buffer_length: u32,
    dw_bytes_recorded: u32,
    dw_user: usize,
    dw_flags: u32,
    dw_loops: u32,
    lp_next: *mut WaveHdr,
    reserved: usize,
}

type HWaveOut = *mut c_void;

#[link(name = "winmm")]
unsafe extern "system" {
    fn waveOutGetNumDevs() -> u32;
    fn waveOutOpen(
        phwo: *mut HWaveOut,
        u_device_id: u32,
        pwfx: *const WaveFormatEx,
        dw_callback: usize,
        dw_instance: usize,
        fdw_open: u32,
    ) -> u32;
    fn waveOutPrepareHeader(hwo: HWaveOut, pwh: *mut WaveHdr, cbwh: u32) -> u32;
    fn waveOutUnprepareHeader(hwo: HWaveOut, pwh: *mut WaveHdr, cbwh: u32) -> u32;
    fn waveOutWrite(hwo: HWaveOut, pwh: *mut WaveHdr, cbwh: u32) -> u32;
    fn waveOutReset(hwo: HWaveOut) -> u32;
    fn waveOutClose(hwo: HWaveOut) -> u32;
}

fn make_wave_format(fmt: Format) -> WaveFormatEx {
    let (tag, bits) = match fmt.encoding {
        Encoding::S16 => (WAVE_FORMAT_PCM, 16u16),
        Encoding::F32 => (WAVE_FORMAT_IEEE_FLOAT, 32u16),
    };
    let channels = fmt.channels.max(1) as u16;
    let block_align = channels * (bits / 8);
    WaveFormatEx {
        w_format_tag: tag,
        n_channels: channels,
        n_samples_per_sec: fmt.rate,
        n_avg_bytes_per_sec: fmt.rate.saturating_mul(block_align as u32),
        n_block_align: block_align,
        w_bits_per_sample: bits,
        cb_size: 0,
    }
}

struct ActiveStream {
    stream: Arc<Stream>,
    handle: HWaveOut,
    bufs: Vec<Box<[u8]>>,
    hdrs: Vec<Box<WaveHdr>>,
}

impl ActiveStream {
    fn open(stream: Arc<Stream>) -> io::Result<Self> {
        let wfx = make_wave_format(stream.format);
        let mut handle: HWaveOut = ptr::null_mut();
        let rc = unsafe {
            waveOutOpen(
                &mut handle,
                WAVE_MAPPER,
                &wfx,
                0,
                0,
                0,
            )
        };
        if rc != MMSYSERR_NOERROR || handle.is_null() {
            return Err(io::Error::other(format!("waveOutOpen failed ({rc})")));
        }
        let frames_per_buf = ((stream.format.rate * BUFFER_MS) / 1000).max(256) as usize;
        let buf_bytes = frames_per_buf * stream.format.frame_bytes();
        let mut bufs = Vec::with_capacity(RING_BUFFERS);
        let mut hdrs = Vec::with_capacity(RING_BUFFERS);
        for _ in 0..RING_BUFFERS {
            let mut data = vec![0u8; buf_bytes].into_boxed_slice();
            let mut hdr = Box::new(WaveHdr {
                lp_data: data.as_mut_ptr(),
                dw_buffer_length: buf_bytes as u32,
                dw_bytes_recorded: 0,
                dw_user: 0,
                dw_flags: 0,
                dw_loops: 0,
                lp_next: ptr::null_mut(),
                reserved: 0,
            });
            let prep = unsafe {
                waveOutPrepareHeader(handle, &mut *hdr, size_of::<WaveHdr>() as u32)
            };
            if prep != MMSYSERR_NOERROR {
                unsafe {
                    waveOutClose(handle);
                }
                return Err(io::Error::other(format!(
                    "waveOutPrepareHeader failed ({prep})"
                )));
            }
            // Mark initially ready so the first pump fills and submits it.
            hdr.dw_flags |= WHDR_DONE;
            bufs.push(data);
            hdrs.push(hdr);
        }
        Ok(Self {
            stream,
            handle,
            bufs,
            hdrs,
        })
    }

    fn pump(&mut self, now: i64) -> bool {
        let mut any_submitted = false;
        for (buf, hdr) in self.bufs.iter_mut().zip(self.hdrs.iter_mut()) {
            if hdr.dw_flags & WHDR_DONE == 0 {
                continue;
            }
            if self.stream.render(buf, now, 0) == Render::Idle {
                return false;
            }
            hdr.dw_buffer_length = buf.len() as u32;
            let rc = unsafe {
                waveOutWrite(self.handle, &mut **hdr, size_of::<WaveHdr>() as u32)
            };
            if rc == MMSYSERR_NOERROR {
                any_submitted = true;
            } else {
                return false;
            }
        }
        let _ = any_submitted;
        true
    }
}

impl Drop for ActiveStream {
    fn drop(&mut self) {
        unsafe {
            waveOutReset(self.handle);
            for hdr in &mut self.hdrs {
                waveOutUnprepareHeader(self.handle, &mut **hdr, size_of::<WaveHdr>() as u32);
            }
            waveOutClose(self.handle);
        }
    }
}

enum Command {
    Start(Arc<Stream>),
    Pause(u32),
    Remove(u32),
}

pub(super) struct Output {
    tx: Sender<Command>,
}

impl Output {
    pub(super) fn connect() -> io::Result<Self> {
        let devs = unsafe { waveOutGetNumDevs() };
        if devs == 0 {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "no Windows waveOut audio devices",
            ));
        }
        let (tx, rx) = mpsc::channel();
        thread::Builder::new()
            .name("droiduin-audio-win".into())
            .spawn(move || run(&rx))?;
        Ok(Self { tx })
    }

    pub(super) fn start(&self, stream: Arc<Stream>) {
        let _ = self.tx.send(Command::Start(stream));
    }

    pub(super) fn pause(&self, id: u32) {
        let _ = self.tx.send(Command::Pause(id));
    }

    pub(super) fn remove(&self, id: u32) {
        let _ = self.tx.send(Command::Remove(id));
    }
}

fn apply(cmd: Command, active: &mut Vec<ActiveStream>) {
    match cmd {
        Command::Start(stream) => {
            if !active.iter().any(|s| s.stream.id == stream.id) {
                match ActiveStream::open(stream) {
                    Ok(mut s) => {
                        if s.pump(monotonic_nanos()) {
                            active.push(s);
                        }
                    }
                    Err(e) => eprintln!("W/droiduin: audio: winmm open failed: {e}"),
                }
            }
        }
        Command::Pause(id) | Command::Remove(id) => {
            active.retain(|s| s.stream.id != id);
        }
    }
}

fn run(rx: &Receiver<Command>) {
    let mut active: Vec<ActiveStream> = Vec::new();
    loop {
        if active.is_empty() {
            match rx.recv() {
                Ok(cmd) => apply(cmd, &mut active),
                Err(_) => return,
            }
        }
        match rx.recv_timeout(POLL_INTERVAL) {
            Ok(cmd) => {
                apply(cmd, &mut active);
                while let Ok(cmd) = rx.try_recv() {
                    apply(cmd, &mut active);
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        let now = monotonic_nanos();
        active.retain_mut(|s| s.pump(now));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_pcm_and_float_wave_formats() {
        let s16 = make_wave_format(Format {
            encoding: Encoding::S16,
            channels: 2,
            rate: 48_000,
        });
        assert_eq!(s16.w_format_tag, WAVE_FORMAT_PCM);
        assert_eq!(s16.n_block_align, 4);
        assert_eq!(s16.n_avg_bytes_per_sec, 192_000);

        let f32 = make_wave_format(Format {
            encoding: Encoding::F32,
            channels: 2,
            rate: 44_100,
        });
        assert_eq!(f32.w_format_tag, WAVE_FORMAT_IEEE_FLOAT);
        assert_eq!(f32.n_block_align, 8);
        assert_eq!(f32.n_avg_bytes_per_sec, 352_800);
    }
}
