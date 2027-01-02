// SPDX-License-Identifier: GPL-3.0-or-later
//! WebView-as-View integration on top of [`crate::webview_host::WebViewHost`].
//!
//! [`WebViewActivity`] drives one hosted `WebView` from an Android-style
//! activity lifecycle (`on_create`/`on_resume`/`on_pause`/`destroy`), exposes
//! it as a single view-tree node ([`WebViewNode`]) that renders the current
//! DOM through [`crate::ui_skia`] into RGBA pixels, and adds the pieces a
//! WebView activity owns: progress bar state, back-key navigation, OAuth
//! redirect hand-off, JavaScript bridge registration and download link
//! interception. `webview_host` is used unmodified.

use crate::storage::SharedPreferences;
use crate::ui_skia::{Bitmap, BitmapPaint, Canvas, Color, Paint, Rect};
use crate::webview::{url_scheme, ImageInfo, JsCall, JsValue, LinkInfo};
use crate::webview_host::{
    HostError, NavigationOutcome, NavigationSource, OAuthCallback, ScreenshotSource, WebViewHost,
};
use std::fmt;
use std::path::PathBuf;

/// Progress value reported when a navigation starts (WebChromeClient-style).
pub const PROGRESS_START: u8 = 10;
/// Progress value reported when a navigation finishes.
pub const PROGRESS_DONE: u8 = 100;
/// Default height (in view pixels) of the progress bar overlay.
pub const PROGRESS_BAR_HEIGHT: f32 = 4.0;
/// Progress bar track color (drawn when a load is in flight).
pub const PROGRESS_TRACK_COLOR: Color = Color::rgb(224, 224, 224);
/// Progress bar filled portion color.
pub const PROGRESS_FILL_COLOR: Color = Color::rgb(33, 150, 243);
/// Cap on buffered [`ActivityEvent`] entries.
pub const MAX_EVENTS: usize = 256;

/// URL extensions intercepted as downloads by default.
pub const DOWNLOAD_EXTENSIONS: &[&str] = &[
    "apk", "zip", "gz", "tar", "rar", "7z", "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx",
    "mp3", "mp4", "avi", "mkv", "exe", "msi", "bin", "iso", "dmg", "jar", "epub", "obb",
];

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivityErrorKind {
    /// The underlying [`WebViewHost`] reported an error.
    Host,
    /// The activity was destroyed and can no longer drive its WebView.
    Destroyed,
    /// The lifecycle method was called in a state that does not allow it.
    InvalidState,
    /// A render size (or bitmap buffer) was invalid.
    InvalidSize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActivityError {
    pub kind: ActivityErrorKind,
    pub message: String,
}

impl ActivityError {
    pub fn new(kind: ActivityErrorKind, message: impl Into<String>) -> ActivityError {
        ActivityError {
            kind,
            message: message.into(),
        }
    }

    pub fn invalid_state(message: impl Into<String>) -> ActivityError {
        ActivityError::new(ActivityErrorKind::InvalidState, message)
    }

    pub fn destroyed() -> ActivityError {
        ActivityError::new(
            ActivityErrorKind::Destroyed,
            "webview activity has been destroyed",
        )
    }
}

impl fmt::Display for ActivityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}: {}", self.kind, self.message)
    }
}

impl std::error::Error for ActivityError {}

impl From<HostError> for ActivityError {
    fn from(err: HostError) -> ActivityError {
        ActivityError::new(ActivityErrorKind::Host, err.to_string())
    }
}

// ---------------------------------------------------------------------------
// Lifecycle and progress state
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LifecycleState {
    /// Before `onCreate`.
    Initial,
    Created,
    Resumed,
    Paused,
    Destroyed,
}

/// Progress bar state (`WebChromeClient.onProgressChanged` mirror).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProgressState {
    pub visible: bool,
    pub progress: u8,
}

impl ProgressState {
    pub const fn idle() -> ProgressState {
        ProgressState {
            visible: false,
            progress: 0,
        }
    }

    /// Clamp `progress` to 0..=100; the bar is visible until it reaches 100.
    pub const fn at(progress: u8) -> ProgressState {
        let progress = if progress > 100 { 100 } else { progress };
        ProgressState {
            visible: progress < 100,
            progress,
        }
    }
}

