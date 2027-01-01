// SPDX-License-Identifier: GPL-3.0-or-later
//! `binderd` — loopback cross-process IPC daemon for the M4 runtime.
//!
//! Binds 127.0.0.1 (port 0 by default, or `--port <n>`), prints `port=<n>` on
//! stdout, then serves framed Binder-like transactions until stdin reaches EOF
//! or receives a `stop` line. This is a clean-room loopback transport, not the
//! Android binder driver.

use minidex_runtime::ipc::IpcServer;
use std::io::{BufRead, Write};
use std::process::ExitCode;
use std::sync::Arc;
use std::thread;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let mut port: u16 = 0;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--port" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("binderd: --port requires a value");
                    return ExitCode::from(2);
                }
                match args[i].parse::<u16>() {
                    Ok(p) => port = p,
                    Err(_) => {
                        eprintln!("binderd: invalid port '{}'", args[i]);
                        return ExitCode::from(2);
                    }
                }
            }
            other => {
                eprintln!("binderd: unknown argument '{other}'");
                eprintln!("usage: binderd [--port <n>]");
                return ExitCode::from(2);
            }
        }
        i += 1;
    }

    let server = match IpcServer::bind(&format!("127.0.0.1:{port}")) {
        Ok(s) => Arc::new(s),
        Err(e) => {
            eprintln!("binderd: {e}");
            return ExitCode::from(1);
        }
    };
    let addr = server.local_addr();
    println!("port={}", addr.port());
    let _ = std::io::stdout().flush();

    {
        let stop = Arc::clone(&server);
        thread::spawn(move || {
            let stdin = std::io::stdin();
            let mut line = String::new();
            loop {
                line.clear();
                match stdin.lock().read_line(&mut line) {
                    Ok(0) => break,
                    Ok(_) => {
                        if line.trim() == "stop" {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
            stop.stop();
        });
    }

    match server.serve() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("binderd: {e}");
            ExitCode::from(1)
        }
    }
}
