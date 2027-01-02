// SPDX-License-Identifier: GPL-3.0-or-later
//! Foundational clean-room AArch64 support: an ELF64 little-endian parser
//! for AArch64 shared objects (program headers, dynamic table, symbol
//! tables, RELA relocations, PLT jump slots, virtual-address mapping), a
//! minimal AArch64 decoder, and a tiny interpreter for pure arithmetic and
//! branch functions over linear memory.
//!
//! This module is safe Rust with no dependencies and never executes guest
//! code natively: every byte is read from an in-memory slice. See
//! `notes/m81-arm64.md` for the API overview and the planned VM/JNI
//! integration.

// ---------------------------------------------------------------------------
// ELF constants
// ---------------------------------------------------------------------------

pub const ELF_MAGIC: [u8; 4] = [0x7f, b'E', b'L', b'F'];
pub const ELFCLASS64: u8 = 2;
pub const ELFDATA2LSB: u8 = 1;
pub const EV_CURRENT: u32 = 1;
pub const EM_AARCH64: u16 = 183;
pub const ET_EXEC: u16 = 2;
pub const ET_DYN: u16 = 3;

pub const PT_LOAD: u32 = 1;
pub const PT_DYNAMIC: u32 = 2;
pub const PF_X: u32 = 1;
pub const PF_W: u32 = 2;
pub const PF_R: u32 = 4;

pub const SHT_SYMTAB: u32 = 2;
pub const SHT_STRTAB: u32 = 3;
pub const SHT_NOBITS: u32 = 8;
pub const SHT_DYNSYM: u32 = 11;

pub const DT_NULL: i64 = 0;
pub const DT_NEEDED: i64 = 1;
pub const DT_PLTRELSZ: i64 = 2;
pub const DT_PLTGOT: i64 = 3;
pub const DT_HASH: i64 = 4;
pub const DT_STRTAB: i64 = 5;
pub const DT_SYMTAB: i64 = 6;
pub const DT_RELA: i64 = 7;
pub const DT_RELASZ: i64 = 8;
pub const DT_RELAENT: i64 = 9;
pub const DT_STRSZ: i64 = 10;
pub const DT_SYMENT: i64 = 11;
pub const DT_INIT: i64 = 12;
pub const DT_FINI: i64 = 13;
pub const DT_SONAME: i64 = 14;
pub const DT_PLTREL: i64 = 20;
pub const DT_JMPREL: i64 = 23;
pub const DT_GNU_HASH: i64 = 0x6fff_fef5;

pub const R_AARCH64_NONE: u32 = 0;
pub const R_AARCH64_ABS64: u32 = 257;
pub const R_AARCH64_GLOB_DAT: u32 = 1025;
pub const R_AARCH64_JUMP_SLOT: u32 = 1026;
pub const R_AARCH64_RELATIVE: u32 = 1027;
pub const R_AARCH64_IRELATIVE: u32 = 1032;

pub const ELF64_HEADER_SIZE: usize = 64;
pub const ELF64_PHDR_SIZE: usize = 56;
pub const ELF64_SHDR_SIZE: usize = 64;
pub const ELF64_SYM_SIZE: usize = 24;
pub const ELF64_RELA_SIZE: usize = 24;
pub const ELF64_DYN_SIZE: usize = 16;

/// Page size used to align loaded image spans (4 KiB, AArch64 default).
pub const PAGE_SIZE: u64 = 0x1000;

// ---------------------------------------------------------------------------
// Little-endian byte readers
// ---------------------------------------------------------------------------

fn read_slice<'a>(bytes: &'a [u8], off: usize, len: usize, what: &str) -> Result<&'a [u8], String> {
    let end = off
        .checked_add(len)
        .ok_or_else(|| format!("{what}: range overflow at offset {off}"))?;
    bytes
        .get(off..end)
        .ok_or_else(|| format!("{what}: truncated at offset {off} (need {len} bytes, {} available)", bytes.len()))
}

fn u16_at(bytes: &[u8], off: usize) -> Result<u16, String> {
    let b = read_slice(bytes, off, 2, "u16")?;
    Ok(u16::from_le_bytes([b[0], b[1]]))
}

fn u32_at(bytes: &[u8], off: usize) -> Result<u32, String> {
    let b = read_slice(bytes, off, 4, "u32")?;
    Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn u64_at(bytes: &[u8], off: usize) -> Result<u64, String> {
    let b = read_slice(bytes, off, 8, "u64")?;
    Ok(u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))
}

fn i64_at(bytes: &[u8], off: usize) -> Result<i64, String> {
    Ok(u64_at(bytes, off)? as i64)
}

fn file_slice<'a>(bytes: &'a [u8], offset: u64, size: u64, what: &str) -> Result<&'a [u8], String> {
    let start = usize::try_from(offset).map_err(|_| format!("{what}: offset {offset} out of range"))?;
    let len = usize::try_from(size).map_err(|_| format!("{what}: size {size} out of range"))?;
    read_slice(bytes, start, len, what)
}

fn read_cstr<'a>(strtab: &'a [u8], off: usize, what: &str) -> Result<&'a str, String> {
    if off >= strtab.len() {
        return Err(format!(
            "{what}: string offset {off} out of range (string table size {})",
            strtab.len()
        ));
    }
    let rest = &strtab[off..];
    let len = rest
        .iter()
        .position(|&b| b == 0)
        .ok_or_else(|| format!("{what}: string at offset {off} is not NUL-terminated"))?;
    std::str::from_utf8(&rest[..len])
        .map_err(|_| format!("{what}: string at offset {off} is not valid UTF-8"))
}

// ---------------------------------------------------------------------------
// ELF64 header, program headers, dynamic table
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Elf64Header {
    pub e_type: u16,
    pub e_machine: u16,
    pub e_entry: u64,
    pub e_phoff: u64,
    pub e_shoff: u64,
    pub e_flags: u32,
    pub e_ehsize: u16,
    pub e_phentsize: u16,
    pub e_phnum: u16,
    pub e_shentsize: u16,
    pub e_shnum: u16,
}

impl Elf64Header {
    /// Validate and decode the 64-byte ELF64 header. Only little-endian
    /// AArch64 executables and shared objects are accepted.
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() < ELF64_HEADER_SIZE {
            return Err(format!(
                "truncated ELF header: {} bytes (need {ELF64_HEADER_SIZE})",
                bytes.len()
            ));
        }
        if bytes[0..4] != ELF_MAGIC {
            return Err("not an ELF file".to_string());
        }
        if bytes[4] != ELFCLASS64 {
            return Err(format!("unsupported ELF class: {} (expected ELF64)", bytes[4]));
        }
        if bytes[5] != ELFDATA2LSB {
            return Err(format!(
                "unsupported ELF data encoding: {} (expected little-endian)",
                bytes[5]
            ));
        }
        if bytes[6] != 1 {
            return Err(format!("unsupported ELF identification version: {}", bytes[6]));
        }
        let e_type = u16_at(bytes, 16)?;
        if e_type != ET_EXEC && e_type != ET_DYN {
            return Err(format!(
                "unsupported ELF type: {e_type} (expected ET_EXEC or ET_DYN)"
            ));
        }
        let e_machine = u16_at(bytes, 18)?;
        if e_machine != EM_AARCH64 {
            return Err(format!(
                "unsupported ELF machine: {e_machine} (expected AArch64/EM_AARCH64={EM_AARCH64})"
            ));
        }
        let version = u32_at(bytes, 20)?;
        if version != EV_CURRENT {
            return Err(format!("unsupported ELF version: {version}"));
        }
        let e_ehsize = u16_at(bytes, 52)?;
        if e_ehsize as usize != ELF64_HEADER_SIZE {
            return Err(format!("invalid ELF header size: {e_ehsize}"));
        }
        let header = Elf64Header {
            e_type,
            e_machine,
            e_entry: u64_at(bytes, 24)?,
            e_phoff: u64_at(bytes, 32)?,
            e_shoff: u64_at(bytes, 40)?,
            e_flags: u32_at(bytes, 48)?,
            e_ehsize,
            e_phentsize: u16_at(bytes, 54)?,
            e_phnum: u16_at(bytes, 56)?,
            e_shentsize: u16_at(bytes, 58)?,
            e_shnum: u16_at(bytes, 60)?,
        };
        Ok(header)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProgramHeader {
    pub p_type: u32,
    pub p_flags: u32,
    pub p_offset: u64,
    pub p_vaddr: u64,
    pub p_paddr: u64,
    pub p_filesz: u64,
    pub p_memsz: u64,
    pub p_align: u64,
}

fn parse_program_headers(bytes: &[u8], header: &Elf64Header) -> Result<Vec<ProgramHeader>, String> {
    if header.e_phnum == 0 {
        return Err("ELF has no program headers".to_string());
    }
    if header.e_phentsize as usize != ELF64_PHDR_SIZE {
        return Err(format!(
            "invalid program header entry size: {}",
            header.e_phentsize
        ));
    }
    let count = header.e_phnum as usize;
    let table = file_slice(
        bytes,
        header.e_phoff,
        (count as u64) * (ELF64_PHDR_SIZE as u64),
        "program header table",
    )?;
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let b = &table[i * ELF64_PHDR_SIZE..(i + 1) * ELF64_PHDR_SIZE];
        let ph = ProgramHeader {
            p_type: u32_at(b, 0)?,
            p_flags: u32_at(b, 4)?,
            p_offset: u64_at(b, 8)?,
            p_vaddr: u64_at(b, 16)?,
            p_paddr: u64_at(b, 24)?,
            p_filesz: u64_at(b, 32)?,
            p_memsz: u64_at(b, 40)?,
            p_align: u64_at(b, 48)?,
        };
        if ph.p_type == PT_LOAD {
            validate_load_segment(&ph, bytes.len(), i)?;
        }
        out.push(ph);
    }
    if !out.iter().any(|p| p.p_type == PT_LOAD) {
        return Err("ELF has no PT_LOAD segment".to_string());
    }
    Ok(out)
}

