// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests for `m81_arm64`: synthetic ELF64 AArch64 images (built byte by
//! byte, no toolchain needed) and hand-encoded AArch64 instruction words
//! executed by the tiny interpreter.

use minidex_runtime::m81_arm64::*;

const LOAD_OFF: u64 = 0x200;
const LOAD_VADDR: u64 = 0x10000;
const SEG_FILESZ: usize = 0x220;
const SEG_MEMSZ: usize = 0x320;

const DYNSTR_VADDR: u64 = 0x10020;
const DYNSYM_VADDR: u64 = 0x10040;
const HASH_VADDR: u64 = 0x100A0;
const RELA_VADDR: u64 = 0x100C0;
const JMPREL_VADDR: u64 = 0x10130;
const DYNAMIC_VADDR: u64 = 0x10150;
const DYNAMIC_ENTRIES: usize = 13;

const RET: u32 = 0xD65F_03C0;

fn off(vaddr: u64) -> usize {
    LOAD_OFF as usize + (vaddr - LOAD_VADDR) as usize
}

fn put(buf: &mut [u8], pos: usize, data: &[u8]) {
    buf[pos..pos + data.len()].copy_from_slice(data);
}

fn put_u16(buf: &mut [u8], pos: usize, value: u16) {
    put(buf, pos, &value.to_le_bytes());
}

fn put_u32(buf: &mut [u8], pos: usize, value: u32) {
    put(buf, pos, &value.to_le_bytes());
}

fn put_u64(buf: &mut [u8], pos: usize, value: u64) {
    put(buf, pos, &value.to_le_bytes());
}

fn put_i64(buf: &mut [u8], pos: usize, value: i64) {
    put(buf, pos, &value.to_le_bytes());
}

fn write_ehdr(
    buf: &mut [u8],
    e_type: u16,
    machine: u16,
    entry: u64,
    phoff: u64,
    phnum: u16,
    shoff: u64,
    shnum: u16,
) {
    put(buf, 0, b"\x7fELF");
    buf[4] = 2;
    buf[5] = 1;
    buf[6] = 1;
    put_u16(buf, 16, e_type);
    put_u16(buf, 18, machine);
    put_u32(buf, 20, 1);
    put_u64(buf, 24, entry);
    put_u64(buf, 32, phoff);
    put_u64(buf, 40, shoff);
    put_u32(buf, 48, 0);
    put_u16(buf, 52, 64);
    put_u16(buf, 54, if phnum > 0 { 56 } else { 0 });
    put_u16(buf, 56, phnum);
    put_u16(buf, 58, if shnum > 0 { 64 } else { 0 });
    put_u16(buf, 60, shnum);
    put_u16(buf, 62, 0);
}

#[allow(clippy::too_many_arguments)]
fn write_phdr(
    buf: &mut [u8],
    index: usize,
    p_type: u32,
    flags: u32,
    offset: u64,
    vaddr: u64,
    filesz: u64,
    memsz: u64,
    align: u64,
) {
    let base = 64 + index * 56;
    put_u32(buf, base, p_type);
    put_u32(buf, base + 4, flags);
    put_u64(buf, base + 8, offset);
    put_u64(buf, base + 16, vaddr);
    put_u64(buf, base + 24, vaddr);
    put_u64(buf, base + 32, filesz);
    put_u64(buf, base + 40, memsz);
    put_u64(buf, base + 48, align);
}

fn write_sym(
    buf: &mut [u8],
    pos: usize,
    name: u32,
    info: u8,
    shndx: u16,
    value: u64,
    size: u64,
) {
    put_u32(buf, pos, name);
    buf[pos + 4] = info;
    buf[pos + 5] = 0;
    put_u16(buf, pos + 6, shndx);
    put_u64(buf, pos + 8, value);
    put_u64(buf, pos + 16, size);
}

fn write_dyn(buf: &mut [u8], pos: usize, tag: i64, val: u64) {
    put_i64(buf, pos, tag);
    put_u64(buf, pos + 8, val);
}

fn write_rela(buf: &mut [u8], pos: usize, offset: u64, r_type: u32, symbol: u32, addend: i64) {
    put_u64(buf, pos, offset);
    let info = ((symbol as u64) << 32) | r_type as u64;
    put_u64(buf, pos + 8, info);
    put_i64(buf, pos + 16, addend);
}

fn set_dynamic(buf: &mut [u8], tag: i64, val: u64) {
    let base = off(DYNAMIC_VADDR);
    for i in 0..DYNAMIC_ENTRIES {
        let pos = base + i * 16;
        let current = i64::from_le_bytes(buf[pos..pos + 8].try_into().unwrap());
        if current == tag {
            put_u64(buf, pos + 8, val);
            return;
        }
    }
    panic!("dynamic tag {tag} not found");
}

/// Synthetic ET_DYN shared object with one PT_LOAD and one PT_DYNAMIC.
///
/// Layout inside the load segment (vaddr 0x10000 <-> file offset 0x200):
///   code (RET) at 0x10000
///   .dynstr at 0x10020 ("\0ext_fn\0helper\0dword\0libc.so\0")
///   .dynsym at 0x10040 (4 entries; count comes from DT_HASH nchain)
///   DT_HASH at 0x100A0 (nbucket=1, nchain=4)
///   DT_RELA at 0x100C0: RELATIVE@0x10110, ABS64@0x10118 (dword+8),
///                        GLOB_DAT@0x10120 (ext_fn)
///   GOT slots 0x10110, 0x10118, 0x10120, 0x10128
///   DT_JMPREL at 0x10130: JUMP_SLOT@0x10128 (ext_fn)
///   dynamic table at 0x10150 (13 entries)
/// BSS tail 0x10220..0x10320.
fn build_main_elf() -> Vec<u8> {
    let mut buf = vec![0u8; 0x600];
    write_ehdr(&mut buf, ET_DYN, EM_AARCH64, LOAD_VADDR, 64, 2, 0, 0);
    write_phdr(
        &mut buf,
        0,
        PT_LOAD,
        PF_R | PF_W | PF_X,
        LOAD_OFF,
        LOAD_VADDR,
        SEG_FILESZ as u64,
        SEG_MEMSZ as u64,
        0x100,
    );
    write_phdr(
        &mut buf,
        1,
        PT_DYNAMIC,
        PF_R | PF_W,
        off(DYNAMIC_VADDR) as u64,
        DYNAMIC_VADDR,
        (DYNAMIC_ENTRIES * 16) as u64,
        (DYNAMIC_ENTRIES * 16) as u64,
        8,
    );

    put_u32(&mut buf, off(LOAD_VADDR), RET);

    let dynstr = b"\0ext_fn\0helper\0dword\0libc.so\0";
    put(&mut buf, off(DYNSTR_VADDR), dynstr);

    let symtab = off(DYNSYM_VADDR);
    write_sym(&mut buf, symtab, 0, 0, 0, 0, 0);
    write_sym(&mut buf, symtab + 24, 1, 0x12, 0, 0, 0); // ext_fn, UND FUNC GLOBAL
    write_sym(&mut buf, symtab + 48, 8, 0x12, 1, 0x10000, 0x10); // helper, defined FUNC
    write_sym(&mut buf, symtab + 72, 15, 0x11, 1, 0x10110, 8); // dword, defined OBJECT

    let hash = off(HASH_VADDR);
    put_u32(&mut buf, hash, 1); // nbucket
    put_u32(&mut buf, hash + 4, 4); // nchain == symbol count
    put_u32(&mut buf, hash + 8, 1); // bucket[0]

    let rela = off(RELA_VADDR);
    write_rela(&mut buf, rela, 0x10110, R_AARCH64_RELATIVE, 0, 0x1234);
    write_rela(&mut buf, rela + 24, 0x10118, R_AARCH64_ABS64, 3, 8);
    write_rela(&mut buf, rela + 48, 0x10120, R_AARCH64_GLOB_DAT, 1, 0);

    write_rela(&mut buf, off(JMPREL_VADDR), 0x10128, R_AARCH64_JUMP_SLOT, 1, 0);

    let dynamic = off(DYNAMIC_VADDR);
    let entries: [(i64, u64); DYNAMIC_ENTRIES] = [
        (DT_NEEDED, 21),
        (DT_HASH, HASH_VADDR),
        (DT_STRTAB, DYNSTR_VADDR),
        (DT_SYMTAB, DYNSYM_VADDR),
        (DT_STRSZ, dynstr.len() as u64),
        (DT_SYMENT, 24),
        (DT_RELA, RELA_VADDR),
        (DT_RELASZ, 72),
        (DT_RELAENT, 24),
        (DT_JMPREL, JMPREL_VADDR),
        (DT_PLTRELSZ, 24),
        (DT_PLTREL, 7),
        (DT_NULL, 0),
    ];
    for (i, (tag, val)) in entries.iter().enumerate() {
        write_dyn(&mut buf, dynamic + i * 16, *tag, *val);
    }
    buf
}

/// Minimal ET_EXEC with a `.symtab`/`.strtab` pair and no dynamic table.
fn build_symbol_section_elf() -> Vec<u8> {
    let mut buf = vec![0u8; 0x600];
    write_ehdr(&mut buf, ET_EXEC, EM_AARCH64, 0x2000, 64, 1, 0x400, 3);
    write_phdr(&mut buf, 0, PT_LOAD, PF_R | PF_X, 0x200, 0x2000, 0x100, 0x100, 0x100);

    write_sym(&mut buf, 0x200, 0, 0, 0, 0, 0);
    write_sym(&mut buf, 0x200 + 24, 1, 0x12, 1, 0x2000, 0x20);
    put(&mut buf, 0x230, b"\0static_fn\0");

    // Section header 1: .symtab (type 2, offset 0x200, size 48, link 2, entsize 24).
    let symtab_hdr = 0x400 + 64;
    put_u32(&mut buf, symtab_hdr + 4, SHT_SYMTAB);
    put_u64(&mut buf, symtab_hdr + 24, 0x200);
    put_u64(&mut buf, symtab_hdr + 32, 48);
    put_u32(&mut buf, symtab_hdr + 40, 2);
    put_u64(&mut buf, symtab_hdr + 48, 8);
    put_u64(&mut buf, symtab_hdr + 56, 24);

    // Section header 2: .strtab (type 3, offset 0x230, size 11).
    let strtab_hdr = 0x400 + 128;
    put_u32(&mut buf, strtab_hdr + 4, SHT_STRTAB);
    put_u64(&mut buf, strtab_hdr + 24, 0x230);
    put_u64(&mut buf, strtab_hdr + 32, 11);
    put_u64(&mut buf, strtab_hdr + 48, 1);
    buf
}

