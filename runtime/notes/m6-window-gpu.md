# M6.3 window presentation and GLES/GPU probe in CI

This adds a real Android window check to the emulator job in
`.github/workflows/minidex-m4-ci.yml`. The job now presents the runtime's
own M5 snapshot in an `ImageView` and renders a GLES20 triangle in a
`GLSurfaceView`, then captures both screens.

## Fixtures and sources

`tests/android_presenter/` contains two Gradle-free Android apps:

- **presenter** (`com.example.present`): `PresenterActivity` opens
  `assets/m5-host.png` with `BitmapFactory.decodeStream`, shows it in a
  fullscreen `ImageView` (`FIT_CENTER` on a white background), and logs
  `I/M6Present: ready`.
- **glprobe** (`com.example.glprobe`): `GlActivity` builds a
  `GLSurfaceView` with an EGL2 context and a `GLES20.Renderer`. The
  renderer compiles vertex/fragment shader sources, clears to bright cyan
  (`0.05, 0.75, 0.90, 1`), uploads a `FloatBuffer` triangle, and draws it
  in orange (`1.0, 0.45, 0.10, 1`). It logs `I/M6GL: ready` from
  `onSurfaceCreated` after shader compilation and program linkage.

Both manifests declare `minSdkVersion="24"`, `targetSdkVersion="35"`,
and an exported `MAIN`/`LAUNCHER` activity.

## Host snapshot input

Before booting the emulator the workflow builds a 240x160 PNG from the
runtime itself. The command is run from the repository root and uses the
Cargo manifest path:

```
cargo run --release --manifest-path runtime/Cargo.toml --bin apkrun -- \
  runtime/tests/fixtures/m5.apk --snapshot runtime/m5-host.png \
  --width 240 --height 160
test -s runtime/m5-host.png
```

The resulting PNG is the asset embedded in the presenter APK.

## APK build (no Gradle)

`scripts/build_presenter_apk.py` finds the Android SDK from
`ANDROID_SDK_ROOT` / `ANDROID_HOME`, picks the newest `build-tools`
directory, and uses `platforms/android-35/android.jar`. For each app it:

1. `aapt2 compile --dir res -o resources.zip`
2. `aapt2 link -I android.jar --manifest ... --min-sdk-version 24
   --target-sdk-version 35 -A assets resources.zip`
3. `javac --release 8 -cp android.jar` over the app's Java sources
4. D8 (`build-tools/<v>/d8` or `lib/d8.jar`) with `--min-api 24` against
   `android.jar`
5. adds `classes.dex` to the linked APK and runs `zipalign -f 4`
6. signs with `apksigner` using `runtime/install-debug.jks` and verifies
   the result with `apksigner verify --verbose`

The workflow command is:

```
python3 runtime/scripts/build_presenter_apk.py \
  --asset runtime/m5-host.png \
  --keystore runtime/install-debug.jks \
  --out-dir runtime
```

It writes `runtime/presenter-signed.apk` and
`runtime/glprobe-signed.apk` (plus `.idsig` sidecars).

## Emulator steps

The existing `reactivecircus/android-emulator-runner@v2` script keeps all
prior M3/M4/M5 steps and adds, after pulling `runtime/m5-snapshot.png`:

1. `adb install -r` for both signed APKs.
2. Clear logcat, start `com.example.present/.PresenterActivity`, wait 2s,
   `adb shell screencap -p /sdcard/present.png`, and pull it to
   `runtime/m6-presenter.png`.
3. Stop the presenter, start `com.example.glprobe/.GlActivity`, wait 2s,
   `screencap` to `/sdcard/gles.png`, and pull it to
   `runtime/m6-gles.png`.
4. Run `adb logcat -d | grep -E "M6Present|M6GL"` into
   `runtime/m6-logcat.txt`.
5. Fail the job if either PNG is missing/zero bytes or if either marker
   (`M6Present` / `M6GL`) is absent from the log capture.

The emulator runner is given explicit SwiftShader options
(`-gpu swiftshader_indirect`) so the GL probe can render without host GPU
acceleration.

## CI artifacts and expectations

Two artifacts are uploaded alongside the unchanged `m5-snapshot`:

- `m6-window-gpu` (uploaded even if the emulator step fails) with
  `runtime/m6-presenter.png` and `runtime/m6-gles.png`.

Expected on a green run:

- `runtime/m6-presenter.png` is a valid non-empty screenshot showing the
  240x160 M5 runtime snapshot centered on a light background.
- `runtime/m6-gles.png` is a valid non-empty screenshot showing a cyan
  GLES surface with an orange triangle.
- `runtime/m6-logcat.txt` contains lines with `M6Present` and `M6GL`
  (tags log as `I/M6Present: ready` and `I/M6GL: ready`).
- All previous install demo, JNI, Binder, `apkrun` M3/M5, and
  `m5-snapshot.png` checks still run unchanged.

Local verification performed: the exact host snapshot command produced a
valid 240x160 PNG, and `build_presenter_apk.py` built and signed both APKs
with the Android SDK; `aapt2 dump badging` confirmed packages, labels,
`minSdkVersion:'24'`, `targetSdkVersion:'35'`, and launcher activities.
The emulator execution itself is not available locally and is validated
in CI.
