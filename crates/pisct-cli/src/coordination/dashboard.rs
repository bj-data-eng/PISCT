use super::output::{Failure, Response, Result};
use clap::Args;
use pisct_host::dashboard_launch::{FRAME_LIMIT, PROTOCOL_FRAME, PROTOCOL_REVISION, READY_FRAME};
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::io::AsyncReadExt;

#[derive(Debug, Args)]
#[command(
    after_help = "Example: pisct --registry /absolute/registry.db dashboard\nLaunches only the validated sibling pisct-dashboard beside this pisct executable, with the same registry selection. The command returns after the dashboard creates its independent session; this does not prove the window has rendered. Missing or incompatible companions require repair through the complete packaged installer; no cache search or download occurs. Related: workspace list."
)]
pub(super) struct Command {}

fn sibling() -> Result<PathBuf> {
    let current =
        std::env::current_exe().map_err(|error| Failure::operational(error.to_string()))?;
    let target = current.with_file_name("pisct-dashboard");
    let metadata = std::fs::symlink_metadata(&target).map_err(|_| {
        Failure::operational(
            "pisct-dashboard companion is missing; repair with the complete packaged installer",
        )
    })?;
    if !metadata.is_file() {
        return Err(Failure::operational(
            "dashboard companion is redirected or nonregular; repair the packaged installation",
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if metadata.nlink() != 1
            || metadata.mode() & 0o111 == 0
            || metadata.mode() & 0o7022 != 0
            || (metadata.uid() != rustix::process::geteuid().as_raw() && metadata.uid() != 0)
        {
            return Err(Failure::operational(
                "dashboard companion has unsafe ownership/links/permissions; repair the packaged installation",
            ));
        }
    }
    Ok(target)
}

async fn validate_protocol(target: &Path) -> Result<()> {
    let mut child = tokio::process::Command::new(target)
        .arg("--launcher-protocol")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|error| {
            Failure::operational(format!(
                "cannot inspect dashboard launcher protocol: {error}; repair the complete packaged installation"
            ))
        })?;
    let mut stdout = child
        .stdout
        .take()
        .expect("piped stdout")
        .take(FRAME_LIMIT + 1);
    let mut bytes = Vec::new();
    let result = tokio::time::timeout(Duration::from_secs(3), async {
        stdout.read_to_end(&mut bytes).await?;
        if bytes.len() as u64 > FRAME_LIMIT {
            return Err(std::io::Error::other(
                "dashboard launcher protocol response exceeds its bound",
            ));
        }
        child.wait().await
    })
    .await;
    match result {
        Ok(Ok(status)) if status.success() => {}
        _ => {
            terminate_before_ready(&mut child).await?;
            return Err(Failure::operational(
                "dashboard launcher protocol check failed; repair the complete packaged installation",
            ));
        }
    }
    if bytes != PROTOCOL_FRAME {
        return Err(Failure::operational(
            "incompatible dashboard launcher protocol; repair the complete packaged installation",
        ));
    }
    Ok(())
}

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

async fn await_session_ready(child: &mut tokio::process::Child) -> Result<()> {
    let stdout = child
        .stdout
        .take()
        .expect("detached launch acknowledgement pipe");
    let mut bytes = Vec::new();
    let result = tokio::time::timeout(Duration::from_secs(3), async {
        stdout.take(FRAME_LIMIT + 1).read_to_end(&mut bytes).await?;
        Ok::<(), std::io::Error>(())
    })
    .await;
    let ready =
        matches!(result, Ok(Ok(()))) && bytes.len() as u64 <= FRAME_LIMIT && bytes == READY_FRAME;
    if ready {
        return Ok(());
    }
    terminate_before_ready(child).await?;
    Err(Failure::operational(
        "dashboard launch failed before session readiness; repair the complete packaged installation and retry",
    ))
}

pub(super) async fn execute(_: &Command, registry: Option<&Path>) -> Result<Response> {
    #[cfg(not(unix))]
    return Err(Failure::operational(
        "independent dashboard launch is unsupported on this platform",
    ));

    #[cfg(unix)]
    {
        let target = sibling()?;
        validate_protocol(&target).await?;
        let application = pisct_host::Application::from_environment(registry)?;
        let mut child = tokio::process::Command::new(&target)
            .arg("--private-launch")
            .arg(PROTOCOL_REVISION.to_string())
            .arg("--registry")
            .arg(application.registry().path())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| {
                Failure::operational(format!(
                    "cannot launch dashboard before session readiness: {error}"
                ))
            })?;
        tokio::select! {
            result = await_session_ready(&mut child) => result?,
            signal = tokio::signal::ctrl_c() => {
                signal.map_err(|error| Failure::operational(error.to_string()))?;
                terminate_before_ready(&mut child).await?;
                return Err(Failure::operational("dashboard launch interrupted before session readiness"));
            }
        }
        drop(child);
        Ok(Response::Message {
            message: "Dashboard launched.".to_owned(),
        })
    }
}
