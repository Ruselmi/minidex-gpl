# Accessibility node tree bridge

Clean-room model of the accessibility node-snapshot side of Android
(`android.view.accessibility.AccessibilityNodeInfo` / `AccessibilityEvent`).
Lives in `runtime/src/accessibility.rs` (registered in `lib.rs`) with
integration tests in `runtime/tests/accessibility.rs`. `std` only; no JNI,
no VM dependencies, no TinyDroid code.

## What it provides

- `AccessibilityViewTree` — generic view-tree trait the runtime view hierarchy
  implements. Associated `Node: Copy + Eq + Hash` handle; required traversal
  (`root`, `parent`, `children`) and state/action methods with sensible
  defaults (`text`, `content_description`, `class_name`,
  `view_id_resource_name`, `bounds_in_screen`, `is_clickable`,
  `is_long_clickable`, `is_scrollable`, `is_enabled`, `is_focused`,
  `is_selected`, `is_checkable`, `is_checked`, `is_visible_to_user`, and
  `perform_action`).
- `AccessibilityNodeInfo` — snapshot node with `node_id`, `window_id`,
  `parent_id`, `child_ids`, `text`, `content_description`, `class_name`,
  `view_id_resource_name`, `package_name`, `bounds_in_screen` (`Rect`), and
  the booleans `clickable`, `long_clickable`, `scrollable`, `enabled`,
  `focused`, `selected`, `checkable`, `checked`, `visible_to_user`.
- `AccessibilityTreeBuilder<T>` — walks the view tree from its root in
  pre-order and allocates stable `node_id`s per source handle (starting at 1,
  retained across rebuilds). Cycle/duplicate safe. `clear()` reallocates from
  scratch. `source_node(id)` / `node_id_of(handle)` map between the two sides.
- `AccessibilityNodeTree` — flat immutable snapshot (`nodes`, `root_id`,
  `window_id`, `package_name`) with `node`, `root`, `parent_of`,
  `children_of`, `find_accessibility_node_infos_by_text[_from]` (case-
  insensitive containment over text + content description, Android
  semantics), `find_accessibility_node_infos_by_view_id[_from]` (exact match),
  plus short `find_by_text` / `find_by_view_id` aliases and one-shot `build`.
- `AccessibilityBridge<T>` — owns a view tree + enabled flag + builder +
  latest snapshot + FIFO event queue. `build_tree()` refreshes the snapshot;
  `perform_action(node_id, action)` dispatches only when enabled and the id is
  in the snapshot, rebuilds the snapshot after the view accepts, and queues
  the matching event; `notify_content_changed(id)` / `send_event(type, id)`
  queue explicit events; `events()`, `pop_event()`, `drain_events()` consume
  the queue; `event_time` is a monotonic per-bridge clock from 1.
- `AccessibilityAction` — `Click`, `LongClick`, `ScrollForward`,
  `ScrollBackward`, `SetText(String)`, `Focus`, with `action_id()` and
  `from_action_id(id, text)` using the Android `ACTION_*` constants.
- Event type constants: `TYPE_VIEW_CLICKED`, `TYPE_VIEW_LONG_CLICKED`,
  `TYPE_VIEW_FOCUSED`, `TYPE_VIEW_TEXT_CHANGED`,
  `TYPE_WINDOW_CONTENT_CHANGED`, `TYPE_VIEW_SCROLLED`.

## Behavior details

- Action → event mapping: Click → `TYPE_VIEW_CLICKED`; LongClick →
  `TYPE_VIEW_LONG_CLICKED`; ScrollForward/Backward → `TYPE_VIEW_SCROLLED`;
  SetText → `TYPE_VIEW_TEXT_CHANGED`; Focus → `TYPE_VIEW_FOCUSED`.
  Content changes are explicit via `notify_content_changed`.
- Events carry the source node id and its post-action snapshot fields
  (`class_name`, `text`, `content_description`, `view_id_resource_name`,
  `window_id`, `package_name`). An event is only queued when the view accepted
  the action; rejected actions queue nothing.
- While `is_enabled()` is false, `perform_action`, `notify_content_changed`
  and `send_event` return `false` and leave the view tree and queue untouched.
  Already queued events are kept. `build_tree` still works for diagnostics.
- Node ids stay stable across rebuilds for surviving views; removed views are
  no longer in the snapshot, so actions/events against their old ids are
  rejected. New views get fresh ids.
- `set_enabled(true)` is the default for a new bridge; disable it to model
  `AccessibilityManager` reporting accessibility off.
- Search returns nodes in pre-order document order; empty queries match
  nothing; text search folds case with `to_lowercase`.

## Integration notes

- The host view hierarchy (the runtime's view root / activity window, once
  present) implements `AccessibilityViewTree` over its view handles; the fake
  tree in `runtime/tests/accessibility.rs` is the reference implementation
  shape (`perform_action` returns `false` when the view cannot handle the
  action, e.g. non-clickable, disabled, non-editable for `SetText`).
- One `AccessibilityBridge` per window: pass the window id and package name;
  call `build_tree()` before exposing node ids to a service.
- JNI/runtime wiring (separate file, not part of this change) would map
  `android.view.accessibility.AccessibilityNodeInfo` accessors onto
  `AccessibilityNodeInfo` fields, `performAction(int, Bundle)` onto
  `perform_action` via `AccessibilityAction::from_action_id`, and
  `AccessibilityManager.isEnabled` / settings onto `set_enabled`.
- Queued `AccessibilityEvent`s are plain data, ready to be marshalled into the
  service binder layer by the caller.

## Verification

`cd runtime && cargo test --test accessibility` (uses the shared target dir).
