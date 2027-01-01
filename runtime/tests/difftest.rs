// SPDX-License-Identifier: GPL-3.0-or-later
//! Differential tests: every fixture in tests/java_src/difftest/*.java is compiled
//! with javac --release 8 + D8 (scripts/difftest.py), run on the JVM to record
//! `<Case>.expected`, and must produce identical stdout on the minidex VM.
//!
//! Regenerate fixtures/outputs with: `python scripts/difftest.py`.
//! Known divergences live in notes/difftest.md and are kept as `#[ignore]` probes.

use minidex_runtime::android::STUB_DEX;
use minidex_runtime::dex::Dex;
use minidex_runtime::vm::Vm;

fn run(case: &str, class: &str) -> String {
    let mut dexes = Dex::parse_container(STUB_DEX).expect("parse stub dex");
    let fixture = format!(
        "{}/tests/fixtures/difftest_{}.dex",
        env!("CARGO_MANIFEST_DIR"),
        case.to_lowercase()
    );
    let bytes = std::fs::read(&fixture).unwrap_or_else(|e| panic!("read {fixture}: {e}"));
    dexes.extend(Dex::parse_container(&bytes).expect("parse fixture dex"));
    let mut out: Vec<u8> = Vec::new();
    {
        let mut vm = Vm::new(dexes, &mut out);
        vm.run_main(class)
            .unwrap_or_else(|e| panic!("run {class}: {e}"));
    }
    String::from_utf8(out).unwrap()
}

fn expected(case: &str) -> String {
    let path = format!(
        "{}/tests/java_src/difftest/{}.expected",
        env!("CARGO_MANIFEST_DIR"),
        case
    );
    std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("read {path}: {e}"))
        .replace("\r\n", "\n")
}

macro_rules! parity_case {
    ($test:ident, $case:literal) => {
        #[test]
        fn $test() {
            let class = concat!("L", $case, ";");
            assert_eq!(
                run($case, class),
                expected($case),
                "JVM parity for {}",
                $case
            );
        }
    };
}

macro_rules! known_bug {
    ($test:ident, $case:literal, $reason:literal) => {
        #[test]
        #[ignore = $reason]
        fn $test() {
            let class = concat!("L", $case, ";");
            assert_eq!(
                run($case, class),
                expected($case),
                "JVM parity for {}",
                $case
            );
        }
    };
}

// ---- passing parity cases ----
parity_case!(arith_matches_jvm, "Arith");
parity_case!(float_case_matches_jvm, "FloatCase");
parity_case!(arrays_case_matches_jvm, "ArraysCase");
parity_case!(strings_case_matches_jvm, "StringsCase");
parity_case!(switch_case_matches_jvm, "SwitchCase");
parity_case!(loops_case_matches_jvm, "LoopsCase");
parity_case!(exceptions_case_matches_jvm, "ExceptionsCase");
parity_case!(interfaces_case_matches_jvm, "InterfacesCase");
parity_case!(lambdas_case_matches_jvm, "LambdasCase");
parity_case!(collections_case_matches_jvm, "CollectionsCase");
parity_case!(static_init_case_matches_jvm, "StaticInitCase");
parity_case!(bug_boxed_tostring_matches_jvm, "BugBoxedToString");
parity_case!(bug_simple_name_matches_jvm, "BugSimpleName");
parity_case!(bug_double_format_matches_jvm, "BugDoubleFormat");
parity_case!(bug_string_char_ctor_matches_jvm, "BugStringCharCtor");
parity_case!(bug_double_is_nan_matches_jvm, "BugDoubleIsNaN");
parity_case!(bug_linked_hash_order_matches_jvm, "BugLinkedHashOrder");
parity_case!(bug_array_deep_to_string_matches_jvm, "BugArrayDeepToString");

// ---- known divergences (documented in notes/difftest.md) ----
known_bug!(
    bug_exception_message,
    "BugExceptionMessage",
    "vm.rs: NPE detail message names the VM register slot (<local5>) instead of the JVM local index (<local1>); message text otherwise matches"
);

#[test]
fn every_expected_file_has_a_fixture() {
    let dir = format!("{}/tests/java_src/difftest", env!("CARGO_MANIFEST_DIR"));
    for entry in std::fs::read_dir(&dir).expect("read difftest sources") {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) != Some("expected") {
            continue;
        }
        let case = path.file_stem().unwrap().to_str().unwrap().to_lowercase();
        let fixture = format!(
            "{}/tests/fixtures/difftest_{}.dex",
            env!("CARGO_MANIFEST_DIR"),
            case
        );
        assert!(
            std::path::Path::new(&fixture).is_file(),
            "missing fixture {fixture} (run scripts/difftest.py)"
        );
    }
}
