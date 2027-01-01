# minidex-runtime — Runtime DEX v041 + host Android (stub framework)

Crate Rust `minidex-runtime` (GPL-3.0-or-later, clean-room): pembaca DEX v041,
interpreter, host APK, parser resource/layout, dan framework Android stub.
Satu-satunya dependensi eksternal adalah `zip` (fitur `deflate`) untuk membaca
entri APK. Gelombang M3 menambah type test sadar-antarmuka + default method,
native `System`/`Runtime`/`ClassLoader`, atribut inflater dan renderer yang
lebih kaya, resource bag/array/nama, fixture APK M3, restore `SavedState`
lintas-VM, API aset APK, serta framework fase 5 (`LayoutInflater` factory,
`PackageManager`, `ContextWrapper`, `ViewStub`, `PopupWindow`, dst.).
Gelombang M4 menambah layanan host (`PackageManager`/`ActivityManager`/
`Display` dari manifest APK), inti IPC `Parcel`/`Binder` in-memory, inspeksi
native lib (`lib/<abi>/*.so` + header ELF), dan pass measure/layout View
(lihat bagian M4 di bawah).

## Modul

- `src/dex.rs` — pembaca DEX 035..041 dengan container v41. Untuk container,
  `parse_container` me-rebase tiap entri menjadi `Dex` mandiri: offset header,
  map, proto, class_data, static_values, call-site, dan `code_off` dihitung
  ulang ke relatif-entri, string table bersama (`string_ids`/`string_data` di
  luar rentang entri) disalin ke akhir buffer, dan header hasil rebase ditandai
  `MDXLOC41` (header asli tetap di bytes `0..0x78`). DEX v041 satu file dengan
  offset lokal dikembalikan apa adanya. API: string MUTF-8, types, protos,
  fields, methods, class_defs, class_data, code_item + try/catch, static
  encoded values, map list, call sites, method handles.
- `src/vm.rs` — interpreter: register frame, float/double (termasuk konversi
  int/long), long 64-bit, aritmetika, cabang (perbandingan referensi untuk
  `if-eq`/`if-ne`/`if-eqz`/`if-nez` saat operand berupa objek/null, `null ==
  null`, dan rentang penuh `long`), `switch`, loop, array (termasuk
  multi-dimensi persegi via `reflect.Array.newInstance`), `fill-array-data`,
  `filled-new-array`, field statis/instans, `new-instance`/`new-array`,
  invoke 35c/3rc (virtual/super/direct/static/interface) dengan dispatch
  berdasarkan class runtime, `invoke-custom` untuk `StringConcatFactory` dan
  `LambdaMetafactory` (`metafactory`/`altMetafactory`: lambda non-capturing,
  capturing, method reference, constructor reference; dispatch SAM lewat
  `invoke_lambda`), type test sadar-antarmuka: `instanceof` (0x20) dan
  `checkcast` (0x1f) menelusuri rantai superclass + antarmuka langsung dan
  transitif dari `class_def.interfaces_off` (guard depth/visited terhadap
  siklus), array kovarian untuk komponen referensi serta cocok dengan
  `Cloneable`/`Serializable`/`Object`, `checkcast` melempar
  `ClassCastException` bila gagal (null lolos), resolusi method default
  antarmuka lewat `invoke-interface`/dispatch virtual (cari superclass dulu,
  lalu antarmuka yang dideklarasikan beserta superantarmukanya), inisialisasi
  class (`<clinit>` saat `new-instance`, static
  invoke, akses field statis, dan superclass diinisialisasi sebelum subclass),
  default tipe untuk field instans yang belum ditulis, exception Java yang bisa
  di-catch (`ArrayIndexOutOfBounds`, `NullPointerException`,
  `StringIndexOutOfBounds`, `NumberFormatException`,
  `IllegalArgumentException`, `ArithmeticException`, dll.), `move-exception`,
  `System.arraycopy` dengan validasi bounds, monitor `synchronized`,
  `Object.wait`/`wait(long)`/`wait(long,int)`/`notify`/`notifyAll` (wajib
  memiliki monitor, melempar `IllegalMonitorStateException` bila tidak),
  green thread (`Thread.start`/`yield`/`join`/`sleep`), penjadwalan thread
  pada jalur host (`Vm::call_method` memarkir host thread saat `join`/`sleep`/
  `wait` dan menjalankan `run_scheduler()`; worker yang tersisa dikuras saat
  host method selesai, nilai kembali dan exception tetap diteruskan), GC yang
  memutus siklus, intern string literal lewat tabel weak (tanpa menambah root),
  `add_root`, `collect_garbage`, serta API host (`call_method`, `new_object`,
  `get_object_field`, `set_string_field`, `value_text`).
- `src/natives_java.rs` — native `java.*`: `Integer`, `Long`, `Short`, `Byte`,
  `Character` (kategori huruf/angka/spasi/whitespace, `getNumericValue`,
  konversi case), `Boolean`, `Float`, `Double`, `Math` (bulat, `floorDiv`/
  `floorMod`, trigonometri, `log`/`exp`, `pow`, `hypot`, `signum`, `cbrt`,
  `rint`, `random`, `round`, `copySign`, `toRadians`/`toDegrees`), `System`
  (`loadLibrary`/`load`/`gc` no-op, `getProperty` satu/dua argumen dari tabel
  properti JVM tetap, `getenv` membaca environment host, `lineSeparator`,
  `identityHashCode`), `Runtime` (`getRuntime` singleton per-thread,
  `availableProcessors`, `maxMemory`/`totalMemory`/`freeMemory`),
  `ClassLoader` (`getSystemClassLoader` singleton, `loadClass` terhadap kelas
  DEX yang dimuat + `ClassNotFoundException`, `getResourceAsStream` null),
  `String` (pencarian/bagian string UTF-16, `contains`, `replace` literal,
  `compareTo`, `compareToIgnoreCase`, `equalsIgnoreCase`, `regionMatches`,
  `codePointAt`/`codePointCount`, `toCharArray`, `getBytes`, `join`, `valueOf`,
  `indexOf(int,int)`/`lastIndexOf(int,int)`, `valueOf(char[])`,
  `format`), `StringBuilder` (`delete`, `setCharAt`, `substring`,
  `replace`, `appendCodePoint`, konstruktor kapasitas), `String.format`/
  `PrintStream.printf` (flags, lebar, presisi, `%s/%d/%f/%e/%x/%o/%c/%b/%%/%n`),
  `Object.getClass()`, `Class` (`getName`, `getSimpleName`, `isArray`,
  `isPrimitive`, `getComponentType`), refleksi `Class.forName`/`getMethod`/
  `getField`/`getDeclared*`/`newInstance`, `Method.invoke`, `Field.get`/`set`,
  `Constructor.newInstance` (lihat `notes/reflection-methods.md`), anotasi
  sebagai no-op jujur (`getAnnotation` null, `isAnnotationPresent` false,
  array anotasi kosong; lihat `notes/reflection-annotations.md`),
  `java.lang.reflect.Array` (`newInstance` rekursif untuk array multi-dimensi
  persegi dan `getLength`), dan konstanta `TYPE` primitif (`Integer.TYPE` dst.).
