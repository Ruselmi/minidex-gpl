// SPDX-License-Identifier: GPL-3.0-or-later
//! Integration tests for the M8 TLS 1.3/HTTPS client and SQLite wrapper/HLE facade.

use minidex_m8::arm64_jit::Arm64CpuState;
use minidex_m8::memory::GuestMemory;
use minidex_m8::tls_sqlite::*;

use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::{ServerConfig, ServerConnection, StreamOwned};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

// Fixtures generated for this test only: an ephemeral test CA and a leaf
// certificate for DNS:localhost / IP:127.0.0.1 (valid until 2036).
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

fn trusted_config() -> TlsConfig {
    TlsConfig::with_der_roots(vec![test_ca_der()]).unwrap()
}

fn spawn_tls_server() -> (u16, Arc<AtomicBool>, thread::JoinHandle<()>) {
    let certs: Vec<CertificateDer<'static>> =
        rustls_pemfile::certs(&mut BufReader::new(LEAF_PEM.as_bytes()))
            .map(|c| c.unwrap())
            .collect();
    let key: PrivateKeyDer<'static> =
        rustls_pemfile::private_key(&mut BufReader::new(LEAF_KEY_PEM.as_bytes()))
            .unwrap()
            .unwrap();
    let mut config = ServerConfig::builder_with_protocol_versions(&[&rustls::version::TLS13])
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
    let join = thread::spawn(move || {
        while !server_stop.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((tcp, _)) => {
                    let _ = tcp.set_nonblocking(false);
                    let cfg = config.clone();
                    thread::spawn(move || serve_connection(tcp, cfg));
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(5));
                }
                Err(_) => break,
            }
        }
    });
    (port, stop, join)
}

fn serve_connection(tcp: TcpStream, config: Arc<ServerConfig>) {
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
            &[
                ("Content-Type", "text/plain"),
                ("X-Test", "yes"),
                ("Connection", "close"),
            ],
            b"hello over tls",
        ),
        ("POST", "/echo") => build_response(
            201,
            "Created",
            &[
                ("Content-Type", "application/octet-stream"),
                ("Connection", "close"),
            ],
            &body,
        ),
        ("GET", "/chunked") => {
            let mut r = Vec::new();
            r.extend_from_slice(b"HTTP/1.1 200 OK\r\n");
            r.extend_from_slice(b"Transfer-Encoding: chunked\r\n");
            r.extend_from_slice(b"Connection: close\r\n\r\n");
            r.extend_from_slice(b"9\r\nchunk-one\r\n");
            r.extend_from_slice(b"9\r\nchunk-two\r\n");
            r.extend_from_slice(b"0\r\n\r\n");
            r
        }
        ("GET", "/redirect") => build_response(
            302,
            "Found",
            &[("Location", "/hello"), ("Connection", "close")],
            b"",
        ),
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
fn tls13_stream_negotiates_and_get_post_roundtrip() {
    let (port, stop, join) = spawn_tls_server();
    let result = std::panic::catch_unwind(|| {
        // Direct stream: verify real TLS 1.3 negotiation, not just an HTTP round trip.
        let mut stream = TlsStream::connect("localhost", port, &trusted_config(), Duration::from_secs(5))
            .expect("TLS handshake against local test server");
        assert!(stream.is_tls13(), "expected TLS 1.3, got {:?}", stream.protocol_version());
        assert_eq!(stream.protocol_version(), Some(rustls::ProtocolVersion::TLSv1_3));
        assert_eq!(stream.alpn_protocol(), Some(&b"http/1.1"[..]));
        assert!(stream.cipher_suite().is_some());
        assert!(stream.peer_certificate_count() >= 1);
        assert_eq!(stream.host(), "localhost");
        stream.shutdown();

        let client = HttpsClient::with_config(trusted_config()).timeout(Duration::from_secs(5));

        let resp = client
            .get(&format!("https://localhost:{port}/hello"))
            .expect("HTTPS GET");
        assert_eq!(resp.status, 200);
        assert_eq!(resp.reason, "OK");
        assert_eq!(resp.text(), "hello over tls");
        assert_eq!(resp.header("content-type"), Some("text/plain"));
        assert_eq!(resp.header("X-TEST"), Some("yes"));
        assert!(resp.is_success());

        let resp = client
            .post(&format!("https://localhost:{port}/echo"), "text/plain", b"payload-123")
            .expect("HTTPS POST");
        assert_eq!(resp.status, 201);
        assert_eq!(resp.body, b"payload-123");
        assert_eq!(resp.header("content-type"), Some("application/octet-stream"));
    });
    stop.store(true, Ordering::Relaxed);
    join.join().unwrap();
    if let Err(payload) = result {
        std::panic::resume_unwind(payload);
    }
}

