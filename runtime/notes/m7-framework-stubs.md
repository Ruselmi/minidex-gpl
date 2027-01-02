# M7 framework stubs (media, webkit, hardware, notifications)

Pure-Java additions/updates under `runtime/framework/src/` compiled with
`javac --release 8` and DEX-ed with D8 into `android_stubs.jar` /
`android_stubs.dex`. All stubs remain host-native free: they hold minimal
in-memory state and return sensible defaults.

## Media

- New `android.media.MediaMetadata` (Builder with putString/putLong/putText/
  putBitmap, typed getters, `keySet`, `size`).
- New `android.media.SoundPool` (Builder, load/play/stop/pause/resume/unload/
  release, `OnLoadCompleteListener`, `OnErrorListener`). Loaded sound ids and
  active stream ids are tracked so `play` returns a positive stream id for a
  loaded sound.
- `android.media.MediaPlayer` (gen stub) is now stateful: playing/looping/
  prepared/released flags, position/duration seeking, data-source overloads
  (String, Context+Uri, FileDescriptor), AudioAttributes/Surface/volume state,
  callback setters, listener types as real interfaces.
- `android.media.AudioTrack` (gen stub) is now stateful: sample rate, channel
  count, encoding, play state, playback head position, write accounting,
  builder options, `AudioFormat` builder. `getMinBufferSize` returns a
  non-zero frame-derived size for valid sample rates (and error for <= 0).
- `android.media.AudioAttributes` and `android.media.AudioFormat` builders now
  return non-null objects and carry their fields; usage/content-type/encoding
  constants added.
- `android.media.AudioTimestamp` exposes `framePosition`/`nanoTime`.

## WebKit

- `android.webkit.WebView` now extends `android.view.View`, keeps stateful
  settings/URL/title/history/JS-interface map, supports both `loadUrl`
  overloads, `loadData*`, `evaluateJavascript` (invokes the ValueCallback with
  `"null"`), navigation history, and lifecycle hooks.
- `WebSettings`, `WebViewClient`, `WebChromeClient`, `DownloadListener`,
  `ValueCallback` were upgraded to real Android shapes: ValueCallback and
  DownloadListener are interfaces, `CustomViewCallback` and `FileChooserParams`
  match Android, and settings getters return the values that were set.
- New `android.webkit.JavascriptInterface` annotation and
  `android.webkit.WebResourceError` interface.

## Hardware / vibration

- `SensorManager` now keeps a sensor table (accelerometer, magnetic field,
  gyroscope, light, proximity, gravity, linear acceleration, rotation vector,
  step counter/detector, pressure, temperature, humidity), type/delay/axis
  constants, listener registration state, and common static helpers.
- `Sensor` gains type constants and state; `SensorEvent` has the real public
  `values`/`sensor`/`accuracy`/`timestamp` fields and `SensorEvent(int)`;
  `SensorEventListener` is an interface (`onSensorChanged` /
  `onAccuracyChanged`).
- New `android.hardware.Vibrator` (extends `android.os.Vibrator`).

## Notifications

- `android.app.Notification` is stateful and complete enough for common
  builders: channel id, title/text, small/large icon, actions, group, priority,
  progress, defaults, sound/vibrate, extras, style; `Action`,
  `BigTextStyle`, `BigPictureStyle`, `InboxStyle`, `BubbleMetadata` nested
  types return `this`/non-null builds.
- `NotificationChannel` stores id/name/importance, description, group, sound,
  badge, lights, vibration, lockscreen visibility.
- `NotificationManager` stores channels and active notifications
  (`StatusBarNotification` list), supports notify/cancel/cancelAll,
  `areNotificationsEnabled` (true by default) and interruption filter state.
- New `android.service.notification.StatusBarNotification`.
- New `androidx.core.app.NotificationCompat` minimal Builder/Style wrappers
  that delegate to the `android.app.Notification.Builder` stub.

## Services / permissions

- `android.content.Context.getSystemService(String)` now returns stateful stub
  objects for layout inflater, input method, window, activity, notification,
  vibrator, vibrator manager, connectivity, telephony, location, sensor, audio,
  wifi, display, clipboard, alarm, keyguard, nfc, bluetooth, camera and
  download services; `getSystemService(Class)` and `getSystemServiceName`
  cover the main classes. `Activity.getSystemService` falls back to the
  Context implementation for services it does not special-case.
- `android.content.pm.PackageManager` gains `checkSelfPermission` and
  `hasSystemFeature(String, int)` (permission checks stay granted, matching
  the existing stub).

## Already present, left in place

`java.net.HttpURLConnection` / `URLConnection`, `org.json.JSONObject` /
`JSONArray` / `JSONException`, `android.content.res.Configuration` qualifiers
fields, `android.graphics.Bitmap`, `android.os.Vibrator`.

## Verification

- Full framework compile: `javac --release 8 -nowarn -d out_stubs_new @stub_sources.txt`
  (845 sources, no errors).
- `android_stubs.jar` rebuilt and D8 (`--min-api 37`) produced a new
  `android_stubs.dex` (749,704 bytes). D8 prints its usual API-37 warning.
- JVM smoke check compiled against the new jar: context services, sensor
  registration, notification channels/notify, NotificationCompat build,
  WebView settings/loadUrl/evaluateJavascript, MediaPlayer lifecycle,
  AudioTrack builder/write, SoundPool load/play and MediaMetadata all behaved
  statefully.
- Cargo targeted tests: see the parent report for the latest run.
