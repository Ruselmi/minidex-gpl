# M8 — Camera2 + AudioRecord host state (`camera_audio`)

Status: implemented in `m8/src/camera_audio.rs`, tests in `m8/tests/m8_camera_audio.rs`.
Clean-room, `std` only, no external crates, no OS device access (synthetic
camera frames and sine-tone microphone). Registered in `m8/src/lib.rs` as
`pub mod camera_audio;`.

## Permissions

`PermissionGate` holds granted runtime permissions plus `checks`/`denials`
counters. Constants:

- `PERMISSION_CAMERA = "android.permission.CAMERA"`
- `PERMISSION_RECORD_AUDIO = "android.permission.RECORD_AUDIO"`

`CameraManager::open_camera` checks `CAMERA` before resolving the id (missing
grant -> `CameraError::PermissionDenied`, code `CAMERA_PERMISSION_DENIED = -1`).
`AudioRecordHost::create_record` checks `RECORD_AUDIO` (missing grant ->
`ERROR_PERMISSION_DENIED = -7`). `CameraAudioHost::grant_permission` /
`revoke_permission` apply to both halves; `grant_media_permissions()` grants
both at once.

## Camera2

### CameraManager

`CameraManager::new()` exposes two synthetic cameras: `"0"` back (4032x3024
sensor, preview sizes 1920x1080 / 1280x720 / 640x480, 60 fps, flash, `Full`) and
`"1"` front (3264x2448, 1280x720 / 640x480, 30 fps, no flash, `Limited`).

- `camera_ids()`, `list_cameras()`, `get_camera_characteristics(id)`
  (no permission required, matching Android).
- `open_camera(id)` -> `CameraDevice`; rejects permission, unknown id
  (`InvalidCameraId`), already-open id (`CameraInUse`, code 4) and concurrency
  overflow (`MaxCamerasInUse`, code 5; `set_max_open_devices`, default 2).
- `close_camera(&mut device)` closes the device and releases its slot.
- `is_open`, `open_count`, `open_attempts`, `open_successes`.

### CameraDevice

States: `Opened`, `Closed`, `Disconnected`, `Error`.
`create_capture_session()` and `create_capture_request(template)` work only
while `Opened`; `Closed`/`Disconnected` map to `CameraError::Disconnected`
(code 2), `Error` maps to `DeviceError` (code 3, Android `CAMERA_ERROR`).
`simulate_disconnect()` / `simulate_error()` drive the non-happy paths.
`close()` marks the device closed.

### CaptureRequest templates

`TEMPLATE_PREVIEW=1`, `TEMPLATE_STILL_CAPTURE=2`, `TEMPLATE_RECORD=3`,
`TEMPLATE_VIDEO_SNAPSHOT=4`, `TEMPLATE_ZERO_SHUTTER_LAG=5`, `TEMPLATE_MANUAL=6`.
Each preset sets `template_name`, `fps_range`, `auto_focus`, `flash`,
`video_stabilization`, and `repeating_capable` (false only for
`TEMPLATE_STILL_CAPTURE`). Unknown ids -> `InvalidTemplate`.

### CaptureSession state machine

```
Idle --configure(non-empty outputs)--> Configured
Configured --set_repeating_request(repeating_capable)--> Active
Active --stop_repeating--> Configured
any --close--> Closed (idempotent, clears repeating)
```

- `configure` also accepts reconfiguration in `Configured`; rejected in
  `Active` and `Closed` (`InvalidState("active"|"closed")`).
- Empty outputs or zero dimensions -> `InvalidOutput`; frames over
  `MAX_FRAME_PIXELS` (4096*2160) -> `FrameTooLarge`.
- `capture_still(&request)` works in `Configured` and `Active`, requires
  `TEMPLATE_STILL_CAPTURE`, and picks the `StillCapture` output (falling back to
  `Preview`); otherwise `InvalidOutput`.
- `set_repeating_request` rejects non-repeating templates with
  `InvalidRepeatingTemplate`.
- Counters: `preview_frame_count()`, `still_capture_count()`, `request_count()`,
  plus accessors `outputs()`, `repeating_request()`, `state()`, `device_id()`.

### Synthetic preview frames

