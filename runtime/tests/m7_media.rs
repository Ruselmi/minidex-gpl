// SPDX-License-Identifier: GPL-3.0-or-later
//! M7.1 media basics: WAV parsing/decoding, mixer, MediaPlayer lifecycle and
//! AudioTrack validation/playback through the public `media` module API.

use minidex_runtime::media::*;

fn build_wav(sample_rate: u32, channels: u16, samples: &[i16]) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let block_align = channels * 2;
    let byte_rate = sample_rate * block_align as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

#[test]
fn wav_parse_decode_mono_and_stereo() {
    let mono: Vec<i16> = (0..800).map(|i| (i as i16) - 400).collect();
    let bytes = build_wav(8000, 1, &mono);
    let info = parse_wav(&bytes).unwrap();
    assert_eq!(info.sample_rate, 8000);
    assert_eq!(info.channels, 1);
    assert_eq!(info.bits_per_sample, 16);
    assert_eq!(info.frame_count, 800);
    assert_eq!(info.block_align(), 2);
    assert_eq!(info.duration_ms(), 100);

    let (info2, samples) = decode_wav(&bytes).unwrap();
    assert_eq!(info2, info);
    assert_eq!(samples, mono);

    let decoder = WavDecoder::new(&bytes).unwrap();
    assert_eq!(decoder.info(), &info);
    assert_eq!(decoder.samples(), mono);
    assert_eq!(decoder.frames(100, 4).unwrap(), mono[100..104]);
    assert_eq!(decoder.sample_at(2, 0).unwrap(), mono[2]);
    assert!(decoder.frames(799, 2).is_err());
    assert!(decoder.sample_at(800, 0).is_err());

    let stereo: Vec<i16> = (0..441 * 2).map(|i| (i as i16) * 3 - 1000).collect();
    let sbytes = build_wav(44100, 2, &stereo);
    let sinfo = parse_wav(&sbytes).unwrap();
    assert_eq!(sinfo.channels, 2);
    assert_eq!(sinfo.block_align(), 4);
    assert_eq!(sinfo.frame_count, 441);
    assert_eq!(sinfo.duration_ms(), 10);
    let (_, ssamples) = decode_wav(&sbytes).unwrap();
    assert_eq!(ssamples, stereo);
    let sdec = WavDecoder::new(&sbytes).unwrap();
    assert_eq!(sdec.frames(1, 2).unwrap(), stereo[2..6]);
    assert_eq!(sdec.sample_at(3, 1).unwrap(), stereo[7]);
}

#[test]
fn wav_skips_unknown_padded_chunks() {
    let mono: Vec<i16> = vec![1, -1, 2, -2];
    let valid = build_wav(8000, 1, &mono);
    let mut with_list = Vec::new();
    with_list.extend_from_slice(&valid[..36]);
    with_list.extend_from_slice(b"LIST");
    with_list.extend_from_slice(&3u32.to_le_bytes());
    with_list.extend_from_slice(&[9, 8, 7, 0]);
    with_list.extend_from_slice(&valid[36..]);
    let info = parse_wav(&with_list).unwrap();
    assert_eq!(info.frame_count, 4);
    let (_, samples) = decode_wav(&with_list).unwrap();
    assert_eq!(samples, mono);
}

