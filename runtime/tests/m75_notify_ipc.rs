// SPDX-License-Identifier: GPL-3.0-or-later
//! M7.5 notification JSON codec, store/channel grouping, dedupe/update,
//! cancel, bounded pub/sub event bus and the JSON line IPC protocol.
//!
//! The module is compiled straight from `src/notify_ipc.rs` so the tests run
//! before `lib.rs` registers it.

#[path = "../src/notify_ipc.rs"]
mod notify_ipc;

use notify_ipc::*;

fn sample() -> Notification {
    Notification::new(7, "Download", "42% complete")
        .with_channel("downloads")
        .with_priority(Priority::High)
        .with_actions(vec![
            NotificationAction::new("Pause").with_icon("ic_pause").with_action("app.PAUSE"),
            NotificationAction::new("Cancel"),
        ])
        .with_ongoing(true)
}

fn event_seqs(events: &[NotifyEvent]) -> Vec<u64> {
    events.iter().map(|e| e.seq).collect()
}

fn event_ids(events: &[NotifyEvent]) -> Vec<i32> {
    events.iter().map(|e| e.notification.id).collect()
}

// ---------------------------------------------------------------- priority

#[test]
fn priority_maps_to_android_values_and_orders() {
    assert_eq!(Priority::Min.as_i32(), -2);
    assert_eq!(Priority::Low.as_i32(), -1);
    assert_eq!(Priority::Default.as_i32(), 0);
    assert_eq!(Priority::High.as_i32(), 1);
    assert_eq!(Priority::Max.as_i32(), 2);
    for priority in Priority::ALL {
        assert_eq!(Priority::from_i32(priority.as_i32()), Some(priority));
        assert_eq!(Priority::parse(priority.as_str()), Some(priority));
    }
    assert_eq!(Priority::from_i32(3), None);
    assert_eq!(Priority::from_i32(-3), None);
    assert_eq!(Priority::parse("normal"), Some(Priority::Default));
    assert_eq!(Priority::parse("URGENT"), None);
    assert!(Priority::Min < Priority::Low);
    assert!(Priority::Low < Priority::Default);
    assert!(Priority::Default < Priority::High);
    assert!(Priority::High < Priority::Max);
}

// ------------------------------------------------------------ notification

#[test]
fn notification_json_round_trip_full() {
    let notification = sample();
    let json = notification.to_json();
    assert_eq!(
        json,
        "{\"id\":7,\"title\":\"Download\",\"text\":\"42% complete\",\
         \"channel\":\"downloads\",\"priority\":1,\
         \"actions\":[{\"title\":\"Pause\",\"icon\":\"ic_pause\",\"action\":\"app.PAUSE\"},\
         {\"title\":\"Cancel\"}],\"ongoing\":true}"
    );
    assert_eq!(Notification::from_json(&json).unwrap(), notification);
}

