// SPDX-License-Identifier: GPL-3.0-or-later
//! Minimal ELF64 AArch64 shared-object loader with dynamic relocations and HLE import binding.

use crate::memory::{GuestMemory, PAGE_SIZE, PROT_EXEC, PROT_READ, PROT_WRITE};
use anyhow::{bail, Result};
use std::collections::HashMap;

pub const ELF_MAGIC: [u8; 4] = [0x7f, b'E', b'L', b'F'];
pub const ELFCLASS64: u8 = 2;
pub const ELFDATA2LSB: u8 = 1;
pub const EM_AARCH64: u16 = 183;

pub const PT_LOAD: u32 = 1;
pub const PT_DYNAMIC: u32 = 2;
pub const PT_TLS: u32 = 7;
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
pub const R_AARCH64_TLS_DTPMOD64: u32 = 1028;
pub const R_AARCH64_TLS_DTPREL64: u32 = 1029;
pub const R_AARCH64_TLS_TPREL64: u32 = 1030;
pub const R_AARCH64_TLSDESC: u32 = 1031;

pub const SHN_UNDEF: u16 = 0;
const STT_TLS: u8 = 6;

/// Size of the thread control block preceding the first static TLS block.
/// The thread pointer (`TPIDR_EL0`) points at the start of the TCB, so static
/// TLS blocks live at positive offsets from TP (AArch64 TLS variant I).
pub const TLS_TCB_SIZE: u64 = 16;

/// Placement and initial image of a module's `PT_TLS` segment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Elf64TlsSegment {
    /// Dynamic linker module id (the first module loaded is id 1).
    pub module_id: u64,
    /// Offset from the thread pointer to the start of this module's TLS block.
    pub tp_offset: i64,
    /// Total size of the TLS block (`.tdata` + `.tbss`).
    pub memsz: u64,
    /// Alignment of the TLS block (always a power of two >= 1).
    pub align: u64,
    /// Initialized bytes from the `PT_TLS` segment; the remainder is zeroed.
    pub init_image: Vec<u8>,
}

/// Allocates static TLS slots (module ids and TP-relative offsets) for
/// modules loaded into a shared address space.
#[derive(Debug, Clone)]
pub struct TlsAllocator {
    next_module_id: u64,
    next_offset: u64,
}

impl Default for TlsAllocator {
    fn default() -> Self {
        Self::new()
    }
}

impl TlsAllocator {
    pub fn new() -> Self {
        Self {
            next_module_id: 1,
            next_offset: TLS_TCB_SIZE,
        }
    }

    /// Reserve a static TLS block of `memsz` bytes aligned to `align`.
    /// Returns `(module_id, tp_offset)`.
    pub fn allocate(&mut self, memsz: u64, align: u64) -> (u64, i64) {
        let align = align.max(1).next_power_of_two();
        let offset = (self.next_offset + align - 1) & !(align - 1);
        let module_id = self.next_module_id;
        self.next_module_id += 1;
        self.next_offset = offset.saturating_add(memsz);
        (module_id, offset as i64)
    }

    /// Module id that the next [`allocate`](Self::allocate) call will return.
    pub fn next_module_id(&self) -> u64 {
        self.next_module_id
    }

    /// Offset from the thread pointer that the next allocation starts after.
    pub fn next_tp_offset(&self) -> u64 {
        self.next_offset
    }
}

