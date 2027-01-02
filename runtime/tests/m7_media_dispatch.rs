// SPDX-License-Identifier: GPL-3.0-or-later
//! M7 host media natives dispatch tests. `media_dispatch.rs` is included via
//! `#[path]` so `lib.rs` and `vm.rs` stay untouched; the small shim modules
//! mirror the crate paths the dispatch module imports.

mod media {
    pub use minidex_runtime::media::*;
}
mod storage {
    pub mod prefs {
        pub use minidex_runtime::storage::prefs::*;
    }
}
mod webview {
    pub use minidex_runtime::webview::*;
}

#[path = "../src/media_dispatch.rs"]
mod media_dispatch;

use media_dispatch::*;
use minidex_runtime::media::{
    AUDIO_FORMAT_PCM_16BIT, CHANNEL_OUT_MONO, CHANNEL_OUT_STEREO, MODE_STATIC, MODE_STREAM,
};

const PLAYER: &str = "android.media.MediaPlayer";
const TRACK: &str = "android.media.AudioTrack";
const WEBVIEW: &str = "android.webkit.WebView";
const PREFS: &str = "android.content.SharedPreferences";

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

fn wav_100ms() -> Vec<u8> {
    let samples: Vec<i16> = (0..800).map(|i| (i as i16) - 400).collect();
    build_wav(8000, 1, &samples)
}

fn temp_wav(tag: &str, bytes: &[u8]) -> std::path::PathBuf {
    let mut path = std::env::temp_dir();
    path.push(format!(
        "minidex_m7_media_dispatch_{}_{}.wav",
        std::process::id(),
        tag
    ));
    std::fs::write(&path, bytes).unwrap();
    path
}

fn int_values(vals: &[i32]) -> Vec<Value> {
    vals.iter().map(|v| Value::Int(*v)).collect()
}

// ---------------------------------------------------------------------------
// Prototype parsing / error paths
// ---------------------------------------------------------------------------

#[test]
fn prototype_parsing_accepts_dotted_descriptor_and_simple_names() {
    assert_eq!(Prototype::parse("android.media.MediaPlayer"), Some(Prototype::MediaPlayer));
    assert_eq!(Prototype::parse("Landroid/media/MediaPlayer;"), Some(Prototype::MediaPlayer));
    assert_eq!(Prototype::parse("MediaPlayer"), Some(Prototype::MediaPlayer));
    assert_eq!(Prototype::parse("android.media.AudioTrack"), Some(Prototype::AudioTrack));
    assert_eq!(Prototype::parse("Landroid/media/AudioTrack;"), Some(Prototype::AudioTrack));
    assert_eq!(Prototype::parse("android.webkit.WebView"), Some(Prototype::WebView));
    assert_eq!(Prototype::parse("Landroid/webkit/WebView;"), Some(Prototype::WebView));
    assert_eq!(
        Prototype::parse("android.content.SharedPreferences"),
        Some(Prototype::SharedPreferences)
    );
    assert_eq!(
        Prototype::parse("Landroid/content/SharedPreferences;"),
        Some(Prototype::SharedPreferences)
    );
    assert_eq!(Prototype::parse("android.media.Unknown"), None);
    assert_eq!(Prototype::parse(""), None);
}

#[test]
fn unknown_prototype_method_handle_and_bad_arguments() {
    let mut d = MediaDispatch::new();
    assert_eq!(
        d.dispatch("android.media.Nope", 0, "create", &[]),
        Err(DispatchError::UnknownPrototype("android.media.Nope".to_string()))
    );

    let player = d.create_player();
    assert_eq!(d.dispatch(PLAYER, player, "noSuchMethod", &[]).unwrap_err(), DispatchError::UnknownMethod {
        prototype: PLAYER,
        method: "noSuchMethod".to_string(),
    });
    assert_eq!(
        d.dispatch(PLAYER, 9999, "start", &[]).unwrap_err(),
        DispatchError::UnknownHandle {
            prototype: PLAYER,
            handle: 9999
        }
    );
    assert_eq!(
        d.dispatch(TRACK, player, "play", &[]).unwrap_err(),
        DispatchError::WrongHandleType {
            expected: TRACK,
            handle: player,
            actual: PLAYER
        }
    );
    assert_eq!(
        d.dispatch(TRACK, 4242, "play", &[]).unwrap_err(),
        DispatchError::UnknownHandle {
            prototype: TRACK,
            handle: 4242
        }
    );

    let prefs = d.create_prefs();
    let err = d.dispatch(PREFS, prefs, "getString", &[]).unwrap_err();
    assert!(matches!(err, DispatchError::BadArgument { .. }), "{err:?}");
    assert_eq!(err.java_exception(), "java.lang.IllegalArgumentException");
    assert_eq!(
        d.dispatch(PREFS, prefs, "putInt", &[Value::from("k"), Value::from("x")])
            .unwrap_err()
            .java_exception(),
        "java.lang.IllegalArgumentException"
    );
    assert_eq!(
        DispatchError::UnknownMethod { prototype: PLAYER, method: "x".into() }.java_exception(),
        "java.lang.NoSuchMethodError"
    );
    assert_eq!(DispatchError::Host("boom".into()).java_exception(), "java.lang.IllegalStateException");
}

