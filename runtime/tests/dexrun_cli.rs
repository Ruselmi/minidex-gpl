// SPDX-License-Identifier: GPL-3.0-or-later
use std::path::PathBuf;
use std::process::Command;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn dexrun() -> Command {
    Command::new(env!("CARGO_BIN_EXE_dexrun"))
}

#[test]
fn runs_single_dex_file() {
    let out = dexrun()
        .arg(fixture("hello41.dex"))
        .arg("LHello;")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8(out.stdout).unwrap(), "hello android 17\n");
}

#[test]
fn runs_class_across_multiple_dex_files() {
    let out = dexrun()
        .arg(fixture("multidex_main.dex"))
        .arg(fixture("multidex_helper.dex"))
        .arg("LMain;")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8(out.stdout).unwrap(), "helper=42\n");
}

#[test]
fn bad_usage_exits_non_zero() {
    let out = dexrun().output().unwrap();
    assert!(!out.status.success());
    let out = dexrun().arg(fixture("hello41.dex")).output().unwrap();
    assert!(!out.status.success());
}
