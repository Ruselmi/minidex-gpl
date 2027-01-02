// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests for the service/broadcast/process lifecycle host
//! (`minidex_runtime::services_lifecycle`). Everything runs on the host's
//! virtual clock and main-looper queue: no VM, no filesystem.

use minidex_runtime::services_lifecycle::*;

const PKG: &str = "com.example.app";
const ACTION_START: &str = "com.example.app.ACTION_START";
const ACTION_BIND: &str = "com.example.app.ACTION_BIND";
const ACTION_PING: &str = "com.example.ACTION_PING";
const ACTION_STICKY: &str = "com.example.ACTION_STICKY";

fn comp(class: &str) -> ComponentName {
    ComponentName::new(PKG, class)
}

fn bind_intent(component: &ComponentName) -> Intent {
    Intent::new(ACTION_BIND).with_component(component.clone())
}

fn foreground_host() -> LifecycleHost {
    let mut host = LifecycleHost::new();
    host.activity_resumed(PKG);
    host.clear_events();
    host
}

fn register(
    host: &mut LifecycleHost,
    action: &str,
    priority: i32,
    behavior: ReceiverBehavior,
) -> u64 {
    let filter = IntentFilter::new(action).with_priority(priority);
    host.register_receiver(PKG, filter, behavior)
        .expect("register receiver")
        .receiver_id
}

// ---------------------------------------------------------------------------
// Service start/stop state machine
// ---------------------------------------------------------------------------

#[test]
fn start_service_runs_on_create_then_on_start_command_after_pump() {
    let mut host = foreground_host();
    let svc = comp(".StartedService");
    let intent = Intent::new(ACTION_START).put_extra("n", ExtraValue::Int(7));

    assert_eq!(host.start_service(&svc, Some(intent.clone())), Ok(svc.clone()));

    // Callbacks are posted to the main looper, not delivered synchronously.
    assert!(host.events().is_empty());
    assert_eq!(host.main_looper_depth(), 2);
    let record = host.service(&svc).expect("service record");
    assert_eq!(record.state, ServiceState::Started);
    assert!(record.started);
    assert!(!record.created, "onCreate is still queued");
    assert_eq!(record.start_id, 1);
    assert_eq!(record.last_start_id, 0);

    assert_eq!(host.pump_main_looper(), 2);
    assert_eq!(host.main_looper_depth(), 0);
    assert_eq!(
        host.events(),
        &[
            Event::ServiceOnCreate {
                component: svc.clone()
            },
            Event::ServiceOnStartCommand {
                component: svc.clone(),
                intent: Some(intent),
                flags: 0,
                start_id: 1,
                result: StartResult::Sticky,
            },
        ]
    );
    let record = host.service(&svc).unwrap();
    assert!(record.created);
    assert_eq!(record.state, ServiceState::Started);
    assert_eq!(record.last_start_id, 1);
    // The service-start timeout was cancelled when onStartCommand ran.
    assert!(host.pending_timers().is_empty());
}

#[test]
fn second_start_reuses_instance_and_gets_a_new_start_id() {
    let mut host = foreground_host();
    let svc = comp(".StartedService");

    host.start_service(&svc, None).unwrap();
    host.start_service(&svc, None).unwrap();
    assert_eq!(host.service(&svc).unwrap().start_id, 2);

    host.pump_main_looper();
    let events = host.events();
    assert_eq!(events.len(), 3, "{events:?}");
    assert!(matches!(events[0], Event::ServiceOnCreate { .. }));
    match (&events[1], &events[2]) {
        (
            Event::ServiceOnStartCommand { start_id: 1, .. },
            Event::ServiceOnStartCommand { start_id: 2, .. },
        ) => {}
        other => panic!("unexpected events: {other:?}"),
    }
    let record = host.service(&svc).unwrap();
    assert_eq!(record.start_id, 2);
    assert_eq!(record.last_start_id, 2);
    assert_eq!(record.state, ServiceState::Started);
}

#[test]
fn stop_service_destroys_and_second_stop_returns_false() {
    let mut host = foreground_host();
    let svc = comp(".StartedService");

    host.start_service(&svc, None).unwrap();
    host.pump_main_looper();
    host.clear_events();

    assert!(host.stop_service(&svc));
    host.pump_main_looper();
    assert_eq!(
        host.events(),
        &[Event::ServiceOnDestroy {
            component: svc.clone()
        }]
    );
    let record = host.service(&svc).unwrap();
    assert_eq!(record.state, ServiceState::Destroyed);
    assert!(!record.started);
    assert!(!record.is_running());

    assert!(!host.stop_service(&svc));
    assert_eq!(host.pump_main_looper(), 0);
    assert_eq!(host.service(&svc).unwrap().state, ServiceState::Destroyed);
}

#[test]
fn start_then_stop_before_pump_delivers_callbacks_then_destroy() {
    let mut host = foreground_host();
    let svc = comp(".StartedService");

    host.start_service(&svc, None).unwrap();
    assert!(host.stop_service(&svc));
    assert_eq!(host.service(&svc).unwrap().state, ServiceState::Created);

    host.pump_main_looper();
    let events = host.events();
    assert_eq!(events.len(), 3, "{events:?}");
    assert!(matches!(events[0], Event::ServiceOnCreate { .. }));
    assert!(matches!(
        events[1],
        Event::ServiceOnStartCommand { start_id: 1, .. }
    ));
    assert_eq!(
        events[2],
        Event::ServiceOnDestroy {
            component: svc.clone()
        }
    );
    assert_eq!(host.service(&svc).unwrap().state, ServiceState::Destroyed);
}

#[test]
fn start_after_pending_stop_keeps_service_alive() {
    let mut host = foreground_host();
    let svc = comp(".StartedService");

    host.start_service(&svc, None).unwrap();
    assert!(host.stop_service(&svc));
    // A new start before the queued destroy runs cancels the destroy.
    host.start_service(&svc, None).unwrap();
    host.pump_main_looper();

    let events = host.events();
    assert_eq!(events.len(), 3, "{events:?}");
    assert!(events.iter().all(|e| !matches!(e, Event::ServiceOnDestroy { .. })));
    assert!(matches!(
        events[2],
        Event::ServiceOnStartCommand { start_id: 2, .. }
    ));
    assert_eq!(host.service(&svc).unwrap().state, ServiceState::Started);
}

#[test]
fn service_start_timeout_raises_anr_only_when_not_delivered() {
    let mut host = foreground_host();
    let svc = comp(".SlowService");

    host.start_service(&svc, None).unwrap();
    assert_eq!(host.pending_timers().len(), 1);
    assert!(host.advance_time(SERVICE_START_TIMEOUT_MS - 1).is_empty());
    let fired = host.advance_time(1);
    assert_eq!(fired.len(), 1);
    let anr = &fired[0];
    assert_eq!(anr.kind, AnrKind::ServiceStartTimeout);
    assert_eq!(anr.target, svc.to_string());
    assert_eq!(anr.process.as_deref(), Some(PKG));
    assert_eq!(anr.deadline_ms, SERVICE_START_TIMEOUT_MS);
    assert_eq!(anr.fired_at_ms, SERVICE_START_TIMEOUT_MS);
    assert!(host.service(&svc).unwrap().anr);
    assert!(host.process(PKG).unwrap().anr);
    assert!(host.events().contains(&Event::Anr(anr.clone())));
    assert_eq!(host.last_anr(), Some(anr));

    // Delivering the pending callbacks afterwards still works.
    host.pump_main_looper();
    assert_eq!(host.service(&svc).unwrap().state, ServiceState::Started);

    // A service whose start command was delivered on time never ANRs.
    let mut host = foreground_host();
    host.start_service(&svc, None).unwrap();
    host.pump_main_looper();
    assert!(host.pending_timers().is_empty());
    assert!(host.advance_time(60_000).is_empty());
}

