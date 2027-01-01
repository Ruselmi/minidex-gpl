# Framework expansion phase 8 — java.util Map views, AppCompat theme/style attributes, DeviceInfo rounds

Date: 2027-01-01. Pure-Java additions under `framework/src/**`; no runtime
(`src/*.rs`) edits. `framework/android_stubs.jar` + `framework/android_stubs.dex`
rebuilt with the javac + D8 container flow (`~/.capy/work/di_chase/build_stubs.sh`;
stub dex is now ~407 KB).

## DeviceInfo APK rounds (`apkrun` on `C:\Users\rusel\.capy\work\di_test.apk`)

| Round | Wall | Cleared by |
|-------|------|------------|
| 1 | `Ljava/util/HashMap;->values()Ljava/util/Collection;` | The phase-7 note blamed this on the VM, but it was a stub gap after all: the stub `HashMap` had `keySet()`/`entrySet()` but no `values()`. Added `values()` + `Collection`/`Function`-taking Map APIs (see below). Launch then ran ~2 min before the next wall. |
| 2 | `IllegalStateException: Must be called from main thread of fragment host` from `androidx.fragment.app.FragmentManager.ensureExecReady` (`Looper.myLooper() != mHost.getHandler().getLooper()`) | Stub `Looper.myLooper()` returned `null` unless `prepare()`/`prepareMainLooper()` was called; the runtime never prepares a looper. `myLooper()` now falls back to `getMainLooper()`, so the single-threaded VM behaves as the main thread. |
| 3 | `IllegalStateException: You need to use a Theme.AppCompat theme (or descendant) with this activity.` | `Context.obtainStyledAttributes(int[])` / `(int,int[])` and `Resources.Theme.obtainStyledAttributes(int[])` / `(int,int[])` returned an empty `TypedArray`, so AppCompat's `hasValue(R.styleable.AppCompatTheme_windowActionBar)` was false. These overloads now return a `TypedArray` with `length == attrs.length` (all-zero ints), so `hasValue` is true for every requested attr index. The `AttributeSet`-taking overloads are unchanged (inflater tests depend on them). |
| 4 | `IllegalArgumentException: AppCompat does not support the current theme features: { windowActionBar: false, ... }` (same `createSubDecor`) | With all-zero theme attrs every flag read `false`. `TypedArray` gained a `flagsDefaultOn` mode: a theme `TypedArray` from the no-`AttributeSet` overloads reports `getBoolean(...) == true`. `createSubDecor` therefore takes the `windowNoTitle` path (`abc_screen_simple`), `mHasActionBar` stays false, and the float/overlay flags only set feature bits. |
| 5 | Uncaught `NullPointerException` (no message) right after `ViewUtils.makeOptionalFitsSystemWindows` in AppCompat `createSubDecor` (`Le/l0;->C()V`, R8-obfuscated) | First fix: the stub `Window` had no decor/content structure, so `mWindow.findViewById(android.R.id.content)` was null and AppCompat skipped the content-view migration; `Window` now builds a decor `FrameLayout` with an `android.R.id.content` (`0x01020002`) content frame, `setContentView(View)` parents the view into it, and `findViewById(int)` searches the decor first. The NPE persisted. A stack was obtained from a scratch copy of the runtime (`~/.capy/work/rtdbg`, `unwind()` prints the remaining frames): `at Le/l0;->C()V pc=358` — `contentView.setId(android.R.id.content)` where `contentView = subDecor.findViewById(R.id.action_bar_activity_content)` is **null**, because `subDecor` is the stub `LayoutInflater.inflate(int,ViewGroup)`'s empty `FrameLayout`. **Runtime gap, not a stub gap:** `try_native_android` only hooks `Activity.setContentView(int)`; `LayoutInflater.inflate(int, ViewGroup)` / `(int, ViewGroup, boolean)` (and `createView`-driven inflation) are never routed to `crate::inflater::inflate`, so every `LayoutInflater.inflate(...)` from library code returns an empty view. Next step for the VM owner: add native handling for the `LayoutInflater.inflate` overloads (parse via `layout_xml`, inflate via `inflater::inflate`, and when `root != null && attachToRoot` add to root / return root). |

## Stub additions (phase 8)

### `framework/src/java/util/**`

