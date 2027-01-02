// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests for the real OS-thread JIT runtime (`minidex_m8::thread_runtime`).

use minidex_m8::memory::{PROT_EXEC, PROT_READ, PROT_WRITE};
use minidex_m8::thread_runtime::{
    FutexWaitResult, RuntimeConfig, SharedGuestMemory, ThreadError, ThreadRuntime, ThreadState,
};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

// -- ARM64 assembler helpers ------------------------------------------------

fn movz64(rd: u32, imm16: u16, hw: u32) -> u32 {
    0xD280_0000 | (hw << 21) | ((imm16 as u32) << 5) | rd
}
fn movk64(rd: u32, imm16: u16, hw: u32) -> u32 {
    0xF280_0000 | (hw << 21) | ((imm16 as u32) << 5) | rd
}
fn add_reg(rd: u32, rn: u32, rm: u32) -> u32 {
    0x8B00_0000 | (rm << 16) | (rn << 5) | rd
}
fn add_imm(rd: u32, rn: u32, imm: u32) -> u32 {
    0x9100_0000 | ((imm & 0xFFF) << 10) | (rn << 5) | rd
}
fn orr_mov(rd: u32, rm: u32) -> u32 {
    0xAA00_03E0 | (rm << 16) | rd
}
fn stp_pre(rt1: u32, rt2: u32, imm7: i32) -> u32 {
    0xA980_0000 | (((imm7 as u32) & 0x7F) << 15) | (rt2 << 10) | (31 << 5) | rt1
}
fn ldp_post(rt1: u32, rt2: u32, imm7: i32) -> u32 {
    0xA8C0_0000 | (((imm7 as u32) & 0x7F) << 15) | (rt2 << 10) | (31 << 5) | rt1
}
fn ldr_u64(rt: u32, rn: u32, off_bytes: u32) -> u32 {
    0xF940_0000 | ((off_bytes / 8) << 10) | (rn << 5) | rt
}
fn str_u64(rt: u32, rn: u32, off_bytes: u32) -> u32 {
    0xF900_0000 | ((off_bytes / 8) << 10) | (rn << 5) | rt
}
fn blr(rn: u32) -> u32 {
    0xD63F_0000 | (rn << 5)
}
fn eor_reg(rd: u32, rn: u32, rm: u32) -> u32 {
    0xCA00_0000 | (rm << 16) | (rn << 5) | rd
}
/// CBNZ Xt, label (64-bit); does not depend on NZCV flags.
fn cbnz_rel(rt: u32, rel: i32) -> u32 {
    0xB500_0000 | (((rel as u32) & 0x7_FFFF) << 5) | (rt & 31)
}
fn ret() -> u32 {
    0xD65F_03C0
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
fn emit_code(mem: &SharedGuestMemory, va: u64, insns: &[u32]) {
    let mut bytes = Vec::with_capacity(insns.len() * 4);
    for &w in insns {
        bytes.extend_from_slice(&w.to_le_bytes());
    }
    mem.alloc_at(va, bytes.len() as u64, PROT_READ | PROT_EXEC)
        .unwrap();
    mem.write_bytes(va, &bytes).unwrap();
}

/// Guest function: returns sum(1..=x0) for x0 >= 1. The loop counts a negative
/// counter up to zero and branches on CBNZ, so it needs no NZCV flags.
fn emit_sum(mem: &SharedGuestMemory, va: u64) {
    let mut code = vec![stp_pre(29, 30, -2)];
    code.push(orr_mov(1, 0)); // x1 = n
    code.extend(load_imm64(3, u64::MAX)); // x3 = -1
    code.push(eor_reg(1, 1, 3)); // x1 = ~n
    code.push(add_imm(1, 1, 1)); // x1 = -n
    code.push(movz64(2, 0, 0)); // x2 = sum
    code.push(movz64(4, 0, 0)); // x4 = i
    let loop_idx = code.len();
    code.push(add_imm(4, 4, 1));
    code.push(add_reg(2, 2, 4));
    code.push(add_imm(1, 1, 1));
    let rel = loop_idx as i32 - code.len() as i32;
    code.push(cbnz_rel(1, rel));
    code.push(orr_mov(0, 2));
    code.push(ldp_post(29, 30, 2));
    code.push(ret());
    emit_code(mem, va, &code);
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

// -- Tests -----------------------------------------------------------------

#[test]
fn guest_threads_run_on_os_threads_and_join_results() {
    let rt = ThreadRuntime::new();
    let mem = rt.memory().clone();
    let entry = 0x0040_0000;
    emit_sum(&mem, entry);

    let inputs: Vec<u64> = vec![10, 100, 1000, 5, 42, 77, 256, 999];
    let tids: Vec<u64> = inputs.iter().map(|&n| rt.spawn_guest(entry, n)).collect();
    assert_eq!(tids.len(), 8);
    let mut unique = tids.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(unique.len(), 8, "thread ids must be unique");

    for (&tid, &n) in tids.iter().zip(inputs.iter()) {
        let got = rt.join(tid).unwrap();
        assert_eq!(got, n * (n + 1) / 2, "sum(1..={n})");
        let info = rt.thread_info(tid).expect("registry entry");
        assert_eq!(info.state, ThreadState::Finished);
        assert!(info.joined);
        assert!(info.os_thread);
        assert!(!info.cooperative);
        assert_eq!(info.retval, got);
        assert_eq!(info.entry_va, Some(entry));
        assert_eq!(info.arg, n);
        assert_ne!(info.tpidr_el0, 0);
    }

    let stats = rt.stats();
    assert_eq!(stats.os_threads_spawned, 8);
    assert_eq!(stats.cooperative_threads, 0);
    assert_eq!(stats.threads_finished, 8);
    assert_eq!(stats.threads_failed, 0);

    // Every guest thread got a distinct stack and TLS block.
    let infos: Vec<_> = tids.iter().map(|&t| rt.thread_info(t).unwrap()).collect();
    let mut stacks: Vec<u64> = infos.iter().map(|i| i.stack_base).collect();
    stacks.sort_unstable();
    stacks.dedup();
    assert_eq!(stacks.len(), 8, "guest stacks must be distinct");
    let mut tls: Vec<u64> = infos.iter().map(|i| i.tpidr_el0).collect();
    tls.sort_unstable();
    tls.dedup();
    assert_eq!(tls.len(), 8, "tpidr_el0 blocks must be distinct");
    assert_eq!(rt.registered_thread_count(), 8);
}

#[test]
fn guest_threads_write_shared_memory_in_parallel() {
    let rt = ThreadRuntime::new();
    let mem = rt.memory().clone();
    let entry = 0x0040_0000;
    // Guest: [x0] = 0x1234; return [x0].
    emit_code(
        &mem,
        0x0040_1000,
        &[
            stp_pre(29, 30, -2),
            movz64(1, 0x1234, 0),
            str_u64(1, 0, 0),
            ldr_u64(0, 0, 0),
            ldp_post(29, 30, 2),
            ret(),
        ],
    );
    emit_sum(&mem, entry);

    let slots_va = 0x0060_0000;
    mem.alloc_at(slots_va, 8 * 8, PROT_READ | PROT_WRITE)
        .unwrap();
    for i in 0..8u64 {
        mem.write_u64(slots_va + i * 8, 0).unwrap();
    }

    // Guest workers write disjoint slots through the write-slot function.
    let tids: Vec<u64> = (0..8u64)
        .map(|i| rt.spawn_guest(0x0040_1000, slots_va + i * 8))
        .collect();
    for (&tid, i) in tids.iter().zip(0..8u64) {
        assert_eq!(rt.join(tid).unwrap(), 0x1234);
        assert_eq!(mem.read_u64(slots_va + i * 8).unwrap(), 0x1234);
    }

    // Externally spawned std::threads each run their own JIT context over the
    // same shared memory via `run_guest`.
    let counter = 0x0061_0000u64;
    mem.alloc_at(counter, 0x1000, PROT_READ | PROT_WRITE).unwrap();
    mem.write_u64(counter, 0).unwrap();
    let mut handles = Vec::new();
    for i in 0..8u64 {
        let rt2 = rt.clone();
        handles.push(std::thread::spawn(move || {
            let sum = rt2.run_guest(entry, 50 + i).unwrap();
            let _ = rt2.memory().fetch_add_u64(counter, sum).unwrap();
            sum
        }));
    }
    for h in handles {
        let v = h.join().unwrap();
        assert!(v >= 50 * 51 / 2);
    }
    let expected_extra: u64 = (0..8u64).map(|i| (50 + i) * (51 + i) / 2).sum();
    assert_eq!(mem.read_u64(counter).unwrap(), expected_extra);
}

#[test]
fn parallel_atomic_guest_words() {
    let mem = SharedGuestMemory::new();
    let word = 0x0062_0000u64;
    mem.alloc_at(word, 0x1000, PROT_READ | PROT_WRITE).unwrap();
    mem.write_u64(word, 0).unwrap();
    mem.write_u32(word + 8, 0).unwrap();
    mem.write_u64(word + 16, 0).unwrap();

    let mut handles = Vec::new();
    for t in 0..8u64 {
        let mem2 = mem.clone();
        handles.push(std::thread::spawn(move || {
            for i in 0..500u64 {
                let old = mem2.fetch_add_u64(word, 1).unwrap();
                let _ = old;
                mem2.fetch_add_u32(word + 8, 1).unwrap();
                // Recompute the same value per thread until CAS succeeds.
                let target = t * 1000 + i;
                let mut cur = mem2.atomic_load_u64(word + 16).unwrap();
                loop {
                    let desired = cur.max(target);
                    match mem2.compare_exchange_u64(word + 16, cur, desired).unwrap() {
                        Ok(_) => break,
                        Err(actual) => cur = actual,
                    }
                }
            }
        }));
    }
    for h in handles {
        h.join().unwrap();
    }
    assert_eq!(mem.read_u64(word).unwrap(), 8 * 500);
    assert_eq!(mem.read_u32(word + 8).unwrap(), 4000);
    assert_eq!(mem.read_u64(word + 16).unwrap(), 7 * 1000 + 499);

    // Byte-level and region helpers also work through the shared wrapper.
    mem.write_bytes(word + 32, b"threads").unwrap();
    let mut buf = [0u8; 7];
    mem.read_bytes(word + 32, &mut buf).unwrap();
    assert_eq!(&buf, b"threads");
    assert!(mem.read_u64(0xDEAD_0000).is_err());
    assert!(mem.read_u32(word + 9).is_ok());
}

#[test]
fn futex_wait_wake_and_timeout() {
    let rt = ThreadRuntime::new();
    let mem = rt.memory().clone();
    let addr = 0x0063_0000u64;
    mem.alloc_at(addr, 0x1000, PROT_READ | PROT_WRITE).unwrap();
    mem.write_u32(addr, 0).unwrap();

    // Mismatch returns immediately without waiting.
    assert_eq!(
        rt.futex().wait(&mem, addr, 42).unwrap(),
        FutexWaitResult::Mismatch(0)
    );
    // Timeout path.
    let start = Instant::now();
    assert_eq!(
        rt.futex()
            .wait_timeout(&mem, addr, 0, Duration::from_millis(30))
            .unwrap(),
        FutexWaitResult::TimedOut
    );
    assert!(start.elapsed() >= Duration::from_millis(20));
    assert_eq!(rt.futex().waiter_count(addr), 0);

    // Wake one of three waiters, then the rest.
    let woken = Arc::new(AtomicUsize::new(0));
    let mut handles = Vec::new();
    for _ in 0..3 {
        let rt2 = rt.clone();
        let mem2 = mem.clone();
        let woken2 = woken.clone();
        handles.push(std::thread::spawn(move || {
            let res = rt2.futex().wait(&mem2, addr, 0).unwrap();
            assert_eq!(res, FutexWaitResult::Woken);
            woken2.fetch_add(1, Ordering::SeqCst);
        }));
    }
    assert!(
        wait_until(Duration::from_secs(3), || rt.futex().waiter_count(addr) == 3),
        "three waiters should register"
    );
    assert_eq!(rt.futex().wake(addr, 2), 2);
    assert!(wait_until(Duration::from_secs(3), || woken.load(Ordering::SeqCst) == 2));
    assert_eq!(rt.futex().waiter_count(addr), 1);
    assert_eq!(rt.futex().wake(addr, 1), 1);
    for h in handles {
        h.join().unwrap();
    }
    assert_eq!(woken.load(Ordering::SeqCst), 3);
    assert!(rt.futex().wait_calls() >= 2);
    assert!(rt.futex().wake_calls() >= 2);

    // A wake with no waiters is a no-op.
    assert_eq!(rt.futex().wake(addr, 5), 0);

    // Typical write-then-wake pattern makes the waiter observe the new word.
    mem.write_u32(addr, 0).unwrap();
    let rt2 = rt.clone();
    let mem2 = mem.clone();
    let waiter = std::thread::spawn(move || {
        loop {
            match rt2.futex().wait(&mem2, addr, 0).unwrap() {
                FutexWaitResult::Woken => {
                    return mem2.read_u32(addr).unwrap();
                }
                FutexWaitResult::Mismatch(v) => return v,
                FutexWaitResult::TimedOut => unreachable!(),
            }
        }
    });
    assert!(wait_until(Duration::from_secs(3), || rt
        .futex()
        .waiter_count(addr)
        >= 1));
    mem.write_u32(addr, 0xABCD).unwrap();
    rt.futex().wake(addr, 1);
    assert_eq!(waiter.join().unwrap(), 0xABCD);
}

#[test]
fn futex_guest_hle_wait_and_wake() {
    let rt = ThreadRuntime::new();
    let mem = rt.memory().clone();
    let word = 0x0064_0000u64;
    mem.alloc_at(word, 0x1000, PROT_READ | PROT_WRITE).unwrap();
    mem.write_u32(word, 0).unwrap();

    let slot_wait = mem.allocate_hle_slot("futex_wait").unwrap();
    let entry = 0x0040_0000;
    // Guest: futex_wait(x0=word, 0, 0) -> return status.
    let mut code = vec![stp_pre(29, 30, -2)];
    code.push(movz64(1, 0, 0));
    code.push(movz64(2, 0, 0));
    code.extend(load_imm64(9, slot_wait));
    code.push(blr(9));
    code.push(ldp_post(29, 30, 2));
    code.push(ret());
    emit_code(&mem, entry, &code);

    let tid = rt.spawn_guest(entry, word);
    assert!(
        wait_until(Duration::from_secs(3), || rt
            .futex()
            .waiter_count(word)
            >= 1),
        "guest should be blocked in futex_wait"
    );
    let info = rt.thread_info(tid).unwrap();
    assert_eq!(info.state, ThreadState::Running);

    mem.write_u32(word, 1).unwrap();
    assert_eq!(rt.futex().wake(word, 1), 1);
    let ret = rt.join(tid).unwrap();
    assert_eq!(ret, 0, "guest futex_wait returns 0 when woken");

    // Guest calling futex_wait with a stale expected value gets EAGAIN.
    let tid2 = rt.spawn_guest(entry, word);
    let ret2 = rt.join(tid2).unwrap();
    assert_eq!(ret2, 11, "EAGAIN on mismatch");
}

#[test]
fn guest_mutex_serialises_counter() {
    let rt = ThreadRuntime::new();
    let mem = rt.memory().clone();
    let counter = 0x0065_0000u64;
    let mutex_va = 0x0065_0100u64;
    let params = 0x0065_0200u64;
    mem.alloc_at(counter, 0x3000, PROT_READ | PROT_WRITE).unwrap();
    mem.write_u64(counter, 0).unwrap();
    mem.write_u64(params, counter).unwrap();
    mem.write_u64(params + 8, mutex_va).unwrap();
    // Iteration counter starts at -300 and counts up to zero (CBNZ loop).
    mem.write_u64(params + 16, (-300i64) as u64).unwrap();

    let slot_lock = mem.allocate_hle_slot("pthread_mutex_lock").unwrap();
    let slot_unlock = mem.allocate_hle_slot("pthread_mutex_unlock").unwrap();
    let entry = 0x0040_0000;
    let mut code = vec![stp_pre(29, 30, -2)];
    code.push(ldr_u64(19, 0, 0));
    code.push(ldr_u64(20, 0, 8));
    code.push(ldr_u64(21, 0, 16));
    let loop_idx = code.len();
    code.push(orr_mov(0, 20));
    code.extend(load_imm64(9, slot_lock));
    code.push(blr(9));
    code.push(ldr_u64(1, 19, 0));
    code.push(add_imm(1, 1, 1));
    code.push(str_u64(1, 19, 0));
    code.push(orr_mov(0, 20));
    code.extend(load_imm64(9, slot_unlock));
    code.push(blr(9));
    code.push(add_imm(21, 21, 1));
    let rel = loop_idx as i32 - code.len() as i32;
    code.push(cbnz_rel(21, rel));
    code.push(movz64(0, 0, 0));
    code.push(ldp_post(29, 30, 2));
    code.push(ret());
    emit_code(&mem, entry, &code);

    let tids: Vec<u64> = (0..4).map(|_| rt.spawn_guest(entry, params)).collect();
    for tid in tids {
        rt.join(tid).unwrap();
    }
    assert_eq!(mem.read_u64(counter).unwrap(), 1200);
    assert!(rt.mutexes().lock_calls() >= 1200);
}

#[test]
fn guest_tls_keys_are_per_thread() {
    let rt = ThreadRuntime::new();
    let mem = rt.memory().clone();
    let key = rt.tls().key_create();
    assert!(key >= 1);

    let slot_set = mem.allocate_hle_slot("pthread_setspecific").unwrap();
    let slot_get = mem.allocate_hle_slot("pthread_getspecific").unwrap();
    let entry = 0x0040_0000;
    // Guest: setspecific(key, x0); return getspecific(key).
    let mut code = vec![stp_pre(29, 30, -2)];
    code.push(orr_mov(19, 0));
    code.push(movz64(0, key as u16, 0));
    code.push(orr_mov(1, 19));
    code.extend(load_imm64(9, slot_set));
    code.push(blr(9));
    code.push(movz64(0, key as u16, 0));
    code.extend(load_imm64(9, slot_get));
    code.push(blr(9));
    code.push(ldp_post(29, 30, 2));
    code.push(ret());
    emit_code(&mem, entry, &code);

    let tids: Vec<u64> = (0..6u64)
        .map(|i| rt.spawn_guest(entry, 0x1000 + i * 7))
        .collect();
    let mut tpidrs = Vec::new();
    for (i, tid) in tids.iter().enumerate() {
        let got = rt.join(*tid).unwrap();
        assert_eq!(got, 0x1000 + i as u64 * 7u64, "TLS value must be per-thread");
        let info = rt.thread_info(*tid).unwrap();
        assert_ne!(info.tpidr_el0, 0);
        tpidrs.push(info.tpidr_el0);
    }
    tpidrs.sort_unstable();
    tpidrs.dedup();
    assert_eq!(tpidrs.len(), 6);

    // Rust-side slots work on the current thread ids too.
    let t1 = rt.run_closure(|rt, tid| {
        assert!(rt.tls().set_specific(tid, key, 111));
        rt.tls().get_specific(tid, key)
    });
    assert_eq!(t1.unwrap(), 111);
    assert!(!rt.tls().set_specific(999, 0, 1));
    assert!(!rt.tls().set_specific(999, 77, 1));
    // After the thread finished its slots are cleared.
    assert_eq!(rt.tls().thread_value_count(2), 0);
}

#[test]
fn rust_mutex_and_condvar_semantics() {
    let rt = ThreadRuntime::new();
    let mem = rt.memory().clone();
    let mutex_va = 0x0066_0000u64;
    let cond_va = 0x0066_0040u64;
    let counter = 0x0066_0080u64;
    let flag = 0x0066_00C0u64;
    mem.alloc_at(counter, 0x2000, PROT_READ | PROT_WRITE).unwrap();
    mem.write_u64(counter, 0).unwrap();
    mem.write_u32(flag, 0).unwrap();

    rt.mutexes().init(mutex_va);
    rt.condvars().init(cond_va);
    assert!(!rt.mutexes().is_locked(mutex_va));
    assert!(rt.mutexes().try_lock(mutex_va, 1));
    assert!(!rt.mutexes().try_lock(mutex_va, 2));
    assert!(rt.mutexes().try_lock(mutex_va, 1)); // recursive
    assert_eq!(rt.mutexes().recursion_depth(mutex_va), 2);
    assert!(rt.mutexes().unlock(mutex_va, 1));
    assert!(!rt.mutexes().unlock(mutex_va, 2)); // wrong owner
    assert!(rt.mutexes().unlock(mutex_va, 1));
    assert!(!rt.mutexes().is_locked(mutex_va));
    assert!(rt.mutexes().try_lock(mutex_va, 2));
    rt.mutexes().unlock(mutex_va, 2);

    // Real mutual exclusion: each thread holds the mutex across a short sleep
    // while doing a read-modify-write of the guest counter.
    let mut handles = Vec::new();
    for t in 0..4u64 {
        let rt2 = rt.clone();
        let mem2 = mem.clone();
        handles.push(std::thread::spawn(move || {
            for _ in 0..20 {
                rt2.mutexes().lock(mutex_va, 100 + t);
                let cur = mem2.read_u64(counter).unwrap();
                std::thread::sleep(Duration::from_micros(100));
                mem2.write_u64(counter, cur + 1).unwrap();
                assert!(rt2.mutexes().unlock(mutex_va, 100 + t));
            }
        }));
    }
    for h in handles {
        h.join().unwrap();
    }
    assert_eq!(mem.read_u64(counter).unwrap(), 80);
    assert!(rt.mutexes().lock_calls() >= 80);
    assert!(rt.mutexes().contention_events() > 0);

    // Condvar: two waiters block until the predicate flag is set and the
    // condvar is broadcast.
    let mut handles = Vec::new();
    for t in 0..2u64 {
        let rt2 = rt.clone();
        let mem2 = mem.clone();
        handles.push(std::thread::spawn(move || {
            let tid = 500 + t;
            rt2.mutexes().lock(mutex_va, tid);
            while mem2.read_u32(flag).unwrap() == 0 {
                rt2.condvars()
                    .wait(cond_va, rt2.mutexes(), mutex_va, tid)
                    .unwrap();
            }
            rt2.mutexes().unlock(mutex_va, tid);
            7u64
        }));
    }
    assert!(
        wait_until(Duration::from_secs(3), || rt.condvars().waiter_count(cond_va) == 2),
        "two condvar waiters should register"
    );
    rt.mutexes().lock(mutex_va, 1);
    mem.write_u32(flag, 1).unwrap();
    assert_eq!(rt.condvars().broadcast(cond_va), 2);
    rt.mutexes().unlock(mutex_va, 1);
    for h in handles {
        assert_eq!(h.join().unwrap(), 7);
    }
    assert!(rt.condvars().wait_calls() >= 2);
    assert!(rt.condvars().broadcast_calls() >= 1);
    // A timed wait returns false when nothing signals.
    let tid = 900;
    rt.mutexes().lock(mutex_va, tid);
    let woken = rt
        .condvars()
        .wait_timeout(cond_va, rt.mutexes(), mutex_va, tid, Duration::from_millis(25))
        .unwrap();
    assert!(!woken);
    assert!(rt.mutexes().is_locked(mutex_va));
    assert!(rt.mutexes().unlock(mutex_va, tid));
    assert_eq!(rt.condvars().signal(cond_va), false);
}

#[test]
fn panic_and_jit_errors_are_captured() {
    let rt = ThreadRuntime::new();

    // Panic inside a spawned closure is captured, not propagated to join().
    let tid = rt.spawn_closure(|_rt, _tid| -> u64 { panic!("boom-42") });
    let err = rt.join(tid).unwrap_err();
    match &err {
        ThreadError::Panic(msg) => assert!(msg.contains("boom-42"), "panic message: {msg}"),
        other => panic!("expected Panic, got {other:?}"),
    }
    assert!(err.to_string().contains("boom-42"));
    let info = rt.thread_info(tid).unwrap();
    assert_eq!(info.state, ThreadState::Failed);
    assert!(matches!(info.error, Some(ThreadError::Panic(_))));

    // A panic in an inline run is also captured.
    let inline = rt.run_closure(|_rt, _tid| -> u64 { panic!("inline-panic") });
    assert!(matches!(inline, Err(ThreadError::Panic(ref m)) if m.contains("inline-panic")));

    // An unimplemented guest opcode surfaces as a JIT error.
    let mem = rt.memory().clone();
    let bad_entry = 0x0040_0000u64;
    emit_code(&mem, bad_entry, &[0xFFFF_FFFF]);
    let bad_tid = rt.spawn_guest(bad_entry, 0);
    let bad_err = rt.join(bad_tid).unwrap_err();
    match &bad_err {
        ThreadError::Jit(msg) => {
            assert!(msg.contains("unimplemented") || msg.contains("opcode"), "jit error: {msg}")
        }
        other => panic!("expected Jit error, got {other:?}"),
    }
    let info = rt.thread_info(bad_tid).unwrap();
    assert_eq!(info.state, ThreadState::Failed);
    assert!(rt.stats().threads_failed >= 2);
}

#[test]
fn cooperative_fallback_and_os_thread_limit() {
    // Force cooperative mode: no OS threads at all; guest runs at join time.
    let rt = ThreadRuntime::with_config(RuntimeConfig {
        force_cooperative: true,
        ..Default::default()
    });
    let mem = rt.memory().clone();
    let entry = 0x0040_0000;
    emit_sum(&mem, entry);
    let tid = rt.spawn_guest(entry, 20);
    let info = rt.thread_info(tid).unwrap();
    assert!(info.cooperative);
    assert!(!info.os_thread);
    assert_eq!(info.state, ThreadState::Pending);
    assert_eq!(rt.stats().os_threads_spawned, 0);
    assert_eq!(rt.stats().cooperative_threads, 1);
    assert_eq!(rt.join(tid).unwrap(), 210);
    assert_eq!(rt.thread_info(tid).unwrap().state, ThreadState::Finished);
    assert_eq!(rt.stats().os_threads_spawned, 0);

    // With a limit of one live OS thread, the second thread falls back to
    // cooperative execution.
    let rt = ThreadRuntime::with_config(RuntimeConfig {
        max_os_threads: Some(1),
        ..Default::default()
    });
    let mem = rt.memory().clone();
    emit_sum(&mem, entry);
    let release = Arc::new(AtomicBool::new(false));
    let started = Arc::new(AtomicBool::new(false));
    let release2 = release.clone();
    let started2 = started.clone();
    let first = rt.spawn_closure(move |_rt, _tid| {
        started2.store(true, Ordering::SeqCst);
        while !release2.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(1));
        }
        5
    });
    assert!(wait_until(Duration::from_secs(3), || started.load(Ordering::SeqCst)));
    let second = rt.spawn_guest(entry, 9);
    assert!(rt.thread_info(second).unwrap().cooperative);
    assert!(!rt.thread_info(second).unwrap().os_thread);
    assert_eq!(rt.join(second).unwrap(), 45);
    release.store(true, Ordering::SeqCst);
    assert_eq!(rt.join(first).unwrap(), 5);
    assert_eq!(rt.stats().os_threads_spawned, 1);
    assert_eq!(rt.stats().cooperative_threads, 1);
}

