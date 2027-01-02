# Android multi-Activity stack state machine

Date: 2027-01-02
Files: `src/activity_stack.rs`, `tests/activity_stack.rs`.

## What changed

`src/activity_stack.rs` (previously a WIP stub, already registered in
`lib.rs`) is now a complete host-side, VM-independent state machine that
models Android's task stack and lifecycle ordering. It records every callback
as an owned `LifecycleEventRecord` instead of driving Java, so a host
(`AppSession`) can replay the log onto the stub framework in order.

Core types:

- `ComponentName { package, class }` with `full_name()` (`pkg/class`) and
  `Display`.
- `Intent { component, action, flags, extras: IntentExtras }` with builder
  helpers (`for_component`, `set_action`, `add_flags`, `put_string/int/bool/long`,
  `get_extra`, `extras`, `extras_mut`). `FLAG_ACTIVITY_NEW_TASK`,
  `FLAG_ACTIVITY_SINGLE_TOP`, `FLAG_ACTIVITY_CLEAR_TOP` mirror the Android
  bit values.
- `LaunchMode { Standard, SingleTop, SingleTask, SingleInstance }` with
  `from_manifest_name` / `manifest_name`.
- `ActivityInfo { component, launch_mode, task_affinity, no_history }` plus
  builder methods; `affinity()` falls back to the package name. Undeclared
  components behave like a `standard` activity with default affinity.
- `ActivityRecord`: `instance_id`, `task_id`, `component`, `intent`,
  `launch_mode`, `task_affinity`, `no_history`, `state` (reuses
  `android::LifecycleState`), `saved_state: Option<SavedState>`,
  `result_code`/`result_data`, `request_code`, `caller`, `pending_results`,
  `recreations`.
- `TaskRecord`: `task_id`, `affinity`, `single_instance`, `records` (bottom to
  top).
- `LifecycleEvent`: `OnCreate { saved_state }`, `OnStart`, `OnResume`,
  `OnPause`, `OnStop`, `OnDestroy`, `OnNewIntent { intent }`,
  `OnSaveInstanceState { state }`, `OnRestoreInstanceState { state }`,
  `OnActivityResult { request_code, result_code, data }`; `name()` returns the
  Android spelling (`"onCreate"`, ...).
- `LifecycleEventRecord { task_id, instance_id, component, event }` — the
  event log (`events()` / `take_events()`).
- `StackSnapshot { tasks, activities, next_task_id, next_instance_id }`:
  owned snapshot from `snapshot()`, rebuilt with `from_snapshot()` or
  `restore_snapshot()`.
- `StackError::{MissingComponent, UnknownActivity(u64), InvalidRequestCode(i32)}`.
- Re-exports `ExtraValue`, `IntentExtras`, `SavedState`, `SavedValue` from
  `android`, so intent extras and saved state are the same host types as
  `AppSession::launch_with_intent` / `AppSession::save_state`. Result codes:
  `RESULT_OK (-1)`, `RESULT_CANCELED (0)`, `RESULT_FIRST_USER (1)`.

## Operations and semantics

- `launch(intent)` — external start (implicit `NEW_TASK`): reuses an existing
  task whose affinity matches (`find_task_for_affinity`, skipping
  single-instance tasks), else creates a new task with the activity's
  affinity. `start_activity(caller, intent)` appends to the caller's task
  unless the intent has `NEW_TASK`, the target is `singleTask`/`singleInstance`,
  or the caller lives in a single-instance task (in which case the target gets
  its own/reused task).
- `singleTop` (declared or `FLAG_ACTIVITY_SINGLE_TOP`): if the top of the
  target task is the same component, no instance is created; the existing
  record's intent is replaced and `OnNewIntent` is emitted. When it is not on
  top, a new instance is pushed.
- `singleTask`: an existing instance anywhere is reused: everything above it in
  its task is destroyed (no result delivery), the task is brought to front and
  the instance gets `OnNewIntent`. Without an instance, an existing task with
  matching affinity is cleared completely and the singleTask activity becomes
  its root; otherwise a new task is created.
- `singleInstance`: always owns a private task (`TaskRecord.single_instance`),
  never reused for other activities; relaunch reuses the instance with
  `OnNewIntent` and brings its task forward. Activities started from it go to
  another/new task.
