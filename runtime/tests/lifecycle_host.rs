// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests for the host lifecycle registry, LiveData and ViewModelStore.

use minidex_runtime::lifecycle_host::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

type EventLog = Rc<RefCell<Vec<Event>>>;
type ValueLog = Rc<RefCell<Vec<i32>>>;

struct Recorder {
    log: EventLog,
}

impl Recorder {
    fn new(log: &EventLog) -> Self {
        Recorder { log: log.clone() }
    }
}

impl LifecycleObserver for Recorder {
    fn on_event(&mut self, event: Event) {
        self.log.borrow_mut().push(event);
    }
}

fn owner_lifecycle(owner: &impl LifecycleOwner) -> &Lifecycle {
    owner.lifecycle()
}

// ---------------------------------------------------------------------------
// Lifecycle registry
// ---------------------------------------------------------------------------

#[test]
fn state_ordering_and_event_targets() {
    assert!(State::Resumed.is_at_least(State::Started));
    assert!(State::Started.is_at_least(State::Created));
    assert!(State::Created.is_at_least(State::Initialized));
    assert!(!State::Initialized.is_at_least(State::Created));
    assert!(!State::Started.is_at_least(State::Resumed));
    assert!(State::Destroyed.is_at_least(State::Resumed));
    assert!(!State::Resumed.is_at_least(State::Destroyed));

    assert_eq!(Event::OnCreate.target_state(), State::Created);
    assert_eq!(Event::OnStart.target_state(), State::Started);
    assert_eq!(Event::OnResume.target_state(), State::Resumed);
    assert_eq!(Event::OnPause.target_state(), State::Started);
    assert_eq!(Event::OnStop.target_state(), State::Created);
    assert_eq!(Event::OnDestroy.target_state(), State::Destroyed);
    assert!(Event::OnCreate.is_upward());
    assert!(Event::OnStart.is_upward());
    assert!(Event::OnResume.is_upward());
    assert!(!Event::OnPause.is_upward());
    assert!(!Event::OnStop.is_upward());
    assert!(!Event::OnDestroy.is_upward());
}

#[test]
fn upward_transitions_are_ordered_and_idempotent() {
    let host = LifecycleHost::new();
    assert_eq!(host.state(), State::Initialized);
    assert!(!host.is_active());
    let log: EventLog = Rc::default();
    host.add_observer(Recorder::new(&log));

    host.create().unwrap();
    assert_eq!(host.state(), State::Created);
    host.start().unwrap();
    host.resume().unwrap();
    assert_eq!(host.state(), State::Resumed);
    assert!(host.is_active());

    // Repeating any upward event is a no-op.
    host.resume().unwrap();
    host.start().unwrap();
    host.create().unwrap();
    host.handle_event(Event::OnStart).unwrap();
    host.set_state(State::Resumed).unwrap();
    assert_eq!(host.state(), State::Resumed);
    assert_eq!(
        *log.borrow(),
        vec![Event::OnCreate, Event::OnStart, Event::OnResume]
    );

    // Jumping straight to RESUMED dispatches every intermediate event.
    let jump = LifecycleHost::new();
    let jump_log: EventLog = Rc::default();
    jump.add_observer(Recorder::new(&jump_log));
    jump.set_state(State::Resumed).unwrap();
    assert_eq!(
        *jump_log.borrow(),
        vec![Event::OnCreate, Event::OnStart, Event::OnResume]
    );
}

#[test]
fn downward_transitions_are_ordered_and_idempotent() {
    let host = LifecycleHost::new();
    let log: EventLog = Rc::default();
    host.add_observer(Recorder::new(&log));
    host.set_state(State::Resumed).unwrap();

    host.pause().unwrap();
    assert_eq!(host.state(), State::Started);
    assert!(host.is_active());
    host.pause().unwrap();
    host.start().unwrap();
    assert_eq!(host.state(), State::Started);
    assert_eq!(
        *log.borrow(),
        vec![
            Event::OnCreate,
            Event::OnStart,
            Event::OnResume,
            Event::OnPause
        ]
    );

    host.stop().unwrap();
    assert_eq!(host.state(), State::Created);
    assert!(!host.is_active());
    host.stop().unwrap();
    host.pause().unwrap();
    assert_eq!(host.state(), State::Created);

    // OnStop from RESUMED pauses and stops in order.
    host.set_state(State::Resumed).unwrap();
    host.handle_event(Event::OnStop).unwrap();
    assert_eq!(host.state(), State::Created);

    // Notifications resume at STARTED without re-running ON_CREATE.
    host.set_state(State::Started).unwrap();
    assert_eq!(host.state(), State::Started);
    let tail = log.borrow().clone();
    assert_eq!(
        &tail[tail.len() - 5..],
        &[
            Event::OnStart,
            Event::OnResume,
            Event::OnPause,
            Event::OnStop,
            Event::OnStart
        ]
    );
}

