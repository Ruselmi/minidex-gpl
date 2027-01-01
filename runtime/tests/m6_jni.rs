// SPDX-License-Identifier: GPL-3.0-or-later
//! M6.1 JNI bridge: native DEX methods dispatched into a loaded host shared
//! library (`System.loadLibrary` -> extract/dlopen, `Java_*` symbol lookup,
//! a minimal JNIEnv table, `RegisterNatives`).
//!
//! Fixture: tests/fixtures/m6_jni.dex (tests/java_src/m6_jni) and
//! tests/native/jnifn.c. On Unix the test compiles the C natives with a host
//! C compiler and runs the DEX fixture; if no compiler is available it skips
//! gracefully. On non-Unix hosts only symbol mangling and the "no host
//! library" path are exercised.

use minidex_runtime::jni::{
    jni_mangle_name, jni_symbol_base, jni_symbol_candidates, jni_symbol_overloaded,
};
use minidex_runtime::dex::Dex;
use minidex_runtime::vm::Vm;
use std::path::PathBuf;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn run_m6() -> Result<(String, Vec<String>), String> {
    let bytes = std::fs::read(fixture("m6_jni.dex")).map_err(|e| e.to_string())?;
    let dexes = Dex::parse_container(&bytes).map_err(|e| e.to_string())?;
    let mut out: Vec<u8> = Vec::new();
    let loaded;
    let result = {
        let mut vm = Vm::new(dexes, &mut out);
        let r = vm
            .run_main("Lcom/example/m6/JniProbe;")
            .map(|_| ())
            .map_err(|e| format!("{e}"));
        loaded = vm.jni_loaded_libs();
        r
    };
    result?;
    Ok((String::from_utf8_lossy(&out).into_owned(), loaded))
}

#[test]
fn jni_symbol_names_follow_the_mangling_rules() {
    assert_eq!(jni_mangle_name("a/b_c;d[e"), "a_b_1c_2d_3e");
    assert_eq!(jni_mangle_name("plainName"), "plainName");
    assert_eq!(
        jni_symbol_base("Lcom/example/m6/JniProbe;", "add"),
        "Java_com_example_m6_JniProbe_add"
    );
    assert_eq!(
        jni_symbol_base("Lcom/example/My_Class;", "do_it"),
        "Java_com_example_My_1Class_do_1it"
    );
    assert_eq!(
        jni_symbol_overloaded("Lcom/example/m6/JniProbe;", "add", "(II)I"),
        "Java_com_example_m6_JniProbe_add__II"
    );
    assert_eq!(
        jni_symbol_overloaded(
            "Lcom/example/m6/JniProbe;",
            "join",
            "(Ljava/lang/String;I)Ljava/lang/String;"
        ),
        "Java_com_example_m6_JniProbe_join__Ljava_lang_String_2I"
    );
    assert_eq!(
        jni_symbol_candidates("Lcom/example/m6/JniProbe;", "add", "(II)I"),
        vec![
            "Java_com_example_m6_JniProbe_add".to_string(),
            "Java_com_example_m6_JniProbe_add__II".to_string(),
        ]
    );
}

#[test]
fn jni_env_table_indices_match_jni_h() {
    use minidex_runtime::jni::jni_table as idx;
    // Standard JNINativeInterface_ slots from jni.h (JNI 1.6 / JDK 17).
    assert_eq!(idx::GET_VERSION, 4);
    assert_eq!(idx::EXCEPTION_OCCURRED, 15);
    assert_eq!(idx::EXCEPTION_CLEAR, 17);
    assert_eq!(idx::PUSH_LOCAL_FRAME, 19);
    assert_eq!(idx::POP_LOCAL_FRAME, 20);
    assert_eq!(idx::NEW_GLOBAL_REF, 21);
    assert_eq!(idx::DELETE_GLOBAL_REF, 22);
    assert_eq!(idx::DELETE_LOCAL_REF, 23);
    assert_eq!(idx::IS_SAME_OBJECT, 24);
    assert_eq!(idx::NEW_LOCAL_REF, 25);
    assert_eq!(idx::ENSURE_LOCAL_CAPACITY, 26);
    assert_eq!(idx::GET_OBJECT_CLASS, 31);
    assert_eq!(idx::NEW_STRING_UTF, 167);
    assert_eq!(idx::GET_STRING_UTF_LENGTH, 168);
    assert_eq!(idx::GET_STRING_UTF_CHARS, 169);
    assert_eq!(idx::RELEASE_STRING_UTF_CHARS, 170);
    assert_eq!(idx::GET_ARRAY_LENGTH, 171);
    assert_eq!(idx::NEW_INT_ARRAY, 179);
    assert_eq!(idx::GET_INT_ARRAY_ELEMENTS, 187);
    assert_eq!(idx::RELEASE_INT_ARRAY_ELEMENTS, 195);
    assert_eq!(idx::GET_INT_ARRAY_REGION, 203);
    assert_eq!(idx::SET_INT_ARRAY_REGION, 211);
    assert_eq!(idx::REGISTER_NATIVES, 215);
    assert_eq!(idx::UNREGISTER_NATIVES, 216);
    assert_eq!(idx::GET_JAVA_VM, 219);
    assert_eq!(idx::EXCEPTION_CHECK, 228);
    assert!(idx::LEN > idx::EXCEPTION_CHECK);
}

#[cfg(not(unix))]
#[test]
fn native_dex_method_without_host_library_is_unresolved() {
    let err = run_m6().unwrap_err();
    assert!(
        err.contains("unresolved method: Lcom/example/m6/JniProbe;->add(II)I"),
        "unexpected error: {err}"
    );
}

#[cfg(unix)]
mod unix {
    use super::*;
    use std::process::Command;
    use std::sync::OnceLock;

    fn source() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/native/jnifn.c")
    }

    fn build_lib() -> Option<(PathBuf, PathBuf)> {
        let out_dir = std::env::temp_dir().join(format!("minidex_m6_jni_{}", std::process::id()));
        std::fs::create_dir_all(&out_dir).ok()?;
        let out = out_dir.join("libm6jni.so");
        if out.exists() {
            return Some((out_dir, out));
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
                return Some((out_dir, out));
            }
        }
        None
    }

    fn built() -> Option<&'static (PathBuf, PathBuf)> {
        static BUILT: OnceLock<Option<(PathBuf, PathBuf)>> = OnceLock::new();
        BUILT.get_or_init(build_lib).as_ref()
    }

    #[test]
    fn vm_dispatches_native_methods_into_loaded_host_library() {
        let Some((dir, _lib)) = built() else {
            eprintln!(
                "skipping: no host C compiler (cc/gcc/clang) to build tests/native/jnifn.c"
            );
            return;
        };
        std::env::set_var("MINIDEX_JNI_LIB_DIR", dir);
        let (log, loaded) = run_m6().expect("run m6_jni.dex");
        assert_eq!(log, "add=5\nsub=5\ngreet=hello, world\n", "log:\n{log}");
        assert_eq!(loaded, vec!["m6jni".to_string()]);
    }
}
