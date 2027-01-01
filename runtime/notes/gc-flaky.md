# Flaky GC tests under parallel execution

Tests affected: `tests/features.rs::gc_breaks_reference_cycles`,
`tests/gcstress.rs::gc_stress_allocations_and_cycles_are_collected`.

## Symptom

Both tests read the process's live-object count via
`minidex_runtime::vm::live_objects()` and assert small absolute values:

- `features`: `live == 2` (the surviving `keep` array + its `String` element),
- `gcstress`: `live_during_run <= 8` and `live_after_drop <= 8`.

When the object registry is shared across test threads, objects allocated by
*other* tests running concurrently in the same test binary are counted too, so
the assertions fail nondeterministically under the default parallel test
runner and pass with `--test-threads=1` (or when the other tests have already
run and dropped their VMs, since their weak entries are expired).

## Root cause

The runtime has a single live-object registry, `OBJECTS`, in `src/vm.rs`.
`alloc_obj` pushes every allocation into it and `live_objects()` counts
upgradeable weak references in it; `Vm::collect_garbage` drains and filters
that same list.

A process-global `Mutex<Vec<Weak<RefCell<Object>>>>` (or `static`) registry is
wrong for this runtime: `Value` holds `Rc<RefCell<Object>>`, which is `!Send`,
so every `Vm` and all its objects are strictly thread-affine. The registry
must therefore be thread-local, exactly like the values it tracks. A global
registry mixes unrelated threads' object graphs, both in `live_objects()` and
in `collect_garbage()` (it can even attempt to clear objects owned by another
test's VM, since `Rc` is not shared across threads but raw pointer identity in
`seen` is only meaningful per thread).

Current `src/vm.rs` (lines 86-98) already uses a thread-local registry:

```rust
thread_local! {
    static OBJECTS: RefCell<Vec<Weak<RefCell<Object>>>> = const { RefCell::new(Vec::new()) };
}

fn alloc_obj(obj: Object) -> Value {
    let rc = Rc::new(RefCell::new(obj));
    OBJECTS.with(|g| g.borrow_mut().push(Rc::downgrade(&rc)));
    Value::Object(rc)
}

pub fn live_objects() -> usize {
    OBJECTS.with(|g| g.borrow().iter().filter(|w| w.upgrade().is_some()).count())
}
```

If this file is ever changed back to a global/static registry, restore the
`thread_local!` definition above. No other change is needed in `src/vm.rs`
(`alloc_obj`, `live_objects`, and `collect_garbage` all go through
`OBJECTS.with`, so they follow the TLS automatically).

## Test-side hardening

The two tests now run the whole fixture + measurement inside a dedicated
`std::thread::spawn(...).join()` block. This guarantees a fresh, empty
thread-local registry for each test even if libtest pools or shares worker
threads (e.g. future runner changes or `--test-threads=1` running tests on the
main thread), and the assertions themselves are unchanged. Panics inside the
thread are re-raised by `.join().unwrap()`.

## Verification

`cargo test --test features --test gcstress` run 20 times in parallel and 5
times again after the test-side change: 0 failures; single-threaded runs also
pass.
