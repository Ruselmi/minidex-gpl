# DeviceInfo APK launch chase (2026-12-31 / 2027-01-01)

Target: `C:\Users\rusel\.capy\work\di_test.apk` (`com.ytheekshana.deviceinfo`
3.3.5.0, launcher `SplashActivity`), run with
`cargo run --quiet --bin apkrun -- 'C:\Users\rusel\.capy\work\di_test.apk'`
with MSYS path `/c/Users/rusel/.capy/worktrees/jam_01MB66KJFEB717EZP9TQ7CG9EN/minidex-gpl/runtime`.

Session start failure: `unresolved method: Ljava/util/WeakHashMap;-><init>()V`.
Session end failure: `unresolved method: Landroid/os/Bundle;->getBundle(Ljava/lang/String;)Landroid/os/Bundle;`
(the launch now runs ~55 s of interpreter time before failing, vs. instant
failure at the WeakHashMap constructor when the session began).

## How the stubs are rebuilt

`framework/src/**` (pure Java) → `javac --release 8` → `jar` →
`d8.jar --min-api 37` → `framework/android_stubs.dex`, which `src/android.rs`
embeds via `include_bytes!`. The full command lives in `framework/README.md`.
The scratch helper used this session was
`~/.capy/work/di_chase/build_stubs.sh` (throws away `out_stubs`, compiles all
`framework/src/**/*.java`, rebuilds jar + dex in ~5 s).

## Added this session

### `framework/src/java/util/**` (pure-Java stubs)

- `WeakHashMap`, `LinkedHashMap`, `LinkedHashSet` (extend the existing `HashMap`/`HashSet`)
- `ArrayDeque` + `Queue`/`Deque`, `Enumeration`, `NoSuchElementException`,
  `ConcurrentModificationException`
- `AbstractCollection`, `AbstractList`, `AbstractSet`, `AbstractMap` (+ `SimpleEntry`)
- `Objects`, `Comparator`, `Random`, `UUID`, `Date`, `Locale`, `StringTokenizer`
- `Collections` expanded: `synchronized*/unmodifiable*/checked*` wrappers (identity),
  `singleton*`, `empty*`, `sort`, `binarySearch`, `min/max`, `reverse`, `swap`,
  `fill`, `copy`, `nCopies`, `rotate`, `frequency`, `replaceAll`, `enumeration`,
  `newSetFromMap`, `asLifoQueue`, `reverseOrder`
- `Arrays` expanded: `asList`, all primitive/reference `copyOf`/`copyOfRange`,
  `equals`, `hashCode`, `sort(T[], Comparator)`, `binarySearch`, `fill` overloads
- `HashMap`/`HashSet`/`ArrayList`/`LinkedList`/`Iterator`: added `Iterator.remove()`
  (interface now declares it, every stub iterator implements it), `ArrayList.containsAll/
  removeAll/retainAll/lastIndexOf/toArray(T[])/ensureCapacity`, `LinkedList` now
  implements `Deque<E>` (addFirst/addLast/poll*/peek*/push/pop)

### `framework/src/java/util/concurrent/**`

- `ConcurrentHashMap` + `ConcurrentMap`, `CopyOnWriteArrayList`,
  `CopyOnWriteArraySet`, `Executor`, `ExecutorService`, `Executors`,
  `ScheduledExecutorService`, `ScheduledFuture`, `Delayed`, `Future`,
  `Callable`, `TimeUnit` (plain class, no `java.lang.Enum` dependency),
  `ExecutionException`, `TimeoutException`, `RejectedExecutionException`,
  `ThreadFactory`, `CountDownLatch`, `Semaphore`
- `atomic/`: `AtomicLong`, `AtomicReferenceArray`, `AtomicIntegerArray`,
  `AtomicReferenceFieldUpdater`, `AtomicIntegerFieldUpdater`,
  `AtomicLongFieldUpdater` (no-op updaters from `newUpdater`)

### Other `java.*`

- `java/lang/Enum` (enables every APK enum: `<init>(String,int)`), `Package`
- `java/lang/ref/{Reference,WeakReference,SoftReference,PhantomReference,ReferenceQueue}`
- `java/io/{IOException,FileNotFoundException,EOFException,UnsupportedEncodingException,
  InputStream,OutputStream,ByteArrayInputStream,ByteArrayOutputStream,Writer,Reader,
  StringWriter,StringReader,PrintWriter,BufferedOutputStream,BufferedInputStream stub-free,
  FileInputStream,FileOutputStream,OutputStreamWriter,InputStreamReader,BufferedReader}`
- `java/nio/charset/{Charset,StandardCharsets}`
- `java/text/{DateFormat,SimpleDateFormat,ParseException}` (basic token formatter,
  parse returns epoch 0)
- `java/security/{GeneralSecurityException,NoSuchAlgorithmException,MessageDigest}`
  (MessageDigest is a deterministic toy digest, not SHA-256)

### `framework/src/android/os/**`

- `Looper.getThread()`, `Looper.setMessageLogging(Object)`
- `Message` (obtain/what/arg1/arg2/obj/getData/setData…), `Handler` expanded
  (sendMessage/obtainMessage/handleMessage/postAtTime/removeCallbacks…)

### `src/vm.rs` native hooks (new `Vm::try_native_class` + `Throwable` extensions)

- `Class`: `getCanonicalName`, `getTypeName`, `toString`, `getSuperclass`,
  `getInterfaces`, `getDeclaredFields/Methods/Constructors` (+ non-declared forms,
  empty arrays), `getClassLoader` (null), `isInterface/isEnum/isAnnotation` (false),
  `getEnumConstants` (null), `forName(String)`, `getPackage` (builds a
  `java/lang/Package` object with field `name` under the full field key),
  `getResourceAsStream`/`getResource` (null), `isAssignableFrom`, `isInstance`,
  `cast`, `getModifiers`, `getDeclaringClass`/`getEnclosingClass` (null)