#[test]
fn wav_rejects_invalid_formats() {
    assert!(parse_wav(b"not a wav").is_err());
    assert!(parse_wav(b"RIFX\0\0\0\0WAVE").is_err());

    let valid = build_wav(8000, 1, &[0, 1, 2, 3]);
    let mut bad_form = valid.clone();
    bad_form[8..12].copy_from_slice(b"AVI ");
    assert!(parse_wav(&bad_form).is_err());

    let mut bad_bits = valid.clone();
    bad_bits[34..36].copy_from_slice(&8u16.to_le_bytes());
    assert!(parse_wav(&bad_bits).is_err());

    let mut bad_format = valid.clone();
    bad_format[20..22].copy_from_slice(&3u16.to_le_bytes());
    assert!(parse_wav(&bad_format).is_err());

    let mut bad_channels = valid.clone();
    bad_channels[22..24].copy_from_slice(&3u16.to_le_bytes());
    bad_channels[32..34].copy_from_slice(&6u16.to_le_bytes());
    assert!(parse_wav(&bad_channels).is_err());

    let mut bad_rate = valid.clone();
    bad_rate[24..28].copy_from_slice(&0u32.to_le_bytes());
    assert!(parse_wav(&bad_rate).is_err());

    let mut bad_rate_high = valid.clone();
    bad_rate_high[24..28].copy_from_slice(&500_000u32.to_le_bytes());
    assert!(parse_wav(&bad_rate_high).is_err());

    let mut bad_align = valid.clone();
    bad_align[32..34].copy_from_slice(&4u16.to_le_bytes());
    assert!(parse_wav(&bad_align).is_err());

    let no_data = valid[..36].to_vec();
    assert!(parse_wav(&no_data).is_err());

    let mut truncated = valid.clone();
    let data_size = (truncated.len() - 44) as u32;
    truncated[40..44].copy_from_slice(&(data_size + 100).to_le_bytes());
    assert!(parse_wav(&truncated).is_err());

    let mut short = valid.clone();
    short.truncate(10);
    assert!(parse_wav(&short).is_err());

    assert!(decode_wav(&valid).is_ok());
}

#[test]
fn wav_resample_volume_and_mixer() {
    let mono = vec![30000i16; 800];
    let bytes = build_wav(8000, 1, &mono);

    let up = resample_pcm(&mono, 1, 8000, 16000).unwrap();
    assert_eq!(up.len(), 1600);
    assert!(up.iter().all(|&s| (s - 30000).abs() <= 1));

    let down = resample_pcm(&mono, 1, 8000, 4000).unwrap();
    assert_eq!(down.len(), 400);
    assert!(down.iter().all(|&s| (s - 30000).abs() <= 1));

    assert!(resample_pcm(&mono, 3, 8000, 16000).is_err());
    assert!(resample_pcm(&mono, 1, 0, 16000).is_err());

    let quiet = apply_volume(&[30000, -30000, 100], 0.5).unwrap();
    assert_eq!(quiet, vec![15000, -15000, 50]);
    assert!(apply_volume(&[0], -0.1).is_err());
    assert!(apply_volume(&[0], f32::NAN).is_err());

    let mut mixer = MixerBuffer::new(16000, 2).unwrap();
    let frames = mixer.mix_wav(&bytes, 1.0).unwrap();
    assert_eq!(frames, 1600);
    assert_eq!(mixer.frame_count(), 1600);
    assert_eq!(mixer.duration_ms(), 100);
    assert_eq!(&mixer.samples()[0..4], &[30000, 30000, 30000, 30000]);

    mixer.mix_wav(&bytes, 1.0).unwrap();
    assert_eq!(&mixer.samples()[0..2], &[32767, 32767]);
    mixer.clear();
    assert_eq!(mixer.frame_count(), 0);

    let mut mix2 = MixerBuffer::new(8000, 1).unwrap();
    assert_eq!(mix2.mix_wav_at(&bytes, 0.5, 10).unwrap(), 800);
    assert_eq!(mix2.frame_count(), 810);
    assert_eq!(mix2.samples()[0], 0);
    assert_eq!(mix2.samples()[10], 15000);
    assert_eq!(mix2.samples()[809], 15000);

    // stereo source downmixed to mono
    let stereo = build_wav(8000, 2, &[1000, 3000, -1000, -3000, 100, 200]);
    let mut mono_mix = MixerBuffer::new(8000, 1).unwrap();
    assert_eq!(mono_mix.mix_wav(&stereo, 1.0).unwrap(), 3);
    assert_eq!(mono_mix.samples(), &[2000, -2000, 150]);

    assert!(MixerBuffer::new(0, 1).is_err());
    assert!(MixerBuffer::new(8000, 3).is_err());
    assert!(mixer.mix_wav(&bytes, -1.0).is_err());
}

