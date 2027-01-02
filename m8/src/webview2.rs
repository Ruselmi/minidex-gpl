// SPDX-License-Identifier: GPL-3.0-or-later
//! Windows WebView2 native bridge for the M8 runtime.
//!
//! The bridge dynamically loads `WebView2Loader.dll` at runtime (no link-time
//! dependency on the WebView2 SDK) and drives the WebView2 COM interfaces
//! through raw vtables. On non-Windows hosts, and on Windows whenever the
//! loader or the WebView2 Runtime is unavailable, a deterministic in-process
//! [`MockWebView2`] backend exposing the same API is used so navigation, the
//! script bridge and web-message bridging stay testable headless.

use std::collections::VecDeque;
use std::fmt;
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------------------
// Errors, configuration and event types
// ---------------------------------------------------------------------------

/// Errors returned by the WebView2 bridge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WebView2Error {
    /// The view has been closed and no longer accepts operations.
    Closed,
    /// A navigation URL did not use an allowed scheme (`http`, `https`, `file`, `about`, `data`).
    InvalidUrl(String),
    /// Configuration or API argument was rejected.
    InvalidArgument(String),
    /// Native WebView2 support is not available on this host (missing loader or non-Windows).
    BackendUnavailable(String),
    /// A native COM call returned a failing `HRESULT`.
    Native(String),
    /// An asynchronous WebView2 operation did not complete within its timeout.
    Timeout(String),
}

impl fmt::Display for WebView2Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WebView2Error::Closed => write!(f, "WebView2 instance is closed"),
            WebView2Error::InvalidUrl(url) => write!(f, "unsupported navigation URL: {url}"),
            WebView2Error::InvalidArgument(msg) => write!(f, "invalid WebView2 argument: {msg}"),
            WebView2Error::BackendUnavailable(msg) => write!(f, "WebView2 backend unavailable: {msg}"),
            WebView2Error::Native(msg) => write!(f, "WebView2 native error: {msg}"),
            WebView2Error::Timeout(msg) => write!(f, "WebView2 timeout: {msg}"),
        }
    }
}

impl std::error::Error for WebView2Error {}

/// Which backend a [`WebView2`] instance should use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackendPreference {
    /// Try the native Windows WebView2 backend; fall back to the mock when
    /// `allow_mock_fallback` is set.
    Auto,
    /// Require the native Windows WebView2 backend (subject to `allow_mock_fallback`).
    Native,
    /// Always use the deterministic in-process mock backend.
    Mock,
}

/// The backend actually backing a [`WebView2`] instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebView2BackendKind {
    Mock,
    Native,
}

/// Lifecycle state of the high-level [`WebView2`] wrapper.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebView2State {
    Initializing,
    Ready,
    Closed,
}

/// Navigation state derived from backend events.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NavigationState {
    Idle,
    Loading { url: String },
    Loaded { url: String },
    Failed { url: String, error: String },
}

/// Events emitted by the bridge, in delivery order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WebView2Event {
    NavigationStarting(String),
    NavigationCompleted { url: String, success: bool },
    InitScriptRegistered(String),
    ScriptResult { id: u64, result_json: String },
    ScriptError { id: u64, message: String },
    WebMessageReceived(String),
    DocumentTitleChanged(String),
    VisibilityChanged(bool),
    Closed,
}

/// Configuration for a [`WebView2`] host window and bridge.
#[derive(Debug, Clone)]
pub struct WebView2Config {
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub url: Option<String>,
    pub html: Option<String>,
    pub visible: bool,
    pub backend: BackendPreference,
    pub allow_mock_fallback: bool,
    pub loader_path: Option<PathBuf>,
    pub user_data_folder: Option<PathBuf>,
    pub browser_executable_folder: Option<PathBuf>,
    pub init_timeout_ms: u64,
}

impl Default for WebView2Config {
    fn default() -> Self {
        Self {
            title: "MiniDeX M8".to_string(),
            width: 960,
            height: 640,
            url: None,
            html: None,
            visible: true,
            backend: BackendPreference::Auto,
            allow_mock_fallback: true,
            loader_path: None,
            user_data_folder: None,
            browser_executable_folder: None,
            init_timeout_ms: 10_000,
        }
    }
}

// ---------------------------------------------------------------------------
// URL helpers
// ---------------------------------------------------------------------------

const ALLOWED_SCHEMES: [&str; 5] = ["http://", "https://", "file://", "about:", "data:"];

/// Validate a navigation URL against the schemes WebView2 accepts here.
pub fn validate_url(url: &str) -> Result<(), WebView2Error> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Err(WebView2Error::InvalidUrl(url.to_string()));
    }
    for scheme in ALLOWED_SCHEMES {
        if let Some(rest) = trimmed.strip_prefix(scheme) {
            if !rest.is_empty() {
                return Ok(());
            }
        }
    }
    Err(WebView2Error::InvalidUrl(url.to_string()))
}

/// Percent-encode HTML into a `data:text/html;charset=utf-8,...` URL suitable
/// for `Navigate`.
pub fn html_data_url(html: &str) -> String {
    let mut out = String::with_capacity(32 + html.len() * 2);
    out.push_str("data:text/html;charset=utf-8,");
    for byte in html.bytes() {
        let ch = byte as char;
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | '~') {
            out.push(ch);
        } else {
            out.push('%');
            out.push_str(&format!("{byte:02X}"));
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Loader discovery (platform neutral)
// ---------------------------------------------------------------------------

/// Candidate `WebView2Loader.dll` locations in search order:
/// `M8_WEBVIEW2_LOADER` / `WEBVIEW2_LOADER_PATH`, then the executable
/// directory (plus `runtimes/win-x64/native`) and the working directory.
pub fn candidate_loader_paths() -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    for var in ["M8_WEBVIEW2_LOADER", "WEBVIEW2_LOADER_PATH"] {
        if let Some(path) = std::env::var_os(var) {
            if !path.is_empty() {
                candidates.push(PathBuf::from(path));
            }
        }
    }
    let file_names = ["WebView2Loader.dll", "WebView2Loader_x64.dll"];
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            roots.push(dir.to_path_buf());
            roots.push(dir.join("runtimes").join("win-x64").join("native"));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        roots.push(cwd.join("runtimes").join("win-x64").join("native"));
        roots.push(cwd);
    }
    for root in &roots {
        for name in file_names {
            candidates.push(root.join(name));
        }
    }
    candidates
}

/// Return the first existing file from `candidates`.
pub fn locate_webview2_loader_from(candidates: &[PathBuf]) -> Option<PathBuf> {
    candidates.iter().find(|path| path.is_file()).cloned()
}

/// Locate `WebView2Loader.dll` on disk, if present.
pub fn locate_webview2_loader() -> Option<PathBuf> {
    locate_webview2_loader_from(&candidate_loader_paths())
}

// ---------------------------------------------------------------------------
// Mock backend
// ---------------------------------------------------------------------------

/// In-process mock of the WebView2 bridge used for tests and non-Windows
/// hosts. It models a tiny single-tab browser: history, navigation events,
/// injected init scripts, executed scripts with canned JSON results, and
/// posted/received web messages.
pub struct MockWebView2 {
    events: VecDeque<WebView2Event>,
    url: Option<String>,
    html: Option<String>,
    history: Vec<String>,
    history_index: usize,
    visible: bool,
    closed: bool,
    init_scripts: Vec<(String, String)>,
    executed_scripts: Vec<String>,
    posted_messages: Vec<(String, bool)>,
    script_results: Vec<(String, String)>,
    next_script_id: u64,
    next_init_id: u64,
}

impl MockWebView2 {
    pub fn new(config: &WebView2Config) -> Self {
        let mut mock = Self {
            events: VecDeque::new(),
            url: None,
            html: None,
            history: Vec::new(),
            history_index: 0,
            visible: config.visible,
            closed: false,
            init_scripts: Vec::new(),
            executed_scripts: Vec::new(),
            posted_messages: Vec::new(),
            script_results: Vec::new(),
            next_script_id: 0,
            next_init_id: 0,
        };
        if let Some(url) = &config.url {
            let _ = mock.navigate(url);
        } else if let Some(html) = &config.html {
            let _ = mock.navigate_to_string(html);
        }
        mock
    }

    fn ensure_open(&self) -> Result<(), WebView2Error> {
        if self.closed {
            Err(WebView2Error::Closed)
        } else {
            Ok(())
        }
    }

    fn push_history(&mut self, url: &str) {
        if self.history.is_empty() {
            self.history.push(url.to_string());
            self.history_index = 0;
        } else {
            self.history.truncate(self.history_index + 1);
            self.history.push(url.to_string());
            self.history_index = self.history.len() - 1;
        }
    }

    fn emit_navigation(&mut self, url: &str) {
        self.url = Some(url.to_string());
        self.events
            .push_back(WebView2Event::NavigationStarting(url.to_string()));
        self.events.push_back(WebView2Event::NavigationCompleted {
            url: url.to_string(),
            success: true,
        });
    }

    pub fn url(&self) -> Option<&str> {
        self.url.as_deref()
    }