// ---------------------------------------------------------------------------
// Binding and connection refcounts
// ---------------------------------------------------------------------------

#[test]
fn bind_with_auto_create_calls_on_create_on_bind_then_on_service_connected() {
    let mut host = foreground_host();
    let svc = comp(".BoundService");

    host.bind_service(PKG, 1, bind_intent(&svc), BIND_AUTO_CREATE)
        .unwrap();
    assert!(host.events().is_empty(), "callbacks wait for the main looper");
    let record = host.service(&svc).unwrap();
    assert_eq!(record.state, ServiceState::Bound);
    assert_eq!(record.connection_count(), 1);
    assert_eq!(record.intent_bindings.len(), 1);
    assert!(!record.intent_bindings[0].bound);
    assert!(!host.connection(1).unwrap().connected);

    host.pump_main_looper();
    let events = host.events();
    assert_eq!(events.len(), 3, "{events:?}");
    assert!(matches!(events[0], Event::ServiceOnCreate { .. }));
    let binder = match &events[1] {
        Event::ServiceOnBind {
            component,
            intent,
            binder,
        } => {
            assert_eq!(component, &svc);
            assert_eq!(intent.action.as_deref(), Some(ACTION_BIND));
            binder.expect("binder from onBind")
        }
        other => panic!("expected onBind, got {other:?}"),
    };
    assert_eq!(
        events[2],
        Event::ConnectionOnServiceConnected {
            connection_id: 1,
            component: svc.clone(),
            binder,
        }
    );
    let connection = host.connection(1).unwrap();
    assert!(connection.connected);
    assert!(!connection.null_binding);
    assert_eq!(connection.binder, Some(binder));
    let record = host.service(&svc).unwrap();
    assert!(record.created);
    assert_eq!(record.state, ServiceState::Bound);
    assert!(record.intent_bindings[0].bound);
    assert_eq!(record.intent_bindings[0].binder, Some(binder));
    assert_eq!(record.intent_bindings[0].connections, 1);
}

#[test]
fn two_connections_with_same_intent_share_one_bind_and_refcount_unbind() {
    let mut host = foreground_host();
    let svc = comp(".BoundService");

    host.bind_service(PKG, 1, bind_intent(&svc), BIND_AUTO_CREATE)
        .unwrap();
    host.bind_service(PKG, 2, bind_intent(&svc), BIND_AUTO_CREATE)
        .unwrap();
    assert_eq!(host.service(&svc).unwrap().connection_count(), 2);
    assert_eq!(
        host.service(&svc).unwrap().intent_bindings[0].connections,
        2
    );

    host.pump_main_looper();
    let events = host.events();
    assert_eq!(events.len(), 4, "{events:?}");
    assert!(matches!(events[0], Event::ServiceOnCreate { .. }));
    let binder = match &events[1] {
        Event::ServiceOnBind { binder, .. } => binder.expect("binder"),
        other => panic!("expected single onBind, got {other:?}"),
    };
    assert_eq!(
        events[2],
        Event::ConnectionOnServiceConnected {
            connection_id: 1,
            component: svc.clone(),
            binder,
        }
    );
    assert_eq!(
        events[3],
        Event::ConnectionOnServiceConnected {
            connection_id: 2,
            component: svc.clone(),
            binder,
        }
    );
    host.clear_events();

    // First unbind: refcount drops to one, no onUnbind/onDestroy.
    assert_eq!(host.unbind_service(1), Ok(svc.clone()));
    host.pump_main_looper();
    assert!(host.events().is_empty(), "{:?}", host.events());
    let record = host.service(&svc).unwrap();
    assert_eq!(record.state, ServiceState::Bound);
    assert_eq!(record.connection_count(), 1);
    assert!(host.connection(2).unwrap().connected);
    assert!(record.intent_bindings[0].bound);

    // Last unbind: onUnbind then onDestroy, in that order.
    assert_eq!(host.unbind_service(2), Ok(svc.clone()));
    assert_eq!(host.service(&svc).unwrap().state, ServiceState::Created);
    host.pump_main_looper();
    let events = host.events();
    assert_eq!(events.len(), 2, "{events:?}");
    assert!(matches!(
        &events[0],
        Event::ServiceOnUnbind { component, .. } if component == &svc
    ));
    assert_eq!(
        events[1],
        Event::ServiceOnDestroy {
            component: svc.clone()
        }
    );
    assert_eq!(host.service(&svc).unwrap().state, ServiceState::Destroyed);
    assert_eq!(host.unbind_service(2), Err(BindError::UnknownConnection));
}

#[test]
fn distinct_binding_intents_bind_and_unbind_independently_per_intent() {
    let mut host = foreground_host();
    let svc = comp(".MultiBindService");

    host.start_service(&svc, None).unwrap();
    host.pump_main_looper();
    host.clear_events();

    let intent_a = Intent::new("com.example.A").with_component(svc.clone());
    let intent_b = Intent::new("com.example.B").with_component(svc.clone());
    host.bind_service(PKG, 10, intent_a, 0).unwrap();
    host.bind_service(PKG, 11, intent_b.clone(), 0).unwrap();
    host.pump_main_looper();

    let events = host.events();
    let binders: Vec<Option<BinderHandle>> = events
        .iter()
        .filter_map(|e| match e {
            Event::ServiceOnBind {
                intent, binder, ..
            } => Some((intent.action.clone(), *binder)),
            _ => None,
        })
        .map(|(_, binder)| binder)
        .collect();
    assert_eq!(binders.len(), 2, "one onBind per distinct intent: {events:?}");
    assert_ne!(binders[0], binders[1]);
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e, Event::ConnectionOnServiceConnected { .. }))
            .count(),
        2
    );
    host.clear_events();

    // Unbinding A unbinds only A's intent; the service remains started.
    host.unbind_service(10).unwrap();
    host.pump_main_looper();
    let events = host.events();
    assert_eq!(events.len(), 1, "{events:?}");
    match &events[0] {
        Event::ServiceOnUnbind { intent, .. } => {
            assert_eq!(intent.action.as_deref(), Some("com.example.A"))
        }
        other => panic!("expected onUnbind(A), got {other:?}"),
    }
    let record = host.service(&svc).unwrap();
    assert_eq!(record.state, ServiceState::StartedAndBound);
    assert_eq!(record.intent_bindings.len(), 1);
    assert_eq!(record.intent_bindings[0].connections, 1);
    host.clear_events();

    host.unbind_service(11).unwrap();
    host.pump_main_looper();
    assert_eq!(
        host.events(),
        &[Event::ServiceOnUnbind {
            component: svc.clone(),
            intent: intent_b,
        }]
    );
    assert_eq!(host.service(&svc).unwrap().state, ServiceState::Started);

    // Stopping the started service now destroys it.
    host.clear_events();
    assert!(host.stop_service(&svc));
    host.pump_main_looper();
    assert_eq!(
        host.events(),
        &[Event::ServiceOnDestroy {
            component: svc.clone()
        }]
    );
}

