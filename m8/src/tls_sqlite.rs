// SPDX-License-Identifier: GPL-3.0-or-later
//! Real TLS 1.3 networking and SQLite host support for M8.
//!
//! Two independent host facilities live in this module:
//!
//! * **TLS 1.3 / HTTPS** – [`TlsConfig`], [`TlsStream`] and [`HttpsClient`] are a
//!   synchronous TLS 1.3-only client built on `rustls` (ring crypto provider)
//!   over a `std::net::TcpStream`, with trust anchors from `webpki-roots` by
//!   default (or an explicit DER root list for tests/private CAs). The HTTP/1.1
//!   framing mirrors the M7 `net_http` client (`Content-Length`, chunked
//!   transfer decoding, redirects, `Connection: close`).
//! * **SQLite** – [`SqliteConnection`], [`SqliteStatement`], [`SqliteTransaction`]
//!   are a safe wrapper around `rusqlite` (bundled SQLite compiled from source,
//!   so no system library is required on Windows or Linux). [`SqliteHle`] is the
//!   Android `libsqlite.so` HLE facade: it interprets the C ABI `sqlite3_*`
//!   symbols against guest memory so native Android code can run real SQL
//!   against the host engine.
//!
//! Nothing here fabricates success: connection, handshake, protocol and SQL
//! failures are returned as errors, and the HLE facade returns real SQLite
//! result codes.
//!
//! ## Dependencies
//!
//! `rustls` (0.23, `ring` + `std`, no default features), `webpki-roots` (0.26),
//! `rusqlite` (0.32, `bundled`). `rustls-pemfile` is a dev-dependency for tests.

#![allow(dead_code)]

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream, ToSocketAddrs};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use rustls::pki_types::{CertificateDer, ServerName};
use rustls::{ClientConfig, ClientConnection, ProtocolVersion, RootCertStore, StreamOwned};

// ===========================================================================
// TLS 1.3 client
// ===========================================================================

/// Default connect/read/write timeout for TLS clients.
pub const DEFAULT_TLS_TIMEOUT: Duration = Duration::from_secs(15);
/// Default maximum response body accepted by [`HttpsClient`].
pub const DEFAULT_MAX_RESPONSE_BYTES: usize = 16 * 1024 * 1024;
/// Default redirect limit for [`HttpsClient`].
pub const DEFAULT_MAX_REDIRECTS: usize = 5;
/// Default `User-Agent` sent by [`HttpsClient`].
pub const DEFAULT_HTTPS_USER_AGENT: &str = "minidex/0.1 (tls1.3)";

const MAX_HEAD_BYTES: usize = 128 * 1024;
const MAX_LINE_BYTES: usize = 32 * 1024;

/// Errors produced by the TLS/HTTPS layer.
#[derive(Debug)]
pub enum TlsError {
    /// Underlying socket or rustls I/O error (includes handshake and certificate failures).
    Io(io::Error),
    /// Host name resolution failed or yielded no addresses.
    Dns(String),
    /// The host is not a valid DNS name or IP address for TLS SNI/verification.
    InvalidDnsName(String),
    /// A TLS protocol error (configuration or handshake state).
    Protocol(String),
    /// A URL could not be parsed.
    InvalidUrl(String),
    /// The URL scheme is not supported (this client speaks `https://` only).
    UnsupportedScheme(String),
    /// The HTTP response was malformed.
    Http(String),
    /// The response body exceeded the configured maximum.
    ResponseTooLarge(usize),
    /// The redirect chain exceeded the configured limit.
    TooManyRedirects(usize),
}

impl fmt::Display for TlsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TlsError::Io(e) => write!(f, "tls io error: {e}"),
            TlsError::Dns(m) => write!(f, "dns error: {m}"),
            TlsError::InvalidDnsName(h) => write!(f, "invalid TLS server name: {h}"),
            TlsError::Protocol(m) => write!(f, "tls protocol error: {m}"),
            TlsError::InvalidUrl(u) => write!(f, "invalid https url: {u}"),
            TlsError::UnsupportedScheme(m) => write!(f, "unsupported url scheme: {m}"),
            TlsError::Http(m) => write!(f, "http protocol error: {m}"),
            TlsError::ResponseTooLarge(n) => write!(f, "response body exceeds limit ({n} bytes)"),
            TlsError::TooManyRedirects(n) => write!(f, "too many redirects ({n})"),
        }
    }
}

impl std::error::Error for TlsError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            TlsError::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<io::Error> for TlsError {
    fn from(e: io::Error) -> Self {
        TlsError::Io(e)
    }
}

/// TLS 1.3-only client configuration (trust anchors + optional ALPN).
#[derive(Clone)]
pub struct TlsConfig {
    inner: Arc<ClientConfig>,
}

impl TlsConfig {
    /// Trust the public web PKI roots bundled in `webpki-roots`.
    pub fn with_webpki_roots() -> Result<Self, TlsError> {
        let store = RootCertStore {
            roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
        };
        Self::from_store(store)
    }

    /// Trust exactly the supplied DER-encoded root certificates.
    pub fn with_der_roots<I, B>(roots: I) -> Result<Self, TlsError>
    where
        I: IntoIterator<Item = B>,
        B: AsRef<[u8]>,
    {
        let mut store = RootCertStore::empty();
        for der in roots {
            store
                .add(CertificateDer::from(der.as_ref().to_vec()))
                .map_err(|e| TlsError::Protocol(format!("invalid root certificate: {e}")))?;
        }
        if store.roots.is_empty() {
            return Err(TlsError::Protocol("no root certificates supplied".into()));
        }
        Self::from_store(store)
    }

    #[allow(deprecated)]
    fn from_store(store: RootCertStore) -> Result<Self, TlsError> {
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let mut config = ClientConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map_err(|e| TlsError::Protocol(e.to_string()))?
            .with_root_certificates(store)
            .with_no_client_auth();
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        Ok(Self {
            inner: Arc::new(config),
        })
    }
}

impl Default for TlsConfig {
    fn default() -> Self {
        Self::with_webpki_roots().expect("bundled webpki roots are valid")
    }
}

/// An established TLS 1.3 connection over TCP.
pub struct TlsStream {
    stream: StreamOwned<ClientConnection, TcpStream>,
    host: String,
}

impl TlsStream {
    fn connect_on_addr(
        addr: SocketAddr,
        server_name: ServerName<'static>,
        config: &TlsConfig,
        timeout: Duration,
    ) -> Result<StreamOwned<ClientConnection, TcpStream>, TlsError> {
        let mut tcp = TcpStream::connect_timeout(&addr, timeout)?;
        let _ = tcp.set_read_timeout(Some(timeout));
        let _ = tcp.set_write_timeout(Some(timeout));
        let _ = tcp.set_nodelay(true);
        let mut conn = ClientConnection::new(config.inner.clone(), server_name)
            .map_err(|e| TlsError::Protocol(e.to_string()))?;
        while conn.is_handshaking() {
            conn.complete_io(&mut tcp)?;
        }
        Ok(StreamOwned::new(conn, tcp))
    }

    /// Connect to `host:port`, completing the TLS 1.3 handshake before returning.
    pub fn connect(host: &str, port: u16, config: &TlsConfig, timeout: Duration) -> Result<Self, TlsError> {
        let server_name = ServerName::try_from(host.to_string())
            .map_err(|_| TlsError::InvalidDnsName(host.to_string()))?;
        let addrs: Vec<SocketAddr> = (host, port)
            .to_socket_addrs()
            .map_err(|e| TlsError::Dns(format!("{host}:{port}: {e}")))?
            .collect();
        if addrs.is_empty() {
            return Err(TlsError::Dns(format!("{host}:{port}: no addresses")));
        }
        let mut last_err: Option<TlsError> = None;
        for addr in addrs {
            match Self::connect_on_addr(addr, server_name.clone(), config, timeout) {
                Ok(stream) => {
                    return Ok(Self {
                        stream,
                        host: host.to_string(),
                    })
                }
                Err(e) => last_err = Some(e),
            }
        }
        Err(last_err.unwrap_or_else(|| TlsError::Dns(format!("{host}:{port}: connect failed"))))
    }

    /// Connect using the default webpki trust anchors and default timeout.
    pub fn connect_default(host: &str, port: u16) -> Result<Self, TlsError> {
        Self::connect(host, port, &TlsConfig::default(), DEFAULT_TLS_TIMEOUT)
    }

    /// Negotiated TLS protocol version (should be `Some(TLSv1_3)`).
    pub fn protocol_version(&self) -> Option<ProtocolVersion> {
        self.stream.conn.protocol_version()
    }

    /// Whether the connection negotiated TLS 1.3.
    pub fn is_tls13(&self) -> bool {
        self.protocol_version() == Some(ProtocolVersion::TLSv1_3)
    }

    /// Negotiated ALPN protocol, if any.
    pub fn alpn_protocol(&self) -> Option<&[u8]> {
        self.stream.conn.alpn_protocol()
    }

