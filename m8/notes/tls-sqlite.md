# M8 — TLS 1.3 + SQLite host module

Module: `m8/src/tls_sqlite.rs` (registered in `lib.rs` as `pub mod tls_sqlite;`).
Tests: `m8/tests/m8_tls_sqlite.rs`.

## Dependencies added (m8/Cargo.toml)

| Crate | Version / features | Purpose |
|---|---|---|
| `rustls` | `0.23`, `default-features = false`, features `["ring", "std"]` | TLS 1.3 client/stream (ring crypto provider, no aws-lc/cmake) |
| `webpki-roots` | `0.26` | Bundled public root trust anchors (no OS cert store lookup) |
| `rusqlite` | `0.32`, features `["bundled"]` | SQLite engine compiled from source (`libsqlite3-sys` 0.30 bundled) |
| `rustls-pemfile` (dev) | `2` | Test fixture PEM parsing for the local rustls test server |

All crates were already present in the machine's cargo cache (`D:\cargo\registry`); the
lockfile was refreshed offline. `Cargo.lock` now contains `rustls 0.23.49`,
`webpki-roots 0.26.11`, `rusqlite 0.32.1`, `libsqlite3-sys 0.30.1`, `ring 0.17.14`.

Note: `ring` and bundled SQLite compile C sources via `cc`. On the build machine the
MSYS2 `gcc` (`D:\ucrt64\bin`) was broken (cc1 exited 127), so verification used
`CC="C:/Program Files/LLVM/bin/clang.exe" AR=".../llvm-ar.exe"` (clang targeting
`x86_64-w64-windows-gnu`). Linux uses its normal compiler unchanged.

## TLS 1.3 / HTTPS

* `TlsConfig` — TLS 1.3-only `ClientConfig` (`builder_with_protocol_versions(&[&TLS13])`),
  ALPN `http/1.1`. `with_webpki_roots()` (default), `with_der_roots(...)` for private CA /
  tests. No insecure verifier exists in this module.
* `TlsStream` — `StreamOwned<ClientConnection, TcpStream>`; `connect(host, port, config, timeout)`
  resolves DNS, tries each address with connect/read/write timeouts, and completes the
  handshake before returning. Exposes `protocol_version()`, `is_tls13()`, `alpn_protocol()`,
  `cipher_suite()`, `peer_certificate_count()`, `shutdown()`; implements `Read` + `Write`.
  An invalid server name returns `TlsError::InvalidDnsName`; certificate failures surface as
  `TlsError::Io` (rustls wraps them in `io::Error`) and never as success.
* `HttpsUrl` — `https://host[:port][/path][?query]` parser (IPv6 brackets included),
  `Host` header builder, relative/absolute redirect resolution; `http://` is rejected with
  `UnsupportedScheme`.
* `HttpsClient` — HTTP/1.1 framing over a fresh TLS 1.3 connection per request
  (`Connection: close`): `get`, `post(url, content_type, body)`, `request`/`request_with_headers`
  (custom headers + body), redirect following (301/302/303 switch POST→GET, 307/308 preserve
  method), `Content-Length` / chunked transfer decoding / EOF bodies, 128 KiB head limit,
  16 MiB default body cap, timeouts. Free functions `https_get`, `https_post`.
* `HttpResponse { status, reason, version, headers, body }` with case-insensitive
  `header`/`headers_all`, `text()`, `is_success()`, `is_redirect()`.
* Errors: `TlsError` (`Io`, `Dns`, `InvalidDnsName`, `Protocol`, `InvalidUrl`,
  `UnsupportedScheme`, `Http`, `ResponseTooLarge`, `TooManyRedirects`).

## SQLite wrapper (`rusqlite` bundled)

* `SqliteValue` — `Null | Integer(i64) | Real(f64) | Text(String) | Blob(Vec<u8>)`,
  `as_i64/as_f64/as_str/as_blob`, `type_code()` (SQLite column type codes), conversions
  from common Rust types.
* `SqliteError` — `Unavailable(msg)` (no engine), `Open(msg)`, `Sqlite{code,message}` (primary
  SQLite result code), `Misuse(msg)`; `code()`, `message()`, `is_unavailable()`.
  Errors always come from real engine/IO results; nothing is swallowed.
* `SqliteConnection` — `open` (RW+CREATE), `open_read_only`, `open_in_memory`, `close`,
  `exec(sql batch)`, `execute(sql, params)` (changed rows), `prepare(sql)`,
  `query(sql, params) -> SqliteResultSet`, `query_row`, `transaction()` /
  `transaction_with_behavior`, `last_insert_rowid()`, `changes()`, `is_autocommit()`,
  `busy_timeout()`.
* `SqliteStatement` — `bind(1-based idx, value)`, `bind_all`, `clear_bindings`,
  `parameter_count`, `column_count`, `column_names`, `query() -> SqliteRows` (streaming),
  `execute() -> changed rows`.
* `SqliteRow` / `SqliteResultSet` — `column(idx)`, `get(idx)`, `column_by_name(name)`,
  `column_names()`, `rows()`, `len()`, `values()`.
