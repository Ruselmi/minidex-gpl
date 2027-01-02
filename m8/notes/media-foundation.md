# M8 Media Foundation bridge

Module: `m8/src/media_foundation.rs` (self-contained; only uses `std` and the
existing `libloading` dependency, no Cargo changes).
Tests: `m8/tests/m8_media_foundation.rs`.

Clean-room: no TinyDroid code. The Windows path talks to the host's
`mfplat.dll` / `ole32.dll` through `libloading` plus hand-written COM vtable
dispatch; the non-Windows path is a deterministic mock backend.

## Public API

- `Codec { H264, Hevc, Av1 }` — `ALL`, `name()`, `mime_type()`, `tag()`,
  `from_name()`, `from_mime_type()`, `Display`.
- `PixelFormat { Nv12, Rgba }` — `name()`, `Display`.
- `FormatInfo { width, height, format, stride, chroma_offset, frame_bytes }`
  with `chroma_row_bytes()` / `chroma_index(x, y)`; built by
  `format_info(w, h, fmt) -> Result<FormatInfo, MfError>` and
  `frame_size(w, h, fmt)`.
- `VideoFrame { format, width, height, pts_us, data }` — validated
  constructors (`new`, `nv12`, `rgba`), `format_info()`, `to_rgba()`,
  `to_nv12()`, `with_pts()`.
- `AccessUnit { codec, data, pts_us, duration_us, keyframe }` — `new(codec,
  data, pts)`, `with_duration()`, `with_keyframe()`, `len()`, `is_empty()`.
- `DecoderConfig` — `new(codec)` (unknown size, RGBA output), `with_size`,
  `with_output_format`, `with_low_latency`, `validate()`.
- `EncoderConfig` — `new(codec, w, h)` (30/1 fps, 2 Mbps, GOP 30, NV12 input),
  `with_frame_rate`, `with_bitrate`, `with_gop_size`, `with_input_format`,
  `frame_duration_us()`, `validate()`.
- `BackendKind { Auto, Mock, MediaFoundation }`, `resolve_backend(kind)`,
  `backend_available(kind)`.
- `CodecSupport { codec, decoder, encoder, hardware_decoder, hardware_encoder,
  decoder_name, encoder_name, backend }`; probers: `probe(codec)`,
  `probe_with_backend(codec, kind)`, `probe_h264()`, `probe_hevc()`,
  `probe_av1()`, `probe_all()`.
- Sessions: `DecoderSession` and `EncoderSession` with `new(config)` (auto
  backend), `with_backend(config, kind)`, `state()`, `config()`, `backend()`,
  `stats()`, `feed()` / `feed_bytes()` / `feed_frame()`, `drain()`,
  `signal_eos()`, `finish()`, `reset()`, `close()`.
- `SessionState { Configured, Streaming, Draining, Closed }` and
  `SessionStats { units_in, units_out, bytes_in, bytes_out }`.
- Conversion helpers: `nv12_to_rgba`, `nv12_to_rgba_strided`,
  `rgba_to_nv12`, `pack_nv12_strided`.
- `extract_sequence_header(codec, annex_b) -> Option<Vec<u8>>` — pulls the
  H.264 SPS/PPS (NAL 7/8) or HEVC VPS/SPS/PPS (NAL 32/33/34) out of an
  Annex-B access unit, each prefixed by a 4-byte start code; `None` for AV1
  or payloads without parameter sets.
- Mock helpers: `MOCK_MAGIC`, `MOCK_ACCESS_UNIT_LEN`, `inspect_mock_access_unit`.
- `MfError { UnsupportedCodec, InvalidConfig, InvalidInput, InvalidState,
  SessionClosed, BackendUnavailable, Backend }` — `Display` + `Error`.

### Session state machine (decoder and encoder are identical)

```
Configured --feed--> Streaming --signal_eos--> Draining
    ^                   |                          |
    +------- reset -----+--------------------------+
any state --close--> Closed (terminal, idempotent)
```

- `feed*` in `Configured`/`Streaming` is accepted; in `Draining` it returns
  `InvalidState("feed after end-of-stream")`; in `Closed` `SessionClosed`.
- `signal_eos` twice returns `InvalidState`, `finish()` is `signal_eos` +
  `drain`.
- `drain` is legal in every non-closed state (empty when nothing is pending).
- `reset` clears pending input/output and returns to `Configured`; cumulative
  `stats` are kept. `close` moves to `Closed` and releases the transform.
- Decoder validates: access unit codec equals config codec, non-empty payload,
  non-negative duration.
- Encoder validates: frame dimensions/format/payload size against the config,
  and requires non-decreasing PTS. RGBA input frames are converted to NV12
  once in the session before reaching either backend.

