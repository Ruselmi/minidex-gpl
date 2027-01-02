// SPDX-License-Identifier: GPL-3.0-or-later
//! Integration tests for the M8 camera/audio host state module.

use minidex_m8::camera_audio::*;
use std::collections::BTreeSet;

fn camera_manager_granted() -> CameraManager {
    let mut manager = CameraManager::new();
    manager.grant_permission(PERMISSION_CAMERA);
    manager
}

/// Count sign changes between consecutive non-zero samples (2 per sine period).
fn signed_changes(samples: &[i16]) -> usize {
    let mut changes = 0;
    let mut prev: i16 = 0;
    for &s in samples {
        if s == 0 {
            continue;
        }
        if prev != 0 && (s > 0) != (prev > 0) {
            changes += 1;
        }
        prev = s;
    }
    changes
}

// ---------------------------------------------------------------------------
// Camera manager / permissions / device
// ---------------------------------------------------------------------------

#[test]
fn camera_manager_lists_default_cameras() {
    let manager = CameraManager::new();
    assert_eq!(manager.camera_ids(), vec!["0".to_string(), "1".to_string()]);
    assert_eq!(manager.list_cameras().len(), 2);
    assert_eq!(manager.open_count(), 0);
    assert!(!manager.is_open("0"));

    let back = manager.get_camera_characteristics("0").unwrap();
    assert_eq!(back.id, "0");
    assert_eq!(back.lens_facing, LENS_FACING_BACK);
    assert!(back.flash_available);
    assert!(back.sensor_width >= back.sensor_height);
    assert!(!back.preview_sizes.is_empty());
    for template in [
        TEMPLATE_PREVIEW,
        TEMPLATE_STILL_CAPTURE,
        TEMPLATE_RECORD,
        TEMPLATE_VIDEO_SNAPSHOT,
        TEMPLATE_ZERO_SHUTTER_LAG,
        TEMPLATE_MANUAL,
    ] {
        assert!(back.supports_template(template));
    }

    let front = manager.get_camera_characteristics("1").unwrap();
    assert_eq!(front.lens_facing, LENS_FACING_FRONT);
    assert!(!front.flash_available);
    assert_eq!(front.hardware_level, CameraHardwareLevel::Limited);
    assert_eq!(front.hardware_level.as_i32(), 0);
    assert_eq!(back.hardware_level.as_i32(), 1);

    match manager.get_camera_characteristics("9") {
        Err(CameraError::InvalidCameraId(id)) => assert_eq!(id, "9"),
        other => panic!("expected InvalidCameraId, got {other:?}"),
    }

    let mut granted = camera_manager_granted();
    assert!(matches!(
        granted.open_camera("9"),
        Err(CameraError::InvalidCameraId(id)) if id == "9"
    ));
    assert!(!granted.is_open("9"));
}

#[test]
fn camera_permission_gating() {
    let mut manager = CameraManager::new();
    assert!(matches!(
        manager.open_camera("0"),
        Err(CameraError::PermissionDenied)
    ));
    assert_eq!(manager.open_attempts(), 1);
    assert_eq!(manager.open_successes(), 0);
    assert_eq!(manager.permissions().checks(), 1);
    assert_eq!(manager.permissions().denials(), 1);
    assert_eq!(manager.open_count(), 0);
    assert!(!manager.is_open("0"));

    manager.grant_permission(PERMISSION_CAMERA);
    let mut device = manager.open_camera("0").unwrap();
    assert!(manager.is_open("0"));
    assert_eq!(manager.open_count(), 1);
    assert_eq!(device.state(), CameraDeviceState::Opened);
    assert_eq!(manager.open_successes(), 1);

    assert!(matches!(
        manager.open_camera("0"),
        Err(CameraError::CameraInUse)
    ));
    assert_eq!(manager.open_count(), 1);
    assert_eq!(manager.open_attempts(), 3);

    manager.close_camera(&mut device);
    assert!(!manager.is_open("0"));
    assert_eq!(manager.open_count(), 0);
    assert_eq!(device.state(), CameraDeviceState::Closed);
    assert!(manager.open_camera("0").is_ok());

    manager.revoke_permission(PERMISSION_CAMERA);
    assert!(matches!(
        manager.open_camera("1"),
        Err(CameraError::PermissionDenied)
    ));
    assert_eq!(manager.permissions().checks(), 5);
}

#[test]
fn camera_concurrency_limit_and_error_codes() {
    assert_eq!(CameraError::Disabled.code(), CAMERA_ERROR_DISABLED);
    assert_eq!(CameraError::Disconnected.code(), CAMERA_ERROR_DISCONNECTED);
    assert_eq!(CameraError::DeviceError.code(), CAMERA_ERROR_DEVICE);
    assert_eq!(CameraError::CameraInUse.code(), CAMERA_ERROR_IN_USE);
    assert_eq!(CameraError::MaxCamerasInUse.code(), CAMERA_ERROR_MAX_IN_USE);
    assert_eq!(CameraError::PermissionDenied.code(), CAMERA_PERMISSION_DENIED);
    assert_eq!(
        CameraError::InvalidTemplate(9).code(),
        CAMERA_ERROR_INVALID_ARGUMENT
    );
    assert_eq!(CameraError::CameraInUse.name(), "CAMERA_IN_USE");
    assert!(!CameraError::CameraInUse.to_string().is_empty());
    assert!(!CameraError::InvalidState("idle").to_string().is_empty());

    let mut manager = camera_manager_granted();
    manager.set_max_open_devices(1);
    let mut d0 = manager.open_camera("0").unwrap();
    assert!(matches!(
        manager.open_camera("1"),
        Err(CameraError::MaxCamerasInUse)
    ));
    assert_eq!(manager.open_count(), 1);
    manager.close_camera(&mut d0);
    let _d1 = manager.open_camera("1").unwrap();
    assert_eq!(manager.open_count(), 1);
    assert_eq!(manager.open_attempts(), 3);
    assert_eq!(manager.open_successes(), 2);
}

