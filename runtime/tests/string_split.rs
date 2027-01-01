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
fn string_split_matches_jvm() {
    let expected = r#"comma n=3 [<a>|<b>|<c>]
commaL2 n=2 [<a>|<b,c>]
commaL1 n=1 [<a,b,c>]
commaL-1 n=3 [<a>|<b>|<c>]
trail n=4 [<>|<a>|<>|<b>]
trailL-1 n=5 [<>|<a>|<>|<b>|<>]
trailL0 n=2 [<a>|<b>]
trailL-2 n=4 [<a>|<b>|<>|<>]
emptyPat n=3 [<a>|<b>|<c>]
emptyStrPat n=1 [<>]
emptyStrComma n=1 [<>]
nomatch n=1 [<abc>]
escDot n=3 [<a>|<b>|<c>]
classDot n=3 [<a>|<b>|<c>]
classDotColon n=3 [<a>|<b>|<c>]
dotMeta n=0 []
digits n=4 [<a>|<b>|<c>|<d>]
dPlus n=3 [<a>|<b>|<c>]
spaces n=3 [<one>|<two>|<three>]
classSemi n=3 [<a>|<b>|<c>]
colonPlus n=3 [<a>|<b>|<c>]
classXY n=3 [<a>|<b>|<c>]
qmark n=3 [<a>|<b>|<c>]
dashPlus n=3 [<a>|<b>|<c>]
digitsL2 n=2 [<a>|<b2c>]
boo n=3 [<b>|<>|<:and:f>]
booL5 n=5 [<b>|<>|<:and:f>|<>|<>]
booL-2 n=5 [<b>|<>|<:and:f>|<>|<>]
booL2 n=2 [<b>|<o:and:foo>]
lPlus n=2 [<he>|<o>]
l n=3 [<he>|<>|<o>]
pipe n=3 [<a>|<b>|<c>]
dollar n=3 [<price>|<1>|<2>]
negClass n=3 [<>|<1>|<2>]
brace n=4 [<a>|<b>|<>|<c1d>]
alt n=3 [<a>|<b>|<c>]
lazy n=3 [<a>|<>|<b>]
star n=3 [<>|<>|<b>]
caret n=2 [<>|<b,c>]
caretOnly n=1 [<a.b>]
emptyPatL2 n=2 [<a>|<bc>]
commaL2mid n=2 [<a>|<,b>]
acyclic n=2 [<a>|<b>]
spaceL2 n=2 [<a>|<b  c>]
classEsc n=4 [<a>|<b>|<c>|<d>]
unicode n=3 [<a>|<b>|<c>]
npe
npe2
"#;
    assert_eq!(run("string_split.dex", "StringSplit"), expected);
}