#[test]
fn detach_semantics() {
    let rt = ThreadRuntime::new();
    let done = Arc::new(AtomicBool::new(false));
    let gate = Arc::new(AtomicBool::new(false));
    let done2 = done.clone();
    let gate2 = gate.clone();
    let tid = rt.spawn_closure(move |_rt, _tid| {
        while !gate2.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(1));
        }
        done2.store(true, Ordering::SeqCst);
        99
    });
    rt.detach(tid).unwrap();
    assert!(rt.thread_info(tid).unwrap().detached);
    assert!(matches!(
        rt.join(tid),
        Err(ThreadError::Detached(_)) | Err(ThreadError::InvalidThread(_))
    ));
    gate.store(true, Ordering::SeqCst);
    assert!(wait_until(Duration::from_secs(3), || done.load(Ordering::SeqCst)));
    assert!(
        wait_until(Duration::from_secs(3), || rt.thread_info(tid).is_none()),
        "detached thread record should be reaped when it finishes"
    );
    assert_eq!(rt.live_thread_count(), 0);

    // Detaching a pending cooperative thread runs it inline and reaps it.
    let rt = ThreadRuntime::with_config(RuntimeConfig {
        force_cooperative: true,
        ..Default::default()
    });
    let flag = Arc::new(AtomicUsize::new(0));
    let flag2 = flag.clone();
    let tid = rt.spawn_closure(move |_rt, _tid| {
        flag2.store(7, Ordering::SeqCst);
        3
    });
    rt.detach(tid).unwrap();
    assert_eq!(flag.load(Ordering::SeqCst), 7);
    assert!(rt.thread_info(tid).is_none());
    assert!(matches!(rt.detach(tid), Err(ThreadError::InvalidThread(_))));
    assert!(matches!(rt.join(999_999), Err(ThreadError::InvalidThread(_))));
}

