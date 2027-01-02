// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests for the M8 host-side APK install/launch manager.

use minidex_m8::app_install::{
    detect_signature, parse_apk_manifest, sha256_hex, validate_package_id, AppInstaller,
    CatalogInstallOptions, InstallOptions, InstallSource, SignatureStatus,
    PLAY_INTEGRITY_SPOOF_SUPPORTED,
};
use minidex_m8::app_store::{AppSource, AppStoreManager};
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------------------
// Temp directory helper
// ---------------------------------------------------------------------------

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        let mut path = std::env::temp_dir();
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        path.push(format!(
            "minidex_m8_app_install_{label}_{}_{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

// ---------------------------------------------------------------------------
// Minimal Android binary XML (AXML) fixture writer
// ---------------------------------------------------------------------------

enum Ax {
    S(String),
    I(u32),
    B(bool),
}

fn s(v: &str) -> Ax {
    Ax::S(v.to_string())
}

struct AxmlBuilder {
    strings: Vec<String>,
    chunks: Vec<u8>,
}

impl AxmlBuilder {
    fn new() -> Self {
        Self {
            strings: Vec::new(),
            chunks: Vec::new(),
        }
    }

    fn intern(&mut self, text: &str) -> u32 {
        if let Some(idx) = self.strings.iter().position(|v| v == text) {
            return idx as u32;
        }
        self.strings.push(text.to_string());
        (self.strings.len() - 1) as u32
    }

    fn start(&mut self, name: &str, attrs: &[(&str, Ax)]) {
        let name_idx = self.intern(name);
        let mut chunk = Vec::with_capacity(36 + 20 * attrs.len());
        chunk.extend_from_slice(&0x0102u16.to_le_bytes());
        chunk.extend_from_slice(&16u16.to_le_bytes());
        chunk.extend_from_slice(&0u32.to_le_bytes()); // patched below
        chunk.extend_from_slice(&0u32.to_le_bytes()); // lineNumber
        chunk.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes()); // comment
        chunk.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes()); // ns
        chunk.extend_from_slice(&name_idx.to_le_bytes());
        chunk.extend_from_slice(&20u16.to_le_bytes()); // attrStart
        chunk.extend_from_slice(&20u16.to_le_bytes()); // attrSize
        chunk.extend_from_slice(&(attrs.len() as u16).to_le_bytes());
        chunk.extend_from_slice(&0u16.to_le_bytes()); // idIndex
        chunk.extend_from_slice(&0u16.to_le_bytes()); // classIndex
        chunk.extend_from_slice(&0u16.to_le_bytes()); // styleIndex
        for (aname, aval) in attrs {
            let aname_idx = self.intern(aname);
            chunk.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
            chunk.extend_from_slice(&aname_idx.to_le_bytes());
            match aval {
                Ax::S(v) => {
                    let idx = self.intern(v);
                    chunk.extend_from_slice(&idx.to_le_bytes());
                    chunk.extend_from_slice(&8u16.to_le_bytes());
                    chunk.push(0);
                    chunk.push(0x03);
                    chunk.extend_from_slice(&idx.to_le_bytes());
                }
                Ax::I(n) => {
                    chunk.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
                    chunk.extend_from_slice(&8u16.to_le_bytes());
                    chunk.push(0);
                    chunk.push(0x10);
                    chunk.extend_from_slice(&n.to_le_bytes());
                }
                Ax::B(b) => {
                    chunk.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
                    chunk.extend_from_slice(&8u16.to_le_bytes());
                    chunk.push(0);
                    chunk.push(0x12);
                    chunk.extend_from_slice(&(u32::from(*b)).to_le_bytes());
                }
            }
        }
        let size = chunk.len() as u32;
        chunk[4..8].copy_from_slice(&size.to_le_bytes());
        self.chunks.extend_from_slice(&chunk);
    }

    fn end(&mut self, name: &str) {
        let name_idx = self.intern(name);
        let mut chunk = Vec::with_capacity(24);
        chunk.extend_from_slice(&0x0103u16.to_le_bytes());
        chunk.extend_from_slice(&16u16.to_le_bytes());
        chunk.extend_from_slice(&24u32.to_le_bytes());
        chunk.extend_from_slice(&0u32.to_le_bytes());
        chunk.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
        chunk.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
        chunk.extend_from_slice(&name_idx.to_le_bytes());
        self.chunks.extend_from_slice(&chunk);
    }

    fn finish(self) -> Vec<u8> {
        let count = self.strings.len();
        let mut data = Vec::new();
        let mut offsets = Vec::with_capacity(count);
        for text in &self.strings {
            offsets.push(data.len() as u32);
            let units: Vec<u16> = text.encode_utf16().collect();
            assert!(units.len() < 0x8000);
            data.extend_from_slice(&(units.len() as u16).to_le_bytes());
            for unit in units {
                data.extend_from_slice(&unit.to_le_bytes());
            }
            data.extend_from_slice(&0u16.to_le_bytes());
            while data.len() % 4 != 0 {
                data.push(0);
            }
        }
        let header_size = 28usize;
        let strings_start = header_size + 4 * count;
        let chunk_size = strings_start + data.len();
        let mut pool = Vec::with_capacity(chunk_size);
        pool.extend_from_slice(&0x0001u16.to_le_bytes());
        pool.extend_from_slice(&28u16.to_le_bytes());
        pool.extend_from_slice(&(chunk_size as u32).to_le_bytes());
        pool.extend_from_slice(&(count as u32).to_le_bytes());
        pool.extend_from_slice(&0u32.to_le_bytes()); // styleCount
        pool.extend_from_slice(&0u32.to_le_bytes()); // flags: UTF-16
        pool.extend_from_slice(&(strings_start as u32).to_le_bytes());
        pool.extend_from_slice(&0u32.to_le_bytes()); // stylesStart
        for off in offsets {
            pool.extend_from_slice(&off.to_le_bytes());
        }
        pool.extend_from_slice(&data);

        let total = 8 + pool.len() + self.chunks.len();
        let mut file = Vec::with_capacity(total);
        file.extend_from_slice(&0x0003u16.to_le_bytes());
        file.extend_from_slice(&8u16.to_le_bytes());
        file.extend_from_slice(&(total as u32).to_le_bytes());
        file.extend_from_slice(&pool);
        file.extend_from_slice(&self.chunks);
        file
    }
}