#[test]
fn https_chunked_and_redirects() {
    let (port, stop, join) = spawn_tls_server();
    let result = std::panic::catch_unwind(|| {
        let client = HttpsClient::with_config(trusted_config()).timeout(Duration::from_secs(5));

        let resp = client
            .get(&format!("https://localhost:{port}/chunked"))
            .expect("chunked HTTPS GET");
        assert_eq!(resp.status, 200);
        assert_eq!(resp.text(), "chunk-onechunk-two");

        let resp = client
            .get(&format!("https://localhost:{port}/redirect"))
            .expect("redirecting HTTPS GET");
        assert_eq!(resp.status, 200);
        assert_eq!(resp.text(), "hello over tls");

        let no_follow = HttpsClient::with_config(trusted_config())
            .timeout(Duration::from_secs(5))
            .follow_redirects(0);
        let resp = no_follow
            .get(&format!("https://localhost:{port}/redirect"))
            .expect("non-following HTTPS GET");
        assert_eq!(resp.status, 302);
        assert_eq!(resp.header("location"), Some("/hello"));
        assert!(resp.is_redirect());

        let resp = client
            .get(&format!("https://localhost:{port}/missing"))
            .expect("404 HTTPS GET");
        assert_eq!(resp.status, 404);
        assert!(!resp.is_success());
    });
    stop.store(true, Ordering::Relaxed);
    join.join().unwrap();
    if let Err(payload) = result {
        std::panic::resume_unwind(payload);
    }
}

#[test]
fn https_rejects_untrusted_certificate_and_closed_port() {
    let (port, stop, join) = spawn_tls_server();
    let result = std::panic::catch_unwind(|| {
        // Default webpki roots must NOT trust our ephemeral test CA.
        let default_client = HttpsClient::new().timeout(Duration::from_secs(5));
        let err = default_client
            .get(&format!("https://localhost:{port}/hello"))
            .expect_err("untrusted self-signed CA must fail verification");
        let text = err.to_string().to_ascii_lowercase();
        assert!(
            text.contains("certificate") || text.contains("unknown") || text.contains("invalid"),
            "unexpected verification error: {err}"
        );
        // A trust-anchor mismatch is never reported as success.
        assert!(!matches!(err, TlsError::UnsupportedScheme(_)));

        // Closed local port: bind then drop so the port is (almost certainly) free.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let closed_port = listener.local_addr().unwrap().port();
        drop(listener);
        let err = HttpsClient::with_config(trusted_config())
            .timeout(Duration::from_secs(2))
            .get(&format!("https://localhost:{closed_port}/hello"))
            .expect_err("connection to closed port must fail");
        assert!(matches!(err, TlsError::Io(_) | TlsError::Dns(_)), "unexpected error: {err}");
    });
    stop.store(true, Ordering::Relaxed);
    join.join().unwrap();
    if let Err(payload) = result {
        std::panic::resume_unwind(payload);
    }
}

