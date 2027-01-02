// SPDX-License-Identifier: GPL-3.0-or-later
//! Integration tests for the M8 `net_http` HTTP/HTTPS client.
//!
//! A local rustls TLS 1.3 server (ephemeral test CA + leaf for
//! `localhost`/`127.0.0.1`) verifies real TLS 1.3 handshakes, GET/POST,
//! chunked and Content-Length bodies, redirects, downgrade/loop rejection,
//! untrusted-certificate rejection and timeouts. Plain HTTP stays supported.

use minidex_m8::net_http::HttpClientState;

use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::{ServerConfig, ServerConnection, StreamOwned};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

// Test-only fixtures: ephemeral test CA and a leaf for DNS:localhost/IP:127.0.0.1.
const CA_PEM: &str = r#"-----BEGIN CERTIFICATE-----
MIIBmTCCAT+gAwIBAgIUCTM9xDTJrWwubti5c09gXtb6pXUwCgYIKoZIzj0EAwIw
GjEYMBYGA1UEAwwPbWluaWRleC10ZXN0LWNhMB4XDTI3MDEwMjExNTIxMFoXDTM2
MTIzMDExNTIxMFowGjEYMBYGA1UEAwwPbWluaWRleC10ZXN0LWNhMFkwEwYHKoZI
zj0CAQYIKoZIzj0DAQcDQgAEO09wgXF+OPWbrY9KXp87GM6r1unbyE3Xu1Gzqnl8
M7gCS2b+36pgZKmuKzF82gsqRx5M19dK5W82z/QgZNd0DaNjMGEwHQYDVR0OBBYE
FJjpK17cJVOcFZoDqj6ZV+qg4DzIMB8GA1UdIwQYMBaAFJjpK17cJVOcFZoDqj6Z
V+qg4DzIMA8GA1UdEwEB/wQFMAMBAf8wDgYDVR0PAQH/BAQDAgEGMAoGCCqGSM49
BAMCA0gAMEUCIB0xJmzT5jU2hrhHnazNNruZADdLjp6f2Ekdcz6tgkRPAiEA0Mxe
RWDc6QG52R8YBZnhcBHlMGEtUngXNrinPScDz/0=
-----END CERTIFICATE-----"#;
const LEAF_PEM: &str = r#"-----BEGIN CERTIFICATE-----
MIIBvjCCAWOgAwIBAgIUZTGF36TQtFptACEXUaSakFVCGnswCgYIKoZIzj0EAwIw
GjEYMBYGA1UEAwwPbWluaWRleC10ZXN0LWNhMB4XDTI3MDEwMjExNTIyMVoXDTM2
MTIzMDExNTIyMVowFDESMBAGA1UEAwwJbG9jYWxob3N0MFkwEwYHKoZIzj0CAQYI
KoZIzj0DAQcDQgAEJuhNXtktrwtxh9FcwjbvlFM1dRCt4r2xS/9dhddXs+L9h1SR
ZSN6yAcBLG4syAwBdZ1CuxvUI4IAtfIp2GD+GKOBjDCBiTAaBgNVHREEEzARggls
b2NhbGhvc3SHBH8AAAEwCQYDVR0TBAIwADALBgNVHQ8EBAMCB4AwEwYDVR0lBAww
CgYIKwYBBQUHAwEwHQYDVR0OBBYEFEQMa6ycD+SIA0XM6in+hyhbhw9FMB8GA1Ud
IwQYMBaAFJjpK17cJVOcFZoDqj6ZV+qg4DzIMAoGCCqGSM49BAMCA0kAMEYCIQDq
Bzljswz+LmKhRwf4x6PTyJKUjHAVOVp91vIevwKn+wIhAONbBFH4dAGA2kpYZNoU
kkkaaKA9pCAMLRYF7252KdBd
-----END CERTIFICATE-----"#;
const LEAF_KEY_PEM: &str = r#"-----BEGIN PRIVATE KEY-----
MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgiOkLkjDRvSes0Ocr
AmRYnIkHyzHMHvqGjHYMft7zB4ihRANCAAQm6E1e2S2vC3GH0VzCNu+UUzV1EK3i
vbFL/12F11ez4v2HVJFlI3rIBwEsbizIDAF1nUK7G9QjggC18inYYP4Y
-----END PRIVATE KEY-----"#;

