// SPDX-License-Identifier: GPL-3.0-or-later
//! Integration coverage for `anr_trace`: exception formatting from VM method
//! keys, cause chains, thread dumps, watchdog ANR detection and trace files.

use minidex_runtime::anr_trace::*;
use std::time::Duration;

fn stack_from_keys(keys: &[&str], file: &str, line_base: i32) -> Vec<FrameInfo> {
    keys.iter()
        .enumerate()
        .map(|(i, key)| {
            FrameInfo::from_method_key(key)
                .with_file(file)
                .with_line(line_base + i as i32)
        })
        .collect()
}

#[test]
fn exception_from_vm_frames_with_cause_chain() {
    let cause = ThrowableTrace::new("Ljava/io/IOException;", Some("socket\nclosed")).with_frames(
        stack_from_keys(
            &[
                "Lcom/example/net/Socket;->read()V",
                "Lcom/example/net/Client;->fetch()V",
                "Lcom/example/app/Main;->run()V",
            ],
            "Socket.java",
            10,
        ),
    );
    let top = ThrowableTrace::new("Ljava/lang/RuntimeException;", Some("request failed"))
        .with_frames(stack_from_keys(
            &[
                "Lcom/example/app/Service;->load()V",
                "Lcom/example/app/Main;->run()V",
            ],
            "Service.java",
            40,
        ))
        .with_cause(cause);

    let text = format_exception(&top, &TraceLimits::default());
    assert_eq!(
        text,
        concat!(
            "java.lang.RuntimeException: request failed\n",
            "\tat com.example.app.Service.load(Service.java:40)\n",
            "\tat com.example.app.Main.run(Service.java:41)\n",
            "Caused by: java.io.IOException: socket\\nclosed\n",
            "\tat com.example.net.Socket.read(Socket.java:10)\n",
            "\tat com.example.net.Client.fetch(Socket.java:11)\n",
            "\tat com.example.app.Main.run(Socket.java:12)\n",
        )
    );
}

#[test]
fn anr_flow_watchdog_dump_and_file() {
    let mut watchdog = AnrWatchdog::new(Duration::from_millis(4000));
    let start = Duration::from_secs(100);
    watchdog.start(start);
    // Main thread handles messages for a while: no ANR.
    for step in 1..=10u64 {
        watchdog.heartbeat(start + Duration::from_millis(step * 1000));
        assert!(watchdog.poll(start + Duration::from_millis(step * 1000 + 3000)).is_none());
    }
    let last = start + Duration::from_secs(10);
    // Now the main thread stalls inside a binder call.
    let event = watchdog
        .poll(last + Duration::from_millis(4500))
        .expect("ANR should fire after the timeout");
    assert_eq!(event.kind, AnrKind::MainThreadBlocked);
    assert_eq!(event.blocked_for, Duration::from_millis(4500));
    assert!(watchdog.poll(last + Duration::from_millis(9000)).is_none());
    assert_eq!(watchdog.anr_count(), 1);

    let dump = ThreadDump::new(4242, "com.example.app", "2027-01-02 15:56:24")
        .with_thread(
            ThreadTrace::new("main", 1, ThreadState::Blocked)
                .with_frames(stack_from_keys(
                    &[
                        "Lcom/example/Foo;->bar(I)V",
                        "Lcom/example/Foo;->foo()V",
                        "Lcom/example/app/Main;->main([Ljava/lang/String;)V",
                    ],
                    "Foo.java",
                    7,
                ))
                .with_lock(
                    HeldLock::new(LockAction::WaitingToLock, "0x0a1b2c", "java.lang.Object")
                        .held_by(2),
                ),
        )
        .with_thread(ThreadTrace::new("RenderThread", 2, ThreadState::Runnable).with_daemon(true));
    assert!(dump.main_thread_blocked());

    let report = AnrReport {
        reason: "Input dispatching timed out".into(),
        main_blocked_ms: event.blocked_for.as_millis() as u64,
        exception: Some(
            ThrowableTrace::new("Ljava/lang/IllegalStateException;", Some("stuck in bar"))
                .with_frames(stack_from_keys(
                    &["Lcom/example/Foo;->bar(I)V"],
                    "Foo.java",
                    7,
                )),
        ),
        dump,
    };
    let limits = TraceLimits::default();
    let rendered = report.render(&limits);
    assert!(rendered.contains("ANR in com.example.app (pid 4242)\n"));
    assert!(rendered.contains("Main thread blocked for: 4500 ms\n"));
    assert!(rendered.contains("java.lang.IllegalStateException: stuck in bar\n"));
    assert!(rendered.contains("  - waiting to lock <0x0a1b2c> (a java.lang.Object) held by tid 2\n"));
    assert!(rendered.contains("\"RenderThread\" prio=5 tid=2 Runnable\n"));
    assert!(rendered.contains("----- end 4242 -----\n"));

    // Write the report into a temp dir; a tight byte budget truncates cleanly.
    let dir = std::env::temp_dir().join(format!(
        "anr_trace_it_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let full = write_anr_trace(&dir, 4242, 1_700_000_000_000, &rendered, 1 << 20).unwrap();
    assert_eq!(std::fs::read_to_string(&full).unwrap(), rendered);
    let small = write_anr_trace(&dir, 4242, 1_700_000_000_001, &rendered, 300).unwrap();
    let small_data = std::fs::read_to_string(&small).unwrap();
    assert!(small_data.len() <= 300);
    assert!(small_data.contains("trace truncated:"));
    let _ = std::fs::remove_dir_all(&dir);
}
