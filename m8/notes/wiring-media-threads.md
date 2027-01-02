# M8 wiring: OS threads + hardware video decode

Scope: `m8/src/hle_thunks.rs`, `m8/src/media_codec.rs`,
`m8/tests/m8_wiring_media_threads.rs`. No changes to `lib.rs`, Cargo files, or
peer modules.

## Thread runtime wiring (`HleRegistry`)

`HleRegistry` now holds an optional `ThreadBridge` (`ThreadRuntime` +
`authoritative_memory` flag). By default nothing is attached, so every existing
`HleRegistry::new()` path keeps the classic cooperative `PthreadState`
behaviour (all previous tests unchanged).

New API on `HleRegistry`:

- `attach_thread_runtime(rt)` / `with_thread_runtime(rt)` — route
  `pthread_mutex_*`, `pthread_cond_*`, `pthread_key_*`/`pthread_setspecific`/
  `pthread_getspecific`, `pthread_self`, `pthread_equal`, `sched_yield`,
  `usleep`, `nanosleep` to the runtime's address-keyed tables. `pthread_create`
  stays cooperative in this mode because the runtime does not own the caller's
  `GuestMemory`.
- `attach_shared_thread_runtime(rt)` — same, and declares the runtime's
  `SharedGuestMemory` authoritative so `pthread_create` spawns real OS threads
  via `ThreadRuntime::spawn_guest` and `pthread_join`/`pthread_detach` route to
  `ThreadRuntime::join`/`detach`. `futex_wait`/`futex_wake` also route to the
  runtime's `FutexTable` against the shared memory.
- `with_shared_memory(mem)` — convenience constructor that builds a
  `ThreadRuntime::from_memory(mem)` and attaches it authoritative.
- `thread_runtime()`, `thread_memory_shared()`, `detach_thread_runtime()`.
- `dispatch_threaded(symbol, cpu) -> bool` — dispatch one symbol against the
  attached runtime's shared memory. Thread primitives are serviced before
  taking the guest memory lock (so `join`, `cond_wait` and `futex_wait` never
  deadlock worker threads); all other symbols lock the shared memory and fall
  through to the normal `dispatch` arms. Returns `false` when no runtime is
  attached.