fn test_ca_der() -> Vec<u8> {
    let mut reader = BufReader::new(CA_PEM.as_bytes());
    let certs: Vec<CertificateDer<'static>> = rustls_pemfile::certs(&mut reader)
        .map(|c| c.unwrap())
        .collect();
    certs[0].to_vec()
}

fn trusted_client(timeout: Duration) -> HttpClientState {
    HttpClientState::new()
        .with_der_roots(vec![test_ca_der()])
        .with_timeout(timeout)
        .with_max_redirects(5)
}

struct TlsServer {
    port: u16,
    requests: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
    join: Option<thread::JoinHandle<()>>,
}

impl TlsServer {
    fn start() -> Self {
        let certs: Vec<CertificateDer<'static>> =
            rustls_pemfile::certs(&mut BufReader::new(LEAF_PEM.as_bytes()))
                .map(|c| c.unwrap())
                .collect();
        let key: PrivateKeyDer<'static> =
            rustls_pemfile::private_key(&mut BufReader::new(LEAF_KEY_PEM.as_bytes()))
                .unwrap()
                .unwrap();
        #[allow(deprecated)]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let mut config = ServerConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13])
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(certs, key)
            .unwrap();
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        let config = Arc::new(config);

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let server_stop = stop.clone();
        let requests = Arc::new(AtomicUsize::new(0));
        let server_requests = requests.clone();
        let join = thread::spawn(move || {
            while !server_stop.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((tcp, _)) => {
                        let _ = tcp.set_nonblocking(false);
                        let cfg = config.clone();
                        let reqs = server_requests.clone();
                        thread::spawn(move || serve_connection(tcp, cfg, reqs));
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            port,
            requests,
            stop,
            join: Some(join),
        }
    }

    fn request_count(&self) -> usize {
        self.requests.load(Ordering::Relaxed)
    }

    fn shutdown(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

fn serve_connection(tcp: TcpStream, config: Arc<ServerConfig>, requests: Arc<AtomicUsize>) {
    let _ = tcp.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = tcp.set_write_timeout(Some(Duration::from_secs(10)));
    let mut tcp = tcp;
    let mut conn = match ServerConnection::new(config) {
        Ok(c) => c,
        Err(_) => return,
    };
    while conn.is_handshaking() {
        if conn.complete_io(&mut tcp).is_err() {
            return;
        }
    }
    let stream = StreamOwned::new(conn, tcp);
    let mut reader = BufReader::new(stream);
    let mut head = Vec::new();
    let mut line = Vec::new();
    loop {
        line.clear();
        match reader.read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        head.extend_from_slice(&line);
        if line == b"\r\n" || line == b"\n" {
            break;
        }
    }
    requests.fetch_add(1, Ordering::Relaxed);
    let head_str = String::from_utf8_lossy(&head).to_string();
    let mut lines = head_str.split("\r\n");
    let request_line = lines.next().unwrap_or("");
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let path = parts.next().unwrap_or("/").to_string();
    let mut content_length = 0usize;
    for l in lines {
        if let Some((name, value)) = l.split_once(':') {
            if name.eq_ignore_ascii_case("content-length") {
                content_length = value.trim().parse().unwrap_or(0);
            }
        }
    }
    let mut body = vec![0u8; content_length];
    if content_length > 0 && reader.read_exact(&mut body).is_err() {
        return;
    }
    let mut stream = reader.into_inner();
    let response: Vec<u8> = match (method.as_str(), path.as_str()) {
        ("GET", "/hello") => build_response(
            200,
            "OK",
            &[("Content-Type", "text/plain"), ("Connection", "close")],
            b"hello from m8 https",
        ),
        ("POST", "/echo") => build_response(
            201,
            "Created",
            &[
                ("Content-Type", "application/octet-stream"),
                ("X-Method", "POST"),
                ("Connection", "close"),
            ],
            &body,
        ),
        ("GET", "/chunked") => {
            let mut r = Vec::new();
            r.extend_from_slice(b"HTTP/1.1 200 OK\r\n");
            r.extend_from_slice(b"Transfer-Encoding: chunked\r\n");
            r.extend_from_slice(b"Content-Type: text/plain\r\n");
            r.extend_from_slice(b"Connection: close\r\n\r\n");
            r.extend_from_slice(b"9\r\nchunk-one\r\n");
            r.extend_from_slice(b"9\r\nchunk-two\r\n");
            r.extend_from_slice(b"0\r\n\r\n");
            r
        }
        ("GET", "/close-body") => {
            let mut r = Vec::new();
            r.extend_from_slice(b"HTTP/1.1 200 OK\r\n");
            r.extend_from_slice(b"Connection: close\r\n\r\n");
            r.extend_from_slice(b"eof-delimited-body");
            r
        }
        ("GET", "/redirect") => build_response(
            302,
            "Found",
            &[("Location", "/hello"), ("Connection", "close")],
            b"",
        ),
        ("GET", "/redirect-http") => build_response(
            302,
            "Found",
            &[("Location", "http://127.0.0.1:1/plain"), ("Connection", "close")],
            b"",
        ),
        ("GET", "/redirect-loop") => build_response(
            302,
            "Found",
            &[("Location", "/redirect-loop"), ("Connection", "close")],
            b"",
        ),
        ("POST", "/redirect-303") => build_response(
            303,
            "See Other",
            &[("Location", "/hello"), ("Connection", "close")],
            b"",
        ),
        ("GET", "/slow") => {
            thread::sleep(Duration::from_millis(700));
            build_response(
                200,
                "OK",
                &[("Connection", "close")],
                b"slow-body",
            )
        }
        _ => build_response(404, "Not Found", &[("Connection", "close")], b"not found"),
    };
    if stream.write_all(&response).is_err() {
        return;
    }
    let _ = stream.flush();
    stream.conn.send_close_notify();
    let _ = stream.flush();
}

fn build_response(status: u16, reason: &str, headers: &[(&str, &str)], body: &[u8]) -> Vec<u8> {
    let mut r = Vec::new();
    r.extend_from_slice(format!("HTTP/1.1 {status} {reason}\r\n").as_bytes());
    for (n, v) in headers {
        r.extend_from_slice(format!("{n}: {v}\r\n").as_bytes());
    }
    r.extend_from_slice(format!("Content-Length: {}\r\n\r\n", body.len()).as_bytes());
    r.extend_from_slice(body);
    r
}

#[test]
fn https_tls13_get_post_chunked_and_redirects() {
    let server = TlsServer::start();
    let port = server.port;
    let mut client = trusted_client(Duration::from_secs(5));

    let resp = client
        .get(&format!("https://127.0.0.1:{port}/hello"))
        .expect("HTTPS GET");
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body, b"hello from m8 https");
    assert_eq!(resp.header("Content-Type"), Some("text/plain"));
    assert_eq!(client.requests_sent, 1);

    let resp = client
        .post(
            &format!("https://127.0.0.1:{port}/echo"),
            "application/octet-stream",
            b"payload-123",
        )
        .expect("HTTPS POST");
    assert_eq!(resp.status, 201);
    assert_eq!(resp.body, b"payload-123");
    assert_eq!(resp.header("x-method"), Some("POST"));

    let resp = client
        .get(&format!("https://127.0.0.1:{port}/chunked"))
        .expect("chunked HTTPS GET");
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body, b"chunk-onechunk-two");

    let resp = client
        .get(&format!("https://127.0.0.1:{port}/close-body"))
        .expect("close-delimited HTTPS GET");
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body, b"eof-delimited-body");

    let resp = client
        .get(&format!("https://127.0.0.1:{port}/redirect"))
        .expect("redirecting HTTPS GET");
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body, b"hello from m8 https");

