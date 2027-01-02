// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests for the clean-room DWARF unwinder using synthetic `.eh_frame` and
//! `.debug_frame` tables.

use minidex_m8::arm64_jit::Arm64CpuState;
use minidex_m8::memory::{GuestMemory, PROT_READ, PROT_WRITE};
use minidex_m8::unwind::*;

// ---------------------------------------------------------------------------
// Encoding / table builders
// ---------------------------------------------------------------------------

fn uleb(mut v: u64) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let mut b = (v & 0x7f) as u8;
        v >>= 7;
        if v != 0 {
            b |= 0x80;
        }
        out.push(b);
        if v == 0 {
            break;
        }
    }
    out
}

fn sleb(mut v: i64) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let b = (v & 0x7f) as u8;
        v >>= 7;
        let done = (v == 0 && b & 0x40 == 0) || (v == -1 && b & 0x40 != 0);
        out.push(if done { b } else { b | 0x80 });
        if done {
            break;
        }
    }
    out
}

/// Common CIE initial program: CFA = sp + 0, LR saved at CFA - 8.
fn cie_base_instrs() -> Vec<u8> {
    vec![0x0c, 0x1f, 0x00, 0x9e, 0x01]
}

/// Append a `.eh_frame` CIE and return its section offset.
fn push_eh_cie(
    buf: &mut Vec<u8>,
    aug: &str,
    aug_data: &[u8],
    code_align: u64,
    data_align: i64,
    ra: u64,
    instrs: &[u8],
) -> usize {
    let offset = buf.len();
    let mut body = vec![1u8];
    body.extend_from_slice(aug.as_bytes());
    body.push(0);
    body.extend_from_slice(&uleb(code_align));
    body.extend_from_slice(&sleb(data_align));
    body.extend_from_slice(&uleb(ra));
    if aug.starts_with('z') {
        body.extend_from_slice(&uleb(aug_data.len() as u64));
        body.extend_from_slice(aug_data);
    }
    body.extend_from_slice(instrs);
    let len = (body.len() + 4) as u32;
    buf.extend_from_slice(&len.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&body);
    offset
}

/// Append a `.eh_frame` FDE. `encoding` is either `0x1b` (pcrel|sdata4) or
/// `0x00` (absptr). The CIE must use the `z` augmentation.
fn push_eh_fde(
    buf: &mut Vec<u8>,
    section_va: u64,
    cie_offset: usize,
    initial_location: u64,
    range: u64,
    encoding: u8,
    aug_data: &[u8],
    instrs: &[u8],
) -> usize {
    let start = buf.len();
    let id_pos = start + 4;
    let cie_ptr = (id_pos - cie_offset) as u32;
    let mut content = Vec::new();
    content.extend_from_slice(&cie_ptr.to_le_bytes());
    match encoding {
        0x1b => {
            let field_va = section_va + (id_pos + 4) as u64;
            let rel = (initial_location as i64).wrapping_sub(field_va as i64) as i32;
            content.extend_from_slice(&rel.to_le_bytes());
            content.extend_from_slice(&(range as u32).to_le_bytes());
        }
        0x00 => {
            content.extend_from_slice(&initial_location.to_le_bytes());
            content.extend_from_slice(&range.to_le_bytes());
        }
        other => panic!("unsupported test FDE encoding {other:#x}"),
    }
    content.extend_from_slice(&uleb(aug_data.len() as u64));
    content.extend_from_slice(aug_data);
    content.extend_from_slice(instrs);
    buf.extend_from_slice(&(content.len() as u32).to_le_bytes());
    buf.extend_from_slice(&content);
    start
}

fn build_ctx(
    section_va: u64,
    cie_instrs: &[u8],
    fde_initial: u64,
    fde_range: u64,
    fde_instrs: &[u8],
) -> UnwindContext {
    let mut buf = Vec::new();
    let cie = push_eh_cie(&mut buf, "zR", &[0x1b], 1, -8, 30, cie_instrs);
    push_eh_fde(&mut buf, section_va, cie, fde_initial, fde_range, 0x1b, &[], fde_instrs);
    let info = UnwindInfo::parse_eh_frame(&buf, section_va).unwrap();
    let mut ctx = UnwindContext::new();
    ctx.add_info("t.so", 0, info);
    ctx
}

fn stack_mem() -> GuestMemory {
    let mut mem = GuestMemory::new();
    mem.alloc_at(0x7000_0000, 0x4000, PROT_READ | PROT_WRITE).unwrap();
    mem
}

// ---------------------------------------------------------------------------
// Parsing
// ---------------------------------------------------------------------------

#[test]
fn parse_eh_frame_cie_fdes_and_lookup() {
    let section_va = 0x4000_0000u64;
    let mut buf = Vec::new();
    let cie = push_eh_cie(&mut buf, "zR", &[0x1b], 1, -8, 30, &cie_base_instrs());
    push_eh_fde(&mut buf, section_va, cie, 0x4010_0000, 0x100, 0x1b, &[], &[0x44, 0x0e, 0x20]);
    push_eh_fde(&mut buf, section_va, cie, 0x4010_0200, 0x80, 0x1b, &[], &[]);
    buf.extend_from_slice(&0u32.to_le_bytes());

    let info = UnwindInfo::parse_eh_frame(&buf, section_va).unwrap();
    assert_eq!(info.cies.len(), 1);
    assert_eq!(info.fdes.len(), 2);
    assert!(info.terminated);
    assert!(info.is_eh_frame);

    let c = &info.cies[0];
    assert_eq!(c.offset, 0);
    assert_eq!(c.version, 1);
    assert_eq!(c.augmentation, "zR");
    assert_eq!(c.address_size, 8);
    assert_eq!(c.code_alignment_factor, 1);
    assert_eq!(c.data_alignment_factor, -8);
    assert_eq!(c.return_address_register, 30);
    assert_eq!(c.fde_encoding, PointerEncoding(0x1b));
    assert!(c.lsda_encoding.is_omit());
    assert_eq!(c.personality, None);
    assert!(!c.is_signal_frame);
    assert!(c.has_augmentation_data);

    assert_eq!(info.fdes[0].initial_location, 0x4010_0000);
    assert_eq!(info.fdes[0].address_range, 0x100);
    assert_eq!(info.fdes[1].initial_location, 0x4010_0200);
    assert_eq!(info.fdes[1].address_range, 0x80);
    assert_eq!(info.fde_for_pc(0x4010_0004).unwrap().initial_location, 0x4010_0000);
    assert_eq!(info.fde_for_pc(0x4010_027f).unwrap().initial_location, 0x4010_0200);
    assert!(info.fde_for_pc(0x4010_0100).is_none());
    assert!(info.fde_for_pc(0x4010_00ff).is_some());

    // Return address at the exact end of a range falls back to pc - 1.
    let mut fallback_buf = Vec::new();
    let cie2 = push_eh_cie(&mut fallback_buf, "zR", &[0x1b], 1, -8, 30, &cie_base_instrs());
    push_eh_fde(&mut fallback_buf, section_va, cie2, 0x4010_0000, 0x100, 0x1b, &[], &[]);
    let info2 = UnwindInfo::parse_eh_frame(&fallback_buf, section_va).unwrap();
    assert!(info2.fde_for_pc(0x4010_0100).is_none());
    assert_eq!(info2.fde_index_for_pc_or_prev(0x4010_0100), Some(0));

    // Rows: CIE initial rule applies at the entry pc, FDE rule after advance_loc 4.
    let row0 = info.frame_row_for_pc(0x4010_0000).unwrap();
    assert_eq!(row0.cfa, CfaRule::RegisterOffset { register: 31, offset: 0 });
    assert_eq!(row0.register_rule(30), RegisterRule::Offset(-8));
    let row4 = info.frame_row_for_pc(0x4010_0004).unwrap();
    assert_eq!(row4.cfa, CfaRule::RegisterOffset { register: 31, offset: 0x20 });
    assert_eq!(row4.register_rule(30), RegisterRule::Offset(-8));
}

