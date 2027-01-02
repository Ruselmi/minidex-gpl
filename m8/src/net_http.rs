// SPDX-License-Identifier: GPL-3.0-or-later
//! Minimal HTTP/1.1 client over `std::net::TcpStream` and local push message queue.

use anyhow::{bail, Context, Result};
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

const IO_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
}

#[derive(Default)]
pub struct HttpClientState {
    pub requests_sent: u64,
}

impl HttpClientState {
    pub fn new() -> Self {
        Self { requests_sent: 0 }
    }

    pub fn request(
        &mut self,
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: &[u8],
    ) -> Result<HttpResponse> {
        if url.starts_with("https://") {
            return self.request_https_curl(method, url, headers, body);
        }

        let parsed = parse_http_url(url)?;
        let mut stream = TcpStream::connect((parsed.host, parsed.port))
            .with_context(|| format!("failed to connect to {}:{}", parsed.host, parsed.port))?;
        stream.set_read_timeout(Some(IO_TIMEOUT))?;
        stream.set_write_timeout(Some(IO_TIMEOUT))?;

        let has_header = |name: &str| headers.iter().any(|(k, _)| k.eq_ignore_ascii_case(name));

        let mut req = Vec::with_capacity(256 + body.len());
        req.extend_from_slice(format!("{method} {} HTTP/1.1\r\n", parsed.path).as_bytes());
        if !has_header("host") {
            req.extend_from_slice(format!("Host: {}\r\n", parsed.host_header).as_bytes());
        }
        if !has_header("connection") {
            req.extend_from_slice(b"Connection: close\r\n");
        }
        if !body.is_empty() && !has_header("content-length") {
            req.extend_from_slice(format!("Content-Length: {}\r\n", body.len()).as_bytes());
        }
        for (k, v) in headers {
            req.extend_from_slice(format!("{k}: {v}\r\n").as_bytes());
        }
        req.extend_from_slice(b"\r\n");
        req.extend_from_slice(body);

        stream.write_all(&req)?;
        self.requests_sent = self.requests_sent.saturating_add(1);

        let mut raw = Vec::new();
        stream.read_to_end(&mut raw)?;
        parse_http_response(&raw)
    }

    /// Download a file over `http://` (native `TcpStream`) or `https://` (`curl` TLS).
    /// Creates parent directories for `dest_path` if needed and returns total bytes written.
    pub fn download_file(&mut self, url: &str, dest_path: &Path) -> Result<usize> {
        if let Some(parent) = dest_path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        if url.starts_with("http://") {
            let resp = self.request("GET", url, &[], &[])?;
            if resp.status >= 400 {
                bail!("HTTP download failed with status {} for {url}", resp.status);
            }
            fs::write(dest_path, &resp.body)
                .with_context(|| format!("failed to write download to {}", dest_path.display()))?;
            Ok(resp.body.len())
        } else if url.starts_with("https://") {
            let status = Command::new("curl")
                .args(["-fsSL", "--max-time", "30", "-o"])
                .arg(dest_path)
                .arg(url)
                .status()
                .context("failed to execute curl for HTTPS download")?;
            if !status.success() {
                bail!("curl HTTPS download failed (status {status}) for {url}");
            }
            self.requests_sent = self.requests_sent.saturating_add(1);
            let len = fs::metadata(dest_path)
                .with_context(|| format!("failed to stat downloaded file {}", dest_path.display()))?
                .len() as usize;
            Ok(len)
        } else {
            bail!("unsupported URL scheme (expected http:// or https://): {url}");
        }
    }

    fn request_https_curl(
        &mut self,
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: &[u8],
    ) -> Result<HttpResponse> {
        let mut cmd = Command::new("curl");
        cmd.args(["-sS", "-L", "--max-time", "15", "-i", "-X", method]);
        for (k, v) in headers {
            cmd.arg("-H").arg(format!("{k}: {v}"));
        }
        if !body.is_empty() {
            cmd.args(["--data-binary", "@-"]);
            cmd.stdin(Stdio::piped());
        } else {
            cmd.stdin(Stdio::null());
        }
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped()).arg(url);

