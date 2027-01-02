# XML layout inflation + resources.arsc support matrix

Files: `src/layout_xml.rs`, `src/res.rs`, `src/inflater.rs`,
`tests/layout_next.rs`, this note. No changes to `vm.rs`, `lib.rs`,
`Cargo.toml`, framework stubs, or existing fixtures/tests.

## AXML reading (`src/layout_xml.rs`)

- **Resource map**: the `RES_XML_RESOURCE_MAP_TYPE` (0x0180) chunk is now
  parsed. Attribute names come from the string pool, and when an APK strips
  them (`--collapse-resource-names` style, empty name string) the parser
  recovers the local name from the resource map using a built-in table of
  standard `android:` attribute ids (`android_attr_name`/`android_attr_id`).
- **Value types decoded into `AttrValue`** (no new enum variants, keeping
  existing callers/tests source compatible):
  | AXML type | `AttrValue` |
  | --- | --- |
  | `TYPE_STRING` (0x03) | `Str` |
  | `TYPE_REFERENCE`/`TYPE_DYNAMIC_REFERENCE` | `Ref(id)` |
  | `TYPE_ATTRIBUTE`/`TYPE_DYNAMIC_ATTRIBUTE` (`?attr/...`) | `Str("?0x<attrId>")` |
  | `TYPE_DIMENSION` (0x05) | `Str("16dp")` / `"14sp"` / `"10px"` / `pt`/`in`/`mm` |
  | `TYPE_FLOAT` (0x04) | `Str("1.5")` |
  | `TYPE_INT_DEC`/`TYPE_INT_HEX`/`TYPE_INT_COLOR_*`/other ints | `Int` |
  | `TYPE_INT_BOOLEAN` | `Bool` |
  | anything else | raw string when present, else `Other` |

## resources.arsc (`src/res.rs`)

### Multi-config qualifier selection

Each type chunk's `ResTable_config` is parsed into `ResConfig` (orientation,
density, `uiMode` night bits, `smallestScreenWidthDp`, `screenWidthDp`,
`screenHeightDp`, plus the remaining fields used to reject configs carrying
qualifiers this runtime does not model: mcc/mnc, locale, touchscreen, keyboard,
navigation, screen size, SDK version, screen layout, color mode).

`DeviceConfig` is the query:

```rust
pub struct DeviceConfig {
    pub orientation: u8,               // 1 portrait, 2 landscape, 0 unspecified
    pub density_dpi: u16,              // 160 mdpi, 320 xhdpi, 480 xxhdpi, 0 default
    pub smallest_screen_width_dp: u16, // sw600dp etc.
    pub screen_width_dp: u16,
    pub screen_height_dp: u16,
    pub night: Option<bool>,           // uiMode & 0x30
}
```

Selection rules:

- Default `DeviceConfig` keeps the legacy behaviour: the default-config chunk
  wins; otherwise the first stored candidate (used by `value`, `string`,
  `int`, `bool`, `raw`, `style_*`, `array*`, `layout_path`).
- Non-default queries: candidates must not carry unknown qualifiers, must match
  orientation/night exactly when qualified, and `sw`/`w`/`h` qualifiers must be
  `<=` the requested values. Among eligible candidates, more matched qualifier
  groups win, then larger `sw`, then density: exact > nearest above > nearest
  below. Ties keep file order; when nothing is eligible the first stored
  candidate is used.
- Applies to simple entries and bags (styles/arrays/plurals).

Config-aware API (existing names keep default-config behaviour and delegate):

- `value_for`, `string_for`, `int_for`, `bool_for`, `raw_for`,
  `dimension_raw_for`, `float_raw_for`, `color_for`
- `layout_path_for` (follows layout aliases: a layout entry that is a
  `TYPE_REFERENCE` to another layout)
- `array_for`, `array_values_for`, `string_array_for`, `int_array_for`,
  `plural_for`, `style_attr_for`, `style_entries_for`,
  `resolve_theme_attr_for`

