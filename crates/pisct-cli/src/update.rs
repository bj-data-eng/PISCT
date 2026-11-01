//! Explicit release updates. The plugin and executable share one validated package.
use std::{ffi::OsString, process::ExitCode};

#[cfg(any(unix, windows))]
mod commands;
#[cfg(any(unix, windows))]
pub(crate) mod fresh;
#[cfg(any(unix, windows))]
mod package;
#[cfg(any(unix, windows))]
mod package_cli;
#[cfg(any(unix, windows))]
mod transaction;
#[cfg(any(unix, windows))]
use commands::command;

const HELP: &str = "Update the complete PISCT plugin and executable from a published release.\nRequires gh (with GitHub access) and codex on PATH; no Python is used.\nOnly the recognized local PISCT installation is updated; a disabled plugin is\nre-enabled. Ledger databases are never opened or changed. No startup update checks\nor automatic downgrades. An interrupted update retains its exact release for retry\nwith the same command, without downloading again when the staged package is complete.\nRestart Codex after updating to load the new skills.\nExit: 0 success, 1 update/output failure, 2 invalid invocation.\nSupports Apple Silicon macOS and x64 Windows releases.";

#[derive(clap::Parser)]
#[command(name = "pisct self update", version = None, after_help = HELP)]
struct Options {
    /// Exact release version; otherwise use the latest stable release.
    #[arg(long, value_parser = version)]
    version: Option<String>,
    /// Report the available version without downloading or changing the installation.
    #[arg(long)]
    check: bool,
    /// Emit the result as JSON.
    #[arg(long)]
    json: bool,
}

fn version(value: &str) -> Result<String, String> {
    let pieces = value.split('.').collect::<Vec<_>>();
    if pieces.len() == 3
        && pieces.iter().all(|piece| {
            !piece.is_empty()
                && piece.len() <= 20
                && piece.bytes().all(|byte| byte.is_ascii_digit())
                && (piece.len() == 1 || !piece.starts_with('0'))
        })
    {
        Ok(value.into())
    } else {
        Err("expected an exact plain release version such as 0.14.2".into())
    }
}

#[cfg(any(unix, windows))]
fn compare_versions(left: &str, right: &str) -> std::cmp::Ordering {
    left.split('.')
        .zip(right.split('.'))
        .map(|(left, right)| left.len().cmp(&right.len()).then_with(|| left.cmp(right)))
        .find(|order| !order.is_eq())
        .unwrap_or(std::cmp::Ordering::Equal)
}

