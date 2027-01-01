// SPDX-License-Identifier: GPL-3.0-or-later
//! Loopback cross-process IPC transport shaped like a Binder transaction.
//!
//! This is *not* the real Android binder driver or `system_server`: it is a
//! clean-room, loopback-only TCP transport that carries the same conceptual
//! pieces (service name, transaction code, request parcel, reply parcel) in a
//! length-prefixed binary frame. It is genuinely cross-process: a client in
//! one process talks to a `binderd` server in another over 127.0.0.1.
//!
//! Wire format: every frame is `[u32 body_len][body]` in little-endian, where
//! `body = [u8 kind][i32 code][u32 service_len][service][u32 payload_len][payload]`.
//! `kind` is 1 = request, 2 = reply, 3 = error (payload is a UTF-8 message).

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

pub const KIND_REQUEST: u8 = 1;
pub const KIND_REPLY: u8 = 2;
pub const KIND_ERROR: u8 = 3;

pub const MAX_FRAME: usize = 16 * 1024 * 1024;

pub const ECHO_SERVICE: &str = "echo";
pub const PACKAGE_SERVICE: &str = "package";

/// A simple typed parcel over a byte buffer (little-endian), mirroring the
/// subset of `android.os.Parcel` used by the M4 demos.
#[derive(Clone, Debug, Default)]
pub struct Parcel {
    buf: Vec<u8>,
    pos: usize,
}

impl Parcel {
    pub fn new() -> Self {
        Parcel { buf: Vec::new(), pos: 0 }
    }

    pub fn from_bytes(buf: Vec<u8>) -> Self {
        Parcel { buf, pos: 0 }
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.buf
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.buf
    }

    pub fn write_int(&mut self, v: i32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    pub fn write_string(&mut self, s: &str) {
        self.buf.extend_from_slice(&(s.len() as u32).to_le_bytes());
        self.buf.extend_from_slice(s.as_bytes());
    }

    pub fn read_int(&mut self) -> Result<i32, String> {
        let raw = self.take(4)?;
        Ok(i32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]))
    }

    pub fn read_string(&mut self) -> Result<String, String> {
        let raw = self.take(4)?;
        let len = u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]) as usize;
        if len > MAX_FRAME {
            return Err(format!("parcel string length {len} exceeds limit"));
        }
        let bytes = self.take(len)?;
        String::from_utf8(bytes.to_vec()).map_err(|_| "parcel string is not UTF-8".to_string())
    }

    fn take(&mut self, n: usize) -> Result<&[u8], String> {
        let end = self
            .pos
            .checked_add(n)
            .ok_or_else(|| "parcel read overflow".to_string())?;
        if end > self.buf.len() {
            return Err(format!(
                "parcel underflow: need {n} bytes at offset {}, only {} remain",
                self.pos,
                self.buf.len() - self.pos
            ));
        }
        let start = self.pos;
        self.pos = end;
        Ok(&self.buf[start..end])
    }
}

fn put_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn read_u32(body: &[u8], pos: &mut usize) -> Result<u32, String> {
    let end = pos.checked_add(4).ok_or_else(|| "frame offset overflow".to_string())?;
    if end > body.len() {
        return Err("truncated frame field".to_string());
    }
    let v = u32::from_le_bytes([body[*pos], body[*pos + 1], body[*pos + 2], body[*pos + 3]]);
    *pos = end;
    Ok(v)
}

fn encode_body(kind: u8, code: i32, service: &str, payload: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(1 + 4 + 4 + service.len() + 4 + payload.len());
    body.push(kind);
    body.extend_from_slice(&code.to_le_bytes());
    put_u32(&mut body, service.len() as u32);
    body.extend_from_slice(service.as_bytes());
    put_u32(&mut body, payload.len() as u32);
    body.extend_from_slice(payload);
    body
}

/// Encode a complete length-prefixed frame ready to be written to a socket.
pub fn encode_frame(kind: u8, code: i32, service: &str, payload: &[u8]) -> Vec<u8> {
    let body = encode_body(kind, code, service, payload);
    let mut out = Vec::with_capacity(4 + body.len());
    put_u32(&mut out, body.len() as u32);
    out.extend_from_slice(&body);
    out
}

struct Frame {
    kind: u8,
    code: i32,
    service: String,
    payload: Vec<u8>,
}

fn decode_body(body: &[u8]) -> Result<Frame, String> {
    if body.is_empty() {
        return Err("empty frame body".to_string());
    }
    let kind = body[0];
    if !matches!(kind, KIND_REQUEST | KIND_REPLY | KIND_ERROR) {
        return Err(format!("unknown frame kind {kind}"));
    }
    let mut pos = 1;
    let code = read_u32(body, &mut pos)? as i32;
    let service_len = read_u32(body, &mut pos)? as usize;
    if service_len > body.len() - pos {
        return Err("service length exceeds frame".to_string());
    }
    let service = String::from_utf8(body[pos..pos + service_len].to_vec())
        .map_err(|_| "service name is not UTF-8".to_string())?;
    pos += service_len;
    let payload_len = read_u32(body, &mut pos)? as usize;
    if payload_len != body.len() - pos {
        return Err(format!(
            "payload length {payload_len} does not match remaining {} bytes",
            body.len() - pos
        ));
    }
    Ok(Frame {
        kind,
        code,
        service,
        payload: body[pos..].to_vec(),
    })
}