#[test]
fn bind_without_auto_create_requires_a_running_service() {
    let mut host = foreground_host();
    let svc = comp(".BoundService");

    assert_eq!(
        host.bind_service(PKG, 1, bind_intent(&svc), 0),
        Err(BindError::NotRunning)
    );
    assert!(host.service(&svc).is_none());
    assert_eq!(host.main_looper_depth(), 0);
    assert!(host.events().is_empty());

    host.start_service(&svc, None).unwrap();
    host.pump_main_looper();
    host.clear_events();

    host.bind_service(PKG, 1, bind_intent(&svc), 0).unwrap();
    host.pump_main_looper();
    let events = host.events();
    assert_eq!(events.len(), 2, "{events:?}");
    assert!(matches!(events[0], Event::ServiceOnBind { .. }));
    assert!(matches!(
        events[1],
        Event::ConnectionOnServiceConnected {
            connection_id: 1,
            ..
        }
    ));
    assert_eq!(
        host.service(&svc).unwrap().state,
        ServiceState::StartedAndBound
    );
}

#[test]
fn bind_validation_rejects_missing_component_and_duplicate_connection() {
    let mut host = foreground_host();
    let svc = comp(".BoundService");

    assert_eq!(
        host.bind_service(PKG, 1, Intent::new(ACTION_BIND), BIND_AUTO_CREATE),
        Err(BindError::MissingComponent)
    );

    host.bind_service(PKG, 1, bind_intent(&svc), BIND_AUTO_CREATE)
        .unwrap();
    assert_eq!(
        host.bind_service(PKG, 1, bind_intent(&svc), BIND_AUTO_CREATE),
        Err(BindError::DuplicateConnection)
    );
    assert_eq!(host.unbind_service(99), Err(BindError::UnknownConnection));
}

#[test]
fn null_binding_delivers_on_null_binding_but_still_refcounts() {
    let mut host = foreground_host();
    let svc = comp(".NullBinderService");
    host.declare_service(
        &svc,
        ServiceDeclaration {
            bind_returns_null: true,
            ..ServiceDeclaration::default()
        },
    );

    host.bind_service(PKG, 1, bind_intent(&svc), BIND_AUTO_CREATE)
        .unwrap();
    host.pump_main_looper();
    let events = host.events();
    assert_eq!(events.len(), 3, "{events:?}");
    assert!(matches!(events[0], Event::ServiceOnCreate { .. }));
    assert_eq!(
        events[1],
        Event::ServiceOnBind {
            component: svc.clone(),
            intent: bind_intent(&svc),
            binder: None,
        }
    );
    assert_eq!(
        events[2],
        Event::ConnectionOnNullBinding {
            connection_id: 1,
            component: svc.clone(),
        }
    );
    let connection = host.connection(1).unwrap();
    assert!(connection.null_binding);
    assert!(!connection.connected);
    assert_eq!(connection.binder, None);
    let record = host.service(&svc).unwrap();
    assert_eq!(record.state, ServiceState::Bound);
    assert!(record.intent_bindings[0].bound);

    host.unbind_service(1).unwrap();
    host.pump_main_looper();
    assert_eq!(host.service(&svc).unwrap().state, ServiceState::Destroyed);
}

#[test]
fn stop_service_leaves_bound_service_alive_until_last_unbind() {
    let mut host = foreground_host();
    let svc = comp(".BoundService");

    host.start_service(&svc, None).unwrap();
    host.bind_service(PKG, 1, bind_intent(&svc), BIND_AUTO_CREATE)
        .unwrap();
    host.pump_main_looper();
    assert_eq!(
        host.service(&svc).unwrap().state,
        ServiceState::StartedAndBound
    );
    host.clear_events();

    assert!(host.stop_service(&svc));
    host.pump_main_looper();
    assert!(host.events().is_empty(), "{:?}", host.events());
    let record = host.service(&svc).unwrap();
    assert_eq!(record.state, ServiceState::Bound);
    assert!(!record.started);
    assert!(record.is_running());

    assert!(!host.stop_service(&svc), "already stopped as a started service");
    host.unbind_service(1).unwrap();
    host.pump_main_looper();
    let events = host.events();
    assert_eq!(events.len(), 2, "{events:?}");
    assert!(matches!(events[0], Event::ServiceOnUnbind { .. }));
    assert!(matches!(events[1], Event::ServiceOnDestroy { .. }));
    assert_eq!(host.service(&svc).unwrap().state, ServiceState::Destroyed);
}

// ---------------------------------------------------------------------------
// stopSelf / stopSelfResult
// ---------------------------------------------------------------------------

#[test]
fn stop_self_result_only_stops_for_the_latest_start_id() {
    let mut host = foreground_host();
    let svc = comp(".StartedService");

    host.start_service(&svc, None).unwrap();
    host.start_service(&svc, None).unwrap();
    host.pump_main_looper();
    assert_eq!(host.service(&svc).unwrap().last_start_id, 2);

    assert!(!host.stop_self_result(&svc, 1));
    assert!(host.service(&svc).unwrap().started);
    assert!(!host.stop_self_result(&svc, 99));
    assert!(host.stop_self_result(&svc, 2));
    host.pump_main_looper();
    assert_eq!(host.service(&svc).unwrap().state, ServiceState::Destroyed);
    assert!(!host.stop_self_result(&svc, 2));
}

#[test]
fn stop_self_result_refuses_while_a_newer_start_is_pending() {
    let mut host = foreground_host();
    let svc = comp(".StartedService");

    host.start_service(&svc, None).unwrap();
    host.pump_main_looper();
    host.start_service(&svc, None).unwrap(); // start id 2 queued, not delivered
    host.clear_events();

    assert!(!host.stop_self_result(&svc, 1));
    assert_eq!(host.pump_main_looper(), 1);
    assert!(matches!(
        host.events()[0],
        Event::ServiceOnStartCommand { start_id: 2, .. }
    ));
    assert!(host.stop_self_result(&svc, 2));
    host.pump_main_looper();
    assert_eq!(host.service(&svc).unwrap().state, ServiceState::Destroyed);
}

#[test]
fn stop_self_stops_a_started_service_but_not_while_bound() {
    let mut host = foreground_host();
    let svc = comp(".StartedService");

    host.start_service(&svc, None).unwrap();
    host.bind_service(PKG, 1, bind_intent(&svc), BIND_AUTO_CREATE)
        .unwrap();
    host.pump_main_looper();
    host.clear_events();

    assert!(host.stop_self(&svc));
    host.pump_main_looper();
    assert!(host.events().is_empty(), "{:?}", host.events());
    assert_eq!(host.service(&svc).unwrap().state, ServiceState::Bound);

    host.unbind_service(1).unwrap();
    host.pump_main_looper();
    assert_eq!(host.service(&svc).unwrap().state, ServiceState::Destroyed);
}

// ---------------------------------------------------------------------------
// Process death and restart policies
// ---------------------------------------------------------------------------

