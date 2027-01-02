// SPDX-License-Identifier: GPL-3.0-or-later
//! M8.4 audio codec tests: WAV roundtrips, resampling, mixing, gain/pan,
//! ring-buffer wrap, ADPCM vectors, tone generation and the pull queue.

use minidex_runtime::audio_codec::*;

// ---------------------------------------------------------------------------
// WAV
// ---------------------------------------------------------------------------

#[test]
fn wav_roundtrip_16bit_mono() {
    let buf = AudioBuffer::new(44100, 1, vec![-32768, -1234, 0, 7, 12345, 32767]);
    let bytes = encode_wav(&buf, 16).unwrap();
    assert_eq!(&bytes[0..4], b"RIFF");
    assert_eq!(&bytes[8..12], b"WAVE");
    assert_eq!(&bytes[12..16], b"fmt ");
    assert_eq!(&bytes[36..40], b"data");
    assert_eq!(u32::from_le_bytes([bytes[40], bytes[41], bytes[42], bytes[43]]), 12);
    assert_eq!(bytes.len(), 44 + 12);
    let decoded = decode_wav(&bytes).unwrap();
    assert_eq!(decoded, buf);
}

#[test]
fn wav_roundtrip_16bit_stereo() {
    let samples = vec![0, 1, -1, 2, 300, -300, 32767, -32768, 5, -5];
    let buf = AudioBuffer::new(22050, 2, samples.clone());
    let bytes = encode_wav(&buf, 16).unwrap();
    let decoded = decode_wav(&bytes).unwrap();
    assert_eq!(decoded.channels, 2);
    assert_eq!(decoded.sample_rate, 22050);
    assert_eq!(decoded.frames(), 5);
    assert_eq!(decoded.samples, samples);
}

#[test]
fn wav_roundtrip_24bit() {
    let buf = AudioBuffer::new(48000, 2, vec![-32768, 32767, -1, 1, 1000, -1000]);
    let bytes = encode_wav(&buf, 24).unwrap();
    assert_eq!(bytes.len(), 44 + 6 * 3);
    assert_eq!(bytes.len() % 2, 0);
    let decoded = decode_wav(&bytes).unwrap();
    assert_eq!(decoded.samples, buf.samples);
}

#[test]
fn wav_roundtrip_32bit() {
    let buf = AudioBuffer::new(96000, 1, vec![-32768, 32767, -1, 1, 255, -255]);
    let bytes = encode_wav(&buf, 32).unwrap();
    assert_eq!(bytes.len(), 44 + 6 * 4);
    let decoded = decode_wav(&bytes).unwrap();
    assert_eq!(decoded.sample_rate, 96000);
    assert_eq!(decoded.samples, buf.samples);
}

#[test]
fn wav_roundtrip_8bit_quantized() {
    // 8-bit PCM is unsigned with an 8-bit step; values on the 8-bit grid
    // survive the roundtrip exactly.
    let buf = AudioBuffer::new(8000, 1, vec![-32768, -256, 0, 256, 16384, 32512]);
    let bytes = encode_wav(&buf, 8).unwrap();
    assert_eq!(bytes.len(), 44 + 6);
    assert_eq!(bytes[44], 0); // -32768 -> 0
    assert_eq!(bytes[45], 127); // -256 -> 127
    assert_eq!(bytes[46], 128); // 0 -> 128
    let decoded = decode_wav(&bytes).unwrap();
    assert_eq!(decoded.samples, buf.samples);
    // Off-grid values quantize to the nearest 8-bit step: 127 -> 0,
    // -129 -> -256.
    let q = AudioBuffer::new(8000, 1, vec![127, -129]);
    let d = decode_wav(&encode_wav(&q, 8).unwrap()).unwrap();
    assert_eq!(d.samples, vec![0, -256]);
}

