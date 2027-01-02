// SPDX-License-Identifier: GPL-3.0-or-later
//! Stage 11 tests for the Android NDK `libmediandk` host state machine:
//! `AMediaCodec`, `AMediaFormat`, `AMediaCrypto`, `AMediaExtractor`,
//! `AMediaMuxer` software buffer queues, async callback emulation and error
//! codes.

use minidex_m8::media_codec_host::{
    codec_name_for_mime, parse_codec_name, AsyncCallback, BufferInfo, CodecEvent, CodecKind,
    CodecState, DataSource, ExtractorSample, MediaCodecHost, MediaFormat, MuxerState,
    OutputDequeue, AMEDIACODEC_BUFFER_FLAG_CODEC_CONFIG, AMEDIACODEC_BUFFER_FLAG_END_OF_STREAM,
    AMEDIACODEC_BUFFER_FLAG_KEY_FRAME, AMEDIACODEC_CONFIGURE_FLAG_ENCODE,
    AMEDIACODEC_INFO_OUTPUT_BUFFERS_CHANGED, AMEDIACODEC_INFO_OUTPUT_FORMAT_CHANGED,
    AMEDIACODEC_INFO_TRY_AGAIN_LATER, AMEDIA_ERROR_INVALID_OPERATION,
    AMEDIA_ERROR_INVALID_OBJECT, AMEDIA_ERROR_INVALID_PARAMETER, AMEDIA_OK, CLEAR_KEY_UUID,
    COLOR_FORMAT_YUV420_FLEXIBLE, SUPPORTED_CODECS, WIDEVINE_UUID,
};

fn format_with(host: &mut MediaCodecHost, mime: &str, w: i32, h: i32, max_input: i32) -> u64 {
    let fmt = host.create_format();
    assert_eq!(host.format_set_string(fmt, "mime", mime), AMEDIA_OK);
    assert_eq!(host.format_set_i32(fmt, "width", w), AMEDIA_OK);
    assert_eq!(host.format_set_i32(fmt, "height", h), AMEDIA_OK);
    assert_eq!(host.format_set_i32(fmt, "max-input-size", max_input), AMEDIA_OK);
    fmt
}

// ---------------------------------------------------------------------------
// Format getters / setters
// ---------------------------------------------------------------------------

#[test]
fn format_roundtrip_all_types() {
    let mut host = MediaCodecHost::new();
    let fmt = host.create_format();
    assert_eq!(host.format_len(fmt).unwrap(), 0);
    assert!(host.format_keys(fmt).unwrap().is_empty());

    assert_eq!(host.format_set_string(fmt, "mime", "video/avc"), AMEDIA_OK);
    assert_eq!(host.format_set_i32(fmt, "width", 1920), AMEDIA_OK);
    assert_eq!(host.format_set_i32(fmt, "height", 1080), AMEDIA_OK);
    assert_eq!(host.format_set_i32(fmt, "bitrate", 8_000_000), AMEDIA_OK);
    assert_eq!(host.format_set_f32(fmt, "frame-rate", 29.97), AMEDIA_OK);
    assert_eq!(host.format_set_i32(fmt, "color-format", 21), AMEDIA_OK);
    assert_eq!(host.format_set_i32(fmt, "profile", 1), AMEDIA_OK);
    assert_eq!(host.format_set_i32(fmt, "level", 4096), AMEDIA_OK);
    assert_eq!(host.format_set_i64(fmt, "durationUs", 12_345_678_901), AMEDIA_OK);
    assert_eq!(
        host.format_set_buffer(fmt, "csd-0", &[0, 0, 0, 1, 0x67, 0x42]),
        AMEDIA_OK
    );
    assert_eq!(host.format_set_buffer(fmt, "csd-1", &[0, 0, 0, 1, 0x68]), AMEDIA_OK);

    assert_eq!(host.format_get_string(fmt, "mime").unwrap().as_deref(), Some("video/avc"));
    assert_eq!(host.format_get_i32(fmt, "width").unwrap(), Some(1920));
    assert_eq!(host.format_get_i32(fmt, "height").unwrap(), Some(1080));
    assert_eq!(host.format_get_i32(fmt, "bitrate").unwrap(), Some(8_000_000));
    assert_eq!(host.format_get_f32(fmt, "frame-rate").unwrap(), Some(29.97));
    assert_eq!(host.format_get_i32(fmt, "color-format").unwrap(), Some(21));
    assert_eq!(host.format_get_i32(fmt, "profile").unwrap(), Some(1));
    assert_eq!(host.format_get_i32(fmt, "level").unwrap(), Some(4096));
    assert_eq!(host.format_get_i64(fmt, "durationUs").unwrap(), Some(12_345_678_901));
    assert_eq!(
        host.format_get_buffer(fmt, "csd-0").unwrap(),
        Some(&[0u8, 0, 0, 1, 0x67, 0x42][..])
    );
    assert_eq!(host.format_get_buffer(fmt, "csd-1").unwrap(), Some(&[0u8, 0, 0, 1, 0x68][..]));

    // Type mismatches read as absent, matching the NDK `false` return.
    assert_eq!(host.format_get_i32(fmt, "mime").unwrap(), None);
    assert_eq!(host.format_get_string(fmt, "width").unwrap(), None);
    assert_eq!(host.format_get_buffer(fmt, "width").unwrap(), None);
    assert_eq!(host.format_get_i32(fmt, "missing").unwrap(), None);

    assert_eq!(host.format_len(fmt).unwrap(), 11);
    assert_eq!(host.format_has_key(fmt, "csd-0").unwrap(), true);
    let keys = host.format_keys(fmt).unwrap();
    assert!(keys.contains(&"mime".to_string()));
    assert!(keys.contains(&"csd-1".to_string()));

    assert_eq!(host.format_remove_key(fmt, "csd-1"), AMEDIA_OK);
    assert_eq!(host.format_has_key(fmt, "csd-1").unwrap(), false);
    assert_eq!(host.format_len(fmt).unwrap(), 10);

    let snap = host.format_snapshot(fmt).unwrap();
    assert_eq!(snap.mime(), Some("video/avc"));
    assert_eq!(snap.width(), Some(1920));
    assert_eq!(snap.csd(0), Some(&[0u8, 0, 0, 1, 0x67, 0x42][..]));

    assert_eq!(host.delete_format(fmt), AMEDIA_OK);
    assert_eq!(host.delete_format(fmt), AMEDIA_ERROR_INVALID_OBJECT);
    assert_eq!(host.format_get_string(fmt, "mime"), Err(AMEDIA_ERROR_INVALID_OBJECT));
    assert_eq!(host.format_set_i32(fmt, "width", 1), AMEDIA_ERROR_INVALID_OBJECT);

    // Inherent MediaFormat convenience API.
    let mut direct = MediaFormat::new();
    direct.set_mime("video/hevc");
    direct.set_dimensions(1280, 720);
    direct.set_csd(0, &[1, 2, 3]);
    direct.set_bitrate(500_000);
    direct.set_frame_rate(60.0);
    direct.set_color_format(COLOR_FORMAT_YUV420_FLEXIBLE);
    direct.set_profile(2);
    direct.set_level(1);
    assert_eq!(direct.mime(), Some("video/hevc"));
    assert_eq!(direct.width(), Some(1280));
    assert_eq!(direct.height(), Some(720));
    assert_eq!(direct.csd(0), Some(&[1u8, 2, 3][..]));
    assert_eq!(direct.csd(1), None);
    assert_eq!(direct.bitrate(), Some(500_000));
    assert_eq!(direct.frame_rate(), Some(60.0));
    assert_eq!(direct.color_format(), Some(21));
    assert_eq!(direct.profile(), Some(2));
    assert_eq!(direct.level(), Some(1));
    assert!(!direct.is_empty());
    assert!(direct.remove("csd-0"));
    assert_eq!(direct.csd(0), None);
}

