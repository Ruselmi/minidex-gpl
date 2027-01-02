// SPDX-License-Identifier: GPL-3.0-or-later
//! Minimal HTTP/1.1 client over `std::net::TcpStream` (plain `http://`) and
//! `rustls` with `webpki-roots` (`https://`, TLS 1.3 only), plus the local push
//! message queue.
//!
//! Host names are resolved through [`crate::net_dns::DnsResolver`] (literal
//! IPs, localhost, hosts file, cached DNS and the OS resolver fallback).
//! Responses support `Content-Length`, chunked transfer encoding and
//! connection-close bodies; redirects are followed up to a configurable limit
//! and an `https://` request never downgrades to plain `http://`.

use anyhow::{bail, Context, Result};
use rustls::pki_types::{CertificateDer, ServerName};
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};
use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::Arc;
use std::time::Duration;

use crate::net_dns::{connect_tcp_timeout, DnsResolver};

const IO_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_HEAD_BYTES: usize = 128 * 1024;
const MAX_LINE_BYTES: usize = 32 * 1024;
const DEFAULT_MAX_REDIRECTS: usize = 5;
const DEFAULT_MAX_BODY: usize = 256 * 1024 * 1024;
const USER_AGENT: &str = "minidex/0.1 (m8-net)";

#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
}

impl HttpResponse {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .get(&name.to_ascii_lowercase())
            .map(|s| s.as_str())
    }

    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scheme {
    Http,
    Https,
}

impl Scheme {
    fn default_port(self) -> u16 {
        match self {
            Scheme::Http => 80,
            Scheme::Https => 443,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Scheme::Http => "http",
            Scheme::Https => "https",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedUrl {
    scheme: Scheme,
    host: String,
    port: u16,
    host_header: String,
    path: String,
}

impl ParsedUrl {
    fn parse(url: &str) -> Result<Self> {
        let (scheme, rest) = if let Some(rest) = url.strip_prefix("http://") {
            (Scheme::Http, rest)
        } else if let Some(rest) = url.strip_prefix("https://") {
            (Scheme::Https, rest)
        } else {
            bail!("unsupported URL scheme (expected http:// or https://): {url}");
        };
        let rest = rest.split('#').next().unwrap_or(rest);
        let (authority, path_part) = match rest.find(['/', '?']) {
            Some(idx) => (&rest[..idx], &rest[idx..]),
            None => (rest, "/"),
        };
        if authority.is_empty() {
            bail!("missing host in URL: {url}");
        }
        if authority.contains('@') {
            bail!("userinfo is not supported in URL: {url}");
        }

        let (host, port) = if let Some(after_open) = authority.strip_prefix('[') {
            let close = after_open
                .find(']')
                .ok_or_else(|| anyhow::anyhow!("unterminated IPv6 host in URL: {url}"))?;
            let host = &after_open[..close];
            let tail = &after_open[close + 1..];
            let port = if let Some(port_str) = tail.strip_prefix(':') {
                port_str
                    .parse::<u16>()
                    .with_context(|| format!("invalid port in URL: {url}"))?
            } else if tail.is_empty() {
                scheme.default_port()
            } else {
                bail!("invalid authority in URL: {url}");
            };
            (host, port)
        } else if let Some(colon) = authority.rfind(':') {
            let host = &authority[..colon];
            let port = authority[colon + 1..]
                .parse::<u16>()
                .with_context(|| format!("invalid port in URL: {url}"))?;
            (host, port)
        } else {
            (authority, scheme.default_port())
        };

        if host.is_empty() {
            bail!("empty host in URL: {url}");
        }

        let path = if path_part.starts_with('?') {
            format!("/{path_part}")
        } else if path_part.is_empty() {
            "/".to_string()
        } else {
            path_part.to_string()
        };

        Ok(Self {
            scheme,
            host: host.to_string(),
            port,
            host_header: authority.to_string(),
            path,
        })
    }

    fn origin_prefix(&self) -> String {
        format!("{}://{}", self.scheme.as_str(), self.host_header)
    }

    fn resolve_location(&self, location: &str) -> Result<Self> {
        let location = location.trim();
        if location.is_empty() {
            bail!("empty redirect Location");
        }
        let location = location.split('#').next().unwrap_or(location);
        if location.starts_with("http://") || location.starts_with("https://") {
            Self::parse(location)
        } else if let Some(rest) = location.strip_prefix("//") {
            Self::parse(&format!("{}://{rest}", self.scheme.as_str()))
        } else if location.starts_with('/') {
            Self::parse(&format!("{}{location}", self.origin_prefix()))
        } else {
            let base_path = self.path.split('?').next().unwrap_or("/");
            let dir = match base_path.rfind('/') {
                Some(i) => &base_path[..=i],
                None => "/",
            };
            Self::parse(&format!("{}{dir}{location}", self.origin_prefix()))
        }
    }
}

enum Transport {
    Plain(TcpStream),
    Tls(Box<StreamOwned<ClientConnection, TcpStream>>),
}

impl Read for Transport {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Transport::Plain(s) => s.read(buf),
            Transport::Tls(s) => s.read(buf),
        }
    }
}

impl Write for Transport {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self {
            Transport::Plain(s) => s.write(buf),
            Transport::Tls(s) => s.write(buf),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Transport::Plain(s) => s.flush(),
            Transport::Tls(s) => s.flush(),
        }
    }
}