    /// Negotiated cipher suite description.
    pub fn cipher_suite(&self) -> Option<&'static str> {
        self.stream
            .conn
            .negotiated_cipher_suite()
            .and_then(|cs| cs.suite().as_str())
    }

    /// Number of DER certificates presented by the peer.
    pub fn peer_certificate_count(&self) -> usize {
        self.stream
            .conn
            .peer_certificates()
            .map(|c| c.len())
            .unwrap_or(0)
    }

    /// Server name used for SNI and certificate verification.
    pub fn host(&self) -> &str {
        &self.host
    }

    /// Send a TLS `close_notify` and shut the socket down.
    pub fn shutdown(&mut self) {
        self.stream.conn.send_close_notify();
        let _ = self.stream.flush();
        let _ = self.stream.sock.shutdown(Shutdown::Both);
    }
}

impl Read for TlsStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.stream.read(buf)
    }
}

impl Write for TlsStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.stream.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.stream.flush()
    }
}

/// Parsed `https://` URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpsUrl {
    pub host: String,
    pub port: u16,
    pub path: String,
}

impl HttpsUrl {
    pub fn parse(input: &str) -> Result<Self, TlsError> {
        let rest = if let Some(r) = input.strip_prefix("https://") {
            r
        } else if input.starts_with("http://") {
            return Err(TlsError::UnsupportedScheme(format!(
                "plain http is not handled by the TLS client: {input}"
            )));
        } else {
            return Err(TlsError::InvalidUrl(input.to_string()));
        };
        let rest = rest.split('#').next().unwrap_or("");
        let (authority, path) = match rest.find(['/', '?']) {
            Some(i) => (&rest[..i], &rest[i..]),
            None => (rest, "/"),
        };
        if authority.is_empty() || authority.contains('@') {
            return Err(TlsError::InvalidUrl(input.to_string()));
        }
        let (host, port) = if let Some(stripped) = authority.strip_prefix('[') {
            let end = stripped
                .find(']')
                .ok_or_else(|| TlsError::InvalidUrl(input.to_string()))?;
            let host = stripped[..end].to_string();
            let after = &stripped[end + 1..];
            let port = if let Some(p) = after.strip_prefix(':') {
                p.parse::<u16>()
                    .map_err(|_| TlsError::InvalidUrl(input.to_string()))?
            } else if after.is_empty() {
                443
            } else {
                return Err(TlsError::InvalidUrl(input.to_string()));
            };
            (host, port)
        } else {
            match authority.rsplit_once(':') {
                Some((h, p)) => (
                    h.to_string(),
                    p.parse::<u16>()
                        .map_err(|_| TlsError::InvalidUrl(input.to_string()))?,
                ),
                None => (authority.to_string(), 443),
            }
        };
        if host.is_empty() {
            return Err(TlsError::InvalidUrl(input.to_string()));
        }
        let path = if path.is_empty() {
            "/".to_string()
        } else if path.starts_with('?') {
            format!("/{path}")
        } else {
            path.to_string()
        };
        Ok(Self { host, port, path })
    }

    /// Value for the HTTP `Host` header (includes a non-default port).
    pub fn host_header(&self) -> String {
        let host = if self.host.contains(':') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        if self.port == 443 {
            host
        } else {
            format!("{host}:{}", self.port)
        }
    }

    fn resolve(&self, location: &str) -> Result<Self, TlsError> {
        if location.starts_with("https://") {
            Self::parse(location)
        } else if location.starts_with("http://") {
            Err(TlsError::UnsupportedScheme(format!(
                "redirect to plain http refused: {location}"
            )))
        } else if let Some(rest) = location.strip_prefix("//") {
            Self::parse(&format!("https://{rest}"))
        } else if location.starts_with('/') {
            Self::parse(&format!("https://{}{location}", self.host_header()))
        } else {
            let base_path = self.path.split('?').next().unwrap_or("/");
            let dir = match base_path.rfind('/') {
                Some(i) => &base_path[..=i],
                None => "/",
            };
            Self::parse(&format!("https://{}{dir}{location}", self.host_header()))
        }
    }
}

/// Parsed HTTPS response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub reason: String,
    pub version: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl HttpResponse {
    /// First header value with this name (case-insensitive).
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    /// All header values with this name (case-insensitive).
    pub fn headers_all(&self, name: &str) -> Vec<&str> {
        self.headers
            .iter()
            .filter(|(n, _)| n.eq_ignore_ascii_case(name))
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
}

/// Synchronous HTTPS/1.1 client over TLS 1.3.
#[derive(Clone)]
pub struct HttpsClient {
    config: TlsConfig,
    timeout: Duration,
    max_body: usize,
    follow_redirects: usize,
    user_agent: String,
}

impl Default for HttpsClient {
    fn default() -> Self {
        Self::new()
    }
}

impl HttpsClient {
    pub fn new() -> Self {
        Self {
            config: TlsConfig::default(),
            timeout: DEFAULT_TLS_TIMEOUT,
            max_body: DEFAULT_MAX_RESPONSE_BYTES,
            follow_redirects: DEFAULT_MAX_REDIRECTS,
            user_agent: DEFAULT_HTTPS_USER_AGENT.to_string(),
        }
    }

    /// Build a client using a custom trust configuration (e.g. private CA).
    pub fn with_config(config: TlsConfig) -> Self {
        Self {
            config,
            ..Self::new()
        }
    }

    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    pub fn max_body(mut self, max: usize) -> Self {
        self.max_body = max;
        self
    }

    pub fn follow_redirects(mut self, max: usize) -> Self {
        self.follow_redirects = max;
        self
    }

    pub fn user_agent(mut self, ua: impl Into<String>) -> Self {
        self.user_agent = ua.into();
        self
    }

    /// HTTPS GET.
    pub fn get(&self, url: &str) -> Result<HttpResponse, TlsError> {
        self.request("GET", url, &[], None)
    }

    /// HTTPS POST with the given content type and body.
    pub fn post(
        &self,
        url: &str,
        content_type: &str,
        body: impl AsRef<[u8]>,
    ) -> Result<HttpResponse, TlsError> {
        self.request_with_headers(
            "POST",
            url,
            &[("Content-Type", content_type)],
            Some(body.as_ref()),
        )
    }

    /// HTTPS request with caller headers.
    pub fn request_with_headers(
        &self,
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: Option<&[u8]>,
    ) -> Result<HttpResponse, TlsError> {
        let mut current = HttpsUrl::parse(url)?;
        let mut method = method.to_ascii_uppercase();
        let mut body = body.map(|b| b.to_vec());
        let mut hops = 0usize;
        loop {
            let mut stream = TlsStream::connect(&current.host, current.port, &self.config, self.timeout)?;
            let response = self.send_once(&mut stream, &method, &current, headers, body.as_deref())?;
            stream.shutdown();
            if response.is_redirect() && self.follow_redirects > 0 {
                if let Some(location) = response.header("location") {
                    if hops >= self.follow_redirects {
                        return Err(TlsError::TooManyRedirects(hops));
                    }
                    current = current.resolve(location)?;
                    if response.status == 303
                        || ((response.status == 301 || response.status == 302) && method != "HEAD")
                    {
                        if method != "HEAD" {
                            method = "GET".to_string();
                            body = None;
                        }
                    }
                    hops += 1;
                    continue;
                }
            }
            return Ok(response);
        }
    }

    /// HTTPS request with no extra headers.
    pub fn request(
        &self,
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: Option<&[u8]>,
    ) -> Result<HttpResponse, TlsError> {
        self.request_with_headers(method, url, headers, body)
    }

    fn send_once(
        &self,
        stream: &mut TlsStream,
        method: &str,
        url: &HttpsUrl,
        headers: &[(&str, &str)],
        body: Option<&[u8]>,
    ) -> Result<HttpResponse, TlsError> {
        let mut request = Vec::with_capacity(256 + body.map(|b| b.len()).unwrap_or(0));
        request.extend_from_slice(
            format!("{method} {} HTTP/1.1\r\n", url.path).as_bytes(),
        );
        let has_header = |name: &str| headers.iter().any(|(n, _)| n.eq_ignore_ascii_case(name));
        if !has_header("host") {
            request.extend_from_slice(format!("Host: {}\r\n", url.host_header()).as_bytes());
        }
        if !has_header("user-agent") {
            request.extend_from_slice(format!("User-Agent: {}\r\n", self.user_agent).as_bytes());
        }
        if !has_header("accept") {
            request.extend_from_slice(b"Accept: */*\r\n");
        }
        if !has_header("connection") {
            request.extend_from_slice(b"Connection: close\r\n");
        }
        for (name, value) in headers {
            request.extend_from_slice(format!("{name}: {value}\r\n").as_bytes());
        }
        if let Some(body) = body {
            if !has_header("content-length") {
                request.extend_from_slice(format!("Content-Length: {}\r\n", body.len()).as_bytes());
            }
        }
        request.extend_from_slice(b"\r\n");
        if let Some(body) = body {
            request.extend_from_slice(body);
        }
        stream.write_all(&request)?;
        stream.flush()?;

        let mut reader = BufReader::new(stream);
        let mut line = Vec::new();
        let mut head_bytes = 0usize;

        let status_line = read_head_line(&mut reader, &mut line, &mut head_bytes)?;
        let status_line = status_line.trim_end_matches(['\r', '\n']).to_string();
        let mut parts = status_line.splitn(3, ' ');
        let version = parts
            .next()
            .ok_or_else(|| TlsError::Http("empty status line".into()))?
            .to_string();
        if !version.starts_with("HTTP/1.") {
            return Err(TlsError::Http(format!("unexpected status line: {status_line}")));
        }
        let status: u16 = parts
            .next()
            .ok_or_else(|| TlsError::Http("missing status code".into()))?
            .parse()
            .map_err(|_| TlsError::Http(format!("invalid status code in: {status_line}")))?;
        let reason = parts.next().unwrap_or("").to_string();

        let mut headers_out: Vec<(String, String)> = Vec::new();
        loop {
            let raw = read_head_line(&mut reader, &mut line, &mut head_bytes)?;
            let raw = raw.trim_end_matches(['\r', '\n']);
            if raw.is_empty() {
                break;
            }
            let (name, value) = raw
                .split_once(':')
                .ok_or_else(|| TlsError::Http(format!("malformed header line: {raw}")))?;
            let name = name.trim();
            if name.is_empty() {
                return Err(TlsError::Http(format!("empty header name in: {raw}")));
            }
            headers_out.push((name.to_string(), value.trim().to_string()));
        }

        let mut response = HttpResponse {
            status,
            reason,
            version,
            headers: headers_out,
            body: Vec::new(),
        };

        let no_body = method.eq_ignore_ascii_case("HEAD") || status == 204 || status == 304;
        if !no_body {
            let chunked = response
                .header("transfer-encoding")
                .map(|v| v.to_ascii_lowercase().split(',').any(|t| t.trim() == "chunked"))
                .unwrap_or(false);
            let mut content_length: Option<usize> = None;
            for value in response.headers_all("content-length") {
                let parsed = value
                    .trim()
                    .parse::<usize>()
                    .map_err(|_| TlsError::Http(format!("invalid Content-Length: {value}")))?;
                if let Some(prev) = content_length {
                    if prev != parsed {
                        return Err(TlsError::Http("conflicting Content-Length headers".into()));
                    }
                }
                content_length = Some(parsed);
            }
            if chunked {
                response.body = read_chunked(&mut reader, self.max_body)?;
            } else if let Some(len) = content_length {
                if len > self.max_body {
                    return Err(TlsError::ResponseTooLarge(len));
                }
                let mut body = vec![0u8; len];
                reader
                    .read_exact(&mut body)
                    .map_err(|e| TlsError::Http(format!("truncated body ({len} expected): {e}")))?;
                response.body = body;
            } else {
                response.body = read_to_end_limited(&mut reader, self.max_body)?;
            }
        }
        Ok(response)
    }
}

fn read_head_line<R: BufRead>(
    reader: &mut R,
    line: &mut Vec<u8>,
    total: &mut usize,
) -> Result<String, TlsError> {
    line.clear();
    let n = reader.read_until(b'\n', line)?;
    if n == 0 {
        return Err(TlsError::Http("unexpected EOF while reading response head".into()));
    }
    *total += n;
    if *total > MAX_HEAD_BYTES || n > MAX_LINE_BYTES {
        return Err(TlsError::Http("response head too large".into()));
    }
    String::from_utf8(std::mem::take(line))
        .map_err(|_| TlsError::Http("non-UTF-8 response head".into()))
}

fn read_to_end_limited<R: Read>(reader: &mut R, max: usize) -> Result<Vec<u8>, TlsError> {
    let mut out = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        if out.len() + n > max {
            return Err(TlsError::ResponseTooLarge(out.len() + n));
        }
        out.extend_from_slice(&buf[..n]);
    }
    Ok(out)
}