#[test]
fn kill_process_restarts_services_according_to_start_result() {
    let mut host = foreground_host();
    let sticky = comp(".AlphaSticky");
    let not_sticky = comp(".BetaNotSticky");
    let redeliver = comp(".GammaRedeliver");
    host.declare_service(
        &not_sticky,
        ServiceDeclaration {
            start_result: StartResult::NotSticky,
            ..ServiceDeclaration::default()
        },
    );
    host.declare_service(
        &redeliver,
        ServiceDeclaration {
            start_result: StartResult::RedeliverIntent,
            ..ServiceDeclaration::default()
        },
    );

    host.start_service(
        &sticky,
        Some(Intent::new(ACTION_START).put_extra("which", ExtraValue::String("sticky".into()))),
    )
    .unwrap();
    host.start_service(&not_sticky, None).unwrap();
    host.start_service(
        &redeliver,
        Some(Intent::new(ACTION_START).put_extra("which", ExtraValue::String("redeliver".into()))),
    )
    .unwrap();
    host.pump_main_looper();
    let old_pid = host.process(PKG).unwrap().pid;
    assert_eq!(host.service(&sticky).unwrap().last_start_id, 1);
    host.clear_events();

    assert!(host.kill_process(PKG, "low memory"));
    assert!(!host.kill_process("no.such.process", "nothing"));

    host.pump_main_looper();
    let events = host.events();
    assert_eq!(
        events[0],
        Event::ProcessDied {
            process: PKG.to_string(),
            pid: old_pid,
            reason: "low memory".to_string(),
        }
    );

    // AlphaSticky: restarted with a null intent and a fresh start id.
    assert!(events.contains(&Event::ServiceOnCreate {
        component: sticky.clone()
    }));
    assert!(events.contains(&Event::ServiceOnStartCommand {
        component: sticky.clone(),
        intent: None,
        flags: 0,
        start_id: 2,
        result: StartResult::Sticky,
    }));
    // GammaRedeliver: restarted with the last intent + START_FLAG_REDELIVERY.
    assert!(events.contains(&Event::ServiceOnCreate {
        component: redeliver.clone()
    }));
    assert!(events.contains(&Event::ServiceOnStartCommand {
        component: redeliver.clone(),
        intent: Some(
            Intent::new(ACTION_START).put_extra("which", ExtraValue::String("redeliver".into()))
        ),
        flags: START_FLAG_REDELIVERY,
        start_id: 2,
        result: StartResult::RedeliverIntent,
    }));
    // BetaNotSticky: never restarted.
    assert!(!events
        .iter()
        .any(|e| matches!(e, Event::ServiceOnCreate { component } if component == &not_sticky)));

    let sticky_record = host.service(&sticky).unwrap();
    assert_eq!(sticky_record.state, ServiceState::Started);
    assert_eq!(sticky_record.last_start_id, 2);
    assert_eq!(sticky_record.last_intent, None);
    let redeliver_record = host.service(&redeliver).unwrap();
    assert_eq!(redeliver_record.state, ServiceState::Started);
    assert_eq!(redeliver_record.last_start_id, 2);
    assert_eq!(host.service(&not_sticky).unwrap().state, ServiceState::Destroyed);

    let process = host.process(PKG).unwrap();
    assert!(process.alive);
    assert_ne!(process.pid, old_pid);
    assert_eq!(process.state, ProcessState::Service);
    assert!(process.services.contains(&sticky));
    assert!(process.services.contains(&redeliver));
    assert!(!process.services.contains(&not_sticky));
}

#[test]
fn kill_process_disconnects_and_reconnects_auto_create_clients() {
    let mut host = foreground_host();
    let svc = comp(".BoundService");
    host.bind_service(PKG, 1, bind_intent(&svc), BIND_AUTO_CREATE)
        .unwrap();
    host.pump_main_looper();
    let first_binder = host.connection(1).unwrap().binder.expect("binder");
    let old_pid = host.process(PKG).unwrap().pid;
    host.clear_events();

    assert!(host.kill_process(PKG, "low memory"));
    host.pump_main_looper();
    let events = host.events();
    assert_eq!(
        events[0],
        Event::ProcessDied {
            process: PKG.to_string(),
            pid: old_pid,
            reason: "low memory".to_string(),
        }
    );
    assert_ne!(host.process(PKG).unwrap().pid, old_pid);
    assert!(events.contains(&Event::ConnectionOnServiceDisconnected {
        connection_id: 1,
        component: svc.clone(),
    }));
    assert!(events.contains(&Event::ServiceOnCreate {
        component: svc.clone()
    }));
    let new_binder = events
        .iter()
        .find_map(|e| match e {
            Event::ServiceOnBind { binder, .. } => *binder,
            _ => None,
        })
        .expect("onBind after restart");
    assert_ne!(new_binder, first_binder);
    assert!(events.contains(&Event::ConnectionOnServiceConnected {
        connection_id: 1,
        component: svc.clone(),
        binder: new_binder,
    }));
    // onBind must be re-delivered before the reconnect callback.
    let bind_pos = events
        .iter()
        .position(|e| matches!(e, Event::ServiceOnBind { .. }))
        .unwrap();
    let connect_pos = events
        .iter()
        .position(|e| matches!(e, Event::ConnectionOnServiceConnected { .. }))
        .unwrap();
    assert!(bind_pos < connect_pos);

    let connection = host.connection(1).unwrap();
    assert!(connection.connected);
    assert_eq!(connection.binder, Some(new_binder));
    let record = host.service(&svc).unwrap();
    assert_eq!(record.state, ServiceState::Bound);
    assert!(record.created);
    assert!(record.intent_bindings[0].bound);
}

#[test]
fn kill_process_does_not_restart_non_sticky_unstarted_binding() {
    let mut host = foreground_host();
    let svc = comp(".TransientService");
    host.declare_service(
        &svc,
        ServiceDeclaration {
            start_result: StartResult::NotSticky,
            ..ServiceDeclaration::default()
        },
    );
    host.start_service(&svc, None).unwrap();
    host.pump_main_looper();
    host.bind_service(PKG, 5, bind_intent(&svc), 0).unwrap();
    host.pump_main_looper();
    host.clear_events();

    assert!(host.kill_process(PKG, "low memory"));
    host.pump_main_looper();
    let events = host.events();
    assert!(events.contains(&Event::ConnectionOnServiceDisconnected {
        connection_id: 5,
        component: svc.clone(),
    }));
    assert!(!events
        .iter()
        .any(|e| matches!(e, Event::ServiceOnCreate { .. })));
    let record = host.service(&svc).unwrap();
    assert_eq!(record.state, ServiceState::Destroyed);
    let connection = host.connection(5).unwrap();
    assert!(!connection.connected);

    // The client may still unbind a dead binding.
    assert_eq!(host.unbind_service(5), Ok(svc.clone()));
    host.pump_main_looper();
    assert_eq!(host.service(&svc).unwrap().state, ServiceState::Destroyed);
}

// ---------------------------------------------------------------------------
// Foreground services, process lifecycle, background start limit
// ---------------------------------------------------------------------------

