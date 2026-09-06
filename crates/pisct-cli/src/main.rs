#![forbid(unsafe_code)]

mod commit;
mod install;

use std::{io::Write, process::ExitCode};

const HELP: &str = "PISCT: agent-operated local engineering tools

Usage:
  pisct run [OPTIONS] -- PROGRAM [ARGS...]
  pisct commit validate --file PATH
  pisct self install
  pisct self uninstall
  pisct --help
  pisct --version

Use 'pisct run --help', 'pisct commit --help', or 'pisct self --help'.
Commands do not grant permission to execute work or create commits.";

const SELF_HELP: &str = "Usage:
  pisct self install [--hook]
  pisct self uninstall
  pisct self --help

Install this executable directly at ~/.local/bin/pisct, or remove its managed
installation. Updates atomically replace the file; no symlinks or version history.
Ownership metadata and a stable lock live under ${XDG_STATE_HOME:-~/.local/state}/pisct.
An unrelated or externally replaced executable is never adopted or overwritten.
PATH configuration is reported, never edited. Hook mode is quiet when healthy
and unchanged. Disable/remove the plugin before uninstalling to avoid reinstall.
Exit: 0 success (PATH warnings may need action); 1 installation/removal failure;
2 invalid invocation or help output failure. macOS/Linux only.";

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    match args.next().as_deref().and_then(|value| value.to_str()) {
        Some("run") => pisct_process::run_cli(args),
        Some("commit") => commit::execute(args),
        Some("self") => self_command(args),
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

fn self_command(mut args: impl Iterator<Item = std::ffi::OsString>) -> ExitCode {
    match args.next().as_deref().and_then(|value| value.to_str()) {
        Some("--help") if args.next().is_none() => output(SELF_HELP),
        Some(operation @ ("install" | "uninstall")) => {
            let uninstall = operation == "uninstall";
            match args.next().as_deref() {
                None => install::execute(uninstall, false),
                Some(value) if value == "--help" && args.next().is_none() => output(SELF_HELP),
                Some(value) if value == "--hook" && !uninstall && args.next().is_none() => {
                    install::execute(false, true)
                }
                _ => invalid_self(),
            }
        }
        _ => invalid_self(),
    }
}

fn invalid_self() -> ExitCode {
    let _ = writeln!(
        std::io::stderr().lock(),
        "pisct self: invalid invocation; use --help"
    );
    ExitCode::from(2)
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