#[test]
fn destroying_dispatches_pause_stop_destroy_and_is_terminal() {
    let host = LifecycleHost::new();
    let log: EventLog = Rc::default();
    host.add_observer(Recorder::new(&log));
    host.set_state(State::Resumed).unwrap();
    log.borrow_mut().clear();

    host.destroy().unwrap();
    assert_eq!(host.state(), State::Destroyed);
    assert_eq!(
        *log.borrow(),
        vec![Event::OnPause, Event::OnStop, Event::OnDestroy]
    );

    // Destroyed is terminal: only DESTROYED is accepted afterwards.
    assert_eq!(
        host.set_state(State::Resumed),
        Err(LifecycleError::AlreadyDestroyed)
    );
    assert_eq!(
        host.set_state(State::Created),
        Err(LifecycleError::AlreadyDestroyed)
    );
    assert_eq!(
        host.handle_event(Event::OnCreate),
        Err(LifecycleError::AlreadyDestroyed)
    );
    assert_eq!(
        host.handle_event(Event::OnPause),
        Err(LifecycleError::AlreadyDestroyed)
    );
    host.handle_event(Event::OnDestroy).unwrap();
    host.set_state(State::Destroyed).unwrap();
    assert_eq!(host.state(), State::Destroyed);
    assert_eq!(log.borrow().len(), 3);

    // Destroyed straight from INITIALIZED gets only ON_DESTROY.
    let fresh = LifecycleHost::new();
    let fresh_log: EventLog = Rc::default();
    fresh.add_observer(Recorder::new(&fresh_log));
    fresh.set_state(State::Destroyed).unwrap();
    assert_eq!(*fresh_log.borrow(), vec![Event::OnDestroy]);
}

#[test]
fn handle_event_cascades_and_ignores_already_applied_events() {
    let host = LifecycleHost::new();
    let log: EventLog = Rc::default();
    host.add_observer(Recorder::new(&log));

    // Downward events before the lifecycle got there are no-ops.
    host.handle_event(Event::OnPause).unwrap();
    host.handle_event(Event::OnStop).unwrap();
    assert_eq!(host.state(), State::Initialized);
    assert!(log.borrow().is_empty());

    // ON_RESUME from INITIALIZED cascades.
    host.handle_event(Event::OnResume).unwrap();
    assert_eq!(host.state(), State::Resumed);
    assert_eq!(
        *log.borrow(),
        vec![Event::OnCreate, Event::OnStart, Event::OnResume]
    );

    host.handle_event(Event::OnPause).unwrap();
    assert_eq!(host.state(), State::Started);
    host.handle_event(Event::OnCreate).unwrap();
    assert_eq!(host.state(), State::Started);
    host.handle_event(Event::OnResume).unwrap();
    assert_eq!(host.state(), State::Resumed);
    host.handle_event(Event::OnStop).unwrap();
    assert_eq!(host.state(), State::Created);
    host.handle_event(Event::OnDestroy).unwrap();
    assert_eq!(host.state(), State::Destroyed);
    assert_eq!(
        host.handle_event(Event::OnStart),
        Err(LifecycleError::AlreadyDestroyed)
    );
    assert_eq!(host.handle_event(Event::OnDestroy), Ok(()));
}

#[test]
fn invalid_targets_are_rejected() {
    let host = LifecycleHost::new();
    host.set_state(State::Started).unwrap();
    assert_eq!(
        host.set_state(State::Initialized),
        Err(LifecycleError::InvalidTarget(State::Initialized))
    );
    assert_eq!(host.state(), State::Started);
}

