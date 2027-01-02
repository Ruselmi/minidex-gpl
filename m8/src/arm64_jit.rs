// SPDX-License-Identifier: GPL-3.0-or-later
//! ARM64 execution backends:
//! - `CraneliftArm64Jit`: default pure-Rust JIT compiling AArch64 basic blocks
//!   to native host x86_64 machine code via Cranelift.
//! - `DynarmicBackend` (feature `dynarmic-ffi`): C++ hybrid bridge to Dynarmic.

use crate::angle_gles::AngleGles;
use crate::gpu_hw::HardwareGpu;
use crate::hle_thunks::HleRegistry;
use crate::memory::{GuestMemory, EXIT_SENTINEL_VA};
use crate::syscall_bionic::BionicSyscalls;
use anyhow::{bail, Result};
use cranelift_codegen::ir::condcodes::{FloatCC, IntCC};
use cranelift_codegen::ir::{types, AbiParam, InstBuilder, MemFlags};
use cranelift_codegen::settings::{self, Configurable};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};
use cranelift_jit::{JITBuilder, JITModule};
use cranelift_module::{Linkage, Module};
use std::collections::HashMap;
use std::mem;

// Trap return codes from compiled Cranelift blocks (encoded above valid 48-bit user VAs).
const TRAP_SVC: u64 = 0xDEAD_0001_0000_0000;
const TRAP_UNIMPL: u64 = 0xDEAD_0002_0000_0000;

/// Full architectural state shared between Rust and Cranelift-compiled native blocks.
#[repr(C)]
#[derive(Clone, Debug)]
pub struct Arm64CpuState {
    pub x: [u64; 31],
    pub sp: u64,
    pub pc: u64,
    pub nzcv: u32,
    pub halted: u32,
    pub tpidr_el0: u64,
    pub exit_code: i32,
    pub _pad: i32,
    pub v: [u128; 8],
    pub core_id: u64,
}

impl Default for Arm64CpuState {
    fn default() -> Self {
        Self {
            x: [0; 31],
            sp: 0,
            pc: 0,
            nzcv: 0,
            halted: 0,
            tpidr_el0: 0,
            exit_code: 0,
            _pad: 0,
            v: [0; 8],
            core_id: 0,
        }
    }
}

const OFF_X: i32 = 0;
const OFF_SP: i32 = 31 * 8;
const OFF_PC: i32 = OFF_SP + 8;
const OFF_NZCV: i32 = OFF_PC + 8;
const OFF_HALTED: i32 = OFF_NZCV + 4;
const OFF_TPIDR_EL0: i32 = std::mem::offset_of!(Arm64CpuState, tpidr_el0) as i32;
const OFF_V: i32 = std::mem::offset_of!(Arm64CpuState, v) as i32;
const OFF_CORE_ID: i32 = std::mem::offset_of!(Arm64CpuState, core_id) as i32;

pub fn active_backend_name() -> &'static str {
    if cfg!(feature = "dynarmic-ffi") {
        "dynarmic-cpp"
    } else {
        "cranelift-rust"
    }
}

type CompiledBlockFn = unsafe extern "C" fn(*mut Arm64CpuState, *mut GuestMemory) -> u64;

unsafe extern "C" fn host_mem_read_u64(mem: *mut GuestMemory, va: u64) -> u64 {
    (*mem).read_u64(va).unwrap_or(0)
}
unsafe extern "C" fn host_mem_read_u32(mem: *mut GuestMemory, va: u64) -> u64 {
    (*mem).read_u32(va).unwrap_or(0) as u64
}
unsafe extern "C" fn host_mem_read_u16(mem: *mut GuestMemory, va: u64) -> u64 {
    let mut b = [0u8; 2];
    if (*mem).read_bytes(va, &mut b).is_ok() {
        u16::from_le_bytes(b) as u64
    } else {
        0
    }
}
unsafe extern "C" fn host_mem_read_u8(mem: *mut GuestMemory, va: u64) -> u64 {
    (*mem).read_u8(va).unwrap_or(0) as u64
}
unsafe extern "C" fn host_mem_write_u64(mem: *mut GuestMemory, va: u64, val: u64) {
    let _ = (*mem).write_u64(va, val);
}
unsafe extern "C" fn host_mem_write_u32(mem: *mut GuestMemory, va: u64, val: u64) {
    let _ = (*mem).write_u32(va, val as u32);
}
unsafe extern "C" fn host_mem_write_u16(mem: *mut GuestMemory, va: u64, val: u64) {
    let _ = (*mem).write_bytes(va, &(val as u16).to_le_bytes());
}
unsafe extern "C" fn host_mem_write_u8(mem: *mut GuestMemory, va: u64, val: u64) {
    let _ = (*mem).write_u8(va, val as u8);
}
unsafe extern "C" fn host_mem_exclusive_load_u64(mem: *mut GuestMemory, va: u64, core: u64) -> u64 {
    (*mem).exclusive_load(core, va, 8).unwrap_or(0)
}
unsafe extern "C" fn host_mem_exclusive_load_u32(mem: *mut GuestMemory, va: u64, core: u64) -> u64 {
    (*mem).exclusive_load(core, va, 4).unwrap_or(0)
}
unsafe extern "C" fn host_mem_exclusive_store_u64(
    mem: *mut GuestMemory,
    va: u64,
    val: u64,
    core: u64,
) -> u64 {
    u64::from(!matches!((*mem).exclusive_store(core, va, val, 8), Ok(true)))
}
unsafe extern "C" fn host_mem_exclusive_store_u32(
    mem: *mut GuestMemory,
    va: u64,
    val: u64,
    core: u64,
) -> u64 {
    u64::from(!matches!((*mem).exclusive_store(core, va, val, 4), Ok(true)))
}
unsafe extern "C" fn host_mem_clrex(mem: *mut GuestMemory, core: u64) -> u64 {
    (*mem).clear_exclusive(core);
    0
}

#[derive(Debug, Clone)]
pub struct RunStats {
    pub blocks_executed: u64,
    pub blocks_compiled: usize,
    pub syscalls: u64,
    pub hle_calls: u64,
}

pub trait Arm64Backend {
    fn run(
        &mut self,
        cpu: &mut Arm64CpuState,
        mem: &mut GuestMemory,
        syscalls: &mut BionicSyscalls,
        hle: &mut HleRegistry,
        gpu: Option<&mut HardwareGpu>,
        angle: Option<&mut AngleGles>,
        max_blocks: u64,
    ) -> Result<RunStats>;
}

pub struct CraneliftArm64Jit {
    module: JITModule,
    block_cache: HashMap<u64, CompiledBlockFn>,
    compiled_count: usize,
}

impl CraneliftArm64Jit {
    pub fn new() -> Result<Self> {
        let mut flag_builder = settings::builder();
        flag_builder.set("use_colocated_libcalls", "false")?;
        flag_builder.set("is_pic", "false")?;
        flag_builder.set("opt_level", "speed")?;
        let isa_builder = cranelift_native::builder()
            .map_err(|e| anyhow::anyhow!("cranelift native ISA unavailable: {e}"))?;
        let isa = isa_builder.finish(settings::Flags::new(flag_builder))?;
        let mut builder = JITBuilder::with_isa(isa, cranelift_module::default_libcall_names());
        builder.symbol("host_mem_read_u64", host_mem_read_u64 as *const u8);
        builder.symbol("host_mem_read_u32", host_mem_read_u32 as *const u8);
        builder.symbol("host_mem_read_u16", host_mem_read_u16 as *const u8);
        builder.symbol("host_mem_read_u8", host_mem_read_u8 as *const u8);
        builder.symbol("host_mem_write_u64", host_mem_write_u64 as *const u8);
        builder.symbol("host_mem_write_u32", host_mem_write_u32 as *const u8);
        builder.symbol("host_mem_write_u16", host_mem_write_u16 as *const u8);
        builder.symbol("host_mem_write_u8", host_mem_write_u8 as *const u8);
        builder.symbol(
            "host_mem_exclusive_load_u64",
            host_mem_exclusive_load_u64 as *const u8,
        );
        builder.symbol(
            "host_mem_exclusive_load_u32",
            host_mem_exclusive_load_u32 as *const u8,
        );
        builder.symbol(
            "host_mem_exclusive_store_u64",
            host_mem_exclusive_store_u64 as *const u8,
        );
        builder.symbol(
            "host_mem_exclusive_store_u32",
            host_mem_exclusive_store_u32 as *const u8,
        );
        builder.symbol("host_mem_clrex", host_mem_clrex as *const u8);
        let module = JITModule::new(builder);
        Ok(Self {
            module,
            block_cache: HashMap::new(),
            compiled_count: 0,
        })
    }

    pub fn compiled_blocks(&self) -> usize {
        self.compiled_count
    }

