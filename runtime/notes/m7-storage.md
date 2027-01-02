# M7.4 storage and network basics

`src/storage.rs` is a dependency-free (std only) host backend for the four
storage/network APIs Android apps use most: `SharedPreferences`, sandboxed
files, `org.json`, and plain HTTP. Everything is re-exported at
`minidex_runtime::storage::*` with a single `StorageError` type:

| Variant | Meaning |
|---------|---------|
| `Io(std::io::Error)` | filesystem/socket failure |
| `InvalidPath(String)` | absolute path, `..`, `:`, reserved device name, escape via symlink, bad prefs name |
| `InvalidData(String)` | malformed XML/HTTP framing, invalid method/header, bad HTTP header value |
| `UnsupportedScheme(String)` | `https://` or any non-`http` scheme |
| `InvalidUrl(String)` | unparsable URL, userinfo, bad port, whitespace in URL |
| `Http(String)` | malformed status line, bad/truncated body, limits exceeded |
| `Timeout(String)` | connect/read/write exceeded the configured timeout (`is_timeout()`) |

`StorageResult<T>` is `Result<T, StorageError>`; `StorageError` implements
`Display`, `Error` and `From<std::io::Error>`.

Files covered: `runtime/src/storage.rs`, `runtime/tests/m7_storage.rs`, this note.

## SharedPreferences (`storage::SharedPreferences`, `storage::PrefValue`)

In-memory `BTreeMap` plus optional XML file. Pref values keep their Android
type exactly:

```rust
pub enum PrefValue { String(String), Int(i32), Long(i64), Float(f32), Boolean(bool) }
```

API:

* Construction: `in_memory()`/`new()`, `open(path)` (loaded if present, never
  creates the file until the first save), `from_xml(xml)`.
* Reads: `get(key) -> Option<&PrefValue>`, typed `get_string/get_int/get_long/
  get_float/get_bool` (strict: `get_int` on a string key returns `None`; `Int`
  and `Long` are distinct), `get_*_or(key, default)`, `contains`, `get_all`
  (`&BTreeMap<String, PrefValue>`, sorted keys), `len`, `is_empty`, `iter`,
  `path`.
* Writes: `put(key, PrefValue) -> Option<old>`, `put_string`, `put_int`,
  `put_long`, `put_float`, `put_bool`, `remove(key) -> Option<old>`, `clear`.
* Persistence: `commit()` and `apply()` (both synchronous, both return
  `StorageResult<()>`; no-op for in-memory stores) and `reload()`. `to_xml()`
  serializes at any time.

XML matches Android's format:

```xml
<?xml version='1.0' encoding='utf-8' standalone='yes' ?>
<map>
    <string name="name">héllo &lt;world&gt; &amp; "friends"</string>
    <int name="count" value="-42" />
    <long name="big" value="9000000000" />
    <float name="ratio" value="2.5" />
    <boolean name="enabled" value="true" />
</map>
```

Parser details: accepts the XML declaration, comments, processing
instructions, self-closing root/elements, entity references (`&amp; &lt; &gt;
&quot; &apos; &#65; &#x2713;`), and skips unknown elements such as `<set>`
without failing the load. Malformed XML, missing `name`, or an invalid
number/boolean under a known element yields `StorageError::InvalidData`.
Floats accept `NaN`, `Infinity`, `-Infinity` for roundtrip. An empty or
whitespace-only file loads as an empty map.

`commit`/`apply` write atomically: contents go to a sibling
`.{name}.{pid}.tmp` file, `sync_all` is called, and the temp file is renamed
over the target (with a remove-and-retry fallback on Windows). Temp files are
cleaned up on failure.

## Sandboxed files (`storage::Sandbox`, `storage::AppDirs`)

`Sandbox::new(root)` confines every relative path beneath `root`:

* `resolve(rel) -> StorageResult<PathBuf>` normalizes the relative path.
* Files: `read`, `read_to_string`, `write`, `write_string`, `append`,
  `delete` (file, directory tree, or symlink; `Ok(false)` when missing;
  deleting the root is rejected), `list(rel)` (sorted entry names like
  `File.list()`), `mkdir` (recursive), `exists`, `is_file`, `is_dir`, `size`,
  `root()`.