#[test]
fn late_observers_catch_up_and_destroyed_lifecycles_notify_nobody() {
    let host = LifecycleHost::new();
    host.set_state(State::Resumed).unwrap();
    let log: EventLog = Rc::default();
    let id = host.add_observer(Recorder::new(&log));
    assert_eq!(
        *log.borrow(),
        vec![Event::OnCreate, Event::OnStart, Event::OnResume]
    );

    // An observer added at STARTED catches up only to STARTED.
    let started = LifecycleHost::new();
    started.create().unwrap();
    started.start().unwrap();
    let started_log: EventLog = Rc::default();
    started.add_observer(Recorder::new(&started_log));
    assert_eq!(
        *started_log.borrow(),
        vec![Event::OnCreate, Event::OnStart]
    );

    // An observer added after DESTROYED is registered but never called.
    host.set_state(State::Destroyed).unwrap();
    let late_log: EventLog = Rc::default();
    host.add_observer(Recorder::new(&late_log));
    assert!(late_log.borrow().is_empty());
    assert_eq!(host.lifecycle().observer_count(), 2);

    assert!(host.remove_observer(id));
    assert!(!host.remove_observer(id));
    assert_eq!(host.lifecycle().observer_count(), 1);
}

#[test]
fn observers_removed_during_dispatch_stop_receiving_events() {
    let host = LifecycleHost::new();
    let log_a: EventLog = Rc::default();
    let log_b: EventLog = Rc::default();

    let target_b = Rc::new(RefCell::new(None::<ObserverId>));
    let host_cb = host.clone();
    let log_a_cb = log_a.clone();
    let target_b_cb = target_b.clone();
    host.add_event_observer(move |event| {
        log_a_cb.borrow_mut().push(event);
        if event == Event::OnStart {
            if let Some(id) = target_b_cb.borrow_mut().take() {
                host_cb.remove_observer(id);
            }
        }
    });
    let id_b = host.add_observer(Recorder::new(&log_b));
    *target_b.borrow_mut() = Some(id_b);

    host.set_state(State::Resumed).unwrap();
    host.set_state(State::Destroyed).unwrap();

    // B was removed while ON_START was being dispatched to A.
    assert_eq!(*log_b.borrow(), vec![Event::OnCreate]);
    assert_eq!(
        *log_a.borrow(),
        vec![
            Event::OnCreate,
            Event::OnStart,
            Event::OnResume,
            Event::OnPause,
            Event::OnStop,
            Event::OnDestroy
        ]
    );
}

#[test]
fn observer_removing_itself_during_dispatch_is_safe() {
    let host = LifecycleHost::new();
    let log_a: EventLog = Rc::default();
    let log_b: EventLog = Rc::default();
    let self_id: Rc<RefCell<Option<ObserverId>>> = Rc::new(RefCell::new(None));

    let host_cb = host.clone();
    let log_a_cb = log_a.clone();
    let self_id_cb = self_id.clone();
    let id_a = host.add_event_observer(move |event| {
        log_a_cb.borrow_mut().push(event);
        if event == Event::OnStart {
            if let Some(id) = self_id_cb.borrow_mut().take() {
                host_cb.remove_observer(id);
            }
        }
    });
    *self_id.borrow_mut() = Some(id_a);
    host.add_observer(Recorder::new(&log_b));

    host.set_state(State::Resumed).unwrap();
    assert_eq!(
        *log_a.borrow(),
        vec![Event::OnCreate, Event::OnStart]
    );
    assert_eq!(
        *log_b.borrow(),
        vec![Event::OnCreate, Event::OnStart, Event::OnResume]
    );
    assert_eq!(host.lifecycle().observer_count(), 1);
}

#[test]
fn observer_added_during_dispatch_is_synced_to_current_state() {
    let host = LifecycleHost::new();
    let added_log: EventLog = Rc::default();
    let armed = Rc::new(RefCell::new(true));

    let host_cb = host.clone();
    let added_log_cb = added_log.clone();
    let armed_cb = armed.clone();
    host.add_event_observer(move |event| {
        if event == Event::OnStart && *armed_cb.borrow() {
            *armed_cb.borrow_mut() = false;
            host_cb.add_observer(Recorder::new(&added_log_cb));
        }
    });

    host.set_state(State::Resumed).unwrap();
    assert_eq!(
        *added_log.borrow(),
        vec![Event::OnCreate, Event::OnStart, Event::OnResume]
    );
}