    // 302/303 on POST becomes a GET and drops the body.
    let resp = client
        .post(
            &format!("https://127.0.0.1:{port}/redirect-303"),
            "text/plain",
            b"ignored",
        )
        .expect("303 redirecting HTTPS POST");
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body, b"hello from m8 https");

    let resp = client
        .get(&format!("https://127.0.0.1:{port}/missing"))
        .expect("404 HTTPS GET");
    assert_eq!(resp.status, 404);
    assert!(!resp.is_success());

    assert!(server.request_count() >= 7);
    server.shutdown();
}

#[test]
fn https_redirects_do_not_downgrade_or_loop() {
    let server = TlsServer::start();
    let port = server.port;
    let mut client = trusted_client(Duration::from_secs(5));

    let err = client
        .get(&format!("https://127.0.0.1:{port}/redirect-http"))
        .expect_err("https -> http redirect must be refused");
    let msg = format!("{err:#}");
    assert!(msg.contains("downgrade"), "unexpected error: {msg}");

    let err = client
        .get(&format!("https://127.0.0.1:{port}/redirect-loop"))
        .expect_err("redirect loop must fail");
    let msg = format!("{err:#}");
    assert!(msg.contains("redirect"), "unexpected error: {msg}");

    // With redirect following disabled the 302 is returned verbatim.
    let mut no_follow = trusted_client(Duration::from_secs(5)).with_max_redirects(0);
    let resp = no_follow
        .get(&format!("https://127.0.0.1:{port}/redirect"))
        .expect("non-following GET");
    assert_eq!(resp.status, 302);
    assert_eq!(resp.header("location"), Some("/hello"));

    server.shutdown();
}