#[test]
fn elf_parses_header_segments_symbols_relocations_and_jump_slots() {
    let bytes = build_main_elf();
    let image = Elf64Image::parse(&bytes).expect("synthetic ELF must parse");

    assert_eq!(image.header.e_type, ET_DYN);
    assert_eq!(image.header.e_machine, EM_AARCH64);
    assert_eq!(image.header.e_entry, LOAD_VADDR);
    assert_eq!(image.header.e_phnum, 2);

    let loads = image.load_segments();
    assert_eq!(loads.len(), 1);
    assert_eq!(loads[0].p_flags, PF_R | PF_W | PF_X);
    assert_eq!(loads[0].p_vaddr, LOAD_VADDR);
    assert_eq!(loads[0].p_offset, LOAD_OFF);
    assert_eq!(loads[0].p_filesz, SEG_FILESZ as u64);
    assert_eq!(loads[0].p_memsz, SEG_MEMSZ as u64);

    assert_eq!(image.dynamic_entry(DT_SYMTAB), Some(DYNSYM_VADDR));
    assert_eq!(image.dynamic_entry(DT_JMPREL), Some(JMPREL_VADDR));
    assert_eq!(image.dynamic_entry(DT_PLTREL), Some(7));
    assert_eq!(image.needed, vec!["libc.so".to_string()]);

    assert_eq!(image.vaddr_to_offset(LOAD_VADDR), Some(LOAD_OFF as usize));
    assert_eq!(image.vaddr_to_offset(DYNAMIC_VADDR), Some(off(DYNAMIC_VADDR)));
    assert_eq!(
        image.vaddr_to_offset(LOAD_VADDR + SEG_FILESZ as u64),
        None
    );
    assert_eq!(
        image.vaddr_bytes(DYNSTR_VADDR, 7),
        Some(&b"\0ext_fn"[..7])
    );
    assert!(image
        .vaddr_bytes(LOAD_VADDR + SEG_FILESZ as u64, 8)
        .is_none());

    assert_eq!(image.dynamic_symbols.len(), 4);
    let external = &image.dynamic_symbols[1];
    assert_eq!(external.name, "ext_fn");
    assert!(external.is_function());
    assert_eq!(external.bind(), 1);
    assert_eq!(external.kind(), 2);
    assert!(!external.is_defined());
    let helper = &image.dynamic_symbols[2];
    assert_eq!(helper.name, "helper");
    assert_eq!(helper.value, 0x10000);
    assert_eq!(helper.size, 0x10);
    assert!(helper.is_defined());
    assert_eq!(image.dynamic_symbols[3].name, "dword");
    assert_eq!(image.dynamic_symbols[3].kind(), 1);

    assert_eq!(image.symbol_name(2), Some("helper"));
    assert_eq!(image.symbol_name(9), None);
    assert_eq!(image.find_symbol("helper").map(|s| s.value), Some(0x10000));
    assert!(image.find_symbol("ext_fn").is_none());
    assert_eq!(image.resolve_symbol("dword"), Some(0x10110));

    assert_eq!(image.relocations.len(), 4);
    assert_eq!(
        image.relocations[0],
        Elf64Rela {
            offset: 0x10110,
            r_type: R_AARCH64_RELATIVE,
            symbol: 0,
            addend: 0x1234,
        }
    );
    assert_eq!(
        image.relocations[1],
        Elf64Rela {
            offset: 0x10118,
            r_type: R_AARCH64_ABS64,
            symbol: 3,
            addend: 8,
        }
    );
    assert_eq!(
        image.relocations[2],
        Elf64Rela {
            offset: 0x10120,
            r_type: R_AARCH64_GLOB_DAT,
            symbol: 1,
            addend: 0,
        }
    );
    assert_eq!(
        image.relocations[3],
        Elf64Rela {
            offset: 0x10128,
            r_type: R_AARCH64_JUMP_SLOT,
            symbol: 1,
            addend: 0,
        }
    );

    assert_eq!(image.jump_slots.len(), 1);
    let slot = &image.jump_slots[0];
    assert_eq!(slot.got_vaddr, 0x10128);
    assert_eq!(slot.symbol_index, 1);
    assert_eq!(
        slot.symbol(&image).map(|s| s.name.as_str()),
        Some("ext_fn")
    );
}

#[test]
fn elf_rejects_malformed_images() {
    let valid = build_main_elf();
    Elf64Image::parse(&valid).expect("baseline image must parse");

    let mut bad = valid.clone();
    bad[0] = 0;
    assert!(Elf64Image::parse(&bad).unwrap_err().contains("not an ELF"));

    let mut bad = valid.clone();
    bad[4] = 1;
    assert!(Elf64Image::parse(&bad).unwrap_err().contains("ELF class"));

    let mut bad = valid.clone();
    bad[5] = 2;
    assert!(Elf64Image::parse(&bad).unwrap_err().contains("data encoding"));

    let mut bad = valid.clone();
    put_u16(&mut bad, 18, 62);
    assert!(Elf64Image::parse(&bad).unwrap_err().contains("machine"));

    let mut bad = valid.clone();
    put_u16(&mut bad, 16, 1);
    assert!(Elf64Image::parse(&bad).unwrap_err().contains("ELF type"));

    let bad = valid[..40].to_vec();
    assert!(Elf64Image::parse(&bad)
        .unwrap_err()
        .contains("truncated ELF header"));

    let mut bad = valid.clone();
    put_u16(&mut bad, 56, 0);
    assert!(Elf64Image::parse(&bad)
        .unwrap_err()
        .contains("no program headers"));

    let mut bad = valid.clone();
    put_u32(&mut bad, 64, 4); // PT_LOAD -> PT_NOTE
    assert!(Elf64Image::parse(&bad).unwrap_err().contains("no PT_LOAD"));

    let mut bad = valid.clone();
    put_u64(&mut bad, 64 + 32, 0x1000); // p_filesz > p_memsz
    assert!(Elf64Image::parse(&bad)
        .unwrap_err()
        .contains("smaller than p_filesz"));

    let mut bad = valid.clone();
    put_u64(&mut bad, 64 + 8, 0x204); // p_offset not congruent with p_vaddr mod p_align
    assert!(Elf64Image::parse(&bad)
        .unwrap_err()
        .contains("not congruent"));

    let mut bad = valid.clone();
    put_u64(&mut bad, 64 + 48, 3); // p_align not a power of two
    assert!(Elf64Image::parse(&bad)
        .unwrap_err()
        .contains("not a power of two"));

    let mut bad = valid.clone();
    put_i64(&mut bad, off(DYNAMIC_VADDR) + 12 * 16, DT_STRTAB); // drop DT_NULL
    assert!(Elf64Image::parse(&bad)
        .unwrap_err()
        .contains("not terminated"));

    let mut bad = valid.clone();
    set_dynamic(&mut bad, DT_SYMENT, 16);
    assert!(Elf64Image::parse(&bad).unwrap_err().contains("DT_SYMENT"));

    let mut bad = valid.clone();
    set_dynamic(&mut bad, DT_RELASZ, 70);
    assert!(Elf64Image::parse(&bad)
        .unwrap_err()
        .contains("RELA table size"));

    let mut bad = valid.clone();
    write_rela(&mut bad, off(JMPREL_VADDR), 0x10128, 0x1234, 1, 0);
    assert!(Elf64Image::parse(&bad)
        .unwrap_err()
        .contains("unsupported PLT relocation type"));

    let mut bad = valid.clone();
    set_dynamic(&mut bad, DT_PLTREL, 17);
    assert!(Elf64Image::parse(&bad).unwrap_err().contains("DT_PLTREL"));

    let mut bad = valid.clone();
    put_u32(&mut bad, off(DYNSYM_VADDR) + 24, 0xFFFF); // symbol 1 name offset
    assert!(Elf64Image::parse(&bad)
        .unwrap_err()
        .contains("symbol 1 name"));

    let mut bad = valid.clone();
    put_u64(&mut bad, 40, 0x10000); // e_shoff past end of file
    put_u16(&mut bad, 58, 64);
    put_u16(&mut bad, 60, 2);
    assert!(Elf64Image::parse(&bad)
        .unwrap_err()
        .contains("section header table"));

    // Truncated file: the last program header cannot be read.
    let bad = valid[..90].to_vec();
    assert!(Elf64Image::parse(&bad).is_err());
}

#[test]
fn elf_parses_section_symbol_table() {
    let bytes = build_symbol_section_elf();
    let image = Elf64Image::parse(&bytes).expect("section-only ELF must parse");
    assert_eq!(image.header.e_type, ET_EXEC);
    assert_eq!(image.header.e_entry, 0x2000);
    assert!(image.dynamic_symbols.is_empty());
    assert_eq!(image.symbols.len(), 2);

    let sym = image.find_symbol("static_fn").expect("static_fn found");
    assert_eq!(sym.value, 0x2000);
    assert_eq!(sym.size, 0x20);
    assert!(sym.is_function());
    assert_eq!(sym.bind(), 1);
    assert_eq!(image.resolve_symbol("static_fn"), Some(0x2000));
}

#[test]
fn elf_maps_segments_and_applies_relocations() {
    let bytes = build_main_elf();
    let image = Elf64Image::parse(&bytes).unwrap();
    let bias = 0x10_0000u64;
    let (mut memory, entry) = map_image(&image, bias).unwrap();
    assert_eq!(entry, bias + LOAD_VADDR);
    assert_eq!(memory.base(), bias + LOAD_VADDR);
    assert_eq!(memory.len(), 0x1000);
    assert_eq!(memory.read_u32(entry).unwrap(), RET);

    let mut resolver = |name: &str| match name {
        "ext_fn" => Some(0x7fff_2000),
        _ => None,
    };
    apply_relocations(&mut memory, &image, bias, &mut resolver).unwrap();

    // R_AARCH64_RELATIVE: bias + addend.
    assert_eq!(
        memory.read_u64(bias + 0x10110).unwrap(),
        bias + 0x1234
    );
    // R_AARCH64_ABS64: dword (0x10110) + addend 8, plus bias.
    assert_eq!(
        memory.read_u64(bias + 0x10118).unwrap(),
        bias + 0x10118
    );
    // GLOB_DAT and JUMP_SLOT resolve through the external symbol.
    assert_eq!(memory.read_u64(bias + 0x10120).unwrap(), 0x7fff_2000);
    assert_eq!(memory.read_u64(bias + 0x10128).unwrap(), 0x7fff_2000);
    // The BSS tail is zero-filled.
    assert_eq!(memory.read_u64(bias + 0x10220).unwrap(), 0);
    assert_eq!(memory.read_u64(bias + 0x10318).unwrap(), 0);

    let mut missing = |_: &str| None;
    let mut untouched = memory.clone();
    let err = apply_relocations(&mut untouched, &image, bias, &mut missing).unwrap_err();
    assert!(err.contains("unresolved symbol: ext_fn"), "{err}");

    // An unsupported relocation type parses but fails at apply time.
    let mut bad_bytes = build_main_elf();
    write_rela(&mut bad_bytes, off(RELA_VADDR), 0x10110, 999, 0, 0);
    let bad = Elf64Image::parse(&bad_bytes).unwrap();
    let (mut bad_memory, _) = map_image(&bad, bias).unwrap();
    let mut fallback = |_: &str| Some(0);
    let err = apply_relocations(&mut bad_memory, &bad, bias, &mut fallback).unwrap_err();
    assert!(err.contains("unsupported relocation type 999"), "{err}");

    // A mis-sized image span is rejected.
    let mut huge_bytes = build_main_elf();
    put_u64(&mut huge_bytes, 64 + 40, 0x8000_0000); // p_memsz
    let huge = Elf64Image::parse(&huge_bytes).unwrap();
    let err = map_image(&huge, bias).unwrap_err();
    assert!(err.contains("exceeds"), "{err}");
}

