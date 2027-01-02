// SPDX-License-Identifier: GPL-3.0-or-later
//! Camera2 and AudioRecord host state for M8.
//!
//! Camera side: [`CameraManager`] enumerates host cameras and gates `open` on
//! `android.permission.CAMERA`. A [`CameraDevice`] hands out a [`CaptureSession`]
//! whose state machine mirrors Camera2 (`configure` -> repeating request ->
//! `next_preview_frame`). Preview frames are synthetic RGBA gradients with
//! monotonic timestamps; no real camera hardware is touched.
//!
//! Audio side: [`AudioRecord`] models `android.media.AudioRecord` (PCM16 only)
//! with a bounded ring buffer and a [`SineTone`] microphone simulator.
//! [`AudioRecordHost`] adds permission gating, integer handles, and the native
//! HLE signature table ([`AUDIO_RECORD_HLE_SIGNATURES`]) with a small dispatcher.
//!
//! [`CameraAudioHost`] bundles both for runtime integration.
//!
//! Pure `std`, no external dependencies and no platform syscalls.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;

// ---------------------------------------------------------------------------
// Permissions
// ---------------------------------------------------------------------------

/// `android.permission.CAMERA`
pub const PERMISSION_CAMERA: &str = "android.permission.CAMERA";
/// `android.permission.RECORD_AUDIO`
pub const PERMISSION_RECORD_AUDIO: &str = "android.permission.RECORD_AUDIO";

/// Set of granted runtime permissions plus check/denial counters.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PermissionGate {
    granted: BTreeSet<String>,
    checks: u64,
    denials: u64,
}

impl PermissionGate {
    pub fn new() -> Self {
        Self::default()
    }

    /// Grant a permission (runtime-grant equivalent).
    pub fn grant(&mut self, permission: &str) {
        self.granted.insert(permission.to_string());
    }

    /// Revoke a permission.
    pub fn revoke(&mut self, permission: &str) {
        self.granted.remove(permission);
    }

    /// Grant both media permissions used by this module.
    pub fn grant_all_media(&mut self) {
        self.grant(PERMISSION_CAMERA);
        self.grant(PERMISSION_RECORD_AUDIO);
    }

    /// Whether the permission is currently granted.
    pub fn is_granted(&self, permission: &str) -> bool {
        self.granted.contains(permission)
    }

    /// Check a permission and record the attempt (denials are counted).
    pub fn check(&mut self, permission: &str) -> bool {
        self.checks += 1;
        if self.granted.contains(permission) {
            true
        } else {
            self.denials += 1;
            false
        }
    }

    /// Granted permissions in sorted order.
    pub fn granted(&self) -> Vec<&str> {
        self.granted.iter().map(|s| s.as_str()).collect()
    }

    /// Total permission checks performed.
    pub fn checks(&self) -> u64 {
        self.checks
    }

    /// Total permission checks that were denied.
    pub fn denials(&self) -> u64 {
        self.denials
    }
}

// ---------------------------------------------------------------------------
// Camera2
// ---------------------------------------------------------------------------

/// `CameraMetadata.LENS_FACING_FRONT`
pub const LENS_FACING_FRONT: i32 = 0;
/// `CameraMetadata.LENS_FACING_BACK`
pub const LENS_FACING_BACK: i32 = 1;
/// `CameraMetadata.LENS_FACING_EXTERNAL`
pub const LENS_FACING_EXTERNAL: i32 = 2;

/// `CameraDevice.TEMPLATE_PREVIEW`
pub const TEMPLATE_PREVIEW: i32 = 1;
/// `CameraDevice.TEMPLATE_STILL_CAPTURE`
pub const TEMPLATE_STILL_CAPTURE: i32 = 2;
/// `CameraDevice.TEMPLATE_RECORD`
pub const TEMPLATE_RECORD: i32 = 3;
/// `CameraDevice.TEMPLATE_VIDEO_SNAPSHOT`
pub const TEMPLATE_VIDEO_SNAPSHOT: i32 = 4;
/// `CameraDevice.TEMPLATE_ZERO_SHUTTER_LAG`
pub const TEMPLATE_ZERO_SHUTTER_LAG: i32 = 5;
/// `CameraDevice.TEMPLATE_MANUAL`
pub const TEMPLATE_MANUAL: i32 = 6;

/// `CameraAccessException.CAMERA_DISABLED`
pub const CAMERA_ERROR_DISABLED: i32 = 1;
/// `CameraAccessException.CAMERA_DISCONNECTED`
pub const CAMERA_ERROR_DISCONNECTED: i32 = 2;
/// `CameraAccessException.CAMERA_ERROR`
pub const CAMERA_ERROR_DEVICE: i32 = 3;
/// `CameraAccessException.CAMERA_IN_USE`
pub const CAMERA_ERROR_IN_USE: i32 = 4;
/// `CameraAccessException.MAX_CAMERAS_IN_USE`
pub const CAMERA_ERROR_MAX_IN_USE: i32 = 5;
/// Host representation of `SecurityException` for a missing `CAMERA` grant.
pub const CAMERA_PERMISSION_DENIED: i32 = -1;
/// Host representation of `IllegalArgumentException` for bad arguments/states.
pub const CAMERA_ERROR_INVALID_ARGUMENT: i32 = -2;

/// Largest synthetic frame the host will allocate (4096x2160 RGBA).
pub const MAX_FRAME_PIXELS: u64 = 4096 * 2160;

/// Errors surfaced by the camera host, mapped to `CameraAccessException` codes
/// where Android defines one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CameraError {
    PermissionDenied,
    InvalidCameraId(String),
    Disabled,
    Disconnected,
    DeviceError,
    CameraInUse,
    MaxCamerasInUse,
    InvalidTemplate(i32),
    InvalidRepeatingTemplate(i32),
    /// The named state (e.g. `"idle"`, `"configured"`, `"active"`, `"closed"`)
    /// does not allow the operation.
    InvalidState(&'static str),
    InvalidOutput(String),
    FrameTooLarge { width: u32, height: u32 },
}

impl CameraError {
    /// `CameraAccessException`-compatible code (`CAMERA_ERROR_*`), or a negative
    /// host code for argument/permission failures.
    pub fn code(&self) -> i32 {
        match self {
            CameraError::Disabled => CAMERA_ERROR_DISABLED,
            CameraError::Disconnected => CAMERA_ERROR_DISCONNECTED,
            CameraError::DeviceError => CAMERA_ERROR_DEVICE,
            CameraError::CameraInUse => CAMERA_ERROR_IN_USE,
            CameraError::MaxCamerasInUse => CAMERA_ERROR_MAX_IN_USE,
            CameraError::PermissionDenied => CAMERA_PERMISSION_DENIED,
            CameraError::InvalidCameraId(_)
            | CameraError::InvalidTemplate(_)
            | CameraError::InvalidRepeatingTemplate(_)
            | CameraError::InvalidState(_)
            | CameraError::InvalidOutput(_)
            | CameraError::FrameTooLarge { .. } => CAMERA_ERROR_INVALID_ARGUMENT,
        }
    }

    /// Stable symbolic name for diagnostics.
    pub fn name(&self) -> &'static str {
        match self {
            CameraError::PermissionDenied => "PERMISSION_DENIED",
            CameraError::InvalidCameraId(_) => "INVALID_CAMERA_ID",
            CameraError::Disabled => "CAMERA_DISABLED",
            CameraError::Disconnected => "CAMERA_DISCONNECTED",
            CameraError::DeviceError => "CAMERA_ERROR",
            CameraError::CameraInUse => "CAMERA_IN_USE",
            CameraError::MaxCamerasInUse => "MAX_CAMERAS_IN_USE",
            CameraError::InvalidTemplate(_) => "INVALID_TEMPLATE",
            CameraError::InvalidRepeatingTemplate(_) => "INVALID_REPEATING_TEMPLATE",
            CameraError::InvalidState(_) => "INVALID_STATE",
            CameraError::InvalidOutput(_) => "INVALID_OUTPUT",
            CameraError::FrameTooLarge { .. } => "FRAME_TOO_LARGE",
        }
    }
}

