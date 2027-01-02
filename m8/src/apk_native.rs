// SPDX-License-Identifier: GPL-3.0-or-later
//! Real `.apk` extractor for `lib/arm64-v8a/*.so` native libraries and `assets/**`.

use crate::elf64::Elf64Image;
use crate::memory::GuestMemory;
use anyhow::{bail, Context, Result};
use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::path::Path;
use zip::ZipArchive;

#[derive(Debug, Default)]
pub struct ApkNativeBundle {
    pub arm64_libs: HashMap<String, Vec<u8>>,
    pub other_abi_libs: Vec<String>,
    pub assets: HashMap<String, Vec<u8>>,
}

impl ApkNativeBundle {
    pub fn open(path: &Path) -> Result<Self> {
        let bytes = std::fs::read(path)
            .with_context(|| format!("failed to read APK {}", path.display()))?;
        Self::from_bytes(&bytes)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        let mut archive = ZipArchive::new(Cursor::new(bytes))
            .context("invalid APK zip archive")?;
        let mut bundle = Self::default();

        for i in 0..archive.len() {
            let mut file = archive.by_index(i)?;
            if file.is_dir() {
                continue;
            }
            let name = file.name().replace('\\', "/");
            if let Some(lib_name) = name.strip_prefix("lib/arm64-v8a/") {
                if lib_name.ends_with(".so") && !lib_name.contains('/') {
                    let mut data = Vec::with_capacity(file.size() as usize);
                    file.read_to_end(&mut data)?;
                    bundle.arm64_libs.insert(lib_name.to_string(), data);
                }
            } else if name.starts_with("lib/") && name.ends_with(".so") {
                bundle.other_abi_libs.push(name);
            } else if let Some(asset_rel) = name.strip_prefix("assets/") {
                if !asset_rel.is_empty() {
                    let mut data = Vec::with_capacity(file.size() as usize);
                    file.read_to_end(&mut data)?;
                    bundle.assets.insert(asset_rel.to_string(), data);
                }
            }
        }
        Ok(bundle)
    }

    pub fn load_library(
        &self,
        name: &str,
        mem: &mut GuestMemory,
        base_va: u64,
    ) -> Result<Elf64Image> {
        let Some(bytes) = self.arm64_libs.get(name) else {
            bail!("ARM64 library '{name}' not found in APK (available: {:?})", self.arm64_libs.keys().collect::<Vec<_>>());
        };
        Elf64Image::load(bytes, mem, base_va)
    }

    pub fn get_asset(&self, rel_path: &str) -> Option<&[u8]> {
        self.assets.get(rel_path).map(|v| v.as_slice())
    }
}