/// HTTP/HTTPS client state kept in the HLE registry.
pub struct HttpClientState {
    pub requests_sent: u64,
    timeout: Duration,
    max_redirects: usize,
    max_body: usize,
    roots: Option<Vec<Vec<u8>>>,
    tls_config: Option<Arc<ClientConfig>>,
    resolver: DnsResolver,
}

impl Default for HttpClientState {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for HttpClientState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpClientState")
            .field("requests_sent", &self.requests_sent)
            .field("timeout", &self.timeout)
            .field("max_redirects", &self.max_redirects)
            .field("max_body", &self.max_body)
            .finish()
    }
}

impl HttpClientState {
    pub fn new() -> Self {
        Self {
            requests_sent: 0,
            timeout: IO_TIMEOUT,
            max_redirects: DEFAULT_MAX_REDIRECTS,
            max_body: DEFAULT_MAX_BODY,
            roots: None,
            tls_config: None,
            resolver: DnsResolver::new(),
        }
    }

    /// Override the connect/read/write timeout.
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Override the maximum number of redirects followed (0 disables following).
    pub fn with_max_redirects(mut self, max_redirects: usize) -> Self {
        self.max_redirects = max_redirects;
        self
    }

    /// Override the maximum accepted response body size.
    pub fn with_max_body(mut self, max_body: usize) -> Self {
        self.max_body = max_body;
        self
    }

    /// Trust exactly these DER-encoded root certificates instead of webpki-roots.
    pub fn with_der_roots(mut self, roots: Vec<Vec<u8>>) -> Self {
        self.roots = Some(roots);
        self.tls_config = None;
        self
    }

    /// Use the supplied DNS resolver (e.g. a deterministic hosts-only resolver).
    pub fn with_resolver(mut self, resolver: DnsResolver) -> Self {
        self.resolver = resolver;
        self
    }

    /// Replace the trusted root certificates and rebuild the TLS configuration.
    pub fn set_der_roots(&mut self, roots: Vec<Vec<u8>>) -> Result<()> {
        self.validate_roots(&roots)?;
        self.roots = Some(roots);
        self.tls_config = None;
        Ok(())
    }

    fn validate_roots(&self, roots: &[Vec<u8>]) -> Result<()> {
        if roots.is_empty() {
            bail!("at least one root certificate is required");
        }
        let mut store = RootCertStore::empty();
        for der in roots {
            store
                .add(CertificateDer::from(der.clone()))
                .map_err(|e| anyhow::anyhow!("invalid root certificate: {e}"))?;
        }
        Ok(())
    }

    fn tls_config(&mut self) -> Result<Arc<ClientConfig>> {
        if let Some(existing) = &self.tls_config {
            return Ok(existing.clone());
        }
        let store = match &self.roots {
            Some(roots) => {
                let mut store = RootCertStore::empty();
                if roots.is_empty() {
                    bail!("at least one root certificate is required");
                }
                for der in roots {
                    store
                        .add(CertificateDer::from(der.clone()))
                        .map_err(|e| anyhow::anyhow!("invalid root certificate: {e}"))?;
                }
                store
            }
            None => RootCertStore {
                roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
            },
        };
        #[allow(deprecated)]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let mut config = ClientConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map_err(|e| anyhow::anyhow!("failed to build TLS 1.3 client config: {e}"))?
            .with_root_certificates(store)
            .with_no_client_auth();
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        let config = Arc::new(config);
        self.tls_config = Some(config.clone());
        Ok(config)
    }

