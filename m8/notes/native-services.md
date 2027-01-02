# M8 native Android services layer

Host-side model of the Android system services that native ARM64 libraries
reach through the framework bridge, in `m8/src/native_services.rs`
(`pub mod native_services;` is already registered in `lib.rs`).

Everything is deterministic: package order is sorted by name, broadcast and
service queues are FIFO, timestamps come from `SIM_EPOCH_MS`
(`1_700_000_000_000`), and every generated object/handle starts from a fixed
per-type base (`0x7100_0001`, `0x7110_0001`, ...).

## State overview (`NativeServicesState`)

| Field | Type | What it models |
|---|---|---|
| `packages` | `PackageManagerState` | installed package records, system features, permission grants, component registry, intent resolution |
| `activities` | `ActivityManagerState` | `startActivity` launch log plus handle tables for `Intent`, `IntentFilter`, `ResolvedComponent` |
| `broadcasts` | `BroadcastState` | dynamic receiver registrations, broadcast delivery queue, ordered-broadcast result state |
| `services` | `ServiceState` | running services, queued `onStartCommand` deliveries, bindings |
| `clipboard` | `ClipboardState` | primary clip, change sequence, clip handles |
| `location` | `LocationState` | provider enable flags, last known fixes, listeners, GPS simulation, fix handles |
| `notifications` | `NotificationState` | active notifications, channels, enabled/interruption switches, notification drafts |
| `current_package` | `String` | package used for `checkSelfPermission`, dynamic receivers and notification ownership (default `minidex.app`) |

## PackageManager

- `PackageRecord::new(package, version_code, version_name)` + builders
  (`with_label`, `with_installer`, `with_target_sdk`, `with_min_sdk`,
  `with_uid`, `with_system`, `with_permissions`, `with_feature`,
  `with_activity/with_service/with_receiver/with_provider(class, exported, filters)`).
