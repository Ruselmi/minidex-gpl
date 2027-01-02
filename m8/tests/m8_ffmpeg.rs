// SPDX-License-Identifier: GPL-3.0-or-later
//! FFmpeg bridge tests. They run with or without host FFmpeg libraries:
//! probe/error paths and the mock codec state machine are always exercised,
//! while real codec opens are only attempted when FFmpeg was discovered.

use minidex_m8::ffmpeg_bridge::{
    mock::MockDecoder, probe, CodecState, EncoderConfig, FfmpegBridge, VideoCodec,
    AV_CODEC_ID_AV1, AV_CODEC_ID_H264, AV_CODEC_ID_HEVC, AV_CODEC_ID_VP9, AV_PIX_FMT_RGBA,
    FFMPEG_UNAVAILABLE_PREFIX,
};

#[test]
fn video_codec_ids_and_names_are_stable() {
    assert_eq!(VideoCodec::ALL.len(), 4);
    assert_eq!(VideoCodec::H264.av_codec_id(), AV_CODEC_ID_H264);
    assert_eq!(VideoCodec::Hevc.av_codec_id(), AV_CODEC_ID_HEVC);
    assert_eq!(VideoCodec::Av1.av_codec_id(), AV_CODEC_ID_AV1);
    assert_eq!(VideoCodec::Vp9.av_codec_id(), AV_CODEC_ID_VP9);
    assert_eq!(VideoCodec::H264.av_codec_id(), 27);
    assert_eq!(VideoCodec::Hevc.av_codec_id(), 173);
    assert_eq!(VideoCodec::Av1.av_codec_id(), 327);
    assert_eq!(VideoCodec::Vp9.av_codec_id(), 167);
    for codec in VideoCodec::ALL {
        assert_eq!(VideoCodec::from_name(codec.name()), Some(codec));
        assert_eq!(VideoCodec::from_name(&codec.name().to_uppercase()), Some(codec));
    }
    assert_eq!(VideoCodec::from_name(" H265 "), Some(VideoCodec::Hevc));
    assert_eq!(VideoCodec::from_name("avc1"), Some(VideoCodec::H264));
    assert_eq!(VideoCodec::from_name("vp8"), None);
    assert_eq!(VideoCodec::from_name("mpeg2video"), None);
}

#[test]
fn probe_reports_consistent_state() {
    let p = probe();
    if p.available {
        assert!(p.avcodec.is_some());
        assert!(p.avutil.is_some());
        assert!(p.avcodec_version.is_some());
        assert!(p.version_string().is_some());
        let version = p.version_string().unwrap();
        assert_eq!(version.split('.').count(), 3, "unexpected version string {version}");
        assert!(!p.note.is_empty());
    } else {
        assert!(p.avcodec.is_none());
        assert!(p.avutil.is_none());
        assert!(p.avcodec_version.is_none());
        assert!(!p.note.is_empty());
        assert!(p.missing().contains(&"libavcodec"));
        assert!(p.missing().contains(&"libavutil"));
        assert!(!p.supports_swscale());
    }
}

