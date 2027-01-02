# minidex-gpl — Task List

Runtime kompatibilitas Android 17 ala TinyDroid (clean-room). Status per 2 Januari 2027.

## Selesai

- [x] **M0 — Image platform Android 17**: ekstrak `super.img` Cuttlefish, 61 JAR → 1 DEX v041 (9 logical DEX, 66.776 class), `fwstubs.jar`.
- [x] **M1 — VM DEX v041**: parser DEX 035–041 + container v41, interpreter, GC, green thread, monitor, exception, `invoke-custom` StringConcatFactory.
- [x] **M2 — Loader APK + aplikasi**: parser manifest AXML, `AppSession` lifecycle, stub framework, inflater, renderer, resource parser, `apkrun`/`dexrun`/`apkinfo`, demo APK.
- [x] **M3 — Kompatibilitas platform**: 0 kelas framework hilang di coverage (1.161 kelas stub / 8.265 method), lambda, wait/notify, regex-lite, refleksi Method/Field/Constructor, java.util + concurrent, service stubs.
- [x] **M4 — Layanan host + IPC + graphics**: PackageManager/ActivityManager/Display backed host, Parcel/Binder in-memory, `binderd`/`binderping` loopback cross-process, native lib ELF metadata, measure/layout + callback `onMeasure`/`onLayout`, software Bitmap/Canvas, BMP/PPM/PNG snapshot.
- [x] **CI emulator**: GitHub Actions Ubuntu + KVM + Android API 35: `apkrun` NDK berjalan di Android, `dlopen` `.so` + `JNI_OnLoad`, Binder/system_server check, `binderd`/`binderping`, `jnirun`, `bindercli`, snapshot artifact.
- [x] **M5 wave 1**: `jnirun` (host JNI symbol call), `bindercli` (service/package/prop via Android system), PNG encoder murni Rust, `m5.apk` full-resource (Canvas, ValueAnimator, Handler, refleksi, lambda, custom View, click).

---

## M6 — Core Runtime Android Nyata

Tujuan: aplikasi Android sungguhan (APK dengan `res/` lengkap) bisa di-install/load dan menampilkan UI yang benar-benar dirender.

| # | Item | Isi | Estimasi | Status |
|---|------|-----|----------|--------|
| 6.1 | JNI bridge di VM | native method DEX memanggil `Java_*`/`RegisterNatives` via JNIEnv, marshaling tipe dasar, string, array; test APK `native int add(int,int)` lewat `apkrun` | 2–4 hari | ✅ selesai (`m6_jni`, `notes/m6-jni.md`) |
| 6.2 | Binder/AIDL client asli | ServiceManager + transaksi Binder ke `system_server` (PackageManager, ActivityManager, WindowManager); `getPackageInfo`, `startActivity`, `getRunningAppProcesses` membaca data nyata | 2–4 hari | 🟡 modul `binder_client` + parser + test selesai, wiring ke `try_services_native` belum |
| 6.3 | Window + GPU surface asli | EGL/OpenGL ES (atau Surface + SurfaceFlinger), render view tree ke window Android, touch/input event; verifikasi `screencap` | 1–2 minggu | ✅ presentasi window Android + GLES probe terverifikasi `screencap` emulator (`notes/m6-window-gpu.md`) |
| 6.4 | Resource + tema/style lengkap | style/theme/attr, drawable, config qualifier, `resources.arsc` bag lengkap, layout multi-config | 3–5 hari | ✅ style/theme/attr chain + `TypedArray` selesai (`notes/m6-theme.md`); config qualifier parsial |
| 6.5 | Install + signing | signing APK (debug/apkanalyzer), alur install paket, launch dari package manager; validasi `adb install` di emulator CI | 1–3 hari | ✅ sign/verify + `adb install` + launch di CI emulator |

**Exit M6:** APK open-source kecil dengan `res/` lengkap berhasil di-install/load dan Activity-nya tampil di emulator.
**Total estimasi M6:** ~3–5 minggu kalau dikerjakan bergelombang dengan agen paralel (1–2 minggu kalau penuh waktu).