fn read_chunked<R: BufRead>(reader: &mut R, max: usize) -> Result<Vec<u8>, TlsError> {
    let mut out = Vec::new();
    let mut line = Vec::new();
    loop {
        line.clear();
        let n = reader.read_until(b'\n', &mut line)?;
        if n == 0 {
            return Err(TlsError::Http("unexpected EOF in chunked body".into()));
        }
        if n > MAX_LINE_BYTES {
            return Err(TlsError::Http("chunk header too long".into()));
        }
        let text = String::from_utf8_lossy(&line);
        let size_part = text.trim_end_matches(['\r', '\n']);
        let hex = size_part.split(';').next().unwrap_or("").trim();
        if hex.is_empty() {
            return Err(TlsError::Http("empty chunk size".into()));
        }
        let size = usize::from_str_radix(hex, 16)
            .map_err(|_| TlsError::Http(format!("invalid chunk size: {hex}")))?;
        if size == 0 {
            loop {
                line.clear();
                let n = reader.read_until(b'\n', &mut line)?;
                if n == 0 {
                    break;
                }
                let trailer = String::from_utf8_lossy(&line);
                if trailer.trim_end_matches(['\r', '\n']).is_empty() {
                    break;
                }
            }
            break;
        }
        if out.len() + size > max {
            return Err(TlsError::ResponseTooLarge(out.len() + size));
        }
        let mut chunk = vec![0u8; size];
        reader
            .read_exact(&mut chunk)
            .map_err(|e| TlsError::Http(format!("truncated chunk: {e}")))?;
        out.extend_from_slice(&chunk);
        let mut crlf = [0u8; 2];
        reader
            .read_exact(&mut crlf)
            .map_err(|e| TlsError::Http(format!("missing chunk terminator: {e}")))?;
        if &crlf != b"\r\n" {
            return Err(TlsError::Http("invalid chunk terminator".into()));
        }
    }
    Ok(out)
}

/// One-shot HTTPS GET using the default client.
pub fn https_get(url: &str) -> Result<HttpResponse, TlsError> {
    HttpsClient::new().get(url)
}

/// One-shot HTTPS POST using the default client.
pub fn https_post(
    url: &str,
    content_type: &str,
    body: impl AsRef<[u8]>,
) -> Result<HttpResponse, TlsError> {
    HttpsClient::new().post(url, content_type, body)
}

// ===========================================================================
// SQLite wrapper (rusqlite, bundled)
// ===========================================================================

pub const SQLITE_OK: i32 = 0;
pub const SQLITE_ERROR: i32 = 1;
pub const SQLITE_BUSY: i32 = 5;
pub const SQLITE_LOCKED: i32 = 6;
pub const SQLITE_NOMEM: i32 = 7;
pub const SQLITE_READONLY: i32 = 8;
pub const SQLITE_IOERR: i32 = 10;
pub const SQLITE_CORRUPT: i32 = 11;
pub const SQLITE_FULL: i32 = 13;
pub const SQLITE_CANTOPEN: i32 = 14;
pub const SQLITE_MISMATCH: i32 = 20;
pub const SQLITE_MISUSE: i32 = 21;
pub const SQLITE_ROW: i32 = 100;
pub const SQLITE_DONE: i32 = 101;
pub const SQLITE_CONSTRAINT: i32 = 19;

/// SQLite column value.
#[derive(Debug, Clone, PartialEq)]
pub enum SqliteValue {
    Null,
    Integer(i64),
    Real(f64),
    Text(String),
    Blob(Vec<u8>),
}

