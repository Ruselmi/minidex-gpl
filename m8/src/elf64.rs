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
pub const DT_JMPREL: i64 = 23;
pub const DT_INIT_ARRAY: i64 = 25;
pub const DT_INIT_ARRAYSZ: i64 = 27;

pub const R_AARCH64_ABS64: u32 = 257;
pub const R_AARCH64_GLOB_DAT: u32 = 1025;
pub const R_AARCH64_JUMP_SLOT: u32 = 1026;
pub const R_AARCH64_RELATIVE: u32 = 1027;

pub const SHN_UNDEF: u16 = 0;

#[derive(Debug, Clone)]
pub struct Elf64Image {
    pub base_va: u64,
    pub entry_va: u64,
    pub needed: Vec<String>,
    pub exports: HashMap<String, u64>,
    pub imports: HashMap<u64, String>,
    pub reloc_count: usize,
    pub init_fns: Vec<u64>,
}

fn read_u16(b: &[u8], off: usize) -> Result<u16> {
    let end = off
        .checked_add(2)
        .ok_or_else(|| anyhow::anyhow!("ELF offset overflow at {off:#x}"))?;
    let s = b.get(off..end).ok_or_else(|| anyhow::anyhow!("ELF truncated at {off:#x}"))?;
    Ok(u16::from_le_bytes([s[0], s[1]]))
}

fn read_u32(b: &[u8], off: usize) -> Result<u32> {
    let end = off
        .checked_add(4)
        .ok_or_else(|| anyhow::anyhow!("ELF offset overflow at {off:#x}"))?;
    let s = b.get(off..end).ok_or_else(|| anyhow::anyhow!("ELF truncated at {off:#x}"))?;
    Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn read_u64(b: &[u8], off: usize) -> Result<u64> {
    let end = off
        .checked_add(8)
        .ok_or_else(|| anyhow::anyhow!("ELF offset overflow at {off:#x}"))?;
    let s = b.get(off..end).ok_or_else(|| anyhow::anyhow!("ELF truncated at {off:#x}"))?;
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
        let ph_table_size = e_phentsize
            .checked_mul(e_phnum)
            .ok_or_else(|| anyhow::anyhow!("program header table size overflow"))?;
        let ph_table_end = e_phoff
            .checked_add(ph_table_size)
            .ok_or_else(|| anyhow::anyhow!("program header table offset overflow"))?;
        if ph_table_end > bytes.len() {
            bail!(
                "program header table out of bounds: {e_phoff:#x}..{ph_table_end:#x} for {}-byte ELF",
                bytes.len()
            );
        }

        let mut dyn_va: Option<u64> = None;
        let mut dyn_sz: usize = 0;

        // 1. Map all PT_LOAD segments.
        for i in 0..e_phnum {
            let ph = e_phoff + i * e_phentsize;
            let p_type = read_u32(bytes, ph)?;
            let p_flags = read_u32(bytes, ph + 4)?;
            let p_offset = usize::try_from(read_u64(bytes, ph + 8)?)
                .map_err(|_| anyhow::anyhow!("PT_LOAD p_offset too large"))?;
            let p_vaddr = read_u64(bytes, ph + 16)?;
            let p_filesz = usize::try_from(read_u64(bytes, ph + 32)?)
                .map_err(|_| anyhow::anyhow!("PT_LOAD p_filesz too large"))?;
            let p_memsz = read_u64(bytes, ph + 40)?;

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
                    mem.alloc_at(seg_va, p_memsz.max(p_filesz as u64), prot)?;
                    if p_filesz > 0 {
                        let seg_end = p_offset.checked_add(p_filesz).ok_or_else(|| {
                            anyhow::anyhow!("PT_LOAD range overflow at file offset {p_offset:#x}")
                        })?;
                        let seg_bytes = bytes
                            .get(p_offset..seg_end)
                            .ok_or_else(|| anyhow::anyhow!("PT_LOAD out of bounds"))?;
                        mem.write_bytes(seg_va, seg_bytes)?;
                    }
                }
                PT_DYNAMIC => {
                    dyn_va = Some(base_va.wrapping_add(p_vaddr));
                    dyn_sz = p_memsz.max(p_filesz as u64) as usize;
                }
                _ => {}
            }
        }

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

        // 2. Parse PT_DYNAMIC table from mapped guest memory.
        if let Some(dva) = dyn_va {
            let max_entries = dyn_sz / 16;
            for i in 0..max_entries {
                let off = dva
                    .checked_add((i * 16) as u64)
                    .ok_or_else(|| anyhow::anyhow!("PT_DYNAMIC entry address overflow"))?;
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
            if sym_idx == 0 {
                return Ok(0);
            }
            let (Some(symtab), Some(strtab)) = (symtab_va, strtab_va) else {
                bail!("ELF relocation references symbol {sym_idx} but lacks .dynsym/.dynstr");
            };
            let sym_off = sym_idx.checked_mul(syment).ok_or_else(|| {
                anyhow::anyhow!("symbol index {sym_idx} overflows symbol table stride")
            })?;
            let entry = symtab
                .checked_add(sym_off as u64)
                .ok_or_else(|| anyhow::anyhow!("symbol {sym_idx} address overflow"))?;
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
                let rel_off = i
                    .checked_mul(relaent)
                    .ok_or_else(|| anyhow::anyhow!("relocation table index overflow"))?;
                let entry = table_va
                    .checked_add(rel_off as u64)
                    .ok_or_else(|| anyhow::anyhow!("relocation table address overflow"))?;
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
                let nsyms = sym_bytes / syment;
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

        let mut init_fns = Vec::new();
        if let Some(iva) = init_va {
            if iva != 0 {
                init_fns.push(iva);
            }
        }
        if let Some(arr_va) = init_array_va {
            let count = (init_arraysz / 8).min(512);
            for i in 0..count {
                if let Ok(fn_va) = mem.read_u64(arr_va + (i * 8) as u64) {
                    if fn_va != 0 && fn_va != u64::MAX {
                        init_fns.push(fn_va);
                    }
                }
            }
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
        })
    }
}

fn read_i64_from_mem(mem: &GuestMemory, va: u64) -> Result<i64> {
    Ok(mem.read_u64(va)? as i64)
}
