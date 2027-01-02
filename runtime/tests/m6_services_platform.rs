// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests for the opt-in platform-backed `Vm` services (`binder_client`).
//!
//! The flag defaults off so manifest-backed M4 behaviour is unchanged. Unix
//! tests point `MINIDEX_PLATFORM_BIN` at mock `cmd`/`am` scripts and verify
//! that PackageManager/startActivity routing uses the real platform path.
use minidex_runtime::android::STUB_DEX;
use minidex_runtime::binder_client::PLATFORM_BIN_ENV;
use minidex_runtime::dex::Dex;
use minidex_runtime::vm::{Object, Value, Vm, PLATFORM_SERVICES_ENV};
use std::cell::RefCell;
use std::ffi::OsString;
use std::rc::Rc;
use std::sync::{Mutex, MutexGuard};

static ENV_LOCK: Mutex<()> = Mutex::new(());

fn lock_env() -> MutexGuard<'static, ()> {
    ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

struct EnvRestore {
    bin: Option<OsString>,
    services: Option<OsString>,
}

impl EnvRestore {
    fn capture() -> Self {
        EnvRestore {
            bin: std::env::var_os(PLATFORM_BIN_ENV),
            services: std::env::var_os(PLATFORM_SERVICES_ENV),
        }
    }
}

impl Drop for EnvRestore {
    fn drop(&mut self) {
        match &self.bin {
            Some(v) => std::env::set_var(PLATFORM_BIN_ENV, v),
            None => std::env::remove_var(PLATFORM_BIN_ENV),
        }
        match &self.services {
            Some(v) => std::env::set_var(PLATFORM_SERVICES_ENV, v),
            None => std::env::remove_var(PLATFORM_SERVICES_ENV),
        }
    }
}

fn test_vm(out: &mut Vec<u8>) -> Vm<'_> {
    let dexes = Dex::parse_container(STUB_DEX).expect("parse stub dex");
    Vm::new(dexes, out)
}

fn jstr(s: &str) -> Value {
    Value::Object(Rc::new(RefCell::new(Object {
        class: "Ljava/lang/String;".into(),
        string: Some(s.into()),
        ..Default::default()
    })))
}

fn call(vm: &mut Vm, cls: &str, name: &str, proto: &str, args: &[Value]) -> Value {
    vm.call_method(cls, name, proto, args)
        .unwrap_or_else(|e| panic!("{cls}->{name}{proto} failed: {e}"))
        .unwrap_or(Value::Null)
}

#[test]
fn platform_services_flag_defaults_off_and_setter_toggles() {
    let _lock = lock_env();
    let _env = EnvRestore::capture();
    std::env::remove_var(PLATFORM_SERVICES_ENV);
    let mut out = Vec::new();
    let mut vm = test_vm(&mut out);
    assert!(!vm.platform_services_enabled());
    vm.set_platform_services(true);
    assert!(vm.platform_services_enabled());
    vm.set_platform_services(false);
    assert!(!vm.platform_services_enabled());
}

#[test]
fn platform_services_env_enables_the_flag_at_construction() {
    let _lock = lock_env();
    let _env = EnvRestore::capture();
    std::env::set_var(PLATFORM_SERVICES_ENV, "1");
    let mut out = Vec::new();
    let vm = test_vm(&mut out);
    assert!(vm.platform_services_enabled());
    drop(vm);

    std::env::set_var(PLATFORM_SERVICES_ENV, "0");
    let mut out2 = Vec::new();
    let vm2 = test_vm(&mut out2);
    assert!(!vm2.platform_services_enabled());
}

