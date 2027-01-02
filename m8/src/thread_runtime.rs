// SPDX-License-Identifier: GPL-3.0-or-later
//! Real OS-thread runtime for the M8 ARM64 JIT.
//!
//! Each guest thread runs on its own host OS thread with its own
//! [`CraneliftArm64Jit`](crate::arm64_jit::CraneliftArm64Jit) (or Dynarmic)
//! backend, [`Arm64CpuState`], `BionicSyscalls` context and `HleRegistry`.
//! Guest memory is shared through [`SharedGuestMemory`] (a mutex-protected
//! `GuestMemory`); every JIT slice holds the memory lock only while a block
//! executes, so blocking primitives (futex / mutex / condvar / join) never
//! hold it.
//!
//! The module implements:
//! - pthread_create / join / detach / self / equal / exit semantics with a
//!   thread registry and a cooperative fallback when OS threads are disabled,
//!   exhausted, or fail to spawn;
//! - futex wait/wake, mutex and condvar tables keyed by guest address, with
//!   atomic guest-word helpers (`compare_exchange`, `fetch_add`, ...);
//! - per-thread TLS key slots (`pthread_key_*`) plus a per-thread `tpidr_el0`
//!   guest block;
//! - panic and JIT-error capture: worker failures surface through [`join`] as
//!   [`ThreadError::Panic`] / [`ThreadError::Jit`].
//!
//! Guest code reaches the real primitives through HLE trampolines: the worker
//! loop intercepts the thread/synchronisation symbols before the generic HLE
//! dispatcher sees them (see [`intercept_guest_hle`]).

use crate::angle_gles::AngleGles;
use crate::arm64_jit::{Arm64Backend, Arm64CpuState, CraneliftArm64Jit, RunStats};
use crate::gpu_hw::HardwareGpu;
use crate::hle_thunks::HleRegistry;
use crate::memory::{GuestMemory, PAGE_SIZE, PROT_READ, PROT_WRITE, EXIT_SENTINEL_VA};
use crate::syscall_bionic::BionicSyscalls;
use anyhow::Result;
use std::cell::Cell;
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

// ---------------------------------------------------------------------------
// Shared guest memory
// ---------------------------------------------------------------------------

/// A `GuestMemory` shared between host threads.
///
/// Guest memory itself is a plain byte store, so concurrent access is
/// serialized by a single mutex. Because every read/write/atomic operation
/// below takes that mutex, the `atomic_*` helpers provide sequentially
/// consistent semantics for guest words even when the JIT code itself only
/// performs ordinary loads and stores inside a locked block.
#[derive(Clone)]
pub struct SharedGuestMemory {
    inner: Arc<Mutex<GuestMemory>>,
}

impl Default for SharedGuestMemory {
    fn default() -> Self {
        Self::new()
    }
}

impl SharedGuestMemory {
    pub fn new() -> Self {
        Self::from_guest(GuestMemory::new())
    }

    pub fn from_guest(mem: GuestMemory) -> Self {
        Self {
            inner: Arc::new(Mutex::new(mem)),
        }
    }

    fn lock_mem(&self) -> MutexGuard<'_, GuestMemory> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Run a closure with shared access to the underlying `GuestMemory`.
    pub fn with<R>(&self, f: impl FnOnce(&GuestMemory) -> R) -> R {
        let guard = self.lock_mem();
        f(&guard)
    }

    /// Run a closure with exclusive access to the underlying `GuestMemory`.
    pub fn with_mut<R>(&self, f: impl FnOnce(&mut GuestMemory) -> R) -> R {
        let mut guard = self.lock_mem();
        f(&mut guard)
    }

    /// Lock the underlying guest memory directly (used by the JIT worker loop).
    pub fn lock(&self) -> MutexGuard<'_, GuestMemory> {
        self.lock_mem()
    }

    pub fn alloc_at(&self, va: u64, size: u64, prot: u32) -> Result<u64> {
        self.with_mut(|m| m.alloc_at(va, size, prot))
    }

    pub fn mmap(&self, addr_hint: u64, len: u64, prot: u32) -> Result<u64> {
        self.with_mut(|m| m.mmap(addr_hint, len, prot))
    }

    pub fn munmap(&self, addr: u64, len: u64) -> i64 {
        self.with_mut(|m| m.munmap(addr, len))
    }

    pub fn allocate_hle_slot(&self, symbol: &str) -> Result<u64> {
        self.with_mut(|m| m.allocate_hle_slot(symbol))
    }

    pub fn lookup_hle_symbol(&self, va: u64) -> Option<String> {
        self.with(|m| m.lookup_hle_symbol(va).map(|s| s.to_string()))
    }

    pub fn read_u8(&self, va: u64) -> Result<u8> {
        self.with(|m| m.read_u8(va))
    }

    pub fn write_u8(&self, va: u64, val: u8) -> Result<()> {
        self.with_mut(|m| m.write_u8(va, val))
    }

    pub fn read_u32(&self, va: u64) -> Result<u32> {
        self.with(|m| m.read_u32(va))
    }

    pub fn write_u32(&self, va: u64, val: u32) -> Result<()> {
        self.with_mut(|m| m.write_u32(va, val))
    }

    pub fn read_u64(&self, va: u64) -> Result<u64> {
        self.with(|m| m.read_u64(va))
    }

    pub fn write_u64(&self, va: u64, val: u64) -> Result<()> {
        self.with_mut(|m| m.write_u64(va, val))
    }

    pub fn read_bytes(&self, va: u64, out: &mut [u8]) -> Result<()> {
        self.with(|m| m.read_bytes(va, out))
    }

    pub fn write_bytes(&self, va: u64, bytes: &[u8]) -> Result<()> {
        self.with_mut(|m| m.write_bytes(va, bytes))
    }

    pub fn read_cstr(&self, va: u64, max_len: usize) -> Result<String> {
        self.with(|m| m.read_cstr(va, max_len))
    }

    pub fn write_cstr(&self, va: u64, s: &str) -> Result<()> {
        self.with_mut(|m| m.write_cstr(va, s))
    }

    pub fn mapped_region_count(&self) -> usize {
        self.with(|m| m.mapped_region_count())
    }

    // -- Atomic guest-word helpers -----------------------------------------

    pub fn atomic_load_u32(&self, va: u64) -> Result<u32> {
        self.read_u32(va)
    }

    pub fn atomic_store_u32(&self, va: u64, val: u32) -> Result<()> {
        self.write_u32(va, val)
    }

    pub fn atomic_load_u64(&self, va: u64) -> Result<u64> {
        self.read_u64(va)
    }

    pub fn atomic_store_u64(&self, va: u64, val: u64) -> Result<()> {
        self.write_u64(va, val)
    }

    /// Compare-and-swap a 32-bit guest word. Returns `Ok(Ok(previous))` when
    /// the swap happened, `Ok(Err(previous))` when the value differed.
    pub fn compare_exchange_u32(
        &self,
        va: u64,
        expected: u32,
        desired: u32,
    ) -> Result<std::result::Result<u32, u32>> {
        let mut guard = self.lock_mem();
        let cur = guard.read_u32(va)?;
        if cur == expected {
            guard.write_u32(va, desired)?;
            Ok(Ok(cur))
        } else {
            Ok(Err(cur))
        }
    }

    /// Compare-and-swap a 64-bit guest word (see [`Self::compare_exchange_u32`]).
    pub fn compare_exchange_u64(
        &self,
        va: u64,
        expected: u64,
        desired: u64,
    ) -> Result<std::result::Result<u64, u64>> {
        let mut guard = self.lock_mem();
        let cur = guard.read_u64(va)?;
        if cur == expected {
            guard.write_u64(va, desired)?;
            Ok(Ok(cur))
        } else {
            Ok(Err(cur))
        }
    }

    /// Atomically add `delta` to a 32-bit guest word, returning the old value.
    pub fn fetch_add_u32(&self, va: u64, delta: u32) -> Result<u32> {
        let mut guard = self.lock_mem();
        let old = guard.read_u32(va)?;
        guard.write_u32(va, old.wrapping_add(delta))?;
        Ok(old)
    }

    pub fn fetch_sub_u32(&self, va: u64, delta: u32) -> Result<u32> {
        let mut guard = self.lock_mem();
        let old = guard.read_u32(va)?;
        guard.write_u32(va, old.wrapping_sub(delta))?;
        Ok(old)
    }

    /// Atomically add `delta` to a 64-bit guest word, returning the old value.
    pub fn fetch_add_u64(&self, va: u64, delta: u64) -> Result<u64> {
        let mut guard = self.lock_mem();
        let old = guard.read_u64(va)?;
        guard.write_u64(va, old.wrapping_add(delta))?;
        Ok(old)
    }

    pub fn fetch_sub_u64(&self, va: u64, delta: u64) -> Result<u64> {
        let mut guard = self.lock_mem();
        let old = guard.read_u64(va)?;
        guard.write_u64(va, old.wrapping_sub(delta))?;
        Ok(old)
    }

    pub fn fetch_or_u32(&self, va: u64, mask: u32) -> Result<u32> {
        let mut guard = self.lock_mem();
        let old = guard.read_u32(va)?;
        guard.write_u32(va, old | mask)?;
        Ok(old)
    }

    pub fn fetch_and_u32(&self, va: u64, mask: u32) -> Result<u32> {
        let mut guard = self.lock_mem();
        let old = guard.read_u32(va)?;
        guard.write_u32(va, old & mask)?;
        Ok(old)
    }

    pub fn swap_u32(&self, va: u64, val: u32) -> Result<u32> {
        let mut guard = self.lock_mem();
        let old = guard.read_u32(va)?;
        guard.write_u32(va, val)?;
        Ok(old)
    }

    pub fn swap_u64(&self, va: u64, val: u64) -> Result<u64> {
        let mut guard = self.lock_mem();
        let old = guard.read_u64(va)?;
        guard.write_u64(va, val)?;
        Ok(old)
    }
}

