// SPDX-License-Identifier: GPL-3.0-or-later
//! Clean-room open-source app catalog and microG download planner for M8.
//!
//! Safety note: provides clean-room GMS shim configuration and open-source
//! microG/F-Droid/Aurora Store download options only — NO Play Integrity
//! spoofing and NO anti-cheat bypass.
//!
//! APK downloads go through [`crate::net_http::HttpClientState`] (HTTPS via
//! rustls TLS 1.3 with webpki roots by default), write atomically to a safe
//! file name under the caller's destination directory, can be verified against
//! a SHA-256 digest, and are served idempotently from the on-disk cache when
//! the destination already exists. Insecure `http://` catalog/downgrade URLs
//! are refused unless explicitly allowed; failures are recorded.

use anyhow::{bail, Context, Result};
use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::net_http::HttpClientState;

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
    /// Optional lowercase hex SHA-256 of the expected `.apk`.
    pub expected_sha256: Option<String>,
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

/// Result of a completed (or cache-hit) APK download.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApkDownload {
    pub package_id: String,
    pub name: String,
    pub source: AppSource,
    pub url: String,
    pub dest_path: PathBuf,
    pub version: String,
    pub bytes: u64,
    pub sha256: String,
    pub from_cache: bool,
    pub verified: bool,
}

/// One recorded download failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadFailure {
    pub package_id: String,
    pub url: String,
    pub error: String,
}

