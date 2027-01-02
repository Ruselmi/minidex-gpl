# Service / broadcast / process lifecycle host (`src/services_lifecycle.rs`)

Standalone (`std`-only) `system_server` model for the component lifecycle an
Android app touches: `Context.startService`/`bindService`, ordered/sticky
broadcasts, the main-looper callback queue, process importance and the
ANR/watchdog timers. No VM dependency; the runtime bridge reads the
`Event` log and turns each entry into a guest callback.

Tests: `tests/services_lifecycle.rs` (38 tests, virtual clock + looper only).

## API surface

| Android side | Host API |
| --- | --- |
| `Context.startService(Intent)` | `start_service(component, Option<Intent>) -> Result<ComponentName, StartError>` |
| `Context.startForegroundService(Intent)` | `start_foreground_service(component, Option<Intent>) -> ComponentName` |
| `Context.stopService(Intent)` | `stop_service(component) -> bool` |
| `Service.stopSelf()` | `stop_self(component) -> bool` |
| `Service.stopSelfResult(int)` | `stop_self_result(component, start_id) -> bool` |
| `Service.startForeground(id, notification)` | `start_foreground(component, notification_id) -> Result<(), ServiceError>` |
| `Service.stopForeground(boolean)` | `stop_foreground(component, remove_notification) -> Result<(), ServiceError>` |
| `Context.bindService(...)` | `bind_service(caller, connection_id, Intent, BIND_* flags) -> Result<(), BindError>` |
| `Context.unbindService(conn)` | `unbind_service(connection_id) -> Result<ComponentName, BindError>` |
| `Context.registerReceiver` | `register_receiver(caller, IntentFilter, ReceiverBehavior) -> Result<RegisterOutcome, ReceiverError>` (`sticky` carries the returned sticky intent) |
| `Context.unregisterReceiver` | `unregister_receiver(receiver_id) -> Result<(), ReceiverError>` |
| `Context.sendBroadcast` | `send_broadcast(Intent) -> broadcast_id` |
| `Context.sendOrderedBroadcast` | `send_ordered_broadcast(Intent, BroadcastOptions) -> broadcast_id` |
| `Context.sendStickyBroadcast` | `send_sticky_broadcast(Intent) -> Result<broadcast_id, BroadcastError>` |
| `Context.removeStickyBroadcast` | `remove_sticky_broadcast(action) -> bool` |
| `ActivityThread.H` | `pump_main_looper()`, `pump_main_looper_step()`, `main_looper_depth()`, `pending_main_events()` |
| AMS/LMK process state | `activity_resumed(package)`, `activity_stopped(package)`, `ensure_process(name)`, `kill_process(name, reason)` |
| `Watchdog` / timers | `advance_time(ms)`, `pending_timers()`, `anrs()`, `watchdog_deadline_ms()` |

Naming/types: `LifecycleHost` (host), `ServiceRecord`, `ConnectionRecord`,
`IntentBindRecord`, `Intent`/`IntentFilter`/`IntentKey`, `Event`,
`MainEvent`, `ProcessRecord`/`ProcessState`, `AnrRecord`/`AnrKind`,
`HostConfig`.

`declare_service(component, ServiceDeclaration { process, start_result,
bind_returns_null })` models the manifest's `<service>` entry: the process
name (default = component package), the `onStartCommand` return value
(default `START_STICKY`) and whether `onBind` returns null.

## Service state machine

`ServiceRecord.state` follows Android's AMS bookkeeping
(`Created`, `Started`, `Bound`, `StartedAndBound`, `Destroyed`) and is
recomputed from `started` plus the live connection count:

* `start_service` creates the record, increments `start_id`, sets
  `started = true`, and **queues** `onCreate` (once per incarnation) and
  `onStartCommand` (every call, with the new `startId`). Callbacks are never
  delivered synchronously; `pump_main_looper()` runs them in order.
* `stop_service` / `stop_self` clear `started` and queue `onDestroy` only
  when no connections remain. A bound service stays alive in state `Bound`
  until `unbind_service` removes the last connection, which then queues
  `onUnbind` followed by `onDestroy`.
* `stop_self_result(start_id)` only stops when `start_id` is both the latest
  requested and the latest delivered start id; otherwise it returns `false`
  and the service keeps running (newer start pending).
* Queued callbacks still run after a stop (create → start → destroy), but a
  queued destroy is skipped if the service was started or bound again before
  the looper reached it.