Path rules (`normalize_rel`, public): `/` and `\` both split components; `.`
and empty components are dropped; the following are rejected with
`InvalidPath`:

* absolute paths (`/x`, `\x`, `C:\x`),
* any `..` component (path traversal),
* NUL and `:` anywhere (drive/ADS tricks),
* Windows reserved device names (`CON`, `PRN`, `AUX`, `NUL`, `COM1-9`,
  `LPT1-9`, with or without extension).

Additionally, once the sandbox root exists, `resolve` canonicalizes the
nearest existing ancestor and rejects it if the real path does not start with
the canonical root, so a symlink inside the sandbox cannot point outside.

`AppDirs::new(base, package)` (package validated as `[A-Za-z0-9._-]+`, no
`..`) lays out `<base>/app_data/<package>/{files,cache,code_cache,
shared_prefs,databases}` mirroring Android's `/data/data/<pkg>/...`:

* `files()`, `cache()` return `Sandbox` instances for those two dirs.
* `files_dir()`, `cache_dir()`, `code_cache_dir()`, `shared_prefs_dir()`,
  `databases_dir()`, `data_dir()` return the paths.
* `shared_prefs_path(name)` maps `name` to `shared_prefs/<name>.xml`
  (appending `.xml` unless already present; rejects `/`, `\`, `..`, `:`, NUL).
* `shared_prefs(name)` opens/loads that file as `SharedPreferences`.

## JSON (`storage::JsonValue`, `storage::JsonNumber`, `storage::JsonError`)

```rust
pub enum JsonNumber { Int(i64), Float(f64) }
pub enum JsonValue { Null, Bool(bool), Number(JsonNumber), String(String),
                     Array(Vec<JsonValue>), Object(Vec<(String, JsonValue)>) }
```

Integer literals stay exact `i64` (overflow falls back to `f64`); literals
with `.` or an exponent parse as `Float`. Object entries keep insertion order;
duplicate keys from input keep the last value (org.json behaviour).

Parsing/serialization:

* `JsonValue::parse(&str)` / `parse_bytes(&[u8])` / `str::parse::<JsonValue>()`
  parse a complete document; trailing content is an error. A leading UTF-8 BOM
  is tolerated. Nesting deeper than `MAX_DEPTH` (256) is rejected.
* Full JSON string escapes: `\" \\ \/ \b \f \n \r \t \uXXXX`, including
  surrogate pairs (`\uD83D\uDE00` → 😀); lone surrogates, invalid hex,
  truncated escapes, unknown escapes and raw control characters are errors.
* Numbers: strict JSON grammar (no leading zeros, no `+`, no `NaN`/`Infinity`,
  digits required around `.`/exponent). Out-of-range values error.
* `to_json_string()` / `Display` writes compact JSON. Non-ASCII stays raw
  UTF-8; `"`, `\` and control characters are escaped (`\b \f \n \r \t`,
  otherwise `\u00xx`). Non-finite floats serialize as `null`. Floats use
  Rust's `Debug` formatting so `2.0` serializes as `2.0` and reparses as a
  `Float` (roundtrip preserves `Int` vs `Float`).
* `JsonError { pos, message }` reports the byte offset; `Display` is
  `JSON error at byte N: ...`.

Accessors: `is_null`, `as_bool`, `as_str`, `as_i64`, `as_f64`, `as_array`,
`as_object` (+ `_mut` variants), `get`/`get_mut` (object key), typed
`get_str/get_i64/get_f64/get_bool/get_array/get_object`, `index(i)` for
arrays, `set(key, value) -> bool` (insert or replace; false if not an object),
`push(value) -> bool`, `remove(key) -> Option<JsonValue>`, `len`, `is_empty`.
Constructors `int`, `float`, `string`, `array`, `object`.

## HTTP client (`storage::HttpClient`, `HttpRequest`, `HttpResponse`)

`HttpRequest` (cloneable, builder-style): `new(method, url)`, `get(url)`,
`post(url, body)`, `put(url, body)`, `delete(url)`, plus `.header(name,
value)`, `.body(bytes)`, `.timeout(duration)`, `.max_body(bytes)`,
`.send()`.

`HttpClient { timeout, max_body }` defaults: 30 s connect/read/write timeout,
64 MiB body limit. `with_timeout`, `with_max_body`, `send(&HttpRequest)`,
`get`, `post(url, content_type, body)`, `put`, `delete`. Per-request
`timeout`/`max_body` override client defaults when set. Convenience functions
`http_get(url)` and `http_post(url, content_type, body)` use the defaults.

`HttpResponse { version, status, reason, headers: Vec<(String, String)>,
body: Vec<u8> }` with `header(name)` (case-insensitive first match),
`headers_all(name)`, `text()` (lossy UTF-8), `json() -> Result<JsonValue,
JsonError>`, `is_success()` (2xx).

Behavior:

* Only `http://` is supported. `https://` returns
  `StorageError::UnsupportedScheme` with a message naming https and the
  missing TLS backend; it never falls back to plaintext. Other schemes,
  userinfo (`user:pass@host`), invalid ports and URLs containing whitespace or
  control characters return `InvalidUrl`.