#[test]
fn alignment_helpers_round() {
    assert_eq!(align_down(0x1234, 0x1000), Some(0x1000));
    assert_eq!(align_up(0x1001, 0x1000), Some(0x2000));
    assert_eq!(align_up(0x1000, 0x1000), Some(0x1000));
    assert_eq!(align_down(0x10, 0), None);
    assert_eq!(align_up(0x10, 3), None);
}

#[test]
fn decoder_recognizes_hand_encoded_subset() {
    assert_eq!(
        decode(0xD280_00A0),
        DecodedInsn::Movz {
            rd: 0,
            imm: 5,
            shift: 0,
            wide: true,
        }
    );
    assert_eq!(
        decode(0x5280_0020),
        DecodedInsn::Movz {
            rd: 0,
            imm: 1,
            shift: 0,
            wide: false,
        }
    );
    assert_eq!(
        decode(0xF2A2_4680),
        DecodedInsn::Movk {
            rd: 0,
            imm: 0x1234,
            shift: 16,
            wide: true,
        }
    );
    assert_eq!(
        decode(0x9280_0000),
        DecodedInsn::Movn {
            rd: 0,
            imm: 0,
            shift: 0,
            wide: true,
        }
    );
    assert_eq!(
        decode(0x9100_0400),
        DecodedInsn::AddSubImm {
            rd: 0,
            rn: 0,
            imm12: 1,
            shift12: false,
            sub: false,
            set_flags: false,
            wide: true,
        }
    );
    assert_eq!(
        decode(0xF100_0421),
        DecodedInsn::AddSubImm {
            rd: 1,
            rn: 1,
            imm12: 1,
            shift12: false,
            sub: true,
            set_flags: true,
            wide: true,
        }
    );
    assert_eq!(
        decode(0xF100_003F),
        DecodedInsn::AddSubImm {
            rd: 31,
            rn: 1,
            imm12: 0,
            shift12: false,
            sub: true,
            set_flags: true,
            wide: true,
        }
    );
    assert_eq!(
        decode(0x8B00_0021),
        DecodedInsn::AddSubReg {
            rd: 1,
            rn: 1,
            rm: 0,
            shift: Shift::Lsl,
            amount: 0,
            sub: false,
            set_flags: false,
            wide: true,
        }
    );
    assert_eq!(
        decode(0xCB01_0000),
        DecodedInsn::AddSubReg {
            rd: 0,
            rn: 0,
            rm: 1,
            shift: Shift::Lsl,
            amount: 0,
            sub: true,
            set_flags: false,
            wide: true,
        }
    );
    assert_eq!(
        decode(0xEB01_001F),
        DecodedInsn::AddSubReg {
            rd: 31,
            rn: 0,
            rm: 1,
            shift: Shift::Lsl,
            amount: 0,
            sub: true,
            set_flags: true,
            wide: true,
        }
    );
    assert_eq!(
        decode(0xF940_0020),
        DecodedInsn::LoadStore {
            rt: 0,
            rn: 1,
            offset: 0,
            size: 3,
            load: true,
        }
    );
    assert_eq!(
        decode(0xF900_07E0),
        DecodedInsn::LoadStore {
            rt: 0,
            rn: 31,
            offset: 8,
            size: 3,
            load: false,
        }
    );
    assert_eq!(
        decode(0xB900_0440),
        DecodedInsn::LoadStore {
            rt: 0,
            rn: 2,
            offset: 4,
            size: 2,
            load: false,
        }
    );
    assert_eq!(
        decode(0x1400_0000),
        DecodedInsn::Branch {
            link: false,
            offset: 0,
        }
    );
    assert_eq!(
        decode(0x97FF_FFFF),
        DecodedInsn::Branch {
            link: true,
            offset: -4,
        }
    );
    assert_eq!(
        decode(0xD65F_03C0),
        DecodedInsn::BranchReg {
            link: false,
            ret: true,
            rn: 30,
        }
    );
    assert_eq!(
        decode(0xD61F_0020),
        DecodedInsn::BranchReg {
            link: false,
            ret: false,
            rn: 1,
        }
    );
    assert_eq!(
        decode(0xD63F_0040),
        DecodedInsn::BranchReg {
            link: true,
            ret: false,
            rn: 2,
        }
    );
    assert_eq!(
        decode(0x5400_0040),
        DecodedInsn::CondBranch {
            cond: 0,
            offset: 8,
        }
    );
    assert_eq!(
        decode(0x54FF_FFC0),
        DecodedInsn::CondBranch {
            cond: 0,
            offset: -8,
        }
    );
    assert_eq!(
        decode(0xB400_0080),
        DecodedInsn::CompareBranch {
            nonzero: false,
            wide: true,
            rt: 0,
            offset: 16,
        }
    );
    assert_eq!(
        decode(0xB5FF_FFE1),
        DecodedInsn::CompareBranch {
            nonzero: true,
            wide: true,
            rt: 1,
            offset: -4,
        }
    );
    assert_eq!(decode(0xD503_201F), DecodedInsn::Nop);
    assert_eq!(decode(0x0000_0000), DecodedInsn::Unsupported(0));
}

fn run_words(
    words: &[u32],
    base: u64,
    mem_len: usize,
    args: &[u64],
) -> Result<u64, String> {
    let mut bytes = vec![0u8; mem_len];
    for (i, word) in words.iter().enumerate() {
        bytes[i * 4..i * 4 + 4].copy_from_slice(&word.to_le_bytes());
    }
    let mut interp = Interpreter::new(base, LinearMemory::from_bytes(base, bytes));
    interp.call(args)
}

#[test]
fn executes_arithmetic_functions() {
    // add x0, x0, x1; ret
    assert_eq!(
        run_words(&[0x8B01_0000, RET], 0x1000, 0x100, &[20, 22]),
        Ok(42)
    );
    // sub x0, x0, x1; ret
    assert_eq!(
        run_words(&[0xCB01_0000, RET], 0x1000, 0x100, &[50, 8]),
        Ok(42)
    );
    // 32-bit wrap: add w0, w0, #1; ret
    assert_eq!(
        run_words(&[0x1100_0400, RET], 0x1000, 0x100, &[0xffff_ffff]),
        Ok(0)
    );
    // movz x0, #0x2345; movk x0, #1, lsl #16; ret
    assert_eq!(
        run_words(&[0xD284_68A0, 0xF2A0_0020, RET], 0x1000, 0x100, &[]),
        Ok(0x12345)
    );
    // movn x0, #0; ret
    assert_eq!(
        run_words(&[0x9280_0000, RET], 0x1000, 0x100, &[]),
        Ok(u64::MAX)
    );
    // movz w0, #7; add w0, w0, #1; ret
    assert_eq!(
        run_words(&[0x5280_00E0, 0x1100_0400, RET], 0x1000, 0x100, &[]),
        Ok(8)
    );
}

#[test]
fn executes_loop_sum_with_decrement_and_branch() {
    // x0 = n
    // 0x1000 movz x1, #0
    // 0x1004 loop: cbz x0, done
    // 0x1008 add x1, x1, x0
    // 0x100c sub x0, x0, #1
    // 0x1010 b loop
    // 0x1014 done: add x0, x1, #0
    // 0x1018 ret
    let program = [
        0xD280_0001,
        0xB400_0080,
        0x8B00_0021,
        0xF100_0400,
        0x17FF_FFFD,
        0x9100_0020,
        RET,
    ];
    assert_eq!(run_words(&program, 0x1000, 0x100, &[0]), Ok(0));
    assert_eq!(run_words(&program, 0x1000, 0x100, &[10]), Ok(55));
    assert_eq!(run_words(&program, 0x1000, 0x100, &[100]), Ok(5050));
}

#[test]
fn executes_call_and_return_with_link_register() {
    // main:
    // 0x1000 movz x9, #0x2000
    // 0x1004 str x30, [x9]        ; save caller LR
    // 0x1008 bl double            ; -> 0x1018
    // 0x100c add x0, x0, #1
    // 0x1010 ldr x30, [x9]        ; restore LR
    // 0x1014 ret
    // 0x1018 double: add x0, x0, x0
    // 0x101c ret
    let program = [
        0xD284_0009,
        0xF900_013E,
        0x9400_0004,
        0x9100_0400,
        0xF940_013E,
        RET,
        0x8B00_0000,
        RET,
    ];
    assert_eq!(run_words(&program, 0x1000, 0x1100, &[20]), Ok(41));
    assert_eq!(run_words(&program, 0x1000, 0x1100, &[0]), Ok(1));
}

#[test]
fn executes_indirect_branch_and_call() {
    // BLR: function pointer in x2.
    // 0x1000 movz x9, #0x2000
    // 0x1004 str x30, [x9]
    // 0x1008 movz x2, #0x101c
    // 0x100c blr x2
    // 0x1010 add x0, x0, #1
    // 0x1014 ldr x30, [x9]
    // 0x1018 ret
    // 0x101c add x0, x0, #7
    // 0x1020 ret
    let blr_program = [
        0xD284_0009,
        0xF900_013E,
        0xD282_0382,
        0xD63F_0040,
        0x9100_0400,
        0xF940_013E,
        RET,
        0x9100_1C00,
        RET,
    ];
    assert_eq!(run_words(&blr_program, 0x1000, 0x1100, &[5]), Ok(13));

    // BR: tail jump without touching x30.
    // 0x1000 movz x2, #0x1010
    // 0x1004 br x2
    // 0x1010 movz x0, #9
    // 0x1014 ret
    let br_program = [0xD282_0202, 0xD61F_0040, 0, 0, 0xD280_0120, RET];
    assert_eq!(run_words(&br_program, 0x1000, 0x100, &[]), Ok(9));
}

#[test]
fn executes_conditional_branch_on_compare() {
    // returns 1 if x0 >= x1 else 0:
    // 0x1000 cmp x0, x1
    // 0x1004 b.lt else (+12)
    // 0x1008 movz x0, #1
    // 0x100c ret
    // 0x1010 else: movz x0, #0
    // 0x1014 ret
    let program = [0xEB01_001F, 0x5400_006B, 0xD280_0020, RET, 0xD280_0000, RET];
    assert_eq!(run_words(&program, 0x1000, 0x100, &[5, 3]), Ok(1));
    assert_eq!(run_words(&program, 0x1000, 0x100, &[3, 5]), Ok(0));
    assert_eq!(run_words(&program, 0x1000, 0x100, &[4, 4]), Ok(1));
}

