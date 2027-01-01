# Inflater `<include>` and `<merge>` support

`src/inflater.rs` now handles the two Android layout special tags while
inflating a `LayoutNode` tree:

- **`<include layout="@layout/name">`**: the `layout` attribute accepts
  `AttrValue::Ref(id)` (resolved through `Resources::layout_path`), a numeric
  id (`Int`, decimal string, or `0x...` string), or a string path
  (`res/layout/foo.xml` or `@layout/foo`, the latter looked up by resource
  type/name). The referenced layout is read through the attached APK
  (`vm.apk().read(path)`) and parsed with `layout_xml::parse_layout`, then its
  root is inflated with the include's context and added to the parent. The
  include's `id` and `visibility` attributes override the included root's
  values; other attributes on `<include>` are ignored.
- **`<merge>`**: when it appears as a child (directly or inside an included
  layout), its children are inflated and added directly to the enclosing
  parent without creating a wrapper view. A `<merge>` used as the top-level
  node of `inflate` (or as an include root with no parent to inline into)
  falls back to a `FrameLayout` container holding the merged children.

Implementation: `inflate` delegates to `inflate_node` / `inflate_into`, which
route `merge`/`include` tags before the normal `construct` + `apply_attrs`
path. Nested includes increment a depth counter capped at
`MAX_INCLUDE_DEPTH` (32); exceeding it returns a clear "possible circular
include" error. Missing `layout` attributes, unresolved layout ids, missing
APK attachments, and unreadable/invalid layout XML all return descriptive
errors.

Tests: `tests/inflater_include.rs` builds small custom layout fixtures at
test time (reusing `tests/fixtures/layout_demo.apk`'s manifest and
`resources.arsc`, with an in-test AXML builder) and verifies:

- `<include layout="@layout/...">` via `AttrValue::Ref` inflates the target
  `TextView` with its text and id.
- String layout references (`res/layout/...`, `@layout/name`, `0x...`) work.
- Include `id`/`visibility` overrides apply to the included root.
- `<merge>` children are inserted directly into the parent with no wrapper.
- Top-level `<merge>` returns a `FrameLayout` container.
- An included layout whose root is `<merge>` inlines its children into the
  parent.
- Self-referential includes hit the depth cap with an error.
- Missing `layout` attribute and missing APK produce explicit errors.

Run:

```
cargo test --test inflater_include --test inflater --test android_layout
```