* Request: `METHOD path HTTP/1.1`, `Host` (IPv6 brackets and non-80 ports
  handled), `User-Agent: minidex-http/0.1`, `Accept: */*`, user headers,
  `Content-Length` for bodies/POST/PUT/PATCH (unless the caller set
  `Content-Length`/`Transfer-Encoding`), `Connection: close`. Header names
  with spaces/control chars or values with CR/LF/NUL are rejected with
  `InvalidData` before connecting (header injection guard).
* Response: status line (version, 3-digit status, optional reason), headers
  parsed into the vector in arrival order, `\r\n\r\n` and `\n\n` head
  terminators accepted. Body framing: chunked (`Transfer-Encoding: chunked`,
  chunk extensions ignored, trailers consumed), `Content-Length` (exact read,
  early EOF is `Http`), or read-to-EOF when neither is present. `HEAD`,
  `1xx`, `204`, `304` have no body regardless of headers. Header block capped
  at 256 KiB; bodies capped by `max_body`.
* Errors: DNS/connect failures map to `Http` (resolution) or `Io` (connect);
  socket timeouts (connect, read, write) map to `Timeout`. Malformed status
  line/status code/header line/Content-Length/chunk framing map to `Http`.
* Not supported: redirects (3xx returned as-is), TLS, proxies, cookies,
  gzip/deflate decoding, HTTP/2, keep-alive reuse. Every request opens a fresh
  connection.

## Native integration notes (vm/natives, not changed here)

Nothing in `lib.rs`, `vm.rs`, `Cargo.toml` or CI was touched; the host
backend calls these types through the existing per-app host state. Suggested
mapping for the Java natives:

| Java API | Host call |
|----------|-----------|
| `Context.getFilesDir()` / `getCacheDir()` / `getCodeCacheDir()` | `AppDirs::files_dir()` / `cache_dir()` / `code_cache_dir()`, returned as a path string; file natives go through `AppDirs::files()` / `cache()` `Sandbox` |
| `Context.getSharedPreferences(name, mode)` | `AppDirs::shared_prefs(name)`; keep the loaded `SharedPreferences` (or a handle table keyed by path) in per-app state |
| `SharedPreferences.getString/int/long/float/boolean(key, def)` | `get_string_or` / `get_int_or` / `get_long_or` / `get_float_or` / `get_bool_or` |
| `SharedPreferences.getAll()` | iterate `get_all()` into a `HashMap` |
| `SharedPreferences.Editor.putX/remove/clear` | `put_*` / `remove` / `clear` on a working copy (Android editors batch); `apply()`/`commit()` call `apply()`/`commit()` and return `boolean` (`true` unless `StorageError::Io`) |
| `java.io.File` / `FileInputStream` / `FileOutputStream` under app dirs | `Sandbox` methods; map `InvalidPath` to `SecurityException`/`IOException` and `Io` to `IOException` |
| `org.json.JSONObject` / `JSONArray` / `JSONTokener` | `JsonValue::parse` (JSONTokener semantics for whole input) and `JsonValue` accessors; `JSONException` ← `JsonError` with `pos`; `toString` ← `to_json_string()`; `opt*` returns fallback on missing/wrong type; `getInt` on `Float` may use `as_i64()` |
| `org.json.JSONObject.put(name, value)` | `set(name, JsonValue)` wrapping Java types: `String`→`String`, `Integer`/`Long`→`JsonValue::int`, `Double`/`Float`→`JsonValue::float`, `Boolean`→`Bool`, JSONObject/JSONArray→`Object`/`Array`, `null`→`Null` |
| `java.net.HttpURLConnection` / `URL.openConnection` | `HttpClient` with per-connection timeouts and request properties mapped to `HttpRequest::header`; `getResponseCode()` ← `status`, `getInputStream()` ← `body`, `getErrorStream()` ← `body` for status ≥ 400, `getHeaderField` ← `header()` (iteration for multi-values), `getResponseMessage()` ← `reason` |
| `HttpsURLConnection` | must fail at connect with `IOException`/`SSLHandshakeException` carrying the `UnsupportedScheme` message (no silent downgrade) |
| `URLConnection.setConnectTimeout/setReadTimeout` | one combined timeout is supported via `HttpRequest::timeout`; the smaller non-zero value is the closest match |