---

## M7 — Kompatibilitas Aplikasi, Multimedia, dan Performa

Tujuan: aplikasi sehari-hari (bukan game 3D berat) berjalan stabil, input berfungsi, dan startup wajar.

| # | Item | Isi | Estimasi |
|---|------|-----|----------|
| 7.1 | Media dasar | Audio/Video minimal, `MediaPlayer`/`AudioTrack` stub-nyata, decode sederhana | 1–2 minggu |
| 7.2 | Input & sensor | touch event, gesture, keyboard, sensor (accelerometer minimal), vibrasi | 3–5 hari |
| 7.3 | WebView minimal | WebView berbasis Web rendering atau stub yang tidak crash; JS bridge dasar | 1–2 minggu |
| 7.4 | Storage & network | SharedPreferences/file/ContentProvider minimal, HTTP client (`HttpURLConnection`/OkHttp-compatible), JSON lanjutan | 3–5 hari |
| 7.5 | Notifikasi & permission | Notification, runtime permission, PackageManager permission check | 2–4 hari |
| 7.6 | Korpus APK nyata | Kumpulan 5–10 APK open-source dengan `res/` lengkap; auto-chase blocker di CI | berkelanjutan (2–4 minggu) |
| 7.7 | Performa | startup < 2–3 detik, cache, JIT/caching lanjutan, memori APK besar | 1–2 minggu |

**Exit M7:** minimal 3 APK open-source non-game bisa launch ke Activity utama, menerima klik, dan tampil di `screencap`.
**Total estimasi M7:** ~4–7 minggu bergelombang.

---

## M8 — Game/3D dan Mendekati Android Penuh

Tujuan: aplikasi berat/3D (kelas Genshin) dan kompatibilitas mendekati perangkat Android.

| # | Item | Isi | Estimasi |
|---|------|-----|----------|
| 8.1 | Eksekusi ARM64 native | loader `.so` ARM/aarch64 nyata (emulator arm64 / translasi), JNIEnv penuh, thread native | 2–4 minggu |
| 8.2 | GPU penuh | OpenGL ES 3.x/Vulkan, shader, texture, framebuffer, SurfaceFlinger | 3–6 minggu |
| 8.3 | Engine game | Unity/Unreal compatibility (IL2CPP/mono, Vulkan, asset streaming) | 1–3 bulan |
| 8.4 | Media lanjutan | codec hardware/software, audio latency, kamera | 2–4 minggu |
| 8.5 | Aset & memori besar | APK/obb GB, streaming, manajemen memori | 1–2 minggu |
| 8.6 | Anti-cheat/Play Integrity | **di luar cakupan** secara teknis/legal untuk clean-room; tidak dijamin | — |

**Exit M8:** aplikasi 3D menengah bisa merender frame; game komersial dengan anti-cheat belum tentu bisa.
**Total estimasi M8:** 2–6 bulan (sangat tergantung cakupan engine dan GPU).

---

## Ringkasan Estimasi

| Milestone | Estimasi bergelombang |
|-----------|------------------------|
| M6 | 3–5 minggu |
| M7 | 4–7 minggu |
| M8 | 2–6 bulan |
| **Total M6–M8** | **±4–8 bulan** (realistis; Genshin-class butuh paling lama) |

## Target terdekat berikutnya

1. Kerjakan M6.1 (JNI bridge) dan M6.5 (install + signing) lebih dulu — keduanya memberi checkpoint cepat.
2. Lanjut M6.2 (Binder client), M6.4 (resource lengkap), M6.3 (GPU surface).
3. Checkpoint M6: APK open-source kecil dengan `res/` lengkap menampilkan UI di emulator.
4. Baru naik ke M7 lalu M8.

## Catatan

- Branch CI: `m4-platform-ci` (workflow `.github/workflows/minidex-m4-ci.yml`).
- Test lokal: `cd runtime && cargo test --no-fail-fast -j 1`.
- Semua perubahan belum di-merge ke `main`/PR.
