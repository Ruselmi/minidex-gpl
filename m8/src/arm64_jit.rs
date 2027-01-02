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
use cranelift_codegen::ir::condcodes::IntCC;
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
        }
    }
}

const OFF_X: i32 = 0;
const OFF_SP: i32 = 31 * 8;
const OFF_PC: i32 = OFF_SP + 8;
const OFF_NZCV: i32 = OFF_PC + 8;
const OFF_HALTED: i32 = OFF_NZCV + 4;

type CompiledBlockFn = unsafe extern "C" fn(*mut Arm64CpuState, *mut GuestMemory) -> u64;

unsafe extern "C" fn host_mem_read_u64(mem: *mut GuestMemory, va: u64) -> u64 {
    (*mem).read_u64(va).unwrap_or(0)
}
unsafe extern "C" fn host_mem_read_u32(mem: *mut GuestMemory, va: u64) -> u64 {
    (*mem).read_u32(va).unwrap_or(0) as u64
}
unsafe extern "C" fn host_mem_write_u64(mem: *mut GuestMemory, va: u64, val: u64) {
    let _ = (*mem).write_u64(va, val);
}
unsafe extern "C" fn host_mem_write_u32(mem: *mut GuestMemory, va: u64, val: u64) {
    let _ = (*mem).write_u32(va, val as u32);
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
        builder.symbol("host_mem_write_u64", host_mem_write_u64 as *const u8);
        builder.symbol("host_mem_write_u32", host_mem_write_u32 as *const u8);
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

        let r64_ref = self.module.declare_func_in_func(fn_read64, &mut ctx.func);
        let r32_ref = self.module.declare_func_in_func(fn_read32, &mut ctx.func);
        let w64_ref = self.module.declare_func_in_func(fn_write64, &mut ctx.func);
        let w32_ref = self.module.declare_func_in_func(fn_write32, &mut ctx.func);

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

                // Logical (shifted register): AND / ORR / EOR / ANDS (covers MOV Xd, Xm)
                if (insn & 0x1F00_0000) == 0x0A00_0000 {
                    let is_64 = (insn >> 31) != 0;
                    let opc = (insn >> 29) & 3;
                    let rm = ((insn >> 16) & 31) as usize;
                    let rn = ((insn >> 5) & 31) as usize;
                    let rd = (insn & 31) as usize;
                    let lhs = load_reg(&mut b, cpu_ptr, rn, is_64);
                    let rhs = load_reg(&mut b, cpu_ptr, rm, is_64);
                    let res = match opc {
                        0 | 3 => b.ins().band(lhs, rhs),
                        1 => b.ins().bor(lhs, rhs),
                        2 => b.ins().bxor(lhs, rhs),
                        _ => unreachable!(),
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

                // LDR/STR (unsigned offset, 32-bit & 64-bit)
                if (insn & 0x3B00_0000) == 0x3900_0000 {
                    let size = (insn >> 30) & 3;
                    let is_load = ((insn >> 22) & 1) != 0;
                    let imm12 = ((insn >> 10) & 0xFFF) as i64;
                    let rn = ((insn >> 5) & 31) as usize;
                    let rt = (insn & 31) as usize;
                    if size == 2 || size == 3 {
                        let scale = if size == 3 { 8 } else { 4 };
                        let base = if rn == 31 {
                            b.ins().load(types::I64, MemFlags::trusted(), cpu_ptr, OFF_SP)
                        } else {
                            load_reg(&mut b, cpu_ptr, rn, true)
                        };
                        let off = b.ins().iconst(types::I64, imm12 * scale);
                        let addr = b.ins().iadd(base, off);
                        if is_load {
                            let f = if size == 3 { r64_ref } else { r32_ref };
                            let call = b.ins().call(f, &[mem_ptr, addr]);
                            let val = b.inst_results(call)[0];
                            store_reg(&mut b, cpu_ptr, rt, val, size == 3);
                        } else {
                            let val = load_reg(&mut b, cpu_ptr, rt, size == 3);
                            let f = if size == 3 { w64_ref } else { w32_ref };
                            b.ins().call(f, &[mem_ptr, addr, val]);
                        }
                        cur_pc = next_pc;
                        continue;
                    }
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
                    if is_64 && (1..=3).contains(&mode) {
                        let off_bytes = imm7 * 8;
                        let base = if rn == 31 {
                            b.ins().load(types::I64, MemFlags::trusted(), cpu_ptr, OFF_SP)
                        } else {
                            load_reg(&mut b, cpu_ptr, rn, true)
                        };
                        let off_v = b.ins().iconst(types::I64, off_bytes);
                        let wb_addr = b.ins().iadd(base, off_v);
                        let access_addr = if mode == 1 { base } else { wb_addr };
                        let eight = b.ins().iconst(types::I64, 8);
                        let addr2 = b.ins().iadd(access_addr, eight);

                        if is_load {
                            let c1 = b.ins().call(r64_ref, &[mem_ptr, access_addr]);
                            let v1 = b.inst_results(c1)[0];
                            let c2 = b.ins().call(r64_ref, &[mem_ptr, addr2]);
                            let v2 = b.inst_results(c2)[0];
                            store_reg(&mut b, cpu_ptr, rt1, v1, true);
                            store_reg(&mut b, cpu_ptr, rt2, v2, true);
                        } else {
                            let v1 = load_reg(&mut b, cpu_ptr, rt1, true);
                            let v2 = load_reg(&mut b, cpu_ptr, rt2, true);
                            b.ins().call(w64_ref, &[mem_ptr, access_addr, v1]);
                            b.ins().call(w64_ref, &[mem_ptr, addr2, v2]);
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
    let raw = if is_sub {
        b.ins().isub(lhs, rhs)
    } else {
        b.ins().iadd(lhs, rhs)
    };
    let res = if is_64 {
        raw
    } else {
        b.ins().band_imm(raw, 0xFFFF_FFFF)
    };
    if set_flags {
        let zero = b.ins().iconst(types::I64, 0);
        let z = b.ins().icmp(IntCC::Equal, res, zero);
        let n = if is_64 {
            b.ins().icmp(IntCC::SignedLessThan, res, zero)
        } else {
            let bit31 = b.ins().ushr_imm(res, 31);
            b.ins().icmp_imm(IntCC::NotEqual, bit31, 0)
        };
        let (c, v) = if is_sub {
            // For SUB/CMP: C = 1 when unsigned lhs >= rhs
            let c_b = b.ins().icmp(IntCC::UnsignedGreaterThanOrEqual, lhs, rhs);
            let sl = b.ins().icmp(IntCC::SignedLessThan, lhs, rhs);
            let ne_n = b.ins().bxor(n, sl);
            (c_b, ne_n)
        } else {
            let c_b = b.ins().icmp(IntCC::UnsignedLessThan, res, lhs);
            let f_b = b.ins().iconst(types::I8, 0);
            let v_b = b.ins().icmp_imm(IntCC::NotEqual, f_b, 0);
            (c_b, v_b)
        };
        let n32 = b.ins().uextend(types::I32, n);
        let z32 = b.ins().uextend(types::I32, z);
        let c32 = b.ins().uextend(types::I32, c);
        let v32 = b.ins().uextend(types::I32, v);
        let mut nzcv = b.ins().ishl_imm(n32, 31);
        let zs = b.ins().ishl_imm(z32, 30);
        let cs = b.ins().ishl_imm(c32, 29);
        let vs = b.ins().ishl_imm(v32, 28);
        nzcv = b.ins().bor(nzcv, zs);
        nzcv = b.ins().bor(nzcv, cs);
        nzcv = b.ins().bor(nzcv, vs);
        b.ins().store(MemFlags::trusted(), nzcv, cpu_ptr, OFF_NZCV);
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
        0xA => n_eq_v, // GE
        0xB => n_ne_v, // LT
        0xC => {
            let gt = b.ins().band(z_eq_0, n_eq_v);
            gt
        } // GT
        0xD => {
            let le = b.ins().bor(z_eq_1, n_ne_v);
            le
        } // LE
        _ => b.ins().icmp_imm(IntCC::Equal, one, 1), // AL
    }
}

/// Optional C++ Dynarmic hybrid backend (enabled via `--features dynarmic-ffi`).
#[cfg(feature = "dynarmic-ffi")]
pub mod dynarmic {
    use super::Arm64CpuState;
    use std::ffi::c_void;

    #[repr(C)]
    pub struct M8DynarmicHandle(c_void);

    extern "C" {
        pub fn m8_dynarmic_create(mem_ctx: *mut c_void) -> *mut M8DynarmicHandle;
        pub fn m8_dynarmic_destroy(handle: *mut M8DynarmicHandle);
        pub fn m8_dynarmic_run(
            handle: *mut M8DynarmicHandle,
            cpu: *mut Arm64CpuState,
            max_cycles: u64,
        ) -> u64;
    }
}
