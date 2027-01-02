// SPDX-License-Identifier: GPL-3.0-or-later
//! Wiring tests for the M8 real-thread and media-codec backends:
//! `thread_runtime` routed through `HleRegistry` (real OS threads with
//! `SharedGuestMemory`, sync-table routing, cooperative fallback) and the
//! `AMediaCodec` HLE queue/dequeue path driven by `media_foundation` /
//! `ffmpeg_bridge` with the synthetic fallback.

use minidex_m8::arm64_jit::Arm64CpuState;
use minidex_m8::hle_thunks::HleRegistry;
use minidex_m8::media_codec::{CodecBackendKind, CodecBridge};
use minidex_m8::memory::{GuestMemory, PROT_READ, PROT_WRITE};
use minidex_m8::thread_runtime::{RuntimeConfig, SharedGuestMemory, ThreadRuntime};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

// -- ARM64 assembler helpers ------------------------------------------------

fn movz64(rd: u32, imm16: u16, hw: u32) -> u32 {
    0xD280_0000 | (hw << 21) | ((imm16 as u32) << 5) | rd
}
fn movk64(rd: u32, imm16: u16, hw: u32) -> u32 {
    0xF280_0000 | (hw << 21) | ((imm16 as u32) << 5) | rd
}
fn add_reg(rd: u32, rn: u32, rm: u32) -> u32 {
    0x8B00_0000 | (rm << 16) | (rn << 5) | rd
}
fn stp_pre(rt1: u32, rt2: u32, imm7: i32) -> u32 {
    0xA980_0000 | (((imm7 as u32) & 0x7F) << 15) | (rt2 << 10) | (31 << 5) | rt1
}
fn ldp_post(rt1: u32, rt2: u32, imm7: i32) -> u32 {
    0xA8C0_0000 | (((imm7 as u32) & 0x7F) << 15) | (rt2 << 10) | (31 << 5) | rt1
}
fn str_u64(rt: u32, rn: u32, off_bytes: u32) -> u32 {
    0xF900_0000 | ((off_bytes / 8) << 10) | (rn << 5) | rt
}
fn ret() -> u32 {
    0xD65F_03C0
}
fn load_imm64(rd: u32, val: u64) -> Vec<u32> {
    let mut out = Vec::new();
    out.push(movz64(rd, (val & 0xFFFF) as u16, 0));
    for hw in 1..4u32 {
        let imm = ((val >> (16 * hw)) & 0xFFFF) as u16;
        if imm != 0 {
            out.push(movk64(rd, imm, hw));
        }
    }
    out
}

/// Guest worker: doubles `x0` and stores the result at `result_va`.
fn worker_code(result_va: u64) -> Vec<u32> {
    let mut code = vec![stp_pre(29, 30, -2)];
    code.push(add_reg(0, 0, 0));
    code.extend(load_imm64(9, result_va));
    code.push(str_u64(0, 9, 0));
    code.push(ldp_post(29, 30, 2));
    code.push(ret());
    code
}

fn emit_shared(mem: &SharedGuestMemory, va: u64, insns: &[u32]) {
    let mut bytes = Vec::with_capacity(insns.len() * 4);
    for &w in insns {
        bytes.extend_from_slice(&w.to_le_bytes());
    }
    mem.alloc_at(va, bytes.len() as u64, PROT_READ | PROT_WRITE | 4)
        .unwrap();
    mem.write_bytes(va, &bytes).unwrap();
}

// -- HLE helpers -------------------------------------------------------------

fn fresh() -> (HleRegistry, GuestMemory, u64) {
    let mut mem = GuestMemory::new();
    let base = mem
        .alloc_at(0x1000_0000, 0x40000, PROT_READ | PROT_WRITE)
        .unwrap();
    (HleRegistry::new(), mem, base + 0x1000)
}

fn call_args(hle: &mut HleRegistry, mem: &mut GuestMemory, symbol: &str, args: &[u64]) -> u64 {
    let mut cpu = Arm64CpuState::default();
    for (i, &a) in args.iter().enumerate() {
        cpu.x[i] = a;
    }
    hle.dispatch(symbol, &mut cpu, mem, None, None);
    cpu.x[0]
}

