// SPDX-License-Identifier: GPL-3.0-or-later
fn main() {
    println!("cargo:rerun-if-env-changed=M8_NATIVE_LIB_DIR");
    println!("cargo:rerun-if-changed=native/dynarmic_bridge.h");
    println!("cargo:rerun-if-changed=native/dynarmic_bridge.cpp");
    println!("cargo:rerun-if-changed=native/angle_bridge.h");

    #[cfg(feature = "dynarmic-ffi")]
    {
        let lib_dir = std::env::var("M8_NATIVE_LIB_DIR")
            .or_else(|_| std::env::var("OUT_DIR"))
            .expect("M8_NATIVE_LIB_DIR or OUT_DIR must be set for dynarmic-ffi");
        println!("cargo:rustc-link-search=native={lib_dir}");
        println!("cargo:rustc-link-lib=static=minidex_m8_native");
        #[cfg(target_os = "linux")]
        println!("cargo:rustc-link-lib=dylib=stdc++");
    }
}
