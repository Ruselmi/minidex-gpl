# M7.1 media basics (`media.rs`)

Host-backed media primitives for the future VM native hooks of
`android.media.MediaPlayer` and `android.media.AudioTrack`. Everything is
synchronous, callback-free, and returns `Result<T, String>` errors that native
hooks can translate into Java exceptions.

## Public API surface (`minidex_runtime::media`)

- Constants: `AUDIO_FORMAT_INVALID/DEFAULT/PCM_16BIT`, `CHANNEL_OUT_MONO`,
  `CHANNEL_OUT_STEREO`, `MODE_STATIC`, `MODE_STREAM`.
- WAV: `parse_wav(&[u8]) -> Result<WavInfo, String>`, `decode_wav(&[u8]) ->
  Result<(WavInfo, Vec<i16>), String>`, `WavDecoder::new(&[u8])` with
  `info()`, `samples()`, `sample_at(frame, channel)`, `frames(start, count)`,
  `resampled(rate)`.
  - `WavInfo { sample_rate, channels, bits_per_sample, data_offset, data_len,
    frame_count }` with `block_align()`, `sample_count()`, `duration_ms()`.
  - Accepts RIFF/WAVE, PCM16 mono/stereo (plus `WAVE_FORMAT_EXTENSIBLE` with a
    PCM subformat); skips unknown/padded chunks; rejects non-PCM, non-16-bit,
    >2 channels, bad rates, missing/truncated chunks, bad block alignment.
- DSP helpers: `resample_pcm(samples, channels, src_rate, dst_rate)`,
  `apply_volume(samples, volume)`.
- Mixer: `MixerBuffer::new(rate, channels)` with `mix_wav`, `mix_wav_at`,
  `mix_pcm_at`, `samples()`, `frame_count()`, `duration_ms()`, `clear()`.
  Mixing resamples, converts mono<->stereo, applies gain, and saturates at
  i16 bounds.
- Metadata: `MediaMetadata { title, artist, album, album_artist, composer,
  duration_ms, track_number, year }` plus `from_wav`, builder setters.
- `MediaPlayer` (`MediaPlayerState`: Idle, Initialized, Prepared, Started,
  Paused, Stopped, PlaybackCompleted, Error, Released):
  `new`, `set_data_source(Vec<u8>)`, `set_data_source_slice`,
  `set_data_source_path`, `prepare`, `prepare_async`, `start`, `pause`, `stop`,
  `seek_to`, `get_duration`, `get_current_position`, `is_playing`,
  `advance_playback(delta_ms)`, `set_volume(0.0..=1.0)`, `mix_into(&mut
  MixerBuffer)`, `reset`, `release`, plus `state()`, `wav_info()`, `samples()`,
  `last_error()`, `take_prepared_event()`, `take_completion_event()`.
- `AudioTrack` (`AudioTrackMode`, `AudioTrackPlayState`):
  `new(sample_rate, channel_mask, audio_format, mode, buffer_size_bytes)` with
  validation, `write(&[u8])`, `write_samples(&[i16])`, `write_wav`,
  `write_mixer`, `play`, `pause`, `stop`, `flush`, `release`,
  `advance_playback(frames)`, `get_playback_head_position` (u32 and u64
  variants), `frames_written`, `frames_remaining`, `buffered_frames`,
  `duration_ms`, plus accessors.
- Registries: `MediaPlayerRegistry` / `AudioTrackRegistry` (insert, get,
  get_mut, remove, len) and global helpers:
  - `create_media_player() -> i32`, `with_media_player(id, f)`,
    `release_media_player(id)`
  - `create_audio_track(...) -> Result<i32, String>`,
    `with_audio_track(id, f)`, `release_audio_track(id)`
  - `media_player_registry()` / `audio_track_registry()` for direct access.

Amounts are milliseconds (MediaPlayer) and frames (AudioTrack). AudioTrack
sample rates are 4 000..=192 000 Hz, format must be PCM16, channel mask must
be mono or stereo, buffer size must be a positive multiple of the frame size
(2 bytes mono, 4 bytes stereo).

## Native-hook integration notes (`vm.rs` / `natives_java.rs`, not edited here)

Recommended object layout: store the registry id (`i32`) in the Java object's
native field (e.g. `mediaPlayerId` / `audioTrackId`). The Java constructors
should call the registry helpers and native methods forward through
`with_media_player` / `with_audio_track`.

### MediaPlayer natives