#[test]
fn executes_loads_and_stores_in_linear_memory() {
    // 0x1000 movz x2, #0x2000
    // 0x1004 str x0, [x2, #8]
    // 0x1008 ldr x1, [x2, #8]
    // 0x100c add x0, x1, #1
    // 0x1010 str w0, [x2, #4]    ; truncates to 32 bits
    // 0x1014 ldr w1, [x2, #4]
    // 0x1018 add x0, x1, #0
    // 0x101c ret
    let program = [
        0xD284_0002,
        0xF900_0440,
        0xF940_0441,
        0x9100_0420,
        0xB900_0440,
        0xB940_0441,
        0x9100_0020,
        RET,
    ];
    let mut bytes = vec![0u8; 0x1100];
    for (i, word) in program.iter().enumerate() {
        bytes[i * 4..i * 4 + 4].copy_from_slice(&word.to_le_bytes());
    }
    let mut interp = Interpreter::new(0x1000, LinearMemory::from_bytes(0x1000, bytes));
    let arg = 0x1_0000_0029u64;
    assert_eq!(interp.call(&[arg]).unwrap(), 0x2a);
    assert_eq!(interp.memory.read_u64(0x2008).unwrap(), arg);
    assert_eq!(interp.memory.read_u32(0x2004).unwrap(), 0x2a);
    assert_eq!(interp.cpu.arg(0), Some(0x2a));
    assert_eq!(interp.cpu.return_value(), 0x2a);
}

#[test]
fn executes_pointer_loop_over_linear_memory() {
    // sum_array(ptr=x0, count=x1):
    // 0x1000 movz x2, #0
    // 0x1004 loop: cbz x1, done (+24 -> 0x101c)
    // 0x1008 ldr x3, [x0]
    // 0x100c add x2, x2, x3
    // 0x1010 add x0, x0, #8
    // 0x1014 sub x1, x1, #1
    // 0x1018 b loop (-20 -> 0x1004)
    // 0x101c done: add x0, x2, #0
    // 0x1020 ret
    let program = [
        0xD280_0002,
        0xB400_00C1,
        0xF940_0003,
        0x8B03_0042,
        0x9100_2000,
        0xF100_0421,
        0x17FF_FFFB,
        0x9100_0040,
        RET,
    ];
    let mut bytes = vec![0u8; 0x100];
    for (i, word) in program.iter().enumerate() {
        bytes[i * 4..i * 4 + 4].copy_from_slice(&word.to_le_bytes());
    }
    for (i, value) in [10u64, 20, 30, 40].iter().enumerate() {
        bytes[0x40 + i * 8..0x48 + i * 8].copy_from_slice(&value.to_le_bytes());
    }
    let mut interp = Interpreter::new(0x1000, LinearMemory::from_bytes(0x1000, bytes));
    assert_eq!(interp.call(&[0x1040, 4]).unwrap(), 100);
    assert_eq!(interp.call(&[0x1040, 0]).unwrap(), 0);
    assert_eq!(interp.call(&[0x1040, 2]).unwrap(), 30);
}

#[test]
fn interpreter_reports_unsupported_faults_and_step_limit() {
    let mut interp = Interpreter::new(0x1000, LinearMemory::new(0x1000, 0x100));
    let err = interp.call(&[]).unwrap_err();
    assert!(err.contains("unsupported instruction 0x00000000"), "{err}");

    let mem = LinearMemory::from_bytes(0x1000, 0x1400_0000u32.to_le_bytes().to_vec());
    let mut interp = Interpreter::new(0x1000, mem);
    interp.step_limit = 25;
    let err = interp.call(&[]).unwrap_err();
    assert!(err.contains("step limit 25"), "{err}");

    let mut code = Vec::new();
    for word in [0xD284_0002u32, 0xF940_0040, RET] {
        code.extend_from_slice(&word.to_le_bytes());
    }
    let mut interp = Interpreter::new(0x1000, LinearMemory::from_bytes(0x1000, code));
    let err = interp.call(&[]).unwrap_err();
    assert!(err.contains("out-of-bounds memory access"), "{err}");
    assert!(err.contains("pc 0x1004"), "{err}");

    let mem = LinearMemory::from_bytes(0x1000, vec![0u8; 0x20]);
    let mut interp = Interpreter::new(0x1002, mem);
    let err = interp.call(&[]).unwrap_err();
    assert!(err.contains("unaligned program counter"), "{err}");

    let mem = LinearMemory::from_bytes(0x1000, RET.to_le_bytes().to_vec());
    let mut interp = Interpreter::new(0x1000, mem);
    let err = interp.call(&[0; 9]).unwrap_err();
    assert!(err.contains("too many arguments"), "{err}");
}

#[test]
fn linear_memory_bounds_are_enforced() {
    let mut mem = LinearMemory::new(0x1000, 0x10);
    assert_eq!(mem.base(), 0x1000);
    assert_eq!(mem.len(), 0x10);
    assert!(!mem.is_empty());
    assert_eq!(mem.end(), 0x1010);
    assert!(mem.read_u8(0xfff).is_err());
    assert!(mem.read_u8(0x1010).is_err());
    assert!(mem.write_u32(0x100e, 1).is_err());
    mem.write_u64(0x1008, 0x0123_4567_89AB_CDEF).unwrap();
    assert_eq!(mem.read_u64(0x1008).unwrap(), 0x0123_4567_89AB_CDEF);
    assert_eq!(mem.read_u16(0x1008).unwrap(), 0xCDEF);
    assert_eq!(mem.read_u8(0x100f).unwrap(), 0x01);
    assert_eq!(mem.read_bytes(0x1000, 0x10).unwrap().len(), 0x10);
    assert_eq!(mem.read_bytes(0x1000, 0x11).unwrap_err().contains("out-of-bounds"), true);
}

fn run_program_with(
    words: &[u32],
    base: u64,
    mem_len: usize,
    args: &[u64],
    patch: impl FnOnce(&mut [u8]),
) -> Result<(u64, Interpreter), String> {
    let mut bytes = vec![0u8; mem_len];
    patch(&mut bytes);
    for (i, word) in words.iter().enumerate() {
        bytes[i * 4..i * 4 + 4].copy_from_slice(&word.to_le_bytes());
    }
    let mut interp = Interpreter::new(base, LinearMemory::from_bytes(base, bytes));
    let ret = interp.call(args)?;
    Ok((ret, interp))
}

#[test]
fn decoder_recognizes_logical_and_move_forms() {
    assert_eq!(
        decode(0x8A02_0020),
        DecodedInsn::LogicalReg {
            rd: 0,
            rn: 1,
            rm: 2,
            shift: Shift::Lsl,
            amount: 0,
            op: LogicalOp::And,
            invert: false,
            set_flags: false,
            wide: true,
        }
    );
    assert_eq!(
        decode(0xAA05_1083),
        DecodedInsn::LogicalReg {
            rd: 3,
            rn: 4,
            rm: 5,
            shift: Shift::Lsl,
            amount: 4,
            op: LogicalOp::Orr,
            invert: false,
            set_flags: false,
            wide: true,
        }
    );
    assert_eq!(
        decode(0xCA48_20E6),
        DecodedInsn::LogicalReg {
            rd: 6,
            rn: 7,
            rm: 8,
            shift: Shift::Lsr,
            amount: 8,
            op: LogicalOp::Eor,
            invert: false,
            set_flags: false,
            wide: true,
        }
    );
    assert_eq!(
        decode(0xEA8B_0949),
        DecodedInsn::LogicalReg {
            rd: 9,
            rn: 10,
            rm: 11,
            shift: Shift::Asr,
            amount: 2,
            op: LogicalOp::And,
            invert: false,
            set_flags: true,
            wide: true,
        }
    );
    for (word, op, set_flags) in [
        (0x8A22_0020u32, LogicalOp::And, false),
        (0xAA22_0020, LogicalOp::Orr, false),
        (0xCA22_0020, LogicalOp::Eor, false),
        (0xEA22_0020, LogicalOp::And, true),
    ] {
        assert_eq!(
            decode(word),
            DecodedInsn::LogicalReg {
                rd: 0,
                rn: 1,
                rm: 2,
                shift: Shift::Lsl,
                amount: 0,
                op,
                invert: true,
                set_flags,
                wide: true,
            }
        );
    }
    assert_eq!(
        decode(0x0A02_0020),
        DecodedInsn::LogicalReg {
            rd: 0,
            rn: 1,
            rm: 2,
            shift: Shift::Lsl,
            amount: 0,
            op: LogicalOp::And,
            invert: false,
            set_flags: false,
            wide: false,
        }
    );
    // MOV / MVN / TST aliases of the shifted-register forms.
    assert_eq!(
        decode(0xAA01_03E0),
        DecodedInsn::LogicalReg {
            rd: 0,
            rn: 31,
            rm: 1,
            shift: Shift::Lsl,
            amount: 0,
            op: LogicalOp::Orr,
            invert: false,
            set_flags: false,
            wide: true,
        }
    );
    assert_eq!(
        decode(0xAA21_03E0),
        DecodedInsn::LogicalReg {
            rd: 0,
            rn: 31,
            rm: 1,
            shift: Shift::Lsl,
            amount: 0,
            op: LogicalOp::Orr,
            invert: true,
            set_flags: false,
            wide: true,
        }
    );
    assert_eq!(
        decode(0xEA01_001F),
        DecodedInsn::LogicalReg {
            rd: 31,
            rn: 0,
            rm: 1,
            shift: Shift::Lsl,
            amount: 0,
            op: LogicalOp::And,
            invert: false,
            set_flags: true,
            wide: true,
        }
    );
    // Logical immediates and TST/MOV bitmask aliases.
    assert_eq!(
        decode(0x9240_1C20),
        DecodedInsn::LogicalImm {
            rd: 0,
            rn: 1,
            imm: 0xff,
            op: LogicalOp::And,
            set_flags: false,
            wide: true,
        }
    );
    assert_eq!(
        decode(0xB240_3FE0),
        DecodedInsn::LogicalImm {
            rd: 0,
            rn: 31,
            imm: 0xffff,
            op: LogicalOp::Orr,
            set_flags: false,
            wide: true,
        }
    );
    assert_eq!(
        decode(0xD278_1C20),
        DecodedInsn::LogicalImm {
            rd: 0,
            rn: 1,
            imm: 0xff00,
            op: LogicalOp::Eor,
            set_flags: false,
            wide: true,
        }
    );
    assert_eq!(
        decode(0xF240_0C20),
        DecodedInsn::LogicalImm {
            rd: 0,
            rn: 1,
            imm: 0xf,
            op: LogicalOp::And,
            set_flags: true,
            wide: true,
        }
    );
    assert_eq!(
        decode(0x1218_9C20),
        DecodedInsn::LogicalImm {
            rd: 0,
            rn: 1,
            imm: 0xff00,
            op: LogicalOp::And,
            set_flags: false,
            wide: false,
        }
    );
    assert_eq!(
        decode(0x3200_83E0),
        DecodedInsn::LogicalImm {
            rd: 0,
            rn: 31,
            imm: 1,
            op: LogicalOp::Orr,
            set_flags: false,
            wide: false,
        }
    );
    assert_eq!(
        decode(0xF240_0C1F),
        DecodedInsn::LogicalImm {
            rd: 31,
            rn: 0,
            imm: 0xf,
            op: LogicalOp::And,
            set_flags: true,
            wide: true,
        }
    );
    // Unallocated encodings stay Unsupported.
    assert_eq!(decode(0x9200_FC20), DecodedInsn::Unsupported(0x9200_FC20));
    assert_eq!(decode(0x1240_0C20), DecodedInsn::Unsupported(0x1240_0C20));
    assert_eq!(decode(0xFFFF_FFFF), DecodedInsn::Unsupported(0xFFFF_FFFF));
}

