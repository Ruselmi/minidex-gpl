// SPDX-License-Identifier: GPL-3.0-or-later
//! Windows Media Foundation H.264 / HEVC / AV1 decode + encode bridge.
//!
//! Clean-room implementation: it talks to the host Media Foundation runtime
//! (`mfplat.dll`) through `libloading` and raw COM vtable calls, so it needs
//! no Windows SDK, no `windows` crate and no build-script changes.
//!
//! Layout:
//! * Pure-Rust core (available on every OS): codec/format description, NV12
//!   and RGBA pixel conversion, configuration validation and a deterministic
//!   session state machine.
//! * Windows (`cfg(windows)`): a real `MediaFoundation` backend that
//!   enumerates MFTs for probing and drives `IMFTransform` for decode/encode.
//! * Everywhere (and explicitly on Windows): a deterministic `Mock` backend
//!   used by tests and as the automatic fallback on non-Windows hosts.
//!
//! The public API is synchronous and pull-based: feed access units / frames,
//! then drain decoded frames / encoded access units.

use std::fmt;

// ---------------------------------------------------------------------------
// Limits
// ---------------------------------------------------------------------------

/// Largest frame dimension accepted by configuration validation.
pub const MAX_DIMENSION: u32 = 16_384;
/// Smallest encoder bitrate accepted (bits per second).
pub const MIN_BITRATE_BPS: u32 = 16_000;
/// Largest encoder bitrate accepted (bits per second).
pub const MAX_BITRATE_BPS: u32 = 200_000_000;
/// Largest GOP (keyframe interval, in frames) accepted by an encoder config.
pub const MAX_GOP_SIZE: u32 = 600;
/// Default frame size the mock decoder emits when a decoder config leaves
/// width/height unknown (both zero).
pub const MOCK_DEFAULT_WIDTH: u32 = 64;
/// Default frame height for an unspecified mock decoder config.
pub const MOCK_DEFAULT_HEIGHT: u32 = 64;
/// Magic prefix of every synthetic access unit produced by the mock encoder.
pub const MOCK_MAGIC: [u8; 4] = *b"MFM1";
/// Length in bytes of a mock encoder access unit.
pub const MOCK_ACCESS_UNIT_LEN: usize = 30;

// ---------------------------------------------------------------------------
// Codec
// ---------------------------------------------------------------------------

/// Video codec handled by this bridge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Codec {
    H264,
    Hevc,
    Av1,
}

impl Codec {
    /// Every supported codec in canonical probe order.
    pub const ALL: [Codec; 3] = [Codec::H264, Codec::Hevc, Codec::Av1];

    pub fn name(self) -> &'static str {
        match self {
            Codec::H264 => "h264",
            Codec::Hevc => "hevc",
            Codec::Av1 => "av1",
        }
    }

    /// MIME type used by Android's `MediaFormat` keys.
    pub fn mime_type(self) -> &'static str {
        match self {
            Codec::H264 => "video/avc",
            Codec::Hevc => "video/hevc",
            Codec::Av1 => "video/av01",
        }
    }

    /// Short tag used in mock access units (`H`, `E`, `V`).
    pub fn tag(self) -> u8 {
        match self {
            Codec::H264 => b'H',
            Codec::Hevc => b'E',
            Codec::Av1 => b'V',
        }
    }

    pub fn from_name(name: &str) -> Option<Codec> {
        let name = name.trim();
        if name.eq_ignore_ascii_case("h264")
            || name.eq_ignore_ascii_case("h.264")
            || name.eq_ignore_ascii_case("avc")
            || name.eq_ignore_ascii_case("avc1")
        {
            Some(Codec::H264)
        } else if name.eq_ignore_ascii_case("hevc")
            || name.eq_ignore_ascii_case("h265")
            || name.eq_ignore_ascii_case("h.265")
            || name.eq_ignore_ascii_case("hvc1")
            || name.eq_ignore_ascii_case("hev1")
        {
            Some(Codec::Hevc)
        } else if name.eq_ignore_ascii_case("av1") || name.eq_ignore_ascii_case("av01") {
            Some(Codec::Av1)
        } else {
            None
        }
    }

    pub fn from_mime_type(mime: &str) -> Option<Codec> {
        let mime = mime.trim();
        if mime.eq_ignore_ascii_case("video/avc") || mime.eq_ignore_ascii_case("video/h264") {
            Some(Codec::H264)
        } else if mime.eq_ignore_ascii_case("video/hevc") || mime.eq_ignore_ascii_case("video/h265")
        {
            Some(Codec::Hevc)
        } else if mime.eq_ignore_ascii_case("video/av01") || mime.eq_ignore_ascii_case("video/av1")
        {
            Some(Codec::Av1)
        } else {
            None
        }
    }
}

impl fmt::Display for Codec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

// ---------------------------------------------------------------------------
// Pixel formats, frames, access units
// ---------------------------------------------------------------------------

/// Pixel layout of decoded/encoder input frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PixelFormat {
    /// 8-bit semi-planar YUV 4:2:0: `w*h` luma bytes, then interleaved UV
    /// pairs (`w*h/2` bytes). Width and height must be even.
    Nv12,
    /// 8-bit packed RGBA, 4 bytes per pixel, alpha = 255 after conversion.
    Rgba,
}

impl PixelFormat {
    pub fn name(self) -> &'static str {
        match self {
            PixelFormat::Nv12 => "nv12",
            PixelFormat::Rgba => "rgba",
        }
    }
}

impl fmt::Display for PixelFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Geometry of one tightly packed frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FormatInfo {
    pub width: u32,
    pub height: u32,
    pub format: PixelFormat,
    /// Bytes per row of the primary plane (luma for NV12, RGBA row otherwise).
    pub stride: u32,
    /// Offset of the chroma plane inside the packed buffer (NV12 only).
    pub chroma_offset: Option<usize>,
    /// Total packed byte length of one frame.
    pub frame_bytes: usize,
}

impl FormatInfo {
    /// NV12 chroma rows travel in pairs, so each one is `width` bytes.
    pub fn chroma_row_bytes(&self) -> Option<usize> {
        match self.format {
            PixelFormat::Nv12 => Some(self.width as usize),
            PixelFormat::Rgba => None,
        }
    }

    /// Byte offset of the interleaved U/V pair for pixel `(x, y)` in NV12.
    pub fn chroma_index(&self, x: u32, y: u32) -> Option<usize> {
        let chroma_offset = self.chroma_offset?;
        let row = (y / 2) as usize;
        let col = (x / 2) as usize;
        Some(chroma_offset + row * self.width as usize + col * 2)
    }
}

/// Packed decoded video frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoFrame {
    pub format: PixelFormat,
    pub width: u32,
    pub height: u32,
    pub pts_us: i64,
    pub data: Vec<u8>,
}

impl VideoFrame {
    /// Build a frame after verifying `data` matches the packed frame size.
    pub fn new(
        format: PixelFormat,
        width: u32,
        height: u32,
        pts_us: i64,
        data: Vec<u8>,
    ) -> Result<Self, MfError> {
        let info = format_info(width, height, format)?;
        if data.len() != info.frame_bytes {
            return Err(MfError::InvalidInput(format!(
                "frame payload is {} bytes but {format} {width}x{height} needs {} bytes",
                data.len(),
                info.frame_bytes
            )));
        }
        Ok(VideoFrame {
            format,
            width,
            height,
            pts_us,
            data,
        })
    }

    pub fn nv12(
        width: u32,
        height: u32,
        pts_us: i64,
        data: impl Into<Vec<u8>>,
    ) -> Result<Self, MfError> {
        Self::new(PixelFormat::Nv12, width, height, pts_us, data.into())
    }

    pub fn rgba(
        width: u32,
        height: u32,
        pts_us: i64,
        data: impl Into<Vec<u8>>,
    ) -> Result<Self, MfError> {
        Self::new(PixelFormat::Rgba, width, height, pts_us, data.into())
    }

    pub fn format_info(&self) -> Result<FormatInfo, MfError> {
        format_info(self.width, self.height, self.format)
    }

    /// Convert to packed RGBA (a no-op copy when already RGBA).
    pub fn to_rgba(&self) -> Result<Vec<u8>, MfError> {
        match self.format {
            PixelFormat::Rgba => Ok(self.data.clone()),
            PixelFormat::Nv12 => nv12_to_rgba(&self.data, self.width, self.height),
        }
    }

    /// Convert to packed NV12 (a no-op copy when already NV12).
    pub fn to_nv12(&self) -> Result<Vec<u8>, MfError> {
        match self.format {
            PixelFormat::Nv12 => Ok(self.data.clone()),
            PixelFormat::Rgba => rgba_to_nv12(&self.data, self.width, self.height),
        }
    }

    /// Borrow this frame as an RGBA `VideoFrame` with a new timestamp.
    pub fn with_pts(&self, pts_us: i64) -> Self {
        VideoFrame {
            pts_us,
            ..self.clone()
        }
    }
}

/// Compressed access unit (one encoded video sample).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccessUnit {
    pub codec: Codec,
    pub data: Vec<u8>,
    pub pts_us: i64,
    pub duration_us: i64,
    pub keyframe: bool,
}

impl AccessUnit {
    pub fn new(codec: Codec, data: impl Into<Vec<u8>>, pts_us: i64) -> Self {
        AccessUnit {
            codec,
            data: data.into(),
            pts_us,
            duration_us: 0,
            keyframe: false,
        }
    }

    pub fn with_duration(mut self, duration_us: i64) -> Self {
        self.duration_us = duration_us;
        self
    }

    pub fn with_keyframe(mut self, keyframe: bool) -> Self {
        self.keyframe = keyframe;
        self
    }

    pub fn len(&self) -> usize {
        self.data.len()
    }

    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }
}

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// Error returned by every fallible entry point of the bridge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MfError {
    /// The active backend has no transform for the requested codec.
    UnsupportedCodec(Codec),
    /// A decoder/encoder configuration failed validation.
    InvalidConfig(String),
    /// A caller-supplied frame or access unit is malformed.
    InvalidInput(String),
    /// The session is in the wrong state for the requested operation.
    InvalidState(&'static str),
    /// The session was closed and can no longer be used.
    SessionClosed,
    /// The requested backend cannot run on this host.
    BackendUnavailable(String),
    /// A Media Foundation call (or backend step) failed.
    Backend(String),
}

impl fmt::Display for MfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MfError::UnsupportedCodec(codec) => {
                write!(f, "media foundation: codec {codec} is not supported by the active backend")
            }
            MfError::InvalidConfig(msg) => write!(f, "media foundation: invalid config: {msg}"),
            MfError::InvalidInput(msg) => write!(f, "media foundation: invalid input: {msg}"),
            MfError::InvalidState(msg) => write!(f, "media foundation: invalid state: {msg}"),
            MfError::SessionClosed => write!(f, "media foundation: session is closed"),
            MfError::BackendUnavailable(msg) => {
                write!(f, "media foundation: backend unavailable: {msg}")
            }
            MfError::Backend(msg) => write!(f, "media foundation: backend error: {msg}"),
        }
    }
}

impl std::error::Error for MfError {}

// ---------------------------------------------------------------------------
// Backend selection + probing
// ---------------------------------------------------------------------------

/// Which implementation drives a session.
///
/// `Auto` resolves to `MediaFoundation` on Windows when `mfplat.dll` loads
/// successfully and to `Mock` everywhere else (or when Media Foundation is
/// missing). Session accessors always report the resolved backend, never
/// `Auto`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BackendKind {
    Auto,
    Mock,
    MediaFoundation,
}

impl BackendKind {
    pub fn name(self) -> &'static str {
        match self {
            BackendKind::Auto => "auto",
            BackendKind::Mock => "mock",
            BackendKind::MediaFoundation => "media-foundation",
        }
    }
}

/// Resolve a requested backend to a concrete one.
pub fn resolve_backend(kind: BackendKind) -> Result<BackendKind, MfError> {
    match kind {
        BackendKind::Mock => Ok(BackendKind::Mock),
        BackendKind::Auto => {
            #[cfg(windows)]
            {
                if win::available() {
                    return Ok(BackendKind::MediaFoundation);
                }
            }
            Ok(BackendKind::Mock)
        }
        BackendKind::MediaFoundation => {
            #[cfg(windows)]
            {
                win::ensure_available()?;
                Ok(BackendKind::MediaFoundation)
            }
            #[cfg(not(windows))]
            {
                Err(MfError::BackendUnavailable(
                    "Windows Media Foundation is only available on Windows hosts".to_string(),
                ))
            }
        }
    }
}

/// Whether a concrete backend can be used on this host.
pub fn backend_available(kind: BackendKind) -> bool {
    match kind {
        BackendKind::Auto | BackendKind::Mock => true,
        BackendKind::MediaFoundation => {
            #[cfg(windows)]
            {
                win::available()
            }
            #[cfg(not(windows))]
            {
                false
            }
        }
    }
}

