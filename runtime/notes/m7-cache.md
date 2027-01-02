# M7.7 bounded runtime caches

`runtime/src/cache.rs` adds a dependency-free, single-threaded cache module
behind `pub mod cache;`. It is not wired into the VM yet; this note records
the API, its invariants, the tests, and how `vm.rs` can adopt it.

## API

### `CacheStats`

Shared counter snapshot for every cache:

```rust
pub struct CacheStats {
    pub hits: u64,
    pub misses: u64,
    pub evictions: u64,
    pub len: usize,
    pub capacity: usize,
}
impl CacheStats {
    pub fn lookups(&self) -> u64;   // hits + misses
    pub fn hit_rate(&self) -> f64;  // 0.0 when lookups == 0
}
```

- `hits`/`misses` count `get` calls only; `peek`/`contains` are free probes.
- `evictions` counts entries dropped automatically because the cache was at
  capacity (`put`, `resize`, SLRU demotion overflow). Explicit removals
  (`remove`, `pop_lru`, `pop_mru`, `clear`) never count.

### `Lru<K, V>`

Bounded LRU map. O(1) `get`/`put`/`remove`/eviction: recency is an
index-linked list over a slab of nodes (MRU head, LRU tail) with recycled
slots and a `HashMap<K, usize>` index, so no key is cloned on a lookup.
`put` requires `K: Clone` (one key clone on insert, because the key is held
both by the node and by the index).

| method | notes |
| --- | --- |
| `new(capacity)` | capacity 0 is valid and stores nothing |
| `get(&mut self, &K) -> Option<&V>` | counts hit/miss, promotes hit to MRU |
| `peek(&self, &K) -> Option<&V>` | no recency change, no stats |
| `contains(&self, &K) -> bool` | no recency change, no stats |
| `put(K, V) -> Option<(K, V)>` | returns the evicted LRU entry, or the inserted pair itself when capacity is 0 |
| `remove(&K) -> Option<V>` / `remove_entry(&K) -> Option<(K, V)>` | explicit, not an eviction |
| `pop_lru()` / `pop_mru()` | explicit, not an eviction |
| `clear()` | drops entries, keeps stats |
| `resize(capacity) -> usize` | evicts LRU entries until it fits; returns count; counted in `evictions` |
| `reset_stats()` | zeroes hits/misses/evictions, keeps entries |
| `len()`, `is_empty()`, `capacity()`, `stats()`, `iter()` | `iter()` yields LRU -> MRU |
| `Debug` | entries in LRU -> MRU order plus stats |

Updating an existing key replaces its value, refreshes recency, and never
evicts.

### `Slru<K, V>`

Two-generation segmented LRU. New keys are inserted into the probation
generation; a hit in probation promotes the entry to protected; a hit in
protected only refreshes its recency. Probation holds `ceil(capacity / 5)`
(about 20%, at least 1 while capacity > 0) and protected holds the rest.
Evictions happen in probation first, so a scan of one-off lookups cannot
flush entries that have been hit at least twice.

- `new(capacity)`, `get`, `peek`, `contains`, `put`, `remove`, `clear`,
  `resize`, `reset_stats`, `stats`, `len`, `is_empty`, `capacity`
- `probation_len()`, `protected_len()` — occupancy per generation
- `promotions()`, `demotions()` — lifetime counters (not reset by
  `reset_stats`)
