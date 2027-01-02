// SPDX-License-Identifier: GPL-3.0-or-later
//! M7.4 HTTP/1.1 helper tests. The module is included directly via `#[path]`
//! so the crate root (`lib.rs`) stays untouched.

#[path = "../src/net_http.rs"]
mod net_http;

use net_http::*;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::thread;
use std::time::Duration;

#[derive(Debug)]
struct CapturedRequest {
    method: String,
    target: String,
    version: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl CapturedRequest {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

fn read_request(stream: &mut TcpStream) -> CapturedRequest {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut lines = Vec::new();
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line).unwrap();
        if n == 0 {
            panic!("client closed before finishing request headers");
        }
        let trimmed = line.trim_end_matches(['\r', '\n']).to_string();
        if trimmed.is_empty() {
            break;
        }
        lines.push(trimmed);
    }
    let mut first = lines[0].split_whitespace();
    let method = first.next().expect("method").to_string();
    let target = first.next().expect("target").to_string();
    let version = first.next().unwrap_or("HTTP/1.1").to_string();
    let mut headers = Vec::new();
    for line in &lines[1..] {
        let (name, value) = line.split_once(':').expect("header colon");
        headers.push((name.trim().to_ascii_lowercase(), value.trim().to_string()));
    }
    let length = headers
        .iter()
        .find(|(k, _)| k == "content-length")
        .and_then(|(_, v)| v.parse::<usize>().ok())
        .unwrap_or(0);
    let mut body = vec![0u8; length];
    if length > 0 {
        reader.read_exact(&mut body).unwrap();
    }
    CapturedRequest {
        method,
        target,
        version,
        headers,
        body,
    }
}

fn spawn_server<F>(expect: usize, mut handler: F) -> (SocketAddr, thread::JoinHandle<Vec<CapturedRequest>>)
where
    F: FnMut(usize, &CapturedRequest, &mut TcpStream) + Send + 'static,
{
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = thread::spawn(move || {
        let mut captured = Vec::new();
        for index in 0..expect {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let req = read_request(&mut stream);
            handler(index, &req, &mut stream);
            captured.push(req);
        }
        captured
    });
    (addr, handle)
}

#[test]
fn url_parsing_and_resolution() {
    let url = Url::parse("http://Example.COM:8080/a/b?x=1#frag").unwrap();
    assert_eq!(url.scheme, "http");
    assert_eq!(url.host, "example.com");
    assert_eq!(url.port, 8080);
    assert_eq!(url.path, "/a/b");
    assert_eq!(url.query.as_deref(), Some("x=1"));
    assert_eq!(url.host_header(), "example.com:8080");
    assert_eq!(url.path_and_query(), "/a/b?x=1");
    assert_eq!(url.to_string(), "http://example.com:8080/a/b?x=1");

    let bare = Url::parse("http://example.com").unwrap();
    assert_eq!(bare.port, 80);
    assert_eq!(bare.path, "/");
    assert_eq!(bare.query, None);
    assert_eq!(bare.host_header(), "example.com");
    assert_eq!(bare.to_string(), "http://example.com/");

    let query_only = Url::parse("http://example.com?x=1").unwrap();
    assert_eq!(query_only.path, "/");
    assert_eq!(query_only.query.as_deref(), Some("x=1"));

    let v6 = Url::parse("http://[::1]:8080/x").unwrap();
    assert_eq!(v6.host, "::1");
    assert_eq!(v6.port, 8080);
    assert_eq!(v6.host_header(), "[::1]:8080");

    assert!(matches!(
        Url::parse("https://example.com"),
        Err(HttpError::UnsupportedScheme(_))
    ));
    assert!(matches!(
        Url::parse("ftp://example.com"),
        Err(HttpError::UnsupportedScheme(_))
    ));
    assert!(matches!(Url::parse("example.com/path"), Err(HttpError::InvalidUrl(_))));
    assert!(matches!(Url::parse("http://"), Err(HttpError::InvalidUrl(_))));
    assert!(matches!(Url::parse("http://host:abc/"), Err(HttpError::InvalidUrl(_))));
    assert!(matches!(Url::parse("http://host:0/"), Err(HttpError::InvalidUrl(_))));
    assert!(matches!(Url::parse(""), Err(HttpError::InvalidUrl(_))));
    assert!(matches!(
        Url::parse("http://user:pw@host/"),
        Err(HttpError::InvalidUrl(_))
    ));

    let base = Url::parse("http://example.com:8080/a/b?old=1").unwrap();
    let absolute = base.join("/next?z=2").unwrap();
    assert_eq!(absolute.path, "/next");
    assert_eq!(absolute.query.as_deref(), Some("z=2"));
    assert_eq!(absolute.port, 8080);

    let relative = base.join("final").unwrap();
    assert_eq!(relative.path, "/a/final");
    assert_eq!(relative.query, None);

    let other = base.join("http://other.test:81/x").unwrap();
    assert_eq!(other.host, "other.test");
    assert_eq!(other.port, 81);
    assert_eq!(other.path, "/x");

    let scheme_relative = base.join("//cdn.test/y").unwrap();
    assert_eq!(scheme_relative.host, "cdn.test");
    assert_eq!(scheme_relative.port, 80);
    assert_eq!(scheme_relative.path, "/y");

    let query_ref = base.join("?k=v").unwrap();
    assert_eq!(query_ref.path, "/a/b");
    assert_eq!(query_ref.query.as_deref(), Some("k=v"));
}

