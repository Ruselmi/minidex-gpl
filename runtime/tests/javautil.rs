// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::android::STUB_DEX;
use minidex_runtime::dex::Dex;
use minidex_runtime::vm::Vm;

// Expected output is stdout of the same fixture on the JVM:
//   javac --release 8 -encoding UTF-8 -d classes tests/java_src/javautil/JarUtilDemo.java
//   java -cp classes JarUtilDemo
fn run_demo() -> String {
    let mut dexes = Dex::parse_container(STUB_DEX).expect("parse stub dex");
    let fixture = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/javautil.dex"
    ))
    .unwrap();
    dexes.extend(Dex::parse_container(&fixture).expect("parse fixture dex"));
    let mut out: Vec<u8> = Vec::new();
    {
        let mut vm = Vm::new(dexes, &mut out);
        vm.run_main("LJarUtilDemo;").expect("run JarUtilDemo");
    }
    String::from_utf8(out).unwrap()
}

#[test]
fn java_util_collections_match_jvm() {
    let expected = "true
4
alpha,inserted,gamma
beta
BETA
inserted
3
false
true
2
-1
23
22:v18
22
alpha,BETA
22:v18
true:0
4:zero,two
one
zero
true:2
ZERO two three 
true
true
2
3
20
true
false
true
false
1
2
42
0,39
20
39:760
true
0
true
3:y
[5, 3, 9, 1, 3]
[1, 3, 3, 5, 9]
[1, 3, 7, 7, 9]
[8, 8, 8, 8, 8]
[a, b]
[]
null
";
    assert_eq!(run_demo(), expected);
}
