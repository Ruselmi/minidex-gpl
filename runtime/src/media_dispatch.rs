// SPDX-License-Identifier: GPL-3.0-or-later
//! M7 host media natives dispatch facade.
//!
//! A handle-based bridge between VM native hooks and the host-backed media
//! models in [`crate::media`], [`crate::webview`] and the SharedPreferences
//! store in [`crate::storage::prefs`]. Java objects are represented by an
//! integer handle; the VM stores that handle in the object's native field and
//! forwards every native method through [`MediaDispatch::dispatch`], which
//! takes a (Java) prototype string, the receiver handle, the method name and
//! already-unboxed argument values.
//!
//! The module is standalone: it can be compiled from source by an integration
//! test with `#[path = "../src/media_dispatch.rs"] mod media_dispatch;` (the
//! test crate provides `crate::media`, `crate::webview` and `crate::storage`
//! re-export shims), and it is ready to be registered in `lib.rs` as
//! `pub mod media_dispatch;` without touching the VM.
//!
//! See `notes/m7-media-dispatch.md` for the VM mapping table.

#![allow(dead_code)]

use std::collections::HashMap;
use std::fmt;

use crate::media::{
    AudioTrack, AudioTrackPlayState, MediaPlayer, MediaPlayerState, MODE_STATIC,
};
use crate::storage::prefs::SharedPreferences;
use crate::webview::{JsValue, WebView, WebViewError};

/// Canonical dotted prototype names accepted by [`MediaDispatch::dispatch`].
pub const PROTO_MEDIA_PLAYER: &str = "android.media.MediaPlayer";
pub const PROTO_AUDIO_TRACK: &str = "android.media.AudioTrack";
pub const PROTO_WEB_VIEW: &str = "android.webkit.WebView";
pub const PROTO_SHARED_PREFS: &str = "android.content.SharedPreferences";

/// Java-style value crossing the dispatch boundary.
///
/// `Void` is returned by methods that produce no value (`void` in Java);
/// `Null` is a reference value that is absent (e.g. no pending event).
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Void,
    Null,
    Bool(bool),
    Int(i32),
    Long(i64),
    Float(f32),
    String(String),
    Bytes(Vec<u8>),
}

impl Value {
    pub fn type_name(&self) -> &'static str {
        match self {
            Value::Void => "void",
            Value::Null => "null",
            Value::Bool(_) => "boolean",
            Value::Int(_) => "int",
            Value::Long(_) => "long",
            Value::Float(_) => "float",
            Value::String(_) => "string",
            Value::Bytes(_) => "byte[]",
        }
    }

    pub fn is_void(&self) -> bool {
        matches!(self, Value::Void)
    }

    pub fn is_null(&self) -> bool {
        matches!(self, Value::Null)
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn as_i32(&self) -> Option<i32> {
        match self {
            Value::Int(v) => Some(*v),
            _ => None,
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Value::Long(v) => Some(*v),
            Value::Int(v) => Some(*v as i64),
            _ => None,
        }
    }

    pub fn as_f32(&self) -> Option<f32> {
        match self {
            Value::Float(v) => Some(*v),
            Value::Int(v) => Some(*v as f32),
            Value::Long(v) => Some(*v as f32),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::String(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn as_bytes(&self) -> Option<&[u8]> {
        match self {
            Value::Bytes(b) => Some(b.as_slice()),
            _ => None,
        }
    }
}

impl From<bool> for Value {
    fn from(v: bool) -> Self {
        Value::Bool(v)
    }
}

impl From<i32> for Value {
    fn from(v: i32) -> Self {
        Value::Int(v)
    }
}

impl From<i64> for Value {
    fn from(v: i64) -> Self {
        Value::Long(v)
    }
}

impl From<f32> for Value {
    fn from(v: f32) -> Self {
        Value::Float(v)
    }
}

impl From<String> for Value {
    fn from(v: String) -> Self {
        Value::String(v)
    }
}

impl From<&str> for Value {
    fn from(v: &str) -> Self {
        Value::String(v.to_string())
    }
}

impl From<Vec<u8>> for Value {
    fn from(v: Vec<u8>) -> Self {
        Value::Bytes(v)
    }
}

impl From<&[u8]> for Value {
    fn from(v: &[u8]) -> Self {
        Value::Bytes(v.to_vec())
    }
}

/// Error returned by [`MediaDispatch::dispatch`].
#[derive(Clone, Debug, PartialEq)]
pub enum DispatchError {
    UnknownPrototype(String),
    UnknownMethod {
        prototype: &'static str,
        method: String,
    },
    UnknownHandle {
        prototype: &'static str,
        handle: i32,
    },
    WrongHandleType {
        expected: &'static str,
        handle: i32,
        actual: &'static str,
    },
    BadArgument {
        method: String,
        message: String,
    },
    Host(String),
}

impl DispatchError {
    /// Exception class name the VM can raise for this failure.
    pub fn java_exception(&self) -> &'static str {
        match self {
            DispatchError::UnknownPrototype(_) | DispatchError::UnknownMethod { .. } => {
                "java.lang.NoSuchMethodError"
            }
            DispatchError::UnknownHandle { .. }
            | DispatchError::WrongHandleType { .. }
            | DispatchError::Host(_) => "java.lang.IllegalStateException",
            DispatchError::BadArgument { .. } => "java.lang.IllegalArgumentException",
        }
    }

    fn host(message: impl Into<String>) -> Self {
        DispatchError::Host(message.into())
    }
}

impl fmt::Display for DispatchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DispatchError::UnknownPrototype(p) => write!(f, "unknown prototype: {p}"),
            DispatchError::UnknownMethod { prototype, method } => {
                write!(f, "unknown method {prototype}.{method}")
            }
            DispatchError::UnknownHandle { prototype, handle } => {
                write!(f, "{prototype}: unknown handle {handle}")
            }
            DispatchError::WrongHandleType {
                expected,
                handle,
                actual,
            } => write!(
                f,
                "handle {handle} holds {actual}, expected {expected}"
            ),
            DispatchError::BadArgument { method, message } => {
                write!(f, "{method}: {message}")
            }
            DispatchError::Host(message) => write!(f, "{message}"),
        }
    }
}