#[test]
fn https_url_parsing_and_errors() {
    let url = HttpsUrl::parse("https://example.com/a/b?x=1#frag").unwrap();
    assert_eq!(url.host, "example.com");
    assert_eq!(url.port, 443);
    assert_eq!(url.path, "/a/b?x=1");
    assert_eq!(url.host_header(), "example.com");

    let url = HttpsUrl::parse("https://example.com:8443").unwrap();
    assert_eq!(url.port, 8443);
    assert_eq!(url.path, "/");
    assert_eq!(url.host_header(), "example.com:8443");

    let url = HttpsUrl::parse("https://[::1]:9443/x").unwrap();
    assert_eq!(url.host, "::1");
    assert_eq!(url.port, 9443);
    assert_eq!(url.host_header(), "[::1]:9443");

    let url = HttpsUrl::parse("https://example.com?q=1").unwrap();
    assert_eq!(url.path, "/?q=1");

    assert!(matches!(HttpsUrl::parse("http://example.com/"), Err(TlsError::UnsupportedScheme(_))));
    assert!(matches!(HttpsUrl::parse("example.com"), Err(TlsError::InvalidUrl(_))));
    assert!(matches!(HttpsUrl::parse("https://"), Err(TlsError::InvalidUrl(_))));
    assert!(matches!(HttpsUrl::parse("https://host:notaport/"), Err(TlsError::InvalidUrl(_))));

    let err = https_get("http://example.com/").unwrap_err();
    assert!(matches!(err, TlsError::UnsupportedScheme(_)));
    assert!(err.to_string().contains("scheme"));

    let err = TlsConfig::with_der_roots(Vec::<Vec<u8>>::new())
        .err()
        .expect("empty root list must be rejected");
    assert!(matches!(err, TlsError::Protocol(_)));
}

fn guest_cstr(mem: &mut GuestMemory, s: &str) -> u64 {
    let va = mem.malloc_simple(s.len() as u64 + 1);
    mem.write_cstr(va, s).unwrap();
    va
}

