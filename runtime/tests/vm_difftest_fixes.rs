// SPDX-License-Identifier: GPL-3.0-or-later
//! Regression tests for the divergences tracked in `notes/difftest.md` and
//! fixed in `src/vm.rs`: `toString()` dispatch during object-to-string
//! conversion, Java-compatible float/double text formatting, and JVM-style
//! detail messages on VM-generated exceptions.
//!
//! Each case reuses the differential-test fixture built by
//! `scripts/difftest.py`; the expected text is the recorded JVM output in
//! `tests/java_src/difftest/<Case>.expected`.

use minidex_runtime::android::STUB_DEX;
use minidex_runtime::dex::Dex;
use minidex_runtime::vm::Vm;

fn run(case: &str, class: &str) -> String {
    let mut dexes = Dex::parse_container(STUB_DEX).expect("parse stub dex");
    let fixture = format!(
        "{}/tests/fixtures/difftest_{}.dex",
        env!("CARGO_MANIFEST_DIR"),
        case.to_lowercase()
    );
    let bytes = std::fs::read(&fixture).unwrap_or_else(|e| panic!("read {fixture}: {e}"));
    dexes.extend(Dex::parse_container(&bytes).expect("parse fixture dex"));
    let mut out: Vec<u8> = Vec::new();
    {
        let mut vm = Vm::new(dexes, &mut out);
        vm.run_main(class)
            .unwrap_or_else(|e| panic!("run {class}: {e}"));
    }
    String::from_utf8(out).unwrap()
}

fn expected(case: &str) -> String {
    let path = format!(
        "{}/tests/java_src/difftest/{}.expected",
        env!("CARGO_MANIFEST_DIR"),
        case
    );
    std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("read {path}: {e}"))
        .replace("\r\n", "\n")
}

#[test]
fn boxed_and_user_tostring_dispatch_matches_jvm() {
    assert_eq!(
        run("BugBoxedToString", "LBugBoxedToString;"),
        expected("BugBoxedToString")
    );
}

#[test]
fn double_and_float_text_formatting_matches_jvm() {
    assert_eq!(
        run("BugDoubleFormat", "LBugDoubleFormat;"),
        expected("BugDoubleFormat")
    );
}

#[test]
fn arithmetic_and_bounds_exception_messages_match_jvm() {
    let out = run("BugExceptionMessage", "LBugExceptionMessage;");
    let exp = expected("BugExceptionMessage");
    let got: Vec<&str> = out.lines().collect();
    let want: Vec<&str> = exp.lines().collect();
    assert_eq!(
        got.first().copied(),
        want.first().copied(),
        "ArithmeticException message (got: {out:?})"
    );
    assert_eq!(
        got.get(1).copied(),
        want.get(1).copied(),
        "ArrayIndexOutOfBoundsException message (got: {out:?})"
    );
}

#[test]
fn null_pointer_message_is_descriptive() {
    let out = run("BugExceptionMessage", "LBugExceptionMessage;");
    let line = out.lines().nth(2).unwrap_or("");
    assert!(
        line.starts_with("npe=Cannot invoke \"Object.toString()\" because "),
        "unexpected NPE line: {line:?}"
    );
    assert!(
        line.ends_with(" is null"),
        "unexpected NPE line: {line:?}"
    );
}
