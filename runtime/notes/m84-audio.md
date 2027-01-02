# M8.4 audio codec

Module: `runtime/src/audio_codec.rs` (self-contained, no external crates).
Tests: `runtime/tests/m84_audio.rs`.

## Data model

- `AudioBuffer { sample_rate: u32, channels: u16, samples: Vec<i16> }` —
  interleaved signed 16-bit PCM. Helpers: `frames()`, `duration_ms()`,
  `resampled(rate)`, `to_mono()`.
- `AudioError` — `TooShort`, `NotRiff`, `NotWave`, `MissingFmt`, `MissingData`,
  `BadChunk`, `UnsupportedFormat(u16)`, `UnsupportedBits(u16)`,
  `UnsupportedChannels(u16)`; implements `Display` + `std::error::Error`.

## WAV PCM

- `decode_wav(&[u8]) -> Result<AudioBuffer, AudioError>`
  - RIFF/WAVE chunk walker; skips unknown chunks (`LIST`, `fact`, ...), honours
    odd-size pad bytes, tolerates a truncated trailing `data` chunk.
  - PCM (format tag 1) at 8/16/24/32 bits, mono or stereo; also accepts
    `WAVE_FORMAT_EXTENSIBLE` when its sub-format GUID tag is PCM.
  - 8-bit is unsigned (bias 128); 16/24/32-bit are signed little-endian and
    narrowed to `i16` (24-bit `>>8`, 32-bit `>>16`).
- `encode_wav(&AudioBuffer, bits: u16) -> Result<Vec<u8>, AudioError>`
  - Canonical 44-byte header, mono/stereo, 8/16/24/32 bits, RIFF pad byte when
    the data length is odd.
  - 8-bit roundtrips exactly for values on the 8-bit grid, 16/24/32-bit
    roundtrip exactly for any `i16`.

## DSP helpers

- `resample_linear(samples, channels, from_rate, to_rate) -> Vec<i16>`
  - Linear interpolation, integer arithmetic with rounding.
  - Output frames = `round(in_frames * to_rate / from_rate)`
    (e.g. 441 frames 44.1k→48k = 480; 100 frames 44.1k→48k = 109).
  - Last frame is clamped; identity rate is a copy.
- `mix_channels(samples, from, to) -> Vec<i16>`
  - down-mix to mono averages channels (rounded); mono up-mix duplicates;
    general up-mix copies available channels and pads with silence.
- `apply_volume(&mut [i16], gain: f32)` — rounded, clamped to `i16`;
  negative/non-finite gain mutes.
- `apply_pan(&mut [i16], pan: f32)` — stereo balance, `-1.0` left .. `+1.0`
  right, linear taper on the opposite channel only; non-frame tails untouched.

## Ring buffer

- `RingBuffer::new(capacity_frames, channels)`
  - `push(&[i16]) -> frames_written`, `pull(&mut [i16]) -> frames_read`
    (only whole frames), `discard(frames)`, `clear()`,
    `available_frames()`, `free_frames()`, `capacity_frames()`,
    `is_empty()`, `is_full()`.
  - Wraps correctly in both directions; partial frames in input are ignored.

## ADPCM decode

- IMA ADPCM (`ima_adpcm_decode(block, channels)`), WAV block layout:
  per-channel 4-byte header (`i16` predictor, `u8` index, `u8` reserved);
  low nibble first. Stereo payload alternates 4-byte groups for ch0/ch1,
  output interleaved. Also exposes `ImaState` + `IMA_STEP_TABLE` /
  `IMA_INDEX_TABLE` for raw nibble streams.
- Microsoft ADPCM (`ms_adpcm_decode(block, channels)`):
  header = predictors[ch] (`u8`, clamped to 0..6), deltas[ch] (`i16`),
  sample1[ch] (`i16`), sample2[ch] (`i16`). Emits sample2 then sample1 per
  channel, then nibble data: mono high nibble then low; stereo high nibble =
  ch0, low nibble = ch1. Exposes `MS_ADAPTATION_TABLE`, `MS_COEFF_TABLE`.
- Verified vectors (in tests): IMA nibble path `0, 7, 7, 7, 0 → 11, 41, 104, 113`
  with index `0 → 8 → 16 → 24 → 23`; MS mono `[500, 1000, 1112, 1378]` and
  stereo `[500, -500, 1000, -1000, 1000, -888]`.

## Tone generator

- `midi_to_freq(note: f32) -> f32` (A4 = 440 Hz, equal temperament).
- `synthesize_note(note, Waveform, sample_rate, duration_ms, gain) -> Vec<i16>`
  with `Waveform::{Sine, Square, Triangle, Saw}` and up-to-5 ms linear
  attack/release fades.
- `synthesize_tone(note, rate, ms, gain)` (sine) and
  `synthesize_sequence(&[(note, ms)], waveform, rate, gain)`.

## AudioTrack-style queue

- `AudioTrackQueue::new(sample_rate, channels, capacity_frames)` with
  `PlayState::{Stopped, Paused, Playing}`.
- `play()`, `pause()`, `stop()` (clears queue), `flush()`,
  `write(&[i16]) -> frames accepted`, `pull(&mut [i16]) -> real frames copied`.
- Callback-free pull: `pull` always processes whole frames; audio comes from
  the ring, missing frames are zero-filled and increment `underruns`; while
  paused/stopped the whole slice is zeroed and 0 is returned.
- Counters: `frames_written()`, `frames_pulled()`, `underruns()`, plus
  `available_frames()`, `capacity_frames()`, `state()`.

## Tests (`cargo test --test m84_audio`)

27 cases covering:

- WAV roundtrip for 8/16/24/32-bit mono/stereo, header fields, unknown chunk
  skip with odd padding, and malformed-input errors.
- Resample output lengths (exact + rounding), interpolation, stereo channels,
  pass-through and empty input, `AudioBuffer::resampled`/`duration_ms`.
- Mono/stereo channel mix and rounding; volume/pan clamping and pan taper.
- Ring buffer fill/overflow, wrap in mono and stereo, discard/clear.
- IMA nibble and mono/stereo block vectors, state clamps; MS mono/stereo
  block vectors and delta clamping.
- MIDI frequency ratios, tone shape (length, fades, peak, zero-crossings),
  waveform variants and gain scaling.
- Queue write/pull, stop/pause silence, underrun counting, flush/stop,
  wrap-around and non-frame-aligned slices.