### Values, bags, styles, attrs, plurals

- `color_for` resolves plain color/int entries and `ColorStateList` bags
  (default state `name == 0` wins, else first int item).
- `find(type_name, name)` looks up a resource id by type + entry name (used for
  `@style/...`, `@layout/...`, `@id/...`, `@attr/...` string references).
- `attr` type resources (empty complex entries) keep their names/type so
  `find("attr", name)` works for theme attribute ids.
- Plural bags: item names use the AOSP internal ids
  `ATTR_OTHER=0x01000004`, `ATTR_ZERO=0x01000005`, `ATTR_ONE=0x01000006`,
  `ATTR_TWO=0x01000007`, `ATTR_FEW=0x01000008`, `ATTR_MANY=0x01000009`.
  `plural_for(id, quantity, cfg)` selects `zero` for 0 (falling back to
  `other`), `one` for 1, otherwise `other`; references inside plural items
  resolve; missing categories fall back to `other` then the first string item.
- Style bags keep parent-chain resolution (`style_attr_for`,
  `style_entries_for`, `resolve_theme_attr_for`), including `?attr`
  indirections within the chain and `TYPE_REFERENCE` values resolved to the
  target's raw type/data.
- Free helpers: `complex_to_float`, `dimension_unit`, `dimension_to_px`,
  `dimension_px_round`, `dimension_string`, `float_string` (AOSP radix 0..3
  mantissa decoding, px/dp/sp/pt/in/mm, mdpi density 1.0).

## Inflater (`src/inflater.rs`)

### Device configuration + theme

- `inflate` reads `Configuration` from the context's
  `Resources.getConfiguration()` (orientation, densityDpi,
  smallestScreenWidthDp, screenWidthDp/screenHeightDp, uiMode night bits) and
  selects config-qualified resources accordingly.
- `inflate_with_config(vm, context, node, &DeviceConfig)` runs the same
  inflation with an explicit configuration (used by tests).
- Theme style chain (for `?attr`): `android:theme` attribute on a layout node
  (inherited by descendants) or, when absent, the launch activity's
  `android:theme` / `<application android:theme>` parsed from the manifest
  via the AXML reader. `@style/...` names and numeric ids are accepted.
- Node `style="@style/..."` acts as the defStyle: its effective entries
  (parent chain included) provide defaults for attributes the node does not set
  directly; a `defStyleAttr` attribute whose value resolves to a style id is
  also honoured. Direct node attributes always win.
- `?attr/name`, `?attr/0x...`, `?0x...` references (or a `Ref` whose target has
  type `attr`) resolve against the active theme chain with the selected
  config; unresolved theme references leave the attribute untouched.

### Attribute support

| Attribute | Behaviour |
| --- | --- |
| `id` | `Ref`/`Int`/`@id/name`/hex string → `setId` / `id` field |
| `text` | string/dimen/bool/int refs, ints, strings → `setText` |
| `hint` | string/int/bool refs, ints, strings → `setHint` |
| `textColor` | int literal, `#ARGB`, `@color` (incl. ColorStateList bags) → `setTextColor` |
| `textSize` | dimensions (`14sp`, `16dp`, ... compiled or literal), dimen refs, float → `setTextSize(F)` |
| `background` | `@color` (or `@color` ColorStateList) → `setBackgroundColor`; `@drawable` string/path → `setBackgroundResource` + `background` field; literal color/string |
| `gravity` | int/ref or `center`, `start`, `fill_horizontal`, `a\|b` names → `setGravity` |
| `visibility` | int/ref or `visible`/`invisible`/`gone` → `setVisibility` |
| `orientation` | int/ref or `horizontal`/`vertical` → `setOrientation` |
| `enabled`, `checked` | bool/int/string/bool-ref/integer-ref → setEnabled/setChecked (or fields) |
| `maxLines`, `singleLine`, `inputType`, `textAllCaps` | as before, now ref-aware; `singleLine` pins maxLines 1 |
| `padding`, `paddingLeft/Top/Right/Bottom`, `paddingStart/End`, `paddingHorizontal/Vertical` | literal dims and `@dimen` refs |
| `layout_width`, `layout_height` | `match_parent`/`fill_parent`/`wrap_content`, dims, `@dimen` refs, enum ints |
| `layout_weight` (and `weight` alias) | float literal/compiled `TYPE_FLOAT`/`@dimen`/float ref |
| `layout_margin`, `Left/Top/Right/Bottom`, `Start/End`, `Horizontal/Vertical` | dims and `@dimen` refs |
| `src` | value stored in `src` field; drawable-typed refs also call `setImageResource` |
| `text`/`hint`/`background` etc. with `@string/@bool/@integer/@dimen/@color` | resolved through the resource table with config selection |
| `style`, `defStyleAttr`, `android:theme` | see theme resolution above |