fn put_str(mem: &mut GuestMemory, at: u64, s: &str) -> u64 {
    mem.write_cstr(at, s).unwrap();
    at
}

// -- Codec bridge ------------------------------------------------------------

#[test]
fn codec_bridge_decoder_encoder_and_synthetic_fallback() {
    // Decoder with a small H.264 keyframe access unit.
    let mut dec = CodecBridge::new("video/avc", false);
    assert_eq!(dec.backend_kind(), CodecBackendKind::Unconfigured);
    dec.configure(64, 64, None, None);
    dec.start();
    assert!(dec.is_started());
    assert_ne!(dec.backend_kind(), CodecBackendKind::Unconfigured);
    let au = [0u8, 0, 0, 1, 0x65, 0x88, 0x84, 0x21, 0x10, 0x20, 0x30];
    dec.queue_input(&au, 1000);
    let sample = dec.next_output().expect("decoder must emit a frame");
    assert_eq!(sample.pts_us, 1000);
    assert_eq!(sample.data.len(), 64 * 64 * 4);
    assert_eq!(dec.samples_in(), 1);
    assert_eq!(dec.samples_out(), 1);
    // Empty input is ignored like a flag-only queue call.
    dec.queue_input(&[], 2000);
    assert!(dec.next_output().is_none());
    dec.signal_eos();
    let _ = dec.drain();
    dec.stop();
    assert!(!dec.is_started());
    assert_eq!(dec.backend_kind(), CodecBackendKind::Unconfigured);

    // Encoder fed an NV12 frame.
    let mut enc = CodecBridge::new("video/avc", true);
    assert!(enc.is_encoder());
    enc.configure(64, 64, Some(500_000), Some(30.0));
    enc.start();
    assert_ne!(enc.backend_kind(), CodecBackendKind::Unconfigured);
    let nv12 = vec![0x80u8; 64 * 64 * 3 / 2];
    enc.queue_input(&nv12, 33_333);
    let unit = enc.next_output().expect("encoder must emit an access unit");
    assert!(!unit.data.is_empty());
    assert_eq!(unit.pts_us, 33_333);
    // RGBA input is converted for the backend.
    let rgba = vec![0xFFu8; 64 * 64 * 4];
    enc.queue_input(&rgba, 66_666);
    assert!(enc.next_output().is_some());
    // Wrong-sized payload falls back to a synthetic access unit.
    let before = enc.fallback_events();
    enc.queue_input(&[1u8, 2, 3], 99_999);
    assert!(enc.next_output().is_some());
    assert!(enc.fallback_events() > before);
    let drained = enc.drain();
    let _ = drained;
    enc.reset();
    assert_eq!(enc.pending_len(), 0);
    enc.stop();

    // Unsupported (audio) mime uses the synthetic fallback deterministically.
    let mut audio = CodecBridge::new("audio/mp4a-latm", false);
    audio.configure(16, 16, None, None);
    audio.start();
    assert_eq!(audio.backend_kind(), CodecBackendKind::Synthetic);
    audio.queue_input(&[1, 2, 3, 4], 500);
    let frame = audio.next_output().expect("synthetic decoder frame");
    assert_eq!(frame.data.len(), 16 * 16 * 4);
    assert_eq!(frame.pts_us, 500);
    assert_eq!(audio.backend_kind().name(), "synthetic");
}

