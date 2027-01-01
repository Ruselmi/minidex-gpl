# GC stress test (`tests/gcstress.rs`)

Fixture: `tests/java_src/gcstress/GcStress.java`, compiled with `javac --release 8`
and D8 (`--min-api 37`) into `tests/fixtures/gcstress.dex`.

The program runs 500 rounds; each round allocates:

- 2 `Node` objects in a mutual 2-cycle (`a.next = b; b.next = a`),
- 7 `Node` objects in a 6-node ring cycle (`cur.next = head`),
- an `int[32]` and a `char[8]` (freed after each round),
- several temporary `String`s (`"cycle-" + n`, `"tmp" + r + ":" + ...`, and 4
  `big = big + s` appends) plus a `StringBuilder` per concatenation.

That is at least 500 * (9 nodes + 2 arrays + 5 strings) = ~8000 objects, most
of them unreachable garbage or inside reference cycles.

After the loop it installs three static roots: one self-cyclic `Node` with a
label `String`, an `int[8]`, and a `String`. The JVM reference output (verified
with `java -cp <classes> GcStress`) is:

```
checksum=4242262
root=17 17 root-label
array=31
text=static:31
```

## Measured GC results

`cargo test --test gcstress -- --nocapture`:

- output matches the JVM checksum exactly (`checksum=4242262`),
- `live_objects()` inside the `Vm` block after `run_main`: **4** (only the
  static `Node`, its label `String`, the `int[]`, and the static `String` root;
  every cycle and temporary was collected),
- `live_objects()` after dropping the `Vm`: **2** (bounded; test asserts <= 8).

No GC bug found; the runtime's mark/clear collector breaks the `a <-> b`
cycles and the 6-node ring cycles and keeps the static roots alive.
