# Platform DEX smoke test (`tests/platform_dex.rs`)

Verified with:

```
cargo test --test platform_dex -- --nocapture
```

Result: `1 passed; 0 failed` (including the file-existence skip path).

## Fixture location

The task path `../../out/image17/system/framework/classes.dex` relative to
`runtime/` does not exist in this worktree (it would resolve to the jam folder's
root, outside the repo). The image lives one level up, at
`runtime/../out/image17/system/framework/classes.dex` (74,231,796 bytes, matches
`out/image17/platform.json`: `logical_dex: 9`, `classes: 66776`). The test checks
the specified path first, then this repo-local path, and skips (passes with a
note on stderr) only if neither exists.

## Timings (debug profile)

| Step | Time |
| --- | --- |
| `fs::read` 74,231,796 bytes | 29–33 ms |
| `Dex::parse_container` (9 logical DEX) | 19–23 ms |
| Index 66,776 class descriptors via `class_at` | ~680–810 ms |
| Whole test (incl. class/method lookups) | 0.92–1.13 s |

Per-logical-DEX header counts (all `version == 41`):

| # | bytes | strings | types | protos | fields | methods | classes |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | 6,191,892 | 541,676 | 10,794 | 15,458 | 54,237 | 65,536 | 8,180 |
| 1 | 6,242,780 | 541,676 | 8,430 | 12,291 | 28,253 | 65,233 | 6,730 |
| 2 | 6,840,284 | 541,676 | 10,167 | 14,928 | 40,234 | 65,296 | 8,070 |
| 3 | 5,841,948 | 541,676 | 10,245 | 12,816 | 34,427 | 65,528 | 8,397 |
| 4 | 5,988,560 | 541,676 | 12,100 | 15,243 | 41,132 | 65,374 | 9,573 |
| 5 | 5,803,440 | 541,676 | 8,095 | 13,837 | 27,041 | 64,121 | 5,975 |
| 6 | 6,147,392 | 541,676 | 9,751 | 13,267 | 33,487 | 65,526 | 7,027 |
| 7 | 6,622,836 | 541,676 | 9,622 | 13,351 | 37,927 | 65,207 | 7,461 |
| 8 | 24,552,664 | 541,676 | 5,976 | 10,163 | 17,298 | 48,953 | 5,363 |

Sum of `class_def_count` = 66,776; all 66,776 descriptors are unique.

## Verified class and method presence

- `Landroid/app/Activity;` — 443 methods, super `Landroid/view/ContextThemeWrapper;`
  - `Landroid/app/Activity;->onCreate(Landroid/os/Bundle;)V`
- `Landroid/os/Handler;` — 64 methods, super `Ljava/lang/Object;`
- `Landroid/content/Context;` — 244 methods, super `Ljava/lang/Object;`
  - `Landroid/content/Context;->getPackageName()Ljava/lang/String;`
- `Landroid/view/View;` — 1,186 methods, super `Ljava/lang/Object;`
  - `Landroid/view/View;->findViewById(I)Landroid/view/View;`
- `Landroid/util/Log;` — 30 methods, super `Ljava/lang/Object;`
  - `Landroid/util/Log;->i(Ljava/lang/String;Ljava/lang/String;)I`

## Parser anomalies found

1. **v041 container offsets are container-absolute, but `Dex::parse_container`
   slices each entry without rebasing.** The 9 entries produced by D8
   (`dexContainerExperiment`, `--min-api 37`) form one address space. For
   example, all 9 headers carry `string_ids_off = 0x2f60b94` (49,679,252) and
   `string_ids_size = 541676`; that offset is past entry 0's `file_size`
   (6,191,892) and points into the shared string-id pool near the end of the
   container (inside entry 8's span). Entry 1's `type_ids_off = 6,192,012` =
   entry 1 start (6,191,892) + 0x78, again container-absolute.
   Consequence: the sliced `Dex` values returned by `parse_container` cannot
   resolve any table. Calling `class_at(0)` on entry 0 panics in
   `src/dex.rs:13` (`rd_u32`: index 50,228,576 out of bounds for a 6,191,892
   byte slice) from `type_name(6)` → `string(...)` → `string_ids_off`.
   The smoke test therefore builds a public-API view: copy the full container
   and overlay the entry's 0x78-byte header (`Dex { data, version }` fields are
   public), after which `class_at`, `find_method_in`, and `method_key` work.
   A proper fix belongs in `src/dex.rs`: either retain a container base offset
   on `Dex` or rebase offsets when slicing (not edited here).
2. All 9 entries share one string table (`string_ids_size = 541676`,
   `string_ids_off = 0x2f60b94`); strings are not per-entry.
3. Container entry headers have `data_size = 0` and `data_off = 0` (bytes
   0x68/0x6c), i.e. not populated in this format.
4. Entry 8 is anomalously large (24.5 MB vs ~6 MB for others) because the
   shared string-id table and string data live in its span; its own class count
   is only 5,363.
5. Several entries have `method_count` at or near the 65,536 (u16 index)
   ceiling (65,536 exactly in dex 0), worth watching if methods are appended.
6. No other structural issues: container `file_size` sum equals
   `container_size` (74,231,796) and `header_offset` chain is valid.