#[test]
fn hle_mediacodec_queue_dequeue_returns_backend_frames() {
    let (mut hle, mut mem, s) = fresh();

    let mime = put_str(&mut mem, s, "video/avc");
    let codec = call_args(
        &mut hle,
        &mut mem,
        "AMediaCodec_createDecoderByType",
        &[mime],
    );
    assert_ne!(codec, 0);
    let fmt = call_args(&mut hle, &mut mem, "AMediaFormat_new", &[]);
    let k_w = put_str(&mut mem, s + 0x20, "width");
    let k_h = put_str(&mut mem, s + 0x40, "height");
    let k_bitrate = put_str(&mut mem, s + 0x60, "bitrate");
    call_args(&mut hle, &mut mem, "AMediaFormat_setInt32", &[fmt, k_w, 32]);
    call_args(&mut hle, &mut mem, "AMediaFormat_setInt32", &[fmt, k_h, 32]);
    assert_eq!(
        call_args(
            &mut hle,
            &mut mem,
            "AMediaCodec_configure",
            &[codec, fmt, 0, 0, 0]
        ),
        0
    );
    assert_eq!(
        call_args(&mut hle, &mut mem, "AMediaCodec_start", &[codec]),
        0
    );

    let size_slot = s + 0x80;
    let in_buf = call_args(
        &mut hle,
        &mut mem,
        "AMediaCodec_getInputBuffer",
        &[codec, 0, size_slot],
    );
    assert_ne!(in_buf, 0);
    assert_eq!(mem.read_u64(size_slot).unwrap(), 256 * 1024);

    // Queue one Annex-B keyframe through the guest input buffer.
    let au = [0u8, 0, 0, 1, 0x65, 0x88, 0x84, 0x21, 0x10, 0x20, 0x30];
    mem.write_bytes(in_buf, &au).unwrap();
    assert_eq!(
        call_args(
            &mut hle,
            &mut mem,
            "AMediaCodec_queueInputBuffer",
            &[codec, 0, 0, au.len() as u64, 12_345, 0]
        ),
        0
    );

    let info = s + 0xA0;
    let idx = call_args(
        &mut hle,
        &mut mem,
        "AMediaCodec_dequeueOutputBuffer",
        &[codec, info, 0],
    );
    assert!(
        idx != u64::MAX && (idx as i64) >= 0,
        "expected a frame, got {idx}"
    );
    let out_size = mem.read_u32(info + 4).unwrap() as usize;
    assert_eq!(out_size, 32 * 32 * 4);
    assert_eq!(mem.read_u64(info + 8).unwrap() as i64, 12_345);
    let flags = mem.read_u32(info + 16).unwrap();
    assert_eq!(flags & 1, 1, "keyframe flag");
    let out_buf = call_args(
        &mut hle,
        &mut mem,
        "AMediaCodec_getOutputBuffer",
        &[codec, idx, size_slot],
    );
    assert_ne!(out_buf, 0);
    let mut first_pixels = [0u8; 8];
    mem.read_bytes(out_buf, &mut first_pixels).unwrap();
    assert_ne!(&first_pixels[..], &[0u8; 8][..]);
    assert_eq!(
        call_args(
            &mut hle,
            &mut mem,
            "AMediaCodec_releaseOutputBuffer",
            &[codec, idx, 0]
        ),
        0
    );
    // Nothing else pending except try-again-later.
    assert_eq!(
        call_args(
            &mut hle,
            &mut mem,
            "AMediaCodec_dequeueOutputBuffer",
            &[codec, info, 0]
        ),
        (-1i64) as u64
    );

    // EOS drains as a zero-size buffer with the EOS flag.
    assert_eq!(
        call_args(
            &mut hle,
            &mut mem,
            "AMediaCodec_queueInputBuffer",
            &[codec, 0, 0, 0, 0, 4]
        ),
        0
    );
    assert_eq!(
        call_args(
            &mut hle,
            &mut mem,
            "AMediaCodec_dequeueOutputBuffer",
            &[codec, info, 0]
        ),
        0
    );
    assert_eq!(mem.read_u32(info + 16).unwrap() & 4, 4);
    assert_eq!(
        call_args(
            &mut hle,
            &mut mem,
            "AMediaCodec_dequeueOutputBuffer",
            &[codec, info, 0]
        ),
        (-1i64) as u64
    );
    assert_eq!(
        call_args(&mut hle, &mut mem, "AMediaCodec_stop", &[codec]),
        0
    );
    assert_eq!(
        call_args(&mut hle, &mut mem, "AMediaCodec_release", &[codec]),
        0
    );

    // Unsupported audio mime still returns synthetic frames through HLE.
    let audio_mime = put_str(&mut mem, s + 0xC0, "audio/mp4a-latm");
    let audio = call_args(
        &mut hle,
        &mut mem,
        "AMediaCodec_createDecoderByType",
        &[audio_mime],
    );
    assert_ne!(audio, 0);
    let afmt = call_args(&mut hle, &mut mem, "AMediaFormat_new", &[]);
    call_args(&mut hle, &mut mem, "AMediaFormat_setInt32", &[afmt, k_w, 8]);
    call_args(&mut hle, &mut mem, "AMediaFormat_setInt32", &[afmt, k_h, 8]);
    assert_eq!(
        call_args(
            &mut hle,
            &mut mem,
            "AMediaCodec_configure",
            &[audio, afmt, 0, 0, 0]
        ),
        0
    );
    assert_eq!(
        call_args(&mut hle, &mut mem, "AMediaCodec_start", &[audio]),
        0
    );
    let ain = call_args(
        &mut hle,
        &mut mem,
        "AMediaCodec_getInputBuffer",
        &[audio, 0, size_slot],
    );
    mem.write_bytes(ain, &[9u8, 8, 7, 6]).unwrap();
    assert_eq!(
        call_args(
            &mut hle,
            &mut mem,
            "AMediaCodec_queueInputBuffer",
            &[audio, 0, 0, 4, 777, 0]
        ),
        0
    );
    let aidx = call_args(
        &mut hle,
        &mut mem,
        "AMediaCodec_dequeueOutputBuffer",
        &[audio, info, 0],
    );
    assert!((aidx as i64) >= 0);
    assert_eq!(mem.read_u32(info + 4).unwrap() as usize, 8 * 8 * 4);
    assert_eq!(mem.read_u64(info + 8).unwrap() as i64, 777);

    // Encoder round-trip through HLE.
    let enc_mime = put_str(&mut mem, s + 0xE0, "video/avc");
    let enc = call_args(
        &mut hle,
        &mut mem,
        "AMediaCodec_createEncoderByType",
        &[enc_mime],
    );
    assert_ne!(enc, 0);
    let efmt = call_args(&mut hle, &mut mem, "AMediaFormat_new", &[]);
    call_args(
        &mut hle,
        &mut mem,
        "AMediaFormat_setInt32",
        &[efmt, k_w, 16],
    );
    call_args(
        &mut hle,
        &mut mem,
        "AMediaFormat_setInt32",
        &[efmt, k_h, 16],
    );
    call_args(
        &mut hle,
        &mut mem,
        "AMediaFormat_setInt32",
        &[efmt, k_bitrate, 400_000],
    );
    assert_eq!(
        call_args(
            &mut hle,
            &mut mem,
            "AMediaCodec_configure",
            &[enc, efmt, 0, 0, 0]
        ),
        0
    );
    assert_eq!(
        call_args(&mut hle, &mut mem, "AMediaCodec_start", &[enc]),
        0
    );
    let ein = call_args(
        &mut hle,
        &mut mem,
        "AMediaCodec_getInputBuffer",
        &[enc, 0, size_slot],
    );
    let nv12 = vec![0x40u8; 16 * 16 * 3 / 2];
    mem.write_bytes(ein, &nv12).unwrap();
    assert_eq!(
        call_args(
            &mut hle,
            &mut mem,
            "AMediaCodec_queueInputBuffer",
            &[enc, 0, 0, nv12.len() as u64, 4321, 0]
        ),
        0
    );
    let eidx = call_args(
        &mut hle,
        &mut mem,
        "AMediaCodec_dequeueOutputBuffer",
        &[enc, info, 0],
    );
    assert!((eidx as i64) >= 0);
    assert!(
        mem.read_u32(info + 4).unwrap() > 0,
        "encoded access unit size"
    );
    assert_eq!(mem.read_u64(info + 8).unwrap() as i64, 4321);
}

