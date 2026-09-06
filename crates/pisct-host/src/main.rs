use std::{env, error::Error, ffi::OsString, path::PathBuf, process::ExitCode};

use pisct_host::{StateResolutionContext, resolve_state_path, serve_stdio};

const USAGE: &str = "usage: pisct-host serve [--state <absolute-path>] | --help | --version";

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
        [flag] if flag == "--help" || flag == "-h" => Ok(Invocation::Help),
        [flag] if flag == "--version" || flag == "-V" => Ok(Invocation::Version),
        [command] if command == "serve" => Ok(Invocation::Serve(None)),
        [command, option, path] if command == "serve" && option == "--state" => {
            Ok(Invocation::Serve(Some(PathBuf::from(path))))
        }
        _ => Err(InvocationError),
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    match parse(env::args_os().skip(1)) {
        Ok(Invocation::Help) => {
            println!(
                "pisct-host serve [--state <absolute-path>]\n\nLocal stdio MCP host for PISCT coordination.\nState selection: --state, PISCT_STATE, XDG_DATA_HOME, then the platform user-data default."
            );
            ExitCode::SUCCESS
        }
        Ok(Invocation::Version) => {
            println!("pisct-host {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Ok(Invocation::Serve(explicit)) => match run(explicit).await {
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

async fn run(explicit: Option<PathBuf>) -> Result<(), Box<dyn Error + Send + Sync>> {
    let context = StateResolutionContext::from_current_process();
    let state = resolve_state_path(explicit.as_deref(), &context)?;
    let config = state.prepare_host_config()?;
    let _exit = serve_stdio(config).await?;
    Ok(())
}

fn report(error: &(dyn Error + 'static)) {
    eprintln!("pisct-host: {error}");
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
    fn parse_accepts_documented_invocations_only() {
        assert!(matches!(
            parse(["serve".into()]),
            Ok(Invocation::Serve(None))
        ));
        assert!(matches!(
            parse(["serve".into(), "--state".into(), "/tmp/state.db".into()]),
            Ok(Invocation::Serve(Some(_)))
        ));
        assert!(matches!(parse(["--help".into()]), Ok(Invocation::Help)));
        assert!(matches!(
            parse(["--version".into()]),
            Ok(Invocation::Version)
        ));
        for rejected in [
            vec![],
            vec!["--state", "/tmp/state.db"],
            vec!["serve", "--state"],
            vec!["serve", "--state", "/tmp/state.db", "extra"],
        ] {
            assert!(
                parse(rejected.into_iter().map(OsString::from)).is_err(),
                "unexpected accepted invocation"
            );
        }
    }
}