* `start_id`/`last_start_id` track the id counter and the last delivered id;
  `last_intent` is the last `startService` intent (used for redelivery).

### Binding refcounts (`IntentBindRecord`)

Connections are keyed by the caller-supplied `connection_id` and grouped by
`IntentKey` (= `Intent.FilterComparison`: action, data, type, categories,
package, component — extras/flags ignored).

* `onBind` runs once per intent key while at least one connection holds that
  key; every connection with the same intent shares the same
  `BinderHandle`. `onUnbind` runs when the last connection for that intent is
  removed. Distinct intents get separate `onBind`/`onUnbind` pairs even on
  one service.
* Bind order on the looper: `onCreate` → `onBind` → `onServiceConnected`.
  `onBind` returning null (`bind_returns_null`) delivers `onNullBinding`
  instead; the connection still refcounts normally.
* `bind_service` without `BIND_AUTO_CREATE` on a service that is not running
  returns `BindError::NotRunning` and changes nothing. Missing component →
  `MissingComponent`; duplicate connection id → `DuplicateConnection`;
  unknown unbind → `UnknownConnection`.
* `BIND_*` constants (`BIND_AUTO_CREATE` … `BIND_INCLUDE_CAPABILITIES`) match
  the framework values.

## Broadcasts

* `register_receiver` snapshots the matching sticky intent into
  `RegisterOutcome.sticky`; priority must be in `-1000..=1000`
  (`ReceiverError::PriorityOutOfRange`).
* Matching (`IntentFilter::matches`): action must match; every intent
  category must be in the filter; data matching uses schemes + MIME types
  with `*/*` and `type/*` wildcards and is strict when only one side
  declares data. An intent restricted to `intent.package` only reaches
  receivers registered by that package.
* `send_broadcast` / `send_ordered_broadcast` snapshot matching receivers at
  send time, sorted by priority descending with registration order as the
  tie-break, and queue one `DeliverBroadcast` per receiver plus
  `FinishBroadcast`.
* Ordered broadcasts carry `result_code` / `result_data` / `result_extras`
  (initial values from `BroadcastOptions`). Each receiver's
  `ReceiverBehavior` (`Continue`, `SetResult`, `Abort`, `SetResultAndAbort`)
  models what its `onReceive` does with `setResult*`/`abortBroadcast`.
  `ReceiverOnReceive` includes the result snapshot seen on entry. Aborting
  skips all lower-priority receivers; the final result goes to
  `BroadcastFinished` and, when `result_receiver` is set,
  `BroadcastResultDelivered`.
* Unordered broadcasts deliver to every matching receiver and ignore result
  mutations and aborts.
* Receivers unregistered before the looper reaches their delivery are
  skipped (the snapshot still lists them, `delivered` does not).
* Sticky broadcasts are stored per action (latest replaces older), delivered
  like `sendBroadcast`, returned by later `register_receiver`, removed with
  `remove_sticky_broadcast(action)`; an actionless sticky is
  `BroadcastError::StickyRequiresAction`.

## Main looper

`MainEvent` is the queued work: `CreateService`, `StartCommand`,
`BindService`, `UnbindIntent`, `DestroyService`, `DeliverBroadcast`,
`FinishBroadcast`. `pump_main_looper()` drains the FIFO (events posted while
pumping run in the same call, capped at 100 000 items);
`pump_main_looper_step()` runs a single item and returns it. Nothing in
`start*`/`bind*`/`send*` emits an app callback synchronously; only
service-initiated calls (`start_foreground`/`stop_foreground`) and process
state changes log immediately.

## Processes

`ProcessRecord` per package (pid from 1000) with `ProcessState`:
`Foreground` (100 / adj 0, resumed activity), `ForegroundService`
(125 / 200, a service called `startForeground`), `Service` (300 / 500, any
started/bound service), `Cached` (400 / 900, no components, was in the
foreground), `Background` (400 / 700). Every transition appends
`Event::ProcessStateChanged` with `from`/`to`/`importance`/`oom_adj`.

* Android 8+ policy (default on): `start_service` from a process that is not
  `Foreground`/`ForegroundService` returns
  `StartError::BackgroundStartNotAllowed` and changes nothing.
  `start_foreground_service` is always allowed;
  `HostConfig::enforce_background_start_limit = false` disables the check.
