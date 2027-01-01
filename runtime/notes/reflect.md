# Reflection natives (`java.lang.reflect.Array`, `Object.getClass`, `Class`)

Implemented in `src/natives_java.rs` (`try_native`), exercised by
`tests/reflect_array.rs` (`tests/fixtures/reflect.dex`, source
`tests/java_src/reflect/ReflectArray.java`).

## Implemented natives

| Key | Behaviour |
| --- | --- |
| `Ljava/lang/reflect/Array;->newInstance(Ljava/lang/Class;[I)Ljava/lang/Object;` | Allocates nested arrays: result descriptor is `"[".repeat(dims.len()) + component descriptor` (e.g. `I` + `[2,3]` -> `[[I`, `[I` + `[2,3]` -> `[[[I`), recursively allocating each dimension; unfilled innermost elements get the type default. Negative dimension -> `NegativeArraySizeException`, empty dims -> `IllegalArgumentException`, null class -> `NullPointerException`. |
| `Ljava/lang/reflect/Array;->newInstance(Ljava/lang/Class;I)Ljava/lang/Object;` | Single-dimension overload (`Array.newInstance(int.class, 4)`). |
| `Ljava/lang/reflect/Array;->getLength(Ljava/lang/Object;)I` | Length of the `array` payload; non-array -> `IllegalArgumentException`, null -> `NullPointerException`. |
| `Ljava/lang/Object;->getClass()Ljava/lang/Class;` | Class object with `class = "Ljava/lang/Class;"` and `string = Some(runtime descriptor)` (arrays keep their runtime descriptor, e.g. `[[I`). |
| `Ljava/lang/Class;->getName()Ljava/lang/String;` | `Ljava/lang/String;` -> `java.lang.String`; arrays keep the descriptor form with dots inside the element class (`[[Ljava.lang.String;`, `[I`, `[[I`); primitives -> `int`, `void`, ... |
| `Ljava/lang/Class;->getSimpleName()Ljava/lang/String;` | `[[I` -> `int[][]`, `[[Ljava/lang/String;` -> `String[][]`, `java/lang/String` -> `String`. |
| `Ljava/lang/Class;->isArray()Z`, `isPrimitive()Z` | Descriptor checks (`[` prefix / single-letter primitive). |
| `Ljava/lang/Class;->getComponentType()Ljava/lang/Class;` | Strips one `[`; non-array -> `null`. |

Array objects are allocated directly as `Object { class: descriptor, array: Some(vec![...]) }`
via `Rc<RefCell<Object>>`; `alloc_obj` in `vm.rs` is private and `Vm::new_object`
would mis-normalize array descriptors through `normalize_desc`.

## Blocker for `RectArrays` (`new int[2][3]`)

D8 lowers `new int[2][3]` to:

```
sget-object v4, Ljava/lang/Integer;->TYPE:Ljava/lang/Class;
filled-new-array {2, 3}, [I
invoke-static {v4, dims}, Ljava/lang/reflect/Array;->newInstance(Ljava/lang/Class;[I)Ljava/lang/Object;
check-cast [[I
```

(`new String[2][3]` uses `const-class Ljava/lang/String;` and already works.)

The VM's `sget-object` (`0x60..=0x6d` in `src/vm.rs`) only looks in
`self.statics` and otherwise returns the type default (null), so
`Integer.TYPE` arrives as `null` and `Array.newInstance` throws
`NullPointerException`. `natives_java::static_field(key)` now maps the nine
`TYPE` constants to primitive Class objects; `vm.rs` only needs to consult it:

```rust
} else if let Some(v) = crate::natives_java::static_field(&key) {
    frame.regs[a] = v;
} else {
    frame.regs[a] = self.statics.get(&key).cloned()
        .unwrap_or_else(|| default_for_type(&ftype));
}
```

`rectangular_multidim_array_new_instance` in `tests/arrays.rs` stays
`#[ignore]`d until that hook lands; `Array.newInstance` itself is complete and
covered by `tests/reflect_array.rs` via the explicit
`Array.newInstance(int[].class.getComponentType(), [2, 3])` path.

## Fixture build

```
javac --release 8 -d <classes> tests/java_src/reflect/ReflectArray.java
jar cf <dir>/reflect.jar -C <classes> .
java -Dcom.android.tools.r8.dexContainerExperiment=true \
  -cp "C:\Users\rusel\.capy\work\build-tools\android-37.0\lib\d8.jar" \
  com.android.tools.r8.D8 --min-api 37 --output <dir>/dex <dir>/reflect.jar
cp <dir>/dex/classes.dex tests/fixtures/reflect.dex
```

Expected output in `tests/reflect_array.rs` is the JVM run of the same class
files (`java -cp <classes> ReflectArray`).