#[test]
fn parse_empty_and_terminated_section() {
    let info = UnwindInfo::parse_eh_frame(&[], 0).unwrap();
    assert!(info.cies.is_empty());
    assert!(info.fdes.is_empty());
    assert!(!info.terminated);

    let info = UnwindInfo::parse_eh_frame(&[0, 0, 0, 0], 0).unwrap();
    assert!(info.terminated);
}

#[test]
fn cfa_rule_transitions_remember_restore() {
    let section_va = 0x5000_0000u64;
    let mut buf = Vec::new();
    let cie = push_eh_cie(&mut buf, "zR", &[0x1b], 1, -8, 30, &[0x0c, 0x1f, 0x00]);
    // advance 4; cfa = sp+0x30; remember; advance 4; cfa = sp+0x40; restore;
    // advance 4; x19 saved at cfa-8.
    let fde_instrs = [0x44, 0x0e, 0x30, 0x0a, 0x44, 0x0e, 0x40, 0x0b, 0x44, 0x05, 19, 1];
    push_eh_fde(&mut buf, section_va, cie, 0x5000_1000, 0x100, 0x1b, &[], &fde_instrs);
    let info = UnwindInfo::parse_eh_frame(&buf, section_va).unwrap();

    let r0 = info.frame_row_for_pc(0x5000_1000).unwrap();
    assert_eq!(r0.cfa, CfaRule::RegisterOffset { register: 31, offset: 0 });

    let r4 = info.frame_row_for_pc(0x5000_1004).unwrap();
    assert_eq!(r4.cfa, CfaRule::RegisterOffset { register: 31, offset: 0x30 });
    assert!(!r4.registers.contains_key(&19));

    let r8 = info.frame_row_for_pc(0x5000_1008).unwrap();
    assert_eq!(r8.cfa, CfaRule::RegisterOffset { register: 31, offset: 0x30 });
    assert_eq!(r8.register_rule(19), RegisterRule::Offset(-8));

    let rlast = info.frame_row_for_pc(0x5000_10ff).unwrap();
    assert_eq!(rlast, r8);
}

#[test]
fn cfa_rule_operand_variants() {
    let section_va = 0x5100_0000u64;
    let mut buf = Vec::new();
    // CIE: def_cfa sp, 0; offset_extended_sf x29 at cfa-16; def_cfa_sf sp, 4 (* -8 = -32)
    let cie_instrs = [0x0c, 0x1f, 0x00, 0x11, 29, 2, 0x12, 0x1f, 4];
    let cie = push_eh_cie(&mut buf, "zR", &[0x1b], 1, -8, 30, &cie_instrs);
    // FDE at loc 0: def_cfa_offset_sf -8 (* -8 = 64), offset_extended x20 (3 -> -24),
    // val_offset x21 (1 -> -8), GNU_args_size (ignored), advance 4,
    // def_cfa_register x29, def_cfa_offset 8, offset x22 (1 -> -8).
    let fde_instrs = [
        0x13, 0x78, // def_cfa_offset_sf -8 -> 64
        0x05, 20, 3, // x20 at cfa-24
        0x14, 21, 1, // val_offset x21 -> cfa-8
        0x2e, 0x10, // GNU_args_size 16 (ignored)
        0x44, // advance_loc 4
        0x0d, 29, // def_cfa_register x29
        0x0e, 8, // def_cfa_offset 8
        0x80 | 22, 1, // x22 at cfa-8
    ];
    push_eh_fde(&mut buf, section_va, cie, 0x5100_1000, 0x100, 0x1b, &[], &fde_instrs);
    let info = UnwindInfo::parse_eh_frame(&buf, section_va).unwrap();

    // CIE initial row (before FDE): def_cfa_sf at loc 0 overrides def_cfa.
    let r0 = info.frame_row_for_pc(0x5100_1000).unwrap();
    assert_eq!(r0.cfa, CfaRule::RegisterOffset { register: 31, offset: 64 });
    assert_eq!(r0.register_rule(29), RegisterRule::Offset(-16));
    assert_eq!(r0.register_rule(20), RegisterRule::Offset(-24));
    assert_eq!(r0.register_rule(21), RegisterRule::ValOffset(-8));
    assert_eq!(r0.register_rule(22), RegisterRule::SameValue);

    let r4 = info.frame_row_for_pc(0x5100_1004).unwrap();
    assert_eq!(r4.cfa, CfaRule::RegisterOffset { register: 29, offset: 8 });
    assert_eq!(r4.register_rule(22), RegisterRule::Offset(-8));
}

