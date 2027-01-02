# M8 app install / launch host (`m8/src/app_install.rs`)

Host-side installer and launch-command builder for downloaded APKs and the
clean-room catalog (`app_store`). It turns an APK file (sideloaded or from
F-Droid / Aurora Store / microG) into a registered per-user package with
extracted assets and ARM64 native libraries, then produces the `m8run` launch
command line.

Scope guard: the module supports **signature compatibility only** for the
clean-room microG shim. Play Integrity / SafetyNet attestation spoofing and
anti-cheat bypass are deliberately not implemented
(`PLAY_INTEGRITY_SPOOF_SUPPORTED = false`; the `microg.conf` loader discards
any `play_integrity_spoof=true` line).

## Per-user layout

`AppInstaller::open(root)` takes a per-user root (build one with
`AppInstaller::user_root(base, user)` → `<base>/users/<user>`):

```
<root>/
  microg.conf                      # signature_compat=true|false (spoof always false)
  apps/
    <package_id>/
      base.apk                     # exact installed APK bytes
      package.meta                 # persisted registry entry (escaped TSV)
      lib/arm64-v8a/*.so           # extracted from APK
      assets/**                    # extracted from APK
      data/                        # writable per-app data directory
```

`package.meta` stores package id, label, version code/name, launch activity,
permissions, source (`sideload|fdroid|aurora|microg`), SHA-256, signature
presence status, native lib names, asset count and the microG signature-compat
flag. `AppInstaller::open` rescans `apps/*/package.meta` on startup so the
listing survives restarts.

## Installation

### Sideload

```rust
let mut installer = AppInstaller::open(&user_root)?;
let pkg = installer.install_apk(Path::new("app.apk"))?;   // unsigned allowed
```

`install_apk_bytes(bytes, &InstallOptions)` is the shared core. Steps:

1. SHA-256 of the raw bytes.
2. List zip entries and detect signature presence (v1 JAR `.SF` + `.RSA/.DSA/.EC`
   under `META-INF/`, and/or the `APK Sig Block 42` magic before the central
   directory). Presence only — no crypto verification.
3. Read `AndroidManifest.xml` and parse it. Binary AXML (chunked string pool +
   start/end element chunks, UTF-8 and UTF-16 pools, checked bounds) is the
   normal path; a small text-XML fallback handles simple fixtures. Extracted
   fields: package, versionCode, versionName, application label, launch
   activity (prefers `MAIN`+`LAUNCHER` intent-filter), permissions, min/target
   SDK.
4. `ApkNativeBundle::from_bytes` extracts `lib/arm64-v8a/*.so` and `assets/**`.
5. Validate options: expected package id, expected SHA-256, required signature.
6. Replace any existing install dir, write `base.apk`, libs, assets (asset paths
   are sanitized: `..`, absolute/colon segments and backslashes are rejected),
   create `data/`, write `package.meta`.
7. Insert into the in-memory registry.

Failures clean up the partially-written install directory.

### Catalog (F-Droid / Aurora / microG)

```rust
let mut store = AppStoreManager::new();          // or parse_fdroid_repo_lines(...)
let mut installer = AppInstaller::open(&user_root)?;
let pkg = installer.install_from_catalog(&mut store, "org.fdroid.fdroid", &cache_dir)?;
```

- Uses `AppStoreManager::download_apk_with(...)`: a valid cached
  `<pkg>-<version>.apk` is reused without network; on a miss it downloads over
  HTTPS (the store rejects `http://` unless explicitly opted in) and caches it.
- A SHA-256 digest is **mandatory** and resolved in this order: explicit
  `CatalogInstallOptions::expected_sha256` → catalog entry digest (5th field of
  the F-Droid repo line or `set_entry_sha256`) → `<apk>.sha256` sidecar. If
  none exists the install fails closed before any network access.
- Signature presence is required by default (`require_signature = true`);
  unsigned APKs are rejected.
- The manifest package id must equal the catalog package id.
- `install_from_catalog_with_downloader` accepts an injected
  `FnOnce(&str) -> Result<Vec<u8>>` downloader for tests or custom transports;
  it still verifies SHA-256, writes the cache file only after verification, and
  applies the same signature/package checks.

