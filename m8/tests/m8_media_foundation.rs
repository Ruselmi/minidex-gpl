// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests for the clean-room Media Foundation bridge in
//! `minidex_m8::media_foundation`.
//!
//! Deterministic coverage uses the `Mock` backend on every host; Windows-only
//! assertions check that the real `MediaFoundation` backend is well formed
//! without depending on which MFTs are installed.

use minidex_m8::media_foundation::*;

const W: u32 = 64;
const H: u32 = 48;

fn mock_decoder_config() -> DecoderConfig {
    DecoderConfig::new(Codec::H264).with_size(W, H)
}

fn h264_au(pts_us: i64, payload: &[u8]) -> AccessUnit {
    AccessUnit::new(Codec::H264, payload.to_vec(), pts_us)
        .with_duration(33_333)
        .with_keyframe(true)
}

fn solid_rgba(width: u32, height: u32, rgba: [u8; 4]) -> Vec<u8> {
    let mut out = Vec::with_capacity((width * height * 4) as usize);
    for _ in 0..width * height {
        out.extend_from_slice(&rgba);
    }
    out
}

fn solid_nv12_frame(width: u32, height: u32, pts_us: i64, luma: u8) -> VideoFrame {
    let mut data = vec![luma; (width * height) as usize];
    data.extend(vec![128u8; (width * height / 2) as usize]);
    VideoFrame::nv12(width, height, pts_us, data).unwrap()
}

// ---------------------------------------------------------------------------
// Codec + basic types
// ---------------------------------------------------------------------------

#[test]
fn codec_identity_and_parsing() {
    assert_eq!(Codec::ALL, [Codec::H264, Codec::Hevc, Codec::Av1]);
    assert_eq!(Codec::H264.name(), "h264");
    assert_eq!(Codec::Hevc.name(), "hevc");
    assert_eq!(Codec::Av1.name(), "av1");
    assert_eq!(Codec::H264.mime_type(), "video/avc");
    assert_eq!(Codec::Hevc.mime_type(), "video/hevc");
    assert_eq!(Codec::Av1.mime_type(), "video/av01");
    assert_eq!(Codec::H264.tag(), b'H');
    assert_eq!(Codec::Hevc.tag(), b'E');
    assert_eq!(Codec::Av1.tag(), b'V');
    assert_eq!(Codec::H264.to_string(), "h264");

    assert_eq!(Codec::from_name("H264"), Some(Codec::H264));
    assert_eq!(Codec::from_name("avc"), Some(Codec::H264));
    assert_eq!(Codec::from_name(" h.264 "), Some(Codec::H264));
    assert_eq!(Codec::from_name("HEVC"), Some(Codec::Hevc));
    assert_eq!(Codec::from_name("h265"), Some(Codec::Hevc));
    assert_eq!(Codec::from_name("av01"), Some(Codec::Av1));
    assert_eq!(Codec::from_name("vp9"), None);
    assert_eq!(Codec::from_name(""), None);

    assert_eq!(Codec::from_mime_type("video/avc"), Some(Codec::H264));
    assert_eq!(Codec::from_mime_type("VIDEO/H264"), Some(Codec::H264));
    assert_eq!(Codec::from_mime_type("video/hevc"), Some(Codec::Hevc));
    assert_eq!(Codec::from_mime_type("video/av01"), Some(Codec::Av1));
    assert_eq!(Codec::from_mime_type("audio/aac"), None);

    assert_eq!(PixelFormat::Nv12.name(), "nv12");
    assert_eq!(PixelFormat::Rgba.to_string(), "rgba");
    assert_eq!(BackendKind::Auto.name(), "auto");
    assert_eq!(BackendKind::Mock.name(), "mock");
    assert_eq!(BackendKind::MediaFoundation.name(), "media-foundation");
    assert_eq!(SessionState::Configured.name(), "configured");
    assert_eq!(SessionState::Streaming.name(), "streaming");
    assert_eq!(SessionState::Draining.name(), "draining");
    assert_eq!(SessionState::Closed.name(), "closed");
}

#[test]
fn access_unit_helpers() {
    let unit = AccessUnit::new(Codec::Hevc, vec![1, 2, 3], 42);
    assert_eq!(unit.codec, Codec::Hevc);
    assert_eq!(unit.data, vec![1, 2, 3]);
    assert_eq!(unit.pts_us, 42);
    assert_eq!(unit.duration_us, 0);
    assert!(!unit.keyframe);
    assert_eq!(unit.len(), 3);
    assert!(!unit.is_empty());

    let unit = unit.with_duration(16_666).with_keyframe(true);
    assert_eq!(unit.duration_us, 16_666);
    assert!(unit.keyframe);

    let empty = AccessUnit::new(Codec::Av1, Vec::<u8>::new(), 0);
    assert!(empty.is_empty());
    assert_eq!(empty.len(), 0);
}

// ---------------------------------------------------------------------------
// Format info
// ---------------------------------------------------------------------------

#[test]
fn format_info_layouts() {
    let nv12 = format_info(W, H, PixelFormat::Nv12).unwrap();
    assert_eq!(
        nv12,
        FormatInfo {
            width: W,
            height: H,
            format: PixelFormat::Nv12,
            stride: W,
            chroma_offset: Some((W * H) as usize),
            frame_bytes: (W * H * 3 / 2) as usize,
        }
    );
    assert_eq!(nv12.chroma_row_bytes(), Some(W as usize));
    assert_eq!(nv12.chroma_index(0, 0), Some((W * H) as usize));
    assert_eq!(nv12.chroma_index(2, 0), Some((W * H + 2) as usize));
    assert_eq!(nv12.chroma_index(0, 2), Some((W * H + W) as usize));
    assert_eq!(
        nv12.chroma_index(W - 1, H - 1),
        Some((W * H + (H / 2 - 1) * W + (W / 2 - 1) * 2) as usize)
    );
    assert_eq!(frame_size(W, H, PixelFormat::Nv12).unwrap(), nv12.frame_bytes);

    let rgba = format_info(W, H, PixelFormat::Rgba).unwrap();
    assert_eq!(rgba.stride, W * 4);
    assert_eq!(rgba.chroma_offset, None);
    assert_eq!(rgba.chroma_row_bytes(), None);
    assert_eq!(rgba.chroma_index(0, 0), None);
    assert_eq!(rgba.frame_bytes, (W * H * 4) as usize);
    assert_eq!(frame_size(W, H, PixelFormat::Rgba).unwrap(), rgba.frame_bytes);

    // Odd dimensions are legal for RGBA but never for NV12.
    assert_eq!(format_info(3, 5, PixelFormat::Rgba).unwrap().frame_bytes, 60);
    assert!(matches!(
        format_info(3, 4, PixelFormat::Nv12),
        Err(MfError::InvalidInput(_))
    ));
    assert!(matches!(
        format_info(4, 3, PixelFormat::Nv12),
        Err(MfError::InvalidInput(_))
    ));
    assert!(matches!(
        format_info(0, 4, PixelFormat::Rgba),
        Err(MfError::InvalidInput(_))
    ));
    assert!(matches!(
        format_info(4, 0, PixelFormat::Nv12),
        Err(MfError::InvalidInput(_))
    ));
    assert!(matches!(
        format_info(MAX_DIMENSION + 2, 2, PixelFormat::Rgba),
        Err(MfError::InvalidInput(_))
    ));
}

