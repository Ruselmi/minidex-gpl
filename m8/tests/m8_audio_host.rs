// SPDX-License-Identifier: GPL-3.0-or-later
//! Portable tests for host audio format conversion, queueing, pacing and the
//! WASAPI backend state machine.

use minidex_m8::audio_host::{
    encode_pcm, frames_writable, idle_wait_delay, pacing_delay, parse_wave_format, BackendPolicy,
    BackendState, BackendStateMachine, DeviceFormat, HostAudioOutput, PcmConverter, PcmFormat,
    PcmQueue,
};
use std::time::{Duration, Instant};

fn wave_format_pcm(channels: u16, sample_rate: u32, bits: u16) -> Vec<u8> {
    let block_align = channels * (bits / 8);
    let byte_rate = sample_rate * block_align as u32;
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&channels.to_le_bytes());
    bytes.extend_from_slice(&sample_rate.to_le_bytes());
    bytes.extend_from_slice(&byte_rate.to_le_bytes());
    bytes.extend_from_slice(&block_align.to_le_bytes());
    bytes.extend_from_slice(&bits.to_le_bytes());
    bytes.extend_from_slice(&0u16.to_le_bytes());
    bytes
}

fn wave_format_extensible(channels: u16, sample_rate: u32, bits: u16, subformat: [u8; 16]) -> Vec<u8> {
    let block_align = channels * (bits / 8);
    let byte_rate = sample_rate * block_align as u32;
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&0xfffeu16.to_le_bytes());
    bytes.extend_from_slice(&channels.to_le_bytes());
    bytes.extend_from_slice(&sample_rate.to_le_bytes());
    bytes.extend_from_slice(&byte_rate.to_le_bytes());
    bytes.extend_from_slice(&block_align.to_le_bytes());
    bytes.extend_from_slice(&bits.to_le_bytes());
    bytes.extend_from_slice(&22u16.to_le_bytes());
    bytes.extend_from_slice(&bits.to_le_bytes());
    bytes.extend_from_slice(&3u32.to_le_bytes());
    bytes.extend_from_slice(&subformat);
    bytes
}

const SUBTYPE_PCM: [u8; 16] = [
    0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71,
];
const SUBTYPE_FLOAT: [u8; 16] = [
    0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71,
];

#[test]
fn parse_wave_format_recognizes_pcm_and_float() {
    let fmt = parse_wave_format(&wave_format_pcm(2, 48_000, 16)).unwrap();
    assert_eq!(
        fmt,
        DeviceFormat {
            sample_rate: 48_000,
            channels: 2,
            format: PcmFormat::I16,
            channel_mask: 0,
        }
    );

    let fmt = parse_wave_format(&wave_format_pcm(1, 22_050, 24)).unwrap();
    assert_eq!(fmt.format, PcmFormat::I24);
    assert_eq!(fmt.sample_rate, 22_050);

    let mut float_bytes = Vec::new();
    float_bytes.extend_from_slice(&3u16.to_le_bytes());
    float_bytes.extend_from_slice(&2u16.to_le_bytes());
    float_bytes.extend_from_slice(&44_100u32.to_le_bytes());
    float_bytes.extend_from_slice(&(44_100u32 * 8).to_le_bytes());
    float_bytes.extend_from_slice(&8u16.to_le_bytes());
    float_bytes.extend_from_slice(&32u16.to_le_bytes());
    float_bytes.extend_from_slice(&0u16.to_le_bytes());
    let fmt = parse_wave_format(&float_bytes).unwrap();
    assert_eq!(fmt.format, PcmFormat::F32);
    assert_eq!(fmt.sample_rate, 44_100);

    let ext = parse_wave_format(&wave_format_extensible(2, 48_000, 32, SUBTYPE_FLOAT)).unwrap();
    assert_eq!(ext.format, PcmFormat::F32);
    assert_eq!(ext.channel_mask, 3);

    let ext_pcm = parse_wave_format(&wave_format_extensible(2, 48_000, 16, SUBTYPE_PCM)).unwrap();
    assert_eq!(ext_pcm.format, PcmFormat::I16);
}