- `src/android.rs` — `AppSession`: memuat DEX aplikasi + `framework/android_stubs.dex`,
  membuat launcher Activity dari manifest, mem-parse `resources.arsc` bila ada
  dan melampirkannya ke VM (`attach_resources`), lalu menjalankan
  `onCreate → onStart → onResume`. `setContentView(int)` pada stub `Activity`
  di-intercept native: id layout di-resolve ke `res/layout/...`, AXML-nya
  di-parse, dan pohon view di-inflate. `Resources.getString`/`getText`/
  `getInteger`/`getBoolean`/`getLayout` (dan `Context.getString`) dilayani dari
  tabel `resources.arsc`; id yang hilang melempar
  `Resources$NotFoundException`. `LifecycleState`:
  `Created/Started/Resumed/Paused/Stopped/Destroyed`. API: `launch`,
  `launch_with_state` (tanpa bundle = Java `null`, atau `SavedState` milik
  host), `save_state` (`onSaveInstanceState` ke `Bundle` baru lalu
  diserialisasi ke `SavedState` — `SavedValue` bertipe `Bool/Int/Long/Float/
  Double/String` dan `Bundle` bersarang; tidak menyimpan referensi VM sehingga
  bisa dibawa ke `AppSession`/`Vm` lain, mis. restore lintas-VM), `find_view`,
  `click` (`performClick`), `text_of` (`TextView.getText`), `lifecycle_state`,
  `pause` (`onPause`→`onStop`), `destroy` (`onDestroy`, idempoten). Activity,
  view hasil `find_view`, dan bundle state di-root di VM sehingga bertahan
  lintas `collect_garbage`. Error memuat nama exception dan `detailMessage`.
- `src/apk.rs` — pembaca APK (zip) dan parser AndroidManifest AXML yang
  di-hardening: semua `rd16`/`rd32`/panjang UTF-8 dicek bounds-nya dan
  aritmetika memakai `checked_*`, sehingga manifest rusak mengembalikan
  `Err(String)`, bukan panic. `Manifest`: package, versionCode/Name,
  min/target SDK, label, main activity (MAIN+LAUNCHER; `activity-alias`
  dikenali), daftar komponen (`activity`, `activity-alias`, `service`,
  `receiver`, `provider`) beserta `exported`. `Apk::load`, `load_dexes`,
  `read`, `has_resources`, plus helper aset: `assets()` (daftar entri
  `assets/` non-direktori, terurut), `read_asset(path)` (menerima
  `hello.txt` maupun `assets/hello.txt`, menolak path absolut, `..`, dan NUL,
  melaporkan `asset not found: ...`), `has_entry(name)` (cocok persis).
- `src/res.rs` — parser `resources.arsc`: tabel global, string pool, chunk
  package/type, entri normal/compact/offset16/sparse, resolusi
  `TYPE_REFERENCE` berantai; nama entri dan tipe dibaca dari pool
  `typeStrings`/`keyStrings`, entri bag/complex (`ResTable_map_entry` dengan
  `parent` + daftar `ResTable_map`) kini diparse ke `Resources::bags`, dan
  entri compact mengambil key dari u16 terkemas. Konfigurasi default
  diutamakan, konfigurasi lain mengikuti urutan file. API: `parse_arsc`,
  `Resources::{ids, has, value, string, int, bool, layout_path, name,
  type_name, bag_ids, has_bag, raw, dimension_raw, float_raw, array,
  array_values, string_array, int_array}` (`array` menelusuri referensi ke
  bag).
- `src/layout_xml.rs` — parser binary AXML untuk layout: string pool
  UTF-8/UTF-16, namespace, resource map, start/end element, atribut bertipe
  (string/int/bool/reference). Hasil `LayoutNode { tag, attrs, children }`
  dengan helper `attr`/`attr_str`/`attr_int`/`attr_bool`/`attr_ref`; input
  rusak mengembalikan `Err`.
- `src/inflater.rs` — `inflate(vm, context, &LayoutNode) -> Value`: membuat
  objek View stub sesuai tag, menerapkan atribut `android:id`, text,
  visibility, enabled, padding/dimensi, dan menambahkan child; atribut
  `AttrValue::Ref` di-resolve lewat `Vm::resources()` (mis.
  `text`/`hint` → string resource, padding → dimensi `Int`, `textColor`/
  `background` → int warna, `id` tetap id view). Atribut tambahan: `hint`
  (`setHint`), `checked` (`setChecked`), `gravity` (int atau nama `Gravity`
  termasuk kombinasi `|`), `maxLines`, `singleLine` (memaku `maxLines=1`),
  `textAllCaps`, `inputType`, `src` (field saja, tidak di-resolve), dan
  `layout_width`/`layout_height`/`layout_weight`/`layout_margin*` yang
  membangun `LayoutParams`/`MarginLayoutParams` (`match_parent`/`fill_parent`
  → -1, `wrap_content` → -2) lalu `View.setLayoutParams`, dengan field
  fallback pada view bila method stub tidak ada. Widget yang tidak ada di stub
  jatuh ke `View` generik; child di bawah non-kontainer ditolak.