#[test]
fn value_accessors_and_conversions() {
    assert_eq!(Value::from(true).as_bool(), Some(true));
    assert_eq!(Value::from(7).as_i32(), Some(7));
    assert_eq!(Value::from(7i64).as_i64(), Some(7));
    assert_eq!(Value::from(7).as_i64(), Some(7));
    assert_eq!(Value::from(1.5f32).as_f32(), Some(1.5));
    assert_eq!(Value::from("hi").as_str(), Some("hi"));
    assert_eq!(Value::from(vec![1u8, 2]).as_bytes(), Some(&[1u8, 2][..]));
    assert_eq!(Value::Void.type_name(), "void");
    assert!(Value::Void.is_void());
    assert!(Value::Null.is_null());
    assert_eq!(Value::Null.type_name(), "null");
}

// ---------------------------------------------------------------------------
// MediaPlayer
// ---------------------------------------------------------------------------

#[test]
fn mediaplayer_lifecycle_from_bytes_and_events() {
    let mut d = MediaDispatch::new();
    let handle = d.dispatch(PLAYER, 0, "new", &[]).unwrap().as_i32().unwrap();
    assert!(handle >= 1);
    assert_eq!(d.len(), 1);
    assert_eq!(
        d.dispatch(PLAYER, handle, "getState", &[]).unwrap(),
        Value::String("idle".into())
    );

    assert_eq!(
        d.dispatch(PLAYER, handle, "setDataSource", &[Value::Bytes(wav_100ms())]).unwrap(),
        Value::Void
    );
    assert_eq!(
        d.dispatch(PLAYER, handle, "getState", &[]).unwrap(),
        Value::String("initialized".into())
    );
    // getDuration / start are invalid before prepare.
    assert!(matches!(
        d.dispatch(PLAYER, handle, "getDuration", &[]).unwrap_err(),
        DispatchError::Host(_)
    ));
    assert!(matches!(
        d.dispatch(PLAYER, handle, "start", &[]).unwrap_err(),
        DispatchError::Host(_)
    ));

    d.dispatch(PLAYER, handle, "prepareAsync", &[]).unwrap();
    assert_eq!(d.dispatch(PLAYER, handle, "takePreparedEvent", &[]).unwrap(), Value::Bool(true));
    assert_eq!(d.dispatch(PLAYER, handle, "takePreparedEvent", &[]).unwrap(), Value::Bool(false));
    assert_eq!(d.dispatch(PLAYER, handle, "takeEvent", &[]).unwrap(), Value::Null);
    assert_eq!(d.dispatch(PLAYER, handle, "getDuration", &[]).unwrap(), Value::Int(100));
    assert_eq!(d.dispatch(PLAYER, handle, "getCurrentPosition", &[]).unwrap(), Value::Int(0));
    assert_eq!(d.dispatch(PLAYER, handle, "isPlaying", &[]).unwrap(), Value::Bool(false));
    assert_eq!(
        d.dispatch(PLAYER, handle, "getState", &[]).unwrap(),
        Value::String("prepared".into())
    );

    d.dispatch(PLAYER, handle, "start", &[]).unwrap();
    assert_eq!(d.dispatch(PLAYER, handle, "isPlaying", &[]).unwrap(), Value::Bool(true));
    assert_eq!(d.dispatch(PLAYER, handle, "getPosition", &[]).unwrap(), Value::Int(0));
    assert_eq!(
        d.dispatch(PLAYER, handle, "advancePlayback", &[Value::Int(40)]).unwrap(),
        Value::Int(40)
    );
    assert_eq!(d.dispatch(PLAYER, handle, "getCurrentPosition", &[]).unwrap(), Value::Int(40));

    d.dispatch(PLAYER, handle, "seekTo", &[Value::Int(80)]).unwrap();
    assert_eq!(d.dispatch(PLAYER, handle, "getCurrentPosition", &[]).unwrap(), Value::Int(80));

    d.dispatch(PLAYER, handle, "pause", &[]).unwrap();
    assert_eq!(d.dispatch(PLAYER, handle, "isPlaying", &[]).unwrap(), Value::Bool(false));
    assert_eq!(
        d.dispatch(PLAYER, handle, "getState", &[]).unwrap(),
        Value::String("paused".into())
    );

    // Resume, then advance to the end: completion event fires once.
    d.dispatch(PLAYER, handle, "start", &[]).unwrap();
    assert_eq!(
        d.dispatch(PLAYER, handle, "advancePlayback", &[Value::Int(1000)]).unwrap(),
        Value::Int(100)
    );
    assert_eq!(
        d.dispatch(PLAYER, handle, "getState", &[]).unwrap(),
        Value::String("playbackCompleted".into())
    );
    assert_eq!(d.dispatch(PLAYER, handle, "isPlaying", &[]).unwrap(), Value::Bool(false));
    assert_eq!(d.dispatch(PLAYER, handle, "takeEvent", &[]).unwrap(), Value::String("completion".into()));
    assert_eq!(d.dispatch(PLAYER, handle, "takeCompletionEvent", &[]).unwrap(), Value::Bool(false));

    // restart from PlaybackCompleted rewinds to zero.
    d.dispatch(PLAYER, handle, "start", &[]).unwrap();
    assert_eq!(d.dispatch(PLAYER, handle, "getPosition", &[]).unwrap(), Value::Int(0));

    d.dispatch(PLAYER, handle, "reset", &[]).unwrap();
    assert_eq!(
        d.dispatch(PLAYER, handle, "getState", &[]).unwrap(),
        Value::String("idle".into())
    );

    d.dispatch(PLAYER, handle, "release", &[]).unwrap();
    assert!(!d.contains(handle));
    assert_eq!(d.len(), 0);
    assert!(matches!(
        d.dispatch(PLAYER, handle, "getState", &[]).unwrap_err(),
        DispatchError::UnknownHandle { .. }
    ));
}

