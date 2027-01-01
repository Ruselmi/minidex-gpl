// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::android::STUB_DEX;
use minidex_runtime::dex::Dex;
use minidex_runtime::vm::Vm;

// Fixture source: tests/java_src/framework_expand8/FrameworkExpand8.java
// Build:
//   javac --release 8 -encoding UTF-8 -cp framework/android_stubs.jar \
//     -d build/fx8_classes tests/java_src/framework_expand8/FrameworkExpand8.java
//   java -cp "build/fx8_classes;framework/android_stubs.jar" FrameworkExpand8
//   jar cf build/fx8.jar -C build/fx8_classes .
//   java -Dcom.android.tools.r8.dexContainerExperiment=true \
//     -cp "C:\Users\rusel\.capy\work\build-tools\android-37.0\lib\d8.jar" \
//     com.android.tools.r8.D8 --min-api 37 --output build/fx8_dex build/fx8.jar
//   cp build/fx8_dex/classes.dex tests/fixtures/framework_expand8.dex
fn run_demo() -> String {
    let mut dexes = Dex::parse_container(STUB_DEX).expect("parse stub dex");
    let fixture = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/framework_expand8.dex"
    ))
    .unwrap();
    dexes.extend(Dex::parse_container(&fixture).expect("parse fixture dex"));
    let mut out: Vec<u8> = Vec::new();
    {
        let mut vm = Vm::new(dexes, &mut out);
        vm.run_main("LFrameworkExpand8;").expect("run FrameworkExpand8");
    }
    String::from_utf8(out).unwrap()
}

#[test]
fn framework_expand8_matches_jvm() {
    let expected = r###"3
true
false
false
[one, three, two]
[a, b, c]
[one, three, two]
3
true
true
true
2
false
2
false
true
one
changed
uoe
0
true
{k=v}
true
true
10
-1
true
10
null
10
40
false
true
false
false
10
11
null
true
false
12
12
20
20
13
13
null
31
null
false
27
8
8
119
14
41
2
2
1
true
false
3
10
a
c
[a, b, c]
[10, 2, 3]
[a=10, b=2, c=3]
true
2
2
-1
4
[a, c, d]
42
false
done
"###;
    let expected = expected.replace("\r\n", "\n");
    assert_eq!(run_demo().replace("\r\n", "\n"), expected);
}
