#![forbid(unsafe_code)]

mod commit;

use std::{io::Write, process::ExitCode};

const HELP: &str = "PISCT: agent-operated local engineering tools

Usage:
  pisct run [OPTIONS] -- PROGRAM [ARGS...]
  pisct commit validate --file PATH
  pisct --help
  pisct --version

Use 'pisct run --help' or 'pisct commit --help' for focused guidance.
Commands do not grant permission to execute work or create commits.";

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    match args.next().as_deref().and_then(|value| value.to_str()) {
        Some("run") => pisct_process::run_cli(args),
        Some("commit") => commit::execute(args),
        Some("--help") if args.next().is_none() => output(HELP),
        Some("--version") if args.next().is_none() => {
            output(concat!("pisct ", env!("CARGO_PKG_VERSION")))
        }
        _ => {
            let _ = writeln!(
                std::io::stderr().lock(),
                "pisct: invalid invocation; use --help"
            );
            ExitCode::from(2)
        }
    }
}

fn output(text: &str) -> ExitCode {
    let mut stdout = std::io::stdout().lock();
    if writeln!(stdout, "{text}")
        .and_then(|()| stdout.flush())
        .is_ok()
    {
        ExitCode::SUCCESS
    } else {
        let _ = writeln!(std::io::stderr().lock(), "pisct: cannot write output");
        ExitCode::from(2)
    }
}
