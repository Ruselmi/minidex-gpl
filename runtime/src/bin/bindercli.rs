// SPDX-License-Identifier: GPL-3.0-or-later
//! `bindercli` — talk to real Android system services through the platform
//! commands that use Binder underneath: `service list`, `service call`,
//! `cmd package ...` and `getprop`. Needs an Android device/emulator (or an
//! override directory via `BINDERCLI_PLATFORM_BIN`); elsewhere the commands
//! are simply absent and bindercli reports a clear error.

use std::path::PathBuf;
use std::process::{Command, ExitCode};

const EXIT_OK: u8 = 0;
const EXIT_PLATFORM: u8 = 1;
const EXIT_USAGE: u8 = 2;
const EXIT_EMPTY: u8 = 3;

const USAGE: &str = "\
bindercli — query Android system services via /system/bin commands

usage:
  bindercli --service-list
  bindercli --package-path <pkg>
  bindercli --packages [filter]
  bindercli --prop <name>
  bindercli --binder-call <service> <code> [int...]
  bindercli --help
  bindercli --selftest

options:
  --service-list                list system services (/system/bin/service list)
  --package-path <pkg>          print APK paths for a package (/system/bin/cmd package path <pkg>)
  --packages [filter]           list packages, optionally filtered by substring
                                (/system/bin/cmd package list packages)
  --prop <name>                 read a system property (/system/bin/getprop <name>)
  --binder-call <svc> <code> [int...]
                                transact with a service (/system/bin/service call <svc> <code> [int...])
  --help, -h                    show this help
  --selftest                    run the built-in parser self test

commands are looked up in /system/bin; set BINDERCLI_PLATFORM_BIN to use another directory.
exit codes: 0 ok, 1 platform command missing or failed, 2 usage error, 3 no result
";

#[derive(Debug, PartialEq, Eq)]
struct ServiceEntry {
    code: i32,
    name: String,
    descriptor: String,
}

#[derive(Debug, PartialEq, Eq)]
enum Action {
    Help,
    SelfTest,
    ServiceList,
    PackagePath(String),
    Packages(Option<String>),
    Prop(String),
    BinderCall {
        service: String,
        code: i32,
        args: Vec<i32>,
    },
}

fn parse_service_line(line: &str) -> Option<ServiceEntry> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (code_text, rest) = trimmed.split_once(char::is_whitespace)?;
    let code: i32 = code_text.parse().ok()?;
    let (name, desc_text) = rest.trim().split_once(':')?;
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    let desc_text = desc_text.trim();
    let descriptor = if desc_text.is_empty() {
        String::new()
    } else if let Some(inner) = desc_text.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        inner.to_string()
    } else {
        return None;
    };
    Some(ServiceEntry {
        code,
        name: name.to_string(),
        descriptor,
    })
}

fn parse_package_path(stdout: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in stdout.lines() {
        let Some(path) = line.trim().strip_prefix("package:") else {
            continue;
        };
        let path = path.trim();
        if !path.is_empty() && !out.iter().any(|p| p == path) {
            out.push(path.to_string());
        }
    }
    out
}

fn parse_package_list(stdout: &str, filter: Option<&str>) -> Vec<String> {
    let needle = filter.map(|f| f.to_ascii_lowercase());
    let mut out: Vec<String> = Vec::new();
    for line in stdout.lines() {
        let Some(name) = line.trim().strip_prefix("package:") else {
            continue;
        };
        let name = name.trim();
        if name.is_empty() {
            continue;
        }
        if let Some(needle) = &needle {
            if !name.to_ascii_lowercase().contains(needle.as_str()) {
                continue;
            }
        }
        if !out.iter().any(|p| p == name) {
            out.push(name.to_string());
        }
    }
    out
}

fn parse_prop_value(stdout: &str) -> String {
    stdout.trim().to_string()
}

fn is_hex_word(tok: &str) -> bool {
    tok.len() == 8 && tok.chars().all(|c| c.is_ascii_hexdigit())
}