#[derive(Debug)]
pub struct AppStoreManager {
    microg: MicroGConfig,
    catalog: Vec<AppCatalogEntry>,
    failures: Vec<DownloadFailure>,
    downloads: HashMap<String, ApkDownload>,
    download_attempts: u64,
    cache_hits: u64,
    allow_insecure_http: bool,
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
                expected_sha256: None,
            },
            AppCatalogEntry {
                package_id: "com.aurora.store".to_string(),
                name: "Aurora Store".to_string(),
                source: AppSource::AuroraStore,
                download_url: "https://f-droid.org/repo/com.aurora.store_latest.apk".to_string(),
                version: "4.6.4".to_string(),
                default_recommended: false,
                expected_sha256: None,
            },
            AppCatalogEntry {
                package_id: "com.google.android.gms".to_string(),
                name: "microG GmsCore".to_string(),
                source: AppSource::MicroG,
                download_url: "https://microg.org/fdroid/repo/com.google.android.gms.apk".to_string(),
                version: "0.3.6".to_string(),
                default_recommended: true,
                expected_sha256: None,
            },
            AppCatalogEntry {
                package_id: "com.google.android.gsf".to_string(),
                name: "microG GsfProxy".to_string(),
                source: AppSource::MicroG,
                download_url: "https://microg.org/fdroid/repo/com.google.android.gsf.apk".to_string(),
                version: "0.1.0".to_string(),
                default_recommended: false,
                expected_sha256: None,
            },
        ];
        Self {
            microg: MicroGConfig::default(),
            catalog,
            failures: Vec::new(),
            downloads: HashMap::new(),
            download_attempts: 0,
            cache_hits: 0,
            allow_insecure_http: false,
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

    /// Override (or clear) the expected SHA-256 for a catalog entry.
    pub fn set_entry_sha256(&mut self, pkg: &str, sha256: Option<&str>) -> bool {
        match self.catalog.iter_mut().find(|e| e.package_id == pkg) {
            Some(entry) => {
                entry.expected_sha256 = sha256.map(normalize_sha256).transpose().ok().flatten();
                true
            }
            None => false,
        }
    }

    /// Allow plain `http://` download URLs (disabled by default: secure sources
    /// reject http URLs and http downgrades).
    pub fn set_allow_insecure_http(&mut self, allow: bool) {
        self.allow_insecure_http = allow;
    }

    pub fn allow_insecure_http(&self) -> bool {
        self.allow_insecure_http
    }

    pub fn plan_download(&self, pkg: &str, dest_dir: &Path) -> Result<DownloadPlan> {
        let Some(entry) = self.find_package(pkg) else {
            bail!("package not found in catalog: {pkg}");
        };
        let dest_path = dest_dir.join(catalog_file_name(&entry.package_id, &entry.version));
        Ok(DownloadPlan {
            package_id: entry.package_id.clone(),
            source: entry.source,
            url: entry.download_url.clone(),
            dest_path,
        })
    }

    /// Parses `pkg|name|version|url[|sha256]` lines into `AppSource::FDroid`
    /// catalog entries. Returns the number of entries added or updated.
    pub fn parse_fdroid_repo_lines(&mut self, lines: &str) -> usize {
        let mut count = 0usize;
        for raw in lines.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut parts = line.splitn(5, '|');
            let (Some(pkg), Some(name), Some(version), Some(url)) =
                (parts.next(), parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            let pkg = pkg.trim();
            let name = name.trim();
            let version = version.trim();
            let url = url.trim();
            let sha = parts
                .next()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            if pkg.is_empty() || url.is_empty() {
                continue;
            }
            if let Some(existing) = self.catalog.iter_mut().find(|e| e.package_id == pkg) {
                existing.name = name.to_string();
                existing.version = version.to_string();
                existing.download_url = url.to_string();
                existing.source = AppSource::FDroid;
                existing.expected_sha256 = sha;
            } else {
                self.catalog.push(AppCatalogEntry {
                    package_id: pkg.to_string(),
                    name: name.to_string(),
                    source: AppSource::FDroid,
                    download_url: url.to_string(),
                    version: version.to_string(),
                    default_recommended: false,
                    expected_sha256: sha,
                });
            }
            count += 1;
        }
        count
    }

    pub fn failures(&self) -> &[DownloadFailure] {
        &self.failures
    }

    pub fn clear_failures(&mut self) {
        self.failures.clear();
    }

    pub fn downloads(&self) -> &HashMap<String, ApkDownload> {
        &self.downloads
    }

    pub fn last_download(&self, pkg: &str) -> Option<&ApkDownload> {
        self.downloads.get(pkg)
    }

    pub fn download_attempts(&self) -> u64 {
        self.download_attempts
    }

    pub fn cache_hits(&self) -> u64 {
        self.cache_hits
    }

    /// Download a catalog package into `dest_dir` using a default HTTPS client
    /// (webpki roots, 10 s I/O timeout, redirects followed).
    pub fn download_apk(&mut self, pkg: &str, dest_dir: &Path) -> Result<ApkDownload> {
        let mut client = HttpClientState::new();
        self.download_apk_with(&mut client, pkg, dest_dir, None, false)
    }

    /// Download a catalog package with an explicit client (e.g. a private test
    /// CA). `expected_sha256` overrides the catalog digest when provided;
    /// `force` bypasses the on-disk cache.
    pub fn download_apk_with(
        &mut self,
        client: &mut HttpClientState,
        pkg: &str,
        dest_dir: &Path,
        expected_sha256: Option<&str>,
        force: bool,
    ) -> Result<ApkDownload> {
        self.download_attempts += 1;
        let Some(entry) = self.find_package(pkg).cloned() else {
            let err = format!("package not found in catalog: {pkg}");
            self.record_failure(pkg, "", &err);
            bail!(err);
        };
        match self.download_entry(client, &entry, dest_dir, expected_sha256, force) {
            Ok(mut download) => {
                if download.from_cache {
                    self.cache_hits += 1;
                }
                download.verified = expected_sha256.is_some()
                    || entry.expected_sha256.is_some()
                    || download.verified;
                self.downloads
                    .insert(entry.package_id.clone(), download.clone());
                Ok(download)
            }
            Err(err) => {
                self.record_failure(&entry.package_id, &entry.download_url, &format!("{err:#}"));
                Err(err)
            }
        }
    }

    fn record_failure(&mut self, pkg: &str, url: &str, error: &str) {
        self.failures.push(DownloadFailure {
            package_id: pkg.to_string(),
            url: url.to_string(),
            error: error.to_string(),
        });
    }

    fn download_entry(
        &self,
        client: &mut HttpClientState,
        entry: &AppCatalogEntry,
        dest_dir: &Path,
        expected_sha256: Option<&str>,
        force: bool,
    ) -> Result<ApkDownload> {
        let url = entry.download_url.trim();
        let secure = url.starts_with("https://");
        if !secure {
            if !url.starts_with("http://") {
                bail!("unsupported download URL scheme: {url}");
            }
            if !self.allow_insecure_http {
                bail!("refusing insecure http:// download URL for secure source: {url}");
            }
        }

        let expected = match expected_sha256 {
            Some(sha) => Some(normalize_sha256(sha)?),
            None => match &entry.expected_sha256 {
                Some(sha) => Some(normalize_sha256(sha)?),
                None => None,
            },
        };

        let dest_path = dest_dir.join(catalog_file_name(&entry.package_id, &entry.version));

        if !force && dest_path.is_file() {
            let (bytes, sha256) = hash_file(&dest_path)
                .with_context(|| format!("failed to hash cached APK {}", dest_path.display()))?;
            if bytes > 0 && expected.as_deref().map_or(true, |want| want == sha256) {
                return Ok(ApkDownload {
                    package_id: entry.package_id.clone(),
                    name: entry.name.clone(),
                    source: entry.source,
                    url: url.to_string(),
                    dest_path,
                    version: entry.version.clone(),
                    bytes,
                    sha256,
                    from_cache: true,
                    verified: expected.is_some(),
                });
            }
        }

        let response = client
            .request(
                "GET",
                url,
                &[(
                    "Accept",
                    "application/vnd.android.package-archive, application/octet-stream, */*",
                )],
                &[],
            )
            .with_context(|| format!("download failed for {} ({url})", entry.package_id))?;
        if !(200..300).contains(&response.status) {
            bail!(
                "unexpected HTTP status {} downloading {} ({url})",
                response.status,
                entry.package_id
            );
        }
        if response.body.is_empty() {
            bail!("empty APK response for {} ({url})", entry.package_id);
        }

        let sha256 = sha256_hex(&response.body);
        if let Some(want) = &expected {
            if want != &sha256 {
                bail!("SHA-256 mismatch for {}: expected {want}, got {sha256}", entry.package_id);
            }
        }

        fs::create_dir_all(dest_dir)
            .with_context(|| format!("failed to create {}", dest_dir.display()))?;
        let mut temp_os = dest_path.as_os_str().to_os_string();
        temp_os.push(".part");
        let temp_path = PathBuf::from(temp_os);
        fs::write(&temp_path, &response.body)
            .with_context(|| format!("failed to write {}", temp_path.display()))?;
        if dest_path.exists() {
            fs::remove_file(&dest_path)
                .with_context(|| format!("failed to replace {}", dest_path.display()))?;
        }
        if let Err(err) = fs::rename(&temp_path, &dest_path) {
            let _ = fs::remove_file(&temp_path);
            return Err(err).with_context(|| format!("failed to finalize {}", dest_path.display()));
        }

        Ok(ApkDownload {
            package_id: entry.package_id.clone(),
            name: entry.name.clone(),
            source: entry.source,
            url: url.to_string(),
            dest_path,
            version: entry.version.clone(),
            bytes: response.body.len() as u64,
            sha256,
            from_cache: false,
            verified: expected.is_some(),
        })
    }
}

