#!/usr/bin/env sh
# MiniDeX GPLv3 — Android 17 super.img Strip & Repack Script
# Membutuhkan: lpunpack, lpmake, mkfs.erofs di Linux (root untuk loop mount).
#
# Perbaikan penting dibanding versi awal:
#  * Output RAW (bukan Android sparse): sparse tidak bisa langsung dipakai
#    sebagai block device crosvm/QEMU; magic sparse di awal file membuat
#    first_stage_init tidak menemukan metadata logical partition.
#  * Metadata A/B benar: --metadata-slots 3 dan partisi *_b berukuran 0
#    tetap dicatat di metadata (slotselect/OTA tidak kehilangan partisi).
#  * Ukuran grup tidak lagi sebesar seluruh device (metadata + alignment
#    1 MiB per partisi diperhitungkan).
#  * Repack EROFS memakai --file-contexts gabungan dari image asli +
#    --mount-point per partisi bila mkfs.erofs mendukungnya, supaya label
#    SELinux tidak bergantung pada xattr hasil cp semata.
#  * Strip lebih aman: provider inti (Telephony/Calendar/BlockedNumber),
#    ManagedProvisioning, EmergencyInfo, TeleService, font emoji, dan
#    suara UI tidak lagi dibuang; fragmen VINTF HAL yang dibuang ikut
#    dibersihkan supaya tidak ada deklarasi HAL tanpa implementasi.
#  * Opsi native bridge ARM (libndk_translation / Berberis) dari bundle
#    yang disediakan pengguna + verifikasi SHA-256. Lihat README:
#    biner translasi Google/Intel bersifat proprietary dan TIDAK
#    didistribusikan repo ini.
set -eu

SUPER_IMG="${1:-super.img}"
OUT_DIR="${2:-./out}"
# PROFILE=ultralight (default, keputusan Rayhan 2026-12-30): Android 17
# x86_64 ultra light — WebView dihapus, HAL stub minimalis dijaga
# (kamera V4L2, GNSS, Wi-Fi virtio, vibrator, sensor, keymint/
# gatekeeper nonsecure, audio, composer), HAL berat (BT/NFC/UWB/
# thread/IR/rild/contexthub/secure-element/dll) dibuang, EROFS zstd.
# PROFILE=complete: Android 17 x86_64 super
# minimal tapi lengkap — aplikasi bawaan/font/OAT tetap dirampingkan,
# tetapi seluruh HAL dijaga (kamera emulasi+V4L2, Bluetooth, GNSS,
# Wi-Fi+wpa_supplicant, NFC, UWB, vibrator, sensor/contexthub,
# keymint/gatekeeper, audio, graphics composer, radio/telephony).
# PROFILE=minimal: HAL hardware di atas ikut dibuang (paling kecil,
# fitur kamera/BT/GPS/Wi-Fi/NFC tidak tersedia untuk aplikasi).
PROFILE="${PROFILE:-ultralight}"
case "$PROFILE" in
  ultralight|complete|minimal) ;;
  *) echo "[ERR] PROFILE harus ultralight, complete, atau minimal" >&2; exit 1 ;;
esac
# WebView: dipertahankan di complete (banyak aplikasi membutuhkannya),
# dibuang di minimal kecuali STRIP_WEBVIEW diatur eksplisit.
if [ -z "${STRIP_WEBVIEW:-}" ]; then
  # Default: WebView dibuang di ultralight/minimal, dipertahankan di complete.
  # Bisa ditimpa eksplisit (STRIP_WEBVIEW=0) — Via/browser butuh WebView.
  if [ "$PROFILE" = "complete" ]; then STRIP_WEBVIEW=0; else STRIP_WEBVIEW=1; fi
fi
# Pengecilan WebView yang DIPERTAHANKAN (STRIP_WEBVIEW=0): buang .so ABI
# yang tidak ada di ro.product.cpu.abilist device (di Cuttlefish x86_64
# only abilist32 kosong, jadi lib/x86 138 MB .text = mati; file APK asli
# 330 MB), plus snapshot_blob_32.bin. APK berubah -> signature v2/v3
# basi, wajib zipalign -p 4 + apksigner sign ulang dengan keystore baru.
# Aman: config_webview_packages.xml di framework-res tidak memuat atribut
# signature, sehingga WebViewUpdateService.providerHasValidSignature
# menerima APK system apa pun (isSystemApp), dan paket ini tidak punya
# sharedUserId. Butuh paket Ubuntu zip, zipalign, apksigner (+ keytool
# dari default-jre); tanpa itu WebView dibiarkan utuh dengan WARN.
# WEBVIEW_SLIM=0 mematikan; WEBVIEW_KEEP_ABIS daftar ABI dipisah spasi.
WEBVIEW_SLIM="${WEBVIEW_SLIM:-1}"
WEBVIEW_KEEP_ABIS="${WEBVIEW_KEEP_ABIS:-x86_64}"
# GApps overlay (MindTheGapps x86_64): direktori berisi subdir
# system/ product/ system_ext/ vendor/ yang akan disalin ke partisi.
GAPPS_DIR="${GAPPS_DIR:-}"
# Prebuilt odex app/priv-app: dipertahankan untuk WebView secara default
# agar first boot tidak menjalankan dex2oat WebView (~11 menit).
# Nilai: webview (default) | all | 0.
KEEP_PREBUILT_ODEX="${KEEP_PREBUILT_ODEX:-webview}"
case "$PROFILE" in
  complete) OUT_NAME="super-slim-complete.img" ;;
  ultralight) OUT_NAME="super-slim-ultralight.img" ;;
  *) OUT_NAME="super-slim.img" ;;
esac
# Kompresi EROFS: lz4hc,12 semua profil. EROFS zstd terbukti TIDAK
# didukung kernel Cuttlefish (boot-test run 52742879800: mount /system
# ENOTSUPP), dan zstd-19 di EROFS
# terukur tidak praktis: run 52728991531 & 52732029521 >10-19 menit
# belum selesai meski --workers; zstd-19 dipakai untuk artifact .zst
# di workflow. Profil lain lz4hc,12. Timpa via EROFS_COMPRESS=...
if [ -z "${EROFS_COMPRESS:-}" ]; then
  if [ "$PROFILE" = "ultralight" ]; then EROFS_COMPRESS="lz4hc,12"; else EROFS_COMPRESS="lz4hc,12"; fi
fi
# SYSTEM_IMG_OVERRIDE: path system.img GSI x86_64 (RAW) untuk mengganti
# system_a Cuttlefish; vendor/odm/dlkm/boot/vbmeta tetap dari Cuttlefish.
SYSTEM_IMG_OVERRIDE="${SYSTEM_IMG_OVERRIDE:-}"
NATIVE_BRIDGE_BUNDLE="${NATIVE_BRIDGE_BUNDLE:-}"
NATIVE_BRIDGE_SHA256="${NATIVE_BRIDGE_SHA256:-}"
SOURCE_DATE_EPOCH="${SOURCE_DATE_EPOCH:-1704067200}"
WORK="$OUT_DIR/work"

