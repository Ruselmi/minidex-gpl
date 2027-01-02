// SPDX-License-Identifier: GPL-3.0-or-later
//! Focused regression tests for the ELF64 loader: PT_LOAD mapping, PHDR metadata,
//! relocation application, large symbol tables, and malformed-input error handling.

use minidex_m8::elf64::{
    Elf64Image, DT_JMPREL, DT_NEEDED, DT_NULL, DT_PLTRELSZ, DT_RELA, DT_RELAENT, DT_RELASZ,
    DT_STRTAB, DT_STRSZ, DT_SYMENT, DT_SYMTAB, ELFCLASS64, ELFDATA2LSB, ELF_MAGIC, EM_AARCH64,
    PF_R, PF_W, PF_X, PT_DYNAMIC, PT_LOAD, R_AARCH64_ABS64, R_AARCH64_GLOB_DAT,
    R_AARCH64_JUMP_SLOT, R_AARCH64_RELATIVE, SHN_UNDEF,
};
use minidex_m8::memory::{GuestMemory, HLE_TRAMPOLINE_BASE, HLE_TRAMPOLINE_END};
use std::collections::HashMap;

fn write_ehdr(buf: &mut [u8], entry: u64, phoff: u64, phentsize: u16, phnum: u16) {
    buf[0..4].copy_from_slice(&ELF_MAGIC);
    buf[4] = ELFCLASS64;
    buf[5] = ELFDATA2LSB;
    buf[6] = 1; // EV_CURRENT
    buf[16..18].copy_from_slice(&3u16.to_le_bytes()); // ET_DYN
    buf[18..20].copy_from_slice(&EM_AARCH64.to_le_bytes());
    buf[20..24].copy_from_slice(&1u32.to_le_bytes());
    buf[24..32].copy_from_slice(&entry.to_le_bytes());
    buf[32..40].copy_from_slice(&phoff.to_le_bytes());
    buf[52..54].copy_from_slice(&64u16.to_le_bytes());
    buf[54..56].copy_from_slice(&phentsize.to_le_bytes());
    buf[56..58].copy_from_slice(&phnum.to_le_bytes());
}

fn write_phdr(
    buf: &mut [u8],
    off: usize,
    p_type: u32,
    p_flags: u32,
    p_offset: u64,
    p_vaddr: u64,
    p_filesz: u64,
    p_memsz: u64,
) {
    // p_paddr and p_align are deliberately set to unusual values: the loader must
    // ignore them rather than treat them as metadata it needs to validate.
    buf[off..off + 4].copy_from_slice(&p_type.to_le_bytes());
    buf[off + 4..off + 8].copy_from_slice(&p_flags.to_le_bytes());
    buf[off + 8..off + 16].copy_from_slice(&p_offset.to_le_bytes());
    buf[off + 16..off + 24].copy_from_slice(&p_vaddr.to_le_bytes());
    buf[off + 24..off + 32].copy_from_slice(&0xDEAD_BEEF_0000_0000u64.to_le_bytes());
    buf[off + 32..off + 40].copy_from_slice(&p_filesz.to_le_bytes());
    buf[off + 40..off + 48].copy_from_slice(&p_memsz.to_le_bytes());
    buf[off + 48..off + 56].copy_from_slice(&0x1000u64.to_le_bytes());
}

fn push_sym(v: &mut Vec<u8>, name_off: u32, shndx: u16, value: u64) {
    v.extend_from_slice(&name_off.to_le_bytes());
    v.push(0x12); // STB_GLOBAL | STT_FUNC
    v.push(0);
    v.extend_from_slice(&shndx.to_le_bytes());
    v.extend_from_slice(&value.to_le_bytes());
    v.extend_from_slice(&0u64.to_le_bytes());
}

fn push_rela(v: &mut Vec<u8>, r_offset: u64, r_type: u32, r_sym: u32, r_addend: i64) {
    v.extend_from_slice(&r_offset.to_le_bytes());
    let info = ((r_sym as u64) << 32) | r_type as u64;
    v.extend_from_slice(&info.to_le_bytes());
    v.extend_from_slice(&r_addend.to_le_bytes());
}