- `Map`: added `values()` declaration plus Java-8 `default` methods so any
  `Map` implementation (Kotlin's own maps, the `Collections` wrappers, the
  APK's classes) gets them: `getOrDefault`, `putIfAbsent`, `remove(Object,Object)`,
  `replace(K,V)`, `replace(K,V,V)`, `replaceAll`, `computeIfAbsent`,
  `computeIfPresent`, `compute`, `merge`, `forEach`. The VM resolves default
  interface methods (`resolve_interface_method` in `src/vm.rs` walks interfaces
  for methods with code), verified by the fixture via a `Map`-typed variable.
- `HashMap`: `values()` returning a live `Values` view (`AbstractCollection`
  subclass: `size`/`isEmpty`/`contains`/`iterator` with `remove`/`remove(o)`/
  `clear`/`toString`), concrete `getOrDefault`, `putIfAbsent`,
  `remove(Object,Object)`, `replace(K,V)`, `replace(K,V,V)`, `computeIfAbsent`,
  `computeIfPresent`, `compute`, `merge`, `forEach`, `clone`, `equals`,
  `hashCode`, `toString`. `containsValue` and the two-argument `remove`/`replace`
  compare values with the existing `sameValue` (unboxes `Integer`/`Long`/
  `Boolean`) because the VM's `Object.equals` on boxed integers did not behave
  like value equality through a static helper in these paths.
  `LinkedHashMap`, `WeakHashMap`, `ConcurrentHashMap` inherit all of it.
- New `TreeMap` (was entirely absent): sorted-array map extending
  `AbstractMap`, natural ordering for `String`/`Integer`/`Long`/`Boolean`
  keys (the VM has no `Comparable.compareTo` dispatch for platform classes,
  so the comparison is done with the concrete `String.compareTo`/unboxed
  numeric compares), optional `Comparator`, `firstKey`/`lastKey`, `clone`.
- New `java.util.function` stubs needed by the signatures: `Function`,
  `BiFunction`, `BiConsumer`, `Consumer`, `Supplier`, `Predicate`.
- `ArrayList(Collection)`, `LinkedList(Collection)` constructors;
  `toString()` on `ArrayList`/`LinkedList` and `AbstractCollection`
  (`[a, b]` format) — previously lists fell back to `Object.toString` and the
  VM printed `Ljava/util/ArrayList;@…`.

### `framework/src/android/**`

- `Looper.myLooper()` falls back to the main looper (round 2).
- `Context.obtainStyledAttributes(int[])`/`(int,int[])` and
  `Resources.Theme.obtainStyledAttributes(int[])`/`(int,int[])` return a
  sized `TypedArray` with `flagsDefaultOn` (rounds 3–4); `TypedArray` gained
  the `TypedArray(int[], boolean)` constructor and returns `true` from
  `getBoolean` when the flag is set.
- `Window`: decor `FrameLayout` with an `android.R.id.content` child,
  `setContentView(View)` reparenting, `findViewById(int)` searching the decor
  (round 5).

### Notes on VM-side gaps seen while verifying (not fixed here — not our files)

- `Integer.toString()` / `Object.toString()` on boxed integers renders the
  descriptor (`[Ljava/lang/Integer;`) instead of the digits, and
  `getClass().getName()` on a boxed `Integer`/`ArrayList` prints the raw
  descriptor; the fixture prints integers through `intValue()` to stay
  comparable with the JVM.
- `Ljava/lang/Comparable;->compareTo(Ljava/lang/Object;)I` is not resolved
  (neither `String` nor `Integer` reach a `compareTo(Object)` through the
  interface); `Arrays.sort(Object[])`/`Collections.sort` therefore cannot
  order platform objects. `String.compareTo(String)` and
  `Integer.compare(int,int)` work.

## Intentionally unchanged

- `TextView.getText()` still returns `String` (runtime `AppSession::text_of`
  and existing fixtures require it).
- `Resources.obtainAttributes(AttributeSet, int[])` and the
  `AttributeSet`-taking `obtainStyledAttributes` still return an empty
  `TypedArray` so the layout inflater tests stay as they were.

## Fixture and test

`tests/java_src/framework_expand8/FrameworkExpand8.java` covers HashMap
`values()`/`keySet()`/`entrySet()` views (size/contains/iteration/iterator
remove/`Collection.remove`/`clear`, `add` rejection), the new Map methods
with anonymous `Function`/`BiFunction`/`BiConsumer` objects, `clone`-less
`putAll` copies with `equals`/`hashCode`, `LinkedHashMap` view/API
inheritance, and `TreeMap` ordering/views/`computeIfAbsent`. Output is
order-independent (views are sorted by the fixture). `tests/framework_expand8.rs`
runs `STUB_DEX` + `tests/fixtures/framework_expand8.dex` and compares against
the JVM run (`build/fx8_expected.txt`, 76 lines). Build commands are in the
test header.

## Verification

- `cargo test --test framework_expand8` green; `framework_expand`,
  `framework_expand2/3/5/6/7` and `javautil` still green after the stub rebuild.
- `cargo test --no-fail-fast -j 1`: 68 test binaries ok, 0 failed (includes
  `framework_expand8`, `android_surface`, `showcase_apk`,
  `deviceinfo_smoke`, all `android*`, `inflater*`, `render*`). A first attempt
  died while compiling `vm_correctness` with
  `rustc … STATUS_STACK_BUFFER_OVERRUN` / `memory allocation of 131072 bytes
  failed` (machine memory pressure from the other agents, not a code error);
  the immediate retry was clean.
- `apkrun` rounds 1–5 as listed above: the APK now gets past Looper/thread
  checks, the AppCompat theme check, and sub-decor inflation up to the
  `LayoutInflater.inflate` runtime gap.
