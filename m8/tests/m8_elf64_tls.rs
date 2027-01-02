// SPDX-License-Identifier: GPL-3.0-or-later
//! Synthetic-ELF tests for AArch64 TLS dynamic relocations in `elf64`.

use minidex_m8::elf64::{
    Elf64Image, TlsAllocator, DT_NULL, DT_RELA, DT_RELAENT, DT_RELASZ, DT_STRSZ, DT_STRTAB,
    DT_SYMENT, DT_SYMTAB, ELFCLASS64, ELFDATA2LSB, ELF_MAGIC, EM_AARCH64, PF_R, PF_W, PF_X,
    PT_DYNAMIC, PT_LOAD, PT_TLS, R_AARCH64_TLS_DTPMOD64, R_AARCH64_TLS_DTPREL64,
    R_AARCH64_TLS_TPREL64, R_AARCH64_TLSDESC, TLS_TCB_SIZE,
};
use minidex_m8::memory::GuestMemory;
use minidex_m8::M8Runtime;

const BASE: u64 = 0x1000_0000;
const GOT_DTPMOD: u64 = 0x0800;
const GOT_DTPREL: u64 = 0x0808;
const GOT_TPREL: u64 = 0x0810;
const GOT_TLSDESC: u64 = 0x0820;
const TLS_DATA_OFF: u64 = 0x0A00;
const TLS_SYM_A: u64 = 0x20;
const TLS_SYM_B: u64 = 0x28;

fn push_u64(v: &mut Vec<u8>, x: u64) {
    v.extend_from_slice(&x.to_le_bytes());
}
fn push_u32(v: &mut Vec<u8>, x: u32) {
    v.extend_from_slice(&x.to_le_bytes());
}
fn push_u16(v: &mut Vec<u8>, x: u16) {
    v.extend_from_slice(&x.to_le_bytes());
}