// -- Thread runtime wiring ---------------------------------------------------

#[test]
fn hle_pthread_create_spawns_real_os_thread_over_shared_memory() {
    let mem = SharedGuestMemory::new();
    mem.alloc_at(0x0050_0000, 0x4000, PROT_READ | PROT_WRITE)
        .unwrap();
    let tid_va = 0x0050_0000u64;
    let retval_va = 0x0050_0010u64;
    let result_va = 0x0050_0020u64;
    let mutex_va = 0x0050_0100u64;
    let entry_va = 0x0040_0000u64;
    emit_shared(&mem, entry_va, &worker_code(result_va));

    let mut hle = HleRegistry::with_shared_memory(mem.clone());
    assert!(hle.thread_memory_shared());
    let rt = hle.thread_runtime().expect("runtime attached").clone();

    // pthread_create(&tid, NULL, entry, 21)
    let mut cpu = Arm64CpuState::default();
    cpu.x[0] = tid_va;
    cpu.x[2] = entry_va;
    cpu.x[3] = 21;
    assert!(hle.dispatch_threaded("pthread_create", &mut cpu));
    assert_eq!(cpu.x[0], 0);
    let tid = mem.read_u64(tid_va).unwrap();
    assert_ne!(tid, 0);

    // pthread_join(tid, &retval)
    let mut cpu = Arm64CpuState::default();
    cpu.x[0] = tid;
    cpu.x[1] = retval_va;
    assert!(hle.dispatch_threaded("pthread_join", &mut cpu));
    assert_eq!(cpu.x[0], 0);
    assert_eq!(mem.read_u64(retval_va).unwrap(), 42);
    assert_eq!(
        mem.read_u64(result_va).unwrap(),
        42,
        "worker wrote shared memory"
    );

    let stats = rt.stats();
    assert_eq!(stats.threads_spawned, 1);
    assert_eq!(stats.os_threads_spawned, 1);
    assert_eq!(stats.joins, 1);
    assert_eq!(stats.threads_finished, 1);

    // pthread mutex calls route through the runtime's MutexTable.
    let mut cpu = Arm64CpuState::default();
    cpu.x[0] = mutex_va;
    assert!(hle.dispatch_threaded("pthread_mutex_init", &mut cpu));
    assert_eq!(cpu.x[0], 0);
    let mut cpu = Arm64CpuState::default();
    cpu.x[0] = mutex_va;
    assert!(hle.dispatch_threaded("pthread_mutex_lock", &mut cpu));
    assert_eq!(cpu.x[0], 0);
    assert!(rt.mutexes().is_locked(mutex_va));
    let mut cpu = Arm64CpuState::default();
    cpu.x[0] = mutex_va;
    assert!(hle.dispatch_threaded("pthread_mutex_unlock", &mut cpu));
    assert_eq!(cpu.x[0], 0);
    assert!(!rt.mutexes().is_locked(mutex_va));
    assert!(rt.mutexes().lock_calls() >= 1);

    // pthread_self reports the main-thread id while workers report their own.
    let mut cpu = Arm64CpuState::default();
    assert!(hle.dispatch_threaded("pthread_self", &mut cpu));
    assert_ne!(cpu.x[0], 0);

    // Non-thread symbols still dispatch against the shared guest memory.
    let s = 0x0050_0200u64;
    mem.write_cstr(s, "video/avc").unwrap();
    let mut cpu = Arm64CpuState::default();
    cpu.x[0] = s;
    assert!(hle.dispatch_threaded("AMediaCodec_createDecoderByType", &mut cpu));
    assert_ne!(cpu.x[0], 0);
}

