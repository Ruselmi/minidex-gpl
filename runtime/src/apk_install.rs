// SPDX-License-Identifier: GPL-3.0-or-later
//! Runtime-side APK installer: validation, safe extraction, an in-memory
//! package registry, uninstall, and launch-intent construction.
//!
//! The install pipeline reuses [`crate::apk::Apk`] for the ZIP container and
//! the binary AXML manifest, and [`crate::res::parse_arsc`] to sanity-check
//! `resources.arsc` when present. Nothing is executed or loaded natively:
//! extraction only stages files under the app data directory and swaps the
//! staging tree into place after every step succeeded.
//!
//! Signatures are sanity-checked structurally (APK Signing Block layout, v2/v3
//! signer framing, and v1 `META-INF` presence) but never cryptographically
//! verified. See `runtime/notes/apk-install.md` for the exact limits.

use crate::apk::{Apk, ComponentKind};
use crate::permissions::normalize_permission;
use crate::res::parse_arsc;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Default ABI preference when the caller does not pin one.
pub const DEFAULT_ABI_PREFERENCE: &[&str] = &["arm64-v8a", "armeabi-v7a", "x86_64", "x86"];

pub const LAUNCH_ACTION: &str = "android.intent.action.MAIN";
pub const LAUNCHER_CATEGORY: &str = "android.intent.category.LAUNCHER";
pub const FLAG_ACTIVITY_NEW_TASK: u32 = 0x1000_0000;

const EOCD_MAGIC: &[u8; 4] = b"PK\x05\x06";
const APK_SIG_BLOCK_MAGIC: &[u8; 16] = b"APK Sig Block 42";
const V2_SCHEME_ID: u32 = 0x7109_871a;
const V3_SCHEME_ID: u32 = 0xf053_68c0;
const V31_SCHEME_ID: u32 = 0x1b93_ad61;

static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

fn temp_suffix() -> String {
    format!(
        "{}-{}",
        std::process::id(),
        NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
    )
}

/// Options for [`PackageRegistry::install`].
#[derive(Clone, Debug)]
pub struct InstallOptions {
    /// Explicit ABI to extract native libraries for. When set, the ABI must be
    /// present in the APK or the install fails.
    pub abi: Option<String>,
    /// ABI preference order used when `abi` is `None`.
    pub abi_preference: Vec<String>,
    /// Reject APKs without any v1/v2/v3 signature marker.
    pub require_signature: bool,
}

impl Default for InstallOptions {
    fn default() -> Self {
        InstallOptions {
            abi: None,
            abi_preference: DEFAULT_ABI_PREFERENCE
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
            require_signature: false,
        }
    }
}

/// Structural signature facts. Cryptographic verification is out of scope.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SignatureInfo {
    /// A matching `META-INF/*.SF` and `META-INF/*.RSA|DSA|EC` pair exists.
    pub v1_jar: bool,
    /// APK Signature Scheme v2 block is present and structurally valid.
    pub v2: bool,
    /// APK Signature Scheme v3 block is present and structurally valid.
    pub v3: bool,
    /// APK Signature Scheme v3.1 block is present.
    pub v3_1: bool,
    /// Total size field of the APK Signing Block, when present.
    pub block_size: Option<u64>,
    /// Raw ID-value pair ids in the APK Signing Block, in file order.
    pub scheme_ids: Vec<u32>,
}

impl SignatureInfo {
    pub fn is_signed(&self) -> bool {
        self.v1_jar || self.v2 || self.v3 || self.v3_1
    }
}

/// One installed package record held by [`PackageRegistry`].
#[derive(Clone, Debug)]
pub struct InstalledPackage {
    pub package: String,
    pub version_code: Option<u32>,
    pub version_name: Option<String>,
    pub min_sdk: Option<u32>,
    pub target_sdk: Option<u32>,
    pub label: Option<String>,
    pub main_activity: Option<String>,
    pub activities: Vec<String>,
    pub services: Vec<String>,
    pub receivers: Vec<String>,
    pub providers: Vec<String>,
    pub permissions: Vec<String>,
    pub abi: Option<String>,
    /// Extracted native libraries as paths relative to `data_dir`
    /// (`lib/<abi>/<name>.so`).
    pub native_libs: Vec<String>,
    /// Extracted assets as paths relative to `data_dir/assets/`.
    pub assets: Vec<String>,
    pub base_apk: PathBuf,
    pub data_dir: PathBuf,
    pub source_apk: PathBuf,
    pub apk_size: u64,
    pub signature: SignatureInfo,
}

