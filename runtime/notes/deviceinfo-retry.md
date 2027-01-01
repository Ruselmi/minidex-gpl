# DeviceInfo APK re-triage after M2 fixes

Re-run: 2026-12-31 ~17:20 UTC against the shared worktree (no code or fixture
edits made here). APK: `C:\Users\rusel\.capy\work\di_test.apk`
(`com.ytheekshana.deviceinfo` 3.3.5.0, DEX 035, 6 759 classes, 856 677
instructions, 0 `res/` entries, 0 `lib/` entries).

## Current exact failure

```
$ cd runtime
$ cargo run --bin apkrun -- 'C:\Users\rusel\.capy\work\di_test.apk'
launch failed: unresolved method: Ljava/util/concurrent/atomic/AtomicReference;-><init>()V
error: process didn't exit successfully: `...\apkrun.exe ...` (exit code: 1)
```

This is byte-for-byte the same message as "run 2" in
`notes/deviceinfo-blockers.md`: the first missing symbol reached from
`SplashActivity` is still the `AtomicReference` constructor. Nothing in the
runtime's `java.*` library layer changed that.

### Test baseline

`cargo test` (whole workspace, debug):

- all test binaries green: **0 failed**, **4 ignored**
- ignored tests are the four known VM-bug tests in `tests/unicode.rs`
  (`String.equals(null)`, `String.indexOf` UTF-16 index, `const-wide` literal
  corruption x2; see `notes/unicode-bugs.md`).

## Previous blockers — status now

Sources compared: `notes/deviceinfo-blockers.md` (22:39) and
`notes/dex-coverage.md` (22:37) versus the current `src/vm.rs`,
`src/natives_java.rs`, `framework/src*/`, and a fresh
`scripts/dex_coverage.py` run.

| Previous blocker | Status | Evidence |
| --- | --- | --- |
| P0 `java.util.concurrent.atomic.AtomicReference` (+ rest of `java.util.concurrent.*`) | **Still blocking** — unchanged | current `apkrun` output; `framework/src/java/util/` has only 9 files (no `concurrent/`, no `HashSet`/`Set`/`Map$Entry`); `natives_java.rs` dispatches no `java/util/concurrent/*` class |
| P1 `android.*` framework stubs (26 classes) | **Unchanged** | `framework/src` still has 26 `android/*` files; `android_stubs.dex` has 45 class defs; 935 referenced platform classes remain unimplemented |
| P2 opcodes `invoke-polymorphic` (0xfa/0xfb) and `const-method-handle`/`const-method-type` (0xfe/0xff) | **Moot for this APK** — cannot reproduce the claimed 37+50 and 54+629 sites: the APK contains **0** instructions with opcode 0xfa/0xfb/0xfe/0xff (counted over all 856 677 instructions) and `dump.txt` has 0 occurrences of those mnemonics. `vm.rs` still has no arms for them, but this dex never executes them | script count below + zip scan below |
| P2 other opcodes: `fill-array-data` (0x26), `packed-switch`/`sparse-switch` (0x2b/0x2c), `cmp-long`/`cmpl-*`/`cmpg-*` (0x2d..0x31), float/double 2addr (0xc6..0xcf) | **Resolved** — all 18 opcodes from the old table now have `vm.rs` arms: 0x26 at `vm.rs:1196`, 0x2b/0x2c at `vm.rs:1264`, 0x2d..=0x31 at `vm.rs:1305`, 0xc6..0xcf fall through `0xb0..=0xcf` at `vm.rs:1542` to `typed_binop` (`vm.rs:2568`, float/double 2addr branches). **0 static opcode gaps remain for this APK** | `grep -n` on `src/vm.rs`; fresh coverage run |
| `java.util` collections | **Partially resolved** — `ArrayList`, `LinkedList`, `HashMap`, `Collections`, `Arrays`, `Collection`, `List`, `Iterator`, `Map` are now pure-Java stubs in `framework/src/java/util/` (see `notes/javautil.md`). Still missing: `HashSet`, `Set`, `Map$Entry`, `LinkedHashMap`, `ArrayDeque`, `ConcurrentHashMap`, `CopyOnWriteArrayList` | `find framework/src -name '*.java'`; missing-class scan |
| Reflection | **Partially resolved** — `java.lang.reflect.Array.newInstance/newInstance(Class,int)/getLength`, `Object.getClass`, `Class.getName/getSimpleName/isArray/isPrimitive/getComponentType` exist (`notes/reflect.md`). Still missing: `Class.forName`, `Class.getMethod/getField/getDeclared*`, `Method`/`Field`/`Constructor` (e.g. `java/lang/reflect/Method` is referenced 233 times) | `grep -nE 'forName|getDeclared|Method;->' src/natives_java.rs` → empty |
| P3 resources: `resources.arsc` present, 0 `res/` entries | **Unchanged** — zip still has 0 `res/` entries (only root `activity_main.txt`, `tabdashboard.txt`, `tabmemory.txt`, `res.txt`, `dump.txt`); `res.rs::layout_path` still returns `res/layout/<name>` paths and nothing reads the text dumps | zip scan below |
| P4 native libs/JNI | **Still non-blocking** — 0 `lib/` entries | zip scan below |
| Extra (new) `java.util`/`java.lang` gap numbers | `java.util.HashSet` 983 refs, `java.util.Map$Entry` 638, `java.util.Set` 635, `java.nio.ByteBuffer` 752, `java.io.File` 686, `sun.misc.Unsafe` 710, `java.lang.Enum` 290, `java.lang.CharSequence` 227, `java.lang.ref.WeakReference` 233 | scan below |

