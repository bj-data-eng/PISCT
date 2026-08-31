use std::{
    error::Error,
    fmt,
    fs::{self, TryLockError},
    io::{self, Read, Seek, Write},
    mem,
    net::{Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{AuthorityPath, ErrorKind, Phase, ServeError};

const RECORD_SCHEMA: u32 = 1;
const GENERATION_BYTES: usize = 32;
const GENERATION_TEXT_BYTES: u64 = 64;
const MAX_RECORD_BYTES: u64 = 4_096;

type BoxError = Box<dyn Error + Send + Sync + 'static>;

#[derive(Debug)]
struct RandomSourceError(getrandom::Error);

impl fmt::Display for RandomSourceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.0)
    }
}

impl Error for RandomSourceError {}

#[derive(Debug)]
pub(crate) enum AuthorityError {
    Io(io::Error),
    Invalid(&'static str),
    Json(serde_json::Error),
    Random(BoxError),
}

impl AuthorityError {
    pub(crate) fn into_serve(self, phase: Phase) -> ServeError {
        ServeError::with_source(
            ErrorKind::Authority,
            phase,
            "local runtime authority failed",
            self,
        )
    }
}

impl fmt::Display for AuthorityError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(_) => formatter.write_str("local runtime authority I/O failed"),
            Self::Invalid(message) => formatter.write_str(message),
            Self::Json(_) => formatter.write_str("runtime discovery record is invalid JSON"),
            Self::Random(_) => formatter.write_str("runtime generation random source failed"),
        }
    }
}

impl Error for AuthorityError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Json(error) => Some(error),
            Self::Random(error) => Some(error.as_ref()),
            Self::Invalid(_) => None,
        }
    }
}

impl From<io::Error> for AuthorityError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<serde_json::Error> for AuthorityError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct AuthorityIdentity([u8; GENERATION_BYTES]);

impl AuthorityIdentity {
    fn for_path(path: &Path) -> Self {
        let digest = Sha256::digest(path.as_os_str().as_encoded_bytes());
        let mut bytes = [0_u8; GENERATION_BYTES];
        bytes.copy_from_slice(&digest);
        Self(bytes)
    }

    fn to_text(self) -> String {
        encode_hex(&self.0)
    }

    fn parse(value: &str) -> Result<Self, AuthorityError> {
        decode_hex(value).map(Self).ok_or(AuthorityError::Invalid(
            "runtime authority binding is not canonical",
        ))
    }
}

impl fmt::Debug for AuthorityIdentity {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("AuthorityIdentity(REDACTED)")
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Generation([u8; GENERATION_BYTES]);

impl Generation {
    fn parse(value: &str) -> Result<Self, AuthorityError> {
        decode_hex(value).map(Self).ok_or(AuthorityError::Invalid(
            "runtime generation is not canonical lowercase hexadecimal",
        ))
    }

    fn to_text(self) -> String {
        encode_hex(&self.0)
    }
}

impl fmt::Debug for Generation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Generation(REDACTED)")
    }
}

fn encode_hex(bytes: &[u8; GENERATION_BYTES]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut text = String::with_capacity(GENERATION_BYTES * 2);
    for byte in bytes {
        text.push(char::from(HEX[usize::from(byte >> 4)]));
        text.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    text
}

fn decode_hex(value: &str) -> Option<[u8; GENERATION_BYTES]> {
    if value.len() != GENERATION_BYTES * 2 || !value.bytes().all(is_lower_hex) {
        return None;
    }
    let mut bytes = [0_u8; GENERATION_BYTES];
    for (index, pair) in value.as_bytes().chunks_exact(2).enumerate() {
        bytes[index] = (hex_value(pair[0])? << 4) | hex_value(pair[1])?;
    }
    Some(bytes)
}

const fn is_lower_hex(byte: u8) -> bool {
    byte.is_ascii_digit() || matches!(byte, b'a'..=b'f')
}

const fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    }
}

#[derive(Debug, Clone)]
pub(crate) struct RuntimePaths {
    lease: PathBuf,
    record: PathBuf,
}

impl RuntimePaths {
    fn for_authority(authority: &AuthorityPath) -> Self {
        Self {
            lease: sidecar(authority.as_path(), ".runtime.lock"),
            record: sidecar(authority.as_path(), ".runtime.json"),
        }
    }

    #[cfg(test)]
    pub(crate) fn lease(&self) -> &Path {
        &self.lease
    }

    #[cfg(test)]
    pub(crate) fn record(&self) -> &Path {
        &self.record
    }
}

fn sidecar(base: &Path, suffix: &str) -> PathBuf {
    let mut value = base.as_os_str().to_os_string();
    value.push(suffix);
    PathBuf::from(value)
}

#[derive(Debug, Clone)]
pub(crate) struct Authority {
    paths: RuntimePaths,
    identity: AuthorityIdentity,
}

impl Authority {
    pub(crate) fn new(authority: &AuthorityPath) -> Self {
        Self {
            paths: RuntimePaths::for_authority(authority),
            identity: AuthorityIdentity::for_path(authority.as_path()),
        }
    }

    #[cfg(test)]
    pub(crate) const fn paths(&self) -> &RuntimePaths {
        &self.paths
    }

    #[cfg(test)]
    fn identity(&self) -> &AuthorityIdentity {
        &self.identity
    }

    pub(crate) fn read_discovery(&self) -> Result<DiscoveryState, AuthorityError> {
        self.read_discovery_with_checkpoint(|_| {})
    }

