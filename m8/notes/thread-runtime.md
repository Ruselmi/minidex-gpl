# M8 real OS-thread JIT runtime (`m8/src/thread_runtime.rs`)

## What it does

The module turns guest threads into host OS threads. Each guest thread owns:

- its own `CraneliftArm64Jit` (or `DynarmicBackend` under `dynarmic-ffi`),
  created lazily on the worker thread and used only there;
- its own `Arm64CpuState` (with `tpidr_el0` pointing at a per-thread guest TLS
  block and `sp` at the top of a per-thread guest stack);
- its own `BionicSyscalls` and `HleRegistry` contexts;
- a registry record (`ThreadInfo`) tracking state, retval, error, stack and TLS
  addresses.

Guest memory is shared through `SharedGuestMemory`, a `Clone` handle wrapping
`Arc<Mutex<GuestMemory>>`. Every JIT slice takes the memory lock only while a
block executes and releases it between slices (`jit_slice_blocks`, default 1),
so blocking a thread in `join`, `futex_wait`, `pthread_mutex_lock` or
`pthread_cond_wait` never stalls other threads. Because all shared-memory
accessors go through the same lock, the `atomic_*` helpers (`atomic_load_*`,
`atomic_store_*`, `compare_exchange_*`, `fetch_add_*`, `fetch_sub_*`,
`fetch_or_u32`, `fetch_and_u32`, `swap_*`) are sequentially consistent even
though JIT blocks execute plain loads/stores.

## API surface

- `SharedGuestMemory`: `new`, `from_guest`, `with`, `with_mut`, `lock`, the
  `GuestMemory` read/write/alloc/mmap helpers, HLE slot allocation, and the
  atomic guest-word helpers above.
- `ThreadRuntime` (cheap `Clone` handle):
  - `new`, `with_config`, `from_memory`, `new_with_memory`, `memory`, `futex`,
    `mutexes`, `condvars`, `tls`, `config`, `stats`.
  - `spawn_guest(entry_va, arg) -> tid`: runs a guest ARM64 function on a new
    OS thread.
  - `spawn_closure(f) -> tid`: runs a Rust `FnOnce(&ThreadRuntime, u64) -> u64`
    as a thread.
  - `join(tid) -> Result<u64, ThreadError>`, `detach(tid)`.
  - `run_guest(entry, arg)` / `run_closure(f)`: run inline on the calling host
    thread with a fresh JIT context (for callers that already own a
    `std::thread`).
  - `thread_info`, `threads`, `live_thread_count`, `registered_thread_count`,
    `current_tid`.
- `FutexTable` (`wait`, `wait_timeout`, `wake`, `wake_all`, `waiter_count`):
  ticket-based wait queues keyed by guest address. Waiters register before
  re-reading the guest word, so a concurrent write + wake cannot be lost.
  `wake(addr, n)` releases exactly `n` waiters; mismatch returns
  `FutexWaitResult::Mismatch(word)`.
- `MutexTable` (`init`, `lock`, `try_lock`, `unlock`, `destroy`, `is_locked`,
  `recursion_depth`): blocking mutex keyed by guest address with owner ids,
  recursive locking by the owner, and wrong-owner `unlock` rejection.
- `CondvarTable` (`init`, `wait`, `wait_timeout`, `signal`, `broadcast`,
  `destroy`, `waiter_count`): ticket-based condvar that atomically releases the
  paired `MutexTable` entry after registering the waiter and re-acquires it
  before returning. `signal` releases one waiter, `broadcast` releases all.
- `TlsSlots` (`key_create`, `key_create_with_destructor`, `key_delete`,
  `set_specific`, `get_specific`, `clear_thread`, ...): per-thread key/value
  slots; values are dropped when the thread finishes.
- `ThreadError`: `Panic(String)`, `Jit(String)`, `InvalidThread(u64)`,
  `Detached(u64)`, `Join(String)`, `Spawn(String)`.

## Guest-visible behaviour (HLE interception)

The worker loop intercepts these symbols before `HleRegistry::dispatch` sees
them, so guest code calling the imported NDK libc symbols gets the real
primitives instead of the cooperative `PthreadState` bookkeeping in
`hle_thunks.rs`:

`pthread_create`, `pthread_join`, `pthread_detach`, `pthread_self`,
`pthread_equal`, `pthread_exit`, `pthread_mutex_init/lock/trylock/unlock/destroy`,
`pthread_mutexattr_*`, `pthread_cond_init/wait/timedwait/signal/broadcast/destroy`,
`pthread_condattr_*`, `pthread_attr_*`, `pthread_key_create/delete`,
`pthread_setspecific`, `pthread_getspecific`, `sched_yield`, `usleep`,
`nanosleep`, and the custom futex trampolines `futex_wait` (x0=addr,
x1=expected u32, x2=timeout_ms; 0 or `u64::MAX` = infinite; returns 0 / EAGAIN /
ETIMEDOUT) and `futex_wake` (x0=addr, x1=count; returns woken count), plus
`guest_futex_wait` / `guest_futex_wake` / `guest_futex_wake_all` aliases.