Note: `scripts/dex_coverage.py`'s `HANDLED_OPCODES` set (`scripts/dex_coverage.py:144-155`)
still mirrors the *old* `vm.rs` and therefore prints the 18 opcodes above as
`[NOT HANDLED]` — that table is stale, not the VM.

## Quantified remaining gaps (current framework)

Reference scan of `classes.dex` against defined classes, the 45-class
`framework/android_stubs.dex`, and the classes special-cased in
`natives_java.rs`/`android.rs`/`vm.rs` (so `StringBuilder`, `Object`, `String`,
`Integer`, `Boolean`, `Math`, `Long`, boxed types, `Class`, `System`, exception
names, `Log`, `Bundle`, `Thread`, etc. are counted as covered):

- **935 platform classes referenced but unimplemented** (44 721 references).
  Top packages: `android/view` 115, `java/util` 105, `android/graphics` 87,
  `android/content` 62, `android/media` 52, `android/widget` 51, `android/os` 45,
  `android/app` 40, `java/lang` 39, `java/io` 36, `android/text` 33.

Top non-native, non-stub classes by reference count:

| refs | class |
| ---: | --- |
| 2 741 | `android/os/Parcel` |
| 1 370 | `org/json/JSONObject` |
| 1 356 | `android/content/res/TypedArray` |
| 1 293 | `android/graphics/Rect` |
| 983 | `java/util/HashSet` |
| 933 | `android/os/BaseBundle` |
| 845 | `android/graphics/drawable/Drawable` |
| 826 | `android/database/Cursor` |
| 752 | `java/nio/ByteBuffer` |
| 710 | `sun/misc/Unsafe` |
| 686 | `java/io/File` |
| 638 | `java/util/Map$Entry` |
| 635 | `java/util/Set` |
| 611 | `android/graphics/Paint` |
| 519 | `android/graphics/RectF` |
| 502 | `android/graphics/Canvas` |
| 441 | `android/util/SparseIntArray` |
| 429 | `android/view/MotionEvent` |
| 417 | `java/util/concurrent/atomic/AtomicReference` |
| 415 | `android/view/ViewGroup$MarginLayoutParams` |
| 415 | `android/util/JsonReader` |
| 404 | `java/security/GeneralSecurityException` |
| 385 | `android/util/SparseArray` |
| 371 | `android/net/Uri` |
| 346 | `android/content/SharedPreferences` |
| 298 | `android/util/Pair` |
| 293 | `java/util/concurrent/atomic/AtomicReferenceFieldUpdater` |
| 290 | `java/lang/Enum` |
| 283 | `java/io/IOException` |
| 277 | `java/util/concurrent/Executor` |
| 274 | `java/io/InputStream` |
| 266 | `android/database/sqlite/SQLiteDatabase` |
| 257 | `android/os/IBinder` |
| 246 | `android/os/SystemClock` |
| 245 | `java/util/ArrayDeque` |
| 239 | `android/animation/ValueAnimator` |
| 238 | `java/util/LinkedHashMap` |
| 235 | `java/lang/ref/Reference`, 233 `java/lang/ref/WeakReference`, 233 `java/lang/reflect/Method` |
| 232 | `java/io/PrintWriter` |
| 227 | `java/lang/CharSequence` |
| 219 | `java/util/concurrent/ConcurrentHashMap` |
| 182 | `java/util/concurrent/CopyOnWriteArrayList` |
| 180 | `java/util/concurrent/atomic/AtomicBoolean` |
| 178 | `java/util/concurrent/TimeUnit` |

