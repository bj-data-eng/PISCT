//! Explicit native installation with exact file ownership and replayable moves.
//! Mapped Windows images are renamed aside and remain recorded until a later
//! explicit invocation verifies deletion. No background cleanup or startup hook.
pub(super) mod filesystem;
mod receipt;
use filesystem::{Directory, error};
use receipt::{Artifact, Identity, Pending, Store, observe};
use std::{
    fs::{self, File},
    io::{Seek, SeekFrom, Write},
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::ExitCode,
    time::{Duration, Instant},
};

const CLI: &str = "pisct.exe";

pub(crate) fn target_path() -> Result<PathBuf, String> {
    Ok(data_path()?.join("pisct/bin").join(CLI))
}
fn data_path() -> Result<PathBuf, String> {
    std::env::var_os("LOCALAPPDATA")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or_else(|| "LOCALAPPDATA must name an absolute existing user-owned directory".into())
}
struct Config {
    data: PathBuf,
    source: PathBuf,
    #[cfg(test)]
    stop: Option<Checkpoint>,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Checkpoint {
    Journal,
    Retired,
    Published,
}
impl Config {
    fn checkpoint(&self, checkpoint: Checkpoint) -> Result<(), String> {
        #[cfg(test)]
        if self.stop == Some(checkpoint) {
            return Err("simulated installer interruption".into());
        }
        #[cfg(not(test))]
        let _ = checkpoint;
        Ok(())
    }
}

fn locked(state: &Directory) -> Result<File, String> {
    state.verify()?;
    let path = state.path.join("install.lock");
    let file = if path.try_exists().map_err(error)? {
        filesystem::open(&path, true)?
    } else {
        filesystem::create_file(&path)?
    };
    filesystem::regular(&file)?;
    filesystem::controlled(&file)?;
    if file.metadata().map_err(error)?.len() != 0 {
        return Err("install.lock must be an empty regular single-link file".into());
    }
    let identity = filesystem::identity(&file)?;
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        match file.try_lock() {
            Ok(()) => break,
            Err(std::fs::TryLockError::WouldBlock) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(10))
            }
            Err(std::fs::TryLockError::WouldBlock) => {
                return Err("another installer holds install.lock; wait and retry".into());
            }
            Err(failure) => return Err(error(failure)),
        }
    }
    state.verify()?;
    if filesystem::identity(&filesystem::open(&path, false)?)? != identity {
        return Err("install.lock changed identity".into());
    }
    Ok(file)
}

fn destination(bin: &Directory, expected: Option<&Identity>) -> Result<(), String> {
    bin.verify()?;
    if observe(&bin.path.join(CLI), true)?.as_ref() != expected {
        return Err("unrecognized or changed pisct.exe; preserve it and move it aside manually before retrying".into());
    }
    Ok(())
}

fn retire(bin: &Directory, previous: &Artifact, current: &Identity) -> Result<(), String> {
    let retained = bin.path.join(&previous.name);
    let old = observe(&bin.path.join(CLI), true)?;
    let saved = observe(&retained, true)?;
    match (old.as_ref(),saved.as_ref()) {
        (Some(found),None) if found==current=>filesystem::move_new(&bin.path.join(CLI),&retained)?,
        (None,Some(found)) if found==current=>(),
        _=>return Err("pending retirement does not match exact executable ownership; preserve all files and retry after inspection".into()),
    }
    filesystem::sync_directory(&bin.path)
}