#[test]
fn reentrant_transition_is_queued_after_current_event_finishes() {
    let host = LifecycleHost::new();
    let log_a: EventLog = Rc::default();
    let log_b: EventLog = Rc::default();
    let fired = Rc::new(RefCell::new(false));

    let host_cb = host.clone();
    let log_a_cb = log_a.clone();
    let fired_cb = fired.clone();
    host.add_event_observer(move |event| {
        log_a_cb.borrow_mut().push(event);
        if event == Event::OnPause && !*fired_cb.borrow() {
            *fired_cb.borrow_mut() = true;
            host_cb.set_state(State::Resumed).unwrap();
        }
    });
    let log_b_cb = log_b.clone();
    host.add_event_observer(move |event| log_b_cb.borrow_mut().push(event));

    host.set_state(State::Resumed).unwrap();
    log_a.borrow_mut().clear();
    log_b.borrow_mut().clear();

    // Request a downward move; the observer on ON_PAUSE asks to go back up.
    // Both observers finish ON_PAUSE before the queued request is processed.
    host.set_state(State::Created).unwrap();
    assert_eq!(host.state(), State::Resumed);
    assert_eq!(*log_a.borrow(), vec![Event::OnPause, Event::OnResume]);
    assert_eq!(*log_b.borrow(), vec![Event::OnPause, Event::OnResume]);
}

#[test]
fn reentrant_destroy_during_on_start_overrides_remaining_upward_path() {
    let host = LifecycleHost::new();
    let log_a: EventLog = Rc::default();
    let log_b: EventLog = Rc::default();
    let armed = Rc::new(RefCell::new(true));

    let host_cb = host.clone();
    let log_a_cb = log_a.clone();
    let armed_cb = armed.clone();
    host.add_event_observer(move |event| {
        log_a_cb.borrow_mut().push(event);
        if event == Event::OnStart && *armed_cb.borrow() {
            *armed_cb.borrow_mut() = false;
            host_cb.set_state(State::Destroyed).unwrap();
        }
    });
    let log_b_cb = log_b.clone();
    host.add_event_observer(move |event| log_b_cb.borrow_mut().push(event));

    host.set_state(State::Resumed).unwrap();
    assert_eq!(host.state(), State::Destroyed);
    let expected = vec![
        Event::OnCreate,
        Event::OnStart,
        Event::OnStop,
        Event::OnDestroy,
    ];
    assert_eq!(*log_a.borrow(), expected);
    assert_eq!(*log_b.borrow(), expected);
}

#[test]
fn lifecycle_owner_trait_and_named_callbacks() {
    let host = LifecycleHost::new();
    assert!(host.lifecycle().same_instance(owner_lifecycle(&host)));
    assert!(host.lifecycle().same_instance(&host.lifecycle().clone()));
    assert!(!host.lifecycle().same_instance(Lifecycle::new().lifecycle()));

    struct Named {
        log: Rc<RefCell<Vec<&'static str>>>,
    }
    impl LifecycleObserver for Named {
        fn on_create(&mut self) {
            self.log.borrow_mut().push("create");
        }
        fn on_start(&mut self) {
            self.log.borrow_mut().push("start");
        }
        fn on_resume(&mut self) {
            self.log.borrow_mut().push("resume");
        }
        fn on_pause(&mut self) {
            self.log.borrow_mut().push("pause");
        }
        fn on_stop(&mut self) {
            self.log.borrow_mut().push("stop");
        }
        fn on_destroy(&mut self) {
            self.log.borrow_mut().push("destroy");
        }
    }
    let log = Rc::new(RefCell::new(Vec::new()));
    host.add_observer(Named { log: log.clone() });
    host.set_state(State::Resumed).unwrap();
    host.set_state(State::Destroyed).unwrap();
    assert_eq!(
        *log.borrow(),
        vec!["create", "start", "resume", "pause", "stop", "destroy"]
    );
}

// ---------------------------------------------------------------------------
// LiveData
// ---------------------------------------------------------------------------