## Next top 5 blockers to launch this real APK

1. **`java.util.concurrent` / `java.util.concurrent.atomic` stubs** (current
   wall). Start with `AtomicReference` (`<init>()`, `<init>(Object)`, `get`,
   `set`, `getAndSet`, `compareAndSet`, `lazySet`), then `AtomicBoolean`,
   `AtomicInteger`, `AtomicLong`, `AtomicReferenceFieldUpdater`,
   `ConcurrentHashMap`, `CopyOnWriteArrayList`, `Executor`/`ExecutorService`,
   `TimeUnit`. Pure-Java stubs in `framework/src/java/util/concurrent/**` are
   enough for the atomic classes; `sun.misc.Unsafe` (710 refs) may need a
   minimal native or stub backing if library code calls `Unsafe.compareAndSwap*`.
2. **Rest of the `java.util`/`java.io`/`java.lang` library surface**:
   `HashSet`/`Set`/`Map$Entry` (and `HashMap.keySet()`/`entrySet()` — the
   current `HashMap` stub only exposes a non-standard `keyIterator`, which
   real AndroidX/Play code will not call), `LinkedHashMap`, `ArrayDeque`,
   `java.lang.Enum`, `CharSequence`, `java.lang.ref.WeakReference`/`Reference`,
   `java.io.File`/`InputStream`/`IOException`/`PrintWriter`,
   `java.nio.ByteBuffer`.
3. **Android framework stubs reached on the startup path**: `android.os.Parcel`,
   `BaseBundle` (Bundle superclass), `android.content.res.TypedArray`,
   `android.graphics.Rect`/`RectF`/`Paint`/`Canvas`/`drawable.Drawable`,
   `android.util.SparseArray`/`SparseIntArray`/`Pair`/`JsonReader`,
   `android.view.MotionEvent` and `ViewGroup$MarginLayoutParams` /
   `LinearLayout$LayoutParams`, `android.animation.ValueAnimator`,
   `android.net.Uri`, `android.content.SharedPreferences`,
   `android.database.Cursor`, `android.os.SystemClock`, plus
   `org.json.JSONObject`/`JSONArray` (1 370 / 203 refs). 935 classes are
   missing in total; walk them by what the launch path asks for next.
4. **Reflection beyond `Array`**: `Class.forName`, `Class.getMethod`/`getField`/
   `getDeclared*`/`newInstance`, `java.lang.reflect.Method.invoke`,
   `Field.get/set`, `Constructor.newInstance`. AndroidX/Play/Room/WorkManager
   and the app's own JSON/settings code call these; the current natives only
   cover `Array.newInstance`/`getLength` and `Class` name/predicate methods.
5. **Resource payload for layout inflation**: `resources.arsc` is present but
   the APK has 0 `res/` entries; `setContentView(R.layout.activity_main)` /
   `LayoutInflater.inflate` will look for `res/layout/activity_main.xml` etc.
   and fail. Either teach the inflater/resource layer to read the aapt2 text
   dumps at the zip root (`activity_main.txt`, `tabdashboard.txt`,
   `tabmemory.txt`) or repackage the APK with real `res/` entries so the
   splash/main UI can be built.

