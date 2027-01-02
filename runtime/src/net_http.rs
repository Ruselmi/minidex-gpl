// SPDX-License-Identifier: GPL-3.0-or-later
//! M7.4 HTTP/1.1 client and server helpers for minidex.
//!
//! A standalone, dependency-free HTTP/1.1 toolkit built on `std::net`:
//!
//! * [`Url`] – `http://` URL parser (scheme, host, port, path, query) plus
//!   redirect resolution; `https://` is rejected with a clear error because
//!   there is no TLS backend.
//! * Percent encoding/decoding helpers and a [`QueryParams`] builder.
//! * [`HttpRequest`] – request builder (headers, body, timeout, redirects,
//!   basic auth) that can also serialize itself to wire bytes.
//! * [`HttpClient`] – `TcpStream` client with connect/read/write timeouts,
//!   `Content-Length`, chunked transfer decoding, redirect following and an
//!   in-memory [`CookieJar`].
//! * [`HttpResponse`] – parsed response with header/text helpers and a
//!   `to_wire` serializer usable by tiny in-process servers and the tests.
//!
//! Everything is synchronous and blocking; there is no TLS and no proxy
//! support. `Connection: close` is sent by default so each response body is
//! delimited either by `Content-Length`, chunked transfer encoding, or EOF.

#![allow(dead_code)]

use std::fmt;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::time::Duration;

/// Default connect/read/write timeout when a request does not set one.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(15);
/// Default redirect limit for [`HttpClient`].
pub const DEFAULT_MAX_REDIRECTS: usize = 5;
/// Default maximum response body size.
pub const DEFAULT_MAX_BODY: usize = 16 * 1024 * 1024;
/// Default `User-Agent` header value.
pub const DEFAULT_USER_AGENT: &str = "minidex/0.1 (http1.1)";

const MAX_HEAD_BYTES: usize = 128 * 1024;
const MAX_LINE_BYTES: usize = 32 * 1024;

/// Errors produced by the URL and HTTP helpers.
#[derive(Debug)]
pub enum HttpError {
    /// Underlying socket I/O error (connect, read, write, resolve).
    Io(io::Error),
    /// A URL string could not be parsed.
    InvalidUrl(String),
    /// The URL scheme is not `http`.
    UnsupportedScheme(String),
    /// Percent-encoding input was malformed or not valid UTF-8.
    InvalidEncoding(String),
    /// The peer violated the HTTP/1.1 framing rules.
    Protocol(String),
    /// A socket operation exceeded its configured timeout.
    Timeout(String),
    /// The redirect chain exceeded the configured limit.
    TooManyRedirects(usize),
    /// The response body exceeded the configured maximum size.
    BodyTooLarge(usize),
}

pub type HttpResult<T> = Result<T, HttpError>;

impl HttpError {
    pub fn is_timeout(&self) -> bool {
        matches!(self, HttpError::Timeout(_))
    }
}

impl fmt::Display for HttpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HttpError::Io(e) => write!(f, "io error: {e}"),
            HttpError::InvalidUrl(m) => write!(f, "invalid URL: {m}"),
            HttpError::UnsupportedScheme(m) => write!(f, "unsupported URL scheme: {m}"),
            HttpError::InvalidEncoding(m) => write!(f, "invalid encoding: {m}"),
            HttpError::Protocol(m) => write!(f, "http protocol error: {m}"),
            HttpError::Timeout(m) => write!(f, "timeout: {m}"),
            HttpError::TooManyRedirects(n) => write!(f, "too many redirects (limit {n})"),
            HttpError::BodyTooLarge(n) => write!(f, "response body exceeds {n} bytes"),
        }
    }
}

impl std::error::Error for HttpError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            HttpError::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<io::Error> for HttpError {
    fn from(err: io::Error) -> Self {
        map_io(err, "socket")
    }
}

fn map_io(err: io::Error, what: &str) -> HttpError {
    match err.kind() {
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => {
            HttpError::Timeout(format!("{what}: {err}"))
        }
        _ => HttpError::Io(err),
    }
}

// ---------------------------------------------------------------------------
// URL parsing
// ---------------------------------------------------------------------------

/// A parsed plain-HTTP URL.
///
/// `path` is always absolute (starts with `/`); `query` excludes the leading
/// `?`. The fragment is discarded because it is never sent on the wire.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Url {
    pub scheme: String,
    pub host: String,
    pub port: u16,
    pub path: String,
    pub query: Option<String>,
}