#[test]
fn wav_skips_unknown_chunks_and_handles_odd_sizes() {
    let buf = AudioBuffer::new(16000, 1, vec![256, -256, 512]);
    let base = encode_wav(&buf, 8).unwrap(); // 3 data bytes, plus pad
    assert_eq!(base.len() % 2, 0);
    let mut patched = Vec::new();
    patched.extend_from_slice(&base[..36]);
    // Insert a LIST chunk (odd size 3 + pad byte) before the data chunk.
    patched.extend_from_slice(b"LIST");
    patched.extend_from_slice(&3u32.to_le_bytes());
    patched.extend_from_slice(&[1, 2, 3, 0]);
    patched.extend_from_slice(&base[36..]);
    let decoded = decode_wav(&patched).unwrap();
    assert_eq!(decoded.samples, buf.samples);
}

#[test]
fn wav_errors() {
    assert_eq!(decode_wav(&[]), Err(AudioError::TooShort));
    assert_eq!(decode_wav(b"nope12345678"), Err(AudioError::NotRiff));
    let mut bad = b"RIFF\x24\x00\x00\x00JUNK".to_vec();
    bad.extend_from_slice(&[0; 8]);
    assert_eq!(decode_wav(&bad), Err(AudioError::NotWave));

    let mut header_only = encode_wav(&AudioBuffer::new(8000, 1, vec![]), 16).unwrap();
    header_only.truncate(44);
    let buf = AudioBuffer::new(8000, 1, vec![1]);
    let wav = encode_wav(&buf, 16).unwrap();
    // Chop the data chunk id so no data chunk remains.
    let mut no_data = wav[..36].to_vec();
    no_data.resize(36 + 4, 0); // 4 stray bytes, no complete chunk header
    assert_eq!(decode_wav(&no_data), Err(AudioError::MissingData));
    // Unsupported bit depth in fmt.
    let mut bad_bits = wav.clone();
    bad_bits[34] = 12;
    assert_eq!(decode_wav(&bad_bits), Err(AudioError::UnsupportedBits(12)));
    // Non-PCM format tag.
    let mut bad_fmt = wav.clone();
    bad_fmt[20] = 0x11; // IMA ADPCM tag
    assert_eq!(decode_wav(&bad_fmt), Err(AudioError::UnsupportedFormat(0x11)));
    // Truncated fmt chunk.
    let mut short_fmt = wav.clone();
    short_fmt[16..20].copy_from_slice(&4u32.to_le_bytes());
    assert_eq!(decode_wav(&short_fmt), Err(AudioError::BadChunk));
    assert_eq!(encode_wav(&buf, 12), Err(AudioError::UnsupportedBits(12)));
    assert_eq!(
        encode_wav(&AudioBuffer::new(8000, 3, vec![]), 16),
        Err(AudioError::UnsupportedChannels(3))
    );
}

// ---------------------------------------------------------------------------
// Resampling
// ---------------------------------------------------------------------------

#[test]
fn resample_length_rounding() {
    // 441 frames @ 44.1k -> 48k = exactly 480 frames.
    let mono = vec![100i16; 441];
    let out = resample_linear(&mono, 1, 44100, 48000);
    assert_eq!(out.len(), 480);
    assert!(out.iter().all(|&s| s == 100));

    // 100 frames @ 44.1k -> 22.05k = exactly 50 frames.
    let out = resample_linear(&mono[..100], 1, 44100, 22050);
    assert_eq!(out.len(), 50);

    // Stereo keeps two samples per frame: 100 frames -> 109 frames.
    let stereo = vec![1000i16; 200];
    let out = resample_linear(&stereo, 2, 44100, 48000);
    assert_eq!(out.len(), 2 * 109);
    // Identity rate is a pass-through.
    assert_eq!(resample_linear(&mono[..10], 1, 44100, 44100), mono[..10].to_vec());
    // Empty input stays empty.
    assert!(resample_linear(&[], 2, 44100, 48000).is_empty());
}

#[test]
fn resample_length_formula() {
    // Explicit length checks: round(in_frames * to / from).
    assert_eq!(resample_linear(&vec![0i16; 100], 1, 44100, 48000).len(), 109);
    assert_eq!(resample_linear(&vec![0i16; 200], 2, 44100, 48000).len(), 109 * 2);
    assert_eq!(resample_linear(&vec![0i16; 10], 1, 8000, 44100).len(), 55);
    assert_eq!(resample_linear(&vec![0i16; 55], 1, 44100, 8000).len(), 10);
    assert_eq!(resample_linear(&vec![0i16; 1], 1, 8000, 16000).len(), 2);
}