#[test]
fn background_start_is_rejected_but_foreground_service_start_is_allowed() {
    let mut host = LifecycleHost::new();
    let svc = comp(".BackgroundService");

    assert_eq!(
        host.start_service(&svc, None),
        Err(StartError::BackgroundStartNotAllowed)
    );
    assert!(host.service(&svc).is_none());
    assert_eq!(host.main_looper_depth(), 0);
    assert!(host.events().is_empty());

    assert_eq!(host.start_foreground_service(&svc, None), svc);
    host.pump_main_looper();
    assert_eq!(host.service(&svc).unwrap().state, ServiceState::Started);
    let events = host.events();
    assert!(events.contains(&Event::ServiceOnCreate {
        component: svc.clone()
    }));
    assert!(events.contains(&Event::ServiceOnStartCommand {
        component: svc.clone(),
        intent: None,
        flags: 0,
        start_id: 1,
        result: StartResult::Sticky,
    }));

    // A started service moves the process out of Background but the process
    // still cannot call plain startService from the background.
    let record = host.process(PKG).unwrap();
    assert_eq!(record.state, ProcessState::Service);
    assert_eq!(host.start_service(&svc, None), Err(StartError::BackgroundStartNotAllowed));
}

#[test]
fn background_start_limit_can_be_disabled_by_config() {
    let mut host = LifecycleHost::with_config(HostConfig {
        enforce_background_start_limit: false,
        ..HostConfig::default()
    });
    let svc = comp(".BackgroundService");
    assert_eq!(host.start_service(&svc, None), Ok(svc.clone()));
    host.pump_main_looper();
    assert_eq!(host.service(&svc).unwrap().state, ServiceState::Started);
}

#[test]
fn start_foreground_and_stop_foreground_track_process_state_and_timers() {
    let mut host = LifecycleHost::new();
    let svc = comp(".ForegroundService");

    host.start_foreground_service(&svc, None);
    host.pump_main_looper();
    assert_eq!(host.pending_timers().len(), 1, "foreground start timer");
    assert_eq!(host.process(PKG).unwrap().state, ProcessState::Service);
    host.clear_events();

    host.start_foreground(&svc, 42).unwrap();
    assert_eq!(
        host.events(),
        &[
            Event::ServiceStartedForeground {
                component: svc.clone(),
                notification_id: 42,
            },
            Event::ProcessStateChanged {
                process: PKG.to_string(),
                pid: host.process(PKG).unwrap().pid,
                from: ProcessState::Service,
                to: ProcessState::ForegroundService,
                importance: 125,
                oom_adj: 200,
            },
        ]
    );
    assert!(host.pending_timers().is_empty());
    let record = host.service(&svc).unwrap();
    assert!(record.foreground);
    assert_eq!(record.foreground_notification_id, Some(42));
    assert!(!record.foreground_start_pending);
    assert!(host.advance_time(60_000).is_empty());

    host.clear_events();
    host.stop_foreground(&svc, true).unwrap();
    assert_eq!(
        host.events(),
        &[
            Event::ServiceStoppedForeground {
                component: svc.clone(),
                remove_notification: true,
            },
            Event::ProcessStateChanged {
                process: PKG.to_string(),
                pid: host.process(PKG).unwrap().pid,
                from: ProcessState::ForegroundService,
                to: ProcessState::Service,
                importance: 300,
                oom_adj: 500,
            },
        ]
    );
    let record = host.service(&svc).unwrap();
    assert!(!record.foreground);
    assert_eq!(record.foreground_notification_id, None);
    assert_eq!(host.process(PKG).unwrap().state, ProcessState::Service);

    assert!(host.stop_service(&svc));
    host.pump_main_looper();
    assert_eq!(host.service(&svc).unwrap().state, ServiceState::Destroyed);
    assert_eq!(host.process(PKG).unwrap().state, ProcessState::Background);
    host.stop_foreground(&svc, false).err().expect("destroyed service");
}

#[test]
fn foreground_service_start_timeout_raises_anr() {
    let mut host = LifecycleHost::new();
    let svc = comp(".ForegroundService");

    host.start_foreground_service(&svc, None);
    host.pump_main_looper();
    assert!(host.advance_time(FOREGROUND_SERVICE_START_TIMEOUT_MS - 1).is_empty());
    let fired = host.advance_time(1);
    assert_eq!(fired.len(), 1);
    assert_eq!(fired[0].kind, AnrKind::ForegroundServiceTimeout);
    assert_eq!(fired[0].target, svc.to_string());
    assert_eq!(fired[0].process.as_deref(), Some(PKG));
    assert!(host.service(&svc).unwrap().anr);
    assert!(host.process(PKG).unwrap().anr);

    // Calling startForeground() in time cancels the timer.
    let mut host = LifecycleHost::new();
    let svc = comp(".ForegroundService");
    host.start_foreground_service(&svc, None);
    host.pump_main_looper();
    host.start_foreground(&svc, 7).unwrap();
    assert!(host.advance_time(60_000).is_empty());
    assert!(host.anrs().is_empty());
}

#[test]
fn process_state_tracks_foreground_background_and_services() {
    let mut host = LifecycleHost::new();
    assert!(host.process(PKG).is_none());
    host.activity_resumed(PKG);

    let process = host.process(PKG).unwrap();
    assert_eq!(process.state, ProcessState::Foreground);
    assert_eq!(process.state.importance(), 100);
    assert_eq!(process.state.oom_adj(), 0);
    assert_eq!(
        host.events()[0],
        Event::ProcessStateChanged {
            process: PKG.to_string(),
            pid: process.pid,
            from: ProcessState::Background,
            to: ProcessState::Foreground,
            importance: 100,
            oom_adj: 0,
        }
    );

    let svc = comp(".StartedService");
    host.start_service(&svc, None).unwrap();
    host.pump_main_looper();
    assert_eq!(host.process(PKG).unwrap().state, ProcessState::Foreground);
    host.clear_events();

    host.activity_stopped(PKG);
    let process = host.process(PKG).unwrap();
    assert_eq!(process.state, ProcessState::Service);
    assert_eq!(
        host.events()[0],
        Event::ProcessStateChanged {
            process: PKG.to_string(),
            pid: process.pid,
            from: ProcessState::Foreground,
            to: ProcessState::Service,
            importance: 300,
            oom_adj: 500,
        }
    );
    host.clear_events();

    assert!(host.stop_service(&svc));
    host.pump_main_looper();
    let process = host.process(PKG).unwrap();
    assert_eq!(process.state, ProcessState::Cached);
    assert_eq!(process.state.oom_adj(), 900);
    assert!(host.events().contains(&Event::ProcessStateChanged {
        process: PKG.to_string(),
        pid: process.pid,
        from: ProcessState::Service,
        to: ProcessState::Cached,
        importance: 400,
        oom_adj: 900,
    }));

    // A process that never had a foreground activity stays Background.
    host.ensure_process("com.example.bg");
    let bg = host.process("com.example.bg").unwrap();
    assert_eq!(bg.state, ProcessState::Background);
    assert_eq!(bg.state.importance(), 400);
    assert_eq!(bg.state.oom_adj(), 700);
}

