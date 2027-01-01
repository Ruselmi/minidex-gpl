// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::android::STUB_DEX;
use minidex_runtime::dex::Dex;
use minidex_runtime::vm::Vm;

// Fixture source: tests/java_src/framework_expand/FrameworkExpand.java
// Build:
//   javac --release 8 -encoding UTF-8 -cp framework/android_stubs.jar //     -d build/fx_classes tests/java_src/framework_expand/FrameworkExpand.java
//   java -cp "build/fx_classes;framework/android_stubs.jar" FrameworkExpand
//   jar cf build/fx.jar -C build/fx_classes .
//   java -Dcom.android.tools.r8.dexContainerExperiment=true //     -cp "C:\Users\rusel\.capy\work\build-tools\android-37.0\lib\d8.jar" //     com.android.tools.r8.D8 --min-api 37 --output build/fx_dex build/fx.jar
//   cp build/fx_dex/classes.dex tests/fixtures/framework_expand.dex
fn run_demo() -> String {
    let mut dexes = Dex::parse_container(STUB_DEX).expect("parse stub dex");
    let fixture = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/framework_expand.dex"
    ))
    .unwrap();
    dexes.extend(Dex::parse_container(&fixture).expect("parse fixture dex"));
    let mut out: Vec<u8> = Vec::new();
    {
        let mut vm = Vm::new(dexes, &mut out);
        vm.run_main("LFrameworkExpand;").expect("run FrameworkExpand");
    }
    String::from_utf8(out).unwrap()
}

#[test]
fn framework_expand_matches_jvm() {
    let expected = r###"true
true
two
two
four
false
true
five
start
0
1
1
2
1
6
6
9
true
false
7
100
99
false
true
true
true
false
false
true
true
true
false
2
true
false
true
false
1
21
4:4
true
false
3
true
3
true
false
true
2
2:4
k=10
10
11
11
true
true
true
minidex
42
true
true
false

fallback
minidex
-1
42
{"name":"minidex","count":42,"flag":true,"big":1234567890123,"quote":"a\"b"}
5
missing-int
3
a
7
minidex
["a",7,{"name":"minidex","count":42,"flag":true,"big":1234567890123,"quote":"a\"b"}]
hello
42
-5
9876543210
true
false
2:xy
true
false
5
false
43
false
4
1,2,30,40
29x38
5,6,15,26
10x20
true
false
6,7,16,27
true
Rect(5, 6 - 15, 26)
0
true
7
10x20
128
true
false
-1
128
"###;
    assert_eq!(run_demo(), expected);
}
