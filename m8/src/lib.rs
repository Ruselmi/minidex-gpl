// SPDX-License-Identifier: GPL-3.0-or-later
//! MiniDeX M8: Rust-dominated C++ hybrid ARM64 JIT + Hardware GPU runtime.

pub mod angle_gles;
pub mod apk_native;
pub mod arm64_jit;
pub mod elf64;
pub mod frame_pacer;
pub mod gpu_hw;
pub mod hle_thunks;
pub mod live_window;
pub mod memory;
pub mod syscall_bionic;

use crate::angle_gles::AngleGles;
use crate::apk_native::ApkNativeBundle;
use crate::arm64_jit::{Arm64Backend, Arm64CpuState, CraneliftArm64Jit, RunStats};
use crate::gpu_hw::{AngleProbe, HardwareGpu};
use crate::hle_thunks::HleRegistry;
use crate::memory::{GuestMemory, EXIT_SENTINEL_VA, PROT_READ, PROT_WRITE};
use crate::syscall_bionic::BionicSyscalls;
use anyhow::Result;

pub const DEFAULT_STACK_BASE: u64 = 0x0000_0000_7000_0000;
pub const DEFAULT_STACK_SIZE: u64 = 0x0010_0000; // 1 MiB

pub struct M8Runtime {
    pub cpu: Arm64CpuState,
    pub mem: GuestMemory,
    pub jit: CraneliftArm64Jit,
    pub syscalls: BionicSyscalls,
    pub hle: HleRegistry,
    pub gpu: Option<HardwareGpu>,
    pub angle_gles: Option<AngleGles>,
    pub angle: AngleProbe,
}

impl M8Runtime {
    pub fn new(with_gpu: Option<(u32, u32)>) -> Result<Self> {
        let mut mem = GuestMemory::new();
        mem.alloc_at(DEFAULT_STACK_BASE, DEFAULT_STACK_SIZE, PROT_READ | PROT_WRITE)?;

        let mut cpu = Arm64CpuState::default();
        cpu.sp = DEFAULT_STACK_BASE + DEFAULT_STACK_SIZE - 16;
        cpu.x[30] = EXIT_SENTINEL_VA;

        let jit = CraneliftArm64Jit::new()?;
        let gpu = match with_gpu {
            Some((w, h)) => Some(HardwareGpu::new(w, h)?),
            None => None,
        };
        let angle = AngleProbe::probe();

        Ok(Self {
            cpu,
            mem,
            jit,
            syscalls: BionicSyscalls::new(),
            hle: HleRegistry::new(),
            gpu,
            angle_gles: None,
            angle,
        })
    }

    pub fn new_with_angle(width: u32, height: u32) -> Result<Self> {
        let mut rt = Self::new(None)?;
        rt.angle_gles = Some(AngleGles::new(width, height)?);
        Ok(rt)
    }

    pub fn load_apk_bundle(&mut self, bundle: &ApkNativeBundle) {
        self.hle.load_assets(&bundle.assets);
    }

    pub fn call(&mut self, entry_va: u64, max_blocks: u64) -> Result<RunStats> {
        self.cpu.pc = entry_va;
        self.cpu.x[30] = EXIT_SENTINEL_VA;
        self.cpu.halted = 0;
        self.jit.run(
            &mut self.cpu,
            &mut self.mem,
            &mut self.syscalls,
            &mut self.hle,
            self.gpu.as_mut(),
            self.angle_gles.as_mut(),
            max_blocks,
        )
    }
}
