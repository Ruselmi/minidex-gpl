# Packaging plan: preloading F-Droid, Aurora Store, and microG

Status: plan for the M8 installer (`m8/src/app_install.rs`) and catalog
(`m8/src/app_store.rs`). Clean-room only: F-Droid, Aurora Store and microG are
open-source; no proprietary GMS, no Play Integrity/attestation spoofing and no
anti-cheat bypass are bundled or emulated.

## 1. What gets preloaded

| Package id | App | Source | Default | Notes |
|---|---|---|---|---|
| `org.fdroid.fdroid` | F-Droid 1.21.1 | https://f-droid.org/F-Droid.apk | recommended | open-source app store client |
| `com.aurora.store` | Aurora Store 4.6.4 | https://f-droid.org/repo/com.aurora.store_latest.apk | optional | anonymous Play catalogue client |
| `com.google.android.gms` | microG GmsCore 0.3.6 | https://microg.org/fdroid/repo/com.google.android.gms.apk | recommended | clean-room GMS shim, signature-compat flag only |
| `com.google.android.gsf` | microG GsfProxy 0.1.0 | https://microg.org/fdroid/repo/com.google.android.gsf.apk | optional | only when microG is enabled |

APKs are fetched at **package build time** (pinned URL + pinned SHA-256), not at
first run. Versions live in the catalog (`AppStoreManager::new`); bumping a
version is a packaging change that updates the pinned digest.

## 2. Preload directory layout in the package

```
packaging/preload/
  catalog.txt                       # pkg|name|version|url|sha256 lines (F-Droid format)
  org.fdroid.fdroid/
    org.fdroid.fdroid-1.21.1.apk
    org.fdroid.fdroid-1.21.1.apk.sha256
  com.aurora.store/
    com.aurora.store-4.6.4.apk
    com.aurora.store-4.6.4.apk.sha256
  com.google.android.gms/
    com.google.android.gms-0.3.6.apk
    com.google.android.gms-0.3.6.apk.sha256
  com.google.android.gsf/
    com.google.android.gsf-0.1.0.apk
    com.google.android.gsf-0.1.0.apk.sha256
```

`catalog.txt` uses the 5-field line understood by
`AppStoreManager::parse_fdroid_repo_lines`:

```
org.fdroid.fdroid|F-Droid|1.21.1|https://f-droid.org/F-Droid.apk|<sha256>
com.aurora.store|Aurora Store|4.6.4|https://f-droid.org/repo/com.aurora.store_latest.apk|<sha256>
com.google.android.gms|microG GmsCore|0.3.6|https://microg.org/fdroid/repo/com.google.android.gms.apk|<sha256>
com.google.android.gsf|microG GsfProxy|0.1.0|https://microg.org/fdroid/repo/com.google.android.gsf.apk|<sha256>
```

Each `.apk.sha256` sidecar is also accepted by the installer as a digest
fallback (`<digest>  <filename>`).

## 3. Build-time fetch and verification

Add a packaging script (or CI job step) that:

1. Downloads each APK from the pinned HTTPS URL into `packaging/preload/<pkg>/`
   with a temp file + atomic rename (reuse the cache logic in `app_store`).
2. Computes SHA-256 and writes both the `.sha256` sidecar and the `catalog.txt`
   digest field.
3. Verifies signature presence at minimum, and ideally runs `apksigner verify`
   from the Android SDK when available. This mirrors the installer's own
   signature-presence check (v1 JAR signature or APK Signing Block).
4. Fails the build on digest/signature mismatch; never silently re-pins.

Prefer fetching from the upstream F-Droid/microG repositories and verifying the
upstream signed index metadata (`index-v2.json` + index signature) rather than
trusting a mirror. Keep the downloaded APKs out of git; publish them as release
or CI artifacts and copy them into packages during the build.

Licences: F-Droid (GPL-3.0-or-later), Aurora Store (GPL-3.0), microG (Apache-2.0
for GmsCore/GsfProxy). Include licence texts and source links in the package's
third-party notices.

## 4. Install into desktop packages

All five package formats get a read-only `preload/` directory next to the
launcher resources:

- **Flatpak**: `/app/share/minidex/preload/` (add to the Flatpak manifest).
- **AppImage** (`packaging/build-linux.sh`): `usr/share/minidex/preload/` inside
  the AppDir.
- **.deb**: `/usr/share/minidex/preload/` via the existing build script.
- **NSIS Setup** (`packaging/windows/minidex.nsi`): `$INSTDIR\preload\`.
- **Android launcher APK**: do not bundle APKs; the Android launcher package is
  informational only (see `packaging/README.md`).

The launcher passes the preload directory and a per-user home to the runtime
(`MINIDEX_HOME`, e.g. `~/.minidex` / `%LOCALAPPDATA%\MiniDeX`).

## 5. First-run / runtime flow

1. On first start, the host creates the per-user root with
   `AppInstaller::user_root(home, user_id)` → `<home>/users/<user_id>`.
2. It copies the per-format `catalog.txt` into the runtime cache and calls
   `AppStoreManager::parse_fdroid_repo_lines`.
3. It copies only the preloaded APKs the user selects (default: F-Droid + microG
   GmsCore) into `<home>/cache/<pkg>-<version>.apk` alongside their `.sha256`
   sidecars. The preload directory itself is treated as read-only.
4. `AppInstaller::install_from_catalog(&mut store, pkg, &cache_dir)` then
   performs the same verified path as a network install:
   - SHA-256 from the catalog entry/sidecar is mandatory;
   - signature presence is required;
   - manifest package id must match the catalog id;
   - APK is extracted into `<root>/apps/<pkg>/`.
5. If a preloaded APK is missing or invalid, the flow falls back to the normal
   HTTPS download through `AppStoreManager` (never to an unverified file).

## 6. microG configuration

- `microg.conf` in the per-user root holds only
  `signature_compat=true|false` and `play_integrity_spoof=false`.
- The signature-compat flag lets the clean-room GMS shim tell apps that check
  for a GMS signature that a GMS-compatible package is present. It does **not**
  spoof Play Integrity, SafetyNet or hardware attestation, and no anti-cheat
  bypass is provided. The installer loader ignores any attempt to enable
  `play_integrity_spoof`.
- Install microG only from the catalog (`AppSource::MicroG`); sideloaded
  GMS-named APKs do not receive the signature-compat flag.
- Packaging should surface a first-run note explaining what microG does and does
  not provide, with a link to microG's own documentation for optional account
  registration (left to the user).

## 7. Verification checklist per release

- [ ] Every preloaded APK has a pinned 64-hex SHA-256 in `catalog.txt` and a
      `.sha256` sidecar.
- [ ] `apksigner verify --print-certs` (or at least signature block presence)
      checked for each APK in CI.
- [ ] `cargo test --test m8_app_install` passes on the build runner.
- [ ] A package smoke test starts MiniDeX with a fixture preload dir and lists
      F-Droid/microG as installed via `AppInstaller::installed_packages()`.
- [ ] No proprietary GMS/Play binaries and no Play Integrity spoofing hooks are
      present in the package.
- [ ] Third-party licence notices included.