    /// Last HTML passed to `load_html` / `navigate_to_string`.
    pub fn html(&self) -> Option<&str> {
        self.html.as_deref()
    }

    pub fn history(&self) -> &[String] {
        &self.history
    }

    pub fn history_index(&self) -> usize {
        self.history_index
    }

    /// `(id, script)` pairs registered through `add_init_script`.
    pub fn init_scripts(&self) -> &[(String, String)] {
        &self.init_scripts
    }

    /// JavaScript snippets passed to `execute_script`, in call order.
    pub fn executed_scripts(&self) -> &[String] {
        &self.executed_scripts
    }

    /// `(payload, as_json)` pairs passed to `post_web_message`.
    pub fn posted_messages(&self) -> &[(String, bool)] {
        &self.posted_messages
    }

    /// Queue a page-to-host `chrome.webview.postMessage` message.
    pub fn push_web_message(&mut self, message: &str) {
        self.events
            .push_back(WebView2Event::WebMessageReceived(message.to_string()));
    }

    /// Configure the JSON result returned when an executed script contains
    /// `script_substring`. Unmatched scripts resolve to JSON `null`.
    pub fn set_script_result(&mut self, script_substring: &str, result_json: &str) {
        self.script_results
            .push((script_substring.to_string(), result_json.to_string()));
    }

    fn script_result_for(&self, script: &str) -> String {
        self.script_results
            .iter()
            .find(|(needle, _)| script.contains(needle.as_str()))
            .map(|(_, result)| result.clone())
            .unwrap_or_else(|| "null".to_string())
    }
}

impl WebView2Backend for MockWebView2 {
    fn kind(&self) -> WebView2BackendKind {
        WebView2BackendKind::Mock
    }

    fn navigate(&mut self, url: &str) -> Result<(), WebView2Error> {
        self.ensure_open()?;
        validate_url(url)?;
        self.push_history(url);
        self.html = None;
        self.emit_navigation(url);
        Ok(())
    }

    fn navigate_to_string(&mut self, html: &str) -> Result<(), WebView2Error> {
        self.ensure_open()?;
        self.html = Some(html.to_string());
        self.push_history("about:blank");
        self.emit_navigation("about:blank");
        Ok(())
    }

    fn post_web_message(&mut self, message: &str, as_json: bool) -> Result<(), WebView2Error> {
        self.ensure_open()?;
        self.posted_messages
            .push((message.to_string(), as_json));
        Ok(())
    }

    fn add_init_script(&mut self, script: &str) -> Result<String, WebView2Error> {
        self.ensure_open()?;
        self.next_init_id += 1;
        let id = format!("m8-init-{}", self.next_init_id);
        self.init_scripts.push((id.clone(), script.to_string()));
        self.events
            .push_back(WebView2Event::InitScriptRegistered(id.clone()));
        Ok(id)
    }

    fn execute_script(&mut self, script: &str) -> Result<u64, WebView2Error> {
        self.ensure_open()?;
        let id = self.next_script_id;
        self.next_script_id += 1;
        self.executed_scripts.push(script.to_string());
        let result_json = self.script_result_for(script);
        self.events
            .push_back(WebView2Event::ScriptResult { id, result_json });
        Ok(id)
    }

    fn go_back(&mut self) -> Result<bool, WebView2Error> {
        self.ensure_open()?;
        if self.history.is_empty() || self.history_index == 0 {
            return Ok(false);
        }
        self.history_index -= 1;
        let target = self.history[self.history_index].clone();
        self.emit_navigation(&target);
        Ok(true)
    }

    fn go_forward(&mut self) -> Result<bool, WebView2Error> {
        self.ensure_open()?;
        if self.history_index + 1 >= self.history.len() {
            return Ok(false);
        }
        self.history_index += 1;
        let target = self.history[self.history_index].clone();
        self.emit_navigation(&target);
        Ok(true)
    }

    fn reload(&mut self) -> Result<(), WebView2Error> {
        self.ensure_open()?;
        if let Some(url) = self.url.clone() {
            self.emit_navigation(&url);
        }
        Ok(())
    }

    fn can_go_back(&self) -> bool {
        !self.history.is_empty() && self.history_index > 0
    }

    fn can_go_forward(&self) -> bool {
        !self.history.is_empty() && self.history_index + 1 < self.history.len()
    }

    fn set_visible(&mut self, visible: bool) -> Result<(), WebView2Error> {
        self.ensure_open()?;
        self.visible = visible;
        self.events.push_back(WebView2Event::VisibilityChanged(visible));
        Ok(())
    }

    fn is_visible(&self) -> bool {
        self.visible
    }

    fn close(&mut self) -> Result<(), WebView2Error> {
        if self.closed {
            return Ok(());
        }
        self.closed = true;
        self.events.push_back(WebView2Event::Closed);
        Ok(())
    }

    fn is_closed(&self) -> bool {
        self.closed
    }

    fn pump(&mut self) -> Result<(), WebView2Error> {
        Ok(())
    }

    fn drain_events(&mut self) -> Vec<WebView2Event> {
        self.events.drain(..).collect()
    }

    fn as_mock_mut(&mut self) -> Option<&mut MockWebView2> {
        Some(self)
    }
}

// ---------------------------------------------------------------------------
// Backend trait
// ---------------------------------------------------------------------------

trait WebView2Backend {
    fn kind(&self) -> WebView2BackendKind;
    fn navigate(&mut self, url: &str) -> Result<(), WebView2Error>;
    fn navigate_to_string(&mut self, html: &str) -> Result<(), WebView2Error>;
    fn post_web_message(&mut self, message: &str, as_json: bool) -> Result<(), WebView2Error>;
    fn add_init_script(&mut self, script: &str) -> Result<String, WebView2Error>;
    fn execute_script(&mut self, script: &str) -> Result<u64, WebView2Error>;
    fn go_back(&mut self) -> Result<bool, WebView2Error>;
    fn go_forward(&mut self) -> Result<bool, WebView2Error>;
    fn reload(&mut self) -> Result<(), WebView2Error>;
    fn can_go_back(&self) -> bool;
    fn can_go_forward(&self) -> bool;
    fn set_visible(&mut self, visible: bool) -> Result<(), WebView2Error>;
    fn is_visible(&self) -> bool;
    fn close(&mut self) -> Result<(), WebView2Error>;
    fn is_closed(&self) -> bool;
    fn pump(&mut self) -> Result<(), WebView2Error>;
    fn drain_events(&mut self) -> Vec<WebView2Event>;
    fn as_mock_mut(&mut self) -> Option<&mut MockWebView2> {
        None
    }
}

fn create_native_backend(
    config: &WebView2Config,
) -> Result<Box<dyn WebView2Backend>, WebView2Error> {
    #[cfg(windows)]
    {
        native::NativeWebView2::new(config)
            .map(|backend| Box::new(backend) as Box<dyn WebView2Backend>)
    }
    #[cfg(not(windows))]
    {
        let _ = config;
        Err(WebView2Error::BackendUnavailable(
            "native WebView2 backend is only available on Windows".to_string(),
        ))
    }
}

fn create_backend(
    config: &WebView2Config,
) -> Result<(Box<dyn WebView2Backend>, Option<String>), WebView2Error> {
    match config.backend {
        BackendPreference::Mock => Ok((Box::new(MockWebView2::new(config)), None)),
        BackendPreference::Auto | BackendPreference::Native => match create_native_backend(config) {
            Ok(backend) => Ok((backend, None)),
            Err(err) => {
                if config.allow_mock_fallback {
                    Ok((Box::new(MockWebView2::new(config)), Some(err.to_string())))
                } else {
                    Err(err)
                }
            }
        },
    }
}

// ---------------------------------------------------------------------------
// Safe wrapper
// ---------------------------------------------------------------------------

/// Safe high-level WebView2 wrapper: a host window plus a `CoreWebView2`
/// controller, with navigation, HTML/data loading, script injection and
/// execution, web-message posting, history controls, visibility and close.
pub struct WebView2 {
    backend: Box<dyn WebView2Backend>,
    state: WebView2State,
    navigation: NavigationState,
    current_url: Option<String>,
    title: Option<String>,
    visible: bool,
    fallback_reason: Option<String>,
    pending_events: VecDeque<WebView2Event>,
}

impl WebView2 {
    /// Create a new WebView2 host. Native initialization failures fall back to
    /// the mock backend when `config.allow_mock_fallback` is set.
    pub fn new(config: WebView2Config) -> Result<Self, WebView2Error> {
        if config.width == 0 || config.height == 0 {
            return Err(WebView2Error::InvalidArgument(
                "width and height must be non-zero".to_string(),
            ));
        }
        if let Some(url) = &config.url {
            validate_url(url)?;
        }
        let (backend, fallback_reason) = create_backend(&config)?;
        let visible = backend.is_visible();
        let mut view = Self {
            backend,
            state: WebView2State::Ready,
            navigation: NavigationState::Idle,
            current_url: None,
            title: None,
            visible,
            fallback_reason,
            pending_events: VecDeque::new(),
        };
        view.refresh();
        Ok(view)
    }

