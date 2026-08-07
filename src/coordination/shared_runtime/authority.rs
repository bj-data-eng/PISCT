use std::{
    fmt,
    fs::{self, TryLockError},
    io::{self, Read, Seek, Write},
    net::SocketAddr,
    path::{Path, PathBuf},
};

#[cfg(any(test, windows))]
use std::path::Component;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{RUNTIME_SCHEMA, SharedRuntimeError};
use crate::coordination::sha256;

pub(super) const MAX_LEASE_BYTES: u64 = 36;
pub(super) const MAX_RECORD_BYTES: u64 = 4096;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RuntimeIdentity(String);

impl RuntimeIdentity {
    pub(super) fn for_database(database: &Path) -> Self {
        Self(sha256::digest_hex(database.as_os_str().as_encoded_bytes()))
    }

    fn parse(value: String) -> Result<Self, SharedRuntimeError> {
        let Some(digest) = value.strip_prefix("sha256:") else {
            return Err(SharedRuntimeError::InvalidRecord(
                "runtime identity is not canonical".into(),
            ));
        };
        if digest.len() != 64 || !digest.bytes().all(is_lower_hex) {
            return Err(SharedRuntimeError::InvalidRecord(
                "runtime identity is not canonical".into(),
            ));
        }
        Ok(Self(value))
    }

    pub(super) fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct RuntimeGeneration(pub(super) Uuid);

impl RuntimeGeneration {
    pub(super) fn new() -> Self {
        Self(Uuid::now_v7())
    }

    pub(super) fn parse(value: &str) -> Result<Self, SharedRuntimeError> {
        let generation = Uuid::parse_str(value).map_err(|_| {
            SharedRuntimeError::InvalidRecord("runtime generation is not a UUID".into())
        })?;
        if generation.hyphenated().to_string() != value {
            return Err(SharedRuntimeError::InvalidRecord(
                "runtime generation is not canonical".into(),
            ));
        }
        if generation.get_version_num() != 7 {
            return Err(SharedRuntimeError::InvalidRecord(
                "runtime generation UUID version is unsupported".into(),
            ));
        }
        Ok(Self(generation))
    }

    pub(super) fn to_text(self) -> String {
        self.0.hyphenated().to_string()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct RuntimeSecret(String);

impl RuntimeSecret {
    fn generate() -> Self {
        Self(format!(
            "{}{}",
            Uuid::now_v7().simple(),
            Uuid::now_v7().simple()
        ))
    }

    fn parse(value: String) -> Result<Self, SharedRuntimeError> {
        if value.len() != 64 || !value.bytes().all(is_lower_hex) {
            return Err(SharedRuntimeError::InvalidRecord(
                "runtime token is not canonical".into(),
            ));
        }
        Ok(Self(value))
    }

    pub(super) fn as_str(&self) -> &str {
        &self.0
    }

    fn into_text(self) -> String {
        self.0
    }
}

impl fmt::Debug for RuntimeSecret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("RuntimeSecret(REDACTED)")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct LoopbackEndpoint(SocketAddr);

impl LoopbackEndpoint {
    pub(super) fn from_bound(address: SocketAddr) -> Result<Self, SharedRuntimeError> {
        if !address.ip().is_loopback() || address.port() == 0 {
            return Err(SharedRuntimeError::InvalidRecord(
                "runtime endpoint is not a bound loopback address".into(),
            ));
        }
        Ok(Self(address))
    }

    fn parse(value: &str) -> Result<Self, SharedRuntimeError> {
        let endpoint = value
            .parse::<SocketAddr>()
            .map_err(|_| SharedRuntimeError::InvalidRecord("runtime endpoint is invalid".into()))?;
        let endpoint = Self::from_bound(endpoint)?;
        if endpoint.to_text() != value {
            return Err(SharedRuntimeError::InvalidRecord(
                "runtime endpoint is not canonical".into(),
            ));
        }
        Ok(endpoint)
    }

    pub(super) fn address(self) -> SocketAddr {
        self.0
    }

    fn to_text(self) -> String {
        self.0.to_string()
    }
}

const fn is_lower_hex(byte: u8) -> bool {
    byte.is_ascii_digit() || matches!(byte, b'a'..=b'f')
}

#[derive(Debug, Clone)]
pub(super) struct RuntimePaths {
    pub(super) lease: PathBuf,
    pub(super) record: PathBuf,
}

impl RuntimePaths {
    pub(super) fn for_database(database: &Path) -> Self {
        Self {
            lease: sidecar(database, ".runtime.lock"),
            record: sidecar(database, ".runtime.json"),
        }
    }
}

fn sidecar(database: &Path, suffix: &str) -> PathBuf {
    let mut value = database.as_os_str().to_os_string();
    value.push(suffix);
    PathBuf::from(value)
}

#[derive(Debug)]
pub(in crate::coordination) struct RuntimeLease {
    pub(super) paths: RuntimePaths,
    pub(super) generation: RuntimeGeneration,
    pub(super) _file: fs::File,
}

#[derive(Debug)]
pub(super) enum LeaseAcquisition {
    Absent,
    Held,
    Acquired(CheckedLeaseOwner),
}

#[derive(Debug)]
pub(super) struct CheckedLeaseOwner {
    paths: RuntimePaths,
    file: fs::File,
}

impl CheckedLeaseOwner {
    pub(super) fn acquire_existing(
        paths: &RuntimePaths,
    ) -> Result<LeaseAcquisition, SharedRuntimeError> {
        let path_metadata = match inspect_lease_path(&paths.lease) {
            Ok(metadata) => metadata,
            Err(SharedRuntimeError::Io(error))
                if matches!(
                    error.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
                ) =>
            {
                return Ok(LeaseAcquisition::Absent);
            }
            Err(error) => return Err(error),
        };
        let mut options = fs::OpenOptions::new();
        options.read(true).write(true);
        let file = match options.open(&paths.lease) {
            Ok(file) => file,
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
                ) =>
            {
                return Ok(LeaseAcquisition::Absent);
            }
            Err(error) => return Err(error.into()),
        };
        let mut owner = Self {
            paths: paths.clone(),
            file,
        };
        owner.validate_descriptor_path(Some(&path_metadata))?;
        match owner.file.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Ok(LeaseAcquisition::Held),
            Err(TryLockError::Error(error)) => return Err(error.into()),
        }
        owner.validate_descriptor_path(None)?;
        owner.validate_existing_content()?;
        Ok(LeaseAcquisition::Acquired(owner))
    }