    fn compile_block(&mut self, start_pc: u64, mem: &GuestMemory) -> Result<CompiledBlockFn> {
        let mut ctx = self.module.make_context();
        let ptr_ty = self.module.target_config().pointer_type();
        ctx.func.signature.params.push(AbiParam::new(ptr_ty)); // cpu: *mut Arm64CpuState
        ctx.func.signature.params.push(AbiParam::new(ptr_ty)); // mem: *mut GuestMemory
        ctx.func.signature.returns.push(AbiParam::new(types::I64)); // next_pc / trap

        let mut sig_r = self.module.make_signature();
        sig_r.params.push(AbiParam::new(ptr_ty));
        sig_r.params.push(AbiParam::new(types::I64));
        sig_r.returns.push(AbiParam::new(types::I64));
        let fn_read64 = self
            .module
            .declare_function("host_mem_read_u64", Linkage::Import, &sig_r)?;
        let fn_read32 = self
            .module
            .declare_function("host_mem_read_u32", Linkage::Import, &sig_r)?;
        let fn_read16 = self
            .module
            .declare_function("host_mem_read_u16", Linkage::Import, &sig_r)?;
        let fn_read8 = self
            .module
            .declare_function("host_mem_read_u8", Linkage::Import, &sig_r)?;

        let mut sig_w = self.module.make_signature();
        sig_w.params.push(AbiParam::new(ptr_ty));
        sig_w.params.push(AbiParam::new(types::I64));
        sig_w.params.push(AbiParam::new(types::I64));
        let fn_write64 = self
            .module
            .declare_function("host_mem_write_u64", Linkage::Import, &sig_w)?;
        let fn_write32 = self
            .module
            .declare_function("host_mem_write_u32", Linkage::Import, &sig_w)?;
        let fn_write16 = self
            .module
            .declare_function("host_mem_write_u16", Linkage::Import, &sig_w)?;
        let fn_write8 = self
            .module
            .declare_function("host_mem_write_u8", Linkage::Import, &sig_w)?;

        let r64_ref = self.module.declare_func_in_func(fn_read64, &mut ctx.func);
        let r32_ref = self.module.declare_func_in_func(fn_read32, &mut ctx.func);
        let r16_ref = self.module.declare_func_in_func(fn_read16, &mut ctx.func);
        let r8_ref = self.module.declare_func_in_func(fn_read8, &mut ctx.func);
        let w64_ref = self.module.declare_func_in_func(fn_write64, &mut ctx.func);
        let w32_ref = self.module.declare_func_in_func(fn_write32, &mut ctx.func);
        let w16_ref = self.module.declare_func_in_func(fn_write16, &mut ctx.func);
        let w8_ref = self.module.declare_func_in_func(fn_write8, &mut ctx.func);

        let mut sig_xr = self.module.make_signature();
        sig_xr.params.push(AbiParam::new(ptr_ty));
        sig_xr.params.push(AbiParam::new(types::I64));
        sig_xr.params.push(AbiParam::new(types::I64));
        sig_xr.returns.push(AbiParam::new(types::I64));
        let fn_xr64 = self
            .module
            .declare_function("host_mem_exclusive_load_u64", Linkage::Import, &sig_xr)?;
        let fn_xr32 = self
            .module
            .declare_function("host_mem_exclusive_load_u32", Linkage::Import, &sig_xr)?;
        let xr64_ref = self.module.declare_func_in_func(fn_xr64, &mut ctx.func);
        let xr32_ref = self.module.declare_func_in_func(fn_xr32, &mut ctx.func);

        let mut sig_xw = self.module.make_signature();
        sig_xw.params.push(AbiParam::new(ptr_ty));
        sig_xw.params.push(AbiParam::new(types::I64));
        sig_xw.params.push(AbiParam::new(types::I64));
        sig_xw.params.push(AbiParam::new(types::I64));
        sig_xw.returns.push(AbiParam::new(types::I64));
        let fn_xw64 = self
            .module
            .declare_function("host_mem_exclusive_store_u64", Linkage::Import, &sig_xw)?;
        let fn_xw32 = self
            .module
            .declare_function("host_mem_exclusive_store_u32", Linkage::Import, &sig_xw)?;
        let xw64_ref = self.module.declare_func_in_func(fn_xw64, &mut ctx.func);
        let xw32_ref = self.module.declare_func_in_func(fn_xw32, &mut ctx.func);

        let mut sig_cx = self.module.make_signature();
        sig_cx.params.push(AbiParam::new(ptr_ty));
        sig_cx.params.push(AbiParam::new(types::I64));
        sig_cx.returns.push(AbiParam::new(types::I64));
        let fn_cx = self
            .module
            .declare_function("host_mem_clrex", Linkage::Import, &sig_cx)?;
        let cx_ref = self.module.declare_func_in_func(fn_cx, &mut ctx.func);

        let mut fb_ctx = FunctionBuilderContext::new();
        {
            let mut b = FunctionBuilder::new(&mut ctx.func, &mut fb_ctx);
            let entry = b.create_block();
            b.append_block_params_for_function_params(entry);
            b.switch_to_block(entry);
            b.seal_block(entry);

            let cpu_ptr = b.block_params(entry)[0];
            let mem_ptr = b.block_params(entry)[1];

            let mut cur_pc = start_pc;
            let mut terminated = false;

            for _ in 0..64 {
                let insn = match mem.read_u32(cur_pc) {
                    Ok(v) => v,
                    Err(_) => {
                        let v = b.ins().iconst(types::I64, (TRAP_UNIMPL | (cur_pc & 0xFFFF_FFFF)) as i64);
                        b.ins().return_(&[v]);
                        terminated = true;
                        break;
                    }
                };
                let next_pc = cur_pc + 4;

                // NOP (0xD503201F)
                if insn == 0xD503_201F {
                    cur_pc = next_pc;
                    continue;
                }

                // CLREX CRm (0xD503_305F | CRm << 8)
                if (insn & 0xFFFF_F0FF) == 0xD503_305F {
                    let core = b
                        .ins()
                        .load(types::I64, MemFlags::trusted(), cpu_ptr, OFF_CORE_ID);
                    b.ins().call(cx_ref, &[mem_ptr, core]);
                    cur_pc = next_pc;
                    continue;
                }

                // Memory barriers: DMB / DSB / ISB (0xD503_301F | (CRm << 8) | (op2 << 5))
                if (insn & 0xFFFF_F01F) == 0xD503_301F {
                    cur_pc = next_pc;
                    continue;
                }

                // Exclusive Load: LDXR / LDAXR (32/64-bit) — records a reservation
                if (insn & 0xBFDF_7C00) == 0x885F_7C00 {
                    let is_64 = ((insn >> 30) & 1) != 0;
                    let rn = ((insn >> 5) & 31) as usize;
                    let rt = (insn & 31) as usize;
                    let base = if rn == 31 {
                        b.ins().load(types::I64, MemFlags::trusted(), cpu_ptr, OFF_SP)
                    } else {
                        load_reg(&mut b, cpu_ptr, rn, true)
                    };
                    let core = b
                        .ins()
                        .load(types::I64, MemFlags::trusted(), cpu_ptr, OFF_CORE_ID);
                    let f = if is_64 { xr64_ref } else { xr32_ref };
                    let call = b.ins().call(f, &[mem_ptr, base, core]);
                    let val = b.inst_results(call)[0];
                    store_reg(&mut b, cpu_ptr, rt, val, is_64);
                    cur_pc = next_pc;
                    continue;
                }

                // Exclusive Store: STXR / STLXR (32/64-bit) — succeeds only with
                // a matching reservation and unchanged memory; clears reservation.
                if (insn & 0xBFE0_7C00) == 0x8800_7C00 {
                    let is_64 = ((insn >> 30) & 1) != 0;
                    let rs = ((insn >> 16) & 31) as usize;
                    let rn = ((insn >> 5) & 31) as usize;
                    let rt = (insn & 31) as usize;
                    let base = if rn == 31 {
                        b.ins().load(types::I64, MemFlags::trusted(), cpu_ptr, OFF_SP)
                    } else {
                        load_reg(&mut b, cpu_ptr, rn, true)
                    };
                    let val = load_reg(&mut b, cpu_ptr, rt, is_64);
                    let core = b
                        .ins()
                        .load(types::I64, MemFlags::trusted(), cpu_ptr, OFF_CORE_ID);
                    let f = if is_64 { xw64_ref } else { xw32_ref };
                    let call = b.ins().call(f, &[mem_ptr, base, val, core]);
                    let status = b.inst_results(call)[0];
                    store_reg(&mut b, cpu_ptr, rs, status, false);
                    cur_pc = next_pc;
                    continue;
                }

                // LSE Compare-and-Swap: CAS / CASA / CASL / CASAL (32/64-bit)
                if (insn & 0xBFA0_7C00) == 0x88A0_7C00 {
                    let is_64 = ((insn >> 30) & 1) != 0;
                    let rs = ((insn >> 16) & 31) as usize;
                    let rn = ((insn >> 5) & 31) as usize;
                    let rt = (insn & 31) as usize;
                    let base = if rn == 31 {
                        b.ins().load(types::I64, MemFlags::trusted(), cpu_ptr, OFF_SP)
                    } else {
                        load_reg(&mut b, cpu_ptr, rn, true)
                    };
                    let rf = if is_64 { r64_ref } else { r32_ref };
                    let wf = if is_64 { w64_ref } else { w32_ref };
                    let call = b.ins().call(rf, &[mem_ptr, base]);
                    let old = b.inst_results(call)[0];
                    let cmp = load_reg(&mut b, cpu_ptr, rs, is_64);
                    let new_val = load_reg(&mut b, cpu_ptr, rt, is_64);
                    let eq = b.ins().icmp(IntCC::Equal, old, cmp);
                    let to_write = b.ins().select(eq, new_val, old);
                    b.ins().call(wf, &[mem_ptr, base, to_write]);
                    store_reg(&mut b, cpu_ptr, rs, old, is_64);
                    cur_pc = next_pc;
                    continue;
                }

                // LSE Atomic LDADD (o3=0, opc=0) & SWP (o3=1, opc=0) (32/64-bit)
                if (insn & 0xBF20_0C00) == 0xB820_0000 {
                    let o3 = (insn >> 15) & 1;
                    let opc = (insn >> 12) & 0x7;
                    if opc == 0 {
                        let is_64 = ((insn >> 30) & 1) != 0;
                        let rs = ((insn >> 16) & 31) as usize;
                        let rn = ((insn >> 5) & 31) as usize;
                        let rt = (insn & 31) as usize;
                        let base = if rn == 31 {
                            b.ins().load(types::I64, MemFlags::trusted(), cpu_ptr, OFF_SP)
                        } else {
                            load_reg(&mut b, cpu_ptr, rn, true)
                        };
                        let rf = if is_64 { r64_ref } else { r32_ref };
                        let wf = if is_64 { w64_ref } else { w32_ref };
                        let call = b.ins().call(rf, &[mem_ptr, base]);
                        let old = b.inst_results(call)[0];
                        let src = load_reg(&mut b, cpu_ptr, rs, is_64);
                        let new_val = if o3 == 1 {
                            src // SWP
                        } else {
                            let sum = b.ins().iadd(old, src); // LDADD
                            if is_64 { sum } else { b.ins().band_imm(sum, 0xFFFF_FFFF) }
                        };
                        b.ins().call(wf, &[mem_ptr, base, new_val]);
                        store_reg(&mut b, cpu_ptr, rt, old, is_64);
                        cur_pc = next_pc;
                        continue;
                    }
                }

                // SVC #imm16 (0xD4000001 | (imm << 5))
                if (insn & 0xFFE0_001F) == 0xD400_0001 {
                    let npc = b.ins().iconst(types::I64, next_pc as i64);
                    b.ins().store(MemFlags::trusted(), npc, cpu_ptr, OFF_PC);
                    let trap = b.ins().iconst(types::I64, TRAP_SVC as i64);
                    b.ins().return_(&[trap]);
                    terminated = true;
                    break;
                }

                // RET {Xn} (0xD65F0000 | (rn << 5))
                if (insn & 0xFFFF_FC1F) == 0xD65F_0000 {
                    let rn = ((insn >> 5) & 31) as usize;
                    let target = load_reg(&mut b, cpu_ptr, rn, true);
                    b.ins().store(MemFlags::trusted(), target, cpu_ptr, OFF_PC);
                    b.ins().return_(&[target]);
                    terminated = true;
                    break;
                }

                // BR Xn (0xD61F0000 | (rn << 5))
                if (insn & 0xFFFF_FC1F) == 0xD61F_0000 {
                    let rn = ((insn >> 5) & 31) as usize;
                    let target = load_reg(&mut b, cpu_ptr, rn, true);
                    b.ins().store(MemFlags::trusted(), target, cpu_ptr, OFF_PC);
                    b.ins().return_(&[target]);
                    terminated = true;
                    break;
                }

                // BLR Xn (0xD63F0000 | (rn << 5))
                if (insn & 0xFFFF_FC1F) == 0xD63F_0000 {
                    let rn = ((insn >> 5) & 31) as usize;
                    let target = load_reg(&mut b, cpu_ptr, rn, true);
                    let lr = b.ins().iconst(types::I64, next_pc as i64);
                    store_reg(&mut b, cpu_ptr, 30, lr, true);
                    b.ins().store(MemFlags::trusted(), target, cpu_ptr, OFF_PC);
                    b.ins().return_(&[target]);
                    terminated = true;
                    break;
                }

                // B / BL imm26
                if (insn & 0x7C00_0000) == 0x1400_0000 {
                    let is_bl = (insn & 0x8000_0000) != 0;
                    let imm26 = sign_extend((insn & 0x03FF_FFFF) as i64, 26) << 2;
                    let target = (cur_pc as i64).wrapping_add(imm26) as u64;
                    if is_bl {
                        let lr = b.ins().iconst(types::I64, next_pc as i64);
                        store_reg(&mut b, cpu_ptr, 30, lr, true);
                    }
                    let tv = b.ins().iconst(types::I64, target as i64);
                    b.ins().store(MemFlags::trusted(), tv, cpu_ptr, OFF_PC);
                    b.ins().return_(&[tv]);
                    terminated = true;
                    break;
                }

                // B.cond imm19
                if (insn & 0xFF00_0010) == 0x5400_0000 {
                    let cond = (insn & 0xF) as u8;
                    let imm19 = sign_extend(((insn >> 5) & 0x7_FFFF) as i64, 19) << 2;
                    let taken_pc = (cur_pc as i64).wrapping_add(imm19) as u64;
                    let nzcv = b.ins().load(types::I32, MemFlags::trusted(), cpu_ptr, OFF_NZCV);
                    let pred = eval_cond(&mut b, nzcv, cond);
                    let t_val = b.ins().iconst(types::I64, taken_pc as i64);
                    let f_val = b.ins().iconst(types::I64, next_pc as i64);
                    let chosen = b.ins().select(pred, t_val, f_val);
                    b.ins().store(MemFlags::trusted(), chosen, cpu_ptr, OFF_PC);
                    b.ins().return_(&[chosen]);
                    terminated = true;
                    break;
                }

                // TBZ / TBNZ (0x3600_0000 / 0x3700_0000 / 0xB600_0000 / 0xB700_0000)
                if (insn & 0x7E00_0000) == 0x3600_0000 {
                    let b5 = (insn >> 31) & 1;
                    let is_nz = ((insn >> 24) & 1) != 0;
                    let b40 = (insn >> 19) & 0x1F;
                    let bit = (b5 << 5) | b40;
                    let imm14 = sign_extend(((insn >> 5) & 0x3FFF) as i64, 14) << 2;
                    let rt = (insn & 31) as usize;
                    let taken_pc = (cur_pc as i64).wrapping_add(imm14) as u64;
                    let val = load_reg(&mut b, cpu_ptr, rt, b5 != 0);
                    let shifted = b.ins().ushr_imm(val, bit as i64);
                    let bit_val = b.ins().band_imm(shifted, 1);
                    let cc = if is_nz { IntCC::NotEqual } else { IntCC::Equal };
                    let pred = b.ins().icmp_imm(cc, bit_val, 0);
                    let t_val = b.ins().iconst(types::I64, taken_pc as i64);
                    let f_val = b.ins().iconst(types::I64, next_pc as i64);
                    let chosen = b.ins().select(pred, t_val, f_val);
                    b.ins().store(MemFlags::trusted(), chosen, cpu_ptr, OFF_PC);
                    b.ins().return_(&[chosen]);
                    terminated = true;
                    break;
                }

                // MRS Xt, TPIDR_EL0 (0xD53B_D040 | rt)
                if (insn & 0xFFFF_FFE0) == 0xD53B_D040 {
                    let rt = (insn & 31) as usize;
                    let val = b.ins().load(types::I64, MemFlags::trusted(), cpu_ptr, OFF_TPIDR_EL0);
                    store_reg(&mut b, cpu_ptr, rt, val, true);
                    cur_pc = next_pc;
                    continue;
                }

                // MSR TPIDR_EL0, Xt (0xD51B_D040 | rt)
                if (insn & 0xFFFF_FFE0) == 0xD51B_D040 {
                    let rt = (insn & 31) as usize;
                    let val = load_reg(&mut b, cpu_ptr, rt, true);
                    b.ins().store(MemFlags::trusted(), val, cpu_ptr, OFF_TPIDR_EL0);
                    cur_pc = next_pc;
                    continue;
                }

                // CBZ / CBNZ (32/64)
                if (insn & 0x7E00_0000) == 0x3400_0000 {
                    let is_64 = (insn >> 31) != 0;
                    let is_nz = ((insn >> 24) & 1) != 0;
                    let imm19 = sign_extend(((insn >> 5) & 0x7_FFFF) as i64, 19) << 2;
                    let rt = (insn & 31) as usize;
                    let taken_pc = (cur_pc as i64).wrapping_add(imm19) as u64;
                    let val = load_reg(&mut b, cpu_ptr, rt, is_64);
                    let zero = b.ins().iconst(types::I64, 0);
                    let cc = if is_nz { IntCC::NotEqual } else { IntCC::Equal };
                    let pred = b.ins().icmp(cc, val, zero);
                    let t_val = b.ins().iconst(types::I64, taken_pc as i64);
                    let f_val = b.ins().iconst(types::I64, next_pc as i64);
                    let chosen = b.ins().select(pred, t_val, f_val);
                    b.ins().store(MemFlags::trusted(), chosen, cpu_ptr, OFF_PC);
                    b.ins().return_(&[chosen]);
                    terminated = true;
                    break;
                }

                // MOVZ / MOVN / MOVK (32/64)
                if (insn & 0x1F80_0000) == 0x1280_0000 {
                    let is_64 = (insn >> 31) != 0;
                    let opc = (insn >> 29) & 3;
                    let hw = ((insn >> 21) & 3) as u32;
                    let imm16 = ((insn >> 5) & 0xFFFF) as u64;
                    let rd = (insn & 31) as usize;
                    let shift = hw * 16;
                    let shifted = imm16 << shift;
                    let res = match opc {
                        0 => {
                            // MOVN
                            let raw = !shifted;
                            let masked = if is_64 { raw } else { raw & 0xFFFF_FFFF };
                            b.ins().iconst(types::I64, masked as i64)
                        }
                        2 => {
                            // MOVZ
                            let masked = if is_64 { shifted } else { shifted & 0xFFFF_FFFF };
                            b.ins().iconst(types::I64, masked as i64)
                        }
                        3 => {
                            // MOVK
                            let prev = load_reg(&mut b, cpu_ptr, rd, is_64);
                            let clear_mask = !(0xFFFFu64 << shift);
                            let cm = b.ins().iconst(types::I64, clear_mask as i64);
                            let cleared = b.ins().band(prev, cm);
                            let ins_val = b.ins().iconst(types::I64, shifted as i64);
                            b.ins().bor(cleared, ins_val)
                        }
                        _ => {
                            let trap = b.ins().iconst(types::I64, (TRAP_UNIMPL | (insn as u64)) as i64);
                            b.ins().return_(&[trap]);
                            terminated = true;
                            break;
                        }
                    };
                    store_reg(&mut b, cpu_ptr, rd, res, is_64);
                    cur_pc = next_pc;
                    continue;
                }

                // ADD/ADDS/SUB/SUBS (immediate)
                if (insn & 0x1F00_0000) == 0x1100_0000 {
                    let is_64 = (insn >> 31) != 0;
                    let is_sub = ((insn >> 30) & 1) != 0;
                    let set_flags = ((insn >> 29) & 1) != 0;
                    let sh = ((insn >> 22) & 1) != 0;
                    let imm12 = ((insn >> 10) & 0xFFF) as u64;
                    let imm = if sh { imm12 << 12 } else { imm12 };
                    let rn = ((insn >> 5) & 31) as usize;
                    let rd = (insn & 31) as usize;
                    let lhs = if rn == 31 {
                        b.ins().load(types::I64, MemFlags::trusted(), cpu_ptr, OFF_SP)
                    } else {
                        load_reg(&mut b, cpu_ptr, rn, is_64)
                    };
                    let rhs = b.ins().iconst(types::I64, imm as i64);
                    let res = emit_add_sub(&mut b, cpu_ptr, lhs, rhs, is_sub, set_flags, is_64);
                    if !set_flags && rd == 31 {
                        b.ins().store(MemFlags::trusted(), res, cpu_ptr, OFF_SP);
                    } else if rd != 31 {
                        store_reg(&mut b, cpu_ptr, rd, res, is_64);
                    }
                    cur_pc = next_pc;
                    continue;
                }

                // ADD/ADDS/SUB/SUBS (shifted register, LSL/LSR/ASR)
                if (insn & 0x1F20_0000) == 0x0B00_0000 {
                    let is_64 = (insn >> 31) != 0;
                    let is_sub = ((insn >> 30) & 1) != 0;
                    let set_flags = ((insn >> 29) & 1) != 0;
                    let shift_type = (insn >> 22) & 3;
                    let rm = ((insn >> 16) & 31) as usize;
                    let imm6 = ((insn >> 10) & 0x3F) as i64;
                    let rn = ((insn >> 5) & 31) as usize;
                    let rd = (insn & 31) as usize;
                    let lhs = load_reg(&mut b, cpu_ptr, rn, is_64);
                    let mut rhs = load_reg(&mut b, cpu_ptr, rm, is_64);
                    if imm6 != 0 {
                        let shv = b.ins().iconst(types::I64, imm6);
                        rhs = match shift_type {
                            0 => b.ins().ishl(rhs, shv),
                            1 => b.ins().ushr(rhs, shv),
                            2 => b.ins().sshr(rhs, shv),
                            _ => rhs,
                        };
                    }
                    let res = emit_add_sub(&mut b, cpu_ptr, lhs, rhs, is_sub, set_flags, is_64);
                    store_reg(&mut b, cpu_ptr, rd, res, is_64);
                    cur_pc = next_pc;
                    continue;
                }

                // Logical (immediate): AND/ORR/EOR/ANDS (covers TST)
                if (insn & 0x1F80_0000) == 0x1200_0000 {
                    let is_64 = (insn >> 31) != 0;
                    let opc = (insn >> 29) & 3;
                    let n = (insn >> 22) & 1;
                    let immr = (insn >> 16) & 0x3F;
                    let imms = (insn >> 10) & 0x3F;
                    let rn = ((insn >> 5) & 31) as usize;
                    let rd = (insn & 31) as usize;
                    match decode_bitmask_imm(n, imms, immr, is_64) {
                        Some(imm) => {
                            let lhs = load_reg(&mut b, cpu_ptr, rn, is_64);
                            let c = b.ins().iconst(types::I64, imm as i64);
                            let res = match opc {
                                0 | 3 => b.ins().band(lhs, c),
                                1 => b.ins().bor(lhs, c),
                                _ => b.ins().bxor(lhs, c),
                            };
                            if opc == 3 {
                                emit_nz_only_flags(&mut b, cpu_ptr, res, is_64);
                            }
                            store_reg(&mut b, cpu_ptr, rd, res, is_64);
                            cur_pc = next_pc;
                            continue;
                        }
                        None => {
                            let npc = b.ins().iconst(types::I64, cur_pc as i64);
                            b.ins().store(MemFlags::trusted(), npc, cpu_ptr, OFF_PC);
                            let trap =
                                b.ins().iconst(types::I64, (TRAP_UNIMPL | (insn as u64)) as i64);
                            b.ins().return_(&[trap]);
                            terminated = true;
                            break;
                        }
                    }
                }

                // Logical (shifted register): AND/BIC/ORR/ORN/EOR/EON/ANDS/BICS (covers MOV, MVN)
                if (insn & 0x1F00_0000) == 0x0A00_0000 {
                    let is_64 = (insn >> 31) != 0;
                    let opc = (insn >> 29) & 3;
                    let shift_type = (insn >> 22) & 3;
                    let invert = ((insn >> 21) & 1) != 0;
                    let rm = ((insn >> 16) & 31) as usize;
                    let imm6 = ((insn >> 10) & 0x3F) as i64;
                    let rn = ((insn >> 5) & 31) as usize;
                    let rd = (insn & 31) as usize;
                    let lhs = load_reg(&mut b, cpu_ptr, rn, is_64);
                    let mut rhs = load_reg(&mut b, cpu_ptr, rm, is_64);
                    rhs = emit_shift_value(&mut b, rhs, shift_type, imm6, is_64);
                    if invert {
                        let mask = if is_64 { !0u64 } else { 0xFFFF_FFFFu64 };
                        let m = b.ins().iconst(types::I64, mask as i64);
                        rhs = b.ins().bxor(rhs, m);
                    }
                    let res = match opc {
                        0 | 3 => b.ins().band(lhs, rhs),
                        1 => b.ins().bor(lhs, rhs),
                        _ => b.ins().bxor(lhs, rhs),
                    };
                    if opc == 3 {
                        emit_nz_only_flags(&mut b, cpu_ptr, res, is_64);
                    }
                    store_reg(&mut b, cpu_ptr, rd, res, is_64);
                    cur_pc = next_pc;
                    continue;
                }

                // MADD / MUL (0x1B00_0000)
                if (insn & 0x1FE0_0000) == 0x1B00_0000 && ((insn >> 15) & 1) == 0 {
                    let is_64 = (insn >> 31) != 0;
                    let rm = ((insn >> 16) & 31) as usize;
                    let ra = ((insn >> 10) & 31) as usize;
                    let rn = ((insn >> 5) & 31) as usize;
                    let rd = (insn & 31) as usize;
                    let vn = load_reg(&mut b, cpu_ptr, rn, is_64);
                    let vm = load_reg(&mut b, cpu_ptr, rm, is_64);
                    let va = load_reg(&mut b, cpu_ptr, ra, is_64);
                    let prod = b.ins().imul(vn, vm);
                    let res = b.ins().iadd(va, prod);
                    store_reg(&mut b, cpu_ptr, rd, res, is_64);
                    cur_pc = next_pc;
                    continue;
                }

                // ADR / ADRP
                if (insn & 0x1F00_0000) == 0x1000_0000 {
                    let is_adrp = (insn >> 31) != 0;
                    let immlo = ((insn >> 29) & 3) as i64;
                    let immhi = ((insn >> 5) & 0x7_FFFF) as i64;
                    let imm = sign_extend((immhi << 2) | immlo, 21);
                    let rd = (insn & 31) as usize;
                    let val = if is_adrp {
                        ((cur_pc & !0xFFF) as i64).wrapping_add(imm << 12) as u64
                    } else {
                        (cur_pc as i64).wrapping_add(imm) as u64
                    };
                    let v = b.ins().iconst(types::I64, val as i64);
                    store_reg(&mut b, cpu_ptr, rd, v, true);
                    cur_pc = next_pc;
                    continue;
                }

                // LDR/STR (unsigned offset: byte=0, half=1, word=2, xword=3)
                // opc: 0=STR, 1=LDR(unsigned), 2=LDR(signed->X), 3=LDR(signed->W)
                if (insn & 0x3F00_0000) == 0x3900_0000 {
                    let size = (insn >> 30) & 3;
                    let opc = (insn >> 22) & 3;
                    let imm12 = ((insn >> 10) & 0xFFF) as i64;
                    let rn = ((insn >> 5) & 31) as usize;
                    let rt = (insn & 31) as usize;
                    let scale = 1i64 << size;
                    let base = if rn == 31 {
                        b.ins().load(types::I64, MemFlags::trusted(), cpu_ptr, OFF_SP)
                    } else {
                        load_reg(&mut b, cpu_ptr, rn, true)
                    };
                    let off = b.ins().iconst(types::I64, imm12 * scale);
                    let addr = b.ins().iadd(base, off);
                    emit_ldr_str_opc(
                        &mut b, cpu_ptr, mem_ptr, addr, size, opc, rt,
                        r8_ref, r16_ref, r32_ref, r64_ref,
                        w8_ref, w16_ref, w32_ref, w64_ref,
                    );
                    cur_pc = next_pc;
                    continue;
                }

                // LDUR/STUR (unscaled 9-bit) and single LDR/STR pre-index / post-index
                if (insn & 0x3F20_0000) == 0x3800_0000 {
                    let idx_mode = (insn >> 10) & 3; // 0=unscaled, 1=post, 3=pre
                    if idx_mode == 0 || idx_mode == 1 || idx_mode == 3 {
                        let size = (insn >> 30) & 3;
                        let opc = (insn >> 22) & 3;
                        let imm9 = sign_extend(((insn >> 12) & 0x1FF) as i64, 9);
                        let rn = ((insn >> 5) & 31) as usize;
                        let rt = (insn & 31) as usize;
                        let base = if rn == 31 {
                            b.ins().load(types::I64, MemFlags::trusted(), cpu_ptr, OFF_SP)
                        } else {
                            load_reg(&mut b, cpu_ptr, rn, true)
                        };
                        let off = b.ins().iconst(types::I64, imm9);
                        let wb_addr = b.ins().iadd(base, off);
                        let addr = if idx_mode == 1 { base } else { wb_addr };
                        emit_ldr_str_opc(
                            &mut b, cpu_ptr, mem_ptr, addr, size, opc, rt,
                            r8_ref, r16_ref, r32_ref, r64_ref,
                            w8_ref, w16_ref, w32_ref, w64_ref,
                        );
                        if idx_mode == 1 || idx_mode == 3 {
                            if rn == 31 {
                                b.ins().store(MemFlags::trusted(), wb_addr, cpu_ptr, OFF_SP);
                            } else {
                                store_reg(&mut b, cpu_ptr, rn, wb_addr, true);
                            }
                        }
                        cur_pc = next_pc;
                        continue;
                    }
                }

                // LDR/STR (register offset)
                if (insn & 0x3F20_0C00) == 0x3820_0800 {
                    let size = (insn >> 30) & 3;
                    let opc = (insn >> 22) & 3;
                    let rm = ((insn >> 16) & 31) as usize;
                    let option = (insn >> 13) & 7;
                    let s_bit = ((insn >> 12) & 1) != 0;
                    let rn = ((insn >> 5) & 31) as usize;
                    let rt = (insn & 31) as usize;
                    let base = if rn == 31 {
                        b.ins().load(types::I64, MemFlags::trusted(), cpu_ptr, OFF_SP)
                    } else {
                        load_reg(&mut b, cpu_ptr, rn, true)
                    };
                    let raw_m = load_reg(&mut b, cpu_ptr, rm, true);
                    let ext_m = match option {
                        2 => b.ins().band_imm(raw_m, 0xFFFF_FFFF), // UXTW
                        6 => {
                            let m32 = b.ins().ireduce(types::I32, raw_m);
                            b.ins().sextend(types::I64, m32) // SXTW
                        }
                        _ => raw_m, // LSL / SXTX
                    };
                    let idx = if s_bit && size != 0 {
                        b.ins().ishl_imm(ext_m, size as i64)
                    } else {
                        ext_m
                    };
                    let addr = b.ins().iadd(base, idx);
                    emit_ldr_str_opc(
                        &mut b, cpu_ptr, mem_ptr, addr, size, opc, rt,
                        r8_ref, r16_ref, r32_ref, r64_ref,
                        w8_ref, w16_ref, w32_ref, w64_ref,
                    );
                    cur_pc = next_pc;
                    continue;
                }

                // LDR/STR SIMD/FP unsigned offset (B/H/S/D/Q)
                if (insn & 0x3F00_0000) == 0x3D00_0000 {
                    let size = (insn >> 30) & 3;
                    let opc = (insn >> 22) & 3;
                    let is_q = size == 0 && (opc == 2 || opc == 3);
                    let is_scalar = (size >= 1) && (opc == 0 || opc == 1);
                    if is_q || is_scalar {
                        let imm12 = ((insn >> 10) & 0xFFF) as i64;
                        let rn = ((insn >> 5) & 31) as usize;
                        let rt = ((insn & 31) & 7) as usize;
                        let scale = if is_q { 16 } else { 1i64 << size };
                        let base = if rn == 31 {
                            b.ins().load(types::I64, MemFlags::trusted(), cpu_ptr, OFF_SP)
                        } else {
                            load_reg(&mut b, cpu_ptr, rn, true)
                        };
                        let off = b.ins().iconst(types::I64, imm12 * scale);
                        let addr = b.ins().iadd(base, off);
                        emit_simd_ldr_str(
                            &mut b, cpu_ptr, mem_ptr, addr, size, opc, rt, r8_ref, r16_ref, r32_ref,
                            r64_ref, w8_ref, w16_ref, w32_ref, w64_ref,
                        );
                        cur_pc = next_pc;
                        continue;
                    }
                }

                // LDR/STR SIMD/FP unscaled (LDUR/STUR) and pre/post-index
                if (insn & 0x3F00_0000) == 0x3C00_0000 {
                    let idx_mode = (insn >> 10) & 3;
                    if idx_mode == 0 || idx_mode == 1 || idx_mode == 3 {
                        let size = (insn >> 30) & 3;
                        let opc = (insn >> 22) & 3;
                        let is_q = size == 0 && (opc == 2 || opc == 3);
                        let is_scalar = (size >= 1) && (opc == 0 || opc == 1);
                        if is_q || is_scalar {
                            let imm9 = sign_extend(((insn >> 12) & 0x1FF) as i64, 9);
                            let rn = ((insn >> 5) & 31) as usize;
                            let rt = ((insn & 31) & 7) as usize;
                            let base = if rn == 31 {
                                b.ins().load(types::I64, MemFlags::trusted(), cpu_ptr, OFF_SP)
                            } else {
                                load_reg(&mut b, cpu_ptr, rn, true)
                            };
                            let off = b.ins().iconst(types::I64, imm9);
                            let wb_addr = b.ins().iadd(base, off);
                            let addr = if idx_mode == 1 { base } else { wb_addr };
                            emit_simd_ldr_str(
                                &mut b, cpu_ptr, mem_ptr, addr, size, opc, rt, r8_ref, r16_ref,
                                r32_ref, r64_ref, w8_ref, w16_ref, w32_ref, w64_ref,
                            );
                            if idx_mode == 1 || idx_mode == 3 {
                                if rn == 31 {
                                    b.ins().store(MemFlags::trusted(), wb_addr, cpu_ptr, OFF_SP);
                                } else {
                                    store_reg(&mut b, cpu_ptr, rn, wb_addr, true);
                                }
                            }
                            cur_pc = next_pc;
                            continue;
                        }
                    }
                }

                // LDR literal (32-bit 0x1800_0000, 64-bit 0x5800_0000)
                if (insn & 0xBF00_0000) == 0x1800_0000 {
                    let is_64 = ((insn >> 30) & 1) != 0;
                    let imm19 = sign_extend(((insn >> 5) & 0x7_FFFF) as i64, 19) << 2;
                    let rt = (insn & 31) as usize;
                    let addr_va = (cur_pc as i64).wrapping_add(imm19) as u64;
                    let addr = b.ins().iconst(types::I64, addr_va as i64);
                    let f = if is_64 { r64_ref } else { r32_ref };
                    let call = b.ins().call(f, &[mem_ptr, addr]);
                    let val = b.inst_results(call)[0];
                    store_reg(&mut b, cpu_ptr, rt, val, is_64);
                    cur_pc = next_pc;
                    continue;
                }

                // Data-processing (1 source): RBIT/REV16/REV32/REV/CLZ/CLS
                if (insn & 0x7FFF_0000) == 0x5AC0_0000 {
                    let is_64 = (insn >> 31) != 0;
                    let opcode = (insn >> 10) & 0x3F;
                    let rn = ((insn >> 5) & 31) as usize;
                    let rd = (insn & 31) as usize;
                    let v = load_reg(&mut b, cpu_ptr, rn, is_64);
                    let res = match opcode {
                        0x00 => {
                            // RBIT
                            if is_64 {
                                b.ins().bitrev(v)
                            } else {
                                let v32 = b.ins().ireduce(types::I32, v);
                                let r = b.ins().bitrev(v32);
                                b.ins().uextend(types::I64, r)
                            }
                        }
                        0x01 => {
                            // REV16: swap bytes within each 16-bit halfword
                            if is_64 {
                                let m = b.ins().iconst(
                                    types::I64,
                                    0x00FF_00FF_00FF_00FFu64 as i64,
                                );
                                let masked = b.ins().band(v, m);
                                let lo = b.ins().ishl_imm(masked, 8);
                                let shr = b.ins().ushr_imm(v, 8);
                                let hi = b.ins().band(shr, m);
                                b.ins().bor(lo, hi)
                            } else {
                                let v32 = b.ins().ireduce(types::I32, v);
                                let m = b.ins().iconst(types::I32, 0x00FF_00FF);
                                let masked = b.ins().band(v32, m);
                                let lo = b.ins().ishl_imm(masked, 8);
                                let shr = b.ins().ushr_imm(v32, 8);
                                let hi = b.ins().band(shr, m);
                                let r = b.ins().bor(lo, hi);
                                b.ins().uextend(types::I64, r)
                            }
                        }
                        0x02 => {
                            // REV32: reverse bytes within each 32-bit word
                            if is_64 {
                                let lo32 = b.ins().ireduce(types::I32, v);
                                let lo_sw = b.ins().bswap(lo32);
                                let v_hi = b.ins().ushr_imm(v, 32);
                                let hi32 = b.ins().ireduce(types::I32, v_hi);
                                let hi_sw = b.ins().bswap(hi32);
                                let lo64 = b.ins().uextend(types::I64, lo_sw);
                                let hi64 = b.ins().uextend(types::I64, hi_sw);
                                let hi_sh = b.ins().ishl_imm(hi64, 32);
                                b.ins().bor(lo64, hi_sh)
                            } else {
                                let v32 = b.ins().ireduce(types::I32, v);
                                let r = b.ins().bswap(v32);
                                b.ins().uextend(types::I64, r)
                            }
                        }
                        0x03 => {
                            // REV: reverse all bytes
                            if is_64 {
                                b.ins().bswap(v)
                            } else {
                                let v32 = b.ins().ireduce(types::I32, v);
                                let r = b.ins().bswap(v32);
                                b.ins().uextend(types::I64, r)
                            }
                        }
                        0x04 => {
                            // CLZ
                            if is_64 {
                                b.ins().clz(v)
                            } else {
                                let v32 = b.ins().ireduce(types::I32, v);
                                let r = b.ins().clz(v32);
                                b.ins().uextend(types::I64, r)
                            }
                        }
                        0x05 => {
                            // CLS
                            if is_64 {
                                b.ins().cls(v)
                            } else {
                                let v32 = b.ins().ireduce(types::I32, v);
                                let r = b.ins().cls(v32);
                                b.ins().uextend(types::I64, r)
                            }
                        }
                        _ => {
                            let npc = b.ins().iconst(types::I64, cur_pc as i64);
                            b.ins().store(MemFlags::trusted(), npc, cpu_ptr, OFF_PC);
                            let trap =
                                b.ins().iconst(types::I64, (TRAP_UNIMPL | (insn as u64)) as i64);
                            b.ins().return_(&[trap]);
                            terminated = true;
                            break;
                        }
                    };
                    store_reg(&mut b, cpu_ptr, rd, res, is_64);
                    cur_pc = next_pc;
                    continue;
                }

                // Data-processing (2 source): UDIV/SDIV/LSLV/LSRV/ASRV/RORV
                if (insn & 0x1FE0_0000) == 0x1AC0_0000 {
                    let is_64 = (insn >> 31) != 0;
                    let rm = ((insn >> 16) & 31) as usize;
                    let opcode = (insn >> 10) & 0x3F;
                    let rn = ((insn >> 5) & 31) as usize;
                    let rd = (insn & 31) as usize;
                    let lhs = load_reg(&mut b, cpu_ptr, rn, is_64);
                    let rhs = load_reg(&mut b, cpu_ptr, rm, is_64);
                    let res = match opcode {
                        0x02 => {
                            // UDIV (divide by zero yields 0 per ARMv8)
                            let zero = b.ins().iconst(types::I64, 0);
                            let one = b.ins().iconst(types::I64, 1);
                            let is_zero = b.ins().icmp(IntCC::Equal, rhs, zero);
                            let safe_rhs = b.ins().select(is_zero, one, rhs);
                            let q = b.ins().udiv(lhs, safe_rhs);
                            b.ins().select(is_zero, zero, q)
                        }
                        0x03 => {
                            // SDIV (divide by zero yields 0 per ARMv8)
                            let lhs_s = if is_64 {
                                lhs
                            } else {
                                let l32 = b.ins().ireduce(types::I32, lhs);
                                b.ins().sextend(types::I64, l32)
                            };
                            let rhs_s = if is_64 {
                                rhs
                            } else {
                                let r32 = b.ins().ireduce(types::I32, rhs);
                                b.ins().sextend(types::I64, r32)
                            };
                            let zero = b.ins().iconst(types::I64, 0);
                            let one = b.ins().iconst(types::I64, 1);
                            let is_zero = b.ins().icmp(IntCC::Equal, rhs_s, zero);
                            let safe_rhs = b.ins().select(is_zero, one, rhs_s);
                            let q = b.ins().sdiv(lhs_s, safe_rhs);
                            b.ins().select(is_zero, zero, q)
                        }
                        0x08 => {
                            let mask = if is_64 { 63 } else { 31 };
                            let sh = b.ins().band_imm(rhs, mask);
                            b.ins().ishl(lhs, sh)
                        }
                        0x09 => {
                            let mask = if is_64 { 63 } else { 31 };
                            let sh = b.ins().band_imm(rhs, mask);
                            b.ins().ushr(lhs, sh)
                        }
                        0x0A => {
                            let mask = if is_64 { 63 } else { 31 };
                            let sh = b.ins().band_imm(rhs, mask);
                            let lhs_s = if is_64 {
                                lhs
                            } else {
                                let l32 = b.ins().ireduce(types::I32, lhs);
                                b.ins().sextend(types::I64, l32)
                            };
                            b.ins().sshr(lhs_s, sh)
                        }
                        0x0B => {
                            // RORV (ROR register alias)
                            let mask = if is_64 { 63 } else { 31 };
                            let sh = b.ins().band_imm(rhs, mask);
                            if is_64 {
                                b.ins().rotr(lhs, sh)
                            } else {
                                let l32 = b.ins().ireduce(types::I32, lhs);
                                let s32 = b.ins().ireduce(types::I32, sh);
                                let r = b.ins().rotr(l32, s32);
                                b.ins().uextend(types::I64, r)
                            }
                        }
                        _ => {
                            let npc = b.ins().iconst(types::I64, cur_pc as i64);
                            b.ins().store(MemFlags::trusted(), npc, cpu_ptr, OFF_PC);
                            let trap = b.ins().iconst(types::I64, (TRAP_UNIMPL | (insn as u64)) as i64);
                            b.ins().return_(&[trap]);
                            terminated = true;
                            break;
                        }
                    };
                    store_reg(&mut b, cpu_ptr, rd, res, is_64);
                    cur_pc = next_pc;
                    continue;
                }

                // Bitfield: SBFM / BFM / UBFM (covers ASR/LSL/LSR, SXTB/H/W, UXT*, BFI/BFXIL, *BFX/*BFIZ)
                if (insn & 0x1F80_0000) == 0x1300_0000 {
                    let is_64 = (insn >> 31) != 0;
                    let opc = (insn >> 29) & 3;
                    let immr = (insn >> 16) & 0x3F;
                    let imms = (insn >> 10) & 0x3F;
                    let rn = ((insn >> 5) & 31) as usize;
                    let rd = (insn & 31) as usize;
                    if opc <= 2 {
                        let src = load_reg(&mut b, cpu_ptr, rn, is_64);
                        let dst = if opc == 1 {
                            load_reg(&mut b, cpu_ptr, rd, is_64)
                        } else {
                            src
                        };
                        let res = emit_bitfield(&mut b, src, dst, immr, imms, opc, is_64);
                        store_reg(&mut b, cpu_ptr, rd, res, is_64);
                        cur_pc = next_pc;
                        continue;
                    }
                }

                // ADC / ADCS / SBC / SBCS (with carry)
                if (insn & 0x1FE0_FC00) == 0x1A00_0000 {
                    let is_64 = (insn >> 31) != 0;
                    let is_sub = ((insn >> 30) & 1) != 0;
                    let set_flags = ((insn >> 29) & 1) != 0;
                    let rm = ((insn >> 16) & 31) as usize;
                    let rn = ((insn >> 5) & 31) as usize;
                    let rd = (insn & 31) as usize;
                    let lhs = load_reg(&mut b, cpu_ptr, rn, is_64);
                    let rhs = load_reg(&mut b, cpu_ptr, rm, is_64);
                    let res = emit_add_sub_carry(
                        &mut b, cpu_ptr, lhs, rhs, is_sub, set_flags, is_64, true,
                    );
                    store_reg(&mut b, cpu_ptr, rd, res, is_64);
                    cur_pc = next_pc;
                    continue;
                }

                // Conditional select: CSEL / CSINC / CSINV / CSNEG (0x1A80_0000)
                if (insn & 0x1FE0_0000) == 0x1A80_0000 {
                    let is_64 = (insn >> 31) != 0;
                    let op = (insn >> 30) & 1;
                    let o2 = (insn >> 10) & 1;
                    let rm = ((insn >> 16) & 31) as usize;
                    let cond = ((insn >> 12) & 0xF) as u8;
                    let rn = ((insn >> 5) & 31) as usize;
                    let rd = (insn & 31) as usize;
                    let nzcv = b.ins().load(types::I32, MemFlags::trusted(), cpu_ptr, OFF_NZCV);
                    let pred = eval_cond(&mut b, nzcv, cond);
                    let t_val = load_reg(&mut b, cpu_ptr, rn, is_64);
                    let m_raw = load_reg(&mut b, cpu_ptr, rm, is_64);
                    let f_val = match (op, o2) {
                        (0, 0) => m_raw,                      // CSEL
                        (0, 1) => b.ins().iadd_imm(m_raw, 1), // CSINC (CSET = CSINC Xd, XZR, XZR, invert(cond))
                        (1, 0) => b.ins().bnot(m_raw),        // CSINV
                        _ => {
                            let inv = b.ins().bnot(m_raw);
                            b.ins().iadd_imm(inv, 1)          // CSNEG
                        }
                    };
                    let chosen = b.ins().select(pred, t_val, f_val);
                    store_reg(&mut b, cpu_ptr, rd, chosen, is_64);
                    cur_pc = next_pc;
                    continue;
                }

                // FMOV Sd/Dd, Wn/Xn (general -> scalar FP)
                if (insn & 0x7FBF_FC00) == 0x1E27_0000 {
                    let sf = ((insn >> 31) & 1) != 0;
                    let is_double = ((insn >> 22) & 1) != 0;
                    let rn = ((insn >> 5) & 31) as usize;
                    let rd = (insn & 7) as usize;
                    let iv = load_reg(&mut b, cpu_ptr, rn, sf);
                    let zero = b.ins().iconst(types::I64, 0);
                    if is_double {
                        store_v64(&mut b, cpu_ptr, rd, false, iv);
                    } else {
                        let v32 = b.ins().ireduce(types::I32, iv);
                        let v64 = b.ins().uextend(types::I64, v32);
                        store_v64(&mut b, cpu_ptr, rd, false, v64);
                    }
                    store_v64(&mut b, cpu_ptr, rd, true, zero);
                    cur_pc = next_pc;
                    continue;
                }

                // FMOV Wd/Xd, Sn/Dn (scalar FP -> general)
                if (insn & 0x7FBF_FC00) == 0x1E26_0000 {
                    let sf = ((insn >> 31) & 1) != 0;
                    let is_double = ((insn >> 22) & 1) != 0;
                    let rn = ((insn >> 5) & 7) as usize;
                    let rd = (insn & 31) as usize;
                    let val = if is_double {
                        load_v64(&mut b, cpu_ptr, rn, false)
                    } else {
                        let v32 = b.ins().load(
                            types::I32,
                            MemFlags::trusted(),
                            cpu_ptr,
                            fp_voff(rn),
                        );
                        b.ins().uextend(types::I64, v32)
                    };
                    store_reg(&mut b, cpu_ptr, rd, val, sf);
                    cur_pc = next_pc;
                    continue;
                }

                // Scalar FP unary: FMOV/FABS/FNEG/FSQRT (S/D)
                if (insn & 0xFFBE_7C00) == 0x1E20_4000 {
                    let is_double = ((insn >> 22) & 1) != 0;
                    let op = (((insn >> 16) & 1) << 1) | ((insn >> 15) & 1);
                    let rn = ((insn >> 5) & 7) as usize;
                    let rd = (insn & 7) as usize;
                    emit_fp_unary(&mut b, cpu_ptr, op, is_double, rn, rd);
                    cur_pc = next_pc;
                    continue;
                }

                // FCVT between single and double precision
                if (insn & 0xFFFF_FC00) == 0x1E22_C000
                    || (insn & 0xFFFF_FC00) == 0x1E62_4000
                {
                    let to_double = (insn & 0xFFFF_FC00) == 0x1E22_C000;
                    let rn = ((insn >> 5) & 7) as usize;
                    let rd = (insn & 7) as usize;
                    emit_fp_conv_precision(&mut b, cpu_ptr, to_double, rn, rd);
                    cur_pc = next_pc;
                    continue;
                }

                // SCVTF/UCVTF (general -> scalar FP, S/D)
                if (insn & 0x7FBF_FC00) == 0x1E22_0000
                    || (insn & 0x7FBF_FC00) == 0x1E23_0000
                {
                    let is_unsigned = ((insn >> 16) & 1) != 0;
                    let sf = ((insn >> 31) & 1) != 0;
                    let is_double = ((insn >> 22) & 1) != 0;
                    let rn = ((insn >> 5) & 31) as usize;
                    let rd = (insn & 7) as usize;
                    emit_fp_from_int(&mut b, cpu_ptr, is_unsigned, is_double, sf, rn, rd);
                    cur_pc = next_pc;
                    continue;
                }

                // FCVTZS/FCVTZU (scalar FP -> general, S/D)
                if (insn & 0x7FBF_FC00) == 0x1E38_0000
                    || (insn & 0x7FBF_FC00) == 0x1E39_0000
                {
                    let is_unsigned = ((insn >> 16) & 1) != 0;
                    let sf = ((insn >> 31) & 1) != 0;
                    let is_double = ((insn >> 22) & 1) != 0;
                    let rn = ((insn >> 5) & 7) as usize;
                    let rd = (insn & 31) as usize;
                    emit_fp_to_int(&mut b, cpu_ptr, is_unsigned, is_double, sf, rn, rd);
                    cur_pc = next_pc;
                    continue;
                }

                // FCMP Sn/Dn, Sm/Dm or FCMP Sn/Dn, #0.0
                if (insn & 0xFFA0_FC1F) == 0x1E20_2000
                    || (insn & 0xFFBF_FC1F) == 0x1E20_2008
                {
                    let is_zero = (insn & 0xFFBF_FC1F) == 0x1E20_2008;
                    let is_double = ((insn >> 22) & 1) != 0;
                    let rn = ((insn >> 5) & 7) as usize;
                    let rm = ((insn >> 16) & 7) as usize;
                    emit_fp_cmp(&mut b, cpu_ptr, is_double, rn, rm, is_zero);
                    cur_pc = next_pc;
                    continue;
                }

                // FMADD/FMSUB/FNMADD/FNMSUB (S/D)
                if (insn & 0xFF80_0000) == 0x1F00_0000 {
                    let is_double = ((insn >> 22) & 1) != 0;
                    let o1 = ((insn >> 21) & 1) != 0;
                    let o0 = ((insn >> 15) & 1) != 0;
                    let rm = ((insn >> 16) & 7) as usize;
                    let ra = ((insn >> 10) & 7) as usize;
                    let rn = ((insn >> 5) & 7) as usize;
                    let rd = (insn & 7) as usize;
                    emit_fp_fma(&mut b, cpu_ptr, is_double, o1, o0, rm, ra, rn, rd);
                    cur_pc = next_pc;
                    continue;
                }

                // Scalar FP arithmetic: FMUL/FDIV/FADD/FSUB/FMAX/FMIN (S/D)
                if (insn & 0xFFA0_0C00) == 0x1E20_0800 {
                    let is_double = ((insn >> 22) & 1) != 0;
                    let rm = ((insn >> 16) & 7) as usize;
                    let opcode = (insn >> 12) & 0xF;
                    let rn = ((insn >> 5) & 7) as usize;
                    let rd = (insn & 7) as usize;
                    if !emit_fp_arith(&mut b, cpu_ptr, is_double, opcode, rm, rn, rd) {
                        let npc = b.ins().iconst(types::I64, cur_pc as i64);
                        b.ins().store(MemFlags::trusted(), npc, cpu_ptr, OFF_PC);
                        let trap =
                            b.ins().iconst(types::I64, (TRAP_UNIMPL | (insn as u64)) as i64);
                        b.ins().return_(&[trap]);
                        terminated = true;
                        break;
                    }
                    cur_pc = next_pc;
                    continue;
                }

                // STP / LDP (64-bit signed offset / pre-index / post-index)
                if (insn & 0x7E00_0000) == 0x2800_0000 {
                    let is_64 = ((insn >> 31) & 1) != 0;
                    let mode = (insn >> 23) & 3; // 1=post, 2=signed, 3=pre
                    let is_load = ((insn >> 22) & 1) != 0;
                    let imm7 = sign_extend(((insn >> 15) & 0x7F) as i64, 7);
                    let rt2 = ((insn >> 10) & 31) as usize;
                    let rn = ((insn >> 5) & 31) as usize;
                    let rt1 = (insn & 31) as usize;
                    if (1..=3).contains(&mode) {
                        let elem = if is_64 { 8i64 } else { 4i64 };
                        let off_bytes = imm7 * elem;
                        let base = if rn == 31 {
                            b.ins().load(types::I64, MemFlags::trusted(), cpu_ptr, OFF_SP)
                        } else {
                            load_reg(&mut b, cpu_ptr, rn, true)
                        };
                        let off_v = b.ins().iconst(types::I64, off_bytes);
                        let wb_addr = b.ins().iadd(base, off_v);
                        let access_addr = if mode == 1 { base } else { wb_addr };
                        let elem_v = b.ins().iconst(types::I64, elem);
                        let addr2 = b.ins().iadd(access_addr, elem_v);

                        let rf = if is_64 { r64_ref } else { r32_ref };
                        let wf = if is_64 { w64_ref } else { w32_ref };
                        if is_load {
                            let c1 = b.ins().call(rf, &[mem_ptr, access_addr]);
                            let v1 = b.inst_results(c1)[0];
                            let c2 = b.ins().call(rf, &[mem_ptr, addr2]);
                            let v2 = b.inst_results(c2)[0];
                            store_reg(&mut b, cpu_ptr, rt1, v1, is_64);
                            store_reg(&mut b, cpu_ptr, rt2, v2, is_64);
                        } else {
                            let v1 = load_reg(&mut b, cpu_ptr, rt1, is_64);
                            let v2 = load_reg(&mut b, cpu_ptr, rt2, is_64);
                            b.ins().call(wf, &[mem_ptr, access_addr, v1]);
                            b.ins().call(wf, &[mem_ptr, addr2, v2]);
                        }
                        if mode == 1 || mode == 3 {
                            if rn == 31 {
                                b.ins().store(MemFlags::trusted(), wb_addr, cpu_ptr, OFF_SP);
                            } else {
                                store_reg(&mut b, cpu_ptr, rn, wb_addr, true);
                            }
                        }
                        cur_pc = next_pc;
                        continue;
                    }
                }

                // Advanced SIMD three same: ADD/SUB/MUL (integer) and AND/BIC/ORR/ORN/EOR
                if (insn & 0x9F20_0400) == 0x0E20_0400 {
                    let q = ((insn >> 30) & 1) != 0;
                    let u = ((insn >> 29) & 1) != 0;
                    let size = (insn >> 22) & 3;
                    let rm = (((insn >> 16) & 31) & 7) as usize;
                    let opcode = (insn >> 11) & 0x1F;
                    let rn = (((insn >> 5) & 31) & 7) as usize;
                    let rd = ((insn & 31) & 7) as usize;
                    let handled = if opcode == 0b00011 {
                        emit_neon_logical(&mut b, cpu_ptr, u, size, q, rn, rm, rd)
                    } else {
                        emit_neon_arith(&mut b, cpu_ptr, u, opcode, size, q, rn, rm, rd)
                    };
                    if handled {
                        cur_pc = next_pc;
                        continue;
                    }
                }

                // Advanced SIMD DUP (general): DUP Vd.<T>, Wn/Xn
                if (insn & 0xBFE0_FC00) == 0x0E00_0C00 {
                    let q = ((insn >> 30) & 1) != 0;
                    let imm5 = (insn >> 16) & 0x1F;
                    let rn = ((insn >> 5) & 31) as usize;
                    let rd = ((insn & 31) & 7) as usize;
                    if emit_neon_dup(&mut b, cpu_ptr, q, imm5, rn, rd) {
                        cur_pc = next_pc;
                        continue;
                    }
                }

                // LD1/ST1 (one register, no offset)
                if (insn & 0xBFBF_F000) == 0x0C00_7000 {
                    let q = ((insn >> 30) & 1) != 0;
                    let is_load = ((insn >> 22) & 1) != 0;
                    let rn = ((insn >> 5) & 31) as usize;
                    let rt = ((insn & 31) & 7) as usize;
                    let base = if rn == 31 {
                        b.ins().load(types::I64, MemFlags::trusted(), cpu_ptr, OFF_SP)
                    } else {
                        load_reg(&mut b, cpu_ptr, rn, true)
                    };
                    emit_ld1_st1(
                        &mut b, cpu_ptr, mem_ptr, base, is_load, q, rt, r64_ref, w64_ref,
                    );
                    cur_pc = next_pc;
                    continue;
                }

                // LD1/ST1 (one register, post-index / pre-index)
                if (insn & 0xBF80_F000) == 0x0C80_7000 {
                    let q = ((insn >> 30) & 1) != 0;
                    let is_load = ((insn >> 22) & 1) != 0;
                    let pre_index = ((insn >> 21) & 1) != 0;
                    let rm = ((insn >> 16) & 31) as usize;
                    let rn = ((insn >> 5) & 31) as usize;
                    let rt = ((insn & 31) & 7) as usize;
                    let base = if rn == 31 {
                        b.ins().load(types::I64, MemFlags::trusted(), cpu_ptr, OFF_SP)
                    } else {
                        load_reg(&mut b, cpu_ptr, rn, true)
                    };
                    let delta = if rm == 31 {
                        b.ins().iconst(types::I64, if q { 16 } else { 8 })
                    } else {
                        load_reg(&mut b, cpu_ptr, rm, true)
                    };
                    let wb = b.ins().iadd(base, delta);
                    let addr = if pre_index { wb } else { base };
                    emit_ld1_st1(
                        &mut b, cpu_ptr, mem_ptr, addr, is_load, q, rt, r64_ref, w64_ref,
                    );
                    if rn == 31 {
                        b.ins().store(MemFlags::trusted(), wb, cpu_ptr, OFF_SP);
                    } else {
                        store_reg(&mut b, cpu_ptr, rn, wb, true);
                    }
                    cur_pc = next_pc;
                    continue;
                }

                // Unsupported opcode -> stop block cleanly with trap code.
                let npc = b.ins().iconst(types::I64, cur_pc as i64);
                b.ins().store(MemFlags::trusted(), npc, cpu_ptr, OFF_PC);
                let trap = b.ins().iconst(types::I64, (TRAP_UNIMPL | (insn as u64)) as i64);
                b.ins().return_(&[trap]);
                terminated = true;
                break;
            }

            if !terminated {
                let npc = b.ins().iconst(types::I64, cur_pc as i64);
                b.ins().store(MemFlags::trusted(), npc, cpu_ptr, OFF_PC);
                b.ins().return_(&[npc]);
            }
            b.finalize();
        }

        let name = format!("blk_{start_pc:016x}");
        let id = self
            .module
            .declare_function(&name, Linkage::Export, &ctx.func.signature)?;
        self.module.define_function(id, &mut ctx)?;
        self.module.clear_context(&mut ctx);
        self.module.finalize_definitions()?;

        let code = self.module.get_finalized_function(id);
        let func: CompiledBlockFn = unsafe { mem::transmute(code) };
        self.block_cache.insert(start_pc, func);
        self.compiled_count += 1;
        Ok(func)
    }
}

