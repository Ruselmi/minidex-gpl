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
fn java_lang_natives_cover_integer_long_math_character_string_builder() {
    let expected = "\
42
-2147483648
2147483647
5
7
nfe
nfe
nfe
-42
ffffffff
ff
7
1234567890123
-9223372036854775808
9000000000
123456789012
nfe
5
5000000000
3
9
4
10
true
true
true
true
false
true
false
7
15
-1
true
false
1.5
2.0
1.4142135623730951
Z
hi
ABC
abc
bxnxnx
true
false
16
-1
6
-1
cba
aXYbc
b
ac
sioobe
sioobe
sioobe
";
    assert_eq!(run("java_extra.dex", "JavaExtra"), expected);
}
