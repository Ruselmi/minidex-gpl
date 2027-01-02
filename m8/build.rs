// SPDX-License-Identifier: GPL-3.0-or-later
fn main() {
    println!("cargo:rerun-if-env-changed=M8_NATIVE_LIB_DIR");
    println!("cargo:rerun-if-changed=native/dynarmic_bridge.h");
    println!("cargo:rerun-if-changed=native/dynarmic_bridge.cpp");
    println!("cargo:rerun-if-changed=native/angle_bridge.h");

    #[cfg(feature = "dynarmic-ffi")]
    {
        use std::collections::BTreeSet;
        use std::path::{Path, PathBuf};

        fn collect_archive_dirs(dir: &Path, dirs: &mut BTreeSet<PathBuf>, libs: &mut BTreeSet<String>) {
            let Ok(entries) = std::fs::read_dir(dir) else {
                return;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    collect_archive_dirs(&path, dirs, libs);
                } else if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                    if let Some(stem) = name.strip_prefix("lib").and_then(|s| s.strip_suffix(".a")) {
                        if let Some(parent) = path.parent() {
                            dirs.insert(parent.to_path_buf());
                        }
                        libs.insert(stem.to_string());
                    }
                }
            }
        }

        fn has_native_bridge(dir: &Path) -> bool {
            dir.join("libminidex_m8_native.a").is_file()
                || dir.join("minidex_m8_native.lib").is_file()
        }

        let lib_dir = match std::env::var("M8_NATIVE_LIB_DIR") {
            Ok(value) if !value.trim().is_empty() => value,
            _ => {
                let bundled = Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("native")
                    .join("build")
                    .join("lib");
                if has_native_bridge(&bundled) {
                    bundled.to_string_lossy().into_owned()
                } else {
                    std::env::var("OUT_DIR").expect(
                        "M8_NATIVE_LIB_DIR must point at the flat lib directory produced by \
                         m8/native/CMakeLists.txt (or the extracted minidex-m8-native release \
                         archive); alternatively build m8/native so native/build/lib exists",
                    )
                }
            }
        };
        let root = PathBuf::from(&lib_dir);
        let mut search_dirs = BTreeSet::new();
        let mut found_libs = BTreeSet::new();
        search_dirs.insert(root.clone());
        collect_archive_dirs(&root, &mut search_dirs, &mut found_libs);

        for dir in &search_dirs {
            println!("cargo:rustc-link-search=native={}", dir.display());
        }
        // Static library order matters for GNU ld on Linux (dependents before dependencies).
        for lib in ["minidex_m8_native", "dynarmic", "mcl", "fmt", "Zydis", "Zycore"] {
            if lib == "minidex_m8_native" || found_libs.contains(lib) {
                println!("cargo:rustc-link-lib=static={lib}");
            }
        }
        #[cfg(target_os = "linux")]
        {
            if !found_libs.contains("fmt") {
                println!("cargo:rustc-link-lib=dylib=fmt");
            }
            println!("cargo:rustc-link-lib=dylib=stdc++");
        }
    }
}
