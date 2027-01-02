// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::android::STUB_DEX;
use minidex_runtime::dex::Dex;
use minidex_runtime::vm::Vm;

// Fixture source: tests/java_src/androidx_compat/AndroidxCompat.java
// Build:
//   javac --release 8 -encoding UTF-8 -cp framework/android_stubs.jar \
//     -d build/axt_classes tests/java_src/androidx_compat/AndroidxCompat.java
//   java -cp "build/axt_classes;framework/android_stubs.jar" AndroidxCompat
//   jar cf build/axt.jar -C build/axt_classes .
//   java -Dcom.android.tools.r8.dexContainerExperiment=true \
//     -cp "C:\Users\rusel\.capy\work\build-tools\android-37.0\lib\d8.jar" \
//     com.android.tools.r8.D8 --min-api 37 --output build/axt_dex build/axt.jar
//   cp build/axt_dex/classes.dex tests/fixtures/androidx_compat.dex
fn run_demo() -> String {
    let mut dexes = Dex::parse_container(STUB_DEX).expect("parse stub dex");
    let fixture = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/androidx_compat.dex"
    ))
    .unwrap();
    dexes.extend(Dex::parse_container(&fixture).expect("parse fixture dex"));
    let mut out: Vec<u8> = Vec::new();
    {
        let mut vm = Vm::new(dexes, &mut out);
        vm.run_main("LAndroidxCompat;").expect("run AndroidxCompat");
    }
    String::from_utf8(out).unwrap()
}

#[test]
fn androidx_compat_matches_jvm() {
    let expected = r###"resolve:34/34
hi capy
c!
INITIALIZED
create,start,resume
RESUMED
Main
BarTitle:true
false
TB
2
true
true
true:true:true:true
true
1:true
1:true
true:8
false:0
0:true
false:true
2:true
true:2
false
init
init,a,b:false:false
true
false
1,2,3
false
-16777216
-16777216
0,0,0,0
0.5
4.0
0
false
10,20,30,40
1,2,3,4
40
10,20,30,40
5:8:true
3
true
hello
Click
1:0:1:1
1
a
b:b
c
remembered:1
r
2
INITIALIZED
RESUMED
STARTED
CREATED
DESTROYED
cleared:true:true
done
"###;
    let expected = expected.replace("\r\n", "\n");
    assert_eq!(run_demo().replace("\r\n", "\n"), expected);
}
