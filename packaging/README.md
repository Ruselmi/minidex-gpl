# Packaging MiniDeX

Paket MiniDeX (Android 17 ultralight + crosvm) dalam lima format,
dibangun workflow `.github/workflows/packaging.yml` dari artifact yang
sudah ada: crosvm release (`v0.1.0-crosvm-linux64` /
`v0.1.0-crosvm-win64`) dan image ultralight artifact strip
(`super-slim-android17-ultralight`).

| Paket | Isi | Status jujur |
|---|---|---|
| `MiniDeX-Setup.exe` | Installer NSIS: launcher PowerShell + crosvm WHPX | Terbangun + smoke install senyap di runner Windows; boot di laptop pengguna belum terverifikasi |
| `MiniDeX-<versi>.apk` | Launcher/info Android (debug-signed) | Terbangun + `apksigner verify` lolos; bukan image, tidak menjalankan Android di dalam Android |
| `MiniDeX-<versi>.flatpak` | Launcher + crosvm Linux (KVM) | Terbangun di CI; jalan di host pengguna belum terverifikasi |
| `MiniDeX-<versi>-x86_64.AppImage` | Launcher + crosvm Linux (KVM) | Terbangun di CI; jalan di host pengguna belum terverifikasi |
| `minidex_<versi>_amd64.deb` | Launcher + crosvm Linux (KVM) | Terbangun di CI; jalan di host pengguna belum terverifikasi |
| `super-slim-ultralight.img.zst` | Image Android 17 ultralight | Boot terbukti di GitHub Actions run 52790270040 (`boot_completed` 46,7 dtk, screenshot lock screen) |

Image tidak dibundel ke tiap paket (ukurannya ±650 MB); diterbitkan
sekali sebagai aset release dan diunduh launcher saat pertama jalan.

Catatan jujur: disk boot rakitan (`disk.img` + `kernel` + `initrd.img`)
saat ini dibuat workflow boot-test dan belum dibundel paket. Launcher
menjalankan crosvm sungguhan bila ketiga file itu ada di folder data
MiniDeX; bila belum, launcher berhenti dengan penjelasan, bukan pura-pura
boot.

## Bangun manual

```sh
# Linux (.deb/AppImage/Flatpak), setelah crosvm diunduh ke packaging/dist/
bash packaging/build-linux.sh
# APK launcher
bash packaging/android/build-apk.sh
# Windows: makensis packaging/windows/minidex.nsi
```
