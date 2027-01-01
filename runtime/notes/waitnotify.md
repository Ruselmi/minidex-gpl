# Object.wait / notify / notifyAll

Implemented on the VM's cooperative green-thread monitors in `src/vm.rs`.

## Behaviour

- `Object.wait()`, `wait(long)`, and `wait(long, int)` require the calling
  thread to own the receiver's monitor; otherwise they throw
  `IllegalMonitorStateException`.
- A wait releases the monitor (waking any threads blocked on `monitorenter`),
  records the caller as waiting on that object (`ThreadStatus::WaitingObject`),
  and optionally carries a scheduler-tick timeout derived from the millisecond
  arguments (same 10ms-per-tick scale as `Thread.sleep`).
- The call re-executes via `ThreadState::wait_return` once notified or timed
  out, reacquiring the monitor before returning to the caller.
- `notify()` wakes one waiter (lowest thread id) and `notifyAll()` wakes every
  waiter on the object; both require monitor ownership and move waiters to
  `WaitingMonitor` so they resume only after the notifier releases the monitor.
- Timed waits are advanced by the scheduler each round; an untimed wait with no
  runnable thread still ends the scheduler loop instead of spinning.

## Tests

- `tests/waitnotify.rs` runs `tests/fixtures/waitnotify.dex` (`WaitNotifyDemo`)
  and asserts the JVM output: `got 1` through `got 5`, then `done`.
- A scratch DEX check (not committed) verified untimed wait/notify wake-up,
  timed wait timeout, and `IllegalMonitorStateException` on a non-owner.
