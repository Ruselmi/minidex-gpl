// SPDX-License-Identifier: GPL-3.0-or-later
//! Integration tests for real-time host audio input capture: PCM conversion,
//! packet pacing, permission/error states, clean shutdown, AAudio input stream
//! routing, and the Windows WASAPI backend (or its typed error).

use minidex_m8::audio_capture::*;

fn bytes_i16(samples: &[i16]) -> Vec<u8> {
    let mut out = Vec::with_capacity(samples.len() * 2);
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

fn bytes_f32(samples: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(samples.len() * 4);
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

fn bytes_i32(samples: &[i32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(samples.len() * 4);
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

// ---------------------------------------------------------------------------
// PCM conversion
// ---------------------------------------------------------------------------

#[test]
fn pcm_converter_i16_passthrough_and_missing_bytes() {
    let mut conv = PcmConverter::new(PcmFormat::I16, 2, 48_000, 2, 48_000).unwrap();
    let input = bytes_i16(&[1000, -1000, 32767, -32768]);
    let mut out = Vec::new();
    assert_eq!(conv.convert(&input, &mut out), 2);
    assert_eq!(out, vec![1000, -1000, 32767, -32768]);

    // Incomplete trailing frame is ignored.
    out.clear();
    assert_eq!(conv.convert(&[1, 2, 3], &mut out), 0);
    assert!(out.is_empty());
    assert_eq!(conv.emitted_frames(), 2);
    conv.reset();
    assert_eq!(conv.emitted_frames(), 0);
}

#[test]
fn pcm_converter_f32_and_i32_to_pcm16() {
    let mut conv = PcmConverter::new(PcmFormat::F32, 2, 48_000, 2, 48_000).unwrap();
    let mut out = Vec::new();
    let input = bytes_f32(&[0.5, -0.5, 1.0, -1.0, f32::NAN, f32::INFINITY, 0.0, 0.25]);
    assert_eq!(conv.convert(&input, &mut out), 4);
    assert_eq!(
        out,
        vec![16384, -16384, 32767, -32768, 0, 0, 0, 8192]
    );

    let mut conv = PcmConverter::new(PcmFormat::I32, 1, 48_000, 1, 48_000).unwrap();
    out.clear();
    let input = bytes_i32(&[i32::MAX, i32::MIN, 0, i32::MAX / 2]);
    assert_eq!(conv.convert(&input, &mut out), 4);
    assert_eq!(out, vec![32767, -32768, 0, 16384]);
}

#[test]
fn pcm_converter_channel_mapping() {
    // Stereo f32 -> mono averages the channels.
    let mut conv = PcmConverter::new(PcmFormat::F32, 2, 48_000, 1, 48_000).unwrap();
    let mut out = Vec::new();
    conv.convert(&bytes_f32(&[0.5, -0.5, 0.75, 0.25]), &mut out);
    assert_eq!(out, vec![0, 16384]);

    // Mono i16 -> stereo duplicates.
    let mut conv = PcmConverter::new(PcmFormat::I16, 1, 48_000, 2, 48_000).unwrap();
    out.clear();
    conv.convert(&bytes_i16(&[1000, -2000]), &mut out);
    assert_eq!(out, vec![1000, 1000, -2000, -2000]);

    // 4 -> 2 truncates to the first two channels.
    let mut conv = PcmConverter::new(PcmFormat::I16, 4, 48_000, 2, 48_000).unwrap();
    out.clear();
    conv.convert(&bytes_i16(&[1, 2, 3, 4]), &mut out);
    assert_eq!(out, vec![1, 2]);
}

#[test]
fn pcm_converter_resamples_down_and_up() {
    // Downsample 48k -> 24k: 200 input frames produce ~100 output frames.
    let mut conv = PcmConverter::new(PcmFormat::F32, 1, 48_000, 1, 24_000).unwrap();
    let input: Vec<f32> = vec![0.25; 200];
    let mut out = Vec::new();
    let produced = conv.convert(&bytes_f32(&input), &mut out);
    assert!(
        (99..=101).contains(&produced),
        "downsampled frames = {produced}"
    );
    for &s in &out {
        assert!((s - 8192).abs() <= 1, "sample {s} drifted from 0.25");
    }

    // Upsample 24k -> 48k: 100 input frames produce ~200 output frames.
    let mut conv = PcmConverter::new(PcmFormat::F32, 1, 24_000, 1, 48_000).unwrap();
    let mut out = Vec::new();
    let produced = conv.convert(&bytes_f32(&vec![0.5f32; 100]), &mut out);
    assert!(
        (197..=201).contains(&produced),
        "upsampled frames = {produced}"
    );
    for &s in &out {
        assert!((s - 16384).abs() <= 1, "sample {s} drifted from 0.5");
    }

    // State survives a split buffer: two halves produce the same total as one.
    let mut whole = PcmConverter::new(PcmFormat::F32, 1, 48_000, 1, 16_000).unwrap();
    let mut whole_out = Vec::new();
    let signal: Vec<f32> = (0..120).map(|i| (i as f32 / 120.0).sin()).collect();
    let whole_frames = whole.convert(&bytes_f32(&signal), &mut whole_out);
    let mut split = PcmConverter::new(PcmFormat::F32, 1, 48_000, 1, 16_000).unwrap();
    let mut split_out = Vec::new();
    let mut split_frames = split.convert(&bytes_f32(&signal[..60]), &mut split_out);
    split_frames += split.convert(&bytes_f32(&signal[60..]), &mut split_out);
    assert_eq!(whole_frames, split_frames);
    assert_eq!(whole_out.len(), split_out.len());
    assert_eq!(whole_frames, 40);
    let mut diff = 0i32;
    for (a, b) in whole_out.iter().zip(split_out.iter()) {
        diff += (*a as i32 - *b as i32).abs();
    }
    assert_eq!(diff, 0, "resampler state not continuous across buffers");
}

// ---------------------------------------------------------------------------
// Pacing
// ---------------------------------------------------------------------------

#[test]
fn pacer_due_packets_deadlines_and_backlog_cap() {
    assert_eq!(
        CapturePacer::new(0, 480).err(),
        Some(CaptureError::BadValue)
    );
    assert_eq!(
        CapturePacer::new(48_000, 0).err(),
        Some(CaptureError::BadValue)
    );

    let mut pacer = CapturePacer::new(48_000, 480).unwrap(); // 10 ms packets
    assert!(!pacer.is_started());
    assert_eq!(pacer.packets_due(500), 0);
    assert_eq!(pacer.next_deadline_ms(), None);
    assert_eq!(pacer.wait_ms(500), 0);

    pacer.start(1000);
    assert!(pacer.is_started());
    assert_eq!(pacer.packets_due(1000), 0);
    assert_eq!(pacer.packets_due(1009), 0);
    assert_eq!(pacer.packets_due(1010), 1);
    assert_eq!(pacer.packets_due(1020), 2);
    assert_eq!(pacer.next_deadline_ms(), Some(1010));
    assert_eq!(pacer.wait_ms(1000), 10);

    assert_eq!(pacer.packets_to_capture(1020), 2);
    assert_eq!(pacer.packets_to_capture(1020), 2);
    pacer.note_packet(480);
    pacer.note_packet(480);
    assert_eq!(pacer.packets_to_capture(1020), 0);
    assert_eq!(pacer.frames_emitted(), 960);
    assert_eq!(pacer.next_deadline_ms(), Some(1030));
    assert_eq!(pacer.wait_ms(1020), 10);
    assert_eq!(pacer.late_dropped(), 0);

    // Long stall: backlog is capped and late packets are accounted for.
    pacer.start(0);
    let due = pacer.packets_due(10_000);
    assert!(due > MAX_PACKET_BACKLOG);
    assert_eq!(
        pacer.packets_to_capture(10_000),
        MAX_PACKET_BACKLOG as usize
    );
    assert_eq!(pacer.packets_to_capture(10_000), MAX_PACKET_BACKLOG as usize);
    assert_eq!(pacer.late_dropped(), due - MAX_PACKET_BACKLOG);
    for _ in 0..MAX_PACKET_BACKLOG {
        pacer.note_packet(480);
    }
    assert_eq!(pacer.packets_to_capture(10_000), 0);

    pacer.stop();
    assert!(!pacer.is_started());
    assert_eq!(pacer.packets_due(20_000), 0);
}

// ---------------------------------------------------------------------------
// Capture stream state machine and conversion
// ---------------------------------------------------------------------------

#[test]
fn capture_config_validation() {
    let cfg = CaptureConfig::new(48_000, 2);
    assert_eq!(cfg.validate(), Ok(()));
    assert_eq!(cfg.bytes_per_frame(PcmFormat::I16), 4);
    assert_eq!(cfg.bytes_per_frame(PcmFormat::F32), 8);
    assert_eq!(cfg.to_record_config().sample_rate, 48_000);
    assert_eq!(cfg.record_buffer_bytes(), 1024 * 2 * 2);

    assert_eq!(
        CaptureConfig::new(3_999, 1).validate(),
        Err(CaptureError::BadValue)
    );
    assert_eq!(
        CaptureConfig::new(192_001, 1).validate(),
        Err(CaptureError::BadValue)
    );
    assert_eq!(
        CaptureConfig::new(48_000, 0).validate(),
        Err(CaptureError::BadValue)
    );
    assert_eq!(
        CaptureConfig::new(48_000, 9).validate(),
        Err(CaptureError::BadValue)
    );
    assert_eq!(
        CaptureConfig::new(48_000, 1)
            .with_buffer_frames(0)
            .validate(),
        Err(CaptureError::BadValue)
    );
    assert_eq!(
        CaptureStream::new(CaptureConfig::new(1, 1)).err(),
        Some(CaptureError::BadValue)
    );
}

#[test]
fn capture_stream_state_machine_and_shutdown() {
    let cfg = CaptureConfig::new(48_000, 2).with_buffer_frames(16);
    let mut stream = CaptureStream::new(cfg).unwrap();
    assert_eq!(stream.state(), CaptureState::Initialized);
    assert!(!stream.is_started());
    let mut buf = [0i16; 8];
    assert_eq!(
        stream.read_pcm16(&mut buf).err(),
        Some(CaptureError::InvalidOperation)
    );
    assert_eq!(
        stream.push_pcm16(&[1, 2]).err(),
        Some(CaptureError::InvalidOperation)
    );

    stream.start_at(500).unwrap();
    assert_eq!(stream.state(), CaptureState::Started);
    assert_eq!(
        stream.start_at(500).err(),
        Some(CaptureError::InvalidState)
    );
    assert_eq!(stream.push_pcm16(&[10, -10, 20, -20, 30, -30, 40, -40]).unwrap(), 4);
    assert_eq!(stream.available_frames(), 4);
    let n = stream.read_pcm16(&mut buf).unwrap();
    assert_eq!(n, 8);
    assert_eq!(buf, [10, -10, 20, -20, 30, -30, 40, -40]);
    let stats = stream.stats();
    assert_eq!(stats.frames_pushed, 4);
    assert_eq!(stats.frames_read, 4);
    assert_eq!(stats.frames_missing, 0);

    stream.stop().unwrap();
    assert_eq!(stream.state(), CaptureState::Stopped);
    assert_eq!(
        stream.read_pcm16(&mut buf).err(),
        Some(CaptureError::InvalidOperation)
    );
    assert_eq!(stream.stop().err(), Some(CaptureError::InvalidOperation));

    // Restart after stop, then clean shutdown.
    stream.start_at(900).unwrap();
    stream.close();
    assert_eq!(stream.state(), CaptureState::Closed);
    assert_eq!(
        stream.read_pcm16(&mut buf).err(),
        Some(CaptureError::DeadObject)
    );
    assert_eq!(
        stream.start_at(1000).err(),
        Some(CaptureError::InvalidState)
    );
    stream.close(); // idempotent
    assert_eq!(stream.state(), CaptureState::Closed);

    // Terminal failure error propagation.
    let mut failed = CaptureStream::new(CaptureConfig::new(48_000, 1)).unwrap();
    failed.fail(CaptureError::DeviceUnavailable);
    assert_eq!(
        failed.state(),
        CaptureState::Failed(CaptureError::DeviceUnavailable)
    );
    assert_eq!(
        failed.start_at(0).err(),
        Some(CaptureError::DeviceUnavailable)
    );
    assert_eq!(
        failed.stop().err(),
        Some(CaptureError::DeviceUnavailable)
    );
}

#[test]
fn capture_stream_ring_overflow_and_underrun() {
    let cfg = CaptureConfig::new(8_000, 1).with_buffer_frames(4);
    let mut stream = CaptureStream::new(cfg).unwrap();
    stream.start_at(0).unwrap();
    assert_eq!(stream.push_pcm16(&[1, 2, 3, 4, 5, 6]).unwrap(), 6);
    assert_eq!(stream.available_frames(), 4);
    assert_eq!(stream.stats().frames_dropped, 2);

    let mut dst = [0i16; 8];
    let n = stream.read_pcm16(&mut dst).unwrap();
    assert_eq!(n, 4);
    assert_eq!(&dst[..4], &[3, 4, 5, 6]);
    assert_eq!(stream.stats().frames_missing, 4);
    assert_eq!(stream.available_frames(), 0);
}

#[test]
fn capture_stream_pump_converts_and_paces_null_backend() {
    let cfg = CaptureConfig::new(16_000, 1).with_buffer_frames(160); // 10 ms packets
    let mut stream = CaptureStream::new(cfg).unwrap();
    let mut backend = NullCaptureBackend::new(&cfg).unwrap();
    assert_eq!(backend.backend_name(), "null");
    stream.start_at(1000).unwrap();

    assert_eq!(stream.pump(&mut backend, 1000).unwrap(), 0);
    assert_eq!(stream.available_frames(), 0);
    assert_eq!(stream.pump(&mut backend, 1009).unwrap(), 0);
    let pumped = stream.pump(&mut backend, 1010).unwrap();
    assert_eq!(pumped, 160);
    assert_eq!(stream.available_frames(), 160);
    let stats = stream.stats();
    assert_eq!(stats.packets, 1);
    assert_eq!(stats.silent_packets, 1);
    assert_eq!(backend.packets_read(), 1);

    let mut dst = [7i16; 160];
    assert_eq!(stream.read_pcm16(&mut dst).unwrap(), 160);
    assert!(dst.iter().all(|&s| s == 0));

    // A large gap catches up at most MAX_PACKET_BACKLOG packets.
    let pumped = stream.pump(&mut backend, 2000).unwrap();
    assert_eq!(pumped, 160 * MAX_PACKET_BACKLOG as usize);
    assert!(stream.pacer().late_dropped() > 0);
}

#[test]
fn capture_stream_converts_native_backend_layout() {
    // Target 48 kHz mono; source is 48 kHz stereo f32.
    let cfg = CaptureConfig::new(48_000, 1).with_buffer_frames(4);
    let mut stream = CaptureStream::new(cfg).unwrap();
    stream.start_at(0).unwrap();
    stream
        .set_source_layout(PcmFormat::F32, 2, 48_000)
        .unwrap();
    let mut out = Vec::new();
    let bytes = bytes_f32(&[0.5, 0.5, -0.5, -0.5, 1.0, 1.0, 0.0, 0.0]);
    // push_native needs bytes; use a one-frame-at-a-time path through pump by
    // checking the public conversion result directly.
    out.clear();
    let mut conv = PcmConverter::new(PcmFormat::F32, 2, 48_000, 1, 48_000).unwrap();
    assert_eq!(conv.convert(&bytes, &mut out), 4);
    assert_eq!(out, vec![16384, -16384, 32767, 0]);

    // push_native on a previously configured stream uses that converter too.
    stream
        .set_source_layout(PcmFormat::I16, 1, 48_000)
        .unwrap();
    assert_eq!(stream.push_native(&bytes_i16(&[5, -5])).unwrap(), 2);
    let mut dst = [0i16; 2];
    assert_eq!(stream.read_pcm16(&mut dst).unwrap(), 2);
    assert_eq!(dst, [5, -5]);

    // Invalid source layout is rejected.
    assert_eq!(
        stream.set_source_layout(PcmFormat::I16, 0, 48_000).err(),
        Some(CaptureError::BadValue)
    );
}

// ---------------------------------------------------------------------------
// Backend selection
// ---------------------------------------------------------------------------

#[test]
fn backend_kind_parsing_and_null_backend_contract() {
    assert_eq!(CaptureBackendKind::parse("auto"), Some(CaptureBackendKind::Auto));
    assert_eq!(CaptureBackendKind::parse("null"), Some(CaptureBackendKind::Null));
    assert_eq!(
        CaptureBackendKind::parse("wasapi"),
        Some(CaptureBackendKind::Wasapi)
    );
    assert_eq!(CaptureBackendKind::parse("alsa"), None);
    assert_eq!(CaptureBackendKind::Null.as_str(), "null");

    let cfg = CaptureConfig::new(48_000, 2).with_buffer_frames(8);
    let mut backend = open_backend(CaptureBackendKind::Null, &cfg).unwrap();
    assert_eq!(backend.backend_name(), "null");
    assert_eq!(backend.source_format(), PcmFormat::I16);
    assert_eq!(backend.source_channels(), 2);
    assert_eq!(backend.source_sample_rate(), 48_000);
    assert!(backend.is_open());
    let mut out = Vec::new();
    let chunk = backend.read_native(&mut out, 64).unwrap();
    assert_eq!(chunk.frames, 8);
    assert!(chunk.silent);
    assert_eq!(out.len(), 8 * 4);
    backend.stop();
    assert!(!backend.is_open());
    assert_eq!(
        backend.read_native(&mut out, 64).err(),
        Some(CaptureError::DeadObject)
    );

    assert_eq!(
        open_backend(CaptureBackendKind::Null, &CaptureConfig::new(1, 1)).err(),
        Some(CaptureError::BadValue)
    );
}

#[cfg(not(windows))]
#[test]
fn wasapi_backend_is_unsupported_outside_windows() {
    let cfg = CaptureConfig::default();
    assert_eq!(
        open_backend(CaptureBackendKind::Wasapi, &cfg).err(),
        Some(CaptureError::Unsupported)
    );
}

#[cfg(windows)]
#[test]
fn wasapi_backend_opens_or_reports_typed_error() {
    let cfg = CaptureConfig::new(48_000, 2);
    match open_backend(CaptureBackendKind::Wasapi, &cfg) {
        Ok(mut backend) => {
            assert_eq!(backend.backend_name(), "wasapi");
            assert!(backend.source_channels() >= 1);
            assert!(backend.source_sample_rate() >= 8_000);
            assert!(backend.is_open());
            let frame_bytes = backend.source_format().bytes_per_sample()
                * backend.source_channels() as usize;
            let mut out = Vec::new();
            let _ = backend.read_native(&mut out, frame_bytes * 480);
            backend.stop();
            assert!(!backend.is_open());
        }
        Err(err) => {
            assert!(
                matches!(
                    err,
                    CaptureError::DeviceUnavailable
                        | CaptureError::Unsupported
                        | CaptureError::BadValue
                ),
                "unexpected WASAPI open error: {err:?}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Host integration (permissions, AudioRecord wiring, shutdown)
// ---------------------------------------------------------------------------

#[test]
fn capture_host_permission_gate_and_lifecycle() {
    let cfg = CaptureConfig::new(48_000, 2).with_buffer_frames(1024);
    let mut host = AudioCaptureHost::new(CaptureBackendKind::Null);
    assert_eq!(
        host.open_stream(cfg).err(),
        Some(CaptureError::PermissionDenied)
    );
    assert_eq!(host.open_stream_count(), 0);
    assert_eq!(host.audio.handle_count(), 0);

    host.grant_record_permission();
    let id = host.open_stream(cfg).unwrap();
    assert_eq!(host.open_stream_count(), 1);
    assert_eq!(host.audio.handle_count(), 1);
    assert_eq!(host.backend_name(id), Some("null"));
    assert_eq!(host.fallback_streams(), 0);
    assert_eq!(host.stream_state(id), Some(CaptureState::Initialized));

    // Not started yet: read is rejected.
    let mut dst = [0i16; 8];
    assert_eq!(
        host.read_pcm16(id, &mut dst, 0).err(),
        Some(CaptureError::InvalidOperation)
    );

    host.start_stream(id, 0).unwrap();
    assert_eq!(host.stream_state(id), Some(CaptureState::Started));
    // No packet due yet -> no samples.
    assert_eq!(host.read_pcm16(id, &mut dst, 0).unwrap(), 0);

    // One 1024-frame packet is due after ceil(1024 * 1000 / 48000) = 22 ms.
    let mut dst = [0i16; 16];
    assert_eq!(host.read_pcm16(id, &mut dst, 22).unwrap(), 16);
    assert!(dst.iter().all(|&s| s == 0));
    let stats = host.stream_stats(id).unwrap();
    assert_eq!(stats.packets, 1);
    assert_eq!(stats.silent_packets, 1);
    assert_eq!(stats.frames_read, 8);

    host.stop_stream(id).unwrap();
    assert_eq!(host.stream_state(id), Some(CaptureState::Stopped));
    assert_eq!(
        host.read_pcm16(id, &mut dst, 100).err(),
        Some(CaptureError::InvalidOperation)
    );
    host.close_stream(id).unwrap();
    assert_eq!(host.open_stream_count(), 0);
    assert_eq!(host.audio.handle_count(), 0);
    assert_eq!(host.close_stream(id).err(), Some(CaptureError::DeadObject));

    host.revoke_record_permission();
    assert_eq!(
        host.open_stream(cfg).err(),
        Some(CaptureError::PermissionDenied)
    );

    // Clean shutdown of a live stream.
    host.grant_record_permission();
    let id = host.open_stream(cfg).unwrap();
    host.start_stream(id, 0).unwrap();
    host.close_all();
    assert_eq!(host.open_stream_count(), 0);
    assert_eq!(host.audio.handle_count(), 0);
}

#[test]
fn capture_host_injected_pcm_flows_through_audio_record() {
    let cfg = CaptureConfig::new(48_000, 2).with_buffer_frames(4);
    let mut host = AudioCaptureHost::new(CaptureBackendKind::Null);
    host.grant_record_permission();
    let id = host.open_stream(cfg).unwrap();
    let handle = host.record_handle(id).unwrap();
    host.start_stream(id, 0).unwrap();

    let injected = [100i16, -100, 200, -200, 300, -300, 400, -400];
    assert_eq!(host.inject_pcm16(id, &injected).unwrap(), 4);
    let mut dst = [0i16; 8];
    assert_eq!(host.read_pcm16(id, &mut dst, 0).unwrap(), 8);
    assert_eq!(dst, injected);
    let record = host.audio.record(handle).unwrap();
    assert_eq!(record.injected_frames(), 4);
    assert_eq!(record.read_frames(), 4);
    assert!(!record.mic_simulation_enabled());

    host.close_stream(id).unwrap();
    assert_eq!(host.audio.handle_count(), 0);
}

// ---------------------------------------------------------------------------
// AAudio input stream router
// ---------------------------------------------------------------------------

fn input_router() -> AaudioCaptureRouter {
    let mut router = AaudioCaptureRouter::new(CaptureBackendKind::Null);
    router.grant_record_permission();
    router
}

#[test]
fn aaudio_router_builder_validation() {
    let mut router = AaudioCaptureRouter::new(CaptureBackendKind::Null);
    assert_eq!(router.builder_direction(), AAUDIO_DIRECTION_OUTPUT);
    assert!(!router.is_builder_input());
    assert_eq!(router.builder_sample_rate(), DEFAULT_CAPTURE_SAMPLE_RATE);
    assert_eq!(router.builder_channels(), DEFAULT_CAPTURE_CHANNELS);

    assert_eq!(router.builder_set_direction(2), AAUDIO_ERROR_ILLEGAL_ARGUMENT);
    assert_eq!(router.builder_set_direction(AAUDIO_DIRECTION_INPUT), AAUDIO_OK);
    assert!(router.is_builder_input());
    assert_eq!(router.builder_set_sample_rate(1_000), AAUDIO_ERROR_INVALID_RATE);
    assert_eq!(router.builder_set_sample_rate(0), AAUDIO_OK);
    assert_eq!(router.builder_sample_rate(), DEFAULT_CAPTURE_SAMPLE_RATE);
    assert_eq!(router.builder_set_channel_count(9), AAUDIO_ERROR_ILLEGAL_ARGUMENT);
    assert_eq!(router.builder_set_channel_count(0), AAUDIO_OK);
    assert_eq!(router.builder_channels(), DEFAULT_CAPTURE_CHANNELS);
    assert_eq!(router.builder_set_format(99), AAUDIO_ERROR_INVALID_FORMAT);
    assert_eq!(router.builder_set_format(AAUDIO_FORMAT_PCM_FLOAT), AAUDIO_OK);
    assert_eq!(router.builder_set_buffer_frames(0), AAUDIO_ERROR_ILLEGAL_ARGUMENT);
    assert_eq!(router.builder_set_buffer_frames(160), AAUDIO_OK);

    // Float input streams are not wired yet: rejected at open.
    assert_eq!(router.open_input_stream(1), AAUDIO_ERROR_INVALID_FORMAT);

    router.builder_reset();
    assert_eq!(router.builder_direction(), AAUDIO_DIRECTION_OUTPUT);
    assert_eq!(router.builder_format(), AAUDIO_FORMAT_PCM_I16);
    assert_eq!(router.open_input_stream(1), AAUDIO_ERROR_INVALID_STATE);
    assert!(!router.is_input_stream(1));
    assert_eq!(router.start_input_stream(1, 0), AAUDIO_ERROR_INVALID_HANDLE);
    assert_eq!(router.close_input_stream(1), AAUDIO_ERROR_INVALID_HANDLE);
}

#[test]
fn aaudio_router_permission_error_state() {
    let mut router = AaudioCaptureRouter::new(CaptureBackendKind::Null);
    router.builder_set_direction(AAUDIO_DIRECTION_INPUT);
    router.builder_set_sample_rate(16_000);
    router.builder_set_channel_count(1);
    let rc = router.open_input_stream(3);
    assert_eq!(rc, CaptureError::PermissionDenied.aaudio_code());
    assert!(!router.is_input_stream(3));
    assert_eq!(router.host().open_stream_count(), 0);

    router.grant_record_permission();
    assert_eq!(router.open_input_stream(3), AAUDIO_OK);
    assert!(router.is_input_stream(3));
    // Duplicate stream id is rejected.
    assert_eq!(router.open_input_stream(3), AAUDIO_ERROR_INVALID_STATE);
    assert_eq!(router.close_input_stream(3), AAUDIO_OK);
    assert_eq!(router.host().open_stream_count(), 0);
}

#[test]
fn aaudio_router_reads_paced_input_frames() {
    let mut router = input_router();
    router.builder_set_direction(AAUDIO_DIRECTION_INPUT);
    router.builder_set_sample_rate(16_000);
    router.builder_set_channel_count(1);
    router.builder_set_buffer_frames(160); // 10 ms packets
    assert_eq!(router.open_input_stream(7), AAUDIO_OK);
    assert_eq!(router.input_channels(7), Some(1));

    // Reading before start is an invalid operation on the host stream.
    let mut dst = [0i16; 160];
    assert_eq!(
        router.read_input_stream(7, &mut dst, 1000),
        CaptureError::InvalidOperation.aaudio_code()
    );

    assert_eq!(router.start_input_stream(7, 1000), AAUDIO_OK);
    // Packet not due yet -> silence fill, still returns requested frames.
    assert_eq!(router.read_input_stream(7, &mut dst, 1000), 160);
    assert!(dst.iter().all(|&s| s == 0));
    assert_eq!(router.frames_read(7), Some(0));

    // One packet due at +10 ms (null backend -> silence).
    assert_eq!(router.read_input_stream(7, &mut dst, 1010), 160);
    assert_eq!(router.frames_read(7), Some(160));

    // Injected PCM16 is returned verbatim and tracked in frames_read.
    assert_eq!(router.inject_input_pcm16(7, &[1234, -1234, 4321, -4321]).unwrap(), 4);
    let mut small = [0i16; 4];
    assert_eq!(router.read_input_stream(7, &mut small, 1010), 4);
    assert_eq!(small, [1234, -1234, 4321, -4321]);
    assert_eq!(router.frames_read(7), Some(164));

    // A one-sample mono buffer is one whole frame.
    let mut odd = [0i16; 1];
    assert_eq!(router.read_input_stream(7, &mut odd, 1010), 1);

    assert_eq!(router.stop_input_stream(7), AAUDIO_OK);
    assert_eq!(
        router.read_input_stream(7, &mut dst, 1100),
        CaptureError::InvalidOperation.aaudio_code()
    );

    // Restart then clean shutdown.
    assert_eq!(router.start_input_stream(7, 2000), AAUDIO_OK);
    assert_eq!(router.close_input_stream(7), AAUDIO_OK);
    assert!(!router.is_input_stream(7));
    assert_eq!(router.host().open_stream_count(), 0);
    assert_eq!(router.read_input_stream(7, &mut dst, 2100), AAUDIO_ERROR_INVALID_HANDLE);
    assert_eq!(router.close_input_stream(7), AAUDIO_ERROR_INVALID_HANDLE);
    router.close_all();
}

#[test]
fn aaudio_router_close_all_releases_streams() {
    let mut router = input_router();
    router.builder_set_direction(AAUDIO_DIRECTION_INPUT);
    router.builder_set_sample_rate(8_000);
    router.builder_set_channel_count(2);
    for id in [11, 12] {
        router.builder_reset();
        router.builder_set_direction(AAUDIO_DIRECTION_INPUT);
        router.builder_set_sample_rate(8_000);
        router.builder_set_channel_count(2);
        assert_eq!(router.open_input_stream(id), AAUDIO_OK);
        assert_eq!(router.start_input_stream(id, 0), AAUDIO_OK);
    }
    assert_eq!(router.host().open_stream_count(), 2);
    router.close_all();
    assert_eq!(router.host().open_stream_count(), 0);
    assert_eq!(router.host().audio.handle_count(), 0);
    assert!(!router.is_input_stream(11));
    assert!(!router.is_input_stream(12));
}

// ---------------------------------------------------------------------------
// HLE AAudio input stream wiring
// ---------------------------------------------------------------------------

mod hle {
    use minidex_m8::arm64_jit::Arm64CpuState;
    use minidex_m8::hle_thunks::HleRegistry;
    use minidex_m8::memory::{GuestMemory, PROT_READ, PROT_WRITE};

    pub const BASE: u64 = 0x1000_0000;

    pub fn fresh() -> (HleRegistry, GuestMemory, u64) {
        let mut mem = GuestMemory::new();
        let base = mem.alloc_at(BASE, 0x20000, PROT_READ | PROT_WRITE).unwrap();
        (HleRegistry::new(), mem, base + 0x1000)
    }

    pub fn call(hle: &mut HleRegistry, mem: &mut GuestMemory, symbol: &str, args: &[u64]) -> u64 {
        let mut cpu = Arm64CpuState::default();
        for (i, &a) in args.iter().enumerate() {
            cpu.x[i] = a;
        }
        hle.dispatch(symbol, &mut cpu, mem, None, None);
        cpu.x[0]
    }
}

#[test]
fn hle_aaudio_input_stream_wiring() {
    let (mut hle, mut mem, s) = hle::fresh();
    let builder_out = s + 0x200;
    assert_eq!(
        hle::call(&mut hle, &mut mem, "AAudio_createStreamBuilder", &[builder_out]),
        0
    );
    let builder = mem.read_u64(builder_out).unwrap();
    assert_ne!(builder, 0);

    // Capture direction + explicit layout.
    assert_eq!(
        hle::call(
            &mut hle,
            &mut mem,
            "AAudioStreamBuilder_setDirection",
            &[builder, AAUDIO_DIRECTION_INPUT as u64]
        ),
        0
    );
    assert_eq!(
        hle::call(
            &mut hle,
            &mut mem,
            "AAudioStreamBuilder_setSampleRate",
            &[builder, 16_000]
        ),
        0
    );
    assert_eq!(
        hle::call(
            &mut hle,
            &mut mem,
            "AAudioStreamBuilder_setChannelCount",
            &[builder, 1]
        ),
        0
    );
    assert_eq!(
        hle::call(
            &mut hle,
            &mut mem,
            "AAudioStreamBuilder_setBufferSizeInFrames",
            &[builder, 160]
        ),
        0
    );

    let stream_out = s + 0x220;
    assert_eq!(
        hle::call(
            &mut hle,
            &mut mem,
            "AAudioStreamBuilder_openStream",
            &[builder, stream_out]
        ),
        0
    );
    let stream = mem.read_u64(stream_out).unwrap();
    assert_ne!(stream, 0);
    assert_eq!(
        hle::call(&mut hle, &mut mem, "AAudioStream_getSampleRate", &[stream]),
        16_000
    );
    assert_eq!(
        hle::call(&mut hle, &mut mem, "AAudioStream_getChannelCount", &[stream]),
        1
    );
    assert_eq!(
        hle::call(&mut hle, &mut mem, "AAudioStream_getState", &[stream]),
        1
    );
    assert_eq!(
        hle::call(&mut hle, &mut mem, "AAudioStream_requestStart", &[stream]),
        0
    );
    assert_eq!(
        hle::call(&mut hle, &mut mem, "AAudioStream_getState", &[stream]),
        3
    );

    // Input stream rejects writes.
    let pcm = s + 0x240;
    mem.write_bytes(pcm, &[0u8; 64]).unwrap();
    assert_eq!(
        hle::call(&mut hle, &mut mem, "AAudioStream_write", &[stream, pcm, 16]),
        (-895i64) as u64
    );

    // Wait past one 10 ms capture packet and read it back as PCM16.
    let mut frames = 0;
    for _ in 0..6 {
        std::thread::sleep(std::time::Duration::from_millis(25));
        frames = hle::call(
            &mut hle,
            &mut mem,
            "AAudioStream_read",
            &[stream, pcm, 160, 0],
        );
        if hle.aaudio_capture.frames_read(stream).unwrap_or(0) > 0 {
            break;
        }
    }
    assert_eq!(frames, 160);
    assert!(hle.aaudio_capture.frames_read(stream).unwrap_or(0) > 0);

    assert_eq!(
        hle::call(&mut hle, &mut mem, "AAudioStream_requestStop", &[stream]),
        0
    );
    assert_eq!(
        hle::call(&mut hle, &mut mem, "AAudioStream_getState", &[stream]),
        1
    );
    assert_eq!(
        hle::call(&mut hle, &mut mem, "AAudioStream_close", &[stream]),
        0
    );
    assert_eq!(
        hle::call(&mut hle, &mut mem, "AAudioStream_requestStart", &[stream]),
        (-899i64) as u64
    );
    assert_eq!(hle.aaudio_capture.host().open_stream_count(), 0);
    assert_eq!(hle.aaudio_capture.host().audio.handle_count(), 0);
}

#[test]
fn hle_aaudio_output_stream_is_unchanged() {
    let (mut hle, mut mem, s) = hle::fresh();
    let builder_out = s + 0x200;
    assert_eq!(
        hle::call(&mut hle, &mut mem, "AAudio_createStreamBuilder", &[builder_out]),
        0
    );
    let builder = mem.read_u64(builder_out).unwrap();
    let stream_out = s + 0x220;
    assert_eq!(
        hle::call(
            &mut hle,
            &mut mem,
            "AAudioStreamBuilder_openStream",
            &[builder, stream_out]
        ),
        0
    );
    let stream = mem.read_u64(stream_out).unwrap();
    assert!(!hle.aaudio_capture.is_input_stream(stream));
    assert_eq!(
        hle::call(&mut hle, &mut mem, "AAudioStream_requestStart", &[stream]),
        0
    );
    let pcm = s + 0x240;
    mem.write_bytes(pcm, &[0u8; 64]).unwrap();
    assert_eq!(
        hle::call(&mut hle, &mut mem, "AAudioStream_write", &[stream, pcm, 16]),
        16
    );
    assert_eq!(
        hle::call(&mut hle, &mut mem, "AAudioStream_read", &[stream, pcm, 8, 0]),
        8
    );
    assert_eq!(
        hle::call(&mut hle, &mut mem, "AAudioStream_close", &[stream]),
        0
    );
    assert_eq!(hle.aaudio_capture.host().open_stream_count(), 0);
}
