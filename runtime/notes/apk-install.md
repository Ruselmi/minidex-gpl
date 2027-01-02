# Runtime APK install pipeline (`runtime/src/apk_install.rs`)

Host-side installer for the runtime. It validates an APK with the existing
`apk.rs` (`Apk`, binary AXML manifest) and `res.rs` (`parse_arsc`) parsers,
stages native libs/assets/base APK under a per-package data directory,
registers a package record in memory, and supports list/uninstall/launch-intent.

## API

- `PackageRegistry::{new, install, uninstall, get, is_installed, list, len, is_empty}`
- `PackageRegistry::launch_intent(package) -> Result<LaunchIntent, String>`
  builds the `MAIN`/`LAUNCHER` intent with component
  `<package>/<main_activity>` and `FLAG_ACTIVITY_NEW_TASK` (0x10000000),
  matching the existing `PackageManager.getLaunchIntentForPackage` stub.
- `PackageRegistry::launch_intent_for_activity(package, activity)` accepts a
  fully-qualified name, `.Class`, or bare `Class` relative to the package and
  checks that the activity is listed in the package record.
- `InstallOptions { abi: Option<String>, abi_preference: Vec<String>,
  require_signature: bool }`; default preference is
  `arm64-v8a, armeabi-v7a, x86_64, x86`, unsigned accepted.
- `inspect_signature(&Path) -> Result<SignatureInfo, String>` — structural
  signature facts only.
- `validate_apk(&Apk)`, `read_manifest_permissions(&Apk)`,
  `parse_axml_permissions(&[u8])`.

`InstalledPackage` carries: package, versionCode/versionName, min/target SDK,
label, main activity, per-kind component lists (activities incl. aliases,
services, receivers, providers), normalized requested permissions, selected
ABI, extracted lib paths (`lib/<abi>/<name>.so`), relative asset paths,
`base.apk`/`data_dir`/`source_apk` paths, `apk_size`, `SignatureInfo`.

## Install steps

1. `Apk::load` (ZIP container + `AndroidManifest.xml` required) and manifest
   validation: package name must be dotted segments `[A-Za-z_][A-Za-z0-9_]*`;
   component names non-empty without whitespace/control/path separators.
2. `resources.arsc`, when present, must parse through `res::parse_arsc`.
3. Signature block sanity check (below); `require_signature` rejects APKs
   with no v1/v2/v3 marker.
4. Requested permissions are scanned from the binary AXML manifest:
   `uses-permission` and `uses-permission-sdk-23` `name` attributes, deduped
   in manifest order and normalized via `permissions::normalize_permission`.
5. ABI selection: explicit `options.abi` must exist in the APK
   (`requested ABI not present in APK: ...`), otherwise the first available
   ABI in `abi_preference`; none means no native libs are extracted.
6. All asset entry names are checked before any write; then the tree is built
   in `<data_root>/.staging-<package>-<pid>-<seq>`:
   - `base.apk` byte copy (size verified against the source),
   - selected ABI `.so` files via `Apk::extract_native_lib` into
     `lib/<abi>/` (validates plain segments, ELF magic and header),
   - assets via `Apk::read_asset` into `assets/<relative>` (each entry path
     is re-validated with `safe_relative_path`; final destination must stay
     inside the assets root).
7. Commit: if `<data_root>/<package>` already exists it is renamed to a
   backup, staging is renamed into place, then the backup is removed. If
   activation fails the backup is restored and staging removed. Any
   failure before commit removes staging and leaves files/registry untouched.

Layout under `<data_root>/<package>/`:

```
base.apk
lib/<abi>/<name>.so
assets/<relative asset paths>
```

## Uninstall

Removes the record and moves `<data_root>/<package>` to a sibling
`.trash-*` directory (rename must succeed or the record and files are kept),
then deletes the trash best-effort. Unknown packages return
`package not installed: <pkg>`.

## Signature sanity check (no cryptographic verification)

`inspect_signature` never checks digests, certificates, or signatures:

- v1: `META-INF/<stem>.SF` plus a matching `META-INF/<stem>.RSA|DSA|EC` entry
  exists (contents are not parsed).
- v2+/APK Signing Block: located 24 bytes before the ZIP central directory
  from the classic EOCD record; requires magic `APK Sig Block 42`, equal
  header/footer sizes, in-range pair lengths, no duplicate IDs. Detects
  scheme ids `0x7109871a` (v2), `0xf05368c0` (v3), `0x1b93ad61` (v3.1), and
  records all raw IDs. v2/v3 values are structurally parsed (length-prefixed
  signers, non-empty signed data/signatures/public key; v3 has the SDK range)
  and malformed framing is an error.
- A malformed signing block fails install (`invalid APK signature data: ...`)
  and rolls back; an unsigned APK is allowed unless `require_signature`.
- Limits: ZIP64 archives skip the signing-block scan (classic EOCD offset is
  not usable) and report unsigned unless v1 entries exist; v3.1/source-stamp
  payloads are not structurally validated; no cryptography is performed, so
  this is a sanity check, not tamper detection.

## Path-safety and rollback limits

- Asset entries must be relative, use `/`, and contain no `..`, `.`, empty,
  `:`-bearing, or backslash segments; violations fail install with
  `unsafe asset path ...` before extraction. `lib/../evil.so` and other
  out-of-scope bait entries are ignored because only `Apk::native_libs()` and
  `Apk::assets()` entries are read.
- `data_root` itself is created (if missing); a failed install leaves it
  empty. Staging/backup/trash directories live as hidden siblings and are
  removed on handled failures; a hard process crash can leave them behind.
- Not implemented: cryptographic signature verification, split/APK-set or
  incremental installs, zip64 signing-block inspection, dex verification,
  permission auto-grant/`PermissionStore` wiring, VM `PackageManager`
  integration, or native library loading. `source_apk` is only recorded.

## Tests (`runtime/tests/apk_install.rs`)

Uses existing fixtures plus synthetic APKs built in-test (AXML builder and
in-memory zip):

- `install_demo.apk`: full record, base APK copy, launch intent, uninstall.
- synthetic APK: components (activity/service/receiver/provider), permission
  parsing/dedupe, asset extraction (nested/binary), explicit activity intent.
- `native_lib_demo.apk` with `abi = x86_64`: only that ABI's lib extracted,
  bait/README/nested entries absent; default arm64-v8a fails on
  `libnotelf.so` and rolls back; unknown ABI refused; `jni_demo.apk` default
  ABI picks arm64-v8a.
- `m7b_gallery.apk`: `resources.arsc` validation and real asset extraction.
- traversal assets fail with no files; non-zip, missing manifest, invalid
  package, corrupt `resources.arsc` rejected.
- failed upgrade preserves the previous install and files; successful
  upgrade replaces them; no staging/backup/trash leftovers.
- signature: unsigned fixture, synthetic v2+v3 block, v1 pair matching,
  malformed block rejection, and `require_signature` behavior for install.

Run: `cargo test --test apk_install --lib`