impl Url {
    /// Parse an `http://host[:port][/path][?query]` URL.
    pub fn parse(input: &str) -> HttpResult<Url> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return Err(HttpError::InvalidUrl("empty URL".to_string()));
        }
        let (scheme, rest) = trimmed
            .split_once("://")
            .ok_or_else(|| HttpError::InvalidUrl(format!("missing scheme: {input}")))?;
        let scheme = scheme.to_ascii_lowercase();
        if scheme != "http" {
            return Err(HttpError::UnsupportedScheme(scheme));
        }
        let without_fragment = rest.split('#').next().unwrap_or("");
        let end = without_fragment
            .find(|c| c == '/' || c == '?')
            .unwrap_or(without_fragment.len());
        let authority = &without_fragment[..end];
        let tail = &without_fragment[end..];
        let (path, query) = match tail.split_once('?') {
            Some((p, q)) => (p, Some(q.to_string())),
            None => (tail, None),
        };
        let (host, port) = parse_authority(authority)?;
        let path = if path.is_empty() {
            "/".to_string()
        } else if path.starts_with('/') {
            path.to_string()
        } else {
            format!("/{path}")
        };
        Ok(Url {
            scheme,
            host,
            port,
            path,
            query,
        })
    }

    /// Build a URL from its parts without parsing.
    pub fn from_parts(host: &str, port: u16, path: &str, query: Option<&str>) -> Url {
        let path = if path.is_empty() {
            "/".to_string()
        } else if path.starts_with('/') {
            path.to_string()
        } else {
            format!("/{path}")
        };
        Url {
            scheme: "http".to_string(),
            host: host.to_ascii_lowercase(),
            port,
            path,
            query: query.map(|q| q.to_string()),
        }
    }

    /// Value for the `Host` header (bracketed IPv6, port omitted when 80).
    pub fn host_header(&self) -> String {
        let host = if self.host.contains(':') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        if self.port == 80 {
            host
        } else {
            format!("{host}:{}", self.port)
        }
    }

    /// Request target sent on the request line.
    pub fn path_and_query(&self) -> String {
        match &self.query {
            Some(q) if !q.is_empty() => format!("{}?{}", self.path, q),
            _ => self.path.clone(),
        }
    }

    /// Replace the query string with the encoded form of `params`.
    pub fn with_query(&self, params: &QueryParams) -> Url {
        let mut url = self.clone();
        let encoded = params.encode();
        url.query = if encoded.is_empty() { None } else { Some(encoded) };
        url
    }

    /// Append `params` to any existing query string.
    pub fn append_query(&self, params: &QueryParams) -> Url {
        let mut url = self.clone();
        let extra = params.encode();
        if extra.is_empty() {
            return url;
        }
        url.query = Some(match url.query.take() {
            Some(existing) if !existing.is_empty() => format!("{existing}&{extra}"),
            _ => extra,
        });
        url
    }

    /// Resolve a redirect `Location` against this URL.
    ///
    /// Handles absolute URLs, scheme-relative `//host/path`, absolute paths,
    /// query-only references, fragments, and plain relative paths.
    pub fn join(&self, reference: &str) -> HttpResult<Url> {
        let reference = reference.trim();
        if reference.is_empty() {
            let mut same = self.clone();
            same.query = self.query.clone();
            return Ok(same);
        }
        if reference.contains("://") {
            return Url::parse(reference);
        }
        if let Some(rest) = reference.strip_prefix("//") {
            return Url::parse(&format!("http://{rest}"));
        }
        if let Some(rest) = reference.strip_prefix('#') {
            let _ = rest;
            return Ok(self.clone());
        }
        let without_fragment = reference.split('#').next().unwrap_or("");
        if let Some(rest) = without_fragment.strip_prefix('?') {
            let mut url = self.clone();
            url.query = Some(rest.to_string());
            return Ok(url);
        }
        let (ref_path, ref_query) = match without_fragment.split_once('?') {
            Some((p, q)) => (p, Some(q.to_string())),
            None => (without_fragment, None),
        };
        let mut url = self.clone();
        if ref_path.starts_with('/') {
            url.path = ref_path.to_string();
        } else {
            let base_dir = match self.path.rfind('/') {
                Some(idx) => &self.path[..=idx],
                None => "/",
            };
            url.path = format!("{base_dir}{ref_path}");
        }
        url.query = ref_query;
        Ok(url)
    }
}

fn parse_authority(authority: &str) -> HttpResult<(String, u16)> {
    if authority.is_empty() {
        return Err(HttpError::InvalidUrl("missing host".to_string()));
    }
    if authority.contains('@') {
        // Leave the userinfo check to the caller so the message is clearer.
        return Err(HttpError::InvalidUrl(
            "userinfo in URL is not supported; use basic_auth".to_string(),
        ));
    }
    if let Some(rest) = authority.strip_prefix('[') {
        let end = rest
            .find(']')
            .ok_or_else(|| HttpError::InvalidUrl("unterminated IPv6 host".to_string()))?;
        let host = &rest[..end];
        if host.is_empty() {
            return Err(HttpError::InvalidUrl("empty IPv6 host".to_string()));
        }
        let tail = &rest[end + 1..];
        let port = if tail.is_empty() {
            80
        } else if let Some(port_str) = tail.strip_prefix(':') {
            parse_port(port_str)?
        } else {
            return Err(HttpError::InvalidUrl(format!("bad authority: {authority}")));
        };
        return Ok((host.to_ascii_lowercase(), port));
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) => {
            if h.contains(':') {
                return Err(HttpError::InvalidUrl(format!(
                    "IPv6 host must be bracketed: {authority}"
                )));
            }
            (h, parse_port(p)?)
        }
        None => (authority, 80),
    };
    if host.is_empty() {
        return Err(HttpError::InvalidUrl("missing host".to_string()));
    }
    if host.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(HttpError::InvalidUrl(format!("bad host: {host}")));
    }
    Ok((host.to_ascii_lowercase(), port))
}

fn parse_port(text: &str) -> HttpResult<u16> {
    if text.is_empty() {
        return Err(HttpError::InvalidUrl("empty port".to_string()));
    }
    let port: u16 = text
        .parse()
        .map_err(|_| HttpError::InvalidUrl(format!("invalid port: {text}")))?;
    if port == 0 {
        return Err(HttpError::InvalidUrl("port 0 is not usable".to_string()));
    }
    Ok(port)
}

impl fmt::Display for Url {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let host = if self.host.contains(':') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        if self.port == 80 {
            write!(f, "{}://{}{}", self.scheme, host, self.path_and_query())
        } else {
            write!(
                f,
                "{}://{}:{}{}",
                self.scheme,
                host,
                self.port,
                self.path_and_query()
            )
        }
    }
}

// ---------------------------------------------------------------------------
// Percent encoding and query parameters
// ---------------------------------------------------------------------------

const HEX: &[u8; 16] = b"0123456789ABCDEF";

fn is_unreserved(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~')
}

