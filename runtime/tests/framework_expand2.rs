// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::android::STUB_DEX;
use minidex_runtime::dex::Dex;
use minidex_runtime::vm::Vm;

// Fixture source: tests/java_src/framework_expand2/FrameworkExpand2.java
// Build:
//   javac --release 8 -encoding UTF-8 -cp framework/android_stubs.jar \
//     -d build/fx2_classes tests/java_src/framework_expand2/FrameworkExpand2.java
//   java -cp "build/fx2_classes;framework/android_stubs.jar" FrameworkExpand2
//   jar cf build/fx2.jar -C build/fx2_classes .
//   java -Dcom.android.tools.r8.dexContainerExperiment=true \
//     -cp "C:\Users\rusel\.capy\work\build-tools\android-37.0\lib\d8.jar" \
//     com.android.tools.r8.D8 --min-api 37 --output build/fx2_dex build/fx2.jar
//   cp build/fx2_dex/classes.dex tests/fixtures/framework_expand2.dex
fn run_demo() -> String {
    let mut dexes = Dex::parse_container(STUB_DEX).expect("parse stub dex");
    let fixture = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/framework_expand2.dex"
    ))
    .unwrap();
    dexes.extend(Dex::parse_container(&fixture).expect("parse fixture dex"));
    let mut out: Vec<u8> = Vec::new();
    {
        let mut vm = Vm::new(dexes, &mut out);
        if let Err(e) = vm.run_main("LFrameworkExpand2;") {
            eprintln!("PARTIAL OUTPUT:
{}", String::from_utf8_lossy(&out));
            panic!("run FrameworkExpand2: {e:?}");
        }
    }
    String::from_utf8(out).unwrap()
}

#[test]
fn framework_expand2_matches_jvm() {
    let expected = r###"-1
-2
100x200
100x200
1,2,3,4
true
true
100
1
50x60
17
51
85
0
3
4
alpha
beta
true
30
77
10
40
123
true
false
false
true
0
true
5
1
2
2:320
800x1280
minidex
42
9876543210
true
fallback
-1
2
5
true
false
false
4
minidex
true
false
v
true
mounted
true
0
false
0
data
0
hello world
11
h
helloworld
hello thereworld
hi thereworld
0
seed7
7
-1
3
true
2
99
1
1
4x5
4
287454020
0
false
true
true
5
3x2
true
none
-1
true
minidex
42
123456789012
15
true
true
false
flag
5
false
-1
0
none
false
none
file.txt
false
false
0
false
relative.txt
relative.txt
true
false
relative.txt
b
c
true
false
true
16
0:16:16
5
11
true
0:5:5
16909060
127
0
false
0:16
168496141
true
4
16909060
4
9
265
3:0
4
2
10:20
1234567890123
8:9:0
"###;
    assert_eq!(run_demo(), expected);
}
