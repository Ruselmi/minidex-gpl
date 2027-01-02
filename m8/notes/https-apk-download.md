# M8 HTTPS/TLS 1.3 in `net_http` + real APK download in `app_store`

Owned files:
- `m8/src/net_http.rs`
- `m8/src/app_store.rs`
- `m8/tests/m8_net_https.rs`
- `m8/tests/m8_app_store_download.rs`
- `m8/notes/https-apk-download.md` (this file)

No new dependencies were added; `rustls` 0.23 (`ring`, `std`), `webpki-roots`
0.26 and dev-dependency `rustls-pemfile` 2 were already in `m8/Cargo.toml`.
`m8/src/lib.rs` and `Cargo.toml`/`Cargo.lock` were not touched.

## `net_http` (HTTP + HTTPS/1.1 client)

`HttpResponse { status, headers, body }` and `HttpClientState::request(method,
url, headers, body)` keep their previous signatures and `HttpResponse` fields.
`PushMessageQueue` is unchanged. Additive helpers:

- `HttpResponse::header(name)` (case-insensitive) and `is_success()`.
- `HttpClientState` builders: `with_timeout(Duration)`, `with_max_redirects(n)`,
  `with_max_body(bytes)`, `with_der_roots(Vec<Vec<u8>>)` (private CA / tests),
  `with_resolver(DnsResolver)`, plus `set_der_roots(...)`.
- `get(url)` and `post(url, content_type, body)` convenience wrappers.
- Defaults: 10 s connect/read/write timeout, 5 redirects, 256 MiB max body;
  trust anchors are `webpki-roots` unless DER roots are supplied.

Behaviour:

- URL parser accepts `http://` and `https://` (default ports 80/443, IPv6
  literals, query-only paths, fragments stripped; userinfo rejected).
- DNS goes through `crate::net_dns::DnsResolver` (`resolve_host`) and each
  resolved address is tried with `net_dns::connect_tcp_timeout`.
- HTTPS uses a `rustls` `ClientConfig` pinned to TLS 1.3 only (ring provider,
  ALPN `http/1.1`) and verifies the host name via `ServerName`; untrusted or
  mismatched certificates fail the handshake.
- Request includes `Host`, `User-Agent`, `Accept`, `Connection: close`, caller
  headers, and `Content-Length` for bodies/body-bearing methods.
- Response parsing is streaming: status/header line limits (128 KiB head,
  32 KiB line), `Content-Length` read-exact, chunked transfer decoding with
  trailers, connection-close bodies with a max-body cap; HEAD/204/304/1xx have
  no body. `requests_sent` counts network attempts (including redirect hops).
- Redirects (301/302/303/307/308) are followed; 303 and 301/302 on non-HEAD
  switch to GET and drop the body, 307/308 keep method/body. Relative and
  scheme-relative `Location` values resolve against the current URL. A chain
  that started at `https://` never redirects to `http://` (error mentions
  `downgrade`); redirect loops fail with `too many redirects`.
- I/O timeout errors surface as connect/read failures (the socket timeout is
  applied to connect, reads and writes).

## `app_store` (real APK download)

`AppCatalogEntry` gained `expected_sha256: Option<String>`;
`parse_fdroid_repo_lines` now accepts `pkg|name|version|url[|sha256]`.
Additive state on `AppStoreManager`: failures (`DownloadFailure { package_id,
url, error }`), last/current downloads (`ApkDownload { package_id, name,
source, url, dest_path, version, bytes, sha256, from_cache, verified }`),
`download_attempts`, `cache_hits`, and an `allow_insecure_http` opt-in
(default false).

Methods:

- `download_apk(pkg, dest_dir)` — default HTTPS client + catalog digest.
- `download_apk_with(&mut client, pkg, dest_dir, expected_sha256, force)` —
  caller-supplied `HttpClientState` (private CA tests), optional digest
  override, cache bypass.