/// Percent-encode every byte outside RFC 3986 unreserved characters.
pub fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for &b in input.as_bytes() {
        if is_unreserved(b) {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0f) as usize] as char);
        }
    }
    out
}

fn hex_value(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Decode `%XX` escapes and return the UTF-8 text.
pub fn percent_decode(input: &str) -> HttpResult<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return Err(HttpError::InvalidEncoding(
                    "truncated percent escape".to_string(),
                ));
            }
            let hi = hex_value(bytes[i + 1]).ok_or_else(|| {
                HttpError::InvalidEncoding(format!("bad percent escape at byte {i}"))
            })?;
            let lo = hex_value(bytes[i + 2]).ok_or_else(|| {
                HttpError::InvalidEncoding(format!("bad percent escape at byte {i}"))
            })?;
            out.push((hi << 4) | lo);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out)
        .map_err(|_| HttpError::InvalidEncoding("percent-decoded bytes are not UTF-8".to_string()))
}

/// Encode for `application/x-www-form-urlencoded` (space becomes `+`).
pub fn form_urlencode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for &b in input.as_bytes() {
        if b == b' ' {
            out.push('+');
        } else if is_unreserved(b) {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0f) as usize] as char);
        }
    }
    out
}

/// Decode an `application/x-www-form-urlencoded` value (`+` becomes space).
pub fn form_urldecode(input: &str) -> HttpResult<String> {
    let mut normalized = String::with_capacity(input.len());
    for c in input.chars() {
        if c == '+' {
            normalized.push(' ');
        } else {
            normalized.push(c);
        }
    }
    percent_decode(&normalized)
}

/// Ordered query-string builder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QueryParams {
    pairs: Vec<(String, String)>,
}

impl QueryParams {
    pub fn new() -> Self {
        QueryParams { pairs: Vec::new() }
    }

    /// Add a `name=value` pair.
    pub fn add(&mut self, name: &str, value: &str) {
        self.pairs.push((name.to_string(), value.to_string()));
    }

    /// Builder-style add.
    pub fn with(mut self, name: &str, value: &str) -> Self {
        self.add(name, value);
        self
    }

    pub fn is_empty(&self) -> bool {
        self.pairs.is_empty()
    }

    pub fn len(&self) -> usize {
        self.pairs.len()
    }

    pub fn pairs(&self) -> &[(String, String)] {
        &self.pairs
    }

    /// Encode all pairs as `name=value&...` using percent encoding.
    pub fn encode(&self) -> String {
        let mut out = String::new();
        for (idx, (name, value)) in self.pairs.iter().enumerate() {
            if idx > 0 {
                out.push('&');
            }
            out.push_str(&percent_encode(name));
            out.push('=');
            out.push_str(&percent_encode(value));
        }
        out
    }
}