#[test]
fn camera_device_state_machine_and_templates() {
    let mut manager = camera_manager_granted();
    let mut device = manager.open_camera("0").unwrap();
    assert_eq!(device.id(), "0");
    assert_eq!(device.characteristics().sensor_width, 4032);

    for template in [
        TEMPLATE_PREVIEW,
        TEMPLATE_STILL_CAPTURE,
        TEMPLATE_RECORD,
        TEMPLATE_VIDEO_SNAPSHOT,
        TEMPLATE_ZERO_SHUTTER_LAG,
        TEMPLATE_MANUAL,
    ] {
        let request = device.create_capture_request(template).unwrap();
        assert_eq!(request.template, template);
        assert_eq!(request.template_name, template_name(template).unwrap());
    }
    assert_eq!(template_name(99), None);

    let preview = device.create_capture_request(TEMPLATE_PREVIEW).unwrap();
    assert_eq!(preview.template_name, "TEMPLATE_PREVIEW");
    assert_eq!(preview.fps_range, (15, 30));
    assert!(preview.auto_focus);
    assert!(!preview.flash);
    assert!(preview.repeating_capable);

    let still = device
        .create_capture_request(TEMPLATE_STILL_CAPTURE)
        .unwrap();
    assert!(!still.repeating_capable);
    assert!(still.flash);

    let record = device.create_capture_request(TEMPLATE_RECORD).unwrap();
    assert_eq!(record.fps_range, (30, 30));
    assert!(record.video_stabilization);

    let manual = device.create_capture_request(TEMPLATE_MANUAL).unwrap();
    assert!(!manual.auto_focus);

    assert!(matches!(
        device.create_capture_request(7),
        Err(CameraError::InvalidTemplate(7))
    ));

    device.simulate_disconnect();
    assert_eq!(device.state(), CameraDeviceState::Disconnected);
    assert!(matches!(
        device.create_capture_session(),
        Err(CameraError::Disconnected)
    ));
    assert!(matches!(
        device.create_capture_request(TEMPLATE_PREVIEW),
        Err(CameraError::Disconnected)
    ));

    manager.close_camera(&mut device);
    let mut errored = manager.open_camera("1").unwrap();
    errored.simulate_error();
    assert_eq!(errored.state(), CameraDeviceState::Error);
    assert!(matches!(
        errored.create_capture_session(),
        Err(CameraError::DeviceError)
    ));

    let mut closed = manager.open_camera("0").unwrap();
    manager.close_camera(&mut closed);
    assert_eq!(closed.state(), CameraDeviceState::Closed);
    assert!(matches!(
        closed.create_capture_session(),
        Err(CameraError::Disconnected)
    ));
    assert!(matches!(
        closed.create_capture_request(TEMPLATE_PREVIEW),
        Err(CameraError::Disconnected)
    ));
}

// ---------------------------------------------------------------------------
// Capture session / requests / synthetic frames
// ---------------------------------------------------------------------------