#[test]
fn sqlite_wrapper_crud_and_transactions() {
    let mut conn = SqliteConnection::open_in_memory().expect("bundled SQLite must open in-memory db");
    assert_eq!(conn.changes(), 0);
    assert!(conn.is_autocommit());

    conn.exec(
        "CREATE TABLE items(id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL UNIQUE, score REAL, payload BLOB);",
    )
    .unwrap();

    let changed = conn
        .execute(
            "INSERT INTO items(name, score, payload) VALUES (?1, ?2, ?3)",
            &[
                SqliteValue::Text("alpha".into()),
                SqliteValue::Real(1.5),
                SqliteValue::Blob(vec![1, 2, 3, 4]),
            ],
        )
        .unwrap();
    assert_eq!(changed, 1);
    assert_eq!(conn.changes(), 1);
    assert_eq!(conn.last_insert_rowid(), 1);

    conn.execute(
        "INSERT INTO items(name, score, payload) VALUES (?1, ?2, ?3)",
        &[("beta").into(), 2.25.into(), SqliteValue::Null],
    )
    .unwrap();
    assert_eq!(conn.last_insert_rowid(), 2);

    // query + column access
    let result = conn
        .query("SELECT id, name, score, payload FROM items ORDER BY id", &[])
        .unwrap();
    assert_eq!(
        result.column_names().iter().map(|s| s.as_str()).collect::<Vec<_>>(),
        vec!["id", "name", "score", "payload"]
    );
    assert_eq!(result.len(), 2);
    let row = result.row(0).unwrap();
    assert_eq!(row.column(0), Some(&SqliteValue::Integer(1)));
    assert_eq!(row.column_by_name("name"), Some(&SqliteValue::Text("alpha".into())));
    assert_eq!(row.column(2).and_then(|v| v.as_f64()), Some(1.5));
    assert_eq!(row.column(3).and_then(|v| v.as_blob()), Some(&[1u8, 2, 3, 4][..]));
    assert_eq!(result.column(1, 2), Some(&SqliteValue::Real(2.25)));
    assert!(result.column(1, 3).unwrap().is_null());

    // prepare + bind + query + column
    let mut stmt = conn
        .prepare("SELECT name, score FROM items WHERE score > ?1 ORDER BY score")
        .unwrap();
    assert_eq!(stmt.parameter_count(), 1);
    assert_eq!(stmt.column_count(), 2);
    stmt.bind(1, 1.0).unwrap();
    let mut rows = stmt.query().unwrap();
    assert_eq!(rows.column_names().iter().map(|s| s.as_str()).collect::<Vec<_>>(), vec!["name", "score"]);
    let first = rows.next().unwrap().unwrap();
    assert_eq!(first.column(0).and_then(|v| v.as_str()), Some("alpha"));
    let second = rows.next().unwrap().unwrap();
    assert_eq!(second.column(0).and_then(|v| v.as_str()), Some("beta"));
    assert!(rows.next().unwrap().is_none());
    drop(rows);
    drop(stmt);

    // update with bound parameters
    let updated = conn
        .execute("UPDATE items SET score = ?1 WHERE name = ?2", &[9.75.into(), "alpha".into()])
        .unwrap();
    assert_eq!(updated, 1);
    let one = conn
        .query_row("SELECT score FROM items WHERE name = ?1", &["alpha".into()])
        .unwrap()
        .unwrap();
    assert_eq!(one.column(0), Some(&SqliteValue::Real(9.75)));
    assert!(conn.query_row("SELECT 1 WHERE 0", &[]).unwrap().is_none());

    // unique constraint surfaces as a real SQLite error code
    let err = conn
        .execute("INSERT INTO items(name) VALUES (?1)", &["alpha".into()])
        .unwrap_err();
    assert_eq!(err.code(), SQLITE_CONSTRAINT, "unexpected error: {err}");
    assert_eq!(conn.query("SELECT COUNT(*) FROM items", &[]).unwrap().column(0, 0), Some(&SqliteValue::Integer(2)));

    // transaction commit
    {
        let tx = conn.transaction().unwrap();
        tx.execute("INSERT INTO items(name, score) VALUES (?1, ?2)", &["gamma".into(), 3.0.into()])
            .unwrap();
        let count = tx.query("SELECT COUNT(*) FROM items", &[]).unwrap();
        assert_eq!(count.column(0, 0), Some(&SqliteValue::Integer(3)));
        tx.commit().unwrap();
    }
    assert!(conn.is_autocommit());
    assert_eq!(
        conn.query("SELECT COUNT(*) FROM items", &[]).unwrap().column(0, 0),
        Some(&SqliteValue::Integer(3))
    );

    // transaction rollback reverts writes
    {
        let tx = conn.transaction().unwrap();
        tx.execute("DELETE FROM items", &[]).unwrap();
        tx.exec("UPDATE items SET name = 'x'").unwrap();
        tx.rollback().unwrap();
    }
    assert_eq!(
        conn.query("SELECT COUNT(*) FROM items", &[]).unwrap().column(0, 0),
        Some(&SqliteValue::Integer(3))
    );

    // dropping an uncommitted transaction also rolls back
    {
        let tx = conn.transaction().unwrap();
        tx.execute("DELETE FROM items", &[]).unwrap();
    }
    assert_eq!(
        conn.query("SELECT COUNT(*) FROM items", &[]).unwrap().column(0, 0),
        Some(&SqliteValue::Integer(3))
    );

    // syntax errors are reported, never swallowed
    assert!(conn.prepare("SELECT * FROM").is_err());
    assert!(conn.exec("NOT SQL").is_err());

    conn.close().unwrap();
}