fn push_dyn(v: &mut Vec<u8>, tag: i64, val: u64) {
    v.extend_from_slice(&(tag as u64).to_le_bytes());
    v.extend_from_slice(&val.to_le_bytes());
}

#[test]
fn pt_load_maps_segments_bss_zero_fill_and_unaligned_vaddr() {
    let base = 0x2000_0000u64;
    let mut buf = vec![0u8; 0x3000];

    let phnum = 6u16;
    write_ehdr(&mut buf, 0x200, 0x40, 56, phnum);
    // 0: PT_PHDR (ignored by loader)
    write_phdr(&mut buf, 0x40, 6, PF_R, 0x40, 0x40, 0x150, 0x150);
    // 1: RX segment containing ELF header, phdrs and .text at 0x200
    write_phdr(&mut buf, 0x40 + 56, PT_LOAD, PF_R | PF_X, 0, 0, 0x1000, 0x1000);
    // 2: RW segment with file data 0x400 followed by 0x500 bytes of BSS
    write_phdr(&mut buf, 0x40 + 2 * 56, PT_LOAD, PF_R | PF_W, 0x1000, 0x2000, 0x400, 0x900);
    // 3: R-only segment
    write_phdr(&mut buf, 0x40 + 3 * 56, PT_LOAD, PF_R, 0x1400, 0x4000, 0x100, 0x100);
    // 4: BSS-only segment (p_filesz = 0)
    write_phdr(&mut buf, 0x40 + 4 * 56, PT_LOAD, PF_R | PF_W, 0, 0x6000, 0, 0x1000);
    // 5: non-page-aligned p_vaddr
    write_phdr(&mut buf, 0x40 + 5 * 56, PT_LOAD, PF_R | PF_W, 0x1600, 0x8234, 0x20, 0x20);

    buf[0x200..0x208].copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
    buf[0x1000..0x1400].fill(0xAB);
    buf[0x1400..0x1500].fill(0xCD);
    buf[0x1600..0x1620].fill(0x5A);

    let mut mem = GuestMemory::new();
    let img = Elf64Image::load(&buf, &mut mem, base).unwrap();
    assert_eq!(img.base_va, base);
    assert_eq!(img.entry_va, base + 0x200);

    let mut text = [0u8; 8];
    mem.read_bytes(base + 0x200, &mut text).unwrap();
    assert_eq!(text, [1, 2, 3, 4, 5, 6, 7, 8]);

    let mut rw = [0u8; 4];
    mem.read_bytes(base + 0x2000, &mut rw).unwrap();
    assert_eq!(rw, [0xAB; 4]);

    let mut bss = vec![0xFFu8; 0x500];
    mem.read_bytes(base + 0x2400, &mut bss).unwrap();
    assert!(bss.iter().all(|&b| b == 0), "BSS must be zero-filled");

    let mut ro = [0u8; 0x100];
    mem.read_bytes(base + 0x4000, &mut ro).unwrap();
    assert!(ro.iter().all(|&b| b == 0xCD));

    let mut bss_only = vec![0xFFu8; 0x1000];
    mem.read_bytes(base + 0x6000, &mut bss_only).unwrap();
    assert!(bss_only.iter().all(|&b| b == 0));

    let mut unaligned = [0u8; 0x20];
    mem.read_bytes(base + 0x8234, &mut unaligned).unwrap();
    assert!(unaligned.iter().all(|&b| b == 0x5A));

    // Five distinct page-aligned regions were created.
    assert_eq!(mem.mapped_region_count(), 5);
}