#[test]
fn dwarf64_eh_frame_records() {
    let section_va = 0x6200_0000u64;
    let mut buf = Vec::new();
    // 64-bit format CIE.
    let mut body = vec![1u8];
    body.extend_from_slice(b"zR\0");
    body.extend_from_slice(&uleb(1));
    body.extend_from_slice(&sleb(-8));
    body.extend_from_slice(&uleb(30));
    body.extend_from_slice(&uleb(1));
    body.push(0x1b);
    body.extend_from_slice(&cie_base_instrs());
    buf.extend_from_slice(&0xffff_ffffu32.to_le_bytes());
    buf.extend_from_slice(&((body.len() + 8) as u64).to_le_bytes());
    buf.extend_from_slice(&0u64.to_le_bytes());
    buf.extend_from_slice(&body);
    let cie_offset = 0usize;

    // 64-bit format FDE.
    let fde_start = buf.len();
    let id_pos = fde_start + 12;
    let field_va = section_va + (id_pos + 8) as u64;
    let initial = 0x6200_1000u64;
    let mut content = Vec::new();
    content.extend_from_slice(&((id_pos - cie_offset) as u64).to_le_bytes());
    content.extend_from_slice(&((initial as i64 - field_va as i64) as i32).to_le_bytes());
    content.extend_from_slice(&0x100u32.to_le_bytes());
    content.extend_from_slice(&uleb(0));
    content.extend_from_slice(&[0x0e, 0x10]);
    buf.extend_from_slice(&0xffff_ffffu32.to_le_bytes());
    buf.extend_from_slice(&(content.len() as u64).to_le_bytes());
    buf.extend_from_slice(&content);

    let info = UnwindInfo::parse_eh_frame(&buf, section_va).unwrap();
    assert_eq!(info.cies.len(), 1);
    assert_eq!(info.fdes.len(), 1);
    assert_eq!(info.cies[0].fde_encoding, PointerEncoding(0x1b));
    assert_eq!(info.fdes[0].initial_location, initial);
    assert_eq!(info.fdes[0].address_range, 0x100);
    assert_eq!(
        info.frame_row_for_pc(initial + 8).unwrap().cfa,
        CfaRule::RegisterOffset { register: 31, offset: 0x10 }
    );
}

// ---------------------------------------------------------------------------
// Register rules
// ---------------------------------------------------------------------------

#[test]
fn register_rule_same_value_and_cycle() {
    let ctx = build_ctx(0x3000_0000, &[0x0c, 0x1f, 0x00, 0x08, 30], 0x3000_1000, 0x100, &[]);
    let mem = stack_mem();
    let mut regs = Registers::new();
    regs.pc = 0x3000_1004;
    regs.sp = 0x7000_1000;
    regs.x[30] = 0x3000_1004;

    let step = ctx.step(&regs, &mem).unwrap();
    assert_eq!(step.cfa, 0x7000_1000);
    assert_eq!(step.return_address, Some(0x3000_1004));
    assert_eq!(step.caller.as_ref().unwrap().pc, 0x3000_1004);
    assert_eq!(step.caller.as_ref().unwrap().sp, 0x7000_1000);

    let chain = ctx.unwind(&regs, &mem);
    assert_eq!(chain.frames.len(), 1);
    assert_eq!(chain.stop_reason, StopReason::Cycle);
}

#[test]
fn register_rule_register_column() {
    let ctx = build_ctx(0x3000_0000, &[0x0c, 0x1f, 0x00, 0x09, 30, 20], 0x3000_1000, 0x100, &[0x0e, 0x10]);
    let mem = stack_mem();
    let mut regs = Registers::new();
    regs.pc = 0x3000_1004;
    regs.sp = 0x7000_1000;
    regs.x[20] = 0x4321;
    let step = ctx.step(&regs, &mem).unwrap();
    assert_eq!(step.cfa, 0x7000_1010);
    assert_eq!(step.return_address, Some(0x4321));
    assert_eq!(step.caller.unwrap().x[30], 0x4321);
}

#[test]
fn register_rule_val_offset_does_not_touch_memory() {
    // CIE: cfa = sp; DW_CFA_val_offset r30, 2 -> return address = cfa - 16.
    let ctx = build_ctx(0x3000_0000, &[0x0c, 0x1f, 0x00, 0x14, 30, 2], 0x3000_1000, 0x100, &[0x0e, 0x20]);
    let mem = GuestMemory::new(); // no mappings at all
    let mut regs = Registers::new();
    regs.pc = 0x3000_1004;
    regs.sp = 0x7000_1000;
    let step = ctx.step(&regs, &mem).unwrap();
    assert_eq!(step.cfa, 0x7000_1020);
    assert_eq!(step.return_address, Some(0x7000_1010));
    assert_eq!(step.caller.unwrap().pc, 0x7000_1010);
}

#[test]
fn register_rule_expression_and_val_expression() {
    // DW_CFA_expression r30: address is sp+8, so RA is read from memory there.
    let ctx = build_ctx(
        0x3000_0000,
        &[0x0c, 0x1f, 0x00],
        0x3000_1000,
        0x100,
        &[0x0e, 0x10, 0x10, 30, 2, 0x8f, 0x08], // expression: breg31 + 8
    );
    let mut mem = stack_mem();
    mem.write_u64(0x7000_1008, 0x5678).unwrap();
    let mut regs = Registers::new();
    regs.pc = 0x3000_1004;
    regs.sp = 0x7000_1000;
    let step = ctx.step(&regs, &mem).unwrap();
    assert_eq!(step.cfa, 0x7000_1010);
    assert_eq!(step.return_address, Some(0x5678));

    // DW_CFA_val_expression r30: value is (5 + 4) directly.
    let ctx = build_ctx(
        0x3000_0000,
        &[0x0c, 0x1f, 0x00],
        0x3000_1000,
        0x100,
        &[0x0e, 0x10, 0x16, 30, 3, 0x35, 0x34, 0x22],
    );
    let mem = GuestMemory::new();
    let step = ctx.step(&regs, &mem).unwrap();
    assert_eq!(step.return_address, Some(9));
    assert_eq!(step.caller.unwrap().pc, 9);
}

#[test]
fn register_rule_undefined_ends_chain() {
    let ctx = build_ctx(0x3000_0000, &[0x0c, 0x1f, 0x00, 0x07, 30], 0x3000_1000, 0x100, &[0x0e, 0x10]);
    let mem = stack_mem();
    let mut regs = Registers::new();
    regs.pc = 0x3000_1004;
    regs.sp = 0x7000_1000;
    regs.x[30] = 0xdead_beef;
    let step = ctx.step(&regs, &mem).unwrap();
    assert_eq!(step.cfa, 0x7000_1010);
    assert_eq!(step.return_address, None);
    assert!(step.caller.is_none());

    let chain = ctx.unwind(&regs, &mem);
    assert_eq!(chain.frames.len(), 1);
    assert_eq!(chain.stop_reason, StopReason::UndefinedReturnAddress);
}