- `put` updates an existing key in place within its current generation
  (making it that generation's MRU entry) and returns the probation entry
  evicted for a new key.
- When protected overflows, its LRU entry is demoted to probation; if
  probation is full at that point, the probation LRU is evicted and counted.
- `resize` re-splits the generations with the same 80/20 rule and evicts
  until the total fits.

### `MethodResolutionCache<V>`

String-keyed wrapper over `Lru<MethodKey, V>`. The lookup key is the triple
`(class descriptor, method name, prototype)`; `MethodKey::new` encodes the
parts length-prefixed (`"<len>:<part>"` per part) so arbitrary strings cannot
collide with another tuple (a naive `\0` join can). `MethodKey` implements
`Clone`, `Hash`, `Eq`, `Ord`, and `as_str()`.

- `get(class, name, proto) -> Option<&V>`, `get_key(&MethodKey)`
- `put(class, name, proto, value) -> Option<V>` (evicted value),
  `put_key(MethodKey, value)`
- `remove`, `contains`, `len`, `is_empty`, `capacity`, `clear`, `resize`,
  `reset_stats`, `stats`

Use `V = Option<T>` for negative caching: a cached `None` result is returned
as `Some(&None)` and counted as a hit, distinct from an uncached lookup.

### `ResourceCache<V>`

`u32` resource-id keyed wrapper over `Lru<u32, V>` with the same surface:
`new`, `get`, `peek`, `put -> Option<V>`, `remove`, `contains`, `len`,
`is_empty`, `capacity`, `clear`, `resize`, `reset_stats`, `stats`.

## Behaviour checked by `tests/m7_cache.rs`

- LRU: hit/miss/eviction stats and `hit_rate`, recency refresh on `get`
  (not on `peek`/`contains`), update-in-place without eviction, `remove`/
  `pop_lru`/`pop_mru`/`clear`/`reset_stats`, capacity zero (`put` returns the
  pair, nothing retained, eviction counted), `resize` shrink order and
  growth, iteration order, and a 4000-step pseudo-random comparison against
  a naive reference LRU across capacities 0, 1, 2, 3, 5 and 8.
- Method cache: stats, eviction order, resize, unambiguous keys for
  adversarial strings (`"A\0B"` vs `"A"+"B\0C"`), negative caching through
  `Option<T>` values, pre-built `MethodKey` access, capacity zero.
- Resource cache: hit/miss/eviction stats, recency, remove/resize/clear,
  capacity zero.
- SLRU: capacity zero, probation-first eviction, promotion/demotion cycle,
  capacity one behaving like a single-slot LRU, stats/reset/remove/clear,
  resize re-split and eviction count, and a 2000-step pseudo-random
  comparison against a reference model of the two generations and counters.

Run with:

```
cargo test --manifest-path runtime/Cargo.toml --test m7_cache -j 1
```

## Adopting it in `vm.rs` (not done here)

`Vm` currently keeps three unbounded `RefCell<HashMap<...>>` maps
(`class_cache`, `method_cache`, `field_cache` around lines 535-537) with
manual hit/miss `Cell<u64>` counters in `resolve_method` /
`resolve_method_uncached` (around line 1054). Swapping them is mechanical:

1. **Method cache** — replace `method_cache: RefCell<HashMap<MethodCacheKey,
   MethodCacheEntry>>` with
   `RefCell<crate::cache::MethodResolutionCache<MethodCacheEntry>>`,
   constructed with a bounded capacity in `Vm::new` (e.g. `4096`, or a
   `--cache-capacity` knob; `MethodCacheEntry` is already
   `Option<(usize, u32, u32, String)>`, so negative results keep being cached).
   In `resolve_method`:

   ```rust
   let cached = self
       .method_cache
       .borrow_mut()
       .get(class_desc, name, proto)
       .cloned();
   if let Some(found) = cached {
       return found;
   }
   let result = self.resolve_method_uncached(class_desc, name, proto);
   self.method_cache
       .borrow_mut()
       .put(class_desc, name, proto, result.clone());
   result
   ```

   The `.cloned()` inside a small block matters: it ends the `RefMut` borrow
   before the recursive `resolve_method_uncached` (and the following
   `borrow_mut`) run, and after `get` already promoted the hit.
2. **Class cache** — `Lru<String, ClassCacheEntry>` directly:
   `class_cache.borrow_mut().get(&name).cloned()`, and on fill
   `put(name, entry)`. Negative entries are `None` values and are retained
   like any other; bound it smaller (e.g. `1024`).
3. **Field cache** — key type is `(String, String, String, bool)`; either use
   `Lru<FieldCacheKey, (String, String)>` as-is (the key already derives
   `Clone` via tuple) or add a `FieldKey` wrapper mirroring `MethodKey` if
   the extra key clone per insert becomes visible. Bound it like the method
   cache (e.g. `4096`).
4. **Stats** — the per-map `Cell<u64>` fields (`class_hits`, `method_hits`,
   ...) can be dropped and `Vm::CacheStats` filled from the cache
   `stats()` snapshots, mapping `hits`/`misses` (and optionally `evictions`)
   into the existing public struct without changing its shape.
5. **Resource lookups** — anywhere the VM resolves resource ids (`res.rs`
   values, theme attrs) a `ResourceCache<T>` keyed by id can front the parse;
   values are cloned out because the borrow is behind a `RefCell`.

Semantics to keep in mind when adopting:

- Recency is updated on hits, so the caches are `&mut self`; `RefCell`
  borrows must be short-lived (never held across `resolve_*_uncached`).
- `resize(0)` or capacity 0 disables caching while keeping stats working,
  which gives tests a clean way to compare cached and uncached runs.
- `evictions` gives a direct signal for tuning capacity: if it climbs at a
  steady rate while hit rate is flat, the cache is too small; if hit rate is
  already high at small capacity, shrink it.
- Use `Slru` instead of `Lru` if profile data shows a long tail of one-off
  method lookups evicting hot framework methods; `Slru` exposes the same
  `get`/`put`/`stats` surface for a drop-in swap.
- Everything is single-threaded (`&mut self`, no atomics/locks); `Vm` is not
  shared across threads today, and the caches carry no interior mutability
  of their own.