impl fmt::Display for CameraError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CameraError::PermissionDenied => write!(f, "CAMERA permission not granted"),
            CameraError::InvalidCameraId(id) => write!(f, "unknown camera id '{id}'"),
            CameraError::Disabled => write!(f, "camera disabled"),
            CameraError::Disconnected => write!(f, "camera disconnected"),
            CameraError::DeviceError => write!(f, "camera device error"),
            CameraError::CameraInUse => write!(f, "camera already in use"),
            CameraError::MaxCamerasInUse => write!(f, "too many open cameras"),
            CameraError::InvalidTemplate(t) => write!(f, "invalid capture template {t}"),
            CameraError::InvalidRepeatingTemplate(t) => {
                write!(f, "template {t} cannot be used as a repeating request")
            }
            CameraError::InvalidState(s) => write!(f, "operation not allowed in state '{s}'"),
            CameraError::InvalidOutput(msg) => write!(f, "invalid output configuration: {msg}"),
            CameraError::FrameTooLarge { width, height } => {
                write!(f, "frame {width}x{height} exceeds synthetic frame limit")
            }
        }
    }
}

impl std::error::Error for CameraError {}

/// Hardware level reported in [`CameraCharacteristics`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraHardwareLevel {
    Legacy,
    Limited,
    Full,
    Level3,
}

impl CameraHardwareLevel {
    /// `CameraMetadata.INFO_SUPPORTED_HARDWARE_LEVEL_*`
    pub fn as_i32(self) -> i32 {
        match self {
            CameraHardwareLevel::Limited => 0,
            CameraHardwareLevel::Full => 1,
            CameraHardwareLevel::Legacy => 2,
            CameraHardwareLevel::Level3 => 3,
        }
    }
}

/// Static description of one host camera.
#[derive(Clone, Debug, PartialEq)]
pub struct CameraCharacteristics {
    pub id: String,
    pub lens_facing: i32,
    pub sensor_width: u32,
    pub sensor_height: u32,
    pub preview_sizes: Vec<(u32, u32)>,
    pub max_fps: u32,
    pub flash_available: bool,
    pub hardware_level: CameraHardwareLevel,
    pub supported_templates: Vec<i32>,
    pub focal_length_mm: f32,
}

impl CameraCharacteristics {
    /// Default synthetic back camera.
    pub fn default_back(id: &str) -> Self {
        Self {
            id: id.to_string(),
            lens_facing: LENS_FACING_BACK,
            sensor_width: 4032,
            sensor_height: 3024,
            preview_sizes: vec![(1920, 1080), (1280, 720), (640, 480)],
            max_fps: 60,
            flash_available: true,
            hardware_level: CameraHardwareLevel::Full,
            supported_templates: all_templates(),
            focal_length_mm: 4.3,
        }
    }

    /// Default synthetic front camera.
    pub fn default_front(id: &str) -> Self {
        Self {
            id: id.to_string(),
            lens_facing: LENS_FACING_FRONT,
            sensor_width: 3264,
            sensor_height: 2448,
            preview_sizes: vec![(1280, 720), (640, 480)],
            max_fps: 30,
            flash_available: false,
            hardware_level: CameraHardwareLevel::Limited,
            supported_templates: all_templates(),
            focal_length_mm: 3.2,
        }
    }

    /// Whether the camera advertises a capture template.
    pub fn supports_template(&self, template: i32) -> bool {
        self.supported_templates.contains(&template)
    }
}

fn all_templates() -> Vec<i32> {
    vec![
        TEMPLATE_PREVIEW,
        TEMPLATE_STILL_CAPTURE,
        TEMPLATE_RECORD,
        TEMPLATE_VIDEO_SNAPSHOT,
        TEMPLATE_ZERO_SHUTTER_LAG,
        TEMPLATE_MANUAL,
    ]
}

/// State of an open [`CameraDevice`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraDeviceState {
    Opened,
    Closed,
    Disconnected,
    Error,
}

impl CameraDeviceState {
    pub fn name(self) -> &'static str {
        match self {
            CameraDeviceState::Opened => "opened",
            CameraDeviceState::Closed => "closed",
            CameraDeviceState::Disconnected => "disconnected",
            CameraDeviceState::Error => "error",
        }
    }
}

/// State of a [`CaptureSession`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureSessionState {
    Idle,
    Configured,
    Active,
    Closed,
}

impl CaptureSessionState {
    pub fn name(self) -> &'static str {
        match self {
            CaptureSessionState::Idle => "idle",
            CaptureSessionState::Configured => "configured",
            CaptureSessionState::Active => "active",
            CaptureSessionState::Closed => "closed",
        }
    }
}

/// Build a [`CaptureRequest`] from one of the `TEMPLATE_*` constants.
#[derive(Clone, Debug, PartialEq)]
pub struct CaptureRequest {
    pub template: i32,
    pub template_name: &'static str,
    /// Target frame-rate range in frames per second; `(0, 0)` means automatic.
    pub fps_range: (u32, u32),
    pub auto_focus: bool,
    pub flash: bool,
    pub video_stabilization: bool,
    /// Whether the request may be submitted as the repeating request.
    pub repeating_capable: bool,
}

impl CaptureRequest {
    /// Create a request preset for `template`, or `InvalidTemplate` for an
    /// unknown id.
    pub fn from_template(template: i32) -> Result<Self, CameraError> {
        let (name, fps_range, auto_focus, flash, video_stabilization, repeating_capable) =
            match template {
                TEMPLATE_PREVIEW => ("TEMPLATE_PREVIEW", (15, 30), true, false, false, true),
                TEMPLATE_STILL_CAPTURE => {
                    ("TEMPLATE_STILL_CAPTURE", (0, 0), true, true, false, false)
                }
                TEMPLATE_RECORD => ("TEMPLATE_RECORD", (30, 30), true, false, true, true),
                TEMPLATE_VIDEO_SNAPSHOT => {
                    ("TEMPLATE_VIDEO_SNAPSHOT", (15, 30), true, false, true, true)
                }
                TEMPLATE_ZERO_SHUTTER_LAG => {
                    ("TEMPLATE_ZERO_SHUTTER_LAG", (15, 30), true, false, false, true)
                }
                TEMPLATE_MANUAL => ("TEMPLATE_MANUAL", (0, 0), false, false, false, true),
                other => return Err(CameraError::InvalidTemplate(other)),
            };
        Ok(Self {
            template,
            template_name: name,
            fps_range,
            auto_focus,
            flash,
            video_stabilization,
            repeating_capable,
        })
    }
}

/// Name of a `TEMPLATE_*` constant, if valid.
pub fn template_name(template: i32) -> Option<&'static str> {
    CaptureRequest::from_template(template).ok().map(|r| r.template_name)
}

/// Kind of output surface registered with a [`CaptureSession`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurfaceKind {
    Preview,
    StillCapture,
    VideoRecord,
    Analysis,
}

/// Pixel layout of synthetic camera frames. Only packed RGBA8888 is produced.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixelFormat {
    Rgba8888,
}

impl PixelFormat {
    pub fn bytes_per_pixel(self) -> usize {
        match self {
            PixelFormat::Rgba8888 => 4,
        }
    }
}

/// One configured capture output (the host-side equivalent of a `Surface`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaptureOutput {
    pub kind: SurfaceKind,
    pub width: u32,
    pub height: u32,
    pub format: PixelFormat,
}

impl CaptureOutput {
    pub fn preview(width: u32, height: u32) -> Self {
        Self {
            kind: SurfaceKind::Preview,
            width,
            height,
            format: PixelFormat::Rgba8888,
        }
    }

    pub fn still(width: u32, height: u32) -> Self {
        Self {
            kind: SurfaceKind::StillCapture,
            width,
            height,
            format: PixelFormat::Rgba8888,
        }
    }

    pub fn video(width: u32, height: u32) -> Self {
        Self {
            kind: SurfaceKind::VideoRecord,
            width,
            height,
            format: PixelFormat::Rgba8888,
        }
    }

