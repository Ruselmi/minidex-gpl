# Resources APIs backed by parsed resources.arsc

`Vm` now intercepts the stub Java resource APIs before normal method lookup
(both in `invoke_dispatch` and in host-side `call_method`) and serves them from
the `Resources` table attached by `AppSession::launch_inner`:

- `Landroid/content/res/Resources;->getString(I)Ljava/lang/String;` and
  `getText(I)Ljava/lang/CharSequence;` -> `Resources::string(id)`.
- `Landroid/content/Context;->getString(I)Ljava/lang/String;` -> same lookup,
  so calls on an `Activity` receiver resolve too.
- `getInteger(I)I` / `getBoolean(I)Z` -> `Resources::int` / `Resources::bool`.
- `getLayout(I)I` -> returns the id when `Resources::layout_path(id)` exists,
  otherwise `0`.

Missing string/int/bool entries throw a catchable
`Landroid/content/res/Resources$NotFoundException;` (mapped to
`RuntimeException` in `java_super`, with `detailMessage` set). `getLayout` keeps
the historical `0` for unknown ids instead of throwing.

When no `resources.arsc` is attached (`Vm::resources` is `None`), the hook
falls through to the stub Java bodies so framework-only DEX fixtures such as
`framework_expand3` keep their previous behavior. `Context.getResources()`
stays a Java stub creating a `Resources` object; host calls on that object hit
the same hook.

Tests: `tests/android_resources.rs` launches `layout_demo.apk`, obtains the
`Resources` object through `getResources`, checks `getString`/`getText` for
`0x7f010000` ("Layout Hello"), `Context.getString` via the activity receiver,
the `NotFoundException` path for a missing id, and `getLayout` returning a
nonzero id for `0x7f020000` and `0` for a missing layout.