| Java native | Host call |
| --- | --- |
| ctor / `<init>` | `create_media_player()` |
| `setDataSource(String)` | `with_media_player(id, \|p\| p.set_data_source_path(path))` (or bytes from the VM asset/file layer) |
| `prepare()` | `with_media_player(id, \|p\| p.prepare())` |
| `prepareAsync()` | `with_media_player(id, \|p\| p.prepare_async())` then poll `take_prepared_event()` |
| `start()` | `with_media_player(id, \|p\| p.start())` |
| `pause()` | `with_media_player(id, \|p\| p.pause())` |
| `stop()` | `with_media_player(id, \|p\| p.stop())` |
| `seekTo(int ms)` | `with_media_player(id, \|p\| p.seek_to(ms as u64))` |
| `getDuration()` | `p.get_duration()` as i32 |
| `getCurrentPosition()` | `p.get_current_position()` as i32 |
| `isPlaying()` | `Ok(p.is_playing())` |
| `setVolume(l, r)` | `p.set_volume(l)` (average or clamp; the host has a single volume) |
| `reset()` | `with_media_player(id, \|p\| p.reset())` |
| `release()` | `release_media_player(id)` and clear the native field |

Callbacks are callback-free on the host side:

- `setOnPreparedListener` should be stored on the VM side; after
  `prepareAsync`/`prepare`, native-hook code (or a pump tick) checks
  `take_prepared_event()` and dispatches `OnPreparedListener.onPrepared`.
- `take_completion_event()` turns true when playback reaches the duration
  (`advance_playback` or a seek to the end) and should dispatch
  `OnCompletionListener.onCompletion`.
- `advance_playback(delta_ms)` must be driven by the host (wall-clock delta
  since the last pump tick, or VM frame ticks) while the player is started.
  Playback epoch state is otherwise purely logical.

Errors map naturally: wrong-state transitions to `IllegalStateException`/
`RuntimeException`, WAV parse failures to `IOException` (state becomes
`Error` and `last_error()` carries the message; `setDataSource` is accepted
from `Error` so Java can retry).

### AudioTrack natives

| Java native | Host call |
| --- | --- |
| ctor | `AudioTrack::new(rate, mask, format, mode, buffer)` via `create_audio_track`, store the returned id; validation errors map to `IllegalArgumentException`/`UnsupportedOperationException` |
| `write(byte[] data, int offset, int size)` | `with_audio_track(id, \|t\| t.write(&data[offset..offset+size]))` |
| `write(short[] ...)` | `with_audio_track(id, \|t\| t.write_samples(...))` |
| `play()` | `with_audio_track(id, \|t\| t.play())` |
| `pause()` / `stop()` | `t.pause()` / `t.stop()` |
| `flush()` | `t.flush()` (stream mode only; static returns an error) |
| `release()` | `release_audio_track(id)` and clear the native field |
| `getPlaybackHeadPosition()` | `t.get_playback_head_position()` |
| `getState()` / `getPlayState()` | `state()` plus the mode/`is_playing()` |

Playback time is driven the same way: `advance_playback(frames)` consumes
queued frames while playing (frames = `elapsed_ms * sample_rate / 1000`). In
`MODE_STREAM` the track keeps playing (waiting for data) after the queue is
drained; `MODE_STATIC` stops at the end of its data, rewinds on `stop()`, and
replays from zero on a subsequent `play()`. A static track rejects `play()`
before data is written and rejects writes beyond its declared buffer size.
`write_wav` / `write_mixer` are convenience hooks for the VM to feed decoded
PCM (resampled and channel-converted to the track format) without going
through Java byte arrays.

### Concurrency / reentrancy

The global registries are `Mutex`-protected. `with_media_player` /
`with_audio_track` hold the lock for the duration of the closure, so that
closure must not call `create_media_player`, `with_media_player`,
`release_media_player` (or the AudioTrack equivalents) or it will deadlock.
Keep VM callback dispatch (listener invocation) outside the closure, after the
event flag has been copied out.

## Limitations (M7.1 scope)

- Only PCM16 RIFF/WAVE decoding; no MP3/AAC/Ogg/FLAC, no ID3 tag parsing.
- Audio device output is not emulated: PCM is queued in memory and playback
  positions are advanced logically by the host.
- Listener callbacks are exposed as polled event flags, not callbacks.
- `MediaMetadata` is a plain field container (populated from WAV duration; no
  tag reader yet).

## Tests

`runtime/tests/m7_media.rs` (run with
`cargo test --test m7_media --lib -j 1` from `runtime/`):

- synthetic WAV construction and parsing (mono/stereo, chunk padding)
- invalid WAV formats rejected (header, form, bits, encoding, channels, rate,
  block alignment, missing/truncated data)
- resampling, volume scaling, mono/stereo conversion, mixer saturation and
  offset mixing
- MediaPlayer lifecycle, seek/clamping, completion/prepared events, error
  recovery, volume-limited mixing, reset/release
- AudioTrack parameter validation, stream write/play/pause/flush/release,
  playback head position, static capacity/end-of-data behavior, WAV and mixer
  writes, and registry round trips (including release invalidation)
