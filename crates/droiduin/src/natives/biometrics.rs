//! `android.hardware.biometrics.BiometricManager$Host` natives: authenticating the desktop's
//! user (`crate::host_auth`).

use std::{
    ffi::c_void,
    net::Shutdown,
    os::{
        fd::{BorrowedFd, FromRawFd as _, IntoRawFd as _, OwnedFd},
        unix::net::UnixStream,
    },
};

use jni::{
    JNIEnv, NativeMethod,
    objects::JClass,
    sys::{jboolean, jint},
};

use crate::host_auth::{self, Allowed, Outcome};

pub(super) fn register(env: &mut JNIEnv) -> jni::errors::Result<()> {
    env.register_native_methods(
        "android/hardware/biometrics/BiometricManager$Host",
        &[
            NativeMethod {
                name: "nAvailable".into(),
                sig: "()I".into(),
                fn_ptr: available as *mut c_void,
            },
            NativeMethod {
                name: "nBegin".into(),
                sig: "(ZZ)I".into(),
                fn_ptr: begin as *mut c_void,
            },
            NativeMethod {
                name: "nWait".into(),
                sig: "(I)I".into(),
                fn_ptr: wait as *mut c_void,
            },
            NativeMethod {
                name: "nCancel".into(),
                sig: "(I)V".into(),
                fn_ptr: cancel as *mut c_void,
            },
            NativeMethod {
                name: "nClose".into(),
                sig: "(I)V".into(),
                fn_ptr: close as *mut c_void,
            },
        ],
    )
}

/// `Host.CREDENTIAL` (1) and `Host.BIOMETRIC` (2), as available.
extern "system" fn available(_: JNIEnv, _: JClass) -> jint {
    let a = host_auth::available();
    jint::from(a.device_secure) | jint::from(a.biometric) << 1
}

/// Starts an authentication: its socket, for the others and [`close`], or -1.
extern "system" fn begin(_: JNIEnv, _: JClass, biometric: jboolean, credential: jboolean) -> jint {
    let allowed = Allowed {
        biometric: biometric != 0,
        credential: credential != 0,
    };
    match host_auth::begin(allowed) {
        Ok(socket) => socket.into_raw_fd(),
        Err(e) => {
            eprintln!("W/BiometricPrompt: no authentication: {e}");
            -1
        }
    }
}

/// Waits for the outcome: the `AUTHENTICATION_RESULT_TYPE_*`, or a `BIOMETRIC_ERROR_*`
/// negated.
extern "system" fn wait(_: JNIEnv, _: JClass, socket: jint) -> jint {
    match with(socket, host_auth::wait).flatten() {
        Some(Outcome::Succeeded(kind)) => kind,
        Some(Outcome::Failed(error)) => -error,
        None => -host_auth::ERROR_HW_UNAVAILABLE,
    }
}

/// Cancels it: ends a [`wait`] on another thread, and what the user is asked.
extern "system" fn cancel(_: JNIEnv, _: JClass, socket: jint) {
    with(socket, |s| s.shutdown(Shutdown::Both).ok());
}

extern "system" fn close(_: JNIEnv, _: JClass, socket: jint) {
    // SAFETY: the descriptor `begin` handed over; Java closes it once, after its last use.
    drop(unsafe { OwnedFd::from_raw_fd(socket) });
}

fn with<T>(socket: jint, f: impl FnOnce(&UnixStream) -> T) -> Option<T> {
    // SAFETY: Java closes the socket only after the calls using it.
    let fd = unsafe { BorrowedFd::borrow_raw(socket) };
    fd.try_clone_to_owned()
        .ok()
        .map(|fd| f(&UnixStream::from(fd)))
}
