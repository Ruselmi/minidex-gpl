# M8 HLE thunk wiring — next-wave daily Android calls

Scope: `m8/src/hle_thunks.rs` (`HleRegistry::dispatch`), plus the new
integration test `m8/tests/m8_hle_next.rs`. No other modules were changed;
the new `HleRegistry` state stays self-contained in `hle_thunks.rs` until the
peer `media_codec` / `net_dns` modules grow public APIs worth routing to.

## Thunk families added

### clock / time / locale (libc)
- `clock_gettime` — `CLOCK_REALTIME`(0), `_COARSE`(5), `_ALARM`(8) from host
  `SystemTime`; `CLOCK_MONOTONIC`(1), `_RAW`(4), `_COARSE`(6), `_BOOTTIME`(7),
  process/thread CPU clocks from the registry's monotonic origin (reported as
  uptime + 60 s). Invalid clock id → `-1` + `EINVAL` in the guest errno cell.
- `clock_getres` — writes a 1 ns resolution timespec.
- `gettimeofday` — `timeval` (sec, usec) and optional zeroed `timezone`.
- `time` — current Unix seconds, writes through a non-null pointer.
- `clock` — microseconds since registry creation (`CLOCKS_PER_SEC = 1e6`).
- `clock_nanosleep` / `nanosleep` / `usleep` — immediate success.
- `difftime` — returns the f64 difference in `v0` (AAPCS64 FP return).
- `localtime` / `gmtime` / `localtime_r` / `gmtime_r` — UTC bionic
  `struct tm` (56 bytes: 9 ints + `tm_gmtoff` at 40 + `tm_zone` at 48);
  `tm_zone` points at a cached "UTC" guest string. The host timezone database
  is not modelled, so local time equals UTC for now.
- `mktime` / `timegm` — convert guest `struct tm` back to epoch seconds and
  normalize the struct in place.
- `strftime` — supports `%Y %y %m %d %e %H %M %S %j %a %A %b %B %h %p %I %Z
  %z %s %F %T %%` (C locale); returns 0 when the output does not fit.
- `setlocale` — current locale defaults to "C"; accepts and remembers any
  requested name, returns a cached guest string.
- `localeconv` — guest `struct lconv` with `decimal_point="."`,
  `thousands_sep=""` and `CHAR_MAX` (127) numeric fields.
- `nl_langinfo` — `CODESET`(14) → "UTF-8", `D_T_FMT`/etc. → "".
- `tzset` — no-op success.

### liblog variants
- `__android_log_write`, `__android_log_print` (now formats register varargs),
  `__android_log_vprint` (parses the AAPCS64 `va_list` struct: stack, gr_top,
  vr_top, gr_offs, vr_offs), `__android_log_buf_write`, `__android_log_buf_print`.
- `__android_log_assert` — logs at priority 7 (FATAL) and stores the message
  in `HleRegistry.abort_message`; `android_set_abort_message` sets the same.
- `__android_log_is_loggable` / `_len` — `prio >= default_prio` (or the
  registered minimum when `default_prio < 0`).
- `__android_log_set_minimum_priority` / `__android_log_get_minimum_priority`
  (default VERBOSE=2), `__android_log_close`.
- The tiny formatter handles `%d %i %u %x %X %o %p %s %c %f %g %e %%`,
  flags `- 0`, width and precision; `%s` reads up to 4 KiB from guest memory
  and NULL prints `(null)`.

### AAssetManager / AAsset
- `AAssetManager_fromJava` → synthetic manager handle `0xAA01`.
- `AAssetManager_open` — unchanged lookup; missing asset now sets errno
  `ENOENT` (2) as well as returning NULL.
- `AAssetManager_openDir` / `AAssetDir_getNextFileName` / `AAssetDir_rewind` /
  `AAssetDir_close` — sorted directory listing derived from the loaded asset
  keys; file names are returned relative to the requested directory.