#[test]
fn capture_session_lifecycle() {
    let mut manager = camera_manager_granted();
    let mut device = manager.open_camera("0").unwrap();
    let mut session = device.create_capture_session().unwrap();
    assert_eq!(session.state(), CaptureSessionState::Idle);
    assert_eq!(session.device_id(), "0");
    assert!(session.outputs().is_empty());
    assert!(session.repeating_request().is_none());

    assert_eq!(
        session.next_preview_frame(),
        Err(CameraError::InvalidState("idle"))
    );
    let preview_req = device.create_capture_request(TEMPLATE_PREVIEW).unwrap();
    let still_req = device
        .create_capture_request(TEMPLATE_STILL_CAPTURE)
        .unwrap();
    assert_eq!(
        session.set_repeating_request(preview_req.clone()),
        Err(CameraError::InvalidState("idle"))
    );
    assert_eq!(
        session.capture_still(&still_req),
        Err(CameraError::InvalidState("idle"))
    );
    assert_eq!(
        session.stop_repeating(),
        Err(CameraError::InvalidState("idle"))
    );

    assert!(matches!(
        session.configure(&[]),
        Err(CameraError::InvalidOutput(_))
    ));
    assert!(matches!(
        session.configure(&[CaptureOutput::preview(0, 48)]),
        Err(CameraError::InvalidOutput(_))
    ));
    assert!(matches!(
        session.configure(&[CaptureOutput::preview(5000, 3000)]),
        Err(CameraError::FrameTooLarge { .. })
    ));
    assert_eq!(session.state(), CaptureSessionState::Idle);

    session
        .configure(&[
            CaptureOutput::preview(64, 48),
            CaptureOutput::still(32, 24),
        ])
        .unwrap();
    assert_eq!(session.state(), CaptureSessionState::Configured);
    assert_eq!(session.outputs().len(), 2);

    assert_eq!(
        session.next_preview_frame(),
        Err(CameraError::InvalidState("configured"))
    );
    assert_eq!(
        session.set_repeating_request(still_req.clone()),
        Err(CameraError::InvalidRepeatingTemplate(TEMPLATE_STILL_CAPTURE))
    );

    session.set_repeating_request(preview_req.clone()).unwrap();
    assert_eq!(session.state(), CaptureSessionState::Active);
    assert_eq!(
        session.repeating_request().map(|r| r.template),
        Some(TEMPLATE_PREVIEW)
    );
    assert_eq!(session.request_count(), 1);

    // Reconfiguring while a repeating request is active is rejected.
    assert_eq!(
        session.configure(&[CaptureOutput::preview(16, 16)]),
        Err(CameraError::InvalidState("active"))
    );

    let f0 = session.next_preview_frame().unwrap();
    assert_eq!((f0.width, f0.height), (64, 48));
    assert_eq!(f0.frame_number, 0);
    assert_eq!(f0.timestamp_ns, 1_000_000_000);
    assert_eq!(f0.format, PixelFormat::Rgba8888);
    let f1 = session.next_preview_frame().unwrap();
    assert_eq!(f1.frame_number, 1);
    assert_eq!(f1.timestamp_ns, 1_000_000_000 + 33_333_333);
    assert_eq!(session.preview_frame_count(), 2);

    session.stop_repeating().unwrap();
    assert_eq!(session.state(), CaptureSessionState::Configured);
    assert!(session.repeating_request().is_none());
    assert_eq!(
        session.next_preview_frame(),
        Err(CameraError::InvalidState("configured"))
    );
    assert_eq!(
        session.stop_repeating(),
        Err(CameraError::InvalidState("configured"))
    );

    // Still capture is allowed from Configured and uses the still output.
    let still_frame = session.capture_still(&still_req).unwrap();
    assert_eq!((still_frame.width, still_frame.height), (32, 24));
    assert_eq!(still_frame.frame_number, 2);
    assert_eq!(still_frame.data.len(), 32 * 24 * 4);
    assert_eq!(session.still_capture_count(), 1);
    assert_eq!(session.request_count(), 2);
    assert!(still_frame.timestamp_ns > f1.timestamp_ns);
    assert_eq!(
        session.capture_still(&preview_req),
        Err(CameraError::InvalidTemplate(TEMPLATE_PREVIEW))
    );

    session.set_repeating_request(preview_req).unwrap();
    assert_eq!(session.state(), CaptureSessionState::Active);
    session.close();
    assert_eq!(session.state(), CaptureSessionState::Closed);
    session.close();
    assert_eq!(session.state(), CaptureSessionState::Closed);
    assert!(session.repeating_request().is_none());

    assert_eq!(
        session.configure(&[CaptureOutput::preview(8, 8)]),
        Err(CameraError::InvalidState("closed"))
    );
    assert_eq!(
        session.set_repeating_request(device.create_capture_request(TEMPLATE_PREVIEW).unwrap()),
        Err(CameraError::InvalidState("closed"))
    );
    assert_eq!(
        session.next_preview_frame(),
        Err(CameraError::InvalidState("closed"))
    );
    assert_eq!(
        session.capture_still(&still_req),
        Err(CameraError::InvalidState("closed"))
    );
    assert_eq!(
        session.stop_repeating(),
        Err(CameraError::InvalidState("closed"))
    );
}

#[test]
fn preview_frames_are_timestamped_gradients() {
    let mut manager = camera_manager_granted();
    let mut device = manager.open_camera("0").unwrap();
    let mut session = device.create_capture_session().unwrap();
    session
        .configure(&[CaptureOutput::preview(8, 4)])
        .unwrap();
    let request = device.create_capture_request(TEMPLATE_PREVIEW).unwrap();
    session.set_repeating_request(request).unwrap();

    let frame = session.next_preview_frame_at(5_000_000_000).unwrap();
    assert_eq!((frame.width, frame.height), (8, 4));
    assert_eq!(frame.data.len(), 8 * 4 * 4);
    assert_eq!(frame.frame_number, 0);
    assert_eq!(frame.timestamp_ns, 5_000_000_000);
    assert_eq!(frame.format, PixelFormat::Rgba8888);

    // Red ramps left -> right, green ramps top -> bottom, alpha is opaque.
    let left = frame.pixel(0, 0).unwrap();
    let mid = frame.pixel(4, 0).unwrap();
    let right = frame.pixel(7, 0).unwrap();
    assert_eq!(left[0], 0);
    assert!(mid[0] > left[0] && right[0] > mid[0]);
    assert_eq!(right[0], 255);
    assert_eq!(frame.pixel(0, 0).unwrap()[1], 0);
    assert_eq!(frame.pixel(0, 1).unwrap()[1], 85);
    assert_eq!(frame.pixel(0, 3).unwrap()[1], 255);
    for (x, y) in [(0, 0), (3, 1), (7, 3)] {
        assert_eq!(frame.pixel(x, y).unwrap()[3], 255);
    }
    assert!(frame.pixel(8, 0).is_none());
    assert!(frame.pixel(0, 4).is_none());

    // Blue carries the timestamp/frame phase, so the corner pixel moves.
    let phase = (5_000_000_000u64 / 1_000_000) as u32;
    assert_eq!(left[2], (phase & 0xFF) as u8);
    assert_eq!(
        right[2],
        ((7 + 0u32).wrapping_add(phase) & 0xFF) as u8
    );

    // The session clock advances by one frame period after a supplied stamp.
    let next = session.next_preview_frame().unwrap();
    assert_eq!(next.timestamp_ns, 5_000_000_000 + 33_333_333);
    assert_eq!(next.frame_number, 1);

    let later = session.next_preview_frame_at(5_100_000_000).unwrap();
    assert_ne!(
        frame.pixel(0, 0).unwrap()[2],
        later.pixel(0, 0).unwrap()[2]
    );

    // Deterministic pure generator.
    let a = generate_gradient_rgba(8, 4, 0, 0).unwrap();
    let b = generate_gradient_rgba(8, 4, 0, 0).unwrap();
    assert_eq!(a, b);
    let c = generate_gradient_rgba(8, 4, 0, 100_000_000).unwrap();
    assert_ne!(a, c);
    assert_eq!(generate_gradient_rgba(0, 4, 0, 0), Err(CameraError::InvalidOutput("frame dimensions must be non-zero".to_string())));
    assert_eq!(
        generate_gradient_rgba(5000, 3000, 0, 0),
        Err(CameraError::FrameTooLarge {
            width: 5000,
            height: 3000
        })
    );
}