### Defaults / limits

- Max dimension 16384; decoder/encoder sizes must be even and >= 2x2 when set.
- Decoder width/height may be 0/0 (unknown); the mock then emits 64x64.
- Encoder bitrate 16_000..=200_000_000 bps, GOP 1..=600, fps num/den in
  1..=1000.

## Pixel conversion

BT.601 studio swing with integer arithmetic:

```
NV12 -> RGBA:  R = (298*(Y-16) + 409*(V-128) + 128) >> 8
               G = (298*(Y-16) - 100*(U-128) - 208*(V-128) + 128) >> 8
               B = (298*(Y-16) + 516*(U-128) + 128) >> 8      (alpha = 255)
RGBA -> NV12:  Y = ((66R + 129G + 25B + 128) >> 8) + 16
               U = ((-38R - 74G + 112B + 128) >> 8) + 128
               V = ((112R - 94G - 18B + 128) >> 8) + 128
```

- RGBA->NV12 averages each 2x2 block before computing U/V; NV12 requires even
  dimensions. Y is clamped to 16..=235 and U/V to 16..=240.
- Known anchors: black `(16,128,128) -> (0,0,0)`, white
  `(235,128,128) -> (255,255,255)`, red `(81,90,240) -> (255,0,0)`; solid
  RGBA `(255,0,0) -> (82,90,240)`.
- `nv12_to_rgba_strided` accepts padded luma/chroma planes (`stride >= width`,
  chroma rows hold `width` interleaved bytes); `pack_nv12_strided` repacks a
  contiguous strided NV12 buffer (luma plane then chroma plane, row pitch
  `stride`) into tightly packed NV12. Both validate lengths and return
  `InvalidInput` on short/under-strided buffers.
- `FormatInfo` layout: NV12 stride = width, chroma offset = width*height,
  frame bytes = width*height*3/2; RGBA stride = width*4, frame bytes =
  width*height*4.

## Mock backend (deterministic, all platforms)

- `MockDecoder`: one frame per fed access unit. The NV12 content is a
  deterministic luma gradient seeded by an FNV-1a hash of the payload and the
  frame index, with constant U/V per frame; then converted to the configured
  output format. Same input sequence -> identical frames.
- `MockEncoder`: one 30-byte access unit per frame:
  `"MFM1" | codec tag (H/E/V) | keyframe u8 | width u32 LE | height u32 LE |
  frame index u64 LE | payload hash u64 LE` (hash = FNV-1a of the NV12 frame
  bytes seeded by the frame index). Keyframe when `index % gop_size == 0`.
  Programmatically inspectable via `inspect_mock_access_unit`.
- Mock sessions keep their pending output in a queue: `feed*` never auto-drains,
  so tests can check intermediate `stats()` and then `drain`/`finish`.
- `probe_with_backend(codec, Mock)` reports full decode+encode support with
  `"Mock <codec> decoder"` / `"Mock <codec> encoder"` names.

## Windows backend (`cfg(windows)`)

`mfplat.dll` (plus `ole32.dll` for `CoInitializeEx` / `CoTaskMemFree`) is
loaded lazily once via `libloading` and `MFStartup(0x00020070, 0)` is called.

- Probe: `MFTEnumEx` on `MFT_CATEGORY_VIDEO_DECODER` with the codec subtype as
  input type and `MFT_CATEGORY_VIDEO_ENCODER` with NV12 input + codec output;
  repeats with `MFT_ENUM_FLAG_HARDWARE` to fill `hardware_*`; reads
  `MFT_FRIENDLY_NAME_Attribute` for the names. Codecs map to the
  `MFVideoFormat_H264` / `_HEVC` / `_AV1` media subtype GUIDs.
- Decoder: enumerates sync decoder MFTs (`MFT_ENUM_FLAG_SYNCMFT`) for the
  codec and activates `IMFTransform`; media types are negotiated lazily on the
  first `feed` so parameter sets extracted from that access unit
  (`extract_sequence_header`) can travel in `MF_MT_MPEG_SEQUENCE_HEADER`.
  It sets the codec input type, selects the first NV12 output type, reads
  `MF_MT_FRAME_SIZE` / `MF_MT_DEFAULT_STRIDE`. `ProcessInput` wraps each
  access unit in an `IMFSample` (100 ns timestamps,
  `MFSampleExtension_CleanPoint` for keyframes); outputs are pulled with
  `ProcessOutput`, copied through `ConvertToContiguousBuffer`, repacked from
  the stride (`pack_nv12_strided`) or converted to RGBA
  (`nv12_to_rgba_strided`). `MF_E_TRANSFORM_STREAM_CHANGE` and
  `MF_E_TRANSFORM_TYPE_NOT_SET` re-negotiate the NV12 output type (bounded to
  4 retries, updating the frame size/stride); `MF_E_NOTACCEPTING` drains and
  retries the input once. EOS sends `NOTIFY_END_OF_STREAM` +
  `COMMAND_DRAIN`; reset sends `COMMAND_FLUSH` then re-arms streaming (when
  media types were already negotiated); `close`/`Drop` releases the transform.
