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
fn string_builder_char_sequence_and_array_clone_match_jvm() {
    let expected = "\
hello world-1.5,2.25!
6
cde
orl
el
abc
sioobe
sioobe
xnull
0.0 -0.0 Infinity NaN
2 20 true
true
a z true
true true true
xy qy
7 n true true
";
    assert_eq!(run("natives_gaps.dex", "NativesGaps"), expected);
}