fn parse_call_words(stdout: &str) -> Vec<u32> {
    let mut words = Vec::new();
    let mut saw_rows = false;
    for line in stdout.lines() {
        let trimmed = line.trim();
        let Some((offset, rest)) = trimmed.split_once(':') else {
            continue;
        };
        let offset = offset.trim();
        let is_offset = offset
            .strip_prefix("0x")
            .or_else(|| offset.strip_prefix("0X"))
            .is_some_and(|h| !h.is_empty() && h.chars().all(|c| c.is_ascii_hexdigit()));
        if !is_offset {
            continue;
        }
        saw_rows = true;
        for tok in rest.split_whitespace() {
            if !is_hex_word(tok) {
                break;
            }
            if let Ok(v) = u32::from_str_radix(tok, 16) {
                words.push(v);
            }
        }
    }
    if !saw_rows {
        if let Some(pos) = stdout.find("Parcel(") {
            for tok in stdout[pos + "Parcel(".len()..].split_whitespace() {
                if !is_hex_word(tok) {
                    break;
                }
                if let Ok(v) = u32::from_str_radix(tok, 16) {
                    words.push(v);
                }
            }
        }
    }
    words
}

fn format_call_output(words: &[u32], raw: &str) -> Vec<String> {
    if words.is_empty() {
        return raw
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_string)
            .collect();
    }
    let mut lines = vec![format!("words={}", words.len())];
    for chunk in words.chunks(4) {
        let row: Vec<String> = chunk.iter().map(|w| format!("{w:08x}")).collect();
        lines.push(row.join(" "));
    }
    lines
}

fn parse_int_arg(text: &str) -> Option<i32> {
    if let Some(hex) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        u32::from_str_radix(hex, 16).ok().map(|v| v as i32)
    } else {
        text.parse::<i32>().ok()
    }
}

fn platform_bin_dir() -> PathBuf {
    match std::env::var_os("BINDERCLI_PLATFORM_BIN") {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => PathBuf::from("/system/bin"),
    }
}

fn run_platform(program: &str, args: &[String]) -> Result<String, String> {
    let path = platform_bin_dir().join(program);
    let output = Command::new(&path).args(args).output().map_err(|e| {
        format!(
            "cannot run {}: {e} (bindercli talks to Android system services; run it on a device or emulator)",
            path.display()
        )
    })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr.trim();
        let status = output.status;
        return Err(if detail.is_empty() {
            format!("{} failed with {status}", path.display())
        } else {
            format!("{} failed with {status}: {detail}", path.display())
        });
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn set_once(slot: &mut Option<Action>, action: Action) -> Result<(), String> {
    if slot.is_some() {
        return Err("only one command may be given".to_string());
    }
    *slot = Some(action);
    Ok(())
}

fn parse_args(args: &[String]) -> Result<Action, String> {
    if args.is_empty() {
        return Err("no command given".to_string());
    }
    let mut action: Option<Action> = None;
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "--help" | "-h" => return Ok(Action::Help),
            "--selftest" => {
                set_once(&mut action, Action::SelfTest)?;
                i += 1;
            }
            "--service-list" => {
                set_once(&mut action, Action::ServiceList)?;
                i += 1;
            }
            "--package-path" => {
                let value = args
                    .get(i + 1)
                    .filter(|v| !v.starts_with('-'))
                    .ok_or("--package-path requires a package name")?;
                set_once(&mut action, Action::PackagePath(value.clone()))?;
                i += 2;
            }
            "--packages" => {
                let filter = args.get(i + 1).filter(|v| !v.starts_with('-')).cloned();
                let step = if filter.is_some() { 2 } else { 1 };
                set_once(&mut action, Action::Packages(filter))?;
                i += step;
            }
            "--prop" => {
                let value = args
                    .get(i + 1)
                    .filter(|v| !v.starts_with('-'))
                    .ok_or("--prop requires a property name")?;
                set_once(&mut action, Action::Prop(value.clone()))?;
                i += 2;
            }
            "--binder-call" => {
                let service = args
                    .get(i + 1)
                    .filter(|v| !v.starts_with('-'))
                    .ok_or("--binder-call requires a service name and a transaction code")?;
                let code_text = args
                    .get(i + 2)
                    .ok_or("--binder-call requires a transaction code")?;
                let code = parse_int_arg(code_text)
                    .ok_or_else(|| format!("invalid transaction code '{code_text}'"))?;
                let mut ints = Vec::new();
                let mut j = i + 3;
                while j < args.len() && !args[j].starts_with("--") {
                    let value = args[j].as_str();
                    let parsed = parse_int_arg(value)
                        .ok_or_else(|| format!("invalid int argument '{value}'"))?;
                    ints.push(parsed);
                    j += 1;
                }
                set_once(
                    &mut action,
                    Action::BinderCall {
                        service: service.clone(),
                        code,
                        args: ints,
                    },
                )?;
                i = j;
            }
            other => return Err(format!("unknown argument '{other}'")),
        }
    }
    action.ok_or_else(|| "no command given".to_string())
}

