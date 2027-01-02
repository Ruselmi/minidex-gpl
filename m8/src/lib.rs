// SPDX-License-Identifier: GPL-3.0-or-later
//! MiniDeX M8: Rust-dominated C++ hybrid ARM64 JIT + Hardware GPU runtime.

pub mod android_shell;
pub mod angle_gles;
pub mod apk_native;
pub mod app_services;
pub mod app_store;
pub mod arm64_jit;
pub mod audio_host;
pub mod elf64;
pub mod frame_pacer;
pub mod game_runtime;
pub mod gpu_hw;
pub mod hle_thunks;
pub mod jni_bridge;
pub mod live_window;
pub mod media_codec;
pub mod memory;
pub mod native_activity;
pub mod net_http;
pub mod sqlite_store;
pub mod syscall_bionic;
pub mod ui_canvas;
pub mod vulkan_hw;

use crate::angle_gles::AngleGles;
use crate::apk_native::ApkNativeBundle;
#[cfg(not(feature = "dynarmic-ffi"))]
use crate::arm64_jit::CraneliftArm64Jit;
use crate::arm64_jit::{Arm64Backend, Arm64CpuState, RunStats};
use crate::elf64::Elf64Image;
use crate::gpu_hw::{AngleProbe, HardwareGpu};
use crate::hle_thunks::HleRegistry;
use crate::jni_bridge::{JAVA_VM_VA, JNI_ENV_VA};
use crate::memory::{GuestMemory, EXIT_SENTINEL_VA, PROT_READ, PROT_WRITE};
use crate::syscall_bionic::BionicSyscalls;
use anyhow::Result;

pub const DEFAULT_STACK_BASE: u64 = 0x0000_0000_7000_0000;
pub const DEFAULT_STACK_SIZE: u64 = 0x0010_0000; // 1 MiB
const NEXT_SO_BASE_START: u64 = 0x1000_0000;
const SO_BASE_STRIDE: u64 = 0x0100_0000; // 16 MiB per shared library

/// Snapshot of one loaded shared object's execution metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedObjectMetadata {
    pub name: String,
    pub base_va: u64,
    pub phdr_va: u64,
    pub phnum: u16,
    pub init_fns: Vec<u64>,
    pub fini_fns: Vec<u64>,
}

pub struct M8Runtime {
    pub cpu: Arm64CpuState,
    pub mem: GuestMemory,
    #[cfg(not(feature = "dynarmic-ffi"))]
    pub jit: CraneliftArm64Jit,
    #[cfg(feature = "dynarmic-ffi")]
    pub jit: crate::arm64_jit::dynarmic::DynarmicBackend,
    pub syscalls: BionicSyscalls,
    pub hle: HleRegistry,
    pub gpu: Option<HardwareGpu>,
    pub angle_gles: Option<AngleGles>,
    pub angle: AngleProbe,
    pub loaded_libs: Vec<(String, Elf64Image)>,
    next_so_base: u64,
    fini_ran: bool,
}