fn branch_rel(rel: i32) -> u32 {
    0x1400_0000 | ((rel as u32) & 0x03FF_FFFF)
}

#[test]
fn guest_pthread_self_identifies_running_thread_and_exit_sets_retval() {
    let rt = ThreadRuntime::new();
    let mem = rt.memory().clone();
    let slot_self = mem.allocate_hle_slot("pthread_self").unwrap();
    let slot_exit = mem.allocate_hle_slot("pthread_exit").unwrap();
    let self_entry = 0x0040_0000u64;
    {
        let mut code = vec![stp_pre(29, 30, -2)];
        code.extend(load_imm64(9, slot_self));
        code.push(blr(9));
        code.push(ldp_post(29, 30, 2));
        code.push(ret());
        emit_code(&mem, self_entry, &code);
    }
    let exit_entry = 0x0040_1000u64;
    {
        let mut code = vec![stp_pre(29, 30, -2)];
        code.extend(load_imm64(0, 0xABCD));
        code.extend(load_imm64(9, slot_exit));
        code.push(blr(9));
        code.push(movz64(0, 0, 0));
        code.push(ldp_post(29, 30, 2));
        code.push(ret());
        emit_code(&mem, exit_entry, &code);
    }

    // Each guest thread observes its own registry id through pthread_self.
    let tids: Vec<u64> = (0..4).map(|_| rt.spawn_guest(self_entry, 0)).collect();
    for tid in tids {
        assert_eq!(rt.join(tid).unwrap(), tid, "pthread_self == spawned id");
    }

    // pthread_exit(value) propagates the value as the join result.
    let exit_tid = rt.spawn_guest(exit_entry, 0);
    assert_eq!(rt.join(exit_tid).unwrap(), 0xABCD);

    // Inside a closure run on an OS worker, current_tid matches the registry
    // id, and a nested run_guest temporarily installs its own id without
    // disturbing the outer value afterwards.
    let seen = Arc::new(AtomicUsize::new(0));
    let seen2 = seen.clone();
    let tid = rt.spawn_closure(move |rt, tid| {
        assert_eq!(rt.current_tid(), Some(tid));
        let inner_tid = rt.run_guest(self_entry, 0).unwrap();
        assert_ne!(inner_tid, tid, "nested run_guest gets a fresh id");
        assert_eq!(rt.current_tid(), Some(tid), "outer id restored");
        seen2.store(tid as usize, Ordering::SeqCst);
        1
    });
    assert_eq!(rt.join(tid).unwrap(), 1);
    assert_eq!(seen.load(Ordering::SeqCst) as u64, tid);
}

