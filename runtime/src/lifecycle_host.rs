// SPDX-License-Identifier: GPL-3.0-or-later
//! Host lifecycle registry, LiveData-style observable values and retained
//! `ViewModelStore`.
//!
//! The registry models the AndroidX `Lifecycle` core without depending on the
//! Java framework: a [`LifecycleOwner`] exposes a [`Lifecycle`] handle that
//! tracks one of five [`State`]s (`INITIALIZED`, `CREATED`, `STARTED`,
//! `RESUMED`, `DESTROYED`) and dispatches the six [`Event`]s
//! (`ON_CREATE`, `ON_START`, `ON_RESUME`, `ON_PAUSE`, `ON_STOP`,
//! `ON_DESTROY`) to registered [`LifecycleObserver`]s.
//!
//! Transitions are idempotent. Requests made while an event is being
//! dispatched are queued and processed after the current event has been
//! delivered to every observer, so observers always see a coherent event
//! sequence (the last queued request wins).
//!
//! [`LiveData`] is a cloneable handle around a value with lifecycle-aware
//! observers: an observer is active only while its owner is at least
//! `STARTED`, receives the current value when it becomes active (once per
//! version) and is removed when its owner is destroyed.
//!
//! [`ViewModelStore`] keys boxed [`ViewModel`]s by class name plus an optional
//! saved-state key. [`ViewModelHost`] keeps that store across configuration
//! changes and clears it (calling `ViewModel::on_cleared`) on a real destroy.

use std::any::Any;
use std::cell::{Ref, RefCell, RefMut};
use std::collections::HashMap;
use std::fmt;
use std::rc::{Rc, Weak};

// ---------------------------------------------------------------------------
// State and events
// ---------------------------------------------------------------------------

/// Lifecycle states in ordinal order, matching AndroidX `Lifecycle.State`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum State {
    Initialized,
    Created,
    Started,
    Resumed,
    Destroyed,
}

impl State {
    /// `true` when `self` is at or above `other` in the ordinal ordering
    /// (`INITIALIZED < CREATED < STARTED < RESUMED < DESTROYED`).
    pub fn is_at_least(self, other: State) -> bool {
        self.rank() >= other.rank()
    }

    fn rank(self) -> u8 {
        match self {
            State::Initialized => 0,
            State::Created => 1,
            State::Started => 2,
            State::Resumed => 3,
            State::Destroyed => 4,
        }
    }
}

/// A lifecycle callback. `ON_CREATE`, `ON_START` and `ON_RESUME` move the
/// lifecycle up; `ON_PAUSE`, `ON_STOP` and `ON_DESTROY` move it down.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Event {
    OnCreate,
    OnStart,
    OnResume,
    OnPause,
    OnStop,
    OnDestroy,
}

impl Event {
    /// The state the lifecycle reaches after this event is delivered.
    pub fn target_state(self) -> State {
        match self {
            Event::OnCreate => State::Created,
            Event::OnStart => State::Started,
            Event::OnResume => State::Resumed,
            Event::OnPause => State::Started,
            Event::OnStop => State::Created,
            Event::OnDestroy => State::Destroyed,
        }
    }

    /// `true` for the three creation/start/resume events.
    pub fn is_upward(self) -> bool {
        matches!(self, Event::OnCreate | Event::OnStart | Event::OnResume)
    }
}

/// The next single event that moves `from` one step toward `to`.
///
/// Downward from `CREATED` is `ON_DESTROY`; `RESUMED` always pauses first and
/// `STARTED` always stops first, so `set_state(Destroyed)` from `RESUMED`
/// produces `ON_PAUSE`, `ON_STOP`, `ON_DESTROY`. A lifecycle destroyed
/// straight from `INITIALIZED` receives only `ON_DESTROY`.
fn step_event(from: State, to: State) -> Option<Event> {
    use Event::*;
    use State::*;
    if from == to {
        return None;
    }
    match (from, to) {
        (Initialized, Created | Started | Resumed) => Some(OnCreate),
        (Initialized, Destroyed) => Some(OnDestroy),
        (Created, Started | Resumed) => Some(OnStart),
        (Created, Destroyed) => Some(OnDestroy),
        (Started, Resumed) => Some(OnResume),
        (Started, Created | Destroyed) => Some(OnStop),
        (Resumed, Started | Created | Destroyed) => Some(OnPause),
        _ => None,
    }
}

/// Invalid lifecycle operations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LifecycleError {
    /// The lifecycle is already `DESTROYED`; only `DESTROYED` is accepted.
    AlreadyDestroyed,
    /// `INITIALIZED` cannot be re-entered from a later state.
    InvalidTarget(State),
}