    fn connect(&mut self, url: &ParsedUrl) -> Result<Transport> {
        let resolved = self
            .resolver
            .resolve_host(&url.host)
            .map_err(|e| anyhow::anyhow!("DNS resolution failed for {}: {e}", url.host))?;
        if resolved.addresses.is_empty() {
            bail!("DNS resolution returned no addresses for {}", url.host);
        }
        let mut last_err = String::from("no addresses attempted");
        let mut tcp: Option<TcpStream> = None;
        for ip in resolved.addresses {
            let addr = SocketAddr::new(ip, url.port);
            match connect_tcp_timeout(addr, self.timeout) {
                Ok(stream) => {
                    tcp = Some(stream);
                    break;
                }
                Err(e) => last_err = format!("{addr}: {e}"),
            }
        }
        let tcp = tcp.ok_or_else(|| {
            anyhow::anyhow!("failed to connect to {}:{} ({last_err})", url.host, url.port)
        })?;
        tcp.set_read_timeout(Some(self.timeout))?;
        tcp.set_write_timeout(Some(self.timeout))?;
        let _ = tcp.set_nodelay(true);

        match url.scheme {
            Scheme::Http => Ok(Transport::Plain(tcp)),
            Scheme::Https => {
                let config = self.tls_config()?;
                let server_name = ServerName::try_from(url.host.clone())
                    .map_err(|_| anyhow::anyhow!("invalid TLS server name: {}", url.host))?;
                let mut conn = ClientConnection::new(config, server_name)
                    .map_err(|e| anyhow::anyhow!("TLS setup failed: {e}"))?;
                let mut tcp = tcp;
                while conn.is_handshaking() {
                    conn.complete_io(&mut tcp)
                        .with_context(|| format!("TLS 1.3 handshake with {} failed", url.host))?;
                }
                Ok(Transport::Tls(Box::new(StreamOwned::new(conn, tcp))))
            }
        }
    }

    /// Perform an HTTP/HTTPS request. Redirects are followed unless disabled
    /// with [`Self::with_max_redirects`]. An `https://` URL never redirects to
    /// plain `http://`.
    pub fn request(
        &mut self,
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: &[u8],
    ) -> Result<HttpResponse> {
        let mut current = ParsedUrl::parse(url)?;
        let started_secure = current.scheme == Scheme::Https;
        let mut method = method.to_ascii_uppercase();
        let mut body_owned: Option<Vec<u8>> = if body.is_empty() {
            None
        } else {
            Some(body.to_vec())
        };
        let mut hops = 0usize;

        loop {
            let response = self.send_once(&method, &current, headers, body_owned.as_deref())?;
            let is_redirect = matches!(response.status, 301 | 302 | 303 | 307 | 308);
            if is_redirect && self.max_redirects > 0 {
                if let Some(location) = response.header("location") {
                    if hops >= self.max_redirects {
                        bail!("too many redirects ({hops}) for {url}");
                    }
                    let next = current.resolve_location(location)?;
                    if started_secure && next.scheme == Scheme::Http {
                        bail!(
                            "refusing redirect downgrade from https to http: {} -> {}",
                            url,
                            location
                        );
                    }
                    if response.status == 303
                        || ((response.status == 301 || response.status == 302)
                            && method != "HEAD")
                    {
                        if method != "HEAD" {
                            method = "GET".to_string();
                            body_owned = None;
                        }
                    }
                    current = next;
                    hops += 1;
                    continue;
                }
            }
            return Ok(response);
        }
    }

    /// Convenience GET.
    pub fn get(&mut self, url: &str) -> Result<HttpResponse> {
        self.request("GET", url, &[], &[])
    }

    /// Convenience POST with a content type.
    pub fn post(&mut self, url: &str, content_type: &str, body: &[u8]) -> Result<HttpResponse> {
        self.request("POST", url, &[("Content-Type", content_type)], body)
    }

