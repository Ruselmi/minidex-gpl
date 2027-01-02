# M6.2 `binder_parcel` — clean-room Android Parcel binary codec

`src/binder_parcel.rs` implements the Android `Parcel` wire format in pure Rust
(no `unsafe`, no JNI, no `libbinder`, no code borrowed from other runtimes).
It complements `binder_client.rs` (which shells out to platform binaries) by
providing the binary reader/writer needed to decode/encode Binder transaction
payloads and AIDL-style request preambles.

## Wire format covered

Every value is little-endian and every payload is padded to a 4-byte boundary
(`ALIGNMENT = 4`).

| Parcel kind | Encoding |
|---|---|
| `int` / `uint` | 4-byte LE word |
| `long` | 8-byte LE word |
| `float` / `double` | IEEE-754 bits in LE order (4 / 8 bytes) |
| `bool` | one 32-bit word, `0` or `1` |
| `byte` | one 32-bit word (like Android `Parcel.writeByte`) |
| `String16` | `i32` UTF-16 code-unit count, code units, NUL terminator, pad; `-1` = null |
| `String8` | `i32` UTF-8 byte count, bytes, NUL terminator, pad; `-1` = null |
| byte array | `i32` byte count, bytes, pad; `-1` = null |
| int array | `i32` count, `count` × `i32`; `-1` = null |
| interface token | strict-mode policy `i32`, then `String16` descriptor (`Parcel.writeInterfaceToken`) |
| call header | interface token, then transaction code `u32` |
| nullable object | presence word `1` = present, `0` = null |
| Parcelable header | class-name `String16`, then flags `i32`; null class name = null Parcelable |

Note on the call header: real Binder passes the transaction `code` out-of-band
to `IBinder.transact(code, data, reply, flags)`, and the data parcel begins with
the interface token. `write_call_header` / `begin_service_call` additionally
encode the code as the word right after the token so a request buffer is
self-contained and round-trippable; `parse_service_call` returns the header plus
a reader positioned at the first argument. On a real transaction, use
`write_interface_token` / `enforce_interface` and pass the code separately.

## API

- `ParcelWriter` (`new`, `with_capacity`, `position`, `len`, `is_empty`,
  `as_bytes`, `into_bytes`, `clear`):
  `write_int`, `write_uint`, `write_long`, `write_bool`, `write_byte`,
  `write_float`, `write_double`,
  `write_string16`, `write_opt_string16`, `write_null_string16`,
  `write_string8`, `write_opt_string8`, `write_null_string8`,
  `write_byte_array`, `write_opt_byte_array`, `write_null_byte_array`,
  `write_int_array`, `write_opt_int_array`, `write_null_int_array`,
  `write_interface_token`, `write_interface_token_with_policy`,
  `write_call_header`, `write_presence`, `write_null`,
  `write_parcelable_header`, `write_null_parcelable_header`.
- `ParcelReader<'a>` (`new`/`from_bytes`, `position`, `data_size`,
  `remaining`, `is_empty`, `as_bytes`): `read_int`, `read_uint`, `read_long`,
  `read_bool`, `read_byte`, `read_float`, `read_double`, `read_string16`,
  `read_required_string16`, `read_string8`, `read_required_string8`,
  `read_byte_array`, `read_int_array`, `read_interface_token`,
  `enforce_interface`, `read_call_header`, `enforce_call`, `read_presence`,
  `read_null`, `read_parcelable_header`.
  String/array reads return `Option` (`None` for the `-1` null marker) and
  validate lengths, padding, bounds and text encoding.
- `ParcelError` (typed, `Display` + `std::error::Error`):
  `UnexpectedEof { offset, needed, available }`, `InvalidLength { kind, length }`,
  `UnexpectedNull(kind)`, `InvalidString16`, `InvalidString8`,
  `InvalidBoolean(word)`, `InvalidPresence(word)`, `ExpectedNull(word)`,
  `MissingInterfaceToken`, `InterfaceMismatch { expected, actual }`,
  `CodeMismatch { expected, actual }`.
- Structs: `InterfaceToken { descriptor, strict_mode_policy }`,
  `ServiceCallHeader { interface, strict_mode_policy, code }`,
  `ParcelableHeader { class_name, flags }`.
- Free functions: `begin_service_call(interface, code) -> ParcelWriter`,
  `parse_service_call(bytes) -> Result<(ServiceCallHeader, ParcelReader), ParcelError>`.
- Constants: `ALIGNMENT = 4`, `NULL_LENGTH = -1`,
  `DEFAULT_STRICT_MODE_POLICY = 0`.

## Bounds / malformed-input behavior

- Every fixed-width read uses a checked `take(n)`; short buffers return
  `UnexpectedEof` with the cursor offset, bytes needed and bytes available.
  A failed bulk read does not advance the cursor past its length prefix.
- Length prefixes below `-1` return `InvalidLength`.
- Padded sizes are computed with checked arithmetic; overflow is an error.
- `String16` payloads are decoded with `String::from_utf16` (unpaired
  surrogates → `InvalidString16`); `String8` payloads with `std::str::from_utf8`
  (`InvalidString8`). The trailing NUL terminator is consumed but not required
  to be zero (matching lenient framework decoding).
- Boolean words and presence markers accept only `0`/`1`.
- `enforce_interface`/`enforce_call` compare the descriptor (and code) and
  return typed mismatch errors; a null token descriptor is rejected.

## Tests

`cargo test --test m6_parcel_codec --lib -j 1` (from `runtime/`):

- exact little-endian byte layouts for primitives, `String16` (including pad),
  `String8`, byte arrays, int arrays, interface token and Parcelable header;
- roundtrips for all primitives, unicode + empty + null strings, odd-length
  arrays (padding), mixed sequences with exact consumption;
- service call pattern: `begin_service_call` → args → `parse_service_call`,
  `enforce_call` success/code mismatch/descriptor mismatch, custom strict-mode
  policy, UTF-16 length counted in code units;
- Parcelable presence/header roundtrips and null forms;
- malformed inputs: empty/truncated primitives, negative lengths other than
  `-1`, lying string/array lengths, truncated arrays, invalid UTF-8/UTF-16
  payloads, invalid boolean/presence/null words, missing interface token,
  missing transaction code, and error display text.

## Integration notes

- `lib.rs` already declares `pub mod binder_parcel;`; no other module was
  modified.
- `ipc.rs` keeps its own lightweight UTF-8 `Parcel` for the loopback TCP
  transport; this module is for real Android Parcel bytes (e.g. decoding the
  hex words returned by `binder_client::parse_call_words`, or building request
  parcels for `service call`-style invocations).
- `ParcelWriter` and `ParcelReader` are independent; a caller can decode a
  reply with `ParcelReader::new(&bytes)` and encode a request with
  `begin_service_call(descriptor, code)`.
