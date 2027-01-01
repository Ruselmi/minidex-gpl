# Interface-aware type tests and default methods

## Type tests

- `is_assignable` now walks the full class/interface hierarchy: superclass
  chain plus direct and transitive interfaces read from the DEX
  `class_def.interfaces_off` type lists, with depth and visited guards against
  cycles. The interface list is parsed directly from the DEX bytes so the
  reader API did not need to change. Both regular DEX and rebased v41 container
  entries are handled (the v41 entry base is derived from the original and
  local `class_defs_off`).
- Array assignability is covariant for reference component types and supports
  the multdimensional case; arrays also match `Cloneable`, `Serializable`, and
  `Object`. Built-in Java supertypes not present in the fixture DEX are mapped
  as well (`String` as `CharSequence`/`Comparable`/`Serializable`, numeric
  wrappers as `Number`/`Comparable`/`Serializable`, common collection
  interfaces, etc.) so existing framework casts keep working.
- `instanceof` (`0x20`) uses the extended helper, so a class implementing an
  interface directly or indirectly matches the interface, its superinterfaces,
  and its superclasses. Null still yields false.
- `checkcast` (`0x1f`) now checks assignability for non-null objects and throws
  `java.lang.ClassCastException` on failure. Null passes; valid class and
  interface casts leave the reference unchanged.

## Default interface methods

- Method resolution first searches the superclass chain as before, then walks
  the interfaces declared on the class and each superclass, searching each
  interface and its superinterfaces (self before superinterface, visited set
  and depth cap). A default method with code therefore resolves through
  `invoke-interface` (and normal virtual dispatch) without any class override.

## Fixture and tests

`tests/java_src/vminterfaces/VmInterfaces.java` defines `Shape` (default
`label`), `Named`, `Drawable extends Shape, Named` (default `draw` calling
`label`), abstract `Base implements Shape`, `Circle extends Base implements
Drawable, Named`, `Square extends Base implements Shape`,
`Rect extends Square implements Drawable`, and `Other`. It prints
`instanceof` results against interfaces, classes, and `Object`, valid and
invalid `checkcast` results with caught `ClassCastException`, default method
calls through `Shape`/`Drawable`, `Class.isInstance`/`isAssignableFrom`, and
inherited concrete methods.

Build:

```
javac --release 8 -encoding UTF-8 -d classes tests/java_src/vminterfaces/VmInterfaces.java
java -cp classes VmInterfaces
jar cf fixture.jar -C classes .
java -Dcom.android.tools.r8.dexContainerExperiment=true \
  -cp "C:\Users\rusel\.capy\work\build-tools\android-37.0\lib\d8.jar" \
  com.android.tools.r8.D8 --min-api 37 --output dex fixture.jar
cp dex/classes.dex tests/fixtures/vminterfaces.dex
```

`tests/vm_interfaces.rs` asserts the VM output matches the JVM output.
The new test, `vm_ref_compare`, `waitnotify`, `lambda`, `opcodes_extra`, and
all `android*` targets pass. At the time of writing, `framework_expand3` and
`framework_expand5` fail on unrelated in-flight framework fixture/stub changes
(`Activity.requestWindowFeature` signature mismatch and
`MutableContextWrapper.setBaseContext`); the interface work does not touch
those paths.
