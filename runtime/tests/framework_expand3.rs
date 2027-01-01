// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::android::STUB_DEX;
use minidex_runtime::dex::Dex;
use minidex_runtime::vm::Vm;

// Fixture source: tests/java_src/framework_expand3/FrameworkExpand3.java
// Build:
//   javac --release 8 -encoding UTF-8 -cp framework/android_stubs.jar \
//     -d build/fx3_classes tests/java_src/framework_expand3/FrameworkExpand3.java
//   java -cp "build/fx3_classes;framework/android_stubs.jar" FrameworkExpand3
//   jar cf build/fx3.jar -C build/fx3_classes .
//   java -Dcom.android.tools.r8.dexContainerExperiment=true \
//     -cp "C:\Users\rusel\.capy\work\build-tools\android-37.0\lib\d8.jar" \
//     com.android.tools.r8.D8 --min-api 37 --output build/fx3_dex build/fx3.jar
//   cp build/fx3_dex/classes.dex tests/fixtures/framework_expand3.dex
fn run_demo() -> String {
    let mut dexes = Dex::parse_container(STUB_DEX).expect("parse stub dex");
    let fixture = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/framework_expand3.dex"
    ))
    .unwrap();
    dexes.extend(Dex::parse_container(&fixture).expect("parse fixture dex"));
    let mut out: Vec<u8> = Vec::new();
    {
        let mut vm = Vm::new(dexes, &mut out);
        vm.run_main("LFrameworkExpand3;").expect("run FrameworkExpand3");
    }
    String::from_utf8(out).unwrap()
}

#[test]
fn framework_expand3_matches_jvm() {
    let expected = r###"true
true
true
minidex.app
1080x1920
2
320
2
320:320
800x600:240:1
1080x1920
1080x1920
false
true
true
0
0
0
0
true
true
Main
1
true
true
true
true
true
Changed
false
true
true
false
false
false
true
Hello
false
Confirm
Proceed?
Yes
No
true
true
1:-1
true
2:-2
false
true
Quick
Body
false
-1:-2
true
received:v
1
2
true
false
a.b.C
d.e.F
true
1
true
cat.one
0
false
0
true
true
true
true
3
beta
2
true
false
alpha
true
gamma
4
2
-1
3
gamma
0
true
3
item2
0
0
1
false
false
0
true
0
-1
1
hello world!
2147483647
1
2147483647
4
true
true
END
seq
42
99
6
service-create
service-start:5:true
1
1
"###;
    assert_eq!(run_demo(), expected);
}