    fn acquire_or_create(paths: &RuntimePaths) -> Result<LeaseAcquisition, SharedRuntimeError> {
        for _ in 0..3 {
            match create_new_lease(&paths.lease) {
                Ok(file) => {
                    let mut owner = Self {
                        paths: paths.clone(),
                        file,
                    };
                    owner.validate_descriptor_path(None)?;
                    match owner.file.try_lock() {
                        Ok(()) => {}
                        Err(TryLockError::WouldBlock) => {
                            return Ok(LeaseAcquisition::Held);
                        }
                        Err(TryLockError::Error(error)) => return Err(error.into()),
                    }
                    owner.validate_descriptor_path(None)?;
                    owner.validate_existing_content()?;
                    return Ok(LeaseAcquisition::Acquired(owner));
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    let existing = Self::acquire_existing(paths)?;
                    if !matches!(existing, LeaseAcquisition::Absent) {
                        return Ok(existing);
                    }
                }
                Err(error) => return Err(error.into()),
            }
        }
        Err(SharedRuntimeError::Unavailable(
            "runtime lease path did not stabilize during acquisition".into(),
        ))
    }

    fn validate_descriptor_path(
        &self,
        prior_path_metadata: Option<&fs::Metadata>,
    ) -> Result<(), SharedRuntimeError> {
        validate_lease_descriptor_path(&self.file, &self.paths.lease, prior_path_metadata)
    }

    fn validate_existing_content(&mut self) -> Result<(), SharedRuntimeError> {
        let _ = read_lease_generation(&mut self.file)?;
        Ok(())
    }

    pub(super) fn claim(mut self) -> Result<RuntimeLease, SharedRuntimeError> {
        self.validate_descriptor_path(None)?;
        self.validate_existing_content()?;
        self.validate_descriptor_path(None)?;
        let generation = RuntimeGeneration::new();
        self.file.set_len(0)?;
        self.file.rewind()?;
        self.file.write_all(generation.to_text().as_bytes())?;
        self.file.sync_all()?;
        Ok(RuntimeLease {
            paths: self.paths,
            generation,
            _file: self.file,
        })
    }
}

impl RuntimeLease {
    pub(super) fn acquire(paths: &RuntimePaths) -> Result<Option<Self>, SharedRuntimeError> {
        match CheckedLeaseOwner::acquire_or_create(paths)? {
            LeaseAcquisition::Absent => Err(SharedRuntimeError::Unavailable(
                "runtime lease path disappeared during acquisition".into(),
            )),
            LeaseAcquisition::Held => Ok(None),
            LeaseAcquisition::Acquired(owner) => owner.claim().map(Some),
        }
    }

    pub(super) fn validate_for_publication(&self) -> Result<(), SharedRuntimeError> {
        validate_lease_descriptor_path(&self._file, &self.paths.lease, None)?;
        let mut file = self._file.try_clone()?;
        if read_lease_generation(&mut file)? != Some(self.generation) {
            return Err(SharedRuntimeError::InvalidRecord(
                "runtime lease generation changed before publication".into(),
            ));
        }
        validate_lease_descriptor_path(&self._file, &self.paths.lease, None)
    }

    #[cfg(test)]
    pub(super) fn cleanup_record_with_checkpoint<F>(
        &self,
        checkpoint: F,
    ) -> Result<(), SharedRuntimeError>
    where
        F: FnOnce(&Path),
    {
        self.cleanup_record_with_checkpoint_impl(checkpoint)
    }

