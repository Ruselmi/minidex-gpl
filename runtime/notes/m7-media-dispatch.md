# M7 host media natives dispatch (`media_dispatch.rs`)

Files: `src/media_dispatch.rs`, `tests/m7_media_dispatch.rs`, this note.
`lib.rs` and `vm.rs` are untouched. The module is standalone and depends only
on the public `media`, `webview` and `storage::prefs` APIs; the integration
test compiles it with `#[path = "../src/media_dispatch.rs"] mod media_dispatch;`
and supplies tiny `crate::media`, `crate::webview`, `crate::storage::prefs`
re-export shims so the same source can later be registered as
`pub mod media_dispatch;` in `lib.rs` unchanged.

## Purpose

Java objects (`MediaPlayer`, `AudioTrack`, `WebView`, `SharedPreferences`) are
represented by an `i32` handle stored in the Java object's native field. The
VM forwards each native call as:

```rust
dispatch.dispatch(prototype, handle, method, &args) -> Result<Value, DispatchError>
```

- `prototype` accepts the dotted class name (`android.media.MediaPlayer`),
  the JNI descriptor (`Landroid/media/MediaPlayer;`) or the bare simple name
  (`MediaPlayer`).
- `method` matching ignores underscores and ASCII case, so Java camelCase
  (`setDataSource`) and snake_case (`set_data_source`) both work.
- Constructor-like methods (`create`, `new`, `<init>`, `constructor`) ignore
  `handle` and return the fresh handle as `Value::Int`. The caller passes
  handle `0` (or any value) for them.
- All handles share one monotonic id space starting at 1, so a handle is
  type-checked on every call (`WrongHandleType` if sent to the wrong
  prototype).

## Values

```rust
enum Value {
    Void,            // Java void
    Null,            // absent reference (no pending event)
    Bool(bool),
    Int(i32),
    Long(i64),
    Float(f32),
    String(String),
    Bytes(Vec<u8>),  // byte[]
}
```

Accessors: `type_name`, `is_void`, `is_null`, `as_bool`, `as_i32`, `as_i64`
(accepts `Int` or `Long`), `as_f32` (accepts `Float`/`Int`/`Long`), `as_str`,
`as_bytes`. `From` is implemented for `bool`, `i32`, `i64`, `f32`, `String`,
`&str`, `Vec<u8>`, `&[u8]`.

## Errors

```rust
enum DispatchError {
    UnknownPrototype(String),
    UnknownMethod { prototype, method },
    UnknownHandle { prototype, handle },
    WrongHandleType { expected, handle, actual },
    BadArgument { method, message },
    Host(String),            // media/webview state or I/O failure
}
```

`error.java_exception()` gives the exception the VM should raise:
`NoSuchMethodError` for unknown prototype/method, `IllegalArgumentException`
for bad arguments, `IllegalStateException` for unknown/wrong handle and host
state failures. The message itself (`Display`) is suitable for
`Throwable.detailMessage`.

## MediaPlayer (`android.media.MediaPlayer`)

Backed by `media::MediaPlayer`. Handle created by `create`/`new`/`<init>`.

| Method | Args | Returns | Host call |
| --- | --- | --- | --- |
| `setDataSource` | `String` path **or** `byte[]` | `Void` | `set_data_source_path` / `set_data_source` |
| `prepare` | — | `Void` | `prepare` |
| `prepareAsync` | — | `Void` | `prepare_async` (queues prepared event) |
| `start`, `resume` | — | `Void` | `start` |
| `pause` | — | `Void` | `pause` |
| `stop` | — | `Void` | `stop` |
| `seekTo` | `Int`/`Long` ms >= 0 | `Void` | `seek_to` (clamped to duration; seeking to end while started completes) |
| `getDuration` | — | `Int` ms | `get_duration` |
| `getCurrentPosition` / `getPosition` | — | `Int` ms | `get_current_position` |
| `isPlaying` | — | `Bool` | `is_playing` |
| `setVolume` | `Float` (or `Float left, Float right`, average) 0..=1 | `Void` | `set_volume` |
| `advancePlayback` | `Int`/`Long` ms | `Int` new position | `advance_playback` (host clock tick; raises completion at end) |
| `takePreparedEvent` | — | `Bool` | `take_prepared_event` (consumes) |
| `takeCompletionEvent` | — | `Bool` | `take_completion_event` (consumes) |
| `takeEvent` / `pollEvent` | — | `String` `"prepared"`/`"completion"` or `Null` | consumes prepared first, then completion |
| `getState` | — | `String` state name | `state()` |
| `reset` | — | `Void` | `reset` |
| `release` | — | `Void` | `release` then removes the handle |