#[test]
fn encoding_and_query_params() {
    assert_eq!(
        percent_encode("hello world/&?="),
        "hello%20world%2F%26%3F%3D"
    );
    let original = "héllo 世界 ~-._";
    assert_eq!(percent_decode(&percent_encode(original)).unwrap(), original);
    assert_eq!(form_urlencode("a b&c=d"), "a+b%26c%3Dd");
    assert_eq!(form_urldecode("a+b%26c%3Dd").unwrap(), "a b&c=d");
    assert!(percent_decode("%ZZ").is_err());
    assert!(percent_decode("%2").is_err());
    assert!(percent_decode("%FF").is_err());

    let params = QueryParams::new()
        .with("q", "rust lang")
        .with("page", "2")
        .with("sym", "a&b");
    assert_eq!(params.len(), 3);
    assert_eq!(params.encode(), "q=rust%20lang&page=2&sym=a%26b");

    let base = Url::parse("http://h/p?x=1").unwrap();
    let appended = base.append_query(&params);
    assert_eq!(
        appended.query.as_deref(),
        Some("x=1&q=rust%20lang&page=2&sym=a%26b")
    );
    let replaced = base.with_query(&QueryParams::new().with("y", "2"));
    assert_eq!(replaced.query.as_deref(), Some("y=2"));
}

#[test]
fn base64_and_basic_auth() {
    assert_eq!(base64_encode(b"user:pass"), "dXNlcjpwYXNz");
    assert_eq!(base64_encode(b"f"), "Zg==");
    assert_eq!(base64_encode(b"fo"), "Zm8=");
    assert_eq!(base64_encode(b"foo"), "Zm9v");
    assert_eq!(base64_encode(b""), "");
    assert_eq!(basic_auth_value("user", "pass"), "Basic dXNlcjpwYXNz");
}

#[test]
fn get_with_headers_and_query() {
    let (addr, handle) = spawn_server(1, |_i, _req, stream| {
        let response = HttpResponse::new(200, "hello").with_header("X-Test", "ok");
        stream.write_all(&response.to_wire()).unwrap();
    });
    let host = addr.to_string();
    let base = format!("http://{addr}");
    let url = Url::parse(&format!("{base}/greet")).unwrap();
    let params = QueryParams::new().with("q", "hi there").with("n", "2");
    let request = HttpRequest::from_url("GET", url.with_query(&params))
        .header("X-Custom", "abc");
    let response = request.send().unwrap();

    let captured = handle.join().unwrap();
    let req = &captured[0];
    assert_eq!(req.method, "GET");
    assert_eq!(req.target, "/greet?q=hi%20there&n=2");
    assert_eq!(req.version, "HTTP/1.1");
    assert_eq!(req.header("x-custom"), Some("abc"));
    assert_eq!(req.header("host"), Some(host.as_str()));
    assert!(req.header("user-agent").unwrap().starts_with("minidex/"));
    assert_eq!(req.header("connection"), Some("close"));

    assert_eq!(response.status, 200);
    assert_eq!(response.reason, "OK");
    assert_eq!(response.text(), "hello");
    assert_eq!(response.header("X-Test"), Some("ok"));
    assert!(response.is_success());
    assert!(!response.is_redirect());
    assert_eq!(response.redirects, 0);
    let final_url = response.url.as_ref().unwrap();
    assert_eq!(final_url.path, "/greet");
    assert_eq!(final_url.query.as_deref(), Some("q=hi%20there&n=2"));
}