// ---------------------------------------------------------------------------
// Full codec lifecycle
// ---------------------------------------------------------------------------

#[test]
fn codec_lifecycle_full() {
    let mut host = MediaCodecHost::new();
    let csd0 = [0u8, 0, 0, 1, 0x67];
    let csd1 = [0u8, 0, 0, 1, 0x68];
    let fmt = format_with(&mut host, "video/avc", 1920, 1080, 64);
    host.format_set_buffer(fmt, "csd-0", &csd0);
    host.format_set_buffer(fmt, "csd-1", &csd1);

    let bad_fmt = format_with(&mut host, "video/hevc", 640, 360, 64);

    let codec = host.create_codec("c2.android.avc.decoder").unwrap();
    assert_eq!(host.codec_state(codec).unwrap(), CodecState::Created);
    assert_eq!(host.codec_name(codec).unwrap(), "c2.android.avc.decoder");
    assert_eq!(host.codec_kind(codec).unwrap(), CodecKind::Decoder);
    assert_eq!(host.codec_mime(codec).unwrap(), "video/avc");

    // Created state rejects start / data operations.
    assert_eq!(host.start_codec(codec), AMEDIA_ERROR_INVALID_OPERATION);
    assert_eq!(host.dequeue_input_buffer(codec, 0), Err(AMEDIA_ERROR_INVALID_OPERATION));
    assert_eq!(host.dequeue_output_buffer(codec, 0), Err(AMEDIA_ERROR_INVALID_OPERATION));
    assert_eq!(host.flush_codec(codec), AMEDIA_ERROR_INVALID_OPERATION);

    // Configure validation.
    assert_eq!(
        host.configure_codec(codec, fmt, None, AMEDIACODEC_CONFIGURE_FLAG_ENCODE),
        AMEDIA_ERROR_INVALID_PARAMETER,
        "decoder must not be configured with the encode flag"
    );
    assert_eq!(
        host.configure_codec(codec, bad_fmt, None, 0),
        AMEDIA_ERROR_INVALID_PARAMETER,
        "mismatched mime must fail"
    );
    assert_eq!(
        host.configure_codec(codec, fmt, None, 0b10),
        AMEDIA_ERROR_INVALID_PARAMETER,
        "unknown configure flags must fail"
    );

    assert_eq!(host.configure_codec(codec, fmt, None, 0), AMEDIA_OK);
    assert_eq!(host.codec_state(codec).unwrap(), CodecState::Configured);
    assert_eq!(host.configure_codec(codec, fmt, None, 0), AMEDIA_ERROR_INVALID_OPERATION);
    assert_eq!(host.codec_input_format(codec).unwrap().mime(), Some("video/avc"));
    assert_eq!(host.codec_input_format(codec).unwrap().width(), Some(1920));
    let out_fmt = host.codec_output_format(codec).unwrap();
    assert_eq!(out_fmt.mime(), Some("video/avc"));
    assert_eq!(out_fmt.width(), Some(1920));
    assert_eq!(out_fmt.height(), Some(1080));
    assert_eq!(out_fmt.color_format(), Some(COLOR_FORMAT_YUV420_FLEXIBLE));
    assert_eq!(out_fmt.get_i32("crop-right"), Some(1919));
    assert_eq!(out_fmt.get_i32("crop-bottom"), Some(1079));
    assert_eq!(out_fmt.get_buffer("csd-0"), Some(&csd0[..]));
    assert_eq!(host.input_buffer_capacity(codec, 0).unwrap(), 64);

    // Start.
    assert_eq!(host.start_codec(codec), AMEDIA_OK);
    assert_eq!(host.codec_state(codec).unwrap(), CodecState::Started);
    assert_eq!(host.start_codec(codec), AMEDIA_ERROR_INVALID_OPERATION);

    // Decoder starts with csd -> format change, then a CODEC_CONFIG output.
    assert_eq!(
        host.dequeue_output_buffer(codec, 0).unwrap(),
        OutputDequeue::OutputFormatChanged
    );
    assert_eq!(
        OutputDequeue::OutputFormatChanged.to_i32(),
        AMEDIACODEC_INFO_OUTPUT_FORMAT_CHANGED
    );
    assert_eq!(
        host.dequeue_output_buffer(codec, 0).unwrap(),
        OutputDequeue::Buffer(0)
    );
    let info = host.output_buffer_info(codec, 0).unwrap();
    assert_eq!(info.flags, AMEDIACODEC_BUFFER_FLAG_CODEC_CONFIG);
    assert_eq!(info.size, 10);
    assert_eq!(info.presentation_time_us, 0);
    assert_eq!(info.offset, 0);
    let mut expected_csd = csd0.to_vec();
    expected_csd.extend_from_slice(&csd1);
    assert_eq!(host.output_buffer_data(codec, 0).unwrap(), expected_csd.as_slice());
    assert_eq!(host.release_output_buffer(codec, 0, true), AMEDIA_OK);
    assert_eq!(
        host.release_output_buffer(codec, 0, true),
        AMEDIA_ERROR_INVALID_OPERATION,
        "double release must fail"
    );
    assert_eq!(host.dequeue_output_buffer(codec, 0).unwrap(), OutputDequeue::TryAgainLater);
    assert_eq!(OutputDequeue::TryAgainLater.to_i32(), AMEDIACODEC_INFO_TRY_AGAIN_LATER);

    // Input -> output frame round trip.
    assert_eq!(host.dequeue_input_buffer(codec, 0).unwrap(), Some(0));
    let payload = [0xAAu8, 0xBB, 0xCC, 0xDD, 0xEE];
    assert_eq!(host.write_input_buffer(codec, 0, 0, &payload), AMEDIA_OK);
    assert_eq!(
        host.queue_input_buffer(codec, 0, 0, payload.len() as u32, 1234, AMEDIACODEC_BUFFER_FLAG_KEY_FRAME),
        AMEDIA_OK
    );
    assert_eq!(host.dequeue_output_buffer(codec, 0).unwrap(), OutputDequeue::Buffer(0));
    let info = host.output_buffer_info(codec, 0).unwrap();
    assert_eq!(
        info,
        BufferInfo {
            offset: 0,
            size: 5,
            presentation_time_us: 1234,
            flags: AMEDIACODEC_BUFFER_FLAG_KEY_FRAME,
        }
    );
    assert_eq!(host.output_buffer_data(codec, 0).unwrap(), payload.as_slice());
    assert_eq!(host.release_output_buffer(codec, 0, false), AMEDIA_OK);

    // Input buffer was recycled synchronously.
    assert_eq!(host.dequeue_input_buffer(codec, 0).unwrap(), Some(0));
    assert_eq!(
        host.queue_input_buffer(codec, 0, 0, 0, 1334, AMEDIACODEC_BUFFER_FLAG_END_OF_STREAM),
        AMEDIA_OK
    );
    assert_eq!(host.dequeue_output_buffer(codec, 0).unwrap(), OutputDequeue::Buffer(0));
    let info = host.output_buffer_info(codec, 0).unwrap();
    assert_eq!(info.flags, AMEDIACODEC_BUFFER_FLAG_END_OF_STREAM);
    assert_eq!(info.size, 0);
    assert_eq!(info.presentation_time_us, 1334);
    assert_eq!(host.output_buffer_data(codec, 0).unwrap(), &[] as &[u8]);
    assert_eq!(host.release_output_buffer(codec, 0, true), AMEDIA_OK);

    // Draining state after input EOS.
    assert_eq!(host.dequeue_input_buffer(codec, 0).unwrap(), None);
    assert_eq!(host.dequeue_output_buffer(codec, 0).unwrap(), OutputDequeue::TryAgainLater);
    assert_eq!(
        host.queue_input_buffer(codec, 0, 0, 0, 0, 0),
        AMEDIA_ERROR_INVALID_OPERATION
    );

    let stats = host.codec_stats(codec).unwrap();
    assert_eq!(stats.inputs_queued, 2);
    assert_eq!(stats.bytes_queued, 5);
    assert_eq!(stats.config_buffers, 0);
    assert_eq!(stats.outputs_produced, 3);
    assert_eq!(stats.bytes_produced, 10 + 5);
    assert_eq!(stats.outputs_released, 3);
    assert_eq!(stats.frames_rendered, 2);
    assert_eq!(stats.frames_dropped, 1);
    assert!(stats.eos_queued);

    // Flush clears EOS and buffers, keeps the Started state.
    assert_eq!(host.flush_codec(codec), AMEDIA_OK);
    assert_eq!(host.codec_state(codec).unwrap(), CodecState::Started);
    assert_eq!(host.dequeue_input_buffer(codec, 0).unwrap(), Some(0));
    assert_eq!(host.dequeue_output_buffer(codec, 0).unwrap(), OutputDequeue::TryAgainLater);
    assert_eq!(host.codec_stats(codec).unwrap().eos_queued, true, "flush keeps stats");

    // Stop -> reconfigure -> start again.
    assert_eq!(host.stop_codec(codec), AMEDIA_OK);
    assert_eq!(host.codec_state(codec).unwrap(), CodecState::Stopped);
    assert_eq!(host.dequeue_input_buffer(codec, 0), Err(AMEDIA_ERROR_INVALID_OPERATION));
    assert_eq!(host.flush_codec(codec), AMEDIA_ERROR_INVALID_OPERATION);
    assert_eq!(host.stop_codec(codec), AMEDIA_OK, "stop may be called in any state");
    assert_eq!(host.start_codec(codec), AMEDIA_ERROR_INVALID_OPERATION);
    assert_eq!(host.configure_codec(codec, fmt, None, 0), AMEDIA_OK);
    assert_eq!(host.start_codec(codec), AMEDIA_OK);

    assert_eq!(host.delete_codec(codec), AMEDIA_OK);
    assert_eq!(host.codec_state(codec), Err(AMEDIA_ERROR_INVALID_OBJECT));
    assert_eq!(host.delete_codec(codec), AMEDIA_ERROR_INVALID_OBJECT);
    assert_eq!(host.start_codec(codec), AMEDIA_ERROR_INVALID_OBJECT);
    assert_eq!(host.dequeue_input_buffer(codec, 0), Err(AMEDIA_ERROR_INVALID_OBJECT));

    assert_eq!(host.delete_format(fmt), AMEDIA_OK);
    assert_eq!(host.delete_format(bad_fmt), AMEDIA_OK);
    assert_eq!(host.handle_count(), 0);
}