impl Default for ProgressState {
    fn default() -> ProgressState {
        ProgressState::idle()
    }
}

// ---------------------------------------------------------------------------
// View tree node
// ---------------------------------------------------------------------------

/// Axis-aligned view bounds in parent coordinates (f32, top-left origin).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ViewRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl ViewRect {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> ViewRect {
        ViewRect {
            x,
            y,
            width,
            height,
        }
    }

    pub fn right(&self) -> f32 {
        self.x + self.width
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.height
    }

    pub fn is_empty(&self) -> bool {
        self.width <= 0.0 || self.height <= 0.0
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.right() && y < self.bottom()
    }

    pub fn to_skia(&self) -> Rect {
        Rect::new(self.x, self.y, self.width, self.height)
    }
}

/// One captured page frame: RGBA8888 pixels top-left origin, plus the URL and
/// which source produced them (attached backend or built-in engine).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrameImage {
    pub url: String,
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
    pub source: ScreenshotSource,
}

impl FrameImage {
    pub fn pixel(&self, x: usize, y: usize) -> [u8; 4] {
        if x >= self.width || y >= self.height {
            return [0, 0, 0, 0];
        }
        let off = (y * self.width + x) * 4;
        [
            self.pixels[off],
            self.pixels[off + 1],
            self.pixels[off + 2],
            self.pixels[off + 3],
        ]
    }
}

/// DOM snapshot exposed by the WebView view node.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WebViewContent {
    pub url: String,
    pub title: String,
    pub text: String,
    pub links: Vec<LinkInfo>,
    pub images: Vec<ImageInfo>,
    pub frame: Option<FrameImage>,
}

/// The WebView exposed as a single node in a view tree: it measures, lays
/// out, hit-tests and draws the rendered page (clipped to its bounds) plus
/// the progress bar overlay.
#[derive(Clone, Debug)]
pub struct WebViewNode {
    id: i32,
    bounds: ViewRect,
    visible: bool,
    alpha: f32,
    measured: (f32, f32),
    content: WebViewContent,
}

impl Default for WebViewNode {
    fn default() -> WebViewNode {
        WebViewNode::new(0)
    }
}

impl WebViewNode {
    /// A visible, fully opaque node with empty (auto-fill) bounds.
    pub fn new(id: i32) -> WebViewNode {
        WebViewNode {
            id,
            bounds: ViewRect::default(),
            visible: true,
            alpha: 1.0,
            measured: (0.0, 0.0),
            content: WebViewContent::default(),
        }
    }

    pub fn id(&self) -> i32 {
        self.id
    }

    pub fn set_id(&mut self, id: i32) {
        self.id = id;
    }

    pub fn bounds(&self) -> ViewRect {
        self.bounds
    }

    pub fn set_bounds(&mut self, bounds: ViewRect) {
        self.bounds = bounds;
    }

    pub fn layout(&mut self, x: f32, y: f32, width: f32, height: f32) {
        self.bounds = ViewRect::new(x, y, width, height);
    }

    /// Resolve auto dimensions against the available space (explicit bounds
    /// win) and record the result.
    pub fn measure(&mut self, available_width: f32, available_height: f32) -> (f32, f32) {
        let w = if self.bounds.width > 0.0 {
            self.bounds.width
        } else {
            available_width.max(0.0)
        };
        let h = if self.bounds.height > 0.0 {
            self.bounds.height
        } else {
            available_height.max(0.0)
        };
        self.measured = (w, h);
        self.measured
    }

