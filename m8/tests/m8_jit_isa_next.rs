// SPDX-License-Identifier: GPL-3.0-or-later
#![allow(dead_code)]
//! Hand-encoded AArch64 programs exercising the Cranelift JIT ISA coverage
//! added in the "ISA next" pass: FP32/FP64 scalar arithmetic/convert/compare,
//! NEON basics (add/sub/mul/dup/ld1/st1/mov), atomics (CAS/LDXR/STXR/DMB),
//! signed loads, ADC/SBC/CLZ/RBIT, logical/bitfield aliases, and branch forms.
use minidex_m8::memory::{EXIT_SENTINEL_VA, PROT_EXEC, PROT_READ, PROT_WRITE};
use minidex_m8::M8Runtime;

fn emit_code(rt: &mut M8Runtime, va: u64, insns: &[u32]) {
    let mut bytes = Vec::with_capacity(insns.len() * 4);
    for &w in insns {
        bytes.extend_from_slice(&w.to_le_bytes());
    }
    rt.mem
        .alloc_at(va, bytes.len() as u64, PROT_READ | PROT_EXEC)
        .unwrap();
    rt.mem.write_bytes(va, &bytes).unwrap();
}

fn movz64(rd: u32, imm16: u16, hw: u32) -> u32 {
    0xD280_0000 | (hw << 21) | ((imm16 as u32) << 5) | rd
}
fn movk64(rd: u32, imm16: u16, hw: u32) -> u32 {
    0xF280_0000 | (hw << 21) | ((imm16 as u32) << 5) | rd
}
fn add_reg64(rd: u32, rn: u32, rm: u32) -> u32 {
    0x8B00_0000 | (rm << 16) | (rn << 5) | rd
}
fn add_imm64(rd: u32, rn: u32, imm: u32) -> u32 {
    0x9100_0000 | (imm << 10) | (rn << 5) | rd
}
fn cmp_imm64(rn: u32, imm: u32) -> u32 {
    0xF100_001F | (imm << 10) | (rn << 5)
}
fn orr_mov64(rd: u32, rm: u32) -> u32 {
    0xAA00_03E0 | (rm << 16) | rd
}
fn ret() -> u32 {
    0xD65F_03C0
}
fn cset64(rd: u32, cond: u32) -> u32 {
    0x9A9F_07E0 | ((cond ^ 1) << 12) | rd
}
fn b_cond(cond: u32, off_insns: i32) -> u32 {
    0x5400_0000 | (((off_insns as u32) & 0x7_FFFF) << 5) | cond
}
fn b_uncond(off_insns: i32) -> u32 {
    0x1400_0000 | ((off_insns as u32) & 0x03FF_FFFF)
}
fn bl_imm(off_insns: i32) -> u32 {
    0x9400_0000 | ((off_insns as u32) & 0x03FF_FFFF)
}
fn cbz(rt: u32, is_64: bool, is_nz: bool, off_insns: i32) -> u32 {
    let base = if is_64 { 0xB400_0000 } else { 0x3400_0000 };
    base | ((is_nz as u32) << 24)
        | (((off_insns as u32) & 0x7_FFFF) << 5)
        | rt
}
fn tbz(rt: u32, bit: u32, is_nz: bool, off_insns: i32) -> u32 {
    let b5 = (bit >> 5) & 1;
    let b40 = bit & 0x1F;
    (b5 << 31)
        | ((is_nz as u32) << 24)
        | 0x3600_0000
        | (b40 << 19)
        | (((off_insns as u32) & 0x3FFF) << 5)
        | rt
}
fn adr(rd: u32, imm_bytes: i32) -> u32 {
    let imm = imm_bytes as u32 & 0x1F_FFFF;
    let immlo = imm & 3;
    let immhi = (imm >> 2) & 0x7_FFFF;
    0x1000_0000 | (immlo << 29) | (immhi << 5) | rd
}

