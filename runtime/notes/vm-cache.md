# VM resolution caches

The interpreter previously re-scanned every logical DEX for each class,
method, and field reference. `Dex::find_class` parses every class definition,
so a single `resolve_method` on a large platform dex cost thousands of
`class_at` parses per invocation. `resolve_field` did the same walk for every
`iget`/`sget`.

## Changes (`src/vm.rs`)

- `class_cache: RefCell<HashMap<String, Option<(usize, ClassInfo)>>>`
  backs `find_class_any`, keyed by descriptor. The first Dex containing the
  descriptor wins, matching the old cross-Dex scan; misses (including absent
  classes) are cached too.
- `method_cache: RefCell<HashMap<(class, name, proto), Option<(dex_idx,
  method_idx, code_off, declaring_class)>>>` backs `resolve_method`, caching
  both hits and unresolved lookups. The uncached path now uses
  `find_class_any` instead of its own Dex scan.
- `field_cache: RefCell<HashMap<(decl_class, name, ftype, is_static),
  (owner, key)>>>` backs `resolve_field`, caching the resolved owner class and
  static-field key.
- Values stored in caches are owned (`String`, `ClassInfo`, indices) so no
  borrow of Dex data escapes. The Dex set is fixed at `Vm::new`, so cache keys
  cannot go stale.
- `Vm::cache_stats()` returns `CacheStats` with hit/miss counters for each
  cache, used by `tests/vm_cache.rs`.

## Measurements (debug profile, this machine)

- `cargo test --test deviceinfo_smoke` (real DeviceInfo release APK):
  - before caches: did not finish within a 615 s timeout (killed).
  - after caches: 57.04 s (test body), >10x faster.
- `cargo test --test vm_cache`: 4 tests, 0.35 s total.
  - 3000 repeated calls to `VmFix.nullString`: `method_misses = 1`,
    `method_hits = 2999`, `class_misses = 1`.
  - repeated `VmFix.note` calls: 500+ method cache hits; class cache reused.
  - full `VmFix.main` run yields non-zero field, method, and class hits, and
    is byte-for-byte identical across two runs.
  - two-Dex `Main`+`Helper` fixture still resolves `helper=42`.

## Tests

`tests/vm_cache.rs` adds the cache-hit and repeatable-semantics coverage above.

## Test suite status

`cargo test --no-fail-fast` run: every VM, multi-dex, platform_dex, container,
and framework/render test passed. One unrelated target, `inflater_attrs`
(2 attribute semantics assertions: `textAllCaps` and fallback hint), failed
while another agent was editing inflater/resource code; it does not exercise
the VM resolution caches.
