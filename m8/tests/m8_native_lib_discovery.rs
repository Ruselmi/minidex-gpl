// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests for deterministic `minidex_m8_native` shared-library discovery.

use minidex_m8::native_lib::{
    candidate_locations, resolve_native_lib_in, LoadedNativeLib, NativeLibError, NativeLibOrigin,
    NativeLibSearch, Platform, NATIVE_LIB_DIR_ENV,
};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_ID: AtomicU64 = AtomicU64::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(tag: &str) -> Self {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "minidex-m8-native-lib-{tag}-{}-{id}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&path);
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

fn current_lib_name() -> &'static str {
    Platform::current().file_names()[0]
}

fn touch(path: &Path) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, b"placeholder").unwrap();
}

#[test]
fn candidate_order_is_deterministic_for_linux() {
    let search = NativeLibSearch {
        platform: Platform::Linux,
        env_dir: None,
        exe_dir: Some(PathBuf::from("/opt/minidex/bin")),
        search_paths: vec![
            PathBuf::from("/usr/local/lib"),
            PathBuf::from("/usr/local/lib"),
            PathBuf::from("/opt/libs"),
        ],
    };
    let candidates = candidate_locations(&search);
    let expected = vec![
        (
            PathBuf::from("/opt/minidex/bin").join("libminidex_m8_native.so"),
            NativeLibOrigin::ExeDir,
        ),
        (
            PathBuf::from("/opt/minidex/bin").join("libminidex_m8_native.so.1"),
            NativeLibOrigin::ExeDir,
        ),
        (
            PathBuf::from("/opt/minidex/bin/lib").join("libminidex_m8_native.so"),
            NativeLibOrigin::ExeLibDir,
        ),
        (
            PathBuf::from("/opt/minidex/bin/lib").join("libminidex_m8_native.so.1"),
            NativeLibOrigin::ExeLibDir,
        ),
        (
            PathBuf::from("/opt/minidex/lib").join("libminidex_m8_native.so"),
            NativeLibOrigin::BundleLibDir,
        ),
        (
            PathBuf::from("/opt/minidex/lib").join("libminidex_m8_native.so.1"),
            NativeLibOrigin::BundleLibDir,
        ),
        (
            PathBuf::from("/opt/minidex/lib64").join("libminidex_m8_native.so"),
            NativeLibOrigin::BundleLibDir,
        ),
        (
            PathBuf::from("/opt/minidex/lib64").join("libminidex_m8_native.so.1"),
            NativeLibOrigin::BundleLibDir,
        ),
        (
            PathBuf::from("/usr/local/lib").join("libminidex_m8_native.so"),
            NativeLibOrigin::SearchPathEnv,
        ),
        (
            PathBuf::from("/usr/local/lib").join("libminidex_m8_native.so.1"),
            NativeLibOrigin::SearchPathEnv,
        ),
        (
            PathBuf::from("/opt/libs").join("libminidex_m8_native.so"),
            NativeLibOrigin::SearchPathEnv,
        ),
        (
            PathBuf::from("/opt/libs").join("libminidex_m8_native.so.1"),
            NativeLibOrigin::SearchPathEnv,
        ),
    ];
    assert_eq!(candidates.len(), expected.len());
    for (candidate, (path, origin)) in candidates.iter().zip(expected) {
        assert_eq!(candidate.path, path);
        assert_eq!(candidate.origin, origin);
    }
}

#[test]
fn windows_candidate_names_and_env_override_are_strict() {
    let search = NativeLibSearch {
        platform: Platform::Windows,
        env_dir: Some(PathBuf::from("C:/bundle/libs")),
        exe_dir: Some(PathBuf::from("C:/bundle")),
        search_paths: vec![PathBuf::from("C:/tools")],
    };
    let candidates = candidate_locations(&search);
    assert_eq!(candidates.len(), 1);
    assert_eq!(
        candidates[0].path,
        PathBuf::from("C:/bundle/libs").join("minidex_m8_native.dll")
    );
    assert_eq!(candidates[0].origin, NativeLibOrigin::EnvDir);
}