#[test]
fn capture_still_output_selection() {
    let mut manager = camera_manager_granted();
    let mut device = manager.open_camera("0").unwrap();
    let still_req = device
        .create_capture_request(TEMPLATE_STILL_CAPTURE)
        .unwrap();

    // Preview-only session falls back to the preview output dimensions.
    let mut preview_only = device.create_capture_session().unwrap();
    preview_only
        .configure(&[CaptureOutput::preview(16, 12)])
        .unwrap();
    let frame = preview_only.capture_still(&still_req).unwrap();
    assert_eq!((frame.width, frame.height), (16, 12));
    assert_eq!(frame.frame_number, 0);
    assert_eq!(preview_only.still_capture_count(), 1);

    // Video-only session has no still/preview output.
    let mut video_only = device.create_capture_session().unwrap();
    video_only
        .configure(&[CaptureOutput::video(32, 24)])
        .unwrap();
    assert!(matches!(
        video_only.capture_still(&still_req),
        Err(CameraError::InvalidOutput(_))
    ));

    // Preview without any configured output requires configuration first.
    let mut idle = device.create_capture_session().unwrap();
    assert_eq!(
        idle.capture_still(&still_req),
        Err(CameraError::InvalidState("idle"))
    );
}

#[test]
fn preview_without_preview_output_is_rejected() {
    let mut manager = camera_manager_granted();
    let mut device = manager.open_camera("0").unwrap();
    let mut session = device.create_capture_session().unwrap();
    session
        .configure(&[CaptureOutput::video(32, 24)])
        .unwrap();
    let record = device.create_capture_request(TEMPLATE_RECORD).unwrap();
    session.set_repeating_request(record).unwrap();
    assert_eq!(session.state(), CaptureSessionState::Active);
    assert!(matches!(
        session.next_preview_frame(),
        Err(CameraError::InvalidOutput(_))
    ));
}

// ---------------------------------------------------------------------------
// AudioRecord
// ---------------------------------------------------------------------------

#[test]
fn audio_record_config_validation() {
    assert_eq!(AudioRecordConfig::new(8000, 1).validate(), Ok(()));
    assert_eq!(AudioRecordConfig::new(44100, 2).validate(), Ok(()));
    assert_eq!(
        AudioRecordConfig::new(MAX_SAMPLE_RATE, MAX_CHANNEL_COUNT).validate(),
        Ok(())
    );
    assert_eq!(
        AudioRecordConfig::new(3999, 1).validate(),
        Err(ERROR_BAD_VALUE)
    );
    assert_eq!(
        AudioRecordConfig::new(192_001, 1).validate(),
        Err(ERROR_BAD_VALUE)
    );
    assert_eq!(
        AudioRecordConfig::new(8000, 0).validate(),
        Err(ERROR_BAD_VALUE)
    );
    assert_eq!(
        AudioRecordConfig::new(8000, 9).validate(),
        Err(ERROR_BAD_VALUE)
    );
    let float_cfg = AudioRecordConfig {
        encoding: ENCODING_PCM_FLOAT,
        ..AudioRecordConfig::new(8000, 1)
    };
    assert_eq!(float_cfg.validate(), Err(ERROR_BAD_VALUE));
    let eight_bit = AudioRecordConfig {
        encoding: ENCODING_PCM_8BIT,
        ..AudioRecordConfig::new(8000, 1)
    };
    assert_eq!(eight_bit.validate(), Err(ERROR_BAD_VALUE));
    assert_eq!(
        AudioRecordConfig::new(8000, 1).with_source(10).validate(),
        Err(ERROR_BAD_VALUE)
    );
    assert_eq!(
        AudioRecordConfig::new(8000, 1)
            .with_source(AUDIO_SOURCE_VOICE_RECOGNITION)
            .validate(),
        Ok(())
    );

    let cfg = AudioRecordConfig::new(8000, 2);
    assert_eq!(cfg.bytes_per_sample(), 2);
    assert_eq!(cfg.bytes_per_frame(), 4);

    assert!(AudioRecord::new(AudioRecordConfig::new(8000, 1), 0).is_err());
    assert_eq!(
        AudioRecord::new(AudioRecordConfig::new(8000, 2), 3).err(),
        Some(ERROR_BAD_VALUE)
    );
    assert_eq!(
        AudioRecord::new(AudioRecordConfig::new(8000, 1), 2)
            .map(|r| r.buffer_capacity_frames())
            .ok(),
        Some(1)
    );
}

#[test]
fn audio_min_buffer_size() {
    let mono = get_min_buffer_size(44100, 1, ENCODING_PCM_16BIT);
    let stereo = get_min_buffer_size(44100, 2, ENCODING_PCM_16BIT);
    assert!(mono > 0);
    assert_eq!(stereo, mono * 2);
    assert_eq!(mono % 2, 0);
    assert_eq!(get_min_buffer_size(8000, 1, ENCODING_PCM_16BIT), 256 * 2);
    assert_eq!(
        get_min_buffer_size(44100, 1, ENCODING_PCM_FLOAT),
        ERROR_BAD_VALUE
    );
    assert_eq!(get_min_buffer_size(0, 1, ENCODING_PCM_16BIT), ERROR_BAD_VALUE);
    assert_eq!(
        get_min_buffer_size(8000, 0, ENCODING_PCM_16BIT),
        ERROR_BAD_VALUE
    );

    // A default-buffer record holds exactly the default frame count.
    let record = AudioRecord::with_default_buffer(AudioRecordConfig::new(16000, 2)).unwrap();
    assert_eq!(record.buffer_capacity_frames(), DEFAULT_BUFFER_FRAMES);
    assert_eq!(
        record.buffer_size_bytes(),
        DEFAULT_BUFFER_FRAMES * 4
    );
}

