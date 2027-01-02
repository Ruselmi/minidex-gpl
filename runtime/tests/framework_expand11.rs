// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::android::STUB_DEX;
use minidex_runtime::dex::Dex;
use minidex_runtime::vm::Vm;

// Fixture source: tests/java_src/framework_expand11/FrameworkExpand11.java
// Build:
//   javac --release 8 -encoding UTF-8 -cp framework/android_stubs.jar \
//     -d build/fx11_classes tests/java_src/framework_expand11/FrameworkExpand11.java
//   java -cp "build/fx11_classes;framework/android_stubs.jar" FrameworkExpand11
//   jar cf build/fx11.jar -C build/fx11_classes .
//   java -Dcom.android.tools.r8.dexContainerExperiment=true \
//     -cp "C:\Users\rusel\.capy\work\build-tools\android-37.0\lib\d8.jar" \
//     com.android.tools.r8.D8 --min-api 37 --output build/fx11_dex build/fx11.jar
//   cp build/fx11_dex/classes.dex tests/fixtures/framework_expand11.dex
fn run_demo() -> String {
    let mut dexes = Dex::parse_container(STUB_DEX).expect("parse stub dex");
    let fixture = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/framework_expand11.dex"
    ))
    .unwrap();
    dexes.extend(Dex::parse_container(&fixture).expect("parse fixture dex"));
    let mut out: Vec<u8> = Vec::new();
    {
        let mut vm = Vm::new(dexes, &mut out);
        vm.run_main("LFrameworkExpand11;").expect("run FrameworkExpand11");
    }
    String::from_utf8(out).unwrap()
}

#[test]
fn framework_expand11_matches_jvm() {
    let expected = r###"rv
0
true
0
false
0
3
-1
false
false
false
false
false
false
0
false
false
true
true
false
false
false
0
0
true
true
false
0
false
0
false
0
true
true
true
"###;
    let expected = expected.replace("\r\n", "\n");
    assert_eq!(run_demo().replace("\r\n", "\n"), expected);
}