impl fmt::Display for LifecycleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LifecycleError::AlreadyDestroyed => f.write_str("lifecycle is already destroyed"),
            LifecycleError::InvalidTarget(state) => {
                write!(f, "cannot move lifecycle to {:?}", state)
            }
        }
    }
}

impl std::error::Error for LifecycleError {}

// ---------------------------------------------------------------------------
// Observers
// ---------------------------------------------------------------------------

/// An owner of a [`Lifecycle`]. Implemented for [`Lifecycle`],
/// [`LifecycleHost`] and [`ViewModelHost`]; user owners can implement it too.
pub trait LifecycleOwner {
    fn lifecycle(&self) -> &Lifecycle;
}

/// Callback interface for lifecycle changes. Every method defaults to a
/// no-op, so observers override only the callbacks they need. `on_event` has
/// a default implementation that forwards to the named callbacks; overriding
/// it replaces all of them.
pub trait LifecycleObserver {
    fn on_create(&mut self) {}
    fn on_start(&mut self) {}
    fn on_resume(&mut self) {}
    fn on_pause(&mut self) {}
    fn on_stop(&mut self) {}
    fn on_destroy(&mut self) {}

    fn on_event(&mut self, event: Event) {
        match event {
            Event::OnCreate => self.on_create(),
            Event::OnStart => self.on_start(),
            Event::OnResume => self.on_resume(),
            Event::OnPause => self.on_pause(),
            Event::OnStop => self.on_stop(),
            Event::OnDestroy => self.on_destroy(),
        }
    }
}

/// Handle identifying a registered observer for [`Lifecycle::remove_observer`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ObserverId(u64);

impl ObserverId {
    pub fn value(self) -> u64 {
        self.0
    }
}

struct CallbackObserver<F: FnMut(Event)> {
    callback: F,
}

impl<F: FnMut(Event)> LifecycleObserver for CallbackObserver<F> {
    fn on_event(&mut self, event: Event) {
        (self.callback)(event);
    }
}

type SharedObserver = Rc<RefCell<Box<dyn LifecycleObserver>>>;

struct ObserverEntry {
    id: ObserverId,
    observer: SharedObserver,
    state: State,
}

struct LifecycleInner {
    state: State,
    observers: Vec<ObserverEntry>,
    next_id: u64,
    target: State,
    pending_target: Option<State>,
    driving: bool,
}

/// A cloneable handle to a lifecycle registry. All clones share the same
/// state and observers, which lets observer callbacks re-enter the registry
/// while an event is being dispatched.
#[derive(Clone)]
pub struct Lifecycle {
    inner: Rc<RefCell<LifecycleInner>>,
}

impl fmt::Debug for Lifecycle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let inner = self.inner.borrow();
        f.debug_struct("Lifecycle")
            .field("state", &inner.state)
            .field("target", &inner.target)
            .field("observers", &inner.observers.len())
            .finish()
    }
}

impl Lifecycle {
    pub fn new() -> Self {
        Lifecycle {
            inner: Rc::new(RefCell::new(LifecycleInner {
                state: State::Initialized,
                observers: Vec::new(),
                next_id: 0,
                target: State::Initialized,
                pending_target: None,
                driving: false,
            })),
        }
    }

    pub fn state(&self) -> State {
        self.inner.borrow().state
    }

    /// `true` while the lifecycle is in `STARTED` or `RESUMED`.
    pub fn is_active(&self) -> bool {
        matches!(self.state(), State::Started | State::Resumed)
    }

    /// `true` if both handles refer to the same registry.
    pub fn same_instance(&self, other: &Lifecycle) -> bool {
        Rc::ptr_eq(&self.inner, &other.inner)
    }

    pub fn observer_count(&self) -> usize {
        self.inner.borrow().observers.len()
    }

    /// Move the lifecycle to `target`, dispatching every intermediate event.
    ///
    /// Idempotent for the current state. From `DESTROYED` only `DESTROYED` is
    /// accepted; requesting `INITIALIZED` from a later state is an error.
    pub fn set_state(&self, target: State) -> Result<(), LifecycleError> {
        {
            let mut inner = self.inner.borrow_mut();
            let current = inner.state;
            if current == State::Destroyed {
                return if target == State::Destroyed {
                    Ok(())
                } else {
                    Err(LifecycleError::AlreadyDestroyed)
                };
            }
            if target == State::Initialized && current != State::Initialized {
                return Err(LifecycleError::InvalidTarget(target));
            }
            if inner.driving {
                inner.pending_target = Some(target);
                return Ok(());
            }
            if current == target {
                return Ok(());
            }
            inner.driving = true;
            inner.target = target;
        }
        self.drive();
        Ok(())
    }

