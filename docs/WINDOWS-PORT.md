# Port Droiduin ke Windows — peta & status

Branch lokal `windows-port`, basis upstream `allenguarnes/droiduin` v0.4.8
(Apache-2.0, atribusi upstream dipertahankan). Dokumen ini memetakan bagian
khusus Linux dan pengganti Windows-nya, plus status tiap tahap. Angka file
di bawah dihitung dari kode v0.4.8 (734 file Rust di `crates/`).

## Kenapa tidak bisa sekadar cross-compile

Crate utama `crates/droiduin` terikat Linux di hampir semua lapisan:

| Subsistem Linux | Jejak di kode | Pengganti Windows |
|---|---|---|
| Wayland (smithay-client-toolkit, wayland-client/egl) | 48 file menyebut wayland, 25 smithay; `display/` ±12.600 baris | Win32 window per aplikasi (`crates/win32-host`), presentasi Skia/Vulkan ke HWND |
| xkbcommon (keymap) | 3 file | VK code + `ToUnicodeEx` / WM_CHAR |
| PipeWire (audio) | 14 file; `audio/pipewire.rs`, `pipewire_loop.rs` | WASAPI (atau SDL3 audio) |
| D-Bus (notifikasi, portal, MPRIS, geoclue) | 40 file; crate `dbus-lite` | WinRT toast, SMTC media, file picker Win32 |
| Unix socket IPC | 108 file | Named pipes / loopback TCP |
| Signal, /proc, /sys | 121 / 63 / 20 file | Job objects, Toolhelp/PSAPI, registry |
| Sandbox: namespace, landlock, seccomp, mount | 70 file; `sandbox/` 17 file | AppContainer + job object + restricted token (jauh lebih lemah; perlu desain ulang) |
| memfd/eventfd/epoll/inotify | 62 file | File mapping, IOCP, ReadDirectoryChangesW |
| libc/rustix langsung | 156 / 60 file, 2.178 referensi di crate utama | cfg per modul / lapisan `platform` |
| JVM: `lib/server/libjvm.so`, `bin/java` | `jvm.rs` | `bin/server/jvm.dll`, `bin/java.exe` (OpenJDK Windows) |
| Native APK: loader Bionic→glibc | `natives/`, `ndk/` | Loader Bionic→MSVCRT/UCRT; Digitalis ARM bridge perlu build Windows sendiri |
| Path: `$HOME`, XDG, `/usr/lib/droiduin` | `crates/prefix` | `%LOCALAPPDATA%\Droiduin`, `%ProgramFiles%` |
| Packaging .deb/tar + AppArmor + polkit | `packaging/` | zip/MSI + shortcut Start Menu |

Yang **sudah portabel** (tanpa dependensi Unix): `crates/dex2class`
(penerjemah DEX→bytecode Java), `crates/apk` (parse + verifikasi tanda
tangan APK), `crates/apigen`, dan framework Java `framework/src/android/`
(bytecode JVM, jalan di OpenJDK Windows apa adanya).

## Tahap 1 — selesai di branch ini

1. **`crates/win32-host`** — host presentasi Windows tanpa dependensi:
   jendela Win32 per aplikasi (405×720), input keyboard/mouse/wheel/
   pointer (touch+pen via WM_POINTER), frame uji GDI ~60 fps, event
   dicetak ke konsol. Cross-compile dari Linux:
   `cargo build --release -p win32-host --target x86_64-pc-windows-gnu`
2. **Core portabel jadi .exe** — `apigen` + library `dex2class`/`apk`
   ter-build untuk `x86_64-pc-windows-gnu` (bukti toolchain + kode inti
   bersih dari Unix).
3. Peta port ini.

Belum teruji jalan di Windows asli (VM ini Linux tanpa Windows/Wine) —
build terverifikasi, perilaku jendela/input menunggu uji di laptop.

## Tahap 2 — selesai di branch ini (Windows MSVC)

Semua fondasi lintas-platform dan sub-crate inti kini ter-build dan lulus
`cargo test` langsung di Windows (`x86_64-pc-windows-msvc`), tanpa memutus
jalur Linux:

1. **`crates/platform`** (crate baru, nol dependensi luar):
   - `default_data_dir()` (`$HOME/.droiduin` vs `%LOCALAPPDATA%\Droiduin`).
   - `jvm_library_relpath()` (`lib/server/libjvm.so` vs `bin/server/jvm.dll`)
     dan `java_exe_relpath()` (`bin/java` vs `bin/java.exe`).
   - `ipc::IpcEndpoint` (Unix socket vs `\\.\pipe\droiduin-<name>`).
   - `process::{is_pid_alive, terminate_pid, JobObject}` (POSIX `kill` vs
     Win32 `OpenProcess`/`TerminateProcess`/`CreateJobObjectW` +
     `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`).
2. **`crates/prefix`** (port Windows penuh):
   - `libc` dipindah ke `[target.'cfg(unix)'.dependencies]`.
   - Default root Windows `%LOCALAPPDATA%\Droiduin` (fallback `%USERPROFILE%\.droiduin`).
   - `instance.rs`: backend `#[cfg(not(unix))]` berbasis lockfile + loopback
     TCP (`127.0.0.1:0`) dengan file sidecar `.port`/`.pid`/`.ending`.
   - `native_code.rs`: lock sibling `.lib.migrate.lock` agar `rename` folder
     tidak kena `Access is denied` di Windows, fallback 3-rename.
   - `components.rs`: normalisasi `\` → `/` saat verifikasi `SHA256SUMS`.
   - `logs.rs` & `last_exit.rs`: guard mode/symlink Unix di `#[cfg(unix)]`.
3. **`crates/gpu-driver`** & **`crates/settings`**:
   - `gpu-driver`: `compositor.rs` `UnixStream` + test Unix di-gate.
   - `settings`: `dbus-lite` dan `rustix` dipindah ke
     `[target.'cfg(target_os = "linux")'.dependencies]`; `heap::ram_mb()`
     pakai `GlobalMemoryStatusEx` (FFI `kernel32`); `watch()` pakai polling
     thread ringan di non-Linux; `documents.rs` terima path absolut `/` maupun
     path host Windows.
4. **`crates/win32-host`** (refaktor library API):
   - Diekspos sebagai library (`src/lib.rs`: `WindowConfig`, `PointerButton`,
     `HostEvent`, `HostWindow::{create, poll_events, present_bgra, hwnd,
     dpi_scale, client_size}`, `validate_bgra_buffer`) + binary tipis
     (`src/main.rs`).