    pub fn measured(&self) -> (f32, f32) {
        self.measured
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn set_visible(&mut self, visible: bool) {
        self.visible = visible;
    }

    pub fn alpha(&self) -> f32 {
        self.alpha
    }

    /// Clamped to 0.0..=1.0; alpha 0.0 hides the node from hit tests and draw.
    pub fn set_alpha(&mut self, alpha: f32) {
        self.alpha = alpha.clamp(0.0, 1.0);
    }

    pub fn content(&self) -> &WebViewContent {
        &self.content
    }

    pub fn content_mut(&mut self) -> &mut WebViewContent {
        &mut self.content
    }

    pub fn frame(&self) -> Option<&FrameImage> {
        self.content.frame.as_ref()
    }

    pub fn set_frame(&mut self, frame: FrameImage) {
        self.content.frame = Some(frame);
    }

    pub fn clear_frame(&mut self) {
        self.content.frame = None;
    }

    pub fn hit_test(&self, x: f32, y: f32) -> bool {
        self.visible && self.alpha > 0.0 && self.bounds.contains(x, y)
    }

    /// Bounds used when drawing; empty bounds fill the canvas.
    pub fn draw_rect(&self, canvas: &Canvas) -> ViewRect {
        if self.bounds.is_empty() {
            ViewRect::new(0.0, 0.0, canvas.width() as f32, canvas.height() as f32)
        } else {
            self.bounds
        }
    }

    /// Draw the node into `canvas`: the current frame scaled into the draw
    /// rect, then the progress bar overlay while a load is in flight. Returns
    /// true when anything was painted.
    pub fn draw(&self, canvas: &mut Canvas, progress: ProgressState) -> bool {
        if !self.visible || self.alpha <= 0.0 {
            return false;
        }
        let rect = self.draw_rect(canvas);
        if rect.is_empty() {
            return false;
        }
        let mut drew = false;
        canvas.save();
        canvas.clip_rect(rect.to_skia());
        if let Some(frame) = &self.content.frame {
            if let Ok(bitmap) = Bitmap::from_rgba(frame.width, frame.height, frame.pixels.clone())
            {
                let opt = BitmapPaint::new().with_alpha(self.alpha);
                canvas.draw_bitmap(&bitmap, rect.to_skia(), &opt);
                drew = true;
            }
        }
        if progress.visible {
            let bar_h = PROGRESS_BAR_HEIGHT.min(rect.height);
            let track = Rect::new(rect.x, rect.y, rect.width, bar_h);
            canvas.draw_rect(track, &Paint::fill(PROGRESS_TRACK_COLOR));
            let fill_w = rect.width * (progress.progress.min(PROGRESS_DONE) as f32 / 100.0);
            if fill_w > 0.0 {
                let fill = Rect::new(rect.x, rect.y, fill_w, bar_h);
                canvas.draw_rect(fill, &Paint::fill(PROGRESS_FILL_COLOR));
            }
            drew = true;
        }
        canvas.restore();
        drew
    }
}

/// RGBA output of [`WebViewActivity::render_rgba`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenderedView {
    pub width: usize,
    pub height: usize,
    /// Straight-alpha RGBA8888, row-major, top-left origin.
    pub pixels: Vec<u8>,
    /// Source of the page pixels (attached backend or built-in engine).
    pub source: ScreenshotSource,
    pub progress: ProgressState,
}

impl RenderedView {
    pub fn pixel(&self, x: usize, y: usize) -> [u8; 4] {
        if x >= self.width || y >= self.height {
            return [0, 0, 0, 0];
        }
        let off = (y * self.width + x) * 4;
        [
            self.pixels[off],
            self.pixels[off + 1],
            self.pixels[off + 2],
            self.pixels[off + 3],
        ]
    }
}

// ---------------------------------------------------------------------------
// Downloads
// ---------------------------------------------------------------------------

/// Mirrors `DownloadListener.onDownloadStart`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DownloadRequest {
    pub url: String,
    pub mime_type: Option<String>,
    pub user_agent: Option<String>,
    pub content_disposition: Option<String>,
    pub content_length: Option<u64>,
}

impl DownloadRequest {
    pub fn new(url: &str) -> DownloadRequest {
        let url = url.trim().to_string();
        let mime_type = extension_of(&url)
            .and_then(|ext| mime_type_for_extension(&ext))
            .map(|s| s.to_string());
        DownloadRequest {
            url,
            mime_type,
            user_agent: None,
            content_disposition: None,
            content_length: None,
        }
    }
}

/// Last path-segment extension of a URL (query/fragment stripped), lowercase.
pub fn extension_of(url: &str) -> Option<String> {
    let without_fragment = url.split('#').next().unwrap_or(url);
    let without_query = without_fragment.split('?').next().unwrap_or(without_fragment);
    let last = without_query.rsplit('/').next().unwrap_or(without_query);
    let (_, ext) = last.rsplit_once('.')?;
    if ext.is_empty()
        || ext.len() > 8
        || !ext.chars().all(|c| c.is_ascii_alphanumeric())
    {
        return None;
    }
    Some(ext.to_ascii_lowercase())
}

