use super::output::{Failure, Result};
use clap::Args;
use std::path::Path;

#[cfg(windows)]
mod windows;

#[cfg(target_os = "macos")]
use std::{io::Write, process::Stdio, time::Duration};
#[cfg(target_os = "macos")]
use tokio::io::AsyncReadExt;

#[cfg(any(target_os = "macos", windows))]
const READY_FRAME: &[u8] = b"PISCT-DASHBOARD-READY 1\n";
#[cfg(any(target_os = "macos", windows))]
const FRAME_LIMIT: u64 = 64;

#[derive(Debug, Args)]
#[command(
    after_help = "Example: pisct --registry /absolute/registry.db dashboard\nLaunches another instance of the same executable with the same registry selection. The command returns after the dashboard creates its independent session; this does not prove the window has rendered. Use --foreground for terminal-attached operation until the window closes. Related: workspace list."
)]
pub(super) struct Command {
    /// Run the dashboard attached to this terminal until its window closes.
    #[arg(long)]
    pub(super) foreground: bool,
}

pub(super) fn foreground(registry: Option<&Path>) -> Result<()> {
    #[cfg(any(target_os = "macos", windows))]
    {
        let config = pisct_dashboard::DashboardConfig::from_environment(registry)
            .map_err(|error| Failure::input(error.to_string()))?;
        pisct_dashboard::run(config).map_err(|error| Failure::operational(error.to_string()))
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = registry;
        Err(Failure::operational(
            "the native dashboard is supported only on macOS and Windows",
        ))
    }
}

// This closed child entry is reached on the process main thread before any CLI runtime.
pub(super) fn private_child(arguments: Vec<std::ffi::OsString>) -> std::process::ExitCode {
    #[cfg(windows)]
    {
        windows::private_child(arguments)
    }

    #[cfg(not(windows))]
    {
        let [flag, registry] = arguments.as_slice() else {
            return invalid_child();
        };
        if flag != "--registry" {
            return invalid_child();
        }
        match independent_child(Path::new(registry)) {
            Ok(()) => std::process::ExitCode::SUCCESS,
            Err(error) => super::report(error, false),
        }
    }
}

fn invalid_child() -> std::process::ExitCode {
    super::report(
        Failure::input("invalid private dashboard invocation"),
        false,
    )
}

#[cfg(target_os = "macos")]
fn independent_child(registry: &Path) -> Result<()> {
    use std::fs::{File, OpenOptions};
    let config = pisct_dashboard::DashboardConfig::new(registry)
        .map_err(|error| Failure::input(error.to_string()))?;
    let detach = || -> std::io::Result<()> {
        rustix::process::setsid()?;
        let acknowledgement = File::from(rustix::io::dup(rustix::stdio::stdout())?);
        let null = OpenOptions::new()
            .read(true)
            .write(true)
            .open("/dev/null")?;
        rustix::stdio::dup2_stdin(&null)?;
        rustix::stdio::dup2_stdout(&null)?;
        rustix::stdio::dup2_stderr(&null)?;
        write_ready(acknowledgement)
    };
    detach().map_err(|error| Failure::operational(format!("cannot detach dashboard: {error}")))?;
    pisct_dashboard::run(config).map_err(|error| Failure::operational(error.to_string()))
}

#[cfg(not(any(target_os = "macos", windows)))]
fn independent_child(_: &Path) -> Result<()> {
    Err(Failure::operational(
        "the native dashboard is supported only on macOS and Windows",
    ))
}

#[cfg(target_os = "macos")]
fn write_ready(mut acknowledgement: impl Write) -> std::io::Result<()> {
    acknowledgement.write_all(READY_FRAME)?;
    acknowledgement.flush()
}

#[cfg(any(target_os = "macos", windows))]
async fn terminate_before_ready(child: &mut tokio::process::Child) -> Result<()> {
    match child.kill().await {
        Ok(()) => Ok(()),
        Err(kill_error) => match child.wait().await {
            Ok(_) => Ok(()),
            Err(wait_error) => Err(Failure::operational(format!(
                "dashboard child cleanup failed before session readiness: kill: {kill_error}; wait: {wait_error}"
            ))),
        },
    }
}

#[cfg(target_os = "macos")]
async fn await_session_ready(child: &mut tokio::process::Child) -> Result<()> {
    let stdout = child.stdout.take().expect("dashboard acknowledgement pipe");
    let mut bytes = Vec::new();
    let result = tokio::time::timeout(Duration::from_secs(3), async {
        stdout.take(FRAME_LIMIT + 1).read_to_end(&mut bytes).await
    })
    .await;
    if matches!(result, Ok(Ok(_))) && bytes == READY_FRAME {
        return Ok(());
    }
    Err(Failure::operational(
        "dashboard launch failed before session readiness; retry after checking the installation",
    ))
}

#[cfg(target_os = "macos")]
fn cancellation() -> std::io::Result<impl std::future::Future<Output = std::io::Result<()>>> {
    use tokio::signal::unix::{SignalKind, signal};
    let mut interrupt = signal(SignalKind::interrupt())?;
    let mut terminate = signal(SignalKind::terminate())?;
    let mut hangup = signal(SignalKind::hangup())?;
    Ok(async move {
        tokio::select! {
            _ = interrupt.recv() => {},
            _ = terminate.recv() => {},
            _ = hangup.recv() => {},
        }
        Ok(())
    })
}

#[cfg(target_os = "macos")]
async fn launch(
    command: &mut tokio::process::Command,
    cancelled: impl std::future::Future<Output = std::io::Result<()>>,
) -> Result<()> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| {
            Failure::operational(format!(
                "cannot launch dashboard before session readiness: {error}"
            ))
        })?;
    let result = tokio::select! {
        result = await_session_ready(&mut child) => result,
        signal = cancelled => Err(Failure::operational(match signal {
            Ok(()) => "dashboard launch interrupted before session readiness".to_owned(),
            Err(error) => format!("cannot monitor dashboard launch cancellation: {error}"),
        })),
    };
    if result.is_err() {
        terminate_before_ready(&mut child).await?;
    }
    result
}

pub(super) async fn execute(registry: Option<&Path>) -> Result<super::output::Response> {
    #[cfg(windows)]
    {
        windows::execute(registry).await
    }

    #[cfg(target_os = "macos")]
    {
        let application = pisct_host::Application::from_environment(registry)?;
        let target =
            std::env::current_exe().map_err(|error| Failure::operational(error.to_string()))?;
        let mut command = tokio::process::Command::new(target);
        command
            .arg("--private-dashboard")
            .arg("--registry")
            .arg(application.registry().path());
        // Install handlers before spawning so cancellation cannot strand a child
        // in the interval before the receive future is first polled.
        let cancelled = cancellation().map_err(|error| {
            Failure::operational(format!(
                "cannot monitor dashboard launch cancellation: {error}"
            ))
        })?;
        launch(&mut command, cancelled).await?;
        Ok(super::output::Response::Message {
            message: "Dashboard launched.".to_owned(),
        })
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = registry;
        Err(Failure::operational(
            "the native dashboard is supported only on macOS and Windows",
        ))
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests;
