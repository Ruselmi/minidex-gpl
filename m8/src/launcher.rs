// SPDX-License-Identifier: GPL-3.0-or-later
//! Interactive MiniDeX M8 desktop launcher: composes `app_store` catalog state,
//! `android_shell` package manager state and the `ui_canvas` ViewTree
//! renderer/hit-tester into a clickable window list.
//!
//! - Installed apps come from `PackageManagerState`; clicking one resolves its
//!   launcher intent.
//! - Catalog entries come from `AppStoreManager` (F-Droid, Aurora Store,
//!   microG GmsCore/GsfProxy) with a microG shim toggle that defaults to on.
//! - Install buttons plan downloads through `AppStoreManager::plan_download`
//!   and hand them to an [`InstallBackend`]: [`StoreInstallBackend`] downloads
//!   through `AppStoreManager::download_apk_with` (HTTPS/TLS via `net_http`),
//!   while [`FakeInstallBackend`] records requests offline for tests and CI.
//! - Frames are rendered to a `Bitmap` (PNG in headless mode) and presented
//!   through `live_window::run_software_window` when a window is available.

use crate::android_shell::{InstalledPackage, Intent, PackageManagerState};
use crate::app_store::{ApkDownload, AppSource, AppStoreManager};
use crate::live_window::SoftwareSurface;
use crate::net_http::HttpClientState;
use crate::ui_canvas::{Bitmap, Rect, ViewKind, ViewNode, ViewTree};
use anyhow::{bail, Context, Result};
use std::fs;
use std::path::{Path, PathBuf};

pub const DEFAULT_WIDTH: u32 = 960;
pub const DEFAULT_HEIGHT: u32 = 640;
pub const FDROID_PACKAGE: &str = "org.fdroid.fdroid";
pub const AURORA_PACKAGE: &str = "com.aurora.store";

const PAD: i32 = 12;
const COL_GAP: i32 = 16;
const HEADER_H: i32 = 40;
const STATUS_Y: i32 = HEADER_H;
const STATUS_H: i32 = 26;
const CONTENT_TOP: i32 = STATUS_Y + STATUS_H + 8;
const SECTION_H: i32 = 24;
const BUTTON_H: i32 = 36;
const BUTTON_GAP: i32 = 8;
const FOOTER_H: i32 = 26;
const ROW_H: i32 = 44;
const ROW_GAP: i32 = 4;

const BG: [u8; 4] = [0x14, 0x16, 0x1B, 0xFF];
const HEADER_BG: [u8; 4] = [0x18, 0x22, 0x33, 0xFF];
const STATUS_BG: [u8; 4] = [0x10, 0x14, 0x1C, 0xFF];
const BUTTON_BG: [u8; 4] = [0x2E, 0x86, 0xDE, 0xFF];
const ROW_BG: [u8; 4] = [0x26, 0x32, 0x44, 0xFF];
const TOGGLE_ON_BG: [u8; 4] = [0x28, 0x96, 0x5A, 0xFF];
const TOGGLE_OFF_BG: [u8; 4] = [0x5A, 0x5A, 0x66, 0xFF];
const TEXT: [u8; 4] = [0xF0, 0xF6, 0xFF, 0xFF];
const ACCENT: [u8; 4] = [0x8F, 0xD0, 0xFF, 0xFF];
const STATUS_INFO_FG: [u8; 4] = [0xC8, 0xDC, 0xFF, 0xFF];
const STATUS_OK_FG: [u8; 4] = [0x78, 0xE6, 0x96, 0xFF];
const STATUS_ERROR_FG: [u8; 4] = [0xFF, 0x78, 0x78, 0xFF];