#[test]
fn service_in_another_process_uses_declared_process_name() {
    let mut host = foreground_host();
    let svc = comp(".RemoteService");
    host.declare_service(
        &svc,
        ServiceDeclaration {
            process: Some("com.example.app:remote".to_string()),
            ..ServiceDeclaration::default()
        },
    );

    host.start_service(&svc, None).unwrap();
    host.pump_main_looper();
    assert_eq!(host.service(&svc).unwrap().process_name, "com.example.app:remote");
    let remote = host.process("com.example.app:remote").unwrap();
    assert_eq!(remote.state, ProcessState::Service);
    assert!(remote.services.contains(&svc));

    assert!(host.kill_process("com.example.app:remote", "low memory"));
    host.pump_main_looper();
    assert_eq!(host.service(&svc).unwrap().state, ServiceState::Started);
    assert_eq!(host.process("com.example.app:remote").unwrap().state, ProcessState::Service);
}

// ---------------------------------------------------------------------------
// Broadcasts: ordering, result, abort, sticky, filters
// ---------------------------------------------------------------------------

#[test]
fn ordered_broadcast_delivers_by_priority_and_carries_result() {
    let mut host = LifecycleHost::new();
    let low = register(&mut host, ACTION_PING, -500, ReceiverBehavior::Continue);
    let mid = register(
        &mut host,
        ACTION_PING,
        0,
        ReceiverBehavior::SetResult(
            ResultValues::new(7)
                .with_data("mid")
                .with_extra("k", ExtraValue::String("v".into())),
        ),
    );
    let high = register(&mut host, ACTION_PING, 1000, ReceiverBehavior::Continue);
    let mid2 = register(&mut host, ACTION_PING, 0, ReceiverBehavior::Continue);
    host.clear_events();

    let options = BroadcastOptions {
        result_code: 1,
        result_data: Some("init".to_string()),
        result_receiver: Some(900),
        ..BroadcastOptions::default()
    };
    let broadcast_id = host.send_ordered_broadcast(Intent::new(ACTION_PING), options);
    assert!(host.events().is_empty());
    assert_eq!(host.main_looper_depth(), 5);
    assert_eq!(host.pump_main_looper(), 5);

    let events = host.events();
    assert_eq!(events.len(), 6, "{events:?}");
    // Same-priority receivers keep registration order (mid before mid2).
    let delivery_order: Vec<u64> = events
        .iter()
        .filter_map(|e| match e {
            Event::ReceiverOnReceive {
                receiver_id,
                ordered,
                ..
            } => {
                assert!(*ordered);
                Some(*receiver_id)
            }
            _ => None,
        })
        .collect();
    assert_eq!(delivery_order, vec![high, mid, mid2, low]);

    let entry = |index: usize| match &events[index] {
        Event::ReceiverOnReceive {
            result_code,
            result_data,
            ..
        } => (*result_code, result_data.clone()),
        other => panic!("expected onReceive, got {other:?}"),
    };
    assert_eq!(entry(0), (1, Some("init".to_string())));
    assert_eq!(entry(1), (1, Some("init".to_string())));
    assert_eq!(entry(2), (7, Some("mid".to_string())));
    assert_eq!(entry(3), (7, Some("mid".to_string())));

    let mut expected_extras = std::collections::BTreeMap::new();
    expected_extras.insert("k".to_string(), ExtraValue::String("v".into()));
    assert_eq!(
        events[4],
        Event::BroadcastFinished {
            broadcast_id,
            action: Some(ACTION_PING.to_string()),
            result_code: 7,
            result_data: Some("mid".to_string()),
            result_extras: expected_extras.clone(),
            aborted: false,
        }
    );
    assert_eq!(
        events[5],
        Event::BroadcastResultDelivered {
            broadcast_id,
            receiver_id: 900,
            result_code: 7,
            result_data: Some("mid".to_string()),
            result_extras: expected_extras.clone(),
            aborted: false,
        }
    );

    let record = host.broadcast(broadcast_id).unwrap();
    assert!(record.ordered);
    assert!(record.finished);
    assert!(!record.aborted);
    assert_eq!(record.receiver_ids, vec![high, mid, mid2, low]);
    assert_eq!(record.delivered, vec![high, mid, mid2, low]);
    assert_eq!(record.result_code, 7);
    assert_eq!(record.result_extras, expected_extras);
    assert!(host.pending_timers().is_empty());
}

#[test]
fn ordered_broadcast_abort_stops_lower_priority_receivers() {
    let mut host = LifecycleHost::new();
    let mid = register(&mut host, ACTION_PING, 0, ReceiverBehavior::Continue);
    let high = register(
        &mut host,
        ACTION_PING,
        1000,
        ReceiverBehavior::SetResultAndAbort(ResultValues::new(42).with_data("stop")),
    );
    let low = register(&mut host, ACTION_PING, -500, ReceiverBehavior::Continue);
    host.clear_events();

    let broadcast_id = host.send_ordered_broadcast(
        Intent::new(ACTION_PING),
        BroadcastOptions {
            result_receiver: Some(77),
            ..BroadcastOptions::default()
        },
    );
    host.pump_main_looper();

    let events = host.events();
    let delivered: Vec<u64> = events
        .iter()
        .filter_map(|e| match e {
            Event::ReceiverOnReceive { receiver_id, .. } => Some(*receiver_id),
            _ => None,
        })
        .collect();
    assert_eq!(delivered, vec![high]);
    assert!(!delivered.contains(&mid));
    assert!(!delivered.contains(&low));

    let expected_extras = std::collections::BTreeMap::new();
    assert_eq!(
        events[1],
        Event::BroadcastFinished {
            broadcast_id,
            action: Some(ACTION_PING.to_string()),
            result_code: 42,
            result_data: Some("stop".to_string()),
            result_extras: expected_extras.clone(),
            aborted: true,
        }
    );
    assert_eq!(
        events[2],
        Event::BroadcastResultDelivered {
            broadcast_id,
            receiver_id: 77,
            result_code: 42,
            result_data: Some("stop".to_string()),
            result_extras: expected_extras,
            aborted: true,
        }
    );
    assert_eq!(events.len(), 3);

    let record = host.broadcast(broadcast_id).unwrap();
    assert!(record.aborted);
    assert!(record.finished);
    assert_eq!(record.delivered, vec![high]);
}

#[test]
fn unordered_broadcast_ignores_result_changes_and_abort() {
    let mut host = LifecycleHost::new();
    let high = register(
        &mut host,
        ACTION_PING,
        1000,
        ReceiverBehavior::SetResultAndAbort(ResultValues::new(42)),
    );
    let mid = register(&mut host, ACTION_PING, 0, ReceiverBehavior::Continue);
    let low = register(&mut host, ACTION_PING, -500, ReceiverBehavior::Continue);
    host.clear_events();

    let broadcast_id = host.send_broadcast(Intent::new(ACTION_PING));
    host.pump_main_looper();
    let events = host.events();
    let delivered: Vec<u64> = events
        .iter()
        .filter_map(|e| match e {
            Event::ReceiverOnReceive {
                receiver_id,
                ordered,
                result_code,
                ..
            } => {
                assert!(!*ordered);
                assert_eq!(*result_code, 0);
                Some(*receiver_id)
            }
            _ => None,
        })
        .collect();
    assert_eq!(delivered, vec![high, mid, low]);
    assert_eq!(
        events[3],
        Event::BroadcastFinished {
            broadcast_id,
            action: Some(ACTION_PING.to_string()),
            result_code: 0,
            result_data: None,
            result_extras: std::collections::BTreeMap::new(),
            aborted: false,
        }
    );
    let record = host.broadcast(broadcast_id).unwrap();
    assert!(!record.ordered);
    assert!(!record.aborted);
    assert_eq!(record.result_code, 0);
}

