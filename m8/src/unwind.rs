// SPDX-License-Identifier: GPL-3.0-or-later
//! Clean-room DWARF call-frame unwinder for M8 guest code.
//!
//! Parses `.eh_frame` and `.debug_frame` sections (CIE/FDE records, pointer
//! encodings, CFA and register rules) and walks AArch64 call frames from a
//! PC/SP/register snapshot. No external dependencies.
//!
//! Main entry points:
//! - [`UnwindInfo::parse_eh_frame`] / [`UnwindInfo::parse_debug_frame`]:
//!   parse a section into CIE/FDE tables.
//! - [`UnwindContext`]: collection of loaded guest modules plus the frame
//!   stepper; [`UnwindContext::add_guest_elf`] locates `.eh_frame` through a
//!   guest ELF's `PT_GNU_EH_FRAME` program header.
//! - [`Registers`]: architectural register snapshot convertible to/from
//!   [`Arm64CpuState`].

use crate::arm64_jit::Arm64CpuState;
use crate::memory::GuestMemory;
use std::collections::{BTreeMap, HashMap};
use std::fmt;

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

pub const DW_EH_PE_ABSPTR: u8 = 0x00;
pub const DW_EH_PE_ULEB128: u8 = 0x01;
pub const DW_EH_PE_UDATA2: u8 = 0x02;
pub const DW_EH_PE_UDATA4: u8 = 0x03;
pub const DW_EH_PE_UDATA8: u8 = 0x04;
pub const DW_EH_PE_SLEB128: u8 = 0x09;
pub const DW_EH_PE_SDATA2: u8 = 0x0a;
pub const DW_EH_PE_SDATA4: u8 = 0x0b;
pub const DW_EH_PE_SDATA8: u8 = 0x0c;
pub const DW_EH_PE_OMIT: u8 = 0xff;

pub const DW_EH_PE_PCREL: u8 = 0x10;
pub const DW_EH_PE_TEXTREL: u8 = 0x20;
pub const DW_EH_PE_DATAREL: u8 = 0x30;
pub const DW_EH_PE_FUNCREL: u8 = 0x40;
pub const DW_EH_PE_ALIGNED: u8 = 0x50;
pub const DW_EH_PE_INDIRECT: u8 = 0x80;

const PT_GNU_EH_FRAME: u32 = 0x6474_e550;
const PT_LOAD: u32 = 1;

const MAX_EH_FRAME_BYTES: usize = 16 * 1024 * 1024;

/// AArch64 DWARF register numbers used by the unwinder.
pub const AARCH64_REG_X29: u16 = 29;
pub const AARCH64_REG_X30: u16 = 30;
pub const AARCH64_REG_SP: u16 = 31;
pub const AARCH64_REG_PC: u16 = 32;

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnwindError {
    Truncated { context: &'static str, offset: usize },
    InvalidLeb128 { context: &'static str, offset: usize },
    InvalidRecordLength { offset: usize },
    MissingCie { fde_offset: usize, cie_offset: u64 },
    UnsupportedVersion { version: u8 },
    UnsupportedAugmentation(String),
    InvalidAddressSize(u8),
    UnsupportedPointerEncoding(u8),
    InvalidPointerEncoding(u8),
    UnsupportedCfaOpcode(u8),
    UnsupportedExpressionOpcode(u8),
    ExpressionStackUnderflow,
    InvalidExpression(&'static str),
    InvalidCfaUpdate(&'static str),
    InvalidRegister(u16),
    UndefinedCfa { pc: u64 },
    NoFde(u64),
    MemoryFault { address: u64, size: usize },
    NoEhFrame { base_va: u64 },
    InvalidElf { base_va: u64, reason: &'static str },
    EhFrameTooLarge,
}

impl fmt::Display for UnwindError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            UnwindError::Truncated { context, offset } => {
                write!(f, "truncated {context} at offset {offset:#x}")
            }
            UnwindError::InvalidLeb128 { context, offset } => {
                write!(f, "invalid LEB128 in {context} at offset {offset:#x}")
            }
            UnwindError::InvalidRecordLength { offset } => {
                write!(f, "invalid record length at offset {offset:#x}")
            }
            UnwindError::MissingCie { fde_offset, cie_offset } => {
                write!(f, "FDE at {fde_offset:#x} references missing CIE at {cie_offset:#x}")
            }
            UnwindError::UnsupportedVersion { version } => {
                write!(f, "unsupported CIE version {version}")
            }
            UnwindError::UnsupportedAugmentation(aug) => {
                write!(f, "unsupported CIE augmentation {aug:?}")
            }
            UnwindError::InvalidAddressSize(size) => write!(f, "invalid address size {size}"),
            UnwindError::UnsupportedPointerEncoding(enc) => {
                write!(f, "unsupported pointer encoding {enc:#x}")
            }
            UnwindError::InvalidPointerEncoding(enc) => {
                write!(f, "invalid pointer encoding {enc:#x}")
            }
            UnwindError::UnsupportedCfaOpcode(op) => {
                write!(f, "unsupported DW_CFA opcode {op:#x}")
            }
            UnwindError::UnsupportedExpressionOpcode(op) => {
                write!(f, "unsupported DWARF expression opcode {op:#x}")
            }
            UnwindError::ExpressionStackUnderflow => write!(f, "DWARF expression stack underflow"),
            UnwindError::InvalidExpression(reason) => write!(f, "invalid DWARF expression: {reason}"),
            UnwindError::InvalidCfaUpdate(reason) => write!(f, "invalid CFA update: {reason}"),
            UnwindError::InvalidRegister(reg) => write!(f, "unavailable register {reg}"),
            UnwindError::UndefinedCfa { pc } => write!(f, "undefined CFA at pc {pc:#x}"),
            UnwindError::NoFde(pc) => write!(f, "no FDE for pc {pc:#x}"),
            UnwindError::MemoryFault { address, size } => {
                write!(f, "memory fault reading {size} bytes at {address:#x}")
            }
            UnwindError::NoEhFrame { base_va } => {
                write!(f, "no .eh_frame found for ELF at {base_va:#x}")
            }
            UnwindError::InvalidElf { base_va, reason } => {
                write!(f, "invalid ELF at {base_va:#x}: {reason}")
            }
            UnwindError::EhFrameTooLarge => write!(f, ".eh_frame exceeds size limit"),
        }
    }
}

impl std::error::Error for UnwindError {}

type Result<T> = std::result::Result<T, UnwindError>;

// ---------------------------------------------------------------------------
// Little-endian cursor and LEB128 helpers
// ---------------------------------------------------------------------------

struct Cursor<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    fn with_pos(bytes: &'a [u8], pos: usize) -> Self {
        Self { bytes, pos }
    }

    fn eof(&self) -> bool {
        self.pos >= self.bytes.len()
    }

    fn take(&mut self, n: usize, context: &'static str) -> Result<&'a [u8]> {
        let end = self.pos.checked_add(n).ok_or(UnwindError::Truncated {
            context,
            offset: self.pos,
        })?;
        if end > self.bytes.len() {
            return Err(UnwindError::Truncated { context, offset: self.pos });
        }
        let out = &self.bytes[self.pos..end];
        self.pos = end;
        Ok(out)
    }

    fn u8(&mut self, context: &'static str) -> Result<u8> {
        Ok(self.take(1, context)?[0])
    }

    fn u16(&mut self, context: &'static str) -> Result<u16> {
        let s = self.take(2, context)?;
        Ok(u16::from_le_bytes([s[0], s[1]]))
    }

    fn u32(&mut self, context: &'static str) -> Result<u32> {
        let s = self.take(4, context)?;
        Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }

    fn u64(&mut self, context: &'static str) -> Result<u64> {
        let s = self.take(8, context)?;
        Ok(u64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]))
    }

    fn uleb(&mut self, context: &'static str) -> Result<u64> {
        let mut result: u64 = 0;
        let mut shift: u32 = 0;
        loop {
            let byte = self.u8(context)?;
            if shift < 64 {
                result |= ((byte & 0x7f) as u64) << shift;
            } else if (byte & 0x7f) != 0 {
                return Err(UnwindError::InvalidLeb128 { context, offset: self.pos });
            }
            if byte & 0x80 == 0 {
                break;
            }
            shift += 7;
            if shift > 70 {
                return Err(UnwindError::InvalidLeb128 { context, offset: self.pos });
            }
        }
        Ok(result)
    }

    fn sleb(&mut self, context: &'static str) -> Result<i64> {
        let mut result: i64 = 0;
        let mut shift: u32 = 0;
        loop {
            let byte = self.u8(context)?;
            if shift < 64 {
                result |= ((byte & 0x7f) as i64) << shift;
            }
            shift += 7;
            if byte & 0x80 == 0 {
                if shift < 64 && (byte & 0x40) != 0 {
                    result |= !0i64 << shift;
                }
                break;
            }
            if shift > 70 {
                return Err(UnwindError::InvalidLeb128 { context, offset: self.pos });
            }
        }
        Ok(result)
    }

    fn cstr(&mut self, context: &'static str) -> Result<String> {
        let start = self.pos;
        let mut end = start;
        while end < self.bytes.len() && self.bytes[end] != 0 {
            end += 1;
        }
        if end >= self.bytes.len() {
            return Err(UnwindError::Truncated { context, offset: start });
        }
        let out = String::from_utf8_lossy(&self.bytes[start..end]).into_owned();
        self.pos = end + 1;
        Ok(out)
    }
}

