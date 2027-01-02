// SPDX-License-Identifier: GPL-3.0-or-later
//! Minimal Android shell state for M8:
//! - `PackageManagerState`: installed packages + intent resolution
//! - `ClipboardState`: in-memory clipboard text
//! - `WebViewState`: URL/history/JS eval counter + optional Windows WebView2 probe

use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct InstalledPackage {
    pub package_id: String,
    pub label: String,
    pub version: String,
    pub main_activity: String,
    pub apk_path: Option<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct Intent {
    pub action: String,
    pub package: Option<String>,
    pub data_uri: Option<String>,
}

#[derive(Debug, Default)]
pub struct PackageManagerState {
    packages: HashMap<String, InstalledPackage>,
}

impl PackageManagerState {
    pub fn new() -> Self {
        Self {
            packages: HashMap::new(),
        }
    }

    pub fn install_package(&mut self, pkg: InstalledPackage) {
        self.packages.insert(pkg.package_id.clone(), pkg);
    }

    pub fn uninstall_package(&mut self, id: &str) -> bool {
        self.packages.remove(id).is_some()
    }

    pub fn get_package(&self, id: &str) -> Option<&InstalledPackage> {
        self.packages.get(id)
    }

    pub fn list_packages(&self) -> Vec<&InstalledPackage> {
        self.packages.values().collect()
    }

    /// Resolves an intent to `"package/activity"`.
    pub fn resolve_intent(&self, intent: &Intent) -> Option<String> {
        if let Some(pkg_id) = intent.package.as_deref() {
            let pkg = self.packages.get(pkg_id)?;
            return Some(format!("{}/{}", pkg.package_id, pkg.main_activity));
        }
        let pkg = self.packages.values().next()?;
        Some(format!("{}/{}", pkg.package_id, pkg.main_activity))
    }
}

#[derive(Debug, Default)]
pub struct ClipboardState {
    text: String,
}

impl ClipboardState {
    pub fn new() -> Self {
        Self {
            text: String::new(),
        }
    }

    pub fn set_text(&mut self, text: impl Into<String>) {
        self.text = text.into();
    }

    pub fn get_text(&self) -> &str {
        &self.text
    }
}

#[derive(Debug)]
pub struct WebViewState {
    history: Vec<String>,
    eval_count: u64,
    webview2_available: bool,
}

impl Default for WebViewState {
    fn default() -> Self {
        Self::new()
    }
}

impl WebViewState {
    pub fn new() -> Self {
        #[cfg(target_os = "windows")]
        let webview2_available = unsafe { libloading::Library::new("WebView2Loader.dll").is_ok() };
        #[cfg(not(target_os = "windows"))]
        let webview2_available = false;

        Self {
            history: Vec::new(),
            eval_count: 0,
            webview2_available,
        }
    }

    pub fn load_url(&mut self, url: &str) {
        self.history.push(url.to_string());
    }

    pub fn eval_js(&mut self, _script: &str) -> u64 {
        self.eval_count += 1;
        self.eval_count
    }

    pub fn current_url(&self) -> Option<&str> {
        self.history.last().map(String::as_str)
    }

    pub fn history(&self) -> &[String] {
        &self.history
    }

    pub fn webview2_available(&self) -> bool {
        self.webview2_available
    }
}