/// Result of [`PackageRegistry::launch_intent`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchIntent {
    pub action: String,
    pub categories: Vec<String>,
    pub package: String,
    pub activity: String,
    /// `<package>/<activity>`, matching `am start -n`.
    pub component: String,
    pub flags: u32,
}

/// In-memory package registry. Records are keyed by package name.
#[derive(Clone, Debug, Default)]
pub struct PackageRegistry {
    packages: BTreeMap<String, InstalledPackage>,
}

impl PackageRegistry {
    pub fn new() -> Self {
        PackageRegistry::default()
    }

    pub fn install(
        &mut self,
        apk_path: &Path,
        data_root: &Path,
        options: &InstallOptions,
    ) -> Result<InstalledPackage, String> {
        let source_meta = fs::metadata(apk_path)
            .map_err(|e| format!("cannot open APK {}: {e}", apk_path.display()))?;
        if !source_meta.is_file() {
            return Err(format!("not an APK file: {}", apk_path.display()));
        }
        let apk = Apk::load(apk_path)
            .map_err(|e| format!("invalid APK {}: {e}", apk_path.display()))?;
        validate_apk(&apk)?;

        let signature = inspect_signature(apk_path)
            .map_err(|e| format!("invalid APK signature data: {e}"))?;
        if options.require_signature && !signature.is_signed() {
            return Err(format!(
                "APK is not signed (v1/v2/v3): {}",
                apk_path.display()
            ));
        }

        let permissions = read_manifest_permissions(&apk)?;
        let selected_abi = select_abi(&apk, options)?;
        let (native_entries, installed_libs) = match &selected_abi {
            Some(abi) => {
                let entries: Vec<String> = apk
                    .native_libs()
                    .into_iter()
                    .filter(|(a, _)| a == abi)
                    .map(|(_, entry)| entry)
                    .collect();
                let installed: Vec<String> = entries
                    .iter()
                    .map(|entry| format!("lib/{abi}/{}", entry.rsplit('/').next().unwrap_or("")))
                    .collect();
                (entries, installed)
            }
            None => (Vec::new(), Vec::new()),
        };

        let asset_entries = apk.assets();
        let mut asset_rels: Vec<String> = Vec::with_capacity(asset_entries.len());
        for entry in &asset_entries {
            let rel = entry
                .strip_prefix("assets/")
                .ok_or_else(|| format!("unexpected asset entry: {entry}"))?;
            safe_relative_path(rel)
                .map_err(|e| format!("unsafe asset path {entry}: {e}"))?;
            asset_rels.push(rel.to_string());
        }

        fs::create_dir_all(data_root)
            .map_err(|e| format!("cannot create data root {}: {e}", data_root.display()))?;

        let package = apk.manifest.package.clone();
        let final_dir = data_root.join(&package);
        let staging = data_root.join(format!(".staging-{package}-{}", temp_suffix()));

        let staged = (|| -> Result<InstalledPackage, String> {
            fs::create_dir_all(&staging)
                .map_err(|e| format!("cannot create staging dir: {e}"))?;

            let base_dst = staging.join("base.apk");
            fs::copy(apk_path, &base_dst)
                .map_err(|e| format!("cannot copy base APK: {e}"))?;
            let copied_len = fs::metadata(&base_dst)
                .map_err(|e| format!("cannot stat copied base APK: {e}"))?
                .len();
            if copied_len != source_meta.len() {
                return Err(format!(
                    "base APK copy size mismatch: expected {}, got {copied_len}",
                    source_meta.len()
                ));
            }

            for entry in &native_entries {
                let abi = selected_abi.as_deref().unwrap_or_default();
                let name = entry.rsplit('/').next().unwrap_or_default();
                let dest_dir = staging.join("lib").join(abi);
                apk.extract_native_lib(abi, name, &dest_dir)?;
            }

            let assets_root = staging.join("assets");
            for (entry, rel) in asset_entries.iter().zip(asset_rels.iter()) {
                let bytes = apk.read_asset(rel)?;
                let dest = safe_join(&assets_root, rel)?;
                if let Some(parent) = dest.parent() {
                    fs::create_dir_all(parent)
                        .map_err(|e| format!("cannot create asset dir: {e}"))?;
                }
                fs::write(&dest, &bytes)
                    .map_err(|e| format!("cannot write asset {entry}: {e}"))?;
            }

            let m = &apk.manifest;
            let mut activities = Vec::new();
            let mut services = Vec::new();
            let mut receivers = Vec::new();
            let mut providers = Vec::new();
            for c in &m.components {
                match c.kind {
                    ComponentKind::Activity | ComponentKind::ActivityAlias => {
                        activities.push(c.name.clone())
                    }
                    ComponentKind::Service => services.push(c.name.clone()),
                    ComponentKind::Receiver => receivers.push(c.name.clone()),
                    ComponentKind::Provider => providers.push(c.name.clone()),
                }
            }

            Ok(InstalledPackage {
                package: package.clone(),
                version_code: m.version_code,
                version_name: m.version_name.clone(),
                min_sdk: m.min_sdk,
                target_sdk: m.target_sdk,
                label: m.application_label.clone(),
                main_activity: m.main_activity.clone(),
                activities,
                services,
                receivers,
                providers,
                permissions: permissions.clone(),
                abi: selected_abi.clone(),
                native_libs: installed_libs.clone(),
                assets: asset_rels.clone(),
                base_apk: final_dir.join("base.apk"),
                data_dir: final_dir.clone(),
                source_apk: apk_path.to_path_buf(),
                apk_size: source_meta.len(),
                signature: signature.clone(),
            })
        })();

        let mut record = match staged {
            Ok(record) => record,
            Err(e) => {
                let _ = fs::remove_dir_all(&staging);
                return Err(e);
            }
        };

        if final_dir.exists() {
            let backup = data_root.join(format!(".backup-{package}-{}", temp_suffix()));
            if let Err(e) = fs::rename(&final_dir, &backup) {
                let _ = fs::remove_dir_all(&staging);
                return Err(format!("cannot replace existing install for {package}: {e}"));
            }
            if let Err(e) = fs::rename(&staging, &final_dir) {
                let _ = fs::rename(&backup, &final_dir);
                let _ = fs::remove_dir_all(&staging);
                return Err(format!("cannot activate install for {package}: {e}"));
            }
            let _ = fs::remove_dir_all(&backup);
        } else if let Err(e) = fs::rename(&staging, &final_dir) {
            let _ = fs::remove_dir_all(&staging);
            return Err(format!("cannot activate install for {package}: {e}"));
        }

        record.base_apk = final_dir.join("base.apk");
        record.data_dir = final_dir;
        self.packages.insert(package, record.clone());
        Ok(record)
    }

