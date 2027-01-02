// SPDX-License-Identifier: GPL-3.0-or-later
//! Minimal ELF64 AArch64 shared-object loader with dynamic relocations and HLE import binding.

use crate::memory::{GuestMemory, PROT_EXEC, PROT_READ, PROT_WRITE};
use anyhow::{bail, Result};
use std::collections::HashMap;

pub const ELF_MAGIC: [u8; 4] = [0x7f, b'E', b'L', b'F'];
pub const ELFCLASS64: u8 = 2;
pub const ELFDATA2LSB: u8 = 1;
pub const EM_AARCH64: u16 = 183;

pub const PT_LOAD: u32 = 1;
pub const PT_DYNAMIC: u32 = 2;
pub const PF_X: u32 = 1;
pub const PF_W: u32 = 2;
pub const PF_R: u32 = 4;

pub const DT_NULL: i64 = 0;
pub const DT_NEEDED: i64 = 1;
pub const DT_PLTRELSZ: i64 = 2;
pub const DT_STRTAB: i64 = 5;
pub const DT_SYMTAB: i64 = 6;
pub const DT_RELA: i64 = 7;
pub const DT_RELASZ: i64 = 8;
pub const DT_RELAENT: i64 = 9;
pub const DT_STRSZ: i64 = 10;
pub const DT_SYMENT: i64 = 11;
pub const DT_INIT: i64 = 12;
pub const DT_FINI: i64 = 13;
pub const DT_JMPREL: i64 = 23;
pub const DT_INIT_ARRAY: i64 = 25;
pub const DT_FINI_ARRAY: i64 = 26;
pub const DT_INIT_ARRAYSZ: i64 = 27;
pub const DT_FINI_ARRAYSZ: i64 = 28;

pub const R_AARCH64_ABS64: u32 = 257;
pub const R_AARCH64_GLOB_DAT: u32 = 1025;
pub const R_AARCH64_JUMP_SLOT: u32 = 1026;
pub const R_AARCH64_RELATIVE: u32 = 1027;

pub const SHN_UNDEF: u16 = 0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Elf64ProgramHeader {
    pub p_type: u32,
    pub p_flags: u32,
    pub p_offset: u64,
    pub p_vaddr: u64,
    pub p_paddr: u64,
    pub p_filesz: u64,
    pub p_memsz: u64,
    pub p_align: u64,
}

#[derive(Debug, Clone)]
pub struct Elf64Image {
    pub base_va: u64,
    pub entry_va: u64,
    pub needed: Vec<String>,
    pub exports: HashMap<String, u64>,
    pub imports: HashMap<u64, String>,
    pub reloc_count: usize,
    /// Constructor call order: `DT_INIT` followed by `DT_INIT_ARRAY` entries.
    pub init_fns: Vec<u64>,
    /// Destructor call order: `DT_FINI_ARRAY` entries reversed, then `DT_FINI`.
    pub fini_fns: Vec<u64>,
    pub dt_init: Option<u64>,
    pub dt_init_array: Vec<u64>,
    pub dt_fini: Option<u64>,
    pub dt_fini_array: Vec<u64>,
    pub program_headers: Vec<Elf64ProgramHeader>,
    pub phdr_va: u64,
    pub phnum: u16,
}

fn read_u16(b: &[u8], off: usize) -> Result<u16> {
    let s = b.get(off..off + 2).ok_or_else(|| anyhow::anyhow!("ELF truncated at {off:#x}"))?;
    Ok(u16::from_le_bytes([s[0], s[1]]))
}

fn read_u32(b: &[u8], off: usize) -> Result<u32> {
    let s = b.get(off..off + 4).ok_or_else(|| anyhow::anyhow!("ELF truncated at {off:#x}"))?;
    Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn read_u64(b: &[u8], off: usize) -> Result<u64> {
    let s = b.get(off..off + 8).ok_or_else(|| anyhow::anyhow!("ELF truncated at {off:#x}"))?;
    Ok(u64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]))
}

fn read_i64(b: &[u8], off: usize) -> Result<i64> {
    Ok(read_u64(b, off)? as i64)
}

impl Elf64Image {
    /// Load an ELF64 little-endian AArch64 shared object into `mem` at `base_va`.
    pub fn load(bytes: &[u8], mem: &mut GuestMemory, base_va: u64) -> Result<Self> {
        Self::load_with_exports(bytes, mem, base_va, &HashMap::new())
    }