State names: `idle`, `initialized`, `prepared`, `started`, `paused`,
`stopped`, `playbackCompleted`, `error`, `released` (`player_state_name`).
Duration/position values are clamped to `i32::MAX`.

Event flow for the VM: `prepareAsync()` returns `Void`; the VM calls
`takeEvent` (or `takePreparedEvent`) when it needs to fire
`MediaPlayer.OnPreparedListener.onPrepared`. When playback reaches the end
(`advancePlayback` or `seekTo` while started), `takeEvent` returns
`"completion"` / `takeCompletionEvent` returns `true` and the VM fires
`OnCompletionListener.onCompletion`. `release` unregisters the handle, so any
further call returns `UnknownHandle` (translate to `IllegalStateException`).

## AudioTrack (`android.media.AudioTrack`)

Backed by `media::AudioTrack`.

| Method | Args | Returns |
| --- | --- | --- |
| `create` / `new` | 4 args `(rate, channelMask, format, bufferBytes)` -> static; 5 args plus `mode`; 6 args `(streamType, rate, mask, format, bufferBytes, mode)` | `Int` handle |
| `write` | `byte[]` or `(byte[], offset, count)` | `Int` bytes written |
| `writeSamples` | `byte[]` of little-endian i16 | `Int` frames written |
| `play`, `pause`, `stop`, `flush` | — | `Void` |
| `release` | — | `Void` (removes handle) |
| `getPlaybackHeadPosition` | — | `Int` frames |
| `advancePlayback` | `Int`/`Long` frames | `Long` frames consumed |
| `isPlaying` | — | `Bool` |
| `getState` | — | `String` `stopped`/`playing`/`paused`/`released` |
| `getSampleRate`, `getChannelCount` | — | `Int` |
| `getFramesWritten`, `getFramesRemaining`, `getDuration` | — | `Long` |

Validation errors from `AudioTrack::new` / `write` / `flush` (format, buffer
size, frame alignment, static buffer overflow, flush in static mode) are
`Host` errors. Constructor argument shape errors are `BadArgument`.
`channelMask` values: `4` mono, `12` stereo (`CHANNEL_OUT_MONO/STEREO`);
format `2` PCM16; mode `0` static, `1` stream.

## WebView (`android.webkit.WebView`)

Backed by `webview::WebView`.

| Method | Args | Returns |
| --- | --- | --- |
| `create` / `new` | — | `Int` handle |
| `loadUrl` | `String url` | `Void` |
| `loadData` | `String data, String mime, String encoding` | `Void` |
| `getTitle` | — | `String` |
| `getUrl` / `getCurrentUrl` | — | `String` |
| `evaluateJavascript` | `String script` | JS result: `Null`, `Bool`, `Int` (integral numbers in i32 range), `Float`, `String` |
| `renderImage` | `Int width, Int height` | `Bytes` RGBA8888 (`width * height * 4` bytes, top-left origin) |
| `renderText` | — | `String` plain text |
| `goBack` / `goForward` | — | `Bool` |
| `release` / `destroy` / `close` | — | `Void` (removes handle) |

`WebViewError`s (invalid URL, unsupported scheme, JS disabled, JS syntax
error, invalid data URL) become `Host` errors carrying the original message.
Negative render dimensions are `BadArgument`.

## SharedPreferences (`android.content.SharedPreferences`)

Backed by an in-memory `storage::prefs::SharedPreferences` handle.

