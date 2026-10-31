use super::filesystem::{self, Directory, error};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    os::windows::fs::MetadataExt,
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
};

const MAX_EXECUTABLE: u64 = 512 * 1024 * 1024;
const RECEIPT: &str = "ownership.json";
static NEXT: AtomicU64 = AtomicU64::new(0);

pub(super) fn name(kind: &str) -> String {
    format!(
        ".pisct-{kind}-{}-{}-{}.exe",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Identity {
    volume: u64,
    index: u64,
    size: u64,
    sha256: String,
}
impl Identity {
    pub(super) fn read(file: &mut File) -> Result<Self, String> {
        filesystem::regular(file)?;
        let before = file.metadata().map_err(error)?;
        let id = filesystem::identity(file)?;
        if before.len() > MAX_EXECUTABLE {
            return Err("installer executable exceeds size limit".into());
        }
        file.seek(SeekFrom::Start(0)).map_err(error)?;
        let mut digest = Sha256::new();
        let mut limited = (&mut *file).take(before.len() + 1);
        let mut buffer = [0u8; 65536];
        loop {
            let count = limited.read(&mut buffer).map_err(error)?;
            if count == 0 {
                break;
            }
            digest.update(&buffer[..count]);
        }
        filesystem::regular(file)?;
        let after = file.metadata().map_err(error)?;
        if id != filesystem::identity(file)?
            || before.len() != after.len()
            || before.last_write_time() != after.last_write_time()
        {
            return Err("executable changed while checking its identity".into());
        }
        Ok(Self {
            volume: id.0,
            index: id.1,
            size: after.len(),
            sha256: digest
                .finalize()
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect(),
        })
    }
    pub(super) fn same_content(&self, other: &Self) -> bool {
        self.size == other.size && self.sha256 == other.sha256
    }
    fn validate(&self) -> Result<(), String> {
        if self.index == 0
            || self.size > MAX_EXECUTABLE
            || self.sha256.len() != 64
            || !self
                .sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err("invalid Windows executable identity in ownership.json".into());
        }
        Ok(())
    }
}

pub(super) fn observe(path: &Path, owned: bool) -> Result<Option<Identity>, String> {
    match fs::symlink_metadata(path) {
        Err(failure) if failure.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(failure) => return Err(error(failure)),
        Ok(_) => (),
    }
    let mut file = filesystem::open(path, false)?;
    if owned {
        filesystem::controlled(&file)?;
    }
    Identity::read(&mut file).map(Some)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Artifact {
    pub(super) name: String,
    pub(super) identity: Identity,
}
impl Artifact {
    fn validate(&self, kind: &str) -> Result<(), String> {
        if !self.name.starts_with(&format!(".pisct-{kind}-"))
            || !self.name.ends_with(".exe")
            || self.name.len() > 160
            || !self
                .name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b))
        {
            return Err("invalid retained installer name in ownership.json".into());
        }
        self.identity.validate()
    }
    pub(super) fn require(&self, directory: &Directory) -> Result<(), String> {
        directory.verify()?;
        if observe(&directory.path.join(&self.name), true)?.as_ref() != Some(&self.identity) {
            return Err(format!("retained installer file changed: {}", self.name));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "camelCase", deny_unknown_fields)]
pub(super) enum Pending {
    Install {
        stage: Artifact,
        #[serde(deserialize_with = "required")]
        previous: Option<Artifact>,
    },
    Uninstall {
        previous: Artifact,
    },
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Receipt {
    schema_version: u8,
    #[serde(deserialize_with = "required")]
    pub(super) current: Option<Identity>,
    #[serde(deserialize_with = "required")]
    pub(super) pending: Option<Pending>,
    pub(super) retired: Vec<Artifact>,
}
fn required<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Option<T>, D::Error> {
    Option::<T>::deserialize(d)
}
impl Default for Receipt {
    fn default() -> Self {
        Self {
            schema_version: 1,
            current: None,
            pending: None,
            retired: Vec::new(),
        }
    }
}
impl Receipt {
    fn validate(&self) -> Result<(), String> {
        if self.schema_version != 1 || self.retired.len() > 32 {
            return Err("unsupported Windows ownership.json schema or retained inventory".into());
        }
        if let Some(current) = &self.current {
            current.validate()?;
        }
        let mut names = BTreeSet::new();
        for artifact in &self.retired {
            artifact.validate("retired")?;
            if !names.insert(&artifact.name) {
                return Err("duplicate retained installer name".into());
            }
        }
        if let Some(pending) = &self.pending {
            let previous = match pending {
                Pending::Install { stage, previous } => {
                    stage.validate("install")?;
                    if !names.insert(&stage.name) {
                        return Err("duplicate staged installer name".into());
                    }
                    previous.as_ref()
                }
                Pending::Uninstall { previous } => Some(previous),
            };
            if previous.map(|p| &p.identity) != self.current.as_ref() {
                return Err("pending executable ownership does not match current identity".into());
            }
            if let Some(previous) = previous {
                previous.validate("retired")?;
                if !names.insert(&previous.name) {
                    return Err("duplicate retired installer name".into());
                }
            }
        }
        Ok(())
    }
    fn empty(&self) -> bool {
        self.current.is_none() && self.pending.is_none() && self.retired.is_empty()
    }
}

pub(super) struct Store {
    pub(super) directory: Directory,
    pub(super) receipt: Receipt,
    identity: Option<Identity>,
}
impl Store {
    pub(super) fn load(directory: Directory) -> Result<Self, String> {
        let path = directory.path.join(RECEIPT);
        match fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.len() > 16384 => {
                return Err("ownership.json exceeds its size limit".into());
            }
            Ok(_) => (),
            Err(failure) if failure.kind() == std::io::ErrorKind::NotFound => (),
            Err(failure) => return Err(error(failure)),
        }
        let identity = observe(&path, true)?;
        let receipt = if identity.is_some() {
            if fs::metadata(&path).map_err(error)?.len() > 16384 {
                return Err("ownership.json exceeds its size limit".into());
            }
            let value: Receipt =
                serde_json::from_slice(&fs::read(&path).map_err(error)?).map_err(error)?;
            value.validate()?;
            value
        } else {
            Receipt::default()
        };
        Ok(Self {
            directory,
            receipt,
            identity,
        })
    }
    pub(super) fn save(&mut self) -> Result<(), String> {
        self.receipt.validate()?;
        self.directory.verify()?;
        let path = self.directory.path.join(RECEIPT);
        if observe(&path, true)? != self.identity {
            return Err("ownership.json changed identity".into());
        }
        if self.receipt.empty() {
            if self.identity.is_some() {
                fs::remove_file(&path).map_err(error)?;
                self.identity = None;
            }
            return filesystem::sync_directory(&self.directory.path);
        }
        let temporary = self.directory.path.join(name("receipt"));
        let mut file = filesystem::create_file(&temporary)?;
        let bytes = serde_json::to_vec(&self.receipt).map_err(error)?;
        file.write_all(&bytes)
            .and_then(|()| file.sync_all())
            .map_err(error)?;
        drop(file);
        // Only the exact receipt observed under the stable installation lock is
        // replaced. Native executable publication uses no-clobber moves instead.
        if observe(&path, true)? != self.identity {
            return Err("ownership.json changed before publication".into());
        }
        fs::rename(&temporary, &path).map_err(error)?;
        self.identity = observe(&path, true)?;
        filesystem::sync_directory(&self.directory.path)
    }
}