fn write_frame<W: Write>(w: &mut W, kind: u8, code: i32, service: &str, payload: &[u8]) -> Result<(), String> {
    w.write_all(&encode_frame(kind, code, service, payload))
        .map_err(|e| format!("write frame: {e}"))
}

fn read_frame<R: Read>(r: &mut R) -> Result<Option<Frame>, String> {
    let mut len_buf = [0u8; 4];
    let mut got = 0;
    while got < 4 {
        match r.read(&mut len_buf[got..]) {
            Ok(0) if got == 0 => return Ok(None),
            Ok(0) => return Err("connection closed mid length prefix".to_string()),
            Ok(n) => got += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(format!("read length prefix: {e}")),
        }
    }
    let len = u32::from_le_bytes(len_buf) as usize;
    if len == 0 || len > MAX_FRAME {
        return Err(format!("invalid frame length {len}"));
    }
    let mut body = vec![0u8; len];
    r.read_exact(&mut body)
        .map_err(|e| format!("read frame body: {e}"))?;
    decode_body(&body).map(Some)
}

/// Handler invoked for each transaction: receives the transaction code and the
/// request payload, returns either a reply payload or an error message.
pub type Handler = Box<dyn Fn(i32, &[u8]) -> Result<Vec<u8>, String> + Send + Sync>;

/// Named service table backed by in-process closures.
pub struct ServiceRegistry {
    services: HashMap<String, Handler>,
}

impl ServiceRegistry {
    pub fn new() -> Self {
        ServiceRegistry { services: HashMap::new() }
    }

    pub fn default_registry() -> Self {
        let mut reg = ServiceRegistry::new();
        reg.register(ECHO_SERVICE, |_code, payload| Ok(payload.to_vec()));
        reg.register(PACKAGE_SERVICE, |_code, payload| {
            let mut p = Parcel::from_bytes(payload.to_vec());
            let name = p.read_string()?;
            let mut out = Parcel::new();
            out.write_string(&format!("package:{name}:{}", name.len()));
            Ok(out.into_bytes())
        });
        reg
    }

    pub fn register<F>(&mut self, service: &str, handler: F)
    where
        F: Fn(i32, &[u8]) -> Result<Vec<u8>, String> + Send + Sync + 'static,
    {
        self.services.insert(service.to_string(), Box::new(handler));
    }

    pub fn list(&self) -> Vec<String> {
        let mut names: Vec<String> = self.services.keys().cloned().collect();
        names.sort();
        names
    }

    pub fn call(&self, service: &str, code: i32, payload: &[u8]) -> Result<Vec<u8>, String> {
        match self.services.get(service) {
            Some(handler) => handler(code, payload),
            None => Err(format!("unknown service '{service}'")),
        }
    }
}

impl Default for ServiceRegistry {
    fn default() -> Self {
        Self::default_registry()
    }
}

/// Length-prefixed loopback frame server. `serve(&self)` blocks until `stop()`
/// is called or the listener fails, handling each connection on its own thread.
pub struct IpcServer {
    listener: TcpListener,
    registry: Arc<ServiceRegistry>,
    stop: Arc<AtomicBool>,
    addr: SocketAddr,
}

impl IpcServer {
    pub fn bind(addr: &str) -> Result<Self, String> {
        Self::bind_with_registry(addr, ServiceRegistry::default_registry())
    }

    pub fn bind_with_registry(addr: &str, registry: ServiceRegistry) -> Result<Self, String> {
        let listener = TcpListener::bind(addr).map_err(|e| format!("bind {addr}: {e}"))?;
        let local = listener.local_addr().map_err(|e| format!("local_addr: {e}"))?;
        Ok(IpcServer {
            listener,
            registry: Arc::new(registry),
            stop: Arc::new(AtomicBool::new(false)),
            addr: local,
        })
    }

    pub fn local_addr(&self) -> SocketAddr {
        self.addr
    }

    pub fn stop_handle(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.stop)
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }

    pub fn serve(&self) -> Result<(), String> {
        self.listener
            .set_nonblocking(true)
            .map_err(|e| format!("set_nonblocking: {e}"))?;
        while !self.stop.load(Ordering::SeqCst) {
            match self.listener.accept() {
                Ok((stream, _peer)) => {
                    let registry = Arc::clone(&self.registry);
                    thread::spawn(move || handle_connection(stream, registry));
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(2));
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(format!("accept: {e}")),
            }
        }
        Ok(())
    }
}