        let mut child = cmd
            .spawn()
            .context("failed to spawn curl for HTTPS request")?;
        if !body.is_empty() {
            if let Some(mut stdin) = child.stdin.take() {
                stdin.write_all(body)?;
            }
        }
        let output = child.wait_with_output()?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            bail!(
                "curl HTTPS request failed (status {}) for {url}: {}",
                output.status,
                stderr.trim()
            );
        }
        self.requests_sent = self.requests_sent.saturating_add(1);
        parse_curl_http_response(&output.stdout)
    }
}

struct ParsedUrl<'a> {
    host: &'a str,
    port: u16,
    host_header: &'a str,
    path: String,
}

fn parse_http_url(url: &str) -> Result<ParsedUrl<'_>> {
    let rest = url
        .strip_prefix("http://")
        .ok_or_else(|| anyhow::anyhow!("unsupported URL scheme (expected http://): {url}"))?;
    let rest = rest.split('#').next().unwrap_or(rest);
    let (authority, path_part) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => match rest.find('?') {
            Some(idx) => (&rest[..idx], &rest[idx..]),
            None => (rest, "/"),
        },
    };
    let path = if path_part.starts_with('?') {
        format!("/{path_part}")
    } else if path_part.is_empty() {
        "/".to_string()
    } else {
        path_part.to_string()
    };

    if authority.is_empty() {
        bail!("missing host in URL: {url}");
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
            80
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
        (authority, 80)
    };

    if host.is_empty() {
        bail!("empty host in URL: {url}");
    }

    Ok(ParsedUrl {
        host,
        port,
        host_header: authority,
        path,
    })
}

fn parse_curl_http_response(mut raw: &[u8]) -> Result<HttpResponse> {
    // When `curl -L -i` follows redirects, intermediate header blocks appear before the final response.
    loop {
        let Some((pos, sep_len)) = find_header_terminator(raw) else {
            break;
        };
        let rest = &raw[pos + sep_len..];
        if rest.starts_with(b"HTTP/") {
            raw = rest;
            continue;
        }
        break;
    }
    parse_http_response(raw)
}

fn find_header_terminator(raw: &[u8]) -> Option<(usize, usize)> {
    if let Some(pos) = find_subslice(raw, b"\r\n\r\n") {
        Some((pos, 4))
    } else if let Some(pos) = find_subslice(raw, b"\n\n") {
        Some((pos, 2))
    } else {
        None
    }
}

fn parse_http_response(raw: &[u8]) -> Result<HttpResponse> {
    let (head_bytes, body_bytes) = if let Some((pos, sep_len)) = find_header_terminator(raw) {
        (&raw[..pos], &raw[pos + sep_len..])
    } else {
        bail!("malformed HTTP response: missing header terminator");
    };

    let head = String::from_utf8_lossy(head_bytes);
    let mut lines = head.split('\n').map(|l| l.trim_end_matches('\r'));
    let status_line = lines
        .next()
        .ok_or_else(|| anyhow::anyhow!("malformed HTTP response: missing status line"))?;
    let status = status_line
        .split_whitespace()
        .nth(1)
        .ok_or_else(|| anyhow::anyhow!("malformed HTTP status line: {status_line}"))?
        .parse::<u16>()
        .with_context(|| format!("invalid HTTP status code in line: {status_line}"))?;

    let mut headers = HashMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }

    let is_chunked = headers
        .get("transfer-encoding")
        .map(|v| v.to_ascii_lowercase().contains("chunked"))
        .unwrap_or(false);
    let body = if is_chunked {
        decode_chunked(body_bytes)?
    } else {
        body_bytes.to_vec()
    };

    Ok(HttpResponse {
        status,
        headers,
        body,
    })
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn decode_chunked(mut data: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let Some(pos) = find_subslice(data, b"\r\n") else {
            break;
        };
        let size_line = String::from_utf8_lossy(&data[..pos]);
        let size_str = size_line.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(size_str, 16)
            .with_context(|| format!("invalid chunk size: {size_str}"))?;
        data = &data[pos + 2..];
        if size == 0 {
            break;
        }
        if data.len() < size {
            bail!("truncated chunked HTTP body");
        }
        out.extend_from_slice(&data[..size]);
        data = &data[size..];
        if data.starts_with(b"\r\n") {
            data = &data[2..];
        }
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
