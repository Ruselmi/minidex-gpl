// SPDX-License-Identifier: GPL-3.0-or-later
//! M7 host wiring tests: permissions, notifications, SharedPreferences, and
//! org.json backed by `permissions`/`storage` through the VM natives.

use minidex_runtime::android::STUB_DEX;
use minidex_runtime::dex::Dex;
use minidex_runtime::vm::{Object, Value, Vm};
use std::cell::RefCell;
use std::rc::Rc;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

fn jstr(s: &str) -> Value {
    Value::Object(Rc::new(RefCell::new(Object {
        class: "Ljava/lang/String;".into(),
        string: Some(s.to_string()),
        ..Default::default()
    })))
}

static TEMP_COUNTER: AtomicUsize = AtomicUsize::new(0);

fn temp_dir(tag: &str) -> PathBuf {
    let n = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "minidex-m7-host-{}-{tag}-{n}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn test_vm<'w>(out: &'w mut Vec<u8>, data_dir: &PathBuf) -> Vm<'w> {
    let dexes = Dex::parse_container(STUB_DEX).expect("parse stub dex");
    let mut vm = Vm::new(dexes, out);
    vm.set_host_data_dir(data_dir.clone());
    vm
}

fn new_activity(vm: &mut Vm<'_>, package: &str) -> Value {
    let activity = vm.new_object("Landroid/app/Activity;").expect("activity");
    let _ = vm.call_method(
        "Landroid/app/Activity;",
        "<init>",
        "()V",
        &[activity.clone()],
    );
    vm.set_string_field(
        &activity,
        "Landroid/content/Context;->packageName:Ljava/lang/String;",
        package,
    );
    activity
}

fn int_of(v: Option<Value>) -> Option<i32> {
    match v {
        Some(Value::Int(i)) => Some(i),
        _ => None,
    }
}

fn call(vm: &mut Vm<'_>, class: &str, name: &str, proto: &str, args: &[Value]) -> Option<Value> {
    vm.call_method(class, name, proto, args)
        .unwrap_or_else(|e| panic!("{class}->{name}{proto} failed: {e}"))
}

