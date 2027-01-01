// SPDX-License-Identifier: GPL-3.0-or-later
//! JVM-parity fixture for the natives/java gaps tracked in
//! notes/natives-difftest-fixes.md (difftest probes 4, 6, 7, 8 and the
//! "other missing methods" list). Expected output is recorded from the JVM in
//! tests/java_src/natives_difftest/NativesDifftestFixes.expected.

use minidex_runtime::dex::Dex;
use minidex_runtime::vm::Vm;

// Deliberately runs without the framework stub dex: the bundled
// java.util.Arrays stub (framework/src) shadows this native with a `return
// null` body, so only an unshadowed class lets the native be exercised here.
fn run_fixture() -> String {
    let bytes = std::fs::read(format!(
        "{}/tests/fixtures/natives_difftest.dex",
        env!("CARGO_MANIFEST_DIR")
    ))
    .expect("read natives_difftest.dex");
    let dexes = Dex::parse_container(&bytes).expect("parse fixture dex");
    let mut out: Vec<u8> = Vec::new();
    {
        let mut vm = Vm::new(dexes, &mut out);
        vm.run_main("LNativesDifftestFixes;").unwrap();
    }
    String::from_utf8(out).unwrap()
}

fn expected() -> String {
    std::fs::read_to_string(format!(
        "{}/tests/java_src/natives_difftest/NativesDifftestFixes.expected",
        env!("CARGO_MANIFEST_DIR")
    ))
    .expect("read NativesDifftestFixes.expected")
    .replace("\r\n", "\n")
}

#[test]
fn natives_difftest_fixes_match_jvm() {
    let actual = run_fixture();
    let expected = expected();
    if actual != expected {
        let al: Vec<&str> = actual.split('\n').collect();
        let el: Vec<&str> = expected.split('\n').collect();
        for i in 0..al.len().max(el.len()) {
            let a = al.get(i).copied().unwrap_or("<missing>");
            let e = el.get(i).copied().unwrap_or("<missing>");
            if a != e {
                panic!(
                    "JVM parity mismatch at line {}: jvm={:?} vm={:?}",
                    i + 1,
                    e,
                    a
                );
            }
        }
        panic!("JVM parity mismatch");
    }
}
