# M4 JNI groundwork: ELF symbol metadata and System.loadLibrary validation

This layer makes `System.loadLibrary` / `System.load` mean something when an
APK is attached, and gives the runtime real ELF/JNI metadata it can read
from the APK's packaged shared libraries.

## Explicit scope limit

**No native code is executed.** The host is Windows x86_64; the libraries in
an Android APK are ARM/AArch64 Linux ELF shared objects with Linux/Android
dynamic-linking dependencies, so there is no way to map or call them here.
This task builds the real **ELF/JNI metadata + load-validation layer** only:
the runtime reads genuine ELF section headers, symbol tables and string
tables, identifies JNI entry points (`JNI_OnLoad`, `Java_*`), and validates
what `System.loadLibrary`/`System.load` are asked to load. It does not
`dlopen`, emulate ARM, or invoke a native method. A DEX `native` method still
fails to resolve as before.

## `src/jni.rs`

### ELF symbol parsing

```rust
pub struct ElfSymbol { pub name: String, pub value: u64, pub size: u64 }

pub fn parse_elf_symbols(bytes: &[u8]) -> Result<Vec<ElfSymbol>, String>
```

- Accepts little-endian **ELF32 and ELF64** (class 1/2, data encoding 1 only).
  Big-endian images are rejected with `unsupported ELF data encoding: <n>`.
- Reads the section header table (`e_shoff`, `e_shentsize`, `e_shnum`) and
  walks every section of type `SHT_SYMTAB` (2) or `SHT_DYNSYM` (11). For each
  symbol table the associated string table is the section named by
  `sh_link`; it must exist and be `SHT_STRTAB`.
- Returns defined **`STT_FUNC`** symbols, plus any symbol whose name is
  `JNI_OnLoad` or starts with `Java_` even if its ELF type is unusual.
  Undefined (imported, `st_shndx == 0`) symbols are skipped, as are data
  symbols such as `g_jni_counter`.
- Symbols present in both `.dynsym` and `.symtab` are deduplicated on
  `(name, value, size)` and sorted by name, then value, then size.
- A header-only ELF with no section headers (`e_shoff == 0` or
  `e_shnum == 0`, like the `native_lib_demo.apk` stubs) is valid and yields
  an empty list.
- Malformed images return `Err(String)`; the error strings covered by tests:
  - `truncated ELF identification`, `truncated ELF header`, `truncated ELF at offset <n>`
  - `not an ELF file`
  - `unsupported ELF class: <n>`, `unsupported ELF data encoding: <n>`
  - `invalid section header entry size: <n>`
  - `section header table out of range`
  - `symbol table section <i> has invalid string table link <l>`
  - `symbol table section <i> links to non-string-table section <l>`
  - `string table out of range`, `symbol table out of range`
  - `invalid symbol entry size: <n>`
  - `symbol table size <n> is not a multiple of entry size <m>`
  - `symbol name offset <n> out of range`, `unterminated symbol name`

### JNI lookup on an APK

```rust
pub fn native_lib_symbols(apk: &Apk, abi: &str, name: &str)
    -> Result<Vec<ElfSymbol>, String>
```

Looks up `(abi, "lib/<abi>/<name>")` in `Apk::native_libs()`, reads the entry
with `Apk::read`, and returns `parse_elf_symbols` of the bytes. A missing
entry returns `native lib not found: lib/<abi>/<name>`; a non-ELF or
malformed file returns `invalid ELF library <entry>: <parse error>`.

### Loaded-library registry

`System.loadLibrary`/`System.load` record validated libraries in a
thread-local list:

- `pub fn loaded_libs() -> Vec<String>`: libraries recorded on the current
  thread, in load order, without duplicates.
- `pub fn clear_loaded_libs()`: empties the list (used by tests).

`System.loadLibrary("foo")` records the short name `foo`; `System.load(path)`
records the absolute path string it was given.

## `System.loadLibrary` / `System.load` in `src/natives_java.rs`

Both are `void` natives that now branch on whether the VM has an APK attached
(`Vm::apk()`):

- **No APK attached** (bare-DEX runs, e.g. `natives_m3.dex`): unchanged
  no-op returning `null`, nothing recorded. Existing tests stay green.