#[test]
fn media_player_lifecycle_seek_and_events() {
    let pcm: Vec<i16> = (0..4410).map(|i| ((i % 100) as i16 - 50) * 100).collect();
    let wav = build_wav(44100, 1, &pcm);
    let mut p = MediaPlayer::new();
    assert_eq!(p.state(), MediaPlayerState::Idle);
    assert!(!p.is_playing());
    assert!(p.get_duration().is_err());
    assert!(p.get_current_position().is_err());
    assert!(p.start().is_err());
    assert!(p.prepare().is_err());

    p.set_data_source(wav.clone()).unwrap();
    assert_eq!(p.state(), MediaPlayerState::Initialized);
    assert!(p.get_duration().is_err());
    assert!(p.start().is_err());
    assert!(p.seek_to(10).is_err());
    assert!(p.set_data_source(wav.clone()).is_err());

    p.prepare().unwrap();
    assert_eq!(p.state(), MediaPlayerState::Prepared);
    assert_eq!(p.get_duration().unwrap(), 100);
    assert_eq!(p.get_current_position().unwrap(), 0);
    assert!(!p.is_playing());
    assert!(p.pause().is_err());

    p.start().unwrap();
    assert!(p.is_playing());
    assert_eq!(p.advance_playback(30).unwrap(), 30);
    assert_eq!(p.get_current_position().unwrap(), 30);

    p.seek_to(50).unwrap();
    assert_eq!(p.get_current_position().unwrap(), 50);
    p.pause().unwrap();
    assert_eq!(p.state(), MediaPlayerState::Paused);
    assert!(!p.is_playing());
    assert!(p.advance_playback(10).is_err());
    assert!(p.pause().is_err());

    p.start().unwrap();
    assert_eq!(p.get_current_position().unwrap(), 50);
    assert_eq!(p.advance_playback(60).unwrap(), 100);
    assert_eq!(p.state(), MediaPlayerState::PlaybackCompleted);
    assert!(p.take_completion_event());
    assert!(!p.take_completion_event());
    assert_eq!(p.get_duration().unwrap(), 100);

    p.start().unwrap();
    assert_eq!(p.get_current_position().unwrap(), 0);
    p.seek_to(10_000).unwrap();
    assert_eq!(p.get_current_position().unwrap(), 100);
    assert_eq!(p.state(), MediaPlayerState::PlaybackCompleted);
    assert!(p.take_completion_event());

    p.stop().unwrap();
    assert_eq!(p.state(), MediaPlayerState::Stopped);
    assert_eq!(p.get_current_position().unwrap(), 0);
    assert!(p.seek_to(10).is_err());
    assert!(p.start().is_err());

    p.prepare().unwrap();
    assert_eq!(p.state(), MediaPlayerState::Prepared);
    assert_eq!(p.get_duration().unwrap(), 100);

    p.reset().unwrap();
    assert_eq!(p.state(), MediaPlayerState::Idle);
    assert!(p.get_duration().is_err());
    assert!(p.wav_info().is_none());
    assert!(p.samples().is_empty());

    p.release().unwrap();
    assert_eq!(p.state(), MediaPlayerState::Released);
    assert!(p.set_data_source(vec![1, 2, 3]).is_err());
    assert!(p.reset().is_err());
    assert!(p.start().is_err());
}

