// SPDX-License-Identifier: GPL-3.0-or-later
//! Lightweight DEX/JAR header loader and core AOSP JNI binding registry.

use anyhow::{bail, Context, Result};
use std::collections::HashMap;
use std::io::{Cursor, Read};
use zip::ZipArchive;

#[derive(Debug, Clone)]
pub struct DexHeaderSummary {
    pub version: String,
    pub file_size: u32,
    pub string_ids_size: u32,
    pub type_ids_size: u32,
    pub method_ids_size: u32,
    pub class_defs_size: u32,
}

#[derive(Debug)]
pub struct FrameworkDexArchive {
    loaded: HashMap<String, DexHeaderSummary>,
    native_bindings: HashMap<(String, String), String>,
}

impl Default for FrameworkDexArchive {
    fn default() -> Self {
        Self::new()
    }
}

fn read_le_u32(bytes: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
}

impl FrameworkDexArchive {
    pub fn new() -> Self {
        let mut archive = Self {
            loaded: HashMap::new(),
            native_bindings: HashMap::new(),
        };
        archive.register_native_binding("Landroid/os/SystemClock;", "uptimeMillis", "m8_sysclock_uptime_ms");
        archive.register_native_binding("Landroid/os/Process;", "myPid", "m8_process_my_pid");
        archive.register_native_binding("Landroid/util/Log;", "println_native", "m8_log_println_native");
        archive.register_native_binding("Landroid/graphics/Bitmap;", "nativeCreate", "m8_bitmap_native_create");
        archive.register_native_binding(
            "Landroid/database/sqlite/SQLiteConnection;",
            "nativeOpen",
            "m8_sqlite_native_open",
        );
        archive
    }

    pub fn load_dex_bytes(&mut self, name: &str, bytes: &[u8]) -> Result<DexHeaderSummary> {
        if bytes.len() < 112 {
            bail!("DEX '{name}' too short: {} bytes (need >= 112)", bytes.len());
        }
        if &bytes[0..4] != b"dex\n" || bytes[7] != 0 {
            bail!("DEX '{name}' has invalid magic header");
        }
        let ver_str = std::str::from_utf8(&bytes[4..7])
            .with_context(|| format!("DEX '{name}' version is not valid UTF-8"))?;
        let ver_num: u32 = ver_str
            .parse()
            .with_context(|| format!("DEX '{name}' invalid version '{ver_str}'"))?;
        if !(35..=41).contains(&ver_num) {
            bail!("DEX '{name}' unsupported version '{ver_str}' (expected 035..041)");
        }

        let summary = DexHeaderSummary {
            version: ver_str.to_string(),
            file_size: read_le_u32(bytes, 32),
            string_ids_size: read_le_u32(bytes, 56),
            type_ids_size: read_le_u32(bytes, 64),
            method_ids_size: read_le_u32(bytes, 88),
            class_defs_size: read_le_u32(bytes, 96),
        };
        self.loaded.insert(name.to_string(), summary.clone());
        Ok(summary)
    }

    pub fn load_jar_bytes(&mut self, bytes: &[u8]) -> Result<Vec<DexHeaderSummary>> {
        let mut zip = ZipArchive::new(Cursor::new(bytes))
            .context("failed to open JAR/APK archive for DEX loading")?;
        let mut summaries = Vec::new();
        for i in 0..zip.len() {
            let mut file = zip.by_index(i)?;
            let fname = file.name().to_string();
            let is_classes_dex = fname.starts_with("classes") && fname.ends_with(".dex") && !fname.contains('/');
            if !is_classes_dex {
                continue;
            }
            let mut dex_bytes = Vec::new();
            file.read_to_end(&mut dex_bytes)?;
            summaries.push(self.load_dex_bytes(&fname, &dex_bytes)?);
        }
        Ok(summaries)
    }

    pub fn lookup_native_binding(&self, class_desc: &str, method: &str) -> Option<&str> {
        self.native_bindings
            .get(&(class_desc.to_string(), method.to_string()))
            .map(String::as_str)
    }

    pub fn register_native_binding(&mut self, class_desc: &str, method: &str, host_fn: &str) {
        self.native_bindings.insert(
            (class_desc.to_string(), method.to_string()),
            host_fn.to_string(),
        );
    }

    pub fn loaded_dex_count(&self) -> usize {
        self.loaded.len()
    }
}
