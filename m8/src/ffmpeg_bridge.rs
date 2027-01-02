// SPDX-License-Identifier: GPL-3.0-or-later
//! Clean-room FFmpeg software codec bridge loaded dynamically via `libloading`.
//!
//! The bridge never links FFmpeg at build time. At runtime it searches for the
//! shared libraries `libavcodec`, `libavformat`, `libavutil` and (optionally)
//! `libswscale` next to the process (PATH/LD_LIBRARY_PATH) or in the directory
//! named by the `M8_FFMPEG_DIR` environment variable. When the libraries are not
//! present every loader entry point returns an error whose message starts with
//! [`FFMPEG_UNAVAILABLE_PREFIX`], and [`probe`] reports the missing pieces.
//!
//! # Supported ABI range
//!
//! Only the parts of the C ABI that are stable across FFmpeg 4.0 – 8.x are
//! touched, and the loaded `libavcodec` major version is checked to be within
//! [`AVCODEC_MIN_MAJOR`]..=[`AVCODEC_MAX_MAJOR`] (58–62):
//!
//! | FFmpeg  | libavcodec | libavformat | libavutil | libswscale |
//! |---------|------------|-------------|-----------|------------|
//! | 4.x     | 58         | 58          | 56        | 5          |
//! | 5.x     | 59         | 59          | 57        | 6          |
//! | 6.x     | 60         | 60          | 58        | 7          |
//! | 7.x     | 61         | 61          | 59        | 8          |
//! | 8.x     | 62         | 62          | 60        | 9          |
//!
//! Struct layouts used here (all `#[repr(C)]`):
//!
//! * `AVPacket` prefix (`buf`, `pts`, `dts`, `data`, `size`, `stream_index`,
//!   `flags`) — unchanged since FFmpeg 4.0 (libavcodec 58) through 62.
//! * `AVFrame` prefix (`data[8]`, `linesize[8]`, `extended_data`, `width`,
//!   `height`, `nb_samples`, `format`, `key_frame`, `pict_type`,
//!   `sample_aspect_ratio`, `pts`) — unchanged in libavutil 56–60.
//! * `AVCodecParameters` prefix (`codec_type` .. `height`) — unchanged in
//!   libavcodec 58–62. Only used to seed an encoder context through
//!   `avcodec_parameters_to_context`, so no `AVCodecContext` offsets are ever
//!   hard-coded. Decoder contexts need no field writes at all.
//!
//! Builds that report a major version outside the supported range are rejected
//! by [`FfmpegBridge::load`] with a clear "FFmpeg unavailable" message.
//!
//! # Notes
//!
//! * Packet payloads must be self-contained (Annex-B / length-prefixed access
//!   units that carry their parameter sets). Extradata injection into the
//!   decoder is not implemented.
//! * Encoder output is raw compressed packets; codec extradata (SPS/PPS/VPS) is
//!   not exposed, so muxing is out of scope for the bridge.
//! * `sws_getContext` is required for RGBA conversion; when libswscale is
//!   absent the codec paths still work, and only the RGBA helpers fail.

use anyhow::{anyhow, bail, Context, Result};
use libloading::Library;
use std::ffi::{c_char, c_int, c_uint, c_void, CStr};
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::Arc;

/// Every loader failure starts with this prefix so callers can tell "FFmpeg is
/// not installed" apart from codec-level errors.
pub const FFMPEG_UNAVAILABLE_PREFIX: &str = "FFmpeg unavailable:";

/// Environment variable pointing at the directory that holds the FFmpeg shared
/// libraries.
pub const FFMPEG_DIR_ENV: &str = "M8_FFMPEG_DIR";

pub const AVCODEC_MIN_MAJOR: u32 = 58;
pub const AVCODEC_MAX_MAJOR: u32 = 62;

// AVCodecID values (libavcodec/codec_id.h, stable across FFmpeg 4.x–8.x).
pub const AV_CODEC_ID_H264: c_int = 27;
pub const AV_CODEC_ID_HEVC: c_int = 173;
pub const AV_CODEC_ID_AV1: c_int = 327;
pub const AV_CODEC_ID_VP9: c_int = 167;

// AVPixelFormat values (libavutil/pixfmt.h, stable across FFmpeg 4.x–8.x).
pub const AV_PIX_FMT_YUV420P: c_int = 0;
pub const AV_PIX_FMT_RGB24: c_int = 2;
pub const AV_PIX_FMT_BGR24: c_int = 3;
pub const AV_PIX_FMT_YUV422P: c_int = 4;
pub const AV_PIX_FMT_YUV444P: c_int = 5;
pub const AV_PIX_FMT_GRAY8: c_int = 8;
pub const AV_PIX_FMT_YUVJ420P: c_int = 12;
pub const AV_PIX_FMT_YUVJ422P: c_int = 13;
pub const AV_PIX_FMT_YUVJ444P: c_int = 14;
pub const AV_PIX_FMT_NV12: c_int = 25;
pub const AV_PIX_FMT_NV21: c_int = 26;
pub const AV_PIX_FMT_ARGB: c_int = 27;
pub const AV_PIX_FMT_RGBA: c_int = 28;
pub const AV_PIX_FMT_ABGR: c_int = 29;
pub const AV_PIX_FMT_BGRA: c_int = 30;

const AVMEDIA_TYPE_VIDEO: c_int = 0;
const AV_NOPTS_VALUE: i64 = i64::MIN;
const AV_PKT_FLAG_KEY: c_int = 0x1;
// AVERROR(EAGAIN) == -EAGAIN, and EAGAIN is 11 on every platform FFmpeg
// supports (FFmpeg normalises it to 11 even on Windows).
const AVERROR_EAGAIN: c_int = -11;
// FFERRTAG('E','O','F',' ') = -(0x20464F45).
const AVERROR_EOF: c_int = -541_478_725;
const SWS_BILINEAR: c_int = 2;

// ---------------------------------------------------------------------------
// Codec identifiers and support description
// ---------------------------------------------------------------------------

/// Video codecs the bridge knows how to open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VideoCodec {
    H264,
    Hevc,
    Av1,
    Vp9,
}

impl VideoCodec {
    pub const ALL: [VideoCodec; 4] = [Self::H264, Self::Hevc, Self::Av1, Self::Vp9];

    pub fn name(self) -> &'static str {
        match self {
            Self::H264 => "h264",
            Self::Hevc => "hevc",
            Self::Av1 => "av1",
            Self::Vp9 => "vp9",
        }
    }

    /// `AVCodecID` passed to `avcodec_find_decoder` / `avcodec_find_encoder`.
    pub fn av_codec_id(self) -> c_int {
        match self {
            Self::H264 => AV_CODEC_ID_H264,
            Self::Hevc => AV_CODEC_ID_HEVC,
            Self::Av1 => AV_CODEC_ID_AV1,
            Self::Vp9 => AV_CODEC_ID_VP9,
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "h264" | "h.264" | "avc" | "avc1" => Some(Self::H264),
            "hevc" | "h265" | "h.265" => Some(Self::Hevc),
            "av1" => Some(Self::Av1),
            "vp9" => Some(Self::Vp9),
            _ => None,
        }
    }
}

/// Decoder/encoder availability for one codec inside the loaded libavcodec.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CodecSupport {
    pub codec: VideoCodec,
    pub decoder: bool,
    pub encoder: bool,
}

/// Lifecycle of a codec session.
///
/// `Open` accepts input, `Draining` rejects input and only hands out remaining
/// output after [`Decoder::flush`] / [`Encoder::flush`], and `Flushed` reports
/// end-of-stream until [`Decoder::reset`] / [`Encoder::reset`] returns to `Open`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodecState {
    Open,
    Draining,
    Flushed,
}

// ---------------------------------------------------------------------------
// Library discovery
// ---------------------------------------------------------------------------

struct VersionSet {
    avcodec: &'static str,
    avformat: &'static str,
    avutil: &'static str,
    swscale: &'static str,
}

// Newest first; the empty entry is the unversioned fallback (avcodec.dll,
// libavcodec.so, libavcodec.dylib).
const VERSION_SETS: &[VersionSet] = &[
    VersionSet { avcodec: "62", avformat: "62", avutil: "60", swscale: "9" },
    VersionSet { avcodec: "61", avformat: "61", avutil: "59", swscale: "8" },
    VersionSet { avcodec: "60", avformat: "60", avutil: "58", swscale: "7" },
    VersionSet { avcodec: "59", avformat: "59", avutil: "57", swscale: "6" },
    VersionSet { avcodec: "58", avformat: "58", avutil: "56", swscale: "5" },
    VersionSet { avcodec: "", avformat: "", avutil: "", swscale: "" },
];