#[test]
fn video_frame_validation_and_conversion() {
    let rgba = VideoFrame::rgba(2, 2, 100, solid_rgba(2, 2, [10, 20, 30, 255])).unwrap();
    assert_eq!(rgba.format, PixelFormat::Rgba);
    assert_eq!(rgba.format_info().unwrap().frame_bytes, 16);
    assert_eq!(rgba.to_rgba().unwrap(), rgba.data);
    let nv12 = rgba.to_nv12().unwrap();
    assert_eq!(nv12.len(), 6);
    let back = nv12_to_rgba(&nv12, 2, 2).unwrap();
    assert_eq!(back.len(), 16);
    assert_eq!(&back[3..4], &[255]);

    let nv12_frame = VideoFrame::nv12(2, 2, 500, nv12.clone()).unwrap();
    assert_eq!(nv12_frame.to_nv12().unwrap(), nv12);
    assert_eq!(nv12_frame.to_rgba().unwrap(), back);
    assert_eq!(nv12_frame.with_pts(900).pts_us, 900);
    assert_eq!(nv12_frame.pts_us, 500);

    // Wrong payload sizes and odd NV12 sizes are rejected by constructors.
    assert!(matches!(
        VideoFrame::rgba(2, 2, 0, vec![0u8; 15]),
        Err(MfError::InvalidInput(_))
    ));
    assert!(matches!(
        VideoFrame::nv12(2, 2, 0, vec![0u8; 5]),
        Err(MfError::InvalidInput(_))
    ));
    assert!(matches!(
        VideoFrame::nv12(3, 2, 0, vec![0u8; 9]),
        Err(MfError::InvalidInput(_))
    ));
}

// ---------------------------------------------------------------------------
// Pixel conversion
// ---------------------------------------------------------------------------

#[test]
fn nv12_to_rgba_known_colors() {
    // 2x2 black: Y=16, UV=128 -> opaque black.
    let black = [16u8, 16, 16, 16, 128, 128];
    assert_eq!(
        nv12_to_rgba(&black, 2, 2).unwrap(),
        vec![0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255]
    );

    // 2x2 white: Y=235, UV=128 -> opaque white.
    let white = [235u8, 235, 235, 235, 128, 128];
    assert_eq!(
        nv12_to_rgba(&white, 2, 2).unwrap(),
        vec![
            255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255
        ]
    );

    // 2x2 pure red: Y=81, U=90, V=240 -> (255, 0, 0, 255).
    let red = [81u8, 81, 81, 81, 90, 240];
    assert_eq!(
        nv12_to_rgba(&red, 2, 2).unwrap(),
        vec![255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255]
    );

    // 4x2 with two chroma blocks: left neutral, right red.
    let split = [
        16u8, 16, 81, 81, // luma row 0
        16, 16, 81, 81, // luma row 1
        128, 128, 90, 240, // chroma row (two UV pairs)
    ];
    let rgba = nv12_to_rgba(&split, 4, 2).unwrap();
    assert_eq!(rgba.len(), 32);
    assert_eq!(&rgba[0..4], &[0, 0, 0, 255]);
    assert_eq!(&rgba[8..12], &[255, 0, 0, 255]);
    assert_eq!(&rgba[16..20], &[0, 0, 0, 255]);
    assert_eq!(&rgba[24..28], &[255, 0, 0, 255]);
}

#[test]
fn rgba_to_nv12_known_colors_and_roundtrip() {
    // Solid red 4x4 -> Y=82, U=90, V=240.
    let red = rgba_to_nv12(&solid_rgba(4, 4, [255, 0, 0, 255]), 4, 4).unwrap();
    assert_eq!(red.len(), 24);
    assert!(red[..16].iter().all(|&y| y == 82));
    assert_eq!(red[16], 90);
    assert_eq!(red[17], 240);
    assert!(red[16..].chunks_exact(2).all(|p| p == [90, 240]));

    // Solid white 4x4 -> Y=235, U=V=128.
    let white = rgba_to_nv12(&solid_rgba(4, 4, [255, 255, 255, 255]), 4, 4).unwrap();
    assert!(white[..16].iter().all(|&y| y == 235));
    assert!(white[16..].iter().all(|&c| c == 128));

    // Solid black 4x4 -> Y=16, U=V=128.
    let black = rgba_to_nv12(&solid_rgba(4, 4, [0, 0, 0, 255]), 4, 4).unwrap();
    assert!(black[..16].iter().all(|&y| y == 16));
    assert!(black[16..].iter().all(|&c| c == 128));

    // Studio-swing roundtrip for solid colors and 2x2 blocks stays close.
    let colors: [[u8; 4]; 7] = [
        [0, 0, 0, 255],
        [255, 255, 255, 255],
        [255, 0, 0, 255],
        [0, 255, 0, 255],
        [0, 0, 255, 255],
        [128, 128, 128, 255],
        [12, 200, 77, 255],
    ];
    for color in colors {
        let src = solid_rgba(4, 4, color);
        let nv12 = rgba_to_nv12(&src, 4, 4).unwrap();
        let back = nv12_to_rgba(&nv12, 4, 4).unwrap();
        for pixel in back.chunks_exact(4) {
            for channel in 0..3 {
                let diff = (pixel[channel] as i32 - color[channel] as i32).abs();
                assert!(
                    diff <= 3,
                    "channel {channel} of {color:?} roundtripped to {pixel:?}"
                );
            }
            assert_eq!(pixel[3], 255);
        }
    }

    // A 2x2-blocked gradient also survives conversion within tolerance.
    let (w, h) = (8u32, 8u32);
    let mut src = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let block = (y / 2) * 4 + (x / 2);
            src.extend_from_slice(&[
                (block * 7) as u8,
                (block * 13 + 40) as u8,
                (255 - block * 9) as u8,
                255,
            ]);
        }
    }
    let nv12 = rgba_to_nv12(&src, w, h).unwrap();
    assert_eq!(nv12.len(), (w * h * 3 / 2) as usize);
    let back = nv12_to_rgba(&nv12, w, h).unwrap();
    assert_eq!(back.len(), src.len());
    for (a, b) in src.chunks_exact(4).zip(back.chunks_exact(4)) {
        for channel in 0..3 {
            assert!((a[channel] as i32 - b[channel] as i32).abs() <= 3);
        }
    }
}