#[test]
fn resample_linear_interpolates() {
    // Upsampling a 2-sample ramp 0, 1000 at 2x rate gives 0, 500, 1000.
    let out = resample_linear(&[0, 1000], 1, 2, 4);
    assert_eq!(out.len(), 4);
    assert_eq!(out[0], 0);
    assert_eq!(out[1], 500);
    assert_eq!(out[2], 1000);
    assert_eq!(out[3], 1000); // clamped at the final sample
    // Downsampling picks every other sample.
    let down = resample_linear(&[0, 100, 200, 300], 1, 4, 2);
    assert_eq!(down, vec![0, 200]);
    // Interpolates each stereo channel independently.
    let st = resample_linear(&[0, 1000, 1000, 0], 2, 2, 4);
    assert_eq!(st.len(), 8);
    assert_eq!(&st[0..2], &[0, 1000]);
    assert_eq!(&st[2..4], &[500, 500]);
    assert_eq!(&st[4..6], &[1000, 0]);
}

#[test]
fn audio_buffer_resample_and_duration() {
    let buf = AudioBuffer::new(44100, 1, vec![7; 441]);
    let up = buf.resampled(48000);
    assert_eq!(up.sample_rate, 48000);
    assert_eq!(up.frames(), 480);
    assert_eq!(buf.duration_ms(), 10);
}

// ---------------------------------------------------------------------------
// Mixing, volume, pan
// ---------------------------------------------------------------------------

#[test]
fn channel_mix_mono_stereo() {
    assert_eq!(mix_channels(&[100, -100, 300, 500], 2, 1), vec![0, 400]);
    assert_eq!(mix_channels(&[100, 200], 1, 2), vec![100, 100, 200, 200]);
    assert_eq!(mix_channels(&[1, 2, 3, 4], 2, 2), vec![1, 2, 3, 4]);
    // Rounding on down-mix: (1 + 2) / 2 = 1.5 -> 2.
    assert_eq!(mix_channels(&[1, 2], 2, 1), vec![2]);
    // Stereo -> 3 channels: copy L/R and pad silence.
    assert_eq!(mix_channels(&[5, -5], 2, 3), vec![5, -5, 0]);

    let buf = AudioBuffer::new(8000, 2, vec![10, 20, 30, 40]);
    assert_eq!(buf.to_mono().samples, vec![15, 35]);
}

#[test]
fn volume_and_pan() {
    let mut s = vec![1000, -1000, 32767, -32768, 0];
    apply_volume(&mut s, 0.5);
    assert_eq!(s, vec![500, -500, 16384, -16384, 0]);
    apply_volume(&mut s, 10.0);
    assert_eq!(s, vec![5000, -5000, 32767, -32768, 0]);
    apply_volume(&mut s, -1.0);
    assert_eq!(s, vec![0, 0, 0, 0, 0]);
    apply_volume(&mut s, f32::NAN);
    assert_eq!(s, vec![0, 0, 0, 0, 0]);

    let mut p = vec![1000, 1000, 1000, 1000];
    apply_pan(&mut p, -1.0);
    assert_eq!(p, vec![1000, 0, 1000, 0]);
    apply_pan(&mut p, 0.5);
    assert_eq!(p, vec![500, 0, 500, 0]);
    apply_pan(&mut p, 0.0);
    assert_eq!(p, vec![500, 0, 500, 0]);
    let mut neutral = vec![1000, 1000];
    apply_pan(&mut neutral, 0.0);
    assert_eq!(neutral, vec![1000, 1000]);
    let mut p2 = vec![1000, 1000];
    apply_pan(&mut p2, 2.0); // clamped to full right
    assert_eq!(p2, vec![0, 1000]);
}

