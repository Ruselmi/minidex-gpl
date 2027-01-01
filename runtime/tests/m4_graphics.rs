// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::android::STUB_DEX;
use minidex_runtime::dex::Dex;
use minidex_runtime::vm::Vm;

// Fixture source: tests/java_src/m4_graphics/M4Graphics.java
// Expected output captured from the JVM:
//   javac --release 8 -encoding UTF-8 -cp framework/android_stubs.jar \
//     -d build/m4_graphics_classes tests/java_src/m4_graphics/M4Graphics.java
//   java -cp "build/m4_graphics_classes;framework/android_stubs.jar" M4Graphics
// Build:
//   jar cf build/m4_graphics.jar -C build/m4_graphics_classes .
//   java -Dcom.android.tools.r8.dexContainerExperiment=true \
//     -cp "C:\Users\rusel\.capy\work\build-tools\android-37.0\lib\d8.jar" \
//     com.android.tools.r8.D8 --min-api 37 --output build/m4_graphics_dex build/m4_graphics.jar
//   cp build/m4_graphics_dex/classes.dex tests/fixtures/m4_graphics.dex
fn run_demo() -> String {
    let mut dexes = Dex::parse_container(STUB_DEX).expect("parse stub dex");
    let fixture = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/m4_graphics.dex"
    ))
    .unwrap();
    dexes.extend(Dex::parse_container(&fixture).expect("parse fixture dex"));
    let mut out: Vec<u8> = Vec::new();
    {
        let mut vm = Vm::new(dexes, &mut out);
        vm.run_main("LM4Graphics;").expect("run M4Graphics");
    }
    String::from_utf8(out).unwrap()
}

#[test]
fn m4_graphics_matches_jvm() {
    let expected = r###"colors
112233
80aabbcc
ff010203,4050607
0:100:100
120:100:100
210:67:60
ff336699
bitmap
16x12:false:true
ff010203:0:0
ff101010:ff101010
64:768:true
ffff0000,ff888888
ff00ff00,ff0000ff,ff000000,ff888888
ff0000aa,ff00aa00,ff888888
ffff0000:ff123456:3x2
ff111111,ff111111,ff222222,ff444444
true
fill
ffffffff:ffffffff
ffffffff:ff0000ff:ff0000ff:ffffffff
ff0000ff:ff0000ff:ff0000ff:ffffffff:ffffffff
ff00ff00
ff0000ff
stroke
ff0000ff:ffffffff:ff0000ff:ff0000ff:ffffffff:ff0000ff:ff0000ff
line
ffffffff:ff0000ff:ff0000ff:ff0000ff:ffffffff:ffffffff:ffffffff
ff0000ff:ff0000ff:ff0000ff:ffffffff
ff0000ff:ff0000ff:ff0000ff:ff0000ff:ff0000ff:ffffffff
circle
ff0000ff:ff0000ff:ffffffff:ff0000ff:ff0000ff:ffffffff
ffffffff:ff0000ff:ff0000ff:ff0000ff:ffffffff
round
ffffffff:ff00ff00:ff00ff00:ff00ff00:ffffffff
ff0000ff:ffffffff:ff0000ff:ff0000ff:ff0000ff
transform
ffffffff:ff0000ff:ff0000ff:ffffffff:ffffffff
ff0000ff:ff0000ff:ffffffff:ffffffff
ff0000ff:ff0000ff:ffffffff:ffffffff:ffffffff
clip
true:false:1
ff000000:ff000000:ffffffff:ffffffff
ff000000:ffffffff:0
ffff0000:ffff0000:ffffffff
1
0
alpha
ff7f7fff
ff3f3f7f
ff40bf00
ff0000ff:ff00ff00
text
.###.
#...#
#...#
#####
#...#
#...#
#...#
ffffffff:ffffffff:ffffffff
40
36:14
21
"###;
    let expected = expected.replace("\r\n", "\n");
    assert_eq!(run_demo().replace("\r\n", "\n"), expected);
}