#[test]
fn platform_failure_falls_back_to_name_not_found() {
    let _lock = lock_env();
    let _env = EnvRestore::capture();
    let missing = std::env::temp_dir().join(format!(
        "minidex-m6-platform-missing-{}",
        std::process::id()
    ));
    std::env::set_var(PLATFORM_BIN_ENV, &missing);
    std::env::remove_var(PLATFORM_SERVICES_ENV);
    let mut out = Vec::new();
    let mut vm = test_vm(&mut out);
    vm.set_platform_services(true);
    let pm = vm
        .new_object("Landroid/content/pm/PackageManager;")
        .expect("PackageManager");
    call(
        &mut vm,
        "Landroid/content/pm/PackageManager;",
        "<init>",
        "()V",
        &[pm.clone()],
    );
    let err = vm
        .call_method(
            "Landroid/content/pm/PackageManager;",
            "getPackageInfo",
            "(Ljava/lang/String;I)Landroid/content/pm/PackageInfo;",
            &[pm, jstr("com.example.unknown"), Value::Int(0)],
        )
        .expect_err("unknown package must throw");
    match err {
        minidex_runtime::vm::Fault::Exc(Value::Object(o)) => {
            assert_eq!(
                o.borrow().class,
                "Landroid/content/pm/PackageManager$NameNotFoundException;"
            );
        }
        other => panic!("unexpected fault: {other}"),
    }
}

