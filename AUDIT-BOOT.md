# Audit statis boot vs launch_cvd Cuttlefish resmi

Sumber: google/android-cuttlefish `bootconfig_args.cpp`,
`crosvm_manager.cpp` (ConfigureGraphics guest_swiftshader,
ConfigureBootDevices), `kernel_args.cpp`; log boot run 52748108726,
52750562134, 52752071500.

## Ketidaksesuaian ditemukan sekaligus (diperbaiki satu commit)
1. Grafis salah: gralloc=ranchu (resmi minigbm), egl=emulation
   (guest_swiftshader: angle), cpuvulkan=0 (resmi VK 1.3=4206592),
   opengles 196608 (resmi 196609), hilang display_finder_mode=drm,
   display_framebuffer_format=rgba, guest_disable_renderer_preload.
   Dampak: surfaceflinger SIGABRT loop, zygote exit status 0 loop.
2. Props bootconfig hilang: serialno, ddr_size, enable_bootanimation,
   enable_confirmationui, serialconsole, fstab_suffix=cf.ext4.none,
   wifi_impl=virt_wifi, hw_timeout_multiplier=3, hypervisor.*,
   cuttlefish_service_bluetooth_checker=false, audio tinyalsa
   ignore/simulate (tanpa --sound host).
3. Seleksi APEX vendor hilang: keymint rust_nonsecure, gatekeeper
   nonsecure, weaver/strongbox none, composer ranchu.
4. Device virtio hilang: vsock (HAL/proxy Cuttlefish mengasumsikan),
   virtio-net eth0 (init menunggu /sys/class/net/eth0 5 dtk lalu
   rename_eth0 gagal). Ditambah --vsock cid=3 + tap cvd-mtap-01.
5. Penanda boot_completed false-positive: baris keystore2
   "monitoring for sys.boot_completed=1" dan boringssl zygote64.rc
   membuat workflow mengklaim sukses/zygote jalan. Diperbaiki.
6. Logcat ke kmsg tanpa -b memutar ulang buffer kernel (flood);
   dibatasi main,system,crash.

## Sudah sesuai
- GPU backend=2D untuk guest rendering (resmi IsGuestRenderingMode).
- boot_devices pci0000:00/0000:00:04.0, fstab suntik, vbmeta flags=3,
  EROFS lz4hc, GPT lengkap, ramdisk LZ4 digabung.
- SELinux permissive (resmi bila guest_enforce_security=false).

## Belum bisa tanpa host Cuttlefish
- gfxstream/virgl (crosvm trimmed tidak punya), modem/RIL, GNSS host,
  kamera vsock, lights vsock, tombstone vsock, audio server,
  multiport console BT/NFC/UWB, pstore/pmem, bootloader UEFI
  (kita direct kernel). HAL terkait dibuang/stub di ultralight.

## Akar zygote loop (tombstone adb vsock, run 52763060259)
`JNI FatalError called: (system_server) Not allowlisted (66):
/dev/kmsg_debug` di app_process64/zygote64 saat forkSystemServer.
Penyebab: debug commit menyuntik `stdio_to_kmsg` ke init.zygote64.rc
(bila MINIDEX_LOGCAT=1); fd kmsg_debug warisan fork tidak ada di
allowlist system_server. Diperbaiki: injeksi stdio_to_kmsg dan
service minidex_logcat dihapus (diagnostik cukup adb vsock).
Crash-loop HAL host lain di run yang sama: sensors multihal
(sensors control tidak ada), threadnetwork (node_id=0), uwb
(/dev/hvc9), confirmationui (/dev/hvc8), light, oemlock, nfc,
bt_hci, seriallogging -> di-stop via minidex-host-hal.rc.
netd/media/audioserver restart mengikuti restart zygote.

## Zygote loop berikutnya (run 52765785059)
Setelah stdio_to_kmsg dibuang + HAL host di-stop (crash-loop HAL
berhenti terbukti), zygote masih loop: preload
android.app.SystemServiceRegistry ExceptionInInitializerError /
NoClassDefFoundError boot class loader. Penyebab: ultralight
membuang APEX sistem virt/bt/cellbroadcast/adservices/
healthfitness/ondevicepersonalization/nfcservices/webapp/uwb/
threadnetwork/compos yang jar framework-nya dirujuk
SystemServiceRegistry. Diperbaiki: APEX itu dijaga lagi,
TeleService juga dijaga.

## system_server menunggu ILights (run 52768614114)
Zygote+system_server hidup (zygote start 2x, bukan loop), tapi
boot_completed belum: servicemanager mencoba lazy-start
android.hardware.light.ILights/default 268x karena fragmen VINTF
light masih terdeklarasi padahal service di-stop. Diperbaiki:
fragmen VINTF light+sensors dibuang, APEX cf.light dibuang.