    /// Create a WebView2 wrapper forced onto the in-process mock backend.
    pub fn new_mock(mut config: WebView2Config) -> Result<Self, WebView2Error> {
        config.backend = BackendPreference::Mock;
        Self::new(config)
    }

    fn ensure_open(&self) -> Result<(), WebView2Error> {
        if self.state == WebView2State::Closed || self.backend.is_closed() {
            Err(WebView2Error::Closed)
        } else {
            Ok(())
        }
    }

    fn refresh(&mut self) {
        let _ = self.backend.pump();
        let events = self.backend.drain_events();
        self.apply_events(&events);
        self.pending_events.extend(events);
    }

    fn apply_events(&mut self, events: &[WebView2Event]) {
        for event in events {
            match event {
                WebView2Event::NavigationStarting(url) => {
                    self.current_url = Some(url.clone());
                    self.navigation = NavigationState::Loading { url: url.clone() };
                }
                WebView2Event::NavigationCompleted { url, success } => {
                    self.current_url = Some(url.clone());
                    self.navigation = if *success {
                        NavigationState::Loaded { url: url.clone() }
                    } else {
                        NavigationState::Failed {
                            url: url.clone(),
                            error: "navigation failed".to_string(),
                        }
                    };
                }
                WebView2Event::DocumentTitleChanged(title) => {
                    self.title = Some(title.clone());
                }
                WebView2Event::VisibilityChanged(visible) => {
                    self.visible = *visible;
                }
                WebView2Event::Closed => {
                    self.state = WebView2State::Closed;
                    self.visible = false;
                }
                WebView2Event::InitScriptRegistered(_)
                | WebView2Event::ScriptResult { .. }
                | WebView2Event::ScriptError { .. }
                | WebView2Event::WebMessageReceived(_) => {}
            }
        }
    }

    pub fn backend_kind(&self) -> WebView2BackendKind {
        self.backend.kind()
    }

    /// Why the mock backend was chosen instead of native WebView2, if it was.
    pub fn fallback_reason(&self) -> Option<&str> {
        self.fallback_reason.as_deref()
    }

    pub fn state(&self) -> WebView2State {
        self.state
    }

    pub fn navigation_state(&self) -> &NavigationState {
        &self.navigation
    }

    pub fn current_url(&self) -> Option<&str> {
        self.current_url.as_deref()
    }

    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    /// Drain all events produced since the last call (pumping the backend
    /// message loop first on the native path).
    pub fn poll(&mut self) -> Vec<WebView2Event> {
        self.refresh();
        self.pending_events.drain(..).collect()
    }

    /// Alias for [`WebView2::poll`].
    pub fn take_events(&mut self) -> Vec<WebView2Event> {
        self.poll()
    }

    /// Navigate the view to `url` (`ICoreWebView2::Navigate`).
    pub fn navigate(&mut self, url: &str) -> Result<(), WebView2Error> {
        self.ensure_open()?;
        validate_url(url)?;
        let result = self.backend.navigate(url);
        self.refresh();
        result
    }

    /// Replace the document with `html` (`ICoreWebView2::NavigateToString`).
    pub fn load_html(&mut self, html: &str) -> Result<(), WebView2Error> {
        self.ensure_open()?;
        let result = self.backend.navigate_to_string(html);
        self.refresh();
        result
    }

    /// Load `html` through a percent-encoded `data:text/html` URL.
    pub fn load_data(&mut self, html: &str) -> Result<(), WebView2Error> {
        self.ensure_open()?;
        let url = html_data_url(html);
        let result = self.backend.navigate(&url);
        self.refresh();
        result
    }

    /// Post a JSON web message to the page (`PostWebMessageAsJson`).
    pub fn post_web_message(&mut self, json: &str) -> Result<(), WebView2Error> {
        self.ensure_open()?;
        if json.trim().is_empty() {
            return Err(WebView2Error::InvalidArgument(
                "web message must not be empty".to_string(),
            ));
        }
        self.backend.post_web_message(json, true)
    }

    /// Post a string web message to the page (`PostWebMessageAsString`).
    pub fn post_web_message_string(&mut self, text: &str) -> Result<(), WebView2Error> {
        self.ensure_open()?;
        self.backend.post_web_message(text, false)
    }

    /// Register `script` to run before page scripts on every future document
    /// (`AddScriptToExecuteOnDocumentCreated`). Returns the WebView2 script id.
    pub fn add_init_script(&mut self, script: &str) -> Result<String, WebView2Error> {
        self.ensure_open()?;
        if script.trim().is_empty() {
            return Err(WebView2Error::InvalidArgument(
                "init script must not be empty".to_string(),
            ));
        }
        let result = self.backend.add_init_script(script);
        self.refresh();
        result
    }

    /// Execute `script` in the current document (`ExecuteScript`). Returns the
    /// bridge-assigned script id; the JSON result arrives as
    /// [`WebView2Event::ScriptResult`].
    pub fn execute_script(&mut self, script: &str) -> Result<u64, WebView2Error> {
        self.ensure_open()?;
        if script.trim().is_empty() {
            return Err(WebView2Error::InvalidArgument(
                "script must not be empty".to_string(),
            ));
        }
        let result = self.backend.execute_script(script);
        self.refresh();
        result
    }

    /// Navigate back in history. Returns `false` when at the start of history.
    pub fn go_back(&mut self) -> Result<bool, WebView2Error> {
        self.ensure_open()?;
        let result = self.backend.go_back();
        self.refresh();
        result
    }

    /// Navigate forward in history. Returns `false` when at the end of history.
    pub fn go_forward(&mut self) -> Result<bool, WebView2Error> {
        self.ensure_open()?;
        let result = self.backend.go_forward();
        self.refresh();
        result
    }

    /// Reload the current document.
    pub fn reload(&mut self) -> Result<(), WebView2Error> {
        self.ensure_open()?;
        let result = self.backend.reload();
        self.refresh();
        result
    }

    pub fn can_go_back(&self) -> bool {
        self.state != WebView2State::Closed && self.backend.can_go_back()
    }

    pub fn can_go_forward(&self) -> bool {
        self.state != WebView2State::Closed && self.backend.can_go_forward()
    }

    /// Show the host window and its WebView controller.
    pub fn show(&mut self) -> Result<(), WebView2Error> {
        self.set_visible(true)
    }

    /// Hide the host window and its WebView controller.
    pub fn hide(&mut self) -> Result<(), WebView2Error> {
        self.set_visible(false)
    }

    /// Show or hide the host window (and set `ICoreWebView2Controller::IsVisible`).
    pub fn set_visible(&mut self, visible: bool) -> Result<(), WebView2Error> {
        self.ensure_open()?;
        let result = self.backend.set_visible(visible);
        self.refresh();
        if result.is_ok() {
            self.visible = visible;
        }
        result
    }

    /// Close the controller and destroy the host window. Idempotent.
    pub fn close(&mut self) -> Result<(), WebView2Error> {
        if self.state == WebView2State::Closed {
            return Ok(());
        }
        let result = self.backend.close();
        self.refresh();
        self.state = WebView2State::Closed;
        self.visible = false;
        result
    }

    /// Access mock-specific helpers; returns `None` for the native backend.
    pub fn mock_mut(&mut self) -> Option<&mut MockWebView2> {
        self.backend.as_mock_mut()
    }
}

// ---------------------------------------------------------------------------
// Windows native backend
// ---------------------------------------------------------------------------

#[cfg(windows)]
mod native {
    use super::*;
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::{mpsc, Arc, Mutex, OnceLock};
    use std::time::{Duration, Instant};

    type Hwnd = *mut c_void;
    type Hinstance = *mut c_void;
    type Hicon = *mut c_void;
    type Hcursor = *mut c_void;
    type Hbrush = *mut c_void;
    type Hmenu = *mut c_void;
    type WndProc = unsafe extern "system" fn(Hwnd, u32, usize, isize) -> isize;

    const S_OK: i32 = 0;
    const E_NOINTERFACE: i32 = 0x8000_4002u32 as i32;
    const E_POINTER: i32 = 0x8000_4003u32 as i32;

    const COINIT_APARTMENTTHREADED: u32 = 0x2;
    const COINIT_DISABLE_OLE1DDE: u32 = 0x4;

    const WS_OVERLAPPEDWINDOW: u32 = 0x00CF_0000;
    const WS_VISIBLE: u32 = 0x1000_0000;
    const CW_USEDEFAULT: i32 = 0x8000_0000u32 as i32;
    const SW_HIDE: i32 = 0;
    const SW_SHOW: i32 = 5;
    const PM_REMOVE: u32 = 1;

