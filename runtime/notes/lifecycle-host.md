# `lifecycle_host` — lifecycle registry, LiveData, ViewModel store

Files: `src/lifecycle_host.rs`, `tests/lifecycle_host.rs`, this note.
Registered as `pub mod lifecycle_host;` in `lib.rs`. No new dependencies and
no dependency on `m8`, `android.rs` or the VM: the module is a pure host-side
lifecycle library usable by any owner (`LifecycleHost`, `ViewModelHost`,
`Lifecycle`, or a user type implementing `LifecycleOwner`).

## Lifecycle registry

- `State`: `Initialized`, `Created`, `Started`, `Resumed`, `Destroyed`
  (ordinal order matches AndroidX `Lifecycle.State`; `State::is_at_least`).
- `Event`: `OnCreate`, `OnStart`, `OnResume`, `OnPause`, `OnStop`, `OnDestroy`;
  `Event::target_state()` and `Event::is_upward()`.
- `LifecycleObserver` trait with default no-op callbacks `on_create`,
  `on_start`, `on_resume`, `on_pause`, `on_stop`, `on_destroy`, and an
  `on_event(Event)` entry point whose default forwards to the named callbacks
  (override either level).
- `Lifecycle` is a cloneable handle (`Rc<RefCell<..>>`); all clones share one
  registry. API: `new`, `state`, `is_active` (`Started`/`Resumed`),
  `same_instance`, `observer_count`, `add_observer`, `add_boxed_observer`,
  `add_event_observer`, `remove_observer(ObserverId)`, `set_state(target)`,
  `handle_event(event)`.
- `LifecycleOwner` trait: `fn lifecycle(&self) -> &Lifecycle`. Implemented for
  `Lifecycle`, `LifecycleHost` and `ViewModelHost`.
- `LifecycleHost`: concrete owner with `create/start/resume/pause/stop/destroy`
  and `set_state`/`handle_event`/observer helpers (`&self`, since the registry
  is interior-mutable).
- Errors: `LifecycleError::AlreadyDestroyed` (any target other than
  `Destroyed` after destruction) and `LifecycleError::InvalidTarget`
  (`Initialized` requested from a later state).

### Transition semantics

- `set_state(target)` drives one event at a time from the current state to the
  target, so `Initialized → Resumed` dispatches `OnCreate`, `OnStart`,
  `OnResume`, and `Resumed → Destroyed` dispatches `OnPause`, `OnStop`,
  `OnDestroy`. `Initialized → Destroyed` dispatches only `OnDestroy`.
- Idempotent: setting the current state again is a no-op, and repeating an
  event already applied is a no-op (`handle_event`).
- `handle_event` is direction-aware: upward events never move a lifecycle
  down (`OnStart` on `Resumed` is a no-op), downward events never move it up
  (`OnPause`/`OnStop` before the matching start are no-ops), and
  `OnResume`/`OnStart` from an earlier state cascade the missing upward
  events. `OnDestroy` is accepted from any live state and is a no-op when
  already destroyed.
- Late observers are synced on `add_observer`: one added at `Resumed`
  receives `OnCreate`, `OnStart`, `OnResume`; one added at `Started` receives
  `OnCreate`, `OnStart`. An observer added to a `Destroyed` lifecycle is
  registered but never called (AndroidX behavior).
- Removal: `remove_observer(id)` works before, during or after dispatch.
  Observers removed inside a callback do not receive later events; observers
  added inside a callback are synced to the current state.

### Queued (re-entrant) events

Callbacks may call `set_state`/`handle_event` on a clone of the same
`Lifecycle` (the registry drops its inner borrow before invoking each
observer). Such requests are queued as a pending target: the registry first
finishes delivering the current event to every observer, then applies the
queued target (the last request wins) and continues from there. So when an
observer reacts to `OnPause` by requesting `Resumed`, both observers finish
`OnPause` before either receives `OnResume`; when an observer reacts to
`OnStart` by requesting `Destroyed`, the remaining upward path is abandoned
and `OnStop`/`OnDestroy` follow. Transitions requested after the lifecycle
already reached `Destroyed` return `AlreadyDestroyed`.

## LiveData

- `LiveData<T>` (`T: Clone + 'static`) is a cloneable handle over a value and
  its observers. API: `new(initial)`, `empty()`, `get_value`,
  `is_initialized`, `version`, `set_value`, `post_value`, `observe(owner,
  callback)`, `observe_forever(callback)`, `remove_observer(id)`,
  `remove_observers(owner)`, `observer_count`, `has_observers`,
  `has_active_observers`, `active_observer_count`.
