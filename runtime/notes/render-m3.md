# Renderer M3: richer view annotations

`src/render.rs` now probes each stub view for more state before emitting its
line/`<div>`. All probes go through `call_optional`, so a method that the
stub class does not define (e.g. `getOrientation` on a plain `ViewGroup`) is
simply skipped instead of failing the render.

## Text format

`Class[#id] [[flags]] [hint="..."] ["text"]`, one line per visible node,
two-space indent per depth, `MAX_DEPTH = 128` unchanged.

| Source | Probe | Text | HTML |
| --- | --- | --- | --- |
| TextView / Button label / EditText value | `getText()Ljava/lang/String;` | `"..."` (existing) | escaped body text |
| EditText hint | `getHint()` as `CharSequence` or `String` | `hint="..."` when non-empty | `data-type="edit" data-hint="..."` |
| CheckBox state | `isChecked()Z` | `[checked]` / `[unchecked]` | `data-type="checkbox" data-checked="true|false"` |
| GONE | `getVisibility()I` == 8 | node skipped (existing) | node skipped |
| INVISIBLE | `getVisibility()I` == 4 | `[invisible]` | `data-visibility="invisible"` |
| ViewGroup orientation | `getOrientation()I` == 0 (horizontal) | `[horizontal]` | `data-orientation="horizontal" style="display:flex;flex-direction:row"` |
| Empty ViewGroup | `getChildCount()I` == 0 | `[0 children]` | `data-children="0"` |

Quoting in text (`quote_text`) and HTML escaping (`escape_html`) are applied
to every new string (hint, text, attribute values), and the only HTML extra
attributes that can follow `class=`/`data-id=` are the ones above.

## Compatibility note

`tests/render.rs` (demo.apk and the nested tree) plus `tests/android_layout.rs`
assert exact equality on the *default* shape: a visible, vertical
`LinearLayout` with children, and a plain `TextView`/`Button` with text.
To keep those green without touching files outside this task, annotations are
emitted only for state that differs from that default:

- orientation is shown only when horizontal (vertical is the stub default and
  the HTML block default, so no style is needed);
- child count is spelled out only for empty containers, since a non-empty
  container's children are already in the tree;
- visible (0) is left implicit; only invisible (4) is annotated, GONE (8) is
  skipped.

If exact assertions in those tests are ever relaxed, dropping the gates would
let every `ViewGroup` carry `[vertical, N children]` and a
`data-orientation="vertical"` style.

## Tests

`tests/render_m3.rs` builds EditText / CheckBox / invisible / empty-group nodes
directly against `STUB_DEX`, checks escaping of a hint containing `<`, `&`,
and drives the inflated `layout_demo.apk` through `AppSession` to verify the
legacy default render still matches and that flipping the root to horizontal
adds the orientation annotation in both text and HTML.

Verified with:
`cargo test --test render_m3 --test render --test apkrun_cli` (all pass), plus
`--test android_layout --test android_layout_interact --test showcase_apk`.
