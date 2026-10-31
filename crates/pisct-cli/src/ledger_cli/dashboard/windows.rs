//! Windows startup owns a detached child and a private acknowledgement file.
//! The child has no terminal handles; the file is closed before publication.

use super::{FRAME_LIMIT, READY_FRAME, terminate_before_ready};
use crate::ledger_cli::output::{Failure, Response, Result};
use std::{
    ffi::OsString,
    io::{Read, Write},
    path::Path,
    process::{ExitCode, Stdio},
    time::Duration,
};

pub(super) fn private_child(arguments: Vec<OsString>) -> ExitCode {
    let [registry_flag, registry, ready_flag, ready] = arguments.as_slice() else {
        return super::invalid_child();
    };
    if registry_flag != "--registry" || ready_flag != "--ready-file" {
        return super::invalid_child();
    }
    let result = independent_child(Path::new(registry), Path::new(ready));
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => crate::ledger_cli::report(error, false),
    }
}

fn independent_child(registry: &Path, ready: &Path) -> Result<()> {
    let config = pisct_dashboard::DashboardConfig::new(registry)
        .map_err(|error| Failure::input(error.to_string()))?;
    if !ready.is_absolute() {
        return Err(Failure::input("dashboard readiness path must be absolute"));
    }
    publish_windows_ready(ready).map_err(|error| {
        Failure::operational(format!(
            "cannot acknowledge detached dashboard startup: {error}"
        ))
    })?;
    // The private entry runs on the process main thread before any CLI runtime.
    pisct_dashboard::run(config).map_err(|error| Failure::operational(error.to_string()))
}

fn publish_windows_ready(path: &Path) -> std::io::Result<()> {
    let parent = path.parent().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "readiness path has no parent",
        )
    })?;
    let mut pending = tempfile::NamedTempFile::new_in(parent)?;
    pending.write_all(READY_FRAME)?;
    pending.flush()?;
    // A completed frame becomes visible in one filesystem transition. Never
    // overwrite another file, and close our handle before the parent cleans up.
    pending
        .into_temp_path()
        .persist_noclobber(path)
        .map_err(|error| error.error)
}

fn cancellation() -> std::io::Result<impl std::future::Future<Output = std::io::Result<()>>> {
    use tokio::signal::windows::{ctrl_break, ctrl_c, ctrl_close, ctrl_logoff, ctrl_shutdown};
    let mut interrupt = ctrl_c()?;
    let mut terminate = ctrl_break()?;
    let mut close = ctrl_close()?;
    let mut logoff = ctrl_logoff()?;
    let mut shutdown = ctrl_shutdown()?;
    Ok(async move {
        tokio::select! {
            _ = interrupt.recv() => {},
            _ = terminate.recv() => {},
            _ = close.recv() => {},
            _ = logoff.recv() => {},
            _ = shutdown.recv() => {},
        }
        Ok(())
    })
}

async fn await_windows_ready(child: &mut tokio::process::Child, ready: &Path) -> Result<()> {
    let result = tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            match std::fs::File::open(ready) {
                Ok(file) => {
                    let mut bytes = Vec::new();
                    file.take(FRAME_LIMIT + 1).read_to_end(&mut bytes)?;
                    return Ok(bytes == READY_FRAME);
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
            if child.try_wait()?.is_some() {
                return Ok(false);
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await;
    if matches!(result, Ok(Ok(true))) {
        return Ok(());
    }
    Err(Failure::operational(
        "dashboard launch failed before session readiness; retry after checking the installation",
    ))
}

async fn launch_windows(
    command: &mut tokio::process::Command,
    ready: &Path,
    cancelled: impl std::future::Future<Output = std::io::Result<()>>,
) -> Result<tokio::process::Child> {
    // DETACHED_PROCESS prevents inheriting or allocating a console. Combining
    // CREATE_NO_WINDOW would have no effect. Host job-object restrictions still
    // apply: this does not request permission to break away from a managed job.
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    let mut child = command
        .creation_flags(DETACHED_PROCESS)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| {
            Failure::operational(format!(
                "cannot launch dashboard before session readiness: {error}"
            ))
        })?;
    let result = tokio::select! {
        result = await_windows_ready(&mut child, ready) => result,
        signal = cancelled => Err(Failure::operational(match signal {
            Ok(()) => "dashboard launch interrupted before session readiness".to_owned(),
            Err(error) => format!("cannot monitor dashboard launch cancellation: {error}"),
        })),
    };
    if let Err(error) = result {
        tokio::time::timeout(Duration::from_secs(3), terminate_before_ready(&mut child))
            .await
            .map_err(|_| {
                Failure::operational("dashboard child cleanup timed out before session readiness")
            })??;
        return Err(error);
    }
    Ok(child)
}

pub(super) async fn execute(registry: Option<&Path>) -> Result<Response> {
    let application = pisct_host::Application::from_environment(registry)?;
    let target =
        std::env::current_exe().map_err(|error| Failure::operational(error.to_string()))?;
    // Register before spawn so early cancellation cannot strand a child.
    let cancelled = cancellation().map_err(|error| {
        Failure::operational(format!(
            "cannot monitor dashboard launch cancellation: {error}"
        ))
    })?;
    let readiness = tempfile::tempdir().map_err(|error| {
        Failure::operational(format!("cannot prepare dashboard readiness: {error}"))
    })?;
    let path = readiness.path().join("ready");
    let mut command = tokio::process::Command::new(target);
    command
        .arg("--private-dashboard")
        .arg("--registry")
        .arg(application.registry().path())
        .arg("--ready-file")
        .arg(&path);
    let result = launch_windows(&mut command, &path, cancelled).await;
    let cleanup = readiness.close().map_err(|error| {
        Failure::operational(format!(
            "cannot remove dashboard readiness directory: {error}"
        ))
    });
    let mut child = match result {
        Ok(child) => child,
        Err(error) => {
            cleanup?;
            return Err(error);
        }
    };
    if let Err(error) = cleanup {
        tokio::time::timeout(Duration::from_secs(3), terminate_before_ready(&mut child))
            .await
            .map_err(|_| {
                Failure::operational(
                    "dashboard child cleanup timed out after readiness directory failure",
                )
            })??;
        return Err(error);
    }
    // Successful session readiness transfers the process lifetime to its window.
    drop(child);
    Ok(Response::Message {
        message: "Dashboard launched.".to_owned(),
    })
}

#[cfg(test)]
#[path = "windows_tests.rs"]
mod tests;