Unrecognised symbols still fall through to the stock `HleRegistry` dispatcher.

## Cooperative fallback

A thread is registered as cooperative (no OS thread) when
`RuntimeConfig::force_cooperative` is set, when `max_os_threads` is reached, or
when `std::thread::Builder::spawn` fails. The job is stored with the registry
record and executed inline on the joining thread (or at `detach` time for
detached cooperative threads). State is `Pending` until then and `Finished` /
`Failed` afterwards. `run_guest` is the manual inline variant.

## Error and panic capture

Workers run their job under `catch_unwind`. A panic payload becomes
`ThreadError::Panic(message)` and a JIT/memory failure becomes
`ThreadError::Jit(message)`; both are stored in `ThreadInfo::error`, set the
state to `Failed`, and are returned from `join`. The joining thread never sees
the panic propagate. `ThreadInfo.exit_code` records the guest's `exit` status
when the guest halted through the exit syscall.

## Tests (`m8/tests/m8_threads.rs`)

- `guest_threads_run_on_os_threads_and_join_results`: 8 guest threads compute
  sums (a CBNZ loop over a negative counter, so the guest loop does not depend
  on NZCV flag handling), join results, verify registry state, distinct stacks
  and distinct `tpidr_el0` blocks.
- `guest_threads_write_shared_memory_in_parallel`: guest stores/loads through
  shared memory, plus externally spawned `std::thread`s driving `run_guest` and
  updating a shared atomic total.
- `parallel_atomic_guest_words`: 8 `std::thread`s hammer `fetch_add_u64`,
  `fetch_add_u32` and a `compare_exchange_u64` max-loop.
- `futex_wait_wake_and_timeout`: mismatch, timeout, wake-2-of-3, wake with no
  waiters, and write-then-wake value visibility.
- `futex_guest_hle_wait_and_wake`: guest code calls the `futex_wait` HLE
  trampoline, is woken by the host, and gets EAGAIN on a stale expected value.
- `guest_mutex_serialises_counter`: 4 guest threads increment a shared counter
  under the guest `pthread_mutex_lock/unlock` trampolines.
- `guest_tls_keys_are_per_thread`: per-thread pthread key values and
  `tpidr_el0` isolation.
- `rust_mutex_and_condvar_semantics`: recursion, wrong-owner unlock, real
  blocking mutual exclusion over a sleep-delayed read-modify-write, condvar
  predicate wait + broadcast, and timed wait.
- `panic_and_jit_errors_are_captured`: closure panic, inline panic and an
  unimplemented guest opcode all surface through `join` with captured detail.
- `cooperative_fallback_and_os_thread_limit`: forced cooperative mode and
  `max_os_threads = 1` fallback.
- `detach_semantics`: detached OS thread runs to completion and is reaped;
  detached cooperative job runs inline; invalid ids error cleanly.

Run with:

```
cd m8
CARGO_TARGET_DIR=D:\cargo\target cargo test --test m8_threads
```

All 11 tests pass. On this machine the build also needed `PATH` to include the
MSYS2 toolchain (`/d/ucrt64/bin`, for `cc1.exe` DLLs) and `TMP`/`TEMP` pointed
at a writable directory on C: so gcc's temp `.s` files do not hit the full D:
drive.

Observation while validating: in the current `arm64_jit.rs`, the flag helper
`emit_add_sub_carry` sets C from `bnot(underflow)` on an I8 predicate, which
yields `0xFF` rather than `1` and corrupts the Z bit of NZCV. That breaks
`SUBS ...; B.NE` counted loops (they exit after one iteration). The guest
assembly in these tests therefore uses `CBNZ` (which does not depend on NZCV).
That JIT helper is owned by another module and was left untouched here.

## Integration notes

- `m8/src/lib.rs` already declares `pub mod thread_runtime;`; nothing else in
  the crate needs to change for the module and its tests to build.
- To adopt it from `M8Runtime`, construct
  `ThreadRuntime::from_memory(SharedGuestMemory::from_guest(std::mem::take(&mut rt.mem)))`
  or allocate the runtime's memory first and hand a `SharedGuestMemory` to
  both sides; guest code then enters through `spawn_guest` / `run_guest`
  instead of `M8Runtime::call`.
- The stock `PthreadState` cooperative path in `hle_thunks.rs` is untouched;
  guest calls routed through `thread_runtime` are intercepted before that
  dispatcher, so the two mechanisms do not conflict.
- Dynamically linked guest libs that want the real primitives simply import
  the standard `pthread_*` / `futex_*` symbol names; `intercept_guest_hle`
  matches on the symbol name recorded in the HLE trampoline slot.
- Memory locking serialises individual JIT blocks across guest threads;
  concurrency comes from host threads blocking on OS primitives and from
  release of the lock between slices. Raising `jit_slice_blocks` trades
  interleaving fairness for less lock churn.
