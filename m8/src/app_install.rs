// SPDX-License-Identifier: GPL-3.0-or-later
//! Host-side APK install/launch manager for downloaded APKs and catalog sources.
//!
//! Scope and safety:
//! - Installs an APK into a per-user data directory: copies `base.apk`, extracts
//!   `lib/arm64-v8a/*.so` and `assets/**`, parses `AndroidManifest.xml`
//!   (Android binary AXML or text XML) and writes a `package.meta` registry file.
//! - Catalog installs (F-Droid / Aurora Store / microG from [`AppStoreManager`])
//!   use a local cache or the HTTPS downloader, verify a SHA-256 digest and
//!   require a signature-presence marker (v1 JAR signature or APK Signing Block).
//!   Signature *presence* is checked only; no cryptographic verification or
//!   trust decision is performed here.
//! - The microG option is a signature-compatibility flag for the clean-room GMS
//!   shim only. Play Integrity / SafetyNet attestation spoofing is deliberately
//!   not implemented ([`PLAY_INTEGRITY_SPOOF_SUPPORTED`] is `false`).

use crate::apk_native::ApkNativeBundle;
use crate::app_store::{AppSource, AppStoreManager};
use anyhow::{anyhow, bail, Context, Result};
use std::collections::BTreeMap;
use std::fs;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use zip::ZipArchive;

/// Environment variable that overrides the `m8run` launcher binary path.
pub const M8RUN_ENV: &str = "MINIDEX_M8RUN";
/// Play Integrity / attestation spoofing is intentionally not supported.
pub const PLAY_INTEGRITY_SPOOF_SUPPORTED: bool = false;

const APPS_DIR: &str = "apps";
const META_FILE: &str = "package.meta";
const MICROG_CONFIG_FILE: &str = "microg.conf";
const AXML_FILE: u16 = 0x0003;
const CHUNK_STRING_POOL: u16 = 0x0001;
const CHUNK_START_ELEMENT: u16 = 0x0102;
const CHUNK_END_ELEMENT: u16 = 0x0103;
const NO_INDEX: u32 = 0xFFFF_FFFF;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallSource {
    Sideload,
    Catalog(AppSource),
}

impl InstallSource {
    pub fn as_str(&self) -> &'static str {
        match self {
            InstallSource::Sideload => "sideload",
            InstallSource::Catalog(AppSource::FDroid) => "fdroid",
            InstallSource::Catalog(AppSource::AuroraStore) => "aurora",
            InstallSource::Catalog(AppSource::MicroG) => "microg",
        }
    }

    fn from_str(s: &str) -> Option<Self> {
        match s {
            "sideload" => Some(InstallSource::Sideload),
            "fdroid" => Some(InstallSource::Catalog(AppSource::FDroid)),
            "aurora" => Some(InstallSource::Catalog(AppSource::AuroraStore)),
            "microg" => Some(InstallSource::Catalog(AppSource::MicroG)),
            _ => None,
        }
    }
}

/// Signature-presence marker detected in an APK. Presence only, not validity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignatureStatus {
    Unsigned,
    V1JarSigned,
    V2Signed,
    V1AndV2Signed,
}

impl SignatureStatus {
    pub fn is_signed(self) -> bool {
        !matches!(self, SignatureStatus::Unsigned)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            SignatureStatus::Unsigned => "unsigned",
            SignatureStatus::V1JarSigned => "v1",
            SignatureStatus::V2Signed => "v2",
            SignatureStatus::V1AndV2Signed => "v1+v2",
        }
    }

    fn from_str(s: &str) -> Option<Self> {
        match s {
            "unsigned" => Some(SignatureStatus::Unsigned),
            "v1" => Some(SignatureStatus::V1JarSigned),
            "v2" => Some(SignatureStatus::V2Signed),
            "v1+v2" => Some(SignatureStatus::V1AndV2Signed),
            _ => None,
        }
    }
}

/// Manifest fields parsed from the APK's `AndroidManifest.xml`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ApkManifestInfo {
    pub package: String,
    pub version_code: u64,
    pub version_name: String,
    pub label: String,
    pub launch_activity: Option<String>,
    pub permissions: Vec<String>,
    pub min_sdk: Option<u32>,
    pub target_sdk: Option<u32>,
}

/// Clean-room microG shim configuration. Only a signature-compat flag exists;
/// Play Integrity / attestation spoofing is never configurable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MicroGCompatConfig {
    pub signature_compat: bool,
    pub play_integrity_spoof: bool,
}

impl Default for MicroGCompatConfig {
    fn default() -> Self {
        Self {
            signature_compat: true,
            play_integrity_spoof: false,
        }
    }
}

/// Metadata for one registered installed package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledPackage {
    pub package_id: String,
    pub label: String,
    pub version_name: String,
    pub version_code: u64,
    pub launch_activity: Option<String>,
    pub permissions: Vec<String>,
    pub source: InstallSource,
    pub sha256: String,
    pub signature: SignatureStatus,
    pub native_libs: Vec<String>,
    pub asset_count: usize,
    /// True only for catalog microG packages when the signature-compat flag is on.
    pub microg_signature_compat: bool,
    /// Per-app install directory (`<root>/apps/<package_id>`).
    pub install_dir: PathBuf,
    pub apk_path: PathBuf,
    pub libs_dir: PathBuf,
    pub assets_dir: PathBuf,
    /// Writable per-app data directory.
    pub data_dir: PathBuf,
}

/// Options for installing APK bytes.
#[derive(Debug, Clone)]
pub struct InstallOptions {
    pub source: InstallSource,
    pub expected_sha256: Option<String>,
    pub require_signature: bool,
    /// If set, the manifest package id must match this catalog package id.
    pub expected_package_id: Option<String>,
}

impl Default for InstallOptions {
    fn default() -> Self {
        Self {
            source: InstallSource::Sideload,
            expected_sha256: None,
            require_signature: false,
            expected_package_id: None,
        }
    }
}

/// Options for catalog installs. Signature presence is required by default.
#[derive(Debug, Clone)]
pub struct CatalogInstallOptions {
    pub expected_sha256: Option<String>,
    pub require_signature: bool,
}

impl Default for CatalogInstallOptions {
    fn default() -> Self {
        Self {
            expected_sha256: None,
            require_signature: true,
        }
    }
}

/// Command line and environment used to launch an installed package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchCommand {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub working_dir: PathBuf,
    pub package_id: String,
    pub activity: Option<String>,
}

impl LaunchCommand {
    /// Program followed by arguments, suitable for `std::process::Command`.
    pub fn argv(&self) -> Vec<String> {
        let mut out = Vec::with_capacity(self.args.len() + 1);
        out.push(self.program.display().to_string());
        out.extend(self.args.iter().cloned());
        out
    }