    /// Apply a single lifecycle event.
    ///
    /// Upward events never move a lifecycle down: `handle_event(OnStart)` on
    /// a `RESUMED` lifecycle is a no-op, and `handle_event(OnResume)` from
    /// `INITIALIZED` cascades `ON_CREATE`, `ON_START`, `ON_RESUME`. Downward
    /// events never move a lifecycle up. Applying an event that has already
    /// happened is a no-op.
    pub fn handle_event(&self, event: Event) -> Result<(), LifecycleError> {
        let state = self.state();
        match event {
            Event::OnCreate | Event::OnStart | Event::OnResume => {
                if state == State::Destroyed {
                    return Err(LifecycleError::AlreadyDestroyed);
                }
                let target = event.target_state();
                if state.is_at_least(target) {
                    Ok(())
                } else {
                    self.set_state(target)
                }
            }
            Event::OnPause => {
                if state == State::Destroyed {
                    return Err(LifecycleError::AlreadyDestroyed);
                }
                if state == State::Resumed {
                    self.set_state(State::Started)
                } else {
                    Ok(())
                }
            }
            Event::OnStop => {
                if state == State::Destroyed {
                    return Err(LifecycleError::AlreadyDestroyed);
                }
                if matches!(state, State::Resumed | State::Started) {
                    self.set_state(State::Created)
                } else {
                    Ok(())
                }
            }
            Event::OnDestroy => {
                if state == State::Destroyed {
                    Ok(())
                } else {
                    self.set_state(State::Destroyed)
                }
            }
        }
    }

    /// Register an observer and sync it immediately to the current state.
    ///
    /// An observer added while the lifecycle is `RESUMED` receives
    /// `ON_CREATE`, `ON_START` and `ON_RESUME` in order. An observer added to
    /// an already `DESTROYED` lifecycle is registered but receives no
    /// callbacks, matching AndroidX.
    pub fn add_observer<O: LifecycleObserver + 'static>(&self, observer: O) -> ObserverId {
        self.insert_observer(Box::new(observer))
    }

    /// Register a boxed observer.
    pub fn add_boxed_observer(&self, observer: Box<dyn LifecycleObserver>) -> ObserverId {
        self.insert_observer(observer)
    }

    /// Register a callback that receives every lifecycle event.
    pub fn add_event_observer(&self, callback: impl FnMut(Event) + 'static) -> ObserverId {
        self.insert_observer(Box::new(CallbackObserver { callback }))
    }

    fn insert_observer(&self, observer: Box<dyn LifecycleObserver>) -> ObserverId {
        let (id, should_drive) = {
            let mut inner = self.inner.borrow_mut();
            inner.next_id += 1;
            let id = ObserverId(inner.next_id);
            let initial_state = if inner.state == State::Destroyed {
                State::Destroyed
            } else {
                State::Initialized
            };
            inner.observers.push(ObserverEntry {
                id,
                observer: Rc::new(RefCell::new(observer)),
                state: initial_state,
            });
            let should_drive = !inner.driving && inner.state != State::Destroyed;
            (id, should_drive)
        };
        if should_drive {
            self.drive();
        }
        id
    }

    /// Remove an observer. Returns `false` if it was already removed.
    pub fn remove_observer(&self, id: ObserverId) -> bool {
        let mut inner = self.inner.borrow_mut();
        let before = inner.observers.len();
        inner.observers.retain(|entry| entry.id != id);
        inner.observers.len() != before
    }

    /// Drive the lifecycle state toward `target` and sync every observer,
    /// one callback at a time with no borrow held across callbacks.
    fn drive(&self) {
        enum Action {
            Call(SharedObserver, Event),
            Continue,
            Done,
        }
        loop {
            let action = {
                let mut inner = self.inner.borrow_mut();
                let current = inner.state;
                let mut lagging = None;
                for entry in inner.observers.iter_mut() {
                    if entry.state == current {
                        continue;
                    }
                    match step_event(entry.state, current) {
                        Some(event) => {
                            entry.state = event.target_state();
                            lagging = Some((entry.observer.clone(), event));
                        }
                        None => entry.state = current,
                    }
                    break;
                }
                if let Some((observer, event)) = lagging {
                    Action::Call(observer, event)
                } else {
                    if let Some(pending) = inner.pending_target.take() {
                        inner.target = pending;
                    }
                    if inner.state != inner.target {
                        match step_event(inner.state, inner.target) {
                            Some(event) => inner.state = event.target_state(),
                            None => inner.target = inner.state,
                        }
                        Action::Continue
                    } else {
                        inner.driving = false;
                        Action::Done
                    }
                }
            };
            match action {
                Action::Call(observer, event) => observer.borrow_mut().on_event(event),
                Action::Continue => {}
                Action::Done => break,
            }
        }
    }
}

impl Default for Lifecycle {
    fn default() -> Self {
        Lifecycle::new()
    }
}

impl LifecycleOwner for Lifecycle {
    fn lifecycle(&self) -> &Lifecycle {
        self
    }
}