    /// Remove the package from the registry and delete its data directory.
    /// The record is kept if the data directory cannot be moved away.
    pub fn uninstall(&mut self, package: &str) -> Result<InstalledPackage, String> {
        let Some(record) = self.packages.get(package).cloned() else {
            return Err(format!("package not installed: {package}"));
        };
        if record.data_dir.exists() {
            let parent = record
                .data_dir
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| record.data_dir.clone());
            let trash = parent.join(format!(".trash-{package}-{}", temp_suffix()));
            fs::rename(&record.data_dir, &trash).map_err(|e| {
                format!(
                    "cannot remove app data for {package} at {}: {e}",
                    record.data_dir.display()
                )
            })?;
            self.packages.remove(package);
            let _ = fs::remove_dir_all(&trash);
        } else {
            self.packages.remove(package);
        }
        Ok(record)
    }

    pub fn get(&self, package: &str) -> Option<&InstalledPackage> {
        self.packages.get(package)
    }

    pub fn is_installed(&self, package: &str) -> bool {
        self.packages.contains_key(package)
    }

    pub fn list(&self) -> Vec<&InstalledPackage> {
        self.packages.values().collect()
    }

    pub fn len(&self) -> usize {
        self.packages.len()
    }

    pub fn is_empty(&self) -> bool {
        self.packages.is_empty()
    }

    /// Build the MAIN/LAUNCHER intent for the package's launcher activity.
    pub fn launch_intent(&self, package: &str) -> Result<LaunchIntent, String> {
        let record = self
            .get(package)
            .ok_or_else(|| format!("package not installed: {package}"))?;
        let activity = record
            .main_activity
            .clone()
            .ok_or_else(|| format!("no launchable activity for package: {package}"))?;
        Ok(LaunchIntent {
            action: LAUNCH_ACTION.to_string(),
            categories: vec![LAUNCHER_CATEGORY.to_string()],
            package: record.package.clone(),
            activity: activity.clone(),
            component: format!("{}/{}", record.package, activity),
            flags: FLAG_ACTIVITY_NEW_TASK,
        })
    }

    /// Build a MAIN intent for an explicit activity of an installed package.
    /// The activity may be fully qualified, start with `.`, or be a bare
    /// class name relative to the package.
    pub fn launch_intent_for_activity(
        &self,
        package: &str,
        activity: &str,
    ) -> Result<LaunchIntent, String> {
        let record = self
            .get(package)
            .ok_or_else(|| format!("package not installed: {package}"))?;
        let full = if activity.starts_with('.') {
            format!("{package}{activity}")
        } else if !activity.contains('.') {
            format!("{package}.{activity}")
        } else {
            activity.to_string()
        };
        let known = record.activities.iter().any(|a| a == &full)
            || record.main_activity.as_deref() == Some(full.as_str());
        if !known {
            return Err(format!(
                "activity not found in package {package}: {full}"
            ));
        }
        Ok(LaunchIntent {
            action: LAUNCH_ACTION.to_string(),
            categories: vec![LAUNCHER_CATEGORY.to_string()],
            package: record.package.clone(),
            activity: full.clone(),
            component: format!("{}/{}", record.package, full),
            flags: FLAG_ACTIVITY_NEW_TASK,
        })
    }
}