impl SqliteValue {
    pub fn is_null(&self) -> bool {
        matches!(self, SqliteValue::Null)
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            SqliteValue::Integer(i) => Some(*i),
            SqliteValue::Real(f) => Some(*f as i64),
            SqliteValue::Text(s) => s.trim().parse::<i64>().ok().or_else(|| s.trim().parse::<f64>().ok().map(|f| f as i64)),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            SqliteValue::Real(f) => Some(*f),
            SqliteValue::Integer(i) => Some(*i as f64),
            SqliteValue::Text(s) => s.trim().parse::<f64>().ok(),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            SqliteValue::Text(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn as_blob(&self) -> Option<&[u8]> {
        match self {
            SqliteValue::Blob(b) => Some(b.as_slice()),
            _ => None,
        }
    }

    /// SQLite fundamental datatype code (1 INTEGER, 2 FLOAT, 3 TEXT, 4 BLOB, 5 NULL).
    pub fn type_code(&self) -> i32 {
        match self {
            SqliteValue::Integer(_) => 1,
            SqliteValue::Real(_) => 2,
            SqliteValue::Text(_) => 3,
            SqliteValue::Blob(_) => 4,
            SqliteValue::Null => 5,
        }
    }

    /// Text conversion used by `sqlite3_column_text`/`column_bytes`.
    pub fn to_text_bytes(&self) -> Option<Vec<u8>> {
        match self {
            SqliteValue::Text(s) => Some(s.as_bytes().to_vec()),
            SqliteValue::Integer(i) => Some(i.to_string().into_bytes()),
            SqliteValue::Real(f) => Some(format!("{f}").into_bytes()),
            SqliteValue::Blob(b) => Some(b.clone()),
            SqliteValue::Null => None,
        }
    }
}

impl From<i64> for SqliteValue {
    fn from(v: i64) -> Self {
        SqliteValue::Integer(v)
    }
}

impl From<i32> for SqliteValue {
    fn from(v: i32) -> Self {
        SqliteValue::Integer(v as i64)
    }
}

impl From<f64> for SqliteValue {
    fn from(v: f64) -> Self {
        SqliteValue::Real(v)
    }
}

impl From<&str> for SqliteValue {
    fn from(v: &str) -> Self {
        SqliteValue::Text(v.to_string())
    }
}

impl From<String> for SqliteValue {
    fn from(v: String) -> Self {
        SqliteValue::Text(v)
    }
}

impl From<Vec<u8>> for SqliteValue {
    fn from(v: Vec<u8>) -> Self {
        SqliteValue::Blob(v)
    }
}

impl From<&[u8]> for SqliteValue {
    fn from(v: &[u8]) -> Self {
        SqliteValue::Blob(v.to_vec())
    }
}

impl rusqlite::ToSql for SqliteValue {
    fn to_sql(&self) -> rusqlite::Result<rusqlite::types::ToSqlOutput<'_>> {
        use rusqlite::types::{ToSqlOutput, Value, ValueRef};
        Ok(match self {
            SqliteValue::Null => ToSqlOutput::Owned(Value::Null),
            SqliteValue::Integer(i) => ToSqlOutput::Owned(Value::Integer(*i)),
            SqliteValue::Real(f) => ToSqlOutput::Owned(Value::Real(*f)),
            SqliteValue::Text(s) => ToSqlOutput::Borrowed(ValueRef::Text(s.as_bytes())),
            SqliteValue::Blob(b) => ToSqlOutput::Borrowed(ValueRef::Blob(b)),
        })
    }
}

impl rusqlite::types::FromSql for SqliteValue {
    fn column_result(value: rusqlite::types::ValueRef<'_>) -> rusqlite::types::FromSqlResult<Self> {
        use rusqlite::types::ValueRef;
        Ok(match value {
            ValueRef::Null => SqliteValue::Null,
            ValueRef::Integer(i) => SqliteValue::Integer(i),
            ValueRef::Real(f) => SqliteValue::Real(f),
            ValueRef::Text(bytes) => SqliteValue::Text(String::from_utf8_lossy(bytes).into_owned()),
            ValueRef::Blob(bytes) => SqliteValue::Blob(bytes.to_vec()),
        })
    }
}

/// Errors returned by the SQLite wrapper and HLE facade.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SqliteError {
    /// No usable SQLite engine is available on this host.
    Unavailable(String),
    /// Opening the database failed.
    Open(String),
    /// An engine error with its primary SQLite result code.
    Sqlite { code: i32, message: String },
    /// The API was used incorrectly (missing handle, bad index, ...).
    Misuse(String),
}

impl SqliteError {
    pub fn code(&self) -> i32 {
        match self {
            SqliteError::Unavailable(_) => SQLITE_CANTOPEN,
            SqliteError::Open(_) => SQLITE_CANTOPEN,
            SqliteError::Sqlite { code, .. } => *code,
            SqliteError::Misuse(_) => SQLITE_MISUSE,
        }
    }

    pub fn message(&self) -> &str {
        match self {
            SqliteError::Unavailable(m)
            | SqliteError::Open(m)
            | SqliteError::Sqlite { message: m, .. }
            | SqliteError::Misuse(m) => m,
        }
    }

    pub fn is_unavailable(&self) -> bool {
        matches!(self, SqliteError::Unavailable(_))
    }
}

impl fmt::Display for SqliteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SqliteError::Unavailable(m) => write!(f, "sqlite unavailable: {m}"),
            SqliteError::Open(m) => write!(f, "sqlite open failed: {m}"),
            SqliteError::Sqlite { code, message } => write!(f, "sqlite error {code}: {message}"),
            SqliteError::Misuse(m) => write!(f, "sqlite misuse: {m}"),
        }
    }
}

impl std::error::Error for SqliteError {}

fn map_sqlite_error(err: rusqlite::Error) -> SqliteError {
    match err {
        rusqlite::Error::SqliteFailure(ffi_err, msg) => SqliteError::Sqlite {
            code: ffi_err.extended_code & 0xFF,
            message: msg.unwrap_or_else(|| ffi_err.to_string()),
        },
        other => SqliteError::Sqlite {
            code: SQLITE_ERROR,
            message: other.to_string(),
        },
    }
}

/// Bundled SQLite library version string.
pub fn sqlite_version() -> &'static str {
    rusqlite::version()
}

/// Bundled SQLite version as `major * 1_000_000 + minor * 1_000 + patch`.
pub fn sqlite_version_number() -> i32 {
    let mut nums = sqlite_version()
        .split('.')
        .map(|p| p.trim_matches(|c: char| !c.is_ascii_digit()).parse::<i32>().unwrap_or(0));
    let major = nums.next().unwrap_or(0);
    let minor = nums.next().unwrap_or(0);
    let patch = nums.next().unwrap_or(0);
    major * 1_000_000 + minor * 1_000 + patch
}

/// A row returned by a query, with its column names.
#[derive(Debug, Clone, PartialEq)]
pub struct SqliteRow {
    columns: Arc<[String]>,
    values: Vec<SqliteValue>,
}

impl SqliteRow {
    pub fn len(&self) -> usize {
        self.values.len()
    }

    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    pub fn column_names(&self) -> &[String] {
        &self.columns
    }

    /// Value at a zero-based column index.
    pub fn column(&self, index: usize) -> Option<&SqliteValue> {
        self.values.get(index)
    }

    /// Value at a zero-based column index (alias of [`SqliteRow::column`]).
    pub fn get(&self, index: usize) -> Option<&SqliteValue> {
        self.column(index)
    }

    /// Value by column name (case-insensitive, first match).
    pub fn column_by_name(&self, name: &str) -> Option<&SqliteValue> {
        let idx = self
            .columns
            .iter()
            .position(|c| c.eq_ignore_ascii_case(name))?;
        self.values.get(idx)
    }

    pub fn values(&self) -> &[SqliteValue] {
        &self.values
    }

    pub fn into_values(self) -> Vec<SqliteValue> {
        self.values
    }
}

/// Fully materialized query result.
#[derive(Debug, Clone, PartialEq)]
pub struct SqliteResultSet {
    columns: Arc<[String]>,
    rows: Vec<SqliteRow>,
}

impl SqliteResultSet {
    pub fn column_names(&self) -> &[String] {
        &self.columns
    }

    pub fn column_count(&self) -> usize {
        self.columns.len()
    }

    pub fn rows(&self) -> &[SqliteRow] {
        &self.rows
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    pub fn row(&self, index: usize) -> Option<&SqliteRow> {
        self.rows.get(index)
    }

    /// Value at `(row, column)` (zero-based).
    pub fn column(&self, row: usize, column: usize) -> Option<&SqliteValue> {
        self.rows.get(row)?.column(column)
    }

    pub fn into_rows(self) -> Vec<SqliteRow> {
        self.rows
    }
}

fn bind_all(stmt: &mut rusqlite::Statement<'_>, params: &[SqliteValue]) -> Result<(), SqliteError> {
    for (i, value) in params.iter().enumerate() {
        stmt.raw_bind_parameter(i + 1, value.clone())
            .map_err(map_sqlite_error)?;
    }
    Ok(())
}

fn collect_rows(stmt: &mut rusqlite::Statement<'_>) -> Result<SqliteResultSet, SqliteError> {
    let columns: Arc<[String]> = stmt
        .column_names()
        .iter()
        .map(|s| s.to_string())
        .collect::<Vec<_>>()
        .into();
    let count = columns.len();
    let mut rows = Vec::new();
    let mut cursor = stmt.raw_query();
    while let Some(row) = cursor.next().map_err(map_sqlite_error)? {
        let mut values = Vec::with_capacity(count);
        for i in 0..count {
            values.push(row.get::<usize, SqliteValue>(i).map_err(map_sqlite_error)?);
        }
        rows.push(SqliteRow {
            columns: columns.clone(),
            values,
        });
    }
    Ok(SqliteResultSet { columns, rows })
}

fn conn_execute(
    conn: &rusqlite::Connection,
    sql: &str,
    params: &[SqliteValue],
) -> Result<usize, SqliteError> {
    let mut stmt = conn.prepare(sql).map_err(map_sqlite_error)?;
    bind_all(&mut stmt, params)?;
    stmt.raw_execute().map_err(map_sqlite_error)
}

fn conn_query(
    conn: &rusqlite::Connection,
    sql: &str,
    params: &[SqliteValue],
) -> Result<SqliteResultSet, SqliteError> {
    let mut stmt = conn.prepare(sql).map_err(map_sqlite_error)?;
    bind_all(&mut stmt, params)?;
    collect_rows(&mut stmt)
}

/// A prepared statement with explicit binding and row access.
pub struct SqliteStatement<'c> {
    stmt: rusqlite::Statement<'c>,
}