fn demo_manifest(
    pkg: &str,
    version_code: u32,
    version_name: &str,
    label: &str,
    permission: &str,
) -> Vec<u8> {
    let mut b = AxmlBuilder::new();
    b.start(
        "manifest",
        &[
            ("package", s(pkg)),
            ("versionCode", Ax::I(version_code)),
            ("versionName", s(version_name)),
        ],
    );
    b.start(
        "uses-sdk",
        &[
            ("minSdkVersion", Ax::I(26)),
            ("targetSdkVersion", Ax::I(35)),
        ],
    );
    b.end("uses-sdk");
    b.start("uses-permission", &[("name", s(permission))]);
    b.end("uses-permission");
    b.start("application", &[("label", s(label))]);
    b.start(
        "activity",
        &[("name", s(".MainActivity")), ("exported", Ax::B(true))],
    );
    b.start("intent-filter", &[]);
    b.start(
        "action",
        &[("name", s("android.intent.action.MAIN"))],
    );
    b.end("action");
    b.start(
        "category",
        &[("name", s("android.intent.category.LAUNCHER"))],
    );
    b.end("category");
    b.end("intent-filter");
    b.end("activity");
    b.start("activity", &[("name", s(".SettingsActivity"))]);
    b.end("activity");
    b.end("application");
    b.end("manifest");
    b.finish()
}

// ---------------------------------------------------------------------------
// APK fixture helpers
// ---------------------------------------------------------------------------

fn build_apk(manifest: &[u8], entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut buf = Cursor::new(Vec::new());
    {
        let mut zw = zip::ZipWriter::new(&mut buf);
        let opts = zip::write::SimpleFileOptions::default();
        zw.start_file("AndroidManifest.xml", opts).unwrap();
        zw.write_all(manifest).unwrap();
        for (name, data) in entries {
            zw.start_file(*name, opts).unwrap();
            zw.write_all(data).unwrap();
        }
        zw.finish().unwrap();
    }
    buf.into_inner()
}

const V1_SIG_ENTRIES: &[(&str, &[u8])] = &[
    ("META-INF/MANIFEST.MF", b"Manifest-Version: 1.0\n"),
    ("META-INF/CERT.SF", b"Signature-Version: 1.0\n"),
    ("META-INF/CERT.RSA", b"placeholder-signature-block"),
];

fn demo_apk_signed() -> Vec<u8> {
    let manifest = demo_manifest(
        "org.example.demo",
        42,
        "1.2.3",
        "Demo App",
        "android.permission.INTERNET",
    );
    let mut entries: Vec<(&str, &[u8])> = vec![
        ("lib/arm64-v8a/libdemo.so", b"fake-arm64-elf"),
        ("lib/x86_64/libdemo.so", b"ignored-other-abi"),
        ("assets/hello.txt", b"asset-ok-17"),
        ("assets/config/app.json", br#"{"mode":"demo"}"#),
        ("classes.dex", b"dex-stub"),
    ];
    entries.extend_from_slice(V1_SIG_ENTRIES);
    build_apk(&manifest, &entries)
}

fn insert_v2_signing_block(zip_bytes: &[u8]) -> Vec<u8> {
    let eocd_sig = 0x0605_4B50u32.to_le_bytes();
    let mut eocd = zip_bytes.len() - 22;
    while zip_bytes[eocd..eocd + 4] != eocd_sig {
        eocd -= 1;
    }
    let cd_offset =
        u32::from_le_bytes(zip_bytes[eocd + 16..eocd + 20].try_into().unwrap()) as usize;
    // APK Sig Block layout: leading size, pairs, trailing size, 16-byte magic.
    let mut block = Vec::new();
    block.extend_from_slice(&24u64.to_le_bytes());
    block.extend_from_slice(&24u64.to_le_bytes());
    block.extend_from_slice(b"APK Sig Block 42");
    let mut out = Vec::with_capacity(zip_bytes.len() + block.len());
    out.extend_from_slice(&zip_bytes[..cd_offset]);
    out.extend_from_slice(&block);
    out.extend_from_slice(&zip_bytes[cd_offset..]);
    let new_eocd = eocd + block.len();
    let new_cd = (cd_offset + block.len()) as u32;
    out[new_eocd + 16..new_eocd + 20].copy_from_slice(&new_cd.to_le_bytes());
    out
}

// ---------------------------------------------------------------------------
// SHA-256 and manifest parsing
// ---------------------------------------------------------------------------

#[test]
fn sha256_matches_known_vectors() {
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        sha256_hex(
            b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
        ),
        "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
    );
    // Multi-block input (exactly 64 bytes and 56-byte padding boundary).
    let block = vec![b'a'; 64];
    assert_eq!(
        sha256_hex(&block),
        "ffe054fe7ae0cb6dc65c3af9b61d5209f439851db43d0ba5997337df154668eb"
    );
}