#[test]
fn load_from_missing_dir_is_unavailable() {
    let missing = std::env::temp_dir().join(format!(
        "m8-ffmpeg-bridge-missing-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&missing);
    let err = match FfmpegBridge::load_from_dir(&missing) {
        Ok(_) => panic!("FFmpeg must not load from a missing directory"),
        Err(err) => err,
    };
    let msg = format!("{err:#}");
    assert!(
        msg.starts_with(FFMPEG_UNAVAILABLE_PREFIX),
        "unexpected error message: {msg}"
    );
    assert!(msg.contains("libavcodec"), "message should name the searched libraries: {msg}");
    assert!(msg.contains("libavutil"), "message should name the searched libraries: {msg}");
}

#[test]
fn load_from_empty_dir_is_unavailable() {
    let empty = std::env::temp_dir().join(format!(
        "m8-ffmpeg-bridge-empty-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&empty);
    std::fs::create_dir_all(&empty).unwrap();
    let err = match FfmpegBridge::load_from_dir(&empty) {
        Ok(_) => panic!("FFmpeg must not load from an empty directory"),
        Err(err) => err,
    };
    let _ = std::fs::remove_dir_all(&empty);
    let msg = format!("{err:#}");
    assert!(msg.starts_with(FFMPEG_UNAVAILABLE_PREFIX), "unexpected error message: {msg}");
}

#[test]
fn load_follows_probe() {
    let p = probe();
    match FfmpegBridge::load() {
        Ok(bridge) => {
            assert!(p.available, "bridge loaded while probe reported unavailable");
            let info = bridge.probe_info();
            assert!(info.available);
            assert!(info.avcodec_version.is_some());
            let support = bridge.list_codecs();
            assert_eq!(support.len(), 4);
            let codecs: Vec<VideoCodec> = support.iter().map(|s| s.codec).collect();
            assert_eq!(codecs, VideoCodec::ALL.to_vec());
            for entry in &support {
                if entry.decoder {
                    let mut dec = bridge
                        .open_decoder(entry.codec)
                        .unwrap_or_else(|e| panic!("open {} decoder: {e:#}", entry.codec.name()));
                    assert_eq!(dec.codec(), entry.codec);
                    assert_eq!(dec.state(), CodecState::Open);
                    assert_eq!(dec.frames_out(), 0);
                    dec.flush().unwrap();
                    assert_eq!(dec.state(), CodecState::Draining);
                    assert!(dec.receive_frame().unwrap().is_none());
                    assert_eq!(dec.state(), CodecState::Flushed);
                    let err = dec.send_packet(&[0, 0, 1, 0], Some(0)).unwrap_err();
                    assert!(format!("{err:#}").contains("reset()"));
                    dec.reset();
                    assert_eq!(dec.state(), CodecState::Open);
                }
            }
        }
        Err(err) => {
            let msg = format!("{err:#}");
            assert!(
                msg.starts_with(FFMPEG_UNAVAILABLE_PREFIX),
                "unexpected error message: {msg}"
            );
        }
    }
}

#[test]
fn mock_decoder_emits_rgba_frame_per_packet() {
    let mut dec = MockDecoder::new(VideoCodec::H264, 4, 2);
    assert_eq!(dec.codec(), VideoCodec::H264);
    assert_eq!(dec.state(), CodecState::Open);
    let frames = dec.decode_to_rgba(&[1, 2, 99], Some(7)).unwrap();
    assert_eq!(frames.len(), 1);
    let frame = &frames[0];
    assert_eq!((frame.width, frame.height), (4, 2));
    assert_eq!(frame.pts, Some(7));
    assert_eq!(frame.stride(), 16);
    assert_eq!(frame.data.len(), 4 * 2 * 4);
    assert_eq!(frame.pixel(0, 0), Some([1, 2, 99, 255]));
    assert_eq!(frame.pixel(3, 1), Some([1, 2, 99, 255]));
    assert_eq!(frame.pixel(4, 0), None);
    assert_eq!(frame.pixel(0, 2), None);
    assert_eq!(dec.packets_sent(), 1);
    assert_eq!(dec.frames_received(), 1);
    assert_eq!(dec.state(), CodecState::Open);
    // Drained queue: more input needed, still Open.
    assert!(dec.receive_rgba().unwrap().is_none());
    assert_eq!(dec.state(), CodecState::Open);
}

#[test]
fn mock_decoder_flush_lifecycle() {
    let mut dec = MockDecoder::new(VideoCodec::Vp9, 2, 2);
    dec.send_packet(&[10, 20, 30], Some(1)).unwrap();
    dec.flush();
    assert_eq!(dec.state(), CodecState::Draining);
    assert!(
        dec.send_packet(&[1], None).is_err(),
        "sending while draining must fail"
    );
    let frame = dec
        .receive_frame()
        .unwrap()
        .expect("queued frame drains after flush");
    assert_eq!(frame.width, 2);
    assert_eq!(frame.height, 2);
    assert_eq!(frame.format, AV_PIX_FMT_RGBA);
    assert_eq!(frame.pts, Some(1));
    assert_eq!(frame.linesize, vec![8]);
    assert_eq!(frame.planes.len(), 1);
    assert_eq!(frame.planes[0], [10, 20, 30, 255].repeat(4));
    assert!(dec.receive_frame().unwrap().is_none());
    assert_eq!(dec.state(), CodecState::Flushed);
    assert!(
        dec.send_packet(&[1], None).is_err(),
        "sending after flush must fail"
    );
    dec.reset();
    assert_eq!(dec.state(), CodecState::Open);
    let again = dec.decode_to_rgba(&[9, 8, 7], Some(2)).unwrap();
    assert_eq!(again[0].pixel(1, 1), Some([9, 8, 7, 255]));
}

#[test]
fn mock_decoder_rejects_empty_packets() {
    let mut dec = MockDecoder::new(VideoCodec::Av1, 2, 2);
    assert!(dec.send_packet(&[], None).is_err());
    assert!(dec.decode_to_rgba(&[], None).is_err());
    assert_eq!(dec.packets_sent(), 0);
    assert!(dec.receive_frame().unwrap().is_none());
    assert_eq!(dec.state(), CodecState::Open);
}

#[test]
fn mock_decoder_reset_drops_pending_frames() {
    let mut dec = MockDecoder::new(VideoCodec::Hevc, 2, 1);
    dec.send_packet(&[4, 5, 6], Some(3)).unwrap();
    assert_eq!(dec.packets_sent(), 1);
    dec.reset();
    assert_eq!(dec.state(), CodecState::Open);
    assert!(dec.receive_frame().unwrap().is_none());
    assert_eq!(dec.frames_received(), 0);
}

#[test]
fn encoder_config_defaults_and_validation() {
    let cfg = EncoderConfig::default();
    assert_eq!(cfg.pixel_format, 0);
    assert!(cfg.width > 0 && cfg.width % 2 == 0);
    assert!(cfg.height > 0 && cfg.height % 2 == 0);
    assert_eq!(cfg.time_base_num, 1);
    assert_eq!(cfg.time_base_den, 30);
    assert!(cfg.bit_rate > 0);
    let cfg = EncoderConfig::new(320, 240);
    assert_eq!((cfg.width, cfg.height), (320, 240));
    assert_eq!(cfg.time_base_den, 30);
}
