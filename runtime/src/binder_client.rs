// SPDX-License-Identifier: GPL-3.0-or-later
//! Client for **real** Android system services, reached through the platform
//! binaries that themselves speak Binder (`service`, `cmd`, `am`, `getprop`).
//!
//! Unlike [`crate::ipc`] (a clean-room loopback transport shaped like a Binder
//! transaction), this module is meant to run on an Android device or emulator:
//! it invokes `/system/bin/service`, `/system/bin/cmd`, `/system/bin/am` and
//! `/system/bin/getprop` via [`std::process::Command`] and parses their stdout
//! into structured values. `service list` queries ServiceManager,
//! `service call <svc> <code> [int...]` issues a raw Binder transaction, and
//! `cmd package ...` goes through the `package` service. `getprop` reads the
//! property service.
//!
//! Set `MINIDEX_PLATFORM_BIN` to a directory to override `/system/bin` (used
//! by tests and by non-Android hosts that want to point at a mock directory).

use std::path::PathBuf;
use std::process::Command;

pub const PLATFORM_BIN_ENV: &str = "MINIDEX_PLATFORM_BIN";
const DEFAULT_PLATFORM_BIN: &str = "/system/bin";

/// One line of `service list`: the service's handle, name, and optional
/// interface descriptor (`0<TAB>isms: [com.android.internal.telephony.ISms]`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceEntry {
    pub code: i32,
    pub name: String,
    pub descriptor: Option<String>,
}

/// Entry point for real Android system-service calls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AndroidServices;

impl AndroidServices {
    pub fn new() -> Self {
        AndroidServices
    }

    /// Resolve the APK path(s) for `package` via `cmd package path`.
    /// Split APKs are returned newline-separated in device order.
    pub fn package_path(&self, package: &str) -> Result<String, String> {
        let package = package.trim();
        if package.is_empty() {
            return Err("package name is empty".to_string());
        }
        let out = run_platform(
            "cmd",
            &[
                "package".to_string(),
                "path".to_string(),
                package.to_string(),
            ],
        )?;
        if let Some(err) = error_line(&out) {
            return Err(err);
        }
        let paths = parse_package_paths(&out);
        if paths.is_empty() {
            return Err(format!("no APK path found for package {package}"));
        }
        Ok(paths.join("\n"))
    }

    /// List installed packages via `cmd package list packages`, keeping only
    /// names that contain `filter` (case-insensitive; empty filter keeps all).
    pub fn package_list(&self, filter: &str) -> Result<Vec<String>, String> {
        let out = run_platform(
            "cmd",
            &[
                "package".to_string(),
                "list".to_string(),
                "packages".to_string(),
            ],
        )?;
        if let Some(err) = error_line(&out) {
            return Err(err);
        }
        let names = parse_package_list(&out, filter);
        if names.is_empty() {
            return Err(if filter.trim().is_empty() {
                "package list is empty".to_string()
            } else {
                format!("no installed package matches filter `{}`", filter.trim())
            });
        }
        Ok(names)
    }

    /// Start an activity with `am start -n <component>` (e.g.
    /// `com.example/.MainActivity`). Returns the trimmed `am` output.
    pub fn start_activity(&self, component: &str) -> Result<String, String> {
        let component = component.trim();
        if component.is_empty() {
            return Err("activity component is empty".to_string());
        }
        let out = run_platform(
            "am",
            &[
                "start".to_string(),
                "-n".to_string(),
                component.to_string(),
            ],
        )?;
        if let Some(err) = error_line(&out) {
            return Err(err);
        }
        let trimmed = out.trim();
        if trimmed.is_empty() {
            return Err(format!("am start {component} produced no output"));
        }
        Ok(trimmed.to_string())
    }

    /// List service names registered with ServiceManager (`service list`).
    pub fn service_list(&self) -> Result<Vec<String>, String> {
        let out = run_platform("service", &["list".to_string()])?;
        if let Some(err) = error_line(&out) {
            return Err(err);
        }
        let entries = parse_service_list(&out);
        if entries.is_empty() {
            return Err("service list is empty (is ServiceManager reachable?)".to_string());
        }
        Ok(entries.into_iter().map(|e| e.name).collect())
    }

    /// Read a system property with `getprop <name>`. An empty value is
    /// reported as an error because it means the property is unset.
    pub fn getprop(&self, name: &str) -> Result<String, String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("property name is empty".to_string());
        }
        let out = run_platform("getprop", &[name.to_string()])?;
        let value = parse_prop_value(&out);
        if value.is_empty() {
            return Err(format!("property `{name}` is empty or unset"));
        }
        Ok(value)
    }

    /// Issue a raw Binder transaction via `service call <service> <code>
    /// [int args...]` and return the decoded reply words (`words=N` followed
    /// by up to four 8-digit hex words per line), or the trimmed raw output
    /// when the reply contains no parcel words.
    pub fn binder_call(&self, service: &str, code: i32, args: &[i32]) -> Result<String, String> {
        let service = service.trim();
        if service.is_empty() {
            return Err("service name is empty".to_string());
        }
        let mut argv = vec![
            "call".to_string(),
            service.to_string(),
            code.to_string(),
        ];
        argv.extend(args.iter().map(|a| a.to_string()));
        let out = run_platform("service", &argv)?;
        format_call_output(&out)
    }
}

/// Directory the platform binaries are looked up in.
pub fn platform_bin_dir() -> PathBuf {
    match std::env::var_os(PLATFORM_BIN_ENV) {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => PathBuf::from(DEFAULT_PLATFORM_BIN),
    }
}