#[test]
fn permission_flow_default_deny_request_grant_and_persistence() {
    let dir = temp_dir("perms");
    let pkg = "com.example.m7host";
    let mut out = Vec::new();

    {
        let mut vm = test_vm(&mut out, &dir);
        vm.set_manifest_permissions(&[
            "android.permission.INTERNET",
            "android.permission.CAMERA",
            "android.permission.RECORD_AUDIO",
        ]);
        let activity = new_activity(&mut vm, pkg);

        let internet = call(
            &mut vm,
            "Landroid/app/Activity;",
            "checkSelfPermission",
            "(Ljava/lang/String;)I",
            &[activity.clone(), jstr("android.permission.INTERNET")],
        );
        assert_eq!(int_of(internet), Some(0), "normal permission granted");

        let camera = call(
            &mut vm,
            "Landroid/app/Activity;",
            "checkSelfPermission",
            "(Ljava/lang/String;)I",
            &[activity.clone(), jstr("android.permission.CAMERA")],
        );
        assert_eq!(int_of(camera), Some(-1), "dangerous permission denied");

        let pm = vm
            .new_object("Landroid/content/pm/PackageManager;")
            .expect("pm");
        let pm_camera = call(
            &mut vm,
            "Landroid/content/pm/PackageManager;",
            "checkPermission",
            "(Ljava/lang/String;Ljava/lang/String;)I",
            &[
                pm,
                jstr("android.permission.CAMERA"),
                jstr(pkg),
            ],
        );
        assert_eq!(int_of(pm_camera), Some(-1));

        let rationale = call(
            &mut vm,
            "Landroid/app/Activity;",
            "shouldShowRequestPermissionRationale",
            "(Ljava/lang/String;)Z",
            &[activity.clone(), jstr("android.permission.CAMERA")],
        );
        assert_eq!(int_of(rationale), Some(0));

        let perms = vec![
            jstr("android.permission.CAMERA"),
            jstr("android.permission.RECORD_AUDIO"),
        ];
        let perm_arr = vm.new_object("[Ljava/lang/String;").expect("array");
        if let Value::Object(ref o) = perm_arr {
            o.borrow_mut().array = Some(perms);
        }
        call(
            &mut vm,
            "Landroid/app/Activity;",
            "requestPermissions",
            "([Ljava/lang/String;I)V",
            &[activity.clone(), perm_arr, Value::Int(7)],
        );

        let result = vm.take_permission_result(7).expect("request result");
        assert_eq!(
            result,
            vec![
                ("android.permission.CAMERA".to_string(), 0),
                ("android.permission.RECORD_AUDIO".to_string(), 0)
            ]
        );
        let camera_after = call(
            &mut vm,
            "Landroid/app/Activity;",
            "checkSelfPermission",
            "(Ljava/lang/String;)I",
            &[activity.clone(), jstr("android.permission.CAMERA")],
        );
        assert_eq!(int_of(camera_after), Some(0));

        // Undeclared permission requests resolve to a recorded denial.
        let bad = vm.new_object("[Ljava/lang/String;").expect("array");
        if let Value::Object(ref o) = bad {
            o.borrow_mut().array = Some(vec![jstr("android.permission.READ_SMS")]);
        }
        call(
            &mut vm,
            "Landroid/app/Activity;",
            "requestPermissions",
            "([Ljava/lang/String;I)V",
            &[activity.clone(), bad, Value::Int(9)],
        );
        let bad_result = vm.take_permission_result(9).expect("denied result");
        assert_eq!(bad_result, vec![("android.permission.READ_SMS".to_string(), -1)]);
    }

    let text = String::from_utf8_lossy(&out);
    assert!(
        text.contains("I/Permissions: onRequestPermissionsResult requestCode=7"),
        "callback log missing: {text}"
    );
    assert!(
        dir.join("app_data")
            .join(pkg)
            .join("shared_prefs")
            .exists()
            || dir.join("app_data").join(pkg).join("permissions.json").exists(),
        "permissions.json was not persisted"
    );

    let mut out2 = Vec::new();
    let mut vm2 = test_vm(&mut out2, &dir);
    vm2.set_manifest_permissions(&[
        "android.permission.INTERNET",
        "android.permission.CAMERA",
        "android.permission.RECORD_AUDIO",
    ]);
    let activity2 = new_activity(&mut vm2, pkg);
    let camera_restored = call(
        &mut vm2,
        "Landroid/app/Activity;",
        "checkSelfPermission",
        "(Ljava/lang/String;)I",
        &[activity2, jstr("android.permission.CAMERA")],
    );
    assert_eq!(int_of(camera_restored), Some(0), "grant persisted across VMs");
}

