# M8 — real-time audio input capture (`audio_capture`)

Status: implemented in `m8/src/audio_capture.rs`, tests in
`m8/tests/m8_audio_capture.rs`. Registered in `m8/src/lib.rs` as
`pub mod audio_capture;`.

## Portable core

- `PcmFormat`: `I16`, `I32`, `F32` native backend encodings.
- `CaptureConfig { sample_rate, channels, format, buffer_frames }` validated
  against the `AudioRecord` rate/channel limits; converts to an
  `AudioRecordConfig` (PCM16) for the host backend.
- `CaptureError`: `PermissionDenied`, `BadValue`, `InvalidOperation`,
  `InvalidState`, `DeviceUnavailable`, `Unsupported`, `DeadObject`, mapped to
  `AudioRecord` codes (`-7`, `-2`, `-3`, `-1`, `-6`) and `AAudio` codes
  (`-889`, `-898`, `-895`, `-883`, `-892`/`-899`).
- `PcmConverter`: decodes I16/I32/F32 little-endian frames, maps channels
  (passthrough, stereo->mono average, mono->stereo duplicate, truncate/zero
  fill) and resamples with stateful linear interpolation so phase survives
  across buffers. Target ring data is always interleaved PCM16.
- `CapturePacer`: 10 ns-free millisecond clock (`now_ms`); computes due packets
  from elapsed wall time, caps catch-up at `MAX_PACKET_BACKLOG` (4) and counts
  skipped packets in `late_dropped`. Exposes `next_deadline_ms` / `wait_ms`.
- `CaptureStream` state machine:
  `Initialized -> Started -> Stopped -> Started`; `close()` is idempotent and
  terminal (`Closed`); backend failures move to `Failed(error)`. Ring overflow
  drops the oldest frames, reads count underrun frames in `frames_missing`.
  `pump(backend, now_ms)` converts due packets into the ring.
- `NullCaptureBackend`: silent portable source (headless hosts, Linux, tests).

## Backends

- `CaptureBackendKind::{Auto, Null, Wasapi}`; `open_backend` validates the
  config and opens the requested backend.
- WASAPI (Windows, `#[cfg(windows)]`): default `eCapture` endpoint via
  `MMDeviceEnumerator` -> `IAudioClient` in shared mode (`100 ms` buffer),
  opened in the device mix format (`IAudioCaptureClient`). Handles
  `AUDCLNT_BUFFERFLAGS_SILENT` and `_DATA_DISCONTINUITY`, caps packet size,
  releases buffers, and calls `Stop` + `CoUninitialize` on shutdown.

## Host integration

`AudioCaptureHost` wraps an `AudioRecordHost`:

- `open_stream` goes through the `RECORD_AUDIO` permission gate (else
  `PermissionDenied`), creates a matching `AudioRecord` with microphone
  simulation disabled, and opens the backend (Auto falls back to the silent
  backend when the native device is unavailable, counted in `fallback_streams`).
- `start_stream(id, now_ms)` starts the pacer and the `AudioRecord`;
  `stop_stream` stops the device and record; `close_stream` releases both
  (clean shutdown, idempotency returns `DeadObject`); `close_all` is called by
  `Drop`.
- `read_pcm16(id, dst, now_ms)` pumps due packets, feeds converted PCM16
  into the `AudioRecord` ring and reads it back out.

## AAudio input stream wiring

`AaudioCaptureRouter` tracks `AAudioStreamBuilder` state
(`setDirection`, `setSampleRate`, `setChannelCount`, `setFormat`,
`setBufferFrames`, `delete`) and `HleRegistry` calls it from the AAudio HLE
arms. When the builder direction is `AAUDIO_DIRECTION_INPUT`:

- `AAudioStreamBuilder_openStream` creates a capture stream (and an
  `AudioState` entry with the requested rate/channels).
- `AAudioStream_requestStart/Stop` drive the capture pacer and host record.
- `AAudioStream_read` pulls captured PCM16 frames into guest memory, filling
  underruns with silence and counting `frames_read`.
- `AAudioStream_close` performs clean shutdown; unknown handles return
  `AAUDIO_ERROR_INVALID_HANDLE` (`-899`, matching the runtime's convention).
- Output-direction streams keep their previous behavior (`write`/`read`
  stubs). `HleRegistry` grants `RECORD_AUDIO` to guest apps by default through
  `AaudioCaptureRouter::with_default_permissions`.

## Platform gating

The WASAPI module is compiled only under `#[cfg(windows)]` and depends on the
`windows` 0.58 crate (target-gated in `m8/Cargo.toml`). Non-Windows builds use
the portable null backend (`CaptureBackendKind::Wasapi` returns
`CaptureError::Unsupported`). The portable core and AAudio router have no
platform dependencies.