#[test]
fn https_rejects_untrusted_certificate_and_wrong_host() {
    let server = TlsServer::start();
    let port = server.port;

    // Default webpki roots do not trust the ephemeral test CA.
    let mut default_client = HttpClientState::new().with_timeout(Duration::from_secs(5));
    let err = default_client
        .get(&format!("https://127.0.0.1:{port}/hello"))
        .expect_err("untrusted cert must be rejected");
    let msg = format!("{err:#}");
    assert!(
        msg.to_lowercase().contains("certificate")
            || msg.to_lowercase().contains("handshake")
            || msg.to_lowercase().contains("unknown issuer"),
        "unexpected error: {msg}"
    );

    // Trusting the CA is not enough for a host name outside the cert SANs.
    // Resolve `wrong.example` to the loopback listener through net_dns and
    // verify the requested name during the TLS handshake, which must fail.
    use minidex_m8::net_dns::{DnsResolver, HostsFile};
    let hosts = HostsFile::parse("127.0.0.1 wrong.example\n");
    let resolver = DnsResolver::local(hosts);
    let mut client = trusted_client(Duration::from_secs(5)).with_resolver(resolver);
    let _ = client
        .get(&format!("https://localhost:{port}/hello"))
        .expect("localhost SAN works");
    let err = client
        .get(&format!("https://wrong.example:{port}/hello"))
        .expect_err("non-SAN host must be rejected");
    let msg = format!("{err:#}");
    assert!(
        msg.to_lowercase().contains("certificate")
            || msg.to_lowercase().contains("handshake")
            || msg.to_lowercase().contains("name"),
        "expected TLS verification failure, got: {msg}"
    );

    server.shutdown();
}

#[test]
fn timeout_is_reported_and_plain_http_still_works() {
    let server = TlsServer::start();
    let port = server.port;
    let mut client = trusted_client(Duration::from_millis(150));
    let started = Instant::now();
    let err = client
        .get(&format!("https://127.0.0.1:{port}/slow"))
        .expect_err("timed out request must fail");
    let msg = format!("{err:#}");
    assert!(
        msg.to_lowercase().contains("timed out")
            || msg.to_lowercase().contains("would block")
            || msg.to_lowercase().contains("timeout"),
        "unexpected timeout error: {msg}"
    );
    assert!(started.elapsed() < Duration::from_secs(3));
    server.shutdown();

    // Plain HTTP remains supported.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let plain_port = listener.local_addr().unwrap().port();
    let srv = thread::spawn(move || {
        for _ in 0..2 {
            if let Ok((mut sock, _)) = listener.accept() {
                let mut req = [0u8; 512];
                let _ = sock.read(&mut req);
                let resp = if req.windows(7).any(|w| w == b"/chunk?") {
                    b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n5\r\nplain\r\n0\r\n\r\n".to_vec()
                } else {
                    b"HTTP/1.1 200 OK\r\nContent-Length: 11\r\nConnection: close\r\n\r\nplain-http!".to_vec()
                };
                let _ = sock.write_all(&resp);
            }
        }
    });
    let mut plain = HttpClientState::new().with_timeout(Duration::from_secs(5));
    let resp = plain
        .get(&format!("http://127.0.0.1:{plain_port}/health"))
        .unwrap();
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body, b"plain-http!");
    let resp = plain
        .get(&format!("http://127.0.0.1:{plain_port}/chunk?"))
        .unwrap();
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body, b"plain");
    srv.join().unwrap();
}
