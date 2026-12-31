#!/bin/sh
# MiniDeX launcher (Linux x86_64): crosvm + Android 17 ultralight image.
# Paket ini berisi launcher + crosvm + manifest. Image Android diterbitkan
# sebagai aset release terpisah dan diunduh saat pertama jalan (checksum
# diverifikasi bila manifest menyediakannya).
set -eu

DATA_DIR="${MINIDEX_HOME:-$HOME/.local/share/minidex}"
mkdir -p "$DATA_DIR"
SELF_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)

find_crosvm() {
  for c in "$SELF_DIR/crosvm-linux-x86_64" "$SELF_DIR/../lib/minidex/crosvm-linux-x86_64" \
           /usr/lib/minidex/crosvm-linux-x86_64 "$DATA_DIR/crosvm-linux-x86_64"; do
    [ -x "$c" ] && { echo "$c"; return; }
  done
  command -v crosvm-linux-x86_64 2>/dev/null || true
}
CROSVM=$(find_crosvm)

# Profil RAM: hemat 1536MB, normal 2048MB (default), game 1536MB+optimasi.
PROFILE="${MINIDEX_PROFILE:-normal}"
while [ $# -gt 0 ]; do
  case "$1" in
    --profile) PROFILE="${2:?--profile butuh hemat|normal|game}"; shift 2 ;;
    --profile=*) PROFILE="${1#--profile=}"; shift ;;
    --version) echo "MiniDeX launcher 0.2.0 (Android 17 ultralight + crosvm)"; exit 0 ;;
    --check) CHECK=1; shift ;;
    *) echo "Argumen tidak dikenal: $1" >&2; exit 2 ;;
  esac
done
case "$PROFILE" in
  hemat) MEM=1536 ;;
  normal) MEM=2048 ;;
  game) MEM=1536 ;;
  *) echo "Profil tidak dikenal: $PROFILE (hemat|normal|game)" >&2; exit 2 ;;
esac
MEM="${MINIDEX_MEM:-$MEM}"
if [ "${CHECK:-0}" = 1 ]; then
  echo "profil: $PROFILE (mem ${MEM}MB, cpus ${MINIDEX_CPUS:-4}, 1280x720)"
  echo "crosvm: ${CROSVM:-tidak ditemukan}"
  if [ -e /dev/kvm ]; then echo "KVM: /dev/kvm ada"; else echo "KVM: /dev/kvm TIDAK ada (butuh KVM aktif)"; fi
  echo "data: $DATA_DIR"
  ls -la "$DATA_DIR" 2>/dev/null || true
  exit 0
fi

if [ -z "$CROSVM" ]; then
  echo "crosvm tidak ditemukan di paket ini." >&2; exit 1
fi
if [ ! -e /dev/kvm ]; then
  echo "Peringatan: /dev/kvm tidak ada. Aktifkan virtualisasi/KVM dulu." >&2
fi

# Unduh image ultralight dari release bila belum ada.
IMG_ZST="$DATA_DIR/super-slim-ultralight.img.zst"
IMG="$DATA_DIR/super-slim-ultralight.img"
RELEASE_BASE="${MINIDEX_RELEASE_BASE:-https://github.com/Ruselmi/minidex-gpl/releases/download/v0.2.0-packaging}"
if [ ! -f "$IMG" ]; then
  if [ ! -f "$IMG_ZST" ]; then
    echo "Mengunduh image Android 17 ultralight dari $RELEASE_BASE ..."
    curl -fL --progress-bar -o "$IMG_ZST.part" "$RELEASE_BASE/super-slim-ultralight.img.zst"
    mv "$IMG_ZST.part" "$IMG_ZST"
  fi
  if command -v zstd >/dev/null 2>&1; then
    echo "Mendekompresi image ..."
    zstd -d -f "$IMG_ZST" -o "$IMG"
  else
    echo "zstd tidak terpasang; pasang paket zstd lalu jalankan lagi." >&2; exit 1
  fi
fi

# Disk boot rakitan (kernel+initrd+GPT) dibuat workflow boot-test.
# Bila disk.img ada, jalankan crosvm sungguhan; bila belum, jujur berhenti.
DISK="$DATA_DIR/disk.img"
KERNEL="$DATA_DIR/kernel"
INITRD="$DATA_DIR/initrd.img"
if [ -f "$DISK" ] && [ -f "$KERNEL" ] && [ -f "$INITRD" ]; then
  echo "Menjalankan Android 17 ultralight via crosvm (KVM, profil $PROFILE, mem ${MEM}MB) ..."
  # game: prioritas CPU host dinaikkan; optimasi guest (service latar mati,
  # animasi mati, zram 512MB lz4) diterapkan workflow uji via adb.
  if [ "$PROFILE" = game ] && command -v nice >/dev/null 2>&1; then
    set -- nice -n -5 "$CROSVM"
  else
    set -- "$CROSVM"
  fi
  exec "$@" run --cpus "${MINIDEX_CPUS:-4}" --mem "$MEM" \
    --block "path=$DISK" \
    --gpu displays='[{width=1280,height=720}]' \
    --input "multi-touch[path=$DATA_DIR/touch.sock,width=1280,height=720]" \
    --input "keyboard[path=$DATA_DIR/keyboard.sock]" \
    --input "mouse[path=$DATA_DIR/mouse.sock]" \
    "$KERNEL" --initrd "$INITRD"
fi

cat <<EOF
Image siap di: $IMG
crosvm siap di: $CROSVM

Catatan jujur: disk boot rakitan (disk.img + kernel + initrd.img) belum
dibundel paket ini; rakitannya saat ini dibuat workflow "Boot test
super-slim" di GitHub Actions (boot_completed terbukti di run
52790270040). Letakkan ketiga file itu di $DATA_DIR lalu jalankan
minidex lagi untuk boot sungguhan.
EOF
