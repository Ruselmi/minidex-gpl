// SPDX-License-Identifier: GPL-3.0-or-later
//! Clean-room open-source app catalog and microG download planner for M8.
//!
//! Safety note: provides clean-room GMS shim configuration and open-source
//! microG/F-Droid/Aurora Store download options only — NO Play Integrity
//! spoofing and NO anti-cheat bypass.

use anyhow::{bail, Result};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppSource {
    FDroid,
    AuroraStore,
    MicroG,
}

#[derive(Debug, Clone)]
pub struct AppCatalogEntry {
    pub package_id: String,
    pub name: String,
    pub source: AppSource,
    pub download_url: String,
    pub version: String,
    pub default_recommended: bool,
}

/// Configuration for the clean-room GMS shim / microG download option only
/// (no Play Integrity spoofing or attestation bypass).
#[derive(Debug, Clone)]
pub struct MicroGConfig {
    pub enabled_by_default: bool,
    pub download_option_available: bool,
    pub gms_shim_enabled: bool,
}

impl Default for MicroGConfig {
    fn default() -> Self {
        Self {
            enabled_by_default: true,
            download_option_available: true,
            gms_shim_enabled: true,
        }
    }
}

#[derive(Debug, Clone)]
pub struct DownloadPlan {
    pub package_id: String,
    pub source: AppSource,
    pub url: String,
    pub dest_path: PathBuf,
}

#[derive(Debug)]
pub struct AppStoreManager {
    microg: MicroGConfig,
    catalog: Vec<AppCatalogEntry>,
}

impl Default for AppStoreManager {
    fn default() -> Self {
        Self::new()
    }
}

impl AppStoreManager {
    pub fn new() -> Self {
        let catalog = vec![
            AppCatalogEntry {
                package_id: "org.fdroid.fdroid".to_string(),
                name: "F-Droid".to_string(),
                source: AppSource::FDroid,
                download_url: "https://f-droid.org/F-Droid.apk".to_string(),
                version: "1.21.1".to_string(),
                default_recommended: true,
            },
            AppCatalogEntry {
                package_id: "com.aurora.store".to_string(),
                name: "Aurora Store".to_string(),
                source: AppSource::AuroraStore,
                download_url: "https://f-droid.org/repo/com.aurora.store_latest.apk".to_string(),
                version: "4.6.4".to_string(),
                default_recommended: false,
            },
            AppCatalogEntry {
                package_id: "com.google.android.gms".to_string(),
                name: "microG GmsCore".to_string(),
                source: AppSource::MicroG,
                download_url: "https://microg.org/fdroid/repo/com.google.android.gms.apk".to_string(),
                version: "0.3.6".to_string(),
                default_recommended: true,
            },
            AppCatalogEntry {
                package_id: "com.google.android.gsf".to_string(),
                name: "microG GsfProxy".to_string(),
                source: AppSource::MicroG,
                download_url: "https://microg.org/fdroid/repo/com.google.android.gsf.apk".to_string(),
                version: "0.1.0".to_string(),
                default_recommended: false,
            },
        ];
        Self {
            microg: MicroGConfig::default(),
            catalog,
        }
    }

    pub fn microg_config(&self) -> &MicroGConfig {
        &self.microg
    }

    pub fn set_microg_enabled(&mut self, enabled: bool) {
        self.microg.gms_shim_enabled = enabled;
    }

    pub fn list_sources(&self) -> Vec<AppSource> {
        vec![AppSource::FDroid, AppSource::AuroraStore, AppSource::MicroG]
    }

    pub fn list_catalog(&self) -> &[AppCatalogEntry] {
        &self.catalog
    }

    pub fn find_package(&self, pkg: &str) -> Option<&AppCatalogEntry> {
        self.catalog.iter().find(|entry| entry.package_id == pkg)
    }

    pub fn plan_download(&self, pkg: &str, dest_dir: &Path) -> Result<DownloadPlan> {
        let Some(entry) = self.find_package(pkg) else {
            bail!("package not found in catalog: {pkg}");
        };
        let dest_path = dest_dir.join(format!("{}-{}.apk", entry.package_id, entry.version));
        Ok(DownloadPlan {
            package_id: entry.package_id.clone(),
            source: entry.source,
            url: entry.download_url.clone(),
            dest_path,
        })
    }

    pub fn download_package(
        &self,
        client: &mut crate::net_http::HttpClientState,
        pkg: &str,
        dest_dir: &Path,
    ) -> Result<PathBuf> {
        let plan = self.plan_download(pkg, dest_dir)?;
        client.download_file(&plan.url, &plan.dest_path)?;
        Ok(plan.dest_path)
    }

    pub fn download_and_install(
        &self,
        client: &mut crate::net_http::HttpClientState,
        pkg: &str,
        packages_root: &Path,
        expected_sha256: Option<&str>,
    ) -> Result<crate::app_install::InstalledApkRecord> {
        let staging_dir = packages_root.join(".staging");
        let staged_apk = self.download_package(client, pkg, &staging_dir)?;
        let res = crate::app_install::install_apk_file(
            &staged_apk,
            packages_root,
            pkg,
            expected_sha256,
        );
        let _ = std::fs::remove_file(&staged_apk);
        let _ = std::fs::remove_dir(&staging_dir);
        res
    }

    /// Parses `pkg|name|version|url` lines into `AppSource::FDroid` catalog entries.
    /// Returns the number of entries added or updated.
    pub fn parse_fdroid_repo_lines(&mut self, lines: &str) -> usize {
        let mut count = 0usize;
        for raw in lines.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut parts = line.splitn(4, '|');
            let (Some(pkg), Some(name), Some(version), Some(url)) =
                (parts.next(), parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            let pkg = pkg.trim();
            let name = name.trim();
            let version = version.trim();
            let url = url.trim();
            if pkg.is_empty() || url.is_empty() {
                continue;
            }
            if let Some(existing) = self.catalog.iter_mut().find(|e| e.package_id == pkg) {
                existing.name = name.to_string();
                existing.version = version.to_string();
                existing.download_url = url.to_string();
                existing.source = AppSource::FDroid;
            } else {
                self.catalog.push(AppCatalogEntry {
                    package_id: pkg.to_string(),
                    name: name.to_string(),
                    source: AppSource::FDroid,
                    download_url: url.to_string(),
                    version: version.to_string(),
                    default_recommended: false,
                });
            }
            count += 1;
        }
        count
    }
}