#[test]
fn audio_record_state_machine() {
    let cfg = AudioRecordConfig::new(8000, 1);
    let mut record = AudioRecord::new(cfg, 1600).unwrap();
    assert_eq!(record.state(), STATE_INITIALIZED);
    assert_eq!(record.sample_rate(), 8000);
    assert_eq!(record.channel_count(), 1);
    assert_eq!(record.buffer_capacity_frames(), 800);
    assert_eq!(record.buffer_size_bytes(), 1600);
    assert!(!record.is_recording());
    assert!(record.mic_simulation_enabled());

    let mut buf = [0i16; 8];
    assert_eq!(record.read_pcm16(&mut buf), Err(ERROR_INVALID_OPERATION));
    assert_eq!(record.write_pcm16(&[1, 2]), Err(ERROR_INVALID_OPERATION));
    let mut bytes = [0u8; 8];
    assert_eq!(record.read_bytes(&mut bytes), Err(ERROR_INVALID_OPERATION));
    assert_eq!(record.stop(), ERROR_INVALID_OPERATION);

    assert_eq!(record.start_recording(), SUCCESS);
    assert_eq!(record.state(), STATE_RECORDING);
    assert!(record.is_recording());
    assert_eq!(record.start_recording(), ERROR_INVALID_OPERATION);

    assert_eq!(record.read_pcm16(&mut buf), Ok(8));
    assert_eq!(record.stop(), SUCCESS);
    assert_eq!(record.state(), STATE_STOPPED);
    assert!(!record.is_recording());
    assert_eq!(record.stop(), ERROR_INVALID_OPERATION);
    assert_eq!(record.read_pcm16(&mut buf), Err(ERROR_INVALID_OPERATION));

    assert_eq!(record.start_recording(), SUCCESS);
    assert_eq!(record.read_pcm16(&mut buf), Ok(8));

    assert_eq!(record.release(), SUCCESS);
    assert_eq!(record.state(), STATE_UNINITIALIZED);
    assert_eq!(record.available_samples(), 0);
    assert_eq!(record.start_recording(), ERROR_INVALID_OPERATION);
    assert_eq!(record.stop(), ERROR_INVALID_OPERATION);
    assert_eq!(record.read_pcm16(&mut buf), Err(ERROR_INVALID_OPERATION));
    assert_eq!(record.release(), SUCCESS);

    // Zero-length reads/writes on a live recording are no-ops.
    let mut live = AudioRecord::new(cfg, 1600).unwrap();
    assert_eq!(live.start_recording(), SUCCESS);
    assert_eq!(live.read_pcm16(&mut []), Ok(0));
    assert_eq!(live.write_pcm16(&[]), Ok(0));
    assert_eq!(live.read_bytes(&mut []), Ok(0));
    assert_eq!(live.generated_frames(), 0);
}

#[test]
fn sine_tone_generator_shape() {
    let mut tone = SineTone::new(1000.0, 0.5, 8000, 1);
    assert_eq!(tone.frequency_hz(), 1000.0);
    assert_eq!(tone.amplitude(), 0.5);
    assert_eq!(tone.sample_rate(), 8000);
    assert_eq!(tone.channels(), 1);

    let mut samples = vec![0i16; 8000];
    tone.fill(&mut samples);
    let peak = samples
        .iter()
        .map(|s| (*s as i32).abs())
        .max()
        .unwrap_or(0);
    assert!((peak - 16384).abs() <= 2, "peak {peak}");
    assert_eq!(signed_changes(&samples), 1999);
    assert!((tone.phase() - 0.0).abs() < 1e-3);

    // Stereo channels are half a period apart (out of phase).
    let mut stereo = SineTone::new(1000.0, 0.5, 8000, 2);
    let mut frame = [0i16; 2];
    stereo.fill_frame(&mut frame);
    assert_eq!(frame, [0, 0]);
    stereo.fill_frame(&mut frame);
    assert!(frame[0] > 0);
    assert!((frame[0] as i32 + frame[1] as i32).abs() <= 1);
    let mut odd = [9i16; 3];
    stereo.fill(&mut odd);
    assert_ne!(odd[0], 9);
    assert_ne!(odd[1], 9);
    assert_eq!(odd[2], 0);

    assert_eq!(tone.set(10.0, 0.5), Err(ERROR_BAD_VALUE));
    assert_eq!(tone.set(5000.0, 0.5), Err(ERROR_BAD_VALUE));
    assert_eq!(tone.set(1000.0, 1.5), Err(ERROR_BAD_VALUE));
    assert_eq!(tone.set(1000.0, -0.1), Err(ERROR_BAD_VALUE));
    assert_eq!(tone.set(f32::NAN, 0.5), Err(ERROR_BAD_VALUE));
    assert_eq!(tone.set(2000.0, 0.25), Ok(()));
    assert_eq!(tone.frequency_hz(), 2000.0);
    assert_eq!(tone.amplitude(), 0.25);
    tone.reset_phase();
    assert_eq!(tone.phase(), 0.0);

    // Invalid constructor values fall back to defaults instead of panicking.
    let fallback = SineTone::new(f32::INFINITY, 5.0, 8000, 1);
    assert_eq!(fallback.frequency_hz(), 440.0);
    assert_eq!(fallback.amplitude(), 1.0);
}

