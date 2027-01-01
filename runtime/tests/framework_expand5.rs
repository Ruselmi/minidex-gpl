// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::android::STUB_DEX;
use minidex_runtime::dex::Dex;
use minidex_runtime::vm::Vm;

// Fixture source: tests/java_src/framework_expand5/FrameworkExpand5.java
// Build:
//   javac --release 8 -encoding UTF-8 -cp framework/android_stubs.jar \
//     -d build/fx5_classes tests/java_src/framework_expand5/FrameworkExpand5.java
//   java -cp "build/fx5_classes;framework/android_stubs.jar" FrameworkExpand5
//   jar cf build/fx5.jar -C build/fx5_classes .
//   java -Dcom.android.tools.r8.dexContainerExperiment=true \
//     -cp "C:\Users\rusel\.capy\work\build-tools\android-37.0\lib\d8.jar" \
//     com.android.tools.r8.D8 --min-api 37 --output build/fx5_dex build/fx5.jar
//   cp build/fx5_dex/classes.dex tests/fixtures/framework_expand5.dex
fn run_demo() -> String {
    let mut dexes = Dex::parse_container(STUB_DEX).expect("parse stub dex");
    let fixture = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/framework_expand5.dex"
    ))
    .unwrap();
    dexes.extend(Dex::parse_container(&fixture).expect("parse fixture dex"));
    let mut out: Vec<u8> = Vec::new();
    {
        let mut vm = Vm::new(dexes, &mut out);
        vm.run_main("LFrameworkExpand5;").expect("run FrameworkExpand5");
    }
    String::from_utf8(out).unwrap()
}

#[test]
fn framework_expand5_matches_jvm() {
    let expected = r###"true
true
true
true
true
true
true
true
true
true
true
true
true
true
true
true
true
true
true
true
true
true
1
true
1
true
minidex.app
true
true
true
true
1
true
true
false
true
false
false
true
true
true
true
1
1
1
1
true
false
1:1:1
0
0
0
0
7
42
true
true
42
true
100:50
1
true
3
9
true
0
false
true
false
1
true
5
7
true
true
true
Title
true
false
false
false
false
false
true
false
true
end
"###;
    assert_eq!(run_demo(), expected);
}