#[test]
fn livedata_observer_is_active_only_while_started_or_resumed() {
    let host = LifecycleHost::new();
    let live = LiveData::new(1_i32);
    let seen: ValueLog = Rc::default();
    let seen_cb = seen.clone();
    let id = live.observe(&host, move |value| seen_cb.borrow_mut().push(*value));

    assert_eq!(live.observer_count(), 1);
    assert_eq!(live.get_value(), Some(1));
    assert!(!live.has_active_observers());

    live.set_value(2);
    host.create().unwrap();
    assert!(!live.has_active_observers());
    assert!(seen.borrow().is_empty());

    host.start().unwrap();
    assert!(live.has_active_observers());
    assert_eq!(live.active_observer_count(), 1);
    // Only the current value is delivered, not a replay of 1 and 2.
    assert_eq!(*seen.borrow(), vec![2]);

    host.resume().unwrap();
    assert_eq!(*seen.borrow(), vec![2]);

    live.set_value(3);
    assert_eq!(*seen.borrow(), vec![2, 3]);

    host.pause().unwrap();
    assert!(!live.has_active_observers());
    live.set_value(4);
    assert_eq!(*seen.borrow(), vec![2, 3]);
    host.stop().unwrap();
    host.start().unwrap();
    assert_eq!(*seen.borrow(), vec![2, 3, 4]);

    // Destroying the owner removes the observer automatically.
    host.destroy().unwrap();
    assert_eq!(live.observer_count(), 0);
    live.set_value(5);
    assert_eq!(*seen.borrow(), vec![2, 3, 4]);
    assert!(!live.remove_observer(id));
}

#[test]
fn observe_on_resumed_owner_delivers_current_value_once() {
    let host = LifecycleHost::new();
    host.set_state(State::Resumed).unwrap();
    let live = LiveData::new(10_i32);
    let seen: ValueLog = Rc::default();
    let seen_cb = seen.clone();
    let id = live.observe(&host, move |value| seen_cb.borrow_mut().push(*value));
    assert_eq!(*seen.borrow(), vec![10]);
    live.set_value(11);
    assert_eq!(*seen.borrow(), vec![10, 11]);
    host.resume().unwrap();
    assert_eq!(*seen.borrow(), vec![10, 11]);
    assert!(live.remove_observer(id));
    assert!(!live.remove_observer(id));
    live.set_value(12);
    assert_eq!(*seen.borrow(), vec![10, 11]);
    assert_eq!(host.lifecycle().observer_count(), 0);
}

#[test]
fn observe_forever_and_empty_livedata() {
    let live = LiveData::new("a".to_string());
    let seen = Rc::new(RefCell::new(Vec::<String>::new()));
    let seen_cb = seen.clone();
    let id = live.observe_forever(move |value| seen_cb.borrow_mut().push(value.clone()));
    assert_eq!(*seen.borrow(), vec!["a".to_string()]);
    assert!(live.has_active_observers());
    live.set_value("b".to_string());
    assert_eq!(*seen.borrow(), vec!["a".to_string(), "b".to_string()]);
    assert!(live.remove_observer(id));
    assert!(!live.remove_observer(id));
    live.set_value("c".to_string());
    assert_eq!(seen.borrow().len(), 2);

    let empty = LiveData::<i32>::empty();
    assert_eq!(empty.get_value(), None);
    assert!(!empty.is_initialized());
    let seen2: ValueLog = Rc::default();
    let seen2_cb = seen2.clone();
    empty.observe_forever(move |value| seen2_cb.borrow_mut().push(*value));
    assert!(seen2.borrow().is_empty());
    empty.post_value(7);
    assert!(empty.is_initialized());
    assert_eq!(empty.get_value(), Some(7));
    assert_eq!(*seen2.borrow(), vec![7]);

    let old = empty.set_value(8);
    assert_eq!(old, Some(7));
    assert_eq!(*seen2.borrow(), vec![7, 8]);
}

