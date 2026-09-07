//! Native query-only viewer over registered workspace databases.

use pisct_host::dashboard_launch::{PROTOCOL_FRAME, PROTOCOL_REVISION, READY_FRAME};
use std::{
    error::Error,
    ffi::OsString,
    io::{self, Write},
    path::PathBuf,
    process::ExitCode,
};

const USAGE: &str = "usage: pisct-dashboard [--registry <absolute-path>] | --help | --version";

enum Invocation {
    Help,
    Version,
    LauncherProtocol,
    PrivateLaunch { registry: PathBuf },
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
        [flag] if flag == "--launcher-protocol" => Ok(Invocation::LauncherProtocol),
        [private, revision, registry_flag, path]
            if private == "--private-launch"
                && revision.to_str().and_then(|value| value.parse().ok())
                    == Some(PROTOCOL_REVISION)
                && registry_flag == "--registry" =>
        {
            Ok(Invocation::PrivateLaunch {
                registry: PathBuf::from(path),
            })
        }
        [flag, path] if flag == "--registry" => Ok(Invocation::Serve(Some(PathBuf::from(path)))),
        _ => Err(InvocationError),
    }
}

fn main() -> ExitCode {
    match parse(std::env::args_os().skip(1)) {
        Ok(Invocation::Help) => {
            println!(
                "pisct-dashboard [--registry <absolute-path>]\n\nRead-only native viewer for registered workspace databases.\nRegistry selection: --registry, PISCT_REGISTRY, XDG_DATA_HOME, then the platform user-data default.\nNo service or host is required. Closing the window drains owned snapshot reads."
            );
            ExitCode::SUCCESS
        }
        Ok(Invocation::Version) => {
            println!("pisct-dashboard {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Ok(Invocation::LauncherProtocol) => {
            match write_frame(io::stdout().lock(), PROTOCOL_FRAME) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    report(&error);
                    ExitCode::FAILURE
                }
            }
        }
        Ok(Invocation::PrivateLaunch { registry }) => match run_private(registry) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                report(error.as_ref());
                ExitCode::FAILURE
            }
        },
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

fn write_frame(mut target: impl Write, frame: &[u8]) -> io::Result<()> {
    target.write_all(frame)?;
    target.flush()
}

#[cfg(unix)]
fn run_private(registry: PathBuf) -> Result<(), Box<dyn Error + Send + Sync>> {
    use std::{fs::File, fs::OpenOptions};

    rustix::process::setsid()?;
    let config = pisct_dashboard::DashboardConfig::from_environment(Some(&registry))?;
    let acknowledgement = File::from(rustix::io::dup(rustix::stdio::stdout())?);
    let null = OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/null")?;
    rustix::stdio::dup2_stdin(&null)?;
    rustix::stdio::dup2_stdout(&null)?;
    rustix::stdio::dup2_stderr(&null)?;
    write_frame(acknowledgement, READY_FRAME)?;
    pisct_dashboard::run(config)?;
    Ok(())
}

#[cfg(not(unix))]
fn run_private(_: PathBuf) -> Result<(), Box<dyn Error + Send + Sync>> {
    Err("independent dashboard launch is unsupported on this platform".into())
}

fn run(explicit: Option<PathBuf>) -> Result<(), Box<dyn Error + Send + Sync>> {
    let config = pisct_dashboard::DashboardConfig::from_environment(explicit.as_deref())?;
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
    use std::io::Read;

    #[test]
    fn parse_accepts_no_argument_and_explicit_attach() {
        assert!(matches!(parse([]), Ok(Invocation::Serve(None))));
        assert!(matches!(
            parse([OsString::from("--registry"), OsString::from("/tmp/a")]),
            Ok(Invocation::Serve(Some(_)))
        ));
        assert!(matches!(
            parse([OsString::from("--help")]),
            Ok(Invocation::Help)
        ));
        for input in [
            vec!["--registry"],
            vec!["--registry", "/tmp/a", "extra"],
            vec!["--start", "/tmp/a"],
        ] {
            assert!(parse(input.into_iter().map(OsString::from)).is_err());
        }
    }

    #[test]
    fn parse_accepts_only_closed_launcher_invocations() {
        assert!(parse([OsString::from("--launcher-protocol")]).is_ok());
        assert!(
            parse([
                OsString::from("--private-launch"),
                OsString::from("1"),
                OsString::from("--registry"),
                OsString::from("/tmp/registry with spaces.db"),
            ])
            .is_ok()
        );
        for input in [
            vec!["--private-launch"],
            vec!["--private-launch", "1"],
            vec!["--private-launch", "2", "--registry", "/tmp/a"],
            vec!["--private-launch", "1", "--registry", "/tmp/a", "extra"],
        ] {
            assert!(parse(input.into_iter().map(OsString::from)).is_err());
        }
    }

    #[cfg(unix)]
    #[test]
    fn ready_frame_is_exact_and_its_writer_closes() {
        let (mut reader, writer) = std::os::unix::net::UnixStream::pair().unwrap();
        write_frame(writer, READY_FRAME).unwrap();
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, b"PISCT-DASHBOARD-READY 1\n");
    }
}
