# Audit crosvm untuk MiniDeX Android 17 ultralight + AsterOS

Tanggal: 31 Desember 2026. Sumber: `Cargo.toml` google/crosvm (daftar feature
resmi), Book of crosvm (book.crosvm.dev), log boot sukses run 52790270040,
dan workflow `build-crosvm-linux.yml` repo ini.

Build trimmed sekarang:
`--no-default-features --features "x,gpu,net,balloon,pvclock,android-sparse,audio,default-no-sandbox"`,
binary ±4,8 MB terkompresi, GPU virtio 2D (SwiftShader di guest).

## Temuan penting

1. **Sentuh bukan bug crosvm.** Feature `gpu` resmi mencakup "basic display
   and input features" — virtio-input multi-touch/keyboard/mouse sudah ada di
   binary sekarang. Layar tidak bisa disentuh karena perintah run tidak
   memasang `--input` sama sekali (guest hanya mendaftarkan Power/Sleep
   Button). Perbaikan ada di jalur boot-test/host, bukan di build.
2. **Snapshot ada tapi sangat eksperimental.** Book of crosvm: "highly
   experimental, 100% not supported, only supports a very limited set of
   devices", format tidak stabil, restore hanya ke VM baru lewat
   `crosvm run --restore`, ambil lewat `crosvm snapshot take` + control
   socket `-s`. Tidak ada feature flag khusus; selalu terkompilasi. Untuk
   boot ±12 detik ini tetap kandidat utama, tapi wajib uji dengan set
   perangkat kita (gpu 2d, net, snd, input) — perangkat yang belum
   mendukung snapshot bisa menggagalkan take/restore.
3. **`slirp` dan `qcow` hilang dari build kita**, padahal keduanya feature
   default crosvm. Tanpa slirp, jaringan guest hanya tap (butuh root/
   CAP_NET_ADMIN) — di laptop pengguna dan di AsterOS itu menyulitkan.
   Tanpa qcow, disk data persisten tidak bisa copy-on-write/snapshot file.
   Keduanya ditambahkan ke workflow pada audit ini.
4. **Clone crosvm tidak di-pin.** Workflow mengambil HEAD google/crosvm
   setiap build; binary rilis bisa berubah diam-diam dan snapshot format
   memang tidak stabil antar versi. Audit ini menambahkan pencatatan SHA
   crosvm ke log + release notes; pin penuh menyusul setelah satu build
   hijau terverifikasi.
5. **`--gpu width/height` deprecated** (peringatan di crosvm.log run sukses).
   Penggantinya `displays=[...]`. Itu perubahan perintah run (jalur
   boot-test/host), dicatat di sini agar tidak hilang.

## Tabel fitur