#[test]
fn decoder_recognizes_multiply_divide_and_shift_forms() {
    assert_eq!(
        decode(0x9B02_0C20),
        DecodedInsn::MulAcc {
            rd: 0,
            rn: 1,
            rm: 2,
            ra: 3,
            sub: false,
            wide: true,
        }
    );
    assert_eq!(
        decode(0x9B02_8C20),
        DecodedInsn::MulAcc {
            rd: 0,
            rn: 1,
            rm: 2,
            ra: 3,
            sub: true,
            wide: true,
        }
    );
    assert_eq!(
        decode(0x9B02_7C20),
        DecodedInsn::MulAcc {
            rd: 0,
            rn: 1,
            rm: 2,
            ra: 31,
            sub: false,
            wide: true,
        }
    );
    assert_eq!(
        decode(0x9B02_FC20),
        DecodedInsn::MulAcc {
            rd: 0,
            rn: 1,
            rm: 2,
            ra: 31,
            sub: true,
            wide: true,
        }
    );
    assert_eq!(
        decode(0x1B02_0C20),
        DecodedInsn::MulAcc {
            rd: 0,
            rn: 1,
            rm: 2,
            ra: 3,
            sub: false,
            wide: false,
        }
    );
    assert_eq!(
        decode(0x9B22_0C20),
        DecodedInsn::MulLong {
            rd: 0,
            rn: 1,
            rm: 2,
            ra: 3,
            sub: false,
            signed: true,
        }
    );
    assert_eq!(
        decode(0x9B22_8C20),
        DecodedInsn::MulLong {
            rd: 0,
            rn: 1,
            rm: 2,
            ra: 3,
            sub: true,
            signed: true,
        }
    );
    assert_eq!(
        decode(0x9BA2_0C20),
        DecodedInsn::MulLong {
            rd: 0,
            rn: 1,
            rm: 2,
            ra: 3,
            sub: false,
            signed: false,
        }
    );
    assert_eq!(
        decode(0x9BA2_8C20),
        DecodedInsn::MulLong {
            rd: 0,
            rn: 1,
            rm: 2,
            ra: 3,
            sub: true,
            signed: false,
        }
    );
    assert_eq!(
        decode(0x9B42_7C20),
        DecodedInsn::MulHigh {
            rd: 0,
            rn: 1,
            rm: 2,
            signed: true,
        }
    );
    assert_eq!(
        decode(0x9BC2_7C20),
        DecodedInsn::MulHigh {
            rd: 0,
            rn: 1,
            rm: 2,
            signed: false,
        }
    );
    assert_eq!(decode(0x9B42_1420), DecodedInsn::Unsupported(0x9B42_1420));
    assert_eq!(
        decode(0x9AC2_0820),
        DecodedInsn::Divide {
            rd: 0,
            rn: 1,
            rm: 2,
            signed: false,
            wide: true,
        }
    );
    assert_eq!(
        decode(0x9AC2_0C20),
        DecodedInsn::Divide {
            rd: 0,
            rn: 1,
            rm: 2,
            signed: true,
            wide: true,
        }
    );
    assert_eq!(
        decode(0x1AC2_0820),
        DecodedInsn::Divide {
            rd: 0,
            rn: 1,
            rm: 2,
            signed: false,
            wide: false,
        }
    );
    assert_eq!(
        decode(0x9AC2_2020),
        DecodedInsn::ShiftVar {
            rd: 0,
            rn: 1,
            rm: 2,
            shift: Shift::Lsl,
            wide: true,
        }
    );
    assert_eq!(
        decode(0x9AC2_2420),
        DecodedInsn::ShiftVar {
            rd: 0,
            rn: 1,
            rm: 2,
            shift: Shift::Lsr,
            wide: true,
        }
    );
    assert_eq!(
        decode(0x9AC2_2820),
        DecodedInsn::ShiftVar {
            rd: 0,
            rn: 1,
            rm: 2,
            shift: Shift::Asr,
            wide: true,
        }
    );
    assert_eq!(
        decode(0x9AC2_2C20),
        DecodedInsn::ShiftVar {
            rd: 0,
            rn: 1,
            rm: 2,
            shift: Shift::Ror,
            wide: true,
        }
    );
}

#[test]
fn decoder_recognizes_conditional_select_bitfield_and_extract_forms() {
    assert_eq!(
        decode(0x9A82_0020),
        DecodedInsn::CondSelect {
            rd: 0,
            rn: 1,
            rm: 2,
            cond: 0,
            op: CondSelectOp::Csel,
            wide: true,
        }
    );
    assert_eq!(
        decode(0x9A82_1420),
        DecodedInsn::CondSelect {
            rd: 0,
            rn: 1,
            rm: 2,
            cond: 1,
            op: CondSelectOp::Csinc,
            wide: true,
        }
    );
    assert_eq!(
        decode(0xDA82_A020),
        DecodedInsn::CondSelect {
            rd: 0,
            rn: 1,
            rm: 2,
            cond: 10,
            op: CondSelectOp::Csinv,
            wide: true,
        }
    );
    assert_eq!(
        decode(0xDA82_B420),
        DecodedInsn::CondSelect {
            rd: 0,
            rn: 1,
            rm: 2,
            cond: 11,
            op: CondSelectOp::Csneg,
            wide: true,
        }
    );
    assert_eq!(
        decode(0x1A82_0020),
        DecodedInsn::CondSelect {
            rd: 0,
            rn: 1,
            rm: 2,
            cond: 0,
            op: CondSelectOp::Csel,
            wide: false,
        }
    );
    assert_eq!(
        decode(0x9A9F_17E0),
        DecodedInsn::CondSelect {
            rd: 0,
            rn: 31,
            rm: 31,
            cond: 1,
            op: CondSelectOp::Csinc,
            wide: true,
        }
    );
    assert_eq!(
        decode(0xD37C_EC20),
        DecodedInsn::Bitfield {
            rd: 0,
            rn: 1,
            immr: 60,
            imms: 59,
            op: BitfieldOp::Ubfm,
            wide: true,
        }
    );
    assert_eq!(
        decode(0xD344_FC20),
        DecodedInsn::Bitfield {
            rd: 0,
            rn: 1,
            immr: 4,
            imms: 63,
            op: BitfieldOp::Ubfm,
            wide: true,
        }
    );
    assert_eq!(
        decode(0x9344_FC20),
        DecodedInsn::Bitfield {
            rd: 0,
            rn: 1,
            immr: 4,
            imms: 63,
            op: BitfieldOp::Sbfm,
            wide: true,
        }
    );
    assert_eq!(
        decode(0xD344_2C20),
        DecodedInsn::Bitfield {
            rd: 0,
            rn: 1,
            immr: 4,
            imms: 11,
            op: BitfieldOp::Ubfm,
            wide: true,
        }
    );
    assert_eq!(
        decode(0x9344_2C20),
        DecodedInsn::Bitfield {
            rd: 0,
            rn: 1,
            immr: 4,
            imms: 11,
            op: BitfieldOp::Sbfm,
            wide: true,
        }
    );
    assert_eq!(
        decode(0x9378_0C20),
        DecodedInsn::Bitfield {
            rd: 0,
            rn: 1,
            immr: 56,
            imms: 3,
            op: BitfieldOp::Sbfm,
            wide: true,
        }
    );
    assert_eq!(
        decode(0xD378_0C20),
        DecodedInsn::Bitfield {
            rd: 0,
            rn: 1,
            immr: 56,
            imms: 3,
            op: BitfieldOp::Ubfm,
            wide: true,
        }
    );
    assert_eq!(
        decode(0xB378_0C20),
        DecodedInsn::Bitfield {
            rd: 0,
            rn: 1,
            immr: 56,
            imms: 3,
            op: BitfieldOp::Bfm,
            wide: true,
        }
    );
    assert_eq!(
        decode(0xB344_2C20),
        DecodedInsn::Bitfield {
            rd: 0,
            rn: 1,
            immr: 4,
            imms: 11,
            op: BitfieldOp::Bfm,
            wide: true,
        }
    );
    assert_eq!(
        decode(0x531C_6C20),
        DecodedInsn::Bitfield {
            rd: 0,
            rn: 1,
            immr: 28,
            imms: 27,
            op: BitfieldOp::Ubfm,
            wide: false,
        }
    );
    assert_eq!(
        decode(0x93C2_2020),
        DecodedInsn::Extract {
            rd: 0,
            rn: 1,
            rm: 2,
            lsb: 8,
            wide: true,
        }
    );
    assert_eq!(
        decode(0x93C1_2020),
        DecodedInsn::Extract {
            rd: 0,
            rn: 1,
            rm: 1,
            lsb: 8,
            wide: true,
        }
    );
    assert_eq!(
        decode(0x1382_1020),
        DecodedInsn::Extract {
            rd: 0,
            rn: 1,
            rm: 2,
            lsb: 4,
            wide: false,
        }
    );
    assert_eq!(decode(0xD300_0C20), DecodedInsn::Unsupported(0xD300_0C20));
    assert_eq!(decode(0x1382_8020), DecodedInsn::Unsupported(0x1382_8020));
}

