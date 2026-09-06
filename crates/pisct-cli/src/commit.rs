//! File and terminal adapter; syntax authority remains in pisct-commit.

use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use pisct_commit::{
    CommitMessageValidationResult, MAX_COMMIT_MESSAGE_BYTES, validate_commit_message_bytes,
};

const HELP: &str = "Usage: pisct commit validate --file PATH
       pisct commit --help
       pisct commit --version

Validate a UTF-8 commit message in a regular file. Input is never rewritten.
The complete message is limited to 65536 bytes; at most 65537 bytes are read.
Output: valid, or invalid followed by code, source line (or -), and message.
Exit status: 0 valid/help/version; 1 invalid syntax; 2 invocation or I/O failure.
No stdin input is required.";

enum Invocation {
    Help,
    Version,
    Validate(PathBuf),
}

enum Failure {
    Invocation,
    Read,
    NotRegular,
    Encoding,
    Output,
}

impl Failure {
    const fn message(&self) -> &'static str {
        match self {
            Self::Invocation => "invalid invocation; use --help for usage",
            Self::Read => "cannot read input file",
            Self::NotRegular => "input must be a regular file",
            Self::Encoding => "input file must contain valid UTF-8",
            Self::Output => "cannot write output",
        }
    }
}

pub(crate) fn execute(args: impl Iterator<Item = OsString>) -> ExitCode {
    match run(args, &mut io::stdout().lock()) {
        Ok(code) => ExitCode::from(code),
        Err(failure) => {
            // Error reporting must never panic on a closed output stream either.
            let _ = writeln!(io::stderr().lock(), "pisct commit: {}", failure.message());
            ExitCode::from(2)
        }
    }
}

fn run(args: impl Iterator<Item = OsString>, stdout: &mut impl Write) -> Result<u8, Failure> {
    let code = match parse(args)? {
        Invocation::Help => {
            writeln!(stdout, "{HELP}").map_err(|_| Failure::Output)?;
            0
        }
        Invocation::Version => {
            writeln!(stdout, "pisct {}", env!("CARGO_PKG_VERSION")).map_err(|_| Failure::Output)?;
            0
        }
        Invocation::Validate(path) => {
            let bytes = read_message(&path)?;
            let result = validate_commit_message_bytes(&bytes).map_err(|_| Failure::Encoding)?;
            write_report(stdout, &result).map_err(|_| Failure::Output)?;
            u8::from(!result.is_valid())
        }
    };
    stdout.flush().map_err(|_| Failure::Output)?;
    Ok(code)
}

fn parse(mut args: impl Iterator<Item = OsString>) -> Result<Invocation, Failure> {
    let first = args.next().ok_or(Failure::Invocation)?;
    let invocation = if first == "--help" {
        Invocation::Help
    } else if first == "--version" {
        Invocation::Version
    } else if first == "validate" {
        let option = args.next();
        if option.as_deref() == Some(std::ffi::OsStr::new("--help")) && args.next().is_none() {
            return Ok(Invocation::Help);
        }
        if option.as_deref() != Some(std::ffi::OsStr::new("--file")) {
            return Err(Failure::Invocation);
        }
        let path = args
            .next()
            .filter(|path| !path.is_empty())
            .ok_or(Failure::Invocation)?;
        Invocation::Validate(PathBuf::from(path))
    } else {
        return Err(Failure::Invocation);
    };
    if args.next().is_some() {
        return Err(Failure::Invocation);
    }
    Ok(invocation)
}

fn read_message(path: &Path) -> Result<Vec<u8>, Failure> {
    // Check before opening so existing FIFOs and devices are rejected without
    // blocking on open. Recheck the opened handle before reading its bytes.
    if !std::fs::metadata(path)
        .map_err(|_| Failure::Read)?
        .is_file()
    {
        return Err(Failure::NotRegular);
    }
    let file = File::open(path).map_err(|_| Failure::Read)?;
    if !file.metadata().map_err(|_| Failure::Read)?.is_file() {
        return Err(Failure::NotRegular);
    }
    let mut bytes = Vec::with_capacity(MAX_COMMIT_MESSAGE_BYTES + 1);
    file.take((MAX_COMMIT_MESSAGE_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| Failure::Read)?;
    Ok(bytes)
}

fn write_report(stdout: &mut impl Write, result: &CommitMessageValidationResult) -> io::Result<()> {
    if result.is_valid() {
        return writeln!(stdout, "valid");
    }
    writeln!(stdout, "invalid")?;
    for error in result.errors() {
        write!(stdout, "{} ", error.code().as_str())?;
        match error.line() {
            Some(line) => write!(stdout, "{line}")?,
            None => write!(stdout, "-")?,
        }
        writeln!(stdout, " {:?}", error.message())?;
    }
    Ok(())
}