// ---------------------------------------------------------------------------
// Futex
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FutexWaitResult {
    /// Woken by a matching [`FutexTable::wake`].
    Woken,
    /// The guest word no longer equals the expected value; nothing was waited.
    Mismatch(u32),
    /// The timeout elapsed before a wake arrived.
    TimedOut,
}

struct FutexQueue {
    state: Mutex<FutexQueueState>,
    cv: Condvar,
}

struct FutexQueueState {
    next_ticket: u64,
    /// ticket -> released; entries are removed by their waiter.
    slots: BTreeMap<u64, bool>,
}

pub struct FutexTable {
    queues: Mutex<HashMap<u64, Arc<FutexQueue>>>,
    wait_calls: AtomicU64,
    wake_calls: AtomicU64,
}

impl Default for FutexTable {
    fn default() -> Self {
        Self::new()
    }
}

impl FutexTable {
    pub fn new() -> Self {
        Self {
            queues: Mutex::new(HashMap::new()),
            wait_calls: AtomicU64::new(0),
            wake_calls: AtomicU64::new(0),
        }
    }

    pub fn wait_calls(&self) -> u64 {
        self.wait_calls.load(Ordering::Relaxed)
    }

    pub fn wake_calls(&self) -> u64 {
        self.wake_calls.load(Ordering::Relaxed)
    }

    pub fn waiter_count(&self, addr: u64) -> usize {
        let q = {
            let map = self.queues.lock().unwrap_or_else(|p| p.into_inner());
            map.get(&addr).cloned()
        };
        match q {
            Some(q) => {
                let st = q.state.lock().unwrap_or_else(|p| p.into_inner());
                st.slots.len()
            }
            None => 0,
        }
    }

    fn maybe_cleanup(&self, addr: u64, queue: &Arc<FutexQueue>) {
        // Lock order is always `queues` -> `queue.state`. Removing an empty
        // queue while holding both locks guarantees no waiter can be in the
        // middle of registering on it (see `wait_inner`).
        let mut map = self.queues.lock().unwrap_or_else(|p| p.into_inner());
        let empty = {
            let st = queue.state.lock().unwrap_or_else(|p| p.into_inner());
            st.slots.is_empty()
        };
        if empty {
            if let Some(existing) = map.get(&addr) {
                if Arc::ptr_eq(existing, queue) {
                    map.remove(&addr);
                }
            }
        }
    }

    /// Block until `mem[addr] != expected` or a wake arrives.
    pub fn wait(
        &self,
        mem: &SharedGuestMemory,
        addr: u64,
        expected: u32,
    ) -> Result<FutexWaitResult> {
        self.wait_inner(mem, addr, expected, None)
    }

    /// Like [`Self::wait`] but returns `TimedOut` after `timeout`.
    pub fn wait_timeout(
        &self,
        mem: &SharedGuestMemory,
        addr: u64,
        expected: u32,
        timeout: Duration,
    ) -> Result<FutexWaitResult> {
        self.wait_inner(mem, addr, expected, Some(timeout))
    }

    fn wait_inner(
        &self,
        mem: &SharedGuestMemory,
        addr: u64,
        expected: u32,
        timeout: Option<Duration>,
    ) -> Result<FutexWaitResult> {
        self.wait_calls.fetch_add(1, Ordering::Relaxed);
        // Register while holding the queue-map lock so a concurrent cleanup
        // cannot unlink the queue between lookup and slot insertion.
        let (q, ticket) = {
            let mut map = self.queues.lock().unwrap_or_else(|p| p.into_inner());
            let q = map
                .entry(addr)
                .or_insert_with(|| {
                    Arc::new(FutexQueue {
                        state: Mutex::new(FutexQueueState {
                            next_ticket: 1,
                            slots: BTreeMap::new(),
                        }),
                        cv: Condvar::new(),
                    })
                })
                .clone();
            let mut st = q.state.lock().unwrap_or_else(|p| p.into_inner());
            let ticket = st.next_ticket;
            st.next_ticket += 1;
            st.slots.insert(ticket, false);
            drop(st);
            drop(map);
            (q, ticket)
        };
        // Re-lock the queue state; a concurrent wake may already have marked
        // the ticket as released, which the wait loop below observes.
        let mut st = q.state.lock().unwrap_or_else(|p| p.into_inner());

        let cur = match mem.read_u32(addr) {
            Ok(v) => v,
            Err(e) => {
                st.slots.remove(&ticket);
                drop(st);
                self.maybe_cleanup(addr, &q);
                return Err(e);
            }
        };
        if cur != expected {
            st.slots.remove(&ticket);
            drop(st);
            self.maybe_cleanup(addr, &q);
            return Ok(FutexWaitResult::Mismatch(cur));
        }

        let result = match timeout {
            None => {
                while !st.slots.get(&ticket).copied().unwrap_or(true) {
                    st = q.cv.wait(st).unwrap_or_else(|p| p.into_inner());
                }
                FutexWaitResult::Woken
            }
            Some(limit) => {
                let deadline = Instant::now() + limit;
                loop {
                    if st.slots.get(&ticket).copied().unwrap_or(true) {
                        break FutexWaitResult::Woken;
                    }
                    let now = Instant::now();
                    if now >= deadline {
                        break FutexWaitResult::TimedOut;
                    }
                    let (guard, wait_res) = q
                        .cv
                        .wait_timeout(st, deadline - now)
                        .unwrap_or_else(|p| p.into_inner());
                    st = guard;
                    if !wait_res.timed_out() && st.slots.get(&ticket).copied().unwrap_or(true) {
                        break FutexWaitResult::Woken;
                    }
                }
            }
        };

        st.slots.remove(&ticket);
        drop(st);
        self.maybe_cleanup(addr, &q);
        Ok(result)
    }

    /// Wake up to `count` waiters on `addr`; returns how many were woken.
    pub fn wake(&self, addr: u64, count: usize) -> usize {
        self.wake_calls.fetch_add(1, Ordering::Relaxed);
        let q = {
            let map = self.queues.lock().unwrap_or_else(|p| p.into_inner());
            match map.get(&addr) {
                Some(q) => q.clone(),
                None => return 0,
            }
        };
        let mut st = q.state.lock().unwrap_or_else(|p| p.into_inner());
        let mut woken = 0usize;
        for (_ticket, released) in st.slots.iter_mut() {
            if woken >= count {
                break;
            }
            if !*released {
                *released = true;
                woken += 1;
            }
        }
        drop(st);
        if woken > 0 {
            q.cv.notify_all();
        }
        woken
    }

    /// Wake every waiter on `addr`.
    pub fn wake_all(&self, addr: u64) -> usize {
        let count = self.waiter_count(addr);
        if count == 0 {
            0
        } else {
            self.wake(addr, count)
        }
    }
}

// ---------------------------------------------------------------------------
// Mutex
// ---------------------------------------------------------------------------

struct GuestMutex {
    state: Mutex<GuestMutexState>,
    cv: Condvar,
}

struct GuestMutexState {
    owner: Option<u64>,
    depth: u32,
}

pub struct MutexTable {
    entries: Mutex<HashMap<u64, Arc<GuestMutex>>>,
    lock_calls: AtomicU64,
    contention_events: AtomicU64,
    trylock_calls: AtomicU64,
}

impl Default for MutexTable {
    fn default() -> Self {
        Self::new()
    }
}

