// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::android::STUB_DEX;
use minidex_runtime::dex::Dex;
use minidex_runtime::vm::Vm;

// Fixture source: tests/java_src/ui_framework_next/UiFrameworkNext.java
// Build:
//   javac --release 8 -encoding UTF-8 -cp framework/android_stubs.jar \
//     -d build/uin_classes tests/java_src/ui_framework_next/UiFrameworkNext.java
//   java -cp "build/uin_classes;framework/android_stubs.jar" UiFrameworkNext
//   jar cf build/uin.jar -C build/uin_classes .
//   java -Dcom.android.tools.r8.dexContainerExperiment=true \
//     -cp "C:\Users\rusel\.capy\work\build-tools\android-37.0\lib\d8.jar" \
//     com.android.tools.r8.D8 --min-api 37 --output build/uin_dex build/uin.jar
//   cp build/uin_dex/classes.dex tests/fixtures/ui_framework_next.dex
fn run_demo() -> String {
    let mut dexes = Dex::parse_container(STUB_DEX).expect("parse stub dex");
    let fixture = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/ui_framework_next.dex"
    ))
    .unwrap();
    dexes.extend(Dex::parse_container(&fixture).expect("parse fixture dex"));
    let mut out: Vec<u8> = Vec::new();
    {
        let mut vm = Vm::new(dexes, &mut out);
        vm.run_main("LUiFrameworkNext;").expect("run UiFrameworkNext");
    }
    String::from_utf8(out).unwrap()
}

#[test]
fn ui_framework_next_matches_jvm() {
    let expected = r###"8193:6:name
hello world:11:11
0:11
true
8193:6:6:name:0:11
true
replaced:8
aced|
true
ep
ced:0
ce+d
true
ced
true
6
true:true:true
true:false
3
200x120
3:3
1
true
b
0:2
0:40:80
click 1
true:true
6:3
3:b
c
3:2
0:0
true:1
0
false
4
0,0,100,40
100,0,200,40
0,40,100,80
2:2
50,0,150,30
50,35,150,55
260,180,300,200
115,20,195,50
false:true
-65536:0
2.0,2.0,10.0,10.0
-16711936:0
true
-16776961:0
-1:-16711681:-65281:-16777216
true
2x2:image/png
2x2:ffff0000:ff00ff00:ff0000ff:ffffffff
2x2:ffff0000:ff00ff00:ff0000ff:ffffffff
1x1:ffff0000
true:2
true
done
"###;
    let expected = expected.replace("\r\n", "\n");
    assert_eq!(run_demo().replace("\r\n", "\n"), expected);
}
