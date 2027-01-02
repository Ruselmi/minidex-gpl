// SPDX-License-Identifier: GPL-3.0-or-later
//! Runtime APK install pipeline: validation, staging/rollback, ABI asset
//! extraction, in-memory registry, uninstall, launch intents, and signature
//! block sanity checks.

use minidex_runtime::apk_install::{
    inspect_signature, PackageRegistry, InstallOptions, SignatureInfo, FLAG_ACTIVITY_NEW_TASK,
    LAUNCHER_CATEGORY, LAUNCH_ACTION,
};
use std::fs;
use std::io::Write;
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
        "minidex-apk-install-{}-{}-{}",
        tag,
        std::process::id(),
        seq
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn dir_entries(dir: &Path) -> Vec<String> {
    let Ok(rd) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<String> = rd
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    out.sort();
    out
}

// ---------------------------------------------------------------------------
// AXML test manifest builder
// ---------------------------------------------------------------------------

#[derive(Clone)]
enum Val {
    S(String),
    I(u32),
    B(bool),
}

struct Axml {
    strings: Vec<String>,
    chunks: Vec<u8>,
}

impl Axml {
    fn new() -> Self {
        Axml {
            strings: Vec::new(),
            chunks: Vec::new(),
        }
    }

    fn idx(&mut self, s: &str) -> u32 {
        if let Some(i) = self.strings.iter().position(|x| x == s) {
            i as u32
        } else {
            self.strings.push(s.to_string());
            (self.strings.len() - 1) as u32
        }
    }

    fn start(&mut self, name: &str, attrs: &[(&str, Val)]) {
        let name_idx = self.idx(name);
        let mut body = Vec::new();
        for (an, av) in attrs {
            let an_idx = self.idx(an);
            body.extend_from_slice(&0xffff_ffffu32.to_le_bytes());
            body.extend_from_slice(&an_idx.to_le_bytes());
            body.extend_from_slice(&0xffff_ffffu32.to_le_bytes());
            body.extend_from_slice(&8u16.to_le_bytes());
            body.push(0);
            match av {
                Val::S(s) => {
                    let i = self.idx(s);
                    body.push(0x03);
                    body.extend_from_slice(&i.to_le_bytes());
                }
                Val::I(v) => {
                    body.push(0x10);
                    body.extend_from_slice(&v.to_le_bytes());
                }
                Val::B(b) => {
                    body.push(0x12);
                    body.extend_from_slice(&(*b as u32).to_le_bytes());
                }
            }
        }
        let size = (16 + 20 + body.len()) as u32;
        let mut c = Vec::new();
        c.extend_from_slice(&0x0102u16.to_le_bytes());
        c.extend_from_slice(&16u16.to_le_bytes());
        c.extend_from_slice(&size.to_le_bytes());
        c.extend_from_slice(&0u32.to_le_bytes());
        c.extend_from_slice(&0xffff_ffffu32.to_le_bytes());
        c.extend_from_slice(&0xffff_ffffu32.to_le_bytes());
        c.extend_from_slice(&name_idx.to_le_bytes());
        c.extend_from_slice(&20u16.to_le_bytes());
        c.extend_from_slice(&20u16.to_le_bytes());
        c.extend_from_slice(&(attrs.len() as u16).to_le_bytes());
        c.extend_from_slice(&0u16.to_le_bytes());
        c.extend_from_slice(&0u16.to_le_bytes());
        c.extend_from_slice(&0u16.to_le_bytes());
        c.extend_from_slice(&body);
        self.chunks.extend_from_slice(&c);
    }

    fn end(&mut self, name: &str) {
        let idx = self.idx(name);
        let mut c = Vec::new();
        c.extend_from_slice(&0x0103u16.to_le_bytes());
        c.extend_from_slice(&16u16.to_le_bytes());
        c.extend_from_slice(&24u32.to_le_bytes());
        c.extend_from_slice(&0u32.to_le_bytes());
        c.extend_from_slice(&0xffff_ffffu32.to_le_bytes());
        c.extend_from_slice(&0xffff_ffffu32.to_le_bytes());
        c.extend_from_slice(&idx.to_le_bytes());
        self.chunks.extend_from_slice(&c);
    }