* `kill_process(name, reason)` emits `ProcessDied`, drops queued looper work
  for the dead process, sends `ConnectionOnServiceDisconnected` to connected
  clients, then applies the restart policy:
  * `START_STICKY` / `START_STICKY_COMPATIBILITY` → recreate +
    `onStartCommand(null intent, flags 0, new start id)`;
  * `START_REDELIVER_INTENT` → recreate + `onStartCommand(last intent,
    START_FLAG_REDELIVERY, new start id)`;
  * `START_NOT_STICKY` → dropped;
  * services with `BIND_AUTO_CREATE` connections are recreated and re-bound
    (`onCreate`, `onBind`, `onServiceConnected` with a fresh binder);
  * a restarted process gets a new pid and is `alive` again. Connections
    without `BIND_AUTO_CREATE` on a non-restarted service stay registered
    but disconnected until `unbind_service`.

## ANR / watchdog timers

Virtual clock (`advance_time(ms)`); timers fire in `(deadline, id)` order and
append an `AnrRecord` + `Event::Anr`:

| Timer | Armed | Cancelled | `AnrKind` |
| --- | --- | --- | --- |
| `ServiceStart` | `start_service`/`start_foreground_service` (also restart after kill) | when `onStartCommand` is delivered, or stop | `ServiceStartTimeout` (20 s default) |
| `ForegroundServiceStart` | `start_foreground_service` | `start_foreground`, stop, destroy | `ForegroundServiceTimeout` (10 s default) |
| `Broadcast` | `send_ordered_broadcast` (`BroadcastOptions::timeout_ms` overrides) | `FinishBroadcast` | `BroadcastTimeout` (10 s default) |
| main-thread watchdog | first item queued on the main looper | looper drained | `WatchdogTimeout` (60 s default, target `"main"`) |

An expired service timer marks `ServiceRecord.anr` and
`ProcessRecord.anr`; an expired broadcast timer sets
`BroadcastRecord.timed_out`. Timeouts come from `HostConfig` (defaults =
`SERVICE_START_TIMEOUT_MS`, `FOREGROUND_SERVICE_START_TIMEOUT_MS`,
`BROADCAST_TIMEOUT_MS`, `WATCHDOG_TIMEOUT_MS`).

## Integration notes (VM bridge)

1. Parse `<service>`/`<receiver>` manifest entries into `declare_service`
   and `register_receiver` (a receiver's `onReceive` is modelled by
   `ReceiverBehavior`; map guest calls to `ResultValues`/`Abort`).
2. Call the `start*`/`bind*`/`send*` host methods from the corresponding
   native hooks; map `StartError::BackgroundStartNotAllowed` to
   `IllegalStateException`, `BindError::*` / `ReceiverError::*` to the
   checkable exceptions (`IllegalArgumentException` for bad connection,
   priority, unknown receiver).
3. Drive `pump_main_looper()` once per guest main-loop turn and translate
   each new `Event` into the guest callback:
   `ServiceOn*` → `Service` methods, `ConnectionOn*` → `ServiceConnection`,
   `ConnectionOnNullBinding` → `onNullBinding`,
   `ReceiverOnReceive` → `receiver.onReceive(context, intent)`,
   `BroadcastResultDelivered` → result `BroadcastReceiver`,
   `ProcessStateChanged` → `ActivityManager.RunningAppProcessInfo`,
   `Anr` → ANR dialog/`ApplicationNotResponding`.
4. `activity_resumed`/`activity_stopped` should be driven from the activity
   lifecycle host (`activity_stack`); `kill_process` from low-memory
   simulation. `advance_time` from real elapsed ms.

## Deliberate simplifications

* Only the `ServiceConnection`/receiver callbacks needed by the host are
  modelled; no `onRebind`/`onTaskRemoved`, no `bindService` permissions and
  no per-receiver broadcast permissions.
* `IntentFilter` data matching covers schemes and MIME types (no
  authorities/paths).
* `setResultData(null)` clear semantics are not distinguished from "not set";
  `ResultValues::data = None` leaves the previous data untouched.
* `Service.onStartCommand` return value is fixed per declaration (not per
  intent); restart decisions use the last delivered result.
* `BROADCAST_BG_TIMEOUT` / `SERVICE_BACKGROUND_TIMEOUT` constants are
  exported but `HostConfig` uses the foreground timeouts by default.