/// Validate a loaded APK's manifest and resources against the runtime's
/// existing parsers.
pub fn validate_apk(apk: &Apk) -> Result<(), String> {
    validate_manifest(&apk.manifest)?;
    if apk.has_resources {
        let bytes = apk
            .read("resources.arsc")
            .map_err(|e| format!("cannot read resources.arsc: {e}"))?;
        parse_arsc(&bytes).map_err(|e| format!("invalid resources.arsc: {e}"))?;
    }
    Ok(())
}

fn validate_manifest(manifest: &crate::apk::Manifest) -> Result<(), String> {
    validate_package_name(&manifest.package)?;
    for component in &manifest.components {
        validate_component_name(&component.name)?;
    }
    if let Some(main) = &manifest.main_activity {
        validate_component_name(main)?;
    }
    Ok(())
}

fn validate_package_name(package: &str) -> Result<(), String> {
    if package.is_empty() {
        return Err("manifest has no package name".into());
    }
    let segments: Vec<&str> = package.split('.').collect();
    if segments.len() < 2 {
        return Err(format!("invalid package name: {package}"));
    }
    for seg in segments {
        let mut chars = seg.chars();
        let Some(first) = chars.next() else {
            return Err(format!("invalid package name: {package}"));
        };
        if !(first.is_ascii_alphabetic() || first == '_') {
            return Err(format!("invalid package name: {package}"));
        }
        if !chars.all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return Err(format!("invalid package name: {package}"));
        }
    }
    Ok(())
}

fn validate_component_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("manifest component has an empty name".into());
    }
    if name.chars().any(|c| {
        c.is_whitespace() || c.is_control() || matches!(c, '/' | '\\' | ':')
    }) {
        return Err(format!("invalid component name: {name}"));
    }
    Ok(())
}

/// Parse `<uses-permission>` / `<uses-permission-sdk-23>` names from the
/// binary AXML manifest. Names are normalized through the permission
/// catalogue and deduplicated in manifest order.
pub fn read_manifest_permissions(apk: &Apk) -> Result<Vec<String>, String> {
    let bytes = apk
        .read("AndroidManifest.xml")
        .map_err(|e| format!("cannot read AndroidManifest.xml: {e}"))?;
    parse_axml_permissions(&bytes)
}

fn select_abi(apk: &Apk, options: &InstallOptions) -> Result<Option<String>, String> {
    let available: BTreeSet<String> = apk
        .native_libs()
        .into_iter()
        .map(|(abi, _)| abi)
        .collect();
    if let Some(requested) = &options.abi {
        if requested.is_empty() {
            return Err("requested ABI is empty".into());
        }
        if !available.contains(requested) {
            return Err(format!(
                "requested ABI not present in APK: {requested} (available: {})",
                available.into_iter().collect::<Vec<_>>().join(", ")
            ));
        }
        return Ok(Some(requested.clone()));
    }
    for abi in &options.abi_preference {
        if available.contains(abi) {
            return Ok(Some(abi.clone()));
        }
    }
    Ok(None)
}

fn safe_relative_path(rel: &str) -> Result<PathBuf, String> {
    if rel.is_empty() {
        return Err("empty path".into());
    }
    if rel.as_bytes().contains(&0) {
        return Err("path contains NUL".into());
    }
    if rel.starts_with('/') || rel.starts_with('\\') {
        return Err(format!("absolute path: {rel}"));
    }
    let bytes = rel.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' {
        return Err(format!("absolute path: {rel}"));
    }
    if rel.contains('\\') {
        return Err(format!("backslash in path: {rel}"));
    }
    let mut out = PathBuf::new();
    for part in rel.split('/') {
        if part.is_empty() || part == "." || part == ".." || part.contains(':') {
            return Err(format!("unsafe path segment: {rel}"));
        }
        out.push(part);
    }
    if out.as_os_str().is_empty() {
        return Err("empty path".into());
    }
    Ok(out)
}