`next_preview_frame()` uses the session clock starting at 1_000_000_000 ns and
advancing by `1e9 / fps` (fps from the repeating request, default 30). The first
frame is emitted at 1_000_000_000 ns, then 1_033_333_333 ns, etc.
`next_preview_frame_at(timestamp_ns)` takes an explicit sensor timestamp and
advances the clock to `timestamp_ns + period`. Requires `Active` state and a
configured `Preview` output (`InvalidState`, `InvalidOutput`).

`PreviewFrame { width, height, format: Rgba8888, frame_number, timestamp_ns, data }`
with `pixel(x, y) -> Option<[u8;4]>`. `generate_gradient_rgba(w, h, frame_no, ts)`
is the pure generator:

- `R = x * 255 / (w-1)`, `G = y * 255 / (h-1)`, `A = 255`
- `B = (x + y + ts_ms + frame_no * 7) & 0xFF` (ms = `timestamp_ns / 1_000_000`),
  so consecutive frames and later timestamps differ; identical inputs are
  deterministic.

### Camera error codes

`CameraError::code()`: `Disabled=1`, `Disconnected=2`, `DeviceError=3`,
`CameraInUse=4`, `MaxCamerasInUse=5` (Android `CameraAccessException`); host
extensions `PermissionDenied=-1`, argument/state errors `-2`. `name()` gives a
stable symbol; `Display`/`Error` are implemented.

## AudioRecord

Constants mirror Android: `SUCCESS=0`, `ERROR=-1`, `ERROR_BAD_VALUE=-2`,
`ERROR_INVALID_OPERATION=-3`, `ERROR_DEAD_OBJECT=-6`, host
`ERROR_PERMISSION_DENIED=-7`; states `STATE_UNINITIALIZED=0`,
`STATE_INITIALIZED=1`, `STATE_RECORDING=2`, `STATE_STOPPED=3`; encodings
`ENCODING_PCM_16BIT=2` (only supported encoding), `AUDIO_SOURCE_*` 0..=9.

`AudioRecordConfig` validates sample rate 4000..=192000, channels 1..=8, PCM16
only, source 0..=9 (else `ERROR_BAD_VALUE`). `get_min_buffer_size(rate, ch,
enc)` returns `max(rate/50, 256) frames * channels * 2` bytes, or
`ERROR_BAD_VALUE`.

### State machine

`AudioRecord::new(config, buffer_bytes)` -> `STATE_INITIALIZED` (buffer smaller
than one frame -> `ERROR_BAD_VALUE`; capacity = `buffer_bytes / frame_bytes`
frames). `with_default_buffer` sizes to `DEFAULT_BUFFER_FRAMES = 1024`.

- `start_recording`: `Initialized|Stopped -> Recording` (0); otherwise `-3`.
- `stop`: only `Recording -> Stopped` (0); otherwise `-3`.
- `release`: any -> `Uninitialized`, clears ring; idempotent (0).
- Read/write outside `Recording` -> `ERROR_INVALID_OPERATION`.

### Ring buffer and PCM16 I/O

Bounded `VecDeque<i16>` (interleaved). Overflow drops the oldest frame and
increments `dropped_frames`.

- `write_pcm16(&[i16]) -> Result<samples, i32>`: injects whole frames (trailing
  partial frame ignored); increments `injected_frames`.
- `read_pcm16(&mut [i16]) -> Result<samples, i32>`: reads whole frames
  (`len / channels`). While recording with `mic_simulation` on (default), a
  dry ring is filled with sine frames up to the request (capped at ring
  capacity). Returns 0 when simulation is off and the ring is empty.
- `read_bytes(&mut [u8]) -> Result<bytes, i32>`: little-endian PCM16; length is
  rounded down to whole frames.
- Accessors: `state`, `is_recording`, `buffer_capacity_frames`,
  `buffer_size_bytes`, `available_frames`, `available_samples`,
  `generated_frames`, `injected_frames`, `read_frames`, `dropped_frames`,
  `mic_simulation_enabled`, `set_mic_simulation`, `tone`, `tone_mut`,
  `set_tone(freq, amp)`.

### SineTone microphone simulator

