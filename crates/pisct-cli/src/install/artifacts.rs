use super::filesystem::Directory;
use super::receipt::{Identity, Pending, Receipt, Temporary, observe, require_identity};
use super::{Config, Error, Result};
use std::fs::File;
use std::io::Seek;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;

pub(super) const CLI: &str = "pisct";
pub(super) const DASHBOARD: &str = "pisct-dashboard";

#[derive(Clone, Default)]
pub(super) struct Current {
    pub(super) cli: Option<Identity>,
    pub(super) dashboard: Option<Identity>,
}

impl Current {
    pub(super) fn any(&self) -> bool {
        self.cli.is_some() || self.dashboard.is_some()
    }

    pub(super) fn receipt(&self) -> Option<Receipt> {
        self.any()
            .then(|| Receipt::pair(self.cli.clone(), None, self.dashboard.clone(), None))
    }

    pub(super) fn require(&self, bin: &Directory) -> Result<()> {
        require_identity(bin, CLI, self.cli.as_ref())?;
        require_identity(bin, DASHBOARD, self.dashboard.as_ref())
    }
}

/// Both source files are opened and inspected before staging or replacing either.
/// Component identity/version belongs to package validation, not execution of a
/// potentially foreign destination by this installer.
pub(super) struct Sources {
    cli: (File, Identity),
    dashboard: (File, Identity),
}

fn source(path: &Path) -> Result<(File, Identity)> {
    let mut file = rustix::fs::open(path, rustix::fs::OFlags::RDONLY | rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK | rustix::fs::OFlags::CLOEXEC, rustix::fs::Mode::empty())
        .map(File::from).map_err(|source| Error::Io { action: "open bundled executable; repair from the complete package if its companion is missing", source: source.into() })?;
    let identity = Identity::read(&mut file, path, true)?;
    if file
        .metadata()
        .map_err(|source| Error::Io {
            action: "inspect executable permissions",
            source,
        })?
        .mode()
        & 0o111
        == 0
    {
        return Err(Error::UnsafePath(path.to_owned()));
    }
    Ok((file, identity))
}

impl Sources {
    pub(super) fn open(config: &Config) -> Result<Self> {
        Ok(Self {
            cli: source(&config.source)?,
            dashboard: source(&config.source.with_file_name(DASHBOARD))?,
        })
    }

    pub(super) fn stage<'a>(
        &mut self,
        config: &Config,
        bin: &'a Directory,
        current: &Current,
    ) -> Result<Staged<'a>> {
        let cli = stage(bin, &config.source, &mut self.cli, current.cli.as_ref())?;
        let dashboard = match stage(
            bin,
            &config.source.with_file_name(DASHBOARD),
            &mut self.dashboard,
            current.dashboard.as_ref(),
        ) {
            Ok(dashboard) => dashboard,
            Err(mut error) => {
                if let Some((mut temporary, _)) = cli {
                    error = temporary.failure(error);
                }
                return Err(error);
            }
        };
        Ok(Staged { cli, dashboard })
    }
}

fn stage<'a>(
    bin: &'a Directory,
    path: &Path,
    source: &mut (File, Identity),
    current: Option<&Identity>,
) -> Result<Option<(Temporary<'a>, Identity)>> {
    if current.is_some_and(|current| current.same_content(&source.1)) {
        return Ok(None);
    }
    let mut temporary = Temporary::new(bin, super::receipt::TEMP_PREFIX)?;
    let result = (|| {
        source.0.rewind().map_err(|source| Error::Io {
            action: "rewind bundled executable",
            source,
        })?;
        std::io::copy(&mut source.0, &mut temporary.file).map_err(|source| Error::Io {
            action: "stage executable",
            source,
        })?;
        temporary
            .file
            .set_permissions(std::fs::Permissions::from_mode(0o755))
            .and_then(|()| temporary.file.sync_all())
            .map_err(|source| Error::Io {
                action: "sync staged executable",
                source,
            })?;
        let identity = Identity::read(&mut temporary.file, &bin.path.join(&temporary.name), false)?;
        if !source.1.same_content(&identity)
            || Identity::read(&mut source.0, path, true)? != source.1
        {
            return Err(Error::UnsafePath(path.to_owned()));
        }
        Ok(identity)
    })();
    match result {
        Ok(identity) => Ok(Some((temporary, identity))),
        Err(error) => Err(temporary.failure(error)),
    }
}

pub(super) struct Staged<'a> {
    cli: Option<(Temporary<'a>, Identity)>,
    dashboard: Option<(Temporary<'a>, Identity)>,
}

impl Staged<'_> {
    pub(super) fn any(&self) -> bool {
        self.cli.is_some() || self.dashboard.is_some()
    }

    pub(super) fn receipt(&self, current: &Current) -> Receipt {
        let pending = |slot: &Option<(Temporary<'_>, Identity)>| {
            slot.as_ref().map(|(file, identity)| Pending {
                identity: identity.clone(),
                temporary: file.name.clone(),
            })
        };
        Receipt::pair(
            current.cli.clone(),
            pending(&self.cli),
            current.dashboard.clone(),
            pending(&self.dashboard),
        )
    }

    pub(super) fn retain_recorded(&mut self, receipt: Option<&Receipt>) {
        let Some(receipt) = receipt else {
            return;
        };
        for (stage, pending) in [
            (&mut self.cli, &receipt.pending),
            (&mut self.dashboard, &receipt.pending_dashboard),
        ] {
            if let Some((file, _)) = stage
                && pending
                    .as_ref()
                    .is_some_and(|pending| pending.temporary == file.name)
            {
                file.retain();
            }
        }
    }

    pub(super) fn failure(&mut self, mut error: Error) -> Error {
        for (file, _) in [&mut self.cli, &mut self.dashboard].into_iter().flatten() {
            error = file.failure(error);
        }
        error
    }

    pub(super) fn publish(
        &self,
        config: &Config,
        bin: &Directory,
        current: &mut Current,
    ) -> Result<()> {
        current.require(bin)?;
        for (name, staged, slot) in [
            (DASHBOARD, &self.dashboard, &mut current.dashboard),
            (CLI, &self.cli, &mut current.cli),
        ] {
            if let Some((file, identity)) = staged {
                require_identity(bin, name, slot.as_ref())?;
                require_identity(bin, &file.name, Some(identity))?;
                bin.rename(&file.name, name, slot.is_none())?;
                *slot = Some(identity.clone());
                if name == DASHBOARD {
                    config.checkpoint(super::Checkpoint::AfterDashboardRename)?;
                }
            }
        }
        config.checkpoint(super::Checkpoint::AfterRename)?;
        bin.sync()
    }
}

pub(super) fn observed_owned(
    bin: &Directory,
    name: &str,
    current: &Option<Identity>,
    pending: &Option<Pending>,
    uninstall: bool,
) -> Result<Option<Identity>> {
    // A legacy receipt conveys no ownership of a pre-existing companion.
    if uninstall && name == DASHBOARD && current.is_none() && pending.is_none() {
        return Ok(None);
    }
    let target = observe(bin, name)?;
    if target.is_some()
        && target.as_ref() != current.as_ref()
        && target.as_ref() != pending.as_ref().map(|pending| &pending.identity)
    {
        return Err(Error::ForeignFile(bin.path.join(name)));
    }
    if let Some(pending) = pending
        && let Some(temporary) = observe(bin, &pending.temporary)?
        && temporary != pending.identity
    {
        return Err(Error::ForeignFile(bin.path.join(&pending.temporary)));
    }
    Ok(target)
}