fn safe_join(root: &Path, rel: &str) -> Result<PathBuf, String> {
    let rel = safe_relative_path(rel)?;
    let dest = root.join(rel);
    if !dest.starts_with(root) || dest == root {
        return Err(format!("path escapes destination: {}", dest.display()));
    }
    Ok(dest)
}

// ---------------------------------------------------------------------------
// Signature sanity checks (no cryptographic verification)
// ---------------------------------------------------------------------------

/// Inspect signature markers without verifying any digest or certificate.
pub fn inspect_signature(path: &Path) -> Result<SignatureInfo, String> {
    let mut info = SignatureInfo::default();
    info.v1_jar = has_v1_signature(path)?;

    let mut file = File::open(path)
        .map_err(|e| format!("cannot open APK for signature check: {e}"))?;
    let file_len = file
        .metadata()
        .map_err(|e| format!("cannot stat APK: {e}"))?
        .len();
    if file_len < 22 {
        return Ok(info);
    }

    let tail_len = file_len.min(22 + 65535) as usize;
    let mut tail = vec![0u8; tail_len];
    file.seek(SeekFrom::Start(file_len - tail_len as u64))
        .map_err(|e| format!("cannot seek APK: {e}"))?;
    file.read_exact(&mut tail)
        .map_err(|e| format!("cannot read APK tail: {e}"))?;
    let Some(eocd_pos) = find_eocd(&tail) else {
        return Ok(info);
    };
    let eocd = &tail[eocd_pos..];
    let cd_size = u32::from_le_bytes([eocd[12], eocd[13], eocd[14], eocd[15]]) as u64;
    let cd_offset = u32::from_le_bytes([eocd[16], eocd[17], eocd[18], eocd[19]]) as u64;
    if cd_offset == u32::MAX as u64 || cd_size == u32::MAX as u64 {
        // ZIP64: the classic EOCD does not carry the real central directory
        // offset, so the signing block cannot be located here.
        return Ok(info);
    }

    if cd_offset < 24 {
        return Ok(info);
    }
    let mut footer = [0u8; 24];
    file.seek(SeekFrom::Start(cd_offset - 24))
        .map_err(|e| format!("cannot seek APK signing block: {e}"))?;
    file.read_exact(&mut footer)
        .map_err(|e| format!("cannot read APK signing block footer: {e}"))?;
    if &footer[8..24] != APK_SIG_BLOCK_MAGIC {
        return Ok(info);
    }

    let footer_size = u64::from_le_bytes(footer[0..8].try_into().unwrap());
    let total = footer_size
        .checked_add(8)
        .ok_or_else(|| "malformed APK Signing Block: size overflow".to_string())?;
    if total < 32 || total > cd_offset {
        return Err(format!(
            "malformed APK Signing Block: size {footer_size} out of range"
        ));
    }
    let block_start = cd_offset - total;
    let mut block = vec![0u8; total as usize];
    file.seek(SeekFrom::Start(block_start))
        .map_err(|e| format!("cannot seek APK signing block: {e}"))?;
    file.read_exact(&mut block)
        .map_err(|e| format!("cannot read APK signing block: {e}"))?;
    let header_size = u64::from_le_bytes(block[0..8].try_into().unwrap());
    if header_size != footer_size {
        return Err(format!(
            "malformed APK Signing Block: header size {header_size} != footer size {footer_size}"
        ));
    }

    let pairs_end = total as usize - 24;
    let pairs = &block[8..pairs_end];
    let mut ids: Vec<u32> = Vec::new();
    let mut i = 0usize;
    while i < pairs.len() {
        if i + 8 > pairs.len() {
            return Err("malformed APK Signing Block: truncated pair length".into());
        }
        let plen = u64::from_le_bytes(pairs[i..i + 8].try_into().unwrap());
        if plen < 4 || plen > (pairs.len() - i) as u64 - 8 {
            return Err(format!(
                "malformed APK Signing Block: pair length {plen} out of range"
            ));
        }
        let pair_end = i + 8 + plen as usize;
        let id = u32::from_le_bytes(pairs[i + 8..i + 12].try_into().unwrap());
        if ids.contains(&id) {
            return Err(format!(
                "malformed APK Signing Block: duplicate block id 0x{id:08x}"
            ));
        }
        let value = &pairs[i + 12..pair_end];
        if id == V2_SCHEME_ID {
            validate_v2_value(value)
                .map_err(|e| format!("malformed APK Signature Scheme v2 block: {e}"))?;
        } else if id == V3_SCHEME_ID {
            validate_v3_value(value)
                .map_err(|e| format!("malformed APK Signature Scheme v3 block: {e}"))?;
        }
        ids.push(id);
        i = pair_end;
    }

    info.v2 = ids.contains(&V2_SCHEME_ID);
    info.v3 = ids.contains(&V3_SCHEME_ID);
    info.v3_1 = ids.contains(&V31_SCHEME_ID);
    info.block_size = Some(footer_size);
    info.scheme_ids = ids;
    Ok(info)
}