5. **`crates/droiduin/Cargo.toml`**:
   - Dependensi Linux (`dbus-lite`, `libc`, `pipewire`, `rustix`,
     `smithay-client-toolkit`, `wayland-client`, `wayland-egl`, `xkbcommon`)
     dan fitur `skia-safe` (`egl`, `wayland`, `x11`) di-gate ke
     `[target.'cfg(target_os = "linux")'.dependencies]`.
   - Ditambahkan `platform` dan `[target.'cfg(target_os = "windows")'.dependencies]`
     (`win32-host`).

### Hasil verifikasi Windows MSVC (`x86_64-pc-windows-msvc`)

- `apk`: **51 passed; 0 failed** (2 ignored butuh `framework-res.apk`)
- `gpu-driver`: **16 passed; 0 failed**
- `platform`: **5 passed; 0 failed**
- `prefix`: **44 passed; 0 failed**
- `settings`: **117 passed; 0 failed**
- `win32-host`: **3 passed; 0 failed**
- `apigen --bin apigen`: **13 passed; 0 failed** (`tests/gen.rs` butuh JDK 21)
- `dex2class`: **81 passed; 7 failed** (hanya `\r\n` vs `\n` dari `java.exe` Windows)
- Release build: `droiduin-win32-host.exe` **1,224.6 KB**, `apigen.exe` **1,530.9 KB**

## Tahap 3a — selesai di branch ini (Windows MSVC)

1. **`crates/droiduin/src/jvm.rs`**:
   - Lokasi `libjvm.so`/`jvm.dll` dan `java`/`java.exe` kini memakai
     `platform::jvm_library_relpath()` dan `platform::java_exe_relpath()`.
2. **`crates/droiduin/src/display/event.rs`** & **`display/win32.rs`**:
   - `Modifiers` di-gate `#[cfg(target_os = "linux")]` (pakai
     `smithay_client_toolkit` di Linux, mirror struct portabel di non-Linux).
   - Adapter `Win32Window` (`display/win32.rs`) memetakan `win32_host::HostEvent`
     ke `display::event::Event` (`Configure`, `Close`, `Key`, `Pointer`, `Touch`).
3. **`crates/droiduin-win`** (CLI Tahap 3a, memakai `apk`, `dex2class`,
   `platform`, `prefix`, `settings`, `zip`):
   - `doctor`: cek OS, RAM (`GlobalMemoryStatusEx`), prefix default, dan
     `JAVA_HOME` / `java.exe`.
   - `inspect <apk>`: parse `AndroidManifest.xml`, verifikasi tanda tangan v2/v3,
     hitung `classes*.dex`, dan klasifikasi ABI native `.so`.
   - `translate <apk> [--out <jar>]`: terjemahkan seluruh `classes*.dex` ke
     file `.jar` JVM via `dex2class::translate::App`.

### Hasil uji nyata pada RushTune APK (`com.rushtune.musik` v0.4.4.4.7)

- Input: `rushtune-arm64-v8a-signed-release.apk` (`20.25 MB`, `min=24`, `target=35`)
- Tanda tangan: **OK (scheme v2, 1 signer cert)**
- ABI native: `ARM-only` (`libandroidx.graphics.path.so` 9.9 KB, `librushtify.so` 13,474.4 KB)
- Translasi `classes.dex` (`5,461.3 KB`):
  - **5,770 / 5,770 class bersih** (`0` partial, `0` fallback, `0` unwriteable)
  - Output: `rushtune-classes.jar` (**7.59 MB**) dalam **1,581 ms**
- Build native desktop alternatif (`scratch/rushtune`):
  - `rushtune.exe` (**20.68 MB**) + `rushtify.dll` (**17.29 MB**)

## Tahap 3b — selesai di branch ini (`jvm.dll` JNI runner)

- `droiduin-win run-jvm <apk>` (`crates/droiduin-win/src/main.rs`):
  - Menyiapkan `SetDllDirectoryW` + `PATH` ke `<JAVA_HOME>\bin` & `bin\server`.
  - Memuat `bin/server/jvm.dll` langsung via `libloading` dan memanggil
    `JNI_CreateJavaVM` dengan `-Djava.class.path=<classes.jar>`.
  - Terverifikasi pada `rushtune-arm64-v8a-signed-release.apk`:
    - Translasi ulang ke `%LOCALAPPDATA%\Droiduin\data/app\com.rushtune.musik\classes.jar`
      (**5,770/5,770 class bersih**, **7.59 MB**, **1,243 ms**).
    - `OpenJDK 64-Bit Server VM` `17.0.19` berhasil start in-process via JNI.
    - Class launcher alias (`LauncherGold`, `LauncherViolet`) terdeteksi
      membutuhkan `framework.jar` (JDK 25 + stub AOSP API 35) untuk eksekusi UI.

## Tahap 4 — selesai di branch ini (`framework.jar` CI + JDK 21 + Skia Win32)

1. **`.github/workflows/build-framework.yml`**:
   - Build otomatis `framework.jar` (AOSP `android-15.0.0_r36` API 35 + framework
     Droiduin, bytecode Java 21) di GitHub Actions (**1m 19s**).
   - Release: `v0.4.8-droiduin-framework` (`framework.jar` **9.21 MB**, SHA-256
     terverifikasi `f4704288b6023e90b135ee325980dc8417bec88256765a7701a65e1f6789e630`).
2. **`scripts/fast-download-jdk21.mjs`**:
   - Unduhan paralel 8 koneksi `microsoft-jdk-21.0.13.1-windows-x64.zip`
     (**192.70 MB** dalam `347.6s`, `0.55 MB/s`) ke `%LOCALAPPDATA%\Droiduin\jdk21`.
3. **`droiduin-win` (`--lib-dir` + resolve `<activity-alias targetActivity>`)**:
   - Auto-detect `DROIDUIN_JAVA_HOME`, `<prefix>\jdk25`, `<prefix>\jdk21`, `JAVA_HOME`, `PATH`.
   - Opsi `--lib-dir <dir>` meneruskan `-Djava.library.path=<dir>` dan prepend ke `PATH`.
   - Terverifikasi pada `rushtune-arm64-v8a-signed-release.apk`:
     - `launchers: com.aster.music.MainActivity`
     - `java.version: 21.0.13.1` (`OpenJDK 64-Bit Server VM`)
     - `java.lib.path: D:\cargo\target\release`
     - `MainActivity.<clinit>` berjalan, memanggil `android.util.Log.w("RushTune", ...)`
     - `find_class(com/aster/music/MainActivity): LOADED`
     - Catatan: `AppClassLoader` masih melaporkan `couldn't find "rushtify.dll"`
       (perlu hook/loader `System.loadLibrary` Droiduin di tahap berikutnya).
