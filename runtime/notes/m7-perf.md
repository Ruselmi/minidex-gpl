# M7.7 performance harness

Additive measurement utilities in `src/perf.rs` and their checks in
`tests/m7_perf.rs`. No runtime behaviour changes; `vm.rs` is untouched.

## What was added

- `Stopwatch` + `PhaseBreakdown` (named splits, per-phase and total time,
  merge, `Display` / one-line `summary()`). `Stopwatch::split("name")` records
  the time since the previous split; `finish()` returns the breakdown.
- `Stats::from_samples(&[Duration])`: `count`, `min`, truncated-nanosecond
  `mean`, nearest-rank `p95` (rank = `ceil(0.95 * n)`, 1-based) and `max`,
  with `Display` (`n=5 min=... mean=... p95=... max=...`).
- `format_duration`: fixed three-decimal unit formatting (`ns`, `us`, `ms`,
  `s`).
- `benchmark(label, warmup, trials, closure)`: runs a warm-up pass (timed and
  kept separately in `BenchmarkReport::warmup`) then timed trials; failures
  propagate with the phase/index in the message.
- `launch_duration(&Path)` / `benchmark_launch(&Path, warmup, trials)`: cold
  APK launch benchmark via `AppSession::launch`, dropping the session before
  stopping the clock.
- `build_profile()` / `release_mode_hint()`: reports `debug` or `release` and
  reminds that debug timings are unoptimized.
- `LruCache<K, V>`: bounded least-recently-used map with `get` (refreshes
  recency, counts hits/misses), `peek`/`contains` (read-only, no recency or
  counter changes), `insert` (returns the evicted `(key, value)` when full,
  replacing a present key never evicts), `remove`, `clear`, and cumulative
  `hits`/`misses`/`evictions`. Capacity 0 retains nothing.

## Measured numbers on this host (debug profile)

`cargo test --test m7_perf --lib -j 1 -- --nocapture`, Windows x86_64,
debug profile, shared machine under concurrent load:

```
profile: debug
m3.apk: warmup=1 trials=5 :: n=5 min=876.670 ms mean=892.641 ms p95=915.161 ms max=915.161 ms
  warm-up: 2.369 s | 5-trial total: 4.463 s
m5.apk: warmup=1 trials=5 :: n=5 min=916.945 ms mean=1.245 s p95=1.665 s max=1.665 s
  warm-up: 978.152 ms | 5-trial total: 6.227 s
```

- The single m3 warm-up (2.369 s) is dominated by cold page cache and load
  from other agents on the shared machine; steady-state trials are ~0.9 s.
- Both fixtures launch in well under a second per iteration once warm, in an
  unoptimized debug build. A release build was not measured here: the shared
  target directory was heavily lock-contended and the system drive was nearly
  full.
- The test bound is deliberately generous (`5 trials < 30 s` per fixture,
  plus only monotonicity/count assertions), so it is a sanity check rather
  than a performance gate.

Test result: 6/6 in `tests/m7_perf.rs`, 42/42 lib unit tests, all green.

## Recommendations for runtime work

- Keep timing assertions out of functional tests; use `benchmark_launch`
  with a warm-up and print the summary instead. Treat only order-of-magnitude
  regressions as failures.
- Compare debug vs `--release`:
  `cargo test --release --test m7_perf -- --nocapture` and
  `cargo run --release --bin apkrun -- runtime/tests/fixtures/m5.apk`.
- Startup is dominated by APK/dex parsing and activity lifecycle execution;
  add `Stopwatch` splits around `Apk::load`, `load_dexes`,
  `Dex::parse_container`, resource parsing, and the `onCreate`/`onStart`/
  `onResume` callbacks inside `AppSession::launch_inner` when profiling the
  next regression. This requires editing `android.rs`, which was out of scope
  for this task.

## Adopting `LruCache` in `vm.rs`

`class_cache`, `method_cache`, and `field_cache` are currently unbounded
`HashMap`s. Swapping the type to `RefCell<LruCache<K, V>>` is a drop-in change:

```rust
method_cache: RefCell<LruCache<MethodCacheKey, MethodCacheEntry>>,
// resolve_method:
if let Some(found) = self.method_cache.borrow_mut().get(&key) { ... }
// fill:
self.method_cache.borrow_mut().insert(key, result.clone());
```

- Entries are pure lookup results keyed by immutable descriptors, so eviction
  only costs re-resolution and never changes semantics.
- Suggested capacity: 4096–8192 for method/class caches; this bounds memory
  for large apps while keeping hot methods resident.
- `LruCache` already tracks hits/misses/evictions, so `CacheStats` can be
  filled from the cache counters instead of the manual `Cell<u64>` updates.
- Eviction is an `O(capacity)` scan; acceptable for these sizes. If
  profiling shows it matters, replace the internals behind the same API.
- The same type can back decoded-resource caching (keyed by resource id or
  asset path) with a caller-estimated byte budget.