impl MutexTable {
    pub fn new() -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
            lock_calls: AtomicU64::new(0),
            contention_events: AtomicU64::new(0),
            trylock_calls: AtomicU64::new(0),
        }
    }

    pub fn lock_calls(&self) -> u64 {
        self.lock_calls.load(Ordering::Relaxed)
    }

    pub fn contention_events(&self) -> u64 {
        self.contention_events.load(Ordering::Relaxed)
    }

    pub fn trylock_calls(&self) -> u64 {
        self.trylock_calls.load(Ordering::Relaxed)
    }

    pub fn init(&self, va: u64) {
        let mut map = self.entries.lock().unwrap_or_else(|p| p.into_inner());
        map.entry(va).or_insert_with(|| {
            Arc::new(GuestMutex {
                state: Mutex::new(GuestMutexState {
                    owner: None,
                    depth: 0,
                }),
                cv: Condvar::new(),
            })
        });
    }

    fn entry_for(&self, va: u64) -> Arc<GuestMutex> {
        let mut map = self.entries.lock().unwrap_or_else(|p| p.into_inner());
        map.entry(va)
            .or_insert_with(|| {
                Arc::new(GuestMutex {
                    state: Mutex::new(GuestMutexState {
                        owner: None,
                        depth: 0,
                    }),
                    cv: Condvar::new(),
                })
            })
            .clone()
    }

    /// Acquire the mutex at `va` for thread `tid`, blocking while it is held
    /// by another thread. Recursive locking by the owner increments the depth.
    pub fn lock(&self, va: u64, tid: u64) {
        self.lock_calls.fetch_add(1, Ordering::Relaxed);
        let entry = self.entry_for(va);
        let mut st = entry.state.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(owner) = st.owner {
            if owner == tid {
                st.depth += 1;
                return;
            }
            self.contention_events.fetch_add(1, Ordering::Relaxed);
            while let Some(owner) = st.owner {
                if owner == tid {
                    break;
                }
                st = entry.cv.wait(st).unwrap_or_else(|p| p.into_inner());
            }
        }
        if st.owner == Some(tid) {
            st.depth += 1;
        } else {
            st.owner = Some(tid);
            st.depth = 1;
        }
    }

    /// Try to acquire the mutex without blocking.
    pub fn try_lock(&self, va: u64, tid: u64) -> bool {
        self.trylock_calls.fetch_add(1, Ordering::Relaxed);
        let entry = self.entry_for(va);
        let mut st = entry.state.lock().unwrap_or_else(|p| p.into_inner());
        match st.owner {
            None => {
                st.owner = Some(tid);
                st.depth = 1;
                true
            }
            Some(owner) if owner == tid => {
                st.depth += 1;
                true
            }
            Some(_) => false,
        }
    }

    /// Release one level of the mutex. Returns `false` if `tid` is not the owner.
    pub fn unlock(&self, va: u64, tid: u64) -> bool {
        let entry = {
            let map = self.entries.lock().unwrap_or_else(|p| p.into_inner());
            match map.get(&va) {
                Some(e) => e.clone(),
                None => return false,
            }
        };
        let mut st = entry.state.lock().unwrap_or_else(|p| p.into_inner());
        if st.owner != Some(tid) || st.depth == 0 {
            return false;
        }
        st.depth -= 1;
        if st.depth == 0 {
            st.owner = None;
            drop(st);
            entry.cv.notify_one();
        }
        true
    }

    pub fn destroy(&self, va: u64) -> bool {
        // Keep the entry in the table: another thread may already hold an
        // `Arc` to it and be about to lock. Removing it here could split
        // existing and new callers across two distinct mutex objects. A
        // destroyed-and-reinitialised mutex at the same address simply reuses
        // the unlocked entry.
        let map = self.entries.lock().unwrap_or_else(|p| p.into_inner());
        match map.get(&va) {
            Some(e) => {
                let st = e.state.lock().unwrap_or_else(|p| p.into_inner());
                st.owner.is_none() && st.depth == 0
            }
            None => false,
        }
    }

    pub fn is_locked(&self, va: u64) -> bool {
        let entry = {
            let map = self.entries.lock().unwrap_or_else(|p| p.into_inner());
            map.get(&va).cloned()
        };
        match entry {
            Some(e) => {
                let st = e.state.lock().unwrap_or_else(|p| p.into_inner());
                st.owner.is_some()
            }
            None => false,
        }
    }

    pub fn recursion_depth(&self, va: u64) -> u32 {
        let entry = {
            let map = self.entries.lock().unwrap_or_else(|p| p.into_inner());
            map.get(&va).cloned()
        };
        match entry {
            Some(e) => {
                let st = e.state.lock().unwrap_or_else(|p| p.into_inner());
                st.depth
            }
            None => 0,
        }
    }
}

// ---------------------------------------------------------------------------
// Condition variable
// ---------------------------------------------------------------------------

struct GuestCondvar {
    state: Mutex<CondvarState>,
    cv: Condvar,
}

struct CondvarState {
    next_ticket: u64,
    /// ticket -> released; entries are removed by their waiter.
    slots: BTreeMap<u64, bool>,
}

pub struct CondvarTable {
    entries: Mutex<HashMap<u64, Arc<GuestCondvar>>>,
    wait_calls: AtomicU64,
    signal_calls: AtomicU64,
    broadcast_calls: AtomicU64,
}

impl Default for CondvarTable {
    fn default() -> Self {
        Self::new()
    }
}

impl CondvarTable {
    pub fn new() -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
            wait_calls: AtomicU64::new(0),
            signal_calls: AtomicU64::new(0),
            broadcast_calls: AtomicU64::new(0),
        }
    }

    pub fn wait_calls(&self) -> u64 {
        self.wait_calls.load(Ordering::Relaxed)
    }

    pub fn signal_calls(&self) -> u64 {
        self.signal_calls.load(Ordering::Relaxed)
    }

    pub fn broadcast_calls(&self) -> u64 {
        self.broadcast_calls.load(Ordering::Relaxed)
    }

    fn entry_for(&self, va: u64) -> Arc<GuestCondvar> {
        let mut map = self.entries.lock().unwrap_or_else(|p| p.into_inner());
        map.entry(va)
            .or_insert_with(|| {
                Arc::new(GuestCondvar {
                    state: Mutex::new(CondvarState {
                        next_ticket: 1,
                        slots: BTreeMap::new(),
                    }),
                    cv: Condvar::new(),
                })
            })
            .clone()
    }

    fn maybe_cleanup(&self, va: u64, entry: &Arc<GuestCondvar>) {
        // Hold the map lock while checking emptiness so a waiter that looked
        // up this entry cannot insert a ticket after it was unlinked.
        let mut map = self.entries.lock().unwrap_or_else(|p| p.into_inner());
        let empty = {
            let st = entry.state.lock().unwrap_or_else(|p| p.into_inner());
            st.slots.is_empty()
        };
        if empty {
            if let Some(existing) = map.get(&va) {
                if Arc::ptr_eq(existing, entry) {
                    map.remove(&va);
                }
            }
        }
    }

    pub fn init(&self, va: u64) {
        let _ = self.entry_for(va);
    }

    pub fn destroy(&self, va: u64) -> bool {
        let mut map = self.entries.lock().unwrap_or_else(|p| p.into_inner());
        match map.get(&va) {
            Some(e) => {
                let idle = {
                    let st = e.state.lock().unwrap_or_else(|p| p.into_inner());
                    st.slots.is_empty()
                };
                if idle {
                    map.remove(&va);
                    true
                } else {
                    false
                }
            }
            None => false,
        }
    }

    pub fn waiter_count(&self, va: u64) -> usize {
        let entry = {
            let map = self.entries.lock().unwrap_or_else(|p| p.into_inner());
            map.get(&va).cloned()
        };
        match entry {
            Some(e) => {
                let st = e.state.lock().unwrap_or_else(|p| p.into_inner());
                st.slots.len()
            }
            None => 0,
        }
    }

    /// Atomically release `mutex_va` and block on the condvar at `va`.
    pub fn wait(
        &self,
        va: u64,
        mutexes: &MutexTable,
        mutex_va: u64,
        tid: u64,
    ) -> Result<()> {
        let _ = self.wait_inner(va, mutexes, mutex_va, tid, None)?;
        Ok(())
    }

    /// Like [`Self::wait`] with a timeout; returns `true` when woken, `false`
    /// on timeout.
    pub fn wait_timeout(
        &self,
        va: u64,
        mutexes: &MutexTable,
        mutex_va: u64,
        tid: u64,
        timeout: Duration,
    ) -> Result<bool> {
        self.wait_inner(va, mutexes, mutex_va, tid, Some(timeout))
    }

    fn wait_inner(
        &self,
        va: u64,
        mutexes: &MutexTable,
        mutex_va: u64,
        tid: u64,
        timeout: Option<Duration>,
    ) -> Result<bool> {
        self.wait_calls.fetch_add(1, Ordering::Relaxed);
        let (entry, ticket) = {
            let mut map = self.entries.lock().unwrap_or_else(|p| p.into_inner());
            let entry = map
                .entry(va)
                .or_insert_with(|| {
                    Arc::new(GuestCondvar {
                        state: Mutex::new(CondvarState {
                            next_ticket: 1,
                            slots: BTreeMap::new(),
                        }),
                        cv: Condvar::new(),
                    })
                })
                .clone();
            let mut st = entry.state.lock().unwrap_or_else(|p| p.into_inner());
            let ticket = st.next_ticket;
            st.next_ticket += 1;
            st.slots.insert(ticket, false);
            drop(st);
            drop(map);
            (entry, ticket)
        };
        let mut st = entry.state.lock().unwrap_or_else(|p| p.into_inner());

        // Release the mutex only after the waiter is registered, so a signal
        // sent immediately after the unlock cannot be lost.
        if !mutexes.unlock(mutex_va, tid) {
            st.slots.remove(&ticket);
            drop(st);
            self.maybe_cleanup(va, &entry);
            anyhow::bail!("condvar wait: mutex {mutex_va:#x} not owned by thread {tid}");
        }

        let woken = match timeout {
            None => {
                while !st.slots.get(&ticket).copied().unwrap_or(true) {
                    st = entry.cv.wait(st).unwrap_or_else(|p| p.into_inner());
                }
                true
            }
            Some(limit) => {
                let deadline = Instant::now() + limit;
                loop {
                    if st.slots.get(&ticket).copied().unwrap_or(true) {
                        break true;
                    }
                    let now = Instant::now();
                    if now >= deadline {
                        break false;
                    }
                    let (guard, wait_res) = entry
                        .cv
                        .wait_timeout(st, deadline - now)
                        .unwrap_or_else(|p| p.into_inner());
                    st = guard;
                    if !wait_res.timed_out() && st.slots.get(&ticket).copied().unwrap_or(true) {
                        break true;
                    }
                }
            }
        };

        st.slots.remove(&ticket);
        drop(st);
        self.maybe_cleanup(va, &entry);
        mutexes.lock(mutex_va, tid);
        Ok(woken)
    }

    /// Wake one waiter; returns `true` if a waiter was present.
    pub fn signal(&self, va: u64) -> bool {
        self.signal_calls.fetch_add(1, Ordering::Relaxed);
        self.release(va, 1) == 1
    }

    /// Wake every waiter; returns the number of waiters released.
    pub fn broadcast(&self, va: u64) -> usize {
        self.broadcast_calls.fetch_add(1, Ordering::Relaxed);
        self.release(va, usize::MAX)
    }

    fn release(&self, va: u64, count: usize) -> usize {
        let entry = {
            let map = self.entries.lock().unwrap_or_else(|p| p.into_inner());
            match map.get(&va) {
                Some(e) => e.clone(),
                None => return 0,
            }
        };
        let mut st = entry.state.lock().unwrap_or_else(|p| p.into_inner());
        let mut woken = 0usize;
        for (_ticket, released) in st.slots.iter_mut() {
            if woken >= count {
                break;
            }
            if !*released {
                *released = true;
                woken += 1;
            }
        }
        drop(st);
        if woken > 0 {
            entry.cv.notify_all();
        }
        woken
    }
}