    fn finish(self) -> Vec<u8> {
        let pool = utf16_pool(&self.strings);
        let total = 8 + pool.len() + self.chunks.len();
        let mut out = Vec::new();
        out.extend_from_slice(&0x0003u16.to_le_bytes());
        out.extend_from_slice(&8u16.to_le_bytes());
        out.extend_from_slice(&(total as u32).to_le_bytes());
        out.extend_from_slice(&pool);
        out.extend_from_slice(&self.chunks);
        out
    }
}

fn utf16_pool(strings: &[String]) -> Vec<u8> {
    let n = strings.len();
    let mut data = Vec::new();
    let mut offsets = Vec::new();
    for s in strings {
        offsets.push(data.len() as u32);
        let units: Vec<u16> = s.encode_utf16().collect();
        data.extend_from_slice(&(units.len() as u16).to_le_bytes());
        for u in units {
            data.extend_from_slice(&u.to_le_bytes());
        }
        data.extend_from_slice(&0u16.to_le_bytes());
    }
    while data.len() % 4 != 0 {
        data.push(0);
    }
    let strings_start = (28 + 4 * n) as u32;
    let size = strings_start as usize + data.len();
    let mut c = Vec::new();
    c.extend_from_slice(&0x0001u16.to_le_bytes());
    c.extend_from_slice(&28u16.to_le_bytes());
    c.extend_from_slice(&(size as u32).to_le_bytes());
    c.extend_from_slice(&(n as u32).to_le_bytes());
    c.extend_from_slice(&0u32.to_le_bytes());
    c.extend_from_slice(&0u32.to_le_bytes());
    c.extend_from_slice(&strings_start.to_le_bytes());
    c.extend_from_slice(&0u32.to_le_bytes());
    for o in offsets {
        c.extend_from_slice(&o.to_le_bytes());
    }
    c.extend_from_slice(&data);
    c
}

fn synthetic_manifest(package: &str, version_code: u32) -> Vec<u8> {
    let mut x = Axml::new();
    x.start(
        "manifest",
        &[
            ("package", Val::S(package.into())),
            ("versionCode", Val::I(version_code)),
            ("versionName", Val::S("4.2".into())),
        ],
    );
    x.start(
        "uses-sdk",
        &[
            ("minSdkVersion", Val::I(24)),
            ("targetSdkVersion", Val::I(37)),
        ],
    );
    x.end("uses-sdk");
    for perm in [
        "android.permission.INTERNET",
        "android.permission.CAMERA",
        "android.permission.INTERNET",
    ] {
        x.start("uses-permission", &[("name", Val::S(perm.into()))]);
        x.end("uses-permission");
    }
    x.start(
        "uses-permission-sdk-23",
        &[("name", Val::S("android.permission.POST_NOTIFICATIONS".into()))],
    );
    x.end("uses-permission-sdk-23");
    x.start("application", &[("label", Val::S("Install Test".into()))]);
    x.start(
        "activity",
        &[
            ("name", Val::S(".MainActivity".into())),
            ("exported", Val::B(true)),
        ],
    );
    x.start("intent-filter", &[]);
    x.start(
        "action",
        &[("name", Val::S("android.intent.action.MAIN".into()))],
    );
    x.end("action");
    x.start(
        "category",
        &[("name", Val::S("android.intent.category.LAUNCHER".into()))],
    );
    x.end("category");
    x.end("intent-filter");
    x.end("activity");
    x.start(
        "activity",
        &[
            ("name", Val::S(".SecondActivity".into())),
            ("exported", Val::B(false)),
        ],
    );
    x.end("activity");
    x.start(
        "service",
        &[
            ("name", Val::S(".SyncService".into())),
            ("exported", Val::B(false)),
        ],
    );
    x.end("service");
    x.start(
        "receiver",
        &[
            ("name", Val::S(".BootReceiver".into())),
            ("exported", Val::B(true)),
        ],
    );
    x.end("receiver");
    x.start(
        "provider",
        &[
            ("name", Val::S(".DataProvider".into())),
            ("exported", Val::B(false)),
        ],
    );
    x.end("provider");
    x.end("application");
    x.end("manifest");
    x.finish()
}