#[test]
fn parse_wave_format_rejects_invalid_or_unsupported() {
    assert!(parse_wave_format(&[]).is_none());
    assert!(parse_wave_format(&wave_format_pcm(0, 48_000, 16)).is_none());
    assert!(parse_wave_format(&wave_format_pcm(2, 0, 16)).is_none());
    assert!(parse_wave_format(&wave_format_pcm(2, 48_000, 8)).is_none());
    let mut bad = wave_format_pcm(2, 48_000, 16);
    bad[12] = 2; // block_align 2 is wrong for stereo 16-bit
    assert!(parse_wave_format(&bad).is_none());
    let mut bad_ext = wave_format_extensible(2, 48_000, 32, [9u8; 16]);
    assert!(parse_wave_format(&bad_ext).is_none());
    bad_ext.truncate(30);
    assert!(parse_wave_format(&bad_ext).is_none());
}

#[test]
fn encode_pcm_supports_all_formats_and_clamps() {
    let samples = [0.0f32, 1.0, -1.0, 0.5, f32::NAN];
    let mut out = Vec::new();
    encode_pcm(&samples, PcmFormat::I16, &mut out);
    let decoded: Vec<i16> = out
        .chunks_exact(2)
        .map(|c| i16::from_le_bytes([c[0], c[1]]))
        .collect();
    assert_eq!(decoded, vec![0, 32_767, -32_767, 16_384, 0]);

    out.clear();
    encode_pcm(&samples, PcmFormat::F32, &mut out);
    assert_eq!(out.len(), samples.len() * 4);
    let f0 = f32::from_le_bytes(out[0..4].try_into().unwrap());
    let f1 = f32::from_le_bytes(out[4..8].try_into().unwrap());
    let f4 = f32::from_le_bytes(out[16..20].try_into().unwrap());
    assert_eq!(f0, 0.0);
    assert_eq!(f1, 1.0);
    assert_eq!(f4, 0.0);

    out.clear();
    encode_pcm(&samples, PcmFormat::I24, &mut out);
    assert_eq!(out.len(), samples.len() * 3);
    assert_eq!(&out[0..3], &[0, 0, 0]);
    assert_eq!(&out[3..6], &[0xff, 0xff, 0x7f]);

    out.clear();
    encode_pcm(&samples, PcmFormat::I32, &mut out);
    assert_eq!(out.len(), samples.len() * 4);
    let q = i32::from_le_bytes(out[4..8].try_into().unwrap());
    assert_eq!(q, 2_147_483_647);
}

fn stereo_48k_dst() -> DeviceFormat {
    DeviceFormat {
        sample_rate: 48_000,
        channels: 2,
        format: PcmFormat::F32,
        channel_mask: 3,
    }
}

fn mono_dst(rate: u32) -> DeviceFormat {
    DeviceFormat {
        sample_rate: rate,
        channels: 1,
        format: PcmFormat::F32,
        channel_mask: 4,
    }
}

#[test]
fn converter_passthrough_streams_chunks_without_dropping_frames() {
    let mut conv = PcmConverter::new(stereo_48k_dst());
    let mut out = Vec::new();
    conv.convert(&[0.1, -0.1, 0.2, -0.2], &mut out); // 2 frames
    assert_eq!(out, vec![0.1, -0.1]); // last frame held for interpolation
    out.clear();
    conv.convert(&[0.3, -0.3], &mut out); // 1 frame
    assert_eq!(out, vec![0.2, -0.2]);
    out.clear();
    conv.convert(&[0.4, -0.4, 0.5, -0.5], &mut out);
    assert_eq!(out, vec![0.3, -0.3, 0.4, -0.4]);
}

