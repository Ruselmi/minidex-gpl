// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::dex::Dex;
use minidex_runtime::vm::Vm;

// Fixture source: tests/java_src/vmfield/VmField.java
// Expected output is the stdout of the same fixture run on a JVM:
//   javac --release 8 -encoding UTF-8 -d classes tests/java_src/vmfield/VmField.java
//   java -cp classes VmField
//   jar cf fixture.jar -C classes .
//   java -Dcom.android.tools.r8.dexContainerExperiment=true \
//     -cp "C:\Users\rusel\.capy\work\build-tools\android-37.0\lib\d8.jar" \
//     com.android.tools.r8.D8 --min-api 37 --output dex fixture.jar
const EXPECTED: &str = "\
base init:base:4:base-ctor:11:true:0:true
sub init:sub:4:base-ctor
sub direct:sub:10:sub10
sub super get:10:sub10:22:false
sub setter:sub:31:setter-s:31:setter-s
sub bump:36:36
sub bump2:136:141
poly:sub:44:poly:44
other init:other:4:base-ctor
other direct:other:77:other:77:other
other setter:88:88
shadow init:100:shadow:4:base-ctor
shadow mut:111:shadow-mut:4:base-ctor
shadow super set:111:55
shadow base read:55:base-ctor
shadow base write:111:66
static init:5:static-base
static sub:7:sub-static:7:sub-static
static other:17:other-static:17
new sub:128:base-ctor:11
fresh:4:base-ctor:other:4:base-ctor
";

fn load_fixture() -> Vec<u8> {
    std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/vmfield.dex"
    ))
    .unwrap()
}

fn run_main() -> String {
    let dexes = Dex::parse_container(&load_fixture()).unwrap();
    let mut out: Vec<u8> = Vec::new();
    {
        let mut vm = Vm::new(dexes, &mut out);
        vm.run_main("LVmField;").unwrap();
    }
    String::from_utf8(out).unwrap()
}

#[test]
fn inherited_field_access_matches_jvm() {
    assert_eq!(run_main(), EXPECTED);
}