fn build_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut cursor = std::io::Cursor::new(Vec::new());
    {
        let mut zw = zip::ZipWriter::new(&mut cursor);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        for (name, data) in entries {
            zw.start_file(*name, opts).unwrap();
            zw.write_all(data).unwrap();
        }
        zw.finish().unwrap();
    }
    cursor.into_inner()
}

fn synthetic_apk(extra: &[(&str, &[u8])]) -> Vec<u8> {
    let manifest = synthetic_manifest("com.example.installtest", 42);
    let nested: Vec<u8> = (0..=255u8).collect();
    let mut owned: Vec<(String, Vec<u8>)> = vec![
        ("AndroidManifest.xml".into(), manifest),
        ("classes.dex".into(), b"dex\n041\0".to_vec()),
        ("assets/hello.txt".into(), b"hello asset".to_vec()),
        ("assets/sub/nested.bin".into(), nested),
    ];
    for (name, data) in extra {
        owned.push(((*name).to_string(), data.to_vec()));
    }
    let refs: Vec<(&str, &[u8])> = owned
        .iter()
        .map(|(n, d)| (n.as_str(), d.as_slice()))
        .collect();
    build_zip(&refs)
}

fn write_temp(base: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let dir = base.join("apks");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    fs::write(&path, bytes).unwrap();
    path
}

// ---------------------------------------------------------------------------
// Signature block helpers (test-side synthetic signer framing)
// ---------------------------------------------------------------------------

fn lp(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(4 + data.len());
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(data);
    out
}

fn v2_block_value() -> Vec<u8> {
    let mut signer = Vec::new();
    signer.extend_from_slice(&lp(b"fake signed data"));
    signer.extend_from_slice(&lp(&lp(b"fake signature")));
    signer.extend_from_slice(&lp(b"fake public key"));
    lp(&lp(&signer))
}

fn v3_block_value() -> Vec<u8> {
    let mut signer = Vec::new();
    signer.extend_from_slice(&lp(b"fake signed data"));
    signer.extend_from_slice(&24u32.to_le_bytes());
    signer.extend_from_slice(&37u32.to_le_bytes());
    signer.extend_from_slice(&lp(&lp(b"fake signature")));
    signer.extend_from_slice(&lp(b"fake public key"));
    lp(&lp(&signer))
}

fn find_eocd(bytes: &[u8]) -> usize {
    let mut pos = bytes.len() - 22;
    loop {
        if &bytes[pos..pos + 4] == b"PK\x05\x06" {
            let comment_len = u16::from_le_bytes([bytes[pos + 20], bytes[pos + 21]]) as usize;
            if pos + 22 + comment_len == bytes.len() {
                return pos;
            }
        }
        if pos == 0 {
            panic!("EOCD not found");
        }
        pos -= 1;
    }
}