#[test]
fn binary_axml_manifest_parses_fields() {
    let manifest = demo_manifest(
        "org.example.demo",
        42,
        "1.2.3",
        "Demo App",
        "android.permission.INTERNET",
    );
    let info = parse_apk_manifest(&manifest).unwrap();
    assert_eq!(info.package, "org.example.demo");
    assert_eq!(info.version_code, 42);
    assert_eq!(info.version_name, "1.2.3");
    assert_eq!(info.label, "Demo App");
    assert_eq!(
        info.launch_activity.as_deref(),
        Some("org.example.demo.MainActivity")
    );
    assert_eq!(info.permissions, vec!["android.permission.INTERNET"]);
    assert_eq!(info.min_sdk, Some(26));
    assert_eq!(info.target_sdk, Some(35));
}

#[test]
fn text_manifest_parses_fields() {
    let xml = br#"<?xml version="1.0" encoding="utf-8"?>
<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="org.example.text" android:versionCode="7" android:versionName="0.7">
  <uses-sdk android:minSdkVersion="24" android:targetSdkVersion="34"/>
  <uses-permission android:name="android.permission.INTERNET"/>
  <application android:label="Text App">
    <activity android:name=".TextMain">
      <intent-filter>
        <action android:name="android.intent.action.MAIN"/>
        <category android:name="android.intent.category.LAUNCHER"/>
      </intent-filter>
    </activity>
  </application>
</manifest>"#;
    let info = parse_apk_manifest(xml).unwrap();
    assert_eq!(info.package, "org.example.text");
    assert_eq!(info.version_code, 7);
    assert_eq!(info.version_name, "0.7");
    assert_eq!(info.label, "Text App");
    assert_eq!(
        info.launch_activity.as_deref(),
        Some("org.example.text.TextMain")
    );
    assert_eq!(info.permissions, vec!["android.permission.INTERNET"]);
    assert_eq!(info.min_sdk, Some(24));
    assert_eq!(info.target_sdk, Some(34));
}

#[test]
fn manifest_parser_rejects_garbage_and_missing_package() {
    assert!(parse_apk_manifest(b"not a manifest").is_err());
    let no_package = br#"<manifest versionCode="1"><application/></manifest>"#;
    assert!(parse_apk_manifest(no_package).is_err());
    let bad_package = br#"<manifest package="evil..pkg"/>"#;
    assert!(parse_apk_manifest(bad_package).is_err());
}

#[test]
fn package_id_validation_rejects_traversal() {
    assert!(validate_package_id("org.example.demo").is_ok());
    assert!(validate_package_id("com.google.android.gms").is_ok());
    for bad in [
        "",
        "demo",
        ".leading.dot",
        "org..example",
        "../escape",
        "org/example",
        "org.example-bad",
        "org.1example",
    ] {
        assert!(validate_package_id(bad).is_err(), "accepted invalid id: {bad}");
    }
}

// ---------------------------------------------------------------------------
// Signature presence detection
// ---------------------------------------------------------------------------

#[test]
fn detects_v1_v2_and_unsigned_signatures() {
    let unsigned = build_apk(
        &demo_manifest("org.example.unsigned", 1, "1.0", "Unsigned", "p"),
        &[("assets/a.txt", b"a")],
    );
    let entries: Vec<String> = vec!["assets/a.txt".to_string()];
    assert_eq!(
        detect_signature(&unsigned, &entries),
        SignatureStatus::Unsigned
    );

    let v1 = build_apk(
        &demo_manifest("org.example.v1", 1, "1.0", "V1", "p"),
        V1_SIG_ENTRIES,
    );
    let entries: Vec<String> = V1_SIG_ENTRIES
        .iter()
        .map(|(n, _)| n.to_string())
        .collect();
    assert_eq!(detect_signature(&v1, &entries), SignatureStatus::V1JarSigned);

    let unsigned_entries: Vec<String> = vec!["assets/a.txt".to_string()];
    let v2 = insert_v2_signing_block(&unsigned);
    assert_eq!(
        detect_signature(&v2, &unsigned_entries),
        SignatureStatus::V2Signed,
        "APK Signing Block magic before the central directory should be detected"
    );

    let both = insert_v2_signing_block(&v1);
    assert_eq!(
        detect_signature(&both, &entries),
        SignatureStatus::V1AndV2Signed
    );
    assert!(SignatureStatus::V2Signed.is_signed());
    assert!(!SignatureStatus::Unsigned.is_signed());
}

