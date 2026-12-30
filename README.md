# MiniDeX Slimmer & Engine (GPL-3.0)

Proyek berlisensi **GNU GPLv3** untuk perampingan image Android
(`super.img` Cuttlefish Android 17) dan integrasi runtime `crosvm` /
Alpine Linux di Windows dan Linux.

> **Catatan Lisensi:** Proyek ini **tidak menyertakan** kode `tinydroid`
> (`PolyForm-Noncommercial-1.0.0`), dan tidak mendistribusikan biner
> translasi ARM proprietary (Google `libndk_translation`, Intel
> `libhoudini`). Semua file di repo ini berlisensi **GPL-3.0-or-later**.

## Isi Proyek

```text
minidex-gpl/
├── LICENSE
├── README.md
├── scripts/
│   └── strip-android-image.sh          # Strip & repack super.img
└── .github/workflows/
    ├── strip-android.yml               # Strip Android 17 di ubuntu-latest
    ├── build-crosvm-linux.yml          # Build crosvm Linux x86_64 (KVM)
    └── boot-test.yml                   # Uji boot crosvm + KVM, serial log
```

## Menjalankan Peramping Image Android

### Otomatis via GitHub Actions (disarankan)

1. Buka tab **Actions** → **Strip Android 17 Image** → **Run workflow**.
2. Unduh artifact `super-slim-android17-complete`
   (`super-slim-complete.img.zst` + `SHA256SUMS.txt` + `lpdump.txt`).
3. Dekompresi: `zstd -d super-slim-complete.img.zst` → image
   adalah image **RAW** (bukan Android sparse), siap dipakai sebagai
   block device crosvm/QEMU atau ditulis ke partisi `super`.

### Manual di Linux / WSL (butuh root untuk loop mount)

```sh
chmod +x scripts/strip-android-image.sh
./scripts/strip-android-image.sh /path/to/super.raw.img ./out
# profil: PROFILE=complete (default) | PROFILE=minimal
```

### Profil

- **`PROFILE=complete` (default)** — Android 17 x86_64 super minimal
  tapi lengkap: aplikasi bawaan UI dibuang, font whitelist, OAT
  dibuang, WebView dipertahankan, dan **seluruh HAL dijaga**: kamera
  emulasi + V4L2, Bluetooth, GNSS/GPS, Wi-Fi + wpa_supplicant, NFC,
  UWB, threadnetwork, vibrator, sensor/contexthub, face/fingerprint,
  keymint/gatekeeper, audio, graphics composer (ranchu + DRM
  hwcomposer), radio/telephony (rild, TeleService, IMS, CellBroadcast),
  secure element, identity, weaver, cas, tetheroffload, dan HAL
  Cuttlefish lain. Output: `super-slim-complete.img`.
- **`PROFILE=minimal`** — HAL di atas ikut dibuang (paling kecil;
  aplikasi yang butuh kamera/BT/GPS/Wi-Fi/NFC gagal fitur), WebView
  ikut dibuang. Output: `super-slim.img`.

Catatan boot:

- `super.img` masukan harus RAW; bila sparse, jalankan `simg2img` dulu.
- Hash partisi berubah setelah strip, jadi `vbmeta` lama tidak cocok.
  Boot butuh vbmeta dengan verity/verification nonaktif (flags `3`)
  atau `androidboot.veritymode=disabled` +
  `androidboot.verifiedbootstate=orange`.
- Metadata logical partition ditulis A/B (`--metadata-slots 3`,
  partisi `*_b` kosong tetap tercatat).

## Translasi ARM (native bridge) — opsional, bundle dari pengguna

Supaya APK ARM64 bisa jalan di image x86_64, script bisa memasang
lapisan translasi native bridge **dari bundle yang kamu sediakan
sendiri**, dengan verifikasi SHA-256 wajib:

```sh
NATIVE_BRIDGE_BUNDLE=/path/bundle.tar.gz \
NATIVE_BRIDGE_SHA256=<sha256 bundle> \
./scripts/strip-android-image.sh super.raw.img ./out
```

Atau lewat input workflow `native_bridge_url` + `native_bridge_sha256`.

Layout bundle (`.tar.gz`/`.tar`/`.zip`):

```text
system/
├── lib64/
│   ├── libndk_translation.so      # atau libberberis_arm64.so (x86_64)
│   └── arm64/                     # guest libs ARM64 (libc.so, dst.)
├── lib/
│   ├── libndk_translation.so      # opsional, untuk ARM 32-bit
│   └── arm/                       # guest libs ARM 32-bit (opsional)
├── bin/
│   └── arm64_exe / arm64_dyn      # interpreter binfmt_misc (opsional)
└── etc/
    ├── binfmt_misc/arm64_exe      # berkas register (opsional)
    ├── binfmt_misc/arm64_dyn
    └── ld.config.arm64.txt        # opsional
```

Yang dilakukan script bila bundle valid: memasang berkas ke
`/system`, mengatur `ro.dalvik.vm.native.bridge`,
`ro.enable.native.bridge.exec=1`, `ro.dalvik.vm.isa.arm64=x86_64`,
menambah `arm64-v8a` ke `ro.product.cpu.abilist*`, menulis
`/system/etc/init/nativebridge.rc` (`persist.sys.nativebridge=1` +
registrasi `binfmt_misc` hanya bila bundle menyediakan berkasnya),
dan memberi label SELinux `system_lib_file` pada library translasi.
Tanpa bundle, image tidak berubah dan boot tidak terpengaruh.

**Soal lisensi — jujur:** `libndk_translation` (Google, dari
ChromeOS/emulator) dan `libhoudini` (Intel) adalah biner proprietary;
repo GPL ini tidak boleh mendistribusikannya, dan tidak ada unduhan
otomatis resmi yang lisensinya cocok. Alternatif terbuka adalah
[Digitalis](https://github.com/DigitalisX64/digitalis) (backend ARM64
untuk framework Berberis AOSP, Apache-2.0), tetapi saat ini belum ada
rilis prebuilt-nya — harus dibangun dari source AOSP, lalu hasilnya
dikemas sebagai bundle di atas. Bundle dari sumber lain adalah
tanggung jawab penyedia bundle; selalu pin SHA-256-nya.

## crosvm

- **Windows WHPX:** release `v0.1.0-crosvm-win64` (binary PE32+,
  hanya jalan di Windows).
- **Linux KVM:** workflow **Build crosvm Linux x86_64** menerbitkan
  release `v0.1.0-crosvm-linux64`. Tanpa `virglrenderer` (butuh
  ≥ 1.3.0; Ubuntu 24.04 hanya 1.0.1), GPU 2D tetap aktif.
- **Uji boot:** workflow **Boot test super-slim** menjalankan image
  hasil strip dengan crosvm Linux + KVM di runner, kernel/ramdisk
  Cuttlefish dari build yang sama, dan mengunggah serial log.
  Sukses hanya dihitung bila log mencapai `boot_completed`.
