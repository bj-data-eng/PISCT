//! Synchronous process edge for bounded, noninteractive command supervision.
//!
//! Call [`run_cli`] from a process entry point, not inside an existing Tokio
//! runtime. It owns the runtime and returns only after owned cleanup completes.
#![forbid(unsafe_code)]

mod cli;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod supervision;
#[cfg(windows)]
mod windows;

use std::{ffi::OsString, io::Write, process::ExitCode};

/// Command help, kept with the option and supervision owner.
pub const RUN_HELP: &str = cli::HELP;

/// Run the arguments after `pisct run`, preserving native argument bytes.
///
/// No asynchronous future, child handle, or process-group identity escapes.
/// Returns child/interruption status, 124 for timeout, 125 for supervision or
/// cleanup failure, and 2 for invalid invocation or help-output failure.
/// On Windows a child status wider than eight bits exits this entry-point
/// process after cleanup, because stable Rust cannot represent it in `ExitCode`.
pub fn run_cli(args: impl IntoIterator<Item = OsString>) -> ExitCode {
    match cli::parse(std::iter::once(OsString::from("run")).chain(args)) {
        Ok(cli::Invocation::Help) => match writeln!(std::io::stdout().lock(), "{}", cli::HELP) {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => {
                diagnostic(format_args!("cannot write output"));
                ExitCode::from(2)
            }
        },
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

#[cfg(windows)]
fn execute(invocation: cli::Run) -> ExitCode {
    use windows::Outcome;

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
    let (command, timeout, _grace) = invocation.into_parts();
    let result = runtime.block_on(windows::run(command, timeout));
    drop(runtime);
    match result {
        Ok(Outcome::Exited(code)) => match u8::try_from(code) {
            Ok(code) => ExitCode::from(code),
            // Stable ExitCode only exposes u8 construction. This process edge
            // preserves the DWORD bit pattern after all owned cleanup finished.
            Err(_) => std::process::exit(i32::from_ne_bytes(code.to_ne_bytes())),
        },
        Ok(Outcome::TimedOut) => {
            diagnostic(format_args!("command timed out; owned command job stopped"));
            ExitCode::from(124)
        }
        Ok(Outcome::Interrupted) => {
            diagnostic(format_args!("interrupted; owned command job stopped"));
            ExitCode::from(130)
        }
        Ok(Outcome::ParentGone) => {
            diagnostic(format_args!(
                "caller disappeared; owned command job stopped"
            ));
            ExitCode::from(125)
        }
        Err(error) => {
            diagnostic(format_args!("{error}"));
            ExitCode::from(125)
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
fn execute(_invocation: cli::Run) -> ExitCode {
    diagnostic(format_args!(
        "unsupported platform; no command was started (macOS/Linux/Windows only)"
    ));
    ExitCode::from(125)
}

fn diagnostic(message: std::fmt::Arguments<'_>) {
    let _ = writeln!(std::io::stderr().lock(), "pisct run: {message}");
}