#[test]
fn mediaplayer_path_source_seek_completion_and_volume() {
    let mut d = MediaDispatch::new();
    let path = temp_wav("path", &wav_100ms());
    let path_str = path.to_string_lossy().into_owned();

    let handle = d.create_player();
    d.dispatch(PLAYER, handle, "setDataSource", &[Value::from(path_str.as_str())])
        .unwrap();
    d.dispatch(PLAYER, handle, "prepare", &[]).unwrap();
    assert_eq!(d.dispatch(PLAYER, handle, "getDuration", &[]).unwrap(), Value::Int(100));
    d.dispatch(PLAYER, handle, "setVolume", &[Value::Float(0.5), Value::Float(1.0)])
        .unwrap();
    let volume = d.player(handle).unwrap().volume();
    assert!((volume - 0.75).abs() < 1e-6, "volume was {volume}");
    assert!(matches!(
        d.dispatch(PLAYER, handle, "setVolume", &[Value::Float(0.5), Value::Float(2.0)])
            .unwrap_err(),
        DispatchError::BadArgument { .. }
    ));

    d.dispatch(PLAYER, handle, "start", &[]).unwrap();
    // Seeking to/past the end while started completes playback.
    d.dispatch(PLAYER, handle, "seekTo", &[Value::Long(5000)]).unwrap();
    assert_eq!(d.dispatch(PLAYER, handle, "getPosition", &[]).unwrap(), Value::Int(100));
    assert_eq!(d.dispatch(PLAYER, handle, "isPlaying", &[]).unwrap(), Value::Bool(false));
    assert_eq!(
        d.dispatch(PLAYER, handle, "takeCompletionEvent", &[]).unwrap(),
        Value::Bool(true)
    );

    d.dispatch(PLAYER, handle, "stop", &[]).unwrap();
    assert_eq!(
        d.dispatch(PLAYER, handle, "getState", &[]).unwrap(),
        Value::String("stopped".into())
    );
    assert_eq!(d.dispatch(PLAYER, handle, "getPosition", &[]).unwrap(), Value::Int(0));
    assert!(matches!(
        d.dispatch(PLAYER, handle, "seekTo", &[Value::Int(-1)]).unwrap_err(),
        DispatchError::BadArgument { .. }
    ));
    d.dispatch(PLAYER, handle, "release", &[]).unwrap();

    // Missing file and non-WAV data both surface host errors.
    let handle2 = d.create_player();
    assert!(matches!(
        d.dispatch(PLAYER, handle2, "setDataSource", &[Value::from("Z:/no/such/file.wav")])
            .unwrap_err(),
        DispatchError::Host(_)
    ));
    d.dispatch(PLAYER, handle2, "setDataSource", &[Value::Bytes(b"not a wav".to_vec())])
        .unwrap();
    assert!(matches!(
        d.dispatch(PLAYER, handle2, "prepare", &[]).unwrap_err(),
        DispatchError::Host(_)
    ));
    assert_eq!(
        d.dispatch(PLAYER, handle2, "getState", &[]).unwrap(),
        Value::String("error".into())
    );
    d.dispatch(PLAYER, handle2, "release", &[]).unwrap();

    // Descriptor prototype and snake_case method names also work.
    let handle3 = d
        .dispatch("Landroid/media/MediaPlayer;", 0, "create", &[])
        .unwrap()
        .as_i32()
        .unwrap();
    d.dispatch("Landroid/media/MediaPlayer;", handle3, "set_data_source", &[Value::Bytes(wav_100ms())])
        .unwrap();
    d.dispatch("Landroid/media/MediaPlayer;", handle3, "prepare_async", &[]).unwrap();
    assert_eq!(
        d.dispatch("Landroid/media/MediaPlayer;", handle3, "take_event", &[]).unwrap(),
        Value::String("prepared".into())
    );
    d.dispatch("Landroid/media/MediaPlayer;", handle3, "release", &[]).unwrap();

    let _ = std::fs::remove_file(&path);
}

