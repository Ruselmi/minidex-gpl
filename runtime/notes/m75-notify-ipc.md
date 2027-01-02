# M7.5 notification IPC and event log

`runtime/src/notify_ipc.rs` adds a standalone (std-only, no VM dependency)
notification pipeline: JSON codec, active-notification store with
dedupe/update and channel grouping, cancel, bounded pub/sub event bus with
retained history, and a JSON line protocol tying them together. Nothing in
`lib.rs`, `vm.rs` or `android.rs` was touched; the module is compiled by
`runtime/tests/m75_notify_ipc.rs` via
`#[path = "../src/notify_ipc.rs"] mod notify_ipc;`. To register it in the
crate, add `pub mod notify_ipc;` to `src/lib.rs` (not done here).

Tests: `cargo test --test m75_notify_ipc` (29 tests).

## JSON codec

Hand-written JSON parser/serializer (no `serde`): strings with all standard
escapes plus `\uXXXX` surrogate pairs, integers/floats, booleans, null,
arrays, objects, whitespace, 64-level nesting limit, and byte-offset syntax
errors. Unknown object members are ignored so newer producers stay
compatible; duplicate keys take the last value; `null` on an optional member
means "absent".

Notification object, fields in serialization order:

```json
{"id":7,"title":"Download","text":"42% complete","channel":"downloads",
 "priority":1,"actions":[{"title":"Pause","icon":"ic_pause","action":"app.PAUSE"}],
 "ongoing":true}
```

Decoding defaults: `title`/`text` = `""`, `channel` = `"default"`,
`priority` = `0` (`default`), `actions` = `[]`, `ongoing` = `false`.
`id` is required and must fit an `i32`. `priority` accepts the Android
integer `-2..=2` or a name (`min`, `low`, `default`/`normal`, `high`, `max`).
An action is an object (`title`, optional `icon`, optional `action`) or a
bare string shorthand for `{"title": ...}`.

| item | signature |
| --- | --- |
| `Notification` | `{ id: i32, title: String, text: String, channel: String, priority: Priority, actions: Vec<NotificationAction>, ongoing: bool }` |
| builders | `Notification::new(id, title, text)` plus `.with_channel/.with_priority/.with_actions/.with_ongoing` |
| codec | `Notification::to_json() -> String`, `Notification::from_json(&str) -> Result<Notification, NotifyError>` |
| batch | `notifications_to_json(&[Notification]) -> String`, `notifications_from_json(&str) -> Result<Vec<Notification>, NotifyError>` |
| `Priority` | `Min..Max` (`Ord`), `as_i32`, `from_i32`, `as_str`, `parse`; `Priority::ALL` |
| `NotificationAction` | `{ title, icon: Option<String>, action: Option<String> }`, `new`, `with_icon`, `with_action` |
| `NotifyError` | `Json(String)` (with byte offset), `MissingField(&'static str)`, `InvalidField { field, message }`; `Display` + `Error` |

Constants: `DEFAULT_CHANNEL = "default"`, `DEFAULT_HISTORY_CAPACITY = 64`.

## Store: dedupe, update, grouping, cancel

`NotificationStore` keeps active notifications newest first.

- **Dedupe key is `id`.** `post(n) -> PostOutcome`:
  - new id -> `Posted` (inserted at front);
  - existing id with different content -> `Updated` (replaced and promoted to
    front, so it also becomes first in its channel group; a channel change
    moves it between groups);
  - existing id with identical payload -> `Unchanged` (no reorder, no event).
- `get(id)`, `contains(id)`, `iter()`, `notifications()`, `len()`, `is_empty()`,
  `channel_ids()` (sorted).
- `grouped() -> Vec<ChannelGroup>`: groups sorted by channel id, entries in
  store order. `ChannelGroup { channel, notifications }` with `len`,
  `is_empty`, `ongoing_count`, `highest_priority`.
- `cancel(id) -> Option<Notification>`, `cancel_channel(&str) -> Vec<Notification>`
  (store order), `cancel_all() -> Vec<Notification>`.
- `to_json()` / `from_json(&str)` snapshot the store as a notification array.

## Event bus

`NotifyBus::new(capacity)` retains at most `capacity` events (`0` is valid:
sequence numbers advance but nothing is retained). `seq` starts at 1 and is
strictly increasing. `emit(kind, notification) -> NotifyEvent` returns the
sequenced copy and drops the oldest retained event when full.

`NotifyEvent { seq, kind, notification }` with `NotifyEventKind::{Posted,
Updated, Canceled}`; `to_json`/`from_json` use
`{"seq":N,"kind":"posted|updated|canceled","notification":{...}}`.

