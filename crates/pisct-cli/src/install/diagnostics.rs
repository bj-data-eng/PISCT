use super::{Change, Config, Error, Result};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

pub(super) fn quoted(path: &Path) -> String {
    format!(
        "\"{}\"",
        path.as_os_str().to_string_lossy().escape_default()
    )
}

#[derive(Debug, PartialEq, Eq)]
enum PathStatus {
    Healthy,
    Missing,
    Shadowed(PathBuf),
}

fn path_status(target: &Path, path: Option<&std::ffi::OsStr>) -> PathStatus {
    let Some(name) = target.file_name() else {
        return PathStatus::Missing;
    };
    let Some(path) = path else {
        return PathStatus::Missing;
    };
    let Ok(installed) = std::fs::metadata(target) else {
        return PathStatus::Missing;
    };
    for directory in std::env::split_paths(path) {
        let candidate = if directory.as_os_str().is_empty() {
            PathBuf::from(".").join(name)
        } else {
            directory.join(name)
        };
        if let Ok(metadata) = std::fs::metadata(&candidate)
            && metadata.is_file()
            && metadata.permissions().mode() & 0o111 != 0
        {
            return if metadata.dev() == installed.dev() && metadata.ino() == installed.ino() {
                PathStatus::Healthy
            } else {
                PathStatus::Shadowed(candidate)
            };
        }
    }
    PathStatus::Missing
}

pub(super) fn message(
    config: &Config,
    change: Change,
    uninstall: bool,
    hook: bool,
) -> Result<Option<String>> {
    let home = config.home.canonicalize().map_err(|source| Error::Io {
        action: "resolve installed executable path",
        source,
    })?;
    let target = home.join(".local/bin/pisct");
    let mut message = match change {
        Change::Installed => format!(
            "Installed pisct and pisct-dashboard in {}.",
            quoted(&home.join(".local/bin"))
        ),
        Change::Updated => format!(
            "Updated pisct and pisct-dashboard in {}.",
            quoted(&home.join(".local/bin"))
        ),
        Change::Uninstalled => format!(
            "Uninstalled owned pisct and pisct-dashboard from {}. The stable installation lock remains.",
            quoted(&target)
        ),
        Change::Unchanged if uninstall => format!(
            "No owned pisct installation remains at {}.",
            quoted(&target)
        ),
        Change::Unchanged => format!("pisct is already current at {}.", quoted(&target)),
    };
    if !uninstall {
        let mut healthy = true;
        for target in [&target, &home.join(".local/bin/pisct-dashboard")] {
            match path_status(target, config.path.as_deref()) {
                PathStatus::Healthy => {}
                PathStatus::Missing => {
                    healthy = false;
                    message.push_str(&format!(" PATH does not resolve this installation. Add {} to PATH, or invoke {} directly.", quoted(&home.join(".local/bin")), quoted(target)));
                }
                PathStatus::Shadowed(candidate) => {
                    healthy = false;
                    message.push_str(&format!(" PATH resolves {} first. Move {} before that directory in PATH, or invoke {} directly.", quoted(&candidate), quoted(&home.join(".local/bin")), quoted(target)));
                }
            }
        }
        if healthy && hook && change == Change::Unchanged {
            return Ok(None);
        }
    }
    Ok(Some(message))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnostic_paths_escape_control_characters() {
        assert_eq!(
            quoted(Path::new("/home/a\n\r\t\u{1b}b")),
            "\"/home/a\\n\\r\\t\\u{1b}b\""
        );
    }
}
