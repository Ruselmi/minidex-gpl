// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::dex::Dex;
use minidex_runtime::vm::Vm;

// Fixture source: tests/java_src/boxed/BoxedNatives.java
// Build:
//   javac --release 8 -encoding UTF-8 -d build/boxed_classes tests/java_src/boxed/BoxedNatives.java
//   java -cp build/boxed_classes BoxedNatives   (expected output below)
//   jar cf build/boxed.jar -C build/boxed_classes .
//   java -Dcom.android.tools.r8.dexContainerExperiment=true \
//     -cp "C:\Users\rusel\.capy\work\build-tools\android-37.0\lib\d8.jar" \
//     com.android.tools.r8.D8 --min-api 37 --output build/boxed_dex build/boxed.jar
//   cp build/boxed_dex/classes.dex tests/fixtures/boxed.dex
fn run() -> String {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/boxed.dex"
    ))
    .unwrap();
    let dexes = Dex::parse_container(&bytes).unwrap();
    let mut out: Vec<u8> = Vec::new();
    {
        let mut vm = Vm::new(dexes, &mut out);
        vm.run_main("LBoxedNatives;").unwrap();
    }
    String::from_utf8(out).unwrap()
}

// Expected output is the JVM output of tests/java_src/boxed/BoxedNatives.java.
const EXPECTED: &str = r#"42
-7
42
42
true
false
false
42
-7
1
0
-1
nfe
1234567890123
1234567890123
255
true
false
1912276436
0
1
-1
-1234
-1234
-1234.0
-1234.0
true
false
true
false
false
1231
1237
1
0
1.5
2.0
-0.25
NaN
Infinity
0.0
-0.0
true
true
false
false
1069547520
2143289344
-1
1
0
1
1.5
2.0
-0.25
NaN
-0.0
true
true
false
1073217536
2146959360
-1
1
0
1
-42
-42
-42.0
-42.0
1234
1234
1234.0
1234.0
1
1
1.5
1.5
-2
-2
-2.75
-2.75
42
42.0
42.0
1
1
1
0
0
1
-1
-1
-1
0
-2
true
true
true
false
true
true
true
false
true
7
"#;

#[test]
fn boxed_wrapper_and_comparable_natives_match_jvm() {
    assert_eq!(run(), EXPECTED);
}
