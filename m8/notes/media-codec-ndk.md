# M8 — Android NDK media codec host state (`media_codec`)

Status: implemented in `m8/src/media_codec.rs`, tests in
`m8/tests/m8_media_codec.rs`. Clean-room, `std` only, no external crates, no
OS device access. Registered in `m8/src/lib.rs` as `pub mod media_codec;`.

Host state for `libmediandk` (`AMediaCodec`, `AMediaFormat`, `AMediaCrypto`,
`AMediaExtractor`, `AMediaMuxer`). All guest pointer marshalling lives in
`hle_thunks.rs` (not touched by this module); the thunk layer maps guest
pointers to the opaque `u64` handles owned by `MediaCodecHost`.

## Handle table

`MediaCodecHost` is the single root object (`Default` / `new()`). Every
`create_*` call allocates a monotonically increasing `u64` handle (starting at
1) into one type-tagged table. Passing a handle of the wrong type to any
method yields `AMEDIA_ERROR_INVALID_OBJECT` and never mutates or removes the
object. `handle_count()` reports live objects (leak checks).
`MediaCodecHost::new()` should be stored once in `HleRegistry` as
`pub media_codec: MediaCodecHost` (same pattern as `HostAudioOutput` /
`CameraAudioHost`).

## Error codes (`media_status_t`)

| constant | value |
|---|---|
| `AMEDIA_OK` | 0 |
| `AMEDIA_ERROR_UNKNOWN` | -10000 |
| `AMEDIA_ERROR_INVALID_PARAMETER` | -10001 |
| `AMEDIA_ERROR_INVALID_OPERATION` | -10002 |
| `AMEDIA_ERROR_INVALID_OBJECT` | -10003 |
| `AMEDIA_ERROR_INVALID_DATA` | -10004 |
| `AMEDIA_ERROR_UNSUPPORTED` | -10005 |
| `AMEDIA_ERROR_TIMED_OUT` | -10006 |
| `AMEDIA_ERROR_END_OF_STREAM` | -10100 |
| `AMEDIACODEC_ERROR_INSUFFICIENT_RESOURCE` | 1100 |
| `AMEDIACODEC_ERROR_RECLAIMED` | 1101 |

Contract used consistently across the module:

- Wrong state (start before configure, configure twice, dequeue before
  start, queue after EOS, double release, wrong-side buffer index, writing a
  buffer the app does not own) -> `AMEDIA_ERROR_INVALID_OPERATION`.
- Bad arguments (negative/out-of-range buffer index, `offset + size` beyond
  capacity, unknown buffer flag bits, unknown codec name, unsupported mime,
  mime/codec mismatch, encode flag on decoder or missing on encoder, bad
  track index, unsupported container, bad orientation/location, empty path)
  -> `AMEDIA_ERROR_INVALID_PARAMETER`.
- Unknown or wrong-type handle -> `AMEDIA_ERROR_INVALID_OBJECT`.

`create_codec` / `create_decoder_by_type` / `create_encoder_by_type` return
`Result<u64, i32>`; the HLE hook returns NULL to the guest on `Err`.

## AMediaFormat

`MediaFormat` stores typed entries (`FormatValue::{Int32, Int64, Float,
String, Buffer}`) in a map; getters are type-strict (wrong type reads as
`None`, mirroring `AMediaFormat_get*` returning `false`). Inherent helpers:
`set/get_{string,i32,i64,f32,buffer}`, `remove`, `contains`, `len`, `keys`,
plus media shorthands `mime`, `set_dimensions`/`width`/`height`, `set_csd(i)`/
`csd(i)` (`csd-0`, `csd-1`), `set_bitrate`/`bitrate`,
`set_frame_rate`/`frame_rate`, `set_color_format`/`color_format`,
`set_profile`/`profile`, `set_level`/`level`.

Host handle API: `create_format`, `delete_format`, `format_set_*`,
`format_get_*` (`Ok(None)` for absent/wrong type), `format_remove_key`,
`format_len`, `format_keys`, `format_has_key`, `format_snapshot`.

Key constants: `KEY_MIME="mime"`, `KEY_WIDTH="width"`, `KEY_HEIGHT="height"`,
`KEY_CSD0="csd-0"`, `KEY_CSD1="csd-1"`, `KEY_BITRATE="bitrate"`,
`KEY_FRAME_RATE="frame-rate"`, `KEY_COLOR_FORMAT="color-format"`,
`KEY_PROFILE="profile"`, `KEY_LEVEL="level"`,
`KEY_MAX_INPUT_SIZE="max-input-size"`.
`COLOR_FORMAT_YUV420_FLEXIBLE = 21`.

## AMediaCodec state machine

States: `Created -> Configured -> Started -> Stopped -> Configured ...`
(`CodecState`). Allowed transitions:

- `create_codec(name)` -> `Created`. Names are exactly
  `c2.android.{avc,hevc,av1,vp9}.{decoder,encoder}` (`SUPPORTED_CODECS`),
  mapped to `video/avc`, `video/hevc`, `video/av01`, `video/x-vnd.on2.vp9`.
  `parse_codec_name` / `codec_name_for_mime` are the free helpers.
- `configure_codec(codec, format, crypto_opt, flags)` — only from `Created`
  or `Stopped`. `flags` is 0 for decoders, `AMEDIACODEC_CONFIGURE_FLAG_ENCODE`
  (1) for encoders (validated; other bits rejected). Format must carry a
  `mime` equal to the codec's mime. Input buffer size comes from
  `max-input-size` when present and > 0, else `DEFAULT_INPUT_BUFFER_SIZE`
  (64 KiB). Pool sizes: `DEFAULT_INPUT_BUFFERS = 4`,
  `DEFAULT_OUTPUT_BUFFERS = 4`.
- `start_codec` -> `Started` (resets stats, buffers, EOS). If the configured
  format contains `csd-0`/`csd-1`, the codec first signals an output format
  change and then emits a `CODEC_CONFIG` output buffer whose payload is
  `csd-0 || csd-1`.
- `stop_codec` -> `Stopped` from any state (idempotent); clears queues.
  Must `configure_codec` again before `start_codec`.
- `flush_codec` — only while `Started`; clears all buffers, pending outputs
  and input EOS; keeps stats.
- `delete_codec` — removes the object regardless of state.

Derived output format: clone of the input format; for decoders additionally
`color-format = 21` if not set and `crop-left/top/right/bottom = 0/0/w-1/h-1`
when width/height > 0. Readable via `codec_input_format` /
`codec_output_format` (`AMediaCodec_getInputFormat` / `getOutputFormat`).

### Software buffer queues

`SlotState::{Free, Dequeued, Ready}`. Input slots have fixed `capacity`
bytes (`input_buffer_capacity`, `input_buffer_data`, `write_input_buffer`;
write into a dequeued slot, then queue it). Output slots hold the payload
(`output_buffer_info`, `output_buffer_data`). Ready output slots are handed
out FIFO (oldest produced first), independent of slot index.

- `dequeue_input_buffer(codec, timeout_us)` -> `Ok(Some(idx))`,
  `Ok(None)` = `AMEDIACODEC_INFO_TRY_AGAIN_LATER` (timeouts are not blocked;
  `timeout_us` is accepted and ignored). Not `Started` -> `Err(INVALID_OPERATION)`.
- `queue_input_buffer(codec, index, offset, size, pts_us, flags)` validates
  state, index, flag mask (bits 1/2/4/8 only), ownership (slot must be
  `Dequeued`) and bounds. It consumes the buffer synchronously:
  - regular frame -> an output buffer is produced with the same payload,
    `presentation_time_us = pts_us`, output flags = input flags
    (`KEY_FRAME`/`PARTIAL_FRAME`/`END_OF_STREAM`, `CODEC_CONFIG` stripped).
    For encoders the first non-config output additionally gets `KEY_FRAME`.
  - `CODEC_CONFIG` input -> no output buffer, increments
    `stats.config_buffers`, and signals an output format change (if combined
    with `END_OF_STREAM`, also emits an empty EOS output).
  - `END_OF_STREAM` -> sets `eos_queued`; `dequeue_input_buffer` then returns
    `Ok(None)` and further `queue_input_buffer` calls return
    `INVALID_OPERATION` until `flush_codec`.
- `dequeue_output_buffer(codec, timeout_us)` -> `Result<OutputDequeue, i32>`
  where `OutputDequeue::{Buffer(idx), OutputFormatChanged,
  OutputBuffersChanged, TryAgainLater}` and `to_i32()` yields the raw NDK
  value (`idx`, -2, -3, -1). Format/buffer-changed signals are delivered
  once before the next buffer.
- Capacity: 4 output slots; extra produced outputs wait in an overflow
  queue (`BufferPoolStats.pending_outputs`) and materialize as the app
  releases outputs (FIFO order preserved). Input buffers are recycled as
  soon as queued.
- `release_output_buffer(codec, index, render)` requires the slot to be
  `Dequeued`. `render=true` counts `frames_rendered` (and emits
  `FrameRendered(idx, pts)` in async mode); `render=false` counts
  `frames_dropped`.
- `signal_format_changed` / `signal_buffers_changed` are host hooks for
  later pipeline stages.

