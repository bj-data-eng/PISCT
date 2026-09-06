//! The CLI attaches to an existing authority and never starts a host.

use std::{error::Error, ffi::OsString, path::PathBuf, process::ExitCode};

use pisct_host::{StateResolutionContext, resolve_state_path};

const USAGE: &str = "usage: pisct-dashboard [--state <absolute-path>] | --help | --version";

enum Invocation {
    Help,
    Version,
    Serve(Option<PathBuf>),
}

#[derive(Debug)]
struct InvocationError;

impl std::fmt::Display for InvocationError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(USAGE)
    }
}

impl Error for InvocationError {}

fn parse(arguments: impl IntoIterator<Item = OsString>) -> Result<Invocation, InvocationError> {
    let arguments: Vec<_> = arguments.into_iter().collect();
    match arguments.as_slice() {
        [] => Ok(Invocation::Serve(None)),
        [flag] if flag == "--help" || flag == "-h" => Ok(Invocation::Help),
        [flag] if flag == "--version" || flag == "-V" => Ok(Invocation::Version),
        [flag, path] if flag == "--state" => Ok(Invocation::Serve(Some(PathBuf::from(path)))),
        _ => Err(InvocationError),
    }
}

fn main() -> ExitCode {
    match parse(std::env::args_os().skip(1)) {
        Ok(Invocation::Help) => {
            println!(
                "pisct-dashboard [--state <absolute-path>]\n\nRead-only native viewer for an already-running standalone PISCT host.\nState selection: --state, PISCT_STATE, XDG_DATA_HOME, then the platform user-data default.\nNever starts a host or creates its state directory. Closing this window leaves the host running."
            );
            ExitCode::SUCCESS
        }
        Ok(Invocation::Version) => {
            println!("pisct-dashboard {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Ok(Invocation::Serve(explicit)) => match run(explicit) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                report(error.as_ref());
                ExitCode::FAILURE
            }
        },
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(2)
        }
    }
}

fn run(explicit: Option<PathBuf>) -> Result<(), Box<dyn Error + Send + Sync>> {
    let context = StateResolutionContext::from_current_process();
    let state = resolve_state_path(explicit.as_deref(), &context)?;
    let config = pisct_dashboard::DashboardConfig::new(state.as_path())?;
    pisct_dashboard::run(config)?;
    Ok(())
}

fn report(error: &(dyn Error + 'static)) {
    eprintln!("pisct-dashboard: {error}");
    let mut source = error.source();
    while let Some(cause) = source {
        eprintln!("  caused by: {cause}");
        source = cause.source();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_accepts_no_argument_and_explicit_attach() {
        assert!(matches!(parse([]), Ok(Invocation::Serve(None))));
        assert!(matches!(
            parse([OsString::from("--state"), OsString::from("/tmp/a")]),
            Ok(Invocation::Serve(Some(_)))
        ));
        assert!(matches!(
            parse([OsString::from("--help")]),
            Ok(Invocation::Help)
        ));
        for input in [
            vec!["--state"],
            vec!["--state", "/tmp/a", "extra"],
            vec!["--start", "/tmp/a"],
        ] {
            assert!(parse(input.into_iter().map(OsString::from)).is_err());
        }
    }
}
