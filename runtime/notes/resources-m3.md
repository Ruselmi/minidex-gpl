# Resources API expansion (M3)

Files: `src/res.rs`, `tests/resources_m3.rs` (no other files touched).

## Parser changes in `src/res.rs`

- Package parsing now reads the `typeStrings` (offset 268) and `keyStrings`
  (offset 276) string pools from the `RES_TABLE_PACKAGE_TYPE` header, so each
  resource id is annotated with its entry name and resource type name.
- Complex entries (`ENTRY_FLAG_COMPLEX`, non-compact) are no longer skipped.
  They are parsed as `ResTable_map_entry`: `parent` at offset 8, item count at
  12, followed by `count` 12-byte `ResTable_map` records (`name: u32`,
  `Res_value { size, res0, dataType, data }`). Stored in
  `Resources::bags: HashMap<u32, Vec<Bag>>`; default-config bags are ordered
  first just like simple values.
- Compact entries now take the entry key from the packed u16 at offset 0 (was
  previously misread as part of the value), so names work for compact entries.
- Config selection: default-config chunks are still inserted at the front of
  the candidate list per id and non-default configs append in file order, so
  lookups prefer the default configuration and otherwise fall back to the
  first available. Covered by a test where the default chunk appears *after*
  a qualified config in the file.
- Simple value parsing unchanged; `TYPE_NULL` still skipped; `has()`/`ids()`
  remain simple-entry only to keep existing behavior and tests intact.

## New public API

- `ResValue { name: u32, data_type: u8, data: u32 }` and `Bag { parent, items }`.
- `name(id) -> Option<String>`, `type_name(id) -> Option<String>`.
- `bag_ids()`, `has_bag(id)`.
- `raw(id) -> Option<(u8, u32)>` (follows reference chains), `dimension_raw(id)`,
  `float_raw(id)`.
- `array(id) -> Option<Vec<ResValue>>` (follows a reference to a bag),
  `array_values(id) -> Option<Vec<Value>>`, `string_array(id)`,
  `int_array(id)`.
- Existing `string`, `int`, `bool`, `value`, `layout_path`, `ids`, `has`
  unchanged. `value()` / `string()` etc. still return `None` for pure bags.

## Notes / limitations

- Arrays are not distinguished by an explicit type tag in the chunk; any bag
  is exposed via `array()`. Callers that need `TYPE_ARRAY` specifically should
  check `type_name(id)` (e.g. `array`, `string-array`, `integer-array`) or the
  bag `parent` field.
- `array_values` resolves reference items through the normal resolver; skipped
  items (null/reference 0) become `Value::Other`.
- No `Value` variants were added (dimensions/floats stay `Value::Other` with
  raw accessors) to avoid touching `vm.rs`/`inflater.rs` matches.

## Tests

`cargo test --test resources_m3 --test resources --test android_resources`:

- resources_m3: 5 passed (names/types, arrays/bags, raw dimension + bool,
  default-config preference, real `C:\Users\rusel\.capy\work\di_test.apk`
  names/bags/arrays when present).
- resources: 4 passed.
- android_resources: 4 passed.