// ---------------------------------------------------------------------------
// Base64 (for HTTP Basic authentication)
// ---------------------------------------------------------------------------

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Standard base64 encoding with `=` padding.
pub fn base64_encode(input: &[u8]) -> String {
    let mut out = String::with_capacity((input.len() + 2) / 3 * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(B64[((n >> 18) & 0x3f) as usize] as char);
        out.push(B64[((n >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(B64[((n >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(B64[(n & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// Encode `username:password` into the value for a `Basic` Authorization header.
pub fn basic_auth_value(username: &str, password: &str) -> String {
    format!("Basic {}", base64_encode(format!("{username}:{password}").as_bytes()))
}

// ---------------------------------------------------------------------------
// Request
// ---------------------------------------------------------------------------

/// A single HTTP/1.1 request, built with chained setters.
///
/// ```
/// # use minidex_runtime::net_http::HttpRequest;
/// # fn demo() -> minidex_runtime::net_http::HttpResult<()> {
/// let request = HttpRequest::get("http://127.0.0.1:8080/hello")?
///     .header("Accept", "text/plain")
///     .basic_auth("user", "pass");
/// # let _ = request;
/// # Ok(())
/// # }
/// ```
#[derive(Clone, Debug)]
pub struct HttpRequest {
    pub method: String,
    pub url: Url,
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
    pub timeout: Option<Duration>,
    pub max_body: Option<usize>,
    /// `None` uses the client's default redirect limit.
    pub follow_redirects: Option<usize>,
    auth: Option<(String, String)>,
}

impl HttpRequest {
    /// Start building a request for an arbitrary method and URL string.
    pub fn new(method: &str, url: &str) -> HttpResult<Self> {
        let parsed = Url::parse(url)?;
        Ok(HttpRequest {
            method: method.trim().to_ascii_uppercase(),
            url: parsed,
            headers: Vec::new(),
            body: None,
            timeout: None,
            max_body: None,
            follow_redirects: None,
            auth: None,
        })
    }

    /// Start building a request from an already-parsed [`Url`].
    pub fn from_url(method: &str, url: Url) -> Self {
        HttpRequest {
            method: method.trim().to_ascii_uppercase(),
            url,
            headers: Vec::new(),
            body: None,
            timeout: None,
            max_body: None,
            follow_redirects: None,
            auth: None,
        }
    }

    pub fn get(url: &str) -> HttpResult<Self> {
        Self::new("GET", url)
    }

    pub fn head(url: &str) -> HttpResult<Self> {
        Self::new("HEAD", url)
    }

    pub fn delete(url: &str) -> HttpResult<Self> {
        Self::new("DELETE", url)
    }

    pub fn post(url: &str, body: impl Into<Vec<u8>>) -> HttpResult<Self> {
        Ok(Self::new("POST", url)?.body(body))
    }

    pub fn put(url: &str, body: impl Into<Vec<u8>>) -> HttpResult<Self> {
        Ok(Self::new("PUT", url)?.body(body))
    }

    /// Add a header (case-insensitive duplicates are preserved).
    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_string(), value.to_string()));
        self
    }

    /// Set or replace a header by case-insensitive name.
    pub fn set_header(mut self, name: &str, value: &str) -> Self {
        self.headers
            .retain(|(k, _)| !k.eq_ignore_ascii_case(name));
        self.headers.push((name.to_string(), value.to_string()));
        self
    }

    /// Attach a request body.
    pub fn body(mut self, body: impl Into<Vec<u8>>) -> Self {
        self.body = Some(body.into());
        self
    }

    /// Per-request timeout (connect, read and write).
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    /// Per-request response body cap.
    pub fn max_body(mut self, max: usize) -> Self {
        self.max_body = Some(max);
        self
    }

    /// Maximum number of redirects to follow (0 disables following).
    pub fn follow_redirects(mut self, max: usize) -> Self {
        self.follow_redirects = Some(max);
        self
    }

    /// Add an `Authorization: Basic ...` header from credentials.
    pub fn basic_auth(mut self, username: &str, password: &str) -> Self {
        self.auth = Some((username.to_string(), password.to_string()));
        self
    }

    /// Execute this request with a fresh [`HttpClient`] (no persistent jar).
    pub fn send(&self) -> HttpResult<HttpResponse> {
        HttpClient::new().send(self)
    }

    /// Serialize this request as HTTP/1.1 wire bytes (Host, User-Agent,
    /// Connection and Content-Length filled in automatically).
    pub fn to_wire(&self) -> HttpResult<Vec<u8>> {
        build_wire(self, None, DEFAULT_USER_AGENT)
    }
}

// ---------------------------------------------------------------------------
// Response
// ---------------------------------------------------------------------------

/// A parsed HTTP response, also usable as a server-side response builder.
#[derive(Clone, Debug)]
pub struct HttpResponse {
    pub version: String,
    pub status: u16,
    pub reason: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// Final URL after redirects for client responses.
    pub url: Option<Url>,
    /// Number of redirects that were followed.
    pub redirects: usize,
}

impl HttpResponse {
    /// Build a response with a standard reason phrase.
    pub fn new(status: u16, body: impl Into<Vec<u8>>) -> Self {
        HttpResponse {
            version: "HTTP/1.1".to_string(),
            status,
            reason: reason_phrase(status).to_string(),
            headers: Vec::new(),
            body: body.into(),
            url: None,
            redirects: 0,
        }
    }

    /// Builder-style header add.
    pub fn with_header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_string(), value.to_string()));
        self
    }

    /// First header value with this name (case-insensitive).
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    /// Every value for this header name (case-insensitive).
    pub fn headers_all(&self, name: &str) -> Vec<&str> {
        self.headers
            .iter()
            .filter(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
            .collect()
    }

    /// Body decoded as UTF-8 (lossy).
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }

    pub fn is_redirect(&self) -> bool {
        matches!(self.status, 301 | 302 | 303 | 307 | 308)
    }

    /// Serialize as HTTP/1.1 response bytes, adding `Content-Length` when
    /// neither it nor `Transfer-Encoding` is already present.
    pub fn to_wire(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.body.len() + 128);
        let version = if self.version.is_empty() {
            "HTTP/1.1"
        } else {
            self.version.as_str()
        };
        let reason = if self.reason.is_empty() {
            reason_phrase(self.status)
        } else {
            self.reason.as_str()
        };
        let _ = write!(out, "{version} {} {reason}\r\n", self.status);
        let mut has_length = false;
        let mut has_encoding = false;
        for (name, value) in &self.headers {
            if name.eq_ignore_ascii_case("content-length") {
                has_length = true;
            } else if name.eq_ignore_ascii_case("transfer-encoding") {
                has_encoding = true;
            }
            let _ = write!(out, "{name}: {value}\r\n");
        }
        if !has_length && !has_encoding && self.status != 204 && self.status != 304 {
            let _ = write!(out, "Content-Length: {}\r\n", self.body.len());
        }
        out.extend_from_slice(b"\r\n");
        out.extend_from_slice(&self.body);
        out
    }

    /// Write the serialized response into an arbitrary writer.
    pub fn write_to<W: Write>(&self, writer: &mut W) -> io::Result<usize> {
        let wire = self.to_wire();
        writer.write_all(&wire)?;
        Ok(wire.len())
    }
}

/// Standard reason phrase for a status code.
pub fn reason_phrase(status: u16) -> &'static str {
    match status {
        100 => "Continue",
        101 => "Switching Protocols",
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        204 => "No Content",
        206 => "Partial Content",
        301 => "Moved Permanently",
        302 => "Found",
        303 => "See Other",
        304 => "Not Modified",
        307 => "Temporary Redirect",
        308 => "Permanent Redirect",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        409 => "Conflict",
        410 => "Gone",
        413 => "Payload Too Large",
        414 => "URI Too Long",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        _ => "",
    }
}

// ---------------------------------------------------------------------------
// Cookies
// ---------------------------------------------------------------------------

/// A single stored cookie.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cookie {
    pub name: String,
    pub value: String,
    pub domain: String,
    /// Path prefix used for matching; always starts with `/`.
    pub path: String,
    /// True when the cookie applies only to the exact host that set it.
    pub host_only: bool,
    pub secure: bool,
}

/// In-memory session cookie jar with domain/path matching.
#[derive(Clone, Debug, Default)]
pub struct CookieJar {
    cookies: Vec<Cookie>,
}

impl CookieJar {
    pub fn new() -> Self {
        CookieJar { cookies: Vec::new() }
    }

    pub fn cookies(&self) -> &[Cookie] {
        &self.cookies
    }

    pub fn len(&self) -> usize {
        self.cookies.len()
    }

    pub fn is_empty(&self) -> bool {
        self.cookies.is_empty()
    }

    pub fn clear(&mut self) {
        self.cookies.clear();
    }

    /// Add or replace a cookie (same name, domain and path).
    pub fn insert(&mut self, cookie: Cookie) {
        self.cookies.retain(|c| {
            !(c.name == cookie.name && c.domain == cookie.domain && c.path == cookie.path)
        });
        self.cookies.push(cookie);
    }

    /// Remove a cookie by name, domain and path.
    pub fn remove(&mut self, name: &str, domain: &str, path: &str) {
        self.cookies
            .retain(|c| !(c.name == name && c.domain == domain && c.path == path));
    }

    /// Parse and store every `Set-Cookie` header from a response.
    pub fn store_from_headers(&mut self, url: &Url, headers: &[(String, String)]) {
        for (name, value) in headers {
            if !name.eq_ignore_ascii_case("set-cookie") {
                continue;
            }
            if let Some((cookie, expired)) = parse_set_cookie_details(value, url) {
                if expired {
                    self.remove(&cookie.name, &cookie.domain, &cookie.path);
                } else {
                    self.insert(cookie);
                }
            }
        }
    }

    /// Build the `Cookie` header value applicable to `url`, if any.
    pub fn header_for(&self, url: &Url) -> Option<String> {
        let host = url.host.to_ascii_lowercase();
        let mut parts = Vec::new();
        for cookie in &self.cookies {
            if cookie.secure && url.scheme != "https" {
                continue;
            }
            if !cookie_domain_matches(cookie, &host) {
                continue;
            }
            if !cookie_path_matches(&cookie.path, &url.path) {
                continue;
            }
            parts.push(format!("{}={}", cookie.name, cookie.value));
        }
        if parts.is_empty() {
            None
        } else {
            Some(parts.join("; "))
        }
    }
}

/// Parse one `Set-Cookie` header for `url` (returns `None` when expired).
pub fn parse_set_cookie(header: &str, url: &Url) -> Option<Cookie> {
    match parse_set_cookie_details(header, url) {
        Some((cookie, false)) => Some(cookie),
        _ => None,
    }
}

fn parse_set_cookie_details(header: &str, url: &Url) -> Option<(Cookie, bool)> {
    let mut parts = header.split(';');
    let first = parts.next()?.trim();
    let (name, value) = first.split_once('=')?;
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    let host = url.host.to_ascii_lowercase();
    let mut domain = host.clone();
    let mut host_only = true;
    let mut path = default_cookie_path(&url.path);
    let mut secure = false;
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
            "path" => {
                if val.starts_with('/') {
                    path = val.to_string();
                }
            }
            "domain" => {
                let d = val.trim_start_matches('.').to_ascii_lowercase();
                if !d.is_empty()
                    && (host == d || host.ends_with(&format!(".{d}")))
                {
                    domain = d;
                    host_only = false;
                }
            }
            "max-age" => {
                if let Ok(seconds) = val.parse::<i64>() {
                    if seconds <= 0 {
                        expired = true;
                    }
                }
            }
            "secure" => secure = true,
            _ => {}
        }
    }
    let cookie = Cookie {
        name: name.to_string(),
        value: value.trim().to_string(),
        domain,
        path,
        host_only,
        secure,
    };
    Some((cookie, expired))
}

fn default_cookie_path(path: &str) -> String {
    if !path.starts_with('/') {
        return "/".to_string();
    }
    match path.rfind('/') {
        Some(0) | None => "/".to_string(),
        Some(idx) => path[..idx].to_string(),
    }
}

fn cookie_domain_matches(cookie: &Cookie, host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    if cookie.host_only {
        host == cookie.domain
    } else {
        host == cookie.domain || host.ends_with(&format!(".{}", cookie.domain))
    }
}

fn cookie_path_matches(cookie_path: &str, request_path: &str) -> bool {
    if request_path == cookie_path {
        return true;
    }
    if !request_path.starts_with(cookie_path) {
        return false;
    }
    cookie_path.ends_with('/')
        || request_path.as_bytes().get(cookie_path.len()) == Some(&b'/')
}

// ---------------------------------------------------------------------------
// Client
// ---------------------------------------------------------------------------

/// Blocking HTTP/1.1 client with a persistent cookie jar.
#[derive(Clone, Debug)]
pub struct HttpClient {
    pub timeout: Duration,
    pub max_redirects: usize,
    pub max_body: usize,
    pub user_agent: String,
    pub jar: CookieJar,
}

impl Default for HttpClient {
    fn default() -> Self {
        HttpClient::new()
    }
}

impl HttpClient {
    pub fn new() -> Self {
        HttpClient {
            timeout: DEFAULT_TIMEOUT,
            max_redirects: DEFAULT_MAX_REDIRECTS,
            max_body: DEFAULT_MAX_BODY,
            user_agent: DEFAULT_USER_AGENT.to_string(),
            jar: CookieJar::new(),
        }
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    pub fn with_max_redirects(mut self, max_redirects: usize) -> Self {
        self.max_redirects = max_redirects;
        self
    }

    pub fn with_max_body(mut self, max_body: usize) -> Self {
        self.max_body = max_body;
        self
    }

    pub fn with_user_agent(mut self, user_agent: &str) -> Self {
        self.user_agent = user_agent.to_string();
        self
    }

    pub fn cookies(&self) -> &CookieJar {
        &self.jar
    }

    pub fn cookies_mut(&mut self) -> &mut CookieJar {
        &mut self.jar
    }

    pub fn clear_cookies(&mut self) {
        self.jar.clear();
    }

    /// Send a request, following redirects and updating the cookie jar.
    pub fn send(&mut self, req: &HttpRequest) -> HttpResult<HttpResponse> {
        let max_redirects = req.follow_redirects.unwrap_or(self.max_redirects);
        let mut current = req.clone();
        let mut redirects = 0usize;
        loop {
            let response = self.send_once(&current)?;
            self.jar.store_from_headers(&current.url, &response.headers);
            if response.is_redirect() {
                if let Some(location) = response.header("location").map(|s| s.to_string()) {
                    if redirects >= max_redirects {
                        return Err(HttpError::TooManyRedirects(max_redirects));
                    }
                    let next_url = current.url.join(&location)?;
                    let status = response.status;
                    let mut next = current.clone();
                    if status == 303
                        || ((status == 301 || status == 302)
                            && !next.method.eq_ignore_ascii_case("GET")
                            && !next.method.eq_ignore_ascii_case("HEAD"))
                    {
                        next.method = "GET".to_string();
                        next.body = None;
                        next.headers.retain(|(k, _)| {
                            !k.eq_ignore_ascii_case("content-type")
                                && !k.eq_ignore_ascii_case("content-length")
                        });
                    }
                    let same_origin = current.url.host == next_url.host
                        && current.url.port == next_url.port
                        && current.url.scheme == next_url.scheme;
                    if !same_origin {
                        next.auth = None;
                        next.headers
                            .retain(|(k, _)| !k.eq_ignore_ascii_case("authorization"));
                    }
                    next.url = next_url;
                    current = next;
                    redirects += 1;
                    continue;
                }
            }
            let mut final_response = response;
            final_response.url = Some(current.url);
            final_response.redirects = redirects;
            return Ok(final_response);
        }
    }

    /// Convenience GET.
    pub fn get(&mut self, url: &str) -> HttpResult<HttpResponse> {
        self.send(&HttpRequest::get(url)?)
    }

    /// Convenience POST.
    pub fn post(&mut self, url: &str, body: impl Into<Vec<u8>>) -> HttpResult<HttpResponse> {
        self.send(&HttpRequest::post(url, body)?)
    }

    fn send_once(&self, req: &HttpRequest) -> HttpResult<HttpResponse> {
        let timeout = req.timeout.unwrap_or(self.timeout);
        let max_body = req.max_body.unwrap_or(self.max_body);
        let wire = build_wire(req, Some(&self.jar), &self.user_agent)?;
        let mut stream = connect(&req.url.host, req.url.port, timeout)?;
        let _ = stream.set_nodelay(true);
        stream
            .set_read_timeout(Some(timeout))
            .map_err(|e| map_io(e, "set read timeout"))?;
        stream
            .set_write_timeout(Some(timeout))
            .map_err(|e| map_io(e, "set write timeout"))?;
        stream
            .write_all(&wire)
            .map_err(|e| map_io(e, "write request"))?;
        stream.flush().map_err(|e| map_io(e, "flush request"))?;
        let mut reader = BufReader::new(stream);
        read_response(&mut reader, &req.method, max_body)
    }
}

fn connect(host: &str, port: u16, timeout: Duration) -> HttpResult<TcpStream> {
    let addrs: Vec<SocketAddr> = (host, port)
        .to_socket_addrs()
        .map_err(|e| map_io(e, "resolve host"))?
        .collect();
    if addrs.is_empty() {
        return Err(HttpError::Protocol(format!(
            "host {host} resolved to no addresses"
        )));
    }
    let mut last_err: Option<io::Error> = None;
    for addr in addrs {
        match TcpStream::connect_timeout(&addr, timeout) {
            Ok(stream) => return Ok(stream),
            Err(err) => last_err = Some(err),
        }
    }
    Err(map_io(last_err.unwrap(), "connect"))
}

fn is_token_char(b: u8) -> bool {
    b.is_ascii_alphanumeric()
        || matches!(
            b,
            b'!' | b'#'
                | b'$'
                | b'%'
                | b'&'
                | b'\''
                | b'*'
                | b'+'
                | b'-'
                | b'.'
                | b'^'
                | b'_'
                | b'`'
                | b'|'
                | b'~'
        )
}

fn validate_header(name: &str, value: &str) -> HttpResult<()> {
    if name.is_empty() || !name.bytes().all(is_token_char) {
        return Err(HttpError::Protocol(format!("invalid header name: {name:?}")));
    }
    if value.bytes().any(|b| b == b'\r' || b == b'\n') {
        return Err(HttpError::Protocol(format!(
            "header {name} contains a line break"
        )));
    }
    Ok(())
}

fn build_wire(
    req: &HttpRequest,
    jar: Option<&CookieJar>,
    default_user_agent: &str,
) -> HttpResult<Vec<u8>> {
    let method = req.method.trim();
    if method.is_empty() || !method.bytes().all(is_token_char) {
        return Err(HttpError::Protocol(format!(
            "invalid method: {:?}",
            req.method
        )));
    }
    let mut headers: Vec<(String, String)> = Vec::new();
    let mut has_host = false;
    let mut has_user_agent = false;
    let mut has_accept = false;
    let mut has_connection = false;
    let mut has_cookie = false;
    for (name, value) in &req.headers {
        validate_header(name, value)?;
        if name.eq_ignore_ascii_case("content-length") {
            continue;
        }
        if name.eq_ignore_ascii_case("host") {
            has_host = true;
        } else if name.eq_ignore_ascii_case("user-agent") {
            has_user_agent = true;
        } else if name.eq_ignore_ascii_case("accept") {
            has_accept = true;
        } else if name.eq_ignore_ascii_case("connection") {
            has_connection = true;
        } else if name.eq_ignore_ascii_case("cookie") {
            has_cookie = true;
        }
        headers.push((name.clone(), value.clone()));
    }
    if let Some((user, pass)) = &req.auth {
        headers.retain(|(k, _)| !k.eq_ignore_ascii_case("authorization"));
        headers.push(("Authorization".to_string(), basic_auth_value(user, pass)));
    }
    if !has_host {
        headers.insert(0, ("Host".to_string(), req.url.host_header()));
    }
    if !has_user_agent {
        headers.push(("User-Agent".to_string(), default_user_agent.to_string()));
    }
    if !has_accept {
        headers.push(("Accept".to_string(), "*/*".to_string()));
    }
    if !has_connection {
        headers.push(("Connection".to_string(), "close".to_string()));
    }
    if !has_cookie {
        if let Some(jar) = jar {
            if let Some(cookie_header) = jar.header_for(&req.url) {
                headers.push(("Cookie".to_string(), cookie_header));
            }
        }
    }
    let method_has_body = matches!(
        method.to_ascii_uppercase().as_str(),
        "POST" | "PUT" | "PATCH"
    );
    if let Some(body) = &req.body {
        headers.push(("Content-Length".to_string(), body.len().to_string()));
    } else if method_has_body {
        headers.push(("Content-Length".to_string(), "0".to_string()));
    }
    let mut wire = Vec::with_capacity(256);
    let _ = write!(wire, "{method} {} HTTP/1.1\r\n", req.url.path_and_query());
    for (name, value) in &headers {
        let _ = write!(wire, "{name}: {value}\r\n");
    }
    wire.extend_from_slice(b"\r\n");
    if let Some(body) = &req.body {
        wire.extend_from_slice(body);
    }
    Ok(wire)
}

// ---------------------------------------------------------------------------
// Response parsing
// ---------------------------------------------------------------------------

fn trim_line(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes)
        .trim_end_matches(['\r', '\n'])
        .to_string()
}

fn read_line_bytes<R: BufRead>(reader: &mut R, limit: usize) -> HttpResult<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let (take, found) = {
            let buf = reader.fill_buf().map_err(|e| map_io(e, "read response"))?;
            if buf.is_empty() {
                return Ok(out);
            }
            if let Some(pos) = buf.iter().position(|&b| b == b'\n') {
                let take = pos + 1;
                if out.len() + take > limit {
                    return Err(HttpError::Protocol("response line too long".to_string()));
                }
                out.extend_from_slice(&buf[..take]);
                (take, true)
            } else {
                let take = buf.len();
                if out.len() + take > limit {
                    return Err(HttpError::Protocol("response line too long".to_string()));
                }
                out.extend_from_slice(buf);
                (take, false)
            }
        };
        reader.consume(take);
        if found {
            return Ok(out);
        }
    }
}