#[test]
fn post_body_and_basic_auth() {
    let (addr, handle) = spawn_server(1, |_i, req, stream| {
        let response = HttpResponse::new(201, req.body.clone())
            .with_header("Content-Type", "application/octet-stream");
        stream.write_all(&response.to_wire()).unwrap();
    });
    let url = format!("http://{addr}/submit");
    let request = HttpRequest::post(&url, b"name=rasel&x=1".to_vec())
        .unwrap()
        .header("Content-Type", "application/x-www-form-urlencoded")
        .basic_auth("user", "pass");
    let response = request.send().unwrap();
    assert_eq!(response.status, 201);
    assert_eq!(response.reason, "Created");
    assert_eq!(response.body, b"name=rasel&x=1");

    let captured = handle.join().unwrap();
    let req = &captured[0];
    assert_eq!(req.method, "POST");
    assert_eq!(req.target, "/submit");
    assert_eq!(req.body, b"name=rasel&x=1");
    assert_eq!(req.header("content-length"), Some("14"));
    assert_eq!(
        req.header("content-type"),
        Some("application/x-www-form-urlencoded")
    );
    assert_eq!(req.header("authorization"), Some("Basic dXNlcjpwYXNz"));
}

#[test]
fn redirect_chain_relative_location_and_method_change() {
    let (addr, handle) = spawn_server(3, |index, _req, stream| match index {
        0 => {
            let response = HttpResponse::new(302, "moved")
                .with_header("Location", "/step?x=1");
            stream.write_all(&response.to_wire()).unwrap();
        }
        1 => {
            let response = HttpResponse::new(302, "").with_header("Location", "final");
            stream.write_all(&response.to_wire()).unwrap();
        }
        _ => {
            stream
                .write_all(&HttpResponse::new(200, "landed").to_wire())
                .unwrap();
        }
    });
    let base = format!("http://{addr}");
    let request = HttpRequest::post(&format!("{base}/start"), "payload").unwrap();
    let response = request.send().unwrap();

    let captured = handle.join().unwrap();
    assert_eq!(captured.len(), 3);
    assert_eq!(captured[0].method, "POST");
    assert_eq!(captured[0].target, "/start");
    assert_eq!(captured[0].body, b"payload");
    assert_eq!(captured[1].method, "GET");
    assert_eq!(captured[1].target, "/step?x=1");
    assert!(captured[1].body.is_empty());
    assert_eq!(captured[1].header("content-type"), None);
    assert_eq!(captured[2].method, "GET");
    assert_eq!(captured[2].target, "/final");

    assert_eq!(response.status, 200);
    assert_eq!(response.text(), "landed");
    assert_eq!(response.redirects, 2);
    let final_url = response.url.as_ref().unwrap();
    assert_eq!(final_url.path, "/final");
    assert_eq!(final_url.query, None);
}

#[test]
fn redirect_limit_is_enforced() {
    let (addr, handle) = spawn_server(1, |_i, _req, stream| {
        let response = HttpResponse::new(302, "").with_header("Location", "/loop");
        stream.write_all(&response.to_wire()).unwrap();
    });
    let url = format!("http://{addr}/loop");
    let request = HttpRequest::get(&url).unwrap().follow_redirects(0);
    let err = request.send().unwrap_err();
    assert!(matches!(err, HttpError::TooManyRedirects(0)), "got: {err}");
    handle.join().unwrap();
}

#[test]
fn not_found_response() {
    let (addr, handle) = spawn_server(1, |_i, _req, stream| {
        let response = HttpResponse::new(404, "missing").with_header("X-Why", "gone");
        stream.write_all(&response.to_wire()).unwrap();
    });
    let response = HttpRequest::get(&format!("http://{addr}/nope"))
        .unwrap()
        .send()
        .unwrap();
    handle.join().unwrap();
    assert_eq!(response.status, 404);
    assert_eq!(response.reason, "Not Found");
    assert!(!response.is_success());
    assert!(!response.is_redirect());
    assert_eq!(response.text(), "missing");
    assert_eq!(response.header("x-why"), Some("gone"));
}

