use super::output::{Failure, Response, Result};
use clap::Args;
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::io::AsyncReadExt;

#[derive(Debug, Args)]
#[command(
    after_help = "Example: pisct --registry /absolute/registry.db dashboard\nLaunches only the validated sibling pisct-dashboard beside this pisct executable, with the same registry selection. It remains in the foreground. Missing or incompatible companions require repair through the complete packaged installer; no cache search or download occurs. Related: workspace list."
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

async fn validate_version(target: &Path) -> Result<()> {
    let mut child = tokio::process::Command::new(target)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|error| {
            Failure::operational(format!("cannot inspect dashboard version: {error}"))
        })?;
    let mut stdout = child.stdout.take().expect("piped stdout").take(257);
    let mut bytes = Vec::new();
    let result = tokio::time::timeout(Duration::from_secs(3), async {
        stdout.read_to_end(&mut bytes).await?;
        if bytes.len() > 256 {
            return Err(std::io::Error::other(
                "dashboard version response exceeds 256 bytes",
            ));
        }
        child.wait().await
    })
    .await;
    match result {
        Ok(Ok(status)) if status.success() => {}
        _ => {
            let _ = child.kill().await;
            let _ = child.wait().await;
            return Err(Failure::operational(
                "dashboard version check failed; repair the complete packaged installation",
            ));
        }
    }
    let version = std::str::from_utf8(&bytes)
        .ok()
        .and_then(|value| value.strip_prefix("pisct-dashboard "))
        .map(str::trim);
    if version != Some("0.2.0") {
        return Err(Failure::operational(
            "incompatible dashboard companion; this CLI requires pisct-dashboard 0.2.0 from the complete package",
        ));
    }
    Ok(())
}

pub(super) async fn execute(_: &Command, registry: Option<&Path>) -> Result<Response> {
    let target = sibling()?;
    validate_version(&target).await?;
    let application = pisct_host::Application::from_environment(registry)?;
    let mut child = tokio::process::Command::new(&target)
        .arg("--registry")
        .arg(application.registry().path())
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|error| Failure::operational(format!("cannot launch dashboard: {error}")))?;
    let status = tokio::select! {
        result = child.wait() => result.map_err(|error| Failure::operational(error.to_string()))?,
        signal = tokio::signal::ctrl_c() => {
            signal.map_err(|error| Failure::operational(error.to_string()))?;
            let _ = child.kill().await;
            child.wait().await.map_err(|error| Failure::operational(error.to_string()))?
        }
    };
    if !status.success() {
        return Err(Failure::operational(format!(
            "dashboard exited with {status}"
        )));
    }
    Ok(Response::Message {
        message: "Dashboard closed.".to_owned(),
    })
}