// Scalar FP helpers (verified against clang/llvm-objdump for AArch64).
fn fmov_d_from_x(rd: u32, rn: u32) -> u32 {
    0x9E67_0000 | (rn << 5) | rd
}
fn fmov_x_from_d(rd: u32, rn: u32) -> u32 {
    0x9E66_0000 | (rn << 5) | rd
}
fn fmov_s_from_w(rd: u32, rn: u32) -> u32 {
    0x1E27_0000 | (rn << 5) | rd
}
fn fmov_w_from_s(rd: u32, rn: u32) -> u32 {
    0x1E26_0000 | (rn << 5) | rd
}
fn fadd_d(rd: u32, rn: u32, rm: u32) -> u32 {
    0x1E60_2800 | (rm << 16) | (rn << 5) | rd
}
fn fsub_d(rd: u32, rn: u32, rm: u32) -> u32 {
    0x1E60_3800 | (rm << 16) | (rn << 5) | rd
}
fn fmul_d(rd: u32, rn: u32, rm: u32) -> u32 {
    0x1E60_0800 | (rm << 16) | (rn << 5) | rd
}
fn fdiv_d(rd: u32, rn: u32, rm: u32) -> u32 {
    0x1E60_1800 | (rm << 16) | (rn << 5) | rd
}
fn fadd_s(rd: u32, rn: u32, rm: u32) -> u32 {
    0x1E20_2800 | (rm << 16) | (rn << 5) | rd
}
fn fsub_s(rd: u32, rn: u32, rm: u32) -> u32 {
    0x1E20_3800 | (rm << 16) | (rn << 5) | rd
}
fn fmul_s(rd: u32, rn: u32, rm: u32) -> u32 {
    0x1E20_0800 | (rm << 16) | (rn << 5) | rd
}
fn fdiv_s(rd: u32, rn: u32, rm: u32) -> u32 {
    0x1E20_1800 | (rm << 16) | (rn << 5) | rd
}
fn fmax_s(rd: u32, rn: u32, rm: u32) -> u32 {
    0x1E20_4800 | (rm << 16) | (rn << 5) | rd
}
fn fmin_s(rd: u32, rn: u32, rm: u32) -> u32 {
    0x1E20_5800 | (rm << 16) | (rn << 5) | rd
}
fn fneg_d(rd: u32, rn: u32) -> u32 {
    0x1E61_4000 | (rn << 5) | rd
}
fn fabs_d(rd: u32, rn: u32) -> u32 {
    0x1E60_C000 | (rn << 5) | rd
}
fn fsqrt_d(rd: u32, rn: u32) -> u32 {
    0x1E61_C000 | (rn << 5) | rd
}
fn fcvt_d_s(rd: u32, rn: u32) -> u32 {
    0x1E22_C000 | (rn << 5) | rd
}
fn fcvt_s_d(rd: u32, rn: u32) -> u32 {
    0x1E62_4000 | (rn << 5) | rd
}
fn scvtf_d_x(rd: u32, rn: u32) -> u32 {
    0x9E62_0000 | (rn << 5) | rd
}
fn ucvtf_d_x(rd: u32, rn: u32) -> u32 {
    0x9E63_0000 | (rn << 5) | rd
}
fn fcvtzs_x_d(rd: u32, rn: u32) -> u32 {
    0x9E78_0000 | (rn << 5) | rd
}
fn fcvtzu_x_d(rd: u32, rn: u32) -> u32 {
    0x9E79_0000 | (rn << 5) | rd
}
fn fcvtzs_w_s(rd: u32, rn: u32) -> u32 {
    0x1E38_0000 | (rn << 5) | rd
}
fn fcvtzu_w_s(rd: u32, rn: u32) -> u32 {
    0x1E39_0000 | (rn << 5) | rd
}
fn fcmp_d(rn: u32, rm: u32) -> u32 {
    0x1E60_2000 | (rm << 16) | (rn << 5)
}
fn fcmp_d_zero(rn: u32) -> u32 {
    0x1E60_2008 | (rn << 5)
}
fn fcmp_s(rn: u32, rm: u32) -> u32 {
    0x1E20_2000 | (rm << 16) | (rn << 5)
}
fn fmadd_d(rd: u32, rn: u32, rm: u32, ra: u32) -> u32 {
    0x1F40_0000 | (rm << 16) | (ra << 10) | (rn << 5) | rd
}
fn fmsub_d(rd: u32, rn: u32, rm: u32, ra: u32) -> u32 {
    0x1F40_8000 | (rm << 16) | (ra << 10) | (rn << 5) | rd
}
fn fnmadd_d(rd: u32, rn: u32, rm: u32, ra: u32) -> u32 {
    0x1F60_0000 | (rm << 16) | (ra << 10) | (rn << 5) | rd
}
fn fnmsub_d(rd: u32, rn: u32, rm: u32, ra: u32) -> u32 {
    0x1F60_8000 | (rm << 16) | (ra << 10) | (rn << 5) | rd
}
fn fmadd_s(rd: u32, rn: u32, rm: u32, ra: u32) -> u32 {
    0x1F00_0000 | (rm << 16) | (ra << 10) | (rn << 5) | rd
}
fn str_d_imm(rt: u32, rn: u32, off_bytes: u32) -> u32 {
    0xFD00_0000 | ((off_bytes / 8) << 10) | (rn << 5) | rt
}
fn ldr_d_imm(rt: u32, rn: u32, off_bytes: u32) -> u32 {
    0xFD40_0000 | ((off_bytes / 8) << 10) | (rn << 5) | rt
}
fn str_s_imm(rt: u32, rn: u32, off_bytes: u32) -> u32 {
    0xBD00_0000 | ((off_bytes / 4) << 10) | (rn << 5) | rt
}
fn ldr_s_imm(rt: u32, rn: u32, off_bytes: u32) -> u32 {
    0xBD40_0000 | ((off_bytes / 4) << 10) | (rn << 5) | rt
}

// NEON helpers.
fn neon_add(size: u32, q: bool, rd: u32, rn: u32, rm: u32) -> u32 {
    0x0E20_8400
        | ((q as u32) << 30)
        | (size << 22)
        | (rm << 16)
        | (rn << 5)
        | rd
}
fn neon_sub(size: u32, q: bool, rd: u32, rn: u32, rm: u32) -> u32 {
    neon_add(size, q, rd, rn, rm) | 0x2000_0000
}
fn neon_mul(size: u32, q: bool, rd: u32, rn: u32, rm: u32) -> u32 {
    0x0E20_9C00
        | ((q as u32) << 30)
        | (size << 22)
        | (rm << 16)
        | (rn << 5)
        | rd
}
fn neon_logical(u: bool, size: u32, q: bool, rd: u32, rn: u32, rm: u32) -> u32 {
    0x0E20_1C00
        | ((q as u32) << 30)
        | ((u as u32) << 29)
        | (size << 22)
        | (rm << 16)
        | (rn << 5)
        | rd
}
fn neon_dup_g(imm5: u32, q: bool, rd: u32, rn: u32) -> u32 {
    0x0E00_0C00 | ((q as u32) << 30) | (imm5 << 16) | (rn << 5) | rd
}
fn ld1_st1(is_load: bool, q: bool, rt: u32, rn: u32) -> u32 {
    0x0C00_7000 | ((q as u32) << 30) | ((is_load as u32) << 22) | (rn << 5) | rt
}
fn ld1_st1_post(
    is_load: bool,
    q: bool,
    pre: bool,
    rm: u32,
    rt: u32,
    rn: u32,
) -> u32 {
    0x0C80_7000
        | ((q as u32) << 30)
        | ((is_load as u32) << 22)
        | ((pre as u32) << 21)
        | (rm << 16)
        | (rn << 5)
        | rt
}
fn ldr_q_imm(rt: u32, rn: u32, off_bytes: u32) -> u32 {
    0x3DC0_0000 | ((off_bytes / 16) << 10) | (rn << 5) | rt
}
fn str_q_imm(rt: u32, rn: u32, off_bytes: u32) -> u32 {
    0x3D80_0000 | ((off_bytes / 16) << 10) | (rn << 5) | rt
}
fn ldur_q_imm(rt: u32, rn: u32, off_bytes: i32) -> u32 {
    0x3CC0_0000 | (((off_bytes as u32) & 0x1FF) << 12) | (rn << 5) | rt
}
fn stur_q_imm(rt: u32, rn: u32, off_bytes: i32) -> u32 {
    0x3C80_0000 | (((off_bytes as u32) & 0x1FF) << 12) | (rn << 5) | rt
}