#[test]
fn relocations_apply_relative_glob_dat_abs64_and_jump_slot() {
    let base = 0x3000_0000u64;
    let mut buf = vec![0u8; 0x3000];
    write_ehdr(&mut buf, 0x200, 0x40, 56, 3);
    write_phdr(&mut buf, 0x40, PT_LOAD, PF_R | PF_X, 0, 0, 0x1000, 0x1000);
    write_phdr(&mut buf, 0x40 + 56, PT_LOAD, PF_R | PF_W, 0x1000, 0x1000, 0x2000, 0x2000);
    write_phdr(&mut buf, 0x40 + 2 * 56, PT_DYNAMIC, PF_R | PF_W, 0x1400, 0x1400, 0x100, 0x100);

    let mut dynstr = vec![0u8];
    let mut add_str = |s: &str| -> u32 {
        let off = dynstr.len() as u32;
        dynstr.extend_from_slice(s.as_bytes());
        dynstr.push(0);
        off
    };
    let s_needed = add_str("libtest.so");
    let s_ext = add_str("ext_fn");
    let s_hle = add_str("hle_fn");
    let s_foo = add_str("foo");
    let s_bar = add_str("bar");
    buf[0x1000..0x1000 + dynstr.len()].copy_from_slice(&dynstr);

    let mut dynsym = Vec::new();
    push_sym(&mut dynsym, 0, SHN_UNDEF, 0); // 0: null symbol
    push_sym(&mut dynsym, s_foo, 1, 0x300); // 1: defined
    push_sym(&mut dynsym, s_bar, 1, 0x350); // 2: defined
    push_sym(&mut dynsym, s_ext, SHN_UNDEF, 0); // 3: resolved via global_exports
    push_sym(&mut dynsym, s_hle, SHN_UNDEF, 0); // 4: resolved via HLE slot
    buf[0x1100..0x1100 + dynsym.len()].copy_from_slice(&dynsym);

    let mut rela = Vec::new();
    push_rela(&mut rela, 0x1800, R_AARCH64_RELATIVE, 0, 0x1234);
    push_rela(&mut rela, 0x1808, R_AARCH64_GLOB_DAT, 1, 0);
    push_rela(&mut rela, 0x1810, R_AARCH64_ABS64, 2, 16);
    push_rela(&mut rela, 0x1818, R_AARCH64_ABS64, 0, 0x1000);
    push_rela(&mut rela, 0x1820, R_AARCH64_ABS64, 3, 0);
    push_rela(&mut rela, 0x1828, R_AARCH64_JUMP_SLOT, 4, 0);
    push_rela(&mut rela, 0x1830, R_AARCH64_GLOB_DAT, 4, 0);
    push_rela(&mut rela, 0x1838, 9999, 1, 0); // unknown relocation type
    push_rela(&mut rela, 0x1840, R_AARCH64_RELATIVE, 0, -0x100);
    buf[0x1300..0x1300 + rela.len()].copy_from_slice(&rela);
    buf[0x1838..0x1840].copy_from_slice(&0xDEAD_BEEF_CAFE_BABEu64.to_le_bytes());

    let mut dyn_tbl = Vec::new();
    for (tag, val) in [
        (DT_NEEDED, s_needed as u64),
        (DT_STRTAB, 0x1000u64),
        (DT_STRSZ, dynstr.len() as u64),
        (DT_SYMTAB, 0x1100u64),
        (DT_SYMENT, 24u64),
        (DT_RELA, 0x1300u64),
        (DT_RELASZ, rela.len() as u64),
        (DT_RELAENT, 24u64),
        (DT_NULL, 0u64),
    ] {
        push_dyn(&mut dyn_tbl, tag, val);
    }
    buf[0x1400..0x1400 + dyn_tbl.len()].copy_from_slice(&dyn_tbl);

    let mut global_exports = HashMap::new();
    global_exports.insert("ext_fn".to_string(), 0x5555_0000u64);

    let mut mem = GuestMemory::new();
    let img = Elf64Image::load_with_exports(&buf, &mut mem, base, &global_exports).unwrap();

    assert_eq!(img.needed, vec!["libtest.so"]);
    assert_eq!(img.reloc_count, 8);

    assert_eq!(mem.read_u64(base + 0x1800).unwrap(), base + 0x1234);
    assert_eq!(mem.read_u64(base + 0x1808).unwrap(), base + 0x300);
    assert_eq!(mem.read_u64(base + 0x1810).unwrap(), base + 0x350 + 16);
    // R_AARCH64_ABS64 with the null symbol must resolve to addend only, not to an HLE slot.
    assert_eq!(mem.read_u64(base + 0x1818).unwrap(), 0x1000);
    assert_eq!(mem.read_u64(base + 0x1820).unwrap(), 0x5555_0000);

    let hle_slot = mem.read_u64(base + 0x1828).unwrap();
    assert!((HLE_TRAMPOLINE_BASE..HLE_TRAMPOLINE_END).contains(&hle_slot));
    assert_eq!(mem.read_u64(base + 0x1830).unwrap(), hle_slot);
    assert_eq!(mem.lookup_hle_symbol(hle_slot), Some("hle_fn"));
    assert_eq!(img.imports.len(), 1);
    assert_eq!(img.imports.get(&hle_slot).map(String::as_str), Some("hle_fn"));

    assert_eq!(mem.read_u64(base + 0x1838).unwrap(), 0xDEAD_BEEF_CAFE_BABE);
    assert_eq!(mem.read_u64(base + 0x1840).unwrap(), base.wrapping_sub(0x100));

    assert_eq!(img.exports.get("foo"), Some(&(base + 0x300)));
    assert_eq!(img.exports.get("bar"), Some(&(base + 0x350)));
}

