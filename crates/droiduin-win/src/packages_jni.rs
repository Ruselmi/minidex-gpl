//! Windows-native `droiduin.app.InstalledPackages` JNI hooks.
//!
//! Registers all 10 native methods so `Activity.attach(...)` and `PackageManager`
//! queries run cleanly on Windows without Linux broker IPC.

use std::ffi::c_void;
use std::fs::File;
use std::ptr;

use apk::signing;
use jni::objects::{JClass, JObject, JObjectArray, JString};
use jni::sys::{jboolean, jint, jintArray, jobjectArray, jstring};
use jni::{JNIEnv, NativeMethod};

const INSTALLED_PACKAGES: &str = "droiduin/app/InstalledPackages";

fn get_string(env: &mut JNIEnv<'_>, s: &JString<'_>) -> Option<String> {
    if s.is_null() {
        return None;
    }
    env.get_string(s).ok().map(String::from)
}

fn new_string(env: &mut JNIEnv<'_>, s: Option<&str>) -> jstring {
    s.and_then(|s| env.new_string(s).ok())
        .map_or(ptr::null_mut(), |s| s.into_raw())
}

fn to_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

/// `nativeVisible(ownApk)`: returns flattened `[name, apkPath, uid]` triplets.
extern "system" fn visible(mut env: JNIEnv<'_>, _cls: JClass<'_>, _apk: JString<'_>) -> jobjectArray {
    env.new_object_array(0, "java/lang/String", JObject::null())
        .map(|a| a.into_raw())
        .unwrap_or(ptr::null_mut())
}

/// `nativeInstalledCode(apk)`: returns null (no separate install-time cache on Windows).
extern "system" fn installed_code(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _apk: JString<'_>,
) -> jobjectArray {
    ptr::null_mut()
}

/// `nativeLinkStates(packageName, hosts)`: returns null (App Links unknown).
extern "system" fn link_states(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _pkg: JString<'_>,
    _hosts: JObjectArray<'_>,
) -> jintArray {
    ptr::null_mut()
}

/// `nativeSigners(apk)`: extracts APK v2/v3 signer DER certificates as hex lines.
extern "system" fn signers(mut env: JNIEnv<'_>, _cls: JClass<'_>, apk: JString<'_>) -> jstring {
    let text = get_string(&mut env, &apk).and_then(|path| {
        let mut file = File::open(&path).ok()?;
        let found = signing::signers(&mut file).ok()??;
        let lines: Vec<String> = found.certs.iter().map(|c| to_hex(c)).collect();
        (!lines.is_empty()).then(|| lines.join("\n"))
    });
    new_string(&mut env, text.as_deref())
}

extern "system" fn installer(_env: JNIEnv<'_>, _cls: JClass<'_>, _pkg: JString<'_>) -> jstring {
    ptr::null_mut()
}

extern "system" fn microg_cert_pin(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _pkg: JString<'_>,
) -> jstring {
    ptr::null_mut()
}

extern "system" fn can_install(_env: JNIEnv<'_>, _cls: JClass<'_>, _pkg: JString<'_>) -> jboolean {
    0
}

extern "system" fn install(
    mut env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _apks: JObjectArray<'_>,
    _me: JString<'_>,
    _confirm: jboolean,
) -> jstring {
    new_string(&mut env, Some("unsupported on Windows host"))
}

extern "system" fn uninstall(
    mut env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _pkg: JString<'_>,
    _me: JString<'_>,
) -> jstring {
    new_string(&mut env, Some("unsupported on Windows host"))
}

extern "system" fn package_for_uid(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _uid: jint,
) -> jstring {
    ptr::null_mut()
}

pub fn register(env: &mut JNIEnv<'_>) -> Result<(), Box<dyn std::error::Error>> {
    let cls = env.find_class(INSTALLED_PACKAGES)?;
    let method = |name: &str, sig: &str, fn_ptr: *mut c_void| NativeMethod {
        name: name.into(),
        sig: sig.into(),
        fn_ptr,
    };
    const S_S: &str = "(Ljava/lang/String;)Ljava/lang/String;";
    const SS_S: &str = "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;";
    env.register_native_methods(
        cls,
        &[
            method(
                "nativeVisible",
                "(Ljava/lang/String;)[Ljava/lang/String;",
                visible as *mut c_void,
            ),
            method(
                "nativeInstalledCode",
                "(Ljava/lang/String;)[Ljava/lang/String;",
                installed_code as *mut c_void,
            ),
            method(
                "nativeLinkStates",
                "(Ljava/lang/String;[Ljava/lang/String;)[I",
                link_states as *mut c_void,
            ),
            method("nativeSigners", S_S, signers as *mut c_void),
            method("nativeInstaller", S_S, installer as *mut c_void),
            method("nativeMicrogCertPin", S_S, microg_cert_pin as *mut c_void),
            method(
                "nativeCanInstall",
                "(Ljava/lang/String;)Z",
                can_install as *mut c_void,
            ),
            method(
                "nativeInstall",
                "([Ljava/lang/String;Ljava/lang/String;Z)Ljava/lang/String;",
                install as *mut c_void,
            ),
            method("nativeUninstall", SS_S, uninstall as *mut c_void),
            method(
                "nativePackageForUid",
                "(I)Ljava/lang/String;",
                package_for_uid as *mut c_void,
            ),
        ],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_encodes_bytes_lowercase() {
        assert_eq!(to_hex(&[0x0a, 0xff, 0x00, 0x3b]), "0aff003b");
    }
}
