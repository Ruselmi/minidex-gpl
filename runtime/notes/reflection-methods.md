# Reflection: Class lookup + Method/Field/Constructor (`src/natives_java.rs`)

Implemented in `src/natives_java.rs` (`try_native`) with small metadata/access
helpers in `src/vm.rs`. Exercised by `tests/reflection_methods.rs`
(`tests/fixtures/reflection.dex`, source
`tests/java_src/reflection/ReflectDemo.java`). Expected output is the JVM run
of the same class files.

## Representation

- A `Class` object is `Object { class: "Ljava/lang/Class;", string: Some(descriptor) }`
  (same shape as `Object.getClass`), where `descriptor` is a DEX descriptor:
  `Lpkg/Cls;`, `[I`, `I`, `V`.
- A `Method` object is a plain object with class `Ljava/lang/reflect/Method;`
  and simple-keyed fields `declaringClass` (Class), `name` (String),
  `proto` (String), `paramTypes` (Class[]), `returnType` (Class), `isStatic` (Int).
- A `Field` object has class `Ljava/lang/reflect/Field;` with `declaringClass`,
  `name`, `type` (Class), `isStatic`.
- A `Constructor` object has class `Ljava/lang/reflect/Constructor;` with
  `declaringClass`, `proto`, `paramTypes`.

## Implemented natives

| Key | Behaviour |
| --- | --- |
| `Class.forName(String)` (+ 3-arg overload) | Dotted name -> descriptor (`a.b.C` -> `La/b/C;`, array names keep `[` and dot-replace inside). Missing class throws `ClassNotFoundException`. |
| `Class.getDeclaredMethods()`, `getMethods()` | Method objects for declared / declared+inherited (superclass chain) methods, excluding `<init>`/`<clinit>`; `getMethods` dedupes by name+proto. |
| `Class.getDeclaredFields()`, `getFields()` | Field objects for declared / declared+inherited fields (static first, then instance). |
| `Class.getDeclaredConstructors()`, `getConstructors()` | Constructor objects from `<init>` protos. |
| `Class.getDeclaredMethod(String, Class[])`, `getMethod(...)` | Match name + parameter descriptors; `getMethod` walks superclasses; missing throws `NoSuchMethodException`. |
| `Class.getDeclaredField(String)`, `getField(String)` | Match by name (with superclass walk for `getField`); missing throws `NoSuchFieldException`. |
| `Class.getDeclaredConstructor(Class[])`, `getConstructor(...)` | Match by parameter descriptors; missing throws `NoSuchMethodException`. |
| `Class.newInstance()` | Allocates via `Vm::new_object` and calls `<init>()V`. |
| `Class.getDeclaredClasses()`, `getClasses()` | Empty `Class[]` (stub). |
| `Method.getName/getDeclaringClass/getParameterTypes/getReturnType/getParameterCount` | Read stored metadata. |
| `Method.invoke(Object, Object[])` | Static: receiver ignored, args unboxed per proto; instance: null receiver -> NPE, runtime receiver class used when it resolves the method (virtual dispatch), otherwise declaring class. Boxed primitive args are unboxed for primitive parameters and the primitive return is boxed (`Integer`, `Long`, ...). Uses `Vm::call_method`, exceptions propagate. |
| `Method/Constructor/Field/AccessibleObject.setAccessible(boolean)`, `isAccessible` | No-ops (0). `getModifiers` returns 0. |
| `Method.getExceptionTypes`, `isVarArgs`, `isSynthetic`, `isBridge` | Empty array / 0. |
| `Field.getName/getDeclaringClass/getType` | Read stored metadata. |
| `Field.get(Object)` | Static via `Vm::reflect_get_static`; instance via object fields map (full key `Ldecl->name:type`, fallbacks to simple name / any matching suffix); boxes primitive values; missing instance value returns type default. Null receiver on instance field -> NPE. |
| `Field.set(Object, Object)` | Static via `Vm::reflect_set_static`; instance writes the object's field map; unboxes boxed values when the field type is primitive. |
| `Field.getInt/getLong/getShort/getByte/getChar/getBoolean/getFloat/getDouble` | Raw primitive read. |
| `Field.setInt/setLong/setShort/setByte/setChar/setBoolean/setFloat/setDouble` | Raw primitive write. |
| `Constructor.getName/getDeclaringClass/getParameterTypes` | Metadata (`getName` = declaring binary name). |
| `Constructor.newInstance(Object[])` | Boxed args unboxed per proto, allocates via `Vm::new_object`, calls `<init>` with `(this, args...)`. |

## `src/vm.rs` helpers (safe exports)

- `ReflectMethodMeta { name, proto, is_static }`, `ReflectFieldMeta { name, ftype, is_static }`
  (pub(crate)).
- `Vm::reflect_class_exists`, `reflect_superclass`, `reflect_declared_methods`,
  `reflect_declared_constructors`, `reflect_declared_fields` — read DEX
  class_data (methods use `access_flags & 0x0008` for static).
- `Vm::reflect_get_static` / `reflect_set_static` — resolve + `init_class` the
  owning class, then read/write `statics` under the full field key.
- `Vm::reflect_has_method` — whether `resolve_method` finds code for the class
  chain (used to pick virtual-dispatch receiver class in `Method.invoke`).
- `java_super` now maps `ClassNotFoundException` / `ReflectiveOperationException`
  to `Exception`, and `NoSuchMethodException` / `NoSuchFieldException` /
  `IllegalAccessException` / `InstantiationException` /
  `InvocationTargetException` to `ReflectiveOperationException`.
- Removed the old empty-array `Class.getDeclared*/get*` and `Class.forName`
  hooks from `Vm::try_native_class`; these now live in `natives_java.rs`
  (the native dispatch order checks `try_native_class` first, so the stubs
  would have shadowed the real implementations).

## Known minimalism

- Visibility/modifiers are not filtered: `getMethod`/`getField` include
  non-public members and `getMethods`/`getFields` include inherited private
  ones; `getModifiers` always returns 0.
- Interfaces' inherited members are not walked (superclass chain only).
- `getFields`/`getMethods` order is DEX order (declared first, then supers).
- Annotations, generic types, varargs checking, `InvocationTargetException`
  wrapping (the underlying exception propagates directly), and field type
  conversion (`Field.setInt` into a long field etc.) are not modelled.
- `Class.forName` only succeeds for classes in loaded DEXes (per task spec);
  `java.lang.*` classes absent from the DEX are not implicitly known.

## Fixture build

```
javac --release 8 -d C:\Users\rusel\.capy\work\refl_build\classes tests/java_src/reflection/ReflectDemo.java
cd C:\Users\rusel\.capy\work\refl_build
jar cf reflect.jar -C classes .
java -Dcom.android.tools.r8.dexContainerExperiment=true ^
  -cp "C:\Users\rusel\.capy\work\build-tools\android-37.0\lib\d8.jar" ^
  com.android.tools.r8.D8 --min-api 37 --output dex reflect.jar
cp dex/classes.dex tests/fixtures/reflection.dex
```

Expected output in `tests/reflection_methods.rs` is `java -cp classes ReflectDemo`.