// ---------------------------------------------------------------------------
// Ring buffer
// ---------------------------------------------------------------------------

#[test]
fn ring_buffer_basic() {
    let mut rb = RingBuffer::new(4, 2);
    assert_eq!(rb.capacity_frames(), 4);
    assert!(rb.is_empty());
    // Overflow is rejected cleanly.
    let input: Vec<i16> = (0..12).collect(); // 6 frames
    assert_eq!(rb.push(&input), 4);
    assert!(rb.is_full());
    assert_eq!(rb.free_frames(), 0);
    // Partial frame input is ignored.
    assert_eq!(rb.push(&[99]), 0);
    let mut out = vec![0i16; 6]; // 3 frames
    assert_eq!(rb.pull(&mut out), 3);
    assert_eq!(out, vec![0, 1, 2, 3, 4, 5]);
    assert_eq!(rb.available_frames(), 1);
    let mut one = vec![0i16; 2];
    assert_eq!(rb.pull(&mut one), 1);
    assert_eq!(one, vec![6, 7]);
    assert!(rb.is_empty());
    assert_eq!(rb.pull(&mut one), 0);
}

#[test]
fn ring_buffer_wrap_preserves_order() {
    let mut rb = RingBuffer::new(4, 1);
    assert_eq!(rb.push(&[1, 2, 3]), 3);
    let mut out = vec![0i16; 2];
    assert_eq!(rb.pull(&mut out), 2);
    assert_eq!(out, vec![1, 2]);
    // Write pointer now wraps past the end of the backing storage.
    assert_eq!(rb.push(&[4, 5, 6, 7]), 3); // only 3 fit
    assert!(rb.is_full());
    let mut all = vec![0i16; 4];
    assert_eq!(rb.pull(&mut all), 4);
    assert_eq!(all, vec![3, 4, 5, 6]);
    // Interleaved stereo wrap.
    let mut st = RingBuffer::new(3, 2);
    assert_eq!(st.push(&[1, -1, 2, -2]), 2);
    let mut tmp = vec![0i16; 2];
    assert_eq!(st.pull(&mut tmp), 1);
    assert_eq!(st.push(&[3, -3, 4, -4]), 2);
    let mut out = vec![0i16; 6];
    assert_eq!(st.pull(&mut out), 3);
    assert_eq!(out, vec![2, -2, 3, -3, 4, -4]);
}

#[test]
fn ring_buffer_discard_and_clear() {
    let mut rb = RingBuffer::new(4, 1);
    rb.push(&[10, 20, 30, 40]);
    assert_eq!(rb.discard(2), 2);
    assert_eq!(rb.available_frames(), 2);
    let mut out = vec![0i16; 4];
    assert_eq!(rb.pull(&mut out), 2);
    assert_eq!(&out[..2], &[30, 40]);
    rb.push(&[1, 2]);
    rb.clear();
    assert!(rb.is_empty());
    assert_eq!(rb.pull(&mut out), 0);
}

// ---------------------------------------------------------------------------
// ADPCM
// ---------------------------------------------------------------------------

#[test]
fn ima_adpcm_nibble_vector() {
    let mut st = ImaState::new(0, 0);
    assert_eq!(st.decode(0x7), 11);
    assert_eq!(st.index, 8);
    assert_eq!(st.decode(0x7), 41);
    assert_eq!(st.index, 16);
    assert_eq!(st.decode(0x7), 104);
    assert_eq!(st.index, 24);
    assert_eq!(st.decode(0x0), 113);
    assert_eq!(st.index, 23);
    // High bits of the nibble argument are ignored.
    let mut st2 = ImaState::new(0, 0);
    assert_eq!(st2.decode(0xf7), 11);
    // Step index clamps at both ends.
    let mut hi = ImaState::new(0, 88);
    hi.decode(0x7);
    assert_eq!(hi.index, 88);
    let mut lo = ImaState::new(0, 0);
    lo.decode(0x0);
    assert_eq!(lo.index, 0);
    // Negative direction: step=7, nibble 0x8 -> diff = 7>>3 = 0, predictor stays 0.
    let mut neg = ImaState::new(1000, 0);
    assert_eq!(neg.decode(0x8), 1000);
    // Clamps to i16 range.
    let mut full = ImaState::new(32700, 60);
    assert_eq!(full.decode(0x7), 32767);
    let mut low = ImaState::new(-32700, 60);
    assert_eq!(low.decode(0xf), -32768);
}