/// A concrete [`LifecycleOwner`] that owns its registry and exposes the
/// individual lifecycle callbacks as methods.
#[derive(Clone, Debug, Default)]
pub struct LifecycleHost {
    lifecycle: Lifecycle,
}

impl LifecycleHost {
    pub fn new() -> Self {
        LifecycleHost {
            lifecycle: Lifecycle::new(),
        }
    }

    pub fn lifecycle(&self) -> &Lifecycle {
        &self.lifecycle
    }

    pub fn state(&self) -> State {
        self.lifecycle.state()
    }

    pub fn is_active(&self) -> bool {
        self.lifecycle.is_active()
    }

    pub fn set_state(&self, target: State) -> Result<(), LifecycleError> {
        self.lifecycle.set_state(target)
    }

    pub fn handle_event(&self, event: Event) -> Result<(), LifecycleError> {
        self.lifecycle.handle_event(event)
    }

    pub fn create(&self) -> Result<(), LifecycleError> {
        self.lifecycle.handle_event(Event::OnCreate)
    }

    pub fn start(&self) -> Result<(), LifecycleError> {
        self.lifecycle.handle_event(Event::OnStart)
    }

    pub fn resume(&self) -> Result<(), LifecycleError> {
        self.lifecycle.handle_event(Event::OnResume)
    }

    pub fn pause(&self) -> Result<(), LifecycleError> {
        self.lifecycle.handle_event(Event::OnPause)
    }

    pub fn stop(&self) -> Result<(), LifecycleError> {
        self.lifecycle.handle_event(Event::OnStop)
    }

    pub fn destroy(&self) -> Result<(), LifecycleError> {
        self.lifecycle.handle_event(Event::OnDestroy)
    }

    pub fn add_observer<O: LifecycleObserver + 'static>(&self, observer: O) -> ObserverId {
        self.lifecycle.add_observer(observer)
    }

    pub fn add_event_observer(&self, callback: impl FnMut(Event) + 'static) -> ObserverId {
        self.lifecycle.add_event_observer(callback)
    }

    pub fn remove_observer(&self, id: ObserverId) -> bool {
        self.lifecycle.remove_observer(id)
    }
}

impl LifecycleOwner for LifecycleHost {
    fn lifecycle(&self) -> &Lifecycle {
        &self.lifecycle
    }
}

// ---------------------------------------------------------------------------
// LiveData
// ---------------------------------------------------------------------------

/// Handle identifying a [`LiveData`] observer for
/// [`LiveData::remove_observer`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LiveDataObserverId(usize);

type LiveCallback<T> = Rc<dyn Fn(&T)>;

struct LiveObserver<T> {
    id: LiveDataObserverId,
    callback: LiveCallback<T>,
    lifecycle: Option<Lifecycle>,
    lifecycle_observer: Option<ObserverId>,
    last_version: Option<u64>,
    active: bool,
    forever: bool,
}

struct LiveDataInner<T> {
    value: Option<T>,
    version: u64,
    observers: Vec<LiveObserver<T>>,
    next_id: usize,
    pending: Option<T>,
    notifying: bool,
}

impl<T: Clone + 'static> LiveDataInner<T> {
    fn collect_deliveries(&mut self) -> Vec<(LiveCallback<T>, T)> {
        let version = self.version;
        let Some(value) = self.value.clone() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for entry in self.observers.iter_mut() {
            if (entry.active || entry.forever) && entry.last_version != Some(version) {
                entry.last_version = Some(version);
                out.push((entry.callback.clone(), value.clone()));
            }
        }
        out
    }
}

/// A LiveData-style observable value.
///
/// `LiveData<T>` is a cheap cloneable handle: clones share the value and
/// observers, and callbacks may call back into the handle (`set_value`,
/// `post_value`, `remove_observer`, ...) without a `RefCell` borrow panic.
pub struct LiveData<T> {
    inner: Rc<RefCell<LiveDataInner<T>>>,
}

impl<T> Clone for LiveData<T> {
    fn clone(&self) -> Self {
        LiveData {
            inner: self.inner.clone(),
        }
    }
}

impl<T> fmt::Debug for LiveData<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let inner = self.inner.borrow();
        f.debug_struct("LiveData")
            .field("version", &inner.version)
            .field("has_value", &inner.value.is_some())
            .field("observers", &inner.observers.len())
            .finish()
    }
}

struct LiveDataBinding<T> {
    inner: Weak<RefCell<LiveDataInner<T>>>,
    id: LiveDataObserverId,
}

impl<T: Clone + 'static> LifecycleObserver for LiveDataBinding<T> {
    fn on_event(&mut self, event: Event) {
        if let Some(inner) = self.inner.upgrade() {
            live_data_on_lifecycle_event(&inner, self.id, event);
        }
    }
}