impl Arm64Backend for CraneliftArm64Jit {
    fn run(
        &mut self,
        cpu: &mut Arm64CpuState,
        mem: &mut GuestMemory,
        syscalls: &mut BionicSyscalls,
        hle: &mut HleRegistry,
        mut gpu: Option<&mut HardwareGpu>,
        mut angle: Option<&mut AngleGles>,
        max_blocks: u64,
    ) -> Result<RunStats> {
        let mut blocks_executed = 0u64;
        let start_syscalls = syscalls.syscall_count;
        let start_hle = hle.call_count;

        while cpu.halted == 0 && cpu.pc != EXIT_SENTINEL_VA && blocks_executed < max_blocks {
            let pc = cpu.pc;

            // Intercept calls into HLE trampoline slots.
            if GuestMemory::is_hle_trampoline(pc) {
                let sym = mem
                    .lookup_hle_symbol(pc)
                    .map(|s| s.to_string())
                    .ok_or_else(|| anyhow::anyhow!("unknown HLE trampoline at {pc:#x}"))?;
                hle.dispatch(&sym, cpu, mem, gpu.as_deref_mut(), angle.as_deref_mut());
                if let Some((tid, retval_out)) = hle.pending_join.take() {
                    if let Some((entry_va, arg)) = hle.pthread.take_runnable(tid) {
                        let saved_cpu = cpu.clone();
                        let child_stack_size = 0x10000u64;
                        let child_stack_base = mem.mmap(
                            0,
                            child_stack_size,
                            crate::memory::PROT_READ | crate::memory::PROT_WRITE,
                        )?;
                        let mut worker_cpu = Arm64CpuState::default();
                        worker_cpu.pc = entry_va;
                        worker_cpu.sp = (child_stack_base + child_stack_size) & !0xFu64;
                        worker_cpu.x[0] = arg;
                        worker_cpu.x[30] = EXIT_SENTINEL_VA;
                        self.run(
                            &mut worker_cpu,
                            mem,
                            syscalls,
                            hle,
                            gpu.as_deref_mut(),
                            angle.as_deref_mut(),
                            50_000,
                        )?;
                        let retval = worker_cpu.x[0];
                        hle.pthread.finish_thread(tid, retval);
                        *cpu = saved_cpu;
                        if retval_out != 0 {
                            let _ = mem.write_u64(retval_out, retval);
                        }
                        cpu.x[0] = 0;
                    }
                }
                cpu.pc = cpu.x[30]; // return to caller LR
                blocks_executed += 1;
                continue;
            }

            let func = match self.block_cache.get(&pc).copied() {
                Some(f) => f,
                None => self.compile_block(pc, mem)?,
            };

            let res = unsafe { func(cpu as *mut Arm64CpuState, mem as *mut GuestMemory) };
            blocks_executed += 1;

            if res == TRAP_SVC {
                syscalls.handle(cpu, mem);
            } else if (res & 0xFFFF_FFFF_0000_0000) == TRAP_UNIMPL {
                let insn = (res & 0xFFFF_FFFF) as u32;
                bail!("unimplemented AArch64 opcode {insn:#010x} at pc={:#x}", cpu.pc);
            } else {
                cpu.pc = res;
            }
        }

        let _ = OFF_HALTED;
        Ok(RunStats {
            blocks_executed,
            blocks_compiled: self.compiled_count,
            syscalls: syscalls.syscall_count - start_syscalls,
            hle_calls: hle.call_count - start_hle,
        })
    }
}

