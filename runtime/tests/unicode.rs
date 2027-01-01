// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::dex::Dex;
use minidex_runtime::vm::Vm;
use std::collections::HashMap;

// Expected values are the stdout of the same fixture run on a JVM:
//   javac --release 8 -encoding UTF-8 -d classes tests/java_src/unicode/Unicode.java
//   java -cp classes Unicode
// The fixture escapes every non-ASCII string through dump() so all output is ASCII.

fn vm_output() -> String {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/unicode.dex"
    ))
    .unwrap();
    let dexes = Dex::parse_container(&bytes).unwrap();
    let mut out: Vec<u8> = Vec::new();
    {
        let mut vm = Vm::new(dexes, &mut out);
        vm.run_main("LUnicode;").unwrap();
    }
    String::from_utf8(out).unwrap()
}

fn check(pairs: &[(&str, &str)]) {
    let output = vm_output();
    let map: HashMap<&str, &str> = output
        .lines()
        .map(|line| line.split_once('=').expect("key=value line"))
        .collect();
    for (key, expected) in pairs {
        assert_eq!(
            map.get(key).copied(),
            Some(*expected),
            "unexpected value for {key}\nfull VM output:\n{output}"
        );
    }
}

#[test]
fn lengths_and_literal_code_units() {
    check(&[
        ("length_ascii", "5"),
        ("length_accented", "5"),
        ("length_emoji", "2"),
        ("length_mixed", "6"),
        ("dump_ascii", "5:00680065006c006c006f"),
        ("dump_accented", "5:006800e9006c006c006f"),
        ("dump_emoji", "2:d83dde00"),
        ("dump_mixed", "6:0061d83dde00006200e90021"),
    ]);
}

#[test]
fn char_at_returns_utf16_code_units() {
    check(&[
        ("charAt_ascii_1", "101"),
        ("charAt_accented_1", "233"),
        ("charAt_emoji_0", "55357"),
        ("charAt_emoji_1", "56832"),
        ("charAt_mixed_2", "56832"),
    ]);
}

#[test]
fn equals_and_hash_code_consistency() {
    check(&[
        ("equals_true", "true"),
        ("equals_false", "false"),
        ("equals_accented", "true"),
        ("equals_accented_false", "false"),
        ("equals_emoji", "true"),
        ("equals_null_nonempty", "false"),
        ("hash_ascii", "99162322"),
        ("hash_accented", "103094734"),
        ("hash_emoji", "1772899"),
        ("hash_mixed", "-241011658"),
        ("hash_joined_equals", "true"),
        ("hash_joined_consistent", "true"),
    ]);
}

#[test]
fn equals_null_on_empty_string() {
    check(&[("equals_null_empty", "false")]);
}

#[test]
fn substring_on_char_boundaries() {
    check(&[
        ("substring_ascii", "3:0065006c006c"),
        ("substring_accented", "2:00e9006c"),
        ("substring_emoji", "2:d83dde00"),
        ("substring_open", "3:006200e90021"),
        ("substring_empty", "0:"),
    ]);
}

#[test]
fn index_of_before_non_bmp_characters() {
    check(&[
        ("indexOf_ascii", "2"),
        ("indexOf_accented", "2"),
        ("indexOf_missing", "-1"),
        ("indexOf_emoji", "1"),
        ("indexOf_empty", "0"),
    ]);
}

#[test]
fn index_of_utf16_offsets_after_emoji() {
    check(&[
        ("indexOf_after_emoji", "3"),
        ("indexOf_accented_after_emoji", "4"),
    ]);
}

#[test]
fn starts_with_and_ends_with() {
    check(&[
        ("startsWith_ascii", "true"),
        ("startsWith_accented", "true"),
        ("startsWith_emoji", "true"),
        ("startsWith_false", "false"),
        ("endsWith_ascii", "true"),
        ("endsWith_accented", "true"),
        ("endsWith_emoji", "true"),
        ("endsWith_false", "false"),
    ]);
}

#[test]
fn concat_preserves_text() {
    check(&[
        ("concat_ascii", "6:0066006f006f006200610072"),
        ("concat_accented", "6:006800e9006c006c006f0021"),
        ("concat_emoji", "8:0061d83dde00006200e90021d83dde00"),
        ("concat_empty", "1:0078"),
    ]);
}

#[test]
fn string_value_of_int_and_char() {
    check(&[
        ("valueOf_int", "42"),
        ("valueOf_int_neg", "-1234567890"),
        ("valueOf_char_ascii", "1:0041"),
        ("valueOf_char_accented", "1:00e9"),
    ]);
}

#[test]
fn string_value_of_long() {
    check(&[
        ("valueOf_long", "9000000000"),
        ("valueOf_long_neg", "-9876543210"),
    ]);
}

#[test]
fn string_builder_append_and_to_string() {
    check(&[
        ("builder_text", "8:006800e9002100340032002dd83dde00"),
        ("builder_length", "8"),
        ("builder_init", "5:00610062d83dde000063"),
    ]);
}

#[test]
fn string_builder_append_long() {
    check(&[(
        "builder_long",
        "22:0039003000300030003000300030003000300030002d002d0039003800370036003500340033003200310030",
    )]);
}