/// Best-effort MIME type for a download extension.
pub fn mime_type_for_extension(ext: &str) -> Option<&'static str> {
    match ext.to_ascii_lowercase().as_str() {
        "apk" | "jar" => Some("application/vnd.android.package-archive"),
        "zip" => Some("application/zip"),
        "gz" => Some("application/gzip"),
        "tar" => Some("application/x-tar"),
        "rar" => Some("application/vnd.rar"),
        "7z" => Some("application/x-7z-compressed"),
        "pdf" => Some("application/pdf"),
        "doc" => Some("application/msword"),
        "docx" => {
            Some("application/vnd.openxmlformats-officedocument.wordprocessingml.document")
        }
        "xls" => Some("application/vnd.ms-excel"),
        "xlsx" => Some("application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"),
        "ppt" => Some("application/vnd.ms-powerpoint"),
        "pptx" => {
            Some("application/vnd.openxmlformats-officedocument.presentationml.presentation")
        }
        "mp3" => Some("audio/mpeg"),
        "mp4" => Some("video/mp4"),
        "avi" => Some("video/x-msvideo"),
        "mkv" => Some("video/x-matroska"),
        "exe" | "msi" => Some("application/octet-stream"),
        "bin" | "iso" | "dmg" | "obb" => Some("application/octet-stream"),
        "epub" => Some("application/epub+zip"),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Navigation / event / back-key results
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum ActivityNavigation {
    Loaded {
        url: String,
        title: String,
        source: NavigationSource,
    },
    OAuthRedirect(OAuthCallback),
    Download(DownloadRequest),
}

#[derive(Clone, Debug, PartialEq)]
pub enum ActivityEvent {
    Lifecycle { state: LifecycleState },
    LoadStarted { url: String },
    Progress { progress: ProgressState },
    LoadFinished { url: String, title: String, source: NavigationSource },
    OAuthRedirect { callback: OAuthCallback },
    DownloadRequested { request: DownloadRequest },
    BackHandled { url: String },
    BackUnhandled,
    Destroyed,
}

/// Result of pressing the back key: the WebView consumed it (history pop) or
/// the activity should finish.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackResult {
    HandledByWebView,
    ExitActivity,
}

// ---------------------------------------------------------------------------
// WebViewActivity
// ---------------------------------------------------------------------------

pub struct WebViewActivity {
    host: WebViewHost,
    lifecycle: LifecycleState,
    node: WebViewNode,
    progress: ProgressState,
    progress_bar_enabled: bool,
    oauth_callback: Option<OAuthCallback>,
    download_interception: bool,
    download_extensions: Vec<String>,
    downloads: Vec<DownloadRequest>,
    download_listener: Option<Box<dyn FnMut(&DownloadRequest)>>,
    events: Vec<ActivityEvent>,
    listener: Option<Box<dyn FnMut(&ActivityEvent)>>,
}

impl Default for WebViewActivity {
    fn default() -> WebViewActivity {
        WebViewActivity::new()
    }
}

impl WebViewActivity {
    /// Fresh activity with an in-memory host.
    pub fn new() -> WebViewActivity {
        WebViewActivity::with_host(WebViewHost::new())
    }

    /// Wrap an existing host (fetcher, settings, prefs and backend preserved).
    pub fn with_host(host: WebViewHost) -> WebViewActivity {
        let mut activity = WebViewActivity {
            host,
            lifecycle: LifecycleState::Initial,
            node: WebViewNode::new(0),
            progress: ProgressState::idle(),
            progress_bar_enabled: true,
            oauth_callback: None,
            download_interception: true,
            download_extensions: DOWNLOAD_EXTENSIONS
                .iter()
                .map(|s| s.to_string())
                .collect(),
            downloads: Vec::new(),
            download_listener: None,
            events: Vec::new(),
            listener: None,
        };
        activity.sync_content();
        activity
    }

    /// Activity backed by prefs, restoring persisted settings/history/cookies.
    pub fn with_prefs(prefs: SharedPreferences) -> Result<WebViewActivity, ActivityError> {
        let host = WebViewHost::with_prefs(prefs)?;
        Ok(WebViewActivity::with_host(host))
    }