- `PackageManagerState`: `install` (assigns a deterministic uid `10_000 + n`
  when the record's uid is 0; returns `true` when new), `uninstall`, `get`,
  `packages()` (name order), `package_names`, `count`, `has_system_feature` /
  `add_system_feature` / `set_system_features`, `check_permission`,
  `grant_permission` (only for requested permissions), `revoke_permission`.
- Default system features: audio output, bluetooth, camera, location gps,
  location network, touchscreen, vulkan version, wifi and app widgets;
  replace the set with `set_system_features` or extend it with
  `add_system_feature`.
- `resolve(intent, kind)` / `resolve_all(intent, kind)`:
  - explicit `intent.component` must name an installed component of the
    requested kind (exported not required, matching an explicit `am start`
    from the same package); resolved as a single candidate;
  - implicit intents only see exported components; a component matches when
    any of its `IntentFilter`s matches; `MATCH_DEFAULT_ONLY` (in
    `intent.flags`) additionally requires the filter to carry
    `android.intent.category.DEFAULT`;
  - ranking: `filter.priority * 100` + exact MIME (20) / wildcard MIME (10) +
    scheme (5); ties break on (package, class) order; `resolve` returns the
    first of `resolve_all`.
- `IntentFilter::match_score`: an intent action must be listed (or the filter
  has no actions when the intent has none); every intent category must be in
  the filter; data matching requires a matching MIME type (exact or `*/*`,
  `type/*`) and a listed scheme when the intent carries a URI (a scheme-less
  filter only matches typed data without a URI, or a URI plus MIME type).

## Intent / startActivity stub

- `Intent` is a builder value type: `action`, `data_uri`, `mime_type`,
  `package`, `component`, `categories` (`BTreeSet`), `flags`, `extras`
  (`BTreeMap<String, IntentExtra>`).
- `ComponentName::new("pkg", ".Main")` expands the class to `pkg.Main`;
  `flatten()` -> `pkg/pkg.Main`; `parse()` reverses it.
- `NativeServicesState::start_activity(intent)` resolves the intent, appends
  an `ActivityLaunch { intent, resolved, started }` to
  `activities.launches()` and returns the resolved component (`None` = would
  be `ActivityNotFoundException`; the failed attempt is still recorded with
  `started = false`). The host can poll `activities.last_launch()` to forward
  the launch to the real activity host.

## BroadcastReceiver / Service

Broadcast:

- Dynamic registration: `register_receiver(class, Vec<IntentFilter>) -> handle`,
  `unregister_receiver(handle) -> bool`. Static receivers come from
  `PackageRecord::with_receiver(...)` components.
- `send_broadcast(&intent) -> usize` resolves all matching receivers (static
  first in (package, class) order, then dynamic by registration handle) and
  pushes one `BroadcastDelivery` per receiver onto the queue. Returns the
  number queued (0 when nothing matches).
- `next_broadcast()` pops the next delivery; deliveries carry
  `receiver: ReceiverTarget` (`Static { package, class }` or
  `Dynamic { handle, class }`) and the `Intent`.
- Ordered: `send_ordered_broadcast(&intent) -> ordered_id` queues matching
  receivers by descending match score (ties by sort key) and returns the id.
  `set_broadcast_result(id, code, data)`, `abort_broadcast(id)` (drops the
  remaining deliveries), `finish_broadcast(id)`, and
  `broadcasts.ordered(id)` expose `result_code`, `result_data`, `aborted`,
  `finished`, `remaining`. Popping the last delivery marks the broadcast
  finished; an ordered broadcast with no receivers is finished immediately.

Service:

- `start_service(&intent) -> Option<start_handle>`: resolves a Service
  component, marks it running (deduplicated) and queues a `ServiceStart`
  (`component`, `intent`, monotonic `start_id` = `onStartCommand` id).
- `next_service_start()` drains the queue; `services.running()`,
  `services.is_running(component)`, `services.pending_starts()`.
- `stop_service(&intent) -> bool`: removes the resolved service from running
  and drops any of its queued starts.
- `bind_service(&intent) -> Option<binding_handle>` marks the service running
  and records a `ServiceBinding`; `unbind_service(handle)` deactivates it
  once; `services.active_bindings()`.

## ClipboardManager

- `ClipData::text(label, text)`, `ClipData::uri(label, uri)`,
  `ClipData::new(label, items)`; `first_text()`, `first_uri()`,
  `mime_types()` (`text/plain`, `text/uri-list`).
- `clipboard.set_primary_clip(clip)`, `primary_clip()`, `primary_text()`,
  `has_primary_clip()`, `clear_primary_clip() -> bool`.
- `sequence()` increments on every mutation that changes state (set, or a
  clear that actually had a clip); `set_count()` counts sets. Host
  `OnPrimaryClipChangedListener` dispatch can watch `sequence()`.

## LocationManager

- Providers `gps`, `network`, `passive`, `fused` exist and start enabled;
  `set_provider_enabled`, `is_provider_enabled`, `providers(enabled_only)`.
- `get_last_known_location(provider)` returns `None` when the provider is
  unknown or disabled (matching Android), otherwise the last fix.
- `simulate_fix(provider, lat, lon, accuracy) -> Option<usize>`: `None` when
  the provider is disabled; otherwise stamps the fix with the simulated clock
  (`SIM_EPOCH_MS`, +1 s per simulated fix), stores it as last known and
  queues deliveries to every listener on that provider or `fused`. Returns
  the number of deliveries queued.
- `request_location_updates(provider, min_time_ms, min_distance_m) -> Option<u64>`
  and `request_single_update(provider)` register listeners; single-shot
  listeners are removed after their first delivery. `remove_updates(handle)`,
  `active_listener_count()`, `listener(handle)`.
- Gating: a listener with `min_time_ms > 0` / `min_distance_m > 0` skips
  fixes that arrive sooner/shorter than the threshold relative to its last
  delivered fix (haversine distance via `LocationFix::distance_m`).
- `next_update()` pops a `LocationUpdate { listener, fix, handle }`;
  `location(handle)` resolves the stored fix.

## Notification state

- `Notification::new(package, id, title, text)` + `with_tag`,
  `with_channel`, `with_importance`, `with_ongoing`, `with_auto_cancel`,
  `with_when`; `key()` is `package|tag-or-null|id`.
- `notifications.notify(n) -> bool`: `false` when notifications are disabled
  globally or the target channel is disabled; a missing channel is created
  with the notification's importance; `when_ms == 0` gets the simulated
  clock; same key replaces in place (posting order preserved).
- `cancel(package, tag, id)`, `cancel_all(Option<package>)`,
  `active()`, `active_count()`, `find(package, tag, id)`, `posted_count()`,
  `cancelled_count()`.
- Channels: `create_channel(id, name, importance)`, `delete_channel`,
  `channel`, `set_channel_enabled`, `channels()`. Global switches:
  `set_enabled` / `are_notifications_enabled`, `set_interruption_filter` /
  `interruption_filter`.

## JNI-like function table and dispatch

`SERVICE_FUNCTIONS: &[ServiceFunction]` is the single source of truth for the
HLE surface. Each entry:

```rust
pub struct ServiceFunction {
    pub symbol: &'static str,      // "svc::<Class>::<method>"
    pub class: &'static str,       // JNI class descriptor, e.g. "Landroid/content/ClipboardManager;"
    pub method: &'static str,      // Java method name
    pub descriptor: &'static str,  // JNI method descriptor (guest ABI form)
    pub op: ServiceOp,             // routing tag
    pub synthetic: bool,           // true for Minidex helpers / adapted ABIs
}
```

Covered classes: `PackageManager`, `Intent`, `IntentFilter`,
`ActivityManager`, `Context`, `ClipData`, `ClipboardManager`,
`LocationManager`, `Location`, `Notification`, `NotificationManager`, plus
the synthetic helpers `Lminidex/hle/BroadcastQueue;`,
`Lminidex/hle/ServiceQueue;` and `ComponentName.flattenToString`.

Calling convention of `NativeServicesState::dispatch(symbol, cpu, mem)` (same
shape as `JniGuestState::dispatch`):

- `x0` = `JNIEnv*` — ignored;
- `x1` = receiver/thiz handle (0 for static calls): an `Intent`,
  `IntentFilter`, `ClipData`, `Location`, `Notification` draft,
  `ComponentName`, delivery or service-start handle depending on the method;
- `x2..` = arguments — integers in registers, `String` arguments as guest
  C-string pointers (0 = null), modelled objects as the handles returned by
  `svc::Intent::new`, `svc::IntentFilter::new`, `svc::ClipData::new`,
  `svc::Notification::new` and the lookup/queue ops, `double`/`float`
  arguments as IEEE-754 bit patterns.

Return values: ints sign-extended to 64 bits (`-1` for `PERMISSION_DENIED` /
`START_ACTIVITY_NOT_FOUND`), booleans 0/1, guest strings as freshly allocated
C-string pointers (0 = null), objects as handles (0 = null).
`dispatch` returns `None` (and mutates nothing) for an unknown symbol.

Representative op semantics:

| Symbol | Args (x1, x2..) | Result |
|---|---|---|
| `svc::PackageManager::getPackageInfo` | x2 pkg, x3 flags | handle (0 if not installed) |
| `svc::PackageManager::getApplicationLabel` | x2 info handle | C-string label (0 if unknown) |
| `svc::PackageManager::resolveActivity` | x2 intent handle, x3 flags | component handle (0 = none) |
| `svc::Intent::new` | — | intent handle |
| `svc::ActivityManager::startActivity` | x2 intent handle | `START_ACTIVITY_OK` / `START_ACTIVITY_NOT_FOUND` |
| `svc::Context::registerReceiver` | x2 class string, x3 filter handle | registration handle |
| `svc::Context::sendBroadcast` | x2 intent handle | deliveries queued |
| `svc::BroadcastQueue::nextDelivery` | — | delivery handle (0 = empty) |
| `svc::Context::startService` | x2 intent handle | component handle (0 = not found) |
| `svc::ServiceQueue::nextStart` | — | start handle (0 = empty) |
| `svc::ClipboardManager::getPrimaryClip` | — | clip handle snapshot (0 = empty) |
| `svc::LocationManager::requestLocationUpdates` | x2 provider, x3 min time, x4 min distance f32 bits | listener handle (0 = unknown provider) |
| `svc::LocationManager::simulateFix` | x2 provider, x3 lat f64 bits, x4 lon f64 bits, x5 accuracy f32 bits | deliveries queued |
| `svc::LocationManager::nextUpdate` | — | location handle (0 = empty) |
| `svc::NotificationManager::notify` | x2 id, x3 draft handle | 1 posted / 0 dropped |
| `svc::NotificationManager::notifyTagged` | x2 tag, x3 id, x4 draft handle | 1 posted / 0 dropped |

`tests/m8_native_services.rs` exercises the table (symbol/descriptor shape,
unique symbols/ops) and every service's dispatch path.

## Hookup into `hle_thunks.rs` (not edited by this change)

1. In `HleRegistry` (`m8/src/hle_thunks.rs`), add a field and initialise it in
   `HleRegistry::new()`:

   ```rust
   pub services: crate::native_services::NativeServicesState,
   // ...
   services: crate::native_services::NativeServicesState::new(),
   ```

2. In `HleRegistry::dispatch`, right after the existing `jni::` fast path
   (before the big `match symbol`), add:

   ```rust
   if symbol.starts_with(crate::native_services::SVC_SYMBOL_PREFIX) {
       if let Some(ret) = self.services.dispatch(symbol, cpu, mem) {
           cpu.x[0] = ret;
           return;
       }
   }
   ```

3. Guest ELFs that import `svc::*` symbols resolve through the HLE slot
   table: bind each table entry to a slot, e.g. next to `install_jni` or in
   the ELF loader setup:

   ```rust
   for f in crate::native_services::SERVICE_FUNCTIONS {
       mem.allocate_hle_slot(f.symbol)?;
   }
   ```

4. Optional: after boot, seed `rt.hle.services.packages.install(...)` with the
   APK's manifest package/components so intent resolution, broadcasts and
   services have real data; set `hle.services.set_current_package(pkg)` to
   the foreground package.

## Tests

`m8/tests/m8_native_services.rs` (14 tests):

- `package_manager_records_features_and_permissions`
- `intent_resolution_explicit_implicit_and_priority`
- `start_activity_records_success_and_failure`
- `broadcast_dispatch_queue_and_dynamic_registration`
- `ordered_broadcast_priority_result_and_abort`
- `service_start_stop_and_binding`
- `clipboard_primary_clip_get_set_and_clear`
- `location_providers_last_known_and_listener_delivery`
- `location_single_shot_and_min_time_distance_gating`
- `notification_post_update_cancel_and_channels`
- `service_function_table_is_complete_and_well_formed`
- `dispatch_package_intent_and_activity_flow`
- `dispatch_broadcast_and_service_queues`
- `dispatch_clipboard_location_and_notification`

Run from `m8/`:

```powershell
$env:CARGO_TARGET_DIR = "D:\cargo\target"
cargo test --test m8_native_services
```
