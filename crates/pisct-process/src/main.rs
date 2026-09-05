#![forbid(unsafe_code)]

mod cli;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod supervision;

use std::process::ExitCode;

fn main() -> ExitCode {
    match cli::parse(std::env::args_os().skip(1)) {
        Ok(cli::Invocation::Help) => {
            println!("{}", cli::HELP);
            ExitCode::SUCCESS
        }
        Ok(cli::Invocation::Version) => {
            println!("pisct-process {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Ok(cli::Invocation::Run(command)) => execute(*command),
        Err(error) => {
            eprintln!("pisct-process: {error}\nUse --help for usage.");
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
            eprintln!("pisct-process: cannot initialize supervision: {error}");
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
            eprintln!("pisct-process: command timed out; owned process group stopped");
            124
        }
        Ok(Outcome::Interrupted(signal)) => {
            eprintln!("pisct-process: interrupted; owned process group stopped");
            128 + signal
        }
        Ok(Outcome::ParentGone) => {
            eprintln!("pisct-process: caller disappeared; owned process group stopped");
            125
        }
        Err(error) => {
            eprintln!("pisct-process: {error}");
            125
        }
    };
    ExitCode::from(u8::try_from(code).unwrap_or(125))
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn execute(_invocation: cli::Run) -> ExitCode {
    eprintln!("pisct-process: unsupported platform; no command was started (macOS/Linux only)");
    ExitCode::from(125)
}