#[test]
fn large_symbol_table_exports_beyond_4096_entries_and_resolves_high_index() {
    let base = 0x4000_0000u64;
    const SYM_COUNT: usize = 5000; // indices 1..=4999 defined, 5000 = ext_high
    const SYMTAB_OFF: usize = 0x1000;
    const DYNSYM_SIZE: usize = 24;
    const STRTAB_OFF: usize = 0x1F000;
    const RELA_OFF: usize = 0x2C000;
    const DYN_OFF: usize = 0x2D000;
    const GOT_OFF: usize = 0x2E000;

    let mut buf = vec![0u8; 0x30000];
    write_ehdr(&mut buf, 0x200, 0x40, 56, 2);
    write_phdr(&mut buf, 0x40, PT_LOAD, PF_R | PF_W | PF_X, 0, 0, 0x30000, 0x30000);
    write_phdr(&mut buf, 0x40 + 56, PT_DYNAMIC, PF_R | PF_W, DYN_OFF as u64, DYN_OFF as u64, 0x100, 0x100);

    let mut dynstr = vec![0u8];
    let mut names = Vec::with_capacity(SYM_COUNT);
    for i in 1..SYM_COUNT {
        let off = dynstr.len() as u32;
        dynstr.extend_from_slice(format!("sym_{i}").as_bytes());
        dynstr.push(0);
        names.push(off);
    }
    let ext_off = dynstr.len() as u32;
    dynstr.extend_from_slice(b"ext_high\0");
    assert!(STRTAB_OFF + dynstr.len() <= RELA_OFF);
    buf[STRTAB_OFF..STRTAB_OFF + dynstr.len()].copy_from_slice(&dynstr);

    let mut dynsym = Vec::with_capacity((SYM_COUNT + 1) * DYNSYM_SIZE);
    push_sym(&mut dynsym, 0, SHN_UNDEF, 0); // index 0
    for (i, &name_off) in names.iter().enumerate() {
        let value = 0x4000 + (i as u64 + 1) * 4;
        push_sym(&mut dynsym, name_off, 1, value);
    }
    push_sym(&mut dynsym, ext_off, SHN_UNDEF, 0); // index SYM_COUNT
    assert_eq!(dynsym.len(), (SYM_COUNT + 1) * DYNSYM_SIZE);
    assert!(SYMTAB_OFF + dynsym.len() <= STRTAB_OFF);
    buf[SYMTAB_OFF..SYMTAB_OFF + dynsym.len()].copy_from_slice(&dynsym);

    let mut rela = Vec::new();
    push_rela(&mut rela, GOT_OFF as u64, R_AARCH64_GLOB_DAT, SYM_COUNT as u32, 0);
    buf[RELA_OFF..RELA_OFF + rela.len()].copy_from_slice(&rela);

    let mut dyn_tbl = Vec::new();
    for (tag, val) in [
        (DT_STRTAB, STRTAB_OFF as u64),
        (DT_STRSZ, dynstr.len() as u64),
        (DT_SYMTAB, SYMTAB_OFF as u64),
        (DT_SYMENT, DYNSYM_SIZE as u64),
        (DT_RELA, RELA_OFF as u64),
        (DT_RELASZ, rela.len() as u64),
        (DT_RELAENT, 24u64),
        (DT_NULL, 0u64),
    ] {
        push_dyn(&mut dyn_tbl, tag, val);
    }
    buf[DYN_OFF..DYN_OFF + dyn_tbl.len()].copy_from_slice(&dyn_tbl);

    let mut mem = GuestMemory::new();
    let img = Elf64Image::load(&buf, &mut mem, base).unwrap();

    // Export scan must cover the whole table, not stop at the first 4096 entries.
    assert_eq!(img.exports.len(), SYM_COUNT - 1);
    assert_eq!(
        img.exports.get("sym_4999"),
        Some(&(base + 0x4000 + (SYM_COUNT as u64 - 1) * 4))
    );
    assert!(img.exports.contains_key("sym_4097"));
    assert_eq!(img.reloc_count, 1);

    let slot = mem.read_u64(base + GOT_OFF as u64).unwrap();
    assert!((HLE_TRAMPOLINE_BASE..HLE_TRAMPOLINE_END).contains(&slot));
    assert_eq!(mem.lookup_hle_symbol(slot), Some("ext_high"));
    assert_eq!(img.imports.get(&slot).map(String::as_str), Some("ext_high"));
}