fn expect(cond: bool, what: &str) -> Result<(), String> {
    if cond {
        Ok(())
    } else {
        Err(format!("selftest failed: {what}"))
    }
}

fn selftest() -> Result<(), String> {
    let entry = parse_service_line("12\tSurfaceFlinger: []").ok_or("service line should parse")?;
    expect(
        entry.code == 12 && entry.name == "SurfaceFlinger" && entry.descriptor.is_empty(),
        "plain service line",
    )?;
    let entry = parse_service_line("  0  SIP: [android.net.sip.ISipService]  ")
        .ok_or("indented service line should parse")?;
    expect(
        entry.code == 0 && entry.name == "SIP" && entry.descriptor == "android.net.sip.ISipService",
        "service descriptor",
    )?;
    expect(parse_service_line("Found 3 services:").is_none(), "header line")?;
    expect(parse_service_line("9 broken").is_none(), "service line without colon")?;
    expect(parse_service_line("").is_none(), "empty service line")?;

    let paths = parse_package_path(
        "package:/data/app/~~x==/com.example-abc==/base.apk\npackage:/data/app/~~x==/com.example-abc==/split_config.en.apk\n",
    );
    expect(
        paths.len() == 2 && paths[0].ends_with("base.apk") && paths[1].ends_with("en.apk"),
        "package paths",
    )?;
    expect(parse_package_path("Error: package not found").is_empty(), "bad package path")?;

    let listing = "package:com.android.settings\npackage:com.example.demo\npackage:com.android.phone\n";
    let all = parse_package_list(listing, None);
    expect(
        all.len() == 3 && all[0] == "com.android.settings" && all[2] == "com.android.phone",
        "package list unfiltered",
    )?;
    let filtered = parse_package_list(listing, Some("ANDROID"));
    expect(
        filtered == vec!["com.android.settings".to_string(), "com.android.phone".to_string()],
        "package list filter is case-insensitive",
    )?;
    expect(parse_package_list(listing, Some("nope")).is_empty(), "package filter no match")?;

    expect(parse_prop_value("13\n") == "13", "prop value trim")?;
    expect(parse_prop_value("") == "", "prop empty")?;
    expect(parse_prop_value("a b \r\n") == "a b", "prop crlf")?;

    let old = "Result: Parcel(00000000 00000002 '........')\n";
    expect(parse_call_words(old) == vec![0, 2], "single-line call words")?;
    let new = "Result: Parcel(\n  0x00000000: 00000000 00000001 00000002 00000003 '................'\n  0x00000010: 00000004 00000005 00000006 00000007 '................')\n";
    expect(
        parse_call_words(new) == vec![0, 1, 2, 3, 4, 5, 6, 7],
        "multi-row call words",
    )?;
    expect(parse_call_words("garbage").is_empty(), "call garbage")?;
    let formatted = format_call_output(&[0, 1, 2, 3, 4], "");
    expect(
        formatted == vec!["words=5".to_string(), "00000000 00000001 00000002 00000003".to_string(), "00000004".to_string()],
        "call formatting",
    )?;
    let raw = format_call_output(&[], "  Error: nope  \n");
    expect(raw == vec!["Error: nope".to_string()], "raw call fallback")?;

    expect(parse_int_arg("7") == Some(7), "decimal int")?;
    expect(parse_int_arg("-1") == Some(-1), "negative int")?;
    expect(parse_int_arg("0x10") == Some(16), "hex int")?;
    expect(parse_int_arg("0xffffffff") == Some(-1), "u32 hex int")?;
    expect(parse_int_arg("abc").is_none(), "bad int")?;

    Ok(())
}