#[test]
fn ima_adpcm_block_mono_vector() {
    // Header: predictor 0, index 0, reserved 0. Data nibbles: 7,7,7,0.
    let block = [0u8, 0, 0, 0, 0x77, 0x07];
    let out = ima_adpcm_decode(&block, 1).unwrap();
    assert_eq!(out, vec![0, 11, 41, 104, 113]);

    // A block with only a header yields the single initial sample.
    assert_eq!(ima_adpcm_decode(&[0x10, 0x00, 0, 0], 1).unwrap(), vec![16]);
    // Too short / bad channel count.
    assert_eq!(ima_adpcm_decode(&[0, 0], 1), Err(AudioError::TooShort));
    assert_eq!(ima_adpcm_decode(&[0; 12], 3), Err(AudioError::UnsupportedChannels(3)));
}

#[test]
fn ima_adpcm_block_stereo_vector() {
    // Two 4-byte headers: L starts at 0 index 0, R starts at 100 index 0.
    // 8 payload bytes: 4 left (nibbles 7,7,7,7,7,7,7,7), 4 right (all zero).
    let mut block = Vec::new();
    block.extend_from_slice(&[0, 0, 0, 0]); // L: pred 0, idx 0
    block.extend_from_slice(&[100, 0, 0, 0]); // R: pred 100, idx 0
    block.extend_from_slice(&[0x77; 4]);
    block.extend_from_slice(&[0x00; 4]);
    let out = ima_adpcm_decode(&block, 2).unwrap();
    // 1 header frame + 8 payload frames = 9 frames (18 samples).
    assert_eq!(out.len(), 18);
    assert_eq!(&out[0..2], &[0, 100]);

    // Left channel follows the same nibble-7 path as the mono vector.
    let left: Vec<i16> = out.chunks(2).map(|f| f[0]).collect();
    assert_eq!(&left[..4], &[0, 11, 41, 104]);
    // Compute the expected left values by driving ImaState directly.
    let mut st = ImaState::new(0, 0);
    let mut expect = vec![0i16];
    for _ in 0..8 {
        expect.push(st.decode(7));
    }
    assert_eq!(left, expect);
    // Right channel: nibble 0 from predictor 100, index 0: diff = 0, index
    // clamps at 0, so every sample stays 100.
    let right: Vec<i16> = out.chunks(2).map(|f| f[1]).collect();
    assert_eq!(right, vec![100; 9]);
}

#[test]
fn ms_adpcm_block_mono_vector() {
    // Header: predictor index 0 ([256, 0]), delta 16, sample1 1000, sample2 500.
    // Data byte 0x77 -> nibbles 7 then 7.
    let mut block = vec![0u8];
    block.extend_from_slice(&16i16.to_le_bytes());
    block.extend_from_slice(&1000i16.to_le_bytes());
    block.extend_from_slice(&500i16.to_le_bytes());
    block.push(0x77);
    let out = ms_adpcm_decode(&block, 1).unwrap();
    assert_eq!(out, vec![500, 1000, 1112, 1378]);

    // Zero nibbles leave the sample at sample1 with delta clamped to 16.
    let mut block0 = vec![0u8];
    block0.extend_from_slice(&4i16.to_le_bytes()); // delta below minimum
    block0.extend_from_slice(&1000i16.to_le_bytes());
    block0.extend_from_slice(&500i16.to_le_bytes());
    block0.push(0x00);
    assert_eq!(ms_adpcm_decode(&block0, 1).unwrap(), vec![500, 1000, 1000, 1000]);

    assert_eq!(ms_adpcm_decode(&[0; 3], 1), Err(AudioError::TooShort));
    assert_eq!(ms_adpcm_decode(&[0; 21], 4), Err(AudioError::UnsupportedChannels(4)));
}