#[test]
fn decoder_recognizes_address_load_store_pair_and_test_branch_forms() {
    assert_eq!(
        decode(0x1000_0060),
        DecodedInsn::Adr {
            rd: 0,
            imm: 12,
            page: false,
        }
    );
    assert_eq!(
        decode(0x10FF_FFE0),
        DecodedInsn::Adr {
            rd: 0,
            imm: -4,
            page: false,
        }
    );
    assert_eq!(
        decode(0xB000_0000),
        DecodedInsn::Adr {
            rd: 0,
            imm: 1,
            page: true,
        }
    );
    assert_eq!(
        decode(0xD0FF_FFE0),
        DecodedInsn::Adr {
            rd: 0,
            imm: -2,
            page: true,
        }
    );
    assert_eq!(
        decode(0xA9BF_7BFD),
        DecodedInsn::LoadStorePair {
            rt: 29,
            rt2: 30,
            rn: 31,
            imm: -16,
            size: 3,
            load: false,
            mode: AddrMode::Pre,
        }
    );
    assert_eq!(
        decode(0xA941_0C22),
        DecodedInsn::LoadStorePair {
            rt: 2,
            rt2: 3,
            rn: 1,
            imm: 16,
            size: 3,
            load: true,
            mode: AddrMode::Offset,
        }
    );
    assert_eq!(
        decode(0x2901_0440),
        DecodedInsn::LoadStorePair {
            rt: 0,
            rt2: 1,
            rn: 2,
            imm: 8,
            size: 2,
            load: false,
            mode: AddrMode::Offset,
        }
    );
    assert_eq!(
        decode(0xA8C1_0C22),
        DecodedInsn::LoadStorePair {
            rt: 2,
            rt2: 3,
            rn: 1,
            imm: 16,
            size: 3,
            load: true,
            mode: AddrMode::Post,
        }
    );
    assert_eq!(
        decode(0xA840_8440),
        DecodedInsn::LoadStorePair {
            rt: 0,
            rt2: 1,
            rn: 2,
            imm: 8,
            size: 3,
            load: true,
            mode: AddrMode::Offset,
        }
    );
    assert_eq!(
        decode(0x283F_0440),
        DecodedInsn::LoadStorePair {
            rt: 0,
            rt2: 1,
            rn: 2,
            imm: -8,
            size: 2,
            load: false,
            mode: AddrMode::Offset,
        }
    );
    assert_eq!(decode(0x6941_0420), DecodedInsn::Unsupported(0x6941_0420));
    assert_eq!(
        decode(0xF801_0C20),
        DecodedInsn::LoadStoreIndexed {
            rt: 0,
            rn: 1,
            imm: 16,
            size: 3,
            load: false,
            mode: AddrMode::Pre,
        }
    );
    assert_eq!(
        decode(0xF840_8420),
        DecodedInsn::LoadStoreIndexed {
            rt: 0,
            rn: 1,
            imm: 8,
            size: 3,
            load: true,
            mode: AddrMode::Post,
        }
    );
    assert_eq!(
        decode(0x3840_1420),
        DecodedInsn::LoadStoreIndexed {
            rt: 0,
            rn: 1,
            imm: 1,
            size: 0,
            load: true,
            mode: AddrMode::Post,
        }
    );
    assert_eq!(
        decode(0xF81F_8020),
        DecodedInsn::LoadStoreIndexed {
            rt: 0,
            rn: 1,
            imm: -8,
            size: 3,
            load: false,
            mode: AddrMode::Offset,
        }
    );
    assert_eq!(
        decode(0xF85F_8023),
        DecodedInsn::LoadStoreIndexed {
            rt: 3,
            rn: 1,
            imm: -8,
            size: 3,
            load: true,
            mode: AddrMode::Offset,
        }
    );
    assert_eq!(
        decode(0xF862_7820),
        DecodedInsn::LoadStoreReg {
            rt: 0,
            rn: 1,
            rm: 2,
            size: 3,
            load: true,
            option: 0b011,
            scaled: true,
        }
    );
    assert_eq!(
        decode(0xB862_5820),
        DecodedInsn::LoadStoreReg {
            rt: 0,
            rn: 1,
            rm: 2,
            size: 2,
            load: true,
            option: 0b010,
            scaled: true,
        }
    );
    assert_eq!(
        decode(0xF862_D820),
        DecodedInsn::LoadStoreReg {
            rt: 0,
            rn: 1,
            rm: 2,
            size: 3,
            load: true,
            option: 0b110,
            scaled: true,
        }
    );
    assert_eq!(
        decode(0xF822_F820),
        DecodedInsn::LoadStoreReg {
            rt: 0,
            rn: 1,
            rm: 2,
            size: 3,
            load: false,
            option: 0b111,
            scaled: true,
        }
    );
    assert_eq!(
        decode(0xF862_6820),
        DecodedInsn::LoadStoreReg {
            rt: 0,
            rn: 1,
            rm: 2,
            size: 3,
            load: true,
            option: 0b011,
            scaled: false,
        }
    );
    assert_eq!(decode(0xF862_8820), DecodedInsn::Unsupported(0xF862_8820));
    assert_eq!(
        decode(0x3618_0040),
        DecodedInsn::TestBranch {
            nonzero: false,
            bit: 3,
            rt: 0,
            offset: 8,
        }
    );
    assert_eq!(
        decode(0xB740_0021),
        DecodedInsn::TestBranch {
            nonzero: true,
            bit: 40,
            rt: 1,
            offset: 4,
        }
    );
    assert_eq!(
        decode(0x372F_FFC1),
        DecodedInsn::TestBranch {
            nonzero: true,
            bit: 5,
            rt: 1,
            offset: -8,
        }
    );
    for cond in 0..16u8 {
        assert_eq!(
            decode(0x5400_0060 | cond as u32),
            DecodedInsn::CondBranch {
                cond,
                offset: 12,
            }
        );
    }
}

#[test]
fn executes_logical_operations_and_move_aliases() {
    assert_eq!(
        run_words(&[0x8A01_0000, RET], 0x1000, 0x100, &[0xF0F0, 0x0FF0]),
        Ok(0x00F0)
    );
    assert_eq!(
        run_words(&[0xAA01_0000, RET], 0x1000, 0x100, &[0xF0F0, 0x0FF0]),
        Ok(0xFFF0)
    );
    assert_eq!(
        run_words(&[0xCA01_0000, RET], 0x1000, 0x100, &[0xF0F0, 0x0FF0]),
        Ok(0xFF00)
    );
    assert_eq!(
        run_words(&[0x8A21_0000, RET], 0x1000, 0x100, &[0xF0F0, 0x0FF0]),
        Ok(0xF000)
    );
    assert_eq!(
        run_words(&[0xAA21_0000, RET], 0x1000, 0x100, &[0x0F, 0xF0]),
        Ok(!0xF0u64 | 0x0F)
    );
    assert_eq!(
        run_words(&[0xCA21_0000, RET], 0x1000, 0x100, &[0x0F, 0xF0]),
        Ok(!0xF0u64 ^ 0x0F)
    );
    // Shifted register operands.
    assert_eq!(
        run_words(&[0x8A01_1000, RET], 0x1000, 0x100, &[0xFFFF, 0x3]),
        Ok(0x30)
    );
    assert_eq!(
        run_words(&[0xAA41_1000, RET], 0x1000, 0x100, &[0x100, 0x10]),
        Ok(0x101)
    );
    assert_eq!(
        run_words(&[0xCA81_0400, RET], 0x1000, 0x100, &[0, u64::MAX - 1]),
        Ok(u64::MAX)
    );
    // Logical immediates.
    assert_eq!(
        run_words(&[0x9240_1C00, RET], 0x1000, 0x100, &[0x1234]),
        Ok(0x34)
    );
    assert_eq!(run_words(&[0xB240_3FE0, RET], 0x1000, 0x100, &[]), Ok(0xffff));
    assert_eq!(
        run_words(&[0xD278_1C00, RET], 0x1000, 0x100, &[0x1234]),
        Ok(0x1234 ^ 0xff00)
    );
    assert_eq!(
        run_words(&[0x1218_9C00, RET], 0x1000, 0x100, &[0x1_FFFF_1234]),
        Ok(0x1200)
    );
    assert_eq!(run_words(&[0x3200_83E0, RET], 0x1000, 0x100, &[]), Ok(1));
    // MOV register / MVN / bitmask MOV.
    assert_eq!(
        run_words(&[0xAA01_03E0, RET], 0x1000, 0x100, &[0, 0xABC]),
        Ok(0xABC)
    );
    assert_eq!(
        run_words(&[0xAA21_03E0, RET], 0x1000, 0x100, &[0, 0]),
        Ok(u64::MAX)
    );
    assert_eq!(
        run_words(&[0xB240_1FE0, RET], 0x1000, 0x100, &[]),
        Ok(0xff)
    );
    // MOV to/from SP.
    assert_eq!(
        run_words(&[0x9100_03E0, RET], 0x1000, 0x100, &[]),
        Ok(0x1100)
    );
    assert_eq!(
        run_words(
            &[0x9100_001F, 0x9100_03E0, RET],
            0x1000,
            0x100,
            &[0x1234]
        ),
        Ok(0x1234)
    );
    // ANDS and TST flag updates.
    assert_eq!(
        run_words(
            &[0xEA01_0000, 0x5400_0064, 0xD280_0000, RET, 0xD280_0020, RET],
            0x1000,
            0x100,
            &[0x8000_0000_0000_0000, 0x8000_0000_0000_0000]
        ),
        Ok(1)
    );
    assert_eq!(
        run_words(
            &[0xEA01_0000, 0x5400_0064, 0xD280_0000, RET, 0xD280_0020, RET],
            0x1000,
            0x100,
            &[0x10, 0x10]
        ),
        Ok(0)
    );
    let tst_program = [0xEA01_001F, 0x9A9F_07E0, RET];
    assert_eq!(
        run_words(&tst_program, 0x1000, 0x100, &[0x10, 0x10]),
        Ok(1)
    );
    assert_eq!(
        run_words(&tst_program, 0x1000, 0x100, &[0x10, 0x20]),
        Ok(0)
    );
}