impl std::error::Error for DispatchError {}

/// Supported Java prototypes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prototype {
    MediaPlayer,
    AudioTrack,
    WebView,
    SharedPreferences,
}

impl Prototype {
    /// Accept dotted names (`android.media.MediaPlayer`), JNI descriptors
    /// (`Landroid/media/MediaPlayer;`) and the bare simple name
    /// (`MediaPlayer`).
    pub fn parse(name: &str) -> Option<Prototype> {
        let trimmed = name.trim();
        let body = if let Some(inner) = trimmed
            .strip_prefix('L')
            .and_then(|s| s.strip_suffix(';'))
        {
            inner
        } else {
            trimmed
        };
        let dotted = body.replace('/', ".");
        match dotted.as_str() {
            "android.media.MediaPlayer" | "media.MediaPlayer" | "MediaPlayer" => {
                Some(Prototype::MediaPlayer)
            }
            "android.media.AudioTrack" | "media.AudioTrack" | "AudioTrack" => {
                Some(Prototype::AudioTrack)
            }
            "android.webkit.WebView" | "webkit.WebView" | "WebView" => {
                Some(Prototype::WebView)
            }
            "android.content.SharedPreferences"
            | "content.SharedPreferences"
            | "SharedPreferences" => Some(Prototype::SharedPreferences),
            _ => None,
        }
    }

    pub fn canonical_name(self) -> &'static str {
        match self {
            Prototype::MediaPlayer => PROTO_MEDIA_PLAYER,
            Prototype::AudioTrack => PROTO_AUDIO_TRACK,
            Prototype::WebView => PROTO_WEB_VIEW,
            Prototype::SharedPreferences => PROTO_SHARED_PREFS,
        }
    }
}

enum Object {
    Player(MediaPlayer),
    Track(AudioTrack),
    WebView(WebView),
    Prefs(SharedPreferences),
}

impl Object {
    fn kind(&self) -> &'static str {
        match self {
            Object::Player(_) => PROTO_MEDIA_PLAYER,
            Object::Track(_) => PROTO_AUDIO_TRACK,
            Object::WebView(_) => PROTO_WEB_VIEW,
            Object::Prefs(_) => PROTO_SHARED_PREFS,
        }
    }
}

/// Handle registry and method dispatcher for host media objects.
pub struct MediaDispatch {
    next_handle: i32,
    objects: HashMap<i32, Object>,
}

impl Default for MediaDispatch {
    fn default() -> Self {
        Self::new()
    }
}