#[test]
fn phdr_metadata_handles_oversized_phentsize_and_unknown_segments() {
    let base = 0x5000_0000u64;
    let mut buf = vec![0u8; 0x2000];
    let phentsize = 64u16;
    let phnum = 6u16;
    write_ehdr(&mut buf, 0x800, 0x40, phentsize, phnum);

    let ph = |i: usize| 0x40 + i * phentsize as usize;
    // PT_PHDR
    write_phdr(&mut buf, ph(0), 6, PF_R, 0x40, 0x40, 0x180, 0x180);
    // PT_NOTE with an intentionally bogus file offset; non-LOAD segments must be skipped
    write_phdr(&mut buf, ph(1), 4, PF_R, 0xFFFF_FFFF_FFFF_F000, 0x9000, 0x100, 0x100);
    // PT_LOAD RX covering the header, dynamic string table and dynamic section
    write_phdr(&mut buf, ph(2), PT_LOAD, PF_R | PF_X, 0, 0, 0x2000, 0x2000);
    // PT_DYNAMIC
    write_phdr(&mut buf, ph(3), PT_DYNAMIC, PF_R | PF_W, 0x1400, 0x1400, 0x80, 0x80);
    // PT_GNU_STACK (unknown to the loader)
    write_phdr(&mut buf, ph(4), 0x6474_E551, PF_R | PF_W, 0, 0, 0, 0);
    // second PT_LOAD with BSS in a distinct page
    write_phdr(&mut buf, ph(5), PT_LOAD, PF_R | PF_W, 0x1000, 0x3000, 0x400, 0x800);

    buf[0x800..0x810].copy_from_slice(b"phdr-payload-123");
    buf[0x1000..0x1400].fill(0x3C);
    let dynstr = b"\0libphdr.so\0";
    buf[0x1200..0x1200 + dynstr.len()].copy_from_slice(dynstr);
    let mut dyn_tbl = Vec::new();
    push_dyn(&mut dyn_tbl, DT_NEEDED, 1);
    push_dyn(&mut dyn_tbl, DT_STRTAB, 0x1200);
    push_dyn(&mut dyn_tbl, DT_STRSZ, dynstr.len() as u64);
    push_dyn(&mut dyn_tbl, DT_NULL, 0);
    buf[0x1400..0x1400 + dyn_tbl.len()].copy_from_slice(&dyn_tbl);

    let mut mem = GuestMemory::new();
    let img = Elf64Image::load(&buf, &mut mem, base).unwrap();
    assert_eq!(img.needed, vec!["libphdr.so"]);
    assert_eq!(img.entry_va, base + 0x800);

    let mut payload = [0u8; 16];
    mem.read_bytes(base + 0x800, &mut payload).unwrap();
    assert_eq!(&payload, b"phdr-payload-123");

    let mut data = [0u8; 4];
    mem.read_bytes(base + 0x3000, &mut data).unwrap();
    assert_eq!(data, [0x3C; 4]);
    let mut bss = vec![0xFFu8; 0x400];
    mem.read_bytes(base + 0x3400, &mut bss).unwrap();
    assert!(bss.iter().all(|&b| b == 0));
    assert_eq!(mem.mapped_region_count(), 2);
}

