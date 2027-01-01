# Inflater resource references

`src/inflater.rs` now resolves `AttrValue::Ref(id)` through `Vm::resources()`
when one is attached (`Vm::attach_resources`):

- `android:text`: `Ref` -> `Resources::string(id)`; `Int` -> decimal string;
  `Str` unchanged. Unresolvable refs leave the text untouched.
- padding/dimension attributes (`padding`, `paddingLeft/Top/Right/Bottom`,
  `paddingStart/End`, `paddingHorizontal/Vertical`): `Ref` is used only when
  `Resources::value(id)` is `res::Value::Int`; otherwise the attribute falls
  back to its previous behavior (no padding applied).
- `android:id`: `Ref` still maps straight to the view id (never looked up).
- `android:textColor`: int literals, `#RRGGBB`/`#AARRGGBB` strings, and color
  `Ref`s resolving to an int call `setTextColor(I)` (falls back to a
  `textColor` field).
- `android:background`: `Ref` resolving to an int calls `setBackgroundColor(I)`
  (falls back to a `backgroundColor` field); a ref resolving to a string is
  stored in the `background` field; literal ints/hex colors work the same.

Tests: `tests/inflater_refs.rs` builds `Resources` by parsing
`tests/fixtures/layout_demo.apk`'s `resources.arsc`, attaches it to a `Vm` with
`STUB_DEX`, and verifies `AttrValue::Ref(0x7f010000)` resolves a `TextView`'s
text to `"Layout Hello"`, ids from refs remain set, and unresolved refs or a VM
without resources keep the old fallbacks. Run with:

```
cargo test --test inflater_refs --test inflater --test android_layout
```