#[test]
fn conversion_error_paths() {
    assert!(matches!(
        nv12_to_rgba(&[0u8; 5], 2, 2),
        Err(MfError::InvalidInput(_))
    ));
    assert!(matches!(
        nv12_to_rgba(&[0u8; 6], 3, 2),
        Err(MfError::InvalidInput(_))
    ));
    assert!(matches!(
        nv12_to_rgba(&[0u8; 6], 0, 2),
        Err(MfError::InvalidInput(_))
    ));
    assert!(matches!(
        rgba_to_nv12(&[0u8; 15], 2, 2),
        Err(MfError::InvalidInput(_))
    ));
    assert!(matches!(
        rgba_to_nv12(&[0u8; 64], 3, 2),
        Err(MfError::InvalidInput(_))
    ));
    assert!(matches!(
        rgba_to_nv12(&[0u8; 16], 2, 0),
        Err(MfError::InvalidInput(_))
    ));
}

#[test]
fn strided_nv12_conversion_and_packing() {
    let (w, h, stride) = (4u32, 4u32, 8usize);
    let mut rgba = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let block = ((y / 2) * 2 + (x / 2)) as u8;
            rgba.extend_from_slice(&[
                block.wrapping_mul(50),
                255u8.wrapping_sub(block.wrapping_mul(40)),
                60u8.wrapping_add(block.wrapping_mul(30)),
                255,
            ]);
        }
    }
    let packed = rgba_to_nv12(&rgba, w, h).unwrap();
    let packed_rgba = nv12_to_rgba(&packed, w, h).unwrap();

    // Build padded luma / chroma planes with stride > width.
    let mut y_plane = vec![0xAAu8; stride * h as usize];
    for y in 0..h as usize {
        y_plane[y * stride..y * stride + w as usize]
            .copy_from_slice(&packed[y * w as usize..(y + 1) * w as usize]);
    }
    let mut uv_plane = vec![0x55u8; stride * (h as usize / 2)];
    let chroma_start = (w * h) as usize;
    for row in 0..(h as usize / 2) {
        uv_plane[row * stride..row * stride + w as usize]
            .copy_from_slice(&packed[chroma_start + row * w as usize..chroma_start + (row + 1) * w as usize]);
    }
    let strided = nv12_to_rgba_strided(&y_plane, stride, &uv_plane, stride, w, h).unwrap();
    assert_eq!(strided, packed_rgba);

    // Contiguous strided buffer repacks back to tightly packed NV12.
    let mut raw = y_plane.clone();
    raw.extend_from_slice(&uv_plane);
    let repacked = pack_nv12_strided(&raw, stride, w, h).unwrap();
    assert_eq!(repacked, packed);
    // Packing with stride == width is the identity.
    assert_eq!(pack_nv12_strided(&packed, w as usize, w, h).unwrap(), packed);

    // Error paths.
    assert!(matches!(
        nv12_to_rgba_strided(&y_plane, 2, &uv_plane, stride, w, h),
        Err(MfError::InvalidInput(_))
    ));
    assert!(matches!(
        nv12_to_rgba_strided(&y_plane, stride, &uv_plane, 2, w, h),
        Err(MfError::InvalidInput(_))
    ));
    assert!(matches!(
        nv12_to_rgba_strided(&y_plane[..8], stride, &uv_plane, stride, w, h),
        Err(MfError::InvalidInput(_))
    ));
    assert!(matches!(
        nv12_to_rgba_strided(&y_plane, stride, &uv_plane[..4], stride, w, h),
        Err(MfError::InvalidInput(_))
    ));
    assert!(matches!(
        pack_nv12_strided(&raw, 2, w, h),
        Err(MfError::InvalidInput(_))
    ));
    assert!(matches!(
        pack_nv12_strided(&raw[..raw.len() - 8], stride, w, h),
        Err(MfError::InvalidInput(_))
    ));
}

#[test]
fn extract_sequence_header_from_annex_b() {
    let mut h264 = Vec::new();
    h264.extend_from_slice(&[0, 0, 0, 1, 0x67, 0x4D, 0x40, 0x14]); // SPS
    h264.extend_from_slice(&[0, 0, 0, 1, 0x68, 0xCE, 0x3C, 0x80]); // PPS
    h264.extend_from_slice(&[0, 0, 0, 1, 0x65, 0x88, 0x84, 0x00]); // IDR slice
    let header = extract_sequence_header(Codec::H264, &h264).unwrap();
    assert_eq!(
        header,
        vec![0, 0, 0, 1, 0x67, 0x4D, 0x40, 0x14, 0, 0, 0, 1, 0x68, 0xCE, 0x3C, 0x80]
    );

    // 3-byte start codes, and a parameter set at the very end of the payload.
    let three = [0u8, 0, 1, 0x67, 0xAA, 0, 0, 1, 0x65, 0xBB];
    assert_eq!(
        extract_sequence_header(Codec::H264, &three).unwrap(),
        vec![0, 0, 0, 1, 0x67, 0xAA]
    );
    let trailing = [0u8, 0, 1, 0x67, 0xAA, 0xBB, 0, 0, 0, 1, 0x68, 0xCC];
    assert_eq!(
        extract_sequence_header(Codec::H264, &trailing).unwrap(),
        vec![0, 0, 0, 1, 0x67, 0xAA, 0xBB, 0, 0, 0, 1, 0x68, 0xCC]
    );

    // Slice data only or empty payloads carry no parameter sets.
    assert!(extract_sequence_header(Codec::H264, &[0, 0, 0, 1, 0x65, 0x88]).is_none());
    assert!(extract_sequence_header(Codec::H264, &[]).is_none());

    // HEVC keeps VPS (32), SPS (33) and PPS (34) NAL units, drops slices.
    let hevc = [
        0u8, 0, 0, 1, 32 << 1, 0x01, 0x0C, 0, 0, 0, 1, 33 << 1, 0x01, 0xAA, 0, 0, 0, 1,
        (34 << 1) | 1, 0x01, 0xBB, 0, 0, 0, 1, 19 << 1, 0x01, 0xCC,
    ];
    assert_eq!(
        extract_sequence_header(Codec::Hevc, &hevc).unwrap(),
        vec![
            0, 0, 0, 1, 64, 0x01, 0x0C, 0, 0, 0, 1, 66, 0x01, 0xAA, 0, 0, 0, 1, 69, 0x01,
            0xBB
        ]
    );

    // AV1 has no out-of-band parameter-set blob.
    assert!(extract_sequence_header(Codec::Av1, &[0, 0, 0, 1, 0x67]).is_none());
}