#[test]
fn audio_record_read_generates_sine_tone() {
    let cfg = AudioRecordConfig::new(8000, 1);
    let mut record = AudioRecord::new(cfg, 16_000).unwrap();
    assert_eq!(record.set_tone(1000.0, 0.5), Ok(()));
    assert_eq!(record.start_recording(), SUCCESS);

    let mut captured = Vec::new();
    for _ in 0..8 {
        let mut chunk = [0i16; 1000];
        assert_eq!(record.read_pcm16(&mut chunk), Ok(1000));
        captured.extend_from_slice(&chunk);
    }
    assert_eq!(captured.len(), 8000);
    assert_eq!(signed_changes(&captured), 1999);
    let peak = captured
        .iter()
        .map(|s| (*s as i32).abs())
        .max()
        .unwrap_or(0);
    assert!((peak - 16384).abs() <= 2, "peak {peak}");
    assert_eq!(record.generated_frames(), 8000);
    assert_eq!(record.read_frames(), 8000);
    assert_eq!(record.available_frames(), 0);
    assert_eq!(record.dropped_frames(), 0);

    // With simulation disabled an idle ring yields zero samples.
    record.set_mic_simulation(false);
    assert!(!record.mic_simulation_enabled());
    let mut buf = [0i16; 16];
    assert_eq!(record.read_pcm16(&mut buf), Ok(0));
    assert_eq!(record.generated_frames(), 8000);
}

#[test]
fn audio_record_write_pcm16_round_trip() {
    let cfg = AudioRecordConfig::new(8000, 1);
    let mut record = AudioRecord::new(cfg, 16).unwrap();
    record.set_mic_simulation(false);
    assert_eq!(record.start_recording(), SUCCESS);

    assert_eq!(record.write_pcm16(&[10, 20, 30]), Ok(3));
    assert_eq!(record.available_frames(), 3);
    assert_eq!(record.injected_frames(), 3);
    assert_eq!(record.generated_frames(), 0);

    let mut buf = [0i16; 8];
    assert_eq!(record.read_pcm16(&mut buf), Ok(3));
    assert_eq!(&buf[..3], &[10, 20, 30]);
    assert_eq!(record.available_frames(), 0);
    assert_eq!(record.read_frames(), 3);
    assert_eq!(record.read_pcm16(&mut buf), Ok(0));
}

#[test]
fn audio_record_ring_buffer_overflow_drops_oldest() {
    let cfg = AudioRecordConfig::new(8000, 1);
    let mut record = AudioRecord::new(cfg, 8).unwrap(); // 4 frames
    record.set_mic_simulation(false);
    assert_eq!(record.start_recording(), SUCCESS);

    assert_eq!(record.write_pcm16(&[0, 1, 2, 3, 4, 5, 6, 7, 8, 9]), Ok(10));
    assert_eq!(record.available_frames(), 4);
    assert_eq!(record.dropped_frames(), 6);
    assert_eq!(record.injected_frames(), 10);

    let mut buf = [0i16; 4];
    assert_eq!(record.read_pcm16(&mut buf), Ok(4));
    assert_eq!(buf, [6, 7, 8, 9]);

    // A read larger than the ring capacity only returns what fits.
    record.set_mic_simulation(true);
    let mut oversized = [0i16; 16];
    assert_eq!(record.read_pcm16(&mut oversized), Ok(4));
    assert_eq!(record.available_frames(), 0);
}

#[test]
fn audio_record_stereo_interleaving_and_alignment() {
    let cfg = AudioRecordConfig::new(16000, 2);
    let mut record = AudioRecord::new(cfg, 16).unwrap(); // 4 frames
    record.set_mic_simulation(false);
    assert_eq!(record.start_recording(), SUCCESS);

    // Partial trailing frame is ignored on write.
    assert_eq!(record.write_pcm16(&[1]), Ok(0));
    assert_eq!(record.injected_frames(), 0);

    assert_eq!(record.write_pcm16(&[100, -100, 200, -200]), Ok(4));
    assert_eq!(record.available_frames(), 2);

    // An odd sample count reads only whole frames.
    let mut short = [0i16; 3];
    assert_eq!(record.read_pcm16(&mut short), Ok(2));
    assert_eq!(&short[..2], &[100, -100]);

    let mut rest = [0i16; 2];
    assert_eq!(record.read_pcm16(&mut rest), Ok(2));
    assert_eq!(rest, [200, -200]);
    assert_eq!(record.read_frames(), 2);

    // Byte read rounds down to whole frames (4 bytes per stereo frame).
    assert_eq!(record.write_pcm16(&[0x0102, 0x0304, 0x0506, 0x0708]), Ok(4));
    let mut bytes = [0u8; 7];
    assert_eq!(record.read_bytes(&mut bytes), Ok(4));
    assert_eq!(&bytes[..4], &[0x02, 0x01, 0x04, 0x03]);
    let mut tail = [0u8; 7];
    assert_eq!(record.read_bytes(&mut tail), Ok(4));
    assert_eq!(&tail[..4], &[0x06, 0x05, 0x08, 0x07]);
}

#[test]
fn audio_record_read_bytes_matches_pcm16_little_endian() {
    let cfg = AudioRecordConfig::new(8000, 1);
    let mut reference = AudioRecord::new(cfg, 1600).unwrap();
    let mut byte_record = AudioRecord::new(cfg, 1600).unwrap();
    reference.set_tone(1000.0, 0.5).unwrap();
    byte_record.set_tone(1000.0, 0.5).unwrap();
    assert_eq!(reference.start_recording(), SUCCESS);
    assert_eq!(byte_record.start_recording(), SUCCESS);

    let mut shorts = [0i16; 8];
    assert_eq!(reference.read_pcm16(&mut shorts), Ok(8));
    let mut bytes = [0u8; 16];
    assert_eq!(byte_record.read_bytes(&mut bytes), Ok(16));
    for (i, sample) in shorts.iter().enumerate() {
        assert_eq!([bytes[i * 2], bytes[i * 2 + 1]], sample.to_le_bytes());
    }

    // Odd byte counts round down to whole samples.
    let mut odd = [0u8; 7];
    assert_eq!(byte_record.read_bytes(&mut odd), Ok(6));
}