// ---------------------------------------------------------------------------
// TLS key slots
// ---------------------------------------------------------------------------

struct TlsState {
    next_key: u32,
    destructors: HashMap<u32, u64>,
    values: HashMap<(u64, u32), u64>,
}

/// Per-thread TLS key/value slots, mirroring `pthread_key_*` semantics.
pub struct TlsSlots {
    inner: Mutex<TlsState>,
}

impl Default for TlsSlots {
    fn default() -> Self {
        Self::new()
    }
}

impl TlsSlots {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(TlsState {
                next_key: 1,
                destructors: HashMap::new(),
                values: HashMap::new(),
            }),
        }
    }

    /// Allocate a key, optionally recording a guest destructor address.
    pub fn key_create_with_destructor(&self, destructor_va: u64) -> u32 {
        let mut st = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        let key = st.next_key.max(1);
        st.next_key = key + 1;
        if destructor_va != 0 {
            st.destructors.insert(key, destructor_va);
        }
        key
    }

    pub fn key_create(&self) -> u32 {
        self.key_create_with_destructor(0)
    }

    /// Delete a key and forget every thread's value for it.
    pub fn key_delete(&self, key: u32) -> bool {
        let mut st = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        let existed = key >= 1 && key < st.next_key;
        st.destructors.remove(&key);
        st.values.retain(|&(_, k), _| k != key);
        existed
    }

    pub fn key_exists(&self, key: u32) -> bool {
        let st = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        key >= 1 && key < st.next_key
    }

    pub fn destructor(&self, key: u32) -> Option<u64> {
        let st = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        st.destructors.get(&key).copied()
    }

    /// Store a value for `(tid, key)`. Returns `false` for an unknown key.
    pub fn set_specific(&self, tid: u64, key: u32, value: u64) -> bool {
        let mut st = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        if key == 0 || key >= st.next_key {
            return false;
        }
        if value == 0 {
            st.values.remove(&(tid, key));
        } else {
            st.values.insert((tid, key), value);
        }
        true
    }

    /// Read a value for `(tid, key)`; unset slots yield 0.
    pub fn get_specific(&self, tid: u64, key: u32) -> u64 {
        let st = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        st.values.get(&(tid, key)).copied().unwrap_or(0)
    }

    /// Drop every value owned by `tid`, returning the non-zero entries
    /// (key, value) so a caller could run destructors.
    pub fn clear_thread(&self, tid: u64) -> Vec<(u32, u64)> {
        let mut st = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        let keys: Vec<(u64, u32)> = st
            .values
            .keys()
            .filter(|&&(t, _)| t == tid)
            .copied()
            .collect();
        let mut removed = Vec::with_capacity(keys.len());
        for k in keys {
            if let Some(v) = st.values.remove(&k) {
                removed.push((k.1, v));
            }
        }
        removed.sort_by_key(|&(key, _)| key);
        removed
    }

    /// Clear one slot for a thread (used when setting a slot to 0).
    pub fn clear_specific(&self, tid: u64, key: u32) {
        let mut st = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        st.values.remove(&(tid, key));
    }

    pub fn thread_value_count(&self, tid: u64) -> usize {
        let st = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        st.values.keys().filter(|&&(t, _)| t == tid).count()
    }
}

// ---------------------------------------------------------------------------
// Errors, thread registry and runtime
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ThreadError {
    /// The worker thread panicked; the payload was captured as text.
    Panic(String),
    /// The guest JIT or memory layer failed.
    Jit(String),
    /// No thread with this id is registered.
    InvalidThread(u64),
    /// The thread was detached and can no longer be joined.
    Detached(u64),
    /// Joining the OS thread failed.
    Join(String),
    /// The runtime could not start a thread.
    Spawn(String),
}

impl std::fmt::Display for ThreadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ThreadError::Panic(msg) => write!(f, "thread panicked: {msg}"),
            ThreadError::Jit(msg) => write!(f, "guest execution failed: {msg}"),
            ThreadError::InvalidThread(tid) => write!(f, "invalid thread id {tid}"),
            ThreadError::Detached(tid) => write!(f, "thread {tid} is detached"),
            ThreadError::Join(msg) => write!(f, "join failed: {msg}"),
            ThreadError::Spawn(msg) => write!(f, "thread spawn failed: {msg}"),
        }
    }
}

impl std::error::Error for ThreadError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThreadState {
    /// Registered, not yet started (cooperative threads wait for `join`).
    Pending,
    /// Running on an OS thread or in an inline run.
    Running,
    /// Completed successfully.
    Finished,
    /// Completed with a captured error/panic.
    Failed,
}

#[derive(Debug, Clone)]
pub struct ThreadInfo {
    pub id: u64,
    pub entry_va: Option<u64>,
    pub arg: u64,
    pub state: ThreadState,
    pub retval: u64,
    pub error: Option<ThreadError>,
    pub cooperative: bool,
    pub detached: bool,
    pub joined: bool,
    pub os_thread: bool,
    pub stack_base: u64,
    pub stack_size: u64,
    pub tpidr_el0: u64,
    pub exit_code: i32,
}

#[derive(Debug, Clone)]
pub struct RuntimeConfig {
    /// Guest stack size mapped for each guest thread (and inline runs).
    pub stack_size: u64,
    /// Maximum JIT blocks executed per memory-lock slice.
    pub jit_slice_blocks: u64,
    /// Upper bound on JIT blocks a guest thread may execute.
    pub max_blocks: u64,
    /// Always use the cooperative fallback instead of OS threads.
    pub force_cooperative: bool,
    /// Cap on concurrently live OS threads (`None` = unlimited).
    pub max_os_threads: Option<usize>,
}