    pub fn display(&self) -> String {
        let mut parts = Vec::with_capacity(self.args.len() + 1);
        parts.push(shell_quote(&self.program.display().to_string()));
        for arg in &self.args {
            parts.push(shell_quote(arg));
        }
        parts.join(" ")
    }
}

/// Installer rooted at a per-user data directory.
pub struct AppInstaller {
    root: PathBuf,
    installed: BTreeMap<String, InstalledPackage>,
    microg: MicroGCompatConfig,
}

impl AppInstaller {
    /// Open (or create) an installer rooted at a per-user data directory.
    pub fn open(root: impl Into<PathBuf>) -> Result<Self> {
        let root = root.into();
        fs::create_dir_all(root.join(APPS_DIR))
            .with_context(|| format!("failed to create app dir {}", root.display()))?;
        let microg = load_microg_config(&root);
        let mut installer = Self {
            root,
            installed: BTreeMap::new(),
            microg,
        };
        installer.reload()?;
        Ok(installer)
    }

    /// Build `<base>/users/<user>` for a validated user id.
    pub fn user_root(base: &Path, user: &str) -> Result<PathBuf> {
        if user.is_empty()
            || user.contains('/')
            || user.contains('\\')
            || user.contains("..")
            || user.contains('\0')
        {
            bail!("invalid user id: {user}");
        }
        Ok(base.join("users").join(user))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn app_dir(&self, package_id: &str) -> PathBuf {
        self.root.join(APPS_DIR).join(package_id)
    }

    /// Installed packages sorted by package id.
    pub fn installed_packages(&self) -> Vec<InstalledPackage> {
        self.installed.values().cloned().collect()
    }

    pub fn get_installed(&self, package_id: &str) -> Option<&InstalledPackage> {
        self.installed.get(package_id)
    }

    pub fn is_installed(&self, package_id: &str) -> bool {
        self.installed.contains_key(package_id)
    }

    /// Rescan `<root>/apps/*/package.meta`, preferring disk state over memory.
    pub fn reload(&mut self) -> Result<()> {
        self.installed.clear();
        let apps_dir = self.root.join(APPS_DIR);
        let entries = fs::read_dir(&apps_dir)
            .with_context(|| format!("failed to read app dir {}", apps_dir.display()))?;
        for entry in entries {
            let entry = entry?;
            if !entry.file_type()?.is_dir() {
                continue;
            }
            let dir = entry.path();
            if let Some(pkg) = read_meta(&dir) {
                self.installed.insert(pkg.package_id.clone(), pkg);
            }
        }
        Ok(())
    }

    // ----- microG signature-compat configuration -----

    pub fn microg_config(&self) -> &MicroGCompatConfig {
        &self.microg
    }

    /// Toggle the clean-room GMS shim signature-compat flag. This never enables
    /// Play Integrity spoofing.
    pub fn set_microg_signature_compat(&mut self, enabled: bool) -> Result<()> {
        self.microg.signature_compat = enabled;
        self.microg.play_integrity_spoof = false;
        let path = self.root.join(MICROG_CONFIG_FILE);
        let content = format!(
            "signature_compat={}\nplay_integrity_spoof=false\n",
            self.microg.signature_compat
        );
        fs::write(&path, content)
            .with_context(|| format!("failed to write {}", path.display()))?;
        Ok(())
    }

    // ----- APK installation -----

    /// Install an APK file as a sideloaded package (unsigned APKs allowed).
    pub fn install_apk(&mut self, apk_path: &Path) -> Result<InstalledPackage> {
        let bytes = fs::read(apk_path)
            .with_context(|| format!("failed to read APK {}", apk_path.display()))?;
        self.install_apk_bytes(&bytes, &InstallOptions::default())
    }

    /// Install an APK file with explicit options.
    pub fn install_apk_with_options(
        &mut self,
        apk_path: &Path,
        options: &InstallOptions,
    ) -> Result<InstalledPackage> {
        let bytes = fs::read(apk_path)
            .with_context(|| format!("failed to read APK {}", apk_path.display()))?;
        self.install_apk_bytes(&bytes, options)
    }

    /// Parse, verify and register an APK from raw bytes.
    pub fn install_apk_bytes(
        &mut self,
        bytes: &[u8],
        options: &InstallOptions,
    ) -> Result<InstalledPackage> {
        let parsed = parse_apk_bytes(bytes)?;

        if let Some(expected_id) = &options.expected_package_id {
            if &parsed.manifest.package != expected_id {
                bail!(
                    "APK manifest package '{}' does not match expected package '{}'",
                    parsed.manifest.package,
                    expected_id
                );
            }
        }
        if let Some(expected) = &options.expected_sha256 {
            let expected = normalize_sha256(expected)?;
            if !parsed.sha256.eq_ignore_ascii_case(&expected) {
                bail!(
                    "SHA-256 mismatch for {}: expected {expected}, got {}",
                    parsed.manifest.package,
                    parsed.sha256
                );
            }
        }
        if options.require_signature && !parsed.signature.is_signed() {
            bail!(
                "APK for {} is not signed (no JAR signature or APK Signing Block)",
                parsed.manifest.package
            );
        }

        let package_id = parsed.manifest.package.clone();
        let microg_signature_compat = matches!(
            options.source,
            InstallSource::Catalog(AppSource::MicroG)
        ) && self.microg.signature_compat;

        let install_dir = self.app_dir(&package_id);
        if install_dir.exists() {
            fs::remove_dir_all(&install_dir).with_context(|| {
                format!("failed to replace existing install {}", install_dir.display())
            })?;
        }

        let write_result = (|| -> Result<()> {
            let libs_dir = install_dir.join("lib").join("arm64-v8a");
            let assets_dir = install_dir.join("assets");
            fs::create_dir_all(&libs_dir)?;
            fs::create_dir_all(&assets_dir)?;
            fs::create_dir_all(install_dir.join("data"))?;
            fs::write(install_dir.join("base.apk"), bytes)?;

            for (name, data) in &parsed.bundle.arm64_libs {
                if name.contains('/') || name.contains('\\') || name.contains("..") {
                    bail!("unsafe native library name in APK: {name}");
                }
                fs::write(libs_dir.join(name), data)?;
            }
            for (rel, data) in &parsed.bundle.assets {
                let rel_path = sanitize_rel_path(rel)?;
                let path = assets_dir.join(&rel_path);
                if let Some(parent) = path.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::write(&path, data)?;
            }
            Ok(())
        })();

        if let Err(err) = write_result {
            let _ = fs::remove_dir_all(&install_dir);
            return Err(err
                .context(format!("failed to extract APK for {package_id}")));
        }

        let mut native_libs: Vec<String> = parsed.bundle.arm64_libs.keys().cloned().collect();
        native_libs.sort();

        let pkg = InstalledPackage {
            package_id: package_id.clone(),
            label: parsed.manifest.label.clone(),
            version_name: parsed.manifest.version_name.clone(),
            version_code: parsed.manifest.version_code,
            launch_activity: parsed.manifest.launch_activity.clone(),
            permissions: parsed.manifest.permissions.clone(),
            source: options.source.clone(),
            sha256: parsed.sha256.clone(),
            signature: parsed.signature,
            native_libs,
            asset_count: parsed.bundle.assets.len(),
            microg_signature_compat,
            apk_path: install_dir.join("base.apk"),
            libs_dir: install_dir.join("lib").join("arm64-v8a"),
            assets_dir: install_dir.join("assets"),
            data_dir: install_dir.join("data"),
            install_dir: install_dir.clone(),
        };

        if let Err(err) = write_meta(&install_dir.join(META_FILE), &pkg) {
            let _ = fs::remove_dir_all(&install_dir);
            return Err(err);
        }

        self.installed.insert(package_id, pkg.clone());
        Ok(pkg)
    }

    // ----- catalog installation -----

    /// Install a catalog package using the `app_store` download/cache path
    /// (local cache hit, otherwise HTTPS download via `AppStoreManager`).
    /// A SHA-256 digest and signature-presence check are mandatory.
    pub fn install_from_catalog(
        &mut self,
        store: &mut AppStoreManager,
        package_id: &str,
        cache_dir: &Path,
    ) -> Result<InstalledPackage> {
        self.install_from_catalog_with_options(
            store,
            package_id,
            cache_dir,
            &CatalogInstallOptions::default(),
        )
    }

    pub fn install_from_catalog_with_options(
        &mut self,
        store: &mut AppStoreManager,
        package_id: &str,
        cache_dir: &Path,
        options: &CatalogInstallOptions,
    ) -> Result<InstalledPackage> {
        let plan = store.plan_download(package_id, cache_dir)?;
        let expected = self.resolve_catalog_expected_sha256(
            store,
            package_id,
            cache_dir,
            &plan.dest_path,
            options.expected_sha256.as_deref(),
        )?;
        let mut client = crate::net_http::HttpClientState::new();
        let download = store.download_apk_with(
            &mut client,
            package_id,
            cache_dir,
            Some(&expected),
            false,
        )?;
        let bytes = fs::read(&download.dest_path).with_context(|| {
            format!(
                "failed to read downloaded APK {}",
                download.dest_path.display()
            )
        })?;
        let actual = sha256_hex(&bytes);
        if !actual.eq_ignore_ascii_case(&expected) {
            bail!("SHA-256 mismatch for {package_id}: expected {expected}, got {actual}");
        }
        let install_opts = InstallOptions {
            source: InstallSource::Catalog(download.source),
            expected_sha256: Some(actual),
            require_signature: options.require_signature,
            expected_package_id: Some(package_id.to_string()),
        };
        self.install_apk_bytes(&bytes, &install_opts)
    }

    /// Catalog install with an injected downloader (used by tests and callers
    /// that fetch through their own transport).
    pub fn install_from_catalog_with_downloader<F>(
        &mut self,
        store: &AppStoreManager,
        package_id: &str,
        cache_dir: &Path,
        options: &CatalogInstallOptions,
        downloader: F,
    ) -> Result<InstalledPackage>
    where
        F: FnOnce(&str) -> Result<Vec<u8>>,
    {
        let plan = store.plan_download(package_id, cache_dir)?;
        let expected = self.resolve_catalog_expected_sha256(
            store,
            package_id,
            cache_dir,
            &plan.dest_path,
            options.expected_sha256.as_deref(),
        )?;

        let alt_path = cache_dir.join(format!("{package_id}.apk"));
        let cached = if plan.dest_path.is_file() {
            Some(plan.dest_path.clone())
        } else if alt_path.is_file() {
            Some(alt_path)
        } else {
            None
        };

        let (bytes, cache_path, from_cache) = match cached {
            Some(path) => {
                let bytes = fs::read(&path)
                    .with_context(|| format!("failed to read cached APK {}", path.display()))?;
                (bytes, path, true)
            }
            None => {
                let bytes = downloader(&plan.url)
                    .with_context(|| format!("failed to download {package_id} from {}", plan.url))?;
                if bytes.is_empty() {
                    bail!("downloader returned an empty APK for {package_id} from {}", plan.url);
                }
                (bytes, plan.dest_path.clone(), false)
            }
        };

        let actual = sha256_hex(&bytes);
        if !actual.eq_ignore_ascii_case(&expected) {
            bail!("SHA-256 mismatch for {package_id}: expected {expected}, got {actual}");
        }

        if !from_cache {
            if let Some(parent) = cache_path.parent() {
                fs::create_dir_all(parent).with_context(|| {
                    format!("failed to create download cache {}", parent.display())
                })?;
            }
            fs::write(&cache_path, &bytes)
                .with_context(|| format!("failed to cache APK at {}", cache_path.display()))?;
        }

        let install_opts = InstallOptions {
            source: InstallSource::Catalog(plan.source),
            expected_sha256: Some(actual),
            require_signature: options.require_signature,
            expected_package_id: Some(package_id.to_string()),
        };
        self.install_apk_bytes(&bytes, &install_opts)
    }

    /// Resolve the required SHA-256 for a catalog package: explicit option,
    /// then the catalog entry digest, then a `<apk>.sha256` sidecar.
    fn resolve_catalog_expected_sha256(
        &self,
        store: &AppStoreManager,
        package_id: &str,
        cache_dir: &Path,
        cache_path: &Path,
        explicit: Option<&str>,
    ) -> Result<String> {
        if let Some(digest) = explicit {
            return normalize_sha256(digest);
        }
        if let Some(digest) = store
            .find_package(package_id)
            .and_then(|entry| entry.expected_sha256.clone())
        {
            return normalize_sha256(&digest);
        }
        read_sidecar_sha256(cache_path)
            .or_else(|| read_sidecar_sha256(&cache_dir.join(format!("{package_id}.apk"))))
            .ok_or_else(|| {
                anyhow!(
                    "no expected SHA-256 for {package_id}: set the catalog digest, pass CatalogInstallOptions::expected_sha256, or provide {}.sha256",
                    cache_path.display()
                )
            })
    }

    // ----- uninstall -----

    /// Remove an installed package and all of its extracted files.
    pub fn uninstall(&mut self, package_id: &str) -> Result<InstalledPackage> {
        let Some(pkg) = self.installed.remove(package_id) else {
            bail!("package not installed: {package_id}");
        };
        if pkg.install_dir.exists() {
            fs::remove_dir_all(&pkg.install_dir).with_context(|| {
                format!("failed to remove install dir {}", pkg.install_dir.display())
            })?;
        }
        Ok(pkg)
    }

    // ----- launch command builder -----

    /// Build the launch command using `MINIDEX_M8RUN` or `m8run` on PATH.
    pub fn build_launch_command(&self, package_id: &str) -> Result<LaunchCommand> {
        let program = std::env::var_os(M8RUN_ENV)
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("m8run"));
        self.build_launch_command_with_program(package_id, &program)
    }