    /// Validate dimensions and budget against [`MAX_FRAME_PIXELS`].
    pub fn validate(&self) -> Result<(), CameraError> {
        if self.width == 0 || self.height == 0 {
            return Err(CameraError::InvalidOutput(
                "output dimensions must be non-zero".to_string(),
            ));
        }
        let pixels = self.width as u64 * self.height as u64;
        if pixels > MAX_FRAME_PIXELS {
            return Err(CameraError::FrameTooLarge {
                width: self.width,
                height: self.height,
            });
        }
        Ok(())
    }
}

/// Synthetic frame produced by the camera host, RGBA8888 row-major.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviewFrame {
    pub width: u32,
    pub height: u32,
    pub format: PixelFormat,
    pub frame_number: u64,
    pub timestamp_ns: u64,
    /// `width * height * 4` bytes, RGBA8888.
    pub data: Vec<u8>,
}

impl PreviewFrame {
    /// RGBA pixel at `(x, y)`, if in bounds.
    pub fn pixel(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let idx = ((y as usize) * (self.width as usize) + x as usize) * 4;
        let data = &self.data;
        if idx + 4 > data.len() {
            return None;
        }
        Some([data[idx], data[idx + 1], data[idx + 2], data[idx + 3]])
    }
}

/// Generate a synthetic RGBA gradient frame.
///
/// Red ramps with `x`, green ramps with `y`, blue is a phase that shifts with
/// `timestamp_ns` milliseconds and `frame_number`, alpha is always 255. The
/// result is deterministic for identical arguments.
pub fn generate_gradient_rgba(
    width: u32,
    height: u32,
    frame_number: u64,
    timestamp_ns: u64,
) -> Result<Vec<u8>, CameraError> {
    if width == 0 || height == 0 {
        return Err(CameraError::InvalidOutput(
            "frame dimensions must be non-zero".to_string(),
        ));
    }
    let pixels = width as u64 * height as u64;
    if pixels > MAX_FRAME_PIXELS {
        return Err(CameraError::FrameTooLarge { width, height });
    }
    let denom_x = width.saturating_sub(1).max(1);
    let denom_y = height.saturating_sub(1).max(1);
    let phase = ((timestamp_ns / 1_000_000) as u32).wrapping_add((frame_number as u32).wrapping_mul(7));
    let mut data = Vec::with_capacity((pixels as usize) * 4);
    for y in 0..height {
        let g = ((y * 255) / denom_y) as u8;
        for x in 0..width {
            let r = ((x * 255) / denom_x) as u8;
            let b = (((x + y).wrapping_add(phase)) & 0xFF) as u8;
            data.extend_from_slice(&[r, g, b, 255]);
        }
    }
    Ok(data)
}

const DEFAULT_FRAME_PERIOD_NS: u64 = 33_333_333; // 30 fps
const SESSION_CLOCK_START_NS: u64 = 1_000_000_000; // 1 s boot-time baseline

fn frame_period_ns(fps: u32) -> u64 {
    if fps == 0 {
        DEFAULT_FRAME_PERIOD_NS
    } else {
        1_000_000_000 / fps as u64
    }
}

/// Open camera device; creates [`CaptureSession`]s and request presets.
#[derive(Clone, Debug)]
pub struct CameraDevice {
    id: String,
    characteristics: CameraCharacteristics,
    state: CameraDeviceState,
}

impl CameraDevice {
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn characteristics(&self) -> &CameraCharacteristics {
        &self.characteristics
    }

    pub fn state(&self) -> CameraDeviceState {
        self.state
    }

    /// Open a capture session on this device. Requires an `Opened` device.
    pub fn create_capture_session(&mut self) -> Result<CaptureSession, CameraError> {
        match self.state {
            CameraDeviceState::Opened => Ok(CaptureSession::new(self.id.clone())),
            CameraDeviceState::Closed | CameraDeviceState::Disconnected => {
                Err(CameraError::Disconnected)
            }
            CameraDeviceState::Error => Err(CameraError::DeviceError),
        }
    }

    /// Build a request preset for `template` (requires an `Opened` device).
    pub fn create_capture_request(&self, template: i32) -> Result<CaptureRequest, CameraError> {
        match self.state {
            CameraDeviceState::Opened => {
                if !self.characteristics.supports_template(template) {
                    // Unknown ids are also rejected by from_template; a known
                    // but unsupported template is reported the same way.
                    return Err(CameraError::InvalidTemplate(template));
                }
                CaptureRequest::from_template(template)
            }
            CameraDeviceState::Closed | CameraDeviceState::Disconnected => {
                Err(CameraError::Disconnected)
            }
            CameraDeviceState::Error => Err(CameraError::DeviceError),
        }
    }

    /// Close the device; all later session/request creation fails as disconnected.
    pub fn close(&mut self) {
        self.state = CameraDeviceState::Closed;
    }

    /// Simulate a hot-unplug (`onDisconnected`).
    pub fn simulate_disconnect(&mut self) {
        if self.state != CameraDeviceState::Closed {
            self.state = CameraDeviceState::Disconnected;
        }
    }

    /// Force the device into the `onError` state.
    pub fn simulate_error(&mut self) {
        if self.state != CameraDeviceState::Closed {
            self.state = CameraDeviceState::Error;
        }
    }
}

/// Camera2-style capture session state machine.
///
/// `Idle --configure--> Configured --set_repeating_request--> Active`
/// `Active --stop_repeating--> Configured`; `close` moves any state to `Closed`.
#[derive(Clone, Debug)]
pub struct CaptureSession {
    device_id: String,
    state: CaptureSessionState,
    outputs: Vec<CaptureOutput>,
    repeating: Option<CaptureRequest>,
    next_timestamp_ns: u64,
    frame_counter: u64,
    still_counter: u64,
    request_counter: u64,
}

impl CaptureSession {
    fn new(device_id: String) -> Self {
        Self {
            device_id,
            state: CaptureSessionState::Idle,
            outputs: Vec::new(),
            repeating: None,
            next_timestamp_ns: SESSION_CLOCK_START_NS,
            frame_counter: 0,
            still_counter: 0,
            request_counter: 0,
        }
    }

    pub fn device_id(&self) -> &str {
        &self.device_id
    }

    pub fn state(&self) -> CaptureSessionState {
        self.state
    }

    /// Configured outputs (surface stand-ins).
    pub fn outputs(&self) -> &[CaptureOutput] {
        &self.outputs
    }

    /// Currently repeating request, if the session is active.
    pub fn repeating_request(&self) -> Option<&CaptureRequest> {
        self.repeating.as_ref()
    }

    /// Number of preview frames generated so far.
    pub fn preview_frame_count(&self) -> u64 {
        self.frame_counter.saturating_sub(self.still_counter)
    }

    /// Number of still captures produced so far.
    pub fn still_capture_count(&self) -> u64 {
        self.still_counter
    }

    /// Total requests submitted (repeating requests + still captures).
    pub fn request_count(&self) -> u64 {
        self.request_counter
    }

    /// Configure outputs. Allowed in `Idle` and `Configured`; reconfiguring
    /// while `Active` or after `Closed` is an error.
    pub fn configure(&mut self, outputs: &[CaptureOutput]) -> Result<(), CameraError> {
        match self.state {
            CaptureSessionState::Closed => Err(CameraError::InvalidState("closed")),
            CaptureSessionState::Active => Err(CameraError::InvalidState("active")),
            CaptureSessionState::Idle | CaptureSessionState::Configured => {
                if outputs.is_empty() {
                    return Err(CameraError::InvalidOutput(
                        "at least one output is required".to_string(),
                    ));
                }
                for o in outputs {
                    o.validate()?;
                }
                self.outputs = outputs.to_vec();
                self.repeating = None;
                self.state = CaptureSessionState::Configured;
                Ok(())
            }
        }
    }

