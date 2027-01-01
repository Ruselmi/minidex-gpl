# M6.5 APK signing + install fixture

## Fixture

`scripts/build_install_apk.py` builds `tests/fixtures/install_demo.apk`
from scratch (the Java source is embedded in the script and compiled in a
temp dir). The APK is deliberately tiny and **unsigned**:

- **AndroidManifest.xml** (binary AXML, UTF-8 string pool with the
  `android:*` resource map): package `install.demo`, versionCode 1,
  versionName "1.0", `uses-sdk` minSdkVersion **24** / targetSdkVersion
  **35**, application label "Install Demo", exported launcher activity
  `install.demo.MainActivity` (`MAIN`/`LAUNCHER` intent filter).
- **classes.dex** (javac --release 8 against
  `framework/android_stubs.jar`, D8 `--min-api 24`): `MainActivity`
  creates a `TextView` ("Install Demo"), calls `setContentView(View)` and
  logs `I/InstallDemo: ready package=install.demo`.

Regenerate locally:

```
python scripts/build_install_apk.py
```

Requires `javac`/`java` on PATH and `d8.jar` under
`ANDROID_HOME`/`ANDROID_SDK_ROOT` build-tools (or `~/.capy/work/build-tools`,
or `D8_JAR`).

## Signing (what CI does)

The fixture stays unsigned in git; the workflow
`.github/workflows/minidex-m4-ci.yml` generates a debug keystore and signs
it before booting the emulator (`Build, sign and verify install demo APK`):

```
keytool -genkeypair -keystore install-debug.jks -storepass android \
  -keypass android -alias androiddebugkey -keyalg RSA -keysize 2048 \
  -validity 10000 -dname "CN=Android Debug,O=Android,C=US" -noprompt
zipalign -f 4 runtime/tests/fixtures/install_demo.apk runtime/install_demo-aligned.apk
apksigner sign --ks install-debug.jks --ks-pass pass:android \
  --key-pass pass:android --out runtime/install_demo-signed.apk \
  runtime/install_demo-aligned.apk
apksigner verify --verbose --print-certs runtime/install_demo-signed.apk
```

`apksigner` emits APK Signature Scheme v2 + v3 (v2 is mandatory for
targetSdk >= 30). On the API 35 emulator the job then runs:

```
adb install -r runtime/install_demo-signed.apk
adb shell pm list packages | grep install.demo
adb shell cmd package path install.demo
adb shell am start -W -n install.demo/install.demo.MainActivity
adb logcat -d -s InstallDemo | tail -5
```

## Tests

`tests/m6_install.rs`:

- `m6_install_fixture_manifest_and_dex`: loads the fixture via `Apk::load`,
  asserts package `install.demo`, minSdk 24, targetSdk 35, versionCode 1,
  label "Install Demo", exported `install.demo.MainActivity`, presence and
  parse of `classes.dex`, then launches it through `AppSession` and checks
  the rendered TextView text and the `I/InstallDemo` log line.
- `m6_apksigner_signing_roundtrip_if_available`: locates `apksigner`
  (`APKSIGNER` env, PATH, `ANDROID_HOME`/`ANDROID_SDK_ROOT` build-tools,
  `~/.capy/work/build-tools`), skips gracefully when missing or not
  runnable; otherwise checks `apksigner --version`, generates a temp
  debug keystore with `keytool`, signs the fixture, verifies the v2
  signature with `apksigner verify`, and reloads the signed APK through
  `Apk::load`.