// ---------------------------------------------------------------------------
// AudioRecord host, permissions, HLE signatures
// ---------------------------------------------------------------------------

#[test]
fn audio_host_permission_gating_and_handles() {
    let mut host = AudioRecordHost::new();
    let cfg = AudioRecordConfig::new(8000, 1);
    assert_eq!(
        host.create_record(cfg, 1600),
        Err(ERROR_PERMISSION_DENIED)
    );
    assert_eq!(host.permissions().checks(), 1);
    assert_eq!(host.permissions().denials(), 1);
    assert_eq!(host.handle_count(), 0);

    host.grant_permission(PERMISSION_RECORD_AUDIO);
    assert_eq!(host.permissions().granted(), vec![PERMISSION_RECORD_AUDIO]);
    let h1 = host.create_record(cfg, 1600).unwrap();
    let h2 = host.create_record(cfg, 800).unwrap();
    assert_eq!((h1, h2), (1, 2));
    assert_eq!(host.handle_count(), 2);
    assert!(host.record(h1).is_some());
    assert!(host.record(99).is_none());

    assert_eq!(host.start(h1), SUCCESS);
    assert_eq!(host.start(h1), ERROR_INVALID_OPERATION);
    let mut buf = [0i16; 16];
    assert_eq!(host.read_pcm16(h1, &mut buf), Ok(16));
    assert_eq!(host.write_pcm16(h1, &[1, 2]), Ok(2));
    let mut bytes = [0u8; 8];
    assert_eq!(host.read_bytes(h1, &mut bytes), Ok(8));
    assert_eq!(host.stop(h1), SUCCESS);
    assert_eq!(host.stop(h1), ERROR_INVALID_OPERATION);

    assert_eq!(host.release_record(h1), SUCCESS);
    assert_eq!(host.release_record(h1), ERROR_DEAD_OBJECT);
    assert_eq!(host.start(h1), ERROR_DEAD_OBJECT);
    assert_eq!(host.stop(h1), ERROR_DEAD_OBJECT);
    assert_eq!(host.read_pcm16(h1, &mut buf), Err(ERROR_DEAD_OBJECT));
    assert_eq!(host.write_pcm16(h1, &[1]), Err(ERROR_DEAD_OBJECT));
    assert_eq!(host.read_bytes(h1, &mut bytes), Err(ERROR_DEAD_OBJECT));

    assert_eq!(host.release_record(h2), SUCCESS);
    assert_eq!(host.handle_count(), 0);
    assert_eq!(host.permissions().checks(), 3);
    assert_eq!(host.permissions().denials(), 1);

    host.revoke_permission(PERMISSION_RECORD_AUDIO);
    assert_eq!(
        host.create_record(cfg, 1600),
        Err(ERROR_PERMISSION_DENIED)
    );
    assert_eq!(host.permissions().denials(), 2);
}

#[test]
fn audio_record_hle_signature_table() {
    let required = [
        "native_setup",
        "native_start",
        "native_stop",
        "native_release",
        "native_read_in_short_array",
        "native_read_in_byte_array",
        "native_get_min_buff_size",
        "native_get_buffer_size_in_frames",
        "native_get_sample_rate",
        "native_get_channel_count",
        "native_get_state",
    ];
    assert_eq!(AUDIO_RECORD_HLE_SIGNATURES.len(), required.len());
    let mut seen = BTreeSet::new();
    for sig in AUDIO_RECORD_HLE_SIGNATURES {
        assert!(seen.insert(sig.method), "duplicate method {}", sig.method);
        assert!(required.contains(&sig.method), "unexpected {}", sig.method);
        assert!(sig.descriptor.starts_with('('), "{}", sig.method);
        assert!(
            sig.descriptor.ends_with('I') || sig.descriptor.ends_with('V'),
            "{}",
            sig.method
        );
        assert!(!sig.args.is_empty());
        assert!(!sig.returns.is_empty());
        assert_eq!(audio_record_hle_signature(sig.method), Some(sig));
        assert!(is_audio_record_hle_method(sig.method));
    }
    assert!(audio_record_hle_signature("native_forbidden").is_none());
    assert!(!is_audio_record_hle_method("native_forbidden"));
}

