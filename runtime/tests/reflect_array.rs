// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::dex::Dex;
use minidex_runtime::vm::Vm;

fn run_reflect() -> String {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/reflect.dex"
    ))
    .unwrap();
    let dexes = Dex::parse_container(&bytes).unwrap();
    let mut out: Vec<u8> = Vec::new();
    {
        let mut vm = Vm::new(dexes, &mut out);
        vm.run_main("LReflectArray;").unwrap();
    }
    String::from_utf8(out).unwrap()
}

#[test]
fn reflect_array_new_instance_get_length_and_class_names_match_jvm() {
    let expected = "\
2
3
2
3
9
0
2
3
true
ab
true
[[I
[[Ljava.lang.String;
[I
java.lang.String
int[][]
String[][]
String
int
int
[I
true
false
true
false
4
7
2
true
z
2
3
true
[[[I
5
0
true
false
";
    assert_eq!(run_reflect(), expected);
}