    /// Activity backed by a SharedPreferences XML file.
    pub fn open(path: impl Into<PathBuf>) -> Result<WebViewActivity, ActivityError> {
        let host = WebViewHost::open(path)?;
        Ok(WebViewActivity::with_host(host))
    }

    pub fn host(&self) -> &WebViewHost {
        &self.host
    }

    pub fn host_mut(&mut self) -> &mut WebViewHost {
        &mut self.host
    }

    // -- lifecycle ----------------------------------------------------------

    pub fn lifecycle(&self) -> LifecycleState {
        self.lifecycle
    }

    pub fn is_created(&self) -> bool {
        self.lifecycle != LifecycleState::Initial && self.lifecycle != LifecycleState::Destroyed
    }

    pub fn is_resumed(&self) -> bool {
        self.lifecycle == LifecycleState::Resumed
    }

    pub fn is_paused(&self) -> bool {
        self.lifecycle == LifecycleState::Paused
    }

    pub fn is_destroyed(&self) -> bool {
        self.lifecycle == LifecycleState::Destroyed
    }

    /// `onCreate`: only valid once, from the initial state.
    pub fn on_create(&mut self) -> Result<(), ActivityError> {
        if self.lifecycle != LifecycleState::Initial {
            return Err(ActivityError::invalid_state(format!(
                "on_create called in state {:?}",
                self.lifecycle
            )));
        }
        self.lifecycle = LifecycleState::Created;
        self.sync_content();
        self.emit(ActivityEvent::Lifecycle {
            state: self.lifecycle,
        });
        Ok(())
    }

    /// `onResume`: valid after `onCreate` or from the paused state.
    pub fn on_resume(&mut self) -> Result<(), ActivityError> {
        match self.lifecycle {
            LifecycleState::Created | LifecycleState::Paused => {
                self.lifecycle = LifecycleState::Resumed;
                self.sync_content();
                self.emit(ActivityEvent::Lifecycle {
                    state: self.lifecycle,
                });
                Ok(())
            }
            other => Err(ActivityError::invalid_state(format!(
                "on_resume called in state {:?}",
                other
            ))),
        }
    }

    /// `onPause`: valid from the resumed state; persists host state.
    pub fn on_pause(&mut self) -> Result<(), ActivityError> {
        if self.lifecycle != LifecycleState::Resumed {
            return Err(ActivityError::invalid_state(format!(
                "on_pause called in state {:?}",
                self.lifecycle
            )));
        }
        self.lifecycle = LifecycleState::Paused;
        self.emit(ActivityEvent::Lifecycle {
            state: self.lifecycle,
        });
        self.host.save()?;
        Ok(())
    }

    /// `onDestroy`: detaches any backend, persists host state and parks the
    /// activity. Idempotent; all further navigation/render calls fail with
    /// [`ActivityErrorKind::Destroyed`].
    pub fn destroy(&mut self) {
        if self.lifecycle == LifecycleState::Destroyed {
            return;
        }
        self.lifecycle = LifecycleState::Destroyed;
        self.host.detach_backend();
        let _ = self.host.save();
        self.progress = ProgressState::idle();
        self.show_progress(false);
        self.emit(ActivityEvent::Lifecycle {
            state: LifecycleState::Destroyed,
        });
        self.emit(ActivityEvent::Destroyed);
    }

    fn ensure_alive(&self) -> Result<(), ActivityError> {
        if self.lifecycle == LifecycleState::Destroyed {
            Err(ActivityError::destroyed())
        } else {
            Ok(())
        }
    }

    // -- navigation ---------------------------------------------------------

    fn begin_load(&mut self, url: &str) {
        self.update_progress(ProgressState::at(PROGRESS_START));
        self.emit(ActivityEvent::LoadStarted {
            url: url.to_string(),
        });
    }

