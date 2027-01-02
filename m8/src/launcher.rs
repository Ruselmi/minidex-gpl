// SPDX-License-Identifier: GPL-3.0-or-later
//! Stage 13 desktop launcher UI built on `AppStoreManager`,
//! `PackageManagerState`, and `ViewTree` software rendering.

use crate::android_shell::PackageManagerState;
use crate::app_store::AppStoreManager;
use crate::ui_canvas::{Bitmap, Rect, ViewKind, ViewNode, ViewTree};
use anyhow::Result;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LauncherAction {
    ToggleMicroG(bool),
    DownloadPackage(String),
    LaunchPackage(String),
    None,
}

#[derive(Debug)]
pub struct MiniDexLauncher {
    pub width: u32,
    pub height: u32,
    pub store: AppStoreManager,
    pub packages: PackageManagerState,
    pub view_tree: ViewTree,
}

impl MiniDexLauncher {
    pub fn new(width: u32, height: u32) -> Self {
        let mut launcher = Self {
            width,
            height,
            store: AppStoreManager::new(),
            packages: PackageManagerState::new(),
            view_tree: ViewTree::new(),
        };
        launcher.rebuild_ui();
        launcher
    }

    pub fn rebuild_ui(&mut self) {
        let mut tree = ViewTree::new();
        let w = self.width as i32;
        let pad = 16;

        // Header banner
        tree.add_view(ViewNode {
            id: "header".to_string(),
            kind: ViewKind::TextView,
            rect: Rect {
                x: 0,
                y: 0,
                w,
                h: 48,
            },
            text: "MINIDEX M8 LAUNCHER".to_string(),
            bg_rgba: [0x1F, 0x29, 0x37, 0xFF],
            fg_rgba: [0xF9, 0xFA, 0xFB, 0xFF],
            clicks: 0,
        });

        // microG toggle button
        let microg_on = self.store.microg_config().gms_shim_enabled;
        tree.add_view(ViewNode {
            id: "microg_toggle".to_string(),
            kind: ViewKind::Button,
            rect: Rect {
                x: pad,
                y: 64,
                w: 220,
                h: 40,
            },
            text: if microg_on {
                "MICROG: ON".to_string()
            } else {
                "MICROG: OFF".to_string()
            },
            bg_rgba: if microg_on {
                [0x15, 0x80, 0x3D, 0xFF]
            } else {
                [0x99, 0x1B, 0x1B, 0xFF]
            },
            fg_rgba: [0xFF, 0xFF, 0xFF, 0xFF],
            clicks: 0,
        });

        // Store download buttons
        let store_buttons = [
            ("dl_fdroid", "DL F-DROID", [0x1D, 0x4E, 0xD8, 0xFF]),
            ("dl_aurora", "DL AURORA", [0x0F, 0x76, 0x6E, 0xFF]),
            ("dl_microg", "DL MICROG", [0x6D, 0x28, 0xD9, 0xFF]),
        ];
        for (idx, (id, label, bg)) in store_buttons.iter().enumerate() {
            let bx = pad + (idx as i32) * 186;
            tree.add_view(ViewNode {
                id: (*id).to_string(),
                kind: ViewKind::Button,
                rect: Rect {
                    x: bx,
                    y: 120,
                    w: 170,
                    h: 40,
                },
                text: (*label).to_string(),
                bg_rgba: *bg,
                fg_rgba: [0xFF, 0xFF, 0xFF, 0xFF],
                clicks: 0,
            });
        }

        // Installed package tiles (sorted for deterministic layout)
        let mut installed: Vec<(String, String)> = self
            .packages
            .list_packages()
            .into_iter()
            .map(|p| (p.package_id.clone(), p.label.clone()))
            .collect();
        installed.sort_by(|a, b| a.0.cmp(&b.0));

        let tile_w = 180;
        let tile_h = 56;
        let gap = 16;
        let cols = ((w - pad).max(tile_w) / (tile_w + gap)).max(1);
        for (i, (pkg_id, label)) in installed.into_iter().enumerate() {
            let col = (i as i32) % cols;
            let row = (i as i32) / cols;
            let tx = pad + col * (tile_w + gap);
            let ty = 184 + row * (tile_h + gap);
            tree.add_view(ViewNode {
                id: format!("pkg:{pkg_id}"),
                kind: ViewKind::Button,
                rect: Rect {
                    x: tx,
                    y: ty,
                    w: tile_w,
                    h: tile_h,
                },
                text: label,
                bg_rgba: [0x37, 0x41, 0x51, 0xFF],
                fg_rgba: [0xF3, 0xF4, 0xF6, 0xFF],
                clicks: 0,
            });
        }

        self.view_tree = tree;
    }

    pub fn handle_click(&mut self, x: i32, y: i32) -> LauncherAction {
        let Some(hit_id) = self.view_tree.dispatch_click(x, y) else {
            return LauncherAction::None;
        };

        match hit_id.as_str() {
            "microg_toggle" => {
                let next = !self.store.microg_config().gms_shim_enabled;
                self.store.set_microg_enabled(next);
                self.rebuild_ui();
                LauncherAction::ToggleMicroG(next)
            }
            "dl_fdroid" => LauncherAction::DownloadPackage("org.fdroid.fdroid".to_string()),
            "dl_aurora" => LauncherAction::DownloadPackage("com.aurora.store".to_string()),
            "dl_microg" => LauncherAction::DownloadPackage("com.google.android.gms".to_string()),
            id if id.starts_with("pkg:") => {
                LauncherAction::LaunchPackage(id.trim_start_matches("pkg:").to_string())
            }
            _ => LauncherAction::None,
        }
    }

    pub fn render(&self) -> Bitmap {
        self.view_tree.render(self.width, self.height)
    }

    pub fn save_preview_png(&self, path: &Path) -> Result<()> {
        self.render().save_png(path)
    }
}