impl MediaDispatch {
    pub fn new() -> Self {
        MediaDispatch {
            next_handle: 1,
            objects: HashMap::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.objects.len()
    }

    pub fn is_empty(&self) -> bool {
        self.objects.is_empty()
    }

    pub fn contains(&self, handle: i32) -> bool {
        self.objects.contains_key(&handle)
    }

    fn allocate(&mut self, object: Object) -> i32 {
        let id = self.next_handle;
        self.next_handle += 1;
        self.objects.insert(id, object);
        id
    }

    pub fn create_player(&mut self) -> i32 {
        self.allocate(Object::Player(MediaPlayer::new()))
    }

    pub fn create_audio_track(
        &mut self,
        sample_rate: u32,
        channel_mask: i32,
        audio_format: i32,
        mode: i32,
        buffer_size_bytes: usize,
    ) -> Result<i32, DispatchError> {
        let track = AudioTrack::new(
            sample_rate,
            channel_mask,
            audio_format,
            mode,
            buffer_size_bytes,
        )
        .map_err(DispatchError::host)?;
        Ok(self.allocate(Object::Track(track)))
    }

    pub fn create_webview(&mut self) -> i32 {
        self.allocate(Object::WebView(WebView::new()))
    }

    pub fn create_prefs(&mut self) -> i32 {
        self.allocate(Object::Prefs(SharedPreferences::in_memory()))
    }

    pub fn player(&self, handle: i32) -> Option<&MediaPlayer> {
        match self.objects.get(&handle) {
            Some(Object::Player(p)) => Some(p),
            _ => None,
        }
    }

    pub fn audio_track(&self, handle: i32) -> Option<&AudioTrack> {
        match self.objects.get(&handle) {
            Some(Object::Track(t)) => Some(t),
            _ => None,
        }
    }

    pub fn webview(&self, handle: i32) -> Option<&WebView> {
        match self.objects.get(&handle) {
            Some(Object::WebView(w)) => Some(w),
            _ => None,
        }
    }

    pub fn prefs(&self, handle: i32) -> Option<&SharedPreferences> {
        match self.objects.get(&handle) {
            Some(Object::Prefs(p)) => Some(p),
            _ => None,
        }
    }

    fn player_mut(&mut self, handle: i32) -> Result<&mut MediaPlayer, DispatchError> {
        match self.objects.get_mut(&handle) {
            Some(Object::Player(p)) => Ok(p),
            Some(other) => Err(DispatchError::WrongHandleType {
                expected: PROTO_MEDIA_PLAYER,
                handle,
                actual: other.kind(),
            }),
            None => Err(DispatchError::UnknownHandle {
                prototype: PROTO_MEDIA_PLAYER,
                handle,
            }),
        }
    }

    fn track_mut(&mut self, handle: i32) -> Result<&mut AudioTrack, DispatchError> {
        match self.objects.get_mut(&handle) {
            Some(Object::Track(t)) => Ok(t),
            Some(other) => Err(DispatchError::WrongHandleType {
                expected: PROTO_AUDIO_TRACK,
                handle,
                actual: other.kind(),
            }),
            None => Err(DispatchError::UnknownHandle {
                prototype: PROTO_AUDIO_TRACK,
                handle,
            }),
        }
    }

    fn webview_mut(&mut self, handle: i32) -> Result<&mut WebView, DispatchError> {
        match self.objects.get_mut(&handle) {
            Some(Object::WebView(w)) => Ok(w),
            Some(other) => Err(DispatchError::WrongHandleType {
                expected: PROTO_WEB_VIEW,
                handle,
                actual: other.kind(),
            }),
            None => Err(DispatchError::UnknownHandle {
                prototype: PROTO_WEB_VIEW,
                handle,
            }),
        }
    }

    fn prefs_mut(&mut self, handle: i32) -> Result<&mut SharedPreferences, DispatchError> {
        match self.objects.get_mut(&handle) {
            Some(Object::Prefs(p)) => Ok(p),
            Some(other) => Err(DispatchError::WrongHandleType {
                expected: PROTO_SHARED_PREFS,
                handle,
                actual: other.kind(),
            }),
            None => Err(DispatchError::UnknownHandle {
                prototype: PROTO_SHARED_PREFS,
                handle,
            }),
        }
    }

    fn release_player(&mut self, handle: i32) -> Result<(), DispatchError> {
        match self.objects.get_mut(&handle) {
            Some(Object::Player(p)) => {
                p.release().map_err(DispatchError::host)?;
            }
            Some(other) => {
                return Err(DispatchError::WrongHandleType {
                    expected: PROTO_MEDIA_PLAYER,
                    handle,
                    actual: other.kind(),
                })
            }
            None => {
                return Err(DispatchError::UnknownHandle {
                    prototype: PROTO_MEDIA_PLAYER,
                    handle,
                })
            }
        }
        self.objects.remove(&handle);
        Ok(())
    }

    fn release_track(&mut self, handle: i32) -> Result<(), DispatchError> {
        match self.objects.get_mut(&handle) {
            Some(Object::Track(t)) => {
                t.release().map_err(DispatchError::host)?;
            }
            Some(other) => {
                return Err(DispatchError::WrongHandleType {
                    expected: PROTO_AUDIO_TRACK,
                    handle,
                    actual: other.kind(),
                })
            }
            None => {
                return Err(DispatchError::UnknownHandle {
                    prototype: PROTO_AUDIO_TRACK,
                    handle,
                })
            }
        }
        self.objects.remove(&handle);
        Ok(())
    }

    fn drop_object(&mut self, handle: i32, expected: Prototype) -> Result<(), DispatchError> {
        match self.objects.get(&handle) {
            Some(object) if object.kind() == expected.canonical_name() => {
                self.objects.remove(&handle);
                Ok(())
            }
            Some(other) => Err(DispatchError::WrongHandleType {
                expected: expected.canonical_name(),
                handle,
                actual: other.kind(),
            }),
            None => Err(DispatchError::UnknownHandle {
                prototype: expected.canonical_name(),
                handle,
            }),
        }
    }

    /// Dispatch a Java native call. `handle` is ignored by constructor-like
    /// methods (`create` / `new` / `<init>`) which return a fresh handle.
    pub fn dispatch(
        &mut self,
        prototype: &str,
        handle: i32,
        method: &str,
        args: &[Value],
    ) -> Result<Value, DispatchError> {
        let proto = Prototype::parse(prototype)
            .ok_or_else(|| DispatchError::UnknownPrototype(prototype.to_string()))?;
        match proto {
            Prototype::MediaPlayer => self.dispatch_player(handle, method, args),
            Prototype::AudioTrack => self.dispatch_track(handle, method, args),
            Prototype::WebView => self.dispatch_webview(handle, method, args),
            Prototype::SharedPreferences => self.dispatch_prefs(handle, method, args),
        }
    }

    fn dispatch_player(
        &mut self,
        handle: i32,
        method: &str,
        args: &[Value],
    ) -> Result<Value, DispatchError> {
        let m = normalize_method(method);
        match m.as_str() {
            "create" | "new" | "<init>" | "constructor" => {
                return Ok(Value::Int(self.create_player()))
            }
            "release" => {
                self.release_player(handle)?;
                return Ok(Value::Void);
            }
            _ => {}
        }
        let unknown = || DispatchError::UnknownMethod {
            prototype: PROTO_MEDIA_PLAYER,
            method: method.to_string(),
        };
        let player = self.player_mut(handle)?;
        match m.as_str() {
            "setdatasource" => {
                let arg = arg(args, 0, method)?;
                match arg {
                    Value::String(path) => player
                        .set_data_source_path(path)
                        .map_err(DispatchError::host)?,
                    Value::Bytes(data) => player
                        .set_data_source(data.clone())
                        .map_err(DispatchError::host)?,
                    other => {
                        return Err(DispatchError::BadArgument {
                            method: method.to_string(),
                            message: format!(
                                "expected String path or byte[] data, got {}",
                                other.type_name()
                            ),
                        })
                    }
                }
                Ok(Value::Void)
            }
            "prepare" => {
                player.prepare().map_err(DispatchError::host)?;
                Ok(Value::Void)
            }
            "prepareasync" => {
                player.prepare_async().map_err(DispatchError::host)?;
                Ok(Value::Void)
            }
            "start" => {
                player.start().map_err(DispatchError::host)?;
                Ok(Value::Void)
            }
            "pause" => {
                player.pause().map_err(DispatchError::host)?;
                Ok(Value::Void)
            }
            "stop" => {
                player.stop().map_err(DispatchError::host)?;
                Ok(Value::Void)
            }
            "resume" => {
                player.start().map_err(DispatchError::host)?;
                Ok(Value::Void)
            }
            "seekto" => {
                let ms = non_negative_i64_arg(args, 0, method)? as u64;
                player.seek_to(ms).map_err(DispatchError::host)?;
                Ok(Value::Void)
            }
            "getduration" => {
                let ms = player.get_duration().map_err(DispatchError::host)?;
                Ok(Value::Int(ms.min(i32::MAX as u64) as i32))
            }
            "getcurrentposition" | "getposition" => {
                let ms = player.get_current_position().map_err(DispatchError::host)?;
                Ok(Value::Int(ms.min(i32::MAX as u64) as i32))
            }
            "isplaying" => Ok(Value::Bool(player.is_playing())),
            "setvolume" => {
                let volume = match args.len() {
                    1 => float_arg(args, 0, method)?,
                    2 => {
                        let left = float_arg(args, 0, method)?;
                        let right = float_arg(args, 1, method)?;
                        for v in [left, right] {
                            if !(0.0..=1.0).contains(&v) {
                                return Err(DispatchError::BadArgument {
                                    method: method.to_string(),
                                    message: format!("volume {v} out of range 0.0..=1.0"),
                                });
                            }
                        }
                        (left + right) / 2.0
                    }
                    n => {
                        return Err(DispatchError::BadArgument {
                            method: method.to_string(),
                            message: format!("expected 1 or 2 arguments, got {n}"),
                        })
                    }
                };
                player
                    .set_volume(volume)
                    .map_err(DispatchError::host)?;
                Ok(Value::Void)
            }
            "advanceplayback" => {
                let delta = non_negative_i64_arg(args, 0, method)? as u64;
                let pos = player.advance_playback(delta).map_err(DispatchError::host)?;
                Ok(Value::Int(pos.min(i32::MAX as u64) as i32))
            }
            "takepreparedevent" => Ok(Value::Bool(player.take_prepared_event())),
            "takecompletionevent" => Ok(Value::Bool(player.take_completion_event())),
            "takeevent" | "pollevent" => {
                if player.take_prepared_event() {
                    Ok(Value::String("prepared".to_string()))
                } else if player.take_completion_event() {
                    Ok(Value::String("completion".to_string()))
                } else {
                    Ok(Value::Null)
                }
            }
            "getstate" => Ok(Value::String(player_state_name(player.state()).to_string())),
            "reset" => {
                player.reset().map_err(DispatchError::host)?;
                Ok(Value::Void)
            }
            _ => Err(unknown()),
        }
    }

    fn dispatch_track(
        &mut self,
        handle: i32,
        method: &str,
        args: &[Value],
    ) -> Result<Value, DispatchError> {
        let m = normalize_method(method);
        match m.as_str() {
            "create" | "new" | "<init>" | "constructor" => {
                return self.create_track_from_args(method, args);
            }
            "release" => {
                self.release_track(handle)?;
                return Ok(Value::Void);
            }
            _ => {}
        }
        let unknown = || DispatchError::UnknownMethod {
            prototype: PROTO_AUDIO_TRACK,
            method: method.to_string(),
        };
        let track = self.track_mut(handle)?;
        match m.as_str() {
            "write" => {
                let data = bytes_arg(args, 0, method)?;
                let start;
                let end;
                match args.len() {
                    1 => {
                        start = 0;
                        end = data.len();
                    }
                    3 => {
                        let offset = non_negative_i64_arg(args, 1, method)?;
                        let count = non_negative_i64_arg(args, 2, method)?;
                        start = offset as usize;
                        end = start.checked_add(count as usize).ok_or_else(|| {
                            DispatchError::BadArgument {
                                method: method.to_string(),
                                message: "offset + count overflow".to_string(),
                            }
                        })?;
                        if end > data.len() {
                            return Err(DispatchError::BadArgument {
                                method: method.to_string(),
                                message: format!(
                                    "range {start}..{end} out of bounds for {} bytes",
                                    data.len()
                                ),
                            });
                        }
                    }
                    n => {
                        return Err(DispatchError::BadArgument {
                            method: method.to_string(),
                            message: format!("expected 1 or 3 arguments, got {n}"),
                        })
                    }
                }
                let written = track.write(&data[start..end]).map_err(DispatchError::host)?;
                Ok(Value::Int(written.min(i32::MAX as usize) as i32))
            }
            "writesamples" => {
                let samples = int_array_arg(args, 0, method)?;
                let frames = track.write_samples(&samples).map_err(DispatchError::host)?;
                Ok(Value::Int(frames.min(i32::MAX as usize) as i32))
            }
            "play" => {
                track.play().map_err(DispatchError::host)?;
                Ok(Value::Void)
            }
            "pause" => {
                track.pause().map_err(DispatchError::host)?;
                Ok(Value::Void)
            }
            "stop" => {
                track.stop().map_err(DispatchError::host)?;
                Ok(Value::Void)
            }
            "flush" => {
                track.flush().map_err(DispatchError::host)?;
                Ok(Value::Void)
            }
            "getplaybackheadposition" => {
                let pos = track
                    .get_playback_head_position()
                    .map_err(DispatchError::host)?;
                Ok(Value::Int(pos.min(i32::MAX as u32) as i32))
            }
            "advanceplayback" => {
                let frames = non_negative_i64_arg(args, 0, method)? as u64;
                let consumed = track.advance_playback(frames).map_err(DispatchError::host)?;
                Ok(Value::Long(consumed as i64))
            }
            "isplaying" => Ok(Value::Bool(track.is_playing())),
            "getstate" => Ok(Value::String(track_state_name(track.state()).to_string())),
            "getsamplerate" => Ok(Value::Int(track.sample_rate().min(i32::MAX as u32) as i32)),
            "getchannelcount" => Ok(Value::Int(track.channel_count() as i32)),
            "getframeswritten" => Ok(Value::Long(track.frames_written() as i64)),
            "getframesremaining" => Ok(Value::Long(track.frames_remaining() as i64)),
            "getduration" | "getdurationms" => Ok(Value::Long(track.duration_ms() as i64)),
            _ => Err(unknown()),
        }
    }

    fn create_track_from_args(
        &mut self,
        method: &str,
        args: &[Value],
    ) -> Result<Value, DispatchError> {
        let (sample_rate, channel_mask, audio_format, mode, buffer_size) = match args.len() {
            4 => (
                int_arg(args, 0, method)?,
                int_arg(args, 1, method)?,
                int_arg(args, 2, method)?,
                MODE_STATIC,
                int_arg(args, 3, method)?,
            ),
            5 => (
                int_arg(args, 0, method)?,
                int_arg(args, 1, method)?,
                int_arg(args, 2, method)?,
                int_arg(args, 3, method)?,
                int_arg(args, 4, method)?,
            ),
            6 => (
                int_arg(args, 1, method)?,
                int_arg(args, 2, method)?,
                int_arg(args, 3, method)?,
                int_arg(args, 5, method)?,
                int_arg(args, 4, method)?,
            ),
            n => {
                return Err(DispatchError::BadArgument {
                    method: method.to_string(),
                    message: format!("expected 4, 5 or 6 arguments, got {n}"),
                })
            }
        };
        if sample_rate <= 0 {
            return Err(DispatchError::BadArgument {
                method: method.to_string(),
                message: format!("sample rate must be positive, got {sample_rate}"),
            });
        }
        if buffer_size <= 0 {
            return Err(DispatchError::BadArgument {
                method: method.to_string(),
                message: format!("buffer size must be positive, got {buffer_size}"),
            });
        }
        let handle = self.create_audio_track(
            sample_rate as u32,
            channel_mask,
            audio_format,
            mode,
            buffer_size as usize,
        )?;
        Ok(Value::Int(handle))
    }

    fn dispatch_webview(
        &mut self,
        handle: i32,
        method: &str,
        args: &[Value],
    ) -> Result<Value, DispatchError> {
        let m = normalize_method(method);
        match m.as_str() {
            "create" | "new" | "<init>" | "constructor" => {
                return Ok(Value::Int(self.create_webview()))
            }
            "release" | "destroy" | "close" => {
                self.drop_object(handle, Prototype::WebView)?;
                return Ok(Value::Void);
            }
            _ => {}
        }
        let unknown = || DispatchError::UnknownMethod {
            prototype: PROTO_WEB_VIEW,
            method: method.to_string(),
        };
        let view = self.webview_mut(handle)?;
        match m.as_str() {
            "loadurl" => {
                let url = str_arg(args, 0, method)?;
                view.load_url(&url).map_err(webview_host_error)?;
                Ok(Value::Void)
            }
            "loaddata" => {
                let data = str_arg(args, 0, method)?;
                let mime = str_arg(args, 1, method)?;
                let encoding = str_arg(args, 2, method)?;
                view.load_data(&data, &mime, &encoding)
                    .map_err(webview_host_error)?;
                Ok(Value::Void)
            }
            "gettitle" => Ok(Value::String(view.get_title())),
            "geturl" | "getcurrenturl" => Ok(Value::String(view.get_url())),
            "evaluatejavascript" => {
                let script = str_arg(args, 0, method)?;
                let result = view
                    .evaluate_javascript(&script)
                    .map_err(webview_host_error)?;
                Ok(from_js_value(result))
            }
            "renderimage" => {
                let width = int_arg(args, 0, method)?;
                let height = int_arg(args, 1, method)?;
                if width < 0 || height < 0 {
                    return Err(DispatchError::BadArgument {
                        method: method.to_string(),
                        message: format!("invalid image size {width}x{height}"),
                    });
                }
                let image = view.render_image(width, height);
                Ok(Value::Bytes(image.pixels))
            }
            "rendertext" => Ok(Value::String(view.render_text())),
            "goback" => Ok(Value::Bool(view.go_back())),
            "goforward" => Ok(Value::Bool(view.go_forward())),
            _ => Err(unknown()),
        }
    }

    fn dispatch_prefs(
        &mut self,
        handle: i32,
        method: &str,
        args: &[Value],
    ) -> Result<Value, DispatchError> {
        let m = normalize_method(method);
        match m.as_str() {
            "create"
            | "new"
            | "<init>"
            | "constructor"
            | "getsharedpreferences"
            | "open" => return Ok(Value::Int(self.create_prefs())),
            "release" | "close" => {
                self.drop_object(handle, Prototype::SharedPreferences)?;
                return Ok(Value::Void);
            }
            _ => {}
        }
        let unknown = || DispatchError::UnknownMethod {
            prototype: PROTO_SHARED_PREFS,
            method: method.to_string(),
        };
        let prefs = self.prefs_mut(handle)?;
        match m.as_str() {
            "putstring" => {
                let key = str_arg(args, 0, method)?;
                let value = str_arg(args, 1, method)?;
                prefs.put_string(key, value);
                Ok(Value::Bool(true))
            }
            "putint" => {
                let key = str_arg(args, 0, method)?;
                let value = int_arg(args, 1, method)?;
                prefs.put_int(key, value);
                Ok(Value::Bool(true))
            }
            "putlong" => {
                let key = str_arg(args, 0, method)?;
                let value = non_negative_or_signed_i64_arg(args, 1, method)?;
                prefs.put_long(key, value);
                Ok(Value::Bool(true))
            }
            "putfloat" => {
                let key = str_arg(args, 0, method)?;
                let value = float_arg(args, 1, method)?;
                prefs.put_float(key, value);
                Ok(Value::Bool(true))
            }
            "putboolean" => {
                let key = str_arg(args, 0, method)?;
                let value = bool_arg(args, 1, method)?;
                prefs.put_bool(key, value);
                Ok(Value::Bool(true))
            }
            "getstring" => {
                let key = str_arg(args, 0, method)?;
                let default = match args.get(1) {
                    Some(Value::String(s)) => s.clone(),
                    Some(Value::Null) | None => String::new(),
                    Some(other) => {
                        return Err(DispatchError::BadArgument {
                            method: method.to_string(),
                            message: format!("default must be String, got {}", other.type_name()),
                        })
                    }
                };
                Ok(Value::String(prefs.get_string_or(&key, &default)))
            }
            "getint" => {
                let key = str_arg(args, 0, method)?;
                let default = match args.get(1) {
                    Some(Value::Int(v)) => *v,
                    Some(Value::Long(v)) => *v as i32,
                    Some(Value::Null) | None => 0,
                    Some(other) => {
                        return Err(DispatchError::BadArgument {
                            method: method.to_string(),
                            message: format!("default must be int, got {}", other.type_name()),
                        })
                    }
                };
                Ok(Value::Int(prefs.get_int_or(&key, default)))
            }
            "getlong" => {
                let key = str_arg(args, 0, method)?;
                let default = match args.get(1) {
                    Some(v @ (Value::Int(_) | Value::Long(_))) => {
                        v.as_i64().unwrap_or_default()
                    }
                    Some(Value::Null) | None => 0,
                    Some(other) => {
                        return Err(DispatchError::BadArgument {
                            method: method.to_string(),
                            message: format!("default must be long, got {}", other.type_name()),
                        })
                    }
                };
                Ok(Value::Long(prefs.get_long_or(&key, default)))
            }
            "getfloat" => {
                let key = str_arg(args, 0, method)?;
                let default = match args.get(1) {
                    Some(v @ (Value::Float(_) | Value::Int(_) | Value::Long(_))) => {
                        v.as_f32().unwrap_or_default()
                    }
                    Some(Value::Null) | None => 0.0,
                    Some(other) => {
                        return Err(DispatchError::BadArgument {
                            method: method.to_string(),
                            message: format!("default must be float, got {}", other.type_name()),
                        })
                    }
                };
                Ok(Value::Float(prefs.get_float_or(&key, default)))
            }
            "getboolean" | "getbool" => {
                let key = str_arg(args, 0, method)?;
                let default = match args.get(1) {
                    Some(Value::Bool(b)) => *b,
                    Some(Value::Null) | None => false,
                    Some(other) => {
                        return Err(DispatchError::BadArgument {
                            method: method.to_string(),
                            message: format!("default must be boolean, got {}", other.type_name()),
                        })
                    }
                };
                Ok(Value::Bool(prefs.get_bool_or(&key, default)))
            }
            "contains" => {
                let key = str_arg(args, 0, method)?;
                Ok(Value::Bool(prefs.contains(&key)))
            }
            "remove" => {
                let key = str_arg(args, 0, method)?;
                Ok(Value::Bool(prefs.remove(&key).is_some()))
            }
            "clear" => {
                prefs.clear();
                Ok(Value::Void)
            }
            "size" | "getsize" => Ok(Value::Int(prefs.len().min(i32::MAX as usize) as i32)),
            "getall" | "getallxml" | "toxml" => Ok(Value::String(prefs.to_xml())),
            "commit" | "apply" => Ok(Value::Bool(true)),
            _ => Err(unknown()),
        }
    }
}

/// Normalize a Java method name for matching: underscores are ignored and
/// ASCII letters are lower-cased, so `setDataSource`, `set_data_source` and
/// `SETDATASOURCE` all match.
fn normalize_method(method: &str) -> String {
    method
        .chars()
        .filter(|c| *c != '_')
        .collect::<String>()
        .to_ascii_lowercase()
}

fn arg<'a>(
    args: &'a [Value],
    index: usize,
    method: &str,
) -> Result<&'a Value, DispatchError> {
    args.get(index).ok_or_else(|| DispatchError::BadArgument {
        method: method.to_string(),
        message: format!("missing argument {index}"),
    })
}

