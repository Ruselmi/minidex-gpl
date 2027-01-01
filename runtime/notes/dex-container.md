# DEX v041 container layout and parser fix

Fixture: `runtime/../out/image17/system/framework/classes.dex` (74,231,796 bytes,
9 logical DEX entries, 66,776 class defs, `container_size` = sum of entry
`file_size`, each entry `header_offset` = its container start offset).

## Actual layout (from D8 `--min-api 37`)

All offsets in every entry are **container-absolute**, not relative to the
entry start:

- Header table offsets (`map_off`, `type_ids_off`, ..., `class_defs_off`) point
  into the container. Entry 1 starts at `0x5e7b14`, and its `type_ids_off` is
  `0x5e7b8c` = entry start + `0x78`.
- Map items, proto `parameters_off`, class_def `class_data_off` and
  `static_values_off`, encoded method `code_off`, and call-site item offsets are
  all container-absolute too.
- `string_ids_off` = `0x2f60b94` and `string_data` = `0x36083cc` are **shared**
  by all 9 entries and live inside entry 8's span. `string_ids_size` = 541,676
  in every entry.
- Container entry headers have `data_size = data_off = 0`.
- Single-file v041 fixtures (e.g. `hello41.dex`) have `container_size ==
  file_size`, `header_offset == 0`, and all offsets already local.

## Fix in `src/dex.rs`

`Dex::parse_container` now rebases each v041 container entry into a
self-contained `Dex` buffer (`rebase_v41_entry`):

1. Body stays entry-relative: header offsets, map item offsets, proto
   `parameters_off`, class-def `class_data_off`/`static_values_off`, call-site
   offsets, and `code_off` values are rebased by subtracting the entry start.
   Class data blobs are re-encoded because uleb128 `code_off` lengths change
   after rebasing.
2. Shared string tables: if `string_ids`/`string_data` lie outside the entry
   span, the string-id table and string-data region are copied to the end of
   the buffer and their offsets rewritten. Entry 8's in-span string tables are
   rebased in place.
3. The original absolute header stays at bytes `0..0x78` so existing
   container-view helpers (notably `tests/platform_dex.rs`, which overlays
   `dex.data[..0x78]` onto the full container) keep working. The rebased header
   is appended before an 8-byte `MDXLOC41` marker; `Dex` header accessors read
   it through `hdr_u32` when the marker is present. Single-file v041 DEX with
   local offsets is returned unchanged without a marker.

## Verification

- `tests/dex_container.rs` indexes all 66,776 classes in every logical DEX,
  finds `Landroid/app/Activity;`, checks `onCreate`/superclass and `Log.i`
  method keys, and decodes code items from every entry.
- `cargo test` is green, including `tests/hello.rs` (platform test),
  `tests/platform_dex.rs`, and `tests/opcodes_extra.rs`.