fn parse_status_line(line: &str) -> HttpResult<(String, u16, String)> {
    let mut parts = line.splitn(3, ' ');
    let version = parts
        .next()
        .filter(|v| !v.is_empty())
        .ok_or_else(|| HttpError::Protocol(format!("bad status line: {line:?}")))?
        .to_string();
    if !version.starts_with("HTTP/") {
        return Err(HttpError::Protocol(format!("bad status line: {line:?}")));
    }
    let status_text = parts
        .next()
        .ok_or_else(|| HttpError::Protocol(format!("bad status line: {line:?}")))?;
    let status: u16 = status_text
        .parse()
        .map_err(|_| HttpError::Protocol(format!("bad status code: {status_text:?}")))?;
    if !(100..=999).contains(&status) {
        return Err(HttpError::Protocol(format!("bad status code: {status}")));
    }
    let reason = parts.next().unwrap_or("").to_string();
    Ok((version, status, reason))
}

fn read_headers(reader: &mut BufReader<TcpStream>) -> HttpResult<Vec<(String, String)>> {
    let mut headers = Vec::new();
    let mut total = 0usize;
    loop {
        let line = read_line_bytes(reader, MAX_LINE_BYTES)?;
        if line.is_empty() {
            return Err(HttpError::Protocol(
                "connection closed while reading headers".to_string(),
            ));
        }
        total += line.len();
        if total > MAX_HEAD_BYTES {
            return Err(HttpError::Protocol("response headers too large".to_string()));
        }
        let text = trim_line(&line);
        if text.is_empty() {
            return Ok(headers);
        }
        let (name, value) = text
            .split_once(':')
            .ok_or_else(|| HttpError::Protocol(format!("bad header line: {text:?}")))?;
        let name = name.trim();
        if name.is_empty() {
            return Err(HttpError::Protocol(format!("empty header name: {text:?}")));
        }
        headers.push((name.to_string(), value.trim().to_string()));
    }
}

