# Framework expansion phase 11 — generated stubs from `notes/m3-coverage.md`

Date: 2027-01-01. Additive work in `framework/src/**` (hand patches plus
`framework/src/gen/**`), rebuilt `framework/android_stubs.jar` /
`framework/android_stubs.dex` (javac --release 8 + D8 `--min-api 37`), new
reproducible generator `scripts/gen_stubs_phase11.py`, and new JVM-parity test
`tests/framework_expand11.rs`. No runtime `src/*.rs` edits.

## Generator

`scripts/gen_stubs_phase11.py` reads the missing class/method report from
`scripts/coverage_m3.py` for the default APK (`C:/Users/rusel/.capy/work/di_test.apk`)
and the current stub dex, then:

- creates new plain Java stub classes under `framework/src/gen/**` containing
  the missing methods (safe defaults: `0`, `false`, `null`, no-op) plus matching
  constructors and a no-arg constructor where the APK referenced one;
- appends missing methods/constructors/nested classes, additively, to existing
  sources in `framework/src/**` (including interfaces, as `default` methods);
- infers `static` from the APK's invoke opcodes (invoke-static/range);
- recursively creates placeholder classes for referenced parameter/return types;
- `--existing-only` mode only adds members to classes that already have source
  (used for `java.*`/`javax.*`/`org.*`, so core JDK classes such as `String`,
  `Class`, `Iterable` are never shadowed by generated plain classes);
- `--build` / `--build-only` runs javac via an `@sources` argfile, jar, and D8.
  It retries after deleting generated lines javac rejects as already-defined or
  uninitialized-final-field constructors.

Commands used:

```
python scripts/gen_stubs_phase11.py --prefix "Landroid/"
python scripts/gen_stubs_phase11.py --prefix "Ljava/,Ljavax/,Lorg/" --existing-only
python scripts/gen_stubs_phase11.py --build-only
python scripts/coverage_m3.py
```

After generation the script is idempotent for the covered prefixes once the
stub dex is rebuilt. Generated code is checked in; the generator is the
reproduction recipe.

Manual post-generation fixes for Java compile conflicts (all additive/safe):

- `android.animation.Animator.setInterpolator` return type corrected to `void`
  to match the APK and `ValueAnimator`/`AnimatorSet` descriptors.
- `android.view.ViewGroup`'s `onLayout`/`onMeasure`/`onAttachedToWindow`/
  `onSaveInstanceState`/`onRestoreInstanceState` widened from `protected` to
  `public` (View now declares them public).
- `android.view.ViewGroupOverlay` extends `ViewOverlay` so the generated
  covariant `getOverlay()` is valid.
- `android.view.WindowInsets` copy constructor initializes final fields via
  `this(0, 0, 0, 0)` instead of being empty.
- `android.widget.EditText.getText()` override returning `Editable` was not
  added (Java return-type clash); `TextView.getText()` stays `String`.
- Removed generated raw-`Collection` additions on `java.util.Collection`/`List`/
  `Map`/`Set` that clashed with existing generic declarations or `Object`
  defaults.
- Added minimal `org.xmlpull.v1.XmlPullParser`/`XmlSerializer` placeholders
  required by generated `android.util.Xml`/`Drawable`/`Intent` signatures.
- Preserved existing test-visible behavior that generated defaults would have
  shadowed: `TextView.getHint()` returns `""` and `TextView.setHint` is not
  added so the inflater's dynamic `hint` field path still works;
  `TextView.setAllCaps(boolean)` uppercases the text;
  `ListView.getAdapter`/`setAdapter(ListAdapter)` delegate to
  `AdapterView`; `Bundle.putAll(Bundle)` delegates to `BaseBundle.putAll`.

## Coverage before / after

`scripts/coverage_m3.py` on `C:/Users/rusel/.capy/work/di_test.apk` with the
same script (no changes). "Before" is the pre-phase dex
(`~/.capy/work/backup_fw11/android_stubs.dex`), "after" is the rebuilt dex.

| metric | before | after |
| --- | ---: | ---: |
| stub classes defined | 511 | 944 |
| stub methods declared | 4,737 | 7,310 |
| framework classes in stubs | 382 | 777 |
| **missing framework classes** | **586** | **191** |
| **missing framework methods** | **3,015** | **710** |
| missing method invocations (weighted) | 8,775 | 3,513 |
| missing class references (weighted) | 8,951 | 4,527 |
| missing field accesses (context) | 883 | 433 |
| android.* missing classes | 391 | 0 |
| android.* missing methods | 2,198 | 28 |

All remaining missing classes are non-android (`java.*`, `javax.*`,
`dalvik.*`): they are core JDK classes intentionally not stubbed as plain
classes (shadowing them breaks generics/interfaces in the existing stubs).
The 28 remaining `android.*` methods are descriptor conflicts with existing
stub signatures that existing tests rely on (for example
`TextView.getText()Ljava/lang/String;` vs the APK's
`getText()Ljava/lang/CharSequence;`, `Drawable.setVisible` returning `void`
vs `boolean`, `Matrix.postTranslate` returning `void` vs `boolean`).

## Tests

`tests/framework_expand11.rs` runs
`tests/java_src/framework_expand11/FrameworkExpand11.java` (packaged as
`tests/fixtures/framework_expand11.dex`) and compares stdout byte-for-byte with
a JVM run against `framework/android_stubs.jar`. It exercises deterministic
new additions across RemoteViews, LayerDrawable, SpannableStringBuilder, Path,
Matrix, Canvas, Paint, Binder, Bundle, View, WindowInsets, TextView (verifies
`String getText()` still compiles), ImageView, ProgressBar, Activity,
PendingIntent and Uri.

Full suite: `cargo test --no-fail-fast -j 1` passed end to end (75 test
targets, exit 0), including `android*`, `framework_expand1..11`,
`showcase_apk`, `layout_inflater_native` and `m3_apk`.