struct LibFileNames {
    avcodec: String,
    avformat: String,
    avutil: String,
    swscale: String,
}

#[cfg(target_os = "windows")]
fn lib_file_names(set: &VersionSet) -> LibFileNames {
    let dll = |base: &str, code: &str| -> String {
        if code.is_empty() {
            format!("{base}.dll")
        } else {
            format!("{base}-{code}.dll")
        }
    };
    LibFileNames {
        avcodec: dll("avcodec", set.avcodec),
        avformat: dll("avformat", set.avformat),
        avutil: dll("avutil", set.avutil),
        swscale: dll("swscale", set.swscale),
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn lib_file_names(set: &VersionSet) -> LibFileNames {
    let so = |base: &str, code: &str| -> String {
        if code.is_empty() {
            format!("lib{base}.so")
        } else {
            format!("lib{base}.so.{code}")
        }
    };
    LibFileNames {
        avcodec: so("avcodec", set.avcodec),
        avformat: so("avformat", set.avformat),
        avutil: so("avutil", set.avutil),
        swscale: so("swscale", set.swscale),
    }
}

#[cfg(target_os = "macos")]
fn lib_file_names(set: &VersionSet) -> LibFileNames {
    let dylib = |base: &str, code: &str| -> String {
        if code.is_empty() {
            format!("lib{base}.dylib")
        } else {
            format!("lib{base}.{code}.dylib")
        }
    };
    LibFileNames {
        avcodec: dylib("avcodec", set.avcodec),
        avformat: dylib("avformat", set.avformat),
        avutil: dylib("avutil", set.avutil),
        swscale: dylib("swscale", set.swscale),
    }
}

fn ffmpeg_dir_from_env() -> Option<PathBuf> {
    std::env::var_os(FFMPEG_DIR_ENV)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

fn try_open(dir: Option<&Path>, name: &str) -> Option<Library> {
    let path = match dir {
        Some(dir) => dir.join(name),
        None => PathBuf::from(name),
    };
    unsafe { Library::new(&path) }.ok()
}

struct LoadedLibNames {
    avcodec: Option<String>,
    avformat: Option<String>,
    avutil: Option<String>,
    swscale: Option<String>,
}

impl Clone for LoadedLibNames {
    fn clone(&self) -> Self {
        Self {
            avcodec: self.avcodec.clone(),
            avformat: self.avformat.clone(),
            avutil: self.avutil.clone(),
            swscale: self.swscale.clone(),
        }
    }
}

struct LibraryBundle {
    avcodec: Library,
    avformat: Option<Library>,
    avutil: Library,
    swscale: Option<Library>,
    names: LoadedLibNames,
}

/// Load `libavutil` first so that its dependent libraries (avcodec, swscale)
/// resolve against the same build. Returns the searched candidate list on
/// failure so callers can produce an actionable message.
fn discover(dir: Option<&Path>) -> std::result::Result<LibraryBundle, String> {
    let mut searched = Vec::new();
    for set in VERSION_SETS {
        let names = lib_file_names(set);
        searched.push(names.avcodec.clone());
        searched.push(names.avutil.clone());
        let Some(avutil) = try_open(dir, &names.avutil) else {
            continue;
        };
        let Some(avcodec) = try_open(dir, &names.avcodec) else {
            continue;
        };
        let avformat = try_open(dir, &names.avformat);
        let swscale = try_open(dir, &names.swscale);
        let loaded = LoadedLibNames {
            avcodec: Some(names.avcodec),
            avformat: avformat.as_ref().map(|_| names.avformat.clone()),
            avutil: Some(names.avutil),
            swscale: swscale.as_ref().map(|_| names.swscale.clone()),
        };
        return Ok(LibraryBundle {
            avcodec,
            avformat,
            avutil,
            swscale,
            names: loaded,
        });
    }
    let location = match dir {
        Some(dir) => format!("directory {}", dir.display()),
        None => "the system library search path".to_string(),
    };
    Err(format!(
        "could not load libavutil+libavcodec from {location} (searched: {}). \
         Install FFmpeg shared libraries or set {FFMPEG_DIR_ENV} to the directory that contains them",
        searched.join(", ")
    ))
}

// ---------------------------------------------------------------------------
// Probe
// ---------------------------------------------------------------------------

/// Result of scanning the host for FFmpeg shared libraries. Never fails: the
/// absence of FFmpeg is reported through `available`/`note`.
#[derive(Debug, Clone)]
pub struct FfmpegProbe {
    pub available: bool,
    pub avcodec: Option<String>,
    pub avformat: Option<String>,
    pub avutil: Option<String>,
    pub swscale: Option<String>,
    pub avcodec_version: Option<u32>,
    pub avutil_version: Option<u32>,
    pub note: String,
}

impl Default for FfmpegProbe {
    fn default() -> Self {
        Self {
            available: false,
            avcodec: None,
            avformat: None,
            avutil: None,
            swscale: None,
            avcodec_version: None,
            avutil_version: None,
            note: String::new(),
        }
    }
}

impl FfmpegProbe {
    /// `major.minor.micro` of the loaded libavcodec, decoded from
    /// `avcodec_version()` (`(major << 16) | (minor << 8) | micro`).
    pub fn version_string(&self) -> Option<String> {
        self.avcodec_version.map(format_av_version)
    }

    pub fn supports_swscale(&self) -> bool {
        self.swscale.is_some()
    }

    /// Core and optional libraries that were not found.
    pub fn missing(&self) -> Vec<&'static str> {
        let mut missing = Vec::new();
        if self.avcodec.is_none() {
            missing.push("libavcodec");
        }
        if self.avutil.is_none() {
            missing.push("libavutil");
        }
        if self.avformat.is_none() {
            missing.push("libavformat");
        }
        if self.swscale.is_none() {
            missing.push("libswscale");
        }
        missing
    }
}

fn format_av_version(v: u32) -> String {
    format!("{}.{}.{}", (v >> 16) & 0xff, (v >> 8) & 0xff, v & 0xff)
}

unsafe fn version_of(lib: &Library, name: &[u8]) -> Option<u32> {
    lib.get::<unsafe extern "C" fn() -> c_uint>(name)
        .ok()
        .map(|f| f())
}

/// Scan for the FFmpeg shared libraries. Does not keep them loaded.
pub fn probe() -> FfmpegProbe {
    let dir = ffmpeg_dir_from_env();
    match discover(dir.as_deref()) {
        Ok(bundle) => {
            let avcodec_version = unsafe { version_of(&bundle.avcodec, b"avcodec_version\0") };
            let avutil_version = unsafe { version_of(&bundle.avutil, b"avutil_version\0") };
            let note = match avcodec_version {
                Some(v) => format!(
                    "FFmpeg shared libraries detected (libavcodec {} -> {})",
                    bundle.names.avcodec.as_deref().unwrap_or("?"),
                    format_av_version(v)
                ),
                None => "FFmpeg shared libraries detected".to_string(),
            };
            FfmpegProbe {
                available: true,
                avcodec: bundle.names.avcodec.clone(),
                avformat: bundle.names.avformat.clone(),
                avutil: bundle.names.avutil.clone(),
                swscale: bundle.names.swscale.clone(),
                avcodec_version,
                avutil_version,
                note,
            }
        }
        Err(msg) => FfmpegProbe {
            available: false,
            note: msg,
            ..FfmpegProbe::default()
        },
    }
}

// ---------------------------------------------------------------------------
// C ABI layouts (documented in the module header)
// ---------------------------------------------------------------------------

#[repr(C)]
#[derive(Clone, Copy)]
struct AvRational {
    num: c_int,
    den: c_int,
}

/// Prefix of `AVPacket` as of libavcodec 58–62 (FFmpeg 4.0–8.x).
#[repr(C)]
struct AvPacketLayout {
    buf: *mut c_void,
    pts: i64,
    dts: i64,
    data: *mut u8,
    size: c_int,
    stream_index: c_int,
    flags: c_int,
}

/// Prefix of `AVFrame` as of libavutil 56–60 (FFmpeg 4.0–8.x).
#[repr(C)]
struct AvFrameLayout {
    data: [*mut u8; 8],
    linesize: [c_int; 8],
    extended_data: *mut *mut u8,
    width: c_int,
    height: c_int,
    nb_samples: c_int,
    format: c_int,
    key_frame: c_int,
    pict_type: c_int,
    sample_aspect_ratio: AvRational,
    pts: i64,
}

/// Prefix of `AVCodecParameters` as of libavcodec 58–62 (FFmpeg 4.0–8.x).
#[repr(C)]
struct AvCodecParametersLayout {
    codec_type: c_int,
    codec_id: c_int,
    codec_tag: u32,
    extradata: *mut u8,
    extradata_size: c_int,
    format: c_int,
    bit_rate: i64,
    bits_per_coded_sample: c_int,
    bits_per_raw_sample: c_int,
    profile: c_int,
    level: c_int,
    width: c_int,
    height: c_int,
}

// ---------------------------------------------------------------------------
// Raw FFmpeg symbols
// ---------------------------------------------------------------------------

type AvCodecVersionFn = unsafe extern "C" fn() -> c_uint;
type AvFindCodecFn = unsafe extern "C" fn(c_int) -> *const c_void;
type AvCodecAllocContextFn = unsafe extern "C" fn(*const c_void) -> *mut c_void;
type AvCodecFreeContextFn = unsafe extern "C" fn(*mut *mut c_void);
type AvCodecOpen2Fn =
    unsafe extern "C" fn(*mut c_void, *const c_void, *mut c_void) -> c_int;
type AvCodecSendPacketFn = unsafe extern "C" fn(*mut c_void, *const c_void) -> c_int;
type AvCodecReceiveFrameFn = unsafe extern "C" fn(*mut c_void, *mut c_void) -> c_int;
type AvCodecSendFrameFn = unsafe extern "C" fn(*mut c_void, *const c_void) -> c_int;
type AvCodecReceivePacketFn = unsafe extern "C" fn(*mut c_void, *mut c_void) -> c_int;
type AvCodecFlushBuffersFn = unsafe extern "C" fn(*mut c_void);
type AvPacketAllocFn = unsafe extern "C" fn() -> *mut c_void;
type AvPacketFreeFn = unsafe extern "C" fn(*mut *mut c_void);
type AvPacketUnrefFn = unsafe extern "C" fn(*mut c_void);
type AvNewPacketFn = unsafe extern "C" fn(*mut c_void, c_int) -> c_int;
type AvCodecParametersAllocFn = unsafe extern "C" fn() -> *mut c_void;
type AvCodecParametersFreeFn = unsafe extern "C" fn(*mut *mut c_void);
type AvCodecParametersToContextFn = unsafe extern "C" fn(*mut c_void, *const c_void) -> c_int;
type AvOptSetIntFn = unsafe extern "C" fn(*mut c_void, *const c_char, i64, c_int) -> c_int;
type AvOptSetQFn =
    unsafe extern "C" fn(*mut c_void, *const c_char, AvRational, c_int) -> c_int;
type AvStrerrorFn = unsafe extern "C" fn(c_int, *mut c_char, usize) -> c_int;
type AvFrameAllocFn = unsafe extern "C" fn() -> *mut c_void;
type AvFrameFreeFn = unsafe extern "C" fn(*mut *mut c_void);
type AvFrameUnrefFn = unsafe extern "C" fn(*mut c_void);
type AvFrameGetBufferFn = unsafe extern "C" fn(*mut c_void, c_int) -> c_int;

type SwsGetContextFn = unsafe extern "C" fn(
    c_int,
    c_int,
    c_int,
    c_int,
    c_int,
    c_int,
    c_int,
    *const c_void,
    *const c_void,
    *const f64,
) -> *mut c_void;
type SwsScaleFn = unsafe extern "C" fn(
    *mut c_void,
    *const *const u8,
    *const c_int,
    c_int,
    c_int,
    *const *mut u8,
    *const c_int,
) -> c_int;
type SwsFreeContextFn = unsafe extern "C" fn(*mut c_void);

struct SwsFns {
    get: SwsGetContextFn,
    scale: SwsScaleFn,
    free: SwsFreeContextFn,
}

struct Fns {
    avcodec_version: AvCodecVersionFn,
    avutil_version: AvCodecVersionFn,
    avcodec_find_decoder: AvFindCodecFn,
    avcodec_find_encoder: AvFindCodecFn,
    avcodec_alloc_context3: AvCodecAllocContextFn,
    avcodec_free_context: AvCodecFreeContextFn,
    avcodec_open2: AvCodecOpen2Fn,
    avcodec_send_packet: AvCodecSendPacketFn,
    avcodec_receive_frame: AvCodecReceiveFrameFn,
    avcodec_send_frame: AvCodecSendFrameFn,
    avcodec_receive_packet: AvCodecReceivePacketFn,
    avcodec_flush_buffers: AvCodecFlushBuffersFn,
    av_packet_alloc: AvPacketAllocFn,
    av_packet_free: AvPacketFreeFn,
    av_packet_unref: AvPacketUnrefFn,
    av_new_packet: AvNewPacketFn,
    avcodec_parameters_alloc: AvCodecParametersAllocFn,
    avcodec_parameters_free: AvCodecParametersFreeFn,
    avcodec_parameters_to_context: AvCodecParametersToContextFn,
    av_opt_set_int: AvOptSetIntFn,
    av_opt_set_q: AvOptSetQFn,
    av_strerror: AvStrerrorFn,
    av_frame_alloc: AvFrameAllocFn,
    av_frame_free: AvFrameFreeFn,
    av_frame_unref: AvFrameUnrefFn,
    av_frame_get_buffer: AvFrameGetBufferFn,
    sws: Option<SwsFns>,
}

unsafe fn load_sym<T: Copy>(lib: &Library, name: &[u8]) -> std::result::Result<T, String> {
    lib.get::<T>(name).map(|s| *s).map_err(|_| {
        format!(
            "missing required FFmpeg symbol {}",
            String::from_utf8_lossy(&name[..name.len().saturating_sub(1)])
        )
    })
}

unsafe fn resolve_fns(bundle: &LibraryBundle) -> std::result::Result<Fns, String> {
    let avc = &bundle.avcodec;
    let avu = &bundle.avutil;
    let sws = match &bundle.swscale {
        Some(lib) => {
            let get = load_sym::<SwsGetContextFn>(lib, b"sws_getContext\0");
            let scale = load_sym::<SwsScaleFn>(lib, b"sws_scale\0");
            let free = load_sym::<SwsFreeContextFn>(lib, b"sws_freeContext\0");
            match (get, scale, free) {
                (Ok(get), Ok(scale), Ok(free)) => Some(SwsFns { get, scale, free }),
                _ => None,
            }
        }
        None => None,
    };
    Ok(Fns {
        avcodec_version: load_sym(avc, b"avcodec_version\0")?,
        avcodec_find_decoder: load_sym(avc, b"avcodec_find_decoder\0")?,
        avcodec_find_encoder: load_sym(avc, b"avcodec_find_encoder\0")?,
        avcodec_alloc_context3: load_sym(avc, b"avcodec_alloc_context3\0")?,
        avcodec_free_context: load_sym(avc, b"avcodec_free_context\0")?,
        avcodec_open2: load_sym(avc, b"avcodec_open2\0")?,
        avcodec_send_packet: load_sym(avc, b"avcodec_send_packet\0")?,
        avcodec_receive_frame: load_sym(avc, b"avcodec_receive_frame\0")?,
        avcodec_send_frame: load_sym(avc, b"avcodec_send_frame\0")?,
        avcodec_receive_packet: load_sym(avc, b"avcodec_receive_packet\0")?,
        avcodec_flush_buffers: load_sym(avc, b"avcodec_flush_buffers\0")?,
        av_packet_alloc: load_sym(avc, b"av_packet_alloc\0")?,
        av_packet_free: load_sym(avc, b"av_packet_free\0")?,
        av_packet_unref: load_sym(avc, b"av_packet_unref\0")?,
        av_new_packet: load_sym(avc, b"av_new_packet\0")?,
        avcodec_parameters_alloc: load_sym(avc, b"avcodec_parameters_alloc\0")?,
        avcodec_parameters_free: load_sym(avc, b"avcodec_parameters_free\0")?,
        avcodec_parameters_to_context: load_sym(avc, b"avcodec_parameters_to_context\0")?,
        avutil_version: load_sym(avu, b"avutil_version\0")?,
        av_opt_set_int: load_sym(avu, b"av_opt_set_int\0")?,
        av_opt_set_q: load_sym(avu, b"av_opt_set_q\0")?,
        av_strerror: load_sym(avu, b"av_strerror\0")?,
        av_frame_alloc: load_sym(avu, b"av_frame_alloc\0")?,
        av_frame_free: load_sym(avu, b"av_frame_free\0")?,
        av_frame_unref: load_sym(avu, b"av_frame_unref\0")?,
        av_frame_get_buffer: load_sym(avu, b"av_frame_get_buffer\0")?,
        sws,
    })
}

struct Libs {
    _avutil: Library,
    _avcodec: Library,
    _avformat: Option<Library>,
    _swscale: Option<Library>,
    fns: Fns,
}

impl Libs {
    fn av_error(&self, code: c_int) -> String {
        let mut buf = [0 as c_char; 256];
        let ret = unsafe { (self.fns.av_strerror)(code, buf.as_mut_ptr(), buf.len()) };
        if ret < 0 {
            return format!("FFmpeg error {code}");
        }
        unsafe { CStr::from_ptr(buf.as_ptr()) }
            .to_string_lossy()
            .into_owned()
    }
}

// ---------------------------------------------------------------------------
// Bridge
// ---------------------------------------------------------------------------

/// Loaded FFmpeg shared libraries plus resolved codec entry points.
pub struct FfmpegBridge {
    libs: Arc<Libs>,
    names: LoadedLibNames,
}

impl FfmpegBridge {
    /// Load FFmpeg from `M8_FFMPEG_DIR` (when set) or the system library search
    /// path. Fails with [`FFMPEG_UNAVAILABLE_PREFIX`] when the libraries are
    /// missing or outside the supported ABI range.
    pub fn load() -> Result<Self> {
        let dir = ffmpeg_dir_from_env();
        Self::load_with_dir(dir.as_deref())
    }

    /// Load FFmpeg strictly from `dir` (no system fallback). Useful for
    /// pinning a known-good build and for deterministic "not installed" tests.
    pub fn load_from_dir(dir: &Path) -> Result<Self> {
        Self::load_with_dir(Some(dir))
    }

    fn load_with_dir(dir: Option<&Path>) -> Result<Self> {
        let bundle = discover(dir).map_err(|msg| anyhow!("{FFMPEG_UNAVAILABLE_PREFIX} {msg}"))?;
        let fns = unsafe { resolve_fns(&bundle) }
            .map_err(|msg| anyhow!("{FFMPEG_UNAVAILABLE_PREFIX} {msg}"))?;
        let version = unsafe { (fns.avcodec_version)() };
        let major = (version >> 16) & 0xff;
        let names = bundle.names.clone();
        if !(AVCODEC_MIN_MAJOR..=AVCODEC_MAX_MAJOR).contains(&major) {
            bail!(
                "{FFMPEG_UNAVAILABLE_PREFIX} unsupported libavcodec major version {major} \
                 (loaded {}, supported {AVCODEC_MIN_MAJOR}-{AVCODEC_MAX_MAJOR})",
                names.avcodec.as_deref().unwrap_or("?")
            );
        }
        let LibraryBundle {
            avcodec,
            avformat,
            avutil,
            swscale,
            ..
        } = bundle;
        let libs = Arc::new(Libs {
            _avutil: avutil,
            _avcodec: avcodec,
            _avformat: avformat,
            _swscale: swscale,
            fns,
        });
        Ok(Self { libs, names })
    }

    /// Snapshot of what this bridge loaded. Always reports `available = true`.
    pub fn probe_info(&self) -> FfmpegProbe {
        let avcodec_version = unsafe { (self.libs.fns.avcodec_version)() };
        let avutil_version = unsafe { (self.libs.fns.avutil_version)() };
        let swscale = if self.libs.fns.sws.is_some() {
            self.names.swscale.clone()
        } else {
            None
        };
        FfmpegProbe {
            available: true,
            avcodec: self.names.avcodec.clone(),
            avformat: self.names.avformat.clone(),
            avutil: self.names.avutil.clone(),
            swscale,
            avcodec_version: Some(avcodec_version),
            avutil_version: Some(avutil_version),
            note: format!(
                "FFmpeg bridge loaded (libavcodec {})",
                format_av_version(avcodec_version)
            ),
        }
    }

    pub fn swscale_available(&self) -> bool {
        self.libs.fns.sws.is_some()
    }

    /// Which of the four supported codecs have a decoder/encoder in the loaded
    /// libavcodec. Always returns one entry per [`VideoCodec::ALL`] entry, in
    /// that order.
    pub fn list_codecs(&self) -> Vec<CodecSupport> {
        VideoCodec::ALL
            .iter()
            .map(|&codec| {
                let id = codec.av_codec_id();
                let decoder = unsafe { (self.libs.fns.avcodec_find_decoder)(id) }.is_null() == false;
                let encoder = unsafe { (self.libs.fns.avcodec_find_encoder)(id) }.is_null() == false;
                CodecSupport {
                    codec,
                    decoder,
                    encoder,
                }
            })
            .collect()
    }

    pub fn open_decoder(&self, codec: VideoCodec) -> Result<Decoder> {
        Decoder::new(self.libs.clone(), codec)
    }

    /// Open an encoder. With `codec` = h264/hevc/av1/vp9 this requires the
    /// matching encoder (libx264, libx265, libaom-av1/libsvtav1, libvpx-vp9)
    /// to be compiled into the loaded libavcodec.
    pub fn open_encoder(&self, codec: VideoCodec, config: &EncoderConfig) -> Result<Encoder> {
        Encoder::new(self.libs.clone(), codec, config)
    }
}

// ---------------------------------------------------------------------------
// Frame/packet data types
// ---------------------------------------------------------------------------

/// Tightly packed RGBA8 frame produced by swscale or the mock codec.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RgbaFrame {
    pub width: u32,
    pub height: u32,
    pub pts: Option<i64>,
    /// `width * height * 4` bytes, R,G,B,A order.
    pub data: Vec<u8>,
}

impl RgbaFrame {
    pub fn stride(&self) -> usize {
        self.width as usize * 4
    }

    pub fn pixel(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let off = y as usize * self.stride() + x as usize * 4;
        Some([self.data[off], self.data[off + 1], self.data[off + 2], self.data[off + 3]])
    }
}

/// Owned copy of a decoded/encoded AVFrame's planes. `linesize[i]` is the row
/// stride in bytes of `planes[i]`; only the planes valid for `format` are
/// present.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoFrameOwned {
    pub width: u32,
    pub height: u32,
    pub format: c_int,
    pub pts: Option<i64>,
    pub linesize: Vec<i32>,
    pub planes: Vec<Vec<u8>>,
}