    fn cleanup_record_with_checkpoint_impl<F>(
        &self,
        checkpoint: F,
    ) -> Result<(), SharedRuntimeError>
    where
        F: FnOnce(&Path),
    {
        if lease_generation(&self.paths.lease) != Some(self.generation) {
            return Ok(());
        }
        let Some((record, file)) =
            read_record_descriptor_with_checkpoint_impl(&self.paths.record, |_| {})?
        else {
            return Ok(());
        };
        if RuntimeGeneration::parse(&record.generation).ok() != Some(self.generation) {
            return Ok(());
        }
        remove_record_path_if_descriptor_matches_with_checkpoint(
            &file,
            &self.paths.record,
            checkpoint,
        )
    }
}

impl Drop for RuntimeLease {
    fn drop(&mut self) {
        let _ = self.cleanup_record_with_checkpoint_impl(|_| {});
        let _ = self._file.unlock();
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RuntimeRecord {
    pub(super) schema: u32,
    pub(super) identity: String,
    pub(super) generation: String,
    pub(super) endpoint: String,
    pub(super) token: String,
    pub(super) process_id: u32,
}

impl RuntimeRecord {
    pub(super) fn new(
        identity: &RuntimeIdentity,
        generation: RuntimeGeneration,
        endpoint: LoopbackEndpoint,
    ) -> Self {
        Self {
            schema: RUNTIME_SCHEMA,
            identity: identity.as_str().to_owned(),
            generation: generation.to_text(),
            endpoint: endpoint.to_text(),
            token: RuntimeSecret::generate().into_text(),
            process_id: std::process::id(),
        }
    }

    pub(super) fn validate(
        &self,
        expected_identity: &RuntimeIdentity,
        active_generation: RuntimeGeneration,
    ) -> Result<ValidatedRuntimeRecord, SharedRuntimeError> {
        if self.schema != RUNTIME_SCHEMA {
            return Err(SharedRuntimeError::InvalidRecord(
                "runtime schema is unsupported".into(),
            ));
        }
        let identity = RuntimeIdentity::parse(self.identity.clone())?;
        if identity != *expected_identity {
            return Err(SharedRuntimeError::InvalidRecord(
                "runtime identity does not match the selected database".into(),
            ));
        }
        let generation = RuntimeGeneration::parse(&self.generation)?;
        if generation != active_generation {
            return Err(SharedRuntimeError::InvalidRecord(
                "runtime generation is stale".into(),
            ));
        }
        let token = RuntimeSecret::parse(self.token.clone())?;
        if self.process_id == 0 {
            return Err(SharedRuntimeError::InvalidRecord(
                "runtime process id is invalid".into(),
            ));
        }
        let endpoint = LoopbackEndpoint::parse(&self.endpoint)?;
        Ok(ValidatedRuntimeRecord {
            generation,
            endpoint,
            token,
        })
    }

    pub(super) fn publish(&self, paths: &RuntimePaths) -> Result<(), SharedRuntimeError> {
        self.publish_with_checkpoint_impl(paths, |_, _, _| {})
    }

    #[cfg(test)]
    pub(super) fn publish_with_checkpoint<F>(
        &self,
        paths: &RuntimePaths,
        checkpoint: F,
    ) -> Result<(), SharedRuntimeError>
    where
        F: FnMut(RecordPublicationCheckpoint, &Path, &Path),
    {
        let mut checkpoint = checkpoint;
        self.publish_with_checkpoint_impl(paths, |at, temporary, final_path| {
            checkpoint(at.into(), temporary, final_path);
        })
    }

    fn publish_with_checkpoint_impl<F>(
        &self,
        paths: &RuntimePaths,
        mut checkpoint: F,
    ) -> Result<(), SharedRuntimeError>
    where
        F: FnMut(RecordPublicationPhase, &Path, &Path),
    {
        let temporary = sidecar(&paths.record, &format!(".{}.tmp", self.generation));
        let mut file = secure_create_new(&temporary)?;
        let result = (|| {
            validate_record_descriptor_path(&file, &temporary, None)?;
            serde_json::to_writer(&mut file, self)?;
            file.write_all(b"\n")?;
            file.sync_all()?;
            validate_record_descriptor_path(&file, &temporary, None)?;
            checkpoint(
                RecordPublicationPhase::TemporaryValidated,
                &temporary,
                &paths.record,
            );
            validate_record_descriptor_path(&file, &temporary, None)?;
            remove_record_predecessor(&paths.record, &temporary, &mut checkpoint)?;
            checkpoint(
                RecordPublicationPhase::PreFinalInstall,
                &temporary,
                &paths.record,
            );
            install_record_no_replace(&file, &temporary, &paths.record)?;
            checkpoint(
                RecordPublicationPhase::FinalRenamed,
                &temporary,
                &paths.record,
            );
            validate_record_descriptor_path(&file, &paths.record, None)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = remove_record_path_if_descriptor_matches(&file, &temporary).or_else(|_| {
                remove_record_path_if_descriptor_matches_with_link_count(
                    &file,
                    &temporary,
                    2,
                    |_| {},
                )
            });
        }
        result
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RecordPublicationPhase {
    TemporaryValidated,
    PredecessorValidated,
    PredecessorRemoval,
    PreFinalInstall,
    FinalRenamed,
}

#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RecordPublicationCheckpoint {
    TemporaryValidated,
    PredecessorValidated,
    PredecessorRemoval,
    PreFinalInstall,
    FinalRenamed,
}

#[cfg(test)]
impl From<RecordPublicationPhase> for RecordPublicationCheckpoint {
    fn from(value: RecordPublicationPhase) -> Self {
        match value {
            RecordPublicationPhase::TemporaryValidated => Self::TemporaryValidated,
            RecordPublicationPhase::PredecessorValidated => Self::PredecessorValidated,
            RecordPublicationPhase::PredecessorRemoval => Self::PredecessorRemoval,
            RecordPublicationPhase::PreFinalInstall => Self::PreFinalInstall,
            RecordPublicationPhase::FinalRenamed => Self::FinalRenamed,
        }
    }
}

#[derive(Debug)]
pub(super) struct ValidatedRuntimeRecord {
    pub(super) generation: RuntimeGeneration,
    pub(super) endpoint: LoopbackEndpoint,
    pub(super) token: RuntimeSecret,
}

pub(super) fn normalize_database_path(path: &Path) -> Result<PathBuf, SharedRuntimeError> {
    if path == Path::new(":memory:") {
        return Err(SharedRuntimeError::InvalidConfiguration(
            "shared plugin runtime requires a file-backed database".into(),
        ));
    }
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    match fs::symlink_metadata(&absolute) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() {
                return Err(SharedRuntimeError::InvalidConfiguration(
                    "database path must not be a symbolic link".into(),
                ));
            }
            if !metadata.is_file() {
                return Err(SharedRuntimeError::InvalidConfiguration(
                    "database path must identify a regular file".into(),
                ));
            }
            require_single_database_link(&absolute, &metadata)?;
            return absolute.canonicalize().map_err(Into::into);
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let parent = absolute.parent().ok_or_else(|| {
        SharedRuntimeError::InvalidConfiguration("database path has no parent directory".into())
    })?;
    fs::create_dir_all(parent)?;
    let canonical_parent = parent.canonicalize()?;
    let file_name = absolute.file_name().ok_or_else(|| {
        SharedRuntimeError::InvalidConfiguration("database path has no file name".into())
    })?;
    Ok(canonical_parent.join(file_name))
}

#[cfg(any(test, windows))]
pub(super) fn require_strict_normalized_descendant(
    database: &Path,
    user_local: &Path,
) -> Result<(), SharedRuntimeError> {
    let is_normalized = |path: &Path| {
        path.is_absolute()
            && !path
                .components()
                .any(|component| matches!(component, Component::CurDir | Component::ParentDir))
    };
    let descendant = database
        .strip_prefix(user_local)
        .ok()
        .is_some_and(|relative| !relative.as_os_str().is_empty());
    if !is_normalized(database) || !is_normalized(user_local) || !descendant {
        return Err(SharedRuntimeError::InvalidConfiguration(
            "database path must be a strict normalized descendant of LOCALAPPDATA".into(),
        ));
    }
    Ok(())
}

#[cfg(windows)]
pub(super) fn normalize_database_candidate_path(
    path: &Path,
) -> Result<PathBuf, SharedRuntimeError> {
    if path == Path::new(":memory:") {
        return Err(SharedRuntimeError::InvalidConfiguration(
            "shared plugin runtime requires a file-backed database".into(),
        ));
    }
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    match fs::symlink_metadata(&absolute) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() {
                return Err(SharedRuntimeError::InvalidConfiguration(
                    "database path must not be a symbolic link".into(),
                ));
            }
            if !metadata.is_file() {
                return Err(SharedRuntimeError::InvalidConfiguration(
                    "database path must identify a regular file".into(),
                ));
            }
            absolute.canonicalize().map_err(Into::into)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            normalize_missing_database_candidate(&absolute)
        }
        Err(error) => Err(error.into()),
    }
}

#[cfg(windows)]
fn normalize_missing_database_candidate(path: &Path) -> Result<PathBuf, SharedRuntimeError> {
    let mut ancestor = path;
    let mut missing = Vec::new();
    loop {
        match ancestor.canonicalize() {
            Ok(mut normalized) => {
                for component in missing.iter().rev() {
                    normalized.push(component);
                }
                return Ok(normalized);
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                let component = ancestor.file_name().ok_or_else(|| {
                    SharedRuntimeError::InvalidConfiguration(
                        "database path has no existing ancestor".into(),
                    )
                })?;
                missing.push(component.to_os_string());
                ancestor = ancestor.parent().ok_or_else(|| {
                    SharedRuntimeError::InvalidConfiguration(
                        "database path has no existing ancestor".into(),
                    )
                })?;
            }
            Err(error) => return Err(error.into()),
        }
    }
}

#[cfg(windows)]
pub(super) fn validate_windows_user_local_database(
    database: &Path,
    local_app_data: Option<&std::ffi::OsStr>,
) -> Result<(), SharedRuntimeError> {
    let local_app_data = local_app_data.ok_or_else(|| {
        SharedRuntimeError::InvalidConfiguration(
            "LOCALAPPDATA is required for the shared plugin runtime".into(),
        )
    })?;
    let local_app_data = Path::new(local_app_data);
    if !local_app_data.is_absolute() {
        return Err(SharedRuntimeError::InvalidConfiguration(
            "LOCALAPPDATA must be an absolute existing directory".into(),
        ));
    }
    let metadata = fs::metadata(local_app_data).map_err(|_| {
        SharedRuntimeError::InvalidConfiguration(
            "LOCALAPPDATA must be an absolute existing directory".into(),
        )
    })?;
    if !metadata.is_dir() {
        return Err(SharedRuntimeError::InvalidConfiguration(
            "LOCALAPPDATA must be an absolute existing directory".into(),
        ));
    }
    let normalized_local_app_data = local_app_data.canonicalize().map_err(|_| {
        SharedRuntimeError::InvalidConfiguration(
            "LOCALAPPDATA must be an absolute existing directory".into(),
        )
    })?;
    require_strict_normalized_descendant(database, &normalized_local_app_data)
}

pub(super) fn normalize_existing_database_path(path: &Path) -> Result<PathBuf, SharedRuntimeError> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    let parent = absolute.parent().ok_or_else(|| {
        SharedRuntimeError::InvalidConfiguration("database path has no parent directory".into())
    })?;
    let canonical_parent = parent.canonicalize()?;
    let file_name = absolute.file_name().ok_or_else(|| {
        SharedRuntimeError::InvalidConfiguration("database path has no file name".into())
    })?;
    Ok(canonical_parent.join(file_name))
}

#[cfg(unix)]
fn require_single_database_link(
    _path: &Path,
    metadata: &fs::Metadata,
) -> Result<(), SharedRuntimeError> {
    use std::os::unix::fs::MetadataExt;

    if metadata.nlink() != 1 {
        return Err(SharedRuntimeError::InvalidConfiguration(
            "database file must not have hard-link aliases".into(),
        ));
    }
    Ok(())
}

#[cfg(windows)]
fn require_single_database_link(
    path: &Path,
    _metadata: &fs::Metadata,
) -> Result<(), SharedRuntimeError> {
    let file = fs::File::open(path)?;
    let information = winapi_util::file::information(&file)?;
    if information.number_of_links() != 1 {
        return Err(SharedRuntimeError::InvalidConfiguration(
            "database file must not have hard-link aliases".into(),
        ));
    }
    Ok(())
}

#[cfg(not(any(unix, windows)))]
fn require_single_database_link(
    _path: &Path,
    _metadata: &fs::Metadata,
) -> Result<(), SharedRuntimeError> {
    Err(SharedRuntimeError::InvalidConfiguration(
        "database file alias validation is unsupported on this platform".into(),
    ))
}

pub(super) fn read_record(path: &Path) -> Result<Option<RuntimeRecord>, SharedRuntimeError> {
    record_from_descriptor_read(read_record_descriptor_with_checkpoint_impl(path, |_| {}))
}

#[cfg(test)]
pub(super) fn read_record_with_checkpoint<F>(
    path: &Path,
    checkpoint: F,
) -> Result<Option<RuntimeRecord>, SharedRuntimeError>
where
    F: FnOnce(&Path),
{
    record_from_descriptor_read(read_record_descriptor_with_checkpoint_impl(
        path, checkpoint,
    ))
}

#[cfg(test)]
pub(super) fn read_record_with_final_revalidation_error(
    path: &Path,
    error: io::Error,
) -> Result<Option<RuntimeRecord>, SharedRuntimeError> {
    record_from_descriptor_read(read_record_descriptor_with_final_revalidation_impl(
        path,
        |_| {},
        |_, _| Err(error.into()),
    ))
}

fn record_from_descriptor_read(
    result: Result<Option<(RuntimeRecord, fs::File)>, SharedRuntimeError>,
) -> Result<Option<RuntimeRecord>, SharedRuntimeError> {
    match result {
        Ok(record) => Ok(record.map(|(record, _file)| record)),
        Err(SharedRuntimeError::Io(error)) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn read_record_descriptor_with_checkpoint_impl<F>(
    path: &Path,
    checkpoint: F,
) -> Result<Option<(RuntimeRecord, fs::File)>, SharedRuntimeError>
where
    F: FnOnce(&Path),
{
    read_record_descriptor_with_final_revalidation_impl(path, checkpoint, |file, record_path| {
        validate_record_descriptor_path(file, record_path, None)
    })
}

fn read_record_descriptor_with_final_revalidation_impl<F, V>(
    path: &Path,
    checkpoint: F,
    final_revalidation: V,
) -> Result<Option<(RuntimeRecord, fs::File)>, SharedRuntimeError>
where
    F: FnOnce(&Path),
    V: FnOnce(&fs::File, &Path) -> Result<(), SharedRuntimeError>,
{
    let path_metadata = match inspect_record_path(path) {
        Ok(metadata) => metadata,
        Err(SharedRuntimeError::Io(error)) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(None);
        }
        Err(error) => return Err(error),
    };
    let mut file = fs::File::open(path)?;
    validate_record_descriptor_path(&file, path, Some(&path_metadata))?;
    checkpoint(path);
    let mut bytes = Vec::with_capacity(MAX_RECORD_BYTES as usize);
    Read::by_ref(&mut file)
        .take(MAX_RECORD_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_RECORD_BYTES {
        return Err(SharedRuntimeError::InvalidRecord(
            "runtime record exceeds its byte bound".into(),
        ));
    }
    final_revalidation(&file, path)?;
    serde_json::from_slice(&bytes)
        .map(|record| Some((record, file)))
        .map_err(|error| SharedRuntimeError::InvalidRecord(error.to_string()))
}

fn inspect_record_path(path: &Path) -> Result<fs::Metadata, SharedRuntimeError> {
    inspect_record_path_with_link_count(path, 1)
}

fn inspect_record_path_with_link_count(
    path: &Path,
    expected_links: u64,
) -> Result<fs::Metadata, SharedRuntimeError> {
    let metadata = fs::symlink_metadata(path)?;
    validate_record_metadata(&metadata)?;
    validate_record_link_count(&metadata, expected_links)?;
    Ok(metadata)
}

fn validate_record_metadata(metadata: &fs::Metadata) -> Result<(), SharedRuntimeError> {
    validate_owner_only_file(metadata, "runtime record")?;
    if metadata.len() > MAX_RECORD_BYTES {
        return Err(SharedRuntimeError::InvalidRecord(
            "runtime record exceeds its byte bound".into(),
        ));
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;

        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(SharedRuntimeError::InvalidRecord(
                "runtime record must not be a reparse point".into(),
            ));
        }
    }
    Ok(())
}

#[cfg(unix)]
fn validate_record_link_count(
    metadata: &fs::Metadata,
    expected_links: u64,
) -> Result<(), SharedRuntimeError> {
    use std::os::unix::fs::MetadataExt;

    if metadata.nlink() != expected_links {
        return Err(record_link_count_error(expected_links));
    }
    Ok(())
}

#[cfg(windows)]
fn validate_record_link_count(
    metadata: &fs::Metadata,
    expected_links: u64,
) -> Result<(), SharedRuntimeError> {
    use std::os::windows::fs::MetadataExt;

    if metadata.number_of_links().map(u64::from) != Some(expected_links) {
        return Err(record_link_count_error(expected_links));
    }
    Ok(())
}

#[cfg(not(any(unix, windows)))]
fn validate_record_link_count(
    _metadata: &fs::Metadata,
    _expected_links: u64,
) -> Result<(), SharedRuntimeError> {
    Err(SharedRuntimeError::InvalidRecord(
        "runtime record link validation is unsupported on this platform".into(),
    ))
}

fn record_link_count_error(expected_links: u64) -> SharedRuntimeError {
    if expected_links == 1 {
        SharedRuntimeError::InvalidRecord("runtime record must not have hard-link aliases".into())
    } else {
        SharedRuntimeError::InvalidRecord(
            "runtime record link count changed during publication".into(),
        )
    }
}

fn validate_record_descriptor_path(
    file: &fs::File,
    path: &Path,
    prior_path_metadata: Option<&fs::Metadata>,
) -> Result<(), SharedRuntimeError> {
    validate_record_descriptor_path_with_link_count(file, path, prior_path_metadata, 1)
}

#[cfg(unix)]
fn validate_record_descriptor_path_with_link_count(
    file: &fs::File,
    path: &Path,
    prior_path_metadata: Option<&fs::Metadata>,
    expected_links: u64,
) -> Result<(), SharedRuntimeError> {
    use std::os::unix::fs::MetadataExt;

    let descriptor_metadata = file.metadata()?;
    validate_record_metadata(&descriptor_metadata)?;
    validate_record_link_count(&descriptor_metadata, expected_links)?;
    let path_metadata = inspect_record_path_with_link_count(path, expected_links)?;
    let descriptor_identity = (descriptor_metadata.dev(), descriptor_metadata.ino());
    let path_identity = (path_metadata.dev(), path_metadata.ino());
    if descriptor_identity != path_identity
        || prior_path_metadata
            .map(|metadata| (metadata.dev(), metadata.ino()) != path_identity)
            .unwrap_or(false)
    {
        return Err(SharedRuntimeError::InvalidRecord(
            "runtime record path was replaced during descriptor validation".into(),
        ));
    }
    Ok(())
}

#[cfg(windows)]
fn validate_record_descriptor_path_with_link_count(
    file: &fs::File,
    path: &Path,
    prior_path_metadata: Option<&fs::Metadata>,
    expected_links: u64,
) -> Result<(), SharedRuntimeError> {
    use std::os::windows::fs::MetadataExt;

    fn metadata_identity(metadata: &fs::Metadata) -> Result<(u32, u64), SharedRuntimeError> {
        let volume = metadata.volume_serial_number().ok_or_else(|| {
            SharedRuntimeError::InvalidRecord(
                "runtime record volume identity is unavailable".into(),
            )
        })?;
        let index = metadata.file_index().ok_or_else(|| {
            SharedRuntimeError::InvalidRecord("runtime record file identity is unavailable".into())
        })?;
        Ok((volume, index))
    }

    let descriptor_metadata = file.metadata()?;
    validate_record_metadata(&descriptor_metadata)?;
    validate_record_link_count(&descriptor_metadata, expected_links)?;
    let path_metadata = inspect_record_path_with_link_count(path, expected_links)?;
    let descriptor_identity = metadata_identity(&descriptor_metadata)?;
    let path_identity = metadata_identity(&path_metadata)?;
    if descriptor_identity != path_identity
        || prior_path_metadata
            .map(metadata_identity)
            .transpose()?
            .is_some_and(|identity| identity != path_identity)
    {
        return Err(SharedRuntimeError::InvalidRecord(
            "runtime record path was replaced during descriptor validation".into(),
        ));
    }

    let descriptor_information = winapi_util::file::information(file)?;
    if u64::from(descriptor_information.number_of_links()) != expected_links
        || !winapi_util::file::typ(file)?.is_disk()
    {
        return Err(SharedRuntimeError::InvalidRecord(
            "runtime record descriptor identity changed during validation".into(),
        ));
    }
    let path_file = fs::File::open(path)?;
    let path_information = winapi_util::file::information(&path_file)?;
    if u64::from(path_information.number_of_links()) != expected_links
        || descriptor_information.volume_serial_number() != path_information.volume_serial_number()
        || descriptor_information.file_index() != path_information.file_index()
    {
        return Err(SharedRuntimeError::InvalidRecord(
            "runtime record path was replaced during descriptor validation".into(),
        ));
    }
    Ok(())
}

#[cfg(not(any(unix, windows)))]
fn validate_record_descriptor_path_with_link_count(
    _file: &fs::File,
    _path: &Path,
    _prior_path_metadata: Option<&fs::Metadata>,
    _expected_links: u64,
) -> Result<(), SharedRuntimeError> {
    Err(SharedRuntimeError::InvalidRecord(
        "runtime record identity validation is unsupported on this platform".into(),
    ))
}

fn install_record_no_replace(
    file: &fs::File,
    temporary: &Path,
    final_path: &Path,
) -> Result<(), SharedRuntimeError> {
    validate_record_descriptor_path(file, temporary, None)?;
    fs::hard_link(temporary, final_path)?;
    let result = (|| {
        validate_record_descriptor_path_with_link_count(file, temporary, None, 2)?;
        validate_record_descriptor_path_with_link_count(file, final_path, None, 2)?;
        remove_record_path_if_descriptor_matches_with_link_count(file, temporary, 2, |_| {})?;
        validate_record_descriptor_path(file, final_path, None)
    })();
    if result.is_err() {
        let _ =
            remove_record_path_if_descriptor_matches_with_link_count(file, final_path, 2, |_| {})
                .or_else(|_| remove_record_path_if_descriptor_matches(file, final_path));
    }
    result
}

fn remove_record_predecessor<F>(
    final_path: &Path,
    temporary: &Path,
    checkpoint: &mut F,
) -> Result<(), SharedRuntimeError>
where
    F: FnMut(RecordPublicationPhase, &Path, &Path),
{
    let path_metadata = match inspect_record_path(final_path) {
        Ok(metadata) => metadata,
        Err(SharedRuntimeError::Io(error)) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(());
        }
        Err(error) => return Err(error),
    };
    let file = fs::File::open(final_path)?;
    validate_record_descriptor_path(&file, final_path, Some(&path_metadata))?;
    checkpoint(
        RecordPublicationPhase::PredecessorValidated,
        temporary,
        final_path,
    );
    validate_record_descriptor_path(&file, final_path, None)?;
    remove_record_path_if_descriptor_matches_with_checkpoint(&file, final_path, |final_path| {
        checkpoint(
            RecordPublicationPhase::PredecessorRemoval,
            temporary,
            final_path,
        );
    })
}

fn remove_record_path_if_descriptor_matches(
    file: &fs::File,
    path: &Path,
) -> Result<(), SharedRuntimeError> {
    remove_record_path_if_descriptor_matches_with_checkpoint(file, path, |_| {})
}

fn remove_record_path_if_descriptor_matches_with_checkpoint<F>(
    file: &fs::File,
    path: &Path,
    checkpoint: F,
) -> Result<(), SharedRuntimeError>
where
    F: FnOnce(&Path),
{
    remove_record_path_if_descriptor_matches_with_link_count(file, path, 1, checkpoint)
}

fn remove_record_path_if_descriptor_matches_with_link_count<F>(
    file: &fs::File,
    path: &Path,
    expected_links: u64,
    checkpoint: F,
) -> Result<(), SharedRuntimeError>
where
    F: FnOnce(&Path),
{
    match fs::symlink_metadata(path) {
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    }
    validate_record_descriptor_path_with_link_count(file, path, None, expected_links)?;
    let removal_parent = path.parent().ok_or_else(|| {
        SharedRuntimeError::InvalidRecord("runtime record path has no parent".into())
    })?;
    let removal_directory = removal_parent.join(format!(
        ".surgeist-record-remove-{}",
        Uuid::now_v7().simple()
    ));
    fs::create_dir(&removal_directory)?;
    let quarantined = removal_directory.join("record");
    checkpoint(path);
    let result = (|| {
        fs::rename(path, &quarantined)?;
        if let Err(error) = validate_record_descriptor_path_with_link_count(
            file,
            &quarantined,
            None,
            expected_links,
        ) {
            restore_quarantined_record(&quarantined, path)?;
            return Err(error);
        }
        fs::remove_file(&quarantined)?;
        Ok(())
    })();
    let _ = fs::remove_dir(removal_directory);
    result
}

fn restore_quarantined_record(
    quarantined: &Path,
    original_path: &Path,
) -> Result<(), SharedRuntimeError> {
    match fs::symlink_metadata(original_path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            fs::hard_link(quarantined, original_path)?;
            fs::remove_file(quarantined)?;
            Ok(())
        }
        Ok(_) => Err(SharedRuntimeError::InvalidRecord(
            "runtime record path was occupied while restoring a replacement".into(),
        )),
        Err(error) => Err(error.into()),
    }
}

fn validate_owner_only_file(
    metadata: &fs::Metadata,
    label: &str,
) -> Result<(), SharedRuntimeError> {
    if !metadata.is_file() {
        return Err(SharedRuntimeError::InvalidRecord(format!(
            "{label} is not a regular file"
        )));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o077 != 0 {
            return Err(SharedRuntimeError::InvalidRecord(format!(
                "{label} is not owner-only"
            )));
        }
    }
    Ok(())
}

fn inspect_lease_path(path: &Path) -> Result<fs::Metadata, SharedRuntimeError> {
    let metadata = fs::symlink_metadata(path)?;
    validate_lease_metadata(&metadata)?;
    validate_single_lease_link(&metadata)?;
    Ok(metadata)
}

fn validate_lease_metadata(metadata: &fs::Metadata) -> Result<(), SharedRuntimeError> {
    validate_owner_only_file(metadata, "runtime lease")?;
    if metadata.len() > MAX_LEASE_BYTES {
        return Err(SharedRuntimeError::InvalidRecord(
            "runtime lease exceeds its byte bound".into(),
        ));
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;

        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(SharedRuntimeError::InvalidRecord(
                "runtime lease must not be a reparse point".into(),
            ));
        }
    }
    Ok(())
}