Dimension parsing understands suffixes: unitless/`px`, `dp`/`dip`, `sp`,
`pt`, `in`, `mm`; scaling uses the device density (`densityDpi / 160`, mdpi =
1.0, `getDimensionPixelSize` rounding).

### `<include>`, `<merge>`, layout aliases

- `<include layout="@layout/name">` resolves names via `Resources::find`,
  numeric/hex ids via `layout_path_for` (config-aware, follows layout alias
  references), and plain paths. `id`, `visibility`, and all `layout_*`
  attributes (width/height/margins/weight) on the `<include>` override the
  included root; other attributes stay ignored.
- `<merge>` inlines children into the parent; a top-level/standalone `<merge>`
  keeps the `FrameLayout` wrapper.
- Included layouts are loaded from the attached APK; nested includes are
  capped at depth 32.

## Tests (`tests/layout_next.rs`)

New test helpers build binary AXML layouts and `resources.arsc` tables in
memory (dimensions, floats, colors, `?attr`, resource map with stripped attr
names; multi-config type chunks, style/attr/array/plural bags; temp APK zips).

Covered:

- AXML decoding of compiled value types and stripped attribute names via the
  resource map.
- All standard attributes applied from compiled AXML (text, textSize,
  textColor, gravity, maxLines, visibility, layout params, weights, margins,
  padding, checked).
- Resource refs: string/dimen (dp & sp)/color (plain + ColorStateList)/bool/
  integer; style parent chains; `style` defStyle defaults with direct
  attributes winning; `android:theme`, manifest-free theme resolution via
  `?attr/name` and `?0x...` forms; built-in attribute id fallback.
- Multi-config selection: default/port/land/night/sw600dp/combined qualifiers,
  density exact/near (mdpi/hdpi/xhdpi/xxhdpi), layout path selection, and
  config-aware `<include>` loading plus `layout_*` overrides.
- Arrays (string/int), plural quantities (0/1/n), attr type lookups and style
  resolution, plus the existing `layout_demo.apk` fixture inflating and
  resolving string refs.

Run:

```
cargo test --test layout_next --test layout_xml --test inflater --test inflater_attrs \
  --test inflater_refs --test inflater_include --test resources --test resources_m3 \
  --test m3_apk --test m3_final --test m4_measure --test m5_apk \
  --test layout_inflater_native --test m6_theme
```

## Known limits

- Locale/mcc/kn/other unmodelled qualifiers are treated as non-matching; if
  no unqualified candidate exists the first stored chunk is used as fallback.
- Configuration comes from the context's `Configuration` fields (density used
  for dp/sp conversion; fontScale is assumed 1.0, xdpi assumed 160 × density).
- Drawable XML/shape/state-list rendering is not synthesized; drawable
  references are stored/called through `setBackgroundResource`.
- `layout_gravity`, `textStyle`, `theme` attribute-based `obtainStyledAttributes`
  on the Java side remain outside this change (Java stubs already bridge
  `Resources.Theme`/`TypedArray` from the same resource data).
