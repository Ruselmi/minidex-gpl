# LambdaMetafactory support

## Summary

`Vm::invoke_custom` now supports `java.lang.invoke.LambdaMetafactory.metafactory` and
`altMetafactory` in addition to `StringConcatFactory`. `tests/fixtures/lambda.dex`
(`LLambdaDemo;`) produces the JVM-verified output:

```
sum=7
mul=12
capture=13
field=103
staticref=5
```

Covered by `tests/lambda.rs::lambda_metafactory_matches_jvm`.

## How it works

- **Call site decoding (local to `src/vm.rs`).** `Dex::call_site` in `src/dex.rs`
  cannot decode D8's call sites: its `encoded_value` reader has the two tags swapped
  (`0x15` is `VALUE_METHOD_TYPE` and `0x16` is `VALUE_METHOD_HANDLE` in the DEX
  format, but `dex.rs` maps `0x15 => MethodHandle` and `0x16 => MethodType`).
  That makes the first call-site element parse as `MethodType` instead of the
  bootstrap `MethodHandle`, so `Dex::call_site` returns `None` ("bad call site 0").
  Since `src/dex.rs` was outside the assigned files, `vm.rs` carries its own
  call-site reader (`raw_call_site`, `raw_encoded_value`, `dex_map_entry`,
  `dex_hdr_u32`) reading the public `Dex::data` slice and handling the v41 local
  header (`MDXLOC41`) the same way `Dex::hdr_u32` does.
  **Follow-up for whoever owns `src/dex.rs`:** swap the `0x15`/`0x16` arms in
  `Dex::encoded_value`; then `Dex::call_site` (and `static_values` for MethodType /
  MethodHandle constants) will work and the local reader in `vm.rs` can be deleted.

- **`invoke-custom` bootstrap.** Static arguments are read as
  `[samMethodType (MethodType), implMethod (MethodHandle), instantiatedMethodType
  (MethodType), ...]`; the invoked type (`site.proto`, e.g. `(I)LOp;`) supplies the
  functional interface (return descriptor) and the captured argument list (the
  invoke-custom arguments). Each call allocates a synthetic object
  (`Object { class: <functional interface>, lambda: Some(LambdaState { .. }) }`)
  holding the captured values and the implementation handle (dex index, method index,
  handle kind).

- **SAM dispatch.** `Vm::invoke_dispatch` checks the receiver's `lambda` marker before
  normal method resolution; a matching SAM name/proto (e.g. `apply(II)I`) is routed to
  `Vm::invoke_lambda`, which builds the combined argument list
  `[captured..., call args...]` and dispatches by handle kind:
  - `0x04` invoke-static / `0x07` invoke-direct: static resolution on the impl class
    (direct passes the combined args through, first is the receiver);
  - `0x05` invoke-virtual / `0x08` invoke-interface: resolve on the receiver class or
    the declaring interface, with native fallback;
  - `0x06` invoke-constructor: allocates the impl class, runs `<init>` (nested
    completion) and returns the new object.
  Calls are pushed with the combined arguments (`InvokeOutcome::CallArgs`), and normal
  frame unwinding propagates exceptions thrown by the implementation. Native fallback
  (`try_native`) covers library method refs.

- GC: `collect_garbage` traces and clears `Object::lambda` captured values.

## Verification

- `cargo test --test lambda` — passes.
- `cargo run --bin dexrun -- tests/fixtures/lambda.dex LambdaDemo` — prints the five
  expected lines.
- Full `cargo test` — all suites green.