- `Throwable`: `(String, Throwable)` / `(Throwable)` constructors, `getCause`,
  `initCause`, `getStackTrace` (empty `StackTraceElement[]`), `getSuppressed`,
  `printStackTrace`/`addSuppressed`/`setStackTrace` (no-ops), `fillInStackTrace`,
  `toString`
- helper `descriptor_to_canonical` for descriptor → Java name

Not touched: `src/natives_java.rs` (owned by another agent), `Cargo.toml`,
other agents' files.

## Progress log (each line = one rebuild + apkrun round)

1. `Ljava/util/WeakHashMap;-><init>()V`
2. `Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V`
3. `Ljava/lang/ref/WeakReference;-><init>(Ljava/lang/Object;)V`
4. `Ljava/util/concurrent/CopyOnWriteArraySet;-><init>()V`
5. `Ljava/util/AbstractList;-><init>()V`
6. `Ljava/util/concurrent/Executors;->newFixedThreadPool(ILjava/util/concurrent/ThreadFactory;)Ljava/util/concurrent/ExecutorService;`
7. `Landroid/os/Looper;->getThread()Ljava/lang/Thread;`
8. `Ljava/lang/Class;->getCanonicalName()Ljava/lang/String;`
9. `Ljava/lang/Class;->getPackage()Ljava/lang/Package;` (also fixed the
   `Package.name` field key — instance fields are keyed `Lpkg;->name:Ltype;`)
10. `Ljava/lang/Throwable;->getStackTrace()[Ljava/lang/StackTraceElement;`
11. `Ljava/util/Arrays;->copyOfRange([Ljava/lang/Object;II)[Ljava/lang/Object;`
12. (first *uncaught exception* rather than unresolved method)
    `Ljava/lang/NullPointerException;: fullPackage must not be null` from
    `Class.getPackage().getName()` in `androidx.lifecycle.y.b(Class)`
13. `Ljava/lang/Class;->isAssignableFrom(Ljava/lang/Class;)Z`
14. `Ljava/util/Collections;->synchronizedMap(Ljava/util/Map;)Ljava/util/Map;`
15. `Ljava/util/UUID;-><init>(JJ)V`
16. `Landroid/os/Bundle;->getBundle(Ljava/lang/String;)Landroid/os/Bundle;` ← stop

## Remaining top blockers

1. **`android.os.BaseBundle` typed getters** — current wall: `Bundle.getBundle(String)`
   (and by the same pattern `getParcelable`, `getParcelableArrayList`, `getSerializable`,
   `getIntegerArrayList`, `getCharSequence`, `putParcelable`, `putBundle`,
   `putSerializable`, `putAll`, `keySet`). Plain Java additions in
   `framework/src/android/os/BaseBundle.java`; cheap.
2. **More `android.*` classes on the startup path** — `android.util.SparseArray`,
   `SparseIntArray`, `Pair`, `JsonReader`, `android.view.MotionEvent`,
   `ViewGroup$MarginLayoutParams`, `android.graphics.Paint/Canvas/RectF`,
   `android.animation.ValueAnimator`, `android.net.Uri`,
   `android.database.Cursor`, `Timestamp` etc. (935 platform classes were missing
   at session start per `notes/deviceinfo-retry.md`; the count is lower now).
3. **Reflection beyond the basics** — `Class.getMethod/getField/getDeclaredMethod`,
   `java.lang.reflect.Method.invoke`, `Field.get/set`, `Constructor.newInstance`.
   Currently those return empty arrays / unresolved. The app and AndroidX
   (`androidx.lifecycle.y`, Room, WorkManager) use them. This needs either a
   richer in-VM reflection implementation (`natives_java.rs`, not owned here)
   or benign fallbacks.
4. **`org.json.JSONObject` depth** — stub exists but `JSONObject.NULL`/opt*
   variants and nested `toMap` patterns may need fleshing out as usage widens.
5. **`res/` payload for `setContentView(R.layout.activity_main)`** — the APK
   still has 0 `res/` entries; only root `activity_main.txt` / `tabdashboard.txt`
   / `tabmemory.txt` aapt2 dumps. Resource inflation of the splash/main layout
   remains a hard wall even once startup code is satisfied (out of scope for
   the stub files here; `res.rs`/`inflater.rs`/`layout_xml.rs` belong to
   other agents).
6. **`invoke-polymorphic` etc.** — still absent from `vm.rs`, but verified
   earlier to have 0 sites in this DEX, so not a blocker.

## Test state

- `tests/deviceinfo_smoke.rs` added: skips when the APK is absent; otherwise
  launches, accepts `Ok` or a platform-symbol/uncaught-exception failure, and
  asserts no VM fault (opcode/class-not-found) and no regression to the
  earlier java.* blockers already fixed in the stub dex.
- Full `cargo test` at the end of the session: every binary green,
  **0 failed, 4 ignored** (the 4 pre-existing ignored tests in
  `tests/unicode.rs`, unrelated): the new `deviceinfo_smoke` test passes in
  ~53 s (interpreter time for the 55 s startup trace).

## Reproduce

```
cd /c/Users/rusel/.capy/worktrees/jam_01MB66KJFEB717EZP9TQ7CG9EN/minidex-gpl/runtime
~/.capy/work/di_chase/build_stubs.sh
cargo run --quiet --bin apkrun -- 'C:\Users\rusel\.capy\work\di_test.apk'
cargo test
```