#[test]
fn executes_multiply_divide_and_variable_shifts() {
    assert_eq!(
        run_words(&[0x9B01_0800, RET], 0x1000, 0x100, &[6, 7, 10]),
        Ok(52)
    );
    assert_eq!(
        run_words(&[0x9B01_8800, RET], 0x1000, 0x100, &[6, 7, 10]),
        Ok(10u64.wrapping_sub(42))
    );
    assert_eq!(
        run_words(&[0x9B01_7C00, RET], 0x1000, 0x100, &[6, 7]),
        Ok(42)
    );
    assert_eq!(
        run_words(&[0x9B01_FC00, RET], 0x1000, 0x100, &[6, 7]),
        Ok(42u64.wrapping_neg())
    );
    let smaddl_args = [u64::MAX - 1, 5, 100];
    assert_eq!(
        run_words(&[0x9B21_0800, RET], 0x1000, 0x100, &smaddl_args),
        Ok(90)
    );
    assert_eq!(
        run_words(&[0x9B21_8800, RET], 0x1000, 0x100, &smaddl_args),
        Ok(110)
    );
    assert_eq!(
        run_words(&[0x9BA1_0800, RET], 0x1000, 0x100, &smaddl_args),
        Ok(5 * 0xffff_fffe + 100)
    );
    assert_eq!(
        run_words(&[0x9BA1_8800, RET], 0x1000, 0x100, &smaddl_args),
        Ok(100u64.wrapping_sub(5 * 0xffff_fffe))
    );
    assert_eq!(
        run_words(
            &[0x9B41_7C00, RET],
            0x1000,
            0x100,
            &[0x4000_0000_0000_0000, 4]
        ),
        Ok(1)
    );
    assert_eq!(
        run_words(&[0x9B41_7C00, RET], 0x1000, 0x100, &[u64::MAX - 2, 7]),
        Ok(u64::MAX)
    );
    assert_eq!(
        run_words(&[0x9BC1_7C00, RET], 0x1000, 0x100, &[u64::MAX, u64::MAX]),
        Ok(u64::MAX - 1)
    );
    assert_eq!(
        run_words(&[0x1B01_7C00, RET], 0x1000, 0x100, &[0x10000, 0x10000]),
        Ok(0)
    );
    assert_eq!(
        run_words(&[0x9AC1_0800, RET], 0x1000, 0x100, &[100, 7]),
        Ok(14)
    );
    assert_eq!(
        run_words(&[0x9AC1_0C00, RET], 0x1000, 0x100, &[(-100i64) as u64, 7]),
        Ok((-14i64) as u64)
    );
    assert_eq!(
        run_words(&[0x9AC1_0800, RET], 0x1000, 0x100, &[100, 0]),
        Ok(0)
    );
    assert_eq!(
        run_words(&[0x9AC1_0C00, RET], 0x1000, 0x100, &[(-100i64) as u64, 0]),
        Ok(0)
    );
    assert_eq!(
        run_words(&[0x9AC1_0C00, RET], 0x1000, 0x100, &[i64::MIN as u64, u64::MAX]),
        Ok(i64::MIN as u64)
    );
    assert_eq!(
        run_words(&[0x1AC1_0800, RET], 0x1000, 0x100, &[100, 7]),
        Ok(14)
    );
    assert_eq!(
        run_words(&[0x1AC1_0C00, RET], 0x1000, 0x100, &[0xFFFF_FF9C, 7]),
        Ok(0xFFFF_FFF2)
    );
    assert_eq!(
        run_words(&[0x9AC1_2000, RET], 0x1000, 0x100, &[1, 4]),
        Ok(16)
    );
    assert_eq!(
        run_words(&[0x9AC1_2000, RET], 0x1000, 0x100, &[1, 65]),
        Ok(2)
    );
    assert_eq!(
        run_words(&[0x9AC1_2400, RET], 0x1000, 0x100, &[0x100, 4]),
        Ok(0x10)
    );
    assert_eq!(
        run_words(&[0x9AC1_2800, RET], 0x1000, 0x100, &[(-16i64) as u64, 2]),
        Ok((-4i64) as u64)
    );
    assert_eq!(
        run_words(
            &[0x9AC1_2C00, RET],
            0x1000,
            0x100,
            &[0x0123_4567_89AB_CDEF, 8]
        ),
        Ok(0xEF01_2345_6789_ABCD)
    );
    assert_eq!(
        run_words(&[0x1AC1_2000, RET], 0x1000, 0x100, &[1, 36]),
        Ok(16)
    );
}

#[test]
fn executes_conditional_selects_bitfields_and_extracts() {
    let csel_program = [0xEB01_001F, 0x9A83_0040, RET];
    assert_eq!(
        run_words(&csel_program, 0x1000, 0x100, &[5, 5, 100, 200]),
        Ok(100)
    );
    assert_eq!(
        run_words(&csel_program, 0x1000, 0x100, &[5, 6, 100, 200]),
        Ok(200)
    );
    let csinc_program = [0xEB01_001F, 0x9A83_0440, RET];
    assert_eq!(
        run_words(&csinc_program, 0x1000, 0x100, &[5, 5, 100, 200]),
        Ok(100)
    );
    assert_eq!(
        run_words(&csinc_program, 0x1000, 0x100, &[5, 6, 100, 200]),
        Ok(201)
    );
    let csinv_program = [0xEB01_001F, 0xDA83_0040, RET];
    assert_eq!(
        run_words(&csinv_program, 0x1000, 0x100, &[5, 5, 100, 200]),
        Ok(100)
    );
    assert_eq!(
        run_words(&csinv_program, 0x1000, 0x100, &[5, 6, 100, 200]),
        Ok(!200u64)
    );
    let csneg_program = [0xEB01_001F, 0xDA83_0440, RET];
    assert_eq!(
        run_words(&csneg_program, 0x1000, 0x100, &[5, 5, 100, 200]),
        Ok(100)
    );
    assert_eq!(
        run_words(&csneg_program, 0x1000, 0x100, &[5, 6, 100, 200]),
        Ok(200u64.wrapping_neg())
    );
    assert_eq!(
        run_words(
            &[0xEB01_001F, 0x1A83_0040, RET],
            0x1000,
            0x100,
            &[5, 6, 0x1_0000_0005, 0x2_0000_0006]
        ),
        Ok(6)
    );
    assert_eq!(
        run_words(&[0xEB01_001F, 0x9A9F_17E0, RET], 0x1000, 0x100, &[3, 3]),
        Ok(1)
    );
    assert_eq!(
        run_words(&[0xEB01_001F, 0x9A9F_17E0, RET], 0x1000, 0x100, &[3, 4]),
        Ok(0)
    );
    assert_eq!(
        run_words(&[0xEB01_001F, 0x9A9F_07E0, RET], 0x1000, 0x100, &[3, 4]),
        Ok(1)
    );
    // LSL / LSR / ASR immediate aliases of UBFM/SBFM.
    assert_eq!(
        run_words(&[0xD37C_EC00, RET], 0x1000, 0x100, &[0x1234]),
        Ok(0x12340)
    );
    assert_eq!(
        run_words(&[0xD344_FC00, RET], 0x1000, 0x100, &[0x1234]),
        Ok(0x123)
    );
    assert_eq!(
        run_words(&[0x9344_FC00, RET], 0x1000, 0x100, &[(-16i64) as u64]),
        Ok(u64::MAX)
    );
    assert_eq!(
        run_words(&[0xD344_2C00, RET], 0x1000, 0x100, &[0xABC]),
        Ok(0xAB)
    );
    assert_eq!(
        run_words(&[0x9344_2C00, RET], 0x1000, 0x100, &[0x800]),
        Ok((-128i64) as u64)
    );
    assert_eq!(
        run_words(&[0x9378_0C00, RET], 0x1000, 0x100, &[0x8]),
        Ok((-2048i64) as u64)
    );
    assert_eq!(
        run_words(&[0xD378_0C00, RET], 0x1000, 0x100, &[0x8]),
        Ok(0x800)
    );
    assert_eq!(
        run_words(&[0xB378_0C20, RET], 0x1000, 0x100, &[0xABCD, 0xF]),
        Ok(0xAFCD)
    );
    assert_eq!(
        run_words(
            &[0xB344_2C20, RET],
            0x1000,
            0x100,
            &[0xFFFF_FFFF_FFFF_0000, 0xABC]
        ),
        Ok(0xFFFF_FFFF_FFFF_00AB)
    );
    assert_eq!(
        run_words(
            &[0x93C1_1000, RET],
            0x1000,
            0x100,
            &[0x1111_1111_1111_1111, 0x2222_2222_2222_2222]
        ),
        Ok(0x1222_2222_2222_2222)
    );
    assert_eq!(
        run_words(
            &[0x93C0_2000, RET],
            0x1000,
            0x100,
            &[0x0123_4567_89AB_CDEF]
        ),
        Ok(0xEF01_2345_6789_ABCD)
    );
    assert_eq!(
        run_words(&[0x531C_6C00, RET], 0x1000, 0x100, &[0x1_0000_0001]),
        Ok(0x10)
    );
    assert_eq!(
        run_words(&[0x5304_7C00, RET], 0x1000, 0x100, &[0x1_0000_0010]),
        Ok(1)
    );
    assert_eq!(
        run_words(&[0x1304_7C00, RET], 0x1000, 0x100, &[0xFFFF_FFF0]),
        Ok(0xFFFF_FFFF)
    );
    assert_eq!(
        run_words(&[0x5304_2C00, RET], 0x1000, 0x100, &[0x1_0000_0ABC]),
        Ok(0xAB)
    );
    assert_eq!(
        run_words(&[0x1304_2C00, RET], 0x1000, 0x100, &[0x800]),
        Ok(0xFFFF_FF80)
    );
    assert_eq!(
        run_words(
            &[0x1381_1000, RET],
            0x1000,
            0x100,
            &[0x1111_1111, 0x2222_2222]
        ),
        Ok(0x1222_2222)
    );
}

#[test]
fn executes_pre_post_index_and_register_offset_loads_stores() {
    // str x0, [x1, #16]! ; ldr x2, [x1] ; add x0, x2, #0 ; ret
    let pre_index = [0xF801_0C20, 0xF940_0022, 0x9100_0040, RET];
    let (ret, interp) =
        run_program_with(&pre_index, 0x1000, 0x1100, &[0xDEAD_BEEF, 0x2000], |_| {}).unwrap();
    assert_eq!(ret, 0xDEAD_BEEF);
    assert_eq!(interp.cpu.x[1], 0x2010);
    assert_eq!(interp.memory.read_u64(0x2010).unwrap(), 0xDEAD_BEEF);

    // ldr x0, [x1], #8 ; ret
    let post_index = [0xF840_8420, RET];
    let (ret, interp) = run_program_with(&post_index, 0x1000, 0x1100, &[0, 0x2000], |bytes| {
        bytes[0x1000..0x1008].copy_from_slice(&0x1122_3344_5566_7788u64.to_le_bytes());
    })
    .unwrap();
    assert_eq!(ret, 0x1122_3344_5566_7788);
    assert_eq!(interp.cpu.x[1], 0x2008);

    // ldrb w0, [x1], #1 ; ret
    let post_byte = [0x3840_1420, RET];
    let (ret, interp) = run_program_with(&post_byte, 0x1000, 0x1100, &[0, 0x2000], |bytes| {
        bytes[0x1000] = 0x41;
    })
    .unwrap();
    assert_eq!(ret, 0x41);
    assert_eq!(interp.cpu.x[1], 0x2001);

    // stur x0, [x1, #-8] ; ldur x2, [x1, #-8] ; add x0, x2, #0 ; ret
    let unscaled = [0xF81F_8020, 0xF85F_8022, 0x9100_0040, RET];
    let (ret, interp) =
        run_program_with(&unscaled, 0x1000, 0x1100, &[0xCAFE, 0x2008], |_| {}).unwrap();
    assert_eq!(ret, 0xCAFE);
    assert_eq!(interp.memory.read_u64(0x2000).unwrap(), 0xCAFE);

    // ldr x0, [x1, x2, lsl #3] ; ret
    let (ret, _) = run_program_with(
        &[0xF862_7820, RET],
        0x1000,
        0x1100,
        &[0, 0x2000, 2],
        |bytes| {
            bytes[0x1010..0x1018].copy_from_slice(&0x1111_2222_3333_4444u64.to_le_bytes());
        },
    )
    .unwrap();
    assert_eq!(ret, 0x1111_2222_3333_4444);

    // ldr w0, [x1, w2, uxtw #2] ; ret
    let (ret, _) =
        run_program_with(&[0xB862_5820, RET], 0x1000, 0x1100, &[0, 0x2000, 3], |bytes| {
            bytes[0x100C..0x1010].copy_from_slice(&0x1234_5678u32.to_le_bytes());
        })
        .unwrap();
    assert_eq!(ret, 0x1234_5678);

    // ldr x0, [x1, w2, sxtw #3] ; ret with w2 = -1 -> x1 - 8
    let (ret, _) = run_program_with(
        &[0xF862_D820, RET],
        0x1000,
        0x1100,
        &[0, 0x2010, 0xFFFF_FFFF],
        |bytes| {
            bytes[0x1008..0x1010].copy_from_slice(&0xAAAA_BBBB_CCCC_DDDDu64.to_le_bytes());
        },
    )
    .unwrap();
    assert_eq!(ret, 0xAAAA_BBBB_CCCC_DDDD);

    // str x0, [x1, x2, sxtx #3] ; ret with x2 = -1 -> x1 - 8
    let (_, interp) = run_program_with(
        &[0xF822_F820, RET],
        0x1000,
        0x1100,
        &[0xBEEF, 0x2010, u64::MAX],
        |_| {},
    )
    .unwrap();
    assert_eq!(interp.memory.read_u64(0x2008).unwrap(), 0xBEEF);
}