#[cfg(unix)]
fn validate_single_lease_link(metadata: &fs::Metadata) -> Result<(), SharedRuntimeError> {
    use std::os::unix::fs::MetadataExt;

    if metadata.nlink() != 1 {
        return Err(SharedRuntimeError::InvalidRecord(
            "runtime lease must not have hard-link aliases".into(),
        ));
    }
    Ok(())
}

#[cfg(windows)]
fn validate_single_lease_link(metadata: &fs::Metadata) -> Result<(), SharedRuntimeError> {
    use std::os::windows::fs::MetadataExt;

    if metadata.number_of_links() != Some(1) {
        return Err(SharedRuntimeError::InvalidRecord(
            "runtime lease must not have hard-link aliases".into(),
        ));
    }
    Ok(())
}

#[cfg(not(any(unix, windows)))]
fn validate_single_lease_link(_metadata: &fs::Metadata) -> Result<(), SharedRuntimeError> {
    Err(SharedRuntimeError::InvalidRecord(
        "runtime lease link validation is unsupported on this platform".into(),
    ))
}

#[cfg(unix)]
fn validate_lease_descriptor_path(
    file: &fs::File,
    path: &Path,
    prior_path_metadata: Option<&fs::Metadata>,
) -> Result<(), SharedRuntimeError> {
    use std::os::unix::fs::MetadataExt;

    let descriptor_metadata = file.metadata()?;
    validate_lease_metadata(&descriptor_metadata)?;
    validate_single_lease_link(&descriptor_metadata)?;
    let path_metadata = inspect_lease_path(path)?;
    let descriptor_identity = (descriptor_metadata.dev(), descriptor_metadata.ino());
    let path_identity = (path_metadata.dev(), path_metadata.ino());
    if descriptor_identity != path_identity
        || prior_path_metadata
            .map(|metadata| (metadata.dev(), metadata.ino()) != path_identity)
            .unwrap_or(false)
    {
        return Err(SharedRuntimeError::InvalidRecord(
            "runtime lease path was replaced during acquisition".into(),
        ));
    }
    Ok(())
}

