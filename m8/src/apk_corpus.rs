// SPDX-License-Identifier: GPL-3.0-or-later
//! Batch APK triage runner for evaluating arm64-v8a library & asset readiness.

use crate::apk_native::ApkNativeBundle;
use crate::memory::GuestMemory;
use std::path::Path;

#[derive(Debug, Clone)]
pub struct ApkTriageReport {
    pub name: String,
    pub arm64_libs: usize,
    pub assets: usize,
    pub loaded_ok: usize,
    pub errors: Vec<String>,
    pub score_pct: u8,
}

pub fn triage_apk_bytes(name: &str, apk_bytes: &[u8]) -> ApkTriageReport {
    let mut errors = Vec::new();
    let bundle = match ApkNativeBundle::from_bytes(apk_bytes) {
        Ok(b) => b,
        Err(e) => {
            errors.push(format!("bundle parse error: {e}"));
            return ApkTriageReport {
                name: name.to_string(),
                arm64_libs: 0,
                assets: 0,
                loaded_ok: 0,
                errors,
                score_pct: 0,
            };
        }
    };

    let arm64_libs = bundle.arm64_libs.len();
    let assets = bundle.assets.len();
    let mut loaded_ok = 0usize;
    let mut mem = GuestMemory::new();
    let mut next_base = 0x1000_0000u64;

    let mut lib_names: Vec<String> = bundle.arm64_libs.keys().cloned().collect();
    lib_names.sort();
    for lib_name in lib_names {
        match bundle.load_library(&lib_name, &mut mem, next_base) {
            Ok(_) => {
                loaded_ok += 1;
                next_base = next_base.saturating_add(0x0100_0000);
            }
            Err(e) => errors.push(format!("{lib_name}: {e}")),
        }
    }

    let score_pct = if arm64_libs == 0 {
        if errors.is_empty() { 100 } else { 0 }
    } else {
        ((loaded_ok * 100) / arm64_libs).min(100) as u8
    };

    ApkTriageReport {
        name: name.to_string(),
        arm64_libs,
        assets,
        loaded_ok,
        errors,
        score_pct,
    }
}

pub fn triage_apk_directory(dir: &Path) -> Vec<ApkTriageReport> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut paths = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file()
            && path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("apk"))
                .unwrap_or(false)
        {
            paths.push(path);
        }
    }
    paths.sort();

    let mut reports = Vec::with_capacity(paths.len());
    for path in paths {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("unknown.apk")
            .to_string();
        match std::fs::read(&path) {
            Ok(bytes) => reports.push(triage_apk_bytes(&name, &bytes)),
            Err(e) => reports.push(ApkTriageReport {
                name,
                arm64_libs: 0,
                assets: 0,
                loaded_ok: 0,
                errors: vec![format!("read error: {e}")],
                score_pct: 0,
            }),
        }
    }
    reports
}

pub fn format_corpus_markdown(reports: &[ApkTriageReport]) -> String {
    let mut out = String::new();
    out.push_str("| APK | ARM64 Libs | Loaded | Assets | Score | Errors |\n");
    out.push_str("|---|---:|---:|---:|---:|---|\n");
    for r in reports {
        let err_summary = if r.errors.is_empty() {
            "none".to_string()
        } else {
            r.errors.join("; ").replace('|', "/")
        };
        out.push_str(&format!(
            "| {} | {} | {} | {} | {}% | {} |\n",
            r.name, r.arm64_libs, r.loaded_ok, r.assets, r.score_pct, err_summary
        ));
    }
    out
}