- Plain `dispatch(...)` also consults the bridge first: with a runtime
  attached, sync primitives use the runtime tables (matching what
  `thread_runtime`'s worker interception does), and if the memory is
  authoritative, pthread creation joins the real runtime too.

Error mapping matches the thread runtime worker: unknown/detached thread ->
`ESRCH` (3); other join errors -> `EINVAL` (22); futex mismatch -> `EAGAIN`
(11); futex timeout -> `ETIMEDOUT` (110); wrong mutex owner -> `EPERM` (1).

Runtime worker threads (`thread_runtime`'s own loop) continue to intercept the
pthread/sync symbols before their generic HLE dispatch, so real guest threads
use the same tables automatically. `M8Runtime` in `lib.rs` still constructs a
plain `HleRegistry::new()`; wiring it into the real-thread path is a one-line
follow-up (`attach_shared_thread_runtime` / `with_shared_memory`) that was out
of scope because `lib.rs` is registered and not owned here.

## Media codec backend bridge (`media_codec::CodecBridge`)

`media_codec.rs` grows a self-contained `CodecBridge` (used by the
`AMediaCodec_*` HLE arms):

- Backend selection at `start`:
  1. On Windows: `media_foundation::DecoderSession`/`EncoderSession` with
     `BackendKind::Auto` (Windows Media Foundation when present, otherwise the
     deterministic mock).
  2. Otherwise, or if MF session creation fails: `ffmpeg_bridge` dynamic
     libraries (`FfmpegBridge::load()` + `open_decoder`/`open_encoder`)
     when `ffmpeg_bridge::probe().available`; the encoder also requires
     libswscale for RGBA input conversion.
  3. `media_foundation` `BackendKind::Mock` session (deterministic frames).
  4. Synthetic in-process generator for audio/non-video mimes or any backend
     failure (`CodecBackendKind::Synthetic`).
- `configure(width, height, bitrate, frame_rate)`, `start`, `stop`, `reset`,
  `queue_input(data, pts_us)`, `next_output()` / `drain()`, `signal_eos()`.
- Decoder output is packed RGBA; encoder input accepts NV12
  (`w*h*3/2`) or RGBA (`w*h*4`), and output is an encoded access unit.
  Decoder feed failures fall back to a deterministic synthetic frame and bump
  `fallback_events`; encoder FK/wrong-size input falls back to a synthetic
  Annex-B access unit.
- Diagnostics: `backend_kind()`/`backend_name()` (`unconfigured`,
  `media_foundation`, `mock`, `ffmpeg`, `synthetic`), `samples_in/out`,
  `fallback_events`, `pending_len`, `last_error`.

## HLE `AMediaCodec_*` changes

The duplicate early `AMediaCodec_*` arms (which returned an unused
`crate::media_codec::MediaCodecState` handle and never connected to the later
`media_codecs` map) were removed; the `AMediaFormat`/`AMedia[root]Codec` arms
now share one map, and `crate::media_codec::MediaCodecState` is imported as
`MediaPipelineState` for the `HleRegistry::media_codec` pipeline field.

- `AMediaCodec_createDecoderByType` / `createEncoderByType` create a
  `MediaCodecState` with an attached `CodecBridge` (direction remembered).
- `AMediaCodec_configure` reads `width`, `height`, `bitrate`, `frame-rate`
  from the `AMediaFormat` handle (`AMEDIACODEC_CONFIGURE_FLAG_ENCODE` also
  flips a codec to encoder mode) and forwards them to the bridge.
- `AMediaCodec_start`/`stop`/`flush` drive bridge lifecycle.
- `AMediaCodec_queueInputBuffer` reads the queued bytes from the guest input
  buffer (offset/size, max 256 KiB) and feeds the bridge; EOS flag (4) calls
  `signal_eos`.
- `AMediaCodec_dequeueOutputBuffer` pops one backend output sample, grows the
  guest output buffer when needed (minimum 256 KiB), writes the 24-byte
  `AMediaCodecBufferInfo` (offset 0, size, presentationTimeUs, flags with
  keyframe bit 1), and returns index 0. With no sample it emits the zero-size
  EOS buffer (flags 4) once, then `INFO_TRY_AGAIN_LATER` (-1). Missing handles
  still return `AMEDIA_ERROR_INVALID_OBJECT` (-10004).
- `AMediaCodec_getOutputBuffer` reuses/allocates the same per-index slots;
  output size slot reports the current capacity.
- Empty input payloads are ignored, so the existing `m8_hle_next` expectations
  (zero-size queue -> try-again-later, EOS buffer, etc.) are preserved.

## SQLite / TLS hooks

- Simple `libsqlite.so` metadata hooks wired to `tls_sqlite`:
  `sqlite3_libversion` (guest string), `sqlite3_libversion_number`, and
  `sqlite3_free` (no-op). The existing `sqlite3_open`/`exec`/`close` arms keep
  using the pure-Rust `SqliteEngine` because `m8_integration` asserts its
  persisted file format; `SqliteHle` (real bundled SQLite) needs a coordinated
  handle migration before replacing them.
- TLS needs no new HLE arms: `net_http`'s HTTP hooks are already wired in
  `hle_thunks`; no `libssl`-shaped symbols exist in the guest path. Not wired.

## Tests (`m8/tests/m8_wiring_media_threads.rs`)

- `codec_bridge_decoder_encoder_and_synthetic_fallback` — deterministic decode
  frame, encode access unit (NV12 + RGBA + wrong-size fallback), reset/stop,
  audio mime -> `Synthetic` backend.
- `hle_mediacodec_queue_dequeue_returns_backend_frames` — full HLE lifecycle:
  configure(32x32)/start/input buffer/queue keyframe/dequeue (size, PTS,
  keyframe flag, guest pixels)/EOS/stop/release, plus audio-mime synthetic
  fallback and an encoder HLE round-trip.
- `hle_pthread_create_spawns_real_os_thread_over_shared_memory` — real OS
  thread via `dispatch_threaded` + `SharedGuestMemory`; worker ARM64 code
  writes guest memory, join returns value, `os_threads_spawned == 1`, mutex
  routing uses `MutexTable`, `pthread_self`, and non-thread HLE dispatch works
  through shared memory.
- `hle_pthread_cooperative_fallback_without_shared_memory` — default registry
  keeps cooperative `PthreadState`; runtime attached for sync only still uses
  the cooperative spawn path while mutex calls hit the runtime table.
- `hle_threaded_dispatch_honours_force_cooperative_runtime` —
  `RuntimeConfig { force_cooperative: true }` runs the guest worker inline
  (`cooperative_threads == 1`, `os_threads_spawned == 0`).
- `hle_threaded_dispatch_join_unknown_tid_returns_esrch`,
  `hle_threaded_futex_wait_timeout_uses_shared_memory` — error/timing paths.
- `hle_sqlite_version_hooks_and_existing_open_exec_stay_green` — new sqlite
  hooks plus unchanged `sqlite3_open`/`exec`/`close`.

## CI expectations

Tests run under the existing `M8 Hybrid CI` job:
`cd m8 && cargo test --no-fail-fast -- --test-threads=1` on Ubuntu and
Windows. The new test file is self-contained; on non-Windows, media backend
selection probes `ffmpeg_bridge` (may be absent -> `Mock`, still deterministic)
and `mock` frames/packets are asserted only by length/size/PTS, not by
content, so all platforms pass. Thread tests use the real OS thread path on
both CI platforms.
