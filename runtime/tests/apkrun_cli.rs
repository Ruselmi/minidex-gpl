// SPDX-License-Identifier: GPL-3.0-or-later
use std::process::Command;

fn apk() -> String {
    format!("{}/tests/fixtures/demo.apk", env!("CARGO_MANIFEST_DIR"))
}

fn run(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_apkrun"))
        .args(args)
        .output()
        .expect("spawn apkrun")
}

#[test]
fn default_run_logs_lifecycle_to_stdout() {
    let out = run(&[&apk()]);
    assert!(out.status.success(), "status: {:?}", out.status);
    let log = String::from_utf8(out.stdout).unwrap();
    assert!(log.contains("I/Demo: onCreate"), "{log}");
    assert!(log.contains("I/Demo: onStart"), "{log}");
    assert!(log.contains("I/Demo: onResume"), "{log}");
    let err = String::from_utf8(out.stderr).unwrap();
    assert!(err.contains("package: com.example.demo"), "{err}");
}

#[test]
fn click_1002_shows_clicked_text() {
    let out = run(&[&apk(), "--click", "1002"]);
    assert!(out.status.success(), "status: {:?}", out.status);
    let log = String::from_utf8(out.stdout).unwrap();
    assert!(log.contains("I/Demo: clicked 1"), "{log}");
}

#[test]
fn text_1001_prints_text_after_click() {
    let out = run(&[&apk(), "--text", "1001"]);
    assert!(out.status.success(), "status: {:?}", out.status);
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(stdout.contains("Hello from minidex"), "{stdout}");

    let out = run(&[&apk(), "--click", "1002", "--text", "1001", "--json"]);
    assert!(out.status.success(), "status: {:?}", out.status);
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(stdout.contains("clicked 1"), "{stdout}");
    let json_line = stdout.lines().find(|l| l.starts_with('{')).expect("json line");
    assert!(json_line.contains("\"package\":\"com.example.demo\""), "{json_line}");
    assert!(json_line.contains("\"clicks\":[1002]"), "{json_line}");
    assert!(json_line.contains("\"1001\":\"clicked 1\""), "{json_line}");
}

#[test]
fn list_components_prints_manifest_components() {
    let out = run(&[&apk(), "--list-components"]);
    assert!(out.status.success(), "status: {:?}", out.status);
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(stdout.contains("com.example.demo"), "{stdout}");
    assert!(stdout.to_lowercase().contains("activity"), "{stdout}");
}

#[test]
fn bad_flags_exit_with_code_2() {
    for args in [
        vec![apk(), "--bogus".to_string()],
        vec![apk(), "--click".to_string()],
        vec![apk(), "--text".to_string()],
        vec![apk(), "--click".to_string(), "abc".to_string()],
        vec![apk(), "--text".to_string(), "nope".to_string()],
    ] {
        let refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
        let out = run(&refs);
        assert_eq!(out.status.code(), Some(2), "args: {args:?}");
    }
    let out = run(&[]);
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn tree_prints_rendered_view_hierarchy() {
    let out = run(&[&apk(), "--tree"]);
    assert!(out.status.success(), "status: {:?}", out.status);
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(stdout.contains("LinearLayout"), "{stdout}");
    assert!(
        stdout.contains("TextView#1001 \"Hello from minidex\""),
        "{stdout}"
    );
    assert!(
        stdout.contains("Button#1002 \"Tap me\""),
        "{stdout}"
    );
}

#[test]
fn click_then_tree_reflects_click() {
    let out = run(&[&apk(), "--click", "1002", "--tree"]);
    assert!(out.status.success(), "status: {:?}", out.status);
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(stdout.contains("clicked 1"), "{stdout}");
    assert!(stdout.contains("LinearLayout"), "{stdout}");
}

fn temp_html_path(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("apkrun_{}_{}.html", std::process::id(), name))
}

#[test]
fn html_writes_standalone_page_with_view_tree() {
    let path = temp_html_path("basic");
    let _ = std::fs::remove_file(&path);
    let path_str = path.to_str().unwrap();
    let out = run(&[&apk(), "--html", path_str]);
    assert!(out.status.success(), "status: {:?}", out.status);
    let stderr = String::from_utf8(out.stderr.clone()).unwrap();
    assert!(stderr.contains(path_str), "{stderr}");
    assert!(path.exists(), "html file missing at {path_str}");
    let page = std::fs::read_to_string(&path).unwrap();
    assert!(page.contains("<meta charset=\"utf-8\">"), "{page}");
    assert!(page.contains("<title>"), "{page}");
    assert!(page.contains("<style>"), "{page}");
    assert!(page.contains("LinearLayout"), "{page}");
    assert!(page.contains("TextView"), "{page}");
    assert!(page.contains("Hello from minidex"), "{page}");
    let _ = std::fs::remove_file(&path);
}

#[test]
fn html_reflects_click_and_coexists_with_tree() {
    let path = temp_html_path("clicked");
    let _ = std::fs::remove_file(&path);
    let path_str = path.to_str().unwrap();
    let out = run(&[&apk(), "--click", "1002", "--tree", "--html", path_str]);
    assert!(out.status.success(), "status: {:?}", out.status);
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(stdout.contains("LinearLayout"), "{stdout}");
    let page = std::fs::read_to_string(&path).unwrap();
    assert!(page.contains("clicked 1"), "{page}");
    assert!(page.contains("LinearLayout"), "{page}");
    let _ = std::fs::remove_file(&path);
}

#[test]
fn html_without_path_exits_with_code_2() {
    let out = run(&[&apk(), "--html"]);
    assert_eq!(out.status.code(), Some(2));
}