    /// Build the launch command for a specific launcher binary.
    pub fn build_launch_command_with_program(
        &self,
        package_id: &str,
        program: &Path,
    ) -> Result<LaunchCommand> {
        let Some(pkg) = self.installed.get(package_id) else {
            bail!("package not installed: {package_id}");
        };

        let mut args = vec![
            "--apk".to_string(),
            pkg.apk_path.display().to_string(),
            "--package".to_string(),
            pkg.package_id.clone(),
        ];
        if let Some(activity) = &pkg.launch_activity {
            args.push("--activity".to_string());
            args.push(activity.clone());
        }
        args.push("--libs-dir".to_string());
        args.push(pkg.libs_dir.display().to_string());
        args.push("--assets-dir".to_string());
        args.push(pkg.assets_dir.display().to_string());
        args.push("--app-data".to_string());
        args.push(pkg.data_dir.display().to_string());

        let env = vec![
            ("MINIDEX_APP_PACKAGE".to_string(), pkg.package_id.clone()),
            ("MINIDEX_APP_VERSION".to_string(), pkg.version_name.clone()),
            (
                "MINIDEX_APP_ACTIVITY".to_string(),
                pkg.launch_activity.clone().unwrap_or_default(),
            ),
            (
                "MINIDEX_APP_APK".to_string(),
                pkg.apk_path.display().to_string(),
            ),
            (
                "MINIDEX_APP_LIBS".to_string(),
                pkg.libs_dir.display().to_string(),
            ),
            (
                "MINIDEX_APP_ASSETS".to_string(),
                pkg.assets_dir.display().to_string(),
            ),
            (
                "MINIDEX_APP_DATA".to_string(),
                pkg.data_dir.display().to_string(),
            ),
            (
                "MINIDEX_MICROG_SIGNATURE_COMPAT".to_string(),
                if pkg.microg_signature_compat { "1" } else { "0" }.to_string(),
            ),
        ];

        Ok(LaunchCommand {
            program: program.to_path_buf(),
            args,
            env,
            working_dir: pkg.data_dir.clone(),
            package_id: pkg.package_id.clone(),
            activity: pkg.launch_activity.clone(),
        })
    }
}