| Fitur | Ada sekarang | Dampak ukuran | Kepakai untuk | Keputusan |
|---|---|---|---|---|
| virtio-input multi-touch/keyboard/mouse (`--input`) | Ya (di `gpu`) | 0 | Sentuh/klik/keyboard jendela AsterOS | **Ambil** — tinggal pasang di perintah run |
| Snapshot/restore (`snapshot take`, `run --restore`) | Ya (selalu) | 0 | Boot resume ±12 dtk | **Ambil, uji dulu** — eksperimental, format tidak stabil |
| Control socket `-s` + `crosvm stop/balloon/snapshot` | Ya | 0 | Host mengendalikan VM, syarat snapshot | **Ambil** — host wajib memasang `-s` |
| slirp (user-mode net) | **Tidak → ditambah** | Kecil | Internet guest tanpa root/tap | **Ambil** |
| qcow disk | **Tidak → ditambah** | Kecil | `/data` persisten COW, hemat disk | **Ambil** |
| virtio-fs `--shared-dir type=fs` | Ya (inti, tanpa flag) | 0 | Folder bersama host↔Android (`/sdcard/Computer` ala AsterOS) | **Ambil** — perlu mount di guest + cek kernel Cuttlefish `CONFIG_VIRTIO_FS` |
| 9p `--shared-dir type=p9` | Ya | 0 | Alternatif shared folder bila virtio-fs gagal di guest | Tunda — cadangan saja |
| virtio-snd (`audio`) | Ya | — | Suara Android ke host | **Sudah ambil** — tinggal pasang `--virtio-snd` di run |
| virtio-net tap/vhost (`net`) | Ya | — | Jaringan lokal APK↔Alpine, performa | **Sudah ambil** — tap untuk lokal, slirp untuk internet |
| vsock | Ya (inti) | 0 | adb + kanal host↔guest AsterOS | **Sudah dipakai** (adb vsock) |
| Balloon adaptif (`balloon`) | Ya | — | RAM guest naik/turun ikut host (adaptive RAM AsterOS) | **Sudah ambil** — host perlu loop `crosvm balloon` |
| pvclock | Ya | — | Jam guest benar setelah suspend/resume snapshot | **Sudah ambil** |
| android-sparse | Ya | — | Baca super.img sparse langsung | **Sudah ambil** |
| rng virtio | Ya (inti) | 0 | Entropi boot (log: entropy.dat hilang) | **Ambil** — pasang `--rng` di run |
| pmem/dax | Ya (inti) | 0 | Image sistem read-only mmap, boot lebih cepat | Tunda — uji setelah snapshot |
| zstd-disk | Tidak | Kecil | Disk sistem terkompresi seekable, unduhan kecil | Tunda — kandidat paket rilis |
| composite-disk | Tidak | Sedang (protobuf) | Gabung partisi tanpa salin | Tunda — GPT kita sudah jalan |
| swap (vmm-swap) | Tidak | Sedang | RAM guest di-swap host saat idle | Tunda — Linux saja, uji balloon dulu |
| stats | Tidak | Kecil | Metrik VM untuk Monitor AsterOS | Tunda — Monitor sudah punya sumber lain |
| usb (XHCI passthrough) | Tidak | Sedang | USB fisik ke Android | Tunda — Linux saja, kebutuhan belum ada |
| pci-hotplug | Tidak | Kecil | Hotplug net | Tunda |
| gfxstream / virgl_renderer | Tidak | Besar + dependensi | GPU 3D asli, buang SwiftShader | Tunda — virglrenderer runner terlalu tua; gfxstream kandidat Windows |
| vulkan_display / wl-dmabuf / virtio_wl | Tidak | Sedang | Display zero-copy Wayland | Tunda — host AsterOS web, bukan Wayland |
| video-decoder/encoder, media, vaapi/ffmpeg | Tidak | Besar | Decode video hardware | Tunda — SwiftShader + codec guest dulu |
| appimage (jail) | Tidak | Kecil | Packaging AppImage sandboxed | Serahkan jalur packaging |
| gdb | Tidak | Sedang | Debug kernel guest | Tunda — hanya saat perlu |
| WHPX (Windows) vs KVM (Linux) | Beda binary | — | EXE Windows jalan tanpa KVM | **Ambil** — build Windows terpisah, fitur sama sebisa mungkin; snapshot/input di WHPX wajib uji sendiri |

## Bug/risiko yang dicatat

- Snapshot: perangkat belum tentu mendukung semua; format berubah antar
  versi crosvm → snapshot hanya valid untuk binary yang sama. Pin versi.
- `default-no-sandbox`: perangkat tidak di-jail minijail. Praktis untuk
  sekarang, tapi untuk rilis publik ini permukaan keamanan; nilai ulang
  sebelum distribusi luas.
- GPU 2D + SwiftShader: rendering 3D di CPU guest; game/animasi berat akan
  lambat sampai gfxstream/virgl masuk.
- Clone HEAD tanpa pin (diperbaiki sebagian: SHA kini dicatat).
- `--gpu width/height` deprecated → migrasi ke `displays=[...]` di host.

## Perubahan workflow pada audit ini

`build-crosvm-linux.yml`: tambah feature `slirp,qcow`; catat SHA crosvm
yang dibangun ke log dan release notes. Tidak mengubah boot-test.