#[test]
fn v2_signed_apk_still_installs_from_catalog() {
    let tmp = TempDir::new("v2_catalog");
    let root = tmp.path().join("user");
    let cache = tmp.path().join("cache");
    std::fs::create_dir_all(&cache).unwrap();

    let apk = insert_v2_signing_block(&build_apk(
        &demo_manifest("org.example.v2", 3, "3.0", "V2 App", "p"),
        &[("assets/a.txt", b"a")],
    ));
    let cache_path = cache.join("org.example.v2-2.0.apk");
    std::fs::write(&cache_path, &apk).unwrap();
    std::fs::write(
        format!("{}.sha256", cache_path.display()),
        format!("{}  org.example.v2-2.0.apk\n", sha256_hex(&apk)),
    )
    .unwrap();

    let mut store = AppStoreManager::new();
    store.parse_fdroid_repo_lines(
        "org.example.v2|V2 App|2.0|https://example.invalid/org.example.v2.apk\n",
    );
    let mut installer = AppInstaller::open(&root).unwrap();
    let pkg = installer
        .install_from_catalog(&mut store, "org.example.v2", &cache)
        .unwrap();
    assert_eq!(pkg.signature, SignatureStatus::V2Signed);
    assert_eq!(pkg.source, InstallSource::Catalog(AppSource::FDroid));
}

// ---------------------------------------------------------------------------
// Sideload install, persistence, listing
// ---------------------------------------------------------------------------

#[test]
fn install_extracts_libs_assets_and_persists() {
    let tmp = TempDir::new("sideload");
    let root = tmp.path().join("users").join("0");
    let apk_path = tmp.path().join("demo.apk");
    let apk_bytes = demo_apk_signed();
    std::fs::write(&apk_path, &apk_bytes).unwrap();

    let mut installer = AppInstaller::open(&root).unwrap();
    assert!(installer.installed_packages().is_empty());

    let pkg = installer.install_apk(&apk_path).unwrap();
    assert_eq!(pkg.package_id, "org.example.demo");
    assert_eq!(pkg.label, "Demo App");
    assert_eq!(pkg.version_name, "1.2.3");
    assert_eq!(pkg.version_code, 42);
    assert_eq!(
        pkg.launch_activity.as_deref(),
        Some("org.example.demo.MainActivity")
    );
    assert_eq!(pkg.permissions, vec!["android.permission.INTERNET"]);
    assert_eq!(pkg.source, InstallSource::Sideload);
    assert_eq!(pkg.signature, SignatureStatus::V1JarSigned);
    assert_eq!(pkg.sha256, sha256_hex(&apk_bytes));
    assert_eq!(pkg.native_libs, vec!["libdemo.so"]);
    assert_eq!(pkg.asset_count, 2);
    assert!(!pkg.microg_signature_compat);

    let install_dir = root.join("apps").join("org.example.demo");
    assert_eq!(pkg.install_dir, install_dir);
    assert_eq!(std::fs::read(install_dir.join("base.apk")).unwrap(), apk_bytes);
    assert_eq!(
        std::fs::read(install_dir.join("lib").join("arm64-v8a").join("libdemo.so")).unwrap(),
        b"fake-arm64-elf"
    );
    assert_eq!(
        std::fs::read(install_dir.join("assets").join("hello.txt")).unwrap(),
        b"asset-ok-17"
    );
    assert_eq!(
        std::fs::read(install_dir.join("assets").join("config").join("app.json")).unwrap(),
        br#"{"mode":"demo"}"#
    );
    assert!(install_dir.join("data").is_dir());
    assert!(install_dir.join("package.meta").is_file());

    assert!(installer.is_installed("org.example.demo"));
    assert_eq!(installer.installed_packages().len(), 1);
    let listed = installer.get_installed("org.example.demo").unwrap();
    assert_eq!(listed, &pkg);

    // Reopen on the same per-user root: metadata must come back from disk.
    let reopened = AppInstaller::open(&root).unwrap();
    let persisted = reopened.get_installed("org.example.demo").unwrap();
    assert_eq!(persisted.package_id, pkg.package_id);
    assert_eq!(persisted.version_name, pkg.version_name);
    assert_eq!(persisted.version_code, pkg.version_code);
    assert_eq!(persisted.label, pkg.label);
    assert_eq!(persisted.launch_activity, pkg.launch_activity);
    assert_eq!(persisted.permissions, pkg.permissions);
    assert_eq!(persisted.source, pkg.source);
    assert_eq!(persisted.sha256, pkg.sha256);
    assert_eq!(persisted.signature, pkg.signature);
    assert_eq!(persisted.native_libs, pkg.native_libs);
    assert_eq!(persisted.asset_count, pkg.asset_count);
    assert_eq!(persisted.apk_path, pkg.apk_path);
    assert_eq!(persisted.data_dir, pkg.data_dir);
    assert_eq!(reopened.installed_packages().len(), 1);
}