impl M8Runtime {
    pub fn new(with_gpu: Option<(u32, u32)>) -> Result<Self> {
        let mut mem = GuestMemory::new();
        mem.alloc_at(DEFAULT_STACK_BASE, DEFAULT_STACK_SIZE, PROT_READ | PROT_WRITE)?;

        let mut cpu = Arm64CpuState::default();
        cpu.sp = DEFAULT_STACK_BASE + DEFAULT_STACK_SIZE - 16;
        cpu.x[30] = EXIT_SENTINEL_VA;

        #[cfg(not(feature = "dynarmic-ffi"))]
        let jit = CraneliftArm64Jit::new()?;
        #[cfg(feature = "dynarmic-ffi")]
        let jit = crate::arm64_jit::dynarmic::DynarmicBackend::new()?;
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
            loaded_libs: Vec::new(),
            next_so_base: NEXT_SO_BASE_START,
            fini_ran: false,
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

    pub fn install_jni(&mut self) -> Result<()> {
        self.hle.jni.install(&mut self.mem)
    }

    /// Load an AArch64 ELF64 `.so` into sequential 16 MiB slots, resolve cross-`.so`
    /// symbols, run `DT_INIT` / `DT_INIT_ARRAY` constructors, and invoke
    /// `JNI_OnLoad(JAVA_VM_VA, NULL)` automatically when exported.
    pub fn load_arm64_so(&mut self, name: &str, bytes: &[u8]) -> Result<Elf64Image> {
        self.install_jni()?;
        if let Some((_, existing)) = self.loaded_libs.iter().find(|(n, _)| n == name) {
            return Ok(existing.clone());
        }
        let base_va = self.next_so_base;
        self.next_so_base = self.next_so_base.saturating_add(SO_BASE_STRIDE);
        let img = Elf64Image::load_with_exports(
            bytes,
            &mut self.mem,
            base_va,
            &self.hle.global_exports,
        )?;
        self.hle.register_exports(&img.exports);
        self.hle.register_loaded_module(
            &mut self.mem,
            name,
            img.base_va,
            img.phdr_va,
            img.phnum,
        );
        self.fini_ran = false;

        for &init_va in &img.init_fns {
            self.call(init_va, 100_000)?;
        }

        if let Some(&onload_va) = img.exports.get("JNI_OnLoad") {
            self.hle.jni.onload_calls += 1;
            self.cpu.x[0] = JAVA_VM_VA;
            self.cpu.x[1] = 0;
            self.call(onload_va, 100_000)?;
        }

        self.loaded_libs.push((name.to_string(), img.clone()));
        Ok(img)
    }

    /// Safe snapshot of loaded-object metadata without exposing mutable references.
    pub fn loaded_object_metadata(&self) -> Vec<LoadedObjectMetadata> {
        self.loaded_libs
            .iter()
            .map(|(name, img)| LoadedObjectMetadata {
                name: name.clone(),
                base_va: img.base_va,
                phdr_va: img.phdr_va,
                phnum: img.phnum,
                init_fns: img.init_fns.clone(),
                fini_fns: img.fini_fns.clone(),
            })
            .collect()
    }

    /// Run `DT_FINI_ARRAY` (reverse order) then `DT_FINI` for loaded objects in
    /// reverse load order. Runs at most once per load generation.
    pub fn run_loaded_fini(&mut self) -> Result<()> {
        if self.fini_ran {
            return Ok(());
        }
        let mut calls = Vec::new();
        for (_, img) in self.loaded_libs.iter().rev() {
            calls.extend(img.fini_fns.iter().copied());
        }
        self.fini_ran = true;
        for va in calls {
            if va != 0 {
                self.call(va, 100_000)?;
            }
        }
        Ok(())
    }

    /// Load assets and all `lib/arm64-v8a/*.so` libraries from an APK bundle,
    /// sorting libraries with fewer dependencies first.
    pub fn load_apk_libraries(&mut self, bundle: &ApkNativeBundle) -> Result<Vec<String>> {
        self.load_apk_bundle(bundle);
        let mut names: Vec<String> = bundle.arm64_libs.keys().cloned().collect();
        names.sort();
        let mut loaded = Vec::with_capacity(names.len());
        for name in names {
            if let Some(bytes) = bundle.arm64_libs.get(&name) {
                self.load_arm64_so(&name, bytes)?;
                loaded.push(name);
            }
        }
        Ok(loaded)
    }

    pub fn lookup_jni_native(
        &self,
        class_desc: &str,
        method: &str,
        proto: &str,
        candidates: &[String],
    ) -> Option<u64> {
        if let Some(va) = self.hle.jni.lookup_registered(class_desc, method, proto) {
            return Some(va);
        }
        for (_, img) in &self.loaded_libs {
            for cand in candidates {
                if let Some(&va) = img.exports.get(cand) {
                    return Some(va);
                }
            }
        }
        None
    }

    pub fn call_jni_native(
        &mut self,
        fn_va: u64,
        thiz_handle: u64,
        int_args: &[u64],
        float_args: &[f32],
    ) -> Result<u64> {
        self.install_jni()?;
        self.hle.jni.native_calls += 1;
        self.cpu.x[0] = JNI_ENV_VA;
        self.cpu.x[1] = thiz_handle;
        for (i, &val) in int_args.iter().take(6).enumerate() {
            self.cpu.x[2 + i] = val;
        }
        for (i, &f) in float_args.iter().take(8).enumerate() {
            self.cpu.v[i] = f.to_bits() as u128;
        }
        self.call(fn_va, 100_000)?;
        Ok(self.cpu.x[0])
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

pub mod webview2;
pub mod media_foundation;
pub mod ffmpeg_bridge;
pub mod tls_sqlite;
pub mod net_dns;
pub mod unwind;
pub mod thread_runtime;
pub mod camera_audio;
pub mod native_services;

pub mod media_codec_host;

pub mod vulkan_hw_ext;

pub mod app_install;
pub mod launcher;
pub mod ui_input_bridge;

pub mod gms_shim;