// ----- APK inspection -----

struct ParsedApk {
    manifest: ApkManifestInfo,
    bundle: ApkNativeBundle,
    signature: SignatureStatus,
    sha256: String,
}

fn parse_apk_bytes(bytes: &[u8]) -> Result<ParsedApk> {
    let sha256 = sha256_hex(bytes);
    let entries = list_zip_entries(bytes)?;
    let signature = detect_signature(bytes, &entries);
    let manifest_bytes = read_apk_manifest_bytes(bytes)?;
    let manifest = parse_apk_manifest(&manifest_bytes)
        .with_context(|| "failed to parse AndroidManifest.xml")?;
    let bundle = ApkNativeBundle::from_bytes(bytes)
        .with_context(|| "failed to extract APK native libs/assets")?;
    Ok(ParsedApk {
        manifest,
        bundle,
        signature,
        sha256,
    })
}

fn list_zip_entries(bytes: &[u8]) -> Result<Vec<String>> {
    let mut archive =
        ZipArchive::new(Cursor::new(bytes)).context("invalid APK zip archive")?;
    let mut names = Vec::with_capacity(archive.len());
    for i in 0..archive.len() {
        let file = archive
            .by_index(i)
            .with_context(|| format!("failed to read APK entry #{i}"))?;
        if file.is_dir() {
            continue;
        }
        names.push(file.name().replace('\\', "/"));
    }
    Ok(names)
}

fn read_apk_manifest_bytes(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut archive =
        ZipArchive::new(Cursor::new(bytes)).context("invalid APK zip archive")?;
    for i in 0..archive.len() {
        let mut file = archive
            .by_index(i)
            .with_context(|| format!("failed to read APK entry #{i}"))?;
        if file.is_dir() {
            continue;
        }
        if file.name().replace('\\', "/") == "AndroidManifest.xml" {
            let mut buf = Vec::new();
            file.read_to_end(&mut buf)
                .context("failed to read AndroidManifest.xml from APK")?;
            return Ok(buf);
        }
    }
    bail!("APK is missing AndroidManifest.xml")
}

/// Parse the `AndroidManifest.xml` bytes of an APK (binary AXML or text XML).
pub fn parse_apk_manifest(data: &[u8]) -> Result<ApkManifestInfo> {
    if data.len() >= 8 && rd16(data, 0) == Some(AXML_FILE) {
        parse_binary_manifest(data)
    } else if data.iter().copied().find(|b| !b.is_ascii_whitespace()) == Some(b'<') {
        parse_text_manifest(data)
    } else {
        bail!("AndroidManifest.xml is neither Android binary XML nor text XML")
    }
}

/// Extract the manifest info from an APK file on disk.
pub fn read_apk_manifest(apk_path: &Path) -> Result<ApkManifestInfo> {
    let bytes = fs::read(apk_path)
        .with_context(|| format!("failed to read APK {}", apk_path.display()))?;
    let manifest_bytes = read_apk_manifest_bytes(&bytes)?;
    parse_apk_manifest(&manifest_bytes)
}

// ----- AXML parser -----

fn rd16(d: &[u8], o: usize) -> Option<u16> {
    let b = d.get(o..o.checked_add(2)?)?;
    Some(u16::from_le_bytes([b[0], b[1]]))
}

fn rd32(d: &[u8], o: usize) -> Option<u32> {
    let b = d.get(o..o.checked_add(4)?)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn local_name(s: &str) -> &str {
    s.rsplit(':').next().unwrap_or(s)
}

fn parse_string_pool(
    d: &[u8],
    start: usize,
    header_size: usize,
    chunk_size: usize,
) -> Result<Vec<String>> {
    let pool_end = start
        .checked_add(chunk_size)
        .ok_or_else(|| anyhow!("AXML string pool size overflow"))?;
    if pool_end > d.len() || header_size < 28 || header_size > chunk_size {
        bail!("AXML string pool header out of range");
    }
    let count = rd32(d, start + 8).context("AXML string pool truncated")? as usize;
    let flags = rd32(d, start + 16).context("AXML string pool truncated")?;
    let strings_start = rd32(d, start + 20).context("AXML string pool truncated")? as usize;
    if strings_start > chunk_size {
        bail!("AXML string pool strings_start out of range");
    }
    let offsets_at = start
        .checked_add(header_size)
        .ok_or_else(|| anyhow!("AXML string pool offsets overflow"))?;
    let offsets_len = count
        .checked_mul(4)
        .ok_or_else(|| anyhow!("AXML string pool offsets overflow"))?;
    let offsets_end = offsets_at
        .checked_add(offsets_len)
        .ok_or_else(|| anyhow!("AXML string pool offsets overflow"))?;
    if offsets_at < start || offsets_end > pool_end {
        bail!("AXML string pool offsets out of range");
    }
    let strings_base = start
        .checked_add(strings_start)
        .ok_or_else(|| anyhow!("AXML string pool strings_start overflow"))?;
    let utf8 = flags & 0x100 != 0;
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let rel = rd32(d, offsets_at + 4 * i).context("AXML string pool truncated")? as usize;
        let pos = strings_base
            .checked_add(rel)
            .ok_or_else(|| anyhow!("AXML string offset overflow"))?;
        if pos >= pool_end {
            bail!("AXML string offset out of range");
        }
        let s = if utf8 {
            read_utf8_string(d, pos, pool_end)?
        } else {
            read_utf16_string(d, pos, pool_end)?
        };
        out.push(s);
    }
    Ok(out)
}