* `SqliteTransaction` — `exec`, `execute`, `query`, `prepare`, `commit`, `rollback`;
  dropping without commit rolls back (rusqlite default).
* `sqlite_version()`, `sqlite_version_number()` report the bundled engine version.

## Android `libsqlite.so` HLE facade

`SqliteHle` maps the C ABI `sqlite3_*` calls onto the bundled engine. Guest `sqlite3*`
and `sqlite3_stmt*` are opaque u64 handles; strings/blobs are read from and written to
`GuestMemory`.

* Integration entry point for `hle_thunks`:
  `hle.dispatch(symbol, &mut cpu, &mut mem) -> bool` (AAPCS64 regs; returns false for
  non-`sqlite3_*` or unhandled symbols). `sqlite3_bind_double` reads the double from
  `v0`; `sqlite3_column_double` writes the bits to both `x0` and `v0`.
  `SQLITE_HLE_SYMBOLS` lists every handled export for registration.
* Value-level entry point: `hle.call(symbol, &[u64], &mut mem) -> Option<u64>`.
* Implemented: `sqlite3_open`, `sqlite3_open_v2` (readonly flag + `:memory:`/`file:` URIs),
  `sqlite3_close(_v2)`, `sqlite3_exec` (NULL callback only; non-null callback returns
  `SQLITE_ERROR` with an error message instead of silently skipping it), `sqlite3_prepare(_v2)`,
  `sqlite3_step`, `sqlite3_finalize`, `sqlite3_reset`, `sqlite3_clear_bindings`,
  `sqlite3_bind_null/int/int64/double/text/blob`, `sqlite3_bind_parameter_count`,
  `sqlite3_column_count/name/type/int/int64/double/text/blob/bytes`,
  `sqlite3_errmsg/errcode/extended_errcode`, `sqlite3_changes`, `sqlite3_last_insert_rowid`,
  `sqlite3_libversion(_number)`, `sqlite3_busy_timeout`, `sqlite3_free`.
* Result semantics: `step` returns `SQLITE_ROW` per row then `SQLITE_DONE`; non-row
  statements execute on first `step` and return `SQLITE_DONE`; rows are materialized on
  first `step` (fine for app-scale queries). Failed prepare sets `*ppStmt = 0` and a real
  SQLite result code; `sqlite3_errmsg` returns the engine message. `sqlite3_reset`
  replays the statement with existing bindings (bindings are cleared only by
  `sqlite3_clear_bindings`).

## Tests (`m8/tests/m8_tls_sqlite.rs`)

* `tls13_stream_negotiates_and_get_post_roundtrip` — local rustls TLS 1.3 server with an
  embedded test CA + localhost leaf cert; asserts negotiated version is exactly TLS 1.3,
  ALPN `http/1.1`, cipher suite/peer cert present, and HTTPS GET/POST status/headers/body.
* `https_chunked_and_redirects` — chunked decoding, followed redirect, disabled redirect
  (302 + Location), 404 path.
* `https_rejects_untrusted_certificate_and_closed_port` — default webpki roots reject the
  test CA with a certificate error; a closed localhost port returns an error.
* `https_url_parsing_and_errors` — URL parsing incl. IPv6, scheme/URL/config errors.
* `sqlite_wrapper_crud_and_transactions` — CREATE/INSERT/SELECT/UPDATE/DELETE, bound
  params, `query`/`prepare`/`bind`/`column`, streaming rows, unique constraint code
  (`SQLITE_CONSTRAINT`), commit, rollback, uncommitted-drop rollback, syntax errors.
* `sqlite_file_database_roundtrip_and_unavailable_error_shape` — file DB create/reopen
  read-only, `SQLITE_READONLY` on write, missing-directory open fails, `Unavailable`
  error shape.
* `sqlite_hle_facade_crud_bind_step_column_and_libversion` — full guest-memory flow through
  the C-ABI facade: open_v2 `:memory:`, exec DDL, prepared INSERT with text/double/blob
  binds (incl. `dispatch` register path), SELECT with `column_count/name/text/blob/bytes/type`,
  `column_double` via `v0`, NULL handling, reset replay, BEGIN/ROLLBACK/COMMIT via exec,
  error codes/errmsg, unsupported exec callback, unknown symbol returns `None`.

## Integration notes

* `hle_thunks.rs` (owned by another agent) can add a `sqlite_hle: SqliteHle` field to
  `HleRegistry` and, in `dispatch`, call `sqlite_hle.dispatch(symbol, cpu, mem)` (returns
  true when handled) before falling through to the default `0`. All names in
  `SQLITE_HLE_SYMBOLS` can be pre-bound as HLE exports for `libsqlite.so`.
* The HTTPS client is synchronous/blocking like M7 `net_http::HttpClient`; callers on the
  guest/JNI path should invoke it from a worker thread when latency matters.
* No dependencies were added outside `m8/Cargo.toml` / `m8/Cargo.lock`; no other source
  files were modified.