#[test]
fn resolve_prefers_env_dir_over_executable_dir() {
    let tmp = TempDir::new("env-first");
    let env_dir = tmp.path().join("env");
    let exe_dir = tmp.path().join("bin");
    touch(&env_dir.join(current_lib_name()));
    touch(&exe_dir.join(current_lib_name()));
    let search = NativeLibSearch {
        platform: Platform::current(),
        env_dir: Some(env_dir.clone()),
        exe_dir: Some(exe_dir),
        search_paths: Vec::new(),
    };
    let resolved = resolve_native_lib_in(&search).unwrap();
    assert_eq!(resolved.path, env_dir.join(current_lib_name()));
    assert_eq!(resolved.origin, NativeLibOrigin::EnvDir);
}

#[test]
fn resolve_prefers_exe_dir_then_bundle_lib_dir() {
    let tmp = TempDir::new("exe-lib-order");
    let bundle_root = tmp.path().join("bundle");
    let exe_dir = bundle_root.join("bin");
    let exe_lib_dir = exe_dir.join("lib");
    let sibling_lib_dir = bundle_root.join("lib");

    touch(&sibling_lib_dir.join(current_lib_name()));
    touch(&exe_lib_dir.join(current_lib_name()));
    touch(&exe_dir.join(current_lib_name()));

    let search = NativeLibSearch {
        platform: Platform::current(),
        env_dir: None,
        exe_dir: Some(exe_dir.clone()),
        search_paths: Vec::new(),
    };

    let resolved = resolve_native_lib_in(&search).unwrap();
    assert_eq!(resolved.path, exe_dir.join(current_lib_name()));
    assert_eq!(resolved.origin, NativeLibOrigin::ExeDir);

    std::fs::remove_file(exe_dir.join(current_lib_name())).unwrap();
    let resolved = resolve_native_lib_in(&search).unwrap();
    assert_eq!(resolved.path, exe_lib_dir.join(current_lib_name()));
    assert_eq!(resolved.origin, NativeLibOrigin::ExeLibDir);

    std::fs::remove_file(exe_lib_dir.join(current_lib_name())).unwrap();
    let resolved = resolve_native_lib_in(&search).unwrap();
    assert_eq!(resolved.path, sibling_lib_dir.join(current_lib_name()));
    assert_eq!(resolved.origin, NativeLibOrigin::BundleLibDir);
}

#[test]
fn resolve_falls_back_to_search_path_environment() {
    let tmp = TempDir::new("search-path");
    let exe_dir = tmp.path().join("bin");
    std::fs::create_dir_all(&exe_dir).unwrap();
    let search_dir = tmp.path().join("ldpath");
    touch(&search_dir.join(current_lib_name()));

    let search = NativeLibSearch {
        platform: Platform::current(),
        env_dir: None,
        exe_dir: Some(exe_dir),
        search_paths: vec![tmp.path().join("empty"), search_dir.clone()],
    };
    let resolved = resolve_native_lib_in(&search).unwrap();
    assert_eq!(resolved.path, search_dir.join(current_lib_name()));
    assert_eq!(resolved.origin, NativeLibOrigin::SearchPathEnv);
}

#[test]
fn env_dir_is_strict_and_reports_missing_file() {
    let tmp = TempDir::new("env-missing-file");
    let env_dir = tmp.path().join("env");
    let exe_dir = tmp.path().join("bin");
    std::fs::create_dir_all(&env_dir).unwrap();
    touch(&exe_dir.join(current_lib_name()));

    let search = NativeLibSearch {
        platform: Platform::current(),
        env_dir: Some(env_dir.clone()),
        exe_dir: Some(exe_dir),
        search_paths: Vec::new(),
    };
    let err = resolve_native_lib_in(&search).unwrap_err();
    match &err {
        NativeLibError::EnvLibMissing { dir, names } => {
            assert_eq!(dir, &env_dir);
            assert!(names.contains(&current_lib_name()));
        }
        other => panic!("unexpected error: {other:?}"),
    }
    let message = err.to_string();
    assert!(message.contains(NATIVE_LIB_DIR_ENV), "{message}");
    assert!(
        message.contains(&env_dir.display().to_string()),
        "{message}"
    );
    assert!(message.contains(current_lib_name()), "{message}");
}

