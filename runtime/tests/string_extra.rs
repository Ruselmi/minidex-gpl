// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::dex::Dex;
use minidex_runtime::vm::Vm;

fn run(fixture: &str, class: &str) -> String {
    let bytes = std::fs::read(format!(
        "{}/tests/fixtures/{}",
        env!("CARGO_MANIFEST_DIR"),
        fixture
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
fn string_math_character_natives_match_jvm() {
    let expected = "\
true
false
true
true
aXXc
ba
zczc
-a-b-c-
mXXippi
-1
0
-1
1
-1
0
-1
true
false
false
true
true
false
true
true
false
false
72
87
4
97
128512
98
3
3
72
233
5
72 101 108 108 111 
6 195
3 97
true
true
false
true
false
false
a,b,c
xy
x-null-y
2
1
-1
-2
0
0
2
1
3
-4
-4
-4
3
-4
ae
ae
1.0
-0.0
0.0
-1.0
NaN
1.0
1.0
2.718281828459045
0.0
1.0
3.0
5.0
0.0
1.0
0.0
0.0
0.0
0.7853981633974483
3.0
-2.0
3.141592653589793
180.0
-3.0
3.0
-2.5
2.0
4.0
-2.0
1.5
2.5
-0.0
0.0
1.5
2.5
NaN
NaN
true
7
10
35
-1
true
true
false
false
true
true
true
false
false
true
false
true
true
false
true
false
true
true
false
";
    assert_eq!(run("string_extra.dex", "StringExtra"), expected);
}