/// One compressed packet emitted by an encoder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncodedPacket {
    pub data: Vec<u8>,
    pub pts: Option<i64>,
    pub dts: Option<i64>,
    pub keyframe: bool,
}

/// Row count for `plane` of an 8-bit `AVPixelFormat` frame; `None` when the
/// format is not one we can copy plane-by-plane. Keeping this list explicit
/// avoids ever reading past an AVFrame plane allocation.
fn plane_rows(format: c_int, plane: usize, height: usize) -> Option<usize> {
    let half = (height + 1) / 2;
    match format {
        AV_PIX_FMT_YUV420P | AV_PIX_FMT_YUVJ420P => match plane {
            0 => Some(height),
            1 | 2 => Some(half),
            _ => None,
        },
        AV_PIX_FMT_YUV422P | AV_PIX_FMT_YUVJ422P => match plane {
            0..=2 => Some(height),
            _ => None,
        },
        AV_PIX_FMT_YUV444P | AV_PIX_FMT_YUVJ444P => match plane {
            0..=2 => Some(height),
            _ => None,
        },
        AV_PIX_FMT_NV12 | AV_PIX_FMT_NV21 => match plane {
            0 => Some(height),
            1 => Some(half),
            _ => None,
        },
        AV_PIX_FMT_GRAY8
        | AV_PIX_FMT_RGBA
        | AV_PIX_FMT_BGRA
        | AV_PIX_FMT_ARGB
        | AV_PIX_FMT_ABGR
        | AV_PIX_FMT_RGB24
        | AV_PIX_FMT_BGR24 => (plane == 0).then_some(height),
        _ => None,
    }
}