    fn read_discovery_with_checkpoint<F>(
        &self,
        checkpoint: F,
    ) -> Result<DiscoveryState, AuthorityError>
    where
        F: FnOnce(&Path),
    {
        let active_generation = match read_lease_path(&self.paths.lease) {
            Ok(Some(generation)) => generation,
            Ok(None) => return Ok(DiscoveryState::Absent),
            // A process owns the lease before it writes its generation.  Do
            // not classify that bounded initializer window as corruption.
            // Acquisition below is the authority oracle: a locked path is
            // retried, while an unlocked malformed path still fails closed.
            Err(_) => return Ok(DiscoveryState::LeaseUncertain),
        };
        let record = match read_record_with_checkpoint(&self.paths.record, checkpoint) {
            Ok(Some(record)) => record,
            Ok(None) => return Ok(DiscoveryState::Absent),
            Err(AuthorityError::Io(error))
                if matches!(
                    error.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
                ) =>
            {
                return Ok(DiscoveryState::Absent);
            }
            Err(error) => return Err(error),
        };
        let discovery = record.validate(&self.identity)?;
        if discovery.generation != active_generation {
            return Ok(DiscoveryState::Absent);
        }
        match read_lease_path(&self.paths.lease) {
            Ok(Some(generation)) if generation == active_generation => {}
            Ok(None) => return Ok(DiscoveryState::Absent),
            Ok(Some(_)) | Err(_) => return Ok(DiscoveryState::LeaseUncertain),
        }
        Ok(DiscoveryState::Published(discovery))
    }

    pub(crate) fn acquire(&self) -> Result<LeaseAcquisition, AuthorityError> {
        self.acquire_with_random(|generation| {
            getrandom::fill(generation).map_err(RandomSourceError)
        })
    }

    fn acquire_with_random<F, E>(&self, fill: F) -> Result<LeaseAcquisition, AuthorityError>
    where
        F: FnOnce(&mut [u8; GENERATION_BYTES]) -> Result<(), E>,
        E: Error + Send + Sync + 'static,
    {
        match CheckedLeaseOwner::acquire(&self.paths)? {
            CheckedLeaseAcquisition::Held => Ok(LeaseAcquisition::Held),
            CheckedLeaseAcquisition::Acquired(owner) => owner
                .claim(self.identity, fill)
                .map(LeaseAcquisition::Acquired),
        }
    }
}

#[derive(Debug)]
pub(crate) enum DiscoveryState {
    Absent,
    LeaseUncertain,
    Published(Discovery),
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Discovery {
    endpoint: SocketAddr,
    generation: Generation,
}

impl Discovery {
    pub(crate) const fn endpoint(self) -> SocketAddr {
        self.endpoint
    }

    pub(crate) const fn generation(&self) -> &[u8; GENERATION_BYTES] {
        &self.generation.0
    }
}

#[derive(Debug)]
pub(crate) enum LeaseAcquisition {
    Held,
    Acquired(RuntimeLease),
}

#[derive(Debug)]
enum CheckedLeaseAcquisition {
    Held,
    Acquired(CheckedLeaseOwner),
}

#[derive(Debug)]
struct CheckedLeaseOwner {
    paths: RuntimePaths,
    file: fs::File,
    created: bool,
}

impl CheckedLeaseOwner {
    fn acquire(paths: &RuntimePaths) -> Result<CheckedLeaseAcquisition, AuthorityError> {
        for _ in 0..3 {
            match create_new_lease(&paths.lease) {
                Ok(file) => {
                    let owner = Self {
                        paths: paths.clone(),
                        file,
                        created: true,
                    };
                    owner.validate_path(None)?;
                    match owner.file.try_lock() {
                        Ok(()) => {
                            owner.validate_path(None)?;
                            return Ok(CheckedLeaseAcquisition::Acquired(owner));
                        }
                        Err(TryLockError::WouldBlock) => {
                            return Ok(CheckedLeaseAcquisition::Held);
                        }
                        Err(TryLockError::Error(error)) => return Err(error.into()),
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    match Self::acquire_existing(paths) {
                        Err(AuthorityError::Io(error))
                            if matches!(
                                error.kind(),
                                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
                            ) => {}
                        outcome => return outcome,
                    }
                }
                Err(error) => return Err(error.into()),
            }
        }
        Err(AuthorityError::Invalid(
            "runtime lease path did not stabilize during acquisition",
        ))
    }

    fn acquire_existing(paths: &RuntimePaths) -> Result<CheckedLeaseAcquisition, AuthorityError> {
        let path_metadata = inspect_path(&paths.lease, FilePurpose::Lease, 1)?;
        let file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&paths.lease)?;
        let mut owner = Self {
            paths: paths.clone(),
            file,
            created: false,
        };
        owner.validate_path(Some(&path_metadata))?;
        match owner.file.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Ok(CheckedLeaseAcquisition::Held),
            Err(TryLockError::Error(error)) => return Err(error.into()),
        }
        owner.validate_path(None)?;
        let _ = read_lease_descriptor(&mut owner.file)?;
        owner.validate_path(None)?;
        Ok(CheckedLeaseAcquisition::Acquired(owner))
    }

    fn validate_path(&self, prior: Option<&fs::Metadata>) -> Result<(), AuthorityError> {
        validate_descriptor_path(&self.file, &self.paths.lease, FilePurpose::Lease, prior, 1)
    }