#[test]
fn signal_format_and_buffers_changed() {
    let mut host = MediaCodecHost::new();
    let fmt = format_with(&mut host, "video/avc", 320, 240, 32);
    let codec = host.create_codec("c2.android.avc.decoder").unwrap();
    assert_eq!(host.configure_codec(codec, fmt, None, 0), AMEDIA_OK);
    assert_eq!(host.start_codec(codec), AMEDIA_OK);
    // No csd -> no automatic format change.
    assert_eq!(host.dequeue_output_buffer(codec, 0).unwrap(), OutputDequeue::TryAgainLater);

    assert_eq!(host.signal_format_changed(codec), AMEDIA_OK);
    assert_eq!(
        host.dequeue_output_buffer(codec, 0).unwrap(),
        OutputDequeue::OutputFormatChanged
    );
    assert_eq!(host.dequeue_output_buffer(codec, 0).unwrap(), OutputDequeue::TryAgainLater);

    assert_eq!(host.signal_buffers_changed(codec), AMEDIA_OK);
    assert_eq!(
        host.dequeue_output_buffer(codec, 0).unwrap(),
        OutputDequeue::OutputBuffersChanged
    );
    assert_eq!(
        OutputDequeue::OutputBuffersChanged.to_i32(),
        AMEDIACODEC_INFO_OUTPUT_BUFFERS_CHANGED
    );
    assert_eq!(host.signal_format_changed(fmt), AMEDIA_ERROR_INVALID_OBJECT);
}

// ---------------------------------------------------------------------------
// Input buffer accounting and validation
// ---------------------------------------------------------------------------

#[test]
fn input_buffer_accounting() {
    let mut host = MediaCodecHost::new();
    let fmt = format_with(&mut host, "video/avc", 176, 144, 16);
    let codec = host.create_codec("c2.android.avc.decoder").unwrap();
    assert_eq!(host.configure_codec(codec, fmt, None, 0), AMEDIA_OK);
    assert_eq!(host.start_codec(codec), AMEDIA_OK);

    // Pool of 4 input buffers, all free.
    let pool = host.codec_buffer_stats(codec).unwrap();
    assert_eq!(pool.input_total, 4);
    assert_eq!(pool.input_free, 4);
    assert_eq!(pool.output_total, 4);
    assert_eq!(pool.output_free, 4);

    for expected in 0..4 {
        assert_eq!(host.dequeue_input_buffer(codec, 0).unwrap(), Some(expected));
    }
    assert_eq!(
        host.dequeue_input_buffer(codec, 0).unwrap(),
        None,
        "exhausted input pool yields TRY_AGAIN_LATER"
    );
    let pool = host.codec_buffer_stats(codec).unwrap();
    assert_eq!(pool.input_free, 0);
    assert_eq!(pool.input_dequeued, 4);

    // Capacity comes from max-input-size.
    assert_eq!(host.input_buffer_capacity(codec, 0).unwrap(), 16);
    assert_eq!(host.input_buffer_data(codec, 0).unwrap().len(), 16);
    assert_eq!(host.input_buffer_capacity(codec, 4), Err(AMEDIA_ERROR_INVALID_PARAMETER));
    assert_eq!(host.input_buffer_capacity(codec, -1), Err(AMEDIA_ERROR_INVALID_PARAMETER));

    // Write validation.
    assert_eq!(host.write_input_buffer(codec, 0, 12, &[0u8; 5]), AMEDIA_ERROR_INVALID_PARAMETER);
    assert_eq!(host.write_input_buffer(codec, 4, 0, &[0u8; 1]), AMEDIA_ERROR_INVALID_PARAMETER);
    assert_eq!(host.write_input_buffer(codec, -1, 0, &[0u8; 1]), AMEDIA_ERROR_INVALID_PARAMETER);
    assert_eq!(host.write_input_buffer(codec, 0, 0, &[1, 2, 3, 4]), AMEDIA_OK);
    assert_eq!(&host.input_buffer_data(codec, 0).unwrap()[..4], &[1, 2, 3, 4]);

    // Queue validation: flags, bounds, negative indices.
    assert_eq!(
        host.queue_input_buffer(codec, 0, 0, 4, 0, 0x100),
        AMEDIA_ERROR_INVALID_PARAMETER,
        "unknown buffer flags must fail"
    );
    assert_eq!(
        host.queue_input_buffer(codec, 0, 0, 17, 0, 0),
        AMEDIA_ERROR_INVALID_PARAMETER,
        "size beyond capacity must fail"
    );
    assert_eq!(
        host.queue_input_buffer(codec, 0, 4, 13, 0, 0),
        AMEDIA_ERROR_INVALID_PARAMETER,
        "offset + size beyond capacity must fail"
    );
    assert_eq!(
        host.queue_input_buffer(codec, -1, 0, 0, 0, 0),
        AMEDIA_ERROR_INVALID_PARAMETER
    );
    assert_eq!(
        host.queue_input_buffer(codec, 99, 0, 0, 0, 0),
        AMEDIA_ERROR_INVALID_PARAMETER
    );

    assert_eq!(host.queue_input_buffer(codec, 0, 0, 4, 100, 0), AMEDIA_OK);
    let pool = host.codec_buffer_stats(codec).unwrap();
    assert_eq!(pool.input_free, 1);
    assert_eq!(pool.input_dequeued, 3);

    // Double-queue of a buffer no longer owned by the app.
    assert_eq!(
        host.queue_input_buffer(codec, 0, 0, 4, 100, 0),
        AMEDIA_ERROR_INVALID_OPERATION
    );
    // Write to a buffer the app does not own.
    assert_eq!(host.write_input_buffer(codec, 0, 0, &[9]), AMEDIA_ERROR_INVALID_OPERATION);

    // The consumed buffer is immediately reusable.
    assert_eq!(host.dequeue_input_buffer(codec, 0).unwrap(), Some(0));
    assert_eq!(host.queue_input_buffer(codec, 0, 0, 16, 200, 0), AMEDIA_OK);

    let stats = host.codec_stats(codec).unwrap();
    assert_eq!(stats.inputs_queued, 2);
    assert_eq!(stats.bytes_queued, 20);

    // Releasing never-dequeued output buffers is rejected.
    assert_eq!(host.release_output_buffer(codec, 0, true), AMEDIA_ERROR_INVALID_OPERATION);
    assert_eq!(host.release_output_buffer(codec, 9, true), AMEDIA_ERROR_INVALID_PARAMETER);
    assert_eq!(host.release_output_buffer(codec, -1, true), AMEDIA_ERROR_INVALID_PARAMETER);
    // Output info/data require a valid index even before dequeue.
    assert_eq!(host.output_buffer_info(codec, 9), Err(AMEDIA_ERROR_INVALID_PARAMETER));
    assert_eq!(host.output_buffer_data(codec, -1), Err(AMEDIA_ERROR_INVALID_PARAMETER));
}

