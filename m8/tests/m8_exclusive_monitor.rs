// SPDX-License-Identifier: GPL-3.0-or-later
//! Focused tests for multi-core exclusive reservations and LL/SC/LSE atomics.
//!
//! Covers:
//! - exclusive monitor reservation semantics (LDXR/LDAXR, STXR/STLXR, CLREX),
//! - cross-core reservation invalidation,
//! - LDADD atomic increments and memory visibility across host threads.

use minidex_m8::memory::{GuestMemory, PROT_EXEC, PROT_READ, PROT_WRITE};
use minidex_m8::thread_runtime::{SharedGuestMemory, ThreadRuntime};
use minidex_m8::M8Runtime;
use std::time::{Duration, Instant};

// -- ARM64 assembler helpers ------------------------------------------------

fn movz64(rd: u32, imm16: u16, hw: u32) -> u32 {
    0xD280_0000 | (hw << 21) | ((imm16 as u32) << 5) | rd
}
fn movk64(rd: u32, imm16: u16, hw: u32) -> u32 {
    0xF280_0000 | (hw << 21) | ((imm16 as u32) << 5) | rd
}
fn add_imm64(rd: u32, rn: u32, imm: u32) -> u32 {
    0x9100_0000 | ((imm & 0xFFF) << 10) | (rn << 5) | rd
}
fn sub_imm64(rd: u32, rn: u32, imm: u32) -> u32 {
    0xD100_0000 | ((imm & 0xFFF) << 10) | (rn << 5) | rd
}
fn str_u64(rt: u32, rn: u32, off_bytes: u32) -> u32 {
    0xF900_0000 | ((off_bytes / 8) << 10) | (rn << 5) | rt
}
fn cbnz64(rt: u32, rel: i32) -> u32 {
    0xB500_0000 | (((rel as u32) & 0x7_FFFF) << 5) | (rt & 31)
}
fn cbnz32(rt: u32, rel: i32) -> u32 {
    0x3500_0000 | (((rel as u32) & 0x7_FFFF) << 5) | (rt & 31)
}
fn ret() -> u32 {
    0xD65F_03C0
}
fn clrex() -> u32 {
    0xD503_3F5F
}
fn ldxr(is_64: bool, rt: u32, rn: u32) -> u32 {
    let base = if is_64 { 0xC85F_7C00 } else { 0x885F_7C00 };
    base | (rn << 5) | rt
}
fn ldaxr(is_64: bool, rt: u32, rn: u32) -> u32 {
    ldxr(is_64, rt, rn) | 0x8000
}
fn stxr(is_64: bool, rs: u32, rt: u32, rn: u32) -> u32 {
    let base = if is_64 { 0xC800_7C00 } else { 0x8800_7C00 };
    base | (rs << 16) | (rn << 5) | rt
}
fn stlxr(is_64: bool, rs: u32, rt: u32, rn: u32) -> u32 {
    stxr(is_64, rs, rt, rn) | 0x8000
}
fn ldadd(is_64: bool, rs: u32, rt: u32, rn: u32) -> u32 {
    let base = if is_64 { 0xF820_0000 } else { 0xB820_0000 };
    base | (rs << 16) | (rn << 5) | rt
}
fn load_imm64(rd: u32, val: u64) -> Vec<u32> {
    let mut out = Vec::new();
    let imm0 = (val & 0xFFFF) as u16;
    out.push(movz64(rd, imm0, 0));
    for hw in 1..4u32 {
        let imm = ((val >> (16 * hw)) & 0xFFFF) as u16;
        if imm != 0 {
            out.push(movk64(rd, imm, hw));
        }
    }
    out
}
fn emit_jit(rt: &mut M8Runtime, va: u64, insns: &[u32]) {
    let mut bytes = Vec::with_capacity(insns.len() * 4);
    for &w in insns {
        bytes.extend_from_slice(&w.to_le_bytes());
    }
    rt.mem
        .alloc_at(va, bytes.len() as u64, PROT_READ | PROT_EXEC)
        .unwrap();
    rt.mem.write_bytes(va, &bytes).unwrap();
}
fn emit_shared(mem: &SharedGuestMemory, va: u64, insns: &[u32]) {
    let mut bytes = Vec::with_capacity(insns.len() * 4);
    for &w in insns {
        bytes.extend_from_slice(&w.to_le_bytes());
    }
    mem.alloc_at(va, bytes.len() as u64, PROT_READ | PROT_EXEC)
        .unwrap();
    mem.write_bytes(va, &bytes).unwrap();
}