`SineTone::new(freq_hz, amplitude, sample_rate, channels)`: invalid values fall
back (440 Hz, clamped amplitude). `set` rejects non-finite, `< 20 Hz`,
`> sample_rate/2`, amplitude outside `0.0..=1.0` (`ERROR_BAD_VALUE`).
`fill_frame` emits one interleaved frame (`sin(phase*TAU + ch*TAU/channels) *
amplitude * 32767`), channel offsets make stereo channels half a cycle apart;
phase advances by `freq / sample_rate` and persists across calls. `fill`
handles whole frames and zeroes a trailing partial frame.

## AudioRecordHost and native HLE signatures

`AudioRecordHost` owns a `BTreeMap<i32, AudioRecord>` (handles start at 1),
the `RECORD_AUDIO` permission gate, `last_read: Vec<i16>`,
`last_read_bytes: Vec<u8>`, and a call counter. `create_record` is
permission-gated; `start/stop/read_pcm16/read_bytes/write_pcm16/
release_record` return `ERROR_DEAD_OBJECT` for unknown/released handles.

`AUDIO_RECORD_HLE_SIGNATURES` is the HLE contract consumed by
`dispatch_native(method, args: &[i64]) -> i64`. The descriptors are the
runtime's host-facing contract (Android's Java-side `native_setup` declaration
varies by API level), so dispatch matches on method name:

| method | descriptor | args | returns |
|---|---|---|---|
| `native_get_min_buff_size` | `(III)I` | sampleRate, channelCount, encoding | bytes or `ERROR_BAD_VALUE` |
| `native_setup` | `(IIIII)I` | sampleRate, channelCount, encoding, bufferSizeBytes, source | handle or negative error (permission-gated) |
| `native_start` / `native_stop` | `(I)I` | handle | `SUCCESS` or error |
| `native_release` | `(I)I` | handle | `SUCCESS` or `ERROR_DEAD_OBJECT` |
| `native_read_in_short_array` | `(II)I` | handle, sampleCount | samples -> `last_read` or error |
| `native_read_in_byte_array` | `(II)I` | handle, byteCount | bytes -> `last_read_bytes` or error |
| `native_get_buffer_size_in_frames` | `(I)I` | handle | frames or `ERROR_DEAD_OBJECT` |
| `native_get_sample_rate` | `(I)I` | handle | rate or `ERROR_DEAD_OBJECT` |
| `native_get_channel_count` | `(I)I` | handle | channels or `ERROR_DEAD_OBJECT` |
| `native_get_state` | `(I)I` | handle | `STATE_*` or `ERROR_DEAD_OBJECT` |

Unknown methods return `ERROR` (-1). Helper lookups:
`audio_record_hle_signature(method)`, `is_audio_record_hle_method(method)`.

## CameraAudioHost

Bundles `pub camera: CameraManager` and `pub audio: AudioRecordHost`, with
`grant_media_permissions()`, `grant_permission`/`revoke_permission` applied to
both halves, `is_granted` (both halves), `open_camera`, `close_camera`,
`create_record`.

## Tests (`m8/tests/m8_camera_audio.rs`)

22 tests covering camera enumeration/characteristics, permission gating and
counters, concurrency limits, error codes, device states and templates, the
full session lifecycle, gradient frame pixels/timestamps/determinism, still
capture output selection, missing preview output, AudioRecord config
validation, min buffer size, state machine, sine generator shape (zero
crossings, peak, stereo phase), read/write round-trips, ring overflow,
stereo interleave/alignment, byte endianness, host handle/permission behavior,
HLE table + dispatch flow, injected PCM dispatch, and CameraAudioHost
integration.

Run:

```
cd m8
CARGO_TARGET_DIR=D:\cargo\target cargo test --test m8_camera_audio
```

## Integration notes

- Registered in `m8/src/lib.rs` (`pub mod camera_audio;`).
- No changes outside the owned files (`m8/src/camera_audio.rs`,
  `m8/tests/m8_camera_audio.rs`, `m8/notes/camera-audio.md`).
- Runtime wiring (JNI `CameraManager`/`AudioRecord` callbacks) can hold one
  `CameraAudioHost` alongside `HostAudioOutput` in `HleRegistry`; preview frames
  are RGBA8888 and can be uploaded straight to a `wgpu` texture, and
  `dispatch_native` maps 1:1 to the Java native method table.