- `src/render.rs` — renderer headless: `render_text` (pohon indentasi, mis.
  `LinearLayout` lalu `  TextView#1001 "..."`, ditambah anotasi
  `hint="..."`, `[checked]`/`[unchecked]`, `[invisible]`,
  `[horizontal]`, `[0 children]` hanya saat status berbeda dari default) dan
  `render_html` (HTML ter-escape dengan `class`/`data-id` plus atribut
  `data-type`/`data-hint`/`data-checked`/`data-visibility`/
  `data-orientation`/`data-children`); view `gone` dilewati, kedalaman
  dibatasi 128. Semua probe memakai `call_optional` sehingga method yang
  tidak didefinisikan stub dilewati.
- `src/measure.rs` — pass measure/layout heuristik untuk pohon View stub
  (`measure_tree`/`measure_nodes`, lihat bagian M4).
- `framework/` — 203 berkas Java framework stub Android berbasis Java murni
  (247 kelas di `android_stubs.dex`) yang dikompilasi menjadi
  `android_stubs.jar`/`android_stubs.dex` lalu di-embed lewat
  `include_bytes!`. Cakupannya:
  - Inti: `Activity`, `Context`, `Intent`, `Resources`, `TypedArray`, `Bundle`/
    `BaseBundle` (nilai `Object`: int/long/boolean/string/String[]/objek,
    `remove`/`clear`/copy), `Build`, `Handler`, `Looper`, `Message`,
    `LayoutInflater`, `View`, `ViewGroup` (+ `LayoutParams`/`MarginLayoutParams`),
    `Gravity`, `Window`, widget (`Button`, `CheckBox`, `EditText`,
    `FrameLayout`, `ImageButton`, `ImageView`, `LinearLayout`, `ProgressBar`,
    `RelativeLayout`, `ScrollView`, `TextView`, `Toast`, `ListView`), `Color`,
    `Typeface`, `Rect`, `Drawable`, `Bitmap`, `TextUtils` (+ `TruncateAt`),
    `Editable`, `Log` (delegasi ke native).
  - Fase 2–3: `Application`, `Service`, `Dialog`, `AlertDialog` + `Builder`,
    `DialogInterface`, `ActionBar`, `BroadcastReceiver`, `IntentFilter`,
    `Configuration`, `SharedPreferences`/`SharedPreferencesImpl` (in-memory,
    `Editor` transaksional), `Environment`, `SystemClock`, `Parcel`,
    `Parcelable`, `DisplayMetrics`, `Adapter`/`ListAdapter`/`BaseAdapter`/
    `ArrayAdapter`/`AdapterView`, `java.io.File` (probe filesystem selalu
    false/0), `java.nio.Buffer`/`ByteBuffer` (big-endian, positional/relative).
  - Fase 5: `LayoutInflater` dengan `Factory`/`Factory2`,
    `getFactory`/`setFactory`/`getFactory2`/`setFactory2`, `cloneInContext`,
    `createView` (factory dulu, lalu tag standar) dan `inflate` pure-Java
    (placeholder `FrameLayout`; XML nyata tetap lewat native
    `setContentView`), `AttributeSet`, `ViewParent`, `View`/`ViewGroup`
    (parent, `getContext`, `ViewTreeObserver` + listener, `OnTouchListener`,
    `addView` mengisi parent), `ViewStub`, `PopupWindow` (+
    `OnDismissListener`, `Transition` minimal), `ContextWrapper`/
    `MutableContextWrapper`, `android.content.pm` (`PackageManager`,
    `PackageInfo`, `ApplicationInfo`, `ActivityInfo`, `ResolveInfo`,
    `ComponentName`, `NameNotFoundException`, `Signature`, dll.),
    `LocaleList` + `Configuration` locale, dan perluasan `Activity`/`Context`
    (`getLayoutInflater`, `startActivityForResult`, `setResult`, permission
    check, `getFilesDir`/`getCacheDir`, no-op lifecycle tambahan).
  - `java.util`: `Collection`, `List`, `Set`, `Map` (+ `Entry`), `Iterator`,
    `ArrayList`, `LinkedList`, `HashMap`, `LinkedHashMap`, `HashSet`,
    `LinkedHashSet`, `WeakHashMap`, `ArrayDeque`, `Queue`, `Deque`,
    `Collections`, `Arrays`, `Objects`, `Random`, `Comparator`, `Enumeration`
    (belum ada `TreeMap`/`TreeSet`).
  - `java.util.concurrent.atomic`: `AtomicInteger`, `AtomicLong`,
    `AtomicBoolean`, `AtomicReference`, varian array dan field updater.
  - `java.util.concurrent`: subset `Executor`/`ExecutorService`/`Executors`
    (inline), `Future`, `Callable`, `TimeUnit`, `CountDownLatch`, `Semaphore`,
    `ConcurrentHashMap`, `CopyOnWriteArrayList`/`Set`, `ThreadFactory`.
  - `org.json`: `JSONObject`, `JSONArray`, `JSONException` (urutan sisip
    dipertahankan). `java.lang.ref` (`Reference`, `WeakReference`,
    `SoftReference`, `PhantomReference`, `ReferenceQueue`), `Enum`, `Package`.
  Stub method sebagian no-op dengan nilai wajar; lihat `framework/README.md`
  untuk cara rebuild.
- `src/bin/dexrun.rs` — `dexrun <file.dex> [more.dex...] <MainClass>`; semua
  file DEX di-parse dan digabung ke satu VM sehingga panggilan lintas file
  berjalan.