// ---------------------------------------------------------------------------
// Output backpressure and pending queue
// ---------------------------------------------------------------------------

#[test]
fn output_backpressure_and_pending_queue() {
    let mut host = MediaCodecHost::new();
    let fmt = format_with(&mut host, "video/avc", 64, 64, 8);
    let codec = host.create_codec("c2.android.avc.decoder").unwrap();
    assert_eq!(host.configure_codec(codec, fmt, None, 0), AMEDIA_OK);
    assert_eq!(host.start_codec(codec), AMEDIA_OK);

    // Produce 5 frames without dequeuing outputs: 4 fit the pool, 1 pends.
    for i in 0..5u32 {
        assert_eq!(host.dequeue_input_buffer(codec, 0).unwrap(), Some(0));
        assert_eq!(host.write_input_buffer(codec, 0, 0, &[i as u8]), AMEDIA_OK);
        assert_eq!(host.queue_input_buffer(codec, 0, 0, 1, i as i64 * 10, 0), AMEDIA_OK);
    }
    let pool = host.codec_buffer_stats(codec).unwrap();
    assert_eq!(pool.output_ready, 4);
    assert_eq!(pool.output_dequeued, 0);
    assert_eq!(pool.pending_outputs, 1);
    assert_eq!(pool.output_free, 0);
    assert_eq!(host.codec_stats(codec).unwrap().outputs_produced, 4);

    // Drain the four materialized outputs in FIFO order.
    for i in 0..4usize {
        let dequeued = host.dequeue_output_buffer(codec, 0).unwrap();
        assert_eq!(dequeued, OutputDequeue::Buffer(i));
        let info = host.output_buffer_info(codec, i as i32).unwrap();
        assert_eq!(info.presentation_time_us, i as i64 * 10);
        assert_eq!(info.size, 1);
        assert_eq!(host.output_buffer_data(codec, i as i32).unwrap(), &[i as u8]);
        assert_eq!(host.release_output_buffer(codec, i as i32, false), AMEDIA_OK);
    }
    // The pending frame was materialized into the slot freed by the first
    // release (slot 0), and its FIFO position puts it after the other three.
    assert_eq!(host.dequeue_output_buffer(codec, 0).unwrap(), OutputDequeue::Buffer(0));
    let info = host.output_buffer_info(codec, 0).unwrap();
    assert_eq!(info.presentation_time_us, 40);
    assert_eq!(host.output_buffer_data(codec, 0).unwrap(), &[4u8]);
    assert_eq!(host.release_output_buffer(codec, 0, false), AMEDIA_OK);

    assert_eq!(host.dequeue_output_buffer(codec, 0).unwrap(), OutputDequeue::TryAgainLater);
    let stats = host.codec_stats(codec).unwrap();
    assert_eq!(stats.outputs_produced, 5);
    assert_eq!(stats.bytes_produced, 5);
    assert_eq!(stats.outputs_dequeued, 5);
    assert_eq!(stats.outputs_released, 5);
    assert_eq!(stats.frames_dropped, 5);
    assert_eq!(stats.frames_rendered, 0);
}

// ---------------------------------------------------------------------------
// CODEC_CONFIG input and EOS with payload
// ---------------------------------------------------------------------------

#[test]
fn config_input_and_eos_with_payload() {
    let mut host = MediaCodecHost::new();
    let fmt = format_with(&mut host, "video/avc", 64, 64, 16);
    let codec = host.create_codec("c2.android.avc.decoder").unwrap();
    assert_eq!(host.configure_codec(codec, fmt, None, 0), AMEDIA_OK);
    assert_eq!(host.start_codec(codec), AMEDIA_OK);

    // A CODEC_CONFIG input produces no output buffer, only a format change.
    assert_eq!(host.dequeue_input_buffer(codec, 0).unwrap(), Some(0));
    assert_eq!(host.write_input_buffer(codec, 0, 0, &[0, 0, 0, 1, 0x67]), AMEDIA_OK);
    assert_eq!(
        host.queue_input_buffer(codec, 0, 0, 5, 0, AMEDIACODEC_BUFFER_FLAG_CODEC_CONFIG),
        AMEDIA_OK
    );
    assert_eq!(
        host.dequeue_output_buffer(codec, 0).unwrap(),
        OutputDequeue::OutputFormatChanged
    );
    assert_eq!(host.dequeue_output_buffer(codec, 0).unwrap(), OutputDequeue::TryAgainLater);
    let stats = host.codec_stats(codec).unwrap();
    assert_eq!(stats.config_buffers, 1);
    assert_eq!(stats.outputs_produced, 0);
    assert_eq!(host.dequeue_input_buffer(codec, 0).unwrap(), Some(0));

    // EOS carrying a final payload keeps the payload and reports EOS.
    assert_eq!(host.write_input_buffer(codec, 0, 0, &[7, 8, 9]), AMEDIA_OK);
    assert_eq!(
        host.queue_input_buffer(
            codec,
            0,
            0,
            3,
            5000,
            AMEDIACODEC_BUFFER_FLAG_END_OF_STREAM | AMEDIACODEC_BUFFER_FLAG_KEY_FRAME
        ),
        AMEDIA_OK
    );
    assert_eq!(host.dequeue_output_buffer(codec, 0).unwrap(), OutputDequeue::Buffer(0));
    let info = host.output_buffer_info(codec, 0).unwrap();
    assert_eq!(info.size, 3);
    assert_eq!(info.presentation_time_us, 5000);
    assert_eq!(
        info.flags,
        AMEDIACODEC_BUFFER_FLAG_END_OF_STREAM | AMEDIACODEC_BUFFER_FLAG_KEY_FRAME
    );
    assert_eq!(host.output_buffer_data(codec, 0).unwrap(), &[7u8, 8, 9]);
    assert_eq!(host.release_output_buffer(codec, 0, true), AMEDIA_OK);
    assert_eq!(host.dequeue_input_buffer(codec, 0).unwrap(), None);
}