// ---------------------------------------------------------------------------
// AudioTrack
// ---------------------------------------------------------------------------

#[test]
fn audiotrack_stream_roundtrip() {
    let mut d = MediaDispatch::new();
    let handle = d
        .dispatch(
            TRACK,
            0,
            "new",
            &int_values(&[44100, CHANNEL_OUT_STEREO, AUDIO_FORMAT_PCM_16BIT, MODE_STREAM, 4096]),
        )
        .unwrap()
        .as_i32()
        .unwrap();
    assert_eq!(d.dispatch(TRACK, handle, "getState", &[]).unwrap(), Value::String("stopped".into()));
    assert_eq!(d.dispatch(TRACK, handle, "getSampleRate", &[]).unwrap(), Value::Int(44100));
    assert_eq!(d.dispatch(TRACK, handle, "getChannelCount", &[]).unwrap(), Value::Int(2));

    // 8 bytes = 2 stereo frames.
    let data: Vec<u8> = (0..8u8).collect();
    assert_eq!(
        d.dispatch(TRACK, handle, "write", &[Value::Bytes(data.clone())]).unwrap(),
        Value::Int(8)
    );
    assert_eq!(d.dispatch(TRACK, handle, "getPlaybackHeadPosition", &[]).unwrap(), Value::Int(0));
    d.dispatch(TRACK, handle, "play", &[]).unwrap();
    assert_eq!(d.dispatch(TRACK, handle, "isPlaying", &[]).unwrap(), Value::Bool(true));
    assert_eq!(d.dispatch(TRACK, handle, "getState", &[]).unwrap(), Value::String("playing".into()));
    assert_eq!(
        d.dispatch(TRACK, handle, "advancePlayback", &[Value::Int(1)]).unwrap(),
        Value::Long(1)
    );
    assert_eq!(d.dispatch(TRACK, handle, "getPlaybackHeadPosition", &[]).unwrap(), Value::Int(1));
    assert_eq!(d.dispatch(TRACK, handle, "getFramesWritten", &[]).unwrap(), Value::Long(2));
    assert_eq!(d.dispatch(TRACK, handle, "getFramesRemaining", &[]).unwrap(), Value::Long(1));
    d.dispatch(TRACK, handle, "pause", &[]).unwrap();
    assert_eq!(d.dispatch(TRACK, handle, "getState", &[]).unwrap(), Value::String("paused".into()));
    d.dispatch(TRACK, handle, "stop", &[]).unwrap();
    assert_eq!(d.dispatch(TRACK, handle, "getState", &[]).unwrap(), Value::String("stopped".into()));
    assert!(matches!(
        d.dispatch(TRACK, handle, "advancePlayback", &[Value::Int(1)]).unwrap_err(),
        DispatchError::Host(_)
    ));

    d.dispatch(TRACK, handle, "flush", &[]).unwrap();
    assert_eq!(d.dispatch(TRACK, handle, "getFramesWritten", &[]).unwrap(), Value::Long(0));
    assert_eq!(d.dispatch(TRACK, handle, "getPlaybackHeadPosition", &[]).unwrap(), Value::Int(0));

    // Frame alignment and byte range validation.
    assert!(matches!(
        d.dispatch(TRACK, handle, "write", &[Value::Bytes(vec![1, 2, 3])]).unwrap_err(),
        DispatchError::Host(_)
    ));
    assert_eq!(
        d.dispatch(TRACK, handle, "write", &[Value::Bytes(data.clone()), Value::Int(0), Value::Int(4)])
            .unwrap(),
        Value::Int(4)
    );
    assert_eq!(
        d.dispatch(TRACK, handle, "write", &[Value::Bytes(data.clone()), Value::Int(4), Value::Int(4)])
            .unwrap(),
        Value::Int(4)
    );
    assert!(matches!(
        d.dispatch(TRACK, handle, "write", &[Value::Bytes(data.clone()), Value::Int(4), Value::Int(8)])
            .unwrap_err(),
        DispatchError::BadArgument { .. }
    ));
    assert!(matches!(
        d.dispatch(TRACK, handle, "write", &[]).unwrap_err(),
        DispatchError::BadArgument { .. }
    ));
    let _ = data;

    d.dispatch(TRACK, handle, "release", &[]).unwrap();
    assert!(!d.contains(handle));
    assert!(matches!(
        d.dispatch(TRACK, handle, "play", &[]).unwrap_err(),
        DispatchError::UnknownHandle { .. }
    ));
}