fn has_chunked_encoding(headers: &[(String, String)]) -> bool {
    headers
        .iter()
        .filter(|(k, _)| k.eq_ignore_ascii_case("transfer-encoding"))
        .any(|(_, v)| {
            v.split(',')
                .any(|token| token.trim().eq_ignore_ascii_case("chunked"))
        })
}

fn content_length(headers: &[(String, String)]) -> HttpResult<Option<usize>> {
    let mut found: Option<usize> = None;
    for (name, value) in headers {
        if !name.eq_ignore_ascii_case("content-length") {
            continue;
        }
        let parsed: usize = value
            .trim()
            .parse()
            .map_err(|_| HttpError::Protocol(format!("invalid Content-Length: {value:?}")))?;
        if let Some(prev) = found {
            if prev != parsed {
                return Err(HttpError::Protocol(
                    "conflicting Content-Length headers".to_string(),
                ));
            }
        }
        found = Some(parsed);
    }
    Ok(found)
}

fn read_exact_mapped<R: Read>(reader: &mut R, buf: &mut [u8], what: &str) -> HttpResult<()> {
    match reader.read_exact(buf) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::UnexpectedEof => Err(HttpError::Protocol(format!(
            "truncated response body while reading {what}"
        ))),
        Err(err) => Err(map_io(err, what)),
    }
}