#[test]
fn register_rule_restore_returns_to_cie_rule() {
    // FDE sets r30 to same_value, then restores it back to the CIE rule (cfa-8).
    let ctx = build_ctx(
        0x3000_0000,
        &cie_base_instrs(),
        0x3000_1000,
        0x100,
        &[0x44, 0x0e, 0x10, 0x08, 30, 0xde],
    );
    let mut mem = stack_mem();
    mem.write_u64(0x7000_1008, 0x1111).unwrap();
    let mut regs = Registers::new();
    regs.pc = 0x3000_1004;
    regs.sp = 0x7000_1000;
    regs.x[30] = 0x9999;
    let step = ctx.step(&regs, &mem).unwrap();
    assert_eq!(step.return_address, Some(0x1111));
}

#[test]
fn return_address_at_end_of_fde_uses_previous_pc() {
    let ctx = build_ctx(0x3000_0000, &cie_base_instrs(), 0x3000_1000, 0x10, &[0x0e, 0x10]);
    let mem = stack_mem();
    let m = ctx.find_fde(0x3000_1010).unwrap();
    assert_eq!(m.lookup_pc, 0x3000_100f);
    let mut regs = Registers::new();
    regs.pc = 0x3000_1010;
    regs.sp = 0x7000_1000;
    let step = ctx.step(&regs, &mem).unwrap();
    assert_eq!(step.cfa, 0x7000_1010);
}

// ---------------------------------------------------------------------------
// Full call-frame chain
// ---------------------------------------------------------------------------

fn chain_ctx() -> UnwindContext {
    let section_va = 0x6000_0000u64;
    let mut buf = Vec::new();
    let cie = push_eh_cie(&mut buf, "zR", &[0x1b], 1, -8, 30, &cie_base_instrs());
    // func_a: cfa = sp + 16
    push_eh_fde(&mut buf, section_va, cie, 0x1000, 0x100, 0x1b, &[], &[0x44, 0x0e, 0x10]);
    // func_b: cfa = sp + 64, x29 saved at cfa - 16
    push_eh_fde(&mut buf, section_va, cie, 0x1100, 0x100, 0x1b, &[], &[0x44, 0x0e, 0x40, 0x05, 29, 2]);
    // func_c: cfa = sp + 32, x29 saved at cfa - 16
    push_eh_fde(&mut buf, section_va, cie, 0x1200, 0x100, 0x1b, &[], &[0x44, 0x0e, 0x20, 0x05, 29, 2]);
    let info = UnwindInfo::parse_eh_frame(&buf, section_va).unwrap();
    let mut ctx = UnwindContext::new();
    ctx.add_info("chain.so", 0, info);
    ctx
}

fn chain_mem_and_regs() -> (GuestMemory, Registers) {
    let mut mem = stack_mem();
    // frame c: sp = 0x7000_1000, cfa = 0x7000_1020
    mem.write_u64(0x7000_1000 + 24, 0x1108).unwrap();
    mem.write_u64(0x7000_1000 + 16, 0x1001).unwrap();
    // frame b: sp = 0x7000_1020, cfa = 0x7000_1060
    mem.write_u64(0x7000_1020 + 56, 0x1008).unwrap();
    mem.write_u64(0x7000_1020 + 48, 0x1002).unwrap();
    // frame a: sp = 0x7000_1060, cfa = 0x7000_1070, return address 0
    mem.write_u64(0x7000_1060 + 8, 0).unwrap();

    let mut regs = Registers::new();
    regs.pc = 0x1210;
    regs.sp = 0x7000_1000;
    regs.x[29] = 0xaaaa;
    regs.x[30] = 0xdead;
    (mem, regs)
}

#[test]
fn unwind_full_chain_from_registers() {
    let ctx = chain_ctx();
    let (mem, regs) = chain_mem_and_regs();
    let chain = ctx.unwind(&regs, &mem);

    assert_eq!(chain.stop_reason, StopReason::ReturnAddressZero);
    assert_eq!(chain.pcs(), vec![0x1210, 0x1108, 0x1008]);
    assert_eq!(chain.frames.len(), 3);

    assert_eq!(chain.frames[0].cfa, Some(0x7000_1020));
    assert_eq!(chain.frames[1].cfa, Some(0x7000_1060));
    assert_eq!(chain.frames[2].cfa, Some(0x7000_1070));
    assert_eq!(chain.frames[0].sp, 0x7000_1000);
    assert_eq!(chain.frames[1].sp, 0x7000_1020);
    assert_eq!(chain.frames[2].sp, 0x7000_1060);

    assert_eq!(chain.frames[0].registers.x[29], 0xaaaa);
    assert_eq!(chain.frames[1].registers.x[29], 0x1001);
    assert_eq!(chain.frames[2].registers.x[29], 0x1002);
    assert_eq!(chain.frames[2].registers.x[30], 0x1008);

    for (i, f) in chain.frames.iter().enumerate() {
        assert_eq!(f.module_index, Some(0));
        assert_eq!(f.is_signal_frame, false);
        assert!(f.fde_offset.is_some());
        assert!(f.cie_offset.is_some());
        let _ = i;
    }
    assert!(chain.frames[0].fde_offset.unwrap() > chain.frames[0].cie_offset.unwrap());

    // Frame limit.
    let limited = ctx.unwind_max(&regs, &mem, 2);
    assert_eq!(limited.pcs(), vec![0x1210, 0x1108]);
    assert_eq!(limited.stop_reason, StopReason::MaxFrames);

    let none = ctx.unwind_max(&regs, &mem, 0);
    assert!(none.frames.is_empty());
    assert_eq!(none.stop_reason, StopReason::MaxFrames);

    // Configured stop PC.
    let mut ctx2 = chain_ctx();
    ctx2.add_stop_pc(0x1008);
    let stopped = ctx2.unwind(&regs, &mem);
    assert_eq!(stopped.pcs(), vec![0x1210, 0x1108]);
    assert_eq!(stopped.stop_reason, StopReason::StopPc(0x1008));
}

#[test]
fn unwind_full_chain_from_cpu_state() {
    let ctx = chain_ctx();
    let (mem, regs) = chain_mem_and_regs();
    let mut cpu = Arm64CpuState::default();
    regs.apply_to_cpu(&mut cpu);
    assert_eq!(Registers::from_cpu(&cpu), regs);

    let chain = ctx.unwind_cpu(&cpu, &mem);
    assert_eq!(chain.pcs(), vec![0x1210, 0x1108, 0x1008]);
    assert_eq!(chain.stop_reason, StopReason::ReturnAddressZero);

    // Recovered registers can be fed back into a CPU state.
    let mut caller_cpu = Arm64CpuState::default();
    chain.frames[1].registers.apply_to_cpu(&mut caller_cpu);
    assert_eq!(caller_cpu.pc, 0x1108);
    assert_eq!(caller_cpu.sp, 0x7000_1020);
    assert_eq!(caller_cpu.x[29], 0x1001);
}