#[test]
fn os_thread_slots_are_reused_after_join_and_detach() {
    // With a single live OS-thread slot, sequentially joined threads must keep
    // freeing their slot; a leaked reservation would force cooperative
    // fallback on the next spawn.
    let rt = ThreadRuntime::with_config(RuntimeConfig {
        max_os_threads: Some(1),
        ..Default::default()
    });
    for i in 0..64u64 {
        let tid = rt.spawn_closure(move |_rt, _tid| i);
        let info = rt.thread_info(tid).unwrap();
        assert!(
            info.os_thread && !info.cooperative,
            "iteration {i} must run on an OS thread"
        );
        assert_eq!(rt.join(tid).unwrap(), i);
    }
    assert_eq!(rt.stats().os_threads_spawned, 64);
    assert_eq!(rt.stats().cooperative_threads, 0);

    // A detached OS thread also releases its slot and is reaped.
    let gate = Arc::new(AtomicBool::new(false));
    let done = Arc::new(AtomicBool::new(false));
    let gate2 = gate.clone();
    let done2 = done.clone();
    let det = rt.spawn_closure(move |_rt, _tid| {
        while !gate2.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(1));
        }
        done2.store(true, Ordering::SeqCst);
        5
    });
    assert!(rt.thread_info(det).unwrap().os_thread);
    rt.detach(det).unwrap();
    gate.store(true, Ordering::SeqCst);
    assert!(wait_until(Duration::from_secs(3), || done.load(Ordering::SeqCst)));
    assert!(
        wait_until(Duration::from_secs(3), || rt.thread_info(det).is_none()),
        "detached OS thread record must be reaped"
    );
    let next = rt.spawn_closure(|_rt, _tid| 77);
    let info = rt.thread_info(next).unwrap();
    assert!(info.os_thread, "slot released by detached thread");
    assert_eq!(rt.join(next).unwrap(), 77);
    assert_eq!(rt.live_thread_count(), 0);
}