    fn claim<F, E>(
        mut self,
        identity: AuthorityIdentity,
        fill: F,
    ) -> Result<RuntimeLease, AuthorityError>
    where
        F: FnOnce(&mut [u8; GENERATION_BYTES]) -> Result<(), E>,
        E: Error + Send + Sync + 'static,
    {
        let mut bytes = [0_u8; GENERATION_BYTES];
        if let Err(error) = fill(&mut bytes) {
            if self.created {
                let _ = remove_path_if_descriptor_matches(
                    &self.file,
                    &self.paths.lease,
                    FilePurpose::Lease,
                    1,
                );
            }
            return Err(AuthorityError::Random(Box::new(error)));
        }
        let generation = Generation(bytes);
        self.validate_path(None)?;
        let claim = (|| {
            self.file.set_len(0)?;
            self.file.rewind()?;
            self.file.write_all(generation.to_text().as_bytes())?;
            self.file.sync_all()?;
            self.validate_path(None)
        })();
        if let Err(error) = claim {
            if remove_path_if_descriptor_matches(
                &self.file,
                &self.paths.lease,
                FilePurpose::Lease,
                1,
            )
            .is_err()
            {
                mem::forget(self.file);
            }
            return Err(error);
        }
        Ok(RuntimeLease {
            paths: self.paths,
            identity,
            generation,
            file: Some(self.file),
        })
    }
}

pub(crate) struct RuntimeLease {
    paths: RuntimePaths,
    identity: AuthorityIdentity,
    generation: Generation,
    file: Option<fs::File>,
}

impl fmt::Debug for RuntimeLease {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("RuntimeLease(REDACTED)")
    }
}

impl RuntimeLease {
    pub(crate) const fn generation(&self) -> &[u8; GENERATION_BYTES] {
        &self.generation.0
    }

    pub(crate) fn validate_for_publication(&self) -> Result<(), AuthorityError> {
        let file = self
            .file
            .as_ref()
            .ok_or(AuthorityError::Invalid("runtime lease is no longer owned"))?;
        validate_descriptor_path(file, &self.paths.lease, FilePurpose::Lease, None, 1)?;
        let mut clone = file.try_clone()?;
        if read_lease_descriptor(&mut clone)? != self.generation {
            return Err(AuthorityError::Invalid(
                "runtime lease generation changed before publication",
            ));
        }
        validate_descriptor_path(file, &self.paths.lease, FilePurpose::Lease, None, 1)
    }

    pub(crate) fn publish(&self, endpoint: SocketAddr) -> Result<(), AuthorityError> {
        self.validate_for_publication()?;
        let record = RuntimeRecord::new(&self.identity, self.generation, endpoint)?;
        record.publish(&self.paths)?;
        self.validate_for_publication()
    }

    fn cleanup_record(&self) -> Result<(), AuthorityError> {
        self.cleanup_record_with_checkpoint(|_| {})
    }

    fn cleanup_record_with_checkpoint<F>(&self, checkpoint: F) -> Result<(), AuthorityError>
    where
        F: FnOnce(&Path),
    {
        if read_lease_path(&self.paths.lease)? != Some(self.generation) {
            return Ok(());
        }
        let Some((record, file)) = read_record_descriptor(&self.paths.record, |_| {})? else {
            return Ok(());
        };
        let discovery = record.validate(&self.identity)?;
        if discovery.generation != self.generation {
            return Ok(());
        }
        remove_path_if_descriptor_matches_with_checkpoint(
            &file,
            &self.paths.record,
            FilePurpose::Record,
            1,
            checkpoint,
        )
    }

    pub(crate) fn release(mut self) -> Result<(), AuthorityError> {
        match self.cleanup_record() {
            Ok(()) => {
                drop(self.file.take());
                Ok(())
            }
            Err(error) => {
                self.retain_file();
                Err(error)
            }
        }
    }

    fn retain_file(&mut self) {
        if let Some(file) = self.file.take() {
            std::mem::forget(file);
        }
    }
}