// Atomics helpers.
fn ldxr(is_64: bool, rt: u32, rn: u32) -> u32 {
    let base = if is_64 { 0xC85F_7C00 } else { 0x885F_7C00 };
    base | (rn << 5) | rt
}
fn ldaxr(is_64: bool, rt: u32, rn: u32) -> u32 {
    ldxr(is_64, rt, rn) | 0x8000
}
fn stxr(is_64: bool, rs: u32, rt: u32, rn: u32) -> u32 {
    let base = if is_64 { 0xC800_7C00 } else { 0x8800_7C00 };
    base | (rs << 16) | (rn << 5) | rt
}
fn stlxr(is_64: bool, rs: u32, rt: u32, rn: u32) -> u32 {
    stxr(is_64, rs, rt, rn) | 0x8000
}
fn cas(is_64: bool, rs: u32, rt: u32, rn: u32) -> u32 {
    let base = if is_64 { 0xC8A0_7C00 } else { 0x88A0_7C00 };
    base | (rs << 16) | (rn << 5) | rt
}
fn swp(is_64: bool, rs: u32, rt: u32, rn: u32) -> u32 {
    let base = if is_64 { 0xF820_8000 } else { 0xB820_8000 };
    base | (rs << 16) | (rn << 5) | rt
}
fn ldadd(is_64: bool, rs: u32, rt: u32, rn: u32) -> u32 {
    let base = if is_64 { 0xF820_0000 } else { 0xB820_0000 };
    base | (rs << 16) | (rn << 5) | rt
}

// Signed load helpers.
fn ldrsb_x(rt: u32, rn: u32, off: u32) -> u32 {
    0x3980_0000 | (off << 10) | (rn << 5) | rt
}
fn ldrsb_w(rt: u32, rn: u32, off: u32) -> u32 {
    0x39C0_0000 | (off << 10) | (rn << 5) | rt
}
fn ldrsh_x(rt: u32, rn: u32, off_bytes: u32) -> u32 {
    0x7980_0000 | ((off_bytes / 2) << 10) | (rn << 5) | rt
}
fn ldrsh_w(rt: u32, rn: u32, off_bytes: u32) -> u32 {
    0x79C0_0000 | ((off_bytes / 2) << 10) | (rn << 5) | rt
}
fn ldrsw_x(rt: u32, rn: u32, off_bytes: u32) -> u32 {
    0xB980_0000 | ((off_bytes / 4) << 10) | (rn << 5) | rt
}
fn ldursb_x(rt: u32, rn: u32, off_bytes: i32) -> u32 {
    0x3880_0000 | (((off_bytes as u32) & 0x1FF) << 12) | (rn << 5) | rt
}
fn ldursh_x(rt: u32, rn: u32, off_bytes: i32) -> u32 {
    0x7880_0000 | (((off_bytes as u32) & 0x1FF) << 12) | (rn << 5) | rt
}
fn ldrsw_x_reg(rt: u32, rn: u32, rm: u32) -> u32 {
    0xB8A0_D800 | (rm << 16) | (rn << 5) | rt
}
fn ldrsb_w_reg(rt: u32, rn: u32, rm: u32) -> u32 {
    0x38E0_6800 | (rm << 16) | (rn << 5) | rt
}

// ADC/SBC & bit manipulation helpers.
fn adc_x(rd: u32, rn: u32, rm: u32) -> u32 {
    0x9A00_0000 | (rm << 16) | (rn << 5) | rd
}
fn adcs_x(rd: u32, rn: u32, rm: u32) -> u32 {
    0xBA00_0000 | (rm << 16) | (rn << 5) | rd
}
fn sbc_x(rd: u32, rn: u32, rm: u32) -> u32 {
    0xDA00_0000 | (rm << 16) | (rn << 5) | rd
}
fn sbcs_x(rd: u32, rn: u32, rm: u32) -> u32 {
    0xFA00_0000 | (rm << 16) | (rn << 5) | rd
}
fn adcs_w(rd: u32, rn: u32, rm: u32) -> u32 {
    0x3A00_0000 | (rm << 16) | (rn << 5) | rd
}
fn clz_x(rd: u32, rn: u32) -> u32 {
    0xDAC0_1000 | (rn << 5) | rd
}
fn clz_w(rd: u32, rn: u32) -> u32 {
    0x5AC0_1000 | (rn << 5) | rd
}
fn rbit_x(rd: u32, rn: u32) -> u32 {
    0xDAC0_0000 | (rn << 5) | rd
}
fn rbit_w(rd: u32, rn: u32) -> u32 {
    0x5AC0_0000 | (rn << 5) | rd
}
fn rev_x(rd: u32, rn: u32) -> u32 {
    0xDAC0_0C00 | (rn << 5) | rd
}
fn rev32_x(rd: u32, rn: u32) -> u32 {
    0xDAC0_0800 | (rn << 5) | rd
}
fn rev16_x(rd: u32, rn: u32) -> u32 {
    0xDAC0_0400 | (rn << 5) | rd
}
fn logical_imm(sf: bool, opc: u32, n: u32, immr: u32, imms: u32, rn: u32, rd: u32) -> u32 {
    ((sf as u32) << 31)
        | (opc << 29)
        | 0x1200_0000
        | (n << 22)
        | (immr << 16)
        | (imms << 10)
        | (rn << 5)
        | rd
}
fn logical_shift(
    sf: bool,
    opc: u32,
    n: bool,
    shift: u32,
    imm6: u32,
    rd: u32,
    rn: u32,
    rm: u32,
) -> u32 {
    ((sf as u32) << 31)
        | (opc << 29)
        | 0x0A00_0000
        | (shift << 22)
        | ((n as u32) << 21)
        | (rm << 16)
        | (imm6 << 10)
        | (rn << 5)
        | rd
}
fn bitfield(sf: bool, opc: u32, immr: u32, imms: u32, rn: u32, rd: u32) -> u32 {
    ((sf as u32) << 31)
        | (opc << 29)
        | 0x1300_0000
        | ((sf as u32) << 22)
        | (immr << 16)
        | (imms << 10)
        | (rn << 5)
        | rd
}
fn rorv_x(rd: u32, rn: u32, rm: u32) -> u32 {
    0x9AC0_0000 | (rm << 16) | (0x0B << 10) | (rn << 5) | rd
}
fn stp_w_pre(rt1: u32, rt2: u32, imm7: i32) -> u32 {
    0x2980_0000 | (((imm7 as u32) & 0x7F) << 15) | (rt2 << 10) | (31 << 5) | rt1
}
fn ldp_w_post(rt1: u32, rt2: u32, imm7: i32) -> u32 {
    0x28C0_0000 | (((imm7 as u32) & 0x7F) << 15) | (rt2 << 10) | (31 << 5) | rt1
}

