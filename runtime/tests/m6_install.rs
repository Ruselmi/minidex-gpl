// SPDX-License-Identifier: GPL-3.0-or-later
//! M6 install fixture: tests/fixtures/install_demo.apk
//! (scripts/build_install_apk.py) is a minimal unsigned APK with
//! minSdkVersion 24 / targetSdkVersion 35, a launcher MainActivity and a
//! classes.dex. The first test validates the manifest and dex and launches
//! it through the runtime. The second test checks that Android build-tools
//! apksigner can sign and verify the fixture when available, skipping
//! gracefully otherwise.
use minidex_runtime::android::AppSession;
use minidex_runtime::apk::{Apk, ComponentKind};
use minidex_runtime::render::render_text;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn fixture_path() -> PathBuf {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/install_demo.apk"
    ))
    .to_path_buf()
}

#[test]
fn m6_install_fixture_manifest_and_dex() {
    let path = fixture_path();
    let apk = Apk::load(&path).expect("load install_demo.apk");

    assert_eq!(apk.manifest.package, "install.demo");
    assert_eq!(apk.manifest.min_sdk, Some(24));
    assert_eq!(apk.manifest.target_sdk, Some(35));
    assert_eq!(apk.manifest.version_code, Some(1));
    assert_eq!(
        apk.manifest.main_activity.as_deref(),
        Some("install.demo.MainActivity")
    );
    assert_eq!(
        apk.manifest.application_label.as_deref(),
        Some("Install Demo")
    );

    let activity = apk
        .manifest
        .components
        .iter()
        .find(|c| c.kind == ComponentKind::Activity)
        .expect("activity component in manifest");
    assert_eq!(activity.name, "install.demo.MainActivity");
    assert_eq!(activity.exported, Some(true));

    assert!(apk.has_entry("AndroidManifest.xml"));
    assert!(apk.has_entry("classes.dex"));
    assert!(apk.dex_files.iter().any(|d| d == "classes.dex"));
    let dexes = apk.load_dexes().expect("parse classes.dex");
    assert!(!dexes.is_empty(), "no dex loaded from fixture");
    let dex_bytes = apk.read("classes.dex").expect("read classes.dex");
    assert!(
        dex_bytes.starts_with(b"dex\n"),
        "classes.dex has no dex magic"
    );

    let mut out: Vec<u8> = Vec::new();
    {
        let mut session = AppSession::launch(&path, &mut out).expect("launch install_demo.apk");
        let root = session
            .vm
            .get_object_field(
                &session.activity,
                "Landroid/app/Activity;->contentView:Landroid/view/View;",
            )
            .expect("activity contentView");
        let tree = render_text(&mut session.vm, &root).expect("render text");
        assert!(
            tree.contains("\"Install Demo\""),
            "unexpected render tree: {tree}"
        );
    }
    let log = String::from_utf8(out).expect("utf-8 log");
    assert!(
        log.contains("I/InstallDemo: ready package=install.demo"),
        "missing InstallDemo log line in:\n{log}"
    );
}