Accounting: `codec_stats` -> `CodecStats { inputs_queued, bytes_queued,
config_buffers, outputs_produced, bytes_produced, outputs_dequeued,
outputs_released, frames_rendered, frames_dropped, eos_queued }` (session
counters reset on `start_codec`). `codec_buffer_stats` ->
`BufferPoolStats { input_total, input_free, input_dequeued, output_total,
output_free, output_ready, output_dequeued, pending_outputs }`.

### Async callback emulation

`set_async_notify_callback(codec, callback_va, userdata)` (0 clears) stores
`AsyncCallback { callback_va, userdata }` (`codec_async_callback`). It does
not call into the guest; instead the codec appends `CodecEvent`s:
`InputBufferAvailable(idx)`, `OutputBufferAvailable(idx, BufferInfo)`,
`OutputFormatChanged`, `FrameRendered(idx, pts)`, `Error(status)`.
`drain_codec_events(codec)` returns them in emission order.

Async semantics mirror the NDK contract: `dequeue_input_buffer` returns
`Ok(None)` and `dequeue_output_buffer` returns `TryAgainLater` while an
async callback is installed; buffers are handed to the app through events
(the slot is marked `Dequeued` when the event is emitted). On `start`,
`flush` or on enabling the callback while `Started`, all free input buffers
are announced; a freed input buffer is re-announced after
`queue_input_buffer` (unless EOS). When a callback is installed on an
already-started synchronous codec, pending format changes and `Ready`
outputs are converted into events.

### HLE hookup (for `hle_thunks.rs`, not edited here)

Add `pub media_codec: MediaCodecHost` to `HleRegistry` (init with
`MediaCodecHost::new()`), then route exported `libmediandk.so` symbols.
Recommended mapping (C -> host):

| NDK symbol | host call |
|---|---|
| `AMediaFormat_new` / `delete` | `create_format` / `delete_format` |
| `AMediaFormat_set{Int32,Int64,Float,String,Buffer}` | `format_set_*` |
| `AMediaFormat_get{Int32,Int64,Float,String,Buffer}` | `format_get_*` (bool = `Ok(Some)`) |
| `AMediaFormat_getSize` | `format_len` |
| `AMediaCodec_createCodecByName` | `create_codec` (Err -> NULL) |
| `AMediaCodec_createDecoderByType` / `createEncoderByType` | `create_decoder_by_type` / `create_encoder_by_type` |
| `AMediaCodec_configure` | `configure_codec` (descrambler ignored; crypto handle or None) |
| `AMediaCodec_start` / `stop` / `flush` / `delete` | `start_codec` / `stop_codec` / `flush_codec` / `delete_codec` |
| `AMediaCodec_getInputFormat` / `getOutputFormat` | `codec_input_format` / `codec_output_format` (HLE materialises a fresh `AMediaFormat` handle copy) |
| `AMediaCodec_dequeueInputBuffer` | `dequeue_input_buffer` (`Some(i)` -> `i`, `None` -> -1, `Err(e)` -> e) |
| `AMediaCodec_getInputBuffer` | `input_buffer_capacity` -> HLE carves a guest scratch buffer from guest memory, writes it with `write_input_buffer` at queue time |
| `AMediaCodec_queueInputBuffer` | HLE copies guest bytes into slot via `write_input_buffer(index, 0, guest_bytes[offset..offset+size])`, then `queue_input_buffer` |
| `AMediaCodec_dequeueOutputBuffer` | `dequeue_output_buffer` -> `OutputDequeue::to_i32()`, fill guest `AMediaCodecBufferInfo` from `output_buffer_info` on `Buffer(idx)` |
| `AMediaCodec_getOutputBuffer` | `output_buffer_data(idx)` |
| `AMediaCodec_releaseOutputBuffer` | `release_output_buffer(idx, render)` |
| `AMediaCodec_setAsyncNotifyCallback` | `set_async_notify_callback(codec, cb_va, userdata)` |
| `AMediaCodec_signalEndOfInputStream` | queue empty input with `AMEDIACODEC_BUFFER_FLAG_END_OF_STREAM` (encoder input surface path is out of scope) |
| `AMediaCrypto_new` / `delete` | `create_crypto` / `delete_crypto` |
| `AMediaCrypto_isEncrypted` / `requiresSecureDecoderComponent` | `crypto_is_encrypted` / `crypto_requires_secure_video_decoder` |
| `AMediaCrypto_setMediaDRMSession` | `crypto_set_media_drm_session` |
| `AMediaExtractor_new` / `delete` | `create_extractor` / `delete_extractor` |
| `AMediaExtractor_setDataSource{,Fd}` | `extractor_set_data_source_path` / `extractor_set_data_source_buffer(len)` (demuxing not yet implemented; tracks/samples are fed in-memory) |
| `AMediaExtractor_getTrackCount` / `getTrackFormat` | `extractor_track_count` / `extractor_get_track_format` |
| `AMediaExtractor_selectTrack` / `unselectTrack` / `seekTo` | `extractor_select_track` / `extractor_unselect_track` / `extractor_seek_to` |
| `AMediaExtractor_readSampleData` / `advance` | `extractor_read_sample_data` / `extractor_advance` |
| `AMediaExtractor_get{TrackIndex,SampleTime,SampleSize,SampleFlags}` | `extractor_sample_track_index` / `extractor_sample_time` / `extractor_sample_size` / `extractor_sample_flags` |
| `AMediaMuxer_new` / `delete` | `create_muxer(path, container)` / `delete_muxer` |
| `AMediaMuxer_addTrack` / `start` / `stop` | `muxer_add_track` / `muxer_start` / `muxer_stop` |
| `AMediaMuxer_writeSampleData` | `muxer_write_sample_data` |
| `AMediaMuxer_setOrientationHint` / `setLocation` | `muxer_set_orientation_hint` / `muxer_set_location` |

