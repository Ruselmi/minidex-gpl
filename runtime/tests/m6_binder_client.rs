// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests for the real Android system-service client (`binder_client`).
//!
//! Parser helpers run anywhere. Command execution tests point
//! `MINIDEX_PLATFORM_BIN` at a nonexistent directory so the missing-binary
//! error is deterministic on hosts as well as on Android.
use minidex_runtime::binder_client::{
    error_line, format_call_output, parse_call_words, parse_package_list, parse_package_paths,
    parse_prop_value, parse_service_line, parse_service_list, AndroidServices, ServiceEntry,
    PLATFORM_BIN_ENV,
};

#[test]
fn parse_service_line_handles_descriptor_header_and_garbage() {
    let entry = parse_service_line("12\tisms: [com.android.internal.telephony.ISms]")
        .expect("valid service line");
    assert_eq!(
        entry,
        ServiceEntry {
            code: 12,
            name: "isms".to_string(),
            descriptor: Some("com.android.internal.telephony.ISms".to_string()),
        }
    );
    let bare = parse_service_line("3\tSurfaceFlinger").expect("service without descriptor");
    assert_eq!(bare.code, 3);
    assert_eq!(bare.name, "SurfaceFlinger");
    assert_eq!(bare.descriptor, None);
    let empty_desc = parse_service_line("7\tfoo: []").expect("empty descriptor");
    assert_eq!(empty_desc.descriptor, None);
    assert_eq!(parse_service_line("Found 200 services:"), None);
    assert_eq!(parse_service_line("not-a-code\tfoo: [x]"), None);
    assert_eq!(parse_service_line(""), None);
}

#[test]
fn parse_service_list_skips_headers_and_collects_names() {
    let output = "Found 3 services:\n\
                  0\tisms: [com.android.internal.telephony.ISms]\n\
                  1\tpackage: [android.content.pm.IPackageManager]\n\
                  2\tSurfaceFlinger\n";
    let entries = parse_service_list(output);
    let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, vec!["isms", "package", "SurfaceFlinger"]);
    assert_eq!(entries[0].code, 0);
    assert_eq!(
        entries[1].descriptor.as_deref(),
        Some("android.content.pm.IPackageManager")
    );
    assert!(parse_service_list("Found 0 services:\n").is_empty());
}

#[test]
fn parse_package_paths_strips_prefixes_and_dedupes() {
    let output = "package:/data/app/com.example/base.apk\n\
                  package:/data/app/com.example/split_config.arm64_v8a.apk\n\
                  package:/data/app/com.example/base.apk\n\
                  Warning: something\n";
    assert_eq!(
        parse_package_paths(output),
        vec![
            "/data/app/com.example/base.apk".to_string(),
            "/data/app/com.example/split_config.arm64_v8a.apk".to_string(),
        ]
    );
    assert!(parse_package_paths("").is_empty());
}

#[test]
fn parse_package_list_filters_case_insensitively() {
    let output = "package:com.android.settings\n\
                  package:com.example.m4\n\
                  package:com.example.Other\n\
                  package:com.android.settings\n\
                  Error: no packages\n";
    assert_eq!(
        parse_package_list(output, ""),
        vec![
            "com.android.settings".to_string(),
            "com.example.m4".to_string(),
            "com.example.Other".to_string(),
        ]
    );
    assert_eq!(
        parse_package_list(output, "EXAMPLE"),
        vec![
            "com.example.m4".to_string(),
            "com.example.Other".to_string(),
        ]
    );
    assert!(parse_package_list(output, "nomatch").is_empty());
}

#[test]
fn parse_prop_value_trims_whitespace() {
    assert_eq!(parse_prop_value("37\n"), "37");
    assert_eq!(parse_prop_value("  hello world  \r\n"), "hello world");
    assert_eq!(parse_prop_value(""), "");
    assert_eq!(parse_prop_value("\n"), "");
}

#[test]
fn parse_call_words_reads_parcel_and_dump_forms() {
    let parcel = "Result: Parcel(00000000 00000001 00000002 '........')\n";
    assert_eq!(parse_call_words(parcel), vec![0, 1, 2]);

    let dump = "0x00000000: 00000000 00000001 00000002 00000003 '................'\n\
                0x00000010: 00000004 00000005 '........'\n";
    assert_eq!(parse_call_words(dump), vec![0, 1, 2, 3, 4, 5]);

    assert!(parse_call_words("Error: no service\n").is_empty());
    assert!(parse_call_words("").is_empty());
}

#[test]
fn format_call_output_formats_words_and_surfaces_errors() {
    let formatted = format_call_output(
        "Result: Parcel(00000000 00000001 00000002 00000003 00000004 00000005 '........')\n",
    )
    .expect("formatted parcel");
    assert_eq!(
        formatted,
        "words=6\n00000000 00000001 00000002 00000003\n00000004 00000005"
    );

    let raw = format_call_output("something unexpected\n").expect("raw fallback");
    assert_eq!(raw, "something unexpected");

    let err = format_call_output("Error: service does not exist\n").unwrap_err();
    assert!(err.contains("Error: service does not exist"), "{err}");
    assert!(format_call_output("   \n").is_err());
}

#[test]
fn error_line_detects_platform_failures() {
    assert_eq!(
        error_line("Starting: Intent { cmp=com.example/.Main }\nError: Activity not started\n")
            .as_deref(),
        Some("Error: Activity not started")
    );
    assert_eq!(
        error_line("Error type 3\nError: Activity class does not exist.\n").as_deref(),
        Some("Error type 3")
    );
    assert_eq!(error_line("Starting: Intent { cmp=com.example/.Main }\n"), None);
}

#[test]
fn missing_platform_command_reports_clear_error_on_host() {
    let missing = std::env::temp_dir().join(format!(
        "minidex-m6-missing-platform-bin-{}",
        std::process::id()
    ));
    std::env::set_var(PLATFORM_BIN_ENV, &missing);
    let services = AndroidServices::new();
    let result = services.service_list();
    let call_result = services.binder_call("package", 1, &[0]);
    std::env::remove_var(PLATFORM_BIN_ENV);

    let err = result.expect_err("missing platform binary must fail");
    assert!(err.contains("cannot run"), "unexpected error: {err}");
    assert!(err.contains("service"), "unexpected error: {err}");
    assert!(
        err.contains("device or emulator"),
        "unexpected error: {err}"
    );
    assert!(err.contains(PLATFORM_BIN_ENV), "unexpected error: {err}");

    let call_err = call_result.expect_err("missing platform binary must fail");
    assert!(call_err.contains("cannot run"), "unexpected error: {call_err}");
}

#[test]
fn empty_arguments_are_rejected_before_spawning() {
    let services = AndroidServices::new();
    assert!(services.package_path("  ").is_err());
    assert!(services.start_activity("").is_err());
    assert!(services.getprop(" ").is_err());
    assert!(services.binder_call("", 1, &[]).is_err());
    assert_eq!(AndroidServices::new(), AndroidServices);
}
