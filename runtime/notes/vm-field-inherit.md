# Inherited field access in the VM

## Symptom

A subclass writing an inherited field (for example `MutableContextWrapper.setBaseContext`
writing `ContextWrapper.mBase`) wrote to a different instance-field map key than
superclass code read. The write was invisible to the superclass and vice versa.

## Cause

DEX `iget`/`iput` encode a field reference whose declaring class is whatever class the
compiler chose for the access. `d8` emits the *accessing* subclass as the field class
for inherited members (verified with `dexdump` on `tests/fixtures/vmfield.dex`: the dex
contains `LSub;->x:I`, `LSub;->s:Ljava/lang/String;`, `LOther;->x:I`, etc. alongside the
real declarations `LBase;->x:I`). The interpreter keyed `Object.fields` by the raw
`field_key` from the instruction, so `Sub->x` and `Base->x` were separate slots.

Static fields already inherited correctly because `resolve_static_field` walks the
superclass chain. Instance fields had no equivalent resolution.

## Fix (src/vm.rs)

- Generalised static field resolution into `resolve_field(decl_class, name, type, is_static)`,
  walking the superclass chain until the class that actually declares the field is found,
  and keying storage by that declaring class (`LBase;->x:I`).
- `resolve_static_field` and new `resolve_instance_field` are thin wrappers.
- `iget*` / `iput*` now resolve the field before reading or writing, so both directions
  use the declaring-class key. Shadowed fields (`Shadow.x`) still resolve to the
  subclass declaration and stay separate from the superclass field.
- Missing fields keep the fallback default (`default_for_type`) for reads and the
  original reference-derived key when no declaration exists.

## Verification

`tests/vm_field_inherit.rs` runs `tests/fixtures/vmfield.dex` (source
`tests/java_src/vmfield/VmField.java`) and compares stdout byte-for-byte with the JVM.
The fixture covers:

- abstract `Base` with `protected int x`, `String s`, `long l`, `boolean z`, unset
  default fields, and inherited static fields.
- `Sub` mutating inherited fields directly and via superclass setters, superclass
  reading subclass writes and vice versa, polymorphic `Base` references.
- another subclass (`Other`), a plain concrete subclass, and `Shadow` redeclaring
  `x`/`s` to confirm shadowing is preserved.
- inherited static reads/writes through subclass names.