if [ ! -f "$SUPER_IMG" ]; then
  echo "[ERR] File tidak ditemukan: $SUPER_IMG" >&2
  exit 1
fi

for bin in lpunpack lpmake mkfs.erofs; do
  if ! command -v "$bin" >/dev/null 2>&1; then
    echo "[ERR] Tool wajib tidak ditemukan: $bin" >&2
    exit 1
  fi
done

# --- Prasyarat pengecil WebView (opsional) ------------------------------
WEBVIEW_KEYSTORE="${WEBVIEW_KEYSTORE:-$WORK/webview-slim.keystore}"
SLIM_WEBVIEW_READY=0
if [ "$WEBVIEW_SLIM" = "1" ]; then
  missing=""
  for bin in zip zipalign apksigner keytool; do
    command -v "$bin" >/dev/null 2>&1 || missing="$missing $bin"
  done
  if [ -z "$missing" ]; then
    SLIM_WEBVIEW_READY=1
  else
    echo "[WARN] WebView tidak dikecilkan; alat kurang:$missing" >&2
    echo "       (Ubuntu: apt-get install zip zipalign apksigner)" >&2
  fi
fi

# --- Native bridge bundle: verifikasi sebelum menyentuh image -----------
BRIDGE_DIR=""
if [ -n "$NATIVE_BRIDGE_BUNDLE" ]; then
  if [ ! -f "$NATIVE_BRIDGE_BUNDLE" ]; then
    echo "[ERR] NATIVE_BRIDGE_BUNDLE tidak ditemukan: $NATIVE_BRIDGE_BUNDLE" >&2
    exit 1
  fi
  if [ -z "$NATIVE_BRIDGE_SHA256" ]; then
    echo "[ERR] NATIVE_BRIDGE_SHA256 wajib diisi bila bundle diberikan" >&2
    exit 1
  fi
  echo "$NATIVE_BRIDGE_SHA256  $NATIVE_BRIDGE_BUNDLE" | sha256sum -c - >/dev/null || {
    echo "[ERR] SHA-256 bundle native bridge tidak cocok" >&2
    exit 1
  }
  BRIDGE_DIR="$WORK/bridge"
  mkdir -p "$BRIDGE_DIR"
  case "$NATIVE_BRIDGE_BUNDLE" in
    *.tar.gz|*.tgz) tar -xzf "$NATIVE_BRIDGE_BUNDLE" -C "$BRIDGE_DIR" ;;
    *.tar)          tar -xf  "$NATIVE_BRIDGE_BUNDLE" -C "$BRIDGE_DIR" ;;
    *.zip)          unzip -oq "$NATIVE_BRIDGE_BUNDLE" -d "$BRIDGE_DIR" ;;
    *)
      echo "[ERR] Format bundle tidak dikenal (pakai .tar.gz/.tar/.zip)" >&2
      exit 1
      ;;
  esac
  # Tolak path traversal / symlink keluar dari bundle.
  if find "$BRIDGE_DIR" -type l | while read -r link; do
       target="$(readlink "$link")"
       case "$target" in /*|*../*) echo "bad:$link" ;; esac
     done | grep -q '^bad:'; then
    echo "[ERR] Bundle berisi symlink absolut/traversal" >&2
    exit 1
  fi
  # Normalisasi layout: terima system/ di root bundle, atau lib64/ di root.
  if [ ! -d "$BRIDGE_DIR/system" ] && [ -d "$BRIDGE_DIR/lib64" ]; then
    mkdir -p "$BRIDGE_DIR/system"
    for d in lib64 lib bin etc; do
      [ -d "$BRIDGE_DIR/$d" ] && mv "$BRIDGE_DIR/$d" "$BRIDGE_DIR/system/$d"
    done
  fi
  # Digitalis prebuilts: digitalis-prebuilts/system/... bila ada.
  if [ ! -d "$BRIDGE_DIR/system" ]; then
    found="$(find "$BRIDGE_DIR" -maxdepth 3 -type d -name system | head -n 1)"
    if [ -n "$found" ]; then
      mv "$found" "$BRIDGE_DIR/system"
    fi
  fi
  if [ ! -d "$BRIDGE_DIR/system/lib64" ]; then
    echo "[ERR] Bundle tidak punya system/lib64 (layout tidak dikenal)" >&2
    exit 1
  fi
fi

mkdir -p "$WORK/parts" "$WORK/mnt" "$WORK/stage" "$OUT_DIR/slim_parts"
rm -f "$OUT_DIR/slim_parts"/*.img

if [ "$SLIM_WEBVIEW_READY" = "1" ] && [ ! -f "$WEBVIEW_KEYSTORE" ]; then
  if ! keytool -genkeypair -keystore "$WEBVIEW_KEYSTORE" -storetype PKCS12 \
      -storepass android -keypass android -alias minidex-webview \
      -keyalg RSA -keysize 2048 -validity 10000 \
      -dname "CN=MiniDeX WebView Slim" >/dev/null 2>&1; then
    echo "[WARN] gagal membuat keystore WebView; WebView dibiarkan utuh" >&2
    SLIM_WEBVIEW_READY=0
  fi
fi

# Bersihkan mount yang tertinggal bila script gagal di tengah.
cleanup_mounts() {
  for m in "$WORK"/mnt/*; do
    [ -d "$m" ] || continue
    umount "$m" 2>/dev/null || true
  done
}
trap cleanup_mounts EXIT INT TERM

echo "[1/5] Unpack logical partitions dari $SUPER_IMG..."
lpunpack "$SUPER_IMG" "$WORK/parts"
ls -lh "$WORK/parts"

# Kecilkan APK WebView yang dipertahankan: buang lib ABI non-aktif
# (mis. lib/x86 32-bit di device x86_64-only) + snapshot 32-bit, lalu
# zipalign -p 4 dan re-sign (APK yang isinya diubah wajib signature baru).
slim_webview_apk() {
  apk="$1"
  [ -f "$apk" ] || return 0
  list="$WORK/wvapk.list.$$"
  unzip -Z1 "$apk" > "$list" 2>/dev/null || { rm -f "$list"; return 0; }
  drops=""
  for abi in x86 arm64-v8a armeabi-v7a armeabi mips mips64 riscv64; do
    case " $WEBVIEW_KEEP_ABIS " in *" $abi "*) continue ;; esac
    if grep -q "^lib/$abi/" "$list"; then
      drops="$drops lib/$abi/*"
    fi
  done
  if grep -q '^assets/snapshot_blob_32\.bin' "$list"; then
    drops="$drops assets/snapshot_blob_32.bin*"
  fi
  rm -f "$list"
  [ -n "$drops" ] || return 0
  before="$(stat -c%s "$apk")"
  # shellcheck disable=SC2086
  zip -q -d "$apk" $drops
  aligned="$apk.aligned.$$"
  signed="$apk.signed.$$"
  zipalign -f -p 4 "$apk" "$aligned"
  apksigner sign --ks "$WEBVIEW_KEYSTORE" --ks-pass pass:android \
    --key-pass pass:android --ks-key-alias minidex-webview \
    --min-sdk-version 33 --out "$signed" "$aligned"
  apksigner verify --min-sdk-version 33 "$signed" >/dev/null
  # Pertahankan mode/owner asli; SELinux label dipasang mkfs.erofs
  # lewat --file-contexts.
  chmod --reference="$apk" "$signed" 2>/dev/null || chmod 0644 "$signed"
  chown --reference="$apk" "$signed" 2>/dev/null || true
  mv -f "$signed" "$apk"
  rm -f "$aligned"
  after="$(stat -c%s "$apk")"
  echo "  [WEBVIEW] $(basename "$apk"): $((before / 1048576)) MB -> $((after / 1048576)) MB"
}

strip_tree() {
  ROOT="$1"
  # 1. APK bloat UI (provider inti & layanan sistem TIDAK dibuang:
  #    TelephonyProvider/CalendarProvider/BlockedNumberProvider/
  #    ManagedProvisioning/EmergencyInfo/TeleService dibutuhkan
  #    system_server & provisioning; membuangnya memicu crash loop).
  for rel in \
    media/bootanimation.zip \
    app/Camera2 \
    app/Gallery2 \
    app/Calendar \
    app/Contacts \
    app/messaging \
    app/LiveWallpapersPicker \
    app/SoundRecorder \
    app/Traceur \
    app/Stk \
    priv-app/Dialer \
    priv-app/Contacts \
    priv-app/Mms \
    priv-app/DeviceAsWebcam \
    priv-app/ThreadNetworkDemoApp \
    priv-app/AvatarPicker \
    priv-app/ThemePicker \
    priv-app/LiveWallpapersPicker \
    priv-app/DeviceDiagnostics \
    priv-app/ContactsPicker \
    priv-app/PrivateSpace \
    priv-app/BuiltInPrintService
  do
    rm -rf "${ROOT:?}/$rel" "$ROOT/system/$rel" "$ROOT/system_ext/$rel" "$ROOT/product/$rel"
  done

  # 2. Vendor APEX hardware: hanya dibuang di PROFILE=minimal.
  #    Di complete seluruh HAL dijaga agar aplikasi yang butuh
  #    kamera/Bluetooth/GNSS/Wi-Fi/NFC/UWB/vibrator/sensor/keymint/
  #    gatekeeper/audio/composer/radio tidak gagal fitur.
  if [ "$PROFILE" != "complete" ]; then
  #    Tetap simpan: light, ranchu composer, gatekeeper.nonsecure,
  #    keymint.rust_nonsecure, gralloc, vulkan.pastel, power, memtrack,
  #    thermal, boot, health, input.config, drm.clearkey, tethering.
  for apex in \
    com.google.emulated.camera.provider.hal.fastscenecycle.apex \
    com.google.emulated.camera.provider.hal.v4l2.apex \
    com.android.hardware.graphics.composer.drm_hwcomposer.apex \
    com.android.hardware.keymint.rust_cf_remote.apex \
    com.android.hardware.keymint.rust_cf_guest_trusty_nonsecure.apex \
    com.android.hardware.gatekeeper.cf_remote.apex \
    com.google.cf.rild.apex \
    com.android.hardware.gnss.apex \
    com.google.cf.bt.apex \
    com.android.hardware.uwb.apex \
    com.android.hardware.threadnetwork.apex \
    com.android.hardware.nfc.apex \
    com.google.cf.ir.apex \
    com.google.cf.oemlock.apex \
    com.android.hardware.weaver.cf.apex \
    com.google.cf.identity.apex \
    com.android.hardware.contexthub.apex \
    com.android.hardware.vibrator.apex \
    com.android.hardware.secure_element.apex \
    com.google.cf.confirmationui.apex \
    com.android.hardware.cas.apex \
    com.android.hardware.tetheroffload.apex \
    com.android.hardware.rebootescrow.apex \
    com.android.hardware.authsecret.apex \
    com.android.hardware.input.processor.apex \
    com.android.hardware.dumpstate.apex \
    com.google.emulated.camera.provider.hal.apex \
    com.google.cf.wpa_supplicant.apex \
    com.android.hardware.wifi.apex \
    com.google.cf.light.apex \
    com.google.cf.wifi.apex
  do
    if [ "$PROFILE" = "ultralight" ]; then
      # HAL stub minimalis yang DIJAGA: kamera V4L2 (webcam/gambar uji),
      # GNSS (koordinat tetap dari emulasi), Wi-Fi (virtio crosvm),
      # vibrator (no-op). Sensor multihal/keymint/gatekeeper nonsecure/
      # audio/composer ranchu memang tidak ada di daftar buang ini.
      case "$apex" in
        *camera.provider.hal.v4l2*|*hardware.gnss*|*hardware.wifi*|*cf.wifi*|*wpa_supplicant*|*hardware.vibrator*) continue ;;
      esac
    fi
    rm -f "$ROOT/apex/$apex" "$ROOT/vendor/apex/$apex"
  done

  # 2a. Fitur Bluetooth ikut dicabut saat APEX HAL BT (com.google.cf.bt)
  #     dibuang. APEX sistem com.android.bt wajib tetap ada (bootclasspath),
  #     dan aplikasi com.android.bluetooth auto-start bila PackageManager
  #     melaporkan FEATURE_BLUETOOTH; tanpa IBluetoothHci dari HAL BT ia
  #     crash-loop "HidlHci: assert failed: hci_ != nullptr" tiap boot
  #     (default bluetooth_on=true di SettingsProvider). Hapus deklarasi
  #     fitur android.hardware.bluetooth* di permission XML vendor/product.
  for pdir in "$ROOT/etc/permissions" "$ROOT/vendor/etc/permissions" \
              "$ROOT/system/etc/permissions" "$ROOT/system_ext/etc/permissions" \
              "$ROOT/product/etc/permissions"; do
    [ -d "$pdir" ] || continue
    find "$pdir" -maxdepth 1 -type f -name '*.xml' -exec \
      sed -i '/<feature name="android\.hardware\.bluetooth/d' {} +
  done

  fi

  # 2b. Fragmen VINTF untuk HAL yang dibuang harus ikut dibuang,
  #     kalau tidak hwservicemanager/vintf check melihat HAL terdeklarasi
  #     tanpa implementasi. Hanya di vendor/odm, bukan system.
  if [ "$PROFILE" != "complete" ]; then
  for vdir in "$ROOT/etc/vintf/manifest" "$ROOT/vendor/etc/vintf/manifest" \
              "$ROOT/odm/etc/vintf/manifest"; do
    [ -d "$vdir" ] || continue
    for pat in gnss bluetooth nfc uwb threadnetwork wpa_supplicant \
               camera.provider keymint.rust_cf gatekeeper.cf \
               oemlock weaver identity contexthub vibrator \
               secure_element confirmationui cas tetheroffload \
               rebootescrow authsecret dumpstate ir-service \
               light sensors biometrics fingerprint face \
               wifi-service wifi.supplicant; do
      if [ "$PROFILE" = "ultralight" ]; then
        case "$pat" in gnss|camera.provider|vibrator|wifi-service|wifi.supplicant|wpa_supplicant) continue ;; esac
      fi
      find "$vdir" -maxdepth 1 -type f -iname "*${pat}*.xml" -delete 2>/dev/null || true
    done
  done

  fi

  # 3. Init RC layanan hardware virtual (hanya minimal; complete menjaga
  #    sensor/face/fingerprint/GNSS/Bluetooth/NFC tetap hidup) yang memicu crash loop.
  #    Dibatasi ke vendor/odm etc/init supaya RC sistem tidak ikut terhapus.
  if [ "$PROFILE" != "complete" ]; then
  for idir in "$ROOT/etc/init" "$ROOT/vendor/etc/init" "$ROOT/odm/etc/init"; do
    [ -d "$idir" ] || continue
    # Hanya proses bila ini partisi vendor/odm (punya build.prop vendor
    # atau folder apex HAL); system/etc/init tidak disentuh.
    case "$idir" in
      */vendor/etc/init|*/odm/etc/init) ;;
      *)
        [ -d "$ROOT/apex" ] || [ -f "$ROOT/etc/vintf/manifest.xml" ] || continue
        ;;
    esac
    for pat in \
      android.hardware.sensors-service-multihal \
      face-default \
      fingerprint-default \
      motioncontext-service-default \
      seriallogging \
      modem_simulator \
      gnss \
      bluetooth \
      nfc \
      webrtc_operator
    do
      if [ "$PROFILE" = "ultralight" ]; then
        # Sensor diam + GNSS tetap hidup sebagai stub.
        case "$pat" in android.hardware.sensors-service-multihal|gnss) continue ;; esac
      fi
      find "$idir" -maxdepth 1 -type f -iname "*${pat}*.rc" -delete 2>/dev/null || true
    done
  done

  fi

  # 4. WebView penuh (~204 MB) hanya bila STRIP_WEBVIEW=1.
  #    Peringatan: config_webview_packages.xml tetap menunjuk paket ini;
  #    aplikasi yang memakai WebView akan gagal. Default sekarang 0.
  if [ "$STRIP_WEBVIEW" = "1" ]; then
    rm -rf "$ROOT/app/webview" "$ROOT/product/app/webview" "$ROOT/system/app/webview" \
           "$ROOT/system_ext/app/webview" "$ROOT/product/priv-app/webview"
    for pdir in "$ROOT/app" "$ROOT/priv-app" "$ROOT/product/app" \
                "$ROOT/product/priv-app" "$ROOT/system/app" \
                "$ROOT/system/priv-app" "$ROOT/system_ext/app" \
                "$ROOT/system_ext/priv-app"; do
      [ -d "$pdir" ] || continue
      find "$pdir" -maxdepth 1 \( -iname '*webview*' -o -iname 'Trichrome*' \) \
        -exec rm -rf {} + 2>/dev/null || true
    done
  fi

  # 4b. WebView dipertahankan (STRIP_WEBVIEW=0): kecilkan APK-nya tanpa
  #     mematikannya (buang lib/x86 32-bit dsb; lihat slim_webview_apk).
  if [ "$STRIP_WEBVIEW" != "1" ] && [ "$SLIM_WEBVIEW_READY" = "1" ]; then
    find "$ROOT" -maxdepth 7 -type f -name '*.apk' \
      \( -ipath '*/app/webview/*' -o -ipath '*/priv-app/webview/*' \
         -o -ipath '*/app/Trichrome*/*' \) 2>/dev/null |
    while IFS= read -r wvapk; do
      slim_webview_apk "$wvapk"
    done
  fi

  # 5. Whitelist font: simpan Roboto, emoji, simbol, mono, jam.
  #    Ultralight: NotoColorEmoji (terukur 206 MB!) + flags dibuang,
  #    emoji jadi tofu — harga ultra light, modul font opsional nanti.
  if [ "$PROFILE" = "ultralight" ]; then
    rm -f "$ROOT/fonts/NotoColorEmoji.ttf" "$ROOT/fonts/NotoColorEmojiFlags.ttf" \
          "$ROOT/system/fonts/NotoColorEmoji.ttf" "$ROOT/system/fonts/NotoColorEmojiFlags.ttf"
  fi
  #    Membuang NotoColorEmoji membuat emoji jadi tofu di seluruh UI.
  for fdir in "$ROOT/fonts" "$ROOT/system/fonts"; do
    if [ -d "$fdir" ]; then
      find "$fdir" -maxdepth 1 -type f ! \( \
        -name "Roboto*" -o \
        -name "DroidSans*" -o \
        -name "CutiveMono*" -o \
        -name "Clock*" -o \
        -name "NotoSans-Regular*" -o \
        -name "NotoSans-Bold*" -o \
        -name "NotoColorEmoji*" -o \
        -name "NotoSansSymbols*" -o \
        -name "*.xml" \
      \) -delete 2>/dev/null || true
    fi
  done

  # 6. Seluruh /system/apex/* dipertahankan agar BOOTCLASSPATH &
  #    SystemServiceRegistry di zygote64 tidak NoClassDefFoundError.

  # 7. OAT app/priv-app (dexopt ulang saat first boot), data TTS/srec.
  #    media/ TIDAK dibuang seluruhnya: suara UI/notifikasi dirujuk
  #    Settings; hanya bootanimation yang dibuang di langkah 1.
  for rdir in "$ROOT" "$ROOT/system" "$ROOT/system_ext" "$ROOT/product"; do
    rm -rf "$rdir/usr/srec" "$rdir/tts"
    for pdir in "$rdir/app" "$rdir/priv-app"; do
      [ -d "$pdir" ] || continue
      for appdir in "$pdir"/*; do
        [ -d "$appdir/oat" ] || continue
        case "$KEEP_PREBUILT_ODEX:$(basename "$appdir")" in
          all:*) continue ;;
          webview:*[Ww]eb[Vv]iew*|webview:Trichrome*)
            echo "  [KEEP] prebuilt odex $(basename "$appdir")"
            continue ;;
        esac
        rm -rf "$appdir/oat"
      done
    done
    for xapp in \
      'WallpaperBackup' \
      'LiveWallpapers*' \
      'BasicDreams' \
      'PhotoTable' \
      'EasterEgg'
    do
      for pdir in "$rdir/app" "$rdir/priv-app"; do
        if [ -d "$pdir" ]; then
          find "$pdir" -maxdepth 1 -name "$xapp" -exec rm -rf {} + 2>/dev/null || true
        fi
      done
    done
    if [ "$PROFILE" = "minimal" ]; then
      for xapp in 'CellBroadcast*' 'Tag' 'SimAppDialog' 'CarrierDefaultApp'; do
        for pdir in "$rdir/app" "$rdir/priv-app"; do
          if [ -d "$pdir" ]; then
            find "$pdir" -maxdepth 1 -name "$xapp" -exec rm -rf {} + 2>/dev/null || true
          fi
        done
      done
      rm -rf "$rdir/priv-app/ImsServiceEntitlement" \
             "$rdir/priv-app/QualifiedNetworksService"
    fi
    if [ "$PROFILE" = "ultralight" ]; then
      # Aplikasi bawaan non-inti (launcher+Settings+provider inti dijaga).
      for xapp in 'Browser*' 'QuickSearchBox' 'Music' 'Email' 'DeskClock' \
                  'Gallery*' 'PhotoPicker' 'PrintSpooler' 'WallpaperPicker*' \
                  'NfcNci' 'Bluetooth' 'CellBroadcast*' 'Tag' 'SimAppDialog' \
                  'CarrierDefaultApp'; do
        # EmergencyInfo/ManagedProvisioning/provider inti TIDAK dibuang:
        # membuangnya memicu crash loop system_server (lihat langkah 1).
        for pdir in "$rdir/app" "$rdir/priv-app"; do
          if [ -d "$pdir" ]; then
            find "$pdir" -maxdepth 1 -name "$xapp" -exec rm -rf {} + 2>/dev/null || true
          fi
        done
      done
      # TeleService DIJAGA: dibutuhkan system_server (langkah 1).
      rm -rf "$rdir/priv-app/ImsServiceEntitlement" \
             "$rdir/priv-app/QualifiedNetworksService" \
             "$rdir/media/audio/ringtones" "$rdir/media/audio/alarms" \
             "$rdir/media/audio/notifications"
      # APEX sistem non-inti (bukan bootclasspath inti; art/i18n/media/
      # swcodec/tethering/permission/wifi/mediaprovider dijaga).
      for xapp in 'CFSatelliteService' 'CarrierConfig' 'GbaService' \
                  'SelfieSegService' 'WallpaperCropper'; do
        rm -rf "$rdir/priv-app/$xapp" "$rdir/app/$xapp"
      done
      # APEX system_ext non-inti: VNDK lama, compos, biometrik virtual.
      for apex in com.android.vndk.v31.apex com.android.vndk.v32.apex \
                  com.android.vndk.v33.apex com.android.vndk.v34.apex \
                  com.android.hardware.biometrics.face.virtual.apex \
                  com.android.hardware.biometrics.fingerprint.virtual.apex; do
        rm -f "$ROOT/apex/$apex" "$ROOT/system/apex/$apex" "$rdir/apex/$apex"
      done
      for pdir in "$ROOT/etc/permissions" "$ROOT/vendor/etc/permissions" \
                  "$ROOT/system/etc/permissions" "$ROOT/system_ext/etc/permissions" \
                  "$ROOT/product/etc/permissions"; do
        [ -d "$pdir" ] || continue
        find "$pdir" -maxdepth 1 -type f \
          \( -iname "*fingerprint*.xml" -o -iname "*biometrics.face*.xml" \) \
          -delete 2>/dev/null || true
      done
      # APEX sistem lain (virt/bt/cellbroadcast/adservices/
      # healthfitness/ondevicepersonalization/nfcservices/webapp/
      # uwb/threadnetwork/compos) TIDAK dibuang: jar framework-nya
      # dirujuk static init SystemServiceRegistry; membuangnya ->
      # NoClassDefFoundError saat preload zygote, zygote loop
      # (bukti logcat run 52765785059). Pengecilan lewat isi APEX
      # menyusul, bukan hapus APEX utuh.
    fi
  done
}

# --- Pass 1: mount + copy semua partisi ---------------------------------
echo "[2/5] Copy partisi (preserve mode/owner/xattr/SELinux context)..."
ZERO_PARTS=""
for img in "$WORK/parts"/*.img; do
  [ -f "$img" ] || continue
  base="$(basename "$img" .img)"
  size="$(stat -c%s "$img")"
  if [ "$size" -eq 0 ]; then
    ZERO_PARTS="$ZERO_PARTS $base"
    continue
  fi
  mnt="$WORK/mnt/$base"
  stage="$WORK/stage/$base"
  mkdir -p "$mnt" "$stage"
  src_img="$img"
  if [ "$base" = "system_a" ] && [ -n "$SYSTEM_IMG_OVERRIDE" ]; then
    echo "  [GSI] system_a diganti dari $SYSTEM_IMG_OVERRIDE"
    src_img="$SYSTEM_IMG_OVERRIDE"
  fi
  if mount -o ro,loop "$src_img" "$mnt" 2>/dev/null; then
    cp -a --preserve=all "$mnt/." "$stage/"
    umount "$mnt"
  else
    case "$base" in
      system_a|vendor_a|system_ext_a|product_a)
        echo "[ERR] Partisi inti $base tidak bisa di-mount; berhenti" >&2
        echo "      (menyalin apa adanya akan menyembunyikan kerusakan)" >&2
        exit 1
        ;;
      *)
        echo "  [WARN] $base tidak bisa di-mount, disalin apa adanya"
        cp "$img" "$OUT_DIR/slim_parts/${base}.img"
        ;;
    esac
  fi
done

# --- GSI: cek VINTF + product/system_ext bawaan GSI ----------------------
if [ -n "$SYSTEM_IMG_OVERRIDE" ]; then
  echo "  [GSI] compatibility matrix GSI:"
  grep -h -m 5 -E 'level|version' \
    "$WORK/stage/system_a/system/etc/vintf/compatibility_matrix.xml" \
    2>/dev/null | head -5 || echo "    (tidak ditemukan)"
  echo "  [GSI] manifest vendor Cuttlefish:"
  grep -h -m 5 -E 'level|target-level' \
    "$WORK/stage/vendor_a/etc/vintf/manifest.xml" 2>/dev/null | head -5 || true
  grep -rh -m 3 'ro.vendor.build.version\|ro.board.api_level\|ro.vndk.version' \
    "$WORK/stage/vendor_a/build.prop" "$WORK/stage/vendor_a/etc/build.prop" \
    2>/dev/null || true
  grep -rh -m 3 'ro.build.version.sdk\|ro.build.version.release' \
    "$WORK/stage/system_a/system/build.prop" \
    "$WORK/stage/system_a/system/etc/build.prop" 2>/dev/null || true
  # Bila GSI membawa product/system_ext sendiri, partisi Cuttlefish
  # product/system_ext dibuang (jadi 0 byte di metadata) agar tidak
  # bentrok versi dengan system GSI dan ukuran turun.
  if [ -d "$WORK/stage/system_a/system/product" ]; then
    echo "  [GSI] product bawaan GSI ada; product_a Cuttlefish dibuang"
    rm -rf "$WORK/stage/product_a"
    ZERO_PARTS="$ZERO_PARTS product_a"
  fi
  if [ -d "$WORK/stage/system_a/system/system_ext" ]; then
    echo "  [GSI] system_ext bawaan GSI ada; system_ext_a Cuttlefish dibuang"
    rm -rf "$WORK/stage/system_ext_a"
    ZERO_PARTS="$ZERO_PARTS system_ext_a"
  fi
fi

# --- Gabungkan file_contexts dari image asli -----------------------------
CONTEXTS="$WORK/file_contexts.merged"
: > "$CONTEXTS"
for ctx in \
  "$WORK/stage/system_a/system/etc/selinux/plat_file_contexts" \
  "$WORK/stage/system_ext_a/etc/selinux/system_ext_file_contexts" \
  "$WORK/stage/product_a/etc/selinux/product_file_contexts" \
  "$WORK/stage/vendor_a/etc/selinux/vendor_file_contexts" \
  "$WORK/stage/odm_a/etc/selinux/odm_file_contexts"
do
  [ -f "$ctx" ] && cat "$ctx" >> "$CONTEXTS"
done
# Label untuk berkas native bridge yang mungkin ditambahkan.
cat >> "$CONTEXTS" <<'EOF'
/system/lib64/libndk_translation\.so u:object_r:system_lib_file:s0
/system/lib64/libberberis_arm64\.so u:object_r:system_lib_file:s0
/system/lib/libndk_translation\.so u:object_r:system_lib_file:s0
/system/lib/libberberis_arm\.so u:object_r:system_lib_file:s0
/system/lib64/arm64(/.*)? u:object_r:system_lib_file:s0
/system/lib/arm(/.*)? u:object_r:system_lib_file:s0
/system/etc/binfmt_misc(/.*)? u:object_r:system_file:s0
/system/etc/ld\.config\.arm64\.txt u:object_r:system_file:s0
/system/etc/ld\.config\.arm\.txt u:object_r:system_file:s0
/system/etc/init/nativebridge\.rc u:object_r:system_file:s0
EOF
USE_CONTEXTS=0
if [ -s "$CONTEXTS" ] && mkfs.erofs --help 2>&1 | grep -q -- '--file-contexts'; then
  USE_CONTEXTS=1
  echo "  file_contexts gabungan: $(wc -l < "$CONTEXTS") baris"
else
  echo "  [WARN] mkfs.erofs tanpa --file-contexts; label mengandalkan xattr cp"
fi

mount_point_for() {
  case "$1" in
    system_a) echo "/" ;;
    system_b) echo "/system_other" ;;
    vendor_a|vendor_b) echo "/vendor" ;;
    product_a|product_b) echo "/product" ;;
    system_ext_a|system_ext_b) echo "/system_ext" ;;
    odm_a|odm_b) echo "/odm" ;;
    vendor_dlkm_a|vendor_dlkm_b) echo "/vendor_dlkm" ;;
    odm_dlkm_a|odm_dlkm_b) echo "/odm_dlkm" ;;
    system_dlkm_a|system_dlkm_b) echo "/system_dlkm" ;;
    *) echo "/" ;;
  esac
}

# --- Native bridge: pasang ke stage system_a ------------------------------
elf_machine() {
  # Cetak e_machine (byte 18-19 little-endian) sebagai desimal, atau kosong.
  od -An -tu1 -j 18 -N 2 "$1" 2>/dev/null | awk '{print $1 + $2 * 256}'
}

set_prop() {
  # set_prop FILE KEY VALUE — ganti atau tambah, tanpa duplikat.
  file="$1"; key="$2"; value="$3"
  [ -f "$file" ] || return 0
  tmp="$file.tmp.$$"
  grep -v "^${key}=" "$file" > "$tmp" || true
  echo "${key}=${value}" >> "$tmp"
  cat "$tmp" > "$file"
  rm -f "$tmp"
}

append_abilist() {
  # append_abilist FILE KEY ABI — tambahkan ABI bila belum ada.
  file="$1"; key="$2"; abi="$3"
  [ -f "$file" ] || return 0
  current="$(grep "^${key}=" "$file" | tail -n 1 | cut -d= -f2-)"
  case ",$current," in
    *",$abi,"*) return 0 ;;
  esac
  if [ -n "$current" ]; then
    set_prop "$file" "$key" "$current,$abi"
  else
    # Kunci tidak didefinisikan di propfile ini (mungkin di partisi lain):
    # jangan menulis nilai tunggal — itu menimpa abilist asli (x86_64 hilang
    # -> PackageManager gagal scan APK ber-lib x86_64, error -113).
    return 0
  fi
}

install_native_bridge() {
  sysroot="$WORK/stage/system_a/system"
  [ -d "$sysroot" ] || sysroot="$WORK/stage/system_a"
  bridge_so=""
  for cand in libndk_translation.so libberberis_arm64.so; do
    if [ -f "$BRIDGE_DIR/system/lib64/$cand" ]; then
      bridge_so="$cand"
      break
    fi
  done
  if [ -z "$bridge_so" ]; then
    echo "[ERR] Bundle tidak berisi lib64/libndk_translation.so atau" >&2
    echo "      lib64/libberberis_arm64.so" >&2
    exit 1
  fi
  machine="$(elf_machine "$BRIDGE_DIR/system/lib64/$bridge_so")"
  if [ "$machine" != "62" ]; then
    echo "[ERR] $bridge_so bukan ELF x86_64 (e_machine=$machine)" >&2
    exit 1
  fi
  has_arm64_guest=0
  has_arm32_guest=0
  [ -d "$BRIDGE_DIR/system/lib64/arm64" ] && has_arm64_guest=1
  [ -d "$BRIDGE_DIR/system/lib/arm" ] && has_arm32_guest=1
  if [ "$has_arm64_guest" -eq 0 ]; then
    echo "[WARN] Bundle tanpa system/lib64/arm64 (guest libs ARM64);"
    echo "       APK ARM kemungkinan gagal memuat libc guest."
  fi
  echo "  Native bridge: $bridge_so (guest arm64=$has_arm64_guest arm32=$has_arm32_guest)"
  cp -a "$BRIDGE_DIR/system/." "$sysroot/"
  # Mode yang benar terlepas dari mode di bundle.
  find "$sysroot/lib64" "$sysroot/lib" -maxdepth 2 -type f -name '*.so' \
    -exec chmod 0644 {} + 2>/dev/null || true
  if [ -d "$sysroot/bin" ]; then
    find "$sysroot/bin" -maxdepth 1 -type f \
      \( -name 'arm64_*' -o -name 'arm_*' -o -name '*berberis*' \) \
      -exec chmod 0755 {} + 2>/dev/null || true
  fi
  # Properti di build.prop (ro.* tidak bisa diubah dari init rc).
  for propfile in "$sysroot/build.prop" "$sysroot/etc/build.prop"; do
    [ -f "$propfile" ] || continue
    set_prop "$propfile" ro.dalvik.vm.native.bridge "$bridge_so"
    set_prop "$propfile" ro.enable.native.bridge.exec 1
    set_prop "$propfile" ro.dalvik.vm.isa.arm64 x86_64
    append_abilist "$propfile" ro.product.cpu.abilist64 arm64-v8a
    append_abilist "$propfile" ro.product.cpu.abilist arm64-v8a
    if [ "$has_arm32_guest" -eq 1 ]; then
      set_prop "$propfile" ro.dalvik.vm.isa.arm x86
      append_abilist "$propfile" ro.product.cpu.abilist32 armeabi-v7a
      append_abilist "$propfile" ro.product.cpu.abilist32 armeabi
      append_abilist "$propfile" ro.product.cpu.abilist armeabi-v7a
      append_abilist "$propfile" ro.product.cpu.abilist armeabi
    fi
  done
  # Init rc: persist prop + registrasi binfmt_misc hanya bila bundle
  # menyediakan berkas register-nya (tidak mengarang interpreter).
  mkdir -p "$sysroot/etc/init"
  {
    echo "# MiniDeX: native bridge ARM (bundle pengguna, lihat README)"
    echo "on early-init"
    echo "    mount binfmt_misc binfmt_misc /proc/sys/fs/binfmt_misc"
    echo ""
    echo "on boot"
    echo "    setprop persist.sys.nativebridge 1"
    if [ -d "$sysroot/etc/binfmt_misc" ]; then
      echo ""
      echo "on property:ro.enable.native.bridge.exec=1"
      for reg in "$sysroot"/etc/binfmt_misc/*; do
        [ -f "$reg" ] || continue
        echo "    copy /system/etc/binfmt_misc/$(basename "$reg") /proc/sys/fs/binfmt_misc/register"
      done
    fi
  } > "$sysroot/etc/init/nativebridge.rc"
  chmod 0644 "$sysroot/etc/init/nativebridge.rc"
  # MiniDeX: retry probe virtio-gpu bila capset gfxstream belum siap dalam
  # batas tunggu kernel (5 dtk) — race init Vulkan host pada mode hardware.
  cat > "$sysroot/etc/init/virtio-gpu-retry.rc" <<'EOF'
service virtio-gpu-retry /system/bin/virtio-gpu-retry.sh
    class late_start
    user root
    group root system
    oneshot
    disabled

on late-init
    start virtio-gpu-retry
EOF
  chmod 0644 "$sysroot/etc/init/virtio-gpu-retry.rc"
  cat > "$sysroot/bin/virtio-gpu-retry.sh" <<'EOF'
#!/system/bin/sh
D=/sys/bus/virtio/drivers/virtio_gpu
i=0
while [ $i -lt 10 ]; do
  if dmesg | grep -q "cap set 0"; then exit 0; fi
  for v in $(ls $D 2>/dev/null | grep '^virtio'); do
    echo "$v" > "$D/unbind" 2>/dev/null
    echo "$v" > "$D/bind" 2>/dev/null
  done
  i=$((i + 1))
  sleep 1
done
EOF
  chmod 0755 "$sysroot/bin/virtio-gpu-retry.sh"
}

# Fstab default untuk boot HAL/vold (ReadDefaultFstab mencari
# /vendor/etc/fstab.<hardware>); ramdisk Cuttlefish tidak membawanya
# karena aslinya dari DT bootloader. Tanpa ini vendor.boot-default
# abort dan vold menunggu IBootControl selamanya (run 52744097272).
write_fstab() {
  for dir in "$WORK/stage/vendor_a/etc" "$WORK/stage/system_a/system/etc"; do
    [ -d "$dir" ] || continue
    cat > "$dir/fstab.cutf_cvm" <<'EOF'
system /system erofs ro wait,slotselect,logical,first_stage_mount
system_ext /system_ext erofs ro wait,slotselect,logical,first_stage_mount
product /product erofs ro wait,slotselect,logical,first_stage_mount
vendor /vendor erofs ro wait,slotselect,logical,first_stage_mount
odm /odm erofs ro wait,slotselect,logical,first_stage_mount
vendor_dlkm /vendor_dlkm erofs ro wait,slotselect,logical,first_stage_mount
system_dlkm /system_dlkm erofs ro wait,slotselect,logical,first_stage_mount
odm_dlkm /odm_dlkm erofs ro wait,slotselect,logical,first_stage_mount
/dev/block/by-name/metadata /metadata ext4 noatime,nosuid,nodev,discard wait,formattable,first_stage_mount
/dev/block/by-name/userdata /data ext4 noatime,nosuid,nodev,barrier=1,data=ordered,discard wait,check,formattable,quota,reservedsize=128M
/dev/block/by-name/misc /misc emmc defaults defaults
EOF
    chmod 0644 "$dir/fstab.cutf_cvm"
  done
}
write_fstab
# HAL host Cuttlefish yang butuh device host (vsock/hvc8/hvc9/sensors
# control/oemlock) tidak ada di crosvm polos: crash-loop SIGABRT tiap
# ~5 detik (tombstone run 52763060259: sensors "Could not connect to
# sensors control", threadnetwork node_id=0, uwb /dev/hvc9,
# confirmationui /dev/hvc8, light permission, oemlock, nfc, bt_hci,
# seriallogging). Stop agar tidak loop; stub pengganti menyusul.
# JANGAN suntik stdio_to_kmsg ke zygote: fd /dev/kmsg_debug tidak
# allowlisted untuk system_server -> JNI FatalError saat
# forkSystemServer, zygote loop (akar masalah run 52763060259).
cat > "$WORK/stage/vendor_a/etc/init/minidex-host-hal.rc" <<'EOF'
on early-init
    stop vendor.sensors-hal-multihal
    stop vendor.threadnetwork_hal
    stop vendor.uwb_hal
    stop vendor.light-cuttlefish
    stop vendor.confirmationui_default
    stop vendor.oemlock_default
    stop nfc_hal_service
    stop bt_hci
    stop seriallogging

on post-fs-data
    stop vendor.sensors-hal-multihal
    stop vendor.threadnetwork_hal
    stop vendor.uwb_hal
    stop vendor.light-cuttlefish
    stop vendor.confirmationui_default
    stop vendor.oemlock_default
    stop nfc_hal_service
    stop bt_hci
    stop seriallogging
EOF
chmod 0644 "$WORK/stage/vendor_a/etc/init/minidex-host-hal.rc"

# --- Dexopt first-boot cepat ---------------------------------------------
# Filter verify hanya memverifikasi bytecode (tanpa AOT). Default AOSP
# sebenarnya verify untuk first-boot, tapi build.prop GSI/product bisa
# menimpanya; tulis eksplisit di semua build.prop/prop.default. Background
# dexopt dimatikan agar tidak berebut CPU setelah boot.
tune_dexopt() {
  for pf in $(find "$WORK/stage" -maxdepth 5 -type f \
      \( -name build.prop -o -name prop.default \) 2>/dev/null); do
    for kv in \
      pm.dexopt.first-boot=verify \
      pm.dexopt.boot-after-ota=verify \
      pm.dexopt.boot-after-mainline-update=verify \
      pm.dexopt.install=verify \
      pm.dexopt.bg-dexopt=verify \
      pm.dexopt.disable_bg_dexopt=true \
      dalvik.vm.dex2oat-filter=verify \
      dalvik.vm.image-dex2oat-filter=verify
    do
      set_prop "$pf" "${kv%%=*}" "${kv#*=}"
    done
  done
}
tune_dexopt

# --- GApps overlay (MindTheGapps) ----------------------------------------
apply_gapps_overlay() {
  [ -n "$GAPPS_DIR" ] && [ -d "$GAPPS_DIR" ] || return 0
  for part_dir in "$GAPPS_DIR"/*; do
    [ -d "$part_dir" ] || continue
    p="$(basename "$part_dir")"
    case "$p" in
      system)
        st_dir="$WORK/stage/system_a"
        [ -d "$st_dir/system" ] && st_dir="$st_dir/system"
        ;;
      product) st_dir="$WORK/stage/product_a" ;;
      system_ext) st_dir="$WORK/stage/system_ext_a" ;;
      vendor) st_dir="$WORK/stage/vendor_a" ;;
      *) continue ;;
    esac
    [ -d "$st_dir" ] || continue
    cp -a "$part_dir/." "$st_dir/" || true
    echo "  [GAPPS] $p -> $st_dir ($(du -sh "$st_dir" | cut -f1))"
  done
}
apply_gapps_overlay

# --- Pass 2: strip + repack ----------------------------------------------
echo "[3/5] Strip dan repack tiap partisi ke EROFS ($EROFS_COMPRESS)..."
for stage in "$WORK/stage"/*; do
  [ -d "$stage" ] || continue
  base="$(basename "$stage")"
  [ -f "$OUT_DIR/slim_parts/${base}.img" ] && continue
  strip_tree "$stage"
  echo "  [SIZE] $base subdir terbesar:"
  du -sh "$stage"/* 2>/dev/null | sort -rh | head -8 | sed 's/^/    /' || true
  if [ -d "$stage/system" ]; then
    du -sh "$stage"/system/* 2>/dev/null | sort -rh | head -15 | sed 's/^/    /' || true
    du -sh "$stage"/system/apex/* "$stage"/system/app/* "$stage"/system/priv-app/* "$stage"/system/fonts/* 2>/dev/null | sort -rh | head -25 | sed 's/^/    /' || true
  fi
  if [ "$base" = "system_a" ] && [ -n "$BRIDGE_DIR" ]; then
    install_native_bridge
  fi
  out_img="$OUT_DIR/slim_parts/${base}.img"
  # zstd-19 satu thread sangat lambat (run 52728991531 >18 menit belum
  # selesai); pakai --workers bila mkfs.erofs mendukungnya.
  WORKERS=""
  if mkfs.erofs --help 2>&1 | grep -q -- '--workers'; then
    WORKERS="--workers=$(nproc 2>/dev/null || echo 4)"
  fi
  if [ "$USE_CONTEXTS" -eq 1 ]; then
    # shellcheck disable=SC2086
    mkfs.erofs -z"$EROFS_COMPRESS" $WORKERS -T "$SOURCE_DATE_EPOCH" \
      --mount-point="$(mount_point_for "$base")" \
      --file-contexts="$CONTEXTS" \
      "$out_img" "$stage"
  else
    # shellcheck disable=SC2086
    mkfs.erofs -z"$EROFS_COMPRESS" $WORKERS -T "$SOURCE_DATE_EPOCH" "$out_img" "$stage"
  fi
  echo "  [OK] $base -> $(du -h "$out_img" | cut -f1)"
done

# --- Susun super RAW -------------------------------------------------------
echo "[4/5] Menyusun $OUT_NAME RAW (PROFILE=$PROFILE) dengan lpmake..."
TOTAL_BYTES=0
PART_COUNT=0
LP_ARGS=""
for img in "$OUT_DIR/slim_parts"/*.img; do
  [ -f "$img" ] || continue
  name="$(basename "$img" .img)"
  sz="$(stat -c%s "$img")"
  TOTAL_BYTES=$((TOTAL_BYTES + sz))
  PART_COUNT=$((PART_COUNT + 1))
  LP_ARGS="$LP_ARGS --partition ${name}:readonly:${sz}:main --image ${name}=${img}"
done
# Partisi *_b berukuran 0 tetap dicatat (A/B slotselect & OTA).
for name in $ZERO_PARTS; do
  LP_ARGS="$LP_ARGS --partition ${name}:readonly:0:main"
done

# Device: isi + alignment 1 MiB per partisi + metadata (3 slot x 64 KiB
# + geometry) dibulatkan ke 4 MiB. Grup maksimum = device - 4 MiB awal
# (bukan sebesar device; itu melanggar ruang metadata).
ALIGN=$((4 * 1024 * 1024))
NEED=$((TOTAL_BYTES + PART_COUNT * 1024 * 1024 + 8 * 1024 * 1024))
DEV_SIZE=$(((NEED + ALIGN - 1) / ALIGN * ALIGN))
GROUP_SIZE=$((DEV_SIZE - ALIGN))

# shellcheck disable=SC2086
lpmake \
  --metadata-size 65536 \
  --super-name super \
  --metadata-slots 3 \
  --device super:"$DEV_SIZE" \
  --group main:"$GROUP_SIZE" \
  $LP_ARGS \
  --output "$OUT_DIR/$OUT_NAME"

# Verifikasi: bukan sparse, metadata terbaca.
magic="$(od -An -tx1 -N 4 "$OUT_DIR/$OUT_NAME" | tr -d ' \n')"
if [ "$magic" = "3aff26ed" ]; then
  echo "[ERR] Output masih Android sparse; seharusnya RAW" >&2
  exit 1
fi
if command -v lpdump >/dev/null 2>&1; then
  lpdump "$OUT_DIR/$OUT_NAME" > "$OUT_DIR/lpdump.txt"
  echo "  lpdump OK -> $OUT_DIR/lpdump.txt"
fi

echo "[5/5] Selesai!"
ls -lh "$SUPER_IMG" "$OUT_DIR/$OUT_NAME"
echo "Catatan: $OUT_NAME adalah RAW (siap --block crosvm/QEMU)."
echo "vbmeta lama tidak lagi cocok dengan hash partisi baru; boot butuh"
echo "vbmeta dengan verity/verification dinonaktifkan (flags 3) atau"
echo "androidboot.veritymode=disabled + verifiedbootstate=orange."