impl Default for RuntimeConfig {
    fn default() -> Self {
        Self {
            stack_size: 0x1_0000,
            jit_slice_blocks: 1,
            max_blocks: 50_000_000,
            force_cooperative: false,
            max_os_threads: None,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StatsSnapshot {
    pub threads_spawned: u64,
    pub os_threads_spawned: u64,
    pub cooperative_threads: u64,
    pub threads_finished: u64,
    pub threads_failed: u64,
    pub joins: u64,
}

#[derive(Default)]
struct RuntimeStats {
    threads_spawned: AtomicU64,
    os_threads_spawned: AtomicU64,
    cooperative_threads: AtomicU64,
    threads_finished: AtomicU64,
    threads_failed: AtomicU64,
    joins: AtomicU64,
}

impl RuntimeStats {
    fn snapshot(&self) -> StatsSnapshot {
        StatsSnapshot {
            threads_spawned: self.threads_spawned.load(Ordering::Relaxed),
            os_threads_spawned: self.os_threads_spawned.load(Ordering::Relaxed),
            cooperative_threads: self.cooperative_threads.load(Ordering::Relaxed),
            threads_finished: self.threads_finished.load(Ordering::Relaxed),
            threads_failed: self.threads_failed.load(Ordering::Relaxed),
            joins: self.joins.load(Ordering::Relaxed),
        }
    }
}

type ClosureJob = Box<dyn FnOnce(&ThreadRuntime, u64) -> u64 + Send + 'static>;

enum Job {
    Guest { entry_va: u64, arg: u64 },
    Closure(ClosureJob),
}

struct ThreadRecord {
    info: ThreadInfo,
    join: Option<std::thread::JoinHandle<()>>,
    job: Option<Job>,
}

struct RegistryState {
    records: HashMap<u64, ThreadRecord>,
    next_id: u64,
    os_threads: usize,
}

struct RuntimeInner {
    mem: SharedGuestMemory,
    futex: FutexTable,
    mutexes: MutexTable,
    condvars: CondvarTable,
    tls: TlsSlots,
    registry: Mutex<RegistryState>,
    config: RuntimeConfig,
    stats: RuntimeStats,
}

/// Handle to a real-OS-thread runtime for the M8 JIT. Cheap to clone; all
/// clones share memory, synchronisation tables, TLS slots and the registry.
#[derive(Clone)]
pub struct ThreadRuntime {
    inner: Arc<RuntimeInner>,
}

impl Default for ThreadRuntime {
    fn default() -> Self {
        Self::new()
    }
}

impl ThreadRuntime {
    pub fn new() -> Self {
        Self::with_config(RuntimeConfig::default())
    }

    pub fn with_config(config: RuntimeConfig) -> Self {
        Self::new_with_memory(SharedGuestMemory::new(), config)
    }

    pub fn from_memory(mem: SharedGuestMemory) -> Self {
        Self::new_with_memory(mem, RuntimeConfig::default())
    }

    pub fn new_with_memory(mem: SharedGuestMemory, config: RuntimeConfig) -> Self {
        Self {
            inner: Arc::new(RuntimeInner {
                mem,
                futex: FutexTable::new(),
                mutexes: MutexTable::new(),
                condvars: CondvarTable::new(),
                tls: TlsSlots::new(),
                registry: Mutex::new(RegistryState {
                    records: HashMap::new(),
                    next_id: 2,
                    os_threads: 0,
                }),
                config,
                stats: RuntimeStats::default(),
            }),
        }
    }

    pub fn memory(&self) -> &SharedGuestMemory {
        &self.inner.mem
    }

    pub fn futex(&self) -> &FutexTable {
        &self.inner.futex
    }

    pub fn mutexes(&self) -> &MutexTable {
        &self.inner.mutexes
    }

    pub fn condvars(&self) -> &CondvarTable {
        &self.inner.condvars
    }

    pub fn tls(&self) -> &TlsSlots {
        &self.inner.tls
    }

    pub fn config(&self) -> &RuntimeConfig {
        &self.inner.config
    }

    pub fn stats(&self) -> StatsSnapshot {
        self.inner.stats.snapshot()
    }

    // -- Registry ----------------------------------------------------------

    pub fn thread_info(&self, tid: u64) -> Option<ThreadInfo> {
        let reg = self.inner.registry.lock().unwrap_or_else(|p| p.into_inner());
        reg.records.get(&tid).map(|r| r.info.clone())
    }

    /// Snapshot of every registered thread, ordered by id.
    pub fn threads(&self) -> Vec<ThreadInfo> {
        let reg = self.inner.registry.lock().unwrap_or_else(|p| p.into_inner());
        let mut out: Vec<ThreadInfo> = reg.records.values().map(|r| r.info.clone()).collect();
        out.sort_by_key(|i| i.id);
        out
    }

    pub fn live_thread_count(&self) -> usize {
        let reg = self.inner.registry.lock().unwrap_or_else(|p| p.into_inner());
        reg.records
            .values()
            .filter(|r| matches!(r.info.state, ThreadState::Pending | ThreadState::Running))
            .count()
    }

    pub fn registered_thread_count(&self) -> usize {
        let reg = self.inner.registry.lock().unwrap_or_else(|p| p.into_inner());
        reg.records.len()
    }

    /// Id of the guest thread running on the current host thread, if any.
    pub fn current_tid(&self) -> Option<u64> {
        current_thread_id()
    }

    // -- pthread-like thread lifecycle ------------------------------------

    /// Spawn a guest ARM64 function on its own OS thread (or as a cooperative
    /// job when OS threads are disabled/exhausted). The returned id is also
    /// the value joined by [`Self::join`].
    pub fn spawn_guest(&self, entry_va: u64, arg: u64) -> u64 {
        self.spawn_job(Job::Guest { entry_va, arg }, Some(entry_va), arg)
    }

    /// Spawn a Rust closure as a guest thread. The closure receives the
    /// runtime handle and its own thread id and returns the join value.
    pub fn spawn_closure<F>(&self, f: F) -> u64
    where
        F: FnOnce(&ThreadRuntime, u64) -> u64 + Send + 'static,
    {
        self.spawn_job(Job::Closure(Box::new(f)), None, 0)
    }

    fn spawn_job(&self, job: Job, entry_va: Option<u64>, arg: u64) -> u64 {
        self.inner.stats.threads_spawned.fetch_add(1, Ordering::Relaxed);
        let mut job_slot = Some(job);
        let (tid, use_os) = {
            let mut reg = self.inner.registry.lock().unwrap_or_else(|p| p.into_inner());
            let tid = reg.next_id.max(2);
            reg.next_id = tid + 1;
            let under_limit = match self.inner.config.max_os_threads {
                Some(limit) => reg.os_threads < limit,
                None => true,
            };
            let use_os = !self.inner.config.force_cooperative && under_limit;
            // Reserve the OS-thread slot before spawning so a worker that
            // finishes immediately cannot race the bookkeeping in this
            // function (`finish_record` releases exactly this reservation).
            if use_os {
                reg.os_threads += 1;
            }
            let info = ThreadInfo {
                id: tid,
                entry_va,
                arg,
                state: ThreadState::Pending,
                retval: 0,
                error: None,
                cooperative: !use_os,
                detached: false,
                joined: false,
                os_thread: use_os,
                stack_base: 0,
                stack_size: 0,
                tpidr_el0: 0,
                exit_code: 0,
            };
            let record_job = if use_os { None } else { job_slot.take() };
            reg.records.insert(
                tid,
                ThreadRecord {
                    info,
                    join: None,
                    job: record_job,
                },
            );
            (tid, use_os)
        };

        if !use_os {
            self.inner
                .stats
                .cooperative_threads
                .fetch_add(1, Ordering::Relaxed);
            return tid;
        }

        let job = match job_slot.take() {
            Some(j) => j,
            None => return tid,
        };
        let slot: Arc<Mutex<Option<Job>>> = Arc::new(Mutex::new(Some(job)));
        let worker_slot = slot.clone();
        let inner = self.inner.clone();
        let spawn_res = std::thread::Builder::new()
            .name(format!("m8-guest-{tid}"))
            .spawn(move || {
                let taken = worker_slot.lock().unwrap_or_else(|p| p.into_inner()).take();
                let job = match taken {
                    Some(j) => j,
                    None => return,
                };
                run_job_on_worker(&inner, tid, job);
            });
        match spawn_res {
            Ok(handle) => {
                let mut reg =
                    self.inner.registry.lock().unwrap_or_else(|p| p.into_inner());
                if let Some(rec) = reg.records.get_mut(&tid) {
                    rec.join = Some(handle);
                }
                drop(reg);
                self.inner
                    .stats
                    .os_threads_spawned
                    .fetch_add(1, Ordering::Relaxed);
                tid
            }
            Err(_) => {
                // OS thread creation failed: give back the reservation,
                // recover the job and register a cooperative fallback.
                let recovered = slot.lock().unwrap_or_else(|p| p.into_inner()).take();
                let mut reg =
                    self.inner.registry.lock().unwrap_or_else(|p| p.into_inner());
                let mut release_slot = true;
                if let Some(rec) = reg.records.get_mut(&tid) {
                    if rec.info.os_thread {
                        rec.info.os_thread = false;
                    } else {
                        release_slot = false;
                    }
                    rec.info.cooperative = true;
                    rec.info.error = None;
                    rec.job = recovered;
                }
                if release_slot {
                    reg.os_threads = reg.os_threads.saturating_sub(1);
                }
                drop(reg);
                self.inner
                    .stats
                    .cooperative_threads
                    .fetch_add(1, Ordering::Relaxed);
                tid
            }
        }
    }

    /// Wait for `tid` to finish and return its result. Cooperative threads are
    /// executed inline on the joining thread.
    pub fn join(&self, tid: u64) -> std::result::Result<u64, ThreadError> {
        self.inner.stats.joins.fetch_add(1, Ordering::Relaxed);
        enum JoinAction {
            Already(std::result::Result<u64, ThreadError>, Option<std::thread::JoinHandle<()>>),
            Cooperative(Job),
            Os(std::thread::JoinHandle<()>),
        }

        let action = {
            let mut reg = self.inner.registry.lock().unwrap_or_else(|p| p.into_inner());
            let rec = match reg.records.get_mut(&tid) {
                Some(r) => r,
                None => return Err(ThreadError::InvalidThread(tid)),
            };
            if rec.info.detached {
                return Err(ThreadError::Detached(tid));
            }
            match rec.info.state {
                ThreadState::Finished => {
                    JoinAction::Already(Ok(rec.info.retval), rec.join.take())
                }
                ThreadState::Failed => JoinAction::Already(
                    Err(rec
                        .info
                        .error
                        .clone()
                        .unwrap_or_else(|| ThreadError::Jit("thread failed without detail".into()))),
                    rec.join.take(),
                ),
                ThreadState::Pending | ThreadState::Running => {
                    if let Some(job) = rec.job.take() {
                        rec.info.state = ThreadState::Running;
                        JoinAction::Cooperative(job)
                    } else if let Some(handle) = rec.join.take() {
                        JoinAction::Os(handle)
                    } else {
                        return Err(ThreadError::Join(format!(
                            "thread {tid} has no runnable job or handle"
                        )));
                    }
                }
            }
        };

        match action {
            JoinAction::Already(res, handle) => {
                if let Some(handle) = handle {
                    let _ = handle.join();
                }
                self.mark_joined(tid);
                res
            }
            JoinAction::Cooperative(job) => {
                let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    execute_job(&self.inner, tid, job)
                }))
                .unwrap_or_else(|p| JobOutcome {
                    result: Err(ThreadError::Panic(panic_message(p.as_ref()))),
                    exit_code: 101,
                });
                self.inner.tls.clear_thread(tid);
                finish_record(&self.inner, tid, &outcome.result, outcome.exit_code);
                self.mark_joined(tid);
                outcome.result
            }
            JoinAction::Os(handle) => {
                if let Err(payload) = handle.join() {
                    let msg = panic_message(payload.as_ref());
                    let mut reg =
                        self.inner.registry.lock().unwrap_or_else(|p| p.into_inner());
                    if let Some(rec) = reg.records.get_mut(&tid) {
                        if rec.info.error.is_none() {
                            rec.info.error = Some(ThreadError::Panic(msg.clone()));
                            rec.info.state = ThreadState::Failed;
                        }
                    }
                    drop(reg);
                    self.mark_joined(tid);
                    return Err(ThreadError::Panic(msg));
                }
                let res = {
                    let mut reg =
                        self.inner.registry.lock().unwrap_or_else(|p| p.into_inner());
                    match reg.records.get_mut(&tid) {
                        Some(rec) => match rec.info.state {
                            ThreadState::Finished => Ok(rec.info.retval),
                            ThreadState::Failed => Err(rec
                                .info
                                .error
                                .clone()
                                .unwrap_or_else(|| ThreadError::Jit("thread failed".into()))),
                            _ => Err(ThreadError::Join(format!(
                                "worker for thread {tid} exited without a result"
                            ))),
                        },
                        None => Err(ThreadError::InvalidThread(tid)),
                    }
                };
                self.mark_joined(tid);
                res
            }
        }
    }

