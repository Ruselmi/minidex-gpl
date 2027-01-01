// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::android::STUB_DEX;
use minidex_runtime::dex::Dex;
use minidex_runtime::vm::Vm;

// Fixture source: tests/java_src/android_surface/AndroidSurface.java
// Build:
//   javac --release 8 -encoding UTF-8 -cp framework/android_stubs.jar \
//     -d build/asurf_classes tests/java_src/android_surface/AndroidSurface.java
//   java -cp "build/asurf_classes;framework/android_stubs.jar" AndroidSurface
//   jar cf build/asurf.jar -C build/asurf_classes .
//   java -Dcom.android.tools.r8.dexContainerExperiment=true \
//     -cp "C:\Users\rusel\.capy\work\build-tools\android-37.0\lib\d8.jar" \
//     com.android.tools.r8.D8 --min-api 37 --output build/asurf_dex build/asurf.jar
//   cp build/asurf_dex/classes.dex tests/fixtures/android_surface.dex
fn run_demo() -> String {
    let mut dexes = Dex::parse_container(STUB_DEX).expect("parse stub dex");
    let fixture = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/android_surface.dex"
    ))
    .unwrap();
    dexes.extend(Dex::parse_container(&fixture).expect("parse fixture dex"));
    let mut out: Vec<u8> = Vec::new();
    {
        let mut vm = Vm::new(dexes, &mut out);
        vm.run_main("LAndroidSurface;").expect("run AndroidSurface");
    }
    String::from_utf8(out).unwrap()
}

#[test]
fn android_surface_matches_jvm() {
    let expected = r###"hello
42
9876543210
1
225
true
7
300
Z
true
def
-1
-2
true
a,b
3:123
true:false
2:xy
2:6
true
true
v
true
p1
2:q2
2:r1
t1
true
true
true
true
seq
fb
true
true
false
19:true
false
0
2:two:2:5:five
none:1:-3
1:true
0
2:30:-7:1:30
1:0
0
1:true:true:4
0
17,34,51
24:true:true
72
true
100x50:100
10x6:6:true:false
2:9
true
0:0:5:7:1
2:5:3
0:10:7
upd:10
va:10:250:true:false
va2:false:false
fa:4
25
https:example.com:8080
/path/page:page:frag
1:hello world:true
example.com:8080
https://example.com:8080/path/page?x=1&name=hello%20world#frag
com.example.provider:/items/42:-1
2:true:alpha:7
true:true:false:true
2:n:0
true
true
widget:3:2:true
1:true
true:true:0:true
false:false:false
Main:Sub:-16711936
120:true
10x20:3:4:5:6
a:2
0:true
"###;
    assert_eq!(run_demo(), expected);
}