#[test]
fn audiotrack_static_constructor_and_validation() {
    let mut d = MediaDispatch::new();
    // 4-arg constructor defaults to MODE_STATIC: 8000 Hz mono PCM16, 16-byte buffer.
    let handle = d
        .dispatch(
            TRACK,
            0,
            "new",
            &int_values(&[8000, CHANNEL_OUT_MONO, AUDIO_FORMAT_PCM_16BIT, 16]),
        )
        .unwrap()
        .as_i32()
        .unwrap();
    assert_eq!(d.audio_track(handle).unwrap().mode(), minidex_runtime::media::AudioTrackMode::Static);

    assert!(matches!(
        d.dispatch(TRACK, handle, "play", &[]).unwrap_err(),
        DispatchError::Host(_)
    ));
    let sixteen = vec![0u8; 16];
    assert_eq!(
        d.dispatch(TRACK, handle, "write", &[Value::Bytes(sixteen.clone())]).unwrap(),
        Value::Int(16)
    );
    assert!(matches!(
        d.dispatch(TRACK, handle, "write", &[Value::Bytes(sixteen.clone())]).unwrap_err(),
        DispatchError::Host(_)
    ));
    assert!(matches!(
        d.dispatch(TRACK, handle, "flush", &[]).unwrap_err(),
        DispatchError::Host(_)
    ));
    d.dispatch(TRACK, handle, "play", &[]).unwrap();
    assert_eq!(d.dispatch(TRACK, handle, "isPlaying", &[]).unwrap(), Value::Bool(true));
    assert_eq!(
        d.dispatch(TRACK, handle, "advancePlayback", &[Value::Int(2)]).unwrap(),
        Value::Long(2)
    );
    // 16 bytes mono = 8 frames; advance to the end stops the static track.
    assert_eq!(
        d.dispatch(TRACK, handle, "advancePlayback", &[Value::Int(100)]).unwrap(),
        Value::Long(6)
    );
    assert_eq!(d.dispatch(TRACK, handle, "getState", &[]).unwrap(), Value::String("stopped".into()));
    assert_eq!(d.dispatch(TRACK, handle, "getDuration", &[]).unwrap(), Value::Long(1));
    d.dispatch(TRACK, handle, "release", &[]).unwrap();

    // 6-arg Android constructor: streamType, rate, mask, format, buffer, mode.
    let h6 = d
        .dispatch(
            TRACK,
            0,
            "new",
            &int_values(&[3, 44100, CHANNEL_OUT_STEREO, AUDIO_FORMAT_PCM_16BIT, 4096, MODE_STREAM]),
        )
        .unwrap();
    assert!(h6.as_i32().is_some());

    // Constructor validation.
    assert!(matches!(
        d.dispatch(
            TRACK,
            0,
            "new",
            &int_values(&[44100, CHANNEL_OUT_STEREO, 1, MODE_STREAM, 4096]),
        )
        .unwrap_err(),
        DispatchError::Host(_)
    ));
    assert!(matches!(
        d.dispatch(TRACK, 0, "new", &int_values(&[0, CHANNEL_OUT_STEREO, AUDIO_FORMAT_PCM_16BIT, MODE_STREAM, 4096]))
            .unwrap_err(),
        DispatchError::BadArgument { .. }
    ));
    assert!(matches!(
        d.dispatch(TRACK, 0, "new", &int_values(&[44100, CHANNEL_OUT_STEREO, AUDIO_FORMAT_PCM_16BIT, MODE_STREAM, -4]))
            .unwrap_err(),
        DispatchError::BadArgument { .. }
    ));
    assert!(matches!(
        d.dispatch(TRACK, 0, "new", &int_values(&[44100, 12])).unwrap_err(),
        DispatchError::BadArgument { .. }
    ));
    // MODE constants unchanged in the media crate.
    assert_eq!(MODE_STATIC, 0);
    assert_eq!(MODE_STREAM, 1);
}