impl Drop for RuntimeLease {
    fn drop(&mut self) {
        // Releasing authority is an explicit proven transition. Any implicit
        // drop—including unwinding or task cancellation—retains the lock for
        // process lifetime.
        self.retain_file();
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RuntimeRecord {
    schema: u32,
    authority: String,
    generation: String,
    endpoint: String,
}

impl RuntimeRecord {
    fn new(
        authority: &AuthorityIdentity,
        generation: Generation,
        endpoint: SocketAddr,
    ) -> Result<Self, AuthorityError> {
        let endpoint = validate_endpoint(endpoint)?;
        Ok(Self {
            schema: RECORD_SCHEMA,
            authority: authority.to_text(),
            generation: generation.to_text(),
            endpoint: endpoint.to_string(),
        })
    }

    #[cfg(test)]
    fn new_for_test(
        authority: &AuthorityIdentity,
        generation: &[u8; GENERATION_BYTES],
        endpoint: SocketAddr,
    ) -> Self {
        Self::new(authority, Generation(*generation), endpoint).expect("valid test record")
    }

    fn validate(
        &self,
        expected_authority: &AuthorityIdentity,
    ) -> Result<Discovery, AuthorityError> {
        if self.schema != RECORD_SCHEMA {
            return Err(AuthorityError::Invalid(
                "runtime discovery schema is unsupported",
            ));
        }
        if AuthorityIdentity::parse(&self.authority)? != *expected_authority {
            return Err(AuthorityError::Invalid(
                "runtime discovery belongs to a different authority path",
            ));
        }
        let generation = Generation::parse(&self.generation)?;
        let parsed = self
            .endpoint
            .parse::<SocketAddr>()
            .map_err(|_| AuthorityError::Invalid("runtime endpoint is invalid"))?;
        let endpoint = validate_endpoint(parsed)?;
        if endpoint.to_string() != self.endpoint {
            return Err(AuthorityError::Invalid("runtime endpoint is not canonical"));
        }
        Ok(Discovery {
            endpoint,
            generation,
        })
    }

    fn publish(&self, paths: &RuntimePaths) -> Result<(), AuthorityError> {
        self.publish_with_checkpoint(paths, |_, _, _| {})
    }

    fn publish_with_checkpoint<F>(
        &self,
        paths: &RuntimePaths,
        mut checkpoint: F,
    ) -> Result<(), AuthorityError>
    where
        F: FnMut(PublicationCheckpoint, &Path, &Path),
    {
        // The fixed name is serialized by the exclusive lease and does not put
        // the bearer generation in the filesystem namespace. A stale occupant
        // fails `create_new` without being modified.
        let temporary = sidecar(&paths.record, ".tmp");
        let mut file = secure_create_new(&temporary, false)?;
        let result = (|| {
            validate_descriptor_path(&file, &temporary, FilePurpose::Record, None, 1)?;
            serde_json::to_writer(&mut file, self)?;
            file.write_all(b"\n")?;
            if file.metadata()?.len() > MAX_RECORD_BYTES {
                return Err(AuthorityError::Invalid(
                    "runtime discovery record exceeds its byte bound",
                ));
            }
            file.sync_all()?;
            validate_descriptor_path(&file, &temporary, FilePurpose::Record, None, 1)?;
            remove_record_predecessor(paths, &temporary, &mut checkpoint)?;
            checkpoint(
                PublicationCheckpoint::PreFinalInstall,
                &temporary,
                &paths.record,
            );
            install_record_no_replace(&file, &temporary, &paths.record)?;
            checkpoint(
                PublicationCheckpoint::FinalInstalled,
                &temporary,
                &paths.record,
            );
            validate_descriptor_path(&file, &paths.record, FilePurpose::Record, None, 1)
        })();
        if result.is_err() {
            let _ = remove_path_if_descriptor_matches(&file, &temporary, FilePurpose::Record, 1)
                .or_else(|_| {
                    remove_path_if_descriptor_matches(&file, &temporary, FilePurpose::Record, 2)
                });
        }
        result
    }
}

fn validate_endpoint(endpoint: SocketAddr) -> Result<SocketAddr, AuthorityError> {
    match endpoint {
        SocketAddr::V4(address) if *address.ip() == Ipv4Addr::LOCALHOST && address.port() != 0 => {
            Ok(SocketAddr::V4(address))
        }
        _ => Err(AuthorityError::Invalid(
            "runtime endpoint must be canonical bound IPv4 loopback",
        )),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PublicationCheckpoint {
    PredecessorValidated,
    PredecessorRemoval,
    PreFinalInstall,
    FinalInstalled,
}

fn remove_record_predecessor<F>(
    paths: &RuntimePaths,
    temporary: &Path,
    checkpoint: &mut F,
) -> Result<(), AuthorityError>
where
    F: FnMut(PublicationCheckpoint, &Path, &Path),
{
    let metadata = match inspect_path(&paths.record, FilePurpose::Record, 1) {
        Ok(metadata) => metadata,
        Err(AuthorityError::Io(error)) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    let file = fs::File::open(&paths.record)?;
    validate_descriptor_path(
        &file,
        &paths.record,
        FilePurpose::Record,
        Some(&metadata),
        1,
    )?;
    checkpoint(
        PublicationCheckpoint::PredecessorValidated,
        temporary,
        &paths.record,
    );
    remove_path_if_descriptor_matches_with_checkpoint(
        &file,
        &paths.record,
        FilePurpose::Record,
        1,
        |record| checkpoint(PublicationCheckpoint::PredecessorRemoval, temporary, record),
    )
}

fn install_record_no_replace(
    file: &fs::File,
    temporary: &Path,
    final_path: &Path,
) -> Result<(), AuthorityError> {
    validate_descriptor_path(file, temporary, FilePurpose::Record, None, 1)?;
    fs::hard_link(temporary, final_path)?;
    let result = (|| {
        validate_descriptor_path(file, temporary, FilePurpose::Record, None, 2)?;
        validate_descriptor_path(file, final_path, FilePurpose::Record, None, 2)?;
        remove_path_if_descriptor_matches(file, temporary, FilePurpose::Record, 2)?;
        validate_descriptor_path(file, final_path, FilePurpose::Record, None, 1)
    })();
    if result.is_err() {
        let _ = remove_path_if_descriptor_matches(file, final_path, FilePurpose::Record, 2)
            .or_else(|_| {
                remove_path_if_descriptor_matches(file, final_path, FilePurpose::Record, 1)
            });
    }
    result
}

fn read_record_with_checkpoint<F>(
    path: &Path,
    checkpoint: F,
) -> Result<Option<RuntimeRecord>, AuthorityError>
where
    F: FnOnce(&Path),
{
    read_record_descriptor(path, checkpoint).map(|record| record.map(|(record, _)| record))
}

fn read_record_descriptor<F>(
    path: &Path,
    checkpoint: F,
) -> Result<Option<(RuntimeRecord, fs::File)>, AuthorityError>
where
    F: FnOnce(&Path),
{
    let metadata = match inspect_path(path, FilePurpose::Record, 1) {
        Ok(metadata) => metadata,
        Err(AuthorityError::Io(error))
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) =>
        {
            return Ok(None);
        }
        Err(error) => return Err(error),
    };
    let mut file = fs::File::open(path)?;
    validate_descriptor_path(&file, path, FilePurpose::Record, Some(&metadata), 1)?;
    checkpoint(path);
    let mut bytes = Vec::with_capacity(MAX_RECORD_BYTES as usize);
    Read::by_ref(&mut file)
        .take(MAX_RECORD_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_RECORD_BYTES {
        return Err(AuthorityError::Invalid(
            "runtime discovery record exceeds its byte bound",
        ));
    }
    validate_descriptor_path(&file, path, FilePurpose::Record, None, 1)?;
    let record = serde_json::from_slice(&bytes)?;
    Ok(Some((record, file)))
}

fn read_lease_path(path: &Path) -> Result<Option<Generation>, AuthorityError> {
    let metadata = match inspect_path(path, FilePurpose::Lease, 1) {
        Ok(metadata) => metadata,
        Err(AuthorityError::Io(error))
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) =>
        {
            return Ok(None);
        }
        Err(error) => return Err(error),
    };
    let mut file = fs::File::open(path)?;
    validate_descriptor_path(&file, path, FilePurpose::Lease, Some(&metadata), 1)?;
    let generation = read_lease_descriptor(&mut file)?;
    validate_descriptor_path(&file, path, FilePurpose::Lease, None, 1)?;
    Ok(Some(generation))
}

fn read_lease_descriptor(file: &mut fs::File) -> Result<Generation, AuthorityError> {
    file.rewind()?;
    let mut bytes = Vec::with_capacity(GENERATION_TEXT_BYTES as usize);
    Read::by_ref(file)
        .take(GENERATION_TEXT_BYTES + 1)
        .read_to_end(&mut bytes)?;
    file.rewind()?;
    if bytes.len() as u64 != GENERATION_TEXT_BYTES {
        return Err(AuthorityError::Invalid(
            "runtime lease must contain exactly 64 bytes",
        ));
    }
    let value = std::str::from_utf8(&bytes)
        .map_err(|_| AuthorityError::Invalid("runtime lease generation is not UTF-8"))?;
    Generation::parse(value)
}

#[derive(Clone, Copy)]
enum FilePurpose {
    Lease,
    Record,
}

impl FilePurpose {
    const fn maximum_bytes(self) -> u64 {
        match self {
            Self::Lease => GENERATION_TEXT_BYTES,
            Self::Record => MAX_RECORD_BYTES,
        }
    }
}

fn inspect_path(
    path: &Path,
    purpose: FilePurpose,
    expected_links: u64,
) -> Result<fs::Metadata, AuthorityError> {
    let metadata = fs::symlink_metadata(path)?;
    validate_metadata(&metadata, purpose, expected_links)?;
    Ok(metadata)
}

fn validate_metadata(
    metadata: &fs::Metadata,
    purpose: FilePurpose,
    expected_links: u64,
) -> Result<(), AuthorityError> {
    if !metadata.is_file() {
        return Err(AuthorityError::Invalid(
            "runtime authority sidecar must be a regular file",
        ));
    }
    if metadata.len() > purpose.maximum_bytes() {
        return Err(AuthorityError::Invalid(
            "runtime authority sidecar exceeds its byte bound",
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};

        if metadata.permissions().mode() & 0o777 != 0o600 {
            return Err(AuthorityError::Invalid(
                "runtime authority sidecar mode must be exactly 0600",
            ));
        }
        if metadata.nlink() != expected_links {
            return Err(AuthorityError::Invalid(
                "runtime authority sidecar has an unexpected link count",
            ));
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;

        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(AuthorityError::Invalid(
                "runtime authority sidecar must not be a reparse point",
            ));
        }
        if metadata.number_of_links().map(u64::from) != Some(expected_links) {
            return Err(AuthorityError::Invalid(
                "runtime authority sidecar has an unexpected link count",
            ));
        }
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = expected_links;
        return Err(AuthorityError::Invalid(
            "runtime authority sidecar validation is unsupported",
        ));
    }
    Ok(())
}

#[cfg(unix)]
fn validate_descriptor_path(
    file: &fs::File,
    path: &Path,
    purpose: FilePurpose,
    prior: Option<&fs::Metadata>,
    expected_links: u64,
) -> Result<(), AuthorityError> {
    use std::os::unix::fs::MetadataExt;

    let descriptor = file.metadata()?;
    validate_metadata(&descriptor, purpose, expected_links)?;
    let pathname = inspect_path(path, purpose, expected_links)?;
    let identity = (descriptor.dev(), descriptor.ino());
    if identity != (pathname.dev(), pathname.ino())
        || prior
            .map(|metadata| (metadata.dev(), metadata.ino()) != identity)
            .unwrap_or(false)
    {
        return Err(AuthorityError::Invalid(
            "runtime authority sidecar path was replaced",
        ));
    }
    Ok(())
}

#[cfg(windows)]
fn validate_descriptor_path(
    file: &fs::File,
    path: &Path,
    purpose: FilePurpose,
    prior: Option<&fs::Metadata>,
    expected_links: u64,
) -> Result<(), AuthorityError> {
    use std::os::windows::fs::MetadataExt;

    fn identity(metadata: &fs::Metadata) -> Result<(u32, u64), AuthorityError> {
        Ok((
            metadata
                .volume_serial_number()
                .ok_or(AuthorityError::Invalid(
                    "runtime sidecar volume identity is unavailable",
                ))?,
            metadata.file_index().ok_or(AuthorityError::Invalid(
                "runtime sidecar file identity is unavailable",
            ))?,
        ))
    }

    let descriptor = file.metadata()?;
    validate_metadata(&descriptor, purpose, expected_links)?;
    let pathname = inspect_path(path, purpose, expected_links)?;
    let descriptor_identity = identity(&descriptor)?;
    if descriptor_identity != identity(&pathname)?
        || prior
            .map(identity)
            .transpose()?
            .is_some_and(|prior_identity| prior_identity != descriptor_identity)
    {
        return Err(AuthorityError::Invalid(
            "runtime authority sidecar path was replaced",
        ));
    }
    let descriptor_information = winapi_util::file::information(file)?;
    let path_file = fs::File::open(path)?;
    let path_information = winapi_util::file::information(&path_file)?;
    if u64::from(descriptor_information.number_of_links()) != expected_links
        || !winapi_util::file::typ(file)?.is_disk()
        || descriptor_information.volume_serial_number() != path_information.volume_serial_number()
        || descriptor_information.file_index() != path_information.file_index()
    {
        return Err(AuthorityError::Invalid(
            "runtime authority sidecar descriptor was replaced",
        ));
    }
    Ok(())
}

#[cfg(not(any(unix, windows)))]
fn validate_descriptor_path(
    _file: &fs::File,
    _path: &Path,
    _purpose: FilePurpose,
    _prior: Option<&fs::Metadata>,
    _expected_links: u64,
) -> Result<(), AuthorityError> {
    Err(AuthorityError::Invalid(
        "runtime authority sidecar validation is unsupported",
    ))
}

fn secure_create_new(path: &Path, read: bool) -> Result<fs::File, io::Error> {
    let mut options = fs::OpenOptions::new();
    options.create_new(true).read(read).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

fn create_new_lease(path: &Path) -> Result<fs::File, io::Error> {
    secure_create_new(path, true)
}

fn remove_path_if_descriptor_matches(
    file: &fs::File,
    path: &Path,
    purpose: FilePurpose,
    expected_links: u64,
) -> Result<(), AuthorityError> {
    remove_path_if_descriptor_matches_with_checkpoint(file, path, purpose, expected_links, |_| {})
}

fn remove_path_if_descriptor_matches_with_checkpoint<F>(
    file: &fs::File,
    path: &Path,
    purpose: FilePurpose,
    expected_links: u64,
    checkpoint: F,
) -> Result<(), AuthorityError>
where
    F: FnOnce(&Path),
{
    match fs::symlink_metadata(path) {
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    }
    validate_descriptor_path(file, path, purpose, None, expected_links)?;
    let _ = path.parent().ok_or(AuthorityError::Invalid(
        "runtime authority sidecar has no parent directory",
    ))?;
    let quarantine = sidecar(path, ".remove");
    fs::create_dir(&quarantine)?;
    let quarantined = quarantine.join("sidecar");
    checkpoint(path);
    let result = (|| {
        fs::rename(path, &quarantined)?;
        if let Err(error) =
            validate_descriptor_path(file, &quarantined, purpose, None, expected_links)
        {
            restore_quarantined(&quarantined, path)?;
            return Err(error);
        }
        fs::remove_file(&quarantined)?;
        Ok(())
    })();
    let _ = fs::remove_dir(&quarantine);
    result
}

fn restore_quarantined(quarantined: &Path, original: &Path) -> Result<(), AuthorityError> {
    match fs::symlink_metadata(original) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            fs::hard_link(quarantined, original)?;
            fs::remove_file(quarantined)?;
            Ok(())
        }
        Ok(_) => Err(AuthorityError::Invalid(
            "runtime sidecar path was occupied during guarded removal",
        )),
        Err(error) => Err(error.into()),
    }
}

#[cfg(test)]
mod tests {
    use std::{
        fs, io,
        net::{IpAddr, Ipv4Addr, SocketAddr},
        sync::atomic::{AtomicUsize, Ordering},
    };

    use super::{
        Authority, DiscoveryState, LeaseAcquisition, PublicationCheckpoint, RuntimeRecord,
        create_new_lease, sidecar,
    };
    use crate::AuthorityPath;

    fn test_authority(root: &std::path::Path, name: &str) -> Authority {
        let path = AuthorityPath::new(root.join(name)).expect("test authority path");
        Authority::new(&path)
    }

    fn write_owner_only(path: &std::path::Path, bytes: &[u8]) {
        let mut options = fs::OpenOptions::new();
        options.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(path).expect("owner-only test file");
        io::Write::write_all(&mut file, bytes).expect("test file bytes");
        file.sync_all().expect("test file sync");
    }

    #[test]
    fn lease_claim_writes_one_canonical_256_bit_generation() {
        let root = tempfile::tempdir().expect("temporary authority root");
        let authority = test_authority(root.path(), "service");
        let calls = AtomicUsize::new(0);
        let acquisition = authority
            .acquire_with_random(|generation| {
                calls.fetch_add(1, Ordering::SeqCst);
                generation.fill(0xab);
                Ok::<(), io::Error>(())
            })
            .expect("authority acquisition");
        let lease = match acquisition {
            LeaseAcquisition::Acquired(lease) => lease,
            LeaseAcquisition::Held => panic!("uncontended authority was held"),
        };

        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(lease.generation(), &[0xab; 32]);
        assert_eq!(
            fs::read_to_string(authority.paths().lease()).expect("lease text"),
            "ab".repeat(32)
        );
        lease.release().expect("lease release");
    }

    #[test]
    fn random_failure_does_not_publish_or_leave_a_partial_lease() {
        let root = tempfile::tempdir().expect("temporary authority root");
        let authority = test_authority(root.path(), "service");
        let error = authority
            .acquire_with_random(|_| Err(io::Error::other("injected random failure")))
            .expect_err("random generation failure must fail acquisition");

        assert!(error.to_string().contains("random"));
        assert!(!authority.paths().lease().exists());
        assert!(!authority.paths().record().exists());
    }

    #[test]
    fn published_record_has_only_canonical_bound_fields() {
        let root = tempfile::tempdir().expect("temporary authority root");
        let authority = test_authority(root.path(), "service");
        let lease = match authority.acquire().expect("authority acquisition") {
            LeaseAcquisition::Acquired(lease) => lease,
            LeaseAcquisition::Held => panic!("uncontended authority was held"),
        };
        let endpoint = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 43123);
        lease.publish(endpoint).expect("runtime publication");

        let value: serde_json::Value = serde_json::from_slice(
            &fs::read(authority.paths().record()).expect("runtime record bytes"),
        )
        .expect("runtime record JSON");
        let object = value.as_object().expect("runtime record object");
        assert_eq!(object.len(), 4);
        assert!(object.contains_key("schema"));
        assert!(object.contains_key("authority"));
        assert!(object.contains_key("generation"));
        assert_eq!(
            object.get("endpoint").and_then(|value| value.as_str()),
            Some("127.0.0.1:43123")
        );
        assert!(matches!(
            authority.read_discovery().expect("runtime discovery"),
            DiscoveryState::Published(_)
        ));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;

            assert_eq!(
                fs::metadata(authority.paths().lease())
                    .expect("lease metadata")
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
            assert_eq!(
                fs::metadata(authority.paths().record())
                    .expect("record metadata")
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
        }
        lease.release().expect("lease release");
        assert!(!authority.paths().record().exists());
    }

    #[test]
    fn second_owner_observes_a_held_lease() {
        let root = tempfile::tempdir().expect("temporary authority root");
        let authority = test_authority(root.path(), "service");
        let lease = match authority.acquire().expect("first acquisition") {
            LeaseAcquisition::Acquired(lease) => lease,
            LeaseAcquisition::Held => panic!("uncontended authority was held"),
        };

        assert!(matches!(
            authority.acquire().expect("contended acquisition"),
            LeaseAcquisition::Held
        ));
        lease.release().expect("lease release");
    }

    #[test]
    fn locked_initializer_lease_is_retried_but_unlocked_corruption_is_rejected() {
        let root = tempfile::tempdir().expect("temporary authority root");
        let authority = test_authority(root.path(), "service");
        let initializer = create_new_lease(authority.paths().lease())
            .expect("create initializer lease without a generation");
        initializer.try_lock().expect("lock initializer lease");

        assert!(matches!(
            authority
                .read_discovery()
                .expect("initializer discovery is transient"),
            DiscoveryState::LeaseUncertain
        ));
        assert!(matches!(
            authority.acquire().expect("locked initializer acquisition"),
            LeaseAcquisition::Held
        ));

        drop(initializer);
        assert!(authority.acquire().is_err());
        assert_eq!(
            fs::metadata(authority.paths().lease())
                .expect("malformed lease remains")
                .len(),
            0
        );
    }

    #[test]
    fn occupied_generation_independent_temporary_path_fails_non_destructively() {
        let root = tempfile::tempdir().expect("temporary authority root");
        let authority = test_authority(root.path(), "service");
        let lease = match authority.acquire().expect("authority acquisition") {
            LeaseAcquisition::Acquired(lease) => lease,
            LeaseAcquisition::Held => panic!("uncontended authority was held"),
        };
        let temporary = sidecar(authority.paths().record(), ".tmp");
        let occupant = b"fixed temporary occupant";
        write_owner_only(&temporary, occupant);

        assert!(
            lease
                .publish(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 43126))
                .is_err()
        );
        assert_eq!(fs::read(&temporary).expect("unchanged temporary"), occupant);
        assert!(!authority.paths().record().exists());
        fs::remove_file(temporary).expect("remove temporary occupant");
        lease.release().expect("lease release");
    }

    #[test]
    fn copied_sidecars_are_rejected_by_private_authority_binding() {
        let root = tempfile::tempdir().expect("temporary authority root");
        let source = test_authority(root.path(), "source");
        let destination = test_authority(root.path(), "destination");
        let lease = match source.acquire().expect("source acquisition") {
            LeaseAcquisition::Acquired(lease) => lease,
            LeaseAcquisition::Held => panic!("uncontended authority was held"),
        };
        lease
            .publish(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 43124))
            .expect("source publication");
        let lease_bytes = fs::read(source.paths().lease()).expect("source lease bytes");
        let record_bytes = fs::read(source.paths().record()).expect("source record bytes");
        write_owner_only(destination.paths().lease(), &lease_bytes);
        write_owner_only(destination.paths().record(), &record_bytes);

        assert!(destination.read_discovery().is_err());
        assert_eq!(
            fs::read(destination.paths().lease()).expect("unchanged copied lease"),
            lease_bytes
        );
        assert_eq!(
            fs::read(destination.paths().record()).expect("unchanged copied record"),
            record_bytes
        );
        lease.release().expect("source release");
    }

    #[test]
    fn legacy_36_byte_lease_is_rejected_without_mutation() {
        let root = tempfile::tempdir().expect("temporary authority root");
        let authority = test_authority(root.path(), "service");
        let legacy = b"018f6f44-3db3-7a0e-a14b-7c12f26b4d80";
        assert_eq!(legacy.len(), 36);
        write_owner_only(authority.paths().lease(), legacy);

        assert!(authority.acquire().is_err());
        assert_eq!(
            fs::read(authority.paths().lease()).expect("unchanged legacy lease"),
            legacy
        );
        assert!(!authority.paths().record().exists());
    }

    #[test]
    fn unknown_record_field_is_rejected_without_mutation() {
        let root = tempfile::tempdir().expect("temporary authority root");
        let authority = test_authority(root.path(), "service");
        let lease = match authority.acquire().expect("authority acquisition") {
            LeaseAcquisition::Acquired(lease) => lease,
            LeaseAcquisition::Held => panic!("uncontended authority was held"),
        };
        let record = RuntimeRecord::new_for_test(
            authority.identity(),
            lease.generation(),
            SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 43125),
        );
        let mut value = serde_json::to_value(record).expect("record value");
        value
            .as_object_mut()
            .expect("record object")
            .insert("process_id".into(), 7.into());
        let bytes = serde_json::to_vec(&value).expect("invalid record bytes");
        write_owner_only(authority.paths().record(), &bytes);

        assert!(authority.read_discovery().is_err());
        assert_eq!(
            fs::read(authority.paths().record()).expect("unchanged invalid record"),
            bytes
        );
        fs::remove_file(authority.paths().record()).expect("remove invalid test record");
        lease.release().expect("lease release");
    }

    #[test]
    fn discovery_rejects_record_replacement_after_descriptor_validation() {
        let root = tempfile::tempdir().expect("temporary authority root");
        let authority = test_authority(root.path(), "service");
        let lease = match authority.acquire().expect("authority acquisition") {
            LeaseAcquisition::Acquired(lease) => lease,
            LeaseAcquisition::Held => panic!("uncontended authority was held"),
        };
        lease
            .publish(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 43127))
            .expect("runtime publication");
        let displaced = root.path().join("displaced-record");
        let replacement = b"replacement bytes remain exact";

        let result = authority.read_discovery_with_checkpoint(|record_path| {
            fs::rename(record_path, &displaced).expect("displace validated record");
            write_owner_only(record_path, replacement);
        });

        assert!(result.is_err());
        assert_eq!(
            fs::read(authority.paths().record()).expect("replacement bytes"),
            replacement
        );
        fs::remove_file(authority.paths().record()).expect("remove replacement");
        fs::rename(displaced, authority.paths().record()).expect("restore owned record");
        lease.release().expect("lease release");
    }

