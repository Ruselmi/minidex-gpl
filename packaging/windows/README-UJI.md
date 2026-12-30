# Droiduin Windows — paket uji tahap 1

Ini **bukan** Droiduin utuh. Ini bukti fondasi port Windows: host jendela
Win32 + core portabel, di-cross-compile dari Linux. APK belum bisa jalan
dari paket ini; lihat `docs/WINDOWS-PORT.md` untuk peta dan tahapannya.

## Isi zip

- `droiduin-win32-host.exe` — jendela aplikasi Win32 (405×720), frame uji
  gradasi ungu + kotak bergerak ±60 fps, input keyboard/mouse/wheel/touch
  dicetak ke konsol.
- `apigen.exe` — generator stub API framework (core portabel, tanpa Unix).
- `README-UJI.md` — file ini.

## Cara uji di laptop Windows

1. Ekstrak zip ke folder mana pun (mis. `C:\DroiduinUji`).
2. Buka PowerShell/CMD di folder itu, jalankan:
   `.\droiduin-win32-host.exe`
3. Jendela "Droiduin (Windows port, stage 1)" harus muncul dengan gradasi
   ungu dan kotak putih bergerak.
4. Klik, ketik, scroll di jendela — event harus tercetak di konsol
   (`input: mouse left down at ...`, `input: key down vk=...`).
5. Tutup jendela; konsol mencetak `window closed, bye`.

Catat: apakah jendela muncul, frame bergerak mulus, input terbaca, dan
skala DPI-nya pas. Hasil itu menentukan tahap 2 (sambung ke display
runtime + Skia).

Tidak perlu install apa pun; tidak ada JRE di paket tahap ini.