    fn finish_outcome(
        &mut self,
        outcome: Result<NavigationOutcome, HostError>,
    ) -> Result<ActivityNavigation, ActivityError> {
        match outcome {
            Ok(NavigationOutcome::Loaded { url, title, source }) => {
                self.update_progress(ProgressState::at(PROGRESS_DONE));
                self.sync_content();
                self.emit(ActivityEvent::LoadFinished {
                    url: url.clone(),
                    title: title.clone(),
                    source,
                });
                Ok(ActivityNavigation::Loaded { url, title, source })
            }
            Ok(NavigationOutcome::OAuthRedirect(callback)) => {
                self.oauth_callback = Some(callback.clone());
                self.update_progress(ProgressState::idle());
                self.emit(ActivityEvent::OAuthRedirect {
                    callback: callback.clone(),
                });
                Ok(ActivityNavigation::OAuthRedirect(callback))
            }
            Err(err) => {
                self.update_progress(ProgressState::idle());
                Err(ActivityError::from(err))
            }
        }
    }

    /// `WebView.loadUrl`: OAuth redirects are handed back as callbacks,
    /// downloadable links become [`DownloadRequest`]s, everything else
    /// navigates through the host.
    pub fn load_url(&mut self, url: &str) -> Result<ActivityNavigation, ActivityError> {
        self.ensure_alive()?;
        let target = url.trim();
        let oauth = self.host.is_oauth_redirect(target);
        if !oauth && self.should_intercept_download(target) {
            let request = self.request_download(target);
            return Ok(ActivityNavigation::Download(request));
        }
        if !oauth {
            self.begin_load(target);
        }
        let outcome = self.host.load_url(target);
        self.finish_outcome(outcome)
    }

    /// `WebView.loadData`.
    pub fn load_data(
        &mut self,
        data: &str,
        mime_type: &str,
        encoding: &str,
    ) -> Result<ActivityNavigation, ActivityError> {
        self.ensure_alive()?;
        self.begin_load("about:blank");
        let outcome = self.host.load_data(data, mime_type, encoding);
        self.finish_outcome(outcome)
    }

    /// `WebView.loadDataWithBaseURL`.
    pub fn load_data_with_base_url(
        &mut self,
        base_url: Option<&str>,
        data: &str,
        mime_type: &str,
        encoding: &str,
        history_url: Option<&str>,
    ) -> Result<ActivityNavigation, ActivityError> {
        self.ensure_alive()?;
        let started = history_url
            .filter(|s| !s.trim().is_empty())
            .or_else(|| base_url.filter(|s| !s.trim().is_empty()))
            .unwrap_or("about:blank")
            .trim()
            .to_string();
        self.begin_load(&started);
        let outcome = self
            .host
            .load_data_with_base_url(base_url, data, mime_type, encoding, history_url);
        self.finish_outcome(outcome)
    }

    /// Back key handling: pop the WebView history if possible, otherwise tell
    /// the activity to finish.
    pub fn on_back_pressed(&mut self) -> BackResult {
        if self.lifecycle == LifecycleState::Destroyed {
            return BackResult::ExitActivity;
        }
        if self.host.can_go_back() {
            self.set_progress(PROGRESS_START);
            self.emit(ActivityEvent::LoadStarted {
                url: self.host.current_url(),
            });
            if self.host.go_back() {
                self.set_progress(PROGRESS_DONE);
                self.sync_content();
                let url = self.host.current_url();
                let title = self.host.title();
                self.emit(ActivityEvent::LoadFinished {
                    url: url.clone(),
                    title,
                    source: NavigationSource::Engine,
                });
                self.emit(ActivityEvent::BackHandled { url });
                return BackResult::HandledByWebView;
            }
            self.set_progress(0);
        }
        self.emit(ActivityEvent::BackUnhandled);
        BackResult::ExitActivity
    }

    /// Convenience alias matching `KeyEvent.KEYCODE_BACK`.
    pub fn on_key_back(&mut self) -> BackResult {
        self.on_back_pressed()
    }

    /// Current page URL.
    pub fn url(&self) -> String {
        self.host.current_url()
    }

    /// Current page title.
    pub fn title(&self) -> String {
        self.host.title()
    }

    /// Refresh the view node's DOM snapshot from the host.
    pub fn sync_content(&mut self) {
        let url = self.host.current_url();
        let title = self.host.title();
        let text = self.host.document_text();
        let links = self.host.engine().links().to_vec();
        let images = self.host.engine().images().to_vec();
        let content = &mut self.node.content;
        content.url = url;
        content.title = title;
        content.text = text;
        content.links = links;
        content.images = images;
    }

    // -- OAuth redirects ----------------------------------------------------

    pub fn register_oauth_redirect(&mut self, uri: &str) {
        self.host.register_oauth_redirect(uri);
    }

