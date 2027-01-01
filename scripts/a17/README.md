# M0 — Platform image Android 17

Pipeline pengambil platform Android 17 (API 37, Cinnamon Bun) dari image
Cuttlefish/GSI x86_64 menjadi bahan runtime: satu set DEX platform hasil
merge, `framework-res.apk`, dan `platform.json`.

## Pemakaian

```sh
python scripts/a17/make_platform_image.py \
  --super super.img \
  --out out/image17 \
  --d8 /path/d8.jar
```

Atau dari pohon partisi yang sudah diekstrak (`system_a/`, `system_ext_a/`,
`product_a/`):

```sh
python scripts/a17/make_platform_image.py --root /path/root --out out/image17 --d8 /path/d8.jar
```

`--no-merge` berhenti setelah inventaris JAR tanpa menjalankan D8.

Tambahkan `--stubs --dex2jar /path/dex-tools-v2.4/lib` untuk sekaligus
membuat `fwstubs.jar` (66.776 class dari 9 DEX platform) supaya `javac` bisa
mengompilasi terhadap hidden API Android 17. Alternatif: set `DEX2JAR_LIB`.

### Kebutuhan

| Alat | Keterangan |
| --- | --- |
| Python 3.10+ | parser liblp dan orkestrasi |
| Ekstraktor EROFS | `fsck.erofs` (erofs-utils) di PATH, atau `EROFS_EXTRACT=/path/erofs-unpacker` |
| 7-Zip | `7z`/`7zz`/`7za` di PATH, atau `SEVEN_ZIP=/path/7z.exe` (untuk payload ext4 di dalam APEX) |
| `d8.jar` | build-tools Android 37 (`D8_JAR=/path/d8.jar` atau `--d8`); butuh Java 17+ |
| dex-tools (opsional) | `--stubs`: dex2jar untuk mengubah DEX platform menjadi `.class` stub |

Variabel lingkungan dipakai supaya path Windows dan Linux tidak perlu diubah
di script.

### Keluaran

```
out/image17/
├── platform.json                 # versi build, inventaris JAR, statistik DEX
├── system/build.prop
└── system/framework/
    ├── classes.dex               # DEX v041 (container 9 logical DEX, 66.776 class)
    └── framework-res.apk
```

`platform.json` mencatat `dex`, `classes`, `sha256`, dan versi DEX setiap JAR
masukan. JAR yang dipakai: `system/framework` (daftar `SYSTEM_JARS`) ditambah
`javalib/*.jar` dari APEX di `APEX_MODULES`, tanpa `service-*.jar`, `ons-lib.jar`
(duplikat `framework-telephony.jar`), dan `com.android.extservices` (duplikat
`com.android.adservices`).

## Catatan kompatibilitas DEX v41

D8 build-tools 37 hanya menulis container v41 jika diberi JVM property
`-Dcom.android.tools.r8.dexContainerExperiment` (flag itu yang dipakai script);
tanpa itu hasil merge selalu v039. Script menghitung statistik container
(logical DEX dan total class) dengan menyusuri header tiap entri memakai
`file_size`, sesuai format v41 (header `0x78`, `container_size` di `0x70`,
`header_offset` di `0x74`).

## Diverifikasi pada image

Cuttlefish Android 17 QPR2 dari `minidex` (`super.img` 939 MB):

- `ro.build.version.sdk=37`, `sdk_full=37.2`, `security_patch=2026-12-05`
- 61 JAR platform → 1 `classes.dex` v041 berisi 9 logical DEX, 66.776 class, 74,2 MB
- `framework-res.apk` 38,9 MB
