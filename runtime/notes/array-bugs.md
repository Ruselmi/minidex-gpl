# Array semantics bugs found by tests/arrays.rs

Fixture: `tests/java_src/arrays/{Arrays,RectArrays,WideLongArrays}.java` compiled
with `javac --release 8` and D8 (`--min-api 37`,
`-Dcom.android.tools.r8.dexContainerExperiment=true`), source of
`tests/fixtures/arrays.dex`. Expected output comes from the JVM run of the same
class files.

The fixture exercises: `new-array` (primitive, reference and jagged
multi-dimensional), `filled-new-array`, `fill-array-data`, `array-length`,
`aget/aput` for int/long/byte/char/boolean/object, `System.arraycopy`
(including overlapping ranges), default values for every array type, and arrays
as static/instance fields plus method parameters and return values.

## Rectangular multi-dimensional allocation is unsupported

`new int[2][3]` is lowered by D8 into `filled-new-array {2, 3}, [I` followed by
`invoke-static Ljava/lang/reflect/Array;->newInstance(Ljava/lang/Class;[I)Ljava/lang/Object;`
plus a `check-cast [[I`. The VM has no native for
`java.lang.reflect.Array.newInstance`, so running `RectArrays` fails with:

```
unresolved method: Ljava/lang/reflect/Array;->newInstance(Ljava/lang/Class;[I)Ljava/lang/Object;
```

Jagged multi-dimensional arrays (`new int[2][]` + per-row `new int[...]`) work
and are covered by `arrays_semantics_match_jvm`. The rectangular case lives in
the `rectangular_multidim_array_new_instance` test, marked `#[ignore]` with this
reason, so the suite stays green while the gap is visible. A fix would be a
native shim for `Array.newInstance` that allocates from the class descriptor
(D8 passes `int[].class`, i.e. the `[I` class object) and the dimension array.

## Everything else passes

`arrays_semantics_match_jvm` and `wide_long_arrays_with_fill_array_data` pass
on the JVM-matching expected output. This includes 64-bit `long[]` values
(lowered to `fill-array-data` in `WideLongArrays`, and via `const-wide/16` /
`const-wide/32` in `Arrays`).