#[test]
fn hle_pthread_cooperative_fallback_without_shared_memory() {
    // No runtime attached: the classic cooperative PthreadState handles spawn.
    let (mut hle, mut mem, s) = fresh();
    let entry_va = s + 0x1000;
    let out_tid = s;
    assert_eq!(
        call_args(
            &mut hle,
            &mut mem,
            "pthread_create",
            &[out_tid, 0, entry_va, 7]
        ),
        0
    );
    let tid = mem.read_u64(out_tid).unwrap();
    assert_ne!(tid, 0);
    assert_eq!(hle.pthread.threads_created, 1);

    // Runtime attached for sync tables only: spawn stays cooperative.
    let rt = ThreadRuntime::new();
    let mut hle = HleRegistry::with_thread_runtime(rt.clone());
    let mut guest = GuestMemory::new();
    let base = guest
        .alloc_at(0x1000_0000, 0x40000, PROT_READ | PROT_WRITE)
        .unwrap()
        + 0x1000;
    let out = base;
    let mut cpu = Arm64CpuState::default();
    cpu.x[0] = out;
    cpu.x[2] = base + 0x1000;
    cpu.x[3] = 9;
    hle.dispatch("pthread_create", &mut cpu, &mut guest, None, None);
    assert_eq!(cpu.x[0], 0);
    assert_ne!(guest.read_u64(out).unwrap(), 0);
    assert_eq!(hle.pthread.threads_created, 1);
    assert_eq!(
        rt.stats().threads_spawned,
        0,
        "no OS thread without shared memory"
    );

    // Mutex routing still reaches the runtime tables.
    let mut cpu = Arm64CpuState::default();
    cpu.x[0] = base + 0x100;
    hle.dispatch("pthread_mutex_init", &mut cpu, &mut guest, None, None);
    cpu.x[0] = base + 0x100;
    hle.dispatch("pthread_mutex_lock", &mut cpu, &mut guest, None, None);
    assert_eq!(cpu.x[0], 0);
    assert!(rt.mutexes().is_locked(base + 0x100));
    cpu.x[0] = base + 0x100;
    hle.dispatch("pthread_mutex_unlock", &mut cpu, &mut guest, None, None);
    assert!(!rt.mutexes().is_locked(base + 0x100));
}