#[cfg(windows)]
fn validate_lease_descriptor_path(
    file: &fs::File,
    path: &Path,
    prior_path_metadata: Option<&fs::Metadata>,
) -> Result<(), SharedRuntimeError> {
    use std::os::windows::fs::MetadataExt;

    fn metadata_identity(metadata: &fs::Metadata) -> Result<(u32, u64), SharedRuntimeError> {
        let volume = metadata.volume_serial_number().ok_or_else(|| {
            SharedRuntimeError::InvalidRecord("runtime lease volume identity is unavailable".into())
        })?;
        let index = metadata.file_index().ok_or_else(|| {
            SharedRuntimeError::InvalidRecord("runtime lease file identity is unavailable".into())
        })?;
        Ok((volume, index))
    }

    let descriptor_metadata = file.metadata()?;
    validate_lease_metadata(&descriptor_metadata)?;
    validate_single_lease_link(&descriptor_metadata)?;
    let path_metadata = inspect_lease_path(path)?;
    let descriptor_identity = metadata_identity(&descriptor_metadata)?;
    let path_identity = metadata_identity(&path_metadata)?;
    if descriptor_identity != path_identity
        || prior_path_metadata
            .map(metadata_identity)
            .transpose()?
            .is_some_and(|identity| identity != path_identity)
    {
        return Err(SharedRuntimeError::InvalidRecord(
            "runtime lease path was replaced during acquisition".into(),
        ));
    }

    let descriptor_information = winapi_util::file::information(file)?;
    if descriptor_information.number_of_links() != 1 || !winapi_util::file::typ(file)?.is_disk() {
        return Err(SharedRuntimeError::InvalidRecord(
            "runtime lease descriptor is not a single-link disk file".into(),
        ));
    }
    let path_file = fs::File::open(path)?;
    let path_information = winapi_util::file::information(&path_file)?;
    if path_information.number_of_links() != 1
        || descriptor_information.volume_serial_number() != path_information.volume_serial_number()
        || descriptor_information.file_index() != path_information.file_index()
    {
        return Err(SharedRuntimeError::InvalidRecord(
            "runtime lease path was replaced during acquisition".into(),
        ));
    }
    Ok(())
}

