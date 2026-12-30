# MiniDeX Slimmer & Engine (GPL-3.0)

Proyek baru berlisensi **GNU GPLv3** untuk perampingan image Android (`super.img` Cuttlefish Android 17) dan integrasi runtime `crosvm` / Alpine Linux di Windows.

> **Catatan Lisensi:** Proyek ini **tidak menyertakan** kode `tinydroid` (`PolyForm-Noncommercial-1.0.0`). Semua file di repo ini berlisensi **GPL-3.0-or-later**.

## Isi Proyek

```text
minidex-gpl/
├── LICENSE                             # GNU General Public License v3.0
├── README.md
├── scripts/
│   └── strip-android-image.sh          # Strip & repack super.img (lpunpack + erofs + lpmake)
└── .github/workflows/
    └── strip-android.yml               # Auto-strip Android 17 image di ubuntu-latest
```

## Menjalankan Peramping Image Android

### Otomatis via GitHub Actions (Disarankan di Windows)
1. Push folder ini ke repository GitHub.
2. Buka tab **Actions** → pilih **Strip Android 17 Image** → klik **Run workflow**.
3. Unduh hasil artifact `super-slim.img` dari halaman workflow.

### Manual di Linux / WSL
```sh
chmod +x scripts/strip-android-image.sh
./scripts/strip-android-image.sh /path/to/super.img ./out
```
