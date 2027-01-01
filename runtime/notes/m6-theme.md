# M6.4 Theme/style and typed attribute resolution

Files changed: `src/res.rs`, `framework/src/android/content/res/Resources.java`,
`framework/src/android/content/res/TypedArray.java`,
`framework/android_stubs.jar` + `framework/android_stubs.dex` (rebuilt javac
`--release 8` + D8 `--min-api 37`), `tests/m6_theme.rs`,
`tests/java_src/m6_theme/**`, `tests/fixtures/m6_theme.apk`,
`scripts/build_m6_theme_apk.py`, this note.

## `src/res.rs`: styles, attrs and theme attribute lookup

Building on the existing bag parser (`ResTable_map_entry`: `parent` + item
list already preserved in `Bag`), new public API:

- `is_style(id) -> bool` — true when the id's type name is `style` and it has
  a bag entry (attr resources are stored as empty complex entries and are
  *not* styles).
- `style_attr(style_id, attr_id) -> Option<ResValue>` — raw item of an
  attribute in a style, walking the `parent` chain (child items win over
  parent ones; cycles and missing parents stop the walk). No reference
  resolution.
- `style_entries(style_id) -> Option<Vec<ResValue>>` — effective attribute
  map of a style (parent chain included, first definition wins), with
  `TYPE_REFERENCE` chains resolved to the target entry's raw
  `(data_type, data)` (colors, strings, dimensions, booleans, ints...) and
  `?attr/...` (`TYPE_ATTRIBUTE`) indirections resolved against the same style
  chain when possible (otherwise the `TYPE_ATTRIBUTE` item is kept for the
  caller to resolve). Each item's `name` is the attribute id.
- `resolve_theme_attr(style_id, attr_id) -> Option<ResValue>` — final typed
  value for one attribute after parent walk + reference + `?attr` resolution;
  `None` when the style does not define the attribute (or the id is not a
  style / a parent cycle is hit).
- `string_array(id)` on a `style`-typed bag returns the encoded style entries
  `attrId:dataType:data:text` (see the transport note below). Non-style bags
  keep the previous `TYPE_ARRAY` behaviour.

Limitations: only the first (default-config) bag per style id is used;
runtime resource overlays and `TYPE_DYNAMIC_*` ids are treated like their
static counterparts; `TYPE_NULL` items are dropped (and still shadow parent
definitions in `style_entries`).

## Stub theme bridge (`Resources.Theme` / `TypedArray`)

`Resources.Theme` now keeps an applied-style list (`applyStyle(resId, force)`:
later styles win; `setTo` copies the list) and resolves
`obtainStyledAttributes(attrs[, resid])` by merging the explicit `resid`
style (highest priority) with the applied styles newest-first, following
`TYPE_ATTRIBUTE` indirections across the merged map. `resolveAttribute`,
`resolveAttribute(..., boolean, boolean)` and `getColor(resId, default)` are
implemented on top of it; `obtainStyledAttributes(AttributeSet, attrs,
defStyleAttr, defStyleRes)` honours `defStyleRes` and `defStyleAttr` (when it
resolves to a reference to a style); the `AttributeSet` is still ignored
(inflater attributes are parsed on the Rust side).

`TypedArray` gained a typed constructor `TypedArray(int[] types, int[] data,
String[] strings)` and type-aware getters: `getInt`/`getColor`/
`getBoolean`/`getDimension`/`getDimensionPixelSize`/`getDimensionPixelOffset`
decode the stored data type (dimensions go through
`TypedValue.complexToFloat` / `complexToDimensionPixelSize`), `getString`/
`getText`/`getValue`/`peekValue`/`getType` expose the resolved entry, and
unresolved attrs are `TYPE_NULL` so every getter returns its default.
Legacy constructors behave as before (ints default to `TYPE_INT_DEC`).

### Transport note (gap)

`Vm::try_resources_native` (in `src/vm.rs`, outside this change) only lets
the Java stubs read the resource table through the existing typed getters.
To bridge style data without touching `vm.rs`, `Resources.getThemeStyleEntries`
calls `getStringArray(styleId)` and `res.rs` returns the encoded
`attrId:dataType:data:text` entries for `style`-typed bags. A production
follow-up would add a dedicated native (e.g. `Theme` hook in
`try_resources_native`) and drop the encoding; the Rust-side API
(`resolve_theme_attr`/`style_entries`) is unaffected by that swap.

## Fixture `m6_theme.apk`

Built by `scripts/build_m6_theme_apk.py` from `tests/java_src/m6_theme`:

- attr (0x7f01): `colorPrimary`, `textColor`, `textSize`, `isEnabled`,
  `title`, `divider` (empty complex entries, as aapt emits for plain attrs).
- color (0x7f02): `primary` `#FF1E88E5`, `accent` `#FF00C853`.
- string (0x7f03): `app_name` "M6 Theme", `title` "Theme Title".
- dimen (0x7f04): `text_size` 16dp.
- style (0x7f05):
  - `Theme.Base`: `textColor=@color/accent`, `isEnabled=true`,
    `title=@string/title`.
  - `Theme.AppCompat` (parent `Theme.Base`): `colorPrimary=@color/primary`,
    `textColor=@color/primary` (override), `textSize=@dimen/text_size`,
    `divider=?attr/colorPrimary`.
  - `Theme.Derived` (parent `Theme.AppCompat`): `isEnabled=false`.

`MainActivity.onCreate` applies `Theme.Base` + `Theme.AppCompat`, calls
`obtainStyledAttributes` for the seven attrs (including an undefined one),
`resolveAttribute`, a derived theme over the 3-level chain, and the explicit
`obtainStyledAttributes(styleId, attrs)` overload, then logs
`I/M6Theme: cp=ff1e88e5 tc=ff1e88e5 size=16 dim=16 en=true title=Theme Title div=ff1e88e5 missing=-1 has=true value=false type=0 attr=ff1e88e5 colorType=28`
and `I/M6Theme: ff1e88e5/Theme Title/false/ff00c853`.

## Tests

`tests/m6_theme.rs`:

- `style_and_attr_names_come_from_arsc`: names/types of attrs, colors, dimen,
  styles; `is_style` positive/negative.
- `resolve_theme_attr_follows_refs_parents_and_attr_refs`: direct ref,
  parent inheritance, child override, boolean, dimension, string ref,
  `?attr` indirection, 3-level chain + grandchild override, missing attr and
  non-style ids.
- `raw_style_attrs_and_effective_entries`: raw `style_attr`, merged
  `style_entries`, attr bags, encoded bridge payload.
- `fixture_obtain_styled_attributes_resolves_theme_values`: launches
  `m6_theme.apk`, checks the Activity summaries and logs, and calls
  `TypedArray.length/getColor/getString` from the host on the object returned
  by `Theme.obtainStyledAttributes`.

Run: `cargo test --test m6_theme --test android_resources --test resources_m3`
(plus `framework_expand*` / `android_resources_arrays` for regressions).