// ---------------------------------------------------------------------------
// Configuration validation
// ---------------------------------------------------------------------------

#[test]
fn decoder_config_validation() {
    let default = DecoderConfig::new(Codec::H264);
    assert_eq!(default.width, 0);
    assert_eq!(default.height, 0);
    assert_eq!(default.output_format, PixelFormat::Rgba);
    assert!(!default.low_latency);
    assert!(default.validate().is_ok());

    assert!(DecoderConfig::new(Codec::Hevc)
        .with_size(W, H)
        .with_output_format(PixelFormat::Nv12)
        .with_low_latency(true)
        .validate()
        .is_ok());

    assert!(matches!(
        DecoderConfig::new(Codec::H264).with_size(W, 0).validate(),
        Err(MfError::InvalidConfig(_))
    ));
    assert!(matches!(
        DecoderConfig::new(Codec::H264).with_size(0, H).validate(),
        Err(MfError::InvalidConfig(_))
    ));
    assert!(matches!(
        DecoderConfig::new(Codec::H264).with_size(63, H).validate(),
        Err(MfError::InvalidConfig(_))
    ));
    assert!(matches!(
        DecoderConfig::new(Codec::H264).with_size(W, 47).validate(),
        Err(MfError::InvalidConfig(_))
    ));
    assert!(matches!(
        DecoderConfig::new(Codec::H264).with_size(0, 0).validate().is_ok(),
        true
    ));
    assert!(matches!(
        DecoderConfig::new(Codec::H264)
            .with_size(1, 1)
            .validate(),
        Err(MfError::InvalidConfig(_))
    ));
    assert!(matches!(
        DecoderConfig::new(Codec::H264)
            .with_size(MAX_DIMENSION + 2, H)
            .validate(),
        Err(MfError::InvalidConfig(_))
    ));
    assert!(DecoderConfig::new(Codec::H264)
        .with_size(MAX_DIMENSION, MAX_DIMENSION)
        .validate()
        .is_ok());

    // Invalid configs are rejected before a backend is even touched.
    assert!(matches!(
        DecoderSession::with_backend(
            DecoderConfig::new(Codec::H264).with_size(63, H),
            BackendKind::Mock
        ),
        Err(MfError::InvalidConfig(_))
    ));
}

#[test]
fn encoder_config_validation() {
    let config = EncoderConfig::new(Codec::H264, W, H);
    assert_eq!(config.frame_rate_num, 30);
    assert_eq!(config.frame_rate_den, 1);
    assert_eq!(config.bitrate_bps, 2_000_000);
    assert_eq!(config.gop_size, 30);
    assert_eq!(config.input_format, PixelFormat::Nv12);
    assert_eq!(config.frame_duration_us(), 33_333);
    assert!(config.validate().is_ok());

    let tuned = EncoderConfig::new(Codec::Av1, W, H)
        .with_frame_rate(60, 1)
        .with_bitrate(500_000)
        .with_gop_size(10)
        .with_input_format(PixelFormat::Rgba);
    assert_eq!(tuned.frame_duration_us(), 16_667);
    assert!(tuned.validate().is_ok());
    assert_eq!(tuned.frame_rate_num, 60);
    assert_eq!(tuned.frame_rate_den, 1);
    assert_eq!(tuned.bitrate_bps, 500_000);
    assert_eq!(tuned.gop_size, 10);
    assert_eq!(tuned.input_format, PixelFormat::Rgba);

    assert!(matches!(
        EncoderConfig::new(Codec::H264, 0, H).validate(),
        Err(MfError::InvalidConfig(_))
    ));
    assert!(matches!(
        EncoderConfig::new(Codec::H264, W, 0).validate(),
        Err(MfError::InvalidConfig(_))
    ));
    assert!(matches!(
        EncoderConfig::new(Codec::H264, 63, H).validate(),
        Err(MfError::InvalidConfig(_))
    ));
    assert!(matches!(
        EncoderConfig::new(Codec::H264, W, H)
            .with_frame_rate(0, 1)
            .validate(),
        Err(MfError::InvalidConfig(_))
    ));
    assert!(matches!(
        EncoderConfig::new(Codec::H264, W, H)
            .with_frame_rate(30, 0)
            .validate(),
        Err(MfError::InvalidConfig(_))
    ));
    assert!(matches!(
        EncoderConfig::new(Codec::H264, W, H)
            .with_frame_rate(1001, 1)
            .validate(),
        Err(MfError::InvalidConfig(_))
    ));
    assert!(matches!(
        EncoderConfig::new(Codec::H264, W, H)
            .with_bitrate(MIN_BITRATE_BPS - 1)
            .validate(),
        Err(MfError::InvalidConfig(_))
    ));
    assert!(matches!(
        EncoderConfig::new(Codec::H264, W, H)
            .with_bitrate(MAX_BITRATE_BPS + 1)
            .validate(),
        Err(MfError::InvalidConfig(_))
    ));
    assert!(EncoderConfig::new(Codec::H264, W, H)
        .with_bitrate(MIN_BITRATE_BPS)
        .validate()
        .is_ok());
    assert!(EncoderConfig::new(Codec::H264, W, H)
        .with_bitrate(MAX_BITRATE_BPS)
        .validate()
        .is_ok());
    assert!(matches!(
        EncoderConfig::new(Codec::H264, W, H).with_gop_size(0).validate(),
        Err(MfError::InvalidConfig(_))
    ));
    assert!(matches!(
        EncoderConfig::new(Codec::H264, W, H)
            .with_gop_size(MAX_GOP_SIZE + 1)
            .validate(),
        Err(MfError::InvalidConfig(_))
    ));
    assert!(EncoderConfig::new(Codec::H264, W, H)
        .with_gop_size(MAX_GOP_SIZE)
        .validate()
        .is_ok());
    assert!(matches!(
        EncoderConfig::new(Codec::H264, W, H)
            .with_gop_size(1)
            .validate(),
        Ok(())
    ));

    assert!(matches!(
        EncoderSession::with_backend(
            EncoderConfig::new(Codec::H264, 63, H),
            BackendKind::Mock
        ),
        Err(MfError::InvalidConfig(_))
    ));
}

