// SPDX-License-Identifier: GPL-3.0-or-later
//! Minimal Android NativeActivity / ALooper / AConfiguration state for M8 HLE thunks.

use crate::memory::GuestMemory;
use anyhow::Result;
use std::collections::HashMap;

/// Returned by `ALooper_pollOnce` / `ALooper_pollAll` when woken via `ALooper_wake`.
pub const ALOOPER_POLL_WAKE: i32 = -1;
/// Returned by `ALooper_pollOnce` / `ALooper_pollAll` when no event arrives before timeout.
pub const ALOOPER_POLL_TIMEOUT: i32 = -3;

/// Size in bytes of the synthetic `ANativeActivity` guest struct.
pub const ANATIVE_ACTIVITY_SIZE: u64 = 128;

#[derive(Debug, Default)]
pub struct LooperState {
    pub handle: u64,
    pub opts: i32,
    pending_wake: bool,
    next_handle: u64,
}

impl LooperState {
    pub fn new() -> Self {
        Self {
            handle: 0,
            opts: 0,
            pending_wake: false,
            next_handle: 0x5000_0001,
        }
    }

    pub fn prepare(&mut self, opts: i32) -> u64 {
        self.opts = opts;
        if self.handle == 0 {
            self.handle = self.next_handle;
            self.next_handle += 1;
        }
        self.handle
    }

    pub fn poll_once(&mut self, _timeout_ms: i32) -> i32 {
        if self.pending_wake {
            self.pending_wake = false;
            ALOOPER_POLL_WAKE
        } else {
            ALOOPER_POLL_TIMEOUT
        }
    }

    pub fn wake(&mut self) {
        self.pending_wake = true;
    }

    pub fn has_pending_wake(&self) -> bool {
        self.pending_wake
    }
}

#[derive(Debug, Clone)]
pub struct ConfigEntry {
    pub density: u32,
    pub sdk_version: u32,
    pub language: String,
    pub country: String,
}

impl Default for ConfigEntry {
    fn default() -> Self {
        Self {
            density: 320,
            sdk_version: 36,
            language: "en".to_string(),
            country: "US".to_string(),
        }
    }
}

#[derive(Debug)]
pub struct ConfigState {
    pub density: u32,
    pub sdk_version: u32,
    pub language: String,
    pub country: String,
    configs: HashMap<u64, ConfigEntry>,
    next_handle: u64,
}

impl Default for ConfigState {
    fn default() -> Self {
        Self::new()
    }
}

impl ConfigState {
    pub fn new() -> Self {
        Self {
            density: 320,
            sdk_version: 36,
            language: "en".to_string(),
            country: "US".to_string(),
            configs: HashMap::new(),
            next_handle: 0x6000_0001,
        }
    }

    pub fn create_config(&mut self) -> u64 {
        let handle = self.next_handle;
        self.next_handle += 1;
        self.configs.insert(
            handle,
            ConfigEntry {
                density: self.density,
                sdk_version: self.sdk_version,
                language: self.language.clone(),
                country: self.country.clone(),
            },
        );
        handle
    }

    pub fn get_density(&self, handle: u64) -> i32 {
        self.configs
            .get(&handle)
            .map(|c| c.density as i32)
            .unwrap_or(self.density as i32)
    }

    pub fn get_sdk_version(&self, handle: u64) -> i32 {
        self.configs
            .get(&handle)
            .map(|c| c.sdk_version as i32)
            .unwrap_or(self.sdk_version as i32)
    }

    pub fn delete_config(&mut self, handle: u64) {
        self.configs.remove(&handle);
    }
}

#[derive(Debug, Default)]
pub struct NativeActivityState {
    pub finished: bool,
    pub activity_va: u64,
}

impl NativeActivityState {
    pub fn new() -> Self {
        Self {
            finished: false,
            activity_va: 0,
        }
    }

    pub fn finish(&mut self) {
        self.finished = true;
    }

    /// Allocates a 128-byte `ANativeActivity` struct in guest memory and populates:
    /// - `+0`: `callbacks` (pointer to zeroed callback table)
    /// - `+8`: `vm`
    /// - `+16`: `env`
    /// - `+32`: `assetManager`
    pub fn install_native_activity(
        &mut self,
        mem: &mut GuestMemory,
        vm_va: u64,
        env_va: u64,
        asset_mgr_va: u64,
    ) -> Result<u64> {
        let callbacks_va = mem.malloc_simple(ANATIVE_ACTIVITY_SIZE);
        let activity_va = mem.malloc_simple(ANATIVE_ACTIVITY_SIZE);

        let zeros = [0u8; ANATIVE_ACTIVITY_SIZE as usize];
        mem.write_bytes(callbacks_va, &zeros)?;
        mem.write_bytes(activity_va, &zeros)?;

        mem.write_u64(activity_va, callbacks_va)?;
        mem.write_u64(activity_va + 8, vm_va)?;
        mem.write_u64(activity_va + 16, env_va)?;
        mem.write_u64(activity_va + 32, asset_mgr_va)?;

        self.activity_va = activity_va;
        self.finished = false;
        Ok(activity_va)
    }
}