#[test]
fn chunked_response_decoding() {
    let raw: &[u8] = b"HTTP/1.1 200 OK\r\n\
Transfer-Encoding: chunked\r\n\
Content-Type: text/plain\r\n\
\r\n\
5;ext=1\r\nhello\r\n\
6\r\n world\r\n\
0\r\nX-Trailer: yes\r\n\r\n";
    let (addr, handle) = spawn_server(1, move |_i, _req, stream| {
        stream.write_all(raw).unwrap();
    });
    let response = HttpRequest::get(&format!("http://{addr}/chunked"))
        .unwrap()
        .send()
        .unwrap();
    handle.join().unwrap();
    assert_eq!(response.status, 200);
    assert_eq!(response.header("transfer-encoding"), Some("chunked"));
    assert_eq!(response.header("content-type"), Some("text/plain"));
    assert_eq!(response.text(), "hello world");
}

#[test]
fn cookie_jar_domain_path_and_removal() {
    let (addr, handle) = spawn_server(3, |index, _req, stream| {
        let response = match index {
            0 => HttpResponse::new(200, "logged in")
                .with_header("Set-Cookie", "session=abc123; Path=/; HttpOnly")
                .with_header("Set-Cookie", "theme=dark; Path=/app"),
            _ => HttpResponse::new(200, "ok"),
        };
        stream.write_all(&response.to_wire()).unwrap();
    });
    let base = format!("http://{addr}");
    let mut client = HttpClient::new();
    let first = client.get(&format!("{base}/login")).unwrap();
    assert_eq!(first.text(), "logged in");
    assert_eq!(client.cookies().len(), 2);

    let second = client.get(&format!("{base}/app/page")).unwrap();
    assert_eq!(second.text(), "ok");
    let third = client.get(&format!("{base}/other")).unwrap();
    assert_eq!(third.text(), "ok");

    let captured = handle.join().unwrap();
    assert_eq!(captured[1].target, "/app/page");
    assert_eq!(
        captured[1].header("cookie"),
        Some("session=abc123; theme=dark")
    );
    assert_eq!(captured[2].target, "/other");
    assert_eq!(captured[2].header("cookie"), Some("session=abc123"));

    // Direct jar behavior: default path, subdomain/host-only, Max-Age=0.
    let url = Url::parse("http://example.com/a/b/c").unwrap();
    let mut jar = CookieJar::new();
    jar.store_from_headers(
        &url,
        &[("Set-Cookie".to_string(), "k=v; HttpOnly".to_string())],
    );
    assert_eq!(jar.len(), 1);
    assert_eq!(jar.cookies()[0].path, "/a/b");
    assert_eq!(
        jar.header_for(&Url::parse("http://example.com/a/b/d").unwrap()),
        Some("k=v".to_string())
    );
    assert_eq!(
        jar.header_for(&Url::parse("http://example.com/a/other").unwrap()),
        None
    );
    assert_eq!(
        jar.header_for(&Url::parse("http://sub.example.com/a/b").unwrap()),
        None
    );
    jar.store_from_headers(
        &url,
        &[("Set-Cookie".to_string(), "k=v; Path=/; Max-Age=0".to_string())],
    );
    // The expired cookie removes the stored (name, domain, path) entry only
    // when the path matches; Path=/ differs from /a/b so add one that matches.
    jar.store_from_headers(
        &url,
        &[("Set-Cookie".to_string(), "k=v; Path=/a/b; Max-Age=0".to_string())],
    );
    assert_eq!(jar.len(), 0);

    let parsed = parse_set_cookie("a=1; Path=/x; Secure", &url).unwrap();
    assert!(parsed.secure);
    assert_eq!(parsed.path, "/x");
}

#[test]
fn redirect_stores_cookie_before_following() {
    let (addr, handle) = spawn_server(2, |index, _req, stream| match index {
        0 => {
            let response = HttpResponse::new(302, "")
                .with_header("Location", "/final")
                .with_header("Set-Cookie", "r=1; Path=/");
            stream.write_all(&response.to_wire()).unwrap();
        }
        _ => {
            stream
                .write_all(&HttpResponse::new(200, "done").to_wire())
                .unwrap();
        }
    });
    let mut client = HttpClient::new();
    let response = client.get(&format!("http://{addr}/begin")).unwrap();
    let captured = handle.join().unwrap();
    assert_eq!(captured[1].target, "/final");
    assert_eq!(captured[1].header("cookie"), Some("r=1"));
    assert_eq!(response.text(), "done");
    assert_eq!(response.redirects, 1);
    assert_eq!(client.cookies().len(), 1);
}