#[test]
fn arm64_jit_fp64_arith_convert_compare() {
    let mut rt = M8Runtime::new(None).unwrap();
    let data_va = 0x0050_0000u64;
    rt.mem.alloc_at(data_va, 0x1000, PROT_READ | PROT_WRITE).unwrap();

    let code = vec![
        fmov_d_from_x(0, 0),          // D0 = 6.5
        fmov_d_from_x(1, 1),          // D1 = 2.5
        fadd_d(2, 0, 1),              // D2 = 9.0
        fsub_d(3, 0, 1),              // D3 = 4.0
        fmul_d(4, 0, 1),              // D4 = 16.25
        fdiv_d(5, 0, 1),              // D5 = 2.6
        fneg_d(6, 2),                 // D6 = -9.0
        fabs_d(7, 6),                 // D7 = 9.0
        str_d_imm(3, 10, 8),          // [out+8] = 4.0
        str_d_imm(4, 10, 16),         // [out+16] = 16.25
        str_d_imm(5, 10, 24),         // [out+24] = 2.6
        fsqrt_d(3, 3),                // D3 = 2.0
        fmadd_d(4, 0, 1, 2),          // D4 = 6.5*2.5 + 9 = 25.25
        fmsub_d(6, 0, 1, 2),          // D6 = 16.25 - 9 = 7.25
        fnmadd_d(7, 0, 1, 2),         // D7 = -25.25
        fnmsub_d(5, 0, 1, 2),         // D5 = -7.25
        // Compare D: 9.0 (D2) vs 2.0 (D3)
        fcmp_d(2, 3),                 // GT
        cset64(4, 0xC),               // X4 = 1
        fcmp_d(3, 2),                 // LT
        cset64(5, 0xC),               // X5 = 0
        fcmp_d_zero(1),               // 2.5 > 0
        cset64(6, 0xC),               // X6 = 1
        // Convert: int -> fp, fp -> int, fp precision
        scvtf_d_x(0, 2),              // D0 = 5.0
        fcvtzs_x_d(7, 0),             // X7 = 5
        ucvtf_d_x(1, 2),              // D1 = 5.0
        fcvtzu_x_d(8, 1),             // X8 = 5
        scvtf_d_x(2, 3),              // D2 = -7.0
        fcvtzs_x_d(9, 2),             // X9 = -7
        ucvtf_d_x(3, 3),              // D3 = (u64)(-7) as f64 -> 2^64
        fcvt_s_d(1, 0),               // S1 = 5.0f
        fcvt_d_s(1, 1),               // D1 = 5.0
        ret(),
    ];
    emit_code(&mut rt, 0x0040_0000, &code);
    rt.cpu.x[0] = 6.5f64.to_bits();
    rt.cpu.x[1] = 2.5f64.to_bits();
    rt.cpu.x[2] = 5;
    rt.cpu.x[3] = (-7i64) as u64;
    rt.cpu.x[10] = data_va;
    rt.call(0x0040_0000, 1000).unwrap();

    let f = |i: usize| f64::from_bits(rt.cpu.v[i] as u64);
    assert_eq!(f(0), 5.0);
    assert_eq!(f(1), 5.0);
    assert_eq!(f(2), -7.0);
    assert_eq!(f(3), 18446744073709551616.0); // 2^64
    assert_eq!(f(4), 25.25);
    assert_eq!(f(5), -7.25);
    assert_eq!(f(6), 7.25);
    assert_eq!(f(7), -25.25);
    assert_eq!(rt.cpu.x[4], 1);
    assert_eq!(rt.cpu.x[5], 0);
    assert_eq!(rt.cpu.x[6], 1);
    assert_eq!(rt.cpu.x[7], 5);
    assert_eq!(rt.cpu.x[8], 5);
    assert_eq!(rt.cpu.x[9] as i64, -7);
    assert_eq!(rt.mem.read_u64(data_va + 8).unwrap(), 4.0f64.to_bits());
    assert_eq!(rt.mem.read_u64(data_va + 16).unwrap(), 16.25f64.to_bits());
    assert_eq!(rt.mem.read_u64(data_va + 24).unwrap(), 2.6f64.to_bits());
}

#[test]
fn arm64_jit_fp32_extras_and_fma() {
    let mut rt = M8Runtime::new(None).unwrap();
    let data_va = 0x0050_0000u64;
    rt.mem.alloc_at(data_va, 0x1000, PROT_READ | PROT_WRITE).unwrap();
    let code = vec![
        fmov_s_from_w(0, 0),          // S0 = 9.0f
        fmov_s_from_w(1, 1),          // S1 = 4.0f
        fadd_s(2, 0, 1),              // 13.0
        fsub_s(3, 0, 1),              // 5.0
        fmul_s(4, 0, 1),              // 36.0
        fdiv_s(5, 0, 1),              // 2.25
        fmax_s(6, 0, 1),              // 9.0
        fmin_s(7, 0, 1),              // 4.0
        str_s_imm(4, 10, 0),          // [out] = 36.0f
        fmadd_s(4, 0, 1, 2),          // 9*4 + 13 = 49.0
        fcmp_s(2, 3),                 // 13 > 5
        cset64(2, 0xC),               // X2 = 1
        fcmp_s(3, 2),                 // 5 < 13
        cset64(3, 0xB),               // X3 = 1
        fcvtzs_w_s(4, 5),             // X4 = 2
        fcvtzu_w_s(5, 2),             // X5 = 13
        fmov_w_from_s(6, 7),          // X6 = bits(4.0f)
        fcvt_d_s(6, 7),               // D6 = 4.0 (f64)
        scvtf_s_from_w(0, 4),         // S0 = 2.0f
        ret(),
    ];
    emit_code(&mut rt, 0x0040_1000, &code);
    rt.cpu.x[0] = 9.0f32.to_bits() as u64;
    rt.cpu.x[1] = 4.0f32.to_bits() as u64;
    rt.cpu.x[10] = data_va;
    rt.call(0x0040_1000, 1000).unwrap();

    let s = |i: usize| f32::from_bits(rt.cpu.v[i] as u32);
    assert_eq!(s(0), 2.0);
    assert_eq!(s(1), 4.0);
    assert_eq!(s(2), 13.0);
    assert_eq!(s(3), 5.0);
    assert_eq!(s(4), 49.0);
    assert_eq!(s(5), 2.25);
    assert_eq!(f64::from_bits(rt.cpu.v[6] as u64), 4.0);
    assert_eq!(s(7), 4.0);
    assert_eq!(rt.cpu.x[2], 1);
    assert_eq!(rt.cpu.x[3], 1);
    assert_eq!(rt.cpu.x[4], 2);
    assert_eq!(rt.cpu.x[5], 13);
    assert_eq!(rt.cpu.x[6], 4.0f32.to_bits() as u64);
    assert_eq!(
        f32::from_bits(rt.mem.read_u32(data_va).unwrap()),
        36.0f32
    );
}