// ---------------------------------------------------------------------------
// Backend selection / probing
// ---------------------------------------------------------------------------

#[test]
fn mock_probe_reports_full_support() {
    for codec in Codec::ALL {
        let support = probe_with_backend(codec, BackendKind::Mock);
        assert_eq!(support.codec, codec);
        assert_eq!(support.backend, BackendKind::Mock);
        assert!(support.decoder);
        assert!(support.encoder);
        assert!(!support.hardware_decoder);
        assert!(!support.hardware_encoder);
        assert!(support.any());
        assert_eq!(
            support.decoder_name.as_deref(),
            Some(format!("Mock {codec} decoder").as_str())
        );
        assert_eq!(
            support.encoder_name.as_deref(),
            Some(format!("Mock {codec} encoder").as_str())
        );
    }

    let all = probe_all();
    assert_eq!(all.len(), 3);
    for (support, codec) in all.iter().zip(Codec::ALL) {
        assert_eq!(support.codec, codec);
        assert!(support.backend == BackendKind::Mock
            || support.backend == BackendKind::MediaFoundation);
        let again = probe(codec);
        assert_eq!(again.codec, codec);
        assert_eq!(again, *support);
    }
    assert_eq!(probe_h264().codec, Codec::H264);
    assert_eq!(probe_hevc().codec, Codec::Hevc);
    assert_eq!(probe_av1().codec, Codec::Av1);
    assert_eq!(resolve_backend(BackendKind::Mock).unwrap(), BackendKind::Mock);
    assert!(backend_available(BackendKind::Mock));
    assert!(backend_available(BackendKind::Auto));
    let auto = resolve_backend(BackendKind::Auto).unwrap();
    assert!(auto == BackendKind::Mock || auto == BackendKind::MediaFoundation);
}

#[test]
fn media_foundation_backend_contract() {
    let config = mock_decoder_config();
    if cfg!(windows) {
        // On Windows the backend is either usable or cleanly reported absent.
        let support = probe_with_backend(Codec::H264, BackendKind::MediaFoundation);
        assert_eq!(support.codec, Codec::H264);
        assert_eq!(support.backend, BackendKind::MediaFoundation);
        assert!(!support.hardware_encoder || support.encoder);
        if !backend_available(BackendKind::MediaFoundation) {
            assert!(!support.decoder);
            assert!(!support.encoder);
            assert!(!support.any());
            assert!(matches!(
                DecoderSession::with_backend(config, BackendKind::MediaFoundation),
                Err(MfError::BackendUnavailable(_))
            ));
        } else {
            assert_eq!(
                resolve_backend(BackendKind::MediaFoundation).unwrap(),
                BackendKind::MediaFoundation
            );
            for codec in Codec::ALL {
                let s = probe_with_backend(codec, BackendKind::MediaFoundation);
                assert_eq!(s.codec, codec);
                assert_eq!(s.backend, BackendKind::MediaFoundation);
                assert_eq!(s.any(), s.decoder || s.encoder);
            }
            if probe(codec_h264_or_anything()).backend == BackendKind::MediaFoundation {
                // Auto chose Media Foundation because mfplat.dll loaded.
                assert_eq!(
                    resolve_backend(BackendKind::Auto).unwrap(),
                    BackendKind::MediaFoundation
                );
            }
        }
    } else {
        assert!(!backend_available(BackendKind::MediaFoundation));
        assert!(matches!(
            resolve_backend(BackendKind::MediaFoundation),
            Err(MfError::BackendUnavailable(_))
        ));
        let support = probe_with_backend(Codec::H264, BackendKind::MediaFoundation);
        assert_eq!(support.codec, Codec::H264);
        assert_eq!(support.backend, BackendKind::MediaFoundation);
        assert!(!support.any());
        assert!(matches!(
            DecoderSession::with_backend(config, BackendKind::MediaFoundation),
            Err(MfError::BackendUnavailable(_))
        ));
        let enc = EncoderConfig::new(Codec::H264, W, H);
        assert!(matches!(
            EncoderSession::with_backend(enc, BackendKind::MediaFoundation),
            Err(MfError::BackendUnavailable(_))
        ));
    }
}

fn codec_h264_or_anything() -> Codec {
    Codec::H264
}

#[test]
fn error_display_messages() {
    let cases: [(MfError, &str); 7] = [
        (MfError::UnsupportedCodec(Codec::Av1), "av1"),
        (MfError::InvalidConfig("bad".into()), "invalid config"),
        (MfError::InvalidInput("tiny".into()), "invalid input"),
        (MfError::InvalidState("wrong way"), "wrong way"),
        (MfError::SessionClosed, "closed"),
        (MfError::BackendUnavailable("nope".into()), "unavailable"),
        (MfError::Backend("0xC00D36B4".into()), "0xC00D36B4"),
    ];
    for (error, needle) in cases {
        let text = error.to_string();
        assert!(text.contains(needle), "{text:?} should contain {needle:?}");
        assert!(text.starts_with("media foundation:"));
    }
    let boxed: Box<dyn std::error::Error> = Box::new(MfError::SessionClosed);
    assert!(boxed.to_string().contains("closed"));
}

// ---------------------------------------------------------------------------
// Decoder session state machine (mock backend)
// ---------------------------------------------------------------------------