#[test]
fn hle_threaded_dispatch_honours_force_cooperative_runtime() {
    let mem = SharedGuestMemory::new();
    mem.alloc_at(0x0050_0000, 0x4000, PROT_READ | PROT_WRITE)
        .unwrap();
    let tid_va = 0x0050_0000u64;
    let retval_va = 0x0050_0010u64;
    let result_va = 0x0050_0020u64;
    let entry_va = 0x0040_0000u64;
    emit_shared(&mem, entry_va, &worker_code(result_va));

    let cfg = RuntimeConfig {
        force_cooperative: true,
        ..RuntimeConfig::default()
    };
    let rt = ThreadRuntime::new_with_memory(mem.clone(), cfg);
    let mut hle = HleRegistry::new();
    hle.attach_shared_thread_runtime(rt.clone());

    let mut cpu = Arm64CpuState::default();
    cpu.x[0] = tid_va;
    cpu.x[2] = entry_va;
    cpu.x[3] = 21;
    assert!(hle.dispatch_threaded("pthread_create", &mut cpu));
    assert_eq!(cpu.x[0], 0);
    let tid = mem.read_u64(tid_va).unwrap();
    assert_ne!(tid, 0);

    let mut cpu = Arm64CpuState::default();
    cpu.x[0] = tid;
    cpu.x[1] = retval_va;
    assert!(hle.dispatch_threaded("pthread_join", &mut cpu));
    assert_eq!(cpu.x[0], 0);
    assert_eq!(mem.read_u64(retval_va).unwrap(), 42);
    assert_eq!(mem.read_u64(result_va).unwrap(), 42);

    let stats = rt.stats();
    assert_eq!(stats.os_threads_spawned, 0);
    assert_eq!(stats.cooperative_threads, 1);
    assert_eq!(stats.threads_spawned, 1);
}

