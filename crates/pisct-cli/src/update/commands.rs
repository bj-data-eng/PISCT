//! Keep updater subprocesses bounded through the existing process owner.
use std::{
    ffi::{OsStr, OsString},
    fs::File,
    io::{Read, Seek},
    process::{Command, Output, Stdio},
};

pub(super) fn command(program: &OsStr, arguments: &[OsString]) -> Result<Output, String> {
    let mut stdout = tempfile::tempfile().map_err(|e| e.to_string())?;
    let mut stderr = tempfile::tempfile().map_err(|e| e.to_string())?;
    let status = Command::new(std::env::current_exe().map_err(|e| e.to_string())?)
        .args(["run", "--timeout-seconds", "120", "--"])
        .arg(program)
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(stdout.try_clone().map_err(|e| e.to_string())?)
        .stderr(stderr.try_clone().map_err(|e| e.to_string())?)
        .status()
        .map_err(|e| format!("cannot start {}: {e}", program.to_string_lossy()))?;
    let output = Output {
        status,
        stdout: bounded_output(&mut stdout)?,
        stderr: bounded_output(&mut stderr)?,
    };
    if !status.success() {
        let detail = String::from_utf8_lossy(&output.stderr)
            .chars()
            .take(2000)
            .collect::<String>();
        return Err(format!(
            "{} failed ({status}): {}",
            program.to_string_lossy(),
            detail.trim()
        ));
    }
    Ok(output)
}

fn bounded_output(file: &mut File) -> Result<Vec<u8>, String> {
    const LIMIT: u64 = 1024 * 1024;
    file.rewind().map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    file.take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > LIMIT {
        return Err("updater subprocess output exceeds 1 MiB".into());
    }
    Ok(bytes)
}