    /// Submit the repeating request; moves `Configured` -> `Active`.
    pub fn set_repeating_request(&mut self, request: CaptureRequest) -> Result<(), CameraError> {
        match self.state {
            CaptureSessionState::Idle => Err(CameraError::InvalidState("idle")),
            CaptureSessionState::Closed => Err(CameraError::InvalidState("closed")),
            CaptureSessionState::Configured | CaptureSessionState::Active => {
                if !request.repeating_capable {
                    return Err(CameraError::InvalidRepeatingTemplate(request.template));
                }
                self.repeating = Some(request);
                self.state = CaptureSessionState::Active;
                self.request_counter += 1;
                Ok(())
            }
        }
    }

    /// Stop the repeating request; moves `Active` -> `Configured`.
    pub fn stop_repeating(&mut self) -> Result<(), CameraError> {
        match self.state {
            CaptureSessionState::Active => {
                self.repeating = None;
                self.state = CaptureSessionState::Configured;
                Ok(())
            }
            other => Err(CameraError::InvalidState(other.name())),
        }
    }

    fn repeating_fps(&self) -> u32 {
        self.repeating
            .as_ref()
            .map(|r| r.fps_range.1)
            .filter(|&fps| fps > 0)
            .unwrap_or(30)
    }

    /// Produce the next preview frame using the session clock. Requires an
    /// `Active` session and a configured `Preview` output.
    pub fn next_preview_frame(&mut self) -> Result<PreviewFrame, CameraError> {
        let timestamp_ns = self.next_timestamp_ns;
        self.next_preview_frame_at(timestamp_ns)
    }

    /// Produce a preview frame with an explicit sensor timestamp, advancing the
    /// session clock to `timestamp_ns + frame period`.
    pub fn next_preview_frame_at(&mut self, timestamp_ns: u64) -> Result<PreviewFrame, CameraError> {
        match self.state {
            CaptureSessionState::Closed => return Err(CameraError::InvalidState("closed")),
            CaptureSessionState::Idle => return Err(CameraError::InvalidState("idle")),
            CaptureSessionState::Configured => return Err(CameraError::InvalidState("configured")),
            CaptureSessionState::Active => {}
        }
        let output = self
            .outputs
            .iter()
            .find(|o| o.kind == SurfaceKind::Preview)
            .cloned()
            .ok_or_else(|| {
                CameraError::InvalidOutput("preview output not configured".to_string())
            })?;
        let frame_number = self.frame_counter;
        self.frame_counter += 1;
        self.next_timestamp_ns = timestamp_ns.saturating_add(frame_period_ns(self.repeating_fps()));
        let data = generate_gradient_rgba(output.width, output.height, frame_number, timestamp_ns)?;
        Ok(PreviewFrame {
            width: output.width,
            height: output.height,
            format: output.format,
            frame_number,
            timestamp_ns,
            data,
        })
    }

    /// Single still capture. Requires `Configured`/`Active` and a
    /// `TEMPLATE_STILL_CAPTURE` request; uses the `StillCapture` output when
    /// configured, otherwise the `Preview` output.
    pub fn capture_still(&mut self, request: &CaptureRequest) -> Result<PreviewFrame, CameraError> {
        match self.state {
            CaptureSessionState::Idle => return Err(CameraError::InvalidState("idle")),
            CaptureSessionState::Closed => return Err(CameraError::InvalidState("closed")),
            CaptureSessionState::Configured | CaptureSessionState::Active => {}
        }
        if request.template != TEMPLATE_STILL_CAPTURE {
            return Err(CameraError::InvalidTemplate(request.template));
        }
        let output = self
            .outputs
            .iter()
            .find(|o| o.kind == SurfaceKind::StillCapture)
            .or_else(|| self.outputs.iter().find(|o| o.kind == SurfaceKind::Preview))
            .cloned()
            .ok_or_else(|| {
                CameraError::InvalidOutput("no still capture or preview output configured".to_string())
            })?;
        let frame_number = self.frame_counter;
        self.frame_counter += 1;
        self.still_counter += 1;
        self.request_counter += 1;
        let timestamp_ns = self.next_timestamp_ns;
        self.next_timestamp_ns = timestamp_ns.saturating_add(DEFAULT_FRAME_PERIOD_NS);
        let data = generate_gradient_rgba(output.width, output.height, frame_number, timestamp_ns)?;
        Ok(PreviewFrame {
            width: output.width,
            height: output.height,
            format: output.format,
            frame_number,
            timestamp_ns,
            data,
        })
    }

    /// Close the session; idempotent. All further operations fail with
    /// `InvalidState("closed")`.
    pub fn close(&mut self) {
        self.state = CaptureSessionState::Closed;
        self.repeating = None;
    }
}

/// Host camera manager: enumeration, characteristics, and permission-gated open.
#[derive(Clone, Debug)]
pub struct CameraManager {
    cameras: Vec<CameraCharacteristics>,
    open: BTreeSet<String>,
    permissions: PermissionGate,
    max_open_devices: usize,
    open_attempts: u64,
    open_successes: u64,
}

impl Default for CameraManager {
    fn default() -> Self {
        Self::new()
    }
}

impl CameraManager {
    /// Create a manager with two synthetic cameras: `"0"` back and `"1"` front.
    pub fn new() -> Self {
        Self {
            cameras: vec![
                CameraCharacteristics::default_back("0"),
                CameraCharacteristics::default_front("1"),
            ],
            open: BTreeSet::new(),
            permissions: PermissionGate::new(),
            max_open_devices: 2,
            open_attempts: 0,
            open_successes: 0,
        }
    }

    pub fn permissions(&self) -> &PermissionGate {
        &self.permissions
    }

    pub fn permissions_mut(&mut self) -> &mut PermissionGate {
        &mut self.permissions
    }

    pub fn grant_permission(&mut self, permission: &str) {
        self.permissions.grant(permission);
    }

    pub fn revoke_permission(&mut self, permission: &str) {
        self.permissions.revoke(permission);
    }

    /// Camera ids in registration order.
    pub fn camera_ids(&self) -> Vec<String> {
        self.cameras.iter().map(|c| c.id.clone()).collect()
    }

    /// All camera characteristics.
    pub fn list_cameras(&self) -> &[CameraCharacteristics] {
        &self.cameras
    }

    /// Characteristics for one camera id.
    pub fn get_camera_characteristics(
        &self,
        id: &str,
    ) -> Result<&CameraCharacteristics, CameraError> {
        self.cameras
            .iter()
            .find(|c| c.id == id)
            .ok_or_else(|| CameraError::InvalidCameraId(id.to_string()))
    }

    /// Maximum simultaneously open devices (default 2).
    pub fn set_max_open_devices(&mut self, max: usize) {
        self.max_open_devices = max;
    }

    /// Permission-gated `CameraManager.openCamera`. Checks `CAMERA`, resolves
    /// the id, then rejects already-open cameras and concurrency overflow.
    pub fn open_camera(&mut self, id: &str) -> Result<CameraDevice, CameraError> {
        self.open_attempts += 1;
        if !self.permissions.check(PERMISSION_CAMERA) {
            return Err(CameraError::PermissionDenied);
        }
        let characteristics = self
            .cameras
            .iter()
            .find(|c| c.id == id)
            .cloned()
            .ok_or_else(|| CameraError::InvalidCameraId(id.to_string()))?;
        if self.open.contains(id) {
            return Err(CameraError::CameraInUse);
        }
        if self.open.len() >= self.max_open_devices {
            return Err(CameraError::MaxCamerasInUse);
        }
        self.open.insert(id.to_string());
        self.open_successes += 1;
        Ok(CameraDevice {
            id: id.to_string(),
            characteristics,
            state: CameraDeviceState::Opened,
        })
    }

    /// Close a device and release its manager slot.
    pub fn close_camera(&mut self, device: &mut CameraDevice) {
        self.open.remove(&device.id);
        device.close();
    }

    /// Whether a camera id is currently open.
    pub fn is_open(&self, id: &str) -> bool {
        self.open.contains(id)
    }

    /// Number of currently open cameras.
    pub fn open_count(&self) -> usize {
        self.open.len()
    }

    /// Number of `open_camera` calls attempted.
    pub fn open_attempts(&self) -> u64 {
        self.open_attempts
    }