fn dyn_elf(dyn_tags: &[(i64, u64)], dynstr: &[u8], dynsym: &[u8], rela: &[u8]) -> Vec<u8> {
    let mut buf = vec![0u8; 0x2000];
    write_ehdr(&mut buf, 0x100, 0x40, 56, 2);
    write_phdr(&mut buf, 0x40, PT_LOAD, PF_R | PF_W | PF_X, 0, 0, 0x2000, 0x2000);
    write_phdr(&mut buf, 0x40 + 56, PT_DYNAMIC, PF_R | PF_W, 0x1400, 0x1400, 0xA0, 0xA0);
    assert!(0x1000 + dynstr.len() <= 0x1100);
    buf[0x1000..0x1000 + dynstr.len()].copy_from_slice(dynstr);
    assert!(0x1100 + dynsym.len() <= 0x1200);
    buf[0x1100..0x1100 + dynsym.len()].copy_from_slice(dynsym);
    assert!(0x1200 + rela.len() <= 0x1400);
    buf[0x1200..0x1200 + rela.len()].copy_from_slice(rela);
    let mut dyn_bytes = Vec::new();
    for &(tag, val) in dyn_tags {
        push_dyn(&mut dyn_bytes, tag, val);
    }
    push_dyn(&mut dyn_bytes, DT_NULL, 0);
    assert!(0x1400 + dyn_bytes.len() <= 0x1800);
    buf[0x1400..0x1400 + dyn_bytes.len()].copy_from_slice(&dyn_bytes);
    buf
}