/// Read a LEB128 unsigned integer from a byte slice, returning `(value, new_offset)`.
pub fn read_uleb128(bytes: &[u8], offset: usize) -> Result<(u64, usize)> {
    let mut c = Cursor::with_pos(bytes, offset);
    let v = c.uleb("uleb128")?;
    Ok((v, c.pos))
}

/// Read a LEB128 signed integer from a byte slice, returning `(value, new_offset)`.
pub fn read_sleb128(bytes: &[u8], offset: usize) -> Result<(i64, usize)> {
    let mut c = Cursor::with_pos(bytes, offset);
    let v = c.sleb("sleb128")?;
    Ok((v, c.pos))
}

// ---------------------------------------------------------------------------
// Pointer encodings
// ---------------------------------------------------------------------------

/// Bases used to resolve relative pointer encodings.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PointerBases {
    pub text: u64,
    pub data: u64,
    pub func: u64,
}

/// A DWARF exception-handling pointer encoding (`DW_EH_PE_*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PointerEncoding(pub u8);

impl Default for PointerEncoding {
    fn default() -> Self {
        PointerEncoding(DW_EH_PE_ABSPTR)
    }
}

impl PointerEncoding {
    pub const ABS_PTR: PointerEncoding = PointerEncoding(DW_EH_PE_ABSPTR);
    pub const OMIT: PointerEncoding = PointerEncoding(DW_EH_PE_OMIT);

    pub fn new(byte: u8) -> Self {
        PointerEncoding(byte)
    }

    pub fn raw(self) -> u8 {
        self.0
    }

    pub fn format(self) -> u8 {
        self.0 & 0x0f
    }

    pub fn application(self) -> u8 {
        self.0 & 0x70
    }

    pub fn is_indirect(self) -> bool {
        self.0 & DW_EH_PE_INDIRECT != 0
    }

    pub fn is_omit(self) -> bool {
        self.0 == DW_EH_PE_OMIT
    }

    /// Decode one encoded pointer at `*pos`, advancing `*pos`. `field_va` is the
    /// virtual address of the encoded field itself (used for `pcrel`).
    pub fn decode(
        self,
        bytes: &[u8],
        pos: &mut usize,
        field_va: u64,
        bases: PointerBases,
        address_size: u8,
    ) -> Result<u64> {
        if self.is_omit() {
            return Err(UnwindError::InvalidPointerEncoding(self.0));
        }
        let mut c = Cursor::with_pos(bytes, *pos);
        let raw = read_format_value(&mut c, self.format(), address_size)?;
        *pos = c.pos;
        self.apply(raw, field_va, bases)
    }

    /// Apply the application bits of this encoding to an already-read raw value.
    pub fn apply(self, raw: u64, field_va: u64, bases: PointerBases) -> Result<u64> {
        if self.is_indirect() {
            return Err(UnwindError::UnsupportedPointerEncoding(self.0));
        }
        match self.application() {
            0x00 => Ok(raw),
            DW_EH_PE_PCREL => Ok(field_va.wrapping_add(raw)),
            DW_EH_PE_TEXTREL => Ok(bases.text.wrapping_add(raw)),
            DW_EH_PE_DATAREL => Ok(bases.data.wrapping_add(raw)),
            DW_EH_PE_FUNCREL => Ok(bases.func.wrapping_add(raw)),
            DW_EH_PE_ALIGNED => Err(UnwindError::UnsupportedPointerEncoding(self.0)),
            app => Err(UnwindError::InvalidPointerEncoding(app)),
        }
    }

    fn decode_range(self, bytes: &[u8], pos: &mut usize, address_size: u8) -> Result<u64> {
        if self.is_omit() {
            return Err(UnwindError::InvalidPointerEncoding(self.0));
        }
        let mut c = Cursor::with_pos(bytes, *pos);
        let raw = read_format_value(&mut c, self.format(), address_size)?;
        *pos = c.pos;
        Ok(raw)
    }
}

fn read_format_value(c: &mut Cursor<'_>, format: u8, address_size: u8) -> Result<u64> {
    match format {
        DW_EH_PE_ABSPTR => match address_size {
            4 => Ok(c.u32("absptr")? as u64),
            8 => c.u64("absptr"),
            other => Err(UnwindError::InvalidAddressSize(other)),
        },
        DW_EH_PE_ULEB128 => c.uleb("uleb128 pointer"),
        DW_EH_PE_UDATA2 => Ok(c.u16("udata2")? as u64),
        DW_EH_PE_UDATA4 => Ok(c.u32("udata4")? as u64),
        DW_EH_PE_UDATA8 => c.u64("udata8"),
        DW_EH_PE_SLEB128 => Ok(c.sleb("sleb128 pointer")? as u64),
        DW_EH_PE_SDATA2 => Ok(c.u16("sdata2")? as i16 as i64 as u64),
        DW_EH_PE_SDATA4 => Ok(c.u32("sdata4")? as i32 as i64 as u64),
        DW_EH_PE_SDATA8 => c.u64("sdata8"),
        other => Err(UnwindError::UnsupportedPointerEncoding(other)),
    }
}

