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
fn java_lang_natives_cover_format_printf_and_wrappers() {
    let expected = "\
x=42
[   42] [42   ] [00042] [-0042]
3.14 2.000000 null
75%
ff FF 10 A true
12 3.5
id-007
n=00009
2.3
1010
11111111111111111111111111111111
37777777777
ffffffff
ff
-101010
100
9
3
-1
0
1
8
32
31
42
-8
123
nfe
true
true
false
false
true
false
true
A
a
Z
5
3
-2
3
4
-2.0
2.0
0.7853981633974483
1024.0
";
    assert_eq!(run("natives_extra.dex", "NativesExtra"), expected);
}