fn finish_pending(config: &Config, bin: &Directory, stored: &mut Store) -> Result<(), String> {
    let Some(pending) = stored.receipt.pending.clone() else {
        return Ok(());
    };
    match pending {
        Pending::Install { stage, previous } => {
            let published = observe(&bin.path.join(CLI), true)?;
            if published.as_ref() != Some(&stage.identity) {
                stage.require(bin)?;
                if let Some(previous) = &previous {
                    retire(bin, previous, &previous.identity)?;
                    config.checkpoint(Checkpoint::Retired)?;
                } else {
                    destination(bin, None)?;
                }
                bin.verify()?;
                filesystem::move_new(&bin.path.join(&stage.name), &bin.path.join(CLI))?;
                filesystem::sync_directory(&bin.path)?;
                config.checkpoint(Checkpoint::Published)?;
            } else if observe(&bin.path.join(&stage.name), true)?.is_some() {
                return Err("staged executable unexpectedly remains after publication".into());
            }
            destination(bin, Some(&stage.identity))?;
            if let Some(previous) = previous
                && observe(&bin.path.join(&previous.name), true)?.is_some()
            {
                previous.require(bin)?;
                cleanup_retired(bin, stored)?;
                if stored.receipt.retired.len() >= 32 {
                    return Err(
                        "too many mapped retired images; close running copies and retry cleanup"
                            .into(),
                    );
                }
                stored.receipt.retired.push(previous);
            }
            stored.receipt.current = Some(stage.identity);
        }
        Pending::Uninstall { previous } => {
            retire(bin, &previous, &previous.identity)?;
            config.checkpoint(Checkpoint::Retired)?;
            cleanup_retired(bin, stored)?;
            if stored.receipt.retired.len() >= 32 {
                return Err(
                    "too many mapped retired images; close running copies and retry cleanup".into(),
                );
            }
            stored.receipt.retired.push(previous);
            stored.receipt.current = None;
        }
    }
    stored.receipt.pending = None;
    stored.save()
}

fn cleanup_retired(bin: &Directory, stored: &mut Store) -> Result<bool, String> {
    let mut remaining = Vec::new();
    for retired in &stored.receipt.retired {
        bin.verify()?;
        let path = bin.path.join(&retired.name);
        let identity = match observe(&path, true) {
            Ok(value) => value,
            Err(reason)
                if fs::OpenOptions::new()
                    .read(true)
                    .share_mode(7)
                    .custom_flags(0x0020_0000)
                    .open(&path)
                    .is_err_and(|error| matches!(error.raw_os_error(), Some(5 | 32 | 33))) =>
            {
                // Windows can deny opening a delete-pending mapped image. Keep
                // ownership and leave it untouched until a later explicit retry.
                let _ = reason;
                remaining.push(retired.clone());
                continue;
            }
            Err(reason) => return Err(reason),
        };
        if let Some(identity) = identity {
            if identity != retired.identity {
                return Err(format!(
                    "retired executable changed: {}; preserve it for inspection",
                    retired.name
                ));
            }
            match fs::remove_file(&path) {
                Ok(()) => {
                    if path.try_exists().map_err(error)? {
                        remaining.push(retired.clone());
                    }
                }
                Err(failure) if matches!(failure.raw_os_error(), Some(5 | 32 | 33)) => {
                    remaining.push(retired.clone())
                }
                Err(failure) => return Err(error(failure)),
            }
        }
    }
    let deferred = !remaining.is_empty();
    stored.receipt.retired = remaining;
    stored.save()?;
    Ok(deferred)
}

fn stage(source: &Path, bin: &Directory) -> Result<Artifact, String> {
    let mut input = filesystem::open(source, false)?;
    let identity = Identity::read(&mut input)?;
    let name = receipt::name("install");
    bin.verify()?;
    let path = bin.path.join(&name);
    let mut output = filesystem::create_file(&path)?;
    input.seek(SeekFrom::Start(0)).map_err(error)?;
    std::io::copy(&mut input, &mut output).map_err(error)?;
    output
        .flush()
        .and_then(|()| output.sync_all())
        .map_err(error)?;
    let copied = Identity::read(&mut output)?;
    if !identity.same_content(&copied) || Identity::read(&mut input)? != identity {
        return Err("bundled executable changed while staging".into());
    }
    drop(output);
    filesystem::sync_directory(&bin.path)?;
    Ok(Artifact {
        name,
        identity: copied,
    })
}