    pub fn register_oauth_redirect_prefix(&mut self, prefix: &str) {
        self.host.register_oauth_redirect_prefix(prefix);
    }

    pub fn is_oauth_redirect(&self, url: &str) -> bool {
        self.host.is_oauth_redirect(url)
    }

    pub fn oauth_callback(&self) -> Option<&OAuthCallback> {
        self.oauth_callback
            .as_ref()
            .or_else(|| self.host.oauth_callback())
    }

    pub fn take_oauth_callback(&mut self) -> Option<OAuthCallback> {
        let host_cb = self.host.take_oauth_callback();
        self.oauth_callback.take().or(host_cb)
    }

    // -- JavaScript bridge --------------------------------------------------

    /// Register a Java-object-style bridge exposed to page scripts as
    /// `window.<name>.<method>(...)`.
    pub fn register_bridge<F>(&mut self, name: &str, handler: F) -> Result<(), ActivityError>
    where
        F: FnMut(&str, &[JsValue]) -> Result<JsValue, String> + 'static,
    {
        self.ensure_alive()?;
        self.host.register_bridge(name, handler)?;
        Ok(())
    }

    pub fn unregister_bridge(&mut self, name: &str) -> bool {
        self.host.unregister_bridge(name)
    }

    pub fn bridge_names(&self) -> &[String] {
        self.host.bridge_names()
    }

    pub fn has_bridge(&self, name: &str) -> bool {
        self.host.has_bridge(name)
    }

    pub fn evaluate_javascript(&mut self, script: &str) -> Result<JsValue, ActivityError> {
        self.ensure_alive()?;
        Ok(self.host.evaluate_javascript(script)?)
    }

    pub fn dispatch_bridge_call(&mut self, call: &JsCall) -> Result<JsValue, ActivityError> {
        self.ensure_alive()?;
        Ok(self.host.dispatch_bridge_call(call)?)
    }

    pub fn bridge_shim(&self) -> String {
        self.host.bridge_shim()
    }

    // -- progress bar -------------------------------------------------------

    pub fn progress(&self) -> ProgressState {
        self.progress
    }

    pub fn progress_bar_enabled(&self) -> bool {
        self.progress_bar_enabled
    }

    pub fn set_progress_bar_enabled(&mut self, enabled: bool) {
        self.progress_bar_enabled = enabled;
    }

    /// `WebChromeClient.onProgressChanged` hook: clamp to 0..=100 and update
    /// the bar state.
    pub fn set_progress(&mut self, percent: u8) {
        self.update_progress(ProgressState::at(percent));
    }

    fn update_progress(&mut self, state: ProgressState) {
        if self.progress != state {
            self.progress = state;
            self.emit(ActivityEvent::Progress { progress: state });
        }
    }

    fn show_progress(&mut self, visible: bool) {
        if self.progress.visible != visible {
            self.progress.visible = visible;
            self.emit(ActivityEvent::Progress {
                progress: self.progress,
            });
        }
    }

    // -- downloads ----------------------------------------------------------

    pub fn download_interception(&self) -> bool {
        self.download_interception
    }

    pub fn set_download_interception(&mut self, enabled: bool) {
        self.download_interception = enabled;
    }

    pub fn download_extensions(&self) -> &[String] {
        &self.download_extensions
    }

    pub fn set_download_extensions(&mut self, extensions: &[&str]) {
        self.download_extensions = extensions
            .iter()
            .map(|e| e.trim().trim_start_matches('.').to_ascii_lowercase())
            .filter(|e| !e.is_empty())
            .collect();
    }

    /// True when `url` is an http(s)/relative link whose extension is in the
    /// download list. OAuth redirects and custom schemes are never downloads.
    pub fn should_intercept_download(&self, url: &str) -> bool {
        if !self.download_interception {
            return false;
        }
        let trimmed = url.trim();
        if trimmed.is_empty() {
            return false;
        }
        if let Some(scheme) = url_scheme(trimmed) {
            if scheme != "http" && scheme != "https" {
                return false;
            }
        }
        match extension_of(trimmed) {
            Some(ext) => self.download_extensions.iter().any(|e| *e == ext),
            None => false,
        }
    }

