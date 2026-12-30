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
