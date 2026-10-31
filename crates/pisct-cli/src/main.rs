#![forbid(unsafe_code)]

mod commit;
mod install;
mod ledger_cli;
mod loc;
mod markdown;
mod update;

use std::{io::Write, process::ExitCode};

const SELF_HELP: &str = "Usage:
  pisct self install [--hook]
  pisct self install (--archive PATH | --version VERSION) [--json]
  pisct self uninstall
  pisct self update [--version VERSION] [--check] [--json]
  pisct self package --help
  pisct self --help

Install the bundled pisct into the platform user bin directory, or remove its managed installation.
With --archive or --version, install the complete plugin and executable instead.
An archive requires its adjacent .sha256 file; --version downloads through gh.
Complete installation requires codex on PATH and no existing PISCT registration.
Retry an interrupted install with the same source. --json reports its result.
Update the complete installed plugin and executable with self update; use
self update --help for release selection, prerequisites, and recovery guidance.
The executable is published under a recoverable ownership record. An exact owned legacy dashboard companion
is retired after publication, with ownership retained for interruption recovery.
No symlinks or version history. Unowned legacy companions are left untouched.
Unix uses ~/.local/bin and ${XDG_STATE_HOME:-~/.local/state}/pisct.
Windows uses %LOCALAPPDATA%\\pisct\\bin and %LOCALAPPDATA%\\pisct\\state.
An unrelated or externally replaced executable is never adopted or overwritten.
PATH configuration is reported, never edited. Legacy hook mode is quiet when
healthy and unchanged. No startup hook is distributed.
Exit: 0 success (PATH warnings may need action); 1 installation/removal failure;
2 invalid invocation or help output failure. Executable installation: macOS/Linux/Windows.
Complete release installation and updates: Apple Silicon macOS and x64 Windows.";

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
        Some("package") => update::package_command(args),
        Some(operation @ ("install" | "uninstall")) => {
            let uninstall = operation == "uninstall";
            let args: Vec<_> = args.collect();
            if !uninstall
                && args.iter().any(|argument| {
                    argument == "--archive"
                        || argument == "--version"
                        || argument.to_str().is_some_and(|argument| {
                            argument.starts_with("--archive=") || argument.starts_with("--version=")
                        })
                })
            {
                #[cfg(any(unix, windows))]
                return update::fresh::execute(args.into_iter());
                #[cfg(not(any(unix, windows)))]
                return invalid_self();
            }
            let mut args = args.into_iter();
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
