// SPDX-License-Identifier: GPL-3.0-or-later
use std::path::PathBuf;
use std::process::{Command, Output};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_bindercli"))
        .args(args)
        .output()
        .expect("spawn bindercli")
}

fn run_with_bin_dir(dir: &std::path::Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_bindercli"))
        .args(args)
        .env("BINDERCLI_PLATFORM_BIN", dir)
        .output()
        .expect("spawn bindercli")
}

fn platform_dir() -> PathBuf {
    match std::env::var_os("BINDERCLI_PLATFORM_BIN") {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => PathBuf::from("/system/bin"),
    }
}

#[test]
fn help_lists_every_option_and_exits_zero() {
    for flag in ["--help", "-h"] {
        let out = run(&[flag]);
        assert_eq!(out.status.code(), Some(0), "flag: {flag}");
        let stdout = String::from_utf8(out.stdout).unwrap();
        for needle in [
            "--service-list",
            "--package-path",
            "--packages",
            "--prop",
            "--binder-call",
            "--selftest",
            "exit codes",
        ] {
            assert!(stdout.contains(needle), "help missing {needle}: {stdout}");
        }
        assert!(out.stderr.is_empty(), "help must not write stderr");
    }
}

#[test]
fn selftest_validates_internal_parsers() {
    let out = run(&["--selftest"]);
    assert_eq!(out.status.code(), Some(0), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert_eq!(stdout.trim(), "ok");
    assert!(out.stderr.is_empty());
}

#[test]
fn no_args_is_a_usage_error() {
    let out = run(&[]);
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(stderr.contains("no command given"), "{stderr}");
    assert!(stderr.contains("usage:"), "{stderr}");
}

#[test]
fn unknown_option_exits_with_code_2() {
    let out = run(&["--bogus"]);
    assert_eq!(out.status.code(), Some(2));
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(stderr.contains("unknown argument '--bogus'"), "{stderr}");
    assert!(stderr.contains("usage:"), "{stderr}");
}

#[test]
fn missing_or_invalid_option_values_exit_with_code_2() {
    for args in [
        vec!["--package-path"],
        vec!["--prop"],
        vec!["--binder-call"],
        vec!["--binder-call", "SurfaceFlinger"],
        vec!["--binder-call", "SurfaceFlinger", "notanint"],
        vec!["--binder-call", "SurfaceFlinger", "7", "notanint"],
        vec!["--package-path", "--prop", "foo"],
    ] {
        let out = run(&args);
        assert_eq!(out.status.code(), Some(2), "args: {args:?}");
        let stderr = String::from_utf8(out.stderr).unwrap();
        assert!(stderr.contains("usage:"), "args: {args:?} stderr: {stderr}");
        assert!(out.stdout.is_empty(), "args: {args:?}");
    }
}

#[test]
fn only_one_command_is_accepted() {
    let out = run(&["--service-list", "--prop", "ro.build.version.sdk"]);
    assert_eq!(out.status.code(), Some(2));
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(stderr.contains("only one command"), "{stderr}");
}

#[test]
fn missing_platform_commands_report_a_clear_error() {
    let dir = platform_dir();
    if dir.join("service").exists() || dir.join("cmd").exists() || dir.join("getprop").exists() {
        // Running on a device/emulator (or a fake bin dir): the real commands
        // are exercised instead of the missing-command path.
        return;
    }
    for (args, program) in [
        (vec!["--service-list"], "service"),
        (vec!["--package-path", "android"], "cmd"),
        (vec!["--packages"], "cmd"),
        (vec!["--prop", "ro.build.version.sdk"], "getprop"),
        (vec!["--binder-call", "SurfaceFlinger", "1"], "service"),
    ] {
        let out = run(&args);
        assert_eq!(out.status.code(), Some(1), "args: {args:?}");
        assert!(out.stdout.is_empty(), "args: {args:?}");
        let stderr = String::from_utf8(out.stderr).unwrap();
        assert!(stderr.contains("cannot run"), "args: {args:?} stderr: {stderr}");
        assert!(stderr.contains(program), "args: {args:?} stderr: {stderr}");
        assert!(stderr.contains(&dir.display().to_string()), "args: {args:?} stderr: {stderr}");
        assert!(stderr.contains("Android"), "args: {args:?} stderr: {stderr}");
    }
}

#[test]
fn platform_bin_dir_override_is_used_for_lookup() {
    let dir = std::env::temp_dir().join(format!(
        "bindercli_missing_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    let out = run_with_bin_dir(&dir, &["--prop", "ro.build.version.sdk"]);
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8(out.stderr).unwrap();
    let expected = dir.join("getprop");
    assert!(
        stderr.contains(&expected.display().to_string()),
        "stderr: {stderr}"
    );
    assert!(stderr.contains("cannot run"), "stderr: {stderr}");
}