    /// Number of successful `open_camera` calls.
    pub fn open_successes(&self) -> u64 {
        self.open_successes
    }
}

// ---------------------------------------------------------------------------
// AudioRecord
// ---------------------------------------------------------------------------

/// `AudioRecord.SUCCESS`
pub const SUCCESS: i32 = 0;
/// `AudioRecord.ERROR`
pub const ERROR: i32 = -1;
/// `AudioRecord.ERROR_BAD_VALUE`
pub const ERROR_BAD_VALUE: i32 = -2;
/// `AudioRecord.ERROR_INVALID_OPERATION`
pub const ERROR_INVALID_OPERATION: i32 = -3;
/// `AudioRecord.ERROR_DEAD_OBJECT`
pub const ERROR_DEAD_OBJECT: i32 = -6;
/// Host extension: `create_record` without a `RECORD_AUDIO` grant.
pub const ERROR_PERMISSION_DENIED: i32 = -7;

/// `AudioRecord.STATE_UNINITIALIZED`
pub const STATE_UNINITIALIZED: i32 = 0;
/// `AudioRecord.STATE_INITIALIZED`
pub const STATE_INITIALIZED: i32 = 1;
/// `AudioRecord.STATE_RECORDING`
pub const STATE_RECORDING: i32 = 2;
/// `AudioRecord.STATE_STOPPED`
pub const STATE_STOPPED: i32 = 3;

/// `AudioRecord.ENCODING_PCM_16BIT`
pub const ENCODING_PCM_16BIT: i32 = 2;
/// `AudioRecord.ENCODING_PCM_8BIT`
pub const ENCODING_PCM_8BIT: i32 = 3;
/// `AudioRecord.ENCODING_PCM_FLOAT`
pub const ENCODING_PCM_FLOAT: i32 = 4;

/// `MediaRecorder.AudioSource.DEFAULT`
pub const AUDIO_SOURCE_DEFAULT: i32 = 0;
/// `MediaRecorder.AudioSource.MIC`
pub const AUDIO_SOURCE_MIC: i32 = 1;
/// `MediaRecorder.AudioSource.CAMCORDER`
pub const AUDIO_SOURCE_CAMCORDER: i32 = 5;
/// `MediaRecorder.AudioSource.VOICE_RECOGNITION`
pub const AUDIO_SOURCE_VOICE_RECOGNITION: i32 = 6;
/// `MediaRecorder.AudioSource.VOICE_COMMUNICATION`
pub const AUDIO_SOURCE_VOICE_COMMUNICATION: i32 = 7;
/// `MediaRecorder.AudioSource.UNPROCESSED`
pub const AUDIO_SOURCE_UNPROCESSED: i32 = 9;

/// Smallest supported capture sample rate (Hz).
pub const MIN_SAMPLE_RATE: u32 = 4000;
/// Largest supported capture sample rate (Hz).
pub const MAX_SAMPLE_RATE: u32 = 192_000;
/// Largest supported channel count for the PCM16 host.
pub const MAX_CHANNEL_COUNT: u16 = 8;

/// Default microphone simulator tone.
pub const DEFAULT_TONE_HZ: f32 = 440.0;
/// Default microphone simulator amplitude (linear, `0.0..=1.0`).
pub const DEFAULT_TONE_AMPLITUDE: f32 = 0.5;

/// Ring-buffer capacity in frames of the default PCM16 record built by [`AudioRecord::new`].
pub const DEFAULT_BUFFER_FRAMES: usize = 1024;

/// PCM16 capture configuration for [`AudioRecord`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AudioRecordConfig {
    pub sample_rate: u32,
    pub channel_count: u16,
    /// Only [`ENCODING_PCM_16BIT`] is accepted by the host.
    pub encoding: i32,
    pub source: i32,
}

impl AudioRecordConfig {
    /// PCM16 microphone config.
    pub fn new(sample_rate: u32, channel_count: u16) -> Self {
        Self {
            sample_rate,
            channel_count,
            encoding: ENCODING_PCM_16BIT,
            source: AUDIO_SOURCE_MIC,
        }
    }

    pub fn with_source(mut self, source: i32) -> Self {
        self.source = source;
        self
    }

    /// Bytes per interleaved sample (always 2 for PCM16).
    pub fn bytes_per_sample(&self) -> usize {
        2
    }

    /// Bytes in one interleaved frame.
    pub fn bytes_per_frame(&self) -> usize {
        self.bytes_per_sample() * self.channel_count.max(1) as usize
    }

    /// Validate rate/channels/encoding/source; bad values map to
    /// [`ERROR_BAD_VALUE`].
    pub fn validate(&self) -> Result<(), i32> {
        if self.sample_rate < MIN_SAMPLE_RATE || self.sample_rate > MAX_SAMPLE_RATE {
            return Err(ERROR_BAD_VALUE);
        }
        if self.channel_count == 0 || self.channel_count > MAX_CHANNEL_COUNT {
            return Err(ERROR_BAD_VALUE);
        }
        if self.encoding != ENCODING_PCM_16BIT {
            return Err(ERROR_BAD_VALUE);
        }
        if self.source < 0 || self.source > 9 {
            return Err(ERROR_BAD_VALUE);
        }
        Ok(())
    }
}

fn min_buffer_frames(sample_rate: u32) -> usize {
    ((sample_rate as usize) / 50).max(256)
}

/// Static `AudioRecord.getMinBufferSize` equivalent. Returns bytes, or
/// [`ERROR_BAD_VALUE`] for an unsupported configuration.
pub fn get_min_buffer_size(sample_rate: u32, channel_count: u16, encoding: i32) -> i32 {
    let config = AudioRecordConfig {
        sample_rate,
        channel_count,
        encoding,
        source: AUDIO_SOURCE_MIC,
    };
    if config.validate().is_err() {
        return ERROR_BAD_VALUE;
    }
    let bytes = min_buffer_frames(sample_rate) * config.bytes_per_frame();
    bytes.min(i32::MAX as usize) as i32
}

/// Simple sine-wave microphone simulator producing interleaved PCM16.
///
/// Channel `c` starts at phase offset `c * TAU / channels`, so stereo frames
/// carry an out-of-phase pair. Phase is continuous across calls.
#[derive(Clone, Debug, PartialEq)]
pub struct SineTone {
    frequency_hz: f32,
    amplitude: f32,
    sample_rate: u32,
    channels: u16,
    phase: f32,
}

impl SineTone {
    /// Create a tone generator. Invalid frequency/amplitude fall back to
    /// [`DEFAULT_TONE_HZ`] / clamped defaults.
    pub fn new(frequency_hz: f32, amplitude: f32, sample_rate: u32, channels: u16) -> Self {
        let sample_rate = sample_rate.max(1);
        let channels = channels.max(1);
        let max_freq = sample_rate as f32 / 2.0;
        let frequency_hz = if frequency_hz.is_finite() && frequency_hz >= 20.0 && frequency_hz <= max_freq {
            frequency_hz
        } else {
            DEFAULT_TONE_HZ.min(sample_rate as f32 / 4.0)
        };
        let amplitude = if amplitude.is_finite() {
            amplitude.clamp(0.0, 1.0)
        } else {
            DEFAULT_TONE_AMPLITUDE
        };
        Self {
            frequency_hz,
            amplitude,
            sample_rate,
            channels,
            phase: 0.0,
        }
    }

    pub fn frequency_hz(&self) -> f32 {
        self.frequency_hz
    }