#[test]
fn multiple_observers_and_remove_observers_for_owner() {
    let host_a = LifecycleHost::new();
    let host_b = LifecycleHost::new();
    host_a.set_state(State::Resumed).unwrap();
    host_b.set_state(State::Resumed).unwrap();

    let live = LiveData::new(1_i32);
    let seen_a: ValueLog = Rc::default();
    let seen_b: ValueLog = Rc::default();
    let seen_forever: ValueLog = Rc::default();

    let seen_a_cb = seen_a.clone();
    live.observe(&host_a, move |value| seen_a_cb.borrow_mut().push(*value));
    let seen_a2: ValueLog = Rc::default();
    let seen_a2_cb = seen_a2.clone();
    live.observe(&host_a, move |value| seen_a2_cb.borrow_mut().push(*value));
    let seen_b_cb = seen_b.clone();
    live.observe(&host_b, move |value| seen_b_cb.borrow_mut().push(*value));
    let seen_forever_cb = seen_forever.clone();
    let forever_id = live.observe_forever(move |value| {
        seen_forever_cb.borrow_mut().push(*value)
    });

    assert_eq!(live.observer_count(), 4);
    assert_eq!(live.active_observer_count(), 4);
    assert_eq!(live.get_value(), Some(1));

    live.set_value(2);
    assert_eq!(*seen_a.borrow(), vec![1, 2]);
    assert_eq!(*seen_a2.borrow(), vec![1, 2]);
    assert_eq!(*seen_b.borrow(), vec![1, 2]);
    assert_eq!(*seen_forever.borrow(), vec![1, 2]);

    // Removing host A's observers leaves host B and observe_forever active.
    assert_eq!(live.remove_observers(&host_a), 2);
    assert_eq!(live.remove_observers(&host_a), 0);
    assert_eq!(live.observer_count(), 2);
    live.set_value(3);
    assert_eq!(*seen_a.borrow(), vec![1, 2]);
    assert_eq!(*seen_a2.borrow(), vec![1, 2]);
    assert_eq!(*seen_b.borrow(), vec![1, 2, 3]);
    assert_eq!(*seen_forever.borrow(), vec![1, 2, 3]);

    // A late observer on a started owner receives only the current value.
    let seen_late: ValueLog = Rc::default();
    let seen_late_cb = seen_late.clone();
    live.observe(&host_b, move |value| seen_late_cb.borrow_mut().push(*value));
    assert_eq!(*seen_late.borrow(), vec![3]);

    assert!(live.remove_observer(forever_id));
    host_a.destroy().unwrap();
    host_b.destroy().unwrap();
    assert_eq!(live.observer_count(), 0);
    assert!(!live.has_active_observers());
}

#[test]
fn reentrant_set_value_and_post_value_are_queued_and_coalesced() {
    let live = LiveData::new(0_i32);
    let seen_a: ValueLog = Rc::default();
    let seen_b: ValueLog = Rc::default();

    let live_cb = live.clone();
    let seen_a_cb = seen_a.clone();
    let armed = Rc::new(RefCell::new(true));
    live.observe_forever(move |value| {
        seen_a_cb.borrow_mut().push(*value);
        if *value == 1 && *armed.borrow() {
            *armed.borrow_mut() = false;
            live_cb.set_value(2);
            live_cb.post_value(3);
        }
    });
    let seen_b_cb = seen_b.clone();
    live.observe_forever(move |value| seen_b_cb.borrow_mut().push(*value));

    assert_eq!(*seen_a.borrow(), vec![0]);
    assert_eq!(*seen_b.borrow(), vec![0]);
    seen_a.borrow_mut().clear();
    seen_b.borrow_mut().clear();

    live.set_value(1);
    // Both observers receive 1 before the queued value; 2 was coalesced
    // into the later posted value 3.
    assert_eq!(*seen_a.borrow(), vec![1, 3]);
    assert_eq!(*seen_b.borrow(), vec![1, 3]);
    assert_eq!(live.get_value(), Some(3));
}

#[test]
fn inactive_observers_are_skipped_without_losing_the_latest_value() {
    let host = LifecycleHost::new();
    let live = LiveData::empty();
    let seen: ValueLog = Rc::default();
    let seen_cb = seen.clone();
    live.observe(&host, move |value| seen_cb.borrow_mut().push(*value));
    assert_eq!(live.get_value(), None);

    host.set_state(State::Resumed).unwrap();
    assert!(seen.borrow().is_empty());

    live.set_value(1);
    assert_eq!(*seen.borrow(), vec![1]);

    host.set_state(State::Created).unwrap();
    live.set_value(2);
    live.set_value(3);
    assert_eq!(*seen.borrow(), vec![1]);

    host.set_state(State::Started).unwrap();
    // Only the latest value is delivered when the observer reactivates.
    assert_eq!(*seen.borrow(), vec![1, 3]);
}

// ---------------------------------------------------------------------------
// ViewModelStore
// ---------------------------------------------------------------------------