    /// Record a download and notify the listener (mirrors
    /// `DownloadListener.onDownloadStart`).
    pub fn request_download(&mut self, url: &str) -> DownloadRequest {
        let mut request = DownloadRequest::new(url);
        let agent = self.host.settings().user_agent_string.clone();
        if !agent.is_empty() {
            request.user_agent = Some(agent);
        }
        if request.mime_type.is_none() {
            request.mime_type = Some("application/octet-stream".to_string());
        }
        self.downloads.push(request.clone());
        if let Some(listener) = self.download_listener.as_mut() {
            listener(&request);
        }
        self.emit(ActivityEvent::DownloadRequested {
            request: request.clone(),
        });
        request
    }

    pub fn downloads(&self) -> &[DownloadRequest] {
        &self.downloads
    }

    pub fn take_downloads(&mut self) -> Vec<DownloadRequest> {
        std::mem::take(&mut self.downloads)
    }

    pub fn clear_downloads(&mut self) {
        self.downloads.clear();
    }

    pub fn set_download_listener<F>(&mut self, listener: F)
    where
        F: FnMut(&DownloadRequest) + 'static,
    {
        self.download_listener = Some(Box::new(listener));
    }

    // -- view tree node -----------------------------------------------------

    pub fn node(&self) -> &WebViewNode {
        &self.node
    }

    pub fn node_mut(&mut self) -> &mut WebViewNode {
        &mut self.node
    }

    pub fn content(&self) -> &WebViewContent {
        self.node.content()
    }

    /// Capture the current DOM as a page frame at `width` x `height` and store
    /// it on the view node. The attached backend is used when it can produce
    /// pixels, otherwise the engine's DOM renderer.
    pub fn capture_frame(&mut self, width: usize, height: usize) -> Result<FrameImage, ActivityError> {
        self.ensure_alive()?;
        if width == 0 || height == 0 {
            return Err(ActivityError::new(
                ActivityErrorKind::InvalidSize,
                format!("invalid view size {}x{}", width, height),
            ));
        }
        let shot = self.host.screenshot(width as i32, height as i32)?;
        let frame = FrameImage {
            url: self.host.current_url(),
            width: shot.width as usize,
            height: shot.height as usize,
            pixels: shot.pixels,
            source: shot.source,
        };
        self.node.set_frame(frame.clone());
        Ok(frame)
    }

    /// Draw the last captured frame (and progress bar) into an existing
    /// canvas at the node's bounds.
    pub fn draw_into(&self, canvas: &mut Canvas) -> bool {
        self.node
            .draw(canvas, effective_progress(self.progress, self.progress_bar_enabled))
    }

    /// Render the current DOM through `ui_skia` into RGBA8888 pixels: the page
    /// frame is captured at `width` x `height`, blitted into a white canvas
    /// clipped to the node bounds, then the progress bar overlay is painted.
    pub fn render_rgba(
        &mut self,
        width: usize,
        height: usize,
    ) -> Result<RenderedView, ActivityError> {
        let frame = self.capture_frame(width, height)?;
        let source = frame.source;
        let mut canvas = Canvas::with_color(width, height, Color::WHITE);
        self.draw_into(&mut canvas);
        Ok(RenderedView {
            width,
            height,
            pixels: canvas.to_rgba(),
            source,
            progress: self.progress,
        })
    }

    // -- events -------------------------------------------------------------

    pub fn events(&self) -> &[ActivityEvent] {
        &self.events
    }

    pub fn take_events(&mut self) -> Vec<ActivityEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn clear_events(&mut self) {
        self.events.clear();
    }

    pub fn set_event_listener<F>(&mut self, listener: F)
    where
        F: FnMut(&ActivityEvent) + 'static,
    {
        self.listener = Some(Box::new(listener));
    }

    fn emit(&mut self, event: ActivityEvent) {
        if let Some(listener) = self.listener.as_mut() {
            listener(&event);
        }
        self.events.push(event);
        if self.events.len() > MAX_EVENTS {
            let excess = self.events.len() - MAX_EVENTS;
            self.events.drain(..excess);
        }
    }
}

fn effective_progress(progress: ProgressState, enabled: bool) -> ProgressState {
    if enabled {
        progress
    } else {
        ProgressState {
            visible: false,
            progress: progress.progress,
        }
    }
}