struct SwsCache {
    ctx: *mut c_void,
    width: c_int,
    height: c_int,
    src_fmt: c_int,
    dst_fmt: c_int,
}

fn sws_ctx_for(
    cache: &mut Option<SwsCache>,
    libs: &Libs,
    width: c_int,
    height: c_int,
    src_fmt: c_int,
    dst_fmt: c_int,
) -> Result<*mut c_void> {
    let sws = libs
        .fns
        .sws
        .as_ref()
        .context("libswscale is unavailable (sws_getContext/sws_scale not resolved)")?;
    if let Some(cached) = cache.as_ref() {
        if cached.width == width
            && cached.height == height
            && cached.src_fmt == src_fmt
            && cached.dst_fmt == dst_fmt
        {
            return Ok(cached.ctx);
        }
    }
    if let Some(old) = cache.take() {
        unsafe { (sws.free)(old.ctx) };
    }
    let ctx = unsafe {
        (sws.get)(
            width,
            height,
            src_fmt,
            width,
            height,
            dst_fmt,
            SWS_BILINEAR,
            ptr::null(),
            ptr::null(),
            ptr::null(),
        )
    };
    if ctx.is_null() {
        bail!("sws_getContext failed for {width}x{height} format {src_fmt} -> format {dst_fmt}");
    }
    *cache = Some(SwsCache {
        ctx,
        width,
        height,
        src_fmt,
        dst_fmt,
    });
    Ok(ctx)
}

