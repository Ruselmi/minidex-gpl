// SPDX-License-Identifier: GPL-3.0-or-later
//! `binderping <addr> [service] [message]` — small client for the loopback
//! binderd transport; used by the Android emulator CI smoke test.

use minidex_runtime::ipc::IpcClient;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!("usage: binderping <addr> [service] [message]");
        return ExitCode::from(2);
    }
    let service = args.get(2).map(String::as_str).unwrap_or("echo");
    let message = args.get(3).map(String::as_str).unwrap_or("hello-binder");
    let mut client = match IpcClient::connect(&args[1]) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("connect failed: {e}");
            return ExitCode::from(1);
        }
    };
    match client.transact(service, 7, message.as_bytes()) {
        Ok(reply) => {
            println!("reply={}", String::from_utf8_lossy(&reply));
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("transact failed: {e}");
            ExitCode::from(1)
        }
    }
}