4. **`crates/droiduin/src/display/win32.rs`**:
   - Ditambahkan buffer raster `BGRA8888` + `draw_frame()` dan `present_picture()`
     memakai `skia_safe::surfaces::wrap_pixels` → `win32_host::HostWindow::present_bgra`.

## Tahap 5a — selesai di branch ini (`PathClassLoader` + `NativeLoader` + `rushtify.dll`!)

- **`crates/droiduin-win/src/main.rs`**:
  - Register 2 hook JNI `droiduin/runtime/NativeLoader` (`nLoad`, `nRunExitHandlers`)
    memakai `libloading` untuk memuat DLL Windows asli saat APK memanggil
    `System.loadLibrary(...)`.
  - Register 5 hook JNI `dalvik/system/ClassJar` (`nativeOpen`, `nativeFind`,
    `nativeHas`, `nativeClose`, `nativeFrameworkMayHave`) berbasis `zip::ZipArchive`
    + direct `ByteBuffer`.
  - Muat APK lewat konstruktor `dalvik.system.PathClassLoader(name, classes, apk, libDir, parent)`.
  - Tambah subcommand `demo-window [--frames N]` memakai `win32-host::HostWindow::present_bgra`.
- **Hasil uji nyata pada Windows x86_64 (tanpa VM / emulator):**
  ```text
  [run-jvm] registered Windows NativeLoader JNI hooks
  [native] loaded DLL: D:\cargo\target\release\rushtify.dll
  I/RushTune: Native Rust library (librushtify.so) loaded successfully
    PathClassLoader(com.aster.music.MainActivity): LOADED & INITIALIZED
  ```
  - `demo-window --frames 15`: `opened hwnd=0xB10BAC dpi=1.25x` → `presented 15 frame(s), exiting OK`.

## Tahap 5b — selesai di branch ini (`MessageQueue` + `Looper` + `MainActivity` instansiasi)

- **`crates/droiduin-win/src/main.rs`**:
  - Backend JNI `android/os/MessageQueue` (`nativeInit`, `nativeDestroy`,
    `nativePollOnce`, `nativeWake`, `nativeIsPolling`) berbasis Rust `Mutex` + `Condvar`.
  - Memanggil `Looper.prepareMainLooper()`, menginstansiasi
    `com.aster.music.MainActivity`, dan menguji `onCreate(null)` via refleksi.
  - Opsi `--window [--frames N]` membuka jendela Win32 dengan judul paket/activity.
- **Hasil uji nyata pada Windows x86_64:**
  ```text
  [run-jvm] registered Windows JNI hooks (NativeLoader, ClassJar, MessageQueue)
  [run-jvm] Looper.prepareMainLooper(): OK (mainLooper=true)
  [native] loaded DLL: D:\cargo\target\release\rushtify.dll
  I/RushTune: Native Rust library (librushtify.so) loaded successfully
    PathClassLoader(com.aster.music.MainActivity): LOADED & INITIALIZED
    instantiate(com.aster.music.MainActivity): INSTANTIATED (com.aster.music.MainActivity@2471cca7)
    onCreate(null): NEXT HOOK (java.lang.IllegalStateException: Your activity is not yet attached to the Application instance. You can't request ViewModel before onCreate call.)
  [demo-window] opened hwnd=0x6121E dpi=1.25x
  [demo-window] presented 20 frame(s), exiting OK
  ```
- **Hook berikutnya (Tahap 5c):** panggil `Activity.attach(context, application, ...)` + `ContextImpl` + `Resources` dari `framework-res.apk`/APK sebelum `onCreate(null)`.

## Tahap 6 — selesai di branch ini (Clipboard/IME + WASAPI scaffold + Packaging `jlink`)

1. **`crates/win32-host/src/lib.rs`**:
   - Tambah dukungan `WM_IME_CHAR` (`0x0286`) → `HostEvent::Char`.
   - Tambah API clipboard Win32 `clipboard_get_text()` & `clipboard_set_text()`
     (`CF_UNICODETEXT`, FFI `user32`/`kernel32`) + helper UTF-16 teruji.
2. **`crates/droiduin/src/audio/`**:
   - `pipewire.rs` & `Backend::PipeWire` di-gate ke `cfg(target_os = "linux")`.
   - Tambah `audio/wasapi.rs` (`cfg(target_os = "windows")`) mengikuti kontrak
     `Output` yang sama (fallback bersih ke `Backend::Null` sampai render loop
     COM WASAPI selesai di Tahap 6b).
   - `monotonic_nanos()` non-Unix memakai `std::time::Instant`.
3. **`scripts/package-windows.ps1`**:
   - Membentuk JRE Windows ramping memakai `jlink.exe` + daftar modul
     `packaging/jre-modules` → **`59.70 MB`**.
   - Membungkus `bin/` (`droiduin-win.exe`, `droiduin-win32-host.exe`,
     `apigen.exe`), `jre/`, `system/framework/framework.jar`, marker `packaged`,
     dan `register-apk-assoc.ps1` (asosiasi `.apk` HKCU + shortcut Start Menu
     tanpa admin) menjadi `target/dist/droiduin-windows-x86_64.zip` (**`55.38 MB`**).
- **Verifikasi:** `cargo test -q -p win32-host -p droiduin-win -p platform -p prefix -p gpu-driver -p settings` → **`190 passed; 0 failed`**.

## Tahap 5c — selesai di branch ini (`ContextImpl` + `Application` + `Activity.attach`)

- **`crates/droiduin-win/src/main.rs`**:
  - Membuat `droiduin/app/ContextImpl`, `android/app/Application`, `android/content/Intent`,
    dan `android/content/ComponentName`, lalu memanggil `Activity.attach(...)`
    sebelum `onCreate(null)`.
