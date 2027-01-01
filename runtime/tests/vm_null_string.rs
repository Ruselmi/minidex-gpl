// SPDX-License-Identifier: GPL-3.0-or-later
//! JVM-parity fixture for null references in the VM's string conversions
//! (`String.valueOf`, `String.concat`, string concatenation, builder
//! `append(Object)`, `String.format %s`, and `PrintStream.println(Object)`).
//! Expected output is recorded from the JVM in
//! `tests/java_src/vm_null_string/NullString.expected`.

use minidex_runtime::android::STUB_DEX;
use minidex_runtime::dex::Dex;
use minidex_runtime::vm::Vm;

fn run_fixture() -> String {
    let mut dexes = Dex::parse_container(STUB_DEX).expect("parse stub dex");
    let bytes = std::fs::read(format!(
        "{}/tests/fixtures/vm_null_string.dex",
        env!("CARGO_MANIFEST_DIR")
    ))
    .expect("read vm_null_string.dex");
    dexes.extend(Dex::parse_container(&bytes).expect("parse fixture dex"));
    let mut out: Vec<u8> = Vec::new();
    {
        let mut vm = Vm::new(dexes, &mut out);
        vm.run_main("LNullString;").unwrap();
    }
    String::from_utf8(out).unwrap()
}

fn expected() -> String {
    std::fs::read_to_string(format!(
        "{}/tests/java_src/vm_null_string/NullString.expected",
        env!("CARGO_MANIFEST_DIR")
    ))
    .expect("read NullString.expected")
    .replace("\r\n", "\n")
}

#[test]
fn null_string_conversions_match_jvm() {
    assert_eq!(run_fixture(), expected());
}