fn find_eocd(tail: &[u8]) -> Option<usize> {
    if tail.len() < 22 {
        return None;
    }
    let mut pos = tail.len() - 22;
    loop {
        if &tail[pos..pos + 4] == EOCD_MAGIC {
            let comment_len =
                u16::from_le_bytes([tail[pos + 20], tail[pos + 21]]) as usize;
            if pos + 22 + comment_len == tail.len() {
                return Some(pos);
            }
        }
        if pos == 0 {
            return None;
        }
        pos -= 1;
    }
}

fn has_v1_signature(path: &Path) -> Result<bool, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
    let mut sf_stems: Vec<String> = Vec::new();
    let mut block_stems: Vec<String> = Vec::new();
    for i in 0..zip.len() {
        let name = match zip.by_index(i) {
            Ok(f) => f.name().to_string(),
            Err(_) => continue,
        };
        let Some(rest) = name.strip_prefix("META-INF/") else {
            continue;
        };
        if rest.contains('/') || rest.is_empty() {
            continue;
        }
        let upper = rest.to_ascii_uppercase();
        if let Some(stem) = upper.strip_suffix(".SF") {
            sf_stems.push(stem.to_string());
        } else if let Some(stem) = upper
            .strip_suffix(".RSA")
            .or_else(|| upper.strip_suffix(".DSA"))
            .or_else(|| upper.strip_suffix(".EC"))
        {
            block_stems.push(stem.to_string());
        }
    }
    Ok(sf_stems
        .iter()
        .any(|stem| block_stems.iter().any(|b| b == stem)))
}

fn read_u32_prefixed<'a>(data: &'a [u8], pos: &mut usize, what: &str) -> Result<&'a [u8], String> {
    if *pos + 4 > data.len() {
        return Err(format!("truncated {what} length"));
    }
    let len = u32::from_le_bytes(data[*pos..*pos + 4].try_into().unwrap()) as usize;
    *pos += 4;
    if len > data.len() - *pos {
        return Err(format!("{what} length {len} out of range"));
    }
    let slice = &data[*pos..*pos + len];
    *pos += len;
    Ok(slice)
}

fn validate_v2_value(value: &[u8]) -> Result<(), String> {
    let mut pos = 0usize;
    let signers = read_u32_prefixed(value, &mut pos, "signers")?;
    if pos != value.len() {
        return Err("trailing bytes after v2 signers".into());
    }
    if signers.is_empty() {
        return Err("no signers".into());
    }
    let mut spos = 0usize;
    while spos < signers.len() {
        let signer = read_u32_prefixed(signers, &mut spos, "v2 signer")?;
        let mut p = 0usize;
        let signed_data = read_u32_prefixed(signer, &mut p, "signed data")?;
        let signatures = read_u32_prefixed(signer, &mut p, "signatures")?;
        let public_key = read_u32_prefixed(signer, &mut p, "public key")?;
        if p != signer.len() {
            return Err("trailing bytes in v2 signer".into());
        }
        if signed_data.is_empty() || signatures.is_empty() || public_key.is_empty() {
            return Err("empty v2 signer field".into());
        }
    }
    Ok(())
}

