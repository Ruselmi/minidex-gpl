# M7.3 parser fuzz / robustness tests

`tests/m7_fuzz.rs` adds deterministic fuzz tests for the existing runtime
parsers. Every mutant is generated from existing fixtures with a small
fixed-seed LCG, so runs are reproducible. Malformed input must return `Err`
(or be handled leniently by a deliberately lenient parser) and must never
panic; panics are caught with `catch_unwind` and reported with the
mutant label.

## API covered

| Parser | Entry point | Fixtures |
| --- | --- | --- |
| AXML manifest | `apk::parse_manifest` | `AndroidManifest.xml` from `demo.apk`, `m3.apk`, `m5.apk`, `m6_theme.apk` |
| Resource table | `res::parse_arsc` | `resources.arsc` from the same APKs |
| DEX container | `dex::Dex::parse_container` | `m6_jni.dex`, `classes*.dex` entries from `demo.apk`, `m3.apk`, `m5.apk` |
| ELF header | `apk::parse_elf_header` | synthetic ELF64 x86-64 header |
| APK archive | `apk::Apk::load` | mutated `demo.apk`, `m3.apk`, `m5.apk`, `m6_theme.apk` written to a temp dir |

For successful parses the tests also touch the returned values:
`Manifest` fields/components, `Resources` `ids`/`bag_ids`/`name`/`type_name`/
`value`/`string`/`layout_path`/`array`/`style_entries`/`style_attr` (capped),
`Dex` header counts + `string`/`type_name`/`method_name` (capped), and
`Apk::assets`/`native_libs`/`has_entry`.

The `apkrun`/`dexrun` binaries are not invoked: they are standalone `main`
programs with process/test output and no exposed library entry point, and
spawning them would slow the suite; `Apk::load` and `Dex::parse_container`
cover the same parsing paths in-process.

## Corpus generation

`Lcg` is a 64-bit LCG (`state = state * 6364136223846793005 + 1442695040888963407`)
seeded per fixture/round. Generators (`mutate`) cover:

- empty, 1-byte, 2/4/8/12/16/20/0x70/0x78-byte truncations and bad-magic copies;
- single/multi-bit flips;
- overwriting aligned-by-accident `u32`s with `0`, `1`, `0x7fffffff`,
  `0x80000000`, `0xfffffffe`, `0xffffffff`, `0xffff` or random words;
- random chunk overwrite, chunk duplication, random insertion, zeroed regions;
- magic-preserving random tails and pure random garbage of boundary sizes
  (0..2048 bytes).

The manifest/ARSC/DEX bases are mutated with 2 seeds x 25–60 rounds plus
edges and random garbage; ELF with 1 seed x 30 rounds; APK archives with
1 seed x 10 mutant files per fixture + edges. Total runtime is ~1.3 s.

## Results

`cargo test --test m7_fuzz --lib -j 1`:

- 42 library unit tests pass.
- 9 fuzz tests pass, 0 ignored. Both former crash repros are enabled as
  `dex_v41_container_header_edge_cases_rejected` and
  `dex_v41_map_count_oom_rejected` and assert `Err` on malformed input.
- Manifest, ARSC, ELF, APK-load fuzzing found no panics.
- The `Dex::parse_container` fuzz corpus now includes the v41 container path
  (no skip), and `dex_header_accessors_fuzz_from_fixtures` drives the
  structural walkers (`classes`, `static_values`, `proto_descriptor`,
  `code`, `method_handle`, `call_site`) on mutants.

`cargo test -j 1 --test m7_corpus --test m7_corpus_b --test dex_container
--test dex_encoded_values --test dexrun_cli`: all 17 tests pass.

## Fixed crashes (all in `src/dex.rs`)

### 1. Short v41 container headers

`Dex::parse_container` accepted `data.len() >= 0x70` and then read
`container_size`/`header_offset` at `0x70`/`0x74` for v41 headers of size
`0x78`. It now requires `data.len() >= 0x78` before reading those fields and
requires each v41 entry span to be at least `0x78` bytes. Truncated v41
headers (`0x70..=0x77`) return `Err` instead of panicking.

### 2. Unvalidated counts and allocations

All readers in `src/dex.rs` are bounds-checked:

- `rd_u16` / `rd_u32` return `Option` (slice `get`, no indexing); every
  caller handles the `None` case.
- `uleb` / `sleb` return `Option`, reject runs longer than 5 bytes, and stop
  at slice end instead of indexing past it. `decode_mutf8` bounds-checks
  truncated continuation bytes.
- `rebase_v41_entry`: `map_n <= (fs - map_off - 4) / 12`, map item / call
  site / proto / class-def table extents are validated with checked
  arithmetic, and shared string table sizes are bounded by the container
  length before `reserve` (`string_ids_off + 4 * string_ids_size <=
  container.len()`).
- `read_encoded_fields` / `read_encoded_methods` return `Result` errors
  when `count` exceeds `remaining/2` or `remaining/3` bytes; `class_data_at`
  maps errors to the default `ClassData`.
- `map_items` caps the count by remaining bytes; `method_handle`,
  `encoded_value`, `static_values`, `call_site`, and `code` use checked
  reads/offsets (including `size == i32::MIN` and `insns_size` bounds);
  `classes()` caps the class-def count by the table bytes present.
- Public accessor signatures are unchanged; malformed data yields empty
  strings / `None` / default values instead of panics, while
  `Dex::parse_container` returns `Err` for malformed containers.

### 3. Related lazy-walker allocation

`read_encoded_fields` / `read_encoded_methods` previously called
`Vec::with_capacity(count)` with ULEB counts from class data (36GB abort
observed with `class_at`/`class_data_at` deep-walk fuzzing). With bounds
from the remaining slice and `Result` errors, the structural walkers are
safe to fuzz and are now included in `dex_header_accessors_fuzz_from_fixtures`.