#[test]
fn shared_preferences_round_trip_and_persistence() {
    let dir = temp_dir("prefs");
    let pkg = "com.example.m7host";
    let mut out = Vec::new();

    {
        let mut vm = test_vm(&mut out, &dir);
        let activity = new_activity(&mut vm, pkg);
        let prefs = call(
            &mut vm,
            "Landroid/app/Activity;",
            "getSharedPreferences",
            "(Ljava/lang/String;I)Landroid/content/SharedPreferences;",
            &[activity.clone(), jstr("settings"), Value::Int(0)],
        )
        .expect("prefs");
        let prefs_class = match &prefs {
            Value::Object(o) => o.borrow().class.clone(),
            _ => panic!("prefs not object"),
        };
        let editor = call(
            &mut vm,
            &prefs_class,
            "edit",
            "()Landroid/content/SharedPreferences$Editor;",
            &[prefs.clone()],
        )
        .expect("editor");
        // EditorImpl methods are dispatched on the receiver's actual class.
        let ed_class = match &editor {
            Value::Object(o) => o.borrow().class.clone(),
            _ => panic!("editor not object"),
        };
        call(
            &mut vm,
            &ed_class,
            "putString",
            "(Ljava/lang/String;Ljava/lang/String;)Landroid/content/SharedPreferences$Editor;",
            &[editor.clone(), jstr("name"), jstr("Ada")],
        );
        call(
            &mut vm,
            &ed_class,
            "putInt",
            "(Ljava/lang/String;I)Landroid/content/SharedPreferences$Editor;",
            &[editor.clone(), jstr("count"), Value::Int(3)],
        );
        call(
            &mut vm,
            &ed_class,
            "putBoolean",
            "(Ljava/lang/String;Z)Landroid/content/SharedPreferences$Editor;",
            &[editor.clone(), jstr("dark"), Value::Int(1)],
        );
        call(
            &mut vm,
            &ed_class,
            "remove",
            "(Ljava/lang/String;)Landroid/content/SharedPreferences$Editor;",
            &[editor.clone(), jstr("missing")],
        );
        let ok = call(&mut vm, &ed_class, "commit", "()Z", &[editor]);
        assert_eq!(int_of(ok), Some(1));

        let name = call(
            &mut vm,
            &prefs_class,
            "getString",
            "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            &[prefs.clone(), jstr("name"), Value::Null],
        );
        assert_eq!(vm.value_text(&name.unwrap()), "Ada");
        let count = call(
            &mut vm,
            &prefs_class,
            "getInt",
            "(Ljava/lang/String;I)I",
            &[prefs.clone(), jstr("count"), Value::Int(0)],
        );
        assert_eq!(int_of(count), Some(3));
        let dark = call(
            &mut vm,
            &prefs_class,
            "getBoolean",
            "(Ljava/lang/String;Z)Z",
            &[prefs.clone(), jstr("dark"), Value::Int(0)],
        );
        assert_eq!(int_of(dark), Some(1));
        let missing = call(
            &mut vm,
            &prefs_class,
            "contains",
            "(Ljava/lang/String;)Z",
            &[prefs.clone(), jstr("missing")],
        );
        assert_eq!(int_of(missing), Some(0));
    }

    assert!(dir
        .join("app_data")
        .join(pkg)
        .join("shared_prefs")
        .join("settings.xml")
        .exists());

    let mut out2 = Vec::new();
    let mut vm2 = test_vm(&mut out2, &dir);
    let activity2 = new_activity(&mut vm2, pkg);
    let prefs2 = call(
        &mut vm2,
        "Landroid/app/Activity;",
        "getSharedPreferences",
        "(Ljava/lang/String;I)Landroid/content/SharedPreferences;",
        &[activity2, jstr("settings"), Value::Int(0)],
    )
    .expect("prefs2");
    let pclass = match &prefs2 {
        Value::Object(o) => o.borrow().class.clone(),
        _ => panic!(),
    };
    let name = call(
        &mut vm2,
        &pclass,
        "getString",
        "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
        &[prefs2.clone(), jstr("name"), Value::Null],
    );
    assert_eq!(vm2.value_text(&name.unwrap()), "Ada");
    let count = call(
        &mut vm2,
        &pclass,
        "getInt",
        "(Ljava/lang/String;I)I",
        &[prefs2, jstr("count"), Value::Int(0)],
    );
    assert_eq!(int_of(count), Some(3));
}