- `src/bin/apkrun.rs` — `apkrun <app.apk> [--click <viewId>]... [--text <viewId>]...
  [--tree] [--html <path>] [--list-components] [--json]`. Log aplikasi
  (`Log.i`), `--text`, dan `--tree` ke stdout; status/diagnostik ke stderr;
  argumen salah keluar dengan kode 2. `--json` mencetak ringkasan `{package,
  activity, components, clicks, texts}`. `--html <path>` menulis halaman HTML
  mandiri berisi pohon view saat ini (setelah lifecycle dan aksi klik), dengan
  `<title>` package — activity dan `<style>` inline; mencetak `html: <path>` ke
  stderr.
- `src/bin/apkinfo.rs` — ringkasan manifest APK (package, versi, SDK,
  komponen, dex).

## M4 — Layanan host, IPC in-memory, native lib, measure/layout

Gelombang M4 menambah empat lapisan di atas interpreter yang sudah ada:
jawaban layanan Android dari manifest APK nyata, inti IPC `Parcel`/`Binder`
in-memory, inspeksi `lib/<abi>/*.so` milik APK, dan pass pengukuran layout
heuristik. Tidak ada kode native yang dijalankan dan tidak ada layanan
platform nyata yang dihubungi.

### Layanan host: `PackageManager` / `ActivityManager` / `Display`

`AppSession` melampirkan manifest hasil parse APK ke VM
(`Vm::attach_manifest`, getter `Vm::manifest()`). Hook awal
`Vm::try_services_native` berjalan di `call_method` dan `invoke_dispatch`
sebelum method Java di-resolve; hook hanya aktif bila manifest ada, sehingga
run bare-DEX (`run_main`, mis. `framework_expand*`) tetap memakai perilaku
stub lama. Pencocokan memeriksa kelas deklarasi sekaligus receiver, dan
`WindowManager` dicocokkan lewat antarmuka (baik `invoke-interface` maupun
`WindowManagerImpl` langsung).

| Panggilan | Perilaku host |
| --- | --- |
| `PackageManager.getPackageInfo` / `getApplicationInfo` | field dari manifest: `packageName`, `versionCode`/`longVersionCode`, `versionName`, `minSdkVersion`, `targetSdkVersion`, `ApplicationInfo` (`name`, `nonLocalizedLabel`, `processName`, `dataDir` `/data/data/<pkg>`, `sourceDir`/`publicSourceDir` = path APK), plus array `activities`/`receivers`/`services`/`providers` (`name` penuh, `packageName`, `applicationInfo`, `exported`) |
| `PackageManager.getApplicationLabel` | label aplikasi dari manifest (fallback nama package); argumen null → NPE |
| `PackageManager.getLaunchIntentForPackage` | `Intent` action `MAIN`, kategori `LAUNCHER`, komponen `<pkg>/<launcher activity>`, flag `FLAG_ACTIVITY_NEW_TASK`; `null` untuk package lain atau tanpa launcher |
| `PackageManager.hasSystemFeature` | `true` hanya untuk `android.hardware.touchscreen`, selain itu `false` |
| `ActivityManager.isLowRamDevice` / `getMemoryInfo` | `false`; total 4 GiB, avail 2 GiB, threshold 256 MiB, `lowMemory` false |
| `ActivityManager.getRunningAppProcesses` / `getDeviceConfigurationInfo` | satu `RunningAppProcessInfo` foreground (pid 1, uid 10068, `pkgList` = `[package]`); GLES 3.2, touchscreen finger, keyboard none, navigation nonav |
| `WindowManager(Impl).getDefaultDisplay`, `Display.getMetrics`/`getRealMetrics`/`getWidth`/`getHeight`/`getSize`/`getRealSize` | `Display` baru; 1280x720, density 1.0, 160 dpi, `scaledDensity` 1.0 |
| package tak dikenal | `android.content.pm.PackageManager$NameNotFoundException` (pesan = nama package yang diminta) |

Default manifest bila atribut absen: `versionCode` 1, `versionName` "1.0",
`minSdkVersion` 1, `targetSdkVersion` = `minSdkVersion` (atau 1). Fixture
`tests/fixtures/m4_services.apk` (`scripts/build_m4_services_apk.py`) diuji
`tests/m4_services.rs` (5 test: metadata package, launch intent + fitur,
`NameNotFoundException`, ActivityManager, geometri Display).

### Inti IPC in-memory: `Parcel` / `Binder`

`android.os.Parcel` di stub framework memakai `byte[]` little-endian yang bisa
tumbuh dengan kursor `position` dan `dataSize` high-water mark (Java murni,
tanpa ByteBuffer). Cakupannya: primitif (`int`/`long`/`float`/`double`/
`boolean`/`byte`), string UTF-16 (`-1` = null, unicode round-trip),
`CharSequence`, array primitif/String dan `create*Array`, `StringList`,
typed list/array/object, `Parcelable` (resolusi `CREATOR` via
`Class.forName` + refleksi field statis, `createFromParcel`), `Bundle`
(`writeBundle`/`readBundle` iterasi `keySet()`), `writeValue`/`readValue`,
`writeList`/`writeMap`, `writeStrongBinder`/`writeStrongInterface`
(tabel identitas in-process), `writeInterfaceToken`/`enforceInterface`
(`SecurityException` pada token tidak cocok), `appendFrom`,
`unmarshall`/`marshall`, `writeNoException`/`readException`, serta
`obtain()`/`recycle()` (pool statis 8 slot). Bacaan lewat `dataSize` bersifat
lenient (nilai default stub, tidak melewati akhir) supaya fixture lama tetap
hijau; `setDataPosition` di-clamp ke `[0, dataSize]`.

`android.os.Binder` menyimpan `mOwner`/`mDescriptor` dari `attachInterface`;
`queryLocalInterface` mengembalikan owner bila descriptor cocok;
`transact` memundurkan `data` ke posisi 0 lalu memanggil `onTransact`
(overridable, default `false`); `pingBinder`/`isBinderAlive` true;
`linkToDeath`/`unlinkToDeath` menyimpan daftar penerima. `Parcelable.
ClassLoaderCreator` diperbaiki menjadi interface sungguhan dan
`RemoteException` mendapat konstruktor `(String, Throwable)`.