// ---------------------------------------------------------------------------
// CFA expressions
// ---------------------------------------------------------------------------

#[test]
fn cfa_expression_breg_deref() {
    let section_va = 0x6100_0000u64;
    let mut buf = Vec::new();
    // CFA = *(sp + 16)
    let expr = [0x8f, 0x10, 0x06];
    let mut cie_instrs = vec![0x0f, expr.len() as u8];
    cie_instrs.extend_from_slice(&expr);
    cie_instrs.extend_from_slice(&[0x9e, 0x01]); // RA at cfa-8
    let cie = push_eh_cie(&mut buf, "zR", &[0x1b], 1, -8, 30, &cie_instrs);
    push_eh_fde(&mut buf, section_va, cie, 0x2000, 0x100, 0x1b, &[], &[]);
    let info = UnwindInfo::parse_eh_frame(&buf, section_va).unwrap();
    let mut ctx = UnwindContext::new();
    ctx.add_info("expr.so", 0, info);

    let mut mem = stack_mem();
    mem.write_u64(0x7000_1010, 0x7000_2000).unwrap();
    mem.write_u64(0x7000_2000 - 8, 0x1234).unwrap();

    let mut regs = Registers::new();
    regs.pc = 0x2004;
    regs.sp = 0x7000_1000;
    let step = ctx.step(&regs, &mem).unwrap();
    assert_eq!(step.cfa, 0x7000_2000);
    assert_eq!(step.return_address, Some(0x1234));
    let caller = step.caller.unwrap();
    assert_eq!(caller.pc, 0x1234);
    assert_eq!(caller.sp, 0x7000_2000);

    let chain = ctx.unwind(&regs, &mem);
    assert_eq!(chain.frames.len(), 2);
    assert_eq!(chain.frames[0].cfa, Some(0x7000_2000));
    assert_eq!(chain.frames[1].cfa, None);
    assert_eq!(chain.stop_reason, StopReason::NoUnwindInfo(0x1234));
}

#[test]
fn expression_evaluator_ops() {
    let regs = Registers { x: {
        let mut x = [0u64; 31];
        x[3] = 0x20;
        x
    }, sp: 0x1000, pc: 0 };
    let mut mem = GuestMemory::new();
    mem.alloc_at(0x2000, 0x1000, PROT_READ | PROT_WRITE).unwrap();
    mem.write_u64(0x2010, 0xaaaa_bbbb_cccc_dddd).unwrap();
    mem.write_u32(0x2020, 0x1234_5678).unwrap();
    let ev = |expr: &[u8]| eval_expression(expr, &regs, Some(0x5000), &mem);

    // literals and arithmetic
    assert_eq!(ev(&[0x33, 0x34, 0x22]).unwrap(), 7);
    assert_eq!(ev(&[0x36, 0x12, 0x1e]).unwrap(), 36);
    assert_eq!(ev(&[0x31, 0x32, 0x16, 0x1c]).unwrap(), 1);
    assert_eq!(ev(&[0x31, 0x32, 0x14]).unwrap(), 1);
    assert_eq!(ev(&[0x31, 0x32, 0x33, 0x17]).unwrap(), 2);
    assert_eq!(ev(&[0x32, 0x23, 10]).unwrap(), 12);
    // constants of every width
    assert_eq!(ev(&[0x08, 0xfe]).unwrap(), 0xfe);
    assert_eq!(ev(&[0x09, 0xff]).unwrap(), u64::MAX);
    assert_eq!(ev(&[0x0a, 0x34, 0x12]).unwrap(), 0x1234);
    assert_eq!(ev(&[0x0b, 0xfe, 0xff]).unwrap(), (-2i64) as u64);
    assert_eq!(ev(&[0x0c, 0x78, 0x56, 0x34, 0x12]).unwrap(), 0x1234_5678);
    assert_eq!(ev(&[0x0d, 0xfe, 0xff, 0xff, 0xff]).unwrap(), (-2i64) as u64);
    assert_eq!(ev(&[0x0e, 1, 0, 0, 0, 0, 0, 0, 0]).unwrap(), 1);
    assert_eq!(ev(&[0x0f, 0xfe, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]).unwrap(), (-2i64) as u64);
    assert_eq!(ev(&[0x11, 0x7e]).unwrap(), (-2i64) as u64);
    // registers
    assert_eq!(ev(&[0x73, 0x00, 0x8f, 0x00, 0x22]).unwrap(), 0x1020);
    assert_eq!(ev(&[0x90, 0x03]).unwrap(), 0x20);
    assert_eq!(ev(&[0x92, 0x03, 0x02]).unwrap(), 0x22);
    assert_eq!(ev(&[0x53]).unwrap(), 0x20); // reg3
    assert_eq!(ev(&[0x9c, 0x34, 0x22]).unwrap(), 0x5004); // call_frame_cfa + 4
    assert_eq!(ev(&[0x91, 0x08]).unwrap(), 0x5008); // fbreg +8
    // memory
    assert_eq!(ev(&[0x0a, 0x10, 0x20, 0x06]).unwrap(), 0xaaaa_bbbb_cccc_dddd);
    assert_eq!(ev(&[0x0a, 0x20, 0x20, 0x94, 4]).unwrap(), 0x1234_5678);
    // control flow
    assert_eq!(ev(&[0x2f, 0x01, 0x00, 0x37, 0x31]).unwrap(), 1); // skip lit7 -> lit1
    // bra: sentinel 9 on the stack, cond 1 -> jumps over lit7/lit5 to the end.
    assert_eq!(ev(&[0x39, 0x31, 0x28, 0x02, 0x00, 0x37, 0x35]).unwrap(), 9); // bra taken
    assert_eq!(ev(&[0x39, 0x30, 0x28, 0x02, 0x00, 0x37, 0x35]).unwrap(), 5); // bra not taken
    // comparisons
    assert_eq!(ev(&[0x33, 0x33, 0x29]).unwrap(), 1);
    assert_eq!(ev(&[0x33, 0x34, 0x29]).unwrap(), 0);
    assert_eq!(ev(&[0x35, 0x33, 0x2b]).unwrap(), 1);
    assert_eq!(ev(&[0x33, 0x35, 0x2d]).unwrap(), 1);
    // bitwise and shifts
    assert_eq!(ev(&[0x3c, 0x3a, 0x21]).unwrap(), 0x0e); // 12 | 10
    assert_eq!(ev(&[0x3c, 0x3a, 0x1a]).unwrap(), 0x08); // 12 & 10
    assert_eq!(ev(&[0x3c, 0x3a, 0x27]).unwrap(), 0x06); // 12 ^ 10
    assert_eq!(ev(&[0x31, 0x34, 0x24]).unwrap(), 16); // 1 << 4
    assert_eq!(ev(&[0x0a, 0x40, 0x00, 0x32, 0x25]).unwrap(), 16); // 64 >> 2
    assert_eq!(ev(&[0x33, 0x20, 0x13, 0x34]).unwrap(), 4); // lit3, not, drop, lit4
    assert_eq!(ev(&[0x31, 0x1f]).unwrap(), (-1i64) as u64); // neg(1)
}

