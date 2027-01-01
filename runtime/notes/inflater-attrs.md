# Inflater attribute expansion

`src/inflater.rs` now applies a wider set of layout attributes when inflating
`LayoutNode` trees (all names accept the plain or `android:`-prefixed form):

- `hint` (EditText): calls `setHint(CharSequence)` (String overload tried
  next); falls back to a `hint` string field when the widget has no setter.
  String refs resolve through `Resources::string`.
- `checked` (CheckBox): calls `setChecked(Z)`; falls back to a `checked` int
  field. Bool/int/string values and bool/int refs resolve.
- `gravity`: calls `setGravity(I)` (TextView); widgets without a setter such as
  `View` store a `gravity` field. Accepts ints, int refs, and Gravity names
  (`center`, `center_horizontal`, `left`, `top`, `fill`, ...) including `|`
  combinations.
- `maxLines`: calls `setMaxLines(I)`; fallback `maxLines` field.
- `singleLine`: calls `setSingleLine(Z)` and also pins `maxLines` to 1 when
  true (the EditText stub's `setSingleLine` is a no-op). Fallback
  `singleLine` + `maxLines` fields.
- `textAllCaps`: stores an `allCaps` int field; when true it calls
  `setAllCaps(Z)` if present, otherwise uppercases the current text via
  `getText`/`setText`. Applied after the loop so it sees `text`.
- `inputType`: calls `setInputType(I)`; fallback `inputType` field.
- `src` (ImageView): stored as a `src` field only (`Ref` keeps its resource id
  as an int; strings stay strings) -- never resolved.
- `layout_width` / `layout_height` / `layout_weight` / `layout_margin*`:
  construct a `ViewGroup$LayoutParams` (or `ViewGroup$MarginLayoutParams` when
  any margin is present) with the resolved width/height (`match_parent`/
  `fill_parent` -> -1, `wrap_content` -> -2, otherwise dimension parsing),
  call `setMargins(IIII)` for margins, store `layout_weight` as a float in the
  params' `weight` field, then call `View.setLayoutParams`. If any of that
  fails, fallback fields are stored on the view itself: `layoutWidth`,
  `layoutHeight`, `layoutWeight` (float), and `marginLeft/Top/Right/Bottom`.
  Margin refs/dimensions resolve through `as_int`.

Ref handling: `as_int`, `as_bool`, `as_f32` follow `AttrValue::Ref` through
`Vm::resources()` (`res::Value::Int`/`Bool`), and `hint`/`text` string refs use
`Resources::string`. Unresolvable refs leave the attribute untouched.

Tests: `tests/inflater_attrs.rs` inflates literal `LayoutNode`s built on
`STUB_DEX` and asserts via stub getters (`getHint`, `isChecked`,
`getMaxLines`, `getText`, `getLayoutParams`) and object fields (LayoutParams
width/height/margins/weight, `src`, `gravity`, `allCaps`), plus ref resolution
using `tests/fixtures/layout_demo.apk`'s `resources.arsc`.

Run:

```
cargo test --test inflater_attrs --test inflater --test inflater_refs --test android_layout
```