Operational notes:

* Prefs handles are plain structs: wrap them in `Arc<Mutex<...>>` in the VM
  host state if Java threads/natives can access them concurrently. `commit`
  should be serialized per file by that lock; there is no cross-process file
  lock.
* `Sandbox` paths are relative to the sandbox root (e.g. `notes/a.txt`), not
  absolute paths. `File` natives should reject absolute paths outside
  `data_dir()` before translating to a sandbox-relative path; `files_dir()`
  and `cache_dir()` give the prefix to strip.
* Store JSON as `JsonValue` in the Java object registry or re-serialize on
  write; numbers should preserve the `Int`/`Float` distinction above.
* HTTP calls block: run them on the native call path only if the VM tolerates
  blocking (no async plumbing is provided here). Default 30 s timeout keeps a
  stalled server from hanging the app forever; adjust via `HttpClient`.

## Tests

`tests/m7_storage.rs` (19 integration tests) plus 11 in-file unit tests cover:

* prefs: XML shape/escaping, all five types, type strictness, in-memory XML
  roundtrip, commit/apply/clear/remove persistence, atomic temp cleanup,
  Android-style XML entities, unknown `<set>` skipping, malformed XML and
  invalid values, float specials (in-file).
* sandbox: read/write/write_string/append/delete/list/mkdir/exists/is_file/
  is_dir/size/path normalization, recursive delete, root-delete rejection,
  traversal/absolute/drive/device-name/colon/NUL rejection, `AppDirs` layout,
  package/name validation and SharedPreferences via `AppDirs`.
* JSON: nested document parse/serialize roundtrip, escaping and unicode
  (including surrogate pairs and control chars), number grammar and
  int/float preservation, error messages/positions, depth limit, invalid
  UTF-8, object/array mutation helpers (in-file + integration).
* HTTP (all against a local `TcpListener` loopback server): GET headers/body
  and request capture (Host, Connection, User-Agent, no Content-Length),
  binary body, EOF-terminated HTTP/1.0 body, POST/PUT/DELETE bodies and
  headers, 204/304/HEAD bodyless handling, empty reason phrase,
  chunked response with extensions + trailers + split writes + JSON body,
  truncated/malformed status/header/chunk responses, connection closed before
  headers, max-body limits (Content-Length and chunked, per-request
  override), https rejection, invalid URLs, header/method injection rejection,
  connection refused, and a stalled server hitting the read timeout.

Run:

```sh
cd runtime && cargo test --test m7_storage --lib -j 1
```

When the shared workspace is compiling other agents' modules, the same
module can be exercised in isolation by compiling `src/storage.rs` through a
scratch crate (`#[path = ".../runtime/src/storage.rs"] pub mod storage;`) with
a private `CARGO_TARGET_DIR` — this is how the results below were confirmed
while `src/cache.rs` was transiently broken by another agent.

Latest run: 11 lib unit tests + 19 integration tests passed
(`test result: ok. 11 passed` / `test result: ok. 19 passed`).