- `observe(owner, cb)` registers a `LifecycleObserver` on the owner's
  lifecycle. It is inactive until the owner reaches `Started`; on
  `OnStart`/`OnResume` it becomes active and receives the current value once
  per version (an observer added to an already `Started`/`Resumed` owner gets
  the current value immediately). `OnPause`/`OnStop` deactivate it without
  forgetting its last delivered version, so a value changed while inactive is
  delivered on next activation and an unchanged value is not re-delivered on
  `Resumed`. `OnDestroy` removes the observer (and its lifecycle observer).
- `observe_forever(cb)` is unconditional, receives the current value
  immediately if present, and is removed by `remove_observer`.
- `set_value` updates the value, bumps `version` and synchronously notifies
  active/forever observers; it returns the previous value. If called from
  inside a notification callback the value is queued and delivered after the
  current notification round; `post_value` behaves the same way when called
  re-entrantly (coalescing to the last queued value), and otherwise delivers
  immediately. Delivery order is therefore always increasing in version.
- Callbacks are invoked with no borrow held, so they may call back into the
  `LiveData` handle or change owner lifecycles without panicking.

## ViewModelStore

- `ViewModel` trait: `Any` + default no-op `on_cleared()`.
- `ViewModelKey`: class name (`ViewModelKey::new("com.example.Foo")` or
  `ViewModelKey::of::<T>()`, using `std::any::type_name`) plus an optional
  saved-state key (`with_saved_state("...")`). Two models of the same class
  with different saved-state keys are distinct entries.
- `ViewModelStore`: `HashMap<ViewModelKey, Box<dyn ViewModel>>` with `get<T>`,
  `get_mut<T>`, `get_or_create<T, F>(key, create)` (returns the existing or
  newly created `&mut T`; panics if the key holds another Rust type),
  `contains`, `len`, `is_empty`, `remove` (runs `on_cleared`), `clear` (runs
  `on_cleared` on every model).
- `ViewModelHost`: lifecycle owner carrying a shared
  `Rc<RefCell<ViewModelStore>>`; forwards the lifecycle callbacks/observer
  helpers and offers typed helpers `get_or_create::<T>(saved_state_key, create)`,
  `get::<T>`, `get_mut::<T>` keyed by `ViewModelKey::of::<T>()` +
  optional saved-state key.
- Configuration change retain: `host.on_configuration_changed()` destroys the
  old host's lifecycle (observers get `OnPause`/`OnStop`/`OnDestroy`, so
  LiveData observers bound to the old owner detach) **without** clearing the
  store, and returns a fresh `ViewModelHost` (new `Initialized` lifecycle)
  sharing the same store. Models and their LiveData values survive; a new
  owner can observe the same LiveData and gets the current value.
- Real finish: `host.destroy()` destroys the lifecycle and, unless the host
  was retired through a configuration change, clears the store and runs
  `on_cleared` once (returns `true` when it cleared). A host retired by a
  configuration change never clears the shared store; the recreated host's
  final `destroy()` does.

## Tests

`tests/lifecycle_host.rs` (24 tests):

- Registry: state ordering/event targets; upward and downward ordering with
  idempotent repeats; destroy from `Resumed` and from `Initialized`, terminal
  errors; `handle_event` cascade/no-op behavior; invalid target rejection;
  late-observer catch-up and destroyed-owner silence; removal during dispatch
  (by another observer and by self); observer added during dispatch;
  re-entrant upward request during `OnPause` (queued after both observers get
  `OnPause`); re-entrant destroy during `OnStart` overriding the remaining
  upward path; `LifecycleOwner`/named callbacks.
- LiveData: active window between start and stop, delivery of value changed
  while inactive, no duplicate on resume, auto-removal on destroy; observe on
  already resumed owner; observe_forever and empty LiveData; multiple
  observers and `remove_observers(owner)`; re-entrant `set_value`/`post_value`
  queueing and coalescing; inactive observers skipping intermediate values.
- ViewModel: class + saved-state keying; create/reuse/mutate; `clear`/`remove`
  calling `on_cleared`; host saved-state key separation; configuration change
  retain then final destroy; retained LiveData surviving a configuration
  change and being re-observed on the recreated owner.

Verified standalone with `rustc --test` against `lifecycle_host.rs` (24 passed,
0 failed). The shared-crate `cargo test --test lifecycle_host` run was blocked
at the time by unrelated compile errors in peer files (`intent_filter.rs`
`MatchFailure` `Display` arms and `apk_install.rs` `Option::map_err`); the
lifecycle module itself compiled without errors or warnings in that run.

## Integration notes

- A host activity/session can own a `ViewModelHost` (or `LifecycleHost` and a
  separate `ViewModelStore`), forward its Java `onCreate/onStart/onResume/
  onPause/onStop/onDestroy` calls to the matching methods, and expose
  `host.lifecycle()` to `LiveData::observe`. On a configuration change call
  `on_configuration_changed()` and keep the returned host; on finish call
  `destroy()`.
- This module does not touch `android.rs` `AppSession`; wiring it to the VM
  activity driver is a separate integration step.