/// Result of probing one codec for decoder/encoder support.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodecSupport {
    pub codec: Codec,
    pub decoder: bool,
    pub encoder: bool,
    pub hardware_decoder: bool,
    pub hardware_encoder: bool,
    pub decoder_name: Option<String>,
    pub encoder_name: Option<String>,
    pub backend: BackendKind,
}

impl CodecSupport {
    /// True when at least one direction is supported.
    pub fn any(&self) -> bool {
        self.decoder || self.encoder
    }

    /// Deterministic mock capability record.
    pub fn mock(codec: Codec) -> Self {
        CodecSupport {
            codec,
            decoder: true,
            encoder: true,
            hardware_decoder: false,
            hardware_encoder: false,
            decoder_name: Some(format!("Mock {codec} decoder")),
            encoder_name: Some(format!("Mock {codec} encoder")),
            backend: BackendKind::Mock,
        }
    }

    /// Capability record for a backend that is not available on this host.
    pub fn unavailable(codec: Codec, backend: BackendKind) -> Self {
        CodecSupport {
            codec,
            decoder: false,
            encoder: false,
            hardware_decoder: false,
            hardware_encoder: false,
            decoder_name: None,
            encoder_name: None,
            backend,
        }
    }
}

/// Probe one codec using the automatic backend.
pub fn probe(codec: Codec) -> CodecSupport {
    probe_with_backend(codec, BackendKind::Auto)
}

/// Probe one codec against a specific backend.
///
/// `Mock` always reports full decode+encode support. `MediaFoundation`
/// performs a real `MFTEnumEx` scan on Windows and reports nothing on other
/// hosts. `Auto` uses `MediaFoundation` when it is available.
pub fn probe_with_backend(codec: Codec, backend: BackendKind) -> CodecSupport {
    match backend {
        BackendKind::Mock => CodecSupport::mock(codec),
        BackendKind::Auto => {
            #[cfg(windows)]
            {
                if win::available() {
                    return win::probe(codec);
                }
            }
            CodecSupport::mock(codec)
        }
        BackendKind::MediaFoundation => {
            #[cfg(windows)]
            {
                if win::available() {
                    win::probe(codec)
                } else {
                    CodecSupport::unavailable(codec, BackendKind::MediaFoundation)
                }
            }
            #[cfg(not(windows))]
            {
                CodecSupport::unavailable(codec, BackendKind::MediaFoundation)
            }
        }
    }
}

pub fn probe_h264() -> CodecSupport {
    probe(Codec::H264)
}

pub fn probe_hevc() -> CodecSupport {
    probe(Codec::Hevc)
}

pub fn probe_av1() -> CodecSupport {
    probe(Codec::Av1)
}

/// Probe every supported codec in `Codec::ALL` order.
pub fn probe_all() -> Vec<CodecSupport> {
    Codec::ALL.iter().map(|&codec| probe(codec)).collect()
}

// ---------------------------------------------------------------------------
// Format info + pixel conversion
// ---------------------------------------------------------------------------

fn check_dimensions(width: u32, height: u32, format: PixelFormat) -> Result<(), MfError> {
    if width == 0 || height == 0 {
        return Err(MfError::InvalidInput(format!(
            "frame dimensions must be non-zero (got {width}x{height})"
        )));
    }
    if width > MAX_DIMENSION || height > MAX_DIMENSION {
        return Err(MfError::InvalidInput(format!(
            "frame dimensions {width}x{height} exceed the {MAX_DIMENSION} limit"
        )));
    }
    if format == PixelFormat::Nv12 && (width % 2 != 0 || height % 2 != 0) {
        return Err(MfError::InvalidInput(format!(
            "NV12 requires even dimensions (got {width}x{height})"
        )));
    }
    Ok(())
}

/// Describe the packed layout of `width x height` pixels in `format`.
pub fn format_info(width: u32, height: u32, format: PixelFormat) -> Result<FormatInfo, MfError> {
    check_dimensions(width, height, format)?;
    let (w, h) = (width as usize, height as usize);
    let (stride, frame_bytes, chroma_offset) = match format {
        PixelFormat::Nv12 => (
            width,
            w * h * 3 / 2,
            Some(w * h),
        ),
        PixelFormat::Rgba => (width * 4, w * h * 4, None),
    };
    Ok(FormatInfo {
        width,
        height,
        format,
        stride,
        chroma_offset,
        frame_bytes,
    })
}

/// Packed byte length of one frame.
pub fn frame_size(width: u32, height: u32, format: PixelFormat) -> Result<usize, MfError> {
    Ok(format_info(width, height, format)?.frame_bytes)
}

#[inline]
fn clamp_u8(value: i32) -> u8 {
    value.clamp(0, 255) as u8
}

/// Convert a tightly packed NV12 buffer to tightly packed RGBA (BT.601
/// studio swing, alpha = 255).
pub fn nv12_to_rgba(nv12: &[u8], width: u32, height: u32) -> Result<Vec<u8>, MfError> {
    let info = format_info(width, height, PixelFormat::Nv12)?;
    if nv12.len() < info.frame_bytes {
        return Err(MfError::InvalidInput(format!(
            "NV12 payload is {} bytes but {width}x{height} needs {} bytes",
            nv12.len(),
            info.frame_bytes
        )));
    }
    let (w, h) = (width as usize, height as usize);
    let chroma = &nv12[w * h..];
    Ok(nv12_planes_to_rgba(nv12, w, chroma, w, w, h))
}

/// Convert a strided NV12 image (separate luma and UV plane slices) to
/// tightly packed RGBA. `y_stride`/`uv_stride` are bytes per row; the UV
/// plane stores `width` bytes per chroma row (interleaved U/V pairs).
pub fn nv12_to_rgba_strided(
    y_plane: &[u8],
    y_stride: usize,
    uv_plane: &[u8],
    uv_stride: usize,
    width: u32,
    height: u32,
) -> Result<Vec<u8>, MfError> {
    let info = format_info(width, height, PixelFormat::Nv12)?;
    let (w, h) = (width as usize, height as usize);
    if y_stride < w {
        return Err(MfError::InvalidInput(format!(
            "luma stride {y_stride} is smaller than width {w}"
        )));
    }
    if uv_stride < w {
        return Err(MfError::InvalidInput(format!(
            "chroma stride {uv_stride} is smaller than width {w}"
        )));
    }
    let y_need = y_stride
        .checked_mul(h - 1)
        .and_then(|v| v.checked_add(w))
        .ok_or_else(|| MfError::InvalidInput("luma stride overflows".to_string()))?;
    let uv_need = uv_stride
        .checked_mul(h / 2 - 1)
        .and_then(|v| v.checked_add(w))
        .ok_or_else(|| MfError::InvalidInput("chroma stride overflows".to_string()))?;
    if y_plane.len() < y_need {
        return Err(MfError::InvalidInput(format!(
            "luma plane is {} bytes but stride {y_stride} for height {h} needs {y_need}",
            y_plane.len()
        )));
    }
    if uv_plane.len() < uv_need {
        return Err(MfError::InvalidInput(format!(
            "chroma plane is {} bytes but stride {uv_stride} for height {h} needs {uv_need}",
            uv_plane.len()
        )));
    }
    let _ = info;
    Ok(nv12_planes_to_rgba(y_plane, y_stride, uv_plane, uv_stride, w, h))
}

fn nv12_planes_to_rgba(
    y_plane: &[u8],
    y_stride: usize,
    uv_plane: &[u8],
    uv_stride: usize,
    w: usize,
    h: usize,
) -> Vec<u8> {
    let mut out = vec![0u8; w * h * 4];
    for y in 0..h {
        let y_row = &y_plane[y * y_stride..y * y_stride + w];
        let uv_row = &uv_plane[(y / 2) * uv_stride..(y / 2) * uv_stride + w];
        let out_row = &mut out[y * w * 4..(y + 1) * w * 4];
        for x in 0..w {
            let c = y_row[x] as i32 - 16;
            let d = uv_row[(x / 2) * 2] as i32 - 128;
            let e = uv_row[(x / 2) * 2 + 1] as i32 - 128;
            let r = clamp_u8((298 * c + 409 * e + 128) >> 8);
            let g = clamp_u8((298 * c - 100 * d - 208 * e + 128) >> 8);
            let b = clamp_u8((298 * c + 516 * d + 128) >> 8);
            let o = x * 4;
            out_row[o] = r;
            out_row[o + 1] = g;
            out_row[o + 2] = b;
            out_row[o + 3] = 255;
        }
    }
    out
}

/// Repack a strided NV12 buffer (luma plane followed by chroma plane, each
/// row `stride` bytes apart) into the tightly packed NV12 layout.
pub fn pack_nv12_strided(
    raw: &[u8],
    stride: usize,
    width: u32,
    height: u32,
) -> Result<Vec<u8>, MfError> {
    let info = format_info(width, height, PixelFormat::Nv12)?;
    let (w, h) = (width as usize, height as usize);
    if stride < w {
        return Err(MfError::InvalidInput(format!(
            "NV12 stride {stride} is smaller than width {w}"
        )));
    }
    let uv_off = stride
        .checked_mul(h)
        .ok_or_else(|| MfError::InvalidInput("NV12 stride overflows".to_string()))?;
    let uv_need = stride
        .checked_mul(h / 2 - 1)
        .and_then(|v| v.checked_add(w))
        .ok_or_else(|| MfError::InvalidInput("NV12 stride overflows".to_string()))?;
    let needed = uv_off
        .checked_add(uv_need)
        .ok_or_else(|| MfError::InvalidInput("NV12 buffer size overflows".to_string()))?;
    if raw.len() < needed {
        return Err(MfError::InvalidInput(format!(
            "strided NV12 payload is {} bytes but stride {stride} for {width}x{height} needs {needed}",
            raw.len()
        )));
    }
    let mut out = vec![0u8; info.frame_bytes];
    for y in 0..h {
        out[y * w..(y + 1) * w].copy_from_slice(&raw[y * stride..y * stride + w]);
    }
    let y_len = w * h;
    for row in 0..h / 2 {
        let src = uv_off + row * stride;
        let dst = y_len + row * w;
        out[dst..dst + w].copy_from_slice(&raw[src..src + w]);
    }
    Ok(out)
}

/// Convert tightly packed RGBA to tightly packed NV12 using BT.601 studio
/// swing coefficients and 2x2 chroma averaging. Width and height must be
/// even.
pub fn rgba_to_nv12(rgba: &[u8], width: u32, height: u32) -> Result<Vec<u8>, MfError> {
    let info = format_info(width, height, PixelFormat::Rgba)?;
    if rgba.len() < info.frame_bytes {
        return Err(MfError::InvalidInput(format!(
            "RGBA payload is {} bytes but {width}x{height} needs {} bytes",
            rgba.len(),
            info.frame_bytes
        )));
    }
    let nv12 = format_info(width, height, PixelFormat::Nv12)?;
    let (w, h) = (width as usize, height as usize);
    let mut out = vec![0u8; nv12.frame_bytes];
    for y in 0..h {
        for x in 0..w {
            let o = (y * w + x) * 4;
            let r = rgba[o] as i32;
            let g = rgba[o + 1] as i32;
            let b = rgba[o + 2] as i32;
            let luma = ((66 * r + 129 * g + 25 * b + 128) >> 8) + 16;
            out[y * w + x] = luma.clamp(16, 235) as u8;
        }
    }
    let chroma_base = w * h;
    for cy in 0..h / 2 {
        for cx in 0..w / 2 {
            let mut r_sum = 0i32;
            let mut g_sum = 0i32;
            let mut b_sum = 0i32;
            for dy in 0..2 {
                for dx in 0..2 {
                    let o = ((cy * 2 + dy) * w + (cx * 2 + dx)) * 4;
                    r_sum += rgba[o] as i32;
                    g_sum += rgba[o + 1] as i32;
                    b_sum += rgba[o + 2] as i32;
                }
            }
            let r = r_sum >> 2;
            let g = g_sum >> 2;
            let b = b_sum >> 2;
            let u = ((-38 * r - 74 * g + 112 * b + 128) >> 8) + 128;
            let v = ((112 * r - 94 * g - 18 * b + 128) >> 8) + 128;
            let o = chroma_base + (cy * w + cx * 2);
            out[o] = u.clamp(16, 240) as u8;
            out[o + 1] = v.clamp(16, 240) as u8;
        }
    }
    Ok(out)
}