fn str_arg(args: &[Value], index: usize, method: &str) -> Result<String, DispatchError> {
    match arg(args, index, method)? {
        Value::String(s) => Ok(s.clone()),
        other => Err(DispatchError::BadArgument {
            method: method.to_string(),
            message: format!(
                "argument {index} must be String, got {}",
                other.type_name()
            ),
        }),
    }
}

fn bytes_arg(args: &[Value], index: usize, method: &str) -> Result<Vec<u8>, DispatchError> {
    match arg(args, index, method)? {
        Value::Bytes(b) => Ok(b.clone()),
        Value::String(s) => Ok(s.as_bytes().to_vec()),
        other => Err(DispatchError::BadArgument {
            method: method.to_string(),
            message: format!(
                "argument {index} must be byte[], got {}",
                other.type_name()
            ),
        }),
    }
}

fn int_arg(args: &[Value], index: usize, method: &str) -> Result<i32, DispatchError> {
    match arg(args, index, method)? {
        Value::Int(v) => Ok(*v),
        Value::Long(v) => i32::try_from(*v).map_err(|_| DispatchError::BadArgument {
            method: method.to_string(),
            message: format!("argument {index} long {v} does not fit int"),
        }),
        other => Err(DispatchError::BadArgument {
            method: method.to_string(),
            message: format!("argument {index} must be int, got {}", other.type_name()),
        }),
    }
}