#[test]
fn hle_threaded_dispatch_join_unknown_tid_returns_esrch() {
    let mem = SharedGuestMemory::new();
    let mut hle = HleRegistry::with_shared_memory(mem);
    let mut cpu = Arm64CpuState::default();
    cpu.x[0] = 12345;
    assert!(hle.dispatch_threaded("pthread_join", &mut cpu));
    assert_eq!(cpu.x[0], 3, "ESRCH for an unknown thread id");
    // No runtime attached: dispatch_threaded reports false.
    let mut plain = HleRegistry::new();
    assert!(!plain.dispatch_threaded("pthread_self", &mut cpu));
}

#[test]
fn hle_threaded_futex_wait_timeout_uses_shared_memory() {
    let mem = SharedGuestMemory::new();
    mem.alloc_at(0x0050_0000, 0x1000, PROT_READ | PROT_WRITE)
        .unwrap();
    let word = 0x0050_0000u64;
    mem.write_u32(word, 7).unwrap();
    let mut hle = HleRegistry::with_shared_memory(mem);

    // Mismatched expected value -> EAGAIN without blocking.
    let mut cpu = Arm64CpuState::default();
    cpu.x[0] = word;
    cpu.x[1] = 8;
    cpu.x[2] = 100;
    assert!(hle.dispatch_threaded("futex_wait", &mut cpu));
    assert_eq!(cpu.x[0], 11, "EAGAIN");

    // Matching word with a short timeout -> ETIMEDOUT.
    let mut cpu = Arm64CpuState::default();
    cpu.x[0] = word;
    cpu.x[1] = 7;
    cpu.x[2] = 25;
    let start = std::time::Instant::now();
    assert!(hle.dispatch_threaded("futex_wait", &mut cpu));
    assert_eq!(cpu.x[0], 110, "ETIMEDOUT");
    assert!(start.elapsed() >= Duration::from_millis(10));
}

#[test]
fn hle_sqlite_version_hooks_and_existing_open_exec_stay_green() {
    let (mut hle, mut mem, s) = fresh();
    let ver = call_args(&mut hle, &mut mem, "sqlite3_libversion", &[]);
    assert_ne!(ver, 0);
    let ver_str = mem.read_cstr(ver, 64).unwrap_or_default();
    assert!(ver_str.contains('.'), "version string: {ver_str}");
    let num = call_args(&mut hle, &mut mem, "sqlite3_libversion_number", &[]);
    assert!(num >= 3_000_000, "version number {num}");
    assert_eq!(call_args(&mut hle, &mut mem, "sqlite3_free", &[0]), 0);

    // The pure-Rust SqliteEngine arms (open/exec/close) are untouched.
    let path = put_str(&mut mem, s, ":memory:");
    let ppdb = s + 0x40;
    assert_eq!(
        call_args(&mut hle, &mut mem, "sqlite3_open", &[path, ppdb]),
        0
    );
    let db = mem.read_u64(ppdb).unwrap();
    assert_ne!(db, 0);
    let ddl = put_str(&mut mem, s + 0x80, "CREATE TABLE t (a, b)");
    assert_eq!(
        call_args(&mut hle, &mut mem, "sqlite3_exec", &[db, ddl, 0, 0, 0]),
        0
    );
    let ins = put_str(&mut mem, s + 0x100, "INSERT INTO t VALUES ('x', '1')");
    assert_eq!(
        call_args(&mut hle, &mut mem, "sqlite3_exec", &[db, ins, 0, 0, 0]),
        0
    );
    assert_eq!(call_args(&mut hle, &mut mem, "sqlite3_close", &[db]), 0);
}