pub(crate) fn execute(arguments: impl Iterator<Item = OsString>) -> ExitCode {
    use clap::Parser;
    let options = match Options::try_parse_from(
        std::iter::once(OsString::from("pisct self update")).chain(arguments),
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
    #[cfg(any(unix, windows))]
    let result = if cfg!(any(
        all(target_os = "macos", target_arch = "aarch64"),
        all(windows, target_arch = "x86_64")
    )) {
        run(options)
    } else {
        Err("self update supports Apple Silicon macOS and x64 Windows releases".into())
    };
    #[cfg(not(any(unix, windows)))]
    let result: Result<(), String> = {
        let _ = options;
        Err("self update currently supports Apple Silicon macOS releases only".into())
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("pisct self update: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(any(unix, windows))]
fn run(options: Options) -> Result<(), String> {
    use std::io::Write;
    let installed = transaction::installed()?;
    let requested = options.version.as_deref().or(installed.pending.as_deref());
    if let (Some(requested), Some(pending)) = (&options.version, &installed.pending)
        && requested != pending
    {
        return Err(format!(
            "unfinished update to {pending}; retry that version first"
        ));
    }
    let release = if installed.pending_package.is_some() && !options.check {
        let version = installed
            .pending
            .clone()
            .ok_or("recovery package lacks target version")?;
        Release {
            tag: format!("v{version}"),
            version,
        }
    } else {
        release(requested)?
    };
    let order = compare_versions(&release.version, &installed.version);
    if order.is_lt() {
        return Err(format!(
            "refusing downgrade from {} to {}",
            installed.version, release.version
        ));
    }
    let action = if options.check {
        "checked"
    } else if let Some(staged) = &installed.pending_package {
        let metadata = package::validate_installed_tree(staged)?;
        transaction::apply(staged, &metadata)?;
        "updated"
    } else {
        let (_directory, staged, metadata) = download(&release)?;
        transaction::apply(&staged, &metadata)?;
        "updated"
    };
    let result = serde_json::json!({"action":action,"previous_version":installed.version,
        "installed_version":if options.check { &installed.version } else { &release.version },"release_version":release.version,
        "update_available": options.check && order.is_gt(),"restart_required":!options.check});
    let mut output = std::io::stdout().lock();
    if options.json {
        serde_json::to_writer(&mut output, &result).map_err(|e| e.to_string())?;
        writeln!(output).map_err(|e| e.to_string())?;
    } else if options.check {
        writeln!(
            output,
            "Installed PISCT: {}\nRelease: {}\n{}",
            installed.version,
            release.version,
            if order.is_gt() {
                "Update available."
            } else {
                "Already at this release."
            }
        )
        .map_err(|e| e.to_string())?;
    } else {
        writeln!(
            output,
            "Updated PISCT to {}. Restart Codex to load the updated skills.",
            release.version
        )
        .map_err(|e| e.to_string())?;
    }
    output.flush().map_err(|e| e.to_string())
}

#[cfg(any(unix, windows))]
fn download(
    release: &Release,
) -> Result<(tempfile::TempDir, std::path::PathBuf, package::Metadata), String> {
    let directory = tempfile::Builder::new()
        .prefix("pisct-update-")
        .tempdir()
        .map_err(|e| e.to_string())?;
    let archive_name = format!("pisct-{}-{}.tar.gz", release.version, package::TARGET);
    let arguments: Vec<OsString> = [
        "release",
        "download",
        &release.tag,
        "--repo",
        "bj-data-eng/PISCT",
        "--pattern",
        &archive_name,
        "--pattern",
        &format!("{archive_name}.sha256"),
        "--dir",
    ]
    .into_iter()
    .map(OsString::from)
    .chain(std::iter::once(directory.path().as_os_str().to_owned()))
    .collect();
    command(std::ffi::OsStr::new("gh"), &arguments)?;
    let staged = directory.path().join("package");
    std::fs::create_dir(&staged).map_err(|e| e.to_string())?;
    let metadata = package::extract(
        &directory.path().join(archive_name),
        &staged,
        &release.version,
    )?;
    Ok((directory, staged, metadata))
}

#[cfg(any(unix, windows))]
struct Release {
    version: String,
    tag: String,
}

#[cfg(any(unix, windows))]
fn release(requested: Option<&str>) -> Result<Release, String> {
    let mut arguments: Vec<OsString> = ["release", "view"].map(OsString::from).into();
    if let Some(version) = requested {
        arguments.push(format!("v{version}").into());
    }
    arguments.extend(
        [
            "--repo",
            "bj-data-eng/PISCT",
            "--json",
            "tagName,isDraft,isPrerelease,assets",
        ]
        .map(OsString::from),
    );
    let output = command(std::ffi::OsStr::new("gh"), &arguments)?;
    parse_release(&output.stdout, requested)
}

#[cfg(any(unix, windows))]
fn parse_release(bytes: &[u8], requested: Option<&str>) -> Result<Release, String> {
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|e| format!("invalid release response: {e}"))?;
    let tag = value["tagName"].as_str().ok_or("release has no tag")?;
    let selected = version(
        tag.strip_prefix('v')
            .ok_or("release tag must start with v")?,
    )?;
    if value["isDraft"] != false
        || value["isPrerelease"] != false
        || requested.is_some_and(|requested| requested != selected)
    {
        return Err("release must be published, stable, and match the requested version".into());
    }
    let name = format!("pisct-{selected}-{}.tar.gz", package::TARGET);
    let assets = value["assets"].as_array().ok_or("release has no assets")?;
    let known = ["aarch64-apple-darwin", "x86_64-pc-windows-msvc"]
        .into_iter()
        .flat_map(|target| {
            let archive = format!("pisct-{selected}-{target}.tar.gz");
            [archive.clone(), format!("{archive}.sha256")]
        })
        .collect::<std::collections::BTreeSet<_>>();
    let names = assets
        .iter()
        .filter_map(|asset| asset["name"].as_str())
        .collect::<std::collections::BTreeSet<_>>();
    if !matches!(assets.len(), 2 | 4)
        || names.len() != assets.len()
        || names.iter().any(|name| !known.contains(*name))
        || [name.clone(), format!("{name}.sha256")]
            .iter()
            .any(|expected| {
                assets
                    .iter()
                    .filter(|asset| asset["name"].as_str() == Some(expected))
                    .count()
                    != 1
            })
        || assets.iter().any(|asset| {
            asset["size"]
                .as_u64()
                .is_none_or(|size| size > 512 * 1024 * 1024)
        })
    {
        return Err(
            "release must contain its matching bounded archive/checksum pair and only complete supported target pairs".into(),
        );
    }
    Ok(Release {
        version: selected,
        tag: tag.into(),
    })
}

#[cfg(all(test, any(unix, windows)))]
mod tests {
    use super::*;
    #[test]
    fn versions_compare_numerically_without_integer_overflow() {
        assert!(compare_versions("0.14.10", "0.14.9").is_gt());
        assert!(compare_versions("1.0.0", "0.99.99").is_gt());
        assert!(compare_versions("0.14.2", "0.14.2").is_eq());
        for invalid in ["v0.14.2", "01.2.3", "0.14.2-rc.1", "1.2", "1.2.3/anything"] {
            assert!(version(invalid).is_err());
        }
    }
    #[test]
    fn release_selection_rejects_unpublished_mismatched_and_extra_assets() {
        let archive = format!("pisct-0.14.2-{}.tar.gz", package::TARGET);
        let mut value = serde_json::json!({"tagName":"v0.14.2","isDraft":false,"isPrerelease":false,
            "assets":[{"name":archive,"size":42},
                      {"name":format!("{archive}.sha256"),"size":100}]});
        let parse = |v: &serde_json::Value, requested| {
            parse_release(&serde_json::to_vec(v).unwrap(), requested)
        };
        assert!(parse(&value, Some("0.14.2")).is_ok());
        assert!(parse(&value, Some("0.14.1")).is_err());
        value["isDraft"] = true.into();
        assert!(parse(&value, None).is_err());
        value["isDraft"] = false.into();
        value["isPrerelease"] = true.into();
        assert!(parse(&value, None).is_err());
        value["isPrerelease"] = false.into();
        value["assets"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({"name":"other","size":1}));
        assert!(parse(&value, None).is_err());
    }
    #[test]
    fn release_selection_accepts_both_native_pairs_and_rejects_aliases() {
        let assets = ["aarch64-apple-darwin", "x86_64-pc-windows-msvc"]
            .into_iter()
            .flat_map(|target| {
                let name = format!("pisct-0.14.2-{target}.tar.gz");
                [
                    serde_json::json!({"name":name,"size":42}),
                    serde_json::json!({"name":format!("{name}.sha256"),"size":100}),
                ]
            })
            .collect::<Vec<_>>();
        let mut release = serde_json::json!({"tagName":"v0.14.2","isDraft":false,"isPrerelease":false,"assets":assets});
        let parse =
            |value: &serde_json::Value| parse_release(&serde_json::to_vec(value).unwrap(), None);
        assert!(parse(&release).is_ok());
        release["assets"][0]["name"] = release["assets"][1]["name"].clone();
        assert!(parse(&release).is_err());
        release["assets"] = serde_json::json!([
            {"name":"pisct-0.14.2-unsupported.tar.gz","size":1},
            {"name":"pisct-0.14.2-unsupported.tar.gz.sha256","size":1}]);
        assert!(parse(&release).is_err());
    }
}

#[cfg(any(unix, windows))]
pub(crate) use package_cli::execute as package_command;
#[cfg(not(any(unix, windows)))]
pub(crate) fn package_command(_arguments: impl Iterator<Item = OsString>) -> ExitCode {
    eprintln!("package validation requires Unix");
    ExitCode::FAILURE
}