#[test]
fn sqlite_file_database_roundtrip_and_unavailable_error_shape() {
    let mut path = std::env::temp_dir();
    let unique = format!(
        "minidex_m8_sqlite_{}_{}.db",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    path.push(unique);
    {
        let conn = SqliteConnection::open(&path).expect("open file db");
        conn.exec("CREATE TABLE kv(k TEXT PRIMARY KEY, v TEXT);").unwrap();
        conn.execute("INSERT INTO kv(k, v) VALUES (?1, ?2)", &["k1".into(), "v1".into()])
            .unwrap();
        conn.close().unwrap();
    }
    assert!(path.exists());
    {
        let ro = SqliteConnection::open_read_only(&path).unwrap();
        let value = ro
            .query_row("SELECT v FROM kv WHERE k = ?1", &["k1".into()])
            .unwrap()
            .unwrap();
        assert_eq!(value.column(0), Some(&SqliteValue::Text("v1".into())));
        let err = ro
            .execute("INSERT INTO kv(k, v) VALUES ('k2', 'v2')", &[])
            .unwrap_err();
        assert_eq!(err.code(), SQLITE_READONLY, "unexpected error: {err}");
    }
    let _ = std::fs::remove_file(&path);

    // Opening under a nonexistent directory must fail clearly, not fake success.
    let bad_dir = std::env::temp_dir().join("minidex_m8_no_such_dir_for_sqlite");
    let missing = bad_dir.join("nested").join("db.sqlite");
    let err = match SqliteConnection::open(&missing) {
        Ok(_) => panic!("opening a database in a missing directory must not succeed"),
        Err(e) => e,
    };
    assert!(matches!(err, SqliteError::Sqlite { .. } | SqliteError::Open(_)), "unexpected error: {err}");
    assert_ne!(err.code(), SQLITE_OK);

    // The Unavailable variant is a distinct, clearly worded error.
    let unavailable = SqliteError::Unavailable("no sqlite backend linked".into());
    assert!(unavailable.is_unavailable());
    assert_eq!(unavailable.code(), SQLITE_CANTOPEN);
    assert!(unavailable.to_string().contains("unavailable"));
    assert!(!sqlite_version().is_empty());
    assert!(sqlite_version_number() >= 3_000_000);
}

#[test]
fn sqlite_hle_facade_crud_bind_step_column_and_libversion() {
    let mut hle = SqliteHle::new();
    let mut mem = GuestMemory::new();
    let mut cpu = Arm64CpuState::default();

    let call = |hle: &mut SqliteHle, mem: &mut GuestMemory, sym: &str, args: &[u64]| -> u64 {
        hle.call(sym, args, mem)
            .unwrap_or_else(|| panic!("HLE facade must handle {sym}"))
    };

    // sqlite3_libversion returns a real version string from the bundled engine.
    let ver_va = call(&mut hle, &mut mem, "sqlite3_libversion", &[]);
    assert_ne!(ver_va, 0);
    let ver = mem.read_cstr(ver_va, 64).unwrap();
    assert_eq!(ver, sqlite_version());
    let ver_num = call(&mut hle, &mut mem, "sqlite3_libversion_number", &[]);
    assert_eq!(ver_num as i32, sqlite_version_number());

    // open :memory:
    let path_va = guest_cstr(&mut mem, ":memory:");
    let ppdb = mem.malloc_simple(8);
    let rc = call(&mut hle, &mut mem, "sqlite3_open_v2", &[path_va, ppdb, 0x6, 0]);
    assert_eq!(rc, SQLITE_OK as u64);
    let db = mem.read_u64(ppdb).unwrap();
    assert_ne!(db, 0);
    assert_eq!(hle.open_db_count(), 1);

    // exec DDL
    let ddl = guest_cstr(
        &mut mem,
        "CREATE TABLE people(id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL, score REAL, raw BLOB);",
    );
    assert_eq!(call(&mut hle, &mut mem, "sqlite3_exec", &[db, ddl, 0, 0, 0]), SQLITE_OK as u64);

    // prepare insert with bound parameters
    let ins_sql = guest_cstr(
        &mut mem,
        "INSERT INTO people(name, score, raw) VALUES (?1, ?2, ?3)",
    );
    let ppstmt = mem.malloc_simple(8);
    assert_eq!(
        call(&mut hle, &mut mem, "sqlite3_prepare_v2", &[db, ins_sql, u64::MAX /* -1 */, ppstmt, 0]),
        SQLITE_OK as u64
    );
    let stmt = mem.read_u64(ppstmt).unwrap();
    assert_ne!(stmt, 0);
    assert_eq!(hle.live_stmt_count(), 1);

    let name_va = guest_cstr(&mut mem, "alice");
    assert_eq!(
        call(&mut hle, &mut mem, "sqlite3_bind_text", &[stmt, 1, name_va, u64::MAX, 0]),
        SQLITE_OK as u64
    );
    call(&mut hle, &mut mem, "sqlite3_bind_double", &[stmt, 2, 9.5f64.to_bits()]);
    let blob = [7u8, 8, 9, 10];
    let blob_va = mem.malloc_simple(blob.len() as u64);
    mem.write_bytes(blob_va, &blob).unwrap();
    assert_eq!(
        call(&mut hle, &mut mem, "sqlite3_bind_blob", &[stmt, 3, blob_va, blob.len() as u64, 0]),
        SQLITE_OK as u64
    );
    assert_eq!(call(&mut hle, &mut mem, "sqlite3_step", &[stmt]), SQLITE_DONE as u64);
    assert_eq!(call(&mut hle, &mut mem, "sqlite3_finalize", &[stmt]), SQLITE_OK as u64);
    assert_eq!(hle.live_stmt_count(), 0);
    assert_eq!(call(&mut hle, &mut mem, "sqlite3_changes", &[db]), 1);

    // second row via reset + rebind
    assert_eq!(
        call(&mut hle, &mut mem, "sqlite3_prepare_v2", &[db, ins_sql, u64::MAX, ppstmt, 0]),
        SQLITE_OK as u64
    );
    let stmt = mem.read_u64(ppstmt).unwrap();
    let bob_va = guest_cstr(&mut mem, "bob");
    call(&mut hle, &mut mem, "sqlite3_bind_text", &[stmt, 1, bob_va, u64::MAX, 0]);
    call(&mut hle, &mut mem, "sqlite3_bind_double", &[stmt, 2, 1.25f64.to_bits()]);
    call(&mut hle, &mut mem, "sqlite3_bind_null", &[stmt, 3]);
    assert_eq!(hle.call("sqlite3_bind_parameter_count", &[stmt], &mut mem), Some(3));
    // Use the register-level dispatch for step to exercise the facade entry point.
    cpu.x[0] = stmt;
    assert!(hle.dispatch("sqlite3_step", &mut cpu, &mut mem));
    assert_eq!(cpu.x[0], SQLITE_DONE as u64);
    assert_eq!(call(&mut hle, &mut mem, "sqlite3_finalize", &[stmt]), SQLITE_OK as u64);
    assert_eq!(call(&mut hle, &mut mem, "sqlite3_changes", &[db]), 1);

    // query rows and inspect columns
    let sel_sql = guest_cstr(
        &mut mem,
        "SELECT id, name, score, raw FROM people ORDER BY id",
    );
    assert_eq!(
        call(&mut hle, &mut mem, "sqlite3_prepare_v2", &[db, sel_sql, u64::MAX, ppstmt, 0]),
        SQLITE_OK as u64
    );
    let sel = mem.read_u64(ppstmt).unwrap();
    assert_eq!(call(&mut hle, &mut mem, "sqlite3_column_count", &[sel]), 4);
    let cname = call(&mut hle, &mut mem, "sqlite3_column_name", &[sel, 1]);
    assert_eq!(mem.read_cstr(cname, 32).unwrap(), "name");

    // First row
    assert_eq!(call(&mut hle, &mut mem, "sqlite3_step", &[sel]), SQLITE_ROW as u64);
    assert_eq!(call(&mut hle, &mut mem, "sqlite3_column_int64", &[sel, 0]), 1);
    assert_eq!(call(&mut hle, &mut mem, "sqlite3_column_type", &[sel, 1]), 3); // TEXT
    let text_va = call(&mut hle, &mut mem, "sqlite3_column_text", &[sel, 1]);
    assert_eq!(mem.read_cstr(text_va, 64).unwrap(), "alice");
    assert_eq!(call(&mut hle, &mut mem, "sqlite3_column_bytes", &[sel, 1]), 5);
    // column_text returns a stable cached pointer for the same cell
    assert_eq!(call(&mut hle, &mut mem, "sqlite3_column_text", &[sel, 1]), text_va);
    assert_eq!(call(&mut hle, &mut mem, "sqlite3_column_type", &[sel, 2]), 2); // FLOAT
    // Exercise the register ABI for column_double (returns in v0 and x0).
    cpu.x[0] = sel;
    cpu.x[1] = 2;
    assert!(hle.dispatch("sqlite3_column_double", &mut cpu, &mut mem));
    assert_eq!(f64::from_bits(cpu.x[0]), 9.5);
    assert_eq!(cpu.v[0] & 0xFFFF_FFFF_FFFF_FFFF, 9.5f64.to_bits() as u128);
    assert_eq!(call(&mut hle, &mut mem, "sqlite3_column_type", &[sel, 3]), 4); // BLOB
    let got_blob_va = call(&mut hle, &mut mem, "sqlite3_column_blob", &[sel, 3]);
    let mut got_blob = vec![0u8; 4];
    mem.read_bytes(got_blob_va, &mut got_blob).unwrap();
    assert_eq!(got_blob, blob);
    assert_eq!(call(&mut hle, &mut mem, "sqlite3_column_bytes", &[sel, 3]), 4);

    // Second row
    assert_eq!(call(&mut hle, &mut mem, "sqlite3_step", &[sel]), SQLITE_ROW as u64);
    assert_eq!(call(&mut hle, &mut mem, "sqlite3_column_int64", &[sel, 0]), 2);
    let text_va2 = call(&mut hle, &mut mem, "sqlite3_column_text", &[sel, 1]);
    assert_eq!(mem.read_cstr(text_va2, 64).unwrap(), "bob");
    assert_eq!(call(&mut hle, &mut mem, "sqlite3_column_type", &[sel, 3]), 5); // NULL
    assert_eq!(call(&mut hle, &mut mem, "sqlite3_column_blob", &[sel, 3]), 0);

    // End of rows, then reset replays the same query
    assert_eq!(call(&mut hle, &mut mem, "sqlite3_step", &[sel]), SQLITE_DONE as u64);
    assert_eq!(call(&mut hle, &mut mem, "sqlite3_step", &[sel]), SQLITE_DONE as u64);
    assert_eq!(call(&mut hle, &mut mem, "sqlite3_reset", &[sel]), SQLITE_OK as u64);
    assert_eq!(call(&mut hle, &mut mem, "sqlite3_step", &[sel]), SQLITE_ROW as u64);
    assert_eq!(call(&mut hle, &mut mem, "sqlite3_column_int64", &[sel, 0]), 1);
    assert_eq!(call(&mut hle, &mut mem, "sqlite3_finalize", &[sel]), SQLITE_OK as u64);

    // transaction through exec: rollback discards, commit persists
    let begin = guest_cstr(&mut mem, "BEGIN");
    let insert = guest_cstr(&mut mem, "INSERT INTO people(name, score) VALUES ('temp', 0.0)");
    let rollback = guest_cstr(&mut mem, "ROLLBACK");
    let commit = guest_cstr(&mut mem, "COMMIT");
    assert_eq!(call(&mut hle, &mut mem, "sqlite3_exec", &[db, begin, 0, 0, 0]), SQLITE_OK as u64);
    assert_eq!(call(&mut hle, &mut mem, "sqlite3_exec", &[db, insert, 0, 0, 0]), SQLITE_OK as u64);
    assert_eq!(call(&mut hle, &mut mem, "sqlite3_exec", &[db, rollback, 0, 0, 0]), SQLITE_OK as u64);
    // Check with a COUNT query.
    let count_sql = guest_cstr(&mut mem, "SELECT COUNT(*) FROM people");
    assert_eq!(
        call(&mut hle, &mut mem, "sqlite3_prepare_v2", &[db, count_sql, u64::MAX, ppstmt, 0]),
        SQLITE_OK as u64
    );
    let count_stmt = mem.read_u64(ppstmt).unwrap();
    assert_eq!(call(&mut hle, &mut mem, "sqlite3_step", &[count_stmt]), SQLITE_ROW as u64);
    assert_eq!(call(&mut hle, &mut mem, "sqlite3_column_int64", &[count_stmt, 0]), 2);
    assert_eq!(call(&mut hle, &mut mem, "sqlite3_step", &[count_stmt]), SQLITE_DONE as u64);
    assert_eq!(call(&mut hle, &mut mem, "sqlite3_finalize", &[count_stmt]), SQLITE_OK as u64);

    assert_eq!(call(&mut hle, &mut mem, "sqlite3_exec", &[db, begin, 0, 0, 0]), SQLITE_OK as u64);
    assert_eq!(call(&mut hle, &mut mem, "sqlite3_exec", &[db, insert, 0, 0, 0]), SQLITE_OK as u64);
    assert_eq!(call(&mut hle, &mut mem, "sqlite3_exec", &[db, commit, 0, 0, 0]), SQLITE_OK as u64);
    assert_eq!(
        call(&mut hle, &mut mem, "sqlite3_prepare_v2", &[db, count_sql, u64::MAX, ppstmt, 0]),
        SQLITE_OK as u64
    );
    let count_stmt = mem.read_u64(ppstmt).unwrap();
    assert_eq!(call(&mut hle, &mut mem, "sqlite3_step", &[count_stmt]), SQLITE_ROW as u64);
    assert_eq!(call(&mut hle, &mut mem, "sqlite3_column_int64", &[count_stmt, 0]), 3);
    call(&mut hle, &mut mem, "sqlite3_finalize", &[count_stmt]);

    // Errors are reported with SQLite result codes and a readable errmsg.
    let bad_sql = guest_cstr(&mut mem, "SELECT * FROM no_such_table");
    assert_eq!(
        call(&mut hle, &mut mem, "sqlite3_prepare_v2", &[db, bad_sql, u64::MAX, ppstmt, 0]),
        SQLITE_ERROR as u64
    );
    assert_eq!(mem.read_u64(ppstmt).unwrap(), 0);
    let errmsg_va = call(&mut hle, &mut mem, "sqlite3_errmsg", &[db]);
    let errmsg = mem.read_cstr(errmsg_va, 256).unwrap();
    assert!(errmsg.to_lowercase().contains("no such table"), "unexpected errmsg: {errmsg}");
    assert_eq!(call(&mut hle, &mut mem, "sqlite3_errcode", &[db]), SQLITE_ERROR as u64);

    // sqlite3_exec callback is not silently ignored.
    let cb_sql = guest_cstr(&mut mem, "SELECT 1");
    assert_eq!(
        call(&mut hle, &mut mem, "sqlite3_exec", &[db, cb_sql, 1, 0, 0]),
        SQLITE_ERROR as u64
    );

    // Unknown symbols are not swallowed.
    assert_eq!(hle.call("sqlite3_does_not_exist", &[], &mut mem), None);
    assert!(!hle.dispatch("sqlite3_does_not_exist", &mut cpu, &mut mem));

    assert_eq!(call(&mut hle, &mut mem, "sqlite3_close", &[db]), SQLITE_OK as u64);
    assert_eq!(hle.open_db_count(), 0);
    assert_eq!(hle.live_stmt_count(), 0);
}
