//! Synchronous process edge for bounded, noninteractive command supervision.
//!
//! Call [`run_cli`] from a process entry point, not inside an existing Tokio
//! runtime. It owns the runtime and returns only after owned cleanup completes.
#![forbid(unsafe_code)]

mod cli;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod supervision;

use std::{ffi::OsString, io::Write, process::ExitCode};

/// Command help, kept with the option and supervision owner.
pub const RUN_HELP: &str = cli::HELP;

/// Run the arguments after `pisct run`, preserving native argument bytes.
///
/// No asynchronous future, child handle, or process-group identity escapes.
/// Returns child/interruption status, 124 for timeout, 125 for supervision or
/// cleanup failure, and 2 for invalid invocation or help-output failure.
pub fn run_cli(args: impl IntoIterator<Item = OsString>) -> ExitCode {
    match cli::parse(std::iter::once(OsString::from("run")).chain(args)) {
        Ok(cli::Invocation::Help) => match writeln!(std::io::stdout().lock(), "{}", cli::HELP) {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => {
                diagnostic(format_args!("cannot write output"));
                ExitCode::from(2)
            }
        },
        Ok(cli::Invocation::Version) => {
            match writeln!(
                std::io::stdout().lock(),
                "pisct-process {}",
                env!("CARGO_PKG_VERSION")
            ) {
                Ok(()) => ExitCode::SUCCESS,
                Err(_) => ExitCode::from(2),
            }
        }
        Ok(cli::Invocation::Run(command)) => execute(*command),
        Err(error) => {
            diagnostic(format_args!("{error}\nUse --help for usage."));
            ExitCode::from(2)
        }
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn execute(invocation: cli::Run) -> ExitCode {
    use std::os::unix::process::ExitStatusExt;
    use supervision::Outcome;

    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            diagnostic(format_args!("cannot initialize supervision: {error}"));
            return ExitCode::from(125);
        }
    };
    let (command, timeout, grace) = invocation.into_parts();
    let result = runtime.block_on(supervision::run(command, timeout, grace));
    let code = match result {
        Ok(Outcome::Exited(status)) => status
            .code()
            .unwrap_or_else(|| 128 + status.signal().unwrap_or(0)),
        Ok(Outcome::TimedOut) => {
            diagnostic(format_args!(
                "command timed out; owned process group stopped"
            ));
            124
        }
        Ok(Outcome::Interrupted(signal)) => {
            diagnostic(format_args!("interrupted; owned process group stopped"));
            128 + signal
        }
        Ok(Outcome::ParentGone) => {
            diagnostic(format_args!(
                "caller disappeared; owned process group stopped"
            ));
            125
        }
        Err(error) => {
            diagnostic(format_args!("{error}"));
            125
        }
    };
    ExitCode::from(u8::try_from(code).unwrap_or(125))
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn execute(_invocation: cli::Run) -> ExitCode {
    diagnostic(format_args!(
        "unsupported platform; no command was started (macOS/Linux only)"
    ));
    ExitCode::from(125)
}

fn diagnostic(message: std::fmt::Arguments<'_>) {
    let _ = writeln!(std::io::stderr().lock(), "pisct run: {message}");
}
