# M7 host services wired into Vm natives

`src/vm.rs` now hosts an M7 state block (`M7Host`) and a pre-resolution hook
`Vm::try_m7_host_native` called from `call_method` and `invoke_dispatch`
before Java stub method resolution. It also runs before `try_services_native`.
When a host method is not recognized (or input validation fails for a
notification/channel/prefs marker), the hook returns `Ok(None)` so the bundled
framework stub keeps handling the call.

## Permissions (`permissions::PermissionController` / `PermissionStore`)

- Manifest data: parsed from the attached APK's binary
  `AndroidManifest.xml` (`<uses-permission>` / `<uses-permission-sdk-23>`),
  or declared directly with `Vm::set_manifest_permissions` /
  `Vm::set_manifest_permission_xml`.
- Default policy: normal permissions return `PERMISSION_GRANTED` (0);
  dangerous/other undeclared permissions return `PERMISSION_DENIED` (-1).
- Wired methods:
  - `Landroid/content/Context;->checkSelfPermission(String)I`
  - `Landroid/content/Context;->checkCallingOrSelfPermission(String)I`
  - `Landroid/content/Context;->checkPermission(String,II)I`
  - `Landroid/content/pm/PackageManager;->checkPermission(String,String)I`
  - `Landroid/content/pm/PackageManager;->checkSelfPermission(String)I`
  - `Landroid/app/Activity;->requestPermissions([Ljava/lang/String;I)V`
  - `Landroid/app/Activity;->shouldShowRequestPermissionRationale(String)Z`
- `requestPermissions` creates a `PendingRequest` for declared runtime
  permissions (for a manifest with no permission list, the requested
  permissions are treated as the declaration), auto-grants them
  deterministically, records the `(permission, 0/-1)` result for
  `requestCode`, persists the store to
  `<data_dir>/app_data/<pkg>/permissions.json`, logs
  `I/Permissions: requestCode=...`, and invokes
  `Activity.onRequestPermissionsResult(int, String[], int[])` when the
  receiver's method resolves. Undeclared/non-runtime requests record an
  all-denied result and log a warning.
- Public helpers: `Vm::take_permission_result(request_code)` and
  `Vm::deliver_permission_decision(request_code, &[bool])` (for host UI
  denial flows; re-invokes the callback when the requesting Activity is
  still known).
- Grants persist across `Vm` instances via the data directory.

## Notifications (`permissions::NotificationManager`)

Per package, host-backed methods:
- `NotificationManager;->createNotificationChannel(NotificationChannel)V`
- `NotificationManager;->deleteNotificationChannel(String)V`
- `NotificationManager;->notify(ILandroid/app/Notification;)V`
- `NotificationManager;->notify(String,ILandroid/app/Notification;)V`
- `NotificationManager;->cancel(I)V` / `cancel(String,I)V`
- `NotificationManager;->cancelAll()V`
- `NotificationManager;->areNotificationsEnabled()Z`
- `NotificationManager;->setNotificationsEnabled(Z)V`
- `NotificationManager;->getActiveNotificationCount()I`

Java `NotificationChannel` and `Notification` objects are read from their
stub fields (id/name/importance; channelId/contentTitle/contentText/
priority/when/ongoing/autoCancel). Invalid objects or host validation errors
fall back to the Java stub. `POST_NOTIFICATIONS` is not gated by the host
manager; permission checks remain available to callers.

## SharedPreferences (`storage::SharedPreferences`)

- `Context;->getSharedPreferences(String,I)` returns a host-backed
  `SharedPreferencesImpl` wrapper (marker fields `_m7_pkg`, `_m7_name`).
- Wired wrapper methods: `getString/getInt/getLong/getFloat/getBoolean`,
  `contains`, `edit`, `registerOnSharedPreferenceChangeListener`,
  `unregisterOnSharedPreferenceChangeListener` (no-op).
- Wired editor (`SharedPreferencesImpl$EditorImpl`) methods:
  `putString/putInt/putLong/putFloat/putBoolean`, `remove`, `clear`,
  `commit` (returns true), `apply`. Pending operations are buffered on the
  editor object and applied atomically on `commit`/`apply`, then persisted
  through `storage::SharedPreferences::commit` to
  `<data_dir>/app_data/<pkg>/shared_prefs/<name>.xml`.
- Base directory: `Vm::set_host_data_dir(dir)`, else env
  `MINIDEX_DATA_DIR`, else `<temp>/minidex-data`. `AppDirs` validates the
  package and prefs name (empty prefs name -> `default`).

## org.json

Host-backed `JSONObject` / `JSONArray` via `storage::JsonValue` (used when
the object was constructed through the host hook; otherwise the Java stub
handles the call):

- Constructors `()` and `(String)` (parse; throws `JSONException` on bad JSON
  or mismatched root type).
- JSONObject: `put` overloads, `get`, `opt`, `getString`, `optString`,
  `getInt/optInt`, `getLong/optLong`, `getDouble/optDouble`,
  `getBoolean/optBoolean`, `getJSONObject/optJSONObject`,
  `getJSONArray/optJSONArray`, `has`, `isNull`, `remove`, `length`,
  `toString()`.
- JSONArray: `put` (append and indexed), `get`, `opt`, `getString`,
  `optString`, `getInt/optInt`, `getLong/optLong`, `getDouble/optDouble`,
  `getBoolean/optBoolean`, `isNull`, `getJSONObject/optJSONObject`,
  `getJSONArray/optJSONArray`, `length`, `toString()`.

## Tests

`runtime/tests/m7_vm_host.rs` (4 tests, all green):
- `permission_flow_default_deny_request_grant_and_persistence`
- `shared_preferences_round_trip_and_persistence`
- `notification_channel_and_notify_are_host_backed`
- `json_object_and_array_parse_put_and_serialize`

Run: `cargo test --test m7_vm_host -j 1 -- --test-threads=1`.

## Integration notes

- The hook is intentionally before `resolve_method`, so host behaviour
  overrides the stub bodies whenever a matching method/proto pair is found.
- `SharedPreferencesImpl` and `EditorImpl` wrapper objects use marker fields
  instead of relying on the Java stub's private maps.
- Media was not wired (out of scope after prioritizing permissions,
  notifications, SharedPreferences, and JSON).