#[test]
fn unregister_before_pump_skips_pending_delivery() {
    let mut host = LifecycleHost::new();
    let first = register(&mut host, ACTION_PING, 100, ReceiverBehavior::Continue);
    let second = register(&mut host, ACTION_PING, 0, ReceiverBehavior::Continue);
    host.clear_events();

    let broadcast_id = host.send_ordered_broadcast(Intent::new(ACTION_PING), BroadcastOptions::default());
    host.unregister_receiver(first).unwrap();
    assert_eq!(
        host.unregister_receiver(first),
        Err(ReceiverError::UnknownReceiver(first))
    );
    host.pump_main_looper();

    let delivered: Vec<u64> = host
        .events()
        .iter()
        .filter_map(|e| match e {
            Event::ReceiverOnReceive { receiver_id, .. } => Some(*receiver_id),
            _ => None,
        })
        .collect();
    assert_eq!(delivered, vec![second]);
    assert_eq!(host.broadcast(broadcast_id).unwrap().delivered, vec![second]);
}

#[test]
fn receiver_package_and_filter_constraints_are_checked() {
    let mut host = LifecycleHost::new();
    let filter = IntentFilter::new(ACTION_PING)
        .add_category("android.intent.category.DEFAULT")
        .add_data_scheme("https")
        .add_mime_type("text/*")
        .with_priority(5);
    let outcome = host
        .register_receiver(PKG, filter, ReceiverBehavior::Continue)
        .unwrap();

    let matching = Intent::new(ACTION_PING)
        .add_category("android.intent.category.DEFAULT")
        .with_data("https://example.com/x")
        .with_type("text/plain");
    let id = host.send_broadcast(matching);
    host.pump_main_looper();
    assert_eq!(host.broadcast(id).unwrap().delivered, vec![outcome.receiver_id]);

    let wrong_type = Intent::new(ACTION_PING)
        .add_category("android.intent.category.DEFAULT")
        .with_data("https://example.com/x")
        .with_type("image/png");
    let id = host.send_broadcast(wrong_type);
    host.pump_main_looper();
    assert!(host.broadcast(id).unwrap().delivered.is_empty());

    let wrong_scheme = Intent::new(ACTION_PING)
        .add_category("android.intent.category.DEFAULT")
        .with_data("http://example.com/x")
        .with_type("text/plain");
    let id = host.send_broadcast(wrong_scheme);
    host.pump_main_looper();
    assert!(host.broadcast(id).unwrap().delivered.is_empty());

    let extra_category = Intent::new(ACTION_PING)
        .add_category("android.intent.category.DEFAULT")
        .add_category("com.example.EXTRA")
        .with_data("https://example.com/x")
        .with_type("text/plain");
    let id = host.send_broadcast(extra_category);
    host.pump_main_looper();
    assert!(host.broadcast(id).unwrap().delivered.is_empty());

    let no_data = Intent::new(ACTION_PING).add_category("android.intent.category.DEFAULT");
    let id = host.send_broadcast(no_data);
    host.pump_main_looper();
    assert!(host.broadcast(id).unwrap().delivered.is_empty());

    // Intent restricted to another package never reaches this receiver.
    let other_package = Intent::new(ACTION_PING)
        .add_category("android.intent.category.DEFAULT")
        .with_data("https://example.com/x")
        .with_type("text/plain")
        .with_package("com.example.other");
    let id = host.send_broadcast(other_package);
    host.pump_main_looper();
    assert!(host.broadcast(id).unwrap().delivered.is_empty());

    assert_eq!(
        host.register_receiver(PKG, IntentFilter::new(ACTION_PING).with_priority(1001), ReceiverBehavior::Continue),
        Err(ReceiverError::PriorityOutOfRange(1001))
    );
    assert_eq!(
        host.register_receiver(PKG, IntentFilter::new(ACTION_PING).with_priority(-1001), ReceiverBehavior::Continue),
        Err(ReceiverError::PriorityOutOfRange(-1001))
    );
}

#[test]
fn intent_filter_matching_semantics() {
    let filter = IntentFilter::new("com.example.VIEW")
        .add_category("android.intent.category.DEFAULT")
        .add_data_scheme("https")
        .add_mime_type("text/*")
        .with_priority(5);
    let base = || {
        Intent::new("com.example.VIEW")
            .add_category("android.intent.category.DEFAULT")
            .with_data("https://example.com/x")
            .with_type("text/plain")
    };
    assert!(filter.matches(&base()));
    assert!(!filter.matches(&base().with_type("image/png")));
    assert!(!filter.matches(&base().with_data("http://example.com/x")));
    assert!(!filter.matches(&base().add_category("com.example.EXTRA")));
    assert!(!filter.matches(&Intent::new("com.example.VIEW").add_category("android.intent.category.DEFAULT")));

    let simple = IntentFilter::new("com.example.PING");
    assert!(simple.matches(&Intent::new("com.example.PING")));
    assert!(!simple.matches(&Intent::new("com.example.OTHER")));
    assert!(!simple.matches(&Intent::default()));
    assert!(!simple.matches(&Intent::new("com.example.PING").with_data("https://example.com/x")));
    assert!(!simple.matches(&Intent::new("com.example.PING").add_category("com.example.EXTRA")));
    assert!(IntentFilter::new("com.example.TYPED")
        .add_mime_type("*/*")
        .matches(&Intent::new("com.example.TYPED").with_type("image/png")));
    assert!(IntentFilter::new("com.example.TYPED")
        .add_mime_type("image/*")
        .matches(&Intent::new("com.example.TYPED").with_type("image/png")));
}

#[test]
fn sticky_broadcasts_are_stored_replaced_returned_and_removed() {
    let mut host = LifecycleHost::new();
    assert_eq!(
        host.send_sticky_broadcast(Intent::default()),
        Err(BroadcastError::StickyRequiresAction)
    );

    let first = Intent::new(ACTION_STICKY).put_extra("count", ExtraValue::Int(1));
    let first_id = host.send_sticky_broadcast(first.clone()).unwrap();
    host.pump_main_looper();
    let record = host.broadcast(first_id).unwrap();
    assert!(record.sticky);
    assert!(!record.ordered);
    assert!(record.finished);
    assert!(record.receiver_ids.is_empty());

    let filter = IntentFilter::new(ACTION_STICKY);
    let outcome = host.register_receiver(PKG, filter, ReceiverBehavior::Continue).unwrap();
    assert_eq!(outcome.sticky, Some(first));
    host.unregister_receiver(outcome.receiver_id).unwrap();

    // A second sticky with the same action replaces the stored intent and is
    // still delivered to already-registered receivers like sendBroadcast.
    let listener = register(&mut host, ACTION_STICKY, 0, ReceiverBehavior::Continue);
    host.clear_events();
    let second = Intent::new(ACTION_STICKY).put_extra("count", ExtraValue::Int(2));
    host.send_sticky_broadcast(second.clone()).unwrap();
    host.pump_main_looper();
    assert_eq!(host.sticky_broadcasts().len(), 1);
    assert_eq!(host.sticky_broadcast(ACTION_STICKY), Some(&second));
    assert!(host.events().iter().any(|e| matches!(
        e,
        Event::ReceiverOnReceive { receiver_id, intent, ordered: false, .. }
            if *receiver_id == listener && intent == &second
    )));
    let outcome = host
        .register_receiver(PKG, IntentFilter::new(ACTION_STICKY), ReceiverBehavior::Continue)
        .unwrap();
    assert_eq!(outcome.sticky, Some(second));

    assert!(host.remove_sticky_broadcast(ACTION_STICKY));
    assert!(!host.remove_sticky_broadcast(ACTION_STICKY));
    let outcome = host
        .register_receiver(PKG, IntentFilter::new(ACTION_STICKY), ReceiverBehavior::Continue)
        .unwrap();
    assert_eq!(outcome.sticky, None);
    assert!(host.sticky_broadcast(ACTION_STICKY).is_none());
}