| Method | Args | Returns |
| --- | --- | --- |
| `create` / `new` / `open` / `getSharedPreferences` | — | `Int` handle |
| `putString` | `String key, String value` | `Bool(true)` |
| `putInt` | `String key, Int value` | `Bool(true)` |
| `putLong` | `String key, Long value` | `Bool(true)` |
| `putFloat` | `String key, Float value` | `Bool(true)` |
| `putBoolean` | `String key, Bool value` | `Bool(true)` |
| `getString` | `String key [, String default]` | `String` (default `""`) |
| `getInt` | `String key [, Int default]` | `Int` (default `0`) |
| `getLong` | `String key [, Int/Long default]` | `Long` (default `0`) |
| `getFloat` | `String key [, Float default]` | `Float` (default `0.0`) |
| `getBoolean` / `getBool` | `String key [, Bool default]` | `Bool` (default `false`) |
| `contains` | `String key` | `Bool` |
| `remove` | `String key` | `Bool` whether a value existed |
| `clear` | — | `Void` |
| `size` / `getSize` | — | `Int` number of entries |
| `getAll` / `getAllXml` / `toXml` | — | `String` Android SharedPreferences XML |
| `commit` / `apply` | — | `Bool(true)` (in-memory store) |
| `release` / `close` | — | `Void` (removes handle) |

Typed getters fall back to the default when the key is absent or holds a
different type, matching Android behavior. `getAll` is flattened to XML text
because the dispatch `Value` enum has no map variant.

## VM mapping notes

1. Register the module: either add `pub mod media_dispatch;` to `lib.rs`
   (imports use `crate::media`, `crate::webview`, `crate::storage::prefs`,
   so no import changes are needed) or keep including it via `#[path]`.
2. Keep one `MediaDispatch` per VM instance (or one global behind a mutex);
   all registries and handles live inside it. `new()`, `len()`, `is_empty()`,
   `contains(handle)`, plus read-only `player(handle)`, `audio_track(handle)`,
   `webview(handle)` and `prefs(handle)` are available to the host.
3. Java constructor natives call `create` (return `Int` handle) and store it
   in the Java field used by subsequent native methods. Destructor/finalizer
   natives call `release` (it removes the handle).
4. Native methods translate Java arguments to `Value` and dispatch. Use
   `DispatchError::java_exception()` for the exception class and the error
   string as the detail message.
5. Message queue/callback wiring:
   - `prepareAsync` -> on next native call (or immediately) `takeEvent` /
     `takePreparedEvent` reports `"prepared"`.
   - `advancePlayback` (MediaPlayer) simulates elapsed playback; when it
     returns the duration, `takeEvent` reports `"completion"`.
   - `advancePlayback` (AudioTrack) advances the playback head; static tracks
     stop at the end of their buffer.
6. `setDataSource(String)` reads the path directly from the host filesystem;
   the VM should pass an already-resolved path or asset bytes
   (`setDataSource(byte[])`). `setDataSource(byte[])` works for in-memory WAV
   data (e.g. assets).
7. `renderImage` returns raw RGBA bytes; the VM can hand them to the surface
   layer with the requested width/height.
8. SharedPreferences handles are in-memory; the VM may persist via
   `getAll`/`toXml` or by wiring `AppDirs::shared_prefs_path` on its side.

## Tests

`cargo test --test m7_media_dispatch` — 10 tests, all passing:

- `prototype_parsing_accepts_dotted_descriptor_and_simple_names`
- `unknown_prototype_method_handle_and_bad_arguments`
- `value_accessors_and_conversions`
- `mediaplayer_lifecycle_from_bytes_and_events`
- `mediaplayer_path_source_seek_completion_and_volume`
- `audiotrack_stream_roundtrip`
- `audiotrack_static_constructor_and_validation`
- `webview_load_data_eval_render_and_navigation`
- `shared_preferences_typed_get_put_and_clear`
- `multiple_handles_are_independent`

(The test build was run with a private `CARGO_TARGET_DIR` to avoid cargo lock
contention; the default target directory works the same.)