// ---------------------------------------------------------------------------
// WebView
// ---------------------------------------------------------------------------

#[test]
fn webview_load_data_eval_render_and_navigation() {
    let mut d = MediaDispatch::new();
    let handle = d.dispatch(WEBVIEW, 0, "new", &[]).unwrap().as_i32().unwrap();
    assert_eq!(d.dispatch(WEBVIEW, handle, "getUrl", &[]).unwrap(), Value::String("about:blank".into()));

    let html = r#"<html><head><title>Hello</title></head><body>
<p id="p">Hi</p><a href="/x">link</a></body></html>"#;
    assert_eq!(
        d.dispatch(
            WEBVIEW,
            handle,
            "loadData",
            &[Value::from(html), Value::from("text/html"), Value::from("utf-8")],
        )
        .unwrap(),
        Value::Void
    );
    assert_eq!(d.dispatch(WEBVIEW, handle, "getTitle", &[]).unwrap(), Value::String("Hello".into()));
    assert_eq!(d.dispatch(WEBVIEW, handle, "getUrl", &[]).unwrap(), Value::String("about:blank".into()));
    assert_eq!(
        d.dispatch(WEBVIEW, handle, "evaluateJavascript", &[Value::from("document.title")]).unwrap(),
        Value::String("Hello".into())
    );
    assert_eq!(
        d.dispatch(WEBVIEW, handle, "evaluateJavascript", &[Value::from("document.links.length")]).unwrap(),
        Value::Int(1)
    );
    assert_eq!(
        d.dispatch(
            WEBVIEW,
            handle,
            "evaluateJavascript",
            &[Value::from("document.getElementById('p').textContent")],
        )
        .unwrap(),
        Value::String("Hi".into())
    );
    assert_eq!(
        d.dispatch(
            WEBVIEW,
            handle,
            "evaluateJavascript",
            &[Value::from("document.getElementById('p').textContent = 'Changed'")],
        )
        .unwrap(),
        Value::String("Changed".into())
    );
    assert_eq!(
        d.dispatch(
            WEBVIEW,
            handle,
            "evaluateJavascript",
            &[Value::from("document.getElementById('p').textContent")],
        )
        .unwrap(),
        Value::String("Changed".into())
    );
    assert_eq!(
        d.dispatch(
            WEBVIEW,
            handle,
            "evaluateJavascript",
            &[Value::from("document.getElementById('missing')")],
        )
        .unwrap(),
        Value::Null
    );

    let image = d
        .dispatch(WEBVIEW, handle, "renderImage", &[Value::Int(16), Value::Int(8)])
        .unwrap();
    let pixels = image.as_bytes().unwrap();
    assert_eq!(pixels.len(), 16 * 8 * 4);
    assert!(pixels.iter().any(|b| *b != 0), "rendered image is blank");
    assert_eq!(pixels[3], 255, "top-left pixel should be opaque");

    assert!(matches!(
        d.dispatch(WEBVIEW, handle, "renderImage", &[Value::Int(-1), Value::Int(8)]).unwrap_err(),
        DispatchError::BadArgument { .. }
    ));
    assert!(matches!(
        d.dispatch(WEBVIEW, handle, "loadUrl", &[]).unwrap_err(),
        DispatchError::BadArgument { .. }
    ));
    assert!(matches!(
        d.dispatch(WEBVIEW, handle, "loadUrl", &[Value::from("ftp://example.com/x")]).unwrap_err(),
        DispatchError::Host(_)
    ));
    assert!(matches!(
        d.dispatch(
            WEBVIEW,
            handle,
            "loadData",
            &[Value::from("@@@"), Value::from("text/html"), Value::from("base64")],
        )
        .unwrap_err(),
        DispatchError::Host(_)
    ));

    d.dispatch(WEBVIEW, handle, "loadUrl", &[Value::from("about:blank")]).unwrap();
    assert_eq!(d.dispatch(WEBVIEW, handle, "getUrl", &[]).unwrap(), Value::String("about:blank".into()));
    assert_eq!(d.dispatch(WEBVIEW, handle, "goBack", &[]).unwrap(), Value::Bool(true));
    assert_eq!(d.dispatch(WEBVIEW, handle, "getTitle", &[]).unwrap(), Value::String("Hello".into()));

    let text = d.dispatch(WEBVIEW, handle, "renderText", &[]).unwrap();
    assert!(text.as_str().unwrap().contains("Hi"), "text was {text:?}");

    d.dispatch(WEBVIEW, handle, "destroy", &[]).unwrap();
    assert!(!d.contains(handle));
    assert!(matches!(
        d.dispatch(WEBVIEW, handle, "getTitle", &[]).unwrap_err(),
        DispatchError::UnknownHandle { .. }
    ));
}

