# Android activity state save/restore

Date: 2027-01-01

## What changed

- `src/android.rs`
  - Added `SavedValue` (`Bool`, `Int`, `Long`, `Float`, `Double`, `String`,
    nested `Bundle`) and `SavedState` (owned `BTreeMap<String, SavedValue>`),
    with `get`, `insert`, `len`, `is_empty`, `iter` and typed accessors on
    `SavedValue`.
  - `AppSession::save_state()` now drives `Activity.onSaveInstanceState(Bundle)`
    into a fresh Bundle and walks it through the public Bundle API
    (`keySet()` / `iterator()` / `get(String)`), converting boxed Java values
    (`Integer`, `Long`, `Float`, `Double`, `Boolean`), Strings and nested
    Bundles into `SavedState`. The returned value contains no VM references.
  - `AppSession::launch_with_state(apk, out, Option<SavedState>)` rebuilds a
    fresh Bundle in the new `Vm` using `putString/putInt/putLong/putFloat/
    putDouble/putBoolean/putBundle` and passes it to `onCreate`; `None` passes
    Java `null` (true cold start). `launch()` keeps the historical behaviour of
    passing an empty non-null Bundle.
  - Because `SavedState` is owned host data, it can cross between two separate
    `AppSession`/`Vm` instances (and can be serialized by the host later if
    needed).

## Fixture and build

- Java source: `tests/java_src/state/com/example/statedemo/MainActivity.java`
  - `onSaveInstanceState` stores `counter` (int), `note` (String), `bumped`
    (boolean), `stamp` (long) and a nested `meta` Bundle.
  - `onCreate(savedInstanceState)` restores those when non-null and logs
    `I/StateDemo: restored ...` / `meta=...`; the layout Button increments the
    counter and updates the TextView.
- Build: `python scripts/build_state_apk.py` (javac --release 8 + D8, manifest,
  minimal resources.arsc and binary layout) → `tests/fixtures/state_demo.apk`.
- IDs: label `0x7f030001`, button `0x7f030002`; layout `0x7f020000`.

## Tests

`tests/android_state.rs`:
- `cold_start_renders_fresh_activity_and_increments`: `launch`, click
  increments label, `launch()` passes empty Bundle.
- `saved_state_restores_across_two_separate_vm_instances`: launch, two clicks,
  `save_state()`, pause/destroy, inspect the owned `SavedState` values, then a
  second `AppSession::launch_with_state(..., Some(saved))` (new `Vm`) restores
  the label text, the nested Bundle, and the counter (next click becomes 3).
- `launch_with_state_none_is_a_true_cold_start`: `None` logs `cold start`.

Verified with:

```
cargo test --test android_state --test android --test android_edge --test android_host_fix
```

All pass (3 + 1 + 4 + 6 tests).