fn validate_load_segment(ph: &ProgramHeader, file_len: usize, index: usize) -> Result<(), String> {
    if ph.p_memsz < ph.p_filesz {
        return Err(format!(
            "segment {index}: p_memsz ({}) is smaller than p_filesz ({})",
            ph.p_memsz, ph.p_filesz
        ));
    }
    let file_end = ph
        .p_offset
        .checked_add(ph.p_filesz)
        .ok_or_else(|| format!("segment {index}: file range overflow"))?;
    if file_end > file_len as u64 {
        return Err(format!(
            "segment {index}: file range {}..{} exceeds file size {file_len}",
            ph.p_offset, file_end
        ));
    }
    ph.p_vaddr
        .checked_add(ph.p_memsz)
        .ok_or_else(|| format!("segment {index}: virtual address range overflow"))?;
    let align = ph.p_align;
    if align > 1 {
        if !align.is_power_of_two() {
            return Err(format!("segment {index}: p_align {align} is not a power of two"));
        }
        if ph.p_vaddr % align != ph.p_offset % align {
            return Err(format!(
                "segment {index}: p_vaddr 0x{:x} and p_offset 0x{:x} are not congruent modulo p_align 0x{align:x}",
                ph.p_vaddr, ph.p_offset
            ));
        }
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DynamicEntry {
    pub tag: i64,
    pub val: u64,
}

fn parse_dynamic(bytes: &[u8], program_headers: &[ProgramHeader]) -> Result<Vec<DynamicEntry>, String> {
    let mut out = Vec::new();
    for ph in program_headers.iter().filter(|p| p.p_type == PT_DYNAMIC) {
        if ph.p_filesz % ELF64_DYN_SIZE as u64 != 0 {
            return Err(format!(
                "dynamic segment: size {} is not a multiple of {ELF64_DYN_SIZE}",
                ph.p_filesz
            ));
        }
        let table = file_slice(bytes, ph.p_offset, ph.p_filesz, "dynamic segment")?;
        let mut terminated = false;
        for chunk in table.chunks_exact(ELF64_DYN_SIZE) {
            let tag = i64_at(chunk, 0)?;
            let val = u64_at(chunk, 8)?;
            if tag == DT_NULL {
                terminated = true;
                break;
            }
            out.push(DynamicEntry { tag, val });
        }
        if !terminated {
            return Err("dynamic table is not terminated by DT_NULL".to_string());
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Symbol tables and relocations
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Elf64Symbol {
    pub name: String,
    pub value: u64,
    pub size: u64,
    pub info: u8,
    pub other: u8,
    pub shndx: u16,
}

impl Elf64Symbol {
    /// ELF symbol binding (`STB_*`).
    pub fn bind(&self) -> u8 {
        self.info >> 4
    }

    /// ELF symbol type (`STT_*`).
    pub fn kind(&self) -> u8 {
        self.info & 0x0f
    }

    /// A symbol is defined when it is not `SHN_UNDEF`.
    pub fn is_defined(&self) -> bool {
        self.shndx != 0
    }

    pub fn is_function(&self) -> bool {
        self.kind() == 2
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Elf64Rela {
    /// Link-time virtual address of the relocated slot.
    pub offset: u64,
    /// ELF64 `R_AARCH64_*` relocation type.
    pub r_type: u32,
    /// Index into the dynamic symbol table.
    pub symbol: u32,
    pub addend: i64,
}

impl Elf64Rela {
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() < ELF64_RELA_SIZE {
            return Err("truncated RELA entry".to_string());
        }
        let r_info = u64_at(bytes, 8)?;
        Ok(Elf64Rela {
            offset: u64_at(bytes, 0)?,
            r_type: (r_info & 0xffff_ffff) as u32,
            symbol: (r_info >> 32) as u32,
            addend: i64_at(bytes, 16)?,
        })
    }
}

/// Decode a table of 24-byte `Elf64_Rela` records.
pub fn parse_rela_table(bytes: &[u8]) -> Result<Vec<Elf64Rela>, String> {
    if bytes.len() % ELF64_RELA_SIZE != 0 {
        return Err(format!(
            "RELA table size {} is not a multiple of {ELF64_RELA_SIZE}",
            bytes.len()
        ));
    }
    let mut out = Vec::with_capacity(bytes.len() / ELF64_RELA_SIZE);
    for chunk in bytes.chunks_exact(ELF64_RELA_SIZE) {
        out.push(Elf64Rela::from_bytes(chunk)?);
    }
    Ok(out)
}

fn decode_symbols(sym_bytes: &[u8], entsize: usize, strtab: &[u8]) -> Result<Vec<Elf64Symbol>, String> {
    let mut out = Vec::with_capacity(sym_bytes.len() / entsize);
    for (i, entry) in sym_bytes.chunks_exact(entsize).enumerate() {
        let st_name = u32_at(entry, 0)? as usize;
        let name = read_cstr(strtab, st_name, &format!("symbol {i} name"))?.to_string();
        out.push(Elf64Symbol {
            name,
            info: entry[4],
            other: entry[5],
            shndx: u16::from_le_bytes([entry[6], entry[7]]),
            value: u64_at(entry, 8)?,
            size: u64_at(entry, 16)?,
        });
    }
    Ok(out)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JumpSlot {
    /// Virtual address of the GOT slot (the relocation offset).
    pub got_vaddr: u64,
    /// Dynamic symbol index the slot resolves against.
    pub symbol_index: u32,
    pub addend: i64,
}

impl JumpSlot {
    pub fn symbol<'a>(&self, image: &'a Elf64Image<'_>) -> Option<&'a Elf64Symbol> {
        image.dynamic_symbols.get(self.symbol_index as usize)
    }
}

struct SectionHeader {
    sh_type: u32,
    sh_offset: u64,
    sh_size: u64,
    sh_link: u32,
    sh_entsize: u64,
}

fn parse_section_headers(bytes: &[u8], header: &Elf64Header) -> Result<Vec<SectionHeader>, String> {
    if header.e_shnum == 0 {
        return Ok(Vec::new());
    }
    if header.e_shoff == 0 {
        return Err("ELF declares sections but has no section header offset".to_string());
    }
    if header.e_shentsize as usize != ELF64_SHDR_SIZE {
        return Err(format!(
            "invalid section header entry size: {}",
            header.e_shentsize
        ));
    }
    let count = header.e_shnum as usize;
    let table = file_slice(
        bytes,
        header.e_shoff,
        (count as u64) * (ELF64_SHDR_SIZE as u64),
        "section header table",
    )?;
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let b = &table[i * ELF64_SHDR_SIZE..(i + 1) * ELF64_SHDR_SIZE];
        let sec = SectionHeader {
            sh_type: u32_at(b, 4)?,
            sh_offset: u64_at(b, 24)?,
            sh_size: u64_at(b, 32)?,
            sh_link: u32_at(b, 40)?,
            sh_entsize: u64_at(b, 56)?,
        };
        let align = u64_at(b, 48)?;
        if align > 1 && !align.is_power_of_two() {
            return Err(format!("section {i}: invalid alignment {align}"));
        }
        if sec.sh_type != SHT_NOBITS && sec.sh_size > 0 {
            file_slice(bytes, sec.sh_offset, sec.sh_size, &format!("section {i}"))?;
        }
        out.push(sec);
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Parsed ELF64 image
// ---------------------------------------------------------------------------

/// A validated little-endian ELF64 AArch64 image backed by its input bytes.
#[derive(Clone, Debug)]
pub struct Elf64Image<'a> {
    pub data: &'a [u8],
    pub header: Elf64Header,
    pub program_headers: Vec<ProgramHeader>,
    pub dynamic: Vec<DynamicEntry>,
    /// Symbols in `.dynsym` order; relocation `symbol` indices refer here.
    pub dynamic_symbols: Vec<Elf64Symbol>,
    /// Every symbol found in `.symtab` / `.dynsym` (dynamic symbols first
    /// when only the dynamic table exists).
    pub symbols: Vec<Elf64Symbol>,
    pub relocations: Vec<Elf64Rela>,
    pub jump_slots: Vec<JumpSlot>,
    /// `DT_NEEDED` library names.
    pub needed: Vec<String>,
}

impl<'a> Elf64Image<'a> {
    /// Parse and validate an ELF64 AArch64 executable or shared object.
    pub fn parse(data: &'a [u8]) -> Result<Self, String> {
        let header = Elf64Header::parse(data)?;
        let program_headers = parse_program_headers(data, &header)?;
        let dynamic = parse_dynamic(data, &program_headers)?;
        let sections = parse_section_headers(data, &header)?;
        let mut image = Elf64Image {
            data,
            header,
            program_headers,
            dynamic,
            dynamic_symbols: Vec::new(),
            symbols: Vec::new(),
            relocations: Vec::new(),
            jump_slots: Vec::new(),
            needed: Vec::new(),
        };
        image.parse_relocations()?;
        image.parse_symbols(&sections)?;
        image.parse_needed()?;
        Ok(image)
    }

    /// All `PT_LOAD` segments in program-header order.
    pub fn load_segments(&self) -> Vec<&ProgramHeader> {
        self.program_headers
            .iter()
            .filter(|p| p.p_type == PT_LOAD)
            .collect()
    }

    /// Value of the first dynamic entry with `tag`.
    pub fn dynamic_entry(&self, tag: i64) -> Option<u64> {
        self.dynamic.iter().find(|e| e.tag == tag).map(|e| e.val)
    }

    /// Translate a virtual address inside a `PT_LOAD` segment's file-backed
    /// range to an offset in `data`. Addresses in the zero-filled BSS tail
    /// return `None`.
    pub fn vaddr_to_offset(&self, vaddr: u64) -> Option<usize> {
        for seg in self.load_segments() {
            if vaddr >= seg.p_vaddr {
                let delta = vaddr - seg.p_vaddr;
                if delta < seg.p_filesz {
                    let off = usize::try_from(seg.p_offset.checked_add(delta)?).ok()?;
                    if off < self.data.len() {
                        return Some(off);
                    }
                }
            }
        }
        None
    }

    /// Map `[vaddr, vaddr + len)` to file bytes. The whole range must be
    /// backed by a single `PT_LOAD` segment's file data.
    pub fn vaddr_bytes(&self, vaddr: u64, len: u64) -> Option<&'a [u8]> {
        let end = vaddr.checked_add(len)?;
        for seg in self.load_segments() {
            let seg_end = seg.p_vaddr.checked_add(seg.p_filesz)?;
            if vaddr >= seg.p_vaddr && end <= seg_end {
                let start = usize::try_from(seg.p_offset.checked_add(vaddr - seg.p_vaddr)?).ok()?;
                let stop = start.checked_add(usize::try_from(len).ok()?)?;
                return self.data.get(start..stop);
            }
        }
        None
    }

    /// Name of the dynamic symbol at `index` (used by relocations).
    pub fn symbol_name(&self, index: u32) -> Option<&str> {
        self.dynamic_symbols
            .get(index as usize)
            .map(|s| s.name.as_str())
    }

    /// Find a defined symbol by name, preferring the dynamic table.
    pub fn find_symbol(&self, name: &str) -> Option<&Elf64Symbol> {
        self.dynamic_symbols
            .iter()
            .find(|s| s.name == name && s.is_defined())
            .or_else(|| self.symbols.iter().find(|s| s.name == name && s.is_defined()))
    }

    /// Link-time virtual address of a defined symbol.
    pub fn resolve_symbol(&self, name: &str) -> Option<u64> {
        self.find_symbol(name).map(|s| s.value)
    }

    fn parse_relocations(&mut self) -> Result<(), String> {
        if let Some(ent) = self.dynamic_entry(DT_RELAENT) {
            if ent != ELF64_RELA_SIZE as u64 {
                return Err(format!("unsupported DT_RELAENT: {ent}"));
            }
        }
        match (self.dynamic_entry(DT_RELA), self.dynamic_entry(DT_RELASZ)) {
            (Some(addr), Some(size)) => {
                let bytes = self
                    .vaddr_bytes(addr, size)
                    .ok_or_else(|| format!("DT_RELA table at 0x{addr:x}+{size} out of range"))?;
                self.relocations.extend(parse_rela_table(bytes)?);
            }
            (None, None) => {}
            _ => return Err("incomplete DT_RELA/DT_RELASZ pair".to_string()),
        }
        if let Some(pltrel) = self.dynamic_entry(DT_PLTREL) {
            if pltrel != DT_RELA as u64 {
                return Err(format!(
                    "unsupported DT_PLTREL: {pltrel} (expected DT_RELA=7)"
                ));
            }
        }
        match (self.dynamic_entry(DT_JMPREL), self.dynamic_entry(DT_PLTRELSZ)) {
            (Some(addr), Some(size)) => {
                let bytes = self
                    .vaddr_bytes(addr, size)
                    .ok_or_else(|| format!("DT_JMPREL table at 0x{addr:x}+{size} out of range"))?;
                let entries = parse_rela_table(bytes)?;
                for rela in &entries {
                    match rela.r_type {
                        R_AARCH64_JUMP_SLOT => self.jump_slots.push(JumpSlot {
                            got_vaddr: rela.offset,
                            symbol_index: rela.symbol,
                            addend: rela.addend,
                        }),
                        R_AARCH64_IRELATIVE => {}
                        other => {
                            return Err(format!(
                                "unsupported PLT relocation type {other} at 0x{:x}",
                                rela.offset
                            ))
                        }
                    }
                }
                self.relocations.extend(entries);
            }
            (None, None) => {}
            _ => return Err("incomplete DT_JMPREL/DT_PLTRELSZ pair".to_string()),
        }
        Ok(())
    }

    fn parse_symbols(&mut self, sections: &[SectionHeader]) -> Result<(), String> {
        let mut dynsym_from_section = false;
        for (i, sec) in sections.iter().enumerate() {
            if sec.sh_type != SHT_SYMTAB && sec.sh_type != SHT_DYNSYM {
                continue;
            }
            let what = format!("symbol section {i}");
            let sym_bytes = file_slice(self.data, sec.sh_offset, sec.sh_size, &what)?;
            let link = sec.sh_link as usize;
            let strsec = sections
                .get(link)
                .ok_or_else(|| format!("{what}: invalid string table link {link}"))?;
            if strsec.sh_type != SHT_STRTAB {
                return Err(format!(
                    "{what}: linked section {link} is not a string table"
                ));
            }
            let strtab = file_slice(
                self.data,
                strsec.sh_offset,
                strsec.sh_size,
                &format!("string table section {link}"),
            )?;
            let entsize = if sec.sh_entsize == 0 {
                ELF64_SYM_SIZE
            } else {
                usize::try_from(sec.sh_entsize)
                    .map_err(|_| format!("{what}: invalid entry size {}", sec.sh_entsize))?
            };
            if entsize < ELF64_SYM_SIZE {
                return Err(format!("{what}: invalid entry size {entsize}"));
            }
            if sym_bytes.len() % entsize != 0 {
                return Err(format!(
                    "{what}: size {} is not a multiple of entry size {entsize}",
                    sym_bytes.len()
                ));
            }
            let syms = decode_symbols(sym_bytes, entsize, strtab)?;
            if sec.sh_type == SHT_DYNSYM && !dynsym_from_section {
                self.dynamic_symbols = syms.clone();
                dynsym_from_section = true;
            }
            self.symbols.extend(syms);
        }
        if self.dynamic_symbols.is_empty() {
            self.parse_dynamic_symbols()?;
            let dyn_syms = self.dynamic_symbols.clone();
            self.symbols.extend(dyn_syms);
        }
        Ok(())
    }

    fn parse_dynamic_symbols(&mut self) -> Result<(), String> {
        let symtab = match self.dynamic_entry(DT_SYMTAB) {
            Some(v) => v,
            None => return Ok(()),
        };
        let strtab_addr = self
            .dynamic_entry(DT_STRTAB)
            .ok_or_else(|| "dynamic symbol table present without DT_STRTAB".to_string())?;
        let syment = self.dynamic_entry(DT_SYMENT).unwrap_or(ELF64_SYM_SIZE as u64);
        if syment != ELF64_SYM_SIZE as u64 {
            return Err(format!("unsupported DT_SYMENT: {syment}"));
        }
        let strsz = self
            .dynamic_entry(DT_STRSZ)
            .ok_or_else(|| "dynamic string table present without DT_STRSZ".to_string())?;
        let strtab = self
            .vaddr_bytes(strtab_addr, strsz)
            .ok_or_else(|| format!("DT_STRTAB at 0x{strtab_addr:x}+{strsz} out of range"))?;
        let count = if let Some(hash_addr) = self.dynamic_entry(DT_HASH) {
            let hash = self
                .vaddr_bytes(hash_addr, 8)
                .ok_or_else(|| format!("DT_HASH at 0x{hash_addr:x} out of range"))?;
            u32_at(hash, 4)? as usize
        } else {
            let max_symbol = self.relocations.iter().map(|r| r.symbol).max().unwrap_or(0);
            if max_symbol > 0 {
                max_symbol as usize + 1
            } else if strtab_addr > symtab && (strtab_addr - symtab) % ELF64_SYM_SIZE as u64 == 0 {
                ((strtab_addr - symtab) / ELF64_SYM_SIZE as u64) as usize
            } else {
                0
            }
        };
        let sym_size = (count as u64)
            .checked_mul(ELF64_SYM_SIZE as u64)
            .ok_or_else(|| "dynamic symbol table size overflow".to_string())?;
        let sym_bytes = self
            .vaddr_bytes(symtab, sym_size)
            .ok_or_else(|| format!("DT_SYMTAB at 0x{symtab:x}+{sym_size} out of range"))?;
        self.dynamic_symbols = decode_symbols(sym_bytes, ELF64_SYM_SIZE, strtab)?;
        Ok(())
    }

    fn parse_needed(&mut self) -> Result<(), String> {
        let offsets: Vec<u64> = self
            .dynamic
            .iter()
            .filter(|e| e.tag == DT_NEEDED)
            .map(|e| e.val)
            .collect();
        if offsets.is_empty() {
            return Ok(());
        }
        let addr = self
            .dynamic_entry(DT_STRTAB)
            .ok_or_else(|| "DT_NEEDED present without DT_STRTAB".to_string())?;
        let size = self
            .dynamic_entry(DT_STRSZ)
            .ok_or_else(|| "DT_NEEDED present without DT_STRSZ".to_string())?;
        let strtab = self
            .vaddr_bytes(addr, size)
            .ok_or_else(|| format!("DT_STRTAB at 0x{addr:x}+{size} out of range"))?;
        for off in offsets {
            let off = usize::try_from(off)
                .map_err(|_| format!("DT_NEEDED name offset {off} out of range"))?;
            let name = read_cstr(strtab, off, "DT_NEEDED name")?;
            self.needed.push(name.to_string());
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Address helpers, linear memory, image mapping and relocation application
// ---------------------------------------------------------------------------

/// Round `value` down to a multiple of `align` (must be a power of two).
pub fn align_down(value: u64, align: u64) -> Option<u64> {
    if align == 0 || !align.is_power_of_two() {
        return None;
    }
    Some(value & !(align - 1))
}

/// Round `value` up to a multiple of `align` (must be a power of two).
pub fn align_up(value: u64, align: u64) -> Option<u64> {
    let down = align_down(value, align)?;
    if down == value {
        Some(value)
    } else {
        down.checked_add(align)
    }
}

/// Largest span `map_image` will allocate for a loaded image (1 GiB).
pub const MAX_IMAGE_SPAN: u64 = 1 << 30;

/// A flat little-endian address space addressed by virtual addresses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinearMemory {
    base: u64,
    bytes: Vec<u8>,
}

impl LinearMemory {
    pub fn new(base: u64, size: usize) -> Self {
        LinearMemory {
            base,
            bytes: vec![0u8; size],
        }
    }

    pub fn from_bytes(base: u64, bytes: Vec<u8>) -> Self {
        LinearMemory { base, bytes }
    }

    pub fn base(&self) -> u64 {
        self.base
    }

    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    /// One past the highest addressable byte.
    pub fn end(&self) -> u64 {
        self.base.saturating_add(self.bytes.len() as u64)
    }

    fn range(&self, vaddr: u64, len: usize) -> Result<usize, String> {
        let off = vaddr
            .checked_sub(self.base)
            .ok_or_else(|| format!("address 0x{vaddr:x} below memory base 0x{:x}", self.base))?;
        let end = (off as u64)
            .checked_add(len as u64)
            .ok_or_else(|| format!("memory access overflow at 0x{vaddr:x}"))?;
        if end > self.bytes.len() as u64 {
            return Err(format!(
                "out-of-bounds memory access at 0x{vaddr:x}+{len} (base 0x{:x}, size {})",
                self.base,
                self.bytes.len()
            ));
        }
        Ok(off as usize)
    }

    pub fn read_bytes(&self, vaddr: u64, len: usize) -> Result<&[u8], String> {
        let off = self.range(vaddr, len)?;
        Ok(&self.bytes[off..off + len])
    }

    pub fn write_bytes(&mut self, vaddr: u64, src: &[u8]) -> Result<(), String> {
        let off = self.range(vaddr, src.len())?;
        self.bytes[off..off + src.len()].copy_from_slice(src);
        Ok(())
    }

    /// Read a little-endian value of `size` bytes (1, 2, 4 or 8).
    pub fn read_uint(&self, vaddr: u64, size: usize) -> Result<u64, String> {
        let bytes = self.read_bytes(vaddr, size)?;
        let mut value = 0u64;
        for (i, b) in bytes.iter().enumerate() {
            value |= (*b as u64) << (8 * i);
        }
        Ok(value)
    }

    /// Write the low `size` bytes of `value` (1, 2, 4 or 8) little-endian.
    pub fn write_uint(&mut self, vaddr: u64, size: usize, value: u64) -> Result<(), String> {
        let bytes = value.to_le_bytes();
        self.write_bytes(vaddr, &bytes[..size])
    }

    pub fn read_u8(&self, vaddr: u64) -> Result<u8, String> {
        Ok(self.read_uint(vaddr, 1)? as u8)
    }

    pub fn read_u16(&self, vaddr: u64) -> Result<u16, String> {
        Ok(self.read_uint(vaddr, 2)? as u16)
    }

    pub fn read_u32(&self, vaddr: u64) -> Result<u32, String> {
        Ok(self.read_uint(vaddr, 4)? as u32)
    }

    pub fn read_u64(&self, vaddr: u64) -> Result<u64, String> {
        self.read_uint(vaddr, 8)
    }

    pub fn write_u8(&mut self, vaddr: u64, value: u8) -> Result<(), String> {
        self.write_uint(vaddr, 1, value as u64)
    }

    pub fn write_u16(&mut self, vaddr: u64, value: u16) -> Result<(), String> {
        self.write_uint(vaddr, 2, value as u64)
    }

    pub fn write_u32(&mut self, vaddr: u64, value: u32) -> Result<(), String> {
        self.write_uint(vaddr, 4, value as u64)
    }

    pub fn write_u64(&mut self, vaddr: u64, value: u64) -> Result<(), String> {
        self.write_uint(vaddr, 8, value)
    }
}

/// Map every `PT_LOAD` segment of `image` into a fresh zeroed [`LinearMemory`]
/// at `vaddr + bias`, page-aligning the span. Returns the memory and the
/// biased entry point.
pub fn map_image(image: &Elf64Image<'_>, bias: u64) -> Result<(LinearMemory, u64), String> {
    let segments = image.load_segments();
    if segments.is_empty() {
        return Err("ELF image has no loadable segments".to_string());
    }
    let mut min = u64::MAX;
    let mut max = 0u64;
    for seg in &segments {
        let start = seg
            .p_vaddr
            .checked_add(bias)
            .ok_or_else(|| "segment virtual address overflow with bias".to_string())?;
        let end = start
            .checked_add(seg.p_memsz)
            .ok_or_else(|| "segment virtual address overflow".to_string())?;
        min = min.min(start);
        max = max.max(end);
    }
    if min >= max {
        return Err("ELF image has no loadable content".to_string());
    }
    let base = align_down(min, PAGE_SIZE).ok_or_else(|| "invalid page alignment".to_string())?;
    let end = align_up(max, PAGE_SIZE).ok_or_else(|| "image span overflow".to_string())?;
    let span = end - base;
    if span > MAX_IMAGE_SPAN {
        return Err(format!(
            "ELF image span {span} bytes exceeds the {MAX_IMAGE_SPAN}-byte limit"
        ));
    }
    let mut memory = LinearMemory::new(base, span as usize);
    for seg in &segments {
        if seg.p_filesz > 0 {
            let src = file_slice(image.data, seg.p_offset, seg.p_filesz, "PT_LOAD segment")?;
            let dst = seg
                .p_vaddr
                .checked_add(bias)
                .ok_or_else(|| "segment virtual address overflow".to_string())?;
            memory.write_bytes(dst, src)?;
        }
    }
    let entry = image
        .header
        .e_entry
        .checked_add(bias)
        .ok_or_else(|| "entry address overflow with bias".to_string())?;
    Ok((memory, entry))
}

/// Apply the image's RELA relocations to `memory` loaded at `bias`.
///
/// Supported types: `R_AARCH64_NONE`, `R_AARCH64_RELATIVE`, `R_AARCH64_ABS64`,
/// `R_AARCH64_GLOB_DAT` and `R_AARCH64_JUMP_SLOT`. Symbols defined by the
/// image resolve to `value + bias`; undefined symbols are passed to
/// `resolver` (already-biased addresses are expected back).
pub fn apply_relocations(
    memory: &mut LinearMemory,
    image: &Elf64Image<'_>,
    bias: u64,
    resolver: &mut dyn FnMut(&str) -> Option<u64>,
) -> Result<(), String> {
    for rela in &image.relocations {
        let target = rela
            .offset
            .checked_add(bias)
            .ok_or_else(|| format!("relocation target 0x{:x} overflows with bias", rela.offset))?;
        match rela.r_type {
            R_AARCH64_NONE => {}
            R_AARCH64_RELATIVE => {
                let value = bias.wrapping_add(rela.addend as u64);
                memory.write_u64(target, value)?;
            }
            R_AARCH64_ABS64 | R_AARCH64_GLOB_DAT | R_AARCH64_JUMP_SLOT => {
                let name = image.symbol_name(rela.symbol).ok_or_else(|| {
                    format!(
                        "relocation at 0x{target:x} references invalid symbol index {}",
                        rela.symbol
                    )
                })?;
                let addr = match image.resolve_symbol(name) {
                    Some(value) => value.wrapping_add(bias),
                    None => resolver(name)
                        .ok_or_else(|| format!("unresolved symbol: {name}"))?,
                };
                memory.write_u64(target, addr.wrapping_add(rela.addend as u64))?;
            }
            other => {
                return Err(format!(
                    "unsupported relocation type {other} at 0x{target:x}"
                ))
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// AArch64 decoder
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shift {
    Lsl,
    Lsr,
    Asr,
    Ror,
}

/// Logical operation kind for the logical (immediate / shifted register)
/// group. `opc` values 0, 1, 2 map to `And`, `Orr`, `Eor`; `opc` 3 is the
/// flag-setting `ANDS` form, represented by `set_flags: true` with `And`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogicalOp {
    And,
    Orr,
    Eor,
}

/// Addressing mode for pre/post-indexed, unscaled and offset load/store
/// forms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddrMode {
    /// `[rn, #imm]` — add the offset with no writeback (also `LDUR`/`STUR`,
    /// `LDNP`/`STNP` and the signed-offset `LDP`/`STP` form).
    Offset,
    /// `[rn, #imm]!` — add the offset and write the sum back to `rn`.
    Pre,
    /// `[rn], #imm` — access at `rn`, then write `rn + imm` back to `rn`.
    Post,
}

/// `CSEL` / `CSINC` / `CSINV` / `CSNEG` variant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CondSelectOp {
    Csel,
    Csinc,
    Csinv,
    Csneg,
}

/// `SBFM` / `UBFM` / `BFM` bitfield variant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BitfieldOp {
    Sbfm,
    Ubfm,
    Bfm,
}

/// Decoded AArch64 instruction subset. Branch offsets are signed byte offsets
/// relative to the instruction's own address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DecodedInsn {
    Movz {
        rd: u8,
        imm: u16,
        shift: u8,
        wide: bool,
    },
    Movn {
        rd: u8,
        imm: u16,
        shift: u8,
        wide: bool,
    },
    Movk {
        rd: u8,
        imm: u16,
        shift: u8,
        wide: bool,
    },
    AddSubImm {
        rd: u8,
        rn: u8,
        imm12: u16,
        shift12: bool,
        sub: bool,
        set_flags: bool,
        wide: bool,
    },
    AddSubReg {
        rd: u8,
        rn: u8,
        rm: u8,
        shift: Shift,
        amount: u8,
        sub: bool,
        set_flags: bool,
        wide: bool,
    },
    /// `AND`/`ORR`/`EOR`/`ANDS` (immediate) with the decoded bitmask
    /// immediate. `set_flags` is `true` for `ANDS` (and the `TST` alias).
    LogicalImm {
        rd: u8,
        rn: u8,
        imm: u64,
        op: LogicalOp,
        set_flags: bool,
        wide: bool,
    },
    /// `AND`/`ORR`/`EOR`/`ANDS` (shifted register). `invert` is the `N` bit
    /// selecting `BIC`/`ORN`/`EON`/`BICS`.
    LogicalReg {
        rd: u8,
        rn: u8,
        rm: u8,
        shift: Shift,
        amount: u8,
        op: LogicalOp,
        invert: bool,
        set_flags: bool,
        wide: bool,
    },
    /// `MADD`/`MSUB` (and the `MUL`/`MNEG` aliases with `ra = 31`):
    /// `rd = ra +/- rn * rm`.
    MulAcc {
        rd: u8,
        rn: u8,
        rm: u8,
        ra: u8,
        sub: bool,
        wide: bool,
    },
    /// `SMADDL`/`UMADDL`/`SMSUBL`/`UMSUBL`: 64-bit `ra +/- rn * rm` of
    /// 32-bit operands.
    MulLong {
        rd: u8,
        rn: u8,
        rm: u8,
        ra: u8,
        sub: bool,
        signed: bool,
    },
    /// `SMULH`/`UMULH`: high 64 bits of a 64x64 product.
    MulHigh {
        rd: u8,
        rn: u8,
        rm: u8,
        signed: bool,
    },
    /// `UDIV`/`SDIV` (division by zero yields zero).
    Divide {
        rd: u8,
        rn: u8,
        rm: u8,
        signed: bool,
        wide: bool,
    },
    /// `LSLV`/`LSRV`/`ASRV`/`RORV` (register-controlled shift).
    ShiftVar {
        rd: u8,
        rn: u8,
        rm: u8,
        shift: Shift,
        wide: bool,
    },
    /// `CSEL`/`CSINC`/`CSINV`/`CSNEG` (and the `CSET`/`CINC`/... aliases).
    CondSelect {
        rd: u8,
        rn: u8,
        rm: u8,
        cond: u8,
        op: CondSelectOp,
        wide: bool,
    },
    /// `SBFM`/`UBFM`/`BFM`: unsigned/signed bitfield move and insert
    /// (covers `LSL`/`LSR`/`ASR` immediate, `UBFX`/`SBFX`/`UBFIZ`/`SBFIZ`,
    /// `BFI`/`BFXIL`).
    Bitfield {
        rd: u8,
        rn: u8,
        immr: u8,
        imms: u8,
        op: BitfieldOp,
        wide: bool,
    },
    /// `EXTR` (and the `ROR` immediate alias when `rn == rm`).
    Extract {
        rd: u8,
        rn: u8,
        rm: u8,
        lsb: u8,
        wide: bool,
    },
    /// `LDR`/`STR` with pre/post-index writeback or the unscaled signed
    /// 9-bit immediate (`LDUR`/`STUR`).
    LoadStoreIndexed {
        rt: u8,
        rn: u8,
        imm: i32,
        /// log2 of the access width: 0=byte, 1=halfword, 2=word, 3=doubleword.
        size: u8,
        load: bool,
        mode: AddrMode,
    },
    /// `LDR`/`STR` (register offset): `[rn, rm, extend #shift]`.
    LoadStoreReg {
        rt: u8,
        rn: u8,
        rm: u8,
        size: u8,
        load: bool,
        /// `option` field: 010=UXTW, 011=LSL, 110=SXTW, 111=SXTX.
        option: u8,
        /// `S` bit: scale the extended index register by the access size.
        scaled: bool,
    },
    /// `LDP`/`STP` (and `LDNP`/`STNP`): two consecutive squares of `1 <<
    /// size` bytes.
    LoadStorePair {
        rt: u8,
        rt2: u8,
        rn: u8,
        imm: i64,
        /// 2=32-bit words, 3=64-bit doublewords.
        size: u8,
        load: bool,
        mode: AddrMode,
    },
    /// `ADR` (pc-relative) / `ADRP` (page-relative). `imm` is the signed
    /// 21-bit immediate as encoded (not yet scaled by 12 for `ADRP`).
    Adr {
        rd: u8,
        imm: i64,
        page: bool,
    },
    /// `TBZ` / `TBNZ`: branch on one register bit.
    TestBranch {
        nonzero: bool,
        bit: u8,
        rt: u8,
        offset: i64,
    },
    /// `LDR`/`STR` (unsigned immediate): `[rn, #offset]`.
    LoadStore {
        rt: u8,
        rn: u8,
        offset: u32,
        /// log2 of the access width: 0=byte, 1=halfword, 2=word, 3=doubleword.
        size: u8,
        load: bool,
    },
    /// `B` / `BL`.
    Branch {
        link: bool,
        offset: i64,
    },
    /// `BR` / `BLR` / `RET`.
    BranchReg {
        link: bool,
        ret: bool,
        rn: u8,
    },
    /// `B.<cond>`.
    CondBranch {
        cond: u8,
        offset: i64,
    },
    /// `CBZ` / `CBNZ`.
    CompareBranch {
        nonzero: bool,
        wide: bool,
        rt: u8,
        offset: i64,
    },
    Nop,
    Unsupported(u32),
}

fn sign_extend(value: u32, bits: u32) -> i64 {
    let shift = 64 - bits;
    (((value as u64) << shift) as i64) >> shift
}

fn decode_shift(bits: u32) -> Option<Shift> {
    match bits {
        0 => Some(Shift::Lsl),
        1 => Some(Shift::Lsr),
        2 => Some(Shift::Asr),
        3 => Some(Shift::Ror),
        _ => None,
    }
}

/// Decode the AArch64 logical bitmask immediate (`N:immr:imms`). Returns
/// `None` for the unallocated encodings, including patterns that do not fit
/// the 32-bit or 64-bit data size implied by `wide`.
pub fn decode_logical_immediate(n: u32, immr: u32, imms: u32, wide: bool) -> Option<u64> {
    let combined = ((!imms & 0x3f) << 1) | (n & 1);
    if combined == 0 {
        return None;
    }
    let len = 31 - combined.leading_zeros();
    if len < 1 || len > 6 || (!wide && len > 5) {
        return None;
    }
    let levels = (1u32 << len) - 1;
    if imms & levels == levels {
        return None;
    }
    let s = imms & levels;
    let r = immr & levels;
    let esize = 1u32 << len;
    let ones = if s + 1 >= 64 {
        u64::MAX
    } else {
        (1u64 << (s + 1)) - 1
    };
    let elem_mask = if esize == 64 {
        u64::MAX
    } else {
        (1u64 << esize) - 1
    };
    let rotated = if r == 0 {
        ones
    } else {
        ((ones >> r) | (ones << (esize - r))) & elem_mask
    };
    let mut result = 0u64;
    let mut shift = 0u32;
    while shift < 64 {
        result |= rotated << shift;
        shift += esize;
    }
    if !wide {
        result &= 0xffff_ffff;
    }
    Some(result)
}

// The ARM ARM's `len` is the highest set bit index of `NOT(imms):N`. With
// `combined` 7 bits wide that is `31 - leading_zeros(combined)`, which is
// what the helper computes. `levels` masks the `S`/`R` fields to the element
// size; `wmask` is the rotated pattern replicated to the data size.

fn bit_mask(bits: u32) -> u64 {
    if bits >= 64 {
        u64::MAX
    } else {
        (1u64 << bits) - 1
    }
}

/// Decode a single 32-bit AArch64 instruction word.
pub fn decode(word: u32) -> DecodedInsn {
    if word == 0xD503_201F {
        return DecodedInsn::Nop;
    }
    let rd = (word & 0x1f) as u8;
    let rn = ((word >> 5) & 0x1f) as u8;
    let wide = (word >> 31) & 1 != 0;

    // MOVZ / MOVN / MOVK
    let move_group = word & 0x7f80_0000;
    if move_group == 0x5280_0000 || move_group == 0x1280_0000 || move_group == 0x7280_0000 {
        let imm = ((word >> 5) & 0xffff) as u16;
        let shift = (((word >> 21) & 3) * 16) as u8;
        return match move_group {
            0x5280_0000 => DecodedInsn::Movz {
                rd,
                imm,
                shift,
                wide,
            },
            0x1280_0000 => DecodedInsn::Movn {
                rd,
                imm,
                shift,
                wide,
            },
            _ => DecodedInsn::Movk {
                rd,
                imm,
                shift,
                wide,
            },
        };
    }

    // ADD / SUB (immediate)
    if word & 0x1f80_0000 == 0x1100_0000 {
        return DecodedInsn::AddSubImm {
            rd,
            rn,
            imm12: ((word >> 10) & 0xfff) as u16,
            shift12: (word >> 22) & 1 != 0,
            sub: (word >> 30) & 1 != 0,
            set_flags: (word >> 29) & 1 != 0,
            wide,
        };
    }

    // ADD / SUB (shifted register)
    if word & 0x1f20_0000 == 0x0b00_0000 {
        let shift = decode_shift((word >> 22) & 3).unwrap_or(Shift::Lsl);
        return DecodedInsn::AddSubReg {
            rd,
            rn,
            rm: ((word >> 16) & 0x1f) as u8,
            shift,
            amount: ((word >> 10) & 0x3f) as u8,
            sub: (word >> 30) & 1 != 0,
            set_flags: (word >> 29) & 1 != 0,
            wide,
        };
    }

    // Logical (immediate): AND / ORR / EOR / ANDS
    if word & 0x1f80_0000 == 0x1200_0000 {
        let opc = (word >> 29) & 3;
        let n = (word >> 22) & 1;
        let immr = (word >> 16) & 0x3f;
        let imms = (word >> 10) & 0x3f;
        if let Some(imm) = decode_logical_immediate(n, immr, imms, wide) {
            let op = match opc {
                0 | 3 => LogicalOp::And,
                1 => LogicalOp::Orr,
                _ => LogicalOp::Eor,
            };
            return DecodedInsn::LogicalImm {
                rd,
                rn,
                imm,
                op,
                set_flags: opc == 3,
                wide,
            };
        }
        return DecodedInsn::Unsupported(word);
    }

    // Logical (shifted register): AND / ORR / EOR / ANDS and BIC/ORN/EON/BICS
    if word & 0x1f00_0000 == 0x0a00_0000 {
        let opc = (word >> 29) & 3;
        let amount = ((word >> 10) & 0x3f) as u8;
        if wide || amount < 32 {
            let op = match opc {
                0 | 3 => LogicalOp::And,
                1 => LogicalOp::Orr,
                _ => LogicalOp::Eor,
            };
            return DecodedInsn::LogicalReg {
                rd,
                rn,
                rm: ((word >> 16) & 0x1f) as u8,
                shift: decode_shift((word >> 22) & 3).unwrap_or(Shift::Lsl),
                amount,
                op,
                invert: (word >> 21) & 1 != 0,
                set_flags: opc == 3,
                wide,
            };
        }
        return DecodedInsn::Unsupported(word);
    }

    // Bitfield: SBFM / BFM / UBFM
    if word & 0x1f80_0000 == 0x1300_0000 {
        let opc = (word >> 29) & 3;
        let n = (word >> 22) & 1;
        let immr = ((word >> 16) & 0x3f) as u8;
        let imms = ((word >> 10) & 0x3f) as u8;
        let op = match opc {
            0 => Some(BitfieldOp::Sbfm),
            1 => Some(BitfieldOp::Bfm),
            2 => Some(BitfieldOp::Ubfm),
            _ => None,
        };
        if let Some(op) = op {
            if (n == 1) == wide && (wide || (immr < 32 && imms < 32)) {
                return DecodedInsn::Bitfield {
                    rd,
                    rn,
                    immr,
                    imms,
                    op,
                    wide,
                };
            }
        }
        return DecodedInsn::Unsupported(word);
    }

    // Extract: EXTR
    if word & 0x1f80_0000 == 0x1380_0000 {
        let n = (word >> 22) & 1;
        let lsb = ((word >> 10) & 0x3f) as u8;
        if (word >> 21) & 1 == 0 && (n == 1) == wide && (wide || lsb < 32) {
            return DecodedInsn::Extract {
                rd,
                rn,
                rm: ((word >> 16) & 0x1f) as u8,
                lsb,
                wide,
            };
        }
        return DecodedInsn::Unsupported(word);
    }

    // Conditional select: CSEL / CSINC / CSINV / CSNEG
    if word & 0x3fe0_0800 == 0x1a80_0000 {
        let op = match (((word >> 30) & 1), ((word >> 10) & 1)) {
            (0, 0) => CondSelectOp::Csel,
            (0, 1) => CondSelectOp::Csinc,
            (1, 0) => CondSelectOp::Csinv,
            _ => CondSelectOp::Csneg,
        };
        return DecodedInsn::CondSelect {
            rd,
            rn,
            rm: ((word >> 16) & 0x1f) as u8,
            cond: ((word >> 12) & 0xf) as u8,
            op,
            wide,
        };
    }

    // Data-processing (2 source): UDIV/SDIV and variable shifts
    let dp2 = word & 0x7fe0_fc00;
    let rm2 = ((word >> 16) & 0x1f) as u8;
    match dp2 {
        0x1ac0_0800 => {
            return DecodedInsn::Divide {
                rd,
                rn,
                rm: rm2,
                signed: false,
                wide,
            }
        }
        0x1ac0_0c00 => {
            return DecodedInsn::Divide {
                rd,
                rn,
                rm: rm2,
                signed: true,
                wide,
            }
        }
        0x1ac0_2000 => {
            return DecodedInsn::ShiftVar {
                rd,
                rn,
                rm: rm2,
                shift: Shift::Lsl,
                wide,
            }
        }
        0x1ac0_2400 => {
            return DecodedInsn::ShiftVar {
                rd,
                rn,
                rm: rm2,
                shift: Shift::Lsr,
                wide,
            }
        }
        0x1ac0_2800 => {
            return DecodedInsn::ShiftVar {
                rd,
                rn,
                rm: rm2,
                shift: Shift::Asr,
                wide,
            }
        }
        0x1ac0_2c00 => {
            return DecodedInsn::ShiftVar {
                rd,
                rn,
                rm: rm2,
                shift: Shift::Ror,
                wide,
            }
        }
        _ => {}
    }

    // Data-processing (3 source): MADD/MSUB, long multiplies, high multiplies
    if word & 0x7f00_0000 == 0x1b00_0000 {
        let op31 = (word >> 21) & 7;
        let sub = (word >> 15) & 1 != 0;
        let ra = ((word >> 10) & 0x1f) as u8;
        let rm = ((word >> 16) & 0x1f) as u8;
        match (wide, op31) {
            (_, 0) => {
                return DecodedInsn::MulAcc {
                    rd,
                    rn,
                    rm,
                    ra,
                    sub,
                    wide,
                }
            }
            (true, 1) => {
                return DecodedInsn::MulLong {
                    rd,
                    rn,
                    rm,
                    ra,
                    sub,
                    signed: true,
                }
            }
            (true, 5) => {
                return DecodedInsn::MulLong {
                    rd,
                    rn,
                    rm,
                    ra,
                    sub,
                    signed: false,
                }
            }
            (true, 2) if ra == 31 && !sub => {
                return DecodedInsn::MulHigh {
                    rd,
                    rn,
                    rm,
                    signed: true,
                }
            }
            (true, 6) if ra == 31 && !sub => {
                return DecodedInsn::MulHigh {
                    rd,
                    rn,
                    rm,
                    signed: false,
                }
            }
            _ => return DecodedInsn::Unsupported(word),
        }
    }

    // ADR / ADRP
    if word & 0x1f00_0000 == 0x1000_0000 {
        let immlo = ((word >> 29) & 3) as u32;
        let immhi = ((word >> 5) & 0x7ffff) as u32;
        return DecodedInsn::Adr {
            rd,
            imm: sign_extend((immhi << 2) | immlo, 21),
            page: (word >> 31) & 1 != 0,
        };
    }

    // LDP / STP (integer, pre/post-index, signed offset, no-allocate)
    if word & 0x3e00_0000 == 0x2800_0000 {
        let opc = (word >> 30) & 3;
        let mode_bits = (word >> 23) & 7;
        if (opc == 0 || opc == 2) && mode_bits <= 3 {
            let size = if opc == 0 { 2u8 } else { 3u8 };
            let mode = match mode_bits {
                0b001 => AddrMode::Post,
                0b011 => AddrMode::Pre,
                _ => AddrMode::Offset,
            };
            let imm7 = sign_extend(((word >> 15) & 0x7f) as u32, 7);
            return DecodedInsn::LoadStorePair {
                rt: rd,
                rt2: ((word >> 10) & 0x1f) as u8,
                rn,
                imm: imm7 << size,
                size,
                load: (word >> 22) & 1 != 0,
                mode,
            };
        }
        return DecodedInsn::Unsupported(word);
    }

    // TBZ / TBNZ
    if word & 0x7e00_0000 == 0x3600_0000 {
        let bit = (((word >> 31) & 1) << 5) | ((word >> 19) & 0x1f);
        let imm14 = (word >> 5) & 0x3fff;
        return DecodedInsn::TestBranch {
            nonzero: (word >> 24) & 1 != 0,
            bit: bit as u8,
            rt: rd,
            offset: sign_extend(imm14, 14) * 4,
        };
    }

    // LDR / STR (register offset)
    if word & 0x3f20_0c00 == 0x3820_0800 {
        let size = ((word >> 30) & 3) as u8;
        let opc = (word >> 22) & 3;
        let option = ((word >> 13) & 7) as u8;
        if opc <= 1 && matches!(option, 0b010 | 0b011 | 0b110 | 0b111) {
            return DecodedInsn::LoadStoreReg {
                rt: rd,
                rn,
                rm: ((word >> 16) & 0x1f) as u8,
                size,
                load: opc == 1,
                option,
                scaled: (word >> 12) & 1 != 0,
            };
        }
        return DecodedInsn::Unsupported(word);
    }

    // LDR / STR (pre-indexed, post-indexed, unscaled)
    if word & 0x3f00_0000 == 0x3800_0000 {
        let size = ((word >> 30) & 3) as u8;
        let opc = (word >> 22) & 3;
        let mode = match (word >> 10) & 3 {
            0 => Some(AddrMode::Offset),
            1 => Some(AddrMode::Post),
            3 => Some(AddrMode::Pre),
            _ => None,
        };
        if opc <= 1 {
            if let Some(mode) = mode {
                return DecodedInsn::LoadStoreIndexed {
                    rt: rd,
                    rn,
                    imm: sign_extend((word >> 12) & 0x1ff, 9) as i32,
                    size,
                    load: opc == 1,
                    mode,
                };
            }
        }
        return DecodedInsn::Unsupported(word);
    }

    // LDR / STR (unsigned immediate)
    if word & 0x3f00_0000 == 0x3900_0000 {
        let size = ((word >> 30) & 3) as u8;
        let opc = (word >> 22) & 3;
        if opc <= 1 {
            let imm12 = (word >> 10) & 0xfff;
            return DecodedInsn::LoadStore {
                rt: rd,
                rn,
                offset: imm12 << size,
                size,
                load: opc == 1,
            };
        }
        return DecodedInsn::Unsupported(word);
    }

    // B / BL
    if word & 0x7c00_0000 == 0x1400_0000 {
        let imm26 = word & 0x03ff_ffff;
        return DecodedInsn::Branch {
            link: (word >> 31) & 1 != 0,
            offset: sign_extend(imm26, 26) * 4,
        };
    }

    // B.<cond>
    if word & 0xff00_0010 == 0x5400_0000 {
        let imm19 = (word >> 5) & 0x7ffff;
        return DecodedInsn::CondBranch {
            cond: (word & 0xf) as u8,
            offset: sign_extend(imm19, 19) * 4,
        };
    }

    // CBZ / CBNZ
    if word & 0x7e00_0000 == 0x3400_0000 {
        let imm19 = (word >> 5) & 0x7ffff;
        return DecodedInsn::CompareBranch {
            nonzero: (word >> 24) & 1 != 0,
            wide,
            rt: rd,
            offset: sign_extend(imm19, 19) * 4,
        };
    }

    // BR / BLR / RET
    let branch_reg = word & 0xffff_fc1f;
    if branch_reg == 0xD61F_0000 || branch_reg == 0xD63F_0000 || branch_reg == 0xD65F_0000 {
        return DecodedInsn::BranchReg {
            link: branch_reg == 0xD63F_0000,
            ret: branch_reg == 0xD65F_0000,
            rn,
        };
    }

    DecodedInsn::Unsupported(word)
}

// ---------------------------------------------------------------------------
// Register file, flags and tiny interpreter
// ---------------------------------------------------------------------------

/// Return address sentinel installed in `x30` by [`Interpreter::call`]. When
/// `pc` reaches it, execution returns `x0`.
pub const STOP_ADDRESS: u64 = 0xffff_ffff_ffff_fff0;
/// Default per-call instruction budget.
pub const DEFAULT_STEP_LIMIT: u64 = 1_000_000;
/// AArch64 argument registers `x0..x7`.
pub const MAX_ARGS: usize = 8;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flags {
    pub n: bool,
    pub z: bool,
    pub c: bool,
    pub v: bool,
}

impl Flags {
    /// Evaluate a `B.cond` condition code (0..=15).
    pub fn condition_holds(&self, cond: u8) -> bool {
        match cond {
            0 => self.z,                                  // EQ
            1 => !self.z,                                 // NE
            2 => self.c,                                  // CS/HS
            3 => !self.c,                                 // CC/LO
            4 => self.n,                                  // MI
            5 => !self.n,                                 // PL
            6 => self.v,                                  // VS
            7 => !self.v,                                 // VC
            8 => self.c && !self.z,                       // HI
            9 => !self.c || self.z,                       // LS
            10 => self.n == self.v,                       // GE
            11 => self.n != self.v,                       // LT
            12 => !self.z && self.n == self.v,            // GT
            13 => self.z || self.n != self.v,             // LE
            _ => true,                                    // AL / NV
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cpu {
    /// `x0..x30`; register index 31 is the zero register / SP depending on
    /// the instruction.
    pub x: [u64; 31],
    pub sp: u64,
    pub pc: u64,
    pub flags: Flags,
}

impl Cpu {
    pub fn new(entry: u64) -> Self {
        Cpu {
            x: [0u64; 31],
            sp: 0,
            pc: entry,
            flags: Flags::default(),
        }
    }

    /// Read a general register; register 31 reads as zero.
    pub fn read_reg(&self, reg: u8) -> u64 {
        if (reg as usize) < 31 {
            self.x[reg as usize]
        } else {
            0
        }
    }

    /// Write a general register; writes to register 31 are discarded.
    pub fn write_reg(&mut self, reg: u8, value: u64) {
        if (reg as usize) < 31 {
            self.x[reg as usize] = value;
        }
    }

    /// Read argument `index` from `x0..x7` (or any `xN`).
    pub fn arg(&self, index: usize) -> Option<u64> {
        self.x.get(index).copied()
    }

    /// Function return value (`x0`).
    pub fn return_value(&self) -> u64 {
        self.x[0]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepOutcome {
    Continue,
    Returned,
}

fn add_flags(a: u64, b: u64, wide: bool) -> (u64, Flags) {
    if wide {
        let (r, c) = a.overflowing_add(b);
        let v = (((a ^ r) & (b ^ r)) >> 63) != 0;
        (
            r,
            Flags {
                n: (r >> 63) != 0,
                z: r == 0,
                c,
                v,
            },
        )
    } else {
        let (a32, b32) = (a as u32, b as u32);
        let (r, c) = a32.overflowing_add(b32);
        let v = (((a32 ^ r) & (b32 ^ r)) >> 31) != 0;
        (
            r as u64,
            Flags {
                n: (r >> 31) != 0,
                z: r == 0,
                c,
                v,
            },
        )
    }
}

fn sub_flags(a: u64, b: u64, wide: bool) -> (u64, Flags) {
    if wide {
        let (r, borrow) = a.overflowing_sub(b);
        let v = (((a ^ b) & (a ^ r)) >> 63) != 0;
        (
            r,
            Flags {
                n: (r >> 63) != 0,
                z: r == 0,
                c: !borrow,
                v,
            },
        )
    } else {
        let (a32, b32) = (a as u32, b as u32);
        let (r, borrow) = a32.overflowing_sub(b32);
        let v = (((a32 ^ b32) & (a32 ^ r)) >> 31) != 0;
        (
            r as u64,
            Flags {
                n: (r >> 31) != 0,
                z: r == 0,
                c: !borrow,
                v,
            },
        )
    }
}

fn logical_flags(result: u64, wide: bool) -> Flags {
    let sign = if wide { 63 } else { 31 };
    Flags {
        n: (result >> sign) & 1 != 0,
        z: result == 0,
        c: false,
        v: false,
    }
}

fn shift_value(value: u64, shift: Shift, amount: u8, wide: bool) -> u64 {
    if wide {
        let amount = amount & 63;
        match shift {
            Shift::Lsl => value.wrapping_shl(amount as u32),
            Shift::Lsr => value.wrapping_shr(amount as u32),
            Shift::Asr => ((value as i64) >> amount) as u64,
            Shift::Ror => value.rotate_right(amount as u32),
        }
    } else {
        let v = value as u32;
        let amount = amount & 31;
        let r = match shift {
            Shift::Lsl => v.wrapping_shl(amount as u32),
            Shift::Lsr => v.wrapping_shr(amount as u32),
            Shift::Asr => ((v as i32) >> amount) as u32,
            Shift::Ror => v.rotate_right(amount as u32),
        };
        r as u64
    }
}

/// AArch64 execution state plus a flat [`LinearMemory`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Interpreter {
    pub cpu: Cpu,
    pub memory: LinearMemory,
    pub entry: u64,
    pub step_limit: u64,
    steps: u64,
}

impl Interpreter {
    pub fn new(entry: u64, memory: LinearMemory) -> Self {
        Interpreter {
            cpu: Cpu::new(entry),
            memory,
            entry,
            step_limit: DEFAULT_STEP_LIMIT,
            steps: 0,
        }
    }

    /// Install up to eight integer arguments into `x0..x7`.
    pub fn set_args(&mut self, args: &[u64]) -> Result<(), String> {
        if args.len() > MAX_ARGS {
            return Err(format!(
                "too many arguments: {} (AArch64 integer call supports at most {MAX_ARGS})",
                args.len()
            ));
        }
        for (i, value) in args.iter().enumerate() {
            self.cpu.x[i] = *value;
        }
        Ok(())
    }

    /// Reset registers and flags, install `args`, set `x30` to
    /// [`STOP_ADDRESS`], place `sp` at the top of memory and run from
    /// `entry` until the function returns. Returns `x0`.
    pub fn call(&mut self, args: &[u64]) -> Result<u64, String> {
        self.cpu = Cpu::new(self.entry);
        self.cpu.sp = align_down(self.memory.end(), 16).unwrap_or_else(|| self.memory.end());
        self.set_args(args)?;
        self.cpu.x[30] = STOP_ADDRESS;
        self.steps = 0;
        self.run()
    }

    /// Run from the current `pc` until it reaches [`STOP_ADDRESS`].
    pub fn run(&mut self) -> Result<u64, String> {
        loop {
            if self.cpu.pc == STOP_ADDRESS {
                return Ok(self.cpu.x[0]);
            }
            if self.steps >= self.step_limit {
                return Err(format!(
                    "instruction step limit {} exceeded at pc 0x{:x}",
                    self.step_limit, self.cpu.pc
                ));
            }
            self.steps += 1;
            if self.step()? == StepOutcome::Returned {
                return Ok(self.cpu.x[0]);
            }
        }
    }

    /// Execute one instruction.
    pub fn step(&mut self) -> Result<StepOutcome, String> {
        let pc = self.cpu.pc;
        if pc == STOP_ADDRESS {
            return Ok(StepOutcome::Returned);
        }
        if pc % 4 != 0 {
            return Err(format!("unaligned program counter 0x{pc:x}"));
        }
        let word = self
            .memory
            .read_u32(pc)
            .map_err(|e| format!("instruction fetch at 0x{pc:x}: {e}"))?;
        let insn = decode(word);
        self.execute(insn, pc, word)
    }

    fn read_sp_or_reg(&self, reg: u8) -> u64 {
        if reg == 31 {
            self.cpu.sp
        } else {
            self.cpu.x[reg as usize]
        }
    }

    fn write_sp_or_reg(&mut self, reg: u8, value: u64) {
        if reg == 31 {
            self.cpu.sp = value;
        } else {
            self.cpu.x[reg as usize] = value;
        }
    }

    fn execute(&mut self, insn: DecodedInsn, pc: u64, raw: u32) -> Result<StepOutcome, String> {
        let next = pc.wrapping_add(4);
        let mut new_pc = next;
        match insn {
            DecodedInsn::Nop => {}
            DecodedInsn::Movz {
                rd,
                imm,
                shift,
                wide,
            } => {
                let mut value = (imm as u64) << shift;
                if !wide {
                    value &= 0xffff_ffff;
                }
                self.cpu.write_reg(rd, value);
            }
            DecodedInsn::Movn {
                rd,
                imm,
                shift,
                wide,
            } => {
                let value = !((imm as u64) << shift);
                let value = if wide { value } else { value & 0xffff_ffff };
                self.cpu.write_reg(rd, value);
            }
            DecodedInsn::Movk {
                rd,
                imm,
                shift,
                wide,
            } => {
                let mask = !(0xffffu64 << shift);
                let value = (self.cpu.read_reg(rd) & mask) | ((imm as u64) << shift);
                let value = if wide { value } else { value & 0xffff_ffff };
                self.cpu.write_reg(rd, value);
            }
            DecodedInsn::AddSubImm {
                rd,
                rn,
                imm12,
                shift12,
                sub,
                set_flags,
                wide,
            } => {
                let imm = if shift12 {
                    (imm12 as u64) << 12
                } else {
                    imm12 as u64
                };
                let a = self.read_sp_or_reg(rn);
                let (result, flags) = if sub {
                    sub_flags(a, imm, wide)
                } else {
                    add_flags(a, imm, wide)
                };
                if set_flags {
                    self.cpu.flags = flags;
                    self.cpu.write_reg(rd, result);
                } else {
                    self.write_sp_or_reg(rd, result);
                }
            }
            DecodedInsn::AddSubReg {
                rd,
                rn,
                rm,
                shift,
                amount,
                sub,
                set_flags,
                wide,
            } => {
                let a = self.cpu.read_reg(rn);
                let b = shift_value(self.cpu.read_reg(rm), shift, amount, wide);
                let (result, flags) = if sub {
                    sub_flags(a, b, wide)
                } else {
                    add_flags(a, b, wide)
                };
                if set_flags {
                    self.cpu.flags = flags;
                }
                let result = if wide { result } else { result & 0xffff_ffff };
                self.cpu.write_reg(rd, result);
            }
            DecodedInsn::LogicalImm {
                rd,
                rn,
                imm,
                op,
                set_flags,
                wide,
            } => {
                let a = if wide {
                    self.cpu.read_reg(rn)
                } else {
                    self.cpu.read_reg(rn) & 0xffff_ffff
                };
                let result = match op {
                    LogicalOp::And => a & imm,
                    LogicalOp::Orr => a | imm,
                    LogicalOp::Eor => a ^ imm,
                } & if wide { u64::MAX } else { 0xffff_ffff };
                if set_flags {
                    self.cpu.flags = logical_flags(result, wide);
                }
                self.cpu.write_reg(rd, result);
            }
            DecodedInsn::LogicalReg {
                rd,
                rn,
                rm,
                shift,
                amount,
                op,
                invert,
                set_flags,
                wide,
            } => {
                let a = if wide {
                    self.cpu.read_reg(rn)
                } else {
                    self.cpu.read_reg(rn) & 0xffff_ffff
                };
                let mut b = shift_value(self.cpu.read_reg(rm), shift, amount, wide);
                if invert {
                    b = !b & if wide { u64::MAX } else { 0xffff_ffff };
                }
                let result = match op {
                    LogicalOp::And => a & b,
                    LogicalOp::Orr => a | b,
                    LogicalOp::Eor => a ^ b,
                } & if wide { u64::MAX } else { 0xffff_ffff };
                if set_flags {
                    self.cpu.flags = logical_flags(result, wide);
                }
                self.cpu.write_reg(rd, result);
            }
            DecodedInsn::MulAcc {
                rd,
                rn,
                rm,
                ra,
                sub,
                wide,
            } => {
                let a = self.cpu.read_reg(rn);
                let b = self.cpu.read_reg(rm);
                let c = self.cpu.read_reg(ra);
                let result = if wide {
                    let product = a.wrapping_mul(b);
                    if sub {
                        c.wrapping_sub(product)
                    } else {
                        c.wrapping_add(product)
                    }
                } else {
                    let (a32, b32, c32) = (a as u32, b as u32, c as u32);
                    let product = a32.wrapping_mul(b32);
                    let r = if sub {
                        c32.wrapping_sub(product)
                    } else {
                        c32.wrapping_add(product)
                    };
                    r as u64
                };
                self.cpu.write_reg(rd, result);
            }
            DecodedInsn::MulLong {
                rd,
                rn,
                rm,
                ra,
                sub,
                signed,
            } => {
                let a = self.cpu.read_reg(rn);
                let b = self.cpu.read_reg(rm);
                let c = self.cpu.read_reg(ra);
                let product = if signed {
                    ((a as u32 as i32 as i64).wrapping_mul(b as u32 as i32 as i64)) as u64
                } else {
                    (a as u32 as u64).wrapping_mul(b as u32 as u64)
                };
                let result = if sub {
                    c.wrapping_sub(product)
                } else {
                    c.wrapping_add(product)
                };
                self.cpu.write_reg(rd, result);
            }
            DecodedInsn::MulHigh {
                rd,
                rn,
                rm,
                signed,
            } => {
                let a = self.cpu.read_reg(rn);
                let b = self.cpu.read_reg(rm);
                let result = if signed {
                    (((a as i64 as i128).wrapping_mul(b as i64 as i128)) >> 64) as u64
                } else {
                    (((a as u128).wrapping_mul(b as u128)) >> 64) as u64
                };
                self.cpu.write_reg(rd, result);
            }
            DecodedInsn::Divide {
                rd,
                rn,
                rm,
                signed,
                wide,
            } => {
                let a = self.cpu.read_reg(rn);
                let b = self.cpu.read_reg(rm);
                let result = if wide {
                    if b == 0 {
                        0
                    } else if signed {
                        (a as i64).wrapping_div(b as i64) as u64
                    } else {
                        a / b
                    }
                } else {
                    let (a32, b32) = (a as u32, b as u32);
                    if b32 == 0 {
                        0
                    } else if signed {
                        (a32 as i32).wrapping_div(b32 as i32) as u32 as u64
                    } else {
                        (a32 / b32) as u64
                    }
                };
                self.cpu.write_reg(rd, result);
            }
            DecodedInsn::ShiftVar {
                rd,
                rn,
                rm,
                shift,
                wide,
            } => {
                let amount = (self.cpu.read_reg(rm) & if wide { 63 } else { 31 }) as u8;
                let result = shift_value(self.cpu.read_reg(rn), shift, amount, wide);
                self.cpu.write_reg(rd, result);
            }
            DecodedInsn::CondSelect {
                rd,
                rn,
                rm,
                cond,
                op,
                wide,
            } => {
                let a = self.cpu.read_reg(rn);
                let b = self.cpu.read_reg(rm);
                let result = if self.cpu.flags.condition_holds(cond) {
                    a
                } else {
                    match op {
                        CondSelectOp::Csel => b,
                        CondSelectOp::Csinc => b.wrapping_add(1),
                        CondSelectOp::Csinv => !b,
                        CondSelectOp::Csneg => b.wrapping_neg(),
                    }
                };
                let result = if wide { result } else { result & 0xffff_ffff };
                self.cpu.write_reg(rd, result);
            }
            DecodedInsn::Bitfield {
                rd,
                rn,
                immr,
                imms,
                op,
                wide,
            } => {
                let datasize: u32 = if wide { 64 } else { 32 };
                let dsize_mask = bit_mask(datasize);
                let src = self.cpu.read_reg(rn) & dsize_mask;
                let dst = self.cpu.read_reg(rd) & dsize_mask;
                let r = immr as u32;
                let s = imms as u32;
                let (field, pos, width) = if s >= r {
                    let width = s - r + 1;
                    ((src >> r) & bit_mask(width), 0u32, width)
                } else {
                    let width = s + 1;
                    let pos = datasize - r;
                    (src & bit_mask(width), pos, width)
                };
                let result = match op {
                    BitfieldOp::Ubfm => (field << pos) & dsize_mask,
                    BitfieldOp::Sbfm => {
                        let sign = (field >> (width - 1)) & 1 != 0;
                        let mut value = field << pos;
                        if sign {
                            value |= !bit_mask(pos + width);
                        }
                        value & dsize_mask
                    }
                    BitfieldOp::Bfm => {
                        let keep = bit_mask(width) << pos;
                        (dst & !keep) | (field << pos)
                    }
                };
                self.cpu.write_reg(rd, result & dsize_mask);
            }
            DecodedInsn::Extract {
                rd,
                rn,
                rm,
                lsb,
                wide,
            } => {
                let datasize: u32 = if wide { 64 } else { 32 };
                let dsize_mask = bit_mask(datasize);
                let hi = self.cpu.read_reg(rn) & dsize_mask;
                let lo = self.cpu.read_reg(rm) & dsize_mask;
                let shift = lsb as u32;
                let result = if shift == 0 {
                    lo
                } else {
                    ((lo >> shift) | (hi.wrapping_shl(datasize - shift))) & dsize_mask
                };
                self.cpu.write_reg(rd, result);
            }
            DecodedInsn::LoadStoreIndexed {
                rt,
                rn,
                imm,
                size,
                load,
                mode,
            } => {
                let base = self.read_sp_or_reg(rn);
                let offset = imm as i64 as u64;
                let addr = if mode == AddrMode::Post {
                    base
                } else {
                    base.wrapping_add(offset)
                };
                let nbytes = 1usize << size;
                if load {
                    let value = self
                        .memory
                        .read_uint(addr, nbytes)
                        .map_err(|e| format!("load at pc 0x{pc:x}: {e}"))?;
                    self.cpu.write_reg(rt, value);
                } else {
                    let value = self.cpu.read_reg(rt);
                    self.memory
                        .write_uint(addr, nbytes, value)
                        .map_err(|e| format!("store at pc 0x{pc:x}: {e}"))?;
                }
                if mode != AddrMode::Offset {
                    self.write_sp_or_reg(rn, base.wrapping_add(offset));
                }
            }
            DecodedInsn::LoadStoreReg {
                rt,
                rn,
                rm,
                size,
                load,
                option,
                scaled,
            } => {
                let base = self.read_sp_or_reg(rn);
                let index = self.cpu.read_reg(rm);
                let shift = if scaled { size as u32 } else { 0 };
                let extended = match option {
                    0b010 => (index as u32) as u64,
                    0b011 => index,
                    0b110 => (index as u32 as i32 as i64) as u64,
                    _ => index,
                };
                let addr = base.wrapping_add(extended.wrapping_shl(shift));
                let nbytes = 1usize << size;
                if load {
                    let value = self
                        .memory
                        .read_uint(addr, nbytes)
                        .map_err(|e| format!("load at pc 0x{pc:x}: {e}"))?;
                    self.cpu.write_reg(rt, value);
                } else {
                    let value = self.cpu.read_reg(rt);
                    self.memory
                        .write_uint(addr, nbytes, value)
                        .map_err(|e| format!("store at pc 0x{pc:x}: {e}"))?;
                }
            }
            DecodedInsn::LoadStorePair {
                rt,
                rt2,
                rn,
                imm,
                size,
                load,
                mode,
            } => {
                let base = self.read_sp_or_reg(rn);
                let offset = imm as u64;
                let addr = if mode == AddrMode::Post {
                    base
                } else {
                    base.wrapping_add(offset)
                };
                let nbytes = 1usize << size;
                if load {
                    let first = self
                        .memory
                        .read_uint(addr, nbytes)
                        .map_err(|e| format!("load at pc 0x{pc:x}: {e}"))?;
                    let second = self
                        .memory
                        .read_uint(addr.wrapping_add(nbytes as u64), nbytes)
                        .map_err(|e| format!("load at pc 0x{pc:x}: {e}"))?;
                    self.cpu.write_reg(rt, first);
                    self.cpu.write_reg(rt2, second);
                } else {
                    let first = self.cpu.read_reg(rt);
                    let second = self.cpu.read_reg(rt2);
                    self.memory
                        .write_uint(addr, nbytes, first)
                        .map_err(|e| format!("store at pc 0x{pc:x}: {e}"))?;
                    self.memory
                        .write_uint(addr.wrapping_add(nbytes as u64), nbytes, second)
                        .map_err(|e| format!("store at pc 0x{pc:x}: {e}"))?;
                }
                if mode != AddrMode::Offset {
                    self.write_sp_or_reg(rn, base.wrapping_add(offset));
                }
            }
            DecodedInsn::Adr { rd, imm, page } => {
                let base = if page { pc & !0xfff } else { pc };
                let offset = if page {
                    (imm << 12) as u64
                } else {
                    imm as u64
                };
                self.cpu.write_reg(rd, base.wrapping_add(offset));
            }
            DecodedInsn::TestBranch {
                nonzero,
                bit,
                rt,
                offset,
            } => {
                let value = (self.cpu.read_reg(rt) >> bit) & 1;
                if (value != 0) == nonzero {
                    new_pc = (pc as i64).wrapping_add(offset) as u64;
                }
            }
            DecodedInsn::LoadStore {
                rt,
                rn,
                offset,
                size,
                load,
            } => {
                let base = self.read_sp_or_reg(rn);
                let addr = base.wrapping_add(offset as u64);
                let nbytes = 1usize << size;
                if load {
                    let value = self
                        .memory
                        .read_uint(addr, nbytes)
                        .map_err(|e| format!("load at pc 0x{pc:x}: {e}"))?;
                    self.cpu.write_reg(rt, value);
                } else {
                    let value = self.cpu.read_reg(rt);
                    self.memory
                        .write_uint(addr, nbytes, value)
                        .map_err(|e| format!("store at pc 0x{pc:x}: {e}"))?;
                }
            }
            DecodedInsn::Branch { link, offset } => {
                if link {
                    self.cpu.write_reg(30, next);
                }
                new_pc = (pc as i64).wrapping_add(offset) as u64;
            }
            DecodedInsn::BranchReg { link, rn, .. } => {
                let target = self.cpu.read_reg(rn);
                if link {
                    self.cpu.write_reg(30, next);
                }
                new_pc = target;
            }
            DecodedInsn::CondBranch { cond, offset } => {
                if self.cpu.flags.condition_holds(cond) {
                    new_pc = (pc as i64).wrapping_add(offset) as u64;
                }
            }
            DecodedInsn::CompareBranch {
                nonzero,
                wide,
                rt,
                offset,
            } => {
                let mut value = self.cpu.read_reg(rt);
                if !wide {
                    value &= 0xffff_ffff;
                }
                if (value != 0) == nonzero {
                    new_pc = (pc as i64).wrapping_add(offset) as u64;
                }
            }
            DecodedInsn::Unsupported(word) => {
                return Err(format!(
                    "unsupported instruction 0x{word:08x} at pc 0x{pc:x}"
                ))
            }
        }
        let _ = raw;
        self.cpu.pc = new_pc;
        Ok(if new_pc == STOP_ADDRESS {
            StepOutcome::Returned
        } else {
            StepOutcome::Continue
        })
    }
}