#[test]
fn decoder_state_machine_and_frames() {
    let mut dec =
        DecoderSession::with_backend(mock_decoder_config(), BackendKind::Mock).unwrap();
    assert_eq!(dec.state(), SessionState::Configured);
    assert_eq!(dec.backend(), BackendKind::Mock);
    assert_eq!(dec.config().codec, Codec::H264);
    assert_eq!(dec.stats(), SessionStats::default());
    assert!(dec.drain().unwrap().is_empty());

    let au = h264_au(1_000, &[1, 2, 3, 4]);
    dec.feed(&au).unwrap();
    assert_eq!(dec.state(), SessionState::Streaming);
    assert_eq!(dec.stats().units_in, 1);
    assert_eq!(dec.stats().bytes_in, 4);
    assert_eq!(dec.stats().units_out, 0);

    let frames = dec.drain().unwrap();
    assert_eq!(frames.len(), 1);
    let frame = &frames[0];
    assert_eq!(frame.format, PixelFormat::Rgba);
    assert_eq!((frame.width, frame.height), (W, H));
    assert_eq!(frame.pts_us, 1_000);
    assert_eq!(frame.data.len(), (W * H * 4) as usize);
    assert_eq!(frame.format_info().unwrap().frame_bytes, frame.data.len());
    assert_eq!(dec.stats().units_out, 1);
    assert_eq!(dec.stats().bytes_out, frame.data.len() as u64);
    let first_frame_data = frame.data.clone();
    assert!(dec.drain().unwrap().is_empty());

    // Input validation keeps the session usable.
    let wrong_codec = AccessUnit::new(Codec::Hevc, vec![9, 9], 2_000);
    assert!(matches!(
        dec.feed(&wrong_codec),
        Err(MfError::InvalidInput(_))
    ));
    let empty = AccessUnit::new(Codec::H264, Vec::<u8>::new(), 2_000);
    assert!(matches!(dec.feed(&empty), Err(MfError::InvalidInput(_))));
    let negative_duration = AccessUnit::new(Codec::H264, vec![9], 2_000).with_duration(-5);
    assert!(matches!(
        dec.feed(&negative_duration),
        Err(MfError::InvalidInput(_))
    ));
    assert_eq!(dec.stats().units_in, 1);

    // feed_bytes is a thin wrapper and drains a frame.
    dec.feed_bytes(&[7, 8, 9], 2_000, false).unwrap();
    let frames = dec.drain().unwrap();
    assert_eq!(frames.len(), 1);
    assert_eq!(frames[0].pts_us, 2_000);
    assert_eq!(dec.stats().units_in, 2);

    // End of stream -> Draining.
    dec.signal_eos().unwrap();
    assert_eq!(dec.state(), SessionState::Draining);
    assert!(matches!(dec.feed(&au), Err(MfError::InvalidState(_))));
    assert!(matches!(dec.signal_eos(), Err(MfError::InvalidState(_))));
    assert!(dec.drain().unwrap().is_empty());

    // Reset returns to Configured and restarts the deterministic sequence.
    dec.reset().unwrap();
    assert_eq!(dec.state(), SessionState::Configured);
    dec.feed(&au).unwrap();
    assert_eq!(dec.state(), SessionState::Streaming);
    let after_reset = dec.drain().unwrap();
    assert_eq!(after_reset.len(), 1);
    assert_eq!(after_reset[0].data, first_frame_data);

    // Close is terminal and idempotent.
    dec.close();
    assert_eq!(dec.state(), SessionState::Closed);
    dec.close();
    assert!(matches!(dec.feed(&au), Err(MfError::SessionClosed)));
    assert!(matches!(dec.drain(), Err(MfError::SessionClosed)));
    assert!(matches!(dec.signal_eos(), Err(MfError::SessionClosed)));
    assert!(matches!(dec.finish(), Err(MfError::SessionClosed)));
    assert!(matches!(dec.reset(), Err(MfError::SessionClosed)));
}

#[test]
fn decoder_mock_is_deterministic_and_content_sensitive() {
    let au_a = h264_au(1_000, &[1, 2, 3]);
    let au_b = h264_au(2_000, &[4, 5, 6, 7]);

    let mut first =
        DecoderSession::with_backend(mock_decoder_config(), BackendKind::Mock).unwrap();
    first.feed(&au_a).unwrap();
    first.feed(&au_b).unwrap();
    let first_frames = first.drain().unwrap();
    assert_eq!(first_frames.len(), 2);
    assert_eq!(first_frames[0].pts_us, 1_000);
    assert_eq!(first_frames[1].pts_us, 2_000);
    assert_ne!(first_frames[0].data, first_frames[1].data);

    let mut second =
        DecoderSession::with_backend(mock_decoder_config(), BackendKind::Mock).unwrap();
    second.feed(&au_a).unwrap();
    second.feed(&au_b).unwrap();
    let second_frames = second.drain().unwrap();
    assert_eq!(first_frames, second_frames);

    // Same payload at the same index, different pixel pattern from another
    // payload at the same index.
    let mut third =
        DecoderSession::with_backend(mock_decoder_config(), BackendKind::Mock).unwrap();
    third.feed(&h264_au(1_000, &[9, 9, 9])).unwrap();
    let third_frames = third.drain().unwrap();
    assert_ne!(third_frames[0].data, first_frames[0].data);
}

#[test]
fn decoder_mock_nv12_output_and_default_dimensions() {
    let config = DecoderConfig::new(Codec::Hevc)
        .with_size(32, 16)
        .with_output_format(PixelFormat::Nv12)
        .with_low_latency(true);
    let mut dec = DecoderSession::with_backend(config, BackendKind::Mock).unwrap();
    let au = AccessUnit::new(Codec::Hevc, vec![0xAB; 8], 4_000).with_keyframe(true);
    dec.feed(&au).unwrap();
    let frames = dec.drain().unwrap();
    assert_eq!(frames.len(), 1);
    let frame = &frames[0];
    assert_eq!(frame.format, PixelFormat::Nv12);
    assert_eq!((frame.width, frame.height), (32, 16));
    assert_eq!(frame.data.len(), (32 * 16 * 3 / 2) as usize);
    assert_eq!(
        frame.data[32 * 16..].chunks_exact(2).count(),
        (32 / 2) * (16 / 2)
    );
    let rgba = frame.to_rgba().unwrap();
    assert_eq!(rgba.len(), (32 * 16 * 4) as usize);
    assert!(rgba.chunks_exact(4).all(|p| p[3] == 255));

    // Unknown (0x0) size falls back to the mock default frame size.
    let default_cfg = DecoderConfig::new(Codec::Av1);
    let mut default_dec =
        DecoderSession::with_backend(default_cfg, BackendKind::Mock).unwrap();
    default_dec
        .feed(&AccessUnit::new(Codec::Av1, vec![1, 2], 777))
        .unwrap();
    let frames = default_dec.drain().unwrap();
    assert_eq!(frames.len(), 1);
    assert_eq!(frames[0].format, PixelFormat::Rgba);
    assert_eq!((frames[0].width, frames[0].height), (MOCK_DEFAULT_WIDTH, MOCK_DEFAULT_HEIGHT));
    assert_eq!(frames[0].pts_us, 777);
    assert_eq!(
        frames[0].data.len(),
        (MOCK_DEFAULT_WIDTH * MOCK_DEFAULT_HEIGHT * 4) as usize
    );
}