fn handle_connection(mut stream: TcpStream, registry: Arc<ServiceRegistry>) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_nodelay(true);
    loop {
        let frame = match read_frame(&mut stream) {
            Ok(Some(f)) => f,
            Ok(None) => return,
            Err(msg) => {
                let _ = write_frame(&mut stream, KIND_ERROR, 0, "", msg.as_bytes());
                let _ = stream.flush();
                return;
            }
        };
        if frame.kind != KIND_REQUEST {
            let msg = format!("expected request frame, got kind {}", frame.kind);
            let _ = write_frame(&mut stream, KIND_ERROR, frame.code, &frame.service, msg.as_bytes());
            let _ = stream.flush();
            return;
        }
        match registry.call(&frame.service, frame.code, &frame.payload) {
            Ok(reply) => {
                if write_frame(&mut stream, KIND_REPLY, frame.code, &frame.service, &reply).is_err() {
                    return;
                }
            }
            Err(msg) => {
                if write_frame(&mut stream, KIND_ERROR, frame.code, &frame.service, msg.as_bytes()).is_err() {
                    return;
                }
            }
        }
        if stream.flush().is_err() {
            return;
        }
    }
}

/// Client for the loopback IPC transport.
pub struct IpcClient {
    stream: TcpStream,
    addr: String,
}

impl IpcClient {
    pub fn connect(addr: &str) -> Result<Self, String> {
        let stream = TcpStream::connect(addr).map_err(|e| format!("connect {addr}: {e}"))?;
        let _ = stream.set_nodelay(true);
        let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
        Ok(IpcClient { stream, addr: addr.to_string() })
    }

    pub fn addr(&self) -> &str {
        &self.addr
    }

    pub fn transact(&mut self, service: &str, code: i32, payload: &[u8]) -> Result<Vec<u8>, String> {
        write_frame(&mut self.stream, KIND_REQUEST, code, service, payload)?;
        self.stream.flush().map_err(|e| format!("flush request: {e}"))?;
        let frame = read_frame(&mut self.stream)?
            .ok_or_else(|| "server closed connection before replying".to_string())?;
        match frame.kind {
            KIND_REPLY => Ok(frame.payload),
            KIND_ERROR => Err(String::from_utf8_lossy(&frame.payload).into_owned()),
            other => Err(format!("unexpected reply frame kind {other}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parcel_roundtrip() {
        let mut p = Parcel::new();
        p.write_int(-42);
        p.write_string("hello");
        p.write_int(7);
        let mut r = Parcel::from_bytes(p.into_bytes());
        assert_eq!(r.read_int().unwrap(), -42);
        assert_eq!(r.read_string().unwrap(), "hello");
        assert_eq!(r.read_int().unwrap(), 7);
        assert!(r.read_int().is_err());
    }

    #[test]
    fn frame_roundtrip_and_bad_frames() {
        let raw = encode_frame(KIND_REQUEST, 9, "echo", b"abc");
        let f = read_frame(&mut &raw[..]).unwrap().unwrap();
        assert_eq!((f.kind, f.code, f.service.as_str(), f.payload.as_slice()), (KIND_REQUEST, 9, "echo", &b"abc"[..]));
        assert!(decode_body(&encode_body(4, 0, "", &[])).is_err());
        let mut truncated = encode_frame(KIND_REQUEST, 0, "echo", b"abc");
        truncated.truncate(truncated.len() - 1);
        assert!(decode_body(&truncated[4..]).is_err());
    }

    #[test]
    fn registry_propagates_code_and_errors() {
        let mut reg = ServiceRegistry::default_registry();
        reg.register("sum", |code, payload| {
            let mut p = Parcel::from_bytes(payload.to_vec());
            let a = p.read_int()?;
            let b = p.read_int()?;
            let mut out = Parcel::new();
            out.write_int(a + b + code);
            Ok(out.into_bytes())
        });
        let mut req = Parcel::new();
        req.write_int(40);
        req.write_int(2);
        let reply = reg.call("sum", 0, &req.as_bytes()).unwrap();
        assert_eq!(Parcel::from_bytes(reply).read_int().unwrap(), 42);
        assert!(reg.call("nope", 0, &[]).unwrap_err().contains("unknown service"));
        assert_eq!(reg.call("package", 1, &{
            let mut p = Parcel::new();
            p.write_string("a.b");
            p.into_bytes()
        }).unwrap(), {
            let mut p = Parcel::new();
            p.write_string("package:a.b:3");
            p.into_bytes()
        });
    }

    #[test]
    fn malformed_length_is_rejected() {
        let mut raw = Vec::new();
        raw.extend_from_slice(&u32::MAX.to_le_bytes());
        assert!(read_frame(&mut &raw[..]).is_err());
        let raw = encode_frame(99, 0, "echo", b"");
        assert!(read_frame(&mut &raw[..]).is_err());
    }
}