fn read_utf16_string(d: &[u8], pos: usize, end: usize) -> Result<String> {
    let mut len = rd16(d, pos).context("AXML string truncated")? as usize;
    let mut cursor = pos + 2;
    if len & 0x8000 != 0 {
        let high = rd16(d, cursor).context("AXML string truncated")? as usize;
        cursor += 2;
        len = ((high & 0x7FFF) << 15) | (len & 0x7FFF);
    }
    let byte_len = len
        .checked_mul(2)
        .ok_or_else(|| anyhow!("AXML string length overflow"))?;
    let str_end = cursor
        .checked_add(byte_len)
        .ok_or_else(|| anyhow!("AXML string length overflow"))?;
    if str_end > end {
        bail!("AXML string out of range");
    }
    let mut units = Vec::with_capacity(len);
    for i in 0..len {
        let o = cursor + 2 * i;
        units.push(u16::from_le_bytes([d[o], d[o + 1]]));
    }
    Ok(String::from_utf16_lossy(&units))
}

fn read_len8(d: &[u8], pos: &mut usize) -> Result<usize> {
    let first = *d.get(*pos).context("AXML UTF-8 string truncated")?;
    *pos += 1;
    if first & 0x80 != 0 {
        let second = *d.get(*pos).context("AXML UTF-8 string truncated")?;
        *pos += 1;
        Ok((((first & 0x7F) as usize) << 8) | second as usize)
    } else {
        Ok(first as usize)
    }
}

fn read_utf8_string(d: &[u8], pos: usize, end: usize) -> Result<String> {
    let mut cursor = pos;
    let _chars = read_len8(d, &mut cursor)?;
    let byte_len = read_len8(d, &mut cursor)?;
    let str_end = cursor
        .checked_add(byte_len)
        .ok_or_else(|| anyhow!("AXML string length overflow"))?;
    if str_end > end {
        bail!("AXML string out of range");
    }
    Ok(String::from_utf8_lossy(&d[cursor..str_end]).into_owned())
}

enum AttrVal {
    Str(String),
    Int(i64),
    Bool(bool),
    Other,
}

struct RawAttr {
    name: String,
    value: AttrVal,
}

fn parse_start_element(
    d: &[u8],
    start: usize,
    chunk_end: usize,
    header_size: usize,
    strings: &[String],
) -> Result<(String, Vec<RawAttr>)> {
    if header_size < 16 {
        bail!("AXML element header out of range");
    }
    let name_idx = rd32(d, start + 20).context("AXML element truncated")?;
    let name = strings
        .get(name_idx as usize)
        .ok_or_else(|| anyhow!("AXML element name out of range"))?
        .clone();
    let attr_start = rd16(d, start + 24).context("AXML element truncated")? as usize;
    let attr_size = rd16(d, start + 26).context("AXML element truncated")? as usize;
    let attr_count = rd16(d, start + 28).context("AXML element truncated")? as usize;
    let mut attrs = Vec::new();
    if attr_count > 0 {
        if attr_size < 20 {
            bail!("AXML attribute size too small");
        }
        let base = start
            .checked_add(header_size)
            .and_then(|x| x.checked_add(attr_start))
            .ok_or_else(|| anyhow!("AXML attribute offset overflow"))?;
        let total = attr_count
            .checked_mul(attr_size)
            .ok_or_else(|| anyhow!("AXML attribute count overflow"))?;
        let attrs_end = base
            .checked_add(total)
            .ok_or_else(|| anyhow!("AXML attribute count overflow"))?;
        if base < start || attrs_end > chunk_end {
            bail!("AXML attributes out of range");
        }
        for i in 0..attr_count {
            let a = base + i * attr_size;
            let aname_idx = rd32(d, a + 4).context("AXML attribute truncated")?;
            let aname = strings
                .get(aname_idx as usize)
                .map(|s| local_name(s).to_string())
                .unwrap_or_default();
            let raw = rd32(d, a + 8).context("AXML attribute truncated")?;
            let dtype = *d.get(a + 15).context("AXML attribute truncated")?;
            let data = rd32(d, a + 16).context("AXML attribute truncated")?;
            let value = match dtype {
                0x03 => {
                    let idx = if raw != NO_INDEX { raw } else { data } as usize;
                    AttrVal::Str(strings.get(idx).cloned().unwrap_or_default())
                }
                0x01 => AttrVal::Other,
                0x10 | 0x11 => AttrVal::Int(data as i32 as i64),
                0x12 => AttrVal::Bool(data != 0),
                _ => {
                    if raw != NO_INDEX {
                        strings
                            .get(raw as usize)
                            .cloned()
                            .map(AttrVal::Str)
                            .unwrap_or(AttrVal::Other)
                    } else {
                        AttrVal::Other
                    }
                }
            };
            attrs.push(RawAttr {
                name: aname,
                value,
            });
        }
    }
    Ok((name, attrs))
}

fn attr_string(attrs: &[RawAttr], name: &str) -> Option<String> {
    attrs.iter().find_map(|a| {
        if a.name != name {
            return None;
        }
        match &a.value {
            AttrVal::Str(s) => Some(s.clone()),
            AttrVal::Int(i) => Some(i.to_string()),
            AttrVal::Bool(b) => Some(b.to_string()),
            AttrVal::Other => None,
        }
    })
}

fn attr_u32(attrs: &[RawAttr], name: &str) -> Option<u32> {
    attrs.iter().find_map(|a| {
        if a.name != name {
            return None;
        }
        match &a.value {
            AttrVal::Int(i) if *i >= 0 => Some(*i as u32),
            AttrVal::Str(s) => s.parse::<u32>().ok(),
            _ => None,
        }
    })
}

fn resolve_component_name(package: &str, name: &str) -> String {
    if name.is_empty() {
        String::new()
    } else if name.starts_with('.') {
        format!("{package}{name}")
    } else if name.contains('.') {
        name.to_string()
    } else {
        format!("{package}.{name}")
    }
}