#[test]
fn missing_env_dir_reports_the_configured_path() {
    let tmp = TempDir::new("env-missing-dir");
    let env_dir = tmp.path().join("does-not-exist");
    let search = NativeLibSearch {
        platform: Platform::current(),
        env_dir: Some(env_dir.clone()),
        exe_dir: None,
        search_paths: Vec::new(),
    };
    let err = resolve_native_lib_in(&search).unwrap_err();
    assert!(matches!(err, NativeLibError::EnvDirMissing { .. }));
    let message = err.to_string();
    assert!(message.contains(NATIVE_LIB_DIR_ENV), "{message}");
    assert!(
        message.contains(&env_dir.display().to_string()),
        "{message}"
    );
}

#[test]
fn env_dir_that_is_a_file_is_rejected_clearly() {
    let tmp = TempDir::new("env-not-dir");
    let env_file = tmp.path().join("not-a-directory");
    std::fs::write(&env_file, b"x").unwrap();
    let search = NativeLibSearch {
        platform: Platform::current(),
        env_dir: Some(env_file.clone()),
        exe_dir: None,
        search_paths: Vec::new(),
    };
    let err = resolve_native_lib_in(&search).unwrap_err();
    assert!(matches!(err, NativeLibError::EnvDirNotDirectory { .. }));
    assert!(err.to_string().contains("is not a directory"));
}

#[test]
fn not_found_error_lists_candidates_and_platform_hint() {
    let search = NativeLibSearch {
        platform: Platform::Linux,
        env_dir: None,
        exe_dir: Some(PathBuf::from("/missing/bin")),
        search_paths: vec![PathBuf::from("/missing/ldpath")],
    };
    let err = resolve_native_lib_in(&search).unwrap_err();
    let message = err.to_string();
    assert!(message.contains("minidex_m8_native"), "{message}");
    assert!(message.contains("libminidex_m8_native.so"), "{message}");
    assert!(message.contains("M8_NATIVE_LIB_DIR"), "{message}");
    assert!(message.contains("LD_LIBRARY_PATH"), "{message}");
    assert!(message.contains("Searched (in order):"), "{message}");
    assert!(message.contains("/missing/bin"), "{message}");
    assert!(message.contains("/missing/ldpath"), "{message}");

    let windows = NativeLibSearch {
        platform: Platform::Windows,
        env_dir: None,
        exe_dir: Some(PathBuf::from("C:/missing/bin")),
        search_paths: vec![PathBuf::from("C:/missing/tools")],
    };
    let err = resolve_native_lib_in(&windows).unwrap_err();
    let message = err.to_string();
    assert!(message.contains("minidex_m8_native.dll"), "{message}");
    assert!(message.contains("PATH"), "{message}");
}

#[test]
fn load_from_empty_dir_fails_with_env_error() {
    let tmp = TempDir::new("load-empty");
    let err = match LoadedNativeLib::load_from_dir(tmp.path()) {
        Ok(_) => panic!("loading from an empty directory must fail"),
        Err(err) => err,
    };
    assert!(matches!(err, NativeLibError::EnvLibMissing { .. }));
}

#[test]
fn load_reports_path_for_invalid_library_file() {
    let tmp = TempDir::new("load-invalid");
    let path = tmp.path().join(current_lib_name());
    std::fs::write(&path, b"not a shared library").unwrap();
    let err = match LoadedNativeLib::load_from_dir(tmp.path()) {
        Ok(_) => panic!("loading a text file as a library must fail"),
        Err(err) => err,
    };
    match &err {
        NativeLibError::LoadFailed {
            path: failed_path, ..
        } => assert_eq!(failed_path, &path),
        other => panic!("unexpected error: {other:?}"),
    }
    let message = err.to_string();
    assert!(
        message.contains(&path.display().to_string()),
        "message should name the failed path: {message}"
    );
    assert!(
        message.contains("failed to load minidex_m8_native"),
        "{message}"
    );
}

#[test]
fn platform_file_names_cover_supported_targets() {
    assert_eq!(Platform::Windows.file_names()[0], "minidex_m8_native.dll");
    assert_eq!(Platform::Linux.file_names()[0], "libminidex_m8_native.so");
    assert_eq!(Platform::Windows.search_path_env(), "PATH");
    assert_eq!(Platform::Linux.search_path_env(), "LD_LIBRARY_PATH");
    let current = NativeLibSearch::capture_current();
    assert_eq!(current.platform, Platform::current());
}