#[test]
fn reinstall_replaces_previous_version() {
    let tmp = TempDir::new("reinstall");
    let root = tmp.path().join("user");
    let mut installer = AppInstaller::open(&root).unwrap();

    let v1 = build_apk(
        &demo_manifest("org.example.up", 1, "1.0", "Up", "p"),
        &[("assets/old.txt", b"old"), ("assets/extra/more.txt", b"more")],
    );
    let v2 = build_apk(
        &demo_manifest("org.example.up", 2, "2.0", "Up", "p"),
        &[("assets/new.txt", b"new")],
    );
    installer
        .install_apk_bytes(&v1, &InstallOptions::default())
        .unwrap();
    assert!(root
        .join("apps/org.example.up/assets/old.txt")
        .is_file());
    let pkg = installer
        .install_apk_bytes(&v2, &InstallOptions::default())
        .unwrap();
    assert_eq!(pkg.version_code, 2);
    assert_eq!(pkg.version_name, "2.0");
    assert_eq!(pkg.asset_count, 1);
    assert!(!root.join("apps/org.example.up/assets/old.txt").exists());
    assert!(root.join("apps/org.example.up/assets/new.txt").is_file());
    assert_eq!(installer.installed_packages().len(), 1);
}

#[test]
fn install_rejects_corrupt_missing_manifest_and_traversal_apks() {
    let tmp = TempDir::new("reject");
    let root = tmp.path().join("user");
    let mut installer = AppInstaller::open(&root).unwrap();

    let err = installer
        .install_apk_bytes(b"this is not a zip", &InstallOptions::default())
        .unwrap_err();
    assert!(format!("{err:#}").contains("invalid APK"), "unexpected: {err:#}");

    // Zip without AndroidManifest.xml.
    let mut buf = Cursor::new(Vec::new());
    {
        let mut zw = zip::ZipWriter::new(&mut buf);
        let opts = zip::write::SimpleFileOptions::default();
        zw.start_file("assets/only.txt", opts).unwrap();
        zw.write_all(b"x").unwrap();
        zw.finish().unwrap();
    }
    let err = installer
        .install_apk_bytes(buf.get_ref(), &InstallOptions::default())
        .unwrap_err();
    assert!(
        format!("{err:#}").contains("AndroidManifest.xml"),
        "unexpected: {err:#}"
    );

    // Path-traversal asset entry.
    let manifest = demo_manifest("org.example.evil", 1, "1.0", "Evil", "p");
    let evil = build_apk(&manifest, &[("assets/../escape.txt", b"nope")]);
    let err = installer
        .install_apk_bytes(&evil, &InstallOptions::default())
        .unwrap_err();
    assert!(
        format!("{err:#}").contains("unsafe APK entry path"),
        "unexpected: {err:#}"
    );
    assert!(!root.join("apps/org.example.evil").exists());
    assert!(!root.join("apps/escape.txt").exists());
    assert!(installer.installed_packages().is_empty());

    // Explicit SHA-256 check on byte install.
    let apk = demo_apk_signed();
    let opts = InstallOptions {
        expected_sha256: Some("0".repeat(64)),
        ..InstallOptions::default()
    };
    let err = installer.install_apk_bytes(&apk, &opts).unwrap_err();
    assert!(format!("{err:#}").contains("SHA-256 mismatch"));
    assert!(!installer.is_installed("org.example.demo"));

    let opts = InstallOptions {
        expected_sha256: Some("not-a-digest".to_string()),
        ..InstallOptions::default()
    };
    let err = installer.install_apk_bytes(&apk, &opts).unwrap_err();
    assert!(format!("{err:#}").contains("invalid SHA-256"));
}

#[test]
fn uninstall_removes_package_and_files() {
    let tmp = TempDir::new("uninstall");
    let root = tmp.path().join("user");
    let mut installer = AppInstaller::open(&root).unwrap();
    let apk = demo_apk_signed();
    let pkg = installer
        .install_apk_bytes(&apk, &InstallOptions::default())
        .unwrap();
    assert!(pkg.install_dir.is_dir());

    let removed = installer.uninstall("org.example.demo").unwrap();
    assert_eq!(removed.package_id, "org.example.demo");
    assert!(!pkg.install_dir.exists());
    assert!(installer.installed_packages().is_empty());
    let err = installer.uninstall("org.example.demo").unwrap_err();
    assert!(err.to_string().contains("package not installed"));

    // Reopening sees the uninstall too.
    let reopened = AppInstaller::open(&root).unwrap();
    assert!(reopened.installed_packages().is_empty());
}

// ---------------------------------------------------------------------------
// Catalog installs: cache, hash and signature checks
// ---------------------------------------------------------------------------