impl<T: Clone + 'static> LiveData<T> {
    /// Create a LiveData holding `initial`.
    pub fn new(initial: T) -> Self {
        LiveData {
            inner: Rc::new(RefCell::new(LiveDataInner {
                value: Some(initial),
                version: 0,
                observers: Vec::new(),
                next_id: 0,
                pending: None,
                notifying: false,
            })),
        }
    }

    /// Create an uninitialized LiveData (`get_value` returns `None` until the
    /// first `set_value`/`post_value`).
    pub fn empty() -> Self {
        LiveData {
            inner: Rc::new(RefCell::new(LiveDataInner {
                value: None,
                version: 0,
                observers: Vec::new(),
                next_id: 0,
                pending: None,
                notifying: false,
            })),
        }
    }

    pub fn get_value(&self) -> Option<T> {
        self.inner.borrow().value.clone()
    }

    pub fn is_initialized(&self) -> bool {
        self.inner.borrow().value.is_some()
    }

    /// Version counter incremented on every value change.
    pub fn version(&self) -> u64 {
        self.inner.borrow().version
    }

    pub fn observer_count(&self) -> usize {
        self.inner.borrow().observers.len()
    }

    /// `true` if at least one observer is currently active.
    pub fn has_active_observers(&self) -> bool {
        self.inner
            .borrow()
            .observers
            .iter()
            .any(|entry| entry.active || entry.forever)
    }

    pub fn active_observer_count(&self) -> usize {
        self.inner
            .borrow()
            .observers
            .iter()
            .filter(|entry| entry.active || entry.forever)
            .count()
    }

    pub fn has_observers(&self) -> bool {
        !self.inner.borrow().observers.is_empty()
    }

    /// Observe this LiveData for the lifetime of `owner`.
    ///
    /// The observer is active only while `owner` is `STARTED` or `RESUMED`.
    /// When it becomes active it receives the current value if that version
    /// has not been delivered yet; a value set while it is inactive is
    /// delivered on the next activation. `owner` reaching `DESTROYED` removes
    /// the observer automatically.
    pub fn observe<O: LifecycleOwner + ?Sized>(
        &self,
        owner: &O,
        callback: impl Fn(&T) + 'static,
    ) -> LiveDataObserverId {
        let lifecycle = owner.lifecycle().clone();
        let id = {
            let mut data = self.inner.borrow_mut();
            let id = LiveDataObserverId(data.next_id);
            data.next_id += 1;
            data.observers.push(LiveObserver {
                id,
                callback: Rc::new(callback),
                lifecycle: Some(lifecycle.clone()),
                lifecycle_observer: None,
                last_version: None,
                active: false,
                forever: false,
            });
            id
        };
        let lifecycle_observer = lifecycle.add_observer(LiveDataBinding {
            inner: Rc::downgrade(&self.inner),
            id,
        });
        let stored = {
            let mut data = self.inner.borrow_mut();
            match data.observers.iter_mut().find(|entry| entry.id == id) {
                Some(entry) => {
                    entry.lifecycle_observer = Some(lifecycle_observer);
                    true
                }
                None => false,
            }
        };
        if !stored {
            // The observer removed itself during the synchronous catch-up.
            lifecycle.remove_observer(lifecycle_observer);
        }
        id
    }

    /// Observe this LiveData unconditionally, without a lifecycle. The
    /// current value (if any) is delivered immediately. Remove the observer
    /// with [`LiveData::remove_observer`].
    pub fn observe_forever(&self, callback: impl Fn(&T) + 'static) -> LiveDataObserverId {
        let (id, deliveries, already_notifying) = {
            let mut data = self.inner.borrow_mut();
            let id = LiveDataObserverId(data.next_id);
            data.next_id += 1;
            let version = data.version;
            let value = data.value.clone();
            let callback: LiveCallback<T> = Rc::new(callback);
            let mut deliveries = Vec::new();
            let mut last_version = None;
            if let Some(value) = value {
                last_version = Some(version);
                deliveries.push((callback.clone(), value));
            }
            data.observers.push(LiveObserver {
                id,
                callback,
                lifecycle: None,
                lifecycle_observer: None,
                last_version,
                active: true,
                forever: true,
            });
            let already_notifying = data.notifying;
            if !already_notifying && !deliveries.is_empty() {
                data.notifying = true;
            }
            (id, deliveries, already_notifying)
        };
        if !deliveries.is_empty() {
            if already_notifying {
                for (callback, value) in deliveries {
                    callback(&value);
                }
            } else {
                run_deliveries(&self.inner, deliveries);
            }
        }
        id
    }

    /// Set a new value and synchronously notify active observers. Returns the
    /// previous value. When called from inside a notification callback the
    /// value is queued and delivered after the current notification round
    /// (the last queued value wins), so callbacks cannot observe events out
    /// of order.
    pub fn set_value(&self, value: T) -> Option<T> {
        let (old, deliveries) = {
            let mut data = self.inner.borrow_mut();
            if data.notifying {
                let old = data.value.clone();
                data.pending = Some(value);
                return old;
            }
            let old = data.value.replace(value);
            data.version += 1;
            let deliveries = data.collect_deliveries();
            data.notifying = true;
            (old, deliveries)
        };
        run_deliveries(&self.inner, deliveries);
        old
    }

    /// Set a new value; when called while a notification is in progress the
    /// value is queued (coalescing to the last posted value) and delivered
    /// once the current notification round finishes. Otherwise it behaves
    /// like `set_value`.
    pub fn post_value(&self, value: T) {
        let deliveries = {
            let mut data = self.inner.borrow_mut();
            if data.notifying {
                data.pending = Some(value);
                return;
            }
            data.value = Some(value);
            data.version += 1;
            let deliveries = data.collect_deliveries();
            data.notifying = true;
            deliveries
        };
        run_deliveries(&self.inner, deliveries);
    }

    /// Remove one observer. Returns `false` if it was already gone.
    pub fn remove_observer(&self, id: LiveDataObserverId) -> bool {
        let removed = {
            let mut data = self.inner.borrow_mut();
            match data.observers.iter().position(|entry| entry.id == id) {
                Some(pos) => Some(data.observers.remove(pos)),
                None => None,
            }
        };
        match removed {
            Some(entry) => {
                if let (Some(lifecycle), Some(observer_id)) =
                    (entry.lifecycle, entry.lifecycle_observer)
                {
                    lifecycle.remove_observer(observer_id);
                }
                true
            }
            None => false,
        }
    }

    /// Remove every observer bound to `owner`'s lifecycle. Returns the count
    /// removed.
    pub fn remove_observers<O: LifecycleOwner + ?Sized>(&self, owner: &O) -> usize {
        let target = owner.lifecycle();
        let removed = {
            let mut data = self.inner.borrow_mut();
            let mut removed = Vec::new();
            let mut i = 0;
            while i < data.observers.len() {
                let matches = data.observers[i]
                    .lifecycle
                    .as_ref()
                    .map(|lifecycle| lifecycle.same_instance(target))
                    .unwrap_or(false);
                if matches {
                    removed.push(data.observers.remove(i));
                } else {
                    i += 1;
                }
            }
            removed
        };
        let count = removed.len();
        for entry in removed {
            if let (Some(lifecycle), Some(observer_id)) = (entry.lifecycle, entry.lifecycle_observer)
            {
                lifecycle.remove_observer(observer_id);
            }
        }
        count
    }
}

