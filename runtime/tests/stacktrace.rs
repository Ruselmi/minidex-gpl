// SPDX-License-Identifier: GPL-3.0-or-later
//! Stack trace natives: Throwable.getStackTrace/printStackTrace,
//! Thread.getStackTrace and StackTraceElement accessors.
//!
//! Fixture source: tests/java_src/stacktrace/StackTrace.java

use minidex_runtime::dex::Dex;
use minidex_runtime::vm::Vm;

fn run() -> String {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/stacktrace.dex"
    ))
    .unwrap();
    let dexes = Dex::parse_container(&bytes).unwrap();
    let mut out: Vec<u8> = Vec::new();
    {
        let mut vm = Vm::new(dexes, &mut out);
        vm.run_main("LStackTrace;").unwrap();
    }
    String::from_utf8(out).unwrap()
}

const TRACE_BODY: &str = "\
java.lang.IllegalStateException: boom
\tat StackTrace.level3(Unknown Source)
\tat StackTrace.level2(Unknown Source)
\tat StackTrace.level1(Unknown Source)
\tat StackTrace.main(Unknown Source)
";

#[test]
fn throwable_stack_trace_and_print() {
    let out = run();
    for line in [
        "caught=true",
        "trace_ok=true",
        "trace_frames=4",
        "first=StackTrace.level3",
        "line=-1",
        "element=StackTrace.level3(Unknown Source)",
        "current_ok=true",
        "current_frames=1",
        "fresh_ok=true",
        "fresh_frames=0",
    ] {
        assert!(
            out.lines().any(|l| l == line),
            "missing expected line {line:?}\nfull output:\n{out}"
        );
    }
    assert_eq!(
        out.matches(TRACE_BODY).count(),
        2,
        "expected printStackTrace() and printStackTrace(System.out) to emit the frame list\nfull output:\n{out}"
    );
    assert!(out.contains("--printstream--\njava.lang.IllegalStateException: boom"));
}