    pub fn amplitude(&self) -> f32 {
        self.amplitude
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn channels(&self) -> u16 {
        self.channels
    }

    /// Current phase in cycles (`0.0..1.0`).
    pub fn phase(&self) -> f32 {
        self.phase
    }

    /// Change frequency/amplitude. Rejects non-finite values, frequency outside
    /// `20 Hz..=sample_rate/2` and amplitude outside `0.0..=1.0`.
    pub fn set(&mut self, frequency_hz: f32, amplitude: f32) -> Result<(), i32> {
        if !frequency_hz.is_finite() || !amplitude.is_finite() {
            return Err(ERROR_BAD_VALUE);
        }
        if frequency_hz < 20.0 || frequency_hz > self.sample_rate as f32 / 2.0 {
            return Err(ERROR_BAD_VALUE);
        }
        if !(0.0..=1.0).contains(&amplitude) {
            return Err(ERROR_BAD_VALUE);
        }
        self.frequency_hz = frequency_hz;
        self.amplitude = amplitude;
        Ok(())
    }

    /// Reset phase to zero.
    pub fn reset_phase(&mut self) {
        self.phase = 0.0;
    }

    /// Fill one interleaved frame (`frame.len()` samples) and advance phase by
    /// one frame period.
    pub fn fill_frame(&mut self, frame: &mut [i16]) {
        let channels = self.channels.max(1) as usize;
        let step = std::f32::consts::TAU / channels as f32;
        for (ch, slot) in frame.iter_mut().enumerate() {
            let offset = if channels <= 1 { 0.0 } else { (ch % channels) as f32 * step };
            let angle = self.phase * std::f32::consts::TAU + offset;
            let value = angle.sin() * self.amplitude;
            *slot = (value * 32767.0).round().clamp(-32768.0, 32767.0) as i16;
        }
        self.phase += self.frequency_hz / self.sample_rate as f32;
        if self.phase >= 1.0 {
            self.phase -= 1.0;
        }
    }

    /// Fill `dst` with complete interleaved frames; a trailing partial frame is
    /// zeroed.
    pub fn fill(&mut self, dst: &mut [i16]) {
        let channels = self.channels.max(1) as usize;
        let mut i = 0;
        let mut frame = [0i16; MAX_CHANNEL_COUNT as usize];
        while i + channels <= dst.len() {
            self.fill_frame(&mut frame[..channels]);
            dst[i..i + channels].copy_from_slice(&frame[..channels]);
            i += channels;
        }
        while i < dst.len() {
            dst[i] = 0;
            i += 1;
        }
    }
}

/// Host `AudioRecord`: PCM16 ring buffer, state machine, and simulated mic.
#[derive(Clone, Debug)]
pub struct AudioRecord {
    config: AudioRecordConfig,
    state: i32,
    ring: VecDeque<i16>,
    capacity_frames: usize,
    tone: SineTone,
    mic_simulation: bool,
    generated_frames: u64,
    injected_frames: u64,
    read_frames: u64,
    dropped_frames: u64,
}

impl AudioRecord {
    /// Create an initialized (`STATE_INITIALIZED`) record.
    ///
    /// `buffer_size_bytes` must hold at least one frame; it is rounded down to
    /// whole frames for the ring capacity.
    pub fn new(config: AudioRecordConfig, buffer_size_bytes: usize) -> Result<Self, i32> {
        config.validate()?;
        let frame_bytes = config.bytes_per_frame();
        if buffer_size_bytes < frame_bytes {
            return Err(ERROR_BAD_VALUE);
        }
        let capacity_frames = buffer_size_bytes / frame_bytes;
        let channels = config.channel_count as usize;
        let prealloc = capacity_frames.min(4096) * channels;
        Ok(Self {
            config,
            state: STATE_INITIALIZED,
            ring: VecDeque::with_capacity(prealloc),
            capacity_frames,
            tone: SineTone::new(
                DEFAULT_TONE_HZ,
                DEFAULT_TONE_AMPLITUDE,
                config.sample_rate,
                config.channel_count,
            ),
            mic_simulation: true,
            generated_frames: 0,
            injected_frames: 0,
            read_frames: 0,
            dropped_frames: 0,
        })
    }

    /// Create a record sized to the default buffer ([`DEFAULT_BUFFER_FRAMES`]).
    pub fn with_default_buffer(config: AudioRecordConfig) -> Result<Self, i32> {
        if config.validate().is_err() {
            return Err(ERROR_BAD_VALUE);
        }
        let bytes = DEFAULT_BUFFER_FRAMES * config.bytes_per_frame();
        Self::new(config, bytes)
    }

    pub fn config(&self) -> AudioRecordConfig {
        self.config
    }

    pub fn sample_rate(&self) -> u32 {
        self.config.sample_rate
    }

    pub fn channel_count(&self) -> u16 {
        self.config.channel_count
    }

    /// `STATE_UNINITIALIZED | STATE_INITIALIZED | STATE_RECORDING | STATE_STOPPED`
    pub fn state(&self) -> i32 {
        self.state
    }

    /// True while `STATE_RECORDING`.
    pub fn is_recording(&self) -> bool {
        self.state == STATE_RECORDING
    }

    /// Ring capacity in frames.
    pub fn buffer_capacity_frames(&self) -> usize {
        self.capacity_frames
    }

    /// Ring capacity in bytes.
    pub fn buffer_size_bytes(&self) -> usize {
        self.capacity_frames * self.config.bytes_per_frame()
    }

    /// Frames currently buffered (unread).
    pub fn available_frames(&self) -> usize {
        self.ring.len() / self.config.channel_count as usize
    }

    /// Samples currently buffered (unread).
    pub fn available_samples(&self) -> usize {
        self.ring.len()
    }

    /// Frames synthesized by the microphone simulator so far.
    pub fn generated_frames(&self) -> u64 {
        self.generated_frames
    }

    /// Frames injected through [`AudioRecord::write_pcm16`].
    pub fn injected_frames(&self) -> u64 {
        self.injected_frames
    }

    /// Frames handed to the caller by reads.
    pub fn read_frames(&self) -> u64 {
        self.read_frames
    }

    /// Frames dropped because the ring was full (oldest overwritten).
    pub fn dropped_frames(&self) -> u64 {
        self.dropped_frames
    }

    /// Whether reads synthesize microphone frames when the ring runs dry.
    pub fn mic_simulation_enabled(&self) -> bool {
        self.mic_simulation
    }

    /// Enable/disable automatic sine-tone generation on read. When disabled,
    /// only [`AudioRecord::write_pcm16`] feeds the ring.
    pub fn set_mic_simulation(&mut self, enabled: bool) {
        self.mic_simulation = enabled;
    }

    pub fn tone(&self) -> &SineTone {
        &self.tone
    }

    pub fn tone_mut(&mut self) -> &mut SineTone {
        &mut self.tone
    }

    /// Set microphone simulator frequency (Hz) and amplitude (`0.0..=1.0`).
    pub fn set_tone(&mut self, frequency_hz: f32, amplitude: f32) -> Result<(), i32> {
        self.tone.set(frequency_hz, amplitude)
    }

    /// `AudioRecord.startRecording`. `Initialized`/`Stopped` -> `Recording`.
    pub fn start_recording(&mut self) -> i32 {
        match self.state {
            STATE_INITIALIZED | STATE_STOPPED => {
                self.state = STATE_RECORDING;
                SUCCESS
            }
            _ => ERROR_INVALID_OPERATION,
        }
    }

    /// `AudioRecord.stop`. Only valid from `Recording` -> `Stopped`.
    pub fn stop(&mut self) -> i32 {
        if self.state == STATE_RECORDING {
            self.state = STATE_STOPPED;
            SUCCESS
        } else {
            ERROR_INVALID_OPERATION
        }
    }

    /// `AudioRecord.release`. Moves to `STATE_UNINITIALIZED` and clears the ring.
    pub fn release(&mut self) -> i32 {
        self.state = STATE_UNINITIALIZED;
        self.ring.clear();
        SUCCESS
    }

    fn require_recording(&self) -> Result<(), i32> {
        if self.state == STATE_RECORDING {
            Ok(())
        } else {
            Err(ERROR_INVALID_OPERATION)
        }
    }

    fn push_frame(&mut self, frame: &[i16]) {
        let channels = self.config.channel_count as usize;
        if self.ring.len() / channels >= self.capacity_frames {
            for _ in 0..channels {
                self.ring.pop_front();
            }
            self.dropped_frames += 1;
        }
        for &sample in frame {
            self.ring.push_back(sample);
        }
    }

    fn push_tone_frame(&mut self) {
        let channels = self.config.channel_count as usize;
        let mut frame = [0i16; MAX_CHANNEL_COUNT as usize];
        self.tone.fill_frame(&mut frame[..channels]);
        self.push_frame(&frame[..channels]);
        self.generated_frames += 1;
    }