impl<'c> SqliteStatement<'c> {
    /// Bind a value to a 1-based SQL parameter index.
    pub fn bind(&mut self, index: usize, value: impl Into<SqliteValue>) -> Result<(), SqliteError> {
        if index == 0 {
            return Err(SqliteError::Misuse("SQLite parameter indexes are 1-based".into()));
        }
        self.stmt
            .raw_bind_parameter(index, value.into())
            .map_err(map_sqlite_error)
    }

    /// Bind a list of values starting at parameter 1.
    pub fn bind_all(&mut self, params: &[SqliteValue]) -> Result<(), SqliteError> {
        bind_all(&mut self.stmt, params)
    }

    pub fn clear_bindings(&mut self) {
        self.stmt.clear_bindings();
    }

    pub fn parameter_count(&self) -> usize {
        self.stmt.parameter_count()
    }

    pub fn column_count(&self) -> usize {
        self.stmt.column_count()
    }

    pub fn column_names(&self) -> Vec<String> {
        self.stmt
            .column_names()
            .iter()
            .map(|s| s.to_string())
            .collect()
    }

    /// Run a query statement and return a streaming row cursor.
    pub fn query(&mut self) -> Result<SqliteRows<'_>, SqliteError> {
        let columns: Arc<[String]> = self
            .stmt
            .column_names()
            .iter()
            .map(|s| s.to_string())
            .collect::<Vec<_>>()
            .into();
        let rows = self.stmt.raw_query();
        Ok(SqliteRows { rows, columns })
    }

    /// Run a non-row statement; returns the number of changed rows.
    pub fn execute(&mut self) -> Result<usize, SqliteError> {
        self.stmt.raw_execute().map_err(map_sqlite_error)
    }
}

/// Streaming rows borrowed from a [`SqliteStatement`].
pub struct SqliteRows<'s> {
    rows: rusqlite::Rows<'s>,
    columns: Arc<[String]>,
}

impl<'s> SqliteRows<'s> {
    pub fn column_names(&self) -> &[String] {
        &self.columns
    }

    pub fn column_count(&self) -> usize {
        self.columns.len()
    }

    /// Fetch the next row, materialized.
    pub fn next(&mut self) -> Result<Option<SqliteRow>, SqliteError> {
        let row = match self.rows.next().map_err(map_sqlite_error)? {
            Some(row) => row,
            None => return Ok(None),
        };
        let mut values = Vec::with_capacity(self.columns.len());
        for i in 0..self.columns.len() {
            values.push(row.get::<usize, SqliteValue>(i).map_err(map_sqlite_error)?);
        }
        Ok(Some(SqliteRow {
            columns: self.columns.clone(),
            values,
        }))
    }
}

/// A SQLite transaction; rolls back on drop unless committed.
pub struct SqliteTransaction<'c> {
    tx: rusqlite::Transaction<'c>,
}

impl<'c> SqliteTransaction<'c> {
    pub fn exec(&self, sql: &str) -> Result<(), SqliteError> {
        self.tx.execute_batch(sql).map_err(map_sqlite_error)
    }

    pub fn execute(&self, sql: &str, params: &[SqliteValue]) -> Result<usize, SqliteError> {
        conn_execute(&self.tx, sql, params)
    }

    pub fn query(&self, sql: &str, params: &[SqliteValue]) -> Result<SqliteResultSet, SqliteError> {
        conn_query(&self.tx, sql, params)
    }

    pub fn prepare(&self, sql: &str) -> Result<SqliteStatement<'_>, SqliteError> {
        Ok(SqliteStatement {
            stmt: self.tx.prepare(sql).map_err(map_sqlite_error)?,
        })
    }

    pub fn commit(self) -> Result<(), SqliteError> {
        self.tx.commit().map_err(map_sqlite_error)
    }

    pub fn rollback(self) -> Result<(), SqliteError> {
        self.tx.rollback().map_err(map_sqlite_error)
    }
}

/// A SQLite database connection (bundled engine).
pub struct SqliteConnection {
    conn: rusqlite::Connection,
}

impl SqliteConnection {
    fn open_with(path: &Path, flags: rusqlite::OpenFlags) -> Result<Self, SqliteError> {
        rusqlite::Connection::open_with_flags(path, flags)
            .map(|conn| Self { conn })
            .map_err(|e| match e {
                rusqlite::Error::SqliteFailure(_, _) => map_sqlite_error(e),
                other => SqliteError::Open(other.to_string()),
            })
    }

    /// Open (creating if needed) a database for read/write.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, SqliteError> {
        Self::open_with(
            path.as_ref(),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE
                | rusqlite::OpenFlags::SQLITE_OPEN_CREATE
                | rusqlite::OpenFlags::SQLITE_OPEN_URI,
        )
    }

    /// Open an existing database read-only.
    pub fn open_read_only(path: impl AsRef<Path>) -> Result<Self, SqliteError> {
        Self::open_with(
            path.as_ref(),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_URI,
        )
    }

    /// Open a private in-memory database.
    pub fn open_in_memory() -> Result<Self, SqliteError> {
        rusqlite::Connection::open_in_memory()
            .map(|conn| Self { conn })
            .map_err(map_sqlite_error)
    }

    /// Close the connection, reporting any error.
    pub fn close(self) -> Result<(), SqliteError> {
        self.conn
            .close()
            .map_err(|(_, e)| map_sqlite_error(e))
    }

    /// Execute a SQL batch (multiple statements allowed).
    pub fn exec(&self, sql: &str) -> Result<(), SqliteError> {
        self.conn.execute_batch(sql).map_err(map_sqlite_error)
    }

    /// Execute a single statement with bound parameters; returns changed rows.
    pub fn execute(&self, sql: &str, params: &[SqliteValue]) -> Result<usize, SqliteError> {
        conn_execute(&self.conn, sql, params)
    }

    /// Prepare a statement for explicit bind/query/execute.
    pub fn prepare(&self, sql: &str) -> Result<SqliteStatement<'_>, SqliteError> {
        Ok(SqliteStatement {
            stmt: self.conn.prepare(sql).map_err(map_sqlite_error)?,
        })
    }

    /// Run a query and return all rows.
    pub fn query(&self, sql: &str, params: &[SqliteValue]) -> Result<SqliteResultSet, SqliteError> {
        conn_query(&self.conn, sql, params)
    }

    /// Run a query expected to return at most one row.
    pub fn query_row(
        &self,
        sql: &str,
        params: &[SqliteValue],
    ) -> Result<Option<SqliteRow>, SqliteError> {
        let mut result = self.query(sql, params)?;
        if result.rows.is_empty() {
            Ok(None)
        } else {
            Ok(Some(result.rows.remove(0)))
        }
    }

    /// Start a deferred transaction.
    pub fn transaction(&mut self) -> Result<SqliteTransaction<'_>, SqliteError> {
        let tx = self.conn.transaction().map_err(map_sqlite_error)?;
        Ok(SqliteTransaction { tx })
    }

    /// Start a transaction with an explicit behavior (`BEGIN IMMEDIATE`, ...).
    pub fn transaction_with_behavior(
        &mut self,
        behavior: rusqlite::TransactionBehavior,
    ) -> Result<SqliteTransaction<'_>, SqliteError> {
        let tx = self
            .conn
            .transaction_with_behavior(behavior)
            .map_err(map_sqlite_error)?;
        Ok(SqliteTransaction { tx })
    }

    pub fn last_insert_rowid(&self) -> i64 {
        self.conn.last_insert_rowid()
    }

    pub fn changes(&self) -> u64 {
        self.conn.changes()
    }

    pub fn is_autocommit(&self) -> bool {
        self.conn.is_autocommit()
    }

    pub fn busy_timeout(&self, timeout: Duration) -> Result<(), SqliteError> {
        self.conn.busy_timeout(timeout).map_err(map_sqlite_error)
    }
}

// ===========================================================================
// Android libsqlite.so HLE facade
// ===========================================================================