#[test]
fn expression_errors() {
    let regs = Registers::new();
    let mem = GuestMemory::new();
    assert!(matches!(
        eval_expression(&[0x22], &regs, None, &mem),
        Err(UnwindError::ExpressionStackUnderflow)
    ));
    assert!(matches!(
        eval_expression(&[0x06], &regs, None, &mem),
        Err(UnwindError::ExpressionStackUnderflow)
    ));
    assert!(matches!(
        eval_expression(&[0xf0], &regs, None, &mem),
        Err(UnwindError::UnsupportedExpressionOpcode(0xf0))
    ));
    // const 0x1000, deref: unmapped
    assert!(matches!(
        eval_expression(&[0x0a, 0x00, 0x10, 0x06], &regs, None, &mem),
        Err(UnwindError::MemoryFault { address: 0x1000, size: 8 })
    ));
    // branch out of range
    assert!(matches!(
        eval_expression(&[0x2f, 0xff, 0x7f], &regs, None, &mem),
        Err(UnwindError::InvalidExpression(_))
    ));
    // pick out of range
    assert!(matches!(
        eval_expression(&[0x31, 0x15, 0x05], &regs, None, &mem),
        Err(UnwindError::InvalidExpression(_))
    ));
    // empty expression
    assert!(matches!(
        eval_expression(&[], &regs, None, &mem),
        Err(UnwindError::ExpressionStackUnderflow)
    ));
    // unsupported register column (vector register)
    assert!(matches!(
        eval_expression(&[0x90, 0x40], &regs, None, &mem),
        Err(UnwindError::InvalidRegister(64))
    ));
}

// ---------------------------------------------------------------------------
// .debug_frame
// ---------------------------------------------------------------------------

fn push_debug_cie(
    buf: &mut Vec<u8>,
    version: u8,
    addr_size: Option<u8>,
    instrs: &[u8],
) -> usize {
    let offset = buf.len();
    let mut body = vec![version];
    body.push(0); // augmentation ""
    if let Some(s) = addr_size {
        body.push(s);
        body.push(0); // segment selector size
    }
    body.extend_from_slice(&uleb(1));
    body.extend_from_slice(&sleb(-8));
    body.extend_from_slice(&uleb(30));
    body.extend_from_slice(instrs);
    let len = (body.len() + 4) as u32;
    buf.extend_from_slice(&len.to_le_bytes());
    buf.extend_from_slice(&0xffff_ffffu32.to_le_bytes());
    buf.extend_from_slice(&body);
    offset
}

fn push_debug_fde(buf: &mut Vec<u8>, cie_offset: usize, initial: u64, range: u64, instrs: &[u8]) {
    let mut content = Vec::new();
    content.extend_from_slice(&(cie_offset as u32).to_le_bytes());
    content.extend_from_slice(&initial.to_le_bytes());
    content.extend_from_slice(&range.to_le_bytes());
    content.extend_from_slice(instrs);
    buf.extend_from_slice(&(content.len() as u32).to_le_bytes());
    buf.extend_from_slice(&content);
}

#[test]
fn debug_frame_parse_and_bias() {
    let mut buf = Vec::new();
    let cie = push_debug_cie(&mut buf, 3, None, &cie_base_instrs());
    push_debug_fde(&mut buf, cie, 0x1000, 0x100, &[0x0e, 0x10]);

    let mut info = UnwindInfo::parse_debug_frame(&buf, 0).unwrap();
    assert!(!info.is_eh_frame);
    assert_eq!(info.cies.len(), 1);
    assert_eq!(info.fdes.len(), 1);
    assert_eq!(info.cies[0].version, 3);
    assert_eq!(info.cies[0].fde_encoding, PointerEncoding::ABS_PTR);
    assert_eq!(info.fdes[0].initial_location, 0x1000);
    assert_eq!(info.fdes[0].address_range, 0x100);

    let bias = 0x2000_0000u64;
    info.set_bias(bias);
    assert_eq!(info.fde_for_pc(bias + 0x1008).unwrap().initial_location, 0x1000);
    assert_eq!(
        info.frame_row_for_pc(bias + 0x1008).unwrap().cfa,
        CfaRule::RegisterOffset { register: 31, offset: 0x10 }
    );

    // Version 4 CIE carries an explicit address size.
    let mut buf4 = Vec::new();
    let cie4 = push_debug_cie(&mut buf4, 4, Some(8), &cie_base_instrs());
    push_debug_fde(&mut buf4, cie4, 0x1000, 0x100, &[0x0e, 0x10]);
    let info4 = UnwindInfo::parse_debug_frame(&buf4, 0).unwrap();
    assert_eq!(info4.cies[0].version, 4);
    assert_eq!(info4.cies[0].address_size, 8);
    assert_eq!(info4.fdes.len(), 1);

    // 32-bit .debug_frame addresses.
    let mut buf32 = Vec::new();
    let cie32 = push_debug_cie(&mut buf32, 3, None, &cie_base_instrs());
    let mut fde = Vec::new();
    fde.extend_from_slice(&(cie32 as u32).to_le_bytes());
    fde.extend_from_slice(&0x1000u32.to_le_bytes());
    fde.extend_from_slice(&0x100u32.to_le_bytes());
    fde.extend_from_slice(&[0x0e, 0x10]);
    buf32.extend_from_slice(&(fde.len() as u32).to_le_bytes());
    buf32.extend_from_slice(&fde);
    let info32 = UnwindInfo::parse_debug_frame_32(&buf32, 0).unwrap();
    assert_eq!(info32.fdes[0].initial_location, 0x1000);

    // Context integration via add_debug_frame.
    let mut ctx = UnwindContext::new();
    let mut df = Vec::new();
    let dcie = push_debug_cie(&mut df, 3, None, &cie_base_instrs());
    push_debug_fde(&mut df, dcie, 0x1000, 0x100, &[0x0e, 0x10]);
    ctx.add_debug_frame("dbg.so", 0x2000_0000, &df, 0, 0x2000_0000).unwrap();
    let mut mem = stack_mem();
    mem.write_u64(0x7000_1008, 0x1234).unwrap();
    let mut regs = Registers::new();
    regs.pc = 0x2000_1008;
    regs.sp = 0x7000_1000;
    let step = ctx.step(&regs, &mem).unwrap();
    assert_eq!(step.cfa, 0x7000_1010);
    assert_eq!(step.return_address, Some(0x1234));
}