    // WebView2 handler IIDs (WebView2.h).
    const IID_IUNKNOWN: Guid = Guid {
        data1: 0,
        data2: 0,
        data3: 0,
        data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };
    const IID_ENV_COMPLETED: Guid = Guid {
        data1: 0x4e8a_3389,
        data2: 0xc9d8,
        data3: 0x4bd2,
        data4: [0xb6, 0xb5, 0x12, 0x4f, 0xee, 0x6c, 0xc1, 0x4d],
    };
    const IID_CONTROLLER_COMPLETED: Guid = Guid {
        data1: 0x6c48_19f3,
        data2: 0xc9b7,
        data3: 0x4260,
        data4: [0x81, 0x27, 0xc9, 0xf5, 0xbd, 0xe7, 0xf6, 0x8c],
    };
    const IID_EXECUTE_SCRIPT_COMPLETED: Guid = Guid {
        data1: 0x4951_1172,
        data2: 0xcc67,
        data3: 0x4bca,
        data4: [0x99, 0x23, 0x13, 0x71, 0x12, 0xf4, 0xc4, 0xcc],
    };
    const IID_ADD_SCRIPT_COMPLETED: Guid = Guid {
        data1: 0xb993_69f3,
        data2: 0x9b11,
        data3: 0x47b5,
        data4: [0xbc, 0x6f, 0x8e, 0x78, 0x95, 0xfc, 0xea, 0x17],
    };
    const IID_WEB_MESSAGE_RECEIVED: Guid = Guid {
        data1: 0x5721_3f19,
        data2: 0x00e6,
        data3: 0x49fa,
        data4: [0x8e, 0x07, 0x89, 0x8e, 0xa0, 0x1e, 0xcb, 0xd2],
    };
    const IID_NAVIGATION_COMPLETED: Guid = Guid {
        data1: 0xd33a_35bf,
        data2: 0x1c49,
        data3: 0x4f98,
        data4: [0x93, 0xab, 0x00, 0x6e, 0x05, 0x33, 0xfe, 0x1c],
    };
    const IID_NAVIGATION_STARTING: Guid = Guid {
        data1: 0x9adb_e429,
        data2: 0xf36d,
        data3: 0x432b,
        data4: [0x9d, 0xdc, 0xf8, 0x88, 0x1f, 0xbd, 0x76, 0xe3],
    };

    // -- Win32 FFI ---------------------------------------------------------

    #[repr(C)]
    struct WndClassExW {
        cb_size: u32,
        style: u32,
        lpfn_wnd_proc: Option<WndProc>,
        cb_cls_extra: i32,
        cb_wnd_extra: i32,
        h_instance: Hinstance,
        h_icon: Hicon,
        h_cursor: Hcursor,
        hbr_background: Hbrush,
        lpsz_menu_name: *const u16,
        lpsz_class_name: *const u16,
        h_icon_sm: Hicon,
    }

    #[repr(C)]
    struct Msg {
        hwnd: Hwnd,
        message: u32,
        w_param: usize,
        l_param: isize,
        time: u32,
        pt_x: i32,
        pt_y: i32,
        l_private: u32,
    }