fn non_negative_i64_arg(
    args: &[Value],
    index: usize,
    method: &str,
) -> Result<i64, DispatchError> {
    let value = non_negative_or_signed_i64_arg(args, index, method)?;
    if value < 0 {
        return Err(DispatchError::BadArgument {
            method: method.to_string(),
            message: format!("argument {index} must be non-negative, got {value}"),
        });
    }
    Ok(value)
}

fn non_negative_or_signed_i64_arg(
    args: &[Value],
    index: usize,
    method: &str,
) -> Result<i64, DispatchError> {
    match arg(args, index, method)? {
        Value::Long(v) => Ok(*v),
        Value::Int(v) => Ok(*v as i64),
        other => Err(DispatchError::BadArgument {
            method: method.to_string(),
            message: format!("argument {index} must be long/int, got {}", other.type_name()),
        }),
    }
}

fn float_arg(args: &[Value], index: usize, method: &str) -> Result<f32, DispatchError> {
    match arg(args, index, method)? {
        Value::Float(v) => Ok(*v),
        Value::Int(v) => Ok(*v as f32),
        Value::Long(v) => Ok(*v as f32),
        other => Err(DispatchError::BadArgument {
            method: method.to_string(),
            message: format!("argument {index} must be float, got {}", other.type_name()),
        }),
    }
}

