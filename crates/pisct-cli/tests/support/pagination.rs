use std::process::Command;

/// Execute the printed continuation in the platform's documented shell.
/// Only replace command discovery; all printed arguments go through the shell.
pub fn command(printed: &str) -> Command {
    let arguments = printed.strip_prefix("pisct ").expect("PISCT continuation");
    #[cfg(windows)]
    {
        let mut command = Command::new("pwsh");
        command
            .args(["-NoProfile", "-NonInteractive", "-Command"])
            .arg(format!(
                "$ErrorActionPreference = 'Stop'; $PSNativeCommandArgumentPassing = $env:PISCT_PAGINATION_ARGUMENT_PASSING; & $env:PISCT_PAGINATION_EXECUTABLE {arguments}; exit $LASTEXITCODE"
            ))
            .env("PISCT_PAGINATION_ARGUMENT_PASSING", "Standard")
            .env("PISCT_PAGINATION_EXECUTABLE", env!("CARGO_BIN_EXE_pisct"));
        command
    }
    #[cfg(not(windows))]
    {
        let mut command = Command::new("/bin/sh");
        command
            .arg("-c")
            .arg(format!("exec \"$1\" {arguments}"))
            .arg("pagination-test")
            .arg(env!("CARGO_BIN_EXE_pisct"));
        command
    }
}