fn free_sws_cache(cache: Option<SwsCache>, libs: &Libs) {
    if let (Some(cached), Some(sws)) = (cache, libs.fns.sws.as_ref()) {
        unsafe { (sws.free)(cached.ctx) };
    }
}

// ---------------------------------------------------------------------------
// Decoder
// ---------------------------------------------------------------------------

enum RawStatus {
    Frame,
    Again,
    Eof,
}

/// Opened video decoder. Frames are owned copies, so the decoder can be reused
/// for the next packet immediately.
pub struct Decoder {
    libs: Arc<Libs>,
    codec: VideoCodec,
    ctx: *mut c_void,
    pkt: *mut c_void,
    frame: *mut c_void,
    sws: Option<SwsCache>,
    state: CodecState,
    flush_pending: bool,
    frames_out: u64,
}

impl Decoder {
    fn new(libs: Arc<Libs>, codec: VideoCodec) -> Result<Self> {
        let codec_ptr = unsafe { (libs.fns.avcodec_find_decoder)(codec.av_codec_id()) };
        if codec_ptr.is_null() {
            bail!(
                "no FFmpeg decoder for {} is present in the loaded libavcodec",
                codec.name()
            );
        }
        let ctx = unsafe { (libs.fns.avcodec_alloc_context3)(codec_ptr) };
        if ctx.is_null() {
            bail!("avcodec_alloc_context3 failed for {} decoder", codec.name());
        }
        let ret = unsafe { (libs.fns.avcodec_open2)(ctx, codec_ptr, ptr::null_mut()) };
        if ret < 0 {
            let msg = libs.av_error(ret);
            let mut ctx = ctx;
            unsafe { (libs.fns.avcodec_free_context)(&mut ctx) };
            bail!("avcodec_open2 failed for {} decoder: {msg}", codec.name());
        }
        let pkt = unsafe { (libs.fns.av_packet_alloc)() };
        let frame = unsafe { (libs.fns.av_frame_alloc)() };
        if pkt.is_null() || frame.is_null() {
            let mut pkt = pkt;
            let mut frame = frame;
            let mut ctx = ctx;
            unsafe {
                if !frame.is_null() {
                    (libs.fns.av_frame_free)(&mut frame);
                }
                if !pkt.is_null() {
                    (libs.fns.av_packet_free)(&mut pkt);
                }
                (libs.fns.avcodec_free_context)(&mut ctx);
            }
            bail!("failed to allocate AVPacket/AVFrame for {} decoder", codec.name());
        }
        Ok(Self {
            libs,
            codec,
            ctx,
            pkt,
            frame,
            sws: None,
            state: CodecState::Open,
            flush_pending: false,
            frames_out: 0,
        })
    }

    pub fn codec(&self) -> VideoCodec {
        self.codec
    }

    pub fn state(&self) -> CodecState {
        self.state
    }

    /// Number of frames handed out so far.
    pub fn frames_out(&self) -> u64 {
        self.frames_out
    }

    /// Queue one compressed packet. Returns an error while the decoder is
    /// draining/flushed (call [`Self::reset`]) or when the input queue is full
    /// (drain with [`Self::receive_frame`] first).
    pub fn send_packet(&mut self, data: &[u8], pts: Option<i64>) -> Result<()> {
        if self.state != CodecState::Open {
            bail!(
                "decoder is {:?}; call reset() before sending more packets",
                self.state
            );
        }
        if data.is_empty() {
            bail!("decoder packet payload is empty");
        }
        if data.len() > c_int::MAX as usize {
            bail!("decoder packet payload of {} bytes is too large", data.len());
        }
        unsafe {
            (self.libs.fns.av_packet_unref)(self.pkt);
            let ret = (self.libs.fns.av_new_packet)(self.pkt, data.len() as c_int);
            if ret < 0 {
                return Err(anyhow!(
                    "av_new_packet failed: {}",
                    self.libs.av_error(ret)
                ));
            }
            let p = self.pkt as *mut AvPacketLayout;
            if (*p).data.is_null() {
                return Err(anyhow!("av_new_packet returned a packet without storage"));
            }
            ptr::copy_nonoverlapping(data.as_ptr(), (*p).data, data.len());
            (*p).pts = pts.unwrap_or(AV_NOPTS_VALUE);
            (*p).dts = AV_NOPTS_VALUE;
            let ret = (self.libs.fns.avcodec_send_packet)(self.ctx, self.pkt);
            if ret == AVERROR_EAGAIN {
                bail!("decoder input queue is full: drain pending frames first");
            }
            if ret < 0 {
                return Err(anyhow!(
                    "avcodec_send_packet failed: {}",
                    self.libs.av_error(ret)
                ));
            }
        }
        Ok(())
    }

    /// Pull the next decoded frame in its native pixel format.
    /// `Ok(None)` means "more input needed" while `Open`, and end-of-stream
    /// after [`Self::flush`].
    pub fn receive_frame(&mut self) -> Result<Option<VideoFrameOwned>> {
        match self.receive_status()? {
            RawStatus::Frame => unsafe { self.copy_current_frame().map(Some) },
            RawStatus::Again | RawStatus::Eof => Ok(None),
        }
    }