fn catalog_store_with(entry_line: &str) -> AppStoreManager {
    let mut store = AppStoreManager::new();
    assert_eq!(store.parse_fdroid_repo_lines(entry_line), 1);
    store
}

#[test]
fn catalog_install_uses_local_cache_and_verifies_sha256_and_signature() {
    let tmp = TempDir::new("catalog_cache");
    let root = tmp.path().join("user");
    let cache = tmp.path().join("cache");
    std::fs::create_dir_all(&cache).unwrap();

    let mut store = catalog_store_with(
        "org.example.tool|Example Tool|1.2.3|https://example.invalid/org.example.tool.apk\n",
    );
    let apk = build_apk(
        &demo_manifest("org.example.tool", 12, "1.2.3", "Example Tool", "p"),
        V1_SIG_ENTRIES,
    );
    let cache_path = cache.join("org.example.tool-1.2.3.apk");
    std::fs::write(&cache_path, &apk).unwrap();
    let sidecar = format!("{}.sha256", cache_path.display());
    std::fs::write(&sidecar, format!("{}  org.example.tool-1.2.3.apk\n", sha256_hex(&apk))).unwrap();

    let mut installer = AppInstaller::open(&root).unwrap();
    let pkg = installer
        .install_from_catalog(&mut store, "org.example.tool", &cache)
        .unwrap();
    assert_eq!(pkg.package_id, "org.example.tool");
    assert_eq!(pkg.source, InstallSource::Catalog(AppSource::FDroid));
    assert_eq!(pkg.signature, SignatureStatus::V1JarSigned);
    assert_eq!(pkg.sha256, sha256_hex(&apk));
    assert!(root.join("apps/org.example.tool/base.apk").is_file());

    // Catalog-entry SHA-256 (5-field F-Droid line) works without a sidecar.
    let mut digest_store = catalog_store_with(&format!(
        "org.example.tool|Example Tool|1.3.0|https://example.invalid/org.example.tool.apk|{}\n",
        sha256_hex(&apk)
    ));
    let cache2 = tmp.path().join("cache_digest");
    std::fs::create_dir_all(&cache2).unwrap();
    std::fs::write(cache2.join("org.example.tool-1.3.0.apk"), &apk).unwrap();
    let pkg2 = installer
        .install_from_catalog(&mut digest_store, "org.example.tool", &cache2)
        .unwrap();
    assert_eq!(pkg2.package_id, "org.example.tool");
    installer.uninstall("org.example.tool").unwrap();

    // Missing expected digest must fail closed.
    std::fs::remove_file(&sidecar).unwrap();
    let err = installer
        .install_from_catalog(&mut store, "org.example.tool", &cache)
        .unwrap_err();
    assert!(
        format!("{err:#}").contains("no expected SHA-256"),
        "unexpected: {err:#}"
    );

    // Unsigned APK must fail the signature-presence check.
    let unsigned = build_apk(
        &demo_manifest("org.example.tool", 14, "1.2.5", "Example Tool", "p"),
        &[("assets/a.txt", b"a")],
    );
    std::fs::write(&cache_path, &unsigned).unwrap();
    std::fs::write(
        &sidecar,
        format!("{}  x\n", sha256_hex(&unsigned)),
    )
    .unwrap();
    let err = installer
        .install_from_catalog(&mut store, "org.example.tool", &cache)
        .unwrap_err();
    assert!(format!("{err:#}").contains("not signed"), "unexpected: {err:#}");
    assert!(!installer.is_installed("org.example.tool"));

    // Explicit expected_sha256 overrides the sidecar.
    let ok_apk = build_apk(
        &demo_manifest("org.example.tool", 15, "1.2.6", "Example Tool", "p"),
        V1_SIG_ENTRIES,
    );
    std::fs::write(&cache_path, &ok_apk).unwrap();
    std::fs::remove_file(&sidecar).unwrap();
    let opts = CatalogInstallOptions {
        expected_sha256: Some(sha256_hex(&ok_apk)),
        require_signature: true,
    };
    let pkg = installer
        .install_from_catalog_with_options(&mut store, "org.example.tool", &cache, &opts)
        .unwrap();
    assert_eq!(pkg.version_code, 15);
}

#[test]
fn catalog_install_resolves_manifest_package_mismatch() {
    let tmp = TempDir::new("catalog_mismatch");
    let root = tmp.path().join("user");
    let cache = tmp.path().join("cache");
    std::fs::create_dir_all(&cache).unwrap();
    let mut store = catalog_store_with(
        "org.example.right|Right|1.0|https://example.invalid/right.apk\n",
    );
    let apk = build_apk(
        &demo_manifest("org.example.other", 1, "1.0", "Other", "p"),
        V1_SIG_ENTRIES,
    );
    let cache_path = cache.join("org.example.right-1.0.apk");
    std::fs::write(&cache_path, &apk).unwrap();
    std::fs::write(
        format!("{}.sha256", cache_path.display()),
        sha256_hex(&apk),
    )
    .unwrap();
    let mut installer = AppInstaller::open(&root).unwrap();
    let err = installer
        .install_from_catalog(&mut store, "org.example.right", &cache)
        .unwrap_err();
    assert!(
        format!("{err:#}").contains("does not match expected package"),
        "unexpected: {err:#}"
    );
    assert!(installer.installed_packages().is_empty());
}