    fn send_once(
        &mut self,
        method: &str,
        url: &ParsedUrl,
        headers: &[(&str, &str)],
        body: Option<&[u8]>,
    ) -> Result<HttpResponse> {
        let mut transport = self.connect(url)?;

        let has_header = |name: &str| headers.iter().any(|(k, _)| k.eq_ignore_ascii_case(name));

        let is_body_method = matches!(method, "POST" | "PUT" | "PATCH");
        let mut req = Vec::with_capacity(256 + body.map(|b| b.len()).unwrap_or(0));
        req.extend_from_slice(format!("{method} {} HTTP/1.1\r\n", url.path).as_bytes());
        if !has_header("host") {
            req.extend_from_slice(format!("Host: {}\r\n", url.host_header).as_bytes());
        }
        if !has_header("user-agent") {
            req.extend_from_slice(format!("User-Agent: {USER_AGENT}\r\n").as_bytes());
        }
        if !has_header("accept") {
            req.extend_from_slice(b"Accept: */*\r\n");
        }
        if !has_header("connection") {
            req.extend_from_slice(b"Connection: close\r\n");
        }
        if (body.is_some() || is_body_method) && !has_header("content-length") {
            let len = body.map(|b| b.len()).unwrap_or(0);
            req.extend_from_slice(format!("Content-Length: {len}\r\n").as_bytes());
        }
        for (k, v) in headers {
            req.extend_from_slice(format!("{k}: {v}\r\n").as_bytes());
        }
        req.extend_from_slice(b"\r\n");
        if let Some(body) = body {
            req.extend_from_slice(body);
        }

        transport
            .write_all(&req)
            .and_then(|_| transport.flush())
            .map_err(|e| io_timeout_error(e, &format!("failed to send HTTP request to {}", url.host)))?;
        self.requests_sent = self.requests_sent.saturating_add(1);

        let mut reader = BufReader::new(&mut transport);
        let (status, headers_map) = read_response_head(&mut reader)?;

        let no_body = method.eq_ignore_ascii_case("HEAD")
            || status == 204
            || status == 304
            || (100..200).contains(&status);
        let body_bytes = if no_body {
            Vec::new()
        } else {
            let chunked = headers_map
                .get("transfer-encoding")
                .map(|v| {
                    v.to_ascii_lowercase()
                        .split(',')
                        .any(|t| t.trim() == "chunked")
                })
                .unwrap_or(false);
            if chunked {
                read_chunked_body(&mut reader, self.max_body)?
            } else if let Some(len) = headers_map.get("content-length") {
                let len = len.trim().parse::<usize>().with_context(|| {
                    format!("invalid Content-Length in HTTP response: {len}")
                })?;
                if len > self.max_body {
                    bail!("HTTP response body too large ({len} bytes)");
                }
                let mut buf = vec![0u8; len];
                reader
                    .read_exact(&mut buf)
                    .map_err(|e| io_timeout_error(e, "failed to read HTTP response body"))?;
                buf
            } else {
                read_until_eof(&mut reader, self.max_body)?
            }
        };

        Ok(HttpResponse {
            status,
            headers: headers_map,
            body: body_bytes,
        })
    }
}

fn io_timeout_error(err: std::io::Error, what: &str) -> anyhow::Error {
    match err.kind() {
        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock => {
            anyhow::anyhow!("{what}: timed out ({err})")
        }
        _ => anyhow::anyhow!("{what}: {err}"),
    }
}

fn read_head_line<R: BufRead>(
    reader: &mut R,
    buf: &mut Vec<u8>,
    consumed: &mut usize,
) -> Result<()> {
    buf.clear();
    let read = reader
        .read_until(b'\n', buf)
        .map_err(|e| io_timeout_error(e, "failed to read HTTP response header"))?;
    if read == 0 {
        bail!("malformed HTTP response: unexpected end of stream");
    }
    if read > MAX_LINE_BYTES {
        bail!("malformed HTTP response: header line too long");
    }
    *consumed += read;
    if *consumed > MAX_HEAD_BYTES {
        bail!("malformed HTTP response: headers too large");
    }
    Ok(())
}