- `AAsset_getLength64`, `AAsset_getRemainingLength[64]`, `AAsset_seek[64]`
  (SET/CUR/END, returns new offset or -1), `AAsset_getBuffer` (lazily maps the
  asset into guest memory and caches the pointer), `AAsset_isAllocated` (1),
  `AAsset_isCompressed` (0), `AAsset_openFileDescriptor[64]` (-1, errno
  `ENOSYS`).

### ANativeWindow basics
- `ANativeWindow_fromSurface` / `_fromSurfaceTexture` → constant surface
  handle `0x4E57_0001`; `acquire`, `release`, `toSurface` succeed.
- `getWidth` / `getHeight` / `getFormat` (RGBA_8888=1) honor geometry set via
  `setBuffersGeometry`, else fall back to the active ANGLE/wgpu size, else
  1280×720.
- `ANativeWindow_lock` fills the 72-byte `ANativeWindow_Buffer` (width,
  height, stride, format, bits) and lazily allocates a guest RGBA pixel
  buffer; `unlockAndPost` increments `HleRegistry::window_frames_posted()`.
- `setBuffersTransform`, `setBuffersDataSpace`, `setFrameRate`,
  `setFrameRateWithChangeStrategy` are accepted (frame rate is stored).

### EGL / GLES get-proc + context state
- `eglGetProcAddress` returns an HLE trampoline VA for any `gl*`, `egl*`, or
  `__egl*` symbol (stable across calls via `GuestMemory::allocate_hle_slot`),
  and 0 for unknown names. `dlsym` already uses the same registry.
- `eglGetDisplay` / `eglGetPlatformDisplay[EXT]`, `eglInitialize` (writes
  EGL 1.5), `eglTerminate`, `eglGetError` (EGL_SUCCESS 0x3000), `eglBindAPI`.
- `eglQueryString` returns cached vendor "MiniDeX", version "1.5 MiniDeX",
  client APIs "OpenGL_ES" and an extension list.
- `eglChooseConfig` / `eglGetConfigs` expose one synthetic config `0xE601`;
  `eglGetConfigAttrib` returns RGBA8888 + D24S8 + ES2/ES3 bits.
- `eglCreateContext` / `eglDestroyContext`, `eglCreateWindowSurface` /
  `eglCreatePbufferSurface` / `eglDestroySurface`, `eglMakeCurrent`,
  `eglGetCurrentContext` / `Surface` / `Display` track live handles.
- `eglQuerySurface` reports width/height from the window geometry,
  `eglSwapInterval` / `eglWaitClient` / `eglWaitGL` / `eglReleaseThread` /
  `eglSurfaceAttrib` succeed.

### Media codec / audio stubs
- `AMediaFormat_new/delete`, `setInt32/Int64/Float/String/Buffer`,
  `getInt32/Int64/Float/String/Buffer`, `containsKey`, `toString` (ordered
  `key=value` list, buffers shown as `<N bytes>`). Values live in
  `HleRegistry::media_formats`.
- `AMediaCodec_createDecoderByType` / `createEncoderByType`, `configure`,
  `start`, `stop`, `flush`, `release/delete`, `getName`, `getInputBuffer` /
  `getOutputBuffer` (256 KiB guest buffers), `dequeueInputBuffer` (cycles
  0..3), `queueInputBuffer` / `queueSecureInputBuffer` (EOS flag 4 is
  honored), `dequeueOutputBuffer` (returns TRY_AGAIN_LATER -1 until an EOS
  was queued, then a zero-size EOS buffer with flags=4), `getOutputFormat` /
  `getInputFormat`, `releaseOutputBuffer[AtTime]`, `createInputSurface`,
  `signalEndOfInputStream`, `setAsyncNotifyCallback`.
- `AMediaExtractor_new/delete`, `setDataSource*`, `selectTrack`,
  `getTrackCount` (1), `getTrackFormat` (synthetic audio/mpeg format),
  `getFileFormat`, `readSampleData` (-1 = EOS), `advance` (0),
  `getSampleTime` (-1), `getSampleFlags`, `getSampleTrackIndex`, `getSampleSize`,
  `seekTo`.