- **APK attached, `System.loadLibrary(name)`**:
  - `null` argument throws `NullPointerException`.
  - Looks for `lib<name>.so` among `Apk::native_libs()` under any
    `lib/<abi>/`. Found → record `<name>` and return.
  - Absent (or a name containing `/`, `\` or NUL) → throws a catchable
    **`java/lang/UnsatisfiedLinkError`** with a message like
    `no libjni_missing.so for this APK in lib/<abi>/ (System.loadLibrary(jni_missing))`.
  - The check is presence-based on `native_libs()` (metadata only); the
    library is not extracted, parsed, or executed.
- **APK attached, `System.load(path)`**:
  - `null` argument throws `NullPointerException`.
  - The path must exist as a host file (`Path::is_file`); otherwise throws
    catchable `java/lang/UnsatisfiedLinkError` (`library not found: <path>`).
    When it exists, the path string is recorded.

`UnsatisfiedLinkError` is thrown with a `detailMessage`, so
`catch (UnsatisfiedLinkError e)` and `e.getMessage()` work; catching it by
supertype (`LinkageError`, `Error`) is not wired in `vm.rs`'s `java_super`
table (left untouched).

## Fixture

`scripts/build_jni_apk.py` builds `tests/fixtures/jni_demo.apk` from scratch:
binary AXML manifest (`com.example.jni`, SDK 37, `JniActivity` MAIN/LAUNCHER),
a `classes.dex` compiled from embedded `JniActivity.java` (javac `--release 8`
+ D8 container v041), and two synthetic shared objects with real ELF section
headers, symbol tables, and string tables:

| entry | contents |
| --- | --- |
| `lib/arm64-v8a/libjni_demo.so` | ELF64 aarch64 `ET_DYN`, `.dynsym`+`.dynstr` and `.symtab`+`.strtab`: `JNI_OnLoad`, `Java_com_example_jni_JniActivity_nativeHello`, `Java_com_example_jni_JniActivity_nativeAdd`, local `minidex_helper_impl`, data `g_jni_counter`, undefined `__cxa_finalize` |
| `lib/armeabi-v7a/libjni_demo.so` | ELF32 arm, `JNI_OnLoad` and `Java_..._nativeAdd` |

`JniActivity.onCreate` calls `System.loadLibrary("jni_demo")` twice
(succeeds), `System.loadLibrary("jni_missing")` (caught
`UnsatisfiedLinkError`), `System.load(System.getenv("MINIDEX_JNI_HOST_LIB"))`
when that env var is set, and `System.load("/minidex/absent/libnope.so")`
(caught `UnsatisfiedLinkError`).

Rebuild with:

```
python scripts/build_jni_apk.py
```

## Tests

`tests/m4_jni.rs` covers:

- `parse_elf_symbols` on a synthetic ELF64 (function symbols from
  `.dynsym`/`.symtab`, locals, data and undefined symbols filtered,
  duplicates collapsed, sorted) and on a synthetic ELF32.
- Header-only ELF returns an empty list.
- Malformed inputs: empty/truncated, bad magic, bad class, big-endian,
  truncated header, out-of-range section table, bad section header entry
  size, bad `sh_link` (non-string-table and nonexistent), bad symbol entry
  size, out-of-range string table, symbol name offset out of range, and an
  unterminated symbol name — each returns `Err`.
- Fixture: `native_libs()` lists both libraries; `native_lib_symbols`
  returns the arm64 and armv7 entry points with values/sizes and errors for
  a missing ABI/library.
- End-to-end: `AppSession::launch` of `jni_demo.apk` prints the expected
  success/failure lines and `loaded_libs()` returns `["jni_demo", <host path>]`.
- Without an APK, running `natives_m3.dex` leaves `loaded_libs()` empty.

Verified with:

```
cargo test --test m4_jni --test natives_m3 --test natives_java
cargo test --test m4_native_libs --test m4_services --test apk_assets
```

## Not done / next steps

- No execution of native code (`dlopen`, ARM interpreter, `JNI_OnLoad`
  invocation, `RegisterNatives`), so DEX `native` methods still do not
  resolve.
- No ABI selection: `loadLibrary` accepts the library if any `lib/<abi>/`
  entry exists; choosing a preferred ABI from the device profile and
  checking `native_lib_info` arch compatibility would be the next step.
- No extraction to a cache directory (the existing
  `Apk::extract_native_lib` is available if a loader needs real files).
- `vm.rs` was not modified, so `UnsatisfiedLinkError` is catchable by its
  exact type and `Throwable`, not via `LinkageError`/`Error` supertypes.