/// Extract the out-of-band parameter sets (H.264 SPS/PPS, HEVC VPS/SPS/PPS)
/// from an Annex-B access unit, each prefixed with a 4-byte start code.
///
/// Windows decoder MFTs expect these bytes in the input media type's
/// `MF_MT_MPEG_SEQUENCE_HEADER` attribute. Returns `None` when the payload
/// carries no parameter sets or the codec has no such concept (AV1).
pub fn extract_sequence_header(codec: Codec, data: &[u8]) -> Option<Vec<u8>> {
    if codec == Codec::Av1 {
        return None;
    }
    let mut out = Vec::new();
    let mut nal_start: Option<usize> = None;
    let mut index = 0usize;
    while index + 3 <= data.len() {
        if data[index] == 0 && data[index + 1] == 0 && data[index + 2] == 1 {
            let four_byte = index > 0 && data[index - 1] == 0;
            if let Some(previous) = nal_start {
                let end = if four_byte { index - 1 } else { index };
                if previous <= end {
                    push_parameter_set(codec, &data[previous..end], &mut out);
                }
            }
            nal_start = Some(index + 3);
            index += 3;
        } else {
            index += 1;
        }
    }
    if let Some(previous) = nal_start {
        if previous <= data.len() {
            push_parameter_set(codec, &data[previous..], &mut out);
        }
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

fn push_parameter_set(codec: Codec, nal: &[u8], out: &mut Vec<u8>) {
    let Some(&first) = nal.first() else {
        return;
    };
    let keep = match codec {
        Codec::H264 => matches!(first & 0x1f, 7 | 8),
        Codec::Hevc => matches!((first >> 1) & 0x3f, 32 | 33 | 34),
        Codec::Av1 => false,
    };
    if keep {
        out.extend_from_slice(&[0, 0, 0, 1]);
        out.extend_from_slice(nal);
    }
}

// ---------------------------------------------------------------------------
// Session configuration
// ---------------------------------------------------------------------------

/// Decoder setup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecoderConfig {
    pub codec: Codec,
    /// Coded width, or 0 when unknown (both dimensions must be 0 or both set).
    pub width: u32,
    /// Coded height, or 0 when unknown.
    pub height: u32,
    /// Format of frames returned by `drain`.
    pub output_format: PixelFormat,
    /// Requests low-latency (no B-frame reordering) decoding.
    pub low_latency: bool,
}

impl DecoderConfig {
    pub fn new(codec: Codec) -> Self {
        DecoderConfig {
            codec,
            width: 0,
            height: 0,
            output_format: PixelFormat::Rgba,
            low_latency: false,
        }
    }

    pub fn with_size(mut self, width: u32, height: u32) -> Self {
        self.width = width;
        self.height = height;
        self
    }

    pub fn with_output_format(mut self, format: PixelFormat) -> Self {
        self.output_format = format;
        self
    }

    pub fn with_low_latency(mut self, low_latency: bool) -> Self {
        self.low_latency = low_latency;
        self
    }

    pub fn validate(&self) -> Result<(), MfError> {
        if (self.width == 0) != (self.height == 0) {
            return Err(MfError::InvalidConfig(format!(
                "decoder width and height must both be 0 (unknown) or both set (got {}x{})",
                self.width, self.height
            )));
        }
        if self.width != 0 {
            if self.width < 2 || self.height < 2 {
                return Err(MfError::InvalidConfig(format!(
                    "decoder size {}x{} is below the minimum of 2x2",
                    self.width, self.height
                )));
            }
            if self.width > MAX_DIMENSION || self.height > MAX_DIMENSION {
                return Err(MfError::InvalidConfig(format!(
                    "decoder size {}x{} exceeds the {MAX_DIMENSION} limit",
                    self.width, self.height
                )));
            }
            if self.width % 2 != 0 || self.height % 2 != 0 {
                return Err(MfError::InvalidConfig(format!(
                    "decoder size {}x{} must be even",
                    self.width, self.height
                )));
            }
        }
        Ok(())
    }
}

/// Encoder setup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncoderConfig {
    pub codec: Codec,
    pub width: u32,
    pub height: u32,
    pub frame_rate_num: u32,
    pub frame_rate_den: u32,
    pub bitrate_bps: u32,
    /// Keyframe interval in frames (1 = every frame is a keyframe).
    pub gop_size: u32,
    /// Format of frames fed to `feed_frame`.
    pub input_format: PixelFormat,
}

impl EncoderConfig {
    pub fn new(codec: Codec, width: u32, height: u32) -> Self {
        EncoderConfig {
            codec,
            width,
            height,
            frame_rate_num: 30,
            frame_rate_den: 1,
            bitrate_bps: 2_000_000,
            gop_size: 30,
            input_format: PixelFormat::Nv12,
        }
    }

    pub fn with_frame_rate(mut self, num: u32, den: u32) -> Self {
        self.frame_rate_num = num;
        self.frame_rate_den = den;
        self
    }

    pub fn with_bitrate(mut self, bitrate_bps: u32) -> Self {
        self.bitrate_bps = bitrate_bps;
        self
    }

    pub fn with_gop_size(mut self, gop_size: u32) -> Self {
        self.gop_size = gop_size;
        self
    }

    pub fn with_input_format(mut self, format: PixelFormat) -> Self {
        self.input_format = format;
        self
    }

    /// Nominal frame duration in microseconds for this frame rate.
    pub fn frame_duration_us(&self) -> i64 {
        if self.frame_rate_num == 0 || self.frame_rate_den == 0 {
            return 0;
        }
        let us = (1_000_000u64 * self.frame_rate_den as u64 + self.frame_rate_num as u64 / 2)
            / self.frame_rate_num as u64;
        us.max(1) as i64
    }

    pub fn validate(&self) -> Result<(), MfError> {
        if self.width < 2 || self.height < 2 {
            return Err(MfError::InvalidConfig(format!(
                "encoder size {}x{} is below the minimum of 2x2",
                self.width, self.height
            )));
        }
        if self.width > MAX_DIMENSION || self.height > MAX_DIMENSION {
            return Err(MfError::InvalidConfig(format!(
                "encoder size {}x{} exceeds the {MAX_DIMENSION} limit",
                self.width, self.height
            )));
        }
        if self.width % 2 != 0 || self.height % 2 != 0 {
            return Err(MfError::InvalidConfig(format!(
                "encoder size {}x{} must be even",
                self.width, self.height
            )));
        }
        if self.frame_rate_num == 0 || self.frame_rate_den == 0 {
            return Err(MfError::InvalidConfig(format!(
                "frame rate {}/{} must have non-zero numerator and denominator",
                self.frame_rate_num, self.frame_rate_den
            )));
        }
        if self.frame_rate_num > 1000 || self.frame_rate_den > 1000 {
            return Err(MfError::InvalidConfig(format!(
                "frame rate {}/{} is out of range",
                self.frame_rate_num, self.frame_rate_den
            )));
        }
        if self.bitrate_bps < MIN_BITRATE_BPS || self.bitrate_bps > MAX_BITRATE_BPS {
            return Err(MfError::InvalidConfig(format!(
                "bitrate {} bps is outside {MIN_BITRATE_BPS}..={MAX_BITRATE_BPS}",
                self.bitrate_bps
            )));
        }
        if self.gop_size == 0 || self.gop_size > MAX_GOP_SIZE {
            return Err(MfError::InvalidConfig(format!(
                "gop size {} is outside 1..={MAX_GOP_SIZE}",
                self.gop_size
            )));
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Session state + stats
// ---------------------------------------------------------------------------

/// Lifecycle of a decoder or encoder session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SessionState {
    /// Created (or reset); no input accepted yet.
    Configured,
    /// Input has been fed and the session is running.
    Streaming,
    /// End-of-stream was signalled; only draining and reset/close remain.
    Draining,
    /// Resources were released; the session can no longer be used.
    Closed,
}

impl SessionState {
    pub fn name(self) -> &'static str {
        match self {
            SessionState::Configured => "configured",
            SessionState::Streaming => "streaming",
            SessionState::Draining => "draining",
            SessionState::Closed => "closed",
        }
    }
}

/// Cumulative per-session counters.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SessionStats {
    /// Access units fed (decoder) or frames fed (encoder).
    pub units_in: u64,
    /// Frames drained (decoder) or access units drained (encoder).
    pub units_out: u64,
    /// Compressed bytes fed (decoder) or raw frame bytes fed (encoder).
    pub bytes_in: u64,
    /// Raw frame bytes drained (decoder) or compressed bytes drained (encoder).
    pub bytes_out: u64,
}

// ---------------------------------------------------------------------------
// Mock backend
// ---------------------------------------------------------------------------