fn sign_extend(val: i64, bits: u32) -> i64 {
    let shift = 64 - bits;
    (val << shift) >> shift
}

fn load_reg(
    b: &mut FunctionBuilder,
    cpu_ptr: cranelift_codegen::ir::Value,
    idx: usize,
    is_64: bool,
) -> cranelift_codegen::ir::Value {
    if idx == 31 {
        return b.ins().iconst(types::I64, 0);
    }
    let val = b
        .ins()
        .load(types::I64, MemFlags::trusted(), cpu_ptr, OFF_X + (idx as i32) * 8);
    if is_64 {
        val
    } else {
        b.ins().band_imm(val, 0xFFFF_FFFF)
    }
}

fn store_reg(
    b: &mut FunctionBuilder,
    cpu_ptr: cranelift_codegen::ir::Value,
    idx: usize,
    val: cranelift_codegen::ir::Value,
    is_64: bool,
) {
    if idx == 31 {
        return;
    }
    let v = if is_64 {
        val
    } else {
        b.ins().band_imm(val, 0xFFFF_FFFF)
    };
    b.ins()
        .store(MemFlags::trusted(), v, cpu_ptr, OFF_X + (idx as i32) * 8);
}

fn emit_add_sub(
    b: &mut FunctionBuilder,
    cpu_ptr: cranelift_codegen::ir::Value,
    lhs: cranelift_codegen::ir::Value,
    rhs: cranelift_codegen::ir::Value,
    is_sub: bool,
    set_flags: bool,
    is_64: bool,
) -> cranelift_codegen::ir::Value {
    emit_add_sub_carry(b, cpu_ptr, lhs, rhs, is_sub, set_flags, is_64, false)
}