/// Symbols served by [`SqliteHle`]. `hle_thunks` can register these names.
pub const SQLITE_HLE_SYMBOLS: &[&str] = &[
    "sqlite3_open",
    "sqlite3_open_v2",
    "sqlite3_close",
    "sqlite3_close_v2",
    "sqlite3_exec",
    "sqlite3_prepare",
    "sqlite3_prepare_v2",
    "sqlite3_step",
    "sqlite3_finalize",
    "sqlite3_reset",
    "sqlite3_clear_bindings",
    "sqlite3_bind_null",
    "sqlite3_bind_int",
    "sqlite3_bind_int64",
    "sqlite3_bind_double",
    "sqlite3_bind_text",
    "sqlite3_bind_blob",
    "sqlite3_bind_parameter_count",
    "sqlite3_column_count",
    "sqlite3_column_name",
    "sqlite3_column_type",
    "sqlite3_column_int",
    "sqlite3_column_int64",
    "sqlite3_column_double",
    "sqlite3_column_text",
    "sqlite3_column_blob",
    "sqlite3_column_bytes",
    "sqlite3_errmsg",
    "sqlite3_errcode",
    "sqlite3_extended_errcode",
    "sqlite3_changes",
    "sqlite3_last_insert_rowid",
    "sqlite3_libversion",
    "sqlite3_libversion_number",
    "sqlite3_busy_timeout",
    "sqlite3_free",
];

const SQLITE_OPEN_READONLY: u32 = 0x0000_0001;
const SQLITE_OPEN_READWRITE: u32 = 0x0000_0002;
const SQLITE_OPEN_CREATE: u32 = 0x0000_0004;

struct HleDb {
    conn: Option<SqliteConnection>,
    last_error: String,
    last_code: i32,
    errmsg_va: Option<(String, u64)>,
}

struct HleStmt {
    db: u64,
    sql: String,
    binds: BTreeMap<usize, SqliteValue>,
    columns: Vec<String>,
    rows: Vec<SqliteRow>,
    executed: bool,
    done: bool,
    has_row: bool,
    row_cursor: usize,
    current_row: usize,
    last_step_code: i32,
    last_error: String,
    name_ptrs: Vec<Option<u64>>,
    cell_ptrs: BTreeMap<(usize, usize), u64>,
}

impl HleStmt {
    fn current(&self) -> Option<&SqliteRow> {
        if self.has_row {
            self.rows.get(self.current_row)
        } else {
            None
        }
    }

    fn fail(&mut self, code: i32, message: impl Into<String>) -> i32 {
        self.last_error = message.into();
        self.last_step_code = code;
        self.done = true;
        code
    }
}

/// Android `libsqlite.so` HLE facade.
///
/// Guest `sqlite3*` and `sqlite3_stmt*` pointers are opaque u64 handles owned
/// by this registry, and every string/blob travels through [`GuestMemory`].
#[derive(Default)]
pub struct SqliteHle {
    dbs: HashMap<u64, HleDb>,
    stmts: HashMap<u64, HleStmt>,
    next_db: u64,
    next_stmt: u64,
    version_va: Option<u64>,
}

impl SqliteHle {
    pub fn new() -> Self {
        Self {
            dbs: HashMap::new(),
            stmts: HashMap::new(),
            next_db: 0x1000,
            next_stmt: 0x2000,
            version_va: None,
        }
    }

    /// Live database handle count (diagnostics/tests).
    pub fn open_db_count(&self) -> usize {
        self.dbs.len()
    }

    /// Live prepared statement count (diagnostics/tests).
    pub fn live_stmt_count(&self) -> usize {
        self.stmts.len()
    }

    /// Dispatch a `sqlite3_*` call using AAPCS64 registers from `cpu`.
    /// Returns `false` when the symbol is not part of the facade.
    pub fn dispatch(
        &mut self,
        symbol: &str,
        cpu: &mut crate::arm64_jit::Arm64CpuState,
        mem: &mut crate::memory::GuestMemory,
    ) -> bool {
        if !symbol.starts_with("sqlite3_") {
            return false;
        }
        let mut args = [0u64; 6];
        for (i, slot) in args.iter_mut().enumerate() {
            *slot = cpu.x[i];
        }
        if symbol == "sqlite3_bind_double" {
            args[2] = (cpu.v[0] & 0xFFFF_FFFF_FFFF_FFFF) as u64;
        }
        match self.call(symbol, &args, mem) {
            Some(ret) => {
                if symbol == "sqlite3_column_double" {
                    cpu.v[0] = (ret & 0xFFFF_FFFF_FFFF_FFFF) as u128;
                }
                cpu.x[0] = ret;
                true
            }
            None => false,
        }
    }