fn wait_until(timeout: Duration, mut pred: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if pred() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

// -- Tests ------------------------------------------------------------------

#[test]
fn exclusive_monitor_tracks_reservations_per_core() {
    let mut mem = GuestMemory::new();
    let va = 0x0050_0000u64;
    mem.alloc_at(va, 0x1000, PROT_READ | PROT_WRITE).unwrap();
    mem.write_u64(va, 0x1122_3344_5566_7788).unwrap();

    // LDXR on core 1 marks a reservation and returns the old value.
    assert_eq!(
        mem.exclusive_load(1, va, 8).unwrap(),
        0x1122_3344_5566_7788
    );
    assert!(mem.has_exclusive_reservation(1));
    assert_eq!(mem.exclusive_reservation_count(), 1);

    // STXR from a core without a reservation fails and does not write.
    assert!(!mem.exclusive_store(2, va, 0xAAAA, 8).unwrap());
    assert_eq!(mem.read_u64(va).unwrap(), 0x1122_3344_5566_7788);

    // Matching core succeeds and clears its reservation.
    assert!(mem.exclusive_store(1, va, 0xAAAA_BBBB_CCCC_DDDD, 8).unwrap());
    assert_eq!(mem.read_u64(va).unwrap(), 0xAAAA_BBBB_CCCC_DDDD);
    assert_eq!(mem.exclusive_reservation_count(), 0);

    // A second STXR without a fresh load fails.
    assert!(!mem.exclusive_store(1, va, 1, 8).unwrap());
    assert_eq!(mem.read_u64(va).unwrap(), 0xAAAA_BBBB_CCCC_DDDD);

    // An intervening ordinary store invalidates the reservation.
    let _ = mem.exclusive_load(1, va, 8).unwrap();
    mem.write_u64(va, 0xCAFE).unwrap();
    assert!(!mem.has_exclusive_reservation(1));
    assert!(!mem.exclusive_store(1, va, 0xDEAD, 8).unwrap());
    assert_eq!(mem.read_u64(va).unwrap(), 0xCAFE);

    // A successful exclusive store invalidates other cores' reservations on
    // the same address.
    let _ = mem.exclusive_load(1, va, 8).unwrap();
    let _ = mem.exclusive_load(2, va, 8).unwrap();
    assert_eq!(mem.exclusive_reservation_count(), 2);
    assert!(mem.exclusive_store(1, va, 0x1111, 8).unwrap());
    assert!(!mem.has_exclusive_reservation(2));
    assert_eq!(mem.read_u64(va).unwrap(), 0x1111);
    assert!(!mem.exclusive_store(2, va, 0x2222, 8).unwrap());
    assert_eq!(mem.read_u64(va).unwrap(), 0x1111);

    // CLREX clears only the local core's reservation.
    let _ = mem.exclusive_load(1, va, 8).unwrap();
    let _ = mem.exclusive_load(2, va, 8).unwrap();
    mem.clear_exclusive(1);
    assert!(!mem.has_exclusive_reservation(1));
    assert!(mem.has_exclusive_reservation(2));
    assert!(!mem.exclusive_store(1, va, 0x3333, 8).unwrap());
    assert!(mem.has_exclusive_reservation(2));
}

#[test]
fn jit_ldxr_stxr_ldaxr_stlxr_and_clrex() {
    let mut rt = M8Runtime::new(None).unwrap();
    let data_va = 0x0050_0000u64;
    rt.mem
        .alloc_at(data_va, 0x1000, PROT_READ | PROT_WRITE)
        .unwrap();
    rt.mem.write_u64(data_va, 0x1122_3344_5566_7788).unwrap();

    let ldxr_va = 0x0040_0000;
    let ldaxr_va = 0x0040_1000;
    let stxr_va = 0x0040_2000;
    let stlxr_va = 0x0040_3000;
    let clrex_va = 0x0040_4000;
    emit_jit(&mut rt, ldxr_va, &[ldxr(true, 2, 1), ret()]);
    emit_jit(&mut rt, ldaxr_va, &[ldaxr(true, 2, 1), ret()]);
    emit_jit(&mut rt, stxr_va, &[stxr(true, 3, 2, 1), ret()]);
    emit_jit(&mut rt, stlxr_va, &[stlxr(true, 3, 2, 1), ret()]);
    emit_jit(&mut rt, clrex_va, &[clrex(), ret()]);

    rt.cpu.core_id = 0x10;

    rt.cpu.x[1] = data_va;
    rt.call(ldxr_va, 100).unwrap();
    assert_eq!(rt.cpu.x[2], 0x1122_3344_5566_7788);
    assert!(rt.mem.has_exclusive_reservation(0x10));

    rt.cpu.x[2] = 0x1122_3344_5566_7789;
    rt.call(stxr_va, 100).unwrap();
    assert_eq!(rt.cpu.x[3], 0, "STXR with a live reservation succeeds");
    assert_eq!(rt.mem.read_u64(data_va).unwrap(), 0x1122_3344_5566_7789);
    assert!(!rt.mem.has_exclusive_reservation(0x10));

    rt.call(stxr_va, 100).unwrap();
    assert_eq!(rt.cpu.x[3], 1, "STXR without a reservation fails");
    assert_eq!(rt.mem.read_u64(data_va).unwrap(), 0x1122_3344_5566_7789);

    // LDAXR establishes a reservation; CLREX clears it.
    rt.cpu.x[1] = data_va;
    rt.call(ldaxr_va, 100).unwrap();
    assert_eq!(rt.cpu.x[2], 0x1122_3344_5566_7789);
    assert!(rt.mem.has_exclusive_reservation(0x10));
    rt.call(clrex_va, 100).unwrap();
    assert!(!rt.mem.has_exclusive_reservation(0x10));
    rt.cpu.x[2] = 0xDEAD_BEEF;
    rt.call(stlxr_va, 100).unwrap();
    assert_eq!(rt.cpu.x[3], 1, "STLXR after CLREX fails");
    assert_eq!(rt.mem.read_u64(data_va).unwrap(), 0x1122_3344_5566_7789);

    // LDAXR + STLXR succeeds and writes through.
    rt.call(ldaxr_va, 100).unwrap();
    rt.cpu.x[2] = 0xAABB_CCDD_EEFF_0011;
    rt.call(stlxr_va, 100).unwrap();
    assert_eq!(rt.cpu.x[3], 0);
    assert_eq!(rt.mem.read_u64(data_va).unwrap(), 0xAABB_CCDD_EEFF_0011);
}

#[test]
fn jit_32bit_ldxr_stxr_semantics() {
    let mut rt = M8Runtime::new(None).unwrap();
    let data_va = 0x0050_0000u64;
    rt.mem
        .alloc_at(data_va, 0x1000, PROT_READ | PROT_WRITE)
        .unwrap();
    rt.mem.write_u32(data_va, 0x1234_5678).unwrap();

    let ldxr_va = 0x0040_0000;
    let stxr_va = 0x0040_1000;
    emit_jit(&mut rt, ldxr_va, &[ldxr(false, 2, 1), ret()]);
    emit_jit(&mut rt, stxr_va, &[stxr(false, 3, 2, 1), ret()]);

    rt.cpu.core_id = 0x20;
    rt.cpu.x[1] = data_va;
    rt.call(ldxr_va, 100).unwrap();
    assert_eq!(rt.cpu.x[2], 0x1234_5678);
    rt.cpu.x[2] = 0x9ABC_DEF0;
    rt.call(stxr_va, 100).unwrap();
    assert_eq!(rt.cpu.x[3], 0);
    assert_eq!(rt.mem.read_u32(data_va).unwrap(), 0x9ABC_DEF0);
    rt.call(stxr_va, 100).unwrap();
    assert_eq!(rt.cpu.x[3], 1);
}

#[cfg(not(feature = "dynarmic-ffi"))]
#[test]
fn jit_reservations_isolated_and_invalidated_across_simulated_cores() {
    let mut rt = M8Runtime::new(None).unwrap();
    let data_va = 0x0050_0000u64;
    rt.mem
        .alloc_at(data_va, 0x1000, PROT_READ | PROT_WRITE)
        .unwrap();
    rt.mem.write_u64(data_va, 10).unwrap();

    let ldxr_va = 0x0040_0000;
    let stxr_va = 0x0040_1000;
    let str_va = 0x0040_2000;
    emit_jit(&mut rt, ldxr_va, &[ldxr(true, 2, 1), ret()]);
    emit_jit(&mut rt, stxr_va, &[stxr(true, 3, 2, 1), ret()]);
    emit_jit(&mut rt, str_va, &[str_u64(2, 1, 0), ret()]);

    // Core 1 reserves.
    rt.cpu.core_id = 1;
    rt.cpu.x[1] = data_va;
    rt.call(ldxr_va, 100).unwrap();
    assert_eq!(rt.cpu.x[2], 10);
    assert!(rt.mem.has_exclusive_reservation(1));

    // Core 2 performs a normal store to the reserved address.
    rt.cpu.core_id = 2;
    rt.cpu.x[2] = 20;
    rt.call(str_va, 100).unwrap();
    assert!(!rt.mem.has_exclusive_reservation(1));

    // Core 1's exclusive store must now fail and leave core 2's write intact.
    rt.cpu.core_id = 1;
    rt.cpu.x[2] = 30;
    rt.call(stxr_va, 100).unwrap();
    assert_eq!(rt.cpu.x[3], 1);
    assert_eq!(rt.mem.read_u64(data_va).unwrap(), 20);

    // Two cores reserving the same address: the first successful STXR wins
    // and invalidates the second core's reservation.
    rt.cpu.core_id = 1;
    rt.cpu.x[1] = data_va;
    rt.call(ldxr_va, 100).unwrap();
    rt.cpu.core_id = 2;
    rt.cpu.x[1] = data_va;
    rt.call(ldxr_va, 100).unwrap();
    rt.cpu.core_id = 1;
    rt.cpu.x[2] = 0x55;
    rt.call(stxr_va, 100).unwrap();
    assert_eq!(rt.cpu.x[3], 0);
    assert_eq!(rt.mem.read_u64(data_va).unwrap(), 0x55);
    rt.cpu.core_id = 2;
    rt.cpu.x[2] = 0x66;
    rt.call(stxr_va, 100).unwrap();
    assert_eq!(rt.cpu.x[3], 1);
    assert_eq!(rt.mem.read_u64(data_va).unwrap(), 0x55);
}

fn emit_llsc_increment(mem: &SharedGuestMemory, va: u64, counter: u64, iters: u64) {
    let mut code = load_imm64(0, counter);
    code.extend(load_imm64(1, iters));
    let loop_idx = code.len();
    code.push(ldaxr(true, 2, 0));
    code.push(add_imm64(2, 2, 1));
    code.push(stlxr(true, 3, 2, 0));
    let rel = loop_idx as i32 - code.len() as i32;
    code.push(cbnz32(3, rel));
    code.push(sub_imm64(1, 1, 1));
    let rel = loop_idx as i32 - code.len() as i32;
    code.push(cbnz64(1, rel));
    code.push(ret());
    emit_shared(mem, va, &code);
}

fn emit_ldadd_increment(mem: &SharedGuestMemory, va: u64, counter: u64, iters: u64) {
    let mut code = load_imm64(0, counter);
    code.extend(load_imm64(1, iters));
    code.push(movz64(3, 1, 0));
    let loop_idx = code.len();
    code.push(ldadd(true, 3, 2, 0));
    code.push(sub_imm64(1, 1, 1));
    let rel = loop_idx as i32 - code.len() as i32;
    code.push(cbnz64(1, rel));
    code.push(ret());
    emit_shared(mem, va, &code);
}

#[test]
fn threaded_llsc_and_ldadd_increments_are_atomic_and_visible() {
    let rt = ThreadRuntime::new();
    let mem = rt.memory().clone();
    let counter = 0x0060_0000u64;
    mem.alloc_at(counter, 0x1000, PROT_READ | PROT_WRITE).unwrap();
    mem.write_u64(counter, 0).unwrap();

    let llsc_va = 0x0040_0000;
    let ldadd_va = 0x0040_1000;
    let iters = 2_000u64;
    emit_llsc_increment(&mem, llsc_va, counter, iters);
    emit_ldadd_increment(&mem, ldadd_va, counter, iters);

    let threads = 4u64;
    let tids: Vec<u64> = (0..threads).map(|_| rt.spawn_guest(llsc_va, 0)).collect();
    for tid in tids {
        rt.join(tid).unwrap();
    }
    assert_eq!(mem.read_u64(counter).unwrap(), threads * iters);

    mem.write_u64(counter, 0).unwrap();
    let tids: Vec<u64> = (0..threads).map(|_| rt.spawn_guest(ldadd_va, 0)).collect();
    for tid in tids {
        rt.join(tid).unwrap();
    }
    assert_eq!(mem.read_u64(counter).unwrap(), threads * iters);

    // Cross-host-thread visibility: a writer guest thread publishes a value and
    // the host thread observes it through the shared memory handle.
    let flag = 0x0061_0000u64;
    mem.alloc_at(flag, 0x1000, PROT_READ | PROT_WRITE).unwrap();
    mem.write_u64(flag, 0).unwrap();
    let writer_va = 0x0040_2000;
    let sentinel = 0x1234_5678_9ABC_DEF0u64;
    let mut code = load_imm64(0, flag);
    code.extend(load_imm64(2, sentinel));
    code.push(str_u64(2, 0, 0));
    code.push(ret());
    emit_shared(&mem, writer_va, &code);

    let rt2 = rt.clone();
    let handle = std::thread::spawn(move || rt2.run_guest(writer_va, 0).unwrap());
    let observed = wait_until(Duration::from_secs(5), || {
        mem.read_u64(flag).unwrap_or(0) == sentinel
    });
    handle.join().unwrap();
    assert!(observed, "writer thread's store was not visible to the host");
    assert_eq!(mem.read_u64(flag).unwrap(), sentinel);
}