- `FLAG_ACTIVITY_CLEAR_TOP`: if the target component is in the task, records
  above it are destroyed; with `SINGLE_TOP`/`singleTop` the existing record is
  reused (`OnNewIntent`), otherwise it is torn down and relaunched in place
  (same `instance_id` slot, `recreations += 1`, fresh intent, no saved state).
  If the target is not in the task, a new instance is pushed normally.
- `noHistory`: when a `noHistory` activity is stopped by another activity
  covering it, it is destroyed and removed immediately (after `OnStop`, before
  the next lifecycle of the covering activity). If it was started for a result
  the result is `RESULT_CANCELED`.
- Normal `start_activity` ordering: caller `OnPause` → target `OnCreate` /
  `OnStart` / `OnResume` → caller `OnStop` (+ `OnDestroy` when `noHistory`).
- Result routing: `start_activity_for_result(caller, intent, request_code)`
  links the new record (`request_code`, `caller`). `set_result(code, data)`
  stores the pending result. `finish_activity` destroys the record and queues
  `OnActivityResult(request_code, result_code or RESULT_CANCELED, data)` on
  the caller; the caller receives it right before `OnResume` (after `OnStart`)
  once it is the top of the front task. If the caller is not exposed yet
  (another activity above it, or its task is in the background) the result is
  stored in `ActivityRecord.pending_results` and delivered the next time the
  caller becomes exposed. `back()` always overrides any stored result with
  `RESULT_CANCELED`; `back()` on an empty stack returns `Ok(None)`, otherwise
  the finished instance id.
- `recreate(instance_id)` / `recreate_all()` (configuration change): resumed
  activity gets `OnPause` → `OnSaveInstanceState` → `OnStop` → `OnDestroy` →
  `OnCreate(Some(saved))` → `OnStart` → `OnRestoreInstanceState(saved)` →
  `OnResume`; non-resumed activities are recreated to their previous state
  (`Stopped` gets `OnDestroy`, `OnCreate`, `OnStart`,
  `OnRestoreInstanceState`, `OnStop`). The saved bundle is the one delivered
  via `save_instance_state()` if present; otherwise an empty `SavedState` is
  auto-saved (emitting `OnSaveInstanceState`). Records keep their
  `instance_id`, task slot, caller link and request code; `recreations` counts
  rebuilds. `recreate_all` walks tasks oldest → front, records bottom → top, so
  the front task's top ends as the single `Resumed` activity.
- `save_instance_state(instance_id, state)` stores `saved_state` and emits
  `OnSaveInstanceState`. It is the explicit host hook for the bundle produced
  by `Activity.onSaveInstanceState`.
- Snapshots: `snapshot()` clones tasks/records (including saved states, pending
  results, result codes, caller links) plus declarations and id counters;
  `from_snapshot()` rebuilds a fresh stack with an empty event log;
  `restore_snapshot()` replaces an existing stack's state.

## Tests

`tests/activity_stack.rs` (31 tests) covers:

- cold launch (`onCreate/onStart/onResume`, task/affinity/instance ids);
- A→B ordering and states; intent extras/action handoff (string/int/bool/long)
  and `OnNewIntent` intent replacement;
- result routing: OK + data intent, default `RESULT_CANCELED`, back-button
  override, multi-level for-result chains, results queued for a background
  caller until it is exposed, `finish` on a non-top activity;
- back/task pops: previous task resumed, stack empty, `back()` on empty;
- `singleTop` (declared + flag), new instance when target not on top;
- `singleTask` (existing instance + clear above, cross-task start, affinity
  task reuse with clear), `singleInstance` private task + task switching;
- task affinity grouping with `NEW_TASK`;
- `CLEAR_TOP` (relaunch standard target, `SINGLE_TOP` reuse, caller is the
  target, target absent);
- `noHistory` covering and `noHistory` for-result cancellation;
- `recreate` with/without saved state, `recreate_all` configuration change,
  result routing after recreation;
- snapshot roundtrip (continuation on the restored copy, singleTask
  declaration preserved, source stack untouched, id counters);
- manifest launch mode names, component formatting, flags, error cases.

Verified with:

```
cargo test --test activity_stack
```