#[test]
fn executes_ldp_stp_adr_and_adrp() {
    // stp x0, x1, [x2, #16] ; ldp x3, x4, [x2, #16] ; add x0, x3, x4 ; ret
    let pair = [0xA901_0440, 0xA941_1043, 0x8B04_0060, RET];
    let (ret, interp) =
        run_program_with(&pair, 0x1000, 0x1100, &[10, 20, 0x2000], |_| {}).unwrap();
    assert_eq!(ret, 30);
    assert_eq!(interp.memory.read_u64(0x2010).unwrap(), 10);
    assert_eq!(interp.memory.read_u64(0x2018).unwrap(), 20);

    // 32-bit stp/ldp truncate to 32 bits.
    let pair32 = [0x2901_0440, 0x2941_1043, 0x0B04_0060, RET];
    let (ret, interp) = run_program_with(
        &pair32,
        0x1000,
        0x1100,
        &[0x1_0000_0001, 0x2_0000_0002, 0x2000],
        |_| {},
    )
    .unwrap();
    assert_eq!(ret, 3);
    assert_eq!(interp.memory.read_u32(0x2008).unwrap(), 1);
    assert_eq!(interp.memory.read_u32(0x200C).unwrap(), 2);

    // STP/LDP with SP pre/post-index leave SP balanced.
    let sp_pair = [0xA9BF_07E0, 0xA8C1_0FE2, 0x8B03_0040, RET];
    let (ret, interp) = run_program_with(&sp_pair, 0x1000, 0x1100, &[7, 8], |_| {}).unwrap();
    assert_eq!(ret, 15);
    assert_eq!(interp.cpu.sp, 0x2100);

    // LDNP / STNP (no-allocate, behaves as plain signed offset).
    let np_pair = [0xA800_8440, 0xA840_9043, 0x8B04_0060, RET];
    let (ret, interp) =
        run_program_with(&np_pair, 0x1000, 0x1100, &[11, 22, 0x2000], |_| {}).unwrap();
    assert_eq!(ret, 33);
    assert_eq!(interp.memory.read_u64(0x2008).unwrap(), 11);
    assert_eq!(interp.memory.read_u64(0x2010).unwrap(), 22);

    // ADR.
    assert_eq!(run_words(&[0x1000_0040, RET], 0x1000, 0x100, &[]), Ok(0x1008));
    assert_eq!(
        run_words(&[0x10FF_FFE0, RET], 0x1000, 0x100, &[]),
        Ok(0xFFC)
    );
    // ADRP rounds the PC down to a 4 KiB page, then adds the scaled immediate.
    assert_eq!(
        run_words(&[0xB000_0000, RET], 0x1800, 0x100, &[]),
        Ok(0x2000)
    );
    assert_eq!(
        run_words(&[0xF0FF_FFE0, RET], 0x1800, 0x100, &[]),
        Ok(0)
    );
}

fn branch_outcome(cond: u8, a: u64, b: u64) -> u64 {
    let program = [
        0xEB01_001F,               // cmp x0, x1
        0x5400_0060 | cond as u32, // b.cond +3 (to the "movz x0, #1")
        0xD280_0000,               // movz x0, #0
        RET,
        0xD280_0020, // movz x0, #1
        RET,
    ];
    run_words(&program, 0x1000, 0x100, &[a, b]).unwrap()
}

#[test]
fn executes_test_branches_and_condition_codes() {
    let tbz_program = [0x3618_0060, 0xD280_0020, RET, 0xD280_0040, RET];
    assert_eq!(run_words(&tbz_program, 0x1000, 0x100, &[0]), Ok(2));
    assert_eq!(run_words(&tbz_program, 0x1000, 0x100, &[8]), Ok(1));

    let tbnz_program = [0xB740_0060, 0xD280_0020, RET, 0xD280_0040, RET];
    assert_eq!(run_words(&tbnz_program, 0x1000, 0x100, &[0]), Ok(1));
    assert_eq!(
        run_words(&tbnz_program, 0x1000, 0x100, &[1 << 40]),
        Ok(2)
    );

    let min = i64::MIN as u64;
    let max = u64::MAX;
    // EQ / NE
    assert_eq!(branch_outcome(0, 5, 5), 1);
    assert_eq!(branch_outcome(0, 5, 6), 0);
    assert_eq!(branch_outcome(1, 5, 6), 1);
    assert_eq!(branch_outcome(1, 5, 5), 0);
    // CS / CC
    assert_eq!(branch_outcome(2, 5, 5), 1);
    assert_eq!(branch_outcome(2, 0, 1), 0);
    assert_eq!(branch_outcome(3, 0, 1), 1);
    assert_eq!(branch_outcome(3, 5, 5), 0);
    // MI / PL
    assert_eq!(branch_outcome(4, 0, 1), 1);
    assert_eq!(branch_outcome(4, 1, 0), 0);
    assert_eq!(branch_outcome(5, 1, 0), 1);
    assert_eq!(branch_outcome(5, 0, 1), 0);
    // VS / VC
    assert_eq!(branch_outcome(6, 1, min), 1);
    assert_eq!(branch_outcome(6, 1, 0), 0);
    assert_eq!(branch_outcome(7, 1, 0), 1);
    assert_eq!(branch_outcome(7, 1, min), 0);
    // HI / LS (unsigned)
    assert_eq!(branch_outcome(8, max, 5), 1);
    assert_eq!(branch_outcome(8, 5, 5), 0);
    assert_eq!(branch_outcome(8, 0, 1), 0);
    assert_eq!(branch_outcome(9, 5, max), 1);
    assert_eq!(branch_outcome(9, 5, 5), 1);
    assert_eq!(branch_outcome(9, max, 5), 0);
    // GE / LT (signed)
    assert_eq!(branch_outcome(10, 1, 0), 1);
    assert_eq!(branch_outcome(10, 0, 1), 0);
    assert_eq!(branch_outcome(11, 0, 1), 1);
    assert_eq!(branch_outcome(11, 1, 0), 0);
    // GT / LE
    assert_eq!(branch_outcome(12, 6, 5), 1);
    assert_eq!(branch_outcome(12, 5, 6), 0);
    assert_eq!(branch_outcome(12, 5, 5), 0);
    assert_eq!(branch_outcome(13, 5, 6), 1);
    assert_eq!(branch_outcome(13, 5, 5), 1);
    assert_eq!(branch_outcome(13, 6, 5), 0);
    // AL / NV
    assert_eq!(branch_outcome(14, 0, 1), 1);
    assert_eq!(branch_outcome(15, 5, 5), 1);

    // CMN (flag-setting add with xzr destination).
    let cmn_program = [
        0xAB01_001F, // cmn x0, x1
        0x5400_0060, // b.eq +3
        0xD280_0000,
        RET,
        0xD280_0020,
        RET,
    ];
    assert_eq!(run_words(&cmn_program, 0x1000, 0x100, &[1, u64::MAX]), Ok(1));
    assert_eq!(run_words(&cmn_program, 0x1000, 0x100, &[1, 1]), Ok(0));
}

#[test]
fn executes_factorial_and_string_length_loops() {
    let iterative = [
        0xD280_0021, // movz x1, #1
        0xB400_0080, // cbz x0, done (index 5)
        0x9B00_7C21, // mul x1, x1, x0
        0xD100_0400, // sub x0, x0, #1
        0x17FF_FFFD, // b loop (index 1)
        0xAA01_03E0, // mov x0, x1
        RET,
    ];
    assert_eq!(run_words(&iterative, 0x1000, 0x100, &[0]), Ok(1));
    assert_eq!(run_words(&iterative, 0x1000, 0x100, &[5]), Ok(120));
    assert_eq!(run_words(&iterative, 0x1000, 0x100, &[10]), Ok(3_628_800));

    let recursive = [
        0xF100_041F, // cmp x0, #1
        0x5400_0129, // b.ls base (index 10)
        0xA9BF_7BFD, // stp x29, x30, [sp, #-16]!
        0xA9BF_7FE0, // stp x0, xzr, [sp, #-16]!
        0xD100_0400, // sub x0, x0, #1
        0x97FF_FFFB, // bl fact
        0xA8C1_7FE1, // ldp x1, xzr, [sp], #16
        0x9B01_7C00, // mul x0, x0, x1
        0xA8C1_7BFD, // ldp x29, x30, [sp], #16
        RET,
        0xD280_0020, // base: movz x0, #1
        RET,
    ];
    assert_eq!(run_words(&recursive, 0x1000, 0x1100, &[0]), Ok(1));
    assert_eq!(run_words(&recursive, 0x1000, 0x1100, &[1]), Ok(1));
    assert_eq!(run_words(&recursive, 0x1000, 0x1100, &[6]), Ok(720));
    assert_eq!(run_words(&recursive, 0x1000, 0x1100, &[10]), Ok(3_628_800));

    let strlen_program = [
        0xAA00_03E1, // mov x1, x0
        0x3840_1402, // ldrb w2, [x0], #1
        0x35FF_FFE2, // cbnz w2, loop (index 1)
        0xCB01_0000, // sub x0, x0, x1
        0xD100_0400, // sub x0, x0, #1
        RET,
    ];
    for (offset, text) in [(0x100usize, "hello"), (0x140, ""), (0x180, "minidex")] {
        let (ret, _) =
            run_program_with(&strlen_program, 0x1000, 0x300, &[0x1000 + offset as u64], |bytes| {
                bytes[offset..offset + text.len()].copy_from_slice(text.as_bytes());
            })
            .unwrap();
        assert_eq!(ret as usize, text.len());
    }
}
