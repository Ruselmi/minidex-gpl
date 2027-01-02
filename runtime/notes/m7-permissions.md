# M7.5 — Runtime permissions & notifications (`src/permissions.rs`)

This module is pure state + policy; it has no dependency on `vm.rs` so the VM
can wire Android natives to it later. Everything is in
`minidex_runtime::permissions`.

## Permission model

- **Normalization** — `normalize_permission("camera")` / `("CAMERA")` /
  `("android.permission.camera")` all yield `android.permission.CAMERA`.
  Custom permissions containing a dot are kept verbatim; bare unknown names are
  prefixed with `android.permission.` and uppercased.
- **Catalogue** — `DANGEROUS_PERMISSIONS` (with runtime-permission group),
  `NORMAL_PERMISSIONS` (install-time auto-grant), `SIGNATURE_PERMISSIONS`,
  `SPECIAL_PERMISSIONS`. Helpers: `protection_level`, `is_dangerous_permission`,
  `is_normal_permission`, `permission_group`, `dangerous_permissions`.
- **Manifest** — `ManifestPermissions::parse(xml)` extracts `<uses-permission>`
  and `<uses-permission-sdk-23 android:name="…"/>` (single or double quotes,
  comments ignored, duplicates removed). `requested()`, `dangerous()`,
  `normal()`, `is_declared()`, `requires_runtime_grant()`.
  `parse_manifest_permissions(xml)` is the free-function form.

## Grants, persistence, check semantics

`PermissionStore` maps `package -> permission -> PermissionRecord { granted,
requested, denial_count, permanently_denied, user_set }`.

| Method | Behaviour |
| --- | --- |
| `install_package(pkg, &manifest)` | auto-grants normal permissions; dangerous stay denied / keep prior persisted state |
| `grant(pkg, perm)` / `revoke(pkg, perm)` | explicit user/settings action |
| `record_denial(pkg, perm)` | increments `denial_count`; 2nd denial sets `permanently_denied` |
| `check(pkg, perm)` | `PERMISSION_GRANTED` (0) / `PERMISSION_DENIED` (-1) |
| `is_granted(pkg, perm)` | bool form |
| `should_show_rationale(pkg, perm)` | true only for dangerous, previously requested, denied once, not permanently denied |
| `to_json()` / `from_json(&str)` | persistence (versioned hand-rolled JSON, no serde); restores grants across process restart/reboot |

`PermissionController::check_permission(pkg, perm)` mirrors
`PackageManager.checkPermission`; `check_self_permission(perm)` mirrors
`Context.checkSelfPermission` for `self_package` (set via
`PermissionController::for_package(pkg)` or `set_self_package`).

## Runtime request registry

`RequestRegistry` holds pending requests (`request_id` starting at 1) and
completed callback results.

1. `create_request(pkg, &[perm], &manifest)` normalizes/dedupes and rejects
   `NotDeclared`, `NotRequestable` (declared but not dangerous) or
   `EmptyRequest`. Returns `PendingRequest { request_id, package, permissions }`.
2. `deliver_decision(&mut store, request_id, &[bool])` validates length
   (`DecisionLen`), grants/denies each permission in the store and stores a
   `PermissionRequestResult { request_id, package, results: Vec<(perm, 0|-1)> }`
   (`granted(perm)`, `all_granted()`).
3. `take_result(request_id)` pops the result exactly once — this is what the VM
   should feed into `Activity.onRequestPermissionsResult(requestCode,
   permissions, grantResults)`.
4. `cancel(id)` / `cancel_all()` abort pending requests.

`PermissionController` wraps `store + requests + self_package` and offers
`start_request`, `deliver_decision`, `take_result`,
`should_show_request_permission_rationale`.

## Notifications

- `NotificationChannel { id, name, description, importance, sound,
  vibration_pattern, show_badge, lockscreen_visibility }`;
  `NotificationChannel::new(id, name, importance)` validates (non-empty id ≤
  255 bytes, non-empty name, importance 0..=5, visibility -1..=1) and has
  `with_*` builders. Constants `IMPORTANCE_*`, `VISIBILITY_*`.
- `Notification { id, channel, title, text, priority, small_icon, actions,
  ongoing, auto_cancel, when }` plus `NotificationAction`. Build through
  `Notification::builder(channel).id(..).title(..).text(..).priority(..)
  .small_icon(res_name).action(title, intent_action).ongoing(..).auto_cancel(..)
  .when(..).build()`. Validation rejects empty channel/title, priority outside
  -2..=2, non-resource icon names and empty action fields.
- `NotificationManager::new(package)` owns per-app state:
  `create_notification_channel` (replaces by id), `delete_notification_channel`
  (also drops active notifications on it), `get_notification_channel`,
  `notification_channels`, `set_notifications_enabled`,
  `notify(notification)` → `Ok` or `MissingChannel` / `BlockedChannel`
  (importance NONE) / `NotificationsDisabled` / `Invalid`, `cancel(id)`,
  `cancel_all()`, `get_active_notification(id)`, `get_active_notifications()`
  (shade order: priority desc, `when` desc, id asc), `active_count`.

## Suggested VM native wiring (not done here)

- `Landroid/content/pm/PackageManager;->checkPermission(Ljava/lang/String;Ljava/lang/String;)I` and
  `Landroid/content/Context;->checkSelfPermission(Ljava/lang/String;)I` →
  `controller.check_permission` / `check_self_permission` (store returned i32
  directly, 0 = granted, -1 = denied).
- `Landroid/app/Activity;->requestPermissions([Ljava/lang/String;I)V` → call
  `controller.start_request(self_pkg, perms, &manifest)`; keep a map from the
  app's `requestCode` to the registry `request_id`, then when the UI returns a
  decision call `deliver_decision` and invoke
  `onRequestPermissionsResult(requestCode, permissions, grantResults)` with
  the taken `PermissionRequestResult` (codes are already 0/-1).
- `shouldShowRequestPermissionRationale` → `store.should_show_rationale`.
- `Landroid/app/NotificationManager;->createNotificationChannel` /
  `deleteNotificationChannel` / `notify` / `cancel` / `cancelAll` /
  `getActiveNotifications` → the matching `NotificationManager` per package.
  Permission gating for `POST_NOTIFICATIONS` is done by the VM (if
  `controller.check_self_permission("POST_NOTIFICATIONS") != 0`, either skip
  posting or surface `NotificationsDisabled`).
- Persist `store.to_json()` (e.g. in the session snapshot) and restore with
  `PermissionStore::from_json`.

## Tests

- Unit tests in `src/permissions.rs` (`cargo test --lib permissions -j 1`).
- Integration tests in `tests/m7_permissions.rs`
  (`cargo test --test m7_permissions -j 1`): manifest parsing, grant/deny
  request flow + rationale + callback, JSON persistence across restart,
  channel validation, posting lifecycle, sorting and cancelAll.
