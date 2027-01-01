// SPDX-License-Identifier: GPL-3.0-or-later
//! M4 cross-process IPC: spawns the real `binderd` binary and talks to it over
//! 127.0.0.1 with the length-prefixed frame protocol from `minidex_runtime::ipc`.

use minidex_runtime::ipc::{IpcClient, Parcel, ECHO_SERVICE, KIND_ERROR, PACKAGE_SERVICE};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

struct Binderd {
    child: Child,
    stdin: Option<ChildStdin>,
    port: u16,
}

impl Binderd {
    fn start() -> Binderd {
        let mut child = Command::new(env!("CARGO_BIN_EXE_binderd"))
            .args(["--port", "0"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("spawn binderd");
        let stdout = child.stdout.take().expect("piped stdout");
        let mut reader = BufReader::new(stdout);
        let mut port = None;
        let mut line = String::new();
        while port.is_none() {
            line.clear();
            let n = reader.read_line(&mut line).expect("read binderd stdout");
            assert!(n > 0, "binderd exited before printing port=");
            if let Some(rest) = line.trim().strip_prefix("port=") {
                port = Some(rest.parse::<u16>().expect("numeric port"));
            }
        }
        let stdin = child.stdin.take().expect("piped stdin");
        Binderd {
            child,
            stdin: Some(stdin),
            port: port.unwrap(),
        }
    }

    fn addr(&self) -> String {
        format!("127.0.0.1:{}", self.port)
    }

    fn wait_exit(&mut self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if self.child.try_wait().expect("try_wait").is_some() {
                return true;
            }
            thread::sleep(Duration::from_millis(20));
        }
        false
    }

    fn stop(&mut self) {
        if let Some(mut stdin) = self.stdin.take() {
            let _ = stdin.write_all(b"stop\n");
            let _ = stdin.flush();
        }
        if !self.wait_exit(Duration::from_secs(5)) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

impl Drop for Binderd {
    fn drop(&mut self) {
        self.stop();
    }
}

fn read_raw_frame(stream: &mut TcpStream) -> (u8, Vec<u8>) {
    let mut len_buf = [0u8; 4];
    stream.read_exact(&mut len_buf).expect("read reply length");
    let len = u32::from_le_bytes(len_buf) as usize;
    let mut body = vec![0u8; len];
    stream.read_exact(&mut body).expect("read reply body");
    (body[0], body)
}

#[test]
fn echo_service_cross_process() {
    let srv = Binderd::start();
    let mut client = IpcClient::connect(&srv.addr()).expect("connect binderd");

    assert_eq!(client.transact(ECHO_SERVICE, 1, b"hello binder").unwrap(), b"hello binder");
    assert_eq!(client.transact(ECHO_SERVICE, 77, b"other code").unwrap(), b"other code");
    assert_eq!(client.transact(ECHO_SERVICE, 0, b"").unwrap(), b"");

    let big: Vec<u8> = (0..65536).map(|i| (i % 251) as u8).collect();
    assert_eq!(client.transact(ECHO_SERVICE, 9, &big).unwrap(), big);

    // Multiple transactions on one connection stay in sync.
    for i in 0..50u32 {
        let msg = format!("msg-{i}");
        assert_eq!(
            client.transact(ECHO_SERVICE, i as i32, msg.as_bytes()).unwrap(),
            msg.as_bytes()
        );
    }
}

#[test]
fn package_service_uses_parcels() {
    let srv = Binderd::start();
    let mut client = IpcClient::connect(&srv.addr()).unwrap();

    let mut req = Parcel::new();
    req.write_string("com.example.app");
    let reply = client.transact(PACKAGE_SERVICE, 1, req.as_bytes()).unwrap();
    let mut out = Parcel::from_bytes(reply);
    assert_eq!(out.read_string().unwrap(), "package:com.example.app:15");
    assert!(out.read_int().is_err(), "reply parcel holds only the framed string");

    // Truncated parcel yields an error reply, not a crash.
    let mut short = Parcel::new();
    short.write_int(1);
    let err = client.transact(PACKAGE_SERVICE, 1, short.as_bytes()).unwrap_err();
    assert!(err.contains("parcel underflow"), "unexpected error: {err}");

    // Connection remains usable after a service-level error.
    assert_eq!(client.transact(ECHO_SERVICE, 1, b"still alive").unwrap(), b"still alive");
}

#[test]
fn unknown_service_reports_error() {
    let srv = Binderd::start();
    let mut client = IpcClient::connect(&srv.addr()).unwrap();
    let err = client.transact("no-such-service", 5, b"payload").unwrap_err();
    assert!(err.contains("unknown service 'no-such-service'"), "unexpected error: {err}");
    assert_eq!(client.transact(ECHO_SERVICE, 5, b"ok").unwrap(), b"ok");
}

#[test]
fn concurrent_clients() {
    let srv = Binderd::start();
    let addr = srv.addr();
    let mut handles = Vec::new();
    for t in 0..8u32 {
        let addr = addr.clone();
        handles.push(thread::spawn(move || {
            let mut client = IpcClient::connect(&addr).expect("connect");
            for i in 0..25u32 {
                let payload = format!("client-{t}-tx-{i}");
                let reply = client
                    .transact(ECHO_SERVICE, (t * 100 + i) as i32, payload.as_bytes())
                    .expect("transact");
                assert_eq!(reply, payload.as_bytes());
            }
        }));
    }
    for h in handles {
        h.join().expect("client thread panicked");
    }
    // Server is still healthy afterwards.
    let mut client = IpcClient::connect(&srv.addr()).unwrap();
    assert_eq!(client.transact(ECHO_SERVICE, 0, b"final").unwrap(), b"final");
}

#[test]
fn malformed_frames_are_rejected_and_server_survives() {
    let srv = Binderd::start();
    let addr = srv.addr();

    // Oversized length prefix: server answers with an error frame and closes.
    {
        let mut raw = TcpStream::connect(&addr).unwrap();
        raw.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        raw.write_all(&u32::MAX.to_le_bytes()).unwrap();
        raw.flush().unwrap();
        let (kind, body) = read_raw_frame(&mut raw);
        assert_eq!(kind, KIND_ERROR);
        assert!(body.ends_with(b"invalid frame length 4294967295"), "body: {:?}", String::from_utf8_lossy(&body));
        let mut eof = [0u8; 1];
        assert_eq!(raw.read(&mut eof).unwrap_or(0), 0, "connection should be closed");
    }

    // Truncated body for a request frame.
    {
        let mut raw = TcpStream::connect(&addr).unwrap();
        raw.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        raw.write_all(&4u32.to_le_bytes()).unwrap();
        raw.write_all(&[1u8, 0, 0, 0]).unwrap();
        raw.flush().unwrap();
        let (kind, body) = read_raw_frame(&mut raw);
        assert_eq!(kind, KIND_ERROR);
        assert!(body.ends_with(b"truncated frame field"), "body: {:?}", String::from_utf8_lossy(&body));
    }

    // Unknown frame kind (e.g. a stray reply sent to the server).
    {
        let mut raw = TcpStream::connect(&addr).unwrap();
        raw.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let frame = minidex_runtime::ipc::encode_frame(9, 0, "echo", b"");
        raw.write_all(&frame).unwrap();
        raw.flush().unwrap();
        let (kind, body) = read_raw_frame(&mut raw);
        assert_eq!(kind, KIND_ERROR);
        assert!(body.ends_with(b"unknown frame kind 9"), "body: {:?}", String::from_utf8_lossy(&body));
    }

    // Valid request with a reply kind is rejected as not a request.
    {
        let mut raw = TcpStream::connect(&addr).unwrap();
        raw.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let frame = minidex_runtime::ipc::encode_frame(2, 3, "echo", b"x");
        raw.write_all(&frame).unwrap();
        raw.flush().unwrap();
        let (kind, body) = read_raw_frame(&mut raw);
        assert_eq!(kind, KIND_ERROR);
        assert!(body.ends_with(b"expected request frame, got kind 2"), "body: {:?}", String::from_utf8_lossy(&body));
    }

    // After all that garbage, a normal client still works.
    let mut client = IpcClient::connect(&addr).unwrap();
    assert_eq!(client.transact(ECHO_SERVICE, 1, b"healthy").unwrap(), b"healthy");
}

#[test]
fn stdin_stop_and_eof_shut_server_down() {
    let mut srv = Binderd::start();
    let mut client = IpcClient::connect(&srv.addr()).unwrap();
    assert_eq!(client.transact(ECHO_SERVICE, 0, b"up").unwrap(), b"up");
    drop(client);
    srv.stop();
    assert!(srv.child.try_wait().unwrap().is_some(), "binderd should exit after stop");
    assert!(IpcClient::connect(&srv.addr()).is_err(), "port should be closed after exit");

    // EOF on stdin (no explicit stop line) also ends the daemon.
    let mut eof_srv = Binderd::start();
    assert_eq!(
        IpcClient::connect(&eof_srv.addr())
            .unwrap()
            .transact(ECHO_SERVICE, 0, b"up")
            .unwrap(),
        b"up"
    );
    eof_srv.stdin.take();
    assert!(eof_srv.wait_exit(Duration::from_secs(5)), "binderd should exit on stdin EOF");
}