#[test]
fn ms_adpcm_block_stereo_vector() {
    // predictors [0, 0], deltas [16, 16], sample1 [1000, -1000],
    // sample2 [500, -500]. One data byte 0x07: L nibble 0, R nibble 7.
    let mut block = vec![0u8, 0u8];
    block.extend_from_slice(&16i16.to_le_bytes());
    block.extend_from_slice(&16i16.to_le_bytes());
    block.extend_from_slice(&1000i16.to_le_bytes());
    block.extend_from_slice(&(-1000i16).to_le_bytes());
    block.extend_from_slice(&500i16.to_le_bytes());
    block.extend_from_slice(&(-500i16).to_le_bytes());
    block.push(0x07);
    let out = ms_adpcm_decode(&block, 2).unwrap();
    // Initial frame pair (sample2 L/R), then (sample1 L/R), then decoded pair.
    assert_eq!(out, vec![500, -500, 1000, -1000, 1000, -888]);
}

// ---------------------------------------------------------------------------
// Tone generator
// ---------------------------------------------------------------------------

#[test]
fn midi_frequencies() {
    assert!((midi_to_freq(69.0) - 440.0).abs() < 1e-3);
    assert!((midi_to_freq(60.0) - 261.6256).abs() < 1e-2);
    assert!((midi_to_freq(81.0) - 880.0).abs() < 1e-3);
    assert!((midi_to_freq(69.0 + 12.0) / midi_to_freq(69.0) - 2.0).abs() < 1e-5);
}

#[test]
fn tone_generator_shape() {
    let tone = synthesize_tone(69, 44100, 1000, 0.5);
    assert_eq!(tone.len(), 44100);
    assert_eq!(tone[0], 0);
    // Fade-out reaches silence at the final sample.
    assert!(tone[tone.len() - 1].abs() <= 2);
    let peak = tone.iter().map(|&s| s.abs()).max().unwrap();
    assert!(peak > 16000 && peak <= 16384, "peak was {peak}");
    // Count zero crossings in the steady-state middle region: ~880 per second
    // of a 440 Hz tone, scaled to 39000/44100 seconds.
    let mid = &tone[1000..40000];
    let crossings = mid
        .windows(2)
        .filter(|w| (w[0] > 0 && w[1] < 0) || (w[0] < 0 && w[1] > 0))
        .count();
    assert!((720..=840).contains(&crossings), "crossings={crossings}");
    // Zero duration yields no samples.
    assert!(synthesize_tone(69, 44100, 0, 0.5).is_empty());
}

#[test]
fn tone_generator_sequence_and_waveforms() {
    let seq = synthesize_sequence(&[(60, 100), (72, 200)], Waveform::Sine, 8000, 0.25);
    assert_eq!(seq.len(), 800 + 1600);
    let sq = synthesize_note(69, Waveform::Square, 8000, 100, 0.5);
    assert_eq!(sq.len(), 800);
    let sq_peak = sq.iter().map(|&s| s.abs()).max().unwrap();
    assert!(sq_peak > 16000);
    let tri = synthesize_note(69, Waveform::Triangle, 8000, 100, 0.5);
    let tri_peak = tri.iter().map(|&s| s.abs()).max().unwrap();
    assert!(tri_peak > 16000);
    // Unlike the square wave, the triangle sweeps intermediate amplitudes.
    let tri_levels = tri.iter().filter(|&&s| s.abs() > 1000).collect::<std::collections::BTreeSet<_>>().len();
    assert!(tri_levels > 100, "triangle had only {tri_levels} levels");
    let saw = synthesize_note(69, Waveform::Saw, 8000, 100, 0.5);
    assert_eq!(saw.len(), 800);
    assert!(saw.iter().any(|&s| s > 10000) && saw.iter().any(|&s| s < -10000));
    // Quiet gain scales linearly.
    let loud = synthesize_tone(69, 8000, 100, 0.5);
    let quiet = synthesize_tone(69, 8000, 100, 0.1);
    let lp = loud.iter().map(|&s| s.abs()).max().unwrap() as i32;
    let qp = quiet.iter().map(|&s| s.abs()).max().unwrap() as i32;
    assert!((lp - 5 * qp).abs() < 500);
}