#[test]
fn audio_record_hle_dispatch_flow() {
    let mut host = AudioRecordHost::new();

    // Setup is permission gated.
    assert_eq!(
        host.dispatch_native("native_setup", &[8000, 1, 2, 1600, 1]),
        ERROR_PERMISSION_DENIED as i64
    );
    host.grant_permission(PERMISSION_RECORD_AUDIO);

    let min = host.dispatch_native("native_get_min_buff_size", &[8000, 1, 2]);
    assert_eq!(min, get_min_buffer_size(8000, 1, 2) as i64);
    assert_eq!(
        host.dispatch_native("native_get_min_buff_size", &[8000, 1, 3]),
        ERROR_BAD_VALUE as i64
    );

    let handle = host.dispatch_native("native_setup", &[8000, 1, 2, 1600, 1]);
    assert!(handle > 0);
    let handle = handle as i64;
    assert_eq!(host.handle_count(), 1);

    assert_eq!(
        host.dispatch_native("native_get_buffer_size_in_frames", &[handle]),
        800
    );
    assert_eq!(host.dispatch_native("native_get_sample_rate", &[handle]), 8000);
    assert_eq!(
        host.dispatch_native("native_get_channel_count", &[handle]),
        1
    );
    assert_eq!(
        host.dispatch_native("native_get_state", &[handle]),
        STATE_INITIALIZED as i64
    );

    assert_eq!(
        host.dispatch_native("native_start", &[handle]),
        SUCCESS as i64
    );
    assert_eq!(
        host.dispatch_native("native_get_state", &[handle]),
        STATE_RECORDING as i64
    );
    host.record_mut(handle as i32)
        .unwrap()
        .set_tone(1000.0, 0.5)
        .unwrap();

    assert_eq!(
        host.dispatch_native("native_read_in_short_array", &[handle, 80]),
        80
    );
    assert_eq!(host.last_read().len(), 80);
    assert!(host.last_read().iter().any(|&s| s != 0));
    assert_eq!(signed_changes(host.last_read()), 19);

    assert_eq!(
        host.dispatch_native("native_read_in_byte_array", &[handle, 16]),
        16
    );
    assert_eq!(host.last_read_bytes().len(), 16);

    assert_eq!(
        host.dispatch_native("native_stop", &[handle]),
        SUCCESS as i64
    );
    assert_eq!(
        host.dispatch_native("native_release", &[handle]),
        SUCCESS as i64
    );
    assert_eq!(host.handle_count(), 0);
    assert_eq!(
        host.dispatch_native("native_start", &[handle]),
        ERROR_DEAD_OBJECT as i64
    );
    assert_eq!(
        host.dispatch_native("native_read_in_short_array", &[handle, 8]),
        ERROR_DEAD_OBJECT as i64
    );
    assert_eq!(
        host.dispatch_native("native_get_state", &[handle]),
        ERROR_DEAD_OBJECT as i64
    );
    assert_eq!(host.dispatch_native("unknown_method", &[]), ERROR as i64);
    assert!(host.calls() > 0);
}

#[test]
fn audio_host_injected_pcm_dispatches_to_guest() {
    let mut host = AudioRecordHost::new();
    host.grant_permission(PERMISSION_RECORD_AUDIO);
    let handle = host
        .create_record(AudioRecordConfig::new(16000, 2), 1600)
        .unwrap();
    host.record_mut(handle).unwrap().set_mic_simulation(false);
    assert_eq!(host.start(handle), SUCCESS);

    assert_eq!(host.write_pcm16(handle, &[1, 2, 3, 4]), Ok(4));
    assert_eq!(
        host.dispatch_native("native_read_in_short_array", &[handle as i64, 4]),
        4
    );
    assert_eq!(host.last_read(), &[1, 2, 3, 4]);

    assert_eq!(host.write_pcm16(handle, &[5, 6]), Ok(2));
    assert_eq!(
        host.dispatch_native("native_read_in_short_array", &[handle as i64, 2]),
        2
    );
    assert_eq!(host.last_read(), &[5, 6]);

    // A read with no frames available returns 0 and clears last_read.
    assert_eq!(
        host.dispatch_native("native_read_in_short_array", &[handle as i64, 2]),
        0
    );
    assert!(host.last_read().is_empty());
}

// ---------------------------------------------------------------------------
// Combined host
// ---------------------------------------------------------------------------

#[test]
fn camera_audio_host_integration() {
    let mut host = CameraAudioHost::new();
    assert!(!host.is_granted(PERMISSION_CAMERA));
    assert!(!host.is_granted(PERMISSION_RECORD_AUDIO));
    assert!(matches!(
        host.open_camera("0"),
        Err(CameraError::PermissionDenied)
    ));
    assert_eq!(
        host.create_record(AudioRecordConfig::new(8000, 1), 1600),
        Err(ERROR_PERMISSION_DENIED)
    );

    host.grant_media_permissions();
    assert!(host.is_granted(PERMISSION_CAMERA));
    assert!(host.is_granted(PERMISSION_RECORD_AUDIO));
    assert_eq!(
        host.camera.permissions().granted(),
        vec![PERMISSION_CAMERA, PERMISSION_RECORD_AUDIO]
    );

    let mut device = host.open_camera("0").unwrap();
    let mut session = device.create_capture_session().unwrap();
    session
        .configure(&[
            CaptureOutput::preview(32, 24),
            CaptureOutput::video(32, 24),
        ])
        .unwrap();
    let request = device.create_capture_request(TEMPLATE_RECORD).unwrap();
    session.set_repeating_request(request).unwrap();
    let frame = session.next_preview_frame().unwrap();
    assert_eq!((frame.width, frame.height, frame.frame_number), (32, 24, 0));
    assert_eq!(frame.data.len(), 32 * 24 * 4);

    let handle = host
        .create_record(AudioRecordConfig::new(8000, 1), 1600)
        .unwrap();
    assert_eq!(host.audio.start(handle), SUCCESS);
    let mut pcm = [0i16; 160];
    assert_eq!(host.audio.read_pcm16(handle, &mut pcm), Ok(160));
    assert_eq!(host.audio.stop(handle), SUCCESS);

    host.close_camera(&mut device);
    assert_eq!(device.state(), CameraDeviceState::Closed);
    assert!(!host.camera.is_open("0"));
    assert_eq!(host.camera.open_count(), 0);
    session.close();
    assert_eq!(session.state(), CaptureSessionState::Closed);

    host.revoke_permission(PERMISSION_CAMERA);
    assert!(!host.is_granted(PERMISSION_CAMERA));
    assert!(matches!(
        host.open_camera("1"),
        Err(CameraError::PermissionDenied)
    ));
    // Audio permission remains granted.
    assert!(host.is_granted(PERMISSION_RECORD_AUDIO));
    let second = host
        .create_record(AudioRecordConfig::new(8000, 1), 1600)
        .unwrap();
    assert_eq!(host.audio.start(second), SUCCESS);
}