#[test]
fn notification_json_minimal_defaults() {
    let parsed = Notification::from_json(r#"{"id": 3}"#).unwrap();
    assert_eq!(parsed.id, 3);
    assert_eq!(parsed.title, "");
    assert_eq!(parsed.text, "");
    assert_eq!(parsed.channel, DEFAULT_CHANNEL);
    assert_eq!(parsed.channel, "default");
    assert_eq!(parsed.priority, Priority::Default);
    assert!(parsed.actions.is_empty());
    assert!(!parsed.ongoing);

    // Compact encoding of a default notification: no optional members appear.
    let json = Notification::new(3, "", "").to_json();
    assert_eq!(
        json,
        "{\"id\":3,\"title\":\"\",\"text\":\"\",\"channel\":\"default\",\
         \"priority\":0,\"actions\":[],\"ongoing\":false}"
    );
    assert_eq!(Notification::from_json(&json).unwrap().id, 3);
}

#[test]
fn notification_json_ignores_unknown_members_and_null_defaults() {
    let parsed = Notification::from_json(
        r#"{"id":9,"title":"Hi","text":null,"channel":null,"priority":null,
            "actions":null,"ongoing":null,"future_field":{"nested":[1,2,3]}}"#,
    )
    .unwrap();
    assert_eq!(parsed.id, 9);
    assert_eq!(parsed.title, "Hi");
    assert_eq!(parsed.text, "");
    assert_eq!(parsed.channel, "default");
    assert_eq!(parsed.priority, Priority::Default);
    assert!(parsed.actions.is_empty());
    assert!(!parsed.ongoing);
    // Duplicate keys: the last occurrence wins.
    let dup = Notification::from_json(r#"{"id":1,"title":"first","title":"last"}"#).unwrap();
    assert_eq!(dup.title, "last");
}

#[test]
fn notification_json_escapes_and_unicode() {
    let notification = Notification::new(1, "quote \" backslash \\ tab \t", "line1\nline2\r\u{0008}\u{000C}\u{0001}")
        .with_channel("ch/ü");
    let json = notification.to_json();
    assert!(json.contains("quote \\\" backslash \\\\ tab \\t"));
    assert!(json.contains("line1\\nline2\\r\\b\\f\\u0001"));
    assert_eq!(Notification::from_json(&json).unwrap(), notification);

    // \u escapes, including a surrogate pair for U+1F600.
    let parsed = Notification::from_json(
        r#"{"id":2,"title":"caf\u00e9 \ud83d\ude00","text":"a\/b","channel":"c"}"#,
    )
    .unwrap();
    assert_eq!(parsed.title, "café 😀");
    assert_eq!(parsed.text, "a/b");

    // The serializer emits non-ASCII text as UTF-8, not escapes.
    let round = Notification::new(3, "café 😀", "").to_json();
    assert!(round.contains("café 😀"));
    assert_eq!(Notification::from_json(&round).unwrap().title, "café 😀");
}

#[test]
fn notification_json_accepts_priority_names() {
    let cases = [
        ("min", Priority::Min),
        ("low", Priority::Low),
        ("default", Priority::Default),
        ("normal", Priority::Default),
        ("high", Priority::High),
        ("max", Priority::Max),
    ];
    for (name, expected) in cases {
        let json = format!(r#"{{"id":1,"priority":"{name}"}}"#);
        assert_eq!(Notification::from_json(&json).unwrap().priority, expected);
    }
    let quoted_int = Notification::from_json(r#"{"id":1,"priority":-2}"#).unwrap();
    assert_eq!(quoted_int.priority, Priority::Min);
}

#[test]
fn notification_json_action_strings_and_partial_objects() {
    let parsed = Notification::from_json(
        r#"{"id":1,"actions":["Reply",{"title":"Mute","icon":"ic_mute"},{"icon":"only_icon"}]}"#,
    )
    .unwrap();
    assert_eq!(parsed.actions.len(), 3);
    assert_eq!(parsed.actions[0], NotificationAction::new("Reply"));
    assert_eq!(parsed.actions[1].title, "Mute");
    assert_eq!(parsed.actions[1].icon.as_deref(), Some("ic_mute"));
    assert_eq!(parsed.actions[1].action, None);
    assert_eq!(parsed.actions[2].title, "");
    assert_eq!(parsed.actions[2].icon.as_deref(), Some("only_icon"));
}

#[test]
fn notification_json_rejects_malformed_and_mistyped() {
    assert_eq!(
        Notification::from_json("{}"),
        Err(NotifyError::MissingField("id"))
    );
    assert!(matches!(
        Notification::from_json(r#"{"id":"7"}"#),
        Err(NotifyError::InvalidField { field: "id", .. })
    ));
    assert!(matches!(
        Notification::from_json(r#"{"id":1.5}"#),
        Err(NotifyError::InvalidField { field: "id", .. })
    ));
    // Out of i32 range.
    assert!(matches!(
        Notification::from_json(r#"{"id":4294967296}"#),
        Err(NotifyError::InvalidField { field: "id", .. })
    ));
    assert!(matches!(
        Notification::from_json(r#"{"id":1,"title":7}"#),
        Err(NotifyError::InvalidField { field: "title", .. })
    ));
    assert!(matches!(
        Notification::from_json(r#"{"id":1,"priority":3}"#),
        Err(NotifyError::InvalidField { field: "priority", .. })
    ));
    assert!(matches!(
        Notification::from_json(r#"{"id":1,"priority":"loud"}"#),
        Err(NotifyError::InvalidField { field: "priority", .. })
    ));
    assert!(matches!(
        Notification::from_json(r#"{"id":1,"actions":{}}"#),
        Err(NotifyError::InvalidField { field: "actions", .. })
    ));
    assert!(matches!(
        Notification::from_json(r#"{"id":1,"ongoing":"yes"}"#),
        Err(NotifyError::InvalidField { field: "ongoing", .. })
    ));
    assert!(matches!(
        Notification::from_json(r#"{"id":1,"actions":[7]}"#),
        Err(NotifyError::InvalidField { field: "actions", .. })
    ));
    // Wrong top-level shape.
    assert!(matches!(
        Notification::from_json("[1,2]"),
        Err(NotifyError::InvalidField { field: "notification", .. })
    ));

    // Syntax errors are reported as NotifyError::Json with a byte offset.
    for bad in [
        "",
        "{",
        r#"{"id":1,}"#,
        r#"{"id":1} extra"#,
        r#"{"id":01}"#,
        r#"{"id":1,"title":"unterminated"#,
        r#"{"id":1,"title":"bad \q escape"}"#,
        r#"{"id":1,"title":"bad \ud83d escape"}"#,
        r#"{"id":1,"title":"bad \ude00 escape"}"#,
        r#"{"id":1,"title":"raw
newline"}"#,
        r#"{"id":1,"x":truex}"#,
    ] {
        match Notification::from_json(bad) {
            Err(NotifyError::Json(message)) => {
                assert!(message.contains("byte"), "missing offset in {message:?}");
            }
            other => panic!("expected JSON error for {bad:?}, got {other:?}"),
        }
    }

    // Nesting deeper than the parser limit is rejected rather than overflowing.
    let deep = format!("{}{}", "{\"a\":".repeat(80), "1".to_string() + &"}".repeat(80));
    assert!(matches!(
        Notification::from_json(&deep),
        Err(NotifyError::Json(_))
    ));
}

#[test]
fn notification_json_tolerates_whitespace_and_numbers() {
    let parsed = Notification::from_json(
        "  {\n\t\"id\" : 12 ,\r\n \"text\" : \"x\" , \"ongoing\" : true }  ",
    )
    .unwrap();
    assert_eq!(parsed.id, 12);
    assert_eq!(parsed.text, "x");
    assert!(parsed.ongoing);
    // Numbers with fraction/exponent parse as JSON but are not valid ids.
    assert!(matches!(
        Notification::from_json(r#"{"id":1e2}"#),
        Err(NotifyError::InvalidField { field: "id", .. })
    ));
}

#[test]
fn notifications_batch_json_round_trip() {
    let list = vec![sample(), Notification::new(8, "Mail", "1 new").with_channel("mail")];
    let json = notifications_to_json(&list);
    assert!(json.starts_with("[{\"id\":7,"));
    assert!(json.ends_with("}]"));
    assert_eq!(notifications_from_json(&json).unwrap(), list);
    assert_eq!(notifications_from_json("[]").unwrap(), Vec::new());

    assert!(matches!(
        notifications_from_json("{}"),
        Err(NotifyError::InvalidField { field: "notifications", .. })
    ));
    assert!(matches!(
        notifications_from_json("[{\"id\":1},{\"id\":\"x\"}]"),
        Err(NotifyError::InvalidField { field: "id", .. })
    ));
    assert!(matches!(
        notifications_from_json("[{"),
        Err(NotifyError::Json(_))
    ));
}

// ------------------------------------------------------------------ store

#[test]
fn store_post_dedupe_and_update_semantics() {
    let mut store = NotificationStore::new();
    assert!(store.is_empty());

    let first = Notification::new(1, "First", "one");
    let second = Notification::new(2, "Second", "two");
    assert_eq!(store.post(first.clone()), PostOutcome::Posted);
    assert_eq!(store.post(second.clone()), PostOutcome::Posted);
    assert_eq!(store.len(), 2);
    // Store order is most-recently-posted first.
    assert_eq!(store.iter().map(|n| n.id).collect::<Vec<_>>(), vec![2, 1]);

    // Identical repost: unchanged, no reorder.
    assert_eq!(store.post(second.clone()), PostOutcome::Unchanged);
    assert_eq!(store.iter().map(|n| n.id).collect::<Vec<_>>(), vec![2, 1]);

    // Changed payload for the same id: update replaces in place and promotes.
    let updated = Notification::new(1, "First", "one (edited)").with_priority(Priority::High);
    assert_eq!(store.post(updated.clone()), PostOutcome::Updated);
    assert_eq!(store.len(), 2);
    assert_eq!(store.iter().map(|n| n.id).collect::<Vec<_>>(), vec![1, 2]);
    assert_eq!(store.get(1), Some(&updated));
    assert!(store.contains(2));

    // Posting the updated payload again is a no-op, and the old payload is
    // a real change (it reverts).
    assert_eq!(store.post(updated.clone()), PostOutcome::Unchanged);
    assert_eq!(store.post(first.clone()), PostOutcome::Updated);
    assert_eq!(store.get(1), Some(&first));
}

#[test]
fn store_groups_by_channel() {
    let mut store = NotificationStore::new();
    store.post(Notification::new(1, "A1", "").with_channel("alpha").with_priority(Priority::Default));
    store.post(Notification::new(2, "B1", "").with_channel("beta").with_ongoing(true));
    store.post(Notification::new(3, "A2", "").with_channel("alpha").with_priority(Priority::Max).with_ongoing(true));
    store.post(Notification::new(4, "B2", "").with_channel("beta").with_priority(Priority::Low));

    assert_eq!(store.channel_ids(), vec!["alpha".to_string(), "beta".to_string()]);

    let groups = store.grouped();
    assert_eq!(groups.len(), 2);
    // Groups sorted by channel id; within a group, newest first.
    assert_eq!(groups[0].channel, "alpha");
    assert_eq!(groups[0].notifications.iter().map(|n| n.id).collect::<Vec<_>>(), vec![3, 1]);
    assert_eq!(groups[0].len(), 2);
    assert!(!groups[0].is_empty());
    assert_eq!(groups[0].ongoing_count(), 1);
    assert_eq!(groups[0].highest_priority(), Some(Priority::Max));

    assert_eq!(groups[1].channel, "beta");
    assert_eq!(groups[1].notifications.iter().map(|n| n.id).collect::<Vec<_>>(), vec![4, 2]);
    assert_eq!(groups[1].ongoing_count(), 1);
    assert_eq!(groups[1].highest_priority(), Some(Priority::Default));

    // Updating channel moves the notification to the other group's front.
    store.post(Notification::new(1, "A1", "").with_channel("beta"));
    let groups = store.grouped();
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0].channel, "alpha");
    assert_eq!(groups[0].notifications.iter().map(|n| n.id).collect::<Vec<_>>(), vec![3]);
    assert_eq!(groups[1].channel, "beta");
    assert_eq!(groups[1].notifications.iter().map(|n| n.id).collect::<Vec<_>>(), vec![1, 4, 2]);

    let empty = ChannelGroup { channel: "none".into(), notifications: Vec::new() };
    assert!(empty.is_empty());
    assert_eq!(empty.ongoing_count(), 0);
    assert_eq!(empty.highest_priority(), None);
}

#[test]
fn store_cancel_paths() {
    let mut store = NotificationStore::new();
    store.post(Notification::new(1, "A", "").with_channel("alpha"));
    store.post(Notification::new(2, "B", "").with_channel("beta"));
    store.post(Notification::new(3, "C", "").with_channel("alpha"));

    let canceled = store.cancel(2).unwrap();
    assert_eq!(canceled.id, 2);
    assert_eq!(store.len(), 2);
    assert_eq!(store.cancel(2), None);
    assert_eq!(store.cancel(99), None);

    // Channel cancel returns removed notifications in store order.
    let removed = store.cancel_channel("alpha");
    assert_eq!(removed.iter().map(|n| n.id).collect::<Vec<_>>(), vec![3, 1]);
    assert!(store.is_empty());
    assert!(store.cancel_channel("alpha").is_empty());

    store.post(Notification::new(4, "D", ""));
    store.post(Notification::new(5, "E", ""));
    let all = store.cancel_all();
    assert_eq!(all.iter().map(|n| n.id).collect::<Vec<_>>(), vec![5, 4]);
    assert!(store.is_empty());
}

#[test]
fn store_json_snapshot_round_trip() {
    let mut store = NotificationStore::new();
    store.post(sample());
    store.post(Notification::new(8, "Mail", "1 new").with_channel("mail"));
    let json = store.to_json();
    let restored = NotificationStore::from_json(&json).unwrap();
    assert_eq!(restored.len(), 2);
    assert_eq!(restored.iter().map(|n| n.id).collect::<Vec<_>>(), vec![8, 7]);
    assert_eq!(restored.get(7), Some(&sample()));
    assert_eq!(restored.to_json(), json);
}

// -------------------------------------------------------------------- bus

#[test]
fn bus_bounded_history_and_sequence_numbers() {
    let mut bus = NotifyBus::new(3);
    assert_eq!(bus.capacity(), 3);
    assert_eq!(bus.latest_seq(), 0);
    assert_eq!(bus.oldest_seq(), None);
    assert!(bus.is_empty());
    assert!(bus.history().is_empty());

    for id in 1..=5 {
        let event = bus.emit(NotifyEventKind::Posted, Notification::new(id, "n", ""));
        assert_eq!(event.seq, id as u64);
        assert_eq!(event.kind, NotifyEventKind::Posted);
    }
    assert_eq!(bus.latest_seq(), 5);
    assert_eq!(bus.oldest_seq(), Some(3));
    assert_eq!(bus.len(), 3);
    assert_eq!(event_seqs(&bus.history()), vec![3, 4, 5]);
    assert_eq!(event_ids(&bus.history()), vec![3, 4, 5]);
    assert_eq!(event_seqs(&bus.history_since(0)), vec![3, 4, 5]);
    assert_eq!(event_seqs(&bus.history_since(3)), vec![4, 5]);
    assert_eq!(event_seqs(&bus.history_since(5)), Vec::<u64>::new());
}

#[test]
fn bus_zero_capacity_keeps_sequence_but_no_history() {
    let mut bus = NotifyBus::new(0);
    bus.emit(NotifyEventKind::Posted, Notification::new(1, "a", ""));
    bus.emit(NotifyEventKind::Updated, Notification::new(1, "b", ""));
    assert_eq!(bus.latest_seq(), 2);
    assert_eq!(bus.oldest_seq(), None);
    assert!(bus.is_empty());
    assert!(bus.history().is_empty());
}

#[test]
fn bus_subscribe_poll_delivers_each_match_once() {
    let mut bus = NotifyBus::new(8);
    bus.emit(NotifyEventKind::Posted, Notification::new(0, "before", ""));

    let all = bus.subscribe();
    let alpha = bus.subscribe_channel("alpha");
    let urgent = bus.subscribe_filter(None, Priority::High);
    let alpha_high = bus.subscribe_filter(Some("alpha"), Priority::High);
    assert_eq!(bus.subscriber_count(), 4);
    assert!(bus.is_subscribed(all));

    bus.emit(NotifyEventKind::Posted, Notification::new(1, "a", "").with_channel("alpha"));
    bus.emit(
        NotifyEventKind::Updated,
        Notification::new(2, "b", "").with_channel("alpha").with_priority(Priority::High),
    );
    bus.emit(
        NotifyEventKind::Canceled,
        Notification::new(3, "c", "").with_channel("beta").with_priority(Priority::Max),
    );

    // Subscriptions only see events emitted after they subscribed.
    let events = bus.poll(all);
    assert_eq!(event_seqs(&events), vec![2, 3, 4]);
    assert_eq!(
        events.iter().map(|e| e.kind).collect::<Vec<_>>(),
        vec![NotifyEventKind::Posted, NotifyEventKind::Updated, NotifyEventKind::Canceled]
    );
    assert!(bus.poll(all).is_empty());

    assert_eq!(event_seqs(&bus.poll(alpha)), vec![2, 3]);
    assert_eq!(event_seqs(&bus.poll(urgent)), vec![3, 4]);
    assert_eq!(event_seqs(&bus.poll(alpha_high)), vec![3]);
    assert_eq!(bus.missed(all), 0);
    assert_eq!(bus.missed(alpha_high), 0);

    // A new subscription starts after the existing events.
    let late = bus.subscribe();
    assert!(bus.poll(late).is_empty());
    bus.emit(NotifyEventKind::Posted, Notification::new(4, "d", ""));
    assert_eq!(event_seqs(&bus.poll(late)), vec![5]);
    assert_eq!(event_seqs(&bus.poll(all)), vec![5]);
}

#[test]
fn bus_counts_events_missed_by_slow_subscribers() {
    let mut bus = NotifyBus::new(2);
    let slow = bus.subscribe();
    for id in 1..=5 {
        bus.emit(NotifyEventKind::Posted, Notification::new(id, "n", ""));
    }
    // History retains seq 4 and 5; seq 1..3 were evicted before the poll.
    assert_eq!(event_seqs(&bus.poll(slow)), vec![4, 5]);
    assert_eq!(bus.missed(slow), 3);
    assert!(bus.poll(slow).is_empty());
    assert_eq!(bus.missed(slow), 3);

    // Non-matching events are delivered to nobody but are not counted missed.
    let mut bus = NotifyBus::new(8);
    let filtered = bus.subscribe_channel("alpha");
    bus.emit(NotifyEventKind::Posted, Notification::new(6, "x", "").with_channel("beta"));
    bus.emit(NotifyEventKind::Posted, Notification::new(7, "x", "").with_channel("alpha"));
    bus.emit(NotifyEventKind::Posted, Notification::new(8, "x", "").with_channel("alpha"));
    bus.emit(NotifyEventKind::Posted, Notification::new(9, "x", "").with_channel("beta"));
    assert_eq!(event_ids(&bus.poll(filtered)), vec![7, 8]);
    assert_eq!(bus.missed(filtered), 0);

    // A filter that matches nothing still advances past every event.
    let none = bus.subscribe_filter(Some("gamma"), Priority::Min);
    bus.emit(NotifyEventKind::Posted, Notification::new(10, "x", ""));
    assert!(bus.poll(none).is_empty());
    assert_eq!(bus.missed(none), 0);
}

#[test]
fn bus_zero_capacity_subscriber_reports_all_missed() {
    let mut bus = NotifyBus::new(0);
    let sub = bus.subscribe();
    bus.emit(NotifyEventKind::Posted, Notification::new(1, "a", ""));
    bus.emit(NotifyEventKind::Posted, Notification::new(2, "b", ""));
    assert!(bus.poll(sub).is_empty());
    assert_eq!(bus.missed(sub), 2);
    assert!(bus.poll(sub).is_empty());
    assert_eq!(bus.missed(sub), 2);
}

#[test]
fn bus_unsubscribe_and_unknown_subscribers() {
    let mut bus = NotifyBus::new(4);
    let sub = bus.subscribe();
    assert!(bus.unsubscribe(sub));
    assert!(!bus.unsubscribe(sub));
    assert_eq!(bus.subscriber_count(), 0);
    assert!(!bus.is_subscribed(sub));
    assert_eq!(bus.missed(sub), 0);

    bus.emit(NotifyEventKind::Posted, Notification::new(1, "a", ""));
    assert!(bus.poll(sub).is_empty());
    assert!(bus.poll(999).is_empty());
    assert_eq!(bus.missed(999), 0);
}

// ----------------------------------------------------------------- center

#[test]
fn center_post_update_cancel_emits_events() {
    let mut center = NotificationCenter::new(16);
    let subscriber = center.bus_mut().subscribe();
    assert_eq!(center.post(sample()), PostOutcome::Posted);
    assert_eq!(center.post(sample()), PostOutcome::Unchanged);
    assert_eq!(center.bus().latest_seq(), 1);

    let updated = Notification::new(7, "Download", "80% complete")
        .with_channel("downloads")
        .with_priority(Priority::Default);
    assert_eq!(center.post(updated.clone()), PostOutcome::Updated);
    assert_eq!(center.store().get(7), Some(&updated));

    let removed = center.cancel(7).unwrap();
    assert_eq!(removed, updated);
    assert_eq!(center.cancel(7), None);
    assert_eq!(center.cancel(1234), None);

    let history = center.bus().history();
    assert_eq!(event_seqs(&history), vec![1, 2, 3]);
    assert_eq!(
        history.iter().map(|e| e.kind).collect::<Vec<_>>(),
        vec![NotifyEventKind::Posted, NotifyEventKind::Updated, NotifyEventKind::Canceled]
    );
    assert_eq!(history[0].notification, sample());
    assert_eq!(history[1].notification, updated);
    assert_eq!(history[2].notification, updated);

    // A subscriber registered through the center sees the same event stream.
    let events = center.bus_mut().poll(subscriber);
    assert_eq!(event_seqs(&events), vec![1, 2, 3]);
    assert_eq!(event_ids(&events), vec![7, 7, 7]);
}

#[test]
fn center_cancel_channel_emits_one_canceled_event_per_entry() {
    let mut center = NotificationCenter::new(8);
    center.post(Notification::new(1, "a", "").with_channel("alpha"));
    center.post(Notification::new(2, "b", "").with_channel("beta"));
    center.post(Notification::new(3, "c", "").with_channel("alpha"));

    let removed = center.cancel_channel("alpha");
    assert_eq!(removed.iter().map(|n| n.id).collect::<Vec<_>>(), vec![3, 1]);
    assert!(center.store().contains(2));
    assert_eq!(center.cancel_channel("alpha"), Vec::new());

    let history = center.bus().history();
    assert_eq!(event_seqs(&history), vec![1, 2, 3, 4, 5]);
    assert_eq!(history[3].kind, NotifyEventKind::Canceled);
    assert_eq!(history[3].notification.id, 3);
    assert_eq!(history[4].kind, NotifyEventKind::Canceled);
    assert_eq!(history[4].notification.id, 1);
}

#[test]
fn center_bounded_bus_limit_is_configurable() {
    let center = NotificationCenter::with_defaults();
    assert_eq!(center.bus().capacity(), DEFAULT_HISTORY_CAPACITY);

    let mut small = NotificationCenter::new(2);
    for id in 1..=4 {
        small.post(Notification::new(id, "n", ""));
    }
    assert_eq!(event_seqs(&small.bus().history()), vec![3, 4]);
    assert_eq!(small.store().len(), 4);
    assert_eq!(small.bus().latest_seq(), 4);
}

// ------------------------------------------------------------------- ipc

#[test]
fn ipc_post_snapshot_cancel_round_trip() {
    let mut center = NotificationCenter::new(16);

    let request = NotifyRequest::Post(sample());
    let reply = center.handle_json(&request.to_json());
    let parsed = NotifyResponse::from_json(&reply).unwrap();
    assert_eq!(
        parsed,
        NotifyResponse::Post { id: 7, outcome: PostOutcome::Posted }
    );

    let reply = center.handle_json(&request.to_json());
    assert_eq!(
        NotifyResponse::from_json(&reply).unwrap(),
        NotifyResponse::Post { id: 7, outcome: PostOutcome::Unchanged }
    );

    let update = NotifyRequest::Post(Notification::new(7, "Download", "99%"));
    let reply = center.handle_json(&update.to_json());
    assert_eq!(
        NotifyResponse::from_json(&reply).unwrap(),
        NotifyResponse::Post { id: 7, outcome: PostOutcome::Updated }
    );

    let reply = center.handle_json(r#"{"op":"post","notification":{"id":8,"title":"Mail","channel":"mail"}}"#);
    let parsed = NotifyResponse::from_json(&reply).unwrap();
    assert_eq!(parsed, NotifyResponse::Post { id: 8, outcome: PostOutcome::Posted });

    let snapshot = center.handle(NotifyRequest::Snapshot);
    assert_eq!(
        snapshot,
        NotifyResponse::Snapshot {
            notifications: vec![Notification::new(8, "Mail", "").with_channel("mail"), Notification::new(7, "Download", "99%")],
        }
    );
    let snapshot_json = snapshot.to_json();
    assert_eq!(NotifyResponse::from_json(&snapshot_json).unwrap(), snapshot);

    // Cancel the existing id, then the same id again (not found).
    let cancel = center.handle(NotifyRequest::Cancel { id: 7 });
    let expected_removed = Notification::new(7, "Download", "99%");
    assert_eq!(
        cancel,
        NotifyResponse::Cancel { id: 7, notification: Some(expected_removed) }
    );
    let cancel_json = cancel.to_json();
    assert!(cancel_json.contains("\"canceled\":true"));
    assert_eq!(NotifyResponse::from_json(&cancel_json).unwrap(), cancel);

    let cancel_again = center.handle(NotifyRequest::Cancel { id: 7 });
    assert_eq!(cancel_again, NotifyResponse::Cancel { id: 7, notification: None });
    let cancel_again_json = cancel_again.to_json();
    assert!(cancel_again_json.contains("\"canceled\":false"));
    assert_eq!(NotifyResponse::from_json(&cancel_again_json).unwrap(), cancel_again);
}

#[test]
fn ipc_cancel_channel_and_history() {
    let mut center = NotificationCenter::new(8);
    center.post(Notification::new(1, "a", "").with_channel("alpha"));
    center.post(Notification::new(2, "b", "").with_channel("beta"));
    center.post(Notification::new(3, "c", "").with_channel("alpha"));

    let reply = center.handle_json(r#"{"op":"cancel_channel","channel":"alpha"}"#);
    let parsed = NotifyResponse::from_json(&reply).unwrap();
    assert_eq!(
        parsed,
        NotifyResponse::CancelChannel {
            channel: "alpha".into(),
            ids: vec![3, 1],
        }
    );
    assert!(reply.contains("\"count\":2"));
    assert_eq!(NotifyResponse::from_json(&reply).unwrap(), parsed);

    let history = center.handle(NotifyRequest::History { since: 2 });
    match &history {
        NotifyResponse::History { since, events } => {
            assert_eq!(*since, 2);
            assert_eq!(event_seqs(events), vec![3, 4, 5]);
            assert_eq!(
                events.iter().map(|e| e.kind).collect::<Vec<_>>(),
                vec![NotifyEventKind::Posted, NotifyEventKind::Canceled, NotifyEventKind::Canceled]
            );
        }
        other => panic!("unexpected response {other:?}"),
    }
    let history_json = history.to_json();
    assert_eq!(NotifyResponse::from_json(&history_json).unwrap(), history);

    // `since` defaults to 0 over JSON, returning the whole retained history.
    let line = r#"{"op":"history"}"#;
    let reply = center.handle_json(line);
    match NotifyResponse::from_json(&reply).unwrap() {
        NotifyResponse::History { since, events } => {
            assert_eq!(since, 0);
            assert_eq!(event_seqs(&events), vec![1, 2, 3, 4, 5]);
        }
        other => panic!("unexpected response {other:?}"),
    }
}

#[test]
fn ipc_invalid_requests_reply_with_error_json() {
    let mut center = NotificationCenter::new(4);
    for line in [
        "",
        "not json",
        "[]",
        r#"{"op":"bogus"}"#,
        r#"{"op":"post"}"#,
        r#"{"op":"post","notification":{}}"#,
        r#"{"op":"cancel"}"#,
        r#"{"op":"cancel","id":"x"}"#,
        r#"{"op":"cancel_channel"}"#,
        r#"{"op":"history","since":-1}"#,
        r#"{"op":"snapshot"}"#,
    ] {
        let reply = center.handle_json(line);
        let parsed = NotifyResponse::from_json(&reply).unwrap();
        if line == r#"{"op":"snapshot"}"# {
            assert_eq!(parsed, NotifyResponse::Snapshot { notifications: Vec::new() });
        } else {
            match parsed {
                NotifyResponse::Error { message } => {
                    assert!(!message.is_empty(), "empty error for {line:?}");
                }
                other => panic!("expected error response for {line:?}, got {other:?}"),
            }
        }
    }
    // Errors from failed requests leave the center untouched.
    assert!(center.store().is_empty());
    assert_eq!(center.bus().latest_seq(), 0);

    // An error response round-trips through JSON (including escaped text).
    let error = NotifyResponse::Error { message: "bad \"quote\"\nline".into() };
    assert_eq!(NotifyResponse::from_json(&error.to_json()).unwrap(), error);
}

#[test]
fn request_and_response_json_round_trip() {
    let requests = vec![
        NotifyRequest::Post(sample()),
        NotifyRequest::Cancel { id: -3 },
        NotifyRequest::CancelChannel { channel: "mail".into() },
        NotifyRequest::Snapshot,
        NotifyRequest::History { since: 0 },
        NotifyRequest::History { since: 42 },
    ];
    for request in &requests {
        assert_eq!(&NotifyRequest::from_json(&request.to_json()).unwrap(), request);
    }
    assert_eq!(requests[0].to_json(), "{\"op\":\"post\",\"notification\":".to_string() + &sample().to_json() + "}");
    assert_eq!(requests[1].to_json(), "{\"op\":\"cancel\",\"id\":-3}");
    assert_eq!(requests[3].to_json(), "{\"op\":\"snapshot\"}");
    assert!(NotifyRequest::from_json(r#"{"op":"history","since":null}"#).is_ok());

    let responses = vec![
        NotifyResponse::Post { id: 1, outcome: PostOutcome::Posted },
        NotifyResponse::Post { id: 2, outcome: PostOutcome::Updated },
        NotifyResponse::Post { id: 3, outcome: PostOutcome::Unchanged },
        NotifyResponse::Cancel { id: 4, notification: None },
        NotifyResponse::Cancel { id: 5, notification: Some(sample()) },
        NotifyResponse::CancelChannel { channel: "c".into(), ids: vec![1, 2] },
        NotifyResponse::Snapshot { notifications: vec![sample()] },
        NotifyResponse::History {
            since: 7,
            events: vec![NotifyEvent {
                seq: 8,
                kind: NotifyEventKind::Updated,
                notification: sample(),
            }],
        },
        NotifyResponse::Error { message: "nope".into() },
    ];
    for response in &responses {
        let json = response.to_json();
        assert_eq!(&NotifyResponse::from_json(&json).unwrap(), response);
    }

    // Malformed responses are rejected rather than guessed.
    assert!(matches!(
        NotifyResponse::from_json("{}"),
        Err(NotifyError::MissingField("ok"))
    ));
    assert!(matches!(
        NotifyResponse::from_json(r#"{"ok":true}"#),
        Err(NotifyError::MissingField("result"))
    ));
    assert!(matches!(
        NotifyResponse::from_json(r#"{"ok":true,"result":"post","id":1,"outcome":"weird"}"#),
        Err(NotifyError::InvalidField { field: "outcome", .. })
    ));
    assert!(matches!(
        NotifyResponse::from_json(r#"{"ok":true,"result":"unknown"}"#),
        Err(NotifyError::InvalidField { field: "result", .. })
    ));
}

#[test]
fn event_and_kind_json_round_trip() {
    let event = NotifyEvent {
        seq: 42,
        kind: NotifyEventKind::Canceled,
        notification: sample(),
    };
    let json = event.to_json();
    assert_eq!(
        json,
        "{\"seq\":42,\"kind\":\"canceled\",\"notification\":".to_string() + &sample().to_json() + "}"
    );
    assert_eq!(NotifyEvent::from_json(&json).unwrap(), event);

    for kind in [NotifyEventKind::Posted, NotifyEventKind::Updated, NotifyEventKind::Canceled] {
        assert_eq!(NotifyEventKind::parse(kind.as_str()), Some(kind));
    }
    assert_eq!(NotifyEventKind::parse("deleted"), None);

    assert!(matches!(
        NotifyEvent::from_json(r#"{"seq":1,"kind":"posted"}"#),
        Err(NotifyError::MissingField("notification"))
    ));
    assert!(matches!(
        NotifyEvent::from_json(r#"{"seq":-1,"kind":"posted","notification":{"id":1}}"#),
        Err(NotifyError::InvalidField { field: "seq", .. })
    ));
    assert!(matches!(
        NotifyEvent::from_json(r#"{"seq":1,"kind":"nope","notification":{"id":1}}"#),
        Err(NotifyError::InvalidField { field: "kind", .. })
    ));
}

#[test]
fn outcome_and_error_display() {
    for outcome in [PostOutcome::Posted, PostOutcome::Updated, PostOutcome::Unchanged] {
        assert_eq!(PostOutcome::parse(outcome.as_str()), Some(outcome));
    }
    assert_eq!(PostOutcome::parse("posted!"), None);
    assert_eq!(
        NotifyError::MissingField("id").to_string(),
        "missing required field `id`"
    );
    assert_eq!(
        NotifyError::Json("unexpected character at byte 0".into()).to_string(),
        "invalid JSON: unexpected character at byte 0"
    );
    assert_eq!(
        NotifyError::InvalidField { field: "id", message: "expected 32-bit integer".into() }.to_string(),
        "invalid field `id`: expected 32-bit integer"
    );
    let error: Box<dyn std::error::Error> = Box::new(NotifyError::MissingField("id"));
    assert!(error.to_string().contains("id"));
}