#[test]
fn decoder_finish_drains_pending_frames() {
    let mut dec =
        DecoderSession::with_backend(mock_decoder_config(), BackendKind::Mock).unwrap();
    assert!(dec.finish().unwrap().is_empty());
    assert_eq!(dec.state(), SessionState::Draining);
    assert!(matches!(dec.finish(), Err(MfError::InvalidState(_))));
    dec.reset().unwrap();

    dec.feed(&h264_au(100, &[1])).unwrap();
    dec.feed(&h264_au(200, &[2])).unwrap();
    let frames = dec.finish().unwrap();
    assert_eq!(frames.len(), 2);
    assert_eq!(frames[0].pts_us, 100);
    assert_eq!(frames[1].pts_us, 200);
    assert_eq!(dec.state(), SessionState::Draining);
}

// ---------------------------------------------------------------------------
// Encoder session state machine (mock backend)
// ---------------------------------------------------------------------------

#[test]
fn encoder_state_machine_and_packets() {
    let config = EncoderConfig::new(Codec::H264, W, H)
        .with_gop_size(2)
        .with_frame_rate(30, 1);
    let mut enc = EncoderSession::with_backend(config.clone(), BackendKind::Mock).unwrap();
    assert_eq!(enc.state(), SessionState::Configured);
    assert_eq!(enc.backend(), BackendKind::Mock);
    assert_eq!(enc.config(), &config);
    assert!(enc.drain().unwrap().is_empty());

    // Frame 0: keyframe.
    enc.feed_frame(&solid_nv12_frame(W, H, 0, 40)).unwrap();
    assert_eq!(enc.state(), SessionState::Streaming);
    assert_eq!(enc.stats().units_in, 1);
    assert_eq!(enc.stats().bytes_in, (W * H * 3 / 2) as u64);
    let units = enc.drain().unwrap();
    assert_eq!(units.len(), 1);
    let unit = &units[0];
    assert_eq!(unit.codec, Codec::H264);
    assert_eq!(unit.pts_us, 0);
    assert_eq!(unit.duration_us, 33_333);
    assert!(unit.keyframe);
    assert_eq!(unit.data.len(), MOCK_ACCESS_UNIT_LEN);
    assert_eq!(&unit.data[..4], &MOCK_MAGIC);
    let (tag, keyframe, width, height, index, hash) =
        inspect_mock_access_unit(unit).unwrap();
    assert_eq!(tag, b'H');
    assert!(keyframe);
    assert_eq!((width, height), (W, H));
    assert_eq!(index, 0);
    assert_ne!(hash, 0);
    assert_eq!(enc.stats().units_out, 1);
    assert_eq!(enc.stats().bytes_out, MOCK_ACCESS_UNIT_LEN as u64);

    // Frames 1 and 2: P-frame then keyframe (gop = 2).
    enc.feed_frame(&solid_nv12_frame(W, H, 33_333, 41)).unwrap();
    enc.feed_frame(&solid_nv12_frame(W, H, 66_666, 42)).unwrap();
    let units = enc.drain().unwrap();
    assert_eq!(units.len(), 2);
    let (_, key1, _, _, idx1, hash1) = inspect_mock_access_unit(&units[0]).unwrap();
    let (_, key2, _, _, idx2, hash2) = inspect_mock_access_unit(&units[1]).unwrap();
    assert!(!key1);
    assert!(key2);
    assert_eq!((idx1, idx2), (1, 2));
    assert_ne!(hash1, hash2);
    assert_eq!(units[0].pts_us, 33_333);
    assert!(units.iter().all(|u| inspect_mock_access_unit(u).is_some()));
    assert!(inspect_mock_access_unit(&AccessUnit::new(Codec::H264, vec![0; 30], 0)).is_none());

    // Input validation.
    let wrong_size = solid_nv12_frame(32, 16, 99_999, 1);
    assert!(matches!(
        enc.feed_frame(&wrong_size),
        Err(MfError::InvalidInput(_))
    ));
    let rgba_frame = VideoFrame::rgba(W, H, 99_999, vec![0u8; (W * H * 4) as usize]).unwrap();
    assert!(matches!(
        enc.feed_frame(&rgba_frame),
        Err(MfError::InvalidInput(_))
    ));
    let malformed = VideoFrame {
        format: PixelFormat::Nv12,
        width: W,
        height: H,
        pts_us: 99_999,
        data: vec![0u8; 10],
    };
    assert!(matches!(
        enc.feed_frame(&malformed),
        Err(MfError::InvalidInput(_))
    ));
    let backwards = solid_nv12_frame(W, H, 10, 1);
    assert!(matches!(
        enc.feed_frame(&backwards),
        Err(MfError::InvalidInput(_))
    ));
    assert_eq!(enc.stats().units_in, 3);

    // Equal timestamps are allowed.
    enc.feed_frame(&solid_nv12_frame(W, H, 66_666, 43)).unwrap();
    assert_eq!(enc.stats().units_in, 4);

    // End of stream.
    enc.signal_eos().unwrap();
    assert_eq!(enc.state(), SessionState::Draining);
    assert!(matches!(
        enc.feed_frame(&solid_nv12_frame(W, H, 100_000, 1)),
        Err(MfError::InvalidState(_))
    ));
    assert!(matches!(enc.signal_eos(), Err(MfError::InvalidState(_))));
    assert!(enc.finish().is_err());
    // The fourth frame was still pending in the mock queue; draining flushes it.
    let pending = enc.drain().unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].pts_us, 66_666);
    assert_eq!(inspect_mock_access_unit(&pending[0]).unwrap().4, 3);
    assert!(enc.drain().unwrap().is_empty());

    // Reset restarts the frame index, keeping cumulative stats.
    enc.reset().unwrap();
    assert_eq!(enc.state(), SessionState::Configured);
    enc.feed_frame(&solid_nv12_frame(W, H, 0, 40)).unwrap();
    let units = enc.drain().unwrap();
    let (_, key, _, _, index, _) = inspect_mock_access_unit(&units[0]).unwrap();
    assert!(key);
    assert_eq!(index, 0);
    assert_eq!(enc.stats().units_in, 5);

    // Close is terminal.
    enc.close();
    assert_eq!(enc.state(), SessionState::Closed);
    enc.close();
    assert!(matches!(
        enc.feed_frame(&solid_nv12_frame(W, H, 1, 1)),
        Err(MfError::SessionClosed)
    ));
    assert!(matches!(enc.drain(), Err(MfError::SessionClosed)));
    assert!(matches!(enc.signal_eos(), Err(MfError::SessionClosed)));
    assert!(matches!(enc.finish(), Err(MfError::SessionClosed)));
    assert!(matches!(enc.reset(), Err(MfError::SessionClosed)));
}

