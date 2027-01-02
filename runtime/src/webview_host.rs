// SPDX-License-Identifier: GPL-3.0-or-later
//! Host WebView orchestrator built on top of the M7.3 [`crate::webview`]
//! engine.
//!
//! [`WebViewHost`] wraps [`WebView`] with the pieces an Android `WebView` host
//! (WebViewClient / WebChromeClient / WebSettings / WebViewDatabase /
//! CookieManager) needs: a navigation stack (`load_url`, `load_data`,
//! `load_data_with_base_url`, back/forward/reload), persisted settings, a
//! JavaScript bridge registry, DOM/title tracking, OAuth redirect
//! interception, a cookie jar backed by [`SharedPreferences`] + JSON, and
//! screenshots with a fallback to the engine's built-in renderer.
//!
//! The built-in engine is always present and acts as the state/DOM/screenshot
//! mirror. An optional [`WebViewBackend`] (for a real platform WebView such as
//! WebView2) can be attached; navigations and script evaluation are forwarded
//! to it first and transparently fall back to the engine when the backend
//! reports an error. Nothing here depends on the `m8` crate.

use crate::storage::{JsonValue, SharedPreferences, StorageError};
use crate::webview::{
    base64_decode, parse_bridge_call, resolve_url, url_scheme, JsCall, JsValue, RgbaImage, WebView,
    WebViewError, WebViewErrorKind, WebViewSettings,
};
use std::fmt;
use std::path::PathBuf;

/// SharedPreferences key holding the JSON-encoded [`WebViewSettings`].
pub const SETTINGS_PREF_KEY: &str = "webview.settings";
/// SharedPreferences key holding the JSON-encoded cookie jar.
pub const COOKIES_PREF_KEY: &str = "webview.cookies";
/// SharedPreferences key holding the JSON-encoded visited-page history.
pub const HISTORY_PREF_KEY: &str = "webview.history";
/// Maximum number of entries kept in [`WebViewHost::visited`].
pub const MAX_VISITED_PAGES: usize = 256;
const MAX_EVENTS: usize = 512;

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostErrorKind {
    /// The underlying [`WebView`] engine rejected the operation.
    Engine,
    /// A [`SharedPreferences`] read/write or JSON decode failed.
    Storage,
    /// The URL handed to the host was empty or unsupported.
    InvalidUrl,
    /// A screenshot request had a non-positive width or height.
    InvalidSize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostError {
    pub kind: HostErrorKind,
    pub message: String,
}

impl HostError {
    pub fn new(kind: HostErrorKind, message: impl Into<String>) -> HostError {
        HostError {
            kind,
            message: message.into(),
        }
    }
}

impl fmt::Display for HostError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}: {}", self.kind, self.message)
    }
}

impl std::error::Error for HostError {}

impl From<WebViewError> for HostError {
    fn from(err: WebViewError) -> HostError {
        HostError {
            kind: HostErrorKind::Engine,
            message: err.to_string(),
        }
    }
}

impl From<StorageError> for HostError {
    fn from(err: StorageError) -> HostError {
        HostError {
            kind: HostErrorKind::Storage,
            message: err.to_string(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackendError {
    pub message: String,
}

impl BackendError {
    pub fn new(message: impl Into<String>) -> BackendError {
        BackendError {
            message: message.into(),
        }
    }

    pub fn unsupported(operation: &str) -> BackendError {
        BackendError::new(format!("backend does not support {}", operation))
    }
}

impl fmt::Display for BackendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for BackendError {}

// ---------------------------------------------------------------------------
// URL helpers
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UrlParts {
    pub scheme: String,
    pub host: String,
    pub port: Option<u16>,
    pub path: String,
    pub query: Option<String>,
    pub fragment: Option<String>,
}

/// Split a URL into scheme/host/port/path/query/fragment. Returns `None` for
/// relative references or URLs without a host (e.g. `mailto:`).
pub fn parse_url(url: &str) -> Option<UrlParts> {
    let trimmed = url.trim();
    let idx = trimmed.find("://")?;
    let scheme = trimmed[..idx].to_ascii_lowercase();
    let mut scheme_chars = scheme.chars();
    match scheme_chars.next() {
        Some(c) if c.is_ascii_alphabetic() => {}
        _ => return None,
    }
    if !scheme_chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')) {
        return None;
    }
    let rest = &trimmed[idx + 3..];
    let (rest, fragment) = match rest.find('#') {
        Some(i) => (&rest[..i], Some(rest[i + 1..].to_string())),
        None => (rest, None),
    };
    let (rest, query) = match rest.find('?') {
        Some(i) => (&rest[..i], Some(rest[i + 1..].to_string())),
        None => (rest, None),
    };
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], rest[i..].to_string()),
        None => (rest, String::new()),
    };
    let authority = match authority.rfind('@') {
        Some(i) => &authority[i + 1..],
        None => authority,
    };
    let (host, port) = split_host_port(authority);
    if host.is_empty() {
        return None;
    }
    Some(UrlParts {
        scheme,
        host: host.to_ascii_lowercase(),
        port,
        path,
        query,
        fragment,
    })
}

fn split_host_port(authority: &str) -> (String, Option<u16>) {
    if let Some(rest) = authority.strip_prefix('[') {
        if let Some(end) = rest.find(']') {
            let host = format!("[{}]", &rest[..end]);
            let after = &rest[end + 1..];
            let port = after
                .strip_prefix(':')
                .and_then(|p| p.parse::<u16>().ok());
            return (host, port);
        }
        return (authority.to_string(), None);
    }
    match authority.rsplit_once(':') {
        Some((h, p)) if !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()) => {
            (h.to_string(), p.parse::<u16>().ok())
        }
        _ => (authority.to_string(), None),
    }
}

fn strip_query_fragment(url: &str) -> &str {
    let end = url.find(['?', '#']).unwrap_or(url.len());
    &url[..end]
}

fn url_is_http(url: &str) -> bool {
    matches!(url_scheme(url).as_deref(), Some("http") | Some("https"))
}

fn redirect_key(url: &str) -> Option<String> {
    let parts = parse_url(url)?;
    let path = parts.path.trim_end_matches('/');
    Some(format!("{}://{}{}", parts.scheme, parts.host, path))
}