#[derive(Debug, Clone)]
pub struct Elf64Image {
    pub base_va: u64,
    pub entry_va: u64,
    pub needed: Vec<String>,
    pub exports: HashMap<String, u64>,
    pub imports: HashMap<u64, String>,
    pub reloc_count: usize,
    pub init_fns: Vec<u64>,
    pub tls: Option<Elf64TlsSegment>,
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
        let mut tls_alloc = TlsAllocator::new();
        Self::load_with_exports_and_tls(bytes, mem, base_va, global_exports, &mut tls_alloc)
    }

    /// Load an ELF64 shared object with a private TLS allocator.
    pub fn load_with_tls(
        bytes: &[u8],
        mem: &mut GuestMemory,
        base_va: u64,
        tls_alloc: &mut TlsAllocator,
    ) -> Result<Self> {
        Self::load_with_exports_and_tls(bytes, mem, base_va, &HashMap::new(), tls_alloc)
    }

    /// Load an ELF64 little-endian AArch64 shared object, allocating its `PT_TLS`
    /// block from `tls_alloc` and applying `R_AARCH64_TLS_*` dynamic relocations.
    pub fn load_with_exports_and_tls(
        bytes: &[u8],
        mem: &mut GuestMemory,
        base_va: u64,
        global_exports: &HashMap<String, u64>,
        tls_alloc: &mut TlsAllocator,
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
        let mut tls_phdr: Option<(usize, usize, u64, u64)> = None;

        // 1. Map all PT_LOAD segments.
        for i in 0..e_phnum {
            let ph = e_phoff + i * e_phentsize;
            let p_type = read_u32(bytes, ph)?;
            let p_flags = read_u32(bytes, ph + 4)?;
            let p_offset = read_u64(bytes, ph + 8)? as usize;
            let p_vaddr = read_u64(bytes, ph + 16)?;
            let p_filesz = read_u64(bytes, ph + 32)? as usize;
            let p_memsz = read_u64(bytes, ph + 40)?;
            let p_align = read_u64(bytes, ph + 48)?;

            match p_type {
                PT_TLS => {
                    tls_phdr = Some((p_offset, p_filesz, p_memsz, p_align));
                }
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
                        let seg_bytes = bytes
                            .get(p_offset..p_offset + p_filesz)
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
                    _ => {}
                }
            }
        }

        // Allocate the static TLS slot for this module from PT_TLS.
        let tls = if let Some((p_offset, p_filesz, p_memsz, p_align)) = tls_phdr {
            if p_filesz as u64 > p_memsz {
                bail!("PT_TLS p_filesz ({p_filesz}) exceeds p_memsz ({p_memsz})");
            }
            let init_image = if p_filesz > 0 {
                bytes
                    .get(p_offset..p_offset + p_filesz)
                    .ok_or_else(|| anyhow::anyhow!("PT_TLS out of bounds"))?
                    .to_vec()
            } else {
                Vec::new()
            };
            let align = p_align.max(1).next_power_of_two();
            let (module_id, tp_offset) = tls_alloc.allocate(p_memsz, align);
            Some(Elf64TlsSegment {
                module_id,
                tp_offset,
                memsz: p_memsz,
                align,
                init_image,
            })
        } else {
            None
        };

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
            let sym = read_dynsym(mem, symtab, strtab, syment, strsz, sym_idx)?;

            if sym.shndx == SHN_UNDEF || sym.value == 0 {
                if let Some(&ext_va) = global_exports.get(&sym.name) {
                    return Ok(ext_va);
                }
                let slot = mem.allocate_hle_slot(&sym.name)?;
                imports.insert(slot, sym.name);
                Ok(slot)
            } else {
                let addr = base_va.wrapping_add(sym.value);
                // STT_TLS st_value is an offset into the TLS block, not a VA.
                if !sym.name.is_empty() && sym.sym_type != STT_TLS {
                    exports.insert(sym.name, addr);
                }
                Ok(addr)
            }
        };

        // TLS symbols carry an offset within the module's TLS block, not a VA.
        let tls_sym_offset = |sym_idx: usize, mem: &GuestMemory| -> Result<(String, u64)> {
            let (Some(symtab), Some(strtab)) = (symtab_va, strtab_va) else {
                bail!("TLS relocation references symbol {sym_idx} but lacks .dynsym/.dynstr");
            };
            let sym = read_dynsym(mem, symtab, strtab, syment, strsz, sym_idx)?;
            if sym.shndx == SHN_UNDEF {
                bail!("TLS relocation references undefined symbol '{}'", sym.name);
            }
            Ok((sym.name, sym.value))
        };
        let mut tlsdesc_resolver: Option<u64> = None;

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
                    R_AARCH64_TLS_DTPMOD64 => {
                        let seg = tls.as_ref().ok_or_else(|| {
                            anyhow::anyhow!("{r_type} relocation requires a PT_TLS segment")
                        })?;
                        mem.write_u64(target_va, seg.module_id)?;
                        reloc_count += 1;
                    }
                    R_AARCH64_TLS_DTPREL64 => {
                        if tls.is_none() {
                            bail!("{r_type} relocation requires a PT_TLS segment");
                        }
                        let (_name, sym_off) = tls_sym_offset(r_sym, mem)?;
                        let val = (sym_off as i64).wrapping_add(r_addend) as u64;
                        mem.write_u64(target_va, val)?;
                        reloc_count += 1;
                    }
                    R_AARCH64_TLS_TPREL64 => {
                        let seg = tls.as_ref().ok_or_else(|| {
                            anyhow::anyhow!("{r_type} relocation requires a PT_TLS segment")
                        })?;
                        let (_name, sym_off) = tls_sym_offset(r_sym, mem)?;
                        let val = seg
                            .tp_offset
                            .wrapping_add(sym_off as i64)
                            .wrapping_add(r_addend) as u64;
                        mem.write_u64(target_va, val)?;
                        reloc_count += 1;
                    }
                    R_AARCH64_TLSDESC => {
                        let seg = tls.as_ref().ok_or_else(|| {
                            anyhow::anyhow!("{r_type} relocation requires a PT_TLS segment")
                        })?;
                        let (_name, sym_off) = tls_sym_offset(r_sym, mem)?;
                        let resolver_va = write_tlsdesc_resolver(mem, &mut tlsdesc_resolver)?;
                        let arg = seg
                            .tp_offset
                            .wrapping_add(sym_off as i64)
                            .wrapping_add(r_addend) as u64;
                        mem.write_u64(target_va, resolver_va)?;
                        mem.write_u64(target_va + 8, arg)?;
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
                    let mut info = [0u8; 1];
                    if mem.read_bytes(entry + 4, &mut info).is_err() {
                        break;
                    }
                    let mut sh = [0u8; 2];
                    if mem.read_bytes(entry + 6, &mut sh).is_err() {
                        break;
                    }
                    let st_shndx = u16::from_le_bytes(sh);
                    let Ok(st_value) = mem.read_u64(entry + 8) else { break };
                    if st_shndx != SHN_UNDEF && st_value != 0 && (info[0] & 0xF) != STT_TLS {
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
            tls,
        })
    }
}

