# M4 native libraries: APK lib/<abi>/*.so support

`Apk` (`src/apk.rs`) now understands packaged JNI shared libraries. No
native code is ever loaded or executed; this layer only lists, inspects
and extracts `.so` entries so the runtime can report what an APK ships
and where it would unpack it.

## API

- `Apk::native_libs(&self) -> Vec<(String, String)>`: sorted list of
  `(abi, zip entry path)` for every entry of the exact shape
  `lib/<abi>/<name>.so`, where `<abi>` and `<name>` are single non-empty
  segments and `<name>` has a non-empty stem. Directory entries
  (`lib/<abi>/`), nested paths (`lib/<abi>/sub/x.so`), non-`.so` files,
  and traversal-bait entries such as `lib/../evil.so` are skipped.
  `demo.apk` has none, so the result is empty.
- `Apk::extract_native_lib(&self, abi: &str, name: &str, dest_dir: &Path)
  -> Result<PathBuf, String>`: validates both parts, looks up
  `lib/<abi>/<name>` in the zip, reads it (which re-opens the APK as a
  zip archive, so a corrupt/non-zip APK fails here), requires ELF magic
  (`\x7fELF`) plus a parseable ELF header, creates `dest_dir` if needed,
  writes `dest_dir/<name>`, and returns that path.
- `Apk::native_lib_info(&self, abi: &str, name: &str) -> Result<ElfInfo,
  String>`: same entry lookup and ELF check, without writing to disk.
- `parse_elf_header(&[u8]) -> Result<ElfInfo, String>`: parses the first
  20 bytes (`e_ident`, `e_type`, `e_machine`).
  `ElfInfo { bits: 32|64, little_endian: bool, machine: u16, arch:
  String }`. `arch` is `x86` (3), `mips` (8), `arm` (40), `x86_64` (62),
  `aarch64` (183), `riscv` (243), or `unknown` (the raw `e_machine`
  stays in `machine`). Endianness comes from `EI_DATA` (1 = LE, 2 = BE)
  and selects how `e_machine` is decoded.

## Path safety

Both the ABI and the library name must be a single plain path segment:
empty, `.`, `..`, anything containing `/`, `\\`, `:` (Windows drive
prefixes), or NUL is rejected before any zip access or filesystem
write. Names must end in `.so`, have a non-empty stem, and not start
with `.` (`.so`, `..so`, and `.hidden.so` are refused; `native_libs`
skips hidden names too). As a belt-and-braces check the joined
destination must
stay inside `dest_dir`. Refusal error strings:

- `invalid native lib abi: ...` / `invalid native lib name: ...`
- `native lib name must end with .so: <name>`
- `native lib not found: lib/<abi>/<name>`
- `not an ELF shared library: lib/<abi>/<name>` (magic missing)
- `invalid ELF library lib/<abi>/<name>: <parse error>`
- `unsafe native lib destination: <path>`

On validation failures nothing is created on disk (no directory, no
partial file). A non-ELF `.so` is rejected before `create_dir_all` too.

## Fixture

`scripts/build_native_lib_apk.py` generates
`tests/fixtures/native_lib_demo.apk` from scratch (no d8 needed): a
binary AXML manifest (`com.example.native_lib_demo`, SDK 37, activity
`MainActivity` with MAIN/LAUNCHER) and synthetic ELF stubs that carry
only an `ET_DYN` header plus zero padding (no real code or sections):

| entry | contents |
| --- | --- |
| `lib/arm64-v8a/libnative_demo.so` | 64-bit LE aarch64 (machine 183) |
| `lib/arm64-v8a/libnotelf.so` | plain text, used for refusal tests |
| `lib/arm64-v8a/README.txt` | non-`.so`, ignored by `native_libs` |
| `lib/arm64-v8a/nested/libdeep.so` | nested, ignored |
| `lib/arm64-v8a/` | directory entry, ignored |
| `lib/armeabi-v7a/libnative_demo.so` | 32-bit LE arm (machine 40) |
| `lib/x86_64/libnative_demo.so` | 64-bit LE x86_64 (machine 62) |
| `lib/../evil.so` | traversal bait, ignored |

Rebuild with `python scripts/build_native_lib_apk.py`.

## Tests

`tests/m4_native_libs.rs` covers:

- fixture manifest parses; `native_libs()` on the fixture returns the
  four real `.so` entries sorted by `(abi, path)` and excludes the
  non-`.so`, nested, directory and bait entries; `demo.apk` returns an
  empty list.
- `native_lib_info` reports bits/endianness/machine/arch for aarch64,
  arm and x86_64, and errors for the non-ELF and missing entries.
- extraction writes bytes identical to the zip entry, pads into a
  not-yet-existing nested destination directory, and returns the
  expected path.
- traversal / absolute / drive-prefix / NUL / multi-segment inputs in
  either `abi` or `name`, wrong suffixes, and empty stems are refused
  with no files created.
- non-ELF `.so`, missing entries, unknown ABI, and `..` ABI are
  refused.
- `parse_elf_header` classifies x86, arm, mips, x86_64, aarch64 and
  riscv, handles big-endian `e_machine`, maps unknown machines, and
  rejects truncated, bad-magic, bad-class and bad-encoding inputs.

Verified with:

```
cargo test --test m4_native_libs --lib --test apk_assets
```

## System.loadLibrary status

`Ljava/lang/System;->loadLibrary(Ljava/lang/String;)V` and
`Ljava/lang/System;->load(Ljava/lang/String;)V` remain **no-op stubs**
in `src/natives_java.rs` (shared arm with `System.gc()`, returning
`Value::Null`). Nothing in the runtime resolves a library name to an
APK entry, unpacks it, or calls `JNI_OnLoad`, so an app that calls
`System.loadLibrary` still runs as if the library loaded but any
`native` method will fail to resolve. This task deliberately did not
touch `src/vm.rs` or the framework stubs.

Next steps toward real JNI support:

1. Have the `loadLibrary` stub record the requested name (and
   `System.load` the absolute path), look it up via `Apk::native_libs`
   for the selected device ABI (prefer `arm64-v8a`, then
   `armeabi-v7a`/`x86_64`/`x86` matching the emulated device), and
   raise `UnsatisfiedLinkError` with a clear "no <name>.so for ABI ..."
   message when absent, instead of silently succeeding.
2. Extract the chosen library with `extract_native_lib` into a
   per-process directory (e.g. a cache dir under the temp dir) and
   report the ELF arch via `native_lib_info` so an ABI mismatch is
   detected before any loader work.
3. Replace the no-op with a real loader (dlopen-style) or an in-process
   interpreter for the subset of native methods used by tests, plus
   `JNIEnv`/`JNI_OnLoad` bridging, `RegisterNatives`, and
   `Runtime.loadLibrary0`/`ClassLoader.findLibrary` hooks. Until then
   external `.so` files remain inert data.
