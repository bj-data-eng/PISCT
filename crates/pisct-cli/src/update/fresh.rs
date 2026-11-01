//! Explicit fresh installation through the shared managed transaction owner.
use clap::Parser;
use std::{ffi::OsString, path::PathBuf, process::ExitCode};

#[derive(Parser)]
#[command(
    name = "pisct self install",
    after_help = "Install the complete PISCT plugin and executable. Requires codex on PATH; --version also requires gh. Existing PISCT identities must be manually removed first. No Python or database access. Interrupted native installs retain the exact package for retry; legacy pending installer journals require their original installer or explicit cleanup. Restart Codex after installation."
)]
struct Options {
    /// Validated local release archive with its adjacent .sha256 file.
    #[arg(long, required_unless_present = "version", conflicts_with = "version")]
    archive: Option<PathBuf>,
    /// Exact published stable release version.
    #[arg(long, value_parser=super::version)]
    version: Option<String>,
    /// Emit the installation result as JSON.
    #[arg(long)]
    json: bool,
}
pub(crate) fn execute(arguments: impl Iterator<Item = OsString>) -> ExitCode {
    let options = match Options::try_parse_from(
        std::iter::once(OsString::from("pisct self install")).chain(arguments),
    ) {
        Ok(options) => options,
        Err(error) => {
            let help = error.kind() == clap::error::ErrorKind::DisplayHelp;
            return if error.print().is_ok() && help {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(2)
            };
        }
    };
    let result = if cfg!(any(
        all(target_os = "macos", target_arch = "aarch64"),
        all(windows, target_arch = "x86_64")
    )) {
        run(options)
    } else {
        Err("fresh release installation supports Apple Silicon macOS and x64 Windows".into())
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("pisct self install: {error}");
            ExitCode::FAILURE
        }
    }
}
fn run(options: Options) -> Result<(), String> {
    use std::io::Write;
    let requested = match &options.archive {
        Some(path) => super::package::archive_version(path)?,
        None => options.version.clone().ok_or("missing release version")?,
    };
    let supplied = options
        .archive
        .as_ref()
        .map(|archive| super::package::validate_archive(archive, Some(&requested)))
        .transpose()?;
    let retained = super::transaction::fresh_preflight()?;
    let installed = if let Some(path) = retained {
        let metadata = super::package::validate_installed_tree(&path)?;
        if supplied
            .as_ref()
            .is_some_and(|supplied| supplied != &metadata)
        {
            return Err("unfinished installation must use the exact same package".into());
        }
        if metadata.bundle.version != requested {
            return Err("unfinished installation must use the same release".into());
        }
        super::transaction::install_fresh(&path, &metadata)?;
        metadata.bundle.version
    } else if let Some(archive) = options.archive {
        let temporary = tempfile::Builder::new()
            .prefix("pisct-install-")
            .tempdir()
            .map_err(|e| e.to_string())?;
        let metadata = super::package::extract(&archive, temporary.path(), &requested)?;
        super::transaction::install_fresh(temporary.path(), &metadata)?;
        metadata.bundle.version
    } else {
        let release = super::release(Some(&requested))?;
        let (_temporary, path, metadata) = super::download(&release)?;
        super::transaction::install_fresh(&path, &metadata)?;
        metadata.bundle.version
    };
    let mut output = std::io::stdout().lock();
    if options.json {
        serde_json::to_writer(&mut output,&serde_json::json!({"action":"installed","installed_version":installed,"restart_required":true})).map_err(|e|e.to_string())?;
        writeln!(output).map_err(|e| e.to_string())?;
    } else {
        writeln!(
            output,
            "Installed PISCT {installed}. Restart Codex to load its skills."
        )
        .map_err(|e| e.to_string())?;
    }
    output.flush().map_err(|e| e.to_string())
}