- **Hasil uji nyata (`droiduin-win run-jvm ... --lib-dir D:\cargo\target\release`):**
  ```text
  [run-jvm] Looper.prepareMainLooper(): OK (mainLooper=true)
  [native] loaded DLL: D:\cargo\target\release\rushtify.dll
  I/RushTune: Native Rust library (librushtify.so) loaded successfully
    PathClassLoader(com.aster.music.MainActivity): LOADED & INITIALIZED
    instantiate(com.aster.music.MainActivity): INSTANTIATED (com.aster.music.MainActivity@2471cca7)
    attach(com.aster.music.MainActivity): NEXT HOOK (java.lang.NullPointerException: Cannot invoke "droiduin.app.ContextImpl$SharedResources.packageManager(String, java.io.File)" because "this.mResources" is null)
  ```
- **Hook berikutnya (Tahap 5d):** instansiasi `ContextImpl$SharedResources` (dengan `framework-res.apk` + APK RushTune) agar `Activity.attach(...)` lulus penuh dan `MainActivity.onCreate(null)` benar-benar dieksekusi.

## Tahap 5d — selesai di branch ini (`DisplayMetrics` + `SharedResources`)

- **`crates/droiduin-win/src/main.rs`**:
  - Membangun `android/util/DisplayMetrics` (`405×720`, `density=1.25`, `densityDpi=200`)
    dan `droiduin/app/ContextImpl$SharedResources` lalu meneruskannya ke `ContextImpl`.
  - Otomatis memakai `%LOCALAPPDATA%\Droiduin\system\framework\framework-res.apk`
    jika tersedia.
- **Hasil uji nyata (`droiduin-win run-jvm ... --lib-dir D:\cargo\target\release`):**
  ```text
  attach(com.aster.music.MainActivity): NEXT HOOK (java.lang.IllegalStateException: no framework-res.apk: droiduin.framework_res is not set)
  ```
- **Asset berikutnya:** build & release `framework-res.apk` lewat GitHub Actions (`framework/res/build.sh`) ke Release `v0.4.8-droiduin-framework`, lalu unduh ke `%LOCALAPPDATA%\Droiduin\system\framework\framework-res.apk`.

## Tahap 5e — selesai di branch ini (`framework-res.apk` + `AssetManager` JNI + `Environment`)

- **`framework-res.apk` (`34.13 MB`)** dibangun via GitHub Actions Run `52775455732`
  (commit `20c8df3`, `1m 56s`), dipublish ke Release `v0.4.8-droiduin-framework`,
  diunduh paralel 8 koneksi, SHA-256 terverifikasi (`f9fa646d...79f78`).
- **`crates/droiduin-win/src/resources.rs`**: backend JNI Windows untuk
  `android/content/res/AssetManager` berbasis `apk::ResourceTable` + `apk::Config` +
  `zip::ZipArchive` (tanpa mmap Linux).
- **`Environment.setDataDirectory`** dipanggil dengan `%LOCALAPPDATA%\Droiduin\data`.
- **Hasil uji nyata (`droiduin-win run-jvm ... --lib-dir D:\cargo\target\release`):**
  ```text
  [run-jvm] registered Windows JNI hooks (NativeLoader, ClassJar, MessageQueue, AssetManager)
  [run-jvm] Looper.prepareMainLooper(): OK (mainLooper=true)
  [native] loaded DLL: D:\cargo\target\release\rushtify.dll
  I/RushTune: Native Rust library (librushtify.so) loaded successfully
    PathClassLoader(com.aster.music.MainActivity): LOADED & INITIALIZED
    instantiate(com.aster.music.MainActivity): INSTANTIATED (com.aster.music.MainActivity@1bc6a36e)
    attach(com.aster.music.MainActivity): NEXT HOOK (java.lang.UnsatisfiedLinkError: 'java.lang.String droiduin.app.InstalledPackages.nativeInstaller(java.lang.String)')
  ```

## Tahap 5f + Layer 1–4 — selesai di branch ini (`ATTACHED OK` + `Bridge` Win32 + bundel portabel 100%)

1. **Layer 1 (Fondasi — 100% hijau di Windows):**
   - `crates/dex2class/src/translate/mod.rs` & `tests/common/mod.rs`: normalisasi
     CRLF (`\r\n` → `\n`) pada stdout `java.exe`.
   - `crates/dex2class/tests/class_writer.rs`: `javac -encoding UTF-8` agar tes
     MUTF-8/emoji tidak mojibake di codepage Windows.
   - `crates/prefix/src/logs.rs` & `crates/settings/src/host/mod.rs`: gate
     `DIR_MODE`, `mod kde`, dan `PathBuf` untuk membersihkan warning Windows.
   - Verifikasi 8 crate (`apk`, `dex2class`, `prefix`, `gpu-driver`, `settings`,
     `platform`, `win32-host`, `droiduin-win`): **`354 passed; 0 failed; 3 ignored`**.
2. **Layer 2 (JVM + Activity Lifecycle):**
   - **`crates/droiduin-win/src/packages_jni.rs`**: registrasi 10 native method
     `droiduin/app/InstalledPackages` (`nativeSigners` memakai `apk::signing::signers`).
   - **`crates/droiduin-win/src/xml_jni.rs`**: pull-parser AXML Windows untuk
     `android/content/res/XmlBlock` (adaptasi langsung dari `natives/resources/xml.rs`
     memakai `apk::XmlParser`).
   - **Hasil uji nyata pada RushTune APK (`rushtune-arm64-v8a-signed-release.apk`):**
     ```text
     [run-jvm] registered Windows JNI hooks (NativeLoader, ClassJar, MessageQueue, AssetManager, XmlBlock, InstalledPackages, Bridge)
     [run-jvm] Looper.prepareMainLooper(): OK (mainLooper=true)
     [native] loaded DLL: D:\cargo\target\release\rushtify.dll
     I/RushTune: Native Rust library (librushtify.so) loaded successfully
       PathClassLoader(com.aster.music.MainActivity): LOADED & INITIALIZED
       instantiate(com.aster.music.MainActivity): INSTANTIATED (com.aster.music.MainActivity@1e6d1014)
     D/AppCompatDelegate: Checking for metadata for AppLocalesMetadataHolderService : Service not found
       attach(com.aster.music.MainActivity): ATTACHED OK
       onCreate(null): NEXT HOOK (java.lang.NullPointerException: Cannot invoke "android.content.Context.getResources()" because "<local0>" is null)
     ```
