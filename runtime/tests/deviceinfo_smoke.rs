// SPDX-License-Identifier: GPL-3.0-or-later
//! Progress smoke test for the real DeviceInfo release APK
//! (`com.ytheekshana.deviceinfo`). The APK is a local developer fixture and
//! is not checked in, so the test skips cleanly when it is absent.
//!
//! A full launch is not reachable yet (see `notes/deviceinfo-chase.md`), so
//! this asserts the achieved state: the runtime gets well into the app's
//! startup path and only stops on a missing platform symbol, never on a VM
//! fault (class-loading failure, unimplemented opcode, internal error).

use minidex_runtime::android::AppSession;
use std::path::Path;

const APK: &str = r"C:\Users\rusel\.capy\work\di_test.apk";

#[test]
fn deviceinfo_apk_reaches_app_startup_without_vm_faults() {
    let path = Path::new(APK);
    if !path.exists() {
        eprintln!("skipping: fixture {} not present", APK);
        return;
    }
    let mut out: Vec<u8> = Vec::new();
    match AppSession::launch(path, &mut out) {
        Ok(session) => {
            assert_eq!(session.manifest.package, "com.ytheekshana.deviceinfo");
        }
        Err(e) => {
            assert!(
                e.starts_with("unresolved method:") || e.starts_with("uncaught exception"),
                "expected a platform-symbol gap, got a VM fault: {e}"
            );
            assert!(
                !e.contains("unimplemented opcode") && !e.contains("class not found"),
                "VM opcode/class fault: {e}"
            );
            // Milestones already covered by the bundled stub framework; hitting
            // one of these again means a regression in `android_stubs.dex`.
            for milestone in [
                "Ljava/util/WeakHashMap;",
                "Ljava/lang/ref/WeakReference;",
                "Ljava/util/concurrent/CopyOnWriteArraySet;",
                "Ljava/util/AbstractList;",
                "Ljava/util/concurrent/Executors;",
                "Ljava/lang/Class;->getCanonicalName",
                "Ljava/lang/Class;->isAssignableFrom",
                "Ljava/util/Collections;->synchronizedMap",
                "Ljava/util/UUID;",
            ] {
                assert!(
                    !e.contains(milestone),
                    "regressed to an earlier blocker ({milestone}): {e}"
                );
            }
        }
    }
}