fn read_chunked_body(
    reader: &mut BufReader<TcpStream>,
    max_body: usize,
) -> HttpResult<Vec<u8>> {
    let mut body = Vec::new();
    loop {
        let line = read_line_bytes(reader, MAX_LINE_BYTES)?;
        if line.is_empty() {
            return Err(HttpError::Protocol(
                "connection closed before chunk size".to_string(),
            ));
        }
        let text = trim_line(&line);
        let size_part = text.split(';').next().unwrap_or("").trim();
        if size_part.is_empty() {
            return Err(HttpError::Protocol(format!("bad chunk size line: {text:?}")));
        }
        let size = usize::from_str_radix(size_part, 16)
            .map_err(|_| HttpError::Protocol(format!("bad chunk size: {size_part:?}")))?;
        if size == 0 {
            // Consume optional trailer headers until the blank line.
            loop {
                let trailer = read_line_bytes(reader, MAX_LINE_BYTES)?;
                if trailer.is_empty() {
                    return Err(HttpError::Protocol(
                        "connection closed inside chunked trailers".to_string(),
                    ));
                }
                let trailer_text = trim_line(&trailer);
                if trailer_text.is_empty() {
                    break;
                }
            }
            break;
        }
        if body.len().saturating_add(size) > max_body {
            return Err(HttpError::BodyTooLarge(max_body));
        }
        let start = body.len();
        body.resize(start + size, 0);
        read_exact_mapped(reader, &mut body[start..], "chunk data")?;
        let ending = read_line_bytes(reader, 8)?;
        let ending_text = trim_line(&ending);
        if !ending_text.is_empty() {
            return Err(HttpError::Protocol(
                "missing CRLF after chunk data".to_string(),
            ));
        }
    }
    Ok(body)
}