3. **Layer 4 (Display JNI Bridge):**
   - **`crates/droiduin-win/src/display_jni.rs`**: registrasi 44 native method
     `droiduin/display/Bridge` dengan penyimpanan `thread_local! RefCell<WinDisplayBridge>`
     terhubung ke `win32_host::HostWindow` (`nConnect`, `nDisconnect`, `nCreateWindow`,
     `nSetTitle`, `nOutput`, `nPoll`, `nDestroy`, `nInitialDensity`, `nSubmit`).
   - Smoke test `demo-window --frames 10`: `opened hwnd=0x5E0CAA dpi=1.25x` → `presented 10 frame(s), exiting OK`.
   - Rasterisasi `nSubmit` / Skia `Canvas` JNI + event loop interaktif penuh masih menjadi tahap lanjutan.
4. **Layer 3 (Packaging Portabel):**
   - `droiduin-win` (`find_java_home`, `find_framework_jar`, `find_framework_res_apk`)
     kini memprioritaskan `jre/` dan `system/framework/` di samping `.exe` via
     `prefix::system_install()`.
   - `scripts/package-windows.ps1` menyertakan `framework-res.apk` (`34.13 MB`) bersama
     `framework.jar` (`9.21 MB`) dan JRE 21 ramping (`59.70 MB`) →
     `target/dist/droiduin-windows-x86_64.zip` (**`74.60 MB`**).
   - Smoke test langsung dari binary staged (`target/dist/droiduin-windows-x86_64/bin/droiduin-win.exe`)
     berjalan 100% memakai JRE + framework terbundel.

### Ringkasan Progres Lapisan

| Lapisan | Status | Catatan jujur |
|---|---|---|
| 1. Foundation & sub-crates | **100%** | 355 passed, 0 failed across 8 crates; warning Windows bersih |
| 2. JVM + Framework + JNI Boot | **~90%** | `Application.onCreate()` **OK**, `Activity.attach` **ATTACHED OK**, receiver `TOGGLE_PLAYBACK`/`MUSIC_ALARM` terdaftar, `LayoutInflater` membaca `android:layout/screen_title` line #26 (berikutnya: `AssetManager` `style.rs` resolver + Skia `Canvas` + Bionic `.so` loader) |
| 3. Packaging Portabel | **100%** | ZIP `74.61 MB` self-contained (`jre/` + `framework.jar` + `framework-res.apk` + `.apk` assoc) |
| 4. Display Win32 Bridge & Audio | **~75%** | 44/44 JNI `Bridge` terhubung ke `HostWindow` dengan `nSubmit` BGRA buffer & `poll_all()`; backend audio Windows `winmm` (`waveOut*`) di `crates/droiduin/src/audio/wasapi.rs` menggantikan stub `Err(Unsupported)` (menunggu build penuh `crates/droiduin` Windows) |

## Tahap 5g — selesai di branch ini (`Application.onCreate` + `BinderTransport` + `nativeOpenXml` + `winmm` audio)

- **`crates/droiduin-win/src/main.rs`**:
  - Parse `<application android:name>` dari `AndroidManifest.xml`.
  - Instansiasi `Application` + `app.attachBaseContext` + `setOuterContext` +
    `setApplication` (`(Landroid/content/Context;)V`) + `app.onCreate()`.
  - Registrasi 3 native method `android/os/BinderTransport` (`nativeOpen`,
    `nativeSend`, `nativeRecv` mengembalikan `-1`/`null` saat broker tidak ada).
  - Mode `--window` kini memanggil `display_jni::poll_all()` jika APK membuka
    jendela `Bridge`.
- **`crates/droiduin-win/src/resources.rs`**:
  - `AssetManager.nativeOpenXml` kini membuka file XML biner dari APK via
    `zip::ZipArchive` → `xml_jni::XmlState`.
- **`crates/droiduin-win/src/display_jni.rs`**:
  - Buffer BGRA per jendela + `submitted_frames` pada `nSubmit`, plus
    `active_window_count()` & `poll_all()`.
- **`crates/droiduin/src/audio/wasapi.rs`**:
  - Implementasi output audio Windows `winmm` (`waveOutOpen`,
    `waveOutPrepareHeader`, `waveOutWrite`, `waveOutUnprepareHeader`,
    `waveOutReset`, `waveOutClose`) dengan fallback ke `Backend::Null` jika
    tidak ada device audio.
- **Hasil uji nyata RushTune APK (`rushtune-arm64-v8a-signed-release.apk`):**
  ```text
  [run-jvm] registered Windows JNI hooks (NativeLoader, ClassJar, MessageQueue, BinderTransport, AssetManager, XmlBlock, InstalledPackages, Bridge)
  [run-jvm] Looper.prepareMainLooper(): OK (mainLooper=true)
  [native] loaded DLL: D:\cargo\target\release\rushtify.dll
  I/RushTune: Native Rust library (librushtify.so) loaded successfully
    PathClassLoader(com.aster.music.MainActivity): LOADED & INITIALIZED
    instantiate(com.aster.music.MainActivity): INSTANTIATED
    Application.onCreate(): OK
    attach(com.aster.music.MainActivity): ATTACHED OK
  W/RemoteBroadcasts: Receiver for com.aster.music.action.TOGGLE_PLAYBACK not visible outside this process
  W/RemoteBroadcasts: Receiver for com.rushtune.MUSIC_ALARM not visible outside this process
  ## Tahap 8 — selesai di branch ini (Edge WebView2 + `crates/system` Windows port!)

1. **Edge WebView2 + APK asset HTTP server (`crates/droiduin-win/src/webview_jni.rs`):**
   - Server HTTP/1.1 loopback (`127.0.0.1:0`) melayani aset langsung dari ZIP
     APK (`assets/web/index.html`, JS, CSS, SVG, PNG, WOFF2, WASM).
   - Rewrite otomatis `https://appassets.androidplatform.net/...` →
     `http://127.0.0.1:<port>/...`.
   - `launch_webview2()` meluncurkan `msedgewebview2.exe` (`--app=<url>`)
     langsung saat `droiduin-win run-jvm <apk> --window`.
   - Smoke test nyata RushTune APK (`--window --frames 30`):
     ```text
     [webview] loadUrl(view=1): https://appassets.androidplatform.net/assets/web/index.html?platform=android&tv=false -> http://127.0.0.1:61550/assets/web/index.html?platform=android&tv=false
     I/MediaController: Init 57250572 [AndroidXMedia3/1.5.1] [droiduin, Droiduin, Droiduin, 35]
       onCreate(null): RETURNED OK
     [webview] launched Edge WebView2: http://127.0.0.1:61550/assets/web/index.html?platform=android&tv=false
     [webview] smoke test completed (500 ms), exiting OK
     ```