#[test]
fn converter_maps_mono_to_stereo_and_stereo_to_mono() {
    let mut up = PcmConverter::new(stereo_48k_dst());
    up.set_source(48_000, 1);
    let mut out = Vec::new();
    up.convert(&[0.25, -0.5, 0.75], &mut out);
    assert_eq!(out, vec![0.25, 0.25, -0.5, -0.5]);

    let mut down = PcmConverter::new(mono_dst(48_000));
    down.set_source(48_000, 2);
    let mut out = Vec::new();
    down.convert(&[1.0, -1.0, 0.5, 0.5, 0.25, 0.25], &mut out);
    assert_eq!(out, vec![0.0, 0.5]);
}

#[test]
fn converter_resamples_up_and_down() {
    let mut up = PcmConverter::new(mono_dst(48_000));
    up.set_source(24_000, 1);
    let mut out = Vec::new();
    up.convert(&[0.0, 0.25, 0.5, 0.75, 1.0], &mut out);
    assert_eq!(out.len(), 8);
    for (i, &v) in out.iter().enumerate() {
        let expected = i as f32 * 0.125;
        assert!((v - expected).abs() < 1e-6, "index {i}: {v} != {expected}");
    }

    let mut down = PcmConverter::new(mono_dst(48_000));
    down.set_source(96_000, 1);
    let mut out = Vec::new();
    down.convert(&[0.0, 0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8], &mut out);
    assert_eq!(out.len(), 4);
    assert!((out[0] - 0.0).abs() < 1e-6);
    assert!((out[1] - 0.2).abs() < 1e-6);
    assert!((out[2] - 0.4).abs() < 1e-6);
    assert!((out[3] - 0.6).abs() < 1e-6);
}

#[test]
fn queue_preserves_frames_and_bounds_backpressure() {
    let mut q = PcmQueue::new(4); // 2 stereo frames
    assert_eq!(q.push(&[0.1, 0.2, 0.3, 0.4, 0.5], 2, 48_000), 2);
    assert_eq!(q.format(), Some((48_000, 2)));
    assert_eq!(q.len_frames(), 2);
    assert_eq!(q.pop_up_to(1), vec![0.1, 0.2]);
    assert_eq!(q.len_frames(), 1);
    assert_eq!(q.pop_up_to(8), vec![0.3, 0.4]);
    assert!(q.is_empty());

    // Overflow drops the oldest whole frame.
    assert_eq!(q.push(&[0.1, 0.2, 0.3, 0.4, 0.5, 0.6], 2, 48_000), 3);
    assert_eq!(q.dropped_frames(), 1);
    assert_eq!(q.len_frames(), 2);

    // Format change clears stale queued samples.
    assert_eq!(q.push(&[0.9, 0.9], 1, 16_000), 2);
    assert_eq!(q.format(), Some((16_000, 1)));
    assert_eq!(q.len_frames(), 2);
    assert_eq!(q.pop_up_to(10), vec![0.9, 0.9]);

    // Non-finite samples are sanitized.
    assert_eq!(q.push(&[f32::NAN, f32::INFINITY], 1, 48_000), 2);
    assert_eq!(q.pop_up_to(2), vec![0.0, 0.0]);
}

#[test]
fn pacing_helpers_are_bounded_and_sane() {
    assert_eq!(frames_writable(480, 100), 380);
    assert_eq!(frames_writable(480, 999), 0);
    assert_eq!(frames_writable(480, 0), 480);

    let d = pacing_delay(480, 48_000, 4800);
    assert!(d >= Duration::from_millis(1));
    assert!(d <= Duration::from_millis(10));
    let capped = pacing_delay(480_000, 48_000, 4800);
    assert_eq!(capped, Duration::from_millis(10));
    assert_eq!(pacing_delay(0, 0, 0), Duration::from_millis(1));

    let idle = idle_wait_delay(4800, 48_000);
    assert!(idle >= Duration::from_millis(1));
    assert!(idle <= Duration::from_millis(10));
    assert_eq!(idle_wait_delay(0, 0), Duration::from_millis(2));
}

