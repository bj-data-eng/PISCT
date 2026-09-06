//! The CLI names an existing authority. No create/start command is exposed.

use std::{ffi::OsString, path::PathBuf, process::ExitCode};

enum Invocation {
    Help,
    Version,
    Serve(PathBuf),
}

fn parse(arguments: impl IntoIterator<Item = OsString>) -> Result<Invocation, &'static str> {
    let arguments: Vec<_> = arguments.into_iter().collect();
    match arguments.as_slice() {
        [flag] if flag == "--help" || flag == "-h" => Ok(Invocation::Help),
        [flag] if flag == "--version" || flag == "-V" => Ok(Invocation::Version),
        [flag, path] if flag == "--state" && PathBuf::from(path).is_absolute() => {
            Ok(Invocation::Serve(PathBuf::from(path)))
        }
        _ => Err("usage: pisct-dashboard --state <absolute-path> | --help | --version"),
    }
}

fn main() -> ExitCode {
    match parse(std::env::args_os().skip(1)) {
        Ok(Invocation::Help) => {
            println!(
                "pisct-dashboard --state <absolute-path>\n\nRead-only native viewer for an already-running standalone PISCT host.\nNever starts a host or opens its database. Closing this window leaves the host running."
            );
            ExitCode::SUCCESS
        }
        Ok(Invocation::Version) => {
            println!("pisct-dashboard {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Ok(Invocation::Serve(path)) => {
            match pisct_dashboard::DashboardConfig::new(path).and_then(pisct_dashboard::run) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("pisct-dashboard {:?}: {error}", error.kind());
                    ExitCode::FAILURE
                }
            }
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_explicit_absolute_authority_is_accepted() {
        for input in [
            vec![],
            vec!["--state", "relative"],
            vec!["--state", "/tmp/a", "extra"],
            vec!["--start", "/tmp/a"],
        ] {
            assert!(parse(input.into_iter().map(OsString::from)).is_err());
        }
        assert!(matches!(
            parse([OsString::from("--state"), OsString::from("/tmp/a")]),
            Ok(Invocation::Serve(_))
        ));
        assert!(matches!(
            parse([OsString::from("--help")]),
            Ok(Invocation::Help)
        ));
    }
}