- `set_entry_sha256(pkg, sha)`, `failures()`, `clear_failures()`,
  `downloads()`, `last_download(pkg)`, `download_attempts()`, `cache_hits()`,
  `set_allow_insecure_http(bool)`.
- Public helpers: `safe_file_name(input)`, `sha256_hex(bytes)`, and incremental
  `Sha256` (FIPS 180-4, no external crate).

Download behaviour:

- Catalog resolution via `find_package`; unknown packages are recorded as
  failures.
- URLs must be `https://`; `http://` is rejected for secure sources (recorded
  failure) unless `allow_insecure_http` is explicitly enabled. Redirect
  downgrades are already refused by `net_http`.
- Destination is `dest_dir/<safe pkg>-<safe version>.apk`: only ASCII
  alphanumerics, `.`, `_`, `-` survive, other characters become `_`, leading
  dots are stripped and the component is capped at 120 chars, so package or
  version strings containing `..` or path separators cannot escape `dest_dir`.
  `plan_download` uses the same naming.
- Idempotent cache: an existing non-empty destination file is returned with
  `from_cache: true` when it matches the expected digest (or no digest is
  configured), without any network request; a mismatched cache file is
  re-downloaded. `force` bypasses the cache.
- Successful responses must be 2xx with non-empty bytes; bytes are SHA-256
  hashed, optionally verified against the caller/catalog digest (mismatch
  fails before anything is finalized), then written to `<dest>.part` and
  renamed atomically (existing file removed first on Windows).
- Every failure is appended to `failures()` with package id, URL and error
  text, and the error is returned to the caller.

## Tests

`m8/tests/m8_net_https.rs` (4 tests; local rustls TLS 1.3 server with an
ephemeral test CA/leaf for `localhost`/`127.0.0.1`):

1. `https_tls13_get_post_chunked_and_redirects` — GET, POST echo, chunked,
   connection-close body, 302 redirect, 303 POST→GET, 404.
2. `https_redirects_do_not_downgrade_or_loop` — https→http redirect refused,
   redirect loop fails, `with_max_redirects(0)` returns the 302.
3. `https_rejects_untrusted_certificate_and_wrong_host` — default webpki roots
   reject the test CA; a `net_dns` hosts-resolved non-SAN host name fails TLS
   verification; `localhost` SAN succeeds.
4. `timeout_is_reported_and_plain_http_still_works` — slow handler trips the
   150 ms timeout quickly; plain `http://` Content-Length and chunked still work.

`m8/tests/m8_app_store_download.rs` (6 tests):

1. `sha256_known_vectors` — FIPS vectors for `sha256_hex`.
2. `app_store_downloads_apk_over_https_with_sha_and_idempotent_cache` — HTTPS
   download, SHA-256 verify, file bytes on disk, second call served from cache
   with zero extra server requests.
3. `app_store_download_follows_redirects_and_chunked_transfer` — redirect +
   chunked APK downloads.
4. `app_store_rejects_sha_mismatch_and_records_failures` — digest mismatch
   leaves no final file, 404 and unknown-package failures recorded,
   corrected digest succeeds.
5. `app_store_rejects_http_urls_unless_explicitly_allowed` — http refused by
   default + failure recorded; opt-in plain HTTP download works.
6. `app_store_plan_uses_safe_file_names_against_traversal` — safe names and
   traversal attempts.

Run (from `m8/`):

```
CARGO_TARGET_DIR=D:\cargo\target cargo test --test m8_net_https
CARGO_TARGET_DIR=D:\cargo\target cargo test --test m8_app_store_download
CARGO_TARGET_DIR=D:\cargo\target cargo test --test m8_integration http_client_loopback_rest_and_push_message_queue
CARGO_TARGET_DIR=D:\cargo\target cargo test --test m8_integration app_store_fdroid_aurora_and_microg_default
```

All test code is platform-neutral (loopback TCP + rustls only; Linux and
Windows both supported; no OpenSSL or OS TLS stack required).
