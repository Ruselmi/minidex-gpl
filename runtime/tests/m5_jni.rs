// SPDX-License-Identifier: GPL-3.0-or-later
//! Host JNI dynamic loading (`HostLibrary`): `dlopen`/`dlsym`/`dlclose` over
//! `tests/native/jnifn.c` compiled into a temporary shared object with the
//! host C compiler. If no compiler is available the test skips gracefully.
//!
//! On non-Unix hosts `HostLibrary::load` must return a clear error instead of
//! panicking.

#[cfg(unix)]
mod unix {
    use minidex_runtime::jni::HostLibrary;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::OnceLock;

    const ADD_SYMBOL: &str = "Java_com_example_m5_Probe_add";

    fn source() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/native/jnifn.c")
    }

    fn build_lib() -> Option<PathBuf> {
        let out_dir = std::env::temp_dir().join(format!("minidex_m5_jni_{}", std::process::id()));
        std::fs::create_dir_all(&out_dir).ok()?;
        let out = out_dir.join("libjnifn.so");
        if out.exists() {
            return Some(out);
        }
        let mut compilers: Vec<String> = Vec::new();
        if let Ok(cc) = std::env::var("CC") {
            if !cc.trim().is_empty() {
                compilers.push(cc);
            }
        }
        compilers.extend(["cc", "gcc", "clang"].iter().map(|s| s.to_string()));
        for cc in compilers {
            let status = Command::new(&cc)
                .arg("-shared")
                .arg("-fPIC")
                .arg("-O2")
                .arg("-o")
                .arg(&out)
                .arg(source())
                .status();
            if matches!(status, Ok(s) if s.success()) && out.exists() {
                return Some(out);
            }
        }
        None
    }

    fn lib_path() -> Option<&'static PathBuf> {
        static BUILT: OnceLock<Option<PathBuf>> = OnceLock::new();
        BUILT.get_or_init(build_lib).as_ref()
    }

    #[test]
    fn loads_and_calls_env_free_jni_natives() {
        let Some(path) = lib_path() else {
            eprintln!(
                "skipping: no host C compiler (cc/gcc/clang) to build tests/native/jnifn.c"
            );
            return;
        };
        let lib = HostLibrary::load(path.to_str().unwrap()).expect("load libjnifn.so");
        assert!(lib.symbol_exists(ADD_SYMBOL));
        assert!(lib.symbol_exists("JNI_OnLoad"));
        assert!(!lib.symbol_exists("Java_com_example_m5_Probe_missing"));
        assert_eq!(lib.call_jni_int_i_ii(ADD_SYMBOL, 2, 3).unwrap(), 5);
        assert_eq!(lib.call_jni_int_i_ii(ADD_SYMBOL, -7, 7).unwrap(), 0);
        assert_eq!(lib.call_jni_int_i_ii(ADD_SYMBOL, 1_000_000, 2).unwrap(), 1_000_002);
        assert_eq!(lib.call_onload().unwrap(), 0x0001_0006);
        let err = lib
            .call_jni_int_i_ii("Java_com_example_m5_Probe_missing", 1, 2)
            .unwrap_err();
        assert!(err.contains("symbol not found"), "unexpected error: {err}");
    }

    #[test]
    fn load_missing_library_returns_error() {
        let missing = std::env::temp_dir().join("minidex_m5_jni_no_such_lib_12345.so");
        let err = HostLibrary::load(missing.to_str().unwrap()).unwrap_err();
        assert!(err.starts_with("dlopen failed"), "unexpected error: {err}");
    }
}

#[cfg(not(unix))]
mod non_unix {
    use minidex_runtime::jni::HostLibrary;

    #[test]
    fn host_loading_fails_gracefully_off_unix() {
        let err = HostLibrary::load("libjnifn.so").unwrap_err();
        assert!(err.contains("unix"), "unexpected error: {err}");
        assert!(err.contains("dlopen"), "unexpected error: {err}");
    }
}