// ---------------------------------------------------------------------------
// AudioTrack-style queue
// ---------------------------------------------------------------------------

#[test]
fn queue_basic_pull() {
    let mut q = AudioTrackQueue::new(48000, 2, 4);
    assert_eq!(q.state(), PlayState::Stopped);
    assert_eq!(q.channels(), 2);
    assert_eq!(q.sample_rate(), 48000);
    assert_eq!(q.capacity_frames(), 4);

    let frames: Vec<i16> = (0..8).collect(); // 4 stereo frames
    assert_eq!(q.write(&frames), 4);
    assert_eq!(q.available_frames(), 4);
    assert_eq!(q.write(&[99, 99]), 0); // full
    assert_eq!(q.frames_written(), 4);

    let mut out = vec![7i16; 8];
    assert_eq!(q.pull(&mut out), 0); // stopped -> silence
    assert_eq!(out, vec![0; 8]);
    assert_eq!(q.frames_pulled(), 0);

    q.play();
    assert_eq!(q.state(), PlayState::Playing);
    assert_eq!(q.pull(&mut out), 4);
    assert_eq!(out, frames);
    assert_eq!(q.frames_pulled(), 4);
    assert_eq!(q.underruns(), 0);
    assert!(q.available_frames() == 0);
}

#[test]
fn queue_underrun_pause_stop_flush() {
    let mut q = AudioTrackQueue::new(8000, 1, 8);
    q.play();
    assert_eq!(q.write(&[1, 2]), 2);
    let mut out = vec![0i16; 5];
    assert_eq!(q.pull(&mut out), 2);
    assert_eq!(out, vec![1, 2, 0, 0, 0]);
    assert_eq!(q.underruns(), 1);

    q.pause();
    assert_eq!(q.state(), PlayState::Paused);
    q.write(&[3, 4, 5]);
    assert_eq!(q.pull(&mut out), 0);
    assert_eq!(out, vec![0; 5]);
    assert_eq!(q.available_frames(), 3);
    assert_eq!(q.underruns(), 1); // pause is not an underrun

    q.play();
    assert_eq!(q.pull(&mut out), 3);
    assert_eq!(out, vec![3, 4, 5, 0, 0]);
    assert_eq!(q.underruns(), 2);

    // Flush drops queued frames but stays playing.
    q.write(&[9, 9]);
    q.flush();
    assert_eq!(q.state(), PlayState::Playing);
    assert_eq!(q.available_frames(), 0);
    // Stop clears the queue and mutes pull.
    q.write(&[8, 8]);
    q.stop();
    assert_eq!(q.state(), PlayState::Stopped);
    assert_eq!(q.available_frames(), 0);
    assert_eq!(q.pull(&mut out), 0);
    assert_eq!(out, vec![0; 5]);
}

#[test]
fn queue_wraps_and_resizes_pull_granularity() {
    let mut q = AudioTrackQueue::new(44100, 1, 4);
    q.play();
    assert_eq!(q.write(&[10, 20, 30]), 3);
    let mut small = vec![0i16; 2];
    assert_eq!(q.pull(&mut small), 2);
    assert_eq!(small, vec![10, 20]);
    // Ring write pointer wraps.
    assert_eq!(q.write(&[40, 50, 60, 70]), 3); // one frame still pending
    let mut big = vec![0i16; 4];
    assert_eq!(q.pull(&mut big), 4);
    assert_eq!(big, vec![30, 40, 50, 60]);
    // Non-frame-aligned output slices only process whole frames.
    let mut odd = vec![0i16; 5];
    q.write(&[100, 200]);
    assert_eq!(q.pull(&mut odd), 2);
    assert_eq!(odd, vec![100, 200, 0, 0, 0]);
    // Zero-length pull is a no-op.
    assert_eq!(q.pull(&mut []), 0);
}