struct DynSym {
    name: String,
    shndx: u16,
    value: u64,
    sym_type: u8,
}

fn read_dynsym(
    mem: &GuestMemory,
    symtab: u64,
    strtab: u64,
    syment: usize,
    strsz: usize,
    sym_idx: usize,
) -> Result<DynSym> {
    let entry = symtab + (sym_idx * syment) as u64;
    let st_name = mem.read_u32(entry)?;
    let mut info = [0u8; 1];
    mem.read_bytes(entry + 4, &mut info)?;
    let mut sh = [0u8; 2];
    mem.read_bytes(entry + 6, &mut sh)?;
    let st_value = mem.read_u64(entry + 8)?;
    let name = mem.read_cstr(strtab + st_name as u64, strsz.max(256))?;
    Ok(DynSym {
        name,
        shndx: u16::from_le_bytes(sh),
        value: st_value,
        sym_type: info[0] & 0xF,
    })
}

/// Emit the AArch64 TLSDESC resolver stub:
/// `mrs x1, tpidr_el0; ldr x0, [x0, #8]; add x0, x0, x1; ret`.
/// The descriptor's second word holds the static TP-relative offset.
fn write_tlsdesc_resolver(mem: &mut GuestMemory, cached: &mut Option<u64>) -> Result<u64> {
    if let Some(va) = *cached {
        return Ok(va);
    }
    let va = mem.mmap(0, PAGE_SIZE, PROT_READ | PROT_EXEC)?;
    let insns = [0xD53B_D041u32, 0xF940_0400, 0x8B01_0000, 0xD65F_03C0];
    let mut code = Vec::with_capacity(insns.len() * 4);
    for insn in insns {
        code.extend_from_slice(&insn.to_le_bytes());
    }
    mem.write_bytes(va, &code)?;
    *cached = Some(va);
    Ok(va)
}

fn read_i64_from_mem(mem: &GuestMemory, va: u64) -> Result<i64> {
    Ok(mem.read_u64(va)? as i64)
}