// ---------------------------------------------------------------------------
// Encoder flow
// ---------------------------------------------------------------------------

#[test]
fn encoder_flow() {
    let mut host = MediaCodecHost::new();
    let fmt = format_with(&mut host, "video/hevc", 640, 360, 32);
    let csd0 = [0u8, 0, 0, 1, 0x40];
    let csd1 = [0u8, 0, 0, 1, 0x42];
    host.format_set_buffer(fmt, "csd-0", &csd0);
    host.format_set_buffer(fmt, "csd-1", &csd1);
    host.format_set_i32(fmt, "bitrate", 2_000_000);
    host.format_set_f32(fmt, "frame-rate", 30.0);
    host.format_set_i32(fmt, "profile", 1);
    host.format_set_i32(fmt, "level", 2);

    let codec = host.create_codec("c2.android.hevc.encoder").unwrap();
    assert_eq!(host.codec_kind(codec).unwrap(), CodecKind::Encoder);
    assert_eq!(host.codec_mime(codec).unwrap(), "video/hevc");

    // Encoders require the encode flag.
    assert_eq!(host.configure_codec(codec, fmt, None, 0), AMEDIA_ERROR_INVALID_PARAMETER);
    assert_eq!(
        host.configure_codec(codec, fmt, None, AMEDIACODEC_CONFIGURE_FLAG_ENCODE),
        AMEDIA_OK
    );
    assert_eq!(host.codec_configure_flags(codec).unwrap(), AMEDIACODEC_CONFIGURE_FLAG_ENCODE);
    let out_fmt = host.codec_output_format(codec).unwrap();
    assert_eq!(out_fmt.mime(), Some("video/hevc"));
    assert_eq!(out_fmt.bitrate(), Some(2_000_000));
    assert_eq!(out_fmt.frame_rate(), Some(30.0));
    assert_eq!(out_fmt.profile(), Some(1));
    assert_eq!(out_fmt.level(), Some(2));
    assert_eq!(out_fmt.csd(0), Some(&csd0[..]));
    assert_eq!(out_fmt.csd(1), Some(&csd1[..]));

    assert_eq!(host.start_codec(codec), AMEDIA_OK);
    assert_eq!(
        host.dequeue_output_buffer(codec, 0).unwrap(),
        OutputDequeue::OutputFormatChanged
    );
    assert_eq!(host.dequeue_output_buffer(codec, 0).unwrap(), OutputDequeue::Buffer(0));
    let info = host.output_buffer_info(codec, 0).unwrap();
    assert_eq!(info.flags, AMEDIACODEC_BUFFER_FLAG_CODEC_CONFIG);
    assert_eq!(info.size, 10);
    let mut expected_csd = csd0.to_vec();
    expected_csd.extend_from_slice(&csd1);
    assert_eq!(host.output_buffer_data(codec, 0).unwrap(), expected_csd.as_slice());
    assert_eq!(host.release_output_buffer(codec, 0, false), AMEDIA_OK);

    // First encoded frame is synthesized as a key frame.
    assert_eq!(host.dequeue_input_buffer(codec, 0).unwrap(), Some(0));
    assert_eq!(host.write_input_buffer(codec, 0, 0, &[1, 2, 3, 4, 5]), AMEDIA_OK);
    assert_eq!(host.queue_input_buffer(codec, 0, 0, 5, 100, 0), AMEDIA_OK);
    assert_eq!(host.dequeue_output_buffer(codec, 0).unwrap(), OutputDequeue::Buffer(0));
    let info = host.output_buffer_info(codec, 0).unwrap();
    assert_eq!(info.flags, AMEDIACODEC_BUFFER_FLAG_KEY_FRAME);
    assert_eq!(info.presentation_time_us, 100);
    assert_eq!(host.output_buffer_data(codec, 0).unwrap(), &[1u8, 2, 3, 4, 5]);
    assert_eq!(host.release_output_buffer(codec, 0, false), AMEDIA_OK);

    // Second frame is not a key frame.
    assert_eq!(host.dequeue_input_buffer(codec, 0).unwrap(), Some(0));
    assert_eq!(host.write_input_buffer(codec, 0, 0, &[6, 7, 8, 9, 10, 11]), AMEDIA_OK);
    assert_eq!(host.queue_input_buffer(codec, 0, 0, 6, 200, 0), AMEDIA_OK);
    assert_eq!(host.dequeue_output_buffer(codec, 0).unwrap(), OutputDequeue::Buffer(0));
    let info = host.output_buffer_info(codec, 0).unwrap();
    assert_eq!(info.flags, 0);
    assert_eq!(info.presentation_time_us, 200);
    assert_eq!(host.output_buffer_data(codec, 0).unwrap(), &[6u8, 7, 8, 9, 10, 11]);
    assert_eq!(host.release_output_buffer(codec, 0, false), AMEDIA_OK);

    let stats = host.codec_stats(codec).unwrap();
    assert_eq!(stats.outputs_produced, 3);
    assert_eq!(stats.bytes_produced, 10 + 5 + 6);
    assert_eq!(stats.inputs_queued, 2);
}

// ---------------------------------------------------------------------------
// Codec naming matrix
// ---------------------------------------------------------------------------

#[test]
fn codec_name_matrix() {
    assert_eq!(SUPPORTED_CODECS.len(), 8);
    let mut host = MediaCodecHost::new();

    for name in SUPPORTED_CODECS {
        let (kind, mime) = parse_codec_name(name).unwrap_or_else(|| panic!("parse {name}"));
        assert_eq!(codec_name_for_mime(mime, kind), Some(name));
        let handle = host.create_codec(name).unwrap();
        assert_eq!(host.codec_name(handle).unwrap(), name);
        assert_eq!(host.codec_kind(handle).unwrap(), kind);
        assert_eq!(host.codec_mime(handle).unwrap(), mime);
        assert_eq!(host.delete_codec(handle), AMEDIA_OK);
    }

    assert_eq!(
        codec_name_for_mime("video/avc", CodecKind::Decoder),
        Some("c2.android.avc.decoder")
    );
    assert_eq!(
        codec_name_for_mime("video/hevc", CodecKind::Decoder),
        Some("c2.android.hevc.decoder")
    );
    assert_eq!(
        codec_name_for_mime("video/av01", CodecKind::Encoder),
        Some("c2.android.av1.encoder")
    );
    assert_eq!(
        codec_name_for_mime("video/x-vnd.on2.vp9", CodecKind::Encoder),
        Some("c2.android.vp9.encoder")
    );
    assert_eq!(codec_name_for_mime("video/mp4v-es", CodecKind::Decoder), None);
    assert_eq!(codec_name_for_mime("video/avc", CodecKind::Decoder).map(parse_codec_name), Some(Some((CodecKind::Decoder, "video/avc"))));

    let vp9_dec = host.create_decoder_by_type("video/x-vnd.on2.vp9").unwrap();
    assert_eq!(host.codec_name(vp9_dec).unwrap(), "c2.android.vp9.decoder");
    let av1_enc = host.create_encoder_by_type("video/av01").unwrap();
    assert_eq!(host.codec_name(av1_enc).unwrap(), "c2.android.av1.encoder");
    assert_eq!(
        host.create_decoder_by_type("audio/mp4a-latm"),
        Err(AMEDIA_ERROR_INVALID_PARAMETER)
    );
    assert_eq!(
        host.create_encoder_by_type("video/mpeg2"),
        Err(AMEDIA_ERROR_INVALID_PARAMETER)
    );
    assert_eq!(
        host.create_codec("c2.android.mpeg4.decoder"),
        Err(AMEDIA_ERROR_INVALID_PARAMETER)
    );
    assert_eq!(host.create_codec("OMX.google.h264.decoder"), Err(AMEDIA_ERROR_INVALID_PARAMETER));
    assert_eq!(parse_codec_name("c2.android.avc"), None);
    assert_eq!(parse_codec_name("c2.android.avc.decoder.extra"), None);

    // Mime mismatch and missing mime on configure.
    let fmt = format_with(&mut host, "video/hevc", 320, 240, 32);
    let avc = host.create_decoder_by_type("video/avc").unwrap();
    assert_eq!(host.configure_codec(avc, fmt, None, 0), AMEDIA_ERROR_INVALID_PARAMETER);
    let empty = host.create_format();
    assert_eq!(host.configure_codec(avc, empty, None, 0), AMEDIA_ERROR_INVALID_PARAMETER);
    assert_eq!(host.codec_state(avc).unwrap(), CodecState::Created);
}