Async event dispatch: HLE thunks should drain `drain_codec_events(codec)`
after any codec call (and from the runtime's event pump). For each event,
if `AsyncCallback { callback_va, userdata }` is non-null and `callback_va`
is a mapped guest address, set up the guest arguments
(`AMediaCodec*` handle, `userdata`, index/info pointer for output events)
into a transient guest scratch buffer and call `callback_va` through the JIT
(`M8Runtime::call` / the existing HLE call helper). `OutputBufferAvailable`
must copy the `BufferInfo` into a guest `AMediaCodecBufferInfo` struct.
`OutputFormatChanged` events map to a NULL `AFormat` argument (guest calls
`AMediaCodec_getOutputFormat`). Handle encoding: store the `u64` handle as
the guest pointer value, or allocate a per-thread handle table entry if
guest code treats the object as an opaque pointer; either way never pass a
host address to the guest.

## AMediaCrypto

`create_crypto(uuid: [u8;16], init_data)` (all-zero UUID ->
`INVALID_PARAMETER`), `delete_crypto`, `crypto_is_encrypted` (false only for
`CLEAR_KEY_UUID`), `crypto_requires_secure_video_decoder` (true for
`WIDEVINE_UUID`), `crypto_set_media_drm_session` / `crypto_session_id`,
`crypto_uuid`, `crypto_init_data_len`. Configure accepts a crypto handle
(`codec_crypto` exposes it).

## AMediaExtractor (minimal state)

In-memory source record (`DataSource::{Path, Buffer{len}}`, no content
parsing yet). Feed API for later demuxer integration and tests:
`extractor_add_track(extractor, format_handle)` -> track index (requires a
data source first, else `INVALID_OPERATION`); `extractor_push_sample(
extractor, track, ExtractorSample { data, pts_us, flags })`. Playback-style
API matches NDK semantics: `extractor_select_track(track, time_us)`
(cursor jumps to the first sample with `pts_us >= time_us`, negative time ->
`INVALID_PARAMETER`), `extractor_read_sample_data` -> current sample or
`Ok(None)`, `extractor_advance` -> `Ok(false)` at end of track,
`extractor_seek_to(time_us)` on the active track (`INVALID_OPERATION` if
none), `extractor_sample_{time,size,flags,track_index}` (`time -> -1`,
`track_index -> -1` when no current sample),
`extractor_unselect_track`.

## AMediaMuxer (minimal state)

`create_muxer(path, container)` accepts container
`mp4|webm|3gp|heif|ogg|mpeg2ts` and a non-empty path. State
`Created -> Started -> Stopped` (no writing to disk; bookkeeping only):
`muxer_add_track(muxer, format_handle)` (requires `Created` and a `mime` in
the format), `muxer_start` (requires >= 1 track), `muxer_write_sample_data(
muxer, track, data, pts_us, flags)` (requires `Started`), `muxer_stop`
(requires `Started`), `muxer_set_orientation_hint` (0/90/180/270),
`muxer_set_location` (lat -90..90, lon -180..180). `muxer_stats` ->
`MuxerStats { state, track_count, samples_written, bytes_written,
track_samples, track_bytes }`; `muxer_info` exposes path/container/state/
track_format.

## Tests

`m8/tests/m8_media_codec.rs` covers: format round-trip and type-strict
getters, full codec lifecycle (configure/start/pause-less stop/reconfigure/
delete, invalid transitions), buffer accounting and validation errors,
output backpressure + pending queue ordering, `CODEC_CONFIG` input,
EOS-with-payload, encoder key-frame synthesis, codec name matrix, async
callback event ordering and clearing, extractor sample cursor/seek,
muxer lifecycle/counters, crypto flags/session, and cross-type
`INVALID_OBJECT` handling. All handle tables are drained at the end of
each test (`handle_count() == 0`).