- Encoder: enumerates sync encoder MFTs (NV12 in, codec out), stamps frame
  size / frame rate / bitrate / progressive interlace onto the chosen output
  type (or a fresh codec media type), sets the NV12 input type, and pulls
  encoded samples as `AccessUnit`s (keyframe from `MFSampleExtension_CleanPoint`,
  duration from the sample or the config).
- Raw COM calls are index-based on the vtable (`IMFTransform`: 7 output stream
  info, 14 available output type, 15/16 set types, 23 message, 24 input, 25
  output; `IMFAttributes`: 7/8/10/13/21/22/24/26; `IMFSample`: 35/36/37/38/41/42;
  `IMFMediaBuffer`: 3/4/5/6; `IMFActivate::ActivateObject`: 33). Signatures
  follow the SDK exactly: `SetInputType`/`SetOutputType` take a trailing
  `dwFlags` (passed as 0) and `IMFMediaBuffer::Lock` has three out parameters
  (`ppbBuffer`, `pcbMaxLength`, `pcbCurrentLength`). HRESULT failures surface
  as `MfError::Backend("... 0xXXXXXXXX")`; `IMFActivate::ActivateObject`
  errors (for example HEVC/AV1 extension MFTs that need package context on
  this host, `0x80080008`) also surface as `MfError::Backend`.
- Backend selection: `Auto` picks `MediaFoundation` when `mfplat.dll` loads
  and the API initialises, else `Mock`. `Mock` is always available; requesting
  `MediaFoundation` on non-Windows returns `BackendUnavailable`. `probe*`
  never panics: a missing runtime yields an unsupported record with the
  requested backend tag. Probe results are cached per codec (`OnceLock`), so
  repeated probes do not repeat the (slow) `MFTEnumEx` scan. Hardware-only
  enumeration is skipped when no decoder/encoder exists at all.
- `MFStartup` is process-wide and intentionally not paired with `MFShutdown`
  (the runtime lives for the process).

## Verification

Standalone rustc builds (Windows host, module compiled with `cfg(windows)`):
23/23 tests pass, both with a stub `libloading` (fast, runtime unavailable)
and with a Win32 `LoadLibraryW`/`GetProcAddress` shim (real `mfplat.dll`).
Coverage: codec parsing, format info, known colour conversions, studio-swing
roundtrips (mismatch <= 3), strided repacking and error paths, sequence
header extraction (H.264/HEVC/AV1), decoder/encoder config validation, mock
probing, the Windows/non-Windows backend contract (real Windows branch takes
the "available" path), the full state machine for both sessions, stats
accounting, mock determinism, RGBA input conversion, encode->decode mock
roundtrip and error `Display` strings.

Real Media Foundation on the dev host (Windows 11, NVIDIA/AMD drivers):

- Probe: H.264 decoder+encoder, HEVC decoder+encoder, AV1 decoder; names come
  from `MFT_FRIENDLY_NAME_Attribute` (for example "Microsoft H264 Video
  Decoder MFT", "NVIDIA H.264 Encoder MFT", "AV1VideoExtension").
- End-to-end H.264: encoder MFT encodes five 320x240 NV12 frames at 1 Mbps
  (5 access units drained on `finish`, key frame flagged), the decoder MFT
  (configured with the SPS/PPS sequence header extracted from the first unit)
  decodes them back to five 320x240 NV12 frames with reordered PTS after the
  end-of-stream drain (stream-change renegotiation from the 1920x1080
  placeholder type to 320x240 exercised).
- HEVC and AV1 decode/encode MFTs on this host fail `ActivateObject` with
  `0x80080008` (extension package context), which the bridge returns as
  `MfError::Backend`; probe still reports those MFTs as registered.

`cargo check -p minidex-m8` on the shared `D:\cargo\target` was attempted
twice: the first run hit a full disk (`os error 112`) from parallel agents'
builds, and the second got past the disk issue but failed in an unrelated
dependency's native build (`ring` -> `cc-rs`: `gcc.exe -E ...detect_compiler_family.c`
failed in this shell). The module was therefore compiled and tested with
`rustc` directly (standalone wrapper crate depending only on `libloading` and
`std`), using the same compiler and `--edition 2021` as the crate.