- `AMediaCodecList_new/delete/getCodecCount` (2), `getCodecName`
  (`c2.android.avc.decoder`, `c2.android.aac.decoder`).
- AAudio: all `AAudioStreamBuilder_set*` / `_delete` setters, `AAudioStream_read`
  (zero-fills PCM), `requestPause` / `requestFlush` / `requestStop`,
  `waitForStateChange`, `getState` (OPEN=1 / STARTED=3), `getFramesWritten`
  (routes through `AudioState` frames written by `AAudioStream_write`),
  `getFramesRead`, `getSampleRate`, `getChannelCount`, `getFormat` (PCM_I16=1),
  buffer sizes 1024, `getXRunCount`, `isMMapUsed`, `getPerformanceMode`.
  Unknown stream handles return `AAUDIO_ERROR_INVALID_HANDLE` (-899).

### Networking errno stubs (offline-safe)
- `__errno` / `__errno_location` return a guest errno cell (one `u32`),
  synced from `HleRegistry::errno`; `HleRegistry::current_errno()` reads the
  host-side copy.
- `socket` returns -1: `ENOSYS` (38) for `AF_INET`, `EAFNOSUPPORT` (97) for
  other domains. `connect`, `bind`, `listen`, `accept[4]`, `send`, `recv`,
  `sendto`, `recvfrom`, `getsockname`, `getpeername`, `setsockopt`,
  `getsockopt`, `shutdown` return -1 with `EBADF` (9) — there is no HLE fd
  table yet, real TCP remains on the `BionicSyscalls` SVC path. `close`
  succeeds, `poll`/`select` return 0 (timeout).
- `getaddrinfo` returns `EAI_NONAME` (-2) with `res = NULL` and errno
  `ENETUNREACH` (101); `freeaddrinfo` 0; `gai_strerror` maps EAI codes;
  `gethostbyname[2]` NULL + `ENOENT` (2); `gethostbyname_r` writes
  `result = NULL`, `h_errno = HOST_NOT_FOUND (1)` and returns 1.
- `getifaddrs` -1 + `ENOSYS`; `freeifaddrs` 0; `if_nametoindex` 0 + `ENODEV`
  (19); `if_indextoname` 0 + `ENXIO` (6).
- Real pure helpers: `htons`/`ntohs`, `htonl`/`ntohl`, `inet_addr`,
  `inet_pton` (AF_INET only, invalid text → 0, other families → -1 +
  `EAFNOSUPPORT`), `inet_ntop` (AF_INET, too-small buffer → 0 + `ENOSPC` 28),
  `strerror` / `strerror_r`.
- TLS is intentionally not implemented.

## Tests
`m8/tests/m8_hle_next.rs` drives `HleRegistry::dispatch` directly against a
guest memory arena (no JIT or GPU required) and asserts the mappings above:
- `clock_time_and_locale_mappings`
- `android_log_variants_and_loggable`
- `asset_manager_and_aaasset_surface`
- `native_window_basics`
- `egl_get_proc_and_context_state`
- `media_format_codec_extractor_and_audio_stubs`
- `networking_errno_stubs`

Existing `m8/tests/m8_integration.rs` expectations are unchanged: the
`__android_log_print` message for a format string with no specifiers still
records the literal text, and `ANativeWindow_getWidth/Height` still use the
GPU/ANGLE dimensions when no geometry was set.

## Integration notes
- All new state is private to `HleRegistry` except `abort_message`,
  `min_log_priority` and `current_errno()` / `window_frames_posted()`
  accessors.
- When the peer `media_codec` and `net_dns` modules publish APIs, the media
  and networking arms here are the intended seam: they are grouped so each
  can be delegated without touching the rest of the dispatcher.
- `HleRegistry` no longer derives `Default`; it implements `Default` via
  `new()` because it stores a monotonic `Instant` origin.