fn find_apksigner() -> Option<PathBuf> {
    if let Some(p) = env::var_os("APKSIGNER") {
        let p = PathBuf::from(p);
        if p.is_file() {
            return Some(p);
        }
    }
    let exe_names: &[&str] = if cfg!(windows) {
        &["apksigner.bat", "apksigner"]
    } else {
        &["apksigner"]
    };
    for dir in env::split_paths(&env::var_os("PATH").unwrap_or_default()) {
        for name in exe_names {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    let mut roots: Vec<PathBuf> = Vec::new();
    for var in ["ANDROID_HOME", "ANDROID_SDK_ROOT"] {
        if let Some(v) = env::var_os(var) {
            roots.push(PathBuf::from(v).join("build-tools"));
        }
    }
    if let Some(home) = env::var_os("HOME").or_else(|| env::var_os("USERPROFILE")) {
        roots.push(PathBuf::from(home).join(".capy").join("work").join("build-tools"));
    }
    let mut candidates: Vec<PathBuf> = Vec::new();
    for root in roots {
        let Ok(entries) = fs::read_dir(&root) else {
            continue;
        };
        for entry in entries.flatten() {
            for name in exe_names {
                let candidate = entry.path().join(name);
                if candidate.is_file() {
                    candidates.push(candidate);
                }
            }
        }
    }
    candidates.sort();
    candidates.pop()
}

struct Apksigner {
    program: PathBuf,
    prefix: Vec<String>,
}

impl Apksigner {
    fn discover() -> Option<Self> {
        let path = find_apksigner()?;
        let dir = path.parent()?;
        let jar = dir.join("lib").join("apksigner.jar");
        if jar.is_file() && find_on_path("java").is_some() {
            return Some(Apksigner {
                program: PathBuf::from("java"),
                prefix: vec!["-jar".into(), jar.to_string_lossy().into_owned()],
            });
        }
        if path.extension().and_then(|e| e.to_str()) == Some("bat") {
            return Some(Apksigner {
                program: PathBuf::from("cmd"),
                prefix: vec!["/C".into(), path.to_string_lossy().into_owned()],
            });
        }
        Some(Apksigner {
            program: path,
            prefix: Vec::new(),
        })
    }

    fn run(&self, args: &[&str]) -> std::io::Result<std::process::Output> {
        let mut cmd = Command::new(&self.program);
        cmd.args(&self.prefix).args(args);
        cmd.output()
    }
}

fn find_on_path(name: &str) -> Option<PathBuf> {
    for dir in env::split_paths(&env::var_os("PATH").unwrap_or_default()) {
        for ext in ["", ".exe", ".bat", ".cmd"] {
            let candidate = dir.join(format!("{name}{ext}"));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

#[test]
fn m6_apksigner_signing_roundtrip_if_available() {
    let Some(signer) = Apksigner::discover() else {
        eprintln!("apksigner not found; skipping signing validation");
        return;
    };
    let version = match signer.run(&["--version"]) {
        Ok(out) if out.status.success() => {
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        }
        Ok(out) => {
            eprintln!(
                "apksigner --version failed ({}); skipping signing validation",
                out.status
            );
            return;
        }
        Err(e) => {
            eprintln!("apksigner not runnable ({e}); skipping signing validation");
            return;
        }
    };
    assert!(
        version.chars().any(|c| c.is_ascii_digit()),
        "unexpected apksigner version: {version:?}"
    );

    let Some(keytool) = find_on_path("keytool") else {
        eprintln!("keytool not found; skipping signing validation");
        return;
    };
    let tmp = env::temp_dir().join(format!("minidex-m6-sign-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).expect("create temp dir");
    let keystore = tmp.join("install-debug.jks");
    let signed = tmp.join("install_demo-signed.apk");

    let gen = Command::new(&keytool)
        .args([
            "-genkeypair",
            "-keystore",
            keystore.to_str().unwrap(),
            "-storepass",
            "android",
            "-keypass",
            "android",
            "-alias",
            "androiddebugkey",
            "-keyalg",
            "RSA",
            "-keysize",
            "2048",
            "-validity",
            "10000",
            "-dname",
            "CN=Android Debug,O=Android,C=US",
        ])
        .output();
    let gen_ok = match gen {
        Ok(out) if out.status.success() => true,
        Ok(out) => {
            eprintln!(
                "keytool failed ({}); skipping signing validation",
                out.status
            );
            false
        }
        Err(e) => {
            eprintln!("keytool not runnable ({e}); skipping signing validation");
            false
        }
    };
    if !gen_ok {
        let _ = fs::remove_dir_all(&tmp);
        return;
    }

    let src = fixture_path();
    let sign = signer
        .run(&[
            "sign",
            "--ks",
            keystore.to_str().unwrap(),
            "--ks-pass",
            "pass:android",
            "--key-pass",
            "pass:android",
            "--out",
            signed.to_str().unwrap(),
            src.to_str().unwrap(),
        ])
        .expect("run apksigner sign");
    assert!(
        sign.status.success(),
        "apksigner sign failed:\n{}{}",
        String::from_utf8_lossy(&sign.stdout),
        String::from_utf8_lossy(&sign.stderr)
    );

    let verify = signer
        .run(&["verify", "--verbose", signed.to_str().unwrap()])
        .expect("run apksigner verify");
    assert!(
        verify.status.success(),
        "apksigner verify failed:\n{}{}",
        String::from_utf8_lossy(&verify.stdout),
        String::from_utf8_lossy(&verify.stderr)
    );
    let verify_out = String::from_utf8_lossy(&verify.stdout);
    assert!(
        verify_out.contains("Verified using v2 scheme (APK Signature Scheme v2): true"),
        "signed APK lacks v2 signature:\n{verify_out}"
    );

    let signed_apk = Apk::load(&signed).expect("load signed apk");
    assert_eq!(signed_apk.manifest.package, "install.demo");
    assert!(signed_apk.has_entry("classes.dex"));

    let _ = fs::remove_dir_all(&tmp);
}
