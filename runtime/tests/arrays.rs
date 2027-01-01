// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::dex::Dex;
use minidex_runtime::vm::Vm;

fn run_arrays(class: &str) -> String {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/arrays.dex"
    ))
    .unwrap();
    let dexes = Dex::parse_container(&bytes).unwrap();
    let mut out: Vec<u8> = Vec::new();
    {
        let mut vm = Vm::new(dexes, &mut out);
        vm.run_main(class).unwrap();
    }
    String::from_utf8(out).unwrap()
}

#[test]
fn arrays_semantics_match_jvm() {
    let expected = "4
0
0
146
-3
100
0
1,1,2,3
3
0
173449
123456
4
0
127
-128
-1
0
3
0
A
233
65535
3
false
true
false
true
2
true
x-yz
3
alpha-beta-gamma
true
str
-3
gamma
beta
2
true
2
3
5
15
4
3
20
17
gamma
8
5
30
6
";
    assert_eq!(run_arrays("LArrays;"), expected);
}

#[test]
fn rectangular_multidim_array_new_instance() {
    assert_eq!(run_arrays("LRectArrays;"), "2\n3\n0\n9\n");
}

#[test]
fn wide_long_arrays_with_fill_array_data() {
    assert_eq!(
        run_arrays("LWideLongArrays;"),
        "1239567890123\n1234567890123\n"
    );
}