(Opcode coverage is no longer on the list: every opcode present in this dex is
implemented, and 0xfa/0xfb/0xfe/0xff do not occur in it.)

## Evidence commands and outputs

Fresh opcode count for the APK (via `scripts/dex_coverage.py` internals):

```
$ python - <<'EOF'
import sys; sys.path.insert(0, 'scripts')
import dex_coverage as dc
r = dc.analyze(r'C:/Users/rusel/.capy/work/di_test.apk')
cov = r['cov']
for c in sorted(cov.opcodes):
    if c >= 0xfa or c in (0x26,0x2b,0x2c,0x2d,0x2e,0x2f,0x30,0x31) or 0xc6 <= c <= 0xcf:
        print(hex(c), cov.opcodes[c])
print('total', sum(cov.opcodes.values()))
print('payloads', dict(cov.payloads))
EOF
0x26 510
0x2b 1442
0x2c 107
0x2d 572
0x2e 216
0x2f 130
0x30 101
0x31 1706
0xc6 568
0xc7 283
0xc8 718
0xc9 452
0xca 11
0xcb 157
0xcc 87
0xcd 328
0xce 192
0xcf 6
total 856677
payloads {'fill-array-data-payload': 510, 'packed-switch-payload': 1442, 'sparse-switch-payload': 107}
```

No 0xfa/0xfb/0xfe/0xff lines printed; an independent scan of the APK's
`dump.txt` found 0 occurrences of `invoke-polymorphic`,
`const-method-handle`, `const-method-type`.

Current `vm.rs` arms confirming the previous opcode gaps are closed:

```
1196: 0x26 =>            # fill-array-data
1264: 0x2b | 0x2c =>     # packed/sparse-switch
1305: 0x2d..=0x31 =>     # cmpl/cmpg float/double, cmp-long
1542: 0xb0..=0xcf =>     # int/long/float/double 2addr via typed_binop
2568: fn typed_binop(op: u8, a: &Value, b: &Value)  # 0xb0..0xcf, float k-22, double k-27
```

Stub framework inventory (current):

```
$ find framework/src -name '*.java' | wc -l
35          # 26 android/* + 9 java/util/*
$ python -c "import sys; sys.path.insert(0,'scripts'); import dex_coverage as dc; d=dc.Dex(open('framework/android_stubs.dex','rb').read()); print(d.class_defs_size)"
45
```

Missing-class scan (defined = classes in `classes.dex`; covered = defined ∪
stub dex ∪ class descriptors special-cased in `natives_java.rs`/`android.rs`/
`vm.rs`; array descriptors excluded):

```
$ python /tmp-style scan using scripts/dex_coverage.py (shown above in this note)
truly unimplemented classes: 935   refs: 44721
top packages: android/view 115, java/util 105, android/graphics 87,
android/content 62, android/media 52, android/widget 51, android/os 45,
android/app 40, java/lang 39, java/io 36, android/text 33
```

Zip payload check:

```
$ python -c "import zipfile; z=zipfile.ZipFile(r'C:/Users/rusel/.capy/work/di_test.apk'); print('res', len([n for n in z.namelist() if n.startswith('res/')]), 'lib', len([n for n in z.namelist() if n.startswith('lib/')]), [n for n in z.namelist() if n.endswith('.txt')])"
res 0 lib 0 ['activity_main.txt', 'dump.txt', 'res.txt', 'tabdashboard.txt', 'tabmemory.txt']
```

Rerun commands used:

```
cd /c/Users/rusel/.capy/worktrees/jam_01MB66KJFEB717EZP9TQ7CG9EN/minidex-gpl/runtime
cargo run --bin apkrun -- 'C:\Users\rusel\.capy\work\di_test.apk'
cargo test
python scripts/dex_coverage.py C:/Users/rusel/.capy/work/di_test.apk --top 30
```