    /// Load an ELF64 little-endian AArch64 shared object, resolving undefined symbols
    /// against `global_exports` before falling back to HLE trampoline slots.
    pub fn load_with_exports(
        bytes: &[u8],
        mem: &mut GuestMemory,
        base_va: u64,
        global_exports: &HashMap<String, u64>,
    ) -> Result<Self> {
        if bytes.len() < 64 {
            bail!("ELF too small: {} bytes", bytes.len());
        }
        if bytes[0..4] != ELF_MAGIC {
            bail!("invalid ELF magic");
        }
        if bytes[4] != ELFCLASS64 {
            bail!("expected ELFCLASS64, got {}", bytes[4]);
        }
        if bytes[5] != ELFDATA2LSB {
            bail!("expected little-endian ELFDATA2LSB, got {}", bytes[5]);
        }
        let machine = read_u16(bytes, 18)?;
        if machine != EM_AARCH64 {
            bail!("expected EM_AARCH64 (183), got {machine}");
        }

        let e_entry = read_u64(bytes, 24)?;
        let e_phoff = read_u64(bytes, 32)? as usize;
        let e_phentsize = read_u16(bytes, 54)? as usize;
        let e_phnum = read_u16(bytes, 56)? as usize;

        if e_phentsize < 56 {
            bail!("invalid e_phentsize: {e_phentsize}");
        }

        let mut dyn_va: Option<u64> = None;
        let mut dyn_sz: usize = 0;
        let mut program_headers = Vec::with_capacity(e_phnum);

        // 1. Map all PT_LOAD segments and retain safe program-header metadata.
        for i in 0..e_phnum {
            let ph = e_phoff + i * e_phentsize;
            let p_type = read_u32(bytes, ph)?;
            let p_flags = read_u32(bytes, ph + 4)?;
            let p_offset = read_u64(bytes, ph + 8)?;
            let p_vaddr = read_u64(bytes, ph + 16)?;
            let p_paddr = read_u64(bytes, ph + 24)?;
            let p_filesz = read_u64(bytes, ph + 32)?;
            let p_memsz = read_u64(bytes, ph + 40)?;
            let p_align = read_u64(bytes, ph + 48)?;
            program_headers.push(Elf64ProgramHeader {
                p_type,
                p_flags,
                p_offset,
                p_vaddr,
                p_paddr,
                p_filesz,
                p_memsz,
                p_align,
            });

            match p_type {
                PT_LOAD => {
                    let seg_va = base_va.wrapping_add(p_vaddr);
                    let mut prot = 0u32;
                    if p_flags & PF_R != 0 {
                        prot |= PROT_READ;
                    }
                    if p_flags & PF_W != 0 {
                        prot |= PROT_WRITE;
                    }
                    if p_flags & PF_X != 0 {
                        prot |= PROT_EXEC;
                    }
                    mem.alloc_at(seg_va, p_memsz.max(p_filesz), prot)?;
                    if p_filesz > 0 {
                        let filesz = p_filesz as usize;
                        let off = p_offset as usize;
                        let seg_bytes = bytes
                            .get(off..off + filesz)
                            .ok_or_else(|| anyhow::anyhow!("PT_LOAD out of bounds"))?;
                        mem.write_bytes(seg_va, seg_bytes)?;
                    }
                }
                PT_DYNAMIC => {
                    dyn_va = Some(base_va.wrapping_add(p_vaddr));
                    dyn_sz = p_memsz.max(p_filesz) as usize;
                }
                _ => {}
            }
        }

        // Materialize a guest-readable copy of the program-header table.
        let phdr_table_size = e_phnum.saturating_mul(e_phentsize);
        let preferred_phdr_va = base_va.wrapping_add(e_phoff as u64);
        let phdr_va = if phdr_table_size == 0 {
            preferred_phdr_va
        } else {
            let mut probe = vec![0u8; phdr_table_size];
            if mem.read_bytes(preferred_phdr_va, &mut probe).is_ok() {
                preferred_phdr_va
            } else {
                let raw = bytes.get(e_phoff..e_phoff + phdr_table_size).ok_or_else(|| {
                    anyhow::anyhow!("program-header table out of bounds")
                })?;
                let copy_va = mem.malloc_simple(phdr_table_size as u64);
                if copy_va == 0 {
                    bail!("failed to allocate guest phdr table");
                }
                mem.write_bytes(copy_va, raw)?;
                copy_va
            }
        };

        let mut needed_offs = Vec::new();
        let mut strtab_va: Option<u64> = None;
        let mut symtab_va: Option<u64> = None;
        let mut strsz: usize = 0;
        let mut syment: usize = 24;
        let mut rela_va: Option<u64> = None;
        let mut relasz: usize = 0;
        let mut relaent: usize = 24;
        let mut jmprel_va: Option<u64> = None;
        let mut pltrelsz: usize = 0;
        let mut init_va: Option<u64> = None;
        let mut init_array_va: Option<u64> = None;
        let mut init_arraysz: usize = 0;
        let mut fini_va: Option<u64> = None;
        let mut fini_array_va: Option<u64> = None;
        let mut fini_arraysz: usize = 0;

        // 2. Parse PT_DYNAMIC table from mapped guest memory.
        if let Some(dva) = dyn_va {
            let max_entries = dyn_sz / 16;
            for i in 0..max_entries {
                let off = dva + (i * 16) as u64;
                let tag = mem.read_u64(off)? as i64;
                let val = mem.read_u64(off + 8)?;
                match tag {
                    DT_NULL => break,
                    DT_NEEDED => needed_offs.push(val),
                    DT_STRTAB => strtab_va = Some(base_va.wrapping_add(val)),
                    DT_SYMTAB => symtab_va = Some(base_va.wrapping_add(val)),
                    DT_STRSZ => strsz = val as usize,
                    DT_SYMENT => syment = val.max(24) as usize,
                    DT_RELA => rela_va = Some(base_va.wrapping_add(val)),
                    DT_RELASZ => relasz = val as usize,
                    DT_RELAENT => relaent = val.max(24) as usize,
                    DT_JMPREL => jmprel_va = Some(base_va.wrapping_add(val)),
                    DT_PLTRELSZ => pltrelsz = val as usize,
                    DT_INIT => {
                        if val != 0 {
                            init_va = Some(base_va.wrapping_add(val));
                        }
                    }
                    DT_INIT_ARRAY => {
                        if val != 0 {
                            init_array_va = Some(base_va.wrapping_add(val));
                        }
                    }
                    DT_INIT_ARRAYSZ => init_arraysz = val as usize,
                    DT_FINI => {
                        if val != 0 {
                            fini_va = Some(base_va.wrapping_add(val));
                        }
                    }
                    DT_FINI_ARRAY => {
                        if val != 0 {
                            fini_array_va = Some(base_va.wrapping_add(val));
                        }
                    }
                    DT_FINI_ARRAYSZ => fini_arraysz = val as usize,
                    _ => {}
                }
            }
        }

        // Fallback: if STRTAB/SYMTAB in minimal ELF already include base_va offset, keep safe.
        let mut needed = Vec::new();
        if let Some(st) = strtab_va {
            for off in needed_offs {
                let max = strsz.max(256);
                if let Ok(name) = mem.read_cstr(st + off, max) {
                    needed.push(name);
                }
            }
        }

        let mut exports = HashMap::new();
        let mut imports = HashMap::new();
        let mut reloc_count = 0usize;

        // Helper to read symbol name and address from .dynsym.
        let resolve_sym = |sym_idx: usize,
                           mem: &mut GuestMemory,
                           exports: &mut HashMap<String, u64>,
                           imports: &mut HashMap<u64, String>|
         -> Result<u64> {
            let (Some(symtab), Some(strtab)) = (symtab_va, strtab_va) else {
                bail!("ELF relocation references symbol {sym_idx} but lacks .dynsym/.dynstr");
            };
            let entry = symtab + (sym_idx * syment) as u64;
            let st_name = mem.read_u32(entry)?;
            let st_shndx = {
                let mut b = [0u8; 2];
                mem.read_bytes(entry + 6, &mut b)?;
                u16::from_le_bytes(b)
            };
            let st_value = mem.read_u64(entry + 8)?;
            let name = mem.read_cstr(strtab + st_name as u64, strsz.max(256))?;

            if st_shndx == SHN_UNDEF || st_value == 0 {
                if let Some(&ext_va) = global_exports.get(&name) {
                    return Ok(ext_va);
                }
                let slot = mem.allocate_hle_slot(&name)?;
                imports.insert(slot, name);
                Ok(slot)
            } else {
                let addr = base_va.wrapping_add(st_value);
                if !name.is_empty() {
                    exports.insert(name, addr);
                }
                Ok(addr)
            }
        };

        // 3. Apply RELA and JMPREL relocations.
        let mut reloc_tables = Vec::new();
        if let Some(va) = rela_va {
            reloc_tables.push((va, relasz));
        }
        if let Some(va) = jmprel_va {
            reloc_tables.push((va, pltrelsz));
        }

        for (table_va, table_sz) in reloc_tables {
            let count = table_sz / relaent;
            for i in 0..count {
                let entry = table_va + (i * relaent) as u64;
                let r_offset = mem.read_u64(entry)?;
                let r_info = mem.read_u64(entry + 8)?;
                let r_addend = read_i64_from_mem(mem, entry + 16)?;
                let r_type = (r_info & 0xFFFF_FFFF) as u32;
                let r_sym = (r_info >> 32) as usize;
                let target_va = base_va.wrapping_add(r_offset);

                match r_type {
                    R_AARCH64_RELATIVE => {
                        let val = (base_va as i64).wrapping_add(r_addend) as u64;
                        mem.write_u64(target_va, val)?;
                        reloc_count += 1;
                    }
                    R_AARCH64_ABS64 | R_AARCH64_GLOB_DAT | R_AARCH64_JUMP_SLOT => {
                        let sym_va = resolve_sym(r_sym, mem, &mut exports, &mut imports)?;
                        let val = (sym_va as i64).wrapping_add(r_addend) as u64;
                        mem.write_u64(target_va, val)?;
                        reloc_count += 1;
                    }
                    _ => {}
                }
            }
        }

        // Also scan exported symbols if STRTAB lies directly after SYMTAB.
        if let (Some(symtab), Some(strtab)) = (symtab_va, strtab_va) {
            if strtab > symtab {
                let sym_bytes = (strtab - symtab) as usize;
                let nsyms = (sym_bytes / syment).min(4096);
                for idx in 1..nsyms {
                    let entry = symtab + (idx * syment) as u64;
                    let Ok(st_name) = mem.read_u32(entry) else { break };
                    let mut sh = [0u8; 2];
                    if mem.read_bytes(entry + 6, &mut sh).is_err() {
                        break;
                    }
                    let st_shndx = u16::from_le_bytes(sh);
                    let Ok(st_value) = mem.read_u64(entry + 8) else { break };
                    if st_shndx != SHN_UNDEF && st_value != 0 {
                        if let Ok(name) = mem.read_cstr(strtab + st_name as u64, strsz.max(256)) {
                            if !name.is_empty() {
                                exports.insert(name, base_va.wrapping_add(st_value));
                            }
                        }
                    }
                }
            }
        }

        let dt_init = init_va.filter(|&v| v != 0);
        let dt_init_array = read_fn_array(mem, init_array_va, init_arraysz);
        let mut init_fns = Vec::new();
        if let Some(iva) = dt_init {
            init_fns.push(iva);
        }
        init_fns.extend(dt_init_array.iter().copied());

        let dt_fini = fini_va.filter(|&v| v != 0);
        let dt_fini_array = read_fn_array(mem, fini_array_va, fini_arraysz);
        let mut fini_fns: Vec<u64> = dt_fini_array.iter().rev().copied().collect();
        if let Some(fva) = dt_fini {
            fini_fns.push(fva);
        }

        let _ = read_i64;
        Ok(Self {
            base_va,
            entry_va: base_va.wrapping_add(e_entry),
            needed,
            exports,
            imports,
            reloc_count,
            init_fns,
            fini_fns,
            dt_init,
            dt_init_array,
            dt_fini,
            dt_fini_array,
            program_headers,
            phdr_va,
            phnum: e_phnum.min(u16::MAX as usize) as u16,
        })
    }
}

fn read_i64_from_mem(mem: &GuestMemory, va: u64) -> Result<i64> {
    Ok(mem.read_u64(va)? as i64)
}

fn read_fn_array(mem: &GuestMemory, va: Option<u64>, size: usize) -> Vec<u64> {
    let Some(va) = va else {
        return Vec::new();
    };
    let count = (size / 8).min(512);
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        if let Ok(fn_va) = mem.read_u64(va + (i as u64) * 8) {
            if fn_va != 0 && fn_va != u64::MAX {
                out.push(fn_va);
            }
        }
    }
    out
}

impl Elf64Image {
    /// Stable snapshot of the loaded program headers for safe external inspection.
    pub fn phdrs(&self) -> &[Elf64ProgramHeader] {
        &self.program_headers
    }

    /// First program header matching `p_type`, if any.
    pub fn find_phdr(&self, p_type: u32) -> Option<&Elf64ProgramHeader> {
        self.program_headers.iter().find(|ph| ph.p_type == p_type)
    }

    /// Constructor and destructor addresses in execution order.
    pub fn lifecycle_fns(&self) -> (Vec<u64>, Vec<u64>) {
        (self.init_fns.clone(), self.fini_fns.clone())
    }
}