#[test]
fn media_player_prepare_errors_async_and_mixing() {
    let mut p = MediaPlayer::new();
    p.set_data_source(b"RIFFxxxx".to_vec()).unwrap();
    let err = p.prepare().unwrap_err();
    assert!(!err.is_empty());
    assert_eq!(p.state(), MediaPlayerState::Error);
    assert_eq!(p.last_error(), Some(err.as_str()));
    assert!(p.get_duration().is_err());

    // setDataSource is allowed from Error.
    let wav = build_wav(8000, 1, &vec![1000i16; 800]);
    p.set_data_source(wav).unwrap();
    assert_eq!(p.state(), MediaPlayerState::Initialized);
    p.prepare_async().unwrap();
    assert_eq!(p.state(), MediaPlayerState::Prepared);
    assert!(p.take_prepared_event());
    assert!(!p.take_prepared_event());
    assert!(p.prepare().is_err());
    assert!(p.prepare_async().is_err());

    assert!(p.set_volume(1.5).is_err());
    assert!(p.set_volume(-0.1).is_err());
    p.set_volume(0.5).unwrap();

    let mut mixer = MixerBuffer::new(8000, 1).unwrap();
    assert_eq!(p.mix_into(&mut mixer).unwrap(), 800);
    assert!(mixer.samples().iter().all(|&s| s == 500));

    // Mixing into a resampled stereo mixer.
    let mut mixer2 = MixerBuffer::new(16000, 2).unwrap();
    assert_eq!(p.mix_into(&mut mixer2).unwrap(), 1600);
    assert_eq!(&mixer2.samples()[0..2], &[500, 500]);
}

#[test]
fn audio_track_rejects_invalid_params() {
    let ok = AudioTrack::new(
        48000,
        CHANNEL_OUT_STEREO,
        AUDIO_FORMAT_PCM_16BIT,
        MODE_STREAM,
        4096,
    );
    assert!(ok.is_ok());
    assert!(AudioTrack::new(8000, CHANNEL_OUT_MONO, AUDIO_FORMAT_PCM_16BIT, MODE_STREAM, 0).is_err());
    // Mono frame size is 2 bytes: an odd buffer size is rejected.
    assert!(AudioTrack::new(8000, CHANNEL_OUT_MONO, AUDIO_FORMAT_PCM_16BIT, MODE_STREAM, 3).is_err());
    assert!(AudioTrack::new(8000, CHANNEL_OUT_MONO, AUDIO_FORMAT_DEFAULT, MODE_STREAM, 1024).is_err());
    assert!(AudioTrack::new(8000, CHANNEL_OUT_MONO, AUDIO_FORMAT_INVALID, MODE_STREAM, 1024).is_err());
    assert!(AudioTrack::new(8000, 0x3, AUDIO_FORMAT_PCM_16BIT, MODE_STREAM, 1024).is_err());
    assert!(AudioTrack::new(8000, 0, AUDIO_FORMAT_PCM_16BIT, MODE_STREAM, 1024).is_err());
    assert!(AudioTrack::new(0, CHANNEL_OUT_MONO, AUDIO_FORMAT_PCM_16BIT, MODE_STREAM, 1024).is_err());
    assert!(AudioTrack::new(3_999, CHANNEL_OUT_MONO, AUDIO_FORMAT_PCM_16BIT, MODE_STREAM, 1024).is_err());
    assert!(AudioTrack::new(192_001, CHANNEL_OUT_MONO, AUDIO_FORMAT_PCM_16BIT, MODE_STREAM, 1024).is_err());
    assert!(AudioTrack::new(8000, CHANNEL_OUT_MONO, AUDIO_FORMAT_PCM_16BIT, 2, 1024).is_err());
}

