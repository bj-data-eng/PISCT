use std::{env, error::Error, path::PathBuf, process::ExitCode};

use pisct_host::{HostConfig, serve_stdio};

fn usage() -> &'static str {
    "usage: pisct-host serve --state <absolute-path>"
}

fn parse_state() -> Result<PathBuf, String> {
    let mut arguments = env::args_os().skip(1);
    let command = arguments.next().ok_or_else(|| usage().to_owned())?;
    let option = arguments.next().ok_or_else(|| usage().to_owned())?;
    let state = arguments.next().ok_or_else(|| usage().to_owned())?;
    if command != "serve" || option != "--state" || arguments.next().is_some() {
        return Err(usage().to_owned());
    }
    let state = PathBuf::from(state);
    if !state.is_absolute() {
        return Err("state path must be absolute".to_owned());
    }
    Ok(state)
}

#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("pisct-host: {error}");
            let mut source = error.source();
            while let Some(cause) = source {
                eprintln!("  caused by: {cause}");
                source = cause.source();
            }
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), Box<dyn Error + Send + Sync>> {
    let state = parse_state().map_err(std::io::Error::other)?;
    let config = HostConfig::new(state)?;
    let _exit = serve_stdio(config).await?;
    Ok(())
}