fn live_data_on_lifecycle_event<T: Clone + 'static>(
    inner: &Rc<RefCell<LiveDataInner<T>>>,
    id: LiveDataObserverId,
    event: Event,
) {
    let mut deliveries = Vec::new();
    let mut cleanup = None;
    let mut start_notifying = false;
    {
        let mut data = inner.borrow_mut();
        let Some(pos) = data.observers.iter().position(|entry| entry.id == id) else {
            return;
        };
        match event {
            Event::OnStart | Event::OnResume => {
                let version = data.version;
                let value = data.value.clone();
                let entry = &mut data.observers[pos];
                entry.active = true;
                if let Some(value) = value {
                    if entry.last_version != Some(version) {
                        entry.last_version = Some(version);
                        deliveries.push((entry.callback.clone(), value));
                    }
                }
            }
            Event::OnPause | Event::OnStop => {
                data.observers[pos].active = false;
            }
            Event::OnDestroy => {
                let entry = data.observers.remove(pos);
                if let (Some(lifecycle), Some(observer_id)) =
                    (entry.lifecycle, entry.lifecycle_observer)
                {
                    cleanup = Some((lifecycle, observer_id));
                }
            }
            Event::OnCreate => {}
        }
        if !deliveries.is_empty() && !data.notifying {
            data.notifying = true;
            start_notifying = true;
        }
    }
    if let Some((lifecycle, observer_id)) = cleanup {
        lifecycle.remove_observer(observer_id);
    }
    if !deliveries.is_empty() {
        if start_notifying {
            run_deliveries(inner, deliveries);
        } else {
            for (callback, value) in deliveries {
                callback(&value);
            }
        }
    }
}