#[test]
fn catalog_install_downloads_on_cache_miss_and_caches_result() {
    let tmp = TempDir::new("catalog_download");
    let root = tmp.path().join("user");
    let cache = tmp.path().join("cache");
    let store = catalog_store_with(
        "org.example.net|Net App|2.1|https://example.invalid/repo/net-2.1.apk\n",
    );
    let apk = build_apk(
        &demo_manifest("org.example.net", 21, "2.1", "Net App", "p"),
        V1_SIG_ENTRIES,
    );
    let digest = sha256_hex(&apk);
    let mut seen_url = None;
    let mut installer = AppInstaller::open(&root).unwrap();
    let opts = CatalogInstallOptions {
        expected_sha256: Some(digest.clone()),
        require_signature: true,
    };
    let pkg = installer
        .install_from_catalog_with_downloader(&store, "org.example.net", &cache, &opts, |url| {
            seen_url = Some(url.to_string());
            Ok(apk.clone())
        })
        .unwrap();
    assert_eq!(
        seen_url.as_deref(),
        Some("https://example.invalid/repo/net-2.1.apk")
    );
    assert_eq!(pkg.package_id, "org.example.net");
    let cached = cache.join("org.example.net-2.1.apk");
    assert!(cached.is_file(), "downloaded APK must be cached");
    assert_eq!(std::fs::read(&cached).unwrap(), apk);
    assert_eq!(pkg.source, InstallSource::Catalog(AppSource::FDroid));

    // A failed download with a bad digest is not cached.
    let other = build_apk(
        &demo_manifest("org.example.net", 22, "2.2", "Net App", "p"),
        V1_SIG_ENTRIES,
    );
    let root2 = tmp.path().join("user2");
    let cache2 = tmp.path().join("cache2");
    let mut installer2 = AppInstaller::open(&root2).unwrap();
    // Cache miss, downloader returns a different APK than the expected digest.
    let err = installer2
        .install_from_catalog_with_downloader(
            &store,
            "org.example.net",
            &cache2,
            &CatalogInstallOptions {
                expected_sha256: Some(sha256_hex(&apk)),
                require_signature: true,
            },
            |_url| Ok(other.clone()),
        )
        .unwrap_err();
    assert!(format!("{err:#}").contains("SHA-256 mismatch"), "unexpected: {err:#}");
    assert!(!cache2.join("org.example.net-2.1.apk").exists());
    assert!(installer2.installed_packages().is_empty());

    // Catalog download errors bubble up with the URL in context.
    let root3 = tmp.path().join("user3");
    let cache3 = tmp.path().join("cache3");
    let mut installer3 = AppInstaller::open(&root3).unwrap();
    let err = installer3
        .install_from_catalog_with_downloader(
            &store,
            "org.example.net",
            &cache3,
            &opts,
            |url| Err(anyhow::anyhow!("simulated failure for {url}")),
        )
        .unwrap_err();
    let msg = format!("{err:#}");
    assert!(msg.contains("simulated failure"), "unexpected: {msg}");
    assert!(msg.contains("net-2.1.apk"), "unexpected: {msg}");
    assert!(installer.uninstall("org.example.net").is_ok());
}

#[test]
fn catalog_install_unknown_package_errors() {
    let tmp = TempDir::new("catalog_unknown");
    let root = tmp.path().join("user");
    let cache = tmp.path().join("cache");
    let mut store = AppStoreManager::new();
    let mut installer = AppInstaller::open(&root).unwrap();
    let err = installer
        .install_from_catalog(&mut store, "org.example.missing", &cache)
        .unwrap_err();
    assert!(err.to_string().contains("package not found in catalog"));
}

// ---------------------------------------------------------------------------
// microG signature-compat flag
// ---------------------------------------------------------------------------

