#![forbid(unsafe_code)]

use std::{io::Write, process::ExitCode};

// Transitional binary retained until the shared CLI packaging is ready.
fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    match args.next().as_deref().and_then(|s| s.to_str()) {
        Some("run") => pisct_process::run_cli(args),
        Some("--help") if args.next().is_none() => {
            if writeln!(std::io::stdout().lock(), "{}", pisct_process::RUN_HELP).is_ok() {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(2)
            }
        }
        Some("--version") if args.next().is_none() => {
            if writeln!(
                std::io::stdout().lock(),
                "pisct-process {}",
                env!("CARGO_PKG_VERSION")
            )
            .is_ok()
            {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(2)
            }
        }
        _ => {
            let _ = writeln!(
                std::io::stderr().lock(),
                "pisct-process: invalid invocation; use --help"
            );
            ExitCode::from(2)
        }
    }
}