// ---------------------------------------------------------------------------
// Guest ELF integration (PT_GNU_EH_FRAME)
// ---------------------------------------------------------------------------

fn build_guest_elf(mem: &mut GuestMemory, base: u64) -> u64 {
    mem.alloc_at(base, 0x4000, PROT_READ | PROT_WRITE).unwrap();

    let mut elf = vec![0u8; 64];
    elf[0..4].copy_from_slice(b"\x7fELF");
    elf[4] = 2; // ELFCLASS64
    elf[5] = 1; // ELFDATA2LSB
    elf[6] = 1; // EV_CURRENT
    elf[16..18].copy_from_slice(&3u16.to_le_bytes()); // ET_DYN
    elf[18..20].copy_from_slice(&183u16.to_le_bytes()); // EM_AARCH64
    elf[32..40].copy_from_slice(&64u64.to_le_bytes()); // e_phoff
    elf[54..56].copy_from_slice(&56u16.to_le_bytes()); // e_phentsize
    elf[56..58].copy_from_slice(&2u16.to_le_bytes()); // e_phnum
    mem.write_bytes(base, &elf).unwrap();

    // PT_LOAD covering the whole image.
    let mut ph1 = [0u8; 56];
    ph1[0..4].copy_from_slice(&1u32.to_le_bytes());
    ph1[4..8].copy_from_slice(&5u32.to_le_bytes());
    ph1[16..24].copy_from_slice(&0u64.to_le_bytes());
    ph1[32..40].copy_from_slice(&0x4000u64.to_le_bytes());
    ph1[40..48].copy_from_slice(&0x4000u64.to_le_bytes());
    mem.write_bytes(base + 64, &ph1).unwrap();

    // PT_GNU_EH_FRAME pointing at .eh_frame_hdr (file/vaddr 0x2000).
    let mut ph2 = [0u8; 56];
    ph2[0..4].copy_from_slice(&0x6474_e550u32.to_le_bytes());
    ph2[16..24].copy_from_slice(&0x2000u64.to_le_bytes());
    ph2[32..40].copy_from_slice(&0x100u64.to_le_bytes());
    ph2[40..48].copy_from_slice(&0x100u64.to_le_bytes());
    mem.write_bytes(base + 64 + 56, &ph2).unwrap();

    let eh_frame_va = base + 0x2100;
    let mut eh = Vec::new();
    let cie = push_eh_cie(&mut eh, "zR", &[0x1b], 1, -8, 30, &cie_base_instrs());
    push_eh_fde(&mut eh, eh_frame_va, cie, base + 0x1000, 0x100, 0x1b, &[], &[0x44, 0x0e, 0x20]);
    mem.write_bytes(eh_frame_va, &eh).unwrap();

    // .eh_frame_hdr: version 1, eh_frame_ptr_enc = pcrel|sdata4, fde_count_enc
    // = uleb128, table_enc = datarel|sdata4, then the encoded eh_frame pointer.
    let hdr_va = base + 0x2000;
    let mut hdr = vec![1u8, 0x1b, 0x01, 0x3b];
    let rel = (eh_frame_va as i64 - (hdr_va + 4) as i64) as i32;
    hdr.extend_from_slice(&rel.to_le_bytes());
    mem.write_bytes(hdr_va, &hdr).unwrap();

    eh_frame_va
}

#[test]
fn guest_elf_module_discovers_eh_frame_from_memory() {
    let base = 0x2000_0000u64;
    let mut mem = GuestMemory::new();
    let eh_frame_va = build_guest_elf(&mut mem, base);
    assert_eq!(locate_guest_eh_frame(base, &mem).unwrap(), eh_frame_va);

    let mut ctx = UnwindContext::new();
    let idx = ctx.add_guest_elf("libguest.so", base, &mem).unwrap();
    assert_eq!(idx, 0);
    assert_eq!(ctx.modules().len(), 1);
    assert_eq!(ctx.modules()[0].info.fdes.len(), 1);

    // Stack region for the unwound frame.
    mem.alloc_at(0x7000_0000, 0x2000, PROT_READ | PROT_WRITE).unwrap();
    mem.write_u64(0x7000_1020 - 8, 0).unwrap();

    let mut cpu = Arm64CpuState::default();
    cpu.pc = base + 0x1010;
    cpu.sp = 0x7000_1000;
    let chain = ctx.unwind_cpu(&cpu, &mem);
    assert_eq!(chain.frames.len(), 1);
    assert_eq!(chain.frames[0].pc, base + 0x1010);
    assert_eq!(chain.frames[0].cfa, Some(0x7000_1020));
    assert_eq!(chain.frames[0].module_index, Some(0));
    assert_eq!(chain.stop_reason, StopReason::ReturnAddressZero);

    // Missing PT_GNU_EH_FRAME => NoEhFrame.
    let mut no_eh = GuestMemory::new();
    no_eh.alloc_at(base, 0x4000, PROT_READ | PROT_WRITE).unwrap();
    let mut hdr = [0u8; 64];
    hdr[0..4].copy_from_slice(b"\x7fELF");
    hdr[4] = 2;
    hdr[5] = 1;
    hdr[32..40].copy_from_slice(&64u64.to_le_bytes());
    hdr[54..56].copy_from_slice(&56u16.to_le_bytes());
    hdr[56..58].copy_from_slice(&1u16.to_le_bytes());
    no_eh.write_bytes(base, &hdr).unwrap();
    let mut ph = [0u8; 56];
    ph[0..4].copy_from_slice(&1u32.to_le_bytes());
    ph[32..40].copy_from_slice(&0x4000u64.to_le_bytes());
    ph[40..48].copy_from_slice(&0x4000u64.to_le_bytes());
    no_eh.write_bytes(base + 64, &ph).unwrap();
    assert!(matches!(
        locate_guest_eh_frame(base, &no_eh),
        Err(UnwindError::NoEhFrame { .. })
    ));
}

// ---------------------------------------------------------------------------
// Error paths
// ---------------------------------------------------------------------------