fn scvtf_s_from_w(rd: u32, rn: u32) -> u32 {
    0x1E22_0000 | (rn << 5) | rd
}

#[test]
fn arm64_jit_neon_vector_ld_st_dup() {
    let mut rt = M8Runtime::new(None).unwrap();
    let data_va = 0x0050_0000u64;
    let out_va = 0x0050_1000u64;
    rt.mem.alloc_at(data_va, 0x1000, PROT_READ | PROT_WRITE).unwrap();
    rt.mem.alloc_at(out_va, 0x1000, PROT_READ | PROT_WRITE).unwrap();

    // a = bytes 1..=16, b = bytes 10,20,..,160 (all fit in u8)
    let a: Vec<u8> = (1..=16).collect();
    let b: Vec<u8> = (1..=16).map(|i| i * 10).collect();
    rt.mem.write_bytes(data_va, &a).unwrap();
    rt.mem.write_bytes(data_va + 16, &b).unwrap();
    for (i, v) in [1u32, 2, 3, 4].iter().enumerate() {
        rt.mem.write_u32(data_va + 32 + i as u64 * 4, *v).unwrap();
    }
    for (i, v) in [10u32, 20, 30, 40].iter().enumerate() {
        rt.mem.write_u32(data_va + 48 + i as u64 * 4, *v).unwrap();
    }

    let code = vec![
        add_imm64(2, 1, 16),             // X2 = a + 16 (b)
        add_imm64(3, 1, 32),             // X3 = a2 (u32 vec)
        add_imm64(4, 1, 48),             // X4 = b2
        add_imm64(11, 10, 16),
        add_imm64(12, 10, 32),
        add_imm64(13, 10, 48),
        add_imm64(14, 10, 64),
        add_imm64(15, 10, 80),
        add_imm64(16, 10, 96),
        add_imm64(17, 10, 112),
        ld1_st1(true, true, 0, 1),       // V0 = a (16B)
        ld1_st1(true, true, 1, 2),       // V1 = b (16B)
        neon_add(0, true, 2, 0, 1),      // V2 = a + b (16B)
        neon_sub(0, true, 3, 2, 0),      // V3 = V2 - a == b
        ld1_st1(false, true, 2, 10),     // out+0 = V2
        ld1_st1(false, true, 3, 11),     // out+16 = V3
        ld1_st1(true, true, 4, 3),       // V4 = a2 (4S)
        ld1_st1(true, true, 5, 4),       // V5 = b2 (4S)
        neon_mul(2, true, 6, 4, 5),      // V6 = a2 * b2
        neon_add(2, true, 7, 4, 5),      // V7 = a2 + b2
        ld1_st1(false, true, 6, 12),     // out+32
        ld1_st1(false, true, 7, 13),     // out+48
        neon_logical(false, 2, true, 0, 1, 1), // MOV V0.16B, V1.16B (ORR)
        ld1_st1(false, true, 0, 14),     // out+64
        neon_dup_g(4, true, 0, 0),       // DUP V0.4S, W0
        ld1_st1(false, true, 0, 15),     // out+80
        ldr_q_imm(3, 1, 0),              // LDR Q3, [X1]
        str_q_imm(3, 16, 0),             // STR Q3, [X16]
        orr_mov64(5, 1),                 // X5 = X1
        ld1_st1_post(true, true, false, 31, 2, 5), // LD1 {V2.16B}, [X5], #16
        orr_mov64(6, 10),                // X6 = X10
        add_imm64(6, 6, 112),            // X6 = out + 112
        ld1_st1_post(false, true, false, 31, 2, 6), // ST1 {V2.16B}, [X6], #16
        neon_dup_g(1, false, 0, 0),      // DUP V0.8B, W0
        neon_dup_g(2, false, 1, 0),      // DUP V1.4H, W0
        neon_dup_g(8, true, 2, 0),       // DUP V2.2D, X0
        ret(),
    ];
    emit_code(&mut rt, 0x0040_2000, &code);
    rt.cpu.x[0] = 0x1122_3344;
    rt.cpu.x[1] = data_va;
    rt.cpu.x[10] = out_va;
    rt.call(0x0040_2000, 1000).unwrap();

    assert_eq!(rt.cpu.x[5], data_va + 16);
    assert_eq!(rt.cpu.x[6], out_va + 128);
    for i in 0..16usize {
        let mut got = [0u8; 1];
        rt.mem.read_bytes(out_va + i as u64, &mut got).unwrap();
        assert_eq!(got[0], a[i].wrapping_add(b[i]), "add byte {i}");
        let mut got_b = [0u8; 1];
        rt.mem.read_bytes(out_va + 16 + i as u64, &mut got_b).unwrap();
        assert_eq!(got_b[0], b[i], "sub byte {i}");
        let mut got_mov = [0u8; 1];
        rt.mem.read_bytes(out_va + 64 + i as u64, &mut got_mov).unwrap();
        assert_eq!(got_mov[0], b[i], "mov byte {i}");
        let mut got_q = [0u8; 1];
        rt.mem.read_bytes(out_va + 96 + i as u64, &mut got_q).unwrap();
        assert_eq!(got_q[0], a[i], "q load/store byte {i}");
        let mut got_post = [0u8; 1];
        rt.mem.read_bytes(out_va + 112 + i as u64, &mut got_post).unwrap();
        assert_eq!(got_post[0], a[i], "post-index st1 byte {i}");
    }
    let mul_out: Vec<u32> = (0..4)
        .map(|i| rt.mem.read_u32(out_va + 32 + i * 4).unwrap())
        .collect();
    assert_eq!(mul_out, vec![10, 40, 90, 160]);
    let add_out: Vec<u32> = (0..4)
        .map(|i| rt.mem.read_u32(out_va + 48 + i * 4).unwrap())
        .collect();
    assert_eq!(add_out, vec![11, 22, 33, 44]);
    let dup_out: Vec<u8> = (0..16)
        .map(|i| {
            let mut b = [0u8; 1];
            rt.mem.read_bytes(out_va + 80 + i, &mut b).unwrap();
            b[0]
        })
        .collect();
    for i in 0..4 {
        assert_eq!(&dup_out[i * 4..i * 4 + 4], &[0x44, 0x33, 0x22, 0x11]);
    }
    assert_eq!(rt.cpu.v[0], 0x4444_4444_4444_4444u128);
    assert_eq!(rt.cpu.v[1], 0x3344_3344_3344_3344u128);
    let d = 0x1122_3344u128;
    assert_eq!(rt.cpu.v[2], (d << 64) | d);

    // Q=0 (8B) LD1 zeroes the upper half, and 8B DUP replicates W0.
    let code2 = vec![
        ld1_st1(true, false, 0, 1), // LD1 {V0.8B}, [X1]
        neon_dup_g(1, false, 1, 0), // DUP V1.8B, W0
        ret(),
    ];
    emit_code(&mut rt, 0x0040_3000, &code2);
    rt.cpu.x[1] = data_va;
    rt.call(0x0040_3000, 1000).unwrap();
    let lo = (rt.cpu.v[0] & 0xFFFF_FFFF_FFFF_FFFF) as u64;
    assert_eq!(lo, u64::from_le_bytes([1, 2, 3, 4, 5, 6, 7, 8]));
    assert_eq!(rt.cpu.v[0] >> 64, 0);
    assert_eq!(rt.cpu.v[1], 0x4444_4444_4444_4444u128);
}

