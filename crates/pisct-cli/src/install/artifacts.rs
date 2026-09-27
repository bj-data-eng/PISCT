use super::filesystem::Directory;
use super::receipt::{
    Identity, Pending, Receipt, Temporary, observe, remove_exact, require_identity,
};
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
        if let Some(identity) = &self.dashboard {
            require_identity(bin, DASHBOARD, Some(identity))?;
        }
        Ok(())
    }

    pub(super) fn retire_dashboard(&mut self, config: &Config, bin: &Directory) -> Result<bool> {
        let Some(identity) = &self.dashboard else {
            return Ok(false);
        };
        // The receipt keeps this exact ownership until deletion is synced. A
        // failed unlink or sync remains recoverable by an unchanged retry.
        remove_exact(bin, DASHBOARD, identity)?;
        // Also commit an absence observed by remove_exact after an external
        // deletion; that helper only syncs when it performs the unlink itself.
        bin.sync()?;
        config.checkpoint(super::Checkpoint::AfterUnlink)?;
        self.dashboard = None;
        Ok(true)
    }
}

/// The source is inspected before staging, replacement or companion retirement.
/// Component identity/version belongs to package validation, not execution of a
/// potentially foreign destination by this installer.
pub(super) struct Source {
    cli: (File, Identity),
}

fn source(path: &Path) -> Result<(File, Identity)> {
    let mut file = rustix::fs::open(
        path,
        rustix::fs::OFlags::RDONLY
            | rustix::fs::OFlags::NOFOLLOW
            | rustix::fs::OFlags::NONBLOCK
            | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::empty(),
    )
    .map(File::from)
    .map_err(|source| Error::Io {
        action: "open bundled executable",
        source: source.into(),
    })?;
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

impl Source {
    pub(super) fn open(config: &Config) -> Result<Self> {
        Ok(Self {
            cli: source(&config.source)?,
        })
    }

    pub(super) fn stage<'a>(
        &mut self,
        config: &Config,
        bin: &'a Directory,
        current: &Current,
    ) -> Result<Staged<'a>> {
        let cli = stage(bin, &config.source, &mut self.cli, current.cli.as_ref())?;
        Ok(Staged { cli })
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
}

impl Staged<'_> {
    pub(super) fn any(&self) -> bool {
        self.cli.is_some()
    }

    pub(super) fn receipt(&self, current: &Current) -> Receipt {
        let pending = self.cli.as_ref().map(|(file, identity)| Pending {
            identity: identity.clone(),
            temporary: file.name.clone(),
        });
        Receipt::pair(
            current.cli.clone(),
            pending,
            current.dashboard.clone(),
            None,
        )
    }

    pub(super) fn retain_recorded(&mut self, receipt: Option<&Receipt>) {
        let Some(receipt) = receipt else {
            return;
        };
        if let Some((file, _)) = &mut self.cli
            && receipt
                .pending
                .as_ref()
                .is_some_and(|pending| pending.temporary == file.name)
        {
            file.retain();
        }
    }

    pub(super) fn failure(&mut self, error: Error) -> Error {
        match &mut self.cli {
            Some((file, _)) => file.failure(error),
            None => error,
        }
    }

    pub(super) fn publish(
        &self,
        config: &Config,
        bin: &Directory,
        current: &mut Current,
    ) -> Result<()> {
        current.require(bin)?;
        if let Some((file, identity)) = &self.cli {
            require_identity(bin, CLI, current.cli.as_ref())?;
            require_identity(bin, &file.name, Some(identity))?;
            bin.rename(&file.name, CLI, current.cli.is_none())?;
            current.cli = Some(identity.clone());
        }
        config.checkpoint(super::Checkpoint::AfterRename)?;
        bin.sync()
    }
}

pub(super) fn observed_owned(
    bin: &Directory,
    name: &str,
    current: &Option<Identity>,
    pending: &mut Option<Pending>,
) -> Result<Option<Identity>> {
    // The retired name is relevant only when a historical receipt owns it.
    if name == DASHBOARD && current.is_none() && pending.is_none() {
        return Ok(None);
    }
    let target = observe(bin, name)?;
    if let Some(target) = &target
        && !current
            .as_ref()
            .is_some_and(|old| target.matches_recorded(old))
        && !pending
            .as_ref()
            .is_some_and(|old| target.matches_recorded(&old.identity))
    {
        return Err(Error::ForeignFile(bin.path.join(name)));
    }
    if let Some(pending) = pending
        && let Some(temporary) = observe(bin, &pending.temporary)?
    {
        if !temporary.matches_recorded(&pending.identity) {
            return Err(Error::ForeignFile(bin.path.join(&pending.temporary)));
        }
        // Subsequent deletion must check the full identity observed now.
        pending.identity = temporary;
    }
    Ok(target)
}