#[test]
fn encoder_mock_is_deterministic() {
    let config = EncoderConfig::new(Codec::Hevc, 16, 16).with_gop_size(5);
    let mut first = EncoderSession::with_backend(config.clone(), BackendKind::Mock).unwrap();
    let mut second = EncoderSession::with_backend(config, BackendKind::Mock).unwrap();
    for index in 0..3i64 {
        let frame = solid_nv12_frame(16, 16, index * 33_333, 20 + index as u8);
        first.feed_frame(&frame).unwrap();
        second.feed_frame(&frame).unwrap();
    }
    let first_units = first.finish().unwrap();
    let second_units = second.finish().unwrap();
    assert_eq!(first_units, second_units);
    assert_eq!(first_units.len(), 3);
    assert!(first_units.iter().all(|u| u.codec == Codec::Hevc));
    assert_eq!(
        inspect_mock_access_unit(&first_units[0]).unwrap().0,
        b'E'
    );
}

#[test]
fn encoder_rgba_input_is_converted_to_nv12() {
    let rgba_data = solid_rgba(4, 4, [200, 100, 50, 255]);
    let frame = VideoFrame::rgba(4, 4, 10_000, rgba_data.clone()).unwrap();

    let rgba_config = EncoderConfig::new(Codec::Av1, 4, 4)
        .with_frame_rate(60, 1)
        .with_bitrate(500_000)
        .with_gop_size(10)
        .with_input_format(PixelFormat::Rgba);
    let mut rgba_enc =
        EncoderSession::with_backend(rgba_config, BackendKind::Mock).unwrap();
    rgba_enc.feed_frame(&frame).unwrap();
    let units = rgba_enc.drain().unwrap();
    assert_eq!(units.len(), 1);
    assert_eq!(units[0].codec, Codec::Av1);
    assert_eq!(units[0].pts_us, 10_000);
    assert_eq!(units[0].duration_us, 16_667);
    assert!(units[0].keyframe);
    assert_eq!(inspect_mock_access_unit(&units[0]).unwrap().0, b'V');

    // Feeding the equivalent pre-converted NV12 frame encodes identically.
    let nv12_data = rgba_to_nv12(&rgba_data, 4, 4).unwrap();
    assert_eq!(nv12_data.len(), 24);
    let nv12_frame = VideoFrame::nv12(4, 4, 10_000, nv12_data).unwrap();
    let nv12_config = EncoderConfig::new(Codec::Av1, 4, 4)
        .with_frame_rate(60, 1)
        .with_bitrate(500_000)
        .with_gop_size(10);
    let mut nv12_enc =
        EncoderSession::with_backend(nv12_config, BackendKind::Mock).unwrap();
    nv12_enc.feed_frame(&nv12_frame).unwrap();
    let nv12_units = nv12_enc.drain().unwrap();
    assert_eq!(units[0], nv12_units[0]);
}

#[test]
fn encoder_finish_and_reset_from_eos() {
    let config = EncoderConfig::new(Codec::H264, 8, 8).with_gop_size(1);
    let mut enc = EncoderSession::with_backend(config, BackendKind::Mock).unwrap();
    assert!(enc.finish().unwrap().is_empty());
    assert_eq!(enc.state(), SessionState::Draining);
    assert!(matches!(enc.finish(), Err(MfError::InvalidState(_))));
    enc.reset().unwrap();
    assert_eq!(enc.state(), SessionState::Configured);

    enc.feed_frame(&solid_nv12_frame(8, 8, 0, 16)).unwrap();
    let units = enc.finish().unwrap();
    assert_eq!(units.len(), 1);
    assert!(units[0].keyframe);
    // With gop = 1 every frame is a keyframe.
    enc.reset().unwrap();
    for i in 0..3i64 {
        enc.feed_frame(&solid_nv12_frame(8, 8, i * 33_333, 16)).unwrap();
    }
    let units = enc.finish().unwrap();
    assert_eq!(units.len(), 3);
    assert!(units.iter().all(|u| u.keyframe));
}

// ---------------------------------------------------------------------------
// Encode -> decode roundtrip on the mock backend
// ---------------------------------------------------------------------------

#[test]
fn mock_encode_decode_roundtrip() {
    let enc_config = EncoderConfig::new(Codec::H264, 32, 32)
        .with_gop_size(2)
        .with_input_format(PixelFormat::Rgba);
    let mut enc = EncoderSession::with_backend(enc_config, BackendKind::Mock).unwrap();
    let mut source_frames = Vec::new();
    for index in 0..4i64 {
        let color = [index as u8 * 60, 255 - index as u8 * 40, 90, 255];
        let frame = VideoFrame::rgba(32, 32, index * 40_000, solid_rgba(32, 32, color)).unwrap();
        enc.feed_frame(&frame).unwrap();
        source_frames.push(frame);
    }
    let units = enc.finish().unwrap();
    assert_eq!(units.len(), 4);
    assert_eq!(enc.stats().units_in, 4);
    assert_eq!(enc.stats().units_out, 4);
    assert!(units[0].keyframe && !units[1].keyframe && units[2].keyframe);

    let dec_config = DecoderConfig::new(Codec::H264)
        .with_size(32, 32)
        .with_output_format(PixelFormat::Rgba);
    let mut dec = DecoderSession::with_backend(dec_config, BackendKind::Mock).unwrap();
    for unit in &units {
        dec.feed(unit).unwrap();
    }
    let frames = dec.finish().unwrap();
    assert_eq!(frames.len(), 4);
    for (index, frame) in frames.iter().enumerate() {
        assert_eq!(frame.pts_us, source_frames[index].pts_us);
        assert_eq!(frame.format, PixelFormat::Rgba);
        assert_eq!((frame.width, frame.height), (32, 32));
        assert_eq!(frame.data.len(), source_frames[index].data.len());
        assert_ne!(frame.data, source_frames[index].data);
    }
    assert_ne!(frames[0].data, frames[1].data);
    assert_ne!(frames[1].data, frames[2].data);
    assert_eq!(dec.stats().units_in, 4);
    assert_eq!(dec.stats().units_out, 4);
    assert_eq!(dec.stats().bytes_in, enc.stats().bytes_out);

    // Decoding the same access units in a fresh session is reproducible.
    let mut dec2 = DecoderSession::with_backend(
        DecoderConfig::new(Codec::H264)
            .with_size(32, 32)
            .with_output_format(PixelFormat::Rgba),
        BackendKind::Mock,
    )
    .unwrap();
    for unit in &units {
        dec2.feed(unit).unwrap();
    }
    assert_eq!(dec2.finish().unwrap(), frames);
}