#[test]
fn error_handling_rejects_malformed_elfs_without_panicking() {
    let base = 0x6000_0000u64;

    let load_err = |bytes: &[u8]| {
        let mut mem = GuestMemory::new();
        match Elf64Image::load(bytes, &mut mem, base) {
            Ok(_) => panic!("expected ELF load failure"),
            Err(e) => e.to_string(),
        }
    };

    // Truncated header / bad ident.
    assert!(load_err(&[0u8; 32]).contains("too small"));
    let valid = dyn_elf(&[], b"\0", b"", b"");
    let mut bad_magic = valid.clone();
    bad_magic[0] = 0;
    assert!(load_err(&bad_magic).contains("magic"));
    let mut bad_class = valid.clone();
    bad_class[4] = 1;
    assert!(load_err(&bad_class).contains("ELFCLASS64"));
    let mut bad_endian = valid.clone();
    bad_endian[5] = 2;
    assert!(load_err(&bad_endian).contains("little-endian"));
    let mut bad_machine = valid.clone();
    bad_machine[18..20].copy_from_slice(&62u16.to_le_bytes());
    assert!(load_err(&bad_machine).contains("EM_AARCH64"));

    // Bad / overflowing program header table metadata.
    let mut bad_phentsize = valid.clone();
    bad_phentsize[54..56].copy_from_slice(&32u16.to_le_bytes());
    assert!(load_err(&bad_phentsize).contains("e_phentsize"));
    let mut huge_phoff = valid.clone();
    huge_phoff[32..40].copy_from_slice(&u64::MAX.to_le_bytes());
    assert!(load_err(&huge_phoff).contains("program header table"));
    let mut truncated_phdr = valid.clone();
    truncated_phdr[32..40].copy_from_slice(&(0x2000u64 - 8).to_le_bytes());
    assert!(load_err(&truncated_phdr).contains("program header table"));
    let mut too_many_phdrs = valid.clone();
    too_many_phdrs[56..58].copy_from_slice(&u16::MAX.to_le_bytes());
    assert!(load_err(&too_many_phdrs).contains("program header table"));

    // PT_LOAD file range outside the file and offset addition overflow.
    let mut oob_load = valid.clone();
    write_phdr(&mut oob_load, 0x40, PT_LOAD, PF_R, 0x1F80, 0, 0x100, 0x100);
    assert!(load_err(&oob_load).contains("PT_LOAD out of bounds"));
    let mut overflow_load = valid.clone();
    write_phdr(
        &mut overflow_load,
        0x40,
        PT_LOAD,
        PF_R,
        u64::MAX - 8,
        0,
        0x20,
        0x20,
    );
    assert!(load_err(&overflow_load).contains("overflow"));

    // PT_DYNAMIC pointing into unmapped guest memory.
    let mut unmapped_dynamic = valid.clone();
    write_phdr(&mut unmapped_dynamic, 0x40 + 56, PT_DYNAMIC, PF_R, 0x1400, 0x9000, 0x20, 0x20);
    assert!(load_err(&unmapped_dynamic).contains("out of bounds"));

    // Relocation referencing a symbol without .dynsym/.dynstr.
    let mut rela = Vec::new();
    push_rela(&mut rela, 0x1800, R_AARCH64_GLOB_DAT, 1, 0);
    let missing_tables = dyn_elf(
        &[
            (DT_STRTAB, 0x1000),
            (DT_STRSZ, 4),
            (DT_RELA, 0x1200),
            (DT_RELASZ, rela.len() as u64),
            (DT_RELAENT, 24),
        ],
        b"\0foo\0",
        b"",
        &rela,
    );
    assert!(load_err(&missing_tables).contains("dynsym"));

    // Relocation with a defined symbol writing to an unmapped address.
    let mut dynsym = Vec::new();
    push_sym(&mut dynsym, 0, SHN_UNDEF, 0);
    push_sym(&mut dynsym, 1, 1, 0x200);
    let mut oob_rela = Vec::new();
    push_rela(&mut oob_rela, 0x7000, R_AARCH64_GLOB_DAT, 1, 0);
    let oob_reloc = dyn_elf(
        &[
            (DT_STRTAB, 0x1000),
            (DT_STRSZ, 5),
            (DT_SYMTAB, 0x1100),
            (DT_SYMENT, 24),
            (DT_RELA, 0x1200),
            (DT_RELASZ, oob_rela.len() as u64),
            (DT_RELAENT, 24),
        ],
        b"\0foo\0",
        &dynsym,
        &oob_rela,
    );
    assert!(load_err(&oob_reloc).contains("out of bounds"));

    // Symbol index * stride overflow must be a clean error, not a panic.
    let mut stride_rela = Vec::new();
    push_rela(&mut stride_rela, 0x1800, R_AARCH64_GLOB_DAT, 4, 0);
    let stride_overflow = dyn_elf(
        &[
            (DT_STRTAB, 0x1000),
            (DT_STRSZ, 5),
            (DT_SYMTAB, 0x1100),
            (DT_SYMENT, 0x8000_0000_0000_0000),
            (DT_RELA, 0x1200),
            (DT_RELASZ, stride_rela.len() as u64),
            (DT_RELAENT, 24),
        ],
        b"\0foo\0",
        &dynsym,
        &stride_rela,
    );
    assert!(load_err(&stride_overflow).contains("overflow"));

    // Symbol table entry outside mapped guest memory.
    let mut edge_rela = Vec::new();
    push_rela(&mut edge_rela, 0x1800, R_AARCH64_GLOB_DAT, 1, 0);
    let edge_symtab = dyn_elf(
        &[
            (DT_STRTAB, 0x1000),
            (DT_STRSZ, 5),
            (DT_SYMTAB, 0x1FF0),
            (DT_SYMENT, 24),
            (DT_RELA, 0x1200),
            (DT_RELASZ, edge_rela.len() as u64),
            (DT_RELAENT, 24),
        ],
        b"\0foo\0",
        &dynsym,
        &edge_rela,
    );
    assert!(load_err(&edge_symtab).contains("out of bounds"));

    // JMPREL with a truncated table entry.
    let mut jmp_rela = Vec::new();
    push_rela(&mut jmp_rela, 0x1800, R_AARCH64_JUMP_SLOT, 1, 0);
    let mut jmp_elf = dyn_elf(
        &[
            (DT_STRTAB, 0x1000),
            (DT_STRSZ, 5),
            (DT_SYMTAB, 0x1100),
            (DT_SYMENT, 24),
            (DT_JMPREL, 0x1FF0),
            (DT_PLTRELSZ, jmp_rela.len() as u64),
        ],
        b"\0foo\0",
        &dynsym,
        b"",
    );
    // Put the JMPREL entry half past the end of the mapped segment.
    jmp_elf[0x1FF0..0x2000].fill(0);
    assert!(!load_err(&jmp_elf).is_empty());
}
