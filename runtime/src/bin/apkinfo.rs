// SPDX-License-Identifier: GPL-3.0-or-later
//! `apkinfo <file.apk>` — print the manifest facts the runtime needs.

use minidex_runtime::apk::Apk;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!("usage: apkinfo <file.apk>");
        return ExitCode::from(2);
    }
    let apk = match Apk::load(std::path::Path::new(&args[1])) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(1);
        }
    };
    let m = &apk.manifest;
    println!("package: {}", m.package);
    if let Some(v) = m.version_code {
        println!("versionCode: {v}");
    }
    if let Some(v) = &m.version_name {
        println!("versionName: {v}");
    }
    println!(
        "sdk: min={} target={}",
        m.min_sdk.map(|v| v.to_string()).unwrap_or_default(),
        m.target_sdk.map(|v| v.to_string()).unwrap_or_default()
    );
    if let Some(v) = &m.application_label {
        println!("label: {v}");
    }
    if let Some(v) = &m.main_activity {
        println!("launchable: {v}");
    }
    println!("components: {}", m.components.len());
    for c in &m.components {
        println!("  {:?} {} exported={:?}", c.kind, c.name, c.exported);
    }
    println!("dex: {:?}", apk.dex_files);
    println!("resources.arsc: {}", apk.has_resources);
    ExitCode::SUCCESS
}