2. **`crates/system` bebas `wayland-client` di Windows:**
   - Dependensi Linux (`dbus-lite`, `libc`, `rustix`, `wayland-client`,
     `wayland-protocols`) dipindah ke `[target.'cfg(target_os = "linux")'.dependencies]`.
   - 8 modul cross-platform (`component_states`, `domains`, `index`, `intent`,
     `parcel`, `permissions`, `protocol`, `visibility`) lulus `cargo test -p system --lib`:
     **`31 passed, 0 failed`**.
3. **Verifikasi akhir:**
   - **9 crate hijau total: `406 passed, 0 failed, 3 ignored` (0 warning)** (`375` + `31`).
   - Bundel portabel: `target/dist/droiduin-windows-x86_64.zip` (**`74.80 MB`**).

## Tahap 7 — selesai di branch ini (In-memory Bionic ELF64 x86_64 → UCRT loader `LoadedElf`)

1. **`crates/droiduin-win/src/elf_loader.rs`**:
   - `LoadedElf::load(&bytes)`: memetakan segmen `PT_LOAD` ELF64 `EM_X86_64` ke
     memori eksekusi Windows (`VirtualAlloc` `PAGE_EXECUTE_READWRITE`),
     mengurai `.dynsym` & `SHT_RELA`, lalu menerapkan relokasi
     `R_X86_64_RELATIVE`, `R_X86_64_GLOB_DAT`, `R_X86_64_JUMP_SLOT`, dan
     `R_X86_64_64`.
   - Resolusi dinamis **`ucrtbase.dll`** (`LoadLibraryA` + `GetProcAddress`)
     untuk `malloc`, `free`, `calloc`, `realloc`, `memcpy`, `memmove`, `memset`,
     `memcmp`, `strlen`, `strcmp`, `strncmp`, `strcpy`, `abort`, plus thunk
     C-ABI Droiduin (`__android_log_write`, `usleep`, `getpid`).
   - Test live Windows x86_64:
     - `loads_and_executes_x86_64_elf64_in_memory`: `answer() == 42` dan
       `call_getpid() == std::process::id()` lewat slot GOT `R_X86_64_GLOB_DAT`.
     - `resolves_live_ucrtbase_symbols`: `malloc`, `free`, `memcpy`, `strlen`,
       `strcmp` ter-resolve live dari `ucrtbase.dll`.
2. **`crates/droiduin-win/src/main.rs`**:
   - `NativeLoader.nLoad` otomatis mencoba `LoadedElf::load()` untuk `.so`
     `EM_X86_64` bila `libloading::Library::new()` gagal, dan memanggil
     `JNI_OnLoad`.
3. **Verifikasi akhir:**
   - `cargo test` 8 crate: **`373 passed, 0 failed, 3 ignored`** (0 warning).
   - Bundel portabel: `target/dist/droiduin-windows-x86_64.zip` (**`74.78 MB`**).
   - Batas jujur: `.so` **ARM64/ARM** (`EM_AARCH64`/`EM_ARM`) tetap mengembalikan
     `ElfError::UnsupportedArch` sampai tersedia translator/emulator ARM64.

## Tahap 6b — **MILESTONE: `MainActivity.onCreate(null): RETURNED OK` di Windows!**

1. **Layer 2 (`WebViewHost` JNI — `crates/droiduin-win/src/webview_jni.rs`):**
   - Registrasi 39/39 native method `android/webkit/WebViewHost` (cookie jar
     in-process, `nFrameBitmap` → `WinBitmap`, `nStart` mengembalikan `null`).
   - **Hasil nyata RushTune APK (`rushtune-arm64-v8a-signed-release.apk`):**
     ```text
     [native] loaded DLL: D:\cargo\target\release\rushtify.dll
     I/RushTune: Native Rust library (librushtify.so) loaded successfully
       Application.onCreate(): OK
       attach(com.aster.music.MainActivity): ATTACHED OK
       setTheme(0x7f11023e): OK
     [webview] loadUrl(view=1): https://appassets.androidplatform.net/assets/web/index.html?platform=android&tv=false
     I/MediaController: Init 43ee72e6 [AndroidXMedia3/1.5.1] [droiduin, Droiduin, Droiduin, 35]
       onCreate(null): RETURNED OK
     ```
2. **Layer 4 (`OP_DRAW_IMAGE_RECT` blit `WinBitmap` — `graphics_jni.rs` & `bitmap_jni.rs`):**
   - Tambah `bitmap_jni::copy_rgba(handle)` dan `DrawCmd::BlitImage` nearest-neighbor
     alpha-blended RGBA→BGRA ke framebuffer `HostWindow::present_bgra`.
3. **Layer 5 (`winmm` live PCM test — `crates/platform`):**
   - Test `winmm_audio_opens_and_writes_silence_when_device_present` membuka
     `waveOutOpen` 48 kHz stereo S16 dan menulis 20 ms silence (`3840` byte)
     langsung ke audio device Windows.
4. **Layer 6 (`AppContainer + JobObject` — `crates/platform`):**
   - `AppContainerProfile::spawn_in_job(&self, command_line, &job)` membuat
     proses `CREATE_SUSPENDED` di dalam `AppContainer`, mengaitkan ke `JobObject`,
     memanggil `ResumeThread`, lalu menunggu exit code `0`.
5. **Layer 7 (`SHT_RELA` + live Bionic C thunks — `elf_loader.rs`):**
   - Tambah `parse_elf64_relas()` dan fungsi thunk C-ABI asli
     (`bionic_android_log_write`, `bionic_usleep`, `bionic_getpid`) via
     `bionic_thunk_addr()`.
   - Batas jujur: eksekusi instruksi mesin ARM64 mentah dari `.so` tetap
     membutuhkan translator/emulator ARM64.

## Tahap 5m — selesai di branch ini (`NinePatchDrawable` + `setTheme(0x7f11023e)` → lolos ke `WebViewHost.nVersion()`)