/// Build a synthetic AArch64 ELF with two `STT_TLS` symbols and one relocation
/// of each supported TLS kind. When `include_tls` is false, no `PT_TLS` program
/// header is emitted, so loading must fail with a clear error.
fn build_tls_elf(include_tls: bool, tls_memsz: u64, tls_align: u64) -> Vec<u8> {
    let mut buf = vec![0u8; 0x1000];

    // ELF64 header
    buf[0..4].copy_from_slice(&ELF_MAGIC);
    buf[4] = ELFCLASS64;
    buf[5] = ELFDATA2LSB;
    buf[6] = 1; // EV_CURRENT
    buf[16..18].copy_from_slice(&3u16.to_le_bytes()); // ET_DYN
    buf[18..20].copy_from_slice(&EM_AARCH64.to_le_bytes());
    buf[20..24].copy_from_slice(&1u32.to_le_bytes());
    buf[24..32].copy_from_slice(&0u64.to_le_bytes()); // e_entry
    buf[32..40].copy_from_slice(&64u64.to_le_bytes()); // e_phoff
    buf[52..54].copy_from_slice(&64u16.to_le_bytes()); // e_ehsize
    buf[54..56].copy_from_slice(&56u16.to_le_bytes()); // e_phentsize
    let phnum: u16 = if include_tls { 3 } else { 2 };
    buf[56..58].copy_from_slice(&phnum.to_le_bytes());

    let write_ph = |b: &mut [u8],
                    off: usize,
                    p_type: u32,
                    p_flags: u32,
                    p_off: u64,
                    p_va: u64,
                    p_filesz: u64,
                    p_memsz: u64,
                    p_align: u64| {
        b[off..off + 4].copy_from_slice(&p_type.to_le_bytes());
        b[off + 4..off + 8].copy_from_slice(&p_flags.to_le_bytes());
        b[off + 8..off + 16].copy_from_slice(&p_off.to_le_bytes());
        b[off + 16..off + 24].copy_from_slice(&p_va.to_le_bytes());
        b[off + 24..off + 32].copy_from_slice(&p_va.to_le_bytes());
        b[off + 32..off + 40].copy_from_slice(&p_filesz.to_le_bytes());
        b[off + 40..off + 48].copy_from_slice(&p_memsz.to_le_bytes());
        b[off + 48..off + 56].copy_from_slice(&p_align.to_le_bytes());
    };
    write_ph(
        &mut buf,
        0x40,
        PT_LOAD,
        PF_R | PF_W | PF_X,
        0,
        0,
        0x1000,
        0x1000,
        0x1000,
    );
    write_ph(
        &mut buf,
        0x78,
        PT_DYNAMIC,
        PF_R | PF_W,
        0x0700,
        0x0700,
        0x100,
        0x100,
        8,
    );
    if include_tls {
        write_ph(
            &mut buf,
            0xB0,
            PT_TLS,
            PF_R,
            TLS_DATA_OFF,
            TLS_DATA_OFF,
            8,
            tls_memsz,
            tls_align,
        );
    }

    // .dynstr
    let mut dynstr = vec![0u8];
    let mut add_str = |s: &str| -> u32 {
        let off = dynstr.len() as u32;
        dynstr.extend_from_slice(s.as_bytes());
        dynstr.push(0);
        off
    };
    let s_tls_a = add_str("tls_a");
    let s_tls_b = add_str("tls_b");
    buf[0x0400..0x0400 + dynstr.len()].copy_from_slice(&dynstr);

    // .dynsym: null, tls_a @ 0x20, tls_b @ 0x28
    let push_sym = |v: &mut Vec<u8>, name_off: u32, info: u8, value: u64| {
        push_u32(v, name_off);
        v.push(info);
        v.push(0);
        push_u16(v, 1); // defined in section 1
        push_u64(v, value);
        push_u64(v, 8);
    };
    let mut dynsym = Vec::new();
    push_u32(&mut dynsym, 0);
    dynsym.push(0);
    dynsym.push(0);
    push_u16(&mut dynsym, 0);
    push_u64(&mut dynsym, 0);
    push_u64(&mut dynsym, 0);
    push_sym(&mut dynsym, s_tls_a, 0x16, TLS_SYM_A); // STB_GLOBAL | STT_TLS
    push_sym(&mut dynsym, s_tls_b, 0x16, TLS_SYM_B);
    buf[0x0500..0x0500 + dynsym.len()].copy_from_slice(&dynsym);

    // .rela.dyn
    let mut rela = Vec::new();
    for (off, sym, ty, addend) in [
        (GOT_DTPMOD, 1u64, R_AARCH64_TLS_DTPMOD64, 0i64),
        (GOT_DTPREL, 1, R_AARCH64_TLS_DTPREL64, 4),
        (GOT_TPREL, 2, R_AARCH64_TLS_TPREL64, -8),
        (GOT_TLSDESC, 1, R_AARCH64_TLSDESC, 0),
    ] {
        push_u64(&mut rela, off);
        push_u64(&mut rela, (sym << 32) | ty as u64);
        push_u64(&mut rela, addend as u64);
    }
    buf[0x0600..0x0600 + rela.len()].copy_from_slice(&rela);

    // .dynamic
    let mut dyn_tbl = Vec::new();
    for (tag, val) in [
        (DT_STRTAB, 0x0400u64),
        (DT_STRSZ, dynstr.len() as u64),
        (DT_SYMTAB, 0x0500),
        (DT_SYMENT, 24),
        (DT_RELA, 0x0600),
        (DT_RELASZ, rela.len() as u64),
        (DT_RELAENT, 24),
        (DT_NULL, 0),
    ] {
        push_u64(&mut dyn_tbl, tag as u64);
        push_u64(&mut dyn_tbl, val);
    }
    buf[0x0700..0x0700 + dyn_tbl.len()].copy_from_slice(&dyn_tbl);

    // PT_TLS template bytes (.tdata)
    buf[0x0A00..0x0A08].copy_from_slice(&[0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88]);

    buf
}

#[test]
fn tls_relocations_apply_known_values() {
    let mut mem = GuestMemory::new();
    let elf = build_tls_elf(true, 0x40, 16);
    let img = Elf64Image::load(&elf, &mut mem, BASE).unwrap();

    assert_eq!(img.reloc_count, 4);
    let tls = img.tls.as_ref().expect("PT_TLS should be recorded");
    assert_eq!(tls.module_id, 1);
    assert_eq!(tls.tp_offset, TLS_TCB_SIZE as i64);
    assert_eq!(tls.memsz, 0x40);
    assert_eq!(tls.align, 16);
    assert_eq!(
        tls.init_image,
        vec![0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88]
    );

    // DTPMOD64 -> module id 1
    assert_eq!(mem.read_u64(BASE + GOT_DTPMOD).unwrap(), 1);
    // DTPREL64 -> st_value(0x20) + addend(4)
    assert_eq!(mem.read_u64(BASE + GOT_DTPREL).unwrap(), 0x24);
    // TPREL64 -> tp_offset(16) + st_value(0x28) + addend(-8)
    assert_eq!(mem.read_u64(BASE + GOT_TPREL).unwrap(), 0x30);

    // TLSDESC -> {resolver, tp_offset + st_value}
    let resolver = mem.read_u64(BASE + GOT_TLSDESC).unwrap();
    let arg = mem.read_u64(BASE + GOT_TLSDESC + 8).unwrap();
    assert_eq!(arg, 0x30);
    assert!(resolver != 0 && resolver != BASE + GOT_TLSDESC);
    let mut stub = [0u8; 16];
    mem.read_bytes(resolver, &mut stub).unwrap();
    let mut expected = Vec::new();
    for insn in [0xD53B_D041u32, 0xF940_0400, 0x8B01_0000, 0xD65F_03C0] {
        expected.extend_from_slice(&insn.to_le_bytes());
    }
    assert_eq!(stub.to_vec(), expected);
}