#[test]
fn guest_condvar_wait_blocks_until_broadcast() {
    let rt = ThreadRuntime::new();
    let mem = rt.memory().clone();
    let mutex_va = 0x0070_0000u64;
    let cond_va = 0x0070_0040u64;
    let counter = 0x0070_0080u64;
    let params = 0x0070_0100u64;
    mem.alloc_at(0x0070_0000, 0x3000, PROT_READ | PROT_WRITE)
        .unwrap();
    mem.write_u64(counter, 0).unwrap();
    mem.write_u64(params, mutex_va).unwrap();
    mem.write_u64(params + 8, cond_va).unwrap();
    mem.write_u64(params + 16, counter).unwrap();

    let slot_lock = mem.allocate_hle_slot("pthread_mutex_lock").unwrap();
    let slot_wait = mem.allocate_hle_slot("pthread_cond_wait").unwrap();
    let slot_unlock = mem.allocate_hle_slot("pthread_mutex_unlock").unwrap();

    let entry = 0x0040_0000u64;
    let mut code = vec![stp_pre(29, 30, -2)];
    code.push(orr_mov(19, 0)); // params
    code.push(ldr_u64(20, 19, 0)); // mutex
    code.push(ldr_u64(21, 19, 8)); // cond
    code.push(ldr_u64(22, 19, 16)); // counter ptr
    code.push(orr_mov(0, 20));
    code.extend(load_imm64(9, slot_lock));
    code.push(blr(9));
    let loop_idx = code.len();
    code.push(ldr_u64(1, 22, 0));
    let cbnz_idx = code.len();
    code.push(cbnz_rel(1, 0)); // patched to skip wait when counter != 0
    code.push(orr_mov(0, 21));
    code.push(orr_mov(1, 20));
    code.extend(load_imm64(9, slot_wait));
    code.push(blr(9));
    let back = loop_idx as i32 - code.len() as i32;
    code.push(branch_rel(back));
    let done_idx = code.len();
    code[cbnz_idx] = cbnz_rel(1, (done_idx - cbnz_idx) as i32);
    code.push(ldr_u64(1, 22, 0));
    code.push(add_imm(1, 1, 1));
    code.push(str_u64(1, 22, 0));
    code.push(orr_mov(0, 20));
    code.extend(load_imm64(9, slot_unlock));
    code.push(blr(9));
    code.push(movz64(0, 1, 0));
    code.push(ldp_post(29, 30, 2));
    code.push(ret());
    emit_code(&mem, entry, &code);

    let tids: Vec<u64> = (0..2).map(|_| rt.spawn_guest(entry, params)).collect();
    assert!(
        wait_until(Duration::from_secs(3), || rt.condvars().waiter_count(cond_va) == 2),
        "both guest threads should block on the condvar"
    );
    // Both workers are Running while blocked, not Pending.
    for &tid in &tids {
        assert_eq!(rt.thread_info(tid).unwrap().state, ThreadState::Running);
    }
    rt.mutexes().lock(mutex_va, 1);
    mem.write_u64(counter, 1).unwrap();
    assert_eq!(rt.condvars().broadcast(cond_va), 2);
    rt.mutexes().unlock(mutex_va, 1);
    for &tid in &tids {
        assert_eq!(rt.join(tid).unwrap(), 1);
    }
    assert_eq!(mem.read_u64(counter).unwrap(), 3);
    assert!(rt.condvars().wait_calls() >= 2);
}

#[test]
fn futex_queue_cleanup_repeated_wait_wake_cycles_do_not_lose_wakes() {
    let rt = ThreadRuntime::new();
    let mem = rt.memory().clone();
    let addr = 0x0071_0000u64;
    mem.alloc_at(addr, 0x1000, PROT_READ | PROT_WRITE).unwrap();
    for i in 0..50u32 {
        mem.write_u32(addr, 0).unwrap();
        let rt2 = rt.clone();
        let mem2 = mem.clone();
        let waiter = std::thread::spawn(move || {
            rt2.futex().wait(&mem2, addr, 0).unwrap()
        });
        assert!(
            wait_until(Duration::from_secs(3), || rt.futex().waiter_count(addr) == 1),
            "iteration {i} waiter registered"
        );
        mem.write_u32(addr, i + 1).unwrap();
        assert_eq!(rt.futex().wake(addr, 1), 1, "iteration {i} woke waiter");
        assert_eq!(waiter.join().unwrap(), FutexWaitResult::Woken);
        assert_eq!(rt.futex().waiter_count(addr), 0);
    }
}