#[test]
fn audio_track_stream_playback_and_flush() {
    let mut t = AudioTrack::new(
        8000,
        CHANNEL_OUT_MONO,
        AUDIO_FORMAT_PCM_16BIT,
        MODE_STREAM,
        4096,
    )
    .unwrap();
    assert_eq!(t.state(), AudioTrackPlayState::Stopped);
    assert_eq!(t.frame_size(), 2);
    assert_eq!(t.mode(), AudioTrackMode::Stream);
    assert_eq!(t.sample_rate(), 8000);
    assert_eq!(t.channel_count(), 1);
    assert_eq!(t.get_playback_head_position().unwrap(), 0);

    t.play().unwrap();
    assert!(t.is_playing());
    let data: Vec<i16> = (0..800).map(|i| (i as i16) * 10).collect();
    assert_eq!(t.write_samples(&data).unwrap(), 800);
    assert_eq!(t.frames_written(), 800);
    assert_eq!(t.buffered_frames(), 800);
    assert_eq!(t.duration_ms(), 100);
    assert_eq!(t.advance_playback(300).unwrap(), 300);
    assert_eq!(t.get_playback_head_position().unwrap(), 300);
    assert_eq!(t.frames_remaining(), 500);

    t.pause().unwrap();
    assert_eq!(t.state(), AudioTrackPlayState::Paused);
    assert!(t.advance_playback(10).is_err());
    t.pause().unwrap();
    t.play().unwrap();
    assert_eq!(t.advance_playback(1000).unwrap(), 500);
    assert_eq!(t.get_playback_head_position_64(), 800);
    assert_eq!(t.frames_remaining(), 0);
    assert!(t.is_playing());

    // Misaligned byte writes are rejected.
    assert!(t.write(&[1, 2, 3]).is_err());
    assert_eq!(t.write(&[1, 2, 3, 4]).unwrap(), 4);
    assert_eq!(t.frames_written(), 802);

    t.flush().unwrap();
    assert_eq!(t.frames_written(), 0);
    assert_eq!(t.get_playback_head_position().unwrap(), 0);
    assert!(t.is_playing());

    t.stop().unwrap();
    assert_eq!(t.state(), AudioTrackPlayState::Stopped);
    assert!(t.pause().is_err());
    assert!(t.advance_playback(1).is_err());

    t.release().unwrap();
    assert!(t.is_released());
    assert!(t.play().is_err());
    assert!(t.write(&[0, 0]).is_err());
    assert!(t.flush().is_err());
    assert!(t.get_playback_head_position().is_err());
}

#[test]
fn audio_track_static_mode_and_validation() {
    let mut t = AudioTrack::new(
        44100,
        CHANNEL_OUT_STEREO,
        AUDIO_FORMAT_PCM_16BIT,
        MODE_STATIC,
        16,
    )
    .unwrap();
    assert_eq!(t.mode(), AudioTrackMode::Static);
    assert_eq!(t.frame_size(), 4);
    assert_eq!(t.buffer_size_bytes(), 16);

    assert!(t.play().is_err());
    assert!(t.write_samples(&[1, 2, 3]).is_err());
    assert!(!t.is_playing());
    assert_eq!(t.write_samples(&[0, 1, 2, 3, 4, 5, 6, 7]).unwrap(), 4);
    assert_eq!(t.frames_written(), 4);
    // Static capacity is enforced.
    assert!(t.write_samples(&[0, 0]).is_err());
    assert!(t.write(&[0, 0, 0, 0]).is_err());
    assert!(t.flush().is_err());

    t.play().unwrap();
    assert_eq!(t.advance_playback(2).unwrap(), 2);
    assert_eq!(t.get_playback_head_position().unwrap(), 2);
    t.pause().unwrap();
    assert_eq!(t.state(), AudioTrackPlayState::Paused);
    t.play().unwrap();
    assert_eq!(t.advance_playback(10).unwrap(), 2);
    assert_eq!(t.state(), AudioTrackPlayState::Stopped);
    assert_eq!(t.get_playback_head_position().unwrap(), 4);
    assert!(!t.is_playing());

    // Replay from the beginning.
    t.play().unwrap();
    assert_eq!(t.get_playback_head_position().unwrap(), 0);
    assert_eq!(t.advance_playback(1).unwrap(), 1);
    assert_eq!(t.get_playback_head_position().unwrap(), 1);
    t.stop().unwrap();
    assert_eq!(t.state(), AudioTrackPlayState::Stopped);
    assert_eq!(t.get_playback_head_position().unwrap(), 0);
}