#[test]
fn backend_state_machine_runs_falls_back_and_retries() {
    let policy = BackendPolicy {
        max_attempts: 3,
        retry_cooldown: Duration::from_secs(2),
    };
    let mut sm = BackendStateMachine::with_policy(policy);
    let t0 = Instant::now();
    assert_eq!(sm.state(), BackendState::Idle);
    assert!(sm.can_open(t0));
    assert!(sm.on_open_started(t0));
    assert_eq!(sm.state(), BackendState::Starting);
    assert_eq!(sm.attempts(), 1);
    assert!(!sm.can_open(t0));
    sm.on_open_succeeded();
    assert_eq!(sm.state(), BackendState::Running);

    // Device invalidation falls back and enforces the retry cooldown.
    sm.on_device_lost(t0);
    assert_eq!(sm.state(), BackendState::Fallback);
    assert_eq!(sm.failures(), 1);
    assert!(!sm.should_retry(t0 + Duration::from_secs(1)));
    assert!(sm.should_retry(t0 + Duration::from_secs(2)));
    assert!(sm.on_open_started(t0 + Duration::from_secs(2)));
    assert_eq!(sm.attempts(), 2);
    sm.on_open_failed(t0 + Duration::from_secs(2));
    assert_eq!(sm.state(), BackendState::Fallback);
    assert_eq!(sm.failures(), 2);

    // Third attempt is allowed, then attempts are exhausted.
    assert!(sm.on_open_started(t0 + Duration::from_secs(4)));
    assert_eq!(sm.attempts(), 3);
    sm.on_open_failed(t0 + Duration::from_secs(4));
    assert!(!sm.should_retry(t0 + Duration::from_secs(60)));
    assert!(!sm.on_open_started(t0 + Duration::from_secs(60)));

    // Stop is terminal.
    sm.on_stop();
    assert_eq!(sm.state(), BackendState::Stopped);
    assert!(!sm.can_open(t0 + Duration::from_secs(120)));
    sm.on_open_succeeded();
    sm.on_device_lost(t0 + Duration::from_secs(120));
    assert_eq!(sm.state(), BackendState::Stopped);
}

#[test]
fn host_audio_output_keeps_ring_semantics() {
    let mut audio = HostAudioOutput::new();
    let samples = [0i16, 16_384, -16_384, 0];
    assert_eq!(audio.write_pcm_i16(&samples, 2), 2);
    assert_eq!(audio.total_frames(), 2);
    assert!((audio.peak_amplitude() - 0.5).abs() < 1e-4);
    // Non-finite f32 input is sanitized.
    audio.write_pcm_f32(&[f32::NAN, 0.25], 1);
    assert!(audio.peak_amplitude().is_finite());
    assert!((audio.peak_amplitude() - 0.5).abs() < 1e-4);
    assert_eq!(audio.write_pcm_i16(&samples, 0), 0);
}

#[cfg(windows)]
#[test]
fn windows_backend_falls_back_or_runs_after_first_write() {
    let mut audio = HostAudioOutput::new();
    let samples: Vec<i16> = vec![0; 960]; // 480 stereo frames
    audio.write_pcm_i16(&samples, 2);
    let deadline = Instant::now() + Duration::from_secs(3);
    let state = loop {
        let state = audio.realtime_state();
        if state != BackendState::Starting || Instant::now() >= deadline {
            break state;
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    assert!(
        matches!(state, BackendState::Running | BackendState::Fallback),
        "unexpected backend state: {state:?}"
    );
    if state == BackendState::Running {
        assert_eq!(audio.backend_name(), "wasapi");
    } else {
        assert_eq!(audio.backend_name(), "ring");
    }
}
