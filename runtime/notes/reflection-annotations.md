# Reflection annotations — honest no-op support (`src/natives_java.rs`)

Date: 2027-01-01. Annotation metadata is not modelled by the runtime; the
annotation reflection entry points report "no annotations" instead of failing
as unresolved methods.

## Implemented natives

For `java.lang.reflect.Method`, `Field`, `Constructor`, `AccessibleObject`,
`AnnotatedElement` and `java.lang.Class`:

| Method | Result |
| --- | --- |
| `getAnnotation(Class)` | `null` |
| `isAnnotationPresent(Class)` | `false` (`0`) |
| `getDeclaredAnnotations()` | empty `Annotation[]` |
| `getAnnotations()` | empty `Annotation[]` |

This matches the upstream call patterns (`if (annotation != null)`), so
annotation scans such as AndroidX Lifecycle's `OnLifecycleEvent` pass see no
annotated members and continue.

## Test

`tests/reflection_annotations.rs` runs `tests/fixtures/annotations.dex`
(source `tests/java_src/reflection/AnnotationDemo.java`), whose class, method,
field and constructor all carry a `RUNTIME`-retained `@Tag` annotation. The
runtime prints `present=false ann=null decl=0 all=0` for each; a JVM prints
`present=true ann=nonnull decl=1 all=1`. Verified green together with
`reflection_methods` and `natives_java`.

Fixture build:

```
W=~/.capy/work/ann_build
javac --release 8 -d "$(cygpath -w "$W/classes")" tests/java_src/reflection/AnnotationDemo.java
(cd "$W/classes" && jar cf "$(cygpath -w "$W/annotations.jar")" .)
java -Dcom.android.tools.r8.dexContainerExperiment=true \
  -cp "$(cygpath -w /c/Users/rusel/.capy/work/build-tools/android-37.0/lib/d8.jar)" \
  com.android.tools.r8.D8 --min-api 37 --output "$(cygpath -w "$W/dex")" "$(cygpath -w "$W/annotations.jar")"
cp "$W/dex/classes.dex" tests/fixtures/annotations.dex
```

## DeviceInfo APK — next failure after annotations

```
cd /c/Users/rusel/.capy/worktrees/jam_01MB66KJFEB717EZP9TQ7CG9EN/minidex-gpl/runtime
timeout 240 cargo run --quiet --bin apkrun -- 'C:\Users\rusel\.capy\work\di_test.apk'
```

The `Method.getAnnotation` wall is cleared. The launch now stops later at:

```
launch failed: unresolved method: Landroid/view/LayoutInflater;->getFactory()Landroid/view/LayoutInflater$Factory;

real    1m2.8s   (includes cargo build; exit code 1)
```

No app `Log.i` output before the failure. This is an `android.*` surface gap in
the framework stubs (`LayoutInflater.getFactory`, plus likely
`LayoutInflater$Factory` / `Factory2` interfaces and `setFactory`), not a
reflection gap. Next wall after that is expected to be another framework stub;
the `res/` payload remains the eventual hard blocker.
