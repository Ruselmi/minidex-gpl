# FFmpeg software codec bridge (`m8/src/ffmpeg_bridge.rs`)

Clean-room, dynamic (`libloading`) bridge to host FFmpeg shared libraries.
Nothing links FFmpeg at build time: the crate compiles and tests pass on
Linux/Windows/macOS with no FFmpeg installed.

## Library discovery

Searched for each build, newest first; the first set whose `libavutil` +
`libavcodec` both load wins. `libavformat` and `libswscale` are optional.

| FFmpeg | libavcodec | libavformat | libavutil | libswscale |
|--------|------------|-------------|-----------|------------|
| 4.x    | 58         | 58          | 56        | 5          |
| 5.x    | 59         | 59          | 57        | 6          |
| 6.x    | 60         | 60          | 58        | 7          |
| 7.x    | 61         | 61          | 59        | 8          |
| 8.x    | 62         | 62          | 60        | 9          |

File names per platform:

- Windows: `avutil-59.dll`, `avcodec-61.dll`, `avformat-61.dll`, `swscale-8.dll`
  (unversioned fallback `avcodec.dll`, ...).
- Linux: `libavutil.so.59`, `libavcodec.so.61`, `libavformat.so.61`,
  `libswscale.so.8` (fallback `libavcodec.so`, ...).
- macOS: `libavutil.59.dylib`, ... (fallback `libavcodec.dylib`, ...).

Search path: `M8_FFMPEG_DIR` when set (directory only, no system fallback),
otherwise the normal loader search path. `FfmpegBridge::load_from_dir(path)` pins
an explicit directory (used by tests to force the unavailable path).

`libavutil` is loaded before `libavcodec`/`libswscale` so dependent libraries
resolve against the same build on Windows.

## Failure behaviour

`probe()` never fails; it returns `available`, the loaded file names, raw
`avcodec_version()`/`avutil_version()` values, and a `note`.

All loader failures (`FfmpegBridge::load*`) start with
`FFMPEG_UNAVAILABLE_PREFIX` ("FFmpeg unavailable:"): missing libraries (listing
the searched names), missing required symbols, or a `libavcodec` major outside
58–62. Codec-level failures (open/send/receive) are ordinary `anyhow` errors
that include `av_strerror` text.

## ABI assumptions (documented, stable across FFmpeg 4.0–8.x)

- `AVPacket` prefix: `buf, pts, dts, data, size, stream_index, flags`
  (used to fill `pts`/`dts` after `av_new_packet` and to read encoder packets).
- `AVFrame` prefix: `data[8], linesize[8], extended_data, width, height,
  nb_samples, format, key_frame, pict_type, sample_aspect_ratio, pts`.
- `AVCodecParameters` prefix: `codec_type .. height`. Encoder contexts are
  seeded via `avcodec_parameters_alloc` → fields → `avcodec_parameters_to_context`,
  then configured with AVOptions (`time_base` via `av_opt_set_q`, `g`/`bf`/`b`
  via `av_opt_set_int`). **No `AVCodecContext` field offsets are touched**, and
  decoding needs none at all.
- Constants: `AVCodecID` H264=27, HEVC=173, AV1=327, VP9=167;
  `AV_PIX_FMT_YUV420P`=0, `RGBA`=28; `AVERROR(EAGAIN)`=-11,
  `AVERROR_EOF`=-541478725, `AV_NOPTS_VALUE`=i64::MIN.

## API

```rust
let probe = ffmpeg_bridge::probe();                 // FfmpegProbe, never fails
let bridge = FfmpegBridge::load()?;                 // clear Unavailable error if absent
let support = bridge.list_codecs();                 // CodecSupport per codec (decoder/encoder)
let mut dec = bridge.open_decoder(VideoCodec::H264)?;
dec.send_packet(&annexb_access_unit, Some(0))?;
while let Some(frame) = dec.receive_frame()? { /* VideoFrameOwned, native pix fmt */ }
let rgba: Vec<RgbaFrame> = dec.decode_to_rgba(&annexb_access_unit, Some(0))?; // needs swscale
dec.flush()?; dec.reset();

let mut enc = bridge.open_encoder(VideoCodec::H264, &EncoderConfig::new(640, 360))?;
let packets: Vec<EncodedPacket> = enc.encode_rgba(&rgba_bytes, 0)?; // swscale RGBA -> yuv420p
// or enc.send_frame_owned(&decoded_frame, pts) when format matches config
```

Session state: `Open` accepts input; `flush()` moves to `Draining` (input
rejected, remaining output delivered); once `receive_*` reports end-of-stream
the state becomes `Flushed`; `reset()` returns to `Open`.

RGBA paths require `libswscale` (`sws_getContext`/`sws_scale`/`sws_freeContext`);
when it is absent only the RGBA helpers fail with an explicit error and native
format frame/packet paths still work.

## Mock codec (`mock::MockDecoder`)

FFmpeg-free model with identical lifecycle: one frame per packet, all pixels
filled with `[first, middle, last, 255]` from the packet bytes, `pts` copied
through. Exposed publicly so integration tests and fallback paths can exercise
state transitions (Open → Draining → Flushed → reset) without FFmpeg.

## Scope / limitations (integration notes)

- Decoder packets must be self-contained (in-band SPS/PPS/VPS, e.g. Annex-B).
  Extradata injection is not implemented.
- Encoder output is raw compressed packets; codec extradata is not exposed, so
  muxing/demuxing is out of scope (libavformat is only probed/loaded).
- Frame copying supports the common 8-bit formats (`plane_rows`): YUV420P/J,
  YUV422P/J, YUV444P/J, NV12/NV21, GRAY8, RGB24/BGR24, RGBA/BGRA/ARGB/ABGR.
  Other formats need `receive_rgba` (swscale) instead of `receive_frame`.
- `Decoder`/`Encoder` are not `Send`; create one per thread.
- `media_codec` and `media_foundation` can wrap `FfmpegBridge` directly; the
  owned frame/packet types are self-contained and have no lifetime ties to the
  bridge.

## Verification

`m8/tests/m8_ffmpeg.rs`:

- codec id/name mapping, probe consistency, deterministic Unavailable errors
  (`load_from_dir` on missing/empty dir), `load()` vs `probe()` consistency and
  conditional real decoder open/flush/reset when host FFmpeg is present;
- mock decoder: RGBA emission, pixel pattern, pts pass-through, flush/drain
  lifecycle, input rejection while draining/flushed, empty-packet rejection,
  reset clearing pending frames;
- encoder config defaults.
