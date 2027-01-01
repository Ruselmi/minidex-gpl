// SPDX-License-Identifier: GPL-3.0-or-later
//! Asset listing and reading helpers on `Apk`.

use minidex_runtime::apk::Apk;
use std::io::Write;
use std::path::{Path, PathBuf};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn synthetic_apk() -> PathBuf {
    let manifest = Apk::load(&fixture("demo.apk"))
        .unwrap()
        .read("AndroidManifest.xml")
        .unwrap();
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let seq = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!(
        "minidex-assets-{}-{}.apk",
        std::process::id(),
        seq
    ));
    let file = std::fs::File::create(&path).unwrap();
    let mut zip = zip::ZipWriter::new(file);
    let stored = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Stored);
    let deflated = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    zip.start_file("AndroidManifest.xml", stored).unwrap();
    zip.write_all(&manifest).unwrap();
    zip.start_file("classes.dex", stored).unwrap();
    zip.write_all(b"dex\n041\0").unwrap();
    zip.start_file("assets/hello.txt", stored).unwrap();
    zip.write_all(b"hello asset").unwrap();
    zip.start_file("assets/sub/nested.bin", deflated).unwrap();
    zip.write_all(&(0..=255u8).collect::<Vec<u8>>()).unwrap();
    zip.start_file("assets/data/unicode-\u{e4}.txt", deflated).unwrap();
    zip.write_all("\u{feff}héllo".as_bytes()).unwrap();
    zip.start_file("assets/empty_dir/", stored).unwrap();
    zip.start_file("assets2/not_an_asset.txt", stored).unwrap();
    zip.write_all(b"outside assets").unwrap();
    zip.start_file("res/raw/thing.txt", stored).unwrap();
    zip.write_all(b"res").unwrap();
    zip.start_file("../outside.txt", stored).unwrap();
    zip.write_all(b"traversal bait").unwrap();
    zip.finish().unwrap();
    path
}

#[test]
fn demo_apk_entries_and_asset_helpers() {
    let apk = Apk::load(&fixture("demo.apk")).unwrap();
    assert_eq!(
        apk.entries,
        vec![
            "AndroidManifest.xml".to_string(),
            "classes.dex".to_string()
        ]
    );
    assert!(apk.assets().is_empty());
    assert!(apk.has_entry("AndroidManifest.xml"));
    assert!(apk.has_entry("classes.dex"));
    assert!(!apk.has_entry("assets/hello.txt"));
    assert!(!apk.has_entry("hello.txt"));
    assert!(!apk.has_entry("AndroidManifest.xml/"));
    assert!(apk.read_asset("hello.txt").is_err());
    assert!(apk.read("classes.dex").is_ok());
}

#[test]
fn assets_lists_only_asset_files_sorted() {
    let path = synthetic_apk();
    let apk = Apk::load(&path).unwrap();
    assert_eq!(
        apk.assets(),
        vec![
            "assets/data/unicode-\u{e4}.txt".to_string(),
            "assets/hello.txt".to_string(),
            "assets/sub/nested.bin".to_string(),
        ]
    );
    let _ = std::fs::remove_file(&path);
}

#[test]
fn read_asset_returns_file_bytes() {
    let path = synthetic_apk();
    let apk = Apk::load(&path).unwrap();
    assert_eq!(apk.read_asset("hello.txt").unwrap(), b"hello asset");
    assert_eq!(
        apk.read_asset("assets/hello.txt").unwrap(),
        b"hello asset"
    );
    assert_eq!(
        apk.read_asset("./hello.txt").unwrap(),
        b"hello asset"
    );
    assert_eq!(
        apk.read_asset("assets/./hello.txt").unwrap(),
        b"hello asset"
    );
    assert_eq!(
        apk.read_asset("assets//sub/nested.bin").unwrap(),
        (0..=255u8).collect::<Vec<u8>>()
    );
    assert_eq!(
        apk.read_asset("assets\\sub\\nested.bin").unwrap(),
        (0..=255u8).collect::<Vec<u8>>()
    );
    assert_eq!(
        apk.read_asset("data/unicode-\u{e4}.txt").unwrap(),
        "\u{feff}héllo".as_bytes()
    );
    let _ = std::fs::remove_file(&path);
}

#[test]
fn read_asset_rejects_traversal_and_absolute_paths() {
    let path = synthetic_apk();
    let apk = Apk::load(&path).unwrap();
    for bad in [
        "../outside.txt",
        "assets/../AndroidManifest.xml",
        "assets/sub/../../outside.txt",
        "..\\outside.txt",
        "assets\\..\\outside.txt",
        "assets/./../hello.txt",
    ] {
        let err = apk.read_asset(bad).unwrap_err();
        assert!(
            err.contains("asset path traversal"),
            "{bad:?}: expected traversal error, got {err:?}"
        );
    }
    for bad in [
        "/etc/passwd",
        "/assets/hello.txt",
        "\\assets\\hello.txt",
        "C:\\Windows\\win.ini",
        "C:/assets/hello.txt",
        "c:hello.txt",
        "/",
    ] {
        let err = apk.read_asset(bad).unwrap_err();
        assert!(
            err.contains("absolute asset path"),
            "{bad:?}: expected absolute error, got {err:?}"
        );
    }
    for bad in ["", ".", "assets"] {
        let err = apk.read_asset(bad).unwrap_err();
        assert!(
            err.contains("empty asset path") || err.contains("asset path is a directory"),
            "{bad:?}: unexpected error {err:?}"
        );
    }
    let err = apk.read_asset("assets\0/hello.txt").unwrap_err();
    assert!(err.contains("NUL") || err.contains("asset not found"), "unexpected error {err:?}");
    let _ = std::fs::remove_file(&path);
}

#[test]
fn read_asset_missing_or_directory_fails_cleanly() {
    let path = synthetic_apk();
    let apk = Apk::load(&path).unwrap();
    for bad in ["nope.txt", "assets/nope.txt", "sub", "assets/sub/", "empty_dir"] {
        let err = apk.read_asset(bad).unwrap_err();
        assert!(
            err.contains("asset not found"),
            "{bad:?}: expected not-found error, got {err:?}"
        );
    }
    let _ = std::fs::remove_file(&path);
}

#[test]
fn has_entry_is_exact_and_covers_directories() {
    let path = synthetic_apk();
    let apk = Apk::load(&path).unwrap();
    assert!(apk.has_entry("assets/hello.txt"));
    assert!(apk.has_entry("assets/empty_dir/"));
    assert!(apk.has_entry("res/raw/thing.txt"));
    assert!(apk.has_entry("../outside.txt"));
    assert!(!apk.has_entry("hello.txt"));
    assert!(!apk.has_entry("assets"));
    assert!(!apk.has_entry("assets/"));
    assert!(!apk.has_entry("assets/hello.txt/"));
    let _ = std::fs::remove_file(&path);
}
