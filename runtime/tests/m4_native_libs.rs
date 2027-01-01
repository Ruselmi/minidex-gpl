// SPDX-License-Identifier: GPL-3.0-or-later
//! Native library listing, extraction, and ELF header reporting on `Apk`.

use minidex_runtime::apk::{parse_elf_header, Apk, ElfInfo};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn temp_dir(tag: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let seq = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "minidex-m4-{}-{}-{}",
        tag,
        std::process::id(),
        seq
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn demo_apk() -> Apk {
    Apk::load(&fixture("native_lib_demo.apk")).unwrap()
}

#[test]
fn fixture_manifest_still_parses() {
    let apk = demo_apk();
    assert_eq!(apk.manifest.package, "com.example.native_lib_demo");
    assert_eq!(apk.manifest.min_sdk, Some(37));
    assert_eq!(apk.manifest.target_sdk, Some(37));
    assert_eq!(
        apk.manifest.application_label.as_deref(),
        Some("Native Lib Demo")
    );
    assert_eq!(
        apk.manifest.main_activity.as_deref(),
        Some("com.example.native_lib_demo.MainActivity")
    );
}

#[test]
fn native_libs_lists_only_direct_so_entries_sorted() {
    let apk = demo_apk();
    assert_eq!(
        apk.native_libs(),
        vec![
            (
                "arm64-v8a".to_string(),
                "lib/arm64-v8a/libnative_demo.so".to_string()
            ),
            (
                "arm64-v8a".to_string(),
                "lib/arm64-v8a/libnotelf.so".to_string()
            ),
            (
                "armeabi-v7a".to_string(),
                "lib/armeabi-v7a/libnative_demo.so".to_string()
            ),
            (
                "x86_64".to_string(),
                "lib/x86_64/libnative_demo.so".to_string()
            ),
        ]
    );
    let all = apk.native_libs();
    assert!(!all.iter().any(|(_, p)| p.ends_with("README.txt")));
    assert!(!all.iter().any(|(_, p)| p.contains("nested")));
    assert!(!all.iter().any(|(_, p)| p.contains("evil")));
    assert!(!all.iter().any(|(abi, _)| abi == ".."));
}

#[test]
fn demo_apk_without_native_libs_returns_empty() {
    let apk = Apk::load(&fixture("demo.apk")).unwrap();
    assert!(apk.native_libs().is_empty());
}

#[test]
fn native_lib_info_reports_elf_class_and_arch() {
    let apk = demo_apk();
    let arm64 = apk.native_lib_info("arm64-v8a", "libnative_demo.so").unwrap();
    assert_eq!(
        arm64,
        ElfInfo {
            bits: 64,
            little_endian: true,
            machine: 183,
            arch: "aarch64".to_string(),
        }
    );
    let v7 = apk
        .native_lib_info("armeabi-v7a", "libnative_demo.so")
        .unwrap();
    assert_eq!(v7.bits, 32);
    assert_eq!(v7.machine, 40);
    assert_eq!(v7.arch, "arm");
    let x64 = apk.native_lib_info("x86_64", "libnative_demo.so").unwrap();
    assert_eq!(x64.bits, 64);
    assert_eq!(x64.machine, 62);
    assert_eq!(x64.arch, "x86_64");

    let err = apk.native_lib_info("arm64-v8a", "libnotelf.so").unwrap_err();
    assert!(err.contains("not an ELF"), "unexpected error {err:?}");
    let err = apk.native_lib_info("arm64-v8a", "libmissing.so").unwrap_err();
    assert_eq!(
        err,
        "native lib not found: lib/arm64-v8a/libmissing.so"
    );
}

#[test]
fn extract_native_lib_writes_matching_bytes() {
    let apk = demo_apk();
    let dest = temp_dir("extract");
    let real_libs: Vec<(String, String)> = apk
        .native_libs()
        .into_iter()
        .filter(|(_, p)| p.ends_with("/libnative_demo.so"))
        .collect();
    assert_eq!(real_libs.len(), 3);
    for (i, (abi, entry)) in real_libs.iter().enumerate() {
        let name = entry.rsplit('/').next().unwrap();
        let target = temp_dir(&format!("extract-{i}"));
        let out = apk.extract_native_lib(abi, name, &target).unwrap();
        assert_eq!(out, target.join(name));
        assert!(out.starts_with(&target));
        let written = std::fs::read(&out).unwrap();
        assert_eq!(written, apk.read(entry).unwrap());
        assert_eq!(&written[0..4], b"\x7fELF");
        let _ = std::fs::remove_dir_all(&target);
    }
    // Extraction into a directory that does not exist yet creates it.
    let nested = dest.join("deep").join("libs");
    let out = apk
        .extract_native_lib("arm64-v8a", "libnative_demo.so", &nested)
        .unwrap();
    assert_eq!(out, nested.join("libnative_demo.so"));
    assert!(out.is_file());
    let _ = std::fs::remove_dir_all(&dest);
}

#[test]
fn extract_native_lib_rejects_traversal_and_malformed_parts() {
    let apk = demo_apk();
    let dest = temp_dir("refuse");
    for abi in [
        "",
        ".",
        "..",
        "../arm64-v8a",
        "arm64-v8a/..",
        "arm64-v8a/sub",
        "arm64-v8a\\..",
        "..\\arm64-v8a",
        "/arm64-v8a",
        "C:arm64-v8a",
        "arm64-v8a\0",
    ] {
        let err = apk
            .extract_native_lib(abi, "libnative_demo.so", &dest)
            .unwrap_err();
        assert!(
            err.contains("invalid native lib abi"),
            "{abi:?}: unexpected error {err:?}"
        );
    }
    for name in [
        "",
        ".",
        "..",
        "../libnative_demo.so",
        "sub/libnative_demo.so",
        "nested/libnative_demo.so",
        "..\\libnative_demo.so",
        "/libnative_demo.so",
        "C:libnative_demo.so",
        "libnative_demo.so\0",
        ".so",
        "..so",
        ".hidden.so",
    ] {
        let err = apk
            .extract_native_lib("arm64-v8a", name, &dest)
            .unwrap_err();
        assert!(
            err.contains("invalid native lib name"),
            "{name:?}: unexpected error {err:?}"
        );
    }
    for name in ["libnative_demo.txt", "libnative_demo", "README.txt"] {
        let err = apk
            .extract_native_lib("arm64-v8a", name, &dest)
            .unwrap_err();
        assert!(
            err.contains("native lib name must end with .so"),
            "{name:?}: unexpected error {err:?}"
        );
    }
    assert_eq!(std::fs::read_dir(&dest).unwrap().count(), 0);
    let _ = std::fs::remove_dir_all(&dest);
}

#[test]
fn extract_native_lib_refuses_non_elf_and_missing_entries() {
    let apk = demo_apk();
    let dest = temp_dir("nonelf");
    let err = apk
        .extract_native_lib("arm64-v8a", "libnotelf.so", &dest)
        .unwrap_err();
    assert_eq!(err, "not an ELF shared library: lib/arm64-v8a/libnotelf.so");
    assert!(!dest.join("libnotelf.so").exists());

    for (abi, name) in [
        ("arm64-v8a", "libmissing.so"),
        ("arm64-v8a", "libdeep.so"),
        ("mips", "libnative_demo.so"),
        ("..", "evil.so"),
    ] {
        let err = apk.extract_native_lib(abi, name, &dest).unwrap_err();
        assert!(
            err.contains("native lib not found") || err.contains("invalid native lib abi"),
            "{abi}/{name}: unexpected error {err:?}"
        );
        assert!(!dest.join(name).exists());
    }
    // README.txt is present but not a .so name.
    let err = apk
        .extract_native_lib("arm64-v8a", "README.txt", &dest)
        .unwrap_err();
    assert!(err.contains("must end with .so"), "unexpected error {err:?}");
    assert_eq!(std::fs::read_dir(&dest).unwrap().count(), 0);
    let _ = std::fs::remove_dir_all(&dest);
}

fn elf_bytes(bits: u8, data: u8, machine: u16, be: bool, len: usize) -> Vec<u8> {
    let mut b = vec![0u8; len];
    b[0..4].copy_from_slice(b"\x7fELF");
    b[4] = bits;
    b[5] = data;
    b[6] = 1;
    if len >= 20 {
        let m = if be {
            machine.to_be_bytes()
        } else {
            machine.to_le_bytes()
        };
        b[18..20].copy_from_slice(&m);
    }
    b
}

#[test]
fn parse_elf_header_classifies_known_machines() {
    let cases = [
        (1u8, 3u16, 32u8, "x86"),
        (1, 40, 32, "arm"),
        (1, 8, 32, "mips"),
        (2, 62, 64, "x86_64"),
        (2, 183, 64, "aarch64"),
        (2, 243, 64, "riscv"),
    ];
    for (class, machine, bits, arch) in cases {
        let info = parse_elf_header(&elf_bytes(class, 1, machine, false, 64)).unwrap();
        assert_eq!(info.bits, bits, "machine {machine}");
        assert_eq!(info.machine, machine);
        assert_eq!(info.arch, arch);
        assert!(info.little_endian);
    }
    let unknown = parse_elf_header(&elf_bytes(2, 1, 0x1234, false, 64)).unwrap();
    assert_eq!(unknown.machine, 0x1234);
    assert_eq!(unknown.arch, "unknown");
    let be = parse_elf_header(&elf_bytes(1, 2, 40, true, 64)).unwrap();
    assert!(!be.little_endian);
    assert_eq!(be.machine, 40);
    assert_eq!(be.arch, "arm");
}

#[test]
fn parse_elf_header_rejects_bad_input() {
    let err = parse_elf_header(b"").unwrap_err();
    assert!(err.contains("truncated"), "unexpected error {err:?}");
    let err = parse_elf_header(b"\x7fELF").unwrap_err();
    assert!(err.contains("truncated"), "unexpected error {err:?}");
    let mut bad = elf_bytes(2, 1, 183, false, 64);
    bad[0] = b'M';
    let err = parse_elf_header(&bad).unwrap_err();
    assert_eq!(err, "not an ELF file");
    let err = parse_elf_header(&elf_bytes(3, 1, 183, false, 64)).unwrap_err();
    assert_eq!(err, "unsupported ELF class: 3");
    let err = parse_elf_header(&elf_bytes(2, 0, 183, false, 64)).unwrap_err();
    assert_eq!(err, "unsupported ELF data encoding: 0");
}