fn emit_add_sub_carry(
    b: &mut FunctionBuilder,
    cpu_ptr: cranelift_codegen::ir::Value,
    lhs: cranelift_codegen::ir::Value,
    rhs: cranelift_codegen::ir::Value,
    is_sub: bool,
    set_flags: bool,
    is_64: bool,
    use_carry: bool,
) -> cranelift_codegen::ir::Value {
    let c_in = if use_carry {
        let nzcv = b
            .ins()
            .load(types::I32, MemFlags::trusted(), cpu_ptr, OFF_NZCV);
        let nzcv_sh = b.ins().ushr_imm(nzcv, 29);
        let c_in32 = b.ins().band_imm(nzcv_sh, 1);
        b.ins().uextend(types::I64, c_in32)
    } else {
        b.ins().iconst(types::I64, if is_sub { 1 } else { 0 })
    };
    let zero = b.ins().iconst(types::I64, 0);
    let sign_mask: i64 = if is_64 {
        0x8000_0000_0000_0000u64 as i64
    } else {
        0x0000_0000_8000_0000i64
    };

    let (raw, res, c_out): (cranelift_codegen::ir::Value, cranelift_codegen::ir::Value, cranelift_codegen::ir::Value) =
        if is_sub {
            let borrow = b.ins().bxor_imm(c_in, 1);
            let sub1 = b.ins().isub(lhs, rhs);
            let b1 = b.ins().icmp(IntCC::UnsignedLessThan, lhs, rhs);
            let raw = b.ins().isub(sub1, borrow);
            let b2 = b.ins().icmp(IntCC::UnsignedLessThan, sub1, borrow);
            let res = if is_64 {
                raw
            } else {
                b.ins().band_imm(raw, 0xFFFF_FFFF)
            };
            let underflow = b.ins().bor(b1, b2);
            let c_out = b.ins().icmp_imm(IntCC::Equal, underflow, 0);
            (raw, res, c_out)
        } else {
            let sum = b.ins().iadd(lhs, rhs);
            let c1 = b.ins().icmp(IntCC::UnsignedLessThan, sum, lhs);
            let raw = b.ins().iadd(sum, c_in);
            let c2 = b.ins().icmp(IntCC::UnsignedLessThan, raw, sum);
            let res = if is_64 {
                raw
            } else {
                b.ins().band_imm(raw, 0xFFFF_FFFF)
            };
            let c_out = if is_64 {
                b.ins().bor(c1, c2)
            } else {
                b.ins().icmp_imm(IntCC::UnsignedGreaterThan, raw, 0xFFFF_FFFF)
            };
            (raw, res, c_out)
        };
    let _ = raw;

    if set_flags {
        let z = b.ins().icmp(IntCC::Equal, res, zero);
        let n = if is_64 {
            b.ins().icmp(IntCC::SignedLessThan, res, zero)
        } else {
            let bit31 = b.ins().ushr_imm(res, 31);
            b.ins().icmp_imm(IntCC::NotEqual, bit31, 0)
        };
        let v_bits = if is_sub {
            let a = b.ins().bxor(lhs, rhs);
            let c = b.ins().bxor(lhs, res);
            b.ins().band(a, c)
        } else {
            let a = b.ins().bxor(lhs, res);
            let c = b.ins().bxor(rhs, res);
            b.ins().band(a, c)
        };
        let v_masked = b.ins().band_imm(v_bits, sign_mask);
        let v = b.ins().icmp_imm(IntCC::NotEqual, v_masked, 0);
        let n32 = b.ins().uextend(types::I32, n);
        let z32 = b.ins().uextend(types::I32, z);
        let c32 = b.ins().uextend(types::I32, c_out);
        let v32 = b.ins().uextend(types::I32, v);
        let mut out = b.ins().ishl_imm(n32, 31);
        let zs = b.ins().ishl_imm(z32, 30);
        let cs = b.ins().ishl_imm(c32, 29);
        let vs = b.ins().ishl_imm(v32, 28);
        out = b.ins().bor(out, zs);
        out = b.ins().bor(out, cs);
        out = b.ins().bor(out, vs);
        b.ins().store(MemFlags::trusted(), out, cpu_ptr, OFF_NZCV);
    }
    res
}