/// Safe single path component for a package/version: only ASCII alphanumerics,
/// `.`, `_` and `-` are kept; everything else becomes `_`. Leading dots are
/// stripped so `..`, hidden names and path traversal cannot escape `dest_dir`.
pub fn safe_file_name(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        if ch.is_ascii_alphanumeric() || ch == '.' || ch == '_' || ch == '-' {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    while out.starts_with('.') {
        out.remove(0);
    }
    if out.is_empty() {
        out.push('_');
    }
    if out.len() > 120 {
        out.truncate(120);
    }
    out
}

fn catalog_file_name(pkg: &str, version: &str) -> String {
    format!(
        "{}-{}.apk",
        safe_file_name(pkg),
        safe_file_name(version)
    )
}

fn normalize_sha256(input: &str) -> Result<String> {
    let trimmed = input.trim();
    let trimmed = trimmed
        .strip_prefix("sha256:")
        .or_else(|| trimmed.strip_prefix("SHA256:"))
        .unwrap_or(trimmed);
    let lower = trimmed.to_ascii_lowercase();
    if lower.len() != 64 || !lower.bytes().all(|b| b.is_ascii_hexdigit()) {
        bail!("invalid SHA-256 digest: {input}");
    }
    Ok(lower)
}

fn hash_file(path: &Path) -> Result<(u64, String)> {
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        total += n as u64;
    }
    Ok((total, hex(&hasher.finalize())))
}

/// Lowercase hex SHA-256 of a byte slice.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex(&hasher.finalize())
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(DIGITS[(b >> 4) as usize] as char);
        out.push(DIGITS[(b & 0x0f) as usize] as char);
    }
    out
}

/// Incremental SHA-256 (FIPS 180-4).
pub struct Sha256 {
    state: [u32; 8],
    buffer: [u8; 64],
    buffered: usize,
    length: u64,
}

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
    0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
    0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
    0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
    0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
    0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
    0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
    0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
    0xc67178f2,
];

impl Sha256 {
    pub fn new() -> Self {
        Self {
            state: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c,
                0x1f83d9ab, 0x5be0cd19,
            ],
            buffer: [0u8; 64],
            buffered: 0,
            length: 0,
        }
    }

    pub fn update(&mut self, mut data: &[u8]) {
        self.length = self.length.wrapping_add(data.len() as u64);
        if self.buffered > 0 {
            let take = (64 - self.buffered).min(data.len());
            self.buffer[self.buffered..self.buffered + take].copy_from_slice(&data[..take]);
            self.buffered += take;
            data = &data[take..];
            if self.buffered == 64 {
                let block = self.buffer;
                self.compress(&block);
                self.buffered = 0;
            }
        }
        while data.len() >= 64 {
            let mut block = [0u8; 64];
            block.copy_from_slice(&data[..64]);
            self.compress(&block);
            data = &data[64..];
        }
        if !data.is_empty() {
            self.buffer[..data.len()].copy_from_slice(data);
            self.buffered = data.len();
        }
    }

    pub fn finalize(mut self) -> [u8; 32] {
        let bit_len = self.length.wrapping_mul(8);
        self.update(&[0x80]);
        let pad = [0u8; 64];
        if self.buffered > 56 {
            let zeros = 64 - self.buffered;
            self.update(&pad[..zeros]);
        }
        let zeros = 56 - self.buffered;
        if zeros > 0 {
            self.update(&pad[..zeros]);
        }
        self.update(&bit_len.to_be_bytes());
        debug_assert_eq!(self.buffered, 0);
        let mut out = [0u8; 32];
        for (i, word) in self.state.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
        }
        out
    }

    fn compress(&mut self, block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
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
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.state;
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
        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
        self.state[4] = self.state[4].wrapping_add(e);
        self.state[5] = self.state[5].wrapping_add(f);
        self.state[6] = self.state[6].wrapping_add(g);
        self.state[7] = self.state[7].wrapping_add(h);
    }
}

impl Default for Sha256 {
    fn default() -> Self {
        Self::new()
    }
}