#[cfg(unix)]
mod unix_mocks {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};

    fn mock_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "minidex-m6-platform-{tag}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create mock bin dir");
        dir
    }

    fn write_script(dir: &Path, name: &str, body: &str) {
        let path = dir.join(name);
        std::fs::write(&path, body).expect("write mock script");
        let mut perms = std::fs::metadata(&path).expect("stat").permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&path, perms).expect("chmod mock script");
    }

    fn install_cmd_and_am(tag: &str) -> PathBuf {
        let dir = mock_dir(tag);
        write_script(
            &dir,
            "cmd",
            "#!/bin/sh\n\
             case \"$1 $2\" in\n\
               \"package path\")\n\
                 if [ \"$3\" = \"com.fake.pkg\" ]; then\n\
                   echo \"package:/data/app/com.fake.pkg/base.apk\"\n\
                   echo \"package:/data/app/com.fake.pkg/split_config.apk\"\n\
                 else\n\
                   echo \"Error: package $3 not found\"\n\
                   exit 1\n\
                 fi\n\
                 ;;\n\
               \"package list\")\n\
                 echo \"package:com.fake.pkg\"\n\
                 echo \"package:com.other.pkg\"\n\
                 ;;\n\
               *)\n\
                 echo \"Error: unsupported $*\"\n\
                 exit 1\n\
                 ;;\n\
             esac\n",
        );
        write_script(
            &dir,
            "am",
            "#!/bin/sh\n\
             printf '%s\\n' \"$@\" > \"$(dirname \"$0\")/am_args.txt\"\n\
             echo \"Starting: Intent { cmp=$3 }\"\n",
        );
        dir
    }

    #[test]
    fn platform_package_info_reads_package_path_from_mock_bin() {
        let _lock = lock_env();
        let _env = EnvRestore::capture();
        let dir = install_cmd_and_am("pkg");
        std::env::set_var(PLATFORM_BIN_ENV, &dir);
        std::env::set_var(PLATFORM_SERVICES_ENV, "1");

        let mut out = Vec::new();
        let mut vm = test_vm(&mut out);
        assert!(vm.platform_services_enabled());
        let pm = vm
            .new_object("Landroid/content/pm/PackageManager;")
            .expect("PackageManager");
        call(
            &mut vm,
            "Landroid/content/pm/PackageManager;",
            "<init>",
            "()V",
            &[pm.clone()],
        );

        let info = call(
            &mut vm,
            "Landroid/content/pm/PackageManager;",
            "getPackageInfo",
            "(Ljava/lang/String;I)Landroid/content/pm/PackageInfo;",
            &[pm.clone(), jstr("com.fake.pkg"), Value::Int(0)],
        );
        assert_eq!(
            vm.get_string_field(
                &info,
                "Landroid/content/pm/PackageInfo;->packageName:Ljava/lang/String;"
            )
            .as_deref(),
            Some("com.fake.pkg")
        );
        assert!(matches!(
            vm.get_object_field(
                &info,
                "Landroid/content/pm/PackageInfo;->versionCode:I"
            ),
            Some(Value::Int(0))
        ));
        let app = vm
            .get_object_field(
                &info,
                "Landroid/content/pm/PackageInfo;->applicationInfo:Landroid/content/pm/ApplicationInfo;",
            )
            .expect("applicationInfo");
        for field in ["sourceDir", "publicSourceDir"] {
            let key = format!("Landroid/content/pm/ApplicationInfo;->{field}:Ljava/lang/String;");
            assert_eq!(
                vm.get_string_field(&app, &key).as_deref(),
                Some("/data/app/com.fake.pkg/base.apk")
            );
        }

        let list = call(
            &mut vm,
            "Landroid/content/pm/PackageManager;",
            "getInstalledPackages",
            "(I)Ljava/util/List;",
            &[pm.clone(), Value::Int(0)],
        );
        let size = call(&mut vm, "Ljava/util/ArrayList;", "size", "()I", &[list.clone()]);
        assert!(matches!(size, Value::Int(2)), "unexpected size: {size:?}");
        let first = call(
            &mut vm,
            "Ljava/util/ArrayList;",
            "get",
            "(I)Ljava/lang/Object;",
            &[list, Value::Int(0)],
        );
        assert_eq!(
            vm.get_string_field(
                &first,
                "Landroid/content/pm/PackageInfo;->packageName:Ljava/lang/String;"
            )
            .as_deref(),
            Some("com.fake.pkg")
        );

        let err = vm
            .call_method(
                "Landroid/content/pm/PackageManager;",
                "getPackageInfo",
                "(Ljava/lang/String;I)Landroid/content/pm/PackageInfo;",
                &[pm, jstr("com.unknown.pkg"), Value::Int(0)],
            )
            .expect_err("unknown package must throw");
        match err {
            minidex_runtime::vm::Fault::Exc(Value::Object(o)) => {
                assert_eq!(
                    o.borrow().class,
                    "Landroid/content/pm/PackageManager$NameNotFoundException;"
                );
            }
            other => panic!("unexpected fault: {other}"),
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn platform_start_activity_uses_mock_am_for_explicit_component() {
        let _lock = lock_env();
        let _env = EnvRestore::capture();
        let dir = install_cmd_and_am("am");
        std::env::set_var(PLATFORM_BIN_ENV, &dir);
        std::env::remove_var(PLATFORM_SERVICES_ENV);

        let mut out = Vec::new();
        let mut vm = test_vm(&mut out);
        vm.set_platform_services(true);
        let ctx = vm
            .new_object("Landroid/content/Context;")
            .expect("Context");
        call(&mut vm, "Landroid/content/Context;", "<init>", "()V", &[ctx.clone()]);

        let intent = vm
            .new_object("Landroid/content/Intent;")
            .expect("Intent");
        call(
            &mut vm,
            "Landroid/content/Intent;",
            "<init>",
            "()V",
            &[intent.clone()],
        );
        call(
            &mut vm,
            "Landroid/content/Intent;",
            "setClassName",
            "(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;",
            &[
                intent.clone(),
                jstr("com.example"),
                jstr("com.example.MainActivity"),
            ],
        );
        call(
            &mut vm,
            "Landroid/content/Context;",
            "startActivity",
            "(Landroid/content/Intent;)V",
            &[ctx.clone(), intent],
        );
        let args = std::fs::read_to_string(dir.join("am_args.txt")).expect("am invoked");
        assert_eq!(
            args.lines().collect::<Vec<_>>(),
            vec!["start", "-n", "com.example/com.example.MainActivity"]
        );

        let _ = std::fs::remove_file(dir.join("am_args.txt"));
        let plain = vm
            .new_object("Landroid/content/Intent;")
            .expect("Intent");
        call(
            &mut vm,
            "Landroid/content/Intent;",
            "<init>",
            "()V",
            &[plain.clone()],
        );
        call(
            &mut vm,
            "Landroid/content/Context;",
            "startActivity",
            "(Landroid/content/Intent;)V",
            &[ctx, plain],
        );
        assert!(
            !dir.join("am_args.txt").exists(),
            "startActivity without an explicit component must not call am"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