    /// Dispatch a `sqlite3_*` call with raw argument words.
    /// Returns `None` when the symbol is not handled by the facade.
    pub fn call(
        &mut self,
        symbol: &str,
        args: &[u64],
        mem: &mut crate::memory::GuestMemory,
    ) -> Option<u64> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let ret = match symbol {
            "sqlite3_open" => self.hle_open(a(0), a(1), SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE, mem),
            "sqlite3_open_v2" => self.hle_open(a(0), a(1), a(2) as u32, mem),
            "sqlite3_close" | "sqlite3_close_v2" => self.hle_close(a(0)),
            "sqlite3_exec" => self.hle_exec(a(0), a(1), a(2), a(4), mem),
            "sqlite3_prepare" | "sqlite3_prepare_v2" => self.hle_prepare(a(0), a(1), a(2) as i32, a(3), a(4), mem),
            "sqlite3_step" => self.hle_step(a(0), mem),
            "sqlite3_finalize" => self.hle_finalize(a(0)),
            "sqlite3_reset" => self.hle_reset(a(0)),
            "sqlite3_clear_bindings" => self.hle_clear_bindings(a(0)),
            "sqlite3_bind_null" => self.hle_bind(a(0), a(1) as usize, SqliteValue::Null),
            "sqlite3_bind_int" => self.hle_bind(a(0), a(1) as usize, SqliteValue::Integer(a(2) as i32 as i64)),
            "sqlite3_bind_int64" => self.hle_bind(a(0), a(1) as usize, SqliteValue::Integer(a(2) as i64)),
            "sqlite3_bind_double" => self.hle_bind(a(0), a(1) as usize, SqliteValue::Real(f64::from_bits(a(2)))),
            "sqlite3_bind_text" => self.hle_bind_bytes(a(0), a(1) as usize, a(2), a(3) as i32, false, mem),
            "sqlite3_bind_blob" => self.hle_bind_bytes(a(0), a(1) as usize, a(2), a(3) as i32, true, mem),
            "sqlite3_bind_parameter_count" => self
                .stmts
                .get(&a(0))
                .map(|s| count_sql_params(&s.sql) as u64)
                .unwrap_or(0),
            "sqlite3_column_count" => self.stmts.get(&a(0)).map(|s| s.columns.len() as u64).unwrap_or(0),
            "sqlite3_column_name" => self.hle_column_name(a(0), a(1) as usize, mem),
            "sqlite3_column_type" => self
                .stmts
                .get(&a(0))
                .and_then(|s| s.current().and_then(|r| r.column(a(1) as usize)))
                .map(|v| v.type_code() as u64)
                .unwrap_or(5),
            "sqlite3_column_int" => self
                .stmts
                .get(&a(0))
                .and_then(|s| s.current().and_then(|r| r.column(a(1) as usize)))
                .and_then(|v| v.as_i64())
                .map(|v| (v as i32 as u32) as u64)
                .unwrap_or(0),
            "sqlite3_column_int64" => self
                .stmts
                .get(&a(0))
                .and_then(|s| s.current().and_then(|r| r.column(a(1) as usize)))
                .and_then(|v| v.as_i64())
                .map(|v| v as u64)
                .unwrap_or(0),
            "sqlite3_column_double" => self
                .stmts
                .get(&a(0))
                .and_then(|s| s.current().and_then(|r| r.column(a(1) as usize)))
                .and_then(|v| v.as_f64())
                .map(|v| v.to_bits())
                .unwrap_or(0),
            "sqlite3_column_text" => self.hle_column_bytes(a(0), a(1) as usize, false, mem),
            "sqlite3_column_blob" => self.hle_column_bytes(a(0), a(1) as usize, true, mem),
            "sqlite3_column_bytes" => self
                .stmts
                .get(&a(0))
                .and_then(|s| s.current().and_then(|r| r.column(a(1) as usize)))
                .and_then(|v| match v {
                    SqliteValue::Blob(b) => Some(b.len()),
                    SqliteValue::Null => None,
                    other => other.to_text_bytes().map(|b| b.len()),
                })
                .unwrap_or(0) as u64,
            "sqlite3_errmsg" => self.hle_errmsg(a(0), mem),
            "sqlite3_errcode" | "sqlite3_extended_errcode" => {
                self.dbs.get(&a(0)).map(|d| d.last_code as u64).unwrap_or(SQLITE_MISUSE as u64)
            }
            "sqlite3_changes" => self
                .dbs
                .get(&a(0))
                .and_then(|d| d.conn.as_ref())
                .map(|c| c.changes() as u64)
                .unwrap_or(0),
            "sqlite3_last_insert_rowid" => self
                .dbs
                .get(&a(0))
                .and_then(|d| d.conn.as_ref())
                .map(|c| c.last_insert_rowid() as u64)
                .unwrap_or(0),
            "sqlite3_libversion" => {
                if let Some(va) = self.version_va {
                    va
                } else {
                    let va = alloc_guest_bytes(mem, sqlite_version().as_bytes(), true);
                    self.version_va = Some(va);
                    va
                }
            }
            "sqlite3_libversion_number" => sqlite_version_number() as u64,
            "sqlite3_busy_timeout" => {
                if let Some(db) = self.dbs.get(&a(0)) {
                    if let Some(conn) = db.conn.as_ref() {
                        let ms = a(1);
                        match conn.busy_timeout(Duration::from_millis(ms)) {
                            Ok(()) => SQLITE_OK as u64,
                            Err(e) => e.code() as u64,
                        }
                    } else {
                        SQLITE_MISUSE as u64
                    }
                } else {
                    SQLITE_MISUSE as u64
                }
            }
            "sqlite3_free" => 0,
            _ => return None,
        };
        Some(ret)
    }

    fn hle_open(
        &mut self,
        filename_va: u64,
        pp_db: u64,
        flags: u32,
        mem: &mut crate::memory::GuestMemory,
    ) -> u64 {
        let filename = mem.read_cstr(filename_va, 4096).unwrap_or_default();
        let handle = self.next_db;
        self.next_db += 1;
        let uri_like = filename == ":memory:" || filename.starts_with("file:");
        let open_flags = if flags & SQLITE_OPEN_READONLY != 0 && flags & SQLITE_OPEN_READWRITE == 0 {
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY
        } else if uri_like {
            rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE
                | rusqlite::OpenFlags::SQLITE_OPEN_CREATE
                | rusqlite::OpenFlags::SQLITE_OPEN_URI
        } else {
            rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE
                | rusqlite::OpenFlags::SQLITE_OPEN_CREATE
                | rusqlite::OpenFlags::SQLITE_OPEN_URI
        };
        let outcome = if filename == ":memory:" {
            SqliteConnection::open_in_memory()
        } else {
            rusqlite::Connection::open_with_flags(&filename, open_flags)
                .map(|conn| SqliteConnection { conn })
                .map_err(map_sqlite_error)
        };
        let (conn, code, message) = match outcome {
            Ok(conn) => (Some(conn), SQLITE_OK, String::new()),
            Err(e) => (None, e.code(), e.message().to_string()),
        };
        self.dbs.insert(
            handle,
            HleDb {
                conn,
                last_error: message,
                last_code: code,
                errmsg_va: None,
            },
        );
        if pp_db != 0 {
            let _ = mem.write_u64(pp_db, handle);
        }
        code as u64
    }

    fn hle_close(&mut self, db: u64) -> u64 {
        let Some(entry) = self.dbs.get(&db) else {
            return SQLITE_MISUSE as u64;
        };
        if !entry.last_error.is_empty() && entry.conn.is_none() {
            self.dbs.remove(&db);
            return SQLITE_OK as u64;
        }
        self.dbs.remove(&db);
        SQLITE_OK as u64
    }

    fn hle_exec(
        &mut self,
        db: u64,
        sql_va: u64,
        callback: u64,
        errmsg_va: u64,
        mem: &mut crate::memory::GuestMemory,
    ) -> u64 {
        let Some(entry) = self.dbs.get_mut(&db) else {
            return SQLITE_MISUSE as u64;
        };
        if callback != 0 {
            let msg = "sqlite3_exec callback invocation is not supported by the HLE facade";
            entry.last_code = SQLITE_ERROR;
            entry.last_error = msg.to_string();
            entry.errmsg_va = None;
            if errmsg_va != 0 {
                let va = alloc_guest_bytes(mem, msg.as_bytes(), true);
                let _ = mem.write_u64(errmsg_va, va);
            }
            return SQLITE_ERROR as u64;
        }
        let Some(conn) = entry.conn.as_ref() else {
            let code = entry.last_code;
            if errmsg_va != 0 {
                let msg = entry.last_error.clone();
                let va = alloc_guest_bytes(mem, msg.as_bytes(), true);
                let _ = mem.write_u64(errmsg_va, va);
            }
            return code as u64;
        };
        let sql = match mem.read_cstr(sql_va, 1 << 20) {
            Ok(s) => s,
            Err(e) => {
                entry.last_code = SQLITE_ERROR;
                entry.last_error = format!("sqlite3_exec: cannot read SQL: {e}");
                entry.errmsg_va = None;
                return SQLITE_ERROR as u64;
            }
        };
        match conn.exec(&sql) {
            Ok(()) => {
                entry.last_code = SQLITE_OK;
                entry.last_error.clear();
                entry.errmsg_va = None;
                if errmsg_va != 0 {
                    let _ = mem.write_u64(errmsg_va, 0);
                }
                SQLITE_OK as u64
            }
            Err(e) => {
                let code = e.code();
                entry.last_code = code;
                entry.last_error = e.message().to_string();
                entry.errmsg_va = None;
                if errmsg_va != 0 {
                    let va = alloc_guest_bytes(mem, e.message().as_bytes(), true);
                    let _ = mem.write_u64(errmsg_va, va);
                }
                code as u64
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn hle_prepare(
        &mut self,
        db: u64,
        sql_va: u64,
        n_byte: i32,
        pp_stmt: u64,
        tail_va: u64,
        mem: &mut crate::memory::GuestMemory,
    ) -> u64 {
        if pp_stmt != 0 {
            let _ = mem.write_u64(pp_stmt, 0);
        }
        if tail_va != 0 {
            let _ = mem.write_u64(tail_va, 0);
        }
        let sql = if n_byte > 0 {
            let mut buf = vec![0u8; n_byte as usize];
            if mem.read_bytes(sql_va, &mut buf).is_err() {
                return SQLITE_ERROR as u64;
            }
            String::from_utf8_lossy(&buf).into_owned()
        } else {
            match mem.read_cstr(sql_va, 1 << 20) {
                Ok(s) => s,
                Err(_) => return SQLITE_ERROR as u64,
            }
        };
        let Some(dbe) = self.dbs.get_mut(&db) else {
            return SQLITE_MISUSE as u64;
        };
        let Some(conn) = dbe.conn.as_ref() else {
            let code = dbe.last_code;
            return code as u64;
        };
        // Validate the statement eagerly so prepare reports syntax errors like SQLite does.
        let (columns, param_count) = match conn.prepare(&sql) {
            Ok(stmt) => {
                let cols: Vec<String> = stmt.column_names().iter().map(|s| s.to_string()).collect();
                (cols, stmt.parameter_count())
            }
            Err(e) => {
                dbe.last_code = e.code();
                dbe.last_error = e.message().to_string();
                dbe.errmsg_va = None;
                return e.code() as u64;
            }
        };
        let stmt_handle = self.next_stmt;
        self.next_stmt += 1;
        let name_ptrs = vec![None; columns.len()];
        let sql_len = sql.len() as u64;
        self.stmts.insert(
            stmt_handle,
            HleStmt {
                db,
                sql,
                binds: BTreeMap::new(),
                columns,
                rows: Vec::new(),
                executed: false,
                done: false,
                has_row: false,
                row_cursor: 0,
                current_row: 0,
                last_step_code: SQLITE_OK,
                last_error: String::new(),
                name_ptrs,
                cell_ptrs: BTreeMap::new(),
            },
        );
        let _ = param_count;
        if pp_stmt != 0 {
            let _ = mem.write_u64(pp_stmt, stmt_handle);
        }
        if tail_va != 0 {
            let end = if sql_va != 0 { sql_va + sql_len } else { 0 };
            let _ = mem.write_u64(tail_va, end);
        }
        SQLITE_OK as u64
    }

    fn hle_step(&mut self, stmt_handle: u64, _mem: &mut crate::memory::GuestMemory) -> u64 {
        let Some(stmt) = self.stmts.get_mut(&stmt_handle) else {
            return SQLITE_MISUSE as u64;
        };
        if stmt.done {
            return stmt.last_step_code as u64;
        }
        if !stmt.executed {
            stmt.executed = true;
            let db_handle = stmt.db;
            let sql = stmt.sql.clone();
            let binds = stmt.binds.clone();
            let Some(dbe) = self.dbs.get_mut(&db_handle) else {
                return stmt.fail(SQLITE_MISUSE, "database handle is closed") as u64;
            };
            let Some(conn) = dbe.conn.as_mut() else {
                let code = dbe.last_code;
                let msg = dbe.last_error.clone();
                return stmt.fail(code, msg) as u64;
            };
            let mut prepared = match conn.prepare(&sql) {
                Ok(p) => p,
                Err(e) => return stmt.fail(e.code(), e.message()) as u64,
            };
            let params: Vec<SqliteValue> = (1..=prepared.parameter_count())
                .map(|i| binds.get(&i).cloned().unwrap_or(SqliteValue::Null))
                .collect();
            if let Err(e) = prepared.bind_all(&params) {
                return stmt.fail(e.code(), e.message()) as u64;
            }
            let col_count = prepared.column_count();
            if col_count > 0 {
                let mut cursor = match prepared.query() {
                    Ok(c) => c,
                    Err(e) => return stmt.fail(e.code(), e.message()) as u64,
                };
                let mut rows = Vec::new();
                loop {
                    match cursor.next() {
                        Ok(Some(row)) => rows.push(row),
                        Ok(None) => break,
                        Err(e) => return stmt.fail(e.code(), e.message()) as u64,
                    }
                }
                stmt.rows = rows;
                stmt.row_cursor = 0;
                dbe.last_code = SQLITE_OK;
                dbe.last_error.clear();
            } else {
                match prepared.execute() {
                    Ok(_) => {
                        dbe.last_code = SQLITE_OK;
                        dbe.last_error.clear();
                    }
                    Err(e) => return stmt.fail(e.code(), e.message()) as u64,
                }
            }
        }
        if stmt.row_cursor < stmt.rows.len() {
            stmt.current_row = stmt.row_cursor;
            stmt.row_cursor += 1;
            stmt.has_row = true;
            stmt.last_step_code = SQLITE_ROW;
            SQLITE_ROW as u64
        } else {
            stmt.has_row = false;
            stmt.done = true;
            stmt.last_step_code = SQLITE_DONE;
            SQLITE_DONE as u64
        }
    }

    fn hle_finalize(&mut self, stmt_handle: u64) -> u64 {
        match self.stmts.remove(&stmt_handle) {
            Some(stmt) => {
                if stmt.last_step_code == SQLITE_ROW || stmt.last_step_code == SQLITE_DONE || stmt.last_step_code == SQLITE_OK {
                    SQLITE_OK as u64
                } else {
                    stmt.last_step_code as u64
                }
            }
            // SQLite's sqlite3_finalize(NULL) is a harmless no-op.
            None => SQLITE_OK as u64,
        }
    }

    fn hle_reset(&mut self, stmt_handle: u64) -> u64 {
        let Some(stmt) = self.stmts.get_mut(&stmt_handle) else {
            return SQLITE_MISUSE as u64;
        };
        let code = stmt.last_step_code;
        stmt.executed = false;
        stmt.done = false;
        stmt.has_row = false;
        stmt.row_cursor = 0;
        stmt.current_row = 0;
        stmt.rows.clear();
        stmt.cell_ptrs.clear();
        stmt.last_step_code = SQLITE_OK;
        if code == SQLITE_ROW || code == SQLITE_DONE || code == SQLITE_OK {
            SQLITE_OK as u64
        } else {
            code as u64
        }
    }

    fn hle_clear_bindings(&mut self, stmt_handle: u64) -> u64 {
        let Some(stmt) = self.stmts.get_mut(&stmt_handle) else {
            return SQLITE_MISUSE as u64;
        };
        stmt.binds.clear();
        SQLITE_OK as u64
    }

    fn hle_bind(&mut self, stmt_handle: u64, index: usize, value: SqliteValue) -> u64 {
        let Some(stmt) = self.stmts.get_mut(&stmt_handle) else {
            return SQLITE_MISUSE as u64;
        };
        if index == 0 {
            return SQLITE_MISUSE as u64;
        }
        stmt.binds.insert(index, value);
        SQLITE_OK as u64
    }

    #[allow(clippy::too_many_arguments)]
    fn hle_bind_bytes(
        &mut self,
        stmt_handle: u64,
        index: usize,
        ptr: u64,
        n: i32,
        blob: bool,
        mem: &mut crate::memory::GuestMemory,
    ) -> u64 {
        if ptr == 0 {
            return self.hle_bind(stmt_handle, index, SqliteValue::Null);
        }
        let bytes = if n >= 0 {
            let mut buf = vec![0u8; n as usize];
            if mem.read_bytes(ptr, &mut buf).is_err() {
                return SQLITE_ERROR as u64;
            }
            buf
        } else {
            match mem.read_cstr(ptr, 1 << 24) {
                Ok(s) => s.into_bytes(),
                Err(_) => return SQLITE_ERROR as u64,
            }
        };
        let value = if blob {
            SqliteValue::Blob(bytes)
        } else {
            SqliteValue::Text(String::from_utf8_lossy(&bytes).into_owned())
        };
        self.hle_bind(stmt_handle, index, value)
    }

    fn hle_column_name(
        &mut self,
        stmt_handle: u64,
        index: usize,
        mem: &mut crate::memory::GuestMemory,
    ) -> u64 {
        let Some(stmt) = self.stmts.get_mut(&stmt_handle) else {
            return 0;
        };
        let Some(name) = stmt.columns.get(index).cloned() else {
            return 0;
        };
        if let Some(Some(va)) = stmt.name_ptrs.get(index) {
            return *va;
        }
        let va = alloc_guest_bytes(mem, name.as_bytes(), true);
        if index < stmt.name_ptrs.len() {
            stmt.name_ptrs[index] = Some(va);
        }
        va
    }

    fn hle_column_bytes(
        &mut self,
        stmt_handle: u64,
        index: usize,
        blob: bool,
        mem: &mut crate::memory::GuestMemory,
    ) -> u64 {
        let Some(stmt) = self.stmts.get_mut(&stmt_handle) else {
            return 0;
        };
        let Some(row) = stmt.current() else {
            return 0;
        };
        let Some(value) = row.column(index) else {
            return 0;
        };
        let bytes: Option<Vec<u8>> = match (value, blob) {
            (SqliteValue::Null, _) => None,
            (SqliteValue::Blob(b), _) => Some(b.clone()),
            (other, _) => other.to_text_bytes(),
        };
        let Some(bytes) = bytes else {
            return 0;
        };
        let key = (stmt.current_row, index);
        if let Some(&va) = stmt.cell_ptrs.get(&key) {
            return va;
        }
        let va = if blob {
            alloc_guest_bytes(mem, &bytes, false)
        } else {
            alloc_guest_bytes(mem, &bytes, true)
        };
        stmt.cell_ptrs.insert(key, va);
        va
    }

    fn hle_errmsg(&mut self, db: u64, mem: &mut crate::memory::GuestMemory) -> u64 {
        let Some(entry) = self.dbs.get_mut(&db) else {
            return 0;
        };
        if let Some((cached, va)) = &entry.errmsg_va {
            if cached == &entry.last_error {
                return *va;
            }
        }
        let va = alloc_guest_bytes(mem, entry.last_error.as_bytes(), true);
        entry.errmsg_va = Some((entry.last_error.clone(), va));
        va
    }
}

fn alloc_guest_bytes(mem: &mut crate::memory::GuestMemory, bytes: &[u8], nul_terminate: bool) -> u64 {
    let len = bytes.len() + usize::from(nul_terminate);
    let va = mem.malloc_simple(len.max(1) as u64);
    if va != 0 {
        let mut data = bytes.to_vec();
        if nul_terminate {
            data.push(0);
        }
        let _ = mem.write_bytes(va, &data);
    }
    va
}

/// Count SQL bind parameters (`?`, `?NNN`, `:name`, `@name`, `$name`) outside quotes.
/// Used by the HLE facade for `sqlite3_bind_parameter_count` before the statement
/// has been stepped.
fn count_sql_params(sql: &str) -> usize {
    let bytes = sql.as_bytes();
    let mut count = 0usize;
    let mut highest = 0usize;
    let mut i = 0usize;
    let mut in_single = false;
    let mut in_double = false;
    while i < bytes.len() {
        let b = bytes[i];
        if in_single {
            if b == b'\'' {
                if bytes.get(i + 1) == Some(&b'\'') {
                    i += 2;
                    continue;
                }
                in_single = false;
            }
            i += 1;
            continue;
        }
        if in_double {
            if b == b'"' {
                if bytes.get(i + 1) == Some(&b'"') {
                    i += 2;
                    continue;
                }
                in_double = false;
            }
            i += 1;
            continue;
        }
        match b {
            b'\'' => in_single = true,
            b'"' => in_double = true,
            b'?' => {
                // Optional explicit number.
                let start = i + 1;
                let mut end = start;
                while end < bytes.len() && bytes[end].is_ascii_digit() {
                    end += 1;
                }
                if end > start {
                    if let Ok(n) = sql[start..end].parse::<usize>() {
                        if n > highest {
                            highest = n;
                        }
                        if n > count {
                            count = n;
                        }
                    }
                } else {
                    count += 1;
                    if count > highest {
                        highest = count;
                    }
                }
                i = end;
                continue;
            }
            b':' | b'@' | b'$' => {
                let start = i + 1;
                let mut end = start;
                while end < bytes.len()
                    && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_')
                {
                    end += 1;
                }
                if end > start {
                    count += 1;
                }
                i = end;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    count.max(highest)
}