fn bool_arg(args: &[Value], index: usize, method: &str) -> Result<bool, DispatchError> {
    match arg(args, index, method)? {
        Value::Bool(b) => Ok(*b),
        other => Err(DispatchError::BadArgument {
            method: method.to_string(),
            message: format!("argument {index} must be boolean, got {}", other.type_name()),
        }),
    }
}

fn int_array_arg(args: &[Value], index: usize, method: &str) -> Result<Vec<i16>, DispatchError> {
    match arg(args, index, method)? {
        Value::Bytes(bytes) => {
            if bytes.len() % 2 != 0 {
                return Err(DispatchError::BadArgument {
                    method: method.to_string(),
                    message: "sample byte count must be even".to_string(),
                });
            }
            Ok(bytes
                .chunks_exact(2)
                .map(|c| i16::from_le_bytes([c[0], c[1]]))
                .collect())
        }
        other => Err(DispatchError::BadArgument {
            method: method.to_string(),
            message: format!(
                "argument {index} must be byte[], got {}",
                other.type_name()
            ),
        }),
    }
}

fn webview_host_error(err: WebViewError) -> DispatchError {
    DispatchError::Host(err.to_string())
}

fn from_js_value(value: JsValue) -> Value {
    match value {
        JsValue::Undefined | JsValue::Null => Value::Null,
        JsValue::Bool(b) => Value::Bool(b),
        JsValue::Number(n) => {
            if n.fract() == 0.0 && n >= i32::MIN as f64 && n <= i32::MAX as f64 {
                Value::Int(n as i32)
            } else {
                Value::Float(n as f32)
            }
        }
        JsValue::String(s) => Value::String(s),
    }
}

/// Java-visible MediaPlayer state names (mirrors `MediaPlayerState`).
pub fn player_state_name(state: MediaPlayerState) -> &'static str {
    match state {
        MediaPlayerState::Idle => "idle",
        MediaPlayerState::Initialized => "initialized",
        MediaPlayerState::Prepared => "prepared",
        MediaPlayerState::Started => "started",
        MediaPlayerState::Paused => "paused",
        MediaPlayerState::Stopped => "stopped",
        MediaPlayerState::PlaybackCompleted => "playbackCompleted",
        MediaPlayerState::Error => "error",
        MediaPlayerState::Released => "released",
    }
}

/// Java-visible AudioTrack state names (mirrors `AudioTrackPlayState`).
pub fn track_state_name(state: AudioTrackPlayState) -> &'static str {
    match state {
        AudioTrackPlayState::Stopped => "stopped",
        AudioTrackPlayState::Playing => "playing",
        AudioTrackPlayState::Paused => "paused",
        AudioTrackPlayState::Released => "released",
    }
}
