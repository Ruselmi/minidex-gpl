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
fn string_and_string_builder_more_natives_match_jvm() {
    let expected = "0\n3\n3\n10\n-1\n0\n-1\n-1\n-1\n1\n4\n4\n-1\n-1\n1\n10\n10\n7\n7\n0\n-1\n10\n-1\n4\n4\n1\n1\n1\n-1\n-1\n11\nhello world\nnase\nhello\nhello\nhello\nhello\nsioobe\nsioobe\nsioobe\nsioobe\nHellO\n5\nsioobe\nsioobe\nworld\nhello world\n\nllo\n\nhello world\nsioobe\nsioobe\nsioobe\nsioobe\nsioobe\nhello there\nhello!\nheXYllo\nho\n>hello\naello\nsioobe\nsioobe\nsioobe\nnpe\n4\n65 233 55357 56832 \nA\n233\n55357\n56832\ntrue\niae\niae\nhi\n3\n233\n0\nbc\nabc\n\nnpe\nioobe\n";
    assert_eq!(run("string_more.dex", "StringMore"), expected);
}