fn read_response_head<R: BufRead>(reader: &mut R) -> Result<(u16, HashMap<String, String>)> {
    let mut line = Vec::new();
    let mut consumed = 0usize;

    read_head_line(reader, &mut line, &mut consumed)?;
    let status_line = String::from_utf8_lossy(&line);
    let status_line = status_line.trim_end_matches(['\r', '\n']);
    let mut parts = status_line.splitn(3, ' ');
    let version = parts.next().unwrap_or("");
    if !version.starts_with("HTTP/1.") {
        bail!("malformed HTTP status line: {status_line}");
    }
    let status = parts
        .next()
        .ok_or_else(|| anyhow::anyhow!("malformed HTTP status line: {status_line}"))?
        .parse::<u16>()
        .with_context(|| format!("invalid HTTP status code in line: {status_line}"))?;

    let mut headers = HashMap::new();
    loop {
        let mut raw_line = Vec::new();
        read_head_line(reader, &mut raw_line, &mut consumed)?;
        let raw = String::from_utf8_lossy(&raw_line);
        let raw = raw.trim_end_matches(['\r', '\n']);
        if raw.is_empty() {
            break;
        }
        if let Some((k, v)) = raw.split_once(':') {
            let name = k.trim().to_ascii_lowercase();
            if !name.is_empty() {
                headers.insert(name, v.trim().to_string());
            }
        }
    }
    Ok((status, headers))
}

fn read_chunked_body<R: BufRead>(reader: &mut R, max_body: usize) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut line = Vec::new();
    loop {
        line.clear();
        let read = reader
            .read_until(b'\n', &mut line)
            .map_err(|e| io_timeout_error(e, "failed to read chunk size in HTTP response"))?;
        if read == 0 {
            bail!("truncated chunked HTTP body");
        }
        if read > MAX_LINE_BYTES {
            bail!("malformed chunked HTTP body: chunk size line too long");
        }
        let size_line = String::from_utf8_lossy(&line);
        let size_str = size_line
            .trim_end_matches(['\r', '\n'])
            .split(';')
            .next()
            .unwrap_or("")
            .trim();
        let size = usize::from_str_radix(size_str, 16)
            .with_context(|| format!("invalid chunk size: {size_str}"))?;
        if size == 0 {
            loop {
                line.clear();
                let trailers = reader
                    .read_until(b'\n', &mut line)
                    .map_err(|e| io_timeout_error(e, "failed to read chunked trailers"))?;
                if trailers == 0 {
                    break;
                }
                let t = String::from_utf8_lossy(&line);
                if t.trim_end_matches(['\r', '\n']).is_empty() {
                    break;
                }
            }
            break;
        }
        if out.len().saturating_add(size) > max_body {
            bail!("HTTP response body too large (chunked, over {max_body} bytes)");
        }
        let start = out.len();
        out.resize(start + size, 0);
        reader
            .read_exact(&mut out[start..])
            .map_err(|e| io_timeout_error(e, "failed to read chunked HTTP response body"))?;
        let mut crlf = [0u8; 2];
        reader
            .read_exact(&mut crlf)
            .map_err(|e| io_timeout_error(e, "failed to read chunked HTTP response terminator"))?;
        if &crlf != b"\r\n" {
            bail!("malformed chunked HTTP body: missing CRLF after chunk");
        }
    }
    Ok(out)
}

fn read_until_eof<R: BufRead>(reader: &mut R, max_body: usize) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| io_timeout_error(e, "failed to read HTTP response body"))?;
        if n == 0 {
            break;
        }
        if out.len().saturating_add(n) > max_body {
            bail!("HTTP response body too large (over {max_body} bytes)");
        }
        out.extend_from_slice(&buf[..n]);
    }
    Ok(out)
}

#[derive(Default)]
pub struct PushMessageQueue {
    tokens: HashMap<String, String>,
    messages: VecDeque<(String, String)>,
    next_token_id: u64,
}

impl PushMessageQueue {
    pub fn new() -> Self {
        Self {
            tokens: HashMap::new(),
            messages: VecDeque::new(),
            next_token_id: 1,
        }
    }

    pub fn register_token(&mut self, app_id: &str) -> String {
        if let Some(existing) = self.tokens.get(app_id) {
            return existing.clone();
        }
        let id = self.next_token_id.max(1);
        self.next_token_id = id + 1;
        let token = format!("minidex-push-{app_id}-{id:08x}");
        self.tokens.insert(app_id.to_string(), token.clone());
        token
    }

    pub fn enqueue_message(&mut self, title: &str, payload: &str) {
        self.messages
            .push_back((title.to_string(), payload.to_string()));
    }

    pub fn poll_message(&mut self) -> Option<(String, String)> {
        self.messages.pop_front()
    }

    pub fn pending_count(&self) -> usize {
        self.messages.len()
    }
}
