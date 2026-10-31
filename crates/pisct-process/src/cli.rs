use std::{ffi::OsString, fmt, process::Command, time::Duration};

pub(crate) const HELP: &str = "pisct run: bounded cleanup of one noninteractive command group

Usage:
  pisct run [--timeout-seconds N] [--grace-seconds N] -- PROGRAM [ARGS...]
  pisct run --help

Timeout: 1..86400 seconds (default 900). TERM grace: 0..30 seconds (default 2).
Inherits current directory, environment, stdout and stderr; stdin is closed.
No implicit shell. Use an explicitly authorized shell for pipelines.
Supported: macOS/Linux process groups and Windows nested Job Objects.
Cleanup runs on normal exit, timeout, interruption, or caller disappearance.
Unix descendants must retain group membership; SIGKILL bypasses Unix cleanup.
Windows jobs stop immediately; TERM grace applies only on Unix. Windows console
interruptions return 130. Windows wrapper death closes its lifetime job.
Exit: child status; 124 timeout; 125 wrapper/cleanup failure; 2 invalid usage;
      Unix 128+signal for interruption. Wrapper diagnostics go to stderr.";

#[derive(Debug)]
pub(crate) enum Invocation {
    Help,
    Run(Box<Run>),
}

#[derive(Debug)]
pub(crate) struct Run {
    command: Command,
    timeout: Duration,
    grace: Duration,
}

