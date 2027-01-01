// SPDX-License-Identifier: GPL-3.0-or-later
//! `jnirun <lib.so> <symbol> [a b]`: load a host shared object with `dlopen`,
//! invoke an env-free JNI entry point (`jint fn(JNIEnv*, jobject, jint, jint)`
//! with null env/jobject) or `JNI_OnLoad`, and print the result.
//!
//! Example: `jnirun libjnifn.so Java_com_example_m5_Probe_add 2 3` prints
//! `Java_com_example_m5_Probe_add=5`.

use minidex_runtime::jni::HostLibrary;
use std::process::ExitCode;

fn parse_int(s: &str) -> Result<i32, String> {
    let t = s.trim();
    if let Some(hex) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        i32::from_str_radix(hex, 16).map_err(|_| format!("invalid integer: {s}"))
    } else {
        t.parse::<i32>().map_err(|_| format!("invalid integer: {s}"))
    }
}

fn run(args: &[String]) -> Result<i32, String> {
    if args.len() < 2 || args.len() > 4 {
        return Err("usage: jnirun <lib.so> <symbol> [a b]".to_string());
    }
    let path = &args[0];
    let symbol = &args[1];
    let a = match args.get(2) {
        Some(v) => parse_int(v)?,
        None => 0,
    };
    let b = match args.get(3) {
        Some(v) => parse_int(v)?,
        None => 0,
    };
    let lib = HostLibrary::load(path)?;
    if symbol == "JNI_OnLoad" {
        lib.call_onload()
    } else {
        lib.call_jni_int_i_ii(symbol, a, b)
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(value) => {
            let symbol = args.get(1).map(String::as_str).unwrap_or("");
            println!("{symbol}={value}");
            if symbol == "JNI_OnLoad" {
                println!("JNI_OnLoad_hex=0x{:08x}", value as u32);
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("jnirun: {e}");
            ExitCode::from(if e.starts_with("usage:") { 2 } else { 1 })
        }
    }
}