fn emit_nz_only_flags(
    b: &mut FunctionBuilder,
    cpu_ptr: cranelift_codegen::ir::Value,
    res: cranelift_codegen::ir::Value,
    is_64: bool,
) {
    let zero = b.ins().iconst(types::I64, 0);
    let z = b.ins().icmp(IntCC::Equal, res, zero);
    let n = if is_64 {
        b.ins().icmp(IntCC::SignedLessThan, res, zero)
    } else {
        let bit31 = b.ins().ushr_imm(res, 31);
        b.ins().icmp_imm(IntCC::NotEqual, bit31, 0)
    };
    let n32 = b.ins().uextend(types::I32, n);
    let z32 = b.ins().uextend(types::I32, z);
    let ns = b.ins().ishl_imm(n32, 31);
    let zs = b.ins().ishl_imm(z32, 30);
    let nzcv = b.ins().bor(ns, zs);
    b.ins().store(MemFlags::trusted(), nzcv, cpu_ptr, OFF_NZCV);
}

fn fp_voff(idx: usize) -> i32 {
    OFF_V + (idx as i32) * 16
}

fn load_v64(
    b: &mut FunctionBuilder,
    cpu_ptr: cranelift_codegen::ir::Value,
    idx: usize,
    hi: bool,
) -> cranelift_codegen::ir::Value {
    let off = fp_voff(idx) + if hi { 8 } else { 0 };
    b.ins()
        .load(types::I64, MemFlags::trusted(), cpu_ptr, off)
}

fn store_v64(
    b: &mut FunctionBuilder,
    cpu_ptr: cranelift_codegen::ir::Value,
    idx: usize,
    hi: bool,
    val: cranelift_codegen::ir::Value,
) {
    let off = fp_voff(idx) + if hi { 8 } else { 0 };
    b.ins().store(MemFlags::trusted(), val, cpu_ptr, off);
}

fn fp_store_value(
    b: &mut FunctionBuilder,
    cpu_ptr: cranelift_codegen::ir::Value,
    rd: usize,
    is_double: bool,
    val: cranelift_codegen::ir::Value,
) {
    let zero = b.ins().iconst(types::I64, 0);
    if is_double {
        b.ins()
            .store(MemFlags::trusted(), val, cpu_ptr, fp_voff(rd));
        store_v64(b, cpu_ptr, rd, true, zero);
    } else {
        store_v64(b, cpu_ptr, rd, false, zero);
        b.ins()
            .store(MemFlags::trusted(), val, cpu_ptr, fp_voff(rd));
        store_v64(b, cpu_ptr, rd, true, zero);
    }
}

fn emit_fp_unary(
    b: &mut FunctionBuilder,
    cpu_ptr: cranelift_codegen::ir::Value,
    op: u32,
    is_double: bool,
    rn: usize,
    rd: usize,
) {
    if is_double {
        let a = b
            .ins()
            .load(types::F64, MemFlags::trusted(), cpu_ptr, fp_voff(rn));
        let r = match op {
            0 => a,
            1 => b.ins().fabs(a),
            2 => b.ins().fneg(a),
            _ => b.ins().sqrt(a),
        };
        fp_store_value(b, cpu_ptr, rd, true, r);
    } else {
        let a = b
            .ins()
            .load(types::F32, MemFlags::trusted(), cpu_ptr, fp_voff(rn));
        let r = match op {
            0 => a,
            1 => b.ins().fabs(a),
            2 => b.ins().fneg(a),
            _ => b.ins().sqrt(a),
        };
        fp_store_value(b, cpu_ptr, rd, false, r);
    }
}

fn emit_fp_conv_precision(
    b: &mut FunctionBuilder,
    cpu_ptr: cranelift_codegen::ir::Value,
    to_double: bool,
    rn: usize,
    rd: usize,
) {
    if to_double {
        let a = b
            .ins()
            .load(types::F32, MemFlags::trusted(), cpu_ptr, fp_voff(rn));
        let r = b.ins().fpromote(types::F64, a);
        fp_store_value(b, cpu_ptr, rd, true, r);
    } else {
        let a = b
            .ins()
            .load(types::F64, MemFlags::trusted(), cpu_ptr, fp_voff(rn));
        let r = b.ins().fdemote(types::F32, a);
        fp_store_value(b, cpu_ptr, rd, false, r);
    }
}

fn emit_fp_from_int(
    b: &mut FunctionBuilder,
    cpu_ptr: cranelift_codegen::ir::Value,
    is_unsigned: bool,
    is_double: bool,
    is_64: bool,
    rn: usize,
    rd: usize,
) {
    let iv = load_reg(b, cpu_ptr, rn, is_64);
    if is_double {
        let src = if is_64 {
            iv
        } else {
            b.ins().ireduce(types::I32, iv)
        };
        let r = if is_unsigned {
            b.ins().fcvt_from_uint(types::F64, src)
        } else {
            b.ins().fcvt_from_sint(types::F64, src)
        };
        fp_store_value(b, cpu_ptr, rd, true, r);
    } else {
        let src = if is_64 {
            iv
        } else {
            b.ins().ireduce(types::I32, iv)
        };
        let r = if is_unsigned {
            b.ins().fcvt_from_uint(types::F32, src)
        } else {
            b.ins().fcvt_from_sint(types::F32, src)
        };
        fp_store_value(b, cpu_ptr, rd, false, r);
    }
}

fn emit_fp_to_int(
    b: &mut FunctionBuilder,
    cpu_ptr: cranelift_codegen::ir::Value,
    is_unsigned: bool,
    is_double: bool,
    is_64: bool,
    rn: usize,
    rd: usize,
) {
    if is_double {
        let fv = b
            .ins()
            .load(types::F64, MemFlags::trusted(), cpu_ptr, fp_voff(rn));
        let iv = if is_64 {
            if is_unsigned {
                b.ins().fcvt_to_uint_sat(types::I64, fv)
            } else {
                b.ins().fcvt_to_sint_sat(types::I64, fv)
            }
        } else {
            let r = if is_unsigned {
                b.ins().fcvt_to_uint_sat(types::I32, fv)
            } else {
                b.ins().fcvt_to_sint_sat(types::I32, fv)
            };
            b.ins().uextend(types::I64, r)
        };
        store_reg(b, cpu_ptr, rd, iv, is_64);
    } else {
        let fv = b
            .ins()
            .load(types::F32, MemFlags::trusted(), cpu_ptr, fp_voff(rn));
        let iv = if is_64 {
            if is_unsigned {
                b.ins().fcvt_to_uint_sat(types::I64, fv)
            } else {
                b.ins().fcvt_to_sint_sat(types::I64, fv)
            }
        } else {
            let r = if is_unsigned {
                b.ins().fcvt_to_uint_sat(types::I32, fv)
            } else {
                b.ins().fcvt_to_sint_sat(types::I32, fv)
            };
            b.ins().uextend(types::I64, r)
        };
        store_reg(b, cpu_ptr, rd, iv, is_64);
    }
}

fn emit_fcmp_flags(
    b: &mut FunctionBuilder,
    cpu_ptr: cranelift_codegen::ir::Value,
    a: cranelift_codegen::ir::Value,
    rhs: cranelift_codegen::ir::Value,
) {
    let eq = b.ins().fcmp(FloatCC::Equal, a, rhs);
    let lt = b.ins().fcmp(FloatCC::LessThan, a, rhs);
    let gt = b.ins().fcmp(FloatCC::GreaterThan, a, rhs);
    let un = b.ins().fcmp(FloatCC::Unordered, a, rhs);
    let mut flags = b.ins().iconst(types::I32, 0);
    let f_lt = b.ins().iconst(types::I32, 0x8000_0000u32 as i32 as i64);
    let f_eq = b.ins().iconst(types::I32, 0x6000_0000i64);
    let f_gt = b.ins().iconst(types::I32, 0x2000_0000i64);
    let f_un = b.ins().iconst(types::I32, 0x3000_0000i64);
    flags = b.ins().select(un, f_un, flags);
    flags = b.ins().select(gt, f_gt, flags);
    flags = b.ins().select(eq, f_eq, flags);
    flags = b.ins().select(lt, f_lt, flags);
    b.ins().store(MemFlags::trusted(), flags, cpu_ptr, OFF_NZCV);
}

fn emit_fp_cmp(
    b: &mut FunctionBuilder,
    cpu_ptr: cranelift_codegen::ir::Value,
    is_double: bool,
    rn: usize,
    rm: usize,
    is_zero: bool,
) {
    if is_double {
        let a = b
            .ins()
            .load(types::F64, MemFlags::trusted(), cpu_ptr, fp_voff(rn));
        let rhs = if is_zero {
            b.ins().f64const(0.0)
        } else {
            b.ins()
                .load(types::F64, MemFlags::trusted(), cpu_ptr, fp_voff(rm))
        };
        emit_fcmp_flags(b, cpu_ptr, a, rhs);
    } else {
        let a = b
            .ins()
            .load(types::F32, MemFlags::trusted(), cpu_ptr, fp_voff(rn));
        let rhs = if is_zero {
            b.ins().f32const(0.0)
        } else {
            b.ins()
                .load(types::F32, MemFlags::trusted(), cpu_ptr, fp_voff(rm))
        };
        emit_fcmp_flags(b, cpu_ptr, a, rhs);
    }
}

fn emit_fp_fma(
    b: &mut FunctionBuilder,
    cpu_ptr: cranelift_codegen::ir::Value,
    is_double: bool,
    o1: bool,
    o0: bool,
    rm: usize,
    ra: usize,
    rn: usize,
    rd: usize,
) {
    if is_double {
        let a = b
            .ins()
            .load(types::F64, MemFlags::trusted(), cpu_ptr, fp_voff(rn));
        let m = b
            .ins()
            .load(types::F64, MemFlags::trusted(), cpu_ptr, fp_voff(rm));
        let c = b
            .ins()
            .load(types::F64, MemFlags::trusted(), cpu_ptr, fp_voff(ra));
        let (x, addend) = match (o1, o0) {
            (false, false) => (a, c),
            (false, true) => (a, b.ins().fneg(c)),
            (true, false) => (b.ins().fneg(a), b.ins().fneg(c)),
            (true, true) => (b.ins().fneg(a), c),
        };
        let r = b.ins().fma(x, m, addend);
        fp_store_value(b, cpu_ptr, rd, true, r);
    } else {
        let a = b
            .ins()
            .load(types::F32, MemFlags::trusted(), cpu_ptr, fp_voff(rn));
        let m = b
            .ins()
            .load(types::F32, MemFlags::trusted(), cpu_ptr, fp_voff(rm));
        let c = b
            .ins()
            .load(types::F32, MemFlags::trusted(), cpu_ptr, fp_voff(ra));
        let (x, addend) = match (o1, o0) {
            (false, false) => (a, c),
            (false, true) => (a, b.ins().fneg(c)),
            (true, false) => (b.ins().fneg(a), b.ins().fneg(c)),
            (true, true) => (b.ins().fneg(a), c),
        };
        let r = b.ins().fma(x, m, addend);
        fp_store_value(b, cpu_ptr, rd, false, r);
    }
}

fn fp_binop(
    b: &mut FunctionBuilder,
    opcode: u32,
    a: cranelift_codegen::ir::Value,
    c: cranelift_codegen::ir::Value,
) -> Option<cranelift_codegen::ir::Value> {
    match opcode {
        0x0 => Some(b.ins().fmul(a, c)),
        0x1 => Some(b.ins().fdiv(a, c)),
        0x2 => Some(b.ins().fadd(a, c)),
        0x3 => Some(b.ins().fsub(a, c)),
        0x4 => Some(b.ins().fmax(a, c)),
        0x5 => Some(b.ins().fmin(a, c)),
        _ => None,
    }
}

fn emit_fp_arith(
    b: &mut FunctionBuilder,
    cpu_ptr: cranelift_codegen::ir::Value,
    is_double: bool,
    opcode: u32,
    rm: usize,
    rn: usize,
    rd: usize,
) -> bool {
    if is_double {
        let a = b
            .ins()
            .load(types::F64, MemFlags::trusted(), cpu_ptr, fp_voff(rn));
        let c = b
            .ins()
            .load(types::F64, MemFlags::trusted(), cpu_ptr, fp_voff(rm));
        match fp_binop(b, opcode, a, c) {
            Some(r) => {
                fp_store_value(b, cpu_ptr, rd, true, r);
                true
            }
            None => false,
        }
    } else {
        let a = b
            .ins()
            .load(types::F32, MemFlags::trusted(), cpu_ptr, fp_voff(rn));
        let c = b
            .ins()
            .load(types::F32, MemFlags::trusted(), cpu_ptr, fp_voff(rm));
        match fp_binop(b, opcode, a, c) {
            Some(r) => {
                fp_store_value(b, cpu_ptr, rd, false, r);
                true
            }
            None => false,
        }
    }
}