impl Run {
    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    pub(crate) fn into_parts(self) -> (Command, Duration, Duration) {
        (self.command, self.timeout, self.grace)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct UsageError(&'static str);

impl fmt::Display for UsageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

pub(crate) fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Invocation, UsageError> {
    let mut args = args.into_iter();
    match args.next().as_deref().and_then(|value| value.to_str()) {
        Some("--help") if args.next().is_none() => return Ok(Invocation::Help),
        Some("run") => {}
        _ => return Err(UsageError("expected run or --help")),
    }
    let mut args = args.peekable();
    if args.peek().is_some_and(|arg| arg == "--help") {
        args.next();
        return if args.next().is_none() {
            Ok(Invocation::Help)
        } else {
            Err(UsageError("unexpected arguments after --help"))
        };
    }
    let mut timeout = None;
    let mut grace = None;
    loop {
        match args.next().as_deref().and_then(|value| value.to_str()) {
            Some("--") => break,
            Some("--timeout-seconds") if timeout.is_none() => {
                timeout = Some(seconds(args.next(), 1, 86_400)?);
            }
            Some("--grace-seconds") if grace.is_none() => {
                grace = Some(seconds(args.next(), 0, 30)?);
            }
            _ => {
                return Err(UsageError(
                    "unknown, repeated, or missing option; put -- before PROGRAM",
                ));
            }
        }
    }
    let program = args
        .next()
        .filter(|value| !value.is_empty())
        .ok_or(UsageError("PROGRAM must not be empty"))?;
    let mut command = Command::new(program);
    command.args(args);
    Ok(Invocation::Run(Box::new(Run {
        command,
        timeout: timeout.unwrap_or(Duration::from_secs(900)),
        grace: grace.unwrap_or(Duration::from_secs(2)),
    })))
}

fn seconds(value: Option<OsString>, minimum: u64, maximum: u64) -> Result<Duration, UsageError> {
    let invalid = UsageError("seconds must be canonical integers: timeout 1..86400, grace 0..30");
    let text = value
        .as_deref()
        .and_then(|value| value.to_str())
        .ok_or(invalid)?;
    if text.is_empty()
        || !text.bytes().all(|byte| byte.is_ascii_digit())
        || (text.len() > 1 && text.starts_with('0'))
    {
        return Err(UsageError(
            "seconds must be unsigned integers without leading zeroes",
        ));
    }
    let seconds = text
        .parse::<u64>()
        .ok()
        .filter(|seconds| (minimum..=maximum).contains(seconds))
        .ok_or(UsageError(
            "seconds outside permitted range: timeout 1..86400, grace 0..30",
        ))?;
    Ok(Duration::from_secs(seconds))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_strings(args: &[&str]) -> Result<Invocation, UsageError> {
        parse(args.iter().map(OsString::from))
    }

    #[test]
    fn a_command_has_bounded_defaults_and_preserves_arguments() {
        let Invocation::Run(run) =
            parse_strings(&["run", "--", "tool", "two words", "--flag"]).unwrap()
        else {
            panic!("expected command");
        };
        assert_eq!(run.timeout, Duration::from_secs(900));
        assert_eq!(run.grace, Duration::from_secs(2));
        assert_eq!(run.command.get_program(), "tool");
        assert_eq!(
            run.command.get_args().collect::<Vec<_>>(),
            ["two words", "--flag"]
        );
    }

    #[test]
    fn limits_accept_their_exact_boundaries() {
        for (timeout, grace) in [("1", "0"), ("86400", "30")] {
            let Invocation::Run(run) = parse_strings(&[
                "run",
                "--timeout-seconds",
                timeout,
                "--grace-seconds",
                grace,
                "--",
                "tool",
            ])
            .unwrap() else {
                panic!("expected command");
            };
            assert_eq!(run.timeout.as_secs(), timeout.parse::<u64>().unwrap());
            assert_eq!(run.grace.as_secs(), grace.parse::<u64>().unwrap());
        }
    }

    #[test]
    fn ambiguous_or_unbounded_invocations_are_rejected_before_spawn() {
        for args in [
            vec![],
            vec!["run"],
            vec!["run", "--"],
            vec!["run", "tool"],
            vec!["run", "--", ""],
            vec!["--help", "extra"],
            vec!["unknown"],
            vec!["run", "--timeout-seconds", "0", "--", "tool"],
            vec!["run", "--timeout-seconds", "86401", "--", "tool"],
            vec!["run", "--grace-seconds", "31", "--", "tool"],
            vec!["run", "--timeout-seconds", "1.5", "--", "tool"],
            vec!["run", "--timeout-seconds", "+2", "--", "tool"],
            vec!["run", "--timeout-seconds", "02", "--", "tool"],
            vec!["run", "--timeout-seconds", "-2", "--", "tool"],
            vec![
                "run",
                "--timeout-seconds",
                "1",
                "--timeout-seconds",
                "2",
                "--",
                "tool",
            ],
            vec![
                "run",
                "--grace-seconds",
                "0",
                "--grace-seconds",
                "0",
                "--",
                "tool",
            ],
            vec!["run", "--timeout-seconds"],
        ] {
            assert!(parse_strings(&args).is_err(), "accepted: {args:?}");
        }
    }

    #[test]
    fn help_does_not_construct_commands() {
        assert!(matches!(parse_strings(&["--help"]), Ok(Invocation::Help)));
        assert!(parse_strings(&["--version"]).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn command_arguments_preserve_non_utf8_bytes() {
        use std::os::unix::ffi::OsStringExt;
        let arg = OsString::from_vec(vec![0x66, 0x80]);
        let Invocation::Run(run) = parse([
            OsString::from("run"),
            OsString::from("--"),
            OsString::from("tool"),
            arg.clone(),
        ])
        .unwrap() else {
            panic!("expected command");
        };
        assert_eq!(run.command.get_args().next(), Some(arg.as_os_str()));
    }

    #[cfg(windows)]
    #[test]
    fn command_arguments_preserve_unpaired_windows_surrogates() {
        use std::os::windows::ffi::OsStringExt;
        let arg = OsString::from_wide(&[0x0066, 0xd800, 0x0020, 0x005c]);
        let Invocation::Run(run) = parse([
            OsString::from("run"),
            OsString::from("--"),
            OsString::from("tool"),
            arg.clone(),
        ])
        .unwrap() else {
            panic!("expected command");
        };
        assert_eq!(run.command.get_args().next(), Some(arg.as_os_str()));
    }
}