    fn mark_joined(&self, tid: u64) {
        let mut reg = self.inner.registry.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(rec) = reg.records.get_mut(&tid) {
            rec.info.joined = true;
        }
    }

    /// Mark a thread as detached. A pending cooperative job is executed inline
    /// so its side effects still happen; a running OS thread keeps going and
    /// its registry entry is dropped when it finishes.
    pub fn detach(&self, tid: u64) -> std::result::Result<(), ThreadError> {
        let coop_job = {
            let mut reg = self.inner.registry.lock().unwrap_or_else(|p| p.into_inner());
            let rec = match reg.records.get_mut(&tid) {
                Some(r) => r,
                None => return Err(ThreadError::InvalidThread(tid)),
            };
            rec.info.detached = true;
            rec.join = None;
            let state = rec.info.state;
            if matches!(state, ThreadState::Finished | ThreadState::Failed) {
                reg.records.remove(&tid);
                return Ok(());
            }
            let job = rec.job.take();
            if job.is_some() {
                rec.info.state = ThreadState::Running;
            }
            job
        };
        if let Some(job) = coop_job {
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                execute_job(&self.inner, tid, job)
            }))
            .unwrap_or_else(|p| JobOutcome {
                result: Err(ThreadError::Panic(panic_message(p.as_ref()))),
                exit_code: 101,
            });
            self.inner.tls.clear_thread(tid);
            // `detached` is set, so `finish_record` reaps the record.
            finish_record(&self.inner, tid, &outcome.result, outcome.exit_code);
        }
        Ok(())
    }

    /// Run a guest ARM64 function on the calling host thread with its own JIT
    /// context, registered as a thread in the registry. Useful when callers
    /// already own the OS thread (for example a `std::thread` pool).
    pub fn run_guest(&self, entry_va: u64, arg: u64) -> std::result::Result<u64, ThreadError> {
        let tid = {
            let mut reg = self.inner.registry.lock().unwrap_or_else(|p| p.into_inner());
            let tid = reg.next_id.max(2);
            reg.next_id = tid + 1;
            reg.records.insert(
                tid,
                ThreadRecord {
                    info: ThreadInfo {
                        id: tid,
                        entry_va: Some(entry_va),
                        arg,
                        state: ThreadState::Running,
                        retval: 0,
                        error: None,
                        cooperative: false,
                        detached: false,
                        joined: false,
                        os_thread: false,
                        stack_base: 0,
                        stack_size: 0,
                        tpidr_el0: 0,
                        exit_code: 0,
                    },
                    join: None,
                    job: None,
                },
            );
            tid
        };
        self.inner
            .stats
            .threads_spawned
            .fetch_add(1, Ordering::Relaxed);
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            execute_job(
                &self.inner,
                tid,
                Job::Guest { entry_va, arg },
            )
        }))
        .unwrap_or_else(|p| JobOutcome {
            result: Err(ThreadError::Panic(panic_message(p.as_ref()))),
            exit_code: 101,
        });
        self.inner.tls.clear_thread(tid);
        finish_record(&self.inner, tid, &outcome.result, outcome.exit_code);
        outcome.result
    }

    /// Run a closure on the calling host thread under a registered thread id.
    /// Panics are captured into the thread registry and returned as errors.
    pub fn run_closure<F>(&self, f: F) -> std::result::Result<u64, ThreadError>
    where
        F: FnOnce(&ThreadRuntime, u64) -> u64,
    {
        let tid = {
            let mut reg = self.inner.registry.lock().unwrap_or_else(|p| p.into_inner());
            let tid = reg.next_id.max(2);
            reg.next_id = tid + 1;
            reg.records.insert(
                tid,
                ThreadRecord {
                    info: ThreadInfo {
                        id: tid,
                        entry_va: None,
                        arg: 0,
                        state: ThreadState::Running,
                        retval: 0,
                        error: None,
                        cooperative: false,
                        detached: false,
                        joined: false,
                        os_thread: false,
                        stack_base: 0,
                        stack_size: 0,
                        tpidr_el0: 0,
                        exit_code: 0,
                    },
                    join: None,
                    job: None,
                },
            );
            tid
        };
        let _guard = CurrentTidGuard::set(tid);
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(self, tid)))
            .map_err(|p| ThreadError::Panic(panic_message(p.as_ref())));
        self.inner.tls.clear_thread(tid);
        let mut reg = self.inner.registry.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(rec) = reg.records.get_mut(&tid) {
            match &outcome {
                Ok(v) => {
                    rec.info.retval = *v;
                    rec.info.state = ThreadState::Finished;
                }
                Err(e) => {
                    rec.info.error = Some(e.clone());
                    rec.info.state = ThreadState::Failed;
                }
            }
        }
        outcome
    }
}

fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "unknown panic payload".to_string()
    }
}

thread_local! {
    static CURRENT_TID: Cell<Option<u64>> = const { Cell::new(None) };
}

pub fn current_thread_id() -> Option<u64> {
    CURRENT_TID.with(|c| c.get())
}

struct CurrentTidGuard(Option<u64>);

impl CurrentTidGuard {
    fn set(tid: u64) -> Self {
        let prev = CURRENT_TID.with(|c| c.replace(Some(tid)));
        Self(prev)
    }
}

impl Drop for CurrentTidGuard {
    fn drop(&mut self) {
        CURRENT_TID.with(|c| c.set(self.0));
    }
}

// ---------------------------------------------------------------------------
// Worker execution
// ---------------------------------------------------------------------------

enum WorkerJit {
    #[cfg(not(feature = "dynarmic-ffi"))]
    Cranelift(CraneliftArm64Jit),
    #[cfg(feature = "dynarmic-ffi")]
    Dynarmic(crate::arm64_jit::dynarmic::DynarmicBackend),
}

impl WorkerJit {
    fn new() -> Result<Self> {
        #[cfg(not(feature = "dynarmic-ffi"))]
        {
            Ok(Self::Cranelift(CraneliftArm64Jit::new()?))
        }
        #[cfg(feature = "dynarmic-ffi")]
        {
            Ok(Self::Dynarmic(
                crate::arm64_jit::dynarmic::DynarmicBackend::new()?,
            ))
        }
    }

    fn run_slice(
        &mut self,
        cpu: &mut Arm64CpuState,
        mem: &mut GuestMemory,
        syscalls: &mut BionicSyscalls,
        hle: &mut HleRegistry,
        gpu: Option<&mut HardwareGpu>,
        angle: Option<&mut AngleGles>,
        max_blocks: u64,
    ) -> Result<RunStats> {
        match self {
            #[cfg(not(feature = "dynarmic-ffi"))]
            WorkerJit::Cranelift(jit) => {
                jit.run(cpu, mem, syscalls, hle, gpu, angle, max_blocks)
            }
            #[cfg(feature = "dynarmic-ffi")]
            WorkerJit::Dynarmic(jit) => {
                jit.run(cpu, mem, syscalls, hle, gpu, angle, max_blocks)
            }
        }
    }
}

struct JobOutcome {
    result: std::result::Result<u64, ThreadError>,
    exit_code: i32,
}

fn registry_lock(inner: &RuntimeInner) -> MutexGuard<'_, RegistryState> {
    inner.registry.lock().unwrap_or_else(|p| p.into_inner())
}

fn run_job_on_worker(inner: &Arc<RuntimeInner>, tid: u64, job: Job) {
    let _guard = CurrentTidGuard::set(tid);
    {
        let mut reg = registry_lock(inner);
        if let Some(rec) = reg.records.get_mut(&tid) {
            if rec.info.state == ThreadState::Pending {
                rec.info.state = ThreadState::Running;
            }
        }
    }
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        execute_job(inner, tid, job)
    }))
    .unwrap_or_else(|p| JobOutcome {
        result: Err(ThreadError::Panic(panic_message(p.as_ref()))),
        exit_code: 101,
    });
    inner.tls.clear_thread(tid);
    finish_record(inner, tid, &outcome.result, outcome.exit_code);
}

fn execute_job(inner: &Arc<RuntimeInner>, tid: u64, job: Job) -> JobOutcome {
    let _tid_guard = CurrentTidGuard::set(tid);
    match job {
        Job::Guest { entry_va, arg } => match run_guest_inner(inner, tid, entry_va, arg) {
            Ok((retval, exit_code)) => JobOutcome {
                result: Ok(retval),
                exit_code,
            },
            Err(err) => JobOutcome {
                result: Err(err),
                exit_code: -1,
            },
        },
        Job::Closure(f) => {
            let rt = ThreadRuntime {
                inner: inner.clone(),
            };
            JobOutcome {
                result: Ok(f(&rt, tid)),
                exit_code: 0,
            }
        }
    }
}

fn finish_record(
    inner: &Arc<RuntimeInner>,
    tid: u64,
    outcome: &std::result::Result<u64, ThreadError>,
    exit_code: i32,
) {
    let mut reg = registry_lock(inner);
    let mut detach_now = false;
    let mut was_os = false;
    if let Some(rec) = reg.records.get_mut(&tid) {
        rec.info.exit_code = exit_code;
        match outcome {
            Ok(v) => {
                rec.info.retval = *v;
                rec.info.state = ThreadState::Finished;
            }
            Err(e) => {
                rec.info.error = Some(e.clone());
                rec.info.state = ThreadState::Failed;
            }
        }
        was_os = rec.info.os_thread;
        detach_now = rec.info.detached;
    }
    if was_os {
        reg.os_threads = reg.os_threads.saturating_sub(1);
    }
    if detach_now {
        reg.records.remove(&tid);
    }
    drop(reg);
    if outcome.is_ok() {
        inner.stats.threads_finished.fetch_add(1, Ordering::Relaxed);
    } else {
        inner.stats.threads_failed.fetch_add(1, Ordering::Relaxed);
    }
}

fn update_thread_stack(
    inner: &RuntimeInner,
    tid: u64,
    stack_base: u64,
    stack_size: u64,
    tpidr_el0: u64,
) {
    let mut reg = registry_lock(inner);
    if let Some(rec) = reg.records.get_mut(&tid) {
        rec.info.stack_base = stack_base;
        rec.info.stack_size = stack_size;
        rec.info.tpidr_el0 = tpidr_el0;
    }
}

/// Execute a guest ARM64 function on the current host thread.
fn run_guest_inner(
    inner: &Arc<RuntimeInner>,
    tid: u64,
    entry_va: u64,
    arg: u64,
) -> std::result::Result<(u64, i32), ThreadError> {
    let stack_size = inner.config.stack_size.max(PAGE_SIZE);
    let stack_base = inner
        .mem
        .mmap(0, stack_size, PROT_READ | PROT_WRITE)
        .map_err(|e| ThreadError::Jit(format!("guest stack mmap failed: {e:#}")))?;
    let stack_top = (stack_base + stack_size) & !0xFu64;

    let tls_block = inner
        .mem
        .mmap(0, PAGE_SIZE, PROT_READ | PROT_WRITE)
        .map_err(|e| ThreadError::Jit(format!("guest tls mmap failed: {e:#}")))?;
    let tpidr_el0 = tls_block + PAGE_SIZE / 2;
    let _ = inner.mem.write_u64(tpidr_el0, tid);
    update_thread_stack(inner, tid, stack_base, stack_size, tpidr_el0);

    let mut cpu = Arm64CpuState::default();
    cpu.x[0] = arg;
    cpu.sp = stack_top;
    cpu.pc = entry_va;
    cpu.x[30] = EXIT_SENTINEL_VA;
    cpu.tpidr_el0 = tpidr_el0;

    let mut jit = WorkerJit::new().map_err(|e| ThreadError::Jit(format!("jit init failed: {e:#}")))?;
    let mut syscalls = BionicSyscalls::new();
    syscalls.tpidr_el0 = tpidr_el0;
    syscalls.tid = tid;
    let mut hle = HleRegistry::new();

    let slice = inner.config.jit_slice_blocks.max(1);
    let mut blocks = 0u64;
    let mut slices = 0u64;

    loop {
        if cpu.halted != 0 || cpu.pc == EXIT_SENTINEL_VA {
            break;
        }
        if blocks >= inner.config.max_blocks {
            return Err(ThreadError::Jit(format!(
                "guest thread {tid} exceeded {} JIT blocks",
                inner.config.max_blocks
            )));
        }

        if GuestMemory::is_hle_trampoline(cpu.pc) {
            if let Some(sym) = inner.mem.lookup_hle_symbol(cpu.pc) {
                let handled = intercept_guest_hle(inner, tid, &sym, &mut cpu);
                if handled {
                    blocks += 1;
                    if cpu.halted == 0 && cpu.pc != EXIT_SENTINEL_VA {
                        cpu.pc = cpu.x[30];
                    }
                    continue;
                }
            }
        }

        let stats_res = {
            let mut mem = inner.mem.lock();
            jit.run_slice(
                &mut cpu,
                &mut mem,
                &mut syscalls,
                &mut hle,
                None,
                None,
                slice,
            )
        };
        match stats_res {
            Ok(stats) => blocks += stats.blocks_executed.max(1),
            Err(err) => return Err(ThreadError::Jit(format!("{err:#}"))),
        }
        slices += 1;
        if slices % 64 == 0 {
            std::thread::yield_now();
        }
    }

    let retval = if cpu.halted != 0 {
        cpu.exit_code as i64 as u64
    } else {
        cpu.x[0]
    };
    Ok((retval, cpu.exit_code))
}

