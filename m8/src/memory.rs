// SPDX-License-Identifier: GPL-3.0-or-later
//! Page-aligned 64-bit guest memory manager with HLE trampoline slot allocation.

use anyhow::{bail, Result};
use std::collections::BTreeMap;
use std::sync::{Arc, RwLock};

pub const PAGE_SIZE: u64 = 0x1000;
pub const HLE_TRAMPOLINE_BASE: u64 = 0x7FFF_0000_0000;
pub const HLE_TRAMPOLINE_END: u64 = 0x7FFF_0010_0000;
pub const HLE_SLOT_SIZE: u64 = 4;

/// Special sentinel return address used to stop JIT execution when top-level guest code returns.
pub const EXIT_SENTINEL_VA: u64 = 0x7FFF_FFFF_F000;

/// Permission flags mirroring POSIX PROT_*.
pub const PROT_NONE: u32 = 0;
pub const PROT_READ: u32 = 1;
pub const PROT_WRITE: u32 = 2;
pub const PROT_EXEC: u32 = 4;

#[derive(Debug, Clone)]
pub struct MemoryRegion {
    pub base: u64,
    pub prot: u32,
    pub data: Vec<u8>,
}

impl MemoryRegion {
    pub fn end(&self) -> u64 {
        self.base + self.data.len() as u64
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ExclusiveReservation {
    address: u64,
    size: u8,
    value: u128,
}

pub struct GuestMemory {
    regions: BTreeMap<u64, MemoryRegion>,
    next_mmap_va: u64,
    brk_base: u64,
    brk_current: u64,
    next_hle_slot: u64,
    hle_symbols: BTreeMap<u64, String>,
    symbol_to_hle: BTreeMap<String, u64>,
    exclusive_reservations: BTreeMap<u64, ExclusiveReservation>,
}

impl Default for GuestMemory {
    fn default() -> Self {
        Self::new()
    }
}

impl GuestMemory {
    pub fn new() -> Self {
        Self {
            regions: BTreeMap::new(),
            next_mmap_va: 0x0000_0002_0000_0000,
            brk_base: 0x0000_0001_0000_0000,
            brk_current: 0x0000_0001_0000_0000,
            next_hle_slot: HLE_TRAMPOLINE_BASE,
            hle_symbols: BTreeMap::new(),
            symbol_to_hle: BTreeMap::new(),
            exclusive_reservations: BTreeMap::new(),
        }
    }

    pub fn align_down(va: u64) -> u64 {
        va & !(PAGE_SIZE - 1)
    }

    pub fn align_up(size: u64) -> u64 {
        (size + PAGE_SIZE - 1) & !(PAGE_SIZE - 1)
    }

    pub fn alloc_at(&mut self, va: u64, size: u64, prot: u32) -> Result<u64> {
        let start = Self::align_down(va);
        let end = Self::align_up(va.saturating_add(size.max(1)));
        let len = (end - start) as usize;

        if let Some((&existing_base, existing)) = self.regions.range(..=start).next_back() {
            if existing_base + existing.data.len() as u64 > start {
                // Already mapped; expand or promote protection if requested.
                if let Some(region) = self.regions.get_mut(&existing_base) {
                    let needed = (end - existing_base) as usize;
                    if needed > region.data.len() {
                        region.data.resize(needed, 0);
                    }
                    region.prot |= prot;
                }
                return Ok(existing_base);
            }
        }

        // Handle overlapping future regions by merging into this range.
        let mut data = vec![0u8; len];
        let overlapping: Vec<u64> = self
            .regions
            .range(start..end)
            .map(|(&k, _)| k)
            .collect();
        for key in overlapping {
            if let Some(old) = self.regions.remove(&key) {
                let dst_off = (old.base - start) as usize;
                let copy_len = old.data.len().min(data.len().saturating_sub(dst_off));
                data[dst_off..dst_off + copy_len].copy_from_slice(&old.data[..copy_len]);
            }
        }

        self.regions.insert(
            start,
            MemoryRegion {
                base: start,
                prot,
                data,
            },
        );
        Ok(start)
    }

    pub fn mmap(&mut self, addr_hint: u64, len: u64, prot: u32) -> Result<u64> {
        if len == 0 {
            bail!("mmap length must be > 0");
        }
        let aligned = Self::align_up(len);
        let base = if addr_hint != 0 {
            Self::align_down(addr_hint)
        } else {
            let va = self.next_mmap_va;
            self.next_mmap_va = self.next_mmap_va.saturating_add(aligned + PAGE_SIZE);
            va
        };
        self.alloc_at(base, aligned, prot)
    }

    pub fn munmap(&mut self, addr: u64, len: u64) -> i64 {
        let start = Self::align_down(addr);
        let end = Self::align_up(addr.saturating_add(len));
        let keys: Vec<u64> = self
            .regions
            .iter()
            .filter(|(_, r)| r.base < end && r.end() > start)
            .map(|(&k, _)| k)
            .collect();
        for k in keys {
            self.regions.remove(&k);
        }
        0
    }

    pub fn mprotect(&mut self, addr: u64, len: u64, prot: u32) -> i64 {
        let start = Self::align_down(addr);
        let end = Self::align_up(addr.saturating_add(len));
        for region in self.regions.values_mut() {
            if region.base < end && region.end() > start {
                region.prot = prot;
            }
        }
        0
    }

    pub fn brk(&mut self, new_brk: u64) -> u64 {
        if new_brk == 0 || new_brk < self.brk_base {
            return self.brk_current;
        }
        if new_brk > self.brk_current {
            let size = new_brk - self.brk_current;
            let _ = self.alloc_at(self.brk_current, size, PROT_READ | PROT_WRITE);
            self.brk_current = new_brk;
        }
        self.brk_current
    }

    pub fn malloc_simple(&mut self, size: u64) -> u64 {
        let aligned_size = ((size.max(16) + 15) & !15) as u64;
        let ptr = self.brk_current;
        let end = ptr + aligned_size;
        let _ = self.alloc_at(ptr, aligned_size, PROT_READ | PROT_WRITE);
        self.brk_current = end;
        ptr
    }

    pub fn allocate_hle_slot(&mut self, symbol: &str) -> Result<u64> {
        if let Some(&existing) = self.symbol_to_hle.get(symbol) {
            return Ok(existing);
        }
        if self.next_hle_slot + HLE_SLOT_SIZE > HLE_TRAMPOLINE_END {
            bail!("HLE trampoline space exhausted");
        }
        let slot = self.next_hle_slot;
        self.next_hle_slot += HLE_SLOT_SIZE;
        self.hle_symbols.insert(slot, symbol.to_string());
        self.symbol_to_hle.insert(symbol.to_string(), slot);
        Ok(slot)
    }

    pub fn is_hle_trampoline(va: u64) -> bool {
        (HLE_TRAMPOLINE_BASE..HLE_TRAMPOLINE_END).contains(&va)
    }

    pub fn lookup_hle_symbol(&self, va: u64) -> Option<&str> {
        self.hle_symbols.get(&va).map(|s| s.as_str())
    }

    fn find_region(&self, va: u64, len: usize) -> Option<(&MemoryRegion, usize)> {
        let (_, region) = self.regions.range(..=va).next_back()?;
        let off = (va - region.base) as usize;
        if off.checked_add(len)? <= region.data.len() {
            Some((region, off))
        } else {
            None
        }
    }

    fn find_region_mut(&mut self, va: u64, len: usize) -> Option<(&mut MemoryRegion, usize)> {
        let (_, region) = self.regions.range_mut(..=va).next_back()?;
        let off = (va - region.base) as usize;
        if off.checked_add(len)? <= region.data.len() {
            Some((region, off))
        } else {
            None
        }
    }

    pub fn write_bytes(&mut self, va: u64, bytes: &[u8]) -> Result<()> {
        let (region, off) = self
            .find_region_mut(va, bytes.len())
            .ok_or_else(|| anyhow::anyhow!("guest write out of bounds: {va:#x} ({} bytes)", bytes.len()))?;
        region.data[off..off + bytes.len()].copy_from_slice(bytes);
        self.invalidate_exclusive_range(va, bytes.len() as u64);
        Ok(())
    }

    fn invalidate_exclusive_range(&mut self, va: u64, len: u64) {
        let end = va.saturating_add(len);
        self.exclusive_reservations.retain(|_, res| {
            let res_end = res.address.saturating_add(res.size as u64);
            res_end <= va || end <= res.address
        });
    }

    /// Record an exclusive reservation for `core` after reading `size` bytes at
    /// `va` (LDXR/LDAXR), returning the value loaded.
    pub fn exclusive_load(&mut self, core: u64, va: u64, size: u32) -> Result<u64> {
        let value = match size {
            4 => self.read_u32(va)? as u128,
            8 => self.read_u64(va)? as u128,
            _ => bail!("unsupported exclusive load size: {size}"),
        };
        self.exclusive_reservations.insert(
            core,
            ExclusiveReservation {
                address: va,
                size: size as u8,
                value,
            },
        );
        Ok(value as u64)
    }

    /// Attempt the exclusive store (STXR/STLXR). Returns true on success.
    /// The local reservation is always cleared, and overlapping reservations
    /// from other cores are invalidated whether or not the store succeeds.
    pub fn exclusive_store(&mut self, core: u64, va: u64, value: u64, size: u32) -> Result<bool> {
        let reservation = self.exclusive_reservations.remove(&core);
        let Some(res) = reservation else {
            return Ok(false);
        };
        if res.address != va || u32::from(res.size) != size {
            return Ok(false);
        }
        self.invalidate_exclusive_range(va, u64::from(size));
        let current = match size {
            4 => self.read_u32(va)? as u128,
            8 => self.read_u64(va)? as u128,
            _ => bail!("unsupported exclusive store size: {size}"),
        };
        if current != res.value {
            return Ok(false);
        }
        match size {
            4 => self.write_u32(va, value as u32)?,
            8 => self.write_u64(va, value)?,
            _ => bail!("unsupported exclusive store size: {size}"),
        }
        Ok(true)
    }

    /// CLREX: clear the exclusive reservation local to `core`.
    pub fn clear_exclusive(&mut self, core: u64) {
        self.exclusive_reservations.remove(&core);
    }

    /// Number of active exclusive reservations (diagnostics/tests).
    pub fn exclusive_reservation_count(&self) -> usize {
        self.exclusive_reservations.len()
    }

    pub fn has_exclusive_reservation(&self, core: u64) -> bool {
        self.exclusive_reservations.contains_key(&core)
    }

    pub fn read_bytes(&self, va: u64, out: &mut [u8]) -> Result<()> {
        let (region, off) = self
            .find_region(va, out.len())
            .ok_or_else(|| anyhow::anyhow!("guest read out of bounds: {va:#x} ({} bytes)", out.len()))?;
        out.copy_from_slice(&region.data[off..off + out.len()]);
        Ok(())
    }

    pub fn read_u8(&self, va: u64) -> Result<u8> {
        let mut b = [0u8; 1];
        self.read_bytes(va, &mut b)?;
        Ok(b[0])
    }

    pub fn write_u8(&mut self, va: u64, val: u8) -> Result<()> {
        self.write_bytes(va, &[val])
    }

    pub fn read_u32(&self, va: u64) -> Result<u32> {
        let mut b = [0u8; 4];
        self.read_bytes(va, &mut b)?;
        Ok(u32::from_le_bytes(b))
    }

    pub fn write_u32(&mut self, va: u64, val: u32) -> Result<()> {
        self.write_bytes(va, &val.to_le_bytes())
    }

    pub fn read_u64(&self, va: u64) -> Result<u64> {
        let mut b = [0u8; 8];
        self.read_bytes(va, &mut b)?;
        Ok(u64::from_le_bytes(b))
    }

    pub fn write_u64(&mut self, va: u64, val: u64) -> Result<()> {
        self.write_bytes(va, &val.to_le_bytes())
    }

    pub fn read_cstr(&self, va: u64, max_len: usize) -> Result<String> {
        let mut out = Vec::new();
        for i in 0..max_len {
            let b = self.read_u8(va + i as u64)?;
            if b == 0 {
                break;
            }
            out.push(b);
        }
        Ok(String::from_utf8_lossy(&out).into_owned())
    }

    pub fn write_cstr(&mut self, va: u64, s: &str) -> Result<()> {
        let mut bytes = s.as_bytes().to_vec();
        bytes.push(0);
        self.write_bytes(va, &bytes)
    }

    pub fn mapped_region_count(&self) -> usize {
        self.regions.len()
    }
}

/// Thread-safe shared handle to a [`GuestMemory`] instance.
#[derive(Clone)]
pub struct SharedGuestMemory(Arc<RwLock<GuestMemory>>);

impl SharedGuestMemory {
    pub fn new(mem: GuestMemory) -> Self {
        Self(Arc::new(RwLock::new(mem)))
    }

    pub fn clone_handle(&self) -> Self {
        Self(Arc::clone(&self.0))
    }

    pub fn read_u64(&self, va: u64) -> Result<u64> {
        let guard = self
            .0
            .read()
            .map_err(|_| anyhow::anyhow!("shared guest memory read lock poisoned"))?;
        guard.read_u64(va)
    }

    pub fn write_u64(&self, va: u64, val: u64) -> Result<()> {
        let mut guard = self
            .0
            .write()
            .map_err(|_| anyhow::anyhow!("shared guest memory write lock poisoned"))?;
        guard.write_u64(va, val)
    }

    pub fn inner(&self) -> &Arc<RwLock<GuestMemory>> {
        &self.0
    }
}