fn run_platform(program: &str, args: &[String]) -> Result<String, String> {
    let path = platform_bin_dir().join(program);
    let output = Command::new(&path).args(args).output().map_err(|e| {
        format!(
            "cannot run {}: {e} (minidex binder_client talks to Android system services; run on a device or emulator, or set {PLATFORM_BIN_ENV})",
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

/// First platform-style failure line (`Error: ...` / `Error type ...`), if any.
pub fn error_line(output: &str) -> Option<String> {
    output
        .lines()
        .map(str::trim)
        .find(|line| {
            line.starts_with("Error:") || line.starts_with("Error type") || *line == "Error"
        })
        .map(str::to_string)
}

/// Parse one `service list` data line: `<code>\t<name>: [<descriptor>]`.
/// Header (`Found N services:`) and malformed lines yield `None`.
pub fn parse_service_line(line: &str) -> Option<ServiceEntry> {
    let trimmed = line.trim();
    let (code_str, rest) = trimmed.split_once('\t')?;
    let code: i32 = code_str.trim().parse().ok()?;
    let rest = rest.trim();
    if rest.is_empty() {
        return None;
    }
    let (name, descriptor) = match rest.split_once(": [") {
        Some((name, desc)) => {
            let desc = desc.strip_suffix(']').unwrap_or(desc).trim();
            let desc = if desc.is_empty() {
                None
            } else {
                Some(desc.to_string())
            };
            (name.trim(), desc)
        }
        None => (rest.strip_suffix(':').unwrap_or(rest).trim(), None),
    };
    if name.is_empty() {
        return None;
    }
    Some(ServiceEntry {
        code,
        name: name.to_string(),
        descriptor,
    })
}

/// Parse a full `service list` output into entries, skipping headers/bad lines.
pub fn parse_service_list(output: &str) -> Vec<ServiceEntry> {
    output.lines().filter_map(parse_service_line).collect()
}

/// Parse `cmd package path` output (`package:/path/to/base.apk` per line).
/// Returns the stripped, deduplicated paths in order.
pub fn parse_package_paths(output: &str) -> Vec<String> {
    let mut paths: Vec<String> = Vec::new();
    for line in output.lines() {
        let trimmed = line.trim();
        let path = trimmed
            .strip_prefix("package:")
            .map(str::trim)
            .unwrap_or(trimmed);
        if path.starts_with('/') && !paths.iter().any(|p| p == path) {
            paths.push(path.to_string());
        }
    }
    paths
}

/// Parse `cmd package list packages` output (`package:com.example` per line),
/// applying an optional case-insensitive substring filter and deduplicating.
pub fn parse_package_list(output: &str, filter: &str) -> Vec<String> {
    let needle = filter.trim().to_ascii_lowercase();
    let mut names: Vec<String> = Vec::new();
    for line in output.lines() {
        let trimmed = line.trim();
        let name = trimmed
            .strip_prefix("package:")
            .map(str::trim)
            .unwrap_or(trimmed);
        if name.is_empty()
            || name.contains('/')
            || name.chars().any(char::is_whitespace)
            || name.starts_with("Error")
        {
            continue;
        }
        if !needle.is_empty() && !name.to_ascii_lowercase().contains(&needle) {
            continue;
        }
        if !names.iter().any(|n| n == name) {
            names.push(name.to_string());
        }
    }
    names
}

/// Trim a `getprop` value (drops the trailing newline).
pub fn parse_prop_value(output: &str) -> String {
    output.trim().to_string()
}

/// Extract the reply words from `service call` output. Handles both the
/// single-line `Result: Parcel(00000000 00000000 '........')` form and the
/// multi-row `0x00000000: 00000000 ...` hex dump.
pub fn parse_call_words(output: &str) -> Vec<u32> {
    let mut words: Vec<u32> = Vec::new();
    for line in output.lines() {
        let trimmed = line.trim();
        if let Some(start) = trimmed.find("Parcel(") {
            let inner = &trimmed[start + "Parcel(".len()..];
            let inner = inner.split('\'').next().unwrap_or(inner);
            let inner = inner.trim_end_matches(')').trim();
            push_hex_words(inner, &mut words);
            continue;
        }
        if let Some((addr, rest)) = trimmed.split_once(':') {
            if addr.trim().starts_with("0x") {
                push_hex_words(rest, &mut words);
            }
        }
    }
    words
}

fn push_hex_words(text: &str, words: &mut Vec<u32>) {
    for tok in text.split_whitespace() {
        if tok.len() == 8 && tok.chars().all(|c| c.is_ascii_hexdigit()) {
            if let Ok(value) = u32::from_str_radix(tok, 16) {
                words.push(value);
            }
        }
    }
}

/// Turn raw `service call` output into `words=N` plus four 8-digit hex words
/// per line. Returns an error for `Error: ...` replies or empty output, and
/// falls back to the trimmed raw output when no parcel words are present.
pub fn format_call_output(output: &str) -> Result<String, String> {
    let trimmed = output.trim();
    if trimmed.is_empty() {
        return Err("service call produced no output".to_string());
    }
    if let Some(err) = error_line(trimmed) {
        return Err(err);
    }
    let words = parse_call_words(trimmed);
    if words.is_empty() {
        return Ok(trimmed.to_string());
    }
    let mut formatted = format!("words={}", words.len());
    for chunk in words.chunks(4) {
        formatted.push('\n');
        let row: Vec<String> = chunk.iter().map(|w| format!("{w:08x}")).collect();
        formatted.push_str(&row.join(" "));
    }
    Ok(formatted)
}