    #[repr(C)]
    #[derive(Default, Clone, Copy)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleW(name: *const u16) -> Hinstance;
    }

    #[link(name = "user32")]
    extern "system" {
        fn RegisterClassExW(wc: *const WndClassExW) -> u16;
        fn CreateWindowExW(
            ex_style: u32,
            class_name: *const u16,
            window_name: *const u16,
            style: u32,
            x: i32,
            y: i32,
            width: i32,
            height: i32,
            parent: Hwnd,
            menu: Hmenu,
            instance: Hinstance,
            param: *mut c_void,
        ) -> Hwnd;
        fn DestroyWindow(hwnd: Hwnd) -> i32;
        fn ShowWindow(hwnd: Hwnd, cmd: i32) -> i32;
        fn UpdateWindow(hwnd: Hwnd) -> i32;
        fn DefWindowProcW(hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> isize;
        fn PeekMessageW(msg: *mut Msg, hwnd: Hwnd, min: u32, max: u32, remove: u32) -> i32;
        fn TranslateMessage(msg: *const Msg) -> i32;
        fn DispatchMessageW(msg: *const Msg) -> isize;
        fn GetClientRect(hwnd: Hwnd, rect: *mut Rect) -> i32;
    }

    #[link(name = "ole32")]
    extern "system" {
        fn CoInitializeEx(reserved: *mut c_void, coinit: u32) -> i32;
        fn CoUninitialize();
        fn CoTaskMemFree(pv: *mut c_void);
    }

    // -- String and window helpers ----------------------------------------

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    unsafe fn from_wide_ptr(ptr: *const u16) -> String {
        if ptr.is_null() {
            return String::new();
        }
        let mut len = 0usize;
        while *ptr.add(len) != 0 {
            len += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len))
    }

    unsafe fn take_wide_string(ptr: *mut u16) -> String {
        if ptr.is_null() {
            return String::new();
        }
        let value = from_wide_ptr(ptr);
        CoTaskMemFree(ptr as *mut c_void);
        value
    }

    fn host_class_name() -> Vec<u16> {
        to_wide("MiniDeXWebView2Host")
    }

    unsafe extern "system" fn host_wnd_proc(
        hwnd: Hwnd,
        msg: u32,
        wparam: usize,
        lparam: isize,
    ) -> isize {
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    fn ensure_host_class(hinstance: Hinstance) -> Result<(), WebView2Error> {
        static REGISTERED: OnceLock<bool> = OnceLock::new();
        let registered = *REGISTERED.get_or_init(|| unsafe {
            let class_name = host_class_name();
            let wc = WndClassExW {
                cb_size: std::mem::size_of::<WndClassExW>() as u32,
                style: 0,
                lpfn_wnd_proc: Some(host_wnd_proc),
                cb_cls_extra: 0,
                cb_wnd_extra: 0,
                h_instance: hinstance,
                h_icon: std::ptr::null_mut(),
                h_cursor: std::ptr::null_mut(),
                hbr_background: std::ptr::null_mut(),
                lpsz_menu_name: std::ptr::null(),
                lpsz_class_name: class_name.as_ptr(),
                h_icon_sm: std::ptr::null_mut(),
            };
            RegisterClassExW(&wc) != 0
        });
        if registered {
            Ok(())
        } else {
            Err(WebView2Error::Native(
                "RegisterClassExW failed for MiniDeXWebView2Host".to_string(),
            ))
        }
    }

    fn create_host_window(
        title: &str,
        width: u32,
        height: u32,
        visible: bool,
    ) -> Result<Hwnd, WebView2Error> {
        unsafe {
            let hinstance = GetModuleHandleW(std::ptr::null());
            ensure_host_class(hinstance)?;
            let class_name = host_class_name();
            let title_wide = to_wide(title);
            let mut style = WS_OVERLAPPEDWINDOW;
            if visible {
                style |= WS_VISIBLE;
            }
            let hwnd = CreateWindowExW(
                0,
                class_name.as_ptr(),
                title_wide.as_ptr(),
                style,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                width as i32,
                height as i32,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinstance,
                std::ptr::null_mut(),
            );
            if hwnd.is_null() {
                return Err(WebView2Error::Native("CreateWindowExW failed".to_string()));
            }
            if visible {
                ShowWindow(hwnd, SW_SHOW);
                UpdateWindow(hwnd);
            }
            Ok(hwnd)
        }
    }

    unsafe fn pump_messages() {
        let mut msg: Msg = std::mem::zeroed();
        while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    fn wait_mpsc<T>(rx: &mpsc::Receiver<T>, timeout: Duration) -> Option<T> {
        let deadline = Instant::now() + timeout;
        loop {
            match rx.try_recv() {
                Ok(value) => return Some(value),
                Err(mpsc::TryRecvError::Disconnected) => return None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
            unsafe { pump_messages() };
            if Instant::now() >= deadline {
                return None;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn default_user_data_folder() -> PathBuf {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            return PathBuf::from(local).join("MiniDeX").join("M8WebView2");
        }
        std::env::temp_dir().join("minidex-m8-webview2")
    }

    // -- COM callback scaffolding -----------------------------------------

    #[repr(C)]
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    type CompletionFn = Box<dyn FnMut(i32, *mut c_void) + Send + 'static>;
    type EventFn = Box<dyn FnMut(*mut c_void, *mut c_void) + Send + 'static>;

    #[repr(C)]
    struct CompletionCallback {
        vtbl: *const CompletionVtbl,
        refs: AtomicU32,
        iid: Guid,
        func: Mutex<Option<CompletionFn>>,
    }

    #[repr(C)]
    struct CompletionVtbl {
        query_interface:
            unsafe extern "system" fn(*mut CompletionCallback, *const Guid, *mut *mut c_void) -> i32,
        add_ref: unsafe extern "system" fn(*mut CompletionCallback) -> u32,
        release: unsafe extern "system" fn(*mut CompletionCallback) -> u32,
        invoke: unsafe extern "system" fn(*mut CompletionCallback, i32, *mut c_void) -> i32,
    }

    #[repr(C)]
    struct EventCallback {
        vtbl: *const EventVtbl,
        refs: AtomicU32,
        iid: Guid,
        func: Mutex<Option<EventFn>>,
    }

    #[repr(C)]
    struct EventVtbl {
        query_interface:
            unsafe extern "system" fn(*mut EventCallback, *const Guid, *mut *mut c_void) -> i32,
        add_ref: unsafe extern "system" fn(*mut EventCallback) -> u32,
        release: unsafe extern "system" fn(*mut EventCallback) -> u32,
        invoke: unsafe extern "system" fn(*mut EventCallback, *mut c_void, *mut c_void) -> i32,
    }

    unsafe extern "system" fn completion_query_interface(
        this: *mut CompletionCallback,
        iid: *const Guid,
        out: *mut *mut c_void,
    ) -> i32 {
        if out.is_null() {
            return E_POINTER;
        }
        if iid.is_null() {
            *out = std::ptr::null_mut();
            return E_NOINTERFACE;
        }
        let requested = &*iid;
        let this_ref = &*this;
        if this_ref.iid == *requested || IID_IUNKNOWN == *requested {
            this_ref.refs.fetch_add(1, Ordering::AcqRel);
            *out = this as *mut c_void;
            S_OK
        } else {
            *out = std::ptr::null_mut();
            E_NOINTERFACE
        }
    }

    unsafe extern "system" fn completion_add_ref(this: *mut CompletionCallback) -> u32 {
        (*this).refs.fetch_add(1, Ordering::AcqRel) + 1
    }

    unsafe extern "system" fn completion_release(this: *mut CompletionCallback) -> u32 {
        let prev = (*this).refs.fetch_sub(1, Ordering::AcqRel);
        if prev == 1 {
            drop(Box::from_raw(this));
            0
        } else {
            prev - 1
        }
    }

    unsafe extern "system" fn completion_invoke(
        this: *mut CompletionCallback,
        hr: i32,
        ptr: *mut c_void,
    ) -> i32 {
        let func = match (*this).func.lock() {
            Ok(mut guard) => guard.take(),
            Err(poisoned) => poisoned.into_inner().take(),
        };
        if let Some(mut f) = func {
            f(hr, ptr);
        }
        S_OK
    }

    static COMPLETION_VTBL: CompletionVtbl = CompletionVtbl {
        query_interface: completion_query_interface,
        add_ref: completion_add_ref,
        release: completion_release,
        invoke: completion_invoke,
    };

    unsafe extern "system" fn event_query_interface(
        this: *mut EventCallback,
        iid: *const Guid,
        out: *mut *mut c_void,
    ) -> i32 {
        if out.is_null() {
            return E_POINTER;
        }
        if iid.is_null() {
            *out = std::ptr::null_mut();
            return E_NOINTERFACE;
        }
        let requested = &*iid;
        let this_ref = &*this;
        if this_ref.iid == *requested || IID_IUNKNOWN == *requested {
            this_ref.refs.fetch_add(1, Ordering::AcqRel);
            *out = this as *mut c_void;
            S_OK
        } else {
            *out = std::ptr::null_mut();
            E_NOINTERFACE
        }
    }

    unsafe extern "system" fn event_add_ref(this: *mut EventCallback) -> u32 {
        (*this).refs.fetch_add(1, Ordering::AcqRel) + 1
    }

    unsafe extern "system" fn event_release(this: *mut EventCallback) -> u32 {
        let prev = (*this).refs.fetch_sub(1, Ordering::AcqRel);
        if prev == 1 {
            drop(Box::from_raw(this));
            0
        } else {
            prev - 1
        }
    }

    unsafe extern "system" fn event_invoke(
        this: *mut EventCallback,
        sender: *mut c_void,
        args: *mut c_void,
    ) -> i32 {
        let mut guard = match (*this).func.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        if let Some(f) = guard.as_mut() {
            f(sender, args);
        }
        S_OK
    }

    static EVENT_VTBL: EventVtbl = EventVtbl {
        query_interface: event_query_interface,
        add_ref: event_add_ref,
        release: event_release,
        invoke: event_invoke,
    };

    fn make_completion(
        iid: Guid,
        func: impl FnMut(i32, *mut c_void) + Send + 'static,
    ) -> *mut CompletionCallback {
        Box::into_raw(Box::new(CompletionCallback {
            vtbl: &COMPLETION_VTBL,
            refs: AtomicU32::new(1),
            iid,
            func: Mutex::new(Some(Box::new(func))),
        }))
    }

    fn make_event(
        iid: Guid,
        func: impl FnMut(*mut c_void, *mut c_void) + Send + 'static,
    ) -> *mut EventCallback {
        Box::into_raw(Box::new(EventCallback {
            vtbl: &EVENT_VTBL,
            refs: AtomicU32::new(1),
            iid,
            func: Mutex::new(Some(Box::new(func))),
        }))
    }

    unsafe fn release_completion(callback: *mut CompletionCallback) {
        if !callback.is_null() {
            let release = (*(*callback).vtbl).release;
            release(callback);
        }
    }

    unsafe fn release_event(callback: *mut EventCallback) {
        if !callback.is_null() {
            let release = (*(*callback).vtbl).release;
            release(callback);
        }
    }

    // -- COM vtable call helpers ------------------------------------------

    #[inline]
    unsafe fn vtable(obj: *mut c_void) -> *const *const c_void {
        *(obj as *const *const *const c_void)
    }

    unsafe fn release_com(obj: *mut c_void) {
        if obj.is_null() {
            return;
        }
        let f: unsafe extern "system" fn(*mut c_void) -> u32 =
            std::mem::transmute(*vtable(obj).add(2));
        f(obj);
    }

    // ICoreWebView2Environment (vtable index 3: CreateCoreWebView2Controller).
    unsafe fn env_create_controller(
        env: *mut c_void,
        hwnd: Hwnd,
        handler: *mut c_void,
    ) -> i32 {
        let f: unsafe extern "system" fn(*mut c_void, Hwnd, *mut c_void) -> i32 =
            std::mem::transmute(*vtable(env).add(3));
        f(env, hwnd, handler)
    }

    // ICoreWebView2Controller.
    unsafe fn controller_put_visible(controller: *mut c_void, visible: bool) -> i32 {
        let f: unsafe extern "system" fn(*mut c_void, i32) -> i32 =
            std::mem::transmute(*vtable(controller).add(4));
        f(controller, visible as i32)
    }

    unsafe fn controller_put_bounds(controller: *mut c_void, bounds: Rect) -> i32 {
        let f: unsafe extern "system" fn(*mut c_void, Rect) -> i32 =
            std::mem::transmute(*vtable(controller).add(6));
        f(controller, bounds)
    }

    unsafe fn controller_close(controller: *mut c_void) -> i32 {
        let f: unsafe extern "system" fn(*mut c_void) -> i32 =
            std::mem::transmute(*vtable(controller).add(24));
        f(controller)
    }

    unsafe fn controller_core_webview(controller: *mut c_void) -> *mut c_void {
        let mut webview: *mut c_void = std::ptr::null_mut();
        let f: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32 =
            std::mem::transmute(*vtable(controller).add(25));
        if f(controller, &mut webview) < 0 {
            return std::ptr::null_mut();
        }
        webview
    }

    // ICoreWebView2.
    unsafe fn webview_get_source(webview: *mut c_void) -> String {
        let mut ptr: *mut u16 = std::ptr::null_mut();
        let f: unsafe extern "system" fn(*mut c_void, *mut *mut u16) -> i32 =
            std::mem::transmute(*vtable(webview).add(4));
        if f(webview, &mut ptr) >= 0 {
            take_wide_string(ptr)
        } else {
            String::new()
        }
    }

    unsafe fn webview_navigate(webview: *mut c_void, url: *const u16) -> i32 {
        let f: unsafe extern "system" fn(*mut c_void, *const u16) -> i32 =
            std::mem::transmute(*vtable(webview).add(5));
        f(webview, url)
    }

    unsafe fn webview_navigate_to_string(webview: *mut c_void, html: *const u16) -> i32 {
        let f: unsafe extern "system" fn(*mut c_void, *const u16) -> i32 =
            std::mem::transmute(*vtable(webview).add(6));
        f(webview, html)
    }

    unsafe fn webview_add_navigation_starting(
        webview: *mut c_void,
        handler: *mut c_void,
        token: *mut i64,
    ) -> i32 {
        let f: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut i64) -> i32 =
            std::mem::transmute(*vtable(webview).add(7));
        f(webview, handler, token)
    }

    unsafe fn webview_add_navigation_completed(
        webview: *mut c_void,
        handler: *mut c_void,
        token: *mut i64,
    ) -> i32 {
        let f: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut i64) -> i32 =
            std::mem::transmute(*vtable(webview).add(15));
        f(webview, handler, token)
    }

    unsafe fn webview_add_script(
        webview: *mut c_void,
        script: *const u16,
        handler: *mut c_void,
    ) -> i32 {
        let f: unsafe extern "system" fn(*mut c_void, *const u16, *mut c_void) -> i32 =
            std::mem::transmute(*vtable(webview).add(27));
        f(webview, script, handler)
    }

    unsafe fn webview_execute_script(
        webview: *mut c_void,
        script: *const u16,
        handler: *mut c_void,
    ) -> i32 {
        let f: unsafe extern "system" fn(*mut c_void, *const u16, *mut c_void) -> i32 =
            std::mem::transmute(*vtable(webview).add(29));
        f(webview, script, handler)
    }

    unsafe fn webview_reload(webview: *mut c_void) -> i32 {
        let f: unsafe extern "system" fn(*mut c_void) -> i32 =
            std::mem::transmute(*vtable(webview).add(31));
        f(webview)
    }

    unsafe fn webview_post_web_message(
        webview: *mut c_void,
        message: *const u16,
        as_json: bool,
    ) -> i32 {
        let index = if as_json { 32 } else { 33 };
        let f: unsafe extern "system" fn(*mut c_void, *const u16) -> i32 =
            std::mem::transmute(*vtable(webview).add(index));
        f(webview, message)
    }

    unsafe fn webview_add_web_message_received(
        webview: *mut c_void,
        handler: *mut c_void,
        token: *mut i64,
    ) -> i32 {
        let f: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut i64) -> i32 =
            std::mem::transmute(*vtable(webview).add(34));
        f(webview, handler, token)
    }

    unsafe fn webview_can_go_back(webview: *mut c_void) -> bool {
        let mut can = 0i32;
        let f: unsafe extern "system" fn(*mut c_void, *mut i32) -> i32 =
            std::mem::transmute(*vtable(webview).add(38));
        f(webview, &mut can) >= 0 && can != 0
    }

    unsafe fn webview_can_go_forward(webview: *mut c_void) -> bool {
        let mut can = 0i32;
        let f: unsafe extern "system" fn(*mut c_void, *mut i32) -> i32 =
            std::mem::transmute(*vtable(webview).add(39));
        f(webview, &mut can) >= 0 && can != 0
    }

    unsafe fn webview_go_back(webview: *mut c_void) -> i32 {
        let f: unsafe extern "system" fn(*mut c_void) -> i32 =
            std::mem::transmute(*vtable(webview).add(40));
        f(webview)
    }

    unsafe fn webview_go_forward(webview: *mut c_void) -> i32 {
        let f: unsafe extern "system" fn(*mut c_void) -> i32 =
            std::mem::transmute(*vtable(webview).add(41));
        f(webview)
    }

    // Event args getters.
    unsafe fn nav_starting_uri(args: *mut c_void) -> String {
        let mut ptr: *mut u16 = std::ptr::null_mut();
        let f: unsafe extern "system" fn(*mut c_void, *mut *mut u16) -> i32 =
            std::mem::transmute(*vtable(args).add(3));
        if f(args, &mut ptr) >= 0 {
            take_wide_string(ptr)
        } else {
            String::new()
        }
    }

    unsafe fn nav_completed_is_success(args: *mut c_void) -> bool {
        let mut ok = 0i32;
        let f: unsafe extern "system" fn(*mut c_void, *mut i32) -> i32 =
            std::mem::transmute(*vtable(args).add(3));
        f(args, &mut ok) >= 0 && ok != 0
    }

    unsafe fn web_message_as_json(args: *mut c_void) -> String {
        let mut ptr: *mut u16 = std::ptr::null_mut();
        let f: unsafe extern "system" fn(*mut c_void, *mut *mut u16) -> i32 =
            std::mem::transmute(*vtable(args).add(4));
        if f(args, &mut ptr) >= 0 {
            take_wide_string(ptr)
        } else {
            String::new()
        }
    }

    // -- WebView2Loader ----------------------------------------------------

    type CreateEnvironmentFn =
        unsafe extern "system" fn(*const u16, *const u16, *mut c_void, *mut c_void) -> i32;
    type GetVersionFn = unsafe extern "system" fn(*const u16, *mut *mut u16) -> i32;

    /// Dynamically loaded `WebView2Loader.dll` and its exported entry points.
    pub struct WebView2Loader {
        _lib: libloading::Library,
        create_environment: CreateEnvironmentFn,
        get_version: Option<GetVersionFn>,
    }

    impl WebView2Loader {
        /// Load `WebView2Loader.dll` from an explicit path and resolve
        /// `CreateCoreWebView2EnvironmentWithOptions`.
        pub fn load(path: &Path) -> Result<Self, WebView2Error> {
            let lib = unsafe { libloading::Library::new(path) }.map_err(|err| {
                WebView2Error::BackendUnavailable(format!(
                    "failed to load {}: {err}",
                    path.display()
                ))
            })?;
            let create_environment: CreateEnvironmentFn = unsafe {
                let symbol = lib
                    .get::<CreateEnvironmentFn>(b"CreateCoreWebView2EnvironmentWithOptions\0")
                    .map_err(|err| {
                        WebView2Error::BackendUnavailable(format!(
                            "{} is missing CreateCoreWebView2EnvironmentWithOptions: {err}",
                            path.display()
                        ))
                    })?;
                *symbol
            };
            let get_version = unsafe {
                lib.get::<GetVersionFn>(b"GetAvailableCoreWebView2BrowserVersionString\0")
                    .ok()
                    .map(|symbol| *symbol)
            };
            Ok(Self {
                _lib: lib,
                create_environment,
                get_version,
            })
        }

        /// Load the loader from `config.loader_path`, or locate it via
        /// [`locate_webview2_loader`].
        pub fn from_config(config: &WebView2Config) -> Result<Self, WebView2Error> {
            let path = match &config.loader_path {
                Some(explicit) => {
                    if !explicit.is_file() {
                        return Err(WebView2Error::BackendUnavailable(format!(
                            "WebView2Loader.dll not found at {}",
                            explicit.display()
                        )));
                    }
                    explicit.clone()
                }
                None => locate_webview2_loader().ok_or_else(|| {
                    WebView2Error::BackendUnavailable(
                        "WebView2Loader.dll not found (set M8_WEBVIEW2_LOADER or place it next to the executable)".to_string(),
                    )
                })?,
            };
            Self::load(&path)
        }

        /// Query the installed WebView2 Runtime version, if the export exists.
        pub fn browser_version(&self) -> Option<String> {
            let get_version = self.get_version?;
            let mut ptr: *mut u16 = std::ptr::null_mut();
            let hr = unsafe { get_version(std::ptr::null(), &mut ptr) };
            if hr < 0 || ptr.is_null() {
                return None;
            }
            Some(unsafe { take_wide_string(ptr) })
        }
    }

    // -- NativeWebView2 backend -------------------------------------------

    /// Native Windows WebView2 backend: owns a host `HWND`, an
    /// `ICoreWebView2Environment`, an `ICoreWebView2Controller` and the
    /// `ICoreWebView2` itself.
    pub struct NativeWebView2 {
        _loader: WebView2Loader,
        hwnd: Hwnd,
        env: *mut c_void,
        controller: *mut c_void,
        webview: *mut c_void,
        visible: bool,
        closed: bool,
        com_owned: bool,
        events: Arc<Mutex<VecDeque<WebView2Event>>>,
        pending_url: Arc<Mutex<Option<String>>>,
        next_script_id: u64,
        timeout: Duration,
    }

    unsafe fn init_com() -> bool {
        let hr = CoInitializeEx(
            std::ptr::null_mut(),
            COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE,
        );
        hr == S_OK || hr == 1
    }

    fn create_environment(
        loader: &WebView2Loader,
        config: &WebView2Config,
        timeout: Duration,
    ) -> Result<*mut c_void, WebView2Error> {
        let (tx, rx) = mpsc::channel::<(i32, usize)>();
        let handler = make_completion(IID_ENV_COMPLETED, move |hr, ptr| {
            let _ = tx.send((hr, ptr as usize));
        });
        let browser_folder = config
            .browser_executable_folder
            .as_ref()
            .map(|path| to_wide(&path.to_string_lossy()));
        let user_data = config
            .user_data_folder
            .clone()
            .unwrap_or_else(default_user_data_folder);
        let user_data_wide = to_wide(&user_data.to_string_lossy());
        let browser_ptr = browser_folder
            .as_ref()
            .map_or(std::ptr::null(), |wide| wide.as_ptr());
        let hr = unsafe {
            (loader.create_environment)(
                browser_ptr,
                user_data_wide.as_ptr(),
                std::ptr::null_mut(),
                handler as *mut c_void,
            )
        };
        unsafe { release_completion(handler) };
        if hr < 0 {
            return Err(WebView2Error::Native(format!(
                "CreateCoreWebView2EnvironmentWithOptions failed: 0x{:08X}",
                hr as u32
            )));
        }
        let (callback_hr, env_ptr) = wait_mpsc(&rx, timeout).ok_or_else(|| {
            WebView2Error::Timeout("WebView2 environment creation timed out".to_string())
        })?;
        if callback_hr < 0 || env_ptr == 0 {
            return Err(WebView2Error::Native(format!(
                "WebView2 environment creation failed: 0x{:08X}",
                callback_hr as u32
            )));
        }
        Ok(env_ptr as *mut c_void)
    }

    fn create_controller(
        env: *mut c_void,
        hwnd: Hwnd,
        timeout: Duration,
    ) -> Result<*mut c_void, WebView2Error> {
        let (tx, rx) = mpsc::channel::<(i32, usize)>();
        let handler = make_completion(IID_CONTROLLER_COMPLETED, move |hr, ptr| {
            let _ = tx.send((hr, ptr as usize));
        });
        let hr = unsafe { env_create_controller(env, hwnd, handler as *mut c_void) };
        unsafe { release_completion(handler) };
        if hr < 0 {
            return Err(WebView2Error::Native(format!(
                "CreateCoreWebView2Controller failed: 0x{:08X}",
                hr as u32
            )));
        }
        let (callback_hr, controller_ptr) = wait_mpsc(&rx, timeout).ok_or_else(|| {
            WebView2Error::Timeout("WebView2 controller creation timed out".to_string())
        })?;
        if callback_hr < 0 || controller_ptr == 0 {
            return Err(WebView2Error::Native(format!(
                "WebView2 controller creation failed: 0x{:08X}",
                callback_hr as u32
            )));
        }
        Ok(controller_ptr as *mut c_void)
    }

    impl NativeWebView2 {
        /// Create the host window, initialize WebView2 and attach event
        /// handlers. Fails when the loader, runtime or COM initialization is
        /// unavailable; the wrapper then falls back to the mock backend.
        pub fn new(config: &WebView2Config) -> Result<Self, WebView2Error> {
            if config.width == 0 || config.height == 0 {
                return Err(WebView2Error::InvalidArgument(
                    "width and height must be non-zero".to_string(),
                ));
            }
            let loader = WebView2Loader::from_config(config)?;
            let com_owned = unsafe { init_com() };
            match Self::init(config, loader, com_owned) {
                Ok(view) => Ok(view),
                Err(err) => {
                    if com_owned {
                        unsafe { CoUninitialize() };
                    }
                    Err(err)
                }
            }
        }

        fn init(
            config: &WebView2Config,
            loader: WebView2Loader,
            com_owned: bool,
        ) -> Result<Self, WebView2Error> {
            let hwnd =
                create_host_window(&config.title, config.width, config.height, config.visible)?;
            let timeout = Duration::from_millis(config.init_timeout_ms.max(100));

            let env = match create_environment(&loader, config, timeout) {
                Ok(env) => env,
                Err(err) => {
                    unsafe { DestroyWindow(hwnd) };
                    return Err(err);
                }
            };
            let controller = match create_controller(env, hwnd, timeout) {
                Ok(controller) => controller,
                Err(err) => {
                    unsafe {
                        release_com(env);
                        DestroyWindow(hwnd);
                    }
                    return Err(err);
                }
            };
            let webview = unsafe { controller_core_webview(controller) };
            if webview.is_null() {
                unsafe {
                    controller_close(controller);
                    release_com(controller);
                    release_com(env);
                    DestroyWindow(hwnd);
                }
                return Err(WebView2Error::Native(
                    "ICoreWebView2Controller::get_CoreWebView2 returned null".to_string(),
                ));
            }

            let events: Arc<Mutex<VecDeque<WebView2Event>>> = Arc::new(Mutex::new(VecDeque::new()));
            let pending_url: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));

            let attach_result = Self::attach_handlers(webview, &events, &pending_url);
            if let Err(err) = attach_result {
                unsafe {
                    controller_close(controller);
                    release_com(controller);
                    release_com(webview);
                    release_com(env);
                    DestroyWindow(hwnd);
                }
                return Err(err);
            }

            let visible = config.visible;
            let mut view = Self {
                _loader: loader,
                hwnd,
                env,
                controller,
                webview,
                visible,
                closed: false,
                com_owned,
                events,
                pending_url,
                next_script_id: 0,
                timeout,
            };
            view.apply_bounds();
            if !visible {
                let _ = view.set_visible(false);
            }

            let initial = if let Some(url) = &config.url {
                view.navigate(url)
            } else if let Some(html) = &config.html {
                view.navigate_to_string(html)
            } else {
                Ok(())
            };
            if let Err(err) = initial {
                let _ = view.close();
                return Err(err);
            }
            Ok(view)
        }

        fn attach_handlers(
            webview: *mut c_void,
            events: &Arc<Mutex<VecDeque<WebView2Event>>>,
            pending_url: &Arc<Mutex<Option<String>>>,
        ) -> Result<(), WebView2Error> {
            let mut token: i64 = 0;

            let starting_events = events.clone();
            let starting_pending = pending_url.clone();
            let starting = make_event(IID_NAVIGATION_STARTING, move |_sender, args| {
                let mut uri = unsafe { nav_starting_uri(args) };
                if uri.is_empty() {
                    uri = "about:blank".to_string();
                }
                if let Ok(mut pending) = starting_pending.lock() {
                    *pending = Some(uri.clone());
                }
                if let Ok(mut queue) = starting_events.lock() {
                    queue.push_back(WebView2Event::NavigationStarting(uri));
                }
            });
            let hr = unsafe {
                webview_add_navigation_starting(webview, starting as *mut c_void, &mut token)
            };
            unsafe { release_event(starting) };
            if hr < 0 {
                return Err(WebView2Error::Native(format!(
                    "add_NavigationStarting failed: 0x{:08X}",
                    hr as u32
                )));
            }

            let completed_events = events.clone();
            let completed_pending = pending_url.clone();
            let completed = make_event(IID_NAVIGATION_COMPLETED, move |sender, args| {
                let success = unsafe { nav_completed_is_success(args) };
                let mut url = completed_pending
                    .lock()
                    .ok()
                    .and_then(|pending| pending.clone())
                    .unwrap_or_default();
                if url.is_empty() && !sender.is_null() {
                    url = unsafe { webview_get_source(sender) };
                }
                if let Ok(mut queue) = completed_events.lock() {
                    queue.push_back(WebView2Event::NavigationCompleted { url, success });
                }
            });
            let hr = unsafe {
                webview_add_navigation_completed(webview, completed as *mut c_void, &mut token)
            };
            unsafe { release_event(completed) };
            if hr < 0 {
                return Err(WebView2Error::Native(format!(
                    "add_NavigationCompleted failed: 0x{:08X}",
                    hr as u32
                )));
            }

            let message_events = events.clone();
            let message = make_event(IID_WEB_MESSAGE_RECEIVED, move |_sender, args| {
                let json = unsafe { web_message_as_json(args) };
                if let Ok(mut queue) = message_events.lock() {
                    queue.push_back(WebView2Event::WebMessageReceived(json));
                }
            });
            let hr = unsafe {
                webview_add_web_message_received(webview, message as *mut c_void, &mut token)
            };
            unsafe { release_event(message) };
            if hr < 0 {
                return Err(WebView2Error::Native(format!(
                    "add_WebMessageReceived failed: 0x{:08X}",
                    hr as u32
                )));
            }
            Ok(())
        }

        fn check(&self, hr: i32, what: &str) -> Result<(), WebView2Error> {
            if hr >= 0 {
                Ok(())
            } else {
                Err(WebView2Error::Native(format!(
                    "{what} failed: 0x{:08X}",
                    hr as u32
                )))
            }
        }

        fn ensure_open(&self) -> Result<(), WebView2Error> {
            if self.closed {
                Err(WebView2Error::Closed)
            } else {
                Ok(())
            }
        }

        fn apply_bounds(&self) {
            unsafe {
                let mut rect = Rect::default();
                if GetClientRect(self.hwnd, &mut rect) != 0 {
                    let _ = controller_put_bounds(self.controller, rect);
                }
            }
        }

        pub fn navigate(&mut self, url: &str) -> Result<(), WebView2Error> {
            self.ensure_open()?;
            let wide = to_wide(url);
            let hr = unsafe { webview_navigate(self.webview, wide.as_ptr()) };
            self.check(hr, "Navigate")?;
            if let Ok(mut pending) = self.pending_url.lock() {
                *pending = Some(url.to_string());
            }
            let _ = self.pump();
            Ok(())
        }

        pub fn navigate_to_string(&mut self, html: &str) -> Result<(), WebView2Error> {
            self.ensure_open()?;
            let wide = to_wide(html);
            let hr = unsafe { webview_navigate_to_string(self.webview, wide.as_ptr()) };
            self.check(hr, "NavigateToString")?;
            if let Ok(mut pending) = self.pending_url.lock() {
                *pending = Some("about:blank".to_string());
            }
            let _ = self.pump();
            Ok(())
        }

        pub fn post_web_message(
            &mut self,
            message: &str,
            as_json: bool,
        ) -> Result<(), WebView2Error> {
            self.ensure_open()?;
            let wide = to_wide(message);
            let hr = unsafe { webview_post_web_message(self.webview, wide.as_ptr(), as_json) };
            let what = if as_json {
                "PostWebMessageAsJson"
            } else {
                "PostWebMessageAsString"
            };
            self.check(hr, what)
        }

        pub fn add_init_script(&mut self, script: &str) -> Result<String, WebView2Error> {
            self.ensure_open()?;
            let (tx, rx) = mpsc::channel::<(i32, String)>();
            let handler = make_completion(IID_ADD_SCRIPT_COMPLETED, move |hr, ptr| {
                let id = if hr >= 0 {
                    unsafe { take_wide_string(ptr as *mut u16) }
                } else {
                    String::new()
                };
                let _ = tx.send((hr, id));
            });
            let wide = to_wide(script);
            let hr = unsafe { webview_add_script(self.webview, wide.as_ptr(), handler as *mut c_void) };
            unsafe { release_completion(handler) };
            self.check(hr, "AddScriptToExecuteOnDocumentCreated")?;
            let (callback_hr, id) = wait_mpsc(&rx, self.timeout).ok_or_else(|| {
                WebView2Error::Timeout(
                    "AddScriptToExecuteOnDocumentCreated timed out".to_string(),
                )
            })?;
            if callback_hr < 0 {
                return Err(WebView2Error::Native(format!(
                    "AddScriptToExecuteOnDocumentCreated failed: 0x{:08X}",
                    callback_hr as u32
                )));
            }
            Ok(id)
        }

        pub fn execute_script(&mut self, script: &str) -> Result<u64, WebView2Error> {
            self.ensure_open()?;
            let id = self.next_script_id;
            self.next_script_id += 1;
            let (tx, rx) = mpsc::channel::<(i32, String)>();
            let handler = make_completion(IID_EXECUTE_SCRIPT_COMPLETED, move |hr, ptr| {
                let result = if hr >= 0 {
                    unsafe { take_wide_string(ptr as *mut u16) }
                } else {
                    String::new()
                };
                let _ = tx.send((hr, result));
            });
            let wide = to_wide(script);
            let hr =
                unsafe { webview_execute_script(self.webview, wide.as_ptr(), handler as *mut c_void) };
            unsafe { release_completion(handler) };
            if let Err(err) = self.check(hr, "ExecuteScript") {
                self.push_event(WebView2Event::ScriptError {
                    id,
                    message: err.to_string(),
                });
                return Err(err);
            }
            match wait_mpsc(&rx, self.timeout) {
                Some((callback_hr, result)) if callback_hr >= 0 => {
                    self.push_event(WebView2Event::ScriptResult {
                        id,
                        result_json: result,
                    });
                    Ok(id)
                }
                Some((callback_hr, _)) => {
                    let message = format!("ExecuteScript failed: 0x{:08X}", callback_hr as u32);
                    self.push_event(WebView2Event::ScriptError {
                        id,
                        message: message.clone(),
                    });
                    Err(WebView2Error::Native(message))
                }
                None => {
                    let message = "ExecuteScript timed out".to_string();
                    self.push_event(WebView2Event::ScriptError {
                        id,
                        message: message.clone(),
                    });
                    Err(WebView2Error::Timeout(message))
                }
            }
        }

        pub fn go_back(&mut self) -> Result<bool, WebView2Error> {
            self.ensure_open()?;
            if !unsafe { webview_can_go_back(self.webview) } {
                return Ok(false);
            }
            let hr = unsafe { webview_go_back(self.webview) };
            self.check(hr, "GoBack")?;
            let _ = self.pump();
            Ok(true)
        }

        pub fn go_forward(&mut self) -> Result<bool, WebView2Error> {
            self.ensure_open()?;
            if !unsafe { webview_can_go_forward(self.webview) } {
                return Ok(false);
            }
            let hr = unsafe { webview_go_forward(self.webview) };
            self.check(hr, "GoForward")?;
            let _ = self.pump();
            Ok(true)
        }

        pub fn reload(&mut self) -> Result<(), WebView2Error> {
            self.ensure_open()?;
            let hr = unsafe { webview_reload(self.webview) };
            self.check(hr, "Reload")?;
            let _ = self.pump();
            Ok(())
        }

        pub fn can_go_back(&self) -> bool {
            !self.closed && !self.webview.is_null() && unsafe { webview_can_go_back(self.webview) }
        }

        pub fn can_go_forward(&self) -> bool {
            !self.closed
                && !self.webview.is_null()
                && unsafe { webview_can_go_forward(self.webview) }
        }

        pub fn set_visible(&mut self, visible: bool) -> Result<(), WebView2Error> {
            self.ensure_open()?;
            let hr = unsafe { controller_put_visible(self.controller, visible) };
            self.check(hr, "put_IsVisible")?;
            unsafe { ShowWindow(self.hwnd, if visible { SW_SHOW } else { SW_HIDE }) };
            self.visible = visible;
            let _ = self.pump();
            Ok(())
        }

        pub fn is_visible(&self) -> bool {
            self.visible
        }

        pub fn close(&mut self) -> Result<(), WebView2Error> {
            if self.closed {
                return Ok(());
            }
            self.closed = true;
            unsafe {
                if !self.controller.is_null() {
                    controller_close(self.controller);
                    release_com(self.controller);
                    self.controller = std::ptr::null_mut();
                }
                self.webview = std::ptr::null_mut();
                if !self.env.is_null() {
                    release_com(self.env);
                    self.env = std::ptr::null_mut();
                }
                if !self.hwnd.is_null() {
                    DestroyWindow(self.hwnd);
                    self.hwnd = std::ptr::null_mut();
                }
                if self.com_owned {
                    CoUninitialize();
                    self.com_owned = false;
                }
            }
            self.push_event(WebView2Event::Closed);
            Ok(())
        }

        pub fn is_closed(&self) -> bool {
            self.closed
        }

        pub fn pump(&mut self) -> Result<(), WebView2Error> {
            unsafe { pump_messages() };
            Ok(())
        }

        pub fn drain_events(&mut self) -> Vec<WebView2Event> {
            match self.events.lock() {
                Ok(mut queue) => queue.drain(..).collect(),
                Err(poisoned) => poisoned.into_inner().drain(..).collect(),
            }
        }

        fn push_event(&mut self, event: WebView2Event) {
            if let Ok(mut queue) = self.events.lock() {
                queue.push_back(event);
            }
        }
    }

    impl Drop for NativeWebView2 {
        fn drop(&mut self) {
            let _ = self.close();
        }
    }

    impl WebView2Backend for NativeWebView2 {
        fn kind(&self) -> WebView2BackendKind {
            WebView2BackendKind::Native
        }

        fn navigate(&mut self, url: &str) -> Result<(), WebView2Error> {
            NativeWebView2::navigate(self, url)
        }

        fn navigate_to_string(&mut self, html: &str) -> Result<(), WebView2Error> {
            NativeWebView2::navigate_to_string(self, html)
        }

        fn post_web_message(&mut self, message: &str, as_json: bool) -> Result<(), WebView2Error> {
            NativeWebView2::post_web_message(self, message, as_json)
        }

        fn add_init_script(&mut self, script: &str) -> Result<String, WebView2Error> {
            NativeWebView2::add_init_script(self, script)
        }

        fn execute_script(&mut self, script: &str) -> Result<u64, WebView2Error> {
            NativeWebView2::execute_script(self, script)
        }

        fn go_back(&mut self) -> Result<bool, WebView2Error> {
            NativeWebView2::go_back(self)
        }

        fn go_forward(&mut self) -> Result<bool, WebView2Error> {
            NativeWebView2::go_forward(self)
        }

        fn reload(&mut self) -> Result<(), WebView2Error> {
            NativeWebView2::reload(self)
        }

        fn can_go_back(&self) -> bool {
            NativeWebView2::can_go_back(self)
        }

        fn can_go_forward(&self) -> bool {
            NativeWebView2::can_go_forward(self)
        }

        fn set_visible(&mut self, visible: bool) -> Result<(), WebView2Error> {
            NativeWebView2::set_visible(self, visible)
        }

        fn is_visible(&self) -> bool {
            NativeWebView2::is_visible(self)
        }

        fn close(&mut self) -> Result<(), WebView2Error> {
            NativeWebView2::close(self)
        }

        fn is_closed(&self) -> bool {
            NativeWebView2::is_closed(self)
        }

        fn pump(&mut self) -> Result<(), WebView2Error> {
            NativeWebView2::pump(self)
        }

        fn drain_events(&mut self) -> Vec<WebView2Event> {
            NativeWebView2::drain_events(self)
        }
    }
}

#[cfg(windows)]
pub use native::{NativeWebView2, WebView2Loader};

// Non-Windows stubs: same API surface, no native WebView2.
#[cfg(not(windows))]
mod native_stub {
    use super::*;

    /// Placeholder loader on non-Windows hosts; every load attempt fails with
    /// [`WebView2Error::BackendUnavailable`].
    pub struct WebView2Loader {
        _private: (),
    }

    impl WebView2Loader {
        pub fn load(path: &Path) -> Result<Self, WebView2Error> {
            Err(WebView2Error::BackendUnavailable(format!(
                "native WebView2 backend is only available on Windows (requested {})",
                path.display()
            )))
        }

        pub fn from_config(_config: &WebView2Config) -> Result<Self, WebView2Error> {
            Err(WebView2Error::BackendUnavailable(
                "native WebView2 backend is only available on Windows".to_string(),
            ))
        }

        pub fn browser_version(&self) -> Option<String> {
            None
        }
    }
}

#[cfg(not(windows))]
pub use native_stub::WebView2Loader;
