#!/bin/bash
# Bangun APK launcher MiniDeX tanpa Gradle: aapt2 + javac + d8 + apksigner.
# Ditandatangani debug key (label jujur: bukan rilis Play Store).
set -euo pipefail
cd "$(dirname "$0")/../.."
VERSION="${MINIDEX_VERSION:-0.2.0}"
OUT=packaging/out
mkdir -p "$OUT"
SDK="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$HOME/Android/Sdk}}"
BT=$(ls -d "$SDK"/build-tools/* | sort -V | tail -1)
PLATFORM=$(ls -d "$SDK"/platforms/android-* | sort -V | tail -1)
echo "build-tools: $BT platform: $PLATFORM"
WORK=$(mktemp -d)

"$BT/aapt2" link -o "$WORK/unsigned.apk" \
  -I "$PLATFORM/android.jar" \
  --manifest packaging/android/AndroidManifest.xml \
  --min-sdk-version 26 --target-sdk-version 35 \
  --version-code 1 --version-name "$VERSION"

mkdir -p "$WORK/classes"
javac -source 17 -target 17 -cp "$PLATFORM/android.jar" -d "$WORK/classes" \
  packaging/android/MainActivity.java
"$BT/d8" --lib "$PLATFORM/android.jar" --output "$WORK" \
  $(find "$WORK/classes" -name '*.class')
cd "$WORK" && zip -q unsigned.apk classes.dex && cd - >/dev/null

"$BT/zipalign" -f 4 "$WORK/unsigned.apk" "$WORK/aligned.apk"
if [ ! -f "$WORK/debug.keystore" ]; then
  keytool -genkeypair -keystore "$WORK/debug.keystore" -storepass android \
    -alias androiddebugkey -keypass android -keyalg RSA -keysize 2048 \
    -validity 10000 -dname "CN=MiniDeX Debug,O=Ruselmi,C=ID" >/dev/null 2>&1
fi
"$BT/apksigner" sign --ks "$WORK/debug.keystore" --ks-pass pass:android \
  --key-pass pass:android --out "$OUT/MiniDeX-${VERSION}.apk" "$WORK/aligned.apk"
"$BT/apksigner" verify --print-certs "$OUT/MiniDeX-${VERSION}.apk"
"$BT/aapt2" dump badging "$OUT/MiniDeX-${VERSION}.apk" | head -5
ls -lh "$OUT"
