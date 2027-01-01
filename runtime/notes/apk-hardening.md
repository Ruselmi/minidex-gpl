# APK / AXML parser hardening

Hardened `src/apk.rs` for review-m2 H3: malformed AndroidManifest AXML now
returns `Err(String)` everywhere instead of panicking on unchecked indexing or
slicing. Valid manifests parse identically (the existing `apk` unit tests and
`tests/apk_manifest_edge.rs` stay green).

## Changes in `src/apk.rs`

- `rd16`/`rd32` are now checked (`Option<u16>`/`Option<u32>`), so every header,
  pool, element, and attribute field read bounds-checks and maps the failure to
  a descriptive error string.
- `utf8_len` returns `Option<(usize, usize)>`; it no longer indexes past the
  slice for a two-byte length prefix at the end of the pool.
- `parse_string_pool` validates the chunk header (`hsize` in `28..=size`,
  `strings_start <= size`) and performs all offset/count arithmetic with
  `checked_*`. Offsets must fall inside the chunk; each UTF-8/UTF-16 string's
  length and payload must stay inside the chunk. Out-of-range relative offsets
  (the `badpool_utf8.apk` repro) return `string pool string truncated`.
  Invalid UTF-8 and unpaired UTF-16 surrogates are rejected instead of being
  lossily replaced (`string pool invalid utf8` / `string pool invalid utf16`).
- `parse_start_element` takes the chunk end and bounds every header and
  attribute read to it (previously only `d.len()`). `attributeSize < 20`,
  overflowing attribute offsets, and attribute counts beyond the chunk return
  `attribute truncated`.
- `parse_manifest` validates the document total size (`total < 8` or
  `total > data.len()` is an error) and every chunk header (`size >= 8`,
  `8 <= headerSize <= size`, chunk fully inside the document). It no longer
  stops silently at a malformed chunk. The end-element (`0x0103`) branch
  requires the chunk to cover the name index at offset 20 (`off + 24 <=
  chunk_end`) instead of reading `off + 20` unchecked.
- Out-of-range string indices in element/attribute names still resolve to the
  empty string (lenient, non-panicking) to keep edge-manifest behavior stable.

New error strings: `manifest header truncated`, `manifest truncated`,
`manifest chunk header truncated`, `manifest chunk header size out of range`,
`manifest chunk out of range`, `end element truncated`,
`string pool header size out of range`,
`string pool strings_start out of range`, `string pool invalid utf8`,
`string pool invalid utf16`.

## Fixtures and tests

`scripts/build_bad_axml_apks.py` generates `tests/fixtures/bad_axml_*.apk`:

| Fixture | Malformed aspect | Expected error |
| --- | --- | --- |
| `bad_axml_utf8_oob_offset.apk` | UTF-8 pool offset `0xffff` (review H3 repro) | `string pool string truncated` |
| `bad_axml_utf8_oversize_len.apk` | UTF-8 byte length past chunk | `string pool string truncated` |
| `bad_axml_utf8_split_len.apk` | two-byte UTF-8 length split at EOF | `string pool string truncated` |
| `bad_axml_utf8_invalid.apk` | invalid UTF-8 bytes in a string | `string pool invalid utf8` |
| `bad_axml_utf16_unpaired.apk` | unpaired UTF-16 surrogate | `string pool invalid utf16` |
| `bad_axml_utf16_oversize_len.apk` | long UTF-16 string length past chunk | `string pool string truncated` |
| `bad_axml_pool_count_huge.apk` | string count `0xffffffff` | `string pool offsets out of range` |
| `bad_axml_pool_strings_start_oob.apk` | `stringsStart` past chunk | `string pool strings_start out of range` |
| `bad_axml_pool_bad_hsize.apk` | string pool `headerSize` 12 | `string pool header size out of range` |
| `bad_axml_pool_string_at_end.apk` | string offset at chunk end | `string pool string truncated` |
| `bad_axml_manifest_truncated.apk` | document total larger than bytes | `manifest truncated` |
| `bad_axml_header_total_zero.apk` | document total 0 | `manifest header truncated` |
| `bad_axml_chunk_size_zero.apk` | chunk size 0 | `manifest chunk header size out of range` |
| `bad_axml_chunk_out_of_range.apk` | pool chunk past document total | `manifest chunk out of range` |
| `bad_axml_end_elem_truncated.apk` | end-element chunk size 8 (review H3) | `end element truncated` |
| `bad_axml_start_elem_truncated.apk` | start-element chunk truncated to 16 bytes | `start element truncated` |
| `bad_axml_attr_size_zero.apk` | `attributeSize` 0 with one attribute | `attribute truncated` |
| `bad_axml_attr_truncated.apk` | attribute table cut off | `attribute truncated` |
| `bad_axml_attr_count_huge.apk` | attribute count `0xffff` | `attribute truncated` |
| `bad_axml_end_elem_name_oob.apk` | end-element string index past pool | `Ok` (name resolves to `""`) |

`tests/apk_axml_robust.rs` checks each fixture via both `Apk::load` and
`parse_manifest`, then adds non-fixture robustness tests:

- `every_truncated_prefix_is_rejected`: every prefix of a valid manifest is
  `Err`; the full manifest parses with the expected fields.
- `arbitrary_byte_corruption_never_panics`: single-byte fills and 32-bit word
  overwrites at every position never panic.
- `valid_utf8_pool_manifest_still_parses`: valid UTF-8 string pool (including a
  2-byte length prefix for a 200-character label) still parses.
- `header_and_chunk_edge_cases`: empty/short input, zero total, trailing junk,
  and `0xffffffff` document total.

Regenerate fixtures with:

    python scripts/build_bad_axml_apks.py

Targeted verification:

    cargo test --test apk_axml_robust --test apk_manifest_edge --lib
    3 + 6 + 7 passed, 0 failed

Full `cargo test --no-fail-fast`: all APK/AXML/resource/layout/render tests
pass. Unrelated failures at the time of writing come from concurrent edits in
`tests/arrays.rs`, `tests/reflect_array.rs`, and `tests/vm_correctness.rs`
(`array.new-instance` / VM work), not from `apk.rs`.
