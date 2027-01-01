// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::android::STUB_DEX;
use minidex_runtime::dex::Dex;
use minidex_runtime::vm::Vm;

// Fixture source: tests/java_src/framework_expand6/FrameworkExpand6.java
// Build:
//   javac --release 8 -encoding UTF-8 -cp framework/android_stubs.jar \
//     -d build/fx6_classes tests/java_src/framework_expand6/FrameworkExpand6.java
//   java -cp "build/fx6_classes;framework/android_stubs.jar" FrameworkExpand6
//   jar cf build/fx6.jar -C build/fx6_classes .
//   java -Dcom.android.tools.r8.dexContainerExperiment=true \
//     -cp "C:\Users\rusel\.capy\work\build-tools\android-37.0\lib\d8.jar" \
//     com.android.tools.r8.D8 --min-api 37 --output build/fx6_dex build/fx6.jar
//   cp build/fx6_dex/classes.dex tests/fixtures/framework_expand6.dex
fn run_demo() -> String {
    let mut dexes = Dex::parse_container(STUB_DEX).expect("parse stub dex");
    let fixture = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/framework_expand6.dex"
    ))
    .unwrap();
    dexes.extend(Dex::parse_container(&fixture).expect("parse fixture dex"));
    let mut out: Vec<u8> = Vec::new();
    {
        let mut vm = Vm::new(dexes, &mut out);
        vm.run_main("LFrameworkExpand6;").expect("run FrameworkExpand6");
    }
    String::from_utf8(out).unwrap()
}

#[test]
fn framework_expand6_matches_jvm() {
    let expected = r###"-15654349
false
true
-65536
-16711936
-16711936
-16711936
-2130771968
true
true
false
true
false
2
abc
x-y-z
p:q
3:b
bcd
false
0
true
0
true
0
0
minidex/minidex/test-keys
arm64-v8a/unknown/minidex
1:arm64-v8a
37:17
37:33
310:260:3:3
1:160
1.0
32:2
310:260
0:0
100x50 g=17 m=4
1.5
17:100
1.5
20
2.5
30x40 g=5
true
100,50
true
1:1
30x40
200x100
0.5
2.0
3.0
seven:true
desc
true
0:0
3
50
1
true
0.25
9.0
500
true
0
false
0
0
0
true
42
-16777216
true
false
true
true
pkg.orig
1:0:0
/lib:true
true:false:30817
4.0
6.0
2.0
3.0
false
16:7
4.0
3.0
hello
-16711165
-16711165
20.0
true
1
5
1
2.0
1.5
4
end
"###;
    assert_eq!(run_demo(), expected);
}