    #[test]
    fn publication_rejects_predecessor_replacement_at_removal_boundary() {
        let root = tempfile::tempdir().expect("temporary authority root");
        let authority = test_authority(root.path(), "service");
        let lease = match authority.acquire().expect("authority acquisition") {
            LeaseAcquisition::Acquired(lease) => lease,
            LeaseAcquisition::Held => panic!("uncontended authority was held"),
        };
        lease
            .publish(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 43128))
            .expect("initial publication");
        let record = RuntimeRecord::new_for_test(
            authority.identity(),
            lease.generation(),
            SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 43129),
        );
        let displaced = root.path().join("displaced-predecessor");
        let replacement = b"removal replacement remains exact";

        let result = record.publish_with_checkpoint(authority.paths(), |at, _, final_path| {
            if at == PublicationCheckpoint::PredecessorRemoval {
                fs::rename(final_path, &displaced).expect("displace predecessor");
                write_owner_only(final_path, replacement);
            }
        });

        assert!(result.is_err());
        assert_eq!(
            fs::read(authority.paths().record()).expect("replacement bytes"),
            replacement
        );
        fs::remove_file(authority.paths().record()).expect("remove replacement");
        fs::rename(displaced, authority.paths().record()).expect("restore owned record");
        lease.release().expect("lease release");
    }

    #[test]
    fn publication_rejects_final_path_occupation_before_no_replace_install() {
        let root = tempfile::tempdir().expect("temporary authority root");
        let authority = test_authority(root.path(), "service");
        let lease = match authority.acquire().expect("authority acquisition") {
            LeaseAcquisition::Acquired(lease) => lease,
            LeaseAcquisition::Held => panic!("uncontended authority was held"),
        };
        let record = RuntimeRecord::new_for_test(
            authority.identity(),
            lease.generation(),
            SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 43130),
        );
        let occupant = b"final occupant remains exact";

        let result = record.publish_with_checkpoint(authority.paths(), |at, _, final_path| {
            if at == PublicationCheckpoint::PreFinalInstall {
                write_owner_only(final_path, occupant);
            }
        });

        assert!(result.is_err());
        assert_eq!(
            fs::read(authority.paths().record()).expect("final occupant"),
            occupant
        );
        assert!(!sidecar(authority.paths().record(), ".tmp").exists());
        fs::remove_file(authority.paths().record()).expect("remove final occupant");
        lease.release().expect("lease release");
    }

    #[test]
    fn cleanup_rejects_record_replacement_at_removal_boundary() {
        let root = tempfile::tempdir().expect("temporary authority root");
        let authority = test_authority(root.path(), "service");
        let lease = match authority.acquire().expect("authority acquisition") {
            LeaseAcquisition::Acquired(lease) => lease,
            LeaseAcquisition::Held => panic!("uncontended authority was held"),
        };
        lease
            .publish(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 43131))
            .expect("runtime publication");
        let displaced = root.path().join("displaced-cleanup-record");
        let replacement = b"cleanup replacement remains exact";

        let result = lease.cleanup_record_with_checkpoint(|record_path| {
            fs::rename(record_path, &displaced).expect("displace cleanup record");
            write_owner_only(record_path, replacement);
        });

        assert!(result.is_err());
        assert_eq!(
            fs::read(authority.paths().record()).expect("cleanup replacement"),
            replacement
        );
        fs::remove_file(authority.paths().record()).expect("remove cleanup replacement");
        fs::rename(displaced, authority.paths().record()).expect("restore owned record");
        lease.release().expect("lease release");
    }

    #[cfg(unix)]
    #[test]
    fn aliased_or_permissive_lease_is_rejected_without_mutation() {
        use std::os::unix::fs::PermissionsExt;

        for case in ["hard-link", "permissions"] {
            let root = tempfile::tempdir().expect("temporary authority root");
            let authority = test_authority(root.path(), "service");
            let generation = "11".repeat(32);
            write_owner_only(authority.paths().lease(), generation.as_bytes());
            if case == "hard-link" {
                fs::hard_link(authority.paths().lease(), root.path().join("alias"))
                    .expect("hard-link alias");
            } else {
                fs::set_permissions(authority.paths().lease(), fs::Permissions::from_mode(0o640))
                    .expect("permissive lease mode");
            }

            assert!(authority.acquire().is_err(), "accepted {case} lease");
            assert_eq!(
                fs::read(authority.paths().lease()).expect("unchanged rejected lease"),
                generation.as_bytes()
            );
        }
    }
}