#[test]
fn ordered_broadcast_timeout_raises_anr_and_timeout_is_configurable() {
    let mut host = LifecycleHost::new();
    register(&mut host, ACTION_PING, 0, ReceiverBehavior::Continue);
    let broadcast_id = host.send_ordered_broadcast(Intent::new(ACTION_PING), BroadcastOptions::default());
    assert_eq!(host.pending_timers().len(), 1);

    assert!(host.advance_time(BROADCAST_TIMEOUT_MS - 1).is_empty());
    let fired = host.advance_time(1);
    assert_eq!(fired.len(), 1);
    assert_eq!(fired[0].kind, AnrKind::BroadcastTimeout);
    assert_eq!(fired[0].target, ACTION_PING);
    assert_eq!(fired[0].process, None);
    assert!(host.broadcast(broadcast_id).unwrap().timed_out);
    assert!(host.events().contains(&Event::Anr(fired[0].clone())));

    // A delivered broadcast cancels its timeout.
    let mut host = LifecycleHost::new();
    register(&mut host, ACTION_PING, 0, ReceiverBehavior::Continue);
    host.send_ordered_broadcast(Intent::new(ACTION_PING), BroadcastOptions::default());
    host.pump_main_looper();
    assert!(host.pending_timers().is_empty());
    assert!(host.advance_time(60_000).is_empty());

    let mut host = LifecycleHost::new();
    register(&mut host, ACTION_PING, 0, ReceiverBehavior::Continue);
    host.send_ordered_broadcast(
        Intent::new(ACTION_PING),
        BroadcastOptions {
            timeout_ms: Some(500),
            ..BroadcastOptions::default()
        },
    );
    assert!(host.advance_time(499).is_empty());
    assert_eq!(host.advance_time(1).len(), 1);
}

#[test]
fn main_looper_watchdog_fires_when_work_stays_pending() {
    let mut host = LifecycleHost::with_config(HostConfig {
        service_start_timeout_ms: 100_000,
        watchdog_timeout_ms: 60_000,
        ..HostConfig::default()
    });
    host.activity_resumed(PKG);
    let svc = comp(".StartedService");
    host.start_service(&svc, None).unwrap();
    assert_eq!(host.watchdog_deadline_ms(), Some(60_000));

    assert!(host.advance_time(59_999).is_empty());
    let fired = host.advance_time(1);
    assert_eq!(fired.len(), 1);
    assert_eq!(fired[0].kind, AnrKind::WatchdogTimeout);
    assert_eq!(fired[0].target, "main");
    assert_eq!(fired[0].process, None);
    assert_eq!(fired[0].deadline_ms, 60_000);
    assert_eq!(host.watchdog_deadline_ms(), None);

    // Pumping the looper delivers the callbacks and re-arms nothing.
    host.pump_main_looper();
    assert_eq!(host.watchdog_deadline_ms(), None);
    assert!(host.advance_time(1_000_000).is_empty());
    assert_eq!(host.service(&svc).unwrap().state, ServiceState::Started);
}

// ---------------------------------------------------------------------------
// Misc host bookkeeping
// ---------------------------------------------------------------------------

#[test]
fn component_name_normalisation_and_parse() {
    let svc = ComponentName::new(PKG, ".Inner");
    assert_eq!(svc.class, "com.example.app.Inner");
    assert_eq!(svc.package, PKG);
    assert_eq!(svc.to_string(), "com.example.app/com.example.app.Inner");
    assert_eq!(svc.short_class(), ".Inner");
    assert_eq!(ComponentName::new(PKG, "Bare"), ComponentName::new(PKG, ".Bare"));
    assert_eq!(ComponentName::parse("com.example.app/.Inner"), Some(svc.clone()));
    assert_eq!(ComponentName::parse("com.example.app/com.example.app.Inner"), Some(svc));
    assert_eq!(ComponentName::parse("nope"), None);
}

#[test]
fn start_result_codes_match_android_constants() {
    assert_eq!(StartResult::Sticky.as_i32(), START_STICKY);
    assert_eq!(StartResult::NotSticky.as_i32(), START_NOT_STICKY);
    assert_eq!(StartResult::RedeliverIntent.as_i32(), START_REDELIVER_INTENT);
    assert_eq!(
        StartResult::StickyCompatibility.as_i32(),
        START_STICKY_COMPATIBILITY
    );
    assert_eq!(StartResult::from_i32(1), Some(StartResult::Sticky));
    assert_eq!(StartResult::from_i32(3), Some(StartResult::RedeliverIntent));
    assert_eq!(StartResult::from_i32(9), None);
    assert_eq!(BIND_AUTO_CREATE, 1);
}

#[test]
fn stepwise_pump_executes_one_item_at_a_time() {
    let mut host = foreground_host();
    let svc = comp(".StartedService");
    host.start_service(&svc, None).unwrap();
    assert_eq!(host.main_looper_depth(), 2);
    assert_eq!(
        host.pending_main_events()
            .iter()
            .map(MainEvent::describe)
            .collect::<Vec<_>>(),
        vec![
            format!("create {svc}"),
            format!("start-command {svc} #1"),
        ]
    );

    let step = host.pump_main_looper_step().expect("first step");
    assert!(matches!(step, MainEvent::CreateService { .. }));
    assert_eq!(host.events().len(), 1);
    assert_eq!(host.main_looper_depth(), 1);
    assert!(!host.main_looper_idle());

    let step = host.pump_main_looper_step().expect("second step");
    assert!(matches!(step, MainEvent::StartCommand { start_id: 1, .. }));
    assert_eq!(host.events().len(), 2);
    assert!(host.main_looper_idle());
    assert_eq!(host.pump_main_looper_step(), None);
}

#[test]
fn instance_is_cloneable_and_events_can_be_taken() {
    let mut host = foreground_host();
    let svc = comp(".StartedService");
    host.start_service(&svc, None).unwrap();
    host.pump_main_looper();
    let taken = host.take_events();
    assert_eq!(taken.len(), 2);
    assert!(host.events().is_empty());

    let mut fork = host.clone();
    assert!(fork.stop_service(&svc));
    fork.pump_main_looper();
    assert_eq!(host.service(&svc).unwrap().state, ServiceState::Started);
    assert_eq!(fork.service(&svc).unwrap().state, ServiceState::Destroyed);
    assert_eq!(host.now_ms(), 0);
    host.advance_time(250);
    assert_eq!(host.now_ms(), 250);
    assert_eq!(fork.now_ms(), 0);
}