#[test]
fn microg_install_sets_signature_compat_flag_only() {
    let tmp = TempDir::new("microg");
    let root = tmp.path().join("user");
    let cache = tmp.path().join("cache");
    std::fs::create_dir_all(&cache).unwrap();
    let mut store = AppStoreManager::new();
    let apk = build_apk(
        &demo_manifest("com.google.android.gms", 240913000, "0.3.6", "microG", "p"),
        V1_SIG_ENTRIES,
    );
    let cache_path = cache.join("com.google.android.gms-0.3.6.apk");
    std::fs::write(&cache_path, &apk).unwrap();
    std::fs::write(
        format!("{}.sha256", cache_path.display()),
        sha256_hex(&apk),
    )
    .unwrap();

    assert!(!PLAY_INTEGRITY_SPOOF_SUPPORTED);
    let mut installer = AppInstaller::open(&root).unwrap();
    assert!(installer.microg_config().signature_compat);
    assert!(!installer.microg_config().play_integrity_spoof);

    let pkg = installer
        .install_from_catalog(&mut store, "com.google.android.gms", &cache)
        .unwrap();
    assert_eq!(pkg.source, InstallSource::Catalog(AppSource::MicroG));
    assert!(pkg.microg_signature_compat);
    assert!(!installer.microg_config().play_integrity_spoof);

    let launch = installer
        .build_launch_command_with_program("com.google.android.gms", Path::new("m8run"))
        .unwrap();
    assert!(launch
        .env
        .contains(&("MINIDEX_MICROG_SIGNATURE_COMPAT".to_string(), "1".to_string())));

    // Turning the flag off persists to microg.conf and affects future installs.
    installer.set_microg_signature_compat(false).unwrap();
    assert!(!installer.microg_config().signature_compat);
    installer.uninstall("com.google.android.gms").unwrap();
    let pkg = installer
        .install_from_catalog(&mut store, "com.google.android.gms", &cache)
        .unwrap();
    assert!(!pkg.microg_signature_compat);

    // A spoofing request in the config file is ignored on load.
    std::fs::write(
        root.join("microg.conf"),
        "signature_compat=true\nplay_integrity_spoof=true\n",
    )
    .unwrap();
    let reopened = AppInstaller::open(&root).unwrap();
    assert!(reopened.microg_config().signature_compat);
    assert!(!reopened.microg_config().play_integrity_spoof);
}

#[test]
fn sideloaded_microg_package_does_not_set_compat_flag() {
    let tmp = TempDir::new("microg_sideload");
    let root = tmp.path().join("user");
    let mut installer = AppInstaller::open(&root).unwrap();
    let apk = build_apk(
        &demo_manifest("com.google.android.gms", 1, "0.3.6", "microG", "p"),
        V1_SIG_ENTRIES,
    );
    let pkg = installer
        .install_apk_bytes(&apk, &InstallOptions::default())
        .unwrap();
    assert_eq!(pkg.source, InstallSource::Sideload);
    assert!(!pkg.microg_signature_compat);
}

// ---------------------------------------------------------------------------
// Launch command builder
// ---------------------------------------------------------------------------

#[test]
fn launch_command_builder_contains_paths_and_env() {
    let tmp = TempDir::new("launch");
    let root = tmp.path().join("user");
    let mut installer = AppInstaller::open(&root).unwrap();
    let apk = demo_apk_signed();
    let pkg = installer
        .install_apk_bytes(&apk, &InstallOptions::default())
        .unwrap();

    let cmd = installer
        .build_launch_command_with_program("org.example.demo", Path::new("C:/minidex/m8run.exe"))
        .unwrap();
    assert_eq!(cmd.program, PathBuf::from("C:/minidex/m8run.exe"));
    assert_eq!(cmd.package_id, "org.example.demo");
    assert_eq!(
        cmd.activity.as_deref(),
        Some("org.example.demo.MainActivity")
    );
    assert_eq!(cmd.working_dir, pkg.data_dir);

    let find_arg = |flag: &str| -> Option<String> {
        cmd.args
            .windows(2)
            .find(|pair| pair[0] == flag)
            .map(|pair| pair[1].clone())
    };
    assert_eq!(find_arg("--apk"), Some(pkg.apk_path.display().to_string()));
    assert_eq!(
        find_arg("--activity"),
        Some("org.example.demo.MainActivity".to_string())
    );
    assert_eq!(
        find_arg("--libs-dir"),
        Some(pkg.libs_dir.display().to_string())
    );
    assert_eq!(
        find_arg("--assets-dir"),
        Some(pkg.assets_dir.display().to_string())
    );
    assert_eq!(
        find_arg("--app-data"),
        Some(pkg.data_dir.display().to_string())
    );

    let env_value = |key: &str| -> Option<String> {
        cmd.env
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.clone())
    };
    assert_eq!(env_value("MINIDEX_APP_PACKAGE").as_deref(), Some("org.example.demo"));
    assert_eq!(env_value("MINIDEX_APP_ACTIVITY").as_deref(), Some("org.example.demo.MainActivity"));
    assert_eq!(env_value("MINIDEX_APP_VERSION").as_deref(), Some("1.2.3"));
    assert_eq!(
        env_value("MINIDEX_APP_APK"),
        Some(pkg.apk_path.display().to_string())
    );
    assert_eq!(
        env_value("MINIDEX_APP_DATA"),
        Some(pkg.data_dir.display().to_string())
    );
    assert_eq!(env_value("MINIDEX_MICROG_SIGNATURE_COMPAT").as_deref(), Some("0"));

    let argv = cmd.argv();
    assert_eq!(argv[0], "C:/minidex/m8run.exe");
    assert!(argv.contains(&"--apk".to_string()));
    let display = cmd.display();
    assert!(display.contains("C:/minidex/m8run.exe"));
    assert!(display.contains("--activity"));
    assert!(display.contains("org.example.demo.MainActivity"));

    let err = installer
        .build_launch_command_with_program("org.example.missing", Path::new("m8run"))
        .unwrap_err();
    assert!(err.to_string().contains("package not installed"));
}
