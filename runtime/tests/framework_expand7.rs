// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::android::STUB_DEX;
use minidex_runtime::dex::Dex;
use minidex_runtime::vm::Vm;

// Fixture source: tests/java_src/framework_expand7/FrameworkExpand7.java
// Build:
//   javac --release 8 -encoding UTF-8 -cp framework/android_stubs.jar \
//     -d build/fx7_classes tests/java_src/framework_expand7/FrameworkExpand7.java
//   java -cp "build/fx7_classes;framework/android_stubs.jar" FrameworkExpand7
//   jar cf build/fx7.jar -C build/fx7_classes .
//   java -Dcom.android.tools.r8.dexContainerExperiment=true \
//     -cp "C:\Users\rusel\.capy\work\build-tools\android-37.0\lib\d8.jar" \
//     com.android.tools.r8.D8 --min-api 37 --output build/fx7_dex build/fx7.jar
//   cp build/fx7_dex/classes.dex tests/fixtures/framework_expand7.dex
fn run_demo() -> String {
    let mut dexes = Dex::parse_container(STUB_DEX).expect("parse stub dex");
    let fixture = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/framework_expand7.dex"
    ))
    .unwrap();
    dexes.extend(Dex::parse_container(&fixture).expect("parse fixture dex"));
    let mut out: Vec<u8> = Vec::new();
    {
        let mut vm = Vm::new(dexes, &mut out);
        vm.run_main("LFrameworkExpand7;").expect("run FrameworkExpand7");
    }
    String::from_utf8(out).unwrap()
}

#[test]
fn framework_expand7_matches_jvm() {
    let expected = r###"android.intent.action.VIEW
https://example.com/a?x=1
7
true
1234567890123
hello
2.5
3.25
false
true
2
335544320
com.example.pkg
268435456
9
android.intent.action.VIEW
com.example/com.example.Main
text/plain
https://host/v1/items?q=a%20b#top
2
a b
top
a%20b%2Fc
a b c
true
true
2
false
false
0
false
255
-15654349
3
2
1
2
0
1073742004
1073741874
6
1
true
true
3:11:22
true
1080x1920
1080x1920
2
2
-8.0:2.0
-8:2
true
0
-1
0
done
"###;
    assert_eq!(run_demo(), expected);
}
