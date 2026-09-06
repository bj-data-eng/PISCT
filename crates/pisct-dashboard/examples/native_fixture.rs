//! Development-only fixture authority. Never linked into the dashboard binary.
#[path = "../tests/support/mod.rs"]
mod support;

use std::{
    io::{Read, Write},
    path::PathBuf,
    time::Duration,
};

#[tokio::main(flavor = "multi_thread", worker_threads = 4)]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let mut state = None;
    let mut hold = None;
    let mut reopen = false;
    while let Some(argument) = args.next() {
        match argument.to_str() {
            Some("--state") if state.is_none() => {
                state = Some(PathBuf::from(
                    args.next().ok_or("--state requires an absolute path")?,
                ))
            }
            Some("--hold-seconds") if hold.is_none() => {
                let value = args
                    .next()
                    .ok_or("--hold-seconds requires a value")?
                    .to_string_lossy()
                    .parse::<u64>()?;
                if !(1..=3600).contains(&value) {
                    return Err("hold must be between 1 and 3600 seconds".into());
                }
                hold = Some(value);
            }
            Some("--reopen-fixture") if !reopen => reopen = true,
            _ => {
                return Err(
                    "usage: native_fixture --state <absolute-path> [--hold-seconds 1..3600] [--reopen-fixture]"
                        .into(),
                );
            }
        }
    }
    let state = state.ok_or("--state is required")?;
    if !state.is_absolute() {
        return Err("fixture state must be absolute".into());
    }
    for path in if reopen {
        Vec::new()
    } else {
        vec![
            state.clone(),
            PathBuf::from(format!("{}.runtime.lock", state.display())),
            PathBuf::from(format!("{}.runtime.json", state.display())),
        ]
    } {
        match std::fs::symlink_metadata(&path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            _ => {
                return Err(
                    "fixture requires a fresh state path with no existing authority sidecars"
                        .into(),
                );
            }
        }
    }
    let fixture = support::Fixture::start(&state).await;
    if !reopen {
        fixture.seed().await;
    }
    println!("READY {} workspace={}", state.display(), support::WORKSPACE,);
    let wait = if let Err(error) = std::io::stdout().flush() {
        Err(Box::<dyn std::error::Error>::from(error))
    } else if let Some(seconds) = hold {
        // An explicit bounded visual-inspection window, not a test wait oracle.
        tokio::time::sleep(Duration::from_secs(seconds)).await;
        Ok(())
    } else {
        match tokio::task::spawn_blocking(|| -> std::io::Result<()> {
            let mut input = std::io::stdin().lock();
            let mut buffer = [0; 1024];
            while input.read(&mut buffer)? != 0 {}
            Ok(())
        })
        .await
        {
            Ok(result) => result.map_err(Box::<dyn std::error::Error>::from),
            Err(error) => Err(Box::<dyn std::error::Error>::from(error)),
        }
    };
    let reader = fixture.inspection().await;
    let still_readable = reader
        .inspect(
            &pisct_host::inspection::Request::workspaces(),
            &pisct_mcp::Shutdown::new(),
        )
        .await;
    let reader_cleanup = reader.shutdown().await;
    if matches!(
        &still_readable,
        Ok(pisct_host::inspection::Outcome::Success(_))
    ) {
        println!("HOST_READABLE_AFTER_HOLD");
    }
    fixture.shutdown().await;
    wait?;
    reader_cleanup?;
    if !matches!(still_readable?, pisct_host::inspection::Outcome::Success(_)) {
        return Err("fixture host failed its post-hold read-only inspection".into());
    }
    println!("CLOSED");
    Ok(())
}