/// Deliver callbacks, then drain any values queued by re-entrant
/// `set_value`/`post_value` calls, and finally clear the notifying flag.
fn run_deliveries<T: Clone + 'static>(
    inner: &Rc<RefCell<LiveDataInner<T>>>,
    mut deliveries: Vec<(LiveCallback<T>, T)>,
) {
    loop {
        for (callback, value) in deliveries.drain(..) {
            callback(&value);
        }
        let next = {
            let mut data = inner.borrow_mut();
            match data.pending.take() {
                Some(value) => {
                    data.value = Some(value);
                    data.version += 1;
                    Some(data.collect_deliveries())
                }
                None => {
                    data.notifying = false;
                    None
                }
            }
        };
        match next {
            Some(more) => deliveries = more,
            None => break,
        }
    }
}

// ---------------------------------------------------------------------------
// ViewModelStore
// ---------------------------------------------------------------------------

/// A retained model stored in a [`ViewModelStore`]. `on_cleared` runs when
/// the store is cleared (or a model is removed), never on a configuration
/// change.
pub trait ViewModel: Any {
    fn on_cleared(&mut self) {}
}

/// Key of a [`ViewModel`]: its class name plus an optional saved-state key.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ViewModelKey {
    class: String,
    saved_state: Option<String>,
}

impl ViewModelKey {
    pub fn new(class: impl Into<String>) -> Self {
        ViewModelKey {
            class: class.into(),
            saved_state: None,
        }
    }

    /// Derive the class portion from a Rust type.
    pub fn of<T: ?Sized>() -> Self {
        ViewModelKey::new(std::any::type_name::<T>())
    }

    pub fn with_saved_state(mut self, saved_state: impl Into<String>) -> Self {
        self.saved_state = Some(saved_state.into());
        self
    }

    pub fn class_name(&self) -> &str {
        &self.class
    }

    pub fn saved_state(&self) -> Option<&str> {
        self.saved_state.as_deref()
    }
}

/// Owns boxed [`ViewModel`]s keyed by [`ViewModelKey`]. Models are retained
/// across configuration changes until [`ViewModelStore::clear`].
#[derive(Default)]
pub struct ViewModelStore {
    models: HashMap<ViewModelKey, Box<dyn ViewModel>>,
}

impl fmt::Debug for ViewModelStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ViewModelStore")
            .field("len", &self.models.len())
            .finish()
    }
}

impl ViewModelStore {
    pub fn new() -> Self {
        ViewModelStore::default()
    }

    pub fn len(&self) -> usize {
        self.models.len()
    }

    pub fn is_empty(&self) -> bool {
        self.models.is_empty()
    }

    pub fn contains(&self, key: &ViewModelKey) -> bool {
        self.models.contains_key(key)
    }

    /// Look up a model by key, returning `None` if it is absent or stored
    /// under a different Rust type.
    pub fn get<T: ViewModel>(&self, key: &ViewModelKey) -> Option<&T> {
        let model: &dyn ViewModel = self.models.get(key)?.as_ref();
        let any: &dyn Any = model;
        any.downcast_ref::<T>()
    }

    pub fn get_mut<T: ViewModel>(&mut self, key: &ViewModelKey) -> Option<&mut T> {
        let model: &mut dyn ViewModel = self.models.get_mut(key)?.as_mut();
        let any: &mut dyn Any = model;
        any.downcast_mut::<T>()
    }

    /// Return the model stored under `key`, creating it with `create` when
    /// absent. A key holding a different Rust type panics, because the key
    /// already names the class.
    pub fn get_or_create<T, F>(&mut self, key: ViewModelKey, create: F) -> &mut T
    where
        T: ViewModel,
        F: FnOnce() -> T,
    {
        if !self.models.contains_key(&key) {
            self.models.insert(key.clone(), Box::new(create()));
        }
        self.get_mut::<T>(&key)
            .expect("ViewModelStore key holds a different ViewModel type")
    }

    /// Remove and clear one model. Returns `true` if it was present.
    pub fn remove(&mut self, key: &ViewModelKey) -> bool {
        match self.models.remove(key) {
            Some(mut model) => {
                model.on_cleared();
                true
            }
            None => false,
        }
    }

    /// Drop every model, invoking `on_cleared` on each one.
    pub fn clear(&mut self) {
        let models: Vec<Box<dyn ViewModel>> = self.models.drain().map(|(_, model)| model).collect();
        for mut model in models {
            model.on_cleared();
        }
    }
}

/// A lifecycle owner that carries a [`ViewModelStore`] across configuration
/// changes.
///
/// `on_configuration_changed` destroys the current lifecycle without clearing
/// the store and returns a fresh host sharing it, so the recreated owner gets
/// the same [`ViewModel`] instances. `destroy` on a normal finish clears the
/// store and calls `on_cleared` on each model.
pub struct ViewModelHost {
    lifecycle: Lifecycle,
    store: Rc<RefCell<ViewModelStore>>,
    retain_store_on_destroy: bool,
    store_cleared: bool,
}