- History: `history()`, `history_since(seq)` (events with `seq > since`),
  `len()`, `is_empty()`, `capacity()`, `latest_seq()`, `oldest_seq()`.
- Subscriptions: `subscribe()` (all events), `subscribe_channel(&str)`,
  `subscribe_filter(Option<&str>, min_priority)`; each returns a subscriber id
  and starts *after* existing events. Filter = channel equality (when set)
  and `priority >= min_priority`.
- Delivery: `poll(subscriber) -> Vec<NotifyEvent>` drains matching events in
  sequence order and advances the cursor; a second poll returns only newer
  events. Events evicted before a slow subscriber polls are not delivered
  and are counted by `missed(subscriber)`. `unsubscribe(id)`,
  `subscriber_count()`, `is_subscribed(id)`.

## Center and IPC line protocol

`NotificationCenter::new(history_capacity)` (or `with_defaults()`) owns a
store and bus:

- `post(n) -> PostOutcome` publishes `Posted`/`Updated`; an `Unchanged`
  dedupe publishes nothing.
- `cancel(id) -> Option<Notification>` publishes `Canceled` for the removed
  notification; unknown id publishes nothing.
- `cancel_channel(&str) -> Vec<Notification>` publishes one `Canceled` per
  removed entry, in store order.
- `store()`, `bus()`, `bus_mut()` expose the parts.
- `handle(NotifyRequest) -> NotifyResponse` and
  `handle_json(&str) -> String`: parse one JSON request line, execute, and
  return one JSON reply line. Malformed requests never panic; they reply with
  `{"ok":false,"error":"..."}` and leave the center untouched.

Requests (`NotifyRequest`, `to_json`/`from_json`):

| request | JSON |
| --- | --- |
| `Post(Notification)` | `{"op":"post","notification":{...}}` |
| `Cancel { id }` | `{"op":"cancel","id":N}` |
| `CancelChannel { channel }` | `{"op":"cancel_channel","channel":"..."}` |
| `Snapshot` | `{"op":"snapshot"}` |
| `History { since }` | `{"op":"history","since":N}` (`since` optional, default 0) |

Replies (`NotifyResponse`, `to_json`/`from_json`):

| reply | JSON |
| --- | --- |
| `Post { id, outcome }` | `{"ok":true,"result":"post","id":N,"outcome":"posted|updated|unchanged"}` |
| `Cancel { id, notification }` | `{"ok":true,"result":"cancel","id":N,"canceled":true|false}` plus `"notification":{...}` when removed |
| `CancelChannel { channel, ids }` | `{"ok":true,"result":"cancel_channel","channel":"...","count":N,"ids":[...]}` |
| `Snapshot { notifications }` | `{"ok":true,"result":"snapshot","notifications":[...]}` |
| `History { since, events }` | `{"ok":true,"result":"history","since":N,"events":[...]}` |
| `Error { message }` | `{"ok":false,"error":"..."}` |

## Tests (`runtime/tests/m75_notify_ipc.rs`)

29 tests covering:

- priority mapping/ordering; notification JSON round-trip, defaults, unknown
  members and duplicate keys, escaping/unicode/surrogate pairs, priority
  names, action shorthands, malformed/mistyped input (every `NotifyError`
  shape), whitespace and number handling, batch arrays;
- store `Posted`/`Updated`/`Unchanged` semantics and promotion order, channel
  grouping and channel moves, cancel paths, snapshot JSON;
- bus sequence numbers and bounded history eviction, zero capacity,
  subscribe/poll-once delivery with channel and priority filters, late
  subscribers, missed-event accounting (including zero capacity),
  unsubscribe/unknown subscriber behavior;
- center event emission for post/update/cancel/cancel-channel, configurable
  history bound;
- IPC protocol: post/update/snapshot/cancel/history round-trips, error
  replies for malformed lines, request/response/event JSON round-trips, and
  `Display` for outcomes/errors.

## Wiring notes (future)

- `android.rs` can hold one `NotificationCenter` per device and translate
  `android.app.NotificationManager.notify/cancel` calls into `post`/`cancel`,
  then serialize `NotifyResponse::Snapshot` for a host-side shade.
- Event log persistence can reuse `NotifyEvent::to_json` per line and
  `NotifyEvent::from_json` on replay.
- `Notification` currently carries the seven core fields only; extras such as
  `timestamp`, `progress` or `tag` can be added with defaults without
  breaking the JSON reader (unknown members are already ignored).