struct ModelA {
    value: i32,
}

impl ViewModel for ModelA {}

struct ModelB(i32);

impl ViewModel for ModelB {}

struct Clearable {
    flag: Rc<Cell<bool>>,
    value: i32,
}

impl ViewModel for Clearable {
    fn on_cleared(&mut self) {
        self.flag.set(true);
    }
}

struct RetainedModel {
    count: i32,
    cleared: Rc<Cell<bool>>,
}

impl ViewModel for RetainedModel {
    fn on_cleared(&mut self) {
        self.cleared.set(true);
    }
}

struct CounterHolder {
    live: LiveData<i32>,
}

impl ViewModel for CounterHolder {}

#[test]
fn view_model_store_keys_by_class_and_saved_state() {
    let mut store = ViewModelStore::new();
    let key_a = ViewModelKey::of::<ModelA>();
    let key_b = ViewModelKey::of::<ModelB>();
    let key_a_saved = ViewModelKey::of::<ModelA>().with_saved_state("profile");

    assert_ne!(key_a, key_a_saved);
    assert_eq!(key_a.class_name(), key_a_saved.class_name());
    assert_eq!(key_a.class_name(), std::any::type_name::<ModelA>());
    assert_eq!(key_a.saved_state(), None);
    assert_eq!(key_a_saved.saved_state(), Some("profile"));
    assert_eq!(ViewModelKey::new("custom.Class").class_name(), "custom.Class");

    store.get_or_create(key_a.clone(), || ModelA { value: 1 }).value += 1;
    assert_eq!(store.get::<ModelA>(&key_a).unwrap().value, 2);
    assert!(store.get::<ModelA>(&key_a_saved).is_none());

    // A second get_or_create returns the retained instance.
    store.get_or_create(key_a.clone(), || ModelA { value: 100 });
    assert_eq!(store.get::<ModelA>(&key_a).unwrap().value, 2);

    // Same class, different saved-state key: distinct instance.
    store.get_or_create(key_a_saved.clone(), || ModelA { value: 50 });
    assert_eq!(store.get::<ModelA>(&key_a_saved).unwrap().value, 50);

    // Different class: distinct instance.
    store.get_or_create(key_b.clone(), || ModelB(7));
    assert_eq!(store.get::<ModelB>(&key_b).unwrap().0, 7);

    // get_mut can mutate a stored model.
    store.get_mut::<ModelB>(&key_b).unwrap().0 = 9;
    assert_eq!(store.get::<ModelB>(&key_b).unwrap().0, 9);

    assert_eq!(store.len(), 3);
    assert!(!store.is_empty());
    assert!(store.contains(&key_a));
    assert!(store.get::<ModelB>(&key_a).is_none());

    // A key built for one Rust type never resolves as another type.
    assert!(store.get::<ModelA>(&key_b).is_none());
}

#[test]
fn clearing_store_calls_on_cleared_on_every_model() {
    let mut store = ViewModelStore::new();
    let flag_a = Rc::new(Cell::new(false));
    let flag_b = Rc::new(Cell::new(false));
    let key_a = ViewModelKey::of::<Clearable>();
    let key_b = ViewModelKey::of::<Clearable>().with_saved_state("second");

    store.get_or_create(key_a.clone(), || Clearable {
        flag: flag_a.clone(),
        value: 1,
    });
    store.get_or_create(key_b.clone(), || Clearable {
        flag: flag_b.clone(),
        value: 2,
    });
    assert_eq!(store.get::<Clearable>(&key_a).unwrap().value, 1);
    assert_eq!(store.get::<Clearable>(&key_b).unwrap().value, 2);
    store.clear();
    assert!(flag_a.get());
    assert!(flag_b.get());
    assert!(store.is_empty());
    assert_eq!(store.len(), 0);

    let flag_c = Rc::new(Cell::new(false));
    store.get_or_create(key_a.clone(), || Clearable {
        flag: flag_c.clone(),
        value: 3,
    });
    assert!(store.remove(&key_a));
    assert!(flag_c.get());
    assert!(!store.remove(&key_a));
}