    fn ensure_frames(&mut self, frames_needed: usize) {
        if !self.mic_simulation {
            return;
        }
        let channels = self.config.channel_count as usize;
        let target = frames_needed.min(self.capacity_frames);
        while self.ring.len() / channels < target {
            self.push_tone_frame();
        }
    }

    /// Inject captured PCM16 samples (interleaved) into the ring buffer. Only
    /// valid while recording; trailing partial frames are ignored. Returns the
    /// number of samples accepted, or [`ERROR_INVALID_OPERATION`].
    pub fn write_pcm16(&mut self, src: &[i16]) -> Result<usize, i32> {
        self.require_recording()?;
        let channels = self.config.channel_count as usize;
        let frames = src.len() / channels;
        for f in 0..frames {
            self.push_frame(&src[f * channels..(f + 1) * channels]);
        }
        self.injected_frames += frames as u64;
        Ok(frames * channels)
    }

    /// Read up to `dst.len()` samples (rounded down to whole frames). When the
    /// ring is empty and mic simulation is on, a sine tone is synthesized.
    /// Returns samples written, or [`ERROR_INVALID_OPERATION`].
    pub fn read_pcm16(&mut self, dst: &mut [i16]) -> Result<usize, i32> {
        self.require_recording()?;
        let channels = self.config.channel_count as usize;
        let frames = dst.len() / channels;
        if frames == 0 {
            return Ok(0);
        }
        self.ensure_frames(frames);
        let have = self.ring.len() / channels;
        let take_frames = have.min(frames);
        let samples = take_frames * channels;
        for slot in dst.iter_mut().take(samples) {
            *slot = self.ring.pop_front().unwrap_or(0);
        }
        self.read_frames += take_frames as u64;
        Ok(samples)
    }

    /// Read PCM16 into a byte buffer in little-endian order. Rounds down to a
    /// whole number of frames (and therefore whole samples). Returns bytes
    /// written, or [`ERROR_INVALID_OPERATION`].
    pub fn read_bytes(&mut self, dst: &mut [u8]) -> Result<usize, i32> {
        self.require_recording()?;
        let frame_bytes = self.config.bytes_per_frame();
        let usable = dst.len() - (dst.len() % frame_bytes);
        if usable == 0 {
            return Ok(0);
        }
        let samples = usable / 2;
        let mut tmp = vec![0i16; samples];
        let n = self.read_pcm16(&mut tmp)?;
        for (i, &sample) in tmp[..n].iter().enumerate() {
            let bytes = sample.to_le_bytes();
            dst[i * 2] = bytes[0];
            dst[i * 2 + 1] = bytes[1];
        }
        Ok(n * 2)
    }
}

// ---------------------------------------------------------------------------
// AudioRecord host + native HLE signatures
// ---------------------------------------------------------------------------

/// One native method exported/consumed by the AudioRecord HLE layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AudioRecordHleSignature {
    /// Native method name as registered from `android.media.AudioRecord`.
    pub method: &'static str,
    /// JNI descriptor of the host-facing HLE contract (see module notes).
    pub descriptor: &'static str,
    /// Argument names in dispatch order.
    pub args: &'static [&'static str],
    /// What the method returns.
    pub returns: &'static str,
}

/// Host-facing HLE signatures for `android.media.AudioRecord` native methods.
///
/// The descriptors describe the runtime's own dispatcher contract
/// ([`AudioRecordHost::dispatch_native`]); the Java-side `native_setup`
/// declarations vary across Android API levels, so dispatch matches on
/// `method` and the handle/sample buffers are routed through host state.
pub const AUDIO_RECORD_HLE_SIGNATURES: &[AudioRecordHleSignature] = &[
    AudioRecordHleSignature {
        method: "native_get_min_buff_size",
        descriptor: "(III)I",
        args: &["sampleRate", "channelCount", "encoding"],
        returns: "bytes or ERROR_BAD_VALUE",
    },
    AudioRecordHleSignature {
        method: "native_setup",
        descriptor: "(IIIII)I",
        args: &["sampleRate", "channelCount", "encoding", "bufferSizeBytes", "source"],
        returns: "handle or negative error",
    },
    AudioRecordHleSignature {
        method: "native_start",
        descriptor: "(I)I",
        args: &["handle"],
        returns: "SUCCESS or error",
    },
    AudioRecordHleSignature {
        method: "native_stop",
        descriptor: "(I)I",
        args: &["handle"],
        returns: "SUCCESS or error",
    },
    AudioRecordHleSignature {
        method: "native_release",
        descriptor: "(I)I",
        args: &["handle"],
        returns: "SUCCESS or ERROR_DEAD_OBJECT",
    },
    AudioRecordHleSignature {
        method: "native_read_in_short_array",
        descriptor: "(II)I",
        args: &["handle", "sampleCount"],
        returns: "samples read into host last_read or error",
    },
    AudioRecordHleSignature {
        method: "native_read_in_byte_array",
        descriptor: "(II)I",
        args: &["handle", "byteCount"],
        returns: "bytes read into host last_read_bytes or error",
    },
    AudioRecordHleSignature {
        method: "native_get_buffer_size_in_frames",
        descriptor: "(I)I",
        args: &["handle"],
        returns: "frames or ERROR_DEAD_OBJECT",
    },
    AudioRecordHleSignature {
        method: "native_get_sample_rate",
        descriptor: "(I)I",
        args: &["handle"],
        returns: "sample rate or ERROR_DEAD_OBJECT",
    },
    AudioRecordHleSignature {
        method: "native_get_channel_count",
        descriptor: "(I)I",
        args: &["handle"],
        returns: "channel count or ERROR_DEAD_OBJECT",
    },
    AudioRecordHleSignature {
        method: "native_get_state",
        descriptor: "(I)I",
        args: &["handle"],
        returns: "AudioRecord STATE_* or ERROR_DEAD_OBJECT",
    },
];

/// Look up an AudioRecord HLE signature by native method name.
pub fn audio_record_hle_signature(method: &str) -> Option<&'static AudioRecordHleSignature> {
    AUDIO_RECORD_HLE_SIGNATURES
        .iter()
        .find(|s| s.method == method)
}

/// Whether `method` is handled by the AudioRecord HLE dispatcher.
pub fn is_audio_record_hle_method(method: &str) -> bool {
    audio_record_hle_signature(method).is_some()
}

/// Host microphone state: a table of live [`AudioRecord`] handles plus the
/// `RECORD_AUDIO` permission gate and a native-call dispatcher.
#[derive(Clone, Debug)]
pub struct AudioRecordHost {
    records: BTreeMap<i32, AudioRecord>,
    next_handle: i32,
    permissions: PermissionGate,
    last_read: Vec<i16>,
    last_read_bytes: Vec<u8>,
    calls: u64,
}

impl Default for AudioRecordHost {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioRecordHost {
    pub fn new() -> Self {
        Self {
            records: BTreeMap::new(),
            next_handle: 1,
            permissions: PermissionGate::new(),
            last_read: Vec::new(),
            last_read_bytes: Vec::new(),
            calls: 0,
        }
    }

    pub fn permissions(&self) -> &PermissionGate {
        &self.permissions
    }

    pub fn permissions_mut(&mut self) -> &mut PermissionGate {
        &mut self.permissions
    }

    pub fn grant_permission(&mut self, permission: &str) {
        self.permissions.grant(permission);
    }

    pub fn revoke_permission(&mut self, permission: &str) {
        self.permissions.revoke(permission);
    }

    /// Create a record and return its handle. Requires `RECORD_AUDIO`
    /// (else [`ERROR_PERMISSION_DENIED`]).
    pub fn create_record(
        &mut self,
        config: AudioRecordConfig,
        buffer_size_bytes: usize,
    ) -> Result<i32, i32> {
        self.calls += 1;
        if !self.permissions.check(PERMISSION_RECORD_AUDIO) {
            return Err(ERROR_PERMISSION_DENIED);
        }
        let record = AudioRecord::new(config, buffer_size_bytes)?;
        let handle = self.next_handle;
        self.next_handle = self.next_handle.wrapping_add(1).max(1);
        self.records.insert(handle, record);
        Ok(handle)
    }