// ---------------------------------------------------------------------------
// Async callback emulation
// ---------------------------------------------------------------------------

#[test]
fn async_callback_events() {
    let mut host = MediaCodecHost::new();
    let fmt = format_with(&mut host, "video/avc", 640, 360, 64);
    let csd = [0u8, 0, 0, 1, 0x67];
    host.format_set_buffer(fmt, "csd-0", &csd);
    let codec = host.create_codec("c2.android.avc.decoder").unwrap();
    assert_eq!(host.configure_codec(codec, fmt, None, 0), AMEDIA_OK);

    assert_eq!(host.set_async_notify_callback(codec, 0x1000, 0xBEEF), AMEDIA_OK);
    assert_eq!(
        host.codec_async_callback(codec).unwrap(),
        Some(AsyncCallback {
            callback_va: 0x1000,
            userdata: 0xBEEF,
        })
    );
    assert_eq!(host.start_codec(codec), AMEDIA_OK);

    let events = host.drain_codec_events(codec).unwrap();
    assert_eq!(events.len(), 6);
    assert_eq!(events[0], CodecEvent::OutputFormatChanged);
    assert_eq!(
        events[1],
        CodecEvent::OutputBufferAvailable(
            0,
            BufferInfo {
                offset: 0,
                size: 5,
                presentation_time_us: 0,
                flags: AMEDIACODEC_BUFFER_FLAG_CODEC_CONFIG,
            }
        )
    );
    for i in 0..4 {
        assert_eq!(events[2 + i], CodecEvent::InputBufferAvailable(i));
    }
    assert!(host.drain_codec_events(codec).unwrap().is_empty());

    let pool = host.codec_buffer_stats(codec).unwrap();
    assert_eq!(pool.input_dequeued, 4);
    assert_eq!(pool.output_dequeued, 1);

    // In async mode the synchronous dequeue calls report TRY_AGAIN_LATER.
    assert_eq!(host.dequeue_input_buffer(codec, 0).unwrap(), None);
    assert_eq!(host.dequeue_output_buffer(codec, 0).unwrap(), OutputDequeue::TryAgainLater);

    // Buffer 0 was announced; write and queue it.
    assert_eq!(host.write_input_buffer(codec, 0, 0, &[9, 8, 7]), AMEDIA_OK);
    assert_eq!(
        host.queue_input_buffer(codec, 0, 0, 3, 500, AMEDIACODEC_BUFFER_FLAG_KEY_FRAME),
        AMEDIA_OK
    );
    let events = host.drain_codec_events(codec).unwrap();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0], CodecEvent::InputBufferAvailable(0));
    let expected_info = BufferInfo {
        offset: 0,
        size: 3,
        presentation_time_us: 500,
        flags: AMEDIACODEC_BUFFER_FLAG_KEY_FRAME,
    };
    assert_eq!(
        events[1],
        CodecEvent::OutputBufferAvailable(1, expected_info),
        "config output still occupies slot 0"
    );
    assert_eq!(host.output_buffer_info(codec, 1).unwrap(), expected_info);
    assert_eq!(host.output_buffer_data(codec, 1).unwrap(), &[9u8, 8, 7]);

    // Releasing the config buffer drops it; rendered frame emits FrameRendered.
    assert_eq!(host.release_output_buffer(codec, 0, false), AMEDIA_OK);
    assert_eq!(host.release_output_buffer(codec, 1, true), AMEDIA_OK);
    let events = host.drain_codec_events(codec).unwrap();
    assert_eq!(events, vec![CodecEvent::FrameRendered(1, 500)]);

    // Queuing EOS emits an output event but no further input event.
    assert_eq!(
        host.queue_input_buffer(codec, 1, 0, 0, 600, AMEDIACODEC_BUFFER_FLAG_END_OF_STREAM),
        AMEDIA_OK
    );
    let events = host.drain_codec_events(codec).unwrap();
    assert_eq!(
        events,
        vec![CodecEvent::OutputBufferAvailable(
            0,
            BufferInfo {
                offset: 0,
                size: 0,
                presentation_time_us: 600,
                flags: AMEDIACODEC_BUFFER_FLAG_END_OF_STREAM,
            }
        )]
    );
    let info = host.output_buffer_info(codec, 0).unwrap();
    assert_eq!(info.flags, AMEDIACODEC_BUFFER_FLAG_END_OF_STREAM);
    assert_eq!(info.presentation_time_us, 600);
    assert_eq!(host.output_buffer_data(codec, 0).unwrap().len(), 0);
    assert_eq!(host.release_output_buffer(codec, 0, true), AMEDIA_OK);
    assert_eq!(host.drain_codec_events(codec).unwrap(), vec![CodecEvent::FrameRendered(0, 600)]);

    // Clearing the callback stops event emission.
    assert_eq!(host.set_async_notify_callback(codec, 0, 0), AMEDIA_OK);
    assert_eq!(host.codec_async_callback(codec).unwrap(), None);
    assert_eq!(host.flush_codec(codec), AMEDIA_OK);
    assert!(host.drain_codec_events(codec).unwrap().is_empty());
    assert_eq!(host.stop_codec(codec), AMEDIA_OK);
    assert_eq!(host.set_async_notify_callback(codec, 0x2000, 1), AMEDIA_OK);
    assert_eq!(host.codec_async_callback(codec).unwrap().unwrap().callback_va, 0x2000);
}

// ---------------------------------------------------------------------------
// AMediaExtractor minimal state
// ---------------------------------------------------------------------------