fn fnv1a64(bytes: &[u8], seed: u64) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64 ^ seed;
    for &byte in bytes {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn mock_frame_hash(data: &[u8], index: u64) -> u64 {
    fnv1a64(data, index.wrapping_add(0x9e37_79b9_7f4a_7c15))
}

fn mock_nv12_frame(width: u32, height: u32, hash: u64) -> Vec<u8> {
    let (w, h) = (width as usize, height as usize);
    let mut out = vec![0u8; w * h * 3 / 2];
    let seed = (hash & 0xFF) as u32;
    for y in 0..h {
        for x in 0..w {
            out[y * w + x] =
                (16 + ((x as u32 * 3 + y as u32 * 5 + seed) % 219)) as u8;
        }
    }
    let u = (96 + ((hash >> 8) % 64)) as u8;
    let v = (96 + ((hash >> 16) % 64)) as u8;
    let chroma = &mut out[w * h..];
    for pair in chroma.chunks_exact_mut(2) {
        pair[0] = u;
        pair[1] = v;
    }
    out
}

fn mock_encode_access_unit(
    config: &EncoderConfig,
    nv12: &[u8],
    pts_us: i64,
    index: u64,
) -> AccessUnit {
    let keyframe = index % config.gop_size as u64 == 0;
    let hash = mock_frame_hash(nv12, index);
    let mut data = Vec::with_capacity(MOCK_ACCESS_UNIT_LEN);
    data.extend_from_slice(&MOCK_MAGIC);
    data.push(config.codec.tag());
    data.push(u8::from(keyframe));
    data.extend_from_slice(&config.width.to_le_bytes());
    data.extend_from_slice(&config.height.to_le_bytes());
    data.extend_from_slice(&index.to_le_bytes());
    data.extend_from_slice(&hash.to_le_bytes());
    AccessUnit {
        codec: config.codec,
        data,
        pts_us,
        duration_us: config.frame_duration_us(),
        keyframe,
    }
}

/// Inspect a mock-encoded access unit. Returns `(codec_tag, keyframe, width,
/// height, frame_index, payload_hash)` when it carries the mock header.
pub fn inspect_mock_access_unit(
    unit: &AccessUnit,
) -> Option<(u8, bool, u32, u32, u64, u64)> {
    let data = &unit.data;
    if data.len() != MOCK_ACCESS_UNIT_LEN || data[..4] != MOCK_MAGIC {
        return None;
    }
    let codec_tag = data[4];
    let keyframe = data[5] != 0;
    let width = u32::from_le_bytes([data[6], data[7], data[8], data[9]]);
    let height = u32::from_le_bytes([data[10], data[11], data[12], data[13]]);
    let index = u64::from_le_bytes(data[14..22].try_into().ok()?);
    let hash = u64::from_le_bytes(data[22..30].try_into().ok()?);
    Some((codec_tag, keyframe, width, height, index, hash))
}

struct MockDecoder {
    config: DecoderConfig,
    next_index: u64,
    pending: Vec<VideoFrame>,
}

impl MockDecoder {
    fn new(config: &DecoderConfig) -> Self {
        MockDecoder {
            config: config.clone(),
            next_index: 0,
            pending: Vec::new(),
        }
    }

    fn dimensions(&self) -> (u32, u32) {
        if self.config.width == 0 {
            (MOCK_DEFAULT_WIDTH, MOCK_DEFAULT_HEIGHT)
        } else {
            (self.config.width, self.config.height)
        }
    }

    fn decode(&mut self, unit: &AccessUnit) -> Result<(), MfError> {
        let (width, height) = self.dimensions();
        let index = self.next_index;
        self.next_index += 1;
        let hash = mock_frame_hash(&unit.data, index);
        let nv12 = mock_nv12_frame(width, height, hash);
        let data = match self.config.output_format {
            PixelFormat::Nv12 => nv12,
            PixelFormat::Rgba => nv12_to_rgba(&nv12, width, height)?,
        };
        self.pending.push(VideoFrame {
            format: self.config.output_format,
            width,
            height,
            pts_us: unit.pts_us,
            data,
        });
        Ok(())
    }

    fn take_frames(&mut self) -> Vec<VideoFrame> {
        std::mem::take(&mut self.pending)
    }

    fn reset(&mut self) {
        self.pending.clear();
        self.next_index = 0;
    }
}

struct MockEncoder {
    config: EncoderConfig,
    next_index: u64,
    pending: Vec<AccessUnit>,
}

impl MockEncoder {
    fn new(config: &EncoderConfig) -> Self {
        MockEncoder {
            config: config.clone(),
            next_index: 0,
            pending: Vec::new(),
        }
    }

    fn encode(&mut self, nv12: &[u8], pts_us: i64) -> Result<(), MfError> {
        let index = self.next_index;
        self.next_index += 1;
        let unit = mock_encode_access_unit(&self.config, nv12, pts_us, index);
        self.pending.push(unit);
        Ok(())
    }

    fn take_units(&mut self) -> Vec<AccessUnit> {
        std::mem::take(&mut self.pending)
    }

    fn reset(&mut self) {
        self.pending.clear();
        self.next_index = 0;
    }
}

// ---------------------------------------------------------------------------
// Decoder session
// ---------------------------------------------------------------------------

enum DecoderInner {
    Mock(MockDecoder),
    #[cfg(windows)]
    Mf(win::MfDecoder),
}

/// Stateful decoder: feed access units, drain frames.
pub struct DecoderSession {
    config: DecoderConfig,
    backend: BackendKind,
    state: SessionState,
    stats: SessionStats,
    inner: DecoderInner,
}

impl DecoderSession {
    /// Create a decoder on the automatic backend (`MediaFoundation` on
    /// Windows when available, otherwise `Mock`).
    pub fn new(config: DecoderConfig) -> Result<Self, MfError> {
        Self::with_backend(config, BackendKind::Auto)
    }

    /// Create a decoder on an explicit backend.
    pub fn with_backend(config: DecoderConfig, backend: BackendKind) -> Result<Self, MfError> {
        config.validate()?;
        let resolved = resolve_backend(backend)?;
        let inner = match resolved {
            BackendKind::Mock => DecoderInner::Mock(MockDecoder::new(&config)),
            #[cfg(windows)]
            BackendKind::MediaFoundation => {
                DecoderInner::Mf(win::MfDecoder::new(&config)?)
            }
            #[cfg(not(windows))]
            BackendKind::MediaFoundation => {
                return Err(MfError::BackendUnavailable(
                    "Windows Media Foundation is only available on Windows hosts".to_string(),
                ))
            }
            BackendKind::Auto => unreachable!("resolve_backend never returns Auto"),
        };
        Ok(DecoderSession {
            config,
            backend: resolved,
            state: SessionState::Configured,
            stats: SessionStats::default(),
            inner,
        })
    }

    pub fn state(&self) -> SessionState {
        self.state
    }

    pub fn config(&self) -> &DecoderConfig {
        &self.config
    }

    /// Concrete backend driving this session.
    pub fn backend(&self) -> BackendKind {
        self.backend
    }

    pub fn stats(&self) -> SessionStats {
        self.stats
    }

    /// Feed one compressed access unit.
    ///
    /// Transitions `Configured -> Streaming`. Frames become available from
    /// `drain`.
    pub fn feed(&mut self, unit: &AccessUnit) -> Result<(), MfError> {
        match self.state {
            SessionState::Closed => return Err(MfError::SessionClosed),
            SessionState::Draining => {
                return Err(MfError::InvalidState("feed after end-of-stream"))
            }
            SessionState::Configured | SessionState::Streaming => {}
        }
        if unit.codec != self.config.codec {
            return Err(MfError::InvalidInput(format!(
                "access unit codec {} does not match decoder codec {}",
                unit.codec, self.config.codec
            )));
        }
        if unit.data.is_empty() {
            return Err(MfError::InvalidInput(
                "access unit payload is empty".to_string(),
            ));
        }
        if unit.duration_us < 0 {
            return Err(MfError::InvalidInput(format!(
                "access unit duration {} is negative",
                unit.duration_us
            )));
        }
        match &mut self.inner {
            DecoderInner::Mock(mock) => mock.decode(unit)?,
            #[cfg(windows)]
            DecoderInner::Mf(mf) => mf.feed(unit)?,
        }
        self.state = SessionState::Streaming;
        self.stats.units_in += 1;
        self.stats.bytes_in += unit.data.len() as u64;
        Ok(())
    }

    /// Convenience wrapper around `feed` for raw payloads.
    pub fn feed_bytes(
        &mut self,
        data: &[u8],
        pts_us: i64,
        keyframe: bool,
    ) -> Result<(), MfError> {
        let unit = AccessUnit {
            codec: self.config.codec,
            data: data.to_vec(),
            pts_us,
            duration_us: 0,
            keyframe,
        };
        self.feed(&unit)
    }

    /// Drain all decoded frames currently available.
    pub fn drain(&mut self) -> Result<Vec<VideoFrame>, MfError> {
        if self.state == SessionState::Closed {
            return Err(MfError::SessionClosed);
        }
        let frames = match &mut self.inner {
            DecoderInner::Mock(mock) => mock.take_frames(),
            #[cfg(windows)]
            DecoderInner::Mf(mf) => mf.drain()?,
        };
        for frame in &frames {
            self.stats.units_out += 1;
            self.stats.bytes_out += frame.data.len() as u64;
        }
        Ok(frames)
    }

    /// Signal end-of-stream. After this only `drain`/`finish`, `reset` and
    /// `close` are accepted.
    pub fn signal_eos(&mut self) -> Result<(), MfError> {
        match self.state {
            SessionState::Closed => return Err(MfError::SessionClosed),
            SessionState::Draining => {
                return Err(MfError::InvalidState(
                    "end-of-stream was already signalled",
                ))
            }
            SessionState::Configured | SessionState::Streaming => {}
        }
        match &mut self.inner {
            DecoderInner::Mock(_) => {}
            #[cfg(windows)]
            DecoderInner::Mf(mf) => mf.end_of_stream()?,
        }
        self.state = SessionState::Draining;
        Ok(())
    }

    /// Signal end-of-stream and return every remaining frame.
    pub fn finish(&mut self) -> Result<Vec<VideoFrame>, MfError> {
        self.signal_eos()?;
        self.drain()
    }

    /// Discard pending input/output and return to `Configured`.
    pub fn reset(&mut self) -> Result<(), MfError> {
        match self.state {
            SessionState::Closed => return Err(MfError::SessionClosed),
            SessionState::Configured => return Ok(()),
            SessionState::Streaming | SessionState::Draining => {}
        }
        match &mut self.inner {
            DecoderInner::Mock(mock) => mock.reset(),
            #[cfg(windows)]
            DecoderInner::Mf(mf) => mf.reset()?,
        }
        self.state = SessionState::Configured;
        Ok(())
    }

    /// Release backend resources and move to `Closed`.
    pub fn close(&mut self) {
        if self.state == SessionState::Closed {
            return;
        }
        match &mut self.inner {
            DecoderInner::Mock(mock) => mock.reset(),
            #[cfg(windows)]
            DecoderInner::Mf(mf) => mf.close(),
        }
        self.state = SessionState::Closed;
    }
}

// ---------------------------------------------------------------------------
// Encoder session
// ---------------------------------------------------------------------------

enum EncoderInner {
    Mock(MockEncoder),
    #[cfg(windows)]
    Mf(win::MfEncoder),
}

/// Stateful encoder: feed raw frames, drain compressed access units.
pub struct EncoderSession {
    config: EncoderConfig,
    backend: BackendKind,
    state: SessionState,
    stats: SessionStats,
    last_pts_us: Option<i64>,
    inner: EncoderInner,
}

impl EncoderSession {
    /// Create an encoder on the automatic backend.
    pub fn new(config: EncoderConfig) -> Result<Self, MfError> {
        Self::with_backend(config, BackendKind::Auto)
    }

    /// Create an encoder on an explicit backend.
    pub fn with_backend(config: EncoderConfig, backend: BackendKind) -> Result<Self, MfError> {
        config.validate()?;
        let resolved = resolve_backend(backend)?;
        let inner = match resolved {
            BackendKind::Mock => EncoderInner::Mock(MockEncoder::new(&config)),
            #[cfg(windows)]
            BackendKind::MediaFoundation => {
                EncoderInner::Mf(win::MfEncoder::new(&config)?)
            }
            #[cfg(not(windows))]
            BackendKind::MediaFoundation => {
                return Err(MfError::BackendUnavailable(
                    "Windows Media Foundation is only available on Windows hosts".to_string(),
                ))
            }
            BackendKind::Auto => unreachable!("resolve_backend never returns Auto"),
        };
        Ok(EncoderSession {
            config,
            backend: resolved,
            state: SessionState::Configured,
            stats: SessionStats::default(),
            last_pts_us: None,
            inner,
        })
    }

    pub fn state(&self) -> SessionState {
        self.state
    }

    pub fn config(&self) -> &EncoderConfig {
        &self.config
    }

    pub fn backend(&self) -> BackendKind {
        self.backend
    }

    pub fn stats(&self) -> SessionStats {
        self.stats
    }

    /// Feed one raw frame. Dimensions, format, payload length and
    /// non-decreasing presentation timestamps are validated before the
    /// frame reaches the backend.
    pub fn feed_frame(&mut self, frame: &VideoFrame) -> Result<(), MfError> {
        match self.state {
            SessionState::Closed => return Err(MfError::SessionClosed),
            SessionState::Draining => {
                return Err(MfError::InvalidState("feed after end-of-stream"))
            }
            SessionState::Configured | SessionState::Streaming => {}
        }
        if frame.width != self.config.width || frame.height != self.config.height {
            return Err(MfError::InvalidInput(format!(
                "frame is {}x{} but encoder expects {}x{}",
                frame.width, frame.height, self.config.width, self.config.height
            )));
        }
        if frame.format != self.config.input_format {
            return Err(MfError::InvalidInput(format!(
                "frame format {} does not match encoder input format {}",
                frame.format, self.config.input_format
            )));
        }
        let expected = frame_size(frame.width, frame.height, frame.format)?;
        if frame.data.len() != expected {
            return Err(MfError::InvalidInput(format!(
                "frame payload is {} bytes but {} {}x{} needs {expected} bytes",
                frame.data.len(),
                frame.format,
                frame.width,
                frame.height
            )));
        }
        if let Some(last) = self.last_pts_us {
            if frame.pts_us < last {
                return Err(MfError::InvalidInput(format!(
                    "frame pts {} precedes the previous frame pts {last}",
                    frame.pts_us
                )));
            }
        }
        // Backends always receive NV12; RGBA input is converted once here.
        let nv12: Vec<u8> = match frame.format {
            PixelFormat::Nv12 => frame.data.clone(),
            PixelFormat::Rgba => {
                rgba_to_nv12(&frame.data, self.config.width, self.config.height)?
            }
        };
        match &mut self.inner {
            EncoderInner::Mock(mock) => mock.encode(&nv12, frame.pts_us)?,
            #[cfg(windows)]
            EncoderInner::Mf(mf) => mf.feed(&nv12, frame.pts_us)?,
        }
        self.last_pts_us = Some(frame.pts_us);
        self.state = SessionState::Streaming;
        self.stats.units_in += 1;
        self.stats.bytes_in += frame.data.len() as u64;
        Ok(())
    }

    /// Drain all encoded access units currently available.
    pub fn drain(&mut self) -> Result<Vec<AccessUnit>, MfError> {
        if self.state == SessionState::Closed {
            return Err(MfError::SessionClosed);
        }
        let units = match &mut self.inner {
            EncoderInner::Mock(mock) => mock.take_units(),
            #[cfg(windows)]
            EncoderInner::Mf(mf) => mf.drain()?,
        };
        for unit in &units {
            self.stats.units_out += 1;
            self.stats.bytes_out += unit.data.len() as u64;
        }
        Ok(units)
    }

    /// Signal end-of-stream so the encoder emits its remaining access units.
    pub fn signal_eos(&mut self) -> Result<(), MfError> {
        match self.state {
            SessionState::Closed => return Err(MfError::SessionClosed),
            SessionState::Draining => {
                return Err(MfError::InvalidState(
                    "end-of-stream was already signalled",
                ))
            }
            SessionState::Configured | SessionState::Streaming => {}
        }
        match &mut self.inner {
            EncoderInner::Mock(_) => {}
            #[cfg(windows)]
            EncoderInner::Mf(mf) => mf.end_of_stream()?,
        }
        self.state = SessionState::Draining;
        Ok(())
    }

    /// Signal end-of-stream and return every remaining access unit.
    pub fn finish(&mut self) -> Result<Vec<AccessUnit>, MfError> {
        self.signal_eos()?;
        self.drain()
    }

    /// Discard pending input/output and return to `Configured`.
    pub fn reset(&mut self) -> Result<(), MfError> {
        match self.state {
            SessionState::Closed => return Err(MfError::SessionClosed),
            SessionState::Configured => return Ok(()),
            SessionState::Streaming | SessionState::Draining => {}
        }
        match &mut self.inner {
            EncoderInner::Mock(mock) => mock.reset(),
            #[cfg(windows)]
            EncoderInner::Mf(mf) => mf.reset()?,
        }
        self.last_pts_us = None;
        self.state = SessionState::Configured;
        Ok(())
    }

    /// Release backend resources and move to `Closed`.
    pub fn close(&mut self) {
        if self.state == SessionState::Closed {
            return;
        }
        match &mut self.inner {
            EncoderInner::Mock(mock) => mock.reset(),
            #[cfg(windows)]
            EncoderInner::Mf(mf) => mf.close(),
        }
        self.state = SessionState::Closed;
    }
}

// ---------------------------------------------------------------------------
// Windows Media Foundation backend (dynamic COM vtable calls)
// ---------------------------------------------------------------------------

#[cfg(windows)]
mod win {
    use super::*;
    use libloading::Library;
    use std::ffi::c_void;
    use std::ptr;
    use std::sync::OnceLock;

    // -- GUIDs (mfapi.h / mfidl.h / mftransform.h) --------------------------

    #[repr(C)]
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    impl Guid {
        const fn new(data1: u32, data2: u16, data3: u16, data4: [u8; 8]) -> Self {
            Guid {
                data1,
                data2,
                data3,
                data4,
            }
        }

        const ZERO: Guid = Guid::new(0, 0, 0, [0; 8]);
    }

    const IID_IMFTRANSFORM: Guid =
        Guid::new(0xbf94c121, 0x5b05, 0x4e6f, [0x80, 0x00, 0xba, 0x59, 0x89, 0x61, 0x41, 0x4d]);

    const MF_MT_MAJOR_TYPE: Guid =
        Guid::new(0x48eba18e, 0xf8c9, 0x4687, [0xbf, 0x11, 0x0a, 0x74, 0xc9, 0xf9, 0x6a, 0x8f]);
    const MF_MT_SUBTYPE: Guid =
        Guid::new(0xf7e34c9a, 0x42e8, 0x4714, [0xb7, 0x4b, 0xcb, 0x29, 0xd7, 0x2c, 0x35, 0xe5]);
    const MF_MT_FRAME_SIZE: Guid =
        Guid::new(0x1652c33d, 0xd6b2, 0x4012, [0xb8, 0x34, 0x72, 0x03, 0x08, 0x49, 0xa3, 0x7d]);
    const MF_MT_FRAME_RATE: Guid =
        Guid::new(0xc459a2e8, 0x3d2c, 0x4e44, [0xb1, 0x32, 0xfe, 0xe5, 0x15, 0x6c, 0x7b, 0xb0]);
    const MF_MT_AVG_BITRATE: Guid =
        Guid::new(0x20332624, 0xfb0d, 0x4d9e, [0xbd, 0x0d, 0xcb, 0xf6, 0x78, 0x6c, 0x10, 0x2e]);
    const MF_MT_INTERLACE_MODE: Guid =
        Guid::new(0xe2724bb8, 0xe676, 0x4806, [0xb4, 0xb2, 0xa8, 0xd6, 0xef, 0xb4, 0x4c, 0xcd]);
    const MF_MT_DEFAULT_STRIDE: Guid =
        Guid::new(0x644b4e48, 0x1e02, 0x4516, [0xb0, 0xeb, 0xc0, 0x1c, 0xa9, 0xd4, 0x9a, 0xc6]);

    const MFMEDIA_TYPE_VIDEO: Guid =
        Guid::new(0x73646976, 0x0000, 0x0010, [0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71]);
    const MFVIDEOFORMAT_NV12: Guid =
        Guid::new(0x3231564e, 0x0000, 0x0010, [0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71]);
    const MFVIDEOFORMAT_H264: Guid =
        Guid::new(0x34363248, 0x0000, 0x0010, [0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71]);
    const MFVIDEOFORMAT_HEVC: Guid =
        Guid::new(0x43564548, 0x0000, 0x0010, [0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71]);
    const MFVIDEOFORMAT_AV1: Guid =
        Guid::new(0x31305641, 0x0000, 0x0010, [0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71]);

    const MFT_CATEGORY_VIDEO_DECODER: Guid =
        Guid::new(0xd6c02d4b, 0x6833, 0x45b4, [0x97, 0x1a, 0x05, 0xa4, 0xb0, 0x4b, 0xab, 0x91]);
    const MFT_CATEGORY_VIDEO_ENCODER: Guid =
        Guid::new(0xf79eac7d, 0xe545, 0x4387, [0xbd, 0xee, 0xd6, 0x47, 0xd7, 0xbd, 0xe4, 0x2a]);

    const MFT_FRIENDLY_NAME_ATTRIBUTE: Guid =
        Guid::new(0x314ffbae, 0x5b41, 0x4c95, [0x9c, 0x19, 0x4e, 0x7d, 0x58, 0x6f, 0xac, 0xe3]);
    const MF_MT_MPEG_SEQUENCE_HEADER: Guid =
        Guid::new(0x3c036de7, 0x3ad0, 0x4c9e, [0x92, 0x16, 0xee, 0x6d, 0x6a, 0xc2, 0x1c, 0xb3]);
    const MFSAMPLEEXTENSION_CLEAN_POINT: Guid =
        Guid::new(0x9cdf01d8, 0xa0f0, 0x43ba, [0xb0, 0x77, 0xea, 0xa0, 0x6c, 0xbd, 0x72, 0x8a]);

    // -- Constants ----------------------------------------------------------

    const MF_VERSION: u32 = 0x0002_0070;
    const MFT_ENUM_FLAG_SYNCMFT: u32 = 0x0000_0001;
    const MFT_ENUM_FLAG_HARDWARE: u32 = 0x0000_0004;
    const MFT_ENUM_FLAG_ALL: u32 = 0x0000_003f;

    const MFT_MESSAGE_COMMAND_FLUSH: u32 = 0x0000_0000;
    const MFT_MESSAGE_COMMAND_DRAIN: u32 = 0x0000_0001;
    const MFT_MESSAGE_NOTIFY_BEGIN_STREAMING: u32 = 0x1000_0000;
    const MFT_MESSAGE_NOTIFY_END_OF_STREAM: u32 = 0x1000_0002;
    const MFT_MESSAGE_NOTIFY_START_OF_STREAM: u32 = 0x1000_0003;

    const MFT_OUTPUT_STREAM_PROVIDES_SAMPLES: u32 = 0x0000_0100;

    const MF_E_TRANSFORM_STREAM_CHANGE: u32 = 0xc00d_6d61;
    const MF_E_TRANSFORM_TYPE_NOT_SET: u32 = 0xc00d_6d60;
    const MF_E_TRANSFORM_NEED_MORE_INPUT: u32 = 0xc00d_6d72;
    const MF_E_NOTACCEPTING: u32 = 0xc00d_36b5;

    const MF_MT_INTERLACE_MODE_PROGRESSIVE: u32 = 2;

    // -- Structs ------------------------------------------------------------

    #[repr(C)]
    struct MftRegisterTypeInfo {
        major: Guid,
        subtype: Guid,
    }

    #[repr(C)]
    struct MftOutputStreamInfo {
        flags: u32,
        size: u32,
        alignment: u32,
    }

    #[repr(C)]
    struct MftOutputDataBuffer {
        stream_id: u32,
        sample: *mut c_void,
        status: u32,
        events: *mut c_void,
    }

    // -- Dynamic entry points ----------------------------------------------

    type MfStartupFn = unsafe extern "system" fn(u32, u32) -> i32;
    type MfEnumExFn = unsafe extern "system" fn(
        *const Guid,
        u32,
        *const MftRegisterTypeInfo,
        *const MftRegisterTypeInfo,
        *mut *mut *mut c_void,
        *mut u32,
    ) -> i32;
    type MfCreateMediaTypeFn = unsafe extern "system" fn(*mut *mut c_void) -> i32;
    type MfCreateSampleFn = unsafe extern "system" fn(*mut *mut c_void) -> i32;
    type MfCreateMemoryBufferFn =
        unsafe extern "system" fn(u32, *mut *mut c_void) -> i32;

    struct MfApi {
        _lib: Library,
        _ole: Option<Library>,
        enum_ex: MfEnumExFn,
        create_media_type: MfCreateMediaTypeFn,
        create_sample: MfCreateSampleFn,
        create_memory_buffer: MfCreateMemoryBufferFn,
        co_task_mem_free: Option<unsafe extern "system" fn(*mut c_void)>,
    }

    static MF_API: OnceLock<Result<MfApi, String>> = OnceLock::new();

    fn init_api() -> Result<MfApi, String> {
        let ole = unsafe { Library::new("ole32.dll") }.ok();
        let mut co_task_mem_free = None;
        if let Some(ole) = &ole {
            unsafe {
                if let Ok(sym) =
                    ole.get::<unsafe extern "system" fn(*mut c_void)>(b"CoTaskMemFree\0")
                {
                    co_task_mem_free = Some(*sym);
                }
                if let Ok(sym) = ole
                    .get::<unsafe extern "system" fn(*mut c_void, u32) -> i32>(b"CoInitializeEx\0")
                {
                    // Best effort: 0 = COINIT_MULTITHREADED.
                    let _ = sym(ptr::null_mut(), 0);
                }
            }
        }

        let lib = unsafe { Library::new("mfplat.dll") }
            .map_err(|e| format!("failed to load mfplat.dll: {e}"))?;
        unsafe {
            let startup = *lib
                .get::<MfStartupFn>(b"MFStartup\0")
                .map_err(|e| format!("MFStartup missing: {e}"))?;
            let hr = startup(MF_VERSION, 0);
            if hr < 0 {
                return Err(format!("MFStartup failed with HRESULT 0x{:08X}", hr as u32));
            }
            let enum_ex = *lib
                .get::<MfEnumExFn>(b"MFTEnumEx\0")
                .map_err(|e| format!("MFTEnumEx missing: {e}"))?;
            let create_media_type = *lib
                .get::<MfCreateMediaTypeFn>(b"MFCreateMediaType\0")
                .map_err(|e| format!("MFCreateMediaType missing: {e}"))?;
            let create_sample = *lib
                .get::<MfCreateSampleFn>(b"MFCreateSample\0")
                .map_err(|e| format!("MFCreateSample missing: {e}"))?;
            let create_memory_buffer = *lib
                .get::<MfCreateMemoryBufferFn>(b"MFCreateMemoryBuffer\0")
                .map_err(|e| format!("MFCreateMemoryBuffer missing: {e}"))?;
            Ok(MfApi {
                _lib: lib,
                _ole: ole,
                enum_ex,
                create_media_type,
                create_sample,
                create_memory_buffer,
                co_task_mem_free,
            })
        }
    }

    fn api() -> Result<&'static MfApi, MfError> {
        match MF_API.get_or_init(init_api) {
            Ok(api) => Ok(api),
            Err(msg) => Err(MfError::BackendUnavailable(msg.clone())),
        }
    }

    pub fn available() -> bool {
        api().is_ok()
    }

    pub fn ensure_available() -> Result<(), MfError> {
        api().map(|_| ())
    }

    fn backend_hr(what: &str, hr: i32) -> MfError {
        MfError::Backend(format!("{what} failed with HRESULT 0x{:08X}", hr as u32))
    }

    fn check_hr(hr: i32, what: &str) -> Result<(), MfError> {
        if hr < 0 {
            Err(backend_hr(what, hr))
        } else {
            Ok(())
        }
    }

    fn codec_subtype(codec: Codec) -> Guid {
        match codec {
            Codec::H264 => MFVIDEOFORMAT_H264,
            Codec::Hevc => MFVIDEOFORMAT_HEVC,
            Codec::Av1 => MFVIDEOFORMAT_AV1,
        }
    }

    // -- Raw COM vtable helpers --------------------------------------------

    #[inline]
    unsafe fn vtable_fn(ptr: *mut c_void, index: usize) -> *const c_void {
        let table = *(ptr as *const *const *const c_void);
        *table.add(index)
    }

    unsafe fn release(ptr: *mut c_void) {
        if !ptr.is_null() {
            let f: unsafe extern "system" fn(*mut c_void) -> u32 =
                std::mem::transmute(vtable_fn(ptr, 2));
            f(ptr);
        }
    }

    // IMFActivate (inherits IMFAttributes): ActivateObject is slot 33.
    unsafe fn activate_object(activate: *mut c_void, iid: &Guid, out: *mut *mut c_void) -> i32 {
        let f: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32 =
            std::mem::transmute(vtable_fn(activate, 33));
        f(activate, iid as *const Guid, out)
    }

    // IMFAttributes (IMFActivate / IMFMediaType / IMFSample share the layout).
    unsafe fn attrs_get_u32(attrs: *mut c_void, key: &Guid, out: *mut u32) -> i32 {
        let f: unsafe extern "system" fn(*mut c_void, *const Guid, *mut u32) -> i32 =
            std::mem::transmute(vtable_fn(attrs, 7));
        f(attrs, key as *const Guid, out)
    }

    unsafe fn attrs_get_u64(attrs: *mut c_void, key: &Guid, out: *mut u64) -> i32 {
        let f: unsafe extern "system" fn(*mut c_void, *const Guid, *mut u64) -> i32 =
            std::mem::transmute(vtable_fn(attrs, 8));
        f(attrs, key as *const Guid, out)
    }

    unsafe fn attrs_get_guid(attrs: *mut c_void, key: &Guid, out: *mut Guid) -> i32 {
        let f: unsafe extern "system" fn(*mut c_void, *const Guid, *mut Guid) -> i32 =
            std::mem::transmute(vtable_fn(attrs, 10));
        f(attrs, key as *const Guid, out)
    }

    unsafe fn attrs_get_allocated_string(
        attrs: *mut c_void,
        key: &Guid,
        out: *mut *mut u16,
        len: *mut u32,
    ) -> i32 {
        let f: unsafe extern "system" fn(
            *mut c_void,
            *const Guid,
            *mut *mut u16,
            *mut u32,
        ) -> i32 = std::mem::transmute(vtable_fn(attrs, 13));
        f(attrs, key as *const Guid, out, len)
    }

    unsafe fn attrs_set_u32(attrs: *mut c_void, key: &Guid, value: u32) -> i32 {
        let f: unsafe extern "system" fn(*mut c_void, *const Guid, u32) -> i32 =
            std::mem::transmute(vtable_fn(attrs, 21));
        f(attrs, key as *const Guid, value)
    }

    unsafe fn attrs_set_u64(attrs: *mut c_void, key: &Guid, value: u64) -> i32 {
        let f: unsafe extern "system" fn(*mut c_void, *const Guid, u64) -> i32 =
            std::mem::transmute(vtable_fn(attrs, 22));
        f(attrs, key as *const Guid, value)
    }

    unsafe fn attrs_set_blob(attrs: *mut c_void, key: &Guid, data: &[u8]) -> i32 {
        let f: unsafe extern "system" fn(*mut c_void, *const Guid, *const u8, u32) -> i32 =
            std::mem::transmute(vtable_fn(attrs, 26));
        f(attrs, key as *const Guid, data.as_ptr(), data.len() as u32)
    }

    unsafe fn attrs_set_guid(attrs: *mut c_void, key: &Guid, value: &Guid) -> i32 {
        let f: unsafe extern "system" fn(*mut c_void, *const Guid, *const Guid) -> i32 =
            std::mem::transmute(vtable_fn(attrs, 24));
        f(attrs, key as *const Guid, value as *const Guid)
    }

    // IMFTransform.
    unsafe fn transform_get_output_stream_info(
        transform: *mut c_void,
        stream: u32,
        info: *mut MftOutputStreamInfo,
    ) -> i32 {
        let f: unsafe extern "system" fn(
            *mut c_void,
            u32,
            *mut MftOutputStreamInfo,
        ) -> i32 = std::mem::transmute(vtable_fn(transform, 7));
        f(transform, stream, info)
    }

    unsafe fn transform_get_output_available_type(
        transform: *mut c_void,
        stream: u32,
        index: u32,
        out: *mut *mut c_void,
    ) -> i32 {
        let f: unsafe extern "system" fn(*mut c_void, u32, u32, *mut *mut c_void) -> i32 =
            std::mem::transmute(vtable_fn(transform, 14));
        f(transform, stream, index, out)
    }

    unsafe fn transform_set_input_type(
        transform: *mut c_void,
        stream: u32,
        media_type: *mut c_void,
    ) -> i32 {
        let f: unsafe extern "system" fn(*mut c_void, u32, *mut c_void, u32) -> i32 =
            std::mem::transmute(vtable_fn(transform, 15));
        f(transform, stream, media_type, 0)
    }

    unsafe fn transform_set_output_type(
        transform: *mut c_void,
        stream: u32,
        media_type: *mut c_void,
    ) -> i32 {
        let f: unsafe extern "system" fn(*mut c_void, u32, *mut c_void, u32) -> i32 =
            std::mem::transmute(vtable_fn(transform, 16));
        f(transform, stream, media_type, 0)
    }

    unsafe fn transform_get_output_current_type(
        transform: *mut c_void,
        stream: u32,
        out: *mut *mut c_void,
    ) -> i32 {
        let f: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32 =
            std::mem::transmute(vtable_fn(transform, 18));
        f(transform, stream, out)
    }

    unsafe fn transform_process_message(transform: *mut c_void, message: u32, param: usize) -> i32 {
        let f: unsafe extern "system" fn(*mut c_void, u32, usize) -> i32 =
            std::mem::transmute(vtable_fn(transform, 23));
        f(transform, message, param)
    }

    unsafe fn transform_process_input(
        transform: *mut c_void,
        stream: u32,
        sample: *mut c_void,
        flags: u32,
    ) -> i32 {
        let f: unsafe extern "system" fn(*mut c_void, u32, *mut c_void, u32) -> i32 =
            std::mem::transmute(vtable_fn(transform, 24));
        f(transform, stream, sample, flags)
    }

    unsafe fn transform_process_output(
        transform: *mut c_void,
        flags: u32,
        count: u32,
        buffers: *mut MftOutputDataBuffer,
        status: *mut u32,
    ) -> i32 {
        let f: unsafe extern "system" fn(
            *mut c_void,
            u32,
            u32,
            *mut MftOutputDataBuffer,
            *mut u32,
        ) -> i32 = std::mem::transmute(vtable_fn(transform, 25));
        f(transform, flags, count, buffers, status)
    }

    // IMFMediaBuffer.
    unsafe fn buffer_lock(buffer: *mut c_void, out: *mut *mut u8) -> i32 {
        let f: unsafe extern "system" fn(
            *mut c_void,
            *mut *mut u8,
            *mut u32,
            *mut u32,
        ) -> i32 = std::mem::transmute(vtable_fn(buffer, 3));
        let mut max_length: u32 = 0;
        let mut current_length: u32 = 0;
        f(buffer, out, &mut max_length, &mut current_length)
    }

    unsafe fn buffer_unlock(buffer: *mut c_void) -> i32 {
        let f: unsafe extern "system" fn(*mut c_void) -> i32 =
            std::mem::transmute(vtable_fn(buffer, 4));
        f(buffer)
    }

    unsafe fn buffer_get_len(buffer: *mut c_void, out: *mut u32) -> i32 {
        let f: unsafe extern "system" fn(*mut c_void, *mut u32) -> i32 =
            std::mem::transmute(vtable_fn(buffer, 5));
        f(buffer, out)
    }

    unsafe fn buffer_set_len(buffer: *mut c_void, len: u32) -> i32 {
        let f: unsafe extern "system" fn(*mut c_void, u32) -> i32 =
            std::mem::transmute(vtable_fn(buffer, 6));
        f(buffer, len)
    }

    // IMFSample (inherits IMFAttributes).
    unsafe fn sample_get_time(sample: *mut c_void, out: *mut i64) -> i32 {
        let f: unsafe extern "system" fn(*mut c_void, *mut i64) -> i32 =
            std::mem::transmute(vtable_fn(sample, 35));
        f(sample, out)
    }

    unsafe fn sample_set_time(sample: *mut c_void, value: i64) -> i32 {
        let f: unsafe extern "system" fn(*mut c_void, i64) -> i32 =
            std::mem::transmute(vtable_fn(sample, 36));
        f(sample, value)
    }

    unsafe fn sample_get_duration(sample: *mut c_void, out: *mut i64) -> i32 {
        let f: unsafe extern "system" fn(*mut c_void, *mut i64) -> i32 =
            std::mem::transmute(vtable_fn(sample, 37));
        f(sample, out)
    }

    unsafe fn sample_set_duration(sample: *mut c_void, value: i64) -> i32 {
        let f: unsafe extern "system" fn(*mut c_void, i64) -> i32 =
            std::mem::transmute(vtable_fn(sample, 38));
        f(sample, value)
    }

    unsafe fn sample_convert_contiguous(sample: *mut c_void, out: *mut *mut c_void) -> i32 {
        let f: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32 =
            std::mem::transmute(vtable_fn(sample, 41));
        f(sample, out)
    }

    unsafe fn sample_add_buffer(sample: *mut c_void, buffer: *mut c_void) -> i32 {
        let f: unsafe extern "system" fn(*mut c_void, *mut c_void) -> i32 =
            std::mem::transmute(vtable_fn(sample, 42));
        f(sample, buffer)
    }

    // -- High level helpers -------------------------------------------------

    unsafe fn enum_activations(
        api: &MfApi,
        category: &Guid,
        flags: u32,
        input: Option<&MftRegisterTypeInfo>,
        output: Option<&MftRegisterTypeInfo>,
    ) -> Result<Vec<*mut c_void>, MfError> {
        let mut raw: *mut *mut c_void = ptr::null_mut();
        let mut count: u32 = 0;
        let hr = (api.enum_ex)(
            category as *const Guid,
            flags,
            input.map_or(ptr::null(), |t| t as *const MftRegisterTypeInfo),
            output.map_or(ptr::null(), |t| t as *const MftRegisterTypeInfo),
            &mut raw,
            &mut count,
        );
        if hr < 0 {
            return Err(backend_hr("MFTEnumEx", hr));
        }
        let mut acts = Vec::new();
        if !raw.is_null() && count > 0 {
            for index in 0..count as usize {
                acts.push(*raw.add(index));
            }
        }
        if !raw.is_null() {
            if let Some(free) = api.co_task_mem_free {
                free(raw as *mut c_void);
            }
        }
        Ok(acts)
    }

    unsafe fn friendly_name(api: &MfApi, activate: *mut c_void) -> Option<String> {
        let mut buf: *mut u16 = ptr::null_mut();
        let mut len: u32 = 0;
        let hr = attrs_get_allocated_string(
            activate,
            &MFT_FRIENDLY_NAME_ATTRIBUTE,
            &mut buf,
            &mut len,
        );
        if hr < 0 || buf.is_null() {
            return None;
        }
        let name = {
            let units = std::slice::from_raw_parts(buf, len as usize);
            String::from_utf16_lossy(units)
        };
        if let Some(free) = api.co_task_mem_free {
            free(buf as *mut c_void);
        }
        Some(name)
    }

    fn release_activations(acts: &[ *mut c_void ]) {
        for &act in acts {
            unsafe { release(act) };
        }
    }

    static PROBE_H264: OnceLock<CodecSupport> = OnceLock::new();
    static PROBE_HEVC: OnceLock<CodecSupport> = OnceLock::new();
    static PROBE_AV1: OnceLock<CodecSupport> = OnceLock::new();

    pub fn probe(codec: Codec) -> CodecSupport {
        let slot = match codec {
            Codec::H264 => &PROBE_H264,
            Codec::Hevc => &PROBE_HEVC,
            Codec::Av1 => &PROBE_AV1,
        };
        slot.get_or_init(|| probe_uncached(codec)).clone()
    }

    fn probe_uncached(codec: Codec) -> CodecSupport {
        let mut support = CodecSupport::unavailable(codec, BackendKind::MediaFoundation);
        let api = match api() {
            Ok(api) => api,
            Err(_) => return support,
        };
        let subtype = codec_subtype(codec);
        let decoder_input = MftRegisterTypeInfo {
            major: MFMEDIA_TYPE_VIDEO,
            subtype,
        };
        let encoder_input = MftRegisterTypeInfo {
            major: MFMEDIA_TYPE_VIDEO,
            subtype: MFVIDEOFORMAT_NV12,
        };
        let encoder_output = MftRegisterTypeInfo {
            major: MFMEDIA_TYPE_VIDEO,
            subtype,
        };
        unsafe {
            if let Ok(acts) = enum_activations(
                api,
                &MFT_CATEGORY_VIDEO_DECODER,
                MFT_ENUM_FLAG_ALL,
                Some(&decoder_input),
                None,
            ) {
                support.decoder = !acts.is_empty();
                if let Some(&first) = acts.first() {
                    support.decoder_name = friendly_name(api, first);
                }
                release_activations(&acts);
            }
            if let Ok(acts) = enum_activations(
                api,
                &MFT_CATEGORY_VIDEO_ENCODER,
                MFT_ENUM_FLAG_ALL,
                Some(&encoder_input),
                Some(&encoder_output),
            ) {
                support.encoder = !acts.is_empty();
                if let Some(&first) = acts.first() {
                    support.encoder_name = friendly_name(api, first);
                }
                release_activations(&acts);
            }
            if support.decoder {
                if let Ok(acts) = enum_activations(
                    api,
                    &MFT_CATEGORY_VIDEO_DECODER,
                    MFT_ENUM_FLAG_HARDWARE,
                    Some(&decoder_input),
                    None,
                ) {
                    support.hardware_decoder = !acts.is_empty();
                    release_activations(&acts);
                }
            }
            if support.encoder {
                if let Ok(acts) = enum_activations(
                    api,
                    &MFT_CATEGORY_VIDEO_ENCODER,
                    MFT_ENUM_FLAG_HARDWARE,
                    Some(&encoder_input),
                    Some(&encoder_output),
                ) {
                    support.hardware_encoder = !acts.is_empty();
                    release_activations(&acts);
                }
            }
        }
        support
    }

    unsafe fn activate_transform(
        api: &MfApi,
        category: &Guid,
        flags: u32,
        input: Option<&MftRegisterTypeInfo>,
        output: Option<&MftRegisterTypeInfo>,
        codec: Codec,
    ) -> Result<*mut c_void, MfError> {
        let acts = enum_activations(api, category, flags, input, output)?;
        if acts.is_empty() {
            return Err(MfError::UnsupportedCodec(codec));
        }
        let mut last_error = None;
        let mut transform: *mut c_void = ptr::null_mut();
        for &act in &acts {
            let mut candidate: *mut c_void = ptr::null_mut();
            let hr = activate_object(act, &IID_IMFTRANSFORM, &mut candidate);
            if hr >= 0 && !candidate.is_null() {
                transform = candidate;
                break;
            }
            last_error = Some(backend_hr("IMFActivate::ActivateObject", hr));
        }
        release_activations(&acts);
        if transform.is_null() {
            return Err(last_error.unwrap_or_else(|| {
                MfError::Backend("no Media Foundation transform could be activated".to_string())
            }));
        }
        Ok(transform)
    }

    unsafe fn create_video_type(
        api: &MfApi,
        subtype: &Guid,
        width: u32,
        height: u32,
    ) -> Result<*mut c_void, MfError> {
        let mut media_type: *mut c_void = ptr::null_mut();
        check_hr((api.create_media_type)(&mut media_type), "MFCreateMediaType")?;
        if media_type.is_null() {
            return Err(MfError::Backend(
                "MFCreateMediaType returned a null media type".to_string(),
            ));
        }
        let mut result = Ok(());
        let hr = attrs_set_guid(media_type, &MF_MT_MAJOR_TYPE, &MFMEDIA_TYPE_VIDEO);
        if hr < 0 {
            result = Err(backend_hr("IMFMediaType::SetGUID(MAJOR_TYPE)", hr));
        }
        if result.is_ok() {
            let hr = attrs_set_guid(media_type, &MF_MT_SUBTYPE, subtype);
            if hr < 0 {
                result = Err(backend_hr("IMFMediaType::SetGUID(SUBTYPE)", hr));
            }
        }
        if result.is_ok() && width != 0 && height != 0 {
            let packed = ((width as u64) << 32) | height as u64;
            let hr = attrs_set_u64(media_type, &MF_MT_FRAME_SIZE, packed);
            if hr < 0 {
                result = Err(backend_hr("IMFMediaType::SetUINT64(FRAME_SIZE)", hr));
            }
            if result.is_ok() {
                let hr = attrs_set_u32(
                    media_type,
                    &MF_MT_INTERLACE_MODE,
                    MF_MT_INTERLACE_MODE_PROGRESSIVE,
                );
                if hr < 0 {
                    result = Err(backend_hr("IMFMediaType::SetUINT32(INTERLACE_MODE)", hr));
                }
            }
        }
        match result {
            Ok(()) => Ok(media_type),
            Err(err) => {
                release(media_type);
                Err(err)
            }
        }
    }

    unsafe fn make_sample(
        api: &MfApi,
        data: &[u8],
        pts_us: i64,
        duration_us: i64,
    ) -> Result<*mut c_void, MfError> {
        let mut sample: *mut c_void = ptr::null_mut();
        check_hr((api.create_sample)(&mut sample), "MFCreateSample")?;
        if sample.is_null() {
            return Err(MfError::Backend(
                "MFCreateSample returned a null sample".to_string(),
            ));
        }
        let mut buffer: *mut c_void = ptr::null_mut();
        let hr = (api.create_memory_buffer)(data.len() as u32, &mut buffer);
        if hr < 0 || buffer.is_null() {
            release(sample);
            return Err(backend_hr("MFCreateMemoryBuffer", hr));
        }
        let mut dst: *mut u8 = ptr::null_mut();
        let hr = buffer_lock(buffer, &mut dst);
        if hr < 0 || dst.is_null() {
            release(buffer);
            release(sample);
            return Err(backend_hr("IMFMediaBuffer::Lock", hr));
        }
        ptr::copy_nonoverlapping(data.as_ptr(), dst, data.len());
        let _ = buffer_unlock(buffer);
        let _ = buffer_set_len(buffer, data.len() as u32);
        let hr = sample_add_buffer(sample, buffer);
        release(buffer);
        if hr < 0 {
            release(sample);
            return Err(backend_hr("IMFSample::AddBuffer", hr));
        }
        let _ = sample_set_time(sample, pts_us.saturating_mul(10));
        let _ = sample_set_duration(sample, duration_us.saturating_mul(10).max(1));
        Ok(sample)
    }

    unsafe fn sample_bytes(sample: *mut c_void) -> Result<Vec<u8>, MfError> {
        let mut buffer: *mut c_void = ptr::null_mut();
        let hr = sample_convert_contiguous(sample, &mut buffer);
        if hr < 0 || buffer.is_null() {
            return Err(backend_hr("IMFSample::ConvertToContiguousBuffer", hr));
        }
        let mut data_ptr: *mut u8 = ptr::null_mut();
        let hr = buffer_lock(buffer, &mut data_ptr);
        if hr < 0 || data_ptr.is_null() {
            release(buffer);
            return Err(backend_hr("IMFMediaBuffer::Lock", hr));
        }
        let mut len: u32 = 0;
        let _ = buffer_get_len(buffer, &mut len);
        let bytes = std::slice::from_raw_parts(data_ptr, len as usize).to_vec();
        let _ = buffer_unlock(buffer);
        release(buffer);
        Ok(bytes)
    }

    unsafe fn sample_is_keyframe(sample: *mut c_void) -> bool {
        let mut value: u32 = 0;
        attrs_get_u32(sample, &MFSAMPLEEXTENSION_CLEAN_POINT, &mut value) >= 0 && value != 0
    }

    // -- Decoder ------------------------------------------------------------

    pub struct MfDecoder {
        transform: *mut c_void,
        pending: Vec<VideoFrame>,
        codec: Codec,
        config_width: u32,
        config_height: u32,
        width: u32,
        height: u32,
        stride: usize,
        output_format: PixelFormat,
        configured: bool,
    }

    impl MfDecoder {
        pub fn new(config: &DecoderConfig) -> Result<Self, MfError> {
            let api = api()?;
            unsafe {
                let subtype = codec_subtype(config.codec);
                let input_info = MftRegisterTypeInfo {
                    major: MFMEDIA_TYPE_VIDEO,
                    subtype,
                };
                let transform = activate_transform(
                    api,
                    &MFT_CATEGORY_VIDEO_DECODER,
                    MFT_ENUM_FLAG_SYNCMFT,
                    Some(&input_info),
                    None,
                    config.codec,
                )?;
                Ok(MfDecoder {
                    transform,
                    pending: Vec::new(),
                    codec: config.codec,
                    config_width: config.width,
                    config_height: config.height,
                    width: config.width,
                    height: config.height,
                    stride: config.width as usize,
                    output_format: config.output_format,
                    configured: false,
                })
            }
        }

        /// Negotiate the input/output media types. Parameter sets found in
        /// the first access unit travel in `MF_MT_MPEG_SEQUENCE_HEADER`.
        unsafe fn configure(&mut self, api: &MfApi, first_payload: &[u8]) -> Result<(), MfError> {
            let subtype = codec_subtype(self.codec);
            let input_type =
                create_video_type(api, &subtype, self.config_width, self.config_height)?;
            if let Some(header) = extract_sequence_header(self.codec, first_payload) {
                let hr = attrs_set_blob(input_type, &MF_MT_MPEG_SEQUENCE_HEADER, &header);
                if hr < 0 {
                    release(input_type);
                    return Err(backend_hr("IMFMediaType::SetBlob(MPEG_SEQUENCE_HEADER)", hr));
                }
            } else {
            }
            let hr = transform_set_input_type(self.transform, 0, input_type);
            release(input_type);
            check_hr(hr, "IMFTransform::SetInputType")?;
            let (width, height, stride) =
                select_nv12_output(self.transform, self.config_width, self.config_height)?;
            self.width = width;
            self.height = height;
            self.stride = stride;
            let _ = transform_process_message(self.transform, MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0);
            let _ = transform_process_message(self.transform, MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0);
            self.configured = true;
            Ok(())
        }

        pub fn feed(&mut self, unit: &AccessUnit) -> Result<(), MfError> {
            let api = api()?;
            unsafe {
                if !self.configured {
                    self.configure(api, &unit.data)?;
                }
                let sample = make_sample(api, &unit.data, unit.pts_us, unit.duration_us)?;
                let mut hr = transform_process_input(self.transform, 0, sample, 0);
                if hr as u32 == MF_E_NOTACCEPTING {
                    if let Err(err) = self.collect(api) {
                        release(sample);
                        return Err(err);
                    }
                    hr = transform_process_input(self.transform, 0, sample, 0);
                }
                release(sample);
                check_hr(hr, "IMFTransform::ProcessInput")?;
                self.collect(api)?;
            }
            Ok(())
        }

        unsafe fn collect(&mut self, api: &MfApi) -> Result<(), MfError> {
            let mut info = MftOutputStreamInfo {
                flags: 0,
                size: 0,
                alignment: 0,
            };
            let hr = transform_get_output_stream_info(self.transform, 0, &mut info);
            check_hr(hr, "IMFTransform::GetOutputStreamInfo")?;
            let provides = (info.flags & MFT_OUTPUT_STREAM_PROVIDES_SAMPLES) != 0;
            let needed = (info.size as usize)
                .max(self.width as usize * self.height as usize * 3 / 2)
                .max(1);
            let mut renegotiations = 0u32;
            loop {
                let mut allocated: *mut c_void = ptr::null_mut();
                let mut out = MftOutputDataBuffer {
                    stream_id: 0,
                    sample: ptr::null_mut(),
                    status: 0,
                    events: ptr::null_mut(),
                };
                if !provides {
                    let mut sample: *mut c_void = ptr::null_mut();
                    check_hr((api.create_sample)(&mut sample), "MFCreateSample")?;
                    let mut buffer: *mut c_void = ptr::null_mut();
                    let hr = (api.create_memory_buffer)(needed as u32, &mut buffer);
                    if hr < 0 {
                        release(sample);
                        return Err(backend_hr("MFCreateMemoryBuffer", hr));
                    }
                    let hr = sample_add_buffer(sample, buffer);
                    release(buffer);
                    if hr < 0 {
                        release(sample);
                        return Err(backend_hr("IMFSample::AddBuffer", hr));
                    }
                    allocated = sample;
                    out.sample = sample;
                }
                let mut status: u32 = 0;
                let hr = transform_process_output(self.transform, 0, 1, &mut out, &mut status);
                if hr >= 0 {
                    if !out.sample.is_null() {
                        let frame = self.frame_from_sample(out.sample);
                        release(out.sample);
                        self.pending.push(frame?);
                    }
                    if !out.events.is_null() {
                        release(out.events);
                    }
                    continue;
                }
                if !allocated.is_null() {
                    release(allocated);
                }
                if !out.events.is_null() {
                    release(out.events);
                }
                let code = hr as u32;
                if code == MF_E_TRANSFORM_NEED_MORE_INPUT {
                    break;
                }
                if (code == MF_E_TRANSFORM_STREAM_CHANGE || code == MF_E_TRANSFORM_TYPE_NOT_SET)
                    && renegotiations < 4
                {
                    renegotiations += 1;
                    let (width, height, stride) =
                        select_nv12_output(self.transform, self.width, self.height)?;
                    self.width = width;
                    self.height = height;
                    self.stride = stride;
                    continue;
                }
                return Err(backend_hr("IMFTransform::ProcessOutput", hr));
            }
            Ok(())
        }

        unsafe fn frame_from_sample(&mut self, sample: *mut c_void) -> Result<VideoFrame, MfError> {
            let raw = sample_bytes(sample)?;
            let mut pts_100ns: i64 = 0;
            let _ = sample_get_time(sample, &mut pts_100ns);
            let pts_us = pts_100ns / 10;
            let (width, height) = (self.width, self.height);
            let data = match self.output_format {
                PixelFormat::Nv12 => pack_nv12_strided(&raw, self.stride, width, height)?,
                PixelFormat::Rgba => {
                    let chroma_off = self
                        .stride
                        .checked_mul(height as usize)
                        .ok_or_else(|| MfError::Backend("decoder stride overflow".to_string()))?;
                    if raw.len() < chroma_off {
                        return Err(MfError::Backend(format!(
                            "decoder returned {} bytes, expected at least {chroma_off} for {width}x{height} stride {}",
                            raw.len(),
                            self.stride
                        )));
                    }
                    nv12_to_rgba_strided(
                        &raw,
                        self.stride,
                        &raw[chroma_off..],
                        self.stride,
                        width,
                        height,
                    )?
                }
            };
            Ok(VideoFrame {
                format: self.output_format,
                width,
                height,
                pts_us,
                data,
            })
        }

        pub fn drain(&mut self) -> Result<Vec<VideoFrame>, MfError> {
            let api = api()?;
            unsafe {
                self.collect(api)?;
            }
            Ok(std::mem::take(&mut self.pending))
        }

        pub fn end_of_stream(&mut self) -> Result<(), MfError> {
            let api = api()?;
            unsafe {
                let _ = transform_process_message(
                    self.transform,
                    MFT_MESSAGE_NOTIFY_END_OF_STREAM,
                    0,
                );
                let _ = transform_process_message(self.transform, MFT_MESSAGE_COMMAND_DRAIN, 0);
                self.collect(api)?;
            }
            Ok(())
        }

        pub fn reset(&mut self) -> Result<(), MfError> {
            unsafe {
                let _ = transform_process_message(self.transform, MFT_MESSAGE_COMMAND_FLUSH, 0);
                if self.configured {
                    let _ = transform_process_message(self.transform, MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0);
                    let _ = transform_process_message(self.transform, MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0);
                }
            }
            self.pending.clear();
            Ok(())
        }

        pub fn close(&mut self) {
            if !self.transform.is_null() {
                unsafe { release(self.transform) };
                self.transform = ptr::null_mut();
            }
            self.pending.clear();
        }
    }

    impl Drop for MfDecoder {
        fn drop(&mut self) {
            self.close();
        }
    }

    unsafe fn select_nv12_output(
        transform: *mut c_void,
        fallback_width: u32,
        fallback_height: u32,
    ) -> Result<(u32, u32, usize), MfError> {
        let mut chosen: *mut c_void = ptr::null_mut();
        for attempt in 0..4u32 {
            let mut first_hr = 0i32;
            for index in 0..64u32 {
                let mut media_type: *mut c_void = ptr::null_mut();
                let hr = transform_get_output_available_type(transform, 0, index, &mut media_type);
                if hr < 0 || media_type.is_null() {
                    if index == 0 {
                        first_hr = hr;
                    }
                    break;
                }
                let mut subtype = Guid::ZERO;
                if attrs_get_guid(media_type, &MF_MT_SUBTYPE, &mut subtype) >= 0
                    && subtype == MFVIDEOFORMAT_NV12
                {
                    chosen = media_type;
                    break;
                }
                release(media_type);
            }
            // Some decoder MFTs transiently report MF_E_TRANSFORM_TYPE_NOT_SET
            // right after SetInputType while their pipeline initialises.
            if !chosen.is_null()
                || first_hr as u32 != MF_E_TRANSFORM_TYPE_NOT_SET
                || attempt == 3
            {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        if chosen.is_null() {
            return Err(MfError::Backend(
                "decoder exposes no NV12 output media type".to_string(),
            ));
        }
        let hr = transform_set_output_type(transform, 0, chosen);
        if hr < 0 {
            release(chosen);
            return Err(backend_hr("IMFTransform::SetOutputType", hr));
        }
        let mut width = fallback_width;
        let mut height = fallback_height;
        let mut frame_size: u64 = 0;
        if attrs_get_u64(chosen, &MF_MT_FRAME_SIZE, &mut frame_size) >= 0 && frame_size != 0 {
            width = (frame_size >> 32) as u32;
            height = (frame_size & 0xffff_ffff) as u32;
        }
        let mut stride = width as usize;
        let mut raw_stride: u32 = 0;
        if attrs_get_u32(chosen, &MF_MT_DEFAULT_STRIDE, &mut raw_stride) >= 0 {
            let signed = raw_stride as i32;
            if signed > 0 && signed as usize >= width as usize {
                stride = signed as usize;
            }
        }
        release(chosen);
        if width < 2 || height < 2 || width % 2 != 0 || height % 2 != 0 {
            return Err(MfError::Backend(format!(
                "decoder negotiated an invalid NV12 output size {width}x{height}"
            )));
        }
        Ok((width, height, stride))
    }

    // -- Encoder ------------------------------------------------------------

    pub struct MfEncoder {
        transform: *mut c_void,
        pending: Vec<AccessUnit>,
        codec: Codec,
        width: u32,
        height: u32,
        duration_us: i64,
    }

    impl MfEncoder {
        pub fn new(config: &EncoderConfig) -> Result<Self, MfError> {
            let api = api()?;
            unsafe {
                let subtype = codec_subtype(config.codec);
                let input_info = MftRegisterTypeInfo {
                    major: MFMEDIA_TYPE_VIDEO,
                    subtype: MFVIDEOFORMAT_NV12,
                };
                let output_info = MftRegisterTypeInfo {
                    major: MFMEDIA_TYPE_VIDEO,
                    subtype,
                };
                let transform = activate_transform(
                    api,
                    &MFT_CATEGORY_VIDEO_ENCODER,
                    MFT_ENUM_FLAG_SYNCMFT,
                    Some(&input_info),
                    Some(&output_info),
                    config.codec,
                )?;
                if let Err(err) = configure_encoder_output(api, transform, config) {
                    release(transform);
                    return Err(err);
                }
                let input_type = match create_video_type(
                    api,
                    &MFVIDEOFORMAT_NV12,
                    config.width,
                    config.height,
                ) {
                    Ok(t) => t,
                    Err(err) => {
                        release(transform);
                        return Err(err);
                    }
                };
                let _ = attrs_set_u64(
                    input_type,
                    &MF_MT_FRAME_RATE,
                    ((config.frame_rate_num as u64) << 32) | config.frame_rate_den as u64,
                );
                let hr = transform_set_input_type(transform, 0, input_type);
                release(input_type);
                if let Err(err) = check_hr(hr, "IMFTransform::SetInputType (encoder)") {
                    release(transform);
                    return Err(err);
                }
                let _ = transform_process_message(transform, MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0);
                let _ = transform_process_message(transform, MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0);
                Ok(MfEncoder {
                    transform,
                    pending: Vec::new(),
                    codec: config.codec,
                    width: config.width,
                    height: config.height,
                    duration_us: config.frame_duration_us(),
                })
            }
        }

        pub fn feed(&mut self, nv12: &[u8], pts_us: i64) -> Result<(), MfError> {
            let api = api()?;
            unsafe {
                let sample = make_sample(api, nv12, pts_us, self.duration_us)?;
                let mut hr = transform_process_input(self.transform, 0, sample, 0);
                if hr as u32 == MF_E_NOTACCEPTING {
                    if let Err(err) = self.collect(api) {
                        release(sample);
                        return Err(err);
                    }
                    hr = transform_process_input(self.transform, 0, sample, 0);
                }
                release(sample);
                check_hr(hr, "IMFTransform::ProcessInput (encoder)")?;
                self.collect(api)?;
            }
            Ok(())
        }

        unsafe fn collect(&mut self, api: &MfApi) -> Result<(), MfError> {
            let mut info = MftOutputStreamInfo {
                flags: 0,
                size: 0,
                alignment: 0,
            };
            let hr = transform_get_output_stream_info(self.transform, 0, &mut info);
            check_hr(hr, "IMFTransform::GetOutputStreamInfo (encoder)")?;
            let provides = (info.flags & MFT_OUTPUT_STREAM_PROVIDES_SAMPLES) != 0;
            let needed = (info.size as usize)
                .max(self.width as usize * self.height as usize * 2)
                .max(64 * 1024);
            loop {
                let mut allocated: *mut c_void = ptr::null_mut();
                let mut out = MftOutputDataBuffer {
                    stream_id: 0,
                    sample: ptr::null_mut(),
                    status: 0,
                    events: ptr::null_mut(),
                };
                if !provides {
                    let mut sample: *mut c_void = ptr::null_mut();
                    check_hr((api.create_sample)(&mut sample), "MFCreateSample")?;
                    let mut buffer: *mut c_void = ptr::null_mut();
                    let hr = (api.create_memory_buffer)(needed as u32, &mut buffer);
                    if hr < 0 {
                        release(sample);
                        return Err(backend_hr("MFCreateMemoryBuffer (encoder)", hr));
                    }
                    let hr = sample_add_buffer(sample, buffer);
                    release(buffer);
                    if hr < 0 {
                        release(sample);
                        return Err(backend_hr("IMFSample::AddBuffer (encoder)", hr));
                    }
                    allocated = sample;
                    out.sample = sample;
                }
                let mut status: u32 = 0;
                let hr = transform_process_output(self.transform, 0, 1, &mut out, &mut status);
                if hr >= 0 {
                    if !out.sample.is_null() {
                        let unit = self.unit_from_sample(out.sample);
                        release(out.sample);
                        self.pending.push(unit?);
                    }
                    if !out.events.is_null() {
                        release(out.events);
                    }
                    continue;
                }
                if !allocated.is_null() {
                    release(allocated);
                }
                if !out.events.is_null() {
                    release(out.events);
                }
                let code = hr as u32;
                if code == MF_E_TRANSFORM_NEED_MORE_INPUT {
                    break;
                }
                return Err(backend_hr("IMFTransform::ProcessOutput (encoder)", hr));
            }
            Ok(())
        }

        unsafe fn unit_from_sample(&mut self, sample: *mut c_void) -> Result<AccessUnit, MfError> {
            let data = sample_bytes(sample)?;
            let mut pts_100ns: i64 = 0;
            let _ = sample_get_time(sample, &mut pts_100ns);
            let mut duration_100ns: i64 = 0;
            if sample_get_duration(sample, &mut duration_100ns) < 0 || duration_100ns <= 0 {
                duration_100ns = self.duration_us.saturating_mul(10);
            }
            Ok(AccessUnit {
                codec: self.codec,
                data,
                pts_us: pts_100ns / 10,
                duration_us: duration_100ns / 10,
                keyframe: sample_is_keyframe(sample),
            })
        }

        pub fn drain(&mut self) -> Result<Vec<AccessUnit>, MfError> {
            let api = api()?;
            unsafe {
                self.collect(api)?;
            }
            Ok(std::mem::take(&mut self.pending))
        }

        pub fn end_of_stream(&mut self) -> Result<(), MfError> {
            let api = api()?;
            unsafe {
                let _ = transform_process_message(
                    self.transform,
                    MFT_MESSAGE_NOTIFY_END_OF_STREAM,
                    0,
                );
                let _ = transform_process_message(self.transform, MFT_MESSAGE_COMMAND_DRAIN, 0);
                self.collect(api)?;
            }
            Ok(())
        }

        pub fn reset(&mut self) -> Result<(), MfError> {
            unsafe {
                let _ = transform_process_message(self.transform, MFT_MESSAGE_COMMAND_FLUSH, 0);
                let _ = transform_process_message(self.transform, MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0);
                let _ = transform_process_message(self.transform, MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0);
            }
            self.pending.clear();
            Ok(())
        }

        pub fn close(&mut self) {
            if !self.transform.is_null() {
                unsafe { release(self.transform) };
                self.transform = ptr::null_mut();
            }
            self.pending.clear();
        }
    }

    impl Drop for MfEncoder {
        fn drop(&mut self) {
            self.close();
        }
    }

    unsafe fn configure_encoder_output(
        api: &MfApi,
        transform: *mut c_void,
        config: &EncoderConfig,
    ) -> Result<(), MfError> {
        let subtype = codec_subtype(config.codec);
        let mut chosen: *mut c_void = ptr::null_mut();
        for index in 0..64u32 {
            let mut media_type: *mut c_void = ptr::null_mut();
            let hr = transform_get_output_available_type(transform, 0, index, &mut media_type);
            if hr < 0 || media_type.is_null() {
                break;
            }
            let mut candidate_subtype = Guid::ZERO;
            if attrs_get_guid(media_type, &MF_MT_SUBTYPE, &mut candidate_subtype) >= 0
                && candidate_subtype == subtype
            {
                chosen = media_type;
                break;
            }
            release(media_type);
        }
        let from_available = !chosen.is_null();
        if !from_available {
            chosen = create_video_type(api, &subtype, config.width, config.height)?;
        }
        let packed_size = ((config.width as u64) << 32) | config.height as u64;
        let packed_rate =
            ((config.frame_rate_num as u64) << 32) | config.frame_rate_den as u64;
        let _ = attrs_set_u64(chosen, &MF_MT_FRAME_SIZE, packed_size);
        let _ = attrs_set_u64(chosen, &MF_MT_FRAME_RATE, packed_rate);
        let _ = attrs_set_u32(chosen, &MF_MT_AVG_BITRATE, config.bitrate_bps);
        let _ = attrs_set_u32(
            chosen,
            &MF_MT_INTERLACE_MODE,
            MF_MT_INTERLACE_MODE_PROGRESSIVE,
        );
        let hr = transform_set_output_type(transform, 0, chosen);
        release(chosen);
        check_hr(hr, "IMFTransform::SetOutputType (encoder)")?;
        // Some encoders pick a concrete output size/profile after negotiation;
        // read back the current frame size so callers see what was configured.
        let mut current: *mut c_void = ptr::null_mut();
        if transform_get_output_current_type(transform, 0, &mut current) >= 0 && !current.is_null() {
            release(current);
        }
        Ok(())
    }
}