// ---------------------------------------------------------------------------
// SharedPreferences
// ---------------------------------------------------------------------------

#[test]
fn shared_preferences_typed_get_put_and_clear() {
    let mut d = MediaDispatch::new();
    let handle = d
        .dispatch("Landroid/content/SharedPreferences;", 0, "getSharedPreferences", &[])
        .unwrap()
        .as_i32()
        .unwrap();

    assert_eq!(
        d.dispatch(PREFS, handle, "putString", &[Value::from("name"), Value::from("minidex")]).unwrap(),
        Value::Bool(true)
    );
    d.dispatch(PREFS, handle, "putInt", &[Value::from("count"), Value::Int(42)]).unwrap();
    d.dispatch(PREFS, handle, "putLong", &[Value::from("big"), Value::Long(5_000_000_000)]).unwrap();
    d.dispatch(PREFS, handle, "putFloat", &[Value::from("pi"), Value::Float(3.5)]).unwrap();
    d.dispatch(PREFS, handle, "putBoolean", &[Value::from("flag"), Value::Bool(true)]).unwrap();

    assert_eq!(
        d.dispatch(PREFS, handle, "getString", &[Value::from("name")]).unwrap(),
        Value::String("minidex".into())
    );
    assert_eq!(
        d.dispatch(PREFS, handle, "getString", &[Value::from("missing"), Value::from("fallback")]).unwrap(),
        Value::String("fallback".into())
    );
    assert_eq!(
        d.dispatch(PREFS, handle, "getString", &[Value::from("missing")]).unwrap(),
        Value::String("".into())
    );
    assert_eq!(
        d.dispatch(PREFS, handle, "getInt", &[Value::from("count")]).unwrap(),
        Value::Int(42)
    );
    assert_eq!(
        d.dispatch(PREFS, handle, "getInt", &[Value::from("missing"), Value::Int(7)]).unwrap(),
        Value::Int(7)
    );
    // Wrong stored type falls back to the default like Android.
    assert_eq!(
        d.dispatch(PREFS, handle, "getInt", &[Value::from("name"), Value::Int(9)]).unwrap(),
        Value::Int(9)
    );
    assert_eq!(
        d.dispatch(PREFS, handle, "getLong", &[Value::from("big")]).unwrap(),
        Value::Long(5_000_000_000)
    );
    assert_eq!(
        d.dispatch(PREFS, handle, "getLong", &[Value::from("missing"), Value::Int(5)]).unwrap(),
        Value::Long(5)
    );
    assert_eq!(
        d.dispatch(PREFS, handle, "getFloat", &[Value::from("pi")]).unwrap(),
        Value::Float(3.5)
    );
    assert_eq!(
        d.dispatch(PREFS, handle, "getFloat", &[Value::from("missing"), Value::from(1.25f32)]).unwrap(),
        Value::Float(1.25)
    );
    assert_eq!(
        d.dispatch(PREFS, handle, "getBoolean", &[Value::from("flag")]).unwrap(),
        Value::Bool(true)
    );
    assert_eq!(
        d.dispatch(PREFS, handle, "getBoolean", &[Value::from("missing"), Value::Bool(true)]).unwrap(),
        Value::Bool(true)
    );

    assert_eq!(d.dispatch(PREFS, handle, "contains", &[Value::from("name")]).unwrap(), Value::Bool(true));
    assert_eq!(d.dispatch(PREFS, handle, "contains", &[Value::from("nope")]).unwrap(), Value::Bool(false));
    assert_eq!(d.dispatch(PREFS, handle, "size", &[]).unwrap(), Value::Int(5));
    let xml = d.dispatch(PREFS, handle, "getAll", &[]).unwrap();
    let xml = xml.as_str().unwrap();
    assert!(xml.contains("<map>"), "xml was {xml:?}");
    assert!(xml.contains("name=\"count\" value=\"42\""), "xml was {xml:?}");
    assert!(xml.contains("name=\"name\">minidex"), "xml was {xml:?}");

    assert_eq!(d.dispatch(PREFS, handle, "remove", &[Value::from("name")]).unwrap(), Value::Bool(true));
    assert_eq!(d.dispatch(PREFS, handle, "remove", &[Value::from("name")]).unwrap(), Value::Bool(false));
    assert_eq!(d.dispatch(PREFS, handle, "size", &[]).unwrap(), Value::Int(4));
    assert_eq!(d.dispatch(PREFS, handle, "commit", &[]).unwrap(), Value::Bool(true));
    assert_eq!(d.dispatch(PREFS, handle, "apply", &[]).unwrap(), Value::Bool(true));
    assert_eq!(d.dispatch(PREFS, handle, "clear", &[]).unwrap(), Value::Void);
    assert_eq!(d.dispatch(PREFS, handle, "size", &[]).unwrap(), Value::Int(0));

    assert!(matches!(
        d.dispatch(PREFS, handle, "putBoolean", &[Value::from("x"), Value::Int(1)]).unwrap_err(),
        DispatchError::BadArgument { .. }
    ));

    d.dispatch(PREFS, handle, "release", &[]).unwrap();
    assert!(!d.contains(handle));
    assert!(matches!(
        d.dispatch(PREFS, handle, "size", &[]).unwrap_err(),
        DispatchError::UnknownHandle { .. }
    ));
}