fn run(action: Action) -> Result<u8, String> {
    match action {
        Action::Help => {
            print!("{USAGE}");
            Ok(EXIT_OK)
        }
        Action::SelfTest => {
            selftest()?;
            println!("ok");
            Ok(EXIT_OK)
        }
        Action::ServiceList => {
            let out = run_platform("service", &["list".to_string()])?;
            let mut count = 0usize;
            for line in out.lines() {
                if let Some(entry) = parse_service_line(line) {
                    println!("{}\t{}\t[{}]", entry.code, entry.name, entry.descriptor);
                    count += 1;
                }
            }
            if count == 0 {
                eprintln!("bindercli: no services reported");
                return Ok(EXIT_EMPTY);
            }
            Ok(EXIT_OK)
        }
        Action::PackagePath(pkg) => {
            let argv = vec!["package".to_string(), "path".to_string(), pkg.clone()];
            let out = run_platform("cmd", &argv)?;
            let paths = parse_package_path(&out);
            if paths.is_empty() {
                eprintln!("bindercli: no package path for '{pkg}'");
                return Ok(EXIT_EMPTY);
            }
            for path in paths {
                println!("{path}");
            }
            Ok(EXIT_OK)
        }
        Action::Packages(filter) => {
            let argv = vec![
                "package".to_string(),
                "list".to_string(),
                "packages".to_string(),
            ];
            let out = run_platform("cmd", &argv)?;
            let packages = parse_package_list(&out, filter.as_deref());
            if packages.is_empty() {
                match filter {
                    Some(f) => eprintln!("bindercli: no package matched '{f}'"),
                    None => eprintln!("bindercli: no packages reported"),
                }
                return Ok(EXIT_EMPTY);
            }
            for pkg in packages {
                println!("{pkg}");
            }
            Ok(EXIT_OK)
        }
        Action::Prop(name) => {
            let out = run_platform("getprop", &[name.clone()])?;
            let value = parse_prop_value(&out);
            if value.is_empty() {
                eprintln!("bindercli: property '{name}' is empty or unset");
                return Ok(EXIT_EMPTY);
            }
            println!("{value}");
            Ok(EXIT_OK)
        }
        Action::BinderCall {
            service,
            code,
            args,
        } => {
            let mut argv = vec!["call".to_string(), service.clone(), code.to_string()];
            argv.extend(args.iter().map(|v| v.to_string()));
            let out = run_platform("service", &argv)?;
            let words = parse_call_words(&out);
            let lines = format_call_output(&words, &out);
            if lines.is_empty() {
                eprintln!("bindercli: service call returned no output");
                return Ok(EXIT_EMPTY);
            }
            for line in lines {
                println!("{line}");
            }
            Ok(EXIT_OK)
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let action = match parse_args(&args) {
        Ok(a) => a,
        Err(msg) => {
            eprintln!("bindercli: {msg}");
            eprint!("{USAGE}");
            return ExitCode::from(EXIT_USAGE);
        }
    };
    match run(action) {
        Ok(code) => ExitCode::from(code),
        Err(msg) => {
            eprintln!("bindercli: {msg}");
            ExitCode::from(EXIT_PLATFORM)
        }
    }
}