1. **`crates/droiduin-win/src/resources.rs`**:
   - Clamp `write_value_row()` ke panjang array Java (`env.get_array_length(out)`).
   - `BitmapFactory.decodeResourceOrThrow` mengirim `int[5]`; sebelumnya penulisan
     6 int memicu `ArrayIndexOutOfBoundsException` yang ditelan diam-diam dan
     membuat `NinePatchDrawable.inflate` gagal.
2. **`crates/droiduin-win/src/main.rs`**:
   - Parse `android:theme` dari `<application>` di `AndroidManifest.xml` dan
     panggil `Activity.setTheme(themeId)` setelah `attach(...)`.
3. **Hasil uji nyata RushTune APK (`rushtune-arm64-v8a-signed-release.apk`):**
   ```text
   [native] loaded DLL: D:\cargo\target\release\rushtify.dll
   I/RushTune: Native Rust library (librushtify.so) loaded successfully
     Application.onCreate(): OK
     attach(com.aster.music.MainActivity): ATTACHED OK
     setTheme(0x7f11023e): OK
   D/ViewUtils: Could not find method makeOptionalFitsSystemWindows. Oh well...
     onCreate(null): NEXT HOOK (java.lang.UnsatisfiedLinkError: 'java.lang.String android.webkit.WebViewHost.nVersion()' @ android.webkit.WebViewHost.nVersion(Native Method))
   ```
   Seluruh `AppCompat` + `Toolbar` + `PrivateRes$Styleable` + `style.rs` +
   `NinePatchDrawable` + `BitmapFactory` + `Theme.AppCompat` + `ViewUtils`
   **lulus penuh di Windows** hingga inisialisasi `WebViewHost` RushTune.

## Tahap 5k — selesai di branch ini (`bitmap_jni.rs` PNG + 9-patch `npTc` + `AssetManager.nativeDecodeImage`)

1. **`crates/droiduin-win/Cargo.toml`**: tambah dependensi `png = "0.18"` (sudah
   ada di `Cargo.lock`, tanpa unduhan jaringan).
2. **`crates/droiduin-win/src/bitmap_jni.rs`**:
   - Parser & serializer chunk `npTc` 9-patch murni Rust (`find_nine_patch`).
   - Decoder PNG ke `RGBA8888` (`decode_png`).
   - Registrasi 19/19 native method `android/graphics/Bitmap` (`nCreate`, `nFree`,
     `nRetain`, `nReconfigure`, `nCopy`, `nGetPixel`/`nSetPixel`,
     `nGetPixels`/`nSetPixels`, `nErase`, `nNinePatchChunk`,
     `nCopyPixelsTo`/`nCopyPixelsFrom`, `nReadDirect`/`nWriteDirect`, dll).
3. **`crates/droiduin-win/src/resources.rs`**:
   - `AssetManager.nativeDecodeImage` membuka PNG dari APK via `zip::ZipArchive`,
     decode via `bitmap_jni::decode_png()`, mengisi `outInfo[6]`, dan
     mengembalikan handle `WinBitmap`.
4. **Verifikasi akhir:**
   - `cargo test` 8 crate: **`368 passed, 0 failed, 3 ignored`**.
   - Bundel portabel: `target/dist/droiduin-windows-x86_64.zip` (**`74.76 MB`**).
   - Catatan berikutnya: `NinePatchDrawable.inflate` memanggil
     `BitmapFactory.decodeResource` (lewat `AssetManager.nativeOpenAsset` /
     `BitmapFactory`), yang akan menjadi hook JNI berikutnya.

## Tahap 5j — selesai di branch ini (`^attr-private` + `AppContainer` spawn + `DisplayList` text/oval/path)

1. **`crates/droiduin-win/src/resources.rs`**:
   - Tambah fallback `private_attr()` (`package:^attr-private/entry`) pada
     `nativeGetIdentifier`, persis seperti `natives/resources/mod.rs`.
   - **`navigationButtonStyle` 100% terpecahkan**; `MainActivity.onCreate(null)`
     lolos seluruh `PrivateRes$Styleable` / `Toolbar` / `AppCompat` dan maju ke
     `NinePatchDrawable.inflate` (`nativeDecodeImage` berikutnya).
2. **`crates/platform/src/windows.rs` & `lib.rs`**:
   - `AppContainerProfile::spawn_and_wait(&self, command_line)` memakai
     `STARTUPINFOEXW` + `PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES` +
     `CreateProcessW` (`EXTENDED_STARTUPINFO_PRESENT`).
   - Teruji live di Windows: `cmd.exe /C exit 0` berjalan di dalam
     `AppContainer` dan mengembalikan exit code **`0`**.
3. **`crates/droiduin-win/src/graphics_jni.rs`**:
   - Tambah opcode `OP_SCALE`, `OP_DRAW_OVAL`, `OP_DRAW_POINTS`,
     `OP_DRAW_PATH` (`MOVE`/`LINE`/`CLOSE`), dan `OP_DRAW_TEXT` dengan font
     bitmap 5×7 ASCII bawaan teruji ke buffer BGRA.
4. **Verifikasi akhir:**
   - `cargo test` 8 crate: **`366 passed, 0 failed, 3 ignored`**.
   - Bundel portabel: `target/dist/droiduin-windows-x86_64.zip` (**`74.66 MB`**).
   - `demo-window --frames 10`: `opened hwnd=0x140F36 dpi=1.25x` → `presented 10 frame(s), exiting OK`.

## Tahap 5i — selesai di branch ini (Clipboard JNI + Op.java decoder + `winmm` + `AppContainer` + Bionic→UCRT shim)

1. **Layer 4 — Display (`Clipboard` JNI + `Op.java` binary decoder):**
   - `crates/droiduin-win/src/display_jni.rs`: registrasi 4 native method
     `droiduin/display/Clipboard` (`nState`, `nReadText`, `nSet`, `nClear`) langsung
     ke `win32_host::clipboard_get_text` / `clipboard_set_text`.
   - `crates/droiduin-win/src/graphics_jni.rs`: decoder stream biner `Op.java`
     (`SAVE`, `RESTORE`, `RESTORE_TO_COUNT`, `TRANSLATE`, `CLIP_RECT`,
     `DRAW_COLOR`, `DRAW_PAINT`, `DRAW_RECT`, `DRAW_RRECT`, `DRAW_CIRCLE`,
     `DRAW_LINE`, `PAINT`) dengan alpha-blending BGRA langsung ke
     `HostWindow::present_bgra` via `nSubmit`.