// ---------------------------------------------------------------------------
// CIE / FDE tables
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cie {
    /// Offset of the CIE record within the section.
    pub offset: usize,
    pub version: u8,
    pub augmentation: String,
    pub address_size: u8,
    pub code_alignment_factor: u64,
    pub data_alignment_factor: i64,
    pub return_address_register: u16,
    pub fde_encoding: PointerEncoding,
    pub lsda_encoding: PointerEncoding,
    pub personality: Option<u64>,
    pub is_signal_frame: bool,
    pub has_augmentation_data: bool,
    /// Initial CFA instructions (executed before every FDE program).
    pub instructions: Vec<u8>,
    pub is_eh_frame: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fde {
    /// Offset of the FDE record within the section.
    pub offset: usize,
    pub cie_index: usize,
    pub initial_location: u64,
    pub address_range: u64,
    pub lsda: Option<u64>,
    pub instructions: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnwindInfo {
    pub is_eh_frame: bool,
    pub section_va: u64,
    pub address_size: u8,
    /// Added to FDE addresses at lookup time (used for relocatable `.debug_frame`).
    pub bias: u64,
    pub cies: Vec<Cie>,
    pub fdes: Vec<Fde>,
    pub terminated: bool,
}

#[derive(Debug, Clone, Copy)]
struct RawRecord {
    start: usize,
    id_pos: usize,
    header_end: usize,
    end: usize,
    id: u64,
    is_cie: bool,
}

impl UnwindInfo {
    pub fn parse_eh_frame(bytes: &[u8], section_va: u64) -> Result<Self> {
        Self::parse(bytes, section_va, true, 8, 0)
    }

    pub fn parse_eh_frame_64(bytes: &[u8], section_va: u64, address_size: u8) -> Result<Self> {
        Self::parse(bytes, section_va, true, address_size, 0)
    }

    pub fn parse_debug_frame(bytes: &[u8], section_va: u64) -> Result<Self> {
        Self::parse(bytes, section_va, false, 8, 0)
    }

    pub fn parse_debug_frame_32(bytes: &[u8], section_va: u64) -> Result<Self> {
        Self::parse(bytes, section_va, false, 4, 0)
    }

    /// Parse an unwind section.
    ///
    /// `is_eh_frame` selects `.eh_frame` record semantics (CIE pointer relative
    /// to its own field, CIE id 0) versus `.debug_frame` (CIE pointer is an
    /// absolute section offset, CIE id all-ones). `default_address_size` is
    /// used for CIE versions < 4. `bias` is added to all FDE addresses during
    /// lookup, allowing a `.debug_frame` linked at address 0 to be used for a
    /// module loaded at a runtime base.
    pub fn parse(
        bytes: &[u8],
        section_va: u64,
        is_eh_frame: bool,
        default_address_size: u8,
        bias: u64,
    ) -> Result<Self> {
        let mut records: Vec<RawRecord> = Vec::new();
        let mut p = 0usize;
        let mut terminated = false;
        while p + 4 <= bytes.len() {
            let start = p;
            let first = u32::from_le_bytes([bytes[p], bytes[p + 1], bytes[p + 2], bytes[p + 3]]);
            p += 4;
            if first == 0 {
                terminated = true;
                break;
            }
            let (len, is64) = if first == 0xffff_ffff {
                if p + 8 > bytes.len() {
                    return Err(UnwindError::Truncated { context: "record length", offset: p });
                }
                let l = u64::from_le_bytes([
                    bytes[p], bytes[p + 1], bytes[p + 2], bytes[p + 3], bytes[p + 4], bytes[p + 5],
                    bytes[p + 6], bytes[p + 7],
                ]);
                p += 8;
                (l, true)
            } else {
                (first as u64, false)
            };
            let content_start = p;
            let content_end_u64 = (content_start as u64)
                .checked_add(len)
                .ok_or(UnwindError::InvalidRecordLength { offset: start })?;
            if content_end_u64 > bytes.len() as u64 {
                return Err(UnwindError::Truncated { context: "record body", offset: content_start });
            }
            let content_end = content_end_u64 as usize;
            let id_size = if is64 { 8u64 } else { 4u64 };
            if len < id_size {
                return Err(UnwindError::InvalidRecordLength { offset: start });
            }
            let id_pos = content_start;
            let id = if is64 {
                u64::from_le_bytes([
                    bytes[id_pos], bytes[id_pos + 1], bytes[id_pos + 2], bytes[id_pos + 3],
                    bytes[id_pos + 4], bytes[id_pos + 5], bytes[id_pos + 6], bytes[id_pos + 7],
                ])
            } else {
                u32::from_le_bytes([
                    bytes[id_pos], bytes[id_pos + 1], bytes[id_pos + 2], bytes[id_pos + 3],
                ]) as u64
            };
            let header_end = id_pos + id_size as usize;
            let is_cie = if is_eh_frame {
                id == 0
            } else if is64 {
                id == 0xffff_ffff_ffff_ffff
            } else {
                id == 0xffff_ffff
            };
            records.push(RawRecord { start, id_pos, header_end, end: content_end, id, is_cie });
            p = content_end;
        }

        let bases = PointerBases { text: section_va, data: section_va, func: section_va };

        let mut cies: Vec<Cie> = Vec::new();
        let mut cie_by_offset: HashMap<u64, usize> = HashMap::new();
        for r in records.iter().filter(|r| r.is_cie) {
            let cie = parse_cie(bytes, r, section_va, bases, default_address_size, is_eh_frame)?;
            cie_by_offset.insert(r.start as u64, cies.len());
            cies.push(cie);
        }

        let mut fdes: Vec<Fde> = Vec::new();
        for r in records.iter().filter(|r| !r.is_cie) {
            let cie_offset = if is_eh_frame {
                (r.id_pos as u64).checked_sub(r.id).ok_or(UnwindError::MissingCie {
                    fde_offset: r.start,
                    cie_offset: r.id,
                })?
            } else {
                r.id
            };
            let &cie_index = cie_by_offset.get(&cie_offset).ok_or(UnwindError::MissingCie {
                fde_offset: r.start,
                cie_offset,
            })?;
            let fde = parse_fde(bytes, r, &cies[cie_index], cie_index, section_va, bases)?;
            fdes.push(fde);
        }

        fdes.sort_by_key(|f| f.initial_location);

        Ok(UnwindInfo {
            is_eh_frame,
            section_va,
            address_size: default_address_size,
            bias,
            cies,
            fdes,
            terminated,
        })
    }

    /// Apply a load bias so FDE addresses (looked up as `pc - bias`) match.
    pub fn set_bias(&mut self, bias: u64) {
        self.bias = bias;
    }

    /// Find the FDE whose range contains `pc` (runtime address).
    pub fn fde_index_for_pc(&self, pc: u64) -> Option<usize> {
        self.fde_index_for_link_pc(pc.wrapping_sub(self.bias))
    }

    /// Find the FDE whose range contains `rel`, an address in the section's
    /// link-time address space (runtime PC minus `bias`).
    fn fde_index_for_link_pc(&self, rel: u64) -> Option<usize> {
        let idx = self.fdes.partition_point(|f| f.initial_location <= rel);
        if idx == 0 {
            return None;
        }
        let i = idx - 1;
        let f = &self.fdes[i];
        if rel >= f.initial_location && rel - f.initial_location < f.address_range {
            Some(i)
        } else {
            None
        }
    }

    /// Like [`Self::fde_index_for_pc`] but falls back to `pc - 1` for a return
    /// address that lands exactly on the end of a function's range.
    pub fn fde_index_for_pc_or_prev(&self, pc: u64) -> Option<usize> {
        self.fde_index_for_pc(pc).or_else(|| {
            if pc == 0 {
                None
            } else {
                self.fde_index_for_pc(pc - 1)
            }
        })
    }

    pub fn fde_for_pc(&self, pc: u64) -> Option<&Fde> {
        self.fde_index_for_pc(pc).map(|i| &self.fdes[i])
    }

    pub fn cie_for_fde(&self, fde: &Fde) -> &Cie {
        &self.cies[fde.cie_index]
    }

    /// Evaluate the CFA row in effect at `pc` (runtime address).
    pub fn frame_row_for_pc(&self, pc: u64) -> Result<FrameRow> {
        let rel = pc.wrapping_sub(self.bias);
        let idx = self.fde_index_for_link_pc(rel).ok_or(UnwindError::NoFde(pc))?;
        let fde = &self.fdes[idx];
        let cie = &self.cies[fde.cie_index];
        compute_row(cie, fde, rel, self.section_va)
    }
}

fn parse_cie(
    bytes: &[u8],
    r: &RawRecord,
    section_va: u64,
    bases: PointerBases,
    default_address_size: u8,
    is_eh_frame: bool,
) -> Result<Cie> {
    let mut c = Cursor::with_pos(&bytes[..r.end], r.header_end);
    let version = c.u8("CIE version")?;
    if !(version == 1 || version == 3 || version == 4) {
        return Err(UnwindError::UnsupportedVersion { version });
    }
    let augmentation = c.cstr("CIE augmentation")?;
    let (address_size, segment_selector_size) = if version >= 4 {
        (c.u8("CIE address_size")?, c.u8("CIE segment_selector_size")?)
    } else {
        (default_address_size, 0)
    };
    if segment_selector_size != 0 {
        return Err(UnwindError::UnsupportedAugmentation("segment selector size".into()));
    }
    if address_size != 8 && address_size != 4 {
        return Err(UnwindError::InvalidAddressSize(address_size));
    }
    let code_alignment_factor = c.uleb("CIE code alignment factor")?;
    let data_alignment_factor = c.sleb("CIE data alignment factor")?;
    let ra_raw = if version == 1 {
        c.u8("CIE return address register")? as u64
    } else {
        c.uleb("CIE return address register")?
    };
    if ra_raw > u16::MAX as u64 {
        return Err(UnwindError::InvalidRegister(ra_raw.min(u16::MAX as u64) as u16));
    }
    let return_address_register = ra_raw as u16;

    let mut fde_encoding = PointerEncoding::ABS_PTR;
    let mut lsda_encoding = PointerEncoding::OMIT;
    let mut personality = None;
    let mut is_signal_frame = false;
    let has_augmentation_data = augmentation.starts_with('z');
    if has_augmentation_data {
        let aug_len = c.uleb("CIE augmentation data length")? as usize;
        let data_end = c
            .pos
            .checked_add(aug_len)
            .filter(|&e| e <= r.end)
            .ok_or(UnwindError::Truncated { context: "CIE augmentation data", offset: c.pos })?;
        for ch in augmentation.as_bytes().iter().skip(1) {
            match *ch {
                b'L' => {
                    lsda_encoding = PointerEncoding(c.u8("CIE LSDA encoding")?);
                }
                b'P' => {
                    let enc = PointerEncoding(c.u8("CIE personality encoding")?);
                    let field_va = section_va.wrapping_add(c.pos as u64);
                    let val = enc.decode(bytes, &mut c.pos, field_va, bases, address_size)?;
                    personality = Some(val);
                }
                b'R' => {
                    fde_encoding = PointerEncoding(c.u8("CIE FDE encoding")?);
                }
                b'S' => {
                    is_signal_frame = true;
                }
                other => {
                    return Err(UnwindError::UnsupportedAugmentation(format!(
                        "z{}",
                        other as char
                    )))
                }
            }
        }
        c.pos = data_end;
    } else if !augmentation.is_empty() {
        return Err(UnwindError::UnsupportedAugmentation(augmentation));
    }

    let instructions = bytes[c.pos..r.end].to_vec();
    let _ = is_eh_frame;

    Ok(Cie {
        offset: r.start,
        version,
        augmentation,
        address_size,
        code_alignment_factor,
        data_alignment_factor,
        return_address_register,
        fde_encoding,
        lsda_encoding,
        personality,
        is_signal_frame,
        has_augmentation_data,
        instructions,
        is_eh_frame,
    })
}

fn parse_fde(
    bytes: &[u8],
    r: &RawRecord,
    cie: &Cie,
    cie_index: usize,
    section_va: u64,
    bases: PointerBases,
) -> Result<Fde> {
    let mut c = Cursor::with_pos(&bytes[..r.end], r.header_end);
    let field_va = section_va.wrapping_add(c.pos as u64);
    let initial_location = cie.fde_encoding.decode(bytes, &mut c.pos, field_va, bases, cie.address_size)?;
    let address_range = cie.fde_encoding.decode_range(bytes, &mut c.pos, cie.address_size)?;

    let mut lsda = None;
    if cie.has_augmentation_data {
        let aug_len = c.uleb("FDE augmentation length")? as usize;
        let data_end = c
            .pos
            .checked_add(aug_len)
            .filter(|&e| e <= r.end)
            .ok_or(UnwindError::Truncated { context: "FDE augmentation data", offset: c.pos })?;
        if !cie.lsda_encoding.is_omit() && aug_len > 0 {
            let lv = section_va.wrapping_add(c.pos as u64);
            let val = cie.lsda_encoding.decode(bytes, &mut c.pos, lv, bases, cie.address_size)?;
            lsda = Some(val);
        }
        c.pos = data_end;
    }
    let instructions = bytes[c.pos..r.end].to_vec();
    Ok(Fde { offset: r.start, cie_index, initial_location, address_range, lsda, instructions })
}

// ---------------------------------------------------------------------------
// CFA rules and row evaluation
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CfaRule {
    Undefined,
    RegisterOffset { register: u16, offset: i64 },
    Expression(Vec<u8>),
}

impl Default for CfaRule {
    fn default() -> Self {
        CfaRule::Undefined
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegisterRule {
    Undefined,
    SameValue,
    /// Value is stored in memory at `CFA + offset`.
    Offset(i64),
    /// Value is `CFA + offset`.
    ValOffset(i64),
    /// Value is held in another register.
    Register(u16),
    /// Address of the value is given by a DWARF expression (dereferenced).
    Expression(Vec<u8>),
    /// Value is directly given by a DWARF expression.
    ValExpression(Vec<u8>),
}

impl Default for RegisterRule {
    fn default() -> Self {
        RegisterRule::SameValue
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrameRow {
    pub cfa: CfaRule,
    pub registers: BTreeMap<u16, RegisterRule>,
}

impl Default for FrameRow {
    fn default() -> Self {
        Self { cfa: CfaRule::Undefined, registers: BTreeMap::new() }
    }
}

impl FrameRow {
    /// Rule for a register column; an unmentioned column defaults to `same_value`.
    pub fn register_rule(&self, register: u16) -> RegisterRule {
        self.registers.get(&register).cloned().unwrap_or(RegisterRule::SameValue)
    }
}

fn set_register_rule(row: &mut FrameRow, register: u64, rule: RegisterRule) -> Result<()> {
    if register > u16::MAX as u64 {
        return Err(UnwindError::InvalidRegister(u16::MAX));
    }
    row.registers.insert(register as u16, rule);
    Ok(())
}

fn restore_register_rule(row: &mut FrameRow, initial_row: &FrameRow, register: u16) {
    match initial_row.registers.get(&register) {
        Some(rule) => {
            row.registers.insert(register, rule.clone());
        }
        None => {
            row.registers.insert(register, RegisterRule::SameValue);
        }
    }
}

pub(crate) fn compute_row(
    cie: &Cie,
    fde: &Fde,
    target_pc: u64,
    section_va: u64,
) -> Result<FrameRow> {
    let mut row = FrameRow::default();
    let mut loc = fde.initial_location;
    let mut stack: Vec<(FrameRow, u64)> = Vec::new();
    let empty_initial = FrameRow::default();
    apply_cfa_program(
        cie,
        &cie.instructions,
        &mut row,
        &mut loc,
        &mut stack,
        &empty_initial,
        None,
        section_va,
    )?;
    let initial_row = row.clone();
    loc = fde.initial_location;
    stack.clear();
    apply_cfa_program(
        cie,
        &fde.instructions,
        &mut row,
        &mut loc,
        &mut stack,
        &initial_row,
        Some(target_pc),
        section_va,
    )?;
    Ok(row)
}

#[allow(clippy::too_many_arguments)]
fn apply_cfa_program(
    cie: &Cie,
    code: &[u8],
    row: &mut FrameRow,
    loc: &mut u64,
    stack: &mut Vec<(FrameRow, u64)>,
    initial_row: &FrameRow,
    target_pc: Option<u64>,
    section_va: u64,
) -> Result<()> {
    let bases = PointerBases { text: section_va, data: section_va, func: section_va };
    let mut c = Cursor::new(code);
    while !c.eof() {
        if let Some(t) = target_pc {
            if *loc > t {
                break;
            }
        }
        let op = c.u8("CFA instruction")?;
        match op {
            0x00 => {}
            0x01 => {
                // DW_CFA_set_loc
                let field_va = section_va.wrapping_add(c.pos as u64);
                let new_loc =
                    cie.fde_encoding.decode(code, &mut c.pos, field_va, bases, cie.address_size)?;
                *loc = new_loc;
            }
            0x02 => {
                let d = c.u8("advance_loc1")? as u64 * cie.code_alignment_factor;
                if !advance_location(loc, d, target_pc) {
                    break;
                }
            }
            0x03 => {
                let d = c.u16("advance_loc2")? as u64 * cie.code_alignment_factor;
                if !advance_location(loc, d, target_pc) {
                    break;
                }
            }
            0x04 => {
                let d = c.u32("advance_loc4")? as u64 * cie.code_alignment_factor;
                if !advance_location(loc, d, target_pc) {
                    break;
                }
            }
            0x05 => {
                let reg = c.uleb("offset_extended register")?;
                let factored = c.uleb("offset_extended offset")? as i64;
                set_register_rule(
                    row,
                    reg,
                    RegisterRule::Offset(factored * cie.data_alignment_factor),
                )?;
            }
            0x06 => {
                let reg = c.uleb("restore_extended register")? as u16;
                restore_register_rule(row, initial_row, reg);
            }
            0x07 => {
                let reg = c.uleb("undefined register")?;
                set_register_rule(row, reg, RegisterRule::Undefined)?;
            }
            0x08 => {
                let reg = c.uleb("same_value register")?;
                set_register_rule(row, reg, RegisterRule::SameValue)?;
            }
            0x09 => {
                let reg = c.uleb("register register")?;
                let reg2 = c.uleb("register source")? as u16;
                set_register_rule(row, reg, RegisterRule::Register(reg2))?;
            }
            0x0a => {
                // DW_CFA_remember_state
                stack.push((row.clone(), *loc));
            }
            0x0b => {
                // DW_CFA_restore_state
                if let Some((saved_row, saved_loc)) = stack.pop() {
                    *row = saved_row;
                    *loc = saved_loc;
                }
            }
            0x0c => {
                let reg = c.uleb("def_cfa register")? as u16;
                let offset = c.uleb("def_cfa offset")? as i64;
                row.cfa = CfaRule::RegisterOffset { register: reg, offset };
            }
            0x0d => {
                let reg = c.uleb("def_cfa_register register")? as u16;
                match &mut row.cfa {
                    CfaRule::RegisterOffset { register, .. } => *register = reg,
                    _ => {
                        return Err(UnwindError::InvalidCfaUpdate(
                            "def_cfa_register requires a register-offset CFA",
                        ))
                    }
                }
            }
            0x0e => {
                let offset = c.uleb("def_cfa_offset offset")? as i64;
                match &mut row.cfa {
                    CfaRule::RegisterOffset { offset: cur, .. } => *cur = offset,
                    _ => {
                        return Err(UnwindError::InvalidCfaUpdate(
                            "def_cfa_offset requires a register-offset CFA",
                        ))
                    }
                }
            }
            0x0f => {
                let n = c.uleb("def_cfa_expression length")? as usize;
                let expr = c.take(n, "def_cfa_expression")?.to_vec();
                row.cfa = CfaRule::Expression(expr);
            }
            0x10 => {
                let reg = c.uleb("expression register")?;
                let n = c.uleb("expression length")? as usize;
                let expr = c.take(n, "expression")?.to_vec();
                set_register_rule(row, reg, RegisterRule::Expression(expr))?;
            }
            0x11 => {
                let reg = c.uleb("offset_extended_sf register")?;
                let factored = c.sleb("offset_extended_sf offset")?;
                set_register_rule(
                    row,
                    reg,
                    RegisterRule::Offset(factored * cie.data_alignment_factor),
                )?;
            }
            0x12 => {
                let reg = c.uleb("def_cfa_sf register")? as u16;
                let factored = c.sleb("def_cfa_sf offset")?;
                row.cfa = CfaRule::RegisterOffset {
                    register: reg,
                    offset: factored * cie.data_alignment_factor,
                };
            }
            0x13 => {
                let factored = c.sleb("def_cfa_offset_sf offset")?;
                match &mut row.cfa {
                    CfaRule::RegisterOffset { offset: cur, .. } => {
                        *cur = factored * cie.data_alignment_factor
                    }
                    _ => {
                        return Err(UnwindError::InvalidCfaUpdate(
                            "def_cfa_offset_sf requires a register-offset CFA",
                        ))
                    }
                }
            }
            0x14 => {
                let reg = c.uleb("val_offset register")?;
                let factored = c.uleb("val_offset offset")? as i64;
                set_register_rule(
                    row,
                    reg,
                    RegisterRule::ValOffset(factored * cie.data_alignment_factor),
                )?;
            }
            0x15 => {
                let reg = c.uleb("val_offset_sf register")?;
                let factored = c.sleb("val_offset_sf offset")?;
                set_register_rule(
                    row,
                    reg,
                    RegisterRule::ValOffset(factored * cie.data_alignment_factor),
                )?;
            }
            0x16 => {
                let reg = c.uleb("val_expression register")?;
                let n = c.uleb("val_expression length")? as usize;
                let expr = c.take(n, "val_expression")?.to_vec();
                set_register_rule(row, reg, RegisterRule::ValExpression(expr))?;
            }
            0x2d => {
                // DW_CFA_GNU_window_save / DW_CFA_AARCH64_negate_ra_state: no unwinding effect.
            }
            0x2e => {
                // DW_CFA_GNU_args_size: stack argument size, not needed for frame walking.
                let _ = c.uleb("GNU_args_size")?;
            }
            0x2f => {
                // DW_CFA_GNU_negative_offset_extended
                let reg = c.uleb("negative_offset_extended register")?;
                let factored = c.uleb("negative_offset_extended offset")? as i64;
                set_register_rule(
                    row,
                    reg,
                    RegisterRule::Offset(-(factored * cie.data_alignment_factor)),
                )?;
            }
            0x40..=0x7f => {
                let delta = (op & 0x3f) as u64 * cie.code_alignment_factor;
                if !advance_location(loc, delta, target_pc) {
                    break;
                }
            }
            0x80..=0xbf => {
                let reg = (op & 0x3f) as u64;
                let factored = c.uleb("offset offset")? as i64;
                set_register_rule(
                    row,
                    reg,
                    RegisterRule::Offset(factored * cie.data_alignment_factor),
                )?;
            }
            0xc0..=0xff => {
                let reg = (op & 0x3f) as u16;
                restore_register_rule(row, initial_row, reg);
            }
            other => return Err(UnwindError::UnsupportedCfaOpcode(other)),
        }
    }
    Ok(())
}

fn advance_location(loc: &mut u64, delta: u64, target_pc: Option<u64>) -> bool {
    let new_loc = loc.wrapping_add(delta);
    if let Some(t) = target_pc {
        if new_loc > t {
            return false;
        }
    }
    *loc = new_loc;
    true
}

// ---------------------------------------------------------------------------
// Register snapshots
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Registers {
    pub x: [u64; 31],
    pub sp: u64,
    pub pc: u64,
}

impl Default for Registers {
    fn default() -> Self {
        Self::new()
    }
}

impl Registers {
    pub fn new() -> Self {
        Self { x: [0u64; 31], sp: 0, pc: 0 }
    }

    /// Snapshot the architectural state of a JIT CPU.
    pub fn from_cpu(cpu: &Arm64CpuState) -> Self {
        Self { x: cpu.x, sp: cpu.sp, pc: cpu.pc }
    }

    /// Write this snapshot back into a JIT CPU state.
    pub fn apply_to_cpu(&self, cpu: &mut Arm64CpuState) {
        cpu.x = self.x;
        cpu.sp = self.sp;
        cpu.pc = self.pc;
    }

    /// Read a DWARF register number (0..=30 = x0..x30, 31 = sp, 32 = pc).
    pub fn get(&self, register: u16) -> Option<u64> {
        match register {
            0..=30 => Some(self.x[register as usize]),
            AARCH64_REG_SP => Some(self.sp),
            AARCH64_REG_PC => Some(self.pc),
            _ => None,
        }
    }

    /// Write a DWARF register number; returns false for unsupported columns.
    pub fn set(&mut self, register: u16, value: u64) -> bool {
        match register {
            0..=30 => {
                self.x[register as usize] = value;
                true
            }
            AARCH64_REG_SP => {
                self.sp = value;
                true
            }
            AARCH64_REG_PC => {
                self.pc = value;
                true
            }
            _ => false,
        }
    }

    pub fn lr(&self) -> u64 {
        self.x[AARCH64_REG_X30 as usize]
    }

    pub fn fp(&self) -> u64 {
        self.x[AARCH64_REG_X29 as usize]
    }
}

// ---------------------------------------------------------------------------
// DWARF expression evaluator (subset)
// ---------------------------------------------------------------------------

/// Source of guest memory for unwinding (CFA expressions and saved registers).
pub trait MemoryReader {
    /// Read exactly `out.len()` bytes at `va`; return false on a fault.
    fn read_at(&self, va: u64, out: &mut [u8]) -> bool;
}

impl MemoryReader for GuestMemory {
    fn read_at(&self, va: u64, out: &mut [u8]) -> bool {
        GuestMemory::read_bytes(self, va, out).is_ok()
    }
}

impl<T: MemoryReader + ?Sized> MemoryReader for &T {
    fn read_at(&self, va: u64, out: &mut [u8]) -> bool {
        (**self).read_at(va, out)
    }
}

fn read_u64_mem(mem: &dyn MemoryReader, va: u64) -> Result<u64> {
    let mut buf = [0u8; 8];
    if !mem.read_at(va, &mut buf) {
        return Err(UnwindError::MemoryFault { address: va, size: 8 });
    }
    Ok(u64::from_le_bytes(buf))
}

fn read_sized_mem(mem: &dyn MemoryReader, va: u64, size: usize) -> Result<u64> {
    if size == 0 || size > 8 {
        return Err(UnwindError::InvalidExpression("DW_OP_deref_size out of range"));
    }
    let mut buf = [0u8; 8];
    if !mem.read_at(va, &mut buf[..size]) {
        return Err(UnwindError::MemoryFault { address: va, size });
    }
    Ok(u64::from_le_bytes(buf))
}

fn pop_stack(stack: &mut Vec<u64>) -> Result<u64> {
    stack.pop().ok_or(UnwindError::ExpressionStackUnderflow)
}

/// Evaluate a DWARF location expression and return the top of stack.
///
/// Supports the stack/arithmetic/register/deref subset emitted by compilers
/// for CFA and register expressions (`breg`, `reg`, `deref`, constants,
/// arithmetic, comparisons and branch ops).
pub fn eval_expression(
    expr: &[u8],
    regs: &Registers,
    cfa: Option<u64>,
    mem: &dyn MemoryReader,
) -> Result<u64> {
    let mut stack: Vec<u64> = Vec::new();
    let mut c = Cursor::new(expr);
    while !c.eof() {
        let op = c.u8("expression opcode")?;
        match op {
            0x03 => {
                // DW_OP_addr
                let a = c.u64("DW_OP_addr")?;
                stack.push(a);
            }
            0x06 => {
                // DW_OP_deref
                let addr = pop_stack(&mut stack)?;
                stack.push(read_u64_mem(mem, addr)?);
            }
            0x08 => stack.push(c.u8("DW_OP_const1u")? as u64),
            0x09 => stack.push(c.u8("DW_OP_const1s")? as i8 as i64 as u64),
            0x0a => stack.push(c.u16("DW_OP_const2u")? as u64),
            0x0b => stack.push(c.u16("DW_OP_const2s")? as i16 as i64 as u64),
            0x0c => stack.push(c.u32("DW_OP_const4u")? as u64),
            0x0d => stack.push(c.u32("DW_OP_const4s")? as i32 as i64 as u64),
            0x0e => stack.push(c.u64("DW_OP_const8u")?),
            0x0f => stack.push(c.u64("DW_OP_const8s")?),
            0x10 => stack.push(c.uleb("DW_OP_constu")?),
            0x11 => stack.push(c.sleb("DW_OP_consts")? as u64),
            0x12 => {
                // DW_OP_dup
                let top = *stack.last().ok_or(UnwindError::ExpressionStackUnderflow)?;
                stack.push(top);
            }
            0x13 => {
                // DW_OP_drop
                pop_stack(&mut stack)?;
            }
            0x14 => {
                // DW_OP_over
                if stack.len() < 2 {
                    return Err(UnwindError::ExpressionStackUnderflow);
                }
                let v = stack[stack.len() - 2];
                stack.push(v);
            }
            0x15 => {
                // DW_OP_pick
                let idx = c.u8("DW_OP_pick")? as usize;
                if idx >= stack.len() {
                    return Err(UnwindError::InvalidExpression("DW_OP_pick out of range"));
                }
                let v = stack[stack.len() - 1 - idx];
                stack.push(v);
            }
            0x16 => {
                // DW_OP_swap
                let len = stack.len();
                if len < 2 {
                    return Err(UnwindError::ExpressionStackUnderflow);
                }
                stack.swap(len - 1, len - 2);
            }
            0x17 => {
                // DW_OP_rot
                let len = stack.len();
                if len < 3 {
                    return Err(UnwindError::ExpressionStackUnderflow);
                }
                let c_top = stack[len - 1];
                let b = stack[len - 2];
                let a = stack[len - 3];
                stack[len - 3] = c_top;
                stack[len - 2] = a;
                stack[len - 1] = b;
            }
            0x1a => {
                let (a, b) = (pop_stack(&mut stack)?, pop_stack(&mut stack)?);
                stack.push(a & b);
            }
            0x1b => {
                let (a, b) = (pop_stack(&mut stack)?, pop_stack(&mut stack)?);
                if a == 0 {
                    return Err(UnwindError::InvalidExpression("division by zero"));
                }
                stack.push(b / a);
            }
            0x1c => {
                let (a, b) = (pop_stack(&mut stack)?, pop_stack(&mut stack)?);
                stack.push(b.wrapping_sub(a));
            }
            0x1d => {
                let (a, b) = (pop_stack(&mut stack)?, pop_stack(&mut stack)?);
                if a == 0 {
                    return Err(UnwindError::InvalidExpression("modulo by zero"));
                }
                stack.push(b % a);
            }
            0x1e => {
                let (a, b) = (pop_stack(&mut stack)?, pop_stack(&mut stack)?);
                stack.push(a.wrapping_mul(b));
            }
            0x1f => {
                let a = pop_stack(&mut stack)?;
                stack.push((a as i64).wrapping_neg() as u64);
            }
            0x20 => {
                let a = pop_stack(&mut stack)?;
                stack.push(!a);
            }
            0x21 => {
                let (a, b) = (pop_stack(&mut stack)?, pop_stack(&mut stack)?);
                stack.push(a | b);
            }
            0x22 => {
                let (a, b) = (pop_stack(&mut stack)?, pop_stack(&mut stack)?);
                stack.push(a.wrapping_add(b));
            }
            0x23 => {
                // DW_OP_plus_uconst
                let v = c.uleb("DW_OP_plus_uconst")?;
                let a = pop_stack(&mut stack)?;
                stack.push(a.wrapping_add(v));
            }
            0x24 => {
                let (a, b) = (pop_stack(&mut stack)?, pop_stack(&mut stack)?);
                stack.push(b.wrapping_shl((a & 63) as u32));
            }
            0x25 => {
                let (a, b) = (pop_stack(&mut stack)?, pop_stack(&mut stack)?);
                stack.push(b.wrapping_shr((a & 63) as u32));
            }
            0x26 => {
                let (a, b) = (pop_stack(&mut stack)?, pop_stack(&mut stack)?);
                stack.push(((b as i64).wrapping_shr((a & 63) as u32)) as u64);
            }
            0x27 => {
                let (a, b) = (pop_stack(&mut stack)?, pop_stack(&mut stack)?);
                stack.push(a ^ b);
            }
            0x28 => {
                // DW_OP_bra
                let off = c.u16("DW_OP_bra")? as i16 as i64;
                let cond = pop_stack(&mut stack)?;
                if cond != 0 {
                    branch_relative(&mut c, off)?;
                }
            }
            0x29..=0x2e => {
                let (a, b) = (pop_stack(&mut stack)?, pop_stack(&mut stack)?);
                let cond = match op {
                    0x29 => a == b,
                    0x2a => b >= a,
                    0x2b => b > a,
                    0x2c => b <= a,
                    0x2d => b < a,
                    _ => a != b,
                };
                stack.push(cond as u64);
            }
            0x2f => {
                // DW_OP_skip
                let off = c.u16("DW_OP_skip")? as i16 as i64;
                branch_relative(&mut c, off)?;
            }
            0x30..=0x4f => stack.push((op - 0x30) as u64),
            0x50..=0x6f => {
                let reg = (op - 0x50) as u16;
                stack.push(regs.get(reg).ok_or(UnwindError::InvalidRegister(reg))?);
            }
            0x70..=0x8f => {
                let reg = (op - 0x70) as u16;
                let off = c.sleb("DW_OP_breg")?;
                let base = regs.get(reg).ok_or(UnwindError::InvalidRegister(reg))?;
                stack.push(base.wrapping_add(off as u64));
            }
            0x90 => {
                // DW_OP_regx
                let reg = c.uleb("DW_OP_regx")? as u16;
                stack.push(regs.get(reg).ok_or(UnwindError::InvalidRegister(reg))?);
            }
            0x91 => {
                // DW_OP_fbreg
                let off = c.sleb("DW_OP_fbreg")?;
                let base = cfa.ok_or(UnwindError::InvalidExpression(
                    "DW_OP_fbreg requires a computed CFA",
                ))?;
                stack.push(base.wrapping_add(off as u64));
            }
            0x92 => {
                // DW_OP_bregx
                let reg = c.uleb("DW_OP_bregx register")? as u16;
                let off = c.sleb("DW_OP_bregx offset")?;
                let base = regs.get(reg).ok_or(UnwindError::InvalidRegister(reg))?;
                stack.push(base.wrapping_add(off as u64));
            }
            0x94 => {
                // DW_OP_deref_size
                let size = c.u8("DW_OP_deref_size")? as usize;
                let addr = pop_stack(&mut stack)?;
                stack.push(read_sized_mem(mem, addr, size)?);
            }
            0x96 => {}
            0x9c => {
                // DW_OP_call_frame_cfa
                let v = cfa.ok_or(UnwindError::InvalidExpression(
                    "DW_OP_call_frame_cfa requires a computed CFA",
                ))?;
                stack.push(v);
            }
            0x9f => {
                // DW_OP_stack_value
            }
            other => return Err(UnwindError::UnsupportedExpressionOpcode(other)),
        }
    }
    stack.last().copied().ok_or(UnwindError::ExpressionStackUnderflow)
}

fn branch_relative(c: &mut Cursor<'_>, offset: i64) -> Result<()> {
    let target = c.pos as i64 + offset;
    if target < 0 || target as usize > c.bytes.len() {
        return Err(UnwindError::InvalidExpression("branch target out of range"));
    }
    c.pos = target as usize;
    Ok(())
}

fn eval_register_rule(
    rule: &RegisterRule,
    register: u16,
    cfa: u64,
    regs: &Registers,
    mem: &dyn MemoryReader,
) -> Result<Option<u64>> {
    match rule {
        RegisterRule::Undefined => Ok(None),
        RegisterRule::SameValue => {
            Ok(Some(regs.get(register).ok_or(UnwindError::InvalidRegister(register))?))
        }
        RegisterRule::Offset(offset) => Ok(Some(read_u64_mem(
            mem,
            cfa.wrapping_add(*offset as u64),
        )?)),
        RegisterRule::ValOffset(offset) => Ok(Some(cfa.wrapping_add(*offset as u64))),
        RegisterRule::Register(other) => {
            Ok(Some(regs.get(*other).ok_or(UnwindError::InvalidRegister(*other))?))
        }
        RegisterRule::Expression(expr) => {
            let addr = eval_expression(expr, regs, Some(cfa), mem)?;
            Ok(Some(read_u64_mem(mem, addr)?))
        }
        RegisterRule::ValExpression(expr) => {
            Ok(Some(eval_expression(expr, regs, Some(cfa), mem)?))
        }
    }
}

// ---------------------------------------------------------------------------
// Unwind context and frame walking
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct UnwindModule {
    pub name: String,
    pub base_va: u64,
    pub info: UnwindInfo,
}

/// Result of matching a PC against the registered modules.
#[derive(Debug, Clone, Copy)]
pub struct FdeMatch<'a> {
    pub module_index: usize,
    pub module_name: &'a str,
    pub fde_index: usize,
    pub fde: &'a Fde,
    pub cie: &'a Cie,
    /// PC used to select the FDE (maybe `pc - 1`).
    pub lookup_pc: u64,
    /// `lookup_pc` adjusted by the module's link bias.
    pub link_pc: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnwindStep {
    pub cfa: u64,
    /// Recovered caller registers; `None` when the return-address column is undefined.
    pub caller: Option<Registers>,
    pub return_address: Option<u64>,
    pub fde_offset: usize,
    pub cie_offset: usize,
    pub fde_index: usize,
    pub module_index: usize,
    pub is_signal_frame: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnwindFrame {
    pub pc: u64,
    pub sp: u64,
    /// Canonical frame address, or `None` when no unwind info covered this PC.
    pub cfa: Option<u64>,
    pub fde_offset: Option<usize>,
    pub cie_offset: Option<usize>,
    pub fde_index: Option<usize>,
    pub module_index: Option<usize>,
    pub is_signal_frame: bool,
    pub registers: Registers,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StopReason {
    /// The recovered return address was zero.
    ReturnAddressZero,
    /// The return-address register column had an `undefined` rule.
    UndefinedReturnAddress,
    /// No FDE covers the PC; the frame is recorded with `cfa: None`.
    NoUnwindInfo(u64),
    /// The recovered return address matched a configured stop PC.
    StopPc(u64),
    /// The frame limit was reached.
    MaxFrames,
    /// The chain revisited a (pc, sp) pair.
    Cycle,
    /// Unwinding stopped on a malformed table or memory fault.
    Error(UnwindError),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnwindChain {
    pub frames: Vec<UnwindFrame>,
    pub stop_reason: StopReason,
}

impl UnwindChain {
    pub fn pcs(&self) -> Vec<u64> {
        self.frames.iter().map(|f| f.pc).collect()
    }

    pub fn depth(&self) -> usize {
        self.frames.len()
    }
}

pub struct UnwindContext {
    modules: Vec<UnwindModule>,
    stop_pcs: Vec<u64>,
    max_frames: usize,
}

impl Default for UnwindContext {
    fn default() -> Self {
        Self::new()
    }
}

impl UnwindContext {
    pub fn new() -> Self {
        Self { modules: Vec::new(), stop_pcs: Vec::new(), max_frames: 64 }
    }

    /// Set the default frame limit used by [`Self::unwind`].
    pub fn with_max_frames(mut self, max_frames: usize) -> Self {
        self.max_frames = max_frames;
        self
    }

    /// Stop the walk before pushing a frame whose PC equals `pc`
    /// (for example [`crate::memory::EXIT_SENTINEL_VA`]).
    pub fn add_stop_pc(&mut self, pc: u64) {
        self.stop_pcs.push(pc);
    }

    pub fn modules(&self) -> &[UnwindModule] {
        &self.modules
    }

    /// Register an already-parsed unwind table for a module.
    pub fn add_info(&mut self, name: &str, base_va: u64, info: UnwindInfo) -> usize {
        self.modules.push(UnwindModule { name: name.to_string(), base_va, info });
        self.modules.len() - 1
    }

    /// Register raw `.eh_frame` bytes that live at `eh_frame_va` in guest memory.
    pub fn add_eh_frame(
        &mut self,
        name: &str,
        base_va: u64,
        bytes: &[u8],
        eh_frame_va: u64,
    ) -> Result<usize> {
        let info = UnwindInfo::parse_eh_frame(bytes, eh_frame_va)?;
        Ok(self.add_info(name, base_va, info))
    }

    /// Register raw `.debug_frame` bytes linked at `section_va` and loaded at
    /// `bias` above their link addresses.
    pub fn add_debug_frame(
        &mut self,
        name: &str,
        base_va: u64,
        bytes: &[u8],
        section_va: u64,
        bias: u64,
    ) -> Result<usize> {
        let mut info = UnwindInfo::parse_debug_frame(bytes, section_va)?;
        info.set_bias(bias);
        Ok(self.add_info(name, base_va, info))
    }

    /// Register a module from an ELF64 image already mapped in guest memory at
    /// `base_va`. Locates `.eh_frame` via `PT_GNU_EH_FRAME`/`.eh_frame_hdr` and
    /// reads the records directly from guest memory.
    pub fn add_guest_elf(
        &mut self,
        name: &str,
        base_va: u64,
        mem: &GuestMemory,
    ) -> Result<usize> {
        let eh_frame_va = locate_guest_eh_frame(base_va, mem)?;
        let mut bytes: Vec<u8> = Vec::new();
        let mut va = eh_frame_va;
        loop {
            let mut len_buf = [0u8; 4];
            if !mem.read_at(va, &mut len_buf) {
                break;
            }
            let first = u32::from_le_bytes(len_buf);
            if first == 0 {
                break;
            }
            let total: u64 = if first == 0xffff_ffff {
                let mut ext = [0u8; 8];
                if !mem.read_at(va.wrapping_add(4), &mut ext) {
                    break;
                }
                let l = u64::from_le_bytes(ext);
                match 12u64.checked_add(l) {
                    Some(t) => t,
                    None => return Err(UnwindError::EhFrameTooLarge),
                }
            } else {
                4u64 + first as u64
            };
            let total_usize = total as usize;
            if total_usize > MAX_EH_FRAME_BYTES
                || bytes.len().saturating_add(total_usize) > MAX_EH_FRAME_BYTES
            {
                return Err(UnwindError::EhFrameTooLarge);
            }
            let mut record = vec![0u8; total_usize];
            if !mem.read_at(va, &mut record) {
                break;
            }
            bytes.extend_from_slice(&record);
            va = va.wrapping_add(total);
        }
        if bytes.is_empty() {
            return Err(UnwindError::NoEhFrame { base_va });
        }
        let info = UnwindInfo::parse_eh_frame(&bytes, eh_frame_va)?;
        Ok(self.add_info(name, base_va, info))
    }

    /// Match `pc` against all registered modules, falling back to `pc - 1`.
    pub fn find_fde(&self, pc: u64) -> Option<FdeMatch<'_>> {
        self.find_fde_exact(pc).or_else(|| {
            if pc == 0 {
                None
            } else {
                self.find_fde_exact(pc - 1)
            }
        })
    }

    fn find_fde_exact(&self, pc: u64) -> Option<FdeMatch<'_>> {
        for (module_index, module) in self.modules.iter().enumerate() {
            let link_pc = pc.wrapping_sub(module.info.bias);
            if let Some(fde_index) = module.info.fde_index_for_link_pc(link_pc) {
                let fde = &module.info.fdes[fde_index];
                let cie = &module.info.cies[fde.cie_index];
                return Some(FdeMatch {
                    module_index,
                    module_name: &module.name,
                    fde_index,
                    fde,
                    cie,
                    lookup_pc: pc,
                    link_pc,
                });
            }
        }
        None
    }

    /// Compute the caller of the frame described by `regs`.
    ///
    /// Returns an error when the PC has no FDE, the CFA rule is unusable, or a
    /// required memory read faults. `caller == None` means the return-address
    /// column is `undefined` (the end of the chain).
    pub fn step(&self, regs: &Registers, mem: &dyn MemoryReader) -> Result<UnwindStep> {
        let m = self.find_fde(regs.pc).ok_or(UnwindError::NoFde(regs.pc))?;
        let module = &self.modules[m.module_index];
        let row = compute_row(m.cie, m.fde, m.link_pc, module.info.section_va)?;

        let cfa = match &row.cfa {
            CfaRule::Undefined => return Err(UnwindError::UndefinedCfa { pc: regs.pc }),
            CfaRule::RegisterOffset { register, offset } => {
                let base = regs.get(*register).ok_or(UnwindError::InvalidRegister(*register))?;
                base.wrapping_add(*offset as u64)
            }
            CfaRule::Expression(expr) => eval_expression(expr, regs, None, mem)?,
        };

        let ra_register = m.cie.return_address_register;
        let ra_rule = row.register_rule(ra_register);
        let return_address = eval_register_rule(&ra_rule, ra_register, cfa, regs, mem)?;

        let caller = match return_address {
            None => None,
            Some(ra) => {
                let mut caller = regs.clone();
                for (&register, rule) in &row.registers {
                    if register == ra_register {
                        continue;
                    }
                    match eval_register_rule(rule, register, cfa, regs, mem)? {
                        Some(value) => {
                            caller.set(register, value);
                        }
                        None => {
                            caller.set(register, 0);
                        }
                    }
                }
                caller.set(ra_register, ra);
                caller.pc = ra;
                caller.sp = cfa;
                Some(caller)
            }
        };

        Ok(UnwindStep {
            cfa,
            caller,
            return_address,
            fde_offset: m.fde.offset,
            cie_offset: m.cie.offset,
            fde_index: m.fde_index,
            module_index: m.module_index,
            is_signal_frame: m.cie.is_signal_frame,
        })
    }

    /// Walk the call frame chain using the context's configured frame limit.
    pub fn unwind(&self, regs: &Registers, mem: &dyn MemoryReader) -> UnwindChain {
        self.unwind_max(regs, mem, self.max_frames)
    }

    /// Walk the call frame chain, collecting at most `max_frames` frames.
    pub fn unwind_max(
        &self,
        regs: &Registers,
        mem: &dyn MemoryReader,
        max_frames: usize,
    ) -> UnwindChain {
        let mut frames: Vec<UnwindFrame> = Vec::new();
        let mut stop_reason = StopReason::MaxFrames;
        let mut current = regs.clone();
        let mut seen: Vec<(u64, u64)> = vec![(current.pc, current.sp)];
        if max_frames == 0 {
            return UnwindChain { frames, stop_reason };
        }
        loop {
            match self.step(&current, mem) {
                Ok(step) => {
                    frames.push(UnwindFrame {
                        pc: current.pc,
                        sp: current.sp,
                        cfa: Some(step.cfa),
                        fde_offset: Some(step.fde_offset),
                        cie_offset: Some(step.cie_offset),
                        fde_index: Some(step.fde_index),
                        module_index: Some(step.module_index),
                        is_signal_frame: step.is_signal_frame,
                        registers: current.clone(),
                    });
                    match step.caller {
                        None => {
                            stop_reason = StopReason::UndefinedReturnAddress;
                            break;
                        }
                        Some(caller) => {
                            let next_pc = caller.pc;
                            if next_pc == 0 {
                                stop_reason = StopReason::ReturnAddressZero;
                                break;
                            }
                            if self.stop_pcs.contains(&next_pc) {
                                stop_reason = StopReason::StopPc(next_pc);
                                break;
                            }
                            if seen.contains(&(caller.pc, caller.sp)) {
                                stop_reason = StopReason::Cycle;
                                break;
                            }
                            if frames.len() >= max_frames {
                                stop_reason = StopReason::MaxFrames;
                                break;
                            }
                            seen.push((caller.pc, caller.sp));
                            current = caller;
                        }
                    }
                }
                Err(UnwindError::NoFde(pc)) => {
                    frames.push(UnwindFrame {
                        pc: current.pc,
                        sp: current.sp,
                        cfa: None,
                        fde_offset: None,
                        cie_offset: None,
                        fde_index: None,
                        module_index: None,
                        is_signal_frame: false,
                        registers: current.clone(),
                    });
                    stop_reason = StopReason::NoUnwindInfo(pc);
                    break;
                }
                Err(err) => {
                    stop_reason = StopReason::Error(err);
                    break;
                }
            }
        }
        UnwindChain { frames, stop_reason }
    }

    /// Walk the chain starting from a JIT CPU state.
    pub fn unwind_cpu(&self, cpu: &Arm64CpuState, mem: &dyn MemoryReader) -> UnwindChain {
        self.unwind(&Registers::from_cpu(cpu), mem)
    }

    /// Walk the chain from a JIT CPU state with an explicit frame limit.
    pub fn unwind_cpu_max(
        &self,
        cpu: &Arm64CpuState,
        mem: &dyn MemoryReader,
        max_frames: usize,
    ) -> UnwindChain {
        self.unwind_max(&Registers::from_cpu(cpu), mem, max_frames)
    }
}

/// Locate the `.eh_frame` virtual address of an ELF64 image mapped at
/// `base_va` using its `PT_GNU_EH_FRAME` program header and `.eh_frame_hdr`.
pub fn locate_guest_eh_frame(base_va: u64, mem: &GuestMemory) -> Result<u64> {
    let mut hdr = [0u8; 64];
    if !mem.read_at(base_va, &mut hdr) {
        return Err(UnwindError::InvalidElf { base_va, reason: "cannot read ELF header" });
    }
    if &hdr[0..4] != b"\x7fELF" {
        return Err(UnwindError::InvalidElf { base_va, reason: "bad ELF magic" });
    }
    if hdr[4] != 2 || hdr[5] != 1 {
        return Err(UnwindError::InvalidElf {
            base_va,
            reason: "expected ELF64 little-endian",
        });
    }
    let e_phoff = u64::from_le_bytes([
        hdr[32], hdr[33], hdr[34], hdr[35], hdr[36], hdr[37], hdr[38], hdr[39],
    ]);
    let e_phentsize = u16::from_le_bytes([hdr[54], hdr[55]]) as u64;
    let e_phnum = u16::from_le_bytes([hdr[56], hdr[57]]) as u64;
    if e_phentsize < 56 {
        return Err(UnwindError::InvalidElf { base_va, reason: "bad e_phentsize" });
    }
    let mut eh_frame_hdr_va: Option<u64> = None;
    let mut load_limit: Option<u64> = None;
    for i in 0..e_phnum {
        let ph_va = base_va
            .wrapping_add(e_phoff)
            .wrapping_add(i.wrapping_mul(e_phentsize));
        let mut ph = [0u8; 56];
        if !mem.read_at(ph_va, &mut ph) {
            return Err(UnwindError::InvalidElf { base_va, reason: "cannot read program header" });
        }
        let p_type = u32::from_le_bytes([ph[0], ph[1], ph[2], ph[3]]);
        let p_vaddr = u64::from_le_bytes([
            ph[16], ph[17], ph[18], ph[19], ph[20], ph[21], ph[22], ph[23],
        ]);
        let p_memsz = u64::from_le_bytes([
            ph[40], ph[41], ph[42], ph[43], ph[44], ph[45], ph[46], ph[47],
        ]);
        if p_type == PT_GNU_EH_FRAME {
            eh_frame_hdr_va = Some(base_va.wrapping_add(p_vaddr));
        } else if p_type == PT_LOAD {
            let end = base_va.wrapping_add(p_vaddr).wrapping_add(p_memsz);
            load_limit = Some(load_limit.map_or(end, |cur: u64| cur.max(end)));
        }
    }
    let _ = load_limit;
    let eh_frame_hdr_va = eh_frame_hdr_va.ok_or(UnwindError::NoEhFrame { base_va })?;
    let mut hh = [0u8; 16];
    if !mem.read_at(eh_frame_hdr_va, &mut hh) {
        return Err(UnwindError::InvalidElf {
            base_va,
            reason: "cannot read .eh_frame_hdr",
        });
    }
    if hh[0] != 1 {
        return Err(UnwindError::InvalidElf {
            base_va,
            reason: "unsupported .eh_frame_hdr version",
        });
    }
    let eh_frame_ptr_enc = PointerEncoding(hh[1]);
    if eh_frame_ptr_enc.is_omit() {
        return Err(UnwindError::NoEhFrame { base_va });
    }
    let bases = PointerBases { text: eh_frame_hdr_va, data: eh_frame_hdr_va, func: eh_frame_hdr_va };
    let mut pos = 4usize;
    let eh_frame_va = eh_frame_ptr_enc.decode(&hh, &mut pos, eh_frame_hdr_va.wrapping_add(4), bases, 8)?;
    Ok(eh_frame_va)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uleb_sleb_round_trip() {
        for v in [0u64, 1, 127, 128, 300, 16384, u32::MAX as u64] {
            let mut enc = Vec::new();
            let mut n = v;
            loop {
                let mut b = (n & 0x7f) as u8;
                n >>= 7;
                if n != 0 {
                    b |= 0x80;
                }
                enc.push(b);
                if n == 0 {
                    break;
                }
            }
            let (got, end) = read_uleb128(&enc, 0).unwrap();
            assert_eq!(got, v);
            assert_eq!(end, enc.len());
        }
        for v in [0i64, 1, -1, 63, -64, 64, -65, 1000, -1000] {
            let mut enc = Vec::new();
            let mut n = v;
            loop {
                let b = (n & 0x7f) as u8;
                n >>= 7;
                let done = (n == 0 && b & 0x40 == 0) || (n == -1 && b & 0x40 != 0);
                enc.push(if done { b } else { b | 0x80 });
                if done {
                    break;
                }
            }
            let (got, _) = read_sleb128(&enc, 0).unwrap();
            assert_eq!(got, v);
        }
    }

    #[test]
    fn pointer_encoding_formats_and_applications() {
        let bases = PointerBases { text: 0x1000, data: 0x2000, func: 0x3000 };
        // uleb128
        let bytes = [0xac, 0x02]; // 300
        let mut pos = 0;
        assert_eq!(PointerEncoding(0x01).decode(&bytes, &mut pos, 0, bases, 8).unwrap(), 300);
        // udata2
        let mut pos = 0;
        assert_eq!(
            PointerEncoding(0x02).decode(&200u16.to_le_bytes(), &mut pos, 0, bases, 8).unwrap(),
            200
        );
        // udata4
        let mut pos = 0;
        assert_eq!(
            PointerEncoding(0x03).decode(&0x1234_5678u32.to_le_bytes(), &mut pos, 0, bases, 8).unwrap(),
            0x1234_5678
        );
        // udata8
        let mut pos = 0;
        assert_eq!(
            PointerEncoding(0x04)
                .decode(&0x1122_3344_5566_7788u64.to_le_bytes(), &mut pos, 0, bases, 8)
                .unwrap(),
            0x1122_3344_5566_7788
        );
        // sleb128 negative
        let mut pos = 0;
        assert_eq!(PointerEncoding(0x09).decode(&[0x7f], &mut pos, 0, bases, 8).unwrap(), u64::MAX);
        // sdata2 negative
        let mut pos = 0;
        assert_eq!(
            PointerEncoding(0x0a).decode(&(-8i16).to_le_bytes(), &mut pos, 0, bases, 8).unwrap(),
            (-8i64) as u64
        );
        // sdata4 pcrel
        let mut pos = 0;
        let enc = PointerEncoding(DW_EH_PE_PCREL | DW_EH_PE_SDATA4);
        assert_eq!(
            enc.decode(&(-16i32).to_le_bytes(), &mut pos, 0x1000, bases, 8).unwrap(),
            0xff0
        );
        // sdata8 pcrel
        let mut pos = 0;
        let enc = PointerEncoding(DW_EH_PE_PCREL | DW_EH_PE_SDATA8);
        assert_eq!(
            enc.decode(&(0x20i64).to_le_bytes(), &mut pos, 0x1000, bases, 8).unwrap(),
            0x1020
        );
        // datarel
        let mut pos = 0;
        let enc = PointerEncoding(DW_EH_PE_DATAREL | DW_EH_PE_UDATA4);
        assert_eq!(
            enc.decode(&0x40u32.to_le_bytes(), &mut pos, 0x9999, bases, 8).unwrap(),
            0x2040
        );
        // textrel / funcrel
        let mut pos = 0;
        assert_eq!(
            PointerEncoding(DW_EH_PE_TEXTREL | DW_EH_PE_UDATA2)
                .decode(&0x10u16.to_le_bytes(), &mut pos, 0, bases, 8)
                .unwrap(),
            0x1010
        );
        let mut pos = 0;
        assert_eq!(
            PointerEncoding(DW_EH_PE_FUNCREL | DW_EH_PE_UDATA2)
                .decode(&0x20u16.to_le_bytes(), &mut pos, 0, bases, 8)
                .unwrap(),
            0x3020
        );
        // absptr with 4-byte target
        let mut pos = 0;
        assert_eq!(
            PointerEncoding(DW_EH_PE_ABSPTR)
                .decode(&0xdead_beefu32.to_le_bytes(), &mut pos, 0, bases, 4)
                .unwrap(),
            0xdead_beef
        );
        // omit and indirect/invalid
        let mut pos = 0;
        assert!(matches!(
            PointerEncoding(DW_EH_PE_OMIT).decode(&[0u8; 8], &mut pos, 0, bases, 8),
            Err(UnwindError::InvalidPointerEncoding(_))
        ));
        assert!(matches!(
            PointerEncoding(DW_EH_PE_INDIRECT | DW_EH_PE_UDATA4)
                .decode(&[0u8; 4], &mut pos, 0, bases, 8),
            Err(UnwindError::UnsupportedPointerEncoding(_))
        ));
        assert!(matches!(
            PointerEncoding(0x08).decode(&[0u8; 4], &mut pos, 0, bases, 8),
            Err(UnwindError::UnsupportedPointerEncoding(0x08))
        ));
    }
}