`tests/m4_parcel.rs` menjalankan `tests/fixtures/m4_parcel.dex`
(`tests/java_src/m4_parcel/M4Parcel.java`) terhadap stub dex dan membandingkan
output byte-per-byte dengan run JVM (primitif, string/unicode/null, array,
`Parcelable`, `Bundle`, pooling, `marshall`/`unmarshall`/`appendFrom`,
attach/query interface Binder, `transact` lewat proxy, transact mentah,
kode tak dikenal, round-trip strong binder, liveness).

### Native lib APK: daftar, inspeksi ELF, ekstraksi

`Apk` (`src/apk.rs`) mengenali entri `lib/<abi>/<name>.so` dan **tidak pernah
memuat atau menjalankan** kode native:

- `Apk::native_libs() -> Vec<(String, String)>` — daftar `(abi, path entri)`
  terurut untuk entri berbentuk persis `lib/<abi>/<name>.so`; entri direktori,
  path bertingkat, non-`.so`, nama tersembunyi, dan bait traversal
  (`lib/../evil.so`) dilewati.
- `Apk::native_lib_info(abi, name) -> Result<ElfInfo, String>` — baca entri
  dan validasi header ELF tanpa menulis disk.
- `Apk::extract_native_lib(abi, name, dest_dir) -> Result<PathBuf, String>` —
  validasi, baca entri, wajib magic `\x7fELF` + header parseable, buat
  `dest_dir` bila perlu, tulis `dest_dir/<name>`.
- `parse_elf_header(&[u8]) -> Result<ElfInfo, String>` — `ElfInfo { bits
  (32/64), little_endian, machine, arch }`; `arch` x86/mips/arm/x86_64/
  aarch64/riscv/unknown, endian dari `EI_DATA`.