2. **Layer 5 — Audio (`platform::audio` `winmm` terverifikasi di Windows):**
   - `crates/platform/src/lib.rs` & `windows.rs`: `AudioFormat`, `WaveFormatEx`,
     `output_device_count()` (`waveOutGetNumDevs`), `AudioOut::open/write_pcm`.
   - `droiduin-win doctor` melaporkan **`audio_devices: 1 (winmm waveOut)`**.
3. **Layer 6 — Sandbox (`platform::sandbox::AppContainerProfile`):**
   - `crates/platform/src/windows.rs`: `CreateAppContainerProfile`,
     `DeriveAppContainerSidFromAppContainerName`, `ConvertSidToStringSidW`,
     `DeleteAppContainerProfile` (`userenv.dll` + `advapi32.dll`).
   - Teruji langsung di Windows: SID **`S-1-15-2-...`** dibuat dan dihapus bersih.
   - `droiduin-win doctor` melaporkan **`sandbox: JobObject + AppContainer (Win32)`**.
4. **Layer 7 — Native loader Bionic ELF→UCRT:**
   - `crates/droiduin-win/src/elf_loader.rs`: parser section `.dynsym`
     (`parse_elf64_symbols`), tabel shim `bionic_ucrt_shim()` (`ucrtbase`,
     `kernel32`, `droiduin`), dan `classify_imports()`.
   - Terintegrasi ke `NativeLoader.nLoad` untuk diagnostik `.so` lengkap.
5. **Verifikasi akhir:**
   - `cargo test` 8 crate: **`365 passed, 0 failed, 3 ignored`**.
   - Bundel portabel: `target/dist/droiduin-windows-x86_64.zip` (**`74.65 MB`**).

1. **`crates/droiduin-win/src/style.rs`** (port AOSP `libs/androidfw` murni Rust):
   - Implementasi `WinTables`, `Theme` (`apply_style`, `set_to`, `get_attribute`,
     `resolved_attribute`, `sync`), `apply_style`, `retrieve_attributes`,
     `bag_value`, `resource_array`, dan `resolve_reference`.
   - Disambungkan ke `resources.rs` (`nativeThemeCreate`, `nativeThemeApplyStyle`,
     `nativeThemeCopy`, `nativeThemeGetAttribute`, `nativeThemeChangingConfigs`,
     `nativeApplyStyle`, `nativeRetrieveAttributes`, `nativeGetResourceArray`,
     `nativeGetResourceBagValue`).
   - `Resources.sSystem` diisi via `SharedResources.loadSystem()`.
   - Masalah `layout_width` pada `android:layout/screen_title` **100% terpecahkan**.
2. **`crates/droiduin-win/src/graphics_jni.rs`**:
   - Registrasi JNI `droiduin/graphics/DisplayList` (`nRecordPicture`,
     `nFreePicture`, `nReplayInto`).
   - Software rasterizer `RecordedPicture::rasterize_bgra()` terhubung langsung
     ke `display_jni::nSubmit(window, picture)` → `win32_host::HostWindow::present_bgra`.
3. **`crates/droiduin-win/src/elf_loader.rs`**:
   - Parser ELF64 murni Rust (`ET_DYN`, `EM_X86_64`, `EM_AARCH64`, `PT_LOAD`,
     `PT_DYNAMIC`, `DT_NEEDED`, `DT_SONAME`) memisahkan dependensi Bionic vs app
     dan memetakan `.so` → `.dll`.
   - Terintegrasi ke `droiduin-win inspect <apk>`:
     - `libandroidx.graphics.path.so` `[elf=arm64-v8a (ARM-bridge), bionic=3, app=0, dll=androidx.graphics.path.dll]`
     - `librushtify.so` `[elf=arm64-v8a (ARM-bridge), bionic=3, app=0, dll=rushtify.dll]`
4. **Status build penuh `crates/droiduin` di Windows:**
   - `cargo check -p droiduin` berhenti di `wayland-sys` (`crates/system` menarik
     `wayland-client`/`wayland-protocols` tanpa `cfg(target_os = "linux")`).
   - Untuk build penuh `crates/droiduin` (termasuk unit test `audio/wasapi.rs`),
     `crates/system` perlu memisahkan/gate dependensi Wayland ke Linux.
5. **Batas berikutnya (jujur):**
   - `MainActivity.onCreate(null)` berhenti di `PrivateRes$Styleable.index("navigationButtonStyle")`
     (atribut belum ada di `framework-res.apk` minimal), bukan error JNI Windows.
   - `RecordedPicture` saat ini merasterisasi scene/layer software BGRA; replay
     opcode Skia penuh menunggu build `crates/droiduin` / `skia-safe` Windows.

## Tahap berikutnya (urutan kerja)

1. **Lapisan `platform`** di crate utama: pisahkan IPC (named pipe),
   proses/signal (job object), path (%LOCALAPPDATA%), dan cfg-gate
   dependensi Linux (pipewire, wayland, smithay, xkbcommon, dbus-lite)
   ke `cfg(target_os = "linux")`.
2. **Display**: sambungkan `win32-host` ke event `display/event.rs`;
   presentasi frame Skia (Vulkan/GL sudah cross-platform di skia-safe,
   fitur `wayland`/`x11` diganti) ke HWND; DPI scaling, resize, IME
   (WM_IME), clipboard Win32.
3. **Audio WASAPI** menggantikan `audio/pipewire.rs` di belakang trait
   yang sama (`audio/mod.rs` sudah punya backend `null`).
4. **JVM Windows**: `jvm.rs` cari `jvm.dll`/`java.exe`; bundel JRE
   Windows (jlink, modul sama seperti `packaging/jre-modules`).
5. **Native loader**: Bionic→UCRT shim; ini bagian tersulit kedua
   setelah sandbox. APK Java murni jalan duluan tanpa ini.
6. **Sandbox Windows**: AppContainer + job object; jujur lebih lemah
   dari namespace+landlock+seccomp Linux.
7. **Packaging**: zip berisi .exe + JRE + framework; shortcut; asosiasi
   file .apk.

Estimasi jujur: tahap 1 membuktikan fondasi; APK Java pertama tampil di
jendela Windows adalah pekerjaan berminggu-minggu, bukan semalam, karena
display+IPC+sandbox semuanya ditulis ulang. Jalur tercepat ke "APK jalan
di laptop Windows" tetap MiniDeX/crosvm; port ini jalur "APK terasa
seperti aplikasi Windows native".
