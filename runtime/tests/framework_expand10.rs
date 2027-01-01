// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::android::STUB_DEX;
use minidex_runtime::dex::Dex;
use minidex_runtime::vm::Vm;

// Fixture source: tests/java_src/framework_expand10/FrameworkExpand10.java
// Build:
//   javac --release 8 -encoding UTF-8 -cp framework/android_stubs.jar \
//     -d build/fx10_classes tests/java_src/framework_expand10/FrameworkExpand10.java
//   java -cp "build/fx10_classes;framework/android_stubs.jar" FrameworkExpand10
//   jar cf build/fx10.jar -C build/fx10_classes .
//   java -Dcom.android.tools.r8.dexContainerExperiment=true \
//     -cp "C:\Users\rusel\.capy\work\build-tools\android-37.0\lib\d8.jar" \
//     com.android.tools.r8.D8 --min-api 37 --output build/fx10_dex build/fx10.jar
//   cp build/fx10_dex/classes.dex tests/fixtures/framework_expand10.dex
fn run_demo() -> String {
    let mut dexes = Dex::parse_container(STUB_DEX).expect("parse stub dex");
    let fixture = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/framework_expand10.dex"
    ))
    .unwrap();
    dexes.extend(Dex::parse_container(&fixture).expect("parse fixture dex"));
    let mut out: Vec<u8> = Vec::new();
    {
        let mut vm = Vm::new(dexes, &mut out);
        vm.run_main("LFrameworkExpand10;").expect("run FrameworkExpand10");
    }
    String::from_utf8(out).unwrap()
}

#[test]
fn framework_expand10_matches_jvm() {
    let expected = r###"BEGIN_OBJECT
true
name=alpha
num=42
big=3000000000
dbl=1.5
bool=true
nil=skipped
arr[1,two]
obj:k=v
obj:n=-7
END_DOCUMENT
END_DOCUMENT
10:BEGIN_ARRAY:END_DOCUMENT
/data/t.db
true
true
1
false
true
0
0
0
1
0
false
0:false:true
-1:0:false
AQIDBAU=
5:1:5
AQIDBAU
-15654349
false
80112233
true
0
512
false
4294967296:2147483648:false
minidex.app:1:100
1
1
0
false
20
false
12.5
-7.25
3.5
1000
Location[gps,12.5,-7.25,acc=3.5,time=1000]
1
0
0
[]
[]
true
false
1
false
false
-1
0
DISCONNECTED
false
true
true
false
1:1
Network{netId=3}
Hi & bye <3
11
H
ab
&lt;a&gt;&amp;&lt;/a&gt;
4096
4194304
1048576
4294967296
17179869184
4194304
1048576
1080
1920
1080
"###;
    let expected = expected.replace("\r\n", "\n");
    assert_eq!(run_demo().replace("\r\n", "\n"), expected);
}