### microG signature-compat flag

`MicroGCompatConfig { signature_compat, play_integrity_spoof }` is persisted to
`<root>/microg.conf`. `set_microg_signature_compat(bool)` only toggles the
clean-room shim flag. When a catalog package from `AppSource::MicroG` is
installed while the flag is on, `InstalledPackage::microg_signature_compat` is
recorded and exported to the launch environment as
`MINIDEX_MICROG_SIGNATURE_COMPAT=1`. Sideloaded GMS-named packages do not get
the flag. `play_integrity_spoof` is always `false`.

## Uninstall / list

- `installer.installed_packages()` → sorted `Vec<InstalledPackage>`.
- `installer.get_installed(pkg)` / `is_installed(pkg)`.
- `installer.uninstall(pkg)` deletes `apps/<pkg>` (including its data dir) and
  removes the registry entry; unknown ids return an error.

## Launch command builder

```rust
let cmd = installer.build_launch_command("org.example.app")?; // m8run from MINIDEX_M8RUN or PATH
```

`LaunchCommand` carries `program`, `args`, `env`, `working_dir`, `package_id`,
`activity`, plus `argv()` (for `std::process::Command`) and a shell-quoted
`display()`.

Args: `--apk <base.apk> --package <pkg> [--activity <component>] --libs-dir <dir>
--assets-dir <dir> --app-data <dir>`.

Environment: `MINIDEX_APP_PACKAGE`, `MINIDEX_APP_VERSION`, `MINIDEX_APP_ACTIVITY`,
`MINIDEX_APP_APK`, `MINIDEX_APP_LIBS`, `MINIDEX_APP_ASSETS`, `MINIDEX_APP_DATA`,
`MINIDEX_MICROG_SIGNATURE_COMPAT`.

`build_launch_command_with_program(pkg, &path)` is the deterministic variant
(tests, packaged launcher path).

## Error handling

All public APIs return `anyhow::Result`; messages distinguish the failure:
- `invalid APK zip archive` — not a zip / corrupt APK
- `APK is missing AndroidManifest.xml` / `failed to parse AndroidManifest.xml`
- `invalid Android package id ...` — bad or traversal package name
- `unsafe APK entry path` — asset path traversal attempt
- `SHA-256 mismatch for <pkg>: expected ..., got ...`
- `no expected SHA-256 ...` — fail-closed catalog install
- `APK for <pkg> is not signed ...`
- `APK manifest package '...' does not match expected package '...'`
- `package not installed: <pkg>`
- `package not found in catalog: <pkg>` (from `AppStoreManager`)

Malformed AXML is parsed with checked offsets and sizes, so truncated/huge
chunk counts produce errors instead of panics or oversized allocations.

## Tests

`m8/tests/m8_app_install.rs` (18 tests) builds jar-like APK fixtures (zip with a
hand-built binary AXML manifest, v1 META-INF signatures, and an inserted
`APK Sig Block 42` v2 block) and covers:

- SHA-256 known vectors, binary AXML and text-XML manifest parsing, invalid
  manifest/package id rejection
- v1/v2/both/unsigned signature detection; v2-signed catalog install
- sideload install: extracted libs/assets, base.apk, data dir, registry
  persistence across `AppInstaller::open`, reinstall replacement
- corrupt zip, missing manifest, traversal asset, bad digest rejection
- catalog cache hit with sidecar digest, catalog-entry digest, mandatory digest,
  signature requirement, manifest package mismatch, injected downloader with
  cache write and failure paths
- microG signature-compat flag persistence, spoofing line ignored
- uninstall and launch command contents; unknown package errors

Run in full crate: `cd m8 && cargo test --test m8_app_install`.
Local caveat: on the Windows dev box `ring`'s C build fails under the local
gcc, so this wave was verified in an isolated scratch crate that compiles the
real `app_install.rs`/`app_store.rs` sources with `zip`/`anyhow` and a stub
`net_http`/`apk_native` bundle extractor (same implementation as the real
`apk_native::from_bytes`). Full-crate compilation/test is expected on CI
(Linux).