Validasi path: `abi` dan `name` wajib satu segmen polos (tolak kosong, `.`,
`..`, `/`, `\`, `:`, NUL), nama wajib berakhiran `.so` dengan stem non-kosong;
kegagalan tidak membuat apa pun di disk. Fixture
`tests/fixtures/native_lib_demo.apk` (`scripts/build_native_lib_apk.py`)
berisi stub ELF aarch64/arm/x86_64 + entri non-ELF/bertingkat/bait;
`tests/m4_native_libs.rs` (9 test) mencakup daftar, `ElfInfo`, ekstraksi,
penolakan traversal/format, dan klasifikasi mesin ELF.

`System.loadLibrary(String)` dan `System.load(String)` tetap **no-op** di
`src/natives_java.rs`: tidak ada resolusi nama → entri APK, ekstraksi,
`JNI_OnLoad`, atau pemanggilan `native` method. Lihat bagian "Belum ada".

### Pass measure/layout View (`src/measure.rs`)

- `measure_tree(vm, root, width, height) -> Result<Rect, String>` — rect root
  selalu berukuran window yang diminta.
- `measure_nodes(vm, root, width, height) -> Result<LayoutResult, String>` —
  rect root plus semua view non-GONE pre-order sebagai `LayoutNodeInfo
  { class, id, left, top, width, height, depth }` (koordinat absolut dari
  root).

Heuristik per view: `LayoutParams` (`width`/`height`/margin/`weight`) plus
field fallback inflater; padding dari field atau getter `getPadding*`;
orientasi `getOrientation()` (0 horizontal, 1 vertikal; tanpa itu anak
ditumpuk di origin padding); anak via `getChildCount`/`getChildAt` dengan
GONE dilewati; ukuran teks intrinsik dari `getText()`/`getTextSize()` (≈0.6em
per karakter, tinggi baris 1.4em). Explicit menang; `MATCH_PARENT` ambil area
induk; `WRAP_CONTENT` pakai ukuran teks (leaf) atau tumpukan anak + padding
(kontainer, di-clamp); anak `weight` positif dibagi sisa ruang setelah anak
tetap; posisi memakai margin + padding induk. `tests/m4_measure.rs` (8 test)
mencakup `demo.apk`, `layout_demo.apk`, tumpuk horizontal/vertikal, margin/
padding, weight dua arah, GONE, dan root null.

### Hasil uji M4

`cargo test --no-fail-fast -j 1` (runtime): **236 lulus, 0 gagal, 1 diabaikan**
pada 82 biner uji (unit `lib` + 3 bin + 78 integrasi). Satu-satunya test
`#[ignore]` adalah probe divergensi yang sudah dikenal
`difftest::bug_exception_message` (pesan NPE menyebut slot register VM).

## Bukti jalan

```sh
cd runtime
cargo test
cargo run --bin dexrun -- tests/fixtures/hello41.dex LHello
cargo run --bin dexrun -- tests/fixtures/sum41.dex Sum
cargo run --bin dexrun -- tests/fixtures/lambda.dex LambdaDemo
cargo run --bin dexrun -- tests/fixtures/multidex_main.dex tests/fixtures/multidex_helper.dex LMain
cargo run --bin apkrun -- tests/fixtures/demo.apk --click 1002 --text 1001 --tree
cargo run --bin apkrun -- tests/fixtures/showcase.apk --click 2130837506 --tree --html out.html
cargo run --bin apkrun -- tests/fixtures/demo.apk --list-components --json
cargo run --bin apkrun -- tests/fixtures/m3.apk --click 2130837506 --tree
cargo test --test m3_apk --test android_state --test vm_interfaces --test natives_m3
cargo test --test m4_services --test m4_parcel --test m4_native_libs --test m4_measure
```

Fixture DEX ditulis dengan `javac --release 8` (kecuali `lambda.dex` yang
memakai rilis 17) + D8 build-tools 37
`-Dcom.android.tools.r8.dexContainerExperiment=true --min-api 37` (benar-benar
`dex\n041`); hasil yang diharapkan diambil dari run JVM program yang sama.

| Fixture | Menguji | Hasil |
| --- | --- | --- |
| `hello41.dex` | `System.out.println(String)` | `hello android 17` |
| `sum41.dex` | loop, `add-int/lit8`, `invoke-static`, `println(int)` | `55`, `5` |
| `strings.dex` | `<clinit>`, `StringBuilder.append` overload, native String | 9 baris sama dengan JVM |
| `exceptions.dex` | `throw`, catch `IllegalArgumentException`, `ArithmeticException` dari divide-by-zero, `getMessage` | `negative`, `10`, `divzero` |
| `inherit.dex` | virtual dispatch `Base b = new Sub()` | `2`, `2` |
| `concat.dex` | `invokedynamic` StringConcatFactory | `hello android 17 #3` |
| `lambda.dex` | `LambdaMetafactory`: lambda non-capturing/capturing, method ref, field/static ref | `sum=7`, `mul=12`, `capture=13`, `field=103`, `staticref=5` |
| `gc.dex` | dua array siklik + satu root statik | `done`; hanya 2 objek root tersisa |
| `gcstress.dex` | 500 ronde alokasi + siklus referensi | sama dengan JVM |
| `threads.dex` | `Thread.start`, `yield`, `join`, subclass `Thread` | `main 0`/`main 0`/`worker 1..3`/`done 3` |
| `sync.dex` | dua thread `synchronized` 50 iterasi | `100` |
| `waitnotify.dex` | `wait`/`notify`/`notifyAll` + `IllegalMonitorStateException` | sama dengan JVM |
| `multidex_main.dex` + `multidex_helper.dex` | pemanggilan lintas dua file DEX | `helper=42` |
| `arrays.dex` | array primitif/referensi/jagged, `fill-array-data`, `arraycopy` overlap, `Array.newInstance` persegi, `long[]` lebar | sama dengan JVM |
| `opcodes_extra.dex` | float/double, konversi, `switch` (`packed`/`sparse`), `fill-array-data` | sama dengan JVM |
| `java_extra.dex` | native `Integer`/`Long`/`Math`/`Character`/`String`/`StringBuilder` | sama dengan JVM |
| `natives_extra.dex` | `String.format`/`printf`, wrapper, `Math` tambahan | sama dengan JVM |
| `string_extra.dex` | native `String`/`Math`/`Character` tambahan | sama dengan JVM |
| `javautil.dex` (+ `STUB_DEX`) | `ArrayList`, `LinkedList`, `HashMap`, `Collections`, `Arrays` | sama dengan JVM |
| `reflect.dex` | `reflect.Array`, `getClass`, `getName`, `getComponentType` | sama dengan JVM |
| `unicode.dex` | operasi string UTF-16 (sebagian assertion masih `#[ignore]`) | sama dengan JVM |
| `vmfix.dex` | `<clinit>` saat akses field statis, urutan superclass, default field, `arraycopy` bounds, NPE/AIOOBE yang bisa di-catch | sama dengan JVM |
| `vmref.dex` | perbandingan referensi (`if-eq`/`if-ne`/zero-test), intern string literal (`"a" == "a"`, `new String` berbeda), panggilan host `call_method` + worker thread | sama dengan JVM |
| `framework_expand.dex` | atomic, `Set`/`HashSet`, `org.json`, `Bundle` bertipe, `Parcel`, `Rect`, `Drawable` | sama dengan JVM |
| `framework_expand2.dex` | `LayoutParams`, `TypedArray`, `Configuration`, `BaseBundle`, `Bitmap`, `SharedPreferences`, `ByteBuffer`, `File`, `Editable`, `Environment`, `AdapterView` | sama dengan JVM |
| `framework_expand3.dex` | `Application`, `Service`, `Dialog`, `AlertDialog`, `Window`, `BroadcastReceiver`/`IntentFilter`, `SystemClock`, `DisplayMetrics`, `ArrayAdapter`/`ListView`, `Parcelable` | sama dengan JVM |
| `framework_expand5.dex` | `LayoutInflater` factory/`createView`/`cloneInContext`, `ContextWrapper`/`MutableContextWrapper`, `ViewParent`/parenting, `ViewTreeObserver`, `ViewStub`, `PopupWindow`, method `Activity` baru | sama dengan JVM (87 baris) |
| `vminterfaces.dex` | `instanceof`/`checkcast` sadar-antarmuka, `ClassCastException`, default method antarmuka (termasuk pewarisan berlapis) | sama dengan JVM |
| `natives_m3.dex` | native `System` (`getProperty`/`getenv`/`lineSeparator`/`identityHashCode`), `Runtime`, `ClassLoader`, `Thread` | sama dengan JVM |
| `string_more.dex` | `String.indexOf(int,int)`/`lastIndexOf(int,int)`, `String.valueOf(char[])`, `StringBuilder` (`delete`, `setCharAt`, `substring`, `replace`, `appendCodePoint`) | sama dengan JVM (84 baris) |
| `reflection.dex` | `Class.forName`, `getDeclaredMethods/Fields/Constructors`, `getMethod`/`getField`, `Method.invoke`, `Field.get/set`, `Constructor.newInstance` | sama dengan JVM |
| `annotations.dex` | anotasi `RUNTIME` tidak dimodelkan: `getAnnotation` null, `isAnnotationPresent` false, array anotasi kosong | `present=false ann=null decl=0 all=0` |
| `android_surface.dex` | `BaseBundle` bertipe, `SparseArray`/`Pair`, `Paint`/`Canvas`/`Path`, `MotionEvent`, `ValueAnimator`, `Uri`, `Cursor`, `View` padding/post (84 baris) | sama dengan JVM |
| `m3.apk` | fixture end-to-end M3 (`scripts/build_m3_apk.py`): `resources.arsc` + layout AXML dengan `hint`, `findViewById`, `Bundle`/klik, refleksi, lambda, `Handler.post`, thread, try/catch, `String.format` | `Hello from res clicks=4 refl=2/Hello from res lambda=3:ok post=posted thread=42 catch=1` |
| `m4_services.apk` | fixture layanan host M4 (`scripts/build_m4_services_apk.py`): manifest `com.example.m4` (versi 7 / "1.2.3", SDK 24/37, label, 2 activity + service + receiver); `ServicesActivity` memanggil `PackageManager`/`ActivityManager`/`WindowManager`/`Display` dan log tag `M4` | field manifest, launch intent, `NameNotFoundException`, nilai host AM/Display |
| `m4_parcel.dex` | paritas JVM `Parcel`/`Binder` in-memory (`tests/java_src/m4_parcel/M4Parcel.java`) | output sama byte-per-byte dengan JVM |
| `native_lib_demo.apk` | `scripts/build_native_lib_apk.py`: stub ELF aarch64/arm/x86_64 + entri non-ELF, `README.txt`, nested, direktori, bait `lib/../evil.so`; `native_libs()` mengembalikan 4 `.so` sah | sesuai `tests/m4_native_libs.rs` |
| `state_demo.apk` | `SavedState` lintas-VM: `save_state` (int/string/bool/long + `Bundle` bersarang) lalu `launch_with_state` di `Vm` baru; `None` = cold start | teks label, nested bundle, dan counter pulih |
| `demo.apk` | manifest AXML, lifecycle Activity, TextView/Button/LinearLayout, Toast, `Log.i`, klik listener, `findViewById` | log lifecycle + `clicked 1`, `clicked 2` |
| `layout_demo.apk` | APK dengan `resources.arsc` + layout AXML (`scripts/build_layout_fixture.py`); `setContentView(int)`, `Resources.getString` dari arsc, klik mengubah teks | `Layout Hello`, `clicked 1`, `clicked 2` |
| `showcase.apk` | fixture end-to-end (`scripts/build_showcase_apk.py`): JSON, `String.format`, `Math`, `switch`, long, refleksi, saved state, klik | label awal `ready clicks=0 ...` lalu `click N total=T {...}` |
| `edge_throw.apk`, `edge_nolauncher.apk`, `edge_multidex.apk`, `edge_state.apk` | error `onCreate`, tanpa launcher, `classes2.dex`, saved state | sesuai test `android_edge`/`android_host_fix` |
| `manifest_edge_*.apk`, `bad_axml_*.apk` | manifest edge (alias, multi-activity, unicode, tanpa uses-sdk) dan AXML rusak selalu `Err` | sesuai test |

Test suite (`tests/`):

| File | Cakupan |
| --- | --- |
| `hello.rs`, `features.rs`, `dexrun_cli.rs` | fixture DEX di atas; CLI multi-file dan error argumen |
| `arrays.rs`, `opcodes_extra.rs`, `unicode.rs`, `vm_correctness.rs`, `vm_ref_compare.rs`, `gcstress.rs`, `waitnotify.rs`, `lambda.rs` | semantik VM vs JVM, array persegi, perbandingan referensi + intern, penjadwalan thread host, GC, wait/notify, LambdaMetafactory |
| `natives_java.rs`, `natives_extra.rs`, `string_extra.rs`, `string_more.rs`, `natives_m3.rs`, `javautil.rs`, `reflect_array.rs` | native `java.*` tambahan, formatter, String/Math/Character, `String`/`StringBuilder` tambahan, `System`/`Runtime`/`ClassLoader`, koleksi stub, refleksi array |
| `reflection_methods.rs`, `reflection_annotations.rs` | `Class.forName`/`get*`/`getDeclared*`/`newInstance`, `Method.invoke`, `Field.get/set`, `Constructor.newInstance`; anotasi no-op (`null`/`false`/array kosong) |
| `vm_interfaces.rs` | `instanceof`/`checkcast` sadar-antarmuka (langsung/transitif/array), `ClassCastException`, default method antarmuka berlapis |
| `framework_expand.rs`, `framework_expand2.rs`, `framework_expand3.rs`, `framework_expand5.rs` | atomics/Set/org.json/Bundle/Parcel; LayoutParams/TypedArray/Bitmap/SharedPreferences/ByteBuffer/File; Application/Service/Dialog/AlertDialog/ListView/DisplayMetrics; `LayoutInflater` factory, `ContextWrapper`, `ViewStub`, `PopupWindow`, `ViewTreeObserver`, method `Activity` baru |
| `android_surface.rs` | `BaseBundle` bertipe, `SparseArray`/`Pair`, `Paint`/`Canvas`/`Path`, `MotionEvent`, `ValueAnimator`, `Uri`, `Cursor`, `View` tambahan |
| `android.rs`, `android_edge.rs`, `android_host_fix.rs`, `android_state.rs` | `AppSession`: lifecycle, error `onCreate`, tanpa launcher, multi-dex, `savedInstanceState` null/round-trip via `save_state`/`launch_with_state`, rooting lintas GC, pause/destroy idempoten, `SavedState` lintas dua `Vm` + cold start `None` |
| `m3_apk.rs` | fixture APK M3 end-to-end: `resources.arsc`/layout AXML, `hint`, klik, refleksi, lambda, `Handler.post`, thread, try/catch |
| `m4_services.rs` | fixture `m4_services.apk` end-to-end: metadata `PackageManager`/`ApplicationInfo`/komponen, launch intent + `hasSystemFeature`, `NameNotFoundException`, `ActivityManager`, geometri `Display` (5 test) |
| `m4_parcel.rs` | `m4_parcel.dex` vs JVM: primitif/string/array/`Parcelable`/`Bundle`/pooling/`marshall`/`unmarshall`, `Binder` attach/`transact`/strong binder |
| `m4_native_libs.rs` | `native_libs`/`native_lib_info`/`extract_native_lib`/`parse_elf_header`, validasi path/traversal dan penolakan non-ELF (9 test) |
| `m4_measure.rs` | measure/layout heuristik `demo.apk` + `layout_demo.apk`: tumpuk vertikal/horizontal, margin/padding, weight, GONE, root null (8 test) |
| `android_layout.rs`, `android_layout_interact.rs`, `android_resources.rs`, `inflater_refs.rs`, `inflater_attrs.rs`, `showcase_apk.rs` | `setContentView(int)` + inflate layout resource, klik mengubah teks/pohon/log, `Resources.getString`/`Context.getString` dari `resources.arsc` + `NotFoundException`, resolusi atribut `Ref` (text/padding/textColor/background), atribut `hint`/`checked`/`gravity`/layout params, fixture showcase end-to-end |
| `apkrun_cli.rs` | default run, `--click`, `--text`, `--tree`, `--html` (halaman mandiri, klik tercermin, argumen hilang), `--list-components`, `--json`, flag salah (exit 2) |
| `apk_manifest_edge.rs`, `apk_axml_robust.rs` | manifest edge (`activity-alias`, multi-activity, nama relatif/absolut, `exported`, label unicode, tanpa `uses-sdk`) dan AXML rusak/terpotong/korup acak selalu `Err`, bukan panic |
| `resources.rs`, `resources_m3.rs`, `layout_xml.rs`, `inflater.rs`, `render.rs`, `render_m3.rs` | parser `resources.arsc` sintetis + APK nyata bila ada, nama tipe/entri, bag/array, `raw`/`dimension_raw`/`float_raw`, preferensi konfigurasi default; parser layout AXML sintetis; inflater stub (id, text, visibility, enum, fallback widget); render teks/HTML dengan anotasi `hint`/`checked`/`invisible`/`horizontal`/`0 children` |
| `apk_assets.rs` | `Apk::assets`/`read_asset`/`has_entry`: normalisasi path, entri direktori dan non-aset diabaikan, tolak path absolut/`..`/NUL, aset stored/deflated/biner |
| `dex_container.rs`, `platform_dex.rs` | container platform M0 (`out/image17/system/framework/classes.dex`) bila ada: 9 logical DEX, 66.776 class, `Landroid/app/Activity;` ditemukan, code item setiap entri terbaca |
| `deviceinfo_smoke.rs` | APK nyata DeviceInfo (`C:\Users\rusel\.capy\work\di_test.apk`, dilewati bila tidak ada): launch berhenti pada symbol platform yang hilang, bukan fault VM, dan tidak regresi ke milestone blocker lama |

`cargo test --lib` (unit test di `dex.rs`/`apk.rs`) lulus 3/3. Suite penuh
M4 `cargo test --no-fail-fast -j 1`: **236 lulus, 0 gagal, 1 diabaikan**
(82 biner uji).

`apkinfo` diuji pada APK nyata DeviceInfo Android: package
`com.ytheekshana.deviceinfo`, 67 komponen, launchable `SplashActivity`; dan
pada manifest AXML sintetis (package, versi, SDK, label, activity MAIN+LAUNCHER).

## Belum ada

- APK nyata DeviceInfo (`com.ytheekshana.deviceinfo`) belum bisa launch penuh;
  startup komponen sudah melewati tembok `WeakHashMap`/atomics, `BaseBundle`,
  refleksi, regex/`String.split`, dan `LayoutInflater.inflate` routing
  (`notes/deviceinfo-phase9.md`), lalu berhenti pada payload: APK tidak punya
  entri `res/` sehingga inflate layout AppCompat tidak bisa membaca file XML
  layout-nya. Tidak ada UI nyata untuk APK ini sampai APK dengan payload `res/`
  tersedia. Cakupan stub M3 final (`notes/m3-coverage.md`): 0 kelas framework
  hilang, 109 method framework hilang (kebanyakan konflik descriptor
  signature, mis. tipe return `TextView.getText`).
- **Eksekusi native/JNI belum ada**: `Apk::native_libs`/`native_lib_info`/
  `extract_native_lib` hanya mendaftar, mem-parse header ELF, dan mengekstrak
  `.so`. `System.loadLibrary`/`System.load` tetap no-op — tidak ada `dlopen`,
  `JNI_OnLoad`, `JNIEnv`, `RegisterNatives`, atau resolusi method `native`,
  sehingga `.so` di APK adalah data inert.
- **Layanan platform Binder/AMS nyata belum ada**: `Parcel`/`Binder` hanya
  inti IPC in-memory dalam proses (tabel identitas lokal, `transact` →
  `onTransact`), tanpa driver binder, `ServiceManager`, atau
  `system_server`. `ActivityManager`/`WindowManager`/`Display` menjawab dari
  manifest APK + nilai host tetap (1280x720), `Context.getSystemService` tetap
  stub, dan `PackageManager` hanya melaporkan package aplikasi sendiri.
- **Window/GPU/surface nyata belum ada**: view hanya objek stub, render
  headless (teks/HTML), measure/layout hanya heuristik tanpa
  `onMeasure`/`onLayout` sungguhan, tanpa drawing Canvas/GPU, input event
  sistem, atau compositor. `SystemClock` mengembalikan `0`, `java.io.File`
  tidak menyentuh disk, `SharedPreferences` hanya in-memory.
- Refleksi mencakup `Class.forName`, `getMethod`/`getField`/`getDeclared*`,
  `Method`/`Field`/`Constructor`, tetapi metadata anotasi tidak dimodelkan
  (`getAnnotation` selalu `null`). Regex adalah subset backtracking
  (`java.util.regex.Pattern`/`Matcher` + `String.matches`/`replaceAll`/
  `replaceFirst`/`split`, lihat `notes/regex-lite.md`), bukan engine JDK
  penuh. `instanceof`/`checkcast` sudah sadar-antarmuka dan default method
  antarmuka sudah ter-resolve.
- `invoke-polymorphic` (0xfa/0xfb), `const-method-handle` (0xfe), dan
  `const-method-type` (0xff) belum diimplementasikan.
- `java.util.TreeSet` belum ada (`TreeMap`/`LinkedHashMap` sudah ada sebagai
  stub); `java.util.concurrent` sebagian besar stub inline (tanpa executor
  thread nyata).
- Entri resource bag/complex kini diparse (`bag_ids`/`array`/`string_array`/
  `int_array`, nama tipe dan entri), tetapi variasi konfigurasi
  (landscape/dpi/locale) belum dipilih berdasarkan konfigurasi perangkat:
  konfigurasi default diutamakan, selain itu urutan file.