fn insert_signing_block(zip_bytes: &[u8], pairs: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let eocd_pos = find_eocd(zip_bytes);
    let cd_offset = u32::from_le_bytes(
        zip_bytes[eocd_pos + 16..eocd_pos + 20]
            .try_into()
            .unwrap(),
    ) as usize;
    let mut pair_bytes = Vec::new();
    for (id, value) in pairs {
        pair_bytes.extend_from_slice(&((4 + value.len()) as u64).to_le_bytes());
        pair_bytes.extend_from_slice(&id.to_le_bytes());
        pair_bytes.extend_from_slice(value);
    }
    let size_field = (pair_bytes.len() + 24) as u64;
    let mut block = Vec::new();
    block.extend_from_slice(&size_field.to_le_bytes());
    block.extend_from_slice(&pair_bytes);
    block.extend_from_slice(&size_field.to_le_bytes());
    block.extend_from_slice(b"APK Sig Block 42");
    let total = block.len();
    let mut out = Vec::with_capacity(zip_bytes.len() + total);
    out.extend_from_slice(&zip_bytes[..cd_offset]);
    out.extend_from_slice(&block);
    out.extend_from_slice(&zip_bytes[cd_offset..]);
    let new_eocd = eocd_pos + total;
    let new_cd_offset = (cd_offset + total) as u32;
    out[new_eocd + 16..new_eocd + 20].copy_from_slice(&new_cd_offset.to_le_bytes());
    out
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[test]
fn install_demo_fixture_registers_package_and_uninstalls() {
    let base = temp_dir("demo");
    let root = base.join("data");
    let mut registry = PackageRegistry::new();
    let source = fixture("install_demo.apk");

    let record = registry
        .install(&source, &root, &InstallOptions::default())
        .expect("install install_demo.apk");

    assert_eq!(record.package, "install.demo");
    assert_eq!(record.version_code, Some(1));
    assert_eq!(record.version_name.as_deref(), Some("1.0"));
    assert_eq!(record.min_sdk, Some(24));
    assert_eq!(record.target_sdk, Some(35));
    assert_eq!(record.label.as_deref(), Some("Install Demo"));
    assert_eq!(
        record.main_activity.as_deref(),
        Some("install.demo.MainActivity")
    );
    assert_eq!(record.activities, vec!["install.demo.MainActivity".to_string()]);
    assert!(record.services.is_empty());
    assert!(record.receivers.is_empty());
    assert!(record.providers.is_empty());
    assert!(record.permissions.is_empty());
    assert!(record.native_libs.is_empty());
    assert!(record.assets.is_empty());
    assert!(record.abi.is_none());
    assert_eq!(record.data_dir, root.join("install.demo"));
    assert_eq!(record.base_apk, root.join("install.demo").join("base.apk"));
    assert_eq!(
        fs::read(&record.base_apk).unwrap(),
        fs::read(&source).unwrap()
    );
    assert_eq!(
        record.apk_size,
        fs::metadata(&source).unwrap().len()
    );
    assert_eq!(record.signature, SignatureInfo::default());
    assert!(!record.signature.is_signed());

    assert!(registry.is_installed("install.demo"));
    assert_eq!(registry.len(), 1);
    assert_eq!(registry.list().len(), 1);
    assert_eq!(registry.get("install.demo").unwrap().package, "install.demo");

    let intent = registry.launch_intent("install.demo").expect("launch intent");
    assert_eq!(intent.action, LAUNCH_ACTION);
    assert_eq!(intent.categories, vec![LAUNCHER_CATEGORY.to_string()]);
    assert_eq!(intent.package, "install.demo");
    assert_eq!(intent.activity, "install.demo.MainActivity");
    assert_eq!(intent.component, "install.demo/install.demo.MainActivity");
    assert_eq!(intent.flags, FLAG_ACTIVITY_NEW_TASK);
    assert_eq!(intent.flags, 0x1000_0000);

    let removed = registry.uninstall("install.demo").expect("uninstall");
    assert_eq!(removed.package, "install.demo");
    assert!(!root.join("install.demo").exists());
    assert!(registry.is_empty());
    assert!(dir_entries(&root).is_empty());
    assert!(registry.launch_intent("install.demo").is_err());
    assert!(registry.uninstall("install.demo").is_err());

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn synthetic_install_records_components_permissions_and_assets() {
    let base = temp_dir("synthetic");
    let root = base.join("data");
    let apk_path = write_temp(&base, "synthetic.apk", &synthetic_apk(&[]));
    let mut registry = PackageRegistry::new();

    let record = registry
        .install(&apk_path, &root, &InstallOptions::default())
        .expect("install synthetic apk");

    assert_eq!(record.package, "com.example.installtest");
    assert_eq!(record.version_code, Some(42));
    assert_eq!(record.version_name.as_deref(), Some("4.2"));
    assert_eq!(record.min_sdk, Some(24));
    assert_eq!(record.target_sdk, Some(37));
    assert_eq!(record.label.as_deref(), Some("Install Test"));
    assert_eq!(
        record.main_activity.as_deref(),
        Some("com.example.installtest.MainActivity")
    );
    assert_eq!(
        record.activities,
        vec![
            "com.example.installtest.MainActivity".to_string(),
            "com.example.installtest.SecondActivity".to_string()
        ]
    );
    assert_eq!(
        record.services,
        vec!["com.example.installtest.SyncService".to_string()]
    );
    assert_eq!(
        record.receivers,
        vec!["com.example.installtest.BootReceiver".to_string()]
    );
    assert_eq!(
        record.providers,
        vec!["com.example.installtest.DataProvider".to_string()]
    );
    assert_eq!(
        record.permissions,
        vec![
            "android.permission.INTERNET".to_string(),
            "android.permission.CAMERA".to_string(),
            "android.permission.POST_NOTIFICATIONS".to_string()
        ]
    );
    assert_eq!(
        record.assets,
        vec!["hello.txt".to_string(), "sub/nested.bin".to_string()]
    );
    let assets_dir = record.data_dir.join("assets");
    assert_eq!(
        fs::read(assets_dir.join("hello.txt")).unwrap(),
        b"hello asset"
    );
    assert_eq!(
        fs::read(assets_dir.join("sub/nested.bin")).unwrap(),
        (0..=255u8).collect::<Vec<u8>>()
    );

    let intent = registry.launch_intent("com.example.installtest").unwrap();
    assert_eq!(
        intent.component,
        "com.example.installtest/com.example.installtest.MainActivity"
    );
    let second = registry
        .launch_intent_for_activity("com.example.installtest", ".SecondActivity")
        .unwrap();
    assert_eq!(
        second.component,
        "com.example.installtest/com.example.installtest.SecondActivity"
    );
    let short = registry
        .launch_intent_for_activity("com.example.installtest", "SyncService")
        .unwrap_err();
    assert!(short.contains("activity not found"), "unexpected error: {short}");

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn native_libs_are_extracted_for_the_selected_abi_only() {
    let base = temp_dir("native");
    let root = base.join("data");
    let mut registry = PackageRegistry::new();
    let source = fixture("native_lib_demo.apk");

    let opts = InstallOptions {
        abi: Some("x86_64".to_string()),
        ..InstallOptions::default()
    };
    let record = registry
        .install(&source, &root, &opts)
        .expect("install native_lib_demo for x86_64");

    assert_eq!(record.package, "com.example.native_lib_demo");
    assert_eq!(record.abi.as_deref(), Some("x86_64"));
    assert_eq!(
        record.native_libs,
        vec!["lib/x86_64/libnative_demo.so".to_string()]
    );
    let lib = record.data_dir.join("lib/x86_64/libnative_demo.so");
    assert!(lib.is_file());
    assert_eq!(
        fs::read(&lib).unwrap(),
        minidex_runtime::apk::Apk::load(&source)
            .unwrap()
            .read("lib/x86_64/libnative_demo.so")
            .unwrap()
    );
    assert!(!record.data_dir.join("lib/arm64-v8a").exists());
    assert!(!record.data_dir.join("lib/armeabi-v7a").exists());
    assert!(!record.data_dir.join("evil.so").exists());
    assert!(!record.data_dir.join("lib/arm64-v8a/README.txt").exists());
    assert!(!record.data_dir.join("lib/arm64-v8a/nested").exists());

    let _ = registry.uninstall("com.example.native_lib_demo").unwrap();
    assert!(dir_entries(&root).is_empty());
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn default_abi_uses_preference_and_invalid_elf_rolls_back() {
    let base = temp_dir("native-default");
    let root = base.join("data");
    let mut registry = PackageRegistry::new();

    // arm64-v8a is preferred and contains libnotelf.so, so install must fail
    // and roll back without leaving staging files.
    let err = registry
        .install(
            &fixture("native_lib_demo.apk"),
            &root,
            &InstallOptions::default(),
        )
        .unwrap_err();
    assert!(
        err.contains("not an ELF shared library: lib/arm64-v8a/libnotelf.so"),
        "unexpected error: {err}"
    );
    assert!(dir_entries(&root).is_empty());
    assert!(registry.is_empty());

    // Explicit unknown ABI is refused before any write.
    let opts = InstallOptions {
        abi: Some("mips".to_string()),
        ..InstallOptions::default()
    };
    let err = registry
        .install(&fixture("native_lib_demo.apk"), &root, &opts)
        .unwrap_err();
    assert!(err.contains("requested ABI not present"), "unexpected error: {err}");
    assert!(dir_entries(&root).is_empty());

    // jni_demo.apk ships real ELF stubs for arm64-v8a and armeabi-v7a, so
    // the default preference picks arm64-v8a.
    let record = registry
        .install(
            &fixture("jni_demo.apk"),
            &root,
            &InstallOptions::default(),
        )
        .expect("install jni_demo.apk");
    assert_eq!(record.abi.as_deref(), Some("arm64-v8a"));
    assert_eq!(
        record.native_libs,
        vec!["lib/arm64-v8a/libjni_demo.so".to_string()]
    );
    assert!(record.data_dir.join("lib/arm64-v8a/libjni_demo.so").is_file());
    assert!(!record.data_dir.join("lib/armeabi-v7a").exists());

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn real_fixture_assets_are_extracted_and_resources_validated() {
    let base = temp_dir("gallery");
    let root = base.join("data");
    let mut registry = PackageRegistry::new();
    let source = fixture("m7b_gallery.apk");
    let apk = minidex_runtime::apk::Apk::load(&source).unwrap();

    let record = registry
        .install(&source, &root, &InstallOptions::default())
        .expect("install m7b_gallery.apk");

    assert!(apk.has_resources, "fixture should carry resources.arsc");
    assert_eq!(
        record.assets,
        vec![
            "gallery/cat.txt".to_string(),
            "gallery/mountain.txt".to_string(),
            "gallery/sunset.txt".to_string()
        ]
    );
    for rel in &record.assets {
        let entry = format!("assets/{rel}");
        assert_eq!(
            fs::read(record.data_dir.join("assets").join(rel)).unwrap(),
            apk.read(&entry).unwrap(),
            "asset mismatch for {rel}"
        );
    }
    assert!(registry
        .launch_intent(&record.package)
        .is_ok());

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn unsafe_asset_paths_fail_install_without_extracting() {
    let base = temp_dir("traversal");
    let root = base.join("data");
    let mut registry = PackageRegistry::new();

    for bad in ["assets/../escape.txt", "assets/sub/../../escape.txt"] {
        let bytes = synthetic_apk(&[(bad, b"escape")]);
        let apk_path = write_temp(&base, &format!("bad-{}.apk", bad.replace('/', "_")), &bytes);
        let err = registry
            .install(&apk_path, &root, &InstallOptions::default())
            .unwrap_err();
        assert!(
            err.contains("unsafe asset path"),
            "{bad}: unexpected error: {err}"
        );
        assert!(dir_entries(&root).is_empty(), "{bad}: leftovers {:?}", dir_entries(&root));
        assert!(!base.join("escape.txt").exists());
        assert!(!base.join("apks/escape.txt").exists());
    }
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn invalid_inputs_are_rejected_and_rollback_preserves_previous_install() {
    let base = temp_dir("rollback");
    let root = base.join("data");
    let mut registry = PackageRegistry::new();

    // Not a zip at all.
    let bad_zip = write_temp(&base, "notzip.apk", b"this is not an apk");
    let err = registry
        .install(&bad_zip, &root, &InstallOptions::default())
        .unwrap_err();
    assert!(err.contains("invalid APK"), "unexpected error: {err}");
    assert!(dir_entries(&root).is_empty());

    // Zip without AndroidManifest.xml.
    let no_manifest = build_zip(&[("classes.dex", b"dex\n041\0")]);
    let no_manifest = write_temp(&base, "nomanifest.apk", &no_manifest);
    let err = registry
        .install(&no_manifest, &root, &InstallOptions::default())
        .unwrap_err();
    assert!(err.contains("AndroidManifest.xml"), "unexpected error: {err}");

    // Invalid package name.
    let bad_pkg_manifest = synthetic_manifest("../evil", 1);
    let bad_pkg = build_zip(&[("AndroidManifest.xml", &bad_pkg_manifest)]);
    let bad_pkg = write_temp(&base, "badpkg.apk", &bad_pkg);
    let err = registry
        .install(&bad_pkg, &root, &InstallOptions::default())
        .unwrap_err();
    assert!(err.contains("invalid package name"), "unexpected error: {err}");
    assert!(dir_entries(&root).is_empty());

    // Corrupt resources.arsc.
    let manifest = synthetic_manifest("com.example.installtest", 42);
    let bad_arsc = build_zip(&[
        ("AndroidManifest.xml", &manifest),
        ("resources.arsc", b"garbage arsc"),
    ]);
    let bad_arsc = write_temp(&base, "badarsc.apk", &bad_arsc);
    let err = registry
        .install(&bad_arsc, &root, &InstallOptions::default())
        .unwrap_err();
    assert!(err.contains("invalid resources.arsc"), "unexpected error: {err}");
    assert!(dir_entries(&root).is_empty());

    // Install a good APK, then fail an upgrade for the same package: the
    // previous install must remain intact.
    let good = write_temp(&base, "good.apk", &synthetic_apk(&[]));
    let installed = registry
        .install(&good, &root, &InstallOptions::default())
        .expect("install good apk");
    let base_before = fs::read(installed.base_apk).unwrap();
    assert_eq!(installed.version_code, Some(42));

    let manifest_v43 = synthetic_manifest("com.example.installtest", 43);
    let broken_upgrade = build_zip(&[
        ("AndroidManifest.xml", &manifest_v43),
        ("resources.arsc", b"garbage arsc"),
    ]);
    let broken_upgrade = write_temp(&base, "broken-upgrade.apk", &broken_upgrade);
    let err = registry
        .install(&broken_upgrade, &root, &InstallOptions::default())
        .unwrap_err();
    assert!(err.contains("invalid resources.arsc"), "unexpected error: {err}");
    let still = registry.get("com.example.installtest").expect("old record kept");
    assert_eq!(still.version_code, Some(42));
    assert_eq!(fs::read(&still.base_apk).unwrap(), base_before);
    assert_eq!(dir_entries(&root), vec!["com.example.installtest".to_string()]);

    // A successful upgrade replaces the files atomically and updates the record.
    let upgrade_v43 = write_temp(&base, "upgrade.apk", &synthetic_apk(&[]));
    // Use a distinct manifest with versionCode 43 but same asset set.
    let mut owned: Vec<(String, Vec<u8>)> = vec![
        ("AndroidManifest.xml".into(), manifest_v43),
        ("classes.dex".into(), b"dex\n041\0".to_vec()),
        ("assets/hello.txt".into(), b"hello asset".to_vec()),
        ("assets/sub/nested.bin".into(), (0..=255u8).collect()),
    ];
    let refs: Vec<(&str, &[u8])> = owned
        .iter()
        .map(|(n, d)| (n.as_str(), d.as_slice()))
        .collect();
    let _ = fs::write(&upgrade_v43, build_zip(&refs));
    owned.clear();
    let upgraded = registry
        .install(&upgrade_v43, &root, &InstallOptions::default())
        .expect("upgrade to v43");
    assert_eq!(upgraded.version_code, Some(43));
    assert_eq!(fs::read(&upgraded.base_apk).unwrap(), fs::read(&upgrade_v43).unwrap());
    assert_eq!(dir_entries(&root), vec!["com.example.installtest".to_string()]);

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn signature_block_sanity_and_v1_presence() {
    let base = temp_dir("signature");
    let manifest = synthetic_manifest("com.example.installtest", 42);

    // Unsigned fixture.
    let unsigned = inspect_signature(&fixture("install_demo.apk")).unwrap();
    assert_eq!(unsigned, SignatureInfo::default());
    assert!(!unsigned.is_signed());

    // Synthetic v2 + v3 signing block with structurally valid signer framing.
    let base_zip = build_zip(&[
        ("AndroidManifest.xml", &manifest),
        ("classes.dex", b"dex\n041\0"),
    ]);
    let pairs = vec![
        (0x7109_871au32, v2_block_value()),
        (0xf053_68c0u32, v3_block_value()),
    ];
    let expected_block_size = pairs.iter().map(|(_, v)| 12 + v.len()).sum::<usize>() as u64 + 24;
    let signed = insert_signing_block(&base_zip, &pairs);
    let signed_path = write_temp(&base, "signed.apk", &signed);
    let info = inspect_signature(&signed_path).unwrap();
    assert!(info.v2, "v2 missing: {info:?}");
    assert!(info.v3, "v3 missing: {info:?}");
    assert!(!info.v1_jar);
    assert!(info.is_signed());
    assert_eq!(info.block_size, Some(expected_block_size));
    assert_eq!(info.scheme_ids, vec![0x7109_871a, 0xf053_68c0]);

    // v1 detection requires a matching .SF and signature block pair.
    let v1_zip = build_zip(&[
        ("AndroidManifest.xml", &manifest),
        ("META-INF/MANIFEST.MF", b"Manifest-Version: 1.0\n"),
        ("META-INF/CERT.SF", b"Signature-Version: 1.0\n"),
        ("META-INF/CERT.RSA", b"not really pkcs7"),
    ]);
    let v1_path = write_temp(&base, "v1.apk", &v1_zip);
    let v1 = inspect_signature(&v1_path).unwrap();
    assert!(v1.v1_jar);
    assert!(v1.is_signed());
    assert!(!v1.v2 && !v1.v3);

    let unmatched_zip = build_zip(&[
        ("AndroidManifest.xml", &manifest),
        ("META-INF/CERT.SF", b"Signature-Version: 1.0\n"),
        ("META-INF/OTHER.RSA", b"not really pkcs7"),
    ]);
    let unmatched_path = write_temp(&base, "unmatched.apk", &unmatched_zip);
    let unmatched = inspect_signature(&unmatched_path).unwrap();
    assert!(!unmatched.v1_jar);
    assert!(!unmatched.is_signed());

    // Malformed signing block: header size disagrees with footer size.
    let mut corrupt = signed.clone();
    let eocd_pos = find_eocd(&corrupt);
    let cd_offset = u32::from_le_bytes(
        corrupt[eocd_pos + 16..eocd_pos + 20].try_into().unwrap(),
    ) as usize;
    let block_start = cd_offset - (expected_block_size as usize + 8);
    corrupt[block_start..block_start + 8].copy_from_slice(&9999u64.to_le_bytes());
    let corrupt_path = write_temp(&base, "corrupt-block.apk", &corrupt);
    let err = inspect_signature(&corrupt_path).unwrap_err();
    assert!(err.contains("header size"), "unexpected error: {err}");

    // Install with require_signature: unsigned rejected, signed accepted.
    let root = base.join("data");
    let mut registry = PackageRegistry::new();
    let req = InstallOptions {
        require_signature: true,
        ..InstallOptions::default()
    };
    let err = registry
        .install(&fixture("install_demo.apk"), &root, &req)
        .unwrap_err();
    assert!(err.contains("not signed"), "unexpected error: {err}");
    assert!(dir_entries(&root).is_empty());

    let installed = registry
        .install(&signed_path, &root, &req)
        .expect("signed synthetic apk installs");
    assert!(installed.signature.v2);
    assert!(installed.signature.is_signed());

    // A malformed block fails install and rolls back.
    let err = registry
        .install(&corrupt_path, &root, &InstallOptions::default())
        .unwrap_err();
    assert!(
        err.contains("invalid APK signature data"),
        "unexpected error: {err}"
    );

    let _ = fs::remove_dir_all(&base);
}