#[cfg(not(any(unix, windows)))]
fn validate_lease_descriptor_path(
    _file: &fs::File,
    _path: &Path,
    _prior_path_metadata: Option<&fs::Metadata>,
) -> Result<(), SharedRuntimeError> {
    Err(SharedRuntimeError::InvalidRecord(
        "runtime lease identity validation is unsupported on this platform".into(),
    ))
}

fn read_lease_generation(
    file: &mut fs::File,
) -> Result<Option<RuntimeGeneration>, SharedRuntimeError> {
    file.rewind()?;
    let mut bytes = Vec::with_capacity(MAX_LEASE_BYTES as usize);
    Read::by_ref(file)
        .take(MAX_LEASE_BYTES + 1)
        .read_to_end(&mut bytes)?;
    file.rewind()?;
    if bytes.len() as u64 > MAX_LEASE_BYTES {
        return Err(SharedRuntimeError::InvalidRecord(
            "runtime lease exceeds its byte bound".into(),
        ));
    }
    if bytes.is_empty() {
        return Ok(None);
    }
    let value = std::str::from_utf8(&bytes).map_err(|_| {
        SharedRuntimeError::InvalidRecord("runtime lease generation is not UTF-8".into())
    })?;
    RuntimeGeneration::parse(value).map(Some)
}

pub(super) fn lease_generation(path: &Path) -> Option<RuntimeGeneration> {
    let path_metadata = inspect_lease_path(path).ok()?;
    let mut file = fs::File::open(path).ok()?;
    validate_lease_descriptor_path(&file, path, Some(&path_metadata)).ok()?;
    read_lease_generation(&mut file).ok().flatten()
}

pub(super) fn secure_create_new(path: &Path) -> Result<fs::File, io::Error> {
    let mut options = fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

fn create_new_lease(path: &Path) -> Result<fs::File, io::Error> {
    let mut options = fs::OpenOptions::new();
    options.create_new(true).read(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}
