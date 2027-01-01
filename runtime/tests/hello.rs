// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::dex::Dex;
use minidex_runtime::vm::Vm;

#[test]
fn runs_hello_world_from_v41_dex() {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/hello41.dex"
    ))
    .unwrap();
    let dexes = Dex::parse_container(&bytes).unwrap();
    let mut out: Vec<u8> = Vec::new();
    {
        let mut vm = Vm::new(dexes, &mut out);
        vm.run_main("LHello;").unwrap();
    }
    assert_eq!(String::from_utf8(out).unwrap(), "hello android 17\n");
}

#[test]
fn platform_v41_container_parses_every_logical_dex() {
    let path = std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../out/image17/system/framework/classes.dex"
    ));
    if !path.exists() {
        return;
    }
    let bytes = std::fs::read(path).unwrap();
    let dexes = Dex::parse_container(&bytes).unwrap();
    assert_eq!(dexes.len(), 9);
    let total: u32 = dexes.iter().map(|d| d.class_def_count()).sum();
    assert_eq!(total, 66776);
    assert!(dexes
        .iter()
        .any(|d| (0..d.class_def_count()).any(|i| d.class_at(i).descriptor == "Landroid/app/Activity;")));
}

#[test]
fn runs_loop_and_static_call_from_v41_dex() {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/sum41.dex"
    ))
    .unwrap();
    let dexes = Dex::parse_container(&bytes).unwrap();
    let mut out: Vec<u8> = Vec::new();
    {
        let mut vm = Vm::new(dexes, &mut out);
        vm.run_main("LSum;").unwrap();
    }
    assert_eq!(String::from_utf8(out).unwrap(), "55\n5\n");
}

#[test]
fn calls_method_across_separate_dex_files() {
    let main_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/multidex_main.dex"
    ))
    .unwrap();
    let helper_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/multidex_helper.dex"
    ))
    .unwrap();
    let mut dexes = Dex::parse_container(&main_bytes).unwrap();
    dexes.extend(Dex::parse_container(&helper_bytes).unwrap());
    assert_eq!(dexes.len(), 2);
    let mut out: Vec<u8> = Vec::new();
    {
        let mut vm = Vm::new(dexes, &mut out);
        vm.run_main("LMain;").unwrap();
    }
    assert_eq!(String::from_utf8(out).unwrap(), "helper=42\n");
}
