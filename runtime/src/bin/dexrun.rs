// SPDX-License-Identifier: GPL-3.0-or-later
//! `dexrun <file.dex> [more.dex...] <MainClass>` — run a DEX class's main() on the M1 VM.

use minidex_runtime::dex::Dex;
use minidex_runtime::vm::Vm;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("usage: dexrun <file.dex> [more.dex...] <MainClass>");
        return ExitCode::from(2);
    }
    let main_class = &args[args.len() - 1];
    let mut all = Vec::new();
    for path in &args[1..args.len() - 1] {
        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(e) => {
                eprintln!("cannot read {path}: {e}");
                return ExitCode::from(1);
            }
        };
        match Dex::parse_container(&bytes) {
            Ok(d) => all.extend(d),
            Err(e) => {
                eprintln!("bad dex {path}: {e}");
                return ExitCode::from(1);
            }
        }
    }
    let mut out = std::io::stdout();
    let mut vm = Vm::new(all, &mut out);
    match vm.run_main(main_class) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(1)
        }
    }
}
