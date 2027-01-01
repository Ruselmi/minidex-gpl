// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::dex::Dex;
use minidex_runtime::vm::Vm;

const EXPECTED: &str = "\
7
3
11
2
1.5
-5.5
-5.5
9.5
5.5
15.0
3.75
1.5
-7.5
121
10617
10617
-1234567
-1234567
-1234567
1234567954432
1234567890123
1912276171
12
12
-12
1275
12.75
-42
-42
-42.5
5139363480
4634073210
1234605615979501575
19
86460780
50661129
5088702351
5038041222
156374987040
610839793
610839793
-4886718345
-4886718346
1
1
-1
-1
0
0
0
0
1
-1
1
-1
102
-1
0
0
136
3000000033
22.0
22.0
h
o
-2
300
";

#[test]
fn float_double_conversions_long_switch_and_fill_array_data() {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/opcodes_extra.dex"
    ))
    .unwrap();
    let dexes = Dex::parse_container(&bytes).unwrap();
    let mut out: Vec<u8> = Vec::new();
    {
        let mut vm = Vm::new(dexes, &mut out);
        vm.run_main("LOpcodes;").unwrap();
    }
    let got = String::from_utf8(out).unwrap();
    assert_eq!(got, EXPECTED);
}
