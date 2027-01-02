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
    js_interfaces: HashMap<String, u64>,
    cookies: HashMap<String, String>,
    oauth_schemes: Vec<String>,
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
            js_interfaces: HashMap::new(),
            cookies: HashMap::new(),
            oauth_schemes: Vec::new(),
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

    pub fn add_javascript_interface(&mut self, name: &str, obj_id: u64) {
        self.js_interfaces.insert(name.to_string(), obj_id);
    }

    pub fn has_javascript_interface(&self, name: &str) -> bool {
        self.js_interfaces.contains_key(name)
    }

    pub fn set_cookie(&mut self, domain: &str, cookie: &str) {
        self.cookies.insert(domain.to_string(), cookie.to_string());
    }

    pub fn get_cookie(&self, domain: &str) -> Option<&str> {
        self.cookies.get(domain).map(String::as_str)
    }

    pub fn register_oauth_scheme(&mut self, scheme: &str) {
        let normalized = scheme.trim_end_matches("://").trim_end_matches(':');
        if !normalized.is_empty() && !self.oauth_schemes.iter().any(|s| s == normalized) {
            self.oauth_schemes.push(normalized.to_string());
        }
    }

    pub fn intercept_url(&mut self, url: &str) -> Option<String> {
        let matched = self.oauth_schemes.iter().any(|scheme| {
            url.strip_prefix(scheme.as_str())
                .is_some_and(|rest| rest.starts_with("://") || rest.starts_with(':'))
        });
        if matched {
            self.history.push(url.to_string());
            Some(url.to_string())
        } else {
            None
        }
    }
}