#[test]
fn extractor_minimal() {
    let mut host = MediaCodecHost::new();
    let ex = host.create_extractor();
    assert_eq!(host.extractor_track_count(ex).unwrap(), 0);
    assert_eq!(host.extractor_source(ex).unwrap(), None);

    let fmt = format_with(&mut host, "video/avc", 1280, 720, 64);
    assert_eq!(host.extractor_add_track(ex, fmt), Err(AMEDIA_ERROR_INVALID_OPERATION));
    assert_eq!(
        host.extractor_push_sample(
            ex,
            0,
            ExtractorSample {
                data: vec![1],
                pts_us: 0,
                flags: 0,
            }
        ),
        AMEDIA_ERROR_INVALID_OPERATION
    );

    assert_eq!(host.extractor_set_data_source_buffer(ex, 4096), AMEDIA_OK);
    assert_eq!(
        host.extractor_source(ex).unwrap(),
        Some(DataSource::Buffer { len: 4096 })
    );
    assert_eq!(host.extractor_add_track(ex, fmt), Ok(0));
    assert_eq!(host.extractor_track_count(ex).unwrap(), 1);
    let track_fmt = host.extractor_get_track_format(ex, 0).unwrap();
    assert_eq!(track_fmt.mime(), Some("video/avc"));
    assert_eq!(track_fmt.width(), Some(1280));
    assert_eq!(host.extractor_get_track_format(ex, 1), Err(AMEDIA_ERROR_INVALID_PARAMETER));

    let s0 = ExtractorSample {
        data: vec![1, 2, 3],
        pts_us: 0,
        flags: AMEDIACODEC_BUFFER_FLAG_KEY_FRAME,
    };
    let s1 = ExtractorSample {
        data: vec![4, 5],
        pts_us: 100_000,
        flags: 0,
    };
    assert_eq!(host.extractor_push_sample(ex, 0, s0.clone()), AMEDIA_OK);
    assert_eq!(host.extractor_push_sample(ex, 0, s1.clone()), AMEDIA_OK);
    assert_eq!(host.extractor_push_sample(ex, 7, s1.clone()), AMEDIA_ERROR_INVALID_PARAMETER);

    // Nothing readable before a track is selected.
    assert_eq!(host.extractor_read_sample_data(ex).unwrap(), None);
    assert_eq!(host.extractor_sample_time(ex).unwrap(), -1);
    assert_eq!(host.extractor_sample_size(ex).unwrap(), 0);
    assert_eq!(host.extractor_sample_track_index(ex).unwrap(), -1);

    assert_eq!(host.extractor_select_track(ex, 0, 0), AMEDIA_OK);
    assert_eq!(host.extractor_read_sample_data(ex).unwrap(), Some(&s0));
    assert_eq!(host.extractor_sample_time(ex).unwrap(), 0);
    assert_eq!(host.extractor_sample_size(ex).unwrap(), 3);
    assert_eq!(host.extractor_sample_flags(ex).unwrap(), 1);
    assert_eq!(host.extractor_sample_track_index(ex).unwrap(), 0);

    assert_eq!(host.extractor_advance(ex).unwrap(), true);
    assert_eq!(host.extractor_read_sample_data(ex).unwrap(), Some(&s1));
    assert_eq!(host.extractor_sample_time(ex).unwrap(), 100_000);
    assert_eq!(host.extractor_sample_size(ex).unwrap(), 2);
    assert_eq!(host.extractor_advance(ex).unwrap(), false);
    assert_eq!(host.extractor_read_sample_data(ex).unwrap(), None);
    assert_eq!(host.extractor_sample_track_index(ex).unwrap(), -1);

    // Seek to the first sample at/after a timestamp.
    assert_eq!(host.extractor_seek_to(ex, 50_000), AMEDIA_OK);
    assert_eq!(host.extractor_read_sample_data(ex).unwrap(), Some(&s1));
    assert_eq!(host.extractor_seek_to(ex, 0), AMEDIA_OK);
    assert_eq!(host.extractor_read_sample_data(ex).unwrap(), Some(&s0));
    assert_eq!(host.extractor_seek_to(ex, 200_000), AMEDIA_OK);
    assert_eq!(host.extractor_read_sample_data(ex).unwrap(), None);
    assert_eq!(host.extractor_seek_to(ex, -1), AMEDIA_ERROR_INVALID_PARAMETER);

    assert_eq!(host.extractor_select_track(ex, 0, 100_000), AMEDIA_OK);
    assert_eq!(host.extractor_read_sample_data(ex).unwrap(), Some(&s1));
    assert_eq!(host.extractor_select_track(ex, 5, 0), AMEDIA_ERROR_INVALID_PARAMETER);
    assert_eq!(host.extractor_select_track(ex, 0, -5), AMEDIA_ERROR_INVALID_PARAMETER);

    assert_eq!(host.extractor_unselect_track(ex, 0), AMEDIA_OK);
    assert_eq!(host.extractor_read_sample_data(ex).unwrap(), None);
    assert_eq!(host.extractor_seek_to(ex, 0), AMEDIA_ERROR_INVALID_OPERATION);
    assert_eq!(host.extractor_unselect_track(ex, 5), AMEDIA_ERROR_INVALID_PARAMETER);

    // Path data source.
    assert_eq!(host.extractor_set_data_source_path(ex, ""), AMEDIA_ERROR_INVALID_PARAMETER);
    assert_eq!(host.extractor_set_data_source_path(ex, "/sdcard/movie.mp4"), AMEDIA_OK);
    assert_eq!(
        host.extractor_source(ex).unwrap(),
        Some(DataSource::Path("/sdcard/movie.mp4".to_string()))
    );

    assert_eq!(host.delete_extractor(ex), AMEDIA_OK);
    assert_eq!(host.extractor_track_count(ex), Err(AMEDIA_ERROR_INVALID_OBJECT));
    assert_eq!(host.delete_extractor(ex), AMEDIA_ERROR_INVALID_OBJECT);
}

// ---------------------------------------------------------------------------
// AMediaMuxer minimal state
// ---------------------------------------------------------------------------

#[test]
fn muxer_minimal() {
    let mut host = MediaCodecHost::new();
    let muxer = host.create_muxer("out.mp4", "mp4").unwrap();
    assert_eq!(host.create_muxer("", "mp4"), Err(AMEDIA_ERROR_INVALID_PARAMETER));
    assert_eq!(host.create_muxer("out.avi", "avi"), Err(AMEDIA_ERROR_INVALID_PARAMETER));
    assert_eq!(host.muxer_info(muxer).unwrap().path(), "out.mp4");
    assert_eq!(host.muxer_info(muxer).unwrap().container(), "mp4");

    let stats = host.muxer_stats(muxer).unwrap();
    assert_eq!(stats.state, MuxerState::Created);
    assert_eq!(stats.track_count, 0);
    assert_eq!(stats.samples_written, 0);

    // Cannot start without tracks.
    assert_eq!(host.muxer_start(muxer), AMEDIA_ERROR_INVALID_OPERATION);

    let video_fmt = format_with(&mut host, "video/avc", 1920, 1080, 64);
    let audio_fmt = format_with(&mut host, "audio/mp4a-latm", 0, 0, 64);
    let no_mime = host.create_format();
    assert_eq!(host.muxer_add_track(muxer, no_mime), Err(AMEDIA_ERROR_INVALID_PARAMETER));
    assert_eq!(host.muxer_add_track(muxer, video_fmt), Ok(0));
    assert_eq!(host.muxer_add_track(muxer, audio_fmt), Ok(1));

    assert_eq!(host.muxer_set_orientation_hint(muxer, 90), AMEDIA_OK);
    assert_eq!(host.muxer_set_orientation_hint(muxer, 45), AMEDIA_ERROR_INVALID_PARAMETER);
    assert_eq!(host.muxer_set_location(muxer, 37.0, -122.0), AMEDIA_OK);
    assert_eq!(host.muxer_set_location(muxer, 91.0, 0.0), AMEDIA_ERROR_INVALID_PARAMETER);
    assert_eq!(host.muxer_set_location(muxer, 0.0, 181.0), AMEDIA_ERROR_INVALID_PARAMETER);

    assert_eq!(host.muxer_start(muxer), AMEDIA_OK);
    assert_eq!(host.muxer_start(muxer), AMEDIA_ERROR_INVALID_OPERATION);
    assert_eq!(host.muxer_add_track(muxer, video_fmt), Err(AMEDIA_ERROR_INVALID_OPERATION));

    assert_eq!(host.muxer_write_sample_data(muxer, 0, &[1, 2, 3, 4], 0, 1), AMEDIA_OK);
    assert_eq!(host.muxer_write_sample_data(muxer, 0, &[5, 6], 10_000, 0), AMEDIA_OK);
    assert_eq!(host.muxer_write_sample_data(muxer, 1, &[7, 8, 9, 10, 11], 0, 0), AMEDIA_OK);
    assert_eq!(host.muxer_write_sample_data(muxer, -1, &[1], 0, 0), AMEDIA_ERROR_INVALID_PARAMETER);
    assert_eq!(host.muxer_write_sample_data(muxer, 2, &[1], 0, 0), AMEDIA_ERROR_INVALID_PARAMETER);

    let stats = host.muxer_stats(muxer).unwrap();
    assert_eq!(stats.state, MuxerState::Started);
    assert_eq!(stats.track_count, 2);
    assert_eq!(stats.samples_written, 3);
    assert_eq!(stats.bytes_written, 11);
    assert_eq!(stats.track_samples, vec![2, 1]);
    assert_eq!(stats.track_bytes, vec![6, 5]);

    assert_eq!(host.muxer_stop(muxer), AMEDIA_OK);
    assert_eq!(host.muxer_stop(muxer), AMEDIA_ERROR_INVALID_OPERATION);
    assert_eq!(host.muxer_write_sample_data(muxer, 0, &[1], 0, 0), AMEDIA_ERROR_INVALID_OPERATION);
    assert_eq!(host.muxer_start(muxer), AMEDIA_ERROR_INVALID_OPERATION);
    assert_eq!(host.muxer_stats(muxer).unwrap().state, MuxerState::Stopped);
    assert_eq!(host.muxer_info(muxer).unwrap().orientation_hint(), 90);
    assert_eq!(host.muxer_info(muxer).unwrap().location(), Some((37.0, -122.0)));

    assert_eq!(host.delete_muxer(muxer), AMEDIA_OK);
    assert_eq!(host.muxer_stats(muxer), Err(AMEDIA_ERROR_INVALID_OBJECT));
    assert_eq!(host.delete_muxer(muxer), AMEDIA_ERROR_INVALID_OBJECT);
}

