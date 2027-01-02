// SPDX-License-Identifier: GPL-3.0-or-later
//! Multi-threaded OS worker execution for AArch64 guest code.

use crate::memory::{SharedGuestMemory, PROT_EXEC, PROT_READ};
use crate::M8Runtime;
use anyhow::Result;
use std::thread::{self, JoinHandle};

/// Spawns a real OS thread with an isolated `M8Runtime`, maps `code_bytes` at `code_va`,
/// sets `x0 = arg0`, runs up to 50,000 blocks, and returns the resulting `x0`.
///
/// Works with both the Cranelift and Dynarmic backends.
pub fn spawn_guest_thread(
    shared_mem: SharedGuestMemory,
    code_va: u64,
    code_bytes: Vec<u8>,
    arg0: u64,
) -> JoinHandle<Result<u64>> {
    thread::spawn(move || {
        let _shared = shared_mem;
        let mut rt = M8Runtime::new(None)?;
        let len = code_bytes.len().max(1) as u64;
        rt.mem.alloc_at(code_va, len, PROT_READ | PROT_EXEC)?;
        rt.mem.write_bytes(code_va, &code_bytes)?;
        rt.cpu.x[0] = arg0;
        rt.call(code_va, 50_000)?;
        Ok(rt.cpu.x[0])
    })
}