fn emit_simd_ldr_str(
    b: &mut FunctionBuilder,
    cpu_ptr: cranelift_codegen::ir::Value,
    mem_ptr: cranelift_codegen::ir::Value,
    addr: cranelift_codegen::ir::Value,
    size: u32,
    opc: u32,
    rt: usize,
    r8_ref: cranelift_codegen::ir::FuncRef,
    r16_ref: cranelift_codegen::ir::FuncRef,
    r32_ref: cranelift_codegen::ir::FuncRef,
    r64_ref: cranelift_codegen::ir::FuncRef,
    w8_ref: cranelift_codegen::ir::FuncRef,
    w16_ref: cranelift_codegen::ir::FuncRef,
    w32_ref: cranelift_codegen::ir::FuncRef,
    w64_ref: cranelift_codegen::ir::FuncRef,
) {
    let is_q = size == 0 && (opc == 2 || opc == 3);
    if is_q {
        if opc == 3 {
            let c1 = b.ins().call(r64_ref, &[mem_ptr, addr]);
            let lo = b.inst_results(c1)[0];
            let a8 = b.ins().iadd_imm(addr, 8);
            let c2 = b.ins().call(r64_ref, &[mem_ptr, a8]);
            let hi = b.inst_results(c2)[0];
            store_v64(b, cpu_ptr, rt, false, lo);
            store_v64(b, cpu_ptr, rt, true, hi);
        } else {
            let lo = load_v64(b, cpu_ptr, rt, false);
            let hi = load_v64(b, cpu_ptr, rt, true);
            b.ins().call(w64_ref, &[mem_ptr, addr, lo]);
            let a8 = b.ins().iadd_imm(addr, 8);
            b.ins().call(w64_ref, &[mem_ptr, a8, hi]);
        }
        return;
    }
    let zero = b.ins().iconst(types::I64, 0);
    if opc == 1 {
        let (f, mask): (cranelift_codegen::ir::FuncRef, u64) = match size {
            0 => (r8_ref, 0xFF),
            1 => (r16_ref, 0xFFFF),
            2 => (r32_ref, 0xFFFF_FFFF),
            _ => (r64_ref, u64::MAX),
        };
        let call = b.ins().call(f, &[mem_ptr, addr]);
        let raw = b.inst_results(call)[0];
        let val = if mask == u64::MAX {
            raw
        } else {
            b.ins().band_imm(raw, mask as i64)
        };
        store_v64(b, cpu_ptr, rt, false, val);
        store_v64(b, cpu_ptr, rt, true, zero);
    } else {
        let lo = load_v64(b, cpu_ptr, rt, false);
        let f = match size {
            0 => w8_ref,
            1 => w16_ref,
            2 => w32_ref,
            _ => w64_ref,
        };
        b.ins().call(f, &[mem_ptr, addr, lo]);
    }
}