#[test]
fn arm64_jit_atomics_ldxr_stxr_cas_swp_ldadd_dmb() {
    let mut rt = M8Runtime::new(None).unwrap();
    let data_va = 0x0050_0000u64;
    rt.mem.alloc_at(data_va, 0x1000, PROT_READ | PROT_WRITE).unwrap();
    rt.mem.write_u64(data_va, 0x1122_3344_5566_7788).unwrap();

    let code = vec![
        ldxr(true, 2, 1),              // X2 = mem
        add_imm64(2, 2, 1),            // X2 += 1
        stxr(true, 3, 2, 1),           // mem = X2, W3 = 0
        ldaxr(true, 4, 1),             // X4 = mem
        stlxr(true, 5, 4, 1),          // mem = X4, W5 = 0
        orr_mov64(6, 4),               // X6 = expected == mem
        cas(true, 6, 7, 1),            // match: mem = X7, X6 = old
        orr_mov64(8, 6),               // save old memory value
        add_imm64(9, 6, 1),            // X9 = wrong expected
        cas(true, 9, 11, 1),           // mismatch: mem unchanged, X9 = old
        orr_mov64(12, 11),
        swp(true, 12, 13, 1),          // X13 = old(mem), mem = X12
        movz64(14, 1, 0),
        ldadd(true, 14, 15, 1),        // X15 = old(mem), mem += 1
        0xD503_3FBF,                   // DMB SY
        0xD503_3F9F,                   // DSB SY
        0xD503_3FDF,                   // ISB
        ret(),
    ];
    emit_code(&mut rt, 0x0040_4000, &code);
    rt.cpu.x[1] = data_va;
    rt.cpu.x[7] = 0xAABB_CCDD_EEFF_0011;
    rt.cpu.x[11] = 0xDEAD_BEEF_CAFE_BABE;
    rt.call(0x0040_4000, 1000).unwrap();

    let initial_plus_one = 0x1122_3344_5566_7789u64;
    assert_eq!(rt.cpu.x[2], initial_plus_one);
    assert_eq!(rt.cpu.x[3], 0);
    assert_eq!(rt.cpu.x[4], initial_plus_one);
    assert_eq!(rt.cpu.x[5], 0);
    assert_eq!(rt.cpu.x[6], initial_plus_one);
    assert_eq!(rt.cpu.x[8], initial_plus_one);
    assert_eq!(rt.cpu.x[9], 0xAABB_CCDD_EEFF_0011);
    assert_eq!(rt.cpu.x[13], 0xAABB_CCDD_EEFF_0011);
    assert_eq!(rt.cpu.x[15], 0xDEAD_BEEF_CAFE_BABE);
    assert_eq!(
        rt.mem.read_u64(data_va).unwrap(),
        0xDEAD_BEEF_CAFE_BABF
    );
}

