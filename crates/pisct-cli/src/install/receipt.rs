use super::filesystem::{Directory, check_regular};
use super::{Error, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::unix::fs::MetadataExt;
use std::path::Path;

pub(super) const RECEIPT: &str = "ownership.json";
pub(super) const TEMP_PREFIX: &str = ".pisct-install-";
const MAX_RECEIPT: u64 = 4096;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Identity {
    device: u64,
    inode: u64,
    size: u64,
    sha256: String,
}

impl Identity {
    pub(super) fn read(file: &mut File, path: &Path, source: bool) -> Result<Self> {
        let before = check_regular(file, path, source)?;
        file.seek(SeekFrom::Start(0)).map_err(|source| Error::Io {
            action: "rewind executable",
            source,
        })?;
        let mut digest = Sha256::new();
        let mut buffer = [0u8; 65536];
        let mut limited = file.take(before.len().saturating_add(1));
        loop {
            let count = limited.read(&mut buffer).map_err(|source| Error::Io {
                action: "hash executable",
                source,
            })?;
            if count == 0 {
                break;
            }
            digest.update(&buffer[..count]);
        }
        let after = check_regular(limited.into_inner(), path, source)?;
        if before.dev() != after.dev()
            || before.ino() != after.ino()
            || before.len() != after.len()
            || before.mtime() != after.mtime()
            || before.mtime_nsec() != after.mtime_nsec()
            || before.ctime() != after.ctime()
            || before.ctime_nsec() != after.ctime_nsec()
        {
            return Err(Error::UnsafePath(path.to_owned()));
        }
        let hash = digest.finalize();
        let sha256: String = hash
            .iter()
            .flat_map(|byte| {
                const HEX: &[u8; 16] = b"0123456789abcdef";
                [
                    char::from(HEX[usize::from(byte >> 4)]),
                    char::from(HEX[usize::from(byte & 15)]),
                ]
            })
            .collect();
        Ok(Self {
            device: after.dev(),
            inode: after.ino(),
            size: after.len(),
            sha256,
        })
    }

    pub(super) fn same_content(&self, other: &Self) -> bool {
        self.size == other.size && self.sha256 == other.sha256
    }

    /// Device numbers can change between mounts. Use this only to admit saved
    /// ownership; retain full equality for identities observed in this process.
    pub(super) fn matches_recorded(&self, recorded: &Self) -> bool {
        self.inode == recorded.inode && self.same_content(recorded)
    }

    fn validate(&self) -> Result<()> {
        if self.inode == 0
            || self.sha256.len() != 64
            || !self
                .sha256
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            return Err(Error::InvalidReceipt);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Pending {
    pub(super) identity: Identity,
    pub(super) temporary: String,
}

#[derive(Clone, Debug, Serialize)]
pub(super) struct Receipt {
    version: u8,
    pub(super) current: Option<Identity>,
    pub(super) pending: Option<Pending>,
    pub(super) dashboard: Option<Identity>,
    pub(super) pending_dashboard: Option<Pending>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PairReceipt {
    version: u8,
    #[serde(deserialize_with = "required_option")]
    current: Option<Identity>,
    #[serde(deserialize_with = "required_option")]
    pending: Option<Pending>,
    #[serde(deserialize_with = "required_option")]
    dashboard: Option<Identity>,
    #[serde(deserialize_with = "required_option")]
    pending_dashboard: Option<Pending>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LegacyReceipt {
    version: u8,
    #[serde(deserialize_with = "required_option")]
    current: Option<Identity>,
    #[serde(deserialize_with = "required_option")]
    pending: Option<Pending>,
}

impl<'de> Deserialize<'de> for Receipt {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Wire {
            Pair(PairReceipt),
            Legacy(LegacyReceipt),
        }
        let receipt = match Wire::deserialize(deserializer)? {
            Wire::Pair(wire) if wire.version == 2 => Self::pair(
                wire.current,
                wire.pending,
                wire.dashboard,
                wire.pending_dashboard,
            ),
            Wire::Legacy(wire) if wire.version == 1 => {
                Self::pair(wire.current, wire.pending, None, None)
            }
            _ => return Err(serde::de::Error::custom("unsupported ownership record")),
        };
        receipt.validate().map_err(serde::de::Error::custom)?;
        Ok(receipt)
    }
}

fn required_option<'de, D, T>(deserializer: D) -> std::result::Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer)
}

impl Receipt {
    pub(super) fn pair(
        current: Option<Identity>,
        pending: Option<Pending>,
        dashboard: Option<Identity>,
        pending_dashboard: Option<Pending>,
    ) -> Self {
        Self {
            version: 2,
            current,
            pending,
            dashboard,
            pending_dashboard,
        }
    }

    fn validate(&self) -> Result<()> {
        if self.version != 2
            || (self.current.is_none()
                && self.pending.is_none()
                && self.dashboard.is_none()
                && self.pending_dashboard.is_none())
        {
            return Err(Error::InvalidReceipt);
        }
        for identity in [&self.current, &self.dashboard].into_iter().flatten() {
            identity.validate()?;
        }
        if self
            .pending
            .as_ref()
            .zip(self.pending_dashboard.as_ref())
            .is_some_and(|(cli, dashboard)| cli.temporary == dashboard.temporary)
        {
            return Err(Error::InvalidReceipt);
        }
        for pending in [&self.pending, &self.pending_dashboard]
            .into_iter()
            .flatten()
        {
            pending.identity.validate()?;
            let Some(suffix) = pending.temporary.strip_prefix(TEMP_PREFIX) else {
                return Err(Error::InvalidReceipt);
            };
            if suffix.len() != 56
                || !suffix
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
            {
                return Err(Error::InvalidReceipt);
            }
        }
        Ok(())
    }
}

pub(super) struct StoredReceipt {
    pub(super) receipt: Option<Receipt>,
    identity: Option<Identity>,
    #[cfg(test)]
    pub(super) interrupt_before_publish: bool,
}

impl StoredReceipt {
    pub(super) fn load(directory: &Directory) -> Result<Self> {
        let Some(mut file) = directory.open_file(RECEIPT, false)? else {
            return Ok(Self {
                receipt: None,
                identity: None,
                #[cfg(test)]
                interrupt_before_publish: false,
            });
        };
        let metadata = file.metadata().map_err(|source| Error::Io {
            action: "inspect ownership record",
            source,
        })?;
        if metadata.len() > MAX_RECEIPT || metadata.mode() & 0o077 != 0 {
            return Err(Error::InvalidReceipt);
        }
        let identity = Identity::read(&mut file, &directory.path.join(RECEIPT), false)?;
        file.rewind().map_err(|source| Error::Io {
            action: "rewind ownership record",
            source,
        })?;
        let mut bytes = Vec::new();
        file.take(MAX_RECEIPT + 1)
            .read_to_end(&mut bytes)
            .map_err(|source| Error::Io {
                action: "read ownership record",
                source,
            })?;
        if bytes.len() as u64 > MAX_RECEIPT {
            return Err(Error::InvalidReceipt);
        }
        let receipt: Receipt = serde_json::from_slice(&bytes).map_err(|_| Error::InvalidReceipt)?;
        receipt.validate()?;
        require_identity(directory, RECEIPT, Some(&identity))?;
        Ok(Self {
            receipt: Some(receipt),
            identity: Some(identity),
            #[cfg(test)]
            interrupt_before_publish: false,
        })
    }

    pub(super) fn store(&mut self, directory: &Directory, receipt: Option<Receipt>) -> Result<()> {
        require_identity(directory, RECEIPT, self.identity.as_ref())?;
        let Some(receipt) = receipt else {
            if self.identity.is_some() {
                directory.unlink(RECEIPT)?;
                directory.sync()?;
            }
            self.identity = None;
            self.receipt = None;
            return Ok(());
        };
        receipt.validate()?;
        let bytes = serde_json::to_vec(&receipt).map_err(|_| Error::InvalidReceipt)?;
        if bytes.len() as u64 > MAX_RECEIPT {
            return Err(Error::InvalidReceipt);
        }
        let mut temporary = Temporary::new(directory, ".pisct-record-")?;
        let publication = (|| {
            temporary
                .file
                .write_all(&bytes)
                .and_then(|()| temporary.file.sync_all())
                .map_err(|source| Error::Io {
                    action: "write ownership record",
                    source,
                })?;
            let identity = Identity::read(
                &mut temporary.file,
                &directory.path.join(&temporary.name),
                false,
            )?;
            #[cfg(test)]
            if self.interrupt_before_publish {
                return Err(Error::Interrupted(super::Checkpoint::BeforeRecordPublish));
            }
            require_identity(directory, RECEIPT, self.identity.as_ref())?;
            require_identity(directory, &temporary.name, Some(&identity))?;
            directory.rename(&temporary.name, RECEIPT, self.identity.is_none())?;
            Ok(identity)
        })();
        let identity = match publication {
            Ok(identity) => {
                temporary.retain();
                identity
            }
            Err(error) => return Err(temporary.failure(error)),
        };
        self.identity = Some(identity);
        self.receipt = Some(receipt);
        directory.sync()
    }
}

/// Owns exactly one newly created open file. Failed operations report cleanup
/// failures; Drop is a final fallback for unwinding. After durable journaling the
/// receipt owns cleanup instead. A process kill before journaling can leave an
/// unrecorded file, which a later invocation must preserve rather than guess at.
pub(super) struct Temporary<'a> {
    directory: &'a Directory,
    pub(super) name: String,
    pub(super) file: File,
    retained: bool,
}

impl<'a> Temporary<'a> {
    pub(super) fn new(directory: &'a Directory, prefix: &str) -> Result<Self> {
        let (name, file) = directory.temporary(prefix)?;
        Ok(Self {
            directory,
            name,
            file,
            retained: false,
        })
    }

    pub(super) fn retain(&mut self) {
        self.retained = true;
    }

    fn cleanup(&mut self) -> Result<()> {
        if self.retained {
            return Ok(());
        }
        self.retained = true;
        if self.directory.open_file(&self.name, false)?.is_none() {
            return Ok(());
        }
        let identity =
            Identity::read(&mut self.file, &self.directory.path.join(&self.name), false)?;
        remove_exact(self.directory, &self.name, &identity)
    }

    pub(super) fn failure(&mut self, operation: Error) -> Error {
        match self.cleanup() {
            Ok(()) => operation,
            Err(cleanup) => Error::Cleanup {
                operation: Box::new(operation),
                cleanup: Box::new(cleanup),
            },
        }
    }
}

impl Drop for Temporary<'_> {
    fn drop(&mut self) {
        if let Err(error) = self.cleanup() {
            let _ = writeln!(
                std::io::stderr().lock(),
                "pisct installer temporary cleanup failed: {error}"
            );
        }
    }
}

pub(super) fn observe(directory: &Directory, name: &str) -> Result<Option<Identity>> {
    directory
        .open_file(name, false)?
        .map(|mut file| Identity::read(&mut file, &directory.path.join(name), false))
        .transpose()
}

pub(super) fn require_identity(
    directory: &Directory,
    name: &str,
    expected: Option<&Identity>,
) -> Result<()> {
    if observe(directory, name)?.as_ref() != expected {
        return Err(Error::ForeignFile(directory.path.join(name)));
    }
    Ok(())
}

pub(super) fn remove_exact(directory: &Directory, name: &str, identity: &Identity) -> Result<()> {
    if observe(directory, name)?.is_none() {
        return Ok(());
    }
    require_identity(directory, name, Some(identity))?;
    directory.unlink(name)?;
    directory.sync()
}