fn read_body_to_eof(reader: &mut BufReader<TcpStream>, max_body: usize) -> HttpResult<Vec<u8>> {
    let mut body = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| map_io(e, "read response body"))?;
        if n == 0 {
            break;
        }
        if body.len() + n > max_body {
            return Err(HttpError::BodyTooLarge(max_body));
        }
        body.extend_from_slice(&buf[..n]);
    }
    Ok(body)
}

fn read_response(
    reader: &mut BufReader<TcpStream>,
    method: &str,
    max_body: usize,
) -> HttpResult<HttpResponse> {
    loop {
        let line = read_line_bytes(reader, MAX_LINE_BYTES)?;
        if line.is_empty() {
            return Err(HttpError::Protocol(
                "connection closed before status line".to_string(),
            ));
        }
        let text = trim_line(&line);
        if text.is_empty() {
            continue;
        }
        let (version, status, reason) = parse_status_line(&text)?;
        let headers = read_headers(reader)?;
        if (100..200).contains(&status) && status != 101 {
            // Interim response (e.g. 100 Continue); read the real one next.
            continue;
        }
        let no_body = method.eq_ignore_ascii_case("HEAD")
            || status == 204
            || status == 304
            || status == 101
            || (100..200).contains(&status);
        let body = if no_body {
            Vec::new()
        } else if has_chunked_encoding(&headers) {
            read_chunked_body(reader, max_body)?
        } else if let Some(length) = content_length(&headers)? {
            if length > max_body {
                return Err(HttpError::BodyTooLarge(max_body));
            }
            let mut body = vec![0u8; length];
            if length > 0 {
                read_exact_mapped(reader, &mut body, "content-length body")?;
            }
            body
        } else {
            read_body_to_eof(reader, max_body)?
        };
        return Ok(HttpResponse {
            version,
            status,
            reason,
            headers,
            body,
            url: None,
            redirects: 0,
        });
    }
}

// ---------------------------------------------------------------------------
// Server-side request head parsing
// ---------------------------------------------------------------------------

/// Parse only the request line and headers from a raw stream (server helper).
///
/// The body is left unread in `reader`; callers that care can read
/// `Content-Length` bytes from the same reader. Returns `Ok(None)` on clean
/// EOF before any bytes of a request line.
pub fn read_request_head<R: BufRead>(
    reader: &mut R,
    limit: usize,
) -> HttpResult<Option<(String, String, String, Vec<(String, String)>)>> {
    let limit = if limit == 0 { MAX_HEAD_BYTES } else { limit };
    let mut total = 0usize;
    let first = loop {
        let line = read_line_bytes(reader, MAX_LINE_BYTES)?;
        if line.is_empty() {
            return Ok(None);
        }
        let text = trim_line(&line);
        if text.is_empty() {
            continue;
        }
        break text;
    };
    total += first.len();
    let mut parts = first.split_whitespace();
    let method = parts
        .next()
        .ok_or_else(|| HttpError::Protocol(format!("bad request line: {first:?}")))?
        .to_string();
    let target = parts
        .next()
        .ok_or_else(|| HttpError::Protocol(format!("bad request line: {first:?}")))?
        .to_string();
    let version = parts
        .next()
        .ok_or_else(|| HttpError::Protocol(format!("bad request line: {first:?}")))?
        .to_string();
    let mut headers = Vec::new();
    loop {
        let line = read_line_bytes(reader, MAX_LINE_BYTES)?;
        if line.is_empty() {
            return Err(HttpError::Protocol(
                "connection closed while reading request headers".to_string(),
            ));
        }
        total += line.len();
        if total > limit {
            return Err(HttpError::Protocol("request headers too large".to_string()));
        }
        let text = trim_line(&line);
        if text.is_empty() {
            break;
        }
        let (name, value) = text
            .split_once(':')
            .ok_or_else(|| HttpError::Protocol(format!("bad header line: {text:?}")))?;
        headers.push((name.trim().to_string(), value.trim().to_string()));
    }
    Ok(Some((method, target, version, headers)))
}