#[test]
fn close_delimited_body_and_204() {
    let (addr, handle) = spawn_server(2, |index, _req, stream| match index {
        0 => {
            stream
                .write_all(
                    b"HTTP/1.1 200 OK\r\nConnection: close\r\nX-Mode: stream\r\n\r\nstreamed body",
                )
                .unwrap();
        }
        _ => {
            let response = HttpResponse::new(204, "");
            stream.write_all(&response.to_wire()).unwrap();
        }
    });
    let base = format!("http://{addr}");
    let streamed = HttpRequest::get(&format!("{base}/stream"))
        .unwrap()
        .send()
        .unwrap();
    assert_eq!(streamed.status, 200);
    assert_eq!(streamed.header("x-mode"), Some("stream"));
    assert_eq!(streamed.text(), "streamed body");

    let empty = HttpRequest::get(&format!("{base}/empty"))
        .unwrap()
        .send()
        .unwrap();
    assert_eq!(empty.status, 204);
    assert!(empty.body.is_empty());
    assert!(empty.is_success());
    handle.join().unwrap();
}

#[test]
fn read_timeout_is_reported() {
    let (addr, handle) = spawn_server(1, |_i, _req, stream| {
        thread::sleep(Duration::from_millis(400));
        let _ = stream.write_all(&HttpResponse::new(200, "late").to_wire());
    });
    let request = HttpRequest::get(&format!("http://{addr}/slow"))
        .unwrap()
        .timeout(Duration::from_millis(80));
    let err = request.send().unwrap_err();
    assert!(matches!(err, HttpError::Timeout(_)), "unexpected: {err}");
    assert!(err.is_timeout());
    handle.join().unwrap();
}

#[test]
fn server_helpers_serialize_and_parse() {
    let response = HttpResponse::new(200, "abc").with_header("X-A", "1");
    let wire = response.to_wire();
    let text = String::from_utf8(wire).unwrap();
    assert!(text.starts_with("HTTP/1.1 200 OK\r\n"), "{text:?}");
    assert!(text.contains("X-A: 1\r\n"), "{text:?}");
    assert!(text.contains("Content-Length: 3\r\n"), "{text:?}");
    assert!(text.ends_with("\r\n\r\nabc"), "{text:?}");

    let req = HttpRequest::post("http://example.com:8080/p?q=1", "data")
        .unwrap()
        .header("X-H", "v")
        .basic_auth("u", "p");
    let wire = req.to_wire().unwrap();
    let text = String::from_utf8(wire).unwrap();
    assert!(text.starts_with("POST /p?q=1 HTTP/1.1\r\n"), "{text:?}");
    assert!(text.contains("Host: example.com:8080\r\n"), "{text:?}");
    assert!(text.contains("Content-Length: 4\r\n"), "{text:?}");
    assert!(text.contains("X-H: v\r\n"), "{text:?}");
    assert!(
        text.contains(&format!("Authorization: {}\r\n", basic_auth_value("u", "p"))),
        "{text:?}"
    );
    assert!(text.ends_with("\r\n\r\ndata"), "{text:?}");

    let raw: &[u8] = b"GET /x?y=1 HTTP/1.1\r\nHost: h\r\nX-One: 1\r\n\r\n";
    let mut reader = BufReader::new(raw);
    let parsed = read_request_head(&mut reader, 0).unwrap().unwrap();
    assert_eq!(parsed.0, "GET");
    assert_eq!(parsed.1, "/x?y=1");
    assert_eq!(parsed.2, "HTTP/1.1");
    assert_eq!(parsed.3.len(), 2);
    assert_eq!(parsed.3[0], ("Host".to_string(), "h".to_string()));
    assert_eq!(parsed.3[1], ("X-One".to_string(), "1".to_string()));

    let mut empty = BufReader::new(&b""[..]);
    assert!(read_request_head(&mut empty, 0).unwrap().is_none());

    let bad_header = HttpRequest::get("http://example.com/")
        .unwrap()
        .header("X-Bad", "a\r\nb");
    assert!(matches!(bad_header.to_wire(), Err(HttpError::Protocol(_))));

    let bad_method = HttpRequest::from_url("GE T", Url::parse("http://example.com/").unwrap());
    assert!(matches!(bad_method.to_wire(), Err(HttpError::Protocol(_))));

    let bad_url = HttpRequest::get("https://example.com/");
    assert!(matches!(bad_url, Err(HttpError::UnsupportedScheme(_))));
}