#[test]
fn multiple_handles_are_independent() {
    let mut d = MediaDispatch::new();
    let p1 = d.create_player();
    let p2 = d.create_player();
    let t1 = d.create_audio_track(8000, CHANNEL_OUT_MONO, AUDIO_FORMAT_PCM_16BIT, MODE_STREAM, 64)
        .unwrap();
    let w1 = d.create_webview();
    let s1 = d.create_prefs();
    assert_ne!(p1, p2);
    assert_ne!(p1, t1);
    assert_ne!(t1, w1);
    assert_ne!(w1, s1);
    assert_eq!(d.len(), 5);

    d.dispatch(PLAYER, p1, "setDataSource", &[Value::Bytes(wav_100ms())]).unwrap();
    d.dispatch(PLAYER, p1, "prepare", &[]).unwrap();
    assert_eq!(
        d.dispatch(PLAYER, p1, "getState", &[]).unwrap(),
        Value::String("prepared".into())
    );
    assert_eq!(
        d.dispatch(PLAYER, p2, "getState", &[]).unwrap(),
        Value::String("idle".into())
    );
    d.dispatch(PREFS, s1, "putString", &[Value::from("k"), Value::from("v")]).unwrap();
    assert_eq!(
        d.dispatch(PREFS, s1, "getString", &[Value::from("k"), Value::from("none")]).unwrap(),
        Value::String("v".into())
    );
    d.dispatch(TRACK, t1, "release", &[]).unwrap();
    assert_eq!(d.len(), 4);
    assert!(d.player(p1).is_some());
    assert!(d.webview(w1).is_some());
    assert!(d.prefs(s1).is_some());
}