#[test]
fn arm64_jit_signed_loads_branches_and_adc_sbc_clz_rbit() {
    let mut rt = M8Runtime::new(None).unwrap();
    let data_va = 0x0050_0000u64;
    rt.mem.alloc_at(data_va, 0x1000, PROT_READ | PROT_WRITE).unwrap();
    rt.mem.write_u8(data_va, (-5i8) as u8).unwrap();
    rt.mem.write_u8(data_va + 1, (-128i8) as u8).unwrap();
    rt.mem.write_bytes(data_va + 2, &(-1000i16).to_le_bytes()).unwrap();
    rt.mem.write_u32(data_va + 4, (-123_456i32) as u32).unwrap();
    rt.mem.write_u32(data_va + 8, (-42i32) as u32).unwrap();

    // Subroutines first at indices 0..6.
    let mut code: Vec<u32> = vec![
        add_imm64(3, 3, 7), // sub1 @0
        ret(),
        add_imm64(3, 3, 1), // sub2 @2
        ret(),
        add_imm64(3, 3, 2), // sub3 @4
        ret(),
    ];
    // main starts at index 6
    code.push(ldrsb_x(10, 19, 0));
    code.push(ldrsb_w(11, 19, 1));
    code.push(ldrsh_x(12, 19, 2));
    code.push(ldrsh_w(13, 19, 2));
    code.push(ldrsw_x(14, 19, 4));
    code.push(ldrsw_x_reg(15, 19, 2)); // [X19 + W2 sxtw #2] = -42
    code.push(ldursb_x(16, 19, 1)); // -128
    code.push(ldursh_x(17, 19, 2)); // -1000
    code.push(ldrsb_w_reg(18, 19, 2)); // [X19 + X2] = byte at data+2 = 0x18
    let cmp_idx = code.len();
    code.push(cmp_imm64(0, 5)); // x0 = 5
    code.push(b_cond(0x0, 3)); // B.EQ -> skip two bad movs
    code.push(movz64(26, 0xDEAD, 0));
    code.push(movz64(26, 0xDEAD, 0));
    code.push(movz64(22, 1, 0)); // good marker
    code.push(cbz(1, true, false, 2)); // X1 == 0 -> skip bad
    code.push(movz64(26, 0xBEEF, 0));
    code.push(cbz(0, false, true, 2)); // CBNZ W0 (5) -> skip bad
    code.push(movz64(26, 0xBEEF, 0));
    code.push(tbz(0, 2, true, 2)); // TBNZ X0, #2 -> skip bad
    code.push(movz64(26, 0xBEEF, 0));
    code.push(b_uncond(2)); // B -> skip bad
    code.push(movz64(26, 0xBEEF, 0));
    let bl_idx = code.len();
    code.push(bl_imm(0 - bl_idx as i32)); // BL sub1
    let adr2_idx = code.len();
    code.push(adr(4, (2 - adr2_idx as i32) * 4)); // ADR X4, sub2
    code.push(0xD63F_0080); // BLR X4
    code.push(orr_mov64(30, 29)); // restore LR = EXIT_SENTINEL (X29)
    let adr3_idx = code.len();
    code.push(adr(5, (4 - adr3_idx as i32) * 4)); // ADR X5, sub3
    code.push(0xD61F_00A0); // BR X5
    let _ = cmp_idx;
    emit_code(&mut rt, 0x0040_5000, &code);
    rt.cpu.x[0] = 5;
    rt.cpu.x[1] = 0;
    rt.cpu.x[2] = 2;
    rt.cpu.x[19] = data_va;
    rt.cpu.x[29] = EXIT_SENTINEL_VA;
    rt.cpu.x[30] = EXIT_SENTINEL_VA;
    rt.call(0x0040_5000 + 6 * 4, 1000).unwrap();

    assert_eq!(rt.cpu.x[10] as i64, -5);
    assert_eq!(rt.cpu.x[11] as u32, 0xFFFF_FF80u32);
    assert_eq!(rt.cpu.x[12] as i64, -1000);
    assert_eq!(rt.cpu.x[13] as u32, 0xFFFF_FC18u32);
    assert_eq!(rt.cpu.x[14] as i64, -123_456);
    assert_eq!(rt.cpu.x[15] as i64, -42);
    assert_eq!(rt.cpu.x[16] as i64, -128);
    assert_eq!(rt.cpu.x[17] as i64, -1000);
    assert_eq!(rt.cpu.x[18] as u32, 0x18);
    assert_eq!(rt.cpu.x[22], 1);
    assert_eq!(rt.cpu.x[26], 0);
    assert_eq!(rt.cpu.x[3], 10); // 7 + 1 + 2

    // ADC/SBC/CLZ/RBIT/REV/logical immediate in a second program.
    let mut rt2 = M8Runtime::new(None).unwrap();
    let code2 = vec![
        adcs_x(7, 0, 1),   // 0xFFFF... + 1 -> 0, C=1, Z=1
        adc_x(8, 1, 1),    // 1 + 1 + 1 = 3
        cset64(9, 0x2),    // CS -> 1
        cset64(10, 0x0),   // EQ -> 1
        sbc_x(11, 1, 0),   // 1 - 0xFFFF... - 0 = 1 (with C=1)
        cset64(12, 0x2),   // CS -> 1
        // Establish borrow: 1 - 0xFFFF... -> C=0
        sbcs_x(13, 1, 0),  // = 2, C=0
        adc_x(14, 1, 1),   // 1 + 1 + 0 = 2
        cset64(15, 0x3),   // CC -> 1
        adcs_w(16, 0, 1),  // W: 0xFFFFFFFF + 1 + 0 -> 0, C=1, Z=1
        cset64(17, 0x0),   // EQ -> 1
        sbcs_x(18, 1, 1),  // 1 - 1 - 0 = 0, C=1, Z=1
        cset64(19, 0x2),   // CS -> 1
        clz_x(20, 1),      // 1 -> 63
        clz_w(21, 1),      // 1 -> 31
        rbit_x(22, 1),     // 0x8000_0000_0000_0000
        rbit_w(23, 1),     // 0x8000_0000
        rev_x(24, 2),      // 0x0807060504030201
        rev32_x(25, 2),    // 0x0403020108070605
        rev16_x(26, 2),    // 0x0201040306050807
        logical_imm(true, 0, 1, 0, 7, 6, 27),  // AND X27, X6, #0xff
        logical_imm(true, 1, 0, 4, 51, 3, 28), // ORR X28, X3, #0xf0f0...
        logical_imm(true, 3, 1, 0, 7, 6, 31),  // TST X6, #0xff (ANDS XZR)
        cset64(29, 0x1),                       // NE -> 1
        logical_shift(true, 0, false, 0, 3, 5, 3, 4), // AND X5, X3, X4, LSL #3
        ret(),
    ];
    emit_code(&mut rt2, 0x0040_6000, &code2);
    rt2.cpu.x[0] = 0xFFFF_FFFF_FFFF_FFFF;
    rt2.cpu.x[1] = 1;
    rt2.cpu.x[2] = 0x0102_0304_0506_0708;
    rt2.cpu.x[3] = 0xFF00;
    rt2.cpu.x[4] = 0x0FF0;
    rt2.cpu.x[6] = 0x1234_5678_9ABC_DEF0;
    rt2.call(0x0040_6000, 1000).unwrap();
    assert_eq!(rt2.cpu.x[7], 0);
    assert_eq!(rt2.cpu.x[8], 3);
    assert_eq!(rt2.cpu.x[9], 1);
    assert_eq!(rt2.cpu.x[10], 1);
    assert_eq!(rt2.cpu.x[11], 2);
    assert_eq!(rt2.cpu.x[12], 1);
    assert_eq!(rt2.cpu.x[13], 2);
    assert_eq!(rt2.cpu.x[14], 2);
    assert_eq!(rt2.cpu.x[15], 1);
    assert_eq!(rt2.cpu.x[16], 0);
    assert_eq!(rt2.cpu.x[17], 1);
    assert_eq!(rt2.cpu.x[18], 0);
    assert_eq!(rt2.cpu.x[19], 1);
    assert_eq!(rt2.cpu.x[20], 63);
    assert_eq!(rt2.cpu.x[21], 31);
    assert_eq!(rt2.cpu.x[22], 0x8000_0000_0000_0000);
    assert_eq!(rt2.cpu.x[23], 0x8000_0000);
    assert_eq!(rt2.cpu.x[24], 0x0807_0605_0403_0201);
    assert_eq!(rt2.cpu.x[25], 0x0403_0201_0807_0605);
    assert_eq!(rt2.cpu.x[26], 0x0201_0403_0605_0807);
    assert_eq!(rt2.cpu.x[27], 0xF0);
    assert_eq!(rt2.cpu.x[28], 0xF0F0_F0F0_F0F0_FFF0);
    assert_eq!(rt2.cpu.x[29], 1);
    // AND X5, X3(0xFF00), X4(0x0FF0) << 3 (0x7F80) = 0x7F00
    assert_eq!(rt2.cpu.x[5], 0x7F00);
}