fn normalize_redirect(uri: &str) -> String {
    redirect_key(uri).unwrap_or_else(|| uri.trim().to_ascii_lowercase())
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Decode `%XX` escapes (`+` becomes a space) as used in URL query strings.
pub fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                match (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                    (Some(hi), Some(lo)) => {
                        out.push(hi * 16 + lo);
                        i += 3;
                    }
                    _ => {
                        out.push(b'%');
                        i += 1;
                    }
                }
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

// ---------------------------------------------------------------------------
// OAuth redirect interception
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OAuthCallback {
    pub url: String,
    pub redirect_uri: String,
    pub code: Option<String>,
    pub state: Option<String>,
    pub error: Option<String>,
    pub error_description: Option<String>,
    /// Every decoded query/fragment parameter, in order.
    pub params: Vec<(String, String)>,
}

impl OAuthCallback {
    pub fn param(&self, name: &str) -> Option<&str> {
        self.params
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    pub fn is_success(&self) -> bool {
        self.error.is_none() && self.code.is_some()
    }
}

/// Parse the OAuth callback parameters out of a redirect URL. Both the query
/// (`?code=...`) and the fragment (`#access_token=...`) are decoded.
pub fn parse_oauth_callback(url: &str, redirect_uri: &str) -> OAuthCallback {
    let mut params: Vec<(String, String)> = Vec::new();
    if let Some(parts) = parse_url(url) {
        for raw in parts.query.iter().chain(parts.fragment.iter()) {
            for pair in raw.split('&') {
                if pair.is_empty() {
                    continue;
                }
                let (k, v) = match pair.split_once('=') {
                    Some((k, v)) => (k, v),
                    None => (pair, ""),
                };
                let name = percent_decode(k);
                if name.is_empty() {
                    continue;
                }
                params.push((name, percent_decode(v)));
            }
        }
    }
    let find = |n: &str| {
        params
            .iter()
            .find(|(k, _)| k == n)
            .map(|(_, v)| v.clone())
    };
    OAuthCallback {
        url: url.to_string(),
        redirect_uri: redirect_uri.to_string(),
        code: find("code"),
        state: find("state"),
        error: find("error"),
        error_description: find("error_description"),
        params,
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OAuthConfig {
    pub redirect_uris: Vec<String>,
    pub redirect_prefixes: Vec<String>,
}

// ---------------------------------------------------------------------------
// Cookie jar
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredCookie {
    pub name: String,
    pub value: String,
    pub domain: String,
    pub path: String,
    /// True when the cookie was set without a `Domain` attribute (host-only).
    pub host_only: bool,
    pub secure: bool,
    pub http_only: bool,
    pub same_site: Option<String>,
    pub max_age: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CookieUpdate {
    Stored(StoredCookie),
    /// The cookie was deleted by `Max-Age <= 0`.
    Removed(String),
    /// The `Set-Cookie` line was ignored (bad syntax, domain mismatch,
    /// `Secure` from an insecure origin, non-http(s) URL).
    Rejected(String),
}

fn cookie_context(url: &str) -> Option<(String, String, bool)> {
    let parts = parse_url(url)?;
    if parts.scheme != "http" && parts.scheme != "https" {
        return None;
    }
    let path = if parts.path.is_empty() {
        "/".to_string()
    } else {
        parts.path.clone()
    };
    Some((parts.host, path, parts.scheme == "https"))
}

fn default_cookie_path(request_path: &str) -> String {
    if !request_path.starts_with('/') {
        return "/".to_string();
    }
    match request_path.rfind('/') {
        Some(0) | None => "/".to_string(),
        Some(idx) => request_path[..idx].to_string(),
    }
}

fn valid_cookie_name(name: &str) -> bool {
    !name.is_empty()
        && !name.chars().any(|c| {
            c.is_control() || matches!(c, ';' | ',' | '=' | ' ' | '\t' | '\r' | '\n')
        })
}

fn valid_cookie_value(value: &str) -> bool {
    !value
        .chars()
        .any(|c| c.is_control() && c != '\t')
}

fn host_matches_domain(host: &str, domain: &str) -> bool {
    host == domain
        || (host.len() > domain.len()
            && host.ends_with(domain)
            && host.as_bytes()[host.len() - domain.len() - 1] == b'.')
}

fn domain_matches(host: &str, cookie: &StoredCookie) -> bool {
    if cookie.host_only {
        host == cookie.domain
    } else {
        host_matches_domain(host, &cookie.domain)
    }
}

fn path_matches(request_path: &str, cookie_path: &str) -> bool {
    if request_path == cookie_path {
        return true;
    }
    if request_path.starts_with(cookie_path) {
        if cookie_path.ends_with('/') {
            return true;
        }
        return request_path.as_bytes().get(cookie_path.len()) == Some(&b'/');
    }
    false
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CookieJar {
    cookies: Vec<StoredCookie>,
}

impl CookieJar {
    pub fn new() -> CookieJar {
        CookieJar::default()
    }

    pub fn len(&self) -> usize {
        self.cookies.len()
    }

    pub fn is_empty(&self) -> bool {
        self.cookies.is_empty()
    }

    pub fn cookies(&self) -> &[StoredCookie] {
        &self.cookies
    }

    pub fn clear(&mut self) {
        self.cookies.clear();
    }

    /// Parse a `Set-Cookie` header for `url` and update the jar.
    pub fn set_cookie(&mut self, url: &str, header: &str) -> CookieUpdate {
        let (host, req_path, is_https) = match cookie_context(url) {
            Some(c) => c,
            None => return CookieUpdate::Rejected("cookie URL must be http or https".to_string()),
        };
        let mut parts = header.split(';');
        let first = parts.next().unwrap_or("").trim();
        let (name, value) = match first.split_once('=') {
            Some((n, v)) => (n.trim(), v.trim()),
            None => return CookieUpdate::Rejected("Set-Cookie is missing '='".to_string()),
        };
        if !valid_cookie_name(name) {
            return CookieUpdate::Rejected(format!("invalid cookie name: {}", name));
        }
        if !valid_cookie_value(value) {
            return CookieUpdate::Rejected(format!("invalid cookie value for {}", name));
        }
        let mut cookie = StoredCookie {
            name: name.to_string(),
            value: value.to_string(),
            domain: host.clone(),
            path: default_cookie_path(&req_path),
            host_only: true,
            secure: false,
            http_only: false,
            same_site: None,
            max_age: None,
        };
        let mut expired = false;
        for attr in parts {
            let attr = attr.trim();
            if attr.is_empty() {
                continue;
            }
            let (key, val) = match attr.split_once('=') {
                Some((k, v)) => (k.trim(), v.trim()),
                None => (attr, ""),
            };
            match key.to_ascii_lowercase().as_str() {
                "domain" => {
                    let domain = val.trim_start_matches('.').to_ascii_lowercase();
                    if domain.is_empty() {
                        continue;
                    }
                    if !host_matches_domain(&host, &domain) {
                        return CookieUpdate::Rejected(format!(
                            "cookie domain {} does not match host {}",
                            domain, host
                        ));
                    }
                    cookie.domain = domain;
                    cookie.host_only = false;
                }
                "path" => {
                    if val.starts_with('/') {
                        cookie.path = val.to_string();
                    }
                }
                "secure" => cookie.secure = true,
                "httponly" => cookie.http_only = true,
                "samesite" => {
                    let s = val.to_ascii_lowercase();
                    if !s.is_empty() {
                        cookie.same_site = Some(s);
                    }
                }
                "max-age" => {
                    if let Ok(secs) = val.trim().parse::<i64>() {
                        if secs <= 0 {
                            expired = true;
                        } else {
                            cookie.max_age = Some(secs);
                        }
                    }
                }
                _ => {}
            }
        }
        if cookie.secure && !is_https {
            return CookieUpdate::Rejected(format!(
                "Secure cookie for {} rejected from an insecure origin",
                name
            ));
        }
        if expired {
            self.remove(&cookie.domain, &cookie.path, &cookie.name);
            return CookieUpdate::Removed(cookie.name);
        }
        match self.cookies.iter().position(|c| {
            c.name == cookie.name && c.domain == cookie.domain && c.path == cookie.path
        }) {
            Some(pos) => self.cookies[pos] = cookie.clone(),
            None => self.cookies.push(cookie.clone()),
        }
        CookieUpdate::Stored(cookie)
    }

    fn matching(&self, url: &str) -> Vec<&StoredCookie> {
        let (host, path, is_https) = match cookie_context(url) {
            Some(c) => c,
            None => return Vec::new(),
        };
        let mut matched: Vec<&StoredCookie> = self
            .cookies
            .iter()
            .filter(|c| {
                domain_matches(&host, c)
                    && path_matches(&path, &c.path)
                    && (!c.secure || is_https)
            })
            .collect();
        matched.sort_by(|a, b| {
            b.path
                .len()
                .cmp(&a.path.len())
                .then_with(|| a.name.cmp(&b.name))
        });
        matched
    }

    /// The `Cookie` header value for a request to `url` (`a=1; b=2`), or an
    /// empty string when nothing matches.
    pub fn cookie_header(&self, url: &str) -> String {
        self.matching(url)
            .iter()
            .map(|c| format!("{}={}", c.name, c.value))
            .collect::<Vec<_>>()
            .join("; ")
    }

    pub fn cookies_for_url(&self, url: &str) -> Vec<&StoredCookie> {
        self.matching(url)
    }

    pub fn get(&self, url: &str, name: &str) -> Option<&StoredCookie> {
        self.matching(url).into_iter().find(|c| c.name == name)
    }

    pub fn remove(&mut self, domain: &str, path: &str, name: &str) -> bool {
        let before = self.cookies.len();
        self.cookies
            .retain(|c| !(c.domain == domain && c.path == path && c.name == name));
        self.cookies.len() != before
    }

    /// Remove every cookie named `name` that would be sent to `url`.
    pub fn remove_cookie(&mut self, url: &str, name: &str) -> bool {
        let (host, path, is_https) = match cookie_context(url) {
            Some(c) => c,
            None => return false,
        };
        let before = self.cookies.len();
        self.cookies.retain(|c| {
            !(c.name == name
                && domain_matches(&host, c)
                && path_matches(&path, &c.path)
                && (!c.secure || is_https))
        });
        self.cookies.len() != before
    }

    pub fn to_json(&self) -> JsonValue {
        JsonValue::array(
            self.cookies
                .iter()
                .map(|c| {
                    JsonValue::object(vec![
                        ("name".to_string(), JsonValue::string(&c.name)),
                        ("value".to_string(), JsonValue::string(&c.value)),
                        ("domain".to_string(), JsonValue::string(&c.domain)),
                        ("path".to_string(), JsonValue::string(&c.path)),
                        ("hostOnly".to_string(), JsonValue::Bool(c.host_only)),
                        ("secure".to_string(), JsonValue::Bool(c.secure)),
                        ("httpOnly".to_string(), JsonValue::Bool(c.http_only)),
                        (
                            "sameSite".to_string(),
                            match &c.same_site {
                                Some(s) => JsonValue::string(s),
                                None => JsonValue::Null,
                            },
                        ),
                        (
                            "maxAge".to_string(),
                            match c.max_age {
                                Some(v) => JsonValue::int(v),
                                None => JsonValue::Null,
                            },
                        ),
                    ])
                })
                .collect(),
        )
    }

    pub fn from_json(value: &JsonValue) -> Result<CookieJar, String> {
        let items = value
            .as_array()
            .ok_or_else(|| "cookie store must be a JSON array".to_string())?;
        let mut jar = CookieJar::new();
        for item in items {
            let name = item
                .get_str("name")
                .ok_or_else(|| "cookie missing name".to_string())?;
            let value = item
                .get_str("value")
                .ok_or_else(|| "cookie missing value".to_string())?;
            let domain = item
                .get_str("domain")
                .ok_or_else(|| "cookie missing domain".to_string())?;
            jar.cookies.push(StoredCookie {
                name: name.to_string(),
                value: value.to_string(),
                domain: domain.to_string(),
                path: item.get_str("path").unwrap_or("/").to_string(),
                host_only: item.get_bool("hostOnly").unwrap_or(true),
                secure: item.get_bool("secure").unwrap_or(false),
                http_only: item.get_bool("httpOnly").unwrap_or(false),
                same_site: item.get_str("sameSite").map(|s| s.to_string()),
                max_age: item.get_i64("maxAge"),
            });
        }
        Ok(jar)
    }

    pub fn load(&mut self, prefs: &SharedPreferences, key: &str) -> Result<(), HostError> {
        self.cookies.clear();
        if let Some(text) = prefs.get_string(key) {
            if !text.trim().is_empty() {
                let value = JsonValue::parse(text).map_err(|e| {
                    HostError::new(
                        HostErrorKind::Storage,
                        format!("invalid cookie JSON: {}", e),
                    )
                })?;
                let loaded = CookieJar::from_json(&value)
                    .map_err(|m| HostError::new(HostErrorKind::Storage, m))?;
                *self = loaded;
            }
        }
        Ok(())
    }

    pub fn save(&self, prefs: &mut SharedPreferences, key: &str) {
        prefs.put_string(key, self.to_json().to_json_string());
    }
}

// ---------------------------------------------------------------------------
// Settings JSON
// ---------------------------------------------------------------------------

fn settings_kv(settings: &WebViewSettings) -> Vec<(&'static str, String)> {
    vec![
        (
            "JavaScriptEnabled",
            settings.java_script_enabled.to_string(),
        ),
        ("DomStorageEnabled", settings.dom_storage_enabled.to_string()),
        ("DatabaseEnabled", settings.database_enabled.to_string()),
        (
            "LoadsImagesAutomatically",
            settings.loads_images_automatically.to_string(),
        ),
        ("AllowFileAccess", settings.allow_file_access.to_string()),
        ("BuiltInZoomControls", settings.built_in_zoom.to_string()),
        ("SupportZoom", settings.support_zoom.to_string()),
        (
            "MediaPlaybackRequiresUserGesture",
            settings.media_playback_requires_user_gesture.to_string(),
        ),
        ("UserAgentString", settings.user_agent_string.clone()),
    ]
}

fn settings_to_json(settings: &WebViewSettings) -> JsonValue {
    JsonValue::object(
        settings_kv(settings)
            .into_iter()
            .map(|(k, v)| (k.to_string(), JsonValue::string(v)))
            .collect(),
    )
}

fn json_bool_field(value: &JsonValue, key: &str) -> Option<bool> {
    match value.get(key) {
        Some(JsonValue::Bool(b)) => Some(*b),
        Some(JsonValue::String(s)) => match s.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" | "on" => Some(true),
            "false" | "0" | "no" | "off" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

fn apply_settings_json(settings: &mut WebViewSettings, value: &JsonValue) {
    let set_bool = |key: &str, slot: &mut bool| {
        if let Some(b) = json_bool_field(value, key) {
            *slot = b;
        }
    };
    set_bool("JavaScriptEnabled", &mut settings.java_script_enabled);
    set_bool("DomStorageEnabled", &mut settings.dom_storage_enabled);
    set_bool("DatabaseEnabled", &mut settings.database_enabled);
    set_bool(
        "LoadsImagesAutomatically",
        &mut settings.loads_images_automatically,
    );
    set_bool("AllowFileAccess", &mut settings.allow_file_access);
    set_bool("BuiltInZoomControls", &mut settings.built_in_zoom);
    set_bool("SupportZoom", &mut settings.support_zoom);
    set_bool(
        "MediaPlaybackRequiresUserGesture",
        &mut settings.media_playback_requires_user_gesture,
    );
    if let Some(ua) = value.get_str("UserAgentString") {
        settings.user_agent_string = ua.to_string();
    }
}

// ---------------------------------------------------------------------------
// History / heartbeats
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VisitedPage {
    pub url: String,
    pub title: String,
}

fn visited_to_json(visited: &[VisitedPage]) -> JsonValue {
    JsonValue::array(
        visited
            .iter()
            .map(|p| {
                JsonValue::object(vec![
                    ("url".to_string(), JsonValue::string(&p.url)),
                    ("title".to_string(), JsonValue::string(&p.title)),
                ])
            })
            .collect(),
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavigationSource {
    Engine,
    Backend,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NavigationOutcome {
    Loaded {
        url: String,
        title: String,
        source: NavigationSource,
    },
    OAuthRedirect(OAuthCallback),
}

#[derive(Clone, Debug, PartialEq)]
pub enum HostEvent {
    NavigationStarted {
        url: String,
        navigation_id: u64,
    },
    NavigationCompleted {
        url: String,
        title: String,
        source: NavigationSource,
    },
    TitleChanged {
        url: String,
        title: String,
    },
    OAuthRedirect {
        callback: OAuthCallback,
    },
    BridgeCall {
        interface: String,
        method: String,
        ok: bool,
    },
    BackendError {
        message: String,
    },
    ScreenshotFallback {
        reason: String,
    },
    CookieRejected {
        reason: String,
    },
}

// ---------------------------------------------------------------------------
// Screenshots
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenshotSource {
    /// The attached external backend produced the pixels.
    Backend,
    /// The built-in engine renderer produced the pixels (also the fallback).
    Engine,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Screenshot {
    pub width: i32,
    pub height: i32,
    /// RGBA8888 pixels, top-left origin.
    pub pixels: Vec<u8>,
    pub source: ScreenshotSource,
}

impl Screenshot {
    pub fn get_pixel(&self, x: i32, y: i32) -> [u8; 4] {
        if x < 0 || y < 0 || x >= self.width || y >= self.height {
            return [0, 0, 0, 0];
        }
        let off = ((y * self.width + x) * 4) as usize;
        [
            self.pixels[off],
            self.pixels[off + 1],
            self.pixels[off + 2],
            self.pixels[off + 3],
        ]
    }
}

// ---------------------------------------------------------------------------
// External backend trait
// ---------------------------------------------------------------------------

/// Pluggable external WebView backend (for example a real WebView2 host, or a
/// headless system WebView). Implementations live outside `runtime` so this
/// crate never depends on `m8`. Every method except [`name`](Self::name) has a
/// fallback-friendly default: returning an error makes the host emit a
/// [`HostEvent::BackendError`] / [`HostEvent::ScreenshotFallback`] and use the
/// built-in engine instead.
pub trait WebViewBackend {
    /// Human-readable backend name (e.g. `"webview2"`).
    fn name(&self) -> &str;

    /// Navigate to an absolute URL.
    fn navigate(&mut self, url: &str) -> Result<(), BackendError>;

    /// Load an HTML document (`loadData` / `loadDataWithBaseURL`).
    fn load_html(&mut self, html: &str, base_url: Option<&str>) -> Result<(), BackendError> {
        let _ = (html, base_url);
        Err(BackendError::unsupported("load_html"))
    }

    /// Apply one settings entry using the Android setting name.
    fn set_setting(&mut self, key: &str, value: &str) -> Result<(), BackendError> {
        let _ = (key, value);
        Err(BackendError::unsupported("set_setting"))
    }

    /// Evaluate JavaScript and return the converted result.
    fn evaluate_javascript(&mut self, script: &str) -> Result<JsValue, BackendError> {
        let _ = script;
        Err(BackendError::unsupported("evaluate_javascript"))
    }

    /// Register a JavaScript bridge interface name.
    fn add_bridge(&mut self, name: &str) -> Result<(), BackendError> {
        let _ = name;
        Ok(())
    }

    /// Capture the page as RGBA8888. An error falls back to the engine.
    fn screenshot(&mut self, width: i32, height: i32) -> Result<RgbaImage, BackendError> {
        let _ = (width, height);
        Err(BackendError::unsupported("screenshot"))
    }

    /// Best-effort page title tracked by the backend.
    fn title(&self) -> Option<String> {
        None
    }

    /// Best-effort current URL tracked by the backend.
    fn current_url(&self) -> Option<String> {
        None
    }

    /// Release backend resources.
    fn close(&mut self) -> Result<(), BackendError> {
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// WebViewHost
// ---------------------------------------------------------------------------

pub struct WebViewHost {
    engine: WebView,
    backend: Option<Box<dyn WebViewBackend>>,
    prefs: SharedPreferences,
    cookies: CookieJar,
    oauth: OAuthConfig,
    last_oauth: Option<OAuthCallback>,
    bridge_names: Vec<String>,
    visited: Vec<VisitedPage>,
    events: Vec<HostEvent>,
    listener: Option<Box<dyn FnMut(&HostEvent)>>,
    title: String,
    navigation_id: u64,
    last_backend_error: Option<String>,
}

impl Default for WebViewHost {
    fn default() -> WebViewHost {
        WebViewHost::new()
    }
}

impl WebViewHost {
    /// In-memory host (no SharedPreferences backing file).
    pub fn new() -> WebViewHost {
        let engine = WebView::new();
        let title = engine.get_title();
        WebViewHost {
            engine,
            backend: None,
            prefs: SharedPreferences::in_memory(),
            cookies: CookieJar::new(),
            oauth: OAuthConfig::default(),
            last_oauth: None,
            bridge_names: Vec::new(),
            visited: Vec::new(),
            events: Vec::new(),
            listener: None,
            title,
            navigation_id: 0,
            last_backend_error: None,
        }
    }

    /// Build a host backed by `prefs`, restoring persisted settings, cookies
    /// and visited history.
    pub fn with_prefs(prefs: SharedPreferences) -> Result<WebViewHost, HostError> {
        let mut host = WebViewHost::new();
        host.prefs = prefs;
        host.restore_prefs()?;
        Ok(host)
    }

    /// Open (or create on first save) a SharedPreferences XML file.
    pub fn open(path: impl Into<PathBuf>) -> Result<WebViewHost, HostError> {
        let prefs = SharedPreferences::open(path).map_err(HostError::from)?;
        WebViewHost::with_prefs(prefs)
    }

    pub fn prefs(&self) -> &SharedPreferences {
        &self.prefs
    }

    pub fn engine(&self) -> &WebView {
        &self.engine
    }

    pub fn engine_mut(&mut self) -> &mut WebView {
        &mut self.engine
    }

    pub fn set_fetcher<F>(&mut self, fetcher: F)
    where
        F: FnMut(&str) -> Result<String, String> + 'static,
    {
        self.engine.set_fetcher(fetcher);
    }

    pub fn clear_fetcher(&mut self) {
        self.engine.clear_fetcher();
    }

    // -- persistence --------------------------------------------------------

    fn restore_prefs(&mut self) -> Result<(), HostError> {
        if let Some(text) = self.prefs.get_string(SETTINGS_PREF_KEY) {
            if let Ok(value) = JsonValue::parse(text) {
                apply_settings_json(self.engine.settings_mut(), &value);
            }
        }
        let cookies = CookieJar::new();
        self.cookies = cookies;
        self.cookies.load(&self.prefs, COOKIES_PREF_KEY)?;
        if let Some(text) = self.prefs.get_string(HISTORY_PREF_KEY) {
            if let Ok(value) = JsonValue::parse(text) {
                if let Some(items) = value.as_array() {
                    let mut visited: Vec<VisitedPage> = Vec::new();
                    for item in items {
                        if let Some(url) = item.get_str("url") {
                            visited.push(VisitedPage {
                                url: url.to_string(),
                                title: item.get_str("title").unwrap_or("").to_string(),
                            });
                        }
                    }
                    if visited.len() > MAX_VISITED_PAGES {
                        let excess = visited.len() - MAX_VISITED_PAGES;
                        visited.drain(..excess);
                    }
                    self.visited = visited;
                }
            }
        }
        self.title = self.engine.get_title();
        Ok(())
    }

    fn sync_cookies_pref(&mut self) -> Result<(), HostError> {
        self.cookies.save(&mut self.prefs, COOKIES_PREF_KEY);
        self.prefs.apply().map_err(HostError::from)
    }

    fn sync_settings_pref(&mut self) -> Result<(), HostError> {
        let json = settings_to_json(self.engine.settings()).to_json_string();
        self.prefs.put_string(SETTINGS_PREF_KEY, json);
        self.prefs.apply().map_err(HostError::from)
    }

    fn sync_history_pref(&mut self) {
        let json = visited_to_json(&self.visited).to_json_string();
        self.prefs.put_string(HISTORY_PREF_KEY, json);
        let _ = self.prefs.apply();
    }

    /// Persist settings, cookies and visited history to the prefs store.
    pub fn save(&mut self) -> Result<(), HostError> {
        let settings = settings_to_json(self.engine.settings()).to_json_string();
        let cookies = self.cookies.to_json().to_json_string();
        let history = visited_to_json(&self.visited).to_json_string();
        self.prefs.put_string(SETTINGS_PREF_KEY, settings);
        self.prefs.put_string(COOKIES_PREF_KEY, cookies);
        self.prefs.put_string(HISTORY_PREF_KEY, history);
        self.prefs.apply().map_err(HostError::from)
    }

    // -- settings -----------------------------------------------------------

    pub fn settings(&self) -> &WebViewSettings {
        self.engine.settings()
    }

    pub fn get_setting(&self, key: &str) -> Option<String> {
        self.engine.get_setting(key)
    }

    pub fn set_setting(&mut self, key: &str, value: &str) -> Result<(), HostError> {
        self.engine
            .set_setting(key, value)
            .map_err(HostError::from)?;
        let backend_err = match self.backend.as_mut() {
            Some(backend) => backend.set_setting(key, value).err().map(|e| e.message),
            None => None,
        };
        if let Some(message) = backend_err {
            self.last_backend_error = Some(message);
        }
        self.sync_settings_pref()
    }

    /// Replace the engine settings wholesale, push every entry to the backend
    /// (best effort) and persist them.
    pub fn apply_settings(&mut self, settings: &WebViewSettings) -> Result<(), HostError> {
        *self.engine.settings_mut() = settings.clone();
        let entries = settings_kv(settings);
        let mut last_error = None;
        if let Some(backend) = self.backend.as_mut() {
            for (key, value) in &entries {
                if let Err(err) = backend.set_setting(key, value) {
                    last_error = Some(err.message);
                }
            }
        }
        if let Some(message) = last_error {
            self.last_backend_error = Some(message);
        }
        self.sync_settings_pref()
    }

    // -- external backend ---------------------------------------------------

    /// Attach an external backend. Current settings and bridge names are
    /// pushed to it immediately.
    pub fn attach_backend<B: WebViewBackend + 'static>(&mut self, mut backend: B) {
        for (key, value) in settings_kv(self.engine.settings()) {
            let _ = backend.set_setting(key, &value);
        }
        for name in &self.bridge_names {
            let _ = backend.add_bridge(name);
        }
        self.backend = Some(Box::new(backend));
    }

    pub fn detach_backend(&mut self) -> bool {
        match self.backend.take() {
            Some(mut backend) => {
                let _ = backend.close();
                true
            }
            None => false,
        }
    }

    pub fn backend_name(&self) -> Option<&str> {
        self.backend.as_deref().map(|b| b.name())
    }

    pub fn has_backend(&self) -> bool {
        self.backend.is_some()
    }

    pub fn last_backend_error(&self) -> Option<&str> {
        self.last_backend_error.as_deref()
    }

    fn drive_backend_url(&mut self, url: &str) -> NavigationSource {
        let err = match self.backend.as_mut() {
            Some(backend) => match backend.navigate(url) {
                Ok(()) => return NavigationSource::Backend,
                Err(err) => Some(err.message),
            },
            None => None,
        };
        if let Some(message) = err {
            self.last_backend_error = Some(message.clone());
            self.emit(HostEvent::BackendError { message });
        }
        NavigationSource::Engine
    }

    fn drive_backend_html(&mut self, html: &str, base_url: Option<&str>) -> NavigationSource {
        let err = match self.backend.as_mut() {
            Some(backend) => match backend.load_html(html, base_url) {
                Ok(()) => return NavigationSource::Backend,
                Err(err) => Some(err.message),
            },
            None => None,
        };
        if let Some(message) = err {
            self.last_backend_error = Some(message.clone());
            self.emit(HostEvent::BackendError { message });
        }
        NavigationSource::Engine
    }

    // -- navigation ---------------------------------------------------------

    fn resolve_target(&self, url: &str) -> String {
        let raw = url.trim();
        if raw.is_empty() {
            return String::new();
        }
        if url_scheme(raw).is_some() {
            return raw.to_string();
        }
        let current = self.engine.current_url();
        if url_is_http(&current) {
            resolve_url(&current, raw)
        } else {
            raw.to_string()
        }
    }

    fn next_navigation_id(&mut self) -> u64 {
        self.navigation_id += 1;
        self.navigation_id
    }

    fn effective_title(&self) -> String {
        if let Some(backend) = self.backend.as_ref() {
            if let Some(title) = backend.title() {
                if !title.is_empty() {
                    return title;
                }
            }
        }
        self.engine.get_title()
    }

    fn record_visit(&mut self, url: &str, title: &str) {
        if let Some(last) = self.visited.last_mut() {
            if last.url == url {
                last.title = title.to_string();
                return;
            }
        }
        self.visited.push(VisitedPage {
            url: url.to_string(),
            title: title.to_string(),
        });
        if self.visited.len() > MAX_VISITED_PAGES {
            let excess = self.visited.len() - MAX_VISITED_PAGES;
            self.visited.drain(..excess);
        }
    }

    fn update_visited_title(&mut self, url: &str, title: &str) {
        for page in self.visited.iter_mut().rev() {
            if page.url == url {
                page.title = title.to_string();
                return;
            }
        }
    }

    fn complete_navigation(&mut self, source: NavigationSource) {
        let url = self.engine.current_url();
        let title = self.effective_title();
        if title != self.title {
            self.title = title.clone();
            self.emit(HostEvent::TitleChanged {
                url: url.clone(),
                title: title.clone(),
            });
        }
        self.record_visit(&url, &title);
        self.sync_history_pref();
        self.emit(HostEvent::NavigationCompleted { url, title, source });
    }

    /// Load a URL (http/https/data/about, or a relative reference resolved
    /// against the current http(s) page). If the URL matches a registered
    /// OAuth redirect it is intercepted instead of navigated.
    pub fn load_url(&mut self, url: &str) -> Result<NavigationOutcome, HostError> {
        let target = self.resolve_target(url);
        if let Some(redirect_uri) = self.matched_oauth_redirect(&target) {
            let callback = parse_oauth_callback(&target, &redirect_uri);
            self.last_oauth = Some(callback.clone());
            self.emit(HostEvent::OAuthRedirect {
                callback: callback.clone(),
            });
            return Ok(NavigationOutcome::OAuthRedirect(callback));
        }
        let navigation_id = self.next_navigation_id();
        self.emit(HostEvent::NavigationStarted {
            url: target.clone(),
            navigation_id,
        });
        self.engine.load_url(&target).map_err(HostError::from)?;
        let source = self.drive_backend_url(&target);
        self.complete_navigation(source);
        Ok(NavigationOutcome::Loaded {
            url: self.engine.current_url(),
            title: self.title.clone(),
            source,
        })
    }

    /// Android `loadData`: the document is stored under `about:blank`.
    pub fn load_data(
        &mut self,
        data: &str,
        mime_type: &str,
        encoding: &str,
    ) -> Result<NavigationOutcome, HostError> {
        let navigation_id = self.next_navigation_id();
        self.emit(HostEvent::NavigationStarted {
            url: "about:blank".to_string(),
            navigation_id,
        });
        self.engine
            .load_data(data, mime_type, encoding)
            .map_err(HostError::from)?;
        let html = decode_payload(data, encoding);
        let source = match html.as_deref() {
            Some(html) => self.drive_backend_html(html, None),
            None => NavigationSource::Engine,
        };
        self.complete_navigation(source);
        Ok(NavigationOutcome::Loaded {
            url: self.engine.current_url(),
            title: self.title.clone(),
            source,
        })
    }

    /// Android `loadDataWithBaseURL`: `base_url` resolves relative links and
    /// `history_url` (or `base_url`, or `about:blank`) is the URL recorded in
    /// history.
    pub fn load_data_with_base_url(
        &mut self,
        base_url: Option<&str>,
        data: &str,
        mime_type: &str,
        encoding: &str,
        history_url: Option<&str>,
    ) -> Result<NavigationOutcome, HostError> {
        let started_url = history_url
            .filter(|s| !s.trim().is_empty())
            .or_else(|| base_url.filter(|s| !s.trim().is_empty()))
            .unwrap_or("about:blank")
            .trim()
            .to_string();
        let navigation_id = self.next_navigation_id();
        self.emit(HostEvent::NavigationStarted {
            url: started_url,
            navigation_id,
        });
        self.engine
            .load_data_with_base_url(base_url, data, mime_type, encoding, history_url)
            .map_err(HostError::from)?;
        let html = decode_payload(data, encoding);
        let source = match html.as_deref() {
            Some(html) => self.drive_backend_html(html, base_url),
            None => NavigationSource::Engine,
        };
        self.complete_navigation(source);
        Ok(NavigationOutcome::Loaded {
            url: self.engine.current_url(),
            title: self.title.clone(),
            source,
        })
    }

    fn after_history_move(&mut self) {
        let url = self.engine.current_url();
        let source = if url_is_http(&url) {
            self.drive_backend_url(&url)
        } else {
            NavigationSource::Engine
        };
        let title = self.effective_title();
        if title != self.title {
            self.title = title.clone();
            self.emit(HostEvent::TitleChanged {
                url: url.clone(),
                title: title.clone(),
            });
        }
        self.record_visit(&url, &title);
        self.sync_history_pref();
        self.emit(HostEvent::NavigationCompleted { url, title, source });
    }

    pub fn go_back(&mut self) -> bool {
        if !self.engine.go_back() {
            return false;
        }
        self.after_history_move();
        true
    }

    pub fn go_forward(&mut self) -> bool {
        if !self.engine.go_forward() {
            return false;
        }
        self.after_history_move();
        true
    }

    pub fn reload(&mut self) -> Result<(), HostError> {
        self.engine.reload().map_err(HostError::from)?;
        let url = self.engine.current_url();
        let source = if url_is_http(&url) {
            self.drive_backend_url(&url)
        } else {
            NavigationSource::Engine
        };
        self.complete_navigation(source);
        Ok(())
    }

    pub fn clear_history(&mut self) {
        self.engine.clear_history();
    }

    pub fn can_go_back(&self) -> bool {
        self.engine.can_go_back()
    }

    pub fn can_go_forward(&self) -> bool {
        self.engine.can_go_forward()
    }

    pub fn current_url(&self) -> String {
        self.engine.current_url()
    }

    pub fn title(&self) -> String {
        self.title.clone()
    }

    pub fn base_url(&self) -> Option<String> {
        self.engine.base_url().map(|s| s.to_string())
    }

    pub fn document_text(&self) -> String {
        self.engine.render_text()
    }

    /// Visited pages recorded by this host (most recent last).
    pub fn visited(&self) -> &[VisitedPage] {
        &self.visited
    }

    // -- OAuth redirect interception ---------------------------------------

    /// Register an exact redirect URI (e.g. `myapp://oauth/callback`). The
    /// query/fragment and a trailing slash are ignored when matching.
    pub fn register_oauth_redirect(&mut self, uri: &str) {
        let uri = uri.trim();
        if uri.is_empty() {
            return;
        }
        let key = normalize_redirect(uri);
        if !self
            .oauth
            .redirect_uris
            .iter()
            .any(|u| normalize_redirect(u) == key)
        {
            self.oauth.redirect_uris.push(uri.to_string());
        }
    }

    /// Register a redirect prefix (e.g. `https://app.example/oauth/`); the
    /// query/fragment of the candidate URL is ignored when matching.
    pub fn register_oauth_redirect_prefix(&mut self, prefix: &str) {
        let prefix = prefix.trim();
        if prefix.is_empty() {
            return;
        }
        if !self.oauth.redirect_prefixes.iter().any(|p| p == prefix) {
            self.oauth.redirect_prefixes.push(prefix.to_string());
        }
    }

    pub fn clear_oauth_redirects(&mut self) {
        self.oauth = OAuthConfig::default();
    }

    pub fn oauth_config(&self) -> &OAuthConfig {
        &self.oauth
    }

    pub fn oauth_callback(&self) -> Option<&OAuthCallback> {
        self.last_oauth.as_ref()
    }

    pub fn take_oauth_callback(&mut self) -> Option<OAuthCallback> {
        self.last_oauth.take()
    }

    pub fn is_oauth_redirect(&self, url: &str) -> bool {
        self.matched_oauth_redirect(url).is_some()
    }

    fn matched_oauth_redirect(&self, url: &str) -> Option<String> {
        let clean = strip_query_fragment(url);
        if let Some(key) = redirect_key(clean) {
            if let Some(found) = self
                .oauth
                .redirect_uris
                .iter()
                .find(|u| normalize_redirect(u) == key)
            {
                return Some(found.clone());
            }
        }
        let clean_lower = clean.to_ascii_lowercase();
        self.oauth
            .redirect_prefixes
            .iter()
            .find(|p| clean_lower.starts_with(&p.to_ascii_lowercase()))
            .cloned()
    }

    // -- cookies ------------------------------------------------------------

    /// Store a `Set-Cookie` header observed for `url` (e.g. a response or an
    /// OAuth redirect), persisting the jar to the prefs store.
    pub fn set_cookie(
        &mut self,
        url: &str,
        set_cookie_header: &str,
    ) -> Result<CookieUpdate, HostError> {
        let update = self.cookies.set_cookie(url, set_cookie_header);
        match &update {
            CookieUpdate::Rejected(reason) => {
                self.emit(HostEvent::CookieRejected {
                    reason: reason.clone(),
                });
            }
            CookieUpdate::Stored(_) | CookieUpdate::Removed(_) => {
                self.sync_cookies_pref()?;
            }
        }
        Ok(update)
    }

    /// The `Cookie` header value to send with a request to `url`.
    pub fn cookie_header(&self, url: &str) -> String {
        self.cookies.cookie_header(url)
    }

    pub fn get_cookie(&self, url: &str, name: &str) -> Option<String> {
        self.cookies.get(url, name).map(|c| c.value.clone())
    }

    pub fn cookies(&self) -> &[StoredCookie] {
        self.cookies.cookies()
    }

    pub fn cookie_jar(&self) -> &CookieJar {
        &self.cookies
    }

    pub fn remove_cookie(&mut self, url: &str, name: &str) -> Result<bool, HostError> {
        let removed = self.cookies.remove_cookie(url, name);
        if removed {
            self.sync_cookies_pref()?;
        }
        Ok(removed)
    }

    pub fn clear_cookies(&mut self) -> Result<(), HostError> {
        self.cookies.clear();
        self.sync_cookies_pref()
    }

    // -- JavaScript bridge --------------------------------------------------

    pub fn register_bridge<F>(&mut self, name: &str, handler: F) -> Result<(), HostError>
    where
        F: FnMut(&str, &[JsValue]) -> Result<JsValue, String> + 'static,
    {
        let name = name.trim().to_string();
        if name.is_empty() {
            return Err(HostError::from(WebViewError::new(
                WebViewErrorKind::InvalidSetting,
                "JavaScript interface name must not be empty",
            )));
        }
        self.engine
            .add_javascript_interface(&name, handler)
            .map_err(HostError::from)?;
        if !self.bridge_names.contains(&name) {
            self.bridge_names.push(name.clone());
        }
        let backend_err = match self.backend.as_mut() {
            Some(backend) => backend.add_bridge(&name).err().map(|e| e.message),
            None => None,
        };
        if let Some(message) = backend_err {
            self.last_backend_error = Some(message.clone());
            self.emit(HostEvent::BackendError { message });
        }
        Ok(())
    }

    pub fn unregister_bridge(&mut self, name: &str) -> bool {
        let removed = self.engine.remove_javascript_interface(name);
        let before = self.bridge_names.len();
        self.bridge_names.retain(|n| n != name);
        removed || self.bridge_names.len() != before
    }

    pub fn bridge_names(&self) -> &[String] {
        &self.bridge_names
    }

    pub fn has_bridge(&self, name: &str) -> bool {
        self.bridge_names.iter().any(|n| n == name)
    }

    pub fn dispatch_bridge_call(&mut self, call: &JsCall) -> Result<JsValue, HostError> {
        let result = self.engine.dispatch_bridge_call(call);
        self.emit(HostEvent::BridgeCall {
            interface: call.interface.clone(),
            method: call.method.clone(),
            ok: result.is_ok(),
        });
        result.map_err(HostError::from)
    }

    /// JavaScript prelude that exposes every registered bridge interface on an
    /// external backend as `window.<Name>.<method>(...)`, forwarding to
    /// `window.__minidexBridge.call(name, method, args)`.
    pub fn bridge_shim(&self) -> String {
        let mut out = String::new();
        out.push_str("(function () {\n");
        out.push_str("  if (!window.__minidexBridge) {\n");
        out.push_str("    window.__minidexBridge = { call: function (iface, method, args) { return undefined; } };\n");
        out.push_str("  }\n");
        for name in &self.bridge_names {
            if !is_js_identifier(name) {
                continue;
            }
            out.push_str(&format!(
                "  window.{0} = new Proxy({{}}, {{ get: function (_target, method) {{\n    return function () {{\n      return window.__minidexBridge.call('{0}', String(method), Array.prototype.slice.call(arguments));\n    }};\n  }} }});\n",
                name
            ));
        }
        out.push_str("})();\n");
        out
    }

    // -- JavaScript / DOM ---------------------------------------------------

    /// Evaluate JavaScript. Bridge calls whose interface is registered on the
    /// host are dispatched through the host registry (so the bridge works in
    /// both engine and backend modes); everything else goes to the attached
    /// backend first and falls back to the engine on error.
    pub fn evaluate_javascript(&mut self, script: &str) -> Result<JsValue, HostError> {
        if !self.engine.java_script_enabled() {
            return Err(HostError::from(WebViewError::new(
                WebViewErrorKind::JavascriptDisabled,
                "JavaScript is disabled",
            )));
        }
        if let Some(call) = parse_bridge_call(script) {
            if self.bridge_names.iter().any(|n| n == &call.interface) {
                return self.dispatch_bridge_call(&call);
            }
        }
        let prev_title = self.title.clone();
        let mut backend_error: Option<String> = None;
        let mut handled_by_backend = false;
        let mut result: Result<JsValue, WebViewError> = Ok(JsValue::Undefined);
        match self.backend.as_mut() {
            Some(backend) => match backend.evaluate_javascript(script) {
                Ok(value) => {
                    result = Ok(value);
                    handled_by_backend = true;
                }
                Err(err) => backend_error = Some(err.message),
            },
            None => {}
        }
        if !handled_by_backend {
            result = self.engine.evaluate_javascript(script);
        }
        if let Some(message) = backend_error {
            self.last_backend_error = Some(message.clone());
            self.emit(HostEvent::BackendError { message });
        }
        let value = result.map_err(HostError::from)?;
        let title = self.effective_title();
        if title != prev_title {
            self.title = title.clone();
            let url = self.current_url();
            self.update_visited_title(&url, &title);
            self.sync_history_pref();
            self.emit(HostEvent::TitleChanged { url, title });
        }
        Ok(value)
    }

    /// Update `document.title` (and the host's title/visited history) through
    /// an assignment evaluated as JavaScript.
    pub fn set_title(&mut self, title: &str) -> Result<(), HostError> {
        let script = format!("document.title = {}", js_string_literal(title));
        self.evaluate_javascript(&script)?;
        Ok(())
    }

    // -- screenshots --------------------------------------------------------

    /// Capture the page as RGBA8888. The attached backend is asked first; if
    /// there is none or it errors, the engine's built-in renderer is used.
    pub fn screenshot(&mut self, width: i32, height: i32) -> Result<Screenshot, HostError> {
        if width <= 0 || height <= 0 {
            return Err(HostError::new(
                HostErrorKind::InvalidSize,
                format!("invalid screenshot size {}x{}", width, height),
            ));
        }
        let mut fallback_reason: Option<String> = None;
        if let Some(backend) = self.backend.as_mut() {
            match backend.screenshot(width, height) {
                Ok(image) => {
                    return Ok(Screenshot {
                        width: image.width,
                        height: image.height,
                        pixels: image.pixels,
                        source: ScreenshotSource::Backend,
                    });
                }
                Err(err) => fallback_reason = Some(err.message),
            }
        }
        if let Some(reason) = fallback_reason {
            self.last_backend_error = Some(reason.clone());
            self.emit(HostEvent::ScreenshotFallback { reason });
        }
        let image = self.engine.render_image(width, height);
        Ok(Screenshot {
            width: image.width,
            height: image.height,
            pixels: image.pixels,
            source: ScreenshotSource::Engine,
        })
    }

    // -- events -------------------------------------------------------------

    pub fn events(&self) -> &[HostEvent] {
        &self.events
    }

    pub fn take_events(&mut self) -> Vec<HostEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn clear_events(&mut self) {
        self.events.clear();
    }

    pub fn set_event_listener<F>(&mut self, listener: F)
    where
        F: FnMut(&HostEvent) + 'static,
    {
        self.listener = Some(Box::new(listener));
    }

    fn emit(&mut self, event: HostEvent) {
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

// ---------------------------------------------------------------------------
// Free helpers
// ---------------------------------------------------------------------------

fn is_js_identifier(s: &str) -> bool {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' || c == '$' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
}

/// Quote a Rust string as a single-quoted JavaScript string literal.
pub fn js_string_literal(s: &str) -> String {
    let mut out = String::from("'");
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\'' => out.push_str("\\'"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('\'');
    out
}

fn decode_payload(data: &str, encoding: &str) -> Option<String> {
    if encoding.trim().eq_ignore_ascii_case("base64") {
        base64_decode(data).map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
    } else {
        Some(data.to_string())
    }
}