// ---------------------------------------------------------------------------
// Guest HLE interception for real thread/synchronisation primitives
// ---------------------------------------------------------------------------

const EPERM: u64 = 1;
const ESRCH: u64 = 3;
const EAGAIN: u64 = 11;
const EBUSY: u64 = 16;
const ETIMEDOUT: u64 = 110;
const EINVAL: u64 = 22;

fn read_timespec(inner: &RuntimeInner, va: u64) -> Option<Duration> {
    if va == 0 {
        return None;
    }
    let secs = inner.mem.read_u64(va).ok()?;
    let nsecs = inner.mem.read_u64(va + 8).ok()?;
    let total = Duration::from_secs(secs).saturating_add(Duration::from_nanos(nsecs.min(999_999_999)));
    Some(total)
}

/// Read an absolute `CLOCK_REALTIME` timespec and convert it to the remaining
/// duration (clamped to zero when the deadline already passed).
fn read_abs_timespec(inner: &RuntimeInner, va: u64) -> Option<Duration> {
    let target = read_timespec(inner, va)?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO);
    Some(target.saturating_sub(now))
}

/// Handle a thread/synchronisation HLE symbol directly on the real-thread
/// runtime. Returns `true` if the symbol was consumed (the caller must set
/// `cpu.pc = cpu.x[30]` unless the handler changed `pc`).
fn intercept_guest_hle(
    inner: &Arc<RuntimeInner>,
    tid: u64,
    symbol: &str,
    cpu: &mut Arm64CpuState,
) -> bool {
    let mem = &inner.mem;
    let rt = ThreadRuntime {
        inner: inner.clone(),
    };
    let ret: u64;
    match symbol {
        "pthread_create" => {
            let out_tid = cpu.x[0];
            let entry_va = cpu.x[2];
            let arg = cpu.x[3];
            let child = rt.spawn_guest(entry_va, arg);
            if out_tid != 0 {
                let _ = mem.write_u64(out_tid, child);
            }
            ret = 0;
        }
        "pthread_join" => {
            let target = cpu.x[0];
            let retval_out = cpu.x[1];
            match rt.join(target) {
                Ok(rv) => {
                    if retval_out != 0 {
                        let _ = mem.write_u64(retval_out, rv);
                    }
                    ret = 0;
                }
                Err(ThreadError::InvalidThread(_)) | Err(ThreadError::Detached(_)) => ret = ESRCH,
                Err(_) => ret = EINVAL,
            }
        }
        "pthread_detach" => {
            let target = cpu.x[0];
            ret = match rt.detach(target) {
                Ok(()) => 0,
                Err(_) => ESRCH,
            };
        }
        "pthread_self" => ret = tid,
        "pthread_equal" => ret = u64::from(cpu.x[0] == cpu.x[1]),
        "pthread_exit" => {
            cpu.x[0] = cpu.x[0];
            cpu.pc = EXIT_SENTINEL_VA;
            return true;
        }
        "pthread_mutex_init" | "pthread_mutexattr_init" | "pthread_mutexattr_destroy"
        | "pthread_mutexattr_settype" | "pthread_condattr_init" | "pthread_condattr_destroy"
        | "pthread_attr_init" | "pthread_attr_destroy" | "pthread_attr_setdetachstate"
        | "pthread_attr_setstacksize" | "pthread_attr_setguardsize" | "pthread_attr_setinheritsched"
        | "pthread_attr_setschedpolicy" | "pthread_attr_setschedparam" => {
            if symbol == "pthread_mutex_init" {
                inner.mutexes.init(cpu.x[0]);
            }
            ret = 0;
        }
        "pthread_mutex_lock" => {
            inner.mutexes.lock(cpu.x[0], tid);
            ret = 0;
        }
        "pthread_mutex_trylock" => {
            ret = if inner.mutexes.try_lock(cpu.x[0], tid) {
                0
            } else {
                EBUSY
            };
        }
        "pthread_mutex_unlock" => {
            ret = if inner.mutexes.unlock(cpu.x[0], tid) {
                0
            } else {
                EPERM
            };
        }
        "pthread_mutex_destroy" => {
            let _ = inner.mutexes.destroy(cpu.x[0]);
            ret = 0;
        }
        "pthread_cond_init" => {
            inner.condvars.init(cpu.x[0]);
            ret = 0;
        }
        "pthread_cond_destroy" => {
            let _ = inner.condvars.destroy(cpu.x[0]);
            ret = 0;
        }
        "pthread_cond_signal" => {
            let _ = inner.condvars.signal(cpu.x[0]);
            ret = 0;
        }
        "pthread_cond_broadcast" => {
            let _ = inner.condvars.broadcast(cpu.x[0]);
            ret = 0;
        }
        "pthread_cond_wait" => {
            ret = match inner
                .condvars
                .wait(cpu.x[0], &inner.mutexes, cpu.x[1], tid)
            {
                Ok(()) => 0,
                Err(_) => EPERM,
            };
        }
        "pthread_cond_timedwait" => {
            let timeout = read_abs_timespec(inner, cpu.x[2]);
            ret = match timeout {
                Some(d) => match inner
                    .condvars
                    .wait_timeout(cpu.x[0], &inner.mutexes, cpu.x[1], tid, d)
                {
                    Ok(true) => 0,
                    Ok(false) => ETIMEDOUT,
                    Err(_) => EPERM,
                },
                None => match inner.condvars.wait(cpu.x[0], &inner.mutexes, cpu.x[1], tid) {
                    Ok(()) => 0,
                    Err(_) => EPERM,
                },
            };
        }
        "pthread_key_create" => {
            let out_key = cpu.x[0];
            let destructor = cpu.x[1];
            let key = inner.tls.key_create_with_destructor(destructor);
            if out_key != 0 {
                let _ = mem.write_u32(out_key, key);
            }
            ret = 0;
        }
        "pthread_key_delete" => {
            let _ = inner.tls.key_delete(cpu.x[0] as u32);
            ret = 0;
        }
        "pthread_setspecific" => {
            let key = cpu.x[0] as u32;
            let value = cpu.x[1];
            ret = if inner.tls.set_specific(tid, key, value) {
                0
            } else {
                EINVAL
            };
        }
        "pthread_getspecific" => {
            ret = inner.tls.get_specific(tid, cpu.x[0] as u32);
        }
        "sched_yield" => {
            std::thread::yield_now();
            ret = 0;
        }
        "usleep" => {
            let micros = cpu.x[0].min(60_000_000);
            std::thread::sleep(Duration::from_micros(micros));
            ret = 0;
        }
        "nanosleep" => {
            if let Some(d) = read_timespec(inner, cpu.x[0]) {
                std::thread::sleep(d.min(Duration::from_secs(60)));
            }
            ret = 0;
        }
        "futex_wait" | "__futex_wait" | "guest_futex_wait" => {
            let addr = cpu.x[0];
            let expected = cpu.x[1] as u32;
            let timeout_ms = cpu.x[2];
            let res = if timeout_ms == 0 || timeout_ms == u64::MAX {
                inner.futex.wait(mem, addr, expected)
            } else {
                inner
                    .futex
                    .wait_timeout(mem, addr, expected, Duration::from_millis(timeout_ms))
            };
            ret = match res {
                Ok(FutexWaitResult::Woken) => 0,
                Ok(FutexWaitResult::Mismatch(_)) => EAGAIN,
                Ok(FutexWaitResult::TimedOut) => ETIMEDOUT,
                Err(_) => EINVAL,
            };
        }
        "futex_wake" | "__futex_wake" | "guest_futex_wake" => {
            let addr = cpu.x[0];
            let count = cpu.x[1];
            let count = if count == 0 {
                usize::MAX
            } else {
                count.min(usize::MAX as u64) as usize
            };
            ret = inner.futex.wake(addr, count) as u64;
        }
        "guest_futex_wake_all" => {
            ret = inner.futex.wake_all(cpu.x[0]) as u64;
        }
        _ => return false,
    }
    cpu.x[0] = ret;
    true
}
