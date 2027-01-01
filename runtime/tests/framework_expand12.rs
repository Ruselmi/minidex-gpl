// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::android::STUB_DEX;
use minidex_runtime::dex::Dex;
use minidex_runtime::vm::Vm;

// Fixture source: tests/java_src/framework_expand12/FrameworkExpand12.java
// Build:
//   javac --release 8 -encoding UTF-8 -cp framework/android_stubs.jar \
//     -d build/fx12_classes tests/java_src/framework_expand12/FrameworkExpand12.java
//   java -cp "build/fx12_classes" FrameworkExpand12
//   jar cf build/fx12.jar -C build/fx12_classes .
//   java -Dcom.android.tools.r8.dexContainerExperiment=true \
//     -cp "C:\Users\rusel\.capy\work\build-tools\android-37.0\lib\d8.jar" \
//     com.android.tools.r8.D8 --min-api 37 --output build/fx12_dex build/fx12.jar
//   cp build/fx12_dex/classes.dex tests/fixtures/framework_expand12.dex
fn run_demo() -> String {
    let mut dexes = Dex::parse_container(STUB_DEX).expect("parse stub dex");
    let fixture = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/framework_expand12.dex"
    ))
    .unwrap();
    dexes.extend(Dex::parse_container(&fixture).expect("parse fixture dex"));
    let mut out: Vec<u8> = Vec::new();
    {
        let mut vm = Vm::new(dexes, &mut out);
        vm.run_main("LFrameworkExpand12;").expect("run FrameworkExpand12");
    }
    String::from_utf8(out).unwrap()
}

#[test]
fn framework_expand12_matches_jvm() {
    let expected = r###"bac
[b, a, c]
[20, 1, 3]
[b=20, a=1, c=3]
3:1:true
[b, c, a]
true
[y, z, x]
[c, a, b]
3:true
[c, b]
2
[[1, 2], [3, 4]]
[x, null, [7]]
5
-12
127
300
12
true
4.00
-1.00
3.750
0
2:3
1.5
1.5
7
0
42
2
1,2
8
HALF_UP
3
a1b
b1a
5
nameci
true
v
true
npe
uoe
ioobe
ae
se
as
caught:thrown
error:err
"###;
    let expected = expected.replace("\r\n", "\n");
    assert_eq!(run_demo().replace("\r\n", "\n"), expected);
}