#[test]
fn tls_symbols_are_not_exported_as_addresses() {
    let mut mem = GuestMemory::new();
    let elf = build_tls_elf(true, 0x40, 16);
    let img = Elf64Image::load(&elf, &mut mem, BASE).unwrap();
    assert!(!img.exports.contains_key("tls_a"));
    assert!(!img.exports.contains_key("tls_b"));
}

#[test]
fn tls_allocator_and_multi_module_layout() {
    let mut alloc = TlsAllocator::new();
    assert_eq!(alloc.next_module_id(), 1);
    assert_eq!(alloc.next_tp_offset(), TLS_TCB_SIZE);

    // Module 1: 0x40 bytes, align 16 -> offset 0x10, next 0x50
    let (id1, off1) = alloc.allocate(0x40, 16);
    assert_eq!((id1, off1), (1, 0x10));
    // Module 2: 0x40 bytes, align 32 -> align_up(0x50) = 0x60, next 0xa0
    let (id2, off2) = alloc.allocate(0x40, 32);
    assert_eq!((id2, off2), (2, 0x60));
    assert_eq!(alloc.next_module_id(), 3);
    assert_eq!(alloc.next_tp_offset(), 0xA0);

    let mut mem = GuestMemory::new();
    let elf = build_tls_elf(true, 0x40, 16);
    let mut shared = TlsAllocator::new();
    let img1 = Elf64Image::load_with_tls(&elf, &mut mem, BASE, &mut shared).unwrap();
    let img2 = Elf64Image::load_with_tls(&elf, &mut mem, BASE + 0x0100_0000, &mut shared).unwrap();

    assert_eq!(img1.tls.as_ref().unwrap().module_id, 1);
    assert_eq!(img1.tls.as_ref().unwrap().tp_offset, 0x10);
    assert_eq!(img2.tls.as_ref().unwrap().module_id, 2);
    // Second load starts at 0x50 and has align 16 -> 0x50.
    assert_eq!(img2.tls.as_ref().unwrap().tp_offset, 0x50);

    assert_eq!(mem.read_u64(BASE + GOT_DTPMOD).unwrap(), 1);
    assert_eq!(mem.read_u64(BASE + GOT_TPREL).unwrap(), 0x30);
    let base2 = BASE + 0x0100_0000;
    assert_eq!(mem.read_u64(base2 + GOT_DTPMOD).unwrap(), 2);
    assert_eq!(mem.read_u64(base2 + GOT_TPREL).unwrap(), 0x50 + TLS_SYM_B - 8);
    assert_eq!(mem.read_u64(base2 + GOT_TLSDESC + 8).unwrap(), 0x50 + TLS_SYM_A);
}

#[test]
fn tlsdesc_resolver_returns_thread_local_address() {
    let mut rt = M8Runtime::new(None).unwrap();
    let elf = build_tls_elf(true, 0x40, 16);
    let _img = Elf64Image::load(&elf, &mut rt.mem, BASE).unwrap();
    let descriptor = BASE + GOT_TLSDESC;
    let resolver = rt.mem.read_u64(descriptor).unwrap();
    assert_eq!(rt.mem.read_u64(descriptor + 8).unwrap(), 0x30);

    let tp = 0x0000_0003_0000_1000u64;
    rt.cpu.tpidr_el0 = tp;
    rt.cpu.x[0] = descriptor;
    rt.call(resolver, 1000).unwrap();
    assert_eq!(rt.cpu.x[0], tp + 0x30);
}

#[test]
fn tls_relocation_without_pt_tls_is_rejected() {
    let mut mem = GuestMemory::new();
    let elf = build_tls_elf(false, 0x40, 16);
    let err = Elf64Image::load(&elf, &mut mem, BASE).unwrap_err().to_string();
    assert!(err.contains("PT_TLS"), "unexpected error: {err}");
}