#[test]
fn host_get_or_create_separates_saved_state_keys() {
    let host = ViewModelHost::new();
    let cleared = Rc::new(Cell::new(false));
    host.get_or_create::<RetainedModel, _>(Some("a"), || RetainedModel {
        count: 1,
        cleared: cleared.clone(),
    })
    .count = 10;
    host.get_or_create::<RetainedModel, _>(Some("b"), || RetainedModel {
        count: 2,
        cleared: cleared.clone(),
    })
    .count = 20;
    host.get_or_create::<RetainedModel, _>(None, || RetainedModel {
        count: 3,
        cleared: cleared.clone(),
    })
    .count = 30;

    assert_eq!(host.get::<RetainedModel>(Some("a")).unwrap().count, 10);
    assert_eq!(host.get::<RetainedModel>(Some("b")).unwrap().count, 20);
    assert_eq!(host.get::<RetainedModel>(None).unwrap().count, 30);
    assert!(host.get::<RetainedModel>(Some("missing")).is_none());
    host.get_mut::<RetainedModel>(Some("a")).unwrap().count += 1;
    assert_eq!(host.get::<RetainedModel>(Some("a")).unwrap().count, 11);
    assert!(!cleared.get());
    assert_eq!(host.store().borrow().len(), 3);
}

#[test]
fn configuration_change_retains_view_models_until_final_destroy() {
    let mut host = ViewModelHost::new();
    host.create().unwrap();
    host.start().unwrap();
    host.resume().unwrap();
    let cleared = Rc::new(Cell::new(false));
    {
        let mut model = host.get_or_create::<RetainedModel, _>(None, || RetainedModel {
            count: 0,
            cleared: cleared.clone(),
        });
        model.count += 5;
    }
    assert_eq!(host.get::<RetainedModel>(None).unwrap().count, 5);

    // Configuration change: old owner destroyed, store retained.
    let mut recreated = host.on_configuration_changed();
    assert_eq!(host.state(), State::Destroyed);
    assert!(!host.is_store_cleared());
    assert!(!cleared.get());
    assert_eq!(recreated.state(), State::Initialized);
    assert_eq!(recreated.get::<RetainedModel>(None).unwrap().count, 5);
    assert!(recreated.get::<RetainedModel>(Some("other")).is_none());

    recreated.create().unwrap();
    recreated.start().unwrap();
    recreated.resume().unwrap();
    recreated.get_mut::<RetainedModel>(None).unwrap().count += 1;
    assert_eq!(recreated.get::<RetainedModel>(None).unwrap().count, 6);
    assert!(!cleared.get());

    // A real finish clears the shared store and runs on_cleared once.
    assert!(recreated.destroy());
    assert!(cleared.get());
    assert!(recreated.is_store_cleared());
    assert_eq!(recreated.store().borrow().len(), 0);
    assert!(!recreated.destroy());
    assert!(!host.destroy());
}

#[test]
fn retained_livedata_survives_configuration_change() {
    let mut host = ViewModelHost::new();
    host.set_state(State::Resumed).unwrap();
    let live = host
        .get_or_create::<CounterHolder, _>(None, || CounterHolder {
            live: LiveData::new(1),
        })
        .live
        .clone();

    let seen1: ValueLog = Rc::default();
    let seen1_cb = seen1.clone();
    live.observe(&host, move |value| seen1_cb.borrow_mut().push(*value));
    assert_eq!(*seen1.borrow(), vec![1]);
    live.set_value(2);
    assert_eq!(*seen1.borrow(), vec![1, 2]);

    let mut next = host.on_configuration_changed();
    // The old owner was destroyed, so its LiveData observer is removed.
    assert_eq!(live.observer_count(), 0);
    live.set_value(3);
    assert_eq!(*seen1.borrow(), vec![1, 2]);

    next.set_state(State::Resumed).unwrap();
    let retained = next.get::<CounterHolder>(None).unwrap().live.clone();
    assert_eq!(retained.get_value(), Some(3));

    let seen2: ValueLog = Rc::default();
    let seen2_cb = seen2.clone();
    retained.observe(&next, move |value| seen2_cb.borrow_mut().push(*value));
    assert_eq!(*seen2.borrow(), vec![3]);
    retained.set_value(4);
    assert_eq!(*seen2.borrow(), vec![3, 4]);

    assert!(next.destroy());
    assert_eq!(retained.observer_count(), 0);
    retained.set_value(5);
    assert_eq!(*seen2.borrow(), vec![3, 4]);
}