fn emit_ld1_st1(
    b: &mut FunctionBuilder,
    cpu_ptr: cranelift_codegen::ir::Value,
    mem_ptr: cranelift_codegen::ir::Value,
    addr: cranelift_codegen::ir::Value,
    is_load: bool,
    q: bool,
    rt: usize,
    r64_ref: cranelift_codegen::ir::FuncRef,
    w64_ref: cranelift_codegen::ir::FuncRef,
) {
    if is_load {
        let c1 = b.ins().call(r64_ref, &[mem_ptr, addr]);
        let lo = b.inst_results(c1)[0];
        let hi = if q {
            let a8 = b.ins().iadd_imm(addr, 8);
            let c2 = b.ins().call(r64_ref, &[mem_ptr, a8]);
            b.inst_results(c2)[0]
        } else {
            b.ins().iconst(types::I64, 0)
        };
        store_v64(b, cpu_ptr, rt, false, lo);
        store_v64(b, cpu_ptr, rt, true, hi);
    } else {
        let lo = load_v64(b, cpu_ptr, rt, false);
        b.ins().call(w64_ref, &[mem_ptr, addr, lo]);
        if q {
            let hi = load_v64(b, cpu_ptr, rt, true);
            let a8 = b.ins().iadd_imm(addr, 8);
            b.ins().call(w64_ref, &[mem_ptr, a8, hi]);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_neon_arith(
    b: &mut FunctionBuilder,
    cpu_ptr: cranelift_codegen::ir::Value,
    u: bool,
    opcode: u32,
    size: u32,
    q: bool,
    rn: usize,
    rm: usize,
    rd: usize,
) -> bool {
    let is_add = !u && opcode == 0b10000;
    let is_sub = u && opcode == 0b10000;
    let is_mul = !u && opcode == 0b10011;
    if !(is_add || is_sub || is_mul) {
        return false;
    }
    if size == 3 && (!q || is_mul) {
        return false;
    }
    let eb = 8u32 << size;
    let lanes = if eb == 64 { 1usize } else { (64 / eb) as usize };
    let mask = if eb >= 64 { u64::MAX } else { (1u64 << eb) - 1 };
    for half in 0..2usize {
        if half == 1 && !q {
            let z = b.ins().iconst(types::I64, 0);
            store_v64(b, cpu_ptr, rd, true, z);
            continue;
        }
        let a = load_v64(b, cpu_ptr, rn, half == 1);
        let c = load_v64(b, cpu_ptr, rm, half == 1);
        let mut acc: Option<cranelift_codegen::ir::Value> = None;
        for lane in 0..lanes {
            let sh = (lane as u32) * eb;
            let av = if sh == 0 {
                a
            } else {
                b.ins().ushr_imm(a, sh as i64)
            };
            let cv = if sh == 0 {
                c
            } else {
                b.ins().ushr_imm(c, sh as i64)
            };
            let av = if eb == 64 {
                av
            } else {
                b.ins().band_imm(av, mask as i64)
            };
            let cv = if eb == 64 {
                cv
            } else {
                b.ins().band_imm(cv, mask as i64)
            };
            let mut rv = if is_add {
                b.ins().iadd(av, cv)
            } else if is_sub {
                b.ins().isub(av, cv)
            } else {
                b.ins().imul(av, cv)
            };
            if eb != 64 {
                rv = b.ins().band_imm(rv, mask as i64);
            }
            if sh != 0 {
                rv = b.ins().ishl_imm(rv, sh as i64);
            }
            acc = Some(match acc {
                None => rv,
                Some(prev) => b.ins().bor(prev, rv),
            });
        }
        store_v64(b, cpu_ptr, rd, half == 1, acc.unwrap());
    }
    true
}

fn emit_neon_logical(
    b: &mut FunctionBuilder,
    cpu_ptr: cranelift_codegen::ir::Value,
    u: bool,
    size: u32,
    q: bool,
    rn: usize,
    rm: usize,
    rd: usize,
) -> bool {
    let op: u32 = match (u, size) {
        (false, 0) => 0, // AND
        (false, 1) => 1, // BIC
        (false, 2) => 2, // ORR
        (false, 3) => 3, // ORN
        (true, 0) => 4,  // EOR
        _ => return false,
    };
    for half in 0..2usize {
        if half == 1 && !q {
            let z = b.ins().iconst(types::I64, 0);
            store_v64(b, cpu_ptr, rd, true, z);
            continue;
        }
        let a = load_v64(b, cpu_ptr, rn, half == 1);
        let c = load_v64(b, cpu_ptr, rm, half == 1);
        let r = match op {
            0 => b.ins().band(a, c),
            1 => {
                let nc = b.ins().bnot(c);
                b.ins().band(a, nc)
            }
            2 => b.ins().bor(a, c),
            3 => {
                let nc = b.ins().bnot(c);
                b.ins().bor(a, nc)
            }
            _ => b.ins().bxor(a, c),
        };
        store_v64(b, cpu_ptr, rd, half == 1, r);
    }
    true
}

fn emit_neon_dup(
    b: &mut FunctionBuilder,
    cpu_ptr: cranelift_codegen::ir::Value,
    q: bool,
    imm5: u32,
    rn: usize,
    rd: usize,
) -> bool {
    let eb = match imm5 {
        1 => 8u32,
        2 => 16,
        4 => 32,
        8 => 64,
        _ => return false,
    };
    let src = load_reg(b, cpu_ptr, rn, eb == 64);
    let elem = if eb == 64 {
        src
    } else {
        b.ins().band_imm(src, ((1u64 << eb) - 1) as i64)
    };
    let lo = match eb {
        8 => {
            let m = b
                .ins()
                .iconst(types::I64, 0x0101_0101_0101_0101i64);
            b.ins().imul(elem, m)
        }
        16 => {
            let m = b
                .ins()
                .iconst(types::I64, 0x0001_0001_0001_0001i64);
            b.ins().imul(elem, m)
        }
        32 => {
            let s = b.ins().ishl_imm(elem, 32);
            b.ins().bor(elem, s)
        }
        _ => elem,
    };
    let zero = b.ins().iconst(types::I64, 0);
    store_v64(b, cpu_ptr, rd, false, lo);
    store_v64(b, cpu_ptr, rd, true, if q { lo } else { zero });
    true
}

fn decode_bitmask_imm(n: u32, imms: u32, immr: u32, is_64: bool) -> Option<u64> {
    let combined = (n << 6) | ((!imms) & 0x3F);
    if combined == 0 {
        return None;
    }
    let len = 31 - combined.leading_zeros();
    if len < 1 {
        return None;
    }
    let width = if is_64 { 64u32 } else { 32u32 };
    let esize = 1u32 << len;
    if esize > width {
        return None;
    }
    let levels = esize - 1;
    let s = imms & levels;
    let r = immr & levels;
    let base = if s + 1 >= 64 {
        u64::MAX
    } else {
        (1u64 << (s + 1)) - 1
    };
    let emask = if esize >= 64 {
        u64::MAX
    } else {
        (1u64 << esize) - 1
    };
    let welem = base & emask;
    let rotated = if r == 0 {
        welem
    } else {
        ((welem >> r) | (welem << (esize - r))) & emask
    };
    let mut val = 0u64;
    let mut shift = 0u32;
    while shift < width {
        val |= rotated << shift;
        shift += esize;
    }
    Some(val)
}

fn emit_shift_value(
    b: &mut FunctionBuilder,
    val: cranelift_codegen::ir::Value,
    shift_type: u32,
    amount: i64,
    is_64: bool,
) -> cranelift_codegen::ir::Value {
    if amount == 0 {
        return val;
    }
    match shift_type {
        0 => {
            let sh = b.ins().iconst(types::I64, amount);
            let r = b.ins().ishl(val, sh);
            if is_64 {
                r
            } else {
                b.ins().band_imm(r, 0xFFFF_FFFF)
            }
        }
        1 => {
            let sh = b.ins().iconst(types::I64, amount);
            b.ins().ushr(val, sh)
        }
        2 => {
            let s = if is_64 {
                val
            } else {
                let v32 = b.ins().ireduce(types::I32, val);
                b.ins().sextend(types::I64, v32)
            };
            let sh = b.ins().iconst(types::I64, amount);
            let r = b.ins().sshr(s, sh);
            if is_64 {
                r
            } else {
                b.ins().band_imm(r, 0xFFFF_FFFF)
            }
        }
        _ => {
            if is_64 {
                let sh = b.ins().iconst(types::I64, amount);
                b.ins().rotr(val, sh)
            } else {
                let v32 = b.ins().ireduce(types::I32, val);
                let sh = b.ins().iconst(types::I32, amount);
                let r = b.ins().rotr(v32, sh);
                b.ins().uextend(types::I64, r)
            }
        }
    }
}

fn emit_bitfield(
    b: &mut FunctionBuilder,
    src: cranelift_codegen::ir::Value,
    dst: cranelift_codegen::ir::Value,
    immr: u32,
    imms: u32,
    opc: u32,
    is_64: bool,
) -> cranelift_codegen::ir::Value {
    let width = if is_64 { 64u32 } else { 32u32 };
    let mask_w = |w: u32| -> u64 {
        if w >= 64 {
            u64::MAX
        } else {
            (1u64 << w) - 1
        }
    };
    match opc {
        0 => {
            // SBFM
            if imms >= immr {
                let w = imms - immr + 1;
                let shifted = b.ins().ushr_imm(src, immr as i64);
                let masked = if w >= 64 {
                    shifted
                } else {
                    b.ins().band_imm(shifted, mask_w(w) as i64)
                };
                if w >= 64 {
                    masked
                } else {
                    let sl = b.ins().ishl_imm(masked, (64 - w) as i64);
                    let sr = b.ins().sshr_imm(sl, (64 - w) as i64);
                    if is_64 {
                        sr
                    } else {
                        b.ins().band_imm(sr, 0xFFFF_FFFF)
                    }
                }
            } else {
                let w = imms + 1;
                let low = b.ins().band_imm(src, mask_w(w) as i64);
                let sext = if w >= 64 {
                    low
                } else {
                    let sl = b.ins().ishl_imm(low, (64 - w) as i64);
                    b.ins().sshr_imm(sl, (64 - w) as i64)
                };
                let sh = width - immr;
                let res = b.ins().ishl_imm(sext, sh as i64);
                if is_64 {
                    res
                } else {
                    b.ins().band_imm(res, 0xFFFF_FFFF)
                }
            }
        }
        1 => {
            // BFM
            let dst = if is_64 {
                dst
            } else {
                b.ins().band_imm(dst, 0xFFFF_FFFF)
            };
            let src = if is_64 {
                src
            } else {
                b.ins().band_imm(src, 0xFFFF_FFFF)
            };
            if imms < immr {
                let w = imms + 1;
                let lsb = width - immr;
                let field = b.ins().band_imm(src, mask_w(w) as i64);
                let field_shift = b.ins().ishl_imm(field, lsb as i64);
                let m = b.ins().iconst(types::I64, (mask_w(w) << lsb) as i64);
                let inv_m = b.ins().bnot(m);
                let keep = b.ins().band(inv_m, dst);
                let res = b.ins().bor(keep, field_shift);
                if is_64 {
                    res
                } else {
                    b.ins().band_imm(res, 0xFFFF_FFFF)
                }
            } else {
                let w = imms - immr + 1;
                let shifted = b.ins().ushr_imm(src, immr as i64);
                let field = b.ins().band_imm(shifted, mask_w(w) as i64);
                let m = b.ins().iconst(types::I64, mask_w(w) as i64);
                let inv_m = b.ins().bnot(m);
                let keep = b.ins().band(inv_m, dst);
                let res = b.ins().bor(keep, field);
                if is_64 {
                    res
                } else {
                    b.ins().band_imm(res, 0xFFFF_FFFF)
                }
            }
        }
        _ => {
            // UBFM
            if imms >= immr {
                let w = imms - immr + 1;
                let shifted = b.ins().ushr_imm(src, immr as i64);
                if w >= 64 {
                    shifted
                } else {
                    b.ins().band_imm(shifted, mask_w(w) as i64)
                }
            } else {
                let w = imms + 1;
                let low = b.ins().band_imm(src, mask_w(w) as i64);
                let sh = width - immr;
                let res = b.ins().ishl_imm(low, sh as i64);
                if is_64 {
                    res
                } else {
                    b.ins().band_imm(res, 0xFFFF_FFFF)
                }
            }
        }
    }
}

fn emit_ldr_str_opc(
    b: &mut FunctionBuilder,
    cpu_ptr: cranelift_codegen::ir::Value,
    mem_ptr: cranelift_codegen::ir::Value,
    addr: cranelift_codegen::ir::Value,
    size: u32,
    opc: u32,
    rt: usize,
    r8_ref: cranelift_codegen::ir::FuncRef,
    r16_ref: cranelift_codegen::ir::FuncRef,
    r32_ref: cranelift_codegen::ir::FuncRef,
    r64_ref: cranelift_codegen::ir::FuncRef,
    w8_ref: cranelift_codegen::ir::FuncRef,
    w16_ref: cranelift_codegen::ir::FuncRef,
    w32_ref: cranelift_codegen::ir::FuncRef,
    w64_ref: cranelift_codegen::ir::FuncRef,
) {
    match opc {
        0 => {
            // STR
            let val = load_reg(b, cpu_ptr, rt, size == 3);
            let f = match size {
                0 => w8_ref,
                1 => w16_ref,
                2 => w32_ref,
                _ => w64_ref,
            };
            b.ins().call(f, &[mem_ptr, addr, val]);
        }
        1 => {
            // LDR unsigned
            let f = match size {
                0 => r8_ref,
                1 => r16_ref,
                2 => r32_ref,
                _ => r64_ref,
            };
            let call = b.ins().call(f, &[mem_ptr, addr]);
            let val = b.inst_results(call)[0];
            store_reg(b, cpu_ptr, rt, val, size == 3);
        }
        2 | 3 => {
            // Signed load: opc==2 -> 64-bit dest (LDRSB/LDRSH/LDRSW X), opc==3 -> 32-bit dest (LDRSB/LDRSH W)
            let f = match size {
                0 => r8_ref,
                1 => r16_ref,
                _ => r32_ref,
            };
            let call = b.ins().call(f, &[mem_ptr, addr]);
            let raw = b.inst_results(call)[0];
            let s_val = match size {
                0 => {
                    let v8 = b.ins().ireduce(types::I8, raw);
                    b.ins().sextend(types::I64, v8)
                }
                1 => {
                    let v16 = b.ins().ireduce(types::I16, raw);
                    b.ins().sextend(types::I64, v16)
                }
                _ => {
                    let v32 = b.ins().ireduce(types::I32, raw);
                    b.ins().sextend(types::I64, v32)
                }
            };
            store_reg(b, cpu_ptr, rt, s_val, opc == 2);
        }
        _ => {}
    }
}

fn eval_cond(
    b: &mut FunctionBuilder,
    nzcv: cranelift_codegen::ir::Value,
    cond: u8,
) -> cranelift_codegen::ir::Value {
    let n = b.ins().ushr_imm(nzcv, 31);
    let z_s = b.ins().ushr_imm(nzcv, 30);
    let z = b.ins().band_imm(z_s, 1);
    let c_s = b.ins().ushr_imm(nzcv, 29);
    let c = b.ins().band_imm(c_s, 1);
    let v_s = b.ins().ushr_imm(nzcv, 28);
    let v = b.ins().band_imm(v_s, 1);
    let one = b.ins().iconst(types::I32, 1);
    let n_eq_1 = b.ins().icmp(IntCC::Equal, n, one);
    let n_eq_0 = b.ins().icmp_imm(IntCC::Equal, n, 0);
    let v_eq_1 = b.ins().icmp(IntCC::Equal, v, one);
    let v_eq_0 = b.ins().icmp_imm(IntCC::Equal, v, 0);
    let z_eq_1 = b.ins().icmp(IntCC::Equal, z, one);
    let z_eq_0 = b.ins().icmp_imm(IntCC::Equal, z, 0);
    let c_eq_1 = b.ins().icmp(IntCC::Equal, c, one);
    let c_eq_0 = b.ins().icmp_imm(IntCC::Equal, c, 0);
    let n_eq_v = b.ins().icmp(IntCC::Equal, n, v);
    let n_ne_v = b.ins().icmp(IntCC::NotEqual, n, v);

    match cond {
        0x0 => z_eq_1, // EQ
        0x1 => z_eq_0, // NE
        0x2 => c_eq_1, // CS / HS
        0x3 => c_eq_0, // CC / LO
        0x4 => n_eq_1, // MI
        0x5 => n_eq_0, // PL
        0x6 => v_eq_1, // VS
        0x7 => v_eq_0, // VC
        0x8 => b.ins().band(c_eq_1, z_eq_0), // HI
        0x9 => b.ins().bor(c_eq_0, z_eq_1),  // LS
        0xA => n_eq_v, // GE
        0xB => n_ne_v, // LT
        0xC => b.ins().band(z_eq_0, n_eq_v), // GT
        0xD => b.ins().bor(z_eq_1, n_ne_v),  // LE
        _ => b.ins().icmp_imm(IntCC::Equal, one, 1), // AL
    }
}

/// Optional C++ Dynarmic hybrid backend (enabled via `--features dynarmic-ffi`).
#[cfg(feature = "dynarmic-ffi")]
pub mod dynarmic {
    use super::{Arm64Backend, Arm64CpuState, RunStats};
    use crate::angle_gles::AngleGles;
    use crate::gpu_hw::HardwareGpu;
    use crate::hle_thunks::HleRegistry;
    use crate::memory::{GuestMemory, EXIT_SENTINEL_VA};
    use crate::syscall_bionic::BionicSyscalls;
    use anyhow::Result;
    use std::ffi::c_void;

    #[repr(C)]
    pub struct M8DynarmicHandle(c_void);

    #[repr(C)]
    pub struct M8ExclusiveMonitor(c_void);

    #[repr(C)]
    pub struct M8MemoryCallbacks {
        pub ctx: *mut c_void,
        pub read_u8: extern "C" fn(*mut c_void, u64) -> u8,
        pub read_u32: extern "C" fn(*mut c_void, u64) -> u32,
        pub read_u64: extern "C" fn(*mut c_void, u64) -> u64,
        pub write_u8: extern "C" fn(*mut c_void, u64, u8),
        pub write_u32: extern "C" fn(*mut c_void, u64, u32),
        pub write_u64: extern "C" fn(*mut c_void, u64, u64),
        pub call_svc: extern "C" fn(*mut c_void, u32),
    }

    extern "C" {
        pub fn m8_dynarmic_create(callbacks: *const M8MemoryCallbacks) -> *mut M8DynarmicHandle;
        pub fn m8_dynarmic_create_with_monitor(
            callbacks: *const M8MemoryCallbacks,
            monitor: *mut M8ExclusiveMonitor,
        ) -> *mut M8DynarmicHandle;
        pub fn m8_dynarmic_destroy(handle: *mut M8DynarmicHandle);
        pub fn m8_dynarmic_run(
            handle: *mut M8DynarmicHandle,
            cpu: *mut Arm64CpuState,
            max_cycles: u64,
        ) -> u64;
        pub fn m8_exclusive_monitor_create(max_cores: u32) -> *mut M8ExclusiveMonitor;
        pub fn m8_exclusive_monitor_retain(monitor: *mut M8ExclusiveMonitor);
        pub fn m8_exclusive_monitor_release(monitor: *mut M8ExclusiveMonitor);
        pub fn m8_exclusive_monitor_processor_count(monitor: *mut M8ExclusiveMonitor) -> u32;
    }

    /// Shared Dynarmic `ExclusiveMonitor` spanning multiple guest cores.
    ///
    /// Clones retain the same underlying C++ monitor, so every
    /// [`DynarmicBackend`] built from it gets a unique processor id and shares
    /// reservation state with the other cores.
    pub struct SharedExclusiveMonitor {
        ptr: *mut M8ExclusiveMonitor,
    }

    unsafe impl Send for SharedExclusiveMonitor {}
    unsafe impl Sync for SharedExclusiveMonitor {}

    impl SharedExclusiveMonitor {
        pub fn new(max_cores: u32) -> Result<Self> {
            let ptr = unsafe { m8_exclusive_monitor_create(max_cores.max(1)) };
            anyhow::ensure!(!ptr.is_null(), "m8_exclusive_monitor_create returned null");
            Ok(Self { ptr })
        }

        pub fn processor_count(&self) -> u32 {
            unsafe { m8_exclusive_monitor_processor_count(self.ptr) }
        }

        pub(crate) fn as_ptr(&self) -> *mut M8ExclusiveMonitor {
            self.ptr
        }
    }

    impl Clone for SharedExclusiveMonitor {
        fn clone(&self) -> Self {
            unsafe { m8_exclusive_monitor_retain(self.ptr) };
            Self { ptr: self.ptr }
        }
    }

    impl Drop for SharedExclusiveMonitor {
        fn drop(&mut self) {
            unsafe { m8_exclusive_monitor_release(self.ptr) };
        }
    }

    struct CallbackCtx {
        mem: *mut GuestMemory,
        svc_pending: bool,
    }

    extern "C" fn cb_read_u8(ctx: *mut c_void, va: u64) -> u8 {
        unsafe { (*(*(ctx as *mut CallbackCtx)).mem).read_u8(va).unwrap_or(0) }
    }
    extern "C" fn cb_read_u32(ctx: *mut c_void, va: u64) -> u32 {
        unsafe { (*(*(ctx as *mut CallbackCtx)).mem).read_u32(va).unwrap_or(0) }
    }
    extern "C" fn cb_read_u64(ctx: *mut c_void, va: u64) -> u64 {
        unsafe { (*(*(ctx as *mut CallbackCtx)).mem).read_u64(va).unwrap_or(0) }
    }
    extern "C" fn cb_write_u8(ctx: *mut c_void, va: u64, val: u8) {
        unsafe {
            let _ = (*(*(ctx as *mut CallbackCtx)).mem).write_u8(va, val);
        }
    }
    extern "C" fn cb_write_u32(ctx: *mut c_void, va: u64, val: u32) {
        unsafe {
            let _ = (*(*(ctx as *mut CallbackCtx)).mem).write_u32(va, val);
        }
    }
    extern "C" fn cb_write_u64(ctx: *mut c_void, va: u64, val: u64) {
        unsafe {
            let _ = (*(*(ctx as *mut CallbackCtx)).mem).write_u64(va, val);
        }
    }
    extern "C" fn cb_svc(ctx: *mut c_void, _swi: u32) {
        unsafe {
            (*(ctx as *mut CallbackCtx)).svc_pending = true;
        }
    }

    pub struct DynarmicBackend {
        ctx: Box<CallbackCtx>,
        handle: *mut M8DynarmicHandle,
    }

    impl DynarmicBackend {
        fn make_callbacks(ctx: &mut Box<CallbackCtx>) -> M8MemoryCallbacks {
            M8MemoryCallbacks {
                ctx: (&mut **ctx as *mut CallbackCtx) as *mut c_void,
                read_u8: cb_read_u8,
                read_u32: cb_read_u32,
                read_u64: cb_read_u64,
                write_u8: cb_write_u8,
                write_u32: cb_write_u32,
                write_u64: cb_write_u64,
                call_svc: cb_svc,
            }
        }

        /// Create a backend with its own single-core exclusive monitor.
        pub fn new() -> Result<Self> {
            let mut ctx = Box::new(CallbackCtx {
                mem: std::ptr::null_mut(),
                svc_pending: false,
            });
            let cbs = Self::make_callbacks(&mut ctx);
            let handle = unsafe { m8_dynarmic_create(&cbs) };
            anyhow::ensure!(!handle.is_null(), "m8_dynarmic_create returned null");
            Ok(Self { ctx, handle })
        }

        /// Create a backend attached to a shared multi-core exclusive monitor.
        pub fn with_monitor(monitor: &SharedExclusiveMonitor) -> Result<Self> {
            let mut ctx = Box::new(CallbackCtx {
                mem: std::ptr::null_mut(),
                svc_pending: false,
            });
            let cbs = Self::make_callbacks(&mut ctx);
            let handle = unsafe { m8_dynarmic_create_with_monitor(&cbs, monitor.as_ptr()) };
            anyhow::ensure!(!handle.is_null(), "m8_dynarmic_create_with_monitor returned null");
            Ok(Self { ctx, handle })
        }
    }

    impl Drop for DynarmicBackend {
        fn drop(&mut self) {
            unsafe { m8_dynarmic_destroy(self.handle) };
        }
    }

    impl Arm64Backend for DynarmicBackend {
        fn run(
            &mut self,
            cpu: &mut Arm64CpuState,
            mem: &mut GuestMemory,
            syscalls: &mut BionicSyscalls,
            hle: &mut HleRegistry,
            mut gpu: Option<&mut HardwareGpu>,
            mut angle: Option<&mut AngleGles>,
            max_blocks: u64,
        ) -> Result<RunStats> {
            let mut steps = 0u64;
            let start_svc = syscalls.syscall_count;
            let start_hle = hle.call_count;
            self.ctx.mem = mem as *mut GuestMemory;

            while cpu.halted == 0 && cpu.pc != EXIT_SENTINEL_VA && steps < max_blocks {
                if GuestMemory::is_hle_trampoline(cpu.pc) {
                    let sym = mem
                        .lookup_hle_symbol(cpu.pc)
                        .map(|s| s.to_string())
                        .ok_or_else(|| anyhow::anyhow!("unknown HLE trampoline at {:#x}", cpu.pc))?;
                    hle.dispatch(&sym, cpu, mem, gpu.as_deref_mut(), angle.as_deref_mut());
                    if let Some((tid, retval_out)) = hle.pending_join.take() {
                        if let Some((entry_va, arg)) = hle.pthread.take_runnable(tid) {
                            let saved_cpu = cpu.clone();
                            let child_stack_size = 0x10000u64;
                            let child_stack_base = mem.mmap(
                                0,
                                child_stack_size,
                                crate::memory::PROT_READ | crate::memory::PROT_WRITE,
                            )?;
                            let mut worker_cpu = Arm64CpuState::default();
                            worker_cpu.pc = entry_va;
                            worker_cpu.sp = (child_stack_base + child_stack_size) & !0xFu64;
                            worker_cpu.x[0] = arg;
                            worker_cpu.x[30] = EXIT_SENTINEL_VA;
                            worker_cpu.core_id = tid;
                            self.run(
                                &mut worker_cpu,
                                mem,
                                syscalls,
                                hle,
                                gpu.as_deref_mut(),
                                angle.as_deref_mut(),
                                50_000,
                            )?;
                            let retval = worker_cpu.x[0];
                            hle.pthread.finish_thread(tid, retval);
                            *cpu = saved_cpu;
                            if retval_out != 0 {
                                let _ = mem.write_u64(retval_out, retval);
                            }
                            cpu.x[0] = 0;
                            self.ctx.mem = mem as *mut GuestMemory;
                        }
                    }
                    cpu.pc = cpu.x[30];
                    steps += 1;
                    continue;
                }
                self.ctx.svc_pending = false;
                let _ = unsafe { m8_dynarmic_run(self.handle, cpu as *mut Arm64CpuState, 100_000) };
                steps += 1;
                if self.ctx.svc_pending {
                    syscalls.handle(cpu, mem);
                }
            }
            self.ctx.mem = std::ptr::null_mut();
            Ok(RunStats {
                blocks_executed: steps,
                blocks_compiled: 0,
                syscalls: syscalls.syscall_count - start_svc,
                hle_calls: hle.call_count - start_hle,
            })
        }
    }
}