fn parse_binary_manifest(data: &[u8]) -> Result<ApkManifestInfo> {
    let total = rd32(data, 4).context("AXML header truncated")? as usize;
    if total < 8 || total > data.len() {
        bail!("AXML total size out of range");
    }
    let mut strings: Vec<String> = Vec::new();
    let mut info = ApkManifestInfo::default();
    let mut activities: Vec<(String, bool, bool)> = Vec::new();
    let mut in_filter = false;
    let mut off = 8usize;

    while off + 8 <= total {
        let ty = rd16(data, off).context("AXML chunk header truncated")?;
        let hs = rd16(data, off + 2).context("AXML chunk header truncated")? as usize;
        let sz = rd32(data, off + 4).context("AXML chunk header truncated")? as usize;
        if sz < 8 || hs < 8 || hs > sz {
            bail!("AXML chunk header size out of range");
        }
        let chunk_end = off
            .checked_add(sz)
            .ok_or_else(|| anyhow!("AXML chunk out of range"))?;
        if chunk_end > total {
            bail!("AXML chunk out of range");
        }
        match ty {
            CHUNK_STRING_POOL => {
                strings = parse_string_pool(data, off, hs, sz)?;
            }
            CHUNK_START_ELEMENT => {
                let (name, attrs) = parse_start_element(data, off, chunk_end, hs, &strings)?;
                match name.as_str() {
                    "manifest" => {
                        if let Some(v) = attr_string(&attrs, "package") {
                            info.package = v;
                        }
                        if let Some(v) = attr_u32(&attrs, "versionCode") {
                            info.version_code = v as u64;
                        }
                        if let Some(v) = attr_string(&attrs, "versionName") {
                            info.version_name = v;
                        }
                    }
                    "uses-sdk" => {
                        if let Some(v) = attr_u32(&attrs, "minSdkVersion") {
                            info.min_sdk = Some(v);
                        }
                        if let Some(v) = attr_u32(&attrs, "targetSdkVersion") {
                            info.target_sdk = Some(v);
                        }
                    }
                    "uses-permission" | "uses-permission-sdk-23" => {
                        if let Some(v) = attr_string(&attrs, "name") {
                            if !info.permissions.contains(&v) {
                                info.permissions.push(v);
                            }
                        }
                    }
                    "application" => {
                        if let Some(v) = attr_string(&attrs, "label") {
                            info.label = v;
                        }
                    }
                    "activity" | "activity-alias" => {
                        let raw = attr_string(&attrs, "name").unwrap_or_default();
                        let resolved = resolve_component_name(&info.package, &raw);
                        if !resolved.is_empty() {
                            activities.push((resolved, false, false));
                        }
                        in_filter = false;
                    }
                    "intent-filter" => {
                        if !activities.is_empty() {
                            in_filter = true;
                        }
                    }
                    "action" => {
                        if in_filter {
                            if let Some(v) = attr_string(&attrs, "name") {
                                if v == "android.intent.action.MAIN" {
                                    if let Some(last) = activities.last_mut() {
                                        last.1 = true;
                                    }
                                }
                            }
                        }
                    }
                    "category" => {
                        if in_filter {
                            if let Some(v) = attr_string(&attrs, "name") {
                                if v == "android.intent.category.LAUNCHER" {
                                    if let Some(last) = activities.last_mut() {
                                        last.2 = true;
                                    }
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            CHUNK_END_ELEMENT => {
                if let Some(name_idx) = rd32(data, off + 20) {
                    if let Some(name) = strings.get(name_idx as usize) {
                        if name == "intent-filter" {
                            in_filter = false;
                        }
                    }
                }
            }
            _ => {}
        }
        off = chunk_end;
    }

    finish_manifest(info, &activities)
}

fn finish_manifest(
    mut info: ApkManifestInfo,
    activities: &[(String, bool, bool)],
) -> Result<ApkManifestInfo> {
    info.package = info.package.trim().to_string();
    if info.package.is_empty() {
        bail!("AndroidManifest.xml has no package attribute");
    }
    validate_package_id(&info.package)?;
    if info.version_name.trim().is_empty() {
        info.version_name = if info.version_code != 0 {
            info.version_code.to_string()
        } else {
            "0".to_string()
        };
    }
    if info.label.trim().is_empty() || info.label.starts_with('@') {
        info.label = info
            .package
            .rsplit('.')
            .next()
            .unwrap_or(&info.package)
            .to_string();
    }
    info.launch_activity = activities
        .iter()
        .find(|(_, main, launcher)| *main && *launcher)
        .or_else(|| activities.first())
        .map(|(name, _, _)| name.clone());
    Ok(info)
}

// ----- minimal text XML manifest fallback -----

fn xml_attr(tag: &str, name: &str) -> Option<String> {
    for candidate in [name.to_string(), format!("android:{name}")] {
        let mut search_from = 0usize;
        while let Some(rel) = tag[search_from..].find(&candidate) {
            let idx = search_from + rel;
            let bytes = tag.as_bytes();
            let before_ok = idx == 0 || bytes[idx - 1].is_ascii_whitespace();
            let mut p = idx + candidate.len();
            while p < bytes.len() && bytes[p].is_ascii_whitespace() {
                p += 1;
            }
            if before_ok && p < bytes.len() && bytes[p] == b'=' {
                p += 1;
                while p < bytes.len() && bytes[p].is_ascii_whitespace() {
                    p += 1;
                }
                if p < bytes.len() && (bytes[p] == b'"' || bytes[p] == b'\'') {
                    let quote = bytes[p] as char;
                    let start = p + 1;
                    if let Some(end_rel) = tag[start..].find(quote) {
                        return Some(tag[start..start + end_rel].to_string());
                    }
                }
            }
            search_from = idx + candidate.len();
        }
    }
    None
}

fn parse_text_manifest(data: &[u8]) -> Result<ApkManifestInfo> {
    let text = std::str::from_utf8(data).context("text AndroidManifest.xml is not UTF-8")?;
    let mut info = ApkManifestInfo::default();
    let mut activities: Vec<(String, bool, bool)> = Vec::new();

    if let Some(pos) = text.find("<manifest") {
        let tag_end = text[pos..].find('>').map(|e| pos + e).unwrap_or(text.len());
        let tag = &text[pos..tag_end];
        info.package = xml_attr(tag, "package").unwrap_or_default();
        if let Some(v) = xml_attr(tag, "versionCode").and_then(|s| s.trim().parse::<u32>().ok()) {
            info.version_code = v as u64;
        }
        info.version_name = xml_attr(tag, "versionName").unwrap_or_default();
    }
    if let Some(pos) = text.find("<uses-sdk") {
        let tag_end = text[pos..].find('>').map(|e| pos + e).unwrap_or(text.len());
        let tag = &text[pos..tag_end];
        info.min_sdk = xml_attr(tag, "minSdkVersion").and_then(|s| s.parse().ok());
        info.target_sdk = xml_attr(tag, "targetSdkVersion").and_then(|s| s.parse().ok());
    }
    if let Some(pos) = text.find("<application") {
        let tag_end = text[pos..].find('>').map(|e| pos + e).unwrap_or(text.len());
        info.label = xml_attr(&text[pos..tag_end], "label").unwrap_or_default();
    }

    let mut search = 0usize;
    while let Some(rel) = text[search..].find("<uses-permission") {
        let pos = search + rel;
        let Some(end_rel) = text[pos..].find('>') else { break };
        let tag = &text[pos..pos + end_rel];
        if let Some(name) = xml_attr(tag, "name") {
            if !info.permissions.contains(&name) {
                info.permissions.push(name);
            }
        }
        search = pos + end_rel + 1;
    }

    let mut search = 0usize;
    while let Some(rel) = text[search..].find("<activity") {
        let pos = search + rel;
        let after = text[pos + "<activity".len()..].chars().next();
        if let Some(c) = after {
            if c != '>' && !c.is_ascii_whitespace() {
                search = pos + "<activity".len();
                continue;
            }
        }
        let Some(tag_end_rel) = text[pos..].find('>') else { break };
        let tag_end = pos + tag_end_rel;
        let tag = &text[pos..tag_end];
        let raw = xml_attr(tag, "name").unwrap_or_default();
        let resolved = resolve_component_name(&info.package, &raw);
        let body_end = text[tag_end..]
            .find("</activity>")
            .map(|e| tag_end + e)
            .unwrap_or(text.len());
        let body = &text[tag_end..body_end];
        let main = body.contains("android.intent.action.MAIN");
        let launcher = body.contains("android.intent.category.LAUNCHER");
        if !resolved.is_empty() {
            activities.push((resolved, main, launcher));
        }
        search = body_end.max(pos + 1);
    }

    finish_manifest(info, &activities)
}

// ----- signature presence and SHA-256 -----

fn has_apk_signing_block(bytes: &[u8]) -> bool {
    const MAGIC: &[u8; 16] = b"APK Sig Block 42";
    const EOCD_SIG: u32 = 0x0605_4B50;
    if bytes.len() < 22 {
        return false;
    }
    let min_pos = bytes.len().saturating_sub(22 + 0xFFFF);
    let mut pos = bytes.len() - 22;
    loop {
        if rd32(bytes, pos) == Some(EOCD_SIG) {
            let Some(cd_offset) = rd32(bytes, pos + 16) else {
                return false;
            };
            let cd_offset = cd_offset as usize;
            if cd_offset >= MAGIC.len() && cd_offset <= bytes.len() {
                return &bytes[cd_offset - MAGIC.len()..cd_offset] == MAGIC;
            }
            return false;
        }
        if pos == min_pos {
            return false;
        }
        pos -= 1;
    }
}

/// Detect signature-presence markers (v1 JAR files and/or APK Signing Block).
pub fn detect_signature(bytes: &[u8], entry_names: &[String]) -> SignatureStatus {
    let mut has_sf = false;
    let mut has_block = false;
    for name in entry_names {
        let upper = name.to_ascii_uppercase();
        let Some(rest) = upper.strip_prefix("META-INF/") else {
            continue;
        };
        if rest.contains('/') {
            continue;
        }
        if rest.ends_with(".SF") {
            has_sf = true;
        } else if rest.ends_with(".RSA") || rest.ends_with(".DSA") || rest.ends_with(".EC") {
            has_block = true;
        }
    }
    let v1 = has_sf && has_block;
    let v2 = has_apk_signing_block(bytes);
    match (v1, v2) {
        (true, true) => SignatureStatus::V1AndV2Signed,
        (true, false) => SignatureStatus::V1JarSigned,
        (false, true) => SignatureStatus::V2Signed,
        (false, false) => SignatureStatus::Unsigned,
    }
}

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

fn sha256_compress(state: &mut [u32; 8], chunk: &[u8]) {
    let mut w = [0u32; 64];
    for i in 0..16 {
        w[i] = u32::from_be_bytes([
            chunk[4 * i],
            chunk[4 * i + 1],
            chunk[4 * i + 2],
            chunk[4 * i + 3],
        ]);
    }
    for i in 16..64 {
        let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
        let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
        w[i] = w[i - 16]
            .wrapping_add(s0)
            .wrapping_add(w[i - 7])
            .wrapping_add(s1);
    }
    let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *state;
    for i in 0..64 {
        let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
        let ch = (e & f) ^ ((!e) & g);
        let temp1 = h
            .wrapping_add(s1)
            .wrapping_add(ch)
            .wrapping_add(SHA256_K[i])
            .wrapping_add(w[i]);
        let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
        let maj = (a & b) ^ (a & c) ^ (b & c);
        let temp2 = s0.wrapping_add(maj);
        h = g;
        g = f;
        f = e;
        e = d.wrapping_add(temp1);
        d = c;
        c = b;
        b = a;
        a = temp1.wrapping_add(temp2);
    }
    state[0] = state[0].wrapping_add(a);
    state[1] = state[1].wrapping_add(b);
    state[2] = state[2].wrapping_add(c);
    state[3] = state[3].wrapping_add(d);
    state[4] = state[4].wrapping_add(e);
    state[5] = state[5].wrapping_add(f);
    state[6] = state[6].wrapping_add(g);
    state[7] = state[7].wrapping_add(h);
}

/// Pure-Rust SHA-256 (FIPS 180-4) returning lowercase hex.
pub fn sha256_hex(data: &[u8]) -> String {
    let mut state: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let full = data.len() / 64 * 64;
    for chunk in data[..full].chunks_exact(64) {
        sha256_compress(&mut state, chunk);
    }
    let rem = &data[full..];
    let mut tail = [0u8; 128];
    tail[..rem.len()].copy_from_slice(rem);
    tail[rem.len()] = 0x80;
    let tail_len = if rem.len() < 56 { 64 } else { 128 };
    let bit_len = (data.len() as u64).wrapping_mul(8);
    tail[tail_len - 8..tail_len].copy_from_slice(&bit_len.to_be_bytes());
    for chunk in tail[..tail_len].chunks_exact(64) {
        sha256_compress(&mut state, chunk);
    }
    let mut out = String::with_capacity(64);
    for word in state {
        out.push_str(&format!("{word:08x}"));
    }
    out
}

fn normalize_sha256(digest: &str) -> Result<String> {
    let trimmed = digest.trim();
    let trimmed = trimmed
        .strip_prefix("sha256:")
        .or_else(|| trimmed.strip_prefix("SHA256:"))
        .unwrap_or(trimmed);
    if trimmed.len() != 64 || !trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        bail!("invalid SHA-256 digest: '{digest}' (expected 64 hex characters)");
    }
    Ok(trimmed.to_ascii_lowercase())
}

fn read_sidecar_sha256(apk_path: &Path) -> Option<String> {
    let sidecar = PathBuf::from(format!("{}.sha256", apk_path.display()));
    let text = fs::read_to_string(sidecar).ok()?;
    let token = text.split_whitespace().next()?;
    normalize_sha256(token).ok()
}

// ----- package id and path safety -----

/// Validate an Android package id and reject path traversal.
pub fn validate_package_id(package_id: &str) -> Result<()> {
    if package_id.is_empty() || package_id.len() > 255 {
        bail!("invalid Android package id: '{package_id}'");
    }
    let segments: Vec<&str> = package_id.split('.').collect();
    if segments.len() < 2 {
        bail!("invalid Android package id (need at least two segments): '{package_id}'");
    }
    for seg in &segments {
        let mut chars = seg.chars();
        let Some(first) = chars.next() else {
            bail!("invalid Android package id: '{package_id}'");
        };
        if !first.is_ascii_alphabetic() && first != '_' {
            bail!("invalid Android package id segment '{seg}' in '{package_id}'");
        }
        if !chars.all(|c| c.is_ascii_alphanumeric() || c == '_') {
            bail!("invalid Android package id segment '{seg}' in '{package_id}'");
        }
    }
    Ok(())
}

fn sanitize_rel_path(rel: &str) -> Result<PathBuf> {
    if rel.is_empty() || rel.contains('\0') || rel.contains('\\') {
        bail!("unsafe APK entry path: '{rel}'");
    }
    let mut out = PathBuf::new();
    for seg in rel.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." || seg.contains(':') {
            bail!("unsafe APK entry path: '{rel}'");
        }
        out.push(seg);
    }
    if out.as_os_str().is_empty() {
        bail!("empty APK entry path");
    }
    Ok(out)
}

fn shell_quote(s: &str) -> String {
    if s.is_empty() {
        return "''".to_string();
    }
    let simple = s.bytes().all(|b| {
        b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'/' | b':' | b'\\' | b'=')
    });
    if simple {
        s.to_string()
    } else {
        format!("\"{}\"", s.replace('"', "\\\""))
    }
}

// ----- metadata persistence -----

fn escape_meta(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    for c in v.chars() {
        match c {
            '%' => out.push_str("%25"),
            '\t' => out.push_str("%09"),
            '\n' => out.push_str("%0A"),
            '\r' => out.push_str("%0D"),
            _ => out.push(c),
        }
    }
    out
}

fn unescape_meta(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    let mut rest = v;
    while let Some(pos) = rest.find('%') {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + 1..];
        if after.len() >= 2 && after.is_char_boundary(2) {
            if let Ok(byte) = u8::from_str_radix(&after[..2], 16) {
                out.push(byte as char);
                rest = &after[2..];
                continue;
            }
        }
        out.push('%');
        rest = after;
    }
    out.push_str(rest);
    out
}

fn write_meta(path: &Path, pkg: &InstalledPackage) -> Result<()> {
    let mut content = String::new();
    content.push_str("format=1\n");
    content.push_str(&format!("package_id={}\n", escape_meta(&pkg.package_id)));
    content.push_str(&format!("label={}\n", escape_meta(&pkg.label)));
    content.push_str(&format!("version_code={}\n", pkg.version_code));
    content.push_str(&format!("version_name={}\n", escape_meta(&pkg.version_name)));
    content.push_str(&format!(
        "launch_activity={}\n",
        escape_meta(pkg.launch_activity.as_deref().unwrap_or(""))
    ));
    content.push_str(&format!(
        "permissions={}\n",
        escape_meta(&pkg.permissions.join(","))
    ));
    content.push_str(&format!("source={}\n", pkg.source.as_str()));
    content.push_str(&format!("sha256={}\n", pkg.sha256));
    content.push_str(&format!("signature={}\n", pkg.signature.as_str()));
    content.push_str(&format!(
        "native_libs={}\n",
        escape_meta(&pkg.native_libs.join(","))
    ));
    content.push_str(&format!("asset_count={}\n", pkg.asset_count));
    content.push_str(&format!(
        "microg_signature_compat={}\n",
        pkg.microg_signature_compat
    ));
    fs::write(path, content).with_context(|| format!("failed to write {}", path.display()))?;
    Ok(())
}

fn read_meta(install_dir: &Path) -> Option<InstalledPackage> {
    let text = fs::read_to_string(install_dir.join(META_FILE)).ok()?;
    let mut fields: BTreeMap<String, String> = BTreeMap::new();
    for line in text.lines() {
        if let Some((k, v)) = line.split_once('=') {
            fields.insert(k.trim().to_string(), unescape_meta(v));
        }
    }
    let package_id = fields.get("package_id")?.clone();
    validate_package_id(&package_id).ok()?;
    let source = InstallSource::from_str(fields.get("source")?)?;
    let signature = SignatureStatus::from_str(fields.get("signature")?)?;
    let sha256 = fields.get("sha256")?.clone();
    if sha256.len() != 64 {
        return None;
    }
    let split_list = |key: &str| -> Vec<String> {
        fields
            .get(key)
            .map(|s| {
                s.split(',')
                    .filter(|item| !item.is_empty())
                    .map(|item| item.to_string())
                    .collect()
            })
            .unwrap_or_default()
    };
    let launch_activity = fields
        .get("launch_activity")
        .filter(|s| !s.is_empty())
        .cloned();
    let assets_dir = install_dir.join("assets");
    let data_dir = install_dir.join("data");
    Some(InstalledPackage {
        package_id,
        label: fields.get("label").cloned().unwrap_or_default(),
        version_name: fields.get("version_name").cloned().unwrap_or_default(),
        version_code: fields
            .get("version_code")
            .and_then(|s| s.parse().ok())
            .unwrap_or(0),
        launch_activity,
        permissions: split_list("permissions"),
        source,
        sha256,
        signature,
        native_libs: split_list("native_libs"),
        asset_count: fields
            .get("asset_count")
            .and_then(|s| s.parse().ok())
            .unwrap_or(0),
        microg_signature_compat: fields
            .get("microg_signature_compat")
            .map(|s| s == "true")
            .unwrap_or(false),
        install_dir: install_dir.to_path_buf(),
        apk_path: install_dir.join("base.apk"),
        libs_dir: install_dir.join("lib").join("arm64-v8a"),
        assets_dir,
        data_dir,
    })
}

fn load_microg_config(root: &Path) -> MicroGCompatConfig {
    let mut config = MicroGCompatConfig::default();
    if let Ok(text) = fs::read_to_string(root.join(MICROG_CONFIG_FILE)) {
        for line in text.lines() {
            if let Some((k, v)) = line.split_once('=') {
                if k.trim() == "signature_compat" {
                    config.signature_compat = v.trim() == "true";
                }
            }
        }
    }
    config.play_integrity_spoof = false;
    config
}