#[test]
fn notification_channel_and_notify_are_host_backed() {
    let dir = temp_dir("notify");
    let pkg = "com.example.m7host";
    let mut out = Vec::new();
    let mut vm = test_vm(&mut out, &dir);
    let activity = new_activity(&mut vm, pkg);
    let mgr = call(
        &mut vm,
        "Landroid/app/Activity;",
        "getSystemService",
        "(Ljava/lang/String;)Ljava/lang/Object;",
        &[activity.clone(), jstr("notification")],
    )
    .expect("manager");
    let mgr_class = match &mgr {
        Value::Object(o) => o.borrow().class.clone(),
        _ => panic!("manager not object"),
    };

    let channel = vm
        .new_object("Landroid/app/NotificationChannel;")
        .expect("channel");
    call(
        &mut vm,
        "Landroid/app/NotificationChannel;",
        "<init>",
        "(Ljava/lang/String;Ljava/lang/CharSequence;I)V",
        &[
            channel.clone(),
            jstr("messages"),
            jstr("Messages"),
            Value::Int(3),
        ],
    );
    call(
        &mut vm,
        &mgr_class,
        "createNotificationChannel",
        "(Landroid/app/NotificationChannel;)V",
        &[mgr.clone(), channel],
    );

    let context = activity;
    let builder = vm
        .new_object("Landroid/app/Notification$Builder;")
        .expect("builder");
    call(
        &mut vm,
        "Landroid/app/Notification$Builder;",
        "<init>",
        "(Landroid/content/Context;Ljava/lang/String;)V",
        &[builder.clone(), context, jstr("messages")],
    );
    call(
        &mut vm,
        "Landroid/app/Notification$Builder;",
        "setContentTitle",
        "(Ljava/lang/CharSequence;)Landroid/app/Notification$Builder;",
        &[builder.clone(), jstr("Hi")],
    );
    call(
        &mut vm,
        "Landroid/app/Notification$Builder;",
        "setContentText",
        "(Ljava/lang/CharSequence;)Landroid/app/Notification$Builder;",
        &[builder.clone(), jstr("Body")],
    );
    let notif = call(
        &mut vm,
        "Landroid/app/Notification$Builder;",
        "build",
        "()Landroid/app/Notification;",
        &[builder],
    )
    .expect("notif");

    call(
        &mut vm,
        &mgr_class,
        "notify",
        "(ILandroid/app/Notification;)V",
        &[mgr.clone(), Value::Int(5), notif],
    );
    assert_eq!(vm.host_notification_count(pkg), 1);
    let active = call(
        &mut vm,
        &mgr_class,
        "getActiveNotificationCount",
        "()I",
        &[mgr.clone()],
    );
    assert_eq!(int_of(active), Some(1));
    call(&mut vm, &mgr_class, "cancel", "(I)V", &[mgr.clone(), Value::Int(5)]);
    assert_eq!(vm.host_notification_count(pkg), 0);
    let active2 = call(
        &mut vm,
        &mgr_class,
        "getActiveNotificationCount",
        "()I",
        &[mgr],
    );
    assert_eq!(int_of(active2), Some(0));
    let log = String::from_utf8_lossy(&out);
    assert!(log.contains("I/NotificationManager: notify"), "{log}");
}

#[test]
fn json_object_and_array_parse_put_and_serialize() {
    let dir = temp_dir("json");
    let mut out = Vec::new();
    let mut vm = test_vm(&mut out, &dir);

    let obj = vm.new_object("Lorg/json/JSONObject;").expect("json object");
    call(
        &mut vm,
        "Lorg/json/JSONObject;",
        "<init>",
        "(Ljava/lang/String;)V",
        &[
            obj.clone(),
            jstr("{\"a\":1,\"b\":[\"x\",true]}"),
        ],
    );
    let a = call(
        &mut vm,
        "Lorg/json/JSONObject;",
        "getInt",
        "(Ljava/lang/String;)I",
        &[obj.clone(), jstr("a")],
    );
    assert_eq!(int_of(a), Some(1));
    let arr = call(
        &mut vm,
        "Lorg/json/JSONObject;",
        "getJSONArray",
        "(Ljava/lang/String;)Lorg/json/JSONArray;",
        &[obj.clone(), jstr("b")],
    )
    .expect("array");
    let alen = call(&mut vm, "Lorg/json/JSONArray;", "length", "()I", &[arr.clone()]);
    assert_eq!(int_of(alen), Some(2));
    let first = call(
        &mut vm,
        "Lorg/json/JSONArray;",
        "getString",
        "(I)Ljava/lang/String;",
        &[arr, Value::Int(0)],
    )
    .expect("first");
    assert_eq!(vm.value_text(&first), "x");

    let put = call(
        &mut vm,
        "Lorg/json/JSONObject;",
        "put",
        "(Ljava/lang/String;Ljava/lang/String;)Lorg/json/JSONObject;",
        &[obj.clone(), jstr("name"), jstr("Ada")],
    );
    assert!(put.is_some());
    let text = call(
        &mut vm,
        "Lorg/json/JSONObject;",
        "toString",
        "()Ljava/lang/String;",
        &[obj],
    )
    .expect("text");
    let rendered = vm.value_text(&text);
    assert!(rendered.contains("\"name\":\"Ada\""), "{rendered}");
}
