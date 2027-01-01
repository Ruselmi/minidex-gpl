// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::dex::Dex;
use minidex_runtime::vm::Vm;

// Expected output is stdout of the same fixture on the JVM:
//   javac --release 8 -d classes tests/java_src/reflection/ReflectDemo.java
//   java -cp classes ReflectDemo
fn run_demo() -> String {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/reflection.dex"
    ))
    .unwrap();
    let dexes = Dex::parse_container(&bytes).unwrap();
    let mut out: Vec<u8> = Vec::new();
    {
        let mut vm = Vm::new(dexes, &mut out);
        vm.run_main("LReflectDemo;").expect("run ReflectDemo");
    }
    String::from_utf8(out).unwrap()
}

#[test]
fn reflection_method_field_constructor_match_jvm() {
    let expected = "\
ReflectDemo
ReflectDemo
ReflectDemo
cnfe
add
ReflectDemo
2
int
int
9
java.lang.String
java.lang.String
10
hi bob 10
15
15
3
count
int
ReflectDemo
15
42
43
43
tag
tag
java.lang.String
7
9
9
nsme
nsfe
3
4
2
";
    assert_eq!(run_demo(), expected);
}