#[test]
fn audio_track_writes_wav_and_mixer_frames() {
    let mono = vec![2000i16; 800];
    let wav = build_wav(8000, 1, &mono);

    let mut t = AudioTrack::new(
        16000,
        CHANNEL_OUT_STEREO,
        AUDIO_FORMAT_PCM_16BIT,
        MODE_STREAM,
        4096,
    )
    .unwrap();
    assert_eq!(t.write_wav(&wav, 0.5).unwrap(), 1600);
    assert_eq!(t.frames_written(), 1600);
    assert_eq!(t.duration_ms(), 100);
    assert_eq!(t.get_playback_head_position_64(), 0);
    t.play().unwrap();
    assert_eq!(t.advance_playback(1600).unwrap(), 1600);
    assert_eq!(t.get_playback_head_position_64(), 1600);

    let mut mixer = MixerBuffer::new(16000, 2).unwrap();
    mixer.mix_wav(&wav, 1.0).unwrap();
    let mut t2 = AudioTrack::new(
        16000,
        CHANNEL_OUT_STEREO,
        AUDIO_FORMAT_PCM_16BIT,
        MODE_STATIC,
        1600 * 4,
    )
    .unwrap();
    assert_eq!(t2.write_mixer(&mixer, 1.0).unwrap(), 1600);
    assert_eq!(t2.frames_written(), 1600);
    assert_eq!(t2.duration_ms(), 100);

    // Invalid WAV is rejected without writing.
    let mut t3 = AudioTrack::new(
        8000,
        CHANNEL_OUT_MONO,
        AUDIO_FORMAT_PCM_16BIT,
        MODE_STREAM,
        1024,
    )
    .unwrap();
    assert!(t3.write_wav(b"not a wav", 1.0).is_err());
    assert_eq!(t3.frames_written(), 0);
    assert!(t3.write_wav(&wav, -1.0).is_err());
}

#[test]
fn metadata_and_registries() {
    let wav = build_wav(22050, 1, &vec![0i16; 2205]);
    let meta = MediaMetadata::from_wav(&wav).unwrap();
    assert_eq!(meta.duration_ms, Some(100));
    let meta = meta
        .with_title("Tone")
        .with_artist("Unit")
        .with_album("Tests")
        .with_album_artist("Unit")
        .with_composer("Nobody")
        .with_track_number(3)
        .with_year(2027);
    assert_eq!(meta.title.as_deref(), Some("Tone"));
    assert_eq!(meta.artist.as_deref(), Some("Unit"));
    assert_eq!(meta.album.as_deref(), Some("Tests"));
    assert_eq!(meta.album_artist.as_deref(), Some("Unit"));
    assert_eq!(meta.composer.as_deref(), Some("Nobody"));
    assert_eq!(meta.track_number, Some(3));
    assert_eq!(meta.year, Some(2027));
    assert!(MediaMetadata::from_wav(b"bad").is_err());
    assert_eq!(MediaMetadata::new(), MediaMetadata::default());

    let id = create_media_player();
    with_media_player(id, |p| p.set_data_source(wav.clone())).unwrap();
    with_media_player(id, |p| p.prepare()).unwrap();
    assert_eq!(
        with_media_player(id, |p| {
            p.start()?;
            p.advance_playback(25)
        })
        .unwrap(),
        25
    );
    assert_eq!(
        with_media_player(id, |p| p.get_current_position()).unwrap(),
        25
    );
    release_media_player(id).unwrap();
    assert!(with_media_player(id, |p| Ok(p.is_playing())).is_err());
    assert!(release_media_player(id).is_err());

    assert!(create_audio_track(
        0,
        CHANNEL_OUT_MONO,
        AUDIO_FORMAT_PCM_16BIT,
        MODE_STREAM,
        1024
    )
    .is_err());
    let tid = create_audio_track(
        8000,
        CHANNEL_OUT_MONO,
        AUDIO_FORMAT_PCM_16BIT,
        MODE_STREAM,
        1024,
    )
    .unwrap();
    with_audio_track(tid, |t| {
        t.play()?;
        t.write_samples(&[1, 2, 3, 4])?;
        Ok(())
    })
    .unwrap();
    assert_eq!(
        with_audio_track(tid, |t| {
            t.advance_playback(2)?;
            t.get_playback_head_position()
        })
        .unwrap(),
        2
    );
    release_audio_track(tid).unwrap();
    assert!(with_audio_track(tid, |t| Ok(t.is_playing())).is_err());
    assert!(release_audio_track(tid).is_err());
}
