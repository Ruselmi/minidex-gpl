# M4 cross-process IPC transport (loopback binder-like)

## What this is (and is not)

`src/ipc.rs` + `src/bin/binderd.rs` implement a **clean-room, loopback-only TCP
transport** that carries Binder-shaped transactions between two real OS
processes on the same machine.

It is **not** the Android binder driver, not `/dev/binder`, not
`system_server`, and not a kernel IPC mechanism: there is no ioctl, no mmap
shared buffer, no object reference table, no death notifications. What it shares
with Binder is the shape of the call: a client names a service, picks a
transaction code, sends a request parcel, and gets back a reply parcel or an
error. The cross-process part is genuine — the client and the `binderd` server
run in separate processes and exchange bytes over 127.0.0.1.

## Wire protocol

Every message is one length-prefixed frame, little-endian:

```
[u32 body_len]                      // max 16 MiB (MAX_FRAME)
[u8  kind]                          // 1=request, 2=reply, 3=error
[i32 code]                          // transaction code
[u32 service_len][service bytes]    // UTF-8 service name
[u32 payload_len][payload bytes]    // request or reply parcel; error => UTF-8 text
```

* Requests must have `kind = 1`; anything else gets an error frame and the
  connection is closed.
* Unknown services and handler failures come back as `kind = 3` with the
  message in the payload; the connection stays open for further transactions.
* Invalid frame lengths, truncated bodies, unknown kinds, non-UTF-8 service
  names, or payload-length mismatches produce an error frame and close only
  that connection. The server keeps accepting new clients.
* A connection can carry many sequential transactions.

## Parcel helpers

`Parcel` mirrors the small subset of `android.os.Parcel` the demos use:
`write_int` / `read_int` (i32 LE) and `write_string` / `read_string`
(u32 byte length + UTF-8, with bounds and UTF-8 checks). Reads past the end
return `Err("parcel underflow: ...")` rather than panicking.

## Services

`ServiceRegistry` maps names to `Fn(i32, &[u8]) -> Result<Vec<u8>, String>` and
is shared across connection threads. Two are registered by default:

| Service   | Behavior |
|-----------|----------|
| `echo`    | Returns the request payload unchanged (any transaction code). |
| `package` | Reads one string from the request parcel and replies with a parcel holding `package:<name>:<len>`. |

## Server binary

`binderd [--port <n>]` binds `127.0.0.1` (port 0 by default), prints
`port=<n>` on stdout and flushes, then serves until stdin sends a `stop` line or
reaches EOF. Exits 0 on a clean stop; unusable `--port` or bind failure exits
non-zero. The accept loop is non-blocking with a short poll interval, so the
stop flag is observed promptly; every connection is handled on its own thread.

## Client API

```rust
let mut client = IpcClient::connect("127.0.0.1:<port>")?;
let reply: Vec<u8> = client.transact("echo", /*code*/ 1, b"hello")?;
```

Errors from the server are returned as `Err(String)`; the client uses 10-second
read/write timeouts so a dead peer cannot hang it forever.

## Tests

* `tests/m4_ipc.rs` spawns the compiled `binderd` (`CARGO_BIN_EXE_binderd`)
  with piped stdin/stdout, parses `port=<n>`, and covers: echo (including
  64 KiB payloads and varied codes), the `package` parcel service, unknown
  service errors, 8 concurrent clients × 25 transactions each, malformed frames
  (oversized length, truncated body, unknown kind, reply-kind request) with
  recovery, and clean shutdown by both `stop` and stdin EOF.
* Unit tests in `src/ipc.rs` cover parcel round-trips, frame encode/decode
  errors, and transaction-code propagation through a custom registry handler.
