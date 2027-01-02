# M7.4 HTTP/1.1 helpers (`src/net_http.rs`)

Standalone, dependency-free HTTP/1.1 client/server helpers built only on
`std::net` and `std::io`. The module is self-contained: it can be included
from `lib.rs` as `mod net_http;` (or tested directly with
`#[path = "../src/net_http.rs"] mod net_http;`), and touches no other crate
files.

## Public API

### Errors
- `HttpError` with `Io`, `InvalidUrl`, `UnsupportedScheme`, `InvalidEncoding`,
  `Protocol`, `Timeout`, `TooManyRedirects`, `BodyTooLarge`; `Display`,
  `std::error::Error`, `From<io::Error>`, and `is_timeout()`.
- `HttpResult<T> = Result<T, HttpError>`.

### URL
- `Url::parse(&str)` – parses `http://host[:port][/path][?query][#frag]`.
  - Only `http` is accepted; `https://` and any other scheme return
    `UnsupportedScheme`.
  - Host is lowercased, port defaults to 80, path defaults to `/`.
  - Bracketed IPv6 literals are supported (`http://[::1]:8080/x`).
  - Userinfo (`user:pass@host`) is rejected; use `HttpRequest::basic_auth`.
  - Invalid ports, empty hosts, bad IPv6 brackets and missing schemes return
    `InvalidUrl`.
- Fields: `scheme`, `host`, `port`, `path`, `query` (raw, no `?`).
- Helpers: `host_header()`, `path_and_query()`, `with_query(&QueryParams)`,
  `append_query(&QueryParams)`, `join(location)` for redirect resolution
  (absolute URL, `//host/path`, `/path`, `?query`, relative path), `Display`.

### Encoding and query params
- `percent_encode` / `percent_decode` – RFC 3986 unreserved set; decode
  validates `%XX` escapes and UTF-8.
- `form_urlencode` / `form_urldecode` – `application/x-www-form-urlencoded`
  (`+` for spaces).
- `QueryParams` – ordered builder: `new()`, `add()`, `with()` (chainable),
  `encode()`, `pairs()`, `len()`, `is_empty()`.
- `base64_encode`, `basic_auth_value(user, pass)`.

### Request builder
`HttpRequest` (method uppercase, parsed `Url`, headers, optional body,
timeout, max body, redirect limit, optional basic auth):
- Constructors: `new(method, url) -> HttpResult`, `from_url(method, Url)`,
  `get`, `head`, `delete`, `post`, `put` (the latter four return
  `HttpResult<Self>` because the URL is parsed).
- Setters: `header`, `set_header`, `body`, `timeout`, `max_body`,
  `follow_redirects`, `basic_auth`.
- `send()` uses a fresh `HttpClient`; `to_wire()` serializes the request with
  `Host`, `User-Agent`, `Accept: */*`, `Connection: close` and
  `Content-Length` filled in automatically. Header names/values are validated
  (no CR/LF, token-only names).

### Response
`HttpResponse` fields: `version`, `status`, `reason`, `headers`, `body`,
`url` (final URL on client responses), `redirects`. Methods: `new(status,
body)`, `with_header`, `header`, `headers_all`, `text`, `is_success`,
`is_redirect`, `to_wire`, `write_to`. `reason_phrase(status)` provides the
standard reason text.

### Client
`HttpClient` (`Default`): `timeout` (default 15 s), `max_redirects` (default
5), `max_body` (default 16 MiB), `user_agent`, `jar`; builder `with_*`
methods; `send(&HttpRequest)`, `get(url)`, `post(url, body)`, cookie
accessors.
- Connects with `TcpStream::connect_timeout` over all resolved addresses and
  applies the same timeout to read and write. Timed-out socket operations map
  to `HttpError::Timeout`.
- Response decoding: interim 1xx responses are skipped; `HEAD`/204/304/101
  have no body; `Transfer-Encoding: chunked` (extensions and trailers
  handled) takes precedence over `Content-Length`; conflicting
  `Content-Length` values are a protocol error; otherwise the body is read
  until EOF. Bodies are capped by `max_body`.
- Request framing: `Connection: close`, `Host`, `User-Agent`, `Accept`;
  `Content-Length` is always recomputed from the actual body (user-supplied
  Content-Length is ignored). POST/PUT/PATCH with no body send
  `Content-Length: 0`.
- Redirects: 301/302/303/307/308 with `Location`; 303 and 301/302 after a
  non-GET/HEAD request switch to `GET` and drop the body/content-type; auth
  headers are dropped on cross-origin redirects; exceeding the limit returns
  `TooManyRedirects`. Cookies from each response are stored before the next
  redirect hop so the follow-up request carries them.

### Cookies
- `Cookie { name, value, domain, path, host_only, secure }`.
- `CookieJar`: `insert`, `remove`, `clear`, `store_from_headers`,
  `header_for(&Url)`, `cookies()`, `len()`. Domain (`host_only` exact,
  otherwise suffix) and RFC 6265 path matching; default path derived from the
  request path; `Max-Age<=0` deletes the matching cookie. Secure cookies are
  never sent because only `http` is supported.
- `parse_set_cookie(header, url)` parses a single `Set-Cookie` header.

### Server helpers
- `HttpResponse::new` + `with_header` + `to_wire`/`write_to` serialize a
  response (auto `Content-Length` unless present or 204/304).
- `read_request_head(&mut BufRead, limit)` parses a request line and headers
  into `(method, target, version, headers)`, returning `Ok(None)` on clean
  EOF; the body is left in the reader.
- `HttpRequest::to_wire()` serializes request bytes for tests or simple
  forwarding.

## Notes and limitations
- No TLS (by design), no proxy support, no persistent connections (the
  client always sends `Connection: close` and opens one socket per hop).
- Cookies are session-only: `Expires` and `Max-Age>0` are not persisted, and
  cookie values are not quoted/unquoted.
- Only the 128 KiB header cap and 32 KiB line cap guard against oversized
  response heads; `max_body` guards bodies.
- The response body of a redirect is still read (to keep the connection
  state clean) before the next hop is requested.

## Verification
`runtime/tests/m74_http.rs` includes the module via
`#[path = "../src/net_http.rs"] mod net_http;` and exercises a real local
`TcpListener`:

1. URL parsing/display and redirect `join` resolution (http-only, IPv6).
2. Percent/form encoding, invalid escapes, query param builder.
3. Base64 / basic auth encoding.
4. GET with custom headers and query string (request capture assertions).
5. POST body + content-type + basic auth, echoed response body.
6. Redirect chain with relative Location and POST→GET method change.
7. Redirect limit enforcement (`TooManyRedirects`).
8. 404 response status/reason/body.
9. Chunked response with chunk extension and trailers.
10. Cookie jar domain/path matching, default path, Max-Age removal, Secure.
11. Redirect storing cookie before following.
12. Close-delimited body and 204 no-body response.
13. Read timeout reporting.
14. Server helper wire serialization, `read_request_head`, header/method
    injection rejection.

Run directly (works even when the shared cargo build directory is locked):

```
rustc --edition 2021 --test tests/m74_http.rs -o m74_http_test.exe
./m74_http_test.exe
```

Result: 14 passed, 0 failed (0.48 s). The file also compiles warning-free as
a standalone library module.