fn lighten(c: [u8; 4]) -> [u8; 4] {
    [
        c[0].saturating_add(40),
        c[1].saturating_add(40),
        c[2].saturating_add(40),
        c[3],
    ]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusKind {
    Info,
    Ok,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallRequest {
    Catalog {
        package_id: String,
        name: String,
        version: String,
        source: AppSource,
        url: String,
        dest_path: PathBuf,
    },
    LocalApk {
        path: PathBuf,
    },
}

impl InstallRequest {
    pub fn package_id(&self) -> &str {
        match self {
            InstallRequest::Catalog { package_id, .. } => package_id,
            InstallRequest::LocalApk { path } => path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("local.apk"),
        }
    }

    pub fn dest_path(&self) -> Option<&Path> {
        match self {
            InstallRequest::Catalog { dest_path, .. } => Some(dest_path),
            InstallRequest::LocalApk { path } => Some(path),
        }
    }
}

/// Sink that turns an install request into an installed package.
///
/// Catalog requests receive the shared `AppStoreManager` so a real backend can
/// reuse its download pipeline (`download_apk_with`) instead of duplicating
/// HTTP/TLS handling.
pub trait InstallBackend {
    fn install(
        &mut self,
        store: &mut AppStoreManager,
        request: &InstallRequest,
    ) -> Result<InstalledPackage, String>;

    /// Requests seen so far, for backends that keep a log.
    fn recorded_requests(&self) -> &[InstallRequest] {
        &[]
    }
}

/// Deterministic in-memory backend for unit tests and offline CI runs.
#[derive(Debug, Default)]
pub struct FakeInstallBackend {
    pub requests: Vec<InstallRequest>,
    pub fail_package: Option<String>,
}

impl FakeInstallBackend {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_failure(package_id: &str) -> Self {
        Self {
            requests: Vec::new(),
            fail_package: Some(package_id.to_string()),
        }
    }
}

fn local_identity(path: &Path) -> (String, String, String) {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("local");
    let (package_id, version) = match stem.rsplit_once('-') {
        Some((pkg, ver))
            if pkg.contains('.') && ver.chars().next().is_some_and(|c| c.is_ascii_digit()) =>
        {
            (pkg.to_string(), ver.to_string())
        }
        _ => (
            if stem.contains('.') {
                stem.to_string()
            } else {
                format!("local.{stem}")
            },
            "local".to_string(),
        ),
    };
    (package_id, stem.to_string(), version)
}

impl InstallBackend for FakeInstallBackend {
    fn install(
        &mut self,
        _store: &mut AppStoreManager,
        request: &InstallRequest,
    ) -> Result<InstalledPackage, String> {
        self.requests.push(request.clone());
        let package_id = request.package_id().to_string();
        if self.fail_package.as_deref() == Some(package_id.as_str()) {
            return Err(format!("fake backend refused {package_id}"));
        }
        match request {
            InstallRequest::Catalog {
                package_id,
                name,
                version,
                dest_path,
                ..
            } => Ok(InstalledPackage {
                package_id: package_id.clone(),
                label: name.clone(),
                version: version.clone(),
                main_activity: ".MainActivity".to_string(),
                apk_path: Some(dest_path.clone()),
            }),
            InstallRequest::LocalApk { path } => {
                let (package_id, label, version) = local_identity(path);
                Ok(InstalledPackage {
                    package_id,
                    label,
                    version,
                    main_activity: ".MainActivity".to_string(),
                    apk_path: Some(path.clone()),
                })
            }
        }
    }

    fn recorded_requests(&self) -> &[InstallRequest] {
        &self.requests
    }
}

/// Real backend: catalog installs go through `AppStoreManager::download_apk_with`
/// (TLS/HTTP download, cache reuse, SHA-256 verification, atomic write under
/// the planned destination directory); local APKs are validated and read from
/// disk.
#[derive(Debug, Default)]
pub struct StoreInstallBackend {
    pub http: HttpClientState,
    pub requests: Vec<InstallRequest>,
    pub downloads: Vec<ApkDownload>,
    pub downloaded_bytes: u64,
}

impl StoreInstallBackend {
    pub fn new() -> Self {
        Self::default()
    }
}

fn validate_apk_bytes(bytes: &[u8]) -> Result<()> {
    if bytes.len() < 4 || &bytes[..4] != b"PK\x03\x04" {
        bail!("payload is not an APK/ZIP archive");
    }
    Ok(())
}

impl InstallBackend for StoreInstallBackend {
    fn install(
        &mut self,
        store: &mut AppStoreManager,
        request: &InstallRequest,
    ) -> Result<InstalledPackage, String> {
        self.requests.push(request.clone());
        match request {
            InstallRequest::Catalog {
                package_id,
                dest_path,
                ..
            } => {
                let dest_dir = dest_path
                    .parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .map(Path::to_path_buf)
                    .unwrap_or_else(|| PathBuf::from("."));
                let download = store
                    .download_apk_with(&mut self.http, package_id, &dest_dir, None, false)
                    .map_err(|e| format!("{e:#}"))?;
                let bytes = fs::read(&download.dest_path)
                    .with_context(|| format!("read {}", download.dest_path.display()))
                    .map_err(|e| format!("{e:#}"))?;
                validate_apk_bytes(&bytes).map_err(|e| format!("{package_id}: {e}"))?;
                self.downloaded_bytes = self.downloaded_bytes.saturating_add(download.bytes);
                let installed = InstalledPackage {
                    package_id: download.package_id.clone(),
                    label: download.name.clone(),
                    version: download.version.clone(),
                    main_activity: ".MainActivity".to_string(),
                    apk_path: Some(download.dest_path.clone()),
                };
                self.downloads.push(download);
                Ok(installed)
            }
            InstallRequest::LocalApk { path } => {
                let bytes = fs::read(path)
                    .with_context(|| format!("read {}", path.display()))
                    .map_err(|e| format!("{e:#}"))?;
                validate_apk_bytes(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
                let (package_id, label, version) = local_identity(path);
                Ok(InstalledPackage {
                    package_id,
                    label,
                    version,
                    main_activity: ".MainActivity".to_string(),
                    apk_path: Some(path.clone()),
                })
            }
        }
    }

    fn recorded_requests(&self) -> &[InstallRequest] {
        &self.requests
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LauncherAction {
    Launch {
        package_id: String,
        component: Option<String>,
    },
    Install {
        package_id: String,
        ok: bool,
        message: String,
    },
    InstallLocalApk {
        path: Option<PathBuf>,
        ok: bool,
        message: String,
    },
    ToggleMicroG {
        enabled: bool,
    },
}

impl LauncherAction {
    pub fn is_ok(&self) -> bool {
        match self {
            LauncherAction::Launch { component, .. } => component.is_some(),
            LauncherAction::Install { ok, .. } => *ok,
            LauncherAction::InstallLocalApk { ok, .. } => *ok,
            LauncherAction::ToggleMicroG { .. } => true,
        }
    }

    pub fn describe(&self) -> String {
        match self {
            LauncherAction::Launch {
                package_id,
                component: Some(component),
            } => format!("launch {package_id} -> {component}"),
            LauncherAction::Launch {
                package_id,
                component: None,
            } => format!("launch {package_id} -> not installed"),
            LauncherAction::Install {
                package_id,
                ok,
                message,
            } => format!(
                "install {package_id} -> {}",
                if *ok {
                    format!("ok ({message})")
                } else {
                    format!("failed ({message})")
                }
            ),
            LauncherAction::InstallLocalApk { path, ok, message } => format!(
                "install local {} -> {}",
                path.as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "(none)".to_string()),
                if *ok {
                    format!("ok ({message})")
                } else {
                    format!("failed ({message})")
                }
            ),
            LauncherAction::ToggleMicroG { enabled } => format!(
                "microg toggle -> {}",
                if *enabled { "on" } else { "off" }
            ),
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Layout {
    w: i32,
    h: i32,
    left_x: i32,
    left_w: i32,
    right_x: i32,
    right_w: i32,
    section_y: i32,
    buttons_y: i32,
    toggle_y: i32,
    catalog_top: i32,
    catalog_bottom: i32,
    installed_top: i32,
    installed_bottom: i32,
    footer_y: i32,
}

fn layout_for(width: u32, height: u32) -> Layout {
    let w = width.max(320) as i32;
    let h = height.max(240) as i32;
    let left_x = PAD;
    let left_w = ((w - 2 * PAD - COL_GAP) / 2).max(1);
    let right_x = left_x + left_w + COL_GAP;
    let right_w = (w - PAD - right_x).max(1);
    let section_y = CONTENT_TOP;
    let buttons_y = section_y + SECTION_H + 4;
    let toggle_y = buttons_y + BUTTON_H + BUTTON_GAP;
    let catalog_top = toggle_y + BUTTON_H + BUTTON_GAP;
    let installed_top = buttons_y;
    let footer_y = h - FOOTER_H;
    let bottom = (footer_y - 4).max(CONTENT_TOP);
    Layout {
        w,
        h,
        left_x,
        left_w,
        right_x,
        right_w,
        section_y,
        buttons_y,
        toggle_y,
        catalog_top,
        catalog_bottom: bottom,
        installed_top,
        installed_bottom: bottom,
        footer_y,
    }
}

fn button_rect(l: &Layout, index: i32) -> Rect {
    let bw = (l.left_w - 2 * BUTTON_GAP) / 3;
    Rect {
        x: l.left_x + index * (bw + BUTTON_GAP),
        y: l.buttons_y,
        w: bw,
        h: BUTTON_H,
    }
}

fn toggle_rect(l: &Layout) -> Rect {
    Rect {
        x: l.left_x,
        y: l.toggle_y,
        w: l.left_w,
        h: BUTTON_H,
    }
}

fn max_scroll(count: usize, view_top: i32, view_bottom: i32) -> i32 {
    let content = count as i32 * (ROW_H + ROW_GAP) - ROW_GAP;
    let view = (view_bottom - view_top).max(0);
    (content - view).max(0)
}

fn visible_row(
    x: i32,
    w: i32,
    content_top: i32,
    index: usize,
    scroll: i32,
    view_top: i32,
    view_bottom: i32,
) -> Option<Rect> {
    let row_top = content_top - scroll + (index as i32) * (ROW_H + ROW_GAP);
    let y0 = row_top.max(view_top);
    let y1 = (row_top + ROW_H).min(view_bottom);
    if y1 - y0 < 20 {
        return None;
    }
    Some(Rect {
        x,
        y: y0,
        w,
        h: y1 - y0,
    })
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    if max_chars <= 3 {
        return s.chars().take(max_chars).collect();
    }
    let mut out: String = s.chars().take(max_chars - 3).collect();
    out.push_str("...");
    out
}

fn source_label(source: AppSource) -> &'static str {
    match source {
        AppSource::FDroid => "FDROID",
        AppSource::AuroraStore => "AURORA",
        AppSource::MicroG => "MICROG",
    }
}

fn is_actionable(id: &str) -> bool {
    id.starts_with("app:") || id.starts_with("catalog:") || id.starts_with("install:") || id == "toggle:microg"
}

pub struct LauncherState {
    store: AppStoreManager,
    packages: PackageManagerState,
    backend: Box<dyn InstallBackend>,
    viewport: (u32, u32),
    download_dir: PathBuf,
    local_apk: Option<PathBuf>,
    status: String,
    status_kind: StatusKind,
    hovered: Option<String>,
    last_hit: Option<String>,
    catalog_scroll: i32,
    installed_scroll: i32,
    installs_ok: u32,
    installs_failed: u32,
    launches: Vec<String>,
    clicks: u32,
    hover_events: u32,
    wheel_events: u32,
    frames_rendered: u64,
}

impl LauncherState {
    pub fn new(
        store: AppStoreManager,
        packages: PackageManagerState,
        backend: Box<dyn InstallBackend>,
        download_dir: impl Into<PathBuf>,
    ) -> Self {
        let installed = packages.list_packages().len();
        let status = format!(
            "READY. {installed} APPS INSTALLED. MICROG SHIM {}.",
            if store.microg_config().gms_shim_enabled {
                "ON"
            } else {
                "OFF"
            }
        );
        Self {
            store,
            packages,
            backend,
            viewport: (DEFAULT_WIDTH, DEFAULT_HEIGHT),
            download_dir: download_dir.into(),
            local_apk: None,
            status,
            status_kind: StatusKind::Info,
            hovered: None,
            last_hit: None,
            catalog_scroll: 0,
            installed_scroll: 0,
            installs_ok: 0,
            installs_failed: 0,
            launches: Vec::new(),
            clicks: 0,
            hover_events: 0,
            wheel_events: 0,
            frames_rendered: 0,
        }
    }

    pub fn set_viewport(&mut self, width: u32, height: u32) {
        self.viewport = (width.max(320), height.max(240));
        self.clamp_scroll();
    }

    pub fn viewport(&self) -> (u32, u32) {
        self.viewport
    }

    pub fn set_local_apk(&mut self, path: Option<PathBuf>) {
        self.local_apk = path;
    }

    pub fn local_apk(&self) -> Option<&Path> {
        self.local_apk.as_deref()
    }

    pub fn set_download_dir(&mut self, dir: PathBuf) {
        self.download_dir = dir;
    }

    pub fn download_dir(&self) -> &Path {
        &self.download_dir
    }

    pub fn store(&self) -> &AppStoreManager {
        &self.store
    }

    pub fn packages(&self) -> &PackageManagerState {
        &self.packages
    }

    pub fn install_requests(&self) -> &[InstallRequest] {
        self.backend.recorded_requests()
    }

    pub fn status(&self) -> &str {
        &self.status
    }

    pub fn status_kind(&self) -> StatusKind {
        self.status_kind
    }

    pub fn hovered(&self) -> Option<&str> {
        self.hovered.as_deref()
    }

    pub fn last_hit(&self) -> Option<&str> {
        self.last_hit.as_deref()
    }

    pub fn microg_enabled(&self) -> bool {
        self.store.microg_config().gms_shim_enabled
    }

    pub fn installs_ok(&self) -> u32 {
        self.installs_ok
    }

    pub fn installs_failed(&self) -> u32 {
        self.installs_failed
    }

    pub fn launches(&self) -> &[String] {
        &self.launches
    }

    pub fn clicks(&self) -> u32 {
        self.clicks
    }

    pub fn hover_events(&self) -> u32 {
        self.hover_events
    }

    pub fn wheel_events(&self) -> u32 {
        self.wheel_events
    }

    pub fn frames_rendered(&self) -> u64 {
        self.frames_rendered
    }

    pub fn catalog_scroll(&self) -> i32 {
        self.catalog_scroll
    }

    pub fn installed_scroll(&self) -> i32 {
        self.installed_scroll
    }

    fn layout(&self) -> Layout {
        layout_for(self.viewport.0, self.viewport.1)
    }

    fn set_status(&mut self, kind: StatusKind, message: String) {
        self.status_kind = kind;
        self.status = message;
    }

    fn sorted_packages(&self) -> Vec<&InstalledPackage> {
        let mut pkgs = self.packages.list_packages();
        pkgs.sort_by(|a, b| a.package_id.cmp(&b.package_id));
        pkgs
    }

    fn clamp_scroll(&mut self) {
        let l = self.layout();
        let cat_max = max_scroll(
            self.store.list_catalog().len(),
            l.catalog_top,
            l.catalog_bottom,
        );
        let inst_max = max_scroll(
            self.packages.list_packages().len(),
            l.installed_top,
            l.installed_bottom,
        );
        self.catalog_scroll = self.catalog_scroll.clamp(0, cat_max);
        self.installed_scroll = self.installed_scroll.clamp(0, inst_max);
    }

    /// Builds the ViewTree for the current state: header, status line, install
    /// buttons, microG toggle, catalog rows, installed app rows and footer.
    pub fn view_tree(&self) -> ViewTree {
        let l = self.layout();
        let hover = self.hovered.as_deref();
        let mut tree = ViewTree::new();

        tree.add_view(ViewNode {
            id: "root".to_string(),
            kind: ViewKind::Container,
            rect: Rect {
                x: 0,
                y: 0,
                w: l.w,
                h: l.h,
            },
            text: String::new(),
            bg_rgba: BG,
            fg_rgba: TEXT,
            clicks: 0,
        });
        tree.add_view(ViewNode {
            id: "header".to_string(),
            kind: ViewKind::Container,
            rect: Rect {
                x: 0,
                y: 0,
                w: l.w,
                h: HEADER_H,
            },
            text: "MINIDEX M8 LAUNCHER".to_string(),
            bg_rgba: HEADER_BG,
            fg_rgba: TEXT,
            clicks: 0,
        });

        let status_fg = match self.status_kind {
            StatusKind::Info => STATUS_INFO_FG,
            StatusKind::Ok => STATUS_OK_FG,
            StatusKind::Error => STATUS_ERROR_FG,
        };
        let status_max_chars = ((l.w - 16) / 6).max(8) as usize;
        tree.add_view(ViewNode {
            id: "status".to_string(),
            kind: ViewKind::TextView,
            rect: Rect {
                x: 0,
                y: STATUS_Y,
                w: l.w,
                h: STATUS_H,
            },
            text: truncate_chars(&self.status, status_max_chars),
            bg_rgba: STATUS_BG,
            fg_rgba: status_fg,
            clicks: 0,
        });

        tree.add_view(ViewNode {
            id: "catalog_header".to_string(),
            kind: ViewKind::TextView,
            rect: Rect {
                x: l.left_x,
                y: l.section_y,
                w: l.left_w,
                h: SECTION_H,
            },
            text: format!("APP CATALOG ({})", self.store.list_catalog().len()),
            bg_rgba: BG,
            fg_rgba: ACCENT,
            clicks: 0,
        });
        tree.add_view(ViewNode {
            id: "installed_header".to_string(),
            kind: ViewKind::TextView,
            rect: Rect {
                x: l.right_x,
                y: l.section_y,
                w: l.right_w,
                h: SECTION_H,
            },
            text: format!("INSTALLED APPS ({})", self.packages.list_packages().len()),
            bg_rgba: BG,
            fg_rgba: ACCENT,
            clicks: 0,
        });

        let buttons = [
            ("install:fdroid", "INSTALL F-DROID"),
            ("install:aurora", "INSTALL AURORA"),
            ("install:apk", "INSTALL APK"),
        ];
        for (i, (id, label)) in buttons.iter().enumerate() {
            let bg = if hover == Some(*id) {
                lighten(BUTTON_BG)
            } else {
                BUTTON_BG
            };
            tree.add_view(ViewNode {
                id: (*id).to_string(),
                kind: ViewKind::Button,
                rect: button_rect(&l, i as i32),
                text: (*label).to_string(),
                bg_rgba: bg,
                fg_rgba: [0xFF, 0xFF, 0xFF, 0xFF],
                clicks: 0,
            });
        }

        let microg_on = self.microg_enabled();
        let toggle_bg = if hover == Some("toggle:microg") {
            lighten(if microg_on { TOGGLE_ON_BG } else { TOGGLE_OFF_BG })
        } else if microg_on {
            TOGGLE_ON_BG
        } else {
            TOGGLE_OFF_BG
        };
        tree.add_view(ViewNode {
            id: "toggle:microg".to_string(),
            kind: ViewKind::Button,
            rect: toggle_rect(&l),
            text: if microg_on {
                "MICROG SHIM: ON".to_string()
            } else {
                "MICROG SHIM: OFF".to_string()
            },
            bg_rgba: toggle_bg,
            fg_rgba: [0xFF, 0xFF, 0xFF, 0xFF],
            clicks: 0,
        });

        let catalog = self.store.list_catalog();
        for (i, entry) in catalog.iter().enumerate() {
            let Some(rect) = visible_row(
                l.left_x,
                l.left_w,
                l.catalog_top,
                i,
                self.catalog_scroll,
                l.catalog_top,
                l.catalog_bottom,
            ) else {
                continue;
            };
            let id = format!("catalog:{}", entry.package_id);
            let bg = if hover == Some(id.as_str()) {
                lighten(ROW_BG)
            } else {
                ROW_BG
            };
            tree.add_view(ViewNode {
                id,
                kind: ViewKind::Button,
                rect,
                text: format!(
                    "{} {} [{}]",
                    entry.name,
                    entry.version,
                    source_label(entry.source)
                ),
                bg_rgba: bg,
                fg_rgba: TEXT,
                clicks: 0,
            });
        }

        let installed = self.sorted_packages();
        for (i, pkg) in installed.iter().enumerate() {
            let Some(rect) = visible_row(
                l.right_x,
                l.right_w,
                l.installed_top,
                i,
                self.installed_scroll,
                l.installed_top,
                l.installed_bottom,
            ) else {
                continue;
            };
            let id = format!("app:{}", pkg.package_id);
            let bg = if hover == Some(id.as_str()) {
                lighten(ROW_BG)
            } else {
                ROW_BG
            };
            tree.add_view(ViewNode {
                id,
                kind: ViewKind::Button,
                rect,
                text: format!("{} {}", pkg.label, pkg.version),
                bg_rgba: bg,
                fg_rgba: TEXT,
                clicks: 0,
            });
        }

        if installed.is_empty() {
            tree.add_view(ViewNode {
                id: "installed:empty".to_string(),
                kind: ViewKind::TextView,
                rect: Rect {
                    x: l.right_x,
                    y: l.installed_top,
                    w: l.right_w,
                    h: ROW_H,
                },
                text: "NO APPS INSTALLED. USE CATALOG BUTTONS.".to_string(),
                bg_rgba: BG,
                fg_rgba: ACCENT,
                clicks: 0,
            });
        }

        tree.add_view(ViewNode {
            id: "footer".to_string(),
            kind: ViewKind::Container,
            rect: Rect {
                x: 0,
                y: l.footer_y,
                w: l.w,
                h: FOOTER_H,
            },
            text: "CLICK: LAUNCH / INSTALL  -  WHEEL: SCROLL  -  ESC: QUIT".to_string(),
            bg_rgba: HEADER_BG,
            fg_rgba: ACCENT,
            clicks: 0,
        });

        tree
    }

    pub fn render(&mut self) -> Bitmap {
        let (w, h) = self.viewport;
        self.frames_rendered += 1;
        self.view_tree().render(w, h)
    }

    pub fn render_frame(&mut self, width: u32, height: u32) -> Bitmap {
        self.set_viewport(width, height);
        self.render()
    }

    pub fn render_to_png(&mut self, path: &Path) -> Result<()> {
        let bmp = self.render();
        bmp.save_png(path)?;
        Ok(())
    }

    /// Updates the hovered view id for the pointer position; returns the new id.
    pub fn hover(&mut self, x: i32, y: i32) -> Option<String> {
        let tree = self.view_tree();
        let hit = tree
            .hit_test(x, y)
            .map(|v| v.id.clone())
            .filter(|id| is_actionable(id));
        if hit != self.hovered {
            self.hovered = hit;
            if self.hovered.is_some() {
                self.hover_events += 1;
            }
        }
        self.hovered.clone()
    }

    /// Scrolls the list under `(x, y)` by `lines` wheel notches (positive = up).
    pub fn scroll_at(&mut self, x: i32, y: i32, lines: i32) -> bool {
        if lines == 0 {
            return false;
        }
        let l = self.layout();
        let delta = lines * (ROW_H + ROW_GAP);
        let in_catalog =
            x >= l.left_x && x < l.left_x + l.left_w && y >= l.catalog_top && y < l.catalog_bottom;
        let in_installed =
            x >= l.right_x && x < l.right_x + l.right_w && y >= l.installed_top && y < l.installed_bottom;
        let changed = if in_catalog {
            let max = max_scroll(
                self.store.list_catalog().len(),
                l.catalog_top,
                l.catalog_bottom,
            );
            let new = (self.catalog_scroll - delta).clamp(0, max);
            let changed = new != self.catalog_scroll;
            self.catalog_scroll = new;
            changed
        } else if in_installed {
            let max = max_scroll(
                self.packages.list_packages().len(),
                l.installed_top,
                l.installed_bottom,
            );
            let new = (self.installed_scroll - delta).clamp(0, max);
            let changed = new != self.installed_scroll;
            self.installed_scroll = new;
            changed
        } else {
            false
        };
        if changed {
            self.wheel_events += 1;
        }
        changed
    }

    /// Dispatches a click at pixel `(x, y)` through ViewTree hit-testing and
    /// runs the action bound to the hit view id. Returns `None` when the click
    /// hit a non-interactive view or empty space.
    pub fn click(&mut self, x: i32, y: i32) -> Option<LauncherAction> {
        self.clicks += 1;
        let mut tree = self.view_tree();
        let hit = tree.dispatch_click(x, y)?;
        self.last_hit = Some(hit.clone());
        let action = self.activate(&hit);
        self.clamp_scroll();
        action
    }

    fn activate(&mut self, id: &str) -> Option<LauncherAction> {
        if let Some(pkg) = id.strip_prefix("app:") {
            Some(self.launch_app(pkg))
        } else if let Some(pkg) = id.strip_prefix("catalog:") {
            Some(self.install_catalog(pkg))
        } else if id == "install:fdroid" {
            Some(self.install_catalog(FDROID_PACKAGE))
        } else if id == "install:aurora" {
            Some(self.install_catalog(AURORA_PACKAGE))
        } else if id == "install:apk" {
            Some(self.install_local_apk())
        } else if id == "toggle:microg" {
            Some(self.toggle_microg())
        } else {
            None
        }
    }

    fn launch_app(&mut self, pkg: &str) -> LauncherAction {
        let intent = Intent {
            action: "android.intent.action.MAIN".to_string(),
            package: Some(pkg.to_string()),
            data_uri: None,
        };
        match self.packages.resolve_intent(&intent) {
            Some(component) => {
                self.set_status(StatusKind::Ok, format!("LAUNCHED {component}"));
                self.launches.push(component.clone());
                LauncherAction::Launch {
                    package_id: pkg.to_string(),
                    component: Some(component),
                }
            }
            None => {
                self.set_status(
                    StatusKind::Error,
                    format!("LAUNCH FAILED: {pkg} NOT INSTALLED"),
                );
                LauncherAction::Launch {
                    package_id: pkg.to_string(),
                    component: None,
                }
            }
        }
    }

    fn install_catalog(&mut self, pkg: &str) -> LauncherAction {
        let Some(entry) = self.store.find_package(pkg).cloned() else {
            let message = format!("UNKNOWN CATALOG PACKAGE: {pkg}");
            self.set_status(StatusKind::Error, message.clone());
            return LauncherAction::Install {
                package_id: pkg.to_string(),
                ok: false,
                message,
            };
        };
        let plan = match self.store.plan_download(pkg, &self.download_dir) {
            Ok(plan) => plan,
            Err(e) => {
                let message = format!("PLAN FAILED: {e}");
                self.set_status(StatusKind::Error, message.clone());
                return LauncherAction::Install {
                    package_id: pkg.to_string(),
                    ok: false,
                    message,
                };
            }
        };
        let request = InstallRequest::Catalog {
            package_id: entry.package_id.clone(),
            name: entry.name.clone(),
            version: entry.version.clone(),
            source: entry.source,
            url: plan.url.clone(),
            dest_path: plan.dest_path.clone(),
        };
        match self.backend.install(&mut self.store, &request) {
            Ok(installed) => {
                self.packages.install_package(installed);
                self.installs_ok += 1;
                let message = format!("INSTALLED {} {}", entry.name, entry.version);
                self.set_status(StatusKind::Ok, message.clone());
                LauncherAction::Install {
                    package_id: pkg.to_string(),
                    ok: true,
                    message,
                }
            }
            Err(e) => {
                self.installs_failed += 1;
                let message = format!("INSTALL FAILED: {e}");
                self.set_status(StatusKind::Error, message.clone());
                LauncherAction::Install {
                    package_id: pkg.to_string(),
                    ok: false,
                    message,
                }
            }
        }
    }

    fn install_local_apk(&mut self) -> LauncherAction {
        let Some(path) = self.local_apk.clone() else {
            let message = "NO LOCAL APK SET. PASS --APK <PATH>".to_string();
            self.set_status(StatusKind::Error, message.clone());
            return LauncherAction::InstallLocalApk {
                path: None,
                ok: false,
                message,
            };
        };
        match self
            .backend
            .install(&mut self.store, &InstallRequest::LocalApk { path: path.clone() })
        {
            Ok(installed) => {
                let label = installed.label.clone();
                self.packages.install_package(installed);
                self.installs_ok += 1;
                let message = format!("INSTALLED LOCAL APK {label}");
                self.set_status(StatusKind::Ok, message.clone());
                LauncherAction::InstallLocalApk {
                    path: Some(path),
                    ok: true,
                    message,
                }
            }
            Err(e) => {
                self.installs_failed += 1;
                let message = format!("INSTALL FAILED: {e}");
                self.set_status(StatusKind::Error, message.clone());
                LauncherAction::InstallLocalApk {
                    path: Some(path),
                    ok: false,
                    message,
                }
            }
        }
    }

    fn toggle_microg(&mut self) -> LauncherAction {
        let enabled = !self.microg_enabled();
        self.store.set_microg_enabled(enabled);
        let message = format!("MICROG SHIM {}", if enabled { "ON" } else { "OFF" });
        self.set_status(StatusKind::Info, message);
        LauncherAction::ToggleMicroG { enabled }
    }
}

impl SoftwareSurface for LauncherState {
    fn preferred_size(&self) -> (u32, u32) {
        self.viewport
    }

    fn window_title(&self) -> String {
        format!(
            "MiniDeX M8 Launcher | microG {} | {} apps",
            if self.microg_enabled() { "on" } else { "off" },
            self.packages.list_packages().len()
        )
    }

    fn render_frame(&mut self, width: u32, height: u32) -> Bitmap {
        LauncherState::render_frame(self, width, height)
    }

    fn pointer_move(&mut self, x: i32, y: i32) -> bool {
        let before = self.hovered.clone();
        self.hover(x, y);
        self.hovered != before
    }

    fn pointer_click(&mut self, x: i32, y: i32) -> bool {
        self.click(x, y).is_some()
    }

    fn wheel(&mut self, x: i32, y: i32, lines: i32) -> bool {
        self.scroll_at(x, y, lines)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeadlessEvent {
    Click(i32, i32),
    Hover(i32, i32),
    Scroll(i32, i32, i32),
}

#[derive(Debug, Clone, Default)]
pub struct HeadlessConfig {
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub events: Vec<HeadlessEvent>,
    pub out_png: Option<PathBuf>,
}

#[derive(Debug, Clone, Default)]
pub struct HeadlessReport {
    pub clicks: u32,
    pub actions: Vec<LauncherAction>,
    pub final_status: String,
    pub png_path: Option<PathBuf>,
    pub frames: u64,
    pub installed_count: usize,
    pub microg_enabled: bool,
}

/// Drives a launcher without a window: replays synthetic hover/click/scroll
/// events, then renders one frame and optionally writes it as a PNG.
pub fn run_headless(state: &mut LauncherState, cfg: &HeadlessConfig) -> Result<HeadlessReport> {
    if let (Some(w), Some(h)) = (cfg.width, cfg.height) {
        state.set_viewport(w, h);
    }
    let mut actions = Vec::new();
    for event in &cfg.events {
        match event {
            HeadlessEvent::Click(x, y) => {
                if let Some(action) = state.click(*x, *y) {
                    actions.push(action);
                }
            }
            HeadlessEvent::Hover(x, y) => {
                state.hover(*x, *y);
            }
            HeadlessEvent::Scroll(x, y, lines) => {
                state.scroll_at(*x, *y, *lines);
            }
        }
    }
    let mut png_path = None;
    if let Some(out) = &cfg.out_png {
        state.render_to_png(out)?;
        png_path = Some(out.clone());
    } else {
        let _ = state.render();
    }
    Ok(HeadlessReport {
        clicks: state.clicks,
        actions,
        final_status: state.status.clone(),
        png_path,
        frames: state.frames_rendered,
        installed_count: state.packages.list_packages().len(),
        microg_enabled: state.microg_enabled(),
    })
}