    /// Pull the next decoded frame converted to RGBA8 via libswscale.
    pub fn receive_rgba(&mut self) -> Result<Option<RgbaFrame>> {
        if self.libs.fns.sws.is_none() {
            bail!(
                "libswscale is unavailable: RGBA conversion requires sws_getContext/sws_scale"
            );
        }
        if !matches!(self.receive_status()?, RawStatus::Frame) {
            return Ok(None);
        }
        let f = self.frame as *const AvFrameLayout;
        let (width, height, format, pts_raw) =
            unsafe { ((*f).width, (*f).height, (*f).format, (*f).pts) };
        if width <= 0 || height <= 0 {
            bail!("decoded frame has invalid dimensions {width}x{height}");
        }
        let w = width as usize;
        let h = height as usize;
        let sws_ctx = sws_ctx_for(
            &mut self.sws,
            &self.libs,
            width,
            height,
            format,
            AV_PIX_FMT_RGBA,
        )?;
        let mut data = vec![0u8; w * h * 4];
        let mut dst_ptrs: [*mut u8; 4] = [
            data.as_mut_ptr(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
        ];
        let dst_stride: [c_int; 4] = [(w * 4) as c_int, 0, 0, 0];
        let src_ptrs: [*const u8; 4] = unsafe {
            [
                (*f).data[0] as *const u8,
                (*f).data[1] as *const u8,
                (*f).data[2] as *const u8,
                (*f).data[3] as *const u8,
            ]
        };
        let src_stride: [c_int; 4] = unsafe {
            [
                (*f).linesize[0],
                (*f).linesize[1],
                (*f).linesize[2],
                (*f).linesize[3],
            ]
        };
        let sws = self.libs.fns.sws.as_ref().expect("checked above");
        let scaled = unsafe {
            (sws.scale)(
                sws_ctx,
                src_ptrs.as_ptr(),
                src_stride.as_ptr(),
                0,
                height,
                dst_ptrs.as_mut_ptr(),
                dst_stride.as_ptr(),
            )
        };
        if scaled != height {
            bail!(
                "sws_scale converted {scaled} of {height} rows (source format {format})"
            );
        }
        Ok(Some(RgbaFrame {
            width: width as u32,
            height: height as u32,
            pts: (pts_raw != AV_NOPTS_VALUE).then_some(pts_raw),
            data,
        }))
    }

    /// Convenience: send one packet and drain every frame it produces as RGBA.
    pub fn decode_to_rgba(&mut self, data: &[u8], pts: Option<i64>) -> Result<Vec<RgbaFrame>> {
        self.send_packet(data, pts)?;
        let mut out = Vec::new();
        while let Some(frame) = self.receive_rgba()? {
            out.push(frame);
        }
        Ok(out)
    }

    /// Signal end-of-stream. Remaining frames stay available through
    /// `receive_*` until it returns `Ok(None)` and the state becomes
    /// [`CodecState::Flushed`].
    pub fn flush(&mut self) -> Result<()> {
        match self.state {
            CodecState::Open => {}
            CodecState::Draining | CodecState::Flushed => return Ok(()),
        }
        self.state = CodecState::Draining;
        let ret = unsafe { (self.libs.fns.avcodec_send_packet)(self.ctx, ptr::null()) };
        if ret == 0 {
            self.flush_pending = false;
        } else if ret == AVERROR_EAGAIN {
            self.flush_pending = true;
        } else if ret == AVERROR_EOF {
            self.state = CodecState::Flushed;
            self.flush_pending = false;
        } else {
            self.state = CodecState::Open;
            return Err(anyhow!(
                "avcodec_send_packet(flush) failed: {}",
                self.libs.av_error(ret)
            ));
        }
        Ok(())
    }

    /// Discard buffered state and return to [`CodecState::Open`].
    pub fn reset(&mut self) {
        unsafe { (self.libs.fns.avcodec_flush_buffers)(self.ctx) };
        self.state = CodecState::Open;
        self.flush_pending = false;
    }

    fn receive_status(&mut self) -> Result<RawStatus> {
        unsafe {
            (self.libs.fns.av_frame_unref)(self.frame);
            let mut ret = (self.libs.fns.avcodec_receive_frame)(self.ctx, self.frame);
            if ret == 0 {
                self.frames_out += 1;
                return Ok(RawStatus::Frame);
            }
            if ret == AVERROR_EOF {
                self.state = CodecState::Flushed;
                self.flush_pending = false;
                return Ok(RawStatus::Eof);
            }
            if ret != AVERROR_EAGAIN {
                return Err(anyhow!(
                    "avcodec_receive_frame failed: {}",
                    self.libs.av_error(ret)
                ));
            }
            if self.flush_pending {
                let flushed = (self.libs.fns.avcodec_send_packet)(self.ctx, ptr::null());
                if flushed == 0 {
                    self.flush_pending = false;
                } else if flushed == AVERROR_EAGAIN {
                    return Ok(RawStatus::Again);
                } else if flushed == AVERROR_EOF {
                    self.state = CodecState::Flushed;
                    self.flush_pending = false;
                    return Ok(RawStatus::Eof);
                } else {
                    return Err(anyhow!(
                        "avcodec_send_packet(flush) failed: {}",
                        self.libs.av_error(flushed)
                    ));
                }
                (self.libs.fns.av_frame_unref)(self.frame);
                ret = (self.libs.fns.avcodec_receive_frame)(self.ctx, self.frame);
                if ret == 0 {
                    self.frames_out += 1;
                    return Ok(RawStatus::Frame);
                }
                if ret == AVERROR_EOF {
                    self.state = CodecState::Flushed;
                    return Ok(RawStatus::Eof);
                }
                if ret != AVERROR_EAGAIN {
                    return Err(anyhow!(
                        "avcodec_receive_frame failed: {}",
                        self.libs.av_error(ret)
                    ));
                }
            }
            Ok(RawStatus::Again)
        }
    }

    unsafe fn copy_current_frame(&self) -> Result<VideoFrameOwned> {
        let f = self.frame as *const AvFrameLayout;
        let width = (*f).width;
        let height = (*f).height;
        let format = (*f).format;
        let pts_raw = (*f).pts;
        if width <= 0 || height <= 0 {
            bail!("decoded frame has invalid dimensions {width}x{height}");
        }
        let mut planes = Vec::new();
        let mut linesizes = Vec::new();
        for plane_idx in 0..8 {
            let data = (*f).data[plane_idx];
            if data.is_null() {
                break;
            }
            let rows = plane_rows(format, plane_idx, height as usize).ok_or_else(|| {
                anyhow!(
                    "unsupported pixel format {format} for raw frame copy (plane {plane_idx}); \
                     use receive_rgba() to convert via swscale"
                )
            })?;
            let ls = (*f).linesize[plane_idx];
            if ls < 0 {
                bail!("frame plane {plane_idx} has negative linesize {ls}; not supported");
            }
            let stride = ls as usize;
            let mut plane = vec![0u8; stride * rows];
            for row in 0..rows {
                ptr::copy_nonoverlapping(
                    data.add(row * stride),
                    plane.as_mut_ptr().add(row * stride),
                    stride,
                );
            }
            planes.push(plane);
            linesizes.push(ls);
        }
        if planes.is_empty() {
            bail!("decoded frame has no plane data");
        }
        Ok(VideoFrameOwned {
            width: width as u32,
            height: height as u32,
            format,
            pts: (pts_raw != AV_NOPTS_VALUE).then_some(pts_raw),
            linesize: linesizes,
            planes,
        })
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        free_sws_cache(self.sws.take(), &self.libs);
        unsafe {
            if !self.frame.is_null() {
                (self.libs.fns.av_frame_free)(&mut self.frame);
            }
            if !self.pkt.is_null() {
                (self.libs.fns.av_packet_free)(&mut self.pkt);
            }
            if !self.ctx.is_null() {
                (self.libs.fns.avcodec_free_context)(&mut self.ctx);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Encoder
// ---------------------------------------------------------------------------

/// Encoder setup. `pixel_format` is the format the encoder accepts; RGBA input
/// is converted to it with swscale by [`Encoder::send_frame_rgba`].
#[derive(Debug, Clone)]
pub struct EncoderConfig {
    pub width: u32,
    pub height: u32,
    pub pixel_format: c_int,
    pub bit_rate: u64,
    pub gop_size: u32,
    pub max_b_frames: u32,
    pub time_base_num: i32,
    pub time_base_den: i32,
}

impl EncoderConfig {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            ..Self::default()
        }
    }
}

impl Default for EncoderConfig {
    fn default() -> Self {
        Self {
            width: 640,
            height: 360,
            pixel_format: AV_PIX_FMT_YUV420P,
            bit_rate: 2_000_000,
            gop_size: 30,
            max_b_frames: 0,
            time_base_num: 1,
            time_base_den: 30,
        }
    }
}

/// Opened video encoder.
pub struct Encoder {
    libs: Arc<Libs>,
    codec: VideoCodec,
    ctx: *mut c_void,
    pkt: *mut c_void,
    frame: *mut c_void,
    sws: Option<SwsCache>,
    config: EncoderConfig,
    state: CodecState,
    flush_pending: bool,
    packets_out: u64,
}

impl Encoder {
    fn new(libs: Arc<Libs>, codec: VideoCodec, config: &EncoderConfig) -> Result<Self> {
        if config.width == 0 || config.height == 0 {
            bail!(
                "encoder dimensions must be non-zero (got {}x{})",
                config.width,
                config.height
            );
        }
        if config.width > c_int::MAX as u32 || config.height > c_int::MAX as u32 {
            bail!("encoder dimensions {}x{} are too large", config.width, config.height);
        }
        if config.time_base_num <= 0 || config.time_base_den <= 0 {
            bail!(
                "encoder time base must be positive (got {}/{})",
                config.time_base_num,
                config.time_base_den
            );
        }
        let enc = unsafe { (libs.fns.avcodec_find_encoder)(codec.av_codec_id()) };
        if enc.is_null() {
            bail!(
                "no FFmpeg encoder for {} is present in the loaded libavcodec",
                codec.name()
            );
        }
        let mut params = unsafe { (libs.fns.avcodec_parameters_alloc)() };
        if params.is_null() {
            bail!("avcodec_parameters_alloc failed");
        }
        unsafe {
            let p = params as *mut AvCodecParametersLayout;
            (*p).codec_type = AVMEDIA_TYPE_VIDEO;
            (*p).codec_id = codec.av_codec_id();
            (*p).format = config.pixel_format;
            (*p).bit_rate = config.bit_rate.min(i64::MAX as u64) as i64;
            (*p).width = config.width as c_int;
            (*p).height = config.height as c_int;
        }
        let ctx = unsafe { (libs.fns.avcodec_alloc_context3)(enc) };
        if ctx.is_null() {
            unsafe { (libs.fns.avcodec_parameters_free)(&mut params) };
            bail!("avcodec_alloc_context3 failed for {} encoder", codec.name());
        }
        let ret = unsafe { (libs.fns.avcodec_parameters_to_context)(ctx, params) };
        unsafe { (libs.fns.avcodec_parameters_free)(&mut params) };
        if ret < 0 {
            let msg = libs.av_error(ret);
            let mut ctx = ctx;
            unsafe { (libs.fns.avcodec_free_context)(&mut ctx) };
            bail!(
                "avcodec_parameters_to_context failed for {} encoder: {msg}",
                codec.name()
            );
        }
        let ret = unsafe {
            (libs.fns.av_opt_set_q)(
                ctx,
                b"time_base\0".as_ptr() as *const c_char,
                AvRational {
                    num: config.time_base_num,
                    den: config.time_base_den,
                },
                0,
            )
        };
        if ret < 0 {
            let msg = libs.av_error(ret);
            let mut ctx = ctx;
            unsafe { (libs.fns.avcodec_free_context)(&mut ctx) };
            bail!(
                "failed to set time_base on {} encoder: {msg}",
                codec.name()
            );
        }
        unsafe {
            let _ = (libs.fns.av_opt_set_int)(
                ctx,
                b"g\0".as_ptr() as *const c_char,
                config.gop_size as i64,
                0,
            );
            let _ = (libs.fns.av_opt_set_int)(
                ctx,
                b"bf\0".as_ptr() as *const c_char,
                config.max_b_frames as i64,
                0,
            );
            let _ = (libs.fns.av_opt_set_int)(
                ctx,
                b"b\0".as_ptr() as *const c_char,
                config.bit_rate.min(i64::MAX as u64) as i64,
                0,
            );
        }
        let ret = unsafe { (libs.fns.avcodec_open2)(ctx, enc, ptr::null_mut()) };
        if ret < 0 {
            let msg = libs.av_error(ret);
            let mut ctx = ctx;
            unsafe { (libs.fns.avcodec_free_context)(&mut ctx) };
            bail!("avcodec_open2 failed for {} encoder: {msg}", codec.name());
        }
        let pkt = unsafe { (libs.fns.av_packet_alloc)() };
        let frame = unsafe { (libs.fns.av_frame_alloc)() };
        if pkt.is_null() || frame.is_null() {
            let mut pkt = pkt;
            let mut frame = frame;
            let mut ctx = ctx;
            unsafe {
                if !frame.is_null() {
                    (libs.fns.av_frame_free)(&mut frame);
                }
                if !pkt.is_null() {
                    (libs.fns.av_packet_free)(&mut pkt);
                }
                (libs.fns.avcodec_free_context)(&mut ctx);
            }
            bail!("failed to allocate AVPacket/AVFrame for {} encoder", codec.name());
        }
        Ok(Self {
            libs,
            codec,
            ctx,
            pkt,
            frame,
            sws: None,
            config: config.clone(),
            state: CodecState::Open,
            flush_pending: false,
            packets_out: 0,
        })
    }

    pub fn codec(&self) -> VideoCodec {
        self.codec
    }

    pub fn config(&self) -> &EncoderConfig {
        &self.config
    }

    pub fn state(&self) -> CodecState {
        self.state
    }

    pub fn packets_out(&self) -> u64 {
        self.packets_out
    }

    /// Convert an RGBA8 buffer to the encoder pixel format with libswscale and
    /// submit it as one frame.
    pub fn send_frame_rgba(&mut self, rgba: &[u8], pts: i64) -> Result<()> {
        if self.state != CodecState::Open {
            bail!(
                "encoder is {:?}; call reset() before sending more frames",
                self.state
            );
        }
        let width = self.config.width as c_int;
        let height = self.config.height as c_int;
        let expected = self.config.width as usize * self.config.height as usize * 4;
        if rgba.len() != expected {
            bail!(
                "RGBA frame has {} bytes, expected {expected} ({}x{}x4)",
                rgba.len(),
                self.config.width,
                self.config.height
            );
        }
        if self.libs.fns.sws.is_none() {
            bail!(
                "libswscale is unavailable: RGBA input conversion requires sws_getContext/sws_scale"
            );
        }
        let dst_fmt = self.config.pixel_format;
        let sws_ctx = sws_ctx_for(
            &mut self.sws,
            &self.libs,
            width,
            height,
            AV_PIX_FMT_RGBA,
            dst_fmt,
        )?;
        unsafe {
            (self.libs.fns.av_frame_unref)(self.frame);
            let f = self.frame as *mut AvFrameLayout;
            (*f).width = width;
            (*f).height = height;
            (*f).format = dst_fmt;
            let ret = (self.libs.fns.av_frame_get_buffer)(self.frame, 0);
            if ret < 0 {
                return Err(anyhow!(
                    "av_frame_get_buffer failed: {}",
                    self.libs.av_error(ret)
                ));
            }
            let src_ptrs: [*const u8; 4] = [rgba.as_ptr(), ptr::null(), ptr::null(), ptr::null()];
            let src_stride: [c_int; 4] = [width * 4, 0, 0, 0];
            let dst_ptrs: [*mut u8; 4] = [(*f).data[0], (*f).data[1], (*f).data[2], (*f).data[3]];
            let dst_stride: [c_int; 4] = [
                (*f).linesize[0],
                (*f).linesize[1],
                (*f).linesize[2],
                (*f).linesize[3],
            ];
            let sws = self.libs.fns.sws.as_ref().expect("checked above");
            let scaled = (sws.scale)(
                sws_ctx,
                src_ptrs.as_ptr(),
                src_stride.as_ptr(),
                0,
                height,
                dst_ptrs.as_ptr(),
                dst_stride.as_ptr(),
            );
            if scaled != height {
                return Err(anyhow!(
                    "sws_scale converted {scaled} of {height} rows (RGBA -> format {dst_fmt})"
                ));
            }
            (*f).pts = pts;
        }
        self.push_current_frame()
    }

    /// Submit an owned frame that already matches the encoder pixel format and
    /// dimensions (for example a frame pulled from a decoder).
    pub fn send_frame_owned(&mut self, frame: &VideoFrameOwned, pts: i64) -> Result<()> {
        if self.state != CodecState::Open {
            bail!(
                "encoder is {:?}; call reset() before sending more frames",
                self.state
            );
        }
        if frame.width != self.config.width || frame.height != self.config.height {
            bail!(
                "frame is {}x{} but encoder expects {}x{}",
                frame.width,
                frame.height,
                self.config.width,
                self.config.height
            );
        }
        if frame.format != self.config.pixel_format {
            bail!(
                "frame format {} does not match encoder pixel format {}; \
                 use send_frame_rgba() for conversion",
                frame.format,
                self.config.pixel_format
            );
        }
        let height = self.config.height as usize;
        unsafe {
            (self.libs.fns.av_frame_unref)(self.frame);
            let f = self.frame as *mut AvFrameLayout;
            (*f).width = self.config.width as c_int;
            (*f).height = self.config.height as c_int;
            (*f).format = frame.format;
            let ret = (self.libs.fns.av_frame_get_buffer)(self.frame, 0);
            if ret < 0 {
                return Err(anyhow!(
                    "av_frame_get_buffer failed: {}",
                    self.libs.av_error(ret)
                ));
            }
            for (plane_idx, plane) in frame.planes.iter().enumerate() {
                if plane_idx >= 8 {
                    bail!(
                        "frame has too many planes ({}) for an AVFrame",
                        frame.planes.len()
                    );
                }
                let rows = plane_rows(frame.format, plane_idx, height).ok_or_else(|| {
                    anyhow!(
                        "unsupported pixel format {} for frame plane {plane_idx}",
                        frame.format
                    )
                })?;
                let stride_signed = frame.linesize.get(plane_idx).copied().unwrap_or(0);
                if stride_signed <= 0 {
                    bail!("frame plane {plane_idx} has invalid linesize {stride_signed}");
                }
                let stride = stride_signed as usize;
                if (*f).data[plane_idx].is_null() {
                    bail!("encoder frame buffer for plane {plane_idx} is null");
                }
                let dst = (*f).data[plane_idx];
                let dst_stride = (*f).linesize[plane_idx];
                if dst_stride <= 0 {
                    bail!("encoder frame plane {plane_idx} has invalid linesize {dst_stride}");
                }
                let dst_stride = dst_stride as usize;
                for row in 0..rows {
                    let src_off = row * stride;
                    if src_off + stride > plane.len() {
                        bail!(
                            "frame plane {plane_idx} is too small ({} bytes) for {rows} rows of {stride} bytes",
                            plane.len()
                        );
                    }
                    ptr::copy_nonoverlapping(
                        plane.as_ptr().add(src_off),
                        dst.add(row * dst_stride),
                        stride,
                    );
                }
            }
            (*f).pts = pts;
        }
        self.push_current_frame()
    }

    fn push_current_frame(&mut self) -> Result<()> {
        let ret = unsafe { (self.libs.fns.avcodec_send_frame)(self.ctx, self.frame as *const c_void) };
        if ret == 0 {
            Ok(())
        } else if ret == AVERROR_EAGAIN {
            bail!("encoder input queue is full: drain pending packets first");
        } else {
            Err(anyhow!(
                "avcodec_send_frame failed: {}",
                self.libs.av_error(ret)
            ))
        }
    }

    /// Pull the next encoded packet. `Ok(None)` means "more frames needed"
    /// while `Open`, and end-of-stream after [`Self::flush`].
    pub fn receive_packet(&mut self) -> Result<Option<EncodedPacket>> {
        if self.state == CodecState::Flushed {
            return Ok(None);
        }
        loop {
            unsafe {
                let ret = (self.libs.fns.avcodec_receive_packet)(self.ctx, self.pkt);
                if ret == 0 {
                    let p = self.pkt as *const AvPacketLayout;
                    let size = (*p).size;
                    let data_ptr = (*p).data;
                    if size < 0 || (size > 0 && data_ptr.is_null()) {
                        (self.libs.fns.av_packet_unref)(self.pkt);
                        bail!("FFmpeg returned an invalid encoded packet");
                    }
                    let data = if size == 0 {
                        Vec::new()
                    } else {
                        std::slice::from_raw_parts(data_ptr, size as usize).to_vec()
                    };
                    let pts_raw = (*p).pts;
                    let dts_raw = (*p).dts;
                    let flags = (*p).flags;
                    (self.libs.fns.av_packet_unref)(self.pkt);
                    self.packets_out += 1;
                    return Ok(Some(EncodedPacket {
                        data,
                        pts: (pts_raw != AV_NOPTS_VALUE).then_some(pts_raw),
                        dts: (dts_raw != AV_NOPTS_VALUE).then_some(dts_raw),
                        keyframe: (flags & AV_PKT_FLAG_KEY) != 0,
                    }));
                }
                if ret == AVERROR_EOF {
                    self.state = CodecState::Flushed;
                    self.flush_pending = false;
                    return Ok(None);
                }
                if ret == AVERROR_EAGAIN {
                    if self.flush_pending {
                        let flushed = (self.libs.fns.avcodec_send_frame)(self.ctx, ptr::null());
                        if flushed == 0 {
                            self.flush_pending = false;
                            continue;
                        }
                        if flushed == AVERROR_EOF {
                            self.state = CodecState::Flushed;
                            self.flush_pending = false;
                            return Ok(None);
                        }
                        if flushed == AVERROR_EAGAIN {
                            return Ok(None);
                        }
                        return Err(anyhow!(
                            "avcodec_send_frame(flush) failed: {}",
                            self.libs.av_error(flushed)
                        ));
                    }
                    return Ok(None);
                }
                return Err(anyhow!(
                    "avcodec_receive_packet failed: {}",
                    self.libs.av_error(ret)
                ));
            }
        }
    }

    /// Convenience: submit one RGBA frame and drain every packet it produces.
    pub fn encode_rgba(&mut self, rgba: &[u8], pts: i64) -> Result<Vec<EncodedPacket>> {
        self.send_frame_rgba(rgba, pts)?;
        let mut out = Vec::new();
        while let Some(packet) = self.receive_packet()? {
            out.push(packet);
        }
        Ok(out)
    }

    /// Signal end-of-stream. Remaining packets stay available through
    /// [`Self::receive_packet`] until it returns `Ok(None)` and the state
    /// becomes [`CodecState::Flushed`].
    pub fn flush(&mut self) -> Result<()> {
        match self.state {
            CodecState::Open => {}
            CodecState::Draining | CodecState::Flushed => return Ok(()),
        }
        self.state = CodecState::Draining;
        let ret = unsafe { (self.libs.fns.avcodec_send_frame)(self.ctx, ptr::null()) };
        if ret == 0 {
            self.flush_pending = false;
        } else if ret == AVERROR_EAGAIN {
            self.flush_pending = true;
        } else if ret == AVERROR_EOF {
            self.state = CodecState::Flushed;
            self.flush_pending = false;
        } else {
            self.state = CodecState::Open;
            return Err(anyhow!(
                "avcodec_send_frame(flush) failed: {}",
                self.libs.av_error(ret)
            ));
        }
        Ok(())
    }

    /// Discard buffered state and return to [`CodecState::Open`].
    pub fn reset(&mut self) {
        unsafe { (self.libs.fns.avcodec_flush_buffers)(self.ctx) };
        self.state = CodecState::Open;
        self.flush_pending = false;
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        free_sws_cache(self.sws.take(), &self.libs);
        unsafe {
            if !self.frame.is_null() {
                (self.libs.fns.av_frame_free)(&mut self.frame);
            }
            if !self.pkt.is_null() {
                (self.libs.fns.av_packet_free)(&mut self.pkt);
            }
            if !self.ctx.is_null() {
                (self.libs.fns.avcodec_free_context)(&mut self.ctx);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Mock decoder (FFmpeg-free state model for tests and fallbacks)
// ---------------------------------------------------------------------------

/// Deterministic in-memory codec models that follow the same lifecycle as the
/// real [`Decoder`] but need no FFmpeg libraries.
pub mod mock {
    use super::*;
    use std::collections::VecDeque;

    /// One frame per packet: every pixel is filled with `[first, middle, last, 255]`
    /// taken from the packet bytes, and `pts` is copied through.
    pub struct MockDecoder {
        codec: VideoCodec,
        width: u32,
        height: u32,
        state: CodecState,
        queue: VecDeque<RgbaFrame>,
        packets_sent: u64,
        frames_received: u64,
    }

    impl MockDecoder {
        pub fn new(codec: VideoCodec, width: u32, height: u32) -> Self {
            Self {
                codec,
                width,
                height,
                state: CodecState::Open,
                queue: VecDeque::new(),
                packets_sent: 0,
                frames_received: 0,
            }
        }

        pub fn codec(&self) -> VideoCodec {
            self.codec
        }

        pub fn state(&self) -> CodecState {
            self.state
        }

        pub fn packets_sent(&self) -> u64 {
            self.packets_sent
        }

        pub fn frames_received(&self) -> u64 {
            self.frames_received
        }

        pub fn send_packet(&mut self, data: &[u8], pts: Option<i64>) -> Result<()> {
            if self.state != CodecState::Open {
                bail!(
                    "mock decoder is {:?}; call reset() before sending more packets",
                    self.state
                );
            }
            if data.is_empty() {
                bail!("mock decoder packet payload is empty");
            }
            let pixel = [data[0], data[data.len() / 2], data[data.len() - 1], 0xff];
            let mut rgba = Vec::with_capacity(self.width as usize * self.height as usize * 4);
            for _ in 0..self.width as usize * self.height as usize {
                rgba.extend_from_slice(&pixel);
            }
            self.queue.push_back(RgbaFrame {
                width: self.width,
                height: self.height,
                pts,
                data: rgba,
            });
            self.packets_sent += 1;
            Ok(())
        }

        pub fn receive_rgba(&mut self) -> Result<Option<RgbaFrame>> {
            if let Some(frame) = self.queue.pop_front() {
                self.frames_received += 1;
                return Ok(Some(frame));
            }
            if self.state == CodecState::Draining {
                self.state = CodecState::Flushed;
            }
            Ok(None)
        }

        pub fn receive_frame(&mut self) -> Result<Option<VideoFrameOwned>> {
            let Some(frame) = self.receive_rgba()? else {
                return Ok(None);
            };
            let stride = frame.width as i32 * 4;
            Ok(Some(VideoFrameOwned {
                width: frame.width,
                height: frame.height,
                format: AV_PIX_FMT_RGBA,
                pts: frame.pts,
                linesize: vec![stride],
                planes: vec![frame.data],
            }))
        }

        pub fn decode_to_rgba(&mut self, data: &[u8], pts: Option<i64>) -> Result<Vec<RgbaFrame>> {
            self.send_packet(data, pts)?;
            let mut out = Vec::new();
            while let Some(frame) = self.receive_rgba()? {
                out.push(frame);
            }
            Ok(out)
        }

        pub fn flush(&mut self) {
            if self.state == CodecState::Open {
                self.state = CodecState::Draining;
            }
        }

        pub fn reset(&mut self) {
            self.state = CodecState::Open;
            self.queue.clear();
        }
    }
}
