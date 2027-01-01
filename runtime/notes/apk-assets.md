# APK asset helpers (M3 groundwork)

`Apk` (`src/apk.rs`) now exposes three read-only helpers for zip entries,
alongside the unchanged manifest/dex APIs:

- `assets(&self) -> Vec<String>`: full zip entry names starting with
  `assets/`, excluding directory entries (trailing `/`), sorted
  lexicographically. Empty when the APK ships no assets.
- `read_asset(&self, path: &str) -> Result<Vec<u8>, String>`: reads one asset.
  The path is normalized relative to `assets/`: both `hello.txt` and
  `assets/hello.txt` resolve to the entry `assets/hello.txt`. `.` and
  empty segments are dropped, backslashes are treated as separators, and
  paths are refused when they are absolute (leading `/` or `\\`, or a
  Windows drive prefix like `C:`) or contain a `..` segment anywhere
  (so `assets/../AndroidManifest.xml` cannot escape the asset tree). NUL
  bytes are rejected too. Missing entries and directory paths return
  `asset not found: <normalized>`.
- `has_entry(&self, name: &str) -> bool`: exact match against the zip entry
  list captured at `Apk::load` time (directory entries such as
  `assets/empty_dir/` match as-is; no path normalization).

Normalization error strings: `empty asset path`, `asset path contains
NUL`, `absolute asset path: <input>`, `asset path traversal: <input>`,
`asset path is a directory: <input>` (for a bare `assets` path).

## Tests

`tests/apk_assets.rs` builds a synthetic APK in the temp directory using the
`zip` crate (manifest bytes borrowed from `tests/fixtures/demo.apk`, so
`Apk::load` succeeds) containing stored and deflated assets, a nested binary
asset, a directory entry, non-asset entries, and a `../outside.txt` bait
entry. Coverage:

- Real fixture check: `tests/fixtures/demo.apk` entries are exactly
  `AndroidManifest.xml` and `classes.dex`; `assets()` is empty and
  `has_entry` / `read_asset` behave accordingly.
- `assets()` lists only files under `assets/`, sorted, ignoring
  `assets2/`, `res/`, directories, and the traversal bait.
- `read_asset` accepts prefixed/unprefixed, `./`, repeated-slash, and
  backslash forms, and round-trips stored, deflated, and binary (0..=255)
  data.
- Traversal (`..` in any segment, with `/` or `\\`), absolute paths
  (`/`, leading backslash, drive letters), NUL, empty, and bare `assets`
  are rejected with the errors above.
- Missing assets and directory paths fail with `asset not found`.
- `has_entry` is exact and includes directory entries and the bait entry.

Verified with:

```
cargo test --test apk_assets --lib --test apk_axml_robust
```

all green (3 lib, 6 apk_assets, 6 apk_axml_robust).