    /// Number of live record handles.
    pub fn handle_count(&self) -> usize {
        self.records.len()
    }

    pub fn record(&self, handle: i32) -> Option<&AudioRecord> {
        self.records.get(&handle)
    }

    pub fn record_mut(&mut self, handle: i32) -> Option<&mut AudioRecord> {
        self.records.get_mut(&handle)
    }

    /// Start recording on `handle`. Unknown handles report
    /// [`ERROR_DEAD_OBJECT`].
    pub fn start(&mut self, handle: i32) -> i32 {
        match self.records.get_mut(&handle) {
            Some(record) => record.start_recording(),
            None => ERROR_DEAD_OBJECT,
        }
    }

    /// Stop recording on `handle`.
    pub fn stop(&mut self, handle: i32) -> i32 {
        match self.records.get_mut(&handle) {
            Some(record) => record.stop(),
            None => ERROR_DEAD_OBJECT,
        }
    }

    /// Read PCM16 samples from `handle`.
    pub fn read_pcm16(&mut self, handle: i32, dst: &mut [i16]) -> Result<usize, i32> {
        match self.records.get_mut(&handle) {
            Some(record) => record.read_pcm16(dst),
            None => Err(ERROR_DEAD_OBJECT),
        }
    }

    /// Read PCM16 bytes (little-endian) from `handle`.
    pub fn read_bytes(&mut self, handle: i32, dst: &mut [u8]) -> Result<usize, i32> {
        match self.records.get_mut(&handle) {
            Some(record) => record.read_bytes(dst),
            None => Err(ERROR_DEAD_OBJECT),
        }
    }

    /// Inject PCM16 samples into `handle`.
    pub fn write_pcm16(&mut self, handle: i32, src: &[i16]) -> Result<usize, i32> {
        match self.records.get_mut(&handle) {
            Some(record) => record.write_pcm16(src),
            None => Err(ERROR_DEAD_OBJECT),
        }
    }

    /// Release a handle. Returns [`ERROR_DEAD_OBJECT`] when already gone.
    pub fn release_record(&mut self, handle: i32) -> i32 {
        match self.records.remove(&handle) {
            Some(mut record) => record.release(),
            None => ERROR_DEAD_OBJECT,
        }
    }

    /// Samples captured by the most recent `native_read_in_short_array` call.
    pub fn last_read(&self) -> &[i16] {
        &self.last_read
    }

    /// Bytes captured by the most recent `native_read_in_byte_array` call.
    pub fn last_read_bytes(&self) -> &[u8] {
        &self.last_read_bytes
    }

    /// Total host calls (record creations + dispatches).
    pub fn calls(&self) -> u64 {
        self.calls
    }

    /// Dispatch one AudioRecord native HLE call. `args` follow the signature
    /// table order; see [`AUDIO_RECORD_HLE_SIGNATURES`]. Unknown methods return
    /// [`ERROR`].
    pub fn dispatch_native(&mut self, method: &str, args: &[i64]) -> i64 {
        self.calls += 1;
        let arg = |i: usize| -> i64 { args.get(i).copied().unwrap_or(0) };
        match method {
            "native_get_min_buff_size" => get_min_buffer_size(
                arg(0).clamp(0, MAX_SAMPLE_RATE as i64) as u32,
                arg(1).clamp(0, u16::MAX as i64) as u16,
                arg(2) as i32,
            ) as i64,
            "native_setup" => {
                let config = AudioRecordConfig {
                    sample_rate: arg(0).clamp(0, u32::MAX as i64) as u32,
                    channel_count: arg(1).clamp(0, u16::MAX as i64) as u16,
                    encoding: arg(2) as i32,
                    source: args
                        .get(4)
                        .map(|v| *v as i32)
                        .unwrap_or(AUDIO_SOURCE_MIC),
                };
                let buffer_size = arg(3).clamp(0, i64::MAX) as usize;
                match self.create_record(config, buffer_size) {
                    Ok(handle) => handle as i64,
                    Err(err) => err as i64,
                }
            }
            "native_start" => self.start(arg(0) as i32) as i64,
            "native_stop" => self.stop(arg(0) as i32) as i64,
            "native_release" => self.release_record(arg(0) as i32) as i64,
            "native_read_in_short_array" => {
                let handle = arg(0) as i32;
                let count = arg(1).clamp(0, 1 << 20) as usize;
                let mut buf = vec![0i16; count];
                match self.read_pcm16(handle, &mut buf) {
                    Ok(n) => {
                        self.last_read = buf[..n].to_vec();
                        n as i64
                    }
                    Err(err) => err as i64,
                }
            }
            "native_read_in_byte_array" => {
                let handle = arg(0) as i32;
                let count = arg(1).clamp(0, 1 << 20) as usize;
                let mut buf = vec![0u8; count];
                match self.read_bytes(handle, &mut buf) {
                    Ok(n) => {
                        self.last_read_bytes = buf[..n].to_vec();
                        n as i64
                    }
                    Err(err) => err as i64,
                }
            }
            "native_get_buffer_size_in_frames" => match self.records.get(&(arg(0) as i32)) {
                Some(record) => record.buffer_capacity_frames() as i64,
                None => ERROR_DEAD_OBJECT as i64,
            },
            "native_get_sample_rate" => match self.records.get(&(arg(0) as i32)) {
                Some(record) => record.sample_rate() as i64,
                None => ERROR_DEAD_OBJECT as i64,
            },
            "native_get_channel_count" => match self.records.get(&(arg(0) as i32)) {
                Some(record) => record.channel_count() as i64,
                None => ERROR_DEAD_OBJECT as i64,
            },
            "native_get_state" => match self.records.get(&(arg(0) as i32)) {
                Some(record) => record.state() as i64,
                None => ERROR_DEAD_OBJECT as i64,
            },
            _ => ERROR as i64,
        }
    }
}

// ---------------------------------------------------------------------------
// Combined host
// ---------------------------------------------------------------------------

/// Shared camera + microphone host state used by the runtime.
///
/// Permissions granted through this type apply to both the camera manager and
/// the audio record host.
#[derive(Clone, Debug, Default)]
pub struct CameraAudioHost {
    pub camera: CameraManager,
    pub audio: AudioRecordHost,
}

impl CameraAudioHost {
    pub fn new() -> Self {
        Self {
            camera: CameraManager::new(),
            audio: AudioRecordHost::new(),
        }
    }

    /// Grant a permission to both host halves.
    pub fn grant_permission(&mut self, permission: &str) {
        self.camera.grant_permission(permission);
        self.audio.grant_permission(permission);
    }

    /// Revoke a permission from both host halves.
    pub fn revoke_permission(&mut self, permission: &str) {
        self.camera.revoke_permission(permission);
        self.audio.revoke_permission(permission);
    }

    /// Grant `CAMERA` and `RECORD_AUDIO`.
    pub fn grant_media_permissions(&mut self) {
        self.grant_permission(PERMISSION_CAMERA);
        self.grant_permission(PERMISSION_RECORD_AUDIO);
    }

    /// Whether a permission is granted in both halves.
    pub fn is_granted(&self, permission: &str) -> bool {
        self.camera.permissions().is_granted(permission)
            && self.audio.permissions().is_granted(permission)
    }

    /// Permission-gated camera open.
    pub fn open_camera(&mut self, id: &str) -> Result<CameraDevice, CameraError> {
        self.camera.open_camera(id)
    }

    /// Close a device and free its manager slot.
    pub fn close_camera(&mut self, device: &mut CameraDevice) {
        self.camera.close_camera(device);
    }

    /// Permission-gated record creation.
    pub fn create_record(
        &mut self,
        config: AudioRecordConfig,
        buffer_size_bytes: usize,
    ) -> Result<i32, i32> {
        self.audio.create_record(config, buffer_size_bytes)
    }
}