#[test]
fn arm64_jit_logical_aliases_bitfield_rorv_and_stp32() {
    let mut rt = M8Runtime::new(None).unwrap();
    let code = vec![
        logical_shift(true, 1, false, 1, 4, 6, 0, 1),  // ORR X6, X0, X1, LSR #4
        logical_shift(true, 2, false, 2, 2, 7, 0, 1),  // EOR X7, X0, X1, ASR #2
        logical_shift(true, 2, false, 3, 4, 8, 1, 1),  // EOR X8, X1, X1, ROR #4
        logical_shift(true, 0, true, 0, 0, 9, 0, 1),   // BIC X9, X0, X1
        logical_shift(true, 1, true, 0, 0, 10, 0, 1),  // ORN X10, X0, X1
        logical_shift(true, 2, true, 0, 0, 11, 0, 1),  // EON X11, X0, X1
        logical_shift(true, 3, true, 0, 0, 12, 0, 1),  // BICS X12, X0, X1
        cset64(13, 0x0),                               // EQ (Z=0) -> 0
        cset64(14, 0x2),                               // CS (C=0) -> 0
        bitfield(true, 2, 4, 11, 2, 15),               // UBFX X15, X2, #4, #8
        bitfield(true, 0, 4, 11, 2, 16),               // SBFX X16, X2, #4, #8
        orr_mov64(18, 3),                              // X18 = X3 (all ones)
        bitfield(true, 1, 56, 3, 2, 18),               // BFI X18, X2, #8, #4
        orr_mov64(19, 3),                              // X19 = X3 (all ones)
        bitfield(true, 1, 4, 11, 2, 19),               // BFXIL X19, X2, #4, #8
        bitfield(true, 0, 56, 3, 2, 20),               // SBFIZ X20, X2, #8, #4
        bitfield(true, 2, 56, 3, 2, 21),               // UBFIZ X21, X2, #8, #4
        bitfield(true, 2, 4, 63, 4, 22),               // LSR X22, X4, #4
        bitfield(true, 0, 4, 63, 4, 23),               // ASR X23, X4, #4
        bitfield(true, 2, 60, 59, 4, 24),              // LSL X24, X4, #4
        bitfield(false, 0, 4, 31, 25, 25),             // ASR W25, W25, #4 (input X25 below)
        movz64(27, 8, 0),
        rorv_x(26, 5, 27),                             // RORV X26, X5, X27
        // 32-bit STP/LDP: pre-index store, post-index load
        stp_w_pre(1, 2, -4),                           // STP W1, W2, [SP, #-16]!
        ldp_w_post(3, 4, 4),                           // LDP W3, W4, [SP], #16
        ret(),
    ];
    emit_code(&mut rt, 0x0040_7000, &code);
    rt.cpu.x[0] = 0xFF00;
    rt.cpu.x[1] = 0x0FF0;
    rt.cpu.x[2] = 0x0000_0000_0000_ABCD;
    rt.cpu.x[3] = 0xFFFF_FFFF_FFFF_FFFF;
    rt.cpu.x[4] = 0x8000_0000_0000_0000;
    rt.cpu.x[5] = 0x0102_0304_0506_0708;
    rt.cpu.x[25] = 0x0000_0000_8000_0000;
    let sp_before = rt.cpu.sp;
    rt.call(0x0040_7000, 1000).unwrap();

    assert_eq!(rt.cpu.x[6], 0xFFFF);
    assert_eq!(rt.cpu.x[7], 0xFCFC);
    assert_eq!(rt.cpu.x[8], 0x0F0F);
    assert_eq!(rt.cpu.x[9], 0xF000);
    assert_eq!(rt.cpu.x[10], 0xFFFF_FFFF_FFFF_FF0F);
    assert_eq!(rt.cpu.x[11], 0xFFFF_FFFF_FFFF_0F0F);
    assert_eq!(rt.cpu.x[12], 0xF000);
    assert_eq!(rt.cpu.x[13], 0);
    assert_eq!(rt.cpu.x[14], 0);
    assert_eq!(rt.cpu.x[15], 0xBC);
    assert_eq!(rt.cpu.x[16], 0xFFFF_FFFF_FFFF_FFBC);
    assert_eq!(rt.cpu.x[18], 0xFFFF_FFFF_FFFF_FDFF);
    assert_eq!(rt.cpu.x[19], 0xFFFF_FFFF_FFFF_FFBC);
    assert_eq!(rt.cpu.x[20], 0xFFFF_FFFF_FFFF_FD00);
    assert_eq!(rt.cpu.x[21], 0xD00);
    assert_eq!(rt.cpu.x[22], 0x0800_0000_0000_0000);
    assert_eq!(rt.cpu.x[23], 0xF800_0000_0000_0000);
    assert_eq!(rt.cpu.x[24], 0);
    assert_eq!(rt.cpu.x[25], 0xF800_0000);
    assert_eq!(rt.cpu.x[26], 0x0801_0203_0405_0607);
    assert_eq!(rt.cpu.x[3], 0x0FF0u64);
    assert_eq!(rt.cpu.x[4], 0xABCDu64);
    assert_eq!(rt.cpu.sp, sp_before);
}
