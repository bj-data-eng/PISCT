#![forbid(unsafe_code)]

mod commit;
mod install;
mod ledger_cli;
mod markdown;
mod update;

use std::{io::Write, process::ExitCode};

const SELF_HELP: &str = "Usage:
  pisct self install [--hook]
  pisct self uninstall
  pisct self update [--version VERSION] [--check] [--json]
  pisct self --help

Install the bundled pisct at ~/.local/bin, or remove its managed installation.
Update the complete installed plugin and executable with self update; use
self update --help for release selection, prerequisites, and recovery guidance.
The executable is atomically replaced. An exact owned legacy dashboard companion
is retired after publication, with ownership retained for interruption recovery.
No symlinks or version history. Unowned legacy companions are left untouched.
Ownership metadata and a stable lock live under ${XDG_STATE_HOME:-~/.local/state}/pisct.
An unrelated or externally replaced executable is never adopted or overwritten.
PATH configuration is reported, never edited. Hook mode is quiet when healthy
and unchanged. Disable/remove the plugin before uninstalling to avoid reinstall.
Exit: 0 success (PATH warnings may need action); 1 installation/removal failure;
2 invalid invocation or help output failure. macOS/Linux only.";

fn main() -> ExitCode {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    let mut args = arguments.iter().cloned();
    match args.next().as_deref().and_then(|value| value.to_str()) {
        Some("run") => pisct_process::run_cli(args),
        Some("commit") => commit::execute(args),
        Some("self") => self_command(args),
        Some("--private-dashboard") => ledger_cli::private_dashboard(args.collect()),
        Some("--help" | "--version") if arguments.len() != 1 => {
            let _ = writeln!(
                std::io::stderr().lock(),
                "pisct: invalid invocation; use --help"
            );
            ExitCode::from(2)
        }
        Some("--version") if args.next().is_none() => {
            output(concat!("pisct ", env!("CARGO_PKG_VERSION")))
        }
        _ => ledger_cli::execute(arguments),
    }
}

fn self_command(mut args: impl Iterator<Item = std::ffi::OsString>) -> ExitCode {
    match args.next().as_deref().and_then(|value| value.to_str()) {
        Some("--help") if args.next().is_none() => output(SELF_HELP),
        Some("update") => update::execute(args),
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