// ---------------------------------------------------------------------------
// AMediaCrypto minimal state
// ---------------------------------------------------------------------------

#[test]
fn crypto_minimal() {
    let mut host = MediaCodecHost::new();
    let clear = host.create_crypto(CLEAR_KEY_UUID, &[1, 2, 3]).unwrap();
    assert_eq!(host.crypto_is_encrypted(clear).unwrap(), false);
    assert_eq!(host.crypto_requires_secure_video_decoder(clear).unwrap(), false);
    assert_eq!(host.crypto_uuid(clear).unwrap(), CLEAR_KEY_UUID);
    assert_eq!(host.crypto_init_data_len(clear).unwrap(), 3);
    assert_eq!(host.crypto_session_id(clear).unwrap(), None);

    let widevine = host.create_crypto(WIDEVINE_UUID, &[]).unwrap();
    assert_eq!(host.crypto_is_encrypted(widevine).unwrap(), true);
    assert_eq!(host.crypto_requires_secure_video_decoder(widevine).unwrap(), true);
    assert_eq!(host.crypto_set_media_drm_session(widevine, b"session-1"), AMEDIA_OK);
    assert_eq!(
        host.crypto_session_id(widevine).unwrap(),
        Some(b"session-1".to_vec())
    );

    assert_eq!(
        host.create_crypto([0u8; 16], &[]),
        Err(AMEDIA_ERROR_INVALID_PARAMETER)
    );

    // Crypto handles attach to codec configure and wrong types are rejected.
    let fmt = format_with(&mut host, "video/avc", 320, 240, 32);
    let codec = host.create_codec("c2.android.avc.decoder").unwrap();
    assert_eq!(host.configure_codec(codec, fmt, Some(widevine), 0), AMEDIA_OK);
    assert_eq!(host.codec_crypto(codec).unwrap(), Some(widevine));
    let other = host.create_codec("c2.android.avc.decoder").unwrap();
    assert_eq!(host.configure_codec(other, fmt, Some(fmt), 0), AMEDIA_ERROR_INVALID_OBJECT);

    assert_eq!(host.delete_crypto(clear), AMEDIA_OK);
    assert_eq!(host.crypto_is_encrypted(clear), Err(AMEDIA_ERROR_INVALID_OBJECT));
    assert_eq!(host.delete_crypto(clear), AMEDIA_ERROR_INVALID_OBJECT);
}

// ---------------------------------------------------------------------------
// Cross-type handle errors
// ---------------------------------------------------------------------------

#[test]
fn invalid_object_errors() {
    let mut host = MediaCodecHost::new();
    let fmt = host.create_format();
    let codec = host.create_codec("c2.android.avc.decoder").unwrap();
    let ex = host.create_extractor();
    let muxer = host.create_muxer("x.mp4", "mp4").unwrap();
    assert_eq!(host.handle_count(), 4);

    // Codec/format confusion.
    assert_eq!(host.format_get_string(codec, "mime"), Err(AMEDIA_ERROR_INVALID_OBJECT));
    assert_eq!(host.format_set_i32(codec, "width", 1), AMEDIA_ERROR_INVALID_OBJECT);
    assert_eq!(host.format_set_buffer(codec, "csd-0", &[1]), AMEDIA_ERROR_INVALID_OBJECT);
    assert_eq!(host.format_len(codec), Err(AMEDIA_ERROR_INVALID_OBJECT));
    assert_eq!(host.delete_format(codec), AMEDIA_ERROR_INVALID_OBJECT);
    assert_eq!(host.codec_state(fmt), Err(AMEDIA_ERROR_INVALID_OBJECT));
    assert_eq!(host.start_codec(fmt), AMEDIA_ERROR_INVALID_OBJECT);
    assert_eq!(host.stop_codec(fmt), AMEDIA_ERROR_INVALID_OBJECT);
    assert_eq!(host.dequeue_input_buffer(fmt, 0), Err(AMEDIA_ERROR_INVALID_OBJECT));
    assert_eq!(host.dequeue_output_buffer(fmt, 0), Err(AMEDIA_ERROR_INVALID_OBJECT));
    assert_eq!(host.release_output_buffer(fmt, 0, true), AMEDIA_ERROR_INVALID_OBJECT);
    assert_eq!(host.configure_codec(codec, codec, None, 0), AMEDIA_ERROR_INVALID_OBJECT);
    assert_eq!(host.configure_codec(ex, fmt, None, 0), AMEDIA_ERROR_INVALID_OBJECT);
    assert_eq!(host.delete_codec(fmt), AMEDIA_ERROR_INVALID_OBJECT);
    assert_eq!(host.delete_codec(0), AMEDIA_ERROR_INVALID_OBJECT);
    assert_eq!(host.start_codec(999_999), AMEDIA_ERROR_INVALID_OBJECT);

    // Extractor / muxer / crypto cross-type errors.
    assert_eq!(host.extractor_track_count(codec), Err(AMEDIA_ERROR_INVALID_OBJECT));
    assert_eq!(host.extractor_read_sample_data(muxer), Err(AMEDIA_ERROR_INVALID_OBJECT));
    assert_eq!(host.delete_extractor(fmt), AMEDIA_ERROR_INVALID_OBJECT);
    assert_eq!(host.muxer_start(codec), AMEDIA_ERROR_INVALID_OBJECT);
    assert_eq!(host.muxer_stats(fmt), Err(AMEDIA_ERROR_INVALID_OBJECT));
    assert_eq!(host.delete_muxer(ex), AMEDIA_ERROR_INVALID_OBJECT);
    assert_eq!(host.crypto_is_encrypted(codec), Err(AMEDIA_ERROR_INVALID_OBJECT));
    assert_eq!(host.delete_crypto(muxer), AMEDIA_ERROR_INVALID_OBJECT);

    // Wrong-type deletes leave objects intact.
    assert_eq!(host.codec_state(codec).unwrap(), CodecState::Created);
    assert_eq!(host.delete_codec(codec), AMEDIA_OK);
    assert_eq!(host.delete_format(fmt), AMEDIA_OK);
    assert_eq!(host.delete_extractor(ex), AMEDIA_OK);
    assert_eq!(host.delete_muxer(muxer), AMEDIA_OK);
    assert_eq!(host.handle_count(), 0);
}
