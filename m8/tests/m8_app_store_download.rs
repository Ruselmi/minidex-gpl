// SPDX-License-Identifier: GPL-3.0-or-later
//! Integration tests for real APK downloads in `app_store`, exercised against
//! a local rustls TLS 1.3 server (ephemeral test CA) and a plain HTTP server.

use minidex_m8::app_store::{safe_file_name, sha256_hex, AppSource, AppStoreManager};
use minidex_m8::net_http::HttpClientState;

use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::{ServerConfig, ServerConnection, StreamOwned};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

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

const APK_BYTES: &[u8] = b"PK\x03\x04minidex-fake-apk-payload-\x01\x02\x03\x04-end";

fn test_ca_der() -> Vec<u8> {
    let mut reader = BufReader::new(CA_PEM.as_bytes());
    let certs: Vec<CertificateDer<'static>> = rustls_pemfile::certs(&mut reader)
        .map(|c| c.unwrap())
        .collect();
    certs[0].to_vec()
}

fn trusted_client() -> HttpClientState {
    HttpClientState::new()
        .with_der_roots(vec![test_ca_der()])
        .with_timeout(Duration::from_secs(5))
}

struct ApkServer {
    port: u16,
    requests: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
    join: Option<thread::JoinHandle<()>>,
}

impl ApkServer {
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
                        thread::spawn(move || serve(tcp, cfg, reqs));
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

fn serve(tcp: TcpStream, config: Arc<ServerConfig>, requests: Arc<AtomicUsize>) {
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
    let request_line = head_str.lines().next().unwrap_or("");
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let path = parts.next().unwrap_or("/");
    let mut stream = reader.into_inner();
    let response: Vec<u8> = match (method, path) {
        ("GET", "/apk/example.apk") => build_response(
            200,
            "OK",
            &[
                ("Content-Type", "application/vnd.android.package-archive"),
                ("Connection", "close"),
            ],
            APK_BYTES,
        ),
        ("GET", "/apk/redirect.apk") => build_response(
            302,
            "Found",
            &[
                ("Location", "/apk/example.apk"),
                ("Connection", "close"),
            ],
            b"",
        ),
        ("GET", "/apk/chunked.apk") => {
            let mut r = Vec::new();
            r.extend_from_slice(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n");
            let (a, b) = APK_BYTES.split_at(8);
            r.extend_from_slice(format!("{:x}\r\n", a.len()).as_bytes());
            r.extend_from_slice(a);
            r.extend_from_slice(b"\r\n");
            r.extend_from_slice(format!("{:x}\r\n", b.len()).as_bytes());
            r.extend_from_slice(b);
            r.extend_from_slice(b"\r\n0\r\n\r\n");
            r
        }
        ("GET", "/apk/missing.apk") => {
            build_response(404, "Not Found", &[("Connection", "close")], b"missing")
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

fn unique_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!(
        "minidex-m8-store-{tag}-{}-{nanos}",
        std::process::id()
    ))
}

#[test]
fn sha256_known_vectors() {
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(sha256_hex(APK_BYTES), sha256_hex(APK_BYTES));
    assert_eq!(sha256_hex(APK_BYTES).len(), 64);
}

#[test]
fn app_store_downloads_apk_over_https_with_sha_and_idempotent_cache() {
    let server = ApkServer::start();
    let port = server.port;
    let dir = unique_dir("https-cache");
    let sha = sha256_hex(APK_BYTES);

    let mut store = AppStoreManager::new();
    let added = store.parse_fdroid_repo_lines(&format!(
        "com.example.tool|Example Tool|1.2.3|https://127.0.0.1:{port}/apk/example.apk|{sha}\n"
    ));
    assert_eq!(added, 1);
    let mut client = trusted_client();

    let dl = store
        .download_apk_with(&mut client, "com.example.tool", &dir, None, false)
        .expect("HTTPS APK download");
    assert_eq!(dl.source, AppSource::FDroid);
    assert_eq!(dl.package_id, "com.example.tool");
    assert_eq!(dl.version, "1.2.3");
    assert_eq!(dl.bytes, APK_BYTES.len() as u64);
    assert_eq!(dl.sha256, sha);
    assert!(!dl.from_cache);
    assert!(dl.verified);
    assert_eq!(dl.dest_path, dir.join("com.example.tool-1.2.3.apk"));
    assert_eq!(std::fs::read(&dl.dest_path).unwrap(), APK_BYTES);
    assert_eq!(server.request_count(), 1);
    assert_eq!(client.requests_sent, 1);
    assert!(store.failures().is_empty());
    assert_eq!(store.download_attempts(), 1);

    // Second call is served from the on-disk cache without touching the network.
    let cached = store
        .download_apk_with(&mut client, "com.example.tool", &dir, None, false)
        .expect("cached APK");
    assert!(cached.from_cache);
    assert!(cached.verified);
    assert_eq!(cached.dest_path, dl.dest_path);
    assert_eq!(cached.sha256, sha);
    assert_eq!(server.request_count(), 1);
    assert_eq!(client.requests_sent, 1);
    assert_eq!(store.cache_hits(), 1);
    assert_eq!(store.download_attempts(), 2);
    assert_eq!(store.last_download("com.example.tool").map(|d| d.from_cache), Some(true));

    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn app_store_download_follows_redirects_and_chunked_transfer() {
    let server = ApkServer::start();
    let port = server.port;
    let dir = unique_dir("redirect-chunked");
    let sha = sha256_hex(APK_BYTES);

    let mut store = AppStoreManager::new();
    store.parse_fdroid_repo_lines(&format!(
        "com.example.redirect|Redirect|1.0|https://127.0.0.1:{port}/apk/redirect.apk|{sha}\ncom.example.chunked|Chunked|2.0|https://127.0.0.1:{port}/apk/chunked.apk\n"
    ));
    let mut client = trusted_client();

    let redirected = store
        .download_apk_with(&mut client, "com.example.redirect", &dir, None, false)
        .expect("redirected APK download");
    assert_eq!(redirected.bytes, APK_BYTES.len() as u64);
    assert_eq!(redirected.sha256, sha);
    assert!(redirected.verified);
    assert_eq!(std::fs::read(&redirected.dest_path).unwrap(), APK_BYTES);

    let chunked = store
        .download_apk_with(&mut client, "com.example.chunked", &dir, None, false)
        .expect("chunked APK download");
    assert_eq!(chunked.bytes, APK_BYTES.len() as u64);
    assert_eq!(chunked.sha256, sha);
    assert!(!chunked.verified);
    assert_eq!(std::fs::read(&chunked.dest_path).unwrap(), APK_BYTES);

    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn app_store_rejects_sha_mismatch_and_records_failures() {
    let server = ApkServer::start();
    let port = server.port;
    let dir = unique_dir("sha-mismatch");
    let sha = sha256_hex(APK_BYTES);
    let wrong = "0".repeat(64);

    let mut store = AppStoreManager::new();
    store.parse_fdroid_repo_lines(&format!(
        "com.example.tool|Example Tool|1.2.3|https://127.0.0.1:{port}/apk/example.apk|{wrong}\n"
    ));
    let mut client = trusted_client();

    let err = store
        .download_apk_with(&mut client, "com.example.tool", &dir, None, false)
        .expect_err("SHA-256 mismatch must fail");
    assert!(format!("{err:#}").contains("SHA-256 mismatch"));
    let dest = dir.join("com.example.tool-1.2.3.apk");
    assert!(!dest.exists(), "mismatched APK must not be finalized on disk");
    assert_eq!(store.failures().len(), 1);
    let failure = &store.failures()[0];
    assert_eq!(failure.package_id, "com.example.tool");
    assert!(failure.url.ends_with("/apk/example.apk"));
    assert!(failure.error.contains("SHA-256 mismatch"));
    assert!(store.last_download("com.example.tool").is_none());

    // HTTP error status is also a recorded failure.
    store.parse_fdroid_repo_lines(&format!(
        "com.example.missing|Missing|1.0|https://127.0.0.1:{port}/apk/missing.apk\n"
    ));
    let err = store
        .download_apk_with(&mut client, "com.example.missing", &dir, None, false)
        .expect_err("404 must fail");
    assert!(format!("{err:#}").contains("404"), "{err:#}");
    assert_eq!(store.failures().len(), 2);
    assert!(store.failures()[1].error.contains("404"));
    assert!(!dir.join("com.example.missing-1.0.apk").exists());

    // Unknown package fails and is recorded without touching the network.
    let err = store
        .download_apk_with(&mut client, "com.example.unknown", &dir, None, false)
        .expect_err("unknown package must fail");
    assert!(format!("{err:#}").contains("not found"));
    assert_eq!(store.failures().len(), 3);
    assert_eq!(store.download_attempts(), 3);

    // Correcting the digest allows the download to succeed.
    assert!(store.set_entry_sha256("com.example.tool", Some(&sha)));
    let dl = store
        .download_apk_with(&mut client, "com.example.tool", &dir, None, false)
        .expect("download with corrected digest");
    assert!(dl.verified);
    assert_eq!(dl.sha256, sha);
    assert_eq!(std::fs::read(&dl.dest_path).unwrap(), APK_BYTES);

    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn app_store_rejects_http_urls_unless_explicitly_allowed() {
    let dir = unique_dir("http-reject");
    let mut store = AppStoreManager::new();
    store.parse_fdroid_repo_lines(
        "com.example.insecure|Insecure|1.0|http://127.0.0.1:1/app.apk\n",
    );
    let mut client = trusted_client();
    let err = store
        .download_apk_with(&mut client, "com.example.insecure", &dir, None, false)
        .expect_err("http URL must be refused by default");
    assert!(format!("{err:#}").contains("insecure"), "{err:#}");
    assert_eq!(store.failures().len(), 1);
    assert!(store.failures()[0].error.contains("http://"));
    assert!(!dir.join("com.example.insecure-1.0.apk").exists());

    // Opt-in plain HTTP server.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let srv = thread::spawn(move || {
        if let Ok((mut sock, _)) = listener.accept() {
            let mut req = [0u8; 512];
            let _ = sock.read(&mut req);
            let mut resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                APK_BYTES.len()
            )
            .into_bytes();
            resp.extend_from_slice(APK_BYTES);
            let _ = sock.write_all(&resp);
        }
    });

    let mut store = AppStoreManager::new();
    store.set_allow_insecure_http(true);
    assert!(store.allow_insecure_http());
    let sha = sha256_hex(APK_BYTES);
    store.parse_fdroid_repo_lines(&format!(
        "com.example.plain|Plain|1.0|http://127.0.0.1:{port}/app.apk|{sha}\n"
    ));
    let mut plain_client = HttpClientState::new().with_timeout(Duration::from_secs(5));
    let dl = store
        .download_apk_with(&mut plain_client, "com.example.plain", &dir, None, false)
        .expect("explicitly allowed HTTP download");
    assert_eq!(dl.sha256, sha);
    assert!(dl.verified);
    srv.join().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn app_store_plan_uses_safe_file_names_against_traversal() {
    let dest_dir = std::path::Path::new("downloads");
    let mut store = AppStoreManager::new();
    store.parse_fdroid_repo_lines(
        "../../evil|Evil|../1.0|https://example.test/evil.apk\n",
    );
    let plan = store.plan_download("../../evil", dest_dir).unwrap();
    assert_eq!(plan.dest_path.parent(), Some(dest_dir));
    let name = plan.dest_path.file_name().unwrap().to_string_lossy().to_string();
    assert!(!name.contains('/') && !name.contains('\\'), "unsafe name: {name}");
    assert!(name.ends_with(".apk"));
    assert!(!name.starts_with('.'));

    for raw in [
        "../../etc/passwd",
        "..",
        ".",
        "com.example/../../x",
        "a\\b:c*d?e",
        "",
        "org.fdroid.fdroid",
    ] {
        let safe = safe_file_name(raw);
        assert!(!safe.is_empty());
        assert!(!safe.contains('/') && !safe.contains('\\') && !safe.contains(':'));
        assert!(!safe.starts_with('.'));
        assert!(!safe.contains('\0'));
    }
    assert_eq!(safe_file_name("org.fdroid.fdroid"), "org.fdroid.fdroid");
    assert_eq!(safe_file_name("1.2.3"), "1.2.3");
}
