// SPDX-License-Identifier: GPL-3.0-or-later
//! JVM-parity fixture for `toString()` dispatch in the native string
//! conversions of `src/natives_java.rs` (String.format %s, String.join,
//! StringBuilder.append, Pattern input). Expected output is recorded from the
//! JVM in tests/java_src/natives_tostring/NativesToString.expected.

use minidex_runtime::dex::Dex;
use minidex_runtime::vm::Vm;

fn run_fixture() -> String {
    let bytes = std::fs::read(format!(
        "{}/tests/fixtures/natives_tostring.dex",
        env!("CARGO_MANIFEST_DIR")
    ))
    .expect("read natives_tostring.dex");
    let dexes = Dex::parse_container(&bytes).expect("parse fixture dex");
    let mut out: Vec<u8> = Vec::new();
    {
        let mut vm = Vm::new(dexes, &mut out);
        vm.run_main("LNativesToString;").unwrap();
    }
    String::from_utf8(out).unwrap()
}

fn expected() -> String {
    std::fs::read_to_string(format!(
        "{}/tests/java_src/natives_tostring/NativesToString.expected",
        env!("CARGO_MANIFEST_DIR")
    ))
    .expect("read NativesToString.expected")
    .replace("\r\n", "\n")
}

#[test]
fn natives_tostring_dispatch_matches_jvm() {
    assert_eq!(run_fixture(), expected());
}