fn validate_v3_value(value: &[u8]) -> Result<(), String> {
    let mut pos = 0usize;
    let signers = read_u32_prefixed(value, &mut pos, "signers")?;
    if pos != value.len() {
        return Err("trailing bytes after v3 signers".into());
    }
    if signers.is_empty() {
        return Err("no signers".into());
    }
    let mut spos = 0usize;
    while spos < signers.len() {
        let signer = read_u32_prefixed(signers, &mut spos, "v3 signer")?;
        let mut p = 0usize;
        let signed_data = read_u32_prefixed(signer, &mut p, "signed data")?;
        if p + 8 > signer.len() {
            return Err("truncated v3 SDK range".into());
        }
        p += 8;
        let signatures = read_u32_prefixed(signer, &mut p, "signatures")?;
        let public_key = read_u32_prefixed(signer, &mut p, "public key")?;
        if p != signer.len() {
            return Err("trailing bytes in v3 signer".into());
        }
        if signed_data.is_empty() || signatures.is_empty() || public_key.is_empty() {
            return Err("empty v3 signer field".into());
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Binary AXML permission scan
// ---------------------------------------------------------------------------

fn axml_rd16(d: &[u8], o: usize) -> Option<u16> {
    let end = o.checked_add(2)?;
    let b = d.get(o..end)?;
    Some(u16::from_le_bytes([b[0], b[1]]))
}

fn axml_rd32(d: &[u8], o: usize) -> Option<u32> {
    let end = o.checked_add(4)?;
    let b = d.get(o..end)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn axml_utf8_len(d: &[u8], p: usize) -> Option<(usize, usize)> {
    let b0 = *d.get(p)? as usize;
    if b0 & 0x80 != 0 {
        let b1 = *d.get(p.checked_add(1)?)? as usize;
        Some((((b0 & 0x7f) << 8) | b1, p + 2))
    } else {
        Some((b0, p + 1))
    }
}

fn axml_string_pool(
    d: &[u8],
    start: usize,
    hsize: usize,
    size: usize,
) -> Result<Vec<String>, String> {
    let pool_end = start
        .checked_add(size)
        .ok_or_else(|| "string pool truncated".to_string())?;
    if pool_end > d.len() || hsize < 28 || hsize > size {
        return Err("string pool truncated".into());
    }
    let count = axml_rd32(d, start + 8).ok_or_else(|| "string pool truncated".to_string())? as usize;
    let flags = axml_rd32(d, start + 16).ok_or_else(|| "string pool truncated".to_string())?;
    let strings_start =
        axml_rd32(d, start + 20).ok_or_else(|| "string pool truncated".to_string())? as usize;
    if strings_start > size {
        return Err("string pool strings_start out of range".into());
    }
    let offsets_at = start + hsize;
    let offsets_end = offsets_at
        .checked_add(
            count
                .checked_mul(4)
                .ok_or_else(|| "string pool offsets out of range".to_string())?,
        )
        .ok_or_else(|| "string pool offsets out of range".to_string())?;
    if offsets_at < start || offsets_end > pool_end {
        return Err("string pool offsets out of range".into());
    }
    let utf8 = flags & 0x100 != 0;
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let rel = axml_rd32(d, offsets_at + 4 * i)
            .ok_or_else(|| "string pool offsets out of range".to_string())?
            as usize;
        let mut p = start
            .checked_add(strings_start)
            .and_then(|x| x.checked_add(rel))
            .ok_or_else(|| "string pool string truncated".to_string())?;
        if p >= pool_end {
            return Err("string pool string truncated".into());
        }
        if utf8 {
            let (_, q) =
                axml_utf8_len(d, p).ok_or_else(|| "string pool string truncated".to_string())?;
            let (byte_len, q) =
                axml_utf8_len(d, q).ok_or_else(|| "string pool string truncated".to_string())?;
            let end = q
                .checked_add(byte_len)
                .ok_or_else(|| "string pool string truncated".to_string())?;
            if end > pool_end {
                return Err("string pool string truncated".into());
            }
            let s = std::str::from_utf8(&d[q..end])
                .map_err(|_| "string pool invalid utf8".to_string())?;
            out.push(s.to_string());
        } else {
            if p.checked_add(2).map_or(true, |x| x > pool_end) {
                return Err("string pool string truncated".into());
            }
            let mut len =
                axml_rd16(d, p).ok_or_else(|| "string pool string truncated".to_string())?
                    as usize;
            p += 2;
            if len & 0x8000 != 0 {
                if p.checked_add(2).map_or(true, |x| x > pool_end) {
                    return Err("string pool long string truncated".into());
                }
                len = ((len & 0x7fff) << 16)
                    | axml_rd16(d, p)
                        .ok_or_else(|| "string pool long string truncated".to_string())?
                        as usize;
                p += 2;
            }
            let end = p
                .checked_add(
                    len.checked_mul(2)
                        .ok_or_else(|| "string pool string truncated".to_string())?,
                )
                .ok_or_else(|| "string pool string truncated".to_string())?;
            if end > pool_end {
                return Err("string pool string truncated".into());
            }
            let mut units = Vec::with_capacity(len);
            for j in 0..len {
                units.push(
                    axml_rd16(d, p + 2 * j)
                        .ok_or_else(|| "string pool string truncated".to_string())?,
                );
            }
            let s = String::from_utf16(&units)
                .map_err(|_| "string pool invalid utf16".to_string())?;
            out.push(s);
        }
    }
    Ok(out)
}

fn axml_local_name(s: &str) -> &str {
    s.rsplit(':').next().unwrap_or(s)
}

/// Scan a binary AXML manifest for `uses-permission` start elements.
pub fn parse_axml_permissions(d: &[u8]) -> Result<Vec<String>, String> {
    if d.len() < 8 || axml_rd16(d, 0) != Some(0x0003) {
        return Err("not an Android binary XML manifest".into());
    }
    let total = axml_rd32(d, 4).ok_or_else(|| "manifest truncated".to_string())? as usize;
    if total > d.len() || total < 8 {
        return Err("manifest truncated".into());
    }
    let mut strings: Vec<String> = Vec::new();
    let mut out: Vec<String> = Vec::new();
    let mut off = 8usize;
    while off < total {
        if off + 8 > total {
            return Err("manifest chunk header truncated".into());
        }
        let ty = axml_rd16(d, off).ok_or_else(|| "manifest chunk header truncated".to_string())?;
        let hs = axml_rd16(d, off + 2)
            .ok_or_else(|| "manifest chunk header truncated".to_string())? as usize;
        let sz = axml_rd32(d, off + 4)
            .ok_or_else(|| "manifest chunk header truncated".to_string())? as usize;
        if sz < 8 || hs < 8 || hs > sz || off + sz > total {
            return Err("manifest chunk header size out of range".into());
        }
        if ty == 0x0001 {
            strings = axml_string_pool(d, off, hs, sz)?;
        } else if ty == 0x0102 && off + 36 <= off + sz {
            let name_idx =
                axml_rd32(d, off + 20).ok_or_else(|| "start element truncated".to_string())?
                    as usize;
            let name = strings
                .get(name_idx)
                .map(|s| axml_local_name(s).to_string())
                .unwrap_or_default();
            if name == "uses-permission" || name == "uses-permission-sdk-23" {
                let attr_start = axml_rd16(d, off + 24)
                    .ok_or_else(|| "start element truncated".to_string())?
                    as usize;
                let attr_size = axml_rd16(d, off + 26)
                    .ok_or_else(|| "start element truncated".to_string())?
                    as usize;
                let attr_count = axml_rd16(d, off + 28)
                    .ok_or_else(|| "start element truncated".to_string())?
                    as usize;
                if attr_count > 0 && attr_size < 20 {
                    return Err("attribute truncated".into());
                }
                let base = off
                    .checked_add(16)
                    .and_then(|x| x.checked_add(attr_start))
                    .ok_or_else(|| "attribute truncated".to_string())?;
                for i in 0..attr_count {
                    let a = base
                        .checked_add(
                            i.checked_mul(attr_size)
                                .ok_or_else(|| "attribute truncated".to_string())?,
                        )
                        .ok_or_else(|| "attribute truncated".to_string())?;
                    if a + 20 > off + sz {
                        return Err("attribute truncated".into());
                    }
                    let aname_idx =
                        axml_rd32(d, a + 4).ok_or_else(|| "attribute truncated".to_string())?
                            as usize;
                    let aname = strings
                        .get(aname_idx)
                        .map(|s| axml_local_name(s).to_string())
                        .unwrap_or_default();
                    if aname != "name" {
                        continue;
                    }
                    let raw = axml_rd32(d, a + 8).ok_or_else(|| "attribute truncated".to_string())?;
                    let dtype = *d.get(a + 15).ok_or_else(|| "attribute truncated".to_string())?;
                    let data = axml_rd32(d, a + 16).ok_or_else(|| "attribute truncated".to_string())?;
                    let idx = if raw != 0xffff_ffff { raw } else { data } as usize;
                    let value = if dtype == 0x03 || raw != 0xffff_ffff {
                        strings.get(idx)
                    } else {
                        None
                    };
                    if let Some(v) = value {
                        let normalized = normalize_permission(v);
                        if !normalized.is_empty() && !out.contains(&normalized) {
                            out.push(normalized);
                        }
                    }
                    break;
                }
            }
        }
        off += sz;
    }
    Ok(out)
}
