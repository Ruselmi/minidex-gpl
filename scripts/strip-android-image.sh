#!/usr/bin/env sh
# MiniDeX GPLv3 — Android 17 super.img Strip & Repack Script
# Membutuhkan: lpunpack, lpmake, mkfs.erofs, e2fsck (opsional) di Linux.
set -eu

SUPER_IMG="${1:-super.img}"
OUT_DIR="${2:-./out}"
STRIP_WEBVIEW="${STRIP_WEBVIEW:-1}"
WORK="$OUT_DIR/work"

if [ ! -f "$SUPER_IMG" ]; then
  echo "[ERR] File tidak ditemukan: $SUPER_IMG"
  exit 1
fi

for bin in lpunpack lpmake mkfs.erofs; do
  if ! command -v "$bin" >/dev/null 2>&1; then
    echo "[ERR] Tool wajib tidak ditemukan: $bin"
    exit 1
  fi
done

mkdir -p "$WORK/parts" "$WORK/mnt" "$OUT_DIR/slim_parts"

echo "[1/4] Unpack logical partitions dari $SUPER_IMG..."
lpunpack "$SUPER_IMG" "$WORK/parts"
ls -lh "$WORK/parts"

strip_tree() {
  ROOT="$1"
  # 1. Hapus media/bootanim & APK bloat (sisakan Settings, SystemUI, Launcher3QuickStep,
  #    DocumentsUI, DeskClock, LatinIME, PackageInstaller, PermissionController, webview, Shell)
  for rel in \
    media/audio \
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
    priv-app/EmergencyInfo \
    priv-app/Dialer \
    priv-app/Contacts \
    priv-app/Mms \
    priv-app/TeleService \
    priv-app/ManagedProvisioning \
    priv-app/DeviceAsWebcam \
    priv-app/ImsServiceEntitlement \
    priv-app/ThreadNetworkDemoApp \
    priv-app/AvatarPicker \
    priv-app/ThemePicker \
    priv-app/LiveWallpapersPicker \
    priv-app/DeviceDiagnostics \
    priv-app/ContactsPicker \
    priv-app/QualifiedNetworksService \
    priv-app/PrivateSpace \
    priv-app/BuiltInPrintService
  do
    rm -rf "$ROOT/$rel" "$ROOT/system/$rel" "$ROOT/system_ext/$rel" "$ROOT/product/$rel"
  done

  # 2. Hapus vendor APEX hardware yang tidak dipakai di crosvm WHPX (~100+ MB hemat!)
  #    Tetap simpan: light, ranchu composer, gatekeeper.nonsecure, keymint.rust_nonsecure,
  #    gralloc, vulkan.pastel, power, memtrack, thermal, boot, health, input.config, drm.clearkey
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
    com.android.hardware.npu.cf.apex \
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
    com.google.cf.wifi.apex
  do
    rm -f "$ROOT/apex/$apex" "$ROOT/vendor/apex/$apex"
  done

  # 3. Nonaktifkan init RC layanan hardware virtual HP yang memicu SIGABRT / crash loop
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
    find "$ROOT" -type f -path "*etc/init/*" -iname "*${pat}*.rc" -delete 2>/dev/null || true
  done

  # 4. Tahap 2: Hapus WebView penuh (204 MB) bila STRIP_WEBVIEW=1
  if [ "$STRIP_WEBVIEW" = "1" ]; then
    rm -rf "$ROOT/app/webview" "$ROOT/product/app/webview" "$ROOT/system/app/webview"
  fi

  # 5. Tahap 2: Hapus font CJK & non-Latin berat (sisakan Roboto, DroidSans, NotoSans Latin, Emoji, Clock, fonts.xml)
  for fdir in "$ROOT/fonts" "$ROOT/system/fonts"; do
    if [ -d "$fdir" ]; then
      find "$fdir" -maxdepth 1 -type f \( \
        -name "NotoSansCJK*" -o \
        -name "NotoSerifCJK*" -o \
        -name "NotoSerif*" -o \
        -name "NotoSansMyanmar*" -o \
        -name "NotoSansDevanagari*" -o \
        -name "NotoSansBengali*" -o \
        -name "NotoSansTamil*" -o \
        -name "NotoSansTelugu*" -o \
        -name "NotoSansKannada*" -o \
        -name "NotoSansMalayalam*" -o \
        -name "NotoSansGujarati*" -o \
        -name "NotoSansGurmukhi*" -o \
        -name "NotoSansOriya*" -o \
        -name "NotoSansSinhala*" -o \
        -name "NotoSansThai*" -o \
        -name "NotoSansKhmer*" -o \
        -name "NotoSansLao*" -o \
        -name "NotoSansTibetan*" -o \
        -name "NotoSansEthiopic*" -o \
        -name "NotoSansGeorgian*" -o \
        -name "NotoSansArmenian*" -o \
        -name "NotoSansHebrew*" -o \
        -name "NotoSansArabic*" -o \
        -name "NotoNaskhArabic*" -o \
        -name "NotoSansSymbols*" \
      \) -delete 2>/dev/null || true
    fi
  done

  # 6. Tahap 2: Hapus /system/apex non-inti (AdServices, Personalization, BT, UWB, Virt, CellBroadcast, dll.)
  for adir in "$ROOT/apex" "$ROOT/system/apex" "$ROOT/system_ext/apex"; do
    if [ -d "$adir" ]; then
      for sapex in \
        com.android.adservices* \
        com.android.ondevicepersonalization* \
        com.android.healthfitness* \
        com.android.cellbroadcast* \
        com.android.btservices* \
        com.android.bt* \
        com.android.uwb* \
        com.android.virt* \
        com.android.rkpd* \
        com.android.devicelock* \
        com.android.nfcservices* \
        com.android.profiling* \
        com.android.appsearch* \
        com.android.compos* \
        com.android.scheduling* \
        com.android.crashrecovery* \
        com.android.nfc* \
        com.android.wifi* \
        com.android.tethering*
      do
        rm -rf "$adir/$sapex"
      done
    fi
  done

  # 7. Tahap 3 (Ekstrem): Hapus OAT app/priv-app, data suara/hiphenasi, & app telepon/backup
  #    (Tetap simpan /system/framework/*.art/*.oat & /system/usr/icu untuk boot zygote!)
  for rdir in "$ROOT" "$ROOT/system" "$ROOT/system_ext" "$ROOT/product"; do
    rm -rf "$rdir/usr/hyphen-data" "$rdir/usr/srec" "$rdir/tts" "$rdir/media"
    for pdir in "$rdir/app" "$rdir/priv-app"; do
      if [ -d "$pdir" ]; then
        rm -rf "$pdir"/*/oat
      fi
    done
    for xapp in \
      BackupRestoreConfirmation \
      CallLogBackup \
      BlockedNumberProvider \
      CalendarProvider \
      CellBroadcast* \
      TelephonyProvider \
      Tag \
      SimAppDialog \
      CarrierDefaultApp \
      WallpaperBackup \
      LiveWallpapers* \
      BasicDreams \
      PhotoTable \
      EasterEgg
    do
      rm -rf "$rdir/app/$xapp" "$rdir/priv-app/$xapp"
    done
  done
}

echo "[2/4] Copy, strip, dan repack tiap partisi ke EROFS (lz4hc,12)..."
for img in "$WORK/parts"/*.img; do
  [ -f "$img" ] || continue
  base="$(basename "$img" .img)"
  size="$(stat -c%s "$img")"
  if [ "$size" -eq 0 ]; then
    continue
  fi
  mnt="$WORK/mnt/$base"
  stage="$WORK/stage/$base"
  mkdir -p "$mnt" "$stage"
  if mount -o ro,loop "$img" "$mnt" 2>/dev/null; then
    cp -a "$mnt/." "$stage/"
    umount "$mnt"
    strip_tree "$stage"
    if [ "$base" = "system_a" ]; then
      echo "  [AUDIT] Top 15 consumers di system_a:"
      du -sm "$stage"/system/* "$stage"/system/apex/* 2>/dev/null | sort -rn | head -n 15 || true
    fi
    out_img="$OUT_DIR/slim_parts/${base}.img"
    mkfs.erofs -zlz4hc,12 "$out_img" "$stage"
    echo "  [OK] $base -> $(du -h "$out_img" | cut -f1)"
  else
    cp "$img" "$OUT_DIR/slim_parts/${base}.img"
    echo "  [COPY] $base (tidak dapat di-mount loop, disalin apa adanya)"
  fi
done

echo "[3/4] Menyusun super-slim.img dengan lpmake..."
TOTAL_BYTES=0
LP_ARGS=""
for img in "$OUT_DIR/slim_parts"/*.img; do
  [ -f "$img" ] || continue
  name="$(basename "$img" .img)"
  sz="$(stat -c%s "$img")"
  TOTAL_BYTES=$((TOTAL_BYTES + sz))
  LP_ARGS="$LP_ARGS --partition ${name}:readonly:${sz}:main --image ${name}=${img}"
done

# Tambah overhead metadata 64 MiB dan bulatkan ke kelipatan 4 MiB
ALIGN=$((4 * 1024 * 1024))
DEV_SIZE=$((((TOTAL_BYTES + 64 * 1024 * 1024) + ALIGN - 1) / ALIGN * ALIGN))

# shellcheck disable=SC2086
lpmake \
  --metadata-size 65536 \
  --super-name super \
  --metadata-slots 2 \
  --device super:"$DEV_SIZE" \
  --group main:"$DEV_SIZE" \
  --sparse \
  $LP_ARGS \
  --output "$OUT_DIR/super-slim.img"

echo "[4/4] Selesai!"
ls -lh "$SUPER_IMG" "$OUT_DIR/super-slim.img"
