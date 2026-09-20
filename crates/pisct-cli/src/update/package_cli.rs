//! Read-only access to the same package contract used by installation.
use std::{ffi::OsString, io::Write, path::PathBuf, process::ExitCode};

#[derive(clap::Parser)]
#[command(
    name = "pisct self package",
    about = "Inspect the native release contract or validate a package without executing it or accessing installation/ledger storage."
)]
struct Options {
    #[command(subcommand)]
    command: Command,
    #[arg(long, global = true)]
    json: bool,
}

#[derive(clap::Subcommand)]
enum Command {
    /// Report the package inventory and bounds owned by this executable.
    Contract,
    /// Validate a regular archive with its adjacent checksum, or an extracted directory.
    Validate {
        #[arg(
            long,
            required_unless_present = "directory",
            conflicts_with = "directory"
        )]
        archive: Option<PathBuf>,
        #[arg(long)]
        directory: Option<PathBuf>,
        #[arg(long, value_parser = super::version)]
        version: Option<String>,
    },
}

pub(crate) fn execute(arguments: impl Iterator<Item = OsString>) -> ExitCode {
    use clap::Parser;
    let options = match Options::try_parse_from(
        std::iter::once(OsString::from("pisct self package")).chain(arguments),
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
    match run(options) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("pisct self package: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(options: Options) -> Result<(), String> {
    let (value, text) = match options.command {
        Command::Contract => (
            super::package::contract(),
            "PISCT release package contract".to_owned(),
        ),
        Command::Validate {
            archive,
            directory,
            version,
        } => {
            let metadata = if let Some(archive) = archive {
                super::package::validate_archive(&archive, version.as_deref())?
            } else {
                super::package::validate_tree(&directory.ok_or("missing package path")?)?
            };
            if version
                .as_ref()
                .is_some_and(|expected| expected != &metadata.bundle.version)
            {
                return Err("release version mismatch".into());
            }
            let text = format!(
                "Valid PISCT package {} ({} files)",
                metadata.bundle.version,
                metadata.files.len()
            );
            (
                serde_json::to_value(metadata).map_err(|e| e.to_string())?,
                text,
            )
        }
    };
    let mut output = std::io::stdout().lock();
    if options.json {
        serde_json::to_writer(&mut output, &value).map_err(|e| e.to_string())?;
        writeln!(output).map_err(|e| e.to_string())?;
    } else {
        writeln!(output, "{text}").map_err(|e| e.to_string())?;
        if value.get("target").is_some() && value.get("bundle").is_none() {
            serde_json::to_writer_pretty(&mut output, &value).map_err(|e| e.to_string())?;
            writeln!(output).map_err(|e| e.to_string())?;
        }
    }
    output.flush().map_err(|e| e.to_string())
}