#[test]
fn malformed_tables_report_errors() {
    // Truncated record body.
    let err = UnwindInfo::parse_eh_frame(&[0x40, 0, 0, 0, 0, 0, 0, 0], 0).unwrap_err();
    assert!(matches!(err, UnwindError::Truncated { .. }));

    // Record length smaller than the CIE/FDE id field.
    let err = UnwindInfo::parse_eh_frame(&[0x02, 0, 0, 0, 0, 0, 0, 0], 0).unwrap_err();
    assert!(matches!(err, UnwindError::InvalidRecordLength { .. }));

    // FDE with no matching CIE.
    let mut fde_only = Vec::new();
    fde_only.extend_from_slice(&13u32.to_le_bytes());
    fde_only.extend_from_slice(&4u32.to_le_bytes()); // cie pointer => offset 0
    fde_only.extend_from_slice(&0u32.to_le_bytes());
    fde_only.extend_from_slice(&0x10u32.to_le_bytes());
    fde_only.push(0);
    let err = UnwindInfo::parse_eh_frame(&fde_only, 0).unwrap_err();
    assert!(matches!(err, UnwindError::MissingCie { fde_offset: 0, cie_offset: 0 }));

    // Unsupported CIE version.
    let mut bad_ver = Vec::new();
    let mut body = vec![9u8];
    body.extend_from_slice(b"\0");
    body.extend_from_slice(&[1, 0x78, 30]);
    bad_ver.extend_from_slice(&((body.len() + 4) as u32).to_le_bytes());
    bad_ver.extend_from_slice(&0u32.to_le_bytes());
    bad_ver.extend_from_slice(&body);
    assert_eq!(
        UnwindInfo::parse_eh_frame(&bad_ver, 0).unwrap_err(),
        UnwindError::UnsupportedVersion { version: 9 }
    );

    // Unsupported augmentation character.
    let mut bad_aug = Vec::new();
    push_eh_cie(&mut bad_aug, "zQ", &[0], 1, -8, 30, &[]);
    assert!(matches!(
        UnwindInfo::parse_eh_frame(&bad_aug, 0).unwrap_err(),
        UnwindError::UnsupportedAugmentation(_)
    ));

    // Unsupported CFA opcode is only reported when a row is evaluated.
    let ctx = build_ctx(0x3000_0000, &[0x0c, 0x1f, 0x00], 0x3000_1000, 0x100, &[0x3f]);
    let mem = stack_mem();
    let mut regs = Registers::new();
    regs.pc = 0x3000_1004;
    regs.sp = 0x7000_1000;
    assert!(matches!(
        ctx.step(&regs, &mem),
        Err(UnwindError::UnsupportedCfaOpcode(0x3f))
    ));

    // CFA register updates require a register-offset CFA.
    let ctx = build_ctx(0x3000_0000, &[0x0c, 0x1f, 0x00], 0x3000_1000, 0x100, &[0x0f, 2, 0x30, 0x00, 0x0d, 29]);
    assert!(matches!(
        ctx.step(&regs, &mem),
        Err(UnwindError::InvalidCfaUpdate(_))
    ));

    // Undefined CFA rule.
    let ctx = build_ctx(0x3000_0000, &[], 0x3000_1000, 0x100, &[]);
    assert!(matches!(
        ctx.step(&regs, &mem),
        Err(UnwindError::UndefinedCfa { pc: 0x3000_1004 })
    ));
}

#[test]
fn unwind_error_states() {
    // No FDE anywhere: leaf frame still reported, with unknown CFA.
    let ctx = UnwindContext::new();
    let mem = stack_mem();
    let mut regs = Registers::new();
    regs.pc = 0x9999_0000;
    regs.sp = 0x7000_1000;
    let chain = ctx.unwind(&regs, &mem);
    assert_eq!(chain.frames.len(), 1);
    assert_eq!(chain.frames[0].pc, 0x9999_0000);
    assert_eq!(chain.frames[0].cfa, None);
    assert_eq!(chain.stop_reason, StopReason::NoUnwindInfo(0x9999_0000));

    // Memory fault while reading the saved return address.
    let ctx = build_ctx(0x3000_0000, &cie_base_instrs(), 0x3000_1000, 0x100, &[0x0e, 0x10]);
    let mut regs = Registers::new();
    regs.pc = 0x3000_1004;
    regs.sp = 0x1234_0000; // unmapped
    let chain = ctx.unwind(&regs, &mem);
    assert!(chain.frames.is_empty());
    assert_eq!(
        chain.stop_reason,
        StopReason::Error(UnwindError::MemoryFault { address: 0x1234_0008, size: 8 })
    );
}

#[test]
fn unwind_context_supports_multiple_modules() {
    // Two modules at disjoint ranges; frame b lives in module 2.
    let mut ctx = UnwindContext::new();

    let mut buf_a = Vec::new();
    let cie_a = push_eh_cie(&mut buf_a, "zR", &[0x1b], 1, -8, 30, &cie_base_instrs());
    push_eh_fde(&mut buf_a, 0x4000_0000, cie_a, 0x4000_1000, 0x100, 0x1b, &[], &[0x0e, 0x10]);
    ctx.add_eh_frame("a.so", 0x4000_0000, &buf_a, 0x4000_0000).unwrap();

    let mut buf_b = Vec::new();
    let cie_b = push_eh_cie(&mut buf_b, "zR", &[0x1b], 1, -8, 30, &cie_base_instrs());
    push_eh_fde(&mut buf_b, 0x4000_0000, cie_b, 0x5000_1000, 0x100, 0x1b, &[], &[0x0e, 0x20]);
    ctx.add_eh_frame("b.so", 0x5000_0000, &buf_b, 0x4000_0000).unwrap();

    let mut mem = stack_mem();
    // frame in b: sp = 0x7000_1000, cfa = 0x7000_1020, ra = 0x4000_1008 (into a)
    mem.write_u64(0x7000_1000 + 24, 0x4000_1008).unwrap();
    // frame in a: sp = cfa_b = 0x7000_1020, cfa = 0x7000_1030, ra = 0
    mem.write_u64(0x7000_1020 + 8, 0).unwrap();

    let mut regs = Registers::new();
    regs.pc = 0x5000_1004;
    regs.sp = 0x7000_1000;
    let chain = ctx.unwind(&regs, &mem);
    assert_eq!(chain.pcs(), vec![0x5000_1004, 0x4000_1008]);
    assert_eq!(chain.stop_reason, StopReason::ReturnAddressZero);
    assert_eq!(chain.frames[0].module_index, Some(1));
    assert_eq!(chain.frames[1].module_index, Some(0));
    assert_eq!(chain.frames[0].cfa, Some(0x7000_1020));
    assert_eq!(chain.frames[1].cfa, Some(0x7000_1030));
}