impl ViewModelHost {
    pub fn new() -> Self {
        ViewModelHost::with_store(Rc::new(RefCell::new(ViewModelStore::new())))
    }

    /// Build a host sharing an existing store.
    pub fn with_store(store: Rc<RefCell<ViewModelStore>>) -> Self {
        ViewModelHost {
            lifecycle: Lifecycle::new(),
            store,
            retain_store_on_destroy: false,
            store_cleared: false,
        }
    }

    pub fn lifecycle(&self) -> &Lifecycle {
        &self.lifecycle
    }

    pub fn state(&self) -> State {
        self.lifecycle.state()
    }

    pub fn store(&self) -> Rc<RefCell<ViewModelStore>> {
        self.store.clone()
    }

    pub fn is_store_cleared(&self) -> bool {
        self.store_cleared
    }

    pub fn set_state(&self, state: State) -> Result<(), LifecycleError> {
        self.lifecycle.set_state(state)
    }

    pub fn handle_event(&self, event: Event) -> Result<(), LifecycleError> {
        self.lifecycle.handle_event(event)
    }

    pub fn create(&self) -> Result<(), LifecycleError> {
        self.lifecycle.handle_event(Event::OnCreate)
    }

    pub fn start(&self) -> Result<(), LifecycleError> {
        self.lifecycle.handle_event(Event::OnStart)
    }

    pub fn resume(&self) -> Result<(), LifecycleError> {
        self.lifecycle.handle_event(Event::OnResume)
    }

    pub fn pause(&self) -> Result<(), LifecycleError> {
        self.lifecycle.handle_event(Event::OnPause)
    }

    pub fn stop(&self) -> Result<(), LifecycleError> {
        self.lifecycle.handle_event(Event::OnStop)
    }

    pub fn add_observer<O: LifecycleObserver + 'static>(&self, observer: O) -> ObserverId {
        self.lifecycle.add_observer(observer)
    }

    pub fn add_event_observer(&self, callback: impl FnMut(Event) + 'static) -> ObserverId {
        self.lifecycle.add_event_observer(callback)
    }

    pub fn remove_observer(&self, id: ObserverId) -> bool {
        self.lifecycle.remove_observer(id)
    }

    fn key_for<T: ?Sized>(saved_state_key: Option<&str>) -> ViewModelKey {
        match saved_state_key {
            Some(saved) => ViewModelKey::of::<T>().with_saved_state(saved),
            None => ViewModelKey::of::<T>(),
        }
    }

    /// Return the model for `T` + `saved_state_key`, creating it on first
    /// use. The key is the Rust type name (`ViewModelKey::of::<T>()`) plus the
    /// optional saved-state key, so the same class with different saved-state
    /// keys yields distinct models.
    pub fn get_or_create<T, F>(&self, saved_state_key: Option<&str>, create: F) -> RefMut<'_, T>
    where
        T: ViewModel,
        F: FnOnce() -> T,
    {
        let key = Self::key_for::<T>(saved_state_key);
        RefMut::map(self.store.borrow_mut(), move |store| {
            store.get_or_create(key, create)
        })
    }

    pub fn get<T: ViewModel>(&self, saved_state_key: Option<&str>) -> Option<Ref<'_, T>> {
        let key = Self::key_for::<T>(saved_state_key);
        Ref::filter_map(self.store.borrow(), |store| store.get::<T>(&key)).ok()
    }

    pub fn get_mut<T: ViewModel>(&self, saved_state_key: Option<&str>) -> Option<RefMut<'_, T>> {
        let key = Self::key_for::<T>(saved_state_key);
        RefMut::filter_map(self.store.borrow_mut(), |store| {
            store.get_mut::<T>(&key)
        })
        .ok()
    }

    /// Simulate a configuration change: destroy this owner's lifecycle
    /// without clearing the store, and return a fresh host (new lifecycle)
    /// that shares the same store.
    pub fn on_configuration_changed(&mut self) -> ViewModelHost {
        self.retain_store_on_destroy = true;
        let _ = self.lifecycle.set_state(State::Destroyed);
        ViewModelHost::with_store(self.store.clone())
    }

    /// Destroy this owner. On a real finish (not after a configuration
    /// change) the store is cleared and every model's `on_cleared` runs.
    /// Returns `true` when this call cleared the store.
    pub fn destroy(&mut self) -> bool {
        let _ = self.lifecycle.set_state(State::Destroyed);
        if !self.retain_store_on_destroy && !self.store_cleared {
            self.store.borrow_mut().clear();
            self.store_cleared = true;
            true
        } else {
            false
        }
    }
}

impl Default for ViewModelHost {
    fn default() -> Self {
        ViewModelHost::new()
    }
}

impl LifecycleOwner for ViewModelHost {
    fn lifecycle(&self) -> &Lifecycle {
        &self.lifecycle
    }
}