#[test]
fn hle_pthread_cond_timedwait_honours_absolute_realtime_deadline() {
    let mem = SharedGuestMemory::new();
    mem.alloc_at(0x0050_0000, 0x4000, PROT_READ | PROT_WRITE)
        .unwrap();
    let mutex_va = 0x0050_0000u64;
    let cond_va = 0x0050_0040u64;
    let ts_va = 0x0050_0100u64;
    let mut hle = HleRegistry::with_shared_memory(mem.clone());
    let rt = hle.thread_runtime().expect("runtime").clone();

    let mut cpu = Arm64CpuState::default();
    cpu.x[0] = mutex_va;
    assert!(hle.dispatch_threaded("pthread_mutex_init", &mut cpu));
    assert_eq!(cpu.x[0], 0);
    let mut cpu = Arm64CpuState::default();
    cpu.x[0] = cond_va;
    assert!(hle.dispatch_threaded("pthread_cond_init", &mut cpu));
    assert_eq!(cpu.x[0], 0);
    let mut cpu = Arm64CpuState::default();
    cpu.x[0] = mutex_va;
    assert!(hle.dispatch_threaded("pthread_mutex_lock", &mut cpu));
    assert_eq!(cpu.x[0], 0);

    // The guest passes an absolute CLOCK_REALTIME deadline ~25ms from now.
    let deadline = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        + Duration::from_millis(25);
    mem.write_u64(ts_va, deadline.as_secs()).unwrap();
    mem.write_u64(ts_va + 8, deadline.subsec_nanos() as u64)
        .unwrap();
    let start = std::time::Instant::now();
    let mut cpu = Arm64CpuState::default();
    cpu.x[0] = cond_va;
    cpu.x[1] = mutex_va;
    cpu.x[2] = ts_va;
    assert!(hle.dispatch_threaded("pthread_cond_timedwait", &mut cpu));
    assert_eq!(cpu.x[0], 110, "ETIMEDOUT");
    let elapsed = start.elapsed();
    assert!(
        elapsed >= Duration::from_millis(10) && elapsed < Duration::from_secs(2),
        "timed wait should use the absolute deadline, elapsed {elapsed:?}"
    );
    assert!(
        rt.mutexes().is_locked(mutex_va),
        "timedwait must reacquire the mutex"
    );
    let mut cpu = Arm64CpuState::default();
    cpu.x[0] = mutex_va;
    assert!(hle.dispatch_threaded("pthread_mutex_unlock", &mut cpu));
    assert_eq!(cpu.x[0], 0);
}

#[test]
fn hle_threaded_dispatch_detach_reaps_real_os_thread() {
    let mem = SharedGuestMemory::new();
    mem.alloc_at(0x0050_0000, 0x4000, PROT_READ | PROT_WRITE)
        .unwrap();
    let tid_va = 0x0050_0000u64;
    let result_va = 0x0050_0020u64;
    let entry_va = 0x0040_0000u64;
    emit_shared(&mem, entry_va, &worker_code(result_va));
    let mut hle = HleRegistry::with_shared_memory(mem.clone());
    let rt = hle.thread_runtime().expect("runtime").clone();

    let mut cpu = Arm64CpuState::default();
    cpu.x[0] = tid_va;
    cpu.x[2] = entry_va;
    cpu.x[3] = 13;
    assert!(hle.dispatch_threaded("pthread_create", &mut cpu));
    assert_eq!(cpu.x[0], 0);
    let tid = mem.read_u64(tid_va).unwrap();
    assert_ne!(tid, 0);

    let mut cpu = Arm64CpuState::default();
    cpu.x[0] = tid;
    assert!(hle.dispatch_threaded("pthread_detach", &mut cpu));
    assert_eq!(cpu.x[0], 0);
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    while (rt.thread_info(tid).is_some() || mem.read_u64(result_va).unwrap() != 26)
        && std::time::Instant::now() < deadline
    {
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(mem.read_u64(result_va).unwrap(), 26);
    assert!(
        rt.thread_info(tid).is_none(),
        "detached thread record must be reaped"
    );
    // Detaching twice (or joining a detached tid) reports ESRCH.
    let mut cpu = Arm64CpuState::default();
    cpu.x[0] = tid;
    assert!(hle.dispatch_threaded("pthread_detach", &mut cpu));
    assert_eq!(cpu.x[0], 3);
    let mut cpu = Arm64CpuState::default();
    cpu.x[0] = tid;
    assert!(hle.dispatch_threaded("pthread_join", &mut cpu));
    assert_eq!(cpu.x[0], 3);
    assert_eq!(rt.live_thread_count(), 0);
}