#[derive(Debug)]
struct Outcome {
    changed: bool,
    deferred: bool,
    bin: PathBuf,
}
fn run(config: &Config, uninstall: bool) -> Result<Outcome, String> {
    filesystem::anchor_directory(&config.data)?;
    let app = config.data.join("pisct");
    filesystem::create_private_directory(&app)?;
    let state = app.join("state");
    let bin = app.join("bin");
    filesystem::create_private_directory(&state)?;
    filesystem::create_private_directory(&bin)?;
    let state = Directory::open(&state)?;
    let bin = Directory::open(&bin)?;
    let _lock = locked(&state)?;
    let mut stored = Store::load(state)?;
    let recovering = stored.receipt.pending.is_some();
    finish_pending(config, &bin, &mut stored)?;
    destination(&bin, stored.receipt.current.as_ref())?;
    cleanup_retired(&bin, &mut stored)?;
    let changed = if uninstall {
        if let Some(current) = stored.receipt.current.clone() {
            let previous = Artifact {
                name: receipt::name("retired"),
                identity: current,
            };
            stored.receipt.pending = Some(Pending::Uninstall { previous });
            stored.save()?;
            config.checkpoint(Checkpoint::Journal)?;
            finish_pending(config, &bin, &mut stored)?;
            true
        } else {
            recovering
        }
    } else {
        let source = observe(&config.source, false)?.ok_or("bundled executable is missing")?;
        if stored
            .receipt
            .current
            .as_ref()
            .is_some_and(|current| current.same_content(&source))
        {
            recovering
        } else {
            let stage = stage(&config.source, &bin)?;
            let previous = stored.receipt.current.clone().map(|identity| Artifact {
                name: receipt::name("retired"),
                identity,
            });
            stored.receipt.pending = Some(Pending::Install { stage, previous });
            stored.save()?;
            config.checkpoint(Checkpoint::Journal)?;
            finish_pending(config, &bin, &mut stored)?;
            true
        }
    };
    let deferred = cleanup_retired(&bin, &mut stored)?;
    Ok(Outcome {
        changed,
        deferred,
        bin: bin.path,
    })
}

pub(crate) fn execute(uninstall: bool, hook: bool) -> ExitCode {
    let result = (|| {
        let config = Config {
            data: data_path()?,
            source: std::env::current_exe().map_err(error)?,
            #[cfg(test)]
            stop: None,
        };
        let outcome = run(&config, uninstall)?;
        if !hook || outcome.changed || outcome.deferred {
            let mut output = std::io::stdout().lock();
            if uninstall {
                writeln!(
                    output,
                    "Managed command removed or already absent: {}",
                    outcome.bin.join(CLI).display()
                )
                .map_err(error)?;
            } else {
                writeln!(
                    output,
                    "{}: {}",
                    if outcome.changed {
                        "Installed native executable"
                    } else {
                        "Native executable unchanged"
                    },
                    outcome.bin.join(CLI).display()
                )
                .map_err(error)?;
            }
            if outcome.deferred {
                writeln!(output,"Retired executable bytes remain recorded. Close running copies and retry the same command to verify cleanup.").map_err(error)?;
            }
            if !uninstall
                && !std::env::var_os("PATH").is_some_and(|paths| {
                    std::env::split_paths(&paths).any(|path| {
                        path.as_os_str()
                            .to_string_lossy()
                            .eq_ignore_ascii_case(&outcome.bin.to_string_lossy())
                    })
                })
            {
                writeln!(
                    output,
                    "Add {} to PATH manually, then open a new terminal.",
                    outcome.bin.display()
                )
                .map_err(error)?;
            }
        }
        Ok::<(), String>(())
    })();
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(reason) => {
            eprintln!(
                "pisct self {}: {reason}. Preserve retained state and retry after correcting the cause.",
                if uninstall { "uninstall" } else { "install" }
            );
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests;
